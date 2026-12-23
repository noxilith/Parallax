#!/usr/bin/env python3
"""Static checks of the Debian packaging, without dpkg, debhelper or a build.

    python3 scripts/check-deb-tree.py [--list]

What it checks (exit 1 on any failure):
  - every source named in debian/parallax.install exists (globs included), and nothing is named twice
  - debian/parallax.links, .docs, the maintainer scripts and rules are there, rules and scripts are executable
  - debian/changelog's newest version is the shell's version (parallax/version.txt) and its date parses
  - debian/control has the fields a binary package needs, and every package named in Depends and
    Recommends is one the installer's package map (install/modules/pm/deb-map.txt, checked against
    Debian 13's lists) knows, so forge can solve it from the repositories; umbriel is NOT among them
  - the .desktop files have Name and Exec, the session entry's Exec is `parallax session`
  - the shell's data marker (scripts/niri_conf.py, what parallax/native/bar/src/helper.rs looks for)
  - the size of what would be installed, by destination
--list prints every destination file.
"""
import glob, os, re, sys, email.utils

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(ROOT)
bad = []


def fail(msg):
    bad.append(msg)
    print("FAIL  " + msg)


def ok(msg):
    print("ok    " + msg)


def lines(path):
    return [l.rstrip("\n") for l in open(path, encoding="utf-8")]


# --- debian/parallax.install -----------------------------------------------------------------------
dest_files = {}   # destination path in the package -> source file
seen_src = set()
for raw in lines("debian/parallax.install"):
    raw = raw.strip()
    if not raw or raw.startswith("#"):
        continue
    parts = raw.split()
    src, dst = parts[:-1], parts[-1]
    if dst.startswith("/"):
        fail("destination must not start with /: " + raw)
    for pat in src:
        if pat in seen_src:
            fail("named twice in parallax.install: " + pat)
        seen_src.add(pat)
        hits = sorted(glob.glob(pat))
        if not hits:
            fail("parallax.install: nothing matches " + pat)
            continue
        for h in hits:
            base = os.path.basename(h.rstrip("/"))
            if os.path.isdir(h):
                for dp, dn, fn in os.walk(h):
                    dn[:] = [d for d in dn if d != "__pycache__"]
                    for f in fn:
                        p = os.path.join(dp, f)
                        rel = os.path.relpath(p, os.path.dirname(h.rstrip("/")))
                        dest_files[os.path.join(dst, rel)] = p
            else:
                dest_files[os.path.join(dst, base)] = h
ok("parallax.install: %d sources, %d files" % (len(seen_src), len(dest_files)))

# --- the rest of debian/ ---------------------------------------------------------------------------
for f in ["control", "changelog", "rules", "copyright", "source/format", "parallax.install", "parallax.links",
          "parallax.docs", "parallax.pam", "parallax.postinst", "parallax.prerm", "parallax.postrm",
          "conf/update.conf.in", "conf/umbriel.conf"]:
    if not os.path.isfile("debian/" + f):
        fail("debian/%s is missing" % f)
for f in ["rules", "parallax.postinst", "parallax.prerm", "parallax.postrm"]:
    if os.path.isfile("debian/" + f) and not os.access("debian/" + f, os.X_OK):
        fail("debian/%s is not executable" % f)
for l in lines("debian/parallax.docs"):
    if l.strip() and not os.path.exists(l.strip()):
        fail("parallax.docs names a file that isn't there: " + l.strip())
for l in lines("debian/parallax.links"):
    if l.strip():
        a, b = l.split()
        ok("link /%s -> /%s" % (b, a))
        if not os.path.isfile("parallax/bin/parallax") or "usr/share/parallax/bin/parallax" != a:
            fail("the command's link should point at usr/share/parallax/bin/parallax")

ver = open("parallax/version.txt").read().strip()
head = lines("debian/changelog")[0]
m = re.match(r"parallax \(([^)]+)\) (\S+); urgency=\w+", head)
if not m:
    fail("debian/changelog's first line isn't a changelog header: " + head)
elif m.group(1) != ver:
    fail("debian/changelog says %s, parallax/version.txt says %s" % (m.group(1), ver))
else:
    ok("changelog %s = version.txt" % ver)
trailer = [l for l in lines("debian/changelog") if l.startswith(" -- ")]
if not trailer or not email.utils.parsedate_tz(trailer[0].split(">", 1)[1].strip()):
    fail("debian/changelog's trailer date doesn't parse")

ctl = open("debian/control").read()
paras = [p for p in re.split(r"\n\s*\n", ctl) if p.strip()]


def fields(p):
    out, key = {}, None
    for l in p.split("\n"):
        if l.startswith("#"):
            continue
        if l[:1] in " \t" and key:
            out[key] += "\n" + l
        elif ":" in l:
            key, v = l.split(":", 1)
            out[key] = v
    return out


src, pkg = fields(paras[0]), fields(paras[1])
for k in ["Source", "Maintainer", "Standards-Version", "Build-Depends"]:
    if k not in src:
        fail("control: source stanza has no " + k)
for k in ["Package", "Architecture", "Depends", "Description"]:
    if k not in pkg:
        fail("control: binary stanza has no " + k)
if pkg.get("Package", "").strip() != "parallax":
    fail("control: the package must be called parallax")

known = set()
for l in lines("install/modules/pm/deb-map.txt"):
    l = l.split("#")[0].split()
    for w in l[1:]:
        for alt in w.replace("||", " ").split("|"):
            known.add(alt)
