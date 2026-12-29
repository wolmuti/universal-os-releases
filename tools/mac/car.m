// Universal OS - componenti Mac: le immagini e i colori dentro "Assets.car", dove li tengono i programmi fatti con Xcode dal 2013 in poi.
// Scritto da zero osservando i file. Nessun codice di Apple. Licenza: GPL 2 o successiva. LZFSE/LZVN: libreria lzfse (BSD).
#import <AppKit/AppKit.h>
#include <objc/runtime.h>
#include <dlfcn.h>
#include <zlib.h>
typedef uint8_t u8; typedef uint16_t u16; typedef uint32_t u32;
#define PUB __attribute__((visibility("default")))
static u32 B32(const u8 *p) { return p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; } static u32 B16(const u8 *p) { return p[0] << 8 | p[1]; }
static u32 L32(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; } static u32 L16(const u8 *p) { return p[0] | p[1] << 8; }

struct pezzo { const u8 *k, *v; u32 kn, vn; };
@interface OSUCatalogo : NSObject { @public NSData *d; const u8 *p; size_t n; u32 indici, quanti; int na; u32 attr[24]; NSMutableDictionary *nomi; struct pezzo *r; int nr; } @end
@implementation OSUCatalogo
- (const u8 *)blocco:(u32)i n:(u32 *)l { *l = 0; if (i >= quanti || indici + 12 + 8ul * i > n) return 0; u32 a = B32(p + indici + 4 + 8 * i), b = B32(p + indici + 8 + 8 * i); if ((size_t)a + b > n) return 0; *l = b; return p + a; }
- (void)albero:(u32)i a:(void (*)(OSUCatalogo *, struct pezzo))f {
    u32 l; const u8 *t = [self blocco:i n:&l]; if (!t || l < 12) return; u32 nodo = B32(t + 8);
    for (int g = 0; g < 32; g++) { t = [self blocco:nodo n:&l]; if (!t || l < 16) return; if (B16(t)) break; nodo = B32(t + 12); }
    for (int g = 0; g < 65536; g++) {
        u32 c = B16(t + 2), avanti = B32(t + 4); if (12 + 8 * c > l) return;
        for (u32 j = 0; j < c; j++) { struct pezzo z; z.v = [self blocco:B32(t + 12 + 8 * j) n:&z.vn]; z.k = [self blocco:B32(t + 16 + 8 * j) n:&z.kn]; if (z.v && z.k) f(self, z); }
        if (!avanti || !(t = [self blocco:avanti n:&l]) || l < 12) return;
    }
}
static void nome(OSUCatalogo *c, struct pezzo z) { NSString *s = [[[NSString alloc] initWithBytes:z.k length:z.kn encoding:NSUTF8StringEncoding] autorelease]; if (s) [c->nomi setObject:[NSData dataWithBytes:z.v length:z.vn] forKey:s]; }
static void resa(OSUCatalogo *c, struct pezzo z) { if (z.vn < 184 || memcmp(z.v, "ISTC", 4)) return; if (c->nr % 64 == 0) c->r = realloc(c->r, (c->nr + 64) * sizeof *c->r); c->r[c->nr++] = z; }
- (id)initCon:(NSString *)f {
    d = [[NSData alloc] initWithContentsOfMappedFile:f]; p = [d bytes]; n = [d length]; nomi = [NSMutableDictionary new];
    if (n < 32 || memcmp(p, "BOMStore", 8)) { [self release]; return nil; }
    indici = B32(p + 16); u32 v = B32(p + 24), alb[2] = { 0, 0 }; if (indici + 4ul > n || v + 4ul > n) { [self release]; return nil; } quanti = B32(p + indici);
    u32 c = B32(p + v); size_t q = v + 4;
    for (u32 i = 0; i < c && q + 5 <= n; i++) {
        u32 b = B32(p + q), l = p[q + 4]; const char *s = (const char *)p + q + 5; if ((q += 5 + l) > n) break;
        if (l == 9 && !memcmp(s, "FACETKEYS", 9)) alb[0] = b; if (l == 10 && !memcmp(s, "RENDITIONS", 10)) alb[1] = b;
        if (l == 9 && !memcmp(s, "KEYFORMAT", 9)) { u32 m; const u8 *k = [self blocco:b n:&m]; if (k && m >= 12) for (na = L32(k + 8), na = na > 24 ? 24 : na, c = c; na > (int)(m - 12) / 4; na--); if (k) for (int j = 0; j < na; j++) attr[j] = L32(k + 12 + 4 * j); }
    }
    [self albero:alb[0] a:nome]; [self albero:alb[1] a:resa]; return self;
}
- (void)dealloc { free(r); [d release]; [nomi release]; [super dealloc]; }
@end

