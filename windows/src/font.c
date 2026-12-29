// Caratteri TrueType: lettura dei file, disegno con sfumature dei bordi, scelta della famiglia.
#include "gui.h"
#pragma GCC optimize("O3")
struct Face { const char *file; u8 *d; u32 n, dir; u8 *cff; u32 cs, gs, fda, fds, priv, npriv; WCHAR nome[33]; int via; struct Face *next; u8 *glyf, *loca, *hmtx, *cmap; int upm, asc, desc, gap, nh, ng, lf, cfmt; int serif, mono, bold, ital, bad; u16 avg; u8 pan[10]; int wasc, wdesc; };
static u32 b16(const u8 *p) { return p[0] << 8 | p[1]; } static int s16(const u8 *p) { return (short)b16(p); } static u32 b32(const u8 *p) { return (u32)b16(p) << 16 | b16(p + 2); }
static Face faces[] = {
#define F4(n, s, m) { n "-Regular.ttf", .serif = s, .mono = m }, { n "-Bold.ttf", .serif = s, .mono = m, .bold = 1 }, { n "-Italic.ttf", .serif = s, .mono = m, .ital = 1 }, { n "-BoldItalic.ttf", .serif = s, .mono = m, .bold = 1, .ital = 1 }
    F4("liberation/LiberationSans", 0, 0), F4("liberation/LiberationSerif", 1, 0), F4("liberation/LiberationMono", 0, 1), F4("inter/Inter", 0, 0), { "dejavu/DejaVuSans.ttf" } };
