#!/usr/bin/env bash
# Prepares what goes on a GitHub release of Parallax: the .deb, the self-update manifest, its
# signature and SHA256SUMS, in release/<version>/. It uploads nothing and creates nothing on
# GitHub: it prints the command for that (docs/RELEASING.md).
#
#   scripts/make-release.sh [DEB] [--previous MANIFEST.json] [--notes "text"] [--notes-url URL]
#                           [--channel stable] [--sign KEYID]
#
#   DEB         default: the newest dist/parallax_<version>_*.deb (scripts/build-deb.sh made it)
#   --previous  the manifest of the last release (download it from the last release's assets): its
#               `serial` is raised by one and its releases are kept, so a client that has seen the
#               last one never takes this one for an older index. Without it: serial 1.
#   --sign      sign the manifest with this gpg key (a detached binary signature, the form gpgv
#               checks). Without it no .sig is made and the release is NOT usable for a client that
#               checks signatures: the script says so.
# Needs: python3, sha256sum, and gpg only for --sign.
set -u
cd "$(dirname "$(realpath "$0")")/.." || exit 1

deb="" prev="" notes="" notes_url="" channel=stable key=""
while [ $# -gt 0 ]; do
    case "$1" in
        --previous) prev="${2:?}"; shift ;;
        --notes) notes="${2:?}"; shift ;;
        --notes-url) notes_url="${2:?}"; shift ;;
        --channel) channel="${2:?}"; shift ;;
        --sign) key="${2:?}"; shift ;;
        -h | --help) sed -n '2,/^set -u/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
        -*) echo "unknown option: $1 (try --help)" >&2; exit 2 ;;
        *) deb="$1" ;;
    esac
    shift
done
die() { printf '\e[31m[ make-release ]\e[0m %s\n' "$*" >&2; exit 1; }
say() { printf '\e[36m[ make-release ]\e[0m %s\n' "$*"; }

version="$(tr -d '[:space:]' < parallax/version.txt)"
[ -n "$deb" ] || deb="$(ls -t dist/parallax_"${version}"_*.deb 2>/dev/null | head -n 1)"
[ -f "$deb" ] || die "no .deb: run scripts/build-deb.sh first, or name one"
case "$(basename "$deb")" in parallax_"${version}"_*.deb) ;; *) die "$(basename "$deb") isn't parallax_${version}_<arch>.deb (version.txt says $version)" ;; esac
[ -z "$prev" ] || [ -f "$prev" ] || die "no such file: $prev"

out="release/$version"
rm -rf "$out" && mkdir -p "$out" || die "can't make $out"
cp "$deb" "$out/" || die "copy failed"
debname="$(basename "$deb")"

python3 -I - "$out" "$debname" "$version" "$channel" "$notes" "$notes_url" "${prev:-}" <<'PY' || die "the manifest couldn't be made"
import hashlib, json, os, sys, datetime
out, debname, version, channel, notes, notes_url, prev = sys.argv[1:8]
path = os.path.join(out, debname)
h = hashlib.sha256()
with open(path, "rb") as f:
    for chunk in iter(lambda: f.read(1 << 20), b""):
        h.update(chunk)
arch = debname.rsplit("_", 1)[1][:-4]
now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
serial, releases = 1, []
if prev:
    old = json.load(open(prev))
    if old.get("product") != "parallax" or old.get("schema") != 1:
        sys.exit("the previous manifest isn't a Parallax schema 1 manifest")
    serial = int(old["serial"]) + 1
    releases = [r for r in old.get("releases", []) if r.get("version") != version]
entry = {
    "version": version,
    "released": now,
    "channel": channel,
    "requires_distro": "singularity",
    "notes": notes,
    "notes_url": notes_url,
    "revoked": False,
    "artifacts": [{"arch": arch, "format": "deb", "url": debname, "size": os.path.getsize(path), "sha256": h.hexdigest()}],
}
releases.insert(0, entry)
releases = releases[:10]
def vkey(v):
    return [int(x) if x.isdigit() else x for x in v.replace("-", ".").split(".")]
channels = {}
for r in releases:
    c = r.get("channel", "stable")
    if c not in channels or vkey(r["version"]) > vkey(channels[c]):
        channels[c] = r["version"]
man = {"schema": 1, "product": "parallax", "serial": serial, "generated": now, "channels": channels, "releases": releases}
with open(os.path.join(out, "parallax-manifest.json"), "w") as f:
    json.dump(man, f, indent=2)
    f.write("\n")
print("manifest: serial %d, %s %s (%s, %d bytes, sha256 %s...)" % (serial, version, channel, arch, entry["artifacts"][0]["size"], h.hexdigest()[:16]))
PY

(cd "$out" && sha256sum "$debname" parallax-manifest.json > SHA256SUMS)

if [ -n "$key" ]; then
    command -v gpg >/dev/null 2>&1 || die "gpg isn't here"
    gpg --batch --yes --local-user "$key" --detach-sign --output "$out/parallax-manifest.json.sig" "$out/parallax-manifest.json" || die "signing failed"
    (cd "$out" && sha256sum parallax-manifest.json.sig >> SHA256SUMS)
else
    say "NOT signed (no --sign KEYID): a client that checks signatures will refuse this release"
fi

say "ready in $out:"
ls -l "$out" | sed 's/^/  /'
cat <<MSG

Nothing was uploaded. To publish, from a checkout with the repository's GitHub remote set up, as the
person who owns it (tag first; the tag is the version):

  git tag -a v$version -m "Parallax $version"
  git push origin v$version
  gh release create v$version $out/* --title "Parallax $version" --notes-file RELEASE_NOTES.md

The address clients fetch from is then (PARALLAX_RELEASE_URL, /etc/parallax/update.conf):
  https://github.com/noxilith/Parallax/releases/latest/download
MSG
