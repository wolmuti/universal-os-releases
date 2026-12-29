// I pezzi di Windows che servono alle suite d'ufficio: fibre, numeri decimali, scambio di oggetti fra
// thread, conversazioni DDE, nomi del calendario per la libreria del C++, e le funzioni che qui rispondono "non c'e'".
#define COBJMACROS
#include "gui.h"
#include <objidl.h>
#include <oleauto.h>
#include <ddeml.h>
#define ESP __attribute__((used))

// ---------------- fibre: piu' pile nello stesso thread ----------------
typedef struct { void *param; void *sp; void *seh; u8 *hi, *lo, *mem; LPFIBER_START_ROUTINE f; int conv; } Fibra; // param per primo: GetFiberData legge il primo campo
#if RVA64
#define TEB(o) (*(void **)(teb() + (o)))
enum { T_SEH = 0, T_HI = 8, T_LO = 16, T_FIB = 0x20 };
void osu_cambia(void **vecchia, void *nuova);
#if ARM
asm(".text\n.globl osu_cambia\nosu_cambia:\n sub sp,sp,#160\n stp x19,x20,[sp]\n stp x21,x22,[sp,#16]\n stp x23,x24,[sp,#32]\n stp x25,x26,[sp,#48]\n stp x27,x28,[sp,#64]\n stp x29,x30,[sp,#80]\n stp d8,d9,[sp,#96]\n stp d10,d11,[sp,#112]\n stp d12,d13,[sp,#128]\n stp d14,d15,[sp,#144]\n"
    " mov x9,sp\n str x9,[x0]\n mov sp,x1\n ldp x19,x20,[sp]\n ldp x21,x22,[sp,#16]\n ldp x23,x24,[sp,#32]\n ldp x25,x26,[sp,#48]\n ldp x27,x28,[sp,#64]\n ldp x29,x30,[sp,#80]\n ldp d8,d9,[sp,#96]\n ldp d10,d11,[sp,#112]\n ldp d12,d13,[sp,#128]\n ldp d14,d15,[sp,#144]\n add sp,sp,#160\n ret\n");
enum { SALVATI = 20 };
#else
asm(".text\n.globl osu_cambia\nosu_cambia:\n push %rbx\n push %rbp\n push %rdi\n push %rsi\n push %r12\n push %r13\n push %r14\n push %r15\n sub $168,%rsp\n"
    " movups %xmm6,(%rsp)\n movups %xmm7,16(%rsp)\n movups %xmm8,32(%rsp)\n movups %xmm9,48(%rsp)\n movups %xmm10,64(%rsp)\n movups %xmm11,80(%rsp)\n movups %xmm12,96(%rsp)\n movups %xmm13,112(%rsp)\n movups %xmm14,128(%rsp)\n movups %xmm15,144(%rsp)\n"
    " mov %rsp,(%rcx)\n mov %rdx,%rsp\n"
    " movups (%rsp),%xmm6\n movups 16(%rsp),%xmm7\n movups 32(%rsp),%xmm8\n movups 48(%rsp),%xmm9\n movups 64(%rsp),%xmm10\n movups 80(%rsp),%xmm11\n movups 96(%rsp),%xmm12\n movups 112(%rsp),%xmm13\n movups 128(%rsp),%xmm14\n movups 144(%rsp),%xmm15\n"
    " add $168,%rsp\n pop %r15\n pop %r14\n pop %r13\n pop %r12\n pop %rsi\n pop %rdi\n pop %rbp\n pop %rbx\n ret\n");
enum { SALVATI = 168 / 8 + 8 };
#endif
#else
#define TEB(o) (*(void **)(teb() + (o)))
enum { T_SEH = 0, T_HI = 4, T_LO = 8, T_FIB = 0x10 };
void osu_cambia(void **vecchia, void *nuova);
asm(".text\n.globl _osu_cambia\n_osu_cambia:\n mov 4(%esp),%ecx\n mov 8(%esp),%edx\n push %ebx\n push %ebp\n push %edi\n push %esi\n mov %esp,(%ecx)\n mov %edx,%esp\n pop %esi\n pop %edi\n pop %ebp\n pop %ebx\n ret\n");
enum { SALVATI = 4 };
#endif
static void ESP nella_fibra(void) { Fibra *f = TEB(T_FIB); f->f(f->param); ExitThread(0); }
BOOL WINAPI IsThreadAFiber(void) { return TEB(T_FIB) != 0 && TEB(T_FIB) != (void *)0x1E00; }
LPVOID WINAPI ConvertThreadToFiberEx(LPVOID p, DWORD fl) {
    if (IsThreadAFiber()) FAIL(ERROR_ALREADY_FIBER, 0);
    Fibra *f = xalloc(sizeof *f); f->param = p; f->conv = 1; f->hi = TEB(T_HI); f->lo = TEB(T_LO); TEB(T_FIB) = f; return f;
}
LPVOID WINAPI ConvertThreadToFiber(LPVOID p) { return ConvertThreadToFiberEx(p, 0); }
BOOL WINAPI ConvertFiberToThread(void) { if (!IsThreadAFiber()) FAIL(ERROR_ALREADY_THREAD, FALSE); Fibra *f = TEB(T_FIB); TEB(T_FIB) = 0; if (f->conv) xfree(f); return TRUE; }
LPVOID WINAPI CreateFiberEx(SIZE_T c, SIZE_T r, DWORD fl, LPFIBER_START_ROUTINE s, LPVOID p) {
    SIZE_T n = MAXI(MAXI(c, r), (SIZE_T)1 << 20); Fibra *f = xalloc(sizeof *f); f->mem = VirtualAlloc(0, n, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!f->mem) { xfree(f); FAIL(ERROR_NOT_ENOUGH_MEMORY, 0); }
    f->param = p; f->f = s; f->lo = f->mem; f->hi = f->mem + n; f->seh = RVA64 ? 0 : (void *)-1;
    void **q = (void **)(f->hi - 64); *--q = 0; *--q = (void *)nella_fibra; q -= SALVATI; if (ARM) q[11] = (void *)nella_fibra; f->sp = q; return f; // SALVATI + indirizzo di ritorno
}
LPVOID WINAPI CreateFiber(SIZE_T n, LPFIBER_START_ROUTINE s, LPVOID p) { return CreateFiberEx(n, 0, 0, s, p); }
void WINAPI SwitchToFiber(LPVOID x) {
    Fibra *n = x, *v = TEB(T_FIB); if (n == v) return;
    v->seh = TEB(T_SEH); v->hi = TEB(T_HI); v->lo = TEB(T_LO);
    TEB(T_SEH) = n->seh; TEB(T_HI) = n->hi; TEB(T_LO) = n->lo; TEB(T_FIB) = n; osu_cambia(&v->sp, n->sp);
}
void WINAPI DeleteFiber(LPVOID x) { Fibra *f = x; if (!f) return; if (TEB(T_FIB) == x) ExitThread(1); if (f->mem) VirtualFree(f->mem, 0, MEM_RELEASE); xfree(f); }

