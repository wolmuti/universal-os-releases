// Stampa: i programmi disegnano su un foglio a 300 punti per pollice come su qualunque stampante di Windows;
// ogni pagina finita entra in un PDF, che il sistema manda alla stampante o salva in Documenti.
#define UNICODE
#include "gui.h"
#include <winspool.h>
#include <commdlg.h>
#include <cderr.h>
#include <dlgs.h>
void *dt_new(const WCHAR *title, int w, int h, DWORD st); void dt_add(void *t, const WCHAR *cls, const WCHAR *tx, DWORD st, DWORD ex, int x, int y, int w, int h, int id); INT_PTR dt_run(void *t, HWND own, DLGPROC p, LPARAM l);
HRESULT WINAPI SHGetFolderPathW(HWND w, int c, HANDLE t, DWORD f, LPWSTR o); void osu_dlgerr(DWORD e);
#define DPI 300

// ---------------- le stampanti: quelle del sistema, poi il PDF ----------------
static WCHAR g_st[17][128]; static int g_nst;
static int stampanti(void) {
    char b[2200]; int n = 0, fd = (int)sys3(S_OPEN, P("/dev/osu-stampa"), 0, 0); if (fd >= 0) { n = (int)sys3(S_READ, fd, P(b), sizeof b - 1); sys1(S_CLOSE, fd); }
    b[MAXI(n, 0)] = 0; int k = 0; for (char *s = b; *s && k < 16;) { char *e = s; while (*e && *e != '\n') e++; int fine = !*e; *e = 0; if (*s) { WCHAR *w = xmalloc((e - s + 1) * 2); MultiByteToWideChar(CP_UTF8, 0, s, -1, w, (int)(e - s + 1)); lstrcpynW(g_st[k++], w, 128); xfree(w); } s = fine ? e : e + 1; }
    lstrcpynW(g_st[k++], T_("Salva in PDF", "Save as PDF"), 128); return g_nst = k;
}
static int quale(const WCHAR *n) { stampanti(); if (!n || !*n) return 0; for (int i = 0; i < g_nst; i++) if (!_wcsicmp(n, g_st[i])) return i; return -1; }
static int qualeA(const char *n) { if (!n) return quale(0); WCHAR *w = A2W(n); int i = quale(w); xfree(w); return i; }

// ---------------- fogli e impostazioni ----------------
static const struct { short id; short w, h; const WCHAR *n; } fogli[] = { { DMPAPER_A4, 2100, 2970, L"A4" }, { DMPAPER_A3, 2970, 4200, L"A3" }, { DMPAPER_A5, 1480, 2100, L"A5" }, { DMPAPER_B5, 1820, 2570, L"B5" }, { DMPAPER_LETTER, 2159, 2794, L"Letter" }, { DMPAPER_LEGAL, 2159, 3556, L"Legal" }, { DMPAPER_EXECUTIVE, 1841, 2667, L"Executive" }, { DMPAPER_ENV_DL, 1100, 2200, L"DL" }, { DMPAPER_ENV_C5, 1620, 2290, L"C5" } };
static int foglio(int id) { for (int i = 0; i < LEN(fogli); i++) if (fogli[i].id == id) return i; return 0; }
static void dm_nuovo(DEVMODEW *m, int i) {
    memset(m, 0, sizeof *m); lstrcpynW(m->dmDeviceName, g_st[MAXI(i, 0)], 32); m->dmSpecVersion = DM_SPECVERSION; m->dmDriverVersion = 1; m->dmSize = sizeof *m;
    m->dmFields = DM_ORIENTATION | DM_PAPERSIZE | DM_PAPERLENGTH | DM_PAPERWIDTH | DM_COPIES | DM_PRINTQUALITY | DM_YRESOLUTION | DM_COLOR | DM_COLLATE | DM_DEFAULTSOURCE;
    m->dmOrientation = DMORIENT_PORTRAIT; m->dmPaperSize = DMPAPER_A4; m->dmPaperWidth = 2100; m->dmPaperLength = 2970; m->dmCopies = 1; m->dmPrintQuality = DPI; m->dmYResolution = DPI; m->dmColor = DMCOLOR_COLOR; m->dmCollate = DMCOLLATE_TRUE; m->dmDefaultSource = DMBIN_AUTO; lstrcpynW(m->dmFormName, L"A4", 32);
}
// Prende da `a` quello che il programma ha indicato. Le due strutture hanno gli stessi campi, spostati.
#define UNISCI(m, a) do { DWORD f = (a)->dmFields; if (f & DM_ORIENTATION) (m)->dmOrientation = (a)->dmOrientation == 2 ? 2 : 1; if (f & DM_COPIES && (a)->dmCopies > 0) (m)->dmCopies = MINI((a)->dmCopies, 99); if (f & DM_COLOR) (m)->dmColor = (a)->dmColor; if (f & DM_COLLATE) (m)->dmCollate = (a)->dmCollate; \
    if (f & DM_PAPERSIZE && (a)->dmPaperSize > 0 && (a)->dmPaperSize < 256) { int k = foglio((a)->dmPaperSize); (m)->dmPaperSize = fogli[k].id; (m)->dmPaperWidth = fogli[k].w; (m)->dmPaperLength = fogli[k].h; } \
    else if (f & DM_PAPERWIDTH && f & DM_PAPERLENGTH && (a)->dmPaperWidth >= 300 && (a)->dmPaperLength >= 300 && (a)->dmPaperWidth <= 4300 && (a)->dmPaperLength <= 6000) { (m)->dmPaperSize = DMPAPER_USER; (m)->dmPaperWidth = (a)->dmPaperWidth; (m)->dmPaperLength = (a)->dmPaperLength; } } while (0)
static void dm_punti(const DEVMODEW *m, int *w, int *h) { *w = m->dmPaperWidth * DPI / 254; *h = m->dmPaperLength * DPI / 254; if (m->dmOrientation == 2) { int t = *w; *w = *h; *h = t; } }
static void dm_ansi(const DEVMODEW *w, DEVMODEA *a) { memset(a, 0, sizeof *a); outA(w->dmDeviceName, (char *)a->dmDeviceName, 32); a->dmSpecVersion = w->dmSpecVersion; a->dmDriverVersion = 1; a->dmSize = sizeof *a; a->dmFields = w->dmFields; a->dmOrientation = w->dmOrientation; a->dmPaperSize = w->dmPaperSize; a->dmPaperLength = w->dmPaperLength; a->dmPaperWidth = w->dmPaperWidth; a->dmCopies = w->dmCopies; a->dmPrintQuality = w->dmPrintQuality; a->dmYResolution = w->dmYResolution; a->dmColor = w->dmColor; a->dmCollate = w->dmCollate; a->dmDefaultSource = w->dmDefaultSource; outA(w->dmFormName, (char *)a->dmFormName, 32); }

