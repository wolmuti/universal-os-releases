// Contesti di attivazione: le classi COM che un programma dichiara in un manifesto (.manifest accanto alle librerie,
// o dentro l'eseguibile) invece che nel registro. Acrobat carica cosi' il controllo ortografico.
#include "osu.h"
#include <objbase.h>
typedef struct Classe { struct Classe *next; CLSID c; WCHAR *dll; } Classe;
typedef struct { LONG refs; Classe *l; } Ctx;
typedef struct Attivo { struct Attivo *next; DWORD chi; Ctx *x; } Attivo;
#define VUOTO ((HANDLE)0x77) // un contesto senza classi nostre
static Attivo *att; static Lock al; static Ctx mio; static int letto;

static char *leggi(const WCHAR *f) { HANDLE h = CreateFileW(f, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); if (h == INVALID_HANDLE_VALUE) return 0; DWORD n = GetFileSize(h, 0), k = 0; if (n > 1 << 20) n = 0; char *b = xalloc(n + 1); ReadFile(h, b, n, &k, 0); b[k] = 0; CloseHandle(h); return b; }
static const char *cerca(const char *p, const char *e, const char *w) { size_t n = strlen(w); for (; p + n <= e; p++) if (!memcmp(p, w, n)) return p; return 0; }
static int attributo(const char *p, const char *e, const char *nome, WCHAR *o, int max) { // nome = "valore", dentro un solo elemento
    size_t n = strlen(nome); *o = 0;
    for (const char *q = p; (q = cerca(q, e, nome)); q += n) {
        if (q == p || (u8)q[-1] > ' ') continue; const char *s = q + n; while (s < e && (u8)*s <= ' ') s++; if (s >= e || *s != '=') continue; s++; while (s < e && (u8)*s <= ' ') s++;
        if (s >= e || (*s != '"' && *s != '\'')) continue; char a = *s++; int k = 0; while (s < e && *s != a && k < max - 1) o[k++] = (u8)*s++; o[k] = 0; return k > 0;
    } return 0;
}
static int semplice(const WCHAR *n) { return !wcsstr(n, L"..") && !wcschr(n, ':') && n[0] != '\\' && n[0] != '/'; }
static void esamina(Ctx *x, const char *b, const WCHAR *dir, int liv) { // dir finisce con la barra
    WCHAR dll[300] = L"", v[300], t[1100]; const char *fine = b + strlen(b); int dip = 0;
    for (const char *p = b; (p = strchr(p, '<')); ) {
        if (!strncmp(p, "<!--", 4)) { p = strstr(p, "-->"); if (!p) return; continue; }
        const char *e = strchr(p, '>'); if (!e) e = fine; const char *n = p + 1; int chiude = *n == '/'; if (chiude) n++; const char *w = n; while (w < e && (u8)*w > ' ' && *w != '/') w++; for (const char *q = n; q < w; q++) if (*q == ':') { n = q + 1; break; } size_t l = w - n;
#define E_(s) (l == sizeof s - 1 && !memcmp(n, s, l))
        if (E_("dependentAssembly")) dip = !chiude;
        else if (chiude) { if (E_("file")) dll[0] = 0; }
        else if (E_("file")) { attributo(w, e, "name", dll, 300); }
        else if (E_("comClass") && dll[0] && semplice(dll) && attributo(w, e, "clsid", v, 300)) { Classe *c = xalloc(sizeof *c); if (CLSIDFromString(v, &c->c) >= 0) { sfW(t, 1100, L"%s%s", dir, dll); c->dll = wdup(t); c->next = x->l; x->l = c; } else xfree(c); }
        else if (E_("assemblyIdentity") && dip && liv < 4 && attributo(w, e, "name", v, 300) && semplice(v)) {
            char *f; sfW(t, 1100, L"%s%s.manifest", dir, v); f = leggi(t); if (f) esamina(x, f, dir, liv + 1); else { WCHAR d[700]; sfW(d, 700, L"%s%s\\", dir, v); sfW(t, 1100, L"%s%s.manifest", d, v); if ((f = leggi(t))) esamina(x, f, d, liv + 1); } xfree(f);
        }
        p = e; if (!*p) return;
    }
}
static void risorsa(Ctx *x, HMODULE m, const WCHAR *id, const WCHAR *dir) { HRSRC r = FindResourceW(m, id, MAKEINTRESOURCEW(24)); if (!r) return; DWORD n = SizeofResource(m, r); const void *q = LockResource(LoadResource(m, r)); if (!q) return; char *b = xalloc(n + 1); memcpy(b, q, n); esamina(x, b, dir, 0); xfree(b); }
static void cartella(const WCHAR *f, WCHAR *d, int n) { lstrcpynW(d, f, n); WCHAR *b = 0; for (WCHAR *p = d; *p; p++) if (*p == '\\' || *p == '/') b = p; if (b) b[1] = 0; else d[0] = 0; }

