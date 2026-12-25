// Eccezioni del C++ di Microsoft (tabelle "FuncInfo" generate dal compilatore) e classi base del C++.
#include "osu.h"
#define CXX 0xE06D7363u
#define MG 0x19930520u
#ifdef _WIN64
typedef u32 Rp; // indirizzo relativo al modulo
#define R(b, x) ((void *)((u8 *)(b) + (x)))
#else
typedef void *Rp;
#define R(b, x) ((void *)(x))
#endif
typedef struct { void *vt; void *undec; char name[1]; } Ti;
typedef struct { u32 props; Rp ti; int mdisp, pdisp, vdisp; u32 size; Rp copy; } Cty;
typedef struct { u32 n; Rp t[1]; } Cta;
typedef struct { u32 attr; Rp dtor, fwd, cta; } Thr;
typedef struct { u32 flags; Rp ti; int off; Rp h;
#ifdef _WIN64
    u32 frame;
#endif
} Cat;
typedef struct { int lo, hi, chi; u32 n; Rp c; } Try;
typedef struct { int to; Rp act; } Uw;
typedef struct { u32 magic; int nst; Rp uw; u32 ntry; Rp tr; u32 nip; Rp ip;
#ifdef _WIN64
    int help;
#endif
    Rp es; int flags; } Fi_;