// ---------------- numeri decimali (DECIMAL): intero di 96 bit, segno e fino a 28 decimali ----------------
enum { GP = 8 }; typedef struct { u32 w[GP]; } Gr_;
static Gr_ g_da(const DECIMAL *d) { Gr_ g = { { d->Lo32, d->Mid32, d->Hi32 } }; return g; }
static int g_zero(const Gr_ *g) { for (int i = 0; i < GP; i++) if (g->w[i]) return 0; return 1; }
static int g_cmp(const Gr_ *a, const Gr_ *b) { for (int i = GP; i--;) if (a->w[i] != b->w[i]) return a->w[i] < b->w[i] ? -1 : 1; return 0; }
static void g_mula(Gr_ *g, u32 m, u32 c) { u64 r = c; for (int i = 0; i < GP; i++) { r += (u64)g->w[i] * m; g->w[i] = (u32)r; r >>= 32; } }
static u32 g_div(Gr_ *g, u32 d) { u64 r = 0; for (int i = GP; i--;) { r = r << 32 | g->w[i]; u32 q = 0; u64 h = r >> 32; u32 l = (u32)r; for (int k = 31; k >= 0; k--) { h = h << 1 | (l >> k & 1); q <<= 1; if (h >= d) { h -= d; q |= 1; } } g->w[i] = q; r = h; } return (u32)r; }
static void g_add(Gr_ *a, const Gr_ *b) { u64 r = 0; for (int i = 0; i < GP; i++) { r += (u64)a->w[i] + b->w[i]; a->w[i] = (u32)r; r >>= 32; } }
static void g_sub(Gr_ *a, const Gr_ *b) { i64 r = 0; for (int i = 0; i < GP; i++) { r += (i64)a->w[i] - b->w[i]; a->w[i] = (u32)r; r >>= 32; } }
// Porta il risultato dentro 96 bit e 28 decimali, arrotondando al pari come fa Windows.
static HRESULT g_a(Gr_ g, int sc_, int neg, DECIMAL *o) {
    int resto = 0; u32 ult = 0;
    while (g.w[3] | g.w[4] | g.w[5] | g.w[6] | g.w[7] || sc_ > 28) { if (sc_ <= 0) return DISP_E_OVERFLOW; resto |= ult != 0; ult = g_div(&g, 10); sc_--;
        if (!(g.w[3] | g.w[4] | g.w[5] | g.w[6] | g.w[7]) && sc_ <= 28) { if (ult > 5 || ult == 5 && (resto || g.w[0] & 1)) { Gr_ u = { { 1 } }; g_add(&g, &u); ult = 0; resto = 0; } } }
    memset(o, 0, sizeof *o); o->Lo32 = g.w[0]; o->Mid32 = g.w[1]; o->Hi32 = g.w[2]; o->scale = (BYTE)sc_; o->sign = neg && !g_zero(&g) ? DECIMAL_NEG : 0; return S_OK;
}
static void g_pari(Gr_ *a, int *sa, Gr_ *b, int *sb) { while (*sa < *sb) { g_mula(a, 10, 0); ++*sa; } while (*sb < *sa) { g_mula(b, 10, 0); ++*sb; } }
static HRESULT somma(const DECIMAL *a, const DECIMAL *b, int meno, DECIMAL *o) {
    Gr_ x = g_da(a), y = g_da(b); int sx = a->scale, sy = b->scale, nx = a->sign != 0, ny = (b->sign != 0) ^ meno; g_pari(&x, &sx, &y, &sy);
    if (nx == ny) g_add(&x, &y); else if (g_cmp(&x, &y) >= 0) g_sub(&x, &y); else { g_sub(&y, &x); x = y; nx = ny; }
    return g_a(x, sx, nx, o);
}
HRESULT WINAPI VarDecAdd(LPDECIMAL a, LPDECIMAL b, LPDECIMAL o) { return somma(a, b, 0, o); } HRESULT WINAPI VarDecSub(LPDECIMAL a, LPDECIMAL b, LPDECIMAL o) { return somma(a, b, 1, o); }
HRESULT WINAPI VarDecMul(LPDECIMAL a, LPDECIMAL b, LPDECIMAL o) { Gr_ x = g_da(a), r = { { 0 } }; const u32 y[3] = { b->Lo32, b->Mid32, b->Hi32 }; for (int i = 0; i < 3; i++) { u64 c = 0; for (int j = 0; j < 3; j++) { c += (u64)x.w[j] * y[i] + r.w[i + j]; r.w[i + j] = (u32)c; c >>= 32; } r.w[i + 3] = (u32)c; } return g_a(r, a->scale + b->scale, (a->sign ^ b->sign) != 0, o); }
HRESULT WINAPI VarDecDiv(LPDECIMAL a, LPDECIMAL b, LPDECIMAL o) {
    Gr_ n = g_da(a), d = g_da(b), q = { { 0 } }, r = { { 0 } }; if (g_zero(&d)) return DISP_E_DIVBYZERO; int s = a->scale - b->scale;
    while (s < 0) { g_mula(&n, 10, 0); s++; }
    for (int i = 32 * GP; i--;) { g_mula(&r, 2, n.w[i / 32] >> i % 32 & 1); g_mula(&q, 2, 0); if (g_cmp(&r, &d) >= 0) { g_sub(&r, &d); q.w[0] |= 1; } }
    // Le cifre dopo la virgola, finche' c'e' posto; una in piu' serve per arrotondare.
    while (!g_zero(&r) && s < 29 && !(q.w[3] | q.w[4])) { g_mula(&r, 10, 0); u32 c = 0; while (g_cmp(&r, &d) >= 0) { g_sub(&r, &d); c++; } g_mula(&q, 10, c); s++; }
    if (!g_zero(&r) && !(q.w[0] % 5) && s > 0) q.w[0] |= 1; // resta qualcosa oltre l'ultima cifra: la mezza cifra esatta non e' esatta
    return g_a(q, s, (a->sign ^ b->sign) != 0, o);
}
HRESULT WINAPI VarDecCmp(LPDECIMAL a, LPDECIMAL b) { Gr_ x = g_da(a), y = g_da(b); int sx = a->scale, sy = b->scale, nx = a->sign && !g_zero(&x), ny = b->sign && !g_zero(&y); if (nx != ny) return nx ? VARCMP_LT : VARCMP_GT; g_pari(&x, &sx, &y, &sy); int c = g_cmp(&x, &y); if (nx) c = -c; return c < 0 ? VARCMP_LT : c ? VARCMP_GT : VARCMP_EQ; }
HRESULT WINAPI VarDecNeg(LPDECIMAL a, LPDECIMAL o) { *o = *a; Gr_ g = g_da(a); o->sign = g_zero(&g) ? 0 : a->sign ^ DECIMAL_NEG; return S_OK; } HRESULT WINAPI VarDecAbs(LPDECIMAL a, LPDECIMAL o) { *o = *a; o->sign = 0; return S_OK; }
static HRESULT di(u64 v, int neg, DECIMAL *o) { memset(o, 0, sizeof *o); o->Lo32 = (u32)v; o->Mid32 = (u32)(v >> 32); o->sign = neg ? DECIMAL_NEG : 0; return S_OK; }
HRESULT WINAPI VarDecFromI2(SHORT v, DECIMAL *o) { return di(v < 0 ? -(i64)v : v, v < 0, o); } HRESULT WINAPI VarDecFromI4(LONG v, DECIMAL *o) { return di(v < 0 ? -(i64)v : v, v < 0, o); } HRESULT WINAPI VarDecFromI8(LONG64 v, DECIMAL *o) { return di(v < 0 ? 0 - (u64)v : v, v < 0, o); }
HRESULT WINAPI VarDecFromUI1(BYTE v, DECIMAL *o) { return di(v, 0, o); } HRESULT WINAPI VarDecFromUI2(USHORT v, DECIMAL *o) { return di(v, 0, o); } HRESULT WINAPI VarDecFromUI4(ULONG v, DECIMAL *o) { return di(v, 0, o); } HRESULT WINAPI VarDecFromUI8(ULONG64 v, DECIMAL *o) { return di(v, 0, o); }
HRESULT WINAPI VarDecFromStr(LPCOLESTR s, LCID l, ULONG f, DECIMAL *o) {
    WCHAR dv = '.', mg = ','; WCHAR t[8]; if (!(f & LOCALE_NOUSEROVERRIDE) || l) { if (GetLocaleInfoW(l, LOCALE_SDECIMAL, t, 8)) dv = t[0]; if (GetLocaleInfoW(l, LOCALE_STHOUSAND, t, 8)) mg = t[0]; }
    Gr_ g = { { 0 } }; int sc_ = 0, neg = 0, n = 0, punto = 0, e = 0; if (!s) return DISP_E_TYPEMISMATCH; while (*s == ' ') s++; if (*s == '-' || *s == '+') neg = *s++ == '-';
    for (; *s; s++) { if (*s >= '0' && *s <= '9') { n++; if (g.w[6]) { if (!punto) return DISP_E_OVERFLOW; continue; } g_mula(&g, 10, *s - '0'); sc_ += punto; } else if (*s == dv && !punto) punto = 1; else if (*s != mg || punto) break; }
    if (n && (*s == 'e' || *s == 'E')) { int m = 0; s++; if (*s == '-' || *s == '+') m = *s++ == '-'; while (*s >= '0' && *s <= '9' && e < 1000) e = e * 10 + *s++ - '0'; if (m) e = -e; }
    while (*s == ' ') s++; if (!n || *s) return DISP_E_TYPEMISMATCH; sc_ -= e; if (g_zero(&g)) sc_ = 0; while (sc_ < 0) { if (g.w[6]) return DISP_E_OVERFLOW; g_mula(&g, 10, 0); sc_++; } while (sc_ > 60) { g_div(&g, 10); sc_--; }
    return g_a(g, sc_, neg, o);
}
static void d_txt(const DECIMAL *d, char *o, char dv) { Gr_ g = g_da(d); char t[64]; int n = 0; do t[n++] = '0' + g_div(&g, 10); while (!g_zero(&g) || n <= d->scale); int fine = 0; while (fine < d->scale && t[fine] == '0') fine++; if (d->sign && !(n == 1 && t[0] == '0')) *o++ = '-'; for (int i = n; i-- > fine;) { *o++ = t[i]; if (i == d->scale && i > fine) *o++ = dv; } *o = 0; }
double strtod(const char *, char **);
HRESULT WINAPI VarR8FromDec(DECIMAL *d, DOUBLE *o) { char t[70]; d_txt(d, t, '.'); *o = strtod(t, 0); return S_OK; } HRESULT WINAPI VarR4FromDec(DECIMAL *d, FLOAT *o) { double v; VarR8FromDec(d, &v); *o = (float)v; return S_OK; }
static HRESULT dr(double v, int cifre, DECIMAL *o) { char t[64]; WCHAR w[64]; if (v != v || v > 7.9228162514264338e28 || v < -7.9228162514264338e28) return DISP_E_OVERFLOW; sfA(t, 64, "%.*e", cifre - 1, v); int i = 0; do w[i] = t[i] == ',' ? '.' : t[i]; while (t[i++]); return VarDecFromStr(w, 0, LOCALE_NOUSEROVERRIDE, o); }
HRESULT WINAPI VarDecFromR8(DOUBLE v, DECIMAL *o) { return dr(v, 15, o); } HRESULT WINAPI VarDecFromR4(FLOAT v, DECIMAL *o) { return dr(v, 7, o); }
static HRESULT d_int(DECIMAL *d, i64 lo, i64 hi, i64 *o) { Gr_ g = g_da(d); u32 u = 0; int r = 0; for (int i = 0; i < d->scale; i++) { r |= u != 0; u = g_div(&g, 10); } if (u > 5 || u == 5 && (r || g.w[0] & 1)) { Gr_ k = { { 1 } }; g_add(&g, &k); } if (g.w[2] || g.w[1] >> 31) return DISP_E_OVERFLOW; i64 v = (i64)((u64)g.w[1] << 32 | g.w[0]); if (d->sign) v = -v; if (v < lo || v > hi) return DISP_E_OVERFLOW; *o = v; return S_OK; }
#define DI(N, T, A, B) HRESULT WINAPI Var##N##FromDec(DECIMAL *d, T *o) { i64 v; HRESULT r = d_int(d, A, B, &v); if (!r) *o = (T)v; return r; }
DI(I1, CHAR, -128, 127) DI(UI1, BYTE, 0, 255) DI(I2, SHORT, -32768, 32767) DI(UI2, USHORT, 0, 65535) DI(I4, LONG, -2147483647ll - 1, 2147483647) DI(UI4, ULONG, 0, 4294967295ll) DI(I8, LONG64, -0x7fffffffffffffffll, 0x7fffffffffffffffll)
HRESULT WINAPI VarBstrFromDec(DECIMAL *d, LCID l, ULONG f, BSTR *o) { char t[70]; WCHAR w[70], v[8]; GetLocaleInfoW(l, LOCALE_SDECIMAL, v, 8); if (f & LOCALE_NOUSEROVERRIDE && !l) v[0] = '.'; d_txt(d, t, 1); int i = 0; do w[i] = t[i] == 1 ? v[0] : t[i]; while (t[i++]); *o = SysAllocString(w); return *o ? S_OK : E_OUTOFMEMORY; }
HRESULT WINAPI VarBstrCmp(BSTR a, BSTR b, LCID l, ULONG f) { UINT n = SysStringLen(a), m = SysStringLen(b); if (!n || !m) return n == m ? VARCMP_EQ : n ? VARCMP_GT : VARCMP_LT; int c = CompareStringW(l, f, a, n, b, m); return c ? c - 1 : E_INVALIDARG; }
HRESULT WINAPI SafeArrayCopyData(SAFEARRAY *a, SAFEARRAY *b) {
    if (!a || !b || a->cDims != b->cDims || a->cbElements != b->cbElements) return E_INVALIDARG; SIZE_T n = 1; for (int i = 0; i < a->cDims; i++) { if (a->rgsabound[i].cElements != b->rgsabound[i].cElements) return E_INVALIDARG; n *= a->rgsabound[i].cElements; }
    if (a->fFeatures & FADF_BSTR) { BSTR *p = a->pvData, *q = b->pvData; for (SIZE_T i = 0; i < n; i++) { SysFreeString(q[i]); q[i] = p[i] ? SysAllocStringLen(p[i], SysStringLen(p[i])) : 0; } }
    else if (a->fFeatures & FADF_VARIANT) { VARIANT *p = a->pvData, *q = b->pvData; for (SIZE_T i = 0; i < n; i++) VariantCopy(&q[i], &p[i]); }
    else { if (a->fFeatures & (FADF_UNKNOWN | FADF_DISPATCH)) { IUnknown **p = a->pvData, **q = b->pvData; for (SIZE_T i = 0; i < n; i++) { if (p[i]) IUnknown_AddRef(p[i]); if (q[i]) IUnknown_Release(q[i]); } } memcpy(b->pvData, a->pvData, n * a->cbElements); }
    return S_OK;
}
HRESULT WINAPI SafeArrayCopy(SAFEARRAY *a, SAFEARRAY **o) {
    *o = 0; if (!a) return S_OK; VARTYPE t = VT_UI1; if (SafeArrayGetVartype(a, &t)) t = a->cbElements == 8 ? VT_I8 : a->cbElements == 4 ? VT_I4 : a->cbElements == 2 ? VT_I2 : VT_UI1;
    SAFEARRAYBOUND b[16]; if (a->cDims > 16) return E_NOTIMPL; for (int i = 0; i < a->cDims; i++) b[i] = a->rgsabound[a->cDims - 1 - i]; SAFEARRAY *n = SafeArrayCreate(t, a->cDims, b); if (!n) return E_OUTOFMEMORY; HRESULT r = SafeArrayCopyData(a, n); if (r) SafeArrayDestroy(n); else *o = n; return r;
}

