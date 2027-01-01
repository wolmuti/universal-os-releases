// Canali con nome (named pipe) e operazioni in sospeso (OVERLAPPED) sui canali.
// Un canale con nome e' un socket Unix nella cartella privata dell'utente: a flusso per i canali a byte, a pacchetti per quelli a messaggi.
#include "osu.h"
enum { S_RECV = 45, S_SEND = 44, S_ACC4 = 288, S_BIND = 49, S_LISTEN = 50, S_CONN = 42, S_SOPT = 54, S_GOPT = 55, DW = 0x40, NOSIG = 0x4000, MSGMAX = 262144 };
typedef struct Ascolto { struct Ascolto *next; int fd, refs, msg; u64 id; char p[90]; } Ascolto;
struct Tubo { Ascolto *as; int msg, rmsg, ov, srv; u8 *r; int rn, ra; };
typedef struct Op { struct Op *next; Obj *o; int tipo; u8 *b; DWORD n, k; LPOVERLAPPED ov; HANDLE ev; } Op; enum { ATTENDI, LEGGI, SCRIVI };
static Ascolto *g_as; static Op *g_op; static Lock tl; static int g_sv = -1;

static const WCHAR *nome_tubo(const WCHAR *n) { // la parte dopo \\server\pipe, o 0
    if ((n[0] != '\\' && n[0] != '/') || (n[1] != '\\' && n[1] != '/')) return 0; n += 2; while (*n && *n != '\\' && *n != '/') n++;
    if (!*n || _wcsnicmp(n + 1, L"pipe", 4) || (n[5] != '\\' && n[5] != '/')) return 0; return n[6] ? n + 6 : 0;
}
static const WCHAR *nome_cassetta(const WCHAR *n) { if (n[0] != '\\' || n[1] != '\\') return 0; n += 2; while (*n && *n != '\\') n++; return *n && !_wcsnicmp(n + 1, L"mailslot\\", 9) && n[10] ? n + 1 : 0; }
int e_tubo(LPCWSTR n) { return nome_tubo(n) != 0 || nome_cassetta(n) != 0; }
static u64 percorso(const WCHAR *n, char *o) { u64 h = 14695981039346656037ull; for (; *n; n++) h = (h ^ lowW(*n)) * 1099511628211ull; int k = sfA(o, 60, "/dev/shm/osu-%u", (u32)sys0(102)); sys2(S_MKDIR, P(o), 0700); sfA(o + k, 30, "/tubo-%08x%08x", (u32)(h >> 32), (u32)h); return h; }
static int sock(int msg) { int fd = (int)sys3(S_SOCKET, 1, (msg ? 5 : 1) | 0x80000, 0); int z = MSGMAX * 2; if (fd >= 0) { sc(S_SOPT, fd, 1, 7, P(&z), 4, 0); sc(S_SOPT, fd, 1, 8, P(&z), 4, 0); } return fd; }
static int indirizzo(u8 *a, const char *p) { memset(a, 0, 110); a[0] = 1; strcpy((char *)a + 2, p); return (int)strlen(p) + 3; }

