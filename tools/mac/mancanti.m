// Wolmuti OS - componenti Mac: nomi, pezzi di sistema e classi che i programmi recenti cercano all'avvio.
// I pezzi che qui non esistono rispondono come un Mac in cui mancano. Nessun codice di Apple. Licenza: GPL 2 o successiva.
#import <AppKit/AppKit.h>
#include <objc/runtime.h>
#include <math.h>
#include <time.h>
#define PUB __attribute__((visibility("default")))
#define N(x, v) PUB NSString *const x = @v;
N(kSecAttrAccount, "kSecAttrAccount") N(kSecAttrComment, "kSecAttrComment") N(kSecAttrLabel, "kSecAttrLabel") N(kSecAttrService, "kSecAttrService") N(kSecClass, "kSecClass")
N(kSecClassGenericPassword, "kSecClassGenericPassword") N(kSecMatchLimit, "kSecMatchLimit") N(kSecMatchLimitOne, "kSecMatchLimitOne") N(kSecReturnData, "kSecReturnData")
N(kSecValueData, "kSecValueData") N(NSAppleScriptErrorBriefMessage, "NSAppleScriptErrorBriefMessage") N(NSAppleScriptErrorMessage, "NSAppleScriptErrorMessage")
N(NSAppleScriptErrorNumber, "NSAppleScriptErrorNumber") N(NSMachErrorDomain, "NSMachErrorDomain") N(NSURLSessionDownloadTaskResumeData, "NSURLSessionDownloadTaskResumeData")
N(NSUndoManagerDidCloseUndoGroupNotification, "NSUndoManagerDidCloseUndoGroupNotification") N(NSApplicationLaunchIsDefaultLaunchKey, "NSApplicationLaunchIsDefaultLaunchKey")
N(NSAttributedStringBinding, "NSAttributedStringBinding") N(NSImageNameFolder, "NSFolder") N(NSImageNameRefreshFreestandingTemplate, "NSRefreshFreestandingTemplate")
N(NSImageNameRefreshTemplate, "NSRefreshTemplate") N(NSImageNameSmartBadgeTemplate, "NSSmartBadgeTemplate") N(NSImageNameStopProgressFreestandingTemplate, "NSStopProgressFreestandingTemplate")
N(NSImageNameStopProgressTemplate, "NSStopProgressTemplate") N(NSImageNameTouchBarAddTemplate, "NSTouchBarAddTemplate") N(NSImageNameTouchBarDeleteTemplate, "NSTouchBarDeleteTemplate")
N(NSImageNameTouchBarEnterFullScreenTemplate, "NSTouchBarEnterFullScreenTemplate") N(NSImageNameTouchBarNewFolderTemplate, "NSTouchBarNewFolderTemplate")
N(NSImageNameTouchBarQuickLookTemplate, "NSTouchBarQuickLookTemplate") N(NSImageNameTouchBarSlideshowTemplate, "NSTouchBarSlideshowTemplate") N(NSPasteboardNameDrag, "NSDragPboard")
N(NSPasteboardNameFind, "NSFindPboard") N(NSPasteboardTypeFileURL, "public.file-url") N(NSPasteboardTypeURL, "public.url")
N(NSPasteboardURLReadingContentsConformToTypesKey, "NSPasteboardURLReadingContentsConformToTypesKey") N(NSPasteboardURLReadingFileURLsOnlyKey, "NSPasteboardURLReadingFileURLsOnlyKey")
N(NSSharingServiceNameComposeEmail, "NSSharingServiceNameComposeEmail") N(NSTableViewRowViewKey, "NSTableViewRowViewKey")
N(NSTouchBarItemIdentifierFixedSpaceLarge, "NSTouchBarItemIdentifierFixedSpaceLarge") N(NSTouchBarItemIdentifierFixedSpaceSmall, "NSTouchBarItemIdentifierFixedSpaceSmall")
N(NSTouchBarItemIdentifierFlexibleSpace, "NSTouchBarItemIdentifierFlexibleSpace") N(NSViewDidUpdateTrackingAreasNotification, "NSViewDidUpdateTrackingAreasNotification")
N(NSWebArchiveTextDocumentType, "NSWebArchiveTextDocumentType") N(kCFBundleIdentifierKey, "CFBundleIdentifier") N(kCFBundleNameKey, "CFBundleName") N(kCFBundleVersionKey, "CFBundleVersion")
N(kCFRunLoopCommonModes, "kCFRunLoopCommonModes") N(kCFRunLoopDefaultMode, "NSDefaultRunLoopMode") N(kCGColorSpaceGenericRGB, "kCGColorSpaceGenericRGB") N(kCGColorSpaceSRGB, "kCGColorSpaceSRGB")
N(kCIAttributeClass, "kCIAttributeClass") N(kCIAttributeMax, "kCIAttributeMax") N(kCIAttributeMin, "kCIAttributeMin") N(kCIAttributeType, "kCIAttributeType")
N(kCIAttributeTypeBoolean, "kCIAttributeTypeBoolean") N(kCIAttributeTypeDistance, "kCIAttributeTypeDistance") N(kCIAttributeTypePosition, "kCIAttributeTypePosition")
N(kCIAttributeTypeRectangle, "kCIAttributeTypeRectangle") N(kCICategoryTransition, "kCICategoryTransition") N(kCIInputAngleKey, "inputAngle") N(kCIInputCenterKey, "inputCenter")
N(kCIInputExtentKey, "inputExtent") N(kCIInputImageKey, "inputImage") N(kCIInputShadingImageKey, "inputShadingImage") N(kCIInputTargetImageKey, "inputTargetImage") N(kCIInputTimeKey, "inputTime")
N(kUTTagClassFilenameExtension, "public.filename-extension") N(kUTTagClassMIMEType, "public.mime-type") N(kUTTagClassNSPboardType, "com.apple.nspboard-type")
N(kUTTypeApplication, "com.apple.application") N(kUTTypeData, "public.data") N(kUTTypeFolder, "public.folder") N(kUTTypeTIFF, "public.tiff")
N(kCGImageSourceTypeIdentifierHint, "kCGImageSourceTypeIdentifierHint") N(kCAFilterLinear, "kCAFilterLinear") N(kCAGravityCenter, "kCAGravityCenter") N(kCAGravityResize, "kCAGravityResize")
N(kCAGravityResizeAspect, "kCAGravityResizeAspect") N(kCAGravityResizeAspectFill, "kCAGravityResizeAspectFill") N(kCALineCapButt, "kCALineCapButt") N(kCALineCapRound, "kCALineCapRound")
N(kCALineJoinRound, "kCALineJoinRound") N(kCAMediaTimingFunctionDefault, "kCAMediaTimingFunctionDefault") N(kCAMediaTimingFunctionEaseInEaseOut, "kCAMediaTimingFunctionEaseInEaseOut")
N(kCFPreferencesAnyHost, "kCFPreferencesAnyHost") N(kCFPreferencesCurrentUser, "kCFPreferencesCurrentUser") N(kUTTypeBundle, "com.apple.bundle") N(kUTTypePNG, "public.png")
N(kCGImagePropertyPixelHeight, "kCGImagePropertyPixelHeight") N(kCGImagePropertyPixelWidth, "kCGImagePropertyPixelWidth") N(kSMDomainSystemLaunchd, "kSMDomainSystemLaunchd")
N(kSMDomainUserLaunchd, "kSMDomainUserLaunchd")
PUB const double NSFoundationVersionNumber = 1677.104;

