// Programmi Mac con finestre: porta le classi Objective-C di un programma Mac dentro GNUstep, la versione
// libera di Foundation e AppKit. Non contiene file di Apple: i nomi delle funzioni sono quelli che i
// programmi chiedono, il contenuto e' nostro. Questo file esce in GPL versione 2 o successiva (GNUstep
// contiene parti in versione 3).
//
// carica.c mette in memoria il programma, poi chiama cocoa_registra: legge le classi scritte dal
// compilatore di Apple, le ricrea nel registro di GNUstep e sostituisce i riferimenti.
#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <objc/message.h>
#include <pthread.h>
#include <stdint.h>
#include <sys/mman.h>
#include <dlfcn.h>
#include <unwind.h>
#include <errno.h>
#include "cocoa.h"
#include <fcntl.h>

static int parla;   // OSU_MAC_DIAGNOSI: scrive che cosa manca

// ---------------- tabella indirizzo -> valore ----------------

struct coppia { void *k, *v; };
struct tab { struct coppia *c; size_t n, cap; };
static size_t posto(void *k, size_t cap) { return ((uintptr_t)k >> 3) * 0x9E3779B97F4A7C15ull >> 20 & (cap - 1); }
static void *tab_get(struct tab *t, void *k) {
    if (!t->cap) return 0;
    for (size_t i = posto(k, t->cap);; i = (i + 1) & (t->cap - 1)) { if (t->c[i].k == k) return t->c[i].v; if (!t->c[i].k) return 0; }
}
static void tab_set(struct tab *t, void *k, void *v) {
    if (t->n * 2 >= t->cap) {
        struct tab u = { calloc(t->cap ? t->cap * 2 : 256, sizeof(struct coppia)), 0, t->cap ? t->cap * 2 : 256 };
        for (size_t i = 0; i < t->cap; i++) if (t->c[i].k) tab_set(&u, t->c[i].k, t->c[i].v);
        free(t->c); *t = u;
    }
    size_t i = posto(k, t->cap);
    while (t->c[i].k && t->c[i].k != k) i = (i + 1) & (t->cap - 1);
    if (!t->c[i].k) t->n++;
    t->c[i].k = k; t->c[i].v = v;
}

// ---------------- forma delle classi di Apple ----------------

struct ap_metodi { uint32_t flags, n; };
struct ap_ivar { int32_t *off; const char *name, *type; uint32_t align, size; };
struct ap_ivars { uint32_t entsize, n; struct ap_ivar v[]; };
struct ap_proto_lista { uint64_t n; struct ap_proto *v[]; };
struct ap_proto { void *isa; const char *name; struct ap_proto_lista *protos; struct ap_metodi *inst, *cls, *oinst, *ocls; void *props; uint32_t size, flags; };
struct ap_ro { uint32_t flags, start, size, res; void *layout; const char *name; struct ap_metodi *metodi; struct ap_proto_lista *protos; struct ap_ivars *ivars; void *weak, *props; };
struct ap_classe { struct ap_classe *isa, *super; void *cache, *vt; uintptr_t data; };
struct ap_cat { const char *name; void *cls; struct ap_metodi *inst, *cm; struct ap_proto_lista *protos; };

static struct tab classi;    // struct ap_classe * (anche metaclasse) -> Class
static struct tab nostre;    // Class arrivata da un programma Mac -> 1 | 2 se ha costruttori C++
static struct tab origini;   // Class -> un indirizzo nel file da cui arriva
static struct tab protocolli;
static SEL sel_costruisci, sel_distruggi;

static Class finta(const char *name);

static Class classe_di(void *p) {   // un puntatore dentro il programma: classe sua oppure gia' nostra
    if (!p) return Nil;
    Class c = tab_get(&classi, p);
    return c ? c : (Class)p;
}

typedef void (*per_metodo)(void *ctx, const char *name, const char *types, IMP imp);
static void metodi(struct ap_metodi *l, per_metodo f, void *ctx) {
    if (!l) return;
    uint32_t ent = l->flags & 0xFFFC; uint8_t *p = (uint8_t *)(l + 1);
    for (uint32_t i = 0; i < l->n; i++, p += ent) {
        if (l->flags & 0x80000000u) {
            int32_t *r = (int32_t *)p; char *base = (char *)r + r[0];
            const char *n = l->flags & 0x40000000u ? base : *(const char **)base;
            f(ctx, n, (char *)(r + 1) + r[1], (IMP)((char *)(r + 2) + r[2]));
        } else { void **q = (void **)p; f(ctx, q[0], q[1], (IMP)q[2]); }
    }
}
// +load dei programmi Mac lo chiamiamo noi, una volta sola: se finisse fra i metodi della classe, la libreria
// ObjC lo richiamerebbe quando piu' tardi si carica un modulo con una classe figlia (il disegno delle finestre).
#define E_LOAD(c, n) (!strcmp(n, "load") && class_isMetaClass((Class)(c)))
static void aggiungi(void *c, const char *n, const char *t, IMP i) { if (E_LOAD(c, n)) return; class_addMethod((Class)c, sel_registerTypedName(n, t), i, t); }
// Attenzione: class_replaceMethod di questa libreria, se il metodo e' ereditato, lo cambia nella classe che lo presta, per tutti.
static IMP rimpiazza(Class c, SEL s, IMP i, const char *t) { return class_addMethod(c, s, i, t) ? 0 : class_replaceMethod(c, s, i, t); }
static void sostituisci(void *c, const char *n, const char *t, IMP i) { if (E_LOAD(c, n)) return; rimpiazza((Class)c, sel_registerTypedName(n, t), i, t); }

// ---------------- protocolli ----------------

struct gnu_desc { SEL name; char *types; };
struct gnu_descs { int n; struct gnu_desc v[]; };
struct gnu_protos { struct gnu_protos *next; size_t n; struct gnu_proto *v[]; };
struct gnu_proto { Class isa; const char *name; struct gnu_protos *protos; struct gnu_descs *inst, *cls; };

static void descrivi(void *ctx, const char *n, const char *t, IMP i) { struct gnu_descs *d = ctx; d->v[d->n].name = (SEL)sel_registerTypedName(n, t); d->v[d->n++].types = (char *)t; }
static struct gnu_descs *descrizioni(struct ap_metodi *l) {
    struct gnu_descs *d = calloc(1, sizeof *d + (l ? l->n : 0) * sizeof *d->v);
    metodi(l, descrivi, d); return d;
}
static struct gnu_proto *protocollo(struct ap_proto *p) {
    struct gnu_proto *g = tab_get(&protocolli, p);
    if (g) return g;
    // Un protocollo che GNUstep conosce gia' resta il suo: "conformsToProtocol:" confronta quello.
    if ((g = (void *)objc_getProtocol(p->name))) { tab_set(&protocolli, p, g); return g; }
    g = calloc(1, sizeof *g); g->isa = objc_getClass("Protocol"); g->name = p->name; tab_set(&protocolli, p, g);
    g->inst = descrizioni(p->inst); g->cls = descrizioni(p->cls);
    if (p->protos && p->protos->n) {
        g->protos = calloc(1, sizeof *g->protos + p->protos->n * 8); g->protos->n = p->protos->n;
        for (uint64_t i = 0; i < p->protos->n; i++) g->protos->v[i] = protocollo(p->protos->v[i]);
    }
    return g;
}
static void adotta(Class c, struct ap_proto_lista *l) { for (uint64_t i = 0; l && i < l->n; i++) class_addProtocol(c, (Protocol *)protocollo(l->v[i])); }

// ---------------- classi ----------------

static struct ap_ro *ro_di(struct ap_classe *c) { return (struct ap_ro *)(c->data & 0x00007FFFFFFFFFF8ull); }

static void catena_cxx(id o, Class c, SEL s, int su) {
    if (!c || !tab_get(&nostre, c)) return;
    Method m = class_getInstanceMethod(c, s); Class sup = class_getSuperclass(c);
    int suo = m && m != class_getInstanceMethod(sup, s);
    if (su && suo) ((void (*)(id, SEL))method_getImplementation(m))(o, s);
    catena_cxx(o, sup, s, su);
    if (!su && suo) ((void (*)(id, SEL))method_getImplementation(m))(o, s);
}
static id nuova_cxx(Class self, SEL s, NSZone *z) { id o = NSAllocateObject(self, 0, z); catena_cxx(o, self, sel_costruisci, 0); return o; }

static void costruttori(void *si, const char *n, const char *t, IMP i) { if (!strcmp(n, ".cxx_construct")) *(int *)si = 1; }
static Class registra(struct ap_classe *c) {
    Class g = tab_get(&classi, c);
    if (g) return g;
    struct ap_ro *ro = ro_di(c), *mro = ro_di(c->isa);
    Class sup = Nil;
    if (c->super) {
        // La classe madre puo' essere nello stesso programma (non ancora vista) o gia' una di GNUstep.
        sup = tab_get(&classi, c->super);
        if (!sup) sup = cocoa_dentro(c->super) ? registra(c->super) : (Class)c->super;
    }
    if (objc_lookUpClass(ro->name)) {   // nome gia' usato da GNUstep: la classe del programma sta accanto
        char b[512]; snprintf(b, sizeof b, "%s_mac", ro->name); g = objc_allocateClassPair(sup, strdup(b), 0);
        if (parla) fprintf(stderr, "osu-mac: la classe %s esiste gia'\n", ro->name);
    } else g = objc_allocateClassPair(sup, ro->name, 0);
    if (!g) { fprintf(stderr, "osu-mac: classe %s non registrata\n", ro->name); return Nil; }
    tab_set(&classi, c, g); tab_set(&origini, g, c);
    for (uint32_t i = 0; ro->ivars && i < ro->ivars->n; i++) {
        struct ap_ivar *v = (void *)((char *)ro->ivars->v + i * ro->ivars->entsize); char nome[32];
        if (!v->name || !*v->name) snprintf(nome, sizeof nome, "_osu%u", i);
        class_addIvar(g, v->name && *v->name ? v->name : strdup(nome), v->size, v->align == ~0u ? 3 : v->align, v->type && *v->type ? v->type : "?");
    }
    metodi(ro->metodi, aggiungi, g);
    objc_registerClassPair(g);
    Class meta = object_getClass((id)g);
    tab_set(&classi, c->isa, meta);
    metodi(mro->metodi, aggiungi, meta);
    adotta(g, ro->protos);
    // Non si chiede alla classe: farebbe partire +initialize prima che i riferimenti siano a posto.
    int cxx = (uintptr_t)tab_get(&nostre, sup) == 3; metodi(ro->metodi, costruttori, &cxx);
    tab_set(&nostre, g, (void *)(cxx ? 3L : 1L));
    if (cxx) class_addMethod(meta, @selector(allocWithZone:), (IMP)nuova_cxx, "@24@0:8^v16");
    for (uint32_t i = 0; ro->ivars && i < ro->ivars->n; i++) {
        struct ap_ivar *v = (void *)((char *)ro->ivars->v + i * ro->ivars->entsize); char nome[32];
        if (!v->name || !*v->name) snprintf(nome, sizeof nome, "_osu%u", i);
        Ivar iv = class_getInstanceVariable(g, v->name && *v->name ? v->name : nome);
        if (getenv("OSU_IVAR")) fprintf(stderr, "%s.%s %p %d -> %ld (dim %ld)\n", ro->name, v->name, iv, v->off ? *v->off : -1, iv ? (long)ivar_getOffset(iv) : -1, (long)class_getInstanceSize(g));
        if (iv && v->off) *v->off = (int32_t)ivar_getOffset(iv);
    }
    return g;
}

static id finta_coder(id self, SEL s, NSCoder *c) { return self; }

// Una classe di macOS che GNUstep non ha: una vuota al suo posto, che ignora i messaggi.
static Class finta(const char *name) {
    static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
    pthread_mutex_lock(&mu);
    Class c = objc_lookUpClass(name);
    if (!c) {
        size_t l = strlen(name); const char *madre = "NSObject";
#define FINE(x) (l > sizeof x - 1 && !strcmp(name + l - sizeof x + 1, x))
        if (FINE("ViewController")) madre = "NSViewController"; else if (FINE("WindowController")) madre = "NSWindowController";
        else if (FINE("View")) madre = "NSView"; else if (FINE("Cell")) madre = "NSCell"; else if (FINE("Control") || FINE("Button")) madre = "NSControl";
        else if (FINE("Panel")) madre = "NSPanel"; else if (FINE("Formatter")) madre = "NSFormatter";
        if (parla) fprintf(stderr, "osu-mac: manca la classe %s (al suo posto %s)\n", name, madre);
        c = objc_allocateClassPair(objc_getClass(madre), strdup(name), 0); objc_registerClassPair(c);
        if (!strcmp(madre, "NSObject")) class_addMethod(c, @selector(initWithCoder:), (IMP)finta_coder, "@24@0:8@16");
    }
    pthread_mutex_unlock(&mu);
    return c;
}

// ---------------- messaggi ----------------

// Memoria dei metodi gia' trovati: la chiave e' classe e messaggio insieme.
struct voce { Class c; SEL s; IMP i; };
static struct voce memoria[4096] __attribute__((aligned(64)));
static struct tab detti;

static long nulla(void) { __asm__ volatile("xorps %%xmm0,%%xmm0\n xorps %%xmm1,%%xmm1\n xor %%edx,%%edx" ::: "xmm0", "xmm1", "rdx"); return 0; }
static SEL sel_firma, sel_inoltra;

static IMP manca_metodo(Class c, SEL s) {
    @synchronized([NSObject class]) {
        if (!tab_get(&detti, (void *)((uintptr_t)c ^ (uintptr_t)s * 8))) {
            tab_set(&detti, (void *)((uintptr_t)c ^ (uintptr_t)s * 8), (void *)1L);
            if (parla) fprintf(stderr, "osu-mac: manca %c[%s %s]\n", class_isMetaClass(c) ? '+' : '-', class_getName(c), sel_getName(s));
        }
    }
    return (IMP)nulla;
}
// Un messaggio che la classe non conosce viene ignorato, se lei stessa non lo inoltra a qualcun altro.
static IMP risposta_mac(Class c, SEL s);
static IMP cerca_metodo(id o, Class c, SEL s) {
    IMP nostra = risposta_mac(c, s); if (nostra) return nostra;
    if (class_respondsToSelector(c, s)) return objc_msg_lookup(o, s);   // fa anche +initialize
    static IMP base; if (!base) base = class_getMethodImplementation([NSObject class], sel_inoltra);
    if (!class_isMetaClass(c) && class_getMethodImplementation(c, sel_inoltra) != base) {
        if (!class_respondsToSelector(c, sel_firma) || [o methodSignatureForSelector:s]) return objc_msg_lookup(o, s);
    }
    return manca_metodo(c, s);
}
extern IMP (*GSUnknownSelector)(id, SEL);   // aggiunta nostra a gnustep-base
static IMP sconosciuto(id o, SEL s) { return manca_metodo(object_getClass(o), s); }
static void non_riconosce(id o, SEL c, SEL s) { manca_metodo(object_getClass(o), s); }
static __thread id ultimo_o; static __thread SEL ultimo_s;   // per il rapporto di una caduta (OSU_MAC_DIAGNOSI)
__attribute__((visibility("default"), used)) IMP cocoa_cerca(id o, SEL s) {
    if (!o) return (IMP)nulla;
    if (parla) { ultimo_o = o; ultimo_s = s; }
    Class c = object_getClass(o);
    struct voce *v = &memoria[((uintptr_t)c >> 4 ^ (uintptr_t)s >> 3) & 4095];
    // Si scrive prima il metodo, poi la chiave; chi legge ricontrolla la chiave.
    if (__atomic_load_n(&v->c, __ATOMIC_ACQUIRE) == c && v->s == s) { IMP i = v->i; __atomic_thread_fence(__ATOMIC_ACQUIRE); if (v->c == c && v->s == s) return i; }
    IMP i = cerca_metodo(o, c, s);
    // Un messaggio inoltrato ha codice fatto al momento, che poi viene liberato: non si ricorda.
    static int occupato; if (i != (IMP)nulla && !class_respondsToSelector(c, s) && !risposta_mac(c, s)) return i;
    if (!__atomic_exchange_n(&occupato, 1, __ATOMIC_ACQUIRE)) {
        __atomic_store_n(&v->c, Nil, __ATOMIC_RELEASE); __atomic_thread_fence(__ATOMIC_SEQ_CST);
        v->s = s; v->i = i; __atomic_store_n(&v->c, c, __ATOMIC_RELEASE);
        __atomic_store_n(&occupato, 0, __ATOMIC_RELEASE);
    }
    return i;
}
static void dimentica(void) { for (int i = 0; i < 4096; i++) memoria[i].c = Nil; }

