/* Un portatile finto per provare osu-energia senza portatile: memoria, porte, controllore, grafica e touchpad.
 * Uso: OSU_DSDT=portatile.aml ./osu-energia-prova ; stampa quello che il programma direbbe al sistema. */
#include "osu.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define BASE 0x7F000000ull
static uint8_t ram[1 << 20] __attribute__((aligned(4096)));
static uint32_t gfx[1 << 18], i2creg[1024];

static void somma(uint8_t *t, int n, int dove) { uint8_t s = 0; t[dove] = 0; for (int i = 0; i < n; i++) s += t[i]; t[dove] = -s; }
static void capo(uint8_t *t, const char *f, int n) { memcpy(t, f, 4); *(uint32_t *)(t + 4) = n; t[8] = 6; memcpy(t + 10, "OSU   PROVA   ", 14); }

int hw_apri(void)
{
    uint8_t *rsdp = ram, *x = ram + 0x100, *f = ram + 0x200, *facs = ram + 0x400, *d = ram + 0x1000;
    FILE *g = fopen(getenv("OSU_DSDT"), "rb");
    if (!g || fread(d, 1, sizeof ram - 0x1000, g) < 36)
        return 1;
    memcpy(rsdp, "RSD PTR OSU   \0\2", 15); rsdp[15] = 2;
    *(uint32_t *)(rsdp + 20) = 36; *(uint64_t *)(rsdp + 24) = BASE + 0x100;
    somma(rsdp, 20, 8); somma(rsdp, 36, 32);
    capo(x, "XSDT", 44); *(uint64_t *)(x + 36) = BASE + 0x200; somma(x, 44, 9);
    capo(f, "FACP", 244);
    *(uint32_t *)(f + 36) = BASE + 0x400; *(uint32_t *)(f + 40) = BASE + 0x1000;
    f[46] = 9; *(uint32_t *)(f + 48) = 0xB2; f[52] = 0xA0; f[53] = 0xA1;
    *(uint32_t *)(f + 56) = 0x600; *(uint32_t *)(f + 64) = 0x604; *(uint32_t *)(f + 76) = 0x608; *(uint32_t *)(f + 80) = 0x620;
    f[88] = 4; f[89] = 2; f[91] = 4; f[92] = 16;
    *(uint32_t *)(f + 112) = 1 << 8 | 1;
    somma(f, 244, 9);
    memcpy(facs, "FACS", 4); *(uint32_t *)(facs + 4) = 64; facs[32] = 2;
    /* Grafica di un portatile recente: periodo 96000, luce a meta'. */
    gfx[0xC8250 / 4] = 0x80000000; gfx[0xC8254 / 4] = 96000; gfx[0xC8258 / 4] = getenv("OSU_NOINTEL") ? 0 : 48000;
    i2creg[0xFC / 4] = 0x44570140; i2creg[0xF8 / 4] = 0x3230302A;
    setvbuf(stdout, NULL, _IOLBF, 0);
    return 0;
}

/* ---------------- controllore incorporato ---------------- */
static uint8_t ec[256], ec_dato, ec_pieno, ec_cmd, ec_ind, ec_passo, ec_q[8], ec_nq;
static uint16_t pm_sta, pm_en, pm_cnt;
static uint8_t gpe[16];
static void ec_prepara(void)
{
    ec[0x10] = 1; ec[0x11] = 2;                 /* si scarica, senza corrente, coperchio aperto */
    *(uint16_t *)(ec + 0x12) = 900; *(uint16_t *)(ec + 0x14) = 3000; *(uint16_t *)(ec + 0x16) = 11800;
    *(uint16_t *)(ec + 0x18) = 4000; *(uint16_t *)(ec + 0x1A) = 4500; *(uint16_t *)(ec + 0x1C) = 120;
}
static uint8_t porta_r(uint16_t p)
{
    if (p == 0x66) return ec_pieno | (ec_nq ? 0x20 : 0);
    if (p == 0x62) { ec_pieno = 0; return ec_dato; }
    if (p >= 0x620 && p < 0x630) return gpe[p - 0x620];
    if (p >= 0x600 && p < 0x606) { uint16_t v = p < 0x602 ? pm_sta : p < 0x604 ? pm_en : pm_cnt; return v >> (8 * (p & 1)); }
    return 0xFF;
}
static void porta_w(uint16_t p, uint8_t v)
{
    if (p == 0x66) {
        ec_cmd = v; ec_passo = 0;
        if (v == 0x84) { ec_dato = ec_nq ? ec_q[--ec_nq] : 0; ec_pieno = 1; }
    } else if (p == 0x62) {
        if (ec_cmd == 0x80) { ec_dato = ec[v]; ec_pieno = 1; }
        else if (ec_passo++ == 0) ec_ind = v; else ec[ec_ind] = v;
    } else if (p == 0xB2) { if (v == 0xA0) pm_cnt |= 1; printf("  [SMI %02x]\n", v); }
    else if (p == 0x402) printf("  [firmware %02x]\n", v);
    else if (p >= 0x620 && p < 0x628) gpe[p - 0x620] &= ~v;
    else if (p >= 0x628 && p < 0x630) gpe[p - 0x620] = v;
    else if (p >= 0x600 && p < 0x606) {
        int s = 8 * (p & 1);
        if (p < 0x602) pm_sta &= ~(v << s);
        else { uint16_t *r = p < 0x604 ? &pm_en : &pm_cnt; *r = (*r & ~(0xFF << s)) | v << s; }
    }
}

