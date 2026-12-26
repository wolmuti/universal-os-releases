#!/usr/bin/env python3
"""Una stampante-scanner USB finta per QEMU, con il protocollo usbredir.

    multifunzione.py <socket> <cartella delle uscite> [ipp|pcl]
    qemu ... -device qemu-xhci -chardev socket,id=c,path=<socket> -device usb-redir,chardev=c

Con "ipp" parla HTTP sul cavo (IPP over USB per stampare, eSCL per scansionare); con "pcl" e' una laser
all'antica che riceve PCL e basta. Quello che riceve finisce nella cartella delle uscite."""
import os, re, socket, struct, sys, threading

SOCK, OUT = sys.argv[1:3]
MODE = sys.argv[3] if len(sys.argv) > 3 else 'ipp'
os.makedirs(OUT, exist_ok=True)
HELLO, CONNECT, RESET, IFACES, EPS, SETCONF, GETCONF, CONFST, SETALT, GETALT, ALTST, CANCEL, CTRL, BULK = 0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 21, 100, 101
CAPS = 1 << 1 | 1 << 4 | 1 << 5 | 1 << 6
NAMES = ['', 'Prova', 'Multifunzione Prova 100' if MODE == 'ipp' else 'Laser Prova PCL', 'S123']
ID = b'MFG:Prova;MDL:Laser;CMD:PJL,PCL5e,PCLXL;CLS:PRINTER;'


def face(n, alt, proto, i, o):
    return struct.pack('<9B', 9, 4, n, alt, 2, 7, 1, proto, 0) + b''.join(struct.pack('<4BHB', 7, 5, e, 2, 512, 0) for e in (o, 0x80 | i))


F = [face(0, 0, 2, 1, 1), face(0, 1, 4, 1, 1), face(1, 0, 4, 2, 2)] if MODE == 'ipp' else [face(0, 0, 2, 1, 1)]
CONF = b''.join(F)
CONF = struct.pack('<2BH5B', 9, 2, 9 + len(CONF), 2 if MODE == 'ipp' else 1, 1, 0, 0xC0, 0) + CONF
DEV = struct.pack('<2BH4B3H4B', 18, 1, 0x200, 0, 0, 0, 64, 0x1209, 0x0001, 0x100, 1, 2, 3, 1)


def attr(tag, name, *v):
    o = b''
    for i, x in enumerate(v):
        n = name.encode() if i == 0 else b''
        x = x if isinstance(x, bytes) else x.encode()
        o += struct.pack('>BH', tag, len(n)) + n + struct.pack('>H', len(x)) + x
    return o


