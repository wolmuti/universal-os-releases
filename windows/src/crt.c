// Libreria C (msvcrt e ucrtbase): testo formattato, file, numeri, tempo, avvio.
#include "osu.h"
#define _fmode k__fmode // ld non esporta un simbolo con questo nome
#pragma GCC optimize("no-tree-loop-distribute-patterns")
typedef long double ld;
#define EINVAL_ 22

// ---------------- numeri con la virgola ----------------
// Cifre decimali esatte: x = m * 2^e con aritmetica in base 10^9.
static int digits(double x, char *out, int *pt) { // out: tutte le cifre significative; pt: cifre prima della virgola
    u64 b; memcpy(&b, &x, 8); int e = (int)(b >> 52 & 0x7FF); u64 m = b & 0xFFFFFFFFFFFFFull; if (e) m |= 1ull << 52; else e = 1; e -= 1075;
    if (!m) { out[0] = '0'; *pt = 1; return 1; }
    while (!(m & 1)) { m >>= 1; e++; }
    u32 a[130]; int n = 0; u64 t = m; while (t) { a[n++] = (u32)(t % 1000000000); t /= 1000000000; } int frac = 0;
    if (e >= 0) { while (e > 0) { int s = e > 29 ? 29 : e; u64 c = 0; for (int i = 0; i < n; i++) { u64 v = ((u64)a[i] << s) + c; a[i] = (u32)(v % 1000000000); c = v / 1000000000; } if (c) a[n++] = (u32)c; e -= s; } }
    else { frac = -e; int k = frac; while (k > 0) { int s = k > 12 ? 12 : k; u32 f5 = 1; for (int i = 0; i < s; i++) f5 *= 5; u64 c = 0; for (int i = 0; i < n; i++) { u64 v = (u64)a[i] * f5 + c; a[i] = (u32)(v % 1000000000); c = v / 1000000000; } if (c) a[n++] = (u32)c; k -= s; } }
    int l = 0; for (int i = n - 1; i >= 0; i--) { char q[9]; u32 v = a[i]; for (int j = 8; j >= 0; j--) { q[j] = '0' + v % 10; v /= 10; } int j = 0; if (i == n - 1) while (j < 8 && q[j] == '0') j++; for (; j < 9; j++) out[l++] = q[j]; }
    *pt = l - frac; while (l > 1 && out[l - 1] == '0') l--; return l;
}
static int roundd(char *d, int n, int keep, int *pt) { // arrotonda a `keep` cifre (al pari piu' vicino solo se esatto)
    if (keep >= n) return n; if (keep < 0) { d[0] = '0'; *pt = 1; return 0; } int up = d[keep] > '5' || (d[keep] == '5' && (n > keep + 1 || (keep ? (d[keep - 1] - '0') & 1 : 0) || 1));
    n = keep; if (up) { int i = n - 1; while (i >= 0 && d[i] == '9') { d[i] = '0'; i--; } if (i >= 0) d[i]++; else { memmove(d + 1, d, n); d[0] = '1'; (*pt)++; if (n == 0) n = 1; } } return n;
}
static int fmtd(double x, int c, int prec, int alt, char *o, int bits3) { // restituisce la lunghezza (senza segno)
    static const char *nm[2][2] = { { "inf", "nan" }, { "INF", "NAN" } }; u64 b; memcpy(&b, &x, 8); int up = c >= 'A' && c <= 'Z', lcx = c | 32;
    if ((b >> 52 & 0x7FF) == 0x7FF) { strcpy(o, nm[up][!!(b << 12)]); return 3; } b &= ~(1ull << 63); memcpy(&x, &b, 8);
    if (lcx == 'a') { int e = (int)(b >> 52); u64 m = b << 12 >> 12; int k = sfA(o, 60, "0x%d.", e ? 1 : 0); if (prec < 0) prec = 13; if (prec < 13) { m += 1ull << (52 - prec * 4 - 1); if (m >> 52) { o[2]++; m &= ~(1ull << 52); } } for (int i = 0; i < prec; i++) { o[k++] = "0123456789abcdef"[i < 13 ? m >> (48 - i * 4) & 15 : 0]; } if (!prec && !alt) k--; k += sfA(o + k, 10, "p%+d", b ? (e ? e - 1023 : -1022) : 0); if (up) for (int i = 0; i < k; i++) if (o[i] >= 'a' && o[i] <= 'z') o[i] -= 32; return k; }
    char *d = xmalloc(1200); int pt, n = digits(x, d + 1, &pt); char *z = d + 1; int k = 0; if (prec < 0) prec = 6; int g = lcx == 'g', ex = 0; if (g && !prec) prec = 1; int zero = z[0] == '0' && n == 1;
    if (g) { n = roundd(z, n, prec, &pt); while (n > 1 && z[n - 1] == '0') n--; int e = zero ? 0 : pt - 1; if (e < -4 || e >= prec) { ex = 1; prec = alt ? prec - 1 : n - 1; } else { prec = alt ? prec - 1 - e : MAXI(0, n - pt); } } else if (lcx == 'e') { ex = 1; n = roundd(z, n, prec + 1, &pt); } else { n = roundd(z, n, pt + prec, &pt); }
    if (ex) { int e = zero ? 0 : pt - 1; o[k++] = n ? z[0] : '0'; if (prec || alt) o[k++] = '.'; for (int i = 1; i <= prec; i++) o[k++] = i < n ? z[i] : '0'; o[k++] = up ? 'E' : 'e'; o[k++] = e < 0 ? '-' : '+'; if (e < 0) e = -e; if (e >= 100 || bits3) { o[k++] = '0' + e / 100; } o[k++] = '0' + e / 10 % 10; o[k++] = '0' + e % 10; }
    else { if (pt <= 0) o[k++] = '0'; for (int i = 0; i < pt; i++) o[k++] = i < n ? z[i] : '0'; if (prec || alt) o[k++] = '.'; for (int i = 0; i < prec; i++) { int j = pt + i; o[k++] = j >= 0 && j < n ? z[j] : '0'; } }
    o[k] = 0; xfree(d); return k;
}
static const ld p10[] = { 1e1L, 1e2L, 1e4L, 1e8L, 1e16L, 1e32L, 1e64L, 1e128L, 1e256L, 1e512L, 1e1024L, 1e2048L, 1e4096L };
static ld scale10(ld v, int e) { int n = e < 0 ? -e : e; ld p = 1; for (int i = 0; n && i < 13; i++, n >>= 1) if (n & 1) p *= p10[i]; return e < 0 ? v / p : v * p; }
ld todbl_(const WCHAR *s, int *len) {
    const WCHAR *p = s; while (ctypeW(*p) & C1_SPACE) p++; int neg = 0; if (*p == '-' || *p == '+') neg = *p++ == '-'; ld v = 0; const WCHAR *q = p;
    if (!_wcsnicmp(p, L"inf", 3)) { v = __builtin_infl(); p += _wcsnicmp(p, L"infinity", 8) ? 3 : 8; } else if (!_wcsnicmp(p, L"nan", 3)) { v = __builtin_nanl(""); p += 3; }
    else if (p[0] == '0' && (p[1] | 32) == 'x') { p += 2; int e = 0, dot = 0; for (;; p++) { int d = *p >= '0' && *p <= '9' ? *p - '0' : (*p | 32) >= 'a' && (*p | 32) <= 'f' ? (*p | 32) - 'a' + 10 : -1; if (d >= 0) { v = v * 16 + d; if (dot) e -= 4; } else if (*p == '.' && !dot) dot = 1; else break; } if ((*p | 32) == 'p') { p++; int s2 = 0, x = 0; if (*p == '-' || *p == '+') s2 = *p++ == '-'; while (*p >= '0' && *p <= '9') x = x * 10 + *p++ - '0'; e += s2 ? -x : x; } while (e > 0) { v *= 2; e--; } while (e < 0) { v /= 2; e++; } }
    else { u64 m = 0; int e = 0, any = 0, dot = 0; for (;; p++) { if (*p >= '0' && *p <= '9') { any = 1; if (m < 1000000000000000000ull) { m = m * 10 + *p - '0'; if (dot) e--; } else if (!dot) e++; } else if (*p == '.' && !dot) dot = 1; else break; } if (!any) { *len = 0; return 0; } if ((*p | 32) == 'e') { const WCHAR *k = p + 1; int s2 = 0, x = 0; if (*k == '-' || *k == '+') s2 = *k++ == '-'; if (*k >= '0' && *k <= '9') { while (*k >= '0' && *k <= '9') { if (x < 10000) x = x * 10 + *k - '0'; k++; } e += s2 ? -x : x; p = k; } } v = m; if (m && e) v = e < -4900 ? 0 : e > 4900 ? __builtin_infl() : scale10(v, e); }
    *len = (int)(p - s); return neg ? -v : v;
}

