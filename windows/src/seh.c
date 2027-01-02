// Eccezioni: segnali del kernel, SEH a 64 bit (tabelle) e a 32 bit (catena), setjmp.
#include "osu.h"
#if !ARM
typedef struct { u64 r8, r9, r10, r11, r12, r13, r14, r15, di, si, bp, bx, dx, ax, cx, sp, ip, fl, cs, err, trap, mask, cr2; u64 sig; } Saved;

// Il gestore dei segnali copia i registri sulla pila del programma e fa ripartire da exc_main.
// E' sempre codice a 64 bit, anche nei processi a 32 bit.
asm(".text\n"
#ifndef _WIN64
".code64\n"
#endif
".globl " 
#ifndef _WIN64
"_osu_sig\n_osu_sig:\n"
#else
"osu_sig\nosu_sig:\n"
#endif
" mov %rdi,%r9\n lea 40(%rdx),%rsi\n mov 160(%rdx),%rdi\n sub $512,%rdi\n and $-64,%rdi\n mov %rdi,%r8\n mov $23,%ecx\n cld\n rep movsq\n mov %r9,(%rdi)\n"
#ifdef _WIN64
" mov %r8,152(%rdx)\n sub $40,%r8\n mov %r8,160(%rdx)\n lea osu_exc(%rip),%rax\n mov %rax,168(%rdx)\n"
#else
" sub $16,%r8\n lea 16(%r8),%rax\n mov %eax,4(%r8)\n mov %r8,160(%rdx)\n mov $_osu_exc,%eax\n mov %rax,168(%rdx)\n movw $0x23,184(%rdx)\n"
#endif
" andq $~0x500,176(%rdx)\n ret\n"
#ifndef _WIN64
"_osu_rest:\n mov $15,%eax\n syscall\n_osu_via:\n mov $60,%eax\n xor %edi,%edi\n syscall\n.code32\n"
#else
"osu_rest:\n mov $15,%eax\n syscall\nosu_via:\n mov $60,%eax\n xor %edi,%edi\n syscall\n"
#endif
);
void osu_sig(void); void osu_rest(void); void osu_via(void);
void seh_init(void) {
    u64 a[4] = { P(osu_sig), 0x04000000 | 4 | 0x40000000, P(osu_rest), 0 };
    static const int s[] = { 11, 7, 8, 4, 5 }; for (int i = 0; i < 5; i++) sys4(S_SIGACTION, s[i], P(a), 0, 8);
    u64 via[4] = { P(osu_via), 0x04000000, P(osu_rest), 0 }; sys4(S_SIGACTION, 12, P(via), 0, 8);  // TerminateThread: il thread esce senza eseguire altro
    u64 ign[4] = { 1, 0x04000000, P(osu_rest), 0 }; sys4(S_SIGACTION, 13, P(ign), 0, 8);
}
#endif
void seh_init(void);
static PVECTORED_EXCEPTION_HANDLER veh[16]; static int nveh; static LPTOP_LEVEL_EXCEPTION_FILTER topf;
PVOID WINAPI AddVectoredExceptionHandler(ULONG f, PVECTORED_EXCEPTION_HANDLER h) { if (nveh < 16) { if (f) { memmove(veh + 1, veh, nveh * sizeof *veh); veh[0] = h; } else veh[nveh] = h; nveh++; } return h; }
ULONG WINAPI RemoveVectoredExceptionHandler(PVOID h) { for (int i = 0; i < nveh; i++) if (veh[i] == h) { memmove(veh + i, veh + i + 1, (nveh - i - 1) * sizeof *veh); nveh--; return 1; } return 0; }
PVOID WINAPI AddVectoredContinueHandler(ULONG f, PVECTORED_EXCEPTION_HANDLER h) { return h; }
ULONG WINAPI RemoveVectoredContinueHandler(PVOID h) { return 1; }
LPTOP_LEVEL_EXCEPTION_FILTER WINAPI SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER f) { LPTOP_LEVEL_EXCEPTION_FILTER o = topf; topf = f; return o; }
LONG WINAPI UnhandledExceptionFilter(PEXCEPTION_POINTERS p) { return topf ? topf(p) : EXCEPTION_EXECUTE_HANDLER; }
static void __attribute__((noreturn)) die(EXCEPTION_RECORD *r, CONTEXT *c) {
    EXCEPTION_POINTERS p = { r, c }; if (topf) { LPTOP_LEVEL_EXCEPTION_FILTER f = topf; topf = 0; if (f(&p) == EXCEPTION_CONTINUE_EXECUTION) RtlRestoreContext(c, 0); }
    Mod *m = mod_of(r->ExceptionAddress); u8 *b = m ? m->base : (u8 *)r->ExceptionAddress >= g_self && (u8 *)r->ExceptionAddress < g_self + 0x400000 ? g_self : 0;
    LOG("[osu] il programma si e' fermato: errore %08X a %p (%S+%x)%s", r->ExceptionCode, r->ExceptionAddress, m ? m->name : b ? L"sistema" : L"?", b ? (u32)((u8 *)r->ExceptionAddress - b) : 0, r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION ? "" : "");
    if (r->NumberParameters > 1) LOG("[osu] dato: %p %p", (void *)r->ExceptionInformation[0], (void *)r->ExceptionInformation[1]);
#if ARM
#define Rsp Sp
#endif
#ifdef _WIN64
    if (uenv("OSU_PILA")) for (u64 *s = (u64 *)c->Rsp, n = 0, k = 0; n < 200 && k < 24; n++) { Mod *q = mod_of((void *)s[n]); if (q || (s[n] >= P(g_self) && s[n] < P(g_self) + 0x400000)) { LOG("   %S+%x", q ? q->name : L"sistema", (u32)(s[n] - (q ? P(q->base) : P(g_self)))); k++; } }
#else
    if (uenv("OSU_PILA")) for (u32 *s = (u32 *)c->Esp, n = 0, k = 0; n < 200 && k < 24; n++) { Mod *q = mod_of((void *)s[n]); if (q || (s[n] >= P(g_self) && s[n] < P(g_self) + 0x400000)) { LOG("   %S+%x", q ? q->name : L"sistema", (u32)(s[n] - (q ? P(q->base) : P(g_self)))); k++; } }
#endif
    if (uenv("OSU_FINESTRA_ERRORI")) { WCHAR t[200]; sfW(t, 200, L"Il programma si e' fermato per un errore (%08X).", r->ExceptionCode); MessageBoxW(0, t, L"Wolmuti OS", MB_ICONERROR); }
    osu_exit(255);
}
static int vectored(EXCEPTION_RECORD *r, CONTEXT *c) { EXCEPTION_POINTERS p = { r, c }; for (int i = 0; i < nveh; i++) if (veh[i](&p) == EXCEPTION_CONTINUE_EXECUTION) return 1; return 0; }
void osu_dispatch(EXCEPTION_RECORD *r, CONTEXT *c);
#if !ARM
static void fill(Saved *s, EXCEPTION_RECORD *r) {
    memset(r, 0, sizeof *r); r->ExceptionAddress = (void *)(uintptr_t)s->ip; DWORD c = EXCEPTION_ACCESS_VIOLATION;
    switch (s->trap) {
    case 0: c = EXCEPTION_INT_DIVIDE_BY_ZERO; break; case 1: c = EXCEPTION_SINGLE_STEP; break; case 3: c = EXCEPTION_BREAKPOINT; s->ip -= 1; r->ExceptionAddress = (void *)(uintptr_t)s->ip; r->NumberParameters = 1; break; case 6: c = EXCEPTION_ILLEGAL_INSTRUCTION; break; case 16: case 19: c = EXCEPTION_FLT_INVALID_OPERATION; break;
    case 14: r->NumberParameters = 2; r->ExceptionInformation[0] = s->err & 16 ? 8 : s->err >> 1 & 1; r->ExceptionInformation[1] = (ULONG_PTR)s->cr2; break; case 13: r->NumberParameters = 2; r->ExceptionInformation[1] = (ULONG_PTR)-1; break; }
    r->ExceptionCode = c;
}
#endif
void WINAPI RaiseException(DWORD c, DWORD f, DWORD n, const ULONG_PTR *a) { EXCEPTION_RECORD r; memset(&r, 0, sizeof r); r.ExceptionCode = c; r.ExceptionFlags = f & 1; r.NumberParameters = n > 15 ? 15 : a ? n : 0; if (a) memcpy(r.ExceptionInformation, a, r.NumberParameters * sizeof *a); r.ExceptionAddress = __builtin_return_address(0); RtlRaiseException(&r); }