// Un numero di stampante diventa un oggetto finto: non serve altro.
#define MANICO(i) ((HANDLE)(UINT_PTR)(0x5A000 + (i) * 4 + 4))
static int manico(HANDLE h) { UINT_PTR i = ((UINT_PTR)h - 0x5A004) / 4; if (!g_nst) stampanti(); return i < (UINT_PTR)g_nst ? (int)i : -1; }
BOOL WINAPI OpenPrinterW(LPWSTR n, LPHANDLE h, LPPRINTER_DEFAULTSW d) { WCHAR b[128]; if (n) { lstrcpynW(b, n, 128); WCHAR *v = wcschr(b, ','); if (v) *v = 0; } int i = quale(n ? b : 0); if (i < 0) FAIL(ERROR_INVALID_PRINTER_NAME, FALSE); *h = MANICO(i); return TRUE; }
BOOL WINAPI OpenPrinterA(LPSTR n, LPHANDLE h, LPPRINTER_DEFAULTSA d) { WCHAR *w = n ? A2W(n) : 0; BOOL r = OpenPrinterW(w, h, 0); xfree(w); return r; }
BOOL WINAPI ClosePrinter(HANDLE h) { return TRUE; }
BOOL WINAPI GetDefaultPrinterW(LPWSTR b, LPDWORD n) { stampanti(); DWORD k = lstrlenW(g_st[0]) + 1; if (!b || *n < k) { *n = k; FAIL(ERROR_INSUFFICIENT_BUFFER, FALSE); } lstrcpyW(b, g_st[0]); *n = k; return TRUE; }
BOOL WINAPI GetDefaultPrinterA(LPSTR b, LPDWORD n) { stampanti(); char *s = W2A(g_st[0]); DWORD k = strlen(s) + 1; BOOL ok = b && *n >= k; if (ok) memcpy(b, s, k); *n = k; xfree(s); if (!ok) SetLastError(ERROR_INSUFFICIENT_BUFFER); return ok; }
BOOL WINAPI SetDefaultPrinterW(LPCWSTR n) { return quale(n) == 0; }