__attribute__((used)) IMP cocoa_cerca_super(struct objc_super *s, SEL m, int due) {
    if (!s->self) return (IMP)nulla;
    struct objc_super t = { s->self, due ? class_getSuperclass(s->super_class) : s->super_class };
    if (class_respondsToSelector(t.super_class, m)) return objc_msg_lookup_super(&t, m);
    return manca_metodo(t.super_class, m);
}

// Le porte dei messaggi: salvano tutti i registri degli argomenti, cercano il metodo e ci saltano.
#define SALVA " push %rbp\n mov %rsp,%rbp\n push %rdi\n push %rsi\n push %rdx\n push %rcx\n push %r8\n push %r9\n push %rax\n push %r10\n sub $128,%rsp\n and $-16,%rsp\n" \
    " movaps %xmm0,(%rsp)\n movaps %xmm1,16(%rsp)\n movaps %xmm2,32(%rsp)\n movaps %xmm3,48(%rsp)\n movaps %xmm4,64(%rsp)\n movaps %xmm5,80(%rsp)\n movaps %xmm6,96(%rsp)\n movaps %xmm7,112(%rsp)\n"
#define RENDI " mov %rax,%r11\n movaps (%rsp),%xmm0\n movaps 16(%rsp),%xmm1\n movaps 32(%rsp),%xmm2\n movaps 48(%rsp),%xmm3\n movaps 64(%rsp),%xmm4\n movaps 80(%rsp),%xmm5\n movaps 96(%rsp),%xmm6\n movaps 112(%rsp),%xmm7\n" \
    " lea -64(%rbp),%rsp\n pop %r10\n pop %rax\n pop %r9\n pop %r8\n pop %rcx\n pop %rdx\n pop %rsi\n pop %rdi\n pop %rbp\n"
#define SUPER(reg) " mov (" reg ")," reg "\n"
__asm__(".text\n"
    ".globl porta_msg\nporta_msg:\n" SALVA " call cocoa_cerca@PLT\n" RENDI " jmp *%r11\n"
    ".globl porta_msg_stret\nporta_msg_stret:\n" SALVA " mov %rsi,%rdi\n mov %rdx,%rsi\n call cocoa_cerca@PLT\n" RENDI " jmp *%r11\n"
    ".globl porta_super\nporta_super:\n" SALVA " xor %edx,%edx\n call cocoa_cerca_super@PLT\n" RENDI SUPER("%rdi") " jmp *%r11\n"
    ".globl porta_super2\nporta_super2:\n" SALVA " mov $1,%edx\n call cocoa_cerca_super@PLT\n" RENDI SUPER("%rdi") " jmp *%r11\n"
    ".globl porta_super_stret\nporta_super_stret:\n" SALVA " mov %rsi,%rdi\n mov %rdx,%rsi\n xor %edx,%edx\n call cocoa_cerca_super@PLT\n" RENDI SUPER("%rsi") " jmp *%r11\n"
    ".globl porta_super2_stret\nporta_super2_stret:\n" SALVA " mov %rsi,%rdi\n mov %rdx,%rsi\n mov $1,%edx\n call cocoa_cerca_super@PLT\n" RENDI SUPER("%rsi") " jmp *%r11\n");
// Forma dei primi programmi a 64 bit: il messaggio arriva dentro una coppia {funzione, messaggio}.
__asm__(".text\n.globl porta_fix\nporta_fix:\n mov 8(%rsi),%rsi\n jmp porta_msg\n.globl porta_fix_stret\nporta_fix_stret:\n mov 8(%rdx),%rdx\n jmp porta_msg_stret\n"
    ".globl porta_fix_super\nporta_fix_super:\n mov 8(%rsi),%rsi\n jmp porta_super2\n.globl porta_fix_super_stret\nporta_fix_super_stret:\n mov 8(%rdx),%rdx\n jmp porta_super2_stret\n");
extern void porta_fix(void), porta_fix_stret(void), porta_fix_super(void), porta_fix_super_stret(void);
extern void porta_msg(void), porta_msg_stret(void), porta_super(void), porta_super2(void), porta_super_stret(void), porta_super2_stret(void);

// ---------------- riferimenti deboli, dati associati, fine degli oggetti ----------------

static pthread_mutex_t mu_deboli = PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP;
struct debole { id *dove; struct debole *next; };
static struct tab deboli;     // oggetto -> lista di caselle
struct associato { const void *k; id v; uintptr_t p; struct associato *next; };
static struct tab associati;

static void togli_debole(id o, id *dove) {
    struct debole *l = tab_get(&deboli, o), *q = 0;
    for (; l && l->dove != dove; q = l, l = l->next);
    if (!l) return;
    if (q) q->next = l->next; else tab_set(&deboli, o, l->next);
    free(l);
}
static id m_storeWeak(id *dove, id o) {
    pthread_mutex_lock(&mu_deboli);
    if (*dove) togli_debole(*dove, dove);
    *dove = o;
    if (o) { struct debole *d = malloc(sizeof *d); d->dove = dove; d->next = tab_get(&deboli, o); tab_set(&deboli, o, d); }
    pthread_mutex_unlock(&mu_deboli);
    return o;
}
static id m_initWeak(id *dove, id o) { *dove = nil; return m_storeWeak(dove, o); }
static id m_loadWeakRetained(id *dove) { pthread_mutex_lock(&mu_deboli); id o = [*dove retain]; pthread_mutex_unlock(&mu_deboli); return o; }
static id m_loadWeak(id *dove) { return [m_loadWeakRetained(dove) autorelease]; }
static void m_destroyWeak(id *dove) { m_storeWeak(dove, nil); }
static void m_copyWeak(id *a, id *da) { id o = m_loadWeakRetained(da); m_initWeak(a, o); [o release]; }
static void m_moveWeak(id *a, id *da) { m_copyWeak(a, da); m_destroyWeak(da); }

void m_setAssociated(id o, const void *k, id v, uintptr_t p) {
    if (!o) return;
    if ((p & 0xF) == 1) [v retain]; else if ((p & 0xF) == 3) v = [v copy];
    pthread_mutex_lock(&mu_deboli);
    struct associato *l = tab_get(&associati, o), *a = l; id old = nil; uintptr_t op = 0;
    while (a && a->k != k) a = a->next;
    if (!a) { a = calloc(1, sizeof *a); a->k = k; a->next = l; tab_set(&associati, o, a); }
    old = a->v; op = a->p; a->v = v; a->p = p;
    pthread_mutex_unlock(&mu_deboli);
    if (op & 3) [old release];
}
id m_getAssociated(id o, const void *k) {
    pthread_mutex_lock(&mu_deboli);
    struct associato *a = tab_get(&associati, o); while (a && a->k != k) a = a->next;
    id v = a ? a->v : nil; if (a && a->p & 3) v = [[v retain] autorelease];
    pthread_mutex_unlock(&mu_deboli);
    return v;
}

static void (*dealloc_vero)(id, SEL);
static int senza_fine;   // programma fatto solo per il raccoglitore di memoria: non libera nulla nel modo comune
static void fine_oggetto(id self, SEL s) {
    if (senza_fine) return;
    pthread_mutex_lock(&mu_deboli);
    struct debole *d = deboli.n ? tab_get(&deboli, self) : 0;
    if (d) { tab_set(&deboli, self, 0); while (d) { struct debole *n = d->next; *d->dove = nil; free(d); d = n; } }
    struct associato *a = associati.n ? tab_get(&associati, self) : 0;
    if (a) tab_set(&associati, self, 0);
    pthread_mutex_unlock(&mu_deboli);
    catena_cxx(self, object_getClass(self), sel_distruggi, 1);
    while (a) { struct associato *n = a->next; if (a->p & 3) [a->v release]; free(a); a = n; }
    dealloc_vero(self, s);
}

// ---------------- blocchi ----------------

struct blocco { Class isa; int32_t flags, res; void *invoke; struct { unsigned long res, size; void (*copy)(void *, void *), (*dispose)(void *); } *desc; };
enum { B_REF = 0xFFFE, B_LIBERA = 1 << 24, B_COPIA = 1 << 25, B_GLOBALE = 1 << 28 };
struct casella { void *isa; struct casella *forward; int32_t flags, size; void (*keep)(void *, void *), (*destroy)(void *); };
static Class b_pila, b_globale, b_memoria;

static void *m_Block_copy(const void *p) {
    struct blocco *b = (void *)p;
    if (!b || b->flags & B_GLOBALE) return b;
    if (b->flags & B_LIBERA) { __atomic_add_fetch(&b->flags, 2, __ATOMIC_ACQ_REL); return b; }
    struct blocco *n = malloc(b->desc->size); memcpy(n, b, b->desc->size);
    n->isa = b_memoria; n->flags = (b->flags & ~(B_REF | 1)) | B_LIBERA | 2;
    if (b->flags & B_COPIA) b->desc->copy(n, b);
    return n;
}
static void m_Block_release(const void *p) {
    struct blocco *b = (void *)p;
    if (!b || !(b->flags & B_LIBERA) || b->flags & B_GLOBALE) return;
    if (__atomic_fetch_sub(&b->flags, 2, __ATOMIC_ACQ_REL) & (B_REF & ~2)) return;
    if (b->flags & B_COPIA) b->desc->dispose(b);
    free(b);
}
static void m_Block_assign(void *dst, const void *src, int f) {
    if (f & 128) { *(const void **)dst = src; return; }          // dentro una variabile __block: niente trattenuta
    if (f & 16 && !(f & 8)) { *(const void **)dst = src; return; }
    if (f & 8) {
        struct casella *s = (void *)src;
        if (!(s->forward->flags & B_LIBERA)) {
            struct casella *n = malloc(s->size); memcpy(n, s, s->size); n->flags = (s->flags & ~B_REF) | B_LIBERA | 4; n->forward = n; s->forward = n;
            if (s->flags & B_COPIA) s->keep(n, s);
        } else __atomic_add_fetch(&s->forward->flags, 2, __ATOMIC_ACQ_REL);
        *(void **)dst = s->forward;
    } else if ((f & 7) == 7) *(void **)dst = m_Block_copy(src);
    else *(id *)dst = [(id)src retain];
}
static void m_Block_dispose(const void *o, int f) {
    if (f & 128 || (f & 16 && !(f & 8))) return;
    if (f & 8) {
        struct casella *s = ((struct casella *)o)->forward;
        if (!(s->flags & B_LIBERA) || __atomic_sub_fetch(&s->flags, 2, __ATOMIC_ACQ_REL) & B_REF) return;
        if (s->flags & B_COPIA) s->destroy(s);
        free(s);
    } else if ((f & 7) == 7) m_Block_release(o);
    else [(id)o release];
}
#define CHIAMA(b, ...) ((void (*)(void *, ##__VA_ARGS__))((struct blocco *)(b))->invoke)

@interface OSUBlocco : NSObject @end
@implementation OSUBlocco
- (id)copy { return m_Block_copy(self); }
- (id)copyWithZone:(NSZone *)z { return m_Block_copy(self); }
- (id)retain { return m_Block_copy(self); }
- (oneway void)release { m_Block_release(self); }
- (id)autorelease { [NSAutoreleasePool addObject:self]; return self; }
- (void)dealloc { if (0) [super dealloc]; }
@end

// ---------------- conteggio automatico ----------------

static id m_retain(id o) { return [o retain]; }
static void m_release(id o) { [o release]; }
static id m_autorelease(id o) { return [o autorelease]; }
static id m_retainAutorelease(id o) { return [[o retain] autorelease]; }
static id m_identico(id o) { return o; }
static void m_storeStrong(id *d, id o) { id v = *d; if (v == o) return; [o retain]; *d = o; [v release]; }
static id m_retainBlock(id o) { return m_Block_copy(o); }
static void *m_poolPush(void) { return [NSAutoreleasePool new]; }
static void m_poolPop(void *p) { [(NSAutoreleasePool *)p release]; }
static id m_alloc(Class c) { return [c alloc]; }
static id m_allocZone(Class c) { return [c allocWithZone:NSDefaultMallocZone()]; }
static id m_alloc_init(Class c) { return [[c alloc] init]; }
static id m_new(Class c) { return [c new]; }
static Class m_opt_class(id o) { return [o class]; }
static BOOL m_opt_isKind(id o, Class c) { return [o isKindOfClass:c]; }
static BOOL m_opt_responds(id o, SEL s) { return [o respondsToSelector:s]; }
static id m_getProperty(id self, SEL s, ptrdiff_t off, BOOL atomic) {
    if (!off) return object_getClass(self);
    id *p = (id *)((char *)self + off); if (!atomic) return *p;
    pthread_mutex_lock(&mu_deboli); id v = [*p retain]; pthread_mutex_unlock(&mu_deboli); return [v autorelease];
}
static void metti_prop(id self, ptrdiff_t off, id v, int atomic, int copia) {
    id *p = (id *)((char *)self + off);
    if (copia == 1) v = [v copy]; else if (copia == 2) v = [v mutableCopy]; else { if (*p == v) return; [v retain]; }
    if (atomic) pthread_mutex_lock(&mu_deboli);
    id old = *p; *p = v;
    if (atomic) pthread_mutex_unlock(&mu_deboli);
    [old release];
}
static void m_setProperty(id s, SEL c, ptrdiff_t o, id v, BOOL a, signed char k) { metti_prop(s, o, v, a, k); }
static void m_setP_atomic(id s, SEL c, id v, ptrdiff_t o) { metti_prop(s, o, v, 1, 0); }
static void m_setP_nonatomic(id s, SEL c, id v, ptrdiff_t o) { metti_prop(s, o, v, 0, 0); }
static void m_setP_atomic_copy(id s, SEL c, id v, ptrdiff_t o) { metti_prop(s, o, v, 1, 1); }
static void m_setP_nonatomic_copy(id s, SEL c, id v, ptrdiff_t o) { metti_prop(s, o, v, 0, 1); }
static void m_copyStruct(void *d, const void *s, ptrdiff_t n, BOOL a, BOOL strong) { pthread_mutex_lock(&mu_deboli); memmove(d, s, n); pthread_mutex_unlock(&mu_deboli); }
static id m_getClass(const char *n) { return n ? objc_lookUpClass(n) : Nil; }
static SEL m_sel(const char *n) { return n ? sel_registerName(n) : 0; }
static void m_ignora(void) {}
static long m_ignora_zero(void) { return 0; }
static BOOL m_sel_isEqual(SEL a, SEL b) { return sel_isEqual(a, b); }
static BOOL m_addMethod(Class c, SEL s, IMP i, const char *t) { BOOL r = class_addMethod(c, t ? sel_registerTypedName(sel_getName(s), t) : s, i, t); dimentica(); return r; }
static IMP m_replaceMethod(Class c, SEL s, IMP i, const char *t) { IMP r = rimpiazza(c, t ? sel_registerTypedName(sel_getName(s), t) : s, i, t); dimentica(); return r; }
static void m_exchange(Method a, Method b) { if (a && b) method_exchangeImplementations(a, b); dimentica(); }
static IMP m_setImp(Method m, IMP i) { IMP r = m ? method_setImplementation(m, i) : 0; dimentica(); return r; }
static id *m_ehvt[3];
static const NSRect zeri;
static void m_beep(void) { NSBeep(); }
static Class m_object_getClass(id o) { return o ? object_getClass(o) : Nil; }

// I primi programmi a 64 bit potevano contare sul raccoglitore di memoria di macOS: qui sono semplici copie.
static id m_assign(id v, id *d) { return *d = v; }
static id m_assign_ivar(id v, id o, ptrdiff_t off) { return *(id *)((char *)o + off) = v; }
static id m_read_weak(id *d) { return *d; }

// ---------------- eccezioni ----------------

// Le eccezioni sono quelle di GNUstep; qui c'e' la parte che i programmi Mac chiamano, piu' le tabelle
// per risalire le loro funzioni, scritte da Apple in una forma compatta che va tradotta in quella comune.
struct eh_tipo { const void *vt; const char *name; Class c; };
struct eh_gnu { struct _Unwind_Exception base; id value; };   // forma usata dalla libobjc di GCC
static const uint64_t CLASSE_GNU = 0x474E55434F424A43ull;      // "GNUCOBJC"
struct eh_tipo cocoa_eh_id = { m_ehvt, "id", Nil };
static __thread struct presa { struct _Unwind_Exception *e; id o; struct presa *next; } *prese;

