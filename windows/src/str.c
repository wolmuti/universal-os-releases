// Testo: funzioni di base, conversioni, maiuscole, pagine codici.
#include "osu.h"
#pragma GCC optimize("no-tree-loop-distribute-patterns")
#if ARM
// Copie a blocchi con i registri da 16 byte: nel traduttore ogni istruzione costa, quindi se ne eseguono poche.
void *memcpy(void *d, const void *s, size_t n) { u8 *a = d; const u8 *b = s;
    if (n >= 64) { size_t k = n >> 6; n &= 63; asm volatile("1: ldp q0,q1,[%1],#64\n ldp q2,q3,[%1,#-32]\n subs %2,%2,#1\n stp q0,q1,[%0],#64\n stp q2,q3,[%0,#-32]\n b.ne 1b" : "+r"(a), "+r"(b), "+r"(k) : : "v0", "v1", "v2", "v3", "cc", "memory"); }
    for (; n >= 8; n -= 8, a += 8, b += 8) *(volatile u64 *)a = *(const u64 *)b; while (n--) *(volatile u8 *)a++ = *b++; return d; }
void *memset(void *d, int c, size_t n) { u8 *a = d; u64 v = (u8)c * 0x0101010101010101ull;
    if (n >= 64) { size_t k = n >> 6; n &= 63; asm volatile("dup v0.2d,%2\n1: stp q0,q0,[%0],#64\n subs %1,%1,#1\n stp q0,q0,[%0,#-32]\n b.ne 1b" : "+r"(a), "+r"(k) : "r"(v) : "v0", "cc", "memory"); }
    for (; n >= 8; n -= 8, a += 8) *(volatile u64 *)a = v; while (n--) *(volatile u8 *)a++ = (u8)c; return d; }
#else
void *memcpy(void *d, const void *s, size_t n) { void *r = d; asm volatile("rep movsb" : "+D"(d), "+S"(s), "+c"(n) : : "memory"); return r; }
void *memset(void *d, int c, size_t n) { void *r = d; asm volatile("rep stosb" : "+D"(d), "+c"(n) : "a"(c) : "memory"); return r; }
#endif
void *memmove(void *d, const void *s, size_t n) { u8 *a = d; const u8 *b = s; if (a <= b || a >= b + n) return memcpy(d, s, n);
#if ARM
    if (n >= 64) { u8 *p = a + n; const u8 *q = b + n; size_t k = n >> 6; n &= 63; asm volatile("1: ldp q0,q1,[%1,#-32]\n ldp q2,q3,[%1,#-64]!\n subs %2,%2,#1\n stp q0,q1,[%0,#-32]\n stp q2,q3,[%0,#-64]!\n b.ne 1b" : "+r"(p), "+r"(q), "+r"(k) : : "v0", "v1", "v2", "v3", "cc", "memory"); }
#endif
    while (n && ((uintptr_t)n & 7)) { n--; a[n] = b[n]; } while (n) { n -= 8; u64 t = *(u64 *)(b + n); *(u64 *)(a + n) = t; } return d; }
