// Finestre dentro la finestra (MDI), porte di completamento e le funzioni che rispondono "non c'e'"
// come su un Windows senza quella periferica o quel servizio.
#include "gui.h"
#include <objidl.h>
#include <shellapi.h>
#include <shtypes.h>
LPVOID WINAPI CoTaskMemAlloc(SIZE_T);
#include <winspool.h>

// ---------------- MDI ----------------
typedef struct { HWND act; HMENU wm; UINT first, next; } Mdi;
void reg_sys(const WCHAR *n, WNDPROC p, int st, int cb, int cur); // user.c
static int figlio(HWND h) { return h && GetWindowLongW(h, GWL_EXSTYLE) & WS_EX_MDICHILD; }
int mdi_bottone(Wnd *w, int x, int y) { int i = w->r.right - w->r.left - 6 - x; if (i < 0 || y < MDI_B || y >= MDI_T) return 0; i /= 22; return i == 0 ? HTCLOSE : i == 1 && w->st & WS_MAXIMIZEBOX ? HTMAXBUTTON : 0; }
static void segno(HDC h, int k, int x, int y) { // 0 chiudi, 1 ingrandisci, 2 ripristina; quadrato di 9
    HPEN p = CreatePen(PS_SOLID, 1, 0x5A4A3A), o = SelectObject(h, p); HBRUSH b = SelectObject(h, GetStockObject(NULL_BRUSH));
    if (!k) { MoveToEx(h, x, y, 0); LineTo(h, x + 9, y + 9); MoveToEx(h, x + 1, y, 0); LineTo(h, x + 9, y + 8); MoveToEx(h, x + 8, y, 0); LineTo(h, x - 1, y + 9); MoveToEx(h, x + 7, y, 0); LineTo(h, x - 1, y + 8); }
    else if (k == 1) Rectangle(h, x, y, x + 9, y + 9); else { Rectangle(h, x, y + 2, x + 7, y + 9); MoveToEx(h, x + 2, y + 2, 0); LineTo(h, x + 2, y); LineTo(h, x + 8, y); LineTo(h, x + 8, y + 6); LineTo(h, x + 6, y + 6); }
    SelectObject(h, b); DeleteObject(SelectObject(h, o));
}
void mdi_bottoni(Wnd *w) { HDC h = GetWindowDC(w->h); int W = w->r.right - w->r.left; if (w->st & WS_CHILD) { segno(h, 0, W - 6 - 15, 8); if (w->st & WS_MAXIMIZEBOX) segno(h, 1, W - 6 - 37, 8); } else { RECT o; nc_size(w->st, w->ex & ~(WS_EX_CLIENTEDGE | WS_EX_STATICEDGE), 0, 1, &o); segno(h, 0, W - 4 - 16, o.top + 8); segno(h, 2, W - 4 - 40, o.top + 8); } ReleaseDC(w->h, h); }
HWND mdi_ingrandita(Wnd *f) { for (Wnd *k = f->kid; k; k = k->next) if (k->c && !wcscmp(k->c->name, L"MDIClient")) { HWND a = (HWND)SendMessageW(k->h, WM_MDIGETACTIVE, 0, 0); return a && IsZoomed(a) ? a : 0; } return 0; }
void mdi_trascina(Wnd *w, int ht) { // sposta o ridimensiona un documento seguendo il mouse
    HWND h = w->h; RECT r0 = w->r; POINT p0, p; GetCursorPos(&p0); MSG m; SendMessageW(h, WM_ENTERSIZEMOVE, 0, 0); SetCapture(h);
    while (GetCapture() == h && GetMessageW(&m, 0, 0, 0)) {
        if (m.message == WM_LBUTTONUP || (m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE)) break; if (m.message != WM_MOUSEMOVE) { TranslateMessage(&m); DispatchMessageW(&m); if (!IsWindow(h)) return; continue; }
        GetCursorPos(&p); int dx = p.x - p0.x, dy = p.y - p0.y; RECT r = r0; if (ht == HTCAPTION) { OffsetRect(&r, dx, dy); if (r.top < 0) OffsetRect(&r, 0, -r.top); }
        if (ht == HTLEFT || ht == HTTOPLEFT || ht == HTBOTTOMLEFT) r.left = MINI(r.left + dx, r.right - 120); if (ht == HTRIGHT || ht == HTTOPRIGHT || ht == HTBOTTOMRIGHT) r.right = MAXI(r.right + dx, r.left + 120);
        if (ht == HTTOP || ht == HTTOPLEFT || ht == HTTOPRIGHT) r.top = MINI(MAXI(0, r.top + dy), r.bottom - 60); if (ht == HTBOTTOM || ht == HTBOTTOMLEFT || ht == HTBOTTOMRIGHT) r.bottom = MAXI(r.bottom + dy, r.top + 60);
        SetWindowPos(h, 0, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); UpdateWindow(h);
    }
    if (GetCapture() == h) ReleaseCapture(); SendMessageW(h, WM_EXITSIZEMOVE, 0, 0);
}
static void titolo(HWND cl) { // "Programma - [Documento]" quando il documento e' ingrandito
    HWND f = GetParent(cl); Wnd *w = wget(f), *c = wget(cl); if (!w || !c) return; Mdi *m = c->data; WCHAR b[600], t[300]; const WCHAR *base = GetPropW(f, L"osu.mdi"); if (!base) return;
    if (m->act && IsZoomed(m->act) && GetWindowTextW(m->act, t, 300)) sfW(b, 600, L"%s - [%s]", base, t); else lstrcpynW(b, base, 600); DefWindowProcW(f, WM_SETTEXT, 0, (LPARAM)b); if (w->menu) DrawMenuBar(f);
}
static void attiva(HWND cl, HWND n) {
    Wnd *c = wget(cl); if (!c) return; Mdi *m = c->data; HWND o = m->act; if (o == n) { if (n && GetFocus() != n && !IsChild(n, GetFocus())) SetFocus(n); return; }
    int big = o && IsZoomed(o); m->act = n; if (o && IsWindow(o)) { SendMessageW(o, WM_NCACTIVATE, FALSE, 0); SendMessageW(o, WM_MDIACTIVATE, (WPARAM)o, (LPARAM)n); }
    if (n) { if (big && !IsZoomed(n)) ShowWindow(n, SW_SHOWMAXIMIZED); BringWindowToTop(n); if (o && IsWindow(o) && big && o != n) ShowWindow(o, SW_SHOWNORMAL), SetWindowPos(n, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); SendMessageW(n, WM_NCACTIVATE, TRUE, 0); SendMessageW(n, WM_MDIACTIVATE, (WPARAM)o, (LPARAM)n); SetFocus(n); }
    titolo(cl);
}
static HWND vicino(HWND cl, HWND h, int prev) { // il figlio visibile successivo, in tondo
    HWND k = h; for (int i = 0; i < 500; i++) { k = GetWindow(k, prev ? GW_HWNDPREV : GW_HWNDNEXT); if (!k) k = GetWindow(GetWindow(cl, GW_CHILD), prev ? GW_HWNDLAST : GW_HWNDFIRST); if (k == h || !k) return 0; if (figlio(k) && IsWindowVisible(k) && IsWindowEnabled(k)) return k; } return 0;
}
static void disponi(HWND cl, UINT msg, WPARAM how) {
    HWND l[256]; int n = 0; RECT r; GetClientRect(cl, &r); for (HWND k = GetWindow(cl, GW_CHILD); k && n < 256; k = GetWindow(k, GW_HWNDNEXT)) if (figlio(k) && IsWindowVisible(k)) { if (IsZoomed(k)) ShowWindow(k, SW_SHOWNORMAL); l[n++] = k; } if (!n) return;
    if (msg == WM_MDICASCADE) { for (int i = 0; i < n; i++) SetWindowPos(l[n - 1 - i], HWND_TOP, (i % 8) * 24, (i % 8) * 24, r.right * 3 / 4, r.bottom * 3 / 4, SWP_NOACTIVATE); return; }
    int col = 1; if (!(how & MDITILE_HORIZONTAL)) { if (n < 4) col = n; else while (col * col < n) col++; } else if (n > 3) while (col * col < n) col++; int k = 0; for (int c = 0; c < col; c++) { int left = n / col + (c >= col - n % col), x0 = r.right * c / col, x1 = r.right * (c + 1) / col; for (int i = 0; i < left; i++, k++) SetWindowPos(l[k], 0, x0, r.bottom * i / left, x1 - x0, r.bottom * (i + 1) / left - r.bottom * i / left, SWP_NOZORDER | SWP_NOACTIVATE); }
}
static LRESULT CALLBACK mdiclient(HWND h, UINT m, WPARAM a, LPARAM l) {
    Wnd *w = wget(h); if (!w) return 0; Mdi *d = w->data;
    switch (m) {
    case WM_NCCREATE: { d = w->data = xalloc(sizeof *d); CLIENTCREATESTRUCT *c = ((CREATESTRUCTW *)l)->lpCreateParams; if (c) { d->wm = c->hWindowMenu; d->first = d->next = c->idFirstChild; } HWND f = GetParent(h); WCHAR t[300]; GetWindowTextW(f, t, 300); SetPropW(f, L"osu.mdi", wdup(t)); break; }
    case WM_NCDESTROY: xfree(d); w->data = 0; break;
    case WM_ERASEBKGND: { RECT r; GetClientRect(h, &r); FillRect((HDC)a, &r, GetSysColorBrush(COLOR_APPWORKSPACE)); return 1; }
    case WM_MDICREATE: { MDICREATESTRUCTW *c = (void *)l; RECT r; GetClientRect(h, &r); int X = c->x, Y = c->y, W = c->cx, H = c->cy, k = (int)(d->next - d->first) % 8; if (X == CW_USEDEFAULT || X == 0x8000) X = k * 24; if (Y == CW_USEDEFAULT || Y == 0x8000) Y = k * 24; if (W == CW_USEDEFAULT || W == 0x8000 || !W) W = r.right * 3 / 4; if (H == CW_USEDEFAULT || H == 0x8000 || !H) H = r.bottom * 3 / 4;
        int big = (d->act && IsZoomed(d->act)) || c->style & WS_MAXIMIZE; HWND n = CreateWindowExW(WS_EX_MDICHILD, c->szClass, c->szTitle, (c->style & ~WS_MAXIMIZE) | WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX, X, Y, W, H, h, (HMENU)(UINT_PTR)d->next, c->hOwner, c);
        if (!n) return 0; d->next++; if (big) ShowWindow(n, SW_SHOWMAXIMIZED); else if (c->style & WS_VISIBLE || !(c->style & WS_VISIBLE)) ShowWindow(n, SW_SHOWNORMAL); attiva(h, n); return (LRESULT)n; }
    case WM_MDIACTIVATE: if (figlio((HWND)a)) attiva(h, (HWND)a); return 0;
    case WM_MDIGETACTIVE: if (l) *(BOOL *)l = d->act && IsZoomed(d->act); return (LRESULT)d->act;
    case WM_MDIDESTROY: { HWND k = (HWND)a; if (!IsWindow(k)) return 0; if (d->act == k) { HWND n = vicino(h, k, 0); int big = IsZoomed(k); attiva(h, n); if (n && big) ShowWindow(n, SW_SHOWMAXIMIZED); } DestroyWindow(k); titolo(h); return 0; }
    case WM_MDIMAXIMIZE: ShowWindow((HWND)a, SW_SHOWMAXIMIZED); titolo(h); return 0; case WM_MDIRESTORE: ShowWindow((HWND)a, SW_SHOWNORMAL); titolo(h); return 0;
    case WM_MDINEXT: { HWND n = vicino(h, a ? (HWND)a : d->act, l != 0); if (n) attiva(h, n); return 0; }
    case WM_MDITILE: case WM_MDICASCADE: disponi(h, m, a); titolo(h); return TRUE; case WM_MDIICONARRANGE: return 0;
    case WM_MDISETMENU: { HWND f = GetParent(h); HMENU o = GetMenu(f); if (a) SetMenu(f, (HMENU)a); if (l) d->wm = (HMENU)l; return (LRESULT)o; } case WM_MDIREFRESHMENU: return (LRESULT)GetMenu(GetParent(h));
    case WM_SETFOCUS: if (d->act) SetFocus(d->act); return 0;
    case WM_SIZE: if (d->act && IsZoomed(d->act)) { RECT r; GetClientRect(h, &r); SetWindowPos(d->act, 0, -MDI_B, -MDI_T, r.right + 2 * MDI_B, r.bottom + MDI_T + MDI_B, SWP_NOZORDER | SWP_NOACTIVATE); } return 0;
    case WM_PARENTNOTIFY: if (LOWORD(a) == WM_LBUTTONDOWN || LOWORD(a) == WM_RBUTTONDOWN) { POINT p = { (short)LOWORD(l), (short)HIWORD(l) }; HWND k = ChildWindowFromPointEx(h, p, CWP_SKIPINVISIBLE); if (figlio(k)) attiva(h, k); } return 0;
    }
    return DefWindowProcW(h, m, a, l);
}
void mdi_init(void) { reg_sys(L"MDIClient", mdiclient, 0, 0, 32512); }
LRESULT WINAPI DefFrameProcW(HWND f, HWND c, UINT m, WPARAM a, LPARAM l) {
    if (c) switch (m) {
    case WM_NCACTIVATE: { HWND k = (HWND)SendMessageW(c, WM_MDIGETACTIVE, 0, 0); if (k) SendMessageW(k, WM_NCACTIVATE, a, 0); break; }
    case WM_SETTEXT: { WCHAR *o = GetPropW(f, L"osu.mdi"); SetPropW(f, L"osu.mdi", wdup(l ? (WCHAR *)l : L"")); xfree(o); titolo(c); return 1; }
    case WM_SETFOCUS: SetFocus(c); return 0; case WM_SIZE: MoveWindow(c, 0, 0, LOWORD(l), HIWORD(l), TRUE); return 0;
    case WM_COMMAND: { Wnd *w = wget(c); Mdi *d = w ? w->data : 0; UINT id = LOWORD(a); HWND k = (HWND)SendMessageW(c, WM_MDIGETACTIVE, 0, 0); if (id >= 0xF000 && k) return SendMessageW(k, WM_SYSCOMMAND, a, l); if (d && id >= d->first && id < d->next) { HWND n = GetDlgItem(c, id); if (n) attiva(c, n); return 0; } break; }
    }
    return DefWindowProcW(f, m, a, l);
}
LRESULT WINAPI DefFrameProcA(HWND f, HWND c, UINT m, WPARAM a, LPARAM l) { if (m == WM_SETTEXT && l) { WCHAR *w = A2W((char *)l); LRESULT r = DefFrameProcW(f, c, m, a, (LPARAM)w); xfree(w); return r; } if (c && (m == WM_NCACTIVATE || m == WM_SETFOCUS || m == WM_SIZE || m == WM_COMMAND)) return DefFrameProcW(f, c, m, a, l); return DefWindowProcA(f, m, a, l); }
static int mdichild(HWND h, UINT m, WPARAM a, LPARAM l, LRESULT *r) {
    HWND c = GetParent(h); *r = 0;
    switch (m) {
    case WM_CLOSE: SendMessageW(c, WM_MDIDESTROY, (WPARAM)h, 0); return 1; case WM_SETFOCUS: case WM_CHILDACTIVATE: SendMessageW(c, WM_MDIACTIVATE, (WPARAM)h, 0); return 1;
    case WM_MOUSEACTIVATE: SendMessageW(c, WM_MDIACTIVATE, (WPARAM)h, 0); return 0;
    case WM_SYSCOMMAND: switch (a & 0xFFF0) { case SC_NEXTWINDOW: case SC_PREVWINDOW: SendMessageW(c, WM_MDINEXT, (WPARAM)h, (a & 0xFFF0) == SC_PREVWINDOW); return 1; case SC_MAXIMIZE: SendMessageW(c, WM_MDIMAXIMIZE, (WPARAM)h, 0); return 1; case SC_RESTORE: SendMessageW(c, WM_MDIRESTORE, (WPARAM)h, 0); return 1; } return 0;
    }
    return 0;
}
LRESULT WINAPI DefMDIChildProcW(HWND h, UINT m, WPARAM a, LPARAM l) { LRESULT r; if (mdichild(h, m, a, l, &r)) return r; r = DefWindowProcW(h, m, a, l); if (m == WM_SETTEXT) titolo(GetParent(h)); return r; } LRESULT WINAPI DefMDIChildProcA(HWND h, UINT m, WPARAM a, LPARAM l) { LRESULT r; if (mdichild(h, m, a, l, &r)) return r; r = DefWindowProcA(h, m, a, l); if (m == WM_SETTEXT) titolo(GetParent(h)); return r; }
HWND WINAPI CreateMDIWindowW(LPCWSTR c, LPCWSTR t, DWORD s, int x, int y, int w, int h, HWND p, HINSTANCE i, LPARAM l) { MDICREATESTRUCTW m = { c, t, i, x, y, w, h, s, l }; return (HWND)SendMessageW(p, WM_MDICREATE, 0, (LPARAM)&m); }
BOOL WINAPI TranslateMDISysAccel(HWND c, LPMSG m) { if (m->message != WM_KEYDOWN && m->message != WM_SYSKEYDOWN) return FALSE; if (!(GetKeyState(VK_CONTROL) & 0x8000) || GetKeyState(VK_MENU) & 0x8000) return FALSE; HWND k = (HWND)SendMessageW(c, WM_MDIGETACTIVE, 0, 0); if (!k) return FALSE; if (m->wParam == VK_F4) SendMessageW(k, WM_SYSCOMMAND, SC_CLOSE, 0); else if (m->wParam == VK_F6 || m->wParam == VK_TAB) SendMessageW(c, WM_MDINEXT, (WPARAM)k, !!(GetKeyState(VK_SHIFT) & 0x8000)); else return FALSE; return TRUE; }

