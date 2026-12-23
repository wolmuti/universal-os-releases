#!/usr/bin/env python3
"""Prepara i caratteri dell'interfaccia: disegna Inter in alcune misure e scrive kernel/src/inter.bin.

Formato (little endian): u16 numero di serie; per ogni serie u8 altezza riga, u8 linea di base,
u16 numero di segni, poi i segni ordinati (u16 codice, i8 sinistra, i8 alto, u8 larghezza, u8 altezza,
u16 avanzamento in 1/64 di pixel, u32 posizione dei punti); in fondo i punti, un byte per pixel.
"""
import struct, sys
from PIL import Image, ImageDraw, ImageFont

FONTS = [("Regular", 14, 16, 13), ("SemiBold", 14, 16, 13), ("Regular", 12, 15, 11), ("SemiBold", 20, 24, 18), ("Regular", 44, 52, 41)]
CHARS = list(range(0x20, 0x7F)) + list(range(0xA0, 0x180)) + [0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x20AC, 0x2122, 0x2190, 0x2191, 0x2192, 0x2193, 0x2212, 0x2713]

tables, dots = [], bytearray()
for face, size, line, base in FONTS:
    f = ImageFont.truetype(f"fonts/Inter-{face}.ttf", size)
    missing = f.getmask("\uffff").getbbox(), f.getlength("\uffff")
    glyphs = b""
    n = 0
    for c in CHARS if size < 40 else [ord(x) for x in "0123456789: "]:
        ch = chr(c)
        l, t, r, b = f.getbbox(ch, anchor="ls")
        w, h = max(r - l, 0), max(b - t, 0)
        if c > 0x7F and (f.getmask(ch).getbbox(), f.getlength(ch)) == missing:
            continue
        at = len(dots)
        if w and h:
            im = Image.new("L", (w, h))
            ImageDraw.Draw(im).text((-l, -t), ch, 255, font=f, anchor="ls")
            # Un filo piu' pieno: su fondo scuro le aste sottili sembrano grigie.
            dots += bytes(min(255, int((p / 255) ** 0.85 * 255 + .5)) for p in im.getdata())
        glyphs += struct.pack("<HbbBBHI", c, l, t, w, h, round(f.getlength(ch) * 64), at)
        n += 1
    tables.append(struct.pack("<BBH", line, base, n) + glyphs)
out = struct.pack("<H", len(FONTS)) + b"".join(tables)
open("kernel/src/inter.bin", "wb").write(out + dots)
print(len(out) + len(dots), "byte")