int memcmp(const void *a, const void *b, size_t n) { const u8 *x = a, *y = b; for (; n--; x++, y++) if (*x != *y) return *x < *y ? -1 : 1; return 0; }
void *memchr(const void *a, int c, size_t n) { const u8 *x = a; for (; n--; x++) if (*x == (u8)c) return (void *)x; return 0; }
size_t strlen(const char *s) { const char *p = s; while (*p) p++; return p - s; }
size_t strnlen(const char *s, size_t n) { size_t i = 0; while (i < n && s[i]) i++; return i; }
int strcmp(const char *a, const char *b) { while (*a && *a == *b) a++, b++; int d = (u8)*a - (u8)*b; return d < 0 ? -1 : d > 0; }
int strncmp(const char *a, const char *b, size_t n) { while (n && *a && *a == *b) a++, b++, n--; if (!n) return 0; int d = (u8)*a - (u8)*b; return d < 0 ? -1 : d > 0; }
char *strcpy(char *d, const char *s) { char *r = d; while ((*d++ = *s++)); return r; }
char *strncpy(char *d, const char *s, size_t n) { size_t i = 0; for (; i < n && s[i]; i++) d[i] = s[i]; for (; i < n; i++) d[i] = 0; return d; }
char *strcat(char *d, const char *s) { strcpy(d + strlen(d), s); return d; }
char *strncat(char *d, const char *s, size_t n) { char *e = d + strlen(d); while (n-- && *s) *e++ = *s++; *e = 0; return d; }
char *strchr(const char *s, int c) { for (;; s++) { if (*s == (char)c) return (char *)s; if (!*s) return 0; } }
char *strrchr(const char *s, int c) { const char *r = 0; for (;; s++) { if (*s == (char)c) r = s; if (!*s) return (char *)r; } }
char *strstr(const char *h, const char *n) { size_t l = strlen(n); for (;; h++) { if (!strncmp(h, n, l)) return (char *)h; if (!*h) return 0; } }
size_t strspn(const char *s, const char *a) { size_t n = 0; while (s[n] && strchr(a, s[n])) n++; return n; }
size_t strcspn(const char *s, const char *a) { size_t n = 0; while (s[n] && !strchr(a, s[n])) n++; return n; }
char *strpbrk(const char *s, const char *a) { s += strcspn(s, a); return *s ? (char *)s : 0; }
static int lc(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
int _stricmp(const char *a, const char *b) { while (*a && lc((u8)*a) == lc((u8)*b)) a++, b++; return lc((u8)*a) - lc((u8)*b); }
int _strnicmp(const char *a, const char *b, size_t n) { while (n && *a && lc((u8)*a) == lc((u8)*b)) a++, b++, n--; return n ? lc((u8)*a) - lc((u8)*b) : 0; }
size_t wcslen(const WCHAR *s) { const WCHAR *p = s; while (*p) p++; return p - s; }
size_t wcsnlen(const WCHAR *s, size_t n) { size_t i = 0; while (i < n && s[i]) i++; return i; }
int wcscmp(const WCHAR *a, const WCHAR *b) { while (*a && *a == *b) a++, b++; return *a < *b ? -1 : *a > *b; }
int wcsncmp(const WCHAR *a, const WCHAR *b, size_t n) { while (n && *a && *a == *b) a++, b++, n--; return !n ? 0 : *a < *b ? -1 : *a > *b; }
WCHAR *wcscpy(WCHAR *d, const WCHAR *s) { WCHAR *r = d; while ((*d++ = *s++)); return r; }
WCHAR *wcsncpy(WCHAR *d, const WCHAR *s, size_t n) { size_t i = 0; for (; i < n && s[i]; i++) d[i] = s[i]; for (; i < n; i++) d[i] = 0; return d; }
WCHAR *wcscat(WCHAR *d, const WCHAR *s) { wcscpy(d + wcslen(d), s); return d; }
WCHAR *wcsncat(WCHAR *d, const WCHAR *s, size_t n) { WCHAR *e = d + wcslen(d); while (n-- && *s) *e++ = *s++; *e = 0; return d; }
WCHAR *wcschr(const WCHAR *s, WCHAR c) { for (;; s++) { if (*s == c) return (WCHAR *)s; if (!*s) return 0; } }
WCHAR *wcsrchr(const WCHAR *s, WCHAR c) { const WCHAR *r = 0; for (;; s++) { if (*s == c) r = s; if (!*s) return (WCHAR *)r; } }
WCHAR *wcsstr(const WCHAR *h, const WCHAR *n) { size_t l = wcslen(n); for (;; h++) { if (!wcsncmp(h, n, l)) return (WCHAR *)h; if (!*h) return 0; } }
size_t wcsspn(const WCHAR *s, const WCHAR *a) { size_t n = 0; while (s[n] && wcschr(a, s[n])) n++; return n; }
size_t wcscspn(const WCHAR *s, const WCHAR *a) { size_t n = 0; while (s[n] && !wcschr(a, s[n])) n++; return n; }
WCHAR *wcspbrk(const WCHAR *s, const WCHAR *a) { s += wcscspn(s, a); return *s ? (WCHAR *)s : 0; }
// Maiuscole per latino, greco e cirillico.
WCHAR lowW(WCHAR c) { if (c < 128) return c >= 'A' && c <= 'Z' ? c + 32 : c; if (c >= 0xC0 && c <= 0xDE && c != 0xD7) return c + 32; if (c >= 0x100 && c < 0x180 && c != 0x130 && c != 0x131) { if ((c >= 0x139 && c <= 0x148) || (c >= 0x179 && c <= 0x17E)) return c & 1 ? c + 1 : c; if (c == 0x178) return 0xFF; if (c != 0x138 && c != 0x149 && c != 0x17F) return c | 1; } if (c >= 0x391 && c <= 0x3A9) return c + 32; if (c >= 0x410 && c <= 0x42F) return c + 32; if (c >= 0x400 && c <= 0x40F) return c + 80; return c; }
WCHAR upW(WCHAR c) { if (c < 128) return c >= 'a' && c <= 'z' ? c - 32 : c; if (c >= 0xE0 && c <= 0xFE && c != 0xF7) return c - 32; if (c == 0xFF) return 0x178; if (c >= 0x100 && c < 0x180 && c != 0x130 && c != 0x131) { if ((c >= 0x139 && c <= 0x148) || (c >= 0x179 && c <= 0x17E)) return c & 1 ? c : c - 1; if (c != 0x138 && c != 0x149 && c != 0x17F && c != 0x178) return c & ~1; } if (c >= 0x3B1 && c <= 0x3C9 && c != 0x3C2) return c - 32; if (c >= 0x430 && c <= 0x44F) return c - 32; if (c >= 0x450 && c <= 0x45F) return c - 80; return c; }
int _wcsicmp(const WCHAR *a, const WCHAR *b) { while (*a && lowW(*a) == lowW(*b)) a++, b++; return lowW(*a) - lowW(*b); }
int _wcsnicmp(const WCHAR *a, const WCHAR *b, size_t n) { while (n && *a && lowW(*a) == lowW(*b)) a++, b++, n--; return n ? lowW(*a) - lowW(*b) : 0; }

// ---------------- pagine codici ----------------
static const u16 c1252[32] = { 0x20AC, 0x81, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039, 0x152, 0x8D, 0x17D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0x9D, 0x17E, 0x178 };
static const u16 c850[128] = { 0xC7, 0xFC, 0xE9, 0xE2, 0xE4, 0xE0, 0xE5, 0xE7, 0xEA, 0xEB, 0xE8, 0xEF, 0xEE, 0xEC, 0xC4, 0xC5, 0xC9, 0xE6, 0xC6, 0xF4, 0xF6, 0xF2, 0xFB, 0xF9, 0xFF, 0xD6, 0xDC, 0xF8, 0xA3, 0xD8, 0xD7, 0x192, 0xE1, 0xED, 0xF3, 0xFA, 0xF1, 0xD1, 0xAA, 0xBA, 0xBF, 0xAE, 0xAC, 0xBD, 0xBC, 0xA1, 0xAB, 0xBB, 0x2591, 0x2592, 0x2593, 0x2502, 0x2524, 0xC1, 0xC2, 0xC0, 0xA9, 0x2563, 0x2551, 0x2557, 0x255D, 0xA2, 0xA5, 0x2510, 0x2514, 0x2534, 0x252C, 0x251C, 0x2500, 0x253C, 0xE3, 0xC3, 0x255A, 0x2554, 0x2569, 0x2566, 0x2560, 0x2550, 0x256C, 0xA4, 0xF0, 0xD0, 0xCA, 0xCB, 0xC8, 0x131, 0xCD, 0xCE, 0xCF, 0x2518, 0x250C, 0x2588, 0x2584, 0xA6, 0xCC, 0x2580, 0xD3, 0xDF, 0xD4, 0xD2, 0xF5, 0xD5, 0xB5, 0xFE, 0xDE, 0xDA, 0xDB, 0xD9, 0xFD, 0xDD, 0xAF, 0xB4, 0xAD, 0xB1, 0x2017, 0xBE, 0xB6, 0xA7, 0xF7, 0xB8, 0xB0, 0xA8, 0xB7, 0xB9, 0xB3, 0xB2, 0x25A0, 0xA0 };
static UINT cpx(UINT cp) { return cp == CP_ACP || cp == CP_THREAD_ACP ? 1252 : cp == CP_OEMCP || cp == 437 ? 850 : cp; }
int utf8_out(u32 c, char *o) { if (c < 0x80) { o[0] = c; return 1; } if (c < 0x800) { o[0] = 0xC0 | c >> 6; o[1] = 0x80 | (c & 63); return 2; } if (c < 0x10000) { o[0] = 0xE0 | c >> 12; o[1] = 0x80 | (c >> 6 & 63); o[2] = 0x80 | (c & 63); return 3; } o[0] = 0xF0 | c >> 18; o[1] = 0x80 | (c >> 12 & 63); o[2] = 0x80 | (c >> 6 & 63); o[3] = 0x80 | (c & 63); return 4; }
static int u8dec(const u8 *s, int n, u32 *c) { // byte consumati
    u8 b = s[0]; if (b < 0x80) { *c = b; return 1; } int k = b >= 0xF0 && b < 0xF5 ? 3 : b >= 0xE0 ? 2 : b >= 0xC2 ? 1 : 0; if (b >= 0xF5) k = 0; *c = 0xFFFD; if (!k || k >= n + 0) if (!k || n <= k) return 1;
    u32 v = b & (0x3F >> k); for (int i = 1; i <= k; i++) { if ((s[i] & 0xC0) != 0x80) return i; v = v << 6 | (s[i] & 63); } *c = v; return k + 1;
}
int WINAPI MultiByteToWideChar(UINT cp, DWORD f, LPCCH s, int n, LPWSTR o, int cap) {
    cp = cpx(cp); if (!s || !n) FAIL(ERROR_INVALID_PARAMETER, 0); if (n < 0) n = strlen(s) + 1;
    const u8 *p = (const u8 *)s; int k = 0;
    if (cp == CP_UTF8) for (int i = 0; i < n;) { u32 c; i += u8dec(p + i, n - i, &c); if (c == 0xFFFD && f & MB_ERR_INVALID_CHARS) FAIL(ERROR_NO_UNICODE_TRANSLATION, 0); int w = c > 0xFFFF ? 2 : 1; if (cap) { if (k + w > cap) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); if (w == 2) { o[k] = 0xD800 + ((c - 0x10000) >> 10); o[k + 1] = 0xDC00 + ((c - 0x10000) & 0x3FF); } else o[k] = (WCHAR)c; } k += w; }
    else { if (!cap) return n; for (; k < n; k++) { if (k == cap) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); /* come Windows: quello che ci sta e' gia' scritto (MFC ci conta) */ u8 b = p[k]; o[k] = b < 128 ? b : cp == 850 ? c850[b - 128] : b < 160 && cp != 28591 ? c1252[b - 128] : b; } }
    return k;
}
int WINAPI WideCharToMultiByte(UINT cp, DWORD f, LPCWCH s, int n, LPSTR o, int cap, LPCCH def, LPBOOL used) {
    cp = cpx(cp); if (used) *used = FALSE; if (!s || !n) FAIL(ERROR_INVALID_PARAMETER, 0); if (n < 0) n = wcslen(s) + 1; int k = 0;
    for (int i = 0; i < n; i++) {
        u32 c = s[i]; char t[4]; int l = 1;
        if (cp == CP_UTF8) { if (c >= 0xD800 && c < 0xDC00 && i + 1 < n && s[i + 1] >= 0xDC00 && s[i + 1] < 0xE000) c = 0x10000 + ((c - 0xD800) << 10) + (s[++i] - 0xDC00); else if (c >= 0xD800 && c < 0xE000) c = 0xFFFD; l = utf8_out(c, t); }
        else { int b = c < 128 ? (int)c : -1; if (b < 0) { if (cp == 850) { for (int j = 0; j < 128; j++) if (c850[j] == c) { b = 128 + j; break; } } else if (c >= 160 && c < 256) b = c; else for (int j = 0; j < 32; j++) if (c1252[j] == c) { b = 128 + j; break; } } if (b < 0) { b = def ? (u8)*def : '?'; if (used) *used = TRUE; } t[0] = (char)b; }
        if (cap) { if (k + l > cap) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); for (int j = 0; j < l; j++) o[k + j] = t[j]; } k += l;
    }
    return k;
}
WCHAR *wdup(const WCHAR *s) { if (!s) return 0; WCHAR *r = xmalloc((wcslen(s) + 1) * 2); return wcscpy(r, s); }
WCHAR *A2W(const char *s) { if (!s) return 0; int n = MultiByteToWideChar(0, 0, s, -1, 0, 0); WCHAR *w = xmalloc(n * 2); MultiByteToWideChar(0, 0, s, -1, w, n); return w; }
char *W2A(const WCHAR *s) { if (!s) return 0; int n = WideCharToMultiByte(0, 0, s, -1, 0, 0, 0, 0); char *a = xmalloc(n); WideCharToMultiByte(0, 0, s, -1, a, n, 0, 0); return a; }
WCHAR *U2W(const char *s) { if (!s) return 0; int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, 0, 0); WCHAR *w = xmalloc(n * 2); MultiByteToWideChar(CP_UTF8, 0, s, -1, w, n); return w; }
char *W2U(const WCHAR *s) { if (!s) return 0; int n = WideCharToMultiByte(CP_UTF8, 0, s, -1, 0, 0, 0, 0); char *a = xmalloc(n); WideCharToMultiByte(CP_UTF8, 0, s, -1, a, n, 0, 0); return a; }
WCHAR *A2Wr(const char *s) { return ISRES(s) ? (WCHAR *)s : A2W(s); }
int outA(const WCHAR *w, char *o, int n) { if (n <= 0) return 0; char *a = W2A(w); int l = strlen(a); if (l > n - 1) l = n - 1; memcpy(o, a, l); o[l] = 0; xfree(a); return l; }
UINT WINAPI GetACP(void) { return 1252; }
UINT WINAPI GetOEMCP(void) { return 850; }
BOOL WINAPI IsValidCodePage(UINT c) { return c == 1252 || c == 850 || c == 437 || c == 65001 || c == 28591 || c == 0 || c == 1; }
BOOL WINAPI GetCPInfo(UINT c, LPCPINFO i) { memset(i, 0, sizeof *i); i->MaxCharSize = c == 65001 ? 4 : 1; i->DefaultChar[0] = '?'; return TRUE; }
BOOL WINAPI GetCPInfoExW(UINT c, DWORD f, LPCPINFOEXW i) { memset(i, 0, sizeof *i); GetCPInfo(c, (LPCPINFO)i); i->CodePage = cpx(c); i->UnicodeDefaultChar = '?'; return TRUE; }
BOOL WINAPI IsDBCSLeadByte(BYTE b) { return FALSE; }
BOOL WINAPI IsDBCSLeadByteEx(UINT c, BYTE b) { return FALSE; }