static i64 stato(DWORD e) { switch (e) { case 0: return 0; case ERROR_OPERATION_ABORTED: return (LONG)0xC0000120; case ERROR_BROKEN_PIPE: return (LONG)0xC000014B; case ERROR_MORE_DATA: return (LONG)0x80000005; case ERROR_HANDLE_EOF: return (LONG)0xC0000011; } return (LONG)(0xC0070000 | e); }
static DWORD errore(ULONG_PTR s) { switch ((u32)s) { case 0: return 0; case 0x103: return ERROR_IO_INCOMPLETE; case 0xC0000120: return ERROR_OPERATION_ABORTED; case 0xC000014B: return ERROR_BROKEN_PIPE; case 0x80000005: return ERROR_MORE_DATA; case 0xC0000011: return ERROR_HANDLE_EOF; } return (u32)s >> 16 == 0xC007 ? (u32)s & 0xFFFF : (u32)s >> 30 == 3 ? ERROR_GEN_FAILURE : 0; }
// Segna finita un'operazione: numeri, evento, porta di completamento, chi aspetta.
int ex_fine(LPOVERLAPPED ov, DWORD n, DWORD err);
void ov_fine(Obj *o, LPOVERLAPPED ov, DWORD n, DWORD err) {
    HANDLE ev = ov->hEvent; volatile LONG *w = (volatile LONG *)&ov->Internal; ov->InternalHigh = n; __sync_synchronize(); ov->Internal = (ULONG_PTR)stato(err); fwake(w, 0x7fffffff);
    if (ex_fine(ov, n, err)) return;   // ReadFileEx/WriteFileEx: la fine arriva al thread come chiamata accodata
    if ((ULONG_PTR)ev & ~(ULONG_PTR)1) SetEvent((HANDLE)((ULONG_PTR)ev & ~(ULONG_PTR)1)); if (o && o->iocp && !((ULONG_PTR)ev & 1)) porta_manda(o->iocp, n, o->chiave, ov, err);
}
// Un tentativo che non aspetta mai (o che aspetta, se fl non ha DW): -1 = non ancora, altrimenti l'errore di Windows.
static int leggi(Obj *o, u8 *b, DWORD n, DWORD *k, int fl) {
    struct Tubo *t = o->tu; *k = 0; if (o->fd < 0) return ERROR_PIPE_LISTENING;
    if (!t->rn && t->msg) { if (!t->r) t->r = xmalloc(MSGMAX); i64 r; do r = sc(S_RECV, o->fd, P(t->r), MSGMAX, fl, 0, 0); while (r == -4); if (r == -11) return -1; if (r <= 0) return ERROR_BROKEN_PIPE; t->ra = 0; t->rn = (int)r; }
    if (t->rn) { int q = MINI((int)n, t->rn); memcpy(b, t->r + t->ra, q); t->ra += q; t->rn -= q; *k = q; if (t->rn && t->rmsg) return ERROR_MORE_DATA; return 0; }
    if (!n) return 0; i64 r; do r = sc(S_RECV, o->fd, P(b), n, fl, 0, 0); while (r == -4); if (r == -11) return -1; if (r <= 0) return ERROR_BROKEN_PIPE; *k = (DWORD)r; return 0;
}
static int scrivi(Obj *o, const u8 *b, DWORD n, DWORD *k, int fl) {
    if (o->fd < 0) return ERROR_PIPE_LISTENING; if (o->tu->msg && n > MSGMAX) return ERROR_INVALID_PARAMETER;
    while (*k < n) { i64 r = sc(S_SEND, o->fd, P(b + *k), n - *k, fl | NOSIG, 0, 0); if (r == -4) continue; if (r == -11) return -1; if (r <= 0) return r == -32 || r == -104 ? ERROR_NO_DATA : ERROR_BROKEN_PIPE; *k += (DWORD)r; } return 0;
}
static int attendi(Obj *o, int fl) { if (o->fd >= 0) return ERROR_PIPE_CONNECTED; KPoll p = { o->tu->as->fd, 1, 0 }; i64 r = sys3(S_POLL, P(&p), 1, fl ? 0 : ~0ull); if (r <= 0) return -1; r = sys4(S_ACC4, o->tu->as->fd, 0, 0, 0x80000); if (r == -11 || r == -4 || r == -103) return -1; if (r < 0) return ERROR_GEN_FAILURE; o->fd = (int)r; return 0; }

