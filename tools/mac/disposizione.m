// Auto Layout: le regole ("questo bordo sta a 8 punti da quello") diventano posizioni.
// Il motore di GNUstep non si accorge dei cambiamenti e non legge le regole delle finestre archiviate: qui c'e' il nostro.
// Ogni vista con translatesAutoresizingMaskIntoConstraints = NO ha quattro incognite (sinistra, alto, larghezza, altezza);
// le altre sono numeri. Le regole entrano in ordine di priorita': chi contraddice le precedenti resta fuori.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include <math.h>
#include <stdlib.h>

@interface NSObject (OSUDisposizione)
- (void)_layoutViewAndSubViews;
- (void)_setNeedsUpdateConstraints:(BOOL)b;
@end

static NSMutableArray *attive, *attesa;     // regole attive, e quelle lette da un archivio e non ancora attive
static NSHashTable *legate;                 // le viste nominate da una regola
static BOOL sporco, dentro, prenotato;

// class_replaceMethod di questa libreria, se il metodo e' ereditato, lo cambia anche a chi lo presta: prima si prova ad aggiungerlo.
#define SOST(C, S, F, V) do { Method m_ = class_getInstanceMethod(C, S); void *v_ = m_ ? (void *)method_getImplementation(m_) : 0; const char *t_ = m_ ? method_getTypeEncoding(m_) : "@@:"; if (!class_addMethod(C, S, (IMP)(F), t_)) class_replaceMethod(C, S, (IMP)(F), t_); V = v_; } while (0)

static void passa(void);
@interface OSUDisposizione : NSObject @end
@implementation OSUDisposizione
+ (void)passa { prenotato = NO; passa(); }
@end
static void segna(void) {
    sporco = YES; if (prenotato || dentro) return; prenotato = YES;
    [[NSRunLoop mainRunLoop] performSelector:@selector(passa) target:[OSUDisposizione class] argument:nil order:0 modes:[NSArray arrayWithObjects:NSDefaultRunLoopMode, NSModalPanelRunLoopMode, NSEventTrackingRunLoopMode, nil]];
}
static NSView *vista(id o) { return !o ? nil : [o isKindOfClass:[NSView class]] ? o : [o respondsToSelector:@selector(owningView)] ? [o owningView] : nil; }

// ---- le regole attive ----
static void attiva(NSLayoutConstraint *c) {
    if (!c || ![c firstItem] || [attive indexOfObjectIdenticalTo:c] != NSNotFound) return;
    [attive addObject:c]; [legate addObject:[c firstItem]]; if ([c secondItem]) [legate addObject:[c secondItem]]; segna();
}
static void togli(NSLayoutConstraint *c) { NSUInteger i = [attive indexOfObjectIdenticalTo:c]; if (i != NSNotFound) { [attive removeObjectAtIndex:i]; segna(); } [attesa removeObjectIdenticalTo:c]; }
static void c_attiva(id s, SEL c, NSLayoutConstraint *v) { attiva(v); }
static void c_togli(id s, SEL c, NSLayoutConstraint *v) { togli(v); }
static BOOL c_attivo(id s, SEL c) { return [attive indexOfObjectIdenticalTo:s] != NSNotFound || [attesa indexOfObjectIdenticalTo:s] != NSNotFound; }
static void (*costante_vera)(id, SEL, CGFloat); static void c_costante(NSLayoutConstraint *s, SEL c, CGFloat v) { if ([s constant] != v) { costante_vera(s, c, v); segna(); } }
static void (*priorita_vera)(id, SEL, NSLayoutPriority); static void c_priorita(NSLayoutConstraint *s, SEL c, NSLayoutPriority v) { if ([s priority] != v) { priorita_vera(s, c, v); segna(); } }
static id (*leggi_vera)(id, SEL, NSCoder *);
static id c_leggi(id s, SEL c, NSCoder *k) { s = leggi_vera(s, c, k);
    if (s && [k allowsKeyedCoding]) {
        if ([k containsValueForKey:@"NSSymbolicConstant"] && ![k containsValueForKey:@"NSConstant"]) {   // lo spazio di norma: 8 fra vicini, 20 dal bordo di chi contiene
            id a = [s firstItem], b = [s secondItem]; BOOL dentro_ = [a isKindOfClass:[NSView class]] && [b isKindOfClass:[NSView class]] && ([a superview] == b || [b superview] == a); costante_vera(s, @selector(setConstant:), dentro_ ? 20 : 8);
        }
        [attesa addObject:s]; segna(); } return s; }