HRESULT WINAPI SafeArrayGetVartype(SAFEARRAY *a, VARTYPE *t) { if (!a) return E_INVALIDARG; int f = a->fFeatures; *t = f & FADF_BSTR ? VT_BSTR : f & FADF_UNKNOWN ? VT_UNKNOWN : f & FADF_DISPATCH ? VT_DISPATCH : f & FADF_VARIANT ? VT_VARIANT : f & FADF_HAVEVARTYPE ? (VARTYPE)((DWORD *)a)[-1] : 0; return *t ? S_OK : E_INVALIDARG; }

// ---------------- oggetti COM passati da un thread all'altro: stesso programma, stesso indirizzo ----------------
static const u32 MARCA = 0x55534f4d; typedef struct { u32 m; u32 pid; u64 p; IID i; } Passo;
HRESULT WINAPI CoMarshalInterface(LPSTREAM s, REFIID i, LPUNKNOWN u, DWORD c, LPVOID v, DWORD f) { if (!s || !u) return E_INVALIDARG; if (c == MSHCTX_DIFFERENTMACHINE) return E_NOTIMPL; IUnknown *q; HRESULT r = IUnknown_QueryInterface(u, i, (void **)&q); if (r) return r; Passo p = { MARCA, GetCurrentProcessId(), P(q), *i }; ULONG k; r = IStream_Write(s, &p, sizeof p, &k); if (r) IUnknown_Release(q); return r; }
static HRESULT leggip(LPSTREAM s, Passo *p) { ULONG k = 0; HRESULT r = IStream_Read(s, p, sizeof *p, &k); if (FAILED(r)) return r; return k != sizeof *p || p->m != MARCA || p->pid != GetCurrentProcessId() ? 0x8001011D /* RPC_E_INVALID_OBJREF */ : S_OK; }
HRESULT WINAPI CoUnmarshalInterface(LPSTREAM s, REFIID i, LPVOID *o) { *o = 0; Passo p; HRESULT r = leggip(s, &p); if (r) return r; IUnknown *u = (void *)(uintptr_t)p.p; r = IUnknown_QueryInterface(u, i, o); IUnknown_Release(u); return r; }
HRESULT WINAPI CoReleaseMarshalData(LPSTREAM s) { Passo p; HRESULT r = leggip(s, &p); if (!r) IUnknown_Release((IUnknown *)(uintptr_t)p.p); return r; }
HRESULT WINAPI CoMarshalInterThreadInterfaceInStream(REFIID i, LPUNKNOWN u, LPSTREAM *o) { HRESULT r = CreateStreamOnHGlobal(0, TRUE, o); if (r) return r; r = CoMarshalInterface(*o, i, u, MSHCTX_INPROC, 0, MSHLFLAGS_NORMAL); if (r) { IStream_Release(*o); *o = 0; return r; } LARGE_INTEGER z = { 0 }; IStream_Seek(*o, z, STREAM_SEEK_SET, 0); return S_OK; }
HRESULT WINAPI CoGetInterfaceAndReleaseStream(LPSTREAM s, REFIID i, LPVOID *o) { HRESULT r = CoUnmarshalInterface(s, i, o); IStream_Release(s); return r; }
DWORD WINAPI CoGetCurrentProcess(void) { return GetCurrentThreadId(); }

