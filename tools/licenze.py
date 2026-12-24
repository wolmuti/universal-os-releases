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
        ("JetBrains Mono (carattere del Terminale)", "OFL-1.1", [QUI + "/fonts/OFL-JBMono.txt"]),
        ("zstd (compressione, parte che legge)", "BSD-3-Clause", [QUI + "/kernel/zstd/LICENSE"]),
    ]
    parts.append(("mingw-w64 (pezzi di avvio nello strato Windows)", "ZPL-2.1", [QUI + "/windows/LICENZA-mingw-w64.txt"]))
    for p in sorted(meta["packages"], key=lambda p: p["name"]):
        if p["id"] in used and p["source"]:
            d = os.path.dirname(p["manifest_path"])
            files = sorted(f for f in glob.glob(d + "/*") + glob.glob(d + "/LICENSES/*") if NAMES.match(os.path.basename(f)) and os.path.isfile(f) or "/LICENSES/" in f)
            parts.append((f"{p['name']} {p['version']}", p["license"] or "?", files))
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
    out = ["COMPONENTI DI ALTRI AUTORI IN UNIVERSAL OS / COMPONENTS BY OTHER AUTHORS IN UNIVERSAL OS", ""]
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
