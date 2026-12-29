// Livello Windows di Universal OS: dichiarazioni comuni.
// Tutto il codice di questa cartella e' scritto per questo sistema; dalle intestazioni di
// mingw-w64 arrivano solo tipi, costanti e strutture pubbliche.
#pragma once
#define WIN32_LEAN_AND_MEAN
#define OEMRESOURCE
#define _WIN32_WINNT 0x0A00
#define _CRT_SECURE_NO_WARNINGS
// La libreria C e' nostra: niente dichiarazioni di quella di mingw.
#define _INC_CTYPE
#define _INC_STRING
#define _INC_STDLIB
#define _INC_STDIO
#define _MALLOC_H_
#define _INC_WCHAR
#define _INC_STRING_S
#define _INC_ERRNO
#define __STRALIGN_H_
#define _MM_MALLOC_H_INCLUDED
#define __STRALIGN_H_S_
#include <crtdefs.h>
typedef unsigned short wint_t_; 
#undef errno
#undef GetEnvironmentStrings
#include <windows.h>
#undef GetEnvironmentStrings
#undef CaptureStackBackTrace
#undef GetEnvironmentStringsA
#undef _rotl
#undef _rotr
#undef _lrotl
#undef _lrotr
#undef _rotl64
#undef _rotr64
#undef _rotwl
#undef _rotwr
#include <stdint.h>
#include <stdarg.h>
typedef uint8_t u8; typedef uint16_t u16; typedef uint32_t u32; typedef uint64_t u64;
typedef int64_t i64; typedef int32_t i32;
#define P(x) ((u64)(uintptr_t)(x))
#ifdef _WIN64
#define RVA64 1
#else
#define RVA64 0
#endif
#ifdef __aarch64__
#define ARM 1
static inline void fp_iniziale(void) { asm volatile("msr fpcr,xzr"); }
#else
#define ARM 0
static inline void fp_iniziale(void) { asm("fninit"); u32 mx = 0x1F80; asm("ldmxcsr %0" : : "m"(mx)); }
#endif
#define LEN(a) ((int)(sizeof(a) / sizeof((a)[0])))
#define MINI(a, b) ((a) < (b) ? (a) : (b))
#define MAXI(a, b) ((a) > (b) ? (a) : (b))

// ---- chiamate al kernel (sys.c)
i64 sc(int n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f);
#define sys0(n) sc(n, 0, 0, 0, 0, 0, 0)
#define sys1(n, a) sc(n, a, 0, 0, 0, 0, 0)
#define sys2(n, a, b) sc(n, a, b, 0, 0, 0, 0)
#define sys3(n, a, b, c) sc(n, a, b, c, 0, 0, 0)
#define sys4(n, a, b, c, d) sc(n, a, b, c, d, 0, 0)
enum { S_READ = 0, S_WRITE = 1, S_OPEN = 2, S_CLOSE = 3, S_STAT = 4, S_FSTAT = 5, S_POLL = 7, S_LSEEK = 8, S_MMAP = 9, S_MPROTECT = 10, S_MUNMAP = 11,
    S_SIGACTION = 13, S_SIGPROCMASK = 14, S_IOCTL = 16, S_PREAD = 17, S_PWRITE = 18, S_PIPE2 = 293, S_YIELD = 24, S_DUP = 32, S_NANOSLEEP = 35, S_GETPID = 39, S_SOCKET = 41,
    S_FORK = 57, S_VFORK = 58, S_EXECVE = 59, S_EXIT = 60, S_WAIT4 = 61, S_KILL = 62, S_FCNTL = 72, S_FSYNC = 74, S_FTRUNCATE = 77, S_CHDIR = 80, S_RENAME = 82, S_MKDIR = 83, S_RMDIR = 84, S_SYMLINK = 88,
    S_UNLINK = 87, S_CHMOD = 90, S_SYSINFO = 99, S_STATFS = 137, S_ARCH_PRCTL = 158, S_GETTID = 186, S_FUTEX = 202, S_SET_THREAD_AREA = 205, S_GETDENTS64 = 217, S_CLOCK_GETTIME = 228,
    S_EXIT_GROUP = 231, S_UTIMENSAT = 280, S_EVENTFD2 = 290, S_DUP2 = 33, S_GETRANDOM = 318, S_MEMFD = 319, S_CLONE = 56, S_MODIFY_LDT = 154 };
typedef struct { u64 dev, ino, nlink; u32 mode, uid, gid, pad; u64 rdev, size, blksize, blocks, at, atn, mt, mtn, ct, ctn; u64 r[3]; } KStat;
typedef struct { int fd; short ev, rev; } KPoll;
typedef struct { u64 s, ns; } KTime;