typedef struct { void *obj; Thr *t; u8 *base; int busy; } Cur;
static EXCEPTION_RECORD *incorso(EXCEPTION_RECORD *x, void *o, Thr *t, void *b);
static Cur *cur(void) { Tdata *t = td(); if (!t->excinfo[0]) t->excinfo[0] = xalloc(sizeof(Cur)); return t->excinfo[0]; }
#ifndef _WIN64
void osu_this1(void *f, void *self, void *a, int n);
asm(".globl _osu_this1\n_osu_this1:\n push %ebp\n mov %esp,%ebp\n mov 12(%ebp),%ecx\n cmpl $0,20(%ebp)\n je 2f\n cmpl $1,20(%ebp)\n je 1f\n push $1\n1: push 16(%ebp)\n2: call *8(%ebp)\n mov %ebp,%esp\n pop %ebp\n ret\n");
#else
static void osu_this1(void *f, void *self, void *a, int n) { ((void (*)(void *, void *, int))f)(self, a, 1); }
#endif
void __stdcall k__CxxThrowException(void *o, Thr *t) {
    u8 *b = 0; if (t) { Mod *m = mod_of(t); if (m) b = m->base; else if ((u8 *)t >= g_self) b = g_self; }
    if (t && uenv("OSU_ECC")) { Cta *q = R(b, t->cta); Cty *y = R(b, q->t[0]); Ti *w = R(b, y->ti); LOG("throw %s da %p", w->name, __builtin_return_address(0)); if (strstr(w->name, "@sun@com") && *(u8 **)o) LOG("  %S", (WCHAR *)(*(u8 **)o + 8)); }
    ULONG_PTR a[4] = { MG, (ULONG_PTR)o, (ULONG_PTR)t, (ULONG_PTR)b }; RaiseException(CXX, 1, RVA64 ? 4 : 3, a);
}
static void *adj(Cty *c, void *o) { if (!o) return o; if (c->pdisp >= 0) { int *vb = *(int **)((u8 *)o + c->pdisp); o = (u8 *)o + c->pdisp + *(int *)((u8 *)vb + c->vdisp); } return (u8 *)o + c->mdisp; }
static Cty *match(Thr *t, u8 *tb, Cat *c, u8 *cb) {
    Ti *w = c->ti ? R(cb, c->ti) : 0; Cta *a = R(tb, t->cta); if (!w || !w->name[0]) return (Cty *)R(tb, a->t[0]);
    if (c->flags & 0x80) return 0;
    for (u32 i = 0; i < a->n; i++) { Cty *y = R(tb, a->t[i]); Ti *k = R(tb, y->ti); if (strcmp(k->name, w->name)) continue; if (y->props & 2 && !(c->flags & 8)) continue; if (t->attr & 1 && !(c->flags & 1)) continue; if (t->attr & 2 && !(c->flags & 2)) continue; return y; }
    return 0;
}
static void putobj(void *o, u8 *frame, Cat *c, Cty *y, u8 *tb) {
    if (!c->ti || !c->off) return; void **d = (void **)(frame + c->off);
    if (c->flags & 8) *d = adj(y, o); else if (y->props & 1) { memmove(d, o, y->size); if (y->size == sizeof(void *)) *d = adj(y, *d); } else if (y->copy) osu_this1(R(tb, y->copy), d, adj(y, o), y->props & 4 ? 2 : 1); else memmove(d, adj(y, o), y->size);
}
static void destroy(void *o, Thr *t, u8 *tb) { if (o && t && t->dtor) osu_this1(R(tb, t->dtor), o, 0, 0); }
#ifdef _WIN64
void osu_consol(CONTEXT *c, void *cb, EXCEPTION_RECORD *r) __attribute__((noreturn));
// Chiama il blocco catch come se partisse dalla funzione che lo contiene (la pila di chi ha lanciato resta sotto).
asm(".text\n.globl osu_consol\n.def osu_consol; .scl 2; .type 32; .endef\n.seh_proc osu_consol\nosu_consol:\n and $-16,%rsp\n sub $40,%rsp\n .seh_pushframe\n sub $0x108,%rsp\n .seh_stackalloc 0x108\n"
    " mov %rbx,0x20(%rsp)\n .seh_savereg %rbx,0x20\n mov %rbp,0x28(%rsp)\n .seh_savereg %rbp,0x28\n mov %rsi,0x30(%rsp)\n .seh_savereg %rsi,0x30\n mov %rdi,0x38(%rsp)\n .seh_savereg %rdi,0x38\n mov %r12,0x40(%rsp)\n .seh_savereg %r12,0x40\n mov %r13,0x48(%rsp)\n .seh_savereg %r13,0x48\n mov %r14,0x50(%rsp)\n .seh_savereg %r14,0x50\n mov %r15,0x58(%rsp)\n .seh_savereg %r15,0x58\n"
    ".seh_endprologue\n mov 0xf8(%rcx),%rax\n mov %rax,0x108(%rsp)\n mov 0x98(%rcx),%rax\n mov %rax,0x120(%rsp)\n"
    " mov 0x90(%rcx),%rax\n mov %rax,0x20(%rsp)\n mov 0xa0(%rcx),%rax\n mov %rax,0x28(%rsp)\n mov 0xa8(%rcx),%rax\n mov %rax,0x30(%rsp)\n mov 0xb0(%rcx),%rax\n mov %rax,0x38(%rsp)\n mov 0xd8(%rcx),%rax\n mov %rax,0x40(%rsp)\n mov 0xe0(%rcx),%rax\n mov %rax,0x48(%rsp)\n mov 0xe8(%rcx),%rax\n mov %rax,0x50(%rsp)\n mov 0xf0(%rcx),%rax\n mov %rax,0x58(%rsp)\n"
    " mov %rcx,%rbx\n mov %r8,%rcx\n call *%rdx\n mov %rax,0xf8(%rbx)\n mov %rbx,%rcx\n call osu_restore\n ud2\n.seh_endproc\n");