// ---------------- pezzi di sistema assenti ----------------
#define ZERO(n) PUB long n(void *a, ...) { return 0; }
#define ERRORE(n, e) PUB int n(void *a, ...) { return e; }
ZERO(CGDisplayMirrorsDisplay) ZERO(CGDisplayPrimaryDisplay) ZERO(CGEventGetIntegerValueField) ZERO(CGWindowListCreateImage) ZERO(CFURLCreateBookmarkDataFromAliasRecord) ZERO(CFURLCreateFromFSRef) ZERO(CFBundleGetFunctionPointerForName) ZERO(CFUUIDGetConstantUUIDWithBytes)
ZERO(FSEventStreamCreate) ZERO(FSEventStreamInvalidate) ZERO(FSEventStreamRelease) ZERO(FSEventStreamScheduleWithRunLoop) ZERO(FSEventStreamStart) ZERO(FSEventStreamStop) ZERO(IOObjectRetain) ZERO(IOIteratorNext) ZERO(IONotificationPortCreate) ZERO(IONotificationPortDestroy) ZERO(IONotificationPortGetRunLoopSource)
ZERO(IORegistryEntryCreateCFProperty) ZERO(IORegistryEntryFromPath) ZERO(IORegistryGetRootEntry) ZERO(IOServiceGetMatchingService) ZERO(IOServiceMatching) ZERO(IOPMCopyAssertionsByProcess) ZERO(MTLCreateSystemDefaultDevice) ZERO(SMJobRemove) ZERO(SMJobSubmit) ZERO(SCDynamicStoreCopyConsoleUser) ZERO(_os_log_error_impl) ZERO(AuthorizationFree)
ERRORE(IOCreatePlugInInterfaceForService, 0xE00002C7) ERRORE(IODestroyPlugInInterface, 0xE00002C7) ERRORE(IOMasterPort, 0xE00002C7) ERRORE(IORegistryEntrySetCFProperty, 0xE00002C7) ERRORE(IOServiceAddInterestNotification, 0xE00002C7) ERRORE(IOServiceAddMatchingNotification, 0xE00002C7)
ERRORE(FSFindFolder, -43) ERRORE(FSResolveAliasWithMountFlags, -43) ERRORE(AuthorizationCreate, -60005) ERRORE(AuthorizationCopyRights, -60005) ERRORE(AuthorizationRightGet, -60005) ERRORE(AuthorizationRightSet, -60005) ERRORE(SecCodeCopyDesignatedRequirement, -67062) ERRORE(SecStaticCodeCreateWithPath, -67062)
// Il portachiavi non c'e': niente password salvate, ne' lette.
ERRORE(SecItemAdd, -25291) ERRORE(SecItemCopyMatching, -25300) ERRORE(SecItemUpdate, -25291) ERRORE(SecItemDelete, -25300)
PUB id SecCopyErrorMessageString(int e, void *r) { return [@"Portachiavi non disponibile" retain]; }
PUB double CGEventSourceSecondsSinceLastEventType(int a, int b) { return 0; } PUB long CFErrorGetCode(NSError *e) { return [e code]; }
#undef NSIntersectionRange
PUB NSRange cocoa_intersezione(NSRange a, NSRange b) __asm__("NSIntersectionRange");
PUB NSRange cocoa_intersezione(NSRange a, NSRange b) { unsigned long i = MAX(a.location, b.location), j = MIN(NSMaxRange(a), NSMaxRange(b)); return j > i ? NSMakeRange(i, j - i) : NSMakeRange(0, 0); }
// Blocchi di memoria spostabili del vecchio Mac: qui stanno fermi.
PUB void **NewHandle(long n) { void **h = malloc(2 * sizeof(void *)); h[0] = calloc(1, n > 0 ? n : 1); ((long *)h)[1] = n; return h; } PUB void DisposeHandle(void **h) { if (h) { free(h[0]); free(h); } } PUB long GetHandleSize(void **h) { return h ? ((long *)h)[1] : 0; } ZERO(HGetState) ZERO(HLock) ZERO(HSetState) ZERO(HUnlock)

