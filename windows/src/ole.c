// Flussi di dati (IStream), errori COM, conversioni fra VARIANT, contesti di collegamento.
#include "gui.h"
#include <objidl.h>
#include <oleauto.h>
#include <olectl.h>
#define QI(...) static const u32 ids[] = { 0, __VA_ARGS__ }; for (int i = 0; i < LEN(ids); i++) if (id->Data1 == ids[i]) { *o = t; t->lpVtbl->AddRef(t); return S_OK; } *o = 0; return E_NOINTERFACE

// ---------------- flusso su memoria o su file ----------------
typedef struct { HGLOBAL g; u8 *p; u64 n, cap; LONG refs; int del; HANDLE f; } Dati; // condivisi fra i cloni
typedef struct { const IStreamVtbl *v; LONG refs; u64 at; Dati *d; } Flusso;
#define FL Flusso *s = (void *)t; Dati *d = s->d
static HRESULT WINAPI fl_qi(IStream *t, REFIID id, void **o) { QI(0x0c733a30, 0x0000000c); }
static ULONG WINAPI fl_add(IStream *t) { return InterlockedIncrement(&((Flusso *)t)->refs); }
static ULONG WINAPI fl_rel(IStream *t) {
    FL; ULONG r = InterlockedDecrement(&s->refs); if (r) return r;
    if (!InterlockedDecrement(&d->refs)) { if (d->f) CloseHandle(d->f); else if (d->g) { if (d->del) GlobalFree(d->g); } else xfree(d->p); xfree(d); }
    xfree(s); return 0;
}
static u8 *mem(Dati *d) { return d->g ? GlobalLock(d->g) : d->p; }
static void unmem(Dati *d) { if (d->g) GlobalUnlock(d->g); }
static HRESULT WINAPI fl_read(IStream *t, void *b, ULONG n, ULONG *o) {
    FL; DWORD k = 0; if (o) *o = 0;
    if (d->f) { LARGE_INTEGER p; p.QuadPart = s->at; SetFilePointerEx(d->f, p, 0, FILE_BEGIN); if (!ReadFile(d->f, b, n, &k, 0)) return HRESULT_FROM_WIN32(GetLastError()); }
    else if (s->at < d->n) { k = (DWORD)MINI((u64)n, d->n - s->at); memcpy(b, mem(d) + s->at, k); unmem(d); }
    s->at += k; if (o) *o = k; return k == n ? S_OK : S_FALSE;
}
static HRESULT WINAPI fl_size(IStream *t, ULARGE_INTEGER z) {
    FL; u64 n = z.QuadPart; if (d->f) { LARGE_INTEGER p; p.QuadPart = n; return SetFilePointerEx(d->f, p, 0, FILE_BEGIN) && SetEndOfFile(d->f) ? S_OK : E_FAIL; }
    if (n > 0x7FFFFFFF) return STG_E_MEDIUMFULL;
    if (n > d->cap) { u64 c = MAXI(n, d->cap * 2); if (d->g) { HGLOBAL g = GlobalReAlloc(d->g, c, GMEM_MOVEABLE | GMEM_ZEROINIT); if (!g) return E_OUTOFMEMORY; d->g = g; } else { u8 *q = xrealloc(d->p, c); memset(q + d->cap, 0, c - d->cap); d->p = q; } d->cap = c; }
    d->n = n; return S_OK;
}
static HRESULT WINAPI fl_write(IStream *t, const void *b, ULONG n, ULONG *o) {
    FL; DWORD k = n; if (o) *o = 0;
    if (d->f) { LARGE_INTEGER p; p.QuadPart = s->at; SetFilePointerEx(d->f, p, 0, FILE_BEGIN); if (!WriteFile(d->f, b, n, &k, 0)) return HRESULT_FROM_WIN32(GetLastError()); }
    else { if (s->at + n > d->n) { ULARGE_INTEGER z; z.QuadPart = s->at + n; HRESULT r = fl_size(t, z); if (r) return r; } memcpy(mem(d) + s->at, b, n); unmem(d); }
    s->at += k; if (o) *o = k; return S_OK;
}
static u64 fl_len(Dati *d) { LARGE_INTEGER z; if (d->f && GetFileSizeEx(d->f, &z)) return z.QuadPart; return d->n; }
static HRESULT WINAPI fl_seek(IStream *t, LARGE_INTEGER m, DWORD o, ULARGE_INTEGER *r) { FL; i64 b = o == STREAM_SEEK_SET ? 0 : o == STREAM_SEEK_CUR ? (i64)s->at : (i64)fl_len(d); if (o > 2 || b + m.QuadPart < 0) return STG_E_INVALIDFUNCTION; s->at = b + m.QuadPart; if (r) r->QuadPart = s->at; return S_OK; }
static HRESULT WINAPI fl_copy(IStream *t, IStream *a, ULARGE_INTEGER n, ULARGE_INTEGER *x, ULARGE_INTEGER *y) { u8 *b = xmalloc(65536); u64 r = 0, w = 0, left = n.QuadPart; HRESULT h = S_OK; while (left) { ULONG k = 0, j = 0; fl_read(t, b, (ULONG)MINI(left, 65536), &k); if (!k) break; r += k; left -= k; h = a->lpVtbl->Write(a, b, k, &j); w += j; if (FAILED(h) || j < k) break; } xfree(b); if (x) x->QuadPart = r; if (y) y->QuadPart = w; return h; }
static HRESULT WINAPI fl_ok(IStream *t, DWORD f) { return S_OK; }
static HRESULT WINAPI fl_rev(IStream *t) { return S_OK; }
static HRESULT WINAPI fl_lock(IStream *t, ULARGE_INTEGER a, ULARGE_INTEGER b, DWORD c) { return STG_E_INVALIDFUNCTION; }
static HRESULT WINAPI fl_stat(IStream *t, STATSTG *o, DWORD f) { FL; memset(o, 0, sizeof *o); o->type = STGTY_STREAM; o->cbSize.QuadPart = fl_len(d); return S_OK; }
static HRESULT WINAPI fl_clone(IStream *t, IStream **o);
static const IStreamVtbl flv = { fl_qi, fl_add, fl_rel, fl_read, fl_write, fl_seek, fl_size, fl_copy, fl_ok, fl_rev, fl_lock, fl_lock, fl_stat, fl_clone };
static IStream *fl_new(Dati *d) { Flusso *s = xalloc(sizeof *s); s->v = &flv; s->refs = 1; s->d = d; InterlockedIncrement(&d->refs); return (void *)s; }
static HRESULT WINAPI fl_clone(IStream *t, IStream **o) { FL; *o = fl_new(d); ((Flusso *)*o)->at = s->at; return S_OK; }
HRESULT WINAPI CreateStreamOnHGlobal(HGLOBAL g, BOOL del, LPSTREAM *s) { Dati *d = xalloc(sizeof *d); d->g = g ? g : GlobalAlloc(GMEM_MOVEABLE, 0); d->n = d->cap = g ? GlobalSize(g) : 0; d->del = del; *s = fl_new(d); return S_OK; }
HRESULT WINAPI GetHGlobalFromStream(LPSTREAM s, HGLOBAL *g) { if (s->lpVtbl != &flv) return E_INVALIDARG; *g = ((Flusso *)s)->d->g; return *g ? S_OK : E_INVALIDARG; }
IStream *WINAPI SHCreateMemStream(const BYTE *p, UINT n) { Dati *d = xalloc(sizeof *d); d->p = xmalloc(n + 1); d->n = d->cap = p ? n : 0; if (p) memcpy(d->p, p, n); return fl_new(d); }
HRESULT WINAPI SHCreateStreamOnFileEx(LPCWSTR f, DWORD m, DWORD a, BOOL c, IStream *x, IStream **o) {
    *o = 0; DWORD acc = (m & 3) == STGM_WRITE ? GENERIC_WRITE : (m & 3) == STGM_READWRITE ? GENERIC_READ | GENERIC_WRITE : GENERIC_READ;
    HANDLE h = CreateFileW(f, acc, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, m & STGM_CREATE ? CREATE_ALWAYS : c ? CREATE_NEW : OPEN_EXISTING, a, 0); if (h == INVALID_HANDLE_VALUE) return HRESULT_FROM_WIN32(GetLastError());
    Dati *d = xalloc(sizeof *d); d->f = h; *o = fl_new(d); return S_OK;
}
HRESULT WINAPI SHCreateStreamOnFileW(LPCWSTR f, DWORD m, IStream **o) { return SHCreateStreamOnFileEx(f, m, FILE_ATTRIBUTE_NORMAL, FALSE, 0, o); }
HRESULT WINAPI SHCreateStreamOnFileA(LPCSTR f, DWORD m, IStream **o) { WCHAR *w = A2W(f); HRESULT r = SHCreateStreamOnFileW(w, m, o); xfree(w); return r; }
// Documenti composti e memoria a blocchi: servono solo agli oggetti incorporati, che non ci sono.
HRESULT WINAPI CreateILockBytesOnHGlobal(HGLOBAL g, BOOL d, ILockBytes **o) { *o = 0; return E_NOTIMPL; }
HRESULT WINAPI StgCreateDocfileOnILockBytes(ILockBytes *l, DWORD m, DWORD r, IStorage **o) { *o = 0; return E_NOTIMPL; }
HRESULT WINAPI StgOpenStorageOnILockBytes(ILockBytes *l, IStorage *p, DWORD m, SNB x, DWORD r, IStorage **o) { *o = 0; return E_NOTIMPL; }
HANDLE WINAPI OleDuplicateData(HANDLE h, CLIPFORMAT f, UINT fl) { if (f == CF_BITMAP) return CopyImage(h, IMAGE_BITMAP, 0, 0, 0); SIZE_T n = GlobalSize(h); HGLOBAL g = GlobalAlloc(fl ? fl : GMEM_MOVEABLE, n); if (g) { memcpy(GlobalLock(g), GlobalLock(h), n); GlobalUnlock(g); GlobalUnlock(h); } return g; }