/* ---------------- PCI ---------------- */
static uint8_t cfg_gfx[256] = { 0x86, 0x80, 0x9A, 0x9A, 7, 0, 0, 0, 0, 0, 0, 3 }, cfg_i2c[256] = { 0x86, 0x80, 0xE9, 0xA0, 0, 0, 0x10, 0, 0, 0, 0x80, 0x0C };
int hw(uint32_t che, uint64_t dove, uint32_t n, uint64_t *v)
{
    static int primo = 1;
    if (primo) {
        primo = 0;
        ec_prepara();
        *(uint32_t *)(cfg_gfx + 0x10) = 0xE0000004;
        *(uint32_t *)(cfg_i2c + 0x10) = 0xE1000004;
        cfg_i2c[0x34] = 0x80; cfg_i2c[0x80] = 1; cfg_i2c[0x84] = 3;
    }
    uint8_t *c = NULL;
    switch (che) {
    case H_RSDP: *v = BASE; return 0;
    case H_IN: *v = 0; for (uint32_t i = 0; i < n; i++) *v |= (uint64_t)porta_r(dove + i) << (8 * i); return 0;
    case H_OUT: for (uint32_t i = 0; i < n; i++) porta_w(dove + i, *v >> (8 * i)); return 0;
    case H_PCI_R: case H_PCI_W:
        if (dove >> 12 == 2 << 3) c = cfg_gfx;
        if (dove >> 12 == (0x15 << 3 | 1)) c = cfg_i2c;
        if (che == H_PCI_R) { *v = ~0ull; if (c) { *v = 0; memcpy(v, c + (dove & 0xFF), n); } }
        else if (c) { memcpy(c + (dove & 0xFF), v, n); printf("  [PCI %02x = %llx]\n", (int)(dove & 0xFF), (unsigned long long)*v); }
        return 0;
    }
    return -1;
}
void *hw_mappa(uint64_t a, size_t n)
{
    if (a >= BASE && a + n <= BASE + sizeof ram) return ram + (a - BASE);
    if (a >= 0xE0000000 && a < 0xE0100000) return (uint8_t *)gfx + (a - 0xE0000000);
    if (a == 0xE1000000) return cfg_i2c[0x84] & 3 ? NULL : i2creg;
    printf("  [memoria sconosciuta %llx]\n", (unsigned long long)a);
    return NULL;
}
void hw_lascia(void *p, size_t n) { }

