// Collegamenti (.lnk), oggetti COM delle librerie dei programmi, pacchetti .msi chiesti da altri installatori.
#include "osu.h"
#define CINTERFACE
#define COBJMACROS
#include <shlobj.h>
#include <shellapi.h>
int spawn(char **av, char **ev, int fds[3], const char *cd, int newcon);
static int uguali(REFIID a, u32 d) { static const u8 coda[8] = { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 }; return a->Data1 == d && !a->Data2 && !a->Data3 && !memcmp(a->Data4, coda, 8); }

// ---------------- IShellLink ----------------
// Il programma di installazione crea qui le voci del menu Start: quelle che aprono un programma finiscono anche in
// programmi.osu, nella cartella del programma, da dove le legge il menu Orbita.
enum { C_META, C_DESCR, C_CART, C_ARG, C_ICONA, C_N };
typedef struct { IShellLinkW w; IShellLinkA a; IPersistFile p; LONG n; WCHAR *t[C_N], *file; int icona, mostra; WORD tasto; } Col;
#define DA_A(x) ((Col *)((u8 *)(x) - offsetof(Col, a)))
#define DA_P(x) ((Col *)((u8 *)(x) - offsetof(Col, p)))
#ifndef offsetof
#define offsetof(t, m) __builtin_offsetof(t, m)
#endif
static HRESULT metti(Col *c, int i, const WCHAR *s) { xfree(c->t[i]); c->t[i] = s && *s ? wdup(s) : 0; return S_OK; }
static HRESULT mettiA(Col *c, int i, const char *s) { WCHAR *w = s ? A2W(s) : 0; metti(c, i, w); xfree(w); return S_OK; }
static HRESULT prendi(Col *c, int i, WCHAR *o, int n) { if (n <= 0) return S_OK; const WCHAR *s = c->t[i] ? c->t[i] : L""; int k = 0; for (; s[k] && k < n - 1; k++) o[k] = s[k]; o[k] = 0; return S_OK; }
static HRESULT prendiA(Col *c, int i, char *o, int n) { if (n > 0) outA(c->t[i] ? c->t[i] : L"", o, n); return S_OK; }
static HRESULT chiede(Col *c, REFIID i, void **o) {
    *o = i->Data1 == 0x000214F9 || uguali(i, 0) ? (void *)&c->w : i->Data1 == 0x000214EE ? (void *)&c->a : i->Data1 == 0x0000010B || i->Data1 == 0x0000010C ? (void *)&c->p : 0;
    if (!*o) return E_NOINTERFACE; InterlockedIncrement(&c->n); return S_OK;
}
static ULONG piu(Col *c) { return InterlockedIncrement(&c->n); }
static ULONG meno(Col *c) { LONG n = InterlockedDecrement(&c->n); if (!n) { for (int i = 0; i < C_N; i++) xfree(c->t[i]); xfree(c->file); xfree(c); } return n; }
// Le due versioni (testo a 16 e a 8 bit) hanno le stesse voci.
#define VERSIONE(S, T, DA, METTI, PRENDI) \
static HRESULT WINAPI S##qi(IShellLink##S *x, REFIID i, void **o) { return chiede(DA(x), i, o); } \
static ULONG WINAPI S##ar(IShellLink##S *x) { return piu(DA(x)); } \
static ULONG WINAPI S##re(IShellLink##S *x) { return meno(DA(x)); } \
static HRESULT WINAPI S##gp(IShellLink##S *x, T *o, int n, WIN32_FIND_DATA##S *d, DWORD f) { if (d) memset(d, 0, sizeof *d); PRENDI(DA(x), C_META, o, n); return DA(x)->t[C_META] ? S_OK : S_FALSE; } \
static HRESULT WINAPI S##gi(IShellLink##S *x, PIDLIST_ABSOLUTE *p) { WCHAR *t = DA(x)->t[C_META]; *p = 0; return t ? SHParseDisplayName(t, 0, p, 0, 0) : S_FALSE; } \
static HRESULT WINAPI S##si(IShellLink##S *x, PCIDLIST_ABSOLUTE p) { WCHAR b[MAX_PATH]; return SHGetPathFromIDListW(p, b) ? metti(DA(x), C_META, b) : E_INVALIDARG; } \
static HRESULT WINAPI S##gd(IShellLink##S *x, T *o, int n) { return PRENDI(DA(x), C_DESCR, o, n); } \
static HRESULT WINAPI S##sd(IShellLink##S *x, const T *s) { return METTI(DA(x), C_DESCR, s); } \
static HRESULT WINAPI S##gw(IShellLink##S *x, T *o, int n) { return PRENDI(DA(x), C_CART, o, n); } \
static HRESULT WINAPI S##sw(IShellLink##S *x, const T *s) { return METTI(DA(x), C_CART, s); } \
static HRESULT WINAPI S##ga(IShellLink##S *x, T *o, int n) { return PRENDI(DA(x), C_ARG, o, n); } \
static HRESULT WINAPI S##sa(IShellLink##S *x, const T *s) { return METTI(DA(x), C_ARG, s); } \
static HRESULT WINAPI S##gh(IShellLink##S *x, WORD *k) { *k = DA(x)->tasto; return S_OK; } \
static HRESULT WINAPI S##sh(IShellLink##S *x, WORD k) { DA(x)->tasto = k; return S_OK; } \
static HRESULT WINAPI S##gs(IShellLink##S *x, int *k) { *k = DA(x)->mostra; return S_OK; } \
static HRESULT WINAPI S##ss(IShellLink##S *x, int k) { DA(x)->mostra = k; return S_OK; } \
static HRESULT WINAPI S##gc(IShellLink##S *x, T *o, int n, int *k) { *k = DA(x)->icona; return PRENDI(DA(x), C_ICONA, o, n); } \
static HRESULT WINAPI S##sc(IShellLink##S *x, const T *s, int k) { DA(x)->icona = k; return METTI(DA(x), C_ICONA, s); } \
static HRESULT WINAPI S##sr(IShellLink##S *x, const T *s, DWORD r) { return DA(x)->t[C_META] ? S_OK : METTI(DA(x), C_META, s); } \
static HRESULT WINAPI S##rs(IShellLink##S *x, HWND h, DWORD f) { WCHAR *t = DA(x)->t[C_META]; return t && GetFileAttributesW(t) != INVALID_FILE_ATTRIBUTES ? S_OK : S_FALSE; } \
static HRESULT WINAPI S##sp(IShellLink##S *x, const T *s) { return METTI(DA(x), C_META, s); } \
static IShellLink##S##Vtbl v##S = { S##qi, S##ar, S##re, S##gp, S##gi, S##si, S##gd, S##sd, S##gw, S##sw, S##ga, S##sa, S##gh, S##sh, S##gs, S##ss, S##gc, S##sc, S##sr, S##rs, S##sp };
#define DA_W(x) ((Col *)(x))
#undef sa
VERSIONE(W, WCHAR, DA_W, metti, prendi)
VERSIONE(A, char, DA_A, mettiA, prendiA)

