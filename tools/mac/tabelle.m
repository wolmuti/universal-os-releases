// Tabelle ed elenchi con una vista per riga: i modelli delle righe stanno, in archivio, dentro la tabella stessa.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

@interface NSObject (OSUTabelle)
- (id)modelLoaderForFileType:(NSString *)t;
- (void)setObjectValue:(id)v; - (Class)replacement;
@end
void m_setAssociated(id, const void *, id, unsigned long); id m_getAssociated(id, const void *);
// class_replaceMethod di questa libreria, se il metodo e' ereditato, lo cambia anche a chi lo presta: prima si prova ad aggiungerlo.
#define SOST(C, S, F, V) do { Method m_ = class_getInstanceMethod(C, S); void *v_ = m_ ? (void *)method_getImplementation(m_) : 0; const char *t_ = m_ ? method_getTypeEncoding(m_) : "@@:"; if (!class_addMethod(C, S, (IMP)(F), t_)) class_replaceMethod(C, S, (IMP)(F), t_); V = v_; } while (0)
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
    else {
        if ([f respondsToSelector:@selector(tableView:objectValueForTableColumn:row:)]) x = [f tableView:s objectValueForTableColumn:t row:riga];
        if (!x) {   // tabella legata a un elenco: alla vista va l'elemento intero della riga
            NSDictionary *l = [s infoForBinding:@"content"]; if (!l) return;
            NSArray *a = [[l objectForKey:NSObservedObjectKey] valueForKeyPath:[l objectForKey:NSObservedKeyPathKey]];
            if (![a respondsToSelector:@selector(objectAtIndex:)] || riga < 0 || riga >= (NSInteger)[a count]) return;
            x = [a objectAtIndex:riga];
        }
    }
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

