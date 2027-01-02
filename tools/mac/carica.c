// Caricatore di programmi Mac (Mach-O a 64 bit per processori Intel): mette in memoria il programma e
// le librerie che porta con se', collega le funzioni di macOS alle nostre (sys.c, rete.c) o a quelle
// uguali di glibc, e lo avvia. Va bene per i programmi da terminale: finestre (Cocoa), Objective-C e
// Swift non ci sono, e i programmi solo per Apple Silicon non possono girare su questi processori.
//
//   osu-mac <programma o cartella .app> [argomenti]
//   osu-mac --prova <programma>       dice se si puo' aprire: motivo in italiano, poi in inglese
//   osu-mac --principale <cartella .app>  scrive il percorso del programma principale
#include "osu-mac.h"
#include "cocoa.h"
#include <dirent.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <libgen.h>
#include <stdarg.h>
#include <sys/mman.h>
#include <sys/stat.h>

#define MAXIMG 256
struct seg { u64 addr, size, off, fsize; int prot; char name[17]; };
struct tls { u64 start, size, filled; pthread_key_t key; };
struct img {
    char path[4096];
    u8 *file, *base;      // file mappato (solo la parte x86-64) e indirizzo dell'intestazione
    long slide;
    struct seg seg[32]; int nseg;
    struct img *dep[256]; int ndep;
    char *sys[256];       // nome della libreria di sistema al posto di dep
    const u8 *exports; u32 exports_n;
    u32 *rebase, *bind, *weak, *lazy; // {off, n} dentro il comando
    const u8 *chained;
    u32 *dysym;           // tabella dei simboli dei programmi di una volta
    const u8 *syms, *strs; u32 nsyms;
    u64 entry; int main_kind;
    struct tls tls;
    char *rpath[32]; int nrpath;
};
static struct img imgs[MAXIMG];
static int nimg;
static char manca[65536];    // funzioni che non ci sono
static int nmanca;
static char motivo[5][512];   // nelle cinque lingue: it, en, fr, pt, es

// La libreria per i programmi con finestre (cocoa.m), caricata solo se servono.
static int vuole_cocoa;
static void *(*c_trova)(const char *);
static void *(*c_nome)(const char *);
static void (*c_registra)(const struct cocoa_img *, int);

static int lingua(void) {
    static const char *const nomi[] = { "it", "en", "fr", "pt", "es" }; const char *l = getenv("LANGUAGE");
    for (int i = 0; l && i < 5; i++) if (!strncmp(l, nomi[i], 2)) return i;
    return 1;
}
// Il testo nella lingua numero l; francese, portoghese e spagnolo stanno in tools/lingue.
static const char *in_lingua(int l, const char *it, const char *en) {
    static const char *const t[][4] = {
#define V(e, f, p, s) { e, f, p, s },
#define LINGUE_MAC
#include "lingue_c.h"
    };
    if (l < 2) return l ? en : it;
    for (unsigned i = 0; i < sizeof t / sizeof *t; i++) if (!strcmp(t[i][0], en)) return t[i][l - 1];
    return en;
}
const char *dice(const char *it, const char *en) { return in_lingua(lingua(), it, en); }
static void no(const char *it, const char *en) { if (!motivo[0][0]) { for (int l = 0; l < 5; l++) snprintf(motivo[l], 512, "%s", in_lingua(l, it, en)); } }

// ---------------- simboli ----------------

static void mancante(const char *n) {
    fprintf(stderr, dice("osu-mac: questo programma chiede la funzione di macOS \"%s\", che qui non c'è ancora.\n", "osu-mac: this program needs the macOS function \"%s\", which is not available yet.\n"), n);
    _exit(126);
}

// Nei programmi con finestre una funzione che manca e' spesso un di piu': si segnala e si risponde zero.
static long mancante_dolce(const char *n) {
    static const char *detti[512]; static int nd;
    for (int i = 0; i < nd; i++) if (detti[i] == n) return 0;
    if (nd < 512) detti[nd++] = n;
    if (getenv("OSU_MAC_DIAGNOSI")) fprintf(stderr, "osu-mac: chiamata %s, che manca\n", n);
    return 0;
}

// Una funzione assente non impedisce l'avvio: se viene chiamata, il programma si chiude spiegando.
static void *segnaposto(const char *n) {
    static u8 *page; static int used;
    if (!page || used + 32 > 65536) { page = mmap(0, 65536, 7, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); used = 0; }
    u8 *p = page + used; used += 32;
    const char *copy = strdup(n); void *f = mancante;
    if (c_trova) {
        static const u8 a[] = { 0x48, 0x83, 0xEC, 0x08, 0x48, 0xBF }, b[] = { 0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x08, 0xC3 }; f = mancante_dolce;
        memcpy(p, a, 6); memcpy(p + 6, &copy, 8); p[14] = 0x48; p[15] = 0xB8; memcpy(p + 16, &f, 8); memcpy(p + 24, b, 7);
        return p;
    }
    static const u8 code[] = { 0x48, 0x83, 0xE4, 0xF0, 0x48, 0xBF };  // and rsp,-16 ; mov rdi, nome
    memcpy(p, code, 6); memcpy(p + 6, &copy, 8);
    p[14] = 0x48; p[15] = 0xB8; memcpy(p + 16, &f, 8);                // mov rax, mancante
    p[24] = 0xFF; p[25] = 0xD0;                                      // call rax
    return p;
}

static void *cerca(const struct nome *t, const char *n) {
    for (; t->n; t++) if (!strcmp(t->n, n)) return t->p;
    return 0;
}

