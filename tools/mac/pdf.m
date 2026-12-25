// Universal OS - componenti Mac: il nostro PDFKit, sopra la libreria libera Poppler (GPL 2 o successiva).
// Scritto dalla documentazione pubblica di PDFKit; nessun codice di Apple. Licenza: GPL 2 o successiva.
// Poppler arriva con i "Componenti Mac" e si carica solo quando un programma apre un PDF.
#import <AppKit/AppKit.h>
#include <cairo/cairo.h>
#include <poppler.h>
#include <dlfcn.h>
#include <math.h>
#define PUB __attribute__((visibility("default")))
typedef double F; typedef struct { F a, b, c, d, tx, ty; } Affine;
extern Affine CGAffineTransformConcat(Affine, Affine); extern void CGContextConcatCTM(id, Affine), CGContextSaveGState(id), CGContextRestoreGState(id), CGContextTranslateCTM(id, F, F), CGContextScaleCTM(id, F, F), CGContextSetRGBFillColor(id, F, F, F, F), CGContextFillRect(id, NSRect), CGContextSetRGBStrokeColor(id, F, F, F, F), CGContextSetLineWidth(id, F), CGContextStrokeRect(id, NSRect), CGContextSetBlendMode(id, int), CGContextClipToRect(id, NSRect), CGContextBeginPath(id), CGContextMoveToPoint(id, F, F), CGContextAddLineToPoint(id, F, F), CGContextStrokePath(id), CGContextStrokeEllipseInRect(id, NSRect), CGContextFillEllipseInRect(id, NSRect);
F cocoa_scala(id c); void cocoa_superficie(id c, NSRect r, cairo_surface_t *s);

static void *pf(const char *n) {
    static void *h, *g; if (!h) h = dlopen("libpoppler-glib.so.8", RTLD_NOW | RTLD_GLOBAL); if (!g) g = dlopen("libgobject-2.0.so.0", RTLD_NOW | RTLD_GLOBAL); if (!g || !h) return NULL;
    void *r = dlsym(h, n); if (!r) r = dlsym(g, n); if (!r) fprintf(stderr, "osu-mac: pdf: manca %s\n", n); return r;
}
#define P(f) ((__typeof__(&f))({ static void *q; if (!q) q = pf(#f); q; }))
#define T(s) ((s) ? [NSString stringWithUTF8String:(s)] : nil)
static NSString *preso(char *s) { NSString *r = T(s); if (s) P(g_free)(s); return r; }

// ---------------- nomi pubblici ----------------
#define N(x) PUB NSString *const x = @#x;
#define V(x, v) PUB NSString *const x = @v;
N(PDFDocumentDidBeginWriteNotification) N(PDFDocumentDidEndPageWriteNotification) N(PDFDocumentDidEndWriteNotification) N(PDFDocumentDidUnlockNotification) N(PDFDocumentDidBeginFindNotification) N(PDFDocumentDidEndFindNotification) N(PDFDocumentDidFindMatchNotification)
N(PDFViewChangedHistoryNotification) N(PDFViewDisplayBoxChangedNotification) N(PDFViewDisplayModeChangedNotification) N(PDFViewPageChangedNotification) N(PDFViewScaleChangedNotification) N(PDFViewDocumentChangedNotification) N(PDFViewSelectionChangedNotification) N(PDFViewVisiblePagesChangedNotification) N(PDFViewAnnotationHitNotification) N(PDFViewCopyPermissionNotification) N(PDFViewPrintPermissionNotification)
V(PDFDocumentTitleAttribute, "Title") V(PDFDocumentAuthorAttribute, "Author") V(PDFDocumentSubjectAttribute, "Subject") V(PDFDocumentCreatorAttribute, "Creator") V(PDFDocumentProducerAttribute, "Producer") V(PDFDocumentCreationDateAttribute, "CreationDate") V(PDFDocumentModificationDateAttribute, "ModDate") V(PDFDocumentKeywordsAttribute, "Keywords")
V(PDFAnnotationKeyDefaultAppearance, "/DA") V(PDFAnnotationKeyIconName, "/Name") V(PDFAnnotationKeyLinePoints, "/L") V(PDFAnnotationKeySubtype, "/Subtype") V(PDFAnnotationWidgetSubtypeButton, "/Btn") V(PDFAnnotationWidgetSubtypeChoice, "/Ch") V(PDFAnnotationWidgetSubtypeText, "/Tx")
V(PDFAnnotationKeyContents, "/Contents") V(PDFAnnotationKeyColor, "/C") V(PDFAnnotationKeyRect, "/Rect") V(PDFAnnotationKeyFlags, "/F") V(PDFAnnotationKeyQuadding, "/Q") V(PDFAnnotationKeyInteriorColor, "/IC") V(PDFAnnotationKeyInklist, "/InkList") V(PDFAnnotationKeyQuadPoints, "/QuadPoints") V(PDFAnnotationKeyLineEndingStyles, "/LE") V(PDFAnnotationKeyBorder, "/Border") V(PDFAnnotationKeyBorderStyle, "/BS") V(PDFAnnotationKeyDestination, "/Dest") V(PDFAnnotationKeyAction, "/A") V(PDFAnnotationKeyDate, "/M") V(PDFAnnotationKeyName, "/NM") V(PDFAnnotationKeyPage, "/P") V(PDFAnnotationKeyPopup, "/Popup") V(PDFAnnotationKeyOpen, "/Open") V(PDFAnnotationKeyTextLabel, "/T")
PUB const F kPDFDestinationUnspecifiedValue = 3.40282346638528860e+38;

@class PDFPage, PDFDocument, PDFSelection, PDFAnnotation, PDFView;

// ---------------- classi semplici ----------------
@interface PDFBorder : NSObject <NSCopying, NSCoding> { long stile; F spesso, rx, ry; NSArray *tratti; } @end
@implementation PDFBorder
- (id)init { spesso = 1; return self; } - (id)initWithCoder:(NSCoder *)c { return [self init]; } - (void)encodeWithCoder:(NSCoder *)c { }
- (id)copyWithZone:(NSZone *)z { PDFBorder *b = [[self class] new]; b->stile = stile; b->spesso = spesso; b->rx = rx; b->ry = ry; b->tratti = [tratti copy]; return b; }
- (void)dealloc { [tratti release]; [super dealloc]; }
- (long)style { return stile; } - (void)setStyle:(long)s { stile = s; } - (F)lineWidth { return spesso; } - (void)setLineWidth:(F)w { spesso = w; }
- (F)horizontalCornerRadius { return rx; } - (void)setHorizontalCornerRadius:(F)r { rx = r; } - (F)verticalCornerRadius { return ry; } - (void)setVerticalCornerRadius:(F)r { ry = r; }
- (NSArray *)dashPattern { return tratti; } - (void)setDashPattern:(NSArray *)a { if (a != tratti) { [tratti release]; tratti = [a copy]; } }
- (NSDictionary *)borderKeyValues { return [NSDictionary dictionaryWithObject:[NSNumber numberWithDouble:spesso] forKey:@"W"]; } - (void)drawInRect:(NSRect)r { NSFrameRectWithWidth(r, spesso); }
@end

@interface PDFDestination : NSObject <NSCopying> { @public PDFPage *pagina; NSPoint punto; F zoom; } @end
@implementation PDFDestination
- (id)initWithPage:(PDFPage *)p atPoint:(NSPoint)q { pagina = [p retain]; punto = q; zoom = kPDFDestinationUnspecifiedValue; return self; }
- (void)dealloc { [pagina release]; [super dealloc]; } - (id)copyWithZone:(NSZone *)z { PDFDestination *d = [[[self class] alloc] initWithPage:pagina atPoint:punto]; d->zoom = zoom; return d; }
- (PDFPage *)page { return pagina; } - (NSPoint)point { return punto; } - (F)zoom { return zoom; } - (void)setZoom:(F)z { zoom = z; }
- (long)compare:(PDFDestination *)o {
    unsigned long a = [[(id)pagina document] indexForPage:pagina], b = [[(id)o->pagina document] indexForPage:o->pagina]; if (a != b) return a < b ? NSOrderedAscending : NSOrderedDescending;
    return punto.y > o->punto.y ? NSOrderedAscending : punto.y < o->punto.y ? NSOrderedDescending : NSOrderedSame;
}
@end

@interface PDFAction : NSObject <NSCopying> @end
@implementation PDFAction
- (id)copyWithZone:(NSZone *)z { return [self retain]; } - (NSString *)type { return @"Named"; }
@end
@interface PDFActionGoTo : PDFAction { PDFDestination *d; } @end
@implementation PDFActionGoTo
- (id)initWithDestination:(id)x { d = [x retain]; return self; } - (void)dealloc { [d release]; [super dealloc]; } - (PDFDestination *)destination { return d; } - (void)setDestination:(id)x { [x retain]; [d release]; d = x; } - (NSString *)type { return @"GoTo"; }
@end
@interface PDFActionURL : PDFAction { NSURL *u; } @end
@implementation PDFActionURL
- (id)initWithURL:(NSURL *)x { u = [x retain]; return self; } - (void)dealloc { [u release]; [super dealloc]; } - (NSURL *)URL { return u; } - (void)setURL:(NSURL *)x { [x retain]; [u release]; u = x; } - (NSString *)type { return @"URI"; }
@end
@interface PDFActionNamed : PDFAction { long n; } @end
@implementation PDFActionNamed
- (id)initWithName:(long)x { n = x; return self; } - (long)name { return n; } - (void)setName:(long)x { n = x; }
@end
@interface PDFActionRemoteGoTo : PDFAction { NSURL *u; unsigned long n; NSPoint q; } @end
@implementation PDFActionRemoteGoTo
- (id)initWithPageIndex:(unsigned long)i atPoint:(NSPoint)p fileURL:(NSURL *)x { n = i; q = p; u = [x retain]; return self; } - (void)dealloc { [u release]; [super dealloc]; } - (unsigned long)pageIndex { return n; } - (NSPoint)point { return q; } - (NSURL *)URL { return u; } - (NSString *)type { return @"GoToR"; }
@end
@interface PDFActionResetForm : PDFAction @end
@implementation PDFActionResetForm
- (NSString *)type { return @"ResetForm"; }
@end

// ---------------- documento e pagina ----------------
@interface PDFPage : NSObject <NSCopying> { @public PopplerPage *pp; PDFDocument *doc; NSMutableArray *note; NSString *testo; PopplerRectangle *posti; unsigned npost; NSRect scatola, taglio; BOOL taglia, mostra_note; long giro; NSImage *figura; NSString *etichetta; int letto; } @end
@interface PDFOutline : NSObject { @public PDFOutline *padre; NSMutableArray *figli; NSString *nome; PDFAction *azione; PDFDestination *meta; BOOL aperto; PDFDocument *doc; } @end
@interface PDFDocument : NSObject <NSCopying> { @public PopplerDocument *pd; NSData *dati; NSURL *url; NSMutableArray *pagine; NSMutableDictionary *info; PDFOutline *indice; id delegato; BOOL chiuso, cifrato, indice_letto, cerca; NSString *password; } @end
@interface PDFSelection : NSObject <NSCopying> { @public PDFDocument *doc; NSMutableArray *pagine; NSMutableArray *tratti; NSColor *colore; } @end
@interface PDFAnnotation : NSObject <NSCopying, NSCoding> { @public NSRect r; PDFPage *pagina; NSString *tipo, *contenuto, *autore, *nome; NSColor *colore; PDFBorder *bordo; PDFAction *azione; NSDate *data; NSMutableDictionary *altri; BOOL visibile, stampa, nostra; PopplerAnnot *pa; } @end

static NSRect girato(NSRect r) { return NSMakeRect(r.origin.x, r.origin.y, r.size.height, r.size.width); }

