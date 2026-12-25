// Tabelle ed elenchi con una vista per riga: i modelli delle righe stanno, in archivio, dentro la tabella stessa.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

@interface NSObject (OSUTabelle)
- (id)modelLoaderForFileType:(NSString *)t;
- (void)setObjectValue:(id)v;
@end
#define SOST(C, S, F, V) do { Method m_ = class_getInstanceMethod(C, S); V = (void *)class_replaceMethod(C, S, (IMP)(F), method_getTypeEncoding(m_)); if (!V) V = (void *)method_getImplementation(m_); } while (0)
static void metti(id o, const char *n, id v) { Ivar i = class_getInstanceVariable(object_getClass(o), n); if (i) { id *p = (id *)((char *)o + ivar_getOffset(i)); [v retain]; [*p release]; *p = v; } }

static id (*nib_vero)(id, SEL, NSCoder *);
static id nib_leggi(id s, SEL c, NSCoder *k) {
    s = nib_vero(s, c, k);
    if (s && [k allowsKeyedCoding] && [k containsValueForKey:@"NSNibFileData"]) { metti(s, "_nibData", [k decodeObjectForKey:@"NSNibFileData"]); metti(s, "_loader", [(id)objc_getClass("GSModelLoaderFactory") modelLoaderForFileType:@"nib"]); }
    return s;
}
static id (*tab_vera)(id, SEL, NSCoder *);
static id tab_leggi(NSTableView *s, SEL c, NSCoder *k) {
    s = tab_vera(s, c, k);
    if (s && [k allowsKeyedCoding] && [k containsValueForKey:@"NSTableViewArchivedReusableViewsKey"]) {
        NSDictionary *d = [k decodeObjectForKey:@"NSTableViewArchivedReusableViewsKey"];
        if ([d isKindOfClass:[NSDictionary class]]) for (NSString *n in d) if ([[d objectForKey:n] isKindOfClass:[NSNib class]]) [s registerNib:[d objectForKey:n] forIdentifier:n];
    }
    return s;
}
static NSView *tab_crea(NSTableView *s, SEL c, NSString *n, id padrone) {
    NSNib *b = [[s registeredNibsByIdentifier] objectForKey:n]; NSArray *l = nil; if (!b) return nil;
    if (![b instantiateWithOwner:padrone topLevelObjects:&l]) return nil;
    for (id v in l) if ([v isKindOfClass:[NSView class]]) { [v setIdentifier:n]; return v; }
    return nil;
}
// Il valore della riga, se la fonte dei dati lo da', va alla vista: i suoi legami (objectValue.nome) partono da li'.
static void valore(NSTableView *s, NSView *v, NSInteger col, NSInteger riga) {
    id f = [s dataSource], x = nil; NSTableColumn *t = [[s tableColumns] objectAtIndex:col]; if (![v respondsToSelector:@selector(setObjectValue:)]) return;
    if ([s isKindOfClass:[NSOutlineView class]]) { if (![f respondsToSelector:@selector(outlineView:objectValueForTableColumn:byItem:)]) return; x = [f outlineView:(id)s objectValueForTableColumn:t byItem:[(NSOutlineView *)s itemAtRow:riga]]; }
    else { if (![f respondsToSelector:@selector(tableView:objectValueForTableColumn:row:)]) return; x = [f tableView:s objectValueForTableColumn:t row:riga]; }
    [(id)v setObjectValue:x];
}
static NSView *(*vista_t)(id, SEL, NSInteger, NSInteger, BOOL), *(*vista_o)(id, SEL, NSInteger, NSInteger, BOOL);
static NSView *vista(NSView *(*f)(id, SEL, NSInteger, NSInteger, BOOL), NSTableView *s, SEL c, NSInteger col, NSInteger riga, BOOL crea) {
    if (col < 0 || col >= [s numberOfColumns] || riga < 0 || riga >= [s numberOfRows]) return nil;
    NSView *prima = f(s, c, col, riga, NO); if (prima || !crea) return prima;
    NSView *v = f(s, c, col, riga, YES); if (v) valore(s, v, col, riga); return v;
}
static NSView *t_vista(id s, SEL c, NSInteger col, NSInteger riga, BOOL crea) { return vista(vista_t, s, c, col, riga, crea); }
static NSView *o_vista(id s, SEL c, NSInteger col, NSInteger riga, BOOL crea) { return vista(vista_o, s, c, col, riga, crea); }

