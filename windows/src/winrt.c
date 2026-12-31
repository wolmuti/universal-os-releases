// Windows Runtime: le stringhe HSTRING e le poche classi che servono ai programmi moderni per partire.
#define COBJMACROS
#include "osu.h"
#include <objbase.h>

// La forma in memoria e' quella vera: C++/WinRT crea le sue stringhe da solo e poi le passa a noi.
typedef struct { u32 modi, n, r1, r2; const WCHAR *s; } Testa; // modi: 1 = non possiede il testo
typedef struct { Testa t; LONG refs; WCHAR b[1]; } Hs;
typedef Testa *HS;
#define E_BOUNDS ((HRESULT)0x8000000B)
#define ERR_CLASSE ((HRESULT)0x80040154) // REGDB_E_CLASSNOTREG

HRESULT WINAPI WindowsPreallocateStringBuffer(UINT32 n, WCHAR **b, void **o) { *o = 0; Hs *h = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *h + (SIZE_T)n * 2); if (!h) return E_OUTOFMEMORY; h->t.n = n; h->t.s = h->b; h->refs = 1; *b = h->b; *o = h; return S_OK; }
HRESULT WINAPI WindowsPromoteStringBuffer(void *b, HS *o) { *o = b; return S_OK; }
HRESULT WINAPI WindowsCreateString(const WCHAR *s, UINT32 n, HS *o) { if (!o) return E_INVALIDARG; *o = 0; if (!n) return S_OK; if (!s) return E_POINTER; WCHAR *b; HRESULT r = WindowsPreallocateStringBuffer(n, &b, (void **)o); if (!r) memcpy(b, s, n * 2); return r; }
HRESULT WINAPI WindowsCreateStringReference(const WCHAR *s, UINT32 n, Testa *t, HS *o) { if (!o || !t) return E_INVALIDARG; *o = 0; if (!n) return S_OK; if (!s) return E_POINTER; if (s[n]) return E_INVALIDARG; *t = (Testa) { 1, n, 0, 0, s }; *o = t; return S_OK; }
HRESULT WINAPI WindowsDeleteString(HS h) { if (h && !(h->modi & 1) && !InterlockedDecrement(&((Hs *)h)->refs)) HeapFree(GetProcessHeap(), 0, h); return S_OK; }
HRESULT WINAPI WindowsDeleteStringBuffer(HS h) { return WindowsDeleteString(h); }
HRESULT WINAPI WindowsDuplicateString(HS h, HS *o) { if (!o) return E_INVALIDARG; if (!h) { *o = 0; return S_OK; } if (h->modi & 1) return WindowsCreateString(h->s, h->n, o); InterlockedIncrement(&((Hs *)h)->refs); *o = h; return S_OK; }
UINT32 WINAPI WindowsGetStringLen(HS h) { return h ? h->n : 0; }
const WCHAR *WINAPI WindowsGetStringRawBuffer(HS h, UINT32 *n) { if (n) *n = h ? h->n : 0; return h ? h->s : L""; }
BOOL WINAPI WindowsIsStringEmpty(HS h) { return !h || !h->n; }
HRESULT WINAPI WindowsStringHasEmbeddedNull(HS h, BOOL *o) { *o = FALSE; for (u32 i = 0; h && i < h->n; i++) if (!h->s[i]) *o = TRUE; return S_OK; }
HRESULT WINAPI WindowsCompareStringOrdinal(HS a, HS b, INT32 *o) { UINT32 n, m; const WCHAR *s = WindowsGetStringRawBuffer(a, &n), *t = WindowsGetStringRawBuffer(b, &m); *o = 0; for (u32 i = 0; i < n && i < m; i++) if (s[i] != t[i]) { *o = s[i] < t[i] ? -1 : 1; return S_OK; } *o = n < m ? -1 : n > m; return S_OK; }
HRESULT WINAPI WindowsConcatString(HS a, HS b, HS *o) { UINT32 n, m; const WCHAR *s = WindowsGetStringRawBuffer(a, &n), *t = WindowsGetStringRawBuffer(b, &m); WCHAR *d; *o = 0; if (!(n + m)) return S_OK; HRESULT r = WindowsPreallocateStringBuffer(n + m, &d, (void **)o); if (!r) { memcpy(d, s, n * 2); memcpy(d + n, t, m * 2); } return r; }
HRESULT WINAPI WindowsSubstringWithSpecifiedLength(HS h, UINT32 a, UINT32 n, HS *o) { UINT32 l; const WCHAR *s = WindowsGetStringRawBuffer(h, &l); if (a > l || n > l - a) return E_BOUNDS; return WindowsCreateString(s + a, n, o); }
HRESULT WINAPI WindowsSubstring(HS h, UINT32 a, HS *o) { UINT32 l = WindowsGetStringLen(h); return a > l ? E_BOUNDS : WindowsSubstringWithSpecifiedLength(h, a, l - a, o); }