static int contiene(const WCHAR *s, const WCHAR *p) { int l = wcslen(p); for (; *s; s++) if (!_wcsnicmp(s, p, l)) return 1; return 0; }
static void nel_menu(Col *c, const WCHAR *lnk) {
    WCHAR *m = c->t[C_META]; if (!m || c->t[C_ARG]) return; WCHAR *x = wcsrchr(m, '.'); if (!x || _wcsicmp(x, L".exe")) return;
    const WCHAR *r = !_wcsnicmp(m, L"C:\\Program Files\\", 17) ? m + 17 : !_wcsnicmp(m, L"C:\\Program Files (x86)\\", 23) ? m + 23 : 0; const WCHAR *f = r ? wcschr(r, '\\') : 0; if (!f) return;
    const WCHAR *n = wcsrchr(lnk, '\\'); n = n ? n + 1 : lnk; if (contiene(n, L"uninst") || contiene(n, L"disinst") || contiene(m, L"\\unins") || contiene(n, L"readme")) return;
    WCHAR *p = xalloc((f - m + 20) * 2); memcpy(p, m, (f - m) * 2); wcscat(p, L"\\programmi.osu"); char *u = upath(p); xfree(p);
    WCHAR *nome = wdup(n); WCHAR *e = wcsrchr(nome, '.'); if (e) *e = 0; WCHAR *per = wdup(m + 3); for (WCHAR *q = per; *q; q++) if (*q == '\\') *q = '/';
    char *a = W2U(nome), *b = W2U(per); int l = strlen(a) + strlen(b) + 3; char *riga = xmalloc(l + 1); strcpy(riga, a); strcat(riga, "\t"); strcat(riga, b); strcat(riga, "\n");
    i64 fd = sys3(S_OPEN, P(u), 02102, 0644); // legge, scrive in fondo, crea
    if (fd >= 0) { KStat s; char *v = 0; if (sys2(S_FSTAT, fd, P(&s)) >= 0) { v = xalloc(s.size + 1); sys4(S_PREAD, fd, P(v), s.size, 0); } if (!v || !strstr(v, b)) sys3(S_WRITE, fd, P(riga), strlen(riga)); xfree(v); sys1(S_CLOSE, fd); }
    xfree(a); xfree(b); xfree(riga); xfree(nome); xfree(per); xfree(u);
}
static HRESULT WINAPI Pqi(IPersistFile *x, REFIID i, void **o) { return chiede(DA_P(x), i, o); }
static ULONG WINAPI Par(IPersistFile *x) { return piu(DA_P(x)); }
static ULONG WINAPI Pre(IPersistFile *x) { return meno(DA_P(x)); }
static HRESULT WINAPI Pcl(IPersistFile *x, CLSID *c) { memset(c, 0, sizeof *c); c->Data1 = 0x00021401; c->Data4[0] = 0xC0; c->Data4[7] = 0x46; return S_OK; }
static HRESULT WINAPI Pdi(IPersistFile *x) { return S_FALSE; }
// Il formato e' quello di Windows: intestazione di 76 byte e poi i testi, ognuno con la sua lunghezza.
static const struct { u32 bit; int i; } pezzi[] = { { 4, C_DESCR }, { 8, C_META }, { 0x10, C_CART }, { 0x20, C_ARG }, { 0x40, C_ICONA } };
static HRESULT WINAPI Psa(IPersistFile *x, LPCOLESTR f, BOOL ric) {
    Col *c = DA_P(x); if (!f) f = c->file; if (!f) return E_INVALIDARG;
    HANDLE h = CreateFileW(f, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0); if (h == INVALID_HANDLE_VALUE) return HRESULT_FROM_WIN32(GetLastError());
    u32 t[19] = { 0x4C, 0x00021401, 0, 0xC0, 0x46000000, 0x80 }; t[14] = c->icona; t[15] = c->mostra ? c->mostra : 1; t[16] = c->tasto; for (int i = 0; i < LEN(pezzi); i++) if (c->t[pezzi[i].i]) t[5] |= pezzi[i].bit;
    DWORD k; WriteFile(h, t, sizeof t, &k, 0);
    for (int i = 0; i < LEN(pezzi); i++) { WCHAR *s = c->t[pezzi[i].i]; if (!s) continue; u16 l = (u16)wcslen(s); WriteFile(h, &l, 2, &k, 0); WriteFile(h, s, l * 2, &k, 0); }
    u32 fine = 0; WriteFile(h, &fine, 4, &k, 0); CloseHandle(h); if (f != c->file) { xfree(c->file); c->file = wdup(f); } nel_menu(c, f); return S_OK;
}
static HRESULT WINAPI Plo(IPersistFile *x, LPCOLESTR f, DWORD m) {
    Col *c = DA_P(x); HANDLE h = CreateFileW(f, GENERIC_READ, 1, 0, OPEN_EXISTING, 0, 0); if (h == INVALID_HANDLE_VALUE) return HRESULT_FROM_WIN32(GetLastError());
    DWORD n = GetFileSize(h, 0), k = 0; if (n > 1 << 20) n = 1 << 20; u8 *b = xalloc(n + 8); ReadFile(h, b, n, &k, 0); CloseHandle(h); u32 fl, o = 76; HRESULT r = E_FAIL;
    if (k >= 76 && *(u32 *)b == 0x4C) {
        fl = *(u32 *)(b + 20); c->icona = *(int *)(b + 56); c->mostra = *(int *)(b + 60); r = S_OK; if (fl & 1 && o + 2 <= k) o += 2 + *(u16 *)(b + o);
        if (fl & 2 && o + 28 <= k) { u32 z = *(u32 *)(b + o), q = *(u32 *)(b + o + 16); if (*(u32 *)(b + o + 8) & 1 && q < z && z <= k - o) { char *s = xalloc(z - q + 1); memcpy(s, b + o + q, z - q); mettiA(c, C_META, s); xfree(s); } o = z <= k - o ? o + z : k; }
        for (int i = 0; i < LEN(pezzi); i++) { if (!(fl & pezzi[i].bit)) continue; if (o + 2 > k) break; u32 l = *(u16 *)(b + o), z = fl & 0x80 ? l * 2 : l; o += 2; if (z > k - o) break; WCHAR *s = xalloc(l * 2 + 2); if (fl & 0x80) memcpy(s, b + o, z); else for (u32 j = 0; j < l; j++) s[j] = b[o + j]; if (pezzi[i].i != C_META || !c->t[C_META]) metti(c, pezzi[i].i, s); xfree(s); o += z; }
    }
    xfree(b); xfree(c->file); c->file = wdup(f); return r;
}
static HRESULT WINAPI Psc(IPersistFile *x, LPCOLESTR f) { return S_OK; }
static HRESULT WINAPI Pcu(IPersistFile *x, LPOLESTR *f) { WCHAR *s = DA_P(x)->file; if (!s) { *f = 0; return S_FALSE; } *f = CoTaskMemAlloc(wcslen(s) * 2 + 2); wcscpy(*f, s); return S_OK; }
static IPersistFileVtbl vP = { Pqi, Par, Pre, Pcl, Pdi, Plo, Psa, Psc, Pcu };
static HRESULT collegamento(REFIID i, void **o) { Col *c = xalloc(sizeof *c); c->w.lpVtbl = &vW; c->a.lpVtbl = &vA; c->p.lpVtbl = &vP; c->n = 1; HRESULT r = chiede(c, i, o); meno(c); return r; }

