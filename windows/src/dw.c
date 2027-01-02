// DirectWrite: famiglie, caratteri e misure presi dagli stessi file di GDI; e Direct2D disegnato sul contesto GDI.
#define CINTERFACE
#include "gui.h"
#include <initguid.h>
#include <d2d1.h>
#include <dwrite.h>
#include "dw_vuoti.h"
#pragma GCC diagnostic ignored "-Woverride-init"
extern double sqrt(double), fabs(double);

// Ogni oggetto comincia cosi': tabella dei metodi, riferimenti, che cosa fare quando finisce.
typedef struct { const void *v; LONG refs; u32 id, id2; void (*fine)(void *); } Og;
static HRESULT STDMETHODCALLTYPE og_qi(void *t, REFIID i, void **o) { Og *g = t; if (!i->Data1 || i->Data1 == g->id || i->Data1 == g->id2) { InterlockedIncrement(&g->refs); *o = t; return S_OK; } *o = 0; return E_NOINTERFACE; }
static ULONG STDMETHODCALLTYPE og_add(void *t) { return InterlockedIncrement(&((Og *)t)->refs); }
static ULONG STDMETHODCALLTYPE og_rel(void *t) { Og *g = t; ULONG r = InterlockedDecrement(&g->refs); if (!r) { if (g->fine) g->fine(t); xfree(t); } return r; }
static void *og(SIZE_T n, const void *v, u32 id, u32 id2, void (*fine)(void *)) { Og *g = xalloc(n); g->v = v; g->refs = 1; g->id = id; g->id2 = id2; g->fine = fine; return g; }
#define BASE(P) P.QueryInterface = (void *)og_qi, P.AddRef = (void *)og_add, P.Release = (void *)og_rel
#define ST STDMETHODCALLTYPE
#define SELF(T) T *t = (void *)This

// ---------------- carattere (IDWriteFontFace) ----------------
typedef struct { Og g; Face *f; int bold, ital; } Fc; static const IDWriteFontFaceVtbl fc_v;
static IDWriteFontFace *fc_new(Face *f, int bold, int ital) { Fc *t = og(sizeof *t, &fc_v, IID_IDWriteFontFace.Data1, 0, 0); t->f = f; t->bold = bold; t->ital = ital; return (void *)t; }
static void misure(Face *f, DWRITE_FONT_METRICS *m) { Misure q; face_misure(f, &q); *m = (DWRITE_FONT_METRICS) { q.upm, q.asc, q.desc, q.gap, q.cap, q.xh, q.upos, q.uspess, q.spos, q.sspess }; }
static DWRITE_FONT_FACE_TYPE ST fc_type(IDWriteFontFace *This) { return DWRITE_FONT_FACE_TYPE_TRUETYPE; } static UINT32 ST fc_index(IDWriteFontFace *This) { return 0; } static WINBOOL ST fc_sym(IDWriteFontFace *This) { return FALSE; }
static DWRITE_FONT_SIMULATIONS ST fc_sim(IDWriteFontFace *This) { SELF(Fc); Misure q; face_misure(t->f, &q); return (t->bold && !q.bold ? DWRITE_FONT_SIMULATIONS_BOLD : 0) | (t->ital && !q.ital ? DWRITE_FONT_SIMULATIONS_OBLIQUE : 0); }
static void ST fc_met(IDWriteFontFace *This, DWRITE_FONT_METRICS *m) { misure(((Fc *)This)->f, m); } static UINT16 ST fc_ng(IDWriteFontFace *This) { Misure q; face_misure(((Fc *)This)->f, &q); return q.ng; }
static HRESULT ST fc_gm(IDWriteFontFace *This, const UINT16 *g, UINT32 n, DWRITE_GLYPH_METRICS *m, WINBOOL side) {
    SELF(Fc); Misure q; face_misure(t->f, &q); for (UINT32 i = 0; i < n; i++) { int a, b[4]; face_segno(t->f, g[i], &a, b); m[i] = (DWRITE_GLYPH_METRICS) { b[0], a, a - b[2], q.asc - b[3], q.asc + q.desc, b[1] + q.desc, q.asc }; } return S_OK;
}
static HRESULT ST fc_gi(IDWriteFontFace *This, const UINT32 *c, UINT32 n, UINT16 *g) { SELF(Fc); for (UINT32 i = 0; i < n; i++) g[i] = face_indice(t->f, c[i]); return S_OK; }
static HRESULT ST fc_tab(IDWriteFontFace *This, UINT32 tag, const void **d, UINT32 *n, void **x, WINBOOL *e) { u32 k = 0; *d = face_tabella(((Fc *)This)->f, tag, &k); *n = k; *x = 0; *e = *d != 0; return S_OK; } static void ST fc_rtab(IDWriteFontFace *This, void *x) {}
static HRESULT ST fc_mode(IDWriteFontFace *This, FLOAT e, FLOAT p, DWRITE_MEASURING_MODE m, IDWriteRenderingParams *r, DWRITE_RENDERING_MODE *o) { *o = DWRITE_RENDERING_MODE_CLEARTYPE_NATURAL_SYMMETRIC; return S_OK; }
static HRESULT ST fc_gmet(IDWriteFontFace *This, FLOAT e, FLOAT p, const DWRITE_MATRIX *x, DWRITE_FONT_METRICS *m) { fc_met(This, m); return S_OK; } static HRESULT ST fc_ggm(IDWriteFontFace *This, FLOAT e, FLOAT p, const DWRITE_MATRIX *x, WINBOOL nat, const UINT16 *g, UINT32 n, DWRITE_GLYPH_METRICS *m, WINBOOL s) { return fc_gm(This, g, n, m, s); }
typedef struct { ID2D1SimplifiedGeometrySink *s; int aperta; FLOAT x, y; } Cn;
static void cn_tratto(void *x, const float *v, int n) {
    Cn *c = x; if (!c->aperta || v[0] != c->x || v[1] != c->y) { if (c->aperta) c->s->lpVtbl->EndFigure(c->s, D2D1_FIGURE_END_CLOSED); D2D1_POINT_2F p = { v[0], v[1] }; c->s->lpVtbl->BeginFigure(c->s, p, D2D1_FIGURE_BEGIN_FILLED); c->aperta = 1; }
    if (n == 4) { D2D1_POINT_2F p = { v[2], v[3] }; c->s->lpVtbl->AddLines(c->s, &p, 1); } else { D2D1_BEZIER_SEGMENT b = { { v[0] + (v[2] - v[0]) * 2 / 3, v[1] + (v[3] - v[1]) * 2 / 3 }, { v[4] + (v[2] - v[4]) * 2 / 3, v[5] + (v[3] - v[5]) * 2 / 3 }, { v[4], v[5] } }; c->s->lpVtbl->AddBeziers(c->s, &b, 1); }
    c->x = v[n - 2]; c->y = v[n - 1];
}
static HRESULT ST fc_out(IDWriteFontFace *This, FLOAT em, const UINT16 *g, const FLOAT *ad, const DWRITE_GLYPH_OFFSET *of, UINT32 n, WINBOOL side, WINBOOL rtl, IDWriteGeometrySink *s) {
    SELF(Fc); Misure q; face_misure(t->f, &q); FLOAT e = em / q.upm, x = 0, o = t->ital && !q.ital ? .21f * e : 0; Cn c = { (void *)s }; c.s->lpVtbl->SetFillMode(c.s, D2D1_FILL_MODE_WINDING);
    for (UINT32 i = 0; i < n; i++) { int a, b[4]; face_segno(t->f, g[i], &a, b); FLOAT w = ad ? ad[i] : a * e; if (rtl) x -= w; FLOAT X = x + (of ? (rtl ? -1 : 1) * of[i].advanceOffset : 0), Y = of ? -of[i].ascenderOffset : 0; FLOAT m[6] = { e, 0, o, -e, X, Y }; if (side) { m[0] = 0; m[1] = e; m[2] = e; m[3] = 0; } face_contorno(t->f, g[i], m, cn_tratto, &c); if (!rtl) x += w; }
    if (c.aperta) c.s->lpVtbl->EndFigure(c.s, D2D1_FIGURE_END_CLOSED); return S_OK;
}
static const IDWriteFontFaceVtbl fc_v = { VUOTI_IDWriteFontFace, BASE(), .GetType = fc_type, .GetIndex = fc_index, .GetSimulations = fc_sim, .IsSymbolFont = fc_sym, .GetMetrics = fc_met, .GetGlyphCount = fc_ng, .GetDesignGlyphMetrics = fc_gm, .GetGlyphIndices = fc_gi, .TryGetFontTable = fc_tab, .ReleaseFontTable = fc_rtab, .GetRecommendedRenderingMode = fc_mode, .GetGdiCompatibleMetrics = fc_gmet, .GetGdiCompatibleGlyphMetrics = fc_ggm, .GetGlyphRunOutline = fc_out };
static Real *lf_real(const LOGFONTW *l) { Font f = { { 0 } }; f.lf = *l; return font_real(&f); }

