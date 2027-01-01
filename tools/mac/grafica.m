// Le funzioni di disegno del Mac (CoreGraphics, un po' di CoreText e ImageIO) sopra cairo.
// Le trova cocoa_trova per nome. Coordinate con la y verso l'alto, come sul Mac.
#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#include <cairo/cairo.h>
#include <objc/runtime.h>
#include <math.h>
typedef double F; typedef uint8_t u8; typedef uint32_t u32;
typedef struct { F a, b, c, d, tx, ty; } Affine;
#define VIS __attribute__((visibility("default")))

// ---------------- oggetti ----------------

enum { SPAZIO, COLORE, DATI, IMMAGINE, CONTESTO, PERCORSO, SFUMATURA, STRATO, SORGENTE, DESTINO, CARATTERE, RIGA, FUNZIONE, OMBRA };
@interface OSUGrafica : NSObject { @public int tipo; }
@end
@implementation OSUGrafica
@end
@interface OSUSpazio : OSUGrafica { @public int modello, comp; NSString *nome; OSUSpazio *base; NSData *tavola; int ultimo; } @end
@implementation OSUSpazio
- (void)dealloc { [nome release]; [base release]; [tavola release]; [super dealloc]; }
@end
@interface OSUColore : OSUGrafica { @public F v[5]; int n; OSUSpazio *sp; } @end
@implementation OSUColore
- (void)dealloc { [sp release]; [super dealloc]; }
@end
@interface OSUDati : OSUGrafica { @public NSData *d; void (*libera)(void *, const void *, size_t); void *info; const void *p; size_t n; } @end
@implementation OSUDati
- (void)dealloc { [d release]; if (libera) libera(info, p, n); [super dealloc]; }
@end
@interface OSUImmagine : OSUGrafica { @public size_t w, h, bpc, bpp, bpr; OSUSpazio *sp; u32 info; OSUDati *dati; int maschera, intento; F *decode; cairo_surface_t *s, *sr; } @end
@implementation OSUImmagine
- (void)dealloc { [sp release]; [dati release]; free(decode); if (s) cairo_surface_destroy(s); if (sr) cairo_surface_destroy(sr); [super dealloc]; }
@end
struct passo { int t; F x[6]; };
@interface OSUPercorso : OSUGrafica { @public struct passo *p; int n, cap; } @end
@implementation OSUPercorso
- (void)dealloc { free(p); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { OSUPercorso *q = [OSUPercorso new]; q->tipo = PERCORSO; q->n = q->cap = n; q->p = malloc(n * sizeof *p + 1); memcpy(q->p, p, n * sizeof *p); return q; }
@end
@interface OSUSfumatura : OSUGrafica { @public int n; F *pos, *col; } @end
@implementation OSUSfumatura
- (void)dealloc { free(pos); free(col); [super dealloc]; }
@end
struct stato { F fill[4], stroke[4], alpha, lw, miter; int cap, join, blend, interp, aa; F dash[16], fase; int ndash; Affine m; OSUImmagine *mask; NSRect mr; };
@interface OSUContesto : OSUGrafica { @public
    cairo_t *cr; cairo_surface_t *s; id finestra;   // finestra: il contesto di GNUstep
    int scambia, conv, grigio; u8 *dati, *miei; size_t w, h, bpc, bpp, bpr; u32 info; OSUSpazio *sp;
    struct stato st[40]; int ns; cairo_matrix_t base; Affine testo; F tx, ty; NSString *font; F corpo; }
@end
@implementation OSUContesto
- (void)dealloc { if (!finestra) { if (cr) cairo_destroy(cr); if (s) cairo_surface_destroy(s); } free(miei); [sp release]; [font release]; [super dealloc]; }
@end
@interface OSUStrato : OSUGrafica { @public OSUContesto *c; NSSize mis; } @end
@implementation OSUStrato
- (void)dealloc { [c release]; [super dealloc]; }
@end
@interface OSUSorgente : OSUGrafica { @public NSArray *reps; NSString *uti; } @end
@implementation OSUSorgente
- (void)dealloc { [reps release]; [uti release]; [super dealloc]; }
@end
@interface OSUDestino : OSUGrafica { @public id dove; NSString *uti; NSMutableArray *reps; } @end
@implementation OSUDestino
- (void)dealloc { [dove release]; [uti release]; [reps release]; [super dealloc]; }
@end
@interface OSUCarattere : OSUGrafica { @public NSString *nome; F corpo; int grasso, corsivo; } @end
@implementation OSUCarattere
- (void)dealloc { [nome release]; [super dealloc]; }
@end
@interface OSURiga : OSUGrafica { @public NSAttributedString *s; } @end
@implementation OSURiga
- (void)dealloc { [s release]; [super dealloc]; }
@end
#define NUOVO(C, T) ({ C *_o = [C new]; _o->tipo = T; _o; })
#define PRESO(p) VIS id p##Retain(id x) { return [x retain]; } VIS void p##Release(id x) { [x release]; }
PRESO(CGColorSpace) PRESO(CGColor) PRESO(CGImage) PRESO(CGContext) PRESO(CGPath) PRESO(CGDataProvider) PRESO(CGDataConsumer) PRESO(CGGradient) PRESO(CGLayer) PRESO(CGFunction) PRESO(CGShading) PRESO(CGPattern) PRESO(CGFont)

// ---------------- matrici ----------------

VIS const Affine CGAffineTransformIdentity = { 1, 0, 0, 1, 0, 0 };
VIS Affine CGAffineTransformMake(F a, F b, F c, F d, F x, F y) { return (Affine){ a, b, c, d, x, y }; }
VIS Affine CGAffineTransformConcat(Affine p, Affine q) { return (Affine){ p.a * q.a + p.b * q.c, p.a * q.b + p.b * q.d, p.c * q.a + p.d * q.c, p.c * q.b + p.d * q.d, p.tx * q.a + p.ty * q.c + q.tx, p.tx * q.b + p.ty * q.d + q.ty }; }
VIS Affine CGAffineTransformMakeTranslation(F x, F y) { return (Affine){ 1, 0, 0, 1, x, y }; }
VIS Affine CGAffineTransformMakeScale(F x, F y) { return (Affine){ x, 0, 0, y, 0, 0 }; }
VIS Affine CGAffineTransformMakeRotation(F t) { return (Affine){ cos(t), sin(t), -sin(t), cos(t), 0, 0 }; }
VIS Affine CGAffineTransformTranslate(Affine m, F x, F y) { return CGAffineTransformConcat(CGAffineTransformMakeTranslation(x, y), m); }
VIS Affine CGAffineTransformScale(Affine m, F x, F y) { return CGAffineTransformConcat(CGAffineTransformMakeScale(x, y), m); }
VIS Affine CGAffineTransformRotate(Affine m, F t) { return CGAffineTransformConcat(CGAffineTransformMakeRotation(t), m); }
VIS Affine CGAffineTransformInvert(Affine m) { F d = m.a * m.d - m.b * m.c; if (!d) return m; return (Affine){ m.d / d, -m.b / d, -m.c / d, m.a / d, (m.c * m.ty - m.d * m.tx) / d, (m.b * m.tx - m.a * m.ty) / d }; }
VIS bool CGAffineTransformIsIdentity(Affine m) { return !memcmp(&m, &CGAffineTransformIdentity, sizeof m); }
VIS bool CGAffineTransformEqualToTransform(Affine m, Affine n) { return !memcmp(&m, &n, sizeof m); }
VIS NSPoint CGPointApplyAffineTransform(NSPoint p, Affine m) { return NSMakePoint(p.x * m.a + p.y * m.c + m.tx, p.x * m.b + p.y * m.d + m.ty); }
VIS NSSize CGSizeApplyAffineTransform(NSSize p, Affine m) { return NSMakeSize(p.width * m.a + p.height * m.c, p.width * m.b + p.height * m.d); }
VIS NSRect CGRectApplyAffineTransform(NSRect r, Affine m) {
    F x0 = INFINITY, y0 = INFINITY, x1 = -INFINITY, y1 = -INFINITY;
    for (int i = 0; i < 4; i++) { NSPoint p = CGPointApplyAffineTransform(NSMakePoint(i & 1 ? NSMaxX(r) : r.origin.x, i & 2 ? NSMaxY(r) : r.origin.y), m); x0 = fmin(x0, p.x); x1 = fmax(x1, p.x); y0 = fmin(y0, p.y); y1 = fmax(y1, p.y); }
    return NSMakeRect(x0, y0, x1 - x0, y1 - y0);
}
VIS const NSRect CGRectNull = { { INFINITY, INFINITY }, { 0, 0 } };
VIS const NSRect CGRectInfinite = { { -8.98846567431158e307, -8.98846567431158e307 }, { 1.7976931348623157e308, 1.7976931348623157e308 } };
VIS bool CGRectIsNull(NSRect r) { return isinf(r.origin.x) || isinf(r.origin.y); }
VIS bool CGRectIsInfinite(NSRect r) { return r.size.width > 1e300; }
VIS bool CGRectContainsRect(NSRect a, NSRect b) { return b.origin.x >= a.origin.x && b.origin.y >= a.origin.y && NSMaxX(b) <= NSMaxX(a) && NSMaxY(b) <= NSMaxY(a); }
VIS bool CGRectIntersectsRect(NSRect a, NSRect b) { return NSIntersectsRect(a, b); }
VIS NSRect CGRectStandardize(NSRect r) { if (r.size.width < 0) { r.origin.x += r.size.width; r.size.width *= -1; } if (r.size.height < 0) { r.origin.y += r.size.height; r.size.height *= -1; } return r; }
VIS bool CGPointEqualToPoint(NSPoint a, NSPoint b) { return a.x == b.x && a.y == b.y; }
VIS bool CGSizeEqualToSize(NSSize a, NSSize b) { return a.width == b.width && a.height == b.height; }

// ---------------- colori ----------------

static OSUSpazio *spazio(int modello, int comp) { static OSUSpazio *f[4]; OSUSpazio *s = f[modello]; if (!s) { s = f[modello] = NUOVO(OSUSpazio, SPAZIO); s->modello = modello; s->comp = comp; } return [s retain]; }
VIS id CGColorSpaceCreateDeviceGray(void) { return spazio(0, 1); }
VIS id CGColorSpaceCreateDeviceRGB(void) { return spazio(1, 3); }
VIS id CGColorSpaceCreateDeviceCMYK(void) { return spazio(2, 4); }
VIS id CGColorSpaceCreateWithName(id n) { NSString *s = [n description]; return [s rangeOfString:@"Gray"].length ? spazio(0, 1) : [s rangeOfString:@"CMYK"].length ? spazio(2, 4) : spazio(1, 3); }
VIS id CGColorSpaceCreateWithPlatformColorSpace(void *p) { return spazio(1, 3); }
VIS id CGColorSpaceCreateWithICCProfile(id p) { return spazio(1, 3); }
VIS id CGColorSpaceCreateWithICCData(id p) { return spazio(1, 3); }
VIS id CGColorSpaceCreateICCBased(size_t n, F *r, id p, id alt) { return n == 1 ? spazio(0, 1) : n == 4 ? spazio(2, 4) : spazio(1, 3); }
VIS id CGColorSpaceCreateCalibratedRGB(void) { return spazio(1, 3); }
VIS id CGColorSpaceCreateCalibratedGray(void) { return spazio(0, 1); }
VIS id CGColorSpaceCreatePattern(id b) { return spazio(1, 3); }
VIS id CGColorSpaceCreateIndexed(OSUSpazio *b, size_t ultimo, const u8 *t) { OSUSpazio *s = NUOVO(OSUSpazio, SPAZIO); s->modello = 5; s->comp = 1; s->base = [b retain]; s->ultimo = ultimo; s->tavola = [[NSData alloc] initWithBytes:t length:(ultimo + 1) * b->comp]; return s; }
VIS size_t CGColorSpaceGetNumberOfComponents(OSUSpazio *s) { return s ? s->comp : 0; }
VIS int CGColorSpaceGetModel(OSUSpazio *s) { return s ? s->modello : -1; }
VIS id CGColorSpaceGetBaseColorSpace(OSUSpazio *s) { return s ? s->base : nil; }
VIS size_t CGColorSpaceGetColorTableCount(OSUSpazio *s) { return s && s->tavola ? s->ultimo + 1 : 0; }
VIS void CGColorSpaceGetColorTable(OSUSpazio *s, u8 *t) { if (s) memcpy(t, [s->tavola bytes], [s->tavola length]); }
VIS id CGColorSpaceCopyICCProfile(id s) { return nil; }
VIS id CGColorSpaceCopyName(id s) { return @"kCGColorSpaceSRGB"; }

static void in_rgb(int modello, const F *v, F a, F *o) {
    if (modello == 0) o[0] = o[1] = o[2] = v[0];
    else if (modello == 2) for (int i = 0; i < 3; i++) o[i] = (1 - v[i]) * (1 - v[3]);
    else for (int i = 0; i < 3; i++) o[i] = v[i];
    o[3] = a;
}
VIS id CGColorCreate(OSUSpazio *s, const F *v) { OSUColore *c = NUOVO(OSUColore, COLORE); if (!s) s = [spazio(1, 3) autorelease]; c->sp = [s retain]; c->n = s->comp + 1; memcpy(c->v, v, c->n * sizeof(F)); return c; }
VIS id CGColorCreateGenericRGB(F r, F g, F b, F a) { F v[4] = { r, g, b, a }; return CGColorCreate([spazio(1, 3) autorelease], v); }
VIS id CGColorCreateSRGB(F r, F g, F b, F a) { return CGColorCreateGenericRGB(r, g, b, a); }
VIS id CGColorCreateGenericGray(F w, F a) { F v[2] = { w, a }; return CGColorCreate([spazio(0, 1) autorelease], v); }
VIS id CGColorCreateGenericCMYK(F c, F m, F y, F k, F a) { F v[5] = { c, m, y, k, a }; return CGColorCreate([spazio(2, 4) autorelease], v); }
VIS id CGColorCreateCopyWithAlpha(OSUColore *c, F a) { F v[5]; memcpy(v, c->v, sizeof v); v[c->n - 1] = a; return CGColorCreate(c->sp, v); }
VIS id CGColorCreateCopy(OSUColore *c) { return CGColorCreate(c->sp, c->v); }
VIS id CGColorGetConstantColor(id n) { NSString *s = [n description]; static OSUColore *k[3]; int i = [s rangeOfString:@"White"].length ? 1 : [s rangeOfString:@"Clear"].length ? 2 : 0; if (!k[i]) k[i] = CGColorCreateGenericGray(i == 1, i != 2); return k[i]; }
VIS const F *CGColorGetComponents(OSUColore *c) { return c ? c->v : 0; }
VIS size_t CGColorGetNumberOfComponents(OSUColore *c) { return c ? c->n : 0; }
VIS F CGColorGetAlpha(OSUColore *c) { return c ? c->v[c->n - 1] : 0; }
VIS id CGColorGetColorSpace(OSUColore *c) { return c ? c->sp : nil; }
VIS bool CGColorEqualToColor(OSUColore *a, OSUColore *b) { return a == b || (a && b && a->n == b->n && !memcmp(a->v, b->v, a->n * sizeof(F))); }
static void colore(id c, F *o) {
    if ([c isKindOfClass:[OSUColore class]]) { OSUColore *k = c; in_rgb(k->sp->modello, k->v, k->v[k->n - 1], o); }
    else if ([c isKindOfClass:[NSColor class]]) { NSColor *k = [c colorUsingColorSpaceName:NSDeviceRGBColorSpace]; CGFloat r = 0, g = 0, b = 0, a = 1; [k getRed:&r green:&g blue:&b alpha:&a]; o[0] = r; o[1] = g; o[2] = b; o[3] = a; }
}
@implementation NSColor (OSUCG)
- (id)CGColor { F o[4] = { 0, 0, 0, 1 }; colore(self, o); return [CGColorCreateGenericRGB(o[0], o[1], o[2], o[3]) autorelease]; }
+ (NSColor *)colorWithCGColor:(id)c { F o[4] = { 0, 0, 0, 1 }; if (!c) return nil; colore(c, o); return [NSColor colorWithDeviceRed:o[0] green:o[1] blue:o[2] alpha:o[3]]; }
@end

// ---------------- dati e immagini ----------------

VIS id CGDataProviderCreateWithData(void *info, const void *p, size_t n, void (*l)(void *, const void *, size_t)) { OSUDati *d = NUOVO(OSUDati, DATI); d->d = [[NSData alloc] initWithBytesNoCopy:(void *)p length:n freeWhenDone:NO]; d->libera = l; d->info = info; d->p = p; d->n = n; return d; }
VIS id CGDataProviderCreateWithCFData(NSData *x) { if (!x) return nil; OSUDati *d = NUOVO(OSUDati, DATI); d->d = [x copy]; return d; }
VIS id CGDataProviderCreateWithURL(NSURL *u) { return CGDataProviderCreateWithCFData([NSData dataWithContentsOfURL:u]); }
VIS id CGDataProviderCreateWithFilename(const char *f) { return CGDataProviderCreateWithCFData([NSData dataWithContentsOfFile:[NSString stringWithUTF8String:f]]); }
struct diretti { u32 v; const void *(*punta)(void *); void (*lascia)(void *, const void *); size_t (*prendi)(void *, void *, off_t, size_t); void (*libera)(void *); };
VIS id CGDataProviderCreateDirect(void *info, off_t n, const struct diretti *k) {
    NSMutableData *d = [NSMutableData dataWithLength:n];
    if (k->prendi) k->prendi(info, [d mutableBytes], 0, n); else if (k->punta) { const void *p = k->punta(info); if (p) memcpy([d mutableBytes], p, n); if (k->lascia) k->lascia(info, p); }
    if (k->libera) k->libera(info);
    return CGDataProviderCreateWithCFData(d);
}
VIS id CGDataProviderCopyData(OSUDati *d) { return d ? [d->d copy] : nil; }

VIS id CGImageCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t bpr, OSUSpazio *sp, u32 info, OSUDati *p, const F *dec, bool interp, int intento) {
    if (!w || !h || !p) return nil;
    OSUImmagine *i = NUOVO(OSUImmagine, IMMAGINE); i->w = w; i->h = h; i->bpc = bpc; i->bpp = bpp; i->bpr = bpr; i->sp = [sp retain]; i->info = info; i->dati = [p retain]; i->intento = intento;
    if (dec) { int n = (sp ? sp->comp : 1) * 2; i->decode = malloc(n * sizeof(F)); memcpy(i->decode, dec, n * sizeof(F)); }
    return i;
}
VIS id CGImageMaskCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t bpr, OSUDati *p, const F *dec, bool interp) { OSUImmagine *i = CGImageCreate(w, h, bpc, bpp, bpr, nil, 0, p, dec, interp, 0); if (i) i->maschera = 1; return i; }

