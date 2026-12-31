"""Una radio Bluetooth USB finta: dietro c'e' un controller di btvirt (emulatore di BlueZ).

`Radio(manda)`: `controllo`, `blocco` (dati dal computer), e le code `eventi` e `dati` che il computer legge."""
import socket, struct, threading

CONF = bytes((9, 2, 9 + 9 + 21, 0, 1, 1, 0, 0xE0, 50, 9, 4, 0, 0, 3, 0xE0, 1, 1, 0,
              7, 5, 0x81, 3, 16, 0, 1, 7, 5, 2, 2, 64, 0, 0, 7, 5, 0x82, 2, 64, 0, 0))
DEV = struct.pack('<2BH4B3H4B', 18, 1, 0x200, 0xE0, 1, 1, 64, 0x1209, 0x0003, 0x100, 1, 2, 0, 1)
NOMI = ['', 'Prova', 'Radio Bluetooth Prova']


class Radio:
    def __init__(self, avviso, posto='/tmp/bt-server-bredrle'):
        self.eventi, self.dati, self.avviso = b'', b'', avviso
        self.lock = threading.Lock()
        self.s = socket.socket(socket.AF_UNIX); self.s.connect(posto)
        self.fuori = b''
        threading.Thread(target=self.leggi, daemon=True).start()

    def chiudi(self):
        self.s.close()

    def leggi(self):
        b = b''
        while True:
            try:
                k = self.s.recv(4096)
            except OSError:
                return
            if not k:
                return
            b += k
            while True:
                if b[:1] == b'\4' and len(b) >= 3 and len(b) >= 3 + b[2]:
                    n = 3 + b[2]
                    with self.lock: self.eventi += b[1:n]
                elif b[:1] == b'\2' and len(b) >= 5 and len(b) >= 5 + struct.unpack('<H', b[3:5])[0]:
                    n = 5 + struct.unpack('<H', b[3:5])[0]
                    with self.lock: self.dati += b[1:n]
                else:
                    break
                b = b[n:]
                self.avviso()

    def controllo(self, ty, req, val, idx, n, d):
        """(dati, esito)"""
        if ty == 0x80 and req == 6:
            k, i = val >> 8, val & 255
            r = DEV if k == 1 else CONF if k == 2 else b'\x04\x03\x09\x04' if (k, i) == (3, 0) else (lambda s: bytes((len(s) + 2, 3)) + s)(NOMI[i].encode('utf-16-le')) if k == 3 and i < 3 else None
            return (b'', 4) if r is None else (r[:n], 0)
        if ty == 0x20 and req == 0:
            self.s.sendall(b'\1' + d)
        return b'', 0

    def blocco(self, d):
        """Pezzi di pacchetti ACL: si mandano interi."""
        self.fuori += d
        while len(self.fuori) >= 4:
            n = 4 + struct.unpack('<H', self.fuori[2:4])[0]
            if len(self.fuori) < n:
                break
            self.s.sendall(b'\2' + self.fuori[:n]); self.fuori = self.fuori[n:]

    def prendi(self, ep, n):
        """Al massimo n byte da un canale in arrivo, fino alla fine di un pacchetto; None: niente."""
        with self.lock:
            q = self.eventi if ep == 0x81 else self.dati
            if not q:
                return None
            resto = getattr(self, 'resto%x' % ep, 0) or (2 + q[1] if ep == 0x81 else 4 + struct.unpack('<H', q[2:4])[0])
            k = q[:min(n, resto)]
            setattr(self, 'resto%x' % ep, resto - len(k))
            if ep == 0x81: self.eventi = q[len(k):]
            else: self.dati = q[len(k):]
            return k