static DWORD WINAPI servizio(void *x) { // un solo thread aspetta per tutte le operazioni in sospeso
    KPoll *p = 0; int c = 0;
    for (;;) {
        int n = 1; lock(&tl); for (Op *q = g_op; q; q = q->next) n++; if (n > c) { c = n + 16; p = xrealloc(p, c * sizeof *p); }
        p[0] = (KPoll) { g_sv, 1, 0 }; n = 1; for (Op *q = g_op; q; q = q->next) p[n++] = (KPoll) { q->tipo == ATTENDI ? q->o->tu->as->fd : q->o->fd, q->tipo == SCRIVI ? 4 : 1, 0 }; unlock(&tl);
        sys3(S_POLL, P(p), n, ~0ull); u64 v; if (p[0].rev) sys3(S_READ, g_sv, P(&v), 8);
        lock(&tl); for (Op **l = &g_op; *l;) { Op *q = *l; int e = q->tipo == ATTENDI ? attendi(q->o, DW) : q->tipo == LEGGI ? leggi(q->o, q->b, q->n, &q->k, DW) : scrivi(q->o, q->b, q->n, &q->k, DW); if (e < 0) { l = &q->next; continue; } *l = q->next; ov_fine(q->o, q->ov, q->k, e); xfree(q); } unlock(&tl);
    }
}
static BOOL sospendi(Obj *o, int tipo, const void *b, DWORD n, DWORD k, LPOVERLAPPED ov) { // con tl preso
    if (g_sv < 0) { g_sv = (int)sys2(S_EVENTFD2, 0, 0x80800); CloseHandle(CreateThread(0, 65536, servizio, 0, 0, 0)); }
    Op *q = xalloc(sizeof *q); q->o = o; q->tipo = tipo; q->b = (u8 *)b; q->n = n; q->k = k; q->ov = ov; Op **l = &g_op; while (*l) l = &(*l)->next; *l = q; u64 v = 1; sys3(S_WRITE, g_sv, P(&v), 8); unlock(&tl); FAIL(ERROR_IO_PENDING, FALSE);
}
static void inizia(LPOVERLAPPED ov) { ov->Internal = 0x103; ov->InternalHigh = 0; HANDLE e = (HANDLE)((ULONG_PTR)ov->hEvent & ~(ULONG_PTR)1); if (e) ResetEvent(e); }
static int occupato(Obj *o, int tipo) { for (Op *q = g_op; q; q = q->next) if (q->o == o && q->tipo == tipo) return 1; return 0; } // le letture finiscono nell'ordine in cui sono state chieste
BOOL tubo_leggi(Obj *o, void *b, DWORD n, LPDWORD got, LPOVERLAPPED ov) {
    DWORD k = 0; int e; if (ov) inizia(ov);
    if (ov && o->tu->ov) { lock(&tl); e = occupato(o, LEGGI) ? -1 : leggi(o, b, n, &k, DW); if (e < 0) return sospendi(o, LEGGI, b, n, 0, ov); unlock(&tl); } else { e = leggi(o, b, n, &k, 0); if (e < 0) e = ERROR_SEM_TIMEOUT; }
    if (got) *got = k; if (ov) ov_fine(o, ov, k, e); if (e) FAIL(e, FALSE); return TRUE;
}
BOOL tubo_scrivi(Obj *o, const void *b, DWORD n, LPDWORD put, LPOVERLAPPED ov) {
    DWORD k = 0; int e; if (ov) inizia(ov);
    if (ov && o->tu->ov) { lock(&tl); e = occupato(o, SCRIVI) ? -1 : scrivi(o, b, n, &k, DW); if (e < 0) return sospendi(o, SCRIVI, b, n, k, ov); unlock(&tl); } else e = scrivi(o, b, n, &k, 0);
    if (put) *put = k; if (ov) ov_fine(o, ov, k, e); if (e) FAIL(e, FALSE); return TRUE;
}
static int annulla(Obj *o, LPOVERLAPPED ov) { int n = 0; lock(&tl); for (Op **l = &g_op; *l;) { Op *q = *l; if (q->o != o || ov && q->ov != ov) { l = &q->next; continue; } *l = q->next; ov_fine(q->o, q->ov, q->k, ERROR_OPERATION_ABORTED); xfree(q); n++; } unlock(&tl); return n; }
void tubo_chiudi(Obj *o) { // da odrop, prima di chiudere il descrittore
    annulla(o, 0); struct Tubo *t = o->tu; o->tu = 0; lock(&tl); Ascolto *a = t->as; if (a && !--a->refs) { Ascolto **l = &g_as; while (*l != a) l = &(*l)->next; *l = a->next; sys1(S_UNLINK, P(a->p)); sys1(S_CLOSE, a->fd); xfree(a); } unlock(&tl); xfree(t->r); xfree(t);
}

