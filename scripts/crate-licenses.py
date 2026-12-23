#!/usr/bin/env python3
"""The Rust crates the shell is built from, with versions and licences, from Cargo.lock's graph.

    python3 scripts/crate-licenses.py [OUT]        (default: debian/third-party-crates.txt)

Uses `cargo metadata --locked --offline` (the crates must be in cargo's cache: build first). The
program is one statically linked binary, so the licences of what is inside it travel with the
package (debian/copyright points at this file).
"""
import json, os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
bar = os.path.join(ROOT, "parallax", "native", "bar")
out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "debian", "third-party-crates.txt")
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--manifest-path",
     os.path.join(bar, "Cargo.toml")], text=True))
root_id = meta["resolve"]["root"]
pk = {p["id"]: p for p in meta["packages"]}
# (only what the default build links: the root's dependency closure, normal and build edges alike)
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
seen, todo = set(), [root_id]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"]]
rows = sorted((pk[i]["name"], pk[i]["version"], pk[i].get("license") or "(no licence field: see its source)",
               pk[i].get("repository") or "") for i in seen if i != root_id)
with open(out, "w", encoding="utf-8") as f:
    f.write("Rust crates in the Parallax shell (parallax-bar), from Cargo.lock: name version licence repository\n")
    f.write("(build tools such as proc-macros are listed too; a crate in this list may not end up in the program)\n\n")
    for r in rows:
        f.write("%s %s  %s  %s\n" % r)
print("%d crates -> %s" % (len(rows), out))
