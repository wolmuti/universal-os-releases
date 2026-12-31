// Chiamate al kernel per i programmi ARM a 64 bit: i nomi interni usano i numeri di x86-64, qui si traducono in quelli di ARM.
static i64 sv(u64 n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f) {
    register u64 x8 asm("x8") = n; register u64 x0 asm("x0") = a; register u64 x1 asm("x1") = b; register u64 x2 asm("x2") = c; register u64 x3 asm("x3") = d; register u64 x4 asm("x4") = e; register u64 x5 asm("x5") = f;
    asm volatile("svc #0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5) : "memory", "cc"); return (i64)x0;
}
typedef struct { u64 dev, ino; u32 mode, nlink, uid, gid; u64 rdev, pad; i64 size; i32 blksize, pad2; i64 blocks; u64 at, atn, mt, mtn, ct, ctn; u32 r[2]; } AStat;
static i64 stat_x86(i64 r, AStat *a, KStat *k) {
    if (r < 0) return r; memset(k, 0, sizeof *k); k->dev = a->dev; k->ino = a->ino; k->nlink = a->nlink; k->mode = a->mode; k->uid = a->uid; k->gid = a->gid; k->rdev = a->rdev; k->size = a->size; k->blksize = a->blksize; k->blocks = a->blocks;
    k->at = a->at; k->atn = a->atn; k->mt = a->mt; k->mtn = a->mtn; k->ct = a->ct; k->ctn = a->ctn; return r;
}
#define QUI ((u64)-100)
i64 sc(int n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f) {
    AStat st;
    static const struct { short x, arm; } stessi[] = { { 0, 63 }, { 1, 64 }, { 3, 57 }, { 8, 62 }, { 9, 222 }, { 10, 226 }, { 11, 215 }, { 13, 134 }, { 14, 135 }, { 16, 29 }, { 17, 67 }, { 18, 68 }, { 24, 124 }, { 32, 23 }, { 35, 101 }, { 39, 172 },
        { 41, 198 }, { 42, 203 }, { 288, 242 }, { 44, 206 }, { 45, 207 }, { 48, 210 }, { 49, 200 }, { 50, 201 }, { 51, 204 }, { 52, 205 }, { 54, 208 }, { 55, 209 }, { 59, 221 }, { 60, 93 }, { 61, 260 }, { 62, 129 }, { 63, 160 }, { 72, 25 }, { 74, 82 },
        { 77, 46 }, { 79, 17 }, { 80, 49 }, { 99, 179 }, { 102, 174 }, { 137, 43 }, { 186, 178 }, { 200, 130 }, { 202, 98 }, { 204, 123 }, { 217, 61 }, { 228, 113 }, { 231, 94 }, { 280, 88 }, { 290, 19 }, { 293, 59 }, { 318, 278 }, { 319, 279 } };
    switch (n) {
    case 2: b = (b & ~0x34000ull) | (b & 0x10000 ? 0x4000 : 0) | (b & 0x20000 ? 0x8000 : 0) | (b & 0x4000 ? 0x10000 : 0); return sv(56, QUI, a, b, c, 0, 0); // directory, nofollow e direct hanno altri bit
    case 4: return stat_x86(sv(79, QUI, a, P(&st), 0, 0, 0), &st, (KStat *)b);
    case 5: return stat_x86(sv(80, a, P(&st), 0, 0, 0, 0), &st, (KStat *)b);
    case 7: { i64 ms = (int)c; KTime t = { ms / 1000, ms % 1000 * 1000000 }; return sv(73, a, b, ms < 0 ? 0 : P(&t), 0, 0, 0); }
    case 21: return sv(48, QUI, a, b, 0, 0, 0);
    case 33: return a == b ? (i64)a : sv(24, a, b, 0, 0, 0, 0);
    case 57: case 58: return sv(220, 17, 0, 0, 0, 0, 0);
    case 82: return sv(38, QUI, a, QUI, b, 0, 0);
    case 83: return sv(34, QUI, a, b, 0, 0, 0);
    case 84: return sv(35, QUI, a, 0x200, 0, 0, 0);
    case 87: return sv(35, QUI, a, 0, 0, 0, 0);
    case 88: return sv(36, a, QUI, b, 0, 0, 0);
    case 89: return sv(78, QUI, a, b, c, 0, 0);
    case 90: return sv(53, QUI, a, b, 0, 0, 0);
    }
    for (int i = 0; i < LEN(stessi); i++) if (stessi[i].x == n) return sv(stessi[i].arm, a, b, c, d, e, f);
    return -38;
}
// Il nuovo thread riparte da qui con la pila preparata: [argomento, funzione]
asm(".text\n.globl osu_clone\nosu_clone:\n mov x8,#220\n mov x3,xzr\n mov x4,xzr\n svc #0\n cbz x0,1f\n ret\n1: mov x29,xzr\n mov x30,xzr\n ldp x0,x9,[sp],#16\n blr x9\n brk #1\n");
i64 osu_clone(u64 flags, void *stack, void *ptid);