@implementation PDFPage
- (id)osuPagina:(PopplerPage *)p documento:(PDFDocument *)d {
    pp = p; doc = d; mostra_note = YES; if (!p) { scatola = NSMakeRect(0, 0, 612, 792); return self; }
    double w, h; P(poppler_page_get_size)(p, &w, &h); PopplerRectangle c = { 0 }; P(poppler_page_get_crop_box)(p, &c); scatola = NSMakeRect(c.x1, c.y1, w, h); return self;
}
- (id)init { return [self osuPagina:NULL documento:nil]; }
- (id)initWithImage:(NSImage *)i { [self init]; figura = [i retain]; scatola.size = [i size]; return self; }
- (id)copyWithZone:(NSZone *)z { PDFPage *q = [[self class] alloc]; if (pp) P(g_object_ref)(pp); q = [q osuPagina:pp documento:nil]; q->figura = [figura retain]; q->scatola = scatola; q->taglio = taglio; q->taglia = taglia; q->giro = giro; return q; }
- (void)dealloc { if (pp) P(g_object_unref)(pp); [note release]; [testo release]; free(posti); [figura release]; [etichetta release]; [super dealloc]; }
- (PDFDocument *)document { return doc; } - (void *)pageRef { return self; }
- (NSString *)label { if (!etichetta) { etichetta = pp ? [preso(({ char *l = NULL; P(g_object_get)(pp, "label", &l, NULL); l; })) retain] : nil; if (!etichetta) etichetta = [[NSString stringWithFormat:@"%lu", [(id)doc indexForPage:self] + 1] retain]; } return etichetta; }
- (NSRect)boundsForBox:(long)b { return b && taglia ? taglio : scatola; }
- (void)setBounds:(NSRect)r forBox:(long)b { if (b == 0) scatola = r; else { taglio = r; taglia = YES; } }
- (long)rotation { return giro; } - (void)setRotation:(long)g { giro = ((g % 360) + 360) % 360; }
- (BOOL)displaysAnnotations { return mostra_note; } - (void)setDisplaysAnnotations:(BOOL)b { mostra_note = b; }
- (Affine)transformForBox:(long)b {
    NSRect k = [self boundsForBox:b]; Affine m = { 1, 0, 0, 1, -k.origin.x, -k.origin.y }; F w = k.size.width, h = k.size.height;
    if (giro == 90) m = CGAffineTransformConcat(m, (Affine){ 0, -1, 1, 0, 0, w }); else if (giro == 180) m = CGAffineTransformConcat(m, (Affine){ -1, 0, 0, -1, w, h }); else if (giro == 270) m = CGAffineTransformConcat(m, (Affine){ 0, 1, -1, 0, h, 0 });
    return m;
}
- (void)transformContext:(id)c forBox:(long)b { CGContextConcatCTM(c, [self transformForBox:b]); }
- (void)transformContextForBox:(long)b { [self transformContext:(id)[[NSGraphicsContext currentContext] graphicsPort] forBox:b]; }
// La pagina disegnata, alla misura dello schermo; se ne tengono poche.
- (cairo_surface_t *)osuImmagine:(F)k {
    static struct { PDFPage *p; F k; cairo_surface_t *s; } tenute[8]; static int giro_; if (!pp) return NULL; F w = scatola.size.width, h = scatola.size.height; while (w * k * h * k > 24e6) k *= .8;
    @synchronized ([PDFPage class]) {
        for (int i = 0; i < 8; i++) if (tenute[i].p == self && fabs(tenute[i].k - k) < 1e-6) return cairo_surface_reference(tenute[i].s);
        cairo_surface_t *s = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, fmax(1, ceil(w * k)), fmax(1, ceil(h * k))); cairo_t *cr = cairo_create(s); cairo_set_source_rgb(cr, 1, 1, 1); cairo_paint(cr);
        cairo_scale(cr, cairo_image_surface_get_width(s) / w, cairo_image_surface_get_height(s) / h); P(poppler_page_render)(pp, cr); cairo_destroy(cr); cairo_surface_flush(s);
        int i = giro_++ % 8; if (tenute[i].s) cairo_surface_destroy(tenute[i].s); if (tenute[i].p) [tenute[i].p autorelease]; tenute[i].p = [self retain]; tenute[i].k = k; tenute[i].s = s; return cairo_surface_reference(s);
    }
}
- (void)drawWithBox:(long)b toContext:(id)c {
    CGContextSaveGState(c); [self transformContext:c forBox:b]; CGContextClipToRect(c, [self boundsForBox:b]);
    cairo_surface_t *s = [self osuImmagine:cocoa_scala(c)]; if (s) { cocoa_superficie(c, scatola, s); cairo_surface_destroy(s); }
    if (figura) [figura drawInRect:scatola fromRect:NSZeroRect operation:NSCompositeSourceOver fraction:1];
    if (mostra_note) for (PDFAnnotation *a in [self annotations]) if ([(id)a shouldDisplay]) [(id)a drawWithBox:b inContext:c];
    CGContextRestoreGState(c);
}
- (void)drawWithBox:(long)b { [self drawWithBox:b toContext:(id)[[NSGraphicsContext currentContext] graphicsPort]]; }
- (NSImage *)thumbnailOfSize:(NSSize)z forBox:(long)b {
    NSRect k = [self boundsForBox:b]; if (giro % 180) k = girato(k); F f = fmin(z.width / k.size.width, z.height / k.size.height); if (!(f > 0)) f = 1;
    NSImage *i = [[[NSImage alloc] initWithSize:NSMakeSize(fmax(1, round(k.size.width * f)), fmax(1, round(k.size.height * f)))] autorelease]; [i lockFocus]; id c = (id)[[NSGraphicsContext currentContext] graphicsPort];
    CGContextSaveGState(c); CGContextScaleCTM(c, f, f); [self drawWithBox:b toContext:c]; CGContextRestoreGState(c); [i unlockFocus]; return i;
}
- (void)osuLeggi {
    if (testo) return; if (!pp) { testo = @""; return; } NSString *t = preso(P(poppler_page_get_text)(pp)); testo = [(t ? t : @"") retain]; guint n = 0; PopplerRectangle *q = NULL; P(poppler_page_get_text_layout)(pp, &q, &n);
    // Poppler conta i caratteri interi, NSString le unita' da 16 bit.
    unsigned long u = [testo length]; posti = calloc(u + 1, sizeof *posti); unsigned j = 0; for (unsigned long i = 0; i < u && j < n; i++, j++) { posti[i] = q[j]; unichar x = [testo characterAtIndex:i]; if (x >= 0xD800 && x < 0xDC00 && i + 1 < u) posti[++i] = q[j]; } npost = u; P(g_free)(q);
}
- (NSString *)string { [self osuLeggi]; return testo; } - (unsigned long)numberOfCharacters { [self osuLeggi]; return [testo length]; }
- (NSAttributedString *)attributedString { return [[[NSAttributedString alloc] initWithString:[self string]] autorelease]; }
- (NSRect)characterBoundsAtIndex:(long)i { [self osuLeggi]; if (i < 0 || i >= npost) return NSZeroRect; PopplerRectangle q = posti[i]; F h = scatola.size.height; return NSMakeRect(scatola.origin.x + fmin(q.x1, q.x2), scatola.origin.y + h - fmax(q.y1, q.y2), fabs(q.x2 - q.x1), fabs(q.y2 - q.y1)); }
- (long)characterIndexAtPoint:(NSPoint)p { [self osuLeggi]; for (unsigned i = 0; i < npost; i++) if (NSPointInRect(p, [self characterBoundsAtIndex:i])) return i; return -1; }
// Il carattere piu' vicino: prima la riga, poi la colonna.
- (long)osuVicino:(NSPoint)p { [self osuLeggi]; long m = -1; F d = INFINITY; for (unsigned i = 0; i < npost; i++) { NSRect q = [self characterBoundsAtIndex:i]; if (q.size.height <= 0) continue; F y = p.y < NSMinY(q) ? NSMinY(q) - p.y : p.y > NSMaxY(q) ? p.y - NSMaxY(q) : 0, x = p.x < NSMinX(q) ? NSMinX(q) - p.x : p.x > NSMaxX(q) ? p.x - NSMaxX(q) : 0, e = y * 20 + x; if (e < d) { d = e; m = i; } } return m; }
- (PDFSelection *)selectionForRange:(NSRange)g { [self osuLeggi]; PDFSelection *s = [[(PDFSelection *)[PDFSelection alloc] initWithDocument:doc] autorelease]; g = NSIntersectionRange(g, NSMakeRange(0, npost)); if (g.length) { [s->pagine addObject:self]; [s->tratti addObject:[NSValue valueWithRange:g]]; } return s; }
- (PDFSelection *)selectionFromPoint:(NSPoint)a toPoint:(NSPoint)b { long i = [self osuVicino:a], j = [self osuVicino:b]; if (i < 0 || j < 0) return [self selectionForRange:NSMakeRange(0, 0)]; if (i > j) { long k = i; i = j; j = k; } return [self selectionForRange:NSMakeRange(i, j - i + 1)]; }
- (PDFSelection *)selectionForRect:(NSRect)q { [self osuLeggi]; PDFSelection *s = [self selectionForRange:NSMakeRange(0, 0)]; long da = -1; for (unsigned i = 0; i <= npost; i++) { NSRect k = i < npost ? [self characterBoundsAtIndex:i] : NSZeroRect; BOOL in = i < npost && NSPointInRect(NSMakePoint(NSMidX(k), NSMidY(k)), q); if (in && da < 0) da = i; if (!in && da >= 0) { [s->pagine addObject:self]; [s->tratti addObject:[NSValue valueWithRange:NSMakeRange(da, i - da)]]; da = -1; } } return s; }
- (PDFSelection *)osuAttorno:(NSPoint)p fino:(NSCharacterSet *)f { long i = [self characterIndexAtPoint:p]; if (i < 0 || [f characterIsMember:[testo characterAtIndex:i]]) return nil; long a = i, b = i; while (a > 0 && ![f characterIsMember:[testo characterAtIndex:a - 1]]) a--; while (b + 1 < npost && ![f characterIsMember:[testo characterAtIndex:b + 1]]) b++; return [self selectionForRange:NSMakeRange(a, b - a + 1)]; }
- (PDFSelection *)selectionForWordAtPoint:(NSPoint)p { NSMutableCharacterSet *s = [[[NSCharacterSet whitespaceAndNewlineCharacterSet] mutableCopy] autorelease]; [s formUnionWithCharacterSet:[NSCharacterSet punctuationCharacterSet]]; return [self osuAttorno:p fino:s]; }
- (PDFSelection *)selectionForLineAtPoint:(NSPoint)p { return [self osuAttorno:p fino:[NSCharacterSet characterSetWithCharactersInString:@"\n\r"]]; }
- (NSArray *)annotations {
    if (note) return note; note = [NSMutableArray new]; if (!pp || letto) return note; letto = 1;
    // Collegamenti e note gia' nel file: le disegna Poppler con la pagina, qui servono per clic ed elenchi.
    GList *l = P(poppler_page_get_link_mapping)(pp); for (GList *i = l; i; i = i->next) { PopplerLinkMapping *m = i->data; PDFAnnotation *a = [[[PDFAnnotation alloc] osuArea:m->area pagina:self tipo:@"Link"] autorelease]; [(id)a setAction:[(id)doc osuAzione:m->action]]; [note addObject:a]; } if (l) P(poppler_page_free_link_mapping)(l);
    l = P(poppler_page_get_annot_mapping)(pp); for (GList *i = l; i; i = i->next) { PopplerAnnotMapping *m = i->data; int t = P(poppler_annot_get_annot_type)(m->annot); static NSString *const nomi[] = { nil, @"Text", nil, @"FreeText", @"Line", @"Square", @"Circle", @"Polygon", @"PolyLine", @"Highlight", @"Underline", @"Squiggly", @"StrikeOut", @"Stamp", @"Caret", @"Ink" }; if (t < 1 || t >= 16 || !nomi[t]) continue;
        PDFAnnotation *a = [[[PDFAnnotation alloc] osuArea:m->area pagina:self tipo:nomi[t]] autorelease]; [(id)a setContents:preso(P(poppler_annot_get_contents)(m->annot))]; PopplerColor *k = P(poppler_annot_get_color)(m->annot); if (k) { [(id)a setColor:[NSColor colorWithCalibratedRed:k->red / 65535. green:k->green / 65535. blue:k->blue / 65535. alpha:1]]; P(g_free)(k); } [note addObject:a]; }
    if (l) P(poppler_page_free_annot_mapping)(l); return note;
}
- (void)addAnnotation:(PDFAnnotation *)a { [self annotations]; if (![note containsObject:a]) { [note addObject:a]; a->pagina = self; } }
- (void)removeAnnotation:(PDFAnnotation *)a { [[a retain] autorelease]; [note removeObject:a]; if (a->pagina == self) a->pagina = nil; }
- (PDFAnnotation *)annotationAtPoint:(NSPoint)p { for (PDFAnnotation *a in [[self annotations] reverseObjectEnumerator]) if (NSPointInRect(p, a->r)) return a; return nil; }
- (NSData *)dataRepresentation {
    NSMutableData *d = [NSMutableData data]; static cairo_status_t (*sc)(void *, const unsigned char *, unsigned); if (!pp) return nil; extern cairo_status_t cocoa_scrivi_dati(void *, const unsigned char *, unsigned); sc = cocoa_scrivi_dati;
    void *h = RTLD_DEFAULT; cairo_surface_t *(*nuova)(cairo_write_func_t, void *, double, double) = dlsym(h, "cairo_pdf_surface_create_for_stream"); if (!nuova) return nil;
    cairo_surface_t *s = nuova(sc, d, scatola.size.width, scatola.size.height); cairo_t *cr = cairo_create(s); P(poppler_page_render_for_printing)(pp, cr); cairo_show_page(cr); cairo_destroy(cr); cairo_surface_destroy(s); return d;
}
@end
PUB cairo_status_t cocoa_scrivi_dati(void *d, const unsigned char *b, unsigned n) { [(NSMutableData *)d appendBytes:b length:n]; return CAIRO_STATUS_SUCCESS; }