static NSView *contiene(NSLayoutConstraint *c) { NSView *a = vista([c firstItem]), *b = vista([c secondItem]); return !b || a == b ? a : [a ancestorSharedWithView:b]; }
static void v_aggiungi(id s, SEL c, NSLayoutConstraint *v) { attiva(v); }
static void v_aggiungi_tutte(id s, SEL c, NSArray *l) { for (NSLayoutConstraint *v in l) attiva(v); }
static void v_togli(id s, SEL c, NSLayoutConstraint *v) { togli(v); }
static void v_togli_tutte(id s, SEL c, NSArray *l) { for (NSLayoutConstraint *v in [[l copy] autorelease]) togli(v); }
static NSArray *v_regole(NSView *s, SEL c) {
    NSMutableArray *r = [NSMutableArray array];
    for (int k = 0; k < 2; k++) for (NSLayoutConstraint *v in k ? attesa : attive) if (contiene(v) == s) [r addObject:v];
    return r;
}
static id v_nessuno(id s, SEL c) { return nil; }

// Una vista che esce dal suo contenitore perde le regole che la legavano a chi resta; una che muore, tutte.
static void (*uscita_vera)(id, SEL);
static void v_esce(NSView *s, SEL c) {
    if ([s superview] && [attive count]) for (NSInteger i = [attive count] - 1; i >= 0; i--) {
        NSLayoutConstraint *r = [attive objectAtIndex:i]; NSView *a = vista([r firstItem]), *b = vista([r secondItem]);
        if (b && [a isDescendantOf:s] != [b isDescendantOf:s]) { [attive removeObjectAtIndex:i]; sporco = YES; }
    }
    uscita_vera(s, c);
}
static void (*morte_vera)(id, SEL);
static void morta(id s) {
    if (![legate containsObject:s]) return; [legate removeObject:s];
    for (NSInteger i = [attive count] - 1; i >= 0; i--) { NSLayoutConstraint *r = [attive objectAtIndex:i]; if ([r firstItem] == s || [r secondItem] == s) [attive removeObjectAtIndex:i]; }
}
static void v_muore(id s, SEL c) { morta(s); morte_vera(s, c); }
static void (*guida_morte_vera)(id, SEL); static void g_muore(id s, SEL c) { morta(s); guida_morte_vera(s, c); }

// ---- il calcolo ----
enum { SIN, ALTO, LAR, ALT };
struct cosa { id o; NSView *sopra; int prima; double v[4]; };              // prima: numero della prima incognita, -1 se e' ferma
struct riga { double p; int rel, n, attiva; double k; struct { int x; double c; } t[24]; };   // somma + k (rel) 0
static struct cosa *cose; static int ncose, capcose, *tabella, captab, nvar;
static struct riga *righe; static int nrighe, caprighe;

