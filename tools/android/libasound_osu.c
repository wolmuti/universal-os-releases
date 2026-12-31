// libasound.so ridotta alle quindici funzioni che il suono di Waydroid usa:
// riproduce su /dev/audio-osu (48 kHz, stereo, 16 bit); il microfono per ora e' silenzio.
#include <stddef.h>
#include <stdint.h>
extern int open(const char *, int, ...);
extern long write(int, const void *, size_t);
extern int close(int);
extern int usleep(unsigned);
extern void *memset(void *, int, size_t);
extern void *calloc(size_t, size_t);
extern void free(void *);
#define P __attribute__((visibility("default")))
struct par { int formato; unsigned canali, frequenza; unsigned long blocco; };
struct pcm { int fd, stato; struct par p; };
static int larghezza(int f) { return f == 2 ? 2 : f == 0 || f == 1 ? 1 : 4; }

P int snd_pcm_open(struct pcm **o, const char *nome, int verso, int modo) {
    (void)nome; (void)modo;
    struct pcm *p = calloc(1, sizeof *p);
    if (!p) return -12;
    p->fd = -1;
    p->p = (struct par){2, 2, 48000, 4096};
    if (!verso && (p->fd = open("/dev/audio-osu", 02000001)) < 0) { free(p); return -19; }
    *o = p;
    return 0;
}
P int snd_pcm_close(struct pcm *p) { if (p->fd >= 0) close(p->fd); free(p); return 0; }
P size_t snd_pcm_hw_params_sizeof(void) { return 64; }
P int snd_pcm_hw_params_any(struct pcm *p, struct par *h) { *h = p->p; return 0; }
P int snd_pcm_hw_params_set_access(struct pcm *p, struct par *h, int a) { (void)p; (void)h; return a == 3 ? 0 : -22; }
P int snd_pcm_hw_params_set_format(struct pcm *p, struct par *h, int f) {
    if (p->fd >= 0 && f != 2) return -22;
    h->formato = f;
    return 0;
}
P int snd_pcm_hw_params_set_rate_near(struct pcm *p, struct par *h, unsigned *v, int *d) {
    if (p->fd >= 0) *v = 48000;
    h->frequenza = *v;
    if (d) *d = 0;
    return 0;
}
P int snd_pcm_hw_params_set_channels(struct pcm *p, struct par *h, unsigned c) {
    if (p->fd >= 0 && c != 2) return -22;
    h->canali = c;
    return 0;
}
P int snd_pcm_hw_params_set_periods(struct pcm *p, struct par *h, unsigned n, int d) { (void)p; (void)h; (void)n; (void)d; return 0; }
P int snd_pcm_hw_params_set_buffer_size(struct pcm *p, struct par *h, unsigned long n) { (void)p; h->blocco = n; return 0; }
P int snd_pcm_hw_params(struct pcm *p, struct par *h) { p->p = *h; p->stato = 2; return 0; }
P int snd_pcm_prepare(struct pcm *p) { p->stato = 2; return 0; }
P int snd_pcm_state(struct pcm *p) { return p->stato; }
P long snd_pcm_writei(struct pcm *p, const void *b, unsigned long n) {
    size_t t = n * 4, o = 0;
    while (o < t) {
        long k = write(p->fd, (const char *)b + o, t - o);
        // Senza scheda audio il tempo deve passare lo stesso.
        if (k <= 0) { usleep((t - o) * 1000 / 192); break; }
        o += k;
    }
    p->stato = 3;
    return n;
}
P long snd_pcm_readi(struct pcm *p, void *b, unsigned long n) {
    memset(b, 0, n * p->p.canali * larghezza(p->p.formato));
    usleep(n * 1000000ull / (p->p.frequenza ? p->p.frequenza : 48000));
    p->stato = 3;
    return n;
}
