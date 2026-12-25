// Universal OS - componenti Mac: l'aspetto delle finestre dei programmi Mac, con i colori di Universal OS.
// Licenza: GPL 2 o successiva.
#import <AppKit/AppKit.h>
#import <GNUstepGUI/GSTheme.h>

@interface NSMenu (OSUTema) - (BOOL)_isMain; @end
@interface NSCell (OSUTema) - (NSColor *)bezelColor; @end

static NSColor *rgb(unsigned v) { return [NSColor colorWithCalibratedRed:(v >> 16 & 255) / 255. green:(v >> 8 & 255) / 255. blue:(v & 255) / 255. alpha:1]; }
#define FONDO    0xF4F6F9
#define BIANCO   0xFFFFFF
#define TESTO    0x16202C
#define TENUE    0x8A94A6
#define BORDO    0xC6CFDA
#define AZZURRO  0x2B95E5
#define CHIARO   0xDCEBFA
#define PREMUTO  0xE3E9F0

static NSBezierPath *tondo(NSRect r, double g) { double m = MIN(r.size.width, r.size.height) / 2; if (g > m) g = m; if (g < 0) g = 0; return [NSBezierPath bezierPathWithRoundedRect:r xRadius:g yRadius:g]; }
static void riquadro(NSRect r, double g, NSColor *dentro, NSColor *bordo) {
    r = NSInsetRect(r, .5, .5); if (r.size.width <= 0 || r.size.height <= 0) return;
    NSBezierPath *p = tondo(r, g); [p setLineWidth:1]; if (dentro) { [dentro set]; [p fill]; } if (bordo) { [bordo set]; [p stroke]; }
}

@interface OSUTema : GSTheme { NSColorList *lista; } @end
@implementation OSUTema

// GNUstep rimette il tema di base appena cambia una preferenza, se il nome non e' quello che si aspetta.
- (NSString *)name { return @"GNUstep"; }
// Niente freccia "Invio" dentro il pulsante principale: lo si riconosce dal colore.
- (void)setKeyEquivalent:(NSString *)k forButtonCell:(NSButtonCell *)c { }
- (NSColorList *)colors {
    if (lista) return lista;
    static const struct { NSString *n; unsigned c; } C[] = {
        { @"alternateSelectedControlColor", AZZURRO }, { @"alternateSelectedControlTextColor", BIANCO }, { @"controlBackgroundColor", BIANCO }, { @"controlColor", FONDO }, { @"controlDarkShadowColor", BORDO },
        { @"controlHighlightColor", FONDO }, { @"controlLightHighlightColor", BIANCO }, { @"controlShadowColor", BORDO }, { @"controlTextColor", TESTO }, { @"disabledControlTextColor", 0xA3ACB9 }, { @"gridColor", 0xE1E6EC },
        { @"headerColor", FONDO }, { @"headerTextColor", TESTO }, { @"highlightColor", BIANCO }, { @"keyboardFocusIndicatorColor", AZZURRO }, { @"knobColor", 0xB4BECB }, { @"labelColor", TESTO }, { @"quaternaryLabelColor", 0xC4CBD5 },
        { @"scrollBarColor", 0xEDF0F4 }, { @"secondaryLabelColor", 0x5C6878 }, { @"secondarySelectedControlColor", 0xDDE3EA }, { @"selectedControlColor", 0xB9DBF7 }, { @"selectedControlTextColor", TESTO }, { @"selectedKnobColor", TENUE },
        { @"selectedMenuItemColor", AZZURRO }, { @"selectedMenuItemTextColor", BIANCO }, { @"selectedTextBackgroundColor", 0xB9DBF7 }, { @"selectedTextColor", TESTO }, { @"shadowColor", 0x9AA5B4 }, { @"tertiaryLabelColor", TENUE },
        { @"textBackgroundColor", BIANCO }, { @"textColor", TESTO }, { @"toolTipColor", TESTO }, { @"toolTipTextColor", BIANCO }, { @"windowBackgroundColor", FONDO }, { @"windowFrameColor", BORDO }, { @"windowFrameTextColor", TESTO },
        { @"_sourceListBackgroundColor", 0xF0F3F7 }, { @"underPageBackgroundColor", 0xC9D0D9 }, { @"separatorColor", BORDO }, { @"placeholderTextColor", TENUE }, { @"linkColor", AZZURRO }, { @"controlAccentColor", AZZURRO }, { @"selectedContentBackgroundColor", AZZURRO }, { @"unemphasizedSelectedContentBackgroundColor", 0xDDE3EA },
        { @"rowBackgroundColor", BIANCO }, { @"alternateRowBackgroundColor", 0xF6F8FB }, { nil, 0 } };
    lista = [[NSColorList alloc] initWithName:@"System"];
    for (int i = 0; C[i].n; i++) [lista setColor:rgb(C[i].c) forKey:C[i].n];
    return lista;
}
- (NSColor *)colorNamed:(NSString *)n state:(GSThemeControlState)s {
    if ([n isEqualToString:@"highlightedTableRowBackgroundColor"]) return rgb(CHIARO);
    if ([n isEqualToString:@"tableHeaderTextColor"]) return rgb(0x5C6878);
    if ([n isEqualToString:@"menuBackgroundColor"] || [n isEqualToString:@"menuItemBackgroundColor"]) return rgb(BIANCO);
    if ([n isEqualToString:@"menuBarBackgroundColor"]) return rgb(FONDO);
    if ([n isEqualToString:@"menuBorderColor"] || [n isEqualToString:@"menuBarBorderColor"] || [n isEqualToString:@"toolbarBorderColor"]) return rgb(BORDO);
    if ([n isEqualToString:@"menuSeparatorColor"]) return rgb(0xE1E6EC);
    if ([n isEqualToString:@"toolbarBackgroundColor"]) return rgb(FONDO);
    return [super colorNamed:n state:s];
}

