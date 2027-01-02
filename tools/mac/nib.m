// Wolmuti OS - componenti Mac: legge le finestre nel formato NIBArchive, quello dei programmi recenti.
// Le trasforma nell'archivio a chiavi di sempre (NSKeyedArchiver), che GNUstep sa gia' leggere.
// Formato ricavato osservando i file; nessun codice di Apple. Licenza: GPL 2 o successiva.
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
#include <string.h>

typedef struct { const uint8_t *d; unsigned long n, p; BOOL male; } Lettore;
typedef struct { unsigned chiave; uint8_t tipo; union { int64_t i; double r; struct { unsigned long da, n; } dati; } v; } Valore;
typedef struct { unsigned classe, da, n; } Oggetto;

static uint32_t u32(const uint8_t *p) { uint32_t v; memcpy(&v, p, 4); return v; }
static BOOL ci_sono(Lettore *l, unsigned long n) { if (l->male || l->p > l->n || n > l->n - l->p) { l->male = YES; return NO; } return YES; }
// Numeri a gruppi di 7 bit, dal meno significativo: il bit alto segna l'ultimo gruppo.
static unsigned long numero(Lettore *l) {
    unsigned long r = 0;
    for (int s = 0; s < 35; s += 7) { if (!ci_sono(l, 1)) return 0; uint8_t b = l->d[l->p++]; r |= (unsigned long)(b & 127) << s; if (b & 128) return r; }
    l->male = YES; return 0;
}

static id uid(unsigned long n) { return [NSDictionary dictionaryWithObject:[NSNumber numberWithUnsignedLong:n] forKey:@"CF$UID"]; }
static BOOL uno_di(NSString *c, NSString *a, NSString *b) { return [c isEqual:a] || [c isEqual:b]; }

typedef struct { Lettore l; NSMutableArray *chiavi, *classi; Valore *v; Oggetto *o; unsigned nv, no; NSMutableArray *oggetti; NSMutableDictionary *uid_classi; } Archivio;

static Valore *cerca(Archivio *a, Oggetto *o, NSString *k) {
    for (unsigned i = 0; i < o->n; i++) if ([[a->chiavi objectAtIndex:a->v[o->da + i].chiave] isEqual:k]) return &a->v[o->da + i];
    return NULL;
}
static NSData *dati(Archivio *a, Valore *v) { return v && v->tipo == 8 ? [NSData dataWithBytes:a->l.d + v->v.dati.da length:v->v.dati.n] : nil; }
static id valore(Archivio *a, Valore *v) {
    switch (v->tipo) {
    case 0: case 1: case 2: case 3: return [NSNumber numberWithLongLong:v->v.i];
    case 4: return [NSNumber numberWithBool:NO];
    case 5: return [NSNumber numberWithBool:YES];
    case 6: case 7: return [NSNumber numberWithDouble:v->v.r];
    case 8: return dati(a, v);
    case 10: return uid(v->v.i + 1);   // al posto 0 c'e' "$null"
    }
    return uid(0);
}
static id uid_classe(Archivio *a, NSString *nome) {
    id u = [a->uid_classi objectForKey:nome]; if (u) return u;
    // Le classi vanno in fondo, dopo gli oggetti.
    u = uid(1 + a->no + [a->uid_classi count]); [a->uid_classi setObject:u forKey:nome];
    return u;
}
static id oggetto(Archivio *a, Oggetto *o) {
    NSString *c = [a->classi objectAtIndex:o->classe]; Valore *v;
    if (uno_di(c, @"NSString", @"NSMutableString")) {
        NSString *s = [[[NSString alloc] initWithData:dati(a, cerca(a, o, @"NS.bytes")) encoding:NSUTF8StringEncoding] autorelease]; return s ? s : @"";
    }
    if (uno_di(c, @"NSData", @"NSMutableData")) { NSData *d = dati(a, cerca(a, o, @"NS.bytes")); return d ? d : [NSData data]; }
    if ([c isEqual:@"NSNumber"]) {
        if ((v = cerca(a, o, @"NS.boolval"))) return [NSNumber numberWithBool:v->tipo == 5 || v->tipo < 4 && v->v.i];
        if ((v = cerca(a, o, @"NS.intval")) || (v = cerca(a, o, @"NS.dblval"))) return valore(a, v);
    }
    NSMutableDictionary *r = [NSMutableDictionary dictionaryWithObject:uid_classe(a, c) forKey:@"$class"];
    BOOL diz = uno_di(c, @"NSDictionary", @"NSMutableDictionary");
    if (diz || uno_di(c, @"NSArray", @"NSMutableArray") || uno_di(c, @"NSSet", @"NSMutableSet") || uno_di(c, @"NSOrderedSet", @"NSMutableOrderedSet")) {
        NSMutableArray *k = [NSMutableArray array], *q = [NSMutableArray array]; int pari = 0;
        for (unsigned i = 0; i < o->n; i++) { v = &a->v[o->da + i]; if (![[a->chiavi objectAtIndex:v->chiave] isEqual:@"UINibEncoderEmptyKey"]) continue; [diz && !(pari++ & 1) ? k : q addObject:valore(a, v)]; }
        if (diz) [r setObject:k forKey:@"NS.keys"];
        [r setObject:q forKey:@"NS.objects"]; return r;
    }
    for (unsigned i = 0; i < o->n; i++) { v = &a->v[o->da + i]; if (v->tipo != 9) [r setObject:valore(a, v) forKey:[a->chiavi objectAtIndex:v->chiave]]; }
    if ([c isEqual:@"NSLocalizableString"] && ![r objectForKey:@"NSDev"]) {
        // Senza il testo dello sviluppatore vale quello scritto nel file.
        NSString *s = [[[NSString alloc] initWithData:dati(a, cerca(a, o, @"NS.bytes")) encoding:NSUTF8StringEncoding] autorelease]; if (s) return s;
    }
    return r;
}

