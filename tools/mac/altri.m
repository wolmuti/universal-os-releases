// Universal OS - componenti Mac: funzioni e classi chieste dai programmi piu' grandi (Transmission, MacVim, Sequel Pro).
// Scritto da zero sulla documentazione pubblica. Nessun codice di Apple. Licenza: GPL 2 o successiva.
#import <AppKit/AppKit.h>
#include <objc/runtime.h>
#include <dlfcn.h>
#include <sys/random.h>
#include <sys/statfs.h>
#define PUB __attribute__((visibility("default")))
#define ZERO(n) PUB long n(void *a, ...) { return 0; }
#define ERRORE(n, e) PUB int n(void *a, ...) { return e; }

// ---------------- portachiavi, alias, firme: qui non ci sono ----------------
ERRORE(SecKeychainFindGenericPassword, -25300) ERRORE(SecKeychainFindInternetPassword, -25300) ERRORE(SecKeychainAddGenericPassword, -25291) ERRORE(SecKeychainAddInternetPassword, -25291)
ERRORE(SecKeychainItemDelete, -25291) ERRORE(SecKeychainItemModifyAttributesAndData, -25291) ERRORE(SecKeychainItemCreateFromContent, -25291) ERRORE(SecKeychainSearchCreateFromAttributes, -25291)
ERRORE(SecKeychainSearchCopyNext, -25300) ERRORE(SecAccessCreate, -25291) ERRORE(SecTrustedApplicationCreateFromPath, -25291) ERRORE(SecStaticCodeCheckValidityWithErrors, -67062) ERRORE(SecCodeCopySigningInformation, -67062)
ERRORE(FSPathMakeRef, -43) ERRORE(FSPathMakeRefWithOptions, -43) ERRORE(FSGetCatalogInfo, -43) ERRORE(FSCopyObjectSync, -43) ERRORE(FSMoveObjectToTrashSync, -43) ERRORE(FSNewAlias, -43) ERRORE(FSCopyAliasInfo, -43) ERRORE(FSIsAliasFile, -43)
ERRORE(AuthorizationExecuteWithPrivileges, -60005) ERRORE(LSSetDefaultHandlerForURLScheme, -10810) ERRORE(LSSetItemAttribute, -10810) ERRORE(GetNextProcess, -600) ERRORE(AESendMessage, -600)
ERRORE(SCNetworkReachabilityGetFlags, 0) ERRORE(CGAcquireDisplayFadeReservation, 1001)
ZERO(IORegisterForSystemPower) ZERO(IOAllowPowerChange) ZERO(IOCancelPowerChange) ZERO(GetCurrentKeyModifiers) ZERO(GetCurrentEventKeyModifiers) ZERO(CSBackupSetItemExcluded) ZERO(CFURLGetFSRef)
ZERO(FSEventStreamSetDispatchQueue) ZERO(CGReleaseDisplayFadeReservation) ZERO(CGDisplayFade) ZERO(CGContextSetFontSmoothingStyle) ZERO(CGContextGetFontSmoothingStyle)
ZERO(ProcessInformationCopyDictionary) ZERO(SCNetworkReachabilityCreateWithName) ZERO(SCDynamicStoreCopyValue) ZERO(CGContextCopyWindowCaptureContentsToRect) ZERO(CGSSetWindowTransform)
PUB int CGSMainConnectionID(void) { return 1; }
PUB int SecRandomCopyBytes(void *r, size_t n, uint8_t *p) { while (n) { size_t k = n < 256 ? n : 256; if (getrandom(p, k, 0) != (ssize_t)k) return -1; p += k; n -= k; } return 0; }
PUB void **PtrToHand_(const void *p, long n) { extern void **NewHandle(long); void **h = NewHandle(n); memcpy(h[0], p, n); return h; }
PUB int PtrToHand(const void *p, void ***h, long n) { *h = PtrToHand_(p, n); return 0; }
PUB const char *GetMacOSStatusCommentString(int e) { return ""; } PUB const char *GetMacOSStatusErrorString(int e) { return "error"; }
PUB unsigned long AbsoluteToNanoseconds(unsigned long t) { return t; }