// PRINTER_INFO_n: prima le strutture, poi testi e impostazioni. A e W hanno la stessa forma.
typedef struct { u8 *b; DWORD cap, giu; int a; } Bl;
static void *in_fondo(Bl *z, const void *d, DWORD n) { z->giu += (n + 7) & ~7u; if (z->giu > z->cap) return 0; u8 *q = z->b + z->cap - z->giu; memcpy(q, d, n); return q; }
static LPWSTR testo(Bl *z, const WCHAR *w) { if (!z->a) return in_fondo(z, w, (lstrlenW(w) + 1) * 2); char *s = W2A(w); void *r = in_fondo(z, s, strlen(s) + 1); xfree(s); return r; }
static DWORD misura(DWORD l) { return l == 1 ? sizeof(PRINTER_INFO_1W) : l == 2 ? sizeof(PRINTER_INFO_2W) : l == 4 ? sizeof(PRINTER_INFO_4W) : l == 5 ? sizeof(PRINTER_INFO_5W) : 0; }
static void scheda(Bl *z, void *o, DWORD l, int i) {
    const WCHAR *n = g_st[i]; DWORD at = PRINTER_ATTRIBUTE_LOCAL | (i ? 0 : PRINTER_ATTRIBUTE_DEFAULT);
    LPWSTR nome = testo(z, n), porta = l == 2 || l == 5 ? testo(z, L"OSU:") : 0, vuoto = l == 2 || l == 1 ? testo(z, L"") : 0, dr = l == 2 ? testo(z, L"Universal OS") : 0, pr = l == 2 ? testo(z, L"WinPrint") : 0, tipo = l == 2 ? testo(z, L"RAW") : 0;
    DEVMODEW m; dm_nuovo(&m, i); DEVMODEA ma; if (z->a) dm_ansi(&m, &ma); void *dm = l == 2 ? z->a ? in_fondo(z, &ma, sizeof ma) : in_fondo(z, &m, sizeof m) : 0; if (!o || z->giu > z->cap) return;
    if (l == 1) { PRINTER_INFO_1W *p = o; p->Flags = PRINTER_ENUM_ICON8; p->pDescription = nome; p->pName = nome; p->pComment = vuoto; }
    if (l == 2) { PRINTER_INFO_2W *p = o; memset(p, 0, sizeof *p); p->pPrinterName = nome; p->pPortName = porta; p->pDriverName = dr; p->pShareName = p->pComment = p->pLocation = p->pSepFile = p->pParameters = vuoto; p->pDevMode = dm; p->pPrintProcessor = pr; p->pDatatype = tipo; p->Attributes = at; p->Priority = 1; }
    if (l == 4) { PRINTER_INFO_4W *p = o; p->pPrinterName = nome; p->pServerName = 0; p->Attributes = at; }
    if (l == 5) { PRINTER_INFO_5W *p = o; p->pPrinterName = nome; p->pPortName = porta; p->Attributes = at; p->DeviceNotSelectedTimeout = p->TransmissionRetryTimeout = 45000; }
}
static BOOL elenco(int da, int n, DWORD l, LPBYTE b, DWORD c, LPDWORD k, int a) {
    DWORD m = misura(l); if (!m) FAIL(ERROR_INVALID_LEVEL, FALSE); u8 *tmp = xalloc(65536); Bl z = { tmp, 65536, 0, 0 }; /* come Windows: la misura e' sempre quella dei testi larghi, Acrobat la chiede con A e poi chiama W */ for (int i = 0; i < n; i++) scheda(&z, 0, l, da + i); xfree(tmp);
    DWORD serve = m * n + z.giu; *k = serve; if (!b || c < serve) FAIL(ERROR_INSUFFICIENT_BUFFER, FALSE); z = (Bl) { b, c & ~7u, 0, a }; for (int i = 0; i < n; i++) scheda(&z, b + m * i, l, da + i); return TRUE;
}
static BOOL enum_(DWORD f, DWORD l, LPBYTE b, DWORD c, LPDWORD k, LPDWORD r, int a) { *k = *r = 0; if (!(f & (PRINTER_ENUM_LOCAL | PRINTER_ENUM_DEFAULT | PRINTER_ENUM_NAME))) return TRUE; int n = f & PRINTER_ENUM_LOCAL || !(f & PRINTER_ENUM_DEFAULT) ? stampanti() : (stampanti(), 1); if (!elenco(0, n, l, b, c, k, a)) return FALSE; *r = n; return TRUE; }
BOOL WINAPI EnumPrintersW(DWORD f, LPWSTR n, DWORD l, LPBYTE b, DWORD c, LPDWORD k, LPDWORD r) { return enum_(f, l, b, c, k, r, 0); }
BOOL WINAPI EnumPrintersA(DWORD f, LPSTR n, DWORD l, LPBYTE b, DWORD c, LPDWORD k, LPDWORD r) { return enum_(f, l, b, c, k, r, 1); }
BOOL WINAPI GetPrinterW(HANDLE h, DWORD l, LPBYTE b, DWORD c, LPDWORD k) { int i = manico(h); if (i < 0) FAIL(ERROR_INVALID_HANDLE, FALSE); return elenco(i, 1, l, b, c, k, 0); }
BOOL WINAPI GetPrinterA(HANDLE h, DWORD l, LPBYTE b, DWORD c, LPDWORD k) { int i = manico(h); if (i < 0) FAIL(ERROR_INVALID_HANDLE, FALSE); return elenco(i, 1, l, b, c, k, 1); }
// Il "driver" e' uno solo, il nostro: i programmi ne chiedono il nome e la versione prima di stampare.
static BOOL driver(int i, DWORD l, LPBYTE b, DWORD c, LPDWORD k, int a) {
    static const WORD ms[] = { 0, sizeof(DRIVER_INFO_1W), sizeof(DRIVER_INFO_2W), sizeof(DRIVER_INFO_3W), sizeof(DRIVER_INFO_4W), sizeof(DRIVER_INFO_5W), sizeof(DRIVER_INFO_6W) };
    if (i < 0) FAIL(ERROR_INVALID_HANDLE, FALSE); if (l < 1 || l > 6) FAIL(ERROR_INVALID_LEVEL, FALSE);
    u8 *tmp = xalloc(4096); DRIVER_INFO_6W q; memset(&q, 0, sizeof q);
    for (int g = 0; g < 2; g++) { // prima si misura, poi si scrive
        Bl z = { g ? b : tmp, g ? c & ~7u : 4096, 0, g ? a : 0 }; LPWSTR nome = testo(&z, L"Universal OS"), amb = testo(&z, RVA64 ? L"Windows x64" : L"Windows NT x86"), lib = testo(&z, L"C:\\Windows\\System32\\winspool.drv"), vuoto = testo(&z, L"");
        if (!g) { *k = ms[l] + z.giu; xfree(tmp); if (!b || (c & ~7u) < *k) FAIL(ERROR_INSUFFICIENT_BUFFER, FALSE); continue; }
        q.cVersion = 3; q.pName = nome; q.pEnvironment = amb; q.pDriverPath = q.pDataFile = q.pConfigFile = lib; q.pHelpFile = q.pMonitorName = q.pDefaultDataType = vuoto; q.dwlDriverVersion = 1;
        memset(b, 0, ms[l]); if (l == 1) ((DRIVER_INFO_1W *)b)->pName = nome; else memcpy(b, &q, l == 5 ? sizeof(DRIVER_INFO_2W) : ms[l]);
    }
    return TRUE;
}
BOOL WINAPI GetPrinterDriverW(HANDLE h, LPWSTR e, DWORD l, LPBYTE b, DWORD c, LPDWORD k) { return driver(manico(h), l, b, c, k, 0); }
BOOL WINAPI GetPrinterDriverA(HANDLE h, LPSTR e, DWORD l, LPBYTE b, DWORD c, LPDWORD k) { return driver(manico(h), l, b, c, k, 1); }
// win.ini, sezioni "windows", "devices" e "printerports": il vecchio modo di chiedere le stampanti. -1 = non e' una di queste.
int osu_ini_stampa(const WCHAR *s, const WCHAR *k, const WCHAR *d, WCHAR *o, DWORD n) {
    if (!s || !n) return -1; int w = !_wcsicmp(s, L"windows"), v = !_wcsicmp(s, L"devices"), p = !_wcsicmp(s, L"printerports"); if (!w && !v && !p) return -1; stampanti(); WCHAR t[200];
    if (w) { if (!k || _wcsicmp(k, L"device")) return -1; sfW(t, 200, L"%s,winspool,OSU:", g_st[0]); }
    else if (!k) { DWORD j = 0; for (int i = 0; i < g_nst; i++) { DWORD m = lstrlenW(g_st[i]) + 1; if (j + m + 1 > n) break; memcpy(o + j, g_st[i], m * 2); j += m; } o[j] = 0; return j; }
    else { int i = quale(k); if (i < 0) lstrcpynW(t, d ? d : L"", 200); else lstrcpyW(t, v ? L"winspool,OSU:" : L"winspool,OSU:,15,45"); }
    lstrcpynW(o, t, n); return lstrlenW(o);
}
BOOL WINAPI EnumJobsW(HANDLE h, DWORD a, DWORD n, DWORD l, LPBYTE b, DWORD c, LPDWORD k, LPDWORD r) { *k = *r = 0; return TRUE; }
// I dati grezzi per una stampante precisa non passano: serve il suo programma.
DWORD WINAPI StartDocPrinterA(HANDLE h, DWORD l, LPBYTE d) { FAIL(ERROR_NOT_SUPPORTED, 0); } DWORD WINAPI StartDocPrinterW(HANDLE h, DWORD l, LPBYTE d) { FAIL(ERROR_NOT_SUPPORTED, 0); } BOOL WINAPI EndDocPrinter(HANDLE h) { return FALSE; } BOOL WINAPI StartPagePrinter(HANDLE h) { return FALSE; } BOOL WINAPI EndPagePrinter(HANDLE h) { return FALSE; } BOOL WINAPI WritePrinter(HANDLE h, LPVOID b, DWORD n, LPDWORD k) { return FALSE; }