/* ---------------- touchpad su DesignWare ---------------- */
static const uint8_t rapporto[] = {
    5, 1, 9, 2, 0xA1, 1, 0x85, 1, 9, 1, 0xA1, 0, 5, 9, 0x19, 1, 0x29, 2, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 2, 0x81, 2, 0x95, 6, 0x81, 3, 5, 1, 9, 0x30, 9, 0x31, 0x15, 0x81, 0x25, 0x7F, 0x75, 8, 0x95, 2, 0x81, 6, 0xC0, 0xC0,
    5, 0x0D, 9, 5, 0xA1, 1, 0x85, 4,
#define DITO 5, 0x0D, 9, 0x22, 0xA1, 2, 0x15, 0, 0x25, 1, 9, 0x47, 9, 0x42, 0x95, 2, 0x75, 1, 0x81, 2, 0x95, 1, 0x75, 2, 0x25, 2, 9, 0x51, 0x81, 2, 0x75, 1, 0x95, 4, 0x81, 3, \
    5, 1, 0x15, 0, 0x26, 0x1C, 0x0C, 0x75, 16, 0x55, 0x0E, 0x65, 0x13, 9, 0x30, 0x35, 0, 0x46, 0x90, 1, 0x95, 1, 0x81, 2, 0x46, 0x13, 1, 0x26, 0x1C, 8, 9, 0x31, 0x81, 2, 0xC0
    DITO, DITO, DITO,
    5, 0x0D, 0x55, 0x0C, 0x66, 1, 0x10, 0x47, 0xFF, 0xFF, 0, 0, 0x27, 0xFF, 0xFF, 0, 0, 0x75, 16, 0x95, 1, 9, 0x56, 0x81, 2, 9, 0x54, 0x25, 0x7F, 0x75, 8, 0x81, 2,
    5, 9, 9, 1, 0x25, 1, 0x75, 1, 0x95, 1, 0x81, 2, 0x95, 7, 0x81, 3, 0xC0,
    5, 0x0D, 9, 0x0E, 0xA1, 1, 0x85, 3, 9, 0x22, 0xA1, 2, 9, 0x52, 0x15, 0, 0x25, 10, 0x75, 8, 0x95, 1, 0xB1, 2, 0xC0, 0xC0 };
static uint8_t msg[128], risp[1024], coda[512][40];
static int nm, nr, ir, testa, fondo, modo, letto;
void hw_scrivi_reg(volatile uint32_t *r, uint32_t v)
{
    int o = (int)(r - i2creg) * 4;
    if (o < 0 || o >= 4096) { *r = v; return; }
    if (o == 0x6C) { i2creg[0x9C / 4] = v & 1; nm = ir = nr = letto = 0; }
    else if (o == 0x10) {
        if (i2creg[1] != 0x15) { i2creg[0x34 / 4] |= 0x40; return; }
        if (!(v & 0x100)) msg[nm++] = v;
        else {
            if (!letto++) {                     /* prima lettura: che cosa si risponde */
                ir = nr = 0;
                memset(risp, 0, sizeof risp);
                int reg = nm >= 2 ? msg[0] | msg[1] << 8 : -1;
                if (reg == 0x20) {
                    uint16_t d[15] = { 30, 0x100, sizeof rapporto, 0x21, 0x24, 40, 0x25, 17, 0x22, 0x23, 0x04F3, 0x1234, 1 };
                    memcpy(risp, d, 30);
                } else if (reg == 0x21) memcpy(risp, rapporto, sizeof rapporto);
                else if (reg < 0 && testa != fondo && modo == 3) memcpy(risp, coda[testa++ % 512], 40);
            }
            nr++;
        }
        if (v & 0x200 && nm > 2 && !letto) {
            printf("  [touchpad:"); for (int i = 0; i < nm; i++) printf(" %02x", msg[i]); printf("]\n");
            if (nm >= 9 && msg[3] == 3 && msg[2] == 0x33) modo = msg[nm - 1];
        }
    } else i2creg[o / 4] = v;
}
uint32_t hw_reg(volatile uint32_t *r)
{
    int o = (int)(r - i2creg) * 4;
    if (o == 0x70) return 6;
    if (o == 0x78) return nr - ir;
    if (o == 0x10) return risp[ir++];
    if (o == 0x54) { i2creg[0x34 / 4] = 0; return 0; }
    return *r;
}
/* Un quadro: tasto, poi per ogni dito giu', numero, x, y. Come in un touchpad vero, 0..3100 e 0..2076. */
static void quadro(int tasto, int n, const int d[][4])
{
    uint8_t *q = coda[fondo++ % 512];
    memset(q, 0, 40);
    q[0] = 2 + 1 + 15 + 4; q[2] = 4;
    for (int i = 0; i < n; i++) {
        uint8_t *f = q + 3 + 5 * i;
        f[0] = 1 | d[i][0] << 1 | d[i][1] << 2;
        f[1] = d[i][2]; f[2] = d[i][2] >> 8; f[3] = d[i][3]; f[4] = d[i][3] >> 8;
    }
    q[3 + 15 + 2] = n; q[3 + 15 + 3] = tasto;
}
static void striscia(int dita, int x0, int y0, int x1, int y1, int passi)
{
    for (int i = 0; i <= passi; i++) {
        int a = x0 + (x1 - x0) * i / passi, b = y0 + (y1 - y0) * i / passi;
        int d[2][4] = { { i < passi, 0, a, b }, { i < passi, 1, a + 600, b } };
        quadro(0, dita, d);
    }
}