void *trova(const char *n) {
    char b[1024]; void *p;
    if (c_trova && (!strncmp(n, "OBJC_", 5) || !strncmp(n, "dispatch_", 9)) && (p = c_trova(n))) return p;
    if ((p = cerca(funzioni, n)) || (p = cerca(funzioni_rete, n))) return p;
    if (c_trova && (p = c_trova(n))) return p;
    snprintf(b, sizeof b, "%s", n);
    char *d = strchr(b + 1, '$');
    if (d) { *d = 0; if ((p = cerca(funzioni, b)) || (p = cerca(funzioni_rete, b))) return p; }
    if (c_trova) return c_trova(b);
    if (!strncmp(b, "CF", 2) || !strncmp(b, "Sec", 3) || !strncmp(b, "objc_", 5) || !strncmp(b, "dispatch_", 9)) return 0;
    return dlsym(RTLD_DEFAULT, b);
}

static u64 uleb(const u8 **p) { u64 r = 0; int s = 0; u8 b; do { b = *(*p)++; r |= (u64)(b & 127) << s; s += 7; } while (b & 128 && s < 64); return r; }
static long sleb(const u8 **p) { long r = 0; int s = 0; u8 b; do { b = *(*p)++; r |= (long)(b & 127) << s; s += 7; } while (b & 128 && s < 64); if (s < 64 && b & 64) r |= -(1L << s); return r; }

static void *esporta(struct img *m, const char *sym, int depth) {
    if (depth > 8) return 0;
    if (m->exports_n) {
        const u8 *start = m->exports, *p = start, *end = start + m->exports_n; const char *s = sym;
        for (int guard = 0; p < end && guard < 4096; guard++) {
            u64 term = uleb(&p); const u8 *info = p; p += term;
            if (!*s) {
                if (!term) return 0;
                u64 fl = uleb(&info);
                if (fl & 8) {  // rimando a un'altra libreria
                    u64 o = uleb(&info); const char *as = *info ? (const char *)info : sym;
                    if (o >= 1 && o <= (u64)m->ndep && m->dep[o - 1]) return esporta(m->dep[o - 1], as, depth + 1);
                    return trova(as + (*as == '_'));
                }
                u64 a = uleb(&info);
                return (fl & 3) == 2 ? (void *)a : m->base + a;
            }
            int n = *p++, hit = 0; u64 next = 0;
            while (n-- && p < end) {
                const char *e = (const char *)p; size_t l = strlen(e); p += l + 1; u64 o = uleb(&p);
                if (!hit && !strncmp(e, s, l)) { hit = 1; next = o; s += l; }
            }
            if (!hit) return 0;
            p = start + next;
        }
        return 0;
    }
    for (u32 i = 0; i < m->nsyms; i++) {
        const u8 *e = m->syms + i * 16;
        if ((e[4] & 0x0E) == 0x0E && e[4] & 1 && !(e[4] & 0xE0) && !strcmp((char *)m->strs + *(u32 *)e, sym)) return (void *)(*(u64 *)(e + 8) + m->slide);
    }
    return 0;
}

// Un simbolo e' una funzione se il programma la chiama attraverso i suoi rimandi; il resto sono dati.
static const char *nome_simbolo(struct img *m, u32 i);
static int e_funzione(struct img *m, const char *sym) {
    u32 *d = m->dysym;
    if (!d || !m->syms) return 1;
    const u32 *ind = (const u32 *)(m->file + d[14]); u8 *c = m->file + 32;
    for (u32 i = 0; i < *(u32 *)(m->file + 16); i++, c += *(u32 *)(c + 4)) {
        if (*(u32 *)c != 0x19) continue;
        u8 *s = c + 72;
        for (u32 k = 0; k < *(u32 *)(c + 64); k++, s += 80) {
            u32 t = *(u32 *)(s + 64) & 0xFF, at = *(u32 *)(s + 68), step = t == 8 ? *(u32 *)(s + 72) : 8;
            if ((t != 7 && t != 8) || !step) continue;
            for (u64 j = 0; j < *(u64 *)(s + 40) / step && at + j < d[15]; j++) {
                const char *n = nome_simbolo(m, ind[at + j]);
                if (n && !strcmp(n, sym)) return 1;
            }
        }
    }
    return 0;
}
// Una costante che manca: quasi sempre e' il nome di qualcosa, quindi punta a una stringa con il suo nome.
static void *cella(const char *n) {
    void **p = calloc(1, 256);
    if (c_nome && strncmp(n, "OBJC_", 5) && strncmp(n, "_NSConcrete", 11)) *p = c_nome(n);
    return p;
}

static void *risolvi(struct img *m, long ord, const char *sym, int weak) {
    void *p = 0;
    if (ord >= 1 && ord <= m->ndep) p = m->dep[ord - 1] ? esporta(m->dep[ord - 1], sym, 0) : 0;
    else for (int i = 0; i < nimg && !p; i++) if (ord != 0 || &imgs[i] == m) p = esporta(&imgs[i], sym, 0);
    if (!p) p = trova(sym + (*sym == '_'));
    if (!p && ord == -3) p = esporta(m, sym, 0);
    // Un simbolo "debole" che manca varrebbe zero, ma su un macOS recente ci sono tutti: nei programmi con
    // finestre si tratta come gli altri (senza contarlo fra le mancanze).
    if (!p && weak && c_trova) p = !e_funzione(m, sym) ? cella(sym + (*sym == '_')) : segnaposto(sym + (*sym == '_'));
    if (!p && !weak) {
        if (nmanca++ < 2000 && strlen(manca) + 300 < sizeof manca) snprintf(manca + strlen(manca), sizeof manca - strlen(manca), " %s", sym + (*sym == '_'));
        // I dati costanti (kCF..., nomi di classi) diventano una cella vuota, le funzioni un segnaposto.
        p = !strncmp(sym, "_k", 2) || !strncmp(sym, "_OBJC_", 6) || !strncmp(sym, "__NSConcrete", 12) || (c_trova && !e_funzione(m, sym)) ? cella(sym + (*sym == '_')) : segnaposto(sym + (*sym == '_'));
    }
    return p;
}