HANDLE WINAPI CreateNamedPipeW(LPCWSTR n, DWORD a, DWORD b, DWORD mx, DWORD d, DWORD e, DWORD f, LPSECURITY_ATTRIBUTES s) {
    const WCHAR *q = n ? nome_tubo(n) : 0; if (!q) FAIL(ERROR_INVALID_NAME, INVALID_HANDLE_VALUE); char p[90]; u64 id = percorso(q, p); int msg = !!(b & PIPE_TYPE_MESSAGE);
    lock(&tl); Ascolto *as = g_as; while (as && as->id != id) as = as->next;
    if (as && (a & FILE_FLAG_FIRST_PIPE_INSTANCE || (mx && mx < 255 && as->refs >= (int)mx))) { unlock(&tl); FAIL(a & FILE_FLAG_FIRST_PIPE_INSTANCE ? ERROR_ACCESS_DENIED : ERROR_PIPE_BUSY, INVALID_HANDLE_VALUE); }
    if (!as) {
        u8 in[112]; int l = indirizzo(in, p), fd = sock(msg); i64 r = sys3(S_BIND, fd, P(in), l);
        if (r == -98) { int c = sock(msg); i64 v = sys3(S_CONN, c, P(in), l); sys1(S_CLOSE, c); if (v == -111) { sys1(S_UNLINK, P(p)); r = sys3(S_BIND, fd, P(in), l); } } // rimasto da un programma chiuso male
        if (r >= 0) r = sys2(S_LISTEN, fd, 64); if (r < 0) { sys1(S_CLOSE, fd); unlock(&tl); FAIL(ERROR_ACCESS_DENIED, INVALID_HANDLE_VALUE); }
        as = xalloc(sizeof *as); as->fd = fd; as->msg = msg; as->id = id; strcpy(as->p, p); as->next = g_as; g_as = as;
    }
    as->refs++; unlock(&tl); struct Tubo *t = xalloc(sizeof *t); t->as = as; t->msg = as->msg; t->rmsg = !!(b & PIPE_READMODE_MESSAGE); t->ov = !!(a & FILE_FLAG_OVERLAPPED); t->srv = 1;
    Obj *o = onew(O_FILE); o->fd = -1; o->tu = t; HANDLE h = hnew(o); SetLastError(0); return h;
}
HANDLE WINAPI CreateNamedPipeA(LPCSTR n, DWORD a, DWORD b, DWORD c, DWORD d, DWORD e, DWORD f, LPSECURITY_ATTRIBUTES s) { WCHAR *w = A2W(n); HANDLE h = CreateNamedPipeW(w, a, b, c, d, e, f, s); DWORD x = GetLastError(); xfree(w); SetLastError(x); return h; }
// Mailslot: una cassetta di messaggi, cioe' un socket Unix a pacchetti senza collegamento. "\\*\mailslot" (tutta la rete) resta su questo computer.
static void attesa(int fd, DWORD t) { i64 v[2] = { t == MAILSLOT_WAIT_FOREVER ? 0 : t / 1000, t == MAILSLOT_WAIT_FOREVER ? 0 : t ? (i64)(t % 1000) * 1000 : 1 }; sc(S_SOPT, fd, 1, 20, P(v), 16, 0); }
static HANDLE cassetta(int fd) { struct Tubo *t = xalloc(sizeof *t); t->msg = 1; Obj *o = onew(O_FILE); o->fd = fd; o->tu = t; HANDLE h = hnew(o); SetLastError(0); return h; }
HANDLE WINAPI CreateMailslotW(LPCWSTR n, DWORD mx, DWORD t, LPSECURITY_ATTRIBUTES s) {
    const WCHAR *q = n ? nome_cassetta(n) : 0; if (!q) FAIL(ERROR_INVALID_NAME, INVALID_HANDLE_VALUE); char p[90]; percorso(q, p); u8 in[112]; int l = indirizzo(in, p), fd = (int)sys3(S_SOCKET, 1, 2 | 0x80000, 0); i64 r = sys3(S_BIND, fd, P(in), l);
    if (r == -98) { int c = (int)sys3(S_SOCKET, 1, 2 | 0x80000, 0); i64 v = sys3(S_CONN, c, P(in), l); sys1(S_CLOSE, c); if (v == -111) { sys1(S_UNLINK, P(p)); r = sys3(S_BIND, fd, P(in), l); } }
    if (r < 0) { sys1(S_CLOSE, fd); FAIL(ERROR_ALREADY_EXISTS, INVALID_HANDLE_VALUE); } attesa(fd, t); return cassetta(fd);
}
HANDLE WINAPI CreateMailslotA(LPCSTR n, DWORD m, DWORD t, LPSECURITY_ATTRIBUTES a) { WCHAR *w = A2W(n); HANDLE h = CreateMailslotW(w, m, t, a); DWORD x = GetLastError(); xfree(w); SetLastError(x); return h; }
BOOL WINAPI SetMailslotInfo(HANDLE h, DWORD t) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; attesa(o->fd, t); return TRUE; }
BOOL WINAPI GetMailslotInfo(HANDLE h, LPDWORD a, LPDWORD b, LPDWORD c, LPDWORD d) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; int k = 0; KPoll p = { o->fd, 1, 0 }; int c1 = sys3(S_POLL, P(&p), 1, 0) > 0; if (c1) sys3(S_IOCTL, o->fd, 0x541B, P(&k)); if (a) *a = 0; if (b) *b = c1 ? (DWORD)k : MAILSLOT_NO_MESSAGE; if (c) *c = c1; if (d) *d = MAILSLOT_WAIT_FOREVER; return TRUE; }
HANDLE tubo_apri(LPCWSTR n, DWORD fl) { // CreateFile su un canale
    const WCHAR *ca = nome_cassetta(n); if (ca) { char p[90]; percorso(ca, p); u8 in[112]; int l = indirizzo(in, p), fd = (int)sys3(S_SOCKET, 1, 2 | 0x80000, 0); if (sys3(S_CONN, fd, P(in), l) >= 0) return cassetta(fd); sys1(S_CLOSE, fd); if (n[2] == '*') return CreateFileW(L"NUL", GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0); FAIL(ERROR_FILE_NOT_FOUND, INVALID_HANDLE_VALUE); }
    char p[90]; percorso(nome_tubo(n), p); u8 in[112]; int l = indirizzo(in, p), msg = 0, fd = sock(0); i64 r = sys3(S_CONN, fd, P(in), l);
    if (r < 0 && r != -2 && r != -111) { sys1(S_CLOSE, fd); fd = sock(msg = 1); r = sys3(S_CONN, fd, P(in), l); } if (r < 0) { sys1(S_CLOSE, fd); if (r == -111) sys1(S_UNLINK, P(p)); /* nessuno ascolta piu': il tubo e' rimasto da un programma chiuso male, e WaitNamedPipe continuerebbe a dire che c'e' (OpenOffice ci girava all'infinito) */ FAIL(r == -11 ? ERROR_PIPE_BUSY : ERROR_FILE_NOT_FOUND, INVALID_HANDLE_VALUE); }
    struct Tubo *t = xalloc(sizeof *t); t->msg = msg; t->ov = !!(fl & FILE_FLAG_OVERLAPPED); Obj *o = onew(O_FILE); o->fd = fd; o->tu = t; HANDLE h = hnew(o); SetLastError(0); return h;
}
#define TUBO(R) Obj *o = hget(h, O_FILE); if (!o) return R; if (!o->tu) FAIL(ERROR_INVALID_FUNCTION, R)
BOOL WINAPI ConnectNamedPipe(HANDLE h, LPOVERLAPPED ov) {
    TUBO(FALSE); if (!o->tu->srv) FAIL(ERROR_INVALID_FUNCTION, FALSE); int e;
    if (ov && o->tu->ov) { inizia(ov); lock(&tl); e = attendi(o, DW); if (e < 0) return sospendi(o, ATTENDI, 0, 0, 0, ov); unlock(&tl); ov->Internal = 0; FAIL(e ? e : ERROR_PIPE_CONNECTED, FALSE); }
    e = attendi(o, DW); if (e >= 0) FAIL(e ? e : ERROR_PIPE_CONNECTED, FALSE); // l'altro capo si era collegato prima: Windows risponde cosi'
    while ((e = attendi(o, 0)) < 0); if (e) FAIL(e, FALSE); return TRUE;
}
BOOL WINAPI DisconnectNamedPipe(HANDLE h) { TUBO(FALSE); annulla(o, 0); int fd = o->fd; o->fd = -1; o->tu->rn = 0; if (fd >= 0) sys1(S_CLOSE, fd); return TRUE; }
BOOL WINAPI WaitNamedPipeW(LPCWSTR n, DWORD t) { const WCHAR *q = nome_tubo(n); char p[90]; KStat s; if (!q) FAIL(ERROR_INVALID_NAME, FALSE); percorso(q, p); if (sys2(S_STAT, P(p), P(&s)) < 0) FAIL(ERROR_FILE_NOT_FOUND, FALSE); return TRUE; }
BOOL WINAPI WaitNamedPipeA(LPCSTR n, DWORD t) { WCHAR *w = A2W(n); BOOL r = WaitNamedPipeW(w, t); DWORD x = GetLastError(); xfree(w); SetLastError(x); return r; }
BOOL WINAPI PeekNamedPipe(HANDLE h, LPVOID b, DWORD n, LPDWORD r, LPDWORD av, LPDWORD l) {
    Obj *o = hget(h, O_FILE); if (!o) return FALSE; int k = 0; if (r) *r = 0; if (av) *av = 0; if (l) *l = 0; if (o->fd < 0) FAIL(ERROR_BAD_PIPE, FALSE); struct Tubo *t = o->tu; if (t && t->rn) { k = t->rn; if (b) { DWORD q = MINI(n, (DWORD)k); memcpy(b, t->r + t->ra, q); if (r) *r = q; } if (l) *l = k; if (av) *av = k; return TRUE; }
    sys3(S_IOCTL, o->fd, 0x541B, P(&k)); KPoll p = { o->fd, 1, 0 }; sys3(S_POLL, P(&p), 1, 0);
    if (k && b && t) { i64 q = sc(S_RECV, o->fd, P(b), n, DW | 2, 0, 0); if (q > 0 && r) *r = (DWORD)q; } if (av) *av = k; if (l && t && t->msg) *l = k; if (!k && p.rev & 0x10) FAIL(ERROR_BROKEN_PIPE, FALSE); return TRUE;
}
BOOL WINAPI SetNamedPipeHandleState(HANDLE h, LPDWORD m, LPDWORD c, LPDWORD t) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; if (o->tu && m) o->tu->rmsg = o->tu->msg && *m & PIPE_READMODE_MESSAGE; return TRUE; }
BOOL WINAPI GetNamedPipeInfo(HANDLE h, LPDWORD f, LPDWORD a, LPDWORD b, LPDWORD c) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; if (f) *f = (o->tu && o->tu->srv ? PIPE_SERVER_END : 0) | (o->tu && o->tu->msg ? PIPE_TYPE_MESSAGE : 0); if (a) *a = 65536; if (b) *b = 65536; if (c) *c = PIPE_UNLIMITED_INSTANCES; return TRUE; }
BOOL WINAPI GetNamedPipeHandleStateW(HANDLE h, LPDWORD s, LPDWORD i, LPDWORD c, LPDWORD t, LPWSTR u, DWORD n) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; if (s) *s = o->tu && o->tu->rmsg ? PIPE_READMODE_MESSAGE : 0; if (i) *i = 1; if (u && n) *u = 0; return TRUE; }
static BOOL altro(HANDLE h, PULONG p) { TUBO(FALSE); u32 c[3] = { 0 }, l = 12; if (o->fd < 0 || sc(S_GOPT, o->fd, 1, 17, P(c), P(&l), 0) < 0) FAIL(ERROR_INVALID_FUNCTION, FALSE); *p = c[0]; return TRUE; }
BOOL WINAPI GetNamedPipeClientProcessId(HANDLE h, PULONG p) { return altro(h, p); } BOOL WINAPI GetNamedPipeServerProcessId(HANDLE h, PULONG p) { return altro(h, p); }
BOOL WINAPI TransactNamedPipe(HANDLE h, LPVOID a, DWORD n, LPVOID b, DWORD m, LPDWORD r, LPOVERLAPPED ov) { DWORD k; TUBO(FALSE); if (!tubo_scrivi(o, a, n, &k, 0)) return FALSE; return tubo_leggi(o, b, m, r, ov); }
BOOL WINAPI ImpersonateNamedPipeClient(HANDLE h) { return TRUE; }

