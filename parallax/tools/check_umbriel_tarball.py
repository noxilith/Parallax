#!/usr/bin/env python3
"""Checks a packed Umbriel release the way the updater will meet it: unpacked with the updater's own
safe extractor, moved to a folder that is not where it was built, its placeholder prefix rewritten
by the updater's own `relocate`, and run there. Used by the release workflow after the pack step,
with the build prefix of the libraries moved out of the way, so a library found through a build path
instead of the tarball's own lib/ is a failure here and not on somebody's computer.

    check_umbriel_tarball.py ARCHIVE VERSION [--forbid STRING]... [--no-run] [--max-total BYTES]

What is checked:
  * the archive passes the updater's extraction rules (no absolute links, no set-id files, unpacked size
    at most 8 times the archive's, as the updater caps it unless --max-total says otherwise)
  * after relocation `bin/umbriel --version` says VERSION, `ldd` shows no missing library, and every file
    of lib/ is the one `ldd` loads for its name (not a system library of the same soname)
  * every ELF file has a RUNPATH made of $ORIGIN-relative entries only, and no DT_RPATH
  * no ELF file's dynamic section, and no file at all, contains a --forbid string
  * every path into the tree that is compiled into a program or library (a string that starts with
    the install folder after relocation) is listed; one that does not exist in the tree is a warning
    (a compiled-in path to an optional file is normal; to a missing data folder it is not)
Exit 0 when good, 1 otherwise.
"""
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("umbriel_update", os.path.join(HERE, "..", "shell", "scripts", "umbriel_update.py"))
U = importlib.util.module_from_spec(spec)
sys.modules["umbriel_update"] = U
spec.loader.exec_module(U)


def is_elf(path):
    try:
        with open(path, "rb") as f:
            return f.read(4) == b"\x7fELF"
    except OSError:
        return False