// ---------------- caricamento ----------------

static struct img *carica(const char *path, struct img *from);

static char *cerca_file(const char *name, struct img *from) {
    static char b[8192]; char dir[4096];
    if (!strncmp(name, "@executable_path/", 17)) { snprintf(dir, sizeof dir, "%s", imgs[0].path); snprintf(b, sizeof b, "%s/%s", dirname(dir), name + 17); return b; }
    if (!strncmp(name, "@loader_path/", 13)) { snprintf(dir, sizeof dir, "%s", from->path); snprintf(b, sizeof b, "%s/%s", dirname(dir), name + 13); return b; }
    if (!strncmp(name, "@rpath/", 7)) {
        struct img *who[2] = { from, &imgs[0] };
        for (int w = 0; w < 2; w++) for (int i = 0; i < who[w]->nrpath; i++) {
            char full[8192]; snprintf(full, sizeof full, "%s/%s", who[w]->rpath[i], name + 7);
            char *f = full[0] == '@' ? cerca_file(strdup(full), who[w]) : strcpy(b, full);
            if (!access(f, R_OK)) return f;
        }
        return 0;
    }
    return 0;
}

static struct img *errore(const char *it, const char *en) { no(it, en); return 0; }

static struct img *carica(const char *path, struct img *from) {
    char real[4096];
    if (!realpath(path, real)) return errore("il file non si trova", "file not found");
    for (int i = 0; i < nimg; i++) if (!strcmp(imgs[i].path, real)) return &imgs[i];
    if (nimg == MAXIMG) return errore("troppe librerie", "too many libraries");
    int fd = open(real, O_RDONLY | O_CLOEXEC); struct stat st;
    if (fd < 0 || fstat(fd, &st) || st.st_size < 64) return errore("il file non si legge", "the file cannot be read");
    u8 *f = mmap(0, st.st_size, PROT_READ, MAP_PRIVATE, fd, 0);
    if (f == MAP_FAILED) return errore("il file non si legge", "the file cannot be read");
    u64 fat = 0, len = st.st_size; u32 magic = *(u32 *)f;
    if (magic == 0xBEBAFECA || magic == 0xBFBAFECA) {
        int wide = magic == 0xBFBAFECA; u32 n = __builtin_bswap32(*(u32 *)(f + 4)); int arm = 0, found = 0;
        for (u32 i = 0; i < n && i < 32; i++) {
            u8 *a = f + 8 + i * (wide ? 32 : 20); u32 cpu = __builtin_bswap32(*(u32 *)a);
            if (cpu == 0x0100000C) arm = 1;
            if (cpu != 0x01000007 || found) continue;
            fat = wide ? __builtin_bswap64(*(u64 *)(a + 8)) : __builtin_bswap32(*(u32 *)(a + 8));
            len = wide ? __builtin_bswap64(*(u64 *)(a + 16)) : __builtin_bswap32(*(u32 *)(a + 12)); found = 1;
        }
        if (!found) return arm ? errore("è solo per Mac con processore Apple Silicon: qui serve la versione per Intel", "it is only for Macs with Apple Silicon: the Intel version is needed here") : errore("non contiene una parte per processori Intel a 64 bit", "it has no part for 64-bit Intel processors");
        if (fat + 64 > (u64)st.st_size || len > st.st_size - fat) return errore("il file è rovinato", "the file is damaged");
    }
    u8 *h = f + fat;
    if (*(u32 *)h == 0xFEEDFACE) return errore("è un vecchio programma a 32 bit", "it is an old 32-bit program");
    if (*(u32 *)h != 0xFEEDFACF) return errore("non è un programma Mac", "it is not a Mac program");
    if (*(u32 *)(h + 4) == 0x0100000C) return errore("è solo per Mac con processore Apple Silicon: qui serve la versione per Intel", "it is only for Macs with Apple Silicon: the Intel version is needed here");
    if (*(u32 *)(h + 4) != 0x01000007) return errore("è per un altro tipo di processore", "it is for another kind of processor");
    u32 type = *(u32 *)(h + 12), ncmd = *(u32 *)(h + 16), size = *(u32 *)(h + 20);
    if ((!from && type != 2) || (u64)size + 32 > len) return errore("non è un programma da avviare", "it is not a program that can be started");