LONG WINAPI DocumentPropertiesW(HWND w, HANDLE h, LPWSTR n, PDEVMODEW o, PDEVMODEW i, DWORD f) { int k = h ? manico(h) : quale(n); if (k < 0) FAIL(ERROR_INVALID_HANDLE, -1); if (!f) return sizeof(DEVMODEW); DEVMODEW m; dm_nuovo(&m, k); if (f & DM_IN_BUFFER && i) UNISCI(&m, i); if (f & DM_OUT_BUFFER && o) *o = m; return IDOK; }
LONG WINAPI DocumentPropertiesA(HWND w, HANDLE h, LPSTR n, PDEVMODEA o, PDEVMODEA i, DWORD f) { int k = h ? manico(h) : qualeA(n); if (k < 0) FAIL(ERROR_INVALID_HANDLE, -1); if (!f) return sizeof(DEVMODEA); DEVMODEW m; dm_nuovo(&m, k); if (f & DM_IN_BUFFER && i) UNISCI(&m, i); if (f & DM_OUT_BUFFER && o) dm_ansi(&m, o); return IDOK; }
static int capac(WORD c, void *o, int a) {
    int n = LEN(fogli); switch (c) {
    case DC_PAPERS: if (o) for (int i = 0; i < n; i++) ((WORD *)o)[i] = fogli[i].id; return n;
    case DC_PAPERSIZE: if (o) for (int i = 0; i < n; i++) ((POINT *)o)[i] = (POINT) { fogli[i].w, fogli[i].h }; return n;
    case DC_PAPERNAMES: if (o) { memset(o, 0, n * 64 * (a ? 1 : 2)); for (int i = 0; i < n; i++) if (a) outA(fogli[i].n, (char *)o + i * 64, 64); else lstrcpynW((WCHAR *)o + i * 64, fogli[i].n, 64); } return n;
    case DC_BINS: if (o) *(WORD *)o = DMBIN_AUTO; return 1;
    case DC_BINNAMES: if (o) { if (a) memcpy(o, "Auto", 5); else memcpy(o, L"Auto", 10); } return 1;
    case DC_ENUMRESOLUTIONS: if (o) ((LONG *)o)[0] = ((LONG *)o)[1] = DPI; return 1;
    case DC_MINEXTENT: return 300 | 300 << 16; case DC_MAXEXTENT: return 4200 | 5940 << 16; case DC_COPIES: return 99; case DC_COLLATE: case DC_COLORDEVICE: return 1; case DC_ORIENTATION: return 90; case DC_DUPLEX: return 0; case DC_VERSION: return DM_SPECVERSION; case DC_DRIVER: return 1; case DC_SIZE: return a ? sizeof(DEVMODEA) : sizeof(DEVMODEW); case DC_FIELDS: { DEVMODEW m; dm_nuovo(&m, 0); return m.dmFields; } }
    return -1;
}
int WINAPI DeviceCapabilitiesW(LPCWSTR d, LPCWSTR p, WORD c, LPWSTR o, const DEVMODEW *m) { return quale(d) < 0 ? -1 : capac(c, o, 0); }
int WINAPI DeviceCapabilitiesA(LPCSTR d, LPCSTR p, WORD c, LPSTR o, const DEVMODEA *m) { return qualeA(d) < 0 ? -1 : capac(c, o, 1); }

// ---------------- compressione (deflate con i codici fissi) ----------------
typedef struct { u8 *b; u32 n, cap; u32 bit; int nb; } Out;
static void met(Out *o, u32 v, int n) { o->bit |= v << o->nb; o->nb += n; while (o->nb >= 8) { if (o->n == o->cap) { u8 *q = xmalloc(o->cap *= 2); memcpy(q, o->b, o->n); xfree(o->b); o->b = q; } o->b[o->n++] = (u8)o->bit; o->bit >>= 8; o->nb -= 8; } }
static u32 rov(u32 v, int n) { u32 r = 0; while (n--) { r = r << 1 | (v & 1); v >>= 1; } return r; }
static void segno(Out *o, int s) { if (s < 144) met(o, rov(0x30 + s, 8), 8); else if (s < 256) met(o, rov(0x190 + s - 144, 9), 9); else if (s < 280) met(o, rov(s - 256, 7), 7); else met(o, rov(0xC0 + s - 280, 8), 8); }
static const u16 lb[] = { 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258 }, dbs[] = { 1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577 };
static void coppia(Out *o, int l, int d) { int i = 28; while (lb[i] > l) i--; segno(o, 257 + i); int e = i < 8 || i == 28 ? 0 : (i - 4) / 4; if (e) met(o, l - lb[i], e); i = 29; while (dbs[i] > d) i--; met(o, rov(i, 5), 5); e = i < 4 ? 0 : (i - 2) / 2; if (e) met(o, d - dbs[i], e); }
static Out comprimi(const u8 *d, u32 n) {
    Out o = { xmalloc(65536), 0, 65536, 0, 0 }; met(&o, 0x78, 8); met(&o, 0x9C, 8); met(&o, 3, 3); int *t = xmalloc(4 * 65536); for (int i = 0; i < 65536; i++) t[i] = -1;
    u32 i = 0; while (i < n) { int l = 0, dist = 0; if (i + 4 < n) { u32 v; memcpy(&v, d + i, 4); u32 h = v * 2654435761u >> 16; int p = t[h]; t[h] = i; if (p >= 0 && i - p <= 32768) { u32 m = MINI(258, n - i); while (l < (int)m && d[p + l] == d[i + l]) l++; dist = i - p; } }
        if (l >= 4) { coppia(&o, l, dist); i += l; } else segno(&o, d[i++]); }
    xfree(t); segno(&o, 256); met(&o, 0, o.nb ? 8 - o.nb : 0); u32 a = 1, b = 0; for (i = 0; i < n;) { u32 k = MINI(n, i + 3800); for (; i < k; i++) { a += d[i]; b += a; } a %= 65521; b %= 65521; }
    u32 ad = b << 16 | a; met(&o, ad >> 24, 8); met(&o, ad >> 16 & 255, 8); met(&o, ad >> 8 & 255, 8); met(&o, ad & 255, 8); return o;
}

// ---------------- il lavoro di stampa ----------------
typedef struct Lav { int st, w, h, copie, colore; HBITMAP bm; u32 *px; int fd, pag, nog, capg; u32 *dove; u32 pos; char file[1100]; char tit[256]; int salva; ABORTPROC ap; int via; } Lav; // nog: oggetti del PDF gia' scritti
static void scr(Lav *l, const void *d, u32 n) { const u8 *b = d; while (n) { i64 k = sys3(S_WRITE, l->fd, P(b), n); if (k <= 0) { l->via = 1; return; } b += k; n -= (u32)k; l->pos += (u32)k; } }
static void scf(Lav *l, const char *f, ...) { char b[600]; va_list a; va_start(a, f); int n = fmtA(b, sizeof b, f, a); va_end(a); scr(l, b, n); }
static void ogg(Lav *l, int i) { if (i >= l->capg) { int c = MAXI(64, i * 2); u32 *q = xalloc(4 * c); if (l->dove) { memcpy(q, l->dove, 4 * l->capg); xfree(l->dove); } l->dove = q; l->capg = c; } l->dove[i] = l->pos; if (i > l->nog) l->nog = i; scf(l, "%d 0 obj\n", i); }
static Lav *lav(HDC h) { DC_ *d = dcget(h); return d ? d->stm : 0; }