static u8 *slurpu(const char *p, u32 *n) { int f = sys3(S_OPEN, P(p), 0, 0); if (f < 0) return 0; KStat st; if (sys2(S_FSTAT, f, P(&st)) < 0) { sys1(S_CLOSE, f); return 0; } i64 a = sc(S_MMAP, 0, st.size, 1, 2 | (RVA64 ? 0 : 0x40), f, 0); if (a < 0 && a > -4096) { u8 *b = xmalloc(st.size); i64 k = sys3(S_READ, f, P(b), st.size); sys1(S_CLOSE, f); *n = k; return k > 0 ? b : 0; } sys1(S_CLOSE, f); *n = st.size; return (u8 *)(uintptr_t)a; }
static int cff_apri(Face *f, u32 n);
static int face_leggi(Face *f) { // le tabelle del file, gia' in memoria
    u8 *d = f->d, *t0 = d + f->dir; if (f->n < f->dir + 12) return 0; int nt = b16(t0 + 4); u8 *hd = 0, *hh = 0, *os = 0, *mx = 0, *cm = 0, *cf = 0; u32 nc = 0; if (f->n < f->dir + 12 + nt * 16) return 0;
    for (int i = 0; i < nt; i++) { u8 *t = t0 + 12 + i * 16; u32 o = b32(t + 8), l = b32(t + 12); if (o > f->n || l > f->n - o) continue; u8 *q = d + o; switch (b32(t)) { case 0x68656164: hd = q; break; case 0x68686561: hh = q; break; case 0x4F532F32: os = q; break; case 0x6D617870: mx = q; break; case 0x636D6170: cm = q; break; case 0x676C7966: f->glyf = q; break; case 0x6C6F6361: f->loca = q; break; case 0x686D7478: f->hmtx = q; break; case 0x43464620: cf = q; nc = l; break; } }
    if (!hd || !hh || !mx || !f->hmtx || (!cf && (!f->glyf || !f->loca))) return 0; f->upm = b16(hd + 18); if (!f->upm) return 0; f->lf = b16(hd + 50); f->asc = s16(hh + 4); f->desc = -s16(hh + 6); f->gap = s16(hh + 8); f->nh = b16(hh + 34); f->ng = b16(mx + 4); if (!f->nh) return 0;
    if (os) { f->avg = b16(os + 2); memcpy(f->pan, os + 32, 10); f->wasc = b16(os + 74); f->wdesc = b16(os + 76); } if (!os || f->wasc + f->wdesc <= 0) { f->wasc = f->asc; f->wdesc = f->desc; } if (f->wasc + f->wdesc <= 0) f->wasc = f->upm;
    if (cm) { int n = b16(cm + 2); u8 *best = 0; for (int i = 0; i < n; i++) { u8 *q = cm + b32(cm + 8 + i * 8); int fm = b16(q), pl = b16(cm + 4 + i * 8); if (fm == 12) { best = q; f->cfmt = 12; break; } if (fm == 4 && (pl == 3 || !best)) { best = q; f->cfmt = 4; } } f->cmap = best; }
    if (cf) { f->cff = cf; if (!cff_apri(f, nc)) return 0; } return 1;
}
static int face_load(Face *f) {
    if (f->d) return 1; if (f->bad) return 0; char p[300]; char *b = uenv("OSU_FONT"); sfA(p, 300, "%s/%s", b ? b : "/usr/share/fonts/truetype", f->file); u8 *d = slurpu(p, &f->n); if (!d) { f->bad = 1; return 0; }
    f->d = d; if (face_leggi(f) && f->cmap) return 1; f->d = 0; f->bad = 1; return 0;
}
static int gidx(Face *f, u32 c) {
    u8 *m = f->cmap; if (!m) return 0; if (f->cfmt == 12) { u32 n = b32(m + 12); for (u32 lo = 0, hi = n; lo < hi;) { u32 k = (lo + hi) / 2; u8 *g = m + 16 + k * 12; if (c < b32(g)) hi = k; else if (c > b32(g + 4)) lo = k + 1; else return b32(g + 8) + c - b32(g); } return 0; }
    if (c > 0xFFFF) return 0; int n = b16(m + 6) / 2; u8 *e = m + 14, *s = e + n * 2 + 2, *d = s + n * 2, *r = d + n * 2; for (int i = 0; i < n; i++) if (c <= b16(e + i * 2)) { u32 st = b16(s + i * 2); if (c < st) return 0; u32 ro = b16(r + i * 2); if (!ro) return (c + b16(d + i * 2)) & 0xFFFF; int g = b16(r + i * 2 + ro + (c - st) * 2); return g ? (g + b16(d + i * 2)) & 0xFFFF : 0; } return 0;
}
// Copertura per area: ogni segmento aggiunge area e altezza alle celle che attraversa.
typedef struct { int w, h; float *a; float ox, oy; void (*fn)(void *, const float *, int); void *x; } Ras; // con fn: niente disegno, i tratti vanno a chi li chiede (4 numeri: retta, 6: curva)
static void line(Ras *r, float x0, float y0, float x1, float y1) {
    if (r->fn) { float v[4] = { x0, y0, x1, y1 }; r->fn(r->x, v, 4); return; }
    if (y0 == y1) return; float dir = 1; if (y0 > y1) { float t = x0; x0 = x1; x1 = t; t = y0; y0 = y1; y1 = t; dir = -1; } if (y1 <= 0 || y0 >= r->h) return; float dx = (x1 - x0) / (y1 - y0); if (y0 < 0) { x0 -= y0 * dx; y0 = 0; } if (y1 > r->h) y1 = r->h; float x = x0;
    for (int y = (int)y0; y < r->h && y < y1; y++) { float *l = r->a + y * r->w; float ya = y0 > y ? y0 : y, yb = y1 < y + 1 ? y1 : y + 1, dy = yb - ya; if (dy <= 0) continue; float xn = x + dx * dy, d = dy * dir, xa = x < xn ? x : xn, xb = x < xn ? xn : x; x = xn; if (xa < 0) xa = 0; if (xb < 0) xb = 0; if (xa > r->w - 2) xa = r->w - 2; if (xb > r->w - 2) xb = r->w - 2; int i0 = (int)xa, i1 = (int)xb; if (i1 == i0) { float m = 1 - ((xa - i0) + (xb - i0)) / 2; l[i0] += d * m; l[i0 + 1] += d * (1 - m); } else { float s = 1 / (xb - xa), f0 = 1 - (xa - i0), a0 = s * f0 * f0 / 2, f1 = xb - i1, am = s * f1 * f1 / 2; l[i0] += d * a0; if (i1 == i0 + 1) { l[i1] += d * (1 - a0 - am); l[i1 + 1] += d * am; } else { float a1 = s * (1.5f - (xa - i0)); l[i0 + 1] += d * (a1 - a0); for (int k = i0 + 2; k < i1; k++) l[k] += d * s; float a2 = a1 + (i1 - i0 - 2) * s; l[i1] += d * (1 - a2 - am); l[i1 + 1] += d * am; } } }
}
static void quad(Ras *r, float x0, float y0, float x1, float y1, float x2, float y2) { if (r->fn) { float v[6] = { x0, y0, x1, y1, x2, y2 }; r->fn(r->x, v, 6); return; } float dx = x0 - 2 * x1 + x2, dy = y0 - 2 * y1 + y2, dd = dx * dx + dy * dy; int n = 1; while (n < 12 && dd > 0.15f * n * n * n * n) n++; float px = x0, py = y0; for (int i = 1; i <= n; i++) { float t = (float)i / n, u = 1 - t, x = u * u * x0 + 2 * u * t * x1 + t * t * x2, y = u * u * y0 + 2 * u * t * y1 + t * t * y2; line(r, px, py, x, y); px = x; py = y; } }
static u8 *gdat(Face *f, int g, u32 *n) { if (g >= f->ng) { *n = 0; return 0; } u32 a = f->lf ? b32(f->loca + g * 4) : b16(f->loca + g * 2) * 2, b = f->lf ? b32(f->loca + g * 4 + 4) : b16(f->loca + g * 2 + 2) * 2; *n = b - a; return f->glyf + a; }
typedef struct { float a, b, c, d, e, f; } M6;
// ---- caratteri OpenType con contorni CFF (.otf): i segni sono piccoli programmi ----
static u32 ix_n(Face *f, u32 o) { return o ? b16(f->cff + o) : 0; }
static u32 ix_off(Face *f, u32 o, u32 i) { u8 *p = f->cff + o; int z = p[2]; u32 v = 0; p += 3 + i * z; while (z--) v = v << 8 | *p++; return v; }
static u32 ix_base(Face *f, u32 o) { return o + 3 + (ix_n(f, o) + 1) * f->cff[o + 2] - 1; }
static u32 ix_fine(Face *f, u32 o) { u32 n = ix_n(f, o); return n ? ix_base(f, o) + ix_off(f, o, n) : o + 2; }
static u8 *ix_da(Face *f, u32 o, u32 i, u32 *n) { if (i >= ix_n(f, o)) { *n = 0; return 0; } u32 a = ix_off(f, o, i), b = ix_off(f, o, i + 1); *n = b - a; return f->cff + ix_base(f, o) + a; }
static int diz(const u8 *p, u32 n, int op, i64 *v) { // valori interi di una voce del dizionario
    const u8 *e = p + n; int k = 0; i64 t[48]; while (p < e) { int b = *p++; if (b <= 21) { if (b == 12 && p < e) b = 1200 + *p++; if (b == op) { for (int i = 0; i < k && i < 2; i++) v[i] = t[i]; return k; } k = 0; } else if (k >= 48) return 0; else if (b == 28) { t[k++] = s16(p); p += 2; } else if (b == 29) { t[k++] = (int)b32(p); p += 4; } else if (b == 30) { while (p < e && (*p & 15) != 15) p++; p++; t[k++] = 0; } else if (b <= 246) t[k++] = b - 139; else if (b <= 250) t[k++] = (b - 247) * 256 + *p++ + 108; else if (b <= 254) t[k++] = -(b - 251) * 256 - *p++ - 108; } return 0;
}
static int cff_apri(Face *f, u32 n) {
    u32 o = f->cff[2]; o = ix_fine(f, o); u32 l; u8 *t = ix_da(f, o, 0, &l); if (!t) return 0; o = ix_fine(f, ix_fine(f, o)); f->gs = o; i64 v[2] = { 0, 0 }; if (!diz(t, l, 17, v) || v[0] <= 0 || v[0] >= n) return 0; f->cs = v[0];
    if (diz(t, l, 18, v) == 2 && v[1] + v[0] <= n) { f->npriv = v[0]; f->priv = v[1]; } if (diz(t, l, 1236, v)) f->fda = v[0]; if (diz(t, l, 1237, v)) f->fds = v[0]; return 1;
}
static u32 cff_subr(Face *f, u32 g) { // le sottoparti che usa il segno g
    u32 pr = f->priv, n = f->npriv; i64 v[2]; if (f->fda) { u8 *p = f->cff + f->fds; u32 k = 0; if (*p == 0) k = p[1 + g]; else if (*p == 3) { int r = b16(p + 1); for (int i = 0; i < r; i++) if (g >= b16(p + 3 + i * 3) && g < b16(p + 6 + i * 3)) { k = p[5 + i * 3]; break; } } u32 l; u8 *t = ix_da(f, f->fda, k, &l); if (!t || diz(t, l, 18, v) != 2) return 0; n = v[0]; pr = v[1]; }
    return pr && diz(f->cff + pr, n, 19, v) ? pr + v[0] : 0;
}
typedef struct { Face *f; M6 m; Ras *r; float *bb; float x, y, X, Y, sx, sy, s[52]; int n, aperto, segni, largh, fine; u32 ls; float tr[32]; } T2;
static void t2_pt(T2 *t, float x, float y, float *X, float *Y) { *X = t->m.a * x + t->m.c * y + t->m.e; *Y = t->m.b * x + t->m.d * y + t->m.f; if (*X < t->bb[0]) t->bb[0] = *X; if (*Y < t->bb[1]) t->bb[1] = *Y; if (*X > t->bb[2]) t->bb[2] = *X; if (*Y > t->bb[3]) t->bb[3] = *Y; if (t->r) { *X -= t->r->ox; *Y -= t->r->oy; } }
static void t2_chiudi(T2 *t) { if (t->aperto && t->r) line(t->r, t->X, t->Y, t->sx, t->sy); t->aperto = 0; }
static void t2_vai(T2 *t, float dx, float dy) { t2_chiudi(t); t->x += dx; t->y += dy; t2_pt(t, t->x, t->y, &t->X, &t->Y); t->sx = t->X; t->sy = t->Y; t->aperto = 1; }
static void t2_retta(T2 *t, float dx, float dy) { float X, Y; t->x += dx; t->y += dy; t2_pt(t, t->x, t->y, &X, &Y); if (t->r) line(t->r, t->X, t->Y, X, Y); t->X = X; t->Y = Y; }
static void t2_curva(T2 *t, float a, float b, float c, float d, float e, float g) {
    float x1, y1, x2, y2, x3, y3; t2_pt(t, t->x += a, t->y += b, &x1, &y1); t2_pt(t, t->x += c, t->y += d, &x2, &y2); t2_pt(t, t->x += e, t->y += g, &x3, &y3); if (!t->r) { t->X = x3; t->Y = y3; return; }
    float x0 = t->X, y0 = t->Y, px = x0, py = y0, l = (x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0) + (x3 - x2) * (x3 - x2) + (y3 - y2) * (y3 - y2); int n = l < 4 ? 4 : l < 64 ? 8 : 16; for (int i = 1; i <= n; i++) { float k = (float)i / n, u = 1 - k, x = u * u * u * x0 + 3 * u * u * k * x1 + 3 * u * k * k * x2 + k * k * k * x3, y = u * u * u * y0 + 3 * u * u * k * y1 + 3 * u * k * k * y2 + k * k * k * y3; line(t->r, px, py, x, y); px = x; py = y; } t->X = x3; t->Y = y3;
}
static void t2_largh(T2 *t, int att) { if (!t->largh) { t->largh = 1; if (t->n > att) { t->n--; memmove(t->s, t->s + 1, t->n * 4); } } } // il primo numero in piu' e' la larghezza
static void t2_fai(T2 *t, u8 *p, u32 n, int prof) {
    u8 *e = p + n; float *s = t->s; if (prof > 10 || !p) return;
    while (p < e && !t->fine) {
        int b = *p++; if (b >= 32 || b == 28) { float v; if (b == 28) { v = s16(p); p += 2; } else if (b <= 246) v = b - 139; else if (b <= 250) v = (b - 247) * 256 + *p++ + 108; else if (b <= 254) v = -(b - 251) * 256 - *p++ - 108; else { v = (int)b32(p) / 65536.f; p += 4; } if (t->n < 48) s[t->n++] = v; continue; }
        int k = 0, N = t->n; switch (b) {
        case 1: case 3: case 18: case 23: t2_largh(t, N & ~1); t->segni += t->n / 2; t->n = 0; break;
        case 19: case 20: t2_largh(t, N & ~1); t->segni += t->n / 2; p += (t->segni + 7) / 8; t->n = 0; break;
        case 21: t2_largh(t, 2); if (t->n >= 2) t2_vai(t, s[0], s[1]); t->n = 0; break; case 22: t2_largh(t, 1); if (t->n) t2_vai(t, s[0], 0); t->n = 0; break; case 4: t2_largh(t, 1); if (t->n) t2_vai(t, 0, s[0]); t->n = 0; break;
        case 5: for (; k + 1 < N; k += 2) t2_retta(t, s[k], s[k + 1]); t->n = 0; break; case 6: case 7: for (int o = b == 6; k < N; k++, o = !o) if (o) t2_retta(t, s[k], 0); else t2_retta(t, 0, s[k]); t->n = 0; break;
        case 8: for (; k + 5 < N; k += 6) t2_curva(t, s[k], s[k + 1], s[k + 2], s[k + 3], s[k + 4], s[k + 5]); t->n = 0; break;
        case 24: for (; k + 7 < N; k += 6) t2_curva(t, s[k], s[k + 1], s[k + 2], s[k + 3], s[k + 4], s[k + 5]); if (k + 1 < N) t2_retta(t, s[k], s[k + 1]); t->n = 0; break;
        case 25: for (; k + 7 < N; k += 2) t2_retta(t, s[k], s[k + 1]); if (k + 5 < N) t2_curva(t, s[k], s[k + 1], s[k + 2], s[k + 3], s[k + 4], s[k + 5]); t->n = 0; break;
        case 26: { float d = 0; if (N & 1) d = s[k++]; for (; k + 3 < N; k += 4) { t2_curva(t, d, s[k], s[k + 1], s[k + 2], 0, s[k + 3]); d = 0; } t->n = 0; break; } case 27: { float d = 0; if (N & 1) d = s[k++]; for (; k + 3 < N; k += 4) { t2_curva(t, s[k], d, s[k + 1], s[k + 2], s[k + 3], 0); d = 0; } t->n = 0; break; }
        case 30: case 31: for (int o = b == 31; k + 3 < N; k += 4, o = !o) { float u = N - k == 5 ? s[k + 4] : 0; if (o) t2_curva(t, s[k], 0, s[k + 1], s[k + 2], u, s[k + 3]); else t2_curva(t, 0, s[k], s[k + 1], s[k + 2], s[k + 3], u); } t->n = 0; break;
        case 10: case 29: { if (!N) return; u32 o = b == 10 ? t->ls : t->f->gs, c = ix_n(t->f, o), l; int i = (int)s[--t->n] + (c < 1240 ? 107 : c < 33900 ? 1131 : 32768); if (i < 0) return; u8 *q = ix_da(t->f, o, i, &l); t2_fai(t, q, l, prof + 1); break; }
        case 11: return; case 14: t2_largh(t, 0); t2_chiudi(t); t->fine = 1; return;
        case 12: { int c = *p++; t->n = 0; switch (c) {
            case 34: t2_curva(t, s[0], 0, s[1], s[2], s[3], 0); t2_curva(t, s[4], 0, s[5], -s[2], s[6], 0); break; case 35: t2_curva(t, s[0], s[1], s[2], s[3], s[4], s[5]); t2_curva(t, s[6], s[7], s[8], s[9], s[10], s[11]); break;
            case 36: t2_curva(t, s[0], s[1], s[2], s[3], s[4], 0); t2_curva(t, s[5], 0, s[6], s[7], s[8], -(s[1] + s[3] + s[7])); break; case 37: { float dx = s[0] + s[2] + s[4] + s[6] + s[8], dy = s[1] + s[3] + s[5] + s[7] + s[9]; int o = (dx < 0 ? -dx : dx) > (dy < 0 ? -dy : dy); t2_curva(t, s[0], s[1], s[2], s[3], s[4], s[5]); t2_curva(t, s[6], s[7], s[8], s[9], o ? s[10] : -dx, o ? -dy : s[10]); break; }
            case 9: if (N) { if (s[N - 1] < 0) s[N - 1] = -s[N - 1]; t->n = N; } break; case 10: if (N > 1) { s[N - 2] += s[N - 1]; t->n = N - 1; } break; case 11: if (N > 1) { s[N - 2] -= s[N - 1]; t->n = N - 1; } break; case 12: if (N > 1 && s[N - 1]) { s[N - 2] /= s[N - 1]; t->n = N - 1; } break; case 14: if (N) { s[N - 1] = -s[N - 1]; t->n = N; } break; case 18: if (N) t->n = N - 1; break; case 24: if (N > 1) { s[N - 2] *= s[N - 1]; t->n = N - 1; } break; case 27: if (N) { s[N] = s[N - 1]; t->n = N + 1; } break; case 28: if (N > 1) { float u = s[N - 1]; s[N - 1] = s[N - 2]; s[N - 2] = u; t->n = N; } break;
            case 20: if (N > 1) { if (s[N - 1] >= 0 && s[N - 1] < 32) t->tr[(int)s[N - 1]] = s[N - 2]; t->n = N - 2; } break; case 21: if (N) { int i = (int)s[N - 1]; s[N - 1] = i >= 0 && i < 32 ? t->tr[i] : 0; t->n = N; } break; } break; }
        default: t->n = 0; }
    }
}
static void cff_segno(Face *f, u32 g, M6 m, Ras *r, float *bb) { u32 n; u8 *p = ix_da(f, f->cs, g, &n); if (!p) return; T2 *t = xalloc(sizeof *t); t->f = f; t->m = m; t->r = r; t->bb = bb; t->ls = cff_subr(f, g); t2_fai(t, p, n, 0); t2_chiudi(t); xfree(t); }
static void outl(Face *f, int g, M6 m, Ras *r, float *bb, int dep) { // r nullo: solo ingombro
    if (f->cff) { cff_segno(f, g, m, r, bb); return; }
    u32 n; u8 *p = gdat(f, g, &n); if (!p || n < 10 || dep > 5) return; int nc = s16(p); p += 10;
#define TX(x, y) (m.a * (x) + m.c * (y) + m.e)
#define TY(x, y) (m.b * (x) + m.d * (y) + m.f)
    if (nc < 0) { for (;;) { int fl = b16(p), gi = b16(p + 2); p += 4; float e, h, a = 1, b = 0, c = 0, d = 1; if (fl & 1) { e = s16(p); h = s16(p + 2); p += 4; } else { e = (signed char)p[0]; h = (signed char)p[1]; p += 2; } if (!(fl & 2)) e = h = 0; if (fl & 8) { a = d = s16(p) / 16384.f; p += 2; } else if (fl & 0x40) { a = s16(p) / 16384.f; d = s16(p + 2) / 16384.f; p += 4; } else if (fl & 0x80) { a = s16(p) / 16384.f; b = s16(p + 2) / 16384.f; c = s16(p + 4) / 16384.f; d = s16(p + 6) / 16384.f; p += 8; } M6 q = { m.a * a + m.c * b, m.b * a + m.d * b, m.a * c + m.c * d, m.b * c + m.d * d, TX(e, h), TY(e, h) }; outl(f, gi, q, r, bb, dep + 1); if (!(fl & 0x20)) break; } return; }
    u8 *ends = p; int np = b16(p + nc * 2 - 2) + 1; p += nc * 2; p += 2 + b16(p); if (np > 3000) return; u8 *fl = xmalloc(np); float *xy = xmalloc(np * 8); for (int i = 0; i < np;) { u8 b = *p++; fl[i++] = b; if (b & 8) { int k = *p++; while (k-- && i < np) fl[i++] = b; } } int v = 0; for (int i = 0; i < np; i++) { if (fl[i] & 2) { int d = *p++; v += fl[i] & 16 ? d : -d; } else if (!(fl[i] & 16)) { v += s16(p); p += 2; } xy[i * 2] = v; } v = 0; for (int i = 0; i < np; i++) { if (fl[i] & 4) { int d = *p++; v += fl[i] & 32 ? d : -d; } else if (!(fl[i] & 32)) { v += s16(p); p += 2; } xy[i * 2 + 1] = v; }
    for (int i = 0; i < np; i++) { float x = xy[i * 2], y = xy[i * 2 + 1], X = TX(x, y), Y = TY(x, y); xy[i * 2] = X; xy[i * 2 + 1] = Y; if (X < bb[0]) bb[0] = X; if (Y < bb[1]) bb[1] = Y; if (X > bb[2]) bb[2] = X; if (Y > bb[3]) bb[3] = Y; }
    if (r) { int s = 0; for (int c = 0; c < nc; c++) { int e = b16(ends + c * 2), k = e - s + 1; if (k >= 2) { 
#define PX(i) (xy[(s + (i) % k) * 2] - r->ox)
#define PY(i) (xy[(s + (i) % k) * 2 + 1] - r->oy)
#define ON(i) (fl[s + (i) % k] & 1)
            int st = 0; float sx, sy; while (st < k && !ON(st)) st++; if (st == k) { st = 0; sx = (PX(0) + PX(k - 1)) / 2; sy = (PY(0) + PY(k - 1)) / 2; st = k - 1; } else { sx = PX(st); sy = PY(st); } float cx = sx, cy = sy; for (int i = 1; i <= k; i++) { int j = st + i; if (ON(j)) { line(r, cx, cy, PX(j), PY(j)); cx = PX(j); cy = PY(j); } else { float ex, ey; if (i == k) { ex = sx; ey = sy; } else if (ON(j + 1)) { ex = PX(j + 1); ey = PY(j + 1); } else { ex = (PX(j) + PX(j + 1)) / 2; ey = (PY(j) + PY(j + 1)) / 2; } quad(r, cx, cy, PX(j), PY(j), ex, ey); cx = ex; cy = ey; if (i < k && ON(j + 1)) i++; } } line(r, cx, cy, sx, sy); } s = e + 1; } }
    xfree(fl); xfree(xy);
}
// Caratteri di simboli (Marlett, Wingdings, Symbol, icone di Windows): si disegnano con i segni Unicode di DejaVu.
typedef struct { u16 c, u; } Sim;
static const Sim marlett[] = { { '0', 0x2212 }, { '1', 0x25A1 }, { '2', 0x2750 }, { 'r', 0x2715 }, { 's', '?' }, { '3', 0x25C2 }, { '4', 0x25B8 }, { 'w', 0x25C2 }, { '8', 0x25B8 }, { '5', 0x25B4 }, { 't', 0x25B4 }, { '6', 0x25BE }, { 'u', 0x25BE }, { 'v', 0x25C2 }, { 'a', 0x2714 }, { 'b', 0x2714 }, { 'h', 0x25CF }, { 'i', 0x25CF }, { 'n', 0x25CF }, { 'g', 0x25A0 }, { 0, 0 } },
    wingd[] = { { 0x21, 0x270F }, { 0x22, 0x2702 }, { 0x28, 0x260E }, { 0x29, 0x2706 }, { 0x2A, 0x2709 }, { 0x3F, 0x270D }, { 0x45, 0x261C }, { 0x46, 0x261E }, { 0x47, 0x261D }, { 0x48, 0x261F }, { 0x4A, 0x263A }, { 0x4C, 0x2639 }, { 0x4E, 0x2620 }, { 0x51, 0x2708 }, { 0x52, 0x263C }, { 0x54, 0x2744 }, { 0x6C, 0x25CF }, { 0x6D, 0x274D }, { 0x6E, 0x25A0 }, { 0x6F, 0x25A1 }, { 0x71, 0x2751 }, { 0x72, 0x2752 }, { 0x73, 0x25C6 }, { 0x74, 0x25C6 }, { 0x75, 0x25C6 }, { 0x76, 0x2756 }, { 0x78, 0x2612 }, { 0x9F, 0x2022 }, { 0xA0, 0x25AA }, { 0xA1, 0x25CB }, { 0xA7, 0x25AA }, { 0xA8, 0x25FB }, { 0xAB, 0x2605 }, { 0xD8, 0x27A2 }, { 0xDF, 0x2190 }, { 0xE0, 0x2192 }, { 0xE1, 0x2191 }, { 0xE2, 0x2193 }, { 0xE8, 0x2794 }, { 0xEF, 0x21E6 }, { 0xF0, 0x21E8 }, { 0xF1, 0x21E7 }, { 0xF2, 0x21E9 }, { 0xFB, 0x2718 }, { 0xFC, 0x2714 }, { 0xFD, 0x2612 }, { 0xFE, 0x2611 }, { 0, 0 } },
    symb[] = { { 0xB7, 0x2022 }, { 0xB1, 0xB1 }, { 0xB0, 0xB0 }, { 0xA3, 0x2264 }, { 0xB3, 0x2265 }, { 0xB9, 0x2260 }, { 0xB4, 0xD7 }, { 0xB8, 0xF7 }, { 0xA5, 0x221E }, { 0xD6, 0x221A }, { 0xE5, 0x2211 }, { 0xF2, 0x222B }, { 0xAC, 0x2190 }, { 0xAD, 0x2191 }, { 0xAE, 0x2192 }, { 0xAF, 0x2193 }, { 0xBB, 0x2248 }, { 0xBA, 0x2261 }, { 0xB6, 0x2202 }, { 0xD1, 0x2207 }, { 0xD5, 0x220F }, { 0, 0 } },
    icone[] = { { 0xE8BB, 0x2715 }, { 0xE711, 0x2715 }, { 0xE106, 0x2715 }, { 0xE10A, 0x2715 }, { 0xE921, 0x2212 }, { 0xE738, 0x2212 }, { 0xE922, 0x25A1 }, { 0xE923, 0x2750 }, { 0xE70D, 0x25BE }, { 0xE70E, 0x25B4 }, { 0xE76B, 0x25C2 }, { 0xE76C, 0x25B8 }, { 0xE73E, 0x2714 }, { 0xE8FB, 0x2714 }, { 0xE700, 0x2630 }, { 0xE713, 0x2699 }, { 0xE115, 0x2699 }, { 0xE721, 0x2315 }, { 0xE710, '+' }, { 0xE72B, 0x2190 }, { 0xE72A, 0x2192 }, { 0xE74A, 0x2191 }, { 0xE74B, 0x2193 }, { 0xE74D, 0x2716 }, { 0xE712, 0x2026 }, { 0xE80F, 0x2302 }, { 0xE72C, 0x21BB }, { 0xE74E, 0x25A4 }, { 0xE897, '?' }, { 0xE946, 0x2139 }, { 0xE7BA, 0x26A0 }, { 0xE768, 0x25B8 }, { 0xE769, 0x2016 }, { 0xE71A, 0x25A0 }, { 0, 0 } };