#if ARM
#undef Rsp
#include "arm_seh.h"
#elif RVA64
asm(".globl RtlCaptureContext\nRtlCaptureContext:\n mov %rax,0x78(%rcx)\n mov %rcx,0x80(%rcx)\n mov %rdx,0x88(%rcx)\n mov %rbx,0x90(%rcx)\n mov %rbp,0xa0(%rcx)\n mov %rsi,0xa8(%rcx)\n mov %rdi,0xb0(%rcx)\n mov %r8,0xb8(%rcx)\n mov %r9,0xc0(%rcx)\n mov %r10,0xc8(%rcx)\n mov %r11,0xd0(%rcx)\n mov %r12,0xd8(%rcx)\n mov %r13,0xe0(%rcx)\n mov %r14,0xe8(%rcx)\n mov %r15,0xf0(%rcx)\n lea 8(%rsp),%rax\n mov %rax,0x98(%rcx)\n mov (%rsp),%rax\n mov %rax,0xf8(%rcx)\n pushf\n pop %rax\n mov %eax,0x44(%rcx)\n movl $0x10000b,0x30(%rcx)\n stmxcsr 0x34(%rcx)\n movw $0x33,0x38(%rcx)\n movw $0x2b,0x42(%rcx)\n fxsave 0x100(%rcx)\n mov 0x78(%rcx),%rax\n ret\n"
    ".globl osu_restore\nosu_restore:\n fxrstor 0x100(%rcx)\n mov 0x98(%rcx),%rax\n sub $24,%rax\n mov 0xf8(%rcx),%rdx\n mov %rdx,16(%rax)\n mov 0x44(%rcx),%edx\n mov %rdx,8(%rax)\n mov 0x80(%rcx),%rdx\n mov %rdx,(%rax)\n mov 0x88(%rcx),%rdx\n mov 0x90(%rcx),%rbx\n mov 0xa0(%rcx),%rbp\n mov 0xa8(%rcx),%rsi\n mov 0xb0(%rcx),%rdi\n mov 0xb8(%rcx),%r8\n mov 0xc0(%rcx),%r9\n mov 0xc8(%rcx),%r10\n mov 0xd0(%rcx),%r11\n mov 0xd8(%rcx),%r12\n mov 0xe0(%rcx),%r13\n mov 0xe8(%rcx),%r14\n mov 0xf0(%rcx),%r15\n mov %rax,%rsp\n mov 0x78(%rcx),%rax\n pop %rcx\n popfq\n ret\n"
    ".globl _setjmp\n_setjmp:\n.globl _setjmpex\n_setjmpex:\n mov %rdx,(%rcx)\n mov %rbx,8(%rcx)\n lea 8(%rsp),%rax\n mov %rax,16(%rcx)\n mov %rbp,24(%rcx)\n mov %rsi,32(%rcx)\n mov %rdi,40(%rcx)\n mov %r12,48(%rcx)\n mov %r13,56(%rcx)\n mov %r14,64(%rcx)\n mov %r15,72(%rcx)\n mov (%rsp),%rax\n mov %rax,80(%rcx)\n stmxcsr 88(%rcx)\n movups %xmm6,96(%rcx)\n movups %xmm7,112(%rcx)\n movups %xmm8,128(%rcx)\n movups %xmm9,144(%rcx)\n movups %xmm10,160(%rcx)\n movups %xmm11,176(%rcx)\n movups %xmm12,192(%rcx)\n movups %xmm13,208(%rcx)\n movups %xmm14,224(%rcx)\n movups %xmm15,240(%rcx)\n xor %eax,%eax\n ret\n"
    ".globl longjmp\nlongjmp:\n mov %edx,%eax\n test %eax,%eax\n jnz 1f\n inc %eax\n1: mov 8(%rcx),%rbx\n mov 24(%rcx),%rbp\n mov 32(%rcx),%rsi\n mov 40(%rcx),%rdi\n mov 48(%rcx),%r12\n mov 56(%rcx),%r13\n mov 64(%rcx),%r14\n mov 72(%rcx),%r15\n ldmxcsr 88(%rcx)\n movups 96(%rcx),%xmm6\n movups 112(%rcx),%xmm7\n movups 128(%rcx),%xmm8\n movups 144(%rcx),%xmm9\n movups 160(%rcx),%xmm10\n movups 176(%rcx),%xmm11\n movups 192(%rcx),%xmm12\n movups 208(%rcx),%xmm13\n movups 224(%rcx),%xmm14\n movups 240(%rcx),%xmm15\n mov 16(%rcx),%rsp\n jmp *80(%rcx)\n"
    ".globl osu_callh\nosu_callh:\n jmp *%r10\n");