// ---------------- oggetti ----------------
// Un oggetto ha una o piu' facce: ogni faccia e' un puntatore alla sua tabella e porta all'oggetto.
typedef struct { const GUID *id; const void *tab; } Faccia;
typedef struct { const WCHAR *nome; const Faccia *f; int n; } Classe;
struct Ogg; typedef struct { const void *tab; struct Ogg *o; } Lato;
typedef struct Ogg { const Classe *c; LONG refs; Lato l[5]; } Ogg;
#define OGG(p) (((Lato *)(p))->o)
#define ST STDMETHODCALLTYPE
static const GUID id_insp = { 0xAF86E2E0, 0xB12D, 0x4C6A, { 0x9C, 0x5A, 0xD7, 0xAA, 0x65, 0x10, 0x1E, 0x90 } }, id_agile = { 0x94EA2B94, 0xE9CC, 0x49E0, { 0xC0, 0xFF, 0xEE, 0x64, 0xCA, 0x8F, 0x5B, 0x90 } }, id_unk = { 0, 0, 0, { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 } }, id_fab = { 0x35, 0, 0, { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 } };
static HRESULT ST o_qi(void *t, const GUID *i, void **o) {
    Ogg *g = OGG(t); *o = 0; int k = -1; if (!memcmp(i, &id_unk, 16) || !memcmp(i, &id_insp, 16) || !memcmp(i, &id_agile, 16)) k = 0;
    for (int j = 0; j < g->c->n && k < 0; j++) if (!memcmp(i, g->c->f[j].id, 16)) k = j;
    if (k < 0) return E_NOINTERFACE; InterlockedIncrement(&g->refs); *o = &g->l[k]; return S_OK;
}
static ULONG ST o_add(void *t) { return InterlockedIncrement(&OGG(t)->refs); }
static ULONG ST o_rel(void *t) { Ogg *g = OGG(t); ULONG r = InterlockedDecrement(&g->refs); if (!r) xfree(g); return r; }
static HRESULT ST o_iids(void *t, ULONG *n, GUID **o) { const Classe *c = OGG(t)->c; *n = c->n; *o = CoTaskMemAlloc(c->n * sizeof(GUID)); if (!*o) return E_OUTOFMEMORY; for (int i = 0; i < c->n; i++) (*o)[i] = *c->f[i].id; return S_OK; }
static HRESULT ST o_nome(void *t, HS *o) { const WCHAR *n = OGG(t)->c->nome; return WindowsCreateString(n, wcslen(n), o); }
static HRESULT ST o_fid(void *t, int *o) { *o = 0; return S_OK; }
#define BASE o_qi, o_add, o_rel, o_iids, o_nome, o_fid
static void *nuovo(const Classe *c) { Ogg *g = xalloc(sizeof *g); g->c = c; g->refs = 1; for (int i = 0; i < c->n; i++) g->l[i] = (Lato) { c->f[i].tab, g }; return &g->l[0]; }
#define CLASSE(v, n, ...) static const Faccia v##_f[] = { __VA_ARGS__ }; static const Classe v = { n, v##_f, LEN(v##_f) }

// Avvisi di cambiamento: si accettano, ma qui aspetto e colori non cambiano mentre un programma e' aperto.
static HRESULT ST ev_add(void *t, void *f, i64 *k) { static LONG n; *k = InterlockedIncrement(&n); return S_OK; }
static HRESULT ST ev_via(void *t, i64 k) { return S_OK; }

