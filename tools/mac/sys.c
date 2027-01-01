// libSystem di macOS scritta da noi sopra glibc: solo cio' che e' diverso (numeri d'errore, segnali,
// strutture, opzioni). Le funzioni uguali vengono prese direttamente da glibc (vedi trova() in carica.c).
// I formati sono quelli delle intestazioni pubbliche di macOS per x86-64; nessun codice di Apple.
#include "osu-mac.h"
#include <ctype.h>
#include <dirent.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <grp.h>
#include <langinfo.h>
#include <limits.h>
#include <linux/futex.h>
#include <locale.h>
#include <malloc.h>
#include <math.h>
#include <poll.h>
#include <pwd.h>
#include <regex.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stdarg.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/random.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/statvfs.h>
#include <sys/syscall.h>
#include <sys/sysinfo.h>
#include <sys/time.h>
#include <sys/timerfd.h>
#include <sys/utsname.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <ucontext.h>
#include <wchar.h>
#include <wctype.h>

extern int __xpg_strerror_r(int, char *, size_t);

char eseguibile[4096];

// ---------------- errori ----------------

static const u8 err_l2m[134] = {
    [EAGAIN] = 35, [EDEADLK] = 11, [ENAMETOOLONG] = 63, [ENOLCK] = 77, [ENOSYS] = 78, [ENOTEMPTY] = 66, [ELOOP] = 62,
    [ENOMSG] = 91, [EIDRM] = 90, [ENOSTR] = 99, [ENODATA] = 93, [ETIME] = 101, [ENOSR] = 98, [EREMOTE] = 71, [ENOLINK] = 97,
    [EPROTO] = 100, [EMULTIHOP] = 95, [EBADMSG] = 94, [EOVERFLOW] = 84, [EILSEQ] = 92, [EUSERS] = 68, [ENOTSOCK] = 38,
    [EDESTADDRREQ] = 39, [EMSGSIZE] = 40, [EPROTOTYPE] = 41, [ENOPROTOOPT] = 42, [EPROTONOSUPPORT] = 43, [ESOCKTNOSUPPORT] = 44,
    [EOPNOTSUPP] = 45, [EPFNOSUPPORT] = 46, [EAFNOSUPPORT] = 47, [EADDRINUSE] = 48, [EADDRNOTAVAIL] = 49, [ENETDOWN] = 50,
    [ENETUNREACH] = 51, [ENETRESET] = 52, [ECONNABORTED] = 53, [ECONNRESET] = 54, [ENOBUFS] = 55, [EISCONN] = 56, [ENOTCONN] = 57,
    [ESHUTDOWN] = 58, [ETOOMANYREFS] = 59, [ETIMEDOUT] = 60, [ECONNREFUSED] = 61, [EHOSTDOWN] = 64, [EHOSTUNREACH] = 65,
    [EALREADY] = 37, [EINPROGRESS] = 36, [ESTALE] = 70, [EDQUOT] = 69, [ECANCELED] = 89, [EOWNERDEAD] = 105, [ENOTRECOVERABLE] = 104,
};
int l2m(int e) { if (e <= 0) return e; if (e < 134 && err_l2m[e]) return err_l2m[e]; return e <= 34 ? e : 22; }
int m2l(int e) {
    if (e == 102) return EOPNOTSUPP;
    for (int i = 1; i < 134; i++) if (err_l2m[i] == e) return i;
    return e;
}
static __thread int merr;
static int *m_error(void) { if (errno) { merr = l2m(errno); errno = 0; } return &merr; }
static char *m_strerror(int e) { return strerror(m2l(e)); }
static int m_strerror_r(int e, char *b, size_t n) { return l2m(__xpg_strerror_r(m2l(e), b, n)); }
static void m_perror(const char *s) { int e = *m_error(); if (s && *s) fprintf(stderr, "%s: ", s); fprintf(stderr, "%s\n", m_strerror(e)); }
#define FALLITO(e) return errno = (e), -1

// ---------------- dati del thread, thread ----------------
// Su macOS il registro GS indica la tabella dei dati del thread, e Go la legge direttamente.

#define CELLE 768
#define PRIMA 256
struct distruttore { void (*f)(void *); int used; };
static struct distruttore chiavi[CELLE];
static pthread_mutex_t mu_chiavi = PTHREAD_MUTEX_INITIALIZER;
static pthread_key_t fine_thread;
static __thread void **celle;

static void fine(void *p) {
    void **t = p; celle = t;
    for (int giro = 0; giro < 4; giro++) {
        int any = 0;
        for (int i = PRIMA; i < CELLE; i++) { void *v = t[i]; if (v && chiavi[i].used && chiavi[i].f) { t[i] = 0; any = 1; chiavi[i].f(v); } }
        if (!any) break;
    }
    // La tabella resta: qualcosa potrebbe ancora leggerla mentre il thread finisce. Se la riprende un altro.
}
void prepara_thread(void) {
    static pthread_once_t o = PTHREAD_ONCE_INIT; void crea(void) { pthread_key_create(&fine_thread, fine); } pthread_once(&o, crea);
    if (celle) return;
    void **t = calloc(CELLE, 8); t[0] = (void *)pthread_self(); celle = t;
    syscall(SYS_arch_prctl, 0x1001, t);
    pthread_setspecific(fine_thread, t);
}
// Anche i thread creati dalle librerie (NSThread, code di lavoro) eseguono codice del Mac: preparati tutti qui.
struct avvio { void *(*f)(void *); void *a; };
static void *avvia_thread(void *p) { struct avvio v = *(struct avvio *)p; free(p); prepara_thread(); return v.f(v.a); }
int pthread_create(pthread_t *t, const pthread_attr_t *a, void *(*f)(void *), void *arg) {
    static int (*vero)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *); if (!vero) vero = dlsym(RTLD_NEXT, "pthread_create");
    struct avvio *v = malloc(sizeof *v); v->f = f; v->a = arg; int r = vero(t, a, avvia_thread, v); if (r) free(v); return r;
}
static int m_key_create(u64 *k, void (*f)(void *)) {
    pthread_mutex_lock(&mu_chiavi); int r = 35;
    for (int i = PRIMA; i < CELLE; i++) if (!chiavi[i].used) { chiavi[i].used = 1; chiavi[i].f = f; *k = i; r = 0; break; }
    pthread_mutex_unlock(&mu_chiavi); return r;
}
static int m_key_delete(u64 k) { if (k >= CELLE) return 22; chiavi[k].used = 0; chiavi[k].f = 0; return 0; }
static void *m_getspecific(u64 k) { return k < CELLE && celle ? celle[k] : 0; }
static int m_setspecific(u64 k, const void *v) { if (k >= CELLE || !celle) return 22; celle[k] = (void *)v; return 0; }

static int m_pthread_create(pthread_t *t, const pthread_attr_t *a, void *(*f)(void *), void *x) { pthread_t tmp; return l2m(pthread_create(t ? t : &tmp, a, f, x)); }
static int m_attr_setdetach(pthread_attr_t *a, int s) { return pthread_attr_setdetachstate(a, s == 2); }
static int m_attr_getdetach(pthread_attr_t *a, int *s) { int v; pthread_attr_getdetachstate(a, &v); *s = v ? 2 : 1; return 0; }
static int m_attr_setstack(pthread_attr_t *a, size_t n) { return l2m(pthread_attr_setstacksize(a, n < 65536 ? 65536 : (n + 4095) & ~4095ul)); }
static void *m_stackaddr(pthread_t t) { pthread_attr_t a; void *p = 0; size_t n = 0; if (!pthread_getattr_np(t, &a)) { pthread_attr_getstack(&a, &p, &n); pthread_attr_destroy(&a); } return (char *)p + n; }
static size_t m_stacksize(pthread_t t) { pthread_attr_t a; void *p; size_t n = 8 << 20; if (!pthread_getattr_np(t, &a)) { pthread_attr_getstack(&a, &p, &n); pthread_attr_destroy(&a); } return n; }
static int m_setname(const char *n) { char b[16]; snprintf(b, 16, "%s", n); pthread_setname_np(pthread_self(), b); return 0; }
static int m_threadid(pthread_t t, u64 *id) { (void)t; *id = gettid(); return 0; }
static int m_main_np(void) { return gettid() == getpid(); }
static int m_join(pthread_t t, void **r) { return l2m(pthread_join(t, r)); }

// Mutex: 8 byte di firma e 56 liberi; dopo la firma ci sta quello di glibc, che a zero e' gia' valido.
#define M(m) ((pthread_mutex_t *)((char *)(m) + 8))
static pthread_mutex_t *mtx(void *m) {
    u64 s = *(u64 *)m; int *kind = (int *)((char *)m + 8 + 16);
    if (s == 0x32AAABA2 && !*kind) *kind = PTHREAD_MUTEX_RECURSIVE_NP;
    if (s == 0x32AAABA1 && !*kind) *kind = PTHREAD_MUTEX_ERRORCHECK_NP;
    return M(m);
}
static int m_mutex_init(void *m, void *a) { *(u64 *)m = 0x4D555458; return l2m(pthread_mutex_init(M(m), a ? (void *)((char *)a + 8) : 0)); }
static int m_mutex_destroy(void *m) { return l2m(pthread_mutex_destroy(mtx(m))); }
static int m_mutex_lock(void *m) { return l2m(pthread_mutex_lock(mtx(m))); }
static int m_mutex_trylock(void *m) { return l2m(pthread_mutex_trylock(mtx(m))); }
static int m_mutex_unlock(void *m) { return l2m(pthread_mutex_unlock(mtx(m))); }
static int m_mattr_init(void *a) { *(u64 *)a = 0x4D545841; return pthread_mutexattr_init((void *)((char *)a + 8)); }
static int m_mattr_destroy(void *a) { (void)a; return 0; }
static int m_mattr_settype(void *a, int t) { return l2m(pthread_mutexattr_settype((void *)((char *)a + 8), t == 1 ? PTHREAD_MUTEX_ERRORCHECK : t == 2 ? PTHREAD_MUTEX_RECURSIVE : PTHREAD_MUTEX_NORMAL)); }
static int zero(void) { return 0; }
// Condizioni: quella di glibc occupa tutti i 48 byte, quindi la firma iniziale va cancellata al primo uso.
static pthread_cond_t *cnd(void *c) { u64 s = 0x3CB0B1BB; __atomic_compare_exchange_n((u64 *)c, &s, 0, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE); return c; }
static int m_cond_init(void *c, void *a) { (void)a; memset(c, 0, 48); return 0; }
static int m_cond_wait(void *c, void *m) { return l2m(pthread_cond_wait(cnd(c), mtx(m))); }
static int m_cond_timedwait(void *c, void *m, const struct timespec *t) { return l2m(pthread_cond_timedwait(cnd(c), mtx(m), t)); }
static struct timespec fra(const struct timespec *t) { struct timespec n; clock_gettime(CLOCK_MONOTONIC, &n); n.tv_sec += t->tv_sec; n.tv_nsec += t->tv_nsec; if (n.tv_nsec >= 1000000000) { n.tv_nsec -= 1000000000; n.tv_sec++; } return n; }
static int m_cond_rel(void *c, void *m, const struct timespec *t) { struct timespec n = fra(t); return l2m(pthread_cond_clockwait(cnd(c), mtx(m), CLOCK_MONOTONIC, &n)); }
static int m_cond_signal(void *c) { return pthread_cond_signal(cnd(c)); }
static int m_cond_broadcast(void *c) { return pthread_cond_broadcast(cnd(c)); }

