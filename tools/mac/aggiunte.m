// Wolmuti OS - componenti Mac: funzioni di CoreFoundation e metodi di AppKit che GNUstep non ha.
// Scritto dalla documentazione pubblica delle funzioni; nessun codice di Apple. Licenza: GPL 2 o successiva.
#include <dlfcn.h>
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include <pthread.h>
#include <string.h>
#include <stdlib.h>

#define PUB __attribute__((visibility("default")))
typedef struct { long a, n; } Tratto;
typedef struct { long majorVersion, minorVersion, patchVersion; } VersioneMac;
#define R(t) NSMakeRange((t).a, (t).n)

// ---------------- codifiche del testo ----------------

static const struct { uint32_t cf; NSStringEncoding ns; const char *nome; } COD[] = {
    { 0x08000100, NSUTF8StringEncoding, "utf-8" }, { 0x0600, NSASCIIStringEncoding, "us-ascii" }, { 0x0201, NSISOLatin1StringEncoding, "iso-8859-1" },
    { 0x0500, NSWindowsCP1252StringEncoding, "windows-1252" }, { 0x0100, NSUnicodeStringEncoding, "utf-16" }, { 0, NSMacOSRomanStringEncoding, "macintosh" },
    { 0x0202, NSISOLatin2StringEncoding, "iso-8859-2" }, { 0x0501, NSWindowsCP1250StringEncoding, "windows-1250" }, { 0x0502, NSWindowsCP1251StringEncoding, "windows-1251" },
    { 0x0503, NSWindowsCP1253StringEncoding, "windows-1253" }, { 0x0504, NSWindowsCP1254StringEncoding, "windows-1254" }, { 0x0A01, NSShiftJISStringEncoding, "shift_jis" },
    { 0x0920, NSJapaneseEUCStringEncoding, "euc-jp" }, { 0x0820, NSISO2022JPStringEncoding, "iso-2022-jp" }, { 0x0B01, NSNEXTSTEPStringEncoding, "x-nextstep" },
    { 0x0BFF, NSNonLossyASCIIStringEncoding, "x-nonlossy" }, { 0x10000100, NSUTF16BigEndianStringEncoding, "utf-16be" }, { 0x14000100, NSUTF16LittleEndianStringEncoding, "utf-16le" },
    { 0x0C000100, NSUTF32StringEncoding, "utf-32" }, { 0x18000100, NSUTF32BigEndianStringEncoding, "utf-32be" }, { 0x1C000100, NSUTF32LittleEndianStringEncoding, "utf-32le" },
};
#define NCOD (int)(sizeof COD / sizeof *COD)
PUB unsigned long CFStringConvertEncodingToNSStringEncoding(uint32_t e) { for (int i = 0; i < NCOD; i++) if (COD[i].cf == e) return COD[i].ns; return NSUTF8StringEncoding; }
PUB uint32_t CFStringConvertNSStringEncodingToEncoding(unsigned long e) { for (int i = 0; i < NCOD; i++) if (COD[i].ns == e) return COD[i].cf; return 0xFFFFFFFF; }
PUB id CFStringConvertEncodingToIANACharSetName(uint32_t e) { for (int i = 0; i < NCOD; i++) if (COD[i].cf == e) return [NSString stringWithUTF8String:COD[i].nome]; return nil; }
PUB uint32_t CFStringConvertIANACharSetNameToEncoding(NSString *n) { for (int i = 0; i < NCOD; i++) if (n && !strcasecmp(COD[i].nome, [n UTF8String])) return COD[i].cf; return 0xFFFFFFFF; }
PUB id CFStringGetNameOfEncoding(uint32_t e) { return [NSString localizedNameOfStringEncoding:CFStringConvertEncodingToNSStringEncoding(e)]; }
PUB const uint32_t *CFStringGetListOfAvailableEncodings(void) { static uint32_t l[NCOD + 1]; for (int i = 0; i < NCOD; i++) l[i] = COD[i].cf; l[NCOD] = 0xFFFFFFFF; return l; }
PUB BOOL CFStringIsEncodingAvailable(uint32_t e) { for (int i = 0; i < NCOD; i++) if (COD[i].cf == e) return YES; return NO; }
PUB uint32_t CFStringGetFastestEncoding(id s) { return 0x0100; }
PUB uint32_t CFStringGetSmallestEncoding(id s) { return 0x08000100; }
PUB uint32_t CFStringGetSystemEncoding(void) { return 0; }
PUB uint32_t CFStringGetMostCompatibleMacStringEncoding(uint32_t e) { return 0; }
#define NSC(e) CFStringConvertEncodingToNSStringEncoding(e)

// ---------------- stringhe ----------------

static unsigned long opz(unsigned long f) { return (f & (1 | 4 | 8 | 64 | 128 | 256)) | (f & 16 ? 0 : NSLiteralSearch); }
static Tratto T(NSRange r) { Tratto t = { r.location == NSNotFound ? -1 : (long)r.location, r.length }; return t; }
PUB id CFStringCreateMutableWithExternalCharactersNoCopy(void *a, unichar *c, long n, long cap, void *d) { NSMutableString *s = [NSMutableString new]; if (c && n > 0) [s setString:[NSString stringWithCharacters:c length:n]]; return s; }
PUB void CFStringSetExternalCharactersNoCopy(NSMutableString *s, unichar *c, long n, long cap) { [s setString:c && n > 0 ? [NSString stringWithCharacters:c length:n] : @""]; }
PUB id CFStringCreateWithCharactersNoCopy(void *a, const unichar *c, long n, void *d) { return [[NSString alloc] initWithCharacters:c length:n]; }
PUB id CFStringCreateWithCStringNoCopy(void *a, const char *c, uint32_t e, void *d) { return [[NSString alloc] initWithCString:c encoding:NSC(e)]; }
PUB id CFStringCreateWithPascalString(void *a, const unsigned char *p, uint32_t e) { return [[NSString alloc] initWithBytes:p + 1 length:p[0] encoding:NSC(e)]; }
PUB id CFStringCreateWithFileSystemRepresentation(void *a, const char *p) { return [[NSString alloc] initWithUTF8String:p]; }
PUB BOOL CFStringGetFileSystemRepresentation(NSString *s, char *b, long n) { return [s getCString:b maxLength:n encoding:NSUTF8StringEncoding]; }
PUB long CFStringGetMaximumSizeOfFileSystemRepresentation(NSString *s) { return strlen([s UTF8String]) + 1; }
PUB const unichar *CFStringGetCharactersPtr(id s) { return 0; }
PUB void CFStringAppendCharacters(NSMutableString *s, const unichar *c, long n) { [s appendString:[NSString stringWithCharacters:c length:n]]; }
PUB void CFStringAppendCString(NSMutableString *s, const char *c, uint32_t e) { NSString *t = [NSString stringWithCString:c encoding:NSC(e)]; if (t) [s appendString:t]; }
PUB void CFStringAppendFormat(NSMutableString *s, void *o, NSString *f, ...) { va_list v; va_start(v, f); NSString *t = [[NSString alloc] initWithFormat:f arguments:v]; va_end(v); [s appendString:t]; [t release]; }
PUB id CFStringCreateWithFormatAndArguments(void *a, void *o, NSString *f, va_list v) { return [[NSString alloc] initWithFormat:f arguments:v]; }
PUB void CFStringInsert(NSMutableString *s, long i, NSString *t) { [s insertString:t atIndex:i]; }
PUB void CFStringDelete(NSMutableString *s, Tratto r) { [s deleteCharactersInRange:R(r)]; }
PUB void CFStringReplace(NSMutableString *s, Tratto r, NSString *t) { [s replaceCharactersInRange:R(r) withString:t]; }
PUB void CFStringReplaceAll(NSMutableString *s, NSString *t) { [s setString:t]; }
PUB long CFStringFindAndReplace(NSMutableString *s, NSString *a, NSString *b, Tratto r, unsigned long o) { return [s replaceOccurrencesOfString:a withString:b options:opz(o) range:R(r)]; }
PUB void CFStringLowercase(NSMutableString *s, id l) { [s setString:[s lowercaseString]]; }
PUB void CFStringUppercase(NSMutableString *s, id l) { [s setString:[s uppercaseString]]; }
PUB void CFStringCapitalize(NSMutableString *s, id l) { [s setString:[s capitalizedString]]; }
PUB void CFStringTrimWhitespace(NSMutableString *s) { [s setString:[s stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]]]; }
PUB void CFStringTrim(NSMutableString *s, NSString *t) { while ([t length] && [s hasPrefix:t]) [s deleteCharactersInRange:NSMakeRange(0, [t length])]; while ([t length] && [s hasSuffix:t]) [s deleteCharactersInRange:NSMakeRange([s length] - [t length], [t length])]; }
PUB void CFStringNormalize(NSMutableString *s, long f) { [s setString:f == 0 ? [s decomposedStringWithCanonicalMapping] : f == 1 ? [s decomposedStringWithCompatibilityMapping] : f == 2 ? [s precomposedStringWithCanonicalMapping] : [s precomposedStringWithCompatibilityMapping]]; }
PUB void CFStringFold(NSMutableString *s, unsigned long f, id l) { [s setString:[s stringByFoldingWithOptions:f & 0x181 locale:nil]]; }
PUB BOOL CFStringTransform(NSMutableString *s, Tratto *r, NSString *t, BOOL inv) {
    if ([t rangeOfString:@"StripCombiningMarks"].length || [t rangeOfString:@"ToLatin"].length) { [s setString:[s stringByFoldingWithOptions:NSDiacriticInsensitiveSearch locale:nil]]; return YES; }
    return NO;
}
PUB BOOL CFStringHasPrefix(NSString *s, NSString *t) { return [s hasPrefix:t]; }
PUB BOOL CFStringHasSuffix(NSString *s, NSString *t) { return [s hasSuffix:t]; }
PUB long CFStringCompareWithOptions(NSString *a, NSString *b, Tratto r, unsigned long o) { return [a compare:b options:opz(o) range:R(r)]; }
PUB long CFStringCompareWithOptionsAndLocale(NSString *a, NSString *b, Tratto r, unsigned long o, id l) { return [a compare:b options:opz(o) range:R(r)]; }
PUB Tratto CFStringFind(NSString *s, NSString *t, unsigned long o) { return T([s rangeOfString:t options:opz(o)]); }
PUB BOOL CFStringFindWithOptions(NSString *s, NSString *t, Tratto r, unsigned long o, Tratto *e) { NSRange q = [s rangeOfString:t options:opz(o) range:R(r)]; if (!q.length) return NO; if (e) *e = T(q); return YES; }
PUB BOOL CFStringFindWithOptionsAndLocale(NSString *s, NSString *t, Tratto r, unsigned long o, id l, Tratto *e) { return CFStringFindWithOptions(s, t, r, o, e); }
PUB BOOL CFStringFindCharacterFromSet(NSString *s, NSCharacterSet *c, Tratto r, unsigned long o, Tratto *e) { NSRange q = [s rangeOfCharacterFromSet:c options:opz(o) range:R(r)]; if (!q.length) return NO; if (e) *e = T(q); return YES; }
PUB Tratto CFStringGetRangeOfComposedCharactersAtIndex(NSString *s, long i) { return T([s rangeOfComposedCharacterSequenceAtIndex:i]); }
PUB void CFStringGetLineBounds(NSString *s, Tratto r, long *a, long *b, long *c) { NSUInteger x, y, z; [s getLineStart:&x end:&y contentsEnd:&z forRange:R(r)]; if (a) *a = x; if (b) *b = y; if (c) *c = z; }
PUB id CFStringCreateByCombiningStrings(void *a, NSArray *l, NSString *sep) { return [[l componentsJoinedByString:sep] copy]; }
PUB id CFStringCreateArrayBySeparatingStrings(void *a, NSString *s, NSString *sep) { return [[s componentsSeparatedByString:sep] retain]; }
PUB id CFStringCreateExternalRepresentation(void *a, NSString *s, uint32_t e, uint8_t perso) { return [[s dataUsingEncoding:NSC(e) allowLossyConversion:perso != 0] retain]; }
PUB id CFStringCreateFromExternalRepresentation(void *a, NSData *d, uint32_t e) { return [[NSString alloc] initWithData:d encoding:NSC(e)]; }
PUB int CFStringGetIntValue(NSString *s) { return [s intValue]; }
PUB double CFStringGetDoubleValue(NSString *s) { return [s doubleValue]; }
PUB long CFStringGetBytes(NSString *s, Tratto r, uint32_t e, uint8_t perso, BOOL ext, uint8_t *b, long max, long *usati) {
    NSUInteger u = 0; NSRange resto = NSMakeRange(0, 0); NSRange t = R(r);
    if (!b) max = 1L << 30;
    NSData *d = [[s substringWithRange:t] dataUsingEncoding:NSC(e) == NSUnicodeStringEncoding ? NSUTF16LittleEndianStringEncoding : NSC(e) allowLossyConversion:perso != 0];
    if (!d) return 0;
    long n = r.n; u = [d length];
    while (n && (long)u > max) { n--; u = [[[s substringWithRange:NSMakeRange(r.a, n)] dataUsingEncoding:NSC(e) allowLossyConversion:perso != 0] length]; }
    if (b) memcpy(b, [d bytes], u);
    if (usati) *usati = u; (void)resto; return n;
}

