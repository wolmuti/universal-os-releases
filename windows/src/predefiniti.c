// Quale programma apre un tipo di file (IApplicationAssociationRegistration): i programmi lo chiedono
// per sapere se sono gia' quello predefinito. In Universal OS un programma che apre quel tipo di file lo
// diventa da solo quando si installa (tools/linux/osu-tipi), quindi la risposta segue la stessa regola.
#include "gui.h"
#include <objbase.h>
#include <shobjidl.h>

static BOOL leggi(HKEY h, const WCHAR *k, const WCHAR *v, WCHAR *o, DWORD c) { DWORD n = c * 2 - 2; memset(o, 0, c * 2); return !RegGetValueW(h, k, v, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, 0, o, &n) && o[0]; }
// Il tipo che un programma registrato ("Adobe Acrobat") dichiara per ".pdf" o per "http".
static BOOL dichiara(const WCHAR *app, const WCHAR *q, WCHAR *o, DWORD c) {
    WCHAR k[600], p[600]; if (!leggi(HKEY_LOCAL_MACHINE, L"SOFTWARE\\RegisteredApplications", app, k, 600) && !leggi(HKEY_CURRENT_USER, L"SOFTWARE\\RegisteredApplications", app, k, 600)) return FALSE;
    sfW(p, 600, L"%s\\%s", k, *q == '.' ? L"FileAssociations" : L"UrlAssociations"); return leggi(HKEY_LOCAL_MACHINE, p, q, o, c) || leggi(HKEY_CURRENT_USER, p, q, o, c);
}
static void scelta(const WCHAR *q, WCHAR *k) { sfW(k, 300, *q == '.' ? L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\%s\\UserChoice" : L"Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\%s\\UserChoice", q); }
static BOOL attuale(const WCHAR *q, WCHAR *o, DWORD c) {
    WCHAR k[300], n[200]; scelta(q, k); if (leggi(HKEY_CURRENT_USER, k, L"ProgId", o, c)) return TRUE;
    if (*q != '.') return FALSE;
    if (leggi(HKEY_CLASSES_ROOT, q, 0, o, c)) return TRUE;
    HKEY h; if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\RegisteredApplications", 0, KEY_READ, &h)) return FALSE;
    BOOL r = FALSE; DWORD l = 200; for (DWORD i = 0; !r && !RegEnumValueW(h, i, n, &l, 0, 0, 0, 0); i++, l = 200) r = dichiara(n, q, o, c);
    RegCloseKey(h); return r;
}
#define AAR IApplicationAssociationRegistration
static HRESULT WINAPI Aqi(AAR *x, REFIID i, void **o) { static const GUID me = { 0x4e530b0a, 0xe611, 0x4c77, { 0xa3, 0xac, 0x90, 0x31, 0xd0, 0x22, 0x28, 0x1b } }, un = { 0, 0, 0, { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 } }; if (!memcmp(i, &me, 16) || !memcmp(i, &un, 16)) { *o = x; return S_OK; } *o = 0; return E_NOINTERFACE; }
static ULONG WINAPI Aar(AAR *x) { return 2; }
static ULONG WINAPI Are(AAR *x) { return 1; }
static HRESULT WINAPI Aqu(AAR *x, LPCWSTR q, ASSOCIATIONTYPE t, ASSOCIATIONLEVEL l, LPWSTR *o) { WCHAR b[300]; if (!q || !o) return E_POINTER; *o = 0; if (!attuale(q, b, 300)) return HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION); *o = CoTaskMemAlloc(wcslen(b) * 2 + 2); wcscpy(*o, b); return S_OK; }
static HRESULT WINAPI Ais(AAR *x, LPCWSTR q, ASSOCIATIONTYPE t, ASSOCIATIONLEVEL l, LPCWSTR app, WINBOOL *d) { WCHAR a[300], b[300]; if (!q || !app || !d) return E_POINTER; *d = dichiara(app, q, a, 300) && attuale(q, b, 300) && !_wcsicmp(a, b); return S_OK; }
static HRESULT WINAPI Aal(AAR *x, ASSOCIATIONLEVEL l, LPCWSTR app, WINBOOL *d) { if (!d) return E_POINTER; *d = FALSE; return S_OK; }
static HRESULT WINAPI Ase(AAR *x, LPCWSTR app, LPCWSTR q, ASSOCIATIONTYPE t) { WCHAR a[300], k[300]; if (!q || !app) return E_POINTER; if (!dichiara(app, q, a, 300)) return HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION); scelta(q, k); HKEY h; LONG r = RegCreateKeyExW(HKEY_CURRENT_USER, k, 0, 0, 0, KEY_WRITE, 0, &h, 0); if (r) return HRESULT_FROM_WIN32(r); RegSetValueExW(h, L"ProgId", 0, REG_SZ, (void *)a, wcslen(a) * 2 + 2); RegCloseKey(h); return S_OK; }
static HRESULT WINAPI Asa(AAR *x, LPCWSTR app) { return S_OK; }
static HRESULT WINAPI Acl(AAR *x) { return S_OK; }
static IApplicationAssociationRegistrationVtbl vA = { Aqi, Aar, Are, Aqu, Ais, Aal, Ase, Asa, Acl };
HRESULT osu_predefiniti(REFIID i, void **o) { static AAR a = { &vA }; return Aqi(&a, i, o); }