// ---------------- porte di completamento: solo i messaggi mandati dal programma ----------------
typedef struct Cp { struct Cp *next; DWORD n, e; ULONG_PTR k; LPOVERLAPPED o; } Cp; typedef struct { CRITICAL_SECTION cs; HANDLE sem; Cp *a, *z; } Io; enum { CP_MAX = 0x7FFFFFFF };
HANDLE WINAPI CreateIoCompletionPort(HANDLE f, HANDLE p, ULONG_PTR k, DWORD t) { if (f != INVALID_HANDLE_VALUE) { Obj *fo = hget(f, 0); if (!fo) FAIL(ERROR_INVALID_HANDLE, 0); if (!p) p = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 0); fo->iocp = p; fo->chiave = k; return p; } Obj *o = onew(O_IOCP); Io *i = xalloc(sizeof *i); InitializeCriticalSection(&i->cs); i->sem = CreateSemaphoreW(0, 0, CP_MAX, 0); o->data = i; return hnew(o); }
static BOOL posta(HANDLE h, DWORD n, ULONG_PTR k, LPOVERLAPPED v, DWORD e) { Obj *o = hget(h, O_IOCP); if (!o) FAIL(ERROR_INVALID_HANDLE, FALSE); Io *i = o->data; Cp *c = xalloc(sizeof *c); c->n = n; c->k = k; c->o = v; c->e = e; EnterCriticalSection(&i->cs); if (i->z) i->z->next = c; else i->a = c; i->z = c; LeaveCriticalSection(&i->cs); ReleaseSemaphore(i->sem, 1, 0); return TRUE; }
BOOL WINAPI PostQueuedCompletionStatus(HANDLE h, DWORD n, ULONG_PTR k, LPOVERLAPPED v) { return posta(h, n, k, v, 0); } void porta_manda(HANDLE h, DWORD n, ULONG_PTR k, LPOVERLAPPED v, DWORD e) { posta(h, n, k, v, e); }
BOOL WINAPI GetQueuedCompletionStatus(HANDLE h, LPDWORD n, PULONG_PTR k, LPOVERLAPPED *v, DWORD ms) { Obj *o = hget(h, O_IOCP); if (v) *v = 0; if (!o) FAIL(ERROR_INVALID_HANDLE, FALSE); Io *i = o->data; if (WaitForSingleObject(i->sem, ms) != WAIT_OBJECT_0) FAIL(WAIT_TIMEOUT, FALSE); EnterCriticalSection(&i->cs); Cp *c = i->a; i->a = c->next; if (!i->a) i->z = 0; LeaveCriticalSection(&i->cs); if (n) *n = c->n; if (k) *k = c->k; if (v) *v = c->o; DWORD e = c->e; xfree(c); if (e) FAIL(e, FALSE); return TRUE; }

