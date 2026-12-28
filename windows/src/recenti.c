// Quello che chiedono i programmi a 64 bit di oggi (LibreOffice 26, Python 3.13): le poche funzioni che fanno
// davvero qualcosa stanno qui, i servizi che non ci sono in rifiuti.c.
#define COBJMACROS
#include "osu.h"
#include <winsock2.h>
#include <objbase.h>
#include <oleauto.h>

// ---------------- salti lunghi: il compilatore passa anche il quadro della funzione, in rdx ----------------
#if RVA64
asm(".globl __intrinsic_setjmp\n__intrinsic_setjmp:\n.globl __intrinsic_setjmpex\n__intrinsic_setjmpex:\n jmp _setjmpex\n");
BOOLEAN WINAPI RtlIsEcCode(ULONG_PTR p) { return FALSE; }
#endif
int __FrameUnwindFilter(void *p) { return 0; }

// ---------------- file e percorsi ----------------
HRESULT WINAPI PathCchRemoveFileSpec(LPWSTR p, size_t n) {
    if (!p) return E_INVALIDARG; int l = wcslen(p), r = l > 1 && p[1] == ':' ? (p[2] == '\\' ? 3 : 2) : p[0] == '\\' ? 1 : 0, k = l;
    if (r == 1 && p[1] == '\\') { r = 2; while (p[r] && p[r] != '\\') r++; if (p[r]) r++; while (p[r] && p[r] != '\\') r++; } // \\computer\cartella
    while (k > r && p[k - 1] != '\\') k--; while (k > r && p[k - 1] == '\\') k--; if (k >= l) return S_FALSE; p[k] = 0; return S_OK;
}
HRESULT WINAPI PathCchFindExtension(LPCWSTR p, size_t n, LPCWSTR *o) { if (!p || !o) return E_INVALIDARG; const WCHAR *f = p + wcslen(p), *e = f; for (const WCHAR *q = f; q > p && q[-1] != '\\' && q[-1] != ' '; q--) if (q[-1] == '.') { e = q - 1; break; } *o = e; return S_OK; }
DWORD WINAPI GetFinalPathNameByHandleA(HANDLE h, LPSTR o, DWORD c, DWORD f) { WCHAR w[1024]; DWORD r = GetFinalPathNameByHandleW(h, w, LEN(w), f); if (!r || r >= LEN(w)) return 0; int k = WideCharToMultiByte(CP_ACP, 0, w, -1, 0, 0, 0, 0); if ((DWORD)k > c) return k; WideCharToMultiByte(CP_ACP, 0, w, -1, o, c, 0, 0); return k - 1; }
HRESULT WINAPI CopyFile2(PCWSTR a, PCWSTR b, COPYFILE2_EXTENDED_PARAMETERS *p) { DWORD f = p ? p->dwCopyFlags : 0; return CopyFileW(a, b, f & 1) ? S_OK : HRESULT_FROM_WIN32(GetLastError()); }
BOOL WINAPI NeedCurrentDirectoryForExePathW(LPCWSTR n) { return TRUE; } BOOL WINAPI NeedCurrentDirectoryForExePathA(LPCSTR n) { return TRUE; }
// Le librerie si cercano comunque accanto al programma: la cartella in piu' si aggiunge al percorso dei programmi.
void *WINAPI AddDllDirectory(PCWSTR d) { if (!d) { SetLastError(ERROR_INVALID_PARAMETER); return 0; } SetDllDirectoryW(d); return (void *)1; } BOOL WINAPI RemoveDllDirectory(void *c) { return TRUE; }
DWORD WINAPI QueryDosDeviceA(LPCSTR n, LPSTR o, DWORD c) { SetLastError(ERROR_FILE_NOT_FOUND); return 0; }
DWORD WINAPI K32GetMappedFileNameA(HANDLE p, LPVOID a, LPSTR o, DWORD n) { SetLastError(ERROR_NOT_SUPPORTED); return 0; }
HFILE WINAPI OpenFile(LPCSTR n, LPOFSTRUCT o, UINT f) {
    if (o) { memset(o, 0, sizeof *o); o->cBytes = sizeof *o; } char b[MAX_PATH]; DWORD r = GetFullPathNameA(n, sizeof b, b, 0); if (o && r && r < sizeof b) strcpy(o->szPathName, b);
    if (f & 0x200) return DeleteFileA(n) ? 1 : HFILE_ERROR; int cr = f & 0x1000, acc = f & 3;
    HANDLE h = CreateFileA(n, cr || acc == 2 ? GENERIC_READ | GENERIC_WRITE : acc == 1 ? GENERIC_WRITE : GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, cr ? CREATE_ALWAYS : OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) { if (o) o->nErrCode = (WORD)GetLastError(); return HFILE_ERROR; } if (f & 0x4100) { CloseHandle(h); return 1; } return (HFILE)(INT_PTR)h;
}
BOOL WINAPI SetWaitableTimerEx(HANDLE h, const LARGE_INTEGER *d, LONG per, PTIMERAPCROUTINE r, LPVOID a, PREASON_CONTEXT motivo, ULONG tolleranza) { return SetWaitableTimer(h, d, per, r, a, FALSE); }
BOOL WINAPI PathIsUNCServerShareW(LPCWSTR p) { if (!p || p[0] != '\\' || p[1] != '\\') return FALSE; int n = 0; for (p += 2; *p; p++) if (*p == '\\') n++; return n == 1; }
LSTATUS WINAPI RegDeleteKeyValueW(HKEY h, LPCWSTR k, LPCWSTR v) { HKEY q = h; LSTATUS r = k && *k ? RegOpenKeyExW(h, k, 0, KEY_SET_VALUE, &q) : 0; if (r) return r; r = RegDeleteValueW(q, v); if (q != h) RegCloseKey(q); return r; }