// ---------------- DDE ----------------
typedef struct Nome { struct Nome *next; LONG refs; WCHAR s[1]; } Nome; static Nome *g_nomi; static Lock g_nl; typedef struct { u8 *p; DWORD n; } Dato; static LONG g_dde; static UINT g_ddeerr;
// DDE: chi offre un servizio ascolta su un canale con nome; chi chiama ci scrive la richiesta e legge la risposta. La risposta la
// prepara il programma nel thread che ha chiamato DdeInitialize, tramite una finestra nascosta (cosi' fa Acrobat per aprire un secondo PDF).
enum { D_COLLEGA = 1, D_ESEGUI, D_CHIEDI, D_SCRIVI, D_CHIUDI, D_MAX = 200000 };
HSZ WINAPI DdeCreateStringHandleW(DWORD i, LPCWSTR s, int c); HDDEDATA WINAPI DdeCreateDataHandle(DWORD i, LPBYTE p, DWORD n, DWORD at, HSZ h, UINT f, UINT c);
typedef struct { DWORD id; PFNCALLBACK f; HWND w; int uni; HSZ nomi[8]; int n; } Ist; static Ist g_ist[16];
typedef struct { HANDLE h; HSZ serv, topic; DWORD id; int uni; } Conv;
typedef struct { DWORD tipo, fmt, uni, a, b; } Capo; // a e b: lunghezza del nome della cosa richiesta e dei dati, che seguono
typedef struct { Capo *c; Conv *v; DWORD ris; Dato *d; } Rich;
static Ist *ist(DWORD id) { for (int i = 0; i < 16; i++) if (id && g_ist[i].id == id) return &g_ist[i]; return 0; }
static LRESULT CALLBACK dde_fin(HWND h, UINT m, WPARAM a, LPARAM l) {
    if (m != WM_APP + 77) return DefWindowProcW(h, m, a, l); Rich *r = (void *)l; Ist *s = ist((DWORD)a); if (!s || !s->f) return 0; Capo *c = r->c; Conv *v = r->v; u8 *p = (u8 *)(c + 1);
    if (c->tipo == D_COLLEGA) { v->topic = DdeCreateStringHandleW(s->id, (WCHAR *)p, 0); r->ris = s->f(XTYP_CONNECT, 0, 0, v->topic, v->serv, 0, 0, 0) != 0; if (r->ris) s->f(XTYP_CONNECT_CONFIRM, 0, (HCONV)v, v->topic, v->serv, 0, 0, 0); return 0; }
    if (c->tipo == D_CHIUDI) { s->f(XTYP_DISCONNECT, 0, (HCONV)v, 0, 0, 0, 0, 0); return 0; }
    HSZ cosa = c->a ? DdeCreateStringHandleW(s->id, (WCHAR *)p, 0) : 0; u8 *q = p + c->a; HDDEDATA d = 0; WCHAR *t = 0; char *k = 0;
    if (c->tipo != D_CHIEDI) { // il testo di un comando segue la lingua (A o W) di chi lo riceve
        if (c->tipo == D_ESEGUI && c->uni && !s->uni) { k = W2A((WCHAR *)q); d = DdeCreateDataHandle(s->id, (u8 *)k, strlen(k) + 1, 0, 0, 0, 0); } else if (c->tipo == D_ESEGUI && !c->uni && s->uni) { t = A2W((char *)q); d = DdeCreateDataHandle(s->id, (u8 *)t, wcslen(t) * 2 + 2, 0, 0, 0, 0); } else d = DdeCreateDataHandle(s->id, q, c->b, 0, 0, 0, 0);
        xfree(t); xfree(k); r->ris = (DWORD)(ULONG_PTR)s->f(c->tipo == D_ESEGUI ? XTYP_EXECUTE : XTYP_POKE, c->fmt, (HCONV)v, v->topic, cosa, d, 0, 0); DdeFreeDataHandle(d);
    } else { r->d = (Dato *)s->f(XTYP_REQUEST, c->fmt, (HCONV)v, v->topic, cosa, 0, 0, 0); r->ris = r->d ? DDE_FACK : 0; }
    if (cosa) DdeFreeStringHandle(s->id, cosa); return 0;
}
typedef struct { DWORD id; HSZ nome; HANDLE h; } Serv;
static void canale_dde(HSZ n, WCHAR *o) { wcscpy(o, L"\\\\.\\pipe\\osu-dde-"); lstrcpynW(o + wcslen(o), ((Nome *)n)->s, 200); }
static DWORD WINAPI dde_uno(void *x) { // una conversazione
    Serv *s = x; Capo *c = xalloc(D_MAX + 8); DWORD k; Conv v = { s->h, s->nome, 0, s->id, 0 };
    for (;;) { memset(c, 0, 4096); Rich r = { c, &v, 0, 0 }; int fine = !ReadFile(s->h, c, D_MAX, &k, 0) || k < sizeof *c || c->a > D_MAX || c->b > D_MAX || sizeof *c + c->a + c->b > k; if (!fine) memset((u8 *)c + k, 0, 4); if (fine) { memset(c, 0, sizeof *c); c->tipo = D_CHIUDI; if (!v.topic) break; }
        Ist *i = ist(s->id); if (!i) break; SendMessageW(i->w, WM_APP + 77, s->id, (LPARAM)&r); if (fine) break;
        DWORD n = r.d ? MINI(r.d->n, D_MAX - 8) : 0; u8 *o = xalloc(n + 4); memcpy(o, &r.ris, 4); if (n) memcpy(o + 4, r.d->p, n); BOOL ok = WriteFile(s->h, o, n + 4, &k, 0); xfree(o); if (r.d) DdeFreeDataHandle((HDDEDATA)r.d); if (!ok) break; }
    CloseHandle(s->h); xfree(c); xfree(s); return 0;
}
static DWORD WINAPI dde_ascolta(void *x) {
    Serv *s = x; WCHAR p[260]; canale_dde(s->nome, p);
    while (ist(s->id)) { HANDLE h = CreateNamedPipeW(p, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 255, 0, 0, 0, 0); if (h == INVALID_HANDLE_VALUE) { Sleep(2000); continue; } // il nome e' di un altro programma: si riprova quando si chiude
        if (!ConnectNamedPipe(h, 0) && GetLastError() != ERROR_PIPE_CONNECTED) { CloseHandle(h); Sleep(200); continue; } Serv *u = xalloc(sizeof *u); *u = *s; u->h = h; CloseHandle(CreateThread(0, 65536, dde_uno, u, 0, 0)); }
    xfree(s); return 0;
}
// Una richiesta e la sua risposta: quanti byte sono arrivati (in o, dopo l'esito), o -1.
static int dde_parla(Conv *v, DWORD tipo, DWORD fmt, const void *a, DWORD na, const void *b, DWORD nb, DWORD ms, DWORD *ris, u8 *o) {
    if (na + nb + sizeof(Capo) > D_MAX) return -1; Capo *c = xalloc(sizeof *c + na + nb); *c = (Capo) { tipo, fmt, v->uni, na, nb }; memcpy(c + 1, a, na); memcpy((u8 *)(c + 1) + na, b, nb); DWORD k = 0; BOOL ok = WriteFile(v->h, c, sizeof *c + na + nb, &k, 0); xfree(c); if (!ok) return -1;
    u64 f = now_ns() + ms * 1000000ull; for (;;) { DWORD q = 0; if (!PeekNamedPipe(v->h, 0, 0, 0, &q, 0)) return -1; if (q) break; if (now_ns() > f) return -2; Sleep(5); }
    if (!ReadFile(v->h, o, D_MAX, &k, 0) || k < 4) return -1; memcpy(ris, o, 4); return (int)k - 4;
}
static UINT dde_apri(LPDWORD i, PFNCALLBACK f, DWORD c, int uni) {
    if (*i) return DMLERR_NO_ERROR; Ist *s = 0; for (int k = 0; k < 16 && !s; k++) if (!g_ist[k].id) s = &g_ist[k]; if (!s) return DMLERR_SYS_ERROR;
    static int reg; if (!reg) { reg = 1; WNDCLASSEXW w = { sizeof w }; w.lpfnWndProc = dde_fin; w.lpszClassName = L"DDEMLEvent"; RegisterClassExW(&w); } memset(s, 0, sizeof *s); s->f = f; s->uni = uni;
    if (!(c & APPCMD_CLIENTONLY)) s->w = CreateWindowExW(0, L"DDEMLEvent", L"", WS_POPUP, 0, 0, 0, 0, 0, 0, 0, 0); s->id = InterlockedIncrement(&g_dde); *i = s->id; return DMLERR_NO_ERROR;
}
UINT WINAPI DdeInitializeW(LPDWORD i, PFNCALLBACK f, DWORD c, DWORD r) { return dde_apri(i, f, c, 1); } UINT WINAPI DdeInitializeA(LPDWORD i, PFNCALLBACK f, DWORD c, DWORD r) { return dde_apri(i, f, c, 0); }
BOOL WINAPI DdeUninitialize(DWORD i) { Ist *s = ist(i); if (!s) return FALSE; s->id = 0; if (s->w) DestroyWindow(s->w); return TRUE; } UINT WINAPI DdeGetLastError(DWORD i) { UINT e = g_ddeerr; g_ddeerr = 0; return e; }
HSZ WINAPI DdeCreateStringHandleW(DWORD i, LPCWSTR s, int c) { if (!s || !*s) return 0; Nome *n; lock(&g_nl); for (n = g_nomi; n; n = n->next) if (!_wcsicmp(n->s, s)) { n->refs++; unlock(&g_nl); return (HSZ)n; } /* stesso testo, stesso nome: c'e' chi confronta i numeri */ n = xalloc(sizeof *n + wcslen(s) * 2); n->refs = 1; wcscpy(n->s, s); n->next = g_nomi; g_nomi = n; unlock(&g_nl); return (HSZ)n; } HSZ WINAPI DdeCreateStringHandleA(DWORD i, LPCSTR s, int c) { WCHAR *w = A2W(s); HSZ h = DdeCreateStringHandleW(i, w, 0); xfree(w); return h; }
BOOL WINAPI DdeKeepStringHandle(DWORD i, HSZ h) { if (!h) return FALSE; InterlockedIncrement(&((Nome *)h)->refs); return TRUE; } BOOL WINAPI DdeFreeStringHandle(DWORD i, HSZ h) { if (!h) return FALSE; InterlockedDecrement(&((Nome *)h)->refs); /* resta: chi lo libera una volta di troppo non rompe niente */ return TRUE; }
int WINAPI DdeCmpStringHandles(HSZ a, HSZ b) { if (a == b) return 0; if (!a || !b) return a ? 1 : -1; int c = _wcsicmp(((Nome *)a)->s, ((Nome *)b)->s); return c < 0 ? -1 : c > 0; }
DWORD WINAPI DdeQueryStringW(DWORD i, HSZ h, LPWSTR o, DWORD n, int c) { if (!h) { if (o && n) *o = 0; return 0; } WCHAR *s = ((Nome *)h)->s; DWORD l = wcslen(s); if (!o) return l; if (!n) return 0; if (l >= n) l = n - 1; memcpy(o, s, l * 2); o[l] = 0; return l; }
HDDEDATA WINAPI DdeCreateDataHandle(DWORD i, LPBYTE p, DWORD n, DWORD at, HSZ h, UINT f, UINT c) { Dato *d = xalloc(sizeof *d); d->p = xalloc(n + at + 1); d->n = n + at; if (p) memcpy(d->p + at, p, n); return (HDDEDATA)d; }
LPBYTE WINAPI DdeAccessData(HDDEDATA h, LPDWORD n) { Dato *d = (void *)h; if (!d) return 0; if (n) *n = d->n; return d->p; } BOOL WINAPI DdeUnaccessData(HDDEDATA h) { return h != 0; } BOOL WINAPI DdeFreeDataHandle(HDDEDATA h) { Dato *d = (void *)h; if (!d) return FALSE; xfree(d->p); xfree(d); return TRUE; }
DWORD WINAPI DdeGetData(HDDEDATA h, LPBYTE o, DWORD m, DWORD at) { Dato *d = (void *)h; if (!d || at > d->n) return 0; if (!o) return d->n - at; m = MINI(m, d->n - at); memcpy(o, d->p + at, m); return m; }
HCONV WINAPI DdeConnect(DWORD i, HSZ a, HSZ b, PCONVCONTEXT c) {
    WCHAR p[260]; Ist *s = ist(i); if (!a || !b || !s) { g_ddeerr = DMLERR_INVALIDPARAMETER; return 0; } canale_dde(a, p); HANDLE h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0); if (h == INVALID_HANDLE_VALUE) { g_ddeerr = DMLERR_NO_CONV_ESTABLISHED; return 0; }
    Conv *v = xalloc(sizeof *v); *v = (Conv) { h, a, b, i, s->uni }; DWORD r = 0; u8 *o = xmalloc(D_MAX); const WCHAR *t = ((Nome *)b)->s; int k = dde_parla(v, D_COLLEGA, 0, t, wcslen(t) * 2 + 2, "", 0, 10000, &r, o); xfree(o); if (k < 0 || !r) { CloseHandle(h); xfree(v); g_ddeerr = DMLERR_NO_CONV_ESTABLISHED; return 0; } g_ddeerr = 0; return (HCONV)v;
}
HCONV WINAPI DdeReconnect(HCONV h) { g_ddeerr = DMLERR_NO_CONV_ESTABLISHED; return 0; } BOOL WINAPI DdeDisconnect(HCONV h) { Conv *v = (Conv *)h; if (!v) return FALSE; CloseHandle(v->h); xfree(v); return TRUE; }
HDDEDATA WINAPI DdeClientTransaction(LPBYTE p, DWORD n, HCONV h, HSZ s, UINT f, UINT t, DWORD ms, LPDWORD r) {
    Conv *v = (Conv *)h; if (r) *r = 0; if (!v) { g_ddeerr = DMLERR_NO_CONV_ESTABLISHED; return 0; } if (n == 0xFFFFFFFF) { Dato *d = (void *)p; p = d->p; n = d->n; }
    int tipo = t == XTYP_EXECUTE ? D_ESEGUI : t == XTYP_POKE ? D_SCRIVI : t == XTYP_REQUEST ? D_CHIEDI : 0; if (!tipo) { g_ddeerr = DMLERR_NOTPROCESSED; return 0; }
    const WCHAR *c = s ? ((Nome *)s)->s : 0; u8 *o = xmalloc(D_MAX); DWORD e = 0; int k = dde_parla(v, tipo, f, c ? (void *)c : "", c ? wcslen(c) * 2 + 2 : 0, p ? (void *)p : "", p ? n : 0, ms == TIMEOUT_ASYNC ? 10000 : ms, &e, o); HDDEDATA d = 0;
    if (k < 0) g_ddeerr = k == -2 ? tipo == D_ESEGUI ? DMLERR_EXECACKTIMEOUT : DMLERR_DATAACKTIMEOUT : DMLERR_SERVER_DIED; else { if (r) *r = e; if (!(e & DDE_FACK)) g_ddeerr = e & DDE_FBUSY ? DMLERR_BUSY : DMLERR_NOTPROCESSED; else { g_ddeerr = 0; d = tipo == D_CHIEDI ? DdeCreateDataHandle(v->id, o + 4, k, 0, 0, 0, 0) : (HDDEDATA)1; } } xfree(o); return d;
}
BOOL WINAPI DdeAbandonTransaction(DWORD i, HCONV h, DWORD t) { return FALSE; }
HDDEDATA WINAPI DdeNameService(DWORD i, HSZ a, HSZ b, UINT c) { Ist *s = ist(i); if (!s) return 0; if (a && s->w && c & DNS_REGISTER) { Serv *v = xalloc(sizeof *v); v->id = i; v->nome = a; DdeKeepStringHandle(i, a); CloseHandle(CreateThread(0, 65536, dde_ascolta, v, 0, 0)); } return (HDDEDATA)1; } BOOL WINAPI DdePostAdvise(DWORD i, HSZ a, HSZ b) { return TRUE; } UINT WINAPI DdeQueryConvInfo(HCONV h, DWORD t, PCONVINFO c) { Conv *v = (Conv *)h; if (!v || !c) { g_ddeerr = DMLERR_NO_CONV_ESTABLISHED; return 0; } DWORD n = c->cb; memset(c, 0, MINI(n, sizeof *c)); c->cb = n; c->hszSvcPartner = v->serv; c->hszTopic = v->topic; c->wStatus = ST_CONNECTED; c->wConvst = XST_CONNECTED; return n; }