// ---------------- risorse e testo ----------------
typedef struct { void *f; LONG_PTR p; } Ec;
static BOOL CALLBACK rn(HMODULE m, LPCWSTR t, LPWSTR n, LONG_PTR p) { Ec *e = (void *)p; char *a = ISRES(t) ? (char *)t : W2A(t), *b = ISRES(n) ? (char *)n : W2A(n); BOOL r = ((ENUMRESNAMEPROCA)e->f)(m, a, b, e->p); FREEr(a); FREEr(b); return r; }
BOOL WINAPI EnumResourceNamesA(HMODULE m, LPCSTR t, ENUMRESNAMEPROCA f, LONG_PTR p) { Ec e = { f, p }; WCHAR *w = A2Wr(t); BOOL r = EnumResourceNamesW(m, w, rn, (LONG_PTR)&e); FREEr(w); return r; }
BOOL WINAPI EnumResourceLanguagesW(HMODULE m, LPCWSTR t, LPCWSTR n, ENUMRESLANGPROCW f, LONG_PTR p) { static const WORD l[] = { 0x410, 0x409, 0x809, 0x407, 0x40c, 0xc0a, 0x40a, 0x416, 0x816, 0x413, 0x415, 0x419, 0x411, 0x412, 0x804, 0x404, 0x41d, 0x406, 0x414, 0x40b, 0x405, 0x40e, 0x41f, 0x408, 0, 0x400 }; int k = 0; void *seen[8]; for (int i = 0; i < LEN(l); i++) { DWORD z; void *r = res_find(m, t, n, l[i], &z); int d = !r; for (int j = 0; j < k; j++) d |= seen[j] == r; if (d) continue; if (k < 8) seen[k++] = r; if (!f(m, t, n, l[i], p)) return FALSE; } if (!k) FAIL(ERROR_RESOURCE_NAME_NOT_FOUND, FALSE); return TRUE; }
BOOL WINAPI EnumResourceLanguagesA(HMODULE m, LPCSTR t, LPCSTR n, ENUMRESLANGPROCA f, LONG_PTR p) { WCHAR *a = A2Wr(t), *b = A2Wr(n); BOOL r = EnumResourceLanguagesW(m, a, b, (ENUMRESLANGPROCW)f, p); FREEr(a); FREEr(b); return r; }
int WINAPI CopyAcceleratorTableA(HACCEL h, LPACCEL a, int n) { int r = CopyAcceleratorTableW(h, a, n); if (a) for (int i = 0; i < r; i++) if (!(a[i].fVirt & FVIRTKEY)) a[i].key = (BYTE)a[i].key; return r; }
static BOOL gray(HDC h, HBRUSH b, GRAYSTRINGPROC f, LPARAM l, int n, int x, int y, int A) { COLORREF o = SetTextColor(h, GetSysColor(COLOR_GRAYTEXT)); BOOL r = f ? f(h, l, n) : A ? TextOutA(h, x, y, (LPCSTR)l, n ? n : (int)strlen((char *)l)) : TextOutW(h, x, y, (LPCWSTR)l, n ? n : (int)wcslen((WCHAR *)l)); SetTextColor(h, o); return r; }
#undef GrayStringA
BOOL WINAPI GrayStringA(HDC h, HBRUSH b, GRAYSTRINGPROC f, LPARAM l, int n, int x, int y, int cx, int cy) { return gray(h, b, f, l, n, x, y, 1); }
LPSTR WINAPI CharPrevExA(WORD cp, LPCSTR s, LPCSTR p, DWORD f) { return p > s ? (LPSTR)p - 1 : (LPSTR)s; } BOOL WINAPI UnpackDDElParam(UINT m, LPARAM l, PUINT_PTR a, PUINT_PTR b) { *a = LOWORD(l); *b = HIWORD(l); return TRUE; } LPARAM WINAPI ReuseDDElParam(LPARAM l, UINT i, UINT o, UINT_PTR a, UINT_PTR b) { return MAKELPARAM(a, b); } LPARAM WINAPI PackDDElParam(UINT m, UINT_PTR a, UINT_PTR b) { return MAKELPARAM(a, b); } BOOL WINAPI FreeDDElParam(UINT m, LPARAM l) { return TRUE; }
BOOL WINAPI PathStripToRootA(LPSTR p) { if (p && p[0] && p[1] == ':') { if (p[2] == '\\' || p[2] == '/') p[3] = 0; else p[2] = 0; return TRUE; } return FALSE; } UINT WINAPI PathGetCharTypeW(WCHAR c) { if (!c || c < 32 || wcschr(L"<>\"|", c)) return 0; if (c == '*' || c == '?') return 4; if (c == '\\' || c == '/' || c == ':') return 8; return wcschr(L"+,;=[] ", c) ? 1 : 3; }
static int hexv(WCHAR c) { c = lowW(c); return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1; }
HRESULT WINAPI PathCreateFromUrlW(LPCWSTR u, LPWSTR o, LPDWORD n, DWORD f) { if (_wcsnicmp(u, L"file:", 5)) return E_INVALIDARG; u += 5; int s = 0; while (u[s] == '/') s++; if (s == 2) u += 0; else u += s; DWORD k = 0; while (*u) { int c = *u; if (c == '%' && hexv(u[1]) >= 0 && hexv(u[2]) >= 0) { c = hexv(u[1]) << 4 | hexv(u[2]); u += 2; } if (c == '/') c = '\\'; if (k + 1 >= *n) return E_POINTER; o[k++] = (WCHAR)c; u++; } o[k] = 0; *n = k; return S_OK; }
BOOL WINAPI UrlIsW(LPCWSTR u, int k) { return k == 3 ? !_wcsnicmp(u, L"file:", 5) : k == 0 ? wcschr(u, ':') && wcschr(u, ':') > u + 1 : FALSE; } BOOL WINAPI PathIsContentTypeW(LPCWSTR p, LPCWSTR t) { return FALSE; } void WINAPI PathRemoveArgsW(LPWSTR p) { int q = 0; for (; *p; p++) { if (*p == '"') q = !q; if (*p == ' ' && !q) { *p = 0; return; } } }
int WINAPI StrCSpnA(LPCSTR s, LPCSTR t) { int n = 0; while (s[n] && !strchr(t, s[n])) n++; return n; } int WINAPI StrSpnA(LPCSTR s, LPCSTR t) { int n = 0; while (s[n] && strchr(t, s[n])) n++; return n; } BOOL WINAPI StrIsIntlEqualW(BOOL c, LPCWSTR a, LPCWSTR b, int n) { return !(c ? wcsncmp(a, b, n) : _wcsnicmp(a, b, n)); } BOOL WINAPI StrIsIntlEqualA(BOOL c, LPCSTR a, LPCSTR b, int n) { return !(c ? strncmp(a, b, n) : _strnicmp(a, b, n)); }
HRESULT WINAPI ParseURLW(LPCWSTR u, void *p) { struct { DWORD z; LPCWSTR a; UINT n; LPCWSTR s; UINT m, k; } *q = p; const WCHAR *c = wcschr(u, ':'); if (!c || c < u + 2) return 0x80041001; q->a = u; q->n = (UINT)(c - u); q->s = c + 1; q->m = wcslen(c + 1); static const WCHAR *const t[] = { L"ftp", L"http", L"gopher", L"mailto", L"news", L"nntp", L"telnet", L"wais", L"file" }; q->k = 0; for (int i = 0; i < LEN(t); i++) if (wcslen(t[i]) == q->n && !_wcsnicmp(t[i], u, q->n)) q->k = i + 1; if (q->n == 5 && !_wcsnicmp(u, L"https", 5)) q->k = 11; return S_OK; }
DWORD WINAPI SHDeleteEmptyKeyW(HKEY k, LPCWSTR s) { return RegDeleteKeyW(k, s); } HRESULT WINAPI SHGetFolderPathW(HWND, int, HANDLE, DWORD, LPWSTR);
int WINAPI IdnToUnicode(DWORD f, LPCWSTR s, int n, LPWSTR o, int m) { if (n < 0) n = wcslen(s) + 1; if (o) { if (m < n) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); memcpy(o, s, n * 2); } return n; }
BOOL WINAPI CreateDirectoryExA(LPCSTR t, LPCSTR n, LPSECURITY_ATTRIBUTES a) { return CreateDirectoryA(n, a); }
BOOL WINAPI GetBinaryTypeW(LPCWSTR f, LPDWORD t) { HANDLE h = CreateFileW(f, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0); if (h == INVALID_HANDLE_VALUE) return FALSE; u8 b[1024]; DWORD k = 0; ReadFile(h, b, 1024, &k, 0); CloseHandle(h); u32 p = k >= 64 && b[0] == 'M' && b[1] == 'Z' ? *(u32 *)(b + 60) : 0; if (!p) FAIL(ERROR_BAD_EXE_FORMAT, FALSE); *t = p + 6 <= k && *(u16 *)(b + p + 4) == 0x8664 ? 6 : 0; return TRUE; }
BOOL WINAPI HeapQueryInformation(HANDLE h, HEAP_INFORMATION_CLASS c, PVOID p, SIZE_T n, PSIZE_T r) { if (n < 4) FAIL(ERROR_INSUFFICIENT_BUFFER, FALSE); *(ULONG *)p = 2; if (r) *r = 4; return TRUE; }