    struct img *m = &imgs[nimg++]; strcpy(m->path, real); m->file = h;
    u64 lo = ~0ull, hi = 0;
    u8 *c = h + 32;
    for (u32 i = 0; i < ncmd && c + 8 <= h + 32 + size; i++, c += *(u32 *)(c + 4)) {
        if (*(u32 *)(c + 4) < 8) return errore("il file è rovinato", "the file is damaged");
        if (*(u32 *)c == 0x8000001C && m->nrpath < 32) m->rpath[m->nrpath++] = (char *)c + *(u32 *)(c + 8);   // servono prima delle librerie
        if (*(u32 *)c == 0x19 && m->nseg < 32) {
            struct seg *s = &m->seg[m->nseg++]; memcpy(s->name, c + 8, 16);
            s->addr = *(u64 *)(c + 24); s->size = *(u64 *)(c + 32); s->off = *(u64 *)(c + 40); s->fsize = *(u64 *)(c + 48); s->prot = *(int *)(c + 60);
            if (s->off + s->fsize > len || s->fsize > s->size + 0x4000) return errore("il file è rovinato", "the file is damaged");
            if (strcmp(s->name, "__PAGEZERO") && s->size) { if (s->addr < lo) lo = s->addr; if (s->addr + s->size > hi) hi = s->addr + s->size; }
        }
    }
    if (hi <= lo || hi - lo > 1ull << 34) return errore("il file è rovinato", "the file is damaged");
    // Dove vuole stare, se si puo': chi non e' spostabile non ha altra scelta.
    int pie = *(u32 *)(h + 24) & 0x200000 || type != 2;
    u8 *at = mmap(pie ? 0 : (void *)lo, hi - lo, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE | (pie ? 0 : MAP_FIXED_NOREPLACE), -1, 0);
    if (at == MAP_FAILED || (!pie && at != (u8 *)lo)) return errore("non c'è posto in memoria", "there is no room in memory");
    if (getenv("OSU_MAC_DIAGNOSI")) fprintf(stderr, "osu-mac: %s a %p\n", path, (void *)at);
    m->slide = at - (u8 *)lo; m->base = at;
    for (int i = 0; i < m->nseg; i++) {
        struct seg *s = &m->seg[i];
        if (!s->size || !strcmp(s->name, "__PAGEZERO")) continue;
        void *w = (void *)(s->addr + m->slide); u64 sz = (s->size + 4095) & ~4095ull;
        if (s->fsize && !((fat + s->off) & 4095)) {
            if (mmap(w, s->fsize, 3, MAP_PRIVATE | MAP_FIXED, fd, fat + s->off) == MAP_FAILED) return errore("non c'è posto in memoria", "there is no room in memory");
            u64 e = (s->fsize + 4095) & ~4095ull;
            if (sz > e) mmap((u8 *)w + e, sz - e, 3, MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0);
            if (s->fsize & 4095 && s->size > s->fsize) memset((u8 *)w + s->fsize, 0, (e < s->size ? e : s->size) - s->fsize);
        } else {
            mmap(w, sz, 3, MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0);
            memcpy(w, h + s->off, s->fsize);
        }
        if (s->off == 0 && s->fsize) m->base = w;
    }
    close(fd);
    c = h + 32;
    for (u32 i = 0; i < ncmd; i++, c += *(u32 *)(c + 4)) {
        u32 k = *(u32 *)c, *w = (u32 *)c;
        switch (k & 0x7FFFFFFF) {
        case 0x02: m->syms = h + w[2]; m->nsyms = w[3]; m->strs = h + w[4]; break;
        case 0x0B: m->dysym = w; break;
        case 0x05: m->entry = *(u64 *)(c + 16 + 16 * 8) + m->slide; m->main_kind = 1; break;            // LC_UNIXTHREAD: rip
        case 0x28: m->entry = (u64)m->base + *(u64 *)(c + 8); m->main_kind = 2; break;                   // LC_MAIN
        case 0x22: m->rebase = w + 2; m->bind = w + 4; m->weak = w + 6; m->lazy = w + 8; if (w[11]) { m->exports = h + w[10]; m->exports_n = w[11]; } break;
        case 0x33: if (w[3]) { m->exports = h + w[2]; m->exports_n = w[3]; } break;
        case 0x34: m->chained = h + w[2]; break;
        case 0x0C: case 0x18: case 0x1F: case 0x23: {
            if (m->ndep == 256) return errore("troppe librerie", "too many libraries");
            char *n = (char *)c + w[2]; int j = m->ndep++; m->sys[j] = n;
            static const char *const gui[] = { "/AppKit", "/Cocoa", "/Foundation", "/CoreFoundation", "/libobjc", 0 }, *const no_qui[] = { "/SwiftUI", "/UIKit", "/Electron Framework", "libswift", 0 };
            for (int g = 0; gui[g]; g++) if (strstr(n, gui[g])) vuole_cocoa = 1;
            for (int g = 0; no_qui[g]; g++) if (strstr(n, no_qui[g]) && k != 0x80000018) no("è scritto con Swift, UIKit o Electron, che qui non ci sono ancora", "it is written with Swift, UIKit or Electron, which are not available here yet");
            if (strstr(n, "/usr/lib/libc++") && !dlopen("libc++.so.1", RTLD_NOW | RTLD_GLOBAL)) no("usa la libreria C++ di macOS: installa \"Componenti Mac\" dallo Store", "it uses the macOS C++ library: install \"Mac components\" from the Store");
            char lib[64]; int ver = 0;   // zlib, curl e simili: le nostre hanno le stesse funzioni
            if (sscanf(n, "/usr/lib/%50[a-z0-9A-Z].%d", lib, &ver) >= 1 && strcmp(lib, "libSystem") && strcmp(lib, "libiconv") && strcmp(lib, "libobjc")) {
                snprintf(lib + strlen(lib), 12, ".so.%d", strcmp(lib, "libsqlite3") ? ver : 0); dlopen(lib, RTLD_NOW | RTLD_GLOBAL);
            }
            if (*n == '@') {
                char *p = cerca_file(n, m);
                if (p && !access(p, R_OK)) { if (!(m->dep[j] = carica(p, m))) return 0; }
                else if (k != 0x80000018 && getenv("OSU_MAC_DIAGNOSI") && fprintf(stderr, "osu-mac: %s chiede %s\n", path, n) < 0) return 0;
                else if (k != 0x80000018) return errore("manca una libreria del programma: apri la cartella completa, non il solo file", "a library of the program is missing: open the whole folder, not just the file");
            }
            break; }
        }
    }
    return m;
}