// I blocchi del C++ (std::mutex e simili) hanno dentro quelli di pthread, che sul Mac hanno un'altra forma:
// qui passano dalle funzioni di sopra invece che da quelle di libc++ per Linux.
struct cxx_unico { void *m; unsigned char suo; };
static void x_lock(void *m) { m_mutex_lock(m); }
static void x_unlock(void *m) { m_mutex_unlock(m); }
static int x_try(void *m) { return m_mutex_trylock(m) == 0; }
static void x_niente(void *m) { }
static void x_ric(void *m) { u64 a[8]; m_mattr_init(a); m_mattr_settype(a, 2); m_mutex_init(m, a); }
static void x_wait(void *c, struct cxx_unico *u) { m_cond_wait(c, u->m); }
static void x_wait_fino(void *c, struct cxx_unico *u, long long ns) { if (ns < 0) ns = 0; struct timespec t = { ns / 1000000000, ns % 1000000000 }; m_cond_timedwait(c, u->m, &t); }
static void x_uno(void *c) { m_cond_signal(c); }
static void x_tutti(void *c) { m_cond_broadcast(c); }
// std::shared_mutex: blocco, due attese, conto dei lettori (il bit alto dice che c'e' chi scrive).
struct cxx_condiviso { char m[64], porta1[48], porta2[48]; unsigned stato; };
#define SCRIVE 0x80000000u
static void s_init(struct cxx_condiviso *s) { memset(s, 0, sizeof *s); *(u64 *)s->m = 0x32AAABA7; *(u64 *)s->porta1 = *(u64 *)s->porta2 = 0x3CB0B1BB; }
static void s_lock(struct cxx_condiviso *s) { x_lock(s->m); while (s->stato & SCRIVE) m_cond_wait(s->porta1, s->m); s->stato |= SCRIVE; while (s->stato & ~SCRIVE) m_cond_wait(s->porta2, s->m); x_unlock(s->m); }
static int s_try(struct cxx_condiviso *s) { x_lock(s->m); int r = !s->stato; if (r) s->stato = SCRIVE; x_unlock(s->m); return r; }
static void s_unlock(struct cxx_condiviso *s) { x_lock(s->m); s->stato = 0; x_tutti(s->porta1); x_unlock(s->m); }
static void s_leggi(struct cxx_condiviso *s) { x_lock(s->m); while (s->stato & SCRIVE) m_cond_wait(s->porta1, s->m); s->stato++; x_unlock(s->m); }
static int s_try_leggi(struct cxx_condiviso *s) { x_lock(s->m); int r = !(s->stato & SCRIVE); if (r) s->stato++; x_unlock(s->m); return r; }
static void s_fine_leggi(struct cxx_condiviso *s) { x_lock(s->m); s->stato--; if (s->stato == SCRIVE) x_uno(s->porta2); x_unlock(s->m); }
// std::future e std::promise: lo stato in comune.
struct cxx_futuro { void *vt; long conto; void *errore; char m[64], c[48]; unsigned stato; };
static void f_pronto(struct cxx_futuro *f) { x_lock(f->m); f->stato |= 1 | 4; x_tutti(f->c); x_unlock(f->m); }
static void f_make(struct cxx_futuro *f) { x_lock(f->m); f->stato |= 4; x_tutti(f->c); x_unlock(f->m); }
static void f_errore(struct cxx_futuro *f, void *e) { void (*assegna)(void *, void *) = dlsym(RTLD_DEFAULT, "_ZNSt13exception_ptraSERKS_"); x_lock(f->m); if (assegna) assegna(&f->errore, e); f->stato |= 4; x_tutti(f->c); x_unlock(f->m); }
static void f_sotto(struct cxx_futuro *f, struct cxx_unico *u) {
    if (f->stato & 4) return;
    if (f->stato & 8) { f->stato &= ~8; x_unlock(f->m); u->suo = 0; ((void (**)(void *))f->vt)[3](f); return; }   // lavoro rimandato: si fa adesso
    while (!(f->stato & 4)) m_cond_wait(f->c, f->m);
}
static void f_wait(struct cxx_futuro *f) { struct cxx_unico u = { f->m, 1 }; x_lock(f->m); f_sotto(f, &u); if (u.suo) x_unlock(f->m); }
static void f_copy(struct cxx_futuro *f) { f_wait(f); if (f->errore) { void (*getta)(void *) = dlsym(RTLD_DEFAULT, "_ZSt17rethrow_exceptionSt13exception_ptr"); void *(*copia)(void *, void *) = dlsym(RTLD_DEFAULT, "_ZNSt13exception_ptrC1ERKS_"); void *e = 0; copia(&e, &f->errore); getta(&e); } }
#define RW(l) ((pthread_rwlock_t *)((char *)(l) + 8))
static int m_rw_init(void *l, void *a) { (void)a; memset(l, 0, 64); return 0; }
static int m_rw_destroy(void *l) { return l2m(pthread_rwlock_destroy(RW(l))); }
static int m_rw_rd(void *l) { return l2m(pthread_rwlock_rdlock(RW(l))); }
static int m_rw_wr(void *l) { return l2m(pthread_rwlock_wrlock(RW(l))); }
static int m_rw_tryrd(void *l) { return l2m(pthread_rwlock_tryrdlock(RW(l))); }
static int m_rw_trywr(void *l) { return l2m(pthread_rwlock_trywrlock(RW(l))); }
static int m_rw_un(void *l) { return l2m(pthread_rwlock_unlock(RW(l))); }
static int m_once(void *o, void (*f)(void)) { return pthread_once((pthread_once_t *)((char *)o + 8), f); }

