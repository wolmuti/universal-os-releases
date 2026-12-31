// Funzioni piccole che i programmi veri chiedono e che, se mancano, non danno un errore: danno un risultato
// sbagliato. Trovate confrontando le tabelle dei programmi provati con le nostre (lavori-1.3/mancano.py).
// _swab e' il caso peggiore: senza, tutti i nomi negli script di Acrobat risultavano uguali.
#include "gui.h"
#include <oleauto.h>
char *_strrev(char *); int tolower(int); int toupper(int); int mbstowcs_s(size_t *, WCHAR *, size_t, const char *, size_t); WCHAR *_wcsdup(const WCHAR *); LPSTR WINAPI PathFindExtensionA(LPCSTR);

void __cdecl _swab(char *s, char *d, int n) { for (int i = 0; i + 1 < n; i += 2) { char a = s[i], b = s[i + 1]; d[i] = b; d[i + 1] = a; } }
void __cdecl swab(char *s, char *d, int n) { _swab(s, d, n); }

// Testi a piu' byte: la nostra pagina di codici ha caratteri di un byte solo.
void __cdecl _mbccpy(u8 *d, const u8 *s) { *d = *s; }
int __cdecl _mbccpy_s(u8 *d, size_t n, int *l, const u8 *s) { if (!d || !n) return 22; *d = s ? *s : 0; if (l) *l = 1; return s ? 0 : 22; }
int __cdecl _mbscpy_s(u8 *d, size_t n, const u8 *s) { if (!d || !n) return 22; if (!s) { *d = 0; return 22; } for (size_t i = 0; i < n; i++) if (!(d[i] = s[i])) return 0; *d = 0; return 34; }
int __cdecl _mbscat_s(u8 *d, size_t n, const u8 *s) { size_t l = 0; if (!d || !n) return 22; while (l < n && d[l]) l++; if (l == n || !s) { *d = 0; return 22; } int r = _mbscpy_s(d + l, n - l, s); if (r) *d = 0; return r; }
int __cdecl _mbsnbcat_s(u8 *d, size_t n, const u8 *s, size_t c) {
    size_t l = 0; if (!d || !n) return 22; while (l < n && d[l]) l++; if (l == n || (!s && c)) { *d = 0; return 22; }
    for (size_t i = 0; i < c && s[i]; i++) { if (l + 1 >= n) { if (c == (size_t)-1) { d[l] = 0; return 80; } *d = 0; return 34; } d[l++] = s[i]; } d[l] = 0; return 0;
}
u8 *__cdecl _mbsrev(u8 *s) { return (u8 *)_strrev((char *)s); }
int __cdecl _mbslwr_s(u8 *s, size_t n) { if (!s) return 22; for (size_t i = 0; i < n; i++) { if (!s[i]) return 0; s[i] = (u8)tolower(s[i]); } return 22; }
int __cdecl _mbsupr_s(u8 *s, size_t n) { if (!s) return 22; for (size_t i = 0; i < n; i++) { if (!s[i]) return 0; s[i] = (u8)toupper(s[i]); } return 22; }
int __cdecl _mbstowcs_s_l(size_t *r, WCHAR *w, size_t cap, const char *s, size_t n, void *loc) { return mbstowcs_s(r, w, cap, s, n); }
int __cdecl _set_doserrno(unsigned long e) { extern unsigned long *__doserrno(void); *__doserrno() = e; return 0; }

// Percorsi e numeri (shlwapi, pathcch)
BOOL WINAPI PathAddExtensionA(LPSTR p, LPCSTR e) { char *x = PathFindExtensionA(p); if (*x) return FALSE; if (!e) e = ".exe"; if (strlen(p) + strlen(e) >= MAX_PATH) return FALSE; strcpy(x, e); return TRUE; }
BOOL WINAPI PathIsNetworkPathA(LPCSTR p) { return p && (p[0] == '\\' || p[0] == '/') && (p[1] == '\\' || p[1] == '/'); }
static HRESULT bsl(PWSTR p, size_t n, PWSTR *fine, size_t *resto) {
    size_t l = 0; if (!p || !n) return E_INVALIDARG; while (l < n && p[l]) l++; if (l == n) return E_INVALIDARG; HRESULT r = S_FALSE;
    if (l && p[l - 1] != '\\') { if (l + 1 >= n) return 0x8007007A; p[l++] = '\\'; p[l] = 0; r = S_OK; } if (fine) *fine = p + l; if (resto) *resto = n - l; return r;
}
HRESULT WINAPI PathCchAddBackslash(PWSTR p, size_t n) { return bsl(p, n, 0, 0); }
HRESULT WINAPI PathCchAddBackslashEx(PWSTR p, size_t n, PWSTR *f, size_t *r) { return bsl(p, n, f, r); }
HRESULT WINAPI PathCchRemoveBackslash(PWSTR p, size_t n) { size_t l = 0; if (!p || !n) return E_INVALIDARG; while (l < n && p[l]) l++; if (l == n) return E_INVALIDARG; if (l < 2 || p[l - 1] != '\\' || p[l - 2] == ':') return S_FALSE; p[l - 1] = 0; return S_OK; }
HRESULT WINAPI PathCchCombine(PWSTR o, size_t n, PCWSTR a, PCWSTR b);
HRESULT WINAPI PathCchAppend(PWSTR p, size_t n, PCWSTR piu) { WCHAR *c = _wcsdup(p); while (piu && *piu == '\\' && piu[1] != '\\') piu++; HRESULT r = PathCchCombine(p, n, c, piu); free(c); return r; }
LPWSTR WINAPI StrFormatKBSizeW(LONGLONG v, LPWSTR o, UINT n) {
    WCHAR b[40]; int i = 40; u64 k = ((u64)(v < 0 ? 0 : v) + 1023) / 1024; b[--i] = 0; b[--i] = 'B'; b[--i] = 'K'; b[--i] = ' '; int c = 0;
    do { if (c && c % 3 == 0) b[--i] = '.'; b[--i] = (WCHAR)('0' + k % 10); k /= 10; c++; } while (k);
    if (!o || !n) return 0; lstrcpynW(o, b + i, (int)n); return o;
}

