// Attributi estesi dei file. Dove il disco non li ha (cioe' su tutti i nostri) il Mac li tiene in un file compagno "._nome"
// in formato AppleDouble: qui si fa lo stesso, cosi' un Mac vero li ritrova e una chiavetta li porta con se'.
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#include <limits.h>
#include <pthread.h>
#include <sys/stat.h>
typedef uint8_t u8; typedef uint16_t u16; typedef uint32_t u32;
#define NO(e) return errno = (e), -1
#define FINDER "com.apple.FinderInfo"
#define RISORSE "com.apple.ResourceFork"
struct uno { char *nome; u8 *dati; u32 n; struct uno *poi; };
static pthread_mutex_t chiave = PTHREAD_MUTEX_INITIALIZER;

static u32 g32(const u8 *p) { return (u32)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }
static u32 g16(const u8 *p) { return p[0] << 8 | p[1]; }
static void p32(u8 *p, u32 v) { p[0] = v >> 24; p[1] = v >> 16; p[2] = v >> 8; p[3] = v; }
static void p16(u8 *p, u32 v) { p[0] = v >> 8; p[1] = v; }

static int compagno(const char *f, char *o) {
    const char *b = strrchr(f, '/'); b = b ? b + 1 : f; if (!*b || !strcmp(b, ".") || !strcmp(b, "..")) NO(ENOTSUP);
    if (snprintf(o, PATH_MAX, "%.*s._%s", (int)(b - f), f, b) >= PATH_MAX) NO(ENAMETOOLONG); return 0;
}
static void libera(struct uno *l) { while (l) { struct uno *p = l->poi; free(l->nome); free(l->dati); free(l); l = p; } }
static struct uno *nuovo(const char *n, size_t ln, const void *d, u32 k) {
    struct uno *u = calloc(1, sizeof *u); if (!u) return 0; u->nome = strndup(n, ln); u->dati = malloc(k + 1); u->n = k;
    if (!u->nome || !u->dati) { libera(u); return 0; } if (k) memcpy(u->dati, d, k); return u;
}
// Il file compagno puo' venire da fuori: ogni misura si controlla prima di usarla.
static int leggi(const char *c, struct uno **l) {
    *l = 0; int f = open(c, O_RDONLY | O_CLOEXEC); if (f < 0) return errno == ENOENT ? 0 : -1;
    struct stat s; if (fstat(f, &s) || s.st_size < 26 || s.st_size > 1 << 30) { close(f); return 0; }
    size_t n = s.st_size, h = 0; u8 *b = malloc(n); if (!b) { close(f); NO(ENOMEM); }
    for (ssize_t k; h < n && (k = read(f, b + h, n - h)) > 0;) h += k;
    close(f); struct uno **t = l;
    if (h == n && g32(b) == 0x00051607) for (u32 i = 0, q = g16(b + 24); i < q && 26 + 12 * (i + 1) <= n; i++) {
        u32 tipo = g32(b + 26 + 12 * i), o = g32(b + 30 + 12 * i), k = g32(b + 34 + 12 * i); if (o > n || k > n - o) continue;
        if (tipo == 2 && k) { if ((*t = nuovo(RISORSE, strlen(RISORSE), b + o, k))) t = &(*t)->poi; }
        if (tipo != 9 || k < 32) continue;
        static const u8 zero[32]; if (memcmp(b + o, zero, 32) && (*t = nuovo(FINDER, strlen(FINDER), b + o, 32))) t = &(*t)->poi;
        if (k < 70 || memcmp(b + o + 34, "ATTR", 4)) continue;
        u32 na = g16(b + o + 68); size_t p = o + 70;      // le voci partono a 36 byte dall'inizio di "ATTR"
        for (u32 j = 0; j < na && p + 11 <= n; j++) {
            u32 vo = g32(b + p), vn = g32(b + p + 4), ln = b[p + 10]; if (p + 11 + ln > n) break;
            if (vo <= n && vn <= n - vo && ln) { size_t v = strnlen((char *)b + p + 11, ln); if (v && (*t = nuovo((char *)b + p + 11, v, b + vo, vn))) t = &(*t)->poi; }
            p += (11 + ln + 3) & ~3u;
        }
    }
    free(b); return 0;
}
static int scrivi(const char *c, struct uno *l) {
    if (!l) return unlink(c) && errno != ENOENT ? -1 : 0;
    size_t voci = 0, dati = 0; u32 na = 0; struct uno *fi = 0, *ri = 0;
    for (struct uno *u = l; u; u = u->poi) if (!strcmp(u->nome, FINDER)) fi = u; else if (!strcmp(u->nome, RISORSE)) ri = u; else { voci += (11 + strlen(u->nome) + 1 + 3) & ~3u; dati += u->n; na++; }
    size_t inizio = 120 + voci, fine = inizio + dati, tot = fine + (ri ? ri->n : 0); u8 *b = calloc(1, tot); if (!b) NO(ENOMEM);
    p32(b, 0x00051607); p32(b + 4, 0x00020000); memcpy(b + 8, "Mac OS X        ", 16); p16(b + 24, 2);
    p32(b + 26, 9); p32(b + 30, 50); p32(b + 34, fine - 50); p32(b + 38, 2); p32(b + 42, fine); p32(b + 46, ri ? ri->n : 0);
    if (fi) memcpy(b + 50, fi->dati, fi->n < 32 ? fi->n : 32);
    memcpy(b + 84, "ATTR", 4); p32(b + 92, fine); p32(b + 96, inizio); p32(b + 100, dati); p16(b + 118, na);
    size_t p = 120, o = inizio;
    for (struct uno *u = l; u; u = u->poi) if (u != fi && u != ri) { size_t ln = strlen(u->nome) + 1; p32(b + p, o); p32(b + p + 4, u->n); b[p + 10] = ln; memcpy(b + p + 11, u->nome, ln); memcpy(b + o, u->dati, u->n); p += (11 + ln + 3) & ~3u; o += u->n; }
    if (ri) memcpy(b + fine, ri->dati, ri->n);
    char t[PATH_MAX + 16]; snprintf(t, sizeof t, "%s.%d~", c, (int)getpid());   // prima da parte, poi al suo posto: mai un file a meta'
    int f = open(t, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644), r = f < 0 ? -1 : 0; for (size_t h = 0; !r && h < tot;) { ssize_t k = write(f, b + h, tot - h); if (k <= 0) r = -1; else h += k; }
    int e = errno; if (f >= 0 && close(f) && !r) { r = -1; e = errno; } free(b); if (!r && rename(t, c)) { r = -1; e = errno; } if (r) { unlink(t); errno = e; } return r;
}
static struct uno **cerca(struct uno **l, const char *n) { while (*l && strcmp((*l)->nome, n)) l = &(*l)->poi; return l; }
static int apri(const char *f, char *c, struct uno **l) { struct stat s; *l = 0; if (lstat(f, &s) || compagno(f, c)) return -1; return leggi(c, l); }