void osu_restore(CONTEXT *) __attribute__((noreturn));
void __attribute__((used)) osu_exc(Saved *s) {
    EXCEPTION_RECORD r; CONTEXT c; RtlCaptureContext(&c); fill(s, &r);
    c.R8 = s->r8; c.R9 = s->r9; c.R10 = s->r10; c.R11 = s->r11; c.R12 = s->r12; c.R13 = s->r13; c.R14 = s->r14; c.R15 = s->r15; c.Rdi = s->di; c.Rsi = s->si; c.Rbp = s->bp; c.Rbx = s->bx; c.Rdx = s->dx; c.Rax = s->ax; c.Rcx = s->cx; c.Rsp = s->sp; c.Rip = s->ip; c.EFlags = (DWORD)s->fl;
    volatile u64 mark[3] = { 0x4F53554D41524B31, 0x9E3779B97F4A7C15, P(&c) }; (void)mark; // riconosciuto da trap_ctx
    osu_dispatch(&r, &c);
}
void WINAPI RtlRaiseException(PEXCEPTION_RECORD r) { CONTEXT c; volatile int again = 0; RtlCaptureContext(&c); if (again) return; again = 1; osu_dispatch(r, &c); } // chi gestisce puo' dire "continua": si riparte da dopo la cattura
// Tabelle registrate mentre il programma gira (codice creato al volo: Java, .NET).
typedef struct { RUNTIME_FUNCTION *f; u32 n; u64 base, fine; PGET_RUNTIME_FUNCTION_CALLBACK cb; void *x; u64 id; } TabDin;
static TabDin g_td[64]; static volatile LONG g_tdl;
static void td_entra(void) { while (InterlockedExchange(&g_tdl, 1)) Sleep(0); }
static PRUNTIME_FUNCTION tab_din(u64 pc, PDWORD64 base) {
    PRUNTIME_FUNCTION r = 0; PGET_RUNTIME_FUNCTION_CALLBACK cb = 0; void *x = 0; td_entra();
    for (int i = 0; i < 64 && !r && !cb; i++) { TabDin *t = g_td + i; if (!t->base && !t->f && !t->cb) continue;
        if (t->cb) { if (pc >= t->base && pc < t->fine) { cb = t->cb; x = t->x; *base = t->base; } continue; }
        if (pc < t->base) continue; u64 rva = pc - t->base; for (u32 k = 0; k < t->n; k++) if (rva >= t->f[k].BeginAddress && rva < t->f[k].EndAddress) { r = t->f + k; *base = t->base; break; } }
    g_tdl = 0; if (cb) r = cb(pc, x); return r;
}
PRUNTIME_FUNCTION WINAPI RtlLookupFunctionEntry(DWORD64 pc, PDWORD64 base, PUNWIND_HISTORY_TABLE h) {
    Mod *m = mod_of((void *)pc); u8 *b = m ? m->base : pc >= P(g_self) && pc < P(g_self) + nth(g_self)->OptionalHeader.SizeOfImage ? g_self : 0; if (!b) return tab_din(pc, base); *base = P(b);
    IMAGE_DATA_DIRECTORY d = nth(b)->OptionalHeader.DataDirectory[3]; RUNTIME_FUNCTION *f = (void *)(b + d.VirtualAddress); int lo = 0, hi = d.VirtualAddress ? (int)(d.Size / sizeof *f) - 1 : -1; u32 rva = (u32)(pc - P(b));
    while (lo <= hi) { int k = (lo + hi) / 2; if (rva < f[k].BeginAddress) hi = k - 1; else if (rva >= f[k].EndAddress) lo = k + 1; else { f += k; while (f->UnwindData & 1) f = (void *)(b + (f->UnwindData & ~1)); return f; } } return 0;
}
typedef struct { u8 vf, prolog, count, frame; u16 code[]; } UInfo;
static u64 *greg(CONTEXT *c, int i) { return &c->Rax + i; }
PEXCEPTION_ROUTINE WINAPI RtlVirtualUnwind(DWORD type, DWORD64 base, DWORD64 pc, PRUNTIME_FUNCTION f, PCONTEXT c, PVOID *data, PDWORD64 est, PKNONVOLATILE_CONTEXT_POINTERS kp) {
    u32 off = (u32)(pc - base - f->BeginAddress); UInfo *u = (void *)(base + f->UnwindData); PEXCEPTION_ROUTINE h = 0; int first = 1;
    *est = c->Rsp; { int fr = u->frame & 15; if (fr && off >= u->prolog) *est = *greg(c, fr) - (u->frame >> 4) * 16; else if (fr) { for (int i = 0; i < u->count;) { int op = u->code[i] >> 8 & 15, inf = u->code[i] >> 12; if (op == 3 && off >= (u->code[i] & 0xFF)) *est = *greg(c, fr) - (u->frame >> 4) * 16; i += op == 1 ? (inf ? 3 : 2) : op == 4 || op == 8 ? 2 : op == 5 || op == 9 ? 3 : 1; } } }
    // Epilogo: se le istruzioni che restano sono "aggiusta la pila, pop, ret" si eseguono qui.
    { u8 *p = (u8 *)pc; int ok = 0; u64 sp = c->Rsp; CONTEXT t = *c; u8 *q = p;
        if (q[0] == 0x48 && q[1] == 0x83 && q[2] == 0xC4) { t.Rsp += q[3]; q += 4; } else if (q[0] == 0x48 && q[1] == 0x81 && q[2] == 0xC4) { t.Rsp += *(i32 *)(q + 3); q += 7; }
        for (;;) { if (q[0] >= 0x58 && q[0] <= 0x5F) { *greg(&t, q[0] - 0x58) = *(u64 *)t.Rsp; t.Rsp += 8; q++; } else if (q[0] == 0x41 && q[1] >= 0x58 && q[1] <= 0x5F) { *greg(&t, 8 + q[1] - 0x58) = *(u64 *)t.Rsp; t.Rsp += 8; q += 2; } else break; }
        if (off > u->prolog && (q[0] == 0xC3 || (q[0] == 0xF3 && q[1] == 0xC3)) && pc < base + f->EndAddress) { t.Rip = *(u64 *)t.Rsp; t.Rsp += 8; *c = t; *data = 0; return 0; } }
    for (;;) {
        for (int i = 0; i < u->count;) {
            int co = u->code[i] & 0xFF, op = u->code[i] >> 8 & 15, inf = u->code[i] >> 12, run = !first || off >= (u32)co, sz = 1;
            switch (op) {
            case 0: if (run) { *greg(c, inf) = *(u64 *)c->Rsp; c->Rsp += 8; } break;
            case 1: if (inf) { sz = 3; if (run) c->Rsp += *(u32 *)&u->code[i + 1]; } else { sz = 2; if (run) c->Rsp += u->code[i + 1] * 8; } break;
            case 2: if (run) c->Rsp += inf * 8 + 8; break;
            case 3: if (run) c->Rsp = *greg(c, u->frame & 15) - (u->frame >> 4) * 16; break;
            case 4: sz = 2; if (run) *greg(c, inf) = *(u64 *)(*est + u->code[i + 1] * 8); break;
            case 5: sz = 3; if (run) *greg(c, inf) = *(u64 *)(*est + *(u32 *)&u->code[i + 1]); break;
            case 6: sz = (u->vf & 7) == 1 ? 1 : 2; break;
            case 8: sz = 2; if (run) (&c->Xmm0)[inf] = *(M128A *)(*est + u->code[i + 1] * 16); break;
            case 9: sz = 3; if (run) (&c->Xmm0)[inf] = *(M128A *)(*est + *(u32 *)&u->code[i + 1]); break;
            case 10: if (run) { u64 sp = c->Rsp + (inf ? 8 : 0); c->Rip = *(u64 *)sp; c->Rsp = *(u64 *)(sp + 24); *data = 0; return 0; } break; }
            i += sz;
        }
        int fl = u->vf >> 3; void *end = &u->code[(u->count + 1) & ~1];
        if (fl & 4) { f = end; u = (void *)(base + f->UnwindData); first = 0; continue; }
        if (fl & type & 3 && off >= (first ? u->prolog : 0)) { h = (PEXCEPTION_ROUTINE)(base + *(u32 *)end); *data = (u32 *)end + 1; } break;
    }
    c->Rip = *(u64 *)c->Rsp; c->Rsp += 8; return h;
}
// Oltre la routine che riceve gli errori del processore si riparte dallo stato salvato al momento dell'errore.
static int trap_ctx(CONTEXT *c, u64 lo) { for (u64 p = lo & ~7ull; p + 24 <= c->Rsp; p += 8) if (*(u64 *)p == 0x4F53554D41524B31 && ((u64 *)p)[1] == 0x9E3779B97F4A7C15) { *c = *(CONTEXT *)((u64 *)p)[2]; return 1; } return 0; }
static int inst(u64 sp) { return sp >= *(u64 *)(teb() + 0x10) && sp < *(u64 *)(teb() + 8) && !(sp & 7); }
static void pila_di(CONTEXT k) { for (int n = 0; n < 90 && inst(k.Rsp); n++) { u64 b, e; void *q; Mod *m = mod_of((void *)k.Rip); LOG("   %S+%x sp %x", m ? m->name : L"sistema", (u32)(k.Rip - (m ? P(m->base) : P(g_self))), (u32)k.Rsp); RUNTIME_FUNCTION *f = RtlLookupFunctionEntry(k.Rip, &b, 0); if (f) RtlVirtualUnwind(0, b, k.Rip, f, &k, &q, &e, 0); else { k.Rip = *(u64 *)k.Rsp; k.Rsp += 8; } if (!k.Rip) break; } }
void osu_pila(void *sp) { if (uenv("OSU_PILA")) { CONTEXT c; RtlCaptureContext(&c); pila_di(c); } }
void osu_dispatch(EXCEPTION_RECORD *r, CONTEXT *orig) {
    if (uenv("OSU_ECC")) LOG("ecc %08X a %p dato %p", r->ExceptionCode, r->ExceptionAddress, (void *)r->ExceptionInformation[1]);
    if (uenv("OSU_PILA")) pila_di(*orig);
    if (vectored(r, orig)) osu_restore(orig);
    CONTEXT c = *orig; DISPATCHER_CONTEXT d; memset(&d, 0, sizeof d); u64 nested = 0;
    for (int n = 0; n < 4000 && inst(c.Rsp); n++) {
        u64 base, pc = c.Rip, est; PRUNTIME_FUNCTION f = RtlLookupFunctionEntry(pc, &base, 0); void *data = 0;
        if (!f) { if (!inst(c.Rsp)) break; c.Rip = *(u64 *)c.Rsp; c.Rsp += 8; if (!c.Rip) break; continue; }
        d.ControlPc = pc; d.ImageBase = base; d.FunctionEntry = f; d.ContextRecord = &c; CONTEXT before = c;
        PEXCEPTION_ROUTINE h = RtlVirtualUnwind(UNW_FLAG_EHANDLER, base, pc, f, &c, &data, &est, 0);
        if (h && inst(est)) { d.EstablisherFrame = est; d.LanguageHandler = h; d.HandlerData = data; d.ScopeIndex = 0; CONTEXT oc = *orig; EXCEPTION_DISPOSITION q = h(r, (void *)est, &oc, &d); if (q == ExceptionContinueExecution) { if (r->ExceptionFlags & 1) break; osu_restore(&oc); } }
        if (!c.Rip && !trap_ctx(&c, est)) break;
    }
    die(r, orig);
}
void WINAPI RtlRestoreContext(PCONTEXT c, PEXCEPTION_RECORD r) { osu_restore(c); }
void WINAPI RtlUnwindEx(PVOID target, PVOID tip, PEXCEPTION_RECORD r, PVOID ret, PCONTEXT cx, PUNWIND_HISTORY_TABLE ht) {
    EXCEPTION_RECORD lr; if (!r) { memset(&lr, 0, sizeof lr); lr.ExceptionCode = 0xC0000027; r = &lr; } r->ExceptionFlags |= 2 | (target ? 0 : 4);
    CONTEXT c, nx; RtlCaptureContext(&c); DISPATCHER_CONTEXT d; memset(&d, 0, sizeof d);
    for (;;) {
        u64 base, pc = c.Rip, est; PRUNTIME_FUNCTION f = RtlLookupFunctionEntry(pc, &base, 0); void *data = 0; nx = c;
        if (!f) { if (!inst(c.Rsp)) break; c.Rip = *(u64 *)c.Rsp; c.Rsp += 8; if (!c.Rip) break; continue; }
        PEXCEPTION_ROUTINE h = RtlVirtualUnwind(UNW_FLAG_UHANDLER, base, pc, f, &nx, &data, &est, 0); if (!inst(est)) break; int last = est == P(target); if (last) r->ExceptionFlags |= 0x20;
        if (h) { d.ControlPc = pc; d.ImageBase = base; d.FunctionEntry = f; d.EstablisherFrame = est; d.TargetIp = P(tip); d.ContextRecord = &c; d.LanguageHandler = h; d.HandlerData = data; d.ScopeIndex = 0; c.Rax = P(ret); h(r, (void *)est, &c, &d); r->ExceptionFlags &= ~0x40; }
        if (last) { c.Rax = P(ret); c.Rip = P(tip); if (r->ExceptionCode == 0x80000029 && r->NumberParameters >= 1) { extern void osu_consol(CONTEXT *, void *, EXCEPTION_RECORD *); osu_consol(&c, (void *)r->ExceptionInformation[0], r); } if (cx) memcpy(cx, &c, offsetof(CONTEXT, VectorRegister)); /* come Windows: non oltre lo stato x87/SSE (il CONTEXT di Free Pascal e' piu' corto) */ osu_restore(&c); }
        if (est > P(target) && target) break; c = nx; if (!c.Rip && !trap_ctx(&c, est)) break;
    }
    die(r, &c);
}
void WINAPI RtlUnwind(PVOID t, PVOID ip, PEXCEPTION_RECORD r, PVOID v) { CONTEXT c; RtlUnwindEx(t, ip, r, v, &c, 0); }
EXCEPTION_DISPOSITION __C_specific_handler(PEXCEPTION_RECORD r, void *frame, PCONTEXT c, PDISPATCHER_CONTEXT d) {
    SCOPE_TABLE_AMD64 *t = d->HandlerData; u32 pc = (u32)(d->ControlPc - d->ImageBase);
    if (!(r->ExceptionFlags & 0x66)) { EXCEPTION_POINTERS p = { r, c };
        for (u32 i = d->ScopeIndex; i < t->Count; i++) if (pc >= t->ScopeRecord[i].BeginAddress && pc < t->ScopeRecord[i].EndAddress && t->ScopeRecord[i].JumpTarget) { long v = 1; if (t->ScopeRecord[i].HandlerAddress != 1) v = ((long (*)(EXCEPTION_POINTERS *, void *))(d->ImageBase + t->ScopeRecord[i].HandlerAddress))(&p, frame); if (v < 0) return ExceptionContinueExecution; if (v > 0) RtlUnwindEx(frame, (void *)(d->ImageBase + t->ScopeRecord[i].JumpTarget), r, (void *)(ULONG_PTR)r->ExceptionCode, c, 0); }
    } else { u32 tg = (u32)(d->TargetIp - d->ImageBase);
        for (u32 i = d->ScopeIndex; i < t->Count; i++) if (pc >= t->ScopeRecord[i].BeginAddress && pc < t->ScopeRecord[i].EndAddress) { if (r->ExceptionFlags & 0x20 && tg >= t->ScopeRecord[i].BeginAddress && tg < t->ScopeRecord[i].EndAddress && !t->ScopeRecord[i].JumpTarget) break; if (t->ScopeRecord[i].JumpTarget) { if (r->ExceptionFlags & 0x20 && tg == t->ScopeRecord[i].JumpTarget) break; } else { d->ScopeIndex = i + 1; ((void (*)(int, void *))(d->ImageBase + t->ScopeRecord[i].HandlerAddress))(1, frame); } }
    } return ExceptionContinueSearch;
}
static BOOLEAN td_metti(TabDin v) { BOOLEAN ok = FALSE; td_entra(); for (int i = 0; i < 64; i++) if (!g_td[i].f && !g_td[i].cb) { g_td[i] = v; ok = TRUE; break; } g_tdl = 0; return ok; }
BOOLEAN WINAPI RtlAddFunctionTable(PRUNTIME_FUNCTION f, DWORD n, DWORD64 b) { if (!f || !n) return FALSE; return td_metti((TabDin){ .f = f, .n = n, .base = b }); }
BOOLEAN WINAPI RtlDeleteFunctionTable(PRUNTIME_FUNCTION f) { BOOLEAN ok = FALSE; td_entra(); for (int i = 0; i < 64; i++) if ((g_td[i].f && g_td[i].f == f) || (g_td[i].cb && g_td[i].id == (P(f) | 3))) { memset(g_td + i, 0, sizeof g_td[i]); ok = TRUE; } g_tdl = 0; return ok; }
BOOLEAN WINAPI RtlInstallFunctionTableCallback(DWORD64 a, DWORD64 b, DWORD l, PGET_RUNTIME_FUNCTION_CALLBACK c, PVOID x, PCWSTR d) { if ((a & 3) != 3 || !c) return FALSE; return td_metti((TabDin){ .cb = c, .x = x, .base = b, .fine = b + l, .id = a }); }
LONG run_guarded(LPTHREAD_START_ROUTINE f, void *arg) { return f(arg); }
#else
// Il salto lungo smonta prima i blocchi attraversati, come la libreria di Microsoft.
typedef struct { u32 ebp, ebx, edi, esi, esp, eip; EXCEPTION_REGISTRATION_RECORD *reg; int tl; u32 ck; void (WINAPI *uw)(void *); u32 d[6]; } Jb;
__attribute__((used)) int osu_setjmp3(Jb *j, int n, ...) {
    va_list a; j->ck = 0; j->uw = 0; j->tl = -1;
    va_start(a, n); if (n > 0 && n < 9) { j->uw = va_arg(a, void *); j->ck = 0x56433230; if (n > 1) j->tl = va_arg(a, int); for (int i = 0; i < n - 2 && i < 6; i++) j->d[i] = va_arg(a, u32); } va_end(a); return 0;
}
__attribute__((used)) void osu_prima_longjmp(Jb *j) { if (j->ck != 0x56433230) return; if (*(void **)teb() != j->reg) RtlUnwind(j->reg, 0, 0, 0); if (j->uw) j->uw(j); }
asm(".globl _RtlCaptureContext\n_RtlCaptureContext:\n push %ebx\n mov 8(%esp),%ebx\n mov %eax,0xb0(%ebx)\n mov %ecx,0xac(%ebx)\n mov %edx,0xa8(%ebx)\n mov (%esp),%eax\n mov %eax,0xa4(%ebx)\n mov %esi,0xa0(%ebx)\n mov %edi,0x9c(%ebx)\n mov %ebp,0xb4(%ebx)\n mov 4(%esp),%eax\n mov %eax,0xb8(%ebx)\n lea 12(%esp),%eax\n mov %eax,0xc4(%ebx)\n movl $0x23,0xbc(%ebx)\n movl $0x2b,0xc8(%ebx)\n pushf\n popl 0xc0(%ebx)\n movl $0x10007,(%ebx)\n mov 0xb0(%ebx),%eax\n pop %ebx\n ret $4\n"
    ".globl _osu_restore\n_osu_restore:\n mov 4(%esp),%ecx\n mov 0xc4(%ecx),%eax\n sub $12,%eax\n mov 0xb8(%ecx),%edx\n mov %edx,8(%eax)\n mov 0xc0(%ecx),%edx\n mov %edx,4(%eax)\n mov 0xac(%ecx),%edx\n mov %edx,(%eax)\n mov 0xa8(%ecx),%edx\n mov 0xa4(%ecx),%ebx\n mov 0xa0(%ecx),%esi\n mov 0x9c(%ecx),%edi\n mov 0xb4(%ecx),%ebp\n mov %eax,%esp\n mov 0xb0(%ecx),%eax\n pop %ecx\n popf\n ret\n"
    ".globl __setjmp\n__setjmp:\n mov 4(%esp),%edx\n mov %ebp,(%edx)\n mov %ebx,4(%edx)\n mov %edi,8(%edx)\n mov %esi,12(%edx)\n lea 4(%esp),%eax\n mov %eax,16(%edx)\n mov (%esp),%eax\n mov %eax,20(%edx)\n mov %fs:0,%eax\n mov %eax,24(%edx)\n movl $0,32(%edx)\n xor %eax,%eax\n ret\n"
    ".globl __setjmp3\n__setjmp3:\n mov 4(%esp),%edx\n mov %ebp,(%edx)\n mov %ebx,4(%edx)\n mov %edi,8(%edx)\n mov %esi,12(%edx)\n lea 4(%esp),%eax\n mov %eax,16(%edx)\n mov (%esp),%eax\n mov %eax,20(%edx)\n mov %fs:0,%eax\n mov %eax,24(%edx)\n jmp _osu_setjmp3\n"
    ".globl _longjmp\n_longjmp:\n mov 4(%esp),%edx\n push %edx\n call _osu_prima_longjmp\n add $4,%esp\n mov 4(%esp),%edx\n mov 8(%esp),%eax\n test %eax,%eax\n jnz 1f\n inc %eax\n1: mov 24(%edx),%ecx\n mov %ecx,%fs:0\n mov (%edx),%ebp\n mov 4(%edx),%ebx\n mov 8(%edx),%edi\n mov 12(%edx),%esi\n mov 16(%edx),%esp\n jmp *20(%edx)\n"
    // RtlUnwind(frame, ip, record, valore): salva i registri e torna a chi l'ha chiamata.
    ".globl _osu_ebp_call\n_osu_ebp_call:\n push %ebp\n push %ebx\n push %esi\n push %edi\n mov 20(%esp),%eax\n mov 24(%esp),%ebp\n call *%eax\n pop %edi\n pop %esi\n pop %ebx\n pop %ebp\n ret\n"
    ".globl _osu_ebp_jmp\n_osu_ebp_jmp:\n mov 4(%esp),%eax\n mov 8(%esp),%ebp\n mov 12(%esp),%esp\n jmp *%eax\n");