static BOOL ferma(NSView *v) {
    if ([[v superview] isKindOfClass:[NSTableRowView class]]) return YES;   // il posto di una cella lo decide la tabella
    NSView *p = [v superview];
    return !p || [v translatesAutoresizingMaskIntoConstraints] || [p isKindOfClass:[NSSplitView class]] || [p isKindOfClass:[NSClipView class]] || [p isKindOfClass:[NSTabView class]] || [p isKindOfClass:[NSStackView class]] || [p isKindOfClass:[NSScrollView class]] || [[v window] contentView] == v;
}
static int cosa(id o) {
    if (captab < 4 * (ncose + 1)) {
        captab = captab ? captab * 2 : 512; tabella = realloc(tabella, captab * sizeof *tabella); for (int i = 0; i < captab; i++) tabella[i] = -1;
        for (int i = 0; i < ncose; i++) { unsigned h = ((size_t)cose[i].o >> 4) % captab; while (tabella[h] >= 0) h = (h + 1) % captab; tabella[h] = i; }
    }
    unsigned h = ((size_t)o >> 4) % captab; while (tabella[h] >= 0) { if (cose[tabella[h]].o == o) return tabella[h]; h = (h + 1) % captab; }
    if (ncose == capcose) cose = realloc(cose, (capcose = capcose ? capcose * 2 : 128) * sizeof *cose);
    struct cosa *c = &cose[ncose]; memset(c, 0, sizeof *c); c->o = o; tabella[h] = ncose;
    BOOL v = [o isKindOfClass:[NSView class]]; NSRect f = [(NSView *)o frame]; c->sopra = v ? [o superview] : [o owningView]; NSRect b = c->sopra ? [c->sopra bounds] : NSZeroRect;
    c->v[SIN] = f.origin.x - b.origin.x; c->v[LAR] = f.size.width; c->v[ALT] = f.size.height;
    c->v[ALTO] = !c->sopra || [c->sopra isFlipped] ? f.origin.y - b.origin.y : NSMaxY(b) - NSMaxY(f);
    c->prima = v && ferma(o) ? -1 : nvar; if (c->prima >= 0) nvar += 4;
    return ncose++;
}
static void termine(struct riga *r, int i, int q, double c) {
    if (cose[i].prima < 0) { r->k += c * cose[i].v[q]; return; }
    int x = cose[i].prima + q; for (int j = 0; j < r->n; j++) if (r->t[j].x == x) { r->t[j].c += c; return; }
    if (r->n < 24) { r->t[r->n].x = x; r->t[r->n++].c = c; }
}
static double linea(id o) {     // distanza fra la riga di base del testo e il bordo basso
    if (![o isKindOfClass:[NSControl class]]) return [o respondsToSelector:@selector(baselineOffsetFromBottom)] ? [o baselineOffsetFromBottom] : 0;
    NSFont *f = [o font]; double h = [o intrinsicContentSize].height, t = [f ascender] - [f descender]; return f && h > 0 ? MAX(0, (h - t) / 2) - [f descender] : 0;
}
static BOOL bordo(struct riga *r, id o, NSLayoutAttribute a, id fino, double c) {
    int i = cosa(o), oriz, pos = 1; double lato = 0;
    switch (a) {
        case NSLayoutAttributeLeft: case NSLayoutAttributeLeading: oriz = 1; break;
        case NSLayoutAttributeRight: case NSLayoutAttributeTrailing: oriz = 1; lato = 1; break;
        case NSLayoutAttributeCenterX: oriz = 1; lato = .5; break;
        case NSLayoutAttributeTop: oriz = 0; break;
        case NSLayoutAttributeBottom: oriz = 0; lato = 1; break;
        case NSLayoutAttributeCenterY: oriz = 0; lato = .5; break;
        case NSLayoutAttributeLastBaseline: oriz = 0; lato = 1; r->k -= c * linea(o); break;
        case NSLayoutAttributeFirstBaseline: oriz = 0; lato = 1; r->k -= c * linea(o); break;
        case NSLayoutAttributeWidth: oriz = 1; pos = 0; lato = 1; break;
        case NSLayoutAttributeHeight: oriz = 0; pos = 0; lato = 1; break;
        default: return NO;
    }
    if (lato) termine(r, i, oriz ? LAR : ALT, c * lato);
    if (pos) for (id v = o; v && v != fino; ) { int j = cosa(v); termine(r, j, oriz ? SIN : ALTO, c); v = cose[j].sopra; }
    return YES;
}
static struct riga *nuova(double p, int rel) {
    if (nrighe == caprighe) righe = realloc(righe, (caprighe = caprighe ? caprighe * 2 : 256) * sizeof *righe);
    struct riga *r = &righe[nrighe++]; r->p = p; r->rel = rel; r->n = 0; r->k = 0; r->attiva = !rel; return r;
}
static int per_priorita(const void *a, const void *b) { double x = righe[*(int *)a].p, y = righe[*(int *)b].p; return x > y ? -1 : x < y ? 1 : *(int *)a - *(int *)b; }
static int capo(int *u, int x) { while (u[x] != x) x = u[x] = u[u[x]]; return x; }