// ---------------- printf ----------------
// Una sola versione per caratteri stretti e larghi. Le stringhe strette escono come byte.
typedef struct { void *o; size_t cap, n; int wide; FI *file; } Out;
static void oc(Out *o, u32 c) { if (o->file) { if (o->wide) { WCHAR w = c; char b[4]; int k = WideCharToMultiByte(0, 0, &w, 1, b, 4, 0, 0); for (int i = 0; i < k; i++) fputc(b[i], o->file); } else fputc(c, o->file); } else if (o->n < o->cap) { if (o->wide) ((WCHAR *)o->o)[o->n] = (WCHAR)c; else ((char *)o->o)[o->n] = (char)c; } o->n++; }
static void pad(Out *o, int n, int c) { while (n-- > 0) oc(o, c); }
static void core(Out *o, const void *f0, va_list ap, int ucrt) {
    int W = o->wide; const char *fa = f0; const WCHAR *fw = f0;
#define CH (W ? *fw : (u8)*fa)
#define NX (W ? (void)fw++ : (void)fa++)
    while (CH) {
        u32 c = CH; NX; if (c != '%') { oc(o, c); continue; } if (CH == '%') { oc(o, '%'); NX; continue; }
        int left = 0, plus = 0, sp = 0, alt = 0, zero = 0, width = 0, prec = -1, sz = 4, wch = -1;
        for (;; NX) { c = CH; if (c == '-') left = 1; else if (c == '+') plus = 1; else if (c == ' ') sp = 1; else if (c == '#') alt = 1; else if (c == '0') zero = 1; else break; }
        if (CH == '*') { NX; width = va_arg(ap, int); if (width < 0) { left = 1; width = -width; } } else while (CH >= '0' && CH <= '9') { width = width * 10 + CH - '0'; NX; }
        if (CH == '.') { NX; prec = 0; if (CH == '*') { NX; prec = va_arg(ap, int); } else while (CH >= '0' && CH <= '9') { prec = prec * 10 + CH - '0'; NX; } }
        int L = 0;
        for (;;) { c = CH; if (c == 'l') { NX; if (CH == 'l') { NX; sz = 8; } else { sz = 4; wch = 1; } } else if (c == 'h') { NX; wch = 0; if (CH == 'h') { NX; sz = 1; } else sz = 2; } else if (c == 'I') { NX; if (CH == '6') { NX; NX; sz = 8; } else if (CH == '3') { NX; NX; sz = 4; } else sz = sizeof(void *); } else if (c == 'z' || c == 't') { NX; sz = sizeof(void *); } else if (c == 'j') { NX; sz = 8; } else if (c == 'w') { NX; wch = 1; } else if (c == 'L') { NX; L = 1; } else if (c == 'q') { NX; sz = 8; } else break; }
        c = CH; if (!c) break; NX; char b[420]; char *s = b; int n = 0; const char *pre = "";
        switch (c) {
        case 'd': case 'i': case 'u': case 'x': case 'X': case 'o': case 'p': case 'b': {
            u64 v; if (c == 'p') { v = (uintptr_t)va_arg(ap, void *); prec = sizeof(void *) * 2; c = 'X'; } else if (sz == 8) v = va_arg(ap, u64); else { int t = va_arg(ap, int); v = c == 'd' || c == 'i' ? (u64)(i64)(sz == 2 ? (short)t : sz == 1 ? (signed char)t : t) : sz == 2 ? (u16)t : sz == 1 ? (u8)t : (u32)t; }
            if (c == 'd' || c == 'i') { if ((i64)v < 0) { pre = "-"; v = -v; } else if (plus) pre = "+"; else if (sp) pre = " "; }
            u32 bs = c == 'x' || c == 'X' ? 16 : c == 'o' ? 8 : c == 'b' ? 2 : 10; const char *dg = c == 'X' ? "0123456789ABCDEF" : "0123456789abcdef"; if (alt && v && bs == 16) pre = c == 'x' ? "0x" : "0X"; char *e = b + 400; s = e; while (v) { *--s = dg[v % bs]; v /= bs; } if (alt && bs == 8 && (s == e || *s != '0')) *--s = '0'; if (prec > 300) prec = 300; while (e - s < (prec < 0 ? 1 : prec)) *--s = '0'; n = (int)(e - s); if (prec >= 0) zero = 0; break; }
        case 'e': case 'E': case 'f': case 'F': case 'g': case 'G': case 'a': case 'A': { double x = va_arg(ap, double); u64 u; memcpy(&u, &x, 8); pre = u >> 63 ? "-" : plus ? "+" : sp ? " " : ""; if (prec > 1000) prec = 1000; s = xmalloc(1500); n = fmtd(x, c, prec, alt, s, 0); if ((u >> 52 & 0x7FF) == 0x7FF) zero = 0; break; }
        case 'c': case 'C': { u32 v = va_arg(ap, int); int w = c == 'c' ? (wch >= 0 ? wch : W) : (wch >= 0 ? wch : !W); if (!left) pad(o, width - 1, zero ? '0' : ' '); if (w == W) oc(o, W ? (WCHAR)v : (u8)v); else if (W) { char t = v; WCHAR x = 0; MultiByteToWideChar(0, 0, &t, 1, &x, 1); oc(o, x); } else { WCHAR x = v; char t[4]; int k = WideCharToMultiByte(0, 0, &x, 1, t, 4, 0, 0); for (int i = 0; i < k; i++) oc(o, (u8)t[i]); } if (left) pad(o, width - 1, ' '); continue; }
        case 's': case 'S': case 'Z': {
            void *p = va_arg(ap, void *); int w = c == 's' ? (wch >= 0 ? wch : W) : (wch >= 0 ? wch : !W); if (c == 'Z') { if (p) { struct { u16 l, m; void *b; } *us = p; prec = w ? us->l / 2 : us->l; p = us->b; } }
            if (!p) { p = w ? (void *)L"(null)" : (void *)"(null)"; } int l = w ? (prec < 0 ? wcslen(p) : wcsnlen(p, prec)) : (prec < 0 ? strlen(p) : strnlen(p, prec)); void *tmp = 0;
            if (w != W) { if (W) { tmp = xmalloc(l * 2 + 2); l = l ? MultiByteToWideChar(0, 0, p, l, tmp, l) : 0; } else { int k = l ? WideCharToMultiByte(0, 0, p, l, 0, 0, 0, 0) : 0; tmp = xmalloc(k + 1); l = k ? WideCharToMultiByte(0, 0, p, l, tmp, k, 0, 0) : 0; } p = tmp; }
            if (!left) pad(o, width - l, zero ? '0' : ' '); for (int i = 0; i < l; i++) oc(o, W ? ((WCHAR *)p)[i] : ((u8 *)p)[i]); if (left) pad(o, width - l, ' '); xfree(tmp); continue; }
        case 'n': *va_arg(ap, int *) = (int)o->n; continue;
        default: oc(o, c); continue; }
        int pl = strlen(pre), tot = n + pl; if (!left && !zero) pad(o, width - tot, ' '); for (int i = 0; i < pl; i++) oc(o, pre[i]); if (!left && zero) pad(o, width - tot, '0'); for (int i = 0; i < n; i++) oc(o, (u8)s[i]); if (left) pad(o, width - tot, ' '); if (s < b || s > b + 420) xfree(s);
    }
}
int fmtA(char *o, size_t cap, const char *f, va_list ap) { Out u = { o, cap ? cap - 1 : 0, 0, 0, 0 }; core(&u, f, ap, 0); if (cap) o[MINI(u.n, cap - 1)] = 0; return (int)u.n; }
int fmtW(WCHAR *o, size_t cap, const WCHAR *f, va_list ap) { Out u = { o, cap ? cap - 1 : 0, 0, 1, 0 }; core(&u, f, ap, 0); if (cap) o[MINI(u.n, cap - 1)] = 0; return (int)u.n; }
int sfA(char *o, size_t cap, const char *f, ...) { va_list a; va_start(a, f); int r = fmtA(o, cap, f, a); va_end(a); return r; }
int sfW(WCHAR *o, size_t cap, const WCHAR *f, ...) { va_list a; va_start(a, f); int r = fmtW(o, cap, f, a); va_end(a); return r; }
int WINAPI wvsprintfA(LPSTR o, LPCSTR f, va_list a) { return fmtA(o, 1024, f, a); }
int WINAPI wvsprintfW(LPWSTR o, LPCWSTR f, va_list a) { return fmtW(o, 1024, f, a); }
int wsprintfA(LPSTR o, LPCSTR f, ...) { va_list a; va_start(a, f); return fmtA(o, 1024, f, a); }
int wsprintfW(LPWSTR o, LPCWSTR f, ...) { va_list a; va_start(a, f); return fmtW(o, 1024, f, a); }
#define V1(n, rt, args, last, call) rt n args { va_list a; va_start(a, last); rt r = call; va_end(a); return r; }
int vsprintf(char *o, const char *f, va_list a) { return fmtA(o, 0x7fffffff, f, a); }
V1(sprintf, int, (char *o, const char *f, ...), f, vsprintf(o, f, a))
int _vsnprintf(char *o, size_t n, const char *f, va_list a) { Out u = { o, n, 0, 0, 0 }; core(&u, f, a, 0); if (u.n < n) o[u.n] = 0; return u.n > n ? -1 : (int)u.n; }
V1(_snprintf, int, (char *o, size_t n, const char *f, ...), f, _vsnprintf(o, n, f, a))
int vsnprintf(char *o, size_t n, const char *f, va_list a) { return fmtA(o, n, f, a); }
V1(snprintf, int, (char *o, size_t n, const char *f, ...), f, fmtA(o, n, f, a))
int vsprintf_s(char *o, size_t n, const char *f, va_list a) { int r = fmtA(o, n, f, a); if (r >= (int)n) { o[0] = 0; return -1; } return r; }
V1(sprintf_s, int, (char *o, size_t n, const char *f, ...), f, vsprintf_s(o, n, f, a))
int _vsnprintf_s(char *o, size_t n, size_t c, const char *f, va_list a) { int r = fmtA(o, c == (size_t)-1 ? n : MINI(n, c + 1), f, a); return r >= (int)MINI(n, c == (size_t)-1 ? n : c + 1) ? -1 : r; }
V1(_snprintf_s, int, (char *o, size_t n, size_t c, const char *f, ...), f, _vsnprintf_s(o, n, c, f, a))
int _vscprintf(const char *f, va_list a) { return fmtA(0, 0, f, a); }
V1(_scprintf, int, (const char *f, ...), f, _vscprintf(f, a))
int _vscwprintf(const WCHAR *f, va_list a) { return fmtW(0, 0, f, a); }
V1(_scwprintf, int, (const WCHAR *f, ...), f, _vscwprintf(f, a))
int _vsnwprintf(WCHAR *o, size_t n, const WCHAR *f, va_list a) { Out u = { o, n, 0, 1, 0 }; core(&u, f, a, 0); if (u.n < n) o[u.n] = 0; return u.n > n ? -1 : (int)u.n; }
V1(_snwprintf, int, (WCHAR *o, size_t n, const WCHAR *f, ...), f, _vsnwprintf(o, n, f, a))
int _vswprintf(WCHAR *o, const WCHAR *f, va_list a) { return fmtW(o, 0x3fffffff, f, a); }
int vswprintf(WCHAR *o, const WCHAR *f, va_list a) { return fmtW(o, 0x3fffffff, f, a); }
V1(swprintf, int, (WCHAR *o, const WCHAR *f, ...), f, fmtW(o, 0x3fffffff, f, a))
V1(_swprintf, int, (WCHAR *o, const WCHAR *f, ...), f, fmtW(o, 0x3fffffff, f, a))
int vswprintf_s(WCHAR *o, size_t n, const WCHAR *f, va_list a) { int r = fmtW(o, n, f, a); if (r >= (int)n) { o[0] = 0; return -1; } return r; }
V1(swprintf_s, int, (WCHAR *o, size_t n, const WCHAR *f, ...), f, vswprintf_s(o, n, f, a))
int _vsnwprintf_s(WCHAR *o, size_t n, size_t c, const WCHAR *f, va_list a) { int r = fmtW(o, c == (size_t)-1 ? n : MINI(n, c + 1), f, a); return r >= (int)MINI(n, c == (size_t)-1 ? n : c + 1) ? -1 : r; }
V1(_snwprintf_s, int, (WCHAR *o, size_t n, size_t c, const WCHAR *f, ...), f, _vsnwprintf_s(o, n, c, f, a))
int __stdio_common_vsprintf(u64 op, char *o, size_t n, const char *f, void *l, va_list a) { Out u = { o, o ? n : 0, 0, 0, 0 }; core(&u, f, a, 1); if (o && n) { if (u.n < n) o[u.n] = 0; else if (!(op & 1)) o[n - 1] = 0; } return u.n >= n && o && !(op & 2) && !(op & 1) && 0 ? -1 : (int)u.n; }
int __stdio_common_vsprintf_s(u64 op, char *o, size_t n, const char *f, void *l, va_list a) { return vsprintf_s(o, n, f, a); }
int __stdio_common_vsnprintf_s(u64 op, char *o, size_t n, size_t c, const char *f, void *l, va_list a) { return _vsnprintf_s(o, n, c, f, a); }
int __stdio_common_vswprintf(u64 op, WCHAR *o, size_t n, const WCHAR *f, void *l, va_list a) { Out u = { o, o ? n : 0, 0, 1, 0 }; core(&u, f, a, 1); if (o && n) { if (u.n < n) o[u.n] = 0; else o[n - 1] = 0; } return (int)u.n; }
int __stdio_common_vswprintf_s(u64 op, WCHAR *o, size_t n, const WCHAR *f, void *l, va_list a) { return vswprintf_s(o, n, f, a); }
int __stdio_common_vsnwprintf_s(u64 op, WCHAR *o, size_t n, size_t c, const WCHAR *f, void *l, va_list a) { return _vsnwprintf_s(o, n, c, f, a); }