ULONG WINAPI SHChangeNotifyRegister(HWND h, int s, LONG e, UINT m, int n, const void *l) { return 1; } BOOL WINAPI SHChangeNotifyDeregister(ULONG i) { return TRUE; } HANDLE WINAPI SHChangeNotification_Lock(HANDLE h, DWORD p, void ***l, LONG *e) { return 0; } BOOL WINAPI SHChangeNotification_Unlock(HANDLE h) { return TRUE; } void WINAPI SHFreeNameMappings(HANDLE h) {}
HRESULT WINAPI SHCreateShellItem(LPCITEMIDLIST a, void *f, LPCITEMIDLIST b, void **o) { HRESULT WINAPI SHCreateItemFromIDList(LPCITEMIDLIST, REFIID, void **); static const GUID si = { 0x43826d1e, 0xe718, 0x42ee, { 0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe } }; return SHCreateItemFromIDList(b, &si, o); } HRESULT WINAPI SHGetPropertyStoreFromParsingName(PCWSTR p, void *b, int f, REFIID i, void **o) { *o = 0; return E_NOTIMPL; }
HRESULT WINAPI FindMimeFromData(LPBC b, LPCWSTR u, LPVOID p, DWORD n, LPCWSTR s, DWORD f, LPWSTR *o, DWORD r) { *o = 0; return E_FAIL; }
BOOL WINAPI CryptStringToBinaryW(LPCWSTR s, DWORD n, DWORD f, BYTE *b, DWORD *z, DWORD *sk, DWORD *of) { if ((f & 0xFF) != 1) FAIL(ERROR_INVALID_DATA, FALSE); if (!n) n = wcslen(s); DWORD k = 0; u32 v = 0; int c = 0; for (DWORD i = 0; i < n; i++) { WCHAR x = s[i]; int d = x >= 'A' && x <= 'Z' ? x - 'A' : x >= 'a' && x <= 'z' ? x - 'a' + 26 : x >= '0' && x <= '9' ? x - '0' + 52 : x == '+' ? 62 : x == '/' ? 63 : -1; if (x == '=' || !x) break; if (x == '\r' || x == '\n' || x == ' ') continue; if (d < 0) FAIL(ERROR_INVALID_DATA, FALSE); v = v << 6 | d; if (++c == 4) { for (int j = 16; j >= 0; j -= 8) { if (b && k < *z) b[k] = v >> j; k++; } v = 0; c = 0; } } if (c == 3) { if (b && k < *z) b[k] = v >> 10; k++; if (b && k < *z) b[k] = v >> 2; k++; } else if (c == 2) { if (b && k < *z) b[k] = v >> 4; k++; } BOOL r = !b || k <= *z; *z = k; if (!r) FAIL(ERROR_MORE_DATA, FALSE); return TRUE; }