// Un gruppo di incognite legate fra loro: E[i] = l'incognita i scritta con quelle ancora libere.
static void gruppo(int *var, int n, int *rg, int m, double *val, int *posto) {
    double *E = malloc(n * (n + 1) * sizeof *E), *w = malloc((n + 1) * sizeof *w);
    for (int giro = 0; giro < 60; giro++) {
        memset(E, 0, n * (n + 1) * sizeof *E); for (int i = 0; i < n; i++) E[i * (n + 1) + i] = 1;
        for (int q = 0; q < m; q++) {
            struct riga *r = &righe[rg[q]]; if (!r->attiva) continue;
            memset(w, 0, (n + 1) * sizeof *w); w[n] = r->k; double g = 0; int pv = -1;
            for (int j = 0; j < r->n; j++) { double c = r->t[j].c, *e = E + posto[r->t[j].x] * (n + 1); if (c) for (int i = 0; i <= n; i++) w[i] += c * e[i]; }
            for (int i = 0; i < n; i++) if (fabs(w[i]) > g) g = fabs(w[pv = i]);
            if (g < 1e-7) continue;
            for (int i = 0; i <= n; i++) if (i != pv) w[i] = -w[i] / w[pv]; w[pv] = 0;
            for (int i = 0; i < n; i++) { double *e = E + i * (n + 1), c = e[pv]; if (c) { e[pv] = 0; for (int j = 0; j <= n; j++) e[j] += c * w[j]; } }
        }
        for (int i = 0; i < n; i++) val[var[i]] = E[i * (n + 1) + n];
        int peggio = -1;
        for (int q = 0; q < m && peggio < 0; q++) {
            struct riga *r = &righe[rg[q]]; if (r->attiva) continue;
            double s = r->k; for (int j = 0; j < r->n; j++) s += r->t[j].c * val[r->t[j].x];
            if (r->rel > 0 ? s < -.01 : s > .01) peggio = q;
        }
        if (peggio < 0) break; righe[rg[peggio]].attiva = 1;
    }
    free(E); free(w);
}
static BOOL risolvi(void) {
    ncose = nrighe = nvar = 0; for (int i = 0; i < captab; i++) tabella[i] = -1;
    for (NSLayoutConstraint *c in attive) {
        id a = [c firstItem], b = [c secondItem]; NSView *va = vista(a), *vb = vista(b); if (!va || (b && !vb)) continue;
        NSView *fino = !b ? [va superview] : a == b ? va : [va ancestorSharedWithView:vb]; if (b && !fino) continue;
        struct riga z = { [c priority], [c relation] }; z.attiva = !z.rel;
        if (!bordo(&z, a, [c firstAttribute], fino, 1)) continue;
        if (b && [c secondAttribute] != NSLayoutAttributeNotAnAttribute && !bordo(&z, b, [c secondAttribute], fino, -[c multiplier])) continue;
        z.k -= [c constant]; if (!z.n) continue; struct riga *r = nuova(z.p, z.rel); *r = z;
    }
    if (!nvar) return NO;
    for (int i = 0; i < ncose; i++) if (cose[i].prima >= 0) {
        struct riga *r;
        if ([cose[i].o isKindOfClass:[NSView class]]) {
            NSView *v = cose[i].o; NSSize s = [v intrinsicContentSize]; if ([v isKindOfClass:[NSTextField class]] && [(NSTextField *)v isEditable]) s.width = -1;
            for (int q = 0; q < 2; q++) { double d = q ? s.height : s.width; if (d < 0 || d > 5000) continue;
                r = nuova([v contentHuggingPriorityForOrientation:q], 0); termine(r, i, q ? ALT : LAR, 1); r->k = -ceil(d);
                r = nuova([v contentCompressionResistancePriorityForOrientation:q], 1); termine(r, i, q ? ALT : LAR, 1); r->k = -ceil(d); }
        }
        // Niente di negativo; e dove le regole non dicono abbastanza, la vista resta com'e'.
        for (int q = LAR; q <= ALT; q++) { r = nuova(999.5, 1); termine(r, i, q, 1); }
        for (int q = 3; q >= 0; q--) { r = nuova(q >= LAR ? .5 : .25, 0); termine(r, i, q, 1); r->k = -cose[i].v[q]; }
    }
    int *u = malloc(nvar * sizeof *u), *ord = malloc(nrighe * sizeof *ord), *posto = malloc(nvar * sizeof *posto), *var = malloc(nvar * sizeof *var), *rg = malloc(nrighe * sizeof *rg); double *val = calloc(nvar, sizeof *val);
    for (int i = 0; i < nvar; i++) u[i] = i;
    for (int i = 0; i < nrighe; i++) { ord[i] = i; for (int j = 1; j < righe[i].n; j++) u[capo(u, righe[i].t[j].x)] = capo(u, righe[i].t[0].x); }
    qsort(ord, nrighe, sizeof *ord, per_priorita);
    for (int g = 0; g < nvar; g++) if (capo(u, g) == g) {
        int n = 0, m = 0; for (int i = 0; i < nvar; i++) if (capo(u, i) == g) { posto[i] = n; var[n++] = i; }
        for (int i = 0; i < nrighe; i++) if (righe[ord[i]].n && capo(u, righe[ord[i]].t[0].x) == g) rg[m++] = ord[i];
        gruppo(var, n, rg, m, val, posto);
    }
    // Prima i contenitori, poi quel che c'e' dentro.
    BOOL cambiato = NO; int mai = 0;
    for (int liv = 0; !mai && liv < 200; liv++) { mai = 1;
        for (int i = 0; i < ncose; i++) if (cose[i].prima >= 0) {
            int d = 0; for (NSView *v = cose[i].sopra; v; v = [v superview]) d++; if (d > liv) { mai = 0; continue; } if (d < liv) continue;
            double *x = val + cose[i].prima; NSRect b = [cose[i].sopra bounds], f; f.origin.x = round(x[SIN]); f.size.width = round(x[SIN] + x[LAR]) - f.origin.x; double a = round(x[ALTO]), z = round(x[ALTO] + x[ALT]); f.size.height = z - a;
            f.origin.x += b.origin.x; f.origin.y = [cose[i].sopra isFlipped] ? b.origin.y + a : NSMaxY(b) - z; f.size.width = MAX(0, f.size.width); f.size.height = MAX(0, f.size.height);
            if (NSEqualRects(f, [cose[i].o frame])) continue;
            if (![cose[i].o isKindOfClass:[NSView class]]) { Ivar iv = class_getInstanceVariable([cose[i].o class], "_frame"); if (iv) *(NSRect *)((char *)cose[i].o + ivar_getOffset(iv)) = f; continue; }
            [cose[i].sopra setNeedsDisplayInRect:[cose[i].o frame]]; [cose[i].o setFrame:f]; [cose[i].o setNeedsDisplay:YES]; cambiato = YES;
        } }
    free(u); free(ord); free(posto); free(var); free(rg); free(val);
    return cambiato;
}
static void passa(void) {
    if (dentro) return; dentro = YES;
    @try {
        NSArray *l = [[attesa copy] autorelease]; [attesa removeAllObjects]; for (NSLayoutConstraint *c in l) attiva(c);
        if (sporco && [attive count]) for (int i = 0; i < 5; i++) { sporco = NO; if (!risolvi()) break; }
        sporco = NO;
        for (NSWindow *w in [NSApp windows]) if ([w isVisible]) [[w contentView] _layoutViewAndSubViews];
    } @finally { dentro = NO; }
    if (sporco) segna();
}