// ---------------- sorgenti di dispatch: funzionano i timer ----------------
PUB const char _dispatch_source_type_timer[64] = "t", _dispatch_source_type_vnode[64] = "v", _dispatch_source_type_read[64] = "r", _dispatch_source_type_signal[64] = "s";
@interface OSUFonte : NSObject { @public BOOL timer, viva; id evento, fine; NSTimer *t; double fra, ogni; } @end
@implementation OSUFonte
- (void)scatta:(id)x { if (evento) (*(void (**)(id))((char *)evento + 16))(evento); }
- (void)parti { if (!viva || !timer || t) return; t = [[NSTimer alloc] initWithFireDate:[NSDate dateWithTimeIntervalSinceNow:fra] interval:ogni > 0 ? ogni : 1e9 target:self selector:@selector(scatta:) userInfo:nil repeats:ogni > 0]; [[NSRunLoop mainRunLoop] addTimer:t forMode:NSRunLoopCommonModes]; }
- (void)ferma { [t invalidate]; [t release]; t = nil; } - (void)dealloc { [evento release]; [fine release]; [super dealloc]; }
@end
static double ora_ns(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e9 + t.tv_nsec; }
PUB id dispatch_source_create(const void *tipo, unsigned long h, unsigned long m, id q) { OSUFonte *f = [OSUFonte new]; f->timer = tipo == _dispatch_source_type_timer; return f; }
PUB void dispatch_source_set_event_handler(OSUFonte *f, id b) { [f->evento release]; f->evento = [b copy]; } PUB void dispatch_source_set_cancel_handler(OSUFonte *f, id b) { [f->fine release]; f->fine = [b copy]; } PUB unsigned long dispatch_source_get_data(OSUFonte *f) { return 0; }
PUB unsigned long dispatch_walltime(const void *w, long d) { return ora_ns() + d; }
PUB void dispatch_source_set_timer(OSUFonte *f, unsigned long da, unsigned long ogni, unsigned long margine) { f->fra = da ? fmax(0, (da - ora_ns()) / 1e9) : 0; f->ogni = ogni >= 1ul << 62 ? 0 : ogni / 1e9; [f ferma]; [f parti]; }
PUB void dispatch_resume(id o) { if ([o isKindOfClass:[OSUFonte class]]) { ((OSUFonte *)o)->viva = YES; [o parti]; } } PUB void dispatch_suspend(id o) { if ([o isKindOfClass:[OSUFonte class]]) { ((OSUFonte *)o)->viva = NO; [o ferma]; } }
PUB void dispatch_source_cancel(OSUFonte *f) { dispatch_suspend(f); f->timer = NO; if (f->fine) (*(void (**)(id))((char *)f->fine + 16))(f->fine); }
PUB id dispatch_block_create(unsigned long o, id b) { return [b copy]; } PUB void dispatch_block_cancel(id b) { }