static id m_begin_catch(void *p) {
    struct _Unwind_Exception *e = p; struct presa *q = malloc(sizeof *q);
    q->e = e; q->o = e->exception_class == CLASSE_GNU ? ((struct eh_gnu *)e)->value : nil; q->next = prese; prese = q;
    return q->o;
}
static void m_end_catch(void) { struct presa *q = prese; if (!q) return; prese = q->next; if (q->e) _Unwind_DeleteException(q->e); free(q); }
static void m_rethrow(void) {
    struct presa *q = prese; if (!q) abort();
    struct _Unwind_Exception *e = q->e; q->e = 0;
    if (e) { _Unwind_Resume_or_Rethrow(e); }
    objc_exception_throw(q->o);
}
static void m_terminate(void) { fprintf(stderr, "osu-mac: eccezione non gestita\n"); abort(); }

static uint64_t uleb(const uint8_t **p) { uint64_t r = 0; int s = 0; uint8_t b; do { b = *(*p)++; r |= (uint64_t)(b & 127) << s; s += 7; } while (b & 128); return r; }
static int64_t sleb(const uint8_t **p) { int64_t r = 0; int s = 0; uint8_t b; do { b = *(*p)++; r |= (int64_t)(b & 127) << s; s += 7; } while (b & 128); if (s < 64 && b & 64) r |= -(1ll << s); return r; }
static uint64_t cifra(uint8_t enc, const uint8_t **p) {
    if (enc == 0xFF) return 0;
    const uint8_t *at = *p; uint64_t v = 0;
    switch (enc & 0xF) {
    case 0: case 4: case 12: memcpy(&v, *p, 8); *p += 8; break;
    case 1: v = uleb(p); break;
    case 9: v = sleb(p); break;
    case 2: { uint16_t x; memcpy(&x, *p, 2); v = x; *p += 2; break; }
    case 10: { int16_t x; memcpy(&x, *p, 2); v = x; *p += 2; break; }
    case 3: { uint32_t x; memcpy(&x, *p, 4); v = x; *p += 4; break; }
    case 11: { int32_t x; memcpy(&x, *p, 4); v = (int64_t)x; *p += 4; break; }
    }
    if (!v) return 0;
    if ((enc & 0x70) == 0x10) v += (uint64_t)at;
    if (enc & 0x80) v = *(uint64_t *)v;
    return v;
}
static BOOL combacia(struct eh_tipo *t, struct _Unwind_Exception *e) {
    if (!t) return YES;                                     // @catch (...)
    if (e->exception_class != CLASSE_GNU) return NO;
    if (t == &cocoa_eh_id || (t->name && !strcmp(t->name, "id"))) return YES;
    Class c = classe_di(t->c); if (!c && t->name) c = objc_lookUpClass(t->name);
    return c && [((struct eh_gnu *)e)->value isKindOfClass:c];
}
static _Unwind_Reason_Code m_personalita(int ver, _Unwind_Action act, uint64_t cls, struct _Unwind_Exception *e, struct _Unwind_Context *ctx) {
    const uint8_t *l = (void *)_Unwind_GetLanguageSpecificData(ctx);
    if (!l) return _URC_CONTINUE_UNWIND;
    uint64_t inizio = _Unwind_GetRegionStart(ctx), ip = _Unwind_GetIP(ctx) - 1 - inizio, base = inizio;
    const uint8_t *p = l; uint8_t le = *p++; if (le != 0xFF) base = cifra(le, &p);
    uint8_t te = *p++; const uint8_t *tipi = 0; if (te != 0xFF) { uint64_t o = uleb(&p); tipi = p + o; }
    uint8_t ce = *p++; uint64_t cl = uleb(&p); const uint8_t *fine = p + cl, *azioni = fine;
    while (p < fine) {
        uint64_t s = cifra(ce & 0xF, &p), n = cifra(ce & 0xF, &p), lp = cifra(ce & 0xF, &p), a = uleb(&p);
        if (ip < s) break;
        if (ip >= s + n) continue;
        if (!lp) return _URC_CONTINUE_UNWIND;
        int64_t scelta = 0; int trovato = 0, pulizia = !a;
        if (a) for (const uint8_t *q = azioni + a - 1;;) {
            int64_t f = sleb(&q); const uint8_t *r = q; int64_t nx = sleb(&r);
            if (!f) pulizia = 1;
            else if (f > 0) {
                int sz = (te & 0xF) == 3 || (te & 0xF) == 11 ? 4 : (te & 0xF) == 2 || (te & 0xF) == 10 ? 2 : 8;
                const uint8_t *t = tipi - f * sz;
                if (combacia((void *)cifra(te, &t), e)) { scelta = f; trovato = 1; break; }
            }
            if (!nx) break;
            q += nx;
        }
        if (act & _UA_SEARCH_PHASE) return trovato ? _URC_HANDLER_FOUND : _URC_CONTINUE_UNWIND;
        if (!trovato && !pulizia) return _URC_CONTINUE_UNWIND;
        if (act & _UA_FORCE_UNWIND && !pulizia) return _URC_CONTINUE_UNWIND;
        _Unwind_SetGR(ctx, 0, (uint64_t)e); _Unwind_SetGR(ctx, 1, trovato && act & _UA_HANDLER_FRAME ? scelta : 0);
        _Unwind_SetIP(ctx, base + lp);
        return _URC_INSTALL_CONTEXT;
    }
    return _URC_CONTINUE_UNWIND;
}

extern void __register_frame(void *);
struct tavola { uint8_t *b; size_t n, cap; };
static void byte(struct tavola *t, uint8_t v) { if (t->n == t->cap) { t->cap = t->cap ? t->cap * 2 : 65536; t->b = realloc(t->b, t->cap); } t->b[t->n++] = v; }
static void otto(struct tavola *t, uint64_t v) { for (int i = 0; i < 8; i++) byte(t, v >> i * 8); }
static void quattro(struct tavola *t, uint32_t v) { for (int i = 0; i < 4; i++) byte(t, v >> i * 8); }
static void leb(struct tavola *t, uint64_t v) { do { byte(t, (v & 127) | (v > 127 ? 128 : 0)); v >>= 7; } while (v); }
static void chiudi(struct tavola *t, size_t da) { while ((t->n - da) % 8 != 4) byte(t, 0); uint32_t l = t->n - da - 4; memcpy(t->b + da, &l, 4); }

static size_t cie(struct tavola *t, void *pers) {   // indirizzi interi, cosi' la tavola sta dove vuole
    size_t da = t->n; quattro(t, 0); quattro(t, 0); byte(t, 1);
    for (const char *s = pers ? "zPLR" : "zR"; *s; s++) byte(t, *s);
    byte(t, 0); leb(t, 1); byte(t, 0x78); byte(t, 16);
    if (pers) { leb(t, 11); byte(t, 0); otto(t, (uint64_t)pers); byte(t, 0); byte(t, 0); } else { leb(t, 1); byte(t, 0); }
    byte(t, 0x0C); leb(t, 7); leb(t, 8); byte(t, 0x90); leb(t, 1);   // CFA = rsp+8, ritorno in CFA-8
    chiudi(t, da); return da;
}
static void fde(struct tavola *t, size_t c, uint64_t f, uint64_t len, int pers, uint64_t lsda, uint32_t enc, uint8_t *testo) {
    static const uint8_t R[] = { 0, 3, 12, 13, 14, 15, 6 };   // rbx r12 r13 r14 r15 rbp
    size_t da = t->n; quattro(t, 0); quattro(t, t->n - c); otto(t, f); otto(t, len);
    if (pers) { leb(t, 8); otto(t, lsda); } else leb(t, 0);
    uint32_t mode = enc >> 24 & 15;
    if (mode == 1) {
        byte(t, 0x0C); leb(t, 6); leb(t, 16); byte(t, 0x86); leb(t, 2);
        int off = enc >> 16 & 255;
        for (int i = 0; i < 5; i++) { int r = enc >> i * 3 & 7; if (r && r < 7) { byte(t, 0x80 | R[r]); leb(t, 2 + off - i); } }
    } else if (mode == 2 || mode == 3) {
        uint64_t size = enc >> 16 & 255; int n = enc >> 10 & 7, perm = enc & 0x3FF, reg[6] = { 0 }, usato[7] = { 0 };
        if (mode == 3) size = *(uint32_t *)(f + size) + (enc >> 13 & 7) * 8; else size *= 8;
        static const int fatt[7][6] = { { 0 }, { 1 }, { 5, 1 }, { 20, 4, 1 }, { 60, 12, 3, 1 }, { 120, 24, 6, 2, 1 }, { 120, 24, 6, 2, 1 } };
        for (int i = 0; i < n && n <= 6; i++) {
            int q = i < 5 || n < 6 ? fatt[n][i] : 0, d = q ? perm / q : 0; if (q) perm -= d * q;
            for (int r = 1; r <= 6; r++) if (!usato[r] && d-- == 0) { reg[i] = r; usato[r] = 1; break; }
        }
        byte(t, 0x0E); leb(t, size);
        for (int i = 0; i < n && n <= 6; i++) if (reg[i]) { byte(t, 0x80 | R[reg[i]]); leb(t, 1 + n - i); }
    }
    chiudi(t, da);
}
static struct tab pers_note;
static void risalite(const struct cocoa_img *m) {
    uint64_t n; uint8_t *u = cocoa_sezione(m->i, "__TEXT", "__unwind_info", &n), *b = m->base;
    struct tavola t = { 0 };
    if (u && *(uint32_t *)u == 1) {
        uint32_t *h = (uint32_t *)u, *comuni = (uint32_t *)(u + h[1]), *pers = (uint32_t *)(u + h[3]), np = h[4], *ind = (uint32_t *)(u + h[5]), ni = h[6];
        size_t c[4]; c[0] = cie(&t, 0);
        for (uint32_t i = 0; i < 3; i++) c[i + 1] = i < np ? cie(&t, *(void **)(b + pers[i])) : c[0];
        for (uint32_t i = 0; i + 1 < ni; i++) {
            uint32_t *e = ind + i * 3; if (!e[1]) continue;
            uint8_t *pg = u + e[1]; uint32_t fin = e[3], *ls = (uint32_t *)(u + e[2]), nl = (e[5] - e[2]) / 8;
            uint32_t kind = *(uint32_t *)pg; uint16_t eo = *(uint16_t *)(pg + 4), ec = *(uint16_t *)(pg + 6);
            for (uint32_t k = 0; k < ec; k++) {
                uint32_t f, g, enc;
                if (kind == 2) { uint32_t *x = (uint32_t *)(pg + eo) + k * 2; f = x[0]; enc = x[1]; g = k + 1 < ec ? x[2] : fin; }
                else {
                    uint32_t *x = (uint32_t *)(pg + eo) + k; f = e[0] + (x[0] & 0xFFFFFF); g = k + 1 < ec ? e[0] + (x[1] & 0xFFFFFF) : fin;
                    uint32_t q = x[0] >> 24; enc = q < h[2] ? comuni[q] : ((uint32_t *)(pg + *(uint16_t *)(pg + 8)))[q - h[2]];
                }
                uint32_t mode = enc >> 24 & 15; if (!mode || mode == 4 || g <= f) continue;
                uint64_t lsda = 0;
                if (enc & 0x40000000) for (uint32_t lo = 0, hi = nl; lo < hi;) { uint32_t mid = (lo + hi) / 2; if (ls[mid * 2] == f) { lsda = (uint64_t)b + ls[mid * 2 + 1]; break; } if (ls[mid * 2] < f) lo = mid + 1; else hi = mid; }
                int p = enc >> 28 & 3; fde(&t, c[p], (uint64_t)b + f, g - f, p && p <= (int)np, lsda, enc, b);
            }
        }
    }
    // Il resto e' gia' nella forma comune: si copia cambiando gli indirizzi relativi in interi.
    uint8_t *eh = cocoa_sezione(m->i, "__TEXT", "__eh_frame", &n);
    struct tab cies = { 0 };
    for (uint8_t *p = eh; eh && p + 4 < eh + n;) {
        uint32_t len = *(uint32_t *)p; if (!len || len == ~0u || p + 4 + len > eh + n) break;
        uint8_t *fine = p + 4 + len; uint32_t id = *(uint32_t *)(p + 4);
        if (!id) {
            const uint8_t *q = p + 9, *aug = q; q += strlen((char *)aug) + 1;
            size_t da = t.n; uint8_t enc = 0, le = 0xFF; void *pers = 0; int z = *aug == 'z';
            const uint8_t *cod0 = q; uleb(&q); sleb(&q); uleb(&q); const uint8_t *cod1 = q, *corpo = q;
            if (z) { uint64_t l = uleb(&q); corpo = q + l; for (const uint8_t *a = aug + 1; *a; a++) { if (*a == 'R') enc = *q++; else if (*a == 'L') le = *q++; else if (*a == 'P') { uint8_t pe = *q++; pers = (void *)cifra(pe, &q); } } }
            quattro(&t, 0); quattro(&t, 0); byte(&t, 1); for (const char *s = pers ? "zPLR" : "zR"; *s; s++) byte(&t, *s); byte(&t, 0);
            while (cod0 < cod1) byte(&t, *cod0++);
            if (pers) { leb(&t, 11); byte(&t, 0); otto(&t, (uint64_t)pers); byte(&t, 0); byte(&t, 0); } else { leb(&t, 1); byte(&t, 0); }
            while (corpo < fine) byte(&t, *corpo++);
            chiudi(&t, da); tab_set(&cies, p, (void *)(da << 24 | (uint64_t)enc << 16 | le << 8 | z << 1 | (pers != 0)) + 0);
            if (!da) tab_set(&cies, p, (void *)((uint64_t)enc << 16 | le << 8 | z << 1 | (pers != 0) | 1ull << 63));
        } else {
            uint64_t k = (uint64_t)tab_get(&cies, p + 4 - id);
            if (k) {
                size_t c = k >> 63 ? 0 : k >> 24; uint8_t enc = k >> 16, le = k >> 8; const uint8_t *q = p + 8;
                uint64_t f = cifra(enc, &q), l = cifra(enc & 0xF, &q), lsda = 0; const uint8_t *corpo = q;
                if (k & 2) { uint64_t a = uleb(&q); corpo = q + a; if (a && le != 0xFF) lsda = cifra(le, &q); }
                size_t da = t.n; quattro(&t, 0); quattro(&t, t.n - c); otto(&t, f); otto(&t, l);
                if (k & 1) { leb(&t, 8); otto(&t, lsda); } else leb(&t, 0);
                while (corpo < fine) byte(&t, *corpo++);
                chiudi(&t, da);
            }
        }
        p = fine;
    }
    free(cies.c);
    if (t.n) { quattro(&t, 0); __register_frame(t.b); }
}

// ---------------- registrazione di un programma o di una libreria ----------------

#define OGNI(seg, sez, T, v) uint64_t n_##v; T *v = cocoa_sezione(m->i, seg, sez, &n_##v); n_##v /= sizeof(T); for (uint64_t i = 0; v && i < n_##v; i++)
static const char *const DATI[] = { "__DATA", "__DATA_CONST", "__DATA_DIRTY", 0 };
struct ap_msgref { void *f; SEL s; };
struct mac_stringa { Class isa; uint64_t flags; const char *p; long len; };

// Per chi sviluppa (OSU_MAC_CENSO=1): i metodi che il programma usa e che nessuna classe ha.
static void **censo; static int ncenso;
static void censisci(void) {
    NSMutableSet *ci = [NSMutableSet new], *no = [NSMutableSet new]; int n = objc_getClassList(NULL, 0); Class *l = malloc((n + 99) * sizeof *l); n = objc_getClassList(l, n);
    for (int i = 0; i < n; i++) for (int j = 0; j < 2; j++) {
        unsigned k = 0; Method *m = class_copyMethodList(j ? object_getClass((id)l[i]) : l[i], &k);
        for (unsigned q = 0; q < k; q++) [ci addObject:[NSString stringWithUTF8String:sel_getName(method_getName(m[q]))]];
        free(m);
    }
    for (int i = 0; i < ncenso && i < 65536; i++) { NSString *s = [NSString stringWithUTF8String:sel_getName(censo[i])]; if (![ci containsObject:s]) [no addObject:s]; }
    for (NSString *s in [[no allObjects] sortedArrayUsingSelector:@selector(compare:)]) fprintf(stderr, "censo %s\n", [s UTF8String]);
}

