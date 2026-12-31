#!/usr/bin/env python3
"""Le cinque lingue di Wolmuti OS.

Italiano e inglese stanno nel codice, uno accanto all'altro: t("italiano", "english"). Francese, portoghese
e spagnolo stanno in kernel/testi/lingue/{fr,pt,es}.txt: una riga con il testo inglese, una con la traduzione
(preceduta da '> '), una vuota. Gli accapo si scrivono \\n.

Lo stesso per gli script, il livello Windows e quello Mac: t "italiano" "english" (script), T_, TA_, T, dice (C),
con le traduzioni in tools/lingue/{fr,pt,es}.txt. Qui le stringhe sono come nel sorgente, senza virgolette.

  tools/lingue.py script <file> <uscita>   lo script con le cinque lingue in ogni t: t "it" "en" "fr" "pt" "es"
  tools/lingue.py c <uscita>               le tabelle per i sorgenti C (lingue_c.h)
  tools/lingue.py mancano fr altri         i testi di script e C ancora da tradurre
  tools/lingue.py              controlla: esce con 1 se manca o avanza una traduzione, o se i segnaposto {} non tornano
  tools/lingue.py mancano fr   scrive i testi inglesi ancora da tradurre
"""
import re, sys, glob, os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
LANGS = ("fr", "pt", "es")
STR = r'"((?:[^"\\]|\\.)*)"'
PAIR = STR + r'\s*,\s*' + STR

def unescape(s):
    s = re.sub(r'\\\n\s*', '', s)
    return s


def code(s):
    """Toglie i commenti di riga, senza toccare le stringhe."""
    return re.sub(r'("(?:[^"\\]|\\.)*")|//[^\n]*', lambda m: m[1] or "", s)