// ---------------- nomi, famiglie, raccolta ----------------
typedef struct { Og g; WCHAR s[64]; } Nm; static const IDWriteLocalizedStringsVtbl nm_v;
static IDWriteLocalizedStrings *nm_new(const WCHAR *s) { Nm *t = og(sizeof *t, &nm_v, IID_IDWriteLocalizedStrings.Data1, 0, 0); lstrcpynW(t->s, s, 64); return (void *)t; }
static UINT32 ST nm_n(IDWriteLocalizedStrings *This) { return 1; } static HRESULT ST nm_find(IDWriteLocalizedStrings *This, const WCHAR *l, UINT32 *i, WINBOOL *e) { *e = !_wcsnicmp(l, L"en", 2); *i = *e ? 0 : ~0u; return S_OK; }
static HRESULT ST nm_ll(IDWriteLocalizedStrings *This, UINT32 i, UINT32 *n) { *n = 5; return i ? E_FAIL : S_OK; } static HRESULT ST nm_l(IDWriteLocalizedStrings *This, UINT32 i, WCHAR *b, UINT32 n) { if (i || n < 6) return E_INVALIDARG; wcscpy(b, L"en-us"); return S_OK; }
static HRESULT ST nm_sl(IDWriteLocalizedStrings *This, UINT32 i, UINT32 *n) { *n = wcslen(((Nm *)This)->s); return i ? E_FAIL : S_OK; } static HRESULT ST nm_s(IDWriteLocalizedStrings *This, UINT32 i, WCHAR *b, UINT32 n) { SELF(Nm); if (i || n <= wcslen(t->s)) return E_INVALIDARG; wcscpy(b, t->s); return S_OK; }
static const IDWriteLocalizedStringsVtbl nm_v = { VUOTI_IDWriteLocalizedStrings, BASE(), .GetCount = nm_n, .FindLocaleName = nm_find, .GetLocaleNameLength = nm_ll, .GetLocaleName = nm_l, .GetStringLength = nm_sl, .GetString = nm_s };

typedef struct { Og g; WCHAR n[33]; int bold, ital; } Fo; typedef struct { Og g; WCHAR n[33]; } Fm; static const IDWriteFontVtbl fo_v; static const IDWriteFontFamilyVtbl fm_v; static const IDWriteFontCollectionVtbl co_v; static Og g_co = { &co_v, 1 };
static IDWriteFont *fo_new(const WCHAR *n, int bold, int ital) { Fo *t = og(sizeof *t, &fo_v, IID_IDWriteFont.Data1, 0, 0); lstrcpynW(t->n, n, 33); t->bold = bold; t->ital = ital; return (void *)t; }
static IDWriteFontFamily *fm_new(const WCHAR *n) { Fm *t = og(sizeof *t, &fm_v, IID_IDWriteFontFamily.Data1, IID_IDWriteFontList.Data1, 0); lstrcpynW(t->n, n, 33); return (void *)t; }
static Real *fo_real(Fo *t) { LOGFONTW l = { -100 }; l.lfWeight = t->bold ? 700 : 400; l.lfItalic = t->ital; wcscpy(l.lfFaceName, t->n); return lf_real(&l); }
static HRESULT ST fo_fam(IDWriteFont *This, IDWriteFontFamily **o) { *o = fm_new(((Fo *)This)->n); return S_OK; } static DWRITE_FONT_WEIGHT ST fo_w(IDWriteFont *This) { return ((Fo *)This)->bold ? 700 : 400; } static DWRITE_FONT_STRETCH ST fo_st(IDWriteFont *This) { return DWRITE_FONT_STRETCH_NORMAL; } static DWRITE_FONT_STYLE ST fo_sty(IDWriteFont *This) { return ((Fo *)This)->ital ? DWRITE_FONT_STYLE_ITALIC : DWRITE_FONT_STYLE_NORMAL; }
static WINBOOL ST fo_sym(IDWriteFont *This) { return FALSE; } static HRESULT ST fo_names(IDWriteFont *This, IDWriteLocalizedStrings **o) { SELF(Fo); *o = nm_new(t->bold ? t->ital ? L"Bold Italic" : L"Bold" : t->ital ? L"Italic" : L"Regular"); return S_OK; }
static HRESULT ST fo_info(IDWriteFont *This, DWRITE_INFORMATIONAL_STRING_ID i, IDWriteLocalizedStrings **o, WINBOOL *e) { SELF(Fo); *o = 0; *e = i == DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES || i == DWRITE_INFORMATIONAL_STRING_WIN32_SUBFAMILY_NAMES; if (*e) { if (i == DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES) *o = nm_new(t->n); else fo_names(This, o); } return S_OK; }
static DWRITE_FONT_SIMULATIONS ST fo_sim(IDWriteFont *This) { return DWRITE_FONT_SIMULATIONS_NONE; } static void ST fo_met(IDWriteFont *This, DWRITE_FONT_METRICS *m) { misure(font_face(fo_real((Fo *)This)), m); } static HRESULT ST fo_has(IDWriteFont *This, UINT32 c, WINBOOL *e) { *e = face_indice(font_face(fo_real((Fo *)This)), c) != 0; return S_OK; }
static HRESULT ST fo_face(IDWriteFont *This, IDWriteFontFace **o) { SELF(Fo); *o = fc_new(font_face(fo_real(t)), t->bold, t->ital); return S_OK; }
static const IDWriteFontVtbl fo_v = { VUOTI_IDWriteFont, BASE(), .GetFontFamily = fo_fam, .GetWeight = fo_w, .GetStretch = fo_st, .GetStyle = fo_sty, .IsSymbolFont = fo_sym, .GetFaceNames = fo_names, .GetInformationalStrings = fo_info, .GetSimulations = fo_sim, .GetMetrics = fo_met, .HasCharacter = fo_has, .CreateFontFace = fo_face };
static HRESULT ST fm_co(IDWriteFontFamily *This, IDWriteFontCollection **o) { InterlockedIncrement(&g_co.refs); *o = (void *)&g_co; return S_OK; } static UINT32 ST fm_n(IDWriteFontFamily *This) { return 4; } static HRESULT ST fm_get(IDWriteFontFamily *This, UINT32 i, IDWriteFont **o) { *o = 0; if (i > 3) return E_INVALIDARG; *o = fo_new(((Fm *)This)->n, i & 1, i >> 1); return S_OK; }
static HRESULT ST fm_names(IDWriteFontFamily *This, IDWriteLocalizedStrings **o) { *o = nm_new(((Fm *)This)->n); return S_OK; } static HRESULT ST fm_match(IDWriteFontFamily *This, DWRITE_FONT_WEIGHT w, DWRITE_FONT_STRETCH s, DWRITE_FONT_STYLE y, IDWriteFont **o) { *o = fo_new(((Fm *)This)->n, w >= 600, y != DWRITE_FONT_STYLE_NORMAL); return S_OK; }
static HRESULT ST fm_all(IDWriteFontFamily *This, DWRITE_FONT_WEIGHT w, DWRITE_FONT_STRETCH s, DWRITE_FONT_STYLE y, IDWriteFontList **o) { og_add(This); *o = (void *)This; return S_OK; }
static const IDWriteFontFamilyVtbl fm_v = { VUOTI_IDWriteFontFamily, BASE(), .GetFontCollection = fm_co, .GetFontCount = fm_n, .GetFont = fm_get, .GetFamilyNames = fm_names, .GetFirstMatchingFont = fm_match, .GetMatchingFonts = fm_all };
static UINT32 ST co_n(IDWriteFontCollection *This) { return osu_nfam(); } static HRESULT ST co_get(IDWriteFontCollection *This, UINT32 i, IDWriteFontFamily **o) { *o = 0; const WCHAR *n = osu_famiglia(i); if (!n) return E_INVALIDARG; *o = fm_new(n); return S_OK; }
static HRESULT ST co_find(IDWriteFontCollection *This, const WCHAR *n, UINT32 *o, WINBOOL *e) { *e = FALSE; *o = ~0u; const WCHAR *q; for (int i = 0; (q = osu_famiglia(i)); i++) if (!_wcsicmp(n, q)) { *o = i; *e = TRUE; break; } return S_OK; }
static const WCHAR *fc_fam(Fc *f) { if (face_nome(f->f)) return face_nome(f->f); Misure q; face_misure(f->f, &q); return q.mono ? L"Courier New" : L"Arial"; } static HRESULT ST co_from(IDWriteFontCollection *This, IDWriteFontFace *f, IDWriteFont **o) { Fc *c = (void *)f; *o = fo_new(fc_fam(c), c->bold, c->ital); return S_OK; }
static const IDWriteFontCollectionVtbl co_v = { VUOTI_IDWriteFontCollection, .QueryInterface = (void *)og_qi, .AddRef = (void *)og_add, .Release = (void *)og_rel, .GetFontFamilyCount = co_n, .GetFontFamily = co_get, .FindFamilyName = co_find, .GetFontFromFontFace = co_from };