// ---- memoria e testo
void *xalloc(SIZE_T n); // azzerata
void *xmalloc(SIZE_T n);
void *xrealloc(void *p, SIZE_T n);
void xfree(void *p);
SIZE_T xsize(void *p);
void *memcpy(void *, const void *, size_t); void *memmove(void *, const void *, size_t); void *memset(void *, int, size_t); int memcmp(const void *, const void *, size_t);
size_t strlen(const char *); int strcmp(const char *, const char *); int strncmp(const char *, const char *, size_t); char *strcpy(char *, const char *); char *strcat(char *, const char *); char *strchr(const char *, int); char *strrchr(const char *, int); char *strstr(const char *, const char *);
int _stricmp(const char *, const char *); int _strnicmp(const char *, const char *, size_t);
size_t wcslen(const WCHAR *); int wcscmp(const WCHAR *, const WCHAR *); WCHAR *wcscpy(WCHAR *, const WCHAR *); WCHAR *wcscat(WCHAR *, const WCHAR *); WCHAR *wcschr(const WCHAR *, WCHAR); WCHAR *wcsrchr(const WCHAR *, WCHAR); WCHAR *wcsstr(const WCHAR *, const WCHAR *);
int _wcsicmp(const WCHAR *, const WCHAR *); int _wcsnicmp(const WCHAR *, const WCHAR *, size_t); int wcsncmp(const WCHAR *, const WCHAR *, size_t); WCHAR *wcsncpy(WCHAR *, const WCHAR *, size_t);
WCHAR lowW(WCHAR c); WCHAR upW(WCHAR c);
WCHAR *A2W(const char *s);      // ANSI -> UTF-16, da liberare
char *W2A(const WCHAR *s);      // UTF-16 -> ANSI, da liberare
WCHAR *U2W(const char *s);      // UTF-8 -> UTF-16
char *W2U(const WCHAR *s);      // UTF-16 -> UTF-8
int utf8_out(u32 c, char *o);
WCHAR *wdup(const WCHAR *s);
#define ISRES(p) (((ULONG_PTR)(p)) >> 16 == 0)
WCHAR *A2Wr(const char *s);     // come A2W, ma lascia passare i numeri di risorsa
#define FREEr(p) do { if (!ISRES(p)) xfree((void *)(p)); } while (0)
int outA(const WCHAR *w, char *o, int n); // copia limitata, restituisce i caratteri scritti

int fmtW(WCHAR *o, size_t cap, const WCHAR *f, va_list ap);
int fmtA(char *o, size_t cap, const char *f, va_list ap);
int sfA(char *o, size_t cap, const char *f, ...);
int sfW(WCHAR *o, size_t cap, const WCHAR *f, ...);
void logf_(const char *f, ...);
#define LOG(...) logf_(__VA_ARGS__)

// ---- oggetti
enum { O_FREE, O_FILE, O_EVENT, O_MUTEX, O_SEM, O_THREAD, O_PROC, O_MAP, O_FIND, O_TIMER, O_CONSOLE, O_IOCP, O_TOKEN, O_CARTELLA };
// Oggetti con nome: lo stato sta in una pagina condivisa fra i programmi (/dev/shm/osu-<utente>/).
typedef struct { volatile LONG lk; int manual, on, count, max; u32 owner, opid; u32 pid[48]; u64 size; } Sh;
typedef struct Obj {
    int type, refs;
    int fd;            // file
    WCHAR *name;       // nome dell'oggetto o percorso del file
    int manual, on;    // eventi
    int count, max;    // semafori, ricorsione dei mutex
    u32 owner;         // mutex
    u32 id; int code; int done; // thread e processi
    u64 size; void *data; u32 prot; int append, del, flags;
    Sh *sh; char *shn; // stato condiviso e suo file
    struct Tubo *tu; HANDLE iocp; ULONG_PTR chiave; // canale con nome; porta di completamento collegata al file
} Obj;
HANDLE hnew(Obj *o);
Obj *hget(HANDLE h, int type); // type 0 = qualsiasi
Obj *onew(int type);
void signal_all(void); void segnala(u32 chi); long fwait_chi(volatile LONG *a, LONG v, u64 ns, u32 chi); enum { CODA = (int)0x80000000 }; // si sveglia solo chi aspetta: un segno per oggetto, uno per le code dei messaggi
int cartella_cambiata(Obj *o);
int sh_apri(Obj *o, const WCHAR *n, int crea); // 0 non c'è, 1 c'era, 2 nuovo, -1 non si può condividere
void porta_manda(HANDLE p, DWORD n, ULONG_PTR k, LPOVERLAPPED ov, DWORD err); void ov_fine(Obj *o, LPOVERLAPPED ov, DWORD n, DWORD err);
int e_tubo(LPCWSTR n); HANDLE tubo_apri(LPCWSTR n, DWORD fl); BOOL tubo_leggi(Obj *o, void *b, DWORD n, LPDWORD got, LPOVERLAPPED ov); BOOL tubo_scrivi(Obj *o, const void *b, DWORD n, LPDWORD put, LPOVERLAPPED ov); void tubo_chiudi(Obj *o);
extern volatile LONG g_seq;
int obj_try(Obj *o, u32 tid); // prova ad acquisire
int obj_ready(Obj *o, u32 tid);
u64 now_ns(void); u64 scatto(u64 fine); extern int g_per; /* attese al battito dell'orologio, come in Windows (sys.c) */ u64 real_100ns(void);

