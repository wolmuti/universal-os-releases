#!/usr/bin/env python3
"""Crea l'immagine delle applicazioni (compressa zstd a blocchi da 512 KiB).

Uso: mkapp.py <cartella radice> <versione> <uscita>
Il formato e' descritto in kernel/src/image.rs.
"""
import ctypes, ctypes.util, hashlib, os, stat, struct, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

root, version, out = sys.argv[1:4]
CHUNK = 512 * 1024
lz4 = ctypes.CDLL(ctypes.util.find_library("lz4") or "liblz4.so.1")
zstd = ctypes.CDLL(ctypes.util.find_library("zstd") or "libzstd.so.1")
zstd.ZSTD_compress.restype = zstd.ZSTD_compressBound.restype = ctypes.c_size_t
zstd.ZSTD_compress.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int]
zstd.ZSTD_compressBound.argtypes = [ctypes.c_size_t]
LEVEL = int(os.environ.get("LIVELLO", "19"))   # 3 per le prove, 19 per la ISO

with tempfile.TemporaryDirectory() as d:
    subprocess.run(["cc", "-O2", "-shared", "-fPIC", "-o", d + "/f.so", os.path.join(os.path.dirname(os.path.abspath(__file__)), "filtro.c")], check=True)
    filtro = ctypes.CDLL(d + "/f.so").filtro
filtro.argtypes = [ctypes.c_char_p, ctypes.c_long]

def pack(raw):
    cap = zstd.ZSTD_compressBound(len(raw))
    dst = ctypes.create_string_buffer(cap)
    n = zstd.ZSTD_compress(dst, cap, raw, len(raw), LEVEL)
    assert n <= cap
    return dst.raw[:n]

def pack_lz4(raw):
    """L'indice resta in LZ4: anche i sistemi fino alla 0.7 riconoscono cosi' la raccolta."""
    cap = lz4.LZ4_compressBound(len(raw))
    dst = ctypes.create_string_buffer(cap)
    n = lz4.LZ4_compress_HC(raw, dst, len(raw), cap, 10)
    assert n > 0
    return dst.raw[:n]

SKIP = {"proc", "sys", "dev", "run", "tmp"}
f = open(out, "wb")
f.write(bytes(4096))
chunks, seen, index = [], {}, bytearray()
total = nfiles = 0
pool = ThreadPoolExecutor(os.cpu_count() or 2)

STORED, FILTERED = 2, 1   # i due bit alti di ogni blocco

def put(raw):
    """Comprime un blocco; se non conviene lo salva com'e'."""
    c, how = pack(raw), 0
    if raw.count(b"\xe8") > len(raw) // 400:   # sembra codice: prova col filtro
        b = ctypes.create_string_buffer(raw, len(raw))
        filtro(b, len(raw))
        d = pack(b.raw)
        if len(d) < len(c):
            c, how = d, FILTERED
    return (raw, STORED) if len(c) >= len(raw) * 0.97 else (c, how)

def add_file(path, size):
    global total, nfiles
    nfiles += 1
    total += size
    h = hashlib.sha256()
    with open(path, "rb") as g:
        while b := g.read(1 << 20):
            h.update(b)
    key = h.digest()
    if key in seen:
        return seen[key]
    first = seen[key] = len(chunks)
    def blocks():
        with open(path, "rb") as g:
            while b := g.read(CHUNK):
                yield b
    for data, how in pool.map(put, blocks()) if size < 64 << 20 else map_big(blocks()):
        chunks.append((how << 62) | (f.tell() << 20) | len(data))
        f.write(data)
    return first

def map_big(it):
    batch = []
    for b in it:
        batch.append(b)
        if len(batch) == 256:
            yield from pool.map(put, batch)
            batch = []
    yield from pool.map(put, batch)

def walk(path, name):
    st = os.lstat(path)
    m = st.st_mode
    nb = name.encode()
    head = lambda t, size, first: struct.pack("<BHHHIQIB", t, m & 0o7777, st.st_uid & 0xFFFF, st.st_gid & 0xFFFF, int(st.st_mtime) & 0xFFFFFFFF, size, first, len(nb)) + nb
    if stat.S_ISLNK(m):
        t = os.readlink(path).encode()
        index.extend(head(3, len(t), 0) + t)
    elif stat.S_ISREG(m):
        index.extend(head(2, st.st_size, add_file(path, st.st_size) if st.st_size else 0))
    elif stat.S_ISDIR(m):
        index.extend(head(1, 0, 0))
        for c in sorted(os.listdir(path)):
            if path == root and c in SKIP:
                continue
            walk(os.path.join(path, c), c)
        index.append(0)

walk(root, "")
index.append(0)
ioff = f.tell()
ci = pack_lz4(bytes(index))
f.write(ci)
coff = f.tell()
f.write(struct.pack(f"<{len(chunks)}Q", *chunks))
size = (f.tell() + 2047) // 2048 * 2048
f.truncate(size)
f.seek(0)
f.write(b"OSUAPP01" + struct.pack("<QIIQIIQ", ioff, len(ci), len(index), coff, len(chunks), nfiles, size) + b"\x01" + bytes(15) + version.encode()[:63].ljust(64, b"\0"))
f.close()
print(f"Creata {out}: {nfiles} file, {total >> 20} MiB -> {size >> 20} MiB")