// ---------------- pulsanti ----------------

- (void)drawButton:(NSRect)f in:(NSCell *)c view:(NSView *)v style:(int)st state:(GSThemeControlState)s {
    BOOL giu = s == GSThemeHighlightedState || s == GSThemeHighlightedFirstResponderState, scelto = s == GSThemeSelectedState || s == GSThemeSelectedFirstResponderState, spento = s == GSThemeDisabledState;
    BOOL fuoco = s == GSThemeFirstResponderState || s == GSThemeHighlightedFirstResponderState || s == GSThemeSelectedFirstResponderState;
    NSColor *d = spento ? rgb(0xF0F2F5) : giu ? rgb(PREMUTO) : scelto ? rgb(CHIARO) : rgb(BIANCO), *b = scelto || fuoco ? rgb(AZZURRO) : spento ? rgb(0xDFE4EA) : rgb(BORDO);
    if (st == NSCircularBezelStyle || st == NSHelpButtonBezelStyle) {
        double l = MIN(f.size.width, f.size.height) - 2; NSRect r = NSMakeRect(NSMidX(f) - l / 2, NSMidY(f) - l / 2, l, l); riquadro(r, l / 2, d, b);
        if (st == NSHelpButtonBezelStyle) { NSDictionary *a = [NSDictionary dictionaryWithObjectsAndKeys:[NSFont boldSystemFontOfSize:12], NSFontAttributeName, rgb(AZZURRO), NSForegroundColorAttributeName, nil]; NSSize z = [@"?" sizeWithAttributes:a]; [@"?" drawAtPoint:NSMakePoint(NSMidX(f) - z.width / 2, NSMidY(f) - z.height / 2) withAttributes:a]; }
        return;
    }
    if (st == NSDisclosureBezelStyle) return;
    // I pulsanti di Aqua lasciano qualche punto vuoto attorno: si toglie qui, cosi' non si toccano fra loro.
    if ((st == NSRoundedBezelStyle || st == NSTexturedRoundedBezelStyle) && f.size.height > 26 && f.size.width > 40) f = NSInsetRect(f, 4, 3);
    // Il pulsante che risponde a Invio e' quello pieno.
    if (!spento && [c isKindOfClass:[NSButtonCell class]] && ![c isKindOfClass:[NSPopUpButtonCell class]] && [[(NSButtonCell *)c keyEquivalent] isEqualToString:@"\r"]) { d = giu ? rgb(0x1F7BC2) : rgb(0xBFE0FB); b = rgb(AZZURRO); }
    riquadro(f, f.size.height < 18 ? 4 : 6, d, b);
}
- (GSThemeMargins)buttonMarginsForCell:(NSCell *)c style:(int)st state:(GSThemeControlState)s { GSThemeMargins m = { 6, 6, 3, 3 }; m.left = m.right = 6; m.top = m.bottom = 3; return m; }
- (NSSize)buttonPushInOffsetForCell:(NSCell *)c { return NSZeroSize; }
- (void)drawFocusFrame:(NSRect)f view:(NSView *)v { NSBezierPath *p = tondo(NSInsetRect(f, .5, .5), 5); [[rgb(AZZURRO) colorWithAlphaComponent:.55] set]; [p setLineWidth:1]; [p stroke]; }
- (NSRect)drawButton:(NSRect)r withClip:(NSRect)clip { riquadro(r, 5, rgb(BIANCO), rgb(BORDO)); return NSInsetRect(r, 2, 2); }
- (NSRect)drawDarkButton:(NSRect)r withClip:(NSRect)clip { [rgb(FONDO) set]; NSRectFill(r); return NSInsetRect(r, 1, 1); }
- (void)drawRoundBezel:(NSRect)r withColor:(NSColor *)c { riquadro(r, 6, c, rgb(BORDO)); }
- (void)drawCircularBezel:(NSRect)r withColor:(NSColor *)c { riquadro(r, 99, c, rgb(BORDO)); }