// ---------------- lstr*, Char* ----------------
int WINAPI lstrlenA(LPCSTR s) { return s ? strlen(s) : 0; }
int WINAPI lstrlenW(LPCWSTR s) { return s ? wcslen(s) : 0; }
LPSTR WINAPI lstrcpyA(LPSTR d, LPCSTR s) { return s ? strcpy(d, s) : 0; }
LPWSTR WINAPI lstrcpyW(LPWSTR d, LPCWSTR s) { return s ? wcscpy(d, s) : 0; }
LPSTR WINAPI lstrcpynA(LPSTR d, LPCSTR s, int n) { int i = 0; for (; i < n - 1 && s && s[i]; i++) d[i] = s[i]; if (n > 0) d[i] = 0; return d; }
LPWSTR WINAPI lstrcpynW(LPWSTR d, LPCWSTR s, int n) { int i = 0; for (; i < n - 1 && s && s[i]; i++) d[i] = s[i]; if (n > 0) d[i] = 0; return d; }
LPSTR WINAPI lstrcatA(LPSTR d, LPCSTR s) { return strcat(d, s); }
LPWSTR WINAPI lstrcatW(LPWSTR d, LPCWSTR s) { return wcscat(d, s); }
int WINAPI lstrcmpA(LPCSTR a, LPCSTR b) { int r = _stricmp(a, b); return r ? r : -strcmp(a, b); }
int WINAPI lstrcmpW(LPCWSTR a, LPCWSTR b) { int r = _wcsicmp(a, b); return r ? r : -wcscmp(a, b); }
int WINAPI lstrcmpiA(LPCSTR a, LPCSTR b) { return _stricmp(a, b); }
int WINAPI lstrcmpiW(LPCWSTR a, LPCWSTR b) { return _wcsicmp(a, b); }
static u8 a1(u8 b, int up) { if (b < 128) return up ? (b >= 'a' && b <= 'z' ? b - 32 : b) : lc(b); WCHAR w; char c = b; MultiByteToWideChar(0, 0, &c, 1, &w, 1); w = up ? upW(w) : lowW(w); char o = b; WideCharToMultiByte(0, 0, &w, 1, &o, 1, 0, 0); return o == '?' ? b : (u8)o; }
LPSTR WINAPI CharUpperA(LPSTR s) { if (ISRES(s)) return (LPSTR)(ULONG_PTR)a1((u8)(ULONG_PTR)s, 1); for (char *p = s; *p; p++) *p = a1(*p, 1); return s; }
LPSTR WINAPI CharLowerA(LPSTR s) { if (ISRES(s)) return (LPSTR)(ULONG_PTR)a1((u8)(ULONG_PTR)s, 0); for (char *p = s; *p; p++) *p = a1(*p, 0); return s; }
LPWSTR WINAPI CharUpperW(LPWSTR s) { if (ISRES(s)) return (LPWSTR)(ULONG_PTR)upW((WCHAR)(ULONG_PTR)s); for (WCHAR *p = s; *p; p++) *p = upW(*p); return s; }
LPWSTR WINAPI CharLowerW(LPWSTR s) { if (ISRES(s)) return (LPWSTR)(ULONG_PTR)lowW((WCHAR)(ULONG_PTR)s); for (WCHAR *p = s; *p; p++) *p = lowW(*p); return s; }
DWORD WINAPI CharUpperBuffA(LPSTR s, DWORD n) { for (DWORD i = 0; i < n; i++) s[i] = a1(s[i], 1); return n; }
DWORD WINAPI CharLowerBuffA(LPSTR s, DWORD n) { for (DWORD i = 0; i < n; i++) s[i] = a1(s[i], 0); return n; }
DWORD WINAPI CharUpperBuffW(LPWSTR s, DWORD n) { for (DWORD i = 0; i < n; i++) s[i] = upW(s[i]); return n; }
DWORD WINAPI CharLowerBuffW(LPWSTR s, DWORD n) { for (DWORD i = 0; i < n; i++) s[i] = lowW(s[i]); return n; }
LPSTR WINAPI CharNextA(LPCSTR s) { return (LPSTR)(*s ? s + 1 : s); }
LPWSTR WINAPI CharNextW(LPCWSTR s) { return (LPWSTR)(*s ? s + 1 : s); }
LPSTR WINAPI CharNextExA(WORD c, LPCSTR s, DWORD f) { return CharNextA(s); }
LPSTR WINAPI CharPrevA(LPCSTR b, LPCSTR s) { return (LPSTR)(s > b ? s - 1 : b); }
LPWSTR WINAPI CharPrevW(LPCWSTR b, LPCWSTR s) { return (LPWSTR)(s > b ? s - 1 : b); }
BOOL WINAPI CharToOemA(LPCSTR s, LPSTR d) { WCHAR *w = A2W(s); WideCharToMultiByte(CP_OEMCP, 0, w, -1, d, strlen(s) + 1, 0, 0); xfree(w); return TRUE; }
BOOL WINAPI OemToCharA(LPCSTR s, LPSTR d) { int n = strlen(s) + 1; WCHAR *w = xmalloc(n * 2); MultiByteToWideChar(CP_OEMCP, 0, s, n, w, n); WideCharToMultiByte(0, 0, w, n, d, n, 0, 0); xfree(w); return TRUE; }
BOOL WINAPI CharToOemBuffA(LPCSTR s, LPSTR d, DWORD n) { WCHAR *w = xmalloc(n * 2 + 2); MultiByteToWideChar(0, 0, s, n, w, n); WideCharToMultiByte(CP_OEMCP, 0, w, n, d, n, 0, 0); xfree(w); return TRUE; }
BOOL WINAPI OemToCharBuffA(LPCSTR s, LPSTR d, DWORD n) { WCHAR *w = xmalloc(n * 2 + 2); MultiByteToWideChar(CP_OEMCP, 0, s, n, w, n); WideCharToMultiByte(0, 0, w, n, d, n, 0, 0); xfree(w); return TRUE; }
WORD ctypeW(WCHAR c) {
    if (c < 128) { WORD t = 0; if (c >= 'A' && c <= 'Z') t |= C1_UPPER | C1_ALPHA; if (c >= 'a' && c <= 'z') t |= C1_LOWER | C1_ALPHA; if (c >= '0' && c <= '9') t |= C1_DIGIT; if ((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F')) t |= C1_XDIGIT; if (c == ' ' || (c >= 9 && c <= 13)) t |= C1_SPACE; if (c == ' ' || c == 9) t |= C1_BLANK; if (c < 32 || c == 127) t |= C1_CNTRL; if (c > 32 && c < 127 && !(t & (C1_ALPHA | C1_DIGIT))) t |= C1_PUNCT; return t; }
    if (c < 0xA0) return C1_CNTRL; if (c == 0xA0 || (c >= 0x2000 && c <= 0x200A) || c == 0x3000 || c == 0x2028 || c == 0x2029) return C1_SPACE | C1_BLANK;
    if (upW(c) != c) return C1_ALPHA | C1_LOWER; if (lowW(c) != c) return C1_ALPHA | C1_UPPER;
    if (c == 0xAA || c == 0xBA || c == 0xDF || (c >= 0x100 && c < 0x2000) || (c >= 0x3040 && c < 0xD800) || (c >= 0xF900 && c < 0xFB00)) return C1_ALPHA; return C1_PUNCT;
}
BOOL WINAPI GetStringTypeW(DWORD t, LPCWCH s, int n, LPWORD o) { if (n < 0) n = wcslen(s) + 1; for (int i = 0; i < n; i++) o[i] = t == CT_CTYPE1 ? ctypeW(s[i]) : t == CT_CTYPE2 ? C2_LEFTTORIGHT : ctypeW(s[i]) & C1_ALPHA ? C3_ALPHA : 0; return TRUE; }
BOOL WINAPI GetStringTypeExW(LCID l, DWORD t, LPCWCH s, int n, LPWORD o) { return GetStringTypeW(t, s, n, o); }
BOOL WINAPI GetStringTypeA(LCID l, DWORD t, LPCSTR s, int n, LPWORD o) { if (n < 0) n = strlen(s) + 1; for (int i = 0; i < n; i++) { WCHAR w; MultiByteToWideChar(0, 0, s + i, 1, &w, 1); GetStringTypeW(t, &w, 1, o + i); } return TRUE; }
BOOL WINAPI GetStringTypeExA(LCID l, DWORD t, LPCSTR s, int n, LPWORD o) { return GetStringTypeA(l, t, s, n, o); }
BOOL WINAPI IsCharAlphaA(CHAR c) { WCHAR w; MultiByteToWideChar(0, 0, &c, 1, &w, 1); return !!(ctypeW(w) & C1_ALPHA); }
BOOL WINAPI IsCharAlphaW(WCHAR c) { return !!(ctypeW(c) & C1_ALPHA); }
BOOL WINAPI IsCharAlphaNumericA(CHAR c) { WCHAR w; MultiByteToWideChar(0, 0, &c, 1, &w, 1); return !!(ctypeW(w) & (C1_ALPHA | C1_DIGIT)); }
BOOL WINAPI IsCharAlphaNumericW(WCHAR c) { return !!(ctypeW(c) & (C1_ALPHA | C1_DIGIT)); }
BOOL WINAPI IsCharUpperA(CHAR c) { return c >= 'A' && c <= 'Z'; }
BOOL WINAPI IsCharLowerA(CHAR c) { return c >= 'a' && c <= 'z'; }
BOOL WINAPI IsCharUpperW(WCHAR c) { return !!(ctypeW(c) & C1_UPPER); }
BOOL WINAPI IsCharLowerW(WCHAR c) { return !!(ctypeW(c) & C1_LOWER); }

// ---------------- lingua ----------------
// La lingua delle impostazioni del sistema; l'inglese e' quello britannico, che ha le stesse date.
int osu_lin(void);
static const LCID codici[] = { 0x410, 0x809, 0x40C, 0x816, 0xC0A };
static const WCHAR *const nomi[] = { L"it-IT", L"en-GB", L"fr-FR", L"pt-PT", L"es-ES" };
#define LINGUA (codici[osu_lin()])
static int quale(LCID l) { switch (l & 0x3FF) { case 9: return 1; case 0xC: return 2; case 0x16: return 3; case 0xA: return 4; case 0: return osu_lin(); } return 0; }
LCID WINAPI GetUserDefaultLCID(void) { return LINGUA; }
LCID WINAPI GetSystemDefaultLCID(void) { return LINGUA; }
LCID WINAPI GetThreadLocale(void) { return LINGUA; }
BOOL WINAPI SetThreadLocale(LCID l) { return TRUE; }
LANGID WINAPI GetUserDefaultLangID(void) { return LINGUA; }
LANGID WINAPI GetSystemDefaultLangID(void) { return LINGUA; }
LANGID WINAPI GetUserDefaultUILanguage(void) { return LINGUA; }
LANGID WINAPI GetSystemDefaultUILanguage(void) { return LINGUA; }
LANGID WINAPI SetThreadUILanguage(LANGID l) { return l; }
LANGID WINAPI GetThreadUILanguage(void) { return LINGUA; }
BOOL WINAPI SetThreadPreferredUILanguages(DWORD f, PCZZWSTR l, PULONG n) { return TRUE; }
BOOL WINAPI GetUserPreferredUILanguages(DWORD f, PULONG n, PZZWSTR b, PULONG c) { *n = 1; if (b && *c >= 7) memcpy(b, nomi[osu_lin()], 12), b[6] = 0; *c = 7; return TRUE; }
BOOL WINAPI GetThreadPreferredUILanguages(DWORD f, PULONG n, PZZWSTR b, PULONG c) { return GetUserPreferredUILanguages(f, n, b, c); }
int WINAPI GetUserDefaultLocaleName(LPWSTR o, int n) { if (n >= 6) wcscpy(o, nomi[osu_lin()]); return 6; }
int WINAPI LCIDToLocaleName(LCID l, LPWSTR o, int n, DWORD f) { if (o && n >= 6) wcscpy(o, l == 0x409 ? L"en-US" : nomi[quale(l)]); return 6; }
LCID WINAPI LocaleNameToLCID(LPCWSTR n, DWORD f) { if (!n || !*n) return LINGUA; for (int i = 0; i < 5; i++) if (!_wcsnicmp(n, nomi[i], 2)) return i == 1 && _wcsicmp(n, nomi[1]) ? 0x409 : codici[i]; return 0x410; }
BOOL WINAPI IsValidLocale(LCID l, DWORD f) { return TRUE; }
BOOL WINAPI IsValidLocaleName(LPCWSTR n) { return TRUE; }
LCID WINAPI ConvertDefaultLocale(LCID l) { return l < 0x401 || l == 0x800 || l == 0x400 ? LINGUA : l; }
BOOL WINAPI EnumSystemLocalesW(LOCALE_ENUMPROCW f, DWORD fl) { static const WCHAR *const a[] = { L"00000410", L"00000409", L"0000040C", L"00000816", L"00000C0A" }; for (int i = 0; i < 5; i++) { WCHAR b[9]; wcscpy(b, a[i]); if (!f(b)) break; } return TRUE; }
BOOL WINAPI EnumSystemLocalesA(LOCALE_ENUMPROCA f, DWORD fl) { static const char *const a[] = { "00000410", "00000409", "0000040C", "00000816", "00000C0A" }; for (int i = 0; i < 5; i++) { char b[9]; memcpy(b, a[i], 9); if (!f(b)) break; } return TRUE; }
BOOL WINAPI EnumSystemLocalesEx(LOCALE_ENUMPROCEX f, DWORD a, LPARAM l, LPVOID r) { for (int i = 0; i < 5; i++) { WCHAR b[6]; wcscpy(b, nomi[i]); if (!f(b, 0, l)) break; } return TRUE; }
static const WCHAR *const giorni[5][7] = {
    { L"lunedì", L"martedì", L"mercoledì", L"giovedì", L"venerdì", L"sabato", L"domenica" },
    { L"Monday", L"Tuesday", L"Wednesday", L"Thursday", L"Friday", L"Saturday", L"Sunday" },
    { L"lundi", L"mardi", L"mercredi", L"jeudi", L"vendredi", L"samedi", L"dimanche" },
    { L"segunda-feira", L"terça-feira", L"quarta-feira", L"quinta-feira", L"sexta-feira", L"sábado", L"domingo" },
    { L"lunes", L"martes", L"miércoles", L"jueves", L"viernes", L"sábado", L"domingo" },
};
static const WCHAR *const mesi[5][12] = {
    { L"gennaio", L"febbraio", L"marzo", L"aprile", L"maggio", L"giugno", L"luglio", L"agosto", L"settembre", L"ottobre", L"novembre", L"dicembre" },
    { L"January", L"February", L"March", L"April", L"May", L"June", L"July", L"August", L"September", L"October", L"November", L"December" },
    { L"janvier", L"février", L"mars", L"avril", L"mai", L"juin", L"juillet", L"août", L"septembre", L"octobre", L"novembre", L"décembre" },
    { L"janeiro", L"fevereiro", L"março", L"abril", L"maio", L"junho", L"julho", L"agosto", L"setembro", L"outubro", L"novembro", L"dezembro" },
    { L"enero", L"febrero", L"marzo", L"abril", L"mayo", L"junio", L"julio", L"agosto", L"septiembre", L"octubre", L"noviembre", L"diciembre" },
};
// Sigla di tre lettere, codice, paese, nome inglese, paese in inglese, nome, paese.
static const WCHAR *const dati[5][7] = {
    { L"ITA", L"it", L"IT", L"Italian", L"Italy", L"italiano", L"Italia" }, { L"ENG", L"en", L"GB", L"English", L"United Kingdom", L"English", L"United Kingdom" },
    { L"FRA", L"fr", L"FR", L"French", L"France", L"français", L"France" }, { L"PTG", L"pt", L"PT", L"Portuguese", L"Portugal", L"português", L"Portugal" },
    { L"ESN", L"es", L"ES", L"Spanish", L"Spain", L"español", L"España" },
};
int WINAPI GetLocaleInfoW(LCID l, LCTYPE t, LPWSTR o, int n) {
    int num = t & LOCALE_RETURN_NUMBER; t &= 0xFFFFFF; WCHAR b[40]; const WCHAR *s = 0; int v = -1;
    int q = quale(l), en = q == 1, us = l == 0x409; const WCHAR *const *gg = giorni[q], *const *mm = mesi[q], *const *dd = dati[q];
    if (t >= LOCALE_SDAYNAME1 && t <= LOCALE_SDAYNAME7) s = gg[t - LOCALE_SDAYNAME1]; else if (t >= LOCALE_SMONTHNAME1 && t <= LOCALE_SMONTHNAME12) s = mm[t - LOCALE_SMONTHNAME1];
    else if (t >= LOCALE_SABBREVDAYNAME1 && t <= LOCALE_SABBREVDAYNAME7) { wcsncpy(b, gg[t - LOCALE_SABBREVDAYNAME1], 3); b[3] = 0; s = b; } else if (t >= LOCALE_SABBREVMONTHNAME1 && t <= LOCALE_SABBREVMONTHNAME12) { wcsncpy(b, mm[t - LOCALE_SABBREVMONTHNAME1], 3); b[3] = 0; s = b; }
    else switch (t) {
    case LOCALE_SNATIVEDIGITS: s = L"0123456789"; break; case 0x1014: s = L"1"; break; case LOCALE_SDECIMAL: case LOCALE_SMONDECIMALSEP: s = en ? L"." : L","; break; case LOCALE_STHOUSAND: case LOCALE_SMONTHOUSANDSEP: s = en ? L"," : q == 2 ? L"\x202F" : L"."; break; case LOCALE_SLIST: s = en ? L"," : L";"; break; case LOCALE_SGROUPING: case LOCALE_SMONGROUPING: s = L"3;0"; break;
    case LOCALE_SSHORTDATE: s = L"dd/MM/yyyy"; break; case LOCALE_SLONGDATE: s = L"dddd d MMMM yyyy"; break; case LOCALE_STIMEFORMAT: s = L"HH:mm:ss"; break; case 0x79: s = L"HH:mm"; break; case LOCALE_SDATE: s = L"/"; break; case LOCALE_STIME: s = L":"; break;
    case LOCALE_SCURRENCY: s = L"€"; break; case LOCALE_SINTLSYMBOL: s = L"EUR"; break; case LOCALE_S1159: case LOCALE_S2359: s = L""; break; case LOCALE_SENGLANGUAGE: s = dd[3]; break; case LOCALE_SENGCOUNTRY: s = us ? L"United States" : dd[4]; break; case LOCALE_SLANGUAGE: sfW(b, 40, L"%s (%s)", dd[5], us ? L"United States" : dd[6]); s = b; break; case LOCALE_SNATIVELANGNAME: s = dd[5]; break; case LOCALE_SCOUNTRY: case LOCALE_SNATIVECTRYNAME: s = us ? L"United States" : dd[6]; break;
    case LOCALE_SABBREVLANGNAME: s = us ? L"ENU" : dd[0]; break; case LOCALE_SISO639LANGNAME: s = dd[1]; break; case LOCALE_SISO3166CTRYNAME: s = us ? L"US" : dd[2]; break; case LOCALE_SNAME: s = us ? L"en-US" : nomi[q]; break; case LOCALE_SPOSITIVESIGN: s = L""; break; case LOCALE_SNEGATIVESIGN: s = L"-"; break;
    case LOCALE_IDEFAULTANSICODEPAGE: v = 1252; break; case LOCALE_IDEFAULTCODEPAGE: v = 850; break; case LOCALE_ILANGUAGE: v = us ? 0x409 : codici[q]; if (!num) { sfW(b, 40, L"%04x", v); s = b; }; break; case LOCALE_IDIGITS: case LOCALE_ICURRDIGITS: v = 2; break; case LOCALE_ITIME: case LOCALE_IDATE: case LOCALE_ILDATE: case LOCALE_ILZERO: case LOCALE_ITLZERO: case LOCALE_ICENTURY: case LOCALE_IDAYLZERO: case LOCALE_IMONLZERO: v = 1; break; case LOCALE_ICURRENCY: v = 3; break; case LOCALE_INEGCURR: v = 9; break; case LOCALE_INEGNUMBER: v = 1; break; case LOCALE_IFIRSTDAYOFWEEK: case LOCALE_IMEASURE: case LOCALE_IFIRSTWEEKOFYEAR: v = 0; break; case LOCALE_ICOUNTRY: v = en ? 44 : 39; break; default: s = L""; }
    if (num) { if (n) *(DWORD *)o = v < 0 ? 0 : v; return 2; }
    if (!s) { sfW(b, 40, L"%d", v); s = b; }
    int k = wcslen(s) + 1; if (n) { if (n < k) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); wcscpy(o, s); } return k;
}
int WINAPI GetLocaleInfoEx(LPCWSTR l, LCTYPE t, LPWSTR o, int n) { return GetLocaleInfoW(LocaleNameToLCID(l, 0), t, o, n); }
int WINAPI GetLocaleInfoA(LCID l, LCTYPE t, LPSTR o, int n) { if (t & LOCALE_RETURN_NUMBER) { GetLocaleInfoW(l, t, (LPWSTR)o, n / 2); return 4; } WCHAR w[128]; int k = GetLocaleInfoW(l, t, w, 128); if (!n) return k; return k ? WideCharToMultiByte(0, 0, w, k, o, n, 0, 0) : 0; }
BOOL WINAPI SetLocaleInfoA(LCID l, LCTYPE t, LPCSTR s) { return TRUE; }
int WINAPI LCMapStringW(LCID l, DWORD f, LPCWSTR s, int n, LPWSTR o, int cap) {
    if (n < 0) n = wcslen(s) + 1; if (f & LCMAP_SORTKEY) { if (cap) { u8 *b = (u8 *)o; for (int i = 0; i < n && i * 2 + 1 < cap; i++) { WCHAR c = lowW(s[i]); b[i * 2] = c >> 8; b[i * 2 + 1] = (u8)c; } } return n * 2 + 1; }
    if (!cap) return n; if (cap < n) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); for (int i = 0; i < n; i++) o[i] = f & LCMAP_UPPERCASE ? upW(s[i]) : f & LCMAP_LOWERCASE ? lowW(s[i]) : s[i]; return n;
}
int WINAPI LCMapStringEx(LPCWSTR l, DWORD f, LPCWSTR s, int n, LPWSTR o, int c, LPNLSVERSIONINFO v, LPVOID r, LPARAM h) { return LCMapStringW(0, f, s, n, o, c); }
int WINAPI LCMapStringA(LCID l, DWORD f, LPCSTR s, int n, LPSTR o, int c) { if (n < 0) n = strlen(s) + 1; if (!c) return n; if (c < n) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); for (int i = 0; i < n; i++) o[i] = f & LCMAP_UPPERCASE ? a1(s[i], 1) : f & LCMAP_LOWERCASE ? a1(s[i], 0) : s[i]; return n; }
int WINAPI CompareStringW(LCID l, DWORD f, LPCWCH a, int na, LPCWCH b, int nb) {
    if (na < 0) na = wcslen(a); if (nb < 0) nb = wcslen(b); int n = MINI(na, nb);
    for (int i = 0; i < n; i++) { WCHAR x = lowW(a[i]), y = lowW(b[i]); if (x != y) return x < y ? 1 : 3; }
    if (na != nb) return na < nb ? 1 : 3; if (!(f & (NORM_IGNORECASE | LINGUISTIC_IGNORECASE))) for (int i = 0; i < n; i++) if (a[i] != b[i]) return a[i] > b[i] ? 1 : 3; return 2;
}
int WINAPI CompareStringEx(LPCWSTR l, DWORD f, LPCWCH a, int na, LPCWCH b, int nb, LPNLSVERSIONINFO v, LPVOID r, LPARAM p) { return CompareStringW(0, f, a, na, b, nb); }
int WINAPI CompareStringOrdinal(LPCWCH a, int na, LPCWCH b, int nb, BOOL ic) { if (na < 0) na = wcslen(a); if (nb < 0) nb = wcslen(b); for (int i = 0; i < na && i < nb; i++) { WCHAR x = ic ? upW(a[i]) : a[i], y = ic ? upW(b[i]) : b[i]; if (x != y) return x < y ? 1 : 3; } return na < nb ? 1 : na > nb ? 3 : 2; }
int WINAPI CompareStringA(LCID l, DWORD f, PCNZCH a, int na, PCNZCH b, int nb) { if (na < 0) na = strlen(a); if (nb < 0) nb = strlen(b); WCHAR *x = xmalloc(na * 2 + 2), *y = xmalloc(nb * 2 + 2); if (na) MultiByteToWideChar(0, 0, a, na, x, na); if (nb) MultiByteToWideChar(0, 0, b, nb, y, nb); int r = CompareStringW(l, f, x, na, y, nb); xfree(x); xfree(y); return r; }
int WINAPI FoldStringW(DWORD f, LPCWCH s, int n, LPWSTR o, int c) { if (n < 0) n = wcslen(s) + 1; if (c) memcpy(o, s, MINI(n, c) * 2); return n; }
int WINAPI NormalizeString(NORM_FORM f, LPCWSTR s, int n, LPWSTR o, int c) { return FoldStringW(0, s, n, o, c); }
