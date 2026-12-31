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
#if !ARM
// Chiama il blocco catch come se partisse dalla funzione che lo contiene (la pila di chi ha lanciato resta sotto).
asm(".text\n.globl osu_consol\n.def osu_consol; .scl 2; .type 32; .endef\n.seh_proc osu_consol\nosu_consol:\n and $-16,%rsp\n sub $40,%rsp\n .seh_pushframe\n sub $0x108,%rsp\n .seh_stackalloc 0x108\n"
    " mov %rbx,0x20(%rsp)\n .seh_savereg %rbx,0x20\n mov %rbp,0x28(%rsp)\n .seh_savereg %rbp,0x28\n mov %rsi,0x30(%rsp)\n .seh_savereg %rsi,0x30\n mov %rdi,0x38(%rsp)\n .seh_savereg %rdi,0x38\n mov %r12,0x40(%rsp)\n .seh_savereg %r12,0x40\n mov %r13,0x48(%rsp)\n .seh_savereg %r13,0x48\n mov %r14,0x50(%rsp)\n .seh_savereg %r14,0x50\n mov %r15,0x58(%rsp)\n .seh_savereg %r15,0x58\n"
    " movaps %xmm6,0x60(%rsp)\n .seh_savexmm %xmm6,0x60\n movaps %xmm7,0x70(%rsp)\n .seh_savexmm %xmm7,0x70\n movaps %xmm8,0x80(%rsp)\n .seh_savexmm %xmm8,0x80\n movaps %xmm9,0x90(%rsp)\n .seh_savexmm %xmm9,0x90\n movaps %xmm10,0xa0(%rsp)\n .seh_savexmm %xmm10,0xa0\n movaps %xmm11,0xb0(%rsp)\n .seh_savexmm %xmm11,0xb0\n movaps %xmm12,0xc0(%rsp)\n .seh_savexmm %xmm12,0xc0\n movaps %xmm13,0xd0(%rsp)\n .seh_savexmm %xmm13,0xd0\n movaps %xmm14,0xe0(%rsp)\n .seh_savexmm %xmm14,0xe0\n movaps %xmm15,0xf0(%rsp)\n .seh_savexmm %xmm15,0xf0\n" // anche xmm6-xmm15: chi li tiene vivi deve ritrovarli se il catch lancia di nuovo
    ".seh_endprologue\n mov 0xf8(%rcx),%rax\n mov %rax,0x108(%rsp)\n mov 0x98(%rcx),%rax\n mov %rax,0x120(%rsp)\n"
    " movups 0x200(%rcx),%xmm0\n movaps %xmm0,0x60(%rsp)\n movups 0x210(%rcx),%xmm0\n movaps %xmm0,0x70(%rsp)\n movups 0x220(%rcx),%xmm0\n movaps %xmm0,0x80(%rsp)\n movups 0x230(%rcx),%xmm0\n movaps %xmm0,0x90(%rsp)\n movups 0x240(%rcx),%xmm0\n movaps %xmm0,0xa0(%rsp)\n movups 0x250(%rcx),%xmm0\n movaps %xmm0,0xb0(%rsp)\n movups 0x260(%rcx),%xmm0\n movaps %xmm0,0xc0(%rsp)\n movups 0x270(%rcx),%xmm0\n movaps %xmm0,0xd0(%rsp)\n movups 0x280(%rcx),%xmm0\n movaps %xmm0,0xe0(%rsp)\n movups 0x290(%rcx),%xmm0\n movaps %xmm0,0xf0(%rsp)\n"
    " mov 0x90(%rcx),%rax\n mov %rax,0x20(%rsp)\n mov 0xa0(%rcx),%rax\n mov %rax,0x28(%rsp)\n mov 0xa8(%rcx),%rax\n mov %rax,0x30(%rsp)\n mov 0xb0(%rcx),%rax\n mov %rax,0x38(%rsp)\n mov 0xd8(%rcx),%rax\n mov %rax,0x40(%rsp)\n mov 0xe0(%rcx),%rax\n mov %rax,0x48(%rsp)\n mov 0xe8(%rcx),%rax\n mov %rax,0x50(%rsp)\n mov 0xf0(%rcx),%rax\n mov %rax,0x58(%rsp)\n"
    " mov %rcx,%rbx\n mov %r8,%rcx\n call *%rdx\n mov %rax,0xf8(%rbx)\n mov %rbx,%rcx\n call osu_restore\n ud2\n.seh_endproc\n");