void cocoa_registra(const struct cocoa_img *imgs, int nimg) {
    NSAutoreleasePool *pool = [NSAutoreleasePool new];
    Class str = objc_getClass("NSConstantString");
    for (int j = 0; j < nimg; j++) {
        const struct cocoa_img *m = &imgs[j]; risalite(m); uint64_t ni; uint32_t *info;
        for (int d = 0; DATI[d]; d++) if (m->i == 0 && (info = cocoa_sezione(m->i, DATI[d], "__objc_imageinfo", &ni)) && info[1] & 4) senza_fine = 1;
        for (int d = 0; DATI[d]; d++) {
            { OGNI(DATI[d], "__cfstring", struct mac_stringa, s) {
                // Il testo a 16 bit diventa UTF-8, l'unica forma che le stringhe fisse di GNUstep hanno.
                const char *p = s[i].p; long len = s[i].len;
                if (s[i].flags & 0x10) {
                    NSString *u = [[NSString alloc] initWithCharacters:(const unichar *)p length:len];
                    p = strdup([u UTF8String]); len = strlen(p); [u release];
                }
                s[i].isa = str; *(const char **)&s[i].flags = p; *(unsigned *)&s[i].p = (unsigned)len;
            } }
            { OGNI(DATI[d], "__objc_selrefs", void *, s) { s[i] = (void *)sel_registerName(s[i]); if (censo) censo[ncenso++ & 65535] = s[i]; } }
            { OGNI(DATI[d], "__objc_msgrefs", struct ap_msgref, s) s[i].s = sel_registerName((char *)s[i].s); }
        }
    }
    for (int j = 0; j < nimg; j++) for (int d = 0; DATI[d]; d++) { const struct cocoa_img *m = &imgs[j]; OGNI(DATI[d], "__objc_classlist", struct ap_classe *, c) registra(c[i]); }
    for (int j = 0; j < nimg; j++) {
        const struct cocoa_img *m = &imgs[j];
        for (int d = 0; DATI[d]; d++) {
            { OGNI(DATI[d], "__objc_classrefs", void *, c) c[i] = classe_di(c[i]); }
            { OGNI(DATI[d], "__objc_superrefs", void *, c) c[i] = classe_di(c[i]); }
            { OGNI(DATI[d], "__objc_clsrefs", void *, c) c[i] = classe_di(c[i]); }   // il nome che usa Free Pascal
            { OGNI(DATI[d], "__objc_protorefs", void *, c) c[i] = protocollo(c[i]); }
            { OGNI(DATI[d], "__objc_catlist", struct ap_cat *, c) {
                Class k = classe_di(c[i]->cls); if (!k) continue;
                metodi(c[i]->inst, sostituisci, k); metodi(c[i]->cm, sostituisci, object_getClass((id)k)); adotta(k, c[i]->protos);
            } }
        }
    }
    dimentica();
    if (censo) censisci();
    // +load: prima le classi, poi le categorie. Il metodo e' quello scritto in quella classe, non ereditato.
    for (int j = 0; j < nimg; j++) for (int d = 0; DATI[d]; d++) {
        const struct cocoa_img *m = &imgs[j]; extern void cocoa_load(void *, const char *, const char *, IMP);
        { OGNI(DATI[d], "__objc_nlclslist", struct ap_classe *, c) metodi(ro_di(c[i]->isa)->metodi, cocoa_load, classe_di(c[i])); }
        { OGNI(DATI[d], "__objc_nlcatlist", struct ap_cat *, c) metodi(c[i]->cm, cocoa_load, classe_di(c[i]->cls)); }
    }
    [pool release];
}
void cocoa_load(void *c, const char *n, const char *t, IMP i) { if (!strcmp(n, "load")) ((void (*)(id, SEL))i)((id)c, @selector(load)); }

// Chi disegna in una sua immagine la rilegge appena cambia foglio: quel che ha disegnato deve esserci gia'.
static void (*foglio_vero)(id, SEL, id);
static void foglio(id s, SEL c, NSGraphicsContext *n) { NSGraphicsContext *p = [NSGraphicsContext currentContext]; if (p && p != n && ![p isDrawingToScreen]) [p flushGraphics]; foglio_vero(s, c, n); }

// Niente animazioni: quel che un programma mette nel gruppo si fa subito, e la conclusione arriva al giro dopo.
@interface OSUFine : NSObject @end
@implementation OSUFine
+ (void)fine:(id)b { CHIAMA(b); }
@end
static void gruppo_animato(id s, SEL c, id cambi, id fine) {
    if (cambi) ((void (*)(void *, id))((struct blocco *)cambi)->invoke)(cambi, [NSAnimationContext currentContext]);
    if (fine) { id b = [[fine copy] autorelease]; [OSUFine performSelector:@selector(fine:) withObject:b afterDelay:0 inModes:[NSArray arrayWithObjects:NSDefaultRunLoopMode, NSModalPanelRunLoopMode, NSEventTrackingRunLoopMode, nil]]; }
}

// ---------------- code di lavoro (Grand Central Dispatch) ----------------

struct lavoro { void *ctx; void (*f)(void *); int blocco; struct lavoro *next; struct gruppo *g; };
struct coda { Class isa; int seriale, attiva; pthread_mutex_t mu; struct lavoro *primo, *ultimo; };   // con ARC sono oggetti: il primo campo e' la classe
struct gruppo { Class isa; int n; pthread_mutex_t mu; pthread_cond_t c; struct lavoro *dopo; struct coda *dopo_q; };
struct coda cocoa_main_q = { Nil, 1, 0, PTHREAD_MUTEX_INITIALIZER };
static struct coda globale = { Nil, 0, 0, PTHREAD_MUTEX_INITIALIZER };
static __thread struct coda *corrente;

static void gruppo_esci(struct gruppo *g);
static void svolgi(struct lavoro *l) {
    if (l->blocco) { CHIAMA(l->ctx)(l->ctx); m_Block_release(l->ctx); } else l->f(l->ctx);
    if (l->g) gruppo_esci(l->g);
    free(l);
}
static struct lavoro *prendi(struct coda *q) { pthread_mutex_lock(&q->mu); struct lavoro *l = q->primo; if (l) { q->primo = l->next; if (!q->primo) q->ultimo = 0; } else q->attiva = 0; pthread_mutex_unlock(&q->mu); return l; }

static void albero(NSView *v, int d) {
    fprintf(stderr, "osu-mac: %*s%s %s maschera=%d%s\n", d * 2, "", class_getName([v class]), [NSStringFromRect([v frame]) UTF8String], (int)[v autoresizingMask], [v isHidden] ? " nascosta" : "");
    if ([v isKindOfClass:[NSButton class]]) { NSButtonCell *c = [(NSButton *)v cell]; fprintf(stderr, "osu-mac: %*s  \"%s\" posto=%d figura=%s allineato=%d\n", d * 2, "", [[c title] UTF8String], (int)[c imagePosition], [[[c image] description] UTF8String], (int)[c alignment]); }
    if (d < 16) for (NSView *q in [v subviews]) albero(q, d + 1);
}
@interface OSUCoda : NSObject @end
@implementation OSUCoda
// Su macOS un programma senza finestre mostra comunque il suo menu in cima allo schermo. Qui il menu sta dentro
// le finestre: se dopo l'avvio non ce n'e' nessuna, ne apriamo una piccola che lo porta (e chiude il programma).
+ (void)nessuna {
    extern const char *dice(const char *, const char *);
    for (NSWindow *w in [NSApp windows]) if ([w isVisible] && ![w isKindOfClass:NSClassFromString(@"NSIconWindow")] && [w frame].size.width > 80) return;
    if ([NSApp modalWindow]) return;
    NSString *nome = [[[NSBundle mainBundle] infoDictionary] objectForKey:@"CFBundleName"]; if (!nome) nome = [[NSProcessInfo processInfo] processName];
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 680, 110) styleMask:NSTitledWindowMask | NSClosableWindowMask | NSMiniaturizableWindowMask backing:NSBackingStoreBuffered defer:NO];
    [w setTitle:nome]; [w setReleasedWhenClosed:NO];
    NSTextField *t = [[NSTextField alloc] initWithFrame:NSMakeRect(20, 20, 640, 60)];
    [t setBezeled:NO]; [t setDrawsBackground:NO]; [t setEditable:NO]; [t setSelectable:NO];
    [t setStringValue:[NSString stringWithFormat:[NSString stringWithUTF8String:dice("%@ è aperto. Usa il menu qui sopra, per esempio File, per aprire o creare un documento.", "%@ is open. Use the menu above, for example File, to open or create a document.")], nome]];
    [[w contentView] addSubview:t]; [w center]; [w makeKeyAndOrderFront:nil];
}
+ (void)elenca {   // diagnosi: le finestre esistenti dopo l'avvio
    for (id w in [NSApp windows]) fprintf(stderr, "osu-mac: finestra %s \"%s\" %s visibile=%d\n", class_getName([w class]), [[w title] UTF8String], [NSStringFromRect([w frame]) UTF8String], [w isVisible]);
    if (getenv("OSU_MAC_ALBERO")) for (NSWindow *w in [NSApp windows]) if ([w isVisible]) { albero([[w contentView] superview], 1); NSToolbar *t = [w toolbar]; if (t) fprintf(stderr, "osu-mac: barra %s visibile=%d comandi=%s\n", [[t identifier] UTF8String], [t isVisible], [[[t items] description] UTF8String]); }
}
  // code, gruppi e semafori non si liberano: sono pochi e vivono a lungo
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
+ (void)principale { struct lavoro *l; while ((l = prendi(&cocoa_main_q))) { NSAutoreleasePool *p = [NSAutoreleasePool new]; svolgi(l); [p release]; } }
@end

static pthread_mutex_t mu_pozzo = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t c_pozzo = PTHREAD_COND_INITIALIZER;
struct giro { struct coda *q; struct lavoro *l; struct giro *next; }; static struct giro *giri, *giri_u; static int fermi, tutti;
static void *operaio(void *x) {
    GSRegisterCurrentThread();
    for (;;) {
        pthread_mutex_lock(&mu_pozzo); fermi++;
        while (!giri) pthread_cond_wait(&c_pozzo, &mu_pozzo);
        fermi--; struct giro *g = giri; giri = g->next; if (!giri) giri_u = 0;
        pthread_mutex_unlock(&mu_pozzo);
        NSAutoreleasePool *p = [NSAutoreleasePool new];
        corrente = g->q;
        if (g->l) svolgi(g->l); else { struct lavoro *l; while ((l = prendi(g->q))) svolgi(l); }
        corrente = 0; free(g); [p release];
    }
    return 0;
}
static void avvia_giro(struct coda *q, struct lavoro *l) {
    struct giro *g = calloc(1, sizeof *g); g->q = q; g->l = l;
    pthread_mutex_lock(&mu_pozzo);
    if (giri_u) giri_u->next = g; else giri = g; giri_u = g;
    if (!fermi && tutti < 64) { pthread_t t; if (!pthread_create(&t, 0, operaio, 0)) { pthread_detach(t); tutti++; } }
    pthread_cond_signal(&c_pozzo); pthread_mutex_unlock(&mu_pozzo);
}
static void accoda(struct coda *q, struct lavoro *l) {
    if (!q->seriale) { avvia_giro(q, l); return; }
    pthread_mutex_lock(&q->mu);
    if (q->ultimo) q->ultimo->next = l; else q->primo = l; q->ultimo = l;
    int parti = !q->attiva; q->attiva = 1; pthread_mutex_unlock(&q->mu);
    if (!parti) return;
    if (q == &cocoa_main_q) {
        NSAutoreleasePool *p = [NSAutoreleasePool new];
        [OSUCoda performSelectorOnMainThread:@selector(principale) withObject:nil waitUntilDone:NO modes:[NSArray arrayWithObjects:NSDefaultRunLoopMode, NSModalPanelRunLoopMode, NSEventTrackingRunLoopMode, nil]];
        [p release];
    } else avvia_giro(q, 0);
}
static struct lavoro *nuovo(void *ctx, void (*f)(void *)) { struct lavoro *l = calloc(1, sizeof *l); l->blocco = !f; l->ctx = f ? ctx : m_Block_copy(ctx); l->f = f; return l; }
static void m_async(struct coda *q, void *b) { accoda(q, nuovo(b, 0)); }
static void m_async_f(struct coda *q, void *c, void (*f)(void *)) { accoda(q, nuovo(c, f)); }
struct attesa { pthread_mutex_t mu; pthread_cond_t c; int fatto; void *b, *ctx; void (*f)(void *); };
static void con_attesa(void *x) { struct attesa *a = x; if (a->b) CHIAMA(a->b)(a->b); else a->f(a->ctx); pthread_mutex_lock(&a->mu); a->fatto = 1; pthread_cond_signal(&a->c); pthread_mutex_unlock(&a->mu); }
static void sincrono(struct coda *q, void *b, void *ctx, void (*f)(void *)) {
    if (!q->seriale || (q == &cocoa_main_q && [NSThread isMainThread]) || corrente == q) { if (b) CHIAMA(b)(b); else f(ctx); return; }
    struct attesa a = { PTHREAD_MUTEX_INITIALIZER, PTHREAD_COND_INITIALIZER, 0, b, ctx, f };
    accoda(q, nuovo(&a, con_attesa));
    pthread_mutex_lock(&a.mu); while (!a.fatto) pthread_cond_wait(&a.c, &a.mu); pthread_mutex_unlock(&a.mu);
}
static void m_sync(struct coda *q, void *b) { sincrono(q, b, 0, 0); }
static void m_sync_f(struct coda *q, void *c, void (*f)(void *)) { sincrono(q, 0, c, f); }
static struct coda *m_queue_create(const char *n, void *attr) { struct coda *q = calloc(1, sizeof *q); q->isa = [OSUCoda class]; q->seriale = attr != (void *)&globale; pthread_mutex_init(&q->mu, 0); return q; }
static struct coda *m_global(long p, unsigned long f) { return &globale; }
static struct coda *m_mainq(void) { return &cocoa_main_q; }
struct ritardo { struct coda *q; struct lavoro *l; int64_t ns; };
static void *aspetta_ns(void *x) { struct ritardo *r = x; struct timespec t = { r->ns / 1000000000, r->ns % 1000000000 }; nanosleep(&t, 0); accoda(r->q, r->l); free(r); return 0; }
static void m_after(uint64_t quando, struct coda *q, void *b) {
    // dispatch_time di sys.c conta i nanosecondi dell'orologio che non torna indietro.
    struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); int64_t d = quando - (t.tv_sec * 1000000000ull + t.tv_nsec);
    struct ritardo *r = malloc(sizeof *r); r->q = q; r->l = nuovo(b, 0); r->ns = d > 0 ? d : 0;
    pthread_t h; if (!pthread_create(&h, 0, aspetta_ns, r)) pthread_detach(h);
}
static void m_once(long *t, void *b) {
    static pthread_mutex_t mu = PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP;
    if (__atomic_load_n(t, __ATOMIC_ACQUIRE) == ~0l) return;
    pthread_mutex_lock(&mu); if (*t != ~0l) { CHIAMA(b)(b); __atomic_store_n(t, ~0l, __ATOMIC_RELEASE); } pthread_mutex_unlock(&mu);
}
static void m_once_f(long *t, void *c, void (*f)(void *)) { if (*t != ~0l) { f(c); *t = ~0l; } }
static void m_apply(size_t n, struct coda *q, void *b) { for (size_t i = 0; i < n; i++) ((void (*)(void *, size_t))((struct blocco *)b)->invoke)(b, i); }
static void scadenza(uint64_t quando, struct timespec *t) {
    clock_gettime(CLOCK_MONOTONIC, t); int64_t d = quando - (t->tv_sec * 1000000000ull + t->tv_nsec); if (d < 0) d = 0;
    clock_gettime(CLOCK_REALTIME, t); d += t->tv_nsec; t->tv_sec += d / 1000000000; t->tv_nsec = d % 1000000000;
}
static struct gruppo *m_group_create(void) { struct gruppo *g = calloc(1, sizeof *g); g->isa = [OSUCoda class]; pthread_mutex_init(&g->mu, 0); pthread_cond_init(&g->c, 0); return g; }
static void m_group_enter(struct gruppo *g) { pthread_mutex_lock(&g->mu); g->n++; pthread_mutex_unlock(&g->mu); }
static void gruppo_esci(struct gruppo *g) {
    pthread_mutex_lock(&g->mu); struct lavoro *l = 0; struct coda *q = g->dopo_q;
    if (--g->n <= 0) { l = g->dopo; g->dopo = 0; pthread_cond_broadcast(&g->c); }
    pthread_mutex_unlock(&g->mu); if (l) accoda(q, l);
}
static void m_group_async(struct gruppo *g, struct coda *q, void *b) { struct lavoro *l = nuovo(b, 0); l->g = g; m_group_enter(g); accoda(q, l); }
static long m_group_wait(struct gruppo *g, uint64_t quando) {
    struct timespec t; long r = 0; if (quando != ~0ull) scadenza(quando, &t);
    pthread_mutex_lock(&g->mu); while (g->n > 0 && !r) r = quando == ~0ull ? pthread_cond_wait(&g->c, &g->mu) : pthread_cond_timedwait(&g->c, &g->mu, &t); pthread_mutex_unlock(&g->mu); return r;
}
static void m_group_notify(struct gruppo *g, struct coda *q, void *b) { struct lavoro *l = nuovo(b, 0); pthread_mutex_lock(&g->mu); int ora = g->n <= 0; if (!ora) { g->dopo = l; g->dopo_q = q; } pthread_mutex_unlock(&g->mu); if (ora) accoda(q, l); }