@implementation PDFOutline
- (id)init { figli = [NSMutableArray new]; aperto = YES; return self; } - (void)dealloc { for (PDFOutline *f in figli) f->padre = nil; [figli release]; [nome release]; [azione release]; [meta release]; [super dealloc]; }
- (PDFDocument *)document { return doc; } - (PDFOutline *)parent { return padre; } - (unsigned long)numberOfChildren { return [figli count]; } - (unsigned long)index { return padre ? [padre->figli indexOfObjectIdenticalTo:self] : 0; }
- (PDFOutline *)childAtIndex:(unsigned long)i { return i < [figli count] ? [figli objectAtIndex:i] : nil; } - (void)insertChild:(PDFOutline *)c atIndex:(unsigned long)i { [c retain]; [c removeFromParent]; [figli insertObject:c atIndex:MIN(i, [figli count])]; c->padre = self; c->doc = doc; [c release]; }
- (void)removeFromParent { PDFOutline *p = padre; padre = nil; if (p) [p->figli removeObjectIdenticalTo:self]; }
- (NSString *)label { return nome; } - (void)setLabel:(NSString *)s { if (s != nome) { [nome release]; nome = [s copy]; } } - (BOOL)isOpen { return aperto; } - (void)setIsOpen:(BOOL)b { aperto = b; }
- (PDFAction *)action { return azione; } - (void)setAction:(PDFAction *)a { [a retain]; [azione release]; azione = a; }
- (PDFDestination *)destination { return meta ? meta : [azione respondsToSelector:@selector(destination)] ? [(id)azione destination] : nil; } - (void)setDestination:(PDFDestination *)d { [d retain]; [meta release]; meta = d; }
@end

@implementation PDFDocument
- (BOOL)osuApri:(const char *)pw {
    GError *e = NULL; if (!pf("poppler_document_new_from_bytes")) { fprintf(stderr, "osu-mac: per i PDF aggiorna \"Componenti Mac\" dallo Store.\n"); return NO; }
    GBytes *b = P(g_bytes_new_static)([dati bytes], [dati length]); pd = P(poppler_document_new_from_bytes)(b, pw, &e); P(g_bytes_unref)(b);
    if (!pd) { if (e && e->code == POPPLER_ERROR_ENCRYPTED) { chiuso = cifrato = YES; return pw == NULL; } return NO; }
    chiuso = NO; int n = P(poppler_document_get_n_pages)(pd); Class c = [self pageClass]; [pagine removeAllObjects];
    if ([delegato respondsToSelector:@selector(classForPage)]) c = [delegato classForPage];
    for (int i = 0; i < n; i++) { PDFPage *p = [[c alloc] osuPagina:P(poppler_document_get_page)(pd, i) documento:self]; [pagine addObject:p]; [p release]; }
    return YES;
}
- (id)init { pagine = [NSMutableArray new]; return self; }
- (id)initWithData:(NSData *)d { [self init]; dati = [d retain]; if (![d length] || ![self osuApri:NULL]) { [self release]; return nil; } return self; }
- (id)initWithURL:(NSURL *)u { url = [u copy]; return [self initWithData:[NSData dataWithContentsOfURL:u]]; }
- (id)copyWithZone:(NSZone *)z { PDFDocument *d = [[self class] alloc]; d = [d initWithData:dati]; if (d) d->url = [url copy]; return d; }
- (void)dealloc { for (PDFPage *p in pagine) p->doc = nil; [pagine release]; if (pd) P(g_object_unref)(pd); [dati release]; [url release]; [info release]; [indice release]; [password release]; [super dealloc]; }
- (NSURL *)documentURL { return url; } - (void *)documentRef { return self; } - (id)delegate { return delegato; } - (void)setDelegate:(id)d {
    BOOL prima = [delegato respondsToSelector:@selector(classForPage)]; delegato = d;
    // Il programma puo' dire solo ora quale classe vuole per le pagine.
    if (!prima && pd && [d respondsToSelector:@selector(classForPage)] && [d classForPage] != [[pagine count] ? [pagine objectAtIndex:0] : nil class]) for (unsigned i = 0; i < [pagine count]; i++) { PDFPage *v = [pagine objectAtIndex:i]; if (!v->pp) continue; P(g_object_ref)(v->pp); PDFPage *p = [[[d classForPage] alloc] osuPagina:v->pp documento:self]; v->doc = nil; [pagine replaceObjectAtIndex:i withObject:p]; [p release]; } }
- (Class)pageClass { return [PDFPage class]; }
- (int)majorVersion { guint a = 1, b = 4; if (pd) P(poppler_document_get_pdf_version)(pd, &a, &b); return a; } - (int)minorVersion { guint a = 1, b = 4; if (pd) P(poppler_document_get_pdf_version)(pd, &a, &b); return b; }
- (BOOL)isEncrypted { return cifrato; } - (BOOL)isLocked { return chiuso; } - (BOOL)unlockWithPassword:(NSString *)p { if (!chiuso) return YES; if (![self osuApri:p ? [p UTF8String] : ""] || chiuso) return NO; password = [p copy]; [[NSNotificationCenter defaultCenter] postNotificationName:PDFDocumentDidUnlockNotification object:self]; return YES; }
- (int)osuPermessi { return pd ? P(poppler_document_get_permissions)(pd) : 0; }
- (BOOL)allowsPrinting { return [self osuPermessi] & POPPLER_PERMISSIONS_OK_TO_PRINT ? YES : NO; } - (BOOL)allowsCopying { return [self osuPermessi] & POPPLER_PERMISSIONS_OK_TO_COPY ? YES : NO; } - (BOOL)allowsDocumentChanges { return [self osuPermessi] & POPPLER_PERMISSIONS_OK_TO_MODIFY ? YES : NO; } - (BOOL)allowsCommenting { return [self osuPermessi] & POPPLER_PERMISSIONS_OK_TO_ADD_NOTES ? YES : NO; }
- (BOOL)allowsDocumentAssembly { return [self allowsDocumentChanges]; } - (BOOL)allowsContentAccessibility { return YES; } - (BOOL)allowsFormFieldEntry { return NO; } - (long)permissionsStatus { return chiuso ? 0 : cifrato ? 1 : 0; } - (unsigned long)accessPermissions { return 0xFF; }
- (NSDictionary *)documentAttributes {
    if (info) return info; info = [NSMutableDictionary new]; if (!pd) return info;
#define A(k, f) { NSString *s = preso(P(f)(pd)); if ([s length]) [info setObject:s forKey:k]; }
    A(PDFDocumentTitleAttribute, poppler_document_get_title) A(PDFDocumentAuthorAttribute, poppler_document_get_author) A(PDFDocumentSubjectAttribute, poppler_document_get_subject) A(PDFDocumentCreatorAttribute, poppler_document_get_creator) A(PDFDocumentProducerAttribute, poppler_document_get_producer)
    NSString *k = preso(P(poppler_document_get_keywords)(pd)); if ([k length]) [info setObject:[k componentsSeparatedByString:@", "] forKey:PDFDocumentKeywordsAttribute];
    time_t c = P(poppler_document_get_creation_date)(pd), m = P(poppler_document_get_modification_date)(pd); if (c > 0) [info setObject:[NSDate dateWithTimeIntervalSince1970:c] forKey:PDFDocumentCreationDateAttribute]; if (m > 0) [info setObject:[NSDate dateWithTimeIntervalSince1970:m] forKey:PDFDocumentModificationDateAttribute];
    return info;
}
- (void)setDocumentAttributes:(NSDictionary *)d { [info release]; info = [d mutableCopy]; }
- (unsigned long)pageCount { return [pagine count]; } - (PDFPage *)pageAtIndex:(unsigned long)i { return i < [pagine count] ? [pagine objectAtIndex:i] : nil; } - (unsigned long)indexForPage:(PDFPage *)p { return p ? [pagine indexOfObjectIdenticalTo:p] : NSNotFound; }
- (void)insertPage:(PDFPage *)p atIndex:(unsigned long)i { [pagine insertObject:p atIndex:MIN(i, [pagine count])]; p->doc = self; } - (void)removePageAtIndex:(unsigned long)i { PDFPage *p = [self pageAtIndex:i]; if (p) { p->doc = nil; [pagine removeObjectAtIndex:i]; } } - (void)exchangePageAtIndex:(unsigned long)a withPageAtIndex:(unsigned long)b { [pagine exchangeObjectAtIndex:a withObjectAtIndex:b]; }
- (NSString *)string { NSMutableString *s = [NSMutableString string]; for (PDFPage *p in pagine) { [s appendString:[p string]]; [s appendString:@"\n"]; } return s; }
- (NSData *)dataRepresentation { return dati; } - (NSData *)dataRepresentationWithOptions:(NSDictionary *)o { return dati; }
- (BOOL)writeToFile:(NSString *)f withOptions:(NSDictionary *)o { return [dati writeToFile:f atomically:YES]; } - (BOOL)writeToFile:(NSString *)f { return [self writeToFile:f withOptions:nil]; } - (BOOL)writeToURL:(NSURL *)u withOptions:(NSDictionary *)o { return [self writeToFile:[u path] withOptions:o]; } - (BOOL)writeToURL:(NSURL *)u { return [self writeToFile:[u path]]; }
- (PDFDestination *)osuMeta:(PopplerDest *)d {
    PopplerDest *mio = NULL; if (!d) return nil; if (d->type == POPPLER_DEST_NAMED) { d = mio = P(poppler_document_find_dest)(pd, d->named_dest); if (!d) return nil; }
    PDFPage *p = [self pageAtIndex:d->page_num - 1]; PDFDestination *r = p ? [[[PDFDestination alloc] initWithPage:p atPoint:NSMakePoint(d->change_left ? d->left : kPDFDestinationUnspecifiedValue, d->change_top ? d->top : NSMaxY(p->scatola))] autorelease] : nil; if (r && d->change_zoom && d->zoom > 0) [r setZoom:d->zoom]; if (mio) P(poppler_dest_free)(mio); return r;
}
- (PDFAction *)osuAzione:(PopplerAction *)a {
    if (a->type == POPPLER_ACTION_GOTO_DEST) { PDFDestination *d = [self osuMeta:a->goto_dest.dest]; return d ? [[[PDFActionGoTo alloc] initWithDestination:d] autorelease] : nil; }
    if (a->type == POPPLER_ACTION_URI) { NSURL *u = T(a->uri.uri) ? [NSURL URLWithString:T(a->uri.uri)] : nil; return u ? [[[PDFActionURL alloc] initWithURL:u] autorelease] : nil; } return nil;
}
- (void)osuIndice:(PopplerIndexIter *)i in:(PDFOutline *)p {
    if (i) do { PopplerAction *a = P(poppler_index_iter_get_action)(i); PDFOutline *o = [PDFOutline new]; o->doc = self; [o setLabel:T(a->any.title)]; [o setAction:[self osuAzione:a]]; o->aperto = P(poppler_index_iter_is_open)(i); [p insertChild:o atIndex:[p numberOfChildren]]; PopplerIndexIter *f = P(poppler_index_iter_get_child)(i); if (f) { [self osuIndice:f in:o]; P(poppler_index_iter_free)(f); } [o release]; P(poppler_action_free)(a); } while (P(poppler_index_iter_next)(i));
}
- (PDFOutline *)outlineRoot { if (!indice_letto && pd) { indice_letto = YES; PopplerIndexIter *i = P(poppler_index_iter_new)(pd); if (i) { indice = [PDFOutline new]; indice->doc = self; [self osuIndice:i in:indice]; P(poppler_index_iter_free)(i); } } return indice; }
- (void)setOutlineRoot:(PDFOutline *)o { [o retain]; [indice release]; indice = o; indice_letto = YES; }
- (PDFOutline *)outlineItemForSelection:(PDFSelection *)s { return nil; }
- (NSArray *)findString:(NSString *)s withOptions:(unsigned long)o { NSMutableArray *r = [NSMutableArray array]; if ([s length]) for (PDFPage *p in pagine) { NSString *t = [p string]; NSRange g = NSMakeRange(0, [t length]); while (g.length) { NSRange q = [t rangeOfString:s options:o & ~NSBackwardsSearch range:g]; if (!q.length) break; [r addObject:[p selectionForRange:q]]; g = NSMakeRange(NSMaxRange(q), [t length] - NSMaxRange(q)); } } return r; }
- (PDFSelection *)findString:(NSString *)s fromSelection:(PDFSelection *)da withOptions:(unsigned long)o {
    NSArray *l = [self findString:s withOptions:o]; if (![l count]) return nil; if (!da || ![da->pagine count]) return o & NSBackwardsSearch ? [l lastObject] : [l objectAtIndex:0]; unsigned long pg = [self indexForPage:[da->pagine objectAtIndex:0]], at = [[da->tratti objectAtIndex:0] rangeValue].location; PDFSelection *prima = nil;
    for (PDFSelection *x in l) { unsigned long q = [self indexForPage:[x->pagine objectAtIndex:0]], b = [[x->tratti objectAtIndex:0] rangeValue].location; BOOL dopo = q > pg || q == pg && b > at, stesso = q == pg && b == at; if (!(o & NSBackwardsSearch) && dopo) return x; if (o & NSBackwardsSearch) { if (dopo || stesso) return prima; prima = x; } } return prima;
}
- (void)osuTrova:(NSArray *)a { cerca = YES; NSNotificationCenter *n = [NSNotificationCenter defaultCenter]; if ([delegato respondsToSelector:@selector(documentDidBeginDocumentFind:)]) [delegato documentDidBeginDocumentFind:[NSNotification notificationWithName:PDFDocumentDidBeginFindNotification object:self]]; [n postNotificationName:PDFDocumentDidBeginFindNotification object:self];
    for (PDFSelection *s in [self findString:[a objectAtIndex:0] withOptions:[[a objectAtIndex:1] unsignedLongValue]]) { if (!cerca) break; if ([delegato respondsToSelector:@selector(didMatchString:)]) [delegato didMatchString:s]; [n postNotificationName:PDFDocumentDidFindMatchNotification object:self userInfo:[NSDictionary dictionaryWithObject:s forKey:@"PDFDocumentFoundSelection"]]; }
    cerca = NO; if ([delegato respondsToSelector:@selector(documentDidEndDocumentFind:)]) [delegato documentDidEndDocumentFind:[NSNotification notificationWithName:PDFDocumentDidEndFindNotification object:self]]; [n postNotificationName:PDFDocumentDidEndFindNotification object:self]; }