/* ---------------- quello che succede ---------------- */
static uint64_t inizio;
int hw_ascolta(char *s, int n, int ms)
{
    static int passo;
    usleep(ms * 1000);
    if (!inizio) inizio = adesso_ns();
    int t = (adesso_ns() - inizio) / 100000000;
    static const struct { int t; const char *che; } film[] = {
        { 3, "EC la batteria si carica" }, { 6, "EC tasto luce giu'" }, { 8, "EC tasto luce su" }, { 10, "comando luce 80" }, { 13, "tasto di accensione" }, { 16, "coperchio chiuso" },
        { 19, "dito che va a destra di 30 mm" }, { 27, "tocco" }, { 34, "due dita verso il basso" }, { 42, "clic in basso a destra" }, { 49, "tocco con due dita" }, { 56, "tocco e trascina" }, { 66, "comando dormi" }, { 71, "comando sveglia" }, { 80, "comando spegni" }, { 84, "fine" } };
    if (passo < 16 && t >= film[passo].t) {
        const char *c = "";
        printf("%2d.%ds %s\n", t / 10, t % 10, film[passo].che);
        int a[1][4] = { { 1, 0, 1500, 1000 } }, b[1][4] = { { 0, 0, 1500, 1000 } };
        int dx[1][4] = { { 1, 0, 2900, 1900 } }, dy[1][4] = { { 0, 0, 2900, 1900 } };
        int e[2][4] = { { 1, 0, 1000, 1000 }, { 1, 1, 1700, 1000 } }, g[2][4] = { { 0, 0, 1000, 1000 }, { 0, 1, 1700, 1000 } };
        switch (passo++) {
        case 0: ec[0x10] = 2; ec[0x11] |= 1; *(uint16_t *)(ec + 0x14) = 3010; ec_q[ec_nq++] = 0x30; break;
        case 1: ec_q[ec_nq++] = 0x11; break;
        case 2: ec_q[ec_nq++] = 0x12; break;
        case 3: c = "luce\t80"; break;
        case 4: pm_sta |= 0x100; break;
        case 5: ec[0x11] &= ~2; ec_q[ec_nq++] = 0x40; break;
        case 6: striscia(1, 500, 1000, 1417, 1000, 30); break;
        case 7: quadro(0, 1, a); quadro(0, 1, a); quadro(0, 1, b); break;
        case 8: striscia(2, 1000, 500, 1000, 1417, 30); break;
        case 9: quadro(0, 1, dx); quadro(1, 1, dx); quadro(0, 1, dx); quadro(0, 1, dy); break;
        case 10: quadro(0, 2, e); quadro(0, 2, e); quadro(0, 2, g); break;
        case 11: quadro(0, 1, a); quadro(0, 1, b); striscia(1, 1500, 1000, 1800, 1000, 10); break;
        case 12: c = "dormi"; break;
        case 13: c = "sveglia"; break;
        case 14: c = "spegni"; break;
        case 15: printf("luce nella grafica: %u di 96000; il touchpad e' in modo %d\n", gfx[0xC8258 / 4], modo); exit(0);
        }
        snprintf(s, n, "%s", c);
        return strlen(s);
    }
    return 0;
}
void hw_dici(const char *f, ...) { va_list a; va_start(a, f); printf("  > "); vprintf(f, a); puts(""); va_end(a); }
void hw_nota(const char *f, ...) { va_list a; va_start(a, f); printf("  nota: "); vprintf(f, a); puts(""); va_end(a); }
void hw_muovi(int dx, int dy, int r, int l, int t)
{
    static int sx, sy, sr, sl, tt = -1;
    static uint64_t ultimo;
    sx += dx; sy += dy; sr += r; sl += l;
    if (t != tt || adesso_ns() - ultimo > 150000000) {
        printf("  mouse: tasti %d, strada fin qui %d,%d rotella %d,%d\n", t, sx, sy, sr, sl);
        ultimo = adesso_ns();
        tt = t;
    }
}
uint64_t adesso_ns(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000000ull + t.tv_nsec; }
void aspetta_us(unsigned us) { usleep(us); }