// ---------------- libreria C ----------------
size_t strftime(char *, size_t, const char *, const void *); size_t wcsftime(WCHAR *, size_t, const WCHAR *, const void *);
static WCHAR *nomi(const LCTYPE *a, const LCTYPE *b, int n) { WCHAR *o = malloc(4096); int k = 0; for (int i = 0; i < n; i++) for (int j = 0; j < 2; j++) { o[k++] = ':'; k += GetLocaleInfoW(0x409, (j ? b : a)[i], o + k, 60) - 1; } o[k] = 0; return o; }
static WCHAR *giorni(void) { LCTYPE a[7], b[7]; for (int i = 0; i < 7; i++) a[i] = LOCALE_SABBREVDAYNAME1 + (i + 6) % 7, b[i] = LOCALE_SDAYNAME1 + (i + 6) % 7; return nomi(a, b, 7); } static WCHAR *mesi(void) { LCTYPE a[12], b[12]; for (int i = 0; i < 12; i++) a[i] = LOCALE_SABBREVMONTHNAME1 + i, b[i] = LOCALE_SMONTHNAME1 + i; return nomi(a, b, 12); }
static char *stretti(WCHAR *w) { char *o = malloc(wcslen(w) * 4 + 1); int i = 0; do o[i] = (char)w[i]; while (w[i++]); free(w); return o; }
WCHAR *_W_Getdays(void) { return giorni(); } WCHAR *_W_Getmonths(void) { return mesi(); } char *_Getdays(void) { return stretti(giorni()); } char *_Getmonths(void) { return stretti(mesi()); }
void *_Gettnames(void) { return calloc(1, 512); } void *_W_Gettnames(void) { return calloc(1, 512); }
size_t _Strftime(char *o, size_t n, const char *f, const void *t, void *l) { return strftime(o, n, f, t); } size_t _Wcsftime(WCHAR *o, size_t n, const WCHAR *f, const void *t, void *l) { return wcsftime(o, n, f, t); }
int _get_stream_buffer_pointers(FI *f, char ***b, char ***p, int **n) { if (b) *b = &f->_base; if (p) *p = &f->_ptr; if (n) *n = &f->_cnt; return 0; }
int __fpe_flt_rounds(void) { return 1; } int _resetstkoflw(void) { return 1; } size_t __strncnt(const char *s, size_t n) { size_t i = 0; while (i < n && s[i]) i++; return i; }
static char *const g_err[] = { "No error", "Operation not permitted", "No such file or directory", "No such process", "Interrupted function call", "Input/output error", "No such device or address", "Arg list too long", "Exec format error", "Bad file descriptor", "No child processes", "Resource temporarily unavailable", "Not enough space", "Permission denied", "Bad address", "Unknown error", "Resource device", "File exists", "Improper link", "No such device", "Not a directory", "Is a directory", "Invalid argument", "Too many open files in system", "Too many open files", "Inappropriate I/O control operation", "Unknown error", "File too large", "No space left on device", "Invalid seek", "Read-only file system", "Too many links", "Broken pipe", "Domain error", "Result too large", "Unknown error", "Resource deadlock avoided", "Unknown error", "Filename too long", "No locks available", "Function not implemented", "Directory not empty", "Illegal byte sequence", "Unknown error" };
char **__sys_errlist(void) { return (char **)g_err; } int *__sys_nerr(void) { static int n = LEN(g_err) - 1; return &n; }
double nan(const char *s) { return __builtin_nan(""); } float nanf(const char *s) { return __builtin_nanf(""); }
float nextafterf(float a, float b) { union { float f; i32 i; } u = { a }; if (a != a || b != b) return a + b; if (a == b) return b; if (a == 0) { u.i = b > 0 ? 1 : (i32)0x80000001; return u.f; } u.i += (a < b) == (a > 0) ? 1 : -1; return u.f; }
int ilogb(double); int ilogbf(float x) { return ilogb(x); }
float fmaf(float a, float b, float c) { // prodotto esatto in double; la somma arrotonda verso il dispari, cosi' il secondo arrotondamento non sbaglia
    double p = (double)a * b, s = p + c, t = s - p, e = (p - (s - t)) + (c - t); union { double f; u64 i; } u = { s }; if (e != 0 && e == e && !(u.i & 1)) u.i += (e > 0) == (s > 0) ? 1 : -1; return (float)u.f; }