- (void)beginFindString:(NSString *)s withOptions:(unsigned long)o { [self performSelector:@selector(osuTrova:) withObject:[NSArray arrayWithObjects:s, [NSNumber numberWithUnsignedLong:o], nil] afterDelay:0]; } - (void)beginFindStrings:(NSArray *)l withOptions:(unsigned long)o { for (NSString *s in l) [self beginFindString:s withOptions:o]; }
- (void)cancelFindString { cerca = NO; [NSObject cancelPreviousPerformRequestsWithTarget:self]; } - (BOOL)isFinding { return cerca; }
- (PDFSelection *)selectionForEntireDocument { PDFSelection *s = [[(PDFSelection *)[PDFSelection alloc] initWithDocument:self] autorelease]; for (PDFPage *p in pagine) [s addSelection:[p selectionForRange:NSMakeRange(0, [p numberOfCharacters])]]; return s; }
- (PDFSelection *)osuDa:(PDFPage *)a indice:(long)i a:(PDFPage *)b indice:(long)j {
    unsigned long x = [self indexForPage:a], y = [self indexForPage:b]; if (x == NSNotFound || y == NSNotFound) return nil; if (x > y || x == y && i > j) { unsigned long t = x; x = y; y = t; long k = i; i = j; j = k; } PDFSelection *s = [[(PDFSelection *)[PDFSelection alloc] initWithDocument:self] autorelease]; if (i < 0) i = 0;
    for (unsigned long q = x; q <= y; q++) { PDFPage *p = [self pageAtIndex:q]; long da = q == x ? i : 0, fino = q == y ? j : (long)[p numberOfCharacters] - 1; if (fino >= da) [s addSelection:[p selectionForRange:NSMakeRange(da, fino - da + 1)]]; } return s;
}
- (PDFSelection *)selectionFromPage:(PDFPage *)a atPoint:(NSPoint)p toPage:(PDFPage *)b atPoint:(NSPoint)q { return [self osuDa:a indice:[a osuVicino:p] a:b indice:[b osuVicino:q]]; }
- (PDFSelection *)selectionFromPage:(PDFPage *)a atCharacterIndex:(unsigned long)i toPage:(PDFPage *)b atCharacterIndex:(unsigned long)j { return [self osuDa:a indice:i a:b indice:j]; }
- (NSPrintOperation *)printOperationForPrintInfo:(NSPrintInfo *)i scalingMode:(long)m autoRotate:(BOOL)g { PDFView *v = [[[NSClassFromString(@"PDFView") alloc] initWithFrame:NSMakeRect(0, 0, 612, 792)] autorelease]; [(id)v setDocument:self]; return [NSPrintOperation printOperationWithView:[(id)v documentView] printInfo:i ? i : [NSPrintInfo sharedPrintInfo]]; }
@end