// ---------------- attributi, insiemi di caratteri, raccolte ----------------

PUB id CFAttributedStringCreate(void *a, NSString *s, NSDictionary *d) { return [[NSAttributedString alloc] initWithString:s attributes:d]; }
PUB id CFAttributedStringCreateMutable(void *a, long n) { return [NSMutableAttributedString new]; }
PUB id CFAttributedStringCreateMutableCopy(void *a, long n, id s) { return [s mutableCopy]; }
PUB long CFAttributedStringGetLength(NSAttributedString *s) { return [s length]; }
PUB id CFAttributedStringGetString(NSAttributedString *s) { return [s string]; }
PUB void CFAttributedStringReplaceString(NSMutableAttributedString *s, Tratto r, NSString *t) { [s replaceCharactersInRange:R(r) withString:t]; }
PUB void CFAttributedStringSetAttribute(NSMutableAttributedString *s, Tratto r, NSString *k, id v) { if (v) [s addAttribute:k value:v range:R(r)]; else [s removeAttribute:k range:R(r)]; }
PUB id CFAttributedStringGetAttribute(NSAttributedString *s, long i, NSString *k, Tratto *r) { NSRange q; id v = [s attribute:k atIndex:i effectiveRange:&q]; if (r) *r = T(q); return v; }

PUB id CFCharacterSetGetPredefined(long n) {
    switch (n) {
    case 1: return [NSCharacterSet controlCharacterSet]; case 2: return [NSCharacterSet whitespaceCharacterSet]; case 3: return [NSCharacterSet whitespaceAndNewlineCharacterSet];
    case 4: return [NSCharacterSet decimalDigitCharacterSet]; case 5: return [NSCharacterSet letterCharacterSet]; case 6: return [NSCharacterSet lowercaseLetterCharacterSet];
    case 7: return [NSCharacterSet uppercaseLetterCharacterSet]; case 8: return [NSCharacterSet nonBaseCharacterSet]; case 9: return [NSCharacterSet decomposableCharacterSet];
    case 10: return [NSCharacterSet alphanumericCharacterSet]; case 11: return [NSCharacterSet punctuationCharacterSet]; case 12: return [NSCharacterSet illegalCharacterSet];
    case 13: return [NSCharacterSet capitalizedLetterCharacterSet]; case 14: return [NSCharacterSet symbolCharacterSet]; case 15: return [NSCharacterSet newlineCharacterSet];
    }
    return [NSCharacterSet alphanumericCharacterSet];
}
PUB id CFCharacterSetCreateMutable(void *a) { return [NSMutableCharacterSet new]; }
PUB id CFCharacterSetCreateCopy(void *a, id s) { return [s copy]; }
PUB id CFCharacterSetCreateMutableCopy(void *a, id s) { return [s mutableCopy]; }
PUB id CFCharacterSetCreateWithCharactersInString(void *a, NSString *s) { return [[NSCharacterSet characterSetWithCharactersInString:s] retain]; }
PUB id CFCharacterSetCreateWithCharactersInRange(void *a, Tratto r) { return [[NSCharacterSet characterSetWithRange:R(r)] retain]; }
PUB id CFCharacterSetCreateInvertedSet(void *a, NSCharacterSet *s) { return [[s invertedSet] retain]; }
PUB void CFCharacterSetAddCharactersInRange(NSMutableCharacterSet *s, Tratto r) { [s addCharactersInRange:R(r)]; }
PUB void CFCharacterSetAddCharactersInString(NSMutableCharacterSet *s, NSString *t) { [s addCharactersInString:t]; }
PUB void CFCharacterSetRemoveCharactersInRange(NSMutableCharacterSet *s, Tratto r) { [s removeCharactersInRange:R(r)]; }
PUB void CFCharacterSetRemoveCharactersInString(NSMutableCharacterSet *s, NSString *t) { [s removeCharactersInString:t]; }
PUB void CFCharacterSetInvert(NSMutableCharacterSet *s) { [s invert]; }
PUB void CFCharacterSetUnion(NSMutableCharacterSet *s, id t) { [s formUnionWithCharacterSet:t]; }
PUB BOOL CFCharacterSetIsCharacterMember(NSCharacterSet *s, unichar c) { return [s characterIsMember:c]; }
PUB BOOL CFCharacterSetIsLongCharacterMember(NSCharacterSet *s, uint32_t c) { return [s longCharacterIsMember:c]; }

PUB BOOL CFDictionaryContainsKey(NSDictionary *d, id k) { return [d objectForKey:k] != nil; }
PUB void CFDictionaryAddValue(NSMutableDictionary *d, id k, id v) { if (k && v && ![d objectForKey:k]) [d setObject:v forKey:k]; }
PUB void CFDictionaryRemoveAllValues(NSMutableDictionary *d) { [d removeAllObjects]; }
PUB id CFDictionaryCreateCopy(void *a, id d) { return [d copy]; }
PUB id CFDictionaryCreateMutableCopy(void *a, long n, id d) { return [d mutableCopy]; }
PUB void CFDictionaryGetKeysAndValues(NSDictionary *d, id *k, id *v) { NSUInteger n = 0; for (id x in [d allKeys]) { if (k) k[n] = x; if (v) v[n] = [d objectForKey:x]; n++; } }
PUB void CFDictionaryApplyFunction(NSDictionary *d, void (*f)(id, id, void *), void *c) { for (id x in [d allKeys]) f(x, [d objectForKey:x], c); }
PUB long CFArrayGetFirstIndexOfValue(NSArray *a, Tratto r, id v) { NSUInteger i = [a indexOfObject:v inRange:R(r)]; return i == NSNotFound ? -1 : (long)i; }
PUB BOOL CFArrayContainsValue(NSArray *a, Tratto r, id v) { return [a indexOfObject:v inRange:R(r)] != NSNotFound; }
PUB void CFArrayRemoveValueAtIndex(NSMutableArray *a, long i) { [a removeObjectAtIndex:i]; }
PUB void CFArrayRemoveAllValues(NSMutableArray *a) { [a removeAllObjects]; }
PUB void CFArrayInsertValueAtIndex(NSMutableArray *a, long i, id v) { [a insertObject:v atIndex:i]; }
PUB void CFArraySetValueAtIndex(NSMutableArray *a, long i, id v) { if (i == (long)[a count]) [a addObject:v]; else [a replaceObjectAtIndex:i withObject:v]; }
PUB void CFArrayAppendArray(NSMutableArray *a, NSArray *b, Tratto r) { [a addObjectsFromArray:[b subarrayWithRange:R(r)]]; }
PUB void CFArrayGetValues(NSArray *a, Tratto r, id *v) { [a getObjects:v range:R(r)]; }
PUB void CFArrayApplyFunction(NSArray *a, Tratto r, void (*f)(id, void *), void *c) { for (long i = r.a; i < r.a + r.n; i++) f([a objectAtIndex:i], c); }
PUB void CFArraySortValues(NSMutableArray *a, Tratto r, long (*f)(id, id, void *), void *c) { NSArray *o = [[a subarrayWithRange:R(r)] sortedArrayUsingFunction:(NSInteger (*)(id, id, void *))f context:c]; [a replaceObjectsInRange:R(r) withObjectsFromArray:o]; }
PUB id CFSetCreate(void *a, id *v, long n, void *cb) { return [[NSSet alloc] initWithObjects:v count:n]; }
PUB id CFSetCreateMutable(void *a, long n, void *cb) { return [NSMutableSet new]; }
PUB id CFSetCreateMutableCopy(void *a, long n, id s) { return [s mutableCopy]; }
PUB id CFSetCreateCopy(void *a, id s) { return [s copy]; }
PUB long CFSetGetCount(NSSet *s) { return [s count]; }
PUB BOOL CFSetContainsValue(NSSet *s, id v) { return v && [s containsObject:v]; }
PUB id CFSetGetValue(NSSet *s, id v) { return [s member:v]; }
PUB void CFSetGetValues(NSSet *s, id *v) { for (id x in s) *v++ = x; }
PUB void CFSetAddValue(NSMutableSet *s, id v) { if (v) [s addObject:v]; }
PUB void CFSetRemoveValue(NSMutableSet *s, id v) { if (v) [s removeObject:v]; }
PUB void CFSetRemoveAllValues(NSMutableSet *s) { [s removeAllObjects]; }
PUB void CFSetApplyFunction(NSSet *s, void (*f)(id, void *), void *c) { for (id x in [s allObjects]) f(x, c); }
PUB id CFBagCreateMutable(void *a, long n, void *cb) { return [NSCountedSet new]; }
PUB void CFBagAddValue(NSCountedSet *s, id v) { if (v) [s addObject:v]; }
PUB void CFBagRemoveValue(NSCountedSet *s, id v) { if (v) [s removeObject:v]; }
PUB long CFBagGetCountOfValue(NSCountedSet *s, id v) { return v ? [s countForObject:v] : 0; }
PUB id CFDataCreateMutable(void *a, long n) { return [NSMutableData new]; }
PUB id CFDataCreateMutableCopy(void *a, long n, id d) { return [d mutableCopy]; }
PUB id CFDataCreateCopy(void *a, id d) { return [d copy]; }
PUB id CFDataCreateWithBytesNoCopy(void *a, const void *p, long n, void *d) { return [[NSData alloc] initWithBytes:p length:n]; }
PUB void CFDataAppendBytes(NSMutableData *d, const void *p, long n) { [d appendBytes:p length:n]; }
PUB void *CFDataGetMutableBytePtr(NSMutableData *d) { return [d mutableBytes]; }
PUB void CFDataSetLength(NSMutableData *d, long n) { [d setLength:n]; }
PUB void CFDataIncreaseLength(NSMutableData *d, long n) { [d increaseLengthBy:n]; }
PUB void CFDataGetBytes(NSData *d, Tratto r, void *b) { [d getBytes:b range:R(r)]; }
PUB long CFNumberCompare(NSNumber *a, NSNumber *b, void *c) { return [a compare:b]; }
PUB long CFGetRetainCount(id o) { return [o retainCount]; }
PUB id CFCopyDescription(id o) { return [[o description] copy]; }
PUB void *CFGetAllocator(id o) { return 0; }
PUB void *CFAllocatorGetDefault(void) { return 0; }
PUB void *CFAllocatorAllocate(void *a, long n, unsigned long h) { return malloc(n); }
PUB void *CFAllocatorReallocate(void *a, void *p, long n, unsigned long h) { return realloc(p, n); }
PUB void CFAllocatorDeallocate(void *a, void *p) { free(p); }
PUB double kCFCoreFoundationVersionNumber = 1151.16;   // quello di macOS 10.10
PUB id CFBundleGetBundleWithIdentifier(NSString *n) { return [NSBundle bundleWithIdentifier:n]; }
PUB uint32_t CFBundleGetVersionNumber(NSBundle *b) { int x = 0, y = 0, z = 0; sscanf([[[b objectForInfoDictionaryKey:@"CFBundleVersion"] description] UTF8String] ?: "0", "%d.%d.%d", &x, &y, &z); return (uint32_t)((x / 10 << 28) | (x % 10 << 24) | (y % 10 << 20) | (z % 10 << 16) | 0x8000); }
PUB id CFBundleCopyInfoDictionaryInDirectory(NSURL *u) { return [[[NSBundle bundleWithPath:[u path]] infoDictionary] copy]; }
PUB id CFBundleGetInfoDictionary(NSBundle *b) { return [b infoDictionary]; }
PUB id CFLocaleCopyPreferredLanguages(void) { return [[[NSUserDefaults standardUserDefaults] objectForKey:@"AppleLanguages"] copy]; }
PUB id CFLocaleCopyCurrent(void) { return [[NSLocale currentLocale] retain]; }
PUB void CFPreferencesSetValue(NSString *k, id v, id app, id u, id h) { NSUserDefaults *d = [NSUserDefaults standardUserDefaults]; if (v) [d setObject:v forKey:k]; else [d removeObjectForKey:k]; }
PUB id CFPreferencesCopyValue(NSString *k, id app, id u, id h) { return [[[NSUserDefaults standardUserDefaults] objectForKey:k] retain]; }
PUB BOOL CFPreferencesSynchronize(id app, id u, id h) { return [[NSUserDefaults standardUserDefaults] synchronize]; }
PUB BOOL CFPreferencesGetAppBooleanValue(NSString *k, id app, BOOL *ok) { id v = [[NSUserDefaults standardUserDefaults] objectForKey:k]; if (ok) *ok = v != nil; return [v boolValue]; }
PUB long CFPreferencesGetAppIntegerValue(NSString *k, id app, BOOL *ok) { id v = [[NSUserDefaults standardUserDefaults] objectForKey:k]; if (ok) *ok = v != nil; return [v integerValue]; }
typedef struct { uint8_t b[16]; } Id16;
PUB Id16 CFUUIDGetUUIDBytes(NSUUID *u) { Id16 r; [u getUUIDBytes:r.b]; return r; }
PUB id CFUUIDCreateFromString(void *a, NSString *s) { return [[NSUUID alloc] initWithUUIDString:s]; }
PUB id CFURLGetString(NSURL *u) { return [u absoluteString]; }
PUB id CFURLCopyLastPathComponent(NSURL *u) { return [[[u path] lastPathComponent] copy]; }
PUB id CFURLCopyPathExtension(NSURL *u) { return [[[u path] pathExtension] copy]; }
PUB id CFURLCreateCopyAppendingPathComponent(void *a, NSURL *u, NSString *p, BOOL d) { return [[u URLByAppendingPathComponent:p] retain]; }
PUB id CFURLCreateFromFileSystemRepresentation(void *a, const char *p, long n, BOOL d) { return [[NSURL alloc] initFileURLWithPath:[[[NSString alloc] initWithBytes:p length:n encoding:NSUTF8StringEncoding] autorelease]]; }
PUB id CFURLCreateStringByAddingPercentEscapes(void *a, NSString *s, NSString *lascia, NSString *togli, uint32_t e) {
    NSMutableCharacterSet *c = [NSMutableCharacterSet characterSetWithCharactersInString:@"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.!~*'();/?:@&=+$,"];
    if (lascia) [c addCharactersInString:lascia]; if (togli) [c removeCharactersInString:togli]; return [[s stringByAddingPercentEncodingWithAllowedCharacters:c] retain];
}
PUB id CFURLCreateStringByReplacingPercentEscapes(void *a, NSString *s, NSString *l) { return [[s stringByRemovingPercentEncoding] retain]; }