struct semaforo { Class isa; long n; pthread_mutex_t mu; pthread_cond_t c; };
static struct semaforo *m_sem_create(long n) { struct semaforo *s = calloc(1, sizeof *s); s->isa = [OSUCoda class]; s->n = n; pthread_mutex_init(&s->mu, 0); pthread_cond_init(&s->c, 0); return s; }
static long m_sem_signal(struct semaforo *s) { pthread_mutex_lock(&s->mu); s->n++; pthread_cond_signal(&s->c); pthread_mutex_unlock(&s->mu); return 0; }
static long m_sem_wait(struct semaforo *s, uint64_t quando) {
    struct timespec t; long r = 0; if (quando != ~0ull) scadenza(quando, &t);
    pthread_mutex_lock(&s->mu); while (s->n <= 0 && !r) r = quando == ~0ull ? pthread_cond_wait(&s->c, &s->mu) : pthread_cond_timedwait(&s->c, &s->mu, &t);
    if (s->n > 0) { s->n--; r = 0; } pthread_mutex_unlock(&s->mu); return r;
}

// ---------------- CoreFoundation: gli oggetti sono gli stessi di Foundation ----------------

typedef struct { long a, n; } Tratto;
static long CFVero[1];
static const void *cf_retain(id o) { return [o retain]; }
static void cf_release(id o) { [o release]; }
static id cf_autorelease(id o) { return [o autorelease]; }
static BOOL cf_equal(id a, id b) { return a == b || [a isEqual:b]; }
static unsigned long cf_hash(id a) { return [a hash]; }
static NSStringEncoding codifica(uint32_t e) { switch (e) { case 0x08000100: return NSUTF8StringEncoding; case 0x0600: return NSASCIIStringEncoding; case 0x0201: return NSISOLatin1StringEncoding; case 0x0100: return NSUnicodeStringEncoding; case 0: return NSMacOSRomanStringEncoding; case 0x0500: return NSWindowsCP1252StringEncoding; case 0x10000100: return NSUTF16BigEndianStringEncoding; case 0x14000100: return NSUTF16LittleEndianStringEncoding; } return NSUTF8StringEncoding; }
static id cf_str_c(void *a, const char *s, uint32_t e) { return s ? [[NSString alloc] initWithCString:s encoding:codifica(e)] : nil; }
static id cf_str_bytes(void *a, const uint8_t *b, long n, uint32_t e, BOOL ext) { return [[NSString alloc] initWithBytes:b length:n encoding:codifica(e)]; }
static id cf_str_chars(void *a, const unichar *s, long n) { return [[NSString alloc] initWithCharacters:s length:n]; }
static long cf_str_len(NSString *s) { return [s length]; }
static const char *cf_str_cptr(NSString *s, uint32_t e) { return 0; }
static BOOL cf_str_getc(NSString *s, char *b, long n, uint32_t e) { return [s getCString:b maxLength:n encoding:codifica(e)]; }
static void cf_str_getchars(NSString *s, Tratto r, unichar *b) { [s getCharacters:b range:NSMakeRange(r.a, r.n)]; }
static unichar cf_str_at(NSString *s, long i) { return [s characterAtIndex:i]; }
static long cf_str_max(long n, uint32_t e) { return n * 4; }
static long cf_str_cmp(NSString *a, NSString *b, unsigned long o) { return [a compare:b options:o & 0xFF]; }
static id cf_str_copy(void *a, id s) { return [s copy]; }
static id cf_str_mut(void *a, long m, id s) { return [[NSMutableString alloc] initWithString:s ? s : @""]; }
static id cf_str_mut0(void *a, long m) { return [NSMutableString new]; }
static void cf_str_app(NSMutableString *s, NSString *t) { if (t) [s appendString:t]; }
static id cf_str_sub(void *a, NSString *s, Tratto r) { return [[s substringWithRange:NSMakeRange(r.a, r.n)] copy]; }
static id cf_str_fmt(void *a, void *o, NSString *f, ...) { va_list v; va_start(v, f); id s = [[NSString alloc] initWithFormat:f arguments:v]; va_end(v); return s; }
static long cf_arr_n(NSArray *a) { return [a count]; }
static id cf_arr_at(NSArray *a, long i) { return [a objectAtIndex:i]; }
static id cf_arr_new(void *a, const id *v, long n, void *cb) { return [[NSArray alloc] initWithObjects:v count:n]; }
static id cf_arr_mut(void *a, long n, void *cb) { return [NSMutableArray new]; }
static id cf_arr_mutc(void *a, long n, NSArray *o) { return [o mutableCopy]; }
static void cf_arr_app(NSMutableArray *a, id o) { if (o) [a addObject:o]; }
// Un CFDictionary con chiavi o valori che non sono oggetti (numeri, puntatori: senza le funzioni di CFType):
// non puo' essere un NSDictionary. Chiavi confrontate per valore, oppure con isEqual: se sono oggetti.
// Le funzioni del programma per tenere, lasciare e confrontare chiavi e valori (kr, kl, ke, vr, vl) si rispettano.
typedef const void *(*cf_tieni)(void *, const void *); typedef void (*cf_lascia)(void *, const void *); typedef unsigned char (*cf_uguali)(const void *, const void *);
@interface OSUGrezzo : NSObject { @public void **k, **v; long n, posti; BOOL oggetti_k, oggetti_v; cf_tieni kr, vr; cf_lascia kl, vl; cf_uguali ke; } @end
static long gr_dove(OSUGrezzo *g, void *c); static void gr_metti(OSUGrezzo *g, void *c, void *val); static void gr_togli(OSUGrezzo *g, long i); static void gr_vuota(OSUGrezzo *g);
@implementation OSUGrezzo
- (void)dealloc { gr_vuota(self); free(k); free(v); [super dealloc]; }
- (NSUInteger)count { return n; }
- (id)objectForKey:(id)c { long i = gr_dove(self, c); return i < 0 ? nil : v[i]; }
- (id)valueForKey:(id)c { return [self objectForKey:c]; }
- (id)objectForKeyedSubscript:(id)c { return [self objectForKey:c]; }
- (void)setObject:(id)o forKey:(id)c { gr_metti(self, c, o); }
- (void)setObject:(id)o forKeyedSubscript:(id)c { gr_metti(self, c, o); }
- (void)removeObjectForKey:(id)c { long i = gr_dove(self, c); if (i >= 0) gr_togli(self, i); }
- (void)removeAllObjects { gr_vuota(self); }
- (NSArray *)allKeys { return [NSArray arrayWithObjects:(id *)k count:n]; }
- (NSArray *)allValues { return [NSArray arrayWithObjects:(id *)v count:n]; }
- (NSEnumerator *)keyEnumerator { return [[self allKeys] objectEnumerator]; }
- (NSEnumerator *)objectEnumerator { return [[self allValues] objectEnumerator]; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)st objects:(id *)buf count:(NSUInteger)len {
    if (st->state >= (unsigned long)n) return 0; st->itemsPtr = (id *)k + st->state; st->mutationsPtr = (unsigned long *)&posti; NSUInteger q = n - st->state; st->state = n; return q;
}
@end
static char cf_cb_chiavi[48], cf_cb_valori[40], cf_cb_copia[48];
static Class grezzo;
static int e_grezzo(id d) { if (!grezzo) grezzo = [OSUGrezzo class]; return d && object_getClass(d) == grezzo; }
static long gr_dove(OSUGrezzo *g, void *c) {
    for (long i = 0; i < g->n; i++) if (g->k[i] == c || (g->ke ? g->ke(g->k[i], c) : (g->oggetti_k && c && [(id)g->k[i] isEqual:(id)c]))) return i;
    return -1;
}
static void *gr_kt(OSUGrezzo *g, void *c) { return g->oggetti_k ? [(id)c retain] : g->kr ? (void *)g->kr(0, c) : c; }
static void *gr_vt(OSUGrezzo *g, void *c) { return g->oggetti_v ? [(id)c retain] : g->vr ? (void *)g->vr(0, c) : c; }
static void gr_kl(OSUGrezzo *g, void *c) { if (g->oggetti_k) [(id)c release]; else if (g->kl) g->kl(0, c); }
static void gr_vl(OSUGrezzo *g, void *c) { if (g->oggetti_v) [(id)c release]; else if (g->vl) g->vl(0, c); }
static void gr_metti(OSUGrezzo *g, void *c, void *val) {
    long i = gr_dove(g, c);
    if (i >= 0) { void *nv = gr_vt(g, val), *vv = g->v[i]; g->v[i] = nv; gr_vl(g, vv); return; }
    if (g->n == g->posti) { g->posti = g->posti ? g->posti * 2 : 16; g->k = realloc(g->k, g->posti * sizeof(void *)); g->v = realloc(g->v, g->posti * sizeof(void *)); }
    g->k[g->n] = gr_kt(g, c); g->v[g->n] = gr_vt(g, val); g->n++;
}
static void gr_togli(OSUGrezzo *g, long i) { void *c = g->k[i], *val = g->v[i]; g->n--; g->k[i] = g->k[g->n]; g->v[i] = g->v[g->n]; gr_kl(g, c); gr_vl(g, val); }
static void gr_vuota(OSUGrezzo *g) { while (g->n > 0) gr_togli(g, g->n - 1); }
static id gr_nuovo(void *kc, void *vc) {
    OSUGrezzo *g = [OSUGrezzo new]; g->oggetti_k = kc == cf_cb_chiavi || kc == cf_cb_copia; g->oggetti_v = vc == cf_cb_valori;
    // Strutture del Mac: { versione, tieni, lascia, descrizione, uguali, impronta } per le chiavi, senza impronta per i valori.
    if (kc && !g->oggetti_k) { void **q = kc; g->kr = (cf_tieni)q[1]; g->kl = (cf_lascia)q[2]; g->ke = (cf_uguali)q[4]; }
    if (vc && !g->oggetti_v) { void **q = vc; g->vr = (cf_tieni)q[1]; g->vl = (cf_lascia)q[2]; }
    return g;
}
static int cb_normali(void *kc, void *vc) { return (kc == cf_cb_chiavi || kc == cf_cb_copia) && vc == cf_cb_valori; }
static id cf_dict_get(NSDictionary *d, id k) { if (e_grezzo(d)) { OSUGrezzo *g = (id)d; long i = gr_dove(g, k); return i < 0 ? nil : g->v[i]; } return [d objectForKey:k]; }
static void cf_dict_vuota(NSMutableDictionary *d) { if (e_grezzo(d)) gr_vuota((id)d); else [d removeAllObjects]; }
static void cf_dict_cambia(NSMutableDictionary *d, id k, id v) { if (e_grezzo(d)) { if (gr_dove((id)d, k) >= 0) gr_metti((id)d, k, v); } else if (k && v && [d objectForKey:k]) [d setObject:v forKey:k]; }
static id cf_dict_copia(void *a, NSDictionary *d) {
    if (!e_grezzo(d)) return [d mutableCopy];
    OSUGrezzo *g = (id)d, *c = [OSUGrezzo new]; c->oggetti_k = g->oggetti_k; c->oggetti_v = g->oggetti_v; c->kr = g->kr; c->kl = g->kl; c->ke = g->ke; c->vr = g->vr; c->vl = g->vl;
    for (long i = 0; i < g->n; i++) gr_metti(c, g->k[i], g->v[i]); return c;
}
static id cf_dict_copia_m(void *a, long cap, NSDictionary *d) { return cf_dict_copia(a, d); }
static BOOL cf_dict_getif(NSDictionary *d, id k, id *v) {
    if (e_grezzo(d)) { OSUGrezzo *g = (id)d; long i = gr_dove(g, k); if (i >= 0 && v) *v = g->v[i]; return i >= 0; }
    id o = [d objectForKey:k]; if (o && v) *v = o; return o != nil; }
static BOOL cf_dict_ha(NSDictionary *d, id k) { if (e_grezzo(d)) return gr_dove((id)d, k) >= 0; return [d objectForKey:k] != nil; }
static long cf_dict_n(NSDictionary *d) { return [d count]; }
static id cf_dict_mut(void *a, long n, void *k, void *v) { return cb_normali(k, v) ? [NSMutableDictionary new] : gr_nuovo(k, v); }
static id cf_dict_new(void *a, const id *k, const id *v, long n, void *kc, void *vc) {
    if (cb_normali(kc, vc)) return [[NSDictionary alloc] initWithObjects:v forKeys:k count:n];
    id g = gr_nuovo(kc, vc); for (long i = 0; i < n; i++) gr_metti(g, k[i], v[i]); return g;
}
static void cf_dict_set(NSMutableDictionary *d, id k, id v) { if (e_grezzo(d)) { gr_metti((id)d, k, v); return; } if (k && v) [d setObject:v forKey:k]; }
static void cf_dict_rem(NSMutableDictionary *d, id k) {
    if (e_grezzo(d)) { long i = gr_dove((id)d, k); if (i >= 0) gr_togli((id)d, i); return; }
    [d removeObjectForKey:k]; }
static void cf_dict_tutti(NSDictionary *d, void **k, void **v) {
    if (e_grezzo(d)) { OSUGrezzo *g = (id)d; for (long i = 0; i < g->n; i++) { if (k) k[i] = g->k[i]; if (v) v[i] = g->v[i]; } return; }
    long i = 0; for (id c in d) { if (k) k[i] = c; if (v) v[i] = [d objectForKey:c]; i++; }
}
static void cf_dict_ogni(NSDictionary *d, void (*f)(const void *, const void *, void *), void *ctx) {
    if (e_grezzo(d)) { OSUGrezzo *g = (id)d; for (long i = 0; i < g->n; i++) f(g->k[i], g->v[i], ctx); return; }
    for (id c in [d allKeys]) f(c, [d objectForKey:c], ctx);
}
static long cf_data_n(NSData *d) { return [d length]; }
static const void *cf_data_p(NSData *d) { return [d bytes]; }
static id cf_data_new(void *a, const void *p, long n) { return [[NSData alloc] initWithBytes:p length:n]; }
static BOOL cf_num_get(NSNumber *n, long t, void *p) {
    switch (t) { case 1: case 7: *(int8_t *)p = [n charValue]; break; case 2: case 8: *(int16_t *)p = [n shortValue]; break; case 3: case 9: *(int32_t *)p = [n intValue]; break;
    case 4: case 10: case 11: case 14: case 15: *(int64_t *)p = [n longLongValue]; break; case 5: case 12: *(float *)p = [n floatValue]; break; default: *(double *)p = [n doubleValue]; } return YES;
}
static id cf_num_new(void *a, long t, const void *p) {
    switch (t) { case 1: case 7: return [[NSNumber alloc] initWithChar:*(int8_t *)p]; case 2: case 8: return [[NSNumber alloc] initWithShort:*(int16_t *)p]; case 3: case 9: return [[NSNumber alloc] initWithInt:*(int32_t *)p];
    case 4: case 10: case 11: case 14: case 15: return [[NSNumber alloc] initWithLongLong:*(int64_t *)p]; case 5: case 12: return [[NSNumber alloc] initWithFloat:*(float *)p]; } return [[NSNumber alloc] initWithDouble:*(double *)p];
}
static BOOL cf_bool(NSNumber *n) { return [n boolValue]; }
static unsigned long cf_tipo_di(id o) {
    static const char *const n[] = { "NSString", "NSArray", "NSDictionary", "NSData", "NSNumber", "NSURL", "NSDate", "NSBundle", "NSSet", 0 };
    for (int i = 0; n[i]; i++) if ([o isKindOfClass:objc_getClass(n[i])]) return i + 1; return 0;
}
#define TIPO(n, v) static unsigned long cf_t_##n(void) { return v; }
TIPO(str, 1) TIPO(arr, 2) TIPO(dict, 3) TIPO(data, 4) TIPO(num, 5) TIPO(url, 6) TIPO(date, 7) TIPO(bundle, 8) TIPO(set, 9)
static id cf_bundle_main(void) { return [NSBundle mainBundle]; }
static id cf_bundle_id(NSBundle *b) { return [b bundleIdentifier]; }
static id cf_bundle_info(NSBundle *b, NSString *k) { return [b objectForInfoDictionaryKey:k]; }
static id cf_bundle_url(NSBundle *b) { return [[NSURL alloc] initFileURLWithPath:[b bundlePath]]; }
static id cf_bundle_res(NSBundle *b, NSString *n, NSString *t, NSString *d) { NSString *p = [b pathForResource:n ofType:t inDirectory:d]; return p ? [[NSURL alloc] initFileURLWithPath:p] : nil; }
static id cf_bundle_loc(NSBundle *b, NSString *k, NSString *v, NSString *t) { return [[b localizedStringForKey:k value:v table:t] retain]; }
static id cf_url_path(NSURL *u, long s) { return [[u path] copy]; }
static BOOL cf_url_rep(NSURL *u, BOOL r, char *b, long n) { return [[u path] getCString:b maxLength:n encoding:NSUTF8StringEncoding]; }
static id cf_url_new(void *a, NSString *s, NSURL *b) { return [[NSURL alloc] initWithString:s relativeToURL:b]; }
static id cf_url_file(void *a, NSString *p, long s, BOOL d) { return [[NSURL alloc] initFileURLWithPath:p]; }
static id cf_pref_get(NSString *k, id app) { return [[[NSUserDefaults standardUserDefaults] objectForKey:k] retain]; }
static void cf_pref_set(NSString *k, id v, id app) { if (v) [[NSUserDefaults standardUserDefaults] setObject:v forKey:k]; else [[NSUserDefaults standardUserDefaults] removeObjectForKey:k]; }
static BOOL cf_pref_sync(id app) { return [[NSUserDefaults standardUserDefaults] synchronize]; }
static double cf_ora(void) { return [NSDate timeIntervalSinceReferenceDate]; }
static id cf_uuid(void *a) { return [NSUUID new]; }
static id cf_uuid_str(void *a, NSUUID *u) { return [[u UUIDString] copy]; }
static void cf_loop_run(void) { [[NSRunLoop currentRunLoop] run]; }
static id cf_loop_cur(void) { return [NSRunLoop currentRunLoop]; }
static id cf_loop_main(void) { return [NSRunLoop mainRunLoop]; }
static void cf_log(long l, NSString *f, ...) { va_list v; va_start(v, f); NSLogv(f, v); va_end(v); }