@implementation PDFSelection
- (id)initWithDocument:(PDFDocument *)d { doc = d; pagine = [NSMutableArray new]; tratti = [NSMutableArray new]; return self; } - (id)init { return [self initWithDocument:nil]; } - (void)dealloc { [pagine release]; [tratti release]; [colore release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { PDFSelection *s = [(PDFSelection *)[[self class] alloc] initWithDocument:doc]; [s->pagine setArray:pagine]; [s->tratti setArray:tratti]; s->colore = [colore retain]; return s; }
- (NSArray *)pages { NSMutableArray *r = [NSMutableArray array]; for (PDFPage *p in pagine) if (![r containsObject:p]) [r addObject:p]; return r; } - (NSColor *)color { return colore; } - (void)setColor:(NSColor *)c { [c retain]; [colore release]; colore = c; }
- (NSString *)string { NSMutableString *s = [NSMutableString string]; for (unsigned i = 0; i < [pagine count]; i++) { if (i && ![s hasSuffix:@"\n"]) [s appendString:@"\n"]; [s appendString:[[[pagine objectAtIndex:i] string] substringWithRange:[[tratti objectAtIndex:i] rangeValue]]]; } return s; } - (NSAttributedString *)attributedString { return [[[NSAttributedString alloc] initWithString:[self string]] autorelease]; }
- (NSArray *)osuRighe:(PDFPage *)p { // i rettangoli delle righe su una pagina
    NSMutableArray *r = [NSMutableArray array]; for (unsigned i = 0; i < [pagine count]; i++) { if (p != [pagine objectAtIndex:i]) continue; NSRange g = [[tratti objectAtIndex:i] rangeValue]; NSRect u = NSZeroRect; for (unsigned long k = g.location; k < NSMaxRange(g); k++) { NSRect q = [p characterBoundsAtIndex:k]; unichar c = [[p string] characterAtIndex:k]; if (q.size.width <= 0 || c == '\n') continue; if (u.size.width > 0 && (NSMidY(q) < NSMinY(u) || NSMidY(q) > NSMaxY(u) || q.origin.x > NSMaxX(u) + 4 * q.size.height)) { [r addObject:[NSValue valueWithRect:u]]; u = NSZeroRect; } u = u.size.width > 0 ? NSUnionRect(u, q) : q; } if (u.size.width > 0) [r addObject:[NSValue valueWithRect:u]]; } return r; }
- (NSRect)boundsForPage:(PDFPage *)p { NSRect u = NSZeroRect; for (NSValue *v in [self osuRighe:p]) u = u.size.width > 0 ? NSUnionRect(u, [v rectValue]) : [v rectValue]; return u; }
- (unsigned long)numberOfTextRangesOnPage:(PDFPage *)p { unsigned long n = 0; for (PDFPage *q in pagine) n += q == p; return n; } - (NSRange)rangeAtIndex:(unsigned long)i onPage:(PDFPage *)p { for (unsigned k = 0; k < [pagine count]; k++) if ([pagine objectAtIndex:k] == p && !i--) return [[tratti objectAtIndex:k] rangeValue]; return NSMakeRange(NSNotFound, 0); }
- (NSArray *)selectionsByLine { NSMutableArray *r = [NSMutableArray array]; for (unsigned i = 0; i < [pagine count]; i++) { PDFPage *p = [pagine objectAtIndex:i]; NSRange g = [[tratti objectAtIndex:i] rangeValue]; unsigned long a = g.location; NSString *s = [p string]; for (unsigned long k = a; k <= NSMaxRange(g); k++) if (k == NSMaxRange(g) || [s characterAtIndex:k] == '\n') { if (k > a) [r addObject:[p selectionForRange:NSMakeRange(a, k - a)]]; a = k + 1; } } return r; }
- (void)addSelection:(PDFSelection *)s { if (!s) return; [pagine addObjectsFromArray:s->pagine]; [tratti addObjectsFromArray:s->tratti]; if (!doc) doc = s->doc; } - (void)addSelections:(NSArray *)l { for (PDFSelection *s in l) [self addSelection:s]; }
- (void)osuAllarga:(long)n fine:(BOOL)f { if (![pagine count]) return; unsigned i = f ? [pagine count] - 1 : 0; PDFPage *p = [pagine objectAtIndex:i]; NSRange g = [[tratti objectAtIndex:i] rangeValue]; long a = g.location, b = NSMaxRange(g), m = [p numberOfCharacters]; if (f) b += n; else a -= n; a = MAX(0, a); b = MIN(m, MAX(a, b)); [tratti replaceObjectAtIndex:i withObject:[NSValue valueWithRange:NSMakeRange(a, b - a)]]; }
- (void)extendSelectionAtEnd:(long)n { [self osuAllarga:n fine:YES]; } - (void)extendSelectionAtStart:(long)n { [self osuAllarga:n fine:NO]; } - (void)extendSelectionForLineBoundaries { }
- (void)drawForPage:(PDFPage *)p withBox:(long)b active:(BOOL)a { id c = (id)[[NSGraphicsContext currentContext] graphicsPort]; NSColor *k = [(colore ? colore : [NSColor selectedTextBackgroundColor]) colorUsingColorSpaceName:NSCalibratedRGBColorSpace]; CGContextSaveGState(c); [p transformContext:c forBox:b]; CGContextSetBlendMode(c, 1); CGContextSetRGBFillColor(c, [k redComponent], [k greenComponent], [k blueComponent], a ? 1 : .6); for (NSValue *v in [self osuRighe:p]) CGContextFillRect(c, [v rectValue]); CGContextRestoreGState(c); }
- (void)drawForPage:(PDFPage *)p active:(BOOL)a { [self drawForPage:p withBox:0 active:a]; }
@end

// ---------------- note ----------------
@implementation PDFAnnotation
- (id)initWithBounds:(NSRect)q { r = q; visibile = stampa = nostra = YES; altri = [NSMutableDictionary new]; return self; } - (id)init { return [self initWithBounds:NSZeroRect]; } - (id)initWithCoder:(NSCoder *)c { return [self init]; } - (void)encodeWithCoder:(NSCoder *)c { }
- (id)initWithBounds:(NSRect)q forType:(NSString *)t withProperties:(NSDictionary *)d { [self initWithBounds:q]; [self setType:t]; if (d) [altri addEntriesFromDictionary:d]; return self; }
- (id)osuArea:(PopplerRectangle)a pagina:(PDFPage *)p tipo:(NSString *)t { [self initWithBounds:NSMakeRect(p->scatola.origin.x + a.x1, p->scatola.origin.y + a.y1, a.x2 - a.x1, a.y2 - a.y1)]; pagina = p; tipo = [t copy]; nostra = NO; return self; }
- (id)copyWithZone:(NSZone *)z { PDFAnnotation *a = [[self class] alloc]; a = [a initWithBounds:r]; [a setType:tipo]; [a setContents:contenuto]; [a setColor:colore]; [a setBorder:bordo]; [a setAction:azione]; [a->altri addEntriesFromDictionary:altri]; return a; }
- (void)dealloc { [tipo release]; [contenuto release]; [autore release]; [nome release]; [colore release]; [bordo release]; [azione release]; [data release]; [altri release]; [super dealloc]; }
#define PRO(T_, g, S, v) - (T_)g { return v; } - (void)S:(T_)x { [x retain]; [v release]; v = x; }
PRO(NSString *, contents, setContents, contenuto) PRO(NSString *, userName, setUserName, autore) PRO(NSColor *, color, setColor, colore) PRO(PDFBorder *, border, setBorder, bordo) PRO(PDFAction *, action, setAction, azione) PRO(NSDate *, modificationDate, setModificationDate, data) PRO(NSString *, fieldName, setFieldName, nome)
- (NSString *)type { return tipo; } - (void)setType:(NSString *)t { if ([t hasPrefix:@"/"]) t = [t substringFromIndex:1]; if (t != tipo) { [tipo release]; tipo = [t copy]; } }
- (NSRect)bounds { return r; } - (void)setBounds:(NSRect)q { r = q; } - (PDFPage *)page { return pagina; } - (void)setPage:(PDFPage *)p { pagina = p; } - (BOOL)shouldDisplay { return visibile; } - (void)setShouldDisplay:(BOOL)b { visibile = b; } - (BOOL)shouldPrint { return stampa; } - (void)setShouldPrint:(BOOL)b { stampa = b; }
- (PDFAnnotation *)popup { return nil; } - (void)setPopup:(id)p { } - (BOOL)hasAppearanceStream { return NO; } - (void)removeAllAppearanceStreams { } - (PDFDestination *)destination { return [azione respondsToSelector:@selector(destination)] ? [(id)azione destination] : nil; } - (void)setDestination:(PDFDestination *)d { [self setAction:d ? [[[PDFActionGoTo alloc] initWithDestination:d] autorelease] : nil]; } - (NSURL *)URL { return [azione respondsToSelector:@selector(URL)] ? [(id)azione URL] : nil; }
- (id)valueForAnnotationKey:(NSString *)k { return [altri objectForKey:k]; } - (BOOL)setValue:(id)v forAnnotationKey:(NSString *)k { if (v) [altri setObject:v forKey:k]; else [altri removeObjectForKey:k]; return YES; } - (BOOL)setBoolean:(BOOL)b forAnnotationKey:(NSString *)k { return [self setValue:[NSNumber numberWithBool:b] forAnnotationKey:k]; } - (BOOL)setRect:(NSRect)q forAnnotationKey:(NSString *)k { return [self setValue:[NSValue valueWithRect:q] forAnnotationKey:k]; } - (void)removeValueForAnnotationKey:(NSString *)k { [altri removeObjectForKey:k]; } - (NSDictionary *)annotationKeyValues { return altri; }
- (NSArray *)quadrilateralPoints { return [altri objectForKey:@"/QuadPoints"]; } - (void)setQuadrilateralPoints:(NSArray *)a { [self setValue:a forAnnotationKey:@"/QuadPoints"]; } - (NSColor *)interiorColor { return [altri objectForKey:@"/IC"]; } - (void)setInteriorColor:(NSColor *)c { [self setValue:c forAnnotationKey:@"/IC"]; } - (NSFont *)font { NSFont *f = [altri objectForKey:@"font"]; return f ? f : [NSFont systemFontOfSize:12]; } - (void)setFont:(NSFont *)f { [self setValue:f forAnnotationKey:@"font"]; } - (NSColor *)fontColor { NSColor *f = [altri objectForKey:@"fontColor"]; return f ? f : [NSColor blackColor]; } - (void)setFontColor:(NSColor *)f { [self setValue:f forAnnotationKey:@"fontColor"]; } - (long)alignment { return [[altri objectForKey:@"/Q"] longValue]; } - (void)setAlignment:(long)a { [self setValue:[NSNumber numberWithLong:a] forAnnotationKey:@"/Q"]; }
- (NSPoint)startPoint { return [[altri objectForKey:@"inizio"] pointValue]; } - (void)setStartPoint:(NSPoint)p { [self setValue:[NSValue valueWithPoint:p] forAnnotationKey:@"inizio"]; } - (NSPoint)endPoint { return [[altri objectForKey:@"fine"] pointValue]; } - (void)setEndPoint:(NSPoint)p { [self setValue:[NSValue valueWithPoint:p] forAnnotationKey:@"fine"]; } - (long)startLineStyle { return [[altri objectForKey:@"si"] longValue]; } - (void)setStartLineStyle:(long)s { [self setValue:[NSNumber numberWithLong:s] forAnnotationKey:@"si"]; } - (long)endLineStyle { return [[altri objectForKey:@"sf"] longValue]; } - (void)setEndLineStyle:(long)s { [self setValue:[NSNumber numberWithLong:s] forAnnotationKey:@"sf"]; }
- (long)iconType { return [[altri objectForKey:@"icona"] longValue]; } - (void)setIconType:(long)i { [self setValue:[NSNumber numberWithLong:i] forAnnotationKey:@"icona"]; } - (long)markupType { return [tipo isEqual:@"StrikeOut"] ? 1 : [tipo isEqual:@"Underline"] ? 2 : 0; } - (void)setMarkupType:(long)m { [self setType:m == 1 ? @"StrikeOut" : m == 2 ? @"Underline" : @"Highlight"]; } - (NSArray *)paths { return [altri objectForKey:@"tratti"]; } - (void)addBezierPath:(NSBezierPath *)p { NSMutableArray *l = [altri objectForKey:@"tratti"]; if (!l) [altri setObject:l = [NSMutableArray array] forKey:@"tratti"]; [l addObject:p]; } - (void)removeBezierPath:(NSBezierPath *)p { [(NSMutableArray *)[altri objectForKey:@"tratti"] removeObject:p]; }
- (void)setHighlighted:(BOOL)b { } - (BOOL)isHighlighted { return NO; } - (NSString *)toolTip { return contenuto ? contenuto : [[self URL] absoluteString]; } - (long)widgetControlType { return 0; } - (NSString *)widgetStringValue { return nil; } - (NSString *)widgetFieldType { return nil; } - (BOOL)isReadOnly { return !nostra; } - (void)setReadOnly:(BOOL)b { }
- (void)drawWithBox:(long)b inContext:(id)c { // le note del file sono gia' nella pagina
    if (!nostra) return; NSColor *k = [(colore ? colore : [NSColor yellowColor]) colorUsingColorSpaceName:NSCalibratedRGBColorSpace]; F q[4] = { [k redComponent], [k greenComponent], [k blueComponent], [k alphaComponent] }, w = bordo ? [bordo lineWidth] : 1; CGContextSaveGState(c); CGContextSetRGBStrokeColor(c, q[0], q[1], q[2], q[3]); CGContextSetRGBFillColor(c, q[0], q[1], q[2], q[3]); CGContextSetLineWidth(c, w); NSRect m = NSInsetRect(r, w / 2, w / 2);
    if ([tipo isEqual:@"Highlight"]) { CGContextSetBlendMode(c, 1); CGContextFillRect(c, r); } else if ([tipo isEqual:@"Underline"] || [tipo isEqual:@"StrikeOut"]) CGContextFillRect(c, NSMakeRect(r.origin.x, [tipo isEqual:@"Underline"] ? r.origin.y : NSMidY(r), r.size.width, fmax(1, r.size.height / 14)));
    else if ([tipo isEqual:@"Square"]) CGContextStrokeRect(c, m); else if ([tipo isEqual:@"Circle"]) CGContextStrokeEllipseInRect(c, m); else if ([tipo isEqual:@"Line"]) { NSPoint a = [self startPoint], z = [self endPoint]; CGContextBeginPath(c); CGContextMoveToPoint(c, r.origin.x + a.x, r.origin.y + a.y); CGContextAddLineToPoint(c, r.origin.x + z.x, r.origin.y + z.y); CGContextStrokePath(c); }
    else if ([tipo isEqual:@"Text"]) { CGContextFillRect(c, NSMakeRect(r.origin.x, r.origin.y, 16, 16)); CGContextSetRGBStrokeColor(c, 0, 0, 0, .6); CGContextStrokeRect(c, NSMakeRect(r.origin.x + .5, r.origin.y + .5, 15, 15)); } else if ([tipo isEqual:@"FreeText"]) { if (colore) CGContextFillRect(c, r); [contenuto drawInRect:r withAttributes:[NSDictionary dictionaryWithObjectsAndKeys:[self font], NSFontAttributeName, [self fontColor], NSForegroundColorAttributeName, nil]]; }
    else if ([tipo isEqual:@"Ink"]) { [k set]; for (NSBezierPath *p in [self paths]) { NSBezierPath *x = [[p copy] autorelease]; NSAffineTransform *t = [NSAffineTransform transform]; [t translateXBy:r.origin.x yBy:r.origin.y]; [x transformUsingAffineTransform:t]; [x setLineWidth:w]; [x stroke]; } } CGContextRestoreGState(c);
}
- (void)drawWithBox:(long)b { [self drawWithBox:b inContext:(id)[[NSGraphicsContext currentContext] graphicsPort]]; }
@end
#define SOTTO(C, t) @interface C : PDFAnnotation @end @implementation C - (id)initWithBounds:(NSRect)q { [super initWithBounds:q]; tipo = [t copy]; return self; } @end
SOTTO(PDFAnnotationMarkup, @"Highlight") SOTTO(PDFAnnotationText, @"Text") SOTTO(PDFAnnotationFreeText, @"FreeText") SOTTO(PDFAnnotationLine, @"Line") SOTTO(PDFAnnotationSquare, @"Square") SOTTO(PDFAnnotationCircle, @"Circle") SOTTO(PDFAnnotationInk, @"Ink") SOTTO(PDFAnnotationLink, @"Link") SOTTO(PDFAnnotationStamp, @"Stamp") SOTTO(PDFAnnotationPopup, @"Popup") SOTTO(PDFAnnotationButtonWidget, @"Widget") SOTTO(PDFAnnotationChoiceWidget, @"Widget") SOTTO(PDFAnnotationTextWidget, @"Widget")

// ---------------- la vista ----------------
@interface NSObject (OSUVista)
- (F)scaleFactorForSizeToFit; - (NSRect)osuDove:(PDFPage *)p; - (NSRect)convertRect:(NSRect)r fromPage:(PDFPage *)g; - (void)goToPage:(PDFPage *)p; - (void)goToDestination:(PDFDestination *)d; - (PDFDestination *)currentDestination; - (void)osuDisegna:(NSRect)q;
@end
@interface OSUFoglio : NSView { @public PDFView *vista; } @end
@interface PDFView : NSView { @public PDFDocument *doc; NSScrollView *scorri; OSUFoglio *foglio; long modo, scatola, direzione; BOOL stacchi, libro, automatico, destra; F scala, minimo, massimo; NSColor *sfondo; PDFSelection *scelta; NSArray *evidenze; id delegato; PDFPage *ora; NSMutableArray *indietro, *avanti; NSEdgeInsets margini; PDFPage *da_pagina; NSPoint da_punto; long qualita; BOOL dispongo, storia; } @end

#define AVVISA(n) [[NSNotificationCenter defaultCenter] postNotificationName:n object:self]
@implementation OSUFoglio
- (BOOL)isFlipped { return NO; } - (BOOL)isOpaque { return YES; } - (void)drawRect:(NSRect)q { [(id)vista osuDisegna:q]; } - (NSView *)hitTest:(NSPoint)p { NSView *v = [super hitTest:p]; return v == self ? (NSView *)vista : v; }
- (void)resetCursorRects { } - (NSMenu *)menuForEvent:(NSEvent *)e { return [(NSView *)vista menuForEvent:e]; }
@end
@implementation PDFView
- (void)osuInizia { if (scorri) return; modo = 1; stacchi = YES; scala = 1; minimo = .1; massimo = 20; qualita = 3; scatola = 1; margini = (NSEdgeInsets){ 4, 4, 4, 4 }; indietro = [NSMutableArray new]; avanti = [NSMutableArray new]; sfondo = [[NSColor colorWithCalibratedWhite:.62 alpha:1] retain];
    scorri = [[NSScrollView alloc] initWithFrame:[self bounds]]; [scorri setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [scorri setHasVerticalScroller:YES]; [scorri setHasHorizontalScroller:YES]; [scorri setBorderType:NSNoBorder]; [scorri setAutohidesScrollers:YES]; [scorri setBackgroundColor:sfondo]; foglio = [[OSUFoglio alloc] initWithFrame:[self bounds]]; foglio->vista = self; [scorri setDocumentView:foglio]; [self addSubview:scorri];
    [[scorri contentView] setPostsBoundsChangedNotifications:YES]; [[NSNotificationCenter defaultCenter] addObserver:self selector:@selector(osuScorso:) name:NSViewBoundsDidChangeNotification object:[scorri contentView]]; }
- (id)initWithFrame:(NSRect)f { self = [super initWithFrame:f]; [self osuInizia]; return self; } - (id)initWithCoder:(NSCoder *)c { self = [super initWithCoder:c]; [self osuInizia]; return self; }
- (void)dealloc { [[NSNotificationCenter defaultCenter] removeObserver:self]; foglio->vista = nil; [foglio release]; [scorri release]; [doc release]; [sfondo release]; [scelta release]; [evidenze release]; [indietro release]; [avanti release]; [super dealloc]; }
- (NSView *)documentView { return foglio; } - (PDFDocument *)document { return doc; } - (id)delegate { return delegato; } - (void)setDelegate:(id)d { delegato = d; }
- (BOOL)osuDoppio { return modo >= 2; } - (BOOL)osuContinuo { return modo & 1; } - (NSSize)osuMisura:(PDFPage *)p { NSRect k = [p boundsForBox:scatola]; if ([p rotation] % 180) k = girato(k); return NSMakeSize(k.size.width * scala, k.size.height * scala); }
- (NSSize)rowSizeForPage:(PDFPage *)p { NSSize z = [self osuMisura:p]; return NSMakeSize(z.width + (stacchi ? 8 : 0), z.height + (stacchi ? 8 : 0)); }
// Dove sta ogni pagina nel foglio (origine in basso a sinistra).
- (NSRect)osuPosto:(unsigned long)i { return i < [[(id)foglio subviews] count] ? NSZeroRect : NSZeroRect; }
- (NSArray *)osuFila:(unsigned long)i { unsigned long n = [doc pageCount]; if (i >= n) return [NSArray array]; if (![self osuDoppio]) return [NSArray arrayWithObject:[doc pageAtIndex:i]]; unsigned long a = libro ? (i ? ((i - 1) & ~1ul) + 1 : 0) : i & ~1ul; NSMutableArray *r = [NSMutableArray arrayWithObject:[doc pageAtIndex:a]]; if (!(libro && !a) && a + 1 < n) [r addObject:[doc pageAtIndex:a + 1]]; return r; }
static char chiave_posto;
- (void)layoutDocumentView {
    if (dispongo || !foglio) return; dispongo = YES; NSSize vis = [scorri contentSize]; F m = stacchi ? 4 : 0; unsigned long n = [doc pageCount], qui = ora ? [doc indexForPage:ora] : 0; if (qui == NSNotFound) qui = 0; NSMutableArray *file = [NSMutableArray array]; F W = 0, H = 0;
    if (automatico && n) { F s = [self scaleFactorForSizeToFit]; if (s > 0) scala = s; }
    if ([self osuContinuo]) for (unsigned long i = 0; i < n;) { NSArray *f = [self osuFila:i]; [file addObject:f]; i = [doc indexForPage:[f lastObject]] + 1; } else if (n) [file addObject:[self osuFila:qui]];
    for (NSArray *f in file) { F w = 0, h = 0; for (PDFPage *p in f) { NSSize z = [self osuMisura:p]; w += z.width + 2 * m; h = fmax(h, z.height); } W = fmax(W, w); H += h + 2 * m; }
    NSSize tot = NSMakeSize(fmax(ceil(W), vis.width), fmax(ceil(H), vis.height)); [foglio setFrameSize:tot]; F y = H < vis.height ? (vis.height + H) / 2 : tot.height; NSMapTable *t = [NSMapTable strongToStrongObjectsMapTable];
    for (NSArray *f in file) { F w = 0, h = 0; for (PDFPage *p in f) { NSSize z = [self osuMisura:p]; w += z.width + 2 * m; h = fmax(h, z.height); } F x = floor((tot.width - w) / 2); y -= h + 2 * m; for (PDFPage *p in f) { NSSize z = [self osuMisura:p]; [t setObject:[NSValue valueWithRect:NSMakeRect(x + m, floor(y + m + (h - z.height) / 2), z.width, z.height)] forKey:p]; x += z.width + 2 * m; } }
    extern void cocoa_associa(id, const void *, id); cocoa_associa(self, &chiave_posto, t); dispongo = NO; [foglio setNeedsDisplay:YES];
}
- (NSRect)osuDove:(PDFPage *)p { extern id cocoa_associato(id, const void *); NSValue *v = p ? [cocoa_associato(self, &chiave_posto) objectForKey:p] : nil; return v ? [v rectValue] : NSZeroRect; }
- (F)scaleFactorForSizeToFit { PDFPage *p = ora ? ora : [doc pageAtIndex:0]; if (!p) return 1; NSRect k = [p boundsForBox:scatola]; if ([p rotation] % 180) k = girato(k); NSSize v = [self bounds].size; F m = stacchi ? 8 : 0, w = k.size.width * ([self osuDoppio] ? 2 : 1); F a = (v.width - 16 - m * ([self osuDoppio] ? 2 : 1)) / w, b = (v.height - m) / k.size.height; return fmax(.05, [self osuContinuo] ? a : fmin(a, b)); }
- (void)setDocument:(PDFDocument *)d { if (d == doc) return; [d retain]; [doc release]; doc = d; [scelta release]; scelta = nil; [indietro removeAllObjects]; [avanti removeAllObjects]; ora = [d pageAtIndex:0]; [self layoutDocumentView]; AVVISA(PDFViewDocumentChangedNotification); if (ora) [self goToPage:ora]; }
- (void)setFrameSize:(NSSize)z { PDFPage *p = ora; [super setFrameSize:z]; [self layoutDocumentView]; if (p && automatico) [self goToPage:p]; }
#define DISP(T_, g, S, v) - (T_)g { return v; } - (void)S:(T_)x { if (v == x) return; PDFPage *p = ora; v = x; [self layoutDocumentView]; if (p) [self goToPage:p];
DISP(long, displayMode, setDisplayMode, modo) AVVISA(PDFViewDisplayModeChangedNotification); } DISP(long, displayBox, setDisplayBox, scatola) AVVISA(PDFViewDisplayBoxChangedNotification); } DISP(long, displayDirection, setDisplayDirection, direzione) } DISP(BOOL, displaysPageBreaks, setDisplaysPageBreaks, stacchi) } DISP(BOOL, displaysAsBook, setDisplaysAsBook, libro) } DISP(BOOL, displaysRTL, setDisplaysRTL, destra) } DISP(BOOL, autoScales, setAutoScales, automatico) }
- (NSEdgeInsets)pageBreakMargins { return margini; } - (void)setPageBreakMargins:(NSEdgeInsets)m { margini = m; } - (long)interpolationQuality { return qualita; } - (void)setInterpolationQuality:(long)q { qualita = q; } - (BOOL)shouldAntiAlias { return YES; } - (void)setShouldAntiAlias:(BOOL)b { } - (F)greekingThreshold { return 0; } - (void)setGreekingThreshold:(F)f { }
- (NSColor *)backgroundColor { return sfondo; } - (void)setBackgroundColor:(NSColor *)c { [c retain]; [sfondo release]; sfondo = c; if (c) [scorri setBackgroundColor:c]; [foglio setNeedsDisplay:YES]; } - (BOOL)pageShadowsEnabled { return YES; } - (void)setPageShadowsEnabled:(BOOL)b { } - (BOOL)allowsDragging { return NO; } - (void)setAllowsDragging:(BOOL)b { } - (BOOL)acceptsDraggedFiles { return NO; } - (void)setAcceptsDraggedFiles:(BOOL)b { } - (BOOL)enableDataDetectors { return NO; } - (void)setEnableDataDetectors:(BOOL)b { } - (BOOL)isInMarkupMode { return NO; } - (void)setInMarkupMode:(BOOL)b { }
- (F)scaleFactor { return scala; } - (F)minScaleFactor { return minimo; } - (void)setMinScaleFactor:(F)f { minimo = f; } - (F)maxScaleFactor { return massimo; } - (void)setMaxScaleFactor:(F)f { massimo = f; }
- (void)setScaleFactor:(F)f { f = fmin(massimo, fmax(minimo, f)); automatico = NO; if (fabs(f - scala) < 1e-9 || !(f > 0)) return; PDFDestination *d = [[self currentDestination] retain]; scala = f; [self layoutDocumentView]; storia = YES; if (d) [self goToDestination:d]; storia = NO; [d release]; AVVISA(PDFViewScaleChangedNotification); }
- (void)zoomIn:(id)s { [self setScaleFactor:scala * 1.2]; } - (void)zoomOut:(id)s { [self setScaleFactor:scala / 1.2]; } - (BOOL)canZoomIn { return scala < massimo; } - (BOOL)canZoomOut { return scala > minimo; }
- (PDFPage *)currentPage { return ora; }
- (NSArray *)visiblePages { NSRect v = [foglio visibleRect]; NSMutableArray *r = [NSMutableArray array]; for (unsigned long i = 0; i < [doc pageCount]; i++) { PDFPage *p = [doc pageAtIndex:i]; if (NSIntersectsRect(v, [self osuDove:p])) [r addObject:p]; } return r; }
- (void)osuPagina:(PDFPage *)p { if (p && p != ora) { ora = p; AVVISA(PDFViewPageChangedNotification); } }
- (void)osuScorso:(id)n { if (dispongo || ![self osuContinuo] || !doc) return; NSRect v = [foglio visibleRect]; PDFPage *m = nil; F a = 0; for (PDFPage *p in [self visiblePages]) { NSRect q = NSIntersectionRect(v, [self osuDove:p]); F k = q.size.width * q.size.height; if (k > a * 1.01) { a = k; m = p; } } [self osuPagina:m]; AVVISA(PDFViewVisiblePagesChangedNotification); }
- (void)osuVai:(PDFPage *)p punto:(NSPoint)q { // il punto della pagina va in alto a sinistra
    if (!p) return; if (!storia && ora) { [indietro addObject:[self currentDestination]]; if ([indietro count] > 50) [indietro removeObjectAtIndex:0]; [avanti removeAllObjects]; AVVISA(PDFViewChangedHistoryNotification); }
    if (![self osuContinuo] && ![[self osuFila:[doc indexForPage:ora]] containsObject:p]) { [self osuPagina:p]; [self layoutDocumentView]; } NSRect d = [self osuDove:p]; NSSize v = [[scorri contentView] bounds].size; NSPoint o = [[scorri contentView] bounds].origin; NSRect k = [p boundsForBox:scatola]; F y = q.y == kPDFDestinationUnspecifiedValue ? NSMaxY(d) + 4 : [p rotation] ? NSMaxY(d) : d.origin.y + (q.y - k.origin.y) * scala; if (q.y >= NSMaxY(k)) y = NSMaxY(d) + (stacchi ? 4 : 0);
    if (q.x != kPDFDestinationUnspecifiedValue && ![p rotation]) o.x = q.x <= k.origin.x ? d.origin.x - 4 : d.origin.x + (q.x - k.origin.x) * scala; NSSize f = [foglio frame].size; o.x = fmax(0, fmin(o.x, f.width - v.width)); o.y = fmax(0, fmin(y - v.height, f.height - v.height)); [[scorri contentView] scrollToPoint:o]; [scorri reflectScrolledClipView:[scorri contentView]]; [self osuPagina:p]; }
