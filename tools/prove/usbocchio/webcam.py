#!/usr/bin/env python3
"""Una webcam USB finta per QEMU, con il protocollo usbredir.

    webcam.py <socket> [tempo|blocchi] [yuy2]
    qemu ... -device qemu-xhci -chardev socket,id=c,path=<socket> -device usb-redir,chardev=c

Manda figure numerate che si muovono: MJPEG senza tabelle, come quasi tutte le webcam vere, o YUY2.
Scrive ogni secondo quante immagini ha mandato, e quando il computer la accende e la spegne."""
import io, os, re, socket, struct, sys, threading, time
from PIL import Image, ImageDraw

SOCK = sys.argv[1]
BULK, RAW = 'blocchi' in sys.argv, 'yuy2' in sys.argv
SIZES = [(640, 480), (320, 240)] if RAW else [(1280, 720), (640, 480), (1920, 1080)]
HELLO, CONNECT, IFACES, EPS, SETCONF, GETCONF, CONFST, SETALT, GETALT, ALTST, ISOGO, ISOSTOP, ISOST, CANCEL, CTRL, BULKP, ISOP = 0, 1, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 21, 100, 101, 102
CAPS = 1 << 1 | 1 << 4 | 1 << 5 | 1 << 6
NAMES = ['', 'Prova', 'Webcam Prova HD', '1']
# Canali a tempo: 1 x 1024 e 3 x 1024 byte ogni ottavo di millisecondo.
ALTS = [None] if BULK else [None, 1024, 0x1400]
GAP = 333333


def d(*b):
    return bytes((len(b) + 1,)) + bytes(b)


def u16(v): return struct.pack('<H', v)
def u32(v): return struct.pack('<I', v)


vc = d(0x24, 1, 0x10, 1, 13, 0, 0, 0, 0, 0, 1, 1)
fmt = (b'\x24\x04\x01' + bytes((len(SIZES),)) + b'YUY2\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71' + bytes((16, 1, 0, 0, 0, 0))) if RAW else b'\x24\x06\x01' + bytes((len(SIZES), 1, 1, 0, 0, 0, 0))
vs = b''
for i, (w, h) in enumerate(SIZES):
    f = b'\x24' + bytes((5 if RAW else 7, i + 1, 0)) + u16(w) + u16(h) + u32(1000000) + u32(90000000) + u32(w * h * 2) + u32(GAP) + b'\2' + u32(GAP) + u32(GAP * 2)
    vs += bytes((len(f) + 1,)) + f
fmt = bytes((len(fmt) + 1,)) + fmt
head = b'\x24\x01\x01' + u16(14 + len(fmt) + len(vs)) + bytes((0x81, 0, 2, 0, 0, 0, 1, 0))
vs = bytes((len(head) + 1,)) + head + fmt + vs
body = d(11, 0, 2, 14, 3, 0, 0) + d(4, 0, 0, 0, 14, 1, 0, 0) + vc
for a, size in enumerate(ALTS):
    ep = [(7, 5, 0x81, 2, 512, 0)] if BULK else [(7, 5, 0x81, 5, size, 1)] if size else []
    body += d(4, 1, a, len(ep), 14, 2, 0, 0) + (vs if a == 0 else b'') + b''.join(struct.pack('<4BHB', *e) for e in ep)
CONF = struct.pack('<2BH5B', 9, 2, 9 + len(body), 2, 1, 0, 0x80, 250) + body
DEV = struct.pack('<2BH4B3H4B', 18, 1, 0x200, 0xEF, 2, 1, 64, 0x1209, 0x0002, 0x100, 1, 2, 3, 1)


def bare(j):
    """Il JPEG senza le tabelle di Huffman."""
    o, at = j[:2], 2
    while j[at + 1] != 0xDA:
        n = 2 + struct.unpack('>H', j[at + 2:at + 4])[0]
        if j[at + 1] != 0xC4:
            o += j[at:at + n]
        at += n
    return o + j[at:]


