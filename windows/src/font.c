// Caratteri TrueType: lettura dei file, disegno con sfumature dei bordi, scelta della famiglia.
#include "gui.h"
#pragma GCC optimize("O3")
struct Face { const char *file; u8 *d; u32 n; u8 *glyf, *loca, *hmtx, *cmap; int upm, asc, desc, gap, nh, ng, lf, cfmt; int serif, mono, bold, ital, bad; u16 avg; u8 pan[10]; int wasc, wdesc; };
static u32 b16(const u8 *p) { return p[0] << 8 | p[1]; } static int s16(const u8 *p) { return (short)b16(p); } static u32 b32(const u8 *p) { return (u32)b16(p) << 16 | b16(p + 2); }
static Face faces[] = {
#define F4(n, s, m) { n "-Regular.ttf", .serif = s, .mono = m }, { n "-Bold.ttf", .serif = s, .mono = m, .bold = 1 }, { n "-Italic.ttf", .serif = s, .mono = m, .ital = 1 }, { n "-BoldItalic.ttf", .serif = s, .mono = m, .bold = 1, .ital = 1 }
    F4("liberation/LiberationSans", 0, 0), F4("liberation/LiberationSerif", 1, 0), F4("liberation/LiberationMono", 0, 1), F4("inter/Inter", 0, 0), { "dejavu/DejaVuSans.ttf" } };