// ---------------- tastiera ----------------
static id tastiera(void) { static NSString *t; if (!t) t = [@"com.apple.keylayout.US" retain]; return t; }
PUB id TISCopyCurrentKeyboardInputSource(void) { return [tastiera() retain]; } PUB id TISCopyCurrentASCIICapableKeyboardInputSource(void) { return [tastiera() retain]; }
PUB id TISCopyCurrentKeyboardLayoutInputSource(void) { return [tastiera() retain]; } PUB id TISCopyInputSourceForLanguage(id l) { return [tastiera() retain]; }
PUB id TISGetInputSourceProperty(id s, NSString *k) { return [k isKindOfClass:[NSString class]] && [k hasSuffix:@"InputSourceID"] ? tastiera() : nil; } PUB int TISSelectInputSource(id s) { return 0; }

// ---------------- CoreFoundation ----------------
PUB id CFBundleCreate(id a, NSURL *u) { return [[NSBundle bundleWithPath:[u path]] retain]; }
PUB id CFURLCopyScheme(NSURL *u) { return [[u scheme] retain]; }
PUB void CFArrayReplaceValues(NSMutableArray *a, NSRange r, const void **v, long n) { [a replaceObjectsInRange:r withObjectsFromArray:[NSArray arrayWithObjects:(id *)v count:n]]; }
PUB id CFPreferencesCopyKeyList(id app, id u, id h) { NSUserDefaults *d = [NSUserDefaults standardUserDefaults]; return [[[d persistentDomainForName:[[NSBundle mainBundle] bundleIdentifier] ?: @""] allKeys] retain]; }
PUB id CFPreferencesCopyMultiple(NSArray *k, id app, id u, id h) {
    NSDictionary *d = [[NSUserDefaults standardUserDefaults] persistentDomainForName:[[NSBundle mainBundle] bundleIdentifier] ?: @""]; if (!k) return [d copy] ?: [NSDictionary new];
    NSMutableDictionary *m = [NSMutableDictionary new]; for (id x in k) { id v = [d objectForKey:x]; if (v) [m setObject:v forKey:x]; } return m; }
PUB id CFXMLCreateStringByEscapingEntities(id a, NSString *s, id d) {
    NSMutableString *m = [s mutableCopy]; NSString *const k[] = { @"&", @"&amp;", @"<", @"&lt;", @">", @"&gt;", @"\"", @"&quot;", @"'", @"&apos;" };
    for (int i = 0; i < 10; i += 2) [m replaceOccurrencesOfString:k[i] withString:k[i + 1] options:NSLiteralSearch range:NSMakeRange(0, [m length])]; return m; }
PUB id CFHostCreateWithName(id a, NSString *n) { return [[NSHost hostWithName:n] retain]; } PUB BOOL CFHostStartInfoResolution(id h, int t, void *e) { return h != nil; } PUB id CFHostGetAddressing(id h, BOOL *r) { if (r) *r = NO; return nil; }
PUB id SCDynamicStoreCopyLocalHostName(id s) { return [[[NSHost currentHost] name] retain] ?: @"universalos"; }

// ---------------- classi costruite a mano ----------------
PUB id objc_constructInstance(Class c, void *p) { if (!c || !p) return nil; memset(p, 0, class_getInstanceSize(c)); object_setClass((id)p, c); return (id)p; }
PUB Class objc_initializeClassPair(Class s, const char *n, Class c, Class m) { return objc_allocateClassPair(s, n, 0); }
PUB const char **objc_copyClassNamesForImage(const char *i, unsigned *n) { if (n) *n = 0; return calloc(1, sizeof(char *)); }

// ---------------- dischi ----------------
struct disco { uint32_t bsize; int iosize; uint64_t blocks, bfree, bavail, files, ffree; int fsid[2]; uint32_t owner, type, flags, sub; char fstype[16], on[1024], from[1024]; uint32_t res[8]; };
static int dischi(struct disco **d, int f) {
    static struct disco u; struct statfs s; if (statfs("/", &s)) return 0;
    u.bsize = u.iosize = s.f_bsize; u.blocks = s.f_blocks; u.bfree = s.f_bfree; u.bavail = s.f_bavail; u.files = s.f_files; u.ffree = s.f_ffree;
    strcpy(u.fstype, "apfs"); strcpy(u.on, "/"); strcpy(u.from, "/dev/disk1s1"); *d = &u; return 1; }