// ---- quando ----
static void v_disponi(NSView *s, SEL c) { [s updateConstraintsForSubtreeIfNeeded]; if (sporco || [attesa count]) passa(); if (!dentro || 1) [s _layoutViewAndSubViews]; }
static void v_regole_base(NSView *s, SEL c) { [s _setNeedsUpdateConstraints:NO]; }
static void v_cambia(id s, SEL c) { if ([legate containsObject:s]) segna(); }
static void (*traduci_vera)(id, SEL, BOOL); static void v_traduci(NSView *s, SEL c, BOOL b) { if ([s translatesAutoresizingMaskIntoConstraints] != b) { traduci_vera(s, c, b); segna(); } }
static void (*serve_vera)(id, SEL, BOOL); static void v_serve(NSView *s, SEL c, BOOL b) { serve_vera(s, c, b); if (b) segna(); }
static IMP disposta_base;
static void misura(NSView *s, NSSize prima) {
    if (NSEqualSizes(prima, [s frame].size)) return;
    if (class_getMethodImplementation([s class], @selector(layout)) != disposta_base) [s setNeedsLayout:YES];
    if (!dentro && [legate containsObject:s]) segna(); else if (dentro) sporco = YES;
}
static void (*misura_vera)(id, SEL, NSSize); static void v_misura(NSView *s, SEL c, NSSize z) { NSSize p = [s frame].size; misura_vera(s, c, z); misura(s, p); }
static void (*riquadro_vero)(id, SEL, NSRect); static void v_riquadro(NSView *s, SEL c, NSRect z) { if (isnan(z.origin.x + z.origin.y + z.size.width + z.size.height)) return; NSSize p = [s frame].size; riquadro_vero(s, c, z); misura(s, p); }
// Le molle dell'archivio: chi puo' cambiare si divide la differenza in proporzione, o in parti uguali se partiva da zero
// (GNUstep li' divide per zero e la vista sparisce).
static void molla(double o, double n, CGFloat *x, CGFloat *w, BOOL a, BOOL b, BOOL c) {
    double p[3] = { a ? MAX(0, *x) : 0, b ? MAX(0, *w) : 0, c ? MAX(0, o - *x - *w) : 0 }, t = p[0] + p[1] + p[2], d = n - o; int k = !!a + !!b + !!c; if (!k) return;
    double q[3]; BOOL f[3] = { a, b, c }; for (int i = 0; i < 3; i++) q[i] = !f[i] ? 0 : t > 0 ? d * p[i] / t : d / k;
    *x += q[0]; *w = MAX(0, *w + q[1]);
}
static void (*molle_vere)(id, SEL, NSSize);
static void v_molle(NSView *s, SEL c, NSSize o) {
    NSUInteger m = [s autoresizingMask]; NSRect f = [s frame]; NSSize n = [[s superview] frame].size; if (!m) return;
    if (o.width > 0 && o.height > 0 && f.size.width > 0 && f.size.height > 0) { molle_vere(s, c, o); return; }
    molla(o.width, n.width, &f.origin.x, &f.size.width, m & NSViewMinXMargin, m & NSViewWidthSizable, m & NSViewMaxXMargin); molla(o.height, n.height, &f.origin.y, &f.size.height, m & NSViewMinYMargin, m & NSViewHeightSizable, m & NSViewMaxYMargin);
    [s setFrame:NSMakeRect(round(f.origin.x), round(f.origin.y), round(f.size.width), round(f.size.height))];
}
static void (*mostra_vera)(id, SEL); static void f_mostra(NSWindow *s, SEL c) { if (!dentro && (sporco || [attesa count])) passa(); mostra_vera(s, c); }

