/* Il computer visto da /dev/osu-energia. */
#include "osu.h"
#include <fcntl.h>
#include <poll.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

static int fd = -1;
int hw_apri(void) { fd = open("/dev/osu-energia", O_RDWR | O_CLOEXEC); return fd < 0; }
int hw(uint32_t che, uint64_t dove, uint32_t misura, uint64_t *valore)
{
    struct richiesta r = { che, misura, dove, *valore };
    if (ioctl(fd, OSU_ENERGIA, &r) < 0)
        return -1;
    *valore = r.valore;
    return 0;
}
void *hw_mappa(uint64_t a, size_t n)
{
    uint64_t p = a & ~0xFFFull;
    char *v = mmap(NULL, n + (a - p), PROT_READ | PROT_WRITE, MAP_SHARED, fd, p);
    return v == MAP_FAILED ? NULL : v + (a - p);
}
void hw_lascia(void *p, size_t n)
{
    uintptr_t a = (uintptr_t)p & ~0xFFFul;
    munmap((void *)a, n + ((uintptr_t)p - a));
}
uint32_t hw_reg(volatile uint32_t *r) { return *r; }
void hw_scrivi_reg(volatile uint32_t *r, uint32_t v) { *r = v; }
static void riga(char tipo, const char *f, va_list a)
{
    char s[512];
    s[0] = tipo;
    int n = vsnprintf(s + 1, sizeof s - 1, f, a) + 1;
    if (write(fd, s, n > (int)sizeof s - 1 ? (int)sizeof s - 1 : n) < 0) { }
}
void hw_dici(const char *f, ...) { va_list a; va_start(a, f); riga('T', f, a); va_end(a); }
void hw_nota(const char *f, ...) { va_list a; va_start(a, f); riga('N', f, a); va_end(a); }
void hw_muovi(int dx, int dy, int r, int l, int t)
{
    int v[5] = { dx, dy, r, l, t };
    char s[1 + sizeof v] = "M";
    memcpy(s + 1, v, sizeof v);
    if (write(fd, s, sizeof s) < 0) { }
}
int hw_ascolta(char *s, int n, int ms)
{
    struct pollfd p = { fd, POLLIN, 0 };
    if (poll(&p, 1, ms) <= 0 || !(p.revents & POLLIN))
        return 0;
    int k = read(fd, s, n - 1);
    if (k <= 0)
        return 0;
    s[k] = 0;
    return k;
}
uint64_t adesso_ns(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000000ull + t.tv_nsec; }
void aspetta_us(unsigned us) { usleep(us); }