// ---------------- errno e simili ----------------
int *_errno(void) { return &td()->err_no; }
unsigned long *__doserrno(void) { return &td()->doserr; }
int _get_errno(int *e) { *e = td()->err_no; return 0; }
int _set_errno(int e) { td()->err_no = e; return 0; }
static int err2(DWORD e) { switch (e) { case ERROR_FILE_NOT_FOUND: case ERROR_PATH_NOT_FOUND: case ERROR_INVALID_NAME: return 2; case ERROR_ACCESS_DENIED: case ERROR_SHARING_VIOLATION: return 13; case ERROR_ALREADY_EXISTS: case ERROR_FILE_EXISTS: return 17; case ERROR_INVALID_HANDLE: return 9; case ERROR_NOT_ENOUGH_MEMORY: return 12; case ERROR_DISK_FULL: return 28; case ERROR_BROKEN_PIPE: return 32; case ERROR_DIR_NOT_EMPTY: return 41; default: return EINVAL_; } }
static int seterr(void) { DWORD e = GetLastError(); td()->doserr = e; td()->err_no = err2(e); return -1; }
static const char *const emsg[] = { "No error", "Operation not permitted", "No such file or directory", "No such process", "Interrupted function call", "Input/output error", "No such device or address", "Arg list too long", "Exec format error", "Bad file descriptor", "No child processes", "Resource temporarily unavailable", "Not enough space", "Permission denied", "Bad address", "Unknown error", "Resource device", "File exists", "Improper link", "No such device", "Not a directory", "Is a directory", "Invalid argument", "Too many open files in system", "Too many open files", "Inappropriate I/O control operation", "Unknown error", "File too large", "No space left on device", "Invalid seek", "Read-only file system", "Too many links", "Broken pipe", "Domain error", "Result too large" };
char *strerror(int e) { return (char *)(e >= 0 && e < LEN(emsg) ? emsg[e] : e == 41 ? "Directory not empty" : "Unknown error"); }
int strerror_s(char *b, size_t n, int e) { lstrcpynA(b, strerror(e), (int)n); return 0; }
WCHAR *_wcserror(int e) { static WCHAR b[64]; WCHAR *w = A2W(strerror(e)); lstrcpynW(b, w, 64); xfree(w); return b; }
char *_sys_errlist[1]; int _sys_nerr = 0;