class Http:
    """Un canale: richieste in arrivo a pezzi, risposte lette dal computer un pacchetto alla volta."""
    jobs = 0
    scans = {}

    def __init__(self):
        self.inp, self.out = b'', b''

    def feed(self, d):
        self.inp += d
        while b'\r\n\r\n' in self.inp:
            head, rest = self.inp.split(b'\r\n\r\n', 1)
            n = re.search(rb'content-length: *(\d+)', head, re.I)
            n = int(n[1]) if n else 0
            if len(rest) < n:
                return
            self.inp = rest[n:]
            method, path = head.split(b' ')[:2]
            print('HTTP', method.decode(), path.decode(), n, flush=True)
            self.answer(method.decode(), path.decode(), rest[:n])

    def reply(self, status, kind, body, extra=''):
        self.out += f'HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {len(body)}\r\n{extra}\r\n'.encode() + body

    def answer(self, method, path, body):
        if method == 'POST' and path == '/ipp/print':
            op, = struct.unpack('>H', body[2:4])
            r = b'\x01\x01\0\0' + body[4:8] + b'\x01' + attr(0x47, 'attributes-charset', 'utf-8') + attr(0x48, 'attributes-natural-language', 'it')
            if op == 0x0B:
                r += b'\x04' + attr(0x41, 'printer-make-and-model', NAMES[2]) + attr(0x41, 'printer-info', NAMES[2]) + attr(0x49, 'document-format-supported', *os.environ.get('FORMATI', 'image/urf application/pdf image/jpeg').split())
                r += attr(0x44, 'urf-supported', 'V1.4', 'RS300', 'SRGB24', 'W8') + attr(0x44, 'printer-state-reasons', 'none')
            elif op == 2:
                at, tag = 8, 0
                while body[at] != 3:  # salta gli attributi
                    if body[at] < 0x10:
                        at += 1
                        continue
                    n, = struct.unpack('>H', body[at + 1:at + 3]); at += 3 + n
                    n, = struct.unpack('>H', body[at:at + 2]); at += 2 + n
                Http.jobs += 1
                open(f'{OUT}/lavoro{Http.jobs}', 'wb').write(body[at + 1:])
                r += b'\x02' + attr(0x21, 'job-id', struct.pack('>I', Http.jobs))
            return self.reply('200 OK', 'application/ipp', r + b'\x03')
        if path == '/eSCL/ScannerCapabilities':
            src = lambda n: f'<scan:{n}><scan:MinWidth>16</scan:MinWidth><scan:MaxWidth>2550</scan:MaxWidth><scan:MinHeight>16</scan:MinHeight><scan:MaxHeight>3508</scan:MaxHeight><scan:SettingProfiles><scan:SettingProfile><scan:ColorModes><scan:ColorMode>Grayscale8</scan:ColorMode><scan:ColorMode>RGB24</scan:ColorMode></scan:ColorModes><scan:DocumentFormats><pwg:DocumentFormat>image/jpeg</pwg:DocumentFormat><pwg:DocumentFormat>application/pdf</pwg:DocumentFormat></scan:DocumentFormats><scan:SupportedResolutions><scan:DiscreteResolutions>' + ''.join(f'<scan:DiscreteResolution><scan:XResolution>{r}</scan:XResolution><scan:YResolution>{r}</scan:YResolution></scan:DiscreteResolution>' for r in (100, 200, 300, 600)) + f'</scan:DiscreteResolutions></scan:SupportedResolutions></scan:SettingProfile></scan:SettingProfiles></scan:{n}>'
            x = f'<?xml version="1.0"?><scan:ScannerCapabilities xmlns:scan="http://schemas.hp.com/imaging/escl/2011/05/03" xmlns:pwg="http://www.pwg.org/schemas/2010/12/sm"><pwg:Version>2.62</pwg:Version><pwg:MakeAndModel>{NAMES[2]}</pwg:MakeAndModel><scan:Platen>{src("PlatenInputCaps")}</scan:Platen><scan:Adf>{src("AdfSimplexInputCaps")}</scan:Adf></scan:ScannerCapabilities>'
            return self.reply('200 OK', 'text/xml', x.encode())
        if path == '/eSCL/ScannerStatus':
            return self.reply('200 OK', 'text/xml', b'<scan:ScannerStatus><pwg:State>Idle</pwg:State></scan:ScannerStatus>')
        if method == 'POST' and path == '/eSCL/ScanJobs':
            n = str(len(Http.scans) + 1)
            x = body.decode()
            open(f'{OUT}/scansione{n}.xml', 'w').write(x)
            Http.scans[n] = [x, 2 if 'Feeder' in x else 1]
            return self.reply('201 Created', 'text/plain', b'', f'Location: http://localhost/eSCL/ScanJobs/{n}\r\n')
        m = re.match(r'/eSCL/ScanJobs/(\d+)(/NextDocument)?$', path)
        if m and m[2] and Http.scans[m[1]][1] > 0:
            x, left = Http.scans[m[1]]
            Http.scans[m[1]][1] -= 1
            get = lambda t: re.search(rf'<\w+:{t}>([^<]+)<', x)[1]
            res = int(get('XResolution'))
            w, h = int(get('Width')) * res // 300, int(get('Height')) * res // 300
            return self.reply('200 OK', 'image/jpeg', foglio(w, h, left, 'RGB24' in x))
        self.reply('200 OK' if method == 'DELETE' else '404 Not Found', 'text/plain', b'')