static int ipst(Fi_ *f, u8 *b, u64 pc) { struct { u32 ip; int st; } *m = R(b, f->ip); int s = -1; u32 r = (u32)(pc - P(b)); for (u32 i = 0; i < f->nip && m[i].ip <= r; i++) s = m[i].st; return s; }
static void lunw(Fi_ *f, u8 *b, u64 frame, u64 pc, int to) { int *h = (int *)(frame + f->help), s = *h == -2 ? ipst(f, b, pc) : *h; Uw *u = R(b, f->uw); while (s > to && s >= 0 && s < f->nst) { int k = s; s = u[k].to; *h = s; if (u[k].act) ((void (*)(u64, u64))R(b, u[k].act))(0, frame); } *h = s; }
static void *catchcb(EXCEPTION_RECORD *r) {
    u64 fr = r->ExceptionInformation[1]; Cur *c = cur(), old = *c; c->obj = (void *)r->ExceptionInformation[3]; c->t = (Thr *)r->ExceptionInformation[4]; c->base = (u8 *)r->ExceptionInformation[5]; c->busy = 1; Fi_ *f = (Fi_ *)r->ExceptionInformation[6]; *(int *)(fr + f->help) = -2; EXCEPTION_RECORD x, *vx = incorso(&x, c->obj, c->t, c->base);
    void *ret = ((void *(*)(u64, u64))r->ExceptionInformation[2])(0, fr); destroy(c->obj, c->t, c->base); *c = old; td()->excinfo[1] = vx; return ret;
}
EXCEPTION_DISPOSITION __CxxFrameHandler3(PEXCEPTION_RECORD r, u64 frame, PCONTEXT ctx, PDISPATCHER_CONTEXT d) {
    u8 *b = (u8 *)d->ImageBase; Fi_ *f = R(b, *(u32 *)d->HandlerData); u64 of = frame; int ul = -1; if ((f->magic & 0x1FFFFFFF) - MG > 2) return 1;
    for (int i = f->ntry; i > 0; i--) { Try *t = (Try *)R(b, f->tr) + i - 1; for (u32 j = 0; j < t->n; j++) { Cat *c = (Cat *)R(b, t->c) + j; if (c->h == d->FunctionEntry->BeginAddress) { ul = t->hi; of = *(u64 *)(frame + c->frame); } } }
    if (r->ExceptionFlags & 6) { if (f->nst && r->ExceptionFlags & 0x20 && r->ExceptionCode == 0x80000029 && r->NumberParameters >= 8 && r->ExceptionInformation[1] == of) lunw(f, b, of, d->ControlPc, (int)r->ExceptionInformation[7]); else if (f->nst) lunw(f, b, of, d->ControlPc, ul); return 1; }
    if (!f->ntry || r->ExceptionCode != CXX) return 1; void *o = (void *)r->ExceptionInformation[1]; Thr *t = (Thr *)r->ExceptionInformation[2]; u8 *tb = (u8 *)r->ExceptionInformation[3]; if (!o && !t) { Cur *c = cur(); o = c->obj; t = c->t; tb = c->base; if (!t) return 1; }
    int st = ipst(f, b, d->ControlPc);
    for (u32 i = 0; i < f->ntry; i++) { Try *y = (Try *)R(b, f->tr) + i; if (st < y->lo || st > y->hi) continue;
        for (u32 j = 0; j < y->n; j++) { Cat *c = (Cat *)R(b, y->c) + j; Cty *q = match(t, tb, c, b); if (!q) continue; if (c->ti) putobj(o, (u8 *)of, c, q, tb);
            EXCEPTION_RECORD x; memset(&x, 0, sizeof x); x.ExceptionCode = 0x80000029; x.ExceptionFlags = 1; x.NumberParameters = 8; ULONG_PTR *a = x.ExceptionInformation; a[0] = P(catchcb); a[1] = of; a[2] = P(R(b, c->h)); a[3] = P(o); a[4] = P(t); a[5] = P(tb); a[6] = P(f); a[7] = (ULONG_PTR)(i64)y->lo; a[7] = (ULONG_PTR)(i64)(y->lo - 0);
            { Uw *u = R(b, f->uw); a[7] = (ULONG_PTR)(i64)u[y->lo].to; } CONTEXT cx; RtlUnwindEx((void *)frame, (void *)d->ControlPc, &x, 0, &cx, 0); } }
    return 1;
}
EXCEPTION_DISPOSITION __CxxFrameHandler(PEXCEPTION_RECORD r, u64 f, PCONTEXT c, PDISPATCHER_CONTEXT d) { return __CxxFrameHandler3(r, f, c, d); } EXCEPTION_DISPOSITION __CxxFrameHandler2(PEXCEPTION_RECORD r, u64 f, PCONTEXT c, PDISPATCHER_CONTEXT d) { return __CxxFrameHandler3(r, f, c, d); }
#else
typedef struct Rg { struct Rg *next; void *h; int st; } Rg; int osu_ebp_call(void *f, void *ebp); void osu_ebp_jmp(void *f, void *ebp, void *esp) __attribute__((noreturn));
static void lunw(Fi_ *f, Rg *g, int to) { Uw *u = f->uw; while (g->st != to && g->st >= 0 && g->st < f->nst) { int k = g->st; g->st = u[k].to; if (u[k].act) osu_ebp_call(u[k].act, (u8 *)g + 12); } }
// Un catch che esce con un'altra eccezione (o con "throw;") deve lasciare tutto come prima: puntatore dello stack, eccezione in corso, oggetto preso.
typedef struct { Rg *next; int (*h)(EXCEPTION_RECORD *, void *, CONTEXT *, void *); Rg *g; void *esp, *o; Thr *t; Cur old; EXCEPTION_RECORD *vx; } Presa;
static int presa_via(EXCEPTION_RECORD *r, void *f, CONTEXT *c, void *d) {
    if (!(r->ExceptionFlags & 6)) return 1; Presa *p = f; Cur *k = cur(); int ancora = r->ExceptionCode == CXX && !r->ExceptionInformation[1] && !r->ExceptionInformation[2];
    ((void **)p->g)[-1] = p->esp; if (!ancora) destroy(p->o, p->t, 0); *k = p->old; td()->excinfo[1] = p->vx; return 1;
}
int __attribute__((used)) osu_cxx(Fi_ *f, EXCEPTION_RECORD *r, Rg *g, CONTEXT *ctx, void *disp) {
    if ((f->magic & 0x1FFFFFFF) - MG > 2) return 1; if (r->ExceptionFlags & 6) { if (f->nst) lunw(f, g, -1); return 1; }
    if (!f->ntry || r->ExceptionCode != CXX) return 1; void *o = (void *)r->ExceptionInformation[1]; Thr *t = (Thr *)r->ExceptionInformation[2]; if (!o && !t) { Cur *c = cur(); o = c->obj; t = c->t; if (!t) return 1; }
    int st = g->st; u8 *ebp = (u8 *)g + 12;
    for (u32 i = 0; i < f->ntry; i++) { Try *y = (Try *)f->tr + i; if (st < y->lo || st > y->hi) continue;
        for (u32 j = 0; j < y->n; j++) { Cat *c = (Cat *)y->c + j; Cty *q = match(t, 0, c, 0); if (!q) continue; if (c->ti) putobj(o, ebp, c, q, 0);
            RtlUnwind(g, 0, r, 0); lunw(f, g, ((Uw *)f->uw)[y->lo].to); g->st = y->hi + 1; void *esp = ((void **)g)[-1]; Cur *k = cur(), old = *k; k->obj = o; k->t = t; k->busy = 1;
            EXCEPTION_RECORD x; Presa p = { g, presa_via, g, esp, o, t, old, incorso(&x, o, t, 0) }; *(void **)teb() = &p;
            void *ret = (void *)osu_ebp_call(c->h, ebp); destroy(o, t, 0); *k = old; td()->excinfo[1] = p.vx; ((void **)g)[-1] = esp; *(Rg **)teb() = g; osu_ebp_jmp(ret, ebp, esp); } }
    return 1;
}
asm(".globl ___CxxFrameHandler\n___CxxFrameHandler:\n.globl ___CxxFrameHandler3\n___CxxFrameHandler3:\n.globl ___CxxFrameHandler2\n___CxxFrameHandler2:\n push 16(%esp)\n push 16(%esp)\n push 16(%esp)\n push 16(%esp)\n push %eax\n call _osu_cxx\n add $20,%esp\n ret\n"
    ".globl __EH_prolog\n__EH_prolog:\n push $-1\n push %eax\n push %fs:0\n mov 12(%esp),%eax\n mov %esp,%fs:0\n mov %ebp,12(%esp)\n lea 12(%esp),%ebp\n push %eax\n ret\n");