- (void)goToPage:(PDFPage *)p { [self osuVai:p punto:NSMakePoint(kPDFDestinationUnspecifiedValue, kPDFDestinationUnspecifiedValue)]; } - (void)goToDestination:(PDFDestination *)d { if (d) [self osuVai:[d page] punto:[d point]]; } - (void)goToRect:(NSRect)r onPage:(PDFPage *)p { if (![self osuContinuo]) [self goToPage:p]; [foglio scrollRectToVisible:NSInsetRect([self convertRect:[self convertRect:r fromPage:p] toView:foglio], -20, -20)]; [self osuPagina:p]; } - (void)goToSelection:(PDFSelection *)s { PDFPage *p = [[s pages] count] ? [[s pages] objectAtIndex:0] : nil; if (p) [self goToRect:[s boundsForPage:p] onPage:p]; } - (void)scrollSelectionToVisible:(id)s { [self goToSelection:scelta]; }
- (PDFDestination *)currentDestination { if (!ora) return nil; NSRect v = [foglio visibleRect], d = [self osuDove:ora], k = [ora boundsForBox:scatola]; return [[[PDFDestination alloc] initWithPage:ora atPoint:NSMakePoint(k.origin.x + (v.origin.x - d.origin.x) / scala, k.origin.y + (NSMaxY(v) - d.origin.y) / scala)] autorelease]; }
- (long)osuVicina:(int)d { if (!ora) return -1; long i = [doc indexForPage:ora]; if ([self osuDoppio]) { NSArray *f = [self osuFila:i]; i = d > 0 ? [doc indexForPage:[f lastObject]] + 1 : (long)[doc indexForPage:[f objectAtIndex:0]] - 1; if (d < 0 && i > 0) i = [doc indexForPage:[[self osuFila:i] objectAtIndex:0]]; } else i += d; return i >= 0 && i < (long)[doc pageCount] ? i : -1; }
- (BOOL)canGoToNextPage { return [self osuVicina:1] >= 0; } - (BOOL)canGoToPreviousPage { return [self osuVicina:-1] >= 0; } - (BOOL)canGoToFirstPage { return [self canGoToPreviousPage]; } - (BOOL)canGoToLastPage { return [self canGoToNextPage]; } - (void)goToNextPage:(id)s { long i = [self osuVicina:1]; if (i >= 0) [self goToPage:[doc pageAtIndex:i]]; } - (void)goToPreviousPage:(id)s { long i = [self osuVicina:-1]; if (i >= 0) [self goToPage:[doc pageAtIndex:i]]; } - (void)goToFirstPage:(id)s { [self goToPage:[doc pageAtIndex:0]]; } - (void)goToLastPage:(id)s { if ([doc pageCount]) [self goToPage:[doc pageAtIndex:[doc pageCount] - 1]]; }
- (void)osuStoria:(NSMutableArray *)da verso:(NSMutableArray *)a { if (![da count]) return; PDFDestination *d = [[[da lastObject] retain] autorelease]; [da removeLastObject]; if (ora) [a addObject:[self currentDestination]]; storia = YES; [self goToDestination:d]; storia = NO; AVVISA(PDFViewChangedHistoryNotification); } - (BOOL)canGoBack { return [indietro count] > 0; } - (BOOL)canGoForward { return [avanti count] > 0; } - (void)goBack:(id)s { [self osuStoria:indietro verso:avanti]; } - (void)goForward:(id)s { [self osuStoria:avanti verso:indietro]; }
// Coordinate: della vista <-> della pagina.
- (NSPoint)convertPoint:(NSPoint)p toPage:(PDFPage *)g { NSRect d = [self osuDove:g]; Affine m = [g transformForBox:scatola]; NSPoint q = [self convertPoint:p toView:foglio]; F x = (q.x - d.origin.x) / scala - m.tx, y = (q.y - d.origin.y) / scala - m.ty; return NSMakePoint(x * m.a + y * m.b, x * m.c + y * m.d); }
- (NSPoint)convertPoint:(NSPoint)p fromPage:(PDFPage *)g { NSRect d = [self osuDove:g]; Affine m = [g transformForBox:scatola]; return [self convertPoint:NSMakePoint(d.origin.x + (p.x * m.a + p.y * m.c + m.tx) * scala, d.origin.y + (p.x * m.b + p.y * m.d + m.ty) * scala) fromView:foglio]; }
static NSRect fra(NSPoint a, NSPoint b) { return NSMakeRect(fmin(a.x, b.x), fmin(a.y, b.y), fabs(a.x - b.x), fabs(a.y - b.y)); }
- (NSRect)convertRect:(NSRect)r toPage:(PDFPage *)g { return fra([self convertPoint:r.origin toPage:g], [self convertPoint:NSMakePoint(NSMaxX(r), NSMaxY(r)) toPage:g]); } - (NSRect)convertRect:(NSRect)r fromPage:(PDFPage *)g { return fra([self convertPoint:r.origin fromPage:g], [self convertPoint:NSMakePoint(NSMaxX(r), NSMaxY(r)) fromPage:g]); }
- (PDFPage *)pageForPoint:(NSPoint)p nearest:(BOOL)v { NSPoint q = [self convertPoint:p toView:foglio]; PDFPage *m = nil; F d = INFINITY; for (unsigned long i = 0; i < [doc pageCount]; i++) { PDFPage *g = [doc pageAtIndex:i]; NSRect r = [self osuDove:g]; if (r.size.width <= 0) continue; if (NSPointInRect(q, r)) return g; F x = q.x < NSMinX(r) ? NSMinX(r) - q.x : q.x > NSMaxX(r) ? q.x - NSMaxX(r) : 0, y = q.y < NSMinY(r) ? NSMinY(r) - q.y : q.y > NSMaxY(r) ? q.y - NSMaxY(r) : 0, e = x * x + y * y; if (e < d) { d = e; m = g; } } return v ? m : nil; }
- (long)areaOfInterestForPoint:(NSPoint)p { PDFPage *g = [self pageForPoint:p nearest:NO]; if (!g) return 0; NSPoint q = [self convertPoint:p toPage:g]; PDFAnnotation *a = [g annotationAtPoint:q]; long r = 1; if ([g characterIndexAtPoint:q] >= 0) r |= 2; if (a) r |= [[a type] isEqual:@"Link"] ? 8 : 4; return r; } - (long)areaOfInterestForMouse:(NSEvent *)e { return [self areaOfInterestForPoint:[self convertPoint:[e locationInWindow] fromView:nil]]; } - (void)setCursorForAreaOfInterest:(long)a { [a & 8 ? [NSCursor pointingHandCursor] : a & 2 ? [NSCursor IBeamCursor] : [NSCursor arrowCursor] set]; }
- (PDFSelection *)currentSelection { return scelta; } - (void)setCurrentSelection:(PDFSelection *)s { [s retain]; [scelta release]; scelta = s; [foglio setNeedsDisplay:YES]; AVVISA(PDFViewSelectionChangedNotification); } - (void)setCurrentSelection:(PDFSelection *)s animate:(BOOL)b { [self setCurrentSelection:s]; } - (void)clearSelection { [self setCurrentSelection:nil]; } - (void)selectAll:(id)s { [self setCurrentSelection:[doc selectionForEntireDocument]]; } - (NSArray *)highlightedSelections { return evidenze; } - (void)setHighlightedSelections:(NSArray *)a { [a retain]; [evidenze release]; evidenze = a; [foglio setNeedsDisplay:YES]; }
- (void)copy:(id)s { if (![[scelta string] length] || ![doc allowsCopying]) return; NSPasteboard *b = [NSPasteboard generalPasteboard]; [b declareTypes:[NSArray arrayWithObject:NSStringPboardType] owner:nil]; [b setString:[scelta string] forType:NSStringPboardType]; }
- (void)annotationsChangedOnPage:(PDFPage *)p { [foglio setNeedsDisplayInRect:[self osuDove:p]]; } - (void)takePasswordFrom:(id)s { [doc unlockWithPassword:[s stringValue]]; [self layoutDocumentView]; }
- (void)performAction:(PDFAction *)a { if ([a isKindOfClass:[PDFActionGoTo class]]) [self goToDestination:[(PDFActionGoTo *)a destination]]; else if ([a isKindOfClass:[PDFActionURL class]]) { if ([delegato respondsToSelector:@selector(PDFViewWillClickOnLink:withURL:)]) [delegato PDFViewWillClickOnLink:self withURL:[(PDFActionURL *)a URL]]; else [[NSWorkspace sharedWorkspace] openURL:[(PDFActionURL *)a URL]]; } }
- (void)drawPage:(PDFPage *)p toContext:(id)c { [p drawWithBox:scatola toContext:c]; } - (void)drawPage:(PDFPage *)p { [self drawPage:p toContext:(id)[[NSGraphicsContext currentContext] graphicsPort]]; }
- (void)drawPagePost:(PDFPage *)p toContext:(id)c { for (PDFSelection *s in evidenze) [s drawForPage:p withBox:scatola active:YES]; if ([scelta numberOfTextRangesOnPage:p]) [scelta drawForPage:p withBox:scatola active:YES]; } - (void)drawPagePost:(PDFPage *)p { [self drawPagePost:p toContext:(id)[[NSGraphicsContext currentContext] graphicsPort]]; }
- (void)osuDisegna:(NSRect)q { [sfondo ? sfondo : [NSColor grayColor] set]; NSRectFill(q); id c = (id)[[NSGraphicsContext currentContext] graphicsPort]; for (unsigned long i = 0; i < [doc pageCount]; i++) { PDFPage *p = [doc pageAtIndex:i]; NSRect d = [self osuDove:p]; if (d.size.width <= 0 || !NSIntersectsRect(NSInsetRect(d, -4, -4), q)) continue; if (stacchi) { CGContextSetRGBFillColor(c, 0, 0, 0, .25); CGContextFillRect(c, NSOffsetRect(d, 1, -2)); } CGContextSetRGBFillColor(c, 1, 1, 1, 1); CGContextFillRect(c, d); CGContextSaveGState(c); CGContextTranslateCTM(c, d.origin.x, d.origin.y); CGContextScaleCTM(c, scala, scala); CGContextSaveGState(c); [self drawPage:p toContext:c]; CGContextRestoreGState(c); [self drawPagePost:p toContext:c]; CGContextRestoreGState(c); } }
- (BOOL)acceptsFirstResponder { return YES; } - (BOOL)isFlipped { return NO; }
- (void)scrollWheel:(NSEvent *)e { if ([e modifierFlags] & NSCommandKeyMask) { if ([e deltaY] > 0) [self zoomIn:nil]; else if ([e deltaY] < 0) [self zoomOut:nil]; } else if (![self osuContinuo] && [foglio frame].size.height <= [scorri contentSize].height + 1) { if ([e deltaY] < 0) [self goToNextPage:nil]; else if ([e deltaY] > 0) [self goToPreviousPage:nil]; } else [scorri scrollWheel:e]; }
- (void)osuScorri:(F)d { NSPoint o = [[scorri contentView] bounds].origin; F h = [scorri contentSize].height, m = fmax(0, [foglio frame].size.height - h), y = fmax(0, fmin(m, o.y - d)); if (y == o.y) { if (![self osuContinuo]) { if (d > 0) [self goToNextPage:nil]; else [self goToPreviousPage:nil]; } return; } o.y = y; [[scorri contentView] scrollToPoint:o]; [scorri reflectScrolledClipView:[scorri contentView]]; }
- (void)keyDown:(NSEvent *)e { unichar k = [[e characters] length] ? [[e characters] characterAtIndex:0] : 0; F h = [scorri contentSize].height; switch (k) { case NSPageDownFunctionKey: [self osuScorri:h * .9]; break; case ' ': [self osuScorri:[e modifierFlags] & NSShiftKeyMask ? -h * .9 : h * .9]; break; case NSPageUpFunctionKey: [self osuScorri:-h * .9]; break; case NSDownArrowFunctionKey: [self osuScorri:40]; break; case NSUpArrowFunctionKey: [self osuScorri:-40]; break; case NSRightArrowFunctionKey: [self goToNextPage:nil]; break; case NSLeftArrowFunctionKey: [self goToPreviousPage:nil]; break; case NSHomeFunctionKey: [self goToFirstPage:nil]; break; case NSEndFunctionKey: [self goToLastPage:nil]; break; default: [super keyDown:e]; } }
- (void)mouseDown:(NSEvent *)e { NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; PDFPage *g = [self pageForPoint:p nearest:YES]; if (!g) return; NSPoint q = [self convertPoint:p toPage:g]; PDFAnnotation *a = [g annotationAtPoint:q]; if ([[a type] isEqual:@"Link"] && [a action]) { [self performAction:[a action]]; return; } if ([e clickCount] == 2) { [self setCurrentSelection:[g selectionForWordAtPoint:q]]; return; } if ([e clickCount] >= 3) { [self setCurrentSelection:[g selectionForLineAtPoint:q]]; return; } da_pagina = g; da_punto = q; if (scelta) [self clearSelection]; }
- (void)mouseDragged:(NSEvent *)e { if (!da_pagina) return; [foglio autoscroll:e]; NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; PDFPage *g = [self pageForPoint:p nearest:YES]; if (g) [self setCurrentSelection:[doc selectionFromPage:da_pagina atPoint:da_punto toPage:g atPoint:[self convertPoint:p toPage:g]]]; } - (void)mouseUp:(NSEvent *)e { da_pagina = nil; }
- (void)printWithInfo:(NSPrintInfo *)i autoRotate:(BOOL)b { [[NSPrintOperation printOperationWithView:foglio printInfo:i] runOperation]; } - (void)printWithInfo:(NSPrintInfo *)i autoRotate:(BOOL)b pageScaling:(long)s { [self printWithInfo:i autoRotate:b]; } - (void)print:(id)s { [self printWithInfo:[NSPrintInfo sharedPrintInfo] autoRotate:YES]; }
@end