// Windows.UI.ViewManagement.UISettings
typedef struct { BYTE a, r, g, b; } Colore; typedef struct { FLOAT w, h; } Misura;
static HRESULT ST ui_zero(void *t, int *o) { *o = 1; return S_OK; } // HandPreference: destra
static HRESULT ST ui_cur(void *t, Misura *o) { *o = (Misura) { 32, 32 }; return S_OK; } static HRESULT ST ui_barra(void *t, Misura *o) { *o = (Misura) { 17, 17 }; return S_OK; }
static HRESULT ST ui_msg(void *t, UINT32 *o) { *o = 5; return S_OK; } static HRESULT ST ui_si(void *t, BYTE *o) { *o = 1; return S_OK; } static HRESULT ST ui_no(void *t, BYTE *o) { *o = 0; return S_OK; }
static HRESULT ST ui_lamp(void *t, UINT32 *o) { *o = GetCaretBlinkTime(); return S_OK; } static HRESULT ST ui_largh(void *t, UINT32 *o) { *o = 1; return S_OK; } static HRESULT ST ui_dc(void *t, UINT32 *o) { *o = GetDoubleClickTime(); return S_OK; } static HRESULT ST ui_sosta(void *t, UINT32 *o) { *o = 400; return S_OK; }
static Colore daref(COLORREF c) { return (Colore) { 255, (BYTE)c, (BYTE)(c >> 8), (BYTE)(c >> 16) }; }
static HRESULT ST ui_elem(void *t, int e, Colore *o) { static const BYTE k[] = { COLOR_ACTIVECAPTION, COLOR_BACKGROUND, COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_CAPTIONTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_INACTIVECAPTION, COLOR_INACTIVECAPTIONTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT }; *o = daref(GetSysColor(e >= 0 && e < LEN(k) ? k[e] : COLOR_WINDOWTEXT)); return S_OK; }
static HRESULT ST ui_scala(void *t, double *o) { *o = 1; return S_OK; }
static HRESULT ST ui_col(void *t, int e, Colore *o) {
    static const u32 k[] = { 0xFFFFFF, 0x000000, 0x123A66, 0x1C528D, 0x2568B2, 0x2F7FD6, 0x5B9BE0, 0x8DB9EA, 0xC0D8F4 }; if (e < 0 || e >= LEN(k)) return E_INVALIDARG;
    DWORD v = 1, n = 4; RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", L"AppsUseLightTheme", RRF_RT_REG_DWORD, 0, &v, &n); u32 c = k[e < 2 && !v ? !e : e]; *o = (Colore) { 255, c >> 16, c >> 8, c }; return S_OK;
}
static const GUID id_ui1 = { 0x85361600, 0x1c63, 0x4627, { 0xbc, 0xb1, 0x3a, 0x89, 0xe0, 0xbc, 0x9c, 0x55 } }, id_ui2 = { 0xbad82401, 0x2721, 0x44f9, { 0xbb, 0x91, 0x2b, 0xb2, 0x28, 0xbe, 0x44, 0x2f } }, id_ui3 = { 0x03021be4, 0x5254, 0x4781, { 0x81, 0x94, 0x51, 0x68, 0xf7, 0xd0, 0x6d, 0x7b } }, id_ui4 = { 0x52bb3002, 0x919b, 0x4d6b, { 0x9b, 0x78, 0x8d, 0xd6, 0x6f, 0xf4, 0xb9, 0x3b } };
static const void *const ui1[] = { BASE, ui_zero, ui_cur, ui_barra, ui_barra, ui_barra, ui_msg, ui_si, ui_no, ui_lamp, ui_largh, ui_dc, ui_sosta, ui_elem }, *const ui2[] = { BASE, ui_scala, ev_add, ev_via }, *const ui3[] = { BASE, ui_col, ev_add, ev_via }, *const ui4[] = { BASE, ui_no, ev_add, ev_via };
CLASSE(c_ui, L"Windows.UI.ViewManagement.UISettings", { &id_ui1, ui1 }, { &id_ui2, ui2 }, { &id_ui3, ui3 }, { &id_ui4, ui4 });

// Windows.UI.ViewManagement.AccessibilitySettings
static HRESULT ST ac_sch(void *t, HS *o) { return WindowsCreateString(L"High Contrast Black", 19, o); }
static const GUID id_ac = { 0xfe0e8147, 0xc4c0, 0x4562, { 0xb9, 0x62, 0x13, 0x27, 0xb5, 0x2a, 0xd5, 0xb9 } }; static const void *const ac1[] = { BASE, ui_no, ac_sch, ev_add, ev_via }; CLASSE(c_ac, L"Windows.UI.ViewManagement.AccessibilitySettings", { &id_ac, ac1 });