// Colori, rettangoli e percorsi di CoreGraphics che AppKit usa anche da solo.
static BOOL cg_rect_eq(NSRect a, NSRect b) { return NSEqualRects(a, b); }
static NSRect cg_inset(NSRect r, double x, double y) { return NSInsetRect(r, x, y); }
static NSRect cg_offset(NSRect r, double x, double y) { return NSOffsetRect(r, x, y); }
static BOOL cg_contains(NSRect r, NSPoint p) { return p.x >= NSMinX(r) && p.x < NSMaxX(r) && p.y >= NSMinY(r) && p.y < NSMaxY(r); }
static double cg_w(NSRect r) { return fabs(r.size.width); } static double cg_h(NSRect r) { return fabs(r.size.height); }
static double cg_x0(NSRect r) { return NSMinX(r); } static double cg_x1(NSRect r) { return NSMaxX(r); } static double cg_xm(NSRect r) { return NSMidX(r); }
static double cg_y0(NSRect r) { return NSMinY(r); } static double cg_y1(NSRect r) { return NSMaxY(r); } static double cg_ym(NSRect r) { return NSMidY(r); }
static NSRect cg_integral(NSRect r) { return NSIntegralRect(r); }
static NSRect cg_union(NSRect a, NSRect b) { return NSUnionRect(a, b); } static NSRect cg_inter(NSRect a, NSRect b) { return NSIntersectionRect(a, b); }
static BOOL cg_empty(NSRect r) { return NSIsEmptyRect(r); }

// ---------------- Unicode, errori e avvio ----------------

// Il testo di una finestra disegnata con Xcode: quello di partenza, e la chiave della traduzione nel file
// .strings che porta il nome della finestra.
static NSString *finestra_tab;
@interface NSLocalizableString : NSObject @end
@implementation NSLocalizableString
- (id)initWithCoder:(NSCoder *)c {
    NSString *k = [c decodeObjectForKey:@"NSKey"], *d = [c decodeObjectForKey:@"NSDev"]; [self release];
    NSString *t = k && finestra_tab ? [[NSBundle mainBundle] localizedStringForKey:k value:d table:finestra_tab] : d;
    return [(t ? t : @"") retain];
}
@end
static BOOL (*nib_vero)(Class, SEL, NSString *, NSDictionary *, NSZone *);
static BOOL nib_carica(Class c, SEL s, NSString *f, NSDictionary *t, NSZone *z) {
    if (!f) return NO;   // un controllore che si fa la finestra da solo
    NSString *prima = finestra_tab; finestra_tab = [[[f lastPathComponent] stringByDeletingPathExtension] copy];
    BOOL r = nib_vero(c, s, f, t, z);
    [finestra_tab release]; finestra_tab = prima; return r;
}

// I componenti aggiuntivi di un programma Mac sono a loro volta file di macOS.
static BOOL (*bundle_load_vero)(id, SEL);
static NSString *bundle_exe(NSBundle *b) {
    NSString *n = [[b infoDictionary] objectForKey:@"CFBundleExecutable"], *p = [b bundlePath]; if (!n) return nil;
    NSString *e = [[p stringByAppendingPathComponent:@"MacOS"] stringByAppendingPathComponent:n];
    if (![[NSFileManager defaultManager] fileExistsAtPath:e]) e = [p stringByAppendingPathComponent:n];
    return [[NSFileManager defaultManager] fileExistsAtPath:e] ? e : nil;
}
static BOOL bundle_load(NSBundle *b, SEL s) {
    NSString *e = bundle_exe(b); int fd = e ? open([e fileSystemRepresentation], O_RDONLY) : -1; uint32_t m = 0;
    if (fd >= 0) { read(fd, &m, 4); close(fd); }
    if (m == 0xFEEDFACF || m == 0xBEBAFECA || m == 0xBFBAFECA) return apri_libreria([e fileSystemRepresentation]) != 0;
    return bundle_load_vero(b, s);
}
static Class bundle_principal(NSBundle *b, SEL s) { bundle_load(b, s); NSString *n = [[b infoDictionary] objectForKey:@"NSPrincipalClass"]; return n ? NSClassFromString(n) : Nil; }
static Class bundle_named(NSBundle *b, SEL s, NSString *n) { bundle_load(b, s); return NSClassFromString(n); }

// Il programma Mac trova le sue risorse accanto a se': GNUstep cerca invece accanto al caricatore.
// Per lui la cartella di un programma Mac e' "Contents", dove stanno Info.plist e Resources; al programma
// si risponde invece con il percorso intero.
extern Class (*GSUnknownArchivedClass)(NSString *);   // aggiunta nostra a gnustep-base
static Class sconosciuta(NSString *n) { return finta([n UTF8String]); }
static NSString *cartella_app;
static id (*bundle_init_vero)(id, SEL, NSString *);
static id bundle_init(id self, SEL s, NSString *p) {
    NSString *c = [p stringByAppendingPathComponent:@"Contents"]; BOOL d = NO;
    if (p && ![p hasSuffix:@".framework"] && [[NSFileManager defaultManager] fileExistsAtPath:c isDirectory:&d] && d) p = c;
    return bundle_init_vero(self, s, p);
}
static NSString *bundle_path(NSBundle *b, SEL s) { NSString *p = [b bundlePath]; return [[p lastPathComponent] isEqualToString:@"Contents"] ? [p stringByDeletingLastPathComponent] : p; }
static NSURL *bundle_url(NSBundle *b, SEL s) { return [NSURL fileURLWithPath:bundle_path(b, s)]; }
static NSBundle *principale(Class c, SEL s) { static NSBundle *b; if (!b) b = [[NSBundle alloc] initWithPath:cartella_app]; return b; }
static NSBundle *bundle_di_classe(Class c, SEL s, Class k) {
    if (!k || !class_getName(k)) return principale(c, s);
    if (!tab_get(&nostre, k)) return [NSBundle bundleForClass:k];
    const char *f = cocoa_file(tab_get(&origini, k)); NSString *p = f ? [NSString stringWithUTF8String:f] : nil;
    NSRange r = [p rangeOfString:@"/Contents/MacOS/" options:NSBackwardsSearch], q = [p rangeOfString:@".framework/" options:NSBackwardsSearch];
    if (q.length && (!r.length || q.location > r.location)) return [NSBundle bundleWithPath:[p substringToIndex:NSMaxRange(q) - 1]];
    return r.length ? [NSBundle bundleWithPath:[p substringToIndex:r.location]] : [NSBundle mainBundle];
}

// Chi chiede l'indirizzo di un metodo che non c'e' riceve una funzione che non fa niente.
static id niente(id o, SEL s) { return nil; }
static IMP imp_di_classe(Class c, SEL s, SEL q) { return class_getInstanceMethod(c, q) ? class_getMethodImplementation(c, q) : (IMP)niente; }
static IMP imp_di(id o, SEL s, SEL q) { return imp_di_classe(object_getClass(o), s, q); }

extern void cocoa_tasti(NSView *, SEL, NSArray *);
// I tasti hanno sul Mac altri numeri: da quelli di Linux (quelli di X meno 8) ai suoi.
static const uint8_t TASTI[127] = { 255, 53, 18, 19, 20, 21, 23, 22, 26, 28, 25, 29, 27, 24, 51, 48, 12, 13, 14, 15, 17, 16, 32, 34, 31, 35, 33, 30, 36, 59, 0, 1, 2, 3, 5, 4, 38, 40, 37, 41, 39, 50, 56, 42, 6, 7, 8, 9, 11, 45, 46, 43, 47, 44, 60, 67, 58, 49, 57, 122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 71, 255, 89, 91, 92, 78, 86, 87, 88, 69, 83, 84, 85, 82, 65, 255, 255, 10, 103, 111, 255, 255, 255, 255, 255, 255, 255, 76, 62, 75, 255, 61, 255, 115, 126, 116, 123, 124, 119, 125, 121, 114, 117, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 55, 54 };
static unsigned short tasto(NSEvent *e, SEL s) { int k = [e keyCode] - 8; return k >= 0 && k < 127 ? TASTI[k] : 0xFF; }

// Un evento messo in coda da un altro thread deve svegliare la finestra, che altrimenti lo vede solo al tasto dopo.
@interface NSApplication (OSUCoda) - (void)osu_accoda:(NSArray *)a; @end
@implementation NSApplication (OSUCoda) - (void)osu_accoda:(NSArray *)a { [self postEvent:[a objectAtIndex:0] atStart:[[a objectAtIndex:1] boolValue]]; } @end
static void ev_accoda(NSApplication *a, SEL s, NSEvent *e, BOOL primo) {
    if ([NSThread isMainThread]) { [a postEvent:e atStart:primo]; return; }
    [a performSelectorOnMainThread:@selector(osu_accoda:) withObject:[NSArray arrayWithObjects:e, [NSNumber numberWithBool:primo], nil] waitUntilDone:NO modes:[NSArray arrayWithObjects:NSDefaultRunLoopMode, NSModalPanelRunLoopMode, NSEventTrackingRunLoopMode, nil]];
}

// Metodi con una risposta diversa solo per chi chiama dal programma Mac: GNUstep al suo interno non li vede.
// Sul Mac 1 e' "a destra" e 2 "al centro"; in GNUstep il contrario.
#define GIRA(a) ((a) == 1 || (a) == 2 ? 3 - (a) : (a))
static NSInteger allineato(id o, SEL s) { NSInteger a = [(NSCell *)o alignment]; return GIRA(a); }
static void allinea(id o, SEL s, NSInteger a) { [(NSCell *)o setAlignment:GIRA(a)]; }
static void allinea_tratto(id o, SEL s, NSInteger a, NSRange r) { [(NSTextView *)o setAlignment:GIRA(a) range:r]; }
static const struct { const char *c, *s; void *f; int meta; } per_il_mac[] = {
    { "NSCell", "alignment", allineato }, { "NSCell", "setAlignment:", allinea }, { "NSControl", "alignment", allineato }, { "NSControl", "setAlignment:", allinea }, { "NSText", "alignment", allineato }, { "NSText", "setAlignment:", allinea },
    { "NSParagraphStyle", "alignment", allineato }, { "NSMutableParagraphStyle", "setAlignment:", allinea }, { "NSTextView", "setAlignment:range:", allinea_tratto },
    { "NSBundle", "principalClass", bundle_principal }, { "NSBundle", "classNamed:", bundle_named }, { "NSBundle", "executablePath", bundle_exe },
    { "NSBundle", "bundlePath", bundle_path }, { "NSBundle", "bundleURL", bundle_url }, { "NSBundle", "bundleForClass:", bundle_di_classe, 1 },
    { "NSView", "interpretKeyEvents:", cocoa_tasti }, { "NSEvent", "keyCode", tasto }, { "NSApplication", "postEvent:atStart:", ev_accoda },
    { "NSObject", "instanceMethodForSelector:", imp_di_classe, 1 }, { "NSObject", "methodForSelector:", imp_di }, { "NSObject", "methodForSelector:", imp_di, 1 },
    { 0 }
};
static IMP risposta_mac(Class c, SEL s) {
    const char *n = sel_getName(s); int meta = class_isMetaClass(c);
    for (int i = 0; per_il_mac[i].c; i++) if (per_il_mac[i].meta == meta && !strcmp(per_il_mac[i].s, n)) {
        Class k = objc_getClass(per_il_mac[i].c), x = meta ? objc_getClass(class_getName(c)) : c;
        for (; x; x = class_getSuperclass(x)) { if (x == k) return (IMP)per_il_mac[i].f; if (tab_get(&nostre, x)) break; }
    }
    return 0;
}

static int m_NSApplicationMain(int argc, const char **argv) {
    NSAutoreleasePool *pool = [NSAutoreleasePool new];
    NSDictionary *info = [[NSBundle mainBundle] infoDictionary];
    NSString *pc = [info objectForKey:@"NSPrincipalClass"]; Class c = pc ? NSClassFromString(pc) : Nil;
    if (!c) c = [NSApplication class];
    [c sharedApplication];
    NSString *nib = [info objectForKey:@"NSMainNibFile"];
    if (parla) fprintf(stderr, "osu-mac: %s, finestra principale %s\n", [[[NSBundle mainBundle] bundlePath] UTF8String], [nib UTF8String]);
    if (nib && ![NSBundle loadNibNamed:nib owner:NSApp]) fprintf(stderr, "osu-mac: la finestra principale (%s) non si carica\n", [nib UTF8String]);
    [OSUCoda performSelector:@selector(nessuna) withObject:nil afterDelay:6];
    if (parla) [OSUCoda performSelector:@selector(elenca) withObject:nil afterDelay:getenv("OSU_MAC_ALBERO") ? MAX(3, atoi(getenv("OSU_MAC_ALBERO"))) : 3];
    [NSApp run];
    [pool release];
    return 0;
}