// L'archivio dice quali viste seguono le regole e quanto resistono a essere strette o allargate.
static id (*vista_vera)(id, SEL, NSCoder *);
static id v_leggi(NSView *s, SEL c, NSCoder *k) {
    s = vista_vera(s, c, k); if (!s || ![k allowsKeyedCoding]) return s;
    if ([k containsValueForKey:@"NSDoNotTranslateAutoresizingMask"] && [k decodeBoolForKey:@"NSDoNotTranslateAutoresizingMask"]) traduci_vera(s, 0, NO);
    for (int i = 0; i < 2; i++) { if ([s contentHuggingPriorityForOrientation:i] <= 0) [s setContentHuggingPriority:250 forOrientation:i]; if ([s contentCompressionResistancePriorityForOrientation:i] <= 0) [s setContentCompressionResistancePriority:750 forOrientation:i]; }
    for (int i = 0; i < 2; i++) { NSString *n = i ? @"NSAntiCompressionPriority" : @"NSHuggingPriority"; if (![k containsValueForKey:n]) continue;
        id t = [k decodeObjectForKey:n]; if (![t isKindOfClass:[NSString class]]) continue; NSSize p = NSSizeFromString(t);
        if (i) { [s setContentCompressionResistancePriority:p.width forOrientation:0]; [s setContentCompressionResistancePriority:p.height forOrientation:1]; }
        else { [s setContentHuggingPriority:p.width forOrientation:0]; [s setContentHuggingPriority:p.height forOrientation:1]; } }
    return s;
}