// ---------------- file di basso livello ----------------
typedef struct { HANDLE h; int text, app, tty; } Fd; static Fd fds[512]; static Lock fdl;
static int fdnew(HANDLE h, int text, int app) { lock(&fdl); for (int i = 0; i < 512; i++) if (!fds[i].h) { fds[i].h = h; fds[i].text = text; fds[i].app = app; fds[i].tty = GetFileType(h) == FILE_TYPE_CHAR; unlock(&fdl); return i; } unlock(&fdl); td()->err_no = 24; return -1; }
int _fmode, _commode; static int crt_up;
FI _iob[20]; static FI *extra[256]; static Lock fl_;
static void crt_init(void) {
    if (InterlockedExchange((LONG *)&crt_up, 1)) return;
    for (int i = 0; i < 3; i++) { HANDLE h = GetStdHandle(-10 - i); fds[i].h = h ? h : (HANDLE)-1; fds[i].text = 1; fds[i].tty = h && GetFileType(h) == FILE_TYPE_CHAR; _iob[i]._file = i; _iob[i]._flag = i ? 2 : 1; }
}
FI *__iob_func(void) { crt_init(); return _iob; } FI *__p__iob(void) { return __iob_func(); }
FI *__acrt_iob_func(int i) { crt_init(); return &_iob[i]; }
static HANDLE fh(int fd) { crt_init(); if (fd < 0 || fd >= 512 || !fds[fd].h) { td()->err_no = 9; return INVALID_HANDLE_VALUE; } return fds[fd].h; }
intptr_t _get_osfhandle(int fd) { return (intptr_t)fh(fd); }
int _open_osfhandle(intptr_t h, int f) { crt_init(); return fdnew((HANDLE)h, !!(f & 0x4000), !!(f & 8)); }
enum { _O_WR = 1, _O_RW = 2, _O_APP = 8, _O_CREAT_ = 0x100, _O_TRUNC_ = 0x200, _O_EXCL_ = 0x400, _O_TEXT_ = 0x4000, _O_BIN = 0x8000 };
static int umask_ = 0;
int _wopen(const WCHAR *n, int f, ...) {
    crt_init(); DWORD a = f & _O_RW ? GENERIC_READ | GENERIC_WRITE : f & _O_WR ? GENERIC_WRITE : GENERIC_READ, d = f & _O_CREAT_ ? (f & _O_EXCL_ ? CREATE_NEW : f & _O_TRUNC_ ? CREATE_ALWAYS : OPEN_ALWAYS) : f & _O_TRUNC_ ? TRUNCATE_EXISTING : OPEN_EXISTING;
    HANDLE h = CreateFileW(n, a, 7, 0, d, f & 0x40 ? FILE_FLAG_DELETE_ON_CLOSE : 0, 0); if (h == INVALID_HANDLE_VALUE) return seterr(); int text = f & _O_BIN ? 0 : f & _O_TEXT_ ? 1 : _fmode != _O_BIN; int r = fdnew(h, text, !!(f & _O_APP)); return r;
}
int _open(const char *n, int f, ...) { WCHAR *w = A2W(n); int r = _wopen(w, f, 0600); xfree(w); return r; }
int _sopen(const char *n, int f, int s, ...) { return _open(n, f, 0600); } int _wsopen(const WCHAR *n, int f, int s, ...) { return _wopen(n, f, 0600); }
int _sopen_s(int *o, const char *n, int f, int s, int m) { *o = _open(n, f, m); return *o < 0 ? td()->err_no : 0; } int _wsopen_s(int *o, const WCHAR *n, int f, int s, int m) { *o = _wopen(n, f, m); return *o < 0 ? td()->err_no : 0; }
int _sopen_dispatch(const char *n, int f, int s, int m, int *o, int x) { return _sopen_s(o, n, f, s, m); } int _wsopen_dispatch(const WCHAR *n, int f, int s, int m, int *o, int x) { return _wsopen_s(o, n, f, s, m); }
int _creat(const char *n, int m) { return _open(n, _O_CREAT_ | _O_TRUNC_ | _O_RW); }
int _wcreat(const WCHAR *n, int m) { return _wopen(n, _O_CREAT_ | _O_TRUNC_ | _O_RW, 0600); }
int _close(int fd) { HANDLE h = fh(fd); if (h == INVALID_HANDLE_VALUE) return -1; fds[fd].h = 0; return CloseHandle(h) ? 0 : seterr(); }
int _read(int fd, void *b, unsigned n) {
    HANDLE h = fh(fd); DWORD g; if (h == INVALID_HANDLE_VALUE) return -1; if (!n) return 0; if (!ReadFile(h, b, n, &g, 0)) return GetLastError() == ERROR_BROKEN_PIPE ? 0 : seterr(); if (!fds[fd].text) return g;
    char *s = b, *d = b; for (DWORD i = 0; i < g; i++) { if (s[i] == '\r' && i + 1 == g && !fds[fd].tty) { char c; DWORD k; if (ReadFile(h, &c, 1, &k, 0) && k) { if (c == '\n') *d++ = '\n'; else { *d++ = '\r'; SetFilePointer(h, -1, 0, 1); } } else *d++ = '\r'; } else if (s[i] == '\r' && i + 1 < g && s[i + 1] == '\n') continue; else if (s[i] == 26) { break; } else *d++ = s[i]; } return (int)(d - (char *)b);
}
int _write(int fd, const void *b, unsigned n) {
    HANDLE h = fh(fd); DWORD g; if (h == INVALID_HANDLE_VALUE) return -1; if (fds[fd].app) SetFilePointer(h, 0, 0, 2);
    if (fds[fd].tty) { WCHAR *w = xmalloc(n * 2 + 2); int k = n ? MultiByteToWideChar(GetConsoleOutputCP() == 850 ? 1252 : GetConsoleOutputCP(), 0, b, n, w, n) : 0; if (k) WriteConsoleW(h, w, k, &g, 0); xfree(w); return n; }
    if (!fds[fd].text) return n == 0 || WriteFile(h, b, n, &g, 0) ? (int)n : seterr(); const char *s = b; int nl = 0; for (unsigned i = 0; i < n; i++) nl += s[i] == '\n'; char *t = xmalloc(n + nl + 1), *d = t; for (unsigned i = 0; i < n; i++) { if (s[i] == '\n') *d++ = '\r'; *d++ = s[i]; } BOOL ok = d == t || WriteFile(h, t, (DWORD)(d - t), &g, 0); xfree(t); return ok ? (int)n : seterr();
}
i64 _lseeki64(int fd, i64 o, int m) { HANDLE h = fh(fd); LARGE_INTEGER a = { .QuadPart = o }, r; if (h == INVALID_HANDLE_VALUE) return -1; return SetFilePointerEx(h, a, &r, m) ? r.QuadPart : seterr(); }
long _lseek(int fd, long o, int m) { return (long)_lseeki64(fd, o, m); } long _tell(int fd) { return _lseek(fd, 0, 1); } i64 _telli64(int fd) { return _lseeki64(fd, 0, 1); }
int _isatty(int fd) { crt_init(); return fd >= 0 && fd < 512 && fds[fd].h && fds[fd].tty ? 64 : 0; }
int _setmode(int fd, int m) { if (fh(fd) == INVALID_HANDLE_VALUE) return -1; int o = fds[fd].text ? _O_TEXT_ : _O_BIN; fds[fd].text = m != _O_BIN; return o; }
int _dup(int fd) { HANDLE h = fh(fd), n; if (h == INVALID_HANDLE_VALUE || !DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &n, 0, 0, 2)) return -1; return fdnew(n, fds[fd].text, fds[fd].app); }
int _dup2(int a, int b) { HANDLE h = fh(a), n; if (h == INVALID_HANDLE_VALUE || b < 0 || b >= 512) return -1; DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &n, 0, 0, 2); if (fds[b].h) _close(b); fds[b] = fds[a]; fds[b].h = n; if (b < 3) SetStdHandle(-10 - b, n); return 0; }
int _commit(int fd) { return 0; } int _locking(int f, int m, long n) { return 0; } int _pipe(int *p, unsigned n, int m) { HANDLE r, w; crt_init(); if (!CreatePipe(&r, &w, 0, 0)) return seterr(); p[0] = fdnew(r, !(m & _O_BIN), 0); p[1] = fdnew(w, !(m & _O_BIN), 0); return 0; }
int _chsize(int fd, long n) { i64 p = _telli64(fd); _lseeki64(fd, n, 0); BOOL r = SetEndOfFile(fh(fd)); _lseeki64(fd, p, 0); return r ? 0 : -1; } int _chsize_s(int fd, i64 n) { i64 p = _telli64(fd); _lseeki64(fd, n, 0); BOOL r = SetEndOfFile(fh(fd)); _lseeki64(fd, p, 0); return r ? 0 : td()->err_no; }
i64 _filelengthi64(int fd) { LARGE_INTEGER n; return GetFileSizeEx(fh(fd), &n) ? n.QuadPart : -1; } long _filelength(int fd) { return (long)_filelengthi64(fd); } int _eof(int fd) { return _telli64(fd) >= _filelengthi64(fd); }
int _umask(int m) { int o = umask_; umask_ = m; return o; } int _umask_s(int m, int *o) { *o = umask_; umask_ = m; return 0; }
#define WA(n, wn) int n(const char *p) { WCHAR *w = A2W(p); int r = wn(w); xfree(w); return r; }
#define WA2(n, wn, T) int n(const char *p, T a) { WCHAR *w = A2W(p); int r = wn(w, a); xfree(w); return r; }
int _waccess(const WCHAR *p, int m) { DWORD a = GetFileAttributesW(p); if (a == INVALID_FILE_ATTRIBUTES) return seterr(); if (m & 2 && a & 1) { td()->err_no = 13; return -1; } return 0; } WA2(_access, _waccess, int ) int _access_s(const char *p, int m) { return _access(p, m) ? td()->err_no : 0; } int _waccess_s(const WCHAR *p, int m) { return _waccess(p, m) ? td()->err_no : 0; }
int _wunlink(const WCHAR *p) { return DeleteFileW(p) ? 0 : seterr(); } WA(_unlink, _wunlink) WA(remove, _wunlink) WA(unlink, _wunlink) int _wremove(const WCHAR *p) { return _wunlink(p); }
int _wmkdir(const WCHAR *p) { return CreateDirectoryW(p, 0) ? 0 : seterr(); } WA(_mkdir, _wmkdir) int _wrmdir(const WCHAR *p) { return RemoveDirectoryW(p) ? 0 : seterr(); } WA(_rmdir, _wrmdir) int _wchdir(const WCHAR *p) { return SetCurrentDirectoryW(p) ? 0 : seterr(); } WA(_chdir, _wchdir)
int _wchmod(const WCHAR *p, int m) { return SetFileAttributesW(p, m & 0x80 ? 0x80 : 1) ? 0 : seterr(); } WA2(_chmod, _wchmod, int )
int _wrename(const WCHAR *a, const WCHAR *b) { return MoveFileW(a, b) ? 0 : seterr(); } int rename(const char *a, const char *b) { return MoveFileA(a, b) ? 0 : seterr(); }
char *_getcwd(char *b, int n) { if (!b) b = malloc(n < 260 ? 260 : n), n = n < 260 ? 260 : n; return GetCurrentDirectoryA(n, b) < (DWORD)n ? b : 0; } WCHAR *_wgetcwd(WCHAR *b, int n) { if (!b) b = malloc((n < 260 ? 260 : n) * 2), n = n < 260 ? 260 : n; return GetCurrentDirectoryW(n, b) < (DWORD)n ? b : 0; }
char *_getdcwd(int d, char *b, int n) { return _getcwd(b, n); } int _getdrive(void) { WCHAR w[300]; GetCurrentDirectoryW(300, w); return upW(w[0]) - 'A' + 1; } int _chdrive(int d) { WCHAR w[4] = { 'A' + d - 1, ':', '\\', 0 }; return _wchdir(w); }
char *_fullpath(char *o, const char *p, size_t n) { if (!o) { n = 1024; o = malloc(n); } return GetFullPathNameA(p, (DWORD)n, o, 0) < n ? o : 0; } WCHAR *_wfullpath(WCHAR *o, const WCHAR *p, size_t n) { if (!o) { n = 1024; o = malloc(n * 2); } return GetFullPathNameW(p, (DWORD)n, o, 0) < n ? o : 0; }
// stat in tutte le sue forme
typedef struct { int dev; u16 ino, mode; short nl, uid, gid; int rdev; u64 size; i64 at, mt, ct; } St;
static i64 ut(FILETIME f) { return (i64)(*(u64 *)&f / 10000000) - 11644473600ll; }
static int st_h(HANDLE h, St *s) { memset(s, 0, sizeof *s); BY_HANDLE_FILE_INFORMATION i; DWORD t = GetFileType(h); s->nl = 1; if (t == FILE_TYPE_CHAR) { s->mode = 0x2000 | 0600; return 0; } if (t == FILE_TYPE_PIPE) { s->mode = 0x1000 | 0600; return 0; } if (!GetFileInformationByHandle(h, &i)) return seterr(); s->mode = (i.dwFileAttributes & 16 ? 0x4000 | 0111 : 0x8000) | 0444 | (i.dwFileAttributes & 1 ? 0 : 0222); s->size = (u64)i.nFileSizeHigh << 32 | i.nFileSizeLow; s->at = ut(i.ftLastAccessTime); s->mt = s->ct = ut(i.ftLastWriteTime); return 0; }
static int st_w(const WCHAR *p, St *s) { memset(s, 0, sizeof *s); WIN32_FILE_ATTRIBUTE_DATA d; if (!GetFileAttributesExW(p, 0, &d)) return seterr(); s->nl = 1; s->dev = s->rdev = 2; int x = 0; const WCHAR *e = wcsrchr(p, '.'); if (e && (!_wcsicmp(e, L".exe") || !_wcsicmp(e, L".bat") || !_wcsicmp(e, L".cmd") || !_wcsicmp(e, L".com"))) x = 0111; s->mode = (d.dwFileAttributes & 16 ? 0x4000 | 0111 : 0x8000 | x) | 0444 | (d.dwFileAttributes & 1 ? 0 : 0222); s->size = (u64)d.nFileSizeHigh << 32 | d.nFileSizeLow; s->at = ut(d.ftLastAccessTime); s->mt = s->ct = ut(d.ftLastWriteTime); return 0; }
typedef struct { u32 dev; u16 ino, mode; short nl, uid, gid; u32 rdev; i32 size; i32 at, mt, ct; } S32; typedef struct { u32 dev; u16 ino, mode; short nl, uid, gid; u32 rdev; i32 size; i64 at, mt, ct; } S64a; typedef struct { u32 dev; u16 ino, mode; short nl, uid, gid; u32 rdev; i64 size; i64 at, mt, ct; } S6464; typedef struct { u32 dev; u16 ino, mode; short nl, uid, gid; u32 rdev; i64 size; i32 at, mt, ct; } S32i64;
#define ST(suf, T) static int c##suf(int r, St *s, T *o) { if (r) return r; memset(o, 0, sizeof *o); o->dev = s->dev; o->mode = s->mode; o->nl = s->nl; o->rdev = s->rdev; o->size = s->size; o->at = s->at; o->mt = s->mt; o->ct = s->ct; return 0; } \
 int _wstat##suf(const WCHAR *p, T *o) { St s; return c##suf(st_w(p, &s), &s, o); } int _stat##suf(const char *p, T *o) { St s; WCHAR *w = A2W(p); int r = st_w(w, &s); xfree(w); return c##suf(r, &s, o); } int _fstat##suf(int fd, T *o) { St s; HANDLE h = fh(fd); return h == INVALID_HANDLE_VALUE ? -1 : c##suf(st_h(h, &s), &s, o); }