// ---------------- oggetti COM che stanno in una libreria del programma ----------------
static HRESULT fabbrica(REFCLSID c, REFIID i, void **o) {
    *o = 0; WCHAR k[120], f[1024], t[1024]; sfW(k, 120, L"CLSID\\{%08X-%04X-%04X-%02X%02X-%02X%02X%02X%02X%02X%02X}\\InprocServer32", c->Data1, c->Data2, c->Data3, c->Data4[0], c->Data4[1], c->Data4[2], c->Data4[3], c->Data4[4], c->Data4[5], c->Data4[6], c->Data4[7]);
    extern int manifesto_classe(REFCLSID, WCHAR *, int); DWORD n = sizeof f - 2; memset(f, 0, sizeof f); if (!manifesto_classe(c, f, 1024)) if (RegGetValueW(HKEY_CLASSES_ROOT, k, 0, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, 0, f, &n) || !f[0]) return REGDB_E_CLASSNOTREG;
    if (!ExpandEnvironmentStringsW(f, t, 1024)) return REGDB_E_CLASSNOTREG; WCHAR *p = t; if (*p == '"') { p++; WCHAR *q = wcschr(p, '"'); if (q) *q = 0; }
    HMODULE m = LoadLibraryExW(p, 0, LOAD_WITH_ALTERED_SEARCH_PATH); if (!m) return 0x8007007E; HRESULT (WINAPI *g)(REFCLSID, REFIID, void **) = (void *)GetProcAddress(m, "DllGetClassObject");
    if (!g) return 0x800401F9; HRESULT r = g(c, i, o); return r >= 0 && !*o ? E_NOINTERFACE : r;
}
// Le librerie che trasportano le chiamate fra processi: qui non hanno classi da dare.
HRESULT WINAPI NdrDllGetClassObject(REFCLSID c, REFIID i, void **o, const void **l, const CLSID *p, void *f) { if (o) *o = 0; return CLASS_E_CLASSNOTAVAILABLE; }
static const GUID IID_fab = { 1, 0, 0, { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 } };
// Le classi che un programma mette a disposizione da se'.
static struct { CLSID c; IUnknown *u; } reg[64]; static Lock regl;
HRESULT WINAPI CoRegisterClassObject(REFCLSID c, LPUNKNOWN u, DWORD x, DWORD f, LPDWORD k) { lock(&regl); for (int i = 0; i < LEN(reg); i++) if (!reg[i].u) { reg[i].c = *c; reg[i].u = u; IUnknown_AddRef(u); unlock(&regl); *k = i + 1; return S_OK; } unlock(&regl); return E_OUTOFMEMORY; }
HRESULT WINAPI CoRevokeClassObject(DWORD k) { if (!k || k > LEN(reg)) return E_INVALIDARG; lock(&regl); IUnknown *u = reg[k - 1].u; reg[k - 1].u = 0; unlock(&regl); if (u) IUnknown_Release(u); return S_OK; }
HRESULT WINAPI CoGetClassObject(REFCLSID c, DWORD x, LPVOID s, REFIID i, LPVOID *p) {
    if (!p) return E_POINTER; *p = 0; IUnknown *u = 0; lock(&regl); for (int k = 0; k < LEN(reg); k++) if (reg[k].u && !memcmp(&reg[k].c, c, sizeof *c)) { u = reg[k].u; IUnknown_AddRef(u); break; } unlock(&regl);
    if (u) { HRESULT r = IUnknown_QueryInterface(u, i, p); IUnknown_Release(u); return r; } return fabbrica(c, i, p);
}
HRESULT osu_crea(REFCLSID c, LPUNKNOWN est, DWORD x, REFIID i, void **p) {
    extern HRESULT osu_predefiniti(REFIID, void **); if (c->Data1 == 0x591209C7) return osu_predefiniti(i, p);
    if (uguali(c, 0x00021401)) return est ? CLASS_E_NOAGGREGATION : collegamento(i, p);
    extern HRESULT osu_barra(REFIID, void **), osu_trascina(REFIID, void **); if (c->Data1 == 0x56FDF344) return osu_barra(i, p); if (c->Data1 == 0x4657278A) return osu_trascina(i, p);
    IClassFactory *f = 0; HRESULT r = CoGetClassObject(c, x, 0, &IID_fab, (void **)&f); if ((r < 0 || !f) && uenv("OSU_ECC")) LOG("componente %08x-%04x-%04x non disponibile (interfaccia %08x)\n", (unsigned)c->Data1, c->Data2, c->Data3, (unsigned)i->Data1); if (r < 0) return r; if (!f) return REGDB_E_CLASSNOTREG; r = IClassFactory_CreateInstance(f, est, i, p); IClassFactory_Release(f); return r;
}