static u32 premul(u32 r, u32 g, u32 b, u32 a) { r = (r * a + 127) / 255; g = (g * a + 127) / 255; b = (b * a + 127) / 255; return a << 24 | r << 16 | g << 8 | b; }
// I punti di un'immagine come li vuole cairo.
static cairo_surface_t *superficie(OSUImmagine *i) {
    if (i->s) return i->s;
    i->s = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, i->w, i->h);
    u8 *o = cairo_image_surface_get_data(i->s); int st = cairo_image_surface_get_stride(i->s);
    const u8 *d = [i->dati->d bytes]; size_t n = [i->dati->d length];
    int al = i->info & 31, ord = i->info >> 12 & 7, comp = i->sp ? i->sp->comp : 1, mod = i->sp ? i->sp->modello : 0, B = i->bpp / 8;
    int prima = al == 2 || al == 4 || al == 6, ha = al >= 1 && al <= 4, pre = al == 1 || al == 2, inverti = i->decode && i->decode[0] > i->decode[1];
    for (size_t y = 0; y < i->h; y++) {
        const u8 *r = d + y * i->bpr; u32 *q = (u32 *)(o + y * st);
        if (!d || y * i->bpr + (i->w * i->bpp + 7) / 8 > n) break;
        for (size_t x = 0; x < i->w; x++) {
            u32 v[5] = { 0, 0, 0, 0, 255 };
            if (i->bpc == 8 || i->bpc == 16) {
                int passo = i->bpc / 8, tot = B / passo; const u8 *p = r + x * B; u8 t[8];
                for (int k = 0; k < tot && k < 8; k++) t[k] = passo == 1 ? p[ord == 2 && B == 4 ? 3 - k : k] : ord == 1 ? p[k * 2 + 1] : p[k * 2];
                int da = prima ? 1 : 0;
                for (int k = 0; k < comp && k + da < 8; k++) v[k] = t[k + da];
                if (ha && tot > comp) v[4] = prima ? t[0] : t[comp];
                if (al == 7) v[4] = t[0];
            } else if (i->bpc < 8) { size_t bit = x * i->bpp; u32 z = r[bit / 8] >> (8 - i->bpp - bit % 8) & ((1 << i->bpp) - 1); v[0] = mod == 5 ? z : z * 255 / ((1 << i->bpp) - 1); }
            else if (i->bpc == 32) { const float *p = (const float *)(r + x * B); for (int k = 0; k < comp; k++) v[k] = fmin(fmax(p[k], 0), 1) * 255; if (ha && !prima) v[4] = fmin(fmax(p[comp], 0), 1) * 255; }
            if (inverti && mod != 5) for (int k = 0; k < comp; k++) v[k] = 255 - v[k];
            if (i->maschera) { q[x] = (255 - v[0]) << 24; continue; }
            int m = mod;
            if (mod == 5) { const u8 *t = [i->sp->tavola bytes]; int bc = i->sp->base->comp, z = v[0] > i->sp->ultimo ? i->sp->ultimo : v[0]; for (int k = 0; k < bc; k++) v[k] = t[z * bc + k]; m = i->sp->base->modello; }
            if (m == 0) v[1] = v[2] = v[0];
            if (m == 2) for (int k = 0; k < 3; k++) v[k] = (255 - v[k]) * (255 - v[3]) / 255;
            q[x] = pre ? v[4] << 24 | v[0] << 16 | v[1] << 8 | v[2] : premul(v[0], v[1], v[2], v[4]);
        }
    }
    cairo_surface_mark_dirty(i->s);
    return i->s;
}
static cairo_surface_t *scambiata(cairo_surface_t *s) {
    int w = cairo_image_surface_get_width(s), h = cairo_image_surface_get_height(s); cairo_surface_t *r = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, w, h);
    cairo_surface_flush(s);
    for (int y = 0; y < h; y++) { u32 *a = (u32 *)(cairo_image_surface_get_data(s) + y * cairo_image_surface_get_stride(s)), *b = (u32 *)(cairo_image_surface_get_data(r) + y * cairo_image_surface_get_stride(r)); for (int x = 0; x < w; x++) b[x] = (a[x] & 0xFF00FF00) | (a[x] >> 16 & 255) | (a[x] & 255) << 16; }
    cairo_surface_mark_dirty(r);
    return r;
}
// Un'immagine da una superficie: copia i punti in RGBA.
static id da_superficie(cairo_surface_t *s, int scambia) {
    int w = cairo_image_surface_get_width(s), h = cairo_image_surface_get_height(s), pieno = cairo_image_surface_get_format(s) == CAIRO_FORMAT_RGB24; NSMutableData *d = [NSMutableData dataWithLength:(size_t)w * h * 4]; u32 *b = [d mutableBytes];
    cairo_surface_flush(s);
    for (int y = 0; y < h; y++) { u32 *a = (u32 *)(cairo_image_surface_get_data(s) + y * cairo_image_surface_get_stride(s)); for (int x = 0; x < w; x++) { u32 v = a[x]; if (pieno) v |= 0xFF000000; *b++ = scambia ? v : (v & 0xFF00FF00) | (v >> 16 & 255) | (v & 255) << 16; } }
    OSUDati *p = CGDataProviderCreateWithCFData(d); id i = CGImageCreate(w, h, 8, 32, w * 4, [spazio(1, 3) autorelease], 1, p, 0, true, 0); [p release];
    return i;
}
VIS id CGImageCreateWithImageInRect(OSUImmagine *i, NSRect r) {
    if (!i) return nil;
    r = NSIntersectionRect(NSIntegralRect(r), NSMakeRect(0, 0, i->w, i->h)); if (NSIsEmptyRect(r)) return nil;
    cairo_surface_t *s = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, r.size.width, r.size.height); cairo_t *c = cairo_create(s);
    cairo_set_source_surface(c, superficie(i), -r.origin.x, -r.origin.y); cairo_paint(c); cairo_destroy(c);
    id n = da_superficie(s, 0); cairo_surface_destroy(s); return n;
}
VIS id CGImageCreateWithMask(OSUImmagine *i, OSUImmagine *m) {
    if (!i || !m) return [i retain];
    cairo_surface_t *s = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, i->w, i->h); cairo_t *c = cairo_create(s);
    cairo_set_source_surface(c, superficie(i), 0, 0); cairo_scale(c, (F)i->w / m->w, (F)i->h / m->h);
    if (m->maschera) cairo_mask_surface(c, superficie(m), 0, 0);
    else { cairo_surface_t *a = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, m->w, m->h); u8 *p = cairo_image_surface_get_data(superficie(m)), *q = cairo_image_surface_get_data(a); int st = cairo_image_surface_get_stride(a); for (size_t y = 0; y < m->h; y++) for (size_t x = 0; x < m->w; x++) ((u32 *)(q + y * st))[x] = (u32)p[y * st + x * 4 + 1] << 24; cairo_surface_mark_dirty(a); cairo_mask_surface(c, a, 0, 0); cairo_surface_destroy(a); }
    cairo_destroy(c); id n = da_superficie(s, 0); cairo_surface_destroy(s); return n;
}
VIS id CGImageCreateCopy(id i) { return [i retain]; }
VIS id CGImageCreateCopyWithColorSpace(id i, id s) { return [i retain]; }
VIS size_t CGImageGetWidth(OSUImmagine *i) { return i ? i->w : 0; }
VIS size_t CGImageGetHeight(OSUImmagine *i) { return i ? i->h : 0; }
VIS size_t CGImageGetBitsPerComponent(OSUImmagine *i) { return i ? i->bpc : 0; }
VIS size_t CGImageGetBitsPerPixel(OSUImmagine *i) { return i ? i->bpp : 0; }
VIS size_t CGImageGetBytesPerRow(OSUImmagine *i) { return i ? i->bpr : 0; }
VIS id CGImageGetColorSpace(OSUImmagine *i) { return i ? i->sp : nil; }
VIS u32 CGImageGetBitmapInfo(OSUImmagine *i) { return i ? i->info : 0; }
VIS u32 CGImageGetAlphaInfo(OSUImmagine *i) { return i ? i->info & 31 : 0; }
VIS id CGImageGetDataProvider(OSUImmagine *i) { return i ? i->dati : nil; }
VIS const F *CGImageGetDecode(OSUImmagine *i) { return i ? i->decode : 0; }
VIS bool CGImageGetShouldInterpolate(OSUImmagine *i) { return true; }
VIS bool CGImageIsMask(OSUImmagine *i) { return i && i->maschera; }
VIS int CGImageGetRenderingIntent(OSUImmagine *i) { return i ? i->intento : 0; }

