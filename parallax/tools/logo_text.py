#!/usr/bin/env python3
"""The SingularitySYS logo as text, for the installer (install/modules/ui.sh, install/tui.py).

    python3 parallax/tools/logo_text.py braille ROWS   the logo in ROWS rows of Braille dots (2x4 a cell)
    python3 parallax/tools/logo_text.py blocks ROWS    the same with half blocks (1x2 a cell)

It reads the plain (no glow) logo, docs/images/logo-dark-noglow.svg: a path made of M, C and Z
commands with the even-odd rule (a ring with a hole), flattens the curves and fills the shape itself,
so no SVG library is needed. Prints one line per row; the installer files carry the output (ui.sh's LOGO_ART with 6 rows,
tui.py's LOGO_ART with 10 and 3 rows, the Parallax fastfetch preset with 6).
"""
import re, sys, os

HERE = os.path.dirname(os.path.abspath(__file__))
SVG = os.path.join(HERE, "..", "..", "docs", "images", "logo-dark-noglow.svg")


def path_polygons(svg):
    """the path's sub-paths as lists of points (cubic curves cut into short lines)"""
    m = re.search(r'<path d="([^"]+)"', svg)
    d = m.group(1)
    tokens = re.findall(r"[MCZ]|-?\d+(?:\.\d+)?", d)
    polys, cur, i, pos = [], [], 0, None
    while i < len(tokens):
        t = tokens[i]
        if t == "M":
            if cur:
                polys.append(cur)
            pos = (float(tokens[i + 1]), float(tokens[i + 2]))
            cur = [pos]
            i += 3
        elif t == "C":
            i += 1
            while i < len(tokens) and tokens[i] not in "MCZ":
                p1 = (float(tokens[i]), float(tokens[i + 1]))
                p2 = (float(tokens[i + 2]), float(tokens[i + 3]))
                p3 = (float(tokens[i + 4]), float(tokens[i + 5]))
                for k in range(1, 9):
                    u = k / 8
                    a, b, c, e = (1 - u) ** 3, 3 * (1 - u) ** 2 * u, 3 * (1 - u) * u * u, u ** 3
                    cur.append((a * pos[0] + b * p1[0] + c * p2[0] + e * p3[0],
                                a * pos[1] + b * p1[1] + c * p2[1] + e * p3[1]))
                pos = p3
                i += 6
        elif t == "Z":
            if cur:
                polys.append(cur)
            cur = []
            i += 1
        else:
            raise SystemExit("unexpected token " + t)
    if cur:
        polys.append(cur)
    return polys


def inside(polys, x, y):
    """even-odd: a ray to the right crosses the outlines an odd number of times"""
    n = 0
    for poly in polys:
        for (x1, y1), (x2, y2) in zip(poly, poly[1:] + poly[:1]):
            if (y1 > y) != (y2 > y) and x < x1 + (y - y1) * (x2 - x1) / (y2 - y1):
                n += 1
    return n % 2 == 1


def grid(polys, w, h, vw=300.0, vh=174.0):
    """w x h samples of the picture: True where it is filled (each sample at its middle)"""
    return [[inside(polys, (px + 0.5) * vw / w, (py + 0.5) * vh / h) for px in range(w)] for py in range(h)]


def braille(rows):
    h = rows * 4
    w = round(h * 300 / 174)
    w += w % 2
    g = grid(path_polygons(open(SVG).read()), w, h)
    bit = {(0, 0): 0, (0, 1): 1, (0, 2): 2, (1, 0): 3, (1, 1): 4, (1, 2): 5, (0, 3): 6, (1, 3): 7}
    out = []
    for r in range(rows):
        line = ""
        for c in range(w // 2):
            v = 0
            for (dx, dy), b in bit.items():
                if g[r * 4 + dy][c * 2 + dx]:
                    v |= 1 << b
            line += chr(0x2800 + v)
        out.append(line.rstrip("\u2800"))
    # (a blank Braille cell is not drawn the same by every font: plain spaces, and every row as wide
    # as the widest, so the art can be centred as one block)
    width = max(len(l) for l in out)
    return [l.replace("\u2800", " ").ljust(width) for l in out]


def blocks(rows):
    h = rows * 2
    w = round(h * 300 / 174 * 2) // 2 * 2   # (a cell is about twice as tall as wide)
    g = grid(path_polygons(open(SVG).read()), w, h)
    out = []
    for r in range(rows):
        out.append("".join(" ▀▄█"[(g[r * 2][c] * 1) + (g[r * 2 + 1][c] * 2)] for c in range(w)).rstrip())
    return out


if __name__ == "__main__":
    mode, rows = (sys.argv[1], int(sys.argv[2])) if len(sys.argv) == 3 else ("braille", 6)
    print("\n".join({"braille": braille, "blocks": blocks}[mode](rows)))
