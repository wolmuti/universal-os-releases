#!/usr/bin/env python3
"""Le tastiere francese, portoghese e spagnola: da qui escono kernel/src/tastiere.rs e windows/src/tastiere.h.

  tools/tastiere.py              riscrive i due file
  tools/tastiere.py controlla    confronta con le stesse tastiere di X11 (xkeyboard-config): i programmi Linux
                                 usano quelle, e un tasto deve dare lo stesso segno dappertutto

Ogni tasto: normale, Maiusc, AltGr (- = niente). I segni ` ´ ^ ~ ¨ preceduti da ! sono "morti": aspettano la lettera.
"""
import os, re, sys
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
# posizione del tasto su X11: (codice evdev + 8, KeyCode di pc_keyboard)
POS = {"TLDE": (49, "Oem8"), **{f"AE{i:02}": (9 + i, f"Key{i % 10}") for i in range(1, 11)}, "AE11": (20, "OemMinus"), "AE12": (21, "OemPlus"),
       "AD03": (26, "E"), "AD11": (34, "Oem4"), "AD12": (35, "Oem6"), "AC10": (47, "Oem1"), "AC11": (48, "Oem3"), "BKSL": (51, "Oem7"), "LSGT": (94, "Oem5"),
       "AB07": (58, "M"), "AB08": (59, "OemComma"), "AB09": (60, "OemPeriod"), "AB10": (61, "Oem2")}
# tasto, i tre segni, nome del tasto per Windows
T = {
"fr": """TLDE ² ~ - OEM_7|AE01 & 1 - 1|AE02 é 2 ~ 2|AE03 " 3 # 3|AE04 ' 4 { 4|AE05 ( 5 [ 5|AE06 - 6 | 6|AE07 è 7 ` 7|AE08 _ 8 \\ 8|AE09 ç 9 ^ 9|AE10 à 0 @ 0
AE11 ) ° ] OEM_4|AE12 = + } OEM_PLUS|AD03 e E € E|AD11 !^ !¨ - OEM_6|AD12 $ £ ¤ OEM_1|AC10 m M - M|AC11 ù % - OEM_3|BKSL * µ - OEM_5|LSGT < > - OEM_102
AB07 , ? - OEM_COMMA|AB08 ; . - OEM_PERIOD|AB09 : / - OEM_2|AB10 ! § - OEM_8""",
"pt": """TLDE \\ | - OEM_5|AE01 1 ! - 1|AE02 2 " @ 2|AE03 3 # £ 3|AE04 4 $ § 4|AE05 5 % € 5|AE06 6 & - 6|AE07 7 / { 7|AE08 8 ( [ 8|AE09 9 ) ] 9|AE10 0 = } 0
AE11 ' ? - OEM_4|AE12 « » - OEM_6|AD03 e E € E|AD11 + * !¨ OEM_PLUS|AD12 !´ !` - OEM_1|AC10 ç Ç - OEM_3|AC11 º ª - OEM_7|BKSL !~ !^ - OEM_2|LSGT < > \\ OEM_102
AB07 m M - M|AB08 , ; - OEM_COMMA|AB09 . : - OEM_PERIOD|AB10 - _ - OEM_MINUS""",
"es": """TLDE º ª \\ OEM_5|AE01 1 ! | 1|AE02 2 " @ 2|AE03 3 · # 3|AE04 4 $ ~ 4|AE05 5 % € 5|AE06 6 & ¬ 6|AE07 7 / - 7|AE08 8 ( - 8|AE09 9 ) - 9|AE10 0 = - 0
AE11 ' ? - OEM_4|AE12 ¡ ¿ - OEM_6|AD03 e E € E|AD11 !` !^ [ OEM_1|AD12 + * ] OEM_PLUS|AC10 ñ Ñ - OEM_3|AC11 !´ !¨ { OEM_7|BKSL ç Ç } OEM_2|LSGT < > - OEM_102
AB07 m M - M|AB08 , ; - OEM_COMMA|AB09 . : - OEM_PERIOD|AB10 - _ - OEM_MINUS""",
}
# I segni morti, nel nucleo, sono i segni "combinanti" di Unicode.
DEAD = {"`": 0x300, "´": 0x301, "^": 0x302, "~": 0x303, "¨": 0x308}
# Il trattino vale "niente" solo come AltGr.
def parse(l):
    # Il segno | divide i tasti ma e' anche un segno: decidono gli spazi.
    out, s = [], T[l].replace("\n", "|")
    for m in re.finditer(r"(TLDE|A[BCDE]\d\d|BKSL|LSGT) (\S\S?) (\S\S?) (\S\S?) ([A-Z0-9_]+)(?:\||$)", s):
        k, a, b, c, vk = m.groups()
        out.append((k, a, b, None if c == "-" else c, vk))
    assert len(out) == 24, (l, len(out))
    return out
