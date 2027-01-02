// Uniscribe (usp10.dll) nella forma semplice: un glifo per carattere, da sinistra a destra, misure prese dal font.
// Basta a Pango (GTK 2: Pidgin, GIMP 2...), Scintilla e ai controlli di testo che la usano per scritture non complesse.
#include "gui.h"
#include <usp10.h>

static const SCRIPT_PROPERTIES sp_tutti = { .langid = LANG_NEUTRAL };
static const SCRIPT_PROPERTIES sp_latino = { .langid = LANG_ENGLISH };
static const SCRIPT_PROPERTIES *const sp_elenco[] = { &sp_tutti, &sp_latino };
HRESULT WINAPI ScriptGetProperties(const SCRIPT_PROPERTIES ***p, int *n) { if (!p && !n) return E_INVALIDARG; if (p) *p = (const SCRIPT_PROPERTIES **)sp_elenco; if (n) *n = 2; return S_OK; }
HRESULT WINAPI ScriptFreeCache(SCRIPT_CACHE *c) { if (c) *c = 0; return S_OK; }
HRESULT WINAPI ScriptCacheGetHeight(HDC h, SCRIPT_CACHE *c, long *t) { TEXTMETRICW m; if (!t) return E_INVALIDARG; if (!h) return E_PENDING; if (!GetTextMetricsW(h, &m)) return E_FAIL; if (c && !*c) *c = (SCRIPT_CACHE)1; *t = m.tmHeight; return S_OK; }
HRESULT WINAPI ScriptIsComplex(const WCHAR *s, int n, DWORD f) { return S_FALSE; }
HRESULT WINAPI ScriptRecordDigitSubstitution(LCID l, SCRIPT_DIGITSUBSTITUTE *d) { if (!d) return E_POINTER; memset(d, 0, sizeof *d); d->NationalDigitLanguage = d->TraditionalDigitLanguage = LANG_ENGLISH; d->DigitSubstitute = 1; return S_OK; }
HRESULT WINAPI ScriptApplyDigitSubstitution(const SCRIPT_DIGITSUBSTITUTE *d, SCRIPT_CONTROL *c, SCRIPT_STATE *s) { if (c) memset(c, 0, sizeof *c); if (s) memset(s, 0, sizeof *s); return S_OK; }