// ---------------- classi ----------------
// I livelli di QuartzCore tengono i loro valori; a disegnare e' la vista.
@interface CALayer : NSObject { NSMutableDictionary *v; } @end
@implementation CALayer
+ (id)layer { return [[self new] autorelease]; } - (id)init { v = [NSMutableDictionary new]; return self; } - (void)dealloc { [v release]; [super dealloc]; }
- (id)valueForUndefinedKey:(NSString *)k { return [v objectForKey:k]; } - (void)setValue:(id)x forUndefinedKey:(NSString *)k { if (x) [v setObject:x forKey:k]; else [v removeObjectForKey:k]; }
#define RETT(g, S) - (NSRect)g { return [[v objectForKey:@#g] rectValue]; } - (void)S:(NSRect)r { [v setObject:[NSValue valueWithRect:r] forKey:@#g]; }
#define OGG(g, S) - (id)g { return [v objectForKey:@#g]; } - (void)S:(id)x { if (x) [v setObject:x forKey:@#g]; else [v removeObjectForKey:@#g]; }
#define NUM(g, S) - (double)g { return [[v objectForKey:@#g] doubleValue]; } - (void)S:(double)x { [v setObject:[NSNumber numberWithDouble:x] forKey:@#g]; }
#define SINO(g, S) - (BOOL)g { return [[v objectForKey:@#g] boolValue]; } - (void)S:(BOOL)x { [v setObject:[NSNumber numberWithBool:x] forKey:@#g]; }
#define PUNTO(g, S) - (NSPoint)g { return [[v objectForKey:@#g] pointValue]; } - (void)S:(NSPoint)x { [v setObject:[NSValue valueWithPoint:x] forKey:@#g]; }
RETT(frame, setFrame) RETT(bounds, setBounds) RETT(contentsRect, setContentsRect) PUNTO(position, setPosition) PUNTO(anchorPoint, setAnchorPoint) OGG(contents, setContents) OGG(delegate, setDelegate) OGG(filters, setFilters) OGG(mask, setMask) OGG(backgroundColor, setBackgroundColor) OGG(borderColor, setBorderColor) OGG(contentsGravity, setContentsGravity) OGG(actions, setActions) OGG(name, setName) OGG(compositingFilter, setCompositingFilter) OGG(magnificationFilter, setMagnificationFilter) OGG(minificationFilter, setMinificationFilter) OGG(path, setPath) OGG(fillColor, setFillColor) OGG(strokeColor, setStrokeColor) OGG(lineCap, setLineCap) OGG(lineJoin, setLineJoin) OGG(lineDashPattern, setLineDashPattern)
NUM(cornerRadius, setCornerRadius) NUM(borderWidth, setBorderWidth) NUM(contentsScale, setContentsScale) NUM(zPosition, setZPosition) NUM(lineWidth, setLineWidth) NUM(speed, setSpeed) NUM(opacity_, setOpacity_) SINO(hidden, setHidden) SINO(masksToBounds, setMasksToBounds) SINO(opaque, setOpaque) SINO(geometryFlipped, setGeometryFlipped) SINO(needsDisplayOnBoundsChange, setNeedsDisplayOnBoundsChange) - (BOOL)isHidden { return [self hidden]; } - (BOOL)isOpaque { return [self opaque]; }
- (float)opacity { return 1; } - (void)setOpacity:(float)f { } - (unsigned)autoresizingMask { return 0; } - (void)setAutoresizingMask:(unsigned)m { } - (NSArray *)sublayers { return [v objectForKey:@"sotto"]; } - (void)addSublayer:(id)l { NSMutableArray *a = [v objectForKey:@"sotto"]; if (!a) [v setObject:a = [NSMutableArray array] forKey:@"sotto"]; [a addObject:l]; } - (void)insertSublayer:(id)l atIndex:(unsigned)i { [self addSublayer:l]; } - (void)removeFromSuperlayer { } - (id)superlayer { return nil; }
- (void)setNeedsDisplay { } - (void)setNeedsDisplayInRect:(NSRect)r { } - (void)display { } - (void)displayIfNeeded { } - (void)setNeedsLayout { } - (void)layoutIfNeeded { } - (void)addAnimation:(id)a forKey:(id)k { } - (void)removeAnimationForKey:(id)k { } - (void)removeAllAnimations { } - (id)animationForKey:(id)k { return nil; } - (void)scrollRectToVisible:(NSRect)r { } - (void)setAffineTransform:(NSAffineTransformStruct)t { }
@end
@interface CAShapeLayer : CALayer @end
@implementation CAShapeLayer @end
@interface CAAnimation : CALayer @end
@implementation CAAnimation + (id)animation { return [self layer]; } + (id)animationWithKeyPath:(id)k { return [self layer]; } NUM(duration, setDuration) OGG(timingFunction, setTimingFunction) OGG(fromValue, setFromValue) OGG(toValue, setToValue) OGG(type, setType) OGG(subtype, setSubtype) OGG(filter, setFilter) SINO(removedOnCompletion, setRemovedOnCompletion) @end
@interface CABasicAnimation : CAAnimation @end
@implementation CABasicAnimation @end
@interface CATransition : CAAnimation @end
@implementation CATransition @end
@interface CAMediaTimingFunction : NSObject @end
@implementation CAMediaTimingFunction + (id)functionWithName:(id)n { return [[self new] autorelease]; } + (id)functionWithControlPoints:(float)a :(float)b :(float)c :(float)d { return [[self new] autorelease]; } @end
@interface CATransaction : NSObject @end
@implementation CATransaction + (void)begin { } + (void)commit { } + (void)flush { } + (void)setDisableActions:(BOOL)b { } + (void)setAnimationDuration:(double)d { } + (void)setCompletionBlock:(id)b { if (b) (*(void (**)(id))((char *)b + 16))(b); } @end