// ---------------- ponte con GDI e fabbrica ----------------
typedef struct { Og g; FLOAT gamma, contr, ct; DWRITE_PIXEL_GEOMETRY geo; DWRITE_RENDERING_MODE mode; } Rp_; static FLOAT ST rp_g(IDWriteRenderingParams *This) { return ((Rp_ *)This)->gamma; } static FLOAT ST rp_c(IDWriteRenderingParams *This) { return ((Rp_ *)This)->contr; } static FLOAT ST rp_l(IDWriteRenderingParams *This) { return ((Rp_ *)This)->ct; } static DWRITE_PIXEL_GEOMETRY ST rp_p(IDWriteRenderingParams *This) { return ((Rp_ *)This)->geo; } static DWRITE_RENDERING_MODE ST rp_m(IDWriteRenderingParams *This) { return ((Rp_ *)This)->mode; }
static const IDWriteRenderingParamsVtbl rp_v = { BASE(), .GetGamma = rp_g, .GetEnhancedContrast = rp_c, .GetClearTypeLevel = rp_l, .GetPixelGeometry = rp_p, .GetRenderingMode = rp_m };
static HRESULT ST fa_crp(IDWriteFactory *This, FLOAT g, FLOAT c, FLOAT l, DWRITE_PIXEL_GEOMETRY p, DWRITE_RENDERING_MODE m, IDWriteRenderingParams **o) { Rp_ *t = og(sizeof *t, &rp_v, IID_IDWriteRenderingParams.Data1, 0, 0); t->gamma = g; t->contr = c; t->ct = l; t->geo = p; t->mode = m; *o = (void *)t; return S_OK; }
static HRESULT ST fa_rp(IDWriteFactory *This, IDWriteRenderingParams **o) { return fa_crp(This, 1.8f, 0.5f, 0, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE_DEFAULT, o); } static HRESULT ST fa_mrp(IDWriteFactory *This, HMONITOR m, IDWriteRenderingParams **o) { return fa_rp(This, o); }
static HRESULT ST gi_lf(IDWriteGdiInterop *This, const LOGFONTW *l, IDWriteFont **o) { *o = fo_new(l->lfFaceName, l->lfWeight >= 600, l->lfItalic); return S_OK; }
static HRESULT ST gi_hdc(IDWriteGdiInterop *This, HDC h, IDWriteFontFace **o) { *o = 0; LOGFONTW l; HGDIOBJ f = GetCurrentObject(h, OBJ_FONT); if (!f || !GetObjectW(f, sizeof l, &l)) return E_FAIL; Real *r = lf_real(&l); *o = fc_new(font_face(r), l.lfWeight >= 600, !!l.lfItalic); return S_OK; }
static HRESULT ST gi_tolf(IDWriteGdiInterop *This, IDWriteFont *f, LOGFONTW *l, WINBOOL *s) { Fo *t = (void *)f; memset(l, 0, sizeof *l); wcscpy(l->lfFaceName, t->n); l->lfWeight = t->bold ? 700 : 400; l->lfItalic = t->ital; *s = TRUE; return S_OK; }
static HRESULT ST gi_facelf(IDWriteGdiInterop *This, IDWriteFontFace *f, LOGFONTW *l) { Fc *t = (void *)f; memset(l, 0, sizeof *l); wcscpy(l->lfFaceName, fc_fam(t)); l->lfWeight = t->bold ? 700 : 400; l->lfItalic = t->ital; return S_OK; }
static const IDWriteGdiInteropVtbl gi_v = { VUOTI_IDWriteGdiInterop, BASE(), .CreateFontFromLOGFONT = gi_lf, .CreateFontFaceFromHdc = gi_hdc, .ConvertFontToLOGFONT = gi_tolf, .ConvertFontFaceToLOGFONT = gi_facelf }; static Og g_gi = { &gi_v, 1 };
static HRESULT ST fa_gi(IDWriteFactory *This, IDWriteGdiInterop **o) { InterlockedIncrement(&g_gi.refs); *o = (void *)&g_gi; return S_OK; } static HRESULT ST fa_co(IDWriteFactory *This, IDWriteFontCollection **o, WINBOOL u) { return fm_co(0, o); } static HRESULT ST fa_ok(IDWriteFactory *This, void *l) { return S_OK; }
// Maschera di una riga di segni: un byte per punto (senza sfumature) o tre uguali (ClearType, qui sempre in grigio).
typedef struct { Og g; RECT r; u8 *a; int alias; } An;
static HRESULT ST an_box(IDWriteGlyphRunAnalysis *This, DWRITE_TEXTURE_TYPE k, RECT *r) { SELF(An); *r = (k == DWRITE_TEXTURE_ALIASED_1x1) == t->alias ? t->r : R_(0, 0, 0, 0); return S_OK; }
static HRESULT ST an_tex(IDWriteGlyphRunAnalysis *This, DWRITE_TEXTURE_TYPE k, const RECT *b, BYTE *o, UINT32 n) {
    SELF(An); int w = b->right - b->left, h = b->bottom - b->top, c = k == DWRITE_TEXTURE_ALIASED_1x1 ? 1 : 3; if (w <= 0 || h <= 0) return S_OK; if (n < (UINT32)(w * h * c)) return HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER); memset(o, 0, w * h * c); if ((c == 1) != t->alias) return 0x8898500F;
    RECT q; if (!isect(&q, b, &t->r)) return S_OK; int W = t->r.right - t->r.left; for (int y = q.top; y < q.bottom; y++) for (int x = q.left; x < q.right; x++) { u8 v = t->a[(y - t->r.top) * W + x - t->r.left]; BYTE *p = o + ((y - b->top) * w + x - b->left) * c; if (c == 1) *p = v > 127 ? 255 : 0; else p[0] = p[1] = p[2] = v; } return S_OK;
}
static HRESULT ST an_par(IDWriteGlyphRunAnalysis *This, IDWriteRenderingParams *p, FLOAT *g, FLOAT *c, FLOAT *l) { *g = 1.8f; *c = .5f; *l = 0; return S_OK; } static void an_fine(void *x) { xfree(((An *)x)->a); }
static const IDWriteGlyphRunAnalysisVtbl an_v = { VUOTI_IDWriteGlyphRunAnalysis, BASE(), .GetAlphaTextureBounds = an_box, .CreateAlphaTexture = an_tex, .GetAlphaBlendParams = an_par };
static HRESULT ST fa_an(IDWriteFactory *This, const DWRITE_GLYPH_RUN *r, FLOAT s, const DWRITE_MATRIX *mx, DWRITE_RENDERING_MODE mode, DWRITE_MEASURING_MODE mm, FLOAT bx, FLOAT by, IDWriteGlyphRunAnalysis **o) {
    An *t = og(sizeof *t, &an_v, IID_IDWriteGlyphRunAnalysis.Data1, 0, an_fine); t->alias = mode == DWRITE_RENDERING_MODE_ALIASED; *o = (void *)t; Fc *f = (void *)r->fontFace; Misure q; face_misure(f->f, &q); FLOAT m[6] = { 1, 0, 0, 1, 0, 0 }; if (mx) memcpy(m, mx, sizeof m); FLOAT e = r->fontEmSize / q.upm, ob = f->ital && !q.ital ? .21f : 0, x = 0; int n = r->glyphCount; if (!n) return S_OK;
    Glyph **g = xmalloc(n * sizeof *g); int *xy = xmalloc(n * 8), prima = 1;
    for (int i = 0; i < n; i++) {
        int a, bb[4]; face_segno(f->f, r->glyphIndices[i], &a, bb); FLOAT w = r->glyphAdvances ? r->glyphAdvances[i] : a * e; if (r->bidiLevel & 1) x -= w; FLOAT u = x + (r->glyphOffsets ? (r->bidiLevel & 1 ? -1 : 1) * r->glyphOffsets[i].advanceOffset : 0), v = r->glyphOffsets ? -r->glyphOffsets[i].ascenderOffset : 0, X = (u * m[0] + v * m[2] + m[4]) * s + bx, Y = (u * m[1] + v * m[3] + m[5]) * s + by; int ix = (int)X - (X < 0), iy = (int)Y - (Y < 0); xy[i * 2] = ix; xy[i * 2 + 1] = iy;
        FLOAT k = e * s, M[6] = { k * m[0], k * m[1], k * (ob * m[0] - m[2]), k * (ob * m[1] - m[3]), X - ix, Y - iy }; if (r->isSideways) { M[0] = k * m[2]; M[1] = k * m[3]; M[2] = k * m[0]; M[3] = k * m[1]; } g[i] = segno_mat(f->f, r->glyphIndices[i], M, f->bold && !q.bold); if (!(r->bidiLevel & 1)) x += w;
        if (g[i]->a) { RECT c = { ix + g[i]->x, iy + g[i]->y, ix + g[i]->x + g[i]->w, iy + g[i]->y + g[i]->h }; if (prima) t->r = c, prima = 0; else t->r = R_(MINI(t->r.left, c.left), MINI(t->r.top, c.top), MAXI(t->r.right, c.right), MAXI(t->r.bottom, c.bottom)); }
    }
    int W = t->r.right - t->r.left, H = t->r.bottom - t->r.top; if (W > 0 && H > 0 && W < 20000 && H < 20000) { t->a = xalloc((SIZE_T)W * H); for (int i = 0; i < n; i++) if (g[i]->a) for (int y = 0; y < g[i]->h; y++) for (int c = 0; c < g[i]->w; c++) { u8 *p = &t->a[(SIZE_T)(y + g[i]->y + xy[i * 2 + 1] - t->r.top) * W + c + g[i]->x + xy[i * 2] - t->r.left]; *p = MAXI(*p, g[i]->a[y * g[i]->w + c]); } } else t->r = R_(0, 0, 0, 0);
    for (int i = 0; i < n; i++) { xfree(g[i]->a); xfree(g[i]); } xfree(g); xfree(xy); return S_OK;
}
// File di caratteri che il programma porta con se': dal disco o da un suo lettore.
typedef struct { Og g; void *prima; int n; IDWriteFontFileLoader *l; void *k; UINT32 nk; } Ff;
static void ff_fine(void *x) { Ff *t = x; if (t->l) t->l->lpVtbl->Release(t->l); xfree(t->k); if (t->prima) font_togli(t->prima); }
static HRESULT ST ff_key(IDWriteFontFile *This, const void **k, UINT32 *n) { SELF(Ff); *k = t->k; *n = t->nk; return S_OK; } static HRESULT ST ff_l(IDWriteFontFile *This, IDWriteFontFileLoader **o) { SELF(Ff); if (!(*o = t->l)) return E_FAIL; t->l->lpVtbl->AddRef(t->l); return S_OK; }
static HRESULT ST ff_an(IDWriteFontFile *This, WINBOOL *ok, DWRITE_FONT_FILE_TYPE *a, DWRITE_FONT_FACE_TYPE *b, UINT32 *n) { SELF(Ff); *ok = t->n > 0; *n = t->n; u32 l = 0; if (t->n) face_tabella(face_da(t->prima, 0), 0x20464643, &l); if (a) *a = !t->n ? DWRITE_FONT_FILE_TYPE_UNKNOWN : l ? DWRITE_FONT_FILE_TYPE_CFF : t->n > 1 ? DWRITE_FONT_FILE_TYPE_TRUETYPE_COLLECTION : DWRITE_FONT_FILE_TYPE_TRUETYPE; if (b) *b = !t->n ? DWRITE_FONT_FACE_TYPE_UNKNOWN : l ? DWRITE_FONT_FACE_TYPE_CFF : t->n > 1 ? DWRITE_FONT_FACE_TYPE_TRUETYPE_COLLECTION : DWRITE_FONT_FACE_TYPE_TRUETYPE; return S_OK; }
static const IDWriteFontFileVtbl ff_v = { BASE(), .GetReferenceKey = ff_key, .GetLoader = ff_l, .Analyze = ff_an };
static Ff *ff_new(const void *k, UINT32 n) { Ff *t = og(sizeof *t, &ff_v, IID_IDWriteFontFile.Data1, 0, ff_fine); t->k = xmalloc(n + 1); memcpy(t->k, k, n); t->nk = n; return t; }
static HRESULT ST fa_cus(IDWriteFactory *This, const void *k, UINT32 n, IDWriteFontFileLoader *l, IDWriteFontFile **o) {
    *o = 0; IDWriteFontFileStream *s = 0; HRESULT h = l->lpVtbl->CreateStreamFromKey(l, k, n, &s); if (FAILED(h) || !s) return FAILED(h) ? h : E_FAIL; UINT64 z = 0; const void *p = 0; void *x = 0; h = s->lpVtbl->GetFileSize(s, &z); if (!h && z && z < 1u << 30) h = s->lpVtbl->ReadFileFragment(s, &p, 0, z, &x); else if (!h) h = E_FAIL;
    if (!h) { Ff *t = ff_new(k, n); t->l = l; l->lpVtbl->AddRef(l); u8 *d = xmalloc(z); memcpy(d, p, z); t->n = font_aggiungi(d, z, &t->prima); if (!t->n) xfree(d); s->lpVtbl->ReleaseFileFragment(s, x); *o = (void *)t; } s->lpVtbl->Release(s); return h;
}
static HRESULT ST fa_file(IDWriteFactory *This, const WCHAR *p, const FILETIME *w, IDWriteFontFile **o) { *o = 0; HANDLE f = CreateFileW(p, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0); if (f == INVALID_HANDLE_VALUE) return HRESULT_FROM_WIN32(GetLastError()); DWORD z = GetFileSize(f, 0), l = 0; u8 *d = xmalloc(z); ReadFile(f, d, z, &l, 0); CloseHandle(f); Ff *t = ff_new(p, (wcslen(p) + 1) * 2); t->n = font_aggiungi(d, l, &t->prima); if (!t->n) xfree(d); *o = (void *)t; return S_OK; }
static HRESULT ST fa_face(IDWriteFactory *This, DWRITE_FONT_FACE_TYPE k, UINT32 n, IDWriteFontFile *const *f, UINT32 i, DWRITE_FONT_SIMULATIONS s, IDWriteFontFace **o) { *o = 0; if (!n || !f || !f[0]) return E_INVALIDARG; Ff *t = (void *)f[0]; Face *c = t->g.v == &ff_v && t->n ? face_da(t->prima, i) : 0; if (!c) return 0x88985000; Misure q; face_misure(c, &q); *o = fc_new(c, q.bold || s & DWRITE_FONT_SIMULATIONS_BOLD, q.ital || s & DWRITE_FONT_SIMULATIONS_OBLIQUE); return S_OK; }
static const IDWriteFactoryVtbl fa_v = { VUOTI_IDWriteFactory, BASE(), .CreateFontFileReference = fa_file, .CreateCustomFontFileReference = fa_cus, .CreateFontFace = fa_face, .GetSystemFontCollection = fa_co, .CreateGlyphRunAnalysis = fa_an, .CreateRenderingParams = fa_rp, .CreateMonitorRenderingParams = fa_mrp, .CreateCustomRenderingParams = fa_crp, .GetGdiInterop = fa_gi, .RegisterFontCollectionLoader = (void *)fa_ok, .UnregisterFontCollectionLoader = (void *)fa_ok, .RegisterFontFileLoader = (void *)fa_ok, .UnregisterFontFileLoader = (void *)fa_ok };
HRESULT WINAPI DWriteCreateFactory(DWRITE_FACTORY_TYPE k, REFIID i, IUnknown **o) { static Og f; if (!f.v) { g_co.id = IID_IDWriteFontCollection.Data1; g_gi.id = IID_IDWriteGdiInterop.Data1; f.id = IID_IDWriteFactory.Data1; f.refs = 1; f.v = &fa_v; } return og_qi(&f, i, (void **)o); }

