#!/usr/bin/env python3
"""Firma degli aggiornamenti di Universal OS su GitHub Actions. Usa solo Python e openssl.

  firma.py controlla   legge da-firmare/aggiornamento.txt e controlla che la release abbia proprio quei file
  firma.py firma       firma con CHIAVE_FIRMA e PASSWORD_FIRMA, verifica e mette i due file nella radice

La chiave non si scrive mai su disco e non si stampa: openssl la riceve dallo standard input.
Il formato del file .key e' quello di firma-universal-os.exe.
"""
import hashlib, hmac, os, re, subprocess, sys, urllib.request

NUOVO, TESTO, FIRMA, PUBBLICA = "da-firmare/aggiornamento.txt", "aggiornamento.txt", "aggiornamento.firma", "firma/chiave-pubblica.txt"
CONTESTO = b"UniversalOS-aggiornamento-v1\n"  # lo stesso testo in kernel/src/aggiorna.rs
RELEASE = os.environ.get("INDIRIZZO_RELEASE", "https://github.com/wolmuti/universal-os-releases/releases/download")
FILE = {"sistema": "kernel", "app": "applicazioni.img"}


def errore(t):
    sys.exit("ERRORE: " + t)


def leggi(f):
    with open(f, "rb") as h:
        return h.read()


def campi(dati):
    try:
        righe = dati.decode("utf-8").split("\n")
    except UnicodeDecodeError:
        errore("il file non e' testo UTF-8")
    if righe[0] != "UniversalOS aggiornamento 1" or righe[-1] != "" or b"\r" in dati:
        errore("non e' un file di aggiornamento di Universal OS")
    c = {}
    for r in righe[1:-1]:
        k, uguale, v = r.partition("=")
        if not uguale or (k in c and k != "avviso"):
            errore("riga non valida o ripetuta: " + k[:40])
        c[k] = v
    if not re.fullmatch(r"[1-9]\d{0,8}", c.get("numero", "")) or not re.fullmatch(r"v\d+\.\d+\.\d+", c.get("tag", "")):
        errore("numero o tag non validi")
    if not any(k in c for k in FILE):
        errore("non contiene ne' il sistema ne' le applicazioni")
    return c


def openssl(*a, dati=None):
    # Gli errori di openssl non si mostrano: potrebbero riguardare la chiave.
    return subprocess.run(["openssl", *a], input=dati, capture_output=True)


def verifica(testo, firma_esa):
    """La firma controllata come fa il sistema, con la chiave pubblica che sta nella ISO."""
    if not re.fullmatch(rb"[0-9a-f]{128}\n", firma_esa):
        return False
    der = bytes.fromhex("302a300506032b6570032100") + bytes.fromhex(leggi(PUBBLICA).decode().strip())
    letti = []
    try:
        for d in (der, bytes.fromhex(firma_esa.decode().strip()), CONTESTO + testo):  # dati pubblici, in memoria
            f = os.memfd_create("firma", 0)
            letti.append(f)
            os.write(f, d)
        p = [f"/proc/{os.getpid()}/fd/{f}" for f in letti]
        return openssl("pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER", "-inkey", p[0], "-sigfile", p[1], "-in", p[2]).returncode == 0
    finally:
        for f in letti:
            os.close(f)


def controlla():
    dati = leggi(NUOVO)
    c = campi(dati)
    if os.path.exists(TESTO):
        prima = campi(leggi(TESTO))
        if int(c["numero"]) <= int(prima["numero"]):
            errore(f"il numero {c['numero']} deve superare quello pubblicato, {prima['numero']}")
    for parte, nome in FILE.items():
        if parte not in c:
            continue
        if c.get(parte + ".file") != nome:
            errore("nome di file inatteso per " + parte)
        h, n = hashlib.sha256(), 0
        try:
            with urllib.request.urlopen(f"{RELEASE}/{c['tag']}/{nome}", timeout=60) as r:
                while b := r.read(1 << 20):
                    h.update(b)
                    n += len(b)
        except OSError as e:
            errore(f"{nome} non si scarica dalla release {c['tag']} ({e}): prima va pubblicata la release")
        if str(n) != c.get(parte + ".byte") or h.hexdigest() != c.get(parte + ".sha256"):
            errore(f"{nome} nella release {c['tag']} non e' quello indicato")
        print(f"{nome}: uguale a quello della release {c['tag']}")
    print("sha256 di aggiornamento.txt:", hashlib.sha256(dati).hexdigest())
    if s := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(s, "a") as h:
            h.write("### Aggiornamento da firmare\n\nI file della release sono uguali a quelli indicati qui.\n\n"
                    + "".join("    " + r + "\n" for r in dati.decode().splitlines()))


def seme():
    """Apre la chiave privata: PBKDF2-HMAC-SHA512, i primi 32 byte cifrano, gli altri autenticano."""
    chiave, password = os.environ.pop("CHIAVE_FIRMA", ""), os.environ.pop("PASSWORD_FIRMA", "").rstrip("\r\n")
    if not chiave.strip() or not password:
        errore("mancano i segreti CHIAVE_FIRMA e PASSWORD_FIRMA nell'ambiente 'firma'")
    c = dict(r.strip().split("=", 1) for r in chiave.splitlines() if "=" in r)
    try:
        giri = int(c["giri"])
        sale, cifrato, mac = (bytes.fromhex(c[k]) for k in ("sale", "chiave", "controllo"))
    except (KeyError, ValueError):
        errore("CHIAVE_FIRMA non contiene tutto il testo del file .key")
    if not 1000 <= giri <= 10_000_000 or (len(sale), len(cifrato), len(mac)) != (16, 32, 64):
        errore("CHIAVE_FIRMA non contiene tutto il testo del file .key")
    k = hashlib.pbkdf2_hmac("sha512", password.encode(), sale, giri, 64)
    if not hmac.compare_digest(hmac.digest(k[32:], sale + cifrato, "sha512"), mac):
        errore("PASSWORD_FIRMA e' sbagliata, oppure la chiave e' incompleta")
    return bytes(a ^ b for a, b in zip(cifrato, k))


def firma():
    dati = leggi(NUOVO)
    campi(dati)
    der = bytes.fromhex("302e020100300506032b657004220420") + seme()
    f = os.memfd_create("testo", 0)
    os.write(f, CONTESTO + dati)
    r = openssl("pkeyutl", "-sign", "-rawin", "-keyform", "DER", "-inkey", "/dev/stdin", "-in", f"/proc/{os.getpid()}/fd/{f}", dati=der)
    if r.returncode or len(r.stdout) != 64:
        errore("openssl non ha firmato")
    esa = (r.stdout.hex() + "\n").encode()
    if not verifica(dati, esa):
        errore("la chiave privata non corrisponde alla chiave pubblica di Universal OS: non pubblico niente")
    for nome, d in ((TESTO, dati), (FIRMA, esa)):
        with open(nome, "wb") as h:
            h.write(d)
    os.remove(NUOVO)
    print("Firmato e verificato con la chiave pubblica di Universal OS.")


if __name__ == "__main__":
    {"controlla": controlla, "firma": firma}[sys.argv[1]]()