def main(argv):
    forbid, run_it, pos, max_total = [], True, [], None
    it = iter(argv)
    for a in it:
        if a == "--forbid":
            forbid.append(next(it))
        elif a == "--max-total":
            max_total = int(next(it))
        elif a == "--no-run":
            run_it = False
        else:
            pos.append(a)
    if len(pos) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    archive, version = pos
    fmt = "tar.zst" if archive.endswith(".zst") else "tar.xz"
    problems, warnings = [], []
    work = tempfile.mkdtemp(prefix="umbriel-check-")
    try:
        unpack = os.path.join(work, "unpack")
        os.makedirs(unpack)
        tree = U.safe_extract(archive, unpack, "umbriel-" + version, max_total or os.path.getsize(archive) * U.EXTRACT_FACTOR, fmt)
        real = os.path.join(work, "home", "user", ".local", "share", "parallax", "umbriel", "versions", version)
        os.makedirs(os.path.dirname(real))
        os.rename(tree, real)
        U.relocate(real, real)
        print("unpacked and relocated to", real)

        elfs = []
        for d, _dirs, files in os.walk(real):
            for n in files:
                p = os.path.join(d, n)
                if not os.path.islink(p) and is_elf(p):
                    elfs.append(p)
        if not elfs:
            problems.append("no ELF file in the tarball")
        for p in elfs:
            rel = os.path.relpath(p, real)
            dyn = subprocess.run(["readelf", "-d", p], capture_output=True, text=True).stdout
            if "(RPATH)" in dyn:
                problems.append("%s has DT_RPATH" % rel)
            for e in re.findall(r"\((?:RUNPATH)\)[^\[]*\[([^\]]*)\]", dyn):
                for ent in e.split(":"):
                    if not ent.startswith(("$ORIGIN", "${ORIGIN}")):
                        problems.append("%s: run path entry %r is not relative to $ORIGIN" % (rel, ent))
            with open(p, "rb") as f:
                data = f.read()
            for s in forbid:
                if s.encode() in data:
                    problems.append("%s contains %s" % (rel, s))
            if U.PLACEHOLDER.encode() in data:
                problems.append("%s still has the placeholder prefix after relocation" % rel)
            # (the paths compiled in that point into the tree)
            for m in set(re.findall(re.escape(real.encode()) + rb"[^\x00]*", data)):
                path = m.decode("utf-8", "replace")
                if not os.path.exists(path):
                    warnings.append("%s names %s, which is not in the tree" % (rel, path))
                else:
                    print("  %s names %s" % (rel, os.path.relpath(path, real)))
        for d, _dirs, files in os.walk(real):
            for n in files:
                p = os.path.join(d, n)
                if os.path.islink(p) or is_elf(p):
                    continue
                with open(p, "rb") as f:
                    data = f.read()
                for s in forbid:
                    if s.encode() in data:
                        problems.append("%s contains %s" % (os.path.relpath(p, real), s))
        if run_it:
            try:
                outcome, why = U.smoke_test(real, version, os.path.join(work, "no-config.toml"))
                print("smoke test: %s %s" % (outcome, why))
            except U.UpdateError as e:
                problems.append("smoke test: %s" % e)
            # (every library loaded by the program comes from the tree or from the system, never from a build folder)
            exe = os.path.join(real, "bin", "umbriel")
            env = {k: v for k, v in os.environ.items() if k != "LD_LIBRARY_PATH"}
            r = subprocess.run(["ldd", exe], capture_output=True, text=True, env=env)
            trace = r.stdout
            if "=>" not in trace:
                # (an ldd that gives no list, as in some sandboxes: the dynamic loader's own trace mode is what ldd runs)
                env2 = dict(env, LD_TRACE_LOADED_OBJECTS="1")
                r2 = subprocess.run([exe], capture_output=True, text=True, env=env2)
                if "=>" in r2.stdout:
                    trace = r2.stdout
            # (ldd prints the path as the loader built it, `$ORIGIN` replaced and not tidied: .../bin/../lib/libx.so.1.
            # Compare real paths, not strings.)
            loaded = {}
            for line in trace.splitlines():
                m = re.match(r"\s*(\S+) => (\S+)", line)
                if m:
                    loaded[m.group(1)] = m.group(2)
                if "=>" in line and "not found" in line:
                    problems.append("ldd: %s" % line.strip())
            for name, path in loaded.items():
                for s_ in forbid:
                    if os.path.realpath(path).startswith(s_) or path.startswith(s_):
                        problems.append("ldd: %s is loaded from %s" % (name, path))
            bundled = sorted(os.listdir(os.path.join(real, "lib"))) if os.path.isdir(os.path.join(real, "lib")) else []
            if loaded:
                libdir = os.path.realpath(os.path.join(real, "lib"))
                for name in bundled:
                    got = loaded.get(name)
                    if got is None:
                        problems.append("lib/%s is bundled but the program does not load it (ldd lists no %s)" % (name, name))
                    elif os.path.realpath(got) != os.path.join(libdir, name):
                        problems.append("lib/%s is bundled but ldd loads %s from %s, not from the tree" % (name, name, got))
                print("bundled: %d file(s), checked against ldd" % len(bundled))
            elif bundled:
                warnings.append("no library list could be had here: which libraries are loaded was not checked")
            bad_ld = [p_ for p_ in problems if p_.startswith(("ldd:", "lib/"))]
            if bad_ld:
                # (what the next person needs to see, whatever it was)
                print("---- raw ldd (exit %s) ----\n%s%s" % (r.returncode, r.stdout, r.stderr))
                print("---- loaded, as parsed ----")
                for k_, v_ in sorted(loaded.items()):
                    print("  %s -> %s" % (k_, v_))
                for p in elfs:
                    print("---- readelf -d %s ----" % os.path.relpath(p, real))
                    print(subprocess.run(["readelf", "-d", p], capture_output=True, text=True).stdout)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    for w in sorted(set(warnings)):
        print("warning:", w)
    for p in problems:
        print("PROBLEM:", p)
    print("%s: %d problem(s), %d warning(s)" % (os.path.basename(archive), len(problems), len(set(warnings))))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
