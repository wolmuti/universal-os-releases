// gralloc.osu: la memoria grafica di gralloc.default, piu' lo schermo della nostra finestra.
// Quello delle immagini di Waydroid non apre mai il framebuffer.
// A 32 bit serve solo a leggere i filmati nel servizio dei suoni e dei video.
#include <stddef.h>
#include <stdint.h>
extern void *dlopen(const char *, int);
extern void *dlsym(void *, const char *);
extern void *memcpy(void *, const void *, size_t);
extern int memcmp(const void *, const void *, size_t);
extern int strcmp(const char *, const char *);
extern void *calloc(size_t, size_t);
extern void free(void *);
extern int open(const char *, int, ...);
extern int ioctl(int, unsigned long, ...);
extern void *mmap(void *, size_t, int, int, int, long);
extern int close(int);
extern int __android_log_print(int, const char *, const char *, ...);

struct piani;
struct mod {
    uint32_t tag;
    uint16_t api, hal;
    const char *id, *name, *author;
    struct methods { int (*open)(const struct mod *, const char *, void **); } *methods;
    void *dso;
    unsigned long reserved[32 - 7];
    // gralloc_module_t
    int (*reg)(void), (*unreg)(void);
    int (*lock)(const struct mod *, const void *, int, int, int, int, int, void **);
    int (*unlock)(const struct mod *, const void *);
    int (*perform)(void);
    int (*lock_ycbcr)(const struct mod *, const void *, int, int, int, int, int, struct piani *);
};
struct piani { // android_ycbcr
    void *y, *cb, *cr;
    size_t passo_y, passo_c, salto;
    uint32_t reserved[8];
};
#define TUTTO (sizeof(long) == 8 ? 0x2b0 : 0x1c0) // private_module_t di gralloc.default
enum { EINVAL = 22, ENODEV = 19, ENOMEM = 12 };
__attribute__((visibility("default"))) union { struct mod m; char spazio[TUTTO]; } HMI = {.m = {.tag = 'H' << 24 | 'W' << 16 | 'M' << 8 | 'T'}};

#ifdef __LP64__
struct fb {
    uint32_t tag, version;
    const struct mod *module;
    uint64_t reserved[12];
    int (*close)(struct fb *);
    uint32_t flags, width, height;
    int stride, format;
    float xdpi, ydpi, fps;
    int min_swap, max_swap, buffers, res[7];
    int (*swap)(struct fb *, int);
    int (*rect)(struct fb *, int, int, int, int);
    int (*post)(struct fb *, const void *);
    int (*done)(struct fb *);
    void (*dump)(struct fb *, char *, int);
    int (*enable)(struct fb *, int);
    void *res2[6];
    int fd;
    uint32_t *px;
};
_Static_assert(offsetof(struct fb, width) == 0x7c && offsetof(struct fb, post) == 0xd0, "framebuffer_device_t");
_Static_assert(offsetof(struct fb, close) == 0x70 && offsetof(struct mod, perform) == 0x118, "hw_module_t");

static int fb_post(struct fb *d, const void *buf) {
    void *v = 0;
    if (d->module->lock(d->module, buf, 3, 0, 0, d->width, d->height, &v) || !v) return -EINVAL;
    uint32_t w = d->width, a = ~0u, b = 0;
    for (uint32_t y = 0; y < d->height; y++) {
        const uint32_t *s = (const uint32_t *)v + y * w;
        uint32_t *t = d->px + y * w, diff = 0;
        // Android tiene rosso e blu scambiati rispetto al desktop.
        for (uint32_t x = 0; x < w; x++) {
            uint32_t c = s[x], n = (c & 0xFF00) | (c & 0xFF) << 16 | (c >> 16 & 0xFF);
            diff |= t[x] ^ n;
            t[x] = n;
        }
        if (diff) {
            if (a == ~0u) a = y;
            b = y + 1;
        }
    }
    d->module->unlock(d->module, buf);
    if (b) ioctl(d->fd, 0x4F02, (unsigned long)(a | b << 16));
    return 0;
}
static int fb_swap(struct fb *d, int n) { (void)d; (void)n; return 0; }
static int fb_close(struct fb *d) { close(d->fd); free(d); return 0; }
#endif