// Il valore di un attributo nella chiave di una resa.
static int val(OSUCatalogo *c, struct pezzo *z, u32 a) { for (int i = 0; i < c->na; i++) if (c->attr[i] == a) return 2 * i + 2 <= (int)z->kn ? (int)L16(z->k + 2 * i) : 0; return 0; }
static int combacia(OSUCatalogo *c, struct pezzo *z, const u8 *k, int coppie) { for (int i = 0; i < coppie; i++) { u32 a = L16(k + 4 * i); if (a && val(c, z, a) != (int)L16(k + 4 * i + 2)) return 0; } return 1; }

static size_t lz(u8 *o, size_t on, const u8 *s, size_t n) {
    static size_t (*f)(u8 *, size_t, const u8 *, size_t, void *); if (!f) { void *h = dlopen("/opt/mac/lib/liblzfse.so.1", RTLD_NOW) ?: dlopen("liblzfse.so.1", RTLD_NOW); f = h ? dlsym(h, "lzfse_decode_buffer") : 0; } if (!f) return 0;
    return f(o, on, s, n, 0);
}
static int apri(int tipo, u8 *o, size_t on, const u8 *s, size_t n) {
    if (tipo == 0) { memcpy(o, s, n < on ? n : on); return 1; }
    if (tipo == 2) { z_stream z = { 0 }; if (inflateInit2(&z, 47)) return 0; z.next_in = (u8 *)s; z.avail_in = n; z.next_out = o; z.avail_out = on; inflate(&z, Z_FINISH); inflateEnd(&z); return z.total_out > 0; }
    if (tipo == 4) return lz(o, on, s, n) > 0;
    if (tipo == 3) { u8 *t = malloc(n + 16); memcpy(t, "bvxn", 4); u32 a = on, b = n; memcpy(t + 4, &a, 4); memcpy(t + 8, &b, 4); memcpy(t + 12, s, n); memcpy(t + 12 + n, "bvx$", 4); size_t r = lz(o, on, t, n + 16); free(t); return r > 0; }
    return 0;
}
// I punti di una resa, in RGBA con il colore gia' moltiplicato per la trasparenza.
static u8 *punti(OSUCatalogo *c, struct pezzo *z, int *pw, int *ph, int prof) {
    const u8 *v = z->v, *q = v + 184, *fine = v + z->vn; u32 w = L32(v + 12), h = L32(v + 16), fmt = L32(v + 24), tl = L32(v + 168), riga = 0, legame = 0; int tipo_l = L16(v + 36);
    if (!w || !h || w > 8192 || h > 8192 || 184ul + tl > z->vn) return 0;
    for (u32 i = 0; i + 8 <= tl; ) { u32 t = L32(q + i), l = L32(q + i + 4); if (i + 8ul + l > tl) break; if (t == 1007 && l >= 4) riga = L32(q + i + 8); if (t == 1010 && l >= 28) legame = i + 8; i += 8 + l; }
    if (tipo_l == 1003) {   // sta dentro un'immagine piu' grande
        if (!legame || prof) return 0; const u8 *k = q + legame; int x = L32(k + 8), y = L32(k + 12), W = 0, H = 0, np = L16(k + 26) / 4;
        for (int i = 0; i < c->nr; i++) if (L16(c->r[i].v + 36) == 1004 && combacia(c, &c->r[i], k + 28, np)) {
            u8 *g = punti(c, &c->r[i], &W, &H, 1), *o = 0; if (!g) return 0;
            if (x >= 0 && y >= 0 && x + (int)w <= W && y + (int)h <= H) { o = malloc(4ul * w * h); for (u32 j = 0; j < h; j++) memcpy(o + 4ul * w * j, g + 4ul * (W * (H - y - h + j) + x), 4 * w); *pw = w; *ph = h; }
            free(g); return o;
        }
        return 0;
    }
    int bpp = fmt == 0x42475241 || fmt == 0x41524742 ? 4 : fmt == 0x47413820 ? 2 : 0; const u8 *s = q + tl; if (!bpp || s + 16 > fine || memcmp(s, "MLEC", 4)) return 0;
    if (riga < w * bpp) riga = w * bpp;
    u32 blocchi = L32(s + 4) & 1, tipo = L32(s + 8), len = L32(s + 12); s += 16; u8 *g = calloc(riga, h + 1); int ok = 1; u32 fatte = 0;
    if (tipo == 1) {        // ripetizioni, riga per riga
        const u8 *b = s; riga = w * bpp; 
        for (u32 y = 0; y < h && b + 16 + 4 * y <= fine; y++) {
            const u8 *t = b + L32(b + 12 + 4 * y); u8 *o = g + (size_t)riga * y, *of = o + riga;
            while (o < of && t + 4 + bpp <= fine) { u32 k = L32(t); t += 4; int rip = k >> 31; k &= 0x7FFFFFFF; if (!k || k > (size_t)(of - o) / bpp) break;
                if (rip) { while (k--) { memcpy(o, t, bpp); o += bpp; } t += bpp; } else { if (t + (size_t)k * bpp > fine) break; memcpy(o, t, k * bpp); o += k * bpp; t += k * bpp; } }
        }
    } else if (blocchi) for (u32 i = 0; i < len && s + 20 <= fine && !memcmp(s, "KCBC", 4); i++) { u32 nr = L32(s + 12), l = L32(s + 16); s += 20; if (s + l > fine || fatte + nr > h) break; ok &= apri(tipo, g + (size_t)riga * fatte, (size_t)riga * nr, s, l); fatte += nr; s += l; }
    else ok = s + len <= fine && apri(tipo, g, (size_t)riga * h, s, len);
    if (!ok) { if (getenv("OSU_MAC_DIAGNOSI")) fprintf(stderr, "osu-mac: Assets.car, immagine compressa in modo sconosciuto (%u)\n", tipo); free(g); return 0; }
    u8 *o = malloc(4ul * w * h);
    for (u32 y = 0; y < h; y++) for (u32 x = 0; x < w; x++) { u8 *a = g + (size_t)riga * y + x * bpp, *b = o + 4ul * (w * y + x); if (bpp == 4) { b[0] = a[2]; b[1] = a[1]; b[2] = a[0]; b[3] = a[3]; } else { b[0] = b[1] = b[2] = a[0]; b[3] = a[1]; } }
    free(g); *pw = w; *ph = h; return o;
}