static void metti(struct img *m, u8 *at, void *v, int type) {
    (void)m;
    if (type == 3) *(u32 *)at = (u32)((u64)v - (u64)at - 4); else if (type == 2) *(u32 *)at = (u32)(u64)v; else *(void **)at = v;
}

static void sposta(struct img *m) {
    if (!m->rebase || !m->rebase[1] || !m->slide) return;
    const u8 *p = m->file + m->rebase[0], *e = p + m->rebase[1]; u8 *a = 0;
    while (p < e) {
        u8 b = *p++; int i = b & 15; u64 n, sk;
#define UNO { *(u64 *)a += m->slide; a += 8; }
        switch (b & 0xF0) {
        case 0x00: return;
        case 0x10: break;
        case 0x20: a = (u8 *)m->seg[i].addr + m->slide + uleb(&p); break;
        case 0x30: a += uleb(&p); break;
        case 0x40: a += i * 8; break;
        case 0x50: while (i--) UNO break;
        case 0x60: n = uleb(&p); while (n--) UNO break;
        case 0x70: UNO a += uleb(&p); break;
        case 0x80: n = uleb(&p); sk = uleb(&p); while (n--) { UNO a += sk; } break;
        }
    }
}

static void collega(struct img *m, u32 *d, int lazy) {
    if (!d || !d[1]) return;
    const u8 *p = m->file + d[0], *e = p + d[1]; u8 *a = 0; long ord = 0, add = 0; const char *sym = 0; int type = 1, weak = 0; u64 n, sk;
    int isweak = d == m->weak;
#define LEGA { void *v = isweak ? 0 : risolvi(m, ord, sym, weak); \
        if (isweak) { for (int q = 0; q < nimg && !v; q++) v = esporta(&imgs[q], sym, 0); if (v) metti(m, a, (u8 *)v + add, type); } \
        else metti(m, a, v ? (u8 *)v + add : 0, type); a += 8; }
    while (p < e) {
        u8 b = *p++; int i = b & 15;
        switch (b & 0xF0) {
        case 0x00: if (!lazy) return; ord = add = 0; type = 1; weak = 0; break;
        case 0x10: ord = i; break;
        case 0x20: ord = uleb(&p); break;
        case 0x30: ord = i ? (long)(signed char)(0xF0 | i) : 0; break;
        case 0x40: sym = (const char *)p; p += strlen(sym) + 1; weak = i & 1; break;
        case 0x50: type = i; break;
        case 0x60: add = sleb(&p); break;
        case 0x70: a = (u8 *)m->seg[i].addr + m->slide + uleb(&p); break;
        case 0x80: a += uleb(&p); break;
        case 0x90: LEGA break;
        case 0xA0: LEGA a += uleb(&p); break;
        case 0xB0: LEGA a += i * 8; break;
        case 0xC0: n = uleb(&p); sk = uleb(&p); while (n--) { LEGA a += sk; } break;
        default: return;
        }
    }
}

static void catene(struct img *m) {
    if (!m->chained) return;
    const u8 *h = m->chained; const u32 *w = (const u32 *)h; const u8 *st = h + w[1], *im = h + w[2]; const char *str = (const char *)h + w[3]; u32 cnt = w[4], fmt = w[5];
    void **v = calloc(cnt + 1, sizeof *v); long *adds = calloc(cnt + 1, sizeof *adds);
    for (u32 i = 0; i < cnt; i++) {
        long ord; int weak; u32 off;
        if (fmt == 3) { u64 x = *(u64 *)(im + i * 16); ord = (int16_t)x; weak = x >> 16 & 1; off = x >> 32; adds[i] = *(long *)(im + i * 16 + 8); }
        else { u32 x = *(u32 *)(im + i * (fmt == 2 ? 8 : 4)); ord = (int8_t)x; weak = x >> 8 & 1; off = x >> 9; if (fmt == 2) adds[i] = *(int *)(im + i * 8 + 4); }
        v[i] = risolvi(m, ord, str + off, weak);
    }
    const u32 *s = (const u32 *)st;
    for (u32 i = 0; i < s[0]; i++) {
        if (!s[1 + i]) continue;
        const u8 *g = st + s[1 + i]; u16 psize = *(u16 *)(g + 4), kind = *(u16 *)(g + 6), pages = *(u16 *)(g + 20); u64 segoff = *(u64 *)(g + 8);
        for (u32 q = 0; q < pages; q++) {
            u16 o = *(u16 *)(g + 22 + q * 2); if (o == 0xFFFF) continue;
            u8 *a = m->base + segoff + (u64)q * psize + o;
            for (;;) {
                u64 x = *(u64 *)a; u32 next = x >> 51 & 0xFFF;
                if (x >> 63) { u32 k = x & 0xFFFFFF; *(u64 *)a = v[k] ? (u64)v[k] + (x >> 24 & 0xFF) + adds[k] : 0; }
                else { u64 t = x & 0xFFFFFFFFFull, top = x >> 36 & 0xFF; *(u64 *)a = (kind == 6 ? (u64)m->base + t : t + m->slide) | top << 56; }
                if (!next) break;
                a += next * 4;
            }
        }
    }
    free(v); free(adds);
}

// ---------------- variabili dei thread ----------------

struct tlv { void *(*thunk)(struct tlv *); u64 key, off; };

