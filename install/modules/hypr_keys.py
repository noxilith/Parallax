#!/usr/bin/env python3
"""Reads Monolith's key map (config/niri/config/keybinds.kdl, niri's KDL format, the one place
Monolith's keybinds are written down). umbriel_keys.py turns it into Umbriel's keybinds.

    niri_binds(path)         every bind: (key, props, action words, the line)
    command_of(words, cmd)   a spawn's command line, `monolith` pointed at its full path

(This file used to also write Hyprland's binds; that went with Hyprland. The name stays until
the key map gets a format of its own.)
"""
import re
import shlex

bind_re = re.compile(r"^\s*([A-Za-z0-9_+]+)((?:\s+[a-z-]+=(?:\"[^\"]*\"|\S+))*)\s*\{\s*(.*?);?\s*\}\s*$")


SECTION = re.compile(r"^\s*//\s*──\s*(.+?)\s*─*\s*$")


def niri_binds(path, sections=None):
    """Every bind in a niri keybinds file: (key, props, action words, the line). With `sections`
    (a dict), each bind's line maps to the section heading above it ("// ── Apps ──")."""
    out, cur = [], ""
    for line in open(path, encoding="utf-8"):
        h = SECTION.match(line)
        if h:
            cur = h.group(1)
            continue
        if line.strip().startswith("//"):
            continue
        m = bind_re.match(line.rstrip("\n"))
        if not m:
            continue
        try:
            words = shlex.split(m.group(3).strip())
        except ValueError:
            continue
        if words:
            out.append((m.group(1), m.group(2), words, line.rstrip("\n")))
            if sections is not None:
                sections[line.rstrip("\n")] = cur
    return out


def command_of(words, monolith):
    """A spawn's command line (monolith pointed at its full path), or None."""
    name, args = words[0], words[1:]
    if name not in ("spawn", "spawn-sh") or not args:
        return None
    cmd = args[0] if name == "spawn-sh" else " ".join(shlex.quote(a) if re.search(r"\s", a) else a for a in args)
    return re.sub(r"^(\S*/)?monolith(?=\s|$)", monolith, cmd)