// Senza filtri d'immagine: chi li chiede riceve "nil", come per un filtro che manca.
@interface CIFilter : NSObject @end
@implementation CIFilter + (id)filterWithName:(id)n { return nil; } + (id)filterWithName:(id)n keysAndValues:(id)k, ... { return nil; } + (id)filterWithName:(id)n withInputParameters:(id)d { return nil; } + (NSArray *)filterNamesInCategory:(id)c { return [NSArray array]; } + (NSArray *)filterNamesInCategories:(id)c { return [NSArray array]; } + (void)registerFilterName:(id)n constructor:(id)c classAttributes:(id)a { } + (id)localizedNameForFilterName:(id)n { return n; } @end
#define VUOTA(C, M) @interface C : M @end @implementation C @end
VUOTA(CIImage, NSObject) VUOTA(CIContext, NSObject) VUOTA(CIPlugIn, NSObject) VUOTA(NSURLSessionConfiguration, NSObject)
@interface CIVector : NSObject { double x, y, z, w; } @end
@implementation CIVector + (id)vectorWithX:(double)a Y:(double)b Z:(double)c W:(double)d { CIVector *q = [[self new] autorelease]; q->x = a; q->y = b; q->z = c; q->w = d; return q; } + (id)vectorWithX:(double)a Y:(double)b { return [self vectorWithX:a Y:b Z:0 W:0]; } + (id)vectorWithCGRect:(NSRect)r { return [self vectorWithX:r.origin.x Y:r.origin.y Z:r.size.width W:r.size.height]; } - (double)X { return x; } - (double)Y { return y; } - (double)Z { return z; } - (double)W { return w; } @end
@interface CIColor : NSObject { double r, g, b, a; } @end
@implementation CIColor + (id)colorWithRed:(double)r green:(double)g blue:(double)b alpha:(double)a { CIColor *c = [[self new] autorelease]; c->r = r; c->g = g; c->b = b; c->a = a; return c; } + (id)colorWithRed:(double)r green:(double)g blue:(double)b { return [self colorWithRed:r green:g blue:b alpha:1]; } - (id)initWithColor:(NSColor *)c { c = [c colorUsingColorSpaceName:NSCalibratedRGBColorSpace]; r = [c redComponent]; g = [c greenComponent]; b = [c blueComponent]; a = [c alphaComponent]; return self; } - (double)red { return r; } - (double)green { return g; } - (double)blue { return b; } - (double)alpha { return a; } @end
@interface NSSearchToolbarItem : NSToolbarItem { NSSearchField *campo; } @end
@implementation NSSearchToolbarItem - (NSSearchField *)searchField { if (!campo) { campo = [[NSSearchField alloc] initWithFrame:NSMakeRect(0, 0, 160, 22)]; [self setView:campo]; [self setMinSize:NSMakeSize(100, 22)]; [self setMaxSize:NSMakeSize(220, 22)]; } return campo; } - (void)setSearchField:(NSSearchField *)f { [f retain]; [campo release]; campo = f; [self setView:f]; } - (void)dealloc { [campo release]; [super dealloc]; } @end
// L'anteprima rapida non c'e'.
@interface QLPreviewPanel : NSPanel @end
@implementation QLPreviewPanel + (id)sharedPreviewPanel { return nil; } + (BOOL)sharedPreviewPanelExists { return NO; } @end