// ---------------- quello che qui non esiste ----------------
#define NO(T, N, A, E, R) T WINAPI N A { SetLastError(E); return R; }
NO(BOOL, EncryptFileA, (LPCSTR f), ERROR_NOT_SUPPORTED, FALSE) NO(BOOL, DecryptFileA, (LPCSTR f, DWORD r), ERROR_NOT_SUPPORTED, FALSE)
NO(LONG, RegLoadKeyW, (HKEY k, LPCWSTR s, LPCWSTR f), 0, ERROR_ACCESS_DENIED) NO(LONG, RegUnLoadKeyW, (HKEY k, LPCWSTR s), 0, ERROR_ACCESS_DENIED) NO(LONG, RegReplaceKeyW, (HKEY k, LPCWSTR s, LPCWSTR n, LPCWSTR o), 0, ERROR_ACCESS_DENIED) NO(LONG, RegRestoreKeyW, (HKEY k, LPCWSTR f, DWORD x), 0, ERROR_ACCESS_DENIED)
NO(BOOL, CallNamedPipeA, (LPCSTR n, LPVOID a, DWORD b, LPVOID c, DWORD d, LPDWORD e, DWORD t), ERROR_FILE_NOT_FOUND, FALSE)
NO(BOOL, EnumCalendarInfoW, (CALINFO_ENUMPROCW f, LCID l, CALID c, CALTYPE t), ERROR_INVALID_FLAGS, FALSE) NO(HANDLE, OpenJobObjectW, (DWORD a, BOOL i, LPCWSTR n), ERROR_FILE_NOT_FOUND, 0) NO(BOOL, QueryInformationJobObject, (HANDLE h, JOBOBJECTINFOCLASS c, LPVOID p, DWORD n, LPDWORD r), ERROR_NOT_SUPPORTED, FALSE) NO(BOOL, SetComputerNameExW, (COMPUTER_NAME_FORMAT f, LPCWSTR n), ERROR_ACCESS_DENIED, FALSE)
NO(HANDLE, FindFirstVolumeW, (LPWSTR o, DWORD n), ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE) NO(BOOL, FindNextVolumeW, (HANDLE h, LPWSTR o, DWORD n), ERROR_NO_MORE_FILES, FALSE) NO(BOOL, FindVolumeClose, (HANDLE h), 0, TRUE) NO(BOOL, GetVolumeNameForVolumeMountPointW, (LPCWSTR p, LPWSTR o, DWORD n), ERROR_NOT_SUPPORTED, FALSE) NO(BOOL, GetVolumePathNamesForVolumeNameW, (LPCWSTR p, LPWCH o, DWORD n, PDWORD r), ERROR_NOT_SUPPORTED, FALSE)
NO(BOOL, GetDeviceGammaRamp, (HDC h, LPVOID p), 0, FALSE) NO(BOOL, SetDeviceGammaRamp, (HDC h, LPVOID p), 0, FALSE) NO(UINT, GetSystemPaletteUse, (HDC h), 0, SYSPAL_ERROR)
NO(HMETAFILE, CopyMetaFileA, (HMETAFILE m, LPCSTR f), 0, 0) NO(HMETAFILE, CopyMetaFileW, (HMETAFILE m, LPCWSTR f), 0, 0) NO(HDC, CreateEnhMetaFileW, (HDC h, LPCWSTR f, const RECT *r, LPCWSTR d), ERROR_NOT_SUPPORTED, 0) NO(HENHMETAFILE, CloseEnhMetaFile, (HDC h), 0, 0) NO(HENHMETAFILE, CopyEnhMetaFileW, (HENHMETAFILE m, LPCWSTR f), 0, 0) NO(BOOL, DeleteEnhMetaFile, (HENHMETAFILE m), 0, FALSE) NO(UINT, GetEnhMetaFileBits, (HENHMETAFILE m, UINT n, LPBYTE b), 0, 0) NO(UINT, GetEnhMetaFileDescriptionW, (HENHMETAFILE m, UINT n, LPWSTR b), 0, 0) NO(UINT, GetEnhMetaFileHeader, (HENHMETAFILE m, UINT n, LPENHMETAHEADER b), 0, 0) NO(UINT, GetEnhMetaFilePaletteEntries, (HENHMETAFILE m, UINT n, LPPALETTEENTRY b), 0, 0) NO(UINT, GetMetaFileBitsEx, (HMETAFILE m, UINT n, LPVOID b), 0, 0) NO(UINT, GetWinMetaFileBits, (HENHMETAFILE m, UINT n, LPBYTE b, INT k, HDC h), 0, 0) NO(BOOL, PlayEnhMetaFile, (HDC h, HENHMETAFILE m, const RECT *r), 0, FALSE) NO(HENHMETAFILE, SetEnhMetaFileBits, (UINT n, const BYTE *b), 0, 0) NO(HENHMETAFILE, SetWinMetaFileBits, (UINT n, const BYTE *b, HDC h, const METAFILEPICT *p), 0, 0)

NO(HANDLE, InternetOpenA, (LPCSTR a, DWORD t, LPCSTR p, LPCSTR b, DWORD f), 12029, 0) NO(HANDLE, InternetOpenUrlA, (HANDLE h, LPCSTR u, LPCSTR a, DWORD n, DWORD f, DWORD_PTR c), 12029, 0) NO(BOOL, InternetReadFile, (HANDLE h, LPVOID b, DWORD n, LPDWORD r), 12006, FALSE) NO(BOOL, InternetWriteFile, (HANDLE h, LPCVOID b, DWORD n, LPDWORD r), 12006, FALSE) NO(BOOL, InternetCloseHandle, (HANDLE h), 12006, FALSE) NO(BOOL, InternetSetOptionA, (HANDLE h, DWORD o, LPVOID b, DWORD n), 12006, FALSE)
// Nessun proxy, e nessun testo da liberare.
BOOL WINAPI WinHttpGetDefaultProxyConfiguration(void *p) { struct { DWORD tipo; LPWSTR proxy, esclusi; } *q = p; q->tipo = 1; q->proxy = q->esclusi = 0; return TRUE; }
BOOL WINAPI WinHttpGetIEProxyConfigForCurrentUser(void *p) { struct { BOOL da_solo; LPWSTR conf, proxy, esclusi; } *q = p; memset(q, 0, sizeof *q); return TRUE; }
NO(BOOL, CertCreateCertificateChainEngine, (void *c, void **h), ERROR_NOT_SUPPORTED, FALSE) void WINAPI CertFreeCertificateChain(const void *c) {} void WINAPI CertFreeCertificateChainEngine(void *h) {} NO(BOOL, CertGetCertificateChain, (void *e, const void *c, void *t, void *s, void *p, DWORD f, void *r, const void **o), ERROR_NOT_SUPPORTED, FALSE) NO(BOOL, CertVerifyCertificateChainPolicy, (LPCSTR o, const void *c, void *p, void *s), ERROR_NOT_SUPPORTED, FALSE)
NO(DWORD, NetApiBufferFree, (LPVOID p), 0, 0) NO(DWORD, NetUseGetInfo, (LPWSTR s, LPWSTR u, DWORD l, LPBYTE *b), 0, 2250) NO(BOOLEAN, SetSuspendState, (BOOLEAN h, BOOLEAN f, BOOLEAN w), ERROR_NOT_SUPPORTED, FALSE)
NO(UINT, MsiGetProductInfoW, (LPCWSTR p, LPCWSTR n, LPWSTR b, LPDWORD l), 0, 1605) NO(INT, MsiLocateComponentW, (LPCWSTR c, LPWSTR b, LPDWORD l), 0, -1) NO(BOOL, osu_nulla4, (void *a, void *b, void *c, void *d), ERROR_CALL_NOT_IMPLEMENTED, 0)
NO(DWORD, CreateTapePartition, (HANDLE h, DWORD a, DWORD b, DWORD c), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, EraseTape, (HANDLE h, DWORD a, BOOL b), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, PrepareTape, (HANDLE h, DWORD a, BOOL b), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, GetTapeStatus, (HANDLE h), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, GetTapeParameters, (HANDLE h, DWORD a, LPDWORD b, LPVOID c), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, SetTapeParameters, (HANDLE h, DWORD a, LPVOID c), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, GetTapePosition, (HANDLE h, DWORD a, LPDWORD b, LPDWORD c, LPDWORD d), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, SetTapePosition, (HANDLE h, DWORD a, DWORD b, DWORD c, DWORD d, BOOL e), 0, ERROR_NO_MEDIA_IN_DRIVE) NO(DWORD, WriteTapemark, (HANDLE h, DWORD a, DWORD b, BOOL c), 0, ERROR_NO_MEDIA_IN_DRIVE)
BOOL WINAPI FlatSB_GetScrollInfo(HWND h, int c, LPSCROLLINFO i) { return GetScrollInfo(h, c, i); } int WINAPI FlatSB_GetScrollPos(HWND h, int c) { return GetScrollPos(h, c); } int WINAPI FlatSB_SetScrollInfo(HWND h, int c, LPSCROLLINFO i, BOOL r) { return SetScrollInfo(h, c, i, r); } int WINAPI FlatSB_SetScrollPos(HWND h, int c, int p, BOOL r) { return SetScrollPos(h, c, p, r); } BOOL WINAPI FlatSB_SetScrollProp(HWND h, UINT i, INT_PTR v, BOOL r) { return FALSE; } BOOL WINAPI FlatSB_GetScrollRange(HWND h, int c, LPINT a, LPINT b) { return GetScrollRange(h, c, a, b); } int WINAPI FlatSB_SetScrollRange(HWND h, int c, int a, int b, BOOL r) { return SetScrollRange(h, c, a, b, r); } BOOL WINAPI FlatSB_ShowScrollBar(HWND h, int c, BOOL b) { return ShowScrollBar(h, c, b); } BOOL WINAPI FlatSB_EnableScrollBar(HWND h, int c, UINT f) { return TRUE; }
#undef ImageList_Write