// ---------------- campi e bordi ----------------

- (void)drawBorderType:(NSBorderType)t frame:(NSRect)f view:(NSView *)v {
    if (t == NSNoBorder) return;
    NSColor *dentro = nil; if (t == NSBezelBorder && [v isKindOfClass:[NSTextField class]]) dentro = [(NSTextField *)v isEditable] ? rgb(BIANCO) : rgb(0xF9FAFC);
    if (dentro) { [rgb(FONDO) set]; NSRectFill(f); riquadro(f, 5, dentro, rgb(BORDO)); return; }
    [rgb(BORDO) set]; NSFrameRect(f);
}
- (NSRect)drawWhiteBezel:(NSRect)r withClip:(NSRect)c { [rgb(BORDO) set]; NSFrameRect(r); return NSInsetRect(r, 1, 1); }
- (NSRect)drawGrayBezel:(NSRect)r withClip:(NSRect)c { riquadro(r, 4, rgb(0xE8ECF1), nil); return r; }
- (NSRect)drawGroove:(NSRect)r withClip:(NSRect)c { riquadro(r, 7, nil, rgb(0xD5DCE4)); return NSInsetRect(r, 2, 2); }
- (NSRect)drawLightButton:(NSRect)r withClip:(NSRect)c { riquadro(r, 4, rgb(BIANCO), rgb(BORDO)); return NSInsetRect(r, 1, 1); }

// ---------------- barre di scorrimento ----------------

- (float)defaultScrollerWidth { return 12; }
- (void)drawScrollerRect:(NSRect)rect inView:(NSView *)v hitPart:(NSScrollerPart)hit isHorizontal:(BOOL)oriz {
    NSScroller *s = (NSScroller *)v; [rgb(0xF7F9FB) set]; NSRectFill([v bounds]);
    if (![s isEnabled]) return;
    NSRect k = [s rectForPart:NSScrollerKnob]; if (NSIsEmptyRect(k)) return;
    k = oriz ? NSInsetRect(k, 1, 3) : NSInsetRect(k, 3, 1); [(hit == NSScrollerKnob ? rgb(TENUE) : rgb(0xBCC6D2)) set]; [tondo(k, 3) fill];
}
- (BOOL)scrollViewScrollersOverlapBorders { return NO; }

// ---------------- menu ----------------