static OSUCatalogo *di_bundle(NSBundle *b) {
    static NSMutableDictionary *t; if (!t) t = [NSMutableDictionary new]; NSString *f = [[b resourcePath] stringByAppendingPathComponent:@"Assets.car"]; if (!f) return nil;
    id c = [t objectForKey:f]; if (!c) { c = [[NSFileManager defaultManager] isReadableFileAtPath:f] ? [[[OSUCatalogo alloc] initCon:f] autorelease] : nil; [t setObject:c ?: [NSNull null] forKey:f]; } return c == [NSNull null] ? nil : c;
}
static NSImage *dal_catalogo(OSUCatalogo *c, NSString *n) {
    NSData *k = [c->nomi objectForKey:n]; if ([k length] < 6) return nil; const u8 *b = [k bytes]; int np = L16(b + 4); if (6 + 4 * np > (int)[k length]) return nil;
    NSImage *im = nil; u8 fatto[8] = { 0 };
    for (int giro = 0; giro < 2; giro++) for (int i = 0; i < c->nr; i++) {
        struct pezzo *z = &c->r[i]; u32 sc = L32(z->v + 20) / 100; if (!combacia(c, z, b + 6, np) || (val(c, z, 7) && !giro) || sc < 1 || sc > 3) continue;
        int id_i = val(c, z, 8) || val(c, z, 9); if (id_i || fatto[sc]) continue;
        int w, h; u8 *p = punti(c, z, &w, &h, 0); if (!p) continue; fatto[sc] = 1;
        NSBitmapImageRep *r = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:4 * w bitsPerPixel:32];
        memcpy([r bitmapData], p, 4ul * w * h); free(p); NSSize g = NSMakeSize(w / (double)sc, h / (double)sc); [r setSize:g];
        if (!im) { im = [[[NSImage alloc] initWithSize:g] autorelease]; } if (sc == 1) [im setSize:g]; [im addRepresentation:r]; [r release];
        // I disegni a un solo colore prendono quello del testo.
        if (((L32(z->v + 8) >> 3) & 1 || [n hasSuffix:@"Template"]) && [im respondsToSelector:@selector(setTemplate:)]) [im setTemplate:YES];
    }
    return im;
}
static NSColor *colore_catalogo(OSUCatalogo *c, NSString *n) {
    NSData *k = [c->nomi objectForKey:n]; if ([k length] < 6) return nil; const u8 *b = [k bytes]; int np = L16(b + 4); if (6 + 4 * np > (int)[k length]) return nil;
    for (int i = 0; i < c->nr; i++) { struct pezzo *z = &c->r[i]; if (L16(z->v + 36) != 1009 || !combacia(c, z, b + 6, np) || val(c, z, 7)) continue;
        const u8 *s = z->v + 184 + L32(z->v + 168); if (s + 16 > z->v + z->vn || memcmp(s, "RLOC", 4)) continue; u32 m = L32(s + 12); double x[4]; if (m > 4 || s + 16 + 8 * m > z->v + z->vn) continue; memcpy(x, s + 16, 8 * m);
        return m == 4 ? [NSColor colorWithCalibratedRed:x[0] green:x[1] blue:x[2] alpha:x[3]] : m == 2 ? [NSColor colorWithCalibratedWhite:x[0] alpha:x[1]] : nil; }
    return nil;
}
static id cerca_ovunque(NSString *n, id (*f)(OSUCatalogo *, NSString *)) {
    id c = di_bundle([NSBundle mainBundle]), r = c ? f(c, n) : nil; if (r) return r;
    for (int g = 0; g < 2; g++) for (NSBundle *b in g ? [NSBundle allFrameworks] : [NSBundle allBundles]) if ((c = di_bundle(b)) && (r = f(c, n))) return r;
    return nil;
}
static id (*per_nome_vero)(id, SEL, NSString *);
static id per_nome(id s, SEL c, NSString *n) { if (!n) return nil; id i = per_nome_vero(s, c, n); if (!i && (i = cerca_ovunque(n, dal_catalogo))) [[i retain] setName:n]; return i; }
PUB NSImage *osu_car_immagine(NSBundle *b, NSString *n) { OSUCatalogo *c = di_bundle(b); return c ? dal_catalogo(c, n) : nil; }
PUB NSColor *osu_car_colore(NSBundle *b, NSString *n) { OSUCatalogo *c = b ? di_bundle(b) : nil; return c ? colore_catalogo(c, n) : cerca_ovunque(n, colore_catalogo); }
@interface NSColor (OSUCar) @end
@implementation NSColor (OSUCar) + (NSColor *)colorNamed:(NSString *)n { return osu_car_colore(nil, n); } + (NSColor *)colorNamed:(NSString *)n bundle:(NSBundle *)b { return osu_car_colore(b, n); } @end
void car_prepara(void) { Method m = class_getClassMethod([NSImage class], @selector(imageNamed:)); per_nome_vero = (void *)method_setImplementation(m, (IMP)per_nome); }