def picture(w, h, n):
    im = Image.new('RGB', (w, h), (40, 90, 150)); g = ImageDraw.Draw(im)
    g.rectangle((0, 0, w // 3, h), fill=(200, 60, 50)); g.rectangle((w * 2 // 3, 0, w, h), fill=(60, 160, 80))
    x = n * w // 40 % w
    g.ellipse((x - h // 8, h // 2 - h // 8, x + h // 8, h // 2 + h // 8), fill=(250, 220, 60))
    g.text((w // 20, h // 12), f'IMMAGINE {n}', fill=(255, 255, 255), font_size=h // 8)
    if RAW:
        y = im.convert('YCbCr').tobytes()
        o = bytearray(w * h * 2)
        scale = [16 + v * 219 // 255 for v in range(256)]
        for p in range(0, w * h * 3, 6):
            q = p // 3 * 2
            o[q], o[q + 1], o[q + 2], o[q + 3] = scale[y[p]], y[p + 1], scale[y[p + 3]], y[p + 2]
        return bytes(o)
    b = io.BytesIO(); im.save(b, 'JPEG', quality=80, subsampling=1)
    return bare(b.getvalue())


FILM = {}


class Dev:
    def __init__(self, c):
        self.c, self.alt, self.wide, self.lock = c, 0, False, threading.Lock()
        self.probe, self.size, self.on, self.wait, self.out, self.n = bytearray(34), SIZES[0], False, [], b'', 0
        self.side, self.sent, self.fmt = 0, 0, None

    def tx(self, t, id, d):
        with self.lock:
            self.c.sendall(struct.pack('<2IQ' if self.wide else '<3I', t, len(d), id) + d)

    def rx(self, n):
        b = b''
        while len(b) < n:
            k = self.c.recv(n - len(b))
            if not k:
                raise EOFError
            b += k
        return b

    def film(self):
        if self.size not in FILM:
            FILM[self.size] = [picture(*self.size, i) for i in range(4 if RAW else 40)]
        return FILM[self.size]

    def stream(self):
        """Otto pacchetti per millisecondo: quando non c'e' niente da dire, solo l'intestazione."""
        size = {1024: 1024, 0x1400: 3072}[ALTS[self.alt]]
        film, q, start, sent, nextpic = self.film(), [], time.time(), 0, time.time()
        while self.on:
            due = int((time.time() - start) * 8000) + 600
            while sent < due and self.on:
                if not q and time.time() >= nextpic:
                    nextpic += GAP / 1e7
                    p = film[self.n % len(film)]; self.n += 1; self.side ^= 1
                    q = [p[i:i + size - 12] for i in range(0, len(p), size - 12)]
                    if self.n % 30 == 0:
                        print('immagini', self.n, flush=True)
                b = b''
                for _ in range(80):
                    k = q.pop(0) if q else b''
                    pay = bytes((12, 0x80 | self.side | (2 if k and not q else 0))) + b'\0' * 10 + k
                    d = struct.pack('<2BH', 0x81, 0, len(pay)) + pay
                    b += struct.pack('<2IQ', ISOP, len(d), sent) + d; sent += 1
                try:
                    with self.lock:
                        self.c.sendall(b)
                except OSError:
                    return
            time.sleep(0.004)

    def run(self):
        self.tx(HELLO, 0, b'webcam finta'.ljust(64, b'\0') + struct.pack('<I', CAPS))
        while True:
            t, n, id = struct.unpack('<2IQ', self.rx(16)) if self.wide else struct.unpack('<3I', self.rx(12))
            d = self.rx(n)
            if t == HELLO:
                self.wide = True
                self.describe()
                self.tx(CONNECT, 0, struct.pack('<4B3H', 2, 0xEF, 2, 1, 0x1209, 0x0002, 0x100))
            elif t == SETCONF: self.tx(CONFST, id, bytes((0, d[0])))
            elif t == GETCONF: self.tx(CONFST, id, b'\0\1')
            elif t == SETALT:
                if d[0] == 1:
                    self.alt = d[1]
                    print('variante', d[1], flush=True)
                self.describe()
                self.tx(ALTST, id, bytes((0, d[0], d[1])))
            elif t == GETALT: self.tx(ALTST, id, bytes((0, d[0], self.alt if d[0] else 0)))
            elif t == ISOGO:
                print('ACCESA', self.size, flush=True)
                self.on = True
                self.tx(ISOST, id, bytes((0, 0x81)))
                threading.Thread(target=self.stream, daemon=True).start()
            elif t == ISOSTOP:
                print('SPENTA', flush=True)
                self.on = False
                self.tx(ISOST, id, bytes((0, 0x81)))
            elif t == CTRL: self.control(id, *struct.unpack('<4B3H', d[:10]), d[10:])
            elif t == CANCEL:
                self.wait = [w for w in self.wait if w[0] != id]
                self.tx(BULKP, id, struct.pack('<2BHIH', 0x81, 1, 0, 0, 0))
            elif t == BULKP:
                _, _, lo, _, hi = struct.unpack('<2BHIH', d[:10])
                self.wait.append((id, lo | hi << 16)); self.give()

    def give(self):
        while self.wait:
            id, n = self.wait.pop(0)
            if not self.out:
                film = self.film(); p = film[self.n % len(film)]; self.n += 1; self.side ^= 1
                if self.n % 30 == 0:
                    print('immagini', self.n, flush=True)
                time.sleep(0.03)
                g = 32768 - 12
                self.groups = [bytes((12, 0x80 | self.side | (2 if i + g >= len(p) else 0))) + b'\0' * 10 + p[i:i + g] for i in range(0, len(p), g)]
                self.out = self.groups.pop(0)
            k, self.out = self.out[:n], self.out[n:]
            if not self.out and self.groups:
                self.out = self.groups.pop(0)
            self.tx(BULKP, id, struct.pack('<2BHIH', 0x81, 0, len(k) & 0xFFFF, 0, len(k) >> 16) + k)

    def describe(self):
        ty, iv, it, mx = [255] * 32, [0] * 32, [0] * 32, [0] * 32
        ty[0] = ty[16] = 0; mx[0] = mx[16] = 64
        size = 512 if BULK else ALTS[self.alt]
        if size:
            ty[17], iv[17], it[17], mx[17] = 2 if BULK else 1, 1, 1, size
        self.tx(IFACES, 0, struct.pack('<I', 2) + bytes(range(32)) + bytes([14] * 32) + bytes([1, 2] + [0] * 30) + bytes(32))
        self.tx(EPS, 0, bytes(ty) + bytes(iv) + bytes(it) + struct.pack('<32H', *mx))

    def control(self, id, ep, req, ty, _s, val, idx, n, data):
        r, st = b'', 0
        if ty == 0x80 and req == 6:
            k, i = val >> 8, val & 255
            if k == 1: r = DEV
            elif k == 2: r = CONF
            elif k == 3 and i == 0: r = b'\x04\x03\x09\x04'
            elif k == 3 and i < 4: r = (lambda s: bytes((len(s) + 2, 3)) + s)(NAMES[i].encode('utf-16-le'))
            else: st = 4
        elif ty == 0x21 and idx == 1 and req == 1:
            self.probe[:len(data)] = data
            i = self.probe[3]
            if not 1 <= i <= len(SIZES): i = self.probe[3] = 1
            w, h = SIZES[i - 1]
            self.probe[18:26] = u32(w * h * 2) + u32(32768 if BULK else 3072 if RAW or w > 640 else 1024)
            if val >> 8 == 2:
                self.size = (w, h); print('misura', w, h, flush=True); self.film()
        elif ty == 0xA1 and idx == 1: r = bytes(self.probe)
        elif ty == 0x02 and req == 1: self.out = b''
        elif ty == 0x80 and req == 0: r = b'\0\0'
        r = r[:n]
        self.tx(CTRL, id, struct.pack('<4B3H', ep, req, ty, st, val, idx, len(r) if ty & 0x80 else n) + r)


if os.path.exists(SOCK):
    os.remove(SOCK)
s = socket.socket(socket.AF_UNIX); s.bind(SOCK); s.listen(1)
while True:
    c, _ = s.accept()
    try:
        Dev(c).run()
    except (EOFError, ConnectionError):
        print('QEMU chiuso', flush=True)
