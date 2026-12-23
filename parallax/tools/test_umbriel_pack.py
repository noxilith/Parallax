#!/usr/bin/env python3
"""Tests of how an Umbriel release is built and packed, without the real build: the libraries lock file,
scripts/build-umbriel-deps.sh (run with a fake `meson` and file:// archives), scripts/check-umbriel-libs.py
and scripts/make-umbriel-release.sh on small programs and libraries made with the C compiler. The
point is the relocation: a program packed with bundled libraries is unpacked by the updater's own
code, moved to another folder, its placeholder prefix rewritten, and run with the build folder gone and
no LD_LIBRARY_PATH.

    python3 parallax/tools/test_umbriel_pack.py

Parts that need a tool the machine lacks (gcc, readelf, patchelf, curl, gpg) are skipped, and say so.
"""
import hashlib
import importlib.util
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import textwrap
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
SCRIPTS = os.path.join(REPO, "scripts")
spec = importlib.util.spec_from_file_location("umbriel_update", os.path.join(HERE, "..", "shell", "scripts", "umbriel_update.py"))
U = importlib.util.module_from_spec(spec)
sys.modules["umbriel_update"] = U
spec.loader.exec_module(U)

HAVE_CC = bool(shutil.which("gcc") or shutil.which("cc")) and bool(shutil.which("readelf"))
CC = shutil.which("gcc") or shutil.which("cc")

# What Umbriel 1.1.0's meson.build asks for (its dependency() version floors; v1.1.0 read on 2026-12-23),
# and what Debian 13 (trixie) has of each (sources.debian.org, same day). Every floor must be met by a
# version the lock file builds, or by trixie's own.
UMBRIEL_FLOORS = {
    "wayland": "1.24", "wayland-protocols": "1.47", "wlroots": "0.20.1", "libxkbcommon": "1.10.0",
    "libinput": "1.29", "libei": "1.3", "pixman": "0.43.0", "libdrm": "2.4.129", "libdisplay-info": "0.3.0",
}
TRIXIE = {
    "wayland": "1.23.1", "wayland-protocols": "1.44", "wlroots": "0.18.2", "libxkbcommon": "1.7.0",
    "libinput": "1.28.1", "libei": "1.3.901", "pixman": "0.44.0", "libdrm": "2.4.124", "libdisplay-info": "0.2.0",
}
# what wlroots 0.20.1 itself asks of the libraries it is built against (its meson.build files at the pinned tag:
# render/pixman/meson.build wants pixman >= 0.46, the top one only 0.43: the first run of the workflow found that out)
WLROOTS_FLOORS = {"wayland": "1.24.0", "libdrm": "2.4.129", "libxkbcommon": "1.8.0", "pixman": "0.46.0", "libdisplay-info": "0.2.0",
                  "wayland-protocols": "1.47", "libinput": "1.19.0"}
# every other dependency() with a version floor, and the ones without, of the libraries we build or link,
# read from their meson.build files at the pinned tags (features we turn off are not listed: libinput's debug-gui
# (gtk, glib, cairo) and tests (check, libsystemd), wlroots' vulkan, libdrm's vendor drivers (pciaccess), wayland's
# documentation, libxkbcommon's tools/x11/wayland/xkbregistry). Each is met by Debian 13's version, which is not built.
TRIXIE_ONLY_FLOORS = {          # name: (floor, trixie's version, who asks)
    "libseat": ("0.2.0", "0.9.1", "wlroots session"),
    "libliftoff": ("0.4.0", "0.5.0", "wlroots drm backend"),
    "libevdev": ("1.10.0", "1.13.4", "libinput"),
    "libwacom": ("0.27", "2.14.0", "libinput"),
    "mtdev": ("1.1.0", "1.1.7", "libinput"),
    "libxcb (xcb-xfixes)": ("1.15", "1.17.0", "wlroots xwayland"),
    "mesa (gbm)": ("21.1", "25.0.7", "wlroots gbm allocator"),
    "libeis": ("1.3", "1.3.901", "Umbriel"),
}


def vtuple(v):
    return tuple(int(x) for x in re.findall(r"\d+", v))


def slurp(path, mode="r"):
    with open(path, mode) as f:
        return f.read()


def read_lock(path=os.path.join(REPO, "packaging", "umbriel-deps.lock")):
    out = []
    with open(path) as f:
        for line in f:
            line = line.split("#", 1)[0].split()
            if line:
                out.append(line)
    return out