def num(x):
    if x is None: return 0
    return DEAD[x[1]] if len(x) == 2 and x[0] == "!" else ord(x)

def scrivi():
    r = "// Scritto da tools/tastiere.py: non modificare qui.\n// (tasto, normale, Maiusc, AltGr); 0 = niente, i segni combinanti di Unicode aspettano la lettera.\nuse pc_keyboard::KeyCode as K;\n"
    c = "// Scritto da ../../tools/tastiere.py: non modificare qui. Segni 0x300-0x308: aspettano la lettera.\n"
    for l in T:
        p = parse(l)
        r += f"pub static {l.upper()}: [(K, u16, u16, u16); {len(p)}] = [\n" + "".join(f"    (K::{POS[k][1]}, 0x{num(a):x}, 0x{num(b):x}, 0x{num(g):x}),\n" for k, a, b, g, vk in p) + "];\n"
        name = lambda v: "VK_" + v if len(v) > 1 else f"'{v}'"
        c += f"static const Kc k{l}[] = {{ " + ", ".join(f"{{ {name(vk)}, 0x{num(a):x}, 0x{num(b):x}, 0x{num(g):x} }}" for k, a, b, g, vk in p) + ", { 0 } };\n"
        q = [(POS[k][0], name(vk)) for k, a, b, g, vk in p if not vk.isdigit()]
        if l == "fr": q += [(24, "'A'"), (25, "'Z'"), (38, "'Q'"), (52, "'W'")]
        c += f"static const u8 {l}_oem[][2] = {{ " + ", ".join(f"{{ {a}, {b} }}" for a, b in q) + " };\n"
    open(ROOT + "/kernel/src/tastiere.rs", "w").write(r)
    open(ROOT + "/windows/src/tastiere.h", "w").write(c)

def controlla():
    import ctypes, ctypes.util
    x = ctypes.CDLL(ctypes.util.find_library("xkbcommon") or "libxkbcommon.so.0")
    for f in ("xkb_context_new", "xkb_keymap_new_from_names"): getattr(x, f).restype = ctypes.c_void_p
    class N(ctypes.Structure): _fields_ = [(n, ctypes.c_char_p) for n in ("rules", "model", "layout", "variant", "options")]
    ctx = ctypes.c_void_p(x.xkb_context_new(0)); bad = 0
    morti = {0xfe50: "`", 0xfe51: "´", 0xfe52: "^", 0xfe53: "~", 0xfe57: "¨"}
    for l in T:
        km = ctypes.c_void_p(x.xkb_keymap_new_from_names(ctx, ctypes.byref(N(b"evdev", b"pc105", l.encode(), b"", b"")), 0))
        for k, a, b, g, vk in parse(l):
            for lev, want in enumerate((a, b, g)):
                if want is None: continue
                p = ctypes.POINTER(ctypes.c_uint32)()
                n = x.xkb_keymap_key_get_syms_by_level(km, POS[k][0], 0, lev, ctypes.byref(p))
                s = p[0] if n else 0
                got = "!" + morti[s] if s in morti else chr(x.xkb_keysym_to_utf32(s))
                # Su PT ed ES la tastiera di Windows ha anche AltGr+5 = €: la teniamo.
                if got != want and (k, lev, want) != ("AE05", 2, "€"):
                    bad += 1; print(f"{l} {k} livello {lev}: qui {want}, X11 {got}")
    print("differenze:", bad); return bad

if sys.argv[1:] == ["controlla"]: sys.exit(1 if controlla() else 0)
scrivi()
