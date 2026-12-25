#!/usr/bin/env python3
"""Il contrario di mkapp.py: apre applicazioni.img in una cartella, da cui rifare una raccolta cambiata.

Uso (come root, per conservare i proprietari): apriapp.py <applicazioni.img> <cartella da creare>
"""
import ctypes, ctypes.util, os, struct, subprocess, sys, tempfile

src, out = sys.argv[1:3]
CHUNK = 512 * 1024
d = open(src, "rb").read()
assert d[:8] == b"OSUAPP01", "non e' una raccolta di Universal OS"
ioff, clen, ilen, coff, nchunks, _, _ = struct.unpack_from("<QIIQIIQ", d, 8)
lz4 = ctypes.CDLL(ctypes.util.find_library("lz4") or "liblz4.so.1")
zstd = ctypes.CDLL(ctypes.util.find_library("zstd") or "libzstd.so.1")
zstd.ZSTD_decompress.restype = ctypes.c_size_t
zstd.ZSTD_decompress.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
C = r"""
#include <stdint.h>
#include <string.h>
void contrario(uint8_t *b, long n) {
    for (long i = 0; i + 5 <= n;) {
        if ((b[i] & 0xFE) != 0xE8) { i++; continue; }
        if (b[i + 4] == 0 || b[i + 4] == 0xFF) {
            int32_t v; memcpy(&v, b + i + 1, 4);
            v = (int32_t)((uint32_t)(v - (int32_t)i) << 7) >> 7;
            memcpy(b + i + 1, &v, 4);
        }
        i += 5;
    }
}"""
with tempfile.TemporaryDirectory() as t:
    open(t + "/c.c", "w").write(C)
    subprocess.run(["cc", "-O2", "-shared", "-fPIC", "-o", t + "/c.so", t + "/c.c"], check=True)
    contrario = ctypes.CDLL(t + "/c.so").contrario
contrario.argtypes = [ctypes.c_void_p, ctypes.c_long]

ib = ctypes.create_string_buffer(ilen)
assert lz4.LZ4_decompress_safe(d[ioff:ioff + clen], ib, clen, ilen) == ilen
ix = ib.raw
chunks = struct.unpack_from(f"<{nchunks}Q", d, coff)

def block(e, want):
    off, n = (e & ~(3 << 62)) >> 20, e & 0xFFFFF
    if e >> 63:
        return d[off:off + n]
    b = ctypes.create_string_buffer(want)
    assert zstd.ZSTD_decompress(b, want, d[off:off + n], n) == want
    if e >> 62 & 1:
        contrario(b, want)
    return b.raw

pos = 0
def entry(parent):
    """Legge una voce; False alla fine della cartella."""
    global pos
    if ix[pos] == 0:
        pos += 1
        return False
    kind, mode, uid, gid, mtime, size, first, nl = struct.unpack_from("<BHHHIQIB", ix, pos)
    pos += struct.calcsize("<BHHHIQIB")
    name = ix[pos:pos + nl].decode()
    pos += nl
    assert "/" not in name and name not in (".", "..")
    p = os.path.join(parent, name) if name else parent
    if kind == 3:
        os.symlink(ix[pos:pos + size].decode(), p)
        pos += size
    elif kind == 2:
        with open(p, "xb") as f:
            for i in range((size + CHUNK - 1) // CHUNK):
                f.write(block(chunks[first + i], min(CHUNK, size - i * CHUNK)))
    else:
        os.makedirs(p)
        while entry(p):
            pass
    os.chown(p, uid, gid, follow_symlinks=False)
    if kind != 3:
        os.chmod(p, mode)
    os.utime(p, (mtime, mtime), follow_symlinks=False)
    return True

entry(out)
print(f"Aperta {src} in {out}")