// ---- pannelli affiancati ----
// NSSplitViewController: i pannelli laterali tengono la loro larghezza e si chiudono; quello principale prende il resto.
void m_setAssociated(id, const void *, id, unsigned long); id m_getAssociated(id, const void *);
static char chiave_chiuso, chiave_misura;
static BOOL chiuso(NSSplitViewItem *i) { return [m_getAssociated(i, &chiave_chiuso) boolValue]; }
static NSSplitViewController *guida(NSSplitView *v) { id d = [v delegate]; return [d isKindOfClass:[NSSplitViewController class]] && [[d splitViewItems] count] ? d : nil; }
static void affianca(NSSplitView *v, NSSplitViewController *g) {
    NSArray *l = [g splitViewItems]; NSUInteger n = [l count]; BOOL o = [v isVertical]; NSSize z = [v bounds].size; double tot = o ? z.width : z.height, spessore = [v dividerThickness], m[n], resto; int aperti = 0, larghi = 0;
    if (tot <= 0) return;
    for (NSUInteger i = 0; i < n; i++) { NSSplitViewItem *x = [l objectAtIndex:i]; NSView *w = [[x viewController] view]; if ([w superview] != v) return; if (chiuso(x)) { m[i] = 0; continue; } aperti++;
        double k = o ? [w frame].size.width : [w frame].size.height; if ([x behavior] == NSSplitViewItemBehaviorDefault) { larghi++; m[i] = k; continue; }
        NSNumber *q = m_getAssociated(x, &chiave_misura); if (!q || k <= 0) k = q ? [q doubleValue] : 200;
        if ([x maximumThickness] > 0) k = MIN(k, [x maximumThickness]); if ([x minimumThickness] > 0) k = MAX(k, [x minimumThickness]);
        m[i] = k; m_setAssociated(x, &chiave_misura, [NSNumber numberWithDouble:k], 0x301); }
    resto = tot - (aperti > 1 ? (aperti - 1) * spessore : 0); for (NSUInteger i = 0; i < n; i++) if ([[l objectAtIndex:i] behavior] != NSSplitViewItemBehaviorDefault) resto -= m[i];
    double p = 0; for (NSUInteger i = 0; i < n; i++) { NSSplitViewItem *x = [l objectAtIndex:i]; NSView *w = [[x viewController] view]; [w setHidden:chiuso(x)]; if (chiuso(x)) continue;
        if ([x behavior] == NSSplitViewItemBehaviorDefault) m[i] = MAX(0, round(resto / larghi));
        [w setFrame:o ? NSMakeRect(p, 0, m[i], z.height) : NSMakeRect(0, p, z.width, m[i])]; p += m[i] + spessore; }
    [v setNeedsDisplay:YES];
}
static void (*regola_vera)(id, SEL); static void s_regola(NSSplitView *s, SEL c) { id g = guida(s); if (g) affianca(s, g); else regola_vera(s, c); }
static void (*misura_vera)(id, SEL, NSSize); static void s_misura(NSSplitView *s, SEL c, NSSize v) { id g = guida(s); if (g) affianca(s, g); else misura_vera(s, c, v); }
static void i_chiudi(NSSplitViewItem *s, SEL c, BOOL b) {
    if (chiuso(s) == b) return; [s willChangeValueForKey:@"collapsed"]; m_setAssociated(s, &chiave_chiuso, [NSNumber numberWithBool:b], 0x301);
    NSView *v = [[[s viewController] view] superview]; if ([v isKindOfClass:[NSSplitView class]]) { id g = guida((id)v); if (g) { affianca((id)v, g); [[NSNotificationCenter defaultCenter] postNotificationName:NSSplitViewDidResizeSubviewsNotification object:v]; } } [s didChangeValueForKey:@"collapsed"];
}
static BOOL i_chiuso(NSSplitViewItem *s, SEL c) { return chiuso(s); }
static BOOL (*raccolto_vero)(id, SEL, NSView *); static BOOL s_raccolto(NSSplitView *s, SEL c, NSView *v) { return ([v isHidden] && guida(s)) || raccolto_vero(s, c, v); }
static void (*divisa_vera)(id, SEL);
static void divisa(NSSplitViewController *s, SEL c) { divisa_vera(s, c); if (![s nibName]) { [[s splitView] setVertical:YES]; [[s splitView] setDividerStyle:NSSplitViewDividerStyleThin]; } }

void cocoa_tabelle(void) {
    Class t = [NSTableView class], o = [NSOutlineView class], n = [NSNib class]; void *x;
    SOST(n, @selector(initWithCoder:), nib_leggi, nib_vero); SOST(t, @selector(initWithCoder:), tab_leggi, tab_vera); SOST(t, @selector(makeViewWithIdentifier:owner:), tab_crea, x);
    SOST(t, @selector(viewAtColumn:row:makeIfNecessary:), t_vista, vista_t); SOST(o, @selector(viewAtColumn:row:makeIfNecessary:), o_vista, vista_o);
    Class v = [NSSplitView class], i = [NSSplitViewItem class];
    SOST(v, @selector(adjustSubviews), s_regola, regola_vera); SOST(v, @selector(resizeSubviewsWithOldSize:), s_misura, misura_vera); SOST(v, @selector(isSubviewCollapsed:), s_raccolto, raccolto_vero);
    SOST(i, @selector(setCollapsed:), i_chiudi, x); SOST(i, @selector(isCollapsed), i_chiuso, x);
    SOST([NSSplitViewController class], @selector(loadView), divisa, divisa_vera);
}