// ---------------- SHA-512, dalla libreria di sistema ----------------
static void *cripto(const char *n) { static void *h; if (!h) h = dlopen("libcrypto.so.3", RTLD_NOW | RTLD_LOCAL); return h ? dlsym(h, n) : 0; }
struct somma5 { void *c; char r[200]; };
#define SOMMA(N, L) \
PUB int CC_##N##_Init(struct somma5 *s) { int (*f)(void *) = cripto(#N "_Init"); s->c = calloc(1, 256); return f ? f(s->c) : 0; } \
PUB int CC_##N##_Update(struct somma5 *s, const void *p, uint32_t n) { int (*f)(void *, const void *, size_t) = cripto(#N "_Update"); return f ? f(s->c, p, n) : 0; } \
PUB int CC_##N##_Final(uint8_t *o, struct somma5 *s) { int (*f)(uint8_t *, void *) = cripto(#N "_Final"); int r = f ? f(o, s->c) : 0; free(s->c); s->c = 0; return r; } \
PUB uint8_t *CC_##N(const void *p, uint32_t n, uint8_t *o) { struct somma5 s; CC_##N##_Init(&s); CC_##N##_Update(&s, p, n); CC_##N##_Final(o, &s); return o; }
SOMMA(SHA512, 64) SOMMA(SHA384, 48)

// ---------------- avvisi dell'utente ----------------
#define OGG(T, g, S) - (T)g { return [v objectForKey:@#g]; } - (void)S:(T)x { if (x) [v setObject:x forKey:@#g]; else [v removeObjectForKey:@#g]; }
@interface NSUserNotification : NSObject { NSMutableDictionary *v; } @end
@implementation NSUserNotification
- (id)init { v = [NSMutableDictionary new]; return self; } - (void)dealloc { [v release]; [super dealloc]; } - (id)copyWithZone:(NSZone *)z { return [self retain]; }
OGG(id, title, setTitle) OGG(id, subtitle, setSubtitle) OGG(id, informativeText, setInformativeText) OGG(id, userInfo, setUserInfo) OGG(id, identifier, setIdentifier) OGG(id, soundName, setSoundName) OGG(id, deliveryDate, setDeliveryDate)
OGG(id, actionButtonTitle, setActionButtonTitle) OGG(id, otherButtonTitle, setOtherButtonTitle) OGG(id, contentImage, setContentImage)
- (BOOL)hasActionButton { return NO; } - (void)setHasActionButton:(BOOL)b { } - (long)activationType { return 0; } - (BOOL)isPresented { return YES; }
@end
@interface NSUserNotificationCenter : NSObject { id d; } @end
@implementation NSUserNotificationCenter
+ (id)defaultUserNotificationCenter { static id c; if (!c) c = [self new]; return c; } - (id)delegate { return d; } - (void)setDelegate:(id)x { d = x; }
- (void)deliverNotification:(NSUserNotification *)n { } - (void)scheduleNotification:(id)n { } - (void)removeScheduledNotification:(id)n { } - (void)removeDeliveredNotification:(id)n { } - (void)removeAllDeliveredNotifications { }
- (NSArray *)deliveredNotifications { return [NSArray array]; } - (NSArray *)scheduledNotifications { return [NSArray array]; } - (void)setScheduledNotifications:(id)a { }
@end
@interface NSDataDetector : NSObject @end
@implementation NSDataDetector + (id)dataDetectorWithTypes:(unsigned long)t error:(NSError **)e { return [[self new] autorelease]; }
- (NSArray *)matchesInString:(NSString *)s options:(unsigned long)o range:(NSRange)r { return [NSArray array]; } - (id)firstMatchInString:(NSString *)s options:(unsigned long)o range:(NSRange)r { return nil; }
- (void)enumerateMatchesInString:(NSString *)s options:(unsigned long)o range:(NSRange)r usingBlock:(id)b { } @end