void osu_restype_(void) {}
void WINAPI __CxxLongjmpUnwind(void *b) { struct { u32 r[6]; Rg *g; int st; u32 ck; void *uw; Fi_ *f; } *j = b; if (j->f) lunw(j->f, j->g, j->st); }
#endif
void *__AdjustPointer(void *t, const int *d) { u8 *r = (u8 *)t + d[0]; if (d[1] >= 0) r += d[1] + *(int *)(*(u8 **)((u8 *)t + d[1]) + d[2]); return r; }
static EXCEPTION_RECORD *incorso(EXCEPTION_RECORD *x, void *o, Thr *t, void *b) { EXCEPTION_RECORD *v = td()->excinfo[1]; memset(x, 0, sizeof *x); x->ExceptionCode = CXX; x->ExceptionFlags = 1; x->NumberParameters = b ? 4 : 3; x->ExceptionInformation[0] = MG; x->ExceptionInformation[1] = P(o); x->ExceptionInformation[2] = P(t); x->ExceptionInformation[3] = P(b); td()->excinfo[1] = x; return v; }
int __uncaught_exception(void) { return 0; } int __uncaught_exceptions(void) { return 0; } void **__current_exception(void) { return (void **)&td()->excinfo[1]; } void **__current_exception_context(void) { return (void **)&td()->excinfo[2]; } int *__processing_throw(void) { static int z; return &z; } int _is_exception_typeof(void *t, void *p) { return 0; } void __std_terminate(void) { extern void terminate(void); terminate(); } void __CxxUnregisterExceptionObject(void *a, int b) {} int __CxxRegisterExceptionObject(void *a, void *b) { return 1; } int __CxxQueryExceptionSize(void) { return 64; } int __CxxDetectRethrow(void *p) { EXCEPTION_RECORD *r = *(EXCEPTION_RECORD **)p; return r && r->ExceptionCode == CXX && r->NumberParameters >= 3 && !r->ExceptionInformation[2]; } int __CxxExceptionFilter(void *a, void *b, int c, void *d) { return 0; } int __CppXcptFilter(unsigned long c, PEXCEPTION_POINTERS p) { return c == CXX ? UnhandledExceptionFilter(p) : 0; }
typedef struct { const char *w; char fr; } Sx; void __std_exception_copy(const Sx *a, Sx *b) { if (a->fr && a->w) { int n = strlen(a->w) + 1; char *p = malloc(n); memcpy(p, a->w, n); b->w = p; b->fr = 1; } else { b->w = a->w; b->fr = 0; } } void __std_exception_destroy(Sx *a) { if (a->fr) free((void *)a->w); a->w = 0; a->fr = 0; }
int __std_type_info_compare(const char *const *a, const char *const *b) { const char *x = (const char *)(a + 1), *y = (const char *)(b + 1); return x == y ? 0 : strcmp(x + 1, y + 1); } size_t __std_type_info_hash(const char *const *a) { const u8 *x = (const u8 *)(a + 1); size_t h = 2166136261u; while (*x) h = (h ^ *x++) * 16777619u; return h; } void __std_type_info_destroy_list(void *l) {}
static char *undec(const char *n) { char *o = xmalloc(strlen(n) + 8), *d = o; const char *p = n; if (!strncmp(p, ".?AV", 4)) { strcpy(o, "class "); p += 4; } else if (!strncmp(p, ".?AU", 4)) { strcpy(o, "struct "); p += 4; } else { strcpy(o, p + (*p == '.')); return o; } d = o + strlen(o); while (*p && *p != '@') *d++ = *p++; *d = 0; return o; } const char *__std_type_info_name(Ti *t, void *l) { const char **c = (const char **)&t->vt; if (!c[0]) c[0] = undec((char *)(c + 1)); return c[0]; }
// dynamic_cast e typeid
typedef struct { u32 sig, off, cd; Rp ti, ch; 
#ifdef _WIN64
    u32 self;
#endif
} Col; typedef struct { u32 sig, attr, n; Rp arr; } Chd; typedef struct { Rp ti; u32 nc; int m, p, v; u32 at; } Bcd;
static u8 *colb(Col *c) {
#ifdef _WIN64
    return c->sig ? (u8 *)c - c->self : (u8 *)GetModuleHandleW(0);
#else
    return 0;
#endif
}
void *__RTDynamicCast(void *p, long vf, Ti *src, Ti *dst, int isref) { if (!p) return 0; Col *c = (*(Col ***)((u8 *)p + vf * 0 + 0))[-1]; u8 *b = colb(c), *full = (u8 *)p - c->off; if (c->cd) full -= *(int *)((u8 *)p - c->cd); Chd *h = R(b, c->ch); Rp *a = R(b, h->arr); for (u32 i = 0; i < h->n; i++) { Bcd *d = R(b, a[i]); Ti *t = R(b, d->ti); if (t != dst && strcmp(t->name, dst->name)) continue; u8 *r = full + d->m; if (d->p >= 0) { u8 *vb = full + d->p; r = vb + *(int *)(*(u8 **)vb + d->v) + d->m; } return r; } return 0; }
void *__RTtypeid(void *p) { Col *c = (*(Col ***)p)[-1]; return R(colb(c), c->ti); } void *__RTCastToVoid(void *p) { Col *c = (*(Col ***)p)[-1]; return (u8 *)p - c->off; }
// classi "type_info" ed "exception" di msvcrt: i metodi ricevono l'oggetto in ecx (32 bit) o rcx
#ifdef _WIN64
#define TC
#define SELF(T) T *t
#define SELF1(T, A) T *t, A
#else
#define TC __attribute__((thiscall))
#define SELF(T) T *t
#define SELF1(T, A) T *t, A
#endif
typedef struct { void **vt; const char *w; int fr; } Ex; static void *TC exdel(SELF1(Ex, u32 f)); const char *TC cx_what(SELF(Ex)) { return t->w ? t->w : "Unknown exception"; } void *cx_vt[3] = { 0, exdel, cx_what }; void TC cx_dtor(SELF(Ex)) { t->vt = cx_vt + 1; if (t->fr) free((void *)t->w); } static void *TC exdel(SELF1(Ex, u32 f)) { cx_dtor(t); if (f & 1) free(t); return t; }
Ex *TC cx_ctor0(SELF(Ex)) { t->vt = cx_vt + 1; t->w = 0; t->fr = 0; return t; } Ex *TC cx_ctors(SELF1(Ex, const char *const *s)) { t->vt = cx_vt + 1; int n = strlen(*s) + 1; char *p = malloc(n); memcpy(p, *s, n); t->w = p; t->fr = 1; return t; } Ex *TC cx_ctorc(SELF1(Ex, const Ex *o)) { t->vt = cx_vt + 1; if (o->fr) { const char *s = o->w; return cx_ctors(t, &s); } t->w = o->w; t->fr = 0; return t; } Ex *TC cx_asg(SELF1(Ex, const Ex *o)) { if (t != o) { cx_dtor(t); cx_ctorc(t, o); } return t; }
void TC cx_tidtor(SELF(Ti)) {} static void *TC tidel(SELF1(Ti, u32 f)) { if (f & 1) free(t); return t; } void *cx_tivt[2] = { 0, tidel }; int TC cx_tieq(SELF1(Ti, const Ti *o)) { return !strcmp(t->name + 1, o->name + 1); } int TC cx_tine(SELF1(Ti, const Ti *o)) { return !cx_tieq(t, o); } const char *TC cx_tiname(SELF(Ti)) { if (!t->undec) t->undec = undec(t->name); return t->undec; } const char *TC cx_tiraw(SELF(Ti)) { return t->name; }
static const struct { const char *a, *b; void *f; } nt[] = {
    { "??1type_info@@UAE@XZ", "??1type_info@@UEAA@XZ", cx_tidtor }, { "??_7type_info@@6B@", "??_7type_info@@6B@", cx_tivt + 1 }, { "??8type_info@@QBEHABV0@@Z", "??8type_info@@QEBAHAEBV0@@Z", cx_tieq }, { "??9type_info@@QBEHABV0@@Z", "??9type_info@@QEBAHAEBV0@@Z", cx_tine }, { "?name@type_info@@QBEPBDXZ", "?name@type_info@@QEBAPEBDXZ", cx_tiname }, { "?raw_name@type_info@@QBEPBDXZ", "?raw_name@type_info@@QEBAPEBDXZ", cx_tiraw },
    { "??0exception@@QAE@XZ", "??0exception@@QEAA@XZ", cx_ctor0 }, { "??0exception@@QAE@ABQBD@Z", "??0exception@@QEAA@AEBQEBD@Z", cx_ctors }, { "??0exception@@QAE@ABV0@@Z", "??0exception@@QEAA@AEBV0@@Z", cx_ctorc }, { "??1exception@@UAE@XZ", "??1exception@@UEAA@XZ", cx_dtor }, { "??4exception@@QAEAAV0@ABV0@@Z", "??4exception@@QEAAAEAV0@AEBV0@@Z", cx_asg }, { "?what@exception@@UBEPBDXZ", "?what@exception@@UEBAPEBDXZ", cx_what }, { "??_7exception@@6B@", "??_7exception@@6B@", cx_vt + 1 } };
void *cx_find(const char *n) { for (int i = 0; i < LEN(nt); i++) if (!strcmp(n, nt[i].a) || !strcmp(n, nt[i].b)) return nt[i].f; return 0; }
