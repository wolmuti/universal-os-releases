#!/usr/bin/env python3
"""Sorgenti dei pacchetti open source inclusi nella raccolta delle applicazioni.

Le licenze GPL e LGPL chiedono di offrire, insieme ai programmi, i sorgenti esatti della
versione distribuita. Questo strumento li trova negli indici di Ubuntu.

  fonti.py elenco <radice> <cartella>    scrive <cartella>/fonti.txt (pacchetto, versione, file, impronte)
  fonti.py scarica <cartella>            scarica i file in <cartella>/sorgenti, controlla le impronte
                                         e prepara archivi .tar da meno di 1900 MB per la release
"""
import hashlib, lzma, os, re, subprocess, sys, tarfile, urllib.parse, urllib.request
from concurrent.futures import ThreadPoolExecutor

BASE = "http://archive.ubuntu.com/ubuntu/"


def paragraphs(text):
    for p in text.split("\n\n"):
        d, k = {}, None
        for line in p.split("\n"):
            if line[:1] in (" ", "\t"):
                d[k] += "\n" + line.strip()
            elif ":" in line:
                k, v = line.split(":", 1)
                d[k] = v.strip()
        if d:
            yield d


def elenco(root, out):
    wanted = {}
    for d in paragraphs(open(root + "/var/lib/dpkg/status").read()):
        if "installed" not in d.get("Status", ""):
            continue
        m = re.match(r"(\S+)(?: \((.+)\))?", d.get("Source", d["Package"]))
        wanted.setdefault((m[1], m[2] or d["Version"]), []).append(d["Package"])
    found = {}
    for suite in ("noble", "noble-updates", "noble-security"):
        for part in ("main", "universe"):
            with urllib.request.urlopen(f"{BASE}dists/{suite}/{part}/source/Sources.xz") as r:
                for d in paragraphs(lzma.decompress(r.read()).decode()):
                    key = (d["Package"], d["Version"])
                    if key in wanted:
                        found[key] = (d["Directory"], [l.split() for l in d["Checksums-Sha256"].split("\n") if l])
    total = 0
    with open(out + "/fonti.txt", "w") as f:
        for key, packs in sorted(wanted.items()):
            f.write(f"\n{key[0]} {key[1]}  ({' '.join(sorted(packs))})\n")
            if key not in found:
                f.write(f"  MANCA: https://launchpad.net/ubuntu/+source/{key[0]}/{key[1]}\n")
                print("manca", *key)
                continue
            where, files = found[key]
            for sha, size, name in files:
                total += int(size)
                f.write(f"  {sha} {size} {BASE}{where}/{name}\n")
    print(f"{len(wanted)} sorgenti, {len(found)} trovati, {total / 1e6:.0f} MB")


def scarica(out):
    os.makedirs(out + "/sorgenti", exist_ok=True)
    jobs = [l.split() for l in open(out + "/fonti.txt") if re.match(r"  [0-9a-f]{64} ", l)]

    def one(job):
        sha, _, url = job
        path = f"{out}/sorgenti/{urllib.parse.unquote(os.path.basename(url))}"
        for _ in range(4):
            if os.path.exists(path):
                with open(path, "rb") as f:
                    if hashlib.file_digest(f, "sha256").hexdigest() == sha:
                        return path
            subprocess.run(["curl", "-sfL", "-o", path, url])
        sys.exit(f"non scaricato: {url}")

    with ThreadPoolExecutor(8) as pool:
        paths = sorted(set(pool.map(one, jobs)))
    n, size, tar = 0, 1 << 40, None
    for p in paths:
        if size + os.path.getsize(p) > 1_900_000_000:
            if tar:
                tar.close()
            n, size = n + 1, 0
            tar = tarfile.open(f"{out}/sorgenti-pacchetti-{n}.tar", "w")
        tar.add(p, os.path.basename(p))
        size += os.path.getsize(p)
    tar.close()
    print(f"{len(paths)} file in {n} archivi")


{"elenco": elenco, "scarica": scarica}[sys.argv[1]](*sys.argv[2:])