// ---------------- nomi cambiati nelle librerie di sistema ----------------
static int fatto(void) { return 1; }
void *altri_trova(const char *n) {
    static const struct { const char *da, *a; } nomi[] = { { "EVP_MD_CTX_create", "EVP_MD_CTX_new" }, { "EVP_MD_CTX_destroy", "EVP_MD_CTX_free" } };
    static const char *const nulla[] = { "ERR_load_crypto_strings", "ERR_free_strings", "OpenSSL_add_all_algorithms", "OPENSSL_add_all_algorithms_noconf", "SSL_library_init", "SSL_load_error_strings", "EVP_cleanup", "CRYPTO_cleanup_all_ex_data" };
    if (!strcmp(n, "getmntinfo") || !strcmp(n, "getmntinfo$INODE64")) return dischi;
    for (unsigned i = 0; i < sizeof nomi / sizeof *nomi; i++) if (!strcmp(n, nomi[i].da)) return cripto(nomi[i].a);
    for (unsigned i = 0; i < sizeof nulla / sizeof *nulla; i++) if (!strcmp(n, nulla[i])) return fatto;
    if (!strncmp(n, "tge", 3) || !strcmp(n, "tgoto") || !strcmp(n, "tputs") || !strcmp(n, "tparm") || !strcmp(n, "setupterm") || !strncmp(n, "tiget", 5)) { static void *t; if (!t) t = dlopen("libtinfo.so.6", RTLD_NOW); return t ? dlsym(t, n) : 0; }
    static const char *const cr[] = { "EVP_", "SHA", "AES_", "BIO_", "PEM_", "DH_", "BN_", "RC4", "RAND_", "ERR_", "DSA_", "RSA_", "HMAC", "X509", "MD5", "CRYPTO_", 0 };
    for (int i = 0; cr[i]; i++) if (!strncmp(n, cr[i], strlen(cr[i]))) return cripto(n);
    if (!strncmp(n, "u_", 2) || !strncmp(n, "ucol_", 5) || !strncmp(n, "uregex_", 7) || !strncmp(n, "ubrk_", 5) || !strncmp(n, "ucnv_", 5) || !strncmp(n, "ucsdet_", 7) || !strncmp(n, "utext_", 6) || !strncmp(n, "utf8_", 5)) {
        static void *a, *b; if (!a) { a = dlopen("libicuuc.so.74", RTLD_NOW); b = dlopen("libicui18n.so.74", RTLD_NOW); }
        char s[256]; snprintf(s, sizeof s, "%s_74", n); void *p = a ? dlsym(a, s) : 0; return p ?: b ? dlsym(b, s) : 0;
    }
    return 0;
}

// ---------------- comportamenti di macOS che GNUstep ha diversi ----------------
@interface NSURLRequest (OSUAltri) @end
@implementation NSURLRequest (OSUAltri) - (unsigned long)networkServiceType { return 0; } - (BOOL)allowsCellularAccess { return YES; } @end
@interface NSMutableURLRequest (OSUAltri) @end
@implementation NSMutableURLRequest (OSUAltri) - (void)setNetworkServiceType:(unsigned long)t { } - (void)setAllowsCellularAccess:(BOOL)b { } @end

// Un'eccezione durante un clic o l'avvio non chiude il programma: macOS la scrive nel registro e va avanti.
static void riferisci(NSException *e, const char *dove) {
    fprintf(stderr, "osu-mac: eccezione %s: %s\n", dove, [[e description] UTF8String]);
    if (getenv("OSU_MAC_DIAGNOSI")) for (id r in [e callStackSymbols]) fprintf(stderr, "    %s\n", [[r description] UTF8String]);
}
static void (*invia_vero)(id, SEL, NSEvent *);
static void invia(id s, SEL c, NSEvent *e) {
    @try { invia_vero(s, c, e); }
    @catch (NSException *x) { if ([[x name] hasPrefix:@"NSAbort"]) @throw; riferisci(x, "in un evento"); }
}
#define RIPARO(N) static void (*N##_vero)(id, SEL); static void N##_(id s, SEL c) { @try { N##_vero(s, c); } @catch (NSException *x) { riferisci(x, #N); } }
RIPARO(avviato) RIPARO(pronto)
// L'elenco delle voci di un menu e' una copia: chi lo scorre puo' cambiare il menu. A GNUstep serve quello vero.
static NSArray *(*voci_vero)(id, SEL); static NSArray *voci(id s, SEL c) { NSArray *a = voci_vero(s, c); Dl_info i; return dladdr(__builtin_return_address(0), &i) ? a : [NSArray arrayWithArray:a]; }
static void *cambia(Class k, const char *s, void *f) { Method m = class_getInstanceMethod(k, sel_registerName(s)); return m ? (void *)method_setImplementation(m, (IMP)f) : 0; }
static void dearchivia_prepara(void);
// Una finestra del tutto trasparente non si mostra: compare quando il programma le ridona opacita'.
static NSMutableSet *in_attesa;
static void (*ordina_vero)(id, SEL, NSInteger, NSInteger); static void (*alfa_vero)(id, SEL, CGFloat);
static void ordina(NSWindow *w, SEL c, NSInteger come, NSInteger ris) {
    int via = come != NSWindowOut && [w alphaValue] < .02; NSValue *k = [NSValue valueWithNonretainedObject:w]; if (!in_attesa) in_attesa = [NSMutableSet new]; if (via) [in_attesa addObject:k]; else [in_attesa removeObject:k];
    ordina_vero(w, c, via ? NSWindowOut : come, via ? 0 : ris); }