// Un menu cambiato dal suo delegato durante menuNeedsUpdate: non va aggiornato di nuovo da capo.
#define MENU_IN_CORSO 32
static id menu_in_corso[MENU_IN_CORSO]; static int menu_quanti;
static void (*menu_vero)(id, SEL);
static void menu_aggiorna(id s, SEL c) {
    int i; for (i = 0; i < menu_quanti; i++) if (menu_in_corso[i] == s) return;
    if (menu_quanti == MENU_IN_CORSO) return;
    menu_in_corso[menu_quanti++] = s;
    @try { menu_vero(s, c); } @finally { menu_quanti--; }
}
// Su macOS si possono convertire coordinate fra viste non ancora (o non piu') nella stessa finestra; GNUstep si ferma.
static NSRect (*conv_rect_fromView_vero)(id, SEL, NSRect, NSView *);
static NSRect conv_rect_fromView(NSView *s, SEL c, NSRect r, NSView *v) { return v && v != s && [v window] != [s window] ? [s convertRect:[v convertRect:r toView:nil] fromView:nil] : conv_rect_fromView_vero(s, c, r, v); }
static NSRect (*conv_rect_toView_vero)(id, SEL, NSRect, NSView *);
static NSRect conv_rect_toView(NSView *s, SEL c, NSRect r, NSView *v) { return v && v != s && [v window] != [s window] ? [v convertRect:[s convertRect:r toView:nil] fromView:nil] : conv_rect_toView_vero(s, c, r, v); }
static NSPoint (*conv_point_fromView_vero)(id, SEL, NSPoint, NSView *);
static NSPoint conv_point_fromView(NSView *s, SEL c, NSPoint r, NSView *v) { return v && v != s && [v window] != [s window] ? [s convertPoint:[v convertPoint:r toView:nil] fromView:nil] : conv_point_fromView_vero(s, c, r, v); }
static NSPoint (*conv_point_toView_vero)(id, SEL, NSPoint, NSView *);
static NSPoint conv_point_toView(NSView *s, SEL c, NSPoint r, NSView *v) { return v && v != s && [v window] != [s window] ? [v convertPoint:[s convertPoint:r toView:nil] fromView:nil] : conv_point_toView_vero(s, c, r, v); }
static NSSize (*conv_size_fromView_vero)(id, SEL, NSSize, NSView *);
static NSSize conv_size_fromView(NSView *s, SEL c, NSSize r, NSView *v) { return v && v != s && [v window] != [s window] ? [s convertSize:[v convertSize:r toView:nil] fromView:nil] : conv_size_fromView_vero(s, c, r, v); }
static NSSize (*conv_size_toView_vero)(id, SEL, NSSize, NSView *);
static NSSize conv_size_toView(NSView *s, SEL c, NSSize r, NSView *v) { return v && v != s && [v window] != [s window] ? [v convertSize:[s convertSize:r toView:nil] fromView:nil] : conv_size_toView_vero(s, c, r, v); }
void cocoa_menu(void) {
    Method m;
    m = class_getInstanceMethod([NSView class], @selector(convertRect:fromView:)); conv_rect_fromView_vero = (void *)method_setImplementation(m, (IMP)conv_rect_fromView);
    m = class_getInstanceMethod([NSView class], @selector(convertRect:toView:)); conv_rect_toView_vero = (void *)method_setImplementation(m, (IMP)conv_rect_toView);
    m = class_getInstanceMethod([NSView class], @selector(convertPoint:fromView:)); conv_point_fromView_vero = (void *)method_setImplementation(m, (IMP)conv_point_fromView);
    m = class_getInstanceMethod([NSView class], @selector(convertPoint:toView:)); conv_point_toView_vero = (void *)method_setImplementation(m, (IMP)conv_point_toView);
    m = class_getInstanceMethod([NSView class], @selector(convertSize:fromView:)); conv_size_fromView_vero = (void *)method_setImplementation(m, (IMP)conv_size_fromView);
    m = class_getInstanceMethod([NSView class], @selector(convertSize:toView:)); conv_size_toView_vero = (void *)method_setImplementation(m, (IMP)conv_size_toView);
    menu_vero = (void *)class_replaceMethod([NSMenu class], sel_registerName("_updateMenuWithDelegate"), (IMP)menu_aggiorna, "v@:"); }

// L'archivio "sicuro" dei macOS recenti: qui e' lo stesso archivio a chiavi di sempre.
@implementation NSKeyedArchiver (OSUSicuro)
- (id)initRequiringSecureCoding:(BOOL)s { return [self initForWritingWithMutableData:[NSMutableData data]]; }
- (NSData *)encodedData { [self finishEncoding]; NSMutableData *d = nil; object_getInstanceVariable(self, "_data", (void **)&d); return d; }
- (void)setRequiresSecureCoding:(BOOL)s {}
- (BOOL)requiresSecureCoding { return NO; }
@end
@implementation NSKeyedUnarchiver (OSUSicuro)
- (id)initForReadingFromData:(NSData *)d error:(NSError **)e {
    if (e) *e = nil;
    @try { return [self initForReadingWithData:d]; } @catch (id x) { if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:4864 userInfo:nil]; return nil; }
}
+ (id)unarchivedObjectOfClasses:(NSSet *)c fromData:(NSData *)d error:(NSError **)e {
    if (e) *e = nil;
    @try { return d ? [self unarchiveObjectWithData:d] : nil; } @catch (id x) { if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:4864 userInfo:nil]; return nil; }
}
+ (id)unarchivedObjectOfClass:(Class)c fromData:(NSData *)d error:(NSError **)e { return [self unarchivedObjectOfClasses:nil fromData:d error:e]; }
- (void)setRequiresSecureCoding:(BOOL)s {}
- (BOOL)requiresSecureCoding { return NO; }
@end