def foglio(w, h, n, color):
    from PIL import Image, ImageDraw
    import io
    im = Image.new('RGB', (w, h), (250, 248, 240)); d = ImageDraw.Draw(im)
    d.rectangle((w // 10, h // 10, w * 9 // 10, h * 9 // 10), outline=(30, 60, 160), width=max(2, w // 200))
    d.ellipse((w // 4, h // 3, w * 3 // 4, h // 3 + w // 2), fill=(220, 90, 40))
    d.text((w // 8, h // 7), f'Foglio di prova {n}', fill=(0, 0, 0), font_size=max(12, w // 18))
    b = io.BytesIO(); (im if color else im.convert('L')).save(b, 'JPEG', quality=85, dpi=(300, 300))
    return b.getvalue()


class Dev:
    def __init__(self, c):
        self.c, self.lines, self.alt, self.wait = c, {1: Http(), 2: Http()}, {0: 0, 1: 0}, []
        self.wide = False  # numeri a 64 bit dopo i saluti

    def tx(self, t, id, d):
        self.c.sendall(struct.pack('<2IQ' if self.wide else '<3I', t, len(d), id) + d)

    def rx(self, n):
        b = b''
        while len(b) < n:
            k = self.c.recv(n - len(b))
            if not k:
                raise EOFError
            b += k
        return b

    def run(self):
        self.tx(HELLO, 0, b'multifunzione finta'.ljust(64, b'\0') + struct.pack('<I', CAPS))
        while True:
            t, n, id = struct.unpack('<2IQ', self.rx(16)) if self.wide else struct.unpack('<3I', self.rx(12))
            d = self.rx(n)
            if t == HELLO:
                self.wide = True
                self.describe()
                self.tx(CONNECT, 0, struct.pack('<4B3H', 2, 0, 0, 0, 0x1209, 0x0001, 0x100))
            elif t == SETCONF:
                self.tx(CONFST, id, bytes((0, d[0])))
            elif t == GETCONF:
                self.tx(CONFST, id, b'\0\1')
            elif t == SETALT:
                self.alt[d[0]] = d[1]
                self.describe()
                self.tx(ALTST, id, bytes((0, d[0], d[1])))
            elif t == GETALT:
                self.tx(ALTST, id, bytes((0, d[0], self.alt[d[0]])))
            elif t == CTRL:
                self.control(id, *struct.unpack('<4B3H', d[:10]), d[10:])
            elif t == CANCEL:
                self.wait = [w for w in self.wait if w[0] != id]
                self.tx(BULK, id, struct.pack('<2BHIH', 0x81, 1, 0, 0, 0))
            elif t == BULK:
                ep, _, lo, stream, hi = struct.unpack('<2BHIH', d[:10])
                if ep & 0x80:
                    self.wait.append((id, ep, lo | hi << 16))
                else:
                    if MODE == 'pcl':
                        open(f'{OUT}/lavoro.pcl', 'ab').write(d[10:])
                    else:
                        self.lines[ep].feed(d[10:])
                    self.tx(BULK, id, struct.pack('<2BHIH', ep, 0, lo, stream, hi))
            self.give()

    def describe(self):
        ep = {(0, 0): 1, (0, 1): 1, (1, 0): 2}
        n = 2 if MODE == 'ipp' else 1
        ty, iv, it, mx = [255] * 32, [0] * 32, [0] * 32, [0] * 32
        ty[0] = ty[16] = 0
        mx[0] = mx[16] = 64
        for f in range(n):
            for k in (ep[f, 0], 16 + ep[f, 0]):
                ty[k], it[k], mx[k] = 2, f, 512
        self.tx(IFACES, 0, struct.pack('<I', n) + bytes(range(32)) + bytes([7] * 32) + bytes([1] * 32) + bytes([4 if MODE == 'ipp' else 2] * 32))
        self.tx(EPS, 0, bytes(ty) + bytes(iv) + bytes(it) + struct.pack('<32H', *mx))

    def give(self):
        for w in list(self.wait):
            id, ep, n = w
            h = self.lines[ep & 15]
            if not h.out:
                continue
            d, h.out = h.out[:n], h.out[n:]
            self.wait.remove(w)
            self.tx(BULK, id, struct.pack('<2BHIH', ep, 0, len(d) & 0xFFFF, 0, len(d) >> 16) + d)

    def control(self, id, ep, req, ty, _s, val, idx, n, data):
        r, st = b'', 0
        if ty == 0x80 and req == 6:
            k, i = val >> 8, val & 255
            if k == 1: r = DEV
            elif k == 2: r = CONF
            elif k == 3 and i == 0: r = b'\x04\x03\x09\x04'
            elif k == 3 and i < 4: r = (lambda s: bytes((len(s) + 2, 3)) + s)(NAMES[i].encode('utf-16-le'))
            else: st = 4
        elif ty == 0xA1 and req == 0: r = struct.pack('>H', len(ID) + 2) + ID
        elif ty == 0xA1 and req == 1: r = bytes((int(os.environ.get('STATO', '24')),))
        elif ty == 0x80 and req == 0: r = b'\1\0'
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