static u32 simbolo(int sim, u32 c) {
    if (sim != 4 && c >= 0xF000 && c <= 0xF0FF) c -= 0xF000; const Sim *t = sim == 1 ? marlett : sim == 2 ? wingd : sim == 3 ? symb : icone;
    if (sim == 2 && c >= 0x80 && c <= 0x95) return c == 0x80 ? 0x24EA : c <= 0x8A ? 0x2460 + c - 0x81 : c == 0x8B ? 0x24FF : 0x2776 + c - 0x8C;
    if (sim == 3 && c >= 'A' && c <= 'Z') return L"\x391\x392\x3A7\x394\x395\x3A6\x393\x397\x399\x3D1\x39A\x39B\x39C\x39D\x39F\x3A0\x398\x3A1\x3A3\x3A4\x3A5\x3C2\x3A9\x39E\x3A8\x396"[c - 'A'];
    if (sim == 3 && c >= 'a' && c <= 'z') return L"\x3B1\x3B2\x3C7\x3B4\x3B5\x3C6\x3B3\x3B7\x3B9\x3D5\x3BA\x3BB\x3BC\x3BD\x3BF\x3C0\x3B8\x3C1\x3C3\x3C4\x3C5\x3D6\x3C9\x3BE\x3C8\x3B6"[c - 'a'];
    for (; t->c; t++) if (t->c == c) return t->u; return sim == 1 || sim == 4 ? 0x25AB : c;
}
static int simboli(const WCHAR *n) { return !_wcsicmp(n, L"Marlett") ? 1 : !_wcsnicmp(n, L"Wingdings", 9) || !_wcsicmp(n, L"Webdings") ? 2 : !_wcsicmp(n, L"Symbol") ? 3 : !_wcsicmp(n, L"Segoe MDL2 Assets") || !_wcsicmp(n, L"Segoe Fluent Icons") || !_wcsicmp(n, L"Segoe UI Symbol") ? 4 : 0; }
static Lock fl_; static Real *reals;
static int adv(Face *f, int g) { return b16(f->hmtx + MINI(g, f->nh - 1) * 4); }
static void segno(Glyph *o, Face *f, int g, M6 m, int fake) { // disegna un segno del carattere con la sua trasformazione
    float bb[4] = { 1e9, 1e9, -1e9, -1e9 }; outl(f, g, m, 0, bb, 0); if (bb[2] <= bb[0]) return; int x0 = (int)bb[0] - 2, y0 = (int)bb[1] - 2, w = (int)bb[2] - x0 + 4, h = (int)bb[3] - y0 + 3; if (w >= 2000 || h >= 2000) return;
    Ras q = { w, h, xalloc(w * h * sizeof(float)), x0, y0 }; outl(f, g, m, &q, bb, 0); o->x = x0; o->y = y0; o->w = w; o->h = h; o->a = xmalloc(w * h);
    for (int y = 0; y < h; y++) { float s = 0; for (int x = 0; x < w; x++) { s += q.a[y * w + x]; float v = s < 0 ? -s : s; if (v > 1) v = 1; o->a[y * w + x] = (u8)(v * 255 + 0.5f); } if (fake) for (int x = w - 1; x > 0; x--) o->a[y * w + x] = MAXI(o->a[y * w + x], o->a[y * w + x - 1]); }
    xfree(q.a);
}
Glyph *glyph(Real *r, u32 c) { // c: una lettera, oppure GI | numero del disegno
    int ind = !!(c & GI); if (ind) c = 0x10000 + (c & 0xFFFF); else if (c > 0xFFFF) c = 0xFFFD; Glyph ***pg = &r->g[c >> 8]; if (*pg && (*pg)[c & 255]) return (*pg)[c & 255]; lock(&fl_); if (!*pg) *pg = xalloc(256 * sizeof(Glyph *)); if ((*pg)[c & 255]) { unlock(&fl_); return (*pg)[c & 255]; }
    Face *f = r->f; float sc = r->sc; u32 c0 = c; int g, skip = 0;
    if (ind) g = c & 0xFFFF; else {
        if (r->sim && c > 32 && (r->sim != 4 || c >= 0xE000)) c = simbolo(r->sim, c); g = gidx(f, c); if (!g && c >= 0xFF01 && c <= 0xFF5E) g = gidx(f, c -= 0xFEE0); if (!g && c > 32) { Face *fb = &faces[LEN(faces) - 1]; if (face_load(fb) && (g = gidx(fb, c))) { sc = sc * f->upm / fb->upm * 0.95f; f = fb; } }
        skip = c < 32 || (c >= 0x200B && c <= 0x200F) || c == 0xFEFF;
    }
    Glyph *o = xalloc(sizeof *o); float a = adv(f, g) * sc; o->adv = skip ? 0 : (int)(a + 0.5f) + (r->bold && !f->bold); if (r->f->mono && !skip && !ind) o->adv = r->avg;
    if (ind || (!skip && c != 32 && c != 0xA0)) segno(o, f, g, (M6) { sc, 0, r->ital && !f->ital ? 0.21f * sc : 0, -sc, 0, 0 }, r->bold && !f->bold);
    (*pg)[c0 & 255] = o; unlock(&fl_); return o;
}
static int fam(const LOGFONTW *l) {
    static const WCHAR *const mono[] = { L"courier", L"consolas", L"lucida console", L"fixedsys", L"terminal", L"cascadia", L"monospace", L"liberation mono", L"dejavu sans mono", L"menlo", L"source code" }, *const ser[] = { L"times", L"georgia", L"cambria", L"garamond", L"book antiqua", L"palatino", L"serif", L"liberation serif", L"roman", L"constantia" }; WCHAR n[33]; int i = 0; for (; i < 32 && l->lfFaceName[i]; i++) n[i] = lowW(l->lfFaceName[i]); n[i] = 0; const WCHAR *p = n[0] == '@' ? n + 1 : n;
    for (i = 0; i < LEN(mono); i++) if (!wcsncmp(p, mono[i], wcslen(mono[i]))) return 2; for (i = 0; i < LEN(ser); i++) if (!wcsncmp(p, ser[i], wcslen(ser[i])) && !wcsstr(p, L"sans")) return 1; static const WCHAR *const ui[] = { L"segoe", L"tahoma", L"ms s", L"microsoft", L"system", L"helv", L"inter", L"trebuchet" }; for (i = 0; i < LEN(ui); i++) if (!wcsncmp(p, ui[i], wcslen(ui[i])) && wcsncmp(p, L"helvetica", 9)) return 3; static const WCHAR *const known[] = { L"arial", L"segoe", L"tahoma", L"verdana", L"ms s", L"microsoft", L"helv", L"calibri", L"system", L"liberation", L"trebuchet" }; for (i = 0; i < LEN(known); i++) if (!wcsncmp(p, known[i], wcslen(known[i]))) return 0; if ((l->lfPitchAndFamily & 3) == FIXED_PITCH || (l->lfPitchAndFamily & 0xF0) == FF_MODERN) return 2; return (l->lfPitchAndFamily & 0xF0) == FF_ROMAN ? 1 : p[0] ? 0 : 3;
}
static Real *reale(Face *fc, float em, int px, int bold, int it, int sim) { // con fl_ preso
    Real *r = xalloc(sizeof *r); r->f = fc; r->px = px; r->bold = bold; r->ital = it; r->sim = sim; r->sc = em / fc->upm; r->asc = (int)(fc->wasc * r->sc + 0.5f); r->desc = (int)(fc->wdesc * r->sc + 0.5f); if (r->asc < 1) r->asc = 1; r->avg = (int)(adv(fc, gidx(fc, 'x')) * r->sc + 0.5f); if (r->avg < 1) r->avg = 1; r->maxw = (int)(adv(fc, gidx(fc, 'W')) * r->sc * 1.15f) + 1; if (fc->mono) r->maxw = r->avg; r->next = reals; return reals = r;
}