void *tlv_indirizzo(struct tlv *d) {
    struct img *m = &imgs[d->key]; u8 *p = pthread_getspecific(m->tls.key);
    if (!p) {
        p = aligned_alloc(64, (m->tls.size + 63) & ~63ull); memset(p, 0, m->tls.size);
        memcpy(p, (void *)m->tls.start, m->tls.filled); pthread_setspecific(m->tls.key, p);
    }
    return p + d->off;
}
// Il compilatore di Apple conta che tutti i registri tranne rax e rdi restino com'erano.
extern void *tlv_porta(struct tlv *);
__asm__(".text\n.globl tlv_porta\ntlv_porta:\n push %rbp\n mov %rsp,%rbp\n push %rcx\n push %rdx\n push %rsi\n push %r8\n push %r9\n push %r10\n push %r11\n sub $264,%rsp\n and $-16,%rsp\n"
        " movups %xmm0,(%rsp)\n movups %xmm1,16(%rsp)\n movups %xmm2,32(%rsp)\n movups %xmm3,48(%rsp)\n movups %xmm4,64(%rsp)\n movups %xmm5,80(%rsp)\n movups %xmm6,96(%rsp)\n movups %xmm7,112(%rsp)\n"
        " movups %xmm8,128(%rsp)\n movups %xmm9,144(%rsp)\n movups %xmm10,160(%rsp)\n movups %xmm11,176(%rsp)\n movups %xmm12,192(%rsp)\n movups %xmm13,208(%rsp)\n movups %xmm14,224(%rsp)\n movups %xmm15,240(%rsp)\n"
        " call tlv_indirizzo\n"
        " movups (%rsp),%xmm0\n movups 16(%rsp),%xmm1\n movups 32(%rsp),%xmm2\n movups 48(%rsp),%xmm3\n movups 64(%rsp),%xmm4\n movups 80(%rsp),%xmm5\n movups 96(%rsp),%xmm6\n movups 112(%rsp),%xmm7\n"
        " movups 128(%rsp),%xmm8\n movups 144(%rsp),%xmm9\n movups 160(%rsp),%xmm10\n movups 176(%rsp),%xmm11\n movups 192(%rsp),%xmm12\n movups 208(%rsp),%xmm13\n movups 224(%rsp),%xmm14\n movups 240(%rsp),%xmm15\n"
        " lea -56(%rbp),%rsp\n pop %r11\n pop %r10\n pop %r9\n pop %r8\n pop %rsi\n pop %rdx\n pop %rcx\n pop %rbp\n ret\n");

// Scorre le sezioni: `f` riceve tipo, indirizzo e dimensione.
static void sezioni(struct img *m, void (*f)(struct img *, u32, u64, u64)) {
    u8 *c = m->file + 32;
    for (u32 i = 0; i < *(u32 *)(m->file + 16); i++, c += *(u32 *)(c + 4)) {
        if (*(u32 *)c != 0x19) continue;
        u8 *s = c + 72;
        for (u32 k = 0; k < *(u32 *)(c + 64); k++, s += 80) f(m, *(u32 *)(s + 64) & 0xFF, *(u64 *)(s + 32) + m->slide, *(u64 *)(s + 40));
    }
}
static void misura_tls(struct img *m, u32 t, u64 a, u64 n) {
    if (t != 0x11 && t != 0x12) return;
    struct tls *l = &m->tls;
    if (!l->start || a < l->start) { if (l->start) l->size += l->start - a; l->start = a; }
    if (a + n - l->start > l->size) l->size = a + n - l->start;
    if (t == 0x11 && a + n - l->start > l->filled) l->filled = a + n - l->start;
}
static void lega_tls(struct img *m, u32 t, u64 a, u64 n) {
    if (t == 0x13) for (struct tlv *d = (void *)a; (u64)d < a + n; d++) { d->thunk = (void *)tlv_porta; d->key = m - imgs; }
}

static int g_argc; static char **g_argv, **g_env, *g_apple[2];
typedef int (*principale)(int, char **, char **, char **);
static void inizia(struct img *m, u32 t, u64 a, u64 n) {
    if (t == 9) for (u64 *p = (u64 *)a; (u64)p < a + n; p++) ((principale)*p)(g_argc, g_argv, g_env, g_apple);
    if (t == 0x16) for (u32 *p = (u32 *)a; (u64)p < a + n; p++) ((principale)(m->base + *p))(g_argc, g_argv, g_env, g_apple);
}
static void inizia_tutti(struct img *m) {
    static char done[MAXIMG];
    if (done[m - imgs]) return;
    done[m - imgs] = 1;
    for (int i = 0; i < m->ndep; i++) if (m->dep[i]) inizia_tutti(m->dep[i]);
    sezioni(m, inizia);
}