// ---- percorsi
char *upath(const WCHAR *w);          // percorso Windows -> Unix (UTF-8), da liberare
WCHAR *wpath(const char *u);          // percorso Unix -> Windows, da liberare
WCHAR *fullpath(const WCHAR *w);      // assoluto e pulito
WCHAR *cat3(const WCHAR *a, const WCHAR *b, const WCHAR *c); // tre pezzi in un testo nuovo, da liberare
DWORD kerr(i64 r);                    // errore del kernel -> codice Windows
#define FAIL(e, r) do { SetLastError(e); return r; } while (0)
char *uenv(const char *n);

// ---- moduli
typedef struct Mod { struct Mod *next; u8 *base; u32 size; WCHAR *path, *name; int refs, builtin, inited; int tls, ordine; } Mod;
extern Mod *g_mods; extern u8 *g_exe; extern u8 *g_self;
Mod *mod_of(void *addr);
IMAGE_NT_HEADERS *nth(void *base);
void *res_find(HMODULE m, const WCHAR *type, const WCHAR *name, int lang, DWORD *size);
int amministra(void);
void osu_exit(int code) __attribute__((noreturn));
void tls_thread(int reason);

// ---- dati per thread
typedef struct Tdata { struct Queue *q; void *crt; int err_no; u32 doserr; char *strtok_p; WCHAR *wcstok_p; u32 rnd; char tmp[64]; WCHAR wtmp[64]; void *seh_filter; void *tm; void *excinfo[4]; char ultima[32]; } Tdata;
Tdata *td(void);
u8 *teb(void); u8 *peb(void);

// ---- blocco semplice
typedef volatile LONG Lock;
void lock(Lock *l); void unlock(Lock *l);
long fwait(volatile LONG *a, LONG v, u64 ns); // ns = ~0 per sempre
void fwake(volatile LONG *a, int n);
void gui_flush(void);
WCHAR *exe_dir(void);
void qsort(void *, size_t, size_t, int (*)(const void *, const void *));
int atoi(const char *);
int hfd(HANDLE h); HANDLE fd_handle(int fd);
i64 tz_off(u64 utc);
WORD ctypeW(WCHAR c);
size_t wcsnlen(const WCHAR *, size_t); size_t strnlen(const char *, size_t);
void *malloc(size_t); void *calloc(size_t, size_t); void free(void *); void *realloc(void *, size_t);
int console_ctrl(void);
typedef struct Fi { char *_ptr; int _cnt; char *_base; int _flag, _file, _charbuf, _bufsiz; char *_tmpfname; } FI; // come la struttura FILE di msvcrt
int fputc(int, FI *); int fgetc(FI *); int ungetc(int, FI *); int fflush(FI *); int fputs(const char *, FI *); FI *__iob_func(void); size_t fwrite(const void *, size_t, size_t, FI *);
int abs(int); size_t strcspn(const char *, const char *); size_t strspn(const char *, const char *); char *strncpy(char *, const char *, size_t); char *strncat(char *, const char *, size_t); char *strpbrk(const char *, const char *);
size_t wcsspn(const WCHAR *, const WCHAR *); size_t wcscspn(const WCHAR *, const WCHAR *); WCHAR *wcspbrk(const WCHAR *, const WCHAR *);
void WINAPI RtlRaiseException(EXCEPTION_RECORD *);
void WINAPI RtlRestoreContext(CONTEXT *, EXCEPTION_RECORD *);
void osu_pila(void *sp); // per le prove, con OSU_PILA: gli indirizzi di ritorno che si trovano nella pila
