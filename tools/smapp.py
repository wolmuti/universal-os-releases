#!/usr/bin/env python3
"""Riapre una raccolta fatta da mkapp.py: serve per le prove e per cambiare solo qualche file.

Uso: smapp.py <applicazioni.img> <cartella nuova>   (come amministratore, per tenere i proprietari)
"""
import ctypes, ctypes.util, os, struct, sys

src, out = sys.argv[1:3]
CHUNK = 512 * 1024
lz4 = ctypes.CDLL(ctypes.util.find_library("lz4") or "liblz4.so.1")
zstd = ctypes.CDLL(ctypes.util.find_library("zstd") or "libzstd.so.1")
zstd.ZSTD_decompress.restype = ctypes.c_size_t
zstd.ZSTD_decompress.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
f = open(src, "rb")
h = f.read(4096)
assert h[:8] == b"OSUAPP01" and h[48] == 1, "non e' una raccolta zstd"
ioff, iclen, irlen, coff, nch, _, _ = struct.unpack("<QIIQIIQ", h[8:48])
f.seek(ioff)
index = ctypes.create_string_buffer(irlen)
assert lz4.LZ4_decompress_safe(f.read(iclen), index, iclen, irlen) == irlen
index = index.raw
f.seek(coff)
chunks = struct.unpack(f"<{nch}Q", f.read(nch * 8))

def unfilter(b):
    """Come in kernel/src/image.rs: indirizzi delle chiamate di nuovo relativi."""
    b, i = bytearray(b), 0
    while i + 5 <= len(b):
        if b[i] & 0xFE != 0xE8:
            i += 1
            continue
        if b[i + 4] in (0, 0xFF):
            v = (int.from_bytes(b[i + 1:i + 5], "little") - i) & 0x1FFFFFF
            v = v - 0x2000000 if v & 0x1000000 else v
            b[i + 1:i + 5] = (v & 0xFFFFFFFF).to_bytes(4, "little")
        i += 5
    return bytes(b)

def chunk(c):
    e = chunks[c]
    n = e & 0xFFFFF
    f.seek((e & ~(3 << 62)) >> 20)
    raw = f.read(n)
    if e >> 63:
        return raw
    d = ctypes.create_string_buffer(CHUNK)
    k = zstd.ZSTD_decompress(d, CHUNK, raw, n)
    assert k <= CHUNK, "blocco rovinato"
    return unfilter(d.raw[:k]) if e >> 62 & 1 else d.raw[:k]

at = 0
HEAD = struct.Struct("<BHHHIQIB")
def walk(path):
    """Legge una voce; False alla fine di una cartella."""
    global at
    if index[at] == 0:
        at += 1
        return False
    t, mode, uid, gid, mtime, size, first, n = HEAD.unpack_from(index, at)
    at += HEAD.size
    p = os.path.join(path, index[at:at + n].decode()) if n else path
    at += n
    if t == 3:
        os.symlink(index[at:at + size].decode(), p)
        at += size
        os.lchown(p, uid, gid)
        return True
    if t == 1:
        os.makedirs(p, exist_ok=True)
        while walk(p):
            pass
    else:
        with open(p, "wb") as o:
            left, c = size, first
            while left:
                b = chunk(c)[:left]
                o.write(b)
                left, c = left - len(b), c + 1
    os.chown(p, uid, gid)
    os.chmod(p, mode)
    os.utime(p, (mtime, mtime))
    return True

assert not os.path.exists(out), "la cartella non deve esistere"
walk(out)
print(f"Aperta in {out}: {h[64:128].rstrip(bytes(1)).decode()}")