// ---------------- video e suono compressi (VfW, ACM): nessun codec ----------------
NO(HANDLE, ICOpen, (DWORD t, DWORD h, UINT m), 0, 0) NO(LRESULT, ICClose, (HANDLE h), 0, 0) NO(LRESULT, ICSendMessage, (HANDLE h, UINT m, DWORD_PTR a, DWORD_PTR b), 0, -2) NO(BOOL, ICInfo, (DWORD t, DWORD h, void *i), 0, FALSE) NO(LRESULT, ICGetInfo, (HANDLE h, void *i, DWORD n), 0, 0) NO(BOOL, ICRemove, (DWORD t, DWORD h, UINT f), 0, FALSE) NO(HANDLE, ICImageDecompress, (HANDLE h, UINT f, void *a, void *b, void *c), 0, 0) DWORD WINAPIV ICCompress(HANDLE h, ...) { return (DWORD)-2; } DWORD WINAPIV ICDecompress(HANDLE h, ...) { return (DWORD)-2; }
void WINAPI AVIFileInit(void) {} void WINAPI AVIFileExit(void) {} NO(ULONG, AVIFileRelease, (void *f), 0, 0) NO(HRESULT, AVIFileOpenW, (void **f, LPCWSTR n, UINT m, void *c), 0, 0x8004406D) NO(HRESULT, AVIFileGetStream, (void *f, void **s, DWORD t, LONG p), 0, E_FAIL) NO(HRESULT, AVIStreamBeginStreaming, (void *s, LONG a, LONG b, LONG r), 0, E_FAIL) NO(HRESULT, AVIStreamEndStreaming, (void *s), 0, E_FAIL) NO(LONG, AVIStreamFindSample, (void *s, LONG p, LONG f), 0, -1) NO(HRESULT, AVIStreamInfoA, (void *s, void *i, LONG n), 0, E_FAIL) NO(LONG, AVIStreamLength, (void *s), 0, -1) NO(LONG, AVIStreamStart, (void *s), 0, -1) NO(HRESULT, AVIStreamRead, (void *s, LONG a, LONG n, LPVOID b, LONG z, LONG *c, LONG *d), 0, E_FAIL) NO(HRESULT, AVIStreamReadFormat, (void *s, LONG p, LPVOID f, LONG *n), 0, E_FAIL) const GUID IID_IAVIStream = { 0x00020021, 0, 0, { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 } };
enum { NODRV = 6, NOTPOSS = 512 };
NO(UINT, acmDriverEnum, (void *f, DWORD_PTR i, DWORD x), 0, 0) NO(UINT, acmDriverOpen, (void **h, void *i, DWORD x), 0, NODRV) NO(UINT, acmDriverClose, (void *h, DWORD x), 0, 5) NO(UINT, acmDriverDetailsA, (void *i, void *d, DWORD x), 0, 5) NO(UINT, acmDriverID, (void *h, void **i, DWORD x), 0, 5) NO(LRESULT, acmDriverMessage, (void *h, UINT m, LPARAM a, LPARAM b), 0, 8) NO(UINT, acmFormatDetailsA, (void *h, void *d, DWORD x), 0, NOTPOSS) NO(UINT, acmFormatEnumA, (void *h, void *d, void *f, DWORD_PTR i, DWORD x), 0, 0) NO(UINT, acmFormatSuggest, (void *h, void *a, void *b, DWORD n, DWORD x), 0, NOTPOSS) NO(UINT, acmFormatTagEnumA, (void *h, void *d, void *f, DWORD_PTR i, DWORD x), 0, 0)
UINT WINAPI acmMetrics(void *o, UINT m, void *p) { *(DWORD *)p = m == 50 ? 18 + 32 : 0; return 0; } NO(UINT, acmStreamOpen, (void **h, void *d, void *a, void *b, void *f, DWORD_PTR c, DWORD_PTR i, DWORD x), 0, NOTPOSS) NO(UINT, acmStreamClose, (void *h, DWORD x), 0, 5) NO(UINT, acmStreamConvert, (void *h, void *p, DWORD x), 0, 5) NO(UINT, acmStreamPrepareHeader, (void *h, void *p, DWORD x), 0, 5) NO(UINT, acmStreamUnprepareHeader, (void *h, void *p, DWORD x), 0, 5) NO(UINT, acmStreamSize, (void *h, DWORD n, LPDWORD o, DWORD x), 0, 5)

// ---------------- OpenGL: chi lo collega soltanto funziona; chi crea un contesto passa al riserva ----------------
#define GL(N, ...) void WINAPI gl##N(__VA_ARGS__) {}
GL(Begin, int a) GL(BindTexture, int a, UINT b) GL(CallList, UINT a) GL(Clear, UINT a) GL(ClearColor, float a, float b, float c, float d) GL(DeleteLists, UINT a, int b) GL(DeleteTextures, int a, const UINT *b) GL(Disable, UINT a) GL(Enable, UINT a) GL(End, void) GL(EndList, void) GL(GenTextures, int n, UINT *t) GL(GetIntegerv, UINT a, int *b) GL(LoadIdentity, void) GL(MatrixMode, UINT a) GL(NewList, UINT a, UINT b) GL(ShadeModel, UINT a) GL(TexCoord2f, float a, float b) GL(TexImage2D, UINT a, int b, int c, int d, int e, int f, UINT g, UINT h, const void *i) GL(TexParameteri, UINT a, UINT b, int c) GL(TexSubImage2D, UINT a, int b, int c, int d, int e, int f, UINT g, UINT h, const void *i) GL(Vertex2f, float a, float b) GL(Viewport, int a, int b, int c, int d)
UINT WINAPI glGenLists(int n) { return 0; } const u8 *WINAPI glGetString(UINT n) { return 0; } u8 WINAPI glIsList(UINT n) { return 0; }