// I filmati escono dai decodificatori in YV12, che gralloc.default non conosce: la memoria si chiede come se
// fosse un'immagine a colori lunga una riga, e le misure vere stanno negli ultimi byte.
struct memoria { // alloc_device_t
    uint32_t tag, version;
    const struct mod *module;
    unsigned long reserved[12];
    int (*close)(struct memoria *);
    int (*alloc)(struct memoria *, int, int, int, int, const void **, int *);
};
enum { RGBA = 1, YUV_420 = 0x23, YV12 = 0x32315659, FIRMA = 0x5659554F, MISURE = 32 };
static int (*apri_memoria)(const struct mod *, const char *, void **);
static int (*alloc_colori)(struct memoria *, int, int, int, int, const void **, int *);

static uint32_t *misure(const struct mod *m, const void *h, void **base) {
    if (m->lock(m, h, 3, 0, 0, 0, 0, base) || !*base) return 0;
    m->unlock(m, h);
    int size = ((const int *)h)[6]; // private_handle_t: dopo versione, conteggi, file, sigla e opzioni
    uint32_t *t = (uint32_t *)((char *)*base + size - MISURE);
    return size > MISURE ? t : 0;
}
static int alloca(struct memoria *d, int w, int h, int f, int uso, const void **out, int *passo) {
    if (f != YV12 && f != YUV_420) return alloc_colori(d, w, h, f, uso, out, passo);
    if (w <= 0 || h <= 0 || w > 16384 || h > 16384) return -EINVAL;
    int py = (w + 15) & ~15, pc = (py / 2 + 15) & ~15, hc = (h + 1) / 2, altro;
    int tot = (py * h + 2 * pc * hc + MISURE + 4095) & ~4095;
    int r = alloc_colori(d, tot / 4, 1, RGBA, uso, out, &altro);
    if (r) return r;
    void *b;
    uint32_t *t = misure(&HMI.m, *out, &b);
    if (t) t[0] = FIRMA, t[1] = py, t[2] = pc, t[3] = h;
    *passo = py;
    return 0;
}
static int blocca_piani(const struct mod *m, const void *h, int uso, int l, int a, int w, int k, struct piani *p) {
    (void)uso, (void)l, (void)a, (void)w, (void)k;
    void *b = 0;
    uint32_t *t = misure(m, h, &b);
    if (!t || t[0] != FIRMA) return -EINVAL;
    char *y = b;
    *p = (struct piani){.y = y, .cr = y + t[1] * t[3], .passo_y = t[1], .passo_c = t[2], .salto = 1};
    p->cb = (char *)p->cr + t[2] * ((t[3] + 1) / 2);
    return 0;
}

static int apri(const struct mod *m, const char *name, void **out) {
    if (strcmp(name, "fb0")) {
        int r = apri_memoria(m, name, out);
        struct memoria *d = *out;
        if (!r && d->alloc != alloca) alloc_colori = d->alloc, d->alloc = alloca;
        return r;
    }
#ifdef __LP64__
    int fd = open("/dev/graphics/fb0", 02000002);
    uint32_t v[40] = {0};
    if (fd < 0 || ioctl(fd, 0x4600, v) < 0) return -ENODEV;
    void *p = mmap(0, (size_t)v[0] * v[1] * 4, 3, 1, fd, 0);
    if (p == (void *)-1) return -ENOMEM;
    struct fb *d = calloc(1, sizeof *d);
    d->tag = 'H' << 24 | 'W' << 16 | 'D' << 8 | 'T';
    d->module = m;
    d->close = fb_close;
    d->width = d->stride = v[0];
    d->height = v[1];
    d->format = 1; // RGBA_8888
    d->xdpi = d->ydpi = 160;
    d->fps = 60;
    d->min_swap = d->max_swap = d->buffers = 1;
    d->swap = fb_swap;
    d->post = fb_post;
    d->fd = fd;
    d->px = p;
    *out = d;
    return 0;
#else
    return -ENODEV;
#endif
}
static struct methods metodi = {apri};

__attribute__((constructor)) static void prepara(void) {
    void *h = dlopen(sizeof(long) == 8 ? "/vendor/lib64/hw/gralloc.default.so" : "/vendor/lib/hw/gralloc.default.so", 2);
    const struct mod *g = h ? dlsym(h, "HMI") : 0;
    if (!g) {
        __android_log_print(6, "gralloc.osu", "manca gralloc.default");
        return;
    }
    memcpy(&HMI, g, TUTTO);
    apri_memoria = g->methods->open;
    HMI.m.methods = &metodi;
    HMI.m.lock_ycbcr = blocca_piani;
}