static void alfa(NSWindow *w, SEL c, CGFloat a) {
    CGFloat era = [w alphaValue]; alfa_vero(w, c, a);
    if (a >= .02 && [in_attesa containsObject:[NSValue valueWithNonretainedObject:w]]) [w orderWindow:NSWindowAbove relativeTo:0];
    else if (a < .02 && era >= .02 && [w isVisible]) [w orderWindow:NSWindowAbove relativeTo:0]; }
// I colori con un nome vivono per sempre, come su macOS: molti programmi li tengono senza contarli.
static IMP colori_veri[16]; static id colori_miei[16];
#define COLORI(X) X(0, blackColor) X(1, whiteColor) X(2, grayColor) X(3, darkGrayColor) X(4, lightGrayColor) X(5, redColor) X(6, greenColor) X(7, blueColor) X(8, cyanColor) X(9, yellowColor) X(10, magentaColor) X(11, orangeColor) X(12, purpleColor) X(13, brownColor) X(14, clearColor)
#define UNO(i, n) static id colore_##n(id s, SEL c) { if (!colori_miei[i]) colori_miei[i] = [((id (*)(id, SEL))colori_veri[i])(s, c) retain]; return colori_miei[i]; }
COLORI(UNO)
// Disegnare in un'immagine senza misura non e' un errore su macOS.
static void (*fuoco_vero)(id, SEL, id); static void fuoco(NSImage *s, SEL c, id r) { NSSize t = [s size]; if (t.width < 1 || t.height < 1) [s setSize:NSMakeSize(MAX(1, t.width), MAX(1, t.height))]; fuoco_vero(s, c, r); }
// Il primo clic su un pulsante conta anche se la finestra era dietro, come negli altri programmi del sistema.
static BOOL primo_clic(id s, SEL c, id e) { return YES; }
void altri_prepara(void) {
    class_addMethod([NSControl class], @selector(acceptsFirstMouse:), (IMP)primo_clic, "c@:@"); cambia([NSControl class], "acceptsFirstMouse:", primo_clic);
    fuoco_vero = cambia([NSImage class], "lockFocusOnRepresentation:", fuoco);
#define METTI(i, n) colori_veri[i] = (IMP)cambia(object_getClass([NSColor class]), #n, colore_##n);
    COLORI(METTI)
    ordina_vero = cambia([NSWindow class], "orderWindow:relativeTo:", ordina); alfa_vero = cambia([NSWindow class], "setAlphaValue:", alfa);
    dearchivia_prepara();
    invia_vero = cambia([NSApplication class], "sendEvent:", invia); pronto_vero = cambia([NSApplication class], "finishLaunching", pronto_); avviato_vero = cambia([NSApplication class], "_didFinishLaunching", avviato_);
    extern void car_prepara(void); car_prepara();
    voci_vero = cambia([NSMenu class], "itemArray", voci);
}