- (BOOL)menuShouldShowIcon { return NO; }
// "Ctrl+s" diventa "Ctrl+S"; sul Mac una lettera gia' maiuscola vuol dire anche il tasto delle maiuscole.
- (NSString *)keyForKeyEquivalent:(NSString *)k {
    NSUInteger n = [k length]; if (n < 2) return k;
    NSString *su = [k substringToIndex:n - 1], *c = [k substringFromIndex:n - 1], *m = [[NSUserDefaults standardUserDefaults] stringForKey:@"GSShiftKeyString"];
    if (m && ![c isEqualToString:[c lowercaseString]] && [su hasSuffix:@"+"] && [su rangeOfString:m].length == 0) su = [su stringByAppendingString:m];
    return [su stringByAppendingString:[c uppercaseString]];
}
- (CGFloat)menuBarHeight { return 28; }
- (CGFloat)menuItemHeight { return 24; }
- (CGFloat)menuSeparatorHeight { return 9; }
- (CGFloat)menuItemBackgroundRadius { return 5; }
- (CGFloat)menuBorderRadius { return 0; }
- (CGFloat)menuSeparatorInset { return 10; }
- (NSColor *)menuBorderColorForEdge:(NSRectEdge)e isHorizontal:(BOOL)o { return !o || e == NSMinYEdge ? rgb(BORDO) : nil; }
- (void)drawBackgroundForMenuView:(NSMenuView *)m withFrame:(NSRect)b dirtyRect:(NSRect)d horizontal:(BOOL)o {
    [(o ? rgb(FONDO) : rgb(BIANCO)) set]; NSRectFill(NSIntersectionRect(b, d)); [rgb(BORDO) set];
    if (o) NSRectFill(NSMakeRect(b.origin.x, [m isFlipped] ? NSMaxY(b) - 1 : b.origin.y, b.size.width, 1)); else NSFrameRect(b);
}
- (BOOL)drawsBorderForMenuItemCell:(NSMenuItemCell *)c state:(GSThemeControlState)s isHorizontal:(BOOL)o { return NO; }
- (void)drawBorderAndBackgroundForMenuItemCell:(NSMenuItemCell *)c withFrame:(NSRect)f inView:(NSView *)v state:(GSThemeControlState)s isHorizontal:(BOOL)o {
    [(o ? rgb(FONDO) : rgb(BIANCO)) set]; NSRectFill(f);
    if (s != GSThemeSelectedState && s != GSThemeHighlightedState) return;
    [rgb(AZZURRO) set]; [tondo(o ? NSInsetRect(f, 1, 3) : NSInsetRect(f, 3, 1), 5) fill];
}

// ---------------- schede, intestazioni, avanzamento, cursori ----------------