#define F(n, f) { n, (void *)f }
// imp_implementationWithBlock: un pezzetto di codice che mette il blocco al posto di self, self al posto del
// selettore, e salta alla funzione del blocco (come fa macOS).
static IMP m_imp_blocco(id blocco) {
    static unsigned char *pagina; static int usati;
    void **b = m_Block_copy(blocco); if (!b) return 0;
    if (!pagina || usati == 4096 / 32) { pagina = mmap(0, 4096, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); usati = 0; if (pagina == MAP_FAILED) { pagina = 0; return 0; } }
    unsigned char *c = pagina + 32 * usati++, *q = c;
    *q++ = 0x48; *q++ = 0x89; *q++ = 0xfe;                       // mov %rdi,%rsi
    *q++ = 0x48; *q++ = 0xbf; memcpy(q, &b, 8); q += 8;           // movabs $blocco,%rdi
    *q++ = 0x48; *q++ = 0xb8; memcpy(q, &b[2], 8); q += 8;        // movabs $funzione,%rax
    *q++ = 0xff; *q++ = 0xe0;                                     // jmp *%rax
    return (IMP)c;
}
static id m_imp_blocco_di(IMP i) { unsigned char *c = (void *)i; id b = nil; if (c && c[0] == 0x48 && c[1] == 0x89 && c[2] == 0xfe && c[3] == 0x48 && c[4] == 0xbf) memcpy(&b, c + 5, 8); return b; }
static BOOL m_imp_togli(IMP i) { return m_imp_blocco_di(i) != nil; }
// GNUstep (compilato senza blocchi) tiene il blocco cosi' com'e': se stava sulla pila di chi chiama, quando arriva
// l'avviso non c'e' piu'. Lo copiamo prima.
static id (*osserva_vero)(id, SEL, id, id, id, id);
static id osserva(id c, SEL s, id nome, id ogg, id coda, id blocco) { return osserva_vero(c, s, nome, ogg, coda, blocco ? m_Block_copy(blocco) : nil); }
// Le distanze fra parentesi del formato visivo ("-(>=8)-", "-(12@250)-") GNUstep non le capisce: diventano
// distanze semplici. Un formato che resta incomprensibile non deve fermare il programma: nessun vincolo.
static NSArray *(*formato_vero)(id, SEL, NSString *, NSUInteger, id, id);
static NSArray *formato(id c, SEL s, NSString *f, NSUInteger o, id metriche, id viste) {
    NSMutableString *m = [NSMutableString stringWithString:f ? f : @""]; NSUInteger da = 0;
    for (;;) {
        NSRange a = [m rangeOfString:@"-(" options:0 range:NSMakeRange(da, [m length] - da)]; if (a.location == NSNotFound) break;
        NSRange b = [m rangeOfString:@")-" options:0 range:NSMakeRange(a.location, [m length] - a.location)]; if (b.location == NSNotFound) break;
        NSString *dentro = [m substringWithRange:NSMakeRange(a.location + 2, b.location - a.location - 2)];
        NSRange v = [dentro rangeOfString:@","]; if (v.location != NSNotFound) dentro = [dentro substringToIndex:v.location];
        v = [dentro rangeOfString:@"@"]; if (v.location != NSNotFound) dentro = [dentro substringToIndex:v.location];
        dentro = [dentro stringByTrimmingCharactersInSet:[NSCharacterSet characterSetWithCharactersInString:@"=<> "]];
        NSString *nuovo = [NSString stringWithFormat:@"-%@-", dentro];
        [m replaceCharactersInRange:NSMakeRange(a.location, b.location + 2 - a.location) withString:nuovo]; da = a.location + [nuovo length] - 1;
    }
    @try { return formato_vero(c, s, m, o, metriche, viste); }
    @catch (id e) { if (parla) fprintf(stderr, "osu-mac: formato dei vincoli non capito: %s\n", [f UTF8String]); return [NSArray array]; }
}
static void osserva_prepara(void) {
    formato_vero = (void *)class_replaceMethod(object_getClass((id)[NSLayoutConstraint class]), @selector(constraintsWithVisualFormat:options:metrics:views:), (IMP)formato, "@48@0:8@16Q24@32@40");
    osserva_vero = (void *)class_replaceMethod([NSNotificationCenter class], @selector(addObserverForName:object:queue:usingBlock:), (IMP)osserva, "@48@0:8@16@24@32@40");
}
// Una classe creata con objc_allocateClassPair e non ancora registrata: in questa libreria la madre e' ancora
// soltanto un nome, e chi cerca un metodo ereditato cadrebbe (TransformerKit lo fa in +load).
struct cl_gnu { struct cl_gnu *meta; void *madre; const char *nome; long versione; unsigned long info; };
static Class madre_vera(Class c) {
    struct cl_gnu *g = (void *)c;
    if (!(g->info & 0x10)) return c;
    Class m = g->madre ? objc_lookUpClass((const char *)g->madre) : Nil;
    return (g->info & 2) && m ? object_getClass((id)m) : m;
}
static Method mac_metodo(Class c, SEL s) {
    if (!c || !s) return 0;
    if (!(((struct cl_gnu *)c)->info & 0x10)) return class_getInstanceMethod(c, s);
    unsigned n = 0; Method *l = class_copyMethodList(c, &n), r = 0;
    for (unsigned i = 0; i < n && !r; i++) if (sel_isEqual(method_getName(l[i]), s)) r = l[i];
    free(l);
    return r ? r : mac_metodo(madre_vera(c), s);
}
static Method mac_metodo_classe(Class c, SEL s) { return c ? mac_metodo((Class)((struct cl_gnu *)c)->meta, s) : 0; }
static IMP mac_imp(Class c, SEL s) {
    if (c && (((struct cl_gnu *)c)->info & 0x10)) { Method m = mac_metodo(c, s); return m ? method_getImplementation(m) : 0; }
    return class_getMethodImplementation(c, s);
}
static BOOL mac_risponde(Class c, SEL s) { return c && (((struct cl_gnu *)c)->info & 0x10) ? mac_metodo(c, s) != 0 : class_respondsToSelector(c, s); }
static Class mac_madre(Class c) { return c && (((struct cl_gnu *)c)->info & 0x10) ? madre_vera(c) : class_getSuperclass(c); }
static const struct { const char *n; void *p; } nomi[] = {
    F("imp_implementationWithBlock", m_imp_blocco), F("imp_getBlock", m_imp_blocco_di), F("imp_removeBlock", m_imp_togli),
    F("class_getInstanceMethod", mac_metodo), F("class_getClassMethod", mac_metodo_classe), F("class_getMethodImplementation", mac_imp), F("class_respondsToSelector", mac_risponde), F("class_getSuperclass", mac_madre),
    F("objc_msgSend", porta_msg), F("objc_msgSend_fpret", porta_msg), F("objc_msgSend_fp2ret", porta_msg), F("objc_msgSend_stret", porta_msg_stret),
    F("objc_msgSendSuper", porta_super), F("objc_msgSendSuper2", porta_super2), F("objc_msgSendSuper_stret", porta_super_stret), F("objc_msgSendSuper2_stret", porta_super2_stret),
    F("objc_msgSend_fixup", porta_fix), F("objc_msgSend_fpret_fixup", porta_fix), F("objc_msgSend_stret_fixup", porta_fix_stret), F("objc_msgSendSuper2_fixup", porta_fix_super), F("objc_msgSendSuper2_stret_fixup", porta_fix_super_stret),
    F("objc_retain", m_retain), F("objc_release", m_release), F("objc_autorelease", m_autorelease), F("objc_retainAutorelease", m_retainAutorelease), F("objc_retainAutoreleaseReturnValue", m_retainAutorelease),
    F("objc_autoreleaseReturnValue", m_autorelease), F("objc_retainAutoreleasedReturnValue", m_retain), F("objc_unsafeClaimAutoreleasedReturnValue", m_identico), F("objc_claimAutoreleasedReturnValue", m_retain),
    F("objc_storeStrong", m_storeStrong), F("objc_retainBlock", m_retainBlock), F("objc_autoreleasePoolPush", m_poolPush), F("objc_autoreleasePoolPop", m_poolPop),
    F("objc_initWeak", m_initWeak), F("objc_storeWeak", m_storeWeak), F("objc_storeWeakOrNil", m_storeWeak), F("objc_initWeakOrNil", m_initWeak), F("objc_loadWeak", m_loadWeak), F("objc_loadWeakRetained", m_loadWeakRetained), F("objc_destroyWeak", m_destroyWeak), F("objc_copyWeak", m_copyWeak), F("objc_moveWeak", m_moveWeak),
    F("objc_alloc", m_alloc), F("objc_allocWithZone", m_allocZone), F("objc_alloc_init", m_alloc_init), F("objc_opt_new", m_new), F("objc_opt_class", m_opt_class), F("objc_opt_self", m_identico), F("objc_opt_isKindOfClass", m_opt_isKind), F("objc_opt_respondsToSelector", m_opt_responds),
    F("objc_getProperty", m_getProperty), F("objc_setProperty", m_setProperty), F("objc_setProperty_atomic", m_setP_atomic), F("objc_setProperty_nonatomic", m_setP_nonatomic), F("objc_setProperty_atomic_copy", m_setP_atomic_copy), F("objc_setProperty_nonatomic_copy", m_setP_nonatomic_copy), F("objc_copyStruct", m_copyStruct),
    F("objc_setAssociatedObject", m_setAssociated), F("objc_getAssociatedObject", m_getAssociated), F("objc_getClass", m_getClass), F("objc_lookUpClass", m_getClass), F("sel_registerName", m_sel), F("sel_getUid", m_sel), F("sel_isEqual", m_sel_isEqual),
    F("class_addMethod", m_addMethod), F("class_replaceMethod", m_replaceMethod), F("method_exchangeImplementations", m_exchange), F("method_setImplementation", m_setImp), F("_objc_empty_cache", CFVero), F("_objc_empty_vtable", CFVero),
    F("objc_exception_throw", objc_exception_throw), F("objc_begin_catch", m_begin_catch), F("objc_end_catch", m_end_catch), F("objc_exception_rethrow", m_rethrow), F("objc_terminate", m_terminate), F("__objc_personality_v0", m_personalita), F("OBJC_EHTYPE_id", &cocoa_eh_id), F("objc_ehtype_vtable", m_ehvt), F("_Unwind_Resume", _Unwind_Resume),
    F("objc_assign_strongCast", m_assign), F("objc_assign_global", m_assign), F("objc_assign_weak", m_assign), F("objc_assign_ivar", m_assign_ivar), F("objc_read_weak", m_read_weak), F("objc_memmove_collectable", memmove), F("objc_collect", m_ignora), F("objc_startCollectorThread", m_ignora), F("objc_collectingEnabled", m_ignora_zero),
    F("_Block_copy", m_Block_copy), F("_Block_release", m_Block_release), F("_Block_object_assign", m_Block_assign), F("_Block_object_dispose", m_Block_dispose),
    F("dispatch_async", m_async), F("dispatch_async_f", m_async_f), F("dispatch_sync", m_sync), F("dispatch_sync_f", m_sync_f), F("dispatch_barrier_async", m_async), F("dispatch_barrier_sync", m_sync), F("dispatch_after", m_after), F("dispatch_once", m_once), F("dispatch_once_f", m_once_f), F("dispatch_apply", m_apply),
    F("dispatch_queue_create", m_queue_create), F("dispatch_queue_create_with_target", m_queue_create), F("dispatch_get_global_queue", m_global), F("dispatch_get_main_queue", m_mainq), F("_dispatch_main_q", &cocoa_main_q), F("_dispatch_queue_attr_concurrent", &globale), F("dispatch_queue_attr_make_with_qos_class", m_identico), F("dispatch_set_target_queue", m_ignora),
    F("dispatch_release", m_ignora), F("dispatch_retain", m_ignora), F("dispatch_semaphore_create", m_sem_create), F("dispatch_semaphore_signal", m_sem_signal), F("dispatch_semaphore_wait", m_sem_wait),
    F("dispatch_group_create", m_group_create), F("dispatch_group_enter", m_group_enter), F("dispatch_group_leave", gruppo_esci), F("dispatch_group_async", m_group_async), F("dispatch_group_wait", m_group_wait), F("dispatch_group_notify", m_group_notify),
    F("CFRetain", cf_retain), F("CFRelease", cf_release), F("CFAutorelease", cf_autorelease), F("CFBridgingRelease", cf_autorelease), F("CFBridgingRetain", cf_retain), F("CFMakeCollectable", m_identico), F("CFEqual", cf_equal), F("CFHash", cf_hash), F("CFGetTypeID", cf_tipo_di), F("CFCopyDescription", cf_str_copy),
    F("CFStringCreateWithCString", cf_str_c), F("CFStringCreateWithBytes", cf_str_bytes), F("CFStringCreateWithCharacters", cf_str_chars), F("CFStringGetLength", cf_str_len), F("CFStringGetCStringPtr", cf_str_cptr), F("CFStringGetCString", cf_str_getc), F("CFStringGetCharacters", cf_str_getchars), F("CFStringGetCharacterAtIndex", cf_str_at), F("CFStringGetMaximumSizeForEncoding", cf_str_max), F("CFStringCompare", cf_str_cmp), F("CFStringCreateCopy", cf_str_copy), F("CFStringCreateMutableCopy", cf_str_mut), F("CFStringCreateMutable", cf_str_mut0), F("CFStringAppend", cf_str_app), F("CFStringCreateWithSubstring", cf_str_sub), F("CFStringCreateWithFormat", cf_str_fmt),
    F("CFArrayGetCount", cf_arr_n), F("CFArrayGetValueAtIndex", cf_arr_at), F("CFArrayCreate", cf_arr_new), F("CFArrayCreateMutable", cf_arr_mut), F("CFArrayCreateMutableCopy", cf_arr_mutc), F("CFArrayCreateCopy", cf_str_copy), F("CFArrayAppendValue", cf_arr_app),
    F("kCFTypeDictionaryKeyCallBacks", cf_cb_chiavi), F("kCFTypeDictionaryValueCallBacks", cf_cb_valori), F("kCFCopyStringDictionaryKeyCallBacks", cf_cb_copia), F("CFDictionaryContainsKey", cf_dict_ha), F("CFDictionaryRemoveAllValues", cf_dict_vuota), F("CFDictionaryReplaceValue", cf_dict_cambia), F("CFDictionaryCreateCopy", cf_dict_copia), F("CFDictionaryCreateMutableCopy", cf_dict_copia_m), F("CFDictionaryGetKeysAndValues", cf_dict_tutti), F("CFDictionaryApplyFunction", cf_dict_ogni), F("CFDictionaryGetValue", cf_dict_get), F("CFDictionaryGetValueIfPresent", cf_dict_getif), F("CFDictionaryGetCount", cf_dict_n), F("CFDictionaryCreate", cf_dict_new), F("CFDictionaryCreateMutable", cf_dict_mut), F("CFDictionarySetValue", cf_dict_set), F("CFDictionaryAddValue", cf_dict_set), F("CFDictionaryRemoveValue", cf_dict_rem),
    F("CFDataGetLength", cf_data_n), F("CFDataGetBytePtr", cf_data_p), F("CFDataCreate", cf_data_new), F("CFNumberGetValue", cf_num_get), F("CFNumberCreate", cf_num_new), F("CFBooleanGetValue", cf_bool),
    F("CFStringGetTypeID", cf_t_str), F("CFArrayGetTypeID", cf_t_arr), F("CFDictionaryGetTypeID", cf_t_dict), F("CFDataGetTypeID", cf_t_data), F("CFNumberGetTypeID", cf_t_num), F("CFURLGetTypeID", cf_t_url), F("CFDateGetTypeID", cf_t_date), F("CFBundleGetTypeID", cf_t_bundle), F("CFSetGetTypeID", cf_t_set),
    F("CFBundleGetMainBundle", cf_bundle_main), F("CFBundleGetIdentifier", cf_bundle_id), F("CFBundleGetValueForInfoDictionaryKey", cf_bundle_info), F("CFBundleCopyBundleURL", cf_bundle_url), F("CFBundleCopyResourceURL", cf_bundle_res), F("CFBundleCopyLocalizedString", cf_bundle_loc),
    F("CFURLCopyFileSystemPath", cf_url_path), F("CFURLCopyPath", cf_url_path), F("CFURLGetFileSystemRepresentation", cf_url_rep), F("CFURLCreateWithString", cf_url_new), F("CFURLCreateWithFileSystemPath", cf_url_file),
    F("CFPreferencesCopyAppValue", cf_pref_get), F("CFPreferencesSetAppValue", cf_pref_set), F("CFPreferencesAppSynchronize", cf_pref_sync), F("CFAbsoluteTimeGetCurrent", cf_ora), F("CFUUIDCreate", cf_uuid), F("CFUUIDCreateString", cf_uuid_str),
    F("CFRunLoopRun", cf_loop_run), F("CFRunLoopGetCurrent", cf_loop_cur), F("CFRunLoopGetMain", cf_loop_main), F("CFLog", cf_log), F("CFShow", m_ignora),
    F("CGRectEqualToRect", cg_rect_eq), F("CGRectInset", cg_inset), F("CGRectOffset", cg_offset), F("CGRectContainsPoint", cg_contains), F("CGRectGetWidth", cg_w), F("CGRectGetHeight", cg_h), F("CGRectGetMinX", cg_x0), F("CGRectGetMaxX", cg_x1), F("CGRectGetMidX", cg_xm), F("CGRectGetMinY", cg_y0), F("CGRectGetMaxY", cg_y1), F("CGRectGetMidY", cg_ym), F("CGRectIntegral", cg_integral), F("CGRectUnion", cg_union), F("CGRectIntersection", cg_inter), F("CGRectIsEmpty", cg_empty),
    F("NSApplicationMain", m_NSApplicationMain), F("NSZeroPoint", &zeri), F("NSZeroSize", &zeri), F("NSZeroRect", &zeri), F("CGPointZero", &zeri), F("CGSizeZero", &zeri), F("NSBeep", m_beep), F("object_getClass", m_object_getClass),
    { 0, 0 }
};
static void *cf_costanti[8];