static NSInteger per_uid(id a, id b, void *c) { return [[[(id)c objectForKey:a] objectForKey:@"CF$UID"] compare:[[(id)c objectForKey:b] objectForKey:@"CF$UID"]]; }

// Scrittura dell'archivio in formato binario. Quella di GNUstep confronta ogni dizionario con tutti gli altri
// per non ripeterli: con una finestra grande ci mette un minuto su un computer lento (Platypus). Qui ogni oggetto
// si scrive una volta sola e soltanto le stringhe uguali si mettono in comune.
typedef struct { NSMutableArray *pezzi; NSMutableDictionary *stringhe; } Scrivano;
static void pl_num(NSMutableData *d, uint8_t tipo, unsigned long long n, int forza) {
    int k = forza ? forza : n < 256 ? 1 : n < 65536 ? 2 : n < 4294967296ull ? 4 : 8, e = k == 1 ? 0 : k == 2 ? 1 : k == 4 ? 2 : 3; uint8_t b[9]; b[0] = tipo | e;
    for (int i = 0; i < k; i++) b[1 + i] = n >> (8 * (k - 1 - i)); [d appendBytes:b length:1 + k];
}
static void pl_testa(NSMutableData *d, uint8_t tipo, unsigned long n) { if (n < 15) { uint8_t b = tipo | n; [d appendBytes:&b length:1]; } else { uint8_t b = tipo | 15; [d appendBytes:&b length:1]; pl_num(d, 0x10, n, 0); } }
static void pl_rif(NSMutableData *d, unsigned i) { uint8_t b[4] = { i >> 24, i >> 16, i >> 8, i }; [d appendBytes:b length:4]; }
static unsigned pl_metti(Scrivano *w, id o) {
    BOOL str = [o isKindOfClass:[NSString class]];
    if (str) { NSNumber *gia = [w->stringhe objectForKey:o]; if (gia) return [gia unsignedIntValue]; }
    unsigned io = [w->pezzi count]; NSMutableData *d = [NSMutableData data]; [w->pezzi addObject:d];
    if (str) {
        [w->stringhe setObject:[NSNumber numberWithUnsignedInt:io] forKey:o];
        NSData *a = [o dataUsingEncoding:NSASCIIStringEncoding allowLossyConversion:NO];
        if (a) { pl_testa(d, 0x50, [a length]); [d appendData:a]; }
        else { NSUInteger n = [o length]; unichar *u = malloc(n * 2 + 2); [o getCharacters:u range:NSMakeRange(0, n)]; pl_testa(d, 0x60, n); for (NSUInteger i = 0; i < n; i++) { uint8_t b[2] = { u[i] >> 8, u[i] }; [d appendBytes:b length:2]; } free(u); }
    } else if ([o isKindOfClass:[NSNumber class]]) {
        const char *t = [o objCType];
        if (*t == 'f' || *t == 'd') { double x = [o doubleValue]; uint64_t q; memcpy(&q, &x, 8); pl_num(d, 0x20, q, 8); }
        else if (o == (id)[NSNumber numberWithBool:YES] || o == (id)[NSNumber numberWithBool:NO]) { uint8_t b = [o boolValue] ? 9 : 8; [d appendBytes:&b length:1]; }
        else { long long x = [o longLongValue]; pl_num(d, 0x10, (unsigned long long)x, x < 0 ? 8 : 0); }
    } else if ([o isKindOfClass:[NSData class]]) { pl_testa(d, 0x40, [o length]); [d appendData:o]; }
    else if ([o isKindOfClass:[NSArray class]]) {
        NSUInteger n = [o count]; unsigned *r = malloc(n * sizeof *r + 1); for (NSUInteger i = 0; i < n; i++) r[i] = pl_metti(w, [o objectAtIndex:i]);
        pl_testa(d, 0xA0, n); for (NSUInteger i = 0; i < n; i++) pl_rif(d, r[i]); free(r);
    } else if ([o isKindOfClass:[NSDictionary class]]) {
        id uid = [o count] == 1 ? [o objectForKey:@"CF$UID"] : nil;
        if (uid) pl_num(d, 0x80, [uid unsignedLongLongValue], 0);
        else {
            NSArray *k = [o allKeys]; NSUInteger n = [k count]; unsigned *r = malloc(n * 2 * sizeof *r + 1);
            for (NSUInteger i = 0; i < n; i++) { r[i] = pl_metti(w, [k objectAtIndex:i]); r[n + i] = pl_metti(w, [o objectForKey:[k objectAtIndex:i]]); }
            pl_testa(d, 0xD0, n); for (NSUInteger i = 0; i < 2 * n; i++) pl_rif(d, r[i]); free(r);
        }
    } else { NSData *a = [[o description] dataUsingEncoding:NSASCIIStringEncoding allowLossyConversion:YES]; pl_testa(d, 0x50, [a length]); [d appendData:a]; }
    return io;
}
static NSData *pl_binario(id radice) {
    Scrivano w = { [NSMutableArray array], [NSMutableDictionary dictionary] }; pl_metti(&w, radice);
    NSMutableData *f = [NSMutableData dataWithBytes:"bplist00" length:8]; NSUInteger n = [w.pezzi count]; uint32_t *dove = malloc(n * 4 + 4);
    for (NSUInteger i = 0; i < n; i++) { dove[i] = [f length]; [f appendData:[w.pezzi objectAtIndex:i]]; }
    unsigned long long tab = [f length]; for (NSUInteger i = 0; i < n; i++) pl_rif(f, dove[i]); free(dove);
    uint8_t c[32] = { 0 }; c[6] = 4; c[7] = 4; for (int i = 0; i < 8; i++) { c[8 + i] = (unsigned long long)n >> (8 * (7 - i)); c[24 + i] = tab >> (8 * (7 - i)); }
    [f appendBytes:c length:32]; return f;
}