// Numeri e testi di OLE
HRESULT WINAPI VarBstrCat(BSTR a, BSTR b, BSTR *o) { if (!o) return E_INVALIDARG; UINT x = SysStringByteLen(a), y = SysStringByteLen(b); BSTR r = SysAllocStringByteLen(0, x + y); if (!r) return E_OUTOFMEMORY; if (x) memcpy(r, a, x); if (y) memcpy((u8 *)r + x, b, y); ((u8 *)r)[x + y] = 0; ((u8 *)r)[x + y + 1] = 0; *o = r; return S_OK; }
HRESULT WINAPI VarBstrFromI4(LONG v, LCID l, ULONG f, BSTR *o) { WCHAR t[16]; int i = 16; u32 k = v < 0 ? 0u - (u32)v : (u32)v; t[--i] = 0; do t[--i] = (WCHAR)('0' + k % 10); while (k /= 10); if (v < 0) t[--i] = '-'; *o = SysAllocString(t + i); return *o ? S_OK : E_OUTOFMEMORY; }
HRESULT WINAPI VarI4FromStr(LPCOLESTR s, LCID l, ULONG f, LONG *o) {
    if (!s) return DISP_E_TYPEMISMATCH; while (*s == ' ') s++; int g = 0; if (*s == '-' || *s == '+') g = *s++ == '-'; if (*s < '0' || *s > '9') return DISP_E_TYPEMISMATCH;
    i64 v = 0; for (; *s >= '0' && *s <= '9'; s++) { v = v * 10 + *s - '0'; if (v > 0x80000000LL) return DISP_E_OVERFLOW; } while (*s == ' ') s++; if (*s) return DISP_E_TYPEMISMATCH; if (g) v = -v; if (v > 0x7FFFFFFF) return DISP_E_OVERFLOW; *o = (LONG)v; return S_OK;
}
HRESULT WINAPI CoFileTimeNow(FILETIME *t) { GetSystemTimeAsFileTime(t); return S_OK; }
ULONG WINAPI IUnknown_AddRef_Proxy(IUnknown *u) { return u->lpVtbl->AddRef(u); }
ULONG WINAPI IUnknown_Release_Proxy(IUnknown *u) { return u->lpVtbl->Release(u); }
HRESULT WINAPI IUnknown_QueryInterface_Proxy(IUnknown *u, REFIID i, void **o) { return u->lpVtbl->QueryInterface(u, i, o); }

// Diritti generici (lettura, scrittura...) tradotti in quelli dell'oggetto
void WINAPI MapGenericMask(PDWORD a, PGENERIC_MAPPING m) { DWORD v = *a; if (v & GENERIC_READ) v |= m->GenericRead; if (v & GENERIC_WRITE) v |= m->GenericWrite; if (v & GENERIC_EXECUTE) v |= m->GenericExecute; if (v & GENERIC_ALL) v |= m->GenericAll; *a = v & 0x0FFFFFFF; }

// Rete: ordine dei byte
static u32 gira(u32 v) { return __builtin_bswap32(v); }
int WINAPI WSAHtonl(uintptr_t s, u32 v, u32 *o) { if (!o) return -1; *o = gira(v); return 0; }
int WINAPI WSANtohl(uintptr_t s, u32 v, u32 *o) { if (!o) return -1; *o = gira(v); return 0; }
int WINAPI WSAHtons(uintptr_t s, u16 v, u16 *o) { if (!o) return -1; *o = (u16)(v << 8 | v >> 8); return 0; }
int WINAPI WSANtohs(uintptr_t s, u16 v, u16 *o) { if (!o) return -1; *o = (u16)(v << 8 | v >> 8); return 0; }

// Libreria del C++
DWORD __cdecl __vcrt_GetModuleFileNameW(HMODULE m, LPWSTR o, DWORD n) { return GetModuleFileNameW(m, o, n); }
HMODULE __cdecl __vcrt_LoadLibraryExW(LPCWSTR n, HANDLE h, DWORD f) { return LoadLibraryExW(n, h, f); }
void *__cdecl _get_purecall_handler(void) { return 0; }