// Prima dei comandi compressi i collegamenti stavano nella tabella dei simboli: li usa ancora il Go.
static const char *nome_simbolo(struct img *m, u32 i) { return i < m->nsyms ? (const char *)m->strs + *(u32 *)(m->syms + i * 16) : 0; }
static void vecchio_stile(struct img *m) {
    u32 *d = m->dysym;
    if (!d || !m->syms || m->bind || m->chained) return;
    u64 first = 0;
    for (int k = 0; k < m->nseg && !first; k++) if (m->seg[k].prot & 2 && m->seg[k].size) first = m->seg[k].addr;
    u32 *r = (u32 *)(m->file + d[18]);
    for (u32 i = 0; m->slide && i < d[19]; i++, r += 2) if (r[1] >> 28 == 0 && (r[1] >> 25 & 3) == 3) *(u64 *)(first + m->slide + (int)r[0]) += m->slide;
    r = (u32 *)(m->file + d[16]);
    for (u32 i = 0; i < d[17]; i++, r += 2) {
        const char *n = nome_simbolo(m, r[1] & 0xFFFFFF); void *v = n ? risolvi(m, -2, n, 0) : 0;
        if (v && (r[1] >> 25 & 3) == 3) *(u64 *)(first + m->slide + (int)r[0]) += (u64)v;
    }
    const u32 *ind = (const u32 *)(m->file + d[14]); u8 *c = m->file + 32;
    for (u32 i = 0; i < *(u32 *)(m->file + 16); i++, c += *(u32 *)(c + 4)) {
        if (*(u32 *)c != 0x19) continue;
        u8 *s = c + 72;
        for (u32 k = 0; k < *(u32 *)(c + 64); k++, s += 80) {
            u32 t = *(u32 *)(s + 64) & 0xFF, at = *(u32 *)(s + 68);
            if (t != 6 && t != 7) continue;
            void **p = (void **)(*(u64 *)(s + 32) + m->slide);
            for (u64 j = 0; j < *(u64 *)(s + 40) / 8 && at + j < d[15]; j++) {
                const char *n = nome_simbolo(m, ind[at + j]);   // i simboli del programma stesso sono gia' a posto
                if (n) p[j] = risolvi(m, -2, n, 0);
            }
        }
    }
}

void *cocoa_sezione(int j, const char *seg, const char *sez, uint64_t *n) {
    struct img *m = &imgs[j]; u8 *c = m->file + 32; *n = 0;
    for (u32 i = 0; i < *(u32 *)(m->file + 16); i++, c += *(u32 *)(c + 4)) {
        if (*(u32 *)c != 0x19) continue;
        u8 *s = c + 72;
        for (u32 k = 0; k < *(u32 *)(c + 64); k++, s += 80) if (!strncmp((char *)s, sez, 16) && !strncmp((char *)s + 16, seg, 16)) { *n = *(u64 *)(s + 40); return (void *)(*(u64 *)(s + 32) + m->slide); }
    }
    return 0;
}
const char *cocoa_file(const void *p) {
    for (int i = 0; i < nimg; i++) for (int k = 0; k < imgs[i].nseg; k++) { struct seg *s = &imgs[i].seg[k]; if (strcmp(s->name, "__PAGEZERO") && (u64)p - (s->addr + imgs[i].slide) < s->size) return imgs[i].path; }
    return 0;
}
int cocoa_dentro(const void *p) { return cocoa_file(p) != 0; }
static int finestre(int argc, char **argv, char **envp, const char *exe) {
    static const char *const dove[] = { 0, "/usr/local/lib/osu-cocoa.so", "/opt/mac/lib/osu-cocoa.so", 0 };
    void *h = 0; const char *v = getenv("OSU_COCOA");
    if (v) h = dlopen(v, RTLD_NOW | RTLD_GLOBAL);
    for (int i = 1; dove[i] && !h; i++) h = dlopen(dove[i], RTLD_NOW | RTLD_GLOBAL);
    if (!h) { if (getenv("OSU_MAC_DIAGNOSI")) fprintf(stderr, "osu-mac: %s\n", dlerror()); return 0; }
    int (*avvia)(int, char **, char **, const char *) = dlsym(h, "cocoa_avvia");
    c_registra = dlsym(h, "cocoa_registra"); c_nome = dlsym(h, "cocoa_nome");
    avvia(argc, argv, envp, exe); c_trova = dlsym(h, "cocoa_trova");
    return 1;
}

static void completa(int from) {
    for (int i = from; i < nimg; i++) {
        struct img *m = &imgs[i];
        sposta(m); catene(m); vecchio_stile(m); collega(m, m->bind, 0); collega(m, m->lazy, 1); collega(m, m->weak, 0);
        sezioni(m, misura_tls);
        if (m->tls.start) pthread_key_create(&m->tls.key, free);
        sezioni(m, lega_tls);
        for (int k = 0; k < m->nseg; k++) {
            struct seg *s = &m->seg[k];
            if (s->size && strcmp(s->name, "__PAGEZERO") && !(c_registra && s->prot & 2)) mprotect((void *)(s->addr + m->slide), (s->size + 4095) & ~4095ull, s->prot & 7);
        }
    }
    if (c_registra && nimg > from) {
        struct cocoa_img l[MAXIMG]; int n = 0;
        for (int i = nimg - 1; i >= from; i--) l[n++] = (struct cocoa_img){ i, imgs[i].base };   // prima le librerie
        c_registra(l, n);
    }
}

// ---------------- dyld per il programma ----------------

int immagini(void) { return nimg; }
const char *immagine_nome(unsigned i) { return i < (unsigned)nimg ? imgs[i].path : 0; }
void *immagine_testa(unsigned i) { return i < (unsigned)nimg ? imgs[i].base : 0; }
long immagine_scarto(unsigned i) { return i < (unsigned)nimg ? imgs[i].slide : 0; }
void *apri_libreria(const char *path) {
    static pthread_mutex_t mu = PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP;
    if (!path || !strncmp(path, "/usr/lib/", 9) || !strncmp(path, "/System/", 8)) return (void *)-2L;
    pthread_mutex_lock(&mu);
    int from = nimg; char *p = *path == '@' ? cerca_file(path, &imgs[0]) : (char *)path;
    struct img *m = p && !access(p, R_OK) ? carica(p, &imgs[0]) : 0;
    if (m) { completa(from); for (int i = from; i < nimg; i++) inizia_tutti(&imgs[i]); }
    pthread_mutex_unlock(&mu);
    return m;
}
void *simbolo_di(void *lib, const char *n) {
    char b[1024]; snprintf(b, sizeof b, "_%s", n);
    if (lib >= (void *)imgs && lib < (void *)(imgs + MAXIMG)) return esporta(lib, b, 0);
    for (int i = 0; i < nimg; i++) { void *p = esporta(&imgs[i], b, 0); if (p) return p; }
    return trova(n);
}

