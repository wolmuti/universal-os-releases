#!/usr/bin/env python3
"""Prepara i caratteri dell'interfaccia e scrive kernel/src/caratteri.bin.

Uso: mkfont.py [cartella dei caratteri]   (predefinita: fonts/schermo)

Formato (little endian): u16 numero di serie; per ogni serie u8 altezza riga, u8 linea di base,
u16 numero di segni, u16 numero di coppie, poi i segni ordinati (u16 codice, i8 sinistra, i8 alto,
u8 larghezza, u8 altezza, u16 avanzamento in 1/64 di pixel, u32 posizione dei punti) e le coppie di
lettere da avvicinare o allontanare (u16, u16, i8 in 1/64 di pixel); in fondo i punti, un byte per pixel.
Ogni segno e' disegnato quattro volte, spostato di un quarto di pixel: cosi' le distanze restano giuste.
Inter (peso 350) si disegna con le sue curve, senza adattarle ai pixel: adattate, le lettere sembrano rigide.
Il carattere a larghezza fissa e' adattato, sta sempre sul pixel e ha un disegno solo.
Montserrat (peso 700) serve per titoli, ore e pulsanti; Inter per tutto il resto (policy Wolmuti 12).
Il file e' compresso con zstd e comincia con la sua lunghezza (u32).
Servono freetype-py, uharfbuzz e zstandard.
"""
import freetype as ft, json, os, struct, sys
import uharfbuzz as hb, zstandard

DIR = sys.argv[1] if len(sys.argv) > 1 else "fonts/schermo"
# file, misura, altezza riga, linea di base, spazio in piu' tra le lettere (1/64 di pixel)
FONTS = [("ui", 14, 16, 13, 0), ("grassetto", 14, 16, 13, 0), ("ui", 12, 15, 11, 4), ("titolo", 20, 26, 20, 0), ("titolo", 40, 52, 41, 0), ("mono", 40 / 3, 16, 12, 0), ("titolo", 84, 100, 84, -160), ("titolo", 12.5, 16, 13, 0)]
if os.path.exists(f"{DIR}/misure.json"):
    FONTS = [(f[0], *m) for f, m in zip(FONTS, json.load(open(f"{DIR}/misure.json")))] + FONTS[len(json.load(open(f"{DIR}/misure.json"))):]
CHARS = list(range(0x20, 0x7F)) + list(range(0xA0, 0x180)) + [0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x20AC, 0x2122, 0x2190, 0x2191, 0x2192, 0x2193, 0x2212, 0x221A, 0x2713]
BOXES = list(range(0x2500, 0x25A0)) + [0x25A0, 0x25B2, 0x25B6, 0x25BC, 0x25C0, 0x25CF]
PAIRED = [ord(c) for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzÀÈÉÌÒÙàèéìòù0123456789.,:;'\"’“”-/()"]


def draw(face, c, shift, hint):
    """Il segno spostato di `shift` sessantaquattresimi: {(x, y): copertura}, con y verso il basso."""
    face.load_char(chr(c), ft.FT_LOAD_NO_BITMAP | (ft.FT_LOAD_TARGET_LIGHT if hint else ft.FT_LOAD_NO_HINTING))
    ft.FT_Outline_Translate(ft.byref(face.glyph.outline._FT_Outline), shift, 0)
    ft.FT_Render_Glyph(face.glyph._FT_GlyphSlot, ft.FT_RENDER_MODE_NORMAL)
    b, g = face.glyph.bitmap, face.glyph
    return {(g.bitmap_left + x, y - g.bitmap_top): b.buffer[y * b.pitch + x] for y in range(b.rows) for x in range(b.width)}


def pairs(path, size):
    face = hb.Face(hb.Blob.from_file_path(path))
    font = hb.Font(face)

    def width(text):
        buf = hb.Buffer()
        buf.add_str(text)
        buf.guess_segment_properties()
        hb.shape(font, buf, {"kern": True, "liga": False, "calt": False})
        return sum(p.x_advance for p in buf.glyph_positions)

    one = {c: width(chr(c)) for c in PAIRED}
    for a in sorted(PAIRED):
        for b in sorted(PAIRED):
            k = round((width(chr(a) + chr(b)) - one[a] - one[b]) * size * 64 / face.upem)
            if abs(k) >= 6:
                yield struct.pack("<HHb", a, b, max(-127, min(127, k)))


tables, dots = [], bytearray()
for name, size, line, base, extra in FONTS:
    path = f"{DIR}/{name}.ttf"
    face = ft.Face(path)
    face.set_char_size(round(size * 64), 0, 72, 72)
    mono = name == "mono"
    spare = ft.Face(f"{DIR}/grassetto.ttf")   # frecce e segni che Montserrat non ha
    spare.set_char_size(round(size * 64), 0, 72, 72)
    first = face
    glyphs, n = b"", 0
    for c in [ord(x) for x in " 0123456789:"] if size >= 40 else CHARS + BOXES if mono else CHARS:
        face = first if first.get_char_index(c) or name != "titolo" else spare
        if not face.get_char_index(c):
            continue
        steps = [draw(face, c, s, mono) for s in ((0,) if mono else (0, 16, 32, 48))]
        adv = 512 if mono else round(face.glyph.linearHoriAdvance / 1024) + extra
        on = [p for d in steps for p, v in d.items() if v]
        l, t, w, h = 0, 0, 0, 0
        at = len(dots)
        if on:
            l, t = min(p[0] for p in on), min(p[1] for p in on)
            w, h = max(p[0] for p in on) - l + 1, max(p[1] for p in on) - t + 1
            for d in steps:
                dots += bytes(d.get((l + x, t + y), 0) for y in range(h) for x in range(w))
        glyphs += struct.pack("<HbbBBHI", c, l, t, w, h, adv, at)
        n += 1
    k = [] if mono or size >= 40 else list(pairs(path, size))
    tables.append(struct.pack("<BBHH", line, base, n, len(k)) + glyphs + b"".join(k))
out = struct.pack("<H", len(FONTS)) + b"".join(tables)
z = zstandard.ZstdCompressor(level=22).compress(bytes(out + dots))
open("kernel/src/caratteri.bin", "wb").write(struct.pack("<I", len(out) + len(dots)) + z)
print(len(out) + len(dots), "byte, compressi", len(z))