// ---------------- giri d'attesa, orologi, avvisi ----------------

static NSString *modo(NSString *m) { return !m || [m isEqual:@"kCFRunLoopDefaultMode"] ? NSDefaultRunLoopMode : [m isEqual:@"kCFRunLoopCommonModes"] ? NSRunLoopCommonModes : m; }
@interface OSUOrologio : NSObject { @public void (*f)(id, void *); void *info; void (*lascia)(void *); double ogni, quando; NSTimer *t; NSRunLoop *giro; NSMutableArray *modi; BOOL finito; } @end
@implementation OSUOrologio
- (void)metti {
    [t invalidate]; [t release]; t = nil; if (finito || !giro) return;
    double q = quando < 6e10 ? quando : 6e10;   // "mai" sul Mac e' una data lontanissima
    t = [[NSTimer alloc] initWithFireDate:[NSDate dateWithTimeIntervalSinceReferenceDate:q] interval:0 target:self selector:@selector(scatta) userInfo:nil repeats:NO];
    for (NSString *m in modi) [giro addTimer:t forMode:m];
}
- (void)scatta {
    [self retain]; [t release]; t = nil; double prima = quando;
    if (f) f(self, info);
    if (!finito && !t) { if (ogni > 0) { if (quando == prima) { double o = [NSDate timeIntervalSinceReferenceDate]; quando += ogni; if (quando < o) quando = o + ogni; } [self metti]; } else if (quando != prima) [self metti]; }
    [self release];
}
- (void)ferma { if (finito) return; finito = YES; [t invalidate]; [t release]; t = nil; if (lascia && info) { void (*l)(void *) = lascia; lascia = 0; l(info); } }
// Sul Mac un CFRunLoopTimer e' anche un NSTimer: i programmi lo fermano con [timer invalidate] (FileView di BibDesk).
- (void)invalidate { [self ferma]; }
- (BOOL)isValid { return !finito; }
- (void)fire { if (!finito && f) f(self, info); }
- (NSDate *)fireDate { return [NSDate dateWithTimeIntervalSinceReferenceDate:quando < 6e10 ? quando : 6e10]; }
- (void)setFireDate:(NSDate *)d { quando = [d timeIntervalSinceReferenceDate]; [self metti]; }
- (NSTimeInterval)timeInterval { return ogni; }
- (id)userInfo { return nil; }
- (NSTimeInterval)tolerance { return 0; }
- (void)setTolerance:(NSTimeInterval)x { }
- (void)dealloc { [t release]; [modi release]; if (lascia && info) lascia(info); [super dealloc]; }
@end
struct contesto { long v; void *info, *ret, *rel, *desc; };
PUB id CFRunLoopTimerCreate(void *a, double q, double ogni, unsigned long fl, long ord, void (*f)(id, void *), struct contesto *c) { OSUOrologio *o = [OSUOrologio new]; o->f = f; o->info = c ? c->info : 0; if (c && c->info && c->ret) o->info = ((void *(*)(void *))c->ret)(c->info); if (c) o->lascia = c->rel; o->ogni = ogni; o->quando = q; o->modi = [NSMutableArray new]; return o; }
PUB void CFRunLoopAddTimer(NSRunLoop *l, OSUOrologio *o, NSString *m) { if ([(id)o isKindOfClass:[NSTimer class]]) { [l addTimer:(id)o forMode:modo(m)]; return; } [o retain]; o->giro = l; if (![o->modi containsObject:modo(m)]) [o->modi addObject:modo(m)]; [o metti]; }
PUB void CFRunLoopRemoveTimer(NSRunLoop *l, OSUOrologio *o, NSString *m) { if ([(id)o isKindOfClass:[NSTimer class]]) { [(id)o invalidate]; return; } [o->modi removeObject:modo(m)]; if (![o->modi count] && o->giro) { [o->t invalidate]; [o->t release]; o->t = nil; o->giro = nil; [o autorelease]; } }
PUB void CFRunLoopTimerInvalidate(OSUOrologio *o) { if ([(id)o isKindOfClass:[NSTimer class]]) [(id)o invalidate]; else [o ferma]; }
PUB BOOL CFRunLoopTimerIsValid(OSUOrologio *o) { return [(id)o isKindOfClass:[NSTimer class]] ? [(id)o isValid] : !o->finito; }
PUB double CFRunLoopTimerGetNextFireDate(OSUOrologio *o) { return [(id)o isKindOfClass:[NSTimer class]] ? [[(id)o fireDate] timeIntervalSinceReferenceDate] : o->quando; }
PUB void CFRunLoopTimerSetNextFireDate(OSUOrologio *o, double q) { if ([(id)o isKindOfClass:[NSTimer class]]) { [(id)o setFireDate:[NSDate dateWithTimeIntervalSinceReferenceDate:q]]; return; } o->quando = q; [o metti]; }
PUB int CFRunLoopRunInMode(NSString *m, double s, BOOL uno) { [[NSRunLoop currentRunLoop] runMode:modo(m) beforeDate:[NSDate dateWithTimeIntervalSinceNow:s]]; return 3; }
PUB void CFRunLoopStop(id l) { }
PUB void CFRunLoopWakeUp(NSRunLoop *l) { if (l == [NSRunLoop mainRunLoop] && ![NSThread isMainThread]) [NSObject performSelectorOnMainThread:@selector(class) withObject:nil waitUntilDone:NO]; }
// Una sorgente "segnalata" viene servita dal giro in cui sta.
struct sorgente_ctx { long v; void *info, *ret, *rel, *desc, *eq, *hash; void (*prog)(void *, id, id); void (*via)(void *, id, id); void (*fai)(void *); };
@interface OSUSorgenteGiro : NSObject { @public struct sorgente_ctx c; BOOL valida; } @end
@implementation OSUSorgenteGiro - (void)fai { if (valida && c.fai) c.fai(c.info); } @end
PUB id CFRunLoopSourceCreate(void *a, long o, struct sorgente_ctx *c) { OSUSorgenteGiro *s = [OSUSorgenteGiro new]; s->c = *c; s->valida = YES; return s; }
PUB void CFRunLoopAddSource(id l, OSUSorgenteGiro *s, NSString *m) { }
PUB void CFRunLoopRemoveSource(id l, OSUSorgenteGiro *s, NSString *m) { }
PUB void CFRunLoopSourceInvalidate(OSUSorgenteGiro *s) { if ([s isKindOfClass:[OSUSorgenteGiro class]]) s->valida = NO; }
PUB void CFRunLoopSourceSignal(OSUSorgenteGiro *s) { if ([s isKindOfClass:[OSUSorgenteGiro class]]) [s performSelectorOnMainThread:@selector(fai) withObject:nil waitUntilDone:NO]; }

