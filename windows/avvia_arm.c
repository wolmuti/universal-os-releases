// Avvio dei programmi Windows per ARM a 64 bit: gira nel traduttore, mette in memoria osuarm.dll e le passa la pila.
//   avvia_arm programma.exe [argomenti]      (OSU_LIB: cartella della libreria, per le prove)
typedef unsigned long u64; typedef unsigned u32; typedef unsigned short u16; typedef unsigned char u8;
static long sv(u64 n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f) {
    register u64 x8 asm("x8") = n; register u64 x0 asm("x0") = a; register u64 x1 asm("x1") = b; register u64 x2 asm("x2") = c; register u64 x3 asm("x3") = d; register u64 x4 asm("x4") = e; register u64 x5 asm("x5") = f;
    asm volatile("svc #0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5) : "memory", "cc"); return (long)x0;
}
static void via(const char *s, int n) { sv(64, 2, (u64)s, n, 0, 0, 0); sv(94, 127, 0, 0, 0, 0, 0); }
void __attribute__((used, noreturn)) parti(u64 *sp) {
    static u8 h[4096]; static char p[4096]; char **e = (char **)(sp + sp[0] + 2); const char *d = "/usr/lib/osu-windows"; int k = 0;
    for (; *e; e++) { const char *a = "OSU_LIB=", *b = *e; while (*a && *a == *b) a++, b++; if (!*a) d = b; }
    while (*d && k < 4000) p[k++] = *d++; for (d = "/osuarm.dll"; *d;) p[k++] = *d++;
    long f = sv(56, (u64)-100, (u64)p, 0, 0, 0, 0); if (sp[0] < 2 || f < 0 || sv(63, f, (u64)h, 4096, 0, 0, 0) != 4096) via("osuarm.dll?\n", 12);
    u8 *n = h + *(u32 *)(h + 60), *o = n + 24; int ns = *(u16 *)(n + 6), os = *(u16 *)(n + 20); u64 base = *(u64 *)(o + 24); u32 sz = *(u32 *)(o + 56);
    if (sv(222, base, sz, 0, 0x100022, -1, 0) != (long)base) via("memoria\n", 8); // MAP_FIXED_NOREPLACE
    sv(222, base, 4096, 3, 0x12, f, 0);
    for (int i = 0; i < ns; i++) { u8 *s = o + os + i * 40; u32 vs = (*(u32 *)(s + 8) + 4095) & ~4095u, va = *(u32 *)(s + 12), rs = (*(u32 *)(s + 16) + 4095) & ~4095u, ro = *(u32 *)(s + 20), c = *(u32 *)(s + 36); int pr = 1 | (c >> 31 ? 2 : 0) | (c & 0x20000000 ? 4 : 0);
        if (rs > vs) rs = vs; if (rs) sv(222, base + va, rs, pr, 0x12, f, ro); if (vs > rs) sv(222, base + va + rs, vs - rs, pr, 0x32, -1, 0); }
    sv(57, f, 0, 0, 0, 0, 0); sp[1] = sp[0] - 1; // il primo argomento diventa il programma
    ((void (*)(u64 *))(base + *(u32 *)(o + 16)))(sp + 1); __builtin_trap();
}
asm(".globl _start\n_start:\n mov x0,sp\n mov x29,xzr\n mov x30,xzr\n bl parti\n");