// ---------------- dati nel vecchio formato "typedstream" del Mac (colori e caratteri nelle preferenze) ----------------
static int numero(const uint8_t **p, const uint8_t *f, double *v) {
    if (*p >= f) return 0; uint8_t b = *(*p)++;
    if (b == 0x83 && *p + 4 <= f) { float x; memcpy(&x, *p, 4); *p += 4; *v = x; return 1; }
    if (b == 0x81 && *p + 2 <= f) { int16_t x; memcpy(&x, *p, 2); *p += 2; *v = x; return 1; }
    if (b == 0x82 && *p + 4 <= f) { int32_t x; memcpy(&x, *p, 4); *p += 4; *v = x; return 1; }
    *v = (int8_t)b; return b < 0x80 || b > 0x91; }
static const uint8_t *dopo(const uint8_t *p, const uint8_t *f, const char *s) { size_t n = strlen(s); for (; p + n <= f; p++) if (!memcmp(p, s, n)) return p + n; return 0; }
static id typedstream(NSData *d) {
    const uint8_t *p = [d bytes], *f = p + [d length], *q; double v[5] = { 0 };
    if ((q = dopo(p, f, "\x07NSColor")) && (q = dopo(q, f, "\x01" "c")) && q < f) {
        int s = *q++, n = s <= 2 ? 4 : s <= 4 ? 2 : s == 5 ? 5 : 0; if (!n || !(q = dopo(q, f, n == 4 ? "\x04" "ffff" : n == 2 ? "\x02" "ff" : "\x05" "fffff"))) return [NSColor blackColor];
        for (int i = 0; i < n; i++) if (!numero(&q, f, &v[i])) return nil;
        return n == 4 ? [NSColor colorWithCalibratedRed:v[0] green:v[1] blue:v[2] alpha:v[3]] : n == 2 ? [NSColor colorWithCalibratedWhite:v[0] alpha:v[1]] : [NSColor colorWithDeviceCyan:v[0] magenta:v[1] yellow:v[2] black:v[3] alpha:v[4]]; }
    if ((q = dopo(p, f, "\x06NSFont"))) {   // il nome in UTF-16 dentro un blocco di byte, poi la misura
        double t = 12; const uint8_t *m = dopo(q, f, "c]"); NSString *nome = nil;
        if (m && m + 3 < f) { const uint8_t *u = m; while (u + 1 < f && !(u[0] == 0xFF && u[1] == 0xFE)) u++; const uint8_t *e = dopo(m, f, "\x84\x01" "f"); if (u + 2 < f && e) { nome = [[[NSString alloc] initWithBytes:u + 2 length:(e - 3 - u - 2) & ~1ul encoding:NSUTF16LittleEndianStringEncoding] autorelease]; q = e; numero(&q, f, &t); } }
        return ([nome length] ? [NSFont fontWithName:nome size:t] : nil) ?: [NSFont userFixedPitchFontOfSize:t > 4 && t < 200 ? t : 12]; }
    return nil; }
static id (*dearchivia_vero)(id, SEL, NSData *);
static id dearchivia(id s, SEL c, NSData *d) { const char *b = [d bytes]; return [d length] > 13 && (!memcmp(b + 2, "streamtyped", 11) || !memcmp(b + 2, "typedstream", 11)) ? typedstream(d) : dearchivia_vero(s, c, d); }
static void dearchivia_prepara(void) { dearchivia_vero = cambia(object_getClass([NSUnarchiver class]), "unarchiveObjectWithData:", dearchivia); }
@interface NSScroller (OSUAltri) @end
@implementation NSScroller (OSUAltri) + (CGFloat)scrollerWidthForControlSize:(NSControlSize)c scrollerStyle:(NSInteger)s { return [self scrollerWidthForControlSize:c]; } @end
@interface NSBundle (OSUAltri) @end
@implementation NSBundle (OSUAltri)
- (NSString *)pathForAuxiliaryExecutable:(NSString *)n {
    NSString *b = [[self resourcePath] stringByDeletingLastPathComponent]; NSFileManager *f = [NSFileManager defaultManager]; if (!n) return nil;
    for (NSString *d in [NSArray arrayWithObjects:@"MacOS", @"Helpers", @"SharedSupport", @"Resources", @"", nil]) { NSString *p = [[b stringByAppendingPathComponent:d] stringByAppendingPathComponent:n]; if ([f isExecutableFileAtPath:p]) return p; }
    return nil; }
@end
