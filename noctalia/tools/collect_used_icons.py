#!/usr/bin/env python3
"""Collect icon names (Tabler names + semantic aliases) referenced by the code.

Heuristic: every string literal in src/lib/example config/json that equals a Tabler
icon name or an alias key. Output: JSON {used_name: tabler_name} (alias resolved).
"""
import json, re, subprocess, sys, pathlib
root = pathlib.Path(__file__).resolve().parent.parent
tabler = json.load(open(root/'lib/assets/fonts/tabler.json'))
src = (root/'lib/render/text/glyph_registry.cpp').read_text()
aliases = dict(re.findall(r'\{"([^"]+)",\s*"([^"]+)"\}', src[src.index('kAliases'):src.index('// clang-format on')]))
files = subprocess.check_output(['git','ls-files','src','lib','example.toml'],cwd=root,text=True).split()
skip = ('lib/assets/fonts/','lib/render/text/glyph_registry.cpp')
lit = re.compile(r'"([a-z][a-z0-9\-]*)"')
used = {}
for f in files:
    if f.startswith(skip) or not f.endswith(('.cpp','.h','.toml','.json','.mdx')): continue
    for m in lit.findall((root/f).read_text(errors='ignore')):
        if m in aliases: used[m] = aliases[m]
        elif m in tabler: used[m] = m
for a,t in aliases.items(): used.setdefault(a,t)  # aliases are all considered used
print(json.dumps(dict(sorted(used.items())),indent=1))