static void futex(u32 *a, int op, u32 v, const struct timespec *t) { syscall(SYS_futex, a, op | FUTEX_PRIVATE_FLAG, v, t, 0, 0); }
static void m_unfair_lock(u32 *l) {
    u32 z = 0; if (__atomic_compare_exchange_n(l, &z, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) return;
    while (__atomic_exchange_n(l, 2, __ATOMIC_ACQUIRE)) futex(l, FUTEX_WAIT, 2, 0);
}
static int m_unfair_try(u32 *l) { u32 z = 0; return __atomic_compare_exchange_n(l, &z, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED); }
static void m_unfair_unlock(u32 *l) { if (__atomic_exchange_n(l, 0, __ATOMIC_RELEASE) == 2) futex(l, FUTEX_WAKE, 1, 0); }

struct semaforo { int refs, n; };
static void *m_sem_create(long n) { struct semaforo *s = malloc(sizeof *s); s->refs = 1; s->n = n; return s; }
static long m_sem_signal(struct semaforo *s) { __atomic_add_fetch(&s->n, 1, __ATOMIC_RELEASE); futex((u32 *)&s->n, FUTEX_WAKE, 1, 0); return 0; }
static u64 m_dispatch_time(u64 b, long d) { struct timespec t; if (b == ~0ull) return b; clock_gettime(CLOCK_MONOTONIC, &t); return (b ? b : t.tv_sec * 1000000000ull + t.tv_nsec) + d; }
static long m_sem_wait(struct semaforo *s, u64 when) {
    for (;;) {
        int n = __atomic_load_n(&s->n, __ATOMIC_ACQUIRE);
        while (n > 0) if (__atomic_compare_exchange_n(&s->n, &n, n - 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) return 0;
        if (when == ~0ull) { futex((u32 *)&s->n, FUTEX_WAIT, n, 0); continue; }
        u64 now = m_dispatch_time(0, 0); if (!when || now >= when) return 49;
        struct timespec t = { (when - now) / 1000000000, (when - now) % 1000000000 }; futex((u32 *)&s->n, FUTEX_WAIT, n, &t);
    }
}
static void m_dispatch_release(struct semaforo *s) { if (s && !__atomic_sub_fetch(&s->refs, 1, __ATOMIC_ACQ_REL)) free(s); }
static void m_dispatch_retain(struct semaforo *s) { __atomic_add_fetch(&s->refs, 1, __ATOMIC_ACQ_REL); }

// ---------------- segnali ----------------

static const u8 sig_m2l[32] = { 0, 1, 2, 3, 4, 5, 6, 0, 8, 9, SIGBUS, 11, SIGSYS, 13, 14, 15, SIGURG, SIGSTOP, SIGTSTP, SIGCONT, SIGCHLD, 21, 22, SIGIO, 24, 25, 26, 27, 28, 0, SIGUSR1, SIGUSR2 };
static int sl(int s) { return s > 0 && s < 32 ? sig_m2l[s] : s; }
static int sm(int s) { for (int i = 1; i < 32; i++) if (sig_m2l[i] == s) return i; return 0; }
static void set_l(u32 m, sigset_t *s) { sigemptyset(s); for (int i = 1; i < 32; i++) if (m >> (i - 1) & 1 && sig_m2l[i]) sigaddset(s, sig_m2l[i]); }
static u32 set_m(const sigset_t *s) { u32 m = 0; for (int i = 1; i < 32; i++) if (sig_m2l[i] && sigismember(s, sig_m2l[i]) == 1) m |= 1u << (i - 1); return m; }

struct m_sigaction { void *h; u32 mask; int flags; };
struct m_siginfo { int signo, err, code, pid; u32 uid; int status; void *addr; u64 value; long band; u64 pad[7]; };
struct m_mcontext { u16 trapno, cpu; u32 err; u64 addr; u64 r[21]; u8 fp[524]; };
struct m_ucontext { int onstack; u32 mask; void *sp; u64 size; int flags; void *link; u64 mcsize; struct m_mcontext *mc; };
static struct m_sigaction azioni[32];
static const int reg[18] = { REG_RAX, REG_RBX, REG_RCX, REG_RDX, REG_RDI, REG_RSI, REG_RBP, REG_RSP, REG_R8, REG_R9, REG_R10, REG_R11, REG_R12, REG_R13, REG_R14, REG_R15, REG_RIP, REG_EFL };

static void gestore(int s, siginfo_t *li, void *lu) {
    int saved = errno, ms = sm(s); struct m_sigaction *a = &azioni[ms]; greg_t *g = ((ucontext_t *)lu)->uc_mcontext.gregs;
    if ((u64)a->h < 2) return;
    struct m_siginfo i = { .signo = ms, .err = 0, .code = li->si_code, .addr = li->si_addr };
    if (li->si_code <= 0) { i.code = li->si_code == SI_USER || li->si_code == SI_TKILL ? 0x10001 : 0x10002; i.pid = li->si_pid; i.uid = li->si_uid; i.addr = 0; }
    if (s == SIGCHLD) { i.pid = li->si_pid; i.uid = li->si_uid; i.status = li->si_code == CLD_EXITED ? li->si_status : sm(li->si_status); i.addr = 0; }
    if (s == SIGBUS && li->si_code == BUS_ADRALN) i.code = 1;
    struct m_mcontext mc; memset(&mc, 0, sizeof mc); struct m_ucontext uc = { .mcsize = sizeof mc, .mc = &mc, .mask = set_m(&((ucontext_t *)lu)->uc_sigmask) };
    mc.trapno = g[REG_TRAPNO]; mc.err = g[REG_ERR]; mc.addr = g[REG_CR2];
    for (int k = 0; k < 18; k++) mc.r[k] = g[reg[k]];
    mc.r[18] = g[REG_CSGSFS] & 0xFFFF;
    if (((ucontext_t *)lu)->uc_mcontext.fpregs) memcpy(mc.fp + 8, ((ucontext_t *)lu)->uc_mcontext.fpregs, 512);
    ((void (*)(int, struct m_siginfo *, struct m_ucontext *))a->h)(ms, &i, &uc);
    for (int k = 0; k < 18; k++) g[reg[k]] = mc.r[k];
    sigset_t back; set_l(uc.mask, &back); ((ucontext_t *)lu)->uc_sigmask = back;
    errno = saved;
}
static int m_sigaction(int s, const struct m_sigaction *n, struct m_sigaction *o) {
    if (s <= 0 || s >= 32) FALLITO(EINVAL);
    struct m_sigaction old = azioni[s];
    if (n && sl(s)) {
        struct sigaction l = { 0 }; set_l(n->mask, &l.sa_mask); azioni[s] = *n;
        if ((u64)n->h < 2) l.sa_handler = n->h; else { l.sa_sigaction = gestore; l.sa_flags = SA_SIGINFO; }
        l.sa_flags |= (n->flags & 1 ? SA_ONSTACK : 0) | (n->flags & 2 ? SA_RESTART : 0) | (n->flags & 4 ? SA_RESETHAND : 0) | (n->flags & 8 ? SA_NOCLDSTOP : 0) | (n->flags & 16 ? SA_NODEFER : 0) | (n->flags & 32 ? SA_NOCLDWAIT : 0);
        if (sigaction(sl(s), &l, 0)) { azioni[s] = old; return -1; }
    } else if (sl(s)) {
        struct sigaction l; if (!sigaction(sl(s), 0, &l) && l.sa_handler == SIG_IGN) old.h = SIG_IGN;
    }
    if (o) *o = old;
    return 0;
}
static void *m_signal(int s, void *h) { struct m_sigaction n = { h, 0, 2 }, o; return m_sigaction(s, &n, &o) ? (void *)-1L : o.h; }
struct m_stack { void *sp; u64 size; int flags; };
static int m_sigaltstack(const struct m_stack *n, struct m_stack *o) {
    stack_t l = { 0 }, p; if (n) { l.ss_sp = n->sp; l.ss_size = n->size; l.ss_flags = n->flags & 4 ? SS_DISABLE : 0; }
    if (sigaltstack(n ? &l : 0, &p)) return -1;
    if (o) { o->sp = p.ss_sp; o->size = p.ss_size; o->flags = (p.ss_flags & SS_DISABLE ? 4 : 0) | (p.ss_flags & SS_ONSTACK ? 1 : 0); }
    return 0;
}
static int maschera(int how, const u32 *n, u32 *o) { sigset_t a, b; if (n) set_l(*n, &a); int r = pthread_sigmask(how - 1, n ? &a : 0, &b); if (!r && o) *o = set_m(&b); return r; }
static int m_pthread_sigmask(int how, const u32 *n, u32 *o) { return l2m(maschera(how, n, o)); }
static int m_sigprocmask(int how, const u32 *n, u32 *o) { int r = maschera(how, n, o); if (r) FALLITO(r); return 0; }
static int m_sigemptyset(u32 *s) { *s = 0; return 0; }
static int m_sigfillset(u32 *s) { *s = ~0u; return 0; }
static int m_sigaddset(u32 *s, int n) { *s |= 1u << (n - 1); return 0; }
static int m_sigdelset(u32 *s, int n) { *s &= ~(1u << (n - 1)); return 0; }
static int m_sigismember(const u32 *s, int n) { return *s >> (n - 1) & 1; }
static int m_sigsuspend(const u32 *s) { sigset_t l; set_l(*s, &l); return sigsuspend(&l); }
static int m_sigwait(const u32 *s, int *n) { sigset_t l; int k; set_l(*s, &l); int r = sigwait(&l, &k); if (!r) *n = sm(k); return l2m(r); }
static int m_sigpending(u32 *s) { sigset_t l; int r = sigpending(&l); *s = set_m(&l); return r; }
static int m_kill(pid_t p, int s) { return kill(p, sl(s)); }
static int m_killpg(pid_t p, int s) { return killpg(p, sl(s)); }
static int m_raise(int s) { return raise(sl(s)); }
static int m_pthread_kill(pthread_t t, int s) { return l2m(pthread_kill(t, sl(s))); }
static char *m_strsignal(int s) { return strsignal(sl(s)); }
static int stato(int s) { return WIFSIGNALED(s) ? (s & ~0x7F) | sm(s & 0x7F) : WIFSTOPPED(s) ? 0x7F | sm(WSTOPSIG(s)) << 8 : s; }
static pid_t m_wait4(pid_t p, int *s, int o, struct rusage *u) { int l = 0; pid_t r = wait4(p, &l, (o & 3) | (o & 16 ? WCONTINUED : 0), u); if (s && r > 0) *s = stato(l); if (u && r > 0) u->ru_maxrss *= 1024; return r; }
static pid_t m_waitpid(pid_t p, int *s, int o) { return m_wait4(p, s, o, 0); }
static pid_t m_wait(int *s) { return m_wait4(-1, s, 0, 0); }

// ---------------- file ----------------

static int fl_l(int f) {
    int o = f & 3;
    static const int t[][2] = { { 4, O_NONBLOCK }, { 8, O_APPEND }, { 0x40, O_ASYNC }, { 0x80, O_SYNC }, { 0x100, O_NOFOLLOW }, { 0x200, O_CREAT }, { 0x400, O_TRUNC }, { 0x800, O_EXCL }, { 0x20000, O_NOCTTY }, { 0x100000, O_DIRECTORY }, { 0x200000, O_NOFOLLOW | O_PATH }, { 0x400000, O_DSYNC }, { 0x1000000, O_CLOEXEC } };
    for (unsigned i = 0; i < sizeof t / sizeof *t; i++) if (f & t[i][0]) o |= t[i][1];
    return o;
}
static int fl_m(int f) { return (f & 3) | (f & O_NONBLOCK ? 4 : 0) | (f & O_APPEND ? 8 : 0) | (f & O_ASYNC ? 0x40 : 0) | ((f & O_SYNC) == O_SYNC ? 0x80 : 0); }
static int at(int fd) { return fd == -2 ? AT_FDCWD : fd; }
static int atf(int f) { return (f & 0x20 ? AT_SYMLINK_NOFOLLOW : 0) | (f & 0x40 ? AT_SYMLINK_FOLLOW : 0) | (f & 0x80 ? AT_REMOVEDIR : 0) | (f & 0x10 ? AT_EACCESS : 0); }
static int m_open(const char *p, int f, ...) { va_list a; va_start(a, f); int m = va_arg(a, int); va_end(a); return open(p, fl_l(f), m); }
static int m_openat(int d, const char *p, int f, ...) { va_list a; va_start(a, f); int m = va_arg(a, int); va_end(a); return openat(at(d), p, fl_l(f), m); }

struct m_flock { long start, len; int pid; short type, whence; };
static int percorso(int fd, char *out) { char b[64]; snprintf(b, 64, "/proc/self/fd/%d", fd); ssize_t n = readlink(b, out, 1023); if (n < 0) return -1; out[n] = 0; return 0; }
static int m_fcntl(int fd, int c, ...) {
    va_list ap; va_start(ap, c); long a = va_arg(ap, long); va_end(ap);
    switch (c) {
    case 0: return fcntl(fd, F_DUPFD, (int)a);
    case 67: return fcntl(fd, F_DUPFD_CLOEXEC, (int)a);
    case 1: case 2: return fcntl(fd, c, (int)a);
    case 3: { int r = fcntl(fd, F_GETFL); return r < 0 ? r : fl_m(r); }
    case 4: return fcntl(fd, F_SETFL, fl_l((int)a) & ~O_CREAT);
    case 5: return fcntl(fd, F_GETOWN);
    case 6: return fcntl(fd, F_SETOWN, (int)a);
    case 7: case 8: case 9: case 90: case 91: case 92: {
        struct m_flock *m = (void *)a; struct flock l = { .l_type = m->type == 1 ? F_RDLCK : m->type == 3 ? F_WRLCK : F_UNLCK, .l_whence = m->whence, .l_start = m->start, .l_len = m->len };
        static const int cmd[] = { F_GETLK, F_SETLK, F_SETLKW }, ofd[] = { F_OFD_GETLK, F_OFD_SETLK, F_OFD_SETLKW };
        int r = fcntl(fd, c >= 90 ? ofd[c == 92 ? 0 : c == 90 ? 1 : 2] : cmd[c - 7], &l);
        if (!r && (c == 7 || c == 92)) { m->type = l.l_type == F_RDLCK ? 1 : l.l_type == F_WRLCK ? 3 : 2; m->whence = l.l_whence; m->start = l.l_start; m->len = l.l_len; m->pid = l.l_pid; }
        return r; }
    case 50: return percorso(fd, (char *)a);
    case 51: case 85: return fsync(fd);
    case 42: case 44: case 45: case 48: case 73: case 76: return 0;
    }
    FALLITO(EINVAL);
}

struct m_stat { int dev; u16 mode, nlink; u64 ino; u32 uid, gid; int rdev, pad; struct timespec a, m, c, b; long size, blocks; int blksize; u32 flags, gen; int l; long q[2]; };
_Static_assert(sizeof(struct m_stat) == 144, "stat");
static int st_m(int r, const struct stat *s, struct m_stat *m) {
    if (r) return r;
    memset(m, 0, sizeof *m); m->dev = s->st_dev; m->mode = s->st_mode; m->nlink = s->st_nlink; m->ino = s->st_ino; m->uid = s->st_uid; m->gid = s->st_gid; m->rdev = s->st_rdev;
    m->a = s->st_atim; m->m = s->st_mtim; m->c = s->st_ctim; m->b = s->st_mtim; m->size = s->st_size; m->blocks = s->st_blocks; m->blksize = s->st_blksize; return 0;
}
// I nomi senza "$INODE64" sono, sui Mac Intel, le forme vecchie con il numero di file a 32 bit: le usa ancora
// Free Pascal (PeaZip). Strutture piu' corte e con i campi in un altro ordine.
struct v_stat { int dev; u32 ino; u16 mode, nlink; u32 uid, gid; int rdev; struct timespec a, m, c; long size, blocks; int blksize; u32 flags, gen; int l; long q[2]; };
_Static_assert(sizeof(struct v_stat) == 120, "stat vecchia");
static int st_v(int r, const struct stat *s, struct v_stat *v) {
    if (r) return r;
    memset(v, 0, sizeof *v); v->dev = s->st_dev; v->ino = (u32)s->st_ino ? (u32)s->st_ino : 1; v->mode = s->st_mode; v->nlink = s->st_nlink; v->uid = s->st_uid; v->gid = s->st_gid; v->rdev = s->st_rdev;
    v->a = s->st_atim; v->m = s->st_mtim; v->c = s->st_ctim; v->size = s->st_size; v->blocks = s->st_blocks; v->blksize = s->st_blksize; return 0;
}
static int v_stat(const char *p, struct v_stat *v) { struct stat s; return st_v(stat(p, &s), &s, v); }
static int v_lstat(const char *p, struct v_stat *v) { struct stat s; return st_v(lstat(p, &s), &s, v); }
static int v_fstat(int f, struct v_stat *v) { struct stat s; return st_v(fstat(f, &s), &s, v); }
static int m_stat(const char *p, struct m_stat *m) { struct stat s; return st_m(stat(p, &s), &s, m); }
static int m_lstat(const char *p, struct m_stat *m) { struct stat s; return st_m(lstat(p, &s), &s, m); }
static int m_fstat(int f, struct m_stat *m) { struct stat s; return st_m(fstat(f, &s), &s, m); }
static int m_fstatat(int d, const char *p, struct m_stat *m, int f) { struct stat s; return st_m(fstatat(at(d), p, &s, atf(f)), &s, m); }
static int m_unlinkat(int d, const char *p, int f) { return unlinkat(at(d), p, atf(f) & AT_REMOVEDIR); }
static int m_mkdirat(int d, const char *p, mode_t m) { return mkdirat(at(d), p, m); }
static int m_faccessat(int d, const char *p, int m, int f) { return faccessat(at(d), p, m, atf(f) & AT_EACCESS); }
static int m_fchmodat(int d, const char *p, mode_t m, int f) { return fchmodat(at(d), p, m, atf(f) & AT_SYMLINK_NOFOLLOW); }
static int m_fchownat(int d, const char *p, uid_t u, gid_t g, int f) { return fchownat(at(d), p, u, g, atf(f) & AT_SYMLINK_NOFOLLOW); }
static int m_renameat(int a, const char *p, int b, const char *q) { return renameat(at(a), p, at(b), q); }
static int m_linkat(int a, const char *p, int b, const char *q, int f) { return linkat(at(a), p, at(b), q, atf(f) & AT_SYMLINK_FOLLOW); }
static int m_symlinkat(const char *p, int b, const char *q) { return symlinkat(p, at(b), q); }
static ssize_t m_readlinkat(int d, const char *p, char *b, size_t n) { return readlinkat(at(d), p, b, n); }
static int m_renamex(const char *a, const char *b, u32 f) { return renameat2(AT_FDCWD, a, AT_FDCWD, b, (f & 4 ? 1 : 0) | (f & 2 ? 2 : 0)); }
static int m_renameatx(int d, const char *a, int e, const char *b, u32 f) { return renameat2(at(d), a, at(e), b, (f & 4 ? 1 : 0) | (f & 2 ? 2 : 0)); }
static const struct timespec *ut(const struct timespec *t, struct timespec *o) { if (!t) return 0; for (int i = 0; i < 2; i++) { o[i] = t[i]; if (t[i].tv_nsec == -1) o[i].tv_nsec = UTIME_NOW; if (t[i].tv_nsec == -2) o[i].tv_nsec = UTIME_OMIT; } return o; }
static int m_utimensat(int d, const char *p, const struct timespec *t, int f) { struct timespec o[2]; return utimensat(at(d), p, ut(t, o), atf(f) & AT_SYMLINK_NOFOLLOW); }
static int m_futimens(int d, const struct timespec *t) { struct timespec o[2]; return futimens(d, ut(t, o)); }
static struct timeval tv(const struct timeval *t) { struct timeval o = { t->tv_sec, *(int *)&t->tv_usec }; return o; }
static int m_utimes(const char *p, const struct timeval *t) { if (!t) return utimes(p, 0); struct timeval o[2] = { tv(t), tv(t + 1) }; return utimes(p, o); }
static int m_futimes(int d, const struct timeval *t) { if (!t) return futimes(d, 0); struct timeval o[2] = { tv(t), tv(t + 1) }; return futimes(d, o); }
static off_t m_lseek(int fd, off_t o, int w) { return lseek(fd, o, w == 3 ? SEEK_HOLE : w == 4 ? SEEK_DATA : w); }

struct m_dirent { u64 ino, off; u16 reclen, namlen; u8 type; char name[1024]; };
struct m_dir { DIR *d; struct m_dirent e; };
static void *dir_m(DIR *d) { if (!d) return 0; struct m_dir *m = calloc(1, sizeof *m); m->d = d; return m; }
static void *m_opendir(const char *p) { return dir_m(opendir(p)); }
static void *m_fdopendir(int f) { return dir_m(fdopendir(f)); }
static int m_closedir(struct m_dir *m) { int r = closedir(m->d); free(m); return r; }
static int m_dirfd(struct m_dir *m) { return dirfd(m->d); }
static void m_rewinddir(struct m_dir *m) { rewinddir(m->d); }
static long m_telldir(struct m_dir *m) { return telldir(m->d); }
static void m_seekdir(struct m_dir *m, long p) { seekdir(m->d, p); }
struct v_dirent { u32 ino; u16 reclen; u8 type, namlen; char name[256]; };
static struct v_dirent *v_readdir(struct m_dir *m) {
    struct dirent *d; size_t n;
    do { d = readdir(m->d); if (!d) return 0; n = strlen(d->d_name); } while (n > 255);
    struct v_dirent *v = (void *)&m->e; v->ino = (u32)d->d_ino ? (u32)d->d_ino : 1; v->type = d->d_type; v->namlen = n; v->reclen = (8 + n + 1 + 3) & ~3; memcpy(v->name, d->d_name, n + 1); return v;
}
static struct m_dirent *m_readdir(struct m_dir *m) {
    struct dirent *d = readdir(m->d); if (!d) return 0;
    size_t n = strlen(d->d_name); m->e.ino = d->d_ino ? d->d_ino : 1; m->e.off = d->d_off; m->e.type = d->d_type; m->e.namlen = n; m->e.reclen = (21 + n + 1 + 3) & ~3; memcpy(m->e.name, d->d_name, n + 1); return &m->e;
}
static int m_readdir_r(struct m_dir *m, struct m_dirent *e, struct m_dirent **r) { errno = 0; struct m_dirent *d = m_readdir(m); if (d) memcpy(e, d, 21 + d->namlen + 1); *r = d ? e : 0; int x = errno; errno = 0; return d ? 0 : l2m(x); }

struct m_statfs { u32 bsize; int iosize; u64 blocks, bfree, bavail, files, ffree; int fsid[2]; u32 owner, type, flags, sub; char fstype[16], on[1024], from[1024]; u32 res[8]; };
static int sf(int r, const struct statfs *s, struct m_statfs *m, const char *on) { if (r) return r; memset(m, 0, sizeof *m); m->bsize = m->iosize = s->f_bsize; m->blocks = s->f_blocks; m->bfree = s->f_bfree; m->bavail = s->f_bavail; m->files = s->f_files; m->ffree = s->f_ffree; strcpy(m->fstype, "apfs"); snprintf(m->on, 1024, "%s", on); strcpy(m->from, "/dev/disk1s1"); return 0; }
static int v_statfs(const char *p, unsigned char *v) {   // forma vecchia, 336 byte
    struct statfs q; if (statfs(p, &q)) return -1;
    memset(v, 0, 336); long *l = (long *)(v + 8); l[0] = q.f_bsize; l[1] = q.f_bsize; l[2] = q.f_blocks; l[3] = q.f_bfree; l[4] = q.f_bavail; l[5] = q.f_files; l[6] = q.f_ffree;
    strcpy((char *)v + 104, "apfs"); strcpy((char *)v + 119, "/"); strcpy((char *)v + 209, "/dev/disk1s1"); return 0;
}
static int m_statfs(const char *p, struct m_statfs *m) { struct statfs s; return sf(statfs(p, &s), &s, m, "/"); }
static int m_fstatfs(int f, struct m_statfs *m) { struct statfs s; return sf(fstatfs(f, &s), &s, m, "/"); }
struct m_statvfs { u64 bsize, frsize; u32 blocks, bfree, bavail, files, ffree, favail; u64 fsid, flag, namemax; };
static int sv(int r, const struct statvfs *s, struct m_statvfs *m) { if (r) return r; *m = (struct m_statvfs){ s->f_bsize, s->f_frsize, s->f_blocks, s->f_bfree, s->f_bavail, s->f_files, s->f_ffree, s->f_favail, s->f_fsid, s->f_flag & 3, s->f_namemax }; return 0; }
static int m_statvfs(const char *p, struct m_statvfs *m) { struct statvfs s; return sv(statvfs(p, &s), &s, m); }
static int m_fstatvfs(int f, struct m_statvfs *m) { struct statvfs s; return sv(fstatvfs(f, &s), &s, m); }

// Operazioni atomiche di una volta (OSAtomic): tutte con barriera, che e' sempre corretto.
#define ATOM(T, B) \
static int atom_cas##B(T a, T n, volatile T *p) { return __sync_bool_compare_and_swap(p, a, n); } \
static T atom_add##B(T v, volatile T *p) { return __sync_add_and_fetch(p, v); } \
static T atom_inc##B(volatile T *p) { return __sync_add_and_fetch(p, 1); } \
static T atom_dec##B(volatile T *p) { return __sync_sub_and_fetch(p, 1); }
ATOM(int, 32) ATOM(long, 64)
static u32 atom_or(u32 v, volatile u32 *p) { return __sync_or_and_fetch(p, v); } static u32 atom_oro(u32 v, volatile u32 *p) { return __sync_fetch_and_or(p, v); }
static u32 atom_and(u32 v, volatile u32 *p) { return __sync_and_and_fetch(p, v); } static u32 atom_ando(u32 v, volatile u32 *p) { return __sync_fetch_and_and(p, v); }
static u32 atom_xor(u32 v, volatile u32 *p) { return __sync_xor_and_fetch(p, v); } static u32 atom_xoro(u32 v, volatile u32 *p) { return __sync_fetch_and_xor(p, v); }
static int atom_set(u32 n, volatile unsigned char *p) { unsigned char b = 0x80 >> (n & 7); return !!(__sync_fetch_and_or(p + (n >> 3), b) & b); }
static int atom_clr(u32 n, volatile unsigned char *p) { unsigned char b = 0x80 >> (n & 7); return !!(__sync_fetch_and_and(p + (n >> 3), ~b) & b); }
static void atom_barriera(void) { __sync_synchronize(); }
static int non_qui(void) { FALLITO(EOPNOTSUPP); }
static int niente(void) { FALLITO(ENOENT); }
// attributi.c
long m_getxattr(const char *, const char *, void *, size_t, u32, int), m_fgetxattr(int, const char *, void *, size_t, u32, int), m_listxattr(const char *, char *, size_t, int), m_flistxattr(int, char *, size_t, int);
int m_setxattr(const char *, const char *, const void *, size_t, u32, int), m_fsetxattr(int, const char *, const void *, size_t, u32, int), m_removexattr(const char *, const char *, int), m_fremovexattr(int, const char *, int), m_rename_a(const char *, const char *), m_unlink_a(const char *);
void attributi_copia(const char *, const char *);
static int m_fcopyfile(int a, int b, void *s, u32 f) {
    if (f & 8) { char *buf = malloc(1 << 17); ssize_t n; while ((n = read(a, buf, 1 << 17)) > 0) for (ssize_t w = 0, k; w < n; w += k) if ((k = write(b, buf + w, n - w)) < 0) { free(buf); return -1; } else if (s) *(long *)s += k; free(buf); if (n < 0) return -1; }
    struct stat st; if (f & 2 && !fstat(a, &st)) { fchmod(b, st.st_mode & 07777); struct timespec t[2] = { st.st_atim, st.st_mtim }; futimens(b, t); }
    return 0;
}
static int m_copyfile(const char *a, const char *b, void *s, u32 f) {
    int x = open(a, O_RDONLY | O_CLOEXEC); if (x < 0) return -1;
    int y = open(b, O_WRONLY | O_CREAT | O_CLOEXEC | (f & (1 << 17) ? O_EXCL : O_TRUNC), 0644); if (y < 0) { int e = errno; close(x); FALLITO(e); }
    int r = m_fcopyfile(x, y, s, f), e = errno; close(x); if (close(y) && !r) return -1; if (!r && f & 4) attributi_copia(a, b); errno = r ? e : 0; return r;
}
static void *m_copystate(void) { return calloc(1, 64); }
static int m_copystate_get(void *s, u32 what, void *out) { if (what != 8) FALLITO(EINVAL); *(long *)out = *(long *)s; return 0; }
static int m_copystate_free(void *s) { free(s); return 0; }

// ---------------- memoria ----------------

static void *m_mmap(void *a, size_t n, int p, int f, int fd, off_t o) {
    int l = (f & 0x13) | (f & 0x40 ? MAP_NORESERVE : 0) | (f & 0x1000 ? MAP_ANONYMOUS : 0);
    return mmap(a, n, p & 7, l | (p ? 0 : MAP_NORESERVE), f & 0x1000 ? -1 : fd, o);
}
static int m_madvise(void *a, size_t n, int v) { return madvise(a, n, v <= 4 ? v : v == 5 || v == 7 ? 8 : 0), 0; }
static int m_msync(void *a, size_t n, int f) { return msync(a, n, (f & 3) | (f & 16 ? MS_SYNC : 0)); }
static void m_bzero(void *p, size_t n) { memset(p, 0, n); }
static void m_pattern(u8 *d, const void *p, size_t n, size_t k) { while (n) { size_t c = n < k ? n : k; memcpy(d, p, c); d += c; n -= c; } }
static void m_pattern4(void *d, const void *p, size_t n) { m_pattern(d, p, n, 4); }
static void m_pattern8(void *d, const void *p, size_t n) { m_pattern(d, p, n, 8); }
static void m_pattern16(void *d, const void *p, size_t n) { m_pattern(d, p, n, 16); }
static void *m_zone(void) { static u64 z[32]; return z; }
static void *m_zmalloc(void *z, size_t n) { (void)z; return malloc(n); }
static void *m_zcalloc(void *z, size_t a, size_t b) { (void)z; return calloc(a, b); }
static void *m_zrealloc(void *z, void *p, size_t n) { (void)z; return realloc(p, n); }
static void *m_zmemalign(void *z, size_t a, size_t n) { (void)z; return memalign(a, n); }
static void m_zfree(void *z, void *p) { (void)z; free(p); }
static void *m_reallocf(void *p, size_t n) { void *r = realloc(p, n); if (!r) free(p); return r; }

// ---------------- processore, sistema, tempo ----------------

static u64 m_abs(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000000ull + t.tv_nsec; }
static int m_timebase(u32 *t) { t[0] = t[1] = 1; return 0; }
static int clk(int c) { return c == 0 ? CLOCK_REALTIME : c == 12 ? CLOCK_PROCESS_CPUTIME_ID : c == 16 ? CLOCK_THREAD_CPUTIME_ID : CLOCK_MONOTONIC; }
static int m_clock_gettime(int c, struct timespec *t) { return clock_gettime(clk(c), t); }
static int m_clock_getres(int c, struct timespec *t) { return clock_getres(clk(c), t); }
static u64 m_clock_ns(int c) { struct timespec t; clock_gettime(clk(c), &t); return t.tv_sec * 1000000000ull + t.tv_nsec; }
static int m_setitimer(int w, const struct itimerval *n, struct itimerval *o) { struct itimerval l; if (n) { l.it_interval = tv(&n->it_interval); l.it_value = tv(&n->it_value); } return setitimer(w, n ? &l : 0, o); }
static int m_select(int n, fd_set *r, fd_set *w, fd_set *e, struct timeval *t) { struct timeval l; if (t) l = tv(t); return select(n, r, w, e, t ? &l : 0); }
static int m_uname(char *u) {
    memset(u, 0, 1280); struct utsname l; uname(&l);
    strcpy(u, "Darwin"); snprintf(u + 256, 256, "%s", l.nodename); strcpy(u + 512, "22.6.0"); strcpy(u + 768, "Darwin Kernel Version 22.6.0 (Wolmuti OS)"); strcpy(u + 1024, "x86_64"); return 0;
}
static int esce(const void *v, size_t n, void *o, size_t *on) {
    if (!on) return 0;
    if (!o) { *on = n; return 0; }
    if (*on < n) { if (n == 8 && *on == 4) n = 4; else { memcpy(o, v, *on); FALLITO(ENOMEM); } }
    memcpy(o, v, n); *on = n; return 0;
}
static int cpu(const char *n) {
    __builtin_cpu_init();
#define C(a, b) if (!strcmp(n, a)) return !!__builtin_cpu_supports(b)
    C("avx1_0", "avx"); C("avx2_0", "avx2"); C("sse4_2", "sse4.2"); C("sse4_1", "sse4.1"); C("supplementalsse3", "ssse3"); C("sse3", "sse3"); C("sse2", "sse2"); C("sse", "sse"); C("fma", "fma"); C("bmi1", "bmi"); C("bmi2", "bmi2"); C("aes", "aes"); C("avx512f", "avx512f"); C("avx512bw", "avx512bw"); C("avx512vl", "avx512vl"); C("avx512dq", "avx512dq");
    return !strcmp(n, "x86_64") || !strcmp(n, "floatingpoint") || !strcmp(n, "mmx");
}
static int m_sysctlbyname(const char *n, void *o, size_t *on, void *nw, size_t nn) {
    (void)nw; (void)nn; const char *s = 0; long v = -1; int wide = 0;
    if (!strcmp(n, "kern.ostype")) s = "Darwin"; else if (!strcmp(n, "kern.osrelease")) s = "22.6.0"; else if (!strcmp(n, "kern.osproductversion")) s = "13.6"; else if (!strcmp(n, "kern.osversion")) s = "22G120";
    else if (!strcmp(n, "kern.version")) s = "Darwin Kernel Version 22.6.0 (Wolmuti OS)"; else if (!strcmp(n, "hw.machine")) s = "x86_64"; else if (!strcmp(n, "hw.model")) s = "WolmutiOS"; else if (!strcmp(n, "machdep.cpu.brand_string")) s = "x86-64";
    if (!strcmp(n, "kern.hostname")) { static char h[256]; gethostname(h, 256); s = h; }
    if (s) return esce(s, strlen(s) + 1, o, on);
    if (!strcmp(n, "hw.ncpu") || !strcmp(n, "hw.logicalcpu") || !strcmp(n, "hw.logicalcpu_max") || !strcmp(n, "hw.physicalcpu") || !strcmp(n, "hw.physicalcpu_max") || !strcmp(n, "hw.activecpu") || !strcmp(n, "machdep.cpu.core_count") || !strcmp(n, "machdep.cpu.thread_count")) v = get_nprocs();
    else if (!strcmp(n, "hw.memsize")) { struct sysinfo i; sysinfo(&i); v = i.totalram * i.mem_unit; wide = 1; }
    else if (!strcmp(n, "hw.pagesize")) { v = 4096; wide = 1; } else if (!strcmp(n, "hw.cachelinesize")) { v = 64; wide = 1; } else if (!strcmp(n, "hw.l1dcachesize")) { v = 32768; wide = 1; } else if (!strcmp(n, "hw.l2cachesize")) { v = 1 << 20; wide = 1; } else if (!strcmp(n, "hw.l3cachesize")) { v = 8 << 20; wide = 1; }
    else if (!strcmp(n, "hw.packages")) v = 1; else if (!strcmp(n, "hw.cputype")) v = 7; else if (!strcmp(n, "hw.byteorder")) v = 1234; else if (!strcmp(n, "kern.argmax")) v = 1 << 20; else if (!strcmp(n, "kern.maxfilesperproc") || !strcmp(n, "kern.maxfiles")) v = 1024; else if (!strcmp(n, "kern.ipc.somaxconn")) v = 128; else if (!strcmp(n, "sysctl.proc_translated")) v = 0;
    else if (!strncmp(n, "hw.optional.", 12)) v = cpu(n + 12);
    if (v < 0) FALLITO(ENOENT);
    int i = v; return wide ? esce(&v, 8, o, on) : esce(&i, 4, o, on);
}
static int m_sysctl(int *m, u32 k, void *o, size_t *on, void *nw, size_t nn) {
    if (k == 2) {
        static const struct { int a, b; const char *n; } t[] = { { 1, 1, "kern.ostype" }, { 1, 2, "kern.osrelease" }, { 1, 4, "kern.version" }, { 1, 8, "kern.argmax" }, { 1, 10, "kern.hostname" }, { 1, 65, "kern.osversion" }, { 6, 1, "hw.machine" }, { 6, 2, "hw.model" }, { 6, 3, "hw.ncpu" }, { 6, 4, "hw.byteorder" }, { 6, 7, "hw.pagesize" }, { 6, 16, "hw.cachelinesize" }, { 6, 24, "hw.memsize" }, { 6, 25, "hw.activecpu" } };
        for (unsigned i = 0; i < sizeof t / sizeof *t; i++) if (t[i].a == m[0] && t[i].b == m[1]) return m_sysctlbyname(t[i].n, o, on, nw, nn);
    }
    FALLITO(ENOENT);
}
static long m_sysconf(int n) {
    static const short t[][2] = { { 1, _SC_ARG_MAX }, { 2, _SC_CHILD_MAX }, { 3, _SC_CLK_TCK }, { 4, _SC_NGROUPS_MAX }, { 5, _SC_OPEN_MAX }, { 15, _SC_LINE_MAX }, { 29, _SC_PAGESIZE }, { 56, _SC_IOV_MAX }, { 57, _SC_NPROCESSORS_CONF }, { 58, _SC_NPROCESSORS_ONLN }, { 70, _SC_GETGR_R_SIZE_MAX }, { 71, _SC_GETPW_R_SIZE_MAX }, { 72, _SC_HOST_NAME_MAX }, { 93, _SC_THREAD_STACK_MIN }, { 200, _SC_PHYS_PAGES } };
    for (unsigned i = 0; i < sizeof t / sizeof *t; i++) if (t[i][0] == n) return sysconf(t[i][1]);
    FALLITO(EINVAL);
}
static long pc(int n) { return n == 1 ? 32000 : n == 4 ? 255 : n == 5 ? 1024 : n == 6 ? 512 : n == 11 ? 0 : n == 18 ? 64 : -1; }
static long m_pathconf(const char *p, int n) { (void)p; return pc(n); }
static long m_fpathconf(int p, int n) { (void)p; return pc(n); }
static size_t m_confstr(int n, char *b, size_t k) { const char *s = n == 65537 || n == 65538 ? "/tmp/" : n == 1 ? "/usr/bin:/bin:/usr/sbin:/sbin" : 0; if (!s) { errno = EINVAL; return 0; } if (b && k) snprintf(b, k, "%s", s); return strlen(s) + 1; }
static int rs(int r) { return r == 5 ? RLIMIT_AS : r == 6 ? RLIMIT_MEMLOCK : r == 7 ? RLIMIT_NPROC : r == 8 ? RLIMIT_NOFILE : r; }
#define INF ((1ull << 63) - 1)
static int m_getrlimit(int r, struct rlimit *l) { int e = getrlimit(rs(r & 0xFFF), l); if (!e) { if (l->rlim_cur > INF) l->rlim_cur = INF; if (l->rlim_max > INF) l->rlim_max = INF; } return e; }
static int m_setrlimit(int r, const struct rlimit *l) { struct rlimit x = *l; if (x.rlim_cur == INF) x.rlim_cur = RLIM_INFINITY; if (x.rlim_max == INF) x.rlim_max = RLIM_INFINITY; return setrlimit(rs(r & 0xFFF), &x); }
static int m_getrusage(int w, struct rusage *u) { int r = getrusage(w, u); u->ru_maxrss *= 1024; return r; }
struct m_passwd { char *name, *pw; u32 uid, gid; long change; char *cls, *gecos, *dir, *shell; long expire; int fields; };
static struct m_passwd *pw(const struct passwd *p, struct m_passwd *m) { if (!p) return 0; *m = (struct m_passwd){ p->pw_name, p->pw_passwd, p->pw_uid, p->pw_gid, 0, "", p->pw_gecos, p->pw_dir, p->pw_shell, 0, 0 }; return m; }
static struct m_passwd spw;
static void *m_getpwuid(uid_t u) { return pw(getpwuid(u), &spw); }
static void *m_getpwnam(const char *n) { return pw(getpwnam(n), &spw); }
static int m_getpwuid_r(uid_t u, struct m_passwd *m, char *b, size_t n, void **r) { struct passwd p, *q; int e = getpwuid_r(u, &p, b, n, &q); *r = pw(q, m); return l2m(e); }
static int m_getpwnam_r(const char *u, struct m_passwd *m, char *b, size_t n, void **r) { struct passwd p, *q; int e = getpwnam_r(u, &p, b, n, &q); *r = pw(q, m); return l2m(e); }
static int m_random(void *p, size_t n) { arc4random_buf(p, n); return 0; }
static int m_pidpath(int pid, char *b, u32 n) { if (pid == getpid()) return snprintf(b, n, "%s", eseguibile); char p[64]; snprintf(p, 64, "/proc/%d/exe", pid); ssize_t r = readlink(p, b, n - 1); if (r > 0) b[r] = 0; return r > 0 ? r : 0; }

// ---------------- terminale ----------------

struct m_termios { u64 i, o, c, l; u8 cc[20]; u64 is, os; };
static const u32 ti[][2] = { { 1, IGNBRK }, { 2, BRKINT }, { 4, IGNPAR }, { 8, PARMRK }, { 0x10, INPCK }, { 0x20, ISTRIP }, { 0x40, INLCR }, { 0x80, IGNCR }, { 0x100, ICRNL }, { 0x200, IXON }, { 0x400, IXOFF }, { 0x800, IXANY }, { 0x2000, IMAXBEL }, { 0x4000, IUTF8 }, { 0, 0 } };
static const u32 to[][2] = { { 1, OPOST }, { 2, ONLCR }, { 0x10, OCRNL }, { 0x20, ONOCR }, { 0x40, ONLRET }, { 0, 0 } };
static const u32 tc[][2] = { { 0x100, CS6 }, { 0x200, CS7 }, { 0x400, CSTOPB }, { 0x800, CREAD }, { 0x1000, PARENB }, { 0x2000, PARODD }, { 0x4000, HUPCL }, { 0x8000, CLOCAL }, { 0, 0 } };
static const u32 tl[][2] = { { 2, ECHOE }, { 4, ECHOK }, { 8, ECHO }, { 0x10, ECHONL }, { 0x40, ECHOCTL }, { 1, ECHOKE }, { 0x80, ISIG }, { 0x100, ICANON }, { 0x400, IEXTEN }, { 0x400000, TOSTOP }, { 0x80000000u, NOFLSH }, { 0, 0 } };
static const u8 tcc[20] = { VEOF, VEOL, VEOL2, VERASE, VWERASE, VKILL, VREPRINT, 255, VINTR, VQUIT, VSUSP, 255, VSTART, VSTOP, VLNEXT, VDISCARD, VMIN, VTIME, 255, 255 };
static u32 verso(const u32 (*t)[2], u32 v, int from) { u32 r = 0; for (; t[0][0]; t++) if ((v & t[0][from]) == t[0][from]) r |= t[0][!from]; return r; }
static int m_tcgetattr(int fd, struct m_termios *m) {
    struct termios l; if (tcgetattr(fd, &l)) return -1;
    memset(m, 0, sizeof *m); m->i = verso(ti, l.c_iflag, 1); m->o = verso(to, l.c_oflag, 1); m->c = verso(tc, l.c_cflag, 1); m->l = verso(tl, l.c_lflag, 1); m->is = m->os = 38400;
    for (int k = 0; k < 20; k++) m->cc[k] = tcc[k] == 255 ? 255 : l.c_cc[tcc[k]];
    return 0;
}
static int m_tcsetattr(int fd, int w, const struct m_termios *m) {
    struct termios l; if (tcgetattr(fd, &l)) return -1;
    l.c_iflag = verso(ti, m->i, 0); l.c_oflag = verso(to, m->o, 0); l.c_lflag = verso(tl, m->l, 0); l.c_cflag = (l.c_cflag & CBAUD) | verso(tc, m->c, 0);
    for (int k = 0; k < 20; k++) if (tcc[k] != 255) l.c_cc[tcc[k]] = m->cc[k];
    return tcsetattr(fd, w & 3, &l);
}
static void m_cfmakeraw(struct m_termios *m) { m->i &= ~0x5EFull; m->o &= ~1ull; m->l &= ~0x598ull; m->c = (m->c & ~0x1300ull) | 0x300; m->cc[16] = 1; m->cc[17] = 0; }
static u64 m_speed(const struct m_termios *m) { return m->os; }
static int m_setspeed(struct m_termios *m, u64 s) { m->is = m->os = s; return 0; }
static int m_ioctl(int fd, u64 c, ...) {
    va_list ap; va_start(ap, c); void *a = va_arg(ap, void *); va_end(ap);
    switch ((u32)c) {
    case 0x40087468: return ioctl(fd, TIOCGWINSZ, a);
    case 0x80087467: return ioctl(fd, TIOCSWINSZ, a);
    case 0x40487413: return m_tcgetattr(fd, a);
    case 0x80487414: case 0x80487415: case 0x80487416: return m_tcsetattr(fd, (u32)c - 0x80487414, a);
    case 0x4004667F: return ioctl(fd, FIONREAD, a);
    case 0x8004667E: return ioctl(fd, FIONBIO, a);
    case 0x20006601: return ioctl(fd, FIOCLEX);
    case 0x20006602: return ioctl(fd, FIONCLEX);
    case 0x20007461: return ioctl(fd, TIOCSCTTY, 0);
    case 0x20007471: return ioctl(fd, TIOCNOTTY);
    case 0x40047477: return ioctl(fd, TIOCGPGRP, a);
    case 0x80047476: return ioctl(fd, TIOCSPGRP, a);
    }
    FALLITO(ENOTTY);
}

// ---------------- testo ----------------

static struct { char magic[8], enc[32]; void *f[2]; int invalid; u32 type[256]; int low[256], up[256]; u64 ext[8]; } __attribute__((packed, aligned(16))) rune;
static u32 tipo(int c) {
    if (c < 0) return 0;
    if (c < 256) return rune.type[c];
    u32 r = 0; if (iswalpha(c)) r |= 0x100; if (iswgraph(c)) r |= 0x800; if (iswlower(c)) r |= 0x1000; if (iswupper(c)) r |= 0x8000; if (iswpunct(c)) r |= 0x2000; if (iswspace(c)) r |= 0x4000; if (iswprint(c)) r |= 0x40000; return r;
}
static int m_maskrune(int c, u64 m) { return tipo(c) & m; }
static u64 m_runetype(int c) { return tipo(c); }
static int m_tolower(int c) { return c >= 0 && c < 256 ? rune.low[c] : (int)towlower(c); }
static int m_toupper(int c) { return c >= 0 && c < 256 ? rune.up[c] : (int)towupper(c); }
static int m_mb(void) { return MB_CUR_MAX; }
static int catg(int c) { static const int t[] = { LC_ALL, LC_COLLATE, LC_CTYPE, LC_MONETARY, LC_NUMERIC, LC_TIME, LC_MESSAGES }; return c >= 0 && c < 7 ? t[c] : LC_ALL; }
static char *m_setlocale(int c, const char *l) { return setlocale(catg(c), l); }
static char *m_langinfo(int i) { return i == 0 ? "UTF-8" : i == 50 ? "." : ""; }

struct m_regex { int magic; size_t nsub; const char *end; regex_t *g; };
static int m_regcomp(struct m_regex *r, const char *p, int f) { r->g = calloc(1, sizeof(regex_t)); int e = regcomp(r->g, p, (f & 3) | (f & 4 ? REG_NOSUB : 0) | (f & 8 ? REG_NEWLINE : 0)); r->nsub = r->g->re_nsub; if (e) { free(r->g); r->g = 0; } return e; }
static int m_regexec(const struct m_regex *r, const char *s, size_t n, long (*m)[2], int f) { regmatch_t l[64]; if (n > 64) n = 64; for (size_t i = 0; i < n && f & 4; i++) { l[i].rm_so = m[i][0]; l[i].rm_eo = m[i][1]; } int e = regexec(r->g, s, n, l, f & 7); for (size_t i = 0; !e && i < n; i++) { m[i][0] = l[i].rm_so; m[i][1] = l[i].rm_eo; } return e; }
static void m_regfree(struct m_regex *r) { if (r->g) { regfree(r->g); free(r->g); r->g = 0; } }
static size_t m_regerror(int e, const struct m_regex *r, char *b, size_t n) { return regerror(e, r ? r->g : 0, b, n); }
static char *m_fgetln(FILE *f, size_t *n) { static __thread char *l; static __thread size_t c; ssize_t r = getline(&l, &c, f); if (r < 0) return 0; *n = r; return l; }
static char *m_strnstr(const char *h, const char *n, size_t l) { size_t k = strlen(n); for (; l >= k && *h; h++, l--) if (!strncmp(h, n, k)) return (char *)h; return k ? 0 : (char *)h; }
struct qr { void *a; int (*f)(void *, const void *, const void *); };
static int qrc(const void *a, const void *b, void *x) { struct qr *q = x; return q->f(q->a, a, b); }
static void m_qsort_r(void *b, size_t n, size_t s, void *a, int (*f)(void *, const void *, const void *)) { struct qr q = { a, f }; qsort_r(b, n, s, qrc, &q); }

// ---------------- processi ----------------

static int m_sa_init(void **a) { *a = calloc(1, sizeof(posix_spawnattr_t)); return posix_spawnattr_init(*a); }
static int m_sa_destroy(void **a) { free(*a); *a = 0; return 0; }
static int m_sa_flags(void **a, short f) { return posix_spawnattr_setflags(*a, f & 15); }
static int m_sa_pgroup(void **a, pid_t p) { return posix_spawnattr_setpgroup(*a, p); }
static int m_sa_sigdef(void **a, const u32 *s) { sigset_t l; set_l(*s, &l); return posix_spawnattr_setsigdefault(*a, &l); }
static int m_sa_sigmask(void **a, const u32 *s) { sigset_t l; set_l(*s, &l); return posix_spawnattr_setsigmask(*a, &l); }
static int m_fa_init(void **a) { *a = calloc(1, sizeof(posix_spawn_file_actions_t)); return posix_spawn_file_actions_init(*a); }
static int m_fa_destroy(void **a) { posix_spawn_file_actions_destroy(*a); free(*a); *a = 0; return 0; }
static int m_fa_dup2(void **a, int x, int y) { return posix_spawn_file_actions_adddup2(*a, x, y); }
static int m_fa_close(void **a, int x) { return posix_spawn_file_actions_addclose(*a, x); }
static int m_fa_open(void **a, int x, const char *p, int f, mode_t m) { return posix_spawn_file_actions_addopen(*a, x, p, fl_l(f), m); }
static int m_fa_chdir(void **a, const char *p) { return posix_spawn_file_actions_addchdir_np(*a, p); }
static int m_fa_inherit(void **a, int x) { return posix_spawn_file_actions_adddup2(*a, x, x); }
static int m_spawn(pid_t *p, const char *f, void **fa, void **sa, char *const *v, char *const *e) { return l2m(posix_spawn(p, f, fa ? *fa : 0, sa ? *sa : 0, v, e)); }
static int m_spawnp(pid_t *p, const char *f, void **fa, void **sa, char *const *v, char *const *e) { return l2m(posix_spawnp(p, f, fa ? *fa : 0, sa ? *sa : 0, v, e)); }

// ---------------- kqueue sopra epoll ----------------

struct kev { u64 ident; short filter; u16 flags; u32 fflags; long data; void *udata; };
struct voce { u64 ident; short filter; u16 flags; u32 fflags; void *udata; int fd, on; long due; struct voce *next; };
struct coda { int fd; pthread_mutex_t mu; struct voce *v; struct coda *next; };
static struct coda *code; static pthread_mutex_t mu_code = PTHREAD_MUTEX_INITIALIZER;
static int m_kqueue(void) {
    int fd = epoll_create1(EPOLL_CLOEXEC); if (fd < 0) return fd;
    pthread_mutex_lock(&mu_code); struct coda *q = code; while (q && q->fd != fd) q = q->next;
    if (!q) { q = calloc(1, sizeof *q); pthread_mutex_init(&q->mu, 0); q->fd = fd; q->next = code; code = q; }
    while (q->v) { struct voce *n = q->v->next; free(q->v); q->v = n; }
    pthread_mutex_unlock(&mu_code); return fd;
}
static struct coda *trova_coda(int fd) { pthread_mutex_lock(&mu_code); struct coda *q = code; while (q && q->fd != fd) q = q->next; pthread_mutex_unlock(&mu_code); return q; }
static struct voce *trova_voce(struct coda *q, u64 id, short f) { for (struct voce *v = q->v; v; v = v->next) if (v->ident == id && v->filter == f) return v; return 0; }
static int aggiorna(struct coda *q, u64 id) {
    struct voce *r = trova_voce(q, id, -1), *w = trova_voce(q, id, -2); struct epoll_event e = { .data.u64 = id << 1 };
    if (r && r->on) e.events |= EPOLLIN | EPOLLRDHUP | (r->flags & 0x20 ? EPOLLET : 0);
    if (w && w->on) e.events |= EPOLLOUT | (w->flags & 0x20 ? EPOLLET : 0);
    if (!e.events) { epoll_ctl(q->fd, EPOLL_CTL_DEL, id, 0); errno = 0; return 0; }
    if (!epoll_ctl(q->fd, EPOLL_CTL_MOD, id, &e)) return 0;
    if (errno == ENOENT) { errno = 0; return epoll_ctl(q->fd, EPOLL_CTL_ADD, id, &e) ? errno : 0; }
    return errno;
}
static void togli(struct coda *q, struct voce *x) { for (struct voce **p = &q->v; *p; p = &(*p)->next) if (*p == x) { *p = x->next; if (x->fd >= 0) close(x->fd); free(x); return; } }
static int cambia(struct coda *q, const struct kev *k) {
    struct voce *v = trova_voce(q, k->ident, k->filter); int f = k->filter;
    if (f == -4 || f == -5 || f == -6 || f == -3 || f == -8 || f < -10 || f == -9) return EOPNOTSUPP;
    // Un numero di file chiuso e riaperto: le vecchie voci non valgono piu', EV_ADD le riscrive.
    if (k->flags & 2) { if (!v) return ENOENT; v->on = 0; if (f == -1 || f == -2) aggiorna(q, k->ident); togli(q, v); return 0; }
    if (!v) { if (!(k->flags & 1)) return ENOENT; v = calloc(1, sizeof *v); v->ident = k->ident; v->filter = f; v->fd = -1; v->on = 1; v->next = q->v; q->v = v; }
    if (k->flags & 1) { v->flags = k->flags & 0x30; v->udata = k->udata; }
    if (k->flags & 4) v->on = 1;
    if (k->flags & 8) v->on = 0;
    if (f == -1 || f == -2) { int e = aggiorna(q, k->ident); if (e && k->flags & 1) togli(q, v); return e; }
    if (v->fd < 0) {
        v->fd = f == -10 ? eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK) : timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
        struct epoll_event e = { .events = EPOLLIN, .data.u64 = (u64)v | 1 }; epoll_ctl(q->fd, EPOLL_CTL_ADD, v->fd, &e);
    }
    if (f == -10 && k->fflags & 0x01000000) { u64 one = 1; v->fflags = k->fflags & 0xFFFFFF; ssize_t r = write(v->fd, &one, 8); (void)r; }
    if (f == -7 && k->flags & 1) {
        long n = k->data * (k->fflags & 1 ? 1000000000L : k->fflags & 2 ? 1000L : k->fflags & 4 ? 1L : 1000000L); if (n < 1) n = 1;
        struct itimerspec t = { .it_value = { n / 1000000000, n % 1000000000 } }; if (!(k->flags & 0x10)) t.it_interval = t.it_value; timerfd_settime(v->fd, 0, &t, 0);
    }
    return 0;
}
static int m_kevent(int kq, const struct kev *ch, int nch, struct kev *out, int nout, const struct timespec *t) {
    struct coda *q = trova_coda(kq); if (!q) FALLITO(EBADF);
    int n = 0; pthread_mutex_lock(&q->mu);
    for (int i = 0; i < nch; i++) {
        struct kev c = ch[i]; int e = cambia(q, &c);
        if (e || c.flags & 0x40) { if (n < nout) { c.flags = 0x4000; c.data = l2m(e); out[n++] = c; } else if (e) { pthread_mutex_unlock(&q->mu); FALLITO(e); } }
    }
    pthread_mutex_unlock(&q->mu); errno = 0;
    if (n || !nout) return n;
    long end = t ? (long)m_abs() + t->tv_sec * 1000000000L + t->tv_nsec : 0;
    for (;;) {
        struct epoll_event ev[64]; long left = t ? (end - (long)m_abs() + 999999) / 1000000 : -1; if (t && left < 0) left = 0; if (left > 1 << 30) left = 1 << 30;
        int r = epoll_wait(kq, ev, nout / 2 > 64 ? 64 : nout < 2 ? 1 : nout / 2, left); if (r < 0) return -1;
        pthread_mutex_lock(&q->mu);
        for (int i = 0; i < r; i++) {
            u32 e = ev[i].events; u64 d = ev[i].data.u64;
            if (d & 1) {
                struct voce *v = q->v; while (v && (u64)v != (d & ~1ull)) v = v->next;
                u64 c = 0; if (!v || read(v->fd, &c, 8) != 8 || !v->on) continue;
                out[n++] = (struct kev){ v->ident, v->filter, v->flags, v->filter == -10 ? v->fflags : 0, v->filter == -7 ? (long)c : 0, v->udata };
                if (v->flags & 0x10) togli(q, v);
                continue;
            }
            int fd = d >> 1; struct voce *a = trova_voce(q, fd, -1), *b = trova_voce(q, fd, -2); int av = 0, once = 0;
            if (a && a->on && e & (EPOLLIN | EPOLLRDHUP | EPOLLHUP | EPOLLERR)) { ioctl(fd, FIONREAD, &av); out[n++] = (struct kev){ fd, -1, a->flags | (e & (EPOLLRDHUP | EPOLLHUP) ? 0x8000 : 0), 0, av, a->udata }; if (a->flags & 0x10) { togli(q, a); once = 1; } }
            if (b && b->on && n < nout && e & (EPOLLOUT | EPOLLHUP | EPOLLERR)) { out[n++] = (struct kev){ fd, -2, b->flags | (e & (EPOLLHUP | EPOLLERR) ? 0x8000 : 0), 0, 4096, b->udata }; if (b->flags & 0x10) { togli(q, b); once = 1; } }
            if (once) aggiorna(q, fd);
        }
        pthread_mutex_unlock(&q->mu); errno = 0;
        if (n || (t && (long)m_abs() >= end)) return n;
    }
}

// ---------------- dyld e varie ----------------

static char ***m_nsenviron(void) { return &environ; }
static int g_argc; static char **g_argv; static const char *progname;
static int *m_nsargc(void) { return &g_argc; }
static char ***m_nsargv(void) { return &g_argv; }
static const char **m_nsprogname(void) { return &progname; }
static const char *m_getprogname(void) { return progname; }
static void m_setprogname(const char *n) { progname = n; }
static int m_exepath(char *b, u32 *n) { u32 k = strlen(eseguibile) + 1; if (*n < k) { *n = k; return -1; } strcpy(b, eseguibile); return 0; }
static void *m_dlopen(const char *p, int m) { (void)m; return apri_libreria(p); }
static void *m_dlsym(void *h, const char *n) { return simbolo_di(h, n); }
static const char *m_dlerror(void) { return "non trovato"; }
struct m_dlinfo { const char *f; void *b; const char *s; void *a; };
static int m_dladdr(void *a, struct m_dlinfo *i) { for (int k = immagini() - 1; k >= 0; k--) if (a >= immagine_testa(k)) { *i = (struct m_dlinfo){ immagine_nome(k), immagine_testa(k), 0, 0 }; return 1; } return 0; }
static void m_assert(const char *f, const char *file, int line, const char *e) { fprintf(stderr, "Assertion failed: (%s), function %s, file %s, line %d.\n", e, f, file, line); abort(); }
static void m_stackfail(void) { fprintf(stderr, "osu-mac: stack\n"); abort(); }
extern int __cxa_thread_atexit_impl(void (*)(void *), void *, void *);
extern void *__dso_handle;
static void m_tlv_atexit(void (*f)(void *), void *o) { __cxa_thread_atexit_impl(f, o, &__dso_handle); }
static int m_atexit(void (*f)(void)) { return atexit(f); }
static int kfail(void) { return 5; }
// Porte Mach quanto basta a un thread che aspetta di essere svegliato (mach_msg con una coda per porta).
#define NPORTE 256
static struct porta { int usata, n; unsigned char *msg[16]; unsigned lun[16]; } porte[NPORTE];
static pthread_mutex_t porte_mu = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t porte_c = PTHREAD_COND_INITIALIZER;
static struct porta *porta_di(u32 nome) { return nome >= 0x2000 && nome < 0x2000 + NPORTE && porte[nome - 0x2000].usata ? &porte[nome - 0x2000] : 0; }
static int m_port_allocate(u32 task, u32 diritto, u32 *nome) {
    pthread_mutex_lock(&porte_mu);
    for (int i = 0; i < NPORTE; i++) if (!porte[i].usata) { porte[i].usata = 1; porte[i].n = 0; *nome = 0x2000 + i; pthread_mutex_unlock(&porte_mu); return 0; }
    pthread_mutex_unlock(&porte_mu); return 3;   // KERN_NO_SPACE
}
static int m_port_destroy(u32 task, u32 nome) {
    pthread_mutex_lock(&porte_mu); struct porta *p = porta_di(nome);
    if (p) { for (int i = 0; i < p->n; i++) free(p->msg[i]); p->usata = 0; p->n = 0; }
    pthread_mutex_unlock(&porte_mu); return 0;
}
static int m_port_mod_refs(u32 task, u32 nome, u32 diritto, int delta) { return diritto == 1 && delta < 0 ? m_port_destroy(task, nome) : 0; }
static int m_mach_msg(u32 *h, int opz, u32 manda, u32 ricevi, u32 da, u32 attesa_ms, u32 avviso) {
    if (opz & 1) {   // MACH_SEND_MSG: h[2] e' la porta di arrivo
        pthread_mutex_lock(&porte_mu); struct porta *p = porta_di(h[2]);
        if (!p) { pthread_mutex_unlock(&porte_mu); return 0x10000003; }                      // MACH_SEND_INVALID_DEST
        if (p->n == 16) { pthread_mutex_unlock(&porte_mu); return 0x10000004; }               // MACH_SEND_TIMED_OUT: coda piena
        p->msg[p->n] = malloc(manda ? manda : 24); memcpy(p->msg[p->n], h, manda); p->lun[p->n++] = manda;
        pthread_cond_broadcast(&porte_c); pthread_mutex_unlock(&porte_mu);
    }
    if (opz & 2) {   // MACH_RCV_MSG
        struct timespec fino; clock_gettime(CLOCK_REALTIME, &fino);
        fino.tv_sec += attesa_ms / 1000; fino.tv_nsec += (attesa_ms % 1000) * 1000000L; if (fino.tv_nsec >= 1000000000L) { fino.tv_sec++; fino.tv_nsec -= 1000000000L; }
        pthread_mutex_lock(&porte_mu); struct porta *p;
        for (;;) {
            p = porta_di(da); if (!p) { pthread_mutex_unlock(&porte_mu); return 0x10004002; }  // MACH_RCV_INVALID_NAME
            if (p->n) break;
            if (opz & 0x100) { if (pthread_cond_timedwait(&porte_c, &porte_mu, &fino)) { pthread_mutex_unlock(&porte_mu); return 0x10004003; } }   // MACH_RCV_TIMED_OUT
            else pthread_cond_wait(&porte_c, &porte_mu);
        }
        unsigned l = p->lun[0] < ricevi ? p->lun[0] : ricevi; memcpy(h, p->msg[0], l); free(p->msg[0]);
        memmove(p->msg, p->msg + 1, sizeof p->msg - sizeof p->msg[0]); memmove(p->lun, p->lun + 1, sizeof p->lun - sizeof p->lun[0]); p->n--;
        if (l >= 16) { u32 t = h[2]; h[2] = h[3]; h[3] = t; h[1] = l; }
        pthread_mutex_unlock(&porte_mu);
    }
    return 0;
}
static u32 m_threadport(void) { return gettid(); }
struct dd { double a, b; }; struct ff { float a, b; };
static struct dd m_sincos(double x) { struct dd r; sincos(x, &r.a, &r.b); return r; }
static struct ff m_sincosf(float x) { struct ff r; sincosf(x, &r.a, &r.b); return r; }
extern void m_chkstk(void);
__asm__(".text\n.globl m_chkstk\nm_chkstk:\n ret\n");
static long m_kbind(void) { m_stackfail(); return 0; }

static void *f_in, *f_out, *f_err; static u64 guardia; static u32 task_self = 0x103; static u64 pagina = 4096; static int optreset;
static int mb_cur = 6; static u64 vuoto[32];

void prepara_sistema(int argc, char **argv, char **envp, const char *exe) {
    (void)envp; snprintf(eseguibile, sizeof eseguibile, "%s", exe); g_argc = argc; g_argv = argv; const char *s = strrchr(exe, '/'); progname = strdup(s ? s + 1 : exe);
    f_in = stdin; f_out = stdout; f_err = stderr; ssize_t r = getrandom(&guardia, 8, 0); (void)r;
    memcpy(rune.magic, "RuneMagA", 8); strcpy(rune.enc, "UTF-8"); rune.invalid = 0xFFFD;
    for (int c = 0; c < 256; c++) {
        rune.low[c] = c < 128 ? tolower(c) : c; rune.up[c] = c < 128 ? toupper(c) : c; if (c > 127) continue;
        u32 t = 0; if (isalpha(c)) t |= 0x100; if (iscntrl(c)) t |= 0x200; if (isdigit(c)) t |= 0x400 | (c - '0'); if (isgraph(c)) t |= 0x800; if (islower(c)) t |= 0x1000; if (ispunct(c)) t |= 0x2000; if (isspace(c)) t |= 0x4000; if (isupper(c)) t |= 0x8000;
        if (isxdigit(c)) t |= 0x10000 | (isdigit(c) ? c - '0' : (c | 32) - 'a' + 10);
        if (isblank(c)) t |= 0x20000; if (isprint(c)) t |= 0x40000;
        rune.type[c] = t;
    }
    errno = 0;
}

#define F(n, f) { n, (void *)(f) }
const struct nome funzioni[] = {
    F("__error", m_error), F("strerror", m_strerror), F("strerror_r", m_strerror_r), F("perror", m_perror),
    F("pthread_key_create", m_key_create), F("pthread_key_delete", m_key_delete), F("pthread_getspecific", m_getspecific), F("pthread_setspecific", m_setspecific),
    F("pthread_create", m_pthread_create), F("pthread_join", m_join), F("pthread_attr_setdetachstate", m_attr_setdetach), F("pthread_attr_getdetachstate", m_attr_getdetach), F("pthread_attr_setstacksize", m_attr_setstack),
    F("pthread_get_stackaddr_np", m_stackaddr), F("pthread_get_stacksize_np", m_stacksize), F("pthread_setname_np", m_setname), F("pthread_threadid_np", m_threadid), F("pthread_main_np", m_main_np), F("pthread_mach_thread_np", m_threadport),
    F("_ZNSt3__15mutex4lockEv", x_lock), F("_ZNSt3__15mutex6unlockEv", x_unlock), F("_ZNSt3__15mutex8try_lockEv", x_try), F("_ZNSt3__15mutexD1Ev", x_niente), F("_ZNSt3__15mutexD2Ev", x_niente),
    F("_ZNSt3__115recursive_mutex4lockEv", x_lock), F("_ZNSt3__115recursive_mutex6unlockEv", x_unlock), F("_ZNSt3__115recursive_mutex8try_lockEv", x_try), F("_ZNSt3__115recursive_mutexC1Ev", x_ric), F("_ZNSt3__115recursive_mutexC2Ev", x_ric),
    F("_ZNSt3__115recursive_mutexD1Ev", x_niente), F("_ZNSt3__115recursive_mutexD2Ev", x_niente), F("_ZNSt3__118condition_variable10notify_allEv", x_tutti), F("_ZNSt3__118condition_variable10notify_oneEv", x_uno),
    F("_ZNSt3__118condition_variable4waitERNS_11unique_lockINS_5mutexEEE", x_wait), F("_ZNSt3__118condition_variableD1Ev", x_niente), F("_ZNSt3__118condition_variableD2Ev", x_niente),
    F("_ZNSt3__118condition_variable15__do_timed_waitERNS_11unique_lockINS_5mutexEEENS_6chrono10time_pointINS5_12system_clockENS5_8durationIxNS_5ratioILl1ELl1000000000EEEEEEE", x_wait_fino),
    F("_ZNSt3__119__shared_mutex_baseC1Ev", s_init), F("_ZNSt3__119__shared_mutex_baseC2Ev", s_init), F("_ZNSt3__119__shared_mutex_base4lockEv", s_lock), F("_ZNSt3__119__shared_mutex_base8try_lockEv", s_try), F("_ZNSt3__119__shared_mutex_base6unlockEv", s_unlock),
    F("_ZNSt3__119__shared_mutex_base11lock_sharedEv", s_leggi), F("_ZNSt3__119__shared_mutex_base15try_lock_sharedEv", s_try_leggi), F("_ZNSt3__119__shared_mutex_base13unlock_sharedEv", s_fine_leggi),
    F("_ZNSt3__117__assoc_sub_state9set_valueEv", f_pronto), F("_ZNSt3__117__assoc_sub_state12__make_readyEv", f_make), F("_ZNSt3__117__assoc_sub_state13set_exceptionESt13exception_ptr", f_errore), F("_ZNSt3__117__assoc_sub_state10__sub_waitERNS_11unique_lockINS_5mutexEEE", f_sotto),
    F("_ZNSt3__117__assoc_sub_state4waitEv", f_wait), F("_ZNSt3__117__assoc_sub_state4copyEv", f_copy),
    F("pthread_mutex_init", m_mutex_init), F("pthread_mutex_destroy", m_mutex_destroy), F("pthread_mutex_lock", m_mutex_lock), F("pthread_mutex_trylock", m_mutex_trylock), F("pthread_mutex_unlock", m_mutex_unlock),
    F("pthread_mutexattr_init", m_mattr_init), F("pthread_mutexattr_destroy", m_mattr_destroy), F("pthread_mutexattr_settype", m_mattr_settype), F("pthread_mutexattr_setpshared", zero), F("pthread_mutexattr_setpolicy_np", zero), F("pthread_mutexattr_setprotocol", zero),
    F("pthread_cond_init", m_cond_init), F("pthread_cond_destroy", zero), F("pthread_cond_wait", m_cond_wait), F("pthread_cond_timedwait", m_cond_timedwait), F("pthread_cond_timedwait_relative_np", m_cond_rel), F("pthread_cond_signal", m_cond_signal), F("pthread_cond_broadcast", m_cond_broadcast), F("pthread_condattr_init", zero), F("pthread_condattr_destroy", zero), F("pthread_condattr_setpshared", zero),
    F("pthread_rwlock_init", m_rw_init), F("pthread_rwlock_destroy", m_rw_destroy), F("pthread_rwlock_rdlock", m_rw_rd), F("pthread_rwlock_wrlock", m_rw_wr), F("pthread_rwlock_tryrdlock", m_rw_tryrd), F("pthread_rwlock_trywrlock", m_rw_trywr), F("pthread_rwlock_unlock", m_rw_un), F("pthread_once", m_once),
    F("pthread_set_qos_class_self_np", zero), F("pthread_attr_set_qos_class_np", zero), F("pthread_setschedparam", zero), F("pthread_attr_setschedpolicy", zero), F("pthread_attr_setschedparam", zero),
    F("os_unfair_lock_lock", m_unfair_lock), F("os_unfair_lock_lock_with_options", m_unfair_lock), F("os_unfair_lock_trylock", m_unfair_try), F("os_unfair_lock_unlock", m_unfair_unlock), F("OSSpinLockLock", m_unfair_lock), F("OSSpinLockUnlock", m_unfair_unlock), F("OSSpinLockTry", m_unfair_try),
    F("dispatch_semaphore_create", m_sem_create), F("dispatch_semaphore_signal", m_sem_signal), F("dispatch_semaphore_wait", m_sem_wait), F("dispatch_time", m_dispatch_time), F("dispatch_release", m_dispatch_release), F("dispatch_retain", m_dispatch_retain),
    F("sigaction", m_sigaction), F("signal", m_signal), F("sigaltstack", m_sigaltstack), F("sigprocmask", m_sigprocmask), F("pthread_sigmask", m_pthread_sigmask), F("sigemptyset", m_sigemptyset), F("sigfillset", m_sigfillset), F("sigaddset", m_sigaddset), F("sigdelset", m_sigdelset), F("sigismember", m_sigismember), F("sigsuspend", m_sigsuspend), F("sigwait", m_sigwait), F("sigpending", m_sigpending),
    F("kill", m_kill), F("killpg", m_killpg), F("raise", m_raise), F("pthread_kill", m_pthread_kill), F("strsignal", m_strsignal), F("wait4", m_wait4), F("waitpid", m_waitpid), F("wait", m_wait),
    F("open", m_open), F("openat", m_openat), F("fcntl", m_fcntl), F("stat", v_stat), F("lstat", v_lstat), F("fstat", v_fstat), F("stat$INODE64", m_stat), F("lstat$INODE64", m_lstat), F("fstat$INODE64", m_fstat), F("fstatat", m_fstatat), F("stat64", m_stat), F("lstat64", m_lstat), F("fstat64", m_fstat), F("fstatat64", m_fstatat),
    F("unlinkat", m_unlinkat), F("mkdirat", m_mkdirat), F("faccessat", m_faccessat), F("fchmodat", m_fchmodat), F("fchownat", m_fchownat), F("renameat", m_renameat), F("linkat", m_linkat), F("symlinkat", m_symlinkat), F("readlinkat", m_readlinkat), F("renamex_np", m_renamex), F("renameatx_np", m_renameatx),
    F("utimensat", m_utimensat), F("futimens", m_futimens), F("utimes", m_utimes), F("futimes", m_futimes), F("lseek", m_lseek),
    F("opendir", m_opendir), F("fdopendir", m_fdopendir), F("closedir", m_closedir), F("dirfd", m_dirfd), F("rewinddir", m_rewinddir), F("telldir", m_telldir), F("seekdir", m_seekdir), F("readdir", v_readdir), F("readdir$INODE64", m_readdir), F("readdir_r", m_readdir_r),
    F("statfs", v_statfs), F("statfs$INODE64", m_statfs), F("fstatfs$INODE64", m_fstatfs), F("fstatfs", m_fstatfs), F("statfs64", m_statfs), F("fstatfs64", m_fstatfs), F("statvfs", m_statvfs), F("fstatvfs", m_fstatvfs),
    F("OSAtomicCompareAndSwap32", atom_cas32), F("OSAtomicCompareAndSwap32Barrier", atom_cas32), F("OSAtomicAdd32", atom_add32), F("OSAtomicAdd32Barrier", atom_add32), F("OSAtomicIncrement32", atom_inc32), F("OSAtomicIncrement32Barrier", atom_inc32), F("OSAtomicDecrement32", atom_dec32), F("OSAtomicDecrement32Barrier", atom_dec32), F("OSAtomicCompareAndSwap64", atom_cas64), F("OSAtomicCompareAndSwap64Barrier", atom_cas64), F("OSAtomicAdd64", atom_add64), F("OSAtomicAdd64Barrier", atom_add64), F("OSAtomicIncrement64", atom_inc64), F("OSAtomicIncrement64Barrier", atom_inc64), F("OSAtomicDecrement64", atom_dec64), F("OSAtomicDecrement64Barrier", atom_dec64), F("OSAtomicCompareAndSwapInt", atom_cas32), F("OSAtomicCompareAndSwapIntBarrier", atom_cas32), F("OSAtomicCompareAndSwapLong", atom_cas64), F("OSAtomicCompareAndSwapLongBarrier", atom_cas64), F("OSAtomicCompareAndSwapPtr", atom_cas64), F("OSAtomicCompareAndSwapPtrBarrier", atom_cas64), F("OSAtomicOr32", atom_or), F("OSAtomicOr32Barrier", atom_or), F("OSAtomicOr32Orig", atom_oro), F("OSAtomicOr32OrigBarrier", atom_oro), F("OSAtomicAnd32", atom_and), F("OSAtomicAnd32Barrier", atom_and), F("OSAtomicAnd32Orig", atom_ando), F("OSAtomicAnd32OrigBarrier", atom_ando), F("OSAtomicXor32", atom_xor), F("OSAtomicXor32Barrier", atom_xor), F("OSAtomicXor32Orig", atom_xoro), F("OSAtomicXor32OrigBarrier", atom_xoro), F("OSAtomicTestAndSet", atom_set), F("OSAtomicTestAndSetBarrier", atom_set), F("OSAtomicTestAndClear", atom_clr), F("OSAtomicTestAndClearBarrier", atom_clr), F("OSMemoryBarrier", atom_barriera),
    F("getxattr", m_getxattr), F("fgetxattr", m_fgetxattr), F("listxattr", m_listxattr), F("flistxattr", m_flistxattr), F("setxattr", m_setxattr), F("fsetxattr", m_fsetxattr), F("removexattr", m_removexattr), F("fremovexattr", m_fremovexattr), F("rename", m_rename_a), F("unlink", m_unlink_a), F("chflags", zero), F("fchflags", zero), F("lchflags", zero), F("getattrlist", non_qui), F("fgetattrlist", non_qui), F("setattrlist", non_qui), F("fsetattrlist", non_qui), F("getattrlistbulk", non_qui),
    F("clonefile", non_qui), F("fclonefileat", non_qui), F("clonefileat", non_qui), F("copyfile", m_copyfile), F("fcopyfile", m_fcopyfile), F("copyfile_state_alloc", m_copystate), F("copyfile_state_free", m_copystate_free), F("copyfile_state_get", m_copystate_get),
    F("mmap", m_mmap), F("madvise", m_madvise), F("posix_madvise", zero), F("msync", m_msync), F("__bzero", m_bzero), F("bzero", m_bzero), F("memset_pattern4", m_pattern4), F("memset_pattern8", m_pattern8), F("memset_pattern16", m_pattern16), F("malloc_size", malloc_usable_size), F("malloc_good_size", zero), F("reallocf", m_reallocf),
    F("malloc_default_zone", m_zone), F("malloc_default_purgeable_zone", m_zone), F("malloc_create_zone", m_zone), F("malloc_zone_from_ptr", m_zone), F("malloc_zone_malloc", m_zmalloc), F("malloc_zone_calloc", m_zcalloc), F("malloc_zone_realloc", m_zrealloc), F("malloc_zone_memalign", m_zmemalign), F("malloc_zone_free", m_zfree), F("malloc_set_zone_name", zero), F("malloc_zone_register", zero), F("malloc_zone_unregister", zero),
    F("mach_absolute_time", m_abs), F("mach_continuous_time", m_abs), F("mach_approximate_time", m_abs), F("mach_timebase_info", m_timebase), F("clock_gettime", m_clock_gettime), F("clock_getres", m_clock_getres), F("clock_gettime_nsec_np", m_clock_ns), F("setitimer", m_setitimer), F("select", m_select),
    F("uname", m_uname), F("sysctl", m_sysctl), F("sysctlbyname", m_sysctlbyname), F("sysconf", m_sysconf), F("pathconf", m_pathconf), F("fpathconf", m_fpathconf), F("confstr", m_confstr), F("getrlimit", m_getrlimit), F("setrlimit", m_setrlimit), F("getrusage", m_getrusage), F("issetugid", zero),
    F("getpwuid", m_getpwuid), F("getpwnam", m_getpwnam), F("getpwuid_r", m_getpwuid_r), F("getpwnam_r", m_getpwnam_r), F("CCRandomGenerateBytes", m_random), F("proc_pidpath", m_pidpath), F("proc_pidinfo", zero), F("proc_regionfilename", zero), F("proc_listpids", zero),
    F("tcgetattr", m_tcgetattr), F("tcsetattr", m_tcsetattr), F("cfmakeraw", m_cfmakeraw), F("cfgetospeed", m_speed), F("cfgetispeed", m_speed), F("cfsetspeed", m_setspeed), F("cfsetospeed", m_setspeed), F("cfsetispeed", m_setspeed), F("ioctl", m_ioctl),
    F("_DefaultRuneLocale", &rune), F("_CurrentRuneLocale", &(void *){ 0 }), F("__maskrune", m_maskrune), F("___runetype", m_runetype), F("__tolower", m_tolower), F("__toupper", m_toupper), F("___tolower", m_tolower), F("___toupper", m_toupper), F("___mb_cur_max", m_mb), F("__mb_cur_max", &mb_cur), F("setlocale", m_setlocale), F("nl_langinfo", m_langinfo),
    F("regcomp", m_regcomp), F("regexec", m_regexec), F("regfree", m_regfree), F("regerror", m_regerror), F("fgetln", m_fgetln), F("strnstr", m_strnstr), F("qsort_r", m_qsort_r),
    F("posix_spawnattr_init", m_sa_init), F("posix_spawnattr_destroy", m_sa_destroy), F("posix_spawnattr_setflags", m_sa_flags), F("posix_spawnattr_setpgroup", m_sa_pgroup), F("posix_spawnattr_setsigdefault", m_sa_sigdef), F("posix_spawnattr_setsigmask", m_sa_sigmask), F("posix_spawnattr_setbinpref_np", zero),
    F("posix_spawn_file_actions_init", m_fa_init), F("posix_spawn_file_actions_destroy", m_fa_destroy), F("posix_spawn_file_actions_adddup2", m_fa_dup2), F("posix_spawn_file_actions_addclose", m_fa_close), F("posix_spawn_file_actions_addopen", m_fa_open), F("posix_spawn_file_actions_addchdir_np", m_fa_chdir), F("posix_spawn_file_actions_addinherit_np", m_fa_inherit), F("posix_spawn", m_spawn), F("posix_spawnp", m_spawnp),
    F("kqueue", m_kqueue), F("kevent", m_kevent),
    F("_NSGetEnviron", m_nsenviron), F("_NSGetArgc", m_nsargc), F("_NSGetArgv", m_nsargv), F("_NSGetProgname", m_nsprogname), F("getprogname", m_getprogname), F("setprogname", m_setprogname), F("_NSGetExecutablePath", m_exepath),
    F("dlopen", m_dlopen), F("dlsym", m_dlsym), F("dlclose", zero), F("dlerror", m_dlerror), F("dladdr", m_dladdr), F("_dyld_image_count", immagini), F("_dyld_get_image_name", immagine_nome), F("_dyld_get_image_header", immagine_testa), F("_dyld_get_image_vmaddr_slide", immagine_scarto), F("_dyld_register_func_for_add_image", zero), F("_dyld_register_func_for_remove_image", zero), F("dyld_stub_binder", m_kbind), F("_tlv_bootstrap", m_kbind), F("_tlv_atexit", m_tlv_atexit), F("atexit", m_atexit),
    F("__assert_rtn", m_assert), F("__stack_chk_fail", m_stackfail), F("__stack_chk_guard", &guardia), F("___chkstk_darwin", m_chkstk), F("__chkstk_darwin", m_chkstk), F("__stdinp", &f_in), F("__stdoutp", &f_out), F("__stderrp", &f_err), F("optreset", &optreset),
    F("mach_task_self_", &task_self), F("vm_page_size", &pagina), F("vm_kernel_page_size", &pagina), F("mach_vm_region", kfail), F("mach_vm_region_recurse", kfail), F("task_info", kfail), F("thread_info", kfail), F("thread_policy_set", zero), F("host_statistics", kfail), F("host_statistics64", kfail), F("host_processor_info", kfail), F("mach_host_self", m_threadport), F("mach_thread_self", m_threadport), F("mach_port_deallocate", zero), F("mach_port_allocate", m_port_allocate), F("mach_port_insert_right", zero), F("mach_port_set_attributes", zero), F("mach_port_get_attributes", kfail), F("mach_port_destroy", m_port_destroy), F("mach_port_mod_refs", m_port_mod_refs), F("mach_msg", m_mach_msg),
    F("notify_is_valid_token", zero), F("notify_register_check", kfail), F("xpc_date_create_from_current", zero), F("_os_log_default", vuoto), F("os_log_create", zero), F("os_log_type_enabled", zero), F("_os_log_impl", zero), F("asl_log", zero), F("sandbox_init", zero),
    F("__sincos_stret", m_sincos), F("__sincosf_stret", m_sincosf), F("__sincospi_stret", 0), F("__exp10", exp10), F("__exp10f", exp10f), F("sranddev", zero), F("srandomdev", zero), F("sem_open", non_qui), F("sysctlnametomib", niente),
    { 0, 0 }
};
