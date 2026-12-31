#!/usr/bin/env python3
"""Il contrario di mkapp.py: apri_app.py <immagine> <cartella nuova> [radice dei percorsi da prendere...]"""
import ctypes, ctypes.util, os, struct, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
img, out, only = sys.argv[1], sys.argv[2], sys.argv[3:]
f = open(img, "rb"); fd = f.fileno(); h = f.read(200)
assert h[:8] == b"OSUAPP01"
ioff, ci, li, coff, nc, nf, size = struct.unpack_from("<QIIQIIQ", h, 8)
lz4 = ctypes.CDLL(ctypes.util.find_library("lz4") or "liblz4.so.1"); zstd = ctypes.CDLL(ctypes.util.find_library("zstd") or "libzstd.so.1")
zstd.ZSTD_decompress.restype = ctypes.c_size_t
zstd.ZSTD_decompress.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
SRC = """#include <stdint.h>
#include <string.h>
void togli(uint8_t *b, long n) { for (long i = 0; i + 5 <= n;) { if ((b[i] & 0xFE) != 0xE8) { i++; continue; } if (b[i+4] == 0 || b[i+4] == 0xFF) { int32_t v; memcpy(&v, b+i+1, 4); v = (int32_t)((uint32_t)(v - (int32_t)i) << 7) >> 7; memcpy(b+i+1, &v, 4); } i += 5; } }"""
with tempfile.TemporaryDirectory() as d:
    open(d + "/t.c", "w").write(SRC); subprocess.run(["cc", "-O2", "-shared", "-fPIC", "-o", d + "/t.so", d + "/t.c"], check=True); togli = ctypes.CDLL(d + "/t.so").togli
togli.argtypes = [ctypes.c_char_p, ctypes.c_long]
b = ctypes.create_string_buffer(li); assert lz4.LZ4_decompress_safe(os.pread(fd, ci, ioff), b, ci, li) == li; idx = b.raw
chunks = struct.unpack(f"<{nc}Q", os.pread(fd, nc * 8, coff)); CH = 512 * 1024
def file(a):
    p, size, first, m, u, g, t = a
    with open(p, "wb") as o:
        for i in range((size + CH - 1) // CH):
            c = chunks[first + i]; how = c >> 62; n = c & 0xFFFFF; r = os.pread(fd, n, c >> 20 & (1 << 42) - 1); w = min(CH, size - i * CH)
            if how != 2:
                q = ctypes.create_string_buffer(w); assert zstd.ZSTD_decompress(q, w, r, n) == w, p
                if how == 1: togli(q, w)
                r = q.raw
            o.write(r)
    os.chown(p, u, g); os.chmod(p, m); os.utime(p, (t, t))
i, todo, dirs = 0, [], []
def one(base):
    global i
    t, m, u, g, tm, size, first, nl = struct.unpack_from("<BHHHIQIB", idx, i); i += 24; n = idx[i:i + nl].decode(); i += nl; p = os.path.join(base, n) if n else base
    rel = p[len(out):].strip("/"); want = not only or any(rel.startswith(o) or o.startswith(rel) for o in only)
    if t == 3:
        l = idx[i:i + size].decode(); i += size
        if want: os.symlink(l, p); os.lchown(p, u, g)
    elif t == 2:
        if want: todo.append((p, size, first, m, u, g, tm))
    else:
        if want: os.makedirs(p); dirs.append((p, m, u, g, tm))
        while idx[i]: one(p)
        i += 1
sys.setrecursionlimit(10000); one(out)
with ThreadPoolExecutor(os.cpu_count()) as e: list(e.map(file, todo))
for p, m, u, g, t in reversed(dirs): os.chown(p, u, g); os.chmod(p, m); os.utime(p, (t, t))
print(len(todo), "file")
