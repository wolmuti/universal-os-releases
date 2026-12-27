// Piu' programmi che usano AVX insieme: ognuno tiene un suo valore nei 16 registri ymm e controlla
// che nessun cambio di processo li abbia toccati. gcc -O2 -mavx -static prova.c -o prova-avx
// Uso: prova-avx <programmi> <secondi>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static double ora(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }

static long giro(uint32_t seme) {
    uint32_t in[16][8] __attribute__((aligned(32))), out[16][8] __attribute__((aligned(32)));
    for (int i = 0; i < 16; i++) for (int j = 0; j < 8; j++) in[i][j] = seme * 2654435761u + i * 257 + j;
    long n = 300000;
    __asm__ volatile(
        "vmovdqa 0(%0),%%ymm0\n vmovdqa 32(%0),%%ymm1\n vmovdqa 64(%0),%%ymm2\n vmovdqa 96(%0),%%ymm3\n"
        "vmovdqa 128(%0),%%ymm4\n vmovdqa 160(%0),%%ymm5\n vmovdqa 192(%0),%%ymm6\n vmovdqa 224(%0),%%ymm7\n"
        "vmovdqa 256(%0),%%ymm8\n vmovdqa 288(%0),%%ymm9\n vmovdqa 320(%0),%%ymm10\n vmovdqa 352(%0),%%ymm11\n"
        "vmovdqa 384(%0),%%ymm12\n vmovdqa 416(%0),%%ymm13\n vmovdqa 448(%0),%%ymm14\n vmovdqa 480(%0),%%ymm15\n"
        "1: dec %2\n jnz 1b\n"
        "vmovdqa %%ymm0,0(%1)\n vmovdqa %%ymm1,32(%1)\n vmovdqa %%ymm2,64(%1)\n vmovdqa %%ymm3,96(%1)\n"
        "vmovdqa %%ymm4,128(%1)\n vmovdqa %%ymm5,160(%1)\n vmovdqa %%ymm6,192(%1)\n vmovdqa %%ymm7,224(%1)\n"
        "vmovdqa %%ymm8,256(%1)\n vmovdqa %%ymm9,288(%1)\n vmovdqa %%ymm10,320(%1)\n vmovdqa %%ymm11,352(%1)\n"
        "vmovdqa %%ymm12,384(%1)\n vmovdqa %%ymm13,416(%1)\n vmovdqa %%ymm14,448(%1)\n vmovdqa %%ymm15,480(%1)\n"
        : : "r"(in), "r"(out), "r"(n)
        : "memory", "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7", "xmm8", "xmm9", "xmm10", "xmm11", "xmm12", "xmm13", "xmm14", "xmm15");
    return memcmp(in, out, sizeof in) != 0;
}

int main(int c, char **v) {
    int n = c > 1 ? atoi(v[1]) : 8, tot = 0;
    double fine = ora() + (c > 2 ? atof(v[2]) : 10);
    for (int i = 0; i < n; i++)
        if (!fork()) {
            long giri = 0, errori = 0;
            while (ora() < fine) { errori += giro(getpid() * 31 + giri); giri++; }
            printf("programma %d: %ld giri, %ld errori\n", i + 1, giri, errori);
            fflush(stdout);
            _exit(errori != 0 || !giri);
        }
    for (int s; wait(&s) > 0;) tot += s != 0;
    printf(tot ? "SBAGLIATO: %d programmi con errori\n" : "GIUSTO: nessun registro toccato (%d)\n", tot);
    return tot != 0;
}
