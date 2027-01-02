#!/usr/bin/env python3
"""vnc.py <porta> <password> [azioni...]: cliente RFB minimo per provare il desktop remoto.
azioni: foto:file  muovi:x,y  clic:x,y  testo:abc  tasto:0xff0d  attesa:s"""
import socket, struct, sys, time
from cryptography.hazmat.primitives.ciphers import Cipher, modes
try:
    from cryptography.hazmat.decrepit.ciphers.algorithms import TripleDES
except ImportError:
    from cryptography.hazmat.primitives.ciphers.algorithms import TripleDES
def des(pw, ch):
    k = bytes(int(f'{b:08b}'[::-1], 2) for b in pw.encode().ljust(8, b'\0')[:8])
    e = Cipher(TripleDES(k * 3), modes.ECB()).encryptor(); return e.update(ch) + e.finalize()
s = socket.create_connection(('127.0.0.1', int(sys.argv[1])), timeout=20)
def rd(n):
    b = b''
    while len(b) < n:
        x = s.recv(n - len(b))
        if not x: raise SystemExit(f'chiuso dopo {len(b)} di {n} byte')
        b += x
    return b
v = rd(12); print('versione', v); s.sendall(b'RFB 003.008\n')
n = rd(1)[0]; types = rd(n); print('sicurezza', list(types)); s.sendall(b'\x02')
ch = rd(16); s.sendall(des(sys.argv[2], ch))
r = struct.unpack('>I', rd(4))[0]; print('esito', r)
if r: print(rd(struct.unpack('>I', rd(4))[0])); raise SystemExit(1)
s.sendall(b'\x01'); w, h = struct.unpack('>HH', rd(4)); pf = rd(16); name = rd(struct.unpack('>I', rd(4))[0]); print(w, h, pf.hex(), name)
s.sendall(struct.pack('>BBH2i', 2, 0, 2, 0, -223))
fb = bytearray(w * h * 4)
def update(inc):
    global w, h, fb
    s.sendall(struct.pack('>BBHHHH', 3, inc, 0, 0, w, h)); t = time.time()
    assert rd(1) == b'\0'; rd(1); n = struct.unpack('>H', rd(2))[0]; tot = 0
    for _ in range(n):
        x, y, rw, rh, enc = struct.unpack('>HHHHi', rd(12))
        if enc == -223: w, h = rw, rh; fb = bytearray(w * h * 4); continue
        d = rd(rw * rh * 4); tot += len(d)
        for r in range(rh): fb[((y + r) * w + x) * 4:((y + r) * w + x + rw) * 4] = d[r * rw * 4:(r + 1) * rw * 4]
    print(f'aggiornamento: {n} rettangoli, {tot} byte, {time.time() - t:.2f} s')
def key(sym):
    s.sendall(struct.pack('>BBHI', 4, 1, 0, sym)); s.sendall(struct.pack('>BBHI', 4, 0, 0, sym))
update(0)
for a in sys.argv[3:]:
    k, _, v = a.partition(':')
    if k == 'foto':
        update(1)
        from PIL import Image
        Image.frombuffer('RGBA', (w, h), bytes(fb), 'raw', 'BGRA', 0, 1).convert('RGB').save(v)
    elif k == 'muovi': x, y = map(int, v.split(',')); s.sendall(struct.pack('>BBHH', 5, 0, x, y))
    elif k == 'clic':
        x, y = map(int, v.split(','))
        for m in (0, 1, 0): s.sendall(struct.pack('>BBHH', 5, m, x, y)); time.sleep(0.15)
    elif k == 'testo':
        for c in v:
            if c.isupper() or c in '!"£$%&/()=?^*_:;>':  # come un cliente vero: Maiusc prima
                s.sendall(struct.pack('>BBHI', 4, 1, 0, 0xffe1)); key(ord(c)); s.sendall(struct.pack('>BBHI', 4, 0, 0, 0xffe1))
            else: key(ord(c))
            time.sleep(0.05)
    elif k == 'tasto': key(int(v, 0))
    elif k == 'attesa': time.sleep(float(v))