// ---------------- caratteri portati dai programmi o messi in C:\Windows\Fonts ----------------
static Face *altri; static int installati;
static int nome_da(Face *f, int id, WCHAR *o) { // una voce della tabella dei nomi
    u8 *t0 = f->d + f->dir; int nt = b16(t0 + 4); for (int i = 0; i < nt; i++) { u8 *t = t0 + 12 + i * 16; if (b32(t) != 0x6E616D65) continue; u32 o0 = b32(t + 8), l0 = b32(t + 12); if (o0 > f->n || l0 > f->n - o0 || l0 < 6) return 0; u8 *q = f->d + o0; int n = b16(q + 2), ok = 0; u32 so = b16(q + 4);
        for (int j = 0; j < n && 18u + j * 12 <= l0; j++) { u8 *r = q + 6 + j * 12; int pl = b16(r), ln = b16(r + 4), l = b16(r + 8); u32 s = so + b16(r + 10); if ((int)b16(r + 6) != id || s + l > l0 || !l) continue; if (pl == 3 || pl == 0) { int m = MINI(l / 2, 32); for (int k = 0; k < m; k++) o[k] = b16(q + s + k * 2); o[m] = 0; ok = 1; if (ln == 0x409) return 1; } else if (pl == 1 && !ok) { int m = MINI(l, 32); for (int k = 0; k < m; k++) o[k] = q[s + k]; o[m] = 0; ok = 1; } }
        return ok; } return 0;
}
int font_aggiungi(u8 *d, u32 n, void **prima) { // d resta nostro; dice quanti caratteri ci sono
    if (n < 12) return 0; int k = 1, fatti = 0; u32 ttc = b32(d) == 0x74746366; if (ttc) k = MINI(64, b32(d + 8)); else if (b32(d) != 0x10000 && b32(d) != 0x4F54544F && b32(d) != 0x74727565) return 0;
    for (int i = 0; i < k; i++) { Face *f = xalloc(sizeof *f); f->d = d; f->n = n; f->dir = ttc ? b32(d + 12 + i * 4) : 0; if (!face_leggi(f) || !nome_da(f, 1, f->nome)) { xfree(f); continue; }
        u32 l; u8 *os = face_tabella(f, 0x322F534F, &l), *po = face_tabella(f, 0x74736F70, &l), *hd = face_tabella(f, 0x64616568, &l); f->bold = os ? b16(os + 4) >= 600 : b16(hd + 44) & 1; f->ital = os ? b16(os + 62) & 1 : b16(hd + 44) >> 1 & 1; f->mono = po && b32(po + 12); f->serif = f->pan[0] == 2 && f->pan[1] >= 2 && f->pan[1] <= 10; lock(&fl_); f->next = altri; altri = f; unlock(&fl_); if (prima && !fatti) *prima = f; fatti++; }
    return fatti;
}
int font_file(const WCHAR *p) { WCHAR *w = fullpath(p); char *u = upath(w); xfree(w); u32 n = 0; u8 *d = u ? slurpu(u, &n) : 0; xfree(u); return d ? font_aggiungi(d, n, 0) : 0; }
void font_togli(void *v) { u8 *d = v ? ((Face *)v)->d : 0; for (Face *f = altri; f && d; f = f->next) if (f->d == d) f->via = 1; }
static void installa(void) { if (InterlockedExchange((volatile LONG *)&installati, 1)) return; WIN32_FIND_DATAW w; HANDLE h = FindFirstFileW(L"C:\\Windows\\Fonts\\*.*", &w); if (h == INVALID_HANDLE_VALUE) return; do { WCHAR *e = wcsrchr(w.cFileName, '.'); if (!e || (_wcsicmp(e, L".ttf") && _wcsicmp(e, L".otf") && _wcsicmp(e, L".ttc"))) continue; WCHAR *p = cat3(L"C:\\Windows\\Fonts\\", w.cFileName, L""); char *u = upath(p), t[100]; int nostro = u && sys3(89, P(u), P(t), 100) > 26 && !memcmp(t, "/usr/share/fonts/truetype/", 26); xfree(u); if (!nostro) font_file(p); /* i nostri ci sono gia' */ xfree(p); } while (FindNextFileW(h, &w)); FindClose(h); }
const WCHAR *font_altra(int i) { installa(); for (Face *f = altri; f; f = f->next) { if (f->via) continue; int dop = 0; for (Face *g = altri; g != f; g = g->next) if (!g->via && !_wcsicmp(g->nome, f->nome)) { dop = 1; break; } if (!dop && !i--) return f->nome; } return 0; }
static Face *portato(const WCHAR *n, int bold, int it) { if (!n[0]) return 0; installa(); Face *m = 0; int pm = 99; for (Face *f = altri; f; f = f->next) { if (f->via || _wcsnicmp(f->nome, n, 31)) continue; int p = (f->bold != bold) * 2 + (f->ital != it); if (p < pm) { m = f; pm = p; } } return m; }
int font_stile(const WCHAR *n, int bold, int it) { Face *f = portato(n, bold, it); return !f ? -1 : f->bold == bold && f->ital == it; } // -1: non e' un carattere portato
Real *font_real(Font *f) {
    if (f->re) return f->re; Face *px_ = portato(f->lf.lfFaceName, f->lf.lfWeight >= 600, !!f->lf.lfItalic); int k = px_ ? 0 : fam(&f->lf), bold = f->lf.lfWeight >= 600, it = !!f->lf.lfItalic; Face *fc = px_ ? px_ : &faces[k * 4 + bold + it * 2]; int sim = px_ ? 0 : simboli(f->lf.lfFaceName); if (sim) { fc = &faces[LEN(faces) - 1]; k = 0; it = 0; if (sim == 1) bold = 0; } if (!face_load(fc)) { fc = &faces[bold + it * 2]; if (!face_load(fc)) fc = &faces[0]; if (!face_load(fc) && !face_load(fc = &faces[LEN(faces) - 1])) { LOG("[osu] mancano i caratteri"); osu_exit(1); } }
    int h = f->lf.lfHeight, px; float em; if (!h) h = -12; if (h < 0) em = k == 3 ? -h * 0.96f : -h; /* Inter e' un po' piu' grande di Segoe UI */ else em = (float)h * fc->upm / (fc->wasc + fc->wdesc); px = (int)(em * 16); lock(&fl_); for (Real *r = reals; r; r = r->next) if (r->f == fc && r->px == px && r->bold == bold && r->ital == it && r->sim == sim) { unlock(&fl_); return f->re = r; }
    Real *r = reale(fc, em, px, bold, it, sim); if (h > 0) r->asc = MAXI(1, h - r->desc); unlock(&fl_); return f->re = r;
}
int font_kind(Real *r) { return r->f->mono ? 2 : r->f->serif; } int font_has(Real *r, u32 c) { return gidx(r->f, c); }
int text_wm(Real *r, const WCHAR *s, int n, u32 m) { int w = 0; for (int i = 0; i < n; i++) w += glyph(r, s[i] | m)->adv; return w; } int text_w(Real *r, const WCHAR *s, int n) { return text_wm(r, s, n, 0); }
void blend(Surf *s, const RECT *c, int x, int y, Glyph *g, u32 col) {
    x += g->x; y += g->y; int x0 = MAXI(x, c->left), x1 = MINI(x + g->w, c->right), y0 = MAXI(y, c->top), y1 = MINI(y + g->h, c->bottom); if (x0 >= x1) return; int cr = col >> 16 & 255, cg = col >> 8 & 255, cb = col & 255; for (int j = y0; j < y1; j++) { u32 *d = s->px + (i64)j * s->st; u8 *a = g->a + (j - y) * g->w - x; for (int i = x0; i < x1; i++) { int v = a[i]; if (!v) continue; if (v == 255) { d[i] = col; continue; } v += v >> 7; u32 p = d[i]; int R = p >> 16 & 255, G = p >> 8 & 255, B = p & 255; d[i] = 0xFF000000 | (R + ((cr - R) * v >> 8)) << 16 | (G + ((cg - G) * v >> 8)) << 8 | (B + ((cb - B) * v >> 8)); } }
}
void font_draw(DC_ *d, Real *r, int x, int y, const WCHAR *s, int n, const int *dx, u32 col, const RECT *clip) { font_drawm(d, r, x, y, s, n, dx, col, clip, 0); }
void font_drawm(DC_ *d, Real *r, int x, int y, const WCHAR *s, int n, const int *dx, u32 col, const RECT *clip, u32 m) { for (int i = 0; i < n; i++) { Glyph *g = glyph(r, s[i] | m); if (g->a) blend(&d->s, clip, x, y, g, col); x += dx ? dx[i] : g->adv + d->extra; } }
void font_info(Real *r, int *upm, int *asc, int *desc, u8 *pan) { *upm = r->f->upm; *asc = r->f->asc; *desc = r->f->desc; memcpy(pan, r->f->pan, 10); }
// I programmi che cercano Arial, Times New Roman o Courier New per il nome scritto dentro il file (Acrobat fa cosi')
// ricevono lo stesso carattere libero che si disegna al loro posto, con la tabella dei nomi che si aspettano.
static const u8 *con_nome(Face *f, const WCHAR *fam, u32 *n) {
    static u8 *fatti[12]; static u32 lun[12]; static const char *const ps[3][4] = { { "ArialMT", "Arial-BoldMT", "Arial-ItalicMT", "Arial-BoldItalicMT" }, { "TimesNewRomanPSMT", "TimesNewRomanPS-BoldMT", "TimesNewRomanPS-ItalicMT", "TimesNewRomanPS-BoldItalicMT" }, { "CourierNewPSMT", "CourierNewPS-BoldMT", "CourierNewPS-ItalicMT", "CourierNewPS-BoldItalicMT" } };
    static const char *const fm[3] = { "Arial", "Times New Roman", "Courier New" }, *const st[4] = { "Regular", "Bold", "Italic", "Bold Italic" };
    int k = (int)(f - faces), q; if (k < 0 || k >= 12 || !f->d || f->dir) return 0; WCHAR *w = A2W(fm[k / 4]); q = _wcsicmp(fam, w); xfree(w); if (q) return 0;
    if (!fatti[k]) {
        char t[4][64]; sfA(t[0], 64, "%s", fm[k / 4]); sfA(t[1], 64, "%s", st[k % 4]); sfA(t[2], 64, k % 4 ? "%s %s" : "%s", fm[k / 4], st[k % 4]); sfA(t[3], 64, "%s", ps[k / 4][k % 4]);
        u32 on = 0, ol; u8 *t0 = 0; int nt = b16(f->d + 4); for (int i = 0; i < nt; i++) if (b32(f->d + 12 + i * 16) == 0x6E616D65) { t0 = f->d + 12 + i * 16; on = b32(t0 + 8); ol = b32(t0 + 12); } if (!t0 || on > f->n || ol > f->n - on || ol < 6) return 0;
        u8 *v = f->d + on; int nn = b16(v + 2); u32 so = b16(v + 4), base = (f->n + 3) & ~3u; u8 *o = xalloc(base + ol + nn * 128 + 64), *h = o + base; memcpy(o, f->d, f->n); u32 p = 6 + nn * 12, l0 = p; memcpy(h, v, l0); h[4] = (u8)(l0 >> 8); h[5] = (u8)l0;
        for (int i = 0; i < nn; i++) {
            u8 *r = h + 6 + i * 12; int pi = b16(r), id = b16(r + 6), c = id == 1 ? 0 : id == 2 ? 1 : id == 3 || id == 4 ? 2 : id == 6 ? 3 : -1; u32 l = b16(r + 8), da = b16(r + 10), in = p - l0;
            if (c < 0) { if (so + da + l > ol) l = 0; memcpy(h + p, v + so + da, l); p += l; } else { l = 0; for (const char *s = t[c]; *s; s++) { if (pi != 1) { h[p++] = 0; l++; } h[p++] = (u8)*s; l++; } }
            r[8] = (u8)(l >> 8); r[9] = (u8)l; r[10] = (u8)(in >> 8); r[11] = (u8)in;
        }
        u8 *e = o + (t0 - f->d); u32 sum = 0, l = p; for (u32 i = 0; i < l; i += 4) sum += b32(h + i); u32 x[3] = { sum, base, l }; for (int i = 0; i < 3; i++) for (int j = 0; j < 4; j++) e[4 + i * 4 + j] = (u8)(x[i] >> (24 - 8 * j));
        lun[k] = (base + l + 3) & ~3u; fatti[k] = o;
    }
    *n = lun[k]; return fatti[k];
}
int font_table(Real *r, const WCHAR *fam, u32 tag, u32 off, void *b, u32 n) { Face *f = r->f; const u8 *D = f->d; u32 N = f->n; { u32 m; const u8 *k = con_nome(f, fam, &m); if (k) { D = k; N = m; } } tag = __builtin_bswap32(tag); int nt = b16(D + f->dir + 4); if (!tag) { if (!b) return N; n = off < N ? MINI(n, N - off) : 0; memcpy(b, D + off, n); return n; } for (int i = 0; i < nt; i++) { u8 *t = D + f->dir + 12 + i * 16; if (b32(t) == tag) { u32 l = b32(t + 12); if (!b) return l; n = off < l ? MINI(n, l - off) : 0; memcpy(b, D + b32(t + 8) + off, n); return n; } } return -1; }