HRESULT WINAPI ScriptItemize(const WCHAR *s, int n, int max, const SCRIPT_CONTROL *c, const SCRIPT_STATE *st, SCRIPT_ITEM *it, int *ni) {
    if (!s || n <= 0 || !it || max < 2) return E_INVALIDARG;
    memset(it, 0, 2 * sizeof *it); it[0].iCharPos = 0; it[0].a.eScript = 1; if (st) { it[0].a.s = *st; it[0].a.fRTL = it[0].a.fLayoutRTL = st->uBidiLevel & 1; }
    it[1].iCharPos = n; if (ni) *ni = 1; return S_OK;
}
HRESULT WINAPI ScriptItemizeOpenType(const WCHAR *s, int n, int max, const SCRIPT_CONTROL *c, const SCRIPT_STATE *st, SCRIPT_ITEM *it, ULONG *tag, int *ni) { HRESULT r = ScriptItemize(s, n, max, c, st, it, ni); if (!r && tag) tag[0] = 0x6e74616c; /* 'latn' */ return r; }
HRESULT WINAPI ScriptLayout(int n, const BYTE *lv, int *v2l, int *l2v) {
    if (!lv || n <= 0 || (!v2l && !l2v)) return E_INVALIDARG;
    int *o = xalloc(n * sizeof *o); int alto = 0, basso = 255; for (int i = 0; i < n; i++) { o[i] = i; if (lv[i] > alto) alto = lv[i]; if (lv[i] & 1 && lv[i] < basso) basso = lv[i]; }
    for (int k = alto; k >= basso && basso != 255; k--) for (int i = 0; i < n; ) { if (lv[o[i]] < k) { i++; continue; } int j = i; while (j < n && lv[o[j]] >= k) j++; for (int a = i, b = j - 1; a < b; a++, b--) { int t = o[a]; o[a] = o[b]; o[b] = t; } i = j; }
    for (int i = 0; i < n; i++) { if (v2l) v2l[i] = o[i]; if (l2v) l2v[o[i]] = i; } xfree(o); return S_OK;
}
HRESULT WINAPI ScriptGetFontProperties(HDC h, SCRIPT_CACHE *c, SCRIPT_FONTPROPERTIES *p) {
    if (!p || p->cBytes != sizeof *p) return E_INVALIDARG; if (!h) return E_PENDING; WORD g[1] = { 0 }; GetGlyphIndicesW(h, L" ", 1, g, 0);
    p->wgBlank = g[0]; p->wgDefault = 0; p->wgInvalid = 0; p->wgKashida = 0xffff; p->iKashidaWidth = 0; if (c && !*c) *c = (SCRIPT_CACHE)1; return S_OK;
}
HRESULT WINAPI ScriptGetCMap(HDC h, SCRIPT_CACHE *c, const WCHAR *s, int n, DWORD f, WORD *g) {
    if (!s || !g) return E_INVALIDARG; if (!h) return E_PENDING; if (GetGlyphIndicesW(h, s, n, g, GGI_MARK_NONEXISTING_GLYPHS) == GDI_ERROR) return E_FAIL;
    HRESULT r = S_OK; for (int i = 0; i < n; i++) if (g[i] == 0xffff) { g[i] = 0; r = S_FALSE; } if (f & SGCM_RTL) for (int a = 0, b = n - 1; a < b; a++, b--) { WORD t = g[a]; g[a] = g[b]; g[b] = t; }
    if (c && !*c) *c = (SCRIPT_CACHE)1; return r;
}
HRESULT WINAPI ScriptShape(HDC h, SCRIPT_CACHE *c, const WCHAR *s, int n, int max, SCRIPT_ANALYSIS *a, WORD *g, WORD *cl, SCRIPT_VISATTR *va, int *ng) {
    if (!s || !g || !ng || n < 0) return E_INVALIDARG; if (max < n) return E_OUTOFMEMORY; if (!h) return E_PENDING;
    int rtl = a && a->fRTL && !a->fLogicalOrder; WORD *t = xalloc((n + 1) * sizeof *t); if (GetGlyphIndicesW(h, s, n, t, GGI_MARK_NONEXISTING_GLYPHS) == GDI_ERROR) memset(t, 0, n * sizeof *t);
    for (int i = 0; i < n; i++) { int k = rtl ? n - 1 - i : i; WORD w = t[i] == 0xffff ? 0 : t[i]; int zero = s[i] == 0x200b || s[i] == 0x200c || s[i] == 0x200d || s[i] == 0x200e || s[i] == 0x200f || s[i] == 0xfeff || s[i] == '\r' || s[i] == '\n';
        g[k] = w; if (cl) cl[i] = k; if (va) { memset(&va[k], 0, sizeof *va); va[k].uJustification = s[i] == ' ' ? SCRIPT_JUSTIFY_BLANK : SCRIPT_JUSTIFY_CHARACTER; va[k].fClusterStart = 1; va[k].fZeroWidth = zero; } }
    xfree(t); *ng = n; if (c && !*c) *c = (SCRIPT_CACHE)1; return S_OK;
}
HRESULT WINAPI ScriptPlace(HDC h, SCRIPT_CACHE *c, const WORD *g, int n, const SCRIPT_VISATTR *va, SCRIPT_ANALYSIS *a, int *adv, GOFFSET *go, ABC *abc) {
    if (!g || n < 0) return E_INVALIDARG; if (!h) return E_PENDING; int *w = xalloc((n + 1) * sizeof *w); if (!GetCharWidthI(h, 0, n, (LPWORD)g, w)) memset(w, 0, n * sizeof *w);
    int tot = 0; for (int i = 0; i < n; i++) { if (va && va[i].fZeroWidth) w[i] = 0; if (adv) adv[i] = w[i]; if (go) go[i].du = go[i].dv = 0; tot += w[i]; }
    if (abc) { abc->abcA = 0; abc->abcB = tot; abc->abcC = 0; } xfree(w); if (c && !*c) *c = (SCRIPT_CACHE)1; return S_OK;
}
HRESULT WINAPI ScriptGetGlyphABCWidth(HDC h, SCRIPT_CACHE *c, WORD g, ABC *abc) { if (!abc) return E_INVALIDARG; if (!h) return E_PENDING; int w = 0; GetCharWidthI(h, 0, 1, &g, &w); abc->abcA = 0; abc->abcB = w; abc->abcC = 0; return S_OK; }
HRESULT WINAPI ScriptTextOut(const HDC h, SCRIPT_CACHE *c, int x, int y, UINT f, const RECT *r, const SCRIPT_ANALYSIS *a, const WCHAR *ris, int nris, const WORD *g, int n, const int *adv, const int *giu, const GOFFSET *go) {
    if (!h || !g) return E_INVALIDARG; if (a && a->fNoGlyphIndex) f &= ~ETO_GLYPH_INDEX; else f |= ETO_GLYPH_INDEX;
    return ExtTextOutW(h, x, y, f & ~ETO_RTLREADING, r, (LPCWSTR)g, n, giu ? giu : adv) ? S_OK : E_FAIL;
}
HRESULT WINAPI ScriptBreak(const WCHAR *s, int n, const SCRIPT_ANALYSIS *a, SCRIPT_LOGATTR *l) {
    if (!s || !l || n < 0) return E_INVALIDARG;
    for (int i = 0; i < n; i++) { memset(&l[i], 0, sizeof *l); int sp = s[i] == ' ' || s[i] == '\t' || s[i] == '\r' || s[i] == '\n' || s[i] == 0x3000, prima = i && (s[i - 1] == ' ' || s[i - 1] == '\t' || s[i - 1] == '-' || s[i - 1] == 0x3000);
        l[i].fWhiteSpace = sp; l[i].fCharStop = 1; l[i].fSoftBreak = prima && !sp; l[i].fWordStop = (!i && !sp) || (prima && !sp); }
    return S_OK;
}
HRESULT WINAPI ScriptCPtoX(int cp, BOOL dopo, int nc, int ng, const WORD *cl, const SCRIPT_VISATTR *va, const int *adv, const SCRIPT_ANALYSIS *a, int *x) {
    if (!x || !adv) return E_INVALIDARG; int rtl = a && a->fRTL, k = cp + (dopo ? 1 : 0), tot = 0; if (k < 0) k = 0; if (k > nc) k = nc;
    if (!rtl) for (int i = 0; i < ng; i++) { if ((cl ? i >= (k < nc ? cl[k] : ng) : i >= k)) break; tot += adv[i]; } else for (int i = 0; i < ng; i++) { int primo = k < nc ? (cl ? cl[k] : ng - 1 - k) : -1; if (i > primo) tot += 0; else continue; } 
    if (rtl) { tot = 0; int primo = k < nc ? (cl ? cl[k] : ng - 1 - k) : -1; for (int i = 0; i <= primo && i < ng; i++) tot += adv[i]; }
    *x = tot; return S_OK;
}
HRESULT WINAPI ScriptXtoCP(int x, int nc, int ng, const WORD *cl, const SCRIPT_VISATTR *va, const int *adv, const SCRIPT_ANALYSIS *a, int *cp, int *dopo) {
    if (!cp || !dopo || !adv) return E_INVALIDARG; int rtl = a && a->fRTL; if (x < 0) { *cp = rtl ? nc : -1; *dopo = rtl ? 0 : 1; return S_OK; }
    int p = 0; for (int i = 0; i < ng; i++) { if (x < p + adv[i]) { int ch = i; if (cl) { ch = rtl ? 0 : nc - 1; for (int j = 0; j < nc; j++) if (cl[j] == i) { ch = j; break; } } else if (rtl) ch = ng - 1 - i; int meta = x - p >= adv[i] / 2; *cp = ch; *dopo = rtl ? !meta : meta; return S_OK; } p += adv[i]; }
    *cp = rtl ? -1 : nc; *dopo = rtl ? 1 : 0; return S_OK;
}
HRESULT WINAPI ScriptGetLogicalWidths(const SCRIPT_ANALYSIS *a, int nc, int ng, const int *adv, const WORD *cl, const SCRIPT_VISATTR *va, int *dx) {
    if (!adv || !dx) return E_INVALIDARG; for (int i = 0; i < nc; i++) { int g = cl ? cl[i] : i; dx[i] = g < ng ? adv[g] : 0; } return S_OK;
}
HRESULT WINAPI ScriptApplyLogicalWidth(const int *dx, int nc, int ng, const WORD *cl, const SCRIPT_VISATTR *va, const int *adv, const SCRIPT_ANALYSIS *a, ABC *abc, int *giu) {
    if (!dx || !giu) return E_INVALIDARG; for (int i = 0; i < ng; i++) giu[i] = adv ? adv[i] : 0; for (int i = 0; i < nc; i++) { int g = cl ? cl[i] : i; if (g < ng) giu[g] = dx[i]; } return S_OK;
}
HRESULT WINAPI ScriptJustify(const SCRIPT_VISATTR *va, const int *adv, int ng, int dx, int minimo, int *giu) {
    if (!adv || !giu || ng <= 0) return E_INVALIDARG; int spazi = 0; for (int i = 0; i < ng; i++) { giu[i] = adv[i]; if (va && va[i].uJustification == SCRIPT_JUSTIFY_BLANK) spazi++; }
    if (!spazi) { giu[ng - 1] += dx; return S_OK; } int q = dx / spazi, r = dx - q * spazi; for (int i = 0; i < ng; i++) if (va[i].uJustification == SCRIPT_JUSTIFY_BLANK) { giu[i] += q + (r ? (r > 0 ? 1 : -1) : 0); if (r) r += r > 0 ? -1 : 1; if (giu[i] < minimo) giu[i] = minimo; }
    return S_OK;
}