// La riga di un elenco ad albero rientra di un passo per livello.
static void (*riga_vera)(id, SEL, NSInteger, NSRect);
// Le righe di gruppo hanno una vista sola, larga quanto la tabella, chiesta al programma senza colonna.
static char chiave_gruppo;
static void t_gruppo(NSTableView *s, NSInteger r) {
    id d = [s delegate]; if (r < 0 || r >= [s numberOfRows] || ![d respondsToSelector:@selector(tableView:isGroupRow:)] || ![d tableView:s isGroupRow:r] || ![d respondsToSelector:@selector(tableView:viewForTableColumn:row:)]) return;
    NSView *riga = [s rowViewAtRow:r makeIfNecessary:NO]; if (!riga) return; NSView *v = m_getAssociated(riga, &chiave_gruppo);
    if (!v) { v = [d tableView:s viewForTableColumn:nil row:r]; if (!v) return; m_setAssociated(riga, &chiave_gruppo, v, 0x301); valore(s, v, 0, r); }
    for (NSView *k in [[[riga subviews] copy] autorelease]) if (k != v) [k setHidden:YES];
    if ([v superview] != riga) [riga addSubview:v]; if (!NSEqualRects([v frame], [riga bounds])) [v setFrame:[riga bounds]];
}
static void t_riga(NSTableView *s, SEL c, NSInteger r, NSRect q) {
    riga_vera(s, c, r, q); if (![s isKindOfClass:[NSOutlineView class]]) { t_gruppo(s, r); return; }
    NSOutlineView *o = (id)s; NSInteger col = [[o tableColumns] indexOfObjectIdenticalTo:[o outlineTableColumn]]; if (col == NSNotFound || r >= [o numberOfRows]) return;
    NSView *v = [o viewAtColumn:col row:r makeIfNecessary:NO]; NSRect f = [o frameOfCellAtColumn:col row:r]; double d = ([o levelForRow:r] + 1) * [o indentationPerLevel]; if (!v) return;
    f.origin.y -= NSMinY([[v superview] frame]); f.origin.x += d; f.size.width = MAX(0, f.size.width - d); if (!NSEqualRects(f, [v frame])) [v setFrame:f];
}
// I margini di uno scorrevole lasciano libero lo spazio sotto una barra sovrapposta.
static char chiave_margini;
static void s_margini(NSScrollView *s, SEL c, NSEdgeInsets m) { m_setAssociated(s, &chiave_margini, [NSValue valueWithRect:NSMakeRect(m.left, m.top, m.right, m.bottom)], 0x301); [s tile]; }
static NSEdgeInsets s_leggi_margini(NSScrollView *s, SEL c) { NSRect r = [m_getAssociated(s, &chiave_margini) rectValue]; NSEdgeInsets m = { r.origin.y, r.origin.x, r.size.height, r.size.width }; return m; }
static void (*piastra_vera)(id, SEL);
static void s_piastra(NSScrollView *s, SEL c) {
    piastra_vera(s, c); NSValue *k = m_getAssociated(s, &chiave_margini); if (!k) return; NSRect r = [k rectValue], b = [s bounds]; double su = r.origin.y, giu = r.size.height, sx = r.origin.x, dx = r.size.width;
    BOOL f = [s isFlipped]; double giuF = f ? su : giu;
    for (NSView *v in [s subviews]) { if ([v isHidden]) continue; NSRect q = [v frame], p = q; double alto = f ? q.origin.y - b.origin.y : NSMaxY(b) - NSMaxY(q), basso = b.size.height - alto - q.size.height;
        // Chi va da cima a fondo si accorcia; chi sta attaccato a un bordo (intestazione, barra orizzontale) si sposta con lui.
        if (v == [s contentView] || v == [s verticalScroller]) { q.size.height = MAX(0, q.size.height - su - giu); q.origin.y += giuF; } else if (alto <= basso) q.origin.y += f ? su : -su; else q.origin.y += f ? -giu : giu;
        if (v != [s verticalScroller]) { q.origin.x += sx; q.size.width = MAX(0, q.size.width - sx - dx); }
        if (!NSEqualRects(p, q)) [v setFrame:q]; }
}
static void (*fondo_vero)(id, SEL, NSRect);
static void s_fondo(NSScrollView *s, SEL c, NSRect q) {     // il fondo non copre la barra che sta nei margini
    NSValue *k = m_getAssociated(s, &chiave_margini); if (!k) { fondo_vero(s, c, q); return; } NSRect r = [k rectValue], b = [s bounds]; BOOL f = [s isFlipped];
    b.origin.x += r.origin.x; b.size.width -= r.origin.x + r.size.width; b.origin.y += f ? r.origin.y : r.size.height; b.size.height -= r.origin.y + r.size.height; if (b.size.width <= 0 || b.size.height <= 0) return;
    [NSGraphicsContext saveGraphicsState]; NSRectClip(b); fondo_vero(s, c, q); [NSGraphicsContext restoreGraphicsState];
}
static NSView *(*colpo_vero)(id, SEL, NSPoint);
static NSView *s_colpo(NSScrollView *s, SEL c, NSPoint p) {     // e i clic nei margini sono per la barra
    NSValue *k = m_getAssociated(s, &chiave_margini); if (k) { NSRect r = [k rectValue], b = [s bounds]; NSPoint q = [s convertPoint:p fromView:[s superview]]; double alto = [s isFlipped] ? q.y - b.origin.y : NSMaxY(b) - q.y; if (alto < r.origin.y || alto > b.size.height - r.size.height) return nil; }
    return colpo_vero(s, c, p);
}
// ---- pannelli affiancati ----
// NSSplitViewController: i pannelli laterali tengono la loro larghezza e si chiudono; quello principale prende il resto.
static char chiave_chiuso, chiave_misura;
static BOOL chiuso(NSSplitViewItem *i) { return [m_getAssociated(i, &chiave_chiuso) boolValue]; }
static NSSplitViewController *guida(NSSplitView *v) { id d = [v delegate]; return [d isKindOfClass:[NSSplitViewController class]] && [[d splitViewItems] count] ? d : nil; }
static void affianca(NSSplitView *v, NSSplitViewController *g) {
    NSArray *l = [g splitViewItems]; NSUInteger n = [l count]; BOOL o = [v isVertical]; NSSize z = [v bounds].size; double tot = o ? z.width : z.height, spessore = [v dividerThickness], m[n], resto; int aperti = 0, larghi = 0;
    if (tot <= 0) return;
    // Principale e' chi non si puo' chiudere; se sono tutti uguali, chi e' tenuto meno stretto.
    BOOL pr[n], uno = NO; double tenuta = 1e9; for (NSUInteger i = 0; i < n; i++) { NSSplitViewItem *x = [l objectAtIndex:i]; pr[i] = [x behavior] == NSSplitViewItemBehaviorDefault && ![x canCollapse] && !chiuso(x); uno |= pr[i]; if (!chiuso(x)) tenuta = MIN(tenuta, [x holdingPriority]); }
    if (!uno) for (NSUInteger i = 0; i < n; i++) pr[i] = !chiuso([l objectAtIndex:i]) && [[l objectAtIndex:i] holdingPriority] <= tenuta;
    for (NSUInteger i = 0; i < n; i++) { NSSplitViewItem *x = [l objectAtIndex:i]; NSView *w = [[x viewController] view]; if ([w superview] != v) return; if (chiuso(x)) { m[i] = 0; continue; } aperti++;
        double k = o ? [w frame].size.width : [w frame].size.height; if (pr[i]) { larghi++; m[i] = k; continue; }
        NSNumber *q = m_getAssociated(x, &chiave_misura); if (!q || k <= 0) k = q ? [q doubleValue] : 200; if (!q) { double a = [x automaticMaximumThickness]; k = MIN(k, a > 0 ? a : 250); }
        if ([x maximumThickness] > 0) k = MIN(k, [x maximumThickness]); if ([x minimumThickness] > 0) k = MAX(k, [x minimumThickness]);
        m[i] = k; m_setAssociated(x, &chiave_misura, [NSNumber numberWithDouble:k], 0x301); }
    resto = tot - (aperti > 1 ? (aperti - 1) * spessore : 0); for (NSUInteger i = 0; i < n; i++) if (!pr[i]) resto -= m[i];
    double p = 0; for (NSUInteger i = 0; i < n; i++) { NSSplitViewItem *x = [l objectAtIndex:i]; NSView *w = [[x viewController] view]; [w setHidden:chiuso(x)]; if (chiuso(x)) continue;
        if (pr[i]) m[i] = MAX(0, round(resto / larghi));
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

// NSArrayController di GNUstep: filtro e ordine nuovi non rifacevano l'elenco, e un indice "nessuno" fermava il programma.
static void (*filtro_vero)(id, SEL, id), (*ordine_vero)(id, SEL, id), (*rifai_vero)(id, SEL); static id (*indice_vero)(id, SEL, NSUInteger);
static void e_filtro(id s, SEL c, NSPredicate *p) { if (p == [s filterPredicate]) return; filtro_vero(s, c, p); [s rearrangeObjects]; }
static void e_ordine(id s, SEL c, NSArray *d) { ordine_vero(s, c, d); [s rearrangeObjects]; }
static void e_rifai(id s, SEL c) {
    rifai_vero(s, c);
    if (getenv("OSU_MAC_DIAGNOSI")) fprintf(stderr, "osu-mac: elenco %p %d %d\n", s, (int)[[s content] count], (int)[[s arrangedObjects] count]);
}
static id i_nuovo(id s, SEL c, NSUInteger i) { return i == NSNotFound ? [s init] : indice_vero(s, c, i); }

// Le colonne riempiono la larghezza: la differenza si divide fra quelle che possono cambiare, senza uscire dai loro limiti.
static void (*cambia_vera)(id, SEL, id);
static void t_colonne(NSTableView *s) {
    NSArray *c = [s tableColumns]; NSUInteger n = [c count], i; if (!n || ![s superview]) return;
    CGFloat w[n], tot = 0, sp = [s intercellSpacing].width, spazio = NSWidth([[s superview] bounds]); if (spazio < 8) return;
    for (i = 0; i < n; i++) { NSTableColumn *k = [c objectAtIndex:i]; w[i] = [k isHidden] ? -sp : MAX([k minWidth], MIN([k maxWidth], [k width])); tot += w[i] + sp; }
    for (int giro = 0; giro < 8 && fabs(spazio - tot) > .5; giro++) {
        int liberi = 0; CGFloat d = spazio - tot;
        for (i = 0; i < n; i++) { NSTableColumn *k = [c objectAtIndex:i]; if (![k isHidden] && ([k resizingMask] & 1) && (d > 0 ? w[i] < [k maxWidth] : w[i] > [k minWidth])) liberi++; }
        if (!liberi) break;
        for (i = 0; i < n; i++) { NSTableColumn *k = [c objectAtIndex:i]; if ([k isHidden] || !([k resizingMask] & 1) || !(d > 0 ? w[i] < [k maxWidth] : w[i] > [k minWidth])) continue; CGFloat v = MAX([k minWidth], MIN([k maxWidth], w[i] + d / liberi)); tot += v - w[i]; w[i] = v; }
    }
    for (i = 0; i < n; i++) { NSTableColumn *k = [c objectAtIndex:i]; if (![k isHidden] && fabs([k width] - w[i]) > .25) [k setWidth:w[i]]; }
}
static void t_cambia(NSTableView *s, SEL c, id n) {
    Ivar v = class_getInstanceVariable([NSTableView class], "_viewBased");
    if (!v || !*((BOOL *)s + ivar_getOffset(v))) { cambia_vera(s, c, n); return; }
    t_colonne(s); [s setFrame:[s frame]];
}

// GNUstep con libobjc di GCC osserva solo "setXxx:": un elenco cambiato con insertObject:inXxxAtIndex: e simili non avvisava nessuno.
static NSString *kvo_chiave(SEL c) {   // insertObject:inNotesAtIndex: -> notes
    NSString *n = NSStringFromSelector(c); const char *capi[][2] = { {"insertObject:in", "AtIndex:"}, {"removeObjectFrom", "AtIndex:"}, {"replaceObjectIn", "AtIndex:withObject:"}, {"insert", ":atIndexes:"}, {"remove", "AtIndexes:"} };
    for (int i = 0; i < 5; i++) {
        NSString *a = [NSString stringWithUTF8String:capi[i][0]], *b = [NSString stringWithUTF8String:capi[i][1]];
        if (![n hasPrefix:a] || ![n hasSuffix:b] || [n length] <= [a length] + [b length]) continue;
        NSString *k = [n substringWithRange:NSMakeRange([a length], [n length] - [a length] - [b length])];
        return [[[k substringToIndex:1] lowercaseString] stringByAppendingString:[k substringFromIndex:1]];
    }
    return nil;
}
static IMP kvo_vero(id s, SEL c) { Class k = object_getClass(s); while (k && strncmp(class_getName(k), "GSKVO", 5)) k = class_getSuperclass(k); return class_getMethodImplementation(class_getSuperclass(k), c); }
#define AVVISA(TIPO, INDICI, FAI) NSString *k = kvo_chiave(c); NSIndexSet *q = INDICI; [s willChange:TIPO valuesAtIndexes:q forKey:k]; FAI; [s didChange:TIPO valuesAtIndexes:q forKey:k]
static void kvo_metti(id s, SEL c, id x, NSUInteger i) { AVVISA(NSKeyValueChangeInsertion, [NSIndexSet indexSetWithIndex:i], ((void (*)(id, SEL, id, NSUInteger))kvo_vero(s, c))(s, c, x, i)); }
static void kvo_togli(id s, SEL c, NSUInteger i) { AVVISA(NSKeyValueChangeRemoval, [NSIndexSet indexSetWithIndex:i], ((void (*)(id, SEL, NSUInteger))kvo_vero(s, c))(s, c, i)); }
static void kvo_cambia(id s, SEL c, NSUInteger i, id x) { AVVISA(NSKeyValueChangeReplacement, [NSIndexSet indexSetWithIndex:i], ((void (*)(id, SEL, NSUInteger, id))kvo_vero(s, c))(s, c, i, x)); }
static void kvo_mettine(id s, SEL c, id x, NSIndexSet *i) { AVVISA(NSKeyValueChangeInsertion, i, ((void (*)(id, SEL, id, id))kvo_vero(s, c))(s, c, x, i)); }
static void kvo_togline(id s, SEL c, NSIndexSet *i) { AVVISA(NSKeyValueChangeRemoval, i, ((void (*)(id, SEL, id))kvo_vero(s, c))(s, c, i)); }
static void (*osserva_vera)(id, SEL, NSString *);
static void kvo_osserva(id s, SEL c, NSString *chiave) {
    osserva_vera(s, c, chiave); if (![chiave length]) return;
    Class r = [s replacement], o = class_getSuperclass(r); NSString *X = [[[chiave substringToIndex:1] uppercaseString] stringByAppendingString:[chiave substringFromIndex:1]];
    struct { NSString *n; void *f; } v[] = { {[NSString stringWithFormat:@"insertObject:in%@AtIndex:", X], kvo_metti}, {[NSString stringWithFormat:@"removeObjectFrom%@AtIndex:", X], kvo_togli}, {[NSString stringWithFormat:@"replaceObjectIn%@AtIndex:withObject:", X], kvo_cambia},
        {[NSString stringWithFormat:@"insert%@:atIndexes:", X], kvo_mettine}, {[NSString stringWithFormat:@"remove%@AtIndexes:", X], kvo_togline} };
    for (int i = 0; i < 5; i++) { SEL q = NSSelectorFromString(v[i].n); Method m = class_getInstanceMethod(o, q); if (m && [kvo_chiave(q) isEqual:chiave]) class_addMethod(r, q, (IMP)v[i].f, method_getTypeEncoding(m)); }
}

// Un testo senza bordo misurato dal programma tiene conto dei due punti di margine per lato che ha sul Mac.
static NSSize (*misura_testo)(id, SEL);
static NSSize c_misura(NSTextFieldCell *s, SEL c) { NSSize m = misura_testo(s, c); if (![s isBezeled] && ![s isBordered]) m.width += [[s controlView] isKindOfClass:[NSTextField class]] ? 4 : 10; return m; }

void cocoa_tabelle(void) {
    Class t = [NSTableView class], o = [NSOutlineView class], n = [NSNib class]; void *x;
    SOST(t, @selector(superviewFrameChanged:), t_cambia, cambia_vera);
    SOST(NSClassFromString(@"GSKVOReplacement"), @selector(overrideSetterFor:), kvo_osserva, osserva_vera);
    SOST([NSTextFieldCell class], @selector(cellSize), c_misura, misura_testo);
    Class e = [NSArrayController class]; SOST(e, @selector(setFilterPredicate:), e_filtro, filtro_vero); SOST(e, @selector(setSortDescriptors:), e_ordine, ordine_vero); SOST(e, @selector(rearrangeObjects), e_rifai, rifai_vero);
    SOST([NSIndexSet class], @selector(initWithIndex:), i_nuovo, indice_vero);
    SOST(n, @selector(initWithCoder:), nib_leggi, nib_vero); SOST(t, @selector(initWithCoder:), tab_leggi, tab_vera); SOST(t, @selector(makeViewWithIdentifier:owner:), tab_crea, x);
    SOST(t, @selector(viewAtColumn:row:makeIfNecessary:), t_vista, vista_t); SOST(o, @selector(viewAtColumn:row:makeIfNecessary:), o_vista, vista_o);
    Class v = [NSSplitView class], i = [NSSplitViewItem class];
    SOST(v, @selector(adjustSubviews), s_regola, regola_vera); SOST(v, @selector(resizeSubviewsWithOldSize:), s_misura, misura_vera); SOST(v, @selector(isSubviewCollapsed:), s_raccolto, raccolto_vero);
    SOST(t, @selector(_drawCellViewRow:clipRect:), t_riga, riga_vera); Class r = [NSScrollView class];
    SOST(r, @selector(setContentInsets:), s_margini, x); SOST(r, @selector(contentInsets), s_leggi_margini, x); SOST(r, @selector(tile), s_piastra, piastra_vera); SOST(r, @selector(drawRect:), s_fondo, fondo_vero); SOST(r, @selector(hitTest:), s_colpo, colpo_vero);
    SOST(i, @selector(setCollapsed:), i_chiudi, x); SOST(i, @selector(isCollapsed), i_chiuso, x);
    SOST([NSSplitViewController class], @selector(loadView), divisa, divisa_vera);
}
