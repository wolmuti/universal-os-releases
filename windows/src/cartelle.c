// Lo spazio dei nomi di Esplora: Desktop, Computer, dischi e cartelle (IShellFolder, elenchi di identificatori).
#define UNICODE
#define CINTERFACE
#define COBJMACROS
#include "gui.h"
#include <shlobj.h>
#include <shobjidl.h>
int WINAPI StrCmpLogicalW(LPCWSTR a, LPCWSTR b); const WCHAR *csidl(int c);
#pragma pack(push, 1)
typedef struct { u16 cb, mg, ty; WCHAR n[1]; } It; // ty: 1 Computer, 2 disco ("C:\"), 3 cartella, 4 file
#pragma pack(pop)
#define IT(p) ((const It *)(p))
#define NX(p) ((const It *)((const u8 *)(p) + IT(p)->cb))
static int ours(LPCITEMIDLIST p) { if (!p) return 0; for (const It *i = IT(p); i->cb; i = NX(i)) if (i->mg != 0x4F54) return 0; return 1; }

UINT WINAPI ILGetSize(LPCITEMIDLIST p) { if (!p) return 0; const It *i = IT(p); while (i->cb) i = NX(i); return (UINT)((const u8 *)i - (const u8 *)p) + 2; }
void WINAPI ILFree(LPITEMIDLIST p) { CoTaskMemFree(p); }
LPITEMIDLIST WINAPI ILClone(LPCITEMIDLIST p) { if (!p) return 0; UINT n = ILGetSize(p); void *r = CoTaskMemAlloc(n); memcpy(r, p, n); return r; }
LPITEMIDLIST WINAPI ILCloneFirst(LPCITEMIDLIST p) { if (!p) return 0; int n = IT(p)->cb; u8 *r = CoTaskMemAlloc(n + 2); memcpy(r, p, n); r[n] = r[n + 1] = 0; return (void *)r; }
LPITEMIDLIST WINAPI ILGetNext(LPCITEMIDLIST p) { return p && IT(p)->cb ? (void *)NX(p) : 0; }
LPITEMIDLIST WINAPI ILFindLastID(LPCITEMIDLIST p) { if (!p) return 0; const It *i = IT(p), *l = i; while (i->cb) { l = i; i = NX(i); } return (void *)l; }
BOOL WINAPI ILRemoveLastID(LPITEMIDLIST p) { if (!p || !IT(p)->cb) return FALSE; ((It *)ILFindLastID(p))->cb = 0; return TRUE; }
LPITEMIDLIST WINAPI ILCombine(LPCITEMIDLIST a, LPCITEMIDLIST b) { if (!a && !b) return 0; if (!a) return ILClone(b); if (!b) return ILClone(a); UINT n = ILGetSize(a) - 2, m = ILGetSize(b); u8 *r = CoTaskMemAlloc(n + m); memcpy(r, a, n); memcpy(r + n, b, m); return (void *)r; }
LPITEMIDLIST WINAPI ILAppendID(LPITEMIDLIST p, LPCSHITEMID i, BOOL end) { u8 *t = xalloc(i->cb + 2); memcpy(t, i, i->cb); LPITEMIDLIST r = end ? ILCombine(p, (void *)t) : ILCombine((void *)t, p); xfree(t); ILFree(p); return r; }
static int same(const It *a, const It *b) { return a->cb == b->cb && (a->cb < 6 || a->mg != 0x4F54 ? !memcmp(a, b, a->cb) : (a->ty == b->ty || a->ty > 2 && b->ty > 2) && !_wcsicmp(a->n, b->n)); }
BOOL WINAPI ILIsEqual(LPCITEMIDLIST a, LPCITEMIDLIST b) { if (!a || !b) return a == b; const It *i = IT(a), *j = IT(b); for (; i->cb && j->cb; i = NX(i), j = NX(j)) if (!same(i, j)) return FALSE; return !i->cb && !j->cb; }
PUIDLIST_RELATIVE WINAPI ILFindChild(PIDLIST_ABSOLUTE a, LPCITEMIDLIST b) { if (!a || !b) return 0; const It *i = IT(a), *j = IT(b); for (; i->cb && j->cb; i = NX(i), j = NX(j)) if (!same(i, j)) return 0; return i->cb ? 0 : (void *)j; }
BOOL WINAPI ILIsParent(LPCITEMIDLIST a, LPCITEMIDLIST b, BOOL imm) { LPITEMIDLIST c = ILFindChild(a, b); if (!c || !IT(c)->cb) return FALSE; return !imm || !NX(c)->cb; }