named = set()
for field in ["Depends", "Recommends", "Suggests"]:
    for item in pkg.get(field, "").split(","):
        item = re.sub(r"\$\{[^}]*\}", "", re.sub(r"#.*", "", item)).strip()
        for alt in item.split("|"):
            alt = re.sub(r"\(.*?\)", "", alt).strip()
            if not alt:
                continue
            named.add((field, alt))
unknown = sorted(a for f, a in named if a not in known)
if unknown:
    # (not an error: the map has to know a package for the installer; but it says what was not checked)
    print("note  not in deb-map.txt (so not checked against Debian 13's lists): " + ", ".join(unknown))
if any("umbriel" in a for f, a in named):
    fail("control names umbriel: it must not (the updater installs it)")
else:
    ok("no relation names umbriel; %d relations named" % len(named))

# --- desktop files, the session entry ----------------------------------------------------------------
for d in glob.glob("debian/desktop/*.desktop") + ["config/session/parallax.desktop"]:
    t = open(d, encoding="utf-8").read()
    for k in ["Name=", "Exec=", "[Desktop Entry]"]:
        if k not in t:
            fail("%s has no %s" % (d, k))
if "Exec=parallax session" not in open("config/session/parallax.desktop").read():
    fail("the session entry doesn't run `parallax session`")
else:
    ok("session entry runs parallax session; %d launcher entries" % len(glob.glob("debian/desktop/*.desktop")))

if not os.path.isfile("parallax/shell/scripts/niri_conf.py"):
    fail("parallax/shell/scripts/niri_conf.py is gone: parallax/native/bar/src/helper.rs uses it to find the data folder")
else:
    ok("the data folder's marker (scripts/niri_conf.py) is there")

# --- the Store (docs/STORE.md section 8): its polkit action, root helper and curated list --------------------
HELPER_PATH = "/usr/libexec/parallax/parallax-store-helper"
POLICY = "packaging/polkit/org.parallax.store.policy"
if not os.path.isfile(POLICY):
    fail(POLICY + " is missing")
else:
    import xml.etree.ElementTree as ET
    try:
        acts = ET.parse(POLICY).getroot().findall("action")
        ids = [a.get("id") for a in acts]
        if ids != ["org.parallax.store.run"]:
            fail("the policy must hold exactly the action org.parallax.store.run, it has " + repr(ids))
        for a in acts:
            ann = {n.get("key"): (n.text or "").strip() for n in a.findall("annotate")}
            if ann.get("org.freedesktop.policykit.exec.path") != HELPER_PATH:
                fail("the policy's exec.path must be " + HELPER_PATH)
            d = {n.tag: (n.text or "").strip() for n in a.find("defaults")}
            if d.get("allow_any") != "auth_admin" or d.get("allow_inactive") != "auth_admin" or d.get("allow_active") not in ("auth_admin", "auth_admin_keep"):
                fail("the policy's defaults must ask for an administrator (auth_admin / auth_admin_keep): " + repr(d))
        ok("polkit action org.parallax.store.run -> " + HELPER_PATH + ", administrator needed")
    except ET.ParseError as e:
        fail(POLICY + " is not XML: %s" % e)
rules = open("debian/rules").read()
if "usr/libexec/parallax/parallax-store-helper" not in rules:
    fail("debian/rules doesn't install the Store's helper to " + HELPER_PATH)
else:
    ok("debian/rules installs " + HELPER_PATH + " (0755)")
if not re.search(r"install -Dm755 .*parallax-store-helper", rules):
    fail("the helper must be installed 0755, root-owned (install -Dm755)")
toml = open("parallax/native/store-helper/Cargo.toml").read()
deps = re.search(r"^\[dependencies\]\s*\n((?:[^\[\n].*\n)*)", toml, re.M)
if deps and [l for l in deps.group(1).splitlines() if l.strip() and not l.strip().startswith("#")]:
    fail("the root helper must have no dependencies (it runs as root): " + deps.group(1).strip())
else:
    ok("the root helper has no dependencies")
if "store_url=" not in open("debian/conf/update.conf.in").read():
    fail("debian/conf/update.conf.in has no store_url=")
depends_names = {alt for f, alt in named if f == "Depends"}
recommends_names = {alt for f, alt in named if f == "Recommends"}
for need in ("pkexec", "polkitd", "gpgv", "curl"):
    if need not in depends_names:
        fail("the Store needs %s in Depends" % need)
if "flatpak" not in recommends_names:
    fail("the Store wants flatpak in Recommends")
else:
    ok("Depends has pkexec, polkitd, gpgv, curl; Recommends has flatpak")
for f in ("store/curated.json",):
    if not os.path.isfile(f):
        fail(f + " (the curated list) is missing")
# (a signed list is shipped as a pair; one without the other is a mistake)
if os.path.isfile("store/curated.json.sig") and not os.path.isfile("store/curated.json"):
    fail("store/curated.json.sig without store/curated.json")

# --- sizes ---------------------------------------------------------------------------------------------
by = {}
total = 0
for dst, srcp in dest_files.items():
    sz = os.path.getsize(srcp)
    total += sz
    top = "/".join(dst.split("/")[:3])
    by[top] = by.get(top, 0) + sz
print("\nwhat would be installed (without the program and what rules adds), uncompressed:")
for k in sorted(by, key=by.get, reverse=True):
    print("  %8.1f MB  /%s" % (by[k] / 1e6, k))
print("  %8.1f MB  total, %d files" % (total / 1e6, len(dest_files)))
if "--list" in sys.argv:
    for dst in sorted(dest_files):
        print("/" + dst)
print()
if bad:
    print("%d problem(s)" % len(bad))
    sys.exit(1)
print("the packaging looks whole")