// ---------------- testo e numeri ----------------
int _mbsnbcpy_s(u8 *d, size_t dn, const u8 *s, size_t n) { if (!d || !dn) return 22; if (!s) { *d = 0; return n ? 22 : 0; } size_t i = 0; while (i < n && s[i]) { if (i + 1 >= dn) { if (n == (size_t)-1) break; *d = 0; return 34; } d[i] = s[i]; i++; } d[i] = 0; return 0; }
RPC_STATUS WINAPI UuidFromStringW(RPC_WSTR s, UUID *u) {
    if (!s) { memset(u, 0, 16); return 0; } WCHAR b[40]; if (wcslen((WCHAR *)s) != 36) return 1705; b[0] = '{'; memcpy(b + 1, s, 72); b[37] = '}'; b[38] = 0; return IIDFromString(b, (IID *)u) ? 1705 : 0;
}
HRESULT WINAPI VarUI8FromDec(DECIMAL *d, ULONG64 *o) { double v; if (d->scale == 0) { if (d->sign && (d->Lo64 || d->Hi32)) return DISP_E_OVERFLOW; if (d->Hi32) return DISP_E_OVERFLOW; *o = d->Lo64; return S_OK; } HRESULT r = VarR8FromDec(d, &v); if (r) return r; if (v < 0 || v >= 18446744073709551616.0) return DISP_E_OVERFLOW; u64 k = (u64)v; double re = v - (double)k; if (re > 0.5 || (re == 0.5 && k & 1)) k++; *o = k; return S_OK; }
HRESULT WINAPI PropVariantToDouble(const PROPVARIANT *p, double *o) { VARIANT v; VariantInit(&v); HRESULT r = VariantChangeType(&v, (VARIANT *)p, 0, VT_R8); *o = r ? 0 : v.dblVal; return r; }
// Cerca un'interfaccia nella tabella dell'oggetto: { IID, distanza dall'inizio }.
typedef struct { const IID *id; DWORD da; } Voce;
HRESULT WINAPI QISearch(void *o, const Voce *t, REFIID id, void **out) {
    if (!out) return E_POINTER; for (const Voce *v = t; v->id; v++) if (!memcmp(v->id, id, 16)) { IUnknown *u = (IUnknown *)((u8 *)o + v->da); *out = u; IUnknown_AddRef(u); return S_OK; }
    static const IID iu = { 0, 0, 0, { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 } }; if (!memcmp(id, &iu, 16)) { IUnknown *u = (IUnknown *)((u8 *)o + t[0].da); *out = u; IUnknown_AddRef(u); return S_OK; } *out = 0; return E_NOINTERFACE;
}