static NSSize gruppo_largo(id s, SEL c_) { NSSegmentedControl *c = s; double w = 0; NSInteger n = [c segmentCount]; for (NSInteger i = 0; i < n; i++) { double k = [c widthForSegment:i]; if (k <= 0) { NSString *t = [c labelForSegment:i]; NSImage *m = [c imageForSegment:i]; k = 14 + (m ? [m size].width : 0) + ([t length] ? [t sizeWithAttributes:[NSDictionary dictionaryWithObject:[c font] ? [c font] : [NSFont systemFontOfSize:0] forKey:NSFontAttributeName]].width : 0); } w += k; } return NSMakeSize(w + 2, 24); }

// Chi cambia testo, immagine o carattere cambia la misura che vorrebbe avere.
#define CAMBIA1(N) static void (*N##_vero)(id, SEL, id); static void N(NSView *s, SEL c, id x) { NSSize p = {0}; BOOL l = !dentro && [legate containsObject:s]; if (l) p = [s intrinsicContentSize]; N##_vero(s, c, x); if (l && !NSEqualSizes(p, [s intrinsicContentSize])) segna(); }
CAMBIA1(k_testo) CAMBIA1(k_valore) CAMBIA1(k_ornato) CAMBIA1(k_carattere) CAMBIA1(k_titolo) CAMBIA1(k_figura) CAMBIA1(k_quadro)
static void (*g_figura_vera)(id, SEL, id, NSInteger), (*g_nome_vero)(id, SEL, id, NSInteger), (*g_largo_vero)(id, SEL, CGFloat, NSInteger);
static void g_figura(id s, SEL c, id m, NSInteger i) { g_figura_vera(s, c, m, i); v_cambia(s, c); }
static void g_nome(id s, SEL c, id m, NSInteger i) { g_nome_vero(s, c, m, i); v_cambia(s, c); }
static void g_largo(id s, SEL c, CGFloat w, NSInteger i) { g_largo_vero(s, c, w, i); v_cambia(s, c); }