// Restituisce l'archivio classico, o nil se il file e' rovinato.
static NSData *converti(NSData *f) {
    Archivio a; memset(&a, 0, sizeof a); a.l.d = [f bytes]; a.l.n = [f length]; if (a.l.n < 50) return nil;
    const uint8_t *h = a.l.d + 10; unsigned no = u32(h + 8), nk = u32(h + 16), nv = u32(h + 24), nc = u32(h + 32); Lettore *l = &a.l; NSData *r = nil;
    if (no > l->n || nk > l->n || nv > l->n || nc > l->n) return nil;
    a.chiavi = [NSMutableArray array]; a.classi = [NSMutableArray array]; a.uid_classi = [NSMutableDictionary dictionary]; a.no = no; a.nv = nv;
    a.v = calloc(nv + 1, sizeof *a.v); a.o = calloc(no + 1, sizeof *a.o); if (!a.v || !a.o) goto fine;
    l->p = u32(h + 20);
    for (unsigned i = 0; i < nk && !l->male; i++) { unsigned long n = numero(l); if (!ci_sono(l, n)) break; NSString *s = [[[NSString alloc] initWithBytes:l->d + l->p length:n encoding:NSUTF8StringEncoding] autorelease]; [a.chiavi addObject:s ? s : @"?"]; l->p += n; }
    if (!l->male) l->p = u32(h + 36);
    for (unsigned i = 0; i < nc && !l->male; i++) {
        unsigned long n = numero(l), alt = numero(l); if (!ci_sono(l, alt * 4)) break; l->p += alt * 4; if (!ci_sono(l, n)) break;
        unsigned long k = n; while (k && !l->d[l->p + k - 1]) k--;
        NSString *s = [[[NSString alloc] initWithBytes:l->d + l->p length:k encoding:NSUTF8StringEncoding] autorelease]; [a.classi addObject:s ? s : @"NSObject"]; l->p += n;
    }
    if (!l->male) l->p = u32(h + 28);
    for (unsigned i = 0; i < nv && !l->male; i++) {
        Valore *v = &a.v[i]; v->chiave = numero(l); if (v->chiave >= nk || !ci_sono(l, 1)) { l->male = YES; break; } v->tipo = l->d[l->p++]; const uint8_t *q = l->d + l->p; unsigned long n = 0;
        switch (v->tipo) {
        case 0: if (ci_sono(l, n = 1)) v->v.i = (int8_t)*q; break;
        case 1: if (ci_sono(l, n = 2)) { int16_t x; memcpy(&x, q, 2); v->v.i = x; } break;
        case 2: if (ci_sono(l, n = 4)) { int32_t x; memcpy(&x, q, 4); v->v.i = x; } break;
        case 3: if (ci_sono(l, n = 8)) memcpy(&v->v.i, q, 8); break;
        case 4: case 5: case 9: break;
        case 6: if (ci_sono(l, n = 4)) { float x; memcpy(&x, q, 4); v->v.r = x; } break;
        case 7: if (ci_sono(l, n = 8)) memcpy(&v->v.r, q, 8); break;
        case 8: n = numero(l); if (ci_sono(l, n)) { v->v.dati.da = l->p; v->v.dati.n = n; } break;
        case 10: if (ci_sono(l, n = 4)) { v->v.i = u32(q); if (v->v.i >= no) l->male = YES; } break;
        default: l->male = YES;
        }
        l->p += n;
    }
    if (!l->male) l->p = u32(h + 12);
    for (unsigned i = 0; i < no && !l->male; i++) { Oggetto *o = &a.o[i]; unsigned long c = numero(l), da = numero(l), n = numero(l); if (c >= nc || da > nv || n > nv - da) { l->male = YES; break; } o->classe = c; o->da = da; o->n = n; }
    if (l->male || !no) goto fine;
    a.oggetti = [NSMutableArray arrayWithCapacity:no + nc + 1]; [a.oggetti addObject:@"$null"];
    for (unsigned i = 0; i < no; i++) [a.oggetti addObject:oggetto(&a, &a.o[i])];
    NSArray *nomi = [[a.uid_classi allKeys] sortedArrayUsingFunction:per_uid context:a.uid_classi];
    for (unsigned i = 0; i < [nomi count]; i++) { NSString *n = [nomi objectAtIndex:i]; [a.oggetti addObject:[NSDictionary dictionaryWithObjectsAndKeys:n, @"$classname", [NSArray arrayWithObject:n], @"$classes", nil]]; }
    NSMutableDictionary *top = [NSMutableDictionary dictionary]; Oggetto *p = &a.o[0];   // il primo oggetto tiene le radici
    for (unsigned i = 0; i < p->n; i++) { Valore *v = &a.v[p->da + i]; [top setObject:valore(&a, v) forKey:[a.chiavi objectAtIndex:v->chiave]]; }
    r = pl_binario([NSDictionary dictionaryWithObjectsAndKeys:@"NSKeyedArchiver", @"$archiver", [NSNumber numberWithInt:100000], @"$version", a.oggetti, @"$objects", top, @"$top", nil]);
fine:
    free(a.v); free(a.o); return r;
}