// ---------------- Direct2D su un contesto GDI ----------------
typedef struct { Og g; D2D1_COLOR_F c; FLOAT op; D2D1_MATRIX_3X2_F m; } Pn_; // pennello di un colore solo
static void ST pn_op(ID2D1Brush *This, FLOAT o) { ((Pn_ *)This)->op = o; } static FLOAT ST pn_gop(ID2D1Brush *This) { return ((Pn_ *)This)->op; } static void ST pn_tr(ID2D1Brush *This, const D2D1_MATRIX_3X2_F *m) { ((Pn_ *)This)->m = *m; } static void ST pn_gtr(ID2D1Brush *This, D2D1_MATRIX_3X2_F *m) { *m = ((Pn_ *)This)->m; }
static void ST pn_col(ID2D1SolidColorBrush *This, const D2D1_COLOR_F *c) { ((Pn_ *)This)->c = *c; } 
static const ID2D1SolidColorBrushVtbl pn_v = { VUOTI_ID2D1SolidColorBrush, BASE(.Base.Base.Base), .Base.SetOpacity = pn_op, .Base.GetOpacity = pn_gop, .Base.SetTransform = pn_tr, .Base.GetTransform = pn_gtr, .SetColor = pn_col };
static u32 com(FLOAT v) { return v <= 0 ? 0 : v >= 1 ? 255 : (u32)(v * 255 + .5f); }
static u32 argb(ID2D1Brush *b) { Pn_ *p = (void *)b; if (!p || p->g.v != &pn_v) return 0xFF000000; return com(p->c.a * p->op) << 24 | com(p->c.r) << 16 | com(p->c.g) << 8 | com(p->c.b); }