#define BLOCCO(nv, f, a, b) ((ULONG_PTR (*)(u64, u64))(f))(a, b)
#else
u64 osu_blocco(void *f, u64 a, u64 b, u64 *nv); // i pezzi di funzione vogliono i registri di chi li contiene (arm_seh.h)
#define BLOCCO(nv, f, a, b) osu_blocco(f, a, b, nv)
#endif
// Tabelle di una funzione, nella forma di sempre (__CxxFrameHandler3) o in quella compressa (__CxxFrameHandler4,
// Visual Studio dal 2019 per i programmi a 64 bit): numeri a lunghezza variabile, letti uno dopo l'altro.
typedef struct { u8 *b; Fi_ *f; u32 inizio; int v4, presa, scarto; u8 *uw, *tr, *ip; u64 *nv; } Tab;
typedef struct { int lo, hi, chi; u32 n; u8 *c; } Tent;
static u32 num4(u8 **p) {
    static const u8 lun[16] = { 1, 2, 1, 3, 1, 2, 1, 4, 1, 2, 1, 3, 1, 2, 1, 5 }, giu[6] = { 0, 25, 18, 11, 4, 0 };
    u8 *q = *p; int l = lun[*q & 15]; *p = q + l; if (l == 5) return *(u32 *)(q + 1); u32 v = 0; memcpy(&v, q, l); return v << (32 - 8 * l) >> giu[l];
}
static u32 rva4(u8 **p) { u32 v = *(u32 *)*p; *p += 4; return v; }
static void apri4(Tab *t, u8 *b, u8 *p, u32 inizio) {
    u8 h = *p++; t->b = b; t->f = 0; t->inizio = inizio; t->v4 = 1; t->presa = h & 1; t->scarto = 0; t->uw = t->tr = t->ip = 0;
    if (h & 4) num4(&p); if (h & 8) t->uw = R(b, rva4(&p)); if (h & 16) t->tr = R(b, rva4(&p));
    u8 *ip = R(b, rva4(&p)); if (h & 1) t->scarto = (int)num4(&p);
    if (h & 2) { u32 n = num4(&ip); while (n--) { u32 da = rva4(&ip), m = rva4(&ip); if (da == inizio) { t->ip = R(b, m); break; } } } else t->ip = ip;
}
static int stato_ip(Tab *t, u64 pc) {
    int s = -1; u32 r = (u32)(pc - P(t->b));
    if (!t->v4) { struct { u32 ip; int st; } *m = R(t->b, t->f->ip); for (u32 i = 0; i < t->f->nip && m[i].ip <= r; i++) s = m[i].st; return s; }
    if (!t->ip) return -1; u8 *p = t->ip; u32 n = num4(&p), da = 0; r -= t->inizio;
    while (n--) { da += num4(&p); int k = (int)num4(&p) - 1; if (r < da) break; s = k; } return s;
}
static u32 ntent(Tab *t) { if (!t->v4) return t->f->ntry; u8 *p = t->tr; return p ? num4(&p) : 0; }
static void tent(Tab *t, u32 i, Tent *o) {
    if (!t->v4) { Try *y = (Try *)R(t->b, t->f->tr) + i; o->lo = y->lo; o->hi = y->hi; o->chi = y->chi; o->n = y->n; o->c = R(t->b, y->c); return; }
    u8 *p = t->tr; num4(&p); u32 c; do { o->lo = (int)num4(&p); o->hi = (int)num4(&p); o->chi = (int)num4(&p); c = rva4(&p); } while (i--); o->c = R(t->b, c); o->n = num4(&o->c);
}
// Il catch numero j; in `poi` gli indirizzi da cui si riparte, quando il blocco risponde con un numero.
static void preso(Tab *t, Tent *y, u32 j, Cat *c, ULONG_PTR *poi) {
    poi[0] = poi[1] = 0; if (!t->v4) { *c = ((Cat *)y->c)[j]; return; }
    u8 *p = y->c; do { u8 h = *p++; memset(c, 0, sizeof *c); if (h & 1) c->flags = num4(&p); if (h & 2) c->ti = rva4(&p); if (h & 4) c->off = (int)num4(&p); c->h = rva4(&p); c->frame = t->scarto;
        for (int k = 0; k < (h >> 4 & 3) && k < 2; k++) poi[k] = P(t->b) + (h & 8 ? rva4(&p) : t->inizio + num4(&p)); } while (j--);
}
// Il catch che si sta eseguendo in una funzione: finche' dura, lo stato della funzione e' quello di prima del try.
typedef struct { u64 frame; int st; Cur prima; EXCEPTION_RECORD *vx; u64 blocco, fr; } Presa;
typedef struct { int n; Presa p[250]; } Prese;
static Prese *prese(void) { Tdata *t = td(); if (!t->excinfo[3]) t->excinfo[3] = xalloc(sizeof(Prese)); return t->excinfo[3]; }
static int stato(Tab *t, u64 frame, u64 pc) { Prese *q = prese(); for (int i = q->n; i-- > 0;) if (q->p[i].frame == frame) return q->p[i].st; return stato_ip(t, pc); }
// Un'altra eccezione (o "throw;") esce dal catch di `frame`: torna in corso quella di prima e l'oggetto preso si
// distrugge, se non e' lo stesso che sta uscendo. Vale anche per i catch rimasti piu' in basso nella pila.
static void lascia(u64 frame, void *esce) {
    Prese *q = prese(); while (q->n && q->p[q->n - 1].frame <= frame) { Presa e = q->p[--q->n]; Cur k = *cur(); *cur() = e.prima; td()->excinfo[1] = e.vx; if (esce && k.obj != esce) destroy(k.obj, k.t, k.base); }
}
// Distrugge gli oggetti della funzione dallo stato `s` fino a `to`. `fr` e' il quadro della funzione, anche dentro un suo catch.
static void lunw(Tab *t, u64 fr, int s, int to) {
    if (!t->v4) { Fi_ *f = t->f; Uw *u = R(t->b, f->uw); while (s > to && s >= 0 && s < f->nst) { int k = s; s = u[k].to; if (u[k].act) BLOCCO(t->nv, R(t->b, u[k].act), 0, fr); } return; }
    if (!t->uw || s < 0) return; u8 *p = t->uw; int n = (int)num4(&p); u8 *prima = p, *ora = 0, *fino = 0;
    for (int i = 0; i < n && i <= s; i++) { if (i == s) ora = p; if (i == to) fino = p; u32 v = num4(&p); if (v & 3) rva4(&p); if ((v & 3) == 1 || (v & 3) == 2) num4(&p); }
    while (ora && ora >= prima && ora > fino) {
        u8 *q = ora; u32 v = num4(&q), tipo = v & 3; void *f = tipo ? R(t->b, rva4(&q)) : 0; ora = v >> 2 ? ora - (v >> 2) : 0;
        if (tipo == 3) BLOCCO(t->nv, f, 0, fr); else if (tipo) { void *o = (void *)(fr + num4(&q)); ((void (*)(void *))f)(tipo == 2 ? *(void **)o : o); }
    }
}
static int prima_di(Tab *t, int s) { // lo stato che contiene `s`
    if (!t->v4) return ((Uw *)R(t->b, t->f->uw))[s].to;
    u8 *p = t->uw, *v[2] = { 0, 0 }; int n = (int)num4(&p), r = -1; u8 *q = p; for (int i = 0; i < n && i <= s; i++) { v[0] = q; u32 k = num4(&q); if (i == s && k >> 2) v[1] = v[0] - (k >> 2); if (k & 3) rva4(&q); if ((k & 3) == 1 || (k & 3) == 2) num4(&q); }
    if (v[1] >= p) for (int i = 0; i < s; i++) { if (p == v[1]) r = i; u32 k = num4(&p); if (k & 3) rva4(&p); if ((k & 3) == 1 || (k & 3) == 2) num4(&p); }
    return r;
}
static void *catchcb(EXCEPTION_RECORD *r) {
    ULONG_PTR *a = r->ExceptionInformation; u64 frame = a[6]; lascia(frame, 0); Cur *c = cur(), old = *c; c->obj = (void *)a[3]; c->t = (Thr *)a[4]; c->base = (u8 *)a[5]; c->busy = 1; EXCEPTION_RECORD x, *vx = incorso(&x, c->obj, c->t, c->base);
    Prese *q = prese(); if (q->n < LEN(q->p)) q->p[q->n++] = (Presa){ frame, (int)a[7], old, vx, a[2], a[1] };
    ULONG_PTR ret = BLOCCO((u64 *)a[10], (void *)a[2], 0, a[1]); if (ret < 2 && a[8]) ret = a[8 + ret];
    void *o = c->obj; Thr *t = c->t; u8 *b = c->base; lascia(frame, 0); *c = old; td()->excinfo[1] = vx; destroy(o, t, b); return (void *)ret;
}
// Il quadro della funzione che contiene il catch in corso: su x86-64 il blocco lo salva nella pila, su ARM lo si ricorda qui.
static u64 padre(u64 frame, u64 blocco, u32 dove) { if (!ARM) return *(u64 *)(frame + dove); Prese *q = prese(); for (int i = q->n; i-- > 0;) if (q->p[i].blocco == blocco) return q->p[i].fr; return frame; }
static EXCEPTION_DISPOSITION gestisci(Tab *t, EXCEPTION_RECORD *r, u64 frame, DISPATCHER_CONTEXT *d) {
    u8 *b = t->b; u32 nt = ntent(t); u64 fr = frame, pc = d->ControlPc;
#if ARM
    t->nv = (u64 *)d->NonVolatileRegisters; if (d->ControlPcIsUnwound) pc -= 4;
#endif
    int fino = -1, da = -1, a_ = 0x7FFFFFFF; Tent y; Cat c; ULONG_PTR poi[2];
    // Siamo in un blocco catch: il quadro e' quello della funzione che lo contiene, e contano solo i try scritti nel blocco.
    for (u32 i = nt; i-- > 0;) { tent(t, i, &y); for (u32 j = 0; j < y.n; j++) { preso(t, &y, j, &c, poi); if (c.h == d->FunctionEntry->BeginAddress) { fino = da = y.hi; a_ = y.chi; fr = padre(frame, P(R(b, c.h)), c.frame); } } }
    if (!ARM && t->presa && fr == frame) fr = *(u64 *)(frame + t->scarto);
    int st = stato(t, frame, pc);
    if (r->ExceptionFlags & 6) { if (r->ExceptionFlags & 0x20 && r->ExceptionCode == 0x80000029 && r->NumberParameters >= 10 && r->ExceptionInformation[6] == frame) fino = (int)r->ExceptionInformation[7]; lunw(t, fr, st, fino); lascia(frame, r->ExceptionCode == 0x80000029 && r->NumberParameters >= 10 ? (void *)r->ExceptionInformation[3] : 0); return 1; }
    if (!nt || r->ExceptionCode != CXX) return 1; void *o = (void *)r->ExceptionInformation[1]; Thr *w = (Thr *)r->ExceptionInformation[2]; u8 *tb = (u8 *)r->ExceptionInformation[3]; if (!o && !w) { Cur *k = cur(); o = k->obj; w = k->t; tb = k->base; if (!w) return 1; }
    for (u32 i = 0; i < nt; i++) { tent(t, i, &y); if (st < y.lo || st > y.hi || y.lo <= da || y.hi > a_) continue;
        for (u32 j = 0; j < y.n; j++) { preso(t, &y, j, &c, poi); Cty *q = match(w, tb, &c, b); if (!q) continue; if (c.ti) putobj(o, (u8 *)fr, &c, q, tb);
            EXCEPTION_RECORD x; memset(&x, 0, sizeof x); x.ExceptionCode = 0x80000029; x.ExceptionFlags = 1; x.NumberParameters = ARM ? 11 : 10; ULONG_PTR *a = x.ExceptionInformation; a[0] = P(catchcb); a[1] = fr; a[2] = P(R(b, c.h)); a[3] = P(o); a[4] = P(w); a[5] = P(tb); a[6] = frame; a[7] = (ULONG_PTR)(i64)prima_di(t, y.lo); a[8] = poi[0]; a[9] = poi[1]; if (ARM) a[10] = ~(ULONG_PTR)0;
            CONTEXT cx; RtlUnwindEx((void *)frame, (void *)pc, &x, 0, &cx, 0); } }
    return 1;
}
EXCEPTION_DISPOSITION __CxxFrameHandler3(PEXCEPTION_RECORD r, u64 frame, PCONTEXT ctx, PDISPATCHER_CONTEXT d) {
    Tab t; memset(&t, 0, sizeof t); t.b = (u8 *)d->ImageBase; t.f = R(t.b, *(u32 *)d->HandlerData); if ((t.f->magic & 0x1FFFFFFF) - MG > 2) return 1; return gestisci(&t, r, frame, d);
}
EXCEPTION_DISPOSITION __CxxFrameHandler4(PEXCEPTION_RECORD r, u64 frame, PCONTEXT ctx, PDISPATCHER_CONTEXT d) {
    Tab t; apri4(&t, (u8 *)d->ImageBase, R(d->ImageBase, *(u32 *)d->HandlerData), d->FunctionEntry->BeginAddress); return gestisci(&t, r, frame, d);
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
