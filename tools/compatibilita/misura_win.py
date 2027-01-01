#!/usr/bin/env python3
"""misura_win.py <macchina> <windows.tsv> [id...]: installa e apre i programmi Windows dentro Wolmuti OS.
Gli installatori stanno sul disco esterno PROVE (cartella win). Per ognuno: schermate <id>-inst.png e <id>.png in /root/p/win,
e una riga in esiti.tsv: id, installato si/no, secondi, aperto vivo/uscito, punti cambiati, processi."""
import socket, sys, time, subprocess, re, os
vm, elenco, solo = sys.argv[1], sys.argv[2], sys.argv[3:]
D = '/root/p/win/'; os.makedirs(D, exist_ok=True)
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
    i, nome, url, opz, exe = riga.rstrip('\n').split('\t')
    if solo and i not in solo: continue
    f = url.rsplit('.', 1)[1]; src = f'/esterni/PROVE/win/{i}.{f}'; qui = f'{H}/Scaricati/{i}.{f}'
    cmd(f'linux mkdir -p {H}/Scaricati', 2); cmd(f'linux cp {src} {qui}', 25)
    t0 = time.time()
    if opz == 'diretto': dove = qui; durata = 0
    else:
        if opz == 'zip': cmd(f'linux 7z x -y -o{H}/Windows/{i} {qui}', 60)
        elif opz == 'msi': cmd(f'linux sh -c "osu-avvia osu-installa {qui} &"', 3)
        else: cmd(f'linux sh -c "osu-avvia osu-windows {qui} {opz} &"', 3)
        durata = aspetta(900) if opz != 'zip' else 0
        foto(i + '-inst')
        if durata < 0: chiudi()
        r = cmd(f'linux find {H}/Windows -iname "{exe}"', 30)
        trovati = [l.strip() for l in r.splitlines() if l.strip().startswith(H)]
        dove = trovati[0] if trovati else ''
    reg = cmd('linux tail -c 500 /tmp/registro-windows.txt', 4)
    if not dove:
        open(D + 'esiti.tsv', 'a').write(f'{i}\tno\t{durata}\t\t\t\n'); open(D + i + '.txt', 'w').write(reg); print(i, 'NON installato', durata, flush=True); continue
    cmd(f'linux sh -c "osu-avvia osu-windows \'{dove}\' &"', 3)
    vivo = aspetta(150) < 0
    foto(i); n = diversi('_vuoto', i); pr = ','.join(sorted(set(nuovi().values())))[:80]
    reg = cmd('linux tail -c 700 /tmp/registro-windows.txt', 4); open(D + i + '.txt', 'w').write(reg)
    chiudi()
    open(D + 'esiti.tsv', 'a').write(f"{i}\tsi\t{durata}\t{'vivo' if vivo else 'uscito'}\t{n}\t{pr}\n")
    print(i, 'installato', durata, 'vivo' if vivo else 'uscito', n, pr, flush=True)