typedef struct { Og g; HDC dc; RECT r; D2D1_MATRIX_3X2_F m; FLOAT dpi; int aa, taa; IDWriteRenderingParams *rp; int nc; RECT cl[32]; u64 t1, t2; ID2D1Factory *fa; D2D1_PIXEL_FORMAT pf; void *gp; u32 *wic; int ww, wh, solo; void *wb; } Rt;
static const D2D1_MATRIX_3X2_F UNO = { 1, 0, 0, 1, 0, 0 };
#define MM(t) ((const FLOAT *)&(t)->m)
static int inf(FLOAT x) { int i = (int)x; return i > x ? i - 1 : i; } static int vic(FLOAT x) { return inf(x + .5f); }
static RECT limite(Rt *t) { RECT r = t->r; if (t->nc && t->nc <= 32) isect(&r, &r, &t->cl[t->nc - 1]); return r; }
static void punto(Rt *t, FLOAT x, FLOAT y, FLOAT *X, FLOAT *Y) { const FLOAT *m = MM(t), s = t->dpi / 96; *X = (x * m[0] + y * m[2] + m[4]) * s; *Y = (x * m[1] + y * m[3] + m[5]) * s; }
static void ST rt_dgr(ID2D1RenderTarget *This, D2D1_POINT_2F p, const DWRITE_GLYPH_RUN *r, ID2D1Brush *b, DWRITE_MEASURING_MODE k) {
    SELF(Rt); Fc *f = (void *)r->fontFace; if (!t->dc || !f || !r->glyphCount) return; const FLOAT *m = MM(t); FLOAT s = t->dpi / 96, x = p.x, y = p.y; Misure q; face_misure(f->f, &q); u32 c = argb(b); if (t->solo) c = 0xFF000000 | (c >> 24) * 0x010101; /* sull'immagine di sola trasparenza si disegna la copertura in grigio */ int n = r->glyphCount, libera = 0;
    int dritto = fabs(m[1]) < 1e-4 && fabs(m[2]) < 1e-4 && m[0] > 0 && fabs(m[0] - m[3]) < 1e-3 * m[0] && !r->isSideways && r->fontEmSize > 0; Glyph **g = xmalloc(n * sizeof *g); int *xy = xmalloc(n * 8); Real *re = dritto ? face_real(f->f, r->fontEmSize * m[0] * s, f->bold, f->ital) : 0;
    for (int i = 0; i < n; i++) {
        int a, bb[4]; face_segno(f->f, r->glyphIndices[i], &a, bb); FLOAT ad = r->glyphAdvances ? r->glyphAdvances[i] : a * r->fontEmSize / q.upm; if (r->bidiLevel & 1) x -= ad;
        FLOAT gx = x + (r->glyphOffsets ? (r->bidiLevel & 1 ? -1 : 1) * r->glyphOffsets[i].advanceOffset : 0), gy = y - (r->glyphOffsets ? r->glyphOffsets[i].ascenderOffset : 0), X, Y; punto(t, gx, gy, &X, &Y); xy[i * 2] = vic(X); xy[i * 2 + 1] = vic(Y);
        if (dritto) g[i] = glyph(re, GI | r->glyphIndices[i]); else { FLOAT e = r->fontEmSize / q.upm * s, o = f->ital && !q.ital ? .21f : 0; FLOAT M[6] = { e * m[0], e * m[1], e * (o * m[0] - m[2]), e * (o * m[1] - m[3]), X - xy[i * 2], Y - xy[i * 2 + 1] }; if (r->isSideways) { FLOAT u = M[0], v = M[1]; M[0] = -M[2]; M[1] = -M[3]; M[2] = u; M[3] = v; } g[i] = segno_mat(f->f, r->glyphIndices[i], M, f->bold && !q.bold); libera = 1; }
        if (!(r->bidiLevel & 1)) x += ad;
    }
    RECT l = limite(t); dc_segni(t->dc, &l, t->r.left, t->r.top, g, xy, n, c | 0xFF000000, c >> 24); if (libera) for (int i = 0; i < n; i++) { xfree(g[i]->a); xfree(g[i]); } xfree(g); xfree(xy);
}
// Il resto del disegno passa da GDI+.
int WINAPI GdipCreateFromHDC(HDC, void **); int WINAPI GdipDeleteGraphics(void *); int WINAPI GdipCreateSolidFill(u32, void **); int WINAPI GdipDeleteBrush(void *); int WINAPI GdipFillRectangle(void *, void *, FLOAT, FLOAT, FLOAT, FLOAT); int WINAPI GdipSetSmoothingMode(void *, int); int WINAPI GdipSetClipRectI(void *, int, int, int, int, int); int WINAPI GdipCreatePen1(u32, FLOAT, int, void **); int WINAPI GdipDeletePen(void *); int WINAPI GdipDrawLine(void *, void *, FLOAT, FLOAT, FLOAT, FLOAT); int WINAPI GdipDrawRectangle(void *, void *, FLOAT, FLOAT, FLOAT, FLOAT); int WINAPI GdipFillEllipse(void *, void *, FLOAT, FLOAT, FLOAT, FLOAT); int WINAPI GdipDrawEllipse(void *, void *, FLOAT, FLOAT, FLOAT, FLOAT); int WINAPI GdipCreateMatrix2(FLOAT, FLOAT, FLOAT, FLOAT, FLOAT, FLOAT, void **); int WINAPI GdipSetWorldTransform(void *, void *); int WINAPI GdipDeleteMatrix(void *); int WINAPI GdipSetPixelOffsetMode(void *, int);
static void *gp_da(Rt *t) { void *g = 0, *m; if (!t->dc || GdipCreateFromHDC(t->dc, &g)) return 0; RECT l = limite(t); GdipSetClipRectI(g, l.left, l.top, l.right - l.left, l.bottom - l.top, 0); GdipSetSmoothingMode(g, t->aa ? 3 : 4); GdipSetPixelOffsetMode(g, 4); FLOAT s = t->dpi / 96; const FLOAT *q = MM(t); GdipCreateMatrix2(q[0] * s, q[1] * s, q[2] * s, q[3] * s, q[4] * s + t->r.left, q[5] * s + t->r.top, &m); GdipSetWorldTransform(g, m); GdipDeleteMatrix(m); return g; }
#define CON_PENNELLO(X) SELF(Rt); void *g = gp_da(t), *p = 0; if (!g) return; GdipCreateSolidFill(argb(brush), &p); X; GdipDeleteBrush(p); GdipDeleteGraphics(g)
#define CON_PENNA(X) SELF(Rt); void *g = gp_da(t), *p = 0; if (!g) return; GdipCreatePen1(argb(brush), w, 2, &p); X; GdipDeletePen(p); GdipDeleteGraphics(g)
static void ST rt_fr(ID2D1RenderTarget *This, const D2D1_RECT_F *r, ID2D1Brush *brush) { CON_PENNELLO(GdipFillRectangle(g, p, r->left, r->top, r->right - r->left, r->bottom - r->top)); }
static void ST rt_dr(ID2D1RenderTarget *This, const D2D1_RECT_F *r, ID2D1Brush *brush, FLOAT w, ID2D1StrokeStyle *s) { CON_PENNA(GdipDrawRectangle(g, p, r->left, r->top, r->right - r->left, r->bottom - r->top)); }
static void ST rt_dl(ID2D1RenderTarget *This, D2D1_POINT_2F a, D2D1_POINT_2F b, ID2D1Brush *brush, FLOAT w, ID2D1StrokeStyle *s) { CON_PENNA(GdipDrawLine(g, p, a.x, a.y, b.x, b.y)); }
static void ST rt_fe(ID2D1RenderTarget *This, const D2D1_ELLIPSE *e, ID2D1Brush *brush) { CON_PENNELLO(GdipFillEllipse(g, p, e->point.x - e->radiusX, e->point.y - e->radiusY, e->radiusX * 2, e->radiusY * 2)); }
static void ST rt_de(ID2D1RenderTarget *This, const D2D1_ELLIPSE *e, ID2D1Brush *brush, FLOAT w, ID2D1StrokeStyle *s) { CON_PENNA(GdipDrawEllipse(g, p, e->point.x - e->radiusX, e->point.y - e->radiusY, e->radiusX * 2, e->radiusY * 2)); }
static void ST rt_clear(ID2D1RenderTarget *This, const D2D1_COLOR_F *c) { SELF(Rt); if (!t->dc) return; RECT l = limite(t); HBRUSH b = CreateSolidBrush(c ? RGB(com(c->r), com(c->g), com(c->b)) : 0); FillRect(t->dc, &l, b); DeleteObject(b); }
static HRESULT ST rt_scb(ID2D1RenderTarget *This, const D2D1_COLOR_F *c, const D2D1_BRUSH_PROPERTIES *q, ID2D1SolidColorBrush **o) { Pn_ *p = og(sizeof *p, &pn_v, IID_ID2D1SolidColorBrush.Data1, IID_ID2D1Brush.Data1, 0); p->c = *c; p->op = q ? q->opacity : 1; p->m = q ? q->transform : UNO; *o = (void *)p; return S_OK; }
static void ST rt_st(ID2D1RenderTarget *This, const D2D1_MATRIX_3X2_F *m) { ((Rt *)This)->m = *m; } static void ST rt_gt(ID2D1RenderTarget *This, D2D1_MATRIX_3X2_F *m) { *m = ((Rt *)This)->m; }
static void ST rt_aa(ID2D1RenderTarget *This, D2D1_ANTIALIAS_MODE m) { ((Rt *)This)->aa = m; } static D2D1_ANTIALIAS_MODE ST rt_gaa(ID2D1RenderTarget *This) { return ((Rt *)This)->aa; } static void ST rt_taa(ID2D1RenderTarget *This, D2D1_TEXT_ANTIALIAS_MODE m) { ((Rt *)This)->taa = m; } static D2D1_TEXT_ANTIALIAS_MODE ST rt_gtaa(ID2D1RenderTarget *This) { return ((Rt *)This)->taa; }
static void ST rt_srp(ID2D1RenderTarget *This, IDWriteRenderingParams *p) { SELF(Rt); if (p) og_add(p); if (t->rp) og_rel(t->rp); t->rp = p; } static void ST rt_grp(ID2D1RenderTarget *This, IDWriteRenderingParams **p) { SELF(Rt); if ((*p = t->rp)) og_add(t->rp); }
static void ST rt_tags(ID2D1RenderTarget *This, D2D1_TAG a, D2D1_TAG b) { SELF(Rt); t->t1 = a; t->t2 = b; } static void ST rt_begin(ID2D1RenderTarget *This) {}
// Su un'immagine in memoria (WIC) il disegno GDI non scrive la trasparenza: la si ricava dal colore (formato premoltiplicato).
static HRESULT ST rt_end(ID2D1RenderTarget *This, D2D1_TAG *a, D2D1_TAG *b) { SELF(Rt); if (a) *a = 0; if (b) *b = 0; if (t->wic) { GdiFlush(); u32 *p = t->wic; int solo = t->solo; /* immagine di sola trasparenza: vale la copertura disegnata */ for (int i = t->ww * t->wh; i--; p++) { u32 v = *p, m = v & 255, g = v >> 8 & 255, r = v >> 16 & 255; if (g > m) m = g; if (r > m) m = r; if (solo || m > v >> 24) *p = (v & 0xFFFFFF) | m << 24; } } return S_OK; }
static void ST rt_pc(ID2D1RenderTarget *This, const D2D1_RECT_F *r, D2D1_ANTIALIAS_MODE a) { SELF(Rt); FLOAT x[4], y[4]; punto(t, r->left, r->top, x, y); punto(t, r->right, r->top, x + 1, y + 1); punto(t, r->left, r->bottom, x + 2, y + 2); punto(t, r->right, r->bottom, x + 3, y + 3); FLOAT l = x[0], q = x[0], u = y[0], v = y[0]; for (int i = 1; i < 4; i++) { l = MINI(l, x[i]); q = MAXI(q, x[i]); u = MINI(u, y[i]); v = MAXI(v, y[i]); } RECT c = { vic(l) + t->r.left, vic(u) + t->r.top, vic(q) + t->r.left, vic(v) + t->r.top }, p = limite(t); if (!isect(&c, &c, &p)) c = R_(0, 0, 0, 0); if (t->nc < 32) t->cl[t->nc] = c; t->nc++; }
static void ST rt_ppc(ID2D1RenderTarget *This) { SELF(Rt); if (t->nc) t->nc--; } static void ST rt_dpi(ID2D1RenderTarget *This, FLOAT x, FLOAT y) { ((Rt *)This)->dpi = x > 0 ? x : 96; } static void ST rt_gdpi(ID2D1RenderTarget *This, FLOAT *x, FLOAT *y) { *x = *y = ((Rt *)This)->dpi; } static UINT32 ST rt_max(ID2D1RenderTarget *This) { return 16384; }
static void ST rt_fac(ID2D1Resource *This, ID2D1Factory **o) { og_add(*o = ((Rt *)This)->fa); }
// Il compilatore di Microsoft passa a questi metodi un puntatore per il risultato.
static void *ST rt_size(Rt *t, D2D1_SIZE_F *o) { o->width = (t->r.right - t->r.left) * 96 / t->dpi; o->height = (t->r.bottom - t->r.top) * 96 / t->dpi; return o; } static void *ST rt_psize(Rt *t, D2D1_SIZE_U *o) { o->width = t->r.right - t->r.left; o->height = t->r.bottom - t->r.top; return o; } static void *ST rt_pf(Rt *t, D2D1_PIXEL_FORMAT *o) { *o = t->pf; return o; }
#define RT_METODI(B) B.CreateSolidColorBrush = rt_scb, B.DrawGlyphRun = rt_dgr, B.FillRectangle = rt_fr, B.DrawRectangle = rt_dr, B.DrawLine = rt_dl, B.FillEllipse = rt_fe, B.DrawEllipse = rt_de, B.Clear = rt_clear, B.SetTransform = rt_st, B.GetTransform = rt_gt, B.SetAntialiasMode = rt_aa, B.GetAntialiasMode = rt_gaa, B.SetTextAntialiasMode = rt_taa, B.GetTextAntialiasMode = rt_gtaa, B.SetTextRenderingParams = rt_srp, B.GetTextRenderingParams = rt_grp, B.SetTags = rt_tags, B.BeginDraw = rt_begin, B.EndDraw = rt_end, B.Flush = rt_end, B.PushAxisAlignedClip = rt_pc, B.PopAxisAlignedClip = rt_ppc, B.SetDpi = rt_dpi, B.GetDpi = rt_gdpi, B.GetMaximumBitmapSize = rt_max, B.Base.GetFactory = rt_fac, B.GetSize = (void *)rt_size, B.GetPixelSize = (void *)rt_psize, B.GetPixelFormat = (void *)rt_pf
static HRESULT ST rt_bind(ID2D1DCRenderTarget *This, const HDC h, const RECT *r) { SELF(Rt); if (!h || !r) return E_INVALIDARG; t->dc = h; t->r = *r; t->nc = 0; return S_OK; }
static const ID2D1DCRenderTargetVtbl rtdc_v = { VUOTI_ID2D1DCRenderTarget, BASE(.Base.Base.Base), RT_METODI(.Base), .BindDC = rt_bind };
static void rt_fine(void *x) { Rt *t = x; if (t->rp) og_rel(t->rp); if (t->wb) og_rel(t->wb); }
static void *rt_new(const void *v, u32 id, const D2D1_RENDER_TARGET_PROPERTIES *p, ID2D1Factory *f) { Rt *t = og(sizeof *t, v, id, IID_ID2D1RenderTarget.Data1, rt_fine); t->m = UNO; t->dpi = p && p->dpiX > 0 ? p->dpiX : 96; t->fa = f; t->pf = p ? p->pixelFormat : (D2D1_PIXEL_FORMAT) { 87, 1 }; return t; }
static HRESULT ST df_dc(ID2D1Factory *This, const D2D1_RENDER_TARGET_PROPERTIES *p, ID2D1DCRenderTarget **o) { *o = rt_new(&rtdc_v, IID_ID2D1DCRenderTarget.Data1, p, This); return S_OK; }
// ---------------- immagini in memoria (WIC), quanto basta a chi ci disegna sopra con Direct2D (cairo, cioe' GTK 3) ----------------
#include <wincodec.h>
typedef struct { Og g; HDC dc; HBITMAP bm, prima; u32 *bit; int w, h; GUID fmt; } Wb; typedef struct { Og g; Wb *b; RECT r; } Wl;
static HRESULT ST wl_size(IWICBitmapLock *This, UINT *w, UINT *h) { SELF(Wl); *w = t->r.right - t->r.left; *h = t->r.bottom - t->r.top; return S_OK; } static HRESULT ST wl_stride(IWICBitmapLock *This, UINT *s) { *s = ((Wl *)This)->b->w * 4; return S_OK; }
static HRESULT ST wl_dati(IWICBitmapLock *This, UINT *n, BYTE **p) { SELF(Wl); GdiFlush(); *p = (BYTE *)(t->b->bit + t->r.top * t->b->w + t->r.left); *n = (t->r.bottom - t->r.top) * t->b->w * 4 - t->r.left * 4; return S_OK; } static HRESULT ST wl_fmt(IWICBitmapLock *This, WICPixelFormatGUID *g) { *g = ((Wl *)This)->b->fmt; return S_OK; }
static void wl_fine(void *x) { og_rel(((Wl *)x)->b); }
static const IWICBitmapLockVtbl wl_v = { .QueryInterface = (void *)og_qi, .AddRef = (void *)og_add, .Release = (void *)og_rel, .GetSize = wl_size, .GetStride = wl_stride, .GetDataPointer = wl_dati, .GetPixelFormat = wl_fmt };
static HRESULT ST wb_size(IWICBitmap *This, UINT *w, UINT *h) { SELF(Wb); *w = t->w; *h = t->h; return S_OK; } static HRESULT ST wb_fmt(IWICBitmap *This, WICPixelFormatGUID *g) { *g = ((Wb *)This)->fmt; return S_OK; } static HRESULT ST wb_ris(IWICBitmap *This, double *x, double *y) { *x = *y = 96; return S_OK; } static HRESULT ST wb_sris(IWICBitmap *This, double x, double y) { return S_OK; }
static HRESULT ST wb_copia(IWICBitmap *This, const WICRect *r, UINT passo, UINT n, BYTE *o) { SELF(Wb); GdiFlush(); int x = r ? r->X : 0, y = r ? r->Y : 0, w = r ? r->Width : t->w, h = r ? r->Height : t->h, bp = t->fmt.Data1 == 0xE6CD0116 ? 1 : 4; // 8bppAlpha: un byte per punto
    if (x < 0 || y < 0 || w < 0 || h < 0 || x + w > t->w || y + h > t->h || passo < (UINT)w * bp || (h && n < passo * (h - 1) + (UINT)w * bp)) return E_INVALIDARG;
    for (int i = 0; i < h; i++) { const u32 *q = t->bit + (y + i) * t->w + x; if (bp == 4) memcpy(o + i * passo, q, w * 4); else for (int k = 0; k < w; k++) o[i * passo + k] = q[k] >> 24; } return S_OK; }