@interface OSUAscolto : NSObject { @public const void *chi; void (*f)(id, const void *, id, const void *, id); } @end
@implementation OSUAscolto - (void)arriva:(NSNotification *)n { f([NSNotificationCenter defaultCenter], chi, [n name], [n object], [n userInfo]); } @end
static NSMutableArray *ascolti;
PUB id CFNotificationCenterGetLocalCenter(void) { return [NSNotificationCenter defaultCenter]; }
PUB id CFNotificationCenterGetDistributedCenter(void) { return [NSNotificationCenter defaultCenter]; }
PUB id CFNotificationCenterGetDarwinNotifyCenter(void) { return [NSNotificationCenter defaultCenter]; }
PUB void CFNotificationCenterAddObserver(NSNotificationCenter *c, const void *chi, void *f, NSString *n, id o, long b) { OSUAscolto *a = [OSUAscolto new]; a->chi = chi; a->f = f; if (!ascolti) ascolti = [NSMutableArray new]; [ascolti addObject:a]; [c addObserver:a selector:@selector(arriva:) name:n object:o]; [a release]; }
PUB void CFNotificationCenterRemoveObserver(NSNotificationCenter *c, const void *chi, NSString *n, id o) { for (OSUAscolto *a in ascolti) if (a->chi == chi) [c removeObserver:a name:n object:o]; }
PUB void CFNotificationCenterRemoveEveryObserver(NSNotificationCenter *c, const void *chi) { for (OSUAscolto *a in [NSArray arrayWithArray:ascolti]) if (a->chi == chi) { [c removeObserver:a]; [ascolti removeObject:a]; } }
PUB void CFNotificationCenterPostNotification(NSNotificationCenter *c, NSString *n, id o, NSDictionary *u, BOOL d) { [c postNotificationName:n object:o userInfo:u]; }

// ---------------- controlli (MD5, SHA) ----------------