static u8 *slurpu(const char *p, u32 *n) { int f = sys3(S_OPEN, P(p), 0, 0); if (f < 0) return 0; KStat st; if (sys2(S_FSTAT, f, P(&st)) < 0) { sys1(S_CLOSE, f); return 0; } i64 a = sc(S_MMAP, 0, st.size, 1, 2 | (RVA64 ? 0 : 0x40), f, 0); if (a < 0 && a > -4096) { u8 *b = xmalloc(st.size); i64 k = sys3(S_READ, f, P(b), st.size); sys1(S_CLOSE, f); *n = k; return k > 0 ? b : 0; } sys1(S_CLOSE, f); *n = st.size; return (u8 *)(uintptr_t)a; }
static int face_load(Face *f) {
    if (f->d) return 1; if (f->bad) return 0; char p[300]; char *b = uenv("OSU_FONT"); sfA(p, 300, "%s/%s", b ? b : "/usr/share/fonts/truetype", f->file); u8 *d = slurpu(p, &f->n); if (!d) { f->bad = 1; return 0; }
    int nt = b16(d + 4); u8 *hd = 0, *hh = 0, *os = 0, *mx = 0, *cm = 0; for (int i = 0; i < nt; i++) { u8 *t = d + 12 + i * 16, *q = d + b32(t + 8); switch (b32(t)) { case 0x68656164: hd = q; break; case 0x68686561: hh = q; break; case 0x4F532F32: os = q; break; case 0x6D617870: mx = q; break; case 0x636D6170: cm = q; break; case 0x676C7966: f->glyf = q; break; case 0x6C6F6361: f->loca = q; break; case 0x686D7478: f->hmtx = q; break; } }
    if (!hd || !hh || !cm || !f->glyf || !f->loca) { f->bad = 1; return 0; } f->upm = b16(hd + 18); f->lf = b16(hd + 50); f->asc = s16(hh + 4); f->desc = -s16(hh + 6); f->gap = s16(hh + 8); f->nh = b16(hh + 34); f->ng = b16(mx + 4); if (os) { f->avg = b16(os + 2); memcpy(f->pan, os + 32, 10); f->wasc = b16(os + 74); f->wdesc = b16(os + 76); } else { f->wasc = f->asc; f->wdesc = f->desc; }
    int n = b16(cm + 2); u8 *best = 0; for (int i = 0; i < n; i++) { u8 *q = cm + b32(cm + 8 + i * 8); int fm = b16(q), pl = b16(cm + 4 + i * 8); if (fm == 12) { best = q; f->cfmt = 12; break; } if (fm == 4 && (pl == 3 || !best)) { best = q; f->cfmt = 4; } } f->cmap = best; f->d = d; return best != 0;
}
static int gidx(Face *f, u32 c) {
    u8 *m = f->cmap; if (f->cfmt == 12) { u32 n = b32(m + 12); for (u32 lo = 0, hi = n; lo < hi;) { u32 k = (lo + hi) / 2; u8 *g = m + 16 + k * 12; if (c < b32(g)) hi = k; else if (c > b32(g + 4)) lo = k + 1; else return b32(g + 8) + c - b32(g); } return 0; }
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
static void outl(Face *f, int g, M6 m, Ras *r, float *bb, int dep) { // r nullo: solo ingombro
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
Real *font_real(Font *f) {
    if (f->re) return f->re; int k = fam(&f->lf), bold = f->lf.lfWeight >= 600, it = !!f->lf.lfItalic; Face *fc = &faces[k * 4 + bold + it * 2]; int sim = simboli(f->lf.lfFaceName); if (sim) { fc = &faces[LEN(faces) - 1]; k = 0; it = 0; if (sim == 1) bold = 0; } if (!face_load(fc)) { fc = &faces[k * 4]; if (!face_load(fc)) fc = &faces[0]; if (!face_load(fc) && !face_load(fc = &faces[LEN(faces) - 1])) { LOG("[osu] mancano i caratteri"); osu_exit(1); } }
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
int font_table(Real *r, u32 tag, u32 off, void *b, u32 n) { Face *f = r->f; tag = __builtin_bswap32(tag); int nt = b16(f->d + 4); if (!tag) { if (!b) return f->n; n = off < f->n ? MINI(n, f->n - off) : 0; memcpy(b, f->d + off, n); return n; } for (int i = 0; i < nt; i++) { u8 *t = f->d + 12 + i * 16; if (b32(t) == tag) { u32 l = b32(t + 12); if (!b) return l; n = off < l ? MINI(n, l - off) : 0; memcpy(b, f->d + b32(t + 8) + off, n); return n; } } return -1; }

// ---------------- quello che serve a DirectWrite ----------------
Face *font_face(Real *r) { return r->f; } int face_indice(Face *f, u32 c) { return gidx(f, c); }
Real *face_real(Face *f, float em, int bold, int ital) { int px = (int)(em * 16); lock(&fl_); Real *r = reals; for (; r; r = r->next) if (r->f == f && r->px == px && r->bold == bold && r->ital == ital && !r->sim) break; if (!r) r = reale(f, em, px, bold, ital, 0); unlock(&fl_); return r; }
u8 *face_tabella(Face *f, u32 tag, u32 *n) { tag = __builtin_bswap32(tag); int nt = b16(f->d + 4); for (int i = 0; i < nt; i++) { u8 *t = f->d + 12 + i * 16; if (b32(t) == tag) { *n = b32(t + 12); return f->d + b32(t + 8); } } *n = 0; return 0; }
void face_misure(Face *f, Misure *m) {
    u32 n; u8 *os = face_tabella(f, 0x322F534F, &n), *po; *m = (Misure) { f->upm, f->wasc, f->wdesc, MAXI(0, f->asc + f->desc + f->gap - f->wasc - f->wdesc), f->upm * 7 / 10, f->upm / 2, -f->upm / 10, f->upm / 14, f->upm / 4, f->upm / 20, f->ng, f->bold, f->ital, f->mono };
    if (os) { m->sspess = s16(os + 26); m->spos = s16(os + 28); if (b16(os) >= 2 && n >= 90) { m->xh = s16(os + 86); m->cap = s16(os + 88); } } if ((po = face_tabella(f, 0x74736F70, &n))) { m->upos = s16(po + 8); m->uspess = s16(po + 10); }
}
void face_segno(Face *f, u32 g, int *av, int bb[4]) { *av = adv(f, g); u32 n; u8 *p = gdat(f, g, &n); bb[0] = bb[1] = bb[2] = bb[3] = 0; if (p && n >= 10) for (int i = 0; i < 4; i++) bb[i] = s16(p + 2 + i * 2); }
Glyph *segno_mat(Face *f, u32 g, const float m[6], int grosso) { Glyph *o = xalloc(sizeof *o); lock(&fl_); segno(o, f, g, (M6) { m[0], m[1], m[2], m[3], m[4], m[5] }, grosso); unlock(&fl_); return o; }
void face_contorno(Face *f, u32 g, const float m[6], void (*fn)(void *, const float *, int), void *x) { Ras r = { 0 }; r.fn = fn; r.x = x; float bb[4] = { 1e9, 1e9, -1e9, -1e9 }; outl(f, g, (M6) { m[0], m[1], m[2], m[3], m[4], m[5] }, &r, bb, 0); }