WCHAR *_wgetdcwd(int d, WCHAR *b, int n) { WCHAR t[MAX_PATH], r[4] = { 'A' + d - 1, ':', '.', 0 }; DWORD l = d ? GetFullPathNameW(r, MAX_PATH, t, 0) : GetCurrentDirectoryW(MAX_PATH, t); if (!l) return 0; if (!b) b = malloc(MAXI((int)l + 1, n) * 2); else if ((int)l >= n) return 0; memcpy(b, t, (l + 1) * 2); return b; }
#if !RVA64
// Le versioni che il compilatore di Microsoft chiama con gli argomenti nei registri SSE.
#define SSE1(N) asm(".globl __libm_sse2_" #N "_precise\n__libm_sse2_" #N "_precise:\n sub $12,%esp\n movsd %xmm0,(%esp)\n call _" #N "\n fstpl (%esp)\n movsd (%esp),%xmm0\n add $12,%esp\n ret\n");
SSE1(acos) SSE1(asin) SSE1(atan) SSE1(cos) SSE1(exp) SSE1(log) SSE1(log10) SSE1(sin) SSE1(tan)
asm(".globl __libm_sse2_sqrt_precise\n__libm_sse2_sqrt_precise:\n sqrtsd %xmm0,%xmm0\n ret\n.globl __libm_sse2_pow_precise\n__libm_sse2_pow_precise:\n sub $20,%esp\n movsd %xmm0,(%esp)\n movsd %xmm1,8(%esp)\n call _pow\n fstpl (%esp)\n movsd (%esp),%xmm0\n add $20,%esp\n ret\n");
#endif