BOOL WINAPI GetOverlappedResultEx(HANDLE h, LPOVERLAPPED ov, LPDWORD n, DWORD ms, BOOL al) {
    volatile LONG *w = (volatile LONG *)&ov->Internal; u64 fine = ms == INFINITE ? ~0ull : now_ns() + (u64)ms * 1000000;
    while (*w == 0x103) { u64 t = now_ns(); if (!ms) FAIL(ERROR_IO_INCOMPLETE, FALSE); if (t >= fine) FAIL(WAIT_TIMEOUT, FALSE); fwait(w, 0x103, fine == ~0ull ? ~0ull : fine - t); }
    *n = (DWORD)ov->InternalHigh; DWORD e = errore(ov->Internal); if (e) FAIL(e, FALSE); return TRUE;
}
BOOL WINAPI GetOverlappedResult(HANDLE h, LPOVERLAPPED ov, LPDWORD n, BOOL w) { return GetOverlappedResultEx(h, ov, n, w ? INFINITE : 0, FALSE); }
BOOL WINAPI CancelIoEx(HANDLE h, LPOVERLAPPED ov) { Obj *o = hget(h, 0); if (!o) return FALSE; if (!annulla(o, ov)) FAIL(ERROR_NOT_FOUND, FALSE); return TRUE; }
BOOL WINAPI CancelIo(HANDLE h) { Obj *o = hget(h, 0); if (!o) return FALSE; annulla(o, 0); return TRUE; }
