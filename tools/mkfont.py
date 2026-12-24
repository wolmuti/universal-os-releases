#!/usr/bin/env python3
"""Prepara i caratteri dell'interfaccia: disegna Inter in alcune misure e scrive kernel/src/inter.bin.

Formato (little endian): u16 numero di serie; per ogni serie u8 altezza riga, u8 linea di base,
u16 numero di segni, poi i segni ordinati (u16 codice, i8 sinistra, i8 alto, u8 larghezza, u8 altezza,
u16 avanzamento in 1/64 di pixel, u32 posizione dei punti); in fondo i punti, un byte per pixel.
Ogni segno e' disegnato quattro volte, spostato di un quarto di pixel: cosi' le distanze restano giuste.
Serve freetype-py.
"""
import freetype as ft, struct

FONTS = [("Regular", 14, 16, 13), ("SemiBold", 14, 16, 13), ("Regular", 12, 15, 11), ("SemiBold", 20, 24, 18), ("Regular", 44, 52, 41)]
CHARS = list(range(0x20, 0x7F)) + list(range(0xA0, 0x180)) + [0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x20AC, 0x2122, 0x2190, 0x2191, 0x2192, 0x2193, 0x2212, 0x2713]


def draw(face, c, shift):
    """Il segno spostato di `shift` sessantaquattresimi: {(x, y): copertura}, con y verso il basso."""
    face.load_char(chr(c), ft.FT_LOAD_NO_BITMAP | ft.FT_LOAD_TARGET_LIGHT)
    ft.FT_Outline_Translate(ft.byref(face.glyph.outline._FT_Outline), shift, 0)
    ft.FT_Render_Glyph(face.glyph._FT_GlyphSlot, ft.FT_RENDER_MODE_NORMAL)
    b, g = face.glyph.bitmap, face.glyph
    return {(g.bitmap_left + x, y - g.bitmap_top): b.buffer[y * b.pitch + x] for y in range(b.rows) for x in range(b.width)}


tables, dots = [], bytearray()
for name, size, line, base in FONTS:
    face = ft.Face(f"fonts/Inter-{name}.ttf")
    face.set_pixel_sizes(0, size)
    glyphs, n = b"", 0
    for c in CHARS if size < 40 else [ord(x) for x in "0123456789: "]:
        if not face.get_char_index(c):
            continue
        steps = [draw(face, c, s) for s in (0, 16, 32, 48)]
        adv = round(face.glyph.linearHoriAdvance / 1024)
        on = [p for d in steps for p, v in d.items() if v]
        l, t, w, h = 0, 0, 0, 0
        at = len(dots)
        if on:
            l, t = min(p[0] for p in on), min(p[1] for p in on)
            w, h = max(p[0] for p in on) - l + 1, max(p[1] for p in on) - t + 1
            for d in steps:
                # Un filo piu' pieno: su fondo scuro le aste sottili sembrano grigie.
                dots += bytes(min(255, int((d.get((l + x, t + y), 0) / 255) ** 0.8 * 255 + .5)) for y in range(h) for x in range(w))
        glyphs += struct.pack("<HbbBBHI", c, l, t, w, h, adv, at)
        n += 1
    tables.append(struct.pack("<BBH", line, base, n) + glyphs)
out = struct.pack("<H", len(FONTS)) + b"".join(tables)
open("kernel/src/inter.bin", "wb").write(out + dots)
print(len(out) + len(dots), "byte")