// Fra le immagini di AppKit e queste.
static NSBitmapImageRep *rep_di(OSUImmagine *i) {
    if (!i) return nil;
    NSBitmapImageRep *r = [[[NSBitmapImageRep alloc] initWithBitmapDataPlanes:0 pixelsWide:i->w pixelsHigh:i->h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:i->w * 4 bitsPerPixel:32] autorelease];
    cairo_surface_t *s = superficie(i); u32 *b = (u32 *)[r bitmapData];
    for (size_t y = 0; y < i->h; y++) { u32 *a = (u32 *)(cairo_image_surface_get_data(s) + y * cairo_image_surface_get_stride(s)); for (size_t x = 0; x < i->w; x++) *b++ = (a[x] & 0xFF00FF00) | (a[x] >> 16 & 255) | (a[x] & 255) << 16; }
    return r;
}
static id di_rep(NSBitmapImageRep *r) {
    if (![r isKindOfClass:[NSBitmapImageRep class]] || [r isPlanar] || [r bitsPerSample] > 16) return nil;
    int n = [r samplesPerPixel], a = [r hasAlpha]; NSData *d = [NSData dataWithBytes:[r bitmapData] length:[r bytesPerRow] * [r pixelsHigh]]; OSUDati *p = CGDataProviderCreateWithCFData(d); NSString *cs = [r colorSpaceName];
    OSUSpazio *s = n - a == 1 ? spazio(0, 1) : n - a == 4 ? spazio(2, 4) : spazio(1, 3); int prima = [r bitmapFormat] & NSAlphaFirstBitmapFormat, non = [r bitmapFormat] & NSAlphaNonpremultipliedBitmapFormat;
    F inv[2] = { 1, 0 };
    id i = CGImageCreate([r pixelsWide], [r pixelsHigh], [r bitsPerSample], [r bitsPerPixel], [r bytesPerRow], s, a ? (prima ? (non ? 4 : 2) : (non ? 3 : 1)) : [r bitsPerPixel] == 32 && n == 3 ? 5 : 0, p, s->comp == 1 && ([cs isEqualToString:NSCalibratedBlackColorSpace] || [cs isEqualToString:NSDeviceBlackColorSpace]) ? inv : 0, true, 0);
    [p release]; [s release]; return i;
}
@implementation NSBitmapImageRep (OSUCG)
- (id)CGImage { return [di_rep(self) autorelease]; }
- (id)initWithCGImage:(id)i { NSBitmapImageRep *r = [rep_di(i) retain]; [self release]; return (id)r; }
@end
@implementation NSImage (OSUCG)
- (id)initWithCGImage:(OSUImmagine *)i size:(NSSize)z { if (!i) { [self release]; return nil; } if (z.width <= 0) z = NSMakeSize(i->w, i->h); self = [self initWithSize:z]; NSBitmapImageRep *r = rep_di(i); [r setSize:z]; if (r) [self addRepresentation:r]; return self; }
- (id)CGImageForProposedRect:(NSRect *)r context:(id)c hints:(id)h {
    for (id x in [self representations]) if ([x isKindOfClass:[NSBitmapImageRep class]]) return [x CGImage];
    NSData *t = [self TIFFRepresentation]; return t ? [[NSBitmapImageRep imageRepWithData:t] CGImage] : nil;
}
@end

// ---------------- contesti ----------------

@interface NSObject (GStato)
- (id)currentGState; - (void)GSSetSurface:(id)s :(int)x :(int)y; - (void)DPSgsave; - (void)DPSgrestore; - (void)DPSconcat:(const CGFloat *)m; - (void)DPSrectclip:(CGFloat)x :(CGFloat)y :(CGFloat)w :(CGFloat)h; - (void)DPSnewpath; - (void)DPSclip; - (void)DPSeoclip; - (void)GSSendBezierPath:(id)p;
@end
static void *campo(id o, const char *n) { Ivar v = o ? class_getInstanceVariable(object_getClass(o), n) : 0; return v ? *(void **)((char *)o + ivar_getOffset(v)) : 0; }
static const struct stato fresco = { { 0, 0, 0, 1 }, { 0, 0, 0, 1 }, 1, 1, 10, 0, 0, 0, 0, 1, { 0 }, 0, 0, { 1, 0, 0, 1, 0, 0 } };
#define ST (&c->st[c->ns])

static char chiave_ctx;
id m_getAssociated(id o, const void *k); void m_setAssociated(id o, const void *k, id v, uintptr_t come);   // cocoa.m
@implementation NSGraphicsContext (OSUCG)
- (id)osuPorta {
    OSUContesto *c = m_getAssociated(self, &chiave_ctx);
    if (!c) { c = NUOVO(OSUContesto, CONTESTO); c->finestra = self; c->st[0] = fresco; c->testo = CGAffineTransformIdentity; m_setAssociated(self, &chiave_ctx, c, 0x301); [c release]; }
    return c;
}
+ (NSGraphicsContext *)graphicsContextWithCGContext:(OSUContesto *)c flipped:(BOOL)f {
    if (!c || c->finestra) return c ? c->finestra : nil;
    // Un contesto di AppKit sulla stessa superficie di cairo (un'immagine o un PDF), con la matrice che c'e' adesso.
    extern id cocoa_superficie_gs(cairo_surface_t *s, NSSize z); id s = cocoa_superficie_gs(c->cr ? cairo_get_target(c->cr) : NULL, NSMakeSize(c->w, c->h)); if (!s) return nil;
    NSGraphicsContext *n = [NSGraphicsContext graphicsContextWithAttributes:[NSDictionary dictionaryWithObject:@"osu" forKey:@"OSUContesto"]]; id g = [n currentGState]; if (!g) return nil;
    [g GSSetSurface:s :0 :c->h]; Affine m = c->st[c->ns].m; CGFloat k[6] = { m.a, m.b, m.c, m.d, m.tx, m.ty }; [g DPSconcat:k];
    Ivar v = class_getInstanceVariable(object_getClass(g), "viewIsFlipped"); if (v) *((BOOL *)g + ivar_getOffset(v)) = f; m_setAssociated(n, "osu-sotto", c, 0x301); return n;
}
+ (NSGraphicsContext *)graphicsContextWithGraphicsPort:(void *)c flipped:(BOOL)f { return [self graphicsContextWithCGContext:c flipped:f]; }
@end
// Disegnare dentro un'immagine a punti (NSBitmapImageRep): il disegno va direttamente nella sua memoria.
// Cosi' nascono le icone che i programmi si disegnano da soli (le barre di Skim).
static char chiave_rep; static int rep_conv; static IMP ctx_rep_v; static void copia(OSUContesto *c, int dentro);
static NSGraphicsContext *ctx_di_rep(id classe, SEL s, NSBitmapImageRep *rep) {
    extern id CGBitmapContextCreate(u8 *, size_t, size_t, size_t, size_t, OSUSpazio *, u32); extern void CGContextScaleCTM(OSUContesto *, CGFloat, CGFloat);
    if (!rep || [rep bitsPerPixel] != 32 || [rep isPlanar] || ![rep bitmapData]) { if (getenv("OSU_MAC_DIAGNOSI")) fprintf(stderr, "osu-mac: contesto su immagine non a 32 bit (%d)\n", rep ? (int)[rep bitsPerPixel] : -1); return ctx_rep_v ? ((id (*)(id, SEL, id))ctx_rep_v)(classe, s, rep) : nil; }
    NSInteger w = [rep pixelsWide], h = [rep pixelsHigh]; NSSize z = [rep size];
    BOOL primo = ([rep bitmapFormat] & NSAlphaFirstBitmapFormat) != 0;
    BOOL pre = !([rep bitmapFormat] & NSAlphaNonpremultipliedBitmapFormat), alfa = [rep hasAlpha];
    // I byte dell'immagine sono in un altro ordine rispetto a cairo: si disegna su una copia e si riporta alla fine.
    rep_conv = 1; OSUContesto *c = CGBitmapContextCreate([rep bitmapData], w, h, 8, [rep bytesPerRow], nil, !alfa ? (primo ? 6 : 5) : pre ? (primo ? 2 : 1) : (primo ? 4 : 3)); rep_conv = 0; if (!c) return nil;
    if (c->conv) copia(c, 1);
    if (z.width > 0 && z.height > 0 && (z.width != w || z.height != h)) CGContextScaleCTM(c, w / z.width, h / z.height);
    NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithCGContext:c flipped:NO];
    if (g) { m_setAssociated(g, &chiave_rep, rep, 0x301); m_setAssociated(g, "osu-rep-ctx", c, 0x301); }
    if (g && c->conv && c->s) { size_t n = (size_t)cairo_image_surface_get_stride(c->s) * c->h; m_setAssociated(g, "osu-rep-ombra", [NSMutableData dataWithBytes:cairo_image_surface_get_data(c->s) length:n], 0x301); }
    return g;
}
// Quando il contesto smette di essere quello corrente, il disegno torna nei byte dell'immagine.
// Solo se dall'ultima volta e' stato disegnato qualcosa: un programma puo' aver gia' liberato i byte di un'immagine
// che non usa piu' (Lazarus tiene vivi i contesti), e li' non si deve scrivere.
static void rep_riporta(NSGraphicsContext *g) {
    OSUContesto *c = g ? m_getAssociated(g, "osu-rep-ctx") : nil; if (!c || !c->conv || !c->s) return;
    [g flushGraphics]; cairo_surface_flush(c->s);
    size_t n = (size_t)cairo_image_surface_get_stride(c->s) * c->h; u8 *ora = cairo_image_surface_get_data(c->s); NSMutableData *o = m_getAssociated(g, "osu-rep-ombra");
    if (o && [o length] == n && !memcmp([o bytes], ora, n)) return;
    if (!o) { o = [NSMutableData dataWithLength:n]; m_setAssociated(g, "osu-rep-ombra", o, 0x301); }
    memcpy([o mutableBytes], ora, n); copia(c, 0);
}
static IMP ctx_imposta_v, ctx_ripristina_v;
static void ctx_imposta(id k, SEL s, NSGraphicsContext *n) { NSGraphicsContext *v = [NSGraphicsContext currentContext]; ((void (*)(id, SEL, id))ctx_imposta_v)(k, s, n); if (v && v != n) rep_riporta(v); }
static void ctx_ripristina(id k, SEL s) { NSGraphicsContext *v = [NSGraphicsContext currentContext]; ((void (*)(id, SEL))ctx_ripristina_v)(k, s); if (v && v != [NSGraphicsContext currentContext]) rep_riporta(v); }
void cocoa_ctx_rep(void) {
    Class m = object_getClass((id)objc_getClass("NSGraphicsContext"));
    ctx_imposta_v = class_replaceMethod(m, @selector(setCurrentContext:), (IMP)ctx_imposta, "v24@0:8@16");
    ctx_ripristina_v = class_replaceMethod(m, @selector(restoreGraphicsState), (IMP)ctx_ripristina, "v16@0:8");
    ctx_rep_v = class_replaceMethod(m, @selector(graphicsContextWithBitmapImageRep:), (IMP)ctx_di_rep, "@24@0:8@16");
}

// I programmi del Mac chiedono qui il contesto di cairo; GNUstep lo usa solo dentro la sua parte grafica.
@implementation NSGraphicsContext (OSUPorta)
- (void *)graphicsPort { return [self osuPorta]; }
- (void *)CGContext { return [self osuPorta]; }
@end

