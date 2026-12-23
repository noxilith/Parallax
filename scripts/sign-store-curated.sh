#!/usr/bin/env bash
# Checks the Store's curated list (store/curated.json, docs/STORE.md section 6) and, with --sign, signs it
# with the release key and writes the two files to publish: store-curated.json and store-curated.json.sig.
#
#   scripts/sign-store-curated.sh                       only check the list (schema, limits, ids)
#   scripts/sign-store-curated.sh --previous FILE       also: its serial must be higher than FILE's (the list now published)
#   scripts/sign-store-curated.sh --sign KEYID          check, sign (store/curated.json.sig), verify with the committed
#                                                       public key, and copy both to release/store-data/ under their
#                                                       published names. The private key stays on this machine.
#
# Nothing is uploaded: publishing is yours (docs/STORE.md 6.3: the assets of the rolling release `store-data`).
# The same rules the shell applies when it reads the list (parallax/native/bar/src/store/curated.rs) are applied
# here in Python, so a list that passes is a list the shell reads whole.
set -eu
cd "$(dirname "$0")/.."
sign="" prev=""
while [ $# -gt 0 ]; do
    case "$1" in
        --sign) sign="${2:?--sign needs a key id}"; shift 2 ;;
        --previous) prev="${2:?--previous needs a file}"; shift 2 ;;
        -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done
python3 -I - "$prev" <<'PY'
import json, re, sys
prev = sys.argv[1]
d = json.load(open("store/curated.json", encoding="utf-8"))
bad = []
def need(c, m):
    if not c: bad.append(m)
need(d.get("product") == "parallax-store", "product must be parallax-store")
need(d.get("schema") == 1, "schema must be 1")
need(isinstance(d.get("serial"), int) and d["serial"] >= 1, "serial must be a whole number, 1 or more")
if prev:
    p = json.load(open(prev, encoding="utf-8"))
    need(d.get("serial", 0) > p.get("serial", 0), "serial %s is not higher than the published %s" % (d.get("serial"), p.get("serial")))
appid = re.compile(r"^[A-Za-z0-9._+-]{1,255}$")
ident = re.compile(r"^[a-z0-9_-]{1,40}$")
deb = re.compile(r"^[a-z0-9][a-z0-9+.-]{1,99}$")
fid = re.compile(r"^[A-Za-z_][A-Za-z0-9_-]*(\.[A-Za-z_][A-Za-z0-9_-]*)+$")
need(len(d.get("featured", [])) <= 12, "at most 12 featured apps")
for f in d.get("featured", []):
    need(appid.match(f.get("app", "")) is not None, "featured: bad app id %r" % f.get("app"))
    need(len(f.get("blurb", "")) <= 160, "featured: blurb over 160 characters for %s" % f.get("app"))
need(len(d.get("collections", [])) <= 24, "at most 24 collections")
seen = set()
for c in d.get("collections", []):
    need(re.match(r"^[a-z0-9_-]{1,30}$", c.get("id", "")) is not None, "collection id %r" % c.get("id"))
    need(c.get("id") not in seen, "collection id twice: %r" % c.get("id")); seen.add(c.get("id"))
    need(0 < len(c.get("title", "")) <= 60, "collection %r: title 1 to 60 characters" % c.get("id"))
    need(ident.match(c.get("icon", "apps")) is not None, "collection %r: icon name" % c.get("id"))
    need(len(c.get("apps", [])) <= 40, "collection %r: at most 40 apps" % c.get("id"))
    for a in c.get("apps", []): need(appid.match(a) is not None, "collection %r: bad app id %r" % (c.get("id"), a))
for h in d.get("hide", []):
    ok = (deb.match(h[4:]) if h.startswith("deb:") else fid.match(h[8:]) if h.startswith("flatpak:") else appid.match(h))
    need(ok is not None, "hide: %r" % h)
need(len(d.get("hide", [])) <= 400, "at most 400 hide entries")
for k, v in d.get("prefer", {}).items():
    need(appid.match(k) is not None and v in ("deb", "flatpak"), "prefer: %r -> %r" % (k, v))
for l in d.get("links", []):
    need(deb.match(l.get("deb", "")) is not None and fid.match(l.get("flatpak", "")) is not None, "link: %r" % l)
need(len(d.get("links", [])) <= 200, "at most 200 links")
for k, v in d.get("notes", {}).items():
    need(appid.match(k) is not None and 0 < len(v) <= 240, "note for %r" % k)
if bad:
    print("\n".join("FAIL  " + b for b in bad)); sys.exit(1)
print("ok    store/curated.json: serial %d, %d featured, %d collections, %d hidden, %d preferences, %d links" % (d["serial"], len(d.get("featured", [])), len(d.get("collections", [])), len(d.get("hide", [])), len(d.get("prefer", {})), len(d.get("links", []))))
PY
[ -n "$sign" ] || { echo "checked. Nothing was signed (use --sign KEYID)."; exit 0; }
command -v gpg >/dev/null 2>&1 || { echo "gpg is needed to sign" >&2; exit 1; }
command -v gpgv >/dev/null 2>&1 || { echo "gpgv is needed to verify what was signed" >&2; exit 1; }
rm -f store/curated.json.sig
gpg --batch --yes --detach-sign --local-user "$sign" --output store/curated.json.sig store/curated.json
gpgv --keyring packaging/keyrings/parallax-release.gpg store/curated.json.sig store/curated.json \
    || { echo "the signature does not verify with packaging/keyrings/parallax-release.gpg: is $sign the release key?" >&2; rm -f store/curated.json.sig; exit 1; }
mkdir -p release/store-data
cp store/curated.json release/store-data/store-curated.json
cp store/curated.json.sig release/store-data/store-curated.json.sig
echo "signed and verified. Publish release/store-data/store-curated.json and .sig as the assets of the release tagged store-data."