def pairs():
    """(inglese, italiano, file) di ogni testo del kernel."""
    out = []
    for f in sorted(glob.glob(ROOT + "/kernel/src/**/*.rs", recursive=True)):
        name = os.path.relpath(f, ROOT + "/kernel/src")
        s = code(open(f, encoding="utf-8").read())
        found = [(m[2], m[3]) for m in re.finditer(r'(?<![\w])(t\(|tell\(|tf!\(|say!\()\s*' + PAIR, s)]
        found += [(m[1], m[2]) for m in re.finditer(r'boot!\([^;]*?' + PAIR, s)]
        # Coppie scelte da un if o da un match dentro t().
        for m in re.finditer(r'(?<!\w)t\(\s*(?!")', s):
            i, depth = m.end(), 1
            while depth and i < len(s):
                if s[i] == '"':
                    i = re.compile(STR).match(s, i).end()
                    continue
                depth += (s[i] in "([{") - (s[i] in ")]}")
                i += 1
            lits = re.findall(STR, s[m.end():i])
            if len(lits) >= 2 and len(lits) % 2 == 0:
                found += list(zip(lits[:len(lits) // 2], lits[len(lits) // 2:]))
        # Elenchi segnati con "// lingue" sulla riga prima.
        raw = open(f, encoding="utf-8").read()
        for m in re.finditer(r'// lingue\n', raw):
            found += listed(raw, m.end())
        if name == "comandi.rs":
            for l in raw.splitlines():
                m = re.match(r'\s+\d "', l)
                if m:
                    x = re.findall(STR, l)
                    # I nomi dei comandi e gli esempi restano quelli inglesi.
                    found += [(x[2], x[3]), (x[4], x[5])]
        out += [(unescape(e), unescape(i), name) for i, e in found]
    return out


def listed(s, i):
    """Le coppie di un elenco: in ogni parentesi non preceduta da un nome, le ultime due stringhe."""
    out, stack = [], []
    while i < len(s):
        if s[i] == '"':
            m = re.compile(STR, re.S).match(s, i)
            if stack:
                stack[-1][1].append(m[1])
            i = m.end()
            continue
        if s.startswith("//", i):
            i = s.index("\n", i)
        if s.startswith("];", i) or s.startswith("][", i) or s.startswith("\n}", i):
            break
        if s[i] == "(":
            stack.append((bool(re.match(r"\w", s[i - 1])), []))
        elif s[i] == ")":
            called, v = stack.pop()
            if not called and len(v) > 1:
                out.append((v[-2], v[-1]))
        i += 1
    return out


def words(s):
    return bool(re.search(r'[A-Za-zÀ-ÿ]{2}', re.sub(r'\{[^}]*\}|\\.', '', s)))


def keys():
    seen = {}
    for e, i, f in pairs():
        if words(e):
            seen.setdefault(e, (set(), f))[0].add(i)
    return seen


def load(lang, where="kernel/testi/lingue"):
    d, k = {}, None
    p = f"{ROOT}/{where}/{lang}.txt"
    if os.path.exists(p):
        for l in open(p, encoding="utf-8").read().split("\n"):
            if l.startswith("> "):
                d[k] = l[2:]
            elif l and not l.startswith("# "):
                k = l
    return d


def marks(s):
    n, out = 0, []
    for m in re.finditer(r'\{\{|\}\}|\{(\d*)(:[^}]*)?\}', s):
        if m[0] in ("{{", "}}"):
            continue
        out.append((int(m[1]) if m[1] else n, m[2] or ""))
        n += not m[1]
    return sorted(set(out))


def word(s, i):
    """Dove finisce la parola di shell che comincia in s[i]: virgolette e $(...) uno dentro l'altro."""
    quote = False
    while i < len(s):
        c = s[i]
        if c == "\\":
            i += 2
        elif c == '"':
            quote = not quote
            i += 1
        elif c == "'" and not quote:
            i = s.index("'", i + 1) + 1
        elif s.startswith("$(", i):
            i, depth = i + 2, 1
            while depth:
                if s[i] in "\"'\\":
                    i = word(s, i) if s[i] != "\\" else i + 2
                    continue
                depth += (s[i] == "(") - (s[i] == ")")
                i += 1
        elif not quote and c in " \t\n;|&()<>":
            break
        else:
            i += 1
    return i


def script(s):
    """(inizio, fine, inglese) di ogni t dello script; l'inglese senza le virgolette esterne."""
    for m in re.finditer(r"(?:(?<=\$\()|(?<=[;{)] )|(?<=&& )|(?<=\|\| )|(?<=then )|(?<=else )|(?<=\n)|(?<=\n  )|(?<=    ))(?:t|tr_|male) (?=\S)", s):
        a = word(s, m.end())
        if s[a:a + 1] != " ":
            continue
        b = word(s, a + 1)
        if re.match(r" [^\s;|&)>#]", s[b:b + 2]):
            continue    # ha gia' tutte le lingue
        e = s[a + 1:b]
        if e in ("en", '"$2"') or not words(re.sub(r"\$\w+|\$\{[^}]*\}", "", e)):
            continue
        yield a + 1, b, e[1:-1] if e[0] in "\"'" else e


SCRIPTS = [p for p in sorted(glob.glob(ROOT + "/tools/linux/osu-*")) if not p.endswith(".c")]


def others():
    """I testi di script e sorgenti C: {gruppo: {inglese: file}}."""
    out = {}
    for f in SCRIPTS:
        for _, _, e in script(open(f, encoding="utf-8").read()):
            out.setdefault("SCRIPT", {})[e] = os.path.basename(f)
    for g, fun, files in (("FINESTRE", "T_", "windows/src/*.c"), ("AVVISI", "TA_", "windows/src/*.c"),
                          ("BLOCCO", "T", "windows/programmi/bloccnote.c"), ("MAC", "(?:dice|no|errore)", "tools/mac/*.[cm]")):
        for f in sorted(glob.glob(f"{ROOT}/{files}")):
            s = open(f, encoding="utf-8").read()
            for m in re.finditer(r"(?<![\w#])" + fun + r"\(\s*" + PAIR + r"\s*\)", s):
                if words(re.sub(r"%\S*", "", m[2])):
                    out.setdefault(g, {})[m[2]] = os.path.basename(f)
    return out


def signs(s):
    return sorted(re.findall(r"%[-0-9.]*(?:l?[sdu])|\$\w+|\$\{[^}]*\}|\$\(+[^)]*\)|\\[nt]", s))


def main():
    a = sys.argv[1:]
    T = {l: load(l, "tools/lingue") for l in LANGS}
    if a[:1] == ["script"]:
        s, out, last = open(a[1], encoding="utf-8").read(), [], 0
        for _, b, e in script(s):
            out.append(s[last:b] + "".join(f' "{T[l][e]}"' for l in LANGS))
            last = b
        open(a[2], "w", encoding="utf-8").write("".join(out) + s[last:])
        return 0
    if a[:1] == ["c"]:
        with open(a[1], "w", encoding="utf-8") as h:
            h.write("// Fatto da tools/lingue.py: non modificare. V(inglese, francese, portoghese, spagnolo)\n")
            for g, d in others().items():
                if g != "SCRIPT":
                    h.write(f"#ifdef LINGUE_{g}\n" + "".join(f'V("{e}", ' + ", ".join(f'"{T[l][e]}"' for l in LANGS) + ")\n" for e in d) + "#endif\n")
        return 0
    o = {e: f for d in others().values() for e, f in d.items()}
    if a[:1] == ["mancano"] and a[2:] == ["altri"]:
        print("\n".join(e for e in o if e not in T[a[1]]))
        return 0
    k = keys()
    if sys.argv[1:2] == ["mancano"]:
        d = load(sys.argv[2])
        for e in k:
            if e not in d:
                print(e if len(sys.argv) < 4 else f"{e}   <{'|'.join(k[e][0])}>")
        return 0
    bad = 0
    for lang in LANGS:
        d = load(lang)
        for e in k:
            if e not in d:
                print(f"{lang}: manca la traduzione di: {e}   ({k[e][1]})")
            elif marks(e) != marks(d[e]):
                print(f"{lang}: segnaposto diversi: {e} / {d[e]}")
            else:
                continue
            bad += 1
        for e in d:
            if e not in k:
                print(f"{lang}: traduzione che non serve piu': {e}")
                bad += 1
    for lang in LANGS:
        d = T[lang]
        for e, f in o.items():
            if e not in d:
                print(f"{lang}: manca la traduzione di: {e}   ({f})")
            elif signs(e) != signs(d[e]) or e.count("|") != d[e].count("|") or bool(re.search("&[^& ]", e)) != bool(re.search("&[^& ]", d[e])):
                print(f"{lang}: segnaposto diversi: {e} / {d[e]}")
            else:
                continue
            bad += 1
        for e in d:
            if e not in o:
                print(f"{lang}: traduzione che non serve piu' (tools): {e}")
                bad += 1
    print(f"{len(k) + len(o)} testi in {len(LANGS) + 2} lingue, {bad} da sistemare")
    return bad > 0


if __name__ == "__main__":
    sys.exit(main())