// ---------------- libreria C: funzioni di Bessel e poco altro ----------------
static double bj(int n, double x) { extern double cos(double), sin(double); int N = 200 + (int)(x < 0 ? -x : x) * 2; double h = 3.14159265358979323846 / N, s = 0; for (int i = 0; i < N; i++) { double t = (i + .5) * h; s += cos(n * t - x * sin(t)); } return s / N; }
static double by(int n, double x) { extern double sin(double), exp(double); if (x <= 0) return -__builtin_inf(); int N = 2000 + (int)x * 4; double pi = 3.14159265358979323846, h = pi / N, s = 0, r = 0; for (int i = 0; i < N; i++) { double t = (i + .5) * h; s += sin(x * sin(t) - n * t); } s /= N; h = 12.0 / 20000; for (int i = 0; i < 20000; i++) { double t = (i + .5) * h, e = exp(t), sh = (e - 1 / e) / 2, z = exp(n * t - x * sh) + (n & 1 ? -1 : 1) * exp(-n * t - x * sh); r += z; if (x * sh - n * t > 45) break; } return s - r * h / pi; }
double _j0(double x) { return bj(0, x); } double _j1(double x) { return bj(1, x); } double _jn(int n, double x) { return bj(n, x); } double _y0(double x) { return by(0, x); } double _y1(double x) { return by(1, x); } double _yn(int n, double x) { return by(n, x); }
intptr_t _spawnvp(int, const char *, const char *const *); intptr_t _execlp(const char *f, const char *a, ...) { const char *v[64] = { a }; int n = 1; va_list l; va_start(l, a); while (n < 63 && v[n - 1]) v[n++] = va_arg(l, const char *); v[63] = 0; va_end(l); return _spawnvp(2, f, v); }
BOOL WINAPI GetCurrentConsoleFontEx(HANDLE h, BOOL m, PCONSOLE_FONT_INFOEX f) { f->nFont = 0; f->dwFontSize.X = 8; f->dwFontSize.Y = 16; f->FontFamily = 54; f->FontWeight = 400; wcscpy(f->FaceName, L"Consolas"); return TRUE; }
HRESULT WINAPI WICConvertBitmapSource(REFIID f, void *s, void **o) { *o = 0; return E_NOTIMPL; } HRESULT WINAPI WICCreateImagingFactory_Proxy(UINT v, void **o) { *o = 0; return E_NOTIMPL; }
BOOL WINAPI WINNLSEnableIME(HWND h, BOOL e) { return FALSE; } BOOL WINAPI WINNLSGetEnableStatus(HWND h) { return FALSE; } UINT WINAPI WINNLSGetIMEHotkey(HWND h) { return 0; }
// I temi di Windows: qui non ce ne sono, chi li chiede disegna alla maniera classica.
#define TEMA(n, a) HRESULT WINAPI n a { return E_HANDLE; }
TEMA(GetThemeBackgroundRegion, (HANDLE h, HDC d, int p, int s, void *r, void *g)) TEMA(HitTestThemeBackground, (HANDLE h, HDC d, int p, int s, DWORD o, void *r, void *g, POINT q, WORD *c)) TEMA(GetThemeTextMetrics, (HANDLE h, HDC d, int p, int s, void *t)) TEMA(DrawThemeIcon, (HANDLE h, HDC d, int p, int s, void *r, void *l, int i)) TEMA(GetThemeString, (HANDLE h, int p, int s, int q, WCHAR *b, int n)) TEMA(GetThemeBool, (HANDLE h, int p, int s, int q, BOOL *o)) TEMA(GetThemeEnumValue, (HANDLE h, int p, int s, int q, int *o)) TEMA(GetThemePosition, (HANDLE h, int p, int s, int q, void *o)) TEMA(GetThemeRect, (HANDLE h, int p, int s, int q, void *o)) TEMA(GetThemeIntList, (HANDLE h, int p, int s, int q, void *o)) TEMA(GetThemePropertyOrigin, (HANDLE h, int p, int s, int q, int *o)) TEMA(GetThemeFilename, (HANDLE h, int p, int s, int q, WCHAR *b, int n)) TEMA(GetThemeSysString, (HANDLE h, int i, WCHAR *b, int n)) TEMA(GetThemeSysInt, (HANDLE h, int i, int *o)) TEMA(GetThemeDocumentationProperty, (const WCHAR *n, const WCHAR *p, WCHAR *b, int k))
BOOL WINAPI GetThemeSysBool(HANDLE h, int i) { return FALSE; } int WINAPI GetThemeSysSize(HANDLE h, int i) { return GetSystemMetrics(i); } HRESULT WINAPI EnableTheming(BOOL e) { return S_OK; } BOOL WINAPI IsThemeDialogTextureEnabled(HWND h) { return FALSE; }

// Disposizione degli schermi (Qt 6): non la diamo, ma va detto chiaro, altrimenti chi chiama usa numeri a caso.
LONG WINAPI GetDisplayConfigBufferSizes(UINT32 f, UINT32 *np, UINT32 *nm) { if (np) *np = 0; if (nm) *nm = 0; return ERROR_NOT_SUPPORTED; }
LONG WINAPI QueryDisplayConfig(UINT32 f, UINT32 *np, DISPLAYCONFIG_PATH_INFO *p, UINT32 *nm, DISPLAYCONFIG_MODE_INFO *m, DISPLAYCONFIG_TOPOLOGY_ID *t) { if (np) *np = 0; if (nm) *nm = 0; return ERROR_NOT_SUPPORTED; }
LONG WINAPI DisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_HEADER *h) { return ERROR_NOT_SUPPORTED; }
LONG WINAPI DisplayConfigSetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_HEADER *h) { return ERROR_NOT_SUPPORTED; }
BOOL WINAPI IsValidDpiAwarenessContext(DPI_AWARENESS_CONTEXT c) { intptr_t v = (intptr_t)c; return v >= -5 && v <= -1; }

// Tracciamento degli eventi (ETW) vecchia maniera: la libreria dei compiti paralleli di Visual C++ si registra all'avvio. Nessuno ascolta.
ULONG WINAPI RegisterTraceGuidsW(void *richiamo, void *ctx, const GUID *g, ULONG n, void *t, LPCWSTR img, LPCWSTR ris, u64 *h) { if (h) *h = 0x7e57; return 0; }
ULONG WINAPI RegisterTraceGuidsA(void *richiamo, void *ctx, const GUID *g, ULONG n, void *t, LPCSTR img, LPCSTR ris, u64 *h) { if (h) *h = 0x7e57; return 0; }
ULONG WINAPI UnregisterTraceGuids(u64 h) { return 0; }
ULONG WINAPI TraceEvent(u64 h, void *e) { return 0; }
u64 WINAPI GetTraceLoggerHandle(void *b) { SetLastError(ERROR_INVALID_PARAMETER); return (u64)-1; }
UCHAR WINAPI GetTraceEnableLevel(u64 h) { return 0; }
ULONG WINAPI GetTraceEnableFlags(u64 h) { return 0; }

// GLU: senza OpenGL vero basta dire gli errori a parole (Avidemux lo nomina fra le importazioni).
const u8 *WINAPI gluErrorString(UINT e) { return (const u8 *)(e ? "OpenGL not available" : "no error"); }
const WCHAR *WINAPI gluErrorUnicodeStringEXT(UINT e) { return e ? L"OpenGL not available" : L"no error"; }
const u8 *WINAPI gluGetString(UINT n) { return (const u8 *)(n == 100800 ? "1.3" : ""); }

// Guida HTML (file .chm): non c'e' un lettore, si risponde "niente finestra".
HWND WINAPI HtmlHelpW(HWND h, LPCWSTR f, UINT c, DWORD_PTR d) { return 0; }
HWND WINAPI HtmlHelpA(HWND h, LPCSTR f, UINT c, DWORD_PTR d) { return 0; }

// Sorveglianza del registro (GLib la cerca all'avvio e non parte se la funzione non esiste): "in attesa", e non cambia mai niente.
LONG WINAPI NtNotifyChangeMultipleKeys(HANDLE k, ULONG n, void *altre, HANDLE ev, void *apc, void *ctx, void *iosb, ULONG filtro, BOOLEAN albero, void *b, ULONG nb, BOOLEAN asinc) { return asinc ? 0x103 : 0xC0000002; }