// Bytes in un ordine che cairo non conosce: si copiano prima e dopo ogni disegno.
static void copia(OSUContesto *c, int dentro) {
    int st = cairo_image_surface_get_stride(c->s); u8 *s = cairo_image_surface_get_data(c->s); int al = c->info & 31, pre = al == 1 || al == 2, primo = al == 2 || al == 4 || al == 6, B = c->bpp / 8, piccolo = (c->info >> 12 & 7) == 2;
    if (!dentro) cairo_surface_flush(c->s);
    for (size_t y = 0; y < c->h; y++) {
        u32 *q = (u32 *)(s + y * st); u8 *p = c->dati + y * c->bpr;
        for (size_t x = 0; x < c->w; x++, p += B) {
            if (c->grigio) { if (dentro) q[x] = 0xFF000000 | p[0] * 0x010101u; else p[0] = ((q[x] >> 16 & 255) * 77 + (q[x] >> 8 & 255) * 150 + (q[x] & 255) * 29) >> 8; continue; }
            int ia = primo ? 0 : 3, i0 = primo ? 1 : 0; int k[4] = { i0, i0 + 1, i0 + 2, ia }; if (piccolo) for (int j = 0; j < 4; j++) k[j] = 3 - k[j];
            if (dentro) { u32 a = al == 5 || al == 6 || !al ? 255 : p[k[3]]; q[x] = pre || a == 255 ? a << 24 | p[k[0]] << 16 | p[k[1]] << 8 | p[k[2]] : premul(p[k[0]], p[k[1]], p[k[2]], a); }
            else { u32 a = q[x] >> 24, r = q[x] >> 16 & 255, g = q[x] >> 8 & 255, b = q[x] & 255; if (!pre && a && a < 255) { r = r * 255 / a; g = g * 255 / a; b = b * 255 / a; } p[k[0]] = r; p[k[1]] = g; p[k[2]] = b; p[k[3]] = a; }
        }
    }
    if (dentro) cairo_surface_mark_dirty(c->s);
}
// Prepara cairo per un'operazione, nelle coordinate del programma.
static cairo_t *apri(OSUContesto *c) {
    if (!c || c->tipo != CONTESTO) return 0;
    Affine m;
    if (c->finestra) {
        id g = [c->finestra respondsToSelector:@selector(currentGState)] ? [c->finestra currentGState] : nil; c->cr = campo(g, "_ct"); if (!c->cr) return 0;
        NSAffineTransformStruct t = [(NSAffineTransform *)campo(g, "ctm") transformStruct]; m = (Affine){ t.m11, t.m12, t.m21, t.m22, t.tX, t.tY };
        cairo_get_matrix(c->cr, &c->base);
    } else m = ST->m;
    if (!c->cr) return 0;
    if (c->conv) copia(c, 1); else if (c->s) cairo_surface_mark_dirty(c->s);
    cairo_matrix_t k, u; cairo_matrix_init(&u, m.a, m.b, m.c, m.d, m.tx, m.ty); cairo_matrix_multiply(&k, &u, &c->base);
    if (fabs(k.xx * k.yy - k.xy * k.yx) < 1e-12) return 0;
    cairo_set_matrix(c->cr, &k); cairo_set_antialias(c->cr, ST->aa ? CAIRO_ANTIALIAS_DEFAULT : CAIRO_ANTIALIAS_NONE);
    return c->cr;
}
static void chiudi(OSUContesto *c) {
    cairo_set_matrix(c->cr, &c->base);
    if (c->conv) copia(c, 0); else if (c->s) cairo_surface_flush(c->s);
}
#define DISEGNA(...) do { cairo_t *cr = apri(c); if (cr) { __VA_ARGS__; chiudi(c); } } while (0)
static void tinta(OSUContesto *c, cairo_t *cr, const F *v) { if (c->scambia) cairo_set_source_rgba(cr, v[2], v[1], v[0], v[3] * ST->alpha); else cairo_set_source_rgba(cr, v[0], v[1], v[2], v[3] * ST->alpha); }
static void modo(OSUContesto *c, cairo_t *cr) {
    static const int o[] = { CAIRO_OPERATOR_OVER, CAIRO_OPERATOR_MULTIPLY, CAIRO_OPERATOR_SCREEN, CAIRO_OPERATOR_OVERLAY, CAIRO_OPERATOR_DARKEN, CAIRO_OPERATOR_LIGHTEN, CAIRO_OPERATOR_COLOR_DODGE, CAIRO_OPERATOR_COLOR_BURN, CAIRO_OPERATOR_SOFT_LIGHT, CAIRO_OPERATOR_HARD_LIGHT, CAIRO_OPERATOR_DIFFERENCE, CAIRO_OPERATOR_EXCLUSION, CAIRO_OPERATOR_HSL_HUE, CAIRO_OPERATOR_HSL_SATURATION, CAIRO_OPERATOR_HSL_COLOR, CAIRO_OPERATOR_HSL_LUMINOSITY, CAIRO_OPERATOR_CLEAR, CAIRO_OPERATOR_SOURCE, CAIRO_OPERATOR_IN, CAIRO_OPERATOR_OUT, CAIRO_OPERATOR_ATOP, CAIRO_OPERATOR_DEST_OVER, CAIRO_OPERATOR_DEST_IN, CAIRO_OPERATOR_DEST_OUT, CAIRO_OPERATOR_DEST_ATOP, CAIRO_OPERATOR_XOR, CAIRO_OPERATOR_OVER, CAIRO_OPERATOR_ADD };
    cairo_set_operator(cr, o[(unsigned)ST->blend < 28 ? ST->blend : 0]);
}
static void penna(OSUContesto *c, cairo_t *cr) { static const int cap[] = { CAIRO_LINE_CAP_BUTT, CAIRO_LINE_CAP_ROUND, CAIRO_LINE_CAP_SQUARE }, join[] = { CAIRO_LINE_JOIN_MITER, CAIRO_LINE_JOIN_ROUND, CAIRO_LINE_JOIN_BEVEL }; modo(c, cr); tinta(c, cr, ST->stroke); cairo_set_line_width(cr, ST->lw); cairo_set_line_cap(cr, cap[ST->cap % 3]); cairo_set_line_join(cr, join[ST->join % 3]); cairo_set_miter_limit(cr, ST->miter); cairo_set_dash(cr, ST->dash, ST->ndash, ST->fase); }

VIS id CGBitmapContextCreateWithData(u8 *d, size_t w, size_t h, size_t bpc, size_t bpr, OSUSpazio *sp, u32 info, void *l, void *li) {
    int al = info & 31, ord = info >> 12 & 7, mod = sp ? sp->modello : 0, primo = al == 2 || al == 4 || al == 6;
    if (!w || !h || w > 32767 || h > 32767 || bpc != 8) return nil;
    OSUContesto *c = NUOVO(OSUContesto, CONTESTO); c->w = w; c->h = h; c->bpc = 8; c->info = info; c->sp = [sp retain]; c->grigio = mod == 0 && al != 7;
    c->bpp = al == 7 || c->grigio ? 8 : 32; if (!bpr) bpr = w * c->bpp / 8 + 15 & ~15; c->bpr = bpr;
    if (!d) d = c->miei = calloc(h, bpr); c->dati = d;
    if (al == 7 && bpr % 4 == 0) c->s = cairo_image_surface_create_for_data(d, CAIRO_FORMAT_A8, w, h, bpr);
    else if (!rep_conv && !c->grigio && bpr % 4 == 0 && al && al != 3 && al != 4 && ((primo && ord == 2) || (!primo && ord != 2))) { c->scambia = !primo; c->s = cairo_image_surface_create_for_data(d, al >= 5 ? CAIRO_FORMAT_RGB24 : CAIRO_FORMAT_ARGB32, w, h, bpr); }
    else { c->conv = 1; c->s = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, w, h); }
    c->cr = cairo_create(c->s); cairo_matrix_init(&c->base, 1, 0, 0, -1, 0, h); c->st[0] = fresco; c->testo = CGAffineTransformIdentity;
    return c;
}
VIS id CGBitmapContextCreate(u8 *d, size_t w, size_t h, size_t bpc, size_t bpr, OSUSpazio *sp, u32 info) { if (!sp && bpr >= w * 4 && (info & 31)) sp = [spazio(1, 3) autorelease]; return CGBitmapContextCreateWithData(d, w, h, bpc, bpr, sp, info, 0, 0); }
VIS void *CGBitmapContextGetData(OSUContesto *c) { return c ? c->dati : 0; }
VIS size_t CGBitmapContextGetWidth(OSUContesto *c) { return c ? c->w : 0; }
VIS size_t CGBitmapContextGetHeight(OSUContesto *c) { return c ? c->h : 0; }
VIS size_t CGBitmapContextGetBitsPerComponent(OSUContesto *c) { return c ? c->bpc : 0; }
VIS size_t CGBitmapContextGetBitsPerPixel(OSUContesto *c) { return c ? c->bpp : 0; }
VIS size_t CGBitmapContextGetBytesPerRow(OSUContesto *c) { return c ? c->bpr : 0; }
VIS id CGBitmapContextGetColorSpace(OSUContesto *c) { return c ? c->sp : nil; }
VIS u32 CGBitmapContextGetAlphaInfo(OSUContesto *c) { return c ? c->info & 31 : 0; }
VIS u32 CGBitmapContextGetBitmapInfo(OSUContesto *c) { return c ? c->info : 0; }
VIS id CGBitmapContextCreateImage(OSUContesto *c) { if (!c || !c->s) return nil; if (c->conv) copia(c, 1); return da_superficie(c->s, c->scambia); }

static void pittura(OSUContesto *c, cairo_t *cr, cairo_surface_t *s, NSRect r, F w, F h, F a) {
    cairo_save(cr); cairo_translate(cr, r.origin.x, r.origin.y + r.size.height); cairo_scale(cr, r.size.width / w, -r.size.height / h);
    cairo_set_source_surface(cr, s, 0, 0); cairo_pattern_set_filter(cairo_get_source(cr), ST->interp == 1 ? CAIRO_FILTER_NEAREST : CAIRO_FILTER_GOOD); cairo_pattern_set_extend(cairo_get_source(cr), CAIRO_EXTEND_PAD);
    cairo_rectangle(cr, 0, 0, w, h); cairo_clip(cr); if (a < 1) cairo_paint_with_alpha(cr, a); else cairo_paint(cr); cairo_restore(cr);
}
VIS void CGContextDrawImage(OSUContesto *c, NSRect r, OSUImmagine *i) {
    if (!i || r.size.width == 0 || r.size.height == 0) return;
    cairo_surface_t *s = superficie(i); if (c && c->scambia) { if (!i->sr) i->sr = scambiata(s); s = i->sr; }
    DISEGNA(cairo_path_t *old = cairo_copy_path(cr); cairo_new_path(cr); modo(c, cr);
        if (i->maschera) { cairo_save(cr); cairo_translate(cr, r.origin.x, NSMaxY(r)); cairo_scale(cr, r.size.width / i->w, -r.size.height / i->h); tinta(c, cr, ST->fill); cairo_mask_surface(cr, s, 0, 0); cairo_restore(cr); }
        else pittura(c, cr, s, r, i->w, i->h, ST->alpha);
        cairo_append_path(cr, old); cairo_path_destroy(old));
}
VIS void CGContextDrawTiledImage(OSUContesto *c, NSRect r, OSUImmagine *i) { NSRect k = c && !c->finestra ? NSMakeRect(0, 0, c->w, c->h) : r; for (F y = r.origin.y; y < NSMaxY(k); y += r.size.height) for (F x = r.origin.x; x < NSMaxX(k); x += r.size.width) CGContextDrawImage(c, NSMakeRect(x, y, r.size.width, r.size.height), i); }

VIS void CGContextSaveGState(OSUContesto *c) { if (!c || c->ns >= 39) return; if (c->finestra) [c->finestra DPSgsave]; else if (c->cr) cairo_save(c->cr); c->st[c->ns + 1] = c->st[c->ns]; c->ns++; ST->mask = nil; }
VIS void CGContextRestoreGState(OSUContesto *c) {
    if (!c || !c->ns) return;
    if (ST->mask && c->cr) {
        OSUImmagine *i = ST->mask; NSRect r = ST->mr; cairo_t *cr = c->cr; cairo_pop_group_to_source(cr); cairo_pattern_t *p = cairo_pattern_create_for_surface(superficie(i)); cairo_matrix_t m;
        cairo_save(cr); cairo_translate(cr, r.origin.x, NSMaxY(r)); cairo_scale(cr, r.size.width / i->w, -r.size.height / i->h); cairo_get_matrix(cr, &m); cairo_restore(cr); cairo_save(cr); cairo_set_matrix(cr, &m); cairo_mask(cr, p); cairo_restore(cr); cairo_pattern_destroy(p); [i release]; ST->mask = nil;
        if (c->conv) copia(c, 0);
    }
    if (c->finestra) [c->finestra DPSgrestore]; else if (c->cr) cairo_restore(c->cr);
    c->ns--;
}
VIS void CGContextConcatCTM(OSUContesto *c, Affine m) { if (!c) return; if (c->finestra) { CGFloat v[6] = { m.a, m.b, m.c, m.d, m.tx, m.ty }; [c->finestra DPSconcat:v]; } else ST->m = CGAffineTransformConcat(m, ST->m); }
VIS void CGContextTranslateCTM(OSUContesto *c, F x, F y) { CGContextConcatCTM(c, CGAffineTransformMakeTranslation(x, y)); }
VIS void CGContextScaleCTM(OSUContesto *c, F x, F y) { CGContextConcatCTM(c, CGAffineTransformMakeScale(x, y)); }
VIS void CGContextRotateCTM(OSUContesto *c, F t) { CGContextConcatCTM(c, CGAffineTransformMakeRotation(t)); }
VIS Affine CGContextGetCTM(OSUContesto *c) {
    if (!c) return CGAffineTransformIdentity;
    if (!c->finestra) return ST->m;
    NSAffineTransformStruct t = [(NSAffineTransform *)campo([c->finestra currentGState], "ctm") transformStruct]; return (Affine){ t.m11, t.m12, t.m21, t.m22, t.tX, t.tY };
}
VIS NSRect CGContextConvertRectToDeviceSpace(OSUContesto *c, NSRect r) { return CGRectApplyAffineTransform(r, CGContextGetCTM(c)); }
VIS NSRect CGContextConvertRectToUserSpace(OSUContesto *c, NSRect r) { return CGRectApplyAffineTransform(r, CGAffineTransformInvert(CGContextGetCTM(c))); }
VIS NSPoint CGContextConvertPointToDeviceSpace(OSUContesto *c, NSPoint r) { return CGPointApplyAffineTransform(r, CGContextGetCTM(c)); }
VIS NSPoint CGContextConvertPointToUserSpace(OSUContesto *c, NSPoint r) { return CGPointApplyAffineTransform(r, CGAffineTransformInvert(CGContextGetCTM(c))); }

