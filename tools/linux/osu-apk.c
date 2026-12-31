// osu-apk <cartella> <lingua>: il pacchetto e il nome dell'app, su due righe, letti da AndroidManifest.xml
// e resources.arsc estratti da un .apk. Il nome del file non dice cosa c'e' dentro: questo si'.
// I file vengono da fuori: ogni posizione si controlla prima di leggere.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { const uint8_t *p; size_t n; } Dati;

static uint32_t u8(Dati d, size_t o) { return o < d.n ? d.p[o] : 0; }
static uint32_t u16(Dati d, size_t o) { return u8(d, o) | u8(d, o + 1) << 8; }
static uint32_t u32(Dati d, size_t o) { return u16(d, o) | u16(d, o + 2) << 16; }
static Dati da(Dati d, size_t o, size_t n) {
    if (o > d.n) o = d.n;
    if (n > d.n - o) n = d.n - o;
    return (Dati){ d.p + o, n };
}
static Dati leggi(const char *dir, const char *nome) {
    char s[4096];
    snprintf(s, sizeof s, "%s/%s", dir, nome);
    FILE *f = fopen(s, "rb");
    if (!f) return (Dati){ 0 };
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    rewind(f);
    uint8_t *p = n > 0 ? malloc(n) : NULL;
    size_t r = p ? fread(p, 1, n, f) : 0;
    fclose(f);
    return (Dati){ p, r };
}

// Il testo numero `i` di una tabella di testi, in UTF-8. Le interruzioni di riga diventano spazi.
static char *testo(Dati t, uint32_t i) {
    static char b[2][512];
    static int k;
    char *s = b[k ^= 1];
    size_t w = 0;
    s[0] = 0;
    if (i >= u32(t, 8)) return s;
    size_t o = (size_t)u32(t, 20) + u32(t, u16(t, 2) + (size_t)i * 4);
    if (u32(t, 16) & 0x100) {
        o += u8(t, o) & 0x80 ? 2 : 1;
        size_t n = u8(t, o++);
        if (n & 0x80) n = (n & 0x7f) << 8 | u8(t, o++);
        for (; n-- && w < sizeof b[0] - 1 && u8(t, o); o++) s[w++] = u8(t, o);
        // Un testo tagliato non deve finire a meta' di un carattere.
        while (w == sizeof b[0] - 1 && w && (s[w - 1] & 0xc0) == 0x80) w--;
    } else {
        size_t n = u16(t, o);
        o += 2;
        if (n & 0x8000) n = (n & 0x7fff) << 16 | u16(t, o), o += 2;
        while (n-- && w < sizeof b[0] - 5) {
            uint32_t c = u16(t, o);
            o += 2;
            if (c >= 0xd800 && c < 0xdc00 && n) c = 0x10000 + ((c & 0x3ff) << 10) + (u16(t, o) & 0x3ff), o += 2, n--;
            if (!c) break;
            if (c < 0x80) s[w++] = c;
            else if (c < 0x800) s[w++] = 0xc0 | c >> 6, s[w++] = 0x80 | (c & 63);
            else if (c < 0x10000) s[w++] = 0xe0 | c >> 12, s[w++] = 0x80 | (c >> 6 & 63), s[w++] = 0x80 | (c & 63);
            else s[w++] = 0xf0 | c >> 18, s[w++] = 0x80 | (c >> 12 & 63), s[w++] = 0x80 | (c >> 6 & 63), s[w++] = 0x80 | (c & 63);
        }
    }
    s[w] = 0;
    for (char *c = s; *c; c++) if ((unsigned char)*c < ' ') *c = ' ';
    return s;
}