void osu_restore(CONTEXT *) __attribute__((noreturn)); int osu_ebp_call(void *f, void *ebp); void osu_ebp_jmp(void *f, void *ebp, void *esp) __attribute__((noreturn));
typedef struct Reg { struct Reg *next; int (*h)(EXCEPTION_RECORD *, struct Reg *, CONTEXT *, void *); } Reg;
static Reg *head(void) { return *(Reg **)teb(); }
void __attribute__((used)) osu_exc(Saved *s0) { // il puntatore sta in 4(%esp) gia' al suo posto
    Saved *s = s0; EXCEPTION_RECORD r; CONTEXT c; memset(&c, 0, sizeof c); fill(s, &r); c.ContextFlags = CONTEXT_FULL; c.Edi = s->di; c.Esi = s->si; c.Ebp = s->bp; c.Ebx = s->bx; c.Edx = s->dx; c.Eax = s->ax; c.Ecx = s->cx; c.Esp = s->sp; c.Eip = s->ip; c.EFlags = s->fl; c.SegCs = 0x23; c.SegSs = 0x2B; osu_dispatch(&r, &c);
}
void WINAPI RtlRaiseException(PEXCEPTION_RECORD r) { CONTEXT c; volatile int again = 0; RtlCaptureContext(&c); if (again) return; again = 1; osu_dispatch(r, &c); } // chi gestisce puo' dire "continua": si riparte da dopo la cattura
void osu_pila(void *sp) { if (uenv("OSU_PILA")) for (u32 *q = sp, n = 0, k = 0; n < 3000 && k < 60; n++) { Mod *m = mod_of((void *)q[n]); if (!m || q[n] < (u32)m->base + 4096) continue; IMAGE_SECTION_HEADER *z = IMAGE_FIRST_SECTION(nth(m->base)); if (q[n] - (u32)m->base >= z->VirtualAddress + z->Misc.VirtualSize) continue; u8 *i = (u8 *)q[n]; if (i[-5] == 0xE8 || i[-6] == 0xFF || i[-3] == 0xFF || i[-2] == 0xFF) { LOG("   +%x %S+%x", n * 4, m->name, (u32)(i - m->base)); k++; } } }
static int nodo_sistema(EXCEPTION_RECORD *r, Reg *f, CONTEXT *c, void *d) { return 1; } // continua la ricerca
void osu_dispatch(EXCEPTION_RECORD *r, CONTEXT *c) {
    if ((r->ExceptionCode & 0xFFFFFF00) == 0xC06D0000 && r->NumberParameters) { struct { DWORD cb; void *d; void **t; const char *dll; BOOL byn; const char *nome; } *q = (void *)r->ExceptionInformation[0]; LOG("[osu] manca %s in %s", q->byn ? q->nome : "un numero", q->dll); }
    if (uenv("OSU_ECC")) LOG("ecc %08X a %p dato %p", r->ExceptionCode, r->ExceptionAddress, (void *)r->ExceptionInformation[1]);
    if (r->ExceptionCode == 0xE06D7363 || r->ExceptionCode == 0xC0000005) osu_pila((void *)c->Esp);
    if (vectored(r, c)) osu_restore(c); u32 lo = (u32)*(void **)(teb() + 8), hi = (u32)*(void **)(teb() + 4);
    // Come fa Windows, mentre un gestore lavora in cima alla catena c'e' un nodo del sistema: il C++ di Microsoft
    // (_UnwindNestedFrames) se lo salva prima di RtlUnwind e lo ricollega dopo. Senza, ricollegava un nodo del programma,
    // anche a se stesso, e la ricerca del gestore girava all'infinito (OpenOffice con MSVCR90 vero, al primo "throw;").
    for (Reg *f = head(); f != (Reg *)-1 && (u32)f >= lo && (u32)f < hi; ) { void *disp = 0; Reg io = { f, nodo_sistema }; *(Reg **)teb() = &io; int q = f->h(r, f, c, &disp); Reg *poi = f->next; if (head() == &io) *(Reg **)teb() = io.next; if (q == 0) { if (r->ExceptionFlags & 1) break; osu_restore(c); } f = poi; }
    die(r, c);
}
void WINAPI RtlRestoreContext(PCONTEXT c, PEXCEPTION_RECORD r) { osu_restore(c); }
void WINAPI __attribute__((optimize("no-omit-frame-pointer"))) RtlUnwind(PVOID t, PVOID ip, PEXCEPTION_RECORD r, PVOID v) {
    EXCEPTION_RECORD lr; CONTEXT c; if (!r) { memset(&lr, 0, sizeof lr); lr.ExceptionCode = 0xC0000027; r = &lr; } r->ExceptionFlags |= 2 | (t ? 0 : 4); memset(&c, 0, sizeof c);
    for (Reg *f = head(); f != (Reg *)-1 && f != t; f = head()) { void *d = 0; f->h(r, f, &c, &d); *(Reg **)teb() = f->next; }
}
typedef struct { int prev; int (*filter)(void); void (*handler)(void); } Scope;
static int eh3(EXCEPTION_RECORD *r, Reg *f, Scope *t, CONTEXT *c, int none, u8 *ebp) {
    int *lvl = (int *)f + 3;
    if (r->ExceptionFlags & 6) { while (*lvl != none && *lvl >= 0) { int l = *lvl; *lvl = t[l].prev; if (!t[l].filter) osu_ebp_call(t[l].handler, ebp); } return 1; }
    EXCEPTION_POINTERS p = { r, c }; *(void **)((u8 *)f - 4) = &p;
    for (int l = *lvl; l != none && l >= 0; l = t[l].prev) if (t[l].filter) { int v = osu_ebp_call(t[l].filter, ebp); if (v < 0) return 0; if (v > 0) { RtlUnwind(f, 0, r, 0); while (*lvl != l && *lvl != none && *lvl >= 0) { int k = *lvl; *lvl = t[k].prev; if (!t[k].filter) osu_ebp_call(t[k].handler, ebp); } *lvl = t[l].prev; osu_ebp_jmp(t[l].handler, ebp, ((void **)f)[-2]); } }
    return 1;
}
int _except_handler3(EXCEPTION_RECORD *r, Reg *f, CONTEXT *c, void *d) { return eh3(r, f, ((Scope **)f)[2], c, -1, (u8 *)f + 16); }
int _except_handler4_common(ULONG *cookie, void (*chk)(void), EXCEPTION_RECORD *r, Reg *f, CONTEXT *c, void *d) { int *t = (int *)(((ULONG *)f)[2] ^ *cookie); return eh3(r, f, (Scope *)(t + 4), c, -2, (u8 *)f + 16); }
void _global_unwind2(void *f) { RtlUnwind(f, 0, 0, 0); }
void _local_unwind2(Reg *f, int stop) { int *lvl = (int *)f + 3; Scope *t = ((Scope **)f)[2]; while (*lvl != -1 && *lvl != stop) { int l = *lvl; *lvl = t[l].prev; if (!t[l].filter) osu_ebp_call(t[l].handler, (u8 *)f + 16); } }
void _chkesp(void) {}
asm(".globl __chkstk\n__chkstk:\n.globl __alloca_probe\n__alloca_probe:\n push %ecx\n lea 8(%esp),%ecx\n sub %eax,%ecx\n and $-4,%ecx\n mov %esp,%eax\n mov %ecx,%esp\n mov (%eax),%ecx\n mov 4(%eax),%eax\n push %eax\n ret\n");
LONG run_guarded(LPTHREAD_START_ROUTINE f, void *arg) { return f(arg); }
#endif
USHORT WINAPI RtlCaptureStackBackTrace(ULONG s, ULONG n, PVOID *b, PULONG h) { return 0; }
USHORT WINAPI CaptureStackBackTrace(ULONG s, ULONG n, PVOID *b, PULONG h) { return 0; }
BOOL WINAPI GetThreadContext(HANDLE h, LPCONTEXT c) { FAIL(ERROR_NOT_SUPPORTED, FALSE); }
BOOL WINAPI SetThreadContext(HANDLE h, const CONTEXT *c) { FAIL(ERROR_NOT_SUPPORTED, FALSE); }
BOOL WINAPI IsDebuggerPresent(void) { return FALSE; }
BOOL WINAPI CheckRemoteDebuggerPresent(HANDLE h, PBOOL p) { *p = FALSE; return TRUE; }
#if ARM
void WINAPI DebugBreak(void) { asm("brk #0xF000"); }
#else
void WINAPI DebugBreak(void) { asm("int3"); }
#endif
void WINAPI OutputDebugStringA(LPCSTR s) { if (uenv("OSU_DEBUG")) LOG("[debug] %s", s); }
void WINAPI OutputDebugStringW(LPCWSTR s) { if (uenv("OSU_DEBUG")) LOG("[debug] %S", s); }