class Lock(unittest.TestCase):
    def test_lines_are_complete(self):
        lock = read_lock()
        self.assertGreaterEqual(len(lock), 7)
        names = [l[0] for l in lock]
        self.assertEqual(len(names), len(set(names)))
        for l in lock:
            self.assertEqual(len(l), 5, l)
            name, version, sha, url, lic = l
            self.assertRegex(sha, r"^[0-9a-f]{64}$", name)
            self.assertTrue(url.startswith("https://"), name)
            self.assertIn(version, url, "%s: the url should name the version it pins" % name)

    def test_every_floor_is_met_by_the_lock_or_by_trixie(self):
        built = {l[0]: l[1] for l in read_lock()}
        for lib, floor in UMBRIEL_FLOORS.items():
            have = built.get(lib, TRIXIE[lib])
            self.assertGreaterEqual(vtuple(have), vtuple(floor), "%s %s does not meet Umbriel's floor %s" % (lib, have, floor))
        # (and what is not built because trixie's is enough really is enough, so the list shows why)
        for lib, floor in UMBRIEL_FLOORS.items():
            if lib not in built:
                self.assertGreaterEqual(vtuple(TRIXIE[lib]), vtuple(floor))
        for lib, floor in WLROOTS_FLOORS.items():
            have = built.get(lib, TRIXIE.get(lib, "0"))
            self.assertGreaterEqual(vtuple(have), vtuple(floor), "wlroots needs %s >= %s" % (lib, floor))

    def test_the_floors_of_the_libraries_we_do_not_build(self):
        for lib, (floor, have, who) in TRIXIE_ONLY_FLOORS.items():
            self.assertGreaterEqual(vtuple(have), vtuple(floor), "%s (asked by %s): trixie has %s, needs %s: build it" % (lib, who, have, floor))

    def test_every_library_built_after_the_ones_it_needs_and_pixman_is_built(self):
        names = [l[0] for l in read_lock()]
        self.assertIn("pixman", names)
        self.assertLess(names.index("pixman"), names.index("wlroots"))

    def test_what_trixie_has_too_old_is_built(self):
        built = {l[0] for l in read_lock()}
        for lib, floor in WLROOTS_FLOORS.items():
            if lib in TRIXIE and vtuple(TRIXIE[lib]) < vtuple(floor):
                self.assertIn(lib, built, "wlroots needs %s >= %s, trixie has %s, and it is not built" % (lib, floor, TRIXIE[lib]))
        for lib, floor in UMBRIEL_FLOORS.items():
            if vtuple(TRIXIE[lib]) < vtuple(floor):
                self.assertIn(lib, built, "%s is too old on trixie (%s < %s) and is not built" % (lib, TRIXIE[lib], floor))

    def test_order_builds_each_after_what_it_needs(self):
        names = [l[0] for l in read_lock()]
        for before, after in (("wayland", "wayland-protocols"), ("wayland", "wlroots"), ("libdrm", "wlroots"), ("libxkbcommon", "wlroots"),
                              ("libinput", "wlroots"), ("libdisplay-info", "wlroots")):
            self.assertLess(names.index(before), names.index(after), "%s must be built before %s" % (before, after))

    def test_floors_match_a_local_umbriel_checkout_if_there_is_one(self):
        meson = os.path.join(REPO, "..", "umbriel-src", "meson.build")
        if not os.path.isfile(meson):
            self.skipTest("no umbriel-src checkout next to the repository")
        text = slurp(meson)
        built = {l[0]: l[1] for l in read_lock()}
        for pkg, lib in (("wayland-server", "wayland"), ("wayland-protocols", "wayland-protocols"), ("xkbcommon", "libxkbcommon"),
                         ("libinput", "libinput"), ("libdrm", "libdrm"), ("libdisplay-info", "libdisplay-info")):
            m = re.search(r"dependency\('%s',\s*version:\s*'>=([0-9.]+)'" % re.escape(pkg), text)
            self.assertTrue(m, pkg)
            self.assertGreaterEqual(vtuple(built[lib]), vtuple(m.group(1)), pkg)
        m = re.search(r"dependency\('wlroots-0.20',\s*version:\s*\['>=([0-9.]+)'", text)
        self.assertTrue(m)
        self.assertGreaterEqual(vtuple(built["wlroots"]), vtuple(m.group(1)))
        self.assertTrue(built["wlroots"].startswith("0.20."))


def run(argv, env=None, **kw):
    e = dict(os.environ)
    e.update(env or {})
    return subprocess.run(argv, capture_output=True, text=True, env=e, **kw)


def write(path, text, mode=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)
    if mode:
        os.chmod(path, mode)


FAKE_MESON = r'''#!/bin/bash
# a stand-in for meson: logs what it was asked and fakes an install
echo "meson $*" >> "$FAKE_LOG"
cmd=$1; shift
case "$cmd" in
  setup)
    prefix="" datadir=""
    for a in "$@"; do
      case "$a" in --prefix=*) prefix=${a#--prefix=} ;; --datadir=*) datadir=${a#--datadir=} ;; esac
    done
    bld=$1
    mkdir -p "$bld"
    echo "$prefix" > "$bld/prefix"; echo "$datadir" > "$bld/datadir"
    echo "src=$2 cwd=$PWD pkgpath=$PKG_CONFIG_PATH" >> "$FAKE_LOG"
    ;;
  compile) : ;;
  install)
    bld=$2
    prefix=$(cat "$bld/prefix"); datadir=$(cat "$bld/datadir")
    name=$(basename "$bld")
    mkdir -p "$DESTDIR$prefix/lib/pkgconfig"
    echo x > "$DESTDIR$prefix/lib/lib$name.so.1"
    if [ -n "${FAKE_STRAY:-}" ]; then
      mkdir -p "$DESTDIR/usr/stray"; for i in $(seq 1 "$FAKE_STRAY"); do echo x > "$DESTDIR/usr/stray/f$i"; done
    fi
    if [ -n "$datadir" ]; then
      mkdir -p "$DESTDIR$datadir/libinput"; echo quirk > "$DESTDIR$datadir/libinput/50-test.quirks"
      mkdir -p "$DESTDIR/etc/libinput"; echo stray > "$DESTDIR/etc/libinput/stray.txt"
    fi
    ;;
esac
'''


