#!/usr/bin/env python3
"""misura_win.py <macchina> <windows.tsv> [id...]: installa e apre i programmi Mac dentro Wolmuti OS.
Gli installatori stanno sul disco esterno PROVE (cartella win). Per ognuno: schermate <id>-inst.png e <id>.png in /root/p/win,
e una riga in esiti.tsv: id, installato si/no, secondi, aperto vivo/uscito, punti cambiati, processi."""
import socket, sys, time, subprocess, re, os
vm, elenco, solo = sys.argv[1], sys.argv[2], sys.argv[3:]
D = '/root/p/mac/'; os.makedirs(D, exist_ok=True)
s = socket.socket(socket.AF_UNIX); s.connect('/tmp/s-' + vm); s.settimeout(0.2)
def leggi(sec):
    t = time.time(); o = b''
    while time.time() - t < sec:
        try: o += s.recv(65536)
        except socket.timeout: pass
    return o.decode(errors='replace')
def manda(ch):   # se la macchina e' occupata la seriale si riempie: si riprova per un minuto
    for _ in range(300):
        try: s.send(ch.encode()); return
        except socket.timeout: pass
def cmd(c, sec=4):
    leggi(0.3)
    for ch in c + '\r': manda(ch); time.sleep(0.015)
    # aspetta che torni l'invito del Terminale (la macchina puo' essere lenta), al massimo sec + 40 secondi
    o = leggi(min(sec, 1.5)); t = time.time()
    while time.time() - t < sec + 40 and not re.search(r'wolmuti [^\n]*> ?$', o.rstrip('\n')): o += leggi(0.5)
    return o
def foto(n): subprocess.run(['python3', '/root/lab/q.py', vm, 'foto:' + n], check=False); os.replace(f'/root/p/{vm}-{n}.png', D + n + '.png')
def diversi(a, b):
    r = subprocess.run(['compare', '-metric', 'AE', '-fuzz', '4%', D + a + '.png', D + b + '.png', 'null:'], capture_output=True, text=True)
    m = re.match(r'[\d.e+]+', r.stderr.strip()); return int(float(m[0])) if m else -1
def pids(): return {int(m[1]): m[2] for m in re.finditer(r'^\s+(\d+)\s+(\S+)\s+\w+', cmd('ps', 4), re.M)}
def nuovi(): return {p: n for p, n in pids().items() if p not in prima}
def chiudi():
    for _ in 1, 2:
        for p in sorted(nuovi(), reverse=True): cmd(f'kill {p}', 1)
        time.sleep(2)
def aspetta(sec, passo=15):
    t0 = time.time()
    while time.time() - t0 < sec:
        time.sleep(passo)
        if not nuovi(): return round(time.time() - t0)
    return -1
H = '/home/utente'
cmd('linux sh -c "osu-avvia true &"', 30)   # la sessione (Xvfb, dbus, audio) parte col primo programma: non va contata
prima = pids(); foto('_vuoto')
for riga in open(elenco):
    if not riga.strip() or riga.startswith('#'): continue
    i, nome, url, cpu = riga.rstrip('\n').split('\t')
    if solo and i not in solo: continue
    f = url.rsplit('.', 1)[1]; src = f'/esterni/PROVE/mac/{i}.{f}'; qui = f'{H}/Scaricati/{i}.{f}'
    cmd(f'linux mkdir -p {H}/Scaricati', 2); cmd(f'linux cp {src} {qui}', 40)
    def app(): return set(l.strip() for l in cmd(f'linux find {H}/Applicazioni -maxdepth 2 -name "*.app"', 20).splitlines() if l.strip().startswith(H))
    a0 = app()
    cmd(f'linux sh -c "osu-avvia osu-installa {qui} &"', 3)
    durata = aspetta(600); time.sleep(3); foto(i + '-inst')
    if durata < 0: chiudi()
    cmd(f'linux rm -f {qui}', 5)
    nuove = sorted(app() - a0)
    if not nuove:
        open(D + 'esiti.tsv', 'a').write(f'{i}\tno\t{durata}\t\t\t\n'); print(i, 'NON installato', durata, flush=True); continue
    dove = nuove[0]
    cmd(f'linux sh -c "osu-avvia osu-mac \'{dove}\' &"', 3)
    vivo = aspetta(90) < 0
    foto(i); n = diversi('_vuoto', i); pr = ','.join(sorted(set(nuovi().values())))[:80]
    reg = cmd('linux tail -c 900 /tmp/registro-osu-mac.txt', 4); open(D + i + '.txt', 'w').write(reg)
    chiudi()
    open(D + 'esiti.tsv', 'a').write(f"{i}\tsi\t{durata}\t{'vivo' if vivo else 'uscito'}\t{n}\t{pr}\n")
    print(i, 'installato', durata, 'vivo' if vivo else 'uscito', n, pr, flush=True)