void cocoa_disposizione(void) {
    [NSWindow class]; [objc_getClass("GSTheme") class]; [NSLayoutGuide class];     // le classi partono prima di cambiarle: il loro avvio usa oggetti di altri programmi
    attive = [NSMutableArray new]; attesa = [NSMutableArray new]; legate = [[NSHashTable hashTableWithOptions:NSPointerFunctionsOpaqueMemory | NSPointerFunctionsOpaquePersonality] retain];
    Class v = [NSView class], c = [NSLayoutConstraint class]; void *x;
    SOST(object_getClass(c), @selector(_activateConstraint:), c_attiva, x); SOST(object_getClass(c), @selector(_removeConstraint:), c_togli, x);
    SOST(c, @selector(isActive), c_attivo, x); SOST(c, @selector(setConstant:), c_costante, costante_vera); SOST(c, @selector(setPriority:), c_priorita, priorita_vera); SOST(c, @selector(initWithCoder:), c_leggi, leggi_vera);
    SOST(v, @selector(addConstraint:), v_aggiungi, x); SOST(v, @selector(addConstraints:), v_aggiungi_tutte, x); SOST(v, @selector(removeConstraint:), v_togli, x); SOST(v, @selector(removeConstraints:), v_togli_tutte, x);
    SOST(v, @selector(constraints), v_regole, x); SOST(v, @selector(_layoutEngine), v_nessuno, x); SOST(v, @selector(_getOrCreateLayoutEngine), v_nessuno, x);
    SOST(v, @selector(removeFromSuperview), v_esce, uscita_vera); SOST(v, @selector(dealloc), v_muore, morte_vera); SOST([NSLayoutGuide class], @selector(dealloc), g_muore, guida_morte_vera);
    SOST(v, @selector(layoutSubtreeIfNeeded), v_disponi, x); SOST(v, @selector(updateConstraints), v_regole_base, x);
    class_replaceMethod(v, @selector(invalidateIntrinsicContentSize), (IMP)v_cambia, "v@:");
    SOST(v, @selector(setTranslatesAutoresizingMaskIntoConstraints:), v_traduci, traduci_vera); SOST(v, @selector(setNeedsLayout:), v_serve, serve_vera);
    SOST([NSSegmentedControl class], @selector(intrinsicContentSize), gruppo_largo, x);
    Class q = [NSControl class], g = [NSSegmentedControl class];
    SOST(q, @selector(setStringValue:), k_testo, k_testo_vero); SOST(q, @selector(setObjectValue:), k_valore, k_valore_vero); SOST(q, @selector(setAttributedStringValue:), k_ornato, k_ornato_vero); SOST(q, @selector(setFont:), k_carattere, k_carattere_vero);
    SOST([NSButton class], @selector(setTitle:), k_titolo, k_titolo_vero); SOST([NSButton class], @selector(setImage:), k_figura, k_figura_vero); SOST([NSImageView class], @selector(setImage:), k_quadro, k_quadro_vero);
    SOST(g, @selector(setImage:forSegment:), g_figura, g_figura_vera); SOST(g, @selector(setLabel:forSegment:), g_nome, g_nome_vero); SOST(g, @selector(setWidth:forSegment:), g_largo, g_largo_vero);
    disposta_base = class_getMethodImplementation(v, @selector(layout));
    SOST(v, @selector(setFrameSize:), v_misura, misura_vera); SOST(v, @selector(setFrame:), v_riquadro, riquadro_vero); SOST(v, @selector(initWithCoder:), v_leggi, vista_vera);
    SOST(v, @selector(resizeWithOldSuperviewSize:), v_molle, molle_vere);
    SOST([NSWindow class], @selector(displayIfNeeded), f_mostra, mostra_vera);
}