// ---------------- numeri, luoghi, percorsi ----------------
int WINAPI GetNumberFormatEx(LPCWSTR l, DWORD f, LPCWSTR v, const NUMBERFMTW *n, LPWSTR o, int c) { return GetNumberFormatW(l ? LocaleNameToLCID(l, 0) : LOCALE_USER_DEFAULT, f, v, n, o, c); }
int WINAPI GetCurrencyFormatW(LCID l, DWORD f, LPCWSTR v, const CURRENCYFMTW *p, LPWSTR o, int n) { WCHAR t[260], r[300], y[8]; NUMBERFMTW q; if (p) { q = (NUMBERFMTW) { p->NumDigits, p->LeadingZero, p->Grouping, p->lpDecimalSep, p->lpThousandSep, 1 }; wcsncpy(y, p->lpCurrencySymbol, 7); y[7] = 0; } else if (!GetLocaleInfoW(l, LOCALE_SCURRENCY, y, 8)) return 0; int g = *v == '-'; if (!GetNumberFormatW(l, f, v + g, p ? &q : 0, t, 260)) return 0; int dopo = p ? p->PositiveOrder & 1 : PRIMARYLANGID(l) != LANG_ENGLISH; int k = sfW(r, 300, dopo ? L"%s%s %s" : L"%s%s%s", g ? L"-" : L"", dopo ? t : y, dopo ? y : t) + 1; if (!n) return k; if (n < k) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); wcscpy(o, r); return k; }
int WINAPI GetCurrencyFormatEx(LPCWSTR l, DWORD f, LPCWSTR v, const CURRENCYFMTW *n, LPWSTR o, int c) { return GetCurrencyFormatW(l ? LocaleNameToLCID(l, 0) : LOCALE_USER_DEFAULT, f, v, n, o, c); }
int WINAPI ResolveLocaleName(LPCWSTR n, LPWSTR o, int c) { LCID l = n ? LocaleNameToLCID(n, 0) : GetUserDefaultLCID(); if (!l && n && *n) { WCHAR t[4] = { n[0], n[0] ? n[1] : 0, 0 }; l = LocaleNameToLCID(t, 0); } return LCIDToLocaleName(l ? l : 0x409, o, c, 0); }
GEOID WINAPI GetUserGeoID(GEOCLASS c) { return PRIMARYLANGID(GetUserDefaultLangID()) == LANG_ITALIAN ? 118 : 244; }
int WINAPI GetGeoInfoW(GEOID g, GEOTYPE t, LPWSTR o, int n, LANGID l) { const WCHAR *s = g == 118 ? t == GEO_ISO2 ? L"IT" : t == GEO_ISO3 ? L"ITA" : t == GEO_FRIENDLYNAME ? L"Italy" : 0 : g == 244 ? t == GEO_ISO2 ? L"US" : t == GEO_ISO3 ? L"USA" : t == GEO_FRIENDLYNAME ? L"United States" : 0 : 0; if (!s) FAIL(ERROR_INVALID_PARAMETER, 0); int k = wcslen(s) + 1; if (!n) return k; if (n < k) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); wcscpy(o, s); return k; }
int WINAPI PathResolve(LPWSTR p, void *d, UINT f) { WCHAR *t = fullpath(p); int ok = GetFileAttributesW(t) != INVALID_FILE_ATTRIBUTES; if (!ok) { WCHAR b[MAX_PATH]; ok = SearchPathW(0, p, L".exe", MAX_PATH, b, 0) != 0; if (ok) wcscpy(p, b); } else if (wcslen(t) < MAX_PATH) wcscpy(p, t); xfree(t); return ok || !(f & 1); }
HANDLE WINAPI OpenSemaphoreA(DWORD a, BOOL i, LPCSTR n) { WCHAR *w = A2W(n); HANDLE h = OpenSemaphoreW(a, i, w); xfree(w); return h; }
void WINAPI FatalAppExitW(UINT a, LPCWSTR s) { MessageBoxW(0, s, 0, MB_OK | MB_ICONERROR); ExitProcess(1); }
BOOL WINAPI CryptStringToBinaryW(LPCWSTR, DWORD, DWORD, BYTE *, DWORD *, DWORD *, DWORD *); BOOL WINAPI CryptStringToBinaryA(LPCSTR s, DWORD n, DWORD f, BYTE *b, DWORD *z, DWORD *k, DWORD *o) { if (!n) n = strlen(s); WCHAR *w = xalloc((n + 1) * 2); for (DWORD i = 0; i < n; i++) w[i] = (u8)s[i]; BOOL r = CryptStringToBinaryW(w, n, f, b, z, k, o); xfree(w); return r; }
void WINAPI CryptMemFree(LPVOID p) { LocalFree(p); }
BOOL WINAPI CreateProcessAsUserW(HANDLE t, LPCWSTR a, LPWSTR c, LPSECURITY_ATTRIBUTES p, LPSECURITY_ATTRIBUTES q, BOOL h, DWORD f, LPVOID e, LPCWSTR d, LPSTARTUPINFOW s, LPPROCESS_INFORMATION i) { return CreateProcessW(a, c, p, q, h, f, e, d, s, i); }
BOOL WINAPI GetTextExtentPointI(HDC h, LPWORD g, int n, LPSIZE s) { TEXTMETRICW t; if (!GetTextMetricsW(h, &t)) return FALSE; s->cx = 0; s->cy = t.tmHeight; for (int i = 0; i < n; i++) { ABC a; if (GetCharABCWidthsI(h, 0, 1, g + i, &a)) s->cx += a.abcA + (int)a.abcB + a.abcC; } return TRUE; }
HBRUSH WINAPI CreateDIBPatternBrushPt(const void *p, UINT u) { const BITMAPINFO *b = p; HDC d = GetDC(0); int pal = b->bmiHeader.biBitCount <= 8 ? (b->bmiHeader.biClrUsed ? b->bmiHeader.biClrUsed : 1 << b->bmiHeader.biBitCount) * (u == DIB_PAL_COLORS ? 2 : 4) : b->bmiHeader.biCompression == BI_BITFIELDS ? 12 : 0; HBITMAP m = CreateDIBitmap(d, &b->bmiHeader, CBM_INIT, (const u8 *)p + b->bmiHeader.biSize + pal, b, u); ReleaseDC(0, d); HBRUSH r = m ? CreatePatternBrush(m) : 0; DeleteObject(m); return r; }
HBRUSH WINAPI CreateDIBPatternBrush(HGLOBAL g, UINT u) { void *p = GlobalLock(g); HBRUSH b = p ? CreateDIBPatternBrushPt(p, u) : 0; GlobalUnlock(g); return b; }
BOOL WINAPI GetUpdatedClipboardFormats(PUINT f, UINT n, PUINT o) { UINT k = 0, x = 0; if (!OpenClipboard(0)) return FALSE; while ((x = EnumClipboardFormats(x))) { if (k < n) f[k] = x; k++; } CloseClipboard(); *o = k; if (k > n) FAIL(ERROR_INSUFFICIENT_BUFFER, FALSE); return TRUE; }
void *WINAPI Direct3DCreate9(UINT v) { return 0; }
void WINAPI D2D1MakeRotateMatrix(FLOAT a, FLOAT cx, FLOAT cy, FLOAT *m) { extern double sin(double), cos(double); FLOAT r = a * 3.14159265358979f / 180, c = (FLOAT)cos(r), s = (FLOAT)sin(r); m[0] = c; m[1] = s; m[2] = -s; m[3] = c; m[4] = cx - cx * c + cy * s; m[5] = cy - cx * s - cy * c; }
ULONG __cdecl CreateFontPackage(void *a, ULONG b, void **c, ULONG *d, ULONG *e, USHORT f, USHORT g, USHORT h, USHORT i, USHORT j, USHORT k, void *l, USHORT m, void *n, void *o, void *p, void *q) { return 1000; }
DWORD WINAPI WNetGetUserW(LPCWSTR n, LPWSTR o, LPDWORD l) { DWORD k = *l; if (!GetUserNameW(o, &k)) { *l = k; return ERROR_MORE_DATA; } *l = k; return 0; }
LPCWSTR WINAPI PropVariantToStringWithDefault(const PROPVARIANT *v, LPCWSTR d) { return v->vt == VT_LPWSTR && v->pwszVal ? v->pwszVal : v->vt == VT_BSTR && v->bstrVal ? v->bstrVal : d; }