// Numeri, elenchi e dizionari costanti scritti dal compilatore dentro il programma (Xcode 13 e seguenti):
// oggetti gia' pronti nel file, con una forma fissa. Non si contano e non si liberano.
#define ETERNO - (id)retain { return self; } - (oneway void)release {} - (id)autorelease { return self; } - (NSUInteger)retainCount { return UINT_MAX; } \
    - (void)dealloc { if (0) [super dealloc]; } - (id)copyWithZone:(NSZone *)z { return self; }
@interface NSConstantIntegerNumber : NSNumber { @public const char *osu_tipo; long long osu_v; } @end
@implementation NSConstantIntegerNumber
ETERNO
- (const char *)objCType { return osu_tipo && *osu_tipo ? osu_tipo : "q"; }
- (void)getValue:(void *)p {
    switch (*[self objCType]) { case 'c': case 'C': case 'B': *(char *)p = osu_v; break; case 's': case 'S': *(short *)p = osu_v; break; case 'i': case 'I': *(int *)p = osu_v; break; default: *(long long *)p = osu_v; }
}
- (BOOL)boolValue { return osu_v != 0; } - (char)charValue { return osu_v; } - (unsigned char)unsignedCharValue { return osu_v; }
- (short)shortValue { return osu_v; } - (unsigned short)unsignedShortValue { return osu_v; } - (int)intValue { return osu_v; } - (unsigned)unsignedIntValue { return osu_v; }
- (long)longValue { return osu_v; } - (unsigned long)unsignedLongValue { return osu_v; } - (long long)longLongValue { return osu_v; } - (unsigned long long)unsignedLongLongValue { return osu_v; }
- (NSInteger)integerValue { return osu_v; } - (NSUInteger)unsignedIntegerValue { return osu_v; }
- (float)floatValue { return osu_v; } - (double)doubleValue { return osu_v; }
- (NSString *)descriptionWithLocale:(id)l { return [NSString stringWithFormat:@"%lld", osu_v]; }
- (NSUInteger)hash { return (NSUInteger)osu_v; }
- (BOOL)isEqualToNumber:(NSNumber *)n { return n && [n doubleValue] == (double)osu_v; }
- (NSComparisonResult)compare:(NSNumber *)n { double a = osu_v, b = [n doubleValue]; return a < b ? NSOrderedAscending : a > b ? NSOrderedDescending : NSOrderedSame; }
@end
#define VIRGOLA(Nome, tipo, lettera) \
@interface Nome : NSNumber { @public tipo osu_v; } @end \
@implementation Nome \
ETERNO \
- (const char *)objCType { return lettera; } - (void)getValue:(void *)p { *(tipo *)p = osu_v; } \
- (BOOL)boolValue { return osu_v != 0; } - (char)charValue { return osu_v; } - (unsigned char)unsignedCharValue { return osu_v; } \
- (short)shortValue { return osu_v; } - (unsigned short)unsignedShortValue { return osu_v; } - (int)intValue { return osu_v; } - (unsigned)unsignedIntValue { return osu_v; } \
- (long)longValue { return osu_v; } - (unsigned long)unsignedLongValue { return osu_v; } - (long long)longLongValue { return osu_v; } - (unsigned long long)unsignedLongLongValue { return osu_v; } \
- (NSInteger)integerValue { return osu_v; } - (NSUInteger)unsignedIntegerValue { return osu_v; } - (float)floatValue { return osu_v; } - (double)doubleValue { return osu_v; } \
- (NSString *)descriptionWithLocale:(id)l { return [NSString stringWithFormat:@"%g", (double)osu_v]; } - (NSUInteger)hash { return (NSUInteger)(long long)osu_v; } \
- (BOOL)isEqualToNumber:(NSNumber *)n { return n && [n doubleValue] == (double)osu_v; } \
- (NSComparisonResult)compare:(NSNumber *)n { double a = osu_v, b = [n doubleValue]; return a < b ? NSOrderedAscending : a > b ? NSOrderedDescending : NSOrderedSame; } \
@end
VIRGOLA(NSConstantFloatNumber, float, "f")
VIRGOLA(NSConstantDoubleNumber, double, "d")
@interface NSConstantArray : NSArray { @public NSUInteger osu_n; id *osu_o; } @end
@implementation NSConstantArray
ETERNO
- (NSUInteger)count { return osu_n; }
- (id)objectAtIndex:(NSUInteger)i { if (i >= osu_n) [NSException raise:NSRangeException format:@"index %lu beyond bounds (%lu)", (unsigned long)i, (unsigned long)osu_n]; return osu_o[i]; }
@end
@interface NSConstantDictionary : NSDictionary { @public NSUInteger osu_opz, osu_n; id *osu_k, *osu_o; } @end
@implementation NSConstantDictionary
ETERNO
- (NSUInteger)count { return osu_n; }
- (id)objectForKey:(id)k { if (k) for (NSUInteger i = 0; i < osu_n; i++) if (osu_k[i] == k || [osu_k[i] isEqual:k]) return osu_o[i]; return nil; }
- (NSEnumerator *)keyEnumerator { return [[NSArray arrayWithObjects:osu_k count:osu_n] objectEnumerator]; }
- (NSEnumerator *)objectEnumerator { return [[NSArray arrayWithObjects:osu_o count:osu_n] objectEnumerator]; }
@end