ST(32, S32) ST(64i32, S64a) ST(64, S6464) ST(32i64, S32i64)
#ifdef _WIN64
#define SDEF S64a
#define SI64 S6464
#define SCALL(x) x##64i32
#define SCALL6(x) x##64
#else
#define SDEF S32
#define SI64 S32i64
#define SCALL(x) x##32
#define SCALL6(x) x##32i64
#endif
int _stat(const char *p, SDEF *o) { return SCALL(_stat)(p, o); } int _wstat(const WCHAR *p, SDEF *o) { return SCALL(_wstat)(p, o); } int _fstat(int f, SDEF *o) { return SCALL(_fstat)(f, o); } int _stati64(const char *p, SI64 *o) { return SCALL6(_stat)(p, o); } int _wstati64(const WCHAR *p, SI64 *o) { return SCALL6(_wstat)(p, o); } int _fstati64(int f, SI64 *o) { return SCALL6(_fstat)(f, o); }
static int utset(HANDLE h, i64 a, i64 m) { u64 x = (a + 11644473600ll) * 10000000, y = (m + 11644473600ll) * 10000000; return SetFileTime(h, 0, (FILETIME *)&x, (FILETIME *)&y) ? 0 : -1; }
int _futime64(int fd, i64 *t) { i64 n = ut(*(FILETIME *)&(u64) { real_100ns() }); return utset(fh(fd), t ? t[0] : n, t ? t[1] : n); } int _futime32(int fd, i32 *t) { i64 x[2]; if (t) { x[0] = t[0]; x[1] = t[1]; } return _futime64(fd, t ? x : 0); }
int _wutime64(const WCHAR *p, i64 *t) { HANDLE h = CreateFileW(p, GENERIC_READ, 7, 0, 3, FILE_FLAG_BACKUP_SEMANTICS, 0); if (h == INVALID_HANDLE_VALUE) return seterr(); i64 n = ut(*(FILETIME *)&(u64) { real_100ns() }); int r = utset(h, t ? t[0] : n, t ? t[1] : n); CloseHandle(h); return r; } WA2(_utime64, _wutime64, i64 *) int _utime32(const char *p, i32 *t) { i64 x[2]; if (t) { x[0] = t[0]; x[1] = t[1]; } return _utime64(p, t ? x : 0); } int _wutime32(const WCHAR *p, i32 *t) { i64 x[2]; if (t) { x[0] = t[0]; x[1] = t[1]; } return _wutime64(p, t ? x : 0); } int _utime(const char *p, void *t) { return RVA64 ? _utime64(p, t) : _utime32(p, t); } int _wutime(const WCHAR *p, void *t) { return RVA64 ? _wutime64(p, t) : _wutime32(p, t); } int _futime(int fd, void *t) { return RVA64 ? _futime64(fd, t) : _futime32(fd, t); }

