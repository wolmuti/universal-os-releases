#!/usr/bin/env python3
"""Raccoglie i testi delle licenze open source.

  licenze.py nucleo                scrive kernel/src/licenze.zst: licenze di cio' che sta dentro il nucleo
  licenze.py radice <radice>       scrive <radice>/usr/share/licenze/: elenco dei componenti della raccolta
"""
import glob, html, json, os, re, shutil, subprocess, sys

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
        ("zstd (compressione, parte che legge)", "BSD-3-Clause", [QUI + "/kernel/zstd/LICENSE"]),
    ]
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
    out = ["COMPONENTI NEL NUCLEO DI UNIVERSAL OS / COMPONENTS IN THE UNIVERSAL OS KERNEL", ""]
    out += [f"  {n}: {l}" for n, l, _ in parts]
    for k in order:
        s, names = texts[k]
        out += ["", "=" * 78, ", ".join(dict.fromkeys(names)), "=" * 78, "", s]
    p = QUI + "/kernel/src/licenze.zst"
    data = ("\n".join(out) + "\n").encode()
    c = subprocess.run(["zstd", "-19", "-c"], input=data, check=True, capture_output=True).stdout
    open(p, "wb").write(len(data).to_bytes(4, "little") + c)
    print(len(parts), "componenti,", len(order), "testi,", os.path.getsize(p) // 1024, "KiB")


HAND = [   # cio' che non viene dai pacchetti: nome, versione, licenza, testo, sorgenti
    ("Firefox", None, "MPL-2.0", "/usr/share/common-licenses/MPL-2.0", "https://archive.mozilla.org/pub/firefox/releases/{v}/source/"),
    ("Wine", "10.0", "LGPL-2.1+", "/usr/share/licenze/wine.txt", "https://dl.winehq.org/wine/source/10.0/"),
    ("Inter", "4", "OFL-1.1", "/usr/share/fonts/truetype/inter/OFL-Inter.txt", "https://github.com/rsms/inter"),
    ("mingw-w64 (nello strato Windows)", "", "ZPL-2.1", "/usr/share/licenze/mingw-w64.txt", "https://www.mingw-w64.org"),
]


def radice(root):
    d = root + "/usr/share/licenze"
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    src = os.environ.get("WINE_SRC", "/work/wine-src")
    open(d + "/wine.txt", "w").write(open(src + "/LICENSE").read() + "\n" + open(src + "/COPYING.LIB").read())
    shutil.copy("/usr/share/doc/mingw-w64-common/copyright", d + "/mingw-w64.txt")
    rows = []
    for n, v, l, t, s in HAND:
        if n == "Firefox":
            v = re.search(r"^Version=(.+)$", open(root + "/opt/firefox/application.ini").read(), re.M)[1]
        rows.append((n, v, l, t, s.format(v=v)))
    for p in open(root + "/var/lib/dpkg/status").read().split("\n\n"):
        f = dict(re.findall(r"^(\S+): (.*)$", p, re.M))
        if "installed" not in f.get("Status", ""):
            continue
        n, v = f["Package"], f["Version"]
        source = re.sub(r"\s*\((.*)\)", r" \1", f.get("Source", n)).split()
        text = f"/usr/share/doc/{n}/copyright"
        path = root + text
        if os.path.islink(root + f"/usr/share/doc/{n}"):
            path = root + "/usr/share/doc/" + os.path.basename(os.readlink(root + f"/usr/share/doc/{n}")) + "/copyright"
            text = path[len(root):]
        if not os.path.exists(path) or not os.path.getsize(os.path.realpath(path) if not os.path.islink(path) else path):
            sys.exit(f"manca il testo della licenza di {n}")
        s = open(path, encoding="utf-8", errors="replace").read()
        kinds = sorted({re.split(r"\s+with\s+|\s*,\s*|\s+and\s+|\s+or\s+", k.strip())[0] for k in re.findall(r"^License:[ \t]*(\S.*)$", s, re.M)})
        if not kinds:   # testi non strutturati: valgono i nomi delle licenze comuni che citano
            kinds = sorted(set(re.findall(r"common-licenses/([\w.-]*[\w])", s))) or ["vedi il testo / see the text"]
        rows.append((n, v, ", ".join(kinds[:6]) + (" …" if len(kinds) > 6 else ""), text, f"https://launchpad.net/ubuntu/+source/{source[0]}/{source[1] if len(source) > 1 else v}"))
    e = html.escape
    for lang, title, intro, words in (
        ("it", "Componenti open source", "Questi programmi e librerie di altri autori sono inclusi in Universal OS by wolmuti (beta, solo per studio e test). Ognuno resta sotto la propria licenza: premi il nome per leggerne il testo completo, anche senza Internet.", ("licenza", "sorgenti")),
        ("en", "Open source components", "These programs and libraries by other authors are included in Universal OS by wolmuti (beta, for study and testing only). Each stays under its own licence: press the name to read the full text, even without Internet.", ("licence", "source code")),
    ):
        o = [f"<html><head><title>{title}</title></head><body><h1>{title}</h1><p>{intro}</p><h2>{'Testi comuni' if lang == 'it' else 'Common texts'}</h2><p>"]
        o.append(", ".join(f'<a href="/usr/share/common-licenses/{x}">{x}</a>' for x in sorted(os.listdir(root + "/usr/share/common-licenses"))) + "</p>")
        o.append(f"<h2>{len(rows)} {'componenti' if lang == 'it' else 'components'}</h2><ul>")
        o += [f'<li><a href="{e(t)}">{e(n)}</a> {e(v)}: {e(l)}. <a href="{e(s)}">{words[1]}</a></li>' for n, v, l, t, s in rows]
        o.append("</ul></body></html>")
        open(f"{d}/{lang}.html", "w").write("\n".join(o))
    print(len(rows), "componenti")
    bad = [r[:3] for r in rows if re.search(r"(?i)non-?free|proprietary|commercial|CC-BY-NC", r[2])]
    print("da guardare:", bad)


{"nucleo": nucleo, "radice": radice}[sys.argv[1]](*sys.argv[2:])