VIS void CGContextSetFillColorWithColor(OSUContesto *c, id k) { if (c && k) colore(k, ST->fill); }
VIS void CGContextSetStrokeColorWithColor(OSUContesto *c, id k) { if (c && k) colore(k, ST->stroke); }
VIS void CGContextSetRGBFillColor(OSUContesto *c, F r, F g, F b, F a) { if (c) memcpy(ST->fill, (F[]){ r, g, b, a }, 32); }
VIS void CGContextSetRGBStrokeColor(OSUContesto *c, F r, F g, F b, F a) { if (c) memcpy(ST->stroke, (F[]){ r, g, b, a }, 32); }
VIS void CGContextSetGrayFillColor(OSUContesto *c, F w, F a) { CGContextSetRGBFillColor(c, w, w, w, a); }
VIS void CGContextSetGrayStrokeColor(OSUContesto *c, F w, F a) { CGContextSetRGBStrokeColor(c, w, w, w, a); }
VIS void CGContextSetCMYKFillColor(OSUContesto *c, F m, F y, F k, F z, F a) { F v[4] = { m, y, k, z }; if (c) in_rgb(2, v, a, ST->fill); }
VIS void CGContextSetFillColor(OSUContesto *c, const F *v) { if (c) CGContextSetRGBFillColor(c, v[0], v[1], v[2], v[3]); }
VIS void CGContextSetStrokeColor(OSUContesto *c, const F *v) { if (c) CGContextSetRGBStrokeColor(c, v[0], v[1], v[2], v[3]); }
VIS void CGContextSetFillColorSpace(id c, id s) {} VIS void CGContextSetStrokeColorSpace(id c, id s) {}
VIS void CGContextSetAlpha(OSUContesto *c, F a) { if (c) ST->alpha = a; }
VIS void CGContextSetLineWidth(OSUContesto *c, F w) { if (c) ST->lw = w; }
VIS void CGContextSetLineCap(OSUContesto *c, int v) { if (c) ST->cap = v; }
VIS void CGContextSetLineJoin(OSUContesto *c, int v) { if (c) ST->join = v; }
VIS void CGContextSetMiterLimit(OSUContesto *c, F v) { if (c) ST->miter = v; }
VIS void CGContextSetLineDash(OSUContesto *c, F f, const F *v, size_t n) { if (!c) return; if (n > 16) n = 16; ST->ndash = n; ST->fase = f; F t = 0; for (size_t i = 0; i < n; i++) t += ST->dash[i] = v[i]; if (t <= 0) ST->ndash = 0; }
VIS void CGContextSetBlendMode(OSUContesto *c, int v) { if (c) ST->blend = v; }
VIS void CGContextSetInterpolationQuality(OSUContesto *c, int v) { if (c) ST->interp = v; }
VIS int CGContextGetInterpolationQuality(OSUContesto *c) { return c ? ST->interp : 0; }
VIS void CGContextSetShouldAntialias(OSUContesto *c, bool v) { if (c) ST->aa = v; }
VIS void CGContextSetAllowsAntialiasing(OSUContesto *c, bool v) {}
VIS void CGContextSetShadow(id c, NSSize o, F b) {} VIS void CGContextSetShadowWithColor(id c, NSSize o, F b, id k) {}
VIS void CGContextSetRenderingIntent(id c, int v) {} VIS void CGContextSetFlatness(id c, F v) {} VIS void CGContextSetShouldSmoothFonts(id c, bool v) {} VIS void CGContextSetAllowsFontSmoothing(id c, bool v) {}
VIS void CGContextFlush(OSUContesto *c) { if (c && c->finestra) [c->finestra flushGraphics]; } VIS void CGContextSynchronize(id c) {}
VIS void CGContextBeginPage(id c, NSRect *r) {} VIS void CGContextEndPage(id c) {} VIS void CGContextBeginTransparencyLayer(OSUContesto *c, id d) { CGContextSaveGState(c); } VIS void CGContextEndTransparencyLayer(OSUContesto *c) { CGContextRestoreGState(c); }

// Percorsi: i punti restano in cairo.
VIS void CGContextBeginPath(OSUContesto *c) { DISEGNA(cairo_new_path(cr)); }
VIS void CGContextClosePath(OSUContesto *c) { DISEGNA(cairo_close_path(cr)); }
VIS void CGContextMoveToPoint(OSUContesto *c, F x, F y) { DISEGNA(cairo_move_to(cr, x, y)); }
VIS void CGContextAddLineToPoint(OSUContesto *c, F x, F y) { DISEGNA(cairo_line_to(cr, x, y)); }
VIS void CGContextAddCurveToPoint(OSUContesto *c, F a, F b, F d, F e, F x, F y) { DISEGNA(cairo_curve_to(cr, a, b, d, e, x, y)); }
static void quadra(cairo_t *cr, F a, F b, F x, F y) { F px, py; cairo_get_current_point(cr, &px, &py); cairo_curve_to(cr, px + 2 * (a - px) / 3, py + 2 * (b - py) / 3, x + 2 * (a - x) / 3, y + 2 * (b - y) / 3, x, y); }
VIS void CGContextAddQuadCurveToPoint(OSUContesto *c, F a, F b, F x, F y) { DISEGNA(quadra(cr, a, b, x, y)); }
static void arco(cairo_t *cr, F x, F y, F r, F a, F b, int orario) { if (orario) cairo_arc_negative(cr, x, y, r, a, b); else cairo_arc(cr, x, y, r, a, b); }
VIS void CGContextAddArc(OSUContesto *c, F x, F y, F r, F a, F b, int orario) { DISEGNA(arco(cr, x, y, r, a, b, orario)); }
static void arco_a(cairo_t *cr, F x1, F y1, F x2, F y2, F r) {
    F x0, y0; cairo_get_current_point(cr, &x0, &y0); F a1 = atan2(y0 - y1, x0 - x1), a2 = atan2(y2 - y1, x2 - x1), d = a2 - a1; while (d > M_PI) d -= 2 * M_PI; while (d < -M_PI) d += 2 * M_PI;
    if (r <= 0 || fabs(d) < 1e-6 || fabs(fabs(d) - M_PI) < 1e-6) { cairo_line_to(cr, x1, y1); return; }
    F k = r / fabs(sin(d / 2)), m = a1 + d / 2, cx = x1 + k * cos(m), cy = y1 + k * sin(m);
    if (d > 0) cairo_arc_negative(cr, cx, cy, r, a1 - M_PI / 2, a2 + M_PI / 2); else cairo_arc(cr, cx, cy, r, a1 + M_PI / 2, a2 - M_PI / 2);
}
VIS void CGContextAddArcToPoint(OSUContesto *c, F x1, F y1, F x2, F y2, F r) { DISEGNA(arco_a(cr, x1, y1, x2, y2, r)); }
VIS void CGContextAddRect(OSUContesto *c, NSRect r) { DISEGNA(cairo_rectangle(cr, r.origin.x, r.origin.y, r.size.width, r.size.height)); }
VIS void CGContextAddRects(OSUContesto *c, const NSRect *r, size_t n) { while (n--) CGContextAddRect(c, *r++); }
VIS void CGContextAddLines(OSUContesto *c, const NSPoint *p, size_t n) { DISEGNA(for (size_t i = 0; i < n; i++) if (i) cairo_line_to(cr, p[i].x, p[i].y); else cairo_move_to(cr, p[i].x, p[i].y)); }
static void ovale(cairo_t *cr, NSRect r) { if (r.size.width <= 0 || r.size.height <= 0) return; cairo_new_sub_path(cr); cairo_save(cr); cairo_translate(cr, NSMidX(r), NSMidY(r)); cairo_scale(cr, r.size.width / 2, r.size.height / 2); cairo_arc(cr, 0, 0, 1, 0, 2 * M_PI); cairo_restore(cr); cairo_close_path(cr); }
VIS void CGContextAddEllipseInRect(OSUContesto *c, NSRect r) { DISEGNA(ovale(cr, r)); }
VIS bool CGContextIsPathEmpty(OSUContesto *c) { return !c || !c->cr || !cairo_has_current_point(c->cr); }
VIS NSRect CGContextGetPathBoundingBox(OSUContesto *c) { F a = 0, b = 0, d = 0, e = 0; DISEGNA(cairo_path_extents(cr, &a, &b, &d, &e)); return NSMakeRect(a, b, d - a, e - b); }
VIS NSPoint CGContextGetPathCurrentPoint(OSUContesto *c) { F a = 0, b = 0; DISEGNA(cairo_get_current_point(cr, &a, &b)); return NSMakePoint(a, b); }
VIS NSRect CGContextGetClipBoundingBox(OSUContesto *c) { F a = 0, b = 0, d = 0, e = 0; DISEGNA(cairo_clip_extents(cr, &a, &b, &d, &e)); return NSMakeRect(a, b, d - a, e - b); }

static void riempi(OSUContesto *c, int regola, int bordo, int dentro) {
    DISEGNA(if (dentro) { modo(c, cr); tinta(c, cr, ST->fill); cairo_set_fill_rule(cr, regola ? CAIRO_FILL_RULE_EVEN_ODD : CAIRO_FILL_RULE_WINDING); cairo_fill_preserve(cr); }
        if (bordo) { penna(c, cr); cairo_stroke_preserve(cr); } cairo_new_path(cr));
}
VIS void CGContextFillPath(OSUContesto *c) { riempi(c, 0, 0, 1); }
VIS void CGContextEOFillPath(OSUContesto *c) { riempi(c, 1, 0, 1); }
VIS void CGContextStrokePath(OSUContesto *c) { riempi(c, 0, 1, 0); }
VIS void CGContextDrawPath(OSUContesto *c, int m) { riempi(c, m == 1 || m == 4, m >= 2, m != 2); }
VIS void CGContextFillRect(OSUContesto *c, NSRect r) { CGContextBeginPath(c); CGContextAddRect(c, r); CGContextFillPath(c); }
VIS void CGContextFillRects(OSUContesto *c, const NSRect *r, size_t n) { while (n--) CGContextFillRect(c, *r++); }
VIS void CGContextStrokeRect(OSUContesto *c, NSRect r) { CGContextBeginPath(c); CGContextAddRect(c, r); CGContextStrokePath(c); }
VIS void CGContextStrokeRectWithWidth(OSUContesto *c, NSRect r, F w) { if (!c) return; F v = ST->lw; ST->lw = w; CGContextStrokeRect(c, r); ST->lw = v; }
VIS void CGContextFillEllipseInRect(OSUContesto *c, NSRect r) { CGContextBeginPath(c); CGContextAddEllipseInRect(c, r); CGContextFillPath(c); }
VIS void CGContextStrokeEllipseInRect(OSUContesto *c, NSRect r) { CGContextBeginPath(c); CGContextAddEllipseInRect(c, r); CGContextStrokePath(c); }
VIS void CGContextStrokeLineSegments(OSUContesto *c, const NSPoint *p, size_t n) { CGContextBeginPath(c); for (size_t i = 0; i + 1 < n; i += 2) { CGContextMoveToPoint(c, p[i].x, p[i].y); CGContextAddLineToPoint(c, p[i + 1].x, p[i + 1].y); } CGContextStrokePath(c); }
VIS void CGContextClearRect(OSUContesto *c, NSRect r) { DISEGNA(cairo_new_path(cr); cairo_rectangle(cr, r.origin.x, r.origin.y, r.size.width, r.size.height); cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR); cairo_fill(cr); cairo_set_operator(cr, CAIRO_OPERATOR_OVER)); }

static void ritaglia(OSUContesto *c, int regola) {
    if (!c) return;
    if (!c->finestra) { DISEGNA(cairo_set_fill_rule(cr, regola ? CAIRO_FILL_RULE_EVEN_ODD : CAIRO_FILL_RULE_WINDING); cairo_clip(cr)); return; }
    // Nelle finestre il ritaglio lo tiene GNUstep, che lo rimette a ogni salvataggio.
    NSBezierPath *b = [NSBezierPath bezierPath];
    DISEGNA(cairo_path_t *p = cairo_copy_path(cr); for (int i = 0; i < p->num_data; i += p->data[i].header.length) { cairo_path_data_t *d = &p->data[i]; switch (d->header.type) { case CAIRO_PATH_MOVE_TO: [b moveToPoint:NSMakePoint(d[1].point.x, d[1].point.y)]; break; case CAIRO_PATH_LINE_TO: [b lineToPoint:NSMakePoint(d[1].point.x, d[1].point.y)]; break; case CAIRO_PATH_CURVE_TO: [b curveToPoint:NSMakePoint(d[3].point.x, d[3].point.y) controlPoint1:NSMakePoint(d[1].point.x, d[1].point.y) controlPoint2:NSMakePoint(d[2].point.x, d[2].point.y)]; break; default: [b closePath]; } } cairo_path_destroy(p); cairo_new_path(cr));
    [c->finestra GSSendBezierPath:b]; if (regola) [c->finestra DPSeoclip]; else [c->finestra DPSclip]; [c->finestra DPSnewpath];
}
VIS void CGContextClip(OSUContesto *c) { ritaglia(c, 0); }
VIS void CGContextEOClip(OSUContesto *c) { ritaglia(c, 1); }
VIS void CGContextClipToRect(OSUContesto *c, NSRect r) { if (c && c->finestra) [c->finestra DPSrectclip:r.origin.x :r.origin.y :r.size.width :r.size.height]; else { CGContextBeginPath(c); CGContextAddRect(c, r); CGContextClip(c); } }
VIS void CGContextClipToRects(OSUContesto *c, const NSRect *r, size_t n) { CGContextBeginPath(c); CGContextAddRects(c, r, n); CGContextClip(c); }
VIS void CGContextClipToMask(OSUContesto *c, NSRect r, OSUImmagine *i) {
    CGContextClipToRect(c, r); if (!c || c->finestra || !i || ST->mask) return;
    cairo_t *cr = apri(c); if (!cr) return; cairo_push_group(cr); ST->mask = [i retain]; ST->mr = r;
}

