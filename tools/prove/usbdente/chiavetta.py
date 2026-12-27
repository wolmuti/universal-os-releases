#!/usr/bin/env python3
"""Una radio Bluetooth USB finta per QEMU (usbredir), con dietro btvirt.

    chiavetta.py <socket>
    qemu ... -device qemu-xhci -chardev socket,id=b,path=<socket> -device usb-redir,chardev=b"""
import os, socket, struct, sys, threading, time
from radio import CONF, Radio

HELLO, CONNECT, IFACES, EPS, SETCONF, GETCONF, CONFST, SETALT, GETALT, ALTST = 0, 1, 4, 5, 6, 7, 8, 9, 10, 11
INTGO, INTSTOP, INTST, CANCEL, CTRL, BULK, INTP = 15, 16, 17, 21, 100, 101, 103

V = os.environ.get('V')


class Porta:
    def __init__(self, c):
        self.c, self.wide, self.att, self.int, self.lock = c, False, [], False, threading.RLock()
        self.r = Radio(self.dai)

    def tx(self, t, id, d):
        if V and t >= CTRL: print('%.3f >' % time.time(), t, d.hex()[:80], flush=True)
        with self.lock:
            self.c.sendall(struct.pack('<2IQ' if self.wide else '<3I', t, len(d), id) + d)

    def rx(self, n):
        b = b''
        while len(b) < n:
            k = self.c.recv(n - len(b))
            if not k: raise EOFError
            b += k
        return b

    def dai(self):
        with self.lock:
            while self.int and (k := self.r.prendi(0x81, 16)) is not None:
                self.tx(INTP, 0, struct.pack('<2BH', 0x81, 0, len(k)) + k)
                if len(k) == 16 and not self.r.resto81:  # pacchetto vuoto: l'evento finisce qui
                    self.tx(INTP, 0, struct.pack('<2BH', 0x81, 0, 0))
            while self.att and (k := self.r.prendi(0x82, self.att[0][1])) is not None:
                id, _ = self.att.pop(0)
                self.tx(BULK, id, struct.pack('<2BHIH', 0x82, 0, len(k), 0, 0) + k)

    def run(self):
        self.tx(HELLO, 0, b'radio finta'.ljust(64, b'\0') + struct.pack('<I', 1 << 1 | 1 << 4 | 1 << 5 | 1 << 6))
        while True:
            t, n, id = struct.unpack('<2IQ', self.rx(16)) if self.wide else struct.unpack('<3I', self.rx(12))
            d = self.rx(n)
            if V and t != BULK or t == BULK and V and not d[0] & 0x80: print('%.3f <' % time.time(), t, d.hex()[:80], flush=True)
            if t == HELLO:
                self.wide = True
                ty, iv, it, mx = [255] * 32, [0] * 32, [0] * 32, [0] * 32
                ty[0] = ty[16] = 0; mx[0] = mx[16] = 64
                ty[2], mx[2] = 2, 64; ty[17], iv[17], mx[17] = 3, 1, 16; ty[18], mx[18] = 2, 64
                self.tx(IFACES, 0, struct.pack('<I', 1) + bytes(32) + bytes([0xE0] * 32) + bytes([1] * 32) + bytes([1] * 32))
                self.tx(EPS, 0, bytes(ty) + bytes(iv) + bytes(it) + struct.pack('<32H', *mx))
                self.tx(CONNECT, 0, struct.pack('<4B3H', 1, 0xE0, 1, 1, 0x1209, 0x0003, 0x100))
            elif t == SETCONF: self.tx(CONFST, id, bytes((0, d[0])))
            elif t == GETCONF: self.tx(CONFST, id, b'\0\1')
            elif t == SETALT: self.tx(ALTST, id, bytes((0, d[0], d[1])))
            elif t == GETALT: self.tx(ALTST, id, bytes((0, d[0], 0)))
            elif t == INTGO: self.int = True; self.tx(INTST, id, b'\0\x81'); self.dai()
            elif t == INTSTOP: self.int = False; self.tx(INTST, id, b'\0\x81')
            elif t == CTRL:
                ep, req, ty, _, val, idx, k = struct.unpack('<4B3H', d[:10])
                r, st = self.r.controllo(ty, req, val, idx, k, d[10:])
                self.tx(CTRL, id, struct.pack('<4B3H', ep, req, ty, st, val, idx, len(r) if ty & 0x80 else k) + r)
            elif t == CANCEL:
                with self.lock: self.att = [a for a in self.att if a[0] != id]
                self.tx(BULK, id, struct.pack('<2BHIH', 0x82, 1, 0, 0, 0))
            elif t == BULK:
                ep, _, lo, _, hi = struct.unpack('<2BHIH', d[:10])
                if ep & 0x80:
                    with self.lock: self.att.append((id, lo | hi << 16))
                    self.dai()
                else:
                    self.r.blocco(d[10:])
                    self.tx(BULK, id, struct.pack('<2BHIH', ep, 0, lo, 0, hi))


if os.path.exists(sys.argv[1]):
    os.remove(sys.argv[1])
s = socket.socket(socket.AF_UNIX); s.bind(sys.argv[1]); s.listen(1)
while True:
    c, _ = s.accept()
    p = Porta(c)
    try:
        p.run()
    except (EOFError, ConnectionError):
        print('QEMU chiuso', flush=True)
    p.r.chiudi()