static It *item(int ty, const WCHAR *n) { int l = wcslen(n) * 2 + 2; It *i = CoTaskMemAlloc(6 + l + 2); i->cb = 6 + l; i->mg = 0x4F54; i->ty = ty; memcpy(i->n, n, l); *(u16 *)((u8 *)i + i->cb) = 0; return i; }
static LPITEMIDLIST join(LPITEMIDLIST a, It *b) { LPITEMIDLIST r = ILCombine(a, (void *)b); CoTaskMemFree(a); CoTaskMemFree(b); return r; }
static LPITEMIDLIST empty(void) { u8 *r = CoTaskMemAlloc(2); r[0] = r[1] = 0; return (void *)r; }
// I pezzi di un percorso, a partire dal punto s (dopo il disco) del percorso intero p.
static LPITEMIDLIST parts(LPITEMIDLIST r, const WCHAR *p, const WCHAR *s) {
    WCHAR *t = wdup(p); int k = (int)(s - p); while (t[k]) { while (t[k] == '\\') k++; if (!t[k]) break; int e = k; while (t[e] && t[e] != '\\') e++; WCHAR c = t[e]; t[e] = 0; DWORD a = GetFileAttributesW(t); if (a == ~0u) { ILFree(r); xfree(t); return 0; } r = join(r, item(a & 16 ? 3 : 4, t + k)); t[e] = c; k = e; } xfree(t); return r;
}
LPITEMIDLIST osu_pidl(const WCHAR *p) { WCHAR *q = fullpath(p); LPITEMIDLIST r = 0; if (q && q[0] && q[1] == ':') { WCHAR d[4] = { upW(q[0]), ':', '\\', 0 }; if (GetLogicalDrives() >> (d[0] - 'A') & 1) r = parts(join(join(empty(), item(1, L"")), item(2, d)), q, q + 2); } xfree(q); return r; }
LPITEMIDLIST WINAPI ILCreateFromPathW(PCWSTR p) { return osu_pidl(p); } LPITEMIDLIST WINAPI ILCreateFromPathA(PCSTR p) { WCHAR *w = A2W(p); LPITEMIDLIST r = osu_pidl(w); xfree(w); return r; } HRESULT WINAPI SHILCreateFromPath(PCWSTR p, LPITEMIDLIST *o, DWORD *a) { *o = osu_pidl(p); return *o ? S_OK : E_FAIL; }
static int path_of(LPCITEMIDLIST p, WCHAR *o, int max) { // 0: niente percorso (Desktop e Computer non ne hanno)
    *o = 0; if (!ours(p)) return 0; int n = 0; for (const It *i = IT(p); i->cb; i = NX(i)) { if (i->ty == 1) continue; int l = wcslen(i->n); if (n + l + 2 >= max) return 0; if (n && o[n - 1] != '\\') o[n++] = '\\'; wcscpy(o + n, i->n); n += l; } return n;
}
BOOL WINAPI SHGetPathFromIDListW(LPCITEMIDLIST p, LPWSTR o) { if (p && !IT(p)->cb) { wcscpy(o, csidl(0)); return TRUE; } return path_of(p, o, 260) > 0; }
BOOL WINAPI SHGetPathFromIDListEx(LPCITEMIDLIST p, PWSTR o, DWORD n, int f) { return path_of(p, o, n) > 0; }
BOOL WINAPI SHGetPathFromIDListA(LPCITEMIDLIST p, LPSTR o) { WCHAR t[600]; if (!SHGetPathFromIDListW(p, t)) return FALSE; outA(t, o, 260); return TRUE; }
HRESULT WINAPI SHGetSpecialFolderLocation(HWND w, int c, LPITEMIDLIST *p) { c &= 0xFF; if (!c) { *p = empty(); return S_OK; } if (c == 17) { *p = join(empty(), item(1, L"")); return S_OK; } const WCHAR *s = csidl(c); WCHAR t[260]; *p = 0; if (!s) return E_FAIL; SHGetFolderPathW(0, c, 0, 0, t); *p = osu_pidl(t); return *p ? S_OK : E_FAIL; }