// Oggetti percorso.
static void passo(OSUPercorso *p, const Affine *m, int t, int n, const F *v) {
    if (!p) return; if (p->n == p->cap) p->p = realloc(p->p, (p->cap = p->cap * 2 + 8) * sizeof *p->p);
    struct passo *s = &p->p[p->n++]; s->t = t;
    for (int i = 0; i + 1 < n; i += 2) { NSPoint q = NSMakePoint(v[i], v[i + 1]); if (m) q = CGPointApplyAffineTransform(q, *m); s->x[i] = q.x; s->x[i + 1] = q.y; }
}
VIS id CGPathCreateMutable(void) { return NUOVO(OSUPercorso, PERCORSO); }
VIS id CGPathCreateCopy(id p) { return [p copy]; } VIS id CGPathCreateMutableCopy(id p) { return [p copy]; }
VIS void CGPathMoveToPoint(id p, const Affine *m, F x, F y) { passo(p, m, 0, 2, (F[]){ x, y }); }
VIS void CGPathAddLineToPoint(id p, const Affine *m, F x, F y) { passo(p, m, 1, 2, (F[]){ x, y }); }
VIS void CGPathAddQuadCurveToPoint(id p, const Affine *m, F a, F b, F x, F y) { passo(p, m, 2, 4, (F[]){ a, b, x, y }); }
VIS void CGPathAddCurveToPoint(id p, const Affine *m, F a, F b, F c, F d, F x, F y) { passo(p, m, 3, 6, (F[]){ a, b, c, d, x, y }); }
VIS void CGPathCloseSubpath(id p) { passo(p, 0, 4, 0, 0); }
VIS void CGPathAddRect(id p, const Affine *m, NSRect r) { CGPathMoveToPoint(p, m, r.origin.x, r.origin.y); CGPathAddLineToPoint(p, m, NSMaxX(r), r.origin.y); CGPathAddLineToPoint(p, m, NSMaxX(r), NSMaxY(r)); CGPathAddLineToPoint(p, m, r.origin.x, NSMaxY(r)); CGPathCloseSubpath(p); }
static cairo_t *banco(void) { static cairo_t *c; if (!c) c = cairo_create(cairo_image_surface_create(CAIRO_FORMAT_A8, 1, 1)); return c; }
static void segui(cairo_t *cr, OSUPercorso *p) { for (int i = 0; p && i < p->n; i++) { F *x = p->p[i].x; switch (p->p[i].t) { case 0: cairo_move_to(cr, x[0], x[1]); break; case 1: cairo_line_to(cr, x[0], x[1]); break; case 2: quadra(cr, x[0], x[1], x[2], x[3]); break; case 3: cairo_curve_to(cr, x[0], x[1], x[2], x[3], x[4], x[5]); break; default: cairo_close_path(cr); } } }
static void raccogli(OSUPercorso *p, const Affine *m, cairo_t *cr, int da) { cairo_path_t *q = cairo_copy_path(cr); int k = 0; for (int i = 0; i < q->num_data; i += q->data[i].header.length, k++) { if (k < da) continue; cairo_path_data_t *d = &q->data[i]; int n = d->header.length - 1; F v[6]; for (int j = 0; j < n && j < 3; j++) { v[j * 2] = d[j + 1].point.x; v[j * 2 + 1] = d[j + 1].point.y; } passo(p, m, d->header.type == CAIRO_PATH_CURVE_TO ? 3 : d->header.type == CAIRO_PATH_CLOSE_PATH ? 4 : d->header.type, n * 2, v); } cairo_path_destroy(q); cairo_new_path(cr); }
static NSPoint ultimo(OSUPercorso *p) { for (int i = p ? p->n - 1 : -1; i >= 0; i--) { static const int k[] = { 0, 0, 2, 4 }; if (p->p[i].t < 4) return NSMakePoint(p->p[i].x[k[p->p[i].t]], p->p[i].x[k[p->p[i].t] + 1]); } return NSZeroPoint; }
VIS void CGPathAddArc(OSUPercorso *p, const Affine *m, F x, F y, F r, F a, F b, bool orario) { cairo_t *cr = banco(); int vuoto = !p || !p->n; cairo_new_path(cr); arco(cr, x, y, r, a, b, orario); int n = p ? p->n : 0; raccogli(p, m, cr, 0); if (!vuoto && p->n > n && p->p[n].t == 0) p->p[n].t = 1; }
VIS void CGPathAddArcToPoint(OSUPercorso *p, const Affine *m, F x1, F y1, F x2, F y2, F r) { cairo_t *cr = banco(); NSPoint u = ultimo(p); cairo_new_path(cr); cairo_move_to(cr, u.x, u.y); arco_a(cr, x1, y1, x2, y2, r); raccogli(p, m, cr, 1); }
VIS void CGPathAddEllipseInRect(id p, const Affine *m, NSRect r) { cairo_t *cr = banco(); cairo_new_path(cr); ovale(cr, r); raccogli(p, m, cr, 0); }
VIS void CGPathAddPath(OSUPercorso *p, const Affine *m, OSUPercorso *q) { for (int i = 0; q && i < q->n; i++) { static const int k[] = { 2, 2, 4, 6, 0 }; passo(p, m, q->p[i].t, k[q->p[i].t], q->p[i].x); } }
VIS void CGPathAddRoundedRect(id p, const Affine *m, NSRect r, F a, F b) { CGPathMoveToPoint(p, m, r.origin.x + a, r.origin.y); CGPathAddArcToPoint(p, m, NSMaxX(r), r.origin.y, NSMaxX(r), NSMaxY(r), a); CGPathAddArcToPoint(p, m, NSMaxX(r), NSMaxY(r), r.origin.x, NSMaxY(r), a); CGPathAddArcToPoint(p, m, r.origin.x, NSMaxY(r), r.origin.x, r.origin.y, a); CGPathAddArcToPoint(p, m, r.origin.x, r.origin.y, NSMaxX(r), r.origin.y, a); CGPathCloseSubpath(p); }
VIS id CGPathCreateWithRect(NSRect r, const Affine *m) { id p = CGPathCreateMutable(); CGPathAddRect(p, m, r); return p; }
VIS id CGPathCreateWithEllipseInRect(NSRect r, const Affine *m) { id p = CGPathCreateMutable(); CGPathAddEllipseInRect(p, m, r); return p; }
VIS id CGPathCreateWithRoundedRect(NSRect r, F a, F b, const Affine *m) { id p = CGPathCreateMutable(); CGPathAddRoundedRect(p, m, r, a, b); return p; }
VIS bool CGPathIsEmpty(OSUPercorso *p) { return !p || !p->n; }
VIS NSPoint CGPathGetCurrentPoint(id p) { return ultimo(p); }
VIS NSRect CGPathGetBoundingBox(id p) { F a = 0, b = 0, d = 0, e = 0; cairo_t *cr = banco(); cairo_new_path(cr); segui(cr, p); cairo_path_extents(cr, &a, &b, &d, &e); cairo_new_path(cr); return NSMakeRect(a, b, d - a, e - b); }
VIS NSRect CGPathGetPathBoundingBox(id p) { return CGPathGetBoundingBox(p); }
VIS bool CGPathContainsPoint(id p, const Affine *m, NSPoint q, bool eo) { if (m) q = CGPointApplyAffineTransform(q, *m); cairo_t *cr = banco(); cairo_new_path(cr); segui(cr, p); cairo_set_fill_rule(cr, eo ? CAIRO_FILL_RULE_EVEN_ODD : CAIRO_FILL_RULE_WINDING); bool r = cairo_in_fill(cr, q.x, q.y); cairo_new_path(cr); return r; }
struct elemento { int t; NSPoint *p; };
VIS void CGPathApply(OSUPercorso *p, void *info, void (*f)(void *, const struct elemento *)) { for (int i = 0; p && i < p->n; i++) { struct elemento e = { p->p[i].t, (NSPoint *)p->p[i].x }; f(info, &e); } }
VIS void CGContextAddPath(OSUContesto *c, id p) { DISEGNA(segui(cr, p)); }

// Sfumature.
VIS id CGGradientCreateWithColorComponents(OSUSpazio *s, const F *v, const F *pos, size_t n) { OSUSfumatura *g = NUOVO(OSUSfumatura, SFUMATURA); int k = s ? s->comp : 3; g->n = n; g->pos = malloc(n * 8 + 8); g->col = malloc(n * 32 + 8); for (size_t i = 0; i < n; i++) { g->pos[i] = pos ? pos[i] : n > 1 ? (F)i / (n - 1) : 0; in_rgb(s ? s->modello : 1, v + i * (k + 1), v[i * (k + 1) + k], g->col + i * 4); } return g; }
VIS id CGGradientCreateWithColors(id s, NSArray *l, const F *pos) { size_t n = [l count]; F *v = calloc(n * 4 + 1, 8); for (size_t i = 0; i < n; i++) colore([l objectAtIndex:i], v + i * 4); id g = CGGradientCreateWithColorComponents([spazio(1, 3) autorelease], v, pos, n); free(v); return g; }
static void sfuma(OSUContesto *c, OSUSfumatura *g, cairo_pattern_t *p, u32 opz) {
    if (c && g) { for (int i = 0; i < g->n; i++) { F *k = g->col + i * 4; cairo_pattern_add_color_stop_rgba(p, g->pos[i], k[c->scambia ? 2 : 0], k[1], k[c->scambia ? 0 : 2], k[3] * ST->alpha); } cairo_pattern_set_extend(p, opz ? CAIRO_EXTEND_PAD : CAIRO_EXTEND_NONE); DISEGNA(modo(c, cr); cairo_set_source(cr, p); cairo_paint(cr)); }
    cairo_pattern_destroy(p);
}
VIS void CGContextDrawLinearGradient(OSUContesto *c, id g, NSPoint a, NSPoint b, u32 o) { sfuma(c, g, cairo_pattern_create_linear(a.x, a.y, b.x, b.y), o); }
VIS void CGContextDrawRadialGradient(OSUContesto *c, id g, NSPoint a, F r, NSPoint b, F s, u32 o) { sfuma(c, g, cairo_pattern_create_radial(a.x, a.y, r, b.x, b.y, s), o); }
struct calcolo { u32 v; void (*f)(void *, const F *, F *); void (*libera)(void *); };
@interface OSUFunzione : OSUGrafica { @public struct calcolo k; void *info; F d0, d1; NSPoint a, b; F ra, rb; int radiale, est; OSUFunzione *f; OSUSpazio *sp; } @end
@implementation OSUFunzione
- (void)dealloc { if (k.libera) k.libera(info); [f release]; [sp release]; [super dealloc]; }
@end
VIS id CGFunctionCreate(void *info, size_t ni, const F *dom, size_t no, const F *ran, const struct calcolo *k) { OSUFunzione *f = NUOVO(OSUFunzione, FUNZIONE); f->k = *k; f->info = info; f->d0 = dom ? dom[0] : 0; f->d1 = dom ? dom[1] : 1; return f; }
VIS id CGShadingCreateAxial(OSUSpazio *s, NSPoint a, NSPoint b, OSUFunzione *f, bool e0, bool e1) { OSUFunzione *o = NUOVO(OSUFunzione, OMBRA); o->f = [f retain]; o->sp = [s retain]; o->a = a; o->b = b; o->est = e0 || e1; return o; }
VIS id CGShadingCreateRadial(OSUSpazio *s, NSPoint a, F ra, NSPoint b, F rb, OSUFunzione *f, bool e0, bool e1) { OSUFunzione *o = CGShadingCreateAxial(s, a, b, f, e0, e1); o->radiale = 1; o->ra = ra; o->rb = rb; return o; }
VIS void CGContextDrawShading(OSUContesto *c, OSUFunzione *o) {
    if (!o || !o->f) return; int n = 33, k = o->sp ? o->sp->comp : 3; F pos[33], col[33 * 5];
    for (int i = 0; i < n; i++) { F t = o->f->d0 + (o->f->d1 - o->f->d0) * i / (n - 1); pos[i] = (F)i / (n - 1); F r[8] = { 0, 0, 0, 0, 1 }; r[k] = 1; o->f->k.f(o->f->info, &t, r); memcpy(col + i * (k + 1), r, (k + 1) * 8); }
    id g = CGGradientCreateWithColorComponents(o->sp, col, pos, n); if (o->radiale) CGContextDrawRadialGradient(c, g, o->a, o->ra, o->b, o->rb, o->est); else CGContextDrawLinearGradient(c, g, o->a, o->b, o->est); [g release];
}

// Strati: un contesto a parte.
VIS id CGLayerCreateWithContext(OSUContesto *c, NSSize z, id i) { OSUStrato *l = NUOVO(OSUStrato, STRATO); l->mis = z; l->c = CGBitmapContextCreate(0, fmax(1, ceil(z.width)), fmax(1, ceil(z.height)), 8, 0, [spazio(1, 3) autorelease], 2 | 2 << 12); return l; }
VIS id CGLayerGetContext(OSUStrato *l) { return l ? l->c : nil; }
VIS NSSize CGLayerGetSize(OSUStrato *l) { return l ? l->mis : NSZeroSize; }
VIS void CGContextDrawLayerInRect(OSUContesto *c, NSRect r, OSUStrato *l) { if (!l || !c) return; id i = da_superficie(l->c->s, 0); CGContextDrawImage(c, r, i); [i release]; }
VIS void CGContextDrawLayerAtPoint(OSUContesto *c, NSPoint p, OSUStrato *l) { if (l) CGContextDrawLayerInRect(c, NSMakeRect(p.x, p.y, l->mis.width, l->mis.height), l); }

// ---------------- testo ----------------

