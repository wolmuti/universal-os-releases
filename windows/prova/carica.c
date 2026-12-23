// Prova del livello Windows su un Linux di sviluppo: fa quello che nel sistema fa il kernel
// (mappa la nostra libreria e parte dal suo punto d'ingresso).  carica programma.exe [argomenti]
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/personality.h>
extern char **environ;
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    unsigned char h[1024] = { 0 }; int f = open(argv[1], O_RDONLY); if (f < 0) { perror(argv[1]); return 127; } if (read(f, h, 1024) < 64) return 2; close(f);
    uint32_t pe = *(uint32_t *)(h + 60); int b32 = *(uint16_t *)(h + pe + 24) == 0x10b;
    char p[4096]; char *d = getenv("OSU_LIB"); snprintf(p, 4096, "%s/osu%d.dll", d ? d : "/home/user/universal-os/windows/out", b32 ? 32 : 64);
    f = open(p, O_RDONLY); if (f < 0) { perror(p); return 127; } static unsigned char q[4096]; if (read(f, q, 4096) != 4096) return 2;
    unsigned char *n = q + *(uint32_t *)(q + 60); int ns = *(uint16_t *)(n + 6), os = *(uint16_t *)(n + 20); unsigned char *o = n + 24;
    uint64_t base = b32 ? *(uint32_t *)(o + 28) : *(uint64_t *)(o + 24); uint32_t ep = *(uint32_t *)(o + 16), sz = *(uint32_t *)(o + 56);
    if (mmap((void *)base, sz, 0, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0) != (void *)base) { perror("base"); return 2; }
    mmap((void *)base, 4096, 3, MAP_PRIVATE | MAP_FIXED, f, 0);
    for (int i = 0; i < ns; i++) { unsigned char *s = o + os + i * 40; uint32_t vs = *(uint32_t *)(s + 8), va = *(uint32_t *)(s + 12), rs = *(uint32_t *)(s + 16), ro = *(uint32_t *)(s + 20), c = *(uint32_t *)(s + 36);
        int pr = PROT_READ | (c >> 31 ? PROT_WRITE : 0) | (c & 0x20000000 ? PROT_EXEC : 0); vs = (vs + 4095) & ~4095u; rs = (rs + 4095) & ~4095u; if (rs > vs) rs = vs;
        if (rs) if (mmap((void *)(base + va), rs, pr, MAP_PRIVATE | MAP_FIXED, f, ro) == MAP_FAILED) perror("sezione");
        if (vs > rs) mmap((void *)(base + va + rs), vs - rs, pr, MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0); }
    uint64_t top = b32 ? 0x7FFF0000 : 0x7ffd00000000ull; if (mmap((void *)(top - 0x800000), 0x800000, 3, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == MAP_FAILED) { perror("pila"); return 2; }
    char *s = (char *)top - 16; uint64_t v[600]; int k = 0;
#define PUSH(x) ({ size_t l = strlen(x) + 1; s -= l; memcpy(s, x, l); (uint64_t)s; })
    v[k++] = argc - 1; char rp[4096]; if (!realpath(argv[1], rp)) return 2; uint64_t fn = PUSH(rp); for (int i = 1; i < argc; i++) v[k++] = PUSH(argv[i]); v[k++] = 0;
    for (char **e = environ; *e && k < 580; e++) v[k++] = PUSH(*e); v[k++] = 0; v[k++] = 31; v[k++] = fn; v[k++] = 6; v[k++] = 4096; v[k++] = 0; v[k++] = 0;
    uint64_t sp = ((uint64_t)s - k * 8) & ~15ull; memcpy((void *)sp, v, k * 8);
    if (!b32) __asm__ volatile("mov %0,%%rsp\n jmp *%1" : : "r"(sp), "r"(base + ep));
    __asm__ volatile("mov %0,%%rsp\n pushq $0x2b\n push %0\n pushq $0x202\n pushq $0x23\n push %1\n mov $0x2b,%%ecx\n mov %%ecx,%%ds\n mov %%ecx,%%es\n iretq" : : "r"(sp), "r"(base + ep) : "rcx");
}