// ---------------- contesto e tabella degli oggetti in uso ----------------
HRESULT WINAPI CreateBindCtx(DWORD r, LPBC *o) { *o = 0; return E_NOTIMPL; } HRESULT WINAPI CreateURLMoniker(LPMONIKER c, LPCWSTR u, LPMONIKER *o) { *o = 0; return E_NOTIMPL; } HRESULT WINAPI CreateItemMoniker(LPCOLESTR a, LPCOLESTR b, LPMONIKER *o) { *o = 0; return E_NOTIMPL; }
HRESULT WINAPI GetRunningObjectTable(DWORD r, LPRUNNINGOBJECTTABLE *o) { *o = 0; return E_NOTIMPL; } HRESULT WINAPI CoGetObject(LPCWSTR n, BIND_OPTS *b, REFIID i, void **o) { *o = 0; return MK_E_CANTOPENFILE; }
HRESULT WINAPI CoResumeClassObjects(void) { return S_OK; } static LONG g_srv; ULONG WINAPI CoAddRefServerProcess(void) { return InterlockedIncrement(&g_srv); } ULONG WINAPI CoReleaseServerProcess(void) { return InterlockedDecrement(&g_srv); }
HRESULT WINAPI CoCreateFreeThreadedMarshaler(LPUNKNOWN u, LPUNKNOWN *o) { *o = 0; return E_NOTIMPL; } HRESULT WINAPI ProgIDFromCLSID(REFCLSID c, LPOLESTR *o) { *o = 0; return REGDB_E_CLASSNOTREG; }
#undef IsEqualGUID
BOOL WINAPI IsEqualGUID(REFGUID a, REFGUID b) { return !memcmp(a, b, 16); }
HOLEMENU WINAPI OleCreateMenuDescriptor(HMENU m, LPOLEMENUGROUPWIDTHS w) { return 0; } HRESULT WINAPI OleDestroyMenuDescriptor(HOLEMENU h) { return S_OK; } HRESULT WINAPI OleSetMenuDescriptor(HOLEMENU h, HWND f, HWND a, LPOLEINPLACEFRAME x, LPOLEINPLACEACTIVEOBJECT y) { return S_OK; } HRESULT WINAPI OleTranslateAccelerator(LPOLEINPLACEFRAME f, LPOLEINPLACEFRAMEINFO i, LPMSG m) { return S_FALSE; } BOOL WINAPI IsAccelerator(HACCEL a, int n, LPMSG m, WORD *c) { return FALSE; }
HRESULT WINAPI OleDraw(LPUNKNOWN u, DWORD a, HDC h, LPCRECT r) { return DV_E_NOIVIEWOBJECT; } HRESULT WINAPI OleRegEnumVerbs(REFCLSID c, LPENUMOLEVERB *o) { *o = 0; return OLEOBJ_E_NOVERBS; }
UINT WINAPI OleUIBusyA(void *p) { return 1; } UINT WINAPI OleUIBusyW(void *p) { return 1; }

