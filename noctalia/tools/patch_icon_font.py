#!/usr/bin/env python3
"""Rebuild lib/assets/fonts/noctalia-tabler.ttf with glyph outlines swapped for icons
from other open-licence sets, as chosen in tools/icon_choices.json.

Glyph names and codepoints stay those of Tabler; only outlines are replaced. Sets used
here are all filled-path sets (Google Material `ic`, Phosphor `ph`), so no stroking needed.

    uv run --with fonttools python tools/patch_icon_font.py [--base original.ttf] [--out font.ttf]

The unpatched Tabler font is read from git (BASE_REV) unless --base is given.
Icon SVG bodies are cached in tools/icon_sources.json (fetched from the Iconify API when missing).
"""
import argparse, io, json, pathlib, re, subprocess, urllib.request
from fontTools.ttLib import TTFont
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path

ROOT = pathlib.Path(__file__).resolve().parent.parent
FONT = 'lib/assets/fonts/noctalia-tabler.ttf'
BASE_REV = 'bd62be6774e4937786f91641d6871d37398640c8'  # commit that still holds the pure Tabler font
# Tabler 24px grid -> font units (derived from the shipped font): x = 1000/24*x + 10, y = (24-y)*1000/24 - 100
S = 1000 / 24
OX, OY = 10, -100


def fetch_sources(wanted, cache_path):
    cache = json.loads(cache_path.read_text()) if cache_path.exists() else {}
    need = [w for w in wanted if w not in cache]
    by_prefix = {}
    for w in need:
        p, n = w.split(':', 1)
        by_prefix.setdefault(p, []).append(n)
    for p, names in by_prefix.items():
        for i in range(0, len(names), 40):
            chunk = names[i:i + 40]
            url = f'https://api.iconify.design/{p}.json?icons={",".join(chunk)}'
            d = json.load(urllib.request.urlopen(urllib.request.Request(url, headers={'User-Agent': 'curl/8'})))
            for n in chunk:
                ic = d['icons'][n]
                cache[f'{p}:{n}'] = {'body': ic['body'], 'w': ic.get('width', d.get('width', 24)),
                                     'h': ic.get('height', d.get('height', 24))}
    cache_path.write_text(json.dumps(dict(sorted(cache.items())), indent=0))
    return cache


def make_glyph(src, glyphset, scale=1.0):
    body = src['body']
    paths = re.findall(r'<path\b[^>]*?\sd="([^"]+)"', body)
    for tag in re.findall(r'<circle\b[^>]*>', body):  # circles become two-arc paths
        cx, cy, r = (float(re.search(rf'\b{a}="([^"]+)"', tag).group(1)) for a in ('cx', 'cy', 'r'))
        paths.append(f'M{cx - r} {cy}a{r} {r} 0 1 0 {2 * r} 0a{r} {r} 0 1 0 {-2 * r} 0z')
    if not paths or re.search(r'<(rect|ellipse|line|polygon|polyline)\b', body):
        raise ValueError('unsupported SVG body: ' + body[:80])
    k = 24 / max(src['w'], src['h']) * scale  # normalise to the 24px grid
    c = 12 * (1 - scale)  # scale about the icon centre
    ttpen = TTGlyphPen(glyphset)
    pen = Cu2QuPen(ttpen, max_err=1.0, reverse_direction=False)
    # y flip: SVG y-down -> font y-up. Flipping reverses winding, so reverse again to keep
    # TrueType's clockwise outer contours.
    from fontTools.pens.reverseContourPen import ReverseContourPen
    tp = TransformPen(ReverseContourPen(pen), (S * k, 0, 0, -S * k, OX + S * c, OY + 24 * S - S * c))
    for d in paths:
        parse_path(d, tp)
    return ttpen.glyph()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--base')
    ap.add_argument('--out', default=str(ROOT / FONT))
    a = ap.parse_args()
    choices = json.loads((ROOT / 'tools/icon_choices.json').read_text())
    tabler = json.loads((ROOT / 'lib/assets/fonts/tabler.json').read_text())
    # one choice per Tabler glyph (aliases resolve to their Tabler name)
    todo = {}
    for name, c in choices.items():
        if c['set'] == 'tabler':
            continue
        todo[c.get('alias_of', name)] = (f"{c['set']}:{c['icon']}", c.get('scale', 1.0))
    src = fetch_sources(sorted({k for k, _ in todo.values()}), ROOT / 'tools/icon_sources.json')
    if a.base:
        data = pathlib.Path(a.base).read_bytes()
    else:
        data = subprocess.check_output(['git', 'show', f'{BASE_REV}:{FONT}'], cwd=ROOT)
    font = TTFont(io.BytesIO(data))
    cmap = font.getBestCmap()
    glyf, hmtx = font['glyf'], font['hmtx']
    gs = font.getGlyphSet()
    for t, (key, sc) in sorted(todo.items()):
        cp = int(tabler[t]['codepoint'][2:], 16)
        gname = cmap[cp]
        glyf[gname] = make_glyph(src[key], gs, sc)
    # keep header bboxes and left side bearings consistent (FreeType shifts by xMin - lsb)
    for gname in font.getGlyphOrder():
        g = glyf[gname]
        g.recalcBounds(glyf)
        if g.numberOfContours != 0:
            hmtx[gname] = (hmtx[gname][0], g.xMin)
    font.save(a.out)
    print(f'patched {len(todo)} glyphs -> {a.out}')


if __name__ == '__main__':
    main()
