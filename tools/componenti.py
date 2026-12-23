#!/usr/bin/env python3
"""Elenca i programmi contenuti nell'immagine delle applicazioni: componenti.py <radice> > tools/componenti.txt

Serve a tools/vulnerabilita.py, che ogni giorno li confronta con le vulnerabilita' note.
"""
import re, sys

root = sys.argv[1]
out = set()
for block in open(f"{root}/var/lib/dpkg/status", encoding="utf-8").read().split("\n\n"):
    f = dict(re.findall(r"^([A-Za-z-]+): (.*)$", block, re.M))
    if " installed" not in f.get("Status", ""):
        continue
    # "Source: nome (versione)": la versione c'e' solo se e' diversa da quella del pacchetto.
    m = re.fullmatch(r"(\S+)(?: \((.+)\))?", f.get("Source", f["Package"]))
    out.add(f"ubuntu {m[1]} {m[2] or f['Version']}")
ini = open(f"{root}/opt/firefox/application.ini", encoding="utf-8").read()
out.add("firefox firefox " + re.search(r"^Version=(.+)$", ini, re.M)[1])
print("\n".join(sorted(out)))
