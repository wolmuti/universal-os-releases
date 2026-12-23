#!/usr/bin/env python3
"""Confronta i componenti di Universal OS con le vulnerabilita' note che hanno gia' una correzione.

Uso: vulnerabilita.py [rapporto.md]
In vulnerabilita-escluse.txt stanno quelle gia' esaminate che non ci riguardano, con il motivo.
Fonti: OSV (pacchetti Ubuntu e librerie Rust del kernel) e l'elenco delle versioni di Mozilla.
Esce con 1 se c'e' qualcosa da aggiornare, con 2 se una fonte non risponde.
"""
import io, json, os, re, sys, urllib.parse, urllib.request, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
OSV = "https://osv-vulnerabilities.storage.googleapis.com/"
UBUNTU = "Ubuntu:24.04:LTS"
FIREFOX = "https://product-details.mozilla.org/1.0/firefox_versions.json"


def download(url):
    with urllib.request.urlopen(url, timeout=120) as r:
        return r.read()


def deb_part(a, b):
    """Confronto di Debian tra due parti di versione: '~' viene prima di tutto, le lettere prima dei segni."""
    order = lambda c: -1 if c == "~" else ord(c) if c.isalpha() else ord(c) + 256
    while a or b:
        x, y = re.match(r"\D*", a)[0], re.match(r"\D*", b)[0]
        a, b = a[len(x):], b[len(y):]
        for i in range(max(len(x), len(y))):
            p, q = (order(x[i]) if i < len(x) else 0), (order(y[i]) if i < len(y) else 0)
            if p != q:
                return -1 if p < q else 1
        x, y = re.match(r"\d*", a)[0], re.match(r"\d*", b)[0]
        a, b = a[len(x):], b[len(y):]
        if int(x or 0) != int(y or 0):
            return -1 if int(x or 0) < int(y or 0) else 1
    return 0


def deb_older(a, b):
    def split(v):
        epoch, _, rest = v.rpartition(":")
        up, _, rev = rest.rpartition("-") if "-" in rest else (rest, "", "0")
        return int(epoch or 0), up, rev
    (e1, u1, r1), (e2, u2, r2) = split(a), split(b)
    if e1 != e2:
        return e1 < e2
    return (deb_part(u1, u2) or deb_part(r1, r2)) < 0


def semver_older(a, b):
    def key(v):
        core, _, pre = v.split("+")[0].partition("-")
        return [int(x) for x in core.split(".")], not pre, [(not p.isdigit(), int(p) if p.isdigit() else 0, p) for p in pre.split(".")]
    return key(a) < key(b)


def matches(ranges, version, older):
    """La versione che corregge il problema, se `version` ne e' colpita."""
    for r in ranges:
        start = None
        for e in r.get("events", []):
            if "introduced" in e:
                start = e["introduced"]
            elif "fixed" in e and start is not None:
                if (start == "0" or not older(version, start)) and older(version, e["fixed"]):
                    return e["fixed"]
                start = None
    return None


def scan(ecosystem, installed, older):
    zf = zipfile.ZipFile(io.BytesIO(download(OSV + urllib.parse.quote(ecosystem) + "/all.zip")))
    names = {n.encode() for n, _ in installed}
    found = {}
    for entry in zf.namelist():
        raw = zf.read(entry)
        if names.isdisjoint(re.findall(rb'"name":\s*"([^"]+)"', raw)):
            continue
        v = json.loads(raw)
        if v.get("withdrawn"):
            continue
        for a in v.get("affected", []):
            p = a.get("package", {})
            if p.get("ecosystem") != ecosystem or a.get("database_specific", {}).get("informational"):
                continue
            for name, version in installed:
                if name == p["name"]:
                    if fix := matches(a.get("ranges", []), version, older):
                        found.setdefault((name, version), []).append((v["id"], fix, severity(v)))
    return found


def severity(v):
    words = [str(s.get("score", "")) for s in v.get("severity", [])] + [str(v.get("database_specific", {}).get("severity", ""))]
    words += [str(a.get("ecosystem_specific", {}).get("priority", "")) for a in v.get("affected", [])]
    for level in ("critical", "high"):
        if any(w.lower() == level for w in words):
            return level
    return ""


def main():
    installed, crates, firefox = [], [], None
    for line in open(f"{HERE}/componenti.txt", encoding="utf-8"):
        kind, name, version = line.split()
        if kind == "ubuntu":
            installed.append((name, version))
        else:
            firefox = version
    lock = open(f"{HERE}/../kernel/Cargo.lock", encoding="utf-8").read()
    crates = re.findall(r'\[\[package\]\]\nname = "(.+)"\nversion = "(.+)"\nsource', lock)

    skip = set()
    for line in open(f"{HERE}/vulnerabilita-escluse.txt", encoding="utf-8"):
        if not line.startswith("#") and len(p := line.split(maxsplit=3)) == 4:
            skip.add(tuple(p[:3]))

    out, missing = [], []
    for title, eco, items, older in (
        ("Sistema (librerie Rust)", "crates.io", crates, semver_older),
        ("Applicazioni (pacchetti Ubuntu)", UBUNTU, installed, deb_older),
    ):
        try:
            found = scan(eco, items, older)
        except OSError as e:
            missing.append(f"{title}: fonte non raggiungibile ({e})")
            continue
        found = {k: l for k, v in found.items() if (l := [x for x in v if (*k, x[0]) not in skip])}
        if found:
            out += [f"## {title}", ""]
        rank = lambda l: (0 if any(x[2] == "critical" for x in l) else 1 if any(x[2] == "high" for x in l) else 2, -len(l))
        for (name, version), l in sorted(found.items(), key=lambda kv: rank(kv[1])):
            fix = l[0][1]
            for x in l:
                fix = x[1] if older(fix, x[1]) else fix
            ids = sorted({x[0] for x in l}, reverse=True)
            level = {0: " **(critica)**", 1: " (alta)"}.get(rank(l)[0], "")
            more = f" e altre {len(ids) - 6}" if len(ids) > 6 else ""
            links = ", ".join(f"[{i}](https://osv.dev/vulnerability/{i})" for i in ids[:6])
            out.append(f"- `{name}` {version} → {fix}{level}: {links}{more}")
        if found:
            out.append("")
    try:
        latest = json.loads(download(FIREFOX))["LATEST_FIREFOX_VERSION"]
        if firefox and deb_older(firefox, latest):
            out += ["## Firefox", "", f"- {firefox} → {latest}: ogni versione nuova corregge anche problemi di sicurezza.", ""]
    except OSError as e:
        missing.append(f"Firefox: fonte non raggiungibile ({e})")

    text = "\n".join(out) if out else "Nessuna vulnerabilità nota con una correzione disponibile.\n"
    if missing:
        text += "\n\n" + "\n".join(f"Non controllato. {m}" for m in missing) + "\n"
    print(text)
    if len(sys.argv) > 1:
        with open(sys.argv[1], "w", encoding="utf-8") as f:
            f.write(text)
    return 1 if out else 2 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