struct somma { uint32_t s[8]; uint64_t n; uint8_t b[64]; };
#define RL(x, k) ((x) << (k) | (x) >> (32 - (k)))
static uint32_t be(const uint8_t *p) { return (uint32_t)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }
static void giro_md5(uint32_t *s, const uint8_t *p) {
    static const uint8_t sh[] = { 7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21 }; static uint32_t k[64]; uint32_t w[16], a = s[0], b = s[1], c = s[2], d = s[3];
    if (!k[63]) for (int i = 0; i < 64; i++) k[i] = (uint32_t)(long long)(__builtin_fabs(__builtin_sin(i + 1)) * 4294967296.0);
    memcpy(w, p, 64);
    for (int i = 0; i < 64; i++) {
        uint32_t f; int g;
        if (i < 16) f = (b & c) | (~b & d), g = i; else if (i < 32) f = (d & b) | (~d & c), g = (5 * i + 1) & 15; else if (i < 48) f = b ^ c ^ d, g = (3 * i + 5) & 15; else f = c ^ (b | ~d), g = 7 * i & 15;
        f += a + k[i] + w[g]; a = d; d = c; c = b; b += RL(f, sh[i / 16 * 4 + i % 4]);
    }
    s[0] += a; s[1] += b; s[2] += c; s[3] += d;
}
static void giro_sha1(uint32_t *s, const uint8_t *p) {
    uint32_t w[80], a = s[0], b = s[1], c = s[2], d = s[3], e = s[4];
    for (int i = 0; i < 80; i++) {
        w[i] = i < 16 ? be(p + i * 4) : RL(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
        uint32_t f = i < 20 ? ((b & c) | (~b & d)) + 0x5A827999 : i < 40 ? (b ^ c ^ d) + 0x6ED9EBA1 : i < 60 ? ((b & c) | (b & d) | (c & d)) + 0x8F1BBCDC : (b ^ c ^ d) + 0xCA62C1D6;
        f += RL(a, 5) + e + w[i]; e = d; d = c; c = RL(b, 30); b = a; a = f;
    }
    s[0] += a; s[1] += b; s[2] += c; s[3] += d; s[4] += e;
}
static void giro_sha256(uint32_t *s, const uint8_t *p) {
    static uint32_t k[64]; uint32_t w[64], v[8];
    if (!k[63]) for (int n = 2, i = 0; i < 64; n++) { int primo = 1; for (int j = 2; j * j <= n; j++) if (n % j == 0) primo = 0; if (primo) { long double r = __builtin_cbrtl(n); k[i++] = (uint32_t)((r - (int)r) * 4294967296.0L); } }
    memcpy(v, s, 32);
    #define RR(x, q) RL(x, 32 - (q))
    for (int i = 0; i < 64; i++) {
        w[i] = i < 16 ? be(p + i * 4) : w[i - 16] + (RR(w[i - 15], 7) ^ RR(w[i - 15], 18) ^ w[i - 15] >> 3) + w[i - 7] + (RR(w[i - 2], 17) ^ RR(w[i - 2], 19) ^ w[i - 2] >> 10);
        uint32_t t = v[7] + (RR(v[4], 6) ^ RR(v[4], 11) ^ RR(v[4], 25)) + ((v[4] & v[5]) ^ (~v[4] & v[6])) + k[i] + w[i], u = (RR(v[0], 2) ^ RR(v[0], 13) ^ RR(v[0], 22)) + ((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
        memmove(v + 1, v, 28); v[4] += t; v[0] = t + u;
    }
    for (int i = 0; i < 8; i++) s[i] += v[i];
}
typedef void (*Giro)(uint32_t *, const uint8_t *);
// I programmi riservano a questi conti almeno 92 byte: quanto basta per lo stato qui sotto (la coda si calcola da n).
static int agg(struct somma *c, const uint8_t *p, uint32_t n, Giro g) { while (n) { uint32_t o = c->n & 63, k = 64 - o < n ? 64 - o : n; memcpy(c->b + o, p, k); c->n += k; p += k; n -= k; if (!(c->n & 63)) g(c->s, c->b); } return 1; }
static int fine(uint8_t *o, struct somma *c, Giro g, int parole, int grande) {
    uint64_t bit = c->n * 8; uint8_t z = 0x80, l[8]; agg(c, &z, 1, g); z = 0; while ((c->n & 63) != 56) agg(c, &z, 1, g);
    for (int i = 0; i < 8; i++) l[i] = bit >> (grande ? 56 - i * 8 : i * 8); agg(c, l, 8, g);
    for (int i = 0; i < parole * 4; i++) o[i] = c->s[i / 4] >> (grande ? 24 - i % 4 * 8 : i % 4 * 8); return 1;
}
static const uint32_t I1[5] = { 0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0 }, I2[8] = { 0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19 };
// MD5 e SHA-1 hanno meno spazio nel programma: 16 o 20 byte di stato, 8 di lunghezza, 64 di dati.
struct corta { uint32_t s[5]; uint32_t n; uint8_t b[64]; };
_Static_assert(sizeof(struct corta) <= 92, "stato troppo grande");
#define CORTA(N, parole, g, big) \
    PUB int N##_Init(struct corta *c) { memcpy(c->s, I1, 20); c->n = 0; return 1; } \
    PUB int N##_Update(struct corta *c, const void *p, uint32_t n) { struct somma t; memcpy(t.s, c->s, 20); t.n = c->n; memcpy(t.b, c->b, 64); agg(&t, p, n, g); memcpy(c->s, t.s, 20); c->n = (uint32_t)t.n; memcpy(c->b, t.b, 64); return 1; } \
    PUB int N##_Final(uint8_t *o, struct corta *c) { struct somma t; memcpy(t.s, c->s, 20); t.n = c->n; memcpy(t.b, c->b, 64); return fine(o, &t, g, parole, big); } \
    PUB uint8_t *N(const void *p, uint32_t n, uint8_t *o) { struct somma t; memcpy(t.s, I1, 20); t.n = 0; agg(&t, p, n, g); fine(o, &t, g, parole, big); return o; }
CORTA(CC_MD5, 4, giro_md5, 0)
CORTA(CC_SHA1, 5, giro_sha1, 1)
PUB int CC_SHA256_Init(struct somma *c) { memcpy(c->s, I2, 32); c->n = 0; return 1; }
PUB int CC_SHA256_Update(struct somma *c, const void *p, uint32_t n) { return agg(c, p, n, giro_sha256); }
PUB int CC_SHA256_Final(uint8_t *o, struct somma *c) { return fine(o, c, giro_sha256, 8, 1); }
PUB uint8_t *CC_SHA256(const void *p, uint32_t n, uint8_t *o) { struct somma t; CC_SHA256_Init(&t); agg(&t, p, n, giro_sha256); fine(o, &t, giro_sha256, 8, 1); return o; }

// ---------------- tipi di file e servizi del sistema ----------------

static const char *const TIPI[][3] = { { "public.plain-text", "txt", "text/plain" }, { "public.html", "html", "text/html" }, { "public.png", "png", "image/png" }, { "public.jpeg", "jpg", "image/jpeg" }, { "public.jpeg", "jpeg", "image/jpeg" },
    { "com.compuserve.gif", "gif", "image/gif" }, { "public.tiff", "tiff", "image/tiff" }, { "public.tiff", "tif", "image/tiff" }, { "com.microsoft.bmp", "bmp", "image/bmp" }, { "com.adobe.pdf", "pdf", "application/pdf" }, { "public.rtf", "rtf", "text/rtf" },
    { "public.xml", "xml", "application/xml" }, { "public.mp3", "mp3", "audio/mpeg" }, { "public.mpeg-4", "mp4", "video/mp4" }, { "com.apple.application-bundle", "app", 0 }, { "com.pkware.zip-archive", "zip", "application/zip" }, { 0 } };
// I tipi che il programma dichiara nel suo Info.plist: nome -> { estensioni, mime, a chi si conforma }.
static NSArray *lista(id x) { return !x ? [NSArray array] : [x isKindOfClass:[NSArray class]] ? x : [NSArray arrayWithObject:x]; }
static NSDictionary *dichiarati(void) {
    static NSMutableDictionary *d; if (d) return d; d = [NSMutableDictionary new]; NSDictionary *i = [NSDictionary dictionaryWithContentsOfFile:[[[NSBundle mainBundle] bundlePath] stringByAppendingPathComponent:@"Info.plist"]];
    for (NSString *k in [NSArray arrayWithObjects:@"UTImportedTypeDeclarations", @"UTExportedTypeDeclarations", nil]) for (NSDictionary *t in lista([i objectForKey:k])) { NSString *n = [t objectForKey:@"UTTypeIdentifier"]; if (n) [d setObject:t forKey:[n lowercaseString]]; }
    return d;
}
static NSArray *etichette(NSString *u, int mime) {
    NSMutableArray *r = [NSMutableArray array]; for (int i = 0; u && TIPI[i][0]; i++) if (TIPI[i][mime ? 2 : 1] && !strcasecmp(TIPI[i][0], [u UTF8String])) [r addObject:[NSString stringWithUTF8String:TIPI[i][mime ? 2 : 1]]];
    for (NSString *e in lista([[[dichiarati() objectForKey:[u lowercaseString]] objectForKey:@"UTTypeTagSpecification"] objectForKey:mime ? @"public.mime-type" : @"public.filename-extension"])) if (![r containsObject:e]) [r addObject:e]; return r;
}
PUB id UTTypeCreateAllIdentifiersForTag(NSString *cl, NSString *v, id c) {
    int m = [cl rangeOfString:@"MIME" options:NSCaseInsensitiveSearch].length != 0; NSMutableArray *r = [NSMutableArray new]; if (!v) return r;
    for (NSString *u in dichiarati()) for (NSString *e in etichette(u, m)) if (![e caseInsensitiveCompare:v]) { [r addObject:[[dichiarati() objectForKey:u] objectForKey:@"UTTypeIdentifier"]]; break; }
    for (int i = 0; TIPI[i][0]; i++) if (TIPI[i][m + 1] && !strcasecmp(TIPI[i][m + 1], [v UTF8String])) { NSString *u = [NSString stringWithUTF8String:TIPI[i][0]]; if (![r containsObject:u]) [r insertObject:u atIndex:0]; }
    if (![r count]) [r addObject:[@"dyn." stringByAppendingString:v]]; return r;
}
PUB id UTTypeCreatePreferredIdentifierForTag(NSString *cl, NSString *v, id c) { NSArray *a = UTTypeCreateAllIdentifiersForTag(cl, v, c); id r = [a count] ? [[a objectAtIndex:0] retain] : nil; [a release]; return r; }
PUB id UTTypeCopyPreferredTagWithClass(NSString *u, NSString *cl) { int m = [cl rangeOfString:@"MIME" options:NSCaseInsensitiveSearch].length != 0; NSArray *a = etichette(u, m); return [a count] ? [[a objectAtIndex:0] copy] : [u hasPrefix:@"dyn."] && !m ? [[u substringFromIndex:4] copy] : nil; }
PUB BOOL UTTypeEqual(NSString *a, NSString *b) { return a == b || a && b && [a caseInsensitiveCompare:b] == NSOrderedSame; }
PUB BOOL UTTypeConformsTo(NSString *a, NSString *b) {
    if (UTTypeEqual(a, b)) return YES; if (!a || !b) return NO;
    for (NSString *k in lista([[dichiarati() objectForKey:[a lowercaseString]] objectForKey:@"UTTypeConformsTo"])) if (![k isEqual:a] && UTTypeConformsTo(k, b)) return YES;
    if ([b isEqual:@"public.data"] || [b isEqual:@"public.item"] || [b isEqual:@"public.content"]) return ![a hasSuffix:@"bundle"] && ![a isEqual:@"public.folder"] && ![a isEqual:@"com.apple.package"];
    if ([b isEqual:@"public.image"]) return [[NSArray arrayWithObjects:@"public.png", @"public.jpeg", @"com.compuserve.gif", @"public.tiff", @"com.microsoft.bmp", nil] containsObject:a];
    if ([b isEqual:@"public.text"]) return [[NSArray arrayWithObjects:@"public.plain-text", @"public.html", @"public.rtf", @"public.xml", nil] containsObject:a];
    return NO;
}
PUB id UTTypeCopyDescription(NSString *u) { NSString *s = [[dichiarati() objectForKey:[u lowercaseString]] objectForKey:@"UTTypeDescription"]; return [s ? s : u copy]; }
// GNUstep conosce i documenti per estensione: ogni tipo dichiarato con LSItemContentTypes diventa una voce con il nome dell'UTI, come fa AppKit.
static NSDictionary *info_nuovo; static NSDictionary *(*info_vero)(id, SEL);
// La vede solo GNUstep: il programma legge il suo Info.plist com'e' (Seashore ci cerca i nomi dei suoi tipi).
static NSDictionary *info_bundle(NSBundle *b, SEL s) {
    Dl_info d; if (!info_nuovo || !dladdr(__builtin_return_address(0), &d) || !d.dli_fname || !strstr(d.dli_fname, "gnustep-gui")) return info_vero(b, s);
    return b == [NSBundle mainBundle] ? info_nuovo : info_vero(b, s);
}
void cocoa_tipi(void) {
    NSMutableDictionary *i = [[[[NSBundle mainBundle] infoDictionary] mutableCopy] autorelease]; NSMutableArray *r = [NSMutableArray array]; BOOL c = NO;
    for (NSDictionary *t in lista([i objectForKey:@"CFBundleDocumentTypes"])) { NSArray *l = [t objectForKey:@"LSItemContentTypes"]; if (![l count]) { [r addObject:t]; continue; } c = YES; for (NSString *u in l) { NSMutableDictionary *n = [[t mutableCopy] autorelease]; NSMutableArray *e = [NSMutableArray array]; for (NSString *x in etichette(u, 0)) { [e addObject:[x lowercaseString]]; [e addObject:[x uppercaseString]]; } if ([t objectForKey:@"CFBundleTypeName"]) [n setObject:[t objectForKey:@"CFBundleTypeName"] forKey:@"NSHumanReadableName"]; [n setObject:u forKey:@"CFBundleTypeName"]; [n setObject:e forKey:@"CFBundleTypeExtensions"]; [r addObject:n]; } }
    if (c) { [i setObject:r forKey:@"CFBundleDocumentTypes"]; info_nuovo = [i copy]; } info_vero = (void *)class_replaceMethod([NSBundle class], @selector(infoDictionary), (IMP)info_bundle, "@16@0:8");
}
PUB uint8_t LMGetKbdType(void) { return 40; }
PUB void NSDisableScreenUpdates(void) { }
PUB void NSEnableScreenUpdates(void) { }
PUB int AXIsProcessTrustedWithOptions(id o) { return 0; }
PUB int GetCurrentProcess(uint32_t *p) { if (p) { p[0] = 0; p[1] = 2; } return 0; }
PUB int TransformProcessType(void *p, uint32_t t) { return 0; }
PUB int SetFrontProcess(void *p) { [NSApp activateIgnoringOtherApps:YES]; return 0; }
PUB void *memset_s_(void *p, size_t m, int c, size_t n) { return memset(p, c, n); }
PUB int memset_s(void *p, size_t m, int c, size_t n) { memset(p, c, n < m ? n : m); return 0; }

// La tastiera dei programmi Mac recenti: ogni vista ha un "contesto" a cui passa i tasti.
@interface OSUTastiera : NSObject { @public NSView *v; } @end
extern id cocoa_associato(id, const void *); extern void cocoa_associa(id, const void *, id);
static char k_tastiera;
PUB void cocoa_tasti(NSView *v, SEL s, NSArray *ev) {
    // Le viste nuove ricevono il testo con insertText:replacementRange:, quelle vecchie con insertText:.
    SEL n = @selector(insertText:replacementRange:), o = @selector(insertText:);
    if ([v respondsToSelector:n] && class_getMethodImplementation(object_getClass(v), o) == class_getMethodImplementation([NSResponder class], o)) {
        NSMutableArray *r = [NSMutableArray array];
        for (NSEvent *e in ev) {
            NSString *c = [e characters]; unichar u = [c length] ? [c characterAtIndex:0] : 0;
            if (u >= 32 && u != 127 && (u < 0xF700 || u > 0xF8FF) && !([e modifierFlags] & (NSCommandKeyMask | NSControlKeyMask))) ((void (*)(id, SEL, id, NSRange))class_getMethodImplementation(object_getClass(v), n))(v, n, c, NSMakeRange(NSNotFound, 0));
            else [r addObject:e];
        }
        ev = r;
    }
    if ([ev count]) [v interpretKeyEvents:ev];
}
@implementation OSUTastiera
- (BOOL)handleEvent:(NSEvent *)e { if ([e type] != NSKeyDown) return NO; cocoa_tasti(v, 0, [NSArray arrayWithObject:e]); return YES; }
- (void)discardMarkedText { } - (void)invalidateCharacterCoordinates { } - (void)activate { } - (void)deactivate { } - (id)client { return v; } - (BOOL)acceptsGlyphInfo { return NO; } - (void)setAcceptsGlyphInfo:(BOOL)b { }
- (void)setAllowedInputSourceLocales:(id)l { } - (id)selectedKeyboardInputSource { return @"com.apple.keylayout.Italian"; } - (id)keyboardInputSources { return [NSArray arrayWithObject:@"com.apple.keylayout.Italian"]; }
@end

// ---------------- metodi che GNUstep non ha ----------------
// Ogni classe "PIU_X" qui sotto presta i suoi metodi a X, ma solo quelli che X non ha gia'.

#define PIU(X) @interface PIU_##X : NSObject @end @implementation PIU_##X
PIU(NSView)
- (NSArray *)trackingAreas { return [NSArray array]; }
- (void)setContentFilters:(NSArray *)a { }
- (NSArray *)contentFilters { return [NSArray array]; }
- (NSSize)convertSizeToBacking:(NSSize)s { return s; } - (NSSize)convertSizeFromBacking:(NSSize)s { return s; }
- (NSPoint)convertPointToBacking:(NSPoint)p { return p; } - (NSPoint)convertPointFromBacking:(NSPoint)p { return p; }
- (NSRect)convertRectToBacking:(NSRect)r { return r; } - (NSRect)convertRectFromBacking:(NSRect)r { return r; }
- (NSRect)convertRectToLayer:(NSRect)r { return r; } - (NSRect)convertRectFromLayer:(NSRect)r { return r; }
- (NSRect)backingAlignedRect:(NSRect)r options:(unsigned long long)o { return NSIntegralRect(r); }
- (void)setWantsLayer:(BOOL)b { } - (BOOL)wantsLayer { return NO; } - (id)layer { return nil; } - (void)setLayer:(id)l { }
- (void)setWantsBestResolutionOpenGLSurface:(BOOL)b { } - (BOOL)wantsBestResolutionOpenGLSurface { return NO; } - (void)setLayerContentsRedrawPolicy:(long)p { }
- (void)setPreferredMaxLayoutWidth:(double)w { } - (double)preferredMaxLayoutWidth { return 0; }
- (id)animator { return self; } - (id)inputContext { OSUTastiera *t = cocoa_associato(self, &k_tastiera); if (!t) { t = [OSUTastiera new]; t->v = (NSView *)self; cocoa_associa(self, &k_tastiera, t); [t release]; } return t; } - (BOOL)isInFullScreenMode { return NO; }
- (void)setAccessibilityLabel:(id)s { } - (void)setAccessibilityElement:(BOOL)b { } - (void)setAccessibilityRole:(id)s { } - (void)setAccessibilityTitle:(id)s { } - (void)setAccessibilityHelp:(id)s { }
- (void)setAppearance:(id)a { } - (id)appearance { return nil; } - (id)effectiveAppearance { return nil; }
- (void)setUserInterfaceLayoutDirection:(long)d { } - (long)userInterfaceLayoutDirection { return 0; }
- (id)enclosingMenuItem { return nil; } - (NSEdgeInsets)safeAreaInsets { return NSEdgeInsetsMake(0, 0, 0, 0); }
- (void)removeTrackingArea:(id)t { } - (void)addTrackingArea:(id)t { } - (void)updateTrackingAreas { }
- (id)beginDraggingSessionWithItems:(id)i event:(id)e source:(id)s { return nil; }
- (void)noteFocusRingMaskChanged { } - (NSRect)focusRingMaskBounds { return NSZeroRect; } - (void)drawFocusRingMask { }
@end
PIU(NSWindow)
// Chi mette il contenuto sotto la barra del titolo ne ricava quanto spazio lasciare: qui la barra sta fuori, quindi niente.
- (NSRect)contentLayoutRect { NSSize z = [(NSWindow *)self styleMask] & 0x8000 ? [(NSWindow *)self frame].size : [[(NSWindow *)self contentView] frame].size; return NSMakeRect(0, 0, z.width, z.height); }
- (void)setRestorable:(BOOL)b { } - (BOOL)isRestorable { return NO; } - (void)setRestorationClass:(Class)c { } - (void)invalidateRestorableState { } - (void)disableSnapshotRestoration { }
- (double)backingScaleFactor { return 1; } - (NSRect)convertRectToBacking:(NSRect)r { return r; } - (NSRect)convertRectFromBacking:(NSRect)r { return r; }
- (void)setTitleVisibility:(long)v { } - (long)titleVisibility { return 0; } - (void)setTitlebarAppearsTransparent:(BOOL)b { } - (void)setMovableByWindowBackground:(BOOL)b { }
- (void)setCollectionBehavior:(unsigned long)b { } - (unsigned long)collectionBehavior { return 0; } - (void)setAnimationBehavior:(long)b { } - (void)setTabbingMode:(long)m { } - (void)setTabbingIdentifier:(id)s { }
- (void)setSubtitle:(id)s { } - (void)setToolbarStyle:(long)s { } - (void)setAppearance:(id)a { } - (id)effectiveAppearance { return nil; } - (void)setColorSpace:(id)c { } - (id)colorSpace { return [NSColorSpace deviceRGBColorSpace]; }
- (void)setContentBorderThickness:(double)t forEdge:(long)e { } - (void)setAutorecalculatesContentBorderThickness:(BOOL)b forEdge:(long)e { }
- (void)toggleFullScreen:(id)s { [(NSWindow *)self performZoom:s]; } - (BOOL)isOnActiveSpace { return YES; } - (unsigned long)occlusionState { return 2; } - (BOOL)isSheet { return NO; }
- (void)setStyleMask:(unsigned long)m { } - (void)setAnimations:(id)a { } - (id)animator { return self; } - (void)addTitlebarAccessoryViewController:(id)c { } - (BOOL)inLiveResize { return NO; }
- (void)setRepresentedURL:(NSURL *)u { [(NSWindow *)self setRepresentedFilename:[u path] ? [u path] : @""]; } - (NSURL *)representedURL { NSString *f = [(NSWindow *)self representedFilename]; return [f length] ? [NSURL fileURLWithPath:f] : nil; }
+ (void)setAllowsAutomaticWindowTabbing:(BOOL)b { }
@end
PIU(NSScreen)
- (double)backingScaleFactor { return 1; } - (NSRect)convertRectToBacking:(NSRect)r { return r; } - (NSRect)convertRectFromBacking:(NSRect)r { return r; } - (id)colorSpace { return [NSColorSpace deviceRGBColorSpace]; }
- (NSString *)localizedName { return @"Wolmuti OS"; } + (BOOL)screensHaveSeparateSpaces { return NO; }
@end
PIU(NSApplication)
- (BOOL)setActivationPolicy:(long)p { return YES; } - (long)activationPolicy { return 0; } - (void)disableRelaunchOnLogin { } - (void)enableRelaunchOnLogin { } - (unsigned long)occlusionState { return 2; }
- (void)setAutomaticCustomizeTouchBarMenuItemEnabled:(BOOL)b { } - (void)setAppearance:(id)a { } - (id)effectiveAppearance { return nil; } - (unsigned long)presentationOptions { return 0; } - (void)setPresentationOptions:(unsigned long)o { }
- (BOOL)isFullKeyboardAccessEnabled { return YES; } - (void)activate { [(NSApplication *)self activateIgnoringOtherApps:YES]; }
@end
PIU(NSBundle)
- (NSString *)sharedSupportPath { return [[(NSBundle *)self bundlePath] stringByAppendingPathComponent:@"SharedSupport"]; }
- (NSURL *)sharedSupportURL { return [NSURL fileURLWithPath:[self sharedSupportPath]]; } - (NSURL *)appStoreReceiptURL { return nil; }
- (NSImage *)imageForResource:(NSString *)n { extern NSImage *osu_car_immagine(NSBundle *, NSString *); NSString *f = [(NSBundle *)self pathForImageResource:n]; return f ? [[[NSImage alloc] initWithContentsOfFile:f] autorelease] : osu_car_immagine((NSBundle *)self, n); }
- (NSURL *)URLForImageResource:(NSString *)n { NSString *p = [(NSBundle *)self pathForImageResource:n]; return p ? [NSURL fileURLWithPath:p] : nil; }
@end
PIU(NSProcessInfo)
- (void)disableAutomaticTermination:(id)r { } - (void)enableAutomaticTermination:(id)r { } - (void)disableSuddenTermination { } - (void)enableSuddenTermination { } - (void)setAutomaticTerminationSupportEnabled:(BOOL)b { }
- (VersioneMac)operatingSystemVersion { VersioneMac v = { 13, 6, 0 }; return v; }   // come kern.osproductversion in sys.c e SystemVersion.plist
- (BOOL)isOperatingSystemAtLeastVersion:(VersioneMac)v { return v.majorVersion < 13 || (v.majorVersion == 13 && v.minorVersion <= 6); }
- (id)beginActivityWithOptions:(unsigned long long)o reason:(id)r { return [NSNumber numberWithInt:1]; } - (void)endActivity:(id)a { } - (long)thermalState { return 0; } - (BOOL)isLowPowerModeEnabled { return NO; } - (BOOL)isMacCatalystApp { return NO; }
@end
PIU(NSFont)
+ (NSFont *)monospacedDigitSystemFontOfSize:(double)s weight:(double)w { return w > .2 ? [NSFont boldSystemFontOfSize:s] : [NSFont systemFontOfSize:s]; }
+ (NSFont *)monospacedSystemFontOfSize:(double)s weight:(double)w { return [NSFont userFixedPitchFontOfSize:s]; } + (NSFont *)systemFontOfSize:(double)s weight:(double)w { return w > .2 ? [NSFont boldSystemFontOfSize:s] : [NSFont systemFontOfSize:s]; }
@end
PIU(NSColor)
+ (NSArray *)readableTypesForPasteboard:(NSPasteboard *)p { return [NSArray arrayWithObject:NSColorPboardType]; } + (unsigned long)readingOptionsForType:(NSString *)t pasteboard:(NSPasteboard *)p { return 0; }
#define C(n, r, g, b) + (NSColor *)n { return [NSColor colorWithCalibratedRed:r / 255. green:g / 255. blue:b / 255. alpha:1]; }
C(findHighlightColor, 255, 245, 80) C(linkColor, 0, 104, 218) C(systemBlueColor, 0, 122, 255) C(systemRedColor, 255, 59, 48) C(systemGreenColor, 40, 205, 65) C(systemOrangeColor, 255, 149, 0) C(systemYellowColor, 255, 204, 0) C(systemGrayColor, 142, 142, 147) C(systemPurpleColor, 175, 82, 222) C(systemPinkColor, 255, 45, 85) C(controlAccentColor, 43, 149, 229)
+ (NSColor *)separatorColor { return [NSColor colorWithCalibratedWhite:0 alpha:.12]; } + (NSColor *)labelColor { return [NSColor controlTextColor]; } + (NSColor *)secondaryLabelColor { return [NSColor colorWithCalibratedWhite:0 alpha:.5]; }
+ (NSColor *)tertiaryLabelColor { return [NSColor colorWithCalibratedWhite:0 alpha:.26]; } + (NSColor *)placeholderTextColor { return [NSColor colorWithCalibratedWhite:0 alpha:.26]; } + (NSColor *)unemphasizedSelectedContentBackgroundColor { return [NSColor colorWithCalibratedWhite:.86 alpha:1]; }
+ (NSColor *)selectedContentBackgroundColor { return [NSColor alternateSelectedControlColor]; } + (NSColor *)windowFrameTextColor { return [NSColor controlTextColor]; }
@end
PIU(NSColorSpace)
- (id)CGColorSpace { static id rgb, gray; extern id CGColorSpaceCreateDeviceRGB(void), CGColorSpaceCreateDeviceGray(void); if ([(NSColorSpace *)self numberOfColorComponents] == 1) { if (!gray) gray = CGColorSpaceCreateDeviceGray(); return gray; } if (!rgb) rgb = CGColorSpaceCreateDeviceRGB(); return rgb; }
+ (id)sRGBColorSpace { return [NSColorSpace deviceRGBColorSpace]; } + (id)extendedSRGBColorSpace { return [NSColorSpace deviceRGBColorSpace]; } + (id)displayP3ColorSpace { return [NSColorSpace deviceRGBColorSpace]; } + (id)genericGamma22GrayColorSpace { return [NSColorSpace deviceGrayColorSpace]; }
@end
PIU(NSUserDefaults)
- (id)initWithSuiteName:(id)s { return [(NSUserDefaults *)self init]; }
@end
PIU(NSAlert)
- (void)setShowsSuppressionButton:(BOOL)b { } - (id)suppressionButton { return nil; } - (BOOL)showsSuppressionButton { return NO; }
@end
PIU(NSSavePanel)
- (void)setAccessoryViewDisclosed:(BOOL)b { } - (void)setShowsTagField:(BOOL)b { } - (void)setIdentifier:(id)s { }
@end
PIU(NSTextView)
- (void)setGrammarCheckingEnabled:(BOOL)b { }
- (BOOL)isGrammarCheckingEnabled { return NO; }
- (void)setAutomaticQuoteSubstitutionEnabled:(BOOL)b { } - (void)setAutomaticDashSubstitutionEnabled:(BOOL)b { } - (void)setAutomaticLinkDetectionEnabled:(BOOL)b { } - (void)setAutomaticTextReplacementEnabled:(BOOL)b { } - (void)setAutomaticSpellingCorrectionEnabled:(BOOL)b { }
- (void)setAutomaticDataDetectionEnabled:(BOOL)b { } - (void)setUsesAdaptiveColorMappingForDarkAppearance:(BOOL)b { } - (void)setUsesFindBar:(BOOL)b { } - (void)setIncrementalSearchingEnabled:(BOOL)b { }
@end
PIU(NSSegmentedCell)
- (void)setImageScaling:(long)s forSegment:(long)i { } - (void)setShowsMenuIndicator:(BOOL)b forSegment:(long)i { }
@end
PIU(NSSegmentedControl)
- (long)tagForSegment:(long)n { return [(id)[(id)self cell] tagForSegment:n]; }
- (void)setTag:(long)t forSegment:(long)n { [(id)[(id)self cell] setTag:t forSegment:n]; }
- (void)setSegmentDistribution:(long)n { }
- (long)segmentDistribution { return 0; }
- (void)setToolTip:(NSString *)t forSegment:(long)n { }
- (void)setImageScaling:(long)s forSegment:(long)i { } - (void)setShowsMenuIndicator:(BOOL)b forSegment:(long)i { }
@end
PIU(NSCell)
- (void)setAllowsExpansionToolTips:(BOOL)b { } - (void)setUserInterfaceLayoutDirection:(long)d { }
@end
// Chi modifica un testo si annuncia al documento.
static NSArray *osu_modifiche(id chi);
#define MODIFICHE - (BOOL)osuConferma { for (NSValue *v in osu_modifiche(self)) { id o = [v pointerValue]; if ([o respondsToSelector:@selector(commitEditing)] && ![o commitEditing]) return NO; } return YES; } \
    - (void)objectDidBeginEditing:(id)o { osu_modifica(self, o, YES); } - (void)objectDidEndEditing:(id)o { osu_modifica(self, o, NO); }
extern id cocoa_associato(id, const void *); extern void cocoa_associa(id, const void *, id);
static char k_modifiche;
static NSArray *osu_modifiche(id chi) { return [[cocoa_associato(chi, &k_modifiche) copy] autorelease]; }
static void osu_modifica(id chi, id o, BOOL si) { NSMutableArray *l = cocoa_associato(chi, &k_modifiche); if (!l) { if (!si) return; l = [NSMutableArray array]; cocoa_associa(chi, &k_modifiche, l); }
    if (!o) return; NSValue *v = [NSValue valueWithPointer:o]; // senza tenere in vita chi modifica: potrebbe finire insieme al documento
    if (si) [l addObject:v]; else { NSUInteger i = [l indexOfObject:v]; if (i != NSNotFound) [l removeObjectAtIndex:i]; }
}
PIU(NSDocument) MODIFICHE
@end
// Prima di salvare, il testo che si sta scrivendo entra nel documento.
static void (*salva_vera)(id, SEL, id, SEL, void *);
static void salva(NSDocument *d, SEL s, id a, SEL b, void *c) {
    for (id w in [d windowControllers]) [w osuConferma]; [d osuConferma];
    // Quelle modifiche contano come fatte prima del salvataggio, non dopo.
    NSUndoManager *u = [d undoManager]; for (int i = 0; i < 8 && [u groupsByEvent] && [u groupingLevel] > 0; i++) [u endUndoGrouping];
    salva_vera(d, s, a, b, c);
}
// Gli errori di AppKit senza testo: una frase al posto di dominio e numero.
const char *dice(const char *it, const char *en);   // carica.c
static NSString *(*descrive_vero)(id, SEL);
static NSString *descrive(NSError *e, SEL s) {
    NSString *t = nil; NSDictionary *u = [e userInfo]; 
    if ([[e domain] isEqual:NSCocoaErrorDomain] && ![u objectForKey:NSLocalizedDescriptionKey] && ![u objectForKey:NSLocalizedFailureReasonErrorKey]) switch ([e code]) {
        case 4: case 260: t = [NSString stringWithUTF8String:dice("Il file non esiste.", "The file does not exist.")]; break;
        case 257: t = [NSString stringWithUTF8String:dice("Non hai il permesso di aprire il file.", "You don't have permission to open the file.")]; break;
        case 256: case 259: t = [NSString stringWithUTF8String:dice("Il file non si può aprire.", "The file couldn't be opened.")]; break;
        case 513: t = [NSString stringWithUTF8String:dice("Non hai il permesso di salvare il file.", "You don't have permission to save the file.")]; break;
        case 512: t = [NSString stringWithUTF8String:dice("Il file non si può salvare.", "The file couldn't be saved.")]; break;
        case 640: t = [NSString stringWithUTF8String:dice("Non c'è più spazio sul disco.", "There isn't enough space on the disk.")]; break;
    }
    if (t && [u objectForKey:NSFilePathErrorKey]) t = [NSString stringWithFormat:@"%@: %@", [[u objectForKey:NSFilePathErrorKey] lastPathComponent], t];
    return t ? t : descrive_vero(e, s);
}
// Gli strumenti di macOS che qui non ci sono (hdiutil, defaults, osascript...): su macOS esistono sempre,
// quindi i programmi non si aspettano un'eccezione. Il comando parte e fallisce (codice 1).
static NSString *(*percorso_vero)(id, SEL);
static NSString *percorso_strumento(NSTask *t, SEL s) {
    NSString *v = percorso_vero(t, s), *p;
    if (v || !(p = [t launchPath])) return v;
    static const char *const dove[] = { "/usr/bin/", "/usr/sbin/", "/bin/", "/sbin/", "/usr/libexec/", "/System/", 0 };
    for (int i = 0; dove[i]; i++) if ([p hasPrefix:[NSString stringWithUTF8String:dove[i]]]) return @"/bin/false";
    return v;
}
// Il primo NSDocumentController creato (spesso dal file delle finestre) diventa quello comune e non va piu' liberato.
static id (*docc_vero)(id, SEL);
static id docc_init(id o, SEL s) { static int fatto; o = docc_vero(o, s); if (o && !fatto) { fatto = 1; [o retain]; } return o; }
// NSCollectionView: in GNUstep makeItemWithIdentifier: richiama la sorgente dei dati, che a sua volta chiama
// makeItem... (giro senza fine). Come su macOS: si crea un oggetto della classe registrata per quel nome.
static NSMutableDictionary *coll_classi;   // "indirizzo della vista/nome" -> classe
static NSString *coll_chiave(id v, id nome) { return [NSString stringWithFormat:@"%p/%@", v, nome]; }
static void coll_registra(id v, SEL s, Class c, id nome) { if (!coll_classi) coll_classi = [NSMutableDictionary new]; if (c && nome) [coll_classi setObject:c forKey:coll_chiave(v, nome)]; }
static id coll_crea(id v, SEL s, id nome, NSIndexPath *dove) {
    Class c = [coll_classi objectForKey:coll_chiave(v, nome)]; if (!c) c = [NSCollectionViewItem class];
    NSCollectionViewItem *e = [[[c alloc] initWithNibName:nil bundle:nil] autorelease];
    @try { if (![e view]) [e setView:[[[NSView alloc] initWithFrame:NSZeroRect] autorelease]]; } @catch (id x) { [e setView:[[[NSView alloc] initWithFrame:NSZeroRect] autorelease]]; }
    id a = nil, b = nil; object_getInstanceVariable(v, "_itemsToIndexPaths", (void **)&a); object_getInstanceVariable(v, "_indexPathsToItems", (void **)&b);
    if (dove) { [a setObject:dove forKey:e]; [b setObject:e forKey:dove]; }
    return e;
}
// Su macOS addSubview: non passa dalla addSubview:positioned:relativeTo: della sottoclasse. Chi ridefinisce la
// seconda per girare le viste a una vista interna (SKGradientView di Skim) qui finiva per aggiungere la vista a se stessa.
static void (*sopra_vero)(id, SEL, id, NSInteger, id);
static void aggiungi_vista(NSView *v, SEL s, NSView *figlia) { sopra_vero(v, @selector(addSubview:positioned:relativeTo:), figlia, NSWindowAbove, nil); }
// Tabelle "deboli" (NSHashTable, NSMapTable): qui un riferimento debole non si azzera quando l'oggetto muore
// e resterebbe un puntatore a memoria liberata (KVOController in Paintbrush). Si tengono come forti.
static IMP pf_init_v;
static id pf_init(id o, SEL s, NSUInteger opz) { NSUInteger mem = opz & 0xff; if (mem == 1 || mem == 5) opz &= ~(NSUInteger)0xff; return ((id (*)(id, SEL, NSUInteger))pf_init_v)(o, s, opz); }
void cocoa_salva(void) {
    { Method m = class_getInstanceMethod(objc_getClass("NSConcretePointerFunctions"), @selector(initWithOptions:)); if (!m) m = class_getInstanceMethod(objc_getClass("NSPointerFunctions"), @selector(initWithOptions:)); if (m) { pf_init_v = method_getImplementation(m); method_setImplementation(m, (IMP)pf_init); } }
    { extern void cocoa_ctx_rep(void); cocoa_ctx_rep(); }
    sopra_vero = (void *)class_getMethodImplementation(objc_getClass("NSView"), @selector(addSubview:positioned:relativeTo:));
    class_replaceMethod(objc_getClass("NSView"), @selector(addSubview:), (IMP)aggiungi_vista, "v24@0:8@16");
    class_replaceMethod(objc_getClass("NSCollectionView"), @selector(registerClass:forItemWithIdentifier:), (IMP)coll_registra, "v32@0:8#16@24");
    class_replaceMethod(objc_getClass("NSCollectionView"), @selector(makeItemWithIdentifier:forIndexPath:), (IMP)coll_crea, "@32@0:8@16@24");
    docc_vero = (void *)class_replaceMethod(objc_getClass("NSDocumentController"), @selector(init), (IMP)docc_init, "@16@0:8");
    percorso_vero = (void *)class_replaceMethod([NSTask class], @selector(validatedLaunchPath), (IMP)percorso_strumento, "@16@0:8");
    descrive_vero = (void *)class_replaceMethod([NSError class], @selector(localizedDescription), (IMP)descrive, "@16@0:8");
    salva_vera = (void *)class_replaceMethod([NSDocument class], @selector(saveDocumentWithDelegate:didSaveSelector:contextInfo:), (IMP)salva, "v@:@:^v"); }
PIU(NSWindowController) MODIFICHE @end
PIU(NSViewController) MODIFICHE @end
PIU(NSTableView)
- (void)enumerateAvailableRowViewsUsingBlock:(void *)b { }
- (void)setStronglyReferencesItems:(BOOL)b { } - (void)setAllowsTypeSelect:(BOOL)b { } - (void)setDraggingDestinationFeedbackStyle:(long)s { } - (void)setFloatsGroupRows:(BOOL)b { }
@end
PIU(NSData)
+ (id)osu_leggi:(NSString *)p errore:(NSError **)e { NSData *d = p ? [NSData dataWithContentsOfFile:p] : nil; if (e) *e = d ? nil : [NSError errorWithDomain:NSCocoaErrorDomain code:260 userInfo:nil]; return d; }
+ (id)dataWithContentsOfFile:(NSString *)p options:(unsigned long)o error:(NSError **)e { return [self osu_leggi:p errore:e]; } + (id)dataWithContentsOfURL:(NSURL *)u options:(unsigned long)o error:(NSError **)e { return [self osu_leggi:[u path] errore:e]; }
- (id)initWithContentsOfFile:(NSString *)p options:(unsigned long)o error:(NSError **)e { NSData *d = [[NSData class] osu_leggi:p errore:e]; [self release]; return [d retain]; } - (id)initWithContentsOfURL:(NSURL *)u options:(unsigned long)o error:(NSError **)e { NSData *d = [[NSData class] osu_leggi:[u path] errore:e]; [self release]; return [d retain]; }
- (id)initWithBase64Encoding:(NSString *)s { return [(NSData *)self initWithBase64EncodedString:s options:0]; } - (NSString *)base64Encoding { return [(NSData *)self base64EncodedStringWithOptions:0]; }
@end
PIU(NSArray)
+ (id)arrayWithContentsOfURL:(NSURL *)u error:(NSError **)e { if (e) *e = nil; return [NSArray arrayWithContentsOfFile:[u path]]; }
@end
PIU(NSDictionary)
+ (id)dictionaryWithContentsOfURL:(NSURL *)u error:(NSError **)e { if (e) *e = nil; return [NSDictionary dictionaryWithContentsOfFile:[u path]]; }
@end
PIU(NSFileManager)
- (NSString *)destinationOfSymbolicLinkAtPath:(NSString *)p error:(NSError **)e { if (e) *e = nil; return [(NSFileManager *)self pathContentOfSymbolicLinkAtPath:p]; }
- (BOOL)trashItemAtURL:(NSURL *)u resultingItemURL:(NSURL **)r error:(NSError **)e {
    NSString *c = [NSHomeDirectory() stringByAppendingPathComponent:@".local/share/Trash/files"], *n = [[u path] lastPathComponent]; NSFileManager *f = (id)self;
    [f createDirectoryAtPath:c withIntermediateDirectories:YES attributes:nil error:NULL]; NSString *d = [c stringByAppendingPathComponent:n];
    for (int i = 2; [f fileExistsAtPath:d]; i++) d = [c stringByAppendingPathComponent:[NSString stringWithFormat:@"%@ %d%@%@", [n stringByDeletingPathExtension], i, [[n pathExtension] length] ? @"." : @"", [n pathExtension]]];
    if (![f moveItemAtPath:[u path] toPath:d error:e]) return NO; if (r) *r = [NSURL fileURLWithPath:d]; return YES;
}
@end
PIU(NSWorkspace)
- (NSString *)typeOfFile:(NSString *)p error:(NSError **)e { BOOL d = NO; if (e) *e = nil; if (![[NSFileManager defaultManager] fileExistsAtPath:p isDirectory:&d]) { if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:260 userInfo:nil]; return nil; } NSString *x = [p pathExtension]; if (![x length]) return d ? @"public.folder" : @"public.data"; return [UTTypeCreatePreferredIdentifierForTag(@"public.filename-extension", x, nil) autorelease]; }
- (BOOL)type:(NSString *)a conformsToType:(NSString *)b { return UTTypeConformsTo(a, b); } - (NSString *)preferredFilenameExtensionForType:(NSString *)t { return [UTTypeCopyPreferredTagWithClass(t, @"public.filename-extension") autorelease]; } - (BOOL)filenameExtension:(NSString *)x isValidForType:(NSString *)t { for (NSString *k in etichette(t, 0)) if (![k caseInsensitiveCompare:x]) return YES; return NO; } - (NSString *)localizedDescriptionForType:(NSString *)t { return [UTTypeCopyDescription(t) autorelease]; }
- (NSURL *)URLForApplicationToOpenURL:(NSURL *)u { return nil; } - (NSURL *)URLForApplicationWithBundleIdentifier:(NSString *)s { return nil; } - (id)notificationCenter { return [NSNotificationCenter defaultCenter]; }
- (BOOL)accessibilityDisplayShouldReduceMotion { return NO; } - (BOOL)accessibilityDisplayShouldReduceTransparency { return NO; } - (BOOL)accessibilityDisplayShouldIncreaseContrast { return NO; }
- (void)activateFileViewerSelectingURLs:(NSArray *)l { if ([l count]) [(NSWorkspace *)self openFile:[[[l objectAtIndex:0] path] stringByDeletingLastPathComponent]]; }
@end
PIU(NSCalendar)
- (BOOL)isDateInToday:(NSDate *)d { return [self osu_giorno:d uguale:[NSDate date]]; } - (BOOL)isDateInYesterday:(NSDate *)d { return [self osu_giorno:d uguale:[NSDate dateWithTimeIntervalSinceNow:-86400]]; }
- (BOOL)osu_giorno:(NSDate *)a uguale:(NSDate *)b { unsigned u = NSYearCalendarUnit | NSMonthCalendarUnit | NSDayCalendarUnit; NSDateComponents *x = [(NSCalendar *)self components:u fromDate:a], *y = [(NSCalendar *)self components:u fromDate:b]; return [x day] == [y day] && [x month] == [y month] && [x year] == [y year]; }
@end
PIU(NSEvent)
- (double)magnification { return 0; } - (long)stage { return 0; } - (id)trackingArea { return nil; } - (long)phase { return 0; } - (long)momentumPhase { return 0; } - (BOOL)hasPreciseScrollingDeltas { return NO; }
- (double)scrollingDeltaX { return [(NSEvent *)self deltaX]; } - (double)scrollingDeltaY { return [(NSEvent *)self deltaY]; } - (BOOL)isDirectionInvertedFromDevice { return NO; }
@end
PIU(NSImage)
- (void)lockFocusFlipped:(BOOL)b { [(NSImage *)self lockFocus]; } - (void)setAccessibilityDescription:(id)s { } - (id)accessibilityDescription { return nil; } - (void)setCapInsets:(NSEdgeInsets)i { }
+ (id)imageWithSize:(NSSize)z flipped:(BOOL)f drawingHandler:(id)b { NSImage *i = [[[NSImage alloc] initWithSize:z] autorelease]; if (z.width < 1 || z.height < 1) return i; [i setFlipped:f]; [i lockFocus]; (*(BOOL (**)(id, NSRect))((char *)b + 16))(b, NSMakeRect(0, 0, z.width, z.height)); [i unlockFocus]; [i setFlipped:NO]; return i; }
@end
PIU(NSMenuItem)
- (void)setHidden:(BOOL)b { } - (BOOL)isHidden { return NO; } - (BOOL)isHiddenOrHasHiddenAncestor { return NO; } - (void)setAllowsKeyEquivalentWhenHidden:(BOOL)b { }
@end
PIU(NSPasteboard)
- (long)clearContents { [(NSPasteboard *)self declareTypes:[NSArray array] owner:nil]; return [(NSPasteboard *)self changeCount]; }
- (NSArray *)readObjectsForClasses:(NSArray *)l options:(id)o {
    NSMutableArray *r = [NSMutableArray array]; NSPasteboard *b = (id)self; id x;
    for (Class c in l) { if ([r count]) break;
        if (c == [NSURL class]) { for (NSString *f in [[b types] containsObject:NSFilenamesPboardType] ? [b propertyListForType:NSFilenamesPboardType] : nil) [r addObject:[NSURL fileURLWithPath:f]]; if (![r count] && [[b types] containsObject:NSURLPboardType] && (x = [NSURL URLFromPasteboard:b])) [r addObject:x]; }
        else if (c == [NSString class] && (x = [b stringForType:NSStringPboardType])) [r addObject:x]; else if (c == [NSImage class] && [NSImage canInitWithPasteboard:b] && (x = [[[NSImage alloc] initWithPasteboard:b] autorelease])) [r addObject:x]; }
    return r;
}
- (BOOL)writeObjects:(NSArray *)l {
    NSPasteboard *b = (id)self; NSMutableArray *f = [NSMutableArray array]; NSString *t = nil; NSImage *i = nil; for (id x in l) { if ([x isKindOfClass:[NSURL class]] && [x isFileURL]) [f addObject:[x path]]; else if ([x isKindOfClass:[NSURL class]]) t = [x absoluteString]; else if ([x isKindOfClass:[NSString class]]) t = x; else if ([x isKindOfClass:[NSAttributedString class]]) t = [x string]; else if ([x isKindOfClass:[NSImage class]]) i = x; }
    NSMutableArray *k = [NSMutableArray array]; if ([f count]) [k addObject:NSFilenamesPboardType]; if (t) [k addObject:NSStringPboardType]; if (i) [k addObject:NSTIFFPboardType]; if (![k count]) return NO; [b declareTypes:k owner:nil]; if ([f count]) [b setPropertyList:f forType:NSFilenamesPboardType]; if (t) [b setString:t forType:NSStringPboardType]; if (i) [b setData:[i TIFFRepresentation] forType:NSTIFFPboardType]; return YES;
}
- (BOOL)canReadObjectForClasses:(NSArray *)c options:(id)o { return [[(NSPasteboard *)self readObjectsForClasses:c options:o] count] > 0; }
- (BOOL)canReadItemWithDataConformingToTypes:(NSArray *)t { return [(NSPasteboard *)self availableTypeFromArray:t] != nil; }
@end
PIU(NSOpenGLView)
- (void)setWantsExtendedDynamicRangeOpenGLSurface:(BOOL)b { }
@end

// Aggiunge il metodo solo se la classe non lo ha: quello di GNUstep vince sempre.
PUB void cocoa_aggiunte(void) {
    int n = objc_getClassList(NULL, 0); Class *l = malloc((n + 64) * sizeof *l); n = objc_getClassList(l, n);
    for (int i = 0; i < n; i++) {
        const char *s = class_getName(l[i]); if (strncmp(s, "PIU_", 4)) continue;
        Class c = objc_getClass(s + 4); if (!c) continue;
        for (int j = 0; j < 2; j++) {
            Class da = j ? object_getClass((id)l[i]) : l[i], a = j ? object_getClass((id)c) : c; unsigned k = 0; Method *m = class_copyMethodList(da, &k);
            for (unsigned q = 0; q < k; q++) if (!class_getInstanceMethod(a, method_getName(m[q]))) class_addMethod(a, method_getName(m[q]), method_getImplementation(m[q]), method_getTypeEncoding(m[q]));
            free(m);
        }
    }
    free(l);
}

// Cose che i programmi impostano e che qui non cambiano l'aspetto, piu' i segnalibri dei file (qui: il percorso).
PIU(NSControl)
- (void)setControlSize:(unsigned long)n { if ([[self cell] respondsToSelector:_cmd]) [[self cell] setControlSize:n]; }
@end
PIU(NSSplitViewItem)
- (void)setCanCollapse:(BOOL)b { Ivar i = class_getInstanceVariable(object_getClass(self), "_canCollapse"); if (i) *((BOOL *)self + ivar_getOffset(i)) = b; }
@end
PIU(NSURL)
+ (NSURL *)URLByResolvingBookmarkData:(NSData *)d options:(unsigned long)o relativeToURL:(NSURL *)r bookmarkDataIsStale:(BOOL *)v error:(NSError **)e {
    NSString *t = [[[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] autorelease]; NSURL *u = [t hasPrefix:@"file:"] ? [NSURL URLWithString:t] : nil;
    if (v) *v = NO;
    if (u && ![[NSFileManager defaultManager] fileExistsAtPath:[u path]]) u = nil;
    if (e) *e = u ? nil : [NSError errorWithDomain:NSCocoaErrorDomain code:4 userInfo:nil];
    return u;
}
+ (NSDictionary *)resourceValuesForKeys:(NSArray *)k fromBookmarkData:(NSData *)d {
    NSString *t = [[[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] autorelease]; return [[NSURL URLWithString:t] resourceValuesForKeys:k error:NULL];
}
- (NSDictionary *)resourceValuesForKeys:(NSArray *)k error:(NSError **)e {
    NSMutableDictionary *r = [NSMutableDictionary dictionary]; if (e) *e = nil;
    for (NSString *n in k) { id v = nil; if ([self getResourceValue:&v forKey:n error:NULL] && v) [r setObject:v forKey:n]; }
    return r;
}
- (NSData *)bookmarkDataWithOptions:(unsigned long)o includingResourceValuesForKeys:(NSArray *)k relativeToURL:(NSURL *)r error:(NSError **)e { if (e) *e = nil; return [[self absoluteString] dataUsingEncoding:NSUTF8StringEncoding]; }
@end
PIU(NSBitmapImageRep)
- (id)bitmapImageRepByRetaggingWithColorSpace:(id)c { return self; }
- (id)bitmapImageRepByConvertingToColorSpace:(id)c renderingIntent:(long)n { return self; }
@end
PIU(NSSharingService)
+ (NSArray *)sharingServicesForItems:(NSArray *)a { return [NSArray array]; }
@end
PIU(NSAnimationContext)
+ (void)runAnimationGroup:(void *)b { [self runAnimationGroup:b completionHandler:NULL]; }
@end