// ---------------- informazioni sull'ultimo errore ----------------
typedef struct { const IErrorInfoVtbl *v; const ICreateErrorInfoVtbl *v2; LONG refs; GUID g; BSTR src, desc, help; DWORD ctx; } Err; static __declspec(align(8)) IErrorInfo *g_err;
#define E1 Err *e = (void *)t
#define E2 Err *e = (void *)((u8 *)t - sizeof(void *))
static ULONG WINAPI er_add(IErrorInfo *t) { E1; return InterlockedIncrement(&e->refs); } static ULONG WINAPI er_rel(IErrorInfo *t) { E1; ULONG r = InterlockedDecrement(&e->refs); if (!r) { SysFreeString(e->src); SysFreeString(e->desc); SysFreeString(e->help); xfree(e); } return r; }
static HRESULT WINAPI er_qi(IErrorInfo *t, REFIID id, void **o) { E1; if (id->Data1 == 0x22f03340) { *o = &e->v2; er_add(t); return S_OK; } QI(0x1cf2b120); }
static HRESULT WINAPI er_g(IErrorInfo *t, GUID *g) { E1; *g = e->g; return S_OK; } static HRESULT WINAPI er_s(IErrorInfo *t, BSTR *o) { E1; *o = SysAllocString(e->src); return S_OK; } static HRESULT WINAPI er_d(IErrorInfo *t, BSTR *o) { E1; *o = SysAllocString(e->desc); return S_OK; } static HRESULT WINAPI er_h(IErrorInfo *t, BSTR *o) { E1; *o = SysAllocString(e->help); return S_OK; } static HRESULT WINAPI er_c(IErrorInfo *t, DWORD *o) { E1; *o = e->ctx; return S_OK; }
static HRESULT WINAPI ec_qi(ICreateErrorInfo *t, REFIID id, void **o) { E2; return id->Data1 == 0x22f03340 ? (er_add((void *)e), *o = t, S_OK) : er_qi((void *)e, id, o); } static ULONG WINAPI ec_add(ICreateErrorInfo *t) { E2; return er_add((void *)e); } static ULONG WINAPI ec_rel(ICreateErrorInfo *t) { E2; return er_rel((void *)e); }
static HRESULT WINAPI ec_g(ICreateErrorInfo *t, REFGUID g) { E2; e->g = *g; return S_OK; } static HRESULT WINAPI ec_s(ICreateErrorInfo *t, LPOLESTR s) { E2; SysFreeString(e->src); e->src = SysAllocString(s); return S_OK; } static HRESULT WINAPI ec_d(ICreateErrorInfo *t, LPOLESTR s) { E2; SysFreeString(e->desc); e->desc = SysAllocString(s); return S_OK; } static HRESULT WINAPI ec_h(ICreateErrorInfo *t, LPOLESTR s) { E2; SysFreeString(e->help); e->help = SysAllocString(s); return S_OK; } static HRESULT WINAPI ec_c(ICreateErrorInfo *t, DWORD c) { E2; e->ctx = c; return S_OK; }
static const IErrorInfoVtbl erv = { er_qi, er_add, er_rel, er_g, er_s, er_d, er_h, er_c }; static const ICreateErrorInfoVtbl ecv = { ec_qi, ec_add, ec_rel, ec_g, ec_s, ec_d, ec_h, ec_c };
HRESULT WINAPI CreateErrorInfo(ICreateErrorInfo **o) { Err *e = xalloc(sizeof *e); e->v = &erv; e->v2 = &ecv; e->refs = 1; *o = (void *)&e->v2; return S_OK; }
HRESULT WINAPI SetErrorInfo(ULONG r, IErrorInfo *e) { if (e) e->lpVtbl->AddRef(e); IErrorInfo *o = InterlockedExchangePointer((void **)&g_err, e); if (o) o->lpVtbl->Release(o); return S_OK; } HRESULT WINAPI GetErrorInfo(ULONG r, IErrorInfo **e) { *e = InterlockedExchangePointer((void **)&g_err, 0); return *e ? S_OK : S_FALSE; }