// ---------------- una cartella ----------------
typedef struct { const IShellFolderVtbl *v; LONG r; LPITEMIDLIST id; WCHAR p[1024]; int root; } Fo; // root: 0 cartella, 1 Desktop, 2 Computer
typedef struct { const IEnumIDListVtbl *v; LONG r; LPITEMIDLIST *l; int n, k; } En;
static HRESULT WINAPI en_qi(IEnumIDList *t, REFIID i, void **o) { if (!i->Data1 || i->Data1 == 0x000214F2) { *o = t; ((En *)t)->r++; return S_OK; } *o = 0; return E_NOINTERFACE; } static ULONG WINAPI en_add(IEnumIDList *t) { return ++((En *)t)->r; }
static ULONG WINAPI en_rel(IEnumIDList *t) { En *e = (void *)t; ULONG r = --e->r; if (!r) { for (int i = 0; i < e->n; i++) ILFree(e->l[i]); xfree(e->l); xfree(e); } return r; }
static HRESULT WINAPI en_next(IEnumIDList *t, ULONG n, LPITEMIDLIST *o, ULONG *g) { En *e = (void *)t; ULONG k = 0; while (k < n && e->k < e->n) o[k++] = ILClone(e->l[e->k++]); if (g) *g = k; if (k < n) o[k] = 0; return k == n ? S_OK : S_FALSE; }
static HRESULT WINAPI en_skip(IEnumIDList *t, ULONG n) { En *e = (void *)t; e->k = MINI(e->k + (int)n, e->n); return e->k < e->n ? S_OK : S_FALSE; } static HRESULT WINAPI en_reset(IEnumIDList *t) { ((En *)t)->k = 0; return S_OK; } static HRESULT WINAPI en_clone(IEnumIDList *t, IEnumIDList **o);
static const IEnumIDListVtbl env_ = { en_qi, en_add, en_rel, en_next, en_skip, en_reset, en_clone };
static void push(En *e, It *i) { if (!(e->n & 63)) e->l = xrealloc(e->l, (e->n + 64) * sizeof *e->l); e->l[e->n++] = (void *)i; }
static HRESULT WINAPI en_clone(IEnumIDList *t, IEnumIDList **o) { En *e = (void *)t, *c = xalloc(sizeof *c); c->v = &env_; c->r = 1; c->k = e->k; for (int i = 0; i < e->n; i++) push(c, (void *)ILClone(e->l[i])); *o = (void *)c; return S_OK; }

