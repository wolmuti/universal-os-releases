// Eccezioni per i programmi ARM a 64 bit: segnali del kernel, tabelle .pdata/.xdata, chiamata dei blocchi catch e finally.
typedef struct { u64 magic, sig, err; CONTEXT c; } Saved;
#define UNW 0x20000000u // CONTEXT_UNWOUND_TO_CALL: il punto e' un indirizzo di ritorno, la chiamata sta 4 byte prima
void osu_exc(Saved *s); extern u8 osu_exc_r[]; // osu_exc_r: "indirizzo di ritorno" di osu_exc, riconosciuto da passo()
// ucontext di Linux: i registri stanno da 176 in poi (indirizzo dell'errore, x0-x30, sp, pc, pstate), poi quelli in virgola mobile.
void __attribute__((used)) osu_sig(int sig, u8 *si, u8 *uc) {
    u64 *m = (u64 *)(uc + 176), *rg = m + 1;
    if (sig == 4) { u32 op = *(u32 *)rg[32]; if ((op & 0xFFF00000) == 0xD5300000) { if ((op & 31) != 31) rg[op & 31] = 0; rg[32] += 4; return; } } // registri di sistema: Windows risponde lui, qui vale "nessuna capacita' in piu'"
    Saved *s = (void *)((P(__builtin_frame_address(0)) - 4096 - sizeof(Saved)) & ~63ull); /* sotto il quadro del segnale, che serve ancora per tornare */ memset(s, 0, sizeof *s); s->sig = sig; s->err = *(int *)(si + 8);
    s->c.ContextFlags = 0x40000F; for (int i = 0; i < 31; i++) s->c.X[i] = rg[i]; s->c.Sp = rg[31]; s->c.Pc = rg[32]; s->c.Cpsr = (DWORD)rg[33]; s->magic = m[0];
    u32 *f = (u32 *)(((uintptr_t)(m + 35) + 15) & ~15ull); for (int k = 0; k < 8 && f[0] && f[1]; k++, f = (u32 *)((u8 *)f + f[1])) if (f[0] == 0x46508001) { s->c.Fpsr = f[2]; s->c.Fpcr = f[3]; memcpy(s->c.V, f + 4, 512); break; }
    rg[0] = P(s); rg[31] = P(s); rg[32] = P(osu_exc); rg[30] = P(osu_exc_r); rg[29] = 0;
}
asm(".text\n.globl osu_rest\nosu_rest:\n mov x8,#139\n svc #0\n.globl osu_exc_r\nosu_exc_r:\n brk #1\n.globl osu_via\nosu_via:\n mov x8,#93\n mov x0,xzr\n svc #0\n");
void osu_rest(void); void osu_via(void);
void seh_init(void) {
    u64 a[4] = { P(osu_sig), 0x04000000 | 4 | 0x40000000, P(osu_rest), 0 };
    static const int s[] = { 11, 7, 8, 4, 5 }; for (int i = 0; i < 5; i++) sys4(S_SIGACTION, s[i], P(a), 0, 8);
    u64 via[4] = { P(osu_via), 0x04000000, P(osu_rest), 0 }; sys4(S_SIGACTION, 12, P(via), 0, 8);
    u64 ign[4] = { 1, 0x04000000, P(osu_rest), 0 }; sys4(S_SIGACTION, 13, P(ign), 0, 8);
}
static void fill(Saved *s, EXCEPTION_RECORD *r) {
    memset(r, 0, sizeof *r); r->ExceptionAddress = (void *)s->c.Pc; DWORD c = EXCEPTION_ACCESS_VIOLATION; u32 op = s->sig == 5 || s->sig == 4 ? *(u32 *)s->c.Pc : 0;
    switch (s->sig) {
    case 8: c = EXCEPTION_INT_DIVIDE_BY_ZERO; break; case 4: c = EXCEPTION_ILLEGAL_INSTRUCTION; break;
    case 5: c = EXCEPTION_BREAKPOINT; r->NumberParameters = 1; if (op == 0xD43E0060) { c = 0xC0000409; r->ExceptionInformation[0] = s->c.X[0]; r->ExceptionFlags = 1; } else if (op == 0xD43E0080) c = 0xC0000420; else if (op == 0xD43E0100) c = EXCEPTION_INT_DIVIDE_BY_ZERO, r->NumberParameters = 0; break; // brk usati dal compilatore: fastfail, assert, divisione per zero
    default: r->NumberParameters = 2; r->ExceptionInformation[1] = s->magic; r->ExceptionInformation[0] = s->magic == s->c.Pc ? 8 : 0;
        if (!r->ExceptionInformation[0]) { u32 i = *(u32 *)s->c.Pc; if ((i & 0x3A000000) == 0x28000000) r->ExceptionInformation[0] = !(i >> 22 & 1); else if ((i & 0x3B000000) == 0x39000000 || (i & 0x3B000000) == 0x38000000) r->ExceptionInformation[0] = !(i >> 22 & 3); } }
    r->ExceptionCode = c;
}
asm(".globl RtlCaptureContext\nRtlCaptureContext:\n str x0,[x0,#8]\n stp x1,x2,[x0,#16]\n stp x3,x4,[x0,#32]\n stp x5,x6,[x0,#48]\n stp x7,x8,[x0,#64]\n stp x9,x10,[x0,#80]\n stp x11,x12,[x0,#96]\n stp x13,x14,[x0,#112]\n stp x15,x16,[x0,#128]\n stp x17,x18,[x0,#144]\n stp x19,x20,[x0,#160]\n stp x21,x22,[x0,#176]\n stp x23,x24,[x0,#192]\n stp x25,x26,[x0,#208]\n stp x27,x28,[x0,#224]\n stp x29,x30,[x0,#240]\n mov x1,sp\n stp x1,x30,[x0,#256]\n"
    " movz w1,#0x40,lsl #16\n movk w1,#0xF\n movk w1,#0x2040,lsl #16\n str w1,[x0]\n mrs x1,nzcv\n str w1,[x0,#4]\n mrs x1,fpcr\n str w1,[x0,#0x310]\n mrs x1,fpsr\n str w1,[x0,#0x314]\n add x1,x0,#0x110\n stp q0,q1,[x1]\n stp q2,q3,[x1,#32]\n stp q4,q5,[x1,#64]\n stp q6,q7,[x1,#96]\n stp q8,q9,[x1,#128]\n stp q10,q11,[x1,#160]\n stp q12,q13,[x1,#192]\n stp q14,q15,[x1,#224]\n stp q16,q17,[x1,#256]\n stp q18,q19,[x1,#288]\n stp q20,q21,[x1,#320]\n stp q22,q23,[x1,#352]\n stp q24,q25,[x1,#384]\n stp q26,q27,[x1,#416]\n stp q28,q29,[x1,#448]\n stp q30,q31,[x1,#480]\n ldr x1,[x0,#16]\n ret\n"
    ".globl _setjmp\n_setjmp:\n.globl _setjmpex\n_setjmpex:\n stp x1,xzr,[x0]\n stp x19,x20,[x0,#16]\n stp x21,x22,[x0,#32]\n stp x23,x24,[x0,#48]\n stp x25,x26,[x0,#64]\n stp x27,x28,[x0,#80]\n stp x29,x30,[x0,#96]\n mov x2,sp\n str x2,[x0,#112]\n mrs x2,fpcr\n str w2,[x0,#120]\n mrs x2,fpsr\n str w2,[x0,#124]\n stp d8,d9,[x0,#128]\n stp d10,d11,[x0,#144]\n stp d12,d13,[x0,#160]\n stp d14,d15,[x0,#176]\n mov x0,xzr\n ret\n"
    ".globl longjmp\nlongjmp:\n ldp x19,x20,[x0,#16]\n ldp x21,x22,[x0,#32]\n ldp x23,x24,[x0,#48]\n ldp x25,x26,[x0,#64]\n ldp x27,x28,[x0,#80]\n ldp x29,x30,[x0,#96]\n ldr x2,[x0,#112]\n mov sp,x2\n ldr w2,[x0,#120]\n msr fpcr,x2\n ldp d8,d9,[x0,#128]\n ldp d10,d11,[x0,#144]\n ldp d12,d13,[x0,#160]\n ldp d14,d15,[x0,#176]\n cmp w1,#0\n csinc w0,w1,wzr,ne\n ret\n"
    // osu_blocco(f, a, b, registri): chiama un pezzo di funzione (filtro, finally, catch) con i registri x19-x29 e d8-d15 della funzione che lo contiene.
    ".globl osu_blocco\nosu_blocco:\n stp x29,x30,[sp,#-176]!\n stp x19,x20,[sp,#16]\n stp x21,x22,[sp,#32]\n stp x23,x24,[sp,#48]\n stp x25,x26,[sp,#64]\n stp x27,x28,[sp,#80]\n stp d8,d9,[sp,#96]\n stp d10,d11,[sp,#112]\n stp d12,d13,[sp,#128]\n stp d14,d15,[sp,#144]\n str x3,[sp,#160]\n mov x9,x0\n mov x0,x1\n mov x1,x2\n"
    " ldp x19,x20,[x3]\n ldp x21,x22,[x3,#16]\n ldp x23,x24,[x3,#32]\n ldp x25,x26,[x3,#48]\n ldp x27,x28,[x3,#64]\n ldr x29,[x3,#80]\n ldp d8,d9,[x3,#88]\n ldp d10,d11,[x3,#104]\n ldp d12,d13,[x3,#120]\n ldp d14,d15,[x3,#136]\n blr x9\n.globl osu_blocco_r\nosu_blocco_r:\n"
    " ldp x19,x20,[sp,#16]\n ldp x21,x22,[sp,#32]\n ldp x23,x24,[sp,#48]\n ldp x25,x26,[sp,#64]\n ldp x27,x28,[sp,#80]\n ldp d8,d9,[sp,#96]\n ldp d10,d11,[sp,#112]\n ldp d12,d13,[sp,#128]\n ldp d14,d15,[sp,#144]\n ldp x29,x30,[sp],#176\n ret\n"
    // osu_consol(registri, funzione, eccezione): chiama la funzione che esegue il catch, poi riparte dove risponde. La pila di chi ha lanciato resta sotto.
    ".globl osu_consol\nosu_consol:\n sub sp,sp,#32\n str x0,[sp]\n mov x19,x0\n mov x9,x1\n mov x0,x2\n blr x9\n.globl osu_consol_r\nosu_consol_r:\n str x0,[x19,#264]\n mov x0,x19\n b osu_restore\n");
