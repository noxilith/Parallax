#!/bin/sh
# Writes and signs the release manifest the Umbriel updater reads (docs/UMBRIEL_UPDATER.md, section 3).
#
#   make-umbriel-manifest.sh --dir DIST [--previous manifest.json] [--notes TEXT] [--requires-parallax RANGE]
#                            [--keep N] [--key KEYID | --no-sign] [--revoke VERSION]...
#
# DIST holds the files make-umbriel-release.sh made (umbriel-V-ARCH.tar.xz and its .json). Their
# releases are added to the ones of --previous (the manifest published last time), the serial goes up
# by one, and DIST/manifest.json and DIST/manifest.json.sig (a detached gpg signature, which gpgv
# checks against the keyring Parallax ships) are written. A version with a "-" in it
# (1.6.0-rc2) is on the beta channel; the others are on stable.
#
# The signing key is the repository's secret: the workflow imports it into a private GNUPGHOME and
# passes its id as --key. Nothing here ever sees the secret key's file.
set -eu

dir= previous= notes= requires=">=0.1.0" keep=10 key= sign=1 revoke=""
while [ $# -gt 0 ]; do
    case "$1" in
        --dir) dir=$2; shift 2 ;;
        --previous) previous=$2; shift 2 ;;
        --notes) notes=$2; shift 2 ;;
        --requires-parallax) requires=$2; shift 2 ;;
        --keep) keep=$2; shift 2 ;;
        --key) key=$2; shift 2 ;;
        --no-sign) sign=0; shift ;;
        --revoke) revoke="$revoke $2"; shift 2 ;;
        *) echo "make-umbriel-manifest.sh: unknown option $1" >&2; exit 2 ;;
    esac
done
[ -n "$dir" ] && [ -d "$dir" ] || { echo "--dir DIST is required" >&2; exit 2; }
[ "$sign" = 0 ] || [ -n "$key" ] || { echo "--key KEYID (or --no-sign) is required" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
updater="$here/../parallax/shell/scripts/umbriel_update.py"
[ -f "$updater" ] || updater="$here/../shell/scripts/umbriel_update.py"

python3 - "$dir" "${previous:-}" "$notes" "$requires" "$keep" "$revoke" "$updater" <<'PY'
import datetime, importlib.util, json, os, sys

dist, previous, notes, requires, keep, revoke, updater = sys.argv[1:8]
keep = int(keep)
spec = importlib.util.spec_from_file_location("umbriel_update", updater)
U = importlib.util.module_from_spec(spec)
sys.modules["umbriel_update"] = U
spec.loader.exec_module(U)          # (the manifest is checked by the very code that will read it)

old = {"serial": 0, "releases": []}
if previous and os.path.isfile(previous):
    with open(previous, "rb") as f:
        old = U.parse_manifest(f.read())
releases = {r["version"]: r for r in old["releases"]}

metas = sorted(f for f in os.listdir(dist) if f.startswith("umbriel-") and f.endswith(".json") and f != "manifest.json")
if not metas and not releases:
    sys.exit("no umbriel-*.json in %s and no previous manifest" % dist)
now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
for name in metas:
    with open(os.path.join(dist, name)) as f:
        m = json.load(f)
    v = m["version"]
    U.vkey(v)
    rel = releases.setdefault(v, {"version": v, "released": now, "channel": "beta" if "-" in v else "stable", "requires_parallax": requires,
                                  "notes": notes, "revoked": False, "artifacts": []})
    if notes:
        rel["notes"] = notes
    art = {k: m[k] for k in ("arch", "libc", "libc_min", "format", "url", "size", "sha256")}
    rel["artifacts"] = [a for a in rel["artifacts"] if a["arch"] != art["arch"]] + [art]
for v in revoke.split():
    if v in releases:
        releases[v]["revoked"] = True
ordered = sorted(releases.values(), key=lambda r: U.vkey(r["version"]), reverse=True)
live = ordered[:keep]
stable = [r["version"] for r in live if r["channel"] == "stable" and not r["revoked"]]
anyone = [r["version"] for r in live if not r["revoked"]]
channels = {}
if stable:
    channels["stable"] = stable[0]
if anyone:
    channels["beta"] = anyone[0]
manifest = {"schema": U.SCHEMA, "product": "umbriel", "serial": old["serial"] + 1, "generated": now, "channels": channels, "releases": live}
raw = (json.dumps(manifest, indent=2) + "\n").encode()
U.parse_manifest(raw)               # (refuses what it would refuse)
with open(os.path.join(dist, "manifest.json"), "wb") as f:
    f.write(raw)
print("manifest.json: serial %d, %d release(s), stable %s" % (manifest["serial"], len(live), channels.get("stable", "none")))
PY

if [ "$sign" = 1 ]; then
    rm -f "$dir/manifest.json.sig"
    gpg --batch --yes --no-tty --local-user "$key" --detach-sign -o "$dir/manifest.json.sig" "$dir/manifest.json"
    echo "manifest.json.sig written (key $key)"
fi