// ---------------- rete ----------------
INT WSAAPI WSAStringToAddressA(LPSTR s, INT f, LPWSAPROTOCOL_INFOA p, struct sockaddr *a, LPINT n);
int WSAAPI inet_pton(int f, const char *s, void *o);
int WSAAPI WSARecvFrom(SOCKET s, LPWSABUF v, DWORD n, LPDWORD got, LPDWORD fl, struct sockaddr *a, LPINT an, LPWSAOVERLAPPED o, LPWSAOVERLAPPED_COMPLETION_ROUTINE c) {
    if (o) { WSASetLastError(WSAEOPNOTSUPP); return -1; } if (!n) { WSASetLastError(WSAEINVAL); return -1; } int r = recvfrom(s, v[0].buf, v[0].len, fl ? *fl : 0, a, an); if (r < 0) return -1; if (got) *got = r; if (fl) *fl = 0; return 0;
}
int WSAAPI WSASendTo(SOCKET s, LPWSABUF v, DWORD n, LPDWORD got, DWORD fl, const struct sockaddr *a, int an, LPWSAOVERLAPPED o, LPWSAOVERLAPPED_COMPLETION_ROUTINE c) {
    if (o) { WSASetLastError(WSAEOPNOTSUPP); return -1; } u32 t = 0; for (DWORD i = 0; i < n; i++) t += v[i].len; char *b = xmalloc(t + 1); t = 0; for (DWORD i = 0; i < n; i++) { memcpy(b + t, v[i].buf, v[i].len); t += v[i].len; }
    int r = sendto(s, b, t, fl, a, an); int e = r < 0 ? WSAGetLastError() : 0; xfree(b); if (r < 0) { WSASetLastError(e); return -1; } if (got) *got = r; return 0;
}
INT WSAAPI WSAStringToAddressW(LPWSTR s, INT f, LPWSAPROTOCOL_INFOW p, struct sockaddr *a, LPINT n) { char *t = W2A(s); INT r = WSAStringToAddressA(t, f, 0, a, n); int e = r ? WSAGetLastError() : 0; xfree(t); if (r) WSASetLastError(e); return r; }
BOOL WINAPI InternetGetConnectedState(LPDWORD f, DWORD z) { if (f) *f = 2; return TRUE; }
BOOL WINAPI InternetGetConnectedStateExW(LPDWORD f, LPWSTR n, DWORD c, DWORD z) { if (n && c) *n = 0; return InternetGetConnectedState(f, 0); }
INT WSAAPI WSAStringToAddressA(LPSTR s, INT f, LPWSAPROTOCOL_INFOA p, struct sockaddr *a, LPINT n) {
    char b[80]; if (!s || strlen(s) >= sizeof b) { WSASetLastError(WSAEINVAL); return -1; } strcpy(b, s); int porta = 0; char *q = b;
    if (f == AF_INET) { char *d = strchr(b, ':'); if (d) { *d = 0; porta = atoi(d + 1); } struct sockaddr_in *v = (void *)a; if (*n < (int)sizeof *v) { WSASetLastError(WSAEFAULT); return -1; } memset(v, 0, sizeof *v); if (inet_pton(AF_INET, q, &v->sin_addr) != 1) { WSASetLastError(WSAEINVAL); return -1; } v->sin_family = AF_INET; v->sin_port = htons(porta); *n = sizeof *v; return 0; }
    if (f == 23) { struct { u16 fam, porta; u32 flusso; u8 ip[16]; u32 zona; } *v = (void *)a; if (*q == '[') { q++; char *d = strchr(q, ']'); if (d) { *d = 0; if (d[1] == ':') porta = atoi(d + 2); } } char *z = strchr(q, '%'); if (z) *z++ = 0; if (*n < (int)sizeof *v) { WSASetLastError(WSAEFAULT); return -1; } memset(v, 0, sizeof *v); if (inet_pton(23, q, v->ip) != 1) { WSASetLastError(WSAEINVAL); return -1; } v->fam = 23; v->porta = htons(porta); if (z) v->zona = atoi(z); *n = sizeof *v; return 0; }
    WSASetLastError(WSAEINVAL); return -1;
}
int _timespec32_get(int *t, int base) { if (!t || base != 1) return 0; FILETIME f; GetSystemTimeAsFileTime(&f); u64 v = ((u64)f.dwHighDateTime << 32 | f.dwLowDateTime) - 116444736000000000ull; t[0] = (int)(v / 10000000); t[1] = (int)(v % 10000000) * 100; return base; }