// ---------------- VARIANT ----------------
#undef SystemTimeToVariantTime
static i64 giorni(int y, int m, int d) { y -= m <= 2; i64 e = (y >= 0 ? y : y - 399) / 400; int k = (int)(y - e * 400), n = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1; return e * 146097 + k * 365 + k / 4 - k / 100 + n - 719468; }
INT WINAPI SystemTimeToVariantTime(LPSYSTEMTIME s, DOUBLE *o) { if (s->wYear < 100 || s->wMonth < 1 || s->wMonth > 12 || s->wDay < 1 || s->wDay > 31) return FALSE; double d = (double)(giorni(s->wYear, s->wMonth, s->wDay) + 25569), t = (s->wHour * 3600 + s->wMinute * 60 + s->wSecond) / 86400.0; *o = d < 0 ? d - t : d + t; return TRUE; }
INT WINAPI VariantTimeToSystemTime(DOUBLE v, LPSYSTEMTIME s) {
    if (v < -657434 || v >= 2958466) return FALSE; i64 d = (i64)v; double f = v - d; if (f < 0) f = -f; i64 sec = (i64)(f * 86400 + 0.5); if (sec >= 86400) { sec -= 86400; d++; } memset(s, 0, sizeof *s); s->wDayOfWeek = (WORD)(((d + 6) % 7 + 7) % 7);
    i64 z = d - 25569 + 719468, e = (z >= 0 ? z : z - 146096) / 146097; int k = (int)(z - e * 146097), y = (k - k / 1460 + k / 36524 - k / 146096) / 365, n = k - (365 * y + y / 4 - y / 100), m = (5 * n + 2) / 153; s->wDay = n - (153 * m + 2) / 5 + 1; s->wMonth = m < 10 ? m + 3 : m - 9; s->wYear = (WORD)(y + e * 400 + (s->wMonth <= 2)); s->wHour = (WORD)(sec / 3600); s->wMinute = sec / 60 % 60; s->wSecond = sec % 60; return TRUE;
}
HRESULT WINAPI VarBstrFromDate(DATE d, LCID l, ULONG f, BSTR *o) { SYSTEMTIME s; if (!VariantTimeToSystemTime(d, &s)) return E_INVALIDARG; WCHAR a[80], b[80]; a[0] = b[0] = 0; if (!(f & VAR_TIMEVALUEONLY)) GetDateFormatW(l, 0, &s, 0, a, 80); if (!(f & VAR_DATEVALUEONLY)) GetTimeFormatW(l, 0, &s, 0, b, 80); if (a[0] && b[0]) wcscat(a, L" "); wcscat(a, b); *o = SysAllocString(a); return S_OK; }
static int vnum(const VARIANT *v, double *d, i64 *i) { // 1 intero, 2 con la virgola, 0 non e' un numero
    int r = v->vt & VT_BYREF; const void *p = r ? v->byref : (void *)&v->llVal;
    switch (v->vt & ~VT_BYREF) {
    case VT_EMPTY: *i = 0; break; case VT_I1: *i = *(signed char *)p; break; case VT_UI1: *i = *(u8 *)p; break; case VT_I2: *i = *(short *)p; break; case VT_UI2: *i = *(u16 *)p; break; case VT_BOOL: *i = *(short *)p; break;
    case VT_I4: case VT_INT: case VT_ERROR: *i = *(i32 *)p; break; case VT_UI4: case VT_UINT: *i = *(u32 *)p; break; case VT_I8: case VT_UI8: *i = *(i64 *)p; break;
    case VT_R4: *d = *(float *)p; return 2; case VT_R8: case VT_DATE: *d = *(double *)p; return 2; case VT_CY: *d = *(i64 *)p / 10000.0; return 2;
    case VT_BSTR: { const WCHAR *s = *(BSTR *)p, *e; if (!s) return 0; while (*s == ' ') s++; if (!_wcsicmp(s, L"true")) { *i = -1; return 1; } if (!_wcsicmp(s, L"false")) { *i = 0; return 1; } extern double wcstod(const WCHAR *, WCHAR **); *d = wcstod(s, (WCHAR **)&e); if (e == s || *e) return 0; if (*d == (double)(i64)*d) { *i = (i64)*d; return 1; } return 2; }
    default: return 0; } *d = (double)*i; return 1;
}
static i64 tondo(double d) { i64 i = (i64)d; double f = d - i; if (f > .5 || (f == .5 && i & 1)) i++; else if (f < -.5 || (f == -.5 && i & 1)) i--; return i; }
HRESULT WINAPI VariantChangeTypeEx(VARIANTARG *o, VARIANTARG *v, LCID l, USHORT f, VARTYPE t) {
    VARIANT r; memset(&r, 0, sizeof r); r.vt = t; if (v->vt == t) { if (o == v) return S_OK; return VariantCopy(o, v); } double d = 0; i64 i = 0;
    if (t == VT_BSTR) { WCHAR b[80]; int vt = v->vt & ~VT_BYREF; if (vt == VT_BSTR) { r.bstrVal = SysAllocString(*v->pbstrVal); goto fine; } if (vt == VT_NULL) return DISP_E_TYPEMISMATCH; int k = vnum(v, &d, &i); if (!k) return DISP_E_TYPEMISMATCH; if (vt == VT_DATE) { HRESULT h = VarBstrFromDate(d, l, 0, &r.bstrVal); if (h) return h; goto fine; } if (vt == VT_EMPTY) b[0] = 0; else if (vt == VT_BOOL) wcscpy(b, i ? L"True" : L"False"); else if (k == 1) sfW(b, 80, L"%lld", i); else sfW(b, 80, L"%.15g", d); r.bstrVal = SysAllocString(b); goto fine; }
    if (t == VT_EMPTY || t == VT_NULL) goto fine; if (t == VT_UNKNOWN && v->vt == VT_DISPATCH) { r.punkVal = v->punkVal; if (r.punkVal) r.punkVal->lpVtbl->AddRef(r.punkVal); goto fine; }
    { int k = vnum(v, &d, &i); if (!k) return DISP_E_TYPEMISMATCH; if (k == 1) d = (double)i; else i = tondo(d);
#define LIM(a, b) if (i < (a) || i > (b)) return DISP_E_OVERFLOW
    switch (t) { case VT_I1: LIM(-128, 127); r.cVal = (char)i; break; case VT_UI1: LIM(0, 255); r.bVal = (u8)i; break; case VT_I2: LIM(-32768, 32767); r.iVal = (short)i; break; case VT_UI2: LIM(0, 65535); r.uiVal = (u16)i; break; case VT_I4: case VT_INT: LIM(-2147483647LL - 1, 2147483647LL); r.lVal = (LONG)i; break; case VT_UI4: case VT_UINT: LIM(0, 4294967295LL); r.ulVal = (ULONG)i; break; case VT_I8: case VT_UI8: r.llVal = i; break; case VT_BOOL: r.boolVal = i || d != 0 ? VARIANT_TRUE : VARIANT_FALSE; break; case VT_R4: r.fltVal = (float)d; break; case VT_R8: case VT_DATE: r.dblVal = d; break; case VT_CY: r.cyVal.int64 = tondo(d * 10000); break; default: return DISP_E_TYPEMISMATCH; } }
fine: VariantClear(o); *o = r; return S_OK;
}
HRESULT WINAPI VariantChangeType(VARIANTARG *o, VARIANTARG *v, USHORT f, VARTYPE t) { return VariantChangeTypeEx(o, v, GetUserDefaultLCID(), f, t); }
HRESULT WINAPI VariantCopyInd(VARIANT *o, VARIANTARG *v) { if (!(v->vt & VT_BYREF)) return VariantCopy(o, v); if (v->vt == (VT_BYREF | VT_VARIANT)) return VariantCopy(o, v->pvarVal); VARIANT t; memset(&t, 0, sizeof t); t.vt = v->vt & ~VT_BYREF; switch (t.vt) { case VT_I1: case VT_UI1: t.bVal = *v->pbVal; break; case VT_I2: case VT_UI2: case VT_BOOL: t.iVal = *v->piVal; break; case VT_I8: case VT_UI8: case VT_R8: case VT_DATE: case VT_CY: t.llVal = *v->pllVal; break; case VT_BSTR: case VT_UNKNOWN: case VT_DISPATCH: t.byref = *(void **)v->byref; break; default: t.lVal = *v->plVal; } return VariantCopy(o, &t); }
INT WINAPI SysReAllocStringLen(BSTR *b, const OLECHAR *s, UINT n) { BSTR k = SysAllocStringLen(s, n); if (!k) return FALSE; SysFreeString(*b); *b = k; return TRUE; }
HRESULT WINAPI SafeArrayPtrOfIndex(SAFEARRAY *a, LONG *ix, void **p) { SIZE_T at = 0, m = 1; if (!a || !ix) return E_INVALIDARG; for (int i = 0; i < a->cDims; i++) { SAFEARRAYBOUND *b = &a->rgsabound[a->cDims - 1 - i]; LONG k = ix[i] - b->lLbound; if (k < 0 || (ULONG)k >= b->cElements) return DISP_E_BADINDEX; at += k * m; m *= b->cElements; } *p = (u8 *)a->pvData + at * a->cbElements; return S_OK; }
HRESULT WINAPI SafeArrayGetElement(SAFEARRAY *a, LONG *ix, void *o) { void *p; HRESULT r = SafeArrayPtrOfIndex(a, ix, &p); if (r) return r; if (a->fFeatures & FADF_BSTR) *(BSTR *)o = SysAllocStringLen(*(BSTR *)p, SysStringLen(*(BSTR *)p)); else if (a->fFeatures & FADF_VARIANT) { ((VARIANT *)o)->vt = 0; return VariantCopy(o, p); } else { memcpy(o, p, a->cbElements); if (a->fFeatures & (FADF_UNKNOWN | FADF_DISPATCH) && *(IUnknown **)o) (*(IUnknown **)o)->lpVtbl->AddRef(*(IUnknown **)o); } return S_OK; }
HRESULT WINAPI SafeArrayPutElement(SAFEARRAY *a, LONG *ix, void *v) { void *p; HRESULT r = SafeArrayPtrOfIndex(a, ix, &p); if (r) return r; if (a->fFeatures & FADF_BSTR) { SysFreeString(*(BSTR *)p); *(BSTR *)p = SysAllocStringLen(v, SysStringLen(v)); } else if (a->fFeatures & FADF_VARIANT) return VariantCopy(p, v); else if (a->fFeatures & (FADF_UNKNOWN | FADF_DISPATCH)) { IUnknown *n = v, *k = *(IUnknown **)p; if (n) n->lpVtbl->AddRef(n); if (k) k->lpVtbl->Release(k); *(void **)p = v; } else memcpy(p, v, a->cbElements); return S_OK; }
HRESULT WINAPI SafeArrayRedim(SAFEARRAY *a, SAFEARRAYBOUND *b) { if (!a || !b) return E_INVALIDARG; if (a->cLocks) return DISP_E_ARRAYISLOCKED; SIZE_T m = a->cbElements; for (int i = 1; i < a->cDims; i++) m *= a->rgsabound[i].cElements; SIZE_T o = m * a->rgsabound[0].cElements, n = m * b->cElements; if (n > o) { a->pvData = xrealloc(a->pvData, n); memset((u8 *)a->pvData + o, 0, n - o); } a->rgsabound[0] = *b; return S_OK; }
HRESULT WINAPI VarUI4FromStr(const OLECHAR *s, LCID l, ULONG f, ULONG *o) { VARIANT v, r; memset(&v, 0, sizeof v); memset(&r, 0, sizeof r); v.vt = VT_BSTR; v.bstrVal = SysAllocString(s); HRESULT h = VariantChangeTypeEx(&r, &v, l, f, VT_UI4); SysFreeString(v.bstrVal); *o = r.ulVal; return h; }
HRESULT WINAPI GetActiveObject(REFCLSID c, void *r, IUnknown **o) { *o = 0; return MK_E_UNAVAILABLE; } HRESULT WINAPI LoadTypeLib(LPCOLESTR f, ITypeLib **o) { *o = 0; return TYPE_E_CANTLOADLIBRARY; } HRESULT WINAPI LoadRegTypeLib(REFGUID g, WORD a, WORD b, LCID l, ITypeLib **o) { *o = 0; return TYPE_E_LIBNOTREGISTERED; } HRESULT WINAPI RegisterTypeLib(ITypeLib *t, LPCOLESTR a, LPCOLESTR b) { return E_NOTIMPL; } HRESULT WINAPI UnRegisterTypeLib(REFGUID g, WORD a, WORD b, LCID l, SYSKIND k) { return TYPE_E_LIBNOTREGISTERED; } HRESULT WINAPI LoadTypeLibEx(LPCOLESTR f, REGKIND k, ITypeLib **o) { *o = 0; return TYPE_E_CANTLOADLIBRARY; }

