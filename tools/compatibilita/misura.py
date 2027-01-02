#!/usr/bin/env python3
"""misura.py <macchina> <elenco.tsv> [id...]: apre i programmi dell'elenco uno per uno dentro Wolmuti OS.
Riga dell'elenco: id <TAB> secondi di attesa <TAB> comando del Terminale. Per ognuno: schermata in /root/p/mis/<id>.png,
uscita della seriale in <id>.txt e una riga in esiti.tsv: id, vivo/uscito, codice, quanti punti dello schermo sono cambiati."""
import socket, sys, time, subprocess, re, os, json
vm, elenco, solo = sys.argv[1], sys.argv[2], sys.argv[3:]
D = '/root/p/mis/'
s = socket.socket(socket.AF_UNIX); s.connect('/tmp/s-' + vm); s.settimeout(0.2)
def leggi(sec, fino=None):
    t = time.time(); o = b''
    while time.time() - t < sec:
        try: o += s.recv(65536)
        except socket.timeout: pass
        if fino and fino.encode() in o: break
    return o.decode(errors='replace')
def manda(c): 
    for ch in c:   # se la macchina e' occupata la seriale si riempie: si riprova per un minuto
        for _ in range(300):
            try: s.send(ch.encode()); break
            except socket.timeout: pass
        time.sleep(0.02)
def cmd(c, sec=4, fino='wolmuti '): leggi(0.3); manda(c + '\r'); return leggi(sec, None)
def foto(n): subprocess.run(['python3', '/root/lab/q.py', vm, 'foto:' + n], check=False); os.replace(f'/root/p/{vm}-{n}.png', D + n + '.png')
def diversi(a, b):
    r = subprocess.run(['compare', '-metric', 'AE', '-fuzz', '4%', D + a + '.png', D + b + '.png', 'null:'], capture_output=True, text=True)
    m = re.match(r'[\d.e+]+', r.stderr.strip()); return int(float(m[0])) if m else -1
def pids(): return {int(m[1]): m[2] for m in re.finditer(r'^\s+(\d+)\s+(\S+)\s+\w+', cmd('ps', 4), re.M)}
cmd('linux sh -c "osu-avvia true &"', 30)   # la sessione parte col primo programma: non va contata
prima = pids(); foto('_vuoto')
for riga in open(elenco):
    if not riga.strip() or riga.startswith('#'): continue
    i, w, c = riga.rstrip('\n').split('\t')
    if solo and i not in solo: continue
    prog = c.split()[0]; n0 = os.path.basename(prog)
    leggi(0.5); out = cmd(f'linux sh -c "osu-avvia {c} &"', 3); t0 = time.time(); vivo = True; ora = {}
    while time.time() - t0 < int(w):
        time.sleep(15); ora = pids(); extra = {p: nome for p, nome in ora.items() if p not in prima}
        if not extra: vivo = False; break
    foto(i); n = diversi('_vuoto', i)
    reg = cmd(f'linux tail -c 700 /tmp/registro-{n0}.txt', 5)
    open(D + i + '.txt', 'w').write(reg)
    extra = {p: nome for p, nome in pids().items() if p not in prima}
    for p in sorted(extra, reverse=True): cmd(f'kill {p}', 1.2)
    time.sleep(3); resto = [n2 for p, n2 in pids().items() if p not in prima]
    for p in [p for p in pids() if p not in prima]: cmd(f'kill {p}', 1.2)
    open(D + 'esiti.tsv', 'a').write(f"{i}\t{'vivo' if vivo else 'uscito'}\t{n}\t{round(time.time()-t0)}\t{','.join(sorted(set(extra.values())))[:120]}\t{','.join(resto)[:60]}\n")
    print(i, 'vivo' if vivo else 'uscito', n, ','.join(sorted(set(extra.values())))[:80], flush=True)
    foto('_dopo'); 
    if diversi('_vuoto', '_dopo') > 20000: print('  attenzione: lo schermo non e tornato vuoto', flush=True)