// Il testo di una risorsa, nella lingua chiesta o in quella di partenza dell'app.
static const char *risorsa(Dati r, uint32_t id, const char *lingua, int giri) {
    Dati testi = { 0 };
    uint32_t tipo = 0, dato = 0;
    int voto = 0;
    for (size_t o = u16(r, 2); o + 8 <= r.n && u32(r, o + 4) >= 8; o += u32(r, o + 4)) {
        Dati c = da(r, o, u32(r, o + 4));
        if (u16(c, 0) == 1 && !testi.p) testi = c;
        if (u16(c, 0) != 0x200 || u32(c, 8) != id >> 24) continue;
        for (size_t q = u16(c, 2); q + 8 <= c.n && u32(c, q + 4) >= 8; q += u32(c, q + 4)) {
            Dati t = da(c, q, u32(c, q + 4));
            if (u16(t, 0) != 0x201 || u8(t, 8) != (id >> 16 & 255)) continue;
            // Prima la lingua giusta, poi quella senza nome; una variante di paese vale un po' meno.
            uint32_t l = u16(t, 28), paese = u16(t, 30);
            int v = l == (uint32_t)(lingua[0] | lingua[1] << 8) ? 3 : l ? 0 : 1;
            if (v == 3 && !paese) v = 4;
            if (v <= voto) continue;
            uint32_t n = u32(t, 12), voce = id & 0xffff, pos = ~0u;
            size_t tab = u16(t, 2);
            if (u8(t, 9) & 1) {
                for (uint32_t i = 0; i < n && tab + i * 4ul < t.n; i++)
                    if (u16(t, tab + i * 4ul) == voce) pos = u16(t, tab + i * 4ul + 2) * 4;
            } else if (voce < n && u8(t, 9) & 2) {
                pos = u16(t, tab + voce * 2);
                pos = pos == 0xffff ? ~0u : pos * 4;
            } else if (voce < n) pos = u32(t, tab + voce * 4);
            if (pos == ~0u) continue;
            size_t e = (size_t)u32(t, 16) + pos;
            uint32_t segni = u16(t, e + 2);
            if (segni & 8) tipo = segni >> 8, dato = u32(t, e + 4);
            else if (segni & 1) continue;
            else tipo = u8(t, e + u16(t, e) + 3), dato = u32(t, e + u16(t, e) + 4);
            voto = v;
        }
    }
    if (tipo == 3) return testo(testi, dato);
    return tipo == 1 && giri ? risorsa(r, dato, lingua, giri - 1) : "";
}

int main(int c, char **a) {
    if (c < 3 || strlen(a[2]) < 2) return 2;
    Dati m = leggi(a[1], "AndroidManifest.xml"), testi = { 0 }, mappa = { 0 };
    char pacchetto[512] = "", nome[512] = "";
    for (size_t o = u16(m, 2); o + 8 <= m.n && u32(m, o + 4) >= 8; o += u32(m, o + 4)) {
        Dati e = da(m, o, u32(m, o + 4));
        uint32_t k = u16(e, 0);
        if (k == 1 && !testi.p) testi = e;
        if (k == 0x180) mappa = e;
        if (k != 0x102) continue;
        size_t x = u16(e, 2);
        const char *el = testo(testi, u32(e, x + 4));
        int primo = !strcmp(el, "manifest"), app = !strcmp(el, "application");
        for (uint32_t i = 0; (primo || app) && i < u16(e, x + 12); i++) {
            size_t v = x + u16(e, x + 8) + (size_t)i * u16(e, x + 10);
            uint32_t n = u32(e, v + 4), tipo = u8(e, v + 15), dato = u32(e, v + 16);
            if (primo && tipo == 3 && !strcmp(testo(testi, n), "package")) strcpy(pacchetto, testo(testi, dato));
            // android:label
            if (app && 8 + n * 4ul < mappa.n && u32(mappa, 8 + n * 4ul) == 0x01010001)
                strcpy(nome, tipo == 3 ? testo(testi, dato) : tipo == 1 ? risorsa(leggi(a[1], "resources.arsc"), dato, a[2], 8) : "");
        }
        if (app) break;
    }
    if (!*pacchetto) return 1;
    printf("%s\n%s\n", pacchetto, nome);
    return 0;
}