void *cocoa_trova(const char *n) {
    if (!strncmp(n, "OBJC_CLASS_$_", 13)) { Class c = objc_lookUpClass(n + 13); return c ? c : finta(n + 13); }
    if (!strncmp(n, "OBJC_METACLASS_$_", 17)) { Class c = objc_lookUpClass(n + 17); return object_getClass((id)(c ? c : finta(n + 17))); }
    if (!strncmp(n, "OBJC_EHTYPE_$_", 14)) { struct eh_tipo *t = calloc(1, sizeof *t); t->name = strdup(n + 14); t->c = objc_lookUpClass(n + 14); return t; }
    if (!strcmp(n, "_NSConcreteStackBlock")) return b_pila;
    if (!strcmp(n, "_NSConcreteGlobalBlock")) return b_globale;
    if (!strcmp(n, "_NSConcreteMallocBlock")) return b_memoria;
    if (!strcmp(n, "__CFConstantStringClassReference")) return objc_getClass("NSConstantString");
    // @YES e @NO dei compilatori recenti puntano all'oggetto stesso, non alla variabile che lo contiene.
    if (!strcmp(n, "__kCFBooleanTrue")) return [NSNumber numberWithBool:YES];
    if (!strcmp(n, "__NSArray0__struct")) { static id v; if (!v) v = [[NSArray alloc] init]; return v; }
    if (!strcmp(n, "__NSDictionary0__struct")) { static id v; if (!v) v = [[NSDictionary alloc] init]; return v; }
    if (!strcmp(n, "__kCFBooleanFalse")) return [NSNumber numberWithBool:NO];
    if (!strcmp(n, "kCFBooleanTrue")) return &cf_costanti[0];
    if (!strcmp(n, "kCFBooleanFalse")) return &cf_costanti[1];
    if (!strcmp(n, "kCFPreferencesCurrentApplication")) return &cf_costanti[2];
    if (!strcmp(n, "__NSArray0__")) return &cf_costanti[3];
    if (!strcmp(n, "__NSDictionary0__")) return &cf_costanti[4];
    if (!strcmp(n, "CGRectZero")) { static NSRect z; return &z; }
    for (int i = 0; nomi[i].n; i++) if (!strcmp(nomi[i].n, n)) return nomi[i].p;
    void *p = dlsym(RTLD_DEFAULT, n); extern void *altri_trova(const char *); return p ? p : altri_trova(n);
}

// Il valore di una costante sconosciuta: il suo stesso nome.
void *cocoa_nome(const char *n) {
    // kCFBundleVersionKey vale "CFBundleVersion", e cosi' le altre.
    if (!strncmp(n, "kCFBundle", 9) && strlen(n) > 12 && !strcmp(n + strlen(n) - 3, "Key")) return [[NSString alloc] initWithBytes:n + 1 length:strlen(n) - 4 encoding:NSUTF8StringEncoding];
    if (!strcmp(n, "kCFRunLoopDefaultMode")) return [NSDefaultRunLoopMode retain];
    if (!strcmp(n, "kCFRunLoopCommonModes")) return [NSRunLoopCommonModes retain];
    if (!strncmp(n, "NSImageName", 11)) return [[NSString alloc] initWithFormat:@"NS%s", n + 11];
    static const struct { const char *k, *v; } UTI[] = { { "Text", "public.text" }, { "PlainText", "public.plain-text" }, { "HTML", "public.html" }, { "PNG", "public.png" }, { "JPEG", "public.jpeg" }, { "TIFF", "public.tiff" }, { "GIF", "com.compuserve.gif" }, { "BMP", "com.microsoft.bmp" }, { "PDF", "com.adobe.pdf" }, { "RTF", "public.rtf" },
        { "Image", "public.image" }, { "Data", "public.data" }, { "Item", "public.item" }, { "Content", "public.content" }, { "Folder", "public.folder" }, { "URL", "public.url" }, { "FileURL", "public.file-url" }, { "Application", "com.apple.application" }, { "ApplicationBundle", "com.apple.application-bundle" }, { "Bundle", "com.apple.bundle" }, { "VCard", "public.vcard" }, { 0 } };
    if (!strncmp(n, "kUTType", 7)) for (int i = 0; UTI[i].k; i++) if (!strcmp(UTI[i].k, n + 7)) return [[NSString alloc] initWithUTF8String:UTI[i].v];
    return [[NSString alloc] initWithUTF8String:n];
}

// Il sistema da' il fuso orario nella forma POSIX ("<+0100>-1:00<+0200>-2:00,M3.5.0/2,..."): GNUstep vuole un nome.
static void fuso(void) {
    const char *z = getenv("TZ"), *p; int h = 0, m = 0; char s = 0, b[32];
    if (!z || *z != '<' || !(p = strchr(z, '>')) || sscanf(p + 1, "%c%d:%d", &s, &h, &m) < 2) return;
    if (s != '-' && s != '+') { sscanf(p + 1, "%d:%d", &h, &m); s = '+'; }
    int est = (s == '-' ? 1 : -1) * (h * 60 + m); const char *n = 0;   // minuti a est di Greenwich
    if (strstr(z, "M3.5.0")) n = est == 0 ? "Europe/London" : est == 60 ? "Europe/Rome" : est == 120 ? "Europe/Athens" : 0;
    else if (strstr(z, "M3.2.0")) n = est == -300 ? "America/New_York" : est == -360 ? "America/Chicago" : est == -420 ? "America/Denver" : est == -480 ? "America/Los_Angeles" : 0;
    if (!n) { snprintf(b, sizeof b, "GMT%c%02d%02d", est < 0 ? '-' : '+', abs(est) / 60, abs(est) % 60); n = b; }
    setenv("GNUSTEP_TZ", n, 1);
}

// Con OSU_MAC_DIAGNOSI, "kill -USR2" scrive dove si trova il programma (per capire i blocchi).
#include <execinfo.h>
#include <signal.h>
static void dove(int s) { void *p[64]; int e = errno; backtrace_symbols_fd(p, backtrace(p, 64), 2); errno = e; }

// Con OSU_MAC_DIAGNOSI, a una caduta scrive i registri e gli indirizzi di codice trovati sulla pila
// (serve dove non c'e' un debugger, cioe' dentro Wolmuti OS).
#include <ucontext.h>
static void caduta(int s, siginfo_t *i, void *u) {
    greg_t *g = ((ucontext_t *)u)->uc_mcontext.gregs; char b[256]; Dl_info d;
    int n = snprintf(b, sizeof b, "osu-mac: caduta %d a %p, rip %p rdi %p rsi %p rdx %p\n", s, i->si_addr, (void *)g[REG_RIP], (void *)g[REG_RDI], (void *)g[REG_RSI], (void *)g[REG_RDX]); write(2, b, n);
    uintptr_t *p = (uintptr_t *)g[REG_RSP];
    n = snprintf(b, sizeof b, "  ultimo messaggio: %s a %p\n", ultimo_s ? sel_getName(ultimo_s) : "?", ultimo_o); write(2, b, n);
    // Gli indirizzi dentro il programma Mac e le sue librerie trovati sulla pila: chi ha chiamato.
    int (*quante)(void) = dlsym(RTLD_DEFAULT, "immagini"); void *(*testa)(unsigned) = dlsym(RTLD_DEFAULT, "immagine_testa"); const char *(*nome)(unsigned) = dlsym(RTLD_DEFAULT, "immagine_nome");
    if (quante && testa && nome) for (int k = 0, t = 0; k < 1500 && t < 16; k++) {
        uintptr_t v = p[k]; if (v < 0x10000) continue;
        int meglio = -1; uintptr_t mb = 0; for (int q = quante() - 1; q >= 0; q--) { uintptr_t a = (uintptr_t)testa(q); if (v > a && a > mb) { mb = a; meglio = q; } }
        if (meglio >= 0 && v - mb < 0x1000000) { const char *f = nome(meglio), *e = f ? strrchr(f, '/') : 0; n = snprintf(b, sizeof b, "  [%d] %s+0x%lx\n", k, e ? e + 1 : "?", (unsigned long)(v - mb)); write(2, b, n); t++; }
    }
    { void *q[48]; int m = backtrace(q, 48); for (int k = 0; k < m; k++) { if (dladdr(q[k], &d) && d.dli_fname) { const char *f = strrchr(d.dli_fname, '/'); n = snprintf(b, sizeof b, "  #%d %s+0x%lx %s\n", k, f ? f + 1 : d.dli_fname, (unsigned long)((uintptr_t)q[k] - (uintptr_t)d.dli_fbase), d.dli_sname ? d.dli_sname : ""); } else n = snprintf(b, sizeof b, "  #%d %p\n", k, q[k]); write(2, b, n); } }
    signal(s, SIG_DFL); raise(s);
}

int cocoa_avvia(int argc, char **argv, char **envp, const char *exe) {
    extern char **environ; fuso();
    parla = getenv("OSU_MAC_DIAGNOSI") != 0;
    if (parla) signal(SIGUSR2, dove);
    if (parla) { static char pila[65536]; stack_t ss = { pila, 0, sizeof pila }; sigaltstack(&ss, 0); struct sigaction sa = { 0 }; sa.sa_sigaction = caduta; sa.sa_flags = SA_SIGINFO | SA_ONSTACK; sigaction(SIGSEGV, &sa, 0); sigaction(SIGBUS, &sa, 0); }
    if (getenv("OSU_MAC_CENSO")) censo = calloc(65536, sizeof *censo);
    // "osu-mac Programma.app documento": GNUstep vuole sapere che e' un documento da aprire.
    char *av[argc + 2]; int ac = 0; for (int i = 0; i < argc; i++) { if (i == 1 && argv[1][0] != '-' && !access(argv[1], R_OK)) av[ac++] = "-GSFilePath"; av[ac++] = argv[i]; } av[ac] = 0;
    [NSProcessInfo initializeWithArguments:av count:ac environment:environ];
    NSAutoreleasePool *pool = [NSAutoreleasePool new];
    if (getenv("OSU_GNUSTEP_DEBUG")) for (id n in [[NSString stringWithUTF8String:getenv("OSU_GNUSTEP_DEBUG")] componentsSeparatedByString:@","]) [[[NSProcessInfo processInfo] debugSet] addObject:n];
    sel_costruisci = sel_registerTypedName(".cxx_construct", "@16@0:8"); sel_distruggi = sel_registerTypedName(".cxx_destruct", "v16@0:8");
    sel_firma = @selector(methodSignatureForSelector:); sel_inoltra = @selector(forwardInvocation:);
    b_pila = objc_allocateClassPair([OSUBlocco class], "__NSStackBlock__", 0); objc_registerClassPair(b_pila);
    b_globale = objc_allocateClassPair([OSUBlocco class], "__NSGlobalBlock__", 0); objc_registerClassPair(b_globale);
    b_memoria = objc_allocateClassPair([OSUBlocco class], "__NSMallocBlock__", 0); objc_registerClassPair(b_memoria);
    { extern void cocoa_aggiunte(void), cocoa_menu(void), cocoa_disposizione(void), cocoa_tabelle(void), cocoa_nib(void); cocoa_aggiunte(); rimpiazza(object_getClass([NSAnimationContext class]), @selector(runAnimationGroup:completionHandler:), (IMP)gruppo_animato, "v@:@@"); { Class m_ = object_getClass([NSGraphicsContext class]); foglio_vero = (void *)class_getMethodImplementation(m_, @selector(setCurrentContext:)); rimpiazza(m_, @selector(setCurrentContext:), (IMP)foglio, "v@:@"); } cocoa_nib(); cocoa_menu(); { extern void altri_prepara(void); altri_prepara(); } cocoa_disposizione(); cocoa_tabelle(); }
    cocoa_main_q.isa = globale.isa = [OSUCoda class];
    dealloc_vero = (void *)class_replaceMethod([NSObject class], @selector(dealloc), (IMP)fine_oggetto, "v16@0:8");
    cf_costanti[3] = [[NSArray alloc] init]; cf_costanti[4] = [[NSDictionary alloc] init];
    cf_costanti[0] = [[NSNumber numberWithBool:YES] retain]; cf_costanti[1] = [[NSNumber numberWithBool:NO] retain];
    NSString *e = [NSString stringWithUTF8String:exe]; NSRange r = [e rangeOfString:@"/Contents/MacOS/" options:NSBackwardsSearch];
    GSUnknownSelector = sconosciuto; class_replaceMethod([NSObject class], @selector(doesNotRecognizeSelector:), (IMP)non_riconosce, "v24@0:8:16");
    GSUnknownArchivedClass = sconosciuta;
    nib_vero = (void *)class_replaceMethod(object_getClass([NSBundle class]), @selector(loadNibFile:externalNameTable:withZone:), (IMP)nib_carica, "c40@0:8@16@24^v32");
    bundle_load_vero = (void *)class_replaceMethod([NSBundle class], @selector(load), (IMP)bundle_load, "c16@0:8");
    bundle_init_vero = (void *)class_replaceMethod([NSBundle class], @selector(initWithPath:), (IMP)bundle_init, "@24@0:8@16");
    cartella_app = [(r.length ? [e substringToIndex:r.location] : [e stringByDeletingLastPathComponent]) retain];
    class_replaceMethod(object_getClass([NSBundle class]), @selector(mainBundle), (IMP)principale, "@16@0:8");
    // Le lingue del programma: "it.lproj" o "Italian.lproj", poi l'inglese e la cartella comune "Base".
    NSUserDefaults *u = [NSUserDefaults standardUserDefaults]; const char *l = getenv("LANGUAGE");
    NSArray *lingue = l && !strncmp(l, "it", 2) ? [NSArray arrayWithObjects:@"it", @"Italian", @"en", @"English", @"Base", nil] : l && !strncmp(l, "fr", 2) ? [NSArray arrayWithObjects:@"fr", @"French", @"en", @"English", @"Base", nil]
        : l && !strncmp(l, "pt", 2) ? [NSArray arrayWithObjects:@"pt-PT", @"pt_PT", @"pt", @"Portuguese", @"en", @"English", @"Base", nil] : l && !strncmp(l, "es", 2) ? [NSArray arrayWithObjects:@"es", @"Spanish", @"en", @"English", @"Base", nil]
        : [NSArray arrayWithObjects:@"en", @"English", @"Base", nil];
    NSMutableDictionary *arg = [[[u volatileDomainForName:NSArgumentDomain] mutableCopy] autorelease]; if (!arg) arg = [NSMutableDictionary dictionary];
    [arg setObject:lingue forKey:@"NSLanguages"]; [arg setObject:lingue forKey:@"AppleLanguages"];
    [u removeVolatileDomainForName:NSArgumentDomain]; [u setVolatileDomain:arg forName:NSArgumentDomain];
    // Disegno con cairo, menu dentro la finestra come negli altri programmi, niente icona sulla scrivania.
    [[NSUserDefaults standardUserDefaults] registerDefaults:[NSDictionary dictionaryWithObjectsAndKeys:@"YES", @"moveToApplicationsFolderAlertSuppress", @"libgnustep-cairo", @"GSBackend", @"NSWindows95InterfaceStyle", @"NSMenuInterfaceStyle",
        @"YES", @"GSSuppressAppIcon", @"NO", @"SUEnableAutomaticChecks", @"YES", @"SUHasLaunchedBefore",   // Sparkle non puo' aggiornare niente qui
         @"YES", @"GSDisableSpellCheckerServer", // non c'e' un correttore: cercarlo ferma il programma fino a 30 secondi
         @"Control_L", @"GSFirstCommandKey", @"Control_R", @"GSSecondCommandKey", @"Super_L", @"GSFirstControlKey", @"Super_R", @"GSSecondControlKey",
        @"Alt_L", @"GSFirstAlternateKey", @"NoSymbol", @"GSSecondAlternateKey",
        @"Ctrl+", @"GSCommandKeyString", @"Super+", @"GSControlKeyString", @"Alt+", @"GSAlternateKeyString", l && !strncmp(l, "en", 2) ? @"Shift+" : @"Maiusc+", @"GSShiftKeyString", nil]];   // Ctrl fa da Comando, come negli altri programmi qui
    if (!getenv("OSU_MAC_PROVA")) { extern void cocoa_tema(void), cocoa_pdf(void); cocoa_tema(); cocoa_pdf(); }
    // Il disegno si prepara subito: c'e' chi chiede i caratteri prima di creare l'applicazione (Lazarus).
    if (!getenv("OSU_MAC_PROVA") && getenv("DISPLAY")) { extern BOOL initialize_gnustep_backend(void); initialize_gnustep_backend(); }
    osserva_prepara();
    { extern void cocoa_tipi(void); cocoa_tipi(); extern void cocoa_salva(void); cocoa_salva(); }
    [pool release];
    [NSAutoreleasePool new];   // sul Mac gli oggetti senza riserva si perdono in silenzio
    return 0;
}

id cocoa_associato(id o, const void *k) { return m_getAssociated(o, k); }
void cocoa_associa(id o, const void *k, id v) { m_setAssociated(o, k, v, 1); }