// Il programma dentro una cartella .app: CFBundleExecutable di Info.plist, o l'unico file di MacOS.
static int principale_di(const char *app, char *out) {
    char p[4200], name[256] = ""; snprintf(p, sizeof p, "%s/Contents/Info.plist", app);
    FILE *f = fopen(p, "r"); char *line = 0; size_t cap = 0; int next = 0;
    while (f && getline(&line, &cap, f) > 0) {
        if (strstr(line, "<key>CFBundleExecutable</key>")) next = 1;
        char *s = next ? strstr(line, "<string>") : 0;
        if (s) { sscanf(s, "<string>%255[^<]", name); break; }
    }
    if (f) fclose(f);
    if (!name[0]) {
        snprintf(p, sizeof p, "%s/Contents/MacOS", app); DIR *d = opendir(p); struct dirent *e;
        while (d && (e = readdir(d))) if (e->d_name[0] != '.') { snprintf(name, sizeof name, "%s", e->d_name); break; }
        if (d) closedir(d);
    }
    snprintf(out, 4096, "%s/Contents/MacOS/%s", app, name);
    return name[0] && !access(out, R_OK);
}

int main(int argc, char **argv, char **envp) {
    int prova = argc > 1 && !strcmp(argv[1], "--prova"), chi = argc > 1 && !strcmp(argv[1], "--principale");
    int first = 1 + (prova || chi); char exe[4096]; struct stat st;
    if (argc <= first) { fprintf(stderr, "osu-mac <programma> [argomenti]\n"); return 2; }
    snprintf(exe, sizeof exe, "%s", argv[first]);
    size_t l = strlen(exe); while (l > 1 && exe[l - 1] == '/') exe[--l] = 0;
    if (!stat(exe, &st) && S_ISDIR(st.st_mode)) { char out[4096]; if (!principale_di(exe, out)) { fprintf(stderr, "%s: ?\n", exe); return 126; } strcpy(exe, out); }
    if (chi) { puts(exe); return 0; }
    if (!prova) {   // l'identita' per i permessi: il programma Mac, non questo caricatore
        char real[4096]; int d = open("/dev/programma", O_WRONLY);
        if (d >= 0) { if (realpath(exe, real)) { ssize_t r = write(d, real, strlen(real)); (void)r; } close(d); }
    }
    if (prova) setenv("OSU_MAC_PROVA", "1", 1);   // si guarda soltanto: niente finestre
    struct img *m = carica(exe, 0);
    if (!m || motivo[0][0]) {
        if (!motivo[0][0]) no("il file è rovinato", "the file is damaged");
        if (prova) for (int l = 0; l < 5; l++) puts(motivo[l]);
        else fprintf(stderr, "osu-mac: %s\n", motivo[lingua()]);
        return 126;
    }
    char **av = argv + first; prepara_sistema(argc - first, av, envp, m->path);
    for (int i = 0; i < nimg && !vuole_cocoa; i++) { uint64_t n; for (int d = 0; d < 2; d++) if (cocoa_sezione(i, d ? "__DATA" : "__DATA_CONST", "__objc_imageinfo", &n)) vuole_cocoa = 1; }
    if (vuole_cocoa && !finestre(argc - first, av, envp, m->path)) {
        no("serve \"Componenti Mac\", che si installa dallo Store", "it needs \"Mac components\", installed from the Store");
        if (prova) for (int l = 0; l < 5; l++) puts(motivo[l]);
        else fprintf(stderr, "osu-mac: %s\n", motivo[lingua()]);
        return 126;
    }
    prepara_thread();
    completa(0);
    if (prova) {
        if (!m->entry) { no("non è un programma da avviare", "it is not a program that can be started"); for (int l = 0; l < 5; l++) puts(motivo[l]); return 126; }
        if (nmanca) { no("si apre, ma alcune funzioni mancano:", "it opens, but some functions are missing:"); for (int l = 0; l < 5; l++) printf("%s%s\n", motivo[l], manca); };
        return 0;
    }
    if (getenv("OSU_MAC_DIAGNOSI") && nmanca) fprintf(stderr, "osu-mac: mancano %d funzioni:%s\n", nmanca, manca);
    g_argc = argc - first; g_argv = av; g_env = envp;
    char *a = malloc(4200); snprintf(a, 4200, "executable_path=%s", m->path); g_apple[0] = a;
    inizia_tutti(m);
    if (m->main_kind == 2) exit(((principale)m->entry)(g_argc, g_argv, g_env, g_apple));
    // Programmi molto vecchi: sullo stack argc, argv, ambiente.
    int ne = 0; while (envp[ne]) ne++;
    u64 *sp = (u64 *)((u64)alloca((g_argc + ne + 8) * 8 + 16) & ~15ull), *q = sp;
    *q++ = g_argc; for (int i = 0; i < g_argc; i++) *q++ = (u64)g_argv[i];
    *q++ = 0; for (int i = 0; i < ne; i++) *q++ = (u64)envp[i];
    *q++ = 0; *q++ = (u64)a; *q = 0;
    __asm__ volatile("mov %0,%%rsp\n xor %%ebp,%%ebp\n jmp *%1" : : "r"(sp), "r"(m->entry));
    __builtin_unreachable();
}