BOOL WINAPI SymFromAddr(HANDLE p, DWORD64 a, DWORD64 *d, void *s) { FAIL(ERROR_NOT_SUPPORTED, FALSE); }

// ---------------- percorsi lunghi e console, come li usa Python ----------------
static const WCHAR *dopo_radice(const WCHAR *p) { if (!_wcsnicmp(p, L"\\\\?\\UNC\\", 8)) p += 6; else if (!wcsncmp(p, L"\\\\?\\", 4)) p += 4; if (p[0] && p[1] == ':') return p + 2 + (p[2] == '\\'); if (p[0] == '\\' && p[1] == '\\') { p += 2; for (int i = 0; i < 2; i++) { while (*p && *p != '\\') p++; if (*p) p++; } return p; } return *p == '\\' ? p + 1 : 0; }
HRESULT WINAPI PathCchSkipRoot(PCWSTR p, PCWSTR *o) { const WCHAR *r = p && *p ? dopo_radice(p) : 0; if (!r) return E_INVALIDARG; *o = r; return S_OK; }
BOOL WINAPI PathCanonicalizeW(LPWSTR, LPCWSTR);
HRESULT WINAPI PathCchCanonicalizeEx(PWSTR o, size_t n, PCWSTR p, ULONG f) { WCHAR *t = xalloc((wcslen(p) + 8) * 2); PathCanonicalizeW(t, p); if (!*t) wcscpy(t, L"\\"); HRESULT r = wcslen(t) < n ? S_OK : HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER); if (!r) wcscpy(o, t); else if (n) *o = 0; xfree(t); return r; } HRESULT WINAPI PathCchCanonicalize(PWSTR o, size_t n, PCWSTR p) { return PathCchCanonicalizeEx(o, n, p, 0); }
HRESULT WINAPI PathCchCombineEx(PWSTR o, size_t n, PCWSTR a, PCWSTR b, ULONG f) {
    if (!a) a = L""; if (!b) b = L""; WCHAR *t = xalloc((wcslen(a) + wcslen(b) + 4) * 2); const WCHAR *r = dopo_radice(b);
    if (r && !(b[0] == '\\' && b[1] != '\\')) wcscpy(t, b); else if (r) { const WCHAR *q = dopo_radice(a); int k = q ? (int)(q - a) : 0; memcpy(t, a, k * 2); while (k && t[k - 1] == '\\') k--; wcscpy(t + k, b); } else { wcscpy(t, a); int k = wcslen(t); if (k && *b && t[k - 1] != '\\') t[k++] = '\\'; wcscpy(t + k, b); }
    HRESULT h = PathCchCanonicalizeEx(o, n, t, f); xfree(t); return h;
}
HRESULT WINAPI PathCchCombine(PWSTR o, size_t n, PCWSTR a, PCWSTR b) { return PathCchCombineEx(o, n, a, b, 0); }
intptr_t _wspawnv(int, const WCHAR *, const WCHAR *const *); intptr_t _wspawnve(int, const WCHAR *, const WCHAR *const *, const WCHAR *const *); intptr_t _wexecv(const WCHAR *f, const WCHAR *const *v) { return _wspawnv(2, f, v); } intptr_t _wexecve(const WCHAR *f, const WCHAR *const *v, const WCHAR *const *e) { return _wspawnve(2, f, v, e); }
wint_t _putwch(WCHAR c) { DWORD k; return WriteConsoleW(GetStdHandle(STD_OUTPUT_HANDLE), &c, 1, &k, 0) ? c : 0xFFFF; } int _ungetch(int); wint_t _ungetwch(wint_t c) { return _ungetch(c) < 0 ? 0xFFFF : c; }
