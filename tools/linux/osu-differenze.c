// Differenze PA19 di Microsoft (dentro gli aggiornamenti .msp): dal file vecchio e dalla differenza rifa' il file nuovo.
// La compressione e' LZX DELTA, descritta da Microsoft in [MS-PATCH]; ogni file rifatto si controlla con la sua somma.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
typedef uint8_t u8; typedef uint16_t u16; typedef uint32_t u32; typedef int64_t i64;
static u32 crct[256];
static u32 crc(const u8 *p, size_t n) { if (!crct[1]) for (u32 i = 0; i < 256; i++) { u32 c = i; for (int k = 0; k < 8; k++) c = c >> 1 ^ (c & 1 ? 0xEDB88320u : 0); crct[i] = c; } u32 c = ~0u; while (n--) c = crct[(c ^ *p++) & 255] ^ c >> 8; return ~c; }
// ---- bit: parole da 16, dal bit piu' alto ----
typedef struct { const u8 *p, *e; u32 b; int n, bad; } Bits;
static void fill(Bits *s) { while (s->n <= 16) { u32 w = 0; if (s->e - s->p >= 2) { w = s->p[0] | s->p[1] << 8; s->p += 2; } else if (++s->bad > 4) w = 0; s->b |= w << (16 - s->n); s->n += 16; } }
static u32 peek(Bits *s, int n) { fill(s); return s->b >> (32 - n); }
static void drop(Bits *s, int n) { s->b <<= n; s->n -= n; }
static u32 bits(Bits *s, int n) { u32 r = 0; if (n > 16) { r = bits(s, n - 16) << 16; n = 16; } if (!n) return r; r |= peek(s, n); drop(s, n); return r; }
// ---- alberi di Huffman, al massimo 16 bit ----
typedef struct { u8 *len; int n; u16 first[18], count[18], base[18]; u16 *sym; u16 fast[1024]; } Tree;
static int build(Tree *t) {
    memset(t->count, 0, sizeof t->count); for (int i = 0; i < t->n; i++) t->count[t->len[i]]++; t->count[0] = 0; u32 code = 0, at = 0; u16 pos[18];
    for (int l = 1; l <= 16; l++) { code <<= 1; t->first[l] = (u16)code; t->base[l] = pos[l] = (u16)at; code += t->count[l]; at += t->count[l]; if (code > 1u << l) return 0; }
    for (int i = 0; i < t->n; i++) if (t->len[i]) t->sym[pos[t->len[i]]++] = (u16)i;
    memset(t->fast, 0xFF, sizeof t->fast); for (int l = 1; l <= 10; l++) for (int i = 0; i < t->count[l]; i++) { u32 c = (t->first[l] + i) << (10 - l); for (u32 k = 0; k < 1u << (10 - l); k++) t->fast[c + k] = (u16)(t->sym[t->base[l] + i]); }
    return 1;
}
static int sym(Bits *s, Tree *t) {
    u32 v = peek(s, 16); u16 f = t->fast[v >> 6]; if (f != 0xFFFF) { drop(s, t->len[f]); return f; }
    for (int l = 1; l <= 16; l++) { u32 c = v >> (16 - l); if (c - t->first[l] < t->count[l] && c >= t->first[l]) { drop(s, l); return t->sym[t->base[l] + c - t->first[l]]; } } s->bad = 99; return 0;
}
static int lens(Bits *s, u8 *l, int a, int b) {
    static u8 pl[20]; static u16 ps[20]; static Tree p; p.len = pl; p.sym = ps; p.n = 20; for (int i = 0; i < 20; i++) pl[i] = (u8)bits(s, 4); if (!build(&p)) return 0;
    while (a < b) { int z = sym(s, &p), n = 1, v; if (s->bad > 4) return 0; if (z == 17) { n = bits(s, 4) + 4; v = 0; } else if (z == 18) { n = bits(s, 5) + 20; v = 0; } else if (z == 19) { n = bits(s, 1) + 4; z = sym(s, &p); if (z > 16) return 0; v = (l[a] + 17 - z) % 17; } else v = (l[a] + 17 - z) % 17; while (n-- && a < b) l[a++] = (u8)v; }
    return 1;
}
// buf: prima il file vecchio (old byte), poi si scrive il nuovo
static int lzxd(const u8 *in, size_t zn, u8 *buf, size_t old, size_t out, int win) {
    static const u16 slots[] = { 34, 36, 38, 42, 50, 66, 98, 162, 290, 546, 1058 }; int ns = slots[win - 17];
    static u8 ml[256 + 8 * 1058], ll[249], al[8]; static u16 ms[256 + 8 * 1058], ls[249], as[8]; static Tree M, L, A; memset(ml, 0, sizeof ml); memset(ll, 0, sizeof ll);
    M.len = ml; M.sym = ms; M.n = 256 + 8 * ns; L.len = ll; L.sym = ls; L.n = 249; A.len = al; A.sym = as; A.n = 8;
    static u32 base[1059]; static u8 ext[1059]; for (int i = 0, j = 0, b = 0; i < ns; i++) { ext[i] = (u8)j; base[i] = b; b += 1 << j; if (i >= 2 && i & 1 && j < 17) j++; if (i == 1) j = 0; if (i == 3) j = 1; }
    base[0] = 0; ext[0] = 0; for (int i = 1; i < ns; i++) { ext[i] = (u8)(i < 4 ? 0 : i / 2 - 1 > 17 ? 17 : i / 2 - 1); base[i] = base[i - 1] + (1u << ext[i - 1]); }
    u32 R[3] = { 1, 1, 1 }; const u8 *e = in + zn; u8 *w = buf + old, *we = w + out, *w0 = w; int type = 0, first = 1, raw = 0; u32 left = 0, e8 = 0;
    while (w < we) {
        if (e - in < 2) return -1; u32 cs = in[0] | in[1] << 8; in += 2; if ((size_t)(e - in) < cs) return -2;
        Bits s = { in, in + cs, 0, 0, 0 }; in += cs; if (first) { if (bits(&s, 1)) e8 = bits(&s, 32); first = 0; }
        u8 *ce = we - w > 32768 ? w + 32768 : we;
        while (w < ce) {
            if (!left) {
                type = bits(&s, 3); left = bits(&s, 24); raw = (int)left; if (!left) return -3;
                if (type == 2) { for (int i = 0; i < 8; i++) al[i] = (u8)bits(&s, 3); if (!build(&A)) return -4; }
                if (type == 1 || type == 2) { if (!lens(&s, ml, 0, 256) || !lens(&s, ml, 256, M.n) || !build(&M) || !lens(&s, ll, 0, 249) || !build(&L)) return -5; }
                else if (type == 3) { if (s.n >= 16) { s.p -= 2 * (s.n / 16); if (!(s.n % 16)) s.p += 2; } else if (!s.n) s.p += 2; s.b = 0; s.n = 0; if (s.e - s.p < 12) return -6; for (int i = 0; i < 3; i++, s.p += 4) R[i] = s.p[0] | s.p[1] << 8 | s.p[2] << 16 | (u32)s.p[3] << 24; }
                else return -7;
            }
            if (type == 3) { size_t n = ce - w; if (n > left) n = left; if ((size_t)(s.e - s.p) < n) return -8; memcpy(w, s.p, n); s.p += n; w += n; left -= n; if (!left && raw & 1) s.p++; continue; }
            int z = sym(&s, &M); if (s.bad > 4) return -9; if (z < 256) { *w++ = (u8)z; left--; continue; }
            z -= 256; u32 len = z & 7, sl = z >> 3, off; if (len == 7) len += sym(&s, &L); len += 2;
            if (sl < 3) { off = R[sl]; R[sl] = R[0]; R[0] = off; } else { int x = ext[sl]; off = base[sl] - 2; if (type == 2 && x >= 3) { off += bits(&s, x - 3) << 3; off += sym(&s, &A); } else off += bits(&s, x); R[2] = R[1]; R[1] = R[0]; R[0] = off; }
            if (len == 257) { if (!bits(&s, 1)) len += bits(&s, 8); else if (!bits(&s, 1)) len += bits(&s, 10) + 256; else if (!bits(&s, 1)) len += bits(&s, 12) + 256 + 1024; else len += bits(&s, 15); }
            if (off > (size_t)(w - buf) || len > left || len > (size_t)(we - w)) return -10; for (u32 i = 0; i < len; i++, w++) *w = w[-(i64)off]; left -= len;
        }
    }
    // Le chiamate (E8) si rimettono a posto alla fine: le ripetizioni guardano i dati ancora trasformati.
    if (e8) for (size_t c = 0; c < out; c += 32768) { size_t n = out - c < 32768 ? out - c : 32768; if (n > 10) for (size_t q = c; q < c + n - 10; q++) if (w0[q] == 0xE8) { i64 cur = q; int32_t a; memcpy(&a, w0 + q + 1, 4); if (a >= -cur && a < (i64)e8) { a = a >= 0 ? a - (int32_t)cur : a + (int32_t)e8; memcpy(w0 + q + 1, &a, 4); } q += 4; } }
    return 0;
}
static u8 *slurp(const char *f, size_t *n) { FILE *h = fopen(f, "rb"); if (!h) return 0; fseek(h, 0, 2); *n = ftell(h); rewind(h); u8 *b = malloc(*n + 1); if (fread(b, 1, *n, h) != *n) exit(1); fclose(h); return b; }
static u32 uv(const u8 **p) { u32 v = 0; int s = 0; u8 c; do { c = *(*p)++; v |= (u32)(c & 127) << s; s += 7; } while (!(c & 128) && s < 35); return v; }
static i64 sv(const u8 **p) { u8 c = *(*p)++; i64 v = c & 63; int s = 6, neg = c & 64; while (!(c & 128) && s < 40) { c = *(*p)++; v |= (i64)(c & 127) << s; s += 7; } return neg ? -v : v; }
#define U32(p) ((p)[0] | (p)[1] << 8 | (p)[2] << 16 | (u32)(p)[3] << 24)
// ---- programmi e risorse di Windows: prima della differenza Microsoft ritocca il file vecchio ----
typedef struct { u32 da, a; } Salto; // dal punto `da` in poi gli indirizzi si spostano di a - da
static Salto *salti; static int nsalti;
static u32 sposta(u32 r) { int k = -1; for (int i = 0; i < nsalti && salti[i].da <= r; i++) k = i; return k < 0 ? r : r + salti[k].a - salti[k].da; }
static u32 rd(const u8 *p) { return U32(p); } static void wr(u8 *p, u32 v) { p[0] = v; p[1] = v >> 8; p[2] = v >> 16; p[3] = v >> 24; }
static u8 *R; static size_t rmax; static u32 rva; static int giri; // la sezione delle risorse
static void risorse(u32 x, u32 v0, int giu) {
    if (giu > 8 || x + 16 > rmax || ++giri > 100000) return; int n = (R[x + 12] | R[x + 13] << 8) + (R[x + 14] | R[x + 15] << 8);
    for (int k = 0; k < n; k++) {
        size_t y = x + 16 + 8 * (size_t)k; if (y + 8 > rmax) return; u32 nome = rd(R + y), q = rd(R + y + 4), o = q & 0x7FFFFFFF;
        if (q >> 31) risorse(o, v0, giu + 1); else if ((size_t)o + 4 <= rmax) wr(R + o, sposta(rd(R + o)));
        if (nome >> 31) wr(R + y, (sposta(rva + (nome & 0x7FFFFFFF)) - v0) | 1u << 31); wr(R + y + 4, (q & 1u << 31) | ((sposta(rva + o) - v0) & 0x7FFFFFFF));
    }
}
static u32 pe(const u8 *b, size_t n) { if (n < 512 || b[0] != 'M' || b[1] != 'Z') return 0; u32 e = rd(b + 60); return e < 64 || e > n - 400 || memcmp(b + e, "PE\0", 4) ? 0 : e; }
static void somma(u8 *b, size_t n, u32 o) { wr(b + o, 0); u32 s = 0; for (size_t i = 0; i + 1 < n; i += 2) { s += b[i] | b[i + 1] << 8; s = (s & 0xFFFF) + (s >> 16); } if (n & 1) { s += b[n - 1]; s = (s & 0xFFFF) + (s >> 16); } wr(b + o, s + (u32)n); }
// osu-differenze <file vecchio> <differenza> <file nuovo>: esce con 0 solo se il file rifatto ha la somma giusta.
// Non sa rifare i programmi a 32 bit che la differenza sposta (codice da ritoccare): esce con 1.
int main(int c, char **v) {
    if (c != 4) return 2; size_t on = 0, pn; u8 *o = slurp(v[1], &on), *d = slurp(v[2], &pn); if (!o || !d || pn < 40 || memcmp(d, "PA19", 4)) return 2;
    const u8 *p = d + 4, *e = d + pn - 24; u32 fl = U32(p), cosa = 0, data, base = 0; p += 4; if (fl >> 31) { cosa = U32(p); p += 4; } data = U32(p); p += 4;
    if (!(fl & 0x00040000)) { base = (p[0] | p[1] << 8) << 16; p += 2; data -= (u32)sv(&p); }
    u32 nn = uv(&p), nc = U32(p); p += 4; int k = *p++; if (nn > 1u << 30) return 2;
    for (int i = 0; i < k && p < e; i++) {
        i64 os = (i64)nn + sv(&p); u32 oc = U32(p); p += 4; int n = *p++; while (n-- && p < e) sv(&p), uv(&p); n = *p++; while (n-- && p < e) sv(&p), sv(&p), uv(&p); if (p >= e) return 2;
        u32 ns = uv(&p); if (ns > 1u << 20) return 2; salti = malloc((ns + 1) * sizeof *salti); nsalti = 0; u32 a = 0, b2 = 0; while (nsalti < (int)ns && p < e) { a += uv(&p); b2 += (u32)sv(&p); salti[nsalti++] = (Salto) { a, b2 }; } if (nsalti < (int)ns) return 2;
        u32 z = uv(&p); if (z > (size_t)(d + pn - p)) return 2;
        if (on == (size_t)os) {
            u32 h = pe(o, on); int uso = crc(o, on) == oc;
            if (!uso && h && !(fl & 0x00040000)) { wr(o + h + 8, data); wr(o + h + 24 + 28, base); if (!(fl & 0x00200000) && rd(o + h + 24 + 64)) somma(o, on, h + 24 + 64); uso = crc(o, on) == oc; }
            if (!uso) return 4;
            if (nsalti && h && !(cosa & 0x20) && (o[h + 24] | o[h + 25] << 8) == 0x10B && (rva = rd(o + h + 24 + 112))) {
                int m = o[h + 6] | o[h + 7] << 8; u8 *q = o + h + 24 + (o[h + 20] | o[h + 21] << 8); for (; m-- && q + 40 <= o + on; q += 40) { u32 va = rd(q + 12), rs = rd(q + 16), ro = rd(q + 20); if (rva >= va && rva - va < rs && ro <= on && rs <= on - ro) { R = o + ro + (rva - va); rmax = rs - (rva - va); risorse(0, sposta(rva), 0); break; } }
            }
            // Del file vecchio conta al massimo l'inizio, quanto e' grande la finestra.
            size_t lim = on > 1 << 25 ? 1 << 25 : on; u8 *b = malloc(lim + nn + 16); if (!b) return 2; memcpy(b, o, lim); int w0 = 17; while (w0 < 25 && (size_t)1 << w0 < lim + nn) w0++;
            for (int t = 0; t < 9; t++) { int w = w0 - t < 17 ? 17 + t : w0 - t; if (lzxd(p, z, b, lim, nn, w) == 0 && crc(b + lim, nn) == nc) { FILE *f = fopen(v[3], "wb"); if (!f || fwrite(b + lim, 1, nn, f) != nn || fclose(f)) return 3; return 0; } }
            return 1;
        }
        p += z;
    }
    return 4; // il file vecchio non e' quello giusto
}