static HDC foglio_dc(int i, const DEVMODEW *m, int info) {
    HDC h = CreateCompatibleDC(0); DC_ *d = dcget(h); Lav *l = xalloc(sizeof *l); l->st = i; l->fd = -1; l->copie = MAXI(1, m->dmCopies); l->colore = m->dmColor != DMCOLOR_MONOCHROME; dm_punti(m, &l->w, &l->h);
    if (!info) { BITMAPINFO bi = { { 40, l->w, -l->h, 1, 32 } }; l->bm = CreateDIBSection(0, &bi, 0, (void **)&l->px, 0, 0); if (!l->bm) { xfree(l); DeleteDC(h); return 0; } for (int k = 0; k < l->w * l->h; k++) l->px[k] = 0xFFFFFFFF; SelectObject(h, l->bm); }
    d->stm = l; return h;
}
// Chiamate da gdi.c: 0 se il nome non e' quello di una stampante.
HDC osu_stampa_dc(const WCHAR *dr, const WCHAR *n, const DEVMODEW *m, int info) { if (!n || !*n) { if (!dr || !*dr || !_wcsicmp(dr, L"DISPLAY") || !_wcsnicmp(dr, L"\\\\.\\", 4) || !_wcsicmp(dr, L"WINSPOOL")) return 0; n = dr; } if (dr && !_wcsicmp(dr, L"DISPLAY")) return 0; int i = quale(n); if (i < 0) return 0; DEVMODEW d; dm_nuovo(&d, i); if (m) UNISCI(&d, m); return foglio_dc(i, &d, info); }
int osu_stampa_caps(HDC h, int i, int *r) {
    Lav *l = lav(h); if (!l) return 0; switch (i) { case HORZRES: case PHYSICALWIDTH: case DESKTOPHORZRES: *r = l->w; return 1; case VERTRES: case PHYSICALHEIGHT: case DESKTOPVERTRES: *r = l->h; return 1; case HORZSIZE: *r = (l->w * 254 + 1500) / 3000; return 1; case VERTSIZE: *r = (l->h * 254 + 1500) / 3000; return 1; case LOGPIXELSX: case LOGPIXELSY: *r = DPI; return 1; case PHYSICALOFFSETX: case PHYSICALOFFSETY: *r = 0; return 1; case TECHNOLOGY: *r = DT_RASPRINTER; return 1; case VREFRESH: *r = 0; return 1; case SCALINGFACTORX: case SCALINGFACTORY: *r = 0; return 1; } return 0;
}
static void chiudi(Lav *l) { if (l->fd >= 0) sys1(S_CLOSE, l->fd); l->fd = -1; xfree(l->dove); l->dove = 0; l->capg = l->nog = l->pag = 0; l->pos = 0; }
void osu_stampa_libera(void *s) { Lav *l = s; if (!l) return; if (l->fd >= 0) { chiudi(l); sys1(87, P(l->file)); } if (l->bm) DeleteObject(l->bm); xfree(l); }
HDC WINAPI ResetDCW(HDC h, const DEVMODEW *m) {
    Lav *l = lav(h); DC_ *d = dcget(h); if (!l || !m) return h; DEVMODEW n; dm_nuovo(&n, l->st); n.dmCopies = l->copie; UNISCI(&n, m); int w, k; dm_punti(&n, &w, &k); l->copie = n.dmCopies; if (w == l->w && k == l->h) return h;
    l->w = w; l->h = k; if (l->bm) { BITMAPINFO bi = { { 40, w, -k, 1, 32 } }; HBITMAP b = CreateDIBSection(0, &bi, 0, (void **)&l->px, 0, 0); if (!b) return 0; for (int i = 0; i < w * k; i++) l->px[i] = 0xFFFFFFFF; SelectObject(h, b); DeleteObject(l->bm); l->bm = b; } return h;
}
static int g_num;
static int comincia(HDC h, const WCHAR *nome, const WCHAR *uscita) {
    Lav *l = lav(h); if (!l || !l->bm || l->fd >= 0) FAIL(ERROR_INVALID_HANDLE, SP_ERROR);
    WCHAR t[120]; lstrcpynW(t, nome && *nome ? nome : T_("Documento", "Document"), 120); for (WCHAR *p = t; *p; p++) if (*p < 32 || wcschr(L"\\/:*?\"<>|", *p)) *p = '-';
    { int k = lstrlenW(t); while (k && (t[k - 1] == ' ' || t[k - 1] == '.')) t[--k] = 0; if (k > 4 && !_wcsicmp(t + k - 4, L".pdf")) t[k - 4] = 0; }
    WideCharToMultiByte(CP_UTF8, 0, t, -1, l->tit, sizeof l->tit, 0, 0); l->salva = l->st == g_nst - 1 || uscita && *uscita && _wcsicmp(uscita, L"OSU:") != 0; l->via = 0;
    WCHAR doc[300] = L""; if (l->salva) SHGetFolderPathW(0, 5, 0, 0, doc);
    if (l->salva) for (int k = 1; k < 1000; k++) {
        WCHAR w[700]; if (uscita && *uscita && _wcsicmp(uscita, L"OSU:")) { lstrcpynW(w, uscita, 700); k = 1000; } else if (k == 1) sfW(w, 700, L"%s\\%s.pdf", doc, t); else sfW(w, 700, L"%s\\%s %d.pdf", doc, t, k);
        char *u = upath(w); lstrcpynA(l->file, u, sizeof l->file); xfree(u); l->fd = (int)sys3(S_OPEN, P(l->file), 0x241 | (k < 1000 ? 0x80 : 0), 0644); if (l->fd != -17) break;
    } else { sfA(l->file, sizeof l->file, "/tmp/osu-stampa-%d-%d.pdf", (int)GetCurrentProcessId(), ++g_num); l->fd = (int)sys3(S_OPEN, P(l->file), 0x241 | 0x80, 0600); }
    if (l->fd < 0) { l->fd = -1; FAIL(ERROR_ACCESS_DENIED, SP_ERROR); }
    l->pos = 0; l->pag = 0; l->nog = 2; scf(l, "%%PDF-1.4\n%%OSU-FOGLI %d\n", DPI); return ++g_num;
}
int WINAPI StartDocW(HDC h, const DOCINFOW *d) { return comincia(h, d ? d->lpszDocName : 0, d ? d->lpszOutput : 0); }
int WINAPI StartDocA(HDC h, const DOCINFOA *d) { WCHAR *a = d && d->lpszDocName ? A2W(d->lpszDocName) : 0, *b = d && d->lpszOutput ? A2W(d->lpszOutput) : 0; int r = comincia(h, a, b); xfree(a); xfree(b); return r; }
int WINAPI StartPage(HDC h) { Lav *l = lav(h); if (!l || l->fd < 0 || !l->px) return SP_ERROR; for (int i = 0; i < l->w * l->h; i++) l->px[i] = 0xFFFFFFFF; return 1; }
int WINAPI EndPage(HDC h) {
    Lav *l = lav(h); if (!l || l->fd < 0 || l->via) return SP_ERROR; if (l->ap && !l->ap(h, 0)) return SP_APPABORT; GdiFlush();
    // Una pagina senza colori occupa un terzo.
    int n = l->w * l->h, col = 0; if (l->colore) for (int i = 0; i < n && !col; i++) { u32 p = l->px[i]; int r = p >> 16 & 255, g = p >> 8 & 255, b = p & 255; col = r != g || g != b; }
    u8 *t = xmalloc(n * (col ? 3 : 1)), *q = t; for (int i = 0; i < n; i++) { u32 p = l->px[i]; u8 r = p >> 16, g = p >> 8, b = p; if (col) { *q++ = r; *q++ = g; *q++ = b; } else *q++ = l->colore ? g : (r * 30 + g * 59 + b * 11) / 100; }
    Out o = comprimi(t, q - t); xfree(t); int k = 3 + l->pag * 3; char c[120]; int pw = l->w * 72 / DPI, ph = l->h * 72 / DPI, cn = sfA(c, sizeof c, "q %d 0 0 %d 0 0 cm /I Do Q", pw, ph);
    ogg(l, k); scf(l, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Resources << /XObject << /I %d 0 R >> >> /Contents %d 0 R >>\nendobj\n", pw, ph, k + 2, k + 1);
    ogg(l, k + 1); scf(l, "<< /Length %d >>\nstream\n%s\nendstream\nendobj\n", cn, c);
    ogg(l, k + 2); scf(l, "<< /Type /XObject /Subtype /Image /Width %d /Height %d /BitsPerComponent 8 /ColorSpace /%s /Filter /FlateDecode /Length %u >>\nstream\n", l->w, l->h, col ? "DeviceRGB" : "DeviceGray", o.n); scr(l, o.b, o.n); scf(l, "\nendstream\nendobj\n");
    xfree(o.b); l->pag++; for (int i = 0; i < n; i++) l->px[i] = 0xFFFFFFFF; return l->via ? SP_OUTOFDISK : 1;
}
static void avviso(const char *d, const char *f, ...) { char b[900]; va_list a; va_start(a, f); int n = fmtA(b, sizeof b, f, a); va_end(a); int fd = (int)sys3(S_OPEN, P(d), 1, 0); if (fd >= 0) { sys3(S_WRITE, fd, P(b), n); sys1(S_CLOSE, fd); } }
int WINAPI AbortDoc(HDC h) { Lav *l = lav(h); if (!l || l->fd < 0) return SP_ERROR; chiudi(l); sys1(87, P(l->file)); return 1; }
int WINAPI EndDoc(HDC h) {
    Lav *l = lav(h); if (!l || l->fd < 0) return SP_ERROR; if (l->via || !l->pag) { int v = l->via; AbortDoc(h); return v ? SP_OUTOFDISK : 1; }
    // Le copie sono le stesse pagine contate piu' volte; in un PDF salvato basta una.
    int cp = l->salva ? 1 : l->copie, base = 3 + l->pag * 3, tot = l->pag * cp;
    for (int i = l->pag; i < tot; i++) { int k = 3 + i % l->pag * 3; ogg(l, base + i - l->pag); scf(l, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Resources << /XObject << /I %d 0 R >> >> /Contents %d 0 R >>\nendobj\n", l->w * 72 / DPI, l->h * 72 / DPI, k + 2, k + 1); }
    ogg(l, 1); scf(l, "<< /Type /Catalog /Pages 2 0 R >>\nendobj\n"); ogg(l, 2); scf(l, "<< /Type /Pages /Count %d /Kids [ ", tot); for (int i = 0; i < tot; i++) scf(l, "%d 0 R ", i < l->pag ? 3 + i * 3 : base + i - l->pag); scf(l, "] >>\nendobj\n");
    u32 x = l->pos; scf(l, "xref\n0 %d\n0000000000 65535 f \n", l->nog + 1); for (int i = 1; i <= l->nog; i++) scf(l, "%010u 00000 n \n", l->dove[i]); scf(l, "trailer\n<< /Size %d /Root 1 0 R >>\n%%OSU-COPIE %d\nstartxref\n%u\n%%%%EOF\n", l->nog + 1, cp, x);
    int v = l->via; char f[1100]; memcpy(f, l->file, sizeof f); chiudi(l); if (v) { sys1(87, P(f)); return SP_OUTOFDISK; }
    if (l->salva) { const char *q = strrchr(f, '/'); avviso("/dev/avviso", osu_en() ? "Saved as PDF: %s" : "Salvato in PDF: %s", q ? q + 1 : f); } else avviso("/dev/osu-stampa", "%d\t%s\t%s", l->st, f, l->tit);
    return 1;
}
int WINAPI SetAbortProc(HDC h, ABORTPROC p) { Lav *l = lav(h); if (l) l->ap = p; return 1; }
int WINAPI Escape(HDC h, int e, int n, LPCSTR i, LPVOID o) { Lav *l = lav(h); if (!l) return 0; switch (e) { case QUERYESCSUPPORT: { int q = i ? *(const WORD *)i : 0; return q == NEWFRAME || q == ABORTDOC || q == ENDDOC || q == STARTDOC || q == GETPHYSPAGESIZE || q == GETPRINTINGOFFSET; } case STARTDOC: { char t[200]; int k = MINI(MAXI(n, 0), 199); if (i) memcpy(t, i, k); t[k] = 0; DOCINFOA d = { sizeof d, t }; return StartDocA(h, &d); } case NEWFRAME: return EndPage(h); case ENDDOC: return EndDoc(h); case ABORTDOC: return AbortDoc(h); case GETPHYSPAGESIZE: if (o) *(POINT *)o = (POINT) { l->w, l->h }; return 1; case GETPRINTINGOFFSET: if (o) *(POINT *)o = (POINT) { 0, 0 }; return 1; } return 0; }
int WINAPI ExtEscape(HDC h, int e, int n, LPCSTR i, int m, LPSTR o) { return Escape(h, e, n, i, o); }

// ---------------- finestre: Stampa e Imposta pagina ----------------
typedef struct { DEVMODEW m; int st, da, a, min, max, intervallo, niente, pagina, copie; RECT marg; const WCHAR *ok; } Fin;
enum { F_ST = 10, F_TUTTE, F_DA_A, F_DA, F_A, F_COPIE, F_FOGLIO, F_VERT, F_ORIZ, F_M0 = 30 };
static INT_PTR CALLBACK finproc(HWND h, UINT m, WPARAM a, LPARAM l) {
    Fin *f = (void *)GetWindowLongPtrW(h, DWLP_USER);
    if (m == WM_INITDIALOG) {
        f = (void *)l; SetWindowLongPtrW(h, DWLP_USER, l); if (!f->pagina) { for (int i = 0; i < g_nst; i++) SendDlgItemMessageW(h, F_ST, CB_ADDSTRING, 0, (LPARAM)g_st[i]); SendDlgItemMessageW(h, F_ST, CB_SETCURSEL, f->st, 0); CheckRadioButton(h, F_TUTTE, F_DA_A, f->intervallo ? F_DA_A : F_TUTTE); if (f->da > 0) SetDlgItemInt(h, F_DA, f->da, FALSE); if (f->a > 0) SetDlgItemInt(h, F_A, f->a, FALSE); SetDlgItemInt(h, F_COPIE, f->copie, FALSE); if (f->niente) for (int i = F_DA_A; i <= F_A; i++) EnableWindow(GetDlgItem(h, i), FALSE); }
        else for (int i = 0; i < 4; i++) SetDlgItemInt(h, F_M0 + i, ((LONG *)&f->marg)[i], FALSE);
        for (int i = 0; i < LEN(fogli); i++) SendDlgItemMessageW(h, F_FOGLIO, CB_ADDSTRING, 0, (LPARAM)fogli[i].n); SendDlgItemMessageW(h, F_FOGLIO, CB_SETCURSEL, foglio(f->m.dmPaperSize), 0); CheckRadioButton(h, F_VERT, F_ORIZ, f->m.dmOrientation == 2 ? F_ORIZ : F_VERT); return TRUE;
    }
    if (m != WM_COMMAND || !f) return FALSE; int id = LOWORD(a); if ((id == F_DA || id == F_A) && HIWORD(a) == EN_SETFOCUS) CheckRadioButton(h, F_TUTTE, F_DA_A, F_DA_A); if (id == IDCANCEL) EndDialog(h, 0); if (id != IDOK) return TRUE;
    int k = (int)SendDlgItemMessageW(h, F_FOGLIO, CB_GETCURSEL, 0, 0); k = MAXI(k, 0); f->m.dmPaperSize = fogli[k].id; f->m.dmPaperWidth = fogli[k].w; f->m.dmPaperLength = fogli[k].h; lstrcpynW(f->m.dmFormName, fogli[k].n, 32); f->m.dmOrientation = IsDlgButtonChecked(h, F_ORIZ) ? 2 : 1;
    if (f->pagina) for (int i = 0; i < 4; i++) ((LONG *)&f->marg)[i] = GetDlgItemInt(h, F_M0 + i, 0, FALSE);
    else { f->st = MAXI((int)SendDlgItemMessageW(h, F_ST, CB_GETCURSEL, 0, 0), 0); lstrcpynW(f->m.dmDeviceName, g_st[f->st], 32); f->copie = MINI(99, MAXI(1, (int)GetDlgItemInt(h, F_COPIE, 0, FALSE))); f->intervallo = IsDlgButtonChecked(h, F_DA_A) == BST_CHECKED; if (f->intervallo) { f->da = GetDlgItemInt(h, F_DA, 0, FALSE); f->a = GetDlgItemInt(h, F_A, 0, FALSE); if (f->da < 1) f->da = 1; if (f->a < f->da) f->a = f->da; } }
    EndDialog(h, 1); return TRUE;
}
static int finestra(Fin *f, HWND own) {
    int H = f->pagina ? 104 : 128, y = 7; void *t = dt_new(f->pagina ? T_("Imposta pagina", "Page setup") : T_("Stampa", "Print"), 236, H, WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_CENTER | WS_VISIBLE);
    #define ST(x, y, w, s) dt_add(t, L"Static", s, 0, 0, x, y, w, 9, -1)
    #define NUM(x, y, id) dt_add(t, L"Edit", L"", WS_TABSTOP | WS_BORDER | ES_NUMBER, 0, x, y, 28, 13, id)
    if (!f->pagina) { ST(7, y + 2, 52, T_("Stampante:", "Printer:")); dt_add(t, L"ComboBox", L"", WS_TABSTOP | CBS_DROPDOWNLIST | WS_VSCROLL, 0, 62, y, 167, 90, F_ST); y += 20; dt_add(t, L"Button", T_("Tutte le pagine", "All pages"), WS_TABSTOP | WS_GROUP | BS_AUTORADIOBUTTON, 0, 62, y, 90, 11, F_TUTTE); y += 14; dt_add(t, L"Button", T_("Da", "From"), BS_AUTORADIOBUTTON, 0, 62, y, 30, 11, F_DA_A); NUM(94, y - 1, F_DA); ST(127, y + 1, 10, T_("a", "to")); NUM(139, y - 1, F_A); y += 18; ST(7, y + 2, 52, T_("Copie:", "Copies:")); NUM(62, y, F_COPIE); y += 20; }
    ST(7, y + 2, 52, T_("Foglio:", "Paper:")); dt_add(t, L"ComboBox", L"", WS_TABSTOP | WS_GROUP | CBS_DROPDOWNLIST | WS_VSCROLL, 0, 62, y, 60, 90, F_FOGLIO); dt_add(t, L"Button", T_("Verticale", "Portrait"), WS_TABSTOP | WS_GROUP | BS_AUTORADIOBUTTON, 0, 128, y + 1, 48, 11, F_VERT); dt_add(t, L"Button", T_("Orizzontale", "Landscape"), BS_AUTORADIOBUTTON, 0, 176, y + 1, 56, 11, F_ORIZ); y += 22;
    if (f->pagina) { ST(7, y, 200, T_("Margini in millimetri", "Margins in millimetres")); y += 13; const WCHAR *n[] = { T_("Sinistro", "Left"), T_("Alto", "Top"), T_("Destro", "Right"), T_("Basso", "Bottom") }; for (int i = 0; i < 4; i++) { ST(7 + i * 57, y, 50, n[i]); NUM(7 + i * 57, y + 10, F_M0 + i); } }
    dt_add(t, L"Button", f->pagina ? L"OK" : T_("Stampa", "Print"), WS_TABSTOP | WS_GROUP | BS_DEFPUSHBUTTON, 0, 124, H - 21, 50, 14, IDOK); dt_add(t, L"Button", T_("Annulla", "Cancel"), WS_TABSTOP, 0, 179, H - 21, 50, 14, IDCANCEL); return dt_run(t, own, finproc, (LPARAM)f) == 1;
}
// Le memorie con le scelte passano dal programma alla finestra e tornano; `a`: testi ANSI.
static int leggi_dm(HGLOBAL g, DEVMODEW *m, int a) { stampanti(); dm_nuovo(m, 0); void *p = g ? GlobalLock(g) : 0; int st = 0; if (p) { WCHAR n[33]; if (a) { DEVMODEA *d = p; MultiByteToWideChar(0, 0, (char *)d->dmDeviceName, -1, n, 32); UNISCI(m, d); } else { DEVMODEW *d = p; lstrcpynW(n, d->dmDeviceName, 32); UNISCI(m, d); } for (int i = 0; i < g_nst; i++) { WCHAR c[33]; lstrcpynW(c, g_st[i], 32); if (!_wcsicmp(c, n)) st = i; } GlobalUnlock(g); } lstrcpynW(m->dmDeviceName, g_st[st], 32); return st; }
static void rendi(HGLOBAL *gm, HGLOBAL *gn, const DEVMODEW *m, int st, int a) {
    if (gm) { DEVMODEA ma; if (a) dm_ansi(m, &ma); u32 n = a ? sizeof ma : sizeof *m; HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, n); memcpy(GlobalLock(g), a ? (void *)&ma : (void *)m, n); GlobalUnlock(g); if (*gm) GlobalFree(*gm); *gm = g; }
    if (gn) { const WCHAR *s[3] = { L"winspool", g_st[st], L"OSU:" }; HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 600); DEVNAMES *d = GlobalLock(g); int k = sizeof *d / (a ? 1 : 2); WORD o[3]; for (int i = 0; i < 3; i++) { o[i] = k; if (a) k += outA(s[i], (char *)d + k, 200), k = k + 1; else { lstrcpyW((WCHAR *)d + k, s[i]); k += lstrlenW(s[i]) + 1; } } d->wDriverOffset = o[0]; d->wDeviceOffset = o[1]; d->wOutputOffset = o[2]; d->wDefault = !st; GlobalUnlock(g); if (*gn) GlobalFree(*gn); *gn = g; }
}
static BOOL stampa_dlg(LPPRINTDLGW p, int a) {
    osu_dlgerr(0); Fin f; memset(&f, 0, sizeof f); f.st = leggi_dm(p->hDevMode, &f.m, a); f.copie = p->hDevMode && f.m.dmCopies > 1 ? f.m.dmCopies : MAXI(1, p->nCopies); f.da = p->nFromPage == 0xFFFF ? 0 : p->nFromPage; f.a = p->nToPage == 0xFFFF ? 0 : p->nToPage; f.intervallo = !!(p->Flags & PD_PAGENUMS); f.niente = !!(p->Flags & PD_NOPAGENUMS);
    if (!(p->Flags & PD_RETURNDEFAULT)) { if (!finestra(&f, p->hwndOwner)) return FALSE; p->Flags &= ~(PD_PAGENUMS | PD_SELECTION | PD_PRINTTOFILE | PD_COLLATE); if (f.intervallo) { p->Flags |= PD_PAGENUMS; p->nFromPage = p->nMaxPage ? MAXI(p->nMinPage, MINI(f.da, p->nMaxPage)) : f.da; p->nToPage = p->nMaxPage ? MAXI(p->nFromPage, MINI(f.a, p->nMaxPage)) : f.a; } }
    if (p->Flags & (PD_USEDEVMODECOPIES)) { f.m.dmCopies = f.copie; p->nCopies = 1; } else { f.m.dmCopies = 1; p->nCopies = f.copie; } rendi(&p->hDevMode, &p->hDevNames, &f.m, f.st, a);
    if (p->Flags & (PD_RETURNDC | PD_RETURNIC)) p->hDC = foglio_dc(f.st, &f.m, !(p->Flags & PD_RETURNDC)); return TRUE;
}
BOOL WINAPI PrintDlgW(LPPRINTDLGW p) { return stampa_dlg(p, 0); } BOOL WINAPI PrintDlgA(LPPRINTDLGA p) { return stampa_dlg((void *)p, 1); }
typedef struct { DWORD n; HWND own; HGLOBAL dm, dn; HDC dc; DWORD fl, fl2, ex, nr, nmr; struct { DWORD da, a; } *r; DWORD min, max, copie; HINSTANCE in; LPCWSTR tpl; void *cb; DWORD npp; void *pp; DWORD start, esito; } Pdx;
static HRESULT stampa_ex(Pdx *x, int a) { PRINTDLGW p; memset(&p, 0, sizeof p); p.lStructSize = sizeof p; p.hwndOwner = x->own; p.hDevMode = x->dm; p.hDevNames = x->dn; p.Flags = x->fl; p.nMinPage = MINI(x->min, 65535); p.nMaxPage = MINI(x->max, 65535); p.nCopies = MAXI(1, x->copie); if (x->r && x->nr) { p.nFromPage = x->r[0].da; p.nToPage = x->r[0].a; } if (!x->r || !x->nmr) p.Flags |= PD_NOPAGENUMS; BOOL ok = stampa_dlg(&p, a); x->esito = ok ? PD_RESULT_PRINT : PD_RESULT_CANCEL; if (!ok) return S_OK; x->dm = p.hDevMode; x->dn = p.hDevNames; x->dc = p.hDC; x->copie = p.nCopies; x->fl = p.Flags; x->nr = 0; if (p.Flags & PD_PAGENUMS && x->r && x->nmr) { x->nr = 1; x->r[0].da = p.nFromPage; x->r[0].a = p.nToPage; } return S_OK; }
HRESULT WINAPI PrintDlgExW(void *p) { return stampa_ex(p, 0); } HRESULT WINAPI PrintDlgExA(void *p) { return stampa_ex(p, 1); }
static BOOL pagina_dlg(LPPAGESETUPDLGW p, int a) {
    osu_dlgerr(0); Fin f; memset(&f, 0, sizeof f); f.pagina = 1; f.st = leggi_dm(p->hDevMode, &f.m, a); int mm = !!(p->Flags & PSD_INHUNDREDTHSOFMILLIMETERS), u = mm ? 100 : 0; LONG *r = (LONG *)&p->rtMargin, *q = (LONG *)&f.marg; for (int i = 0; i < 4; i++) q[i] = p->Flags & PSD_MARGINS ? (mm ? (r[i] + 50) / 100 : (r[i] * 254 + 5000) / 10000) : 20;
    if (!(p->Flags & PSD_RETURNDEFAULT) && !finestra(&f, p->hwndOwner)) return FALSE; for (int i = 0; i < 4; i++) r[i] = mm ? q[i] * u : (q[i] * 10000 + 127) / 254; int w = f.m.dmPaperWidth, h = f.m.dmPaperLength; if (f.m.dmOrientation == 2) { int t = w; w = h; h = t; } p->ptPaperSize.x = mm ? w * 10 : (w * 1000 + 127) / 254; p->ptPaperSize.y = mm ? h * 10 : (h * 1000 + 127) / 254; rendi(&p->hDevMode, &p->hDevNames, &f.m, f.st, a); return TRUE;
}
BOOL WINAPI PageSetupDlgW(LPPAGESETUPDLGW p) { return pagina_dlg(p, 0); } BOOL WINAPI PageSetupDlgA(LPPAGESETUPDLGA p) { return pagina_dlg((void *)p, 1); }