static HRESULT ST wb_lock(IWICBitmap *This, const WICRect *r, DWORD f, IWICBitmapLock **o) { SELF(Wb); Wl *l = og(sizeof *l, &wl_v, IID_IWICBitmapLock.Data1, 0, wl_fine); l->b = t; og_add(t); l->r = r ? R_(r->X, r->Y, r->X + r->Width, r->Y + r->Height) : R_(0, 0, t->w, t->h); if (l->r.left < 0 || l->r.top < 0 || l->r.right > t->w || l->r.bottom > t->h) { og_rel(l); *o = 0; return E_INVALIDARG; } *o = (void *)l; return S_OK; }
static void wb_fine(void *x) { Wb *t = x; if (t->dc) { SelectObject(t->dc, t->prima); DeleteDC(t->dc); } if (t->bm) DeleteObject(t->bm); }
static const IWICBitmapVtbl wb_v = { .QueryInterface = (void *)og_qi, .AddRef = (void *)og_add, .Release = (void *)og_rel, .GetSize = wb_size, .GetPixelFormat = wb_fmt, .GetResolution = wb_ris, .CopyPixels = wb_copia, .Lock = wb_lock, .SetResolution = wb_sris };
static HRESULT ST wf_bitmap(IWICImagingFactory *This, UINT w, UINT h, REFWICPixelFormatGUID f, WICBitmapCreateCacheOption c, IWICBitmap **o) {
    *o = 0; if (!w || !h || w > 16384 || h > 16384) return E_INVALIDARG; Wb *t = og(sizeof *t, &wb_v, IID_IWICBitmap.Data1, IID_IWICBitmapSource.Data1, wb_fine); t->w = w; t->h = h; t->fmt = *f;
    BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), (LONG)w, -(LONG)h, 1, 32, BI_RGB } }; void *bit = 0; t->bm = CreateDIBSection(0, &bi, DIB_RGB_COLORS, &bit, 0, 0); t->dc = CreateCompatibleDC(0); if (!t->bm || !t->dc || !bit) { og_rel(t); return E_OUTOFMEMORY; }
    t->bit = bit; memset(bit, 0, (SIZE_T)w * h * 4); t->prima = SelectObject(t->dc, t->bm); *o = (void *)t; return S_OK;
}
static const IWICImagingFactoryVtbl wf_v = { .QueryInterface = (void *)og_qi, .AddRef = (void *)og_add, .Release = (void *)og_rel, .CreateBitmap = wf_bitmap };
HRESULT osu_wic(REFIID i, void **o) { static Og f; if (!f.v) { f.id = IID_IWICImagingFactory.Data1; f.id2 = 0x7B816B45; /* IWICImagingFactory2 */ f.refs = 1; f.v = &wf_v; } return og_qi(&f, i, o); }
static const ID2D1DCRenderTargetVtbl rtdc_v;
static HRESULT ST df_wic(ID2D1Factory *This, IWICBitmap *b, const D2D1_RENDER_TARGET_PROPERTIES *p, ID2D1RenderTarget **o) {
    Wb *w = (void *)b; *o = 0; if (!w || w->g.v != &wb_v) return E_INVALIDARG; Rt *t = og(sizeof *t, &rtdc_v, IID_ID2D1RenderTarget.Data1, 0, 0); extern void rt_fine_(void *); t->g.fine = rt_fine_;
    t->m = UNO; t->dpi = p && p->dpiX > 0 ? p->dpiX : 96; t->fa = This; t->pf = p ? p->pixelFormat : (D2D1_PIXEL_FORMAT) { 87, 1 }; t->dc = w->dc; t->r = R_(0, 0, w->w, w->h); t->wic = w->bit; t->ww = w->w; t->wh = w->h; t->wb = w; t->solo = w->fmt.Data1 == 0xE6CD0116; og_add(w); *o = (void *)t; return S_OK;
}
void rt_fine_(void *x) { Rt *t = x; if (t->rp) og_rel(t->rp); if (t->wb) og_rel(t->wb); }
static void ST df_dpi(ID2D1Factory *This, FLOAT *x, FLOAT *y) { *x = *y = 96; } static HRESULT ST df_rel(ID2D1Factory *This) { return S_OK; }
static const ID2D1FactoryVtbl df_v = { VUOTI_ID2D1Factory, BASE(.Base), .CreateDCRenderTarget = df_dc, .CreateWicBitmapRenderTarget = df_wic, .GetDesktopDpi = df_dpi, .ReloadSystemMetrics = df_rel };
// Sappiamo disegnare su un DC (LibreOffice), non ancora direttamente su una finestra: a chi vuole quello si dice di no
// subito, cosi' torna al disegno normale invece di restare con la finestra vuota (Scintilla, quindi Notepad++).
HRESULT WINAPI D2D1CreateFactory(D2D1_FACTORY_TYPE k, REFIID i, const D2D1_FACTORY_OPTIONS *p, void **o) { static Og f; Mod *m = mod_of(__builtin_return_address(0)); int n = m ? wcslen(m->name) : 0;
    if (!uenv("OSU_D2D") && (n < 6 || _wcsicmp(m->name + n - 6, L"lo.dll")) && !(m && !_wcsnicmp(m->name, L"libcairo", 8))) {   /* cairo disegna i caratteri su un'immagine in memoria */ *o = 0; return (HRESULT)0x887A0004; } // DXGI_ERROR_UNSUPPORTED
    if (!f.v) { f.id = IID_ID2D1Factory.Data1; f.refs = 1; f.v = &df_v; } return og_qi(&f, i, o); }