- (CGFloat)tabHeightForType:(NSTabViewType)t { return t == NSTopTabsBezelBorder || t == NSBottomTabsBezelBorder ? 24 : 0; }
- (void)drawTabViewBezelRect:(NSRect)r tabViewType:(NSTabViewType)t inView:(NSView *)v { if (t == NSNoTabsNoBorder) return; if (t == NSNoTabsLineBorder) { [rgb(BORDO) set]; NSFrameRect(r); return; } riquadro(r, 7, rgb(0xFAFBFD), rgb(0xD5DCE4)); }
- (void)drawTabViewRect:(NSRect)rect inView:(NSView *)v withItems:(NSArray *)l selectedItem:(NSTabViewItem *)sel {
    NSTabView *tv = (NSTabView *)v; NSTabViewType t = [tv tabViewType]; NSRect b = [v bounds], a = [self tabViewBackgroundRectForBounds:b tabViewType:t];
    BOOL sopra = t == NSTopTabsBezelBorder; if (sopra) { a.origin.y -= 10; a.size.height += 10; } [self drawTabViewBezelRect:a tabViewType:t inView:v];
    if ((!sopra && t != NSBottomTabsBezelBorder) || ![l count]) return;
    // Etichette centrate in un comando a segmenti. GNUstep cerca il clic con il rettangolo che drawLabel: ricorda.
    double w = 0; for (NSTabViewItem *i in l) w += [i sizeOfLabel:[tv allowsTruncatedLabels]].width + 22;
    double x = b.origin.x + MAX(4, floor((b.size.width - w) / 2)), y = sopra ? b.origin.y + 1 : NSMaxY(b) - 23; NSRect tutto = NSMakeRect(x, y, w, 22);
    riquadro(tutto, 6, rgb(BIANCO), rgb(BORDO)); int n = 0;
    for (NSTabViewItem *i in l) {
        double q = [i sizeOfLabel:[tv allowsTruncatedLabels]].width + 22; NSRect r = NSMakeRect(x, y, q, 22);
        if ([i tabState] == NSSelectedTab) riquadro(r, 6, rgb(CHIARO), rgb(AZZURRO)); else if (n) { [rgb(0xE1E6EC) set]; NSRectFill(NSMakeRect(x, y + 5, 1, 12)); }
        [i drawLabel:[tv allowsTruncatedLabels] inRect:NSInsetRect(r, 11, 0)]; x += q; n++;
    }
}
- (void)drawTableHeaderCell:(NSTableHeaderCell *)c withFrame:(NSRect)f inView:(NSView *)v state:(GSThemeControlState)s {
    [(s == GSThemeHighlightedState ? rgb(CHIARO) : rgb(FONDO)) set]; NSRectFill(f); [rgb(0xDCE2E9) set];
    NSRectFill(NSMakeRect(f.origin.x, [v isFlipped] ? NSMaxY(f) - 1 : f.origin.y, f.size.width, 1)); NSRectFill(NSMakeRect(NSMaxX(f) - 1, f.origin.y + 4, 1, f.size.height - 8));
}
- (void)drawTableCornerView:(NSView *)v withClip:(NSRect)r { [rgb(FONDO) set]; NSRectFill(r); }
- (void)drawProgressIndicator:(NSProgressIndicator *)p withBounds:(NSRect)b withClip:(NSRect)c atCount:(int)n forValue:(double)val {
    if ([p style] == NSProgressIndicatorSpinningStyle) {
        double l = MIN(b.size.width, b.size.height) / 2 - 2; NSPoint o = NSMakePoint(NSMidX(b), NSMidY(b));
        for (int i = 0; i < 8; i++) { double a = (i + n) * M_PI / 4; [[rgb(0x5C6878) colorWithAlphaComponent:.15 + i * .1] set]; NSBezierPath *s = [NSBezierPath bezierPath]; [s setLineWidth:MAX(1.5, l / 5)]; [s setLineCapStyle:NSRoundLineCapStyle]; [s moveToPoint:NSMakePoint(o.x + cos(a) * l * .5, o.y + sin(a) * l * .5)]; [s lineToPoint:NSMakePoint(o.x + cos(a) * l, o.y + sin(a) * l)]; [s stroke]; }
        return;
    }
    BOOL alto = [p isVertical]; double sp = 6; NSRect t = alto ? NSMakeRect(NSMidX(b) - sp / 2, b.origin.y + 1, sp, b.size.height - 2) : NSMakeRect(b.origin.x + 1, NSMidY(b) - sp / 2, b.size.width - 2, sp);
    [rgb(0xDDE3EA) set]; [tondo(t, 3) fill]; NSRect q = t; double lungo = alto ? t.size.height : t.size.width, da = 0, l = lungo * MIN(1, MAX(0, val));
    if ([p isIndeterminate]) { l = lungo * .3; da = (lungo - l) * (.5 - .5 * cos(n * .12)); }
    if (alto) { q.size.height = l; q.origin.y += [p isFlipped] ? lungo - da - l : da; } else { q.size.width = l; q.origin.x += da; }
    if (l > 1) { [rgb(AZZURRO) set]; [tondo(q, 3) fill]; }
}
- (void)drawSliderBorderAndBackground:(NSBorderType)t frame:(NSRect)f inCell:(NSCell *)c isHorizontal:(BOOL)o { }
- (void)drawBarInside:(NSRect)r inCell:(NSCell *)c flipped:(BOOL)f {
    if ([(NSSliderCell *)c sliderType] != NSLinearSlider) return; BOOL o = r.size.width > r.size.height; [rgb(0xD5DCE4) set];
    [tondo(o ? NSMakeRect(r.origin.x + 2, NSMidY(r) - 2, r.size.width - 4, 4) : NSMakeRect(NSMidX(r) - 2, r.origin.y + 2, 4, r.size.height - 4), 2) fill];
}
- (void)drawSwitchInRect:(NSRect)r forState:(NSControlStateValue)s enabled:(BOOL)e {
    r = NSInsetRect(r, 3, 3); BOOL su = s == NSControlStateValueOn; [(su ? (e ? rgb(AZZURRO) : rgb(0xA9D3F4)) : rgb(0xCDD5DF)) set]; [tondo(r, 99) fill];
    double l = r.size.height - 4; [rgb(BIANCO) set]; [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(su ? NSMaxX(r) - l - 2 : r.origin.x + 2, r.origin.y + 2, l, l)] fill];
}
- (void)drawToolbarRect:(NSRect)r frame:(NSRect)f borderMask:(unsigned int)m { [rgb(FONDO) set]; NSRectFill(r); [rgb(0xDCE2E9) set]; NSRectFill(NSMakeRect(f.origin.x, f.origin.y, f.size.width, 1)); }
- (void)highlightTableViewSelectionInClipRect:(NSRect)c inView:(NSView *)v selectingColumns:(BOOL)k { [super highlightTableViewSelectionInClipRect:c inView:v selectingColumns:k]; }
@end

__attribute__((visibility("default"))) void cocoa_tema(void) { if (!getenv("OSU_MAC_TEMA_BASE")) [GSTheme setTheme:[[[OSUTema alloc] initWithBundle:[NSBundle bundleForClass:[GSTheme class]]] autorelease]]; }