// ---------------- quello che serve a DirectWrite ----------------
Face *font_face(Real *r) { return r->f; } int face_indice(Face *f, u32 c) { return gidx(f, c); }
Real *face_real(Face *f, float em, int bold, int ital) { int px = (int)(em * 16); lock(&fl_); Real *r = reals; for (; r; r = r->next) if (r->f == f && r->px == px && r->bold == bold && r->ital == ital && !r->sim) break; if (!r) r = reale(f, em, px, bold, ital, 0); unlock(&fl_); return r; }
u8 *face_tabella(Face *f, u32 tag, u32 *n) { tag = __builtin_bswap32(tag); int nt = b16(f->d + f->dir + 4); for (int i = 0; i < nt; i++) { u8 *t = f->d + f->dir + 12 + i * 16; if (b32(t) == tag) { *n = b32(t + 12); return f->d + b32(t + 8); } } *n = 0; return 0; }
void face_misure(Face *f, Misure *m) {
    u32 n; u8 *os = face_tabella(f, 0x322F534F, &n), *po; *m = (Misure) { f->upm, f->wasc, f->wdesc, MAXI(0, f->asc + f->desc + f->gap - f->wasc - f->wdesc), f->upm * 7 / 10, f->upm / 2, -f->upm / 10, f->upm / 14, f->upm / 4, f->upm / 20, f->ng, f->bold, f->ital, f->mono };
    if (os) { m->sspess = s16(os + 26); m->spos = s16(os + 28); if (b16(os) >= 2 && n >= 90) { m->xh = s16(os + 86); m->cap = s16(os + 88); } } if ((po = face_tabella(f, 0x74736F70, &n))) { m->upos = s16(po + 8); m->uspess = s16(po + 10); }
}
void face_segno(Face *f, u32 g, int *av, int bb[4]) { *av = adv(f, g); if (f->cff) { float q[4] = { 1e9, 1e9, -1e9, -1e9 }; cff_segno(f, g, (M6) { 1, 0, 0, 1, 0, 0 }, 0, q); for (int i = 0; i < 4; i++) bb[i] = q[2] < q[0] ? 0 : (int)q[i]; return; } u32 n; u8 *p = gdat(f, g, &n); bb[0] = bb[1] = bb[2] = bb[3] = 0; if (p && n >= 10) for (int i = 0; i < 4; i++) bb[i] = s16(p + 2 + i * 2); }
Glyph *segno_mat(Face *f, u32 g, const float m[6], int grosso) { Glyph *o = xalloc(sizeof *o); lock(&fl_); segno(o, f, g, (M6) { m[0], m[1], m[2], m[3], m[4], m[5] }, grosso); unlock(&fl_); return o; }
void face_contorno(Face *f, u32 g, const float m[6], void (*fn)(void *, const float *, int), void *x) { Ras r = { 0 }; r.fn = fn; r.x = x; float bb[4] = { 1e9, 1e9, -1e9, -1e9 }; outl(f, g, (M6) { m[0], m[1], m[2], m[3], m[4], m[5] }, &r, bb, 0); }
const WCHAR *face_nome(Face *f) { return f->nome[0] ? f->nome : 0; }
Face *face_da(void *v, u32 i) { Face *a = v; u8 *d = a->d; Face *l = 0; for (Face *f = altri; f; f = f->next) if (f->d == d && (!f->dir || b32(d + 12 + i * 4) == f->dir)) l = f; return l; }