@interface PDFThumbnailView : NSView { PDFView *v; } @end
@implementation PDFThumbnailView
- (PDFView *)PDFView { return v; } - (void)setPDFView:(PDFView *)x { v = x; } - (void)setThumbnailSize:(NSSize)z { } - (NSSize)thumbnailSize { return NSMakeSize(64, 80); }
@end

// ---------------- CoreGraphics: scrivere e leggere PDF ----------------
// Di un documento si danno pagine e misure; i dizionari interni non si leggono.
extern id cocoa_contesto_cairo(cairo_surface_t *s, F w, F h); extern cairo_t *cocoa_cairo_di(id c);
static char chiave_pdf;
extern id cocoa_associato(id, const void *); extern void cocoa_associa(id, const void *, id);
PUB id CGDataConsumerCreateWithCFData(NSMutableData *d) { extern id cocoa_destino(id); return cocoa_destino(d); }
PUB id CGPDFContextCreate(id dove, const NSRect *m, NSDictionary *i) {
    extern id cocoa_dove(id); id d = cocoa_dove(dove); cairo_surface_t *(*nuova)(cairo_write_func_t, void *, double, double) = dlsym(RTLD_DEFAULT, "cairo_pdf_surface_create_for_stream"); if (!nuova || !d) return nil; NSMutableData *b = [d isKindOfClass:[NSMutableData class]] ? d : [NSMutableData data];
    NSSize z = m ? m->size : NSMakeSize(612, 792); id c = cocoa_contesto_cairo(nuova(cocoa_scrivi_dati, b, z.width, z.height), z.width, z.height); cocoa_associa(c, &chiave_pdf, [NSArray arrayWithObjects:b, d, nil]); return c;
}
PUB id CGPDFContextCreateWithURL(NSURL *u, const NSRect *m, NSDictionary *i) { extern id cocoa_destino(id); id d = cocoa_destino(u), c = CGPDFContextCreate(d, m, i); [d release]; return c; }
PUB void CGPDFContextBeginPage(id c, NSDictionary *i) { } PUB void CGPDFContextEndPage(id c) { cairo_t *q = c ? cocoa_cairo_di(c) : NULL; if (q) cairo_show_page(q); }
PUB void CGPDFContextClose(id c) { cairo_t *q = c ? cocoa_cairo_di(c) : NULL; if (!q) return; cairo_surface_t *s = cairo_get_target(q); cairo_surface_finish(s); NSArray *a = cocoa_associato(c, &chiave_pdf); if ([a count] == 2 && [[a objectAtIndex:1] isKindOfClass:[NSURL class]]) [[a objectAtIndex:0] writeToURL:[a objectAtIndex:1] atomically:YES]; }
PUB id CGPDFDocumentCreateWithProvider(id p) { extern NSData *CGDataProviderCopyData(id); NSData *d = p ? CGDataProviderCopyData(p) : nil; PDFDocument *r = [[PDFDocument alloc] initWithData:d]; [d release]; return r; }
PUB id CGPDFDocumentCreateWithURL(NSURL *u) { return [[PDFDocument alloc] initWithURL:u]; } PUB id CGPDFDocumentRetain(id d) { return [d retain]; } PUB void CGPDFDocumentRelease(id d) { [d release]; } PUB unsigned long CGPDFDocumentGetNumberOfPages(PDFDocument *d) { return [d pageCount]; } PUB id CGPDFDocumentGetPage(PDFDocument *d, unsigned long i) { return i ? [d pageAtIndex:i - 1] : nil; }
PUB bool CGPDFDocumentIsEncrypted(PDFDocument *d) { return [d isEncrypted]; } PUB bool CGPDFDocumentIsUnlocked(PDFDocument *d) { return ![d isLocked]; } PUB bool CGPDFDocumentUnlockWithPassword(PDFDocument *d, const char *p) { return [d unlockWithPassword:T(p)]; } PUB void CGPDFDocumentGetVersion(PDFDocument *d, int *a, int *b) { *a = [d majorVersion]; *b = [d minorVersion]; } PUB void *CGPDFDocumentGetCatalog(id d) { return NULL; } PUB void *CGPDFDocumentGetInfo(id d) { return NULL; } PUB void *CGPDFDocumentGetID(id d) { return NULL; }
PUB id CGPDFPageRetain(id p) { return [p retain]; } PUB void CGPDFPageRelease(id p) { [p release]; } PUB NSRect CGPDFPageGetBoxRect(PDFPage *p, int b) { return p ? [p boundsForBox:b] : NSZeroRect; } PUB int CGPDFPageGetRotationAngle(PDFPage *p) { return [p rotation]; } PUB unsigned long CGPDFPageGetPageNumber(PDFPage *p) { return [[p document] indexForPage:p] + 1; } PUB void *CGPDFPageGetDictionary(id p) { return NULL; }
PUB Affine CGPDFPageGetDrawingTransform(PDFPage *p, int b, NSRect r, int g, bool t) { NSRect k = [p boundsForBox:b]; F s = fmin(1, fmin(r.size.width / k.size.width, r.size.height / k.size.height)); return (Affine){ s, 0, 0, s, r.origin.x + (r.size.width - k.size.width * s) / 2 - k.origin.x * s, r.origin.y + (r.size.height - k.size.height * s) / 2 - k.origin.y * s }; }
PUB void CGContextDrawPDFPage(id c, PDFPage *p) { NSRect k = [p boundsForBox:0]; if (!p) return; CGContextSaveGState(c); CGContextTranslateCTM(c, k.origin.x, k.origin.y); [p drawWithBox:0 toContext:c]; CGContextRestoreGState(c); }
#define NIENTE(n) PUB bool n(void *a, ...) { return false; }
#define ZERO(n) PUB void *n(void *a, ...) { return NULL; }
NIENTE(CGPDFArrayGetArray) NIENTE(CGPDFArrayGetDictionary) NIENTE(CGPDFArrayGetInteger) NIENTE(CGPDFArrayGetName) NIENTE(CGPDFArrayGetNumber) NIENTE(CGPDFArrayGetString) NIENTE(CGPDFDictionaryGetArray) NIENTE(CGPDFDictionaryGetBoolean) NIENTE(CGPDFDictionaryGetDictionary) NIENTE(CGPDFDictionaryGetInteger) NIENTE(CGPDFDictionaryGetName) NIENTE(CGPDFDictionaryGetNumber) NIENTE(CGPDFDictionaryGetString) NIENTE(CGPDFDictionaryGetStream) NIENTE(CGPDFDictionaryGetObject)
ZERO(CGPDFArrayGetCount) ZERO(CGPDFDictionaryGetCount) ZERO(CGPDFStringCopyDate) ZERO(CGPDFStringCopyTextString) ZERO(CGPDFStringGetBytePtr) ZERO(CGPDFStringGetLength) ZERO(CGPSConverterCreate) NIENTE(CGPSConverterConvert) NIENTE(CGPSConverterAbort)