// Riprende da uno stato qualunque, registri d'appoggio compresi: lo fa il kernel, come al ritorno da un segnale.
void __attribute__((noreturn, used)) osu_restore(CONTEXT *c) {
    static const u32 firma[2] = { 0x46508001, 528 }; u64 q[600]; u8 *b = (u8 *)((P(q) + 15) & ~15ull); memset(b, 0, 1200); // il kernel vuole leggibile tutto il quadro, 4,6 KB
    u64 *m = (u64 *)(b + 128 + 176); for (int i = 0; i < 31; i++) m[1 + i] = c->X[i]; m[19] = P(teb()); m[32] = c->Sp; m[33] = c->Pc; m[34] = c->Cpsr & 0xF0000000;
    u32 *f = (u32 *)(m + 36); memcpy(f, firma, 8); f[2] = c->Fpsr; f[3] = c->Fpcr; memcpy(f + 4, c->V, 512);
    asm volatile("mov sp,%0\n mov x8,#139\n svc #0\n brk #1" : : "r"(b)); __builtin_unreachable();
}
u64 osu_blocco(void *f, u64 a, u64 b, u64 *nv); void osu_consol(CONTEXT *, void *, EXCEPTION_RECORD *) __attribute__((noreturn)); extern u8 osu_blocco_r[], osu_consol_r[];
static void nonvol(CONTEXT *c, u64 *o) { for (int i = 0; i < 11; i++) o[i] = c->X[19 + i]; for (int i = 0; i < 8; i++) o[11 + i] = c->V[8 + i].D[0]; }
void __attribute__((used)) osu_exc(Saved *s) { EXCEPTION_RECORD r; fill(s, &r); osu_dispatch(&r, &s->c); }
void WINAPI RtlRaiseException(PEXCEPTION_RECORD r) { CONTEXT c; volatile int again = 0; RtlCaptureContext(&c); if (again) return; again = 1; osu_dispatch(r, &c); }
static u32 lunga(u8 *b, IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY *f) { return f->UnwindData & 3 ? (f->UnwindData >> 2 & 0x7FF) * 4 : (*(u32 *)(b + f->UnwindData) & 0x3FFFF) * 4; }
PRUNTIME_FUNCTION WINAPI RtlLookupFunctionEntry(DWORD64 pc, PDWORD64 base, PUNWIND_HISTORY_TABLE h) {
    Mod *m = mod_of((void *)pc); u8 *b = m ? m->base : pc >= P(g_self) && pc < P(g_self) + nth(g_self)->OptionalHeader.SizeOfImage ? g_self : 0; if (!b) return 0; *base = P(b);
    IMAGE_DATA_DIRECTORY d = nth(b)->OptionalHeader.DataDirectory[3]; IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY *f = (void *)(b + d.VirtualAddress); int lo = 0, hi = d.VirtualAddress ? (int)(d.Size / sizeof *f) - 1 : -1; u32 rva = (u32)(pc - P(b));
    while (lo <= hi) { int k = (lo + hi) / 2; if (rva < f[k].BeginAddress) hi = k - 1; else if (rva >= f[k].BeginAddress + lunga(b, f + k)) lo = k + 1; else return (PRUNTIME_FUNCTION)(f + k); } return 0;
}
// ---- codici di .xdata
static int lcod(u8 c) { return c < 0xC0 ? 1 : c < 0xE0 ? 2 : c == 0xE0 ? 4 : c == 0xE2 ? 2 : c == 0xE7 ? 3 : c >= 0xF8 && c < 0xFC ? c - 0xF6 : 1; }
static int quanti(u8 *p, u8 *e) { int n = 0; for (; p < e && *p != 0xE4 && *p != 0xE5; p += lcod(*p)) n++; return n; }
static void regx(CONTEXT *c, int r, u64 a) { c->X[r] = *(u64 *)a; } static void regd(CONTEXT *c, int r, u64 a) { c->V[r].Low = *(u64 *)a; c->V[r].High = 0; }
static int esegui(u8 *p, u8 *e, CONTEXT *c, int salta) { // 1: il punto di ripresa era nella pila (stato salvato da un'eccezione)
    int altri = 0; for (; p < e; p += lcod(*p)) {
        if (*p == 0xE4) break; if (*p == 0xE5) continue; if (salta) { salta--; continue; }
        u32 v = lcod(*p) > 1 ? p[0] << 8 | p[1] : p[0]; int z = v & 63;
        if (*p < 0x20) c->Sp += 16 * (*p & 31);
        else if (*p < 0x40) { for (int i = 0; i <= altri; i++) { regx(c, 19 + 2 * i, c->Sp + 16 * i); regx(c, 20 + 2 * i, c->Sp + 16 * i + 8); } altri = 0; c->Sp += 8 * (*p & 31); }
        else if (*p < 0x80) { regx(c, 29, c->Sp + 8 * (*p & 63)); regx(c, 30, c->Sp + 8 * (*p & 63) + 8); }
        else if (*p < 0xC0) { regx(c, 29, c->Sp); regx(c, 30, c->Sp + 8); c->Sp += 8 * ((*p & 63) + 1); }
        else if (*p < 0xC8) c->Sp += 16 * (v & 0x7FF);
        else if (*p < 0xD0) { int pre = *p >= 0xCC, r = 19 + (v >> 6 & 15); u64 a = c->Sp + (pre ? 0 : 8 * z); for (int i = 0; i <= altri; i++) { regx(c, r + 2 * i, a + 16 * i); regx(c, r + 2 * i + 1, a + 16 * i + 8); } altri = 0; if (pre) c->Sp += 8 * (z + 1); }
        else if (*p < 0xD4) regx(c, 19 + (v >> 6 & 15), c->Sp + 8 * z);
        else if (*p < 0xD6) { regx(c, 19 + (v >> 5 & 15), c->Sp); c->Sp += 8 * ((v & 31) + 1); }
        else if (*p < 0xD8) { regx(c, 19 + 2 * (v >> 6 & 7), c->Sp + 8 * z); regx(c, 30, c->Sp + 8 * z + 8); }
        else if (*p < 0xDC) { int pre = *p >= 0xDA, r = 8 + (v >> 6 & 7); u64 a = c->Sp + (pre ? 0 : 8 * z); for (int i = 0; i <= altri; i++) { regd(c, r + 2 * i, a + 16 * i); regd(c, r + 2 * i + 1, a + 16 * i + 8); } altri = 0; if (pre) c->Sp += 8 * (z + 1); }
        else if (*p < 0xDE) regd(c, 8 + (v >> 6 & 7), c->Sp + 8 * z);
        else if (*p == 0xDE) { regd(c, 8 + (v >> 5 & 7), c->Sp); c->Sp += 8 * ((v & 31) + 1); }
        else if (*p == 0xE0) c->Sp += 16ull * (p[1] << 16 | p[2] << 8 | p[3]);
        else if (*p == 0xE1) c->Sp = c->X[29]; else if (*p == 0xE2) c->Sp = c->X[29] - 8 * p[1];
        else if (*p == 0xE6) altri++;
        else if (*p == 0xE7) { int r = p[1] & 31, pre = p[1] >> 5 & 1, due = p[1] >> 6 & 1, o = p[2] & 63, t = p[2] >> 6; int sc_ = pre || due || t == 2 ? 16 : 8; u64 a = c->Sp + (pre ? 0 : o * sc_); for (int i = 0; i <= due; i++) { if (t == 0) regx(c, r + i, a + 8 * i); else if (t == 1) regd(c, r + i, a + 8 * i); else memcpy(&c->V[r + i], (void *)(a + 16 * i), 16); } if (pre) c->Sp += 16 * (o + 1); }
        else if (*p == 0xE9) { u64 *q = (u64 *)c->Sp; c->Sp = q[0]; c->Pc = q[1]; c->ContextFlags &= ~UNW; return 1; } else if (*p == 0xEA) { *c = *(CONTEXT *)c->Sp; c->ContextFlags &= ~UNW; return 1; }
    }
    return 0;
}
static int compatta(CONTEXT *c, u32 u) { // forma compressa: tutto si ricava da pochi campi
    int rf = u >> 13 & 7, ri = u >> 16 & 15, h = u >> 20 & 1, cr = u >> 21 & 3, fs = (u >> 23) * 16, is = ri * 8 + (cr == 1 ? 8 : 0), ff = rf ? rf * 8 + 8 : 0, rs = (is + ff + 64 * h + 15) & ~15, loc = fs - rs;
    if (cr >= 2) { c->Sp = c->X[29]; u64 a = c->Sp; regx(c, 29, a); regx(c, 30, a + 8); } c->Sp += loc;
    for (int i = 0; i < ri; i++) regx(c, 19 + i, c->Sp + 8 * i); if (cr == 1) regx(c, 30, c->Sp + 8 * ri); if (rf) for (int i = 0; i <= rf; i++) regd(c, 8 + i, c->Sp + is + 8 * i); c->Sp += rs; return 0;
}
PEXCEPTION_ROUTINE WINAPI RtlVirtualUnwind(DWORD type, DWORD64 base, DWORD64 pc, PRUNTIME_FUNCTION f_, PCONTEXT c, PVOID *data, PDWORD64 est, PKNONVOLATILE_CONTEXT_POINTERS kp) {
    IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY *f = (void *)f_; PEXCEPTION_ROUTINE h = 0; int pronto = 0; *data = 0; if (!f) goto fine;
    u32 off = (u32)(pc - base - f->BeginAddress), u = f->UnwindData;
    if (u & 3) { u32 n = (u >> 2 & 0x7FF) * 4; if ((off || (u & 3) == 2) && !(off == n - 4 && !(c->ContextFlags & UNW))) compatta(c, u); }
    else {
        u32 *x = (u32 *)(base + u), w = *x++, len = (w & 0x3FFFF) * 4; int ne = w >> 22 & 31, nc = w >> 27; if (!ne && !nc) { ne = *x & 0xFFFF; nc = *x >> 16 & 255; x++; }
        u32 *ep = x; if (!(w >> 21 & 1)) x += ne; u8 *cd = (u8 *)x, *e = cd + nc * 4; int n = quanti(cd, e);
        if (off < (u32)n * 4) { pronto = esegui(cd, e, c, n - off / 4); goto fine; }
        if (w >> 21 & 1) { int k = quanti(cd + ne, e) + 1; if (off >= len - k * 4 && !(c->ContextFlags & UNW)) { pronto = esegui(cd + ne, e, c, (off - (len - k * 4)) / 4); goto fine; } }
        else for (int i = 0; i < ne; i++) { u32 s = (ep[i] & 0x3FFFF) * 4; u8 *q = cd + (ep[i] >> 22); if (off >= s && off <= s + quanti(q, e) * 4 && !(c->ContextFlags & UNW)) { pronto = esegui(q, e, c, (off - s) / 4); goto fine; } }
        pronto = esegui(cd, e, c, 0); if (w >> 20 & 1) { h = (PEXCEPTION_ROUTINE)(base + *(u32 *)e); *data = e + 4; }
    }
fine:
    if (!pronto) { c->Pc = c->Lr & 0x7FFFFFFFFFFFull; c->ContextFlags |= UNW; } *est = c->Sp; return h;
}
static int inst(u64 sp) { return sp >= *(u64 *)(teb() + 0x10) && sp <= *(u64 *)(teb() + 8) && !(sp & 7); }
// Un passo verso chi ha chiamato. In `d` la funzione di partenza; 0 se la pila e' finita. *h: la routine che gestisce le eccezioni, se c'e'.
static int passo(CONTEXT *c, DISPATCHER_CONTEXT *d, u64 *nv, PEXCEPTION_ROUTINE *h) {
    *h = 0; if (c->Pc == P(osu_consol_r)) { *c = **(CONTEXT **)c->Sp; return 1; } if (c->Pc == P(osu_exc_r)) { *c = ((Saved *)c->Sp)->c; return 1; }
    u64 base, est, pc = c->Pc; if (!pc || !inst(c->Sp)) return 0; int un = !!(c->ContextFlags & UNW); PRUNTIME_FUNCTION f = RtlLookupFunctionEntry(pc - (un ? 4 : 0), &base, 0); void *data = 0; nonvol(c, nv);
    if (pc == P(osu_blocco_r)) { u64 s = c->Sp; for (int i = 0; i < 10; i++) regx(c, 19 + i, s + 16 + 8 * i); for (int i = 0; i < 8; i++) regd(c, 8 + i, s + 96 + 8 * i); regx(c, 29, s); regx(c, 30, s + 8); c->Sp = s + 176; c->Pc = c->Lr; c->ContextFlags |= UNW; return 1; }
    if (!f) { if (un && c->Lr == pc) return 0; c->Pc = c->Lr; c->ContextFlags |= UNW; return 1; }
    memset(d, 0, sizeof *d); d->ControlPc = pc; d->ImageBase = base; d->FunctionEntry = f; d->ControlPcIsUnwound = un; d->NonVolatileRegisters = (PBYTE)nv;
    *h = RtlVirtualUnwind(0, base, pc - (un ? 4 : 0), f, c, &data, &est, 0); d->EstablisherFrame = est; d->LanguageHandler = *h; d->HandlerData = data; return 1;
}
static void pila_di(CONTEXT k) { DISPATCHER_CONTEXT d; u64 nv[19]; PEXCEPTION_ROUTINE h; for (int n = 0; n < 24; n++) { Mod *m = mod_of((void *)k.Pc); LOG("   %S+%x sp %x", m ? m->name : L"sistema", (u32)(k.Pc - (m ? P(m->base) : P(g_self))), (u32)k.Sp); if (!passo(&k, &d, nv, &h)) break; } }
void osu_pila(void *sp) { if (uenv("OSU_PILA")) { CONTEXT c; RtlCaptureContext(&c); pila_di(c); } }
void osu_dispatch(EXCEPTION_RECORD *r, CONTEXT *orig) {
    if (uenv("OSU_ECC")) LOG("ecc %08X a %p dato %p", r->ExceptionCode, r->ExceptionAddress, (void *)r->ExceptionInformation[1]);
    if (uenv("OSU_PILA")) pila_di(*orig);
    if (r->ExceptionCode != 0xC0000409 && vectored(r, orig)) osu_restore(orig);
    CONTEXT c = *orig; DISPATCHER_CONTEXT d; u64 nv[19]; PEXCEPTION_ROUTINE h;
    for (int n = 0; n < 4000; n++) {
        CONTEXT qui = c; if (!passo(&c, &d, nv, &h)) break;
        if (h && inst(d.EstablisherFrame)) { d.ContextRecord = &qui; CONTEXT oc = *orig; EXCEPTION_DISPOSITION q = h(r, (void *)d.EstablisherFrame, &oc, &d); if (q == ExceptionContinueExecution) { if (r->ExceptionFlags & 1) break; osu_restore(&oc); } }
    }
    die(r, orig);
}
void WINAPI RtlRestoreContext(PCONTEXT c, PEXCEPTION_RECORD r) {
    if (r && r->ExceptionCode == 0x80000029 && r->NumberParameters >= 1) { u64 nv[19]; nonvol(c, nv); if (r->NumberParameters > 10) r->ExceptionInformation[10] = P(nv); osu_consol(c, (void *)r->ExceptionInformation[0], r); }
    osu_restore(c);
}
void WINAPI RtlUnwindEx(PVOID target, PVOID tip, PEXCEPTION_RECORD r, PVOID ret, PCONTEXT cx, PUNWIND_HISTORY_TABLE ht) {
    EXCEPTION_RECORD lr; if (!r) { memset(&lr, 0, sizeof lr); lr.ExceptionCode = 0xC0000027; r = &lr; } r->ExceptionFlags |= 2 | (target ? 0 : 4);
    CONTEXT c, nx; RtlCaptureContext(&c); DISPATCHER_CONTEXT d; u64 nv[19]; PEXCEPTION_ROUTINE h; memset(&d, 0, sizeof d);
    for (;;) {
        nx = c; d.EstablisherFrame = 0; if (!passo(&nx, &d, nv, &h)) break; u64 est = d.EstablisherFrame; if (!est) { c = nx; continue; }
        int last = est == P(target); if (last) r->ExceptionFlags |= 0x20;
        if (h) { d.TargetPc = P(tip); d.ContextRecord = &c; c.X0 = P(ret); h(r, (void *)est, &c, &d); r->ExceptionFlags &= ~0x40; }
        if (last) { c.X0 = P(ret); c.Pc = P(tip); c.ContextFlags &= ~UNW; if (cx) { *cx = c; RtlRestoreContext(cx, r); } RtlRestoreContext(&c, r); }
        if (est > P(target) && target) break; c = nx;
    }
    die(r, &c);
}
void WINAPI RtlUnwind(PVOID t, PVOID ip, PEXCEPTION_RECORD r, PVOID v) { CONTEXT c; RtlUnwindEx(t, ip, r, v, &c, 0); }
EXCEPTION_DISPOSITION __C_specific_handler(PEXCEPTION_RECORD r, void *frame, PCONTEXT c, PDISPATCHER_CONTEXT d) {
    struct { u32 n; struct { u32 da, a, h, salto; } r[1]; } *t = (void *)d->HandlerData; u32 pc = (u32)(d->ControlPc - d->ImageBase) - (d->ControlPcIsUnwound ? 4 : 0); u64 *nv = (u64 *)d->NonVolatileRegisters;
    if (!(r->ExceptionFlags & 0x66)) { EXCEPTION_POINTERS p = { r, c };
        for (u32 i = d->ScopeIndex; i < t->n; i++) if (pc >= t->r[i].da && pc < t->r[i].a && t->r[i].salto) { long v = 1; if (t->r[i].h != 1) v = (long)osu_blocco((void *)(d->ImageBase + t->r[i].h), P(&p), nv[10], nv); if (v < 0) return ExceptionContinueExecution; if (v > 0) RtlUnwindEx(frame, (void *)(d->ImageBase + t->r[i].salto), r, (void *)(ULONG_PTR)r->ExceptionCode, c, 0); }
    } else { u32 tg = (u32)(d->TargetPc - d->ImageBase);
        for (u32 i = d->ScopeIndex; i < t->n; i++) if (pc >= t->r[i].da && pc < t->r[i].a) { if (r->ExceptionFlags & 0x20 && tg >= t->r[i].da && tg < t->r[i].a && !t->r[i].salto) break; if (t->r[i].salto) { if (r->ExceptionFlags & 0x20 && tg == t->r[i].salto) break; } else { d->ScopeIndex = i + 1; osu_blocco((void *)(d->ImageBase + t->r[i].h), 1, nv[10], nv); } }
    } return ExceptionContinueSearch;
}
BOOLEAN WINAPI RtlAddFunctionTable(PRUNTIME_FUNCTION f, DWORD n, DWORD64 b) { return TRUE; }
BOOLEAN WINAPI RtlDeleteFunctionTable(PRUNTIME_FUNCTION f) { return TRUE; }
BOOLEAN WINAPI RtlInstallFunctionTableCallback(DWORD64 a, DWORD64 b, DWORD l, PGET_RUNTIME_FUNCTION_CALLBACK c, PVOID x, PCWSTR d) { return TRUE; }
LONG run_guarded(LPTHREAD_START_ROUTINE f, void *arg) { return f(arg); }
asm(".globl __chkstk\n__chkstk:\n ret\n"); // la pila e' gia' tutta disponibile