static HRESULT fo_new(LPCITEMIDLIST id, REFIID r, void **o);
static HRESULT WINAPI fo_qi(IShellFolder *t, REFIID i, void **o) { if (!i->Data1 || i->Data1 == 0x000214E6 || i->Data1 == 0x93F2F68C /* IShellFolder2 */) { *o = t; ((Fo *)t)->r++; return S_OK; } if (uenv("OSU_ECC")) LOG("cartella: interfaccia %08X non disponibile", (unsigned)i->Data1); *o = 0; return E_NOINTERFACE; } static ULONG WINAPI fo_add(IShellFolder *t) { return ++((Fo *)t)->r; }
static ULONG WINAPI fo_rel(IShellFolder *t) { Fo *f = (void *)t; ULONG r = --f->r; if (!r) { ILFree(f->id); xfree(f); } return r; }
static ULONG attrs(Fo *f, const It *i);
static HRESULT WINAPI fo_parse(IShellFolder *t, HWND h, LPBC b, LPWSTR n, ULONG *eat, LPITEMIDLIST *o, ULONG *at) {
    Fo *f = (void *)t; *o = 0; if (!n) return E_INVALIDARG; LPITEMIDLIST r = 0; if (eat) *eat = wcslen(n);
    if (f->root == 1) { if (!_wcsnicmp(n, L"::{20D04FE0", 11)) r = join(empty(), item(1, L"")); else if (!*n) r = empty(); else r = osu_pidl(n); }
    else if (f->root == 2) { LPITEMIDLIST a = osu_pidl(n); if (a) { r = ILClone(ILGetNext(a)); ILFree(a); } }
    else { WCHAR *w = xmalloc((wcslen(f->p) + wcslen(n) + 2) * 2); wcscpy(w, f->p); int k = wcslen(w); if (w[k - 1] != '\\') w[k++] = '\\'; wcscpy(w + k, n); r = parts(empty(), w, w + k); xfree(w); }
    if (!r) return HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND); if (at && *at) { LPITEMIDLIST l = ILFindLastID(r); *at &= NX(IT(r))->cb || !IT(r)->cb ? 0x60000000 : attrs(f, IT(l)); } *o = r; return S_OK;
}
static HRESULT WINAPI fo_enum(IShellFolder *t, HWND h, DWORD fl, IEnumIDList **o) {
    Fo *f = (void *)t; En *e = xalloc(sizeof *e); e->v = &env_; e->r = 1; *o = (void *)e;
    if (f->root == 1) { if (fl & SHCONTF_FOLDERS) push(e, item(1, L"")); return S_OK; }
    if (f->root == 2) { if (fl & SHCONTF_FOLDERS) for (int d = 0; d < 26; d++) if (GetLogicalDrives() >> d & 1) { WCHAR n[4] = { 'A' + d, ':', '\\', 0 }; push(e, item(2, n)); } return S_OK; }
    WCHAR *w = xmalloc((wcslen(f->p) + 4) * 2); wcscpy(w, f->p); if (w[wcslen(w) - 1] != '\\') wcscat(w, L"\\"); wcscat(w, L"*"); WIN32_FIND_DATAW d; HANDLE s = FindFirstFileW(w, &d); xfree(w); if (s == INVALID_HANDLE_VALUE) return S_OK;
    do { int dir = !!(d.dwFileAttributes & 16); if (!wcscmp(d.cFileName, L".") || !wcscmp(d.cFileName, L"..") || !(fl & (dir ? SHCONTF_FOLDERS : SHCONTF_NONFOLDERS)) || d.dwFileAttributes & 2 && !(fl & SHCONTF_INCLUDEHIDDEN)) continue; push(e, item(dir ? 3 : 4, d.cFileName)); } while (FindNextFileW(s, &d));
    FindClose(s); return S_OK;
}
static HRESULT WINAPI fo_bind(IShellFolder *t, LPCITEMIDLIST p, LPBC b, REFIID i, void **o) { Fo *f = (void *)t; *o = 0; if (!ours(p)) return E_INVALIDARG; const It *l = IT(ILFindLastID(p)); if (l->cb && l->ty == 4) return E_FAIL; LPITEMIDLIST a = ILCombine(f->id, p); HRESULT r = fo_new(a, i, o); ILFree(a); return r; } static HRESULT WINAPI fo_stg(IShellFolder *t, LPCITEMIDLIST p, LPBC b, REFIID i, void **o) { *o = 0; return E_NOTIMPL; }
static HRESULT WINAPI fo_cmp(IShellFolder *t, LPARAM k, LPCITEMIDLIST a, LPCITEMIDLIST b) {
    if (!ours(a) || !ours(b)) return E_INVALIDARG; const It *i = IT(a), *j = IT(b); int r = 0; for (; i->cb && j->cb; i = NX(i), j = NX(j)) { r = i->ty != j->ty ? i->ty - j->ty : StrCmpLogicalW(i->n, j->n); if (r) break; } if (!r) r = !!i->cb - !!j->cb; return MAKE_HRESULT(0, 0, (u16)(r < 0 ? -1 : r > 0));
}
static HRESULT WINAPI fo_view(IShellFolder *t, HWND h, REFIID i, void **o) { *o = 0; return E_NOTIMPL; }
static ULONG attrs(Fo *f, const It *i) {
    if (!i->cb || i->ty == 1) return 0xB0000000; if (i->ty == 2) return 0xF0000004; WCHAR w[1200]; wcscpy(w, f->p); int k = wcslen(w); if (k && w[k - 1] != '\\') w[k++] = '\\'; lstrcpynW(w + k, i->n, 1200 - k); DWORD a = GetFileAttributesW(w); if (a == ~0u) a = i->ty == 3 ? 16 : 0;
    ULONG r = 0x40000077; if (a & 16) r |= 0xB0000000; if (a & 1) r |= 0x40000; if (a & 2) r |= 0x80000; int l = wcslen(i->n); if (i->ty == 4 && l > 4 && !_wcsicmp(i->n + l - 4, L".lnk")) r |= 0x10000; return r;
}
static HRESULT WINAPI fo_attr(IShellFolder *t, UINT n, LPCITEMIDLIST *p, ULONG *o) { ULONG r = *o; if (!n) r &= ((Fo *)t)->root ? 0xB0000000 : 0xF0000077; for (UINT i = 0; i < n; i++) if (ours(p[i])) r &= attrs((void *)t, IT(p[i])); *o = r; return S_OK; }
static HRESULT WINAPI fo_ui(IShellFolder *t, HWND h, UINT n, LPCITEMIDLIST *p, REFIID i, UINT *k, void **o) { *o = 0; return E_NOINTERFACE; }
static void drive_name(const WCHAR *d, WCHAR *o) { WCHAR v[64] = { 0 }; GetVolumeInformationW(d, v, 64, 0, 0, 0, 0, 0); sfW(o, 100, L"%s (%c:)", v[0] ? v : T_("Disco", "Disk"), d[0]); }
static void name_of(const WCHAR *dir, const It *i, DWORD fl, WCHAR *o) { // o: almeno 1300
    if (!i->cb) { wcscpy(o, fl & SHGDN_FORPARSING ? csidl(0) : L"Desktop"); return; } if (i->ty == 1) { wcscpy(o, fl & SHGDN_FORPARSING ? L"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}" : L"Computer"); return; } if (i->ty == 2) { if (fl & SHGDN_FORPARSING) wcscpy(o, i->n); else drive_name(i->n, o); return; }
    *o = 0; if ((fl & (SHGDN_FORPARSING | SHGDN_INFOLDER)) == SHGDN_FORPARSING) { wcscpy(o, dir); int k = wcslen(o); if (k && o[k - 1] != '\\') { o[k] = '\\'; o[k + 1] = 0; } } wcscat(o, i->n);
}
static HRESULT WINAPI fo_name(IShellFolder *t, LPCITEMIDLIST p, SHGDNF fl, LPSTRRET o) { Fo *f = (void *)t; if (!ours(p)) return E_INVALIDARG; WCHAR w[1400]; if (f->root == 1 && !IT(p)->cb) name_of(L"", IT(p), fl, w); else if (IT(p)->cb && NX(p)->cb) { LPITEMIDLIST a = ILCombine(f->id, p); WCHAR d[1024]; LPITEMIDLIST l = ILFindLastID(a); int cb = IT(l)->cb; It *k = (void *)ILCloneFirst(l); ((It *)l)->cb = 0; path_of(a, d, 1024); (void)cb; name_of(d, k, fl, w); CoTaskMemFree(k); ILFree(a); } else name_of(f->p, IT(p), fl, w); o->uType = STRRET_WSTR; o->pOleStr = CoTaskMemAlloc(wcslen(w) * 2 + 2); wcscpy(o->pOleStr, w); return S_OK; }
static HRESULT WINAPI fo_set(IShellFolder *t, HWND h, LPCITEMIDLIST p, LPCWSTR n, SHGDNF fl, LPITEMIDLIST *o) { Fo *f = (void *)t; if (o) *o = 0; if (!ours(p) || IT(p)->ty < 3) return E_FAIL; WCHAR a[1300], b[1300]; name_of(f->p, IT(p), SHGDN_FORPARSING, a); It *q = item(IT(p)->ty, n); name_of(f->p, q, SHGDN_FORPARSING, b); if (!MoveFileW(a, b)) { CoTaskMemFree(q); return HRESULT_FROM_WIN32(GetLastError()); } if (o) *o = (void *)q; else CoTaskMemFree(q); return S_OK; }
// IShellFolder2: le colonne (nome, dimensione, tipo, data), quanto basta ai gestori di file (Double Commander).
static HRESULT WINAPI fo_sg(IShellFolder2 *t, GUID *g) { return E_NOTIMPL; } static HRESULT WINAPI fo_es(IShellFolder2 *t, IEnumExtraSearch **o) { *o = 0; return E_NOTIMPL; }
static HRESULT WINAPI fo_dc(IShellFolder2 *t, DWORD r, ULONG *a, ULONG *b) { if (a) *a = 0; if (b) *b = 0; return S_OK; } static HRESULT WINAPI fo_dcs(IShellFolder2 *t, UINT c, SHCOLSTATEF *o) { if (c > 3) return E_INVALIDARG; *o = c == 1 ? 0x12 : c == 3 ? 0x13 : 0x11; return S_OK; } // SHCOLSTATE_ONBYDEFAULT + tipo
static HRESULT WINAPI fo_dex(IShellFolder2 *t, LPCITEMIDLIST p, const SHCOLUMNID *c, VARIANT *o) { return E_NOTIMPL; } static HRESULT WINAPI fo_map(IShellFolder2 *t, UINT c, SHCOLUMNID *o) { return E_NOTIMPL; }
static HRESULT WINAPI fo_name(IShellFolder *t, LPCITEMIDLIST p, SHGDNF fl, LPSTRRET o);
static HRESULT WINAPI fo_dof(IShellFolder2 *t, LPCITEMIDLIST p, UINT c, SHELLDETAILS *o) {
    if (c > 3) return E_FAIL; o->fmt = c == 1 ? 1 : 0; o->cxChar = c ? 12 : 30; WCHAR w[1400] = L"";
    if (!p) { static const WCHAR *const it[] = { L"Nome", L"Dimensione", L"Tipo", L"Ultima modifica" }, *const en[] = { L"Name", L"Size", L"Type", L"Date modified" }; wcscpy(w, osu_t(it[c], en[c])); }
    else if (!c) return fo_name((void *)t, p, SHGDN_NORMAL, &o->str);
    o->str.uType = STRRET_WSTR; o->str.pOleStr = CoTaskMemAlloc((wcslen(w) + 1) * 2); if (!o->str.pOleStr) return E_OUTOFMEMORY; wcscpy(o->str.pOleStr, w); return S_OK;
}
static const struct { IShellFolderVtbl b; void *piu[7]; } fov2 = { { fo_qi, fo_add, fo_rel, fo_parse, fo_enum, fo_bind, fo_stg, fo_cmp, fo_view, fo_attr, fo_ui, fo_name, fo_set }, { fo_sg, fo_es, fo_dc, fo_dcs, fo_dex, fo_dof, fo_map } };
#define fov fov2.b
static HRESULT fo_new(LPCITEMIDLIST id, REFIID i, void **o) { Fo *f = xalloc(sizeof *f); f->v = &fov; f->r = 1; f->id = ILClone(id); const It *l = IT(ILFindLastID(id)); f->root = !l->cb ? 1 : l->ty == 1 ? 2 : 0; if (!f->root) path_of(id, f->p, 1024); HRESULT r = fo_qi((void *)f, i, o); fo_rel((void *)f); return r; }
static const GUID isf = { 0x000214E6, 0, 0, { 0xC0, 0, 0, 0, 0, 0, 0, 0x46 } };
HRESULT WINAPI SHGetDesktopFolder(IShellFolder **o) { u16 z = 0; return fo_new((void *)&z, &isf, (void **)o); }
HRESULT WINAPI SHBindToObject(IShellFolder *f, LPCITEMIDLIST p, IBindCtx *b, REFIID i, void **o) { if (f) return f->lpVtbl->BindToObject(f, p, b, i, o); return ours(p) ? fo_new(p, i, o) : E_INVALIDARG; }
HRESULT WINAPI SHBindToParent(LPCITEMIDLIST p, REFIID i, void **o, LPCITEMIDLIST *l) { *o = 0; if (!ours(p) || !IT(p)->cb) return E_INVALIDARG; if (l) *l = ILFindLastID(p); LPITEMIDLIST a = ILClone(p); ILRemoveLastID(a); HRESULT r = fo_new(a, i, o); ILFree(a); return r; }
HRESULT WINAPI SHParseDisplayName(PCWSTR n, IBindCtx *b, LPITEMIDLIST *p, SFGAOF a, SFGAOF *o) { IShellFolder *f; SHGetDesktopFolder(&f); ULONG at = a; HRESULT r = f->lpVtbl->ParseDisplayName(f, 0, b, (WCHAR *)n, 0, p, &at); if (o) *o = SUCCEEDED(r) ? at : 0; f->lpVtbl->Release(f); return r; }
HRESULT WINAPI SHGetNameFromIDList(LPCITEMIDLIST p, SIGDN k, PWSTR *o) { *o = 0; if (!ours(p)) return E_INVALIDARG; WCHAR d[1024], w[1400]; LPITEMIDLIST a = ILClone(p); ILRemoveLastID(a); path_of(a, d, 1024); ILFree(a); name_of(d, IT(ILFindLastID(p)), (u32)k == 0x80058000 || (u32)k == 0x80028000 ? SHGDN_FORPARSING : SHGDN_INFOLDER, w); *o = CoTaskMemAlloc(wcslen(w) * 2 + 2); wcscpy(*o, w); return S_OK; }
HRESULT WINAPI SHGetDataFromIDListW(IShellFolder *f, LPCITEMIDLIST p, int k, void *b, int n) { if (!ours(p) || k != 1 || n < (int)sizeof(WIN32_FIND_DATAW)) return E_INVALIDARG; STRRET s; f->lpVtbl->GetDisplayNameOf(f, p, SHGDN_FORPARSING, &s); HANDLE h = FindFirstFileW(s.pOleStr, b); CoTaskMemFree(s.pOleStr); if (h == INVALID_HANDLE_VALUE) return E_FAIL; FindClose(h); return S_OK; }
HRESULT WINAPI SHGetDataFromIDListA(IShellFolder *f, LPCITEMIDLIST p, int k, void *b, int n) { WIN32_FIND_DATAW w; if (n < (int)sizeof(WIN32_FIND_DATAA)) return E_INVALIDARG; HRESULT r = SHGetDataFromIDListW(f, p, k, &w, sizeof w); if (r == S_OK) { WIN32_FIND_DATAA *a = b; memcpy(a, &w, __builtin_offsetof(WIN32_FIND_DATAA, cFileName)); outA(w.cFileName, a->cFileName, 260); a->cAlternateFileName[0] = 0; } return r; }
HRESULT WINAPI SHGetRealIDL(IShellFolder *f, LPCITEMIDLIST p, LPITEMIDLIST *o) { *o = ILClone(p); return S_OK; }
static WCHAR *sr_take(STRRET *s, LPCITEMIDLIST p) { if (s->uType == STRRET_WSTR) return s->pOleStr; const char *a = s->uType == STRRET_CSTR ? s->cStr : (const char *)p + s->uOffset; WCHAR *w = A2W(a), *r = CoTaskMemAlloc(wcslen(w) * 2 + 2); wcscpy(r, w); xfree(w); return r; }
HRESULT WINAPI StrRetToStrW(STRRET *s, LPCITEMIDLIST p, LPWSTR *o) { *o = sr_take(s, p); s->uType = STRRET_CSTR; s->cStr[0] = 0; return S_OK; } HRESULT WINAPI StrRetToBufW(STRRET *s, LPCITEMIDLIST p, LPWSTR o, UINT n) { WCHAR *w; StrRetToStrW(s, p, &w); lstrcpynW(o, w, n); CoTaskMemFree(w); return S_OK; }
HRESULT WINAPI StrRetToStrA(STRRET *s, LPCITEMIDLIST p, LPSTR *o) { WCHAR *w; StrRetToStrW(s, p, &w); char *a = W2A(w); *o = CoTaskMemAlloc(strlen(a) + 1); strcpy(*o, a); xfree(a); CoTaskMemFree(w); return S_OK; } HRESULT WINAPI StrRetToBufA(STRRET *s, LPCITEMIDLIST p, LPSTR o, UINT n) { WCHAR *w; StrRetToStrW(s, p, &w); outA(w, o, n); CoTaskMemFree(w); return S_OK; }
int osu_pidl_info(LPCITEMIDLIST p, WCHAR *path, WCHAR *name) { if (!ours(p)) return 0; const It *l = IT(ILFindLastID(p)); path_of(p, path, 1024); WCHAR w[1400]; name_of(L"", l, SHGDN_INFOLDER, w); lstrcpynW(name, w, 260); return l->cb && l->ty == 4 ? 4 : 3; }
