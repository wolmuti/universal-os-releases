#!/usr/bin/env python3
"""Riapre un'immagine delle applicazioni fatta da mkapp.py: utile per cambiare pochi file e rifarla.

Uso: spacchetta.py <immagine> <cartella nuova>
"""
import ctypes, ctypes.util, os, struct, sys

img, out = sys.argv[1:3]
lz4 = ctypes.CDLL(ctypes.util.find_library("lz4") or "liblz4.so.1")
zstd = ctypes.CDLL(ctypes.util.find_library("zstd") or "libzstd.so.1")
zstd.ZSTD_decompress.restype = ctypes.c_size_t
zstd.ZSTD_decompress.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
CHUNK = 512 * 1024
f = open(img, "rb")
h = f.read(4096)
assert h[:8] == b"OSUAPP01", "non e' un'immagine delle applicazioni"
ioff, ilen, iraw, coff, nchunks, nfiles, size = struct.unpack_from("<QIIQIIQ", h, 8)
f.seek(ioff)
idx = ctypes.create_string_buffer(iraw)
assert lz4.LZ4_decompress_safe(f.read(ilen), idx, ilen, iraw) == iraw
idx = idx.raw
f.seek(coff)
chunks = struct.unpack(f"<{nchunks}Q", f.read(8 * nchunks))

def unfilter(b):
    """Il contrario di tools/filtro.c."""
    i, n = 0, len(b)
    while i + 5 <= n:
        e8, e9 = b.find(b"\xe8", i), b.find(b"\xe9", i)
        i = min(x for x in (e8, e9, n) if x >= 0)
        if i + 5 > n:
            break
        if b[i + 4] in (0, 0xFF):
            v = (int.from_bytes(b[i + 1:i + 5], "little") - i) << 7 & 0xFFFFFFFF
            v = (v - (1 << 32) if v >> 31 else v) >> 7
            b[i + 1:i + 5] = (v & 0xFFFFFFFF).to_bytes(4, "little")
        i += 5
    return b

def block(c, want):
    f.seek(c >> 20 & 0x3FFFFFFFFFF)
    d = f.read(c & 0xFFFFF)
    if c >> 62 == 2:
        return d
    b = ctypes.create_string_buffer(want)
    n = zstd.ZSTD_decompress(b, want, d, len(d))
    assert n == want
    return unfilter(bytearray(b.raw)) if c >> 62 == 1 else b.raw

def walk(p, path):
    while True:
        t = idx[p]
        if t == 0:
            return p + 1
        t, mode, uid, gid, mt, size, first, nl = struct.unpack_from("<BHHHIQIB", idx, p)
        p += struct.calcsize("<BHHHIQIB")
        q = os.path.join(path, idx[p:p + nl].decode()) if nl else path
        p += nl
        if t == 3:
            os.symlink(idx[p:p + size].decode(), q)
            p += size
        elif t == 2:
            with open(q, "wb") as g:
                for k in range((size + CHUNK - 1) // CHUNK):
                    g.write(block(chunks[first + k], min(CHUNK, size - k * CHUNK)))
        else:
            os.makedirs(q, exist_ok=True)
            p = walk(p, q)
        os.lchown(q, uid, gid)
        if t != 3:
            os.chmod(q, mode)
            os.utime(q, (mt, mt))
        if not nl:
            return p

walk(0, out)
print(f"{nfiles} file in {out}")