@unittest.skipUnless(shutil.which("curl") and shutil.which("bash"), "curl and bash needed")
class DepsScript(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="umbdeps-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.names = ["wayland", "libinput", "libdrm", "wlroots"]
        lines = ["# a lock file for the test"]
        self.src = os.path.join(self.tmp, "archives")
        os.makedirs(self.src)
        for n in self.names:
            top = os.path.join(self.tmp, "mk", n + "-1.0")
            lic = "@xf86drm.c" if n == "libdrm" else "LICENSE"
            if n == "libdrm":
                write(os.path.join(top, "xf86drm.c"), "/**\n * \\file xf86drm.c\n */\n\n/*\n * Copyright 1999 Somebody.\n *\n * Permission is hereby granted, free of charge.\n */\n\n#include <stdio.h>\n/* another comment */\n")
            else:
                write(os.path.join(top, "LICENSE"), "licence of %s\n" % n)
            arc = os.path.join(self.src, n + "-1.0.tar.gz")
            subprocess.run(["tar", "-czf", arc, "-C", os.path.join(self.tmp, "mk"), n + "-1.0"], check=True)
            sha = hashlib.sha256(slurp(arc, "rb")).hexdigest()
            lines.append("%s 1.0 %s file://%s %s" % (n, sha, arc, lic))
        self.lock = os.path.join(self.tmp, "test.lock")
        write(self.lock, "\n".join(lines) + "\n")
        self.bin = os.path.join(self.tmp, "bin")
        write(os.path.join(self.bin, "meson"), FAKE_MESON, 0o755)
        write(os.path.join(self.bin, "ninja"), "#!/bin/sh\nexit 0\n", 0o755)
        self.log = os.path.join(self.tmp, "log")
        self.env = {"PATH": self.bin + os.pathsep + os.environ["PATH"], "FAKE_LOG": self.log, "DEPS_CURL_PROTO": "=file"}

    def script(self, *args, env=None):
        e = dict(self.env)
        e.update(env or {})
        return run(["bash", os.path.join(SCRIPTS, "build-umbriel-deps.sh"), "--lock", self.lock, *args], env=e)

    def test_a_build_installs_into_one_prefix_with_the_licences_and_data(self):
        prefix, work, lic = (os.path.join(self.tmp, d) for d in ("prefix", "work", "lic"))
        r = self.script("--prefix", prefix, "--work", work, "--licences", lic)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        for n in self.names:
            self.assertTrue(os.path.isfile(os.path.join(prefix, "lib", "lib%s.so.1" % n)), n)
            self.assertTrue(os.path.isfile(os.path.join(lic, "%s-1.0-LICENSE" % n) if n != "libdrm" else os.path.join(lic, "libdrm-1.0-LICENSE.txt")), n)
        log = slurp(self.log)
        # in the lock file's order, every setup with the same prefix, one libdir, and no downloads by Meson
        order = [m.group(1) for m in re.finditer(r"^meson setup \S*/build/(\S+) ", log, re.M)]
        self.assertEqual(order, self.names)
        for line in re.findall(r"^meson setup .*$", log, re.M):
            self.assertIn("--prefix=" + prefix, line)
            self.assertIn("--libdir=lib", line)
            self.assertIn("--wrap-mode=nodownload", line)         # (nofallback would let libdisplay-info's explicit subproject("v4l-utils") download it)
            self.assertNotIn("nofallback", line)
            self.assertIn("--buildtype=release", line)
        # (the next library is configured to find the earlier ones)
        self.assertIn(prefix + "/lib/pkgconfig", log)
        # libinput's data dir is the placeholder's, so the updater's relocation reaches it
        ph = run(["sh", os.path.join(SCRIPTS, "make-umbriel-release.sh"), "--print-placeholder"]).stdout.strip()
        li = [l for l in log.splitlines() if l.startswith("meson setup") and "/build/libinput " in l][0]
        self.assertIn("--datadir=%s/share" % ph, li)
        self.assertIn("--sysconfdir=/etc", li)
        others = [l for l in log.splitlines() if l.startswith("meson setup") and "/build/libinput " not in l]
        self.assertFalse([l for l in others if "--datadir" in l])
        # (its quirks files were kept apart for the packer; the file outside both prefixes was dropped)
        self.assertTrue(os.path.isfile(os.path.join(prefix, "bundled-data", "share", "libinput", "50-test.quirks")))
        self.assertFalse(os.path.exists(os.path.join(prefix, "bundled-data", "etc")))
        # (libdrm has no licence file: the permission notice of its source is taken)
        notice = slurp(os.path.join(lic, "libdrm-1.0-LICENSE.txt"))
        self.assertIn("Permission is hereby granted", notice)
        self.assertNotIn("another comment", notice)
        self.assertNotIn("/*", notice)
        deps = slurp(os.path.join(lic, "DEPENDENCIES.txt"))
        for n in self.names:
            self.assertIn(n + " 1.0 ", deps)

    def test_many_stray_files_are_reported_not_fatal(self):
        # (a library that installs more than 20 files outside the prefix once killed the script with SIGPIPE, silently)
        prefix = os.path.join(self.tmp, "prefix")
        r = self.script("--prefix", prefix, "--work", os.path.join(self.tmp, "work"), "--only", "wayland", env={"FAKE_STRAY": "45"})
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("45 file(s)", r.stdout)
        self.assertEqual(r.stdout.count("/usr/stray/f"), 20)      # (only the first 20 are listed)
        self.assertTrue(os.path.isfile(os.path.join(prefix, "lib", "libwayland.so.1")))
        self.assertFalse(os.path.exists(os.path.join(prefix, "usr")))

    def test_no_recipe_lets_meson_download(self):
        r = run(["bash", os.path.join(SCRIPTS, "build-umbriel-deps.sh"), "--dry-run"])
        self.assertEqual(r.returncode, 0, r.stderr)
        for block in r.stdout.split("\n\n")[1:]:
            self.assertIn("--wrap-mode=nodownload", block, block.splitlines()[0])
        self.assertNotIn("nofallback", r.stdout)

    def test_libdisplay_infos_recipe(self):
        # its test/meson.build calls subproject('v4l-utils') unconditionally (a git wrap, needing the network and
        # building v4l-utils): only the project's own wrap_mode=nodownload keeps that from happening, and our
        # --wrap-mode must not weaken it
        r = run(["bash", os.path.join(SCRIPTS, "build-umbriel-deps.sh"), "--dry-run", "--only", "libdisplay-info"])
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("--wrap-mode=nodownload", r.stdout)
        self.assertNotIn("v4l", r.stdout)

    def test_pipelines_do_not_die_of_sigpipe(self):
        # under `set -o pipefail` a reader that stops early (head, grep -q, awk exit) fails the pipeline when the
        # writer is still writing: none of those may read a pipe in a script or run block that has pipefail
        bad = []
        files = [os.path.join(SCRIPTS, f) for f in os.listdir(SCRIPTS) if f.endswith(".sh")]
        files += [os.path.join(REPO, ".github", "workflows", f) for f in os.listdir(os.path.join(REPO, ".github", "workflows"))]
        for f in files:
            text = slurp(f)
            if "pipefail" not in text:
                continue
            for n, line in enumerate(text.splitlines(), 1):
                code = line.split("#", 1)[0]
                if re.search(r"\|\s*(head\b|grep\s+-\w*q|grep\s+-m|sed\s+-n\s+\S*q)", code) or re.search(r"\|\s*awk\b.*\bexit\b", code):
                    bad.append("%s:%d: %s" % (os.path.basename(f), n, line.strip()))
        self.assertEqual(bad, [])

    def test_wrong_checksum_builds_nothing(self):
        text = slurp(self.lock)
        sha = re.search(r"wayland 1.0 ([0-9a-f]{64})", text).group(1)
        write(self.lock, text.replace(sha, "0" * 64))
        r = self.script("--prefix", os.path.join(self.tmp, "p"), "--work", os.path.join(self.tmp, "w"))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("sha256", r.stderr)
        self.assertIn(sha, r.stderr)
        self.assertFalse(os.path.exists(self.log), "meson must not run on an archive that failed its checksum")

    def test_a_http_url_or_a_bad_line_is_refused(self):
        env = {"DEPS_CURL_PROTO": "=https"}
        r = self.script("--list", env=env)
        self.assertNotEqual(r.returncode, 0)      # (file:// urls without the test switch)
        write(self.lock, "wayland 1.0 abc http://example.invalid/w.tar.xz COPYING\n")
        r = self.script("--list", env=env)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("sha256", r.stderr)

    def test_verify_only_checks_and_builds_nothing(self):
        r = self.script("--verify-only", "--work", os.path.join(self.tmp, "w"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.count("sha256 ok"), len(self.names))
        self.assertFalse(os.path.exists(self.log))

    def test_dry_run_touches_nothing(self):
        r = self.script("--dry-run", "--prefix", os.path.join(self.tmp, "p"), "--only", "libinput")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("libinput", r.stdout)
        self.assertNotIn("wayland 1.0", r.stdout)
        self.assertFalse(os.path.exists(os.path.join(self.tmp, "p")))
        self.assertFalse(os.path.exists(self.log))

    def test_the_real_lock_file_lists_and_dry_runs(self):
        r = run(["bash", os.path.join(SCRIPTS, "build-umbriel-deps.sh"), "--dry-run"])
        self.assertEqual(r.returncode, 0, r.stderr)
        for n, *_ in read_lock():
            self.assertIn("\n%s " % n, r.stdout)
        # the options that keep the libraries from naming the build folder
        self.assertIn("-Dxkb-config-root=/usr/share/X11/xkb", r.stdout)
        self.assertIn("-Dicon_directory=/usr/share/icons", r.stdout)
        self.assertIn("--libdir=lib", r.stdout)


@unittest.skipUnless(HAVE_CC, "a C compiler and readelf are needed")
class Pack(unittest.TestCase):
    """a program that needs libfoo, which needs libbar, packed, unpacked by the updater's code, moved, run"""
    PH = U.PLACEHOLDER

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="umbpack-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.deps = os.path.join(self.tmp, "deps", "lib")
        os.makedirs(self.deps)
        self.build_libs()

    def cc(self, *args):
        r = run([CC, *args])
        self.assertEqual(r.returncode, 0, r.stderr)

    def build_libs(self, foo_rpath="'$ORIGIN'", bar_rpath=None):
        t = self.tmp
        shutil.rmtree(self.deps)
        os.makedirs(self.deps)
        write(os.path.join(t, "bar.c"), "int bar_value(void) { return 41; }\n")
        write(os.path.join(t, "unused.c"), "int unused_value(void) { return 0; }\n")
        write(os.path.join(t, "foo.c"), textwrap.dedent('''
            #include <stdio.h>
            int bar_value(void);
            const char *foo_datadir(void) { return "%s/share/foo"; }
            int foo_value(void) { return bar_value() + 1; }
            ''' % self.PH))
        write(os.path.join(t, "main.c"), textwrap.dedent('''
            #include <stdio.h>
            #include <string.h>
            const char *foo_datadir(void);
            int foo_value(void);
            int main(int argc, char **argv) {
                if (argc > 1 && !strcmp(argv[1], "maps")) {     /* the files mapped into this process */
                    char line[4096]; FILE *f = fopen("/proc/self/maps", "r");
                    while (f && fgets(line, sizeof line, f)) if (strstr(line, ".so")) fputs(line, stdout);
                    return 0;
                }
                if (argc > 1) { printf("umbriel 1.1.0\\n"); return 0; }
                printf("%s %d\\n", foo_datadir(), foo_value());
                return 0;
            }
            '''))
        bar_flags = ["-Wl,-rpath," + bar_rpath] if bar_rpath else []
        self.cc("-shared", "-fPIC", "-Wl,-soname,libbar.so.2", *bar_flags, "-o", os.path.join(self.deps, "libbar.so.2"), os.path.join(t, "bar.c"))
        self.cc("-shared", "-fPIC", "-Wl,-soname,libunused.so.1", "-o", os.path.join(self.deps, "libunused.so.1"), os.path.join(t, "unused.c"))
        # (a development symlink, as an install makes it: the packer must not need it)
        os.symlink("libbar.so.2", os.path.join(self.deps, "libbar.so"))
        self.cc("-shared", "-fPIC", "-Wl,-soname,libfoo.so.1", "-Wl,--enable-new-dtags", "-Wl,-rpath," + foo_rpath.strip("'"),
                "-o", os.path.join(self.deps, "libfoo.so.1"), os.path.join(t, "foo.c"), "-L" + self.deps, "-lbar", "-Wl,-rpath-link," + self.deps)
        os.symlink("libfoo.so.1", os.path.join(self.deps, "libfoo.so"))

    def build_exe(self, rpath, new_dtags=True):
        exe = os.path.join(self.tmp, "stage" + self.PH, "bin", "umbriel")
        os.makedirs(os.path.dirname(exe), exist_ok=True)
        self.cc(os.path.join(self.tmp, "main.c"), "-o", exe, "-L" + self.deps, "-lfoo", "-Wl,-rpath-link," + self.deps,
                "-Wl,--enable-new-dtags" if new_dtags else "-Wl,--disable-new-dtags", "-Wl,-rpath," + rpath)
        write(os.path.join(self.tmp, "stage" + self.PH, "bin", "start-umbriel"), "#!/bin/sh\nexec %s/bin/umbriel \"$@\"\n" % self.PH, 0o755)
        write(os.path.join(self.tmp, "stage" + self.PH, "share", "umbriel", "config.toml"), "# config\n")
        write(os.path.join(self.tmp, "stage" + self.PH, "share", "foo", "data"), "data the library's compiled-in path names\n")
        write(os.path.join(self.tmp, "src", "LICENSE"), "MIT License\n")
        return exe

    def pack(self, *extra, out=None):
        out = out or os.path.join(self.tmp, "out")
        return run(["sh", os.path.join(SCRIPTS, "make-umbriel-release.sh"), "--stage", os.path.join(self.tmp, "stage"), "--version", "1.1.0",
                    "--source", os.path.join(self.tmp, "src"), "--source-url", "https://example.invalid/umbriel", "--commit", "abc123",
                    "--out", out, *extra])

    def unpack(self, out=None):
        out = out or os.path.join(self.tmp, "out")
        arch = os.path.join(out, "umbriel-1.1.0-%s.tar.xz" % os.uname().machine)
        dest = os.path.join(self.tmp, "unpack")
        shutil.rmtree(dest, ignore_errors=True)
        os.makedirs(dest)
        return U.safe_extract(arch, dest, "umbriel-1.1.0", 1 << 30, "tar.xz")

    def test_needed_libraries_are_bundled_and_nothing_else(self):
        self.build_exe("$ORIGIN/../lib")
        r = self.pack("--bundle-needed", self.deps, "--no-patchelf", "--forbid", self.tmp + "/deps")
        self.assertEqual(r.returncode, 0, r.stderr)
        tree = self.unpack()
        libs = sorted(os.listdir(os.path.join(tree, "lib")))
        self.assertEqual(libs, ["libbar.so.2", "libfoo.so.1"])          # libfoo (needed) and libbar (needed by libfoo): not libunused, not the dev links
        self.assertFalse(any(os.path.islink(os.path.join(tree, "lib", l)) for l in libs))
        self.assertTrue(os.path.isfile(os.path.join(tree, "LICENSE")))
        self.assertIn("abc123", slurp(os.path.join(tree, "SOURCE")))

    def test_libc_min_is_what_the_files_ask_for(self):
        self.build_exe("$ORIGIN/../lib")
        self.assertEqual(self.pack("--bundle-needed", self.deps, "--no-patchelf").returncode, 0)
        meta = slurp(os.path.join(self.tmp, "out", "umbriel-1.1.0-%s.json" % os.uname().machine))
        m = re.search(r'"libc_min": "([0-9.]*)"', meta)
        self.assertTrue(m and m.group(1), meta)
        # (the newest GLIBC_ version of the dynamic symbols of the program, as readelf shows it)
        exe = os.path.join(self.tmp, "stage" + self.PH, "bin", "umbriel")
        asked = re.findall(r"GLIBC_([0-9.]+)", run(["readelf", "--dyn-syms", "-W", exe]).stdout)
        self.assertTrue(asked)
        self.assertEqual(vtuple(m.group(1)), max(vtuple(a) for a in asked))
        self.assertIn("glibc %s" % m.group(1), slurp(os.path.join(self.unpack(), "SOURCE")))

    def test_it_survives_relocation_and_the_build_folder_going_away(self):
        self.build_exe("$ORIGIN/../lib")
        self.assertEqual(self.pack("--bundle-needed", self.deps, "--no-patchelf").returncode, 0)
        tree = self.unpack()
        real = os.path.join(self.tmp, "home", "user", ".local", "share", "parallax", "umbriel", "versions", "1.1.0")
        os.makedirs(os.path.dirname(real))
        os.rename(tree, real)
        U.relocate(real, real)
        shutil.rmtree(os.path.join(self.tmp, "deps"))                   # the build's libraries are gone
        exe = os.path.join(real, "bin", "umbriel")
        env = {k: v for k, v in os.environ.items() if k != "LD_LIBRARY_PATH"}
        r = subprocess.run([exe], capture_output=True, text=True, env=env)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.strip(), "%s/share/foo 42" % real)     # data dir rewritten inside the library; bar found through foo
        # the way the updater's own smoke test sees it: the version answers and no library is missing
        outcome, why = U.smoke_test(real, "1.1.0", os.path.join(self.tmp, "no-config.toml"))
        self.assertEqual((outcome, why), ("ok", ""))
        # (every bundled library is loaded from the tree, none from the build folder)
        r = subprocess.run([exe, "maps"], capture_output=True, text=True, env=env)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(os.path.join(real, "lib", "libfoo.so.1"), r.stdout)
        self.assertIn(os.path.join(real, "lib", "libbar.so.2"), r.stdout)
        self.assertNotIn(os.path.join(self.tmp, "deps"), r.stdout)
        # a second move (rollback, a new version folder) works the same way: only the placeholder was ever rewritten
        self.assertNotIn(self.PH.encode(), slurp(os.path.join(real, "lib", "libfoo.so.1"), "rb"))

    def test_relative_paths_work_as_the_workflow_passes_them(self):
        # (the workflow runs the packer from the work folder with --source src and --out dist: the script changes
        # directory while it works, so every path must be made absolute first; run 6 failed on `cp src/LICENSE`)
        self.build_exe("$ORIGIN/../lib")
        r = run(["sh", os.path.join(SCRIPTS, "make-umbriel-release.sh"), "--stage", "stage", "--version", "1.1.0",
                 "--source", "src", "--source-url", "https://example.invalid/umbriel", "--commit", "abc123",
                 "--out", "relout", "--bundle-needed", self.deps, "--no-patchelf"], cwd=self.tmp)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertTrue(os.path.exists(os.path.join(self.tmp, "relout", "umbriel-1.1.0-%s.tar.xz" % os.uname().machine)))

    def test_the_tarball_check_passes_a_good_pack_and_sees_a_forbidden_string(self):
        self.build_exe("$ORIGIN/../lib")
        self.assertEqual(self.pack("--bundle-needed", self.deps, "--no-patchelf").returncode, 0)
        arch = os.path.join(self.tmp, "out", "umbriel-1.1.0-%s.tar.xz" % os.uname().machine)
        tool = os.path.join(HERE, "check_umbriel_tarball.py")
        big = ["--max-total", str(1 << 30)]          # (a tiny test archive compresses worse than the updater's 8x cap allows)
        r = run(["python3", "-I", tool, arch, "1.1.0", *big, "--forbid", os.path.join(self.tmp, "nowhere")])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("0 problem(s)", r.stdout)
        self.assertIn("libfoo.so.1", r.stdout)                         # (the compiled-in path into the tree was found and exists)
        self.assertNotIn("warning: lib/libfoo.so.1", r.stdout)
        self.assertIn("checked against ldd", r.stdout)                 # (a real library list was had, ldd's or the loader's trace)
        r = run(["python3", "-I", tool, arch, "1.1.0", *big, "--forbid", "foo_value"])
        self.assertEqual(r.returncode, 1)
        self.assertIn("contains foo_value", r.stdout)
        r = run(["python3", "-I", tool, arch, "9.9.9", *big])
        self.assertNotEqual(r.returncode, 0)

    def test_absolute_rpath_is_refused(self):
        self.build_exe(os.path.join(self.tmp, "deps", "lib"))            # what a build leaves when nobody fixes it
        r = self.pack("--bundle-needed", self.deps, "--no-patchelf")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("not relative to $ORIGIN", r.stderr)
        self.assertFalse(os.path.exists(os.path.join(self.tmp, "out", "umbriel-1.1.0-%s.tar.xz" % os.uname().machine)))

    def test_dt_rpath_is_refused(self):
        self.build_exe("$ORIGIN/../lib", new_dtags=False)                # DT_RPATH: searched before LD_LIBRARY_PATH, deprecated
        r = self.pack("--bundle-needed", self.deps, "--no-patchelf")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("DT_RPATH", r.stderr)

    def test_a_bundled_library_nothing_can_find_is_refused(self):
        self.build_exe("$ORIGIN/../elsewhere")
        r = self.pack("--bundle-needed", self.deps, "--no-patchelf")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("leads to lib/", r.stderr)

    def test_a_library_with_the_wrong_runpath_is_refused(self):
        self.build_libs(foo_rpath="/nowhere/lib")
        self.build_exe("$ORIGIN/../lib")
        r = self.pack("--bundle-needed", self.deps, "--no-patchelf")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("libfoo.so.1", r.stderr)

    def test_the_build_prefix_left_in_a_file_is_refused(self):
        self.build_exe("$ORIGIN/../lib")
        write(os.path.join(self.tmp, "stage" + self.PH, "share", "umbriel", "leak.txt"), "see /opt/umbriel-deps/lib\n")
        r = self.pack("--bundle-needed", self.deps, "--no-patchelf", "--forbid", "/opt/umbriel-deps")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("/opt/umbriel-deps", r.stderr)
        self.assertIn("leak.txt", r.stderr)

    def test_data_and_licences_go_in(self):
        self.build_exe("$ORIGIN/../lib")
        write(os.path.join(self.tmp, "data", "share", "libinput", "50-x.quirks"), "[x]\n")
        write(os.path.join(self.tmp, "lic", "wayland-1.24.0-COPYING"), "MIT\n")
        write(os.path.join(self.tmp, "lic", "DEPENDENCIES.txt"), "wayland 1.24.0\n")
        r = self.pack("--bundle-needed", self.deps, "--no-patchelf", "--bundle-data", os.path.join(self.tmp, "data", "share", "libinput") + "=share/libinput",
                      "--licence-dir", os.path.join(self.tmp, "lic"))
        self.assertEqual(r.returncode, 0, r.stderr)
        tree = self.unpack()
        self.assertTrue(os.path.isfile(os.path.join(tree, "share", "libinput", "50-x.quirks")))
        self.assertTrue(os.path.isfile(os.path.join(tree, "licenses", "wayland-1.24.0-COPYING")))
        self.assertTrue(os.path.isfile(os.path.join(tree, "licenses", "DEPENDENCIES.txt")))
        r = self.pack("--bundle-data", os.path.join(self.tmp, "data") + "=/etc", out=os.path.join(self.tmp, "out2"))
        self.assertNotEqual(r.returncode, 0)

    @unittest.skipUnless(shutil.which("patchelf"), "patchelf needed")
    def test_patchelf_turns_a_leaked_build_rpath_into_a_relative_runpath(self):
        self.build_libs(foo_rpath=os.path.join(self.tmp, "deps", "lib"))
        self.build_exe(os.path.join(self.tmp, "deps", "lib"), new_dtags=False)
        r = self.pack("--bundle-needed", self.deps, "--forbid", self.tmp + "/deps")
        self.assertEqual(r.returncode, 0, r.stderr)
        tree = self.unpack()
        dyn = run(["readelf", "-d", os.path.join(tree, "bin", "umbriel")]).stdout
        self.assertIn("(RUNPATH)", dyn)
        self.assertNotIn("(RPATH)", dyn)
        self.assertIn("[$ORIGIN/../lib]", dyn)
        self.assertIn("[$ORIGIN]", run(["readelf", "-d", os.path.join(tree, "lib", "libfoo.so.1")]).stdout)


@unittest.skipUnless(HAVE_CC, "a C compiler and readelf are needed")
class BuildPathLeaks(unittest.TestCase):
    """a build path in an ELF file: found and explained, stripped, or cleared where it is dead bytes"""
    NEEDLE = "/umbtest-deps"
    TOOL = os.path.join(SCRIPTS, "elf-strings.py")

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="umbleak-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        # (compiled in a folder whose name holds the needle: DW_AT_comp_dir and the file names in .debug_*,
        # a literal in .rodata, and a run path)
        self.src = os.path.join(self.tmp, "umbtest-deps", "src")
        os.makedirs(self.src)
        write(os.path.join(self.src, "leak.c"), 'const char *where(void) { return "%s/share/x"; }\nint v(void) { return 1; }\n' % self.NEEDLE)
        self.lib = os.path.join(self.tmp, "libleak.so.1")
        r = run([CC, "-g", "-shared", "-fPIC", "-Wl,-soname,libleak.so.1", "-Wl,--enable-new-dtags", "-Wl,-rpath," + self.NEEDLE + "/lib",
                 "-o", self.lib, os.path.join(self.src, "leak.c")], cwd=self.src)
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_explain_names_each_place(self):
        r = run(["python3", "-I", self.TOOL, "explain", self.NEEDLE, self.lib])
        self.assertEqual(r.returncode, 0, r.stderr)
        for where in (".rodata", ".debug_", ".dynstr"):
            self.assertIn(where, r.stdout)
        self.assertIn("referred to by a dynamic entry", r.stdout)       # (the live run path)
        self.assertIn("share/x", r.stdout)                              # (the text around the literal)

    def _pack(self, *extra):
        stage = os.path.join(self.tmp, "stage" + U.PLACEHOLDER)
        os.makedirs(os.path.join(stage, "bin"), exist_ok=True)
        write(os.path.join(stage, "bin", "umbriel"), "#!/bin/sh\necho umbriel 1.1.0\n", 0o755)
        write(os.path.join(self.tmp, "srcdir", "LICENSE"), "MIT\n")
        shutil.copy(self.lib, os.path.join(self.tmp, "dep.so"))
        return run(["sh", os.path.join(SCRIPTS, "make-umbriel-release.sh"), "--stage", os.path.join(self.tmp, "stage"), "--version", "1.1.0",
                    "--source", os.path.join(self.tmp, "srcdir"), "--source-url", "u", "--commit", "c", "--out", os.path.join(self.tmp, "out"),
                    "--no-patchelf", "--libc-min", "2.36", "--bundle", self.tmp, *extra])

    def test_the_packer_explains_a_leak(self):
        r = self._pack("--no-strip", "--forbid", self.NEEDLE)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("forbidden string", r.stderr)
        self.assertIn("libleak.so.1", r.stderr)
        self.assertIn(".debug_", r.stderr)
        self.assertIn(".rodata", r.stderr)
        self.assertIn("RUNPATH", r.stderr)

    def test_stripping_removes_the_debug_info_but_not_a_literal(self):
        r = self._pack("--forbid", self.NEEDLE)                         # (stripped by default)
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn(".debug_", r.stderr)                           # no build path in debug info any more
        self.assertIn(".rodata", r.stderr)                              # (a literal is the program's own, and is reported)
        self.assertIn("RUNPATH", r.stderr)

    def test_a_clean_library_is_stripped_and_packed(self):
        write(os.path.join(self.tmp, "clean.c"), "int clean(void) { return 1; }\n")
        self.assertEqual(run([CC, "-g", "-shared", "-fPIC", "-Wl,-soname,libclean.so.1", "-Wl,--enable-new-dtags", "-Wl,-rpath,$ORIGIN",
                              "-o", os.path.join(self.tmp, "libclean.so.1"), os.path.join(self.tmp, "clean.c")]).returncode, 0)
        os.unlink(self.lib)
        self.lib = os.path.join(self.tmp, "libclean.so.1")
        r = self._pack("--forbid", self.NEEDLE)
        self.assertEqual(r.returncode, 0, r.stderr)
        arch = os.path.join(self.tmp, "out", "umbriel-1.1.0-%s.tar.xz" % os.uname().machine)
        dest = os.path.join(self.tmp, "unpack")
        os.makedirs(dest)
        tree = U.safe_extract(arch, dest, "umbriel-1.1.0", 1 << 30, "tar.xz")
        sections = run(["readelf", "-S", "-W", os.path.join(tree, "lib", "libclean.so.1")]).stdout
        self.assertNotIn(".debug_", sections)
        self.assertNotIn(".symtab", sections)

    def retarget_runpath(self, path):
        """what patchelf leaves: DT_RUNPATH made to point at another string, the old text still in .dynstr"""
        import struct
        spec2 = importlib.util.spec_from_file_location("elf_strings", os.path.join(SCRIPTS, "elf-strings.py"))
        E = importlib.util.module_from_spec(spec2)
        spec2.loader.exec_module(E)
        d = bytearray(slurp(path, "rb"))
        secs = E.sections(d)
        dyn = next(s for s in secs if s["name"] == ".dynamic")
        ds = next(s for s in secs if s["name"] == ".dynstr")
        soname = None
        for i in range(dyn["size"] // 16):
            tag, val = struct.unpack_from("<qQ", d, dyn["off"] + i * 16)
            if tag == E.DT_SONAME:
                soname = val
        for i in range(dyn["size"] // 16):
            tag, val = struct.unpack_from("<qQ", d, dyn["off"] + i * 16)
            if tag == E.DT_RUNPATH:
                struct.pack_into("<qQ", d, dyn["off"] + i * 16, tag, soname)
        with open(path, "wb") as f:
            f.write(d)

    def test_dead_run_path_bytes_are_cleared_and_live_ones_are_not(self):
        live = os.path.join(self.tmp, "live.so")
        shutil.copy(self.lib, live)
        dead = os.path.join(self.tmp, "dead.so")
        shutil.copy(self.lib, dead)
        self.retarget_runpath(dead)
        r = run(["python3", "-I", self.TOOL, "scrub", self.NEEDLE, dead, live])
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("dead.so", r.stdout)
        self.assertNotIn("live.so", r.stdout)                            # (the live run path is not touched)
        self.assertIn(self.NEEDLE.encode() + b"/lib", slurp(live, "rb"))
        # in the dead one only the literal in .rodata is left (a program's own string, not for a tool to edit)
        out = run(["python3", "-I", self.TOOL, "explain", self.NEEDLE, dead]).stdout
        self.assertNotIn(".dynstr", out)
        self.assertIn(".rodata", out)
        # and the library is still a good library
        self.assertEqual(run(["readelf", "-d", dead]).returncode, 0)
        self.assertIn("libleak.so.1", run(["readelf", "-d", dead]).stdout)


@unittest.skipUnless(shutil.which("python3"), "python3 needed")
class CheckLibs(unittest.TestCase):
    """scripts/check-umbriel-libs.py: reads the floors from a meson.build, asks pkg-config"""
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="umbchk-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        write(os.path.join(self.tmp, "meson.build"), textwrap.dedent("""
            wayland_server_dep = dependency('wayland-server', version: '>=1.24')
            wlroots_dep = dependency('wlroots-0.20', version: ['>=0.20.1', '<0.21.0'])
            cairo_dep = dependency('cairo')
            jemalloc_dep = dependency('jemalloc', required: jemalloc_option)
            lcms2_dep = dependency('lcms2', required: get_option('lcms2'))
            tracy_dep = dependency('tracy', required: get_option('tracy'))
            """))
        self.versions = {"wayland-server": "1.24.0", "wlroots-0.20": "0.20.1", "cairo": "1.18.4"}

    def pkg_config(self, versions):
        body = ["#!/bin/sh", 'case "$1" in', "--modversion) case \"$2\" in"]
        for k, v in versions.items():
            body.append("  %s) echo %s; exit 0;;" % (k, v))
        body += ["  *) exit 1;; esac;;", "esac"]
        path = os.path.join(self.tmp, "pkg-config")
        write(path, "\n".join(body) + "\n", 0o755)
        return path

    def check(self, versions):
        pc = self.pkg_config(versions)
        return run(["python3", "-I", os.path.join(SCRIPTS, "check-umbriel-libs.py"), os.path.join(self.tmp, "meson.build")], env={"PKG_CONFIG": pc})

    def test_all_met(self):
        r = self.check(self.versions)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("ok", r.stdout)
        self.assertNotIn("tracy", r.stdout)        # optional ones (required: ...) are not demanded
        self.assertNotIn("jemalloc", r.stdout)

    def test_too_old_and_missing_and_too_new(self):
        r = self.check(dict(self.versions, **{"wayland-server": "1.23.1"}))
        self.assertEqual(r.returncode, 1)
        self.assertIn("TOO OLD", r.stdout)
        self.assertIn("wayland-server", r.stdout)
        v = dict(self.versions)
        del v["cairo"]
        r = self.check(v)
        self.assertEqual(r.returncode, 1)
        self.assertIn("MISSING", r.stdout)
        r = self.check(dict(self.versions, **{"wlroots-0.20": "0.21.0"}))
        self.assertEqual(r.returncode, 1)
        self.assertIn("TOO NEW", r.stdout)

    def test_the_real_umbriel_meson_build_parses(self):
        meson = os.path.join(REPO, "..", "umbriel-src", "meson.build")
        if not os.path.isfile(meson):
            self.skipTest("no umbriel-src checkout")
        r = run(["python3", "-I", os.path.join(SCRIPTS, "check-umbriel-libs.py"), "--list", meson])
        self.assertEqual(r.returncode, 0, r.stderr)
        for pkg in ("wayland-server", "wayland-protocols", "xkbcommon", "libinput", "libeis-1.0", "libdrm", "libdisplay-info", "wlroots-0.20"):
            self.assertIn(pkg, r.stdout)


if __name__ == "__main__":
    unittest.main()