// CFSTR() quando il compilatore non prepara la stringa nel programma (Free Pascal): una sola per ogni testo, per sempre.
PUB id __CFStringMakeConstantString(const char *s) {
    static NSMutableDictionary *t; static NSLock *l;
    if (!s) return nil;
    @synchronized([NSString class]) {
        if (!t) t = [NSMutableDictionary new];
        NSString *k = [NSString stringWithUTF8String:s]; if (!k) k = [NSString stringWithCString:s encoding:NSISOLatin1StringEncoding];
        id v = [t objectForKey:k]; if (!v) { [t setObject:k forKey:k]; v = k; }
        return v;
    }
}

// HIShape (le regioni di Carbon che usa ancora Lazarus): un elenco di rettangoli.
@interface OSUForma : NSObject { @public NSRect *r; int n; } @end
@implementation OSUForma
- (void)dealloc { free(r); [super dealloc]; }
@end
static OSUForma *fo_nuova(void) { return [OSUForma new]; }
static void fo_piu(OSUForma *f, NSRect q) { if (!f || NSIsEmptyRect(q)) return; f->r = realloc(f->r, (f->n + 1) * sizeof(NSRect)); f->r[f->n++] = q; }
static void fo_copia(OSUForma *a, OSUForma *da) { for (int i = 0; da && i < da->n; i++) fo_piu(a, da->r[i]); }
PUB id HIShapeCreateEmpty(void) { return fo_nuova(); }
PUB id HIShapeCreateMutable(void) { return fo_nuova(); }
PUB id HIShapeCreateWithRect(const NSRect *q) { OSUForma *f = fo_nuova(); if (q) fo_piu(f, *q); return f; }
PUB id HIShapeCreateCopy(OSUForma *a) { OSUForma *f = fo_nuova(); fo_copia(f, a); return f; }
PUB id HIShapeCreateMutableCopy(OSUForma *a) { return HIShapeCreateCopy(a); }
PUB BOOL HIShapeIsEmpty(OSUForma *a) { return !a || a->n == 0; }
PUB BOOL HIShapeIsRectangular(OSUForma *a) { return a && a->n == 1; }
PUB NSRect *HIShapeGetBounds(OSUForma *a, NSRect *q) { NSRect t = NSZeroRect; for (int i = 0; a && i < a->n; i++) t = i ? NSUnionRect(t, a->r[i]) : a->r[i]; if (q) *q = t; return q; }
PUB BOOL HIShapeContainsPoint(OSUForma *a, const NSPoint *p) { for (int i = 0; a && p && i < a->n; i++) if (NSPointInRect(*p, a->r[i])) return YES; return NO; }
PUB int HIShapeSetEmpty(OSUForma *a) { if (a) a->n = 0; return 0; }
PUB int HIShapeOffset(OSUForma *a, CGFloat dx, CGFloat dy) { for (int i = 0; a && i < a->n; i++) a->r[i] = NSOffsetRect(a->r[i], dx, dy); return 0; }
PUB int HIShapeUnion(OSUForma *a, OSUForma *b, OSUForma *esito) {
    OSUForma *t = fo_nuova(); fo_copia(t, a); fo_copia(t, b);
    if (esito) { esito->n = 0; fo_copia(esito, t); } [t release]; return 0;
}
PUB id HIShapeCreateUnion(OSUForma *a, OSUForma *b) { OSUForma *f = fo_nuova(); fo_copia(f, a); fo_copia(f, b); return f; }
PUB id HIShapeCreateIntersection(OSUForma *a, OSUForma *b) {
    OSUForma *f = fo_nuova();
    for (int i = 0; a && i < a->n; i++) for (int j = 0; b && j < b->n; j++) fo_piu(f, NSIntersectionRect(a->r[i], b->r[j]));
    return f;
}
// La differenza esatta non serve quasi mai: un rettangolo coperto del tutto sparisce, gli altri restano.
PUB id HIShapeCreateDifference(OSUForma *a, OSUForma *b) {
    OSUForma *f = fo_nuova();
    for (int i = 0; a && i < a->n; i++) { BOOL coperto = NO; for (int j = 0; b && j < b->n && !coperto; j++) coperto = NSContainsRect(b->r[j], a->r[i]); if (!coperto) fo_piu(f, a->r[i]); }
    return f;
}
PUB int HIShapeReplacePathInCGContext(OSUForma *a, void *ctx) {
    extern void CGContextBeginPath(void *), CGContextAddRect(void *, NSRect);
    CGContextBeginPath(ctx); for (int i = 0; a && i < a->n; i++) CGContextAddRect(ctx, a->r[i]); return 0;
}