// I programmi passano un NSFont dove serve un CTFont, e viceversa: su macOS sono la stessa cosa.
static OSUCarattere *qui(id f) {
    if (!f || [f isKindOfClass:[OSUCarattere class]]) return f; if (![f isKindOfClass:[NSFont class]]) return nil;
    static NSMutableDictionary *t; NSString *k = [NSString stringWithFormat:@"%@ %g", [f fontName], [f pointSize]]; OSUCarattere *c;
    @synchronized ([OSUCarattere class]) { if (!t) t = [NSMutableDictionary new]; if (!(c = [t objectForKey:k])) { c = NUOVO(OSUCarattere, CARATTERE); c->nome = [[f fontName] copy]; c->corpo = [f pointSize]; c->grasso = ([[NSFontManager sharedFontManager] traitsOfFont:f] & NSBoldFontMask) != 0; [t setObject:c forKey:k]; } }
    return c;
}
static void scrittura(cairo_t *cr, OSUCarattere *f) {
    f = qui(f);
    NSString *n = f && f->nome ? f->nome : @"Helvetica"; int mono = [n rangeOfString:@"Mon"].length || [n rangeOfString:@"Menlo"].length || [n rangeOfString:@"Consol"].length || [n rangeOfString:@"Code"].length || [n rangeOfString:@"Courier"].length, con = [n rangeOfString:@"Times"].length || [n rangeOfString:@"Georgia"].length;
    int gr = (f && f->grasso) || [n rangeOfString:@"Bold"].length, co = (f && f->corsivo) || [n rangeOfString:@"Italic"].length || [n rangeOfString:@"Oblique"].length;
    cairo_select_font_face(cr, mono ? "monospace" : con ? "serif" : "sans-serif", co ? CAIRO_FONT_SLANT_ITALIC : CAIRO_FONT_SLANT_NORMAL, gr ? CAIRO_FONT_WEIGHT_BOLD : CAIRO_FONT_WEIGHT_NORMAL);
    cairo_matrix_t m; cairo_matrix_init_scale(&m, f ? f->corpo : 12, -(f ? f->corpo : 12)); cairo_set_font_matrix(cr, &m);
}
VIS id CTFontCreateWithName(id n, F corpo, const Affine *m) { OSUCarattere *f = NUOVO(OSUCarattere, CARATTERE); f->nome = [[n description] copy]; f->corpo = corpo > 0 ? corpo : 12; return f; }
VIS id CTFontCreateUIFontForLanguage(u32 t, F corpo, id l) { return CTFontCreateWithName(@"Helvetica", corpo > 0 ? corpo : 13, 0); }
VIS id CTFontCreateForString(id f, id s, NSRange r) { return [f retain]; }
VIS id CTFontCopyFullName(OSUCarattere *f) { f = qui(f); return f ? [f->nome copy] : nil; } VIS id CTFontCopyFamilyName(OSUCarattere *f) { f = qui(f); return f ? [f->nome copy] : nil; } VIS id CTFontCopyPostScriptName(OSUCarattere *f) { f = qui(f); return f ? [f->nome copy] : nil; }
static void misure(OSUCarattere *f, cairo_font_extents_t *e) { f = qui(f); if (!f) { memset(e, 0, sizeof *e); return; } cairo_t *cr = banco(); cairo_save(cr); scrittura(cr, f); cairo_matrix_t m; cairo_matrix_init_scale(&m, f->corpo, f->corpo); cairo_set_font_matrix(cr, &m); cairo_font_extents(cr, e); cairo_restore(cr); }
VIS F CTFontGetAscent(id f) { cairo_font_extents_t e; misure(f, &e); return e.ascent; }
VIS F CTFontGetDescent(id f) { cairo_font_extents_t e; misure(f, &e); return e.descent; }
VIS F CTFontGetLeading(id f) { return 0; }
VIS F CTFontGetSize(OSUCarattere *f) { f = qui(f); return f ? f->corpo : 0; }
VIS bool CTFontGetGlyphsForCharacters(id f, const unichar *u, unsigned short *g, long n) { memcpy(g, u, n * 2); return true; }
static F largo(OSUCarattere *f, NSString *s) { cairo_t *cr = banco(); cairo_text_extents_t e; cairo_save(cr); scrittura(cr, f); cairo_text_extents(cr, [s UTF8String] ?: "", &e); cairo_restore(cr); return e.x_advance; }
VIS F CTFontGetAdvancesForGlyphs(id f, u32 o, const unsigned short *g, NSSize *a, long n) { F t = 0; for (long i = 0; i < n; i++) { F w = largo(f, [NSString stringWithCharacters:(unichar *)g + i length:1]); t += w; if (a) a[i] = NSMakeSize(w, 0); } return t; }
static OSUCarattere *font_di(NSAttributedString *s, NSUInteger i, NSRange *r) {
    NSDictionary *d = [s length] ? [s attributesAtIndex:i effectiveRange:r] : nil; id f = [d objectForKey:@"NSFont"] ?: [d objectForKey:@"kCTFontAttributeName"]; if ([f isKindOfClass:[OSUCarattere class]]) return f;
    if ([f isKindOfClass:[NSFont class]]) return [CTFontCreateWithName([f fontName], [f pointSize], 0) autorelease]; return [CTFontCreateWithName(@"Helvetica", 12, 0) autorelease];
}
VIS id CTLineCreateWithAttributedString(NSAttributedString *s) { OSURiga *l = NUOVO(OSURiga, RIGA); l->s = [s copy]; return l; }
VIS F CTLineGetTypographicBounds(OSURiga *l, F *a, F *d, F *g) {
    F w = 0, A = 0, D = 0; for (NSUInteger i = 0; l && i < [l->s length];) { NSRange r; OSUCarattere *f = font_di(l->s, i, &r); w += largo(f, [[l->s string] substringWithRange:r]); A = fmax(A, CTFontGetAscent(f)); D = fmax(D, CTFontGetDescent(f)); i = NSMaxRange(r); }
    if (a) *a = A; if (d) *d = D; if (g) *g = 0; return w;
}
VIS NSRect CTLineGetImageBounds(OSURiga *l, id c) { F a, d, w = CTLineGetTypographicBounds(l, &a, &d, 0); return NSMakeRect(0, -d, w, a + d); }
VIS F CTLineGetOffsetForStringIndex(OSURiga *l, long i, F *due) { NSUInteger n = l ? [l->s length] : 0; if ((NSUInteger)i > n) i = n; OSURiga *p = CTLineCreateWithAttributedString([l->s attributedSubstringFromRange:NSMakeRange(0, i)]); F w = CTLineGetTypographicBounds(p, 0, 0, 0); [p release]; if (due) *due = w; return w; }
VIS long CTLineGetGlyphCount(OSURiga *l) { return l ? [l->s length] : 0; }
VIS void CTLineDraw(OSURiga *l, OSUContesto *c) {
    if (!l || !c) return;
    for (NSUInteger i = 0; i < [l->s length];) {
        NSRange r; OSUCarattere *f = font_di(l->s, i, &r); NSDictionary *d = [l->s attributesAtIndex:i effectiveRange:0]; id k = [d objectForKey:@"kCTForegroundColorAttributeName"] ?: [d objectForKey:@"CTForegroundColor"] ?: [d objectForKey:NSForegroundColorAttributeName]; F v[4]; memcpy(v, ST->fill, 32); if (k) colore(k, v);
        NSString *t = [[l->s string] substringWithRange:r];
        DISEGNA(cairo_save(cr); modo(c, cr); tinta(c, cr, v); cairo_matrix_t m; cairo_matrix_init(&m, c->testo.a, c->testo.b, c->testo.c, c->testo.d, c->tx, c->ty); cairo_transform(cr, &m); scrittura(cr, f); cairo_new_path(cr); cairo_move_to(cr, 0, 0); cairo_show_text(cr, [t UTF8String] ?: ""); cairo_new_path(cr); cairo_restore(cr));
        { F w = largo(f, t); c->tx += w * c->testo.a; c->ty += w * c->testo.b; } i = NSMaxRange(r);
    }
}
// I tratti di una riga: lettere vicine con gli stessi attributi. Ogni lettera e' un segno.
@interface OSUTratto : OSUGrafica { @public NSString *s; NSDictionary *a; F x0; NSUInteger da; } @end
@implementation OSUTratto - (void)dealloc { [s release]; [a release]; [super dealloc]; } @end
VIS NSArray *CTLineGetGlyphRuns(OSURiga *l) {
    NSMutableArray *m = [NSMutableArray array]; F x = 0;
    for (NSUInteger i = 0; l && i < [l->s length];) { NSRange r; OSUCarattere *f = font_di(l->s, i, &r); [l->s attributesAtIndex:i effectiveRange:&r]; OSUTratto *t = NUOVO(OSUTratto, RIGA); t->s = [[[l->s string] substringWithRange:r] retain]; t->da = i; t->x0 = x;
        NSMutableDictionary *d = [[l->s attributesAtIndex:i effectiveRange:0] mutableCopy]; if (![d objectForKey:@"NSFont"]) [d setObject:f forKey:@"NSFont"]; [d setObject:[d objectForKey:@"NSFont"] forKey:@"kCTFontAttributeName"]; t->a = d; x += largo(f, t->s); [m addObject:t]; [t release]; i = NSMaxRange(r); }
    return m; }
static NSRange tratto(OSUTratto *t, NSRange r) { if (!r.length) r.length = [t->s length] - r.location; return r; }
VIS long CTRunGetGlyphCount(OSUTratto *t) { return t ? [t->s length] : 0; } VIS id CTRunGetAttributes(OSUTratto *t) { return t ? t->a : nil; } VIS NSRange CTRunGetStringRange(OSUTratto *t) { return NSMakeRange(t->da, [t->s length]); }
VIS const void *CTRunGetGlyphsPtr(id t) { return 0; } VIS const void *CTRunGetPositionsPtr(id t) { return 0; } VIS const void *CTRunGetAdvancesPtr(id t) { return 0; } VIS const void *CTRunGetStringIndicesPtr(id t) { return 0; }
VIS void CTRunGetGlyphs(OSUTratto *t, NSRange r, unsigned short *g) { [t->s getCharacters:g range:tratto(t, r)]; }
VIS void CTRunGetStringIndices(OSUTratto *t, NSRange r, long *v) { r = tratto(t, r); for (NSUInteger i = 0; i < r.length; i++) v[i] = t->da + r.location + i; }
VIS void CTRunGetAdvances(OSUTratto *t, NSRange r, NSSize *v) { r = tratto(t, r); OSUCarattere *f = qui([t->a objectForKey:@"NSFont"]); for (NSUInteger i = 0; i < r.length; i++) v[i] = NSMakeSize(largo(f, [t->s substringWithRange:NSMakeRange(r.location + i, 1)]), 0); }
VIS void CTRunGetPositions(OSUTratto *t, NSRange r, NSPoint *v) { r = tratto(t, r); OSUCarattere *f = qui([t->a objectForKey:@"NSFont"]); F x = t->x0 + (r.location ? largo(f, [t->s substringToIndex:r.location]) : 0); for (NSUInteger i = 0; i < r.length; i++) { v[i] = NSMakePoint(x, 0); x += largo(f, [t->s substringWithRange:NSMakeRange(r.location + i, 1)]); } }
VIS NSRect CTRunGetImageBounds(OSUTratto *t, id c, NSRange r) { r = tratto(t, r); id f = [t->a objectForKey:@"NSFont"]; F d = CTFontGetDescent(f); return NSMakeRect(0, -d, largo(qui(f), [t->s substringWithRange:r]), d + CTFontGetAscent(f)); }
VIS F CTRunGetTypographicBounds(OSUTratto *t, NSRange r, F *a, F *d, F *g) { r = tratto(t, r); id f = [t->a objectForKey:@"NSFont"]; if (a) *a = CTFontGetAscent(f); if (d) *d = CTFontGetDescent(f); if (g) *g = 0; return largo(qui(f), [t->s substringWithRange:r]); }
VIS void CTFontDrawGlyphs(id f0, const unsigned short *g, const NSPoint *p, size_t n, OSUContesto *c) {
    OSUCarattere *f = qui(f0); if (!f || !c) return; F v[4]; memcpy(v, ST->fill, 32);
    DISEGNA(cairo_save(cr); modo(c, cr); tinta(c, cr, v); cairo_matrix_t m; cairo_matrix_init(&m, c->testo.a, c->testo.b, c->testo.c, c->testo.d, c->tx, c->ty); cairo_transform(cr, &m); scrittura(cr, f);
        for (size_t i = 0; i < n; i++) { unichar u[2] = { g[i], 0 }; int k = 1; if (u[0] >= 0xD800 && u[0] < 0xDC00 && i + 1 < n) { u[1] = g[i + 1]; k = 2; } if (u[0] <= 32) continue; NSString *t = [[NSString alloc] initWithCharacters:u length:k]; cairo_new_path(cr); cairo_move_to(cr, p[i].x, p[i].y); cairo_show_text(cr, [t UTF8String] ?: ""); [t release]; i += k - 1; }
        cairo_new_path(cr); cairo_restore(cr)); }
VIS F CTFontGetXHeight(id f) { return CTFontGetAscent(f) * .56; } VIS F CTFontGetCapHeight(id f) { return CTFontGetAscent(f) * .77; } VIS F CTFontGetUnderlinePosition(id f) { return -CTFontGetSize(f) * .1; } VIS F CTFontGetUnderlineThickness(id f) { return fmax(1, CTFontGetSize(f) * .06); }
VIS id CTFontDescriptorCreateWithNameAndSize(id n, F t) { return [[NSFontDescriptor fontDescriptorWithName:n size:t] retain]; }
VIS id CTFontCreateWithFontDescriptor(NSFontDescriptor *d, F t, const Affine *m) { return CTFontCreateWithName([d objectForKey:NSFontNameAttribute] ?: @"Helvetica", t > 0 ? t : [d pointSize], m); }
VIS id CTFontCopyFontDescriptor(id f) { f = qui(f); return f ? CTFontDescriptorCreateWithNameAndSize(((OSUCarattere *)f)->nome, ((OSUCarattere *)f)->corpo) : nil; }
VIS void CGContextSetTextMatrix(OSUContesto *c, Affine m) { if (c) { c->testo = m; c->tx = m.tx; c->ty = m.ty; } }
VIS Affine CGContextGetTextMatrix(OSUContesto *c) { if (!c) return CGAffineTransformIdentity; Affine m = c->testo; m.tx = c->tx; m.ty = c->ty; return m; }
VIS void CGContextSetTextPosition(OSUContesto *c, F x, F y) { if (c) { c->tx = x; c->ty = y; } }
VIS NSPoint CGContextGetTextPosition(OSUContesto *c) { return c ? NSMakePoint(c->tx, c->ty) : NSZeroPoint; }
VIS void CGContextSetTextDrawingMode(id c, int m) {}
VIS void CGContextSelectFont(OSUContesto *c, const char *n, F corpo, int e) { if (c) { [c->font release]; c->font = [[NSString alloc] initWithUTF8String:n]; c->corpo = corpo; } }
VIS void CGContextSetFontSize(OSUContesto *c, F v) { if (c) c->corpo = v; }
VIS void CGContextShowText(OSUContesto *c, const char *s, size_t n) { if (!c) return; NSString *t = [[[NSString alloc] initWithBytes:s length:n encoding:NSMacOSRomanStringEncoding] autorelease]; id f = [CTFontCreateWithName(c->font ?: @"Helvetica", c->corpo ?: 12, 0) autorelease]; OSURiga *l = CTLineCreateWithAttributedString([[[NSAttributedString alloc] initWithString:t ?: @"" attributes:[NSDictionary dictionaryWithObject:f forKey:@"NSFont"]] autorelease]); CTLineDraw(l, c); [l release]; }
VIS void CGContextShowTextAtPoint(OSUContesto *c, F x, F y, const char *s, size_t n) { CGContextSetTextPosition(c, x, y); CGContextShowText(c, s, n); }