// ---------------- ScriptString: una riga intera gia' analizzata ----------------
typedef struct { HDC dc; int n; WCHAR *s; WORD *g; int *adv; SCRIPT_LOGATTR *la; SIZE sz; DWORD f; } Riga;
HRESULT WINAPI ScriptStringAnalyse(HDC h, const void *s, int n, int ng, int cs, DWORD f, int larg, SCRIPT_CONTROL *c, SCRIPT_STATE *st, const int *dx, SCRIPT_TABDEF *tab, const BYTE *in, SCRIPT_STRING_ANALYSIS *o) {
    if (!o || !s || n < 0) return E_INVALIDARG; if (!h) return E_PENDING; if (n < 1) return E_INVALIDARG;
    Riga *r = xalloc(sizeof *r); memset(r, 0, sizeof *r); r->dc = h; r->n = n; r->f = f; r->s = xalloc((n + 1) * sizeof(WCHAR));
    if (cs == -1) memcpy(r->s, s, n * sizeof(WCHAR)); else for (int i = 0; i < n; i++) r->s[i] = ((const BYTE *)s)[i];
    if (f & SSA_PASSWORD) for (int i = 0; i < n; i++) r->s[i] = r->s[0];
    r->g = xalloc((n + 1) * sizeof(WORD)); r->adv = xalloc((n + 1) * sizeof(int)); r->la = xalloc((n + 1) * sizeof *r->la); int k; SCRIPT_ANALYSIS a; memset(&a, 0, sizeof a);
    ScriptShape(h, 0, r->s, n, n, &a, r->g, 0, 0, &k); ScriptPlace(h, 0, r->g, n, 0, &a, r->adv, 0, 0); ScriptBreak(r->s, n, &a, r->la);
    TEXTMETRICW m; GetTextMetricsW(h, &m); int tot = 0; for (int i = 0; i < n; i++) { if (r->s[i] == '\t' && f & SSA_TAB) { int t = tab && tab->cTabStops == 1 && tab->pTabStops ? tab->pTabStops[0] * m.tmAveCharWidth / 4 : 8 * m.tmAveCharWidth; if (t < 1) t = 1; r->adv[i] = t - tot % t; } tot += r->adv[i]; }
    r->sz.cx = tot; r->sz.cy = m.tmHeight; *o = (SCRIPT_STRING_ANALYSIS)r; return S_OK;
}
HRESULT WINAPI ScriptStringFree(SCRIPT_STRING_ANALYSIS *p) { if (!p || !*p) return E_INVALIDARG; Riga *r = (Riga *)*p; xfree(r->s); xfree(r->g); xfree(r->adv); xfree(r->la); xfree(r); *p = 0; return S_OK; }
const SIZE *WINAPI ScriptString_pSize(SCRIPT_STRING_ANALYSIS p) { Riga *r = (Riga *)p; return r ? &r->sz : 0; }
const int *WINAPI ScriptString_pcOutChars(SCRIPT_STRING_ANALYSIS p) { Riga *r = (Riga *)p; return r ? &r->n : 0; }
const SCRIPT_LOGATTR *WINAPI ScriptString_pLogAttr(SCRIPT_STRING_ANALYSIS p) { Riga *r = (Riga *)p; return r ? r->la : 0; }
HRESULT WINAPI ScriptStringGetOrder(SCRIPT_STRING_ANALYSIS p, UINT *o) { Riga *r = (Riga *)p; if (!r || !o) return E_INVALIDARG; for (int i = 0; i < r->n; i++) o[i] = i; return S_OK; }
HRESULT WINAPI ScriptStringGetLogicalWidths(SCRIPT_STRING_ANALYSIS p, int *dx) { Riga *r = (Riga *)p; if (!r || !dx) return E_INVALIDARG; memcpy(dx, r->adv, r->n * sizeof(int)); return S_OK; }
HRESULT WINAPI ScriptStringValidate(SCRIPT_STRING_ANALYSIS p) { return S_OK; }
HRESULT WINAPI ScriptStringCPtoX(SCRIPT_STRING_ANALYSIS p, int cp, BOOL dopo, int *x) { Riga *r = (Riga *)p; if (!r || !x) return E_INVALIDARG; int k = cp + (dopo ? 1 : 0), t = 0; for (int i = 0; i < k && i < r->n; i++) t += r->adv[i]; *x = t; return S_OK; }
HRESULT WINAPI ScriptStringXtoCP(SCRIPT_STRING_ANALYSIS p, int x, int *cp, int *dopo) { Riga *r = (Riga *)p; if (!r || !cp || !dopo) return E_INVALIDARG; if (x < 0) { *cp = -1; *dopo = 1; return S_OK; } int t = 0; for (int i = 0; i < r->n; i++) { if (x < t + r->adv[i]) { *cp = i; *dopo = x - t >= r->adv[i] / 2; return S_OK; } t += r->adv[i]; } *cp = r->n; *dopo = 0; return S_OK; }
HRESULT WINAPI ScriptStringOut(SCRIPT_STRING_ANALYSIS p, int x, int y, UINT f, const RECT *rc, int da, int a, BOOL spento) {
    Riga *r = (Riga *)p; if (!r) return E_INVALIDARG; if (!ExtTextOutW(r->dc, x, y, f | ETO_GLYPH_INDEX, rc, (LPCWSTR)r->g, r->n, r->adv)) return E_FAIL;
    if (a > da && !spento) { int x0 = 0, x1 = 0; ScriptStringCPtoX(p, da, FALSE, &x0); ScriptStringCPtoX(p, a - 1, TRUE, &x1); RECT s = { x + x0, y, x + x1, y + r->sz.cy }; InvertRect(r->dc, &s); }
    return S_OK;
}