// Windows.System.UserProfile.GlobalizationPreferences: elenchi di una parola sola
typedef struct { Ogg o; int k; } Elenco; enum { E_CAL, E_ORA, E_VAL, E_LIN };
static HRESULT parola(int k, HS *o) { WCHAR b[90]; b[0] = 0; if (k == E_CAL) wcscpy(b, L"GregorianCalendar"); else if (k == E_ORA) wcscpy(b, L"24HourClock"); else if (k == E_VAL) GetLocaleInfoW(LOCALE_USER_DEFAULT, LOCALE_SINTLSYMBOL, b, 90); else GetUserDefaultLocaleName(b, 90); return WindowsCreateString(b, wcslen(b), o); }
static HRESULT ST el_da(void *t, UINT32 i, HS *o) { *o = 0; return i ? E_BOUNDS : parola(((Elenco *)OGG(t))->k, o); } static HRESULT ST el_n(void *t, UINT32 *o) { *o = 1; return S_OK; }
static HRESULT ST el_cerca(void *t, HS v, UINT32 *i, BYTE *e) { HS q; INT32 c = 1; if (!parola(((Elenco *)OGG(t))->k, &q)) { WindowsCompareStringOrdinal(v, q, &c); WindowsDeleteString(q); } *i = 0; *e = !c; return S_OK; }
static HRESULT ST el_molti(void *t, UINT32 i, UINT32 n, HS *o, UINT32 *q) { *q = 0; if (i || !n) return S_OK; *q = 1; return parola(((Elenco *)OGG(t))->k, o); }
static const GUID id_vista = { 0x2f13c006, 0xa03a, 0x5f69, { 0xb0, 0x90, 0x75, 0xa4, 0x3e, 0x33, 0x42, 0x3e } }; static const void *const el1[] = { BASE, el_da, el_n, el_cerca, el_molti }; CLASSE(c_el, L"Windows.Foundation.Collections.IVectorView`1<String>", { &id_vista, el1 });
static HRESULT elenco(int k, void **o) { Elenco *e = xalloc(sizeof *e); e->o.c = &c_el; e->o.refs = 1; e->o.l[0] = (Lato) { el1, &e->o }; e->k = k; *o = &e->o.l[0]; return S_OK; }
static HRESULT ST gp_cal(void *t, void **o) { return elenco(E_CAL, o); } static HRESULT ST gp_ora(void *t, void **o) { return elenco(E_ORA, o); } static HRESULT ST gp_val(void *t, void **o) { return elenco(E_VAL, o); } static HRESULT ST gp_lin(void *t, void **o) { return elenco(E_LIN, o); }
static HRESULT ST gp_paese(void *t, HS *o) { WCHAR b[10] = L"IT"; GetLocaleInfoW(LOCALE_USER_DEFAULT, LOCALE_SISO3166CTRYNAME, b, 10); return WindowsCreateString(b, wcslen(b), o); } static HRESULT ST gp_sett(void *t, int *o) { *o = 1; return S_OK; }
static const GUID id_gp = { 0x01bf4326, 0xed37, 0x4e96, { 0xb0, 0xe9, 0xc1, 0x34, 0x0d, 0x1e, 0xa1, 0x58 } }; static const void *const gp1[] = { BASE, gp_cal, gp_ora, gp_val, gp_lin, gp_paese, gp_sett }; CLASSE(c_gp, L"Windows.System.UserProfile.GlobalizationPreferences", { &id_gp, gp1 });

// Fabbriche: creano l'oggetto senza argomenti.
static HRESULT ST fb_ui(void *t, void **o) { *o = nuovo(&c_ui); return S_OK; } static HRESULT ST fb_ac(void *t, void **o) { *o = nuovo(&c_ac); return S_OK; }
static const void *const fbui[] = { BASE, fb_ui }, *const fbac[] = { BASE, fb_ac }; CLASSE(f_ui, L"Windows.UI.ViewManagement.UISettings", { &id_fab, fbui }); CLASSE(f_ac, L"Windows.UI.ViewManagement.AccessibilitySettings", { &id_fab, fbac });
HRESULT WINAPI RoGetActivationFactory(HS c, const GUID *i, void **o) {
    static const Classe *const k[] = { &f_ui, &f_ac, &c_gp }; if (!o) return E_POINTER; *o = 0; const WCHAR *n = WindowsGetStringRawBuffer(c, 0);
    for (int j = 0; j < LEN(k); j++) if (!wcscmp(n, k[j]->nome)) { void *p = nuovo(k[j]); HRESULT r = o_qi(p, i, o); o_rel(p); return r; }
    LOG("[osu] classe di Windows Runtime non disponibile: %S", n); return ERR_CLASSE;
}
HRESULT WINAPI RoActivateInstance(HS c, void **o) { void *f; *o = 0; HRESULT r = RoGetActivationFactory(c, &id_fab, &f); if (r) return r; r = ((HRESULT(ST **)(void *, void **)) *(void **)f)[6](f, o); o_rel(f); return r; }
HRESULT WINAPI RoInitialize(int k) { return CoInitializeEx(0, k ? COINIT_MULTITHREADED : COINIT_APARTMENTTHREADED); }
void WINAPI RoUninitialize(void) { CoUninitialize(); }