BOOL WINAPI EnumDisplaySettingsExW(LPCWSTR n, DWORD i, LPDEVMODEW m, DWORD f) { return EnumDisplaySettingsW(n, i, m); }
// Elenco dei dispositivi per classe: nessuno. (Con la risposta di riserva 0 sembrava un elenco valido.)
HANDLE WINAPI SetupDiGetClassDevsA(const GUID *g, LPCSTR e, HWND h, DWORD f) { SetLastError(ERROR_NO_MORE_ITEMS); return INVALID_HANDLE_VALUE; }
// Versione di una libreria di sistema (msi, shell32, comctl32...): senza, l'installatore di OpenOffice legge numeri a caso e rifiuta.
HRESULT WINAPI DllGetVersion(DWORD *v) { if (!v || v[0] < 20) return E_INVALIDARG; v[1] = 6; v[2] = 10; v[3] = 19041; v[4] = 2; return S_OK; }
// ntdll: OpenOffice (uwinapi.dll) riconosce Windows NT dal fatto che ntdll esporta LdrUnloadDll, altrimenti si crede su Windows 98.
LONG WINAPI LdrUnloadDll(HMODULE m) { return FreeLibrary(m) ? 0 : (LONG)0xC0000135; }
// DirectInput vecchio (prima della versione 8): non c'e', e va detto con un errore e il puntatore a zero (un "riuscito" senza oggetto fa cadere chi lo usa).
// DirectInput 8: l'oggetto c'e', ma senza nessun apparecchio (elenco vuoto): cosi' chi lo usa solo per le scorciatoie parte senza avvisi.
static HRESULT WINAPI di_qi(void *t, REFIID i, void **o) { *o = t; return S_OK; } static ULONG WINAPI di_uno(void *t) { return 1; }
static HRESULT WINAPI di_no2(void *t, void *a, void *b) { return (HRESULT)0x80040154; } static HRESULT WINAPI di_no3(void *t, void *a, void *b, void *c) { return (HRESULT)0x80040154; }
static HRESULT WINAPI di_enum(void *t, DWORD k, void *cb, void *x, DWORD f) { return S_OK; } static HRESULT WINAPI di_stato(void *t, REFGUID g) { return (HRESULT)0x80040154; } static HRESULT WINAPI di_ok2(void *t, void *a, DWORD b) { return S_OK; }
static HRESULT WINAPI di_sem(void *t, void *n, void *af, void *cb, void *x, DWORD f) { return S_OK; } static HRESULT WINAPI di_conf(void *t, void *cb, void *p, DWORD f, void *x) { return E_NOTIMPL; }
static void *const di_v[] = { di_qi, di_uno, di_uno, di_no3 /* CreateDevice */, di_enum, di_stato, di_ok2 /* RunControlPanel */, di_ok2 /* Initialize */, di_no3 /* FindDevice */, di_sem, di_conf };
HRESULT WINAPI DirectInput8Create(HINSTANCE h, DWORD v, REFIID i, void **o, IUnknown *u) { static void *const ogg = (void *)di_v; if (!o) return E_POINTER; *o = (void *)&ogg; (void)di_no2; return S_OK; }
HRESULT WINAPI DirectInputCreateEx(HINSTANCE h, DWORD v, REFIID i, void **o, IUnknown *u) { if (o) *o = 0; return (HRESULT)0x80040154; }
HRESULT WINAPI DirectInputCreateA(HINSTANCE h, DWORD v, void **o, IUnknown *u) { if (o) *o = 0; return (HRESULT)0x80040154; }
HRESULT WINAPI DirectInputCreateW(HINSTANCE h, DWORD v, void **o, IUnknown *u) { if (o) *o = 0; return (HRESULT)0x80040154; }

// Tema scuro di Windows 10 (funzioni senza nome di uxtheme, piu' una di user32): qui il tema dei programmi Windows e' chiaro.
void *WINAPI OpenThemeData(HWND, LPCWSTR); void *WINAPI OpenNcThemeData(HWND w, LPCWSTR c) { return OpenThemeData(w, c); }
void WINAPI RefreshImmersiveColorPolicyState(void) {} BOOL WINAPI GetIsImmersiveColorUsingHighContrast(int m) { return FALSE; } BOOL WINAPI ShouldAppsUseDarkMode(void) { return FALSE; } BOOL WINAPI ShouldSystemUseDarkMode(void) { return FALSE; }
BOOL WINAPI AllowDarkModeForWindow(HWND w, BOOL s) { return FALSE; } int WINAPI SetPreferredAppMode(int m) { return 0; } void WINAPI FlushMenuThemes(void) {} BOOL WINAPI IsDarkModeAllowedForWindow(HWND w) { return FALSE; }
BOOL WINAPI SetWindowCompositionAttribute(HWND w, void *d) { return FALSE; }


// Barra delle applicazioni di Windows 7 (ITaskbarList..4): l'oggetto esiste e accetta tutto; avanzamento,
// pulsanti e icone sovrapposte per ora non si vedono nella barra di Wolmuti OS.
static HRESULT WINAPI tb_qi(void *t, REFIID i, void **o) { if (i->Data1 == 0 || i->Data1 == 0x56FDF342 || i->Data1 == 0x602D4995 || i->Data1 == 0xEA1AFB91 || i->Data1 == 0xC43DC798) { *o = t; return S_OK; } *o = 0; return E_NOINTERFACE; }
static ULONG WINAPI tb_r(void *t) { return 1; }
static HRESULT WINAPI tb1(void *t) { return S_OK; }
static HRESULT WINAPI tb2(void *t, void *a) { return S_OK; }
static HRESULT WINAPI tb3(void *t, void *a, void *b) { return S_OK; }
static HRESULT WINAPI tb4(void *t, void *a, void *b, void *c) { return S_OK; }
static HRESULT WINAPI tbv(void *t, void *a, ULONGLONG f, ULONGLONG n) { return S_OK; }
static void *const tb_v[] = { tb_qi, tb_r, tb_r, tb1, tb2, tb2, tb2, tb2, tb3, tbv, tb3, tb3, tb2, tb3, tb4, tb4, tb4, tb3, tb4, tb3, tb3, tb3 };
HRESULT osu_barra(REFIID i, void **p) { static void *const o = (void *)tb_v; return tb_qi((void *)&o, i, p); }

// Aiuto per il trascinamento (CLSID_DragDropHelper): disegna l'anteprima di cio' che si trascina. Qui l'oggetto
// esiste e non disegna nulla: il trascinamento funziona lo stesso (Java lo crea per ogni finestra).
static HRESULT WINAPI dh_qi(void *t, REFIID i, void **o);
static HRESULT WINAPI dh5(void *t, void *a, void *b, void *c, DWORD e) { return S_OK; }   // DragEnter(hwnd, dati, punto, effetto)
static HRESULT WINAPI dh3(void *t, void *a, DWORD e) { return S_OK; }                     // DragOver(punto, effetto)
static HRESULT WINAPI dh4(void *t, void *a, void *b, DWORD e) { return S_OK; }            // Drop(dati, punto, effetto)
static HRESULT WINAPI dhs(void *t, BOOL s) { return S_OK; }
static void *const dht_v[] = { dh_qi, tb_r, tb_r, dh5, tb1, dh3, dh4, dhs };              // IDropTargetHelper
static void *const dhs_v[] = { dh_qi, tb_r, tb_r, tb3, tb4, tb2, tb2 };                   // IDragSourceHelper(2)
static void *const dh_t = (void *)dht_v, *const dh_s = (void *)dhs_v;
static HRESULT WINAPI dh_qi(void *t, REFIID i, void **o) { if (i->Data1 == 0x4657278B) { *o = (void *)&dh_t; return S_OK; } if (i->Data1 == 0xDE5BF786 || i->Data1 == 0x83E07D0D) { *o = (void *)&dh_s; return S_OK; } if (i->Data1 == 0) { *o = t; return S_OK; } *o = 0; return E_NOINTERFACE; }
HRESULT osu_trascina(REFIID i, void **p) { return dh_qi((void *)&dh_t, i, p); }