// ---------------- file di immagini ----------------

static NSString *uti_di(NSData *d) { const u8 *p = [d bytes]; size_t n = [d length]; if (n > 4) { if (p[0] == 0x89) return @"public.png"; if (p[0] == 0xFF) return @"public.jpeg"; if (p[0] == 'G') return @"com.compuserve.gif"; if (p[0] == 'B') return @"com.microsoft.bmp"; } return @"public.tiff"; }
VIS id CGImageSourceCreateWithData(NSData *d, id o) { NSArray *r = d ? [NSBitmapImageRep imageRepsWithData:d] : nil; if (![r count]) return nil; OSUSorgente *s = NUOVO(OSUSorgente, SORGENTE); s->reps = [r retain]; s->uti = [uti_di(d) retain]; return s; }
VIS id CGImageSourceCreateWithURL(NSURL *u, id o) { return CGImageSourceCreateWithData([NSData dataWithContentsOfURL:u], o); }
VIS size_t CGImageSourceGetCount(OSUSorgente *s) { return s ? [s->reps count] : 0; }
VIS id CGImageSourceGetType(OSUSorgente *s) { return s ? s->uti : nil; }
VIS id CGImageSourceCreateImageAtIndex(OSUSorgente *s, size_t i, id o) { return s && i < [s->reps count] ? di_rep([s->reps objectAtIndex:i]) : nil; }
VIS id CGImageSourceCreateThumbnailAtIndex(OSUSorgente *s, size_t i, id o) { return CGImageSourceCreateImageAtIndex(s, i, o); }
VIS id CGImageSourceCopyPropertiesAtIndex(OSUSorgente *s, size_t i, id o) { if (!s || i >= [s->reps count]) return nil; NSBitmapImageRep *r = [s->reps objectAtIndex:i]; return [[NSDictionary alloc] initWithObjectsAndKeys:[NSNumber numberWithInteger:[r pixelsWide]], @"kCGImagePropertyPixelWidth", [NSNumber numberWithInteger:[r pixelsHigh]], @"kCGImagePropertyPixelHeight", nil]; }
VIS id CGImageSourceCopyTypeIdentifiers(void) { return [[NSArray alloc] initWithObjects:@"public.png", @"public.jpeg", @"public.tiff", @"com.compuserve.gif", @"com.microsoft.bmp", nil]; }
VIS id CGImageDestinationCopyTypeIdentifiers(void) { return [[NSArray alloc] initWithObjects:@"public.png", @"public.jpeg", @"public.tiff", nil]; }
static id destino(id dove, id t) { OSUDestino *d = NUOVO(OSUDestino, DESTINO); d->dove = [dove retain]; d->uti = [[t description] copy]; d->reps = [NSMutableArray new]; return d; }
VIS id CGImageDestinationCreateWithURL(NSURL *u, id t, size_t n, id o) { return destino(u, t); }
VIS id CGImageDestinationCreateWithData(NSMutableData *u, id t, size_t n, id o) { return destino(u, t); }
VIS void CGImageDestinationAddImage(OSUDestino *d, id i, id o) { id r = rep_di(i); if (d && r) [d->reps addObject:r]; }
VIS void CGImageDestinationAddImageFromSource(OSUDestino *d, OSUSorgente *s, size_t i, id o) { if (d && s && i < [s->reps count]) [d->reps addObject:[s->reps objectAtIndex:i]]; }
VIS void CGImageDestinationSetProperties(id d, id o) {}
VIS bool CGImageDestinationFinalize(OSUDestino *d) {
    if (!d || ![d->reps count]) return false; int t = [d->uti rangeOfString:@"png"].length ? NSPNGFileType : [d->uti rangeOfString:@"jp"].length ? NSJPEGFileType : [d->uti rangeOfString:@"gif"].length ? NSGIFFileType : [d->uti rangeOfString:@"bmp"].length ? NSBMPFileType : NSTIFFFileType;
    NSData *x = [NSBitmapImageRep representationOfImageRepsInArray:d->reps usingType:t properties:nil]; if (!x) return false;
    if ([d->dove isKindOfClass:[NSMutableData class]]) { [d->dove appendData:x]; return true; } return [x writeToURL:d->dove atomically:YES];
}

// ---------------- schermo ----------------

static NSRect schermo(void) { return [[NSScreen mainScreen] frame]; }
VIS u32 CGMainDisplayID(void) { return 1; }
VIS NSRect CGDisplayBounds(u32 d) { NSRect r = schermo(); r.origin = NSZeroPoint; return r; }
VIS size_t CGDisplayPixelsWide(u32 d) { return schermo().size.width; } VIS size_t CGDisplayPixelsHigh(u32 d) { return schermo().size.height; }
VIS NSSize CGDisplayScreenSize(u32 d) { NSRect r = schermo(); return NSMakeSize(r.size.width * 25.4 / 96, r.size.height * 25.4 / 96); }
static int elenco(u32 max, u32 *l, u32 *n) { if (l && max) l[0] = 1; if (n) *n = 1; return 0; }
VIS int CGGetActiveDisplayList(u32 m, u32 *l, u32 *n) { return elenco(m, l, n); } VIS int CGGetOnlineDisplayList(u32 m, u32 *l, u32 *n) { return elenco(m, l, n); }
VIS int CGGetDisplaysWithPoint(NSPoint p, u32 m, u32 *l, u32 *n) { return elenco(m, l, n); } VIS int CGGetDisplaysWithRect(NSRect p, u32 m, u32 *l, u32 *n) { return elenco(m, l, n); }
VIS id CGDisplayCurrentMode(u32 d) { static NSDictionary *m; if (!m) { NSRect r = schermo(); m = [[NSDictionary alloc] initWithObjectsAndKeys:[NSNumber numberWithInt:r.size.width], @"Width", [NSNumber numberWithInt:r.size.height], @"Height", [NSNumber numberWithInt:32], @"BitsPerPixel", [NSNumber numberWithInt:8], @"BitsPerSample", [NSNumber numberWithInt:3], @"SamplesPerPixel", [NSNumber numberWithInt:60], @"RefreshRate", [NSNumber numberWithInt:1], @"Mode", nil]; } return m; }
VIS id CGDisplayCopyDisplayMode(u32 d) { return [CGDisplayCurrentMode(d) retain]; } VIS void CGDisplayModeRelease(id m) { [m release]; } VIS id CGDisplayModeRetain(id m) { return [m retain]; }
VIS size_t CGDisplayModeGetWidth(id m) { return [[m objectForKey:@"Width"] intValue]; } VIS size_t CGDisplayModeGetHeight(id m) { return [[m objectForKey:@"Height"] intValue]; } VIS F CGDisplayModeGetRefreshRate(id m) { return 60; }
VIS id CGDisplayCopyColorSpace(u32 d) { return spazio(1, 3); }
VIS bool CGDisplayIsMain(u32 d) { return true; } VIS bool CGDisplayIsActive(u32 d) { return true; } VIS bool CGDisplayIsBuiltin(u32 d) { return false; } VIS u32 CGDisplayIOServicePort(u32 d) { return 1; } VIS F CGDisplayRotation(u32 d) { return 0; }
VIS int CGDisplayCapture(u32 d) { return 0; } VIS int CGDisplayRelease(u32 d) { return 0; } VIS int CGCaptureAllDisplays(void) { return 0; } VIS int CGReleaseAllDisplays(void) { return 0; }
VIS int CGDisplayHideCursor(u32 d) { [NSCursor hide]; return 0; } VIS int CGDisplayShowCursor(u32 d) { [NSCursor unhide]; return 0; }
VIS int CGShieldingWindowLevel(void) { return 2147483628; }
VIS int CGWindowLevelForKey(int k) { static const int l[] = { -2147483647, -2147483623, -2147483603, -20, 0, 3, 3, 20, 24, 25, 1000, 101, 500, 2147483631 }; return k >= 0 && k < 14 ? l[k] : 0; }
VIS id CGWindowListCopyWindowInfo(u32 o, u32 w) { return [NSArray new]; }
VIS int CGWarpMouseCursorPosition(NSPoint p) { return 0; } VIS int CGAssociateMouseAndMouseCursorPosition(bool b) { return 0; } VIS int SetMouseCoalescingEnabled(bool n, bool *o) { if (o) *o = true; return 0; }
VIS id IODisplayCreateInfoDictionary(u32 s, u32 o) { NSSize z = CGDisplayScreenSize(1); return [[NSDictionary alloc] initWithObjectsAndKeys:[NSNumber numberWithInt:z.width], @"DisplayHorizontalImageSize", [NSNumber numberWithInt:z.height], @"DisplayVerticalImageSize", nil]; } VIS int IOObjectRelease(u32 o) { return 0; }
VIS int CMGetDefaultDevice(u32 c, u32 *d) { if (d) *d = 0; return -1; } VIS int CMGetDeviceDefaultProfileID(void) { return -1; } VIS int CMGetDeviceProfile(void) { return -1; } VIS int CMOpenProfile(void **p, void *l) { if (p) *p = 0; return -1; } VIS int CMGetDefaultProfileBySpace(u32 s, void **p) { if (p) *p = 0; return -1; } VIS int CMGetSystemProfile(void **p) { if (p) *p = 0; return -1; } VIS int CMCloseProfile(void *p) { return 0; } VIS int CMGetProfileHeader(void *p, void *h) { return -1; }
VIS int NCWNewColorWorld(void **w, void *a, void *b) { if (w) *w = 0; return -1; } VIS int CWMatchBitmap(void) { return -1; } VIS int CWMatchColors(void) { return -1; } VIS void CWDisposeColorWorld(void *w) {}
// La versione di macOS che dichiariamo.
VIS short Gestalt(u32 s, int *r) { int v; switch (s) { case 'sysv': v = 0x1090; break; case 'sys1': v = 10; break; case 'sys2': v = 13; break; case 'sys3': v = 6; break; case 'sysa': v = 10; break; case 'ram ': v = 2147483647; break; default: if (r) *r = 0; return -5551; } if (r) *r = v; return 0; }

// Per pdf.m: quanti punti dello schermo vale un'unita', e una superficie di cairo dipinta nel rettangolo.
F cocoa_scala(OSUContesto *c) { F k = 1; if (c) DISEGNA(double x = 1, y = 0; cairo_user_to_device_distance(cr, &x, &y); k = hypot(x, y)); return k > 0 ? k : 1; }
void cocoa_superficie(OSUContesto *c, NSRect r, cairo_surface_t *s) { OSUImmagine *i = da_superficie(s, 0); CGContextDrawImage(c, r, i); [i release]; }

// Un contesto sopra una superficie qualsiasi di cairo (per i PDF); la superficie passa a lui.
id cocoa_contesto_cairo(cairo_surface_t *s, F w, F h) { OSUContesto *c = NUOVO(OSUContesto, CONTESTO); c->cr = cairo_create(s); cairo_surface_destroy(s); c->w = w; c->h = h; c->st[0] = fresco; c->testo = CGAffineTransformIdentity; cairo_matrix_init(&c->base, 1, 0, 0, -1, 0, h); return c; }
cairo_t *cocoa_cairo_di(OSUContesto *c) { return c->cr; }
id cocoa_destino(id d) { return destino(d, nil); } id cocoa_dove(OSUDestino *d) { return d ? d->dove : nil; }
VIS void CGContextBeginTransparencyLayerWithRect(OSUContesto *c, NSRect r, id i) { CGContextBeginTransparencyLayer(c, i); }

// La superficie come la vuole GNUstep: una sottoclasse della sua CairoSurface, che nasce con la parte grafica.
static NSSize sup_size(id o, SEL s) { NSValue *v = m_getAssociated(o, "osu-misura"); return [v sizeValue]; }
static BOOL sup_schermo(id o, SEL s) { return NO; }
id cocoa_superficie_gs(cairo_surface_t *s, NSSize z) {
    static Class k; if (!s) return nil; if (!k) { Class b = NSClassFromString(@"CairoSurface"); if (!b) return nil; k = objc_allocateClassPair(b, "OSUSuperficie", 0); class_addMethod(k, @selector(size), (IMP)sup_size, "{_NSSize=dd}16@0:8"); class_addMethod(k, @selector(isDrawingToScreen), (IMP)sup_schermo, "c16@0:8"); objc_registerClassPair(k); }
    id o = [[k new] autorelease]; Ivar v = class_getInstanceVariable(k, "_surface"); *(cairo_surface_t **)((char *)o + ivar_getOffset(v)) = cairo_surface_reference(s); m_setAssociated(o, "osu-misura", [NSValue valueWithSize:z], 0x301); return o;
}
