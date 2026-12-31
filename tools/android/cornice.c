// La cornice: una finestra del desktop con dentro lo schermo di Android.
// Il desktop mostra /dev/graphics/fb0 quando Android dice che e' cambiato; qui si fissano le misure e gira mouse e tastiera ad Android.   Uso: osu-cornice LARGHEZZA ALTEZZA TITOLO [LARGHEZZA e ALTEZZA del desktop]
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

static int fin, dito, tasti;
struct ev { uint16_t t, c; int32_t v; };

static void cmd(int c, int x, int y, int w, int h, unsigned fl, unsigned arg, const char *s) {
    int32_t m[128] = {c, 1, x, y, w, h, (int)fl, (int)arg};
    if (s) strncpy((char *)(m + 8), s, 470);
    if (write(fin, m, 512) != 512) perror("finestra");
}
static void manda(int fd, struct ev *e, int n) {
    e[n++] = (struct ev){0, 0, 0};
    if (write(fd, e, n * sizeof *e) < 0) perror("evento");
}
static void tocco(int fase, int x, int y) { // 0 giu', 1 muove, 2 su
    static int id;
    struct ev e[8];
    int n = 0;
    e[n++] = (struct ev){3, 0x2F, 0};
    if (fase == 0) e[n++] = (struct ev){3, 0x39, id = (id + 1) & 0xFFFF};
    if (fase == 2) e[n++] = (struct ev){3, 0x39, -1};
    else {
        e[n++] = (struct ev){3, 0x35, x};
        e[n++] = (struct ev){3, 0x36, y};
    }
    if (fase != 1) e[n++] = (struct ev){1, 0x14A, fase == 0};
    manda(dito, e, n);
}
static void tasto(int c, int v) {
    struct ev e[2] = {{1, (uint16_t)c, v}};
    manda(tasti, e, 1);
}
static int fra(int v, int a, int b) { return v < a ? a : v > b ? b : v; }

// Finche' Android non disegna: fondo blu notte e tre puntini che si accendono a turno.
static uint32_t *schermo;
static int attesa(int fb, int w, int h) {
    static int passo;
    const uint32_t fondo = 0xFF0B1F3A;
    // Android comincia con uno schermo tutto nero: non conta come disegno.
    int vuoto = !passo;
    for (int y = 1; passo && y < 24; y++)
        for (int x = 1; x < 24; x++) {
            uint32_t c = schermo[h * y / 24 * w + w * x / 24] & 0xFFFFFF;
            if (abs(h * y / 24 - h / 2) < 10) continue;
            if (!c) vuoto = 1;
            else if (c != (fondo & 0xFFFFFF)) return 0;
        }
    if (vuoto) for (int i = 0; i < w * h; i++) schermo[i] = fondo;
    for (int d = 0; d < 3; d++) {
        uint32_t c = passo % 3 == d ? 0xFF5BB8FF : 0xFF23456E;
        for (int y = -7; y <= 7; y++)
            for (int x = -7; x <= 7; x++)
                if (x * x + y * y <= 49) schermo[(h / 2 + y) * w + w / 2 + (d - 1) * 30 + x] = c;
    }
    ioctl(fb, 0x4F02, (long)(vuoto ? 0 : h / 2 - 8) | (long)(vuoto ? h : h / 2 + 8) << 16);
    passo++;
    return 1;
}

int main(int argc, char **argv) {
    int w = argc > 1 ? atoi(argv[1]) : 1024, h = argc > 2 ? atoi(argv[2]) : 640;
    const char *titolo = argc > 3 ? argv[3] : "Android";
    int fb = open("/dev/graphics/fb0", O_RDWR | O_CLOEXEC);
    if (fb < 0 || ioctl(fb, 0x4F01, (long)(w | h << 16)) < 0) return perror("fb0"), 1;
    dito = open("/dev/input/event0", O_WRONLY | O_CLOEXEC);
    tasti = open("/dev/input/event1", O_WRONLY | O_CLOEXEC);
    fin = open("/dev/finestra", O_RDWR | O_CLOEXEC);
    if (dito < 0 || tasti < 0 || fin < 0) return perror("cornice"), 1;
    int sw = argc > 5 ? atoi(argv[4]) : 0, sh = argc > 5 ? atoi(argv[5]) : 0;
    cmd(1, sw > w ? (sw - w) / 2 : 60, sh > h + 90 ? (sh - h) / 2 + 10 : 60, w, h, 4 | 16, 0, titolo);
    cmd(4, 0, 0, w, h, 1, w, "/dev/graphics/fb0");
    cmd(7, 0, 0, 0, 0, 0, 1 | 2, 0);
    cmd(9, 0, 0, 0, 0, 0, 1, 0);
    int giu = 0, mx = 0, my = 0;
    // La rotella diventa un dito che scorre: passi ancora da fare e posizione.
    int resta = 0, ry = 0, scorre = 0;
    schermo = mmap(0, (size_t)w * h * 4, PROT_READ | PROT_WRITE, MAP_SHARED, fb, 0);
    int buio = schermo != MAP_FAILED && attesa(fb, w, h);
    for (;;) {
        struct pollfd p = {fin, POLLIN, 0};
        int n = poll(&p, 1, scorre || resta ? 16 : buio ? 400 : -1);
        if (buio && !n && !scorre && !resta) buio = attesa(fb, w, h);
        if (p.revents & POLLIN) {
            int32_t e[64][8];
            int n = read(fin, e, sizeof e);
            if (n <= 0) return 0;
            for (int i = 0; i < n / 32; i++) {
                int32_t *k = e[i];
                int x = fra(k[2], 0, w - 1), y = fra(k[3], 0, h - 1);
                switch (k[0]) {
                case 1:
                    mx = x, my = y;
                    if (giu) tocco(1, x, y);
                    break;
                case 2:
                    if (k[4] == 1 && k[5] != giu) {
                        if (scorre) tocco(2, 0, 0), scorre = 0, resta = 0;
                        giu = k[5];
                        tocco(giu ? 0 : 2, x, y);
                        if (giu) cmd(9, 0, 0, 0, 0, 0, 1, 0);
                    } else if (k[4] == 3) tasto(158, k[5]); // tasto destro: indietro
                    break;
                case 3:
                    if (!giu) resta += k[5] * h / 1200;
                    break;
                case 4:
                    if (k[4] > 8) tasto(k[4] - 8, k[5]);
                    break;
                case 7: return 0;
                }
            }
        }
        if (resta && !giu) {
            if (!scorre) tocco(0, mx, ry = my), scorre = 1;
            int d = fra(resta, -h / 30, h / 30);
            int y = ry + d;
            if (y < 8 || y > h - 8) { tocco(2, 0, 0); scorre = 0; }
            else { resta -= d; tocco(1, mx, ry = y); }
        } else if (scorre) tocco(2, 0, 0), scorre = 0;
    }
}
