#!/usr/bin/env python3
"""Scrive kernel/src/licenze.zst: i testi delle licenze dei pezzi di altri che stanno nel sistema
(librerie del nucleo, avvio, carattere, avvio dei programmi Windows). I programmi dello Store hanno
le loro, che arrivano con i pacchetti."""
import glob, json, os, re, subprocess

QUI = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NAMES = re.compile(r"(?i)^(licen[sc]e|copying|notice|copyright|unlicense)")


def nucleo():
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-unknown-none"], cwd=QUI + "/kernel", check=True, capture_output=True, text=True).stdout)
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    used, todo = set(), [meta["resolve"]["root"]]
    while todo:
        i = todo.pop()
        if i not in used:
            used.add(i)
            todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    parts = [
        ("Limine (programma di avvio)", "BSD-2-Clause", [QUI + "/LICENSE-LIMINE"]),
        ("Inter (carattere)", "OFL-1.1", [QUI + "/fonts/OFL-Inter.txt"]),
        ("Montserrat (carattere dei titoli)", "OFL-1.1", [QUI + "/fonts/OFL-Montserrat.txt"]),
        ("JetBrains Mono (carattere del Terminale)", "OFL-1.1", [QUI + "/fonts/OFL-JBMono.txt"]),
        ("Liberation (caratteri per i programmi Windows)", "OFL-1.1", [QUI + "/fonts/liberation/OFL-Liberation.txt"]),
        ("DejaVu Sans (simboli)", "Bitstream Vera", [QUI + "/fonts/dejavu/LICENZA-DejaVu.txt"]),
        ("zstd (compressione, parte che legge)", "BSD-3-Clause", [QUI + "/kernel/zstd/LICENSE"]),
    ]
    parts.append(("mingw-w64 (pezzi di avvio nello strato Windows)", "ZPL-2.1", [QUI + "/windows/LICENZA-mingw-w64.txt"]))
    T = QUI + "/tools/licenze-testi/"
    gpl2 = QUI + "/kernel/testi/gpl-2.txt"
    parts += [
        ("Linux 6.18.71 (driver di rete e Wi-Fi, programma osu-schede)", "GPL-2.0 WITH Linux-syscall-note", [T + "linux-COPYING.txt", gpl2]),
        ("GNUstep Base 1.31.1, GUI 0.33.0 e Back 0.33.0 (finestre dei programmi Mac)", "LGPL-2.1-or-later, strumenti GPL-3.0-or-later", [T + "gnustep-COPYING.LIB.txt", T + "GPL-3.txt"]),
        ("QEMU 8.2.2 (programmi per ARM), con dentro GLib e zlib", "GPL-2.0-only, LGPL-2.1-or-later, Zlib", [T + "qemu-copyright.txt", gpl2, T + "LGPL-2.1.txt"]),
        ("BusyBox 1.36.1 (comandi di Linux nel Terminale)", "GPL-2.0-only", [T + "busybox-copyright.txt", gpl2]),
        ("Noto Color Emoji (disegni del pannello delle emoji)", "OFL-1.1", [T + "noto-color-emoji-copyright.txt"]),
        ("LZFSE 1.0 (immagini dei programmi Mac)", "BSD-3-Clause", [T + "lzfse-copyright.txt"]),
        ("ACPICA 20250807 (batteria e sospensione, programma osu-energia)", "BSD-3-Clause o GPL-2.0", [T + "acpica-licenza.txt"]),
        ("GNU C Library (dentro osu-schede e nei pezzi per Android)", "LGPL-2.1-or-later", [T + "LGPL-2.1.txt"]),
        ("linux-firmware e wireless-regdb (firmware delle schede di rete)", "di ogni produttore, ridistribuibili senza modifiche", sorted(f for f in glob.glob(T + "firmware/*"))),
    ]
    for p in sorted(meta["packages"], key=lambda p: p["name"]):
        if p["id"] in used and p["source"]:
            d = os.path.dirname(p["manifest_path"])
            files = sorted(f for f in glob.glob(d + "/*") + glob.glob(d + "/LICENSES/*") if NAMES.match(os.path.basename(f)) and os.path.isfile(f) or "/LICENSES/" in f)
            parts.append((f"{p['name']} {p['version']}", p["license"] or "?", files))
            if not files and p["name"] == "qrcodegen-no-heap":   # il testo sta in cima al suo codice
                files.append(T + "qrcodegen-licenza.txt")
            if not files:   # chi non allega il testo rimanda a quello comune di Apache 2.0
                assert "Apache-2.0" in p["license"], p["name"]
                parts[-1][2].append(glob.glob(os.path.dirname(d) + "/sha2-*/LICENSE-APACHE")[0])
    texts, order = {}, []
    for name, lic, files in parts:
        for f in files:
            s = open(f, encoding="utf-8", errors="replace").read().replace("\r", "").strip()
            k = re.sub(r"\W+", " ", s).lower()
            if k not in texts:
                texts[k] = (s, [])
                order.append(k)
            texts[k][1].append(name)
    out = ["COMPONENTI DI ALTRI AUTORI IN WOLMUTI OS / COMPONENTS BY OTHER AUTHORS IN WOLMUTI OS", ""]
    out += [f"  {n}: {l}" for n, l, _ in parts]
    for k in order:
        s, names = texts[k]
        out += ["", "=" * 78, ", ".join(dict.fromkeys(names)), "=" * 78, "", s]
    p = QUI + "/kernel/src/licenze.zst"
    data = ("\n".join(out) + "\n").encode()
    c = subprocess.run(["zstd", "-19", "-c"], input=data, check=True, capture_output=True).stdout
    open(p, "wb").write(len(data).to_bytes(4, "little") + c)
    print(len(parts), "componenti,", len(order), "testi,", os.path.getsize(p) // 1024, "KiB")


nucleo()