HANDLE WINAPI CreateActCtxW(PCACTCTXW a) {
    if (!a || a->cbSize < 24) { SetLastError(ERROR_INVALID_PARAMETER); return INVALID_HANDLE_VALUE; }
    WCHAR f[1024] = L"", d[1024] = L""; HMODULE m = a->dwFlags & ACTCTX_FLAG_HMODULE_VALID ? a->hModule : 0;
    if (a->lpSource) { const WCHAR *s = a->lpSource; if (a->dwFlags & ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID && a->lpAssemblyDirectory && s[0] != '\\' && s[0] != '/' && !(s[0] && s[1] == ':')) { int l = (int)wcslen(a->lpAssemblyDirectory); sfW(f, 1024, L"%s%s%s", a->lpAssemblyDirectory, l && a->lpAssemblyDirectory[l - 1] != '\\' ? L"\\" : L"", s); } else GetFullPathNameW(s, 1024, f, 0); }
    else if (m) GetModuleFileNameW(m, f, 1024); else return VUOTO;
    if (a->dwFlags & ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID && a->lpAssemblyDirectory) { int l = (int)wcslen(a->lpAssemblyDirectory); sfW(d, 1024, L"%s%s", a->lpAssemblyDirectory, l && a->lpAssemblyDirectory[l - 1] != '\\' ? L"\\" : L""); } else cartella(f, d, 1024);
    Ctx *x = xalloc(sizeof *x); x->refs = 1;
    if (a->dwFlags & ACTCTX_FLAG_RESOURCE_NAME_VALID && a->lpResourceName) { if (m) risorsa(x, m, a->lpResourceName, d); else { HMODULE q = LoadLibraryExW(f, 0, LOAD_LIBRARY_AS_DATAFILE); if (q) { risorsa(x, q, a->lpResourceName, d); FreeLibrary(q); } } }
    else if (!m || a->lpSource) { char *b = leggi(f); if (b) { if (b[0] == 'M' && b[1] == 'Z') { HMODULE q = LoadLibraryExW(f, 0, LOAD_LIBRARY_AS_DATAFILE); if (q) { risorsa(x, q, MAKEINTRESOURCEW(1), d); FreeLibrary(q); } } else esamina(x, b, d, 0); xfree(b); } }
    if (!x->l) { xfree(x); return VUOTO; } return x;
}
HANDLE WINAPI CreateActCtxA(PCACTCTXA a) { if (!a) return INVALID_HANDLE_VALUE; ACTCTXW w; memset(&w, 0, sizeof w); w.cbSize = sizeof w; w.dwFlags = a->dwFlags; WCHAR *s = a->lpSource ? A2W(a->lpSource) : 0, *d = a->dwFlags & ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID && a->lpAssemblyDirectory ? A2W(a->lpAssemblyDirectory) : 0, *r = 0; w.lpSource = s; w.lpAssemblyDirectory = d; if (a->dwFlags & ACTCTX_FLAG_RESOURCE_NAME_VALID) w.lpResourceName = IS_INTRESOURCE(a->lpResourceName) ? (LPCWSTR)a->lpResourceName : (r = A2W(a->lpResourceName)); if (a->dwFlags & ACTCTX_FLAG_HMODULE_VALID) w.hModule = a->hModule; HANDLE h = CreateActCtxW(&w); xfree(s); xfree(d); xfree(r); return h; }
void WINAPI AddRefActCtx(HANDLE h) { if (h && h != VUOTO && h != INVALID_HANDLE_VALUE) InterlockedIncrement(&((Ctx *)h)->refs); }
void WINAPI ReleaseActCtx(HANDLE h) { if (!h || h == VUOTO || h == INVALID_HANDLE_VALUE) return; Ctx *x = h; if (InterlockedDecrement(&x->refs)) return; for (Classe *c = x->l; c;) { Classe *n = c->next; xfree(c->dll); xfree(c); c = n; } xfree(x); }
BOOL WINAPI ActivateActCtx(HANDLE h, ULONG_PTR *k) { if (!k || h == INVALID_HANDLE_VALUE) { SetLastError(ERROR_INVALID_PARAMETER); return FALSE; } if (!h || h == VUOTO) { *k = 1; return TRUE; } Attivo *a = xalloc(sizeof *a); a->chi = GetCurrentThreadId(); a->x = h; AddRefActCtx(h); lock(&al); a->next = att; att = a; unlock(&al); *k = (ULONG_PTR)a; return TRUE; }
BOOL WINAPI DeactivateActCtx(DWORD f, ULONG_PTR k) { if (k == 1) return TRUE; Ctx *x = 0; lock(&al); for (Attivo **l = &att; *l; l = &(*l)->next) if ((ULONG_PTR)*l == k) { Attivo *a = *l; x = a->x; *l = a->next; xfree(a); break; } unlock(&al); if (x) ReleaseActCtx(x); return TRUE; }
BOOL WINAPI GetCurrentActCtx(HANDLE *h) { DWORD t = GetCurrentThreadId(); *h = 0; lock(&al); for (Attivo *a = att; a; a = a->next) if (a->chi == t) { *h = a->x; AddRefActCtx(*h); break; } unlock(&al); return TRUE; }

int manifesto_classe(REFCLSID c, WCHAR *o, int n) { // la libreria di una classe: prima il contesto attivo, poi il programma
    DWORD t = GetCurrentThreadId(); int ok = 0; lock(&al);
    if (!letto) { letto = 1; WCHAR f[1024], d[1024]; HMODULE m = GetModuleHandleW(0); if (GetModuleFileNameW(m, f, 1024)) { cartella(f, d, 1024); risorsa(&mio, m, MAKEINTRESOURCEW(1), d); } }
    for (Attivo *a = att; a && !ok; a = a->next) if (a->chi == t) for (Classe *q = a->x->l; q; q = q->next) if (!memcmp(&q->c, c, sizeof *c)) { lstrcpynW(o, q->dll, n); ok = 1; break; }
    for (Classe *q = mio.l; q && !ok; q = q->next) if (!memcmp(&q->c, c, sizeof *c)) { lstrcpynW(o, q->dll, n); ok = 1; }
    unlock(&al); return ok;
}
