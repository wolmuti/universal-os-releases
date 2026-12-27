#!/usr/bin/env python3
"""Misure e impronte dei file di Wolmuti IA che il sistema scarica o copia (kernel/src/ia.txt).

mkia.py <cartella>             le scrive: si fa dopo `wolmuti-ia prepara`, prima di compilare il kernel
mkia.py --controlla <cartella> si ferma se la cartella non e' quella scritta nel kernel (lo chiede `make iso`)
"""
import hashlib
import os
import sys

QUI = os.path.dirname(os.path.abspath(__file__))
USCITA = QUI + "/../kernel/src/ia.txt"


def righe(d):
    for f in ("modello.gguf", "modello.stato"):
        with open(f"{d}/{f}", "rb") as x:
            h = hashlib.file_digest(x, "sha256").hexdigest()
        yield f"{f} {os.path.getsize(f'{d}/{f}')} {h}\n"


testo = "".join(righe(sys.argv[-1]))
if sys.argv[1] == "--controlla":
    if open(USCITA).read() != testo:
        sys.exit("I file di Wolmuti IA non sono quelli di kernel/src/ia.txt: rifare tools/mkia.py e il kernel")
else:
    open(USCITA, "w").write(testo)
    print(testo, end="")
