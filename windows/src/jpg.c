// Lettura delle immagini JPEG (normali e progressive, 8 bit, 1 o 3 colori) per GDI+.
#include "gui.h"
typedef struct { u8 n[17]; u8 v[256]; int lo[18], hi[18], at[18]; } Hf;
typedef struct { int id, h, v, q, w, hh, dc, ac, pred; short *c; } Cp; // w, hh: blocchi memorizzati
typedef struct { const u8 *p, *e; u32 bits; int nb, eob, bad; } Bs;
static const u8 zz[64] = { 0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63 };
static int bit(Bs *b) {
    if (!b->nb) {
        int c = 0;
        if (b->p < b->e) { c = *b->p; if (c == 0xFF) { if (b->p + 1 < b->e && !b->p[1]) b->p += 2; else c = 0; } else b->p++; } // a un segnale si resta fermi e si leggono zeri
        b->bits = c; b->nb = 8;
    }
    return b->bits >> --b->nb & 1;
}
static int bitsn(Bs *b, int n) { int v = 0; while (n--) v = v << 1 | bit(b); return v; }
static int ext(Bs *b, int n) { if (!n) return 0; int v = bitsn(b, n); return v < 1 << (n - 1) ? v - (1 << n) + 1 : v; }
static int huf(Bs *b, const Hf *h) { int c = 0; for (int l = 1; l <= 16; l++) { c = c << 1 | bit(b); if (h->n[l] && c <= h->hi[l] && c >= h->lo[l]) return h->v[(h->at[l] + c - h->lo[l]) & 255]; } b->bad = 1; return 0; }
static void block(Bs *b, short *c, Cp *k, const Hf *dc, const Hf *ac, int ss, int se, int ah, int al, int prog) {
    if (!prog) { ss = 0; se = 63; al = ah = 0; }
    if (!ah) {
        int i = ss;
        if (!ss) { int t = huf(b, dc) & 15; k->pred += ext(b, t); c[0] = (short)(k->pred * (1 << al)); i = 1; if (prog) return; }
        if (b->eob) { b->eob--; return; }
        while (i <= se) { int s = huf(b, ac), r = s >> 4; s &= 15; if (b->bad) return; if (!s) { if (r == 15) { i += 16; continue; } if (prog && r) b->eob = (1 << r) - 1 + bitsn(b, r); return; } i += r; if (i > 63) return; c[zz[i++]] = (short)(ext(b, s) * (1 << al)); }
        return;
    }
    int p1 = 1 << al, i = ss;
    if (!ss) { if (bit(b)) c[0] |= p1; return; }
    if (!b->eob) while (i <= se) {
        int s = huf(b, ac), r = s >> 4, v = 0; s &= 15; if (b->bad) return;
        if (!s) { if (r != 15) { b->eob = (1 << r) + bitsn(b, r); break; } } else v = bit(b) ? p1 : -p1;
        for (; i <= se; i++) { short *q = c + zz[i]; if (*q) { if (bit(b) && !(*q & p1)) *q += *q > 0 ? p1 : -p1; } else if (!r--) { if (v) *q = v; i++; break; } }
    }
    if (b->eob) { for (; i <= se; i++) { short *q = c + zz[i]; if (*q && bit(b) && !(*q & p1)) *q += *q > 0 ? p1 : -p1; } b->eob--; }
}
static void idct(const short *c, const u16 *q, u8 *o, int st) {
    static float t[8][8]; static int ok; extern float cosf(float);
    if (!ok) { for (int x = 0; x < 8; x++) for (int u = 0; u < 8; u++) t[x][u] = cosf((2 * x + 1) * u * 3.14159265f / 16) * (u ? .5f : .35355339f); ok = 1; }
    float m[64]; for (int v = 0; v < 8; v++) { const short *r = c + v * 8; int any = 0; for (int u = 1; u < 8; u++) any |= r[u]; for (int x = 0; x < 8; x++) { float s = r[0] * q[v * 8] * t[x][0]; if (any) for (int u = 1; u < 8; u++) s += r[u] * q[v * 8 + u] * t[x][u]; m[v * 8 + x] = s; } }
    for (int x = 0; x < 8; x++) for (int y = 0; y < 8; y++) { float s = 128.5f; for (int v = 0; v < 8; v++) s += m[v * 8 + x] * t[y][v]; o[y * st + x] = s < 0 ? 0 : s > 255 ? 255 : (u8)s; }
}
// Restituisce i pixel R, G, B oppure 0 se il file non si capisce.
u8 *jpg_read(const u8 *p, u32 n, int *W, int *H) {
    const u8 *e = p + n; u16 (*q)[64] = xalloc(4 * 128); Hf *h = xalloc(8 * sizeof(Hf)); Cp c[3] = { 0 }; int nc = 0, w = 0, ht = 0, prog = 0, ri = 0, hm = 1, vm = 1, adobe = -1, seen = 0; u8 *out = 0; p += 2;
    while (p + 4 <= e) {
        if (*p != 0xFF) { p++; continue; }
        int m = p[1]; if (m == 0xFF) { p++; continue; } if (!m || (m >= 0xD0 && m <= 0xD8) || m == 1) { p += 2; continue; } if (m == 0xD9) break;
        int l = p[2] << 8 | p[3]; const u8 *s = p + 4, *z = p + 2 + l; if (l < 2 || z > e) break; p = z;
        if (m == 0xDB) while (s < z) { int t = *s++, wd = t >> 4 ? 2 : 1; if ((t & 15) > 3 || s + 64 * wd > z) goto end; for (int i = 0; i < 64; i++, s += wd) q[t & 3][zz[i]] = wd == 2 ? s[0] << 8 | s[1] : s[0]; }
        else if (m == 0xC4) while (s + 17 <= z) { int t = *s++; if ((t & 15) > 3 || t >> 4 > 1) goto end; Hf *k = h + (t >> 4) * 4 + (t & 3); int tot = 0, cd = 0; for (int i = 1; i <= 16; i++) { k->n[i] = s[i - 1]; k->at[i] = tot; k->lo[i] = cd; cd += k->n[i]; k->hi[i] = cd - 1; cd <<= 1; tot += k->n[i]; } s += 16; if (tot > 256 || s + tot > z) goto end; memcpy(k->v, s, tot); s += tot; }
        else if (m == 0xDD && z - s >= 2) ri = s[0] << 8 | s[1];
        else if (m == 0xEE && z - s >= 12 && !memcmp(s, "Adobe", 5)) adobe = s[11];
        else if (m >= 0xC0 && m <= 0xCF && m != 0xC8 && m != 0xCC) {
            if (m > 0xC2 || nc || z - s < 6 || s[0] != 8) goto end; prog = m == 0xC2; ht = s[1] << 8 | s[2]; w = s[3] << 8 | s[4]; nc = s[5]; if ((nc != 1 && nc != 3) || !w || !ht || (u64)w * ht > 1 << 27 || z - s < 6 + nc * 3) { nc = 0; goto end; }
            for (int i = 0; i < nc; i++) { const u8 *k = s + 6 + i * 3; c[i].id = k[0]; c[i].h = k[1] >> 4; c[i].v = k[1] & 15; c[i].q = k[2] & 3; if (nc == 1) c[i].h = c[i].v = 1; if (c[i].h < 1 || c[i].h > 4 || c[i].v < 1 || c[i].v > 4) { nc = 0; goto end; } hm = MAXI(hm, c[i].h); vm = MAXI(vm, c[i].v); }
            int mx = (w + 8 * hm - 1) / (8 * hm), my = (ht + 8 * vm - 1) / (8 * vm); for (int i = 0; i < nc; i++) { c[i].w = mx * c[i].h; c[i].hh = my * c[i].v; c[i].c = xalloc((SIZE_T)c[i].w * c[i].hh * 128); if (!c[i].c) goto end; }
        } else if (m == 0xDA) {
            if (!nc || z - s < 4) goto end; int k = *s++; if (k < 1 || k > nc || z - s < k * 2 + 3) goto end; Cp *u[3]; for (int i = 0; i < k; i++, s += 2) { u[i] = 0; for (int j = 0; j < nc; j++) if (c[j].id == s[0]) u[i] = c + j; if (!u[i]) goto end; u[i]->dc = s[1] >> 4 & 3; u[i]->ac = s[1] & 3; u[i]->pred = 0; }
            int ss = s[0], se = s[1], ah = s[2] >> 4, al = s[2] & 15; if (ss > 63 || se > 63 || al > 13) goto end; Bs b = { z, e }; int one = k == 1, bx, by; if (one) { bx = (((w * u[0]->h + hm - 1) / hm) + 7) / 8; by = (((ht * u[0]->v + vm - 1) / vm) + 7) / 8; } else { bx = c[0].w / c[0].h; by = c[0].hh / c[0].v; }
            for (int i = 0, tot = bx * by; i < tot; i++) {
                if (ri && i && i % ri == 0) { b.nb = 0; b.eob = 0; while (b.p + 1 < e && !(b.p[0] == 0xFF && b.p[1] >= 0xD0 && b.p[1] <= 0xD7)) { if (b.p[0] == 0xFF && b.p[1] && b.p[1] != 0xFF) break; b.p++; } if (b.p + 1 < e && b.p[1] >= 0xD0 && b.p[1] <= 0xD7) b.p += 2; for (int j = 0; j < k; j++) u[j]->pred = 0; b.bad = 0; }
                if (b.bad) { if (!ri) break; continue; }
                int X = i % bx, Y = i / bx;
                if (one) block(&b, u[0]->c + (SIZE_T)(Y * u[0]->w + X) * 64, u[0], h + u[0]->dc, h + 4 + u[0]->ac, ss, se, ah, al, prog);
                else for (int j = 0; j < k; j++) for (int v = 0; v < u[j]->v; v++) for (int g = 0; g < u[j]->h; g++) block(&b, u[j]->c + (SIZE_T)((Y * u[j]->v + v) * u[j]->w + X * u[j]->h + g) * 64, u[j], h + u[j]->dc, h + 4 + u[j]->ac, ss, se, ah, al, prog);
            }
            seen = 1; p = b.p;
        }
    }
end:
    if (seen) {
        u8 *pl[3] = { 0 }; for (int i = 0; i < nc; i++) { int st = c[i].w * 8; pl[i] = xmalloc((SIZE_T)st * c[i].hh * 8); for (int y = 0; y < c[i].hh; y++) for (int x = 0; x < c[i].w; x++) idct(c[i].c + (SIZE_T)(y * c[i].w + x) * 64, q[c[i].q], pl[i] + (SIZE_T)y * 8 * st + x * 8, st); }
        out = xmalloc((SIZE_T)w * ht * 3); for (int y = 0; y < ht; y++) for (int x = 0; x < w; x++) {
            int v[3]; for (int i = 0; i < nc; i++) { // i colori ridotti si allargano sfumando
                int st = c[i].w * 8; if (c[i].h == hm && c[i].v == vm) { v[i] = pl[i][(SIZE_T)y * st + x]; continue; }
                int X = ((2 * x + 1) * c[i].h * 128 / hm) - 128, Y = ((2 * y + 1) * c[i].v * 128 / vm) - 128; if (X < 0) X = 0; if (Y < 0) Y = 0; int a = X >> 8, d = Y >> 8, fx = X & 255, fy = Y & 255, a1 = MINI(a + 1, (w * c[i].h - 1) / hm), d1 = MINI(d + 1, (ht * c[i].v - 1) / vm); a1 = MAXI(a, a1); d1 = MAXI(d, d1); const u8 *r = pl[i] + (SIZE_T)d * st, *t = pl[i] + (SIZE_T)d1 * st;
                v[i] = ((r[a] * (256 - fx) + r[a1] * fx) * (256 - fy) + (t[a] * (256 - fx) + t[a1] * fx) * fy + 32768) >> 16; }
            u8 *o = out + ((SIZE_T)y * w + x) * 3; if (nc == 1) o[0] = o[1] = o[2] = v[0]; else if (!adobe) { o[0] = v[0]; o[1] = v[1]; o[2] = v[2]; } else { int Y = v[0] * 65536 + 32768, b = v[1] - 128, r = v[2] - 128, k[3] = { (Y + 91881 * r) >> 16, (Y - 22554 * b - 46802 * r) >> 16, (Y + 116130 * b) >> 16 }; for (int i = 0; i < 3; i++) o[i] = k[i] < 0 ? 0 : k[i] > 255 ? 255 : k[i]; }
        }
        for (int i = 0; i < nc; i++) xfree(pl[i]); *W = w; *H = ht;
    }
    for (int i = 0; i < 3; i++) xfree(c[i].c); xfree(q); xfree(h); return out;
}
