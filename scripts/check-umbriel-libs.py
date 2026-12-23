#!/usr/bin/env python3
"""Checks that the libraries a build of Umbriel needs are there, at the versions its meson.build asks
for, as pkg-config sees them (so with PKG_CONFIG_PATH already pointing at the prefix the bundled
libraries were built into). It reads the floors from the source it is about to build, so nothing
here can fall behind a new Umbriel tag.

    check-umbriel-libs.py MESON_BUILD [MESON_BUILD ...]      exit 0, or 1 if one is missing / too old / too new
    check-umbriel-libs.py --list MESON_BUILD [...]           only print what is asked, no pkg-config

Dependencies with `required:` (optional ones, or ones a feature option decides) are not demanded.
`PKG_CONFIG` names another pkg-config program (the tests use a stand-in).
"""
import os
import re
import subprocess
import sys


def calls(text):
    """(name, args text) of every dependency('name', ...) call (not declare_dependency)"""
    out = []
    for m in re.finditer(r"(?<![A-Za-z_])dependency\(", text):
        i, depth, quote = m.end(), 1, None
        while i < len(text) and depth:
            c = text[i]
            if quote:
                if c == quote:
                    quote = None
            elif c in "'\"":
                quote = c
            elif c == "(":
                depth += 1
            elif c == ")":
                depth -= 1
            i += 1
        args = text[m.end():i - 1]
        n = re.match(r"\s*'([^']+)'", args)
        if n:
            out.append((n.group(1), args[n.end():]))
    return out


def requirements(path):
    with open(path, encoding="utf-8") as f:
        text = re.sub(r"#[^\n]*", "", f.read())
    reqs = {}
    for name, rest in calls(text):
        if re.search(r"\brequired\s*:", rest):
            continue
        v = re.search(r"\bversion\s*:\s*(\[[^\]]*\]|'[^']*')", rest)
        constraints = []
        if v:
            for op, ver in re.findall(r"'\s*(>=|<=|>|<|==|=)?\s*([0-9][0-9A-Za-z.]*)\s*'", v.group(1)):
                constraints.append((op or "==", ver))
        reqs.setdefault(name, [])
        reqs[name] += [c for c in constraints if c not in reqs[name]]
    return reqs


def vt(v):
    return tuple(int(x) for x in re.findall(r"\d+", v))


def holds(have, op, want):
    a, b = vt(have), vt(want)
    return {">=": a >= b, "<=": a <= b, ">": a > b, "<": a < b, "==": a == b, "=": a == b}[op]


def main(argv):
    listing = False
    if argv and argv[0] == "--list":
        listing, argv = True, argv[1:]
    if not argv:
        print(__doc__, file=sys.stderr)
        return 2
    reqs = {}
    for p in argv:
        for k, v in requirements(p).items():
            reqs.setdefault(k, [])
            reqs[k] += [c for c in v if c not in reqs[k]]
    pc = os.environ.get("PKG_CONFIG", "pkg-config")
    bad = 0
    for name in sorted(reqs):
        want = ", ".join(op + ver for op, ver in reqs[name]) or "any"
        if listing:
            print("%-22s %s" % (name, want))
            continue
        try:
            r = subprocess.run([pc, "--modversion", name], capture_output=True, text=True)
        except OSError as e:
            print("pkg-config can't be run: %s" % e, file=sys.stderr)
            return 2
        have = r.stdout.strip() if r.returncode == 0 else None
        if not have:
            print("MISSING %-22s (needs %s)" % (name, want))
            bad += 1
            continue
        failed = [(op, ver) for op, ver in reqs[name] if not holds(have, op, ver)]
        if not failed:
            print("ok      %-22s %s (%s)" % (name, have, want))
            continue
        bad += 1
        too_new = any(op in ("<", "<=", "==", "=") for op, _ in failed)
        print("%s %-22s %s (needs %s)" % ("TOO NEW" if too_new else "TOO OLD", name, have, want))
    if bad and not listing:
        msg = "%d librar%s missing or at the wrong version for this Umbriel (above)" % (bad, "y is" if bad == 1 else "ies are")
        print(("::error::" if os.environ.get("GITHUB_ACTIONS") else "") + msg, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