long m_getxattr(const char *f, const char *n, void *v, size_t k, u32 pos, int op) {
    char c[PATH_MAX]; struct uno *l; pthread_mutex_lock(&chiave); long r = apri(f, c, &l); int e = errno;
    if (!r) { struct uno *u = *cerca(&l, n); if (!u) { r = -1; e = ENODATA; } else { u32 q = pos < u->n ? u->n - pos : 0; if (!v) r = q; else if (k < q && strcmp(n, RISORSE)) { r = -1; e = ERANGE; } else { r = k < q ? k : q; memcpy(v, u->dati + (q ? pos : 0), r); } } }
    libera(l); pthread_mutex_unlock(&chiave); errno = e; return r;
}
int m_setxattr(const char *f, const char *n, const void *v, size_t k, u32 pos, int op) {
    if (!n || !*n) NO(EINVAL); if (strlen(n) > 127) NO(ENAMETOOLONG); if (k > 1 << 28 || (pos && strcmp(n, RISORSE))) NO(EINVAL); if (!strcmp(n, FINDER) && k != 32) NO(ERANGE);
    char c[PATH_MAX]; struct uno *l; pthread_mutex_lock(&chiave); int r = apri(f, c, &l), e = errno;
    if (!r) {
        struct uno **p = cerca(&l, n), *u = *p;
        if (u && op & 2) { r = -1; e = EEXIST; } else if (!u && op & 4) { r = -1; e = ENODATA; } else {
            u32 tot = pos + k; if (pos && u && u->n > tot) tot = u->n; struct uno *q = nuovo(n, strlen(n), 0, 0); u8 *d = calloc(1, tot + 1);
            if (!q || !d || tot < pos) { r = -1; e = ENOMEM; libera(q); free(d); }
            else { if (pos && u) memcpy(d, u->dati, u->n); if (k) memcpy(d + pos, v, k); free(q->dati); q->dati = d; q->n = tot; if (u) { q->poi = u->poi; u->poi = 0; libera(u); } *p = q; r = scrivi(c, l); e = errno; }
        }
    }
    libera(l); pthread_mutex_unlock(&chiave); errno = e; return r;
}
int m_removexattr(const char *f, const char *n, int op) {
    char c[PATH_MAX]; struct uno *l; pthread_mutex_lock(&chiave); int r = apri(f, c, &l), e = errno;
    if (!r) { struct uno **p = cerca(&l, n), *u = *p; if (!u) { r = -1; e = ENODATA; } else { *p = u->poi; u->poi = 0; libera(u); r = scrivi(c, l); e = errno; } }
    libera(l); pthread_mutex_unlock(&chiave); errno = e; return r;
}
long m_listxattr(const char *f, char *v, size_t k, int op) {
    char c[PATH_MAX]; struct uno *l; pthread_mutex_lock(&chiave); long r = apri(f, c, &l); int e = errno; size_t q = 0;
    if (!r) { for (struct uno *u = l; u; u = u->poi) { size_t n = strlen(u->nome) + 1; if (v && q + n <= k) memcpy(v + q, u->nome, n); q += n; } r = q; if (v && q > k) { r = -1; e = ERANGE; } }
    libera(l); pthread_mutex_unlock(&chiave); errno = e; return r;
}
static int nome(int fd, char *o) { char p[40]; snprintf(p, sizeof p, "/proc/self/fd/%d", fd); ssize_t n = readlink(p, o, PATH_MAX - 1); if (n < 0) NO(errno == ENOENT ? EBADF : errno); o[n] = 0; if (*o != '/') NO(ENOTSUP); return 0; }
long m_fgetxattr(int fd, const char *n, void *v, size_t k, u32 pos, int op) { char f[PATH_MAX]; return nome(fd, f) ? -1 : m_getxattr(f, n, v, k, pos, op); }
int m_fsetxattr(int fd, const char *n, const void *v, size_t k, u32 pos, int op) { char f[PATH_MAX]; return nome(fd, f) ? -1 : m_setxattr(f, n, v, k, pos, op); }
int m_fremovexattr(int fd, const char *n, int op) { char f[PATH_MAX]; return nome(fd, f) ? -1 : m_removexattr(f, n, op); }
long m_flistxattr(int fd, char *v, size_t k, int op) { char f[PATH_MAX]; return nome(fd, f) ? -1 : m_listxattr(f, v, k, op); }

// Il compagno segue il file quando questo cambia nome, si cancella o si copia.
static int vero(const char *f) { const char *b = strrchr(f, '/'); b = b ? b + 1 : f; return strncmp(b, "._", 2); }
int m_rename_a(const char *a, const char *b) {
    int r = rename(a, b); if (r || !vero(a) || !vero(b)) return r;
    char x[PATH_MAX], y[PATH_MAX]; if (!compagno(a, x) && !compagno(b, y) && rename(x, y) && errno == ENOENT) unlink(y); errno = 0; return 0;
}
int m_unlink_a(const char *f) { int r = unlink(f); char c[PATH_MAX]; if (!r && vero(f) && !compagno(f, c)) { unlink(c); errno = 0; } return r; }
void attributi_copia(const char *a, const char *b) {
    char x[PATH_MAX], y[PATH_MAX]; struct uno *l; if (compagno(a, x) || compagno(b, y)) return;
    pthread_mutex_lock(&chiave); if (!leggi(x, &l) && l) scrivi(y, l); libera(l); pthread_mutex_unlock(&chiave);
}