// ---------------- immagini e caratteri COM ----------------
typedef struct { const IPictureVtbl *v; LONG refs; PICTDESC d; int own; } Pic;
#define PI Pic *p = (void *)t
static HRESULT WINAPI pc_qi(IPicture *t, REFIID id, void **o) { QI(0x7bf80980); } static ULONG WINAPI pc_add(IPicture *t) { PI; return ++p->refs; } static ULONG WINAPI pc_rel(IPicture *t) { PI; ULONG r = --p->refs; if (!r) { if (p->own) { if (p->d.picType == PICTYPE_BITMAP) DeleteObject(p->d.bmp.hbitmap); else if (p->d.picType == PICTYPE_ICON) DestroyIcon(p->d.icon.hicon); } xfree(p); } return r; }
static void pcsz(Pic *p, int *w, int *h) { *w = *h = 0; if (p->d.picType == PICTYPE_BITMAP) { Bmp *b = gget(p->d.bmp.hbitmap, G_BITMAP); if (b) { *w = b->w; *h = b->h; } } else if (p->d.picType == PICTYPE_ICON) { Icon *k = gget(p->d.icon.hicon, G_ICON); if (k) { *w = k->w; *h = k->h; } } }
static HRESULT WINAPI pc_h(IPicture *t, OLE_HANDLE *o) { PI; *o = (OLE_HANDLE)(ULONG_PTR)p->d.bmp.hbitmap; return S_OK; } static HRESULT WINAPI pc_pal(IPicture *t, OLE_HANDLE *o) { *o = 0; return S_OK; } static HRESULT WINAPI pc_ty(IPicture *t, SHORT *o) { PI; *o = (SHORT)p->d.picType; return S_OK; } static HRESULT WINAPI pc_w(IPicture *t, LONG *o) { PI; int w, h; pcsz(p, &w, &h); *o = MulDiv(w, 2540, 96); return S_OK; } static HRESULT WINAPI pc_hh(IPicture *t, LONG *o) { PI; int w, h; pcsz(p, &w, &h); *o = MulDiv(h, 2540, 96); return S_OK; }
static HRESULT WINAPI pc_render(IPicture *t, HDC h, LONG x, LONG y, LONG cx, LONG cy, LONG sx, LONG sy, LONG sw, LONG sh, LPCRECT r) { PI; int w, k; pcsz(p, &w, &k); if (p->d.picType == PICTYPE_ICON) return DrawIconEx(h, x, y, p->d.icon.hicon, cx, cy, 0, 0, DI_NORMAL) ? S_OK : E_FAIL; if (p->d.picType != PICTYPE_BITMAP) return S_OK; HDC m = CreateCompatibleDC(h); HGDIOBJ o = SelectObject(m, p->d.bmp.hbitmap); int X = MulDiv(sx, 96, 2540), W = MulDiv(sw, 96, 2540), Y = k - MulDiv(sy, 96, 2540), H = -MulDiv(sh, 96, 2540); if (H < 0) { Y += H; H = -H; y += 0; } StretchBlt(h, x, y, cx, cy, m, X, MAXI(Y, 0), W, H, SRCCOPY); SelectObject(m, o); DeleteDC(m); return S_OK; }
static HRESULT WINAPI pc_no() { return E_NOTIMPL; } static HRESULT WINAPI pc_set(IPicture *t, OLE_HANDLE h) { return S_OK; } static HRESULT WINAPI pc_dc(IPicture *t, HDC *o) { *o = 0; return S_OK; } static HRESULT WINAPI pc_sel(IPicture *t, HDC h, HDC *o, OLE_HANDLE *b) { return E_NOTIMPL; } static HRESULT WINAPI pc_keep(IPicture *t, BOOL *o) { *o = TRUE; return S_OK; } static HRESULT WINAPI pc_put(IPicture *t, BOOL o) { return S_OK; } static HRESULT WINAPI pc_ch(IPicture *t) { return S_OK; } static HRESULT WINAPI pc_save(IPicture *t, LPSTREAM s, BOOL b, LONG *n) { return E_NOTIMPL; } static HRESULT WINAPI pc_attr(IPicture *t, DWORD *o) { *o = 0; return S_OK; }
static const IPictureVtbl pcv = { pc_qi, pc_add, pc_rel, pc_h, pc_pal, pc_ty, pc_w, pc_hh, pc_render, pc_set, pc_dc, pc_sel, pc_keep, pc_put, pc_ch, pc_save, pc_attr };
HRESULT WINAPI OleCreatePictureIndirect(LPPICTDESC d, REFIID id, BOOL own, void **o) { Pic *p = xalloc(sizeof *p); p->v = &pcv; p->refs = 1; if (d) p->d = *d; else p->d.picType = PICTYPE_NONE; p->own = own; HRESULT r = pc_qi((void *)p, id, o); pc_rel((void *)p); return r; }
int WINAPI GdipCreateBitmapFromStream(IStream *, void **); int WINAPI GdipCreateHBITMAPFromBitmap(void *, HBITMAP *, u32); int WINAPI GdipDisposeImage(void *);
HRESULT WINAPI OleLoadPicture(LPSTREAM s, LONG n, BOOL keep, REFIID id, void **o) { void *i; *o = 0; if (GdipCreateBitmapFromStream(s, &i)) return CTL_E_INVALIDPICTURE; PICTDESC d; memset(&d, 0, sizeof d); d.cbSizeofstruct = sizeof d; d.picType = PICTYPE_BITMAP; GdipCreateHBITMAPFromBitmap(i, &d.bmp.hbitmap, 0xFFFFFFFF); GdipDisposeImage(i); return OleCreatePictureIndirect(&d, id, TRUE, o); }
HRESULT WINAPI OleCreateFontIndirect(LPFONTDESC f, REFIID id, void **o) { *o = 0; return E_NOTIMPL; } HRESULT WINAPI OleCreatePropertyFrame(HWND w, UINT x, UINT y, LPCOLESTR c, ULONG n, LPUNKNOWN *u, ULONG p, LPCLSID k, LCID l, DWORD r, LPVOID v) { return E_NOTIMPL; }
#undef OleTranslateColor
HRESULT WINAPI OleTranslateColor(OLE_COLOR c, HPALETTE p, COLORREF *o) { *o = c & 0x80000000 ? GetSysColor(c & 0xFF) : c & 0xFFFFFF; return S_OK; }
// ---------------- accessibilita': nessun lettore di schermo e' collegato ----------------
LRESULT WINAPI LresultFromObject(REFIID i, WPARAM w, LPUNKNOWN u) { return 0; } HRESULT WINAPI CreateStdAccessibleObject(HWND h, LONG id, REFIID i, void **o) { *o = 0; return E_NOTIMPL; } HRESULT WINAPI AccessibleObjectFromWindow(HWND h, DWORD id, REFIID i, void **o) { *o = 0; return E_NOTIMPL; }
