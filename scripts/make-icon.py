#!/usr/bin/env python3
"""Draws NtfyCtrl's app icon: an amber bell with two signal arcs on the dark Ctrl launcher tile.
   python3 -I scripts/make-icon.py data/icons/com.vknxworks.NtfyCtrl.png"""
import sys
from PIL import Image, ImageDraw, ImageFilter
S = 1024
out = sys.argv[1]
top, bot = (0x3A, 0x3C, 0x42), (0x23, 0x24, 0x28)
tile = Image.new('RGBA', (S, S))
d = ImageDraw.Draw(tile)
for y in range(S):
    f = y / (S - 1)
    d.line([(0, y), (S, y)], fill=tuple(round(top[i] + (bot[i] - top[i]) * f) for i in range(3)) + (255,))

def bell_mask(dx=0, dy=0):
    m = Image.new('L', (S, S), 0)
    md = ImageDraw.Draw(m)
    cx = 0.46 * S + dx
    # The dome, the flaring body and the rim.
    md.ellipse([cx - 0.19 * S, 0.27 * S + dy, cx + 0.19 * S, 0.62 * S + dy], fill=255)
    md.polygon([(cx - 0.19 * S, 0.45 * S + dy), (cx + 0.19 * S, 0.45 * S + dy), (cx + 0.27 * S, 0.70 * S + dy), (cx - 0.27 * S, 0.70 * S + dy)], fill=255)
    md.rounded_rectangle([cx - 0.30 * S, 0.66 * S + dy, cx + 0.30 * S, 0.735 * S + dy], radius=0.035 * S, fill=255)
    # The knob on top and the clapper below.
    md.ellipse([cx - 0.045 * S, 0.215 * S + dy, cx + 0.045 * S, 0.305 * S + dy], fill=255)
    md.ellipse([cx - 0.075 * S, 0.735 * S + dy, cx + 0.075 * S, 0.83 * S + dy], fill=255)
    return m

shadow = Image.new('RGBA', (S, S), (0, 0, 0, 0))
shadow.putalpha(bell_mask(18, 26).point(lambda v: v * 110 // 255))
tile.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(28)))
# Amber gradient (#FDE68A to #F59E0B), seed #FBBF24 in the middle.
grad = Image.new('RGBA', (S, S))
gd = ImageDraw.Draw(grad)
a, b = (0xFD, 0xE6, 0x8A), (0xF5, 0x9E, 0x0B)
for y in range(S):
    f = min(1, max(0, (y - 0.22 * S) / (0.6 * S)))
    gd.line([(0, y), (S, y)], fill=tuple(round(a[i] + (b[i] - a[i]) * f) for i in range(3)) + (255,))
bell = Image.new('RGBA', (S, S), (0, 0, 0, 0))
bell.paste(grad, (0, 0), bell_mask())
# A soft highlight on the dome.
hl = Image.new('L', (S, S), 0)
ImageDraw.Draw(hl).ellipse([0.33 * S, 0.33 * S, 0.43 * S, 0.50 * S], fill=70)
bell.alpha_composite(Image.merge('RGBA', (Image.new('L', (S, S), 255),) * 3 + (hl.filter(ImageFilter.GaussianBlur(20)),)))
tile.alpha_composite(bell)
# Two signal arcs at the top right: a message arriving.
arcs = ImageDraw.Draw(tile)
for r, w in [(0.17, 34), (0.27, 34)]:
    c = (0.66 * S, 0.34 * S)
    arcs.arc([c[0] - r * S, c[1] - r * S, c[0] + r * S, c[1] + r * S], start=-75, end=5, fill=(0xFB, 0xBF, 0x24, 255), width=w)
m = Image.new('L', (S, S), 0)
ImageDraw.Draw(m).rounded_rectangle([0, 0, S - 1, S - 1], radius=58 * 4, fill=255)
tile.putalpha(m)
tile.resize((256, 256), Image.LANCZOS).save(out)
