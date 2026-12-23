#!/usr/bin/env python3
"""Finds and, where it is safe, removes a build path that is left inside an ELF file.

    elf-strings.py explain STRING FILE...    where STRING is in each file: offset, section, the text around it, and
                                             whether anything refers to it (a run path, a needed library, a symbol)
    elf-strings.py scrub STRING FILE...      the occurrences that are only dead bytes of .dynstr (what patchelf leaves
                                             of an old RPATH when it writes a new one: the old string stays, nothing
                                             points at it) are overwritten with NULs. Exit 0 always; what it left is
                                             for the caller's own check to report

Only 64-bit little-endian ELF (what the release builds); other files are skipped. Nothing that is referred to
by a dynamic entry or a dynamic symbol is touched.
"""
import struct
import sys

DT_NEEDED, DT_SONAME, DT_RPATH, DT_RUNPATH, DT_AUXILIARY, DT_FILTER = 1, 14, 15, 29, 0x7ffffffd, 0x7fffffff
SHT_DYNSYM = 11


def sections(d):
    if d[:4] != b"\x7fELF" or d[4] != 2 or d[5] != 1:
        return None
    shoff, = struct.unpack_from("<Q", d, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", d, 0x3A)
    if not shoff or not shnum:
        return []
    raw = []
    for i in range(shnum):
        name, typ, flags, addr, off, size, link, info, align, entsize = struct.unpack_from("<IIQQQQIIQQ", d, shoff + i * shentsize)
        raw.append([name, typ, off, size, link, entsize])
    stroff = raw[shstrndx][2]
    out = []
    for name, typ, off, size, link, entsize in raw:
        end = d.index(b"\0", stroff + name)
        out.append({"name": d[stroff + name:end].decode("latin-1"), "type": typ, "off": off, "size": size, "link": link, "entsize": entsize})
    return out


def referenced(d, secs):
    """absolute file offsets of the strings in .dynstr that a dynamic entry or a dynamic symbol names"""
    ds = next((s for s in secs if s["name"] == ".dynstr"), None)
    refs = set()
    if ds is None:
        return None, refs
    for s in secs:
        if s["name"] == ".dynamic":
            for i in range(s["size"] // 16):
                tag, val = struct.unpack_from("<qQ", d, s["off"] + i * 16)
                if tag in (DT_NEEDED, DT_SONAME, DT_RPATH, DT_RUNPATH, DT_AUXILIARY, DT_FILTER):
                    refs.add(ds["off"] + val)
        elif s["type"] == SHT_DYNSYM:
            for i in range(s["size"] // 24):
                refs.add(ds["off"] + struct.unpack_from("<I", d, s["off"] + i * 24)[0])
    return ds, refs


def hits(d, needle):
    i = 0
    while True:
        i = d.find(needle, i)
        if i < 0:
            return
        yield i
        i += 1


def section_of(secs, pos):
    for s in secs:
        if s["type"] != 8 and s["off"] <= pos < s["off"] + s["size"] and s["off"]:        # (8: NOBITS)
            return s["name"]
    return "(no section: a header or a segment gap)"


def explain(needle, path):
    with open(path, "rb") as f:
        d = f.read()
    secs = sections(d)
    n = needle.encode()
    found = list(hits(d, n))
    if not found:
        return 0
    print("%s: %d occurrence(s) of %s" % (path, len(found), needle))
    ds, refs = referenced(d, secs) if secs else (None, set())
    for pos in found[:30]:
        lo = max(0, pos - 40)
        ctx = d[lo:pos + len(n) + 60]
        ctx = bytes(c if 32 <= c < 127 else 46 for c in ctx).decode()
        sec = section_of(secs, pos) if secs else "(not a 64-bit ELF)"
        note = ""
        if ds is not None and ds["off"] <= pos < ds["off"] + ds["size"]:
            start = d.rfind(b"\0", ds["off"], pos) + 1
            live = [r for r in refs if start <= r < pos + len(n)]
            note = "  [in .dynstr, referred to by a dynamic entry or symbol]" if live else "  [in .dynstr, NOTHING refers to it: dead bytes]"
        print("  0x%x  %-18s%s\n      ...%s..." % (pos, sec, note, ctx))
    return len(found)


def scrub(needle, path):
    with open(path, "rb") as f:
        d = bytearray(f.read())
    secs = sections(d)
    if not secs:
        return 0
    ds, refs = referenced(d, secs)
    if ds is None:
        return 0
    n = needle.encode()
    done = 0
    for pos in list(hits(bytes(d), n)):
        if not (ds["off"] <= pos < ds["off"] + ds["size"]):
            continue
        start = d.rfind(b"\0", ds["off"], pos) + 1
        if any(start <= r < pos + len(n) for r in refs):
            continue
        d[pos:pos + len(n)] = b"\0" * len(n)
        done += 1
    if done:
        with open(path, "r+b") as f:
            f.write(d)
    return done


def main(argv):
    if len(argv) < 3 or argv[0] not in ("explain", "scrub"):
        print(__doc__, file=sys.stderr)
        return 2
    cmd, needle, files = argv[0], argv[1], argv[2:]
    for p in files:
        try:
            if cmd == "explain":
                explain(needle, p)
            else:
                n = scrub(needle, p)
                if n:
                    print("scrubbed %d dead occurrence(s) of the build path from %s" % (n, p))
        except (OSError, struct.error, ValueError) as e:
            print("%s: skipped (%s)" % (p, e), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
