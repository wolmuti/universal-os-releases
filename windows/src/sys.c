// Avvio, chiamate al kernel, memoria, thread, sincronizzazione.
#include "osu.h"

// ---------------- chiamate al kernel ----------------
#if ARM
#include "arm_sys.h"
#elif RVA64
i64 sc(int n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f) {
    register u64 r10 asm("r10") = d; register u64 r8 asm("r8") = e; register u64 r9 asm("r9") = f; i64 r;
    asm volatile("syscall" : "=a"(r) : "a"((u64)n), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return r;
}
// Il nuovo thread riparte da qui con la pila preparata: [funzione]
asm(".globl osu_clone\nosu_clone:\n push %rdi\n push %rsi\n mov %rcx,%rdi\n mov %rdx,%rsi\n mov %r8,%rdx\n xor %r10d,%r10d\n xor %r8d,%r8d\n mov $56,%eax\n syscall\n test %rax,%rax\n jz 1f\n pop %rsi\n pop %rdi\n ret\n1: xor %ebp,%ebp\n pop %rcx\n pop %rax\n sub $32,%rsp\n call *%rax\n ud2\n");
i64 osu_clone(u64 flags, void *stack, void *ptid);
#else
// Un processo a 32 bit entra nel codice a 64 bit (selettore 0x33) giusto per l'istruzione syscall.
asm(".globl _osu_sc32\n_osu_sc32:\n push %ebx\n push %esi\n push %edi\n push %ebp\n mov 20(%esp),%ebx\n lcall $0x33,$1f\n pop %ebp\n pop %edi\n pop %esi\n pop %ebx\n ret\n"
    ".code64\n1: mov %ebx,%ebx\n mov (%rbx),%eax\n mov 8(%rbx),%rdi\n mov 16(%rbx),%rsi\n mov 24(%rbx),%rdx\n mov 32(%rbx),%r10\n mov 40(%rbx),%r8\n mov 48(%rbx),%r9\n syscall\n mov %rax,56(%rbx)\n lretl\n"
    ".code32\n.globl _osu_clone32\n_osu_clone32:\n push %ebx\n push %esi\n push %edi\n push %ebp\n mov 20(%esp),%ebx\n lcall $0x33,$2f\n pop %ebp\n pop %edi\n pop %esi\n pop %ebx\n ret\n"
    ".code64\n2: mov %ebx,%ebx\n mov $56,%eax\n mov 8(%rbx),%rdi\n mov 16(%rbx),%rsi\n mov 24(%rbx),%rdx\n xor %r10d,%r10d\n xor %r8d,%r8d\n syscall\n lretl\n"
    ".code32\n.globl _osu_thr32\n_osu_thr32:\n xor %ebp,%ebp\n pop %eax\n pop %ecx\n push %ecx\n call *%eax\n ud2\n");
void osu_sc32(u64 *); int osu_clone32(u64 *); void osu_thr32(void);
i64 sc(int n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f) {
    u64 v[8] = { (u32)n, a, b, c, d, e, f, 0 };
    osu_sc32(v);
    return (i64)v[7];
}
#endif

long fwait(volatile LONG *a, LONG v, u64 ns) {
    KTime t = { ns / 1000000000ull, ns % 1000000000ull };
    return (long)sc(S_FUTEX, P(a), 0x80, (u32)v, ns == ~0ull ? 0 : P(&t), 0, 0);
}
// Come fwait, ma si sveglia solo per i segni in chi (FUTEX_WAIT_BITSET, che vuole la scadenza assoluta).
long fwait_chi(volatile LONG *a, LONG v, u64 ns, u32 chi) {
    u64 f = ns == ~0ull ? 0 : now_ns() + ns; KTime t = { f / 1000000000ull, f % 1000000000ull };
    return (long)sc(S_FUTEX, P(a), 0x89, (u32)v, ns == ~0ull ? 0 : P(&t), 0, chi);
}
void fwake(volatile LONG *a, int n) { sc(S_FUTEX, P(a), 0x81, n, 0, 0, 0); }
void lock(Lock *l) {
    LONG c = InterlockedCompareExchange(l, 1, 0);
    if (!c) return;
    if (c != 2) c = InterlockedExchange(l, 2);
    while (c) { fwait(l, 2, ~0ull); c = InterlockedExchange(l, 2); }
}
void unlock(Lock *l) { if (InterlockedExchange(l, 0) == 2) fwake(l, 1); }

u64 now_ns(void) { KTime t; sys2(S_CLOCK_GETTIME, 1, P(&t)); return t.s * 1000000000ull + t.ns; }
u64 real_100ns(void) { KTime t; sys2(S_CLOCK_GETTIME, 0, P(&t)); return (t.s + 11644473600ull) * 10000000ull + t.ns / 100; }

void logf_(const char *f, ...) {
    char b[600]; va_list ap; va_start(ap, f);
    int n = fmtA(b, sizeof b - 2, f, ap); va_end(ap);
    if (n < 0 || n > (int)sizeof b - 2) n = sizeof b - 2;
    b[n++] = '\n';
    sys3(S_WRITE, 2, P(b), n);
}

// ---------------- memoria ----------------
#define PAGE 4096u
static void *pages(SIZE_T n, int prot) {
    i64 r = sc(S_MMAP, 0, n, prot, RVA64 ? 0x22 : 0x62, ~0ull, 0);
    return r < 0 && r > -4096 ? 0 : (void *)(uintptr_t)r;
}
typedef struct Blk { SIZE_T size; u32 cls, magic; } Blk; // 16 byte
#ifndef _WIN64
#define HDR 16
#else
#define HDR 16
#endif
static Lock heap_l; static void *freel[64]; static u8 *arena, *arena_end;
static SIZE_T csize(int c) { return c < 16 ? (SIZE_T)(c + 1) * 16 : (SIZE_T)(16 + (c & 3) * 4 + 4) << ((c >> 2) + 0); }
static int cls_of(SIZE_T n) { if (n <= 256) return n ? (int)((n - 1) / 16) : 0; for (int c = 16; c < 56; c++) if (csize(c) >= n) return c; return 99; }
void *xmalloc(SIZE_T n) {
    int c = cls_of(n);
    if (n > 200000 || c == 99) {
        if (n + HDR < n) return 0;
        SIZE_T t = (n + HDR + PAGE - 1) & ~(SIZE_T)(PAGE - 1);
        u8 *p = pages(t, 3); if (!p) return 0;
        Blk *b = (Blk *)p; b->size = n; b->cls = 1000; b->magic = 0x05B10C;
        return p + HDR;
    }
    lock(&heap_l);
    void *p = freel[c];
    if (p) freel[c] = *(void **)p;
    else {
        SIZE_T t = (csize(c) + HDR + 15) & ~(SIZE_T)15;
        if ((SIZE_T)(arena_end - arena) < t) {
            arena = pages(4 << 20, 3);
            if (!arena) { arena_end = 0; unlock(&heap_l); return 0; }
            arena_end = arena + (4 << 20);
        }
        p = arena + HDR; arena += t;
    }
    unlock(&heap_l);
    Blk *b = (Blk *)((u8 *)p - HDR); b->size = n; b->cls = c; b->magic = 0x05B10C;
    return p;
}
void xfree(void *p) {
    if (!p) return;
    Blk *b = (Blk *)((u8 *)p - HDR);
    if (((uintptr_t)p & 15) || b->magic != 0x05B10C) { LOG("[osu] rilascio di memoria non valida %p", p); osu_pila(&p); return; }
    b->magic = 0;
    if (b->cls == 1000) { sys2(S_MUNMAP, P(b), (b->size + HDR + PAGE - 1) & ~(SIZE_T)(PAGE - 1)); return; }
    lock(&heap_l); *(void **)p = freel[b->cls]; freel[b->cls] = p; unlock(&heap_l);
}
SIZE_T xsize(void *p) { return p ? ((Blk *)((u8 *)p - HDR))->size : 0; }
void *xalloc(SIZE_T n) { void *p = xmalloc(n); if (p) memset(p, 0, n); return p; }
void *xrealloc(void *p, SIZE_T n) {
    if (!p) return xmalloc(n);
    Blk *b = (Blk *)((u8 *)p - HDR);
    if (b->cls != 1000 && n <= csize(b->cls)) { b->size = n; return p; }
    if (b->cls == 1000 && n > 200000 && ((b->size + HDR + PAGE - 1) / PAGE) == ((n + HDR + PAGE - 1) / PAGE)) { b->size = n; return p; }
    void *q = xmalloc(n); if (!q) return 0;
    memcpy(q, p, b->size < n ? b->size : n); xfree(p); return q;
}

HANDLE WINAPI GetProcessHeap(void) { return *(HANDLE *)(peb() + (RVA64 ? 0x30 : 0x18)); }
HANDLE WINAPI HeapCreate(DWORD f, SIZE_T a, SIZE_T b) { return xalloc(16); }
BOOL WINAPI HeapDestroy(HANDLE h) { return TRUE; }
LPVOID WINAPI HeapAlloc(HANDLE h, DWORD f, SIZE_T n) { void *p = f & HEAP_ZERO_MEMORY ? xalloc(n) : xmalloc(n); if (!p) SetLastError(ERROR_NOT_ENOUGH_MEMORY); return p; }
LPVOID WINAPI HeapReAlloc(HANDLE h, DWORD f, LPVOID p, SIZE_T n) {
    SIZE_T o = xsize(p);
    if (f & HEAP_REALLOC_IN_PLACE_ONLY) { Blk *b = (Blk *)((u8 *)p - HDR); if (b->cls == 1000 || n > csize(b->cls)) return 0; b->size = n; }
    else p = xrealloc(p, n);
    if (p && n > o && f & HEAP_ZERO_MEMORY) memset((u8 *)p + o, 0, n - o);
    return p;
}
BOOL WINAPI HeapFree(HANDLE h, DWORD f, LPVOID p) { xfree(p); return TRUE; }
SIZE_T WINAPI HeapSize(HANDLE h, DWORD f, LPCVOID p) { return xsize((void *)p); }
BOOL WINAPI HeapValidate(HANDLE h, DWORD f, LPCVOID p) { return TRUE; }
SIZE_T WINAPI HeapCompact(HANDLE h, DWORD f) { return 1 << 20; }
BOOL WINAPI HeapSetInformation(HANDLE h, HEAP_INFORMATION_CLASS c, PVOID p, SIZE_T n) { return TRUE; }
BOOL WINAPI HeapLock(HANDLE h) { return TRUE; }
BOOL WINAPI HeapUnlock(HANDLE h) { return TRUE; }
BOOL WINAPI HeapWalk(HANDLE h, LPPROCESS_HEAP_ENTRY e) { FAIL(ERROR_NO_MORE_ITEMS, FALSE); }
// GlobalAlloc: anche i blocchi "spostabili" stanno fermi, quindi la maniglia e' il puntatore.
HGLOBAL WINAPI GlobalAlloc(UINT f, SIZE_T n) { return f & GMEM_ZEROINIT ? xalloc(n) : xmalloc(n); }
HGLOBAL WINAPI GlobalReAlloc(HGLOBAL h, SIZE_T n, UINT f) { if (f & GMEM_MODIFY) return h; return HeapReAlloc(0, f & GMEM_ZEROINIT ? HEAP_ZERO_MEMORY : 0, h, n); }
LPVOID WINAPI GlobalLock(HGLOBAL h) { return h; }
BOOL WINAPI GlobalUnlock(HGLOBAL h) { SetLastError(0); return FALSE; }
HGLOBAL WINAPI GlobalFree(HGLOBAL h) { xfree(h); return 0; }
SIZE_T WINAPI GlobalSize(HGLOBAL h) { return xsize(h); }
UINT WINAPI GlobalFlags(HGLOBAL h) { return 0; }
HGLOBAL WINAPI GlobalHandle(LPCVOID p) { return (HGLOBAL)p; }
HLOCAL WINAPI LocalAlloc(UINT f, SIZE_T n) { return GlobalAlloc(f, n); }
HLOCAL WINAPI LocalReAlloc(HLOCAL h, SIZE_T n, UINT f) { return GlobalReAlloc(h, n, f); }
LPVOID WINAPI LocalLock(HLOCAL h) { return h; }
BOOL WINAPI LocalUnlock(HLOCAL h) { SetLastError(0); return FALSE; }
HLOCAL WINAPI LocalFree(HLOCAL h) { xfree(h); return 0; }
SIZE_T WINAPI LocalSize(HLOCAL h) { return xsize(h); }
HLOCAL WINAPI LocalHandle(LPCVOID p) { return (HLOCAL)p; }
UINT WINAPI LocalFlags(HLOCAL h) { return 0; }

typedef struct VReg { struct VReg *next; u8 *base; SIZE_T size; DWORD prot; u8 *state; } VReg; // stato per pagina: 0 riservata, altrimenti protezione
static VReg *vregs; static Lock vl;
static int kprot(DWORD p) { p &= 0xFF; return p == PAGE_NOACCESS ? 0 : p == PAGE_READONLY ? 1 : p == PAGE_READWRITE || p == PAGE_WRITECOPY ? 3 : p == PAGE_EXECUTE ? 5 : p == PAGE_EXECUTE_READ ? 5 : 7; }
static VReg *vfind(void *a) { for (VReg *r = vregs; r; r = r->next) if ((u8 *)a >= r->base && (u8 *)a < r->base + r->size) return r; return 0; }
LPVOID WINAPI VirtualAlloc(LPVOID a, SIZE_T n, DWORD t, DWORD pr) {
    if (!n) FAIL(ERROR_INVALID_PARAMETER, 0);
    if (!(t & (MEM_COMMIT | MEM_RESERVE))) return a;
    lock(&vl);
    VReg *r = a ? vfind(a) : 0;
    if (r && !(t & MEM_RESERVE)) {
        u8 *s = (u8 *)((uintptr_t)a & ~(uintptr_t)(PAGE - 1)), *e = (u8 *)(((uintptr_t)a + n + PAGE - 1) & ~(uintptr_t)(PAGE - 1));
        if (e > r->base + r->size) { unlock(&vl); FAIL(ERROR_INVALID_ADDRESS, 0); }
        sys3(S_MPROTECT, P(s), e - s, kprot(pr));
        for (u8 *p = s; p < e; p += PAGE) r->state[(p - r->base) / PAGE] = (u8)pr;
        unlock(&vl); return s;
    }
    if (r || (a && !(t & MEM_RESERVE))) { unlock(&vl); FAIL(ERROR_INVALID_ADDRESS, 0); }
    n = (n + ((uintptr_t)a & 0xFFFF) + PAGE - 1) & ~(SIZE_T)(PAGE - 1);
    int kp = t & MEM_COMMIT ? kprot(pr) : 0;
    u8 *b;
    if (a) {
        i64 k = sc(S_MMAP, (uintptr_t)a & ~(uintptr_t)0xFFFF, n, kp, 0x100022, ~0ull, 0);
        if (k < 0 && k > -4096) { unlock(&vl); FAIL(ERROR_INVALID_ADDRESS, 0); }
        b = (u8 *)(uintptr_t)k;
    } else { // allineato a 64 KiB come su Windows
        u8 *raw = pages(n + 0x10000, 0); if (!raw) { unlock(&vl); FAIL(ERROR_NOT_ENOUGH_MEMORY, 0); }
        b = (u8 *)(((uintptr_t)raw + 0xFFFF) & ~(uintptr_t)0xFFFF);
        if (b > raw) sys2(S_MUNMAP, P(raw), b - raw);
        if (raw + 0x10000 > b) sys2(S_MUNMAP, P(b + n), raw + 0x10000 - b);
        if (kp) sys3(S_MPROTECT, P(b), n, kp);
    }
    r = xalloc(sizeof *r); r->base = b; r->size = n; r->prot = pr; r->state = xalloc(n / PAGE);
    if (t & MEM_COMMIT) memset(r->state, (u8)pr, n / PAGE);
    r->next = vregs; vregs = r;
    unlock(&vl); return b;
}
BOOL WINAPI VirtualFree(LPVOID a, SIZE_T n, DWORD t) {
    lock(&vl); VReg *r = vfind(a);
    if (!r) { unlock(&vl); FAIL(ERROR_INVALID_ADDRESS, FALSE); }
    if (t & MEM_RELEASE) {
        sys2(S_MUNMAP, P(r->base), r->size);
        for (VReg **q = &vregs; *q; q = &(*q)->next) if (*q == r) { *q = r->next; break; }
        xfree(r->state); xfree(r);
    } else {
        u8 *s = (u8 *)((uintptr_t)a & ~(uintptr_t)(PAGE - 1)); if (!n) n = r->size - (s - r->base);
        n = (n + PAGE - 1) & ~(SIZE_T)(PAGE - 1);
        sc(S_MMAP, P(s), n, 0, 0x32, ~0ull, 0);
        memset(r->state + (s - r->base) / PAGE, 0, n / PAGE);
    }
    unlock(&vl); return TRUE;
}
LPVOID WINAPI VirtualAllocEx(HANDLE h, LPVOID a, SIZE_T n, DWORD t, DWORD p) { return h == GetCurrentProcess() ? VirtualAlloc(a, n, t, p) : 0; }
BOOL WINAPI VirtualFreeEx(HANDLE h, LPVOID a, SIZE_T n, DWORD t) { return h == GetCurrentProcess() ? VirtualFree(a, n, t) : 0; }
BOOL WINAPI VirtualProtect(LPVOID a, SIZE_T n, DWORD p, PDWORD old) {
    u8 *s = (u8 *)((uintptr_t)a & ~(uintptr_t)(PAGE - 1)), *e = (u8 *)(((uintptr_t)a + n + PAGE - 1) & ~(uintptr_t)(PAGE - 1));
    MEMORY_BASIC_INFORMATION mi; VirtualQuery(a, &mi, sizeof mi); if (old) *old = mi.Protect > 1 || mi.State == MEM_RESERVE ? mi.Protect : PAGE_EXECUTE_READWRITE;
    i64 r = sys3(S_MPROTECT, P(s), e - s, kprot(p)); if (r < 0) FAIL(ERROR_INVALID_ADDRESS, FALSE);
    lock(&vl); VReg *v = vfind(a); if (v) for (u8 *q = s; q < e && q < v->base + v->size; q += PAGE) v->state[(q - v->base) / PAGE] = (u8)p; unlock(&vl);
    return TRUE;
}
BOOL WINAPI VirtualProtectEx(HANDLE h, LPVOID a, SIZE_T n, DWORD p, PDWORD o) { return VirtualProtect(a, n, p, o); }
static BOOL readable(const void *a, UINT_PTR n);
SIZE_T WINAPI VirtualQuery(LPCVOID a, PMEMORY_BASIC_INFORMATION m, SIZE_T n) {
    memset(m, 0, sizeof *m); u8 *pg = (u8 *)((uintptr_t)a & ~(uintptr_t)(PAGE - 1)); m->BaseAddress = pg; m->RegionSize = PAGE;
    lock(&vl); VReg *r = vfind((void *)a);
    if (r) {
        SIZE_T i = (pg - r->base) / PAGE, k = i; while (k < r->size / PAGE && r->state[k] == r->state[i]) k++;
        m->AllocationBase = r->base; m->AllocationProtect = r->prot; m->RegionSize = (k - i) * PAGE; m->State = r->state[i] ? MEM_COMMIT : MEM_RESERVE; m->Protect = r->state[i]; m->Type = MEM_PRIVATE;
        unlock(&vl); return sizeof *m;
    }
    unlock(&vl);
    Mod *mo = mod_of((void *)a);
    if (mo) {
        m->AllocationBase = mo->base; m->AllocationProtect = PAGE_EXECUTE_WRITECOPY; m->State = MEM_COMMIT; m->Type = MEM_IMAGE; m->Protect = PAGE_READONLY;
        IMAGE_NT_HEADERS *h = nth(mo->base); IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(h); u32 rva = (u32)(pg - mo->base);
        m->RegionSize = PAGE;
        for (int i = 0; i < h->FileHeader.NumberOfSections; i++) if (rva >= s[i].VirtualAddress && rva < s[i].VirtualAddress + ((s[i].Misc.VirtualSize + 4095) & ~4095u)) {
            u32 c = s[i].Characteristics; m->Protect = c & IMAGE_SCN_MEM_EXECUTE ? (c & IMAGE_SCN_MEM_WRITE ? PAGE_EXECUTE_READWRITE : PAGE_EXECUTE_READ) : c & IMAGE_SCN_MEM_WRITE ? PAGE_READWRITE : PAGE_READONLY;
            m->RegionSize = ((s[i].Misc.VirtualSize + 4095) & ~4095u) - (rva - s[i].VirtualAddress);
        }
        return sizeof *m;
    }
    u8 *lim = *(u8 **)(teb() + (RVA64 ? 0x10 : 8)), *top = *(u8 **)(teb() + (RVA64 ? 8 : 4));
    if ((u8 *)a >= lim && (u8 *)a < top) { m->AllocationBase = lim; m->State = MEM_COMMIT; m->Protect = PAGE_READWRITE; m->Type = MEM_PRIVATE; m->RegionSize = top - pg; m->AllocationProtect = PAGE_READWRITE; }
    // La memoria di malloc e HeapAlloc non passa da VirtualAlloc: se si legge, e' in uso.
    else if (readable(a, 1)) { m->AllocationBase = (void *)((uintptr_t)a & ~(uintptr_t)0xFFFF); m->State = MEM_COMMIT; m->Protect = m->AllocationProtect = PAGE_READWRITE; m->Type = MEM_PRIVATE; }
    else { m->State = MEM_FREE; m->Protect = PAGE_NOACCESS; m->RegionSize = 0x10000; }
    return sizeof *m;
}
SIZE_T WINAPI VirtualQueryEx(HANDLE h, LPCVOID a, PMEMORY_BASIC_INFORMATION m, SIZE_T n) { return VirtualQuery(a, m, n); }
BOOL WINAPI VirtualLock(LPVOID a, SIZE_T n) { return TRUE; }
BOOL WINAPI VirtualUnlock(LPVOID a, SIZE_T n) { return TRUE; }
BOOL WINAPI FlushInstructionCache(HANDLE h, LPCVOID a, SIZE_T n) { return TRUE; }
static BOOL readable(const void *a, UINT_PTR n) { // il kernel controlla l'indirizzo al posto nostro
    int p[2]; if (!a) return FALSE; if (!n) return TRUE;
    if (sys2(S_PIPE2, P(p), 0x800) < 0) return TRUE;
    BOOL ok = sys3(S_WRITE, p[1], P(a), 1) == 1 && sys3(S_WRITE, p[1], P((u8 *)a + n - 1), 1) == 1;
    sys1(S_CLOSE, p[0]); sys1(S_CLOSE, p[1]); return ok;
}
BOOL WINAPI IsBadReadPtr(const void *a, UINT_PTR n) { return !readable(a, n); }
BOOL WINAPI IsBadWritePtr(LPVOID a, UINT_PTR n) { return !readable(a, n); }
BOOL WINAPI IsBadCodePtr(FARPROC a) { return !readable(a, 1); }
BOOL WINAPI IsBadStringPtrA(LPCSTR a, UINT_PTR n) { return !readable(a, 1); }
BOOL WINAPI IsBadStringPtrW(LPCWSTR a, UINT_PTR n) { return !readable(a, 1); }
BOOL WINAPI ReadProcessMemory(HANDLE h, LPCVOID a, LPVOID b, SIZE_T n, SIZE_T *r) { if (h != GetCurrentProcess() || !readable(a, n)) FAIL(ERROR_PARTIAL_COPY, FALSE); memcpy(b, a, n); if (r) *r = n; return TRUE; }
BOOL WINAPI WriteProcessMemory(HANDLE h, LPVOID a, LPCVOID b, SIZE_T n, SIZE_T *r) { if (h != GetCurrentProcess()) FAIL(ERROR_ACCESS_DENIED, FALSE); DWORD o; VirtualProtect(a, n, PAGE_EXECUTE_READWRITE, &o); memcpy(a, b, n); if (r) *r = n; return TRUE; }

// ---------------- TEB e PEB ----------------
#if ARM
u8 *teb(void) { u8 *t; asm("mov %0,x18" : "=r"(t)); return t; }
#elif RVA64
u8 *teb(void) { u8 *t; asm("mov %%gs:0x30,%0" : "=r"(t)); return t; }
#else
u8 *teb(void) { u8 *t; asm("mov %%fs:0x18,%0" : "=r"(t)); return t; }
#endif
u8 *peb(void) { return *(u8 **)(teb() + (RVA64 ? 0x60 : 0x30)); }
#define T_ERR (RVA64 ? 0x68 : 0x34)
#define T_TLSP (RVA64 ? 0x58 : 0x2C)
#define T_SLOTS (RVA64 ? 0x1480 : 0xE10)
#define T_TD 0x2000
Tdata *td(void) { return (Tdata *)(teb() + T_TD); }
#undef GetLastError
#undef SetLastError
DWORD WINAPI GetLastError(void) { return *(DWORD *)(teb() + T_ERR); }
void WINAPI SetLastError(DWORD e) { *(DWORD *)(teb() + T_ERR) = e; }
void WINAPI SetLastErrorEx(DWORD e, DWORD t) { SetLastError(e); }
void WINAPI RestoreLastError(DWORD e) { SetLastError(e); }
#undef GetCurrentThreadId
#undef GetCurrentProcessId
#undef GetCurrentProcess
#undef GetCurrentThread
DWORD WINAPI GetCurrentThreadId(void) { return *(DWORD *)(teb() + (RVA64 ? 0x48 : 0x24)); }
DWORD WINAPI GetCurrentProcessId(void) { return *(DWORD *)(teb() + (RVA64 ? 0x40 : 0x20)); }
HANDLE WINAPI GetCurrentProcess(void) { return (HANDLE)(LONG_PTR)-1; }
HANDLE WINAPI GetCurrentThread(void) { return (HANDLE)(LONG_PTR)-2; }

static u8 *g_peb;
void teb_vivo(u8 *t, int vivo);
static u8 *new_teb(u8 *lo, u8 *hi) {
    u8 *t = pages(0x4000, 3);
    *(void **)(t + (RVA64 ? 0x30 : 0x18)) = t;
    *(void **)(t + (RVA64 ? 8 : 4)) = hi; *(void **)(t + (RVA64 ? 0x10 : 8)) = lo;
    if (!RVA64) *(void **)t = (void *)-1;
    *(void **)(t + (RVA64 ? 0x60 : 0x30)) = g_peb;
    *(u64 *)(t + 0x3F00) = 1; teb_vivo(t, 1);
    return t;
}
static void set_teb(u8 *t) {
#if ARM
    asm volatile("mov x18,%0" : : "r"(t));
#elif RVA64
    sys2(S_ARCH_PRCTL, 0x1001, P(t));
#else
    static u32 posto = ~0u; // un filo nuovo eredita i posti di chi lo crea: si riusa sempre lo stesso
    u32 d[4] = { posto, (u32)(uintptr_t)t, 0xFFFFF, 0x51 }; u32 sel;
    if (sys1(S_SET_THREAD_AREA, P(d)) >= 0) posto = d[0], sel = d[0] * 8 + 3;
    else { // sul sistema di sviluppo: tabella LDT
        static volatile LONG n; d[0] = InterlockedIncrement(&n) - 1; sys3(S_MODIFY_LDT, 1, P(d), 16); sel = d[0] * 8 + 7;
    }
    asm("mov %w0,%%fs" : : "r"(sel));
#endif
    *(DWORD *)(t + (RVA64 ? 0x40 : 0x20)) = (DWORD)sys0(S_GETPID);
    *(DWORD *)(t + (RVA64 ? 0x48 : 0x24)) = (DWORD)sys0(S_GETTID);
    td()->rnd = 1;
}
static void teb_id(u8 *t) { *(ULONG_PTR *)(t + (RVA64 ? 0x40 : 0x20)) = GetCurrentProcessId(); *(ULONG_PTR *)(t + (RVA64 ? 0x48 : 0x24)) = GetCurrentThreadId(); } // chi sta girando, come lo leggono i programmi senza chiamarci

// ---------------- maniglie ----------------
static Obj **tab; static int ntab; static Lock hl;
volatile LONG g_seq;
Obj *onew(int type) { Obj *o = xalloc(sizeof *o); o->type = type; o->fd = -1; return o; }
HANDLE hnew(Obj *o) {
    lock(&hl); int i;
    for (i = 1; i < ntab && tab[i]; i++);
    if (i >= ntab) { int n = ntab ? ntab * 2 : 64; tab = xrealloc(tab, n * sizeof *tab); memset(tab + ntab, 0, (n - ntab) * sizeof *tab); if (!ntab) i = 1; ntab = n; }
    tab[i] = o; o->refs++; unlock(&hl);
    return (HANDLE)(ULONG_PTR)(i * 4);
}
static Obj self_thread_dummy;
Obj *hget(HANDLE h, int type) {
    if (h == GetCurrentThread()) { Obj *o = *(Obj **)(teb() + 0x3F08); return o; }
    ULONG_PTR i = (ULONG_PTR)h / 4; Obj *o = 0;
    lock(&hl); if (((ULONG_PTR)h & 3) == 0 && i && i < (ULONG_PTR)ntab) o = tab[i]; unlock(&hl);
    if (!o || (type && o->type != type)) { SetLastError(ERROR_INVALID_HANDLE); return 0; }
    return o;
}
// Un segno per ogni oggetto: con uno solo per tutti, ogni SetEvent svegliava tutti i thread del programma (in Acrobat migliaia di volte al secondo).
static u32 segno(Obj *o) { return o->sh ? ~0u : 1u << ((ULONG_PTR)o >> 4) % 31; }
void segnala(u32 chi) { InterlockedIncrement(&g_seq); sc(S_FUTEX, P(&g_seq), 0x8A, 0x7fffffff, 0, 0, chi); }
void signal_all(void) { segnala(~0u); }
// ---- oggetti con nome visti da più programmi
// Un programma ucciso resta "zombie" finche' chi l'ha avviato non lo raccoglie: per gli oggetti condivisi e' gia' morto.
static int vivo(u32 p) {
    if (!p || sys2(S_KILL, p, 0) == -3) return 0;
    char f[40], b[300]; sfA(f, 40, "/proc/%u/stat", p); i64 fd = sys2(S_OPEN, P(f), 0x80000), n; if (fd < 0) return 1; n = sys3(S_READ, fd, P(b), 299); sys1(S_CLOSE, fd); if (n <= 0) return 1;
    b[n] = 0; char *q = b; for (char *k = b; *k; k++) if (*k == ')') q = k; return !(q[0] == ')' && q[1] == ' ' && (q[2] == 'Z' || q[2] == 'X'));
}
static void sh_lock(Sh *s) { for (int i = 0; InterlockedCompareExchange(&s->lk, 1, 0); i++) { if (i > 2000) break; if (i < 50) sys0(S_YIELD); else Sleep(1); } } // chi muore a metà non blocca gli altri
static void sh_unlock(Sh *s) { InterlockedExchange(&s->lk, 0); }
static int sh_usato(Sh *s) { int k = 0; for (int i = 0; i < 48; i++) if (s->pid[i]) { if (vivo(s->pid[i])) k++; else s->pid[i] = 0; } return k; }
int sh_apri(Obj *o, const WCHAR *n, int crea) {
    static const char lett[] = "-fems--d"; char p[300]; char *u; const WCHAR *b = n; u32 me = (u32)sys0(S_GETPID);
    if (!wcsncmp(b, L"Local\\", 6)) b += 6; else if (!wcsncmp(b, L"Global\\", 7)) b += 7;
    int k = sfA(p, 64, "/dev/shm/osu-%u", (u32)sys0(102)); sys2(S_MKDIR, P(p), 0700); k += sfA(p + k, 16, "/%c", lett[o->type]);
    u = W2U(b); u32 h = 5381; for (char *c = u; *c; c++) { h = h * 33 + (u8)*c; if (k < 200) p[k++] = *c == '/' || (u8)*c < 32 ? '_' : *c; } sfA(p + k, 16, "-%x", h); xfree(u);
    for (int giro = 0; giro < 8; giro++) {
        i64 fd = sys3(S_OPEN, P(p), 2 | 0x80000 | 0x20000 | (crea ? 0x40 : 0), 0600); if (fd == -2) return 0; if (fd < 0) return -1;
        KStat st; sys2(S_FSTAT, fd, P(&st)); if (st.size < 4096) sys2(S_FTRUNCATE, fd, 4096);
        i64 m = sc(S_MMAP, 0, 4096, 3, 1 | (RVA64 ? 0 : 0x40), fd, 0); if (m < 0 && m > -4096) { sys1(S_CLOSE, fd); return -1; }
        Sh *s = (Sh *)(uintptr_t)m; sh_lock(s); sys2(S_FSTAT, fd, P(&st)); sys1(S_CLOSE, fd);
        if (!st.nlink) { sh_unlock(s); sys2(S_MUNMAP, m, 4096); continue; } // tolto da chi lo chiudeva adesso
        int c = sh_usato(s), i; if (!c && !crea) { sys1(S_UNLINK, P(p)); sh_unlock(s); sys2(S_MUNMAP, m, 4096); return 0; }
        if (!c) { s->owner = s->opid = 0; s->manual = o->manual; s->on = o->on; s->count = o->count; s->max = o->max; s->size = o->size; }
        for (i = 0; i < 48 && s->pid[i]; i++); if (i < 48) s->pid[i] = me;
        o->sh = s; o->shn = xmalloc(strlen(p) + 1); strcpy(o->shn, p); if (c) o->size = s->size;
        if (o->type == O_MAP) { char d[320]; sfA(d, 320, "%s.d", p); if (!c) sys1(S_UNLINK, P(d)); o->fd = (int)sys3(S_OPEN, P(d), 2 | 0x80000 | 0x20000 | (c ? 0 : 0x40), 0600); if (o->fd >= 0 && !c) sys2(S_FTRUNCATE, o->fd, o->size); }
        sh_unlock(s); return c ? 1 : 2;
    }
    return -1;
}
static void sh_chiudi(Obj *o) {
    Sh *s = o->sh; u32 me = (u32)sys0(S_GETPID); sh_lock(s); for (int i = 0; i < 48; i++) if (s->pid[i] == me) s->pid[i] = 0;
    if (!sh_usato(s)) { sys1(S_UNLINK, P(o->shn)); if (o->type == O_MAP) { char d[320]; sfA(d, 320, "%s.d", o->shn); sys1(S_UNLINK, P(d)); } }
    sh_unlock(s); sys2(S_MUNMAP, P(s), 4096); xfree(o->shn); o->sh = 0;
}
static void odrop(Obj *o) {
    if (InterlockedDecrement((LONG *)&o->refs) > 0) return;
    if (o->type == O_THREAD) return;
    if (o->tu) tubo_chiudi(o);
    if (o->fd >= 0) sys1(S_CLOSE, o->fd);
    if (o->sh) sh_chiudi(o);
    if (o->del && o->name) DeleteFileW(o->name);
    if (o->type == O_FIND || o->type == O_MAP || o->type == O_CARTELLA) xfree(o->data);
    if (o->name) xfree(o->name);
    o->type = O_FREE; xfree(o);
}
BOOL WINAPI CloseHandle(HANDLE h) {
    if (h == GetCurrentProcess() || h == GetCurrentThread()) return TRUE;
    ULONG_PTR i = (ULONG_PTR)h / 4; Obj *o = 0;
    lock(&hl); if (i && i < (ULONG_PTR)ntab) { o = tab[i]; tab[i] = 0; } unlock(&hl);
    if (!o) FAIL(ERROR_INVALID_HANDLE, FALSE);
    odrop(o); return TRUE;
}
// ---------------- maniglie da un programma Windows a un altro ----------------
// Chi cede descrive l'oggetto (Porta), chi riceve lo ricostruisce: i file e la memoria condivisa si riaprono da /proc/<pid>/fd/<n>,
// eventi, mutex e semafori diventano oggetti con stato condiviso (come quelli con nome), i processi viaggiano col loro numero.
typedef struct { u64 size; u32 tipo, pid; i32 fd; u32 prot, id, flags, append, manual; WCHAR nome[64]; } Porta;
int osu_fuori_porta(int op, u32 pid, HANDLE h, Porta *d, u64 *r);
int osu_esporta(HANDLE h, Porta *d) {
    static LONG conta; u32 me = (u32)sys0(S_GETPID); memset(d, 0, sizeof *d); d->pid = me; d->fd = -1;
    if (h == GetCurrentProcess()) { d->tipo = O_PROC; d->id = me; return 1; }
    Obj *o = hget(h, 0); if (!o) return 0; d->tipo = o->type; d->size = o->size; d->prot = o->prot; d->flags = o->flags; d->append = o->append; d->manual = o->manual; d->id = o->id;
    switch (o->type) {
    case O_FILE: case O_MAP: if (o->fd < 0) return 0; d->fd = o->fd; return 1;
    case O_EVENT: case O_MUTEX: case O_SEM:
        if (o->name && o->sh) { lstrcpynW(d->nome, o->name, 64); if (lstrlenW(o->name) < 64) return 1; }
        if (!o->sh) { WCHAR n[64]; sfW(n, 64, L"osu-senza-nome-%u-%u", me, (u32)InterlockedIncrement(&conta)); u32 pr = o->owner; if (sh_apri(o, n, 1) <= 0) return 0; if (o->type == O_MUTEX && pr) { o->sh->owner = pr; o->sh->opid = me; } o->name = wdup(n); }
        if (!o->name) return 0; lstrcpynW(d->nome, o->name, 64); return 1;
    case O_PROC: case O_TOKEN: return 1;
    default: return 0;
    }
}
HANDLE osu_importa(const Porta *d) {
    Obj *o = onew(d->tipo); o->size = d->size; o->prot = d->prot; o->append = d->append; o->manual = d->manual; o->id = d->id;
    switch (d->tipo) {
    case O_FILE: case O_MAP: { char p[48]; sfA(p, 48, "/proc/%u/fd/%d", d->pid, d->fd); i64 f = sys3(S_OPEN, P(p), 2 | 0x80000, 0); if (f < 0) f = sys3(S_OPEN, P(p), 0x80000, 0); if (f < 0) { xfree(o); return 0; } o->fd = (int)f; break; }
    case O_EVENT: case O_MUTEX: case O_SEM: { WCHAR n[64]; memcpy(n, d->nome, sizeof n); n[63] = 0; if (sh_apri(o, n, 0) <= 0) { xfree(o); return 0; } o->name = wdup(n); break; }
    case O_PROC: case O_TOKEN: break;
    default: xfree(o); return 0;
    }
    return hnew(o);
}
static u32 proc_di(HANDLE p, u32 me) { if (p == GetCurrentProcess()) return me; Obj *o = hget(p, O_PROC); return o ? o->id : 0; }
BOOL WINAPI DuplicateHandle(HANDLE sp, HANDLE s, HANDLE tp, LPHANDLE t, DWORD a, BOOL inh, DWORD op) {
    { u32 me = (u32)sys0(S_GETPID), da = proc_di(sp, me), verso = proc_di(tp, me); Porta d; u64 r = 0;
      if (da == me && verso && verso != me && osu_esporta(s, &d) && osu_fuori_porta(4, verso, 0, &d, &r)) { if (t) *t = (HANDLE)(uintptr_t)r; if (op & DUPLICATE_CLOSE_SOURCE && s != GetCurrentProcess()) CloseHandle(s); return TRUE; }
      if (da && da != me && verso == me && osu_fuori_porta(5, da, s, &d, &r)) { HANDLE n = osu_importa(&d); if (!n) FAIL(ERROR_INVALID_HANDLE, FALSE); if (t) *t = n; return TRUE; } }
    if (s == GetCurrentProcess()) { *t = s; return TRUE; }
    Obj *o = hget(s, 0); if (!o) return FALSE;
    HANDLE n = hnew(o); if (t) *t = n; if (op & DUPLICATE_CLOSE_SOURCE) CloseHandle(s); return TRUE;
}
BOOL WINAPI SetHandleInformation(HANDLE h, DWORD m, DWORD f) { Obj *o = hget(h, 0); if (o) o->flags = (o->flags & ~m) | (f & m); return TRUE; }
BOOL WINAPI GetHandleInformation(HANDLE h, LPDWORD f) { Obj *o = hget(h, 0); if (!o) return FALSE; *f = o->flags; return TRUE; }

static Obj *named(int type, const WCHAR *n) {
    if (!n) return 0;
    lock(&hl); Obj *r = 0;
    for (int i = 1; i < ntab; i++) if (tab[i] && tab[i]->type == type && tab[i]->name && !wcscmp(tab[i]->name, n)) { r = tab[i]; break; }
    unlock(&hl); return r;
}
static HANDLE mk(int type, const WCHAR *n, int manual, int on, int count, int max) {
    if (n && !*n) n = 0;
    Obj *o = named(type, n); SetLastError(o ? ERROR_ALREADY_EXISTS : 0);
    if (!o) { o = onew(type); o->name = n ? wdup(n) : 0; o->manual = manual; o->on = on; o->count = count; o->max = max;
        if (n && type != O_TIMER && sh_apri(o, n, 1) == 1) { HANDLE h = hnew(o); SetLastError(ERROR_ALREADY_EXISTS); return h; } }
    return hnew(o);
}
HANDLE WINAPI CreateEventW(LPSECURITY_ATTRIBUTES s, BOOL m, BOOL i, LPCWSTR n) { return mk(O_EVENT, n, m, i, 0, 0); }
HANDLE WINAPI CreateEventA(LPSECURITY_ATTRIBUTES s, BOOL m, BOOL i, LPCSTR n) { WCHAR *w = n ? A2W(n) : 0; HANDLE h = CreateEventW(s, m, i, w); xfree(w); return h; }
HANDLE WINAPI CreateEventExW(LPSECURITY_ATTRIBUTES s, LPCWSTR n, DWORD f, DWORD a) { return mk(O_EVENT, n, f & 1, !!(f & 2), 0, 0); }
HANDLE WINAPI CreateMutexW(LPSECURITY_ATTRIBUTES s, BOOL own, LPCWSTR n) {
    HANDLE h = mk(O_MUTEX, n, 0, 0, 0, 0); if (own && GetLastError() != ERROR_ALREADY_EXISTS) { obj_try(hget(h, 0), GetCurrentThreadId()); SetLastError(0); } return h;
}
HANDLE WINAPI CreateMutexA(LPSECURITY_ATTRIBUTES s, BOOL own, LPCSTR n) { WCHAR *w = n ? A2W(n) : 0; HANDLE h = CreateMutexW(s, own, w); DWORD e = GetLastError(); xfree(w); SetLastError(e); return h; }
HANDLE WINAPI CreateMutexExW(LPSECURITY_ATTRIBUTES s, LPCWSTR n, DWORD f, DWORD a) { return CreateMutexW(s, f & 1, n); }
HANDLE WINAPI CreateSemaphoreW(LPSECURITY_ATTRIBUTES s, LONG i, LONG m, LPCWSTR n) { return mk(O_SEM, n, 0, 0, i, m); }
HANDLE WINAPI CreateSemaphoreA(LPSECURITY_ATTRIBUTES s, LONG i, LONG m, LPCSTR n) { WCHAR *w = n ? A2W(n) : 0; HANDLE h = CreateSemaphoreW(s, i, m, w); xfree(w); return h; }
HANDLE WINAPI CreateSemaphoreExW(LPSECURITY_ATTRIBUTES s, LONG i, LONG m, LPCWSTR n, DWORD f, DWORD a) { return CreateSemaphoreW(s, i, m, n); }
static HANDLE opn(int t, const WCHAR *n) { Obj *o = named(t, n); if (!o && n) { o = onew(t); o->name = wdup(n); if (sh_apri(o, n, 0) <= 0) { xfree(o->name); xfree(o); o = 0; } } if (!o) FAIL(ERROR_FILE_NOT_FOUND, 0); return hnew(o); }
HANDLE WINAPI OpenEventW(DWORD a, BOOL i, LPCWSTR n) { return opn(O_EVENT, n); }
HANDLE WINAPI OpenMutexW(DWORD a, BOOL i, LPCWSTR n) { return opn(O_MUTEX, n); }
HANDLE WINAPI OpenSemaphoreW(DWORD a, BOOL i, LPCWSTR n) { return opn(O_SEM, n); }
HANDLE WINAPI OpenEventA(DWORD a, BOOL i, LPCSTR n) { WCHAR *w = A2W(n); HANDLE h = opn(O_EVENT, w); xfree(w); return h; }
HANDLE WINAPI OpenMutexA(DWORD a, BOOL i, LPCSTR n) { WCHAR *w = A2W(n); HANDLE h = opn(O_MUTEX, w); xfree(w); return h; }
BOOL WINAPI SetEvent(HANDLE h) { Obj *o = hget(h, O_EVENT); if (!o) return FALSE; if (o->sh) o->sh->on = 1; else o->on = 1; segnala(segno(o)); return TRUE; }
BOOL WINAPI ResetEvent(HANDLE h) { Obj *o = hget(h, O_EVENT); if (!o) return FALSE; if (o->sh) o->sh->on = 0; else o->on = 0; return TRUE; }
BOOL WINAPI PulseEvent(HANDLE h) { SetEvent(h); Sleep(6); return ResetEvent(h); }
BOOL WINAPI ReleaseMutex(HANDLE h) { Obj *o = hget(h, O_MUTEX); if (!o) return FALSE; if (o->sh) { Sh *s = o->sh; if (s->owner != GetCurrentThreadId()) FAIL(ERROR_NOT_OWNER, FALSE); if (--s->count == 0) { s->owner = 0; segnala(segno(o)); } return TRUE; } if (o->owner != GetCurrentThreadId()) FAIL(ERROR_NOT_OWNER, FALSE); if (--o->count == 0) { o->owner = 0; segnala(segno(o)); } return TRUE; }
BOOL WINAPI ReleaseSemaphore(HANDLE h, LONG n, LPLONG p) { Obj *o = hget(h, O_SEM); if (!o) return FALSE; if (o->sh) { Sh *s = o->sh; sh_lock(s); int c = s->count, ok = n > 0 && n <= s->max - c; if (ok) s->count = c + n; sh_unlock(s); if (!ok) FAIL(ERROR_TOO_MANY_POSTS, FALSE); if (p) *p = c; segnala(segno(o)); return TRUE; } if (p) *p = o->count; if (o->count + n > o->max) FAIL(ERROR_TOO_MANY_POSTS, FALSE); InterlockedExchangeAdd((LONG *)&o->count, n); segnala(segno(o)); return TRUE; }
HANDLE WINAPI CreateWaitableTimerW(LPSECURITY_ATTRIBUTES s, BOOL m, LPCWSTR n) { return mk(O_TIMER, n, m, 0, 0, 0); }
HANDLE WINAPI CreateWaitableTimerA(LPSECURITY_ATTRIBUTES s, BOOL m, LPCSTR n) { return mk(O_TIMER, 0, m, 0, 0, 0); }
HANDLE WINAPI CreateWaitableTimerExW(LPSECURITY_ATTRIBUTES s, LPCWSTR n, DWORD f, DWORD a) { return mk(O_TIMER, n, f & 1, 0, 0, 0); }
BOOL WINAPI SetWaitableTimer(HANDLE h, const LARGE_INTEGER *d, LONG per, PTIMERAPCROUTINE r, LPVOID a, BOOL b) {
    Obj *o = hget(h, O_TIMER); if (!o) return FALSE; i64 t = d->QuadPart; o->on = 0; o->count = per;
    o->size = t < 0 ? now_ns() + (u64)-t * 100 : now_ns() + ((u64)t > real_100ns() ? ((u64)t - real_100ns()) * 100 : 0); signal_all(); return TRUE;
}
BOOL WINAPI CancelWaitableTimer(HANDLE h) { Obj *o = hget(h, O_TIMER); if (o) o->size = 0; return !!o; }

int osu_vivo(u32 p) { return vivo(p); }
static void proc_poll(Obj *o) {
    int st; if (o->done) return;
    i64 r = sys4(S_WAIT4, o->id, P(&st), 1, 0);
    if (r == -10 && vivo(o->id)) return;   // non e' figlio nostro (aperto con OpenProcess): finche' vive non e' finito
    if (r == (i64)o->id || r == -10) { o->code = r > 0 ? (st & 0x7F ? 0xC0000005 : st >> 8 & 0xFF) : 0; o->done = 1; }
}
int obj_ready(Obj *o, u32 tid) {
    if (o->sh) { Sh *s = o->sh; return o->type == O_EVENT ? s->on : o->type == O_SEM ? s->count > 0 : o->type == O_MUTEX ? !s->owner || s->owner == tid || !vivo(s->opid) : 1; }
    switch (o->type) {
    case O_EVENT: return o->on;
    case O_MUTEX: return !o->owner || o->owner == tid;
    case O_SEM: return o->count > 0;
    case O_CARTELLA: return cartella_cambiata(o);
    case O_THREAD: return o->done;
    case O_PROC: proc_poll(o); return o->done;
    case O_TIMER: if (o->size && now_ns() >= o->size) { o->on = 1; o->size = o->count ? now_ns() + o->count * 1000000ull : 0; } return o->on;
    case O_FILE: { KPoll p = { o->fd, 1, 0 }; return sys3(S_POLL, P(&p), 1, 0) > 0; }
    default: return 1;
    }
}
int obj_try(Obj *o, u32 tid) {
    if (!obj_ready(o, tid)) return 0;
    if (o->sh) {
        Sh *s = o->sh; sh_lock(s); int ok = obj_ready(o, tid);
        if (ok && o->type == O_EVENT && !s->manual) s->on = 0;
        if (ok && o->type == O_SEM) s->count--;
        if (ok && o->type == O_MUTEX) { if (s->owner != tid) s->count = 0; s->owner = tid; s->opid = (u32)sys0(S_GETPID); s->count++; }
        sh_unlock(s); return ok;
    }
    if (o->type == O_EVENT || o->type == O_TIMER) { if (!o->manual) o->on = 0; }
    else if (o->type == O_MUTEX) { o->owner = tid; o->count++; }
    else if (o->type == O_SEM) InterlockedDecrement((LONG *)&o->count);
    return 1;
}
static Lock wl;
// In Windows un'attesa finisce al primo battito dell'orologio (15,6 ms) dopo la scadenza; timeBeginPeriod lo rende piu' fitto.
// Con lo stesso battito per tutti, i thread che aspettano "5 ms" si svegliano insieme e tre volte di meno.
int g_per; u64 scatto(u64 f) { u64 b = g_per ? g_per * 1000000ull : 15625000; return f == ~0ull ? f : (f + b - 1) / b * b; }
void gui_flush(void);
// ---------------- chiamate accodate a un thread (APC) ----------------
// Partono solo quando il thread aspetta in modo "avvisabile" (SleepEx, WaitFor...Ex, MsgWaitForMultipleObjectsEx con MWMO_ALERTABLE).
// Le usano ReadFileEx e WriteFileEx per dire che un'operazione e' finita (Qt sui canali con nome).
typedef struct Apc { struct Apc *next; u32 tid; int tipo; void *f; ULONG_PTR d; DWORD err, n; LPOVERLAPPED ov; } Apc;
typedef struct Exo { struct Exo *next; LPOVERLAPPED ov; void *f; u32 tid; int avvio, fatto; DWORD err, n; } Exo;
static Apc *g_apc; static Exo *g_exo; static Lock apl;
static void apc_metti(u32 tid, int tipo, void *f, ULONG_PTR d, DWORD err, DWORD n, LPOVERLAPPED ov) {   // con apl preso
    Apc *a = xalloc(sizeof *a); a->tid = tid; a->tipo = tipo; a->f = f; a->d = d; a->err = err; a->n = n; a->ov = ov; Apc **l = &g_apc; while (*l) l = &(*l)->next; *l = a;
}
int apc_esegui(void) {
    if (!g_apc) return 0; u32 io = GetCurrentThreadId(); int k = 0;
    for (;;) { Apc *a = 0; lock(&apl); for (Apc **l = &g_apc; *l; l = &(*l)->next) if ((*l)->tid == io) { a = *l; *l = a->next; break; } unlock(&apl); if (!a) break;
        if (a->tipo) ((LPOVERLAPPED_COMPLETION_ROUTINE)a->f)(a->err, a->n, a->ov); else ((PAPCFUNC)a->f)(a->d); xfree(a); k++; }
    return k;
}
DWORD WINAPI QueueUserAPC(PAPCFUNC f, HANDLE h, ULONG_PTR d) {
    u32 tid = h == GetCurrentThread() ? GetCurrentThreadId() : GetThreadId(h); if (!tid || !f) FAIL(ERROR_INVALID_HANDLE, 0);
    lock(&apl); apc_metti(tid, 0, f, d, 0, 0, 0); unlock(&apl); segnala(~0u); return 1;
}
// Un'operazione con funzione di fine: chi la completa (ov_fine) chiama ex_fine, che accoda la funzione al thread che l'ha chiesta.
int ex_fine(LPOVERLAPPED ov, DWORD n, DWORD err) {
    if (!g_exo) return 0; lock(&apl); for (Exo **l = &g_exo; *l; l = &(*l)->next) if ((*l)->ov == ov) { Exo *e = *l;
        if (e->avvio) { e->fatto = 1; e->err = err; e->n = n; unlock(&apl); return 1; }
        *l = e->next; apc_metti(e->tid, 1, e->f, 0, err, n, ov); xfree(e); unlock(&apl); segnala(~0u); return 1; }
    unlock(&apl); return 0;
}
BOOL osu_ex(int scrivi, HANDLE h, void *b, DWORD n, LPOVERLAPPED ov, void *fine) {
    if (!ov || !fine) FAIL(ERROR_INVALID_PARAMETER, FALSE); Exo *e = xalloc(sizeof *e); e->ov = ov; e->f = fine; e->tid = GetCurrentThreadId(); e->avvio = 1; HANDLE ev = ov->hEvent; ov->hEvent = 0;   // hEvent qui e' un dato del programma, non un evento
    lock(&apl); e->next = g_exo; g_exo = e; unlock(&apl);
    DWORD g = 0; BOOL r = scrivi ? WriteFile(h, b, n, &g, ov) : ReadFile(h, b, n, &g, ov); DWORD le = r ? 0 : GetLastError(); ov->hEvent = ev;
    lock(&apl); int subito = e->fatto || r, in_corso = !r && le == ERROR_IO_PENDING && !e->fatto; DWORD err = e->fatto ? e->err : 0, fatti = e->fatto ? e->n : g;
    if (in_corso) { e->avvio = 0; unlock(&apl); return TRUE; }
    for (Exo **l = &g_exo; *l; l = &(*l)->next) if (*l == e) { *l = e->next; break; }
    if (subito && (!err || err == ERROR_MORE_DATA)) { apc_metti(e->tid, 1, fine, 0, err, fatti, ov); unlock(&apl); xfree(e); segnala(~0u); return TRUE; }
    unlock(&apl); xfree(e); SetLastError(err ? err : le); return FALSE;
}
DWORD WINAPI WaitForMultipleObjectsEx(DWORD n, const HANDLE *h, BOOL all, DWORD ms, BOOL al) {
    Obj *o[MAXIMUM_WAIT_OBJECTS]; int slow = 0; u32 chi = 0; u32 tid = GetCurrentThreadId();
    if (!n || n > MAXIMUM_WAIT_OBJECTS) FAIL(ERROR_INVALID_PARAMETER, WAIT_FAILED);
    for (DWORD i = 0; i < n; i++) { if (h[i] == GetCurrentProcess()) { Sleep(ms); return WAIT_TIMEOUT; } if (!(o[i] = hget(h[i], 0))) return WAIT_FAILED; if (o[i]->type == O_PROC || o[i]->type == O_FILE || o[i]->type == O_TIMER || o[i]->type == O_CARTELLA || o[i]->sh) slow = 1; chi |= segno(o[i]); }
    u64 end = ms == INFINITE ? ~0ull : !ms ? 0 : scatto(now_ns() + ms * 1000000ull); int giri = 0;
    if (ms) gui_flush();
    for (;;) {
        LONG s = g_seq;
        if (al && apc_esegui()) return WAIT_IO_COMPLETION;
        lock(&wl);
        if (all) {
            DWORD k = 0; for (; k < n && obj_ready(o[k], tid); k++);
            if (k == n) { for (k = 0; k < n; k++) obj_try(o[k], tid); unlock(&wl); return WAIT_OBJECT_0; }
        } else for (DWORD i = 0; i < n; i++) if (obj_try(o[i], tid)) { unlock(&wl); return WAIT_OBJECT_0 + i; }
        unlock(&wl);
        u64 t = now_ns(); if (t >= end) return WAIT_TIMEOUT;
        u64 w = end == ~0ull ? ~0ull : end - t; if (slow) { u64 p = giri < 20 ? 5000000 : 16000000; giri++; if (w > p) w = p; } // chi aspetta a lungo guarda piu' di rado
        fwait_chi(&g_seq, s, w, al ? ~0u : chi);
    }
}
u32 segni(DWORD n, const HANDLE *h) { u32 c = 0; for (DWORD i = 0; i < n; i++) { Obj *o = hget(h[i], 0); if (o) c |= segno(o); } return c; }
DWORD WINAPI WaitForMultipleObjects(DWORD n, const HANDLE *h, BOOL all, DWORD ms) { return WaitForMultipleObjectsEx(n, h, all, ms, FALSE); }
DWORD WINAPI WaitForSingleObject(HANDLE h, DWORD ms) { return WaitForMultipleObjectsEx(1, &h, FALSE, ms, FALSE); }
DWORD WINAPI WaitForSingleObjectEx(HANDLE h, DWORD ms, BOOL a) { return WaitForMultipleObjectsEx(1, &h, FALSE, ms, a); }
DWORD WINAPI SignalObjectAndWait(HANDLE a, HANDLE b, DWORD ms, BOOL al) { Obj *o = hget(a, 0); if (!o) return WAIT_FAILED; if (o->type == O_EVENT) SetEvent(a); else if (o->type == O_MUTEX) ReleaseMutex(a); else ReleaseSemaphore(a, 1, 0); return WaitForSingleObject(b, ms); }
DWORD WINAPI SleepEx(DWORD ms, BOOL a) { gui_flush(); if (a) { u64 fine = ms == INFINITE ? ~0ull : scatto(now_ns() + ms * 1000000ull); for (;;) { LONG s = g_seq; if (apc_esegui()) return WAIT_IO_COMPLETION; u64 t = now_ns(); if (t >= fine) return 0; fwait_chi(&g_seq, s, fine == ~0ull ? ~0ull : fine - t, ~0u); } } if (!ms) { sys0(S_YIELD); return 0; } if (ms == INFINITE) for (;;) { KTime t = { 1000, 0 }; sys2(S_NANOSLEEP, P(&t), 0); } u64 q = now_ns(); q = scatto(q + ms * 1000000ull) - q; KTime t = { q / 1000000000, q % 1000000000 }; sys2(S_NANOSLEEP, P(&t), 0); return 0; }
void WINAPI Sleep(DWORD ms) { SleepEx(ms, FALSE); }
BOOL WINAPI SwitchToThread(void) { sys0(S_YIELD); return TRUE; }

// Sezioni critiche: LockSemaphore fa da contatore per il risveglio.
void WINAPI InitializeCriticalSection(LPCRITICAL_SECTION c) { memset(c, 0, sizeof *c); c->LockCount = -1; }
BOOL WINAPI InitializeCriticalSectionAndSpinCount(LPCRITICAL_SECTION c, DWORD s) { InitializeCriticalSection(c); return TRUE; }
BOOL WINAPI InitializeCriticalSectionEx(LPCRITICAL_SECTION c, DWORD s, DWORD f) { InitializeCriticalSection(c); return TRUE; }
DWORD WINAPI SetCriticalSectionSpinCount(LPCRITICAL_SECTION c, DWORD s) { return 0; }
void WINAPI DeleteCriticalSection(LPCRITICAL_SECTION c) { memset(c, 0, sizeof *c); c->LockCount = -1; }
#define CSL(c) ((Lock *)&(c)->LockSemaphore)
void WINAPI EnterCriticalSection(LPCRITICAL_SECTION c) {
    HANDLE me = (HANDLE)(ULONG_PTR)GetCurrentThreadId();
    if (c->OwningThread == me) { c->RecursionCount++; return; }
    lock(CSL(c)); c->OwningThread = me; c->RecursionCount = 1; c->LockCount = 0;
}
BOOL WINAPI TryEnterCriticalSection(LPCRITICAL_SECTION c) {
    HANDLE me = (HANDLE)(ULONG_PTR)GetCurrentThreadId();
    if (c->OwningThread == me) { c->RecursionCount++; return TRUE; }
    if (InterlockedCompareExchange(CSL(c), 1, 0)) return FALSE;
    c->OwningThread = me; c->RecursionCount = 1; c->LockCount = 0; return TRUE;
}
void WINAPI LeaveCriticalSection(LPCRITICAL_SECTION c) { if (--c->RecursionCount > 0) return; c->OwningThread = 0; c->LockCount = -1; unlock(CSL(c)); }

// SRW: 0 libero, -1 scrittore, n lettori.
void WINAPI InitializeSRWLock(PSRWLOCK s) { s->Ptr = 0; }
#define SR(s) ((volatile LONG *)&(s)->Ptr)
BOOLEAN WINAPI TryAcquireSRWLockExclusive(PSRWLOCK s) { return InterlockedCompareExchange(SR(s), -1, 0) == 0; }
void WINAPI AcquireSRWLockExclusive(PSRWLOCK s) { LONG v; while ((v = InterlockedCompareExchange(SR(s), -1, 0)) != 0) fwait(SR(s), v, 20000000); }
void WINAPI ReleaseSRWLockExclusive(PSRWLOCK s) { InterlockedExchange(SR(s), 0); fwake(SR(s), 0x7fffffff); }
BOOLEAN WINAPI TryAcquireSRWLockShared(PSRWLOCK s) { LONG v = *SR(s); return v >= 0 && InterlockedCompareExchange(SR(s), v + 1, v) == v; }
void WINAPI AcquireSRWLockShared(PSRWLOCK s) { for (;;) { LONG v = *SR(s); if (v >= 0) { if (InterlockedCompareExchange(SR(s), v + 1, v) == v) return; } else fwait(SR(s), v, 20000000); } }
void WINAPI ReleaseSRWLockShared(PSRWLOCK s) { if (InterlockedDecrement(SR(s)) == 0) fwake(SR(s), 0x7fffffff); }
void WINAPI InitializeConditionVariable(PCONDITION_VARIABLE c) { c->Ptr = 0; }
#define CV(c) ((volatile LONG *)&(c)->Ptr)
void WINAPI WakeConditionVariable(PCONDITION_VARIABLE c) { InterlockedIncrement(CV(c)); fwake(CV(c), 1); }
void WINAPI WakeAllConditionVariable(PCONDITION_VARIABLE c) { InterlockedIncrement(CV(c)); fwake(CV(c), 0x7fffffff); }
static BOOL cvw(volatile LONG *a, LONG v, DWORD ms) { u64 q = ms && ms != INFINITE ? now_ns() : 0; if (fwait(a, v, ms == INFINITE ? ~0ull : !ms ? 0 : scatto(q + ms * 1000000ull) - q) == -110) { SetLastError(ERROR_TIMEOUT); return FALSE; } return TRUE; }
BOOL WINAPI SleepConditionVariableCS(PCONDITION_VARIABLE c, PCRITICAL_SECTION l, DWORD ms) { LONG v = *CV(c); LeaveCriticalSection(l); BOOL r = cvw(CV(c), v, ms); EnterCriticalSection(l); return r; }
BOOL WINAPI SleepConditionVariableSRW(PCONDITION_VARIABLE c, PSRWLOCK l, DWORD ms, ULONG f) {
    LONG v = *CV(c); if (f & 1) ReleaseSRWLockShared(l); else ReleaseSRWLockExclusive(l); BOOL r = cvw(CV(c), v, ms); DWORD e = GetLastError(); if (f & 1) AcquireSRWLockShared(l); else AcquireSRWLockExclusive(l); SetLastError(e); return r;
}
BOOL WINAPI InitOnceExecuteOnce(PINIT_ONCE o, PINIT_ONCE_FN f, PVOID p, LPVOID *c) {
    volatile LONG *a = (volatile LONG *)&o->Ptr;
    for (;;) { LONG v = InterlockedCompareExchange(a, 1, 0); if (v == 2) return TRUE; if (v == 0) { BOOL r = f(o, p, c); InterlockedExchange(a, r ? 2 : 0); fwake(a, 0x7fffffff); return r; } fwait(a, 1, 20000000); }
}
BOOL WINAPI InitOnceBeginInitialize(LPINIT_ONCE o, DWORD f, PBOOL p, LPVOID *c) { volatile LONG *a = (volatile LONG *)&o->Ptr; for (;;) { LONG v = InterlockedCompareExchange(a, 1, 0); if (v == 2) { *p = FALSE; return TRUE; } if (v == 0) { *p = TRUE; return TRUE; } fwait(a, 1, 20000000); } }
BOOL WINAPI InitOnceComplete(LPINIT_ONCE o, DWORD f, LPVOID c) { volatile LONG *a = (volatile LONG *)&o->Ptr; InterlockedExchange(a, f & 4 ? 0 : 2); fwake(a, 0x7fffffff); return TRUE; }
BOOL WINAPI WaitOnAddress(volatile VOID *a, PVOID c, SIZE_T n, DWORD ms) { if (memcmp((void *)a, c, n)) return TRUE; if (n == 4 || n == 8) return cvw((volatile LONG *)a, *(LONG *)c, ms); Sleep(1); return TRUE; }
void WINAPI WakeByAddressSingle(PVOID a) { fwake(a, 1); }
void WINAPI WakeByAddressAll(PVOID a) { fwake(a, 0x7fffffff); }

// SLIST (liste concatenate): un blocco solo basta.
static Lock sll;
typedef struct { PSLIST_ENTRY first; u16 depth; } SL;
void WINAPI InitializeSListHead(PSLIST_HEADER h) { memset(h, 0, sizeof *h); }
PSLIST_ENTRY WINAPI InterlockedPushEntrySList(PSLIST_HEADER h, PSLIST_ENTRY e) { SL *s = (SL *)h; lock(&sll); PSLIST_ENTRY o = s->first; e->Next = o; s->first = e; s->depth++; unlock(&sll); return o; }
PSLIST_ENTRY WINAPI InterlockedPopEntrySList(PSLIST_HEADER h) { SL *s = (SL *)h; lock(&sll); PSLIST_ENTRY o = s->first; if (o) { s->first = o->Next; s->depth--; } unlock(&sll); return o; }
PSLIST_ENTRY WINAPI InterlockedFlushSList(PSLIST_HEADER h) { SL *s = (SL *)h; lock(&sll); PSLIST_ENTRY o = s->first; s->first = 0; s->depth = 0; unlock(&sll); return o; }
USHORT WINAPI QueryDepthSList(PSLIST_HEADER h) { return ((SL *)h)->depth; }

// ---------------- TLS ----------------
static u8 tls_used[1088]; static Lock tlsl;
static void **slot(DWORD i) { if (i < 64) return (void **)(teb() + T_SLOTS) + i; void ***x = (void ***)(teb() + 0x3F10); if (!*x) *x = xalloc(1024 * sizeof(void *)); return *x + (i - 64); }
DWORD WINAPI TlsAlloc(void) { lock(&tlsl); for (int i = 1; i < 1088; i++) if (!tls_used[i]) { tls_used[i] = 1; unlock(&tlsl); *slot(i) = 0; return i; } unlock(&tlsl); return TLS_OUT_OF_INDEXES; }
BOOL WINAPI TlsFree(DWORD i) { if (i < 1088) tls_used[i] = 0; return TRUE; }
LPVOID WINAPI TlsGetValue(DWORD i) { SetLastError(0); return i < 1088 ? *slot(i) : 0; }
BOOL WINAPI TlsSetValue(DWORD i, LPVOID v) { if (i >= 1088) return FALSE; *slot(i) = v; return TRUE; }
static PFLS_CALLBACK_FUNCTION flscb[1088];
DWORD WINAPI FlsAlloc(PFLS_CALLBACK_FUNCTION f) { DWORD i = TlsAlloc(); if (i != TLS_OUT_OF_INDEXES) flscb[i] = f; return i; }
BOOL WINAPI FlsFree(DWORD i) { flscb[i] = 0; return TlsFree(i); }
PVOID WINAPI FlsGetValue(DWORD i) { return TlsGetValue(i); }
BOOL WINAPI FlsSetValue(DWORD i, PVOID v) { return TlsSetValue(i, v); }
static void fls_run(void) { for (int i = 1; i < 1088; i++) if (flscb[i]) { void *v = i < 64 ? *slot(i) : *(void **)(teb() + 0x3F10) ? *slot(i) : 0; if (v) { *slot(i) = 0; flscb[i](v); } } }

// ---------------- thread ----------------
typedef struct { LPTHREAD_START_ROUTINE f; void *arg; Obj *o; u8 *teb; int susp; } Start;
static volatile LONG nthreads = 1;
void queue_gone(void);
static void thread_end(DWORD code) {
    Obj *o = *(Obj **)(teb() + 0x3F08);
    queue_gone(); fls_run(); tls_thread(DLL_THREAD_DETACH); teb_vivo(teb(), 0);
    if (o) { o->code = code; o->done = 1; }
    signal_all();
    if (InterlockedDecrement(&nthreads) == 0) osu_exit(code);
    sys1(S_EXIT, 0);
}
void WINAPI ExitThread(DWORD c) { thread_end(c); for (;;); }
LONG run_guarded(LPTHREAD_START_ROUTINE f, void *arg);
static void thread_main(void *p) {
    Start s = *(Start *)p; xfree(p);
    set_teb(s.teb); *(Obj **)(s.teb + 0x3F08) = s.o; s.o->id = GetCurrentThreadId(); InterlockedExchange((LONG *)&s.o->max, 1); fwake((LONG *)&s.o->max, 1);
    fp_iniziale();
    while (s.o->count > 0) fwait((LONG *)&s.o->count, s.o->count, 100000000);
    tls_thread(DLL_THREAD_ATTACH);
    thread_end(run_guarded(s.f, s.arg));
}
HANDLE WINAPI CreateThread(LPSECURITY_ATTRIBUTES a, SIZE_T st, LPTHREAD_START_ROUTINE f, LPVOID arg, DWORD fl, LPDWORD id) {
    SIZE_T n = st < 0x100000 ? 0x100000 : (st + 0xFFFF) & ~(SIZE_T)0xFFFF;
    u8 *stk = pages(n, 3); if (!stk) FAIL(ERROR_NOT_ENOUGH_MEMORY, 0);
    Start *s = xalloc(sizeof *s); s->f = f; s->arg = arg; s->o = onew(O_THREAD); s->o->count = fl & CREATE_SUSPENDED ? 1 : 0; s->teb = new_teb(stk, stk + n);
    InterlockedIncrement(&nthreads); s->o->refs++;
    Obj *o = s->o; HANDLE h = hnew(o); u8 *top = stk + n - 64; u64 flags = 0x50F00; i64 r;
#ifdef _WIN64
    ((void **)top)[0] = s; ((void **)top)[1] = (void *)thread_main;
    r = osu_clone(flags, top, 0);
#else
    ((u32 *)top)[0] = (u32)osu_thr32; ((u32 *)top)[1] = 0x23; ((u32 *)top)[2] = (u32)thread_main; ((u32 *)top)[3] = (u32)s;
    u64 v[4] = { 0, flags, P(top), 0 }; r = osu_clone32(v);
#endif
    if (r < 0) { InterlockedDecrement(&nthreads); CloseHandle(h); FAIL(ERROR_NOT_ENOUGH_MEMORY, 0); }
    while (!o->max) fwait((LONG *)&o->max, 0, 100000000);
    if (id) *id = o->id; return h;
}
HANDLE WINAPI CreateRemoteThread(HANDLE p, LPSECURITY_ATTRIBUTES a, SIZE_T st, LPTHREAD_START_ROUTINE f, LPVOID arg, DWORD fl, LPDWORD id) { return p == GetCurrentProcess() ? CreateThread(a, st, f, arg, fl, id) : 0; }
DWORD WINAPI ResumeThread(HANDLE h) { Obj *o = hget(h, O_THREAD); if (!o) return -1; LONG c = o->count; if (c > 0) { InterlockedDecrement((LONG *)&o->count); fwake((LONG *)&o->count, 1); } return c; }
DWORD WINAPI SuspendThread(HANDLE h) { FAIL(ERROR_NOT_SUPPORTED, (DWORD)-1); }
BOOL WINAPI TerminateThread(HANDLE h, DWORD c) { Obj *o = hget(h, O_THREAD); if (!o) return FALSE; if (o->id == GetCurrentThreadId()) ExitThread(c); if (o->done) return TRUE; o->code = c; o->done = 1; sys2(200, o->id, 12); InterlockedDecrement(&nthreads); signal_all(); return TRUE; }
BOOL WINAPI GetExitCodeThread(HANDLE h, LPDWORD c) { Obj *o = hget(h, O_THREAD); if (!o) return FALSE; *c = o->done ? o->code : STILL_ACTIVE; return TRUE; }
DWORD WINAPI GetThreadId(HANDLE h) { Obj *o = hget(h, O_THREAD); return o ? o->id : 0; }
int WINAPI GetThreadPriority(HANDLE h) { return 0; }
BOOL WINAPI SetThreadPriority(HANDLE h, int p) { return TRUE; }
BOOL WINAPI SetThreadPriorityBoost(HANDLE h, BOOL p) { return TRUE; }
DWORD_PTR WINAPI SetThreadAffinityMask(HANDLE h, DWORD_PTR m) { return 1; }
BOOL WINAPI SetThreadGroupAffinity(HANDLE h, const GROUP_AFFINITY *g, PGROUP_AFFINITY o) { return TRUE; }
DWORD WINAPI SetThreadIdealProcessor(HANDLE h, DWORD p) { return 0; }
HRESULT WINAPI SetThreadDescription(HANDLE h, PCWSTR s) { return S_OK; }
BOOL WINAPI SetThreadStackGuarantee(PULONG p) { *p = 0; return TRUE; }
HANDLE WINAPI OpenThread(DWORD a, BOOL i, DWORD id) { lock(&hl); Obj *r = 0; for (int k = 1; k < ntab; k++) if (tab[k] && tab[k]->type == O_THREAD && tab[k]->id == id) r = tab[k]; unlock(&hl); return r ? hnew(r) : 0; }
BOOL WINAPI GetThreadTimes(HANDLE h, LPFILETIME c, LPFILETIME e, LPFILETIME k, LPFILETIME u) { KTime t; sys2(S_CLOCK_GETTIME, 3, P(&t)); memset(c, 0, 8); memset(e, 0, 8); memset(k, 0, 8); *(u64 *)u = t.s * 10000000 + t.ns / 100; return TRUE; }

typedef struct { LPTHREAD_START_ROUTINE f; void *a; } Work;
static DWORD WINAPI workf(void *p) { Work w = *(Work *)p; xfree(p); return w.f(w.a); }
BOOL WINAPI QueueUserWorkItem(LPTHREAD_START_ROUTINE f, PVOID a, ULONG fl) { Work *w = xalloc(sizeof *w); w->f = f; w->a = a; HANDLE h = CreateThread(0, 0, workf, w, 0, 0); if (h) CloseHandle(h); return !!h; }
// Fibre: non ancora disponibili.

// ---------------- processo ----------------
static char **g_uargv, **g_uenvp; static WCHAR *g_cmdW; static char *g_cmdA; Lock g_envl;
char *uenv(const char *n) { int l = strlen(n); for (char **e = g_uenvp; e && *e; e++) if (!strncmp(*e, n, l) && (*e)[l] == '=') return *e + l + 1; return 0; }
char **uenvp(void) { return g_uenvp; }
LPWSTR WINAPI GetCommandLineW(void) { return g_cmdW; }
LPSTR WINAPI GetCommandLineA(void) { return g_cmdA; }
void crt_atexit_run(void); void reg_save(void); void console_restore(void);
static volatile LONG exiting;
void osu_exit(int code) {
    if (!InterlockedExchange(&exiting, 1)) { gui_flush(); tls_thread(DLL_PROCESS_DETACH); reg_save(); console_restore(); }
    for (;;) sys1(S_EXIT_GROUP, (u32)code & 0xFF);
}
void WINAPI ExitProcess(UINT c) { osu_exit(c); }
BOOL WINAPI TerminateProcess(HANDLE h, UINT c) { if (h == GetCurrentProcess()) osu_exit(c); Obj *o = hget(h, O_PROC); if (!o) return FALSE; return sys2(S_KILL, o->id, 9) >= 0; }
void WINAPI FatalAppExitA(UINT a, LPCSTR m) { MessageBoxA(0, m, "Errore", MB_ICONERROR); osu_exit(3); }

int osu_load_exe(const char *upath_, int probe);
int osu_wmain(void);
static WCHAR *quote(const WCHAR *a, WCHAR *o) {
    int q = !*a; for (const WCHAR *p = a; *p; p++) if (*p == ' ' || *p == '\t' || *p == '"') q = 1;
    if (!q) { while (*a) *o++ = *a++; return o; }
    *o++ = '"'; int bs = 0;
    for (; *a; a++) { if (*a == '\\') bs++; else { if (*a == '"') { while (bs-- > 0) *o++ = '\\'; *o++ = '\\'; } bs = 0; } *o++ = *a; }
    while (bs-- > 0) *o++ = '\\'; *o++ = '"'; return o;
}
void paths_init(void); void env_init(char **e); void seh_init(void); void file_init(void);
// Punto d'ingresso: il kernel mappa questa libreria e parte da qui, con la pila di un programma normale.
static void __attribute__((used)) osu_start(u64 *sp) {
    int argc = (int)sp[0]; u64 *av = sp + 1, *ev = av + argc + 1;
    int ne = 0; while (ev[ne]) ne++;
    g_peb = pages(0x3000, 3);
    u8 *top = (u8 *)(((uintptr_t)(ev + ne) + 0xFFF) & ~(uintptr_t)0xFFF); // non oltre la pagina dell'ambiente: il motore JavaScript di Acrobat legge la pila fin qui, e piu' su puo' non esserci niente
    u8 *t = new_teb(top - 0x7F0000, top); set_teb(t); teb_id(t);
    *(HANDLE *)(g_peb + (RVA64 ? 0x30 : 0x18)) = (HANDLE)(uintptr_t)0x05B0000;
    static CRITICAL_SECTION carico; InitializeCriticalSection(&carico); *(void **)(g_peb + (RVA64 ? 0x110 : 0xA0)) = &carico; // LoaderLock
    *(DWORD *)(g_peb + (RVA64 ? 0xB8 : 0x64)) = 1; // processori, aggiornato piu' tardi
    *(DWORD *)(g_peb + (RVA64 ? 0x118 : 0xA4)) = 10; *(WORD *)(g_peb + (RVA64 ? 0x120 : 0xAC)) = 19045;
    Obj *mt = onew(O_THREAD); mt->id = GetCurrentThreadId(); mt->refs = 1; *(Obj **)(t + 0x3F08) = mt;
    g_uargv = xalloc((argc + 1) * sizeof(char *)); for (int i = 0; i < argc; i++) g_uargv[i] = (char *)(uintptr_t)av[i];
    g_uenvp = xalloc((ne + 1) * sizeof(char *)); for (int i = 0; i < ne; i++) g_uenvp[i] = (char *)(uintptr_t)ev[i];
    const char *exe = argc ? g_uargv[0] : ""; char *raw = uenv("OSU_RIGA");
    { u64 *aux = ev + ne + 1; for (; aux[0]; aux += 2) if (aux[0] == 31 && !ARM) exe = (char *)(uintptr_t)aux[1]; }
#if RVA64 // la pagina che Windows tiene in vista di tutti: versione, cartella, capacita' del processore (chi la legge non ci chiama)
    { u8 *k = (u8 *)0x7FFE0000ull; if (sc(S_MMAP, P(k), 4096, 3, 0x100022, ~0ull, 0) == (i64)P(k)) { memcpy(k + 0x30, L"C:\\Windows", 22); *(u32 *)(k + 0x260) = 19045; *(u32 *)(k + 0x264) = 1; k[0x268] = 1; *(u32 *)(k + 0x26C) = 10; for (int i = 0; i < 64; i++) k[0x274 + i] = IsProcessorFeaturePresent(i); *(u16 *)(k + 0x2C) = *(u16 *)(k + 0x2E) = ARM ? 0xAA64 : 0x8664; sys3(S_MPROTECT, P(k), 4096, 1); } }
#endif
    seh_init(); paths_init(); env_init(g_uenvp); file_init();
    // Riga di comando: percorso Windows del programma e argomenti.
    WCHAR *wexe = wpath(exe);
    if (raw && *raw) g_cmdW = U2W(raw);
    else {
        SIZE_T n = wcslen(wexe) + 8; WCHAR **aw = xalloc((argc + 1) * sizeof *aw);
        for (int i = 1; i < argc; i++) { aw[i] = g_uargv[i][0] == '/' && sys2(S_STAT, P(g_uargv[i]), P(xalloc(256))) >= 0 ? wpath(g_uargv[i]) : U2W(g_uargv[i]); n += wcslen(aw[i]) * 2 + 4; }
        g_cmdW = xmalloc(n * 2); WCHAR *o = g_cmdW; *o++ = '"'; for (WCHAR *p = wexe; *p;) *o++ = *p++; *o++ = '"';
        for (int i = 1; i < argc; i++) { *o++ = ' '; o = quote(aw[i], o); } *o = 0;
    }
    g_cmdA = W2A(g_cmdW);
    // RTL_USER_PROCESS_PARAMETERS minimo.
    u8 *pp = g_peb + 0x1000; *(void **)(g_peb + (RVA64 ? 0x20 : 0x10)) = pp;
    struct { int o64, o32; WCHAR *s; } us[] = { { 0x60, 0x38, wexe }, { 0x70, 0x40, g_cmdW } };
    for (int i = 0; i < 2; i++) { u8 *u = pp + (RVA64 ? us[i].o64 : us[i].o32); int l = wcslen(us[i].s) * 2; *(u16 *)u = l; *(u16 *)(u + 2) = l + 2; *(void **)(u + (RVA64 ? 8 : 4)) = us[i].s; }
    int r = osu_load_exe(exe, !!uenv("OSU_PROVA"));
    if (r) sys1(S_EXIT_GROUP, r);
    { extern void fuori_apri(void); fuori_apri(); }   // ascolta gli altri programmi Windows: messaggi alle finestre e maniglie cedute
    DWORD ep = nth(g_exe)->OptionalHeader.AddressOfEntryPoint;
    DWORD c = run_guarded((LPTHREAD_START_ROUTINE)(g_exe + ep), (void *)peb());
    thread_end(c);
}
#if ARM
asm(".globl osu_entry\nosu_entry:\n mov x29,xzr\n mov x30,xzr\n bl osu_start\n brk #1\n");
#elif RVA64
asm(".globl osu_entry\nosu_entry:\n mov %rsp,%rcx\n and $-16,%rsp\n sub $32,%rsp\n xor %ebp,%ebp\n call osu_start\n ud2\n");
#else
asm(".globl _osu_entry\n_osu_entry:\n mov $0x2b,%eax\n mov %eax,%ds\n mov %eax,%es\n mov %esp,%eax\n and $-16,%esp\n sub $12,%esp\n push %eax\n xor %ebp,%ebp\n call _osu_start\n ud2\n");
#endif