// ---------------- pacchetti .msi ----------------
// Li installa osu-installa: qui si traducono solo i percorsi e si aspetta la fine.
char **uenvp(void);
const char *osu_ta(const char *it, const char *en);
#define TA_(it, en) osu_ta(it, en)
// Senza i componenti Linux il pacchetto non si puo' installare: chi usa il computer deve saperlo, perche'
// spesso il programma di installazione principale va avanti lo stesso e poi il programma non si apre.
static void senza_componenti(const char *nome) {
    static int detto; if (detto++) return;
    int fd = (int)sys3(S_OPEN, P("/dev/avviso"), 1, 0); if (fd < 0) return;
    char b[500]; int k = sfA(b, sizeof b, TA_("Serve anche %s: installa i componenti Linux dallo Store, poi ripeti questa installazione.", "%s is also needed: install the Linux components from the Store, then run this setup again."), nome);
    sys3(S_WRITE, fd, P(b), k); sys1(S_CLOSE, fd);
}
static int componenti(void) { return sys2(21, P("/bin/bash"), 0) >= 0; }
// Un pacchetto fatto con WiX Burn (per esempio Visual C++) e' un contenitore di .msi: 1 se qui non si puo' installare.
int osu_burn_no(const char *u) {
    if (componenti()) return 0;
    char b[1024]; int fd = (int)sys3(S_OPEN, P(u), 0, 0); if (fd < 0) return 0; int n = (int)sys3(S_READ, fd, P(b), sizeof b); sys1(S_CLOSE, fd);
    for (int i = 0; i + 8 <= n; i++) if (!memcmp(b + i, ".wixburn", 8)) { const char *q = strrchr(u, '/'); senza_componenti(q ? q + 1 : u); return 1; }
    return 0;
}
i64 osu_msiexec(const WCHAR *riga) {
    int n = 0; WCHAR **a = CommandLineToArgvW(riga, &n); char *av[64]; int k = 0; av[k++] = "/usr/local/bin/osu-windows"; av[k++] = "--figlio"; av[k++] = "msiexec";
    for (int i = 1; a && i < n && k < 62; i++) {
        WCHAR *s = a[i]; int op = *s == '/' || *s == '-', attaccato = op && (s[1] == 'i' || s[1] == 'I') && s[2]; const WCHAR *f = attaccato ? s + 2 : s; if (*f == '"') f++;
        if ((op && !attaccato) || wcschr(f, '=')) { av[k++] = W2U(s); continue; } if (attaccato) av[k++] = "/i"; WCHAR *p = fullpath(f); int l = wcslen(p); if (l && p[l - 1] == '"') p[l - 1] = 0; av[k++] = upath(p); xfree(p);
    }
    av[k] = 0; if (!componenti()) { const char *f = "msiexec"; for (int i = 3; i < k; i++) if (*av[i] == '/' && strrchr(av[i], '.')) f = strrchr(av[i], '/') + 1; senza_componenti(f); return -2; }
    return spawn(av, uenvp(), 0, 0, 0);
}
UINT WINAPI MsiInstallProductW(LPCWSTR f, LPCWSTR c) {
    WCHAR *p = fullpath(f); int l = wcslen(p) + 40; WCHAR *r = xmalloc(l * 2); sfW(r, l, L"msiexec /i \"%s\"", p); i64 pid = osu_msiexec(r); xfree(r); xfree(p); if (pid <= 0) return ERROR_INSTALL_SERVICE_FAILURE;
    int st = 0; while (sys4(S_WAIT4, pid, P(&st), 0, 0) == -4) {} return st ? ERROR_INSTALL_FAILURE : ERROR_SUCCESS;
}
UINT WINAPI MsiInstallProductA(LPCSTR f, LPCSTR c) { WCHAR *w = A2W(f); UINT r = MsiInstallProductW(w, 0); xfree(w); return r; }
DWORD WINAPI MsiSetInternalUI(DWORD l, HWND *h) { return 2; }
void *WINAPI MsiSetExternalUIW(void *h, DWORD f, LPVOID c) { return 0; }
void *WINAPI MsiSetExternalUIA(void *h, DWORD f, LPVOID c) { return 0; }
int WINAPI MsiQueryProductStateW(LPCWSTR p) { return -1; } // INSTALLSTATE_UNKNOWN: non c'e'
int WINAPI MsiQueryProductStateA(LPCSTR p) { return -1; }
int WINAPI MsiQueryFeatureStateW(LPCWSTR p, LPCWSTR f) { return -1; }
UINT WINAPI MsiEnumProductsW(DWORD i, LPWSTR p) { return ERROR_NO_MORE_ITEMS; }
UINT WINAPI MsiEnumProductsA(DWORD i, LPSTR p) { return ERROR_NO_MORE_ITEMS; }
UINT WINAPI MsiEnumProductsExW(LPCWSTR p, LPCWSTR s, DWORD c, DWORD i, LPWSTR ip, void *ic, LPWSTR is, LPDWORD n) { return ERROR_NO_MORE_ITEMS; }
UINT WINAPI MsiEnumRelatedProductsW(LPCWSTR u, DWORD r, DWORD i, LPWSTR p) { return ERROR_NO_MORE_ITEMS; }
UINT WINAPI MsiEnumRelatedProductsA(LPCSTR u, DWORD r, DWORD i, LPSTR p) { return ERROR_NO_MORE_ITEMS; }
UINT WINAPI MsiGetProductInfoA(LPCSTR p, LPCSTR a, LPSTR o, LPDWORD n) { return ERROR_UNKNOWN_PRODUCT; }
