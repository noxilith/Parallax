#!/usr/bin/env python3
"""Contact sheets (old Tabler vs patched) of the replaced glyphs. Usage:
   uv run --with pillow python tools/icon_contact_sheet.py OLD.ttf NEW.ttf OUT_PREFIX"""
import json, pathlib, sys
from PIL import Image, ImageDraw, ImageFont
root = pathlib.Path(__file__).resolve().parent.parent
old, new, out = sys.argv[1:4]
tab = json.load(open(root / 'lib/assets/fonts/tabler.json'))
ch = json.load(open(root / 'tools/icon_choices.json'))
names = sorted({c.get('alias_of', n): c for n, c in ch.items() if c['set'] != 'tabler'}.items())
S, CW, CH, COLS, PER = 48, 210, 64, 6, 102
fo, fn = (ImageFont.truetype(p, S) for p in (old, new))
lab = ImageFont.load_default()
for part in range(0, len(names), PER):
    chunk = names[part:part + PER]
    rows = (len(chunk) + COLS - 1) // COLS
    im = Image.new('RGB', (CW * COLS, CH * rows), 'white')
    d = ImageDraw.Draw(im)
    for i, (n, c) in enumerate(chunk):
        x, y = (i % COLS) * CW, (i // COLS) * CH
        ch_ = chr(int(tab[n]['codepoint'][2:], 16))
        d.rectangle([x, y, x + CW - 1, y + CH - 1], outline=(220, 220, 220))
        d.text((x + 4, y + 8), ch_, font=fo, fill='black')
        d.text((x + 58, y + 8), ch_, font=fn, fill=(0, 70, 200))
        d.text((x + 112, y + 6), n[:19], font=lab, fill='black')
        d.text((x + 112, y + 20), c['set'] + ':' + c['icon'][:17], font=lab, fill=(120, 120, 120))
    im.save(f'{out}{part // PER + 1}.png')
    print(f'{out}{part // PER + 1}.png', len(chunk))