static id (*apri_vero)(id, SEL, NSData *);
static id apri(id o, SEL s, NSData *d) {
    if ([d length] > 50 && !memcmp([d bytes], "NIBArchive", 10)) { NSData *k = converti(d); if (k) d = k; else fprintf(stderr, "osu-mac: finestra NIBArchive illeggibile\n"); }
    return apri_vero(o, s, d);
}
// I programmi recenti tengono in una cartella .nib solo keyedobjects-<versione>.nib: si prende il piu' vecchio.
static NSData *(*dati_vero)(id, SEL, NSString *);
static NSData *dati_nib(id s, SEL c, NSString *f) {
    NSFileManager *m = [NSFileManager defaultManager]; BOOL cart = NO;
    if ([m fileExistsAtPath:f isDirectory:&cart] && cart && ![m fileExistsAtPath:[f stringByAppendingPathComponent:@"keyedobjects.nib"]])
        for (NSString *n in [[m contentsOfDirectoryAtPath:f error:NULL] sortedArrayUsingSelector:@selector(compare:)])
            if ([n hasPrefix:@"keyedobjects-"] && [n hasSuffix:@".nib"]) return [NSData dataWithContentsOfFile:[f stringByAppendingPathComponent:n]];
    return dati_vero(s, c, f);
}
void cocoa_nib(void) {
    Class l = objc_getClass("GSNibLoader"); if (l) dati_vero = (void *)class_replaceMethod(l, @selector(dataForFile:), (IMP)dati_nib, "@24@0:8@16");
    apri_vero = (void *)class_replaceMethod([NSKeyedUnarchiver class], @selector(initForReadingWithData:), (IMP)apri, "@24@0:8@16"); }