// Le immagini in formato PDF, che i programmi del Mac usano per icone e pulsanti.
@interface OSUImmaginePDF : NSImageRep { PDFDocument *d; } @end
@implementation OSUImmaginePDF
+ (BOOL)canInitWithData:(NSData *)x { return [x length] > 5 && !memcmp([x bytes], "%PDF", 4); } + (NSArray *)imageUnfilteredFileTypes { return [NSArray arrayWithObject:@"pdf"]; } + (NSArray *)imageUnfilteredPasteboardTypes { return [NSArray arrayWithObject:NSPDFPboardType]; }
+ (id)imageRepWithData:(NSData *)x { return [[[self alloc] initWithData:x] autorelease]; } + (NSArray *)imageRepsWithData:(NSData *)x { id r = [self imageRepWithData:x]; return r ? [NSArray arrayWithObject:r] : [NSArray array]; }
- (id)initWithData:(NSData *)x { self = [super init]; d = [[PDFDocument alloc] initWithData:x]; PDFPage *p = [d pageAtIndex:0]; if (!p) { [self release]; return nil; } NSSize z = p->scatola.size; [self setSize:z]; [self setPixelsWide:z.width]; [self setPixelsHigh:z.height]; [self setAlpha:YES]; [self setBitsPerSample:8]; [self setColorSpaceName:NSDeviceRGBColorSpace]; return self; }
- (id)copyWithZone:(NSZone *)z { OSUImmaginePDF *r = [super copyWithZone:z]; r->d = [d retain]; return r; } - (void)dealloc { [d release]; [super dealloc]; }
- (BOOL)draw { // senza il foglio bianco sotto
    id c = (id)[[NSGraphicsContext currentContext] graphicsPort]; PDFPage *p = [d pageAtIndex:0]; if (!c || !p->pp) return NO; F k = fmin(8, fmax(1, cocoa_scala(c))); NSSize z = p->scatola.size; cairo_surface_t *s = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, fmax(1, ceil(z.width * k)), fmax(1, ceil(z.height * k))); cairo_t *cr = cairo_create(s); cairo_scale(cr, cairo_image_surface_get_width(s) / z.width, cairo_image_surface_get_height(s) / z.height); P(poppler_page_render)(p->pp, cr); cairo_destroy(cr); cairo_surface_flush(s); cocoa_superficie(c, NSMakeRect(0, 0, z.width, z.height), s); cairo_surface_destroy(s); return YES; }
@end
void cocoa_pdf(void) { [NSImageRep registerImageRepClass:[OSUImmaginePDF class]]; }
