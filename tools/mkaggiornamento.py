#!/usr/bin/env python3
"""Prepara un aggiornamento: scrive aggiornamento.txt, da firmare con firma-universal-os.exe.

Uso: mkaggiornamento.py <cartella> <numero> [--sistema VERSIONE FILE] [--app VERSIONE FILE]
        [--critico] [--nota-it TESTO] [--nota-en TESTO] [--avviso "FINO|IT|EN"]... [--tag TAG]

Il numero cresce a ogni pubblicazione: il sistema rifiuta un numero piu' basso di uno gia' visto.
Nella cartella finiscono anche i file da caricare nella release (collegamenti, se possibile).
"""
import argparse, datetime, hashlib, os, re, shutil

p = argparse.ArgumentParser()
p.add_argument("cartella")
p.add_argument("numero", type=int)
p.add_argument("--sistema", nargs=2)
p.add_argument("--app", nargs=2)
p.add_argument("--critico", action="store_true")
p.add_argument("--nota-it", default="")
p.add_argument("--nota-en", default="")
p.add_argument("--avviso", action="append", default=[])
p.add_argument("--tag")
a = p.parse_args()
os.makedirs(a.cartella, exist_ok=True)

for text in [a.nota_it, a.nota_en, *a.avviso]:
    assert "\n" not in text, "le note stanno su una riga"
for n in a.avviso:
    assert re.fullmatch(r"\d+\.\d+\.\d+\|[^|]+\|[^|]+", n), "avviso: FINO|IT|EN"

out = ["UniversalOS aggiornamento 1", f"numero={a.numero}", f"data={datetime.date.today()}"]
main = a.sistema or a.app
out.append(f"tag={a.tag or 'v' + (main[0] if main else str(a.numero))}")
out.append(f"critico={int(a.critico)}")
for key, name, item in (("sistema", "kernel", a.sistema), ("app", "applicazioni.img", a.app)):
    if not item:
        continue
    version, path = item
    assert re.fullmatch(r"\d+\.\d+\.\d+", version), "versione: N.N.N"
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while b := f.read(1 << 20):
            h.update(b)
    dst = os.path.join(a.cartella, name)
    if not os.path.exists(dst) or not os.path.samefile(path, dst):
        if os.path.exists(dst):
            os.unlink(dst)
        try:
            os.link(path, dst)
        except OSError:
            shutil.copyfile(path, dst)
    out += [f"{key}={version}", f"{key}.file={name}", f"{key}.byte={os.path.getsize(path)}", f"{key}.sha256={h.hexdigest()}"]
out += [f"note.it={a.nota_it}", f"note.en={a.nota_en}"] + [f"avviso={n}" for n in a.avviso]
with open(os.path.join(a.cartella, "aggiornamento.txt"), "w", newline="\n") as f:
    f.write("\n".join(out) + "\n")
print("\n".join(out))