// ---------------- FILE ----------------
enum { F_R = 1, F_W = 2, F_EOF = 0x10, F_ERR = 0x20, F_RW = 0x80, F_UNGET = 0x1000, F_NBF = 4, F_DIRTY = 0x2000, F_LBF = 0x40, F_STR = 0x40000 };
#define BUFSZ 4096
int fflush(FI *f);
static void mkbuf(FI *f) { if (!f->_base) { f->_base = malloc(BUFSZ + 8); f->_bufsiz = BUFSZ; f->_ptr = f->_base; f->_cnt = 0; } }
static FI *fnew(void) { crt_init(); lock(&fl_); for (int i = 3; i < 20; i++) if (!_iob[i]._flag) { _iob[i]._flag = F_R; unlock(&fl_); return &_iob[i]; } for (int i = 0; i < 256; i++) { if (!extra[i]) extra[i] = calloc(1, sizeof(FI)); if (!extra[i]->_flag) { extra[i]->_flag = F_R; unlock(&fl_); return extra[i]; } } unlock(&fl_); return 0; }
static int mode(const WCHAR *m, int *of) { int f, o; switch (*m) { case 'r': f = F_R; o = 0; break; case 'w': f = F_W; o = _O_WR | _O_CREAT_ | _O_TRUNC_; break; case 'a': f = F_W; o = _O_WR | _O_CREAT_ | _O_APP; break; default: return 0; } int bt = 0; for (m++; *m && *m != ','; m++) { if (*m == '+') { f = F_RW; o = (o & ~3) | _O_RW; } else if (*m == 'b') bt = _O_BIN; else if (*m == 't') bt = _O_TEXT_; else if (*m == 'x') o |= _O_EXCL_; else if (*m == 'D') o |= 0x40; } *of = o | bt; return f; }
static FI *fop(int fd, int fl) { FI *f = fnew(); if (!f) return 0; memset(f, 0, sizeof *f); f->_flag = fl; f->_file = fd; return f; }
FI *_wfopen(const WCHAR *n, const WCHAR *m) { int o, f = mode(m, &o); if (!f) { td()->err_no = EINVAL_; return 0; } int fd = _wopen(n, o, 0600); return fd < 0 ? 0 : fop(fd, f); }
FI *fopen(const char *n, const char *m) { WCHAR *a = A2W(n), *b = A2W(m); FI *f = _wfopen(a, b); xfree(a); xfree(b); return f; } FI *_fsopen(const char *n, const char *m, int s) { return fopen(n, m); } FI *_wfsopen(const WCHAR *n, const WCHAR *m, int s) { return _wfopen(n, m); }
int fopen_s(FI **f, const char *n, const char *m) { *f = fopen(n, m); return *f ? 0 : td()->err_no; } int _wfopen_s(FI **f, const WCHAR *n, const WCHAR *m) { *f = _wfopen(n, m); return *f ? 0 : td()->err_no; }
FI *_fdopen(int fd, const char *m) { WCHAR *b = A2W(m); int o, f = mode(b, &o); xfree(b); if (fh(fd) == INVALID_HANDLE_VALUE) return 0; if (o & _O_BIN) fds[fd].text = 0; return fop(fd, f); } FI *_wfdopen(int fd, const WCHAR *m) { char *a = W2A(m); FI *f = _fdopen(fd, a); xfree(a); return f; }
int fflush(FI *f) { if (!f) { for (int i = 0; i < 20; i++) if (_iob[i]._flag & F_DIRTY) fflush(&_iob[i]); for (int i = 0; i < 256; i++) if (extra[i] && extra[i]->_flag & F_DIRTY) fflush(extra[i]); return 0; } if (f->_flag & F_DIRTY && f->_base) { int n = (int)(f->_ptr - f->_base); f->_flag &= ~F_DIRTY; f->_ptr = f->_base; f->_cnt = 0; if (n > 0 && _write(f->_file, f->_base, n) != n) { f->_flag |= F_ERR; return -1; } } return 0; }
int fclose(FI *f) { if (!f || !f->_flag) return -1; int r = fflush(f); if (f->_base && !(f->_flag & 0x100)) free(f->_base); if (!(f->_flag & F_STR)) r |= _close(f->_file); memset(f, 0, sizeof *f); return r; } int _fcloseall(void) { return 0; }
FI *freopen(const char *n, const char *m, FI *f) { fflush(f); if (!n) return f; FI *g = fopen(n, m); if (!g) return 0; int fd = f->_file; if (fd >= 0 && fd < 3) { _dup2(g->_file, fd); int fl = g->_flag; fds[fd].text = fds[g->_file].text; fclose(g); f->_flag = fl; f->_cnt = 0; f->_ptr = f->_base; return f; } _close(fd); *f = *g; memset(g, 0, sizeof *g); return f; } int freopen_s(FI **o, const char *n, const char *m, FI *f) { *o = freopen(n, m, f); return *o ? 0 : td()->err_no; } FI *_wfreopen(const WCHAR *n, const WCHAR *m, FI *f) { char *a = W2A(n), *b = W2A(m); FI *r = freopen(a, b, f); xfree(a); xfree(b); return r; }
static int rdsw(FI *f) { if (f->_flag & F_DIRTY) fflush(f); if (!(f->_flag & (F_R | F_RW))) { f->_flag |= F_ERR; return 0; } return 1; }
int _filbuf(FI *f) { if (!rdsw(f)) return -1; if (f->_flag & F_STR) { f->_flag |= F_EOF; f->_cnt = 0; return -1; } mkbuf(f); if (f == &_iob[0] && _iob[1]._flag & F_DIRTY) fflush(&_iob[1]); int n = _read(f->_file, f->_base, f->_flag & F_NBF ? 1 : f->_bufsiz); f->_ptr = f->_base; if (n <= 0) { f->_flag |= n ? F_ERR : F_EOF; f->_cnt = 0; return -1; } f->_cnt = n - 1; return (u8)*f->_ptr++; }
int fgetc(FI *f) { if (f->_cnt > 0 && !(f->_flag & F_DIRTY)) { f->_cnt--; return (u8)*f->_ptr++; } return _filbuf(f); }
int _flsbuf(int c, FI *f) { f->_cnt = 0; return fputc(c, f); }
int fputc(int c, FI *f) {
    crt_init(); if (f->_flag & F_STR) return -1; if (!(f->_flag & (F_W | F_RW))) { f->_flag |= F_ERR; return -1; } mkbuf(f); if (!(f->_flag & F_DIRTY)) { if (f->_cnt > 0) _lseeki64(f->_file, -f->_cnt, 1); f->_ptr = f->_base; f->_cnt = 0; f->_flag |= F_DIRTY; }
    *f->_ptr++ = (char)c; f->_cnt = 0; int tty = f->_file < 512 && fds[f->_file].tty; if (f->_flag & F_NBF || f == &_iob[2] || f->_ptr - f->_base >= f->_bufsiz || (c == '\n' && tty)) if (fflush(f)) return -1; return (u8)c;
}
int getc(FI *f) { return fgetc(f); } int putc(int c, FI *f) { return fputc(c, f); } int getchar(void) { crt_init(); return fgetc(&_iob[0]); } int putchar(int c) { crt_init(); return fputc(c, &_iob[1]); } int _fgetchar(void) { return getchar(); } int _fputchar(int c) { return putchar(c); }
int _fgetc_nolock(FI *f) { return fgetc(f); } int _getc_nolock(FI *f) { return fgetc(f); } int _fputc_nolock(int c, FI *f) { return fputc(c, f); } int _putc_nolock(int c, FI *f) { return fputc(c, f); }
int ungetc(int c, FI *f) { if (c == -1) return -1; mkbuf(f); if (f->_flag & F_DIRTY) fflush(f); if (f->_ptr > f->_base) f->_ptr--; else { if (f->_cnt >= f->_bufsiz) return -1; memmove(f->_base + 1, f->_base, f->_cnt); f->_ptr = f->_base; } *f->_ptr = (char)c; f->_cnt++; f->_flag &= ~F_EOF; return (u8)c; } int _ungetc_nolock(int c, FI *f) { return ungetc(c, f); }
size_t fread(void *b, size_t s, size_t n, FI *f) { size_t t = s * n, k = 0; if (!t) return 0; u8 *o = b; while (k < t) { if (f->_cnt > 0 && !(f->_flag & F_DIRTY)) { size_t m = MINI(t - k, (size_t)f->_cnt); memcpy(o + k, f->_ptr, m); f->_ptr += m; f->_cnt -= (int)m; k += m; } else if (t - k >= BUFSZ && !(f->_flag & F_STR) && rdsw(f)) { int r = _read(f->_file, o + k, (unsigned)MINI(t - k, 1u << 20)); if (r <= 0) { f->_flag |= r ? F_ERR : F_EOF; break; } k += r; } else { int c = fgetc(f); if (c < 0) break; o[k++] = c; } } return k / s; } size_t fread_s(void *b, size_t bs, size_t s, size_t n, FI *f) { return fread(b, s, n, f); } size_t _fread_nolock(void *b, size_t s, size_t n, FI *f) { return fread(b, s, n, f); }
size_t fwrite(const void *b, size_t s, size_t n, FI *f) { size_t t = s * n; const char *p = b; crt_init(); if (!t) return 0; if (t >= BUFSZ && f->_flag & (F_W | F_RW) && !(f->_flag & F_STR)) { if (!(f->_flag & F_DIRTY) && f->_cnt > 0) { _lseeki64(f->_file, -f->_cnt, 1); f->_cnt = 0; } fflush(f); int r = _write(f->_file, b, (unsigned)t); return r < 0 ? 0 : (size_t)r / s; } if (f == &_iob[2] || f->_flag & F_NBF) { if (!(f->_flag & (F_W | F_RW))) return 0; int r = _write(f->_file, b, (unsigned)t); return r < 0 ? 0 : (size_t)r / s; } for (size_t i = 0; i < t; i++) if (fputc(p[i], f) < 0) return i / s; return n; } size_t _fwrite_nolock(const void *b, size_t s, size_t n, FI *f) { return fwrite(b, s, n, f); }
int fputs(const char *s, FI *f) { size_t n = strlen(s); return fwrite(s, 1, n, f) == n ? 0 : -1; } int puts(const char *s) { crt_init(); fputs(s, &_iob[1]); return fputc('\n', &_iob[1]); } char *fgets(char *b, int n, FI *f) { int i = 0, c; while (i < n - 1 && (c = fgetc(f)) >= 0) { b[i++] = c; if (c == '\n') break; } if (!i) return 0; b[i] = 0; return b; } char *gets(char *b) { int i = 0, c; while ((c = getchar()) >= 0 && c != '\n') b[i++] = c; b[i] = 0; return c < 0 && !i ? 0 : b; } char *gets_s(char *b, size_t n) { return fgets(b, (int)n, __iob_func()); }
int fputwc(WCHAR c, FI *f) { char b[4]; int k = WideCharToMultiByte(0, 0, &c, 1, b, 4, 0, 0); for (int i = 0; i < k; i++) if (fputc(b[i], f) < 0) return 0xFFFF; return c; } int putwc(WCHAR c, FI *f) { return fputwc(c, f); } int putwchar(WCHAR c) { return fputwc(c, __iob_func() + 1); } int _fputwchar(WCHAR c) { return putwchar(c); } int fputws(const WCHAR *s, FI *f) { while (*s) fputwc(*s++, f); return 0; } int _putws(const WCHAR *s) { fputws(s, __iob_func() + 1); putwchar('\n'); return 0; }
u16 fgetwc(FI *f) { int c = fgetc(f); if (c < 0) return 0xFFFF; char b = c; WCHAR w; MultiByteToWideChar(0, 0, &b, 1, &w, 1); return w; } u16 getwc(FI *f) { return fgetwc(f); } u16 getwchar(void) { return fgetwc(__iob_func()); } u16 ungetwc(u16 c, FI *f) { return ungetc(c, f); } WCHAR *fgetws(WCHAR *b, int n, FI *f) { int i = 0; while (i < n - 1) { u16 c = fgetwc(f); if (c == 0xFFFF) break; b[i++] = c; if (c == '\n') break; } if (!i) return 0; b[i] = 0; return b; }
int _fseeki64(FI *f, i64 o, int m) { if (f->_flag & F_DIRTY) fflush(f); else if (m == 1) o -= f->_cnt; f->_cnt = 0; f->_ptr = f->_base; f->_flag &= ~F_EOF; return _lseeki64(f->_file, o, m) < 0 ? -1 : 0; } int fseek(FI *f, long o, int m) { return _fseeki64(f, o, m); } i64 _ftelli64(FI *f) { if (f->_flag & F_DIRTY) return _telli64(f->_file) + (f->_ptr - f->_base); i64 p = _telli64(f->_file); if (p < 0) return p; if (fds[f->_file].text && f->_cnt) { int nl = 0; for (int i = 0; i < f->_cnt; i++) nl += f->_ptr[i] == '\n'; return p - f->_cnt - 0 * nl; } return p - f->_cnt; } long ftell(FI *f) { return (long)_ftelli64(f); } void rewind(FI *f) { fseek(f, 0, 0); f->_flag &= ~(F_EOF | F_ERR); } int fgetpos(FI *f, i64 *p) { *p = _ftelli64(f); return *p < 0; } int fsetpos(FI *f, const i64 *p) { return _fseeki64(f, *p, 0); } int _fseek_nolock(FI *f, long o, int m) { return fseek(f, o, m); } int _fseeki64_nolock(FI *f, i64 o, int m) { return _fseeki64(f, o, m); } i64 _ftelli64_nolock(FI *f) { return _ftelli64(f); }
int feof(FI *f) { return f->_flag & F_EOF; } int ferror(FI *f) { return f->_flag & F_ERR; } void clearerr(FI *f) { f->_flag &= ~(F_EOF | F_ERR); } int clearerr_s(FI *f) { clearerr(f); return 0; } int _fileno(FI *f) { return f->_file; } int fileno(FI *f) { return f->_file; } int _flushall(void) { fflush(0); return 1; } int _fflush_nolock(FI *f) { return fflush(f); } int _fclose_nolock(FI *f) { return fclose(f); }
int setvbuf(FI *f, char *b, int m, size_t n) { fflush(f); if (m == 4) f->_flag |= F_NBF; else f->_flag &= ~F_NBF; return 0; } void setbuf(FI *f, char *b) { setvbuf(f, b, b ? 0 : 4, 512); } void _lock_file(FI *f) {} void _unlock_file(FI *f) {} int _setmaxstdio(int n) { return n; } int _getmaxstdio(void) { return 512; }
FI *tmpfile(void) { WCHAR d[300], n[300]; GetTempPathW(300, d); GetTempFileNameW(d, L"tmp", 0, n); return _wfopen(n, L"w+bD"); } int tmpfile_s(FI **f) { *f = tmpfile(); return *f ? 0 : 13; } char *tmpnam(char *b) { static char s[260]; static int n; if (!b) b = s; sfA(b, 260, "C:\\Windows\\Temp\\t%x.%d", GetCurrentProcessId(), ++n); return b; } char *_tempnam(const char *d, const char *p) { char *b = malloc(300); static int n; sfA(b, 300, "C:\\Windows\\Temp\\%s%x.%d", p ? p : "", GetCurrentProcessId(), ++n); return b; }
char *_mktemp(char *t) { int n = strlen(t); if (n < 6) return 0; char c = 'a'; do { sfA(t + n - 6, 7, "%c%05d", c, GetCurrentProcessId() % 100000); if (GetFileAttributesA(t) == INVALID_FILE_ATTRIBUTES) return t; } while (c++ < 'z'); return 0; } int _mktemp_s(char *t, size_t n) { return _mktemp(t) ? 0 : 22; }
FI *_popen(const char *c, const char *m) { td()->err_no = 38; return 0; } FI *_wpopen(const WCHAR *c, const WCHAR *m) { return 0; } int _pclose(FI *f) { return -1; }
int vfprintf(FI *f, const char *fm, va_list a) { Out u = { 0, 0, 0, 0, f }; crt_init(); if (f == &_iob[2] || f->_flag & F_NBF) { char *t; va_list b; va_copy(b, a); int n = fmtA(0, 0, fm, b); t = xmalloc(n + 1); fmtA(t, n + 1, fm, a); fwrite(t, 1, n, f); xfree(t); return n; } core(&u, fm, a, 0); return (int)u.n; } int vfwprintf(FI *f, const WCHAR *fm, va_list a) { Out u = { 0, 0, 0, 1, f }; crt_init(); core(&u, fm, a, 0); return (int)u.n; }
V1(fprintf, int, (FI *f, const char *m, ...), m, vfprintf(f, m, a)) V1(fprintf_s, int, (FI *f, const char *m, ...), m, vfprintf(f, m, a)) V1(printf, int, (const char *m, ...), m, vfprintf(__iob_func() + 1, m, a)) V1(printf_s, int, (const char *m, ...), m, vfprintf(__iob_func() + 1, m, a)) V1(fwprintf, int, (FI *f, const WCHAR *m, ...), m, vfwprintf(f, m, a)) V1(wprintf, int, (const WCHAR *m, ...), m, vfwprintf(__iob_func() + 1, m, a)) V1(wprintf_s, int, (const WCHAR *m, ...), m, vfwprintf(__iob_func() + 1, m, a)) V1(_cprintf, int, (const char *m, ...), m, vfprintf(__iob_func() + 1, m, a))
int vprintf(const char *m, va_list a) { return vfprintf(__iob_func() + 1, m, a); } int vwprintf(const WCHAR *m, va_list a) { return vfwprintf(__iob_func() + 1, m, a); } int vfprintf_s(FI *f, const char *m, va_list a) { return vfprintf(f, m, a); } int vprintf_s(const char *m, va_list a) { return vprintf(m, a); } int __stdio_common_vfprintf(u64 o, FI *f, const char *m, void *l, va_list a) { return vfprintf(f, m, a); } int __stdio_common_vfprintf_s(u64 o, FI *f, const char *m, void *l, va_list a) { return vfprintf(f, m, a); } int __stdio_common_vfwprintf(u64 o, FI *f, const WCHAR *m, void *l, va_list a) { return vfwprintf(f, m, a); } int __stdio_common_vfwprintf_s(u64 o, FI *f, const WCHAR *m, void *l, va_list a) { return vfwprintf(f, m, a); }
void perror(const char *s) { fprintf(__iob_func() + 2, s && *s ? "%s: %s\n" : "%s%s\n", s ? s : "", strerror(td()->err_no)); } void _wperror(const WCHAR *s) { char *a = W2A(s); perror(a); xfree(a); }
static int kpend = -1; static int getk(int echo) { if (kpend >= 0) { int k = kpend; kpend = -1; return k; } DWORD m; HANDLE h = GetStdHandle(STD_INPUT_HANDLE); if (!GetConsoleMode(h, &m)) return getchar(); SetConsoleMode(h, 0); INPUT_RECORD r; DWORD n; fflush(0); int c = -1; if (ReadConsoleInputW(h, &r, 1, &n) && n) { c = r.Event.KeyEvent.uChar.UnicodeChar; if (!c) { static const u8 mp[][2] = { { VK_UP, 72 }, { VK_DOWN, 80 }, { VK_LEFT, 75 }, { VK_RIGHT, 77 }, { VK_HOME, 71 }, { VK_END, 79 }, { VK_PRIOR, 73 }, { VK_NEXT, 81 }, { VK_DELETE, 83 }, { VK_INSERT, 82 } }; c = 0xE0; for (int i = 0; i < 10; i++) if (mp[i][0] == r.Event.KeyEvent.wVirtualKeyCode) kpend = mp[i][1]; } } SetConsoleMode(h, m); if (echo && c > 0) { putchar(c); fflush(0); } return c; }
int _getch(void) { return getk(0); } int _getche(void) { return getk(1); } int getch(void) { return getk(0); } int _kbhit(void) { if (kpend >= 0) return 1; DWORD n = 0; GetNumberOfConsoleInputEvents(GetStdHandle(STD_INPUT_HANDLE), &n); return !!n; } int kbhit(void) { return _kbhit(); } int _putch(int c) { putchar(c); return c; } int putch(int c) { return _putch(c); } int _cputs(const char *s) { return fputs(s, __iob_func() + 1); } int _ungetch(int c) { kpend = c; return c; } u16 _getwch(void) { return getk(0); } u16 _getwche(void) { return getk(1); }
int fmtd_(double x, int c, int prec, int alt, char *o) { return fmtd(x, c, prec, alt, o, 0); }
