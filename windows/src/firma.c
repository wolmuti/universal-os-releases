// Firma digitale dei programmi (WinVerifyTrust): impronta del file, firma, catena fino a un'autorita' conosciuta e
// data certificata. Le revoche non si controllano (servirebbe Internet) e le firme a curve ellittiche non si leggono.
#include "osu.h"
#include <wintrust.h>
#include <softpub.h>
#include <bcrypt.h>
#include "radici.h"
typedef struct { const u8 *p, *v, *e; int t; } El; // elemento DER: inizio, contenuto, fine, tipo

static int der(const u8 **p, const u8 *e, El *x) {
    const u8 *q = *p; if (e - q < 2) return 0; x->p = q; x->t = *q++; size_t l = *q++;
    if (l & 128) { int n = l & 127; if (!n || n > 4 || e - q < n) return 0; for (l = 0; n--;) l = l << 8 | *q++; }
    if ((size_t)(e - q) < l) return 0; x->v = q; x->e = q + l; *p = x->e; return 1;
}
static int next(const u8 **p, const u8 *e, int t, El *x) { return der(p, e, x) && x->t == t; }
static int same(const u8 *a, const u8 *ae, const u8 *b, const u8 *be) { return ae - a == be - b && !memcmp(a, b, ae - a); }
#define OID(x, s) ((x).t == 6 && (x).e - (x).v == sizeof(s) - 1 && !memcmp((x).v, s, sizeof(s) - 1))
#define PKCS7 "\x2A\x86\x48\x86\xF7\x0D\x01\x07\x02"
static int alg(const u8 *p, const u8 *e) { // SEQUENCE { oid ... }: 2 sha1, 3 sha256, 4 sha384, 5 sha512
    El s, o; if (!next(&p, e, 0x30, &s)) return 0; p = s.v; if (!next(&p, s.e, 6, &o)) return 0;
    if (OID(o, "\x2B\x0E\x03\x02\x1A") || OID(o, "\x2A\x86\x48\x86\xF7\x0D\x01\x01\x05")) return 2;
    if (o.e - o.v == 9 && !memcmp(o.v, "\x60\x86\x48\x01\x65\x03\x04\x02", 8) && o.v[8] < 4) return 2 + o.v[8];
    if (o.e - o.v == 9 && !memcmp(o.v, "\x2A\x86\x48\x86\xF7\x0D\x01\x01", 8) && o.v[8] > 10 && o.v[8] < 14) return o.v[8] - 8;
    return 0;
}
static const u8 lens[] = { 0, 16, 20, 32, 48, 64 };
static void hash(int k, const u8 *a, size_t n, const u8 *b, size_t m, u8 *out) {
    BCRYPT_HASH_HANDLE h; BCryptCreateHash((void *)(ULONG_PTR)k, &h, 0, 0, 0, 0, 0);
    if (n) BCryptHashData(h, (u8 *)a, n, 0); if (m) BCryptHashData(h, (u8 *)b, m, 0); BCryptFinishHash(h, out, lens[k], 0); BCryptDestroyHash(h);
}

// ---------------- RSA ----------------
#define NL 256 // fino a 8192 bit
static int big(u32 *r, const u8 *v, const u8 *e, int n) { while (v < e && !*v) v++; if (e - v > n * 4) return 0; memset(r, 0, n * 4); for (int i = 0; e > v; i++) r[i / 4] |= (u32)*--e << i % 4 * 8; return 1; }
static int geq(const u32 *a, const u32 *b, int n) { while (n--) if (a[n] != b[n]) return a[n] > b[n]; return 1; }
static void sub_(u32 *a, const u32 *b, int n) { u64 c = 0; for (int i = 0; i < n; i++) { c = (u64)a[i] - b[i] - c; a[i] = (u32)c; c = c >> 63; } }
static void mont(u32 *r, const u32 *a, const u32 *b, const u32 *m, u32 k, int n) {
    u32 t[NL + 2]; memset(t, 0, (n + 2) * 4);
    for (int i = 0; i < n; i++) {
        u64 c = 0; for (int j = 0; j < n; j++) { c += (u64)a[j] * b[i] + t[j]; t[j] = (u32)c; c >>= 32; } c += t[n]; t[n] = (u32)c; t[n + 1] = (u32)(c >> 32);
        u32 q = t[0] * k; c = ((u64)q * m[0] + t[0]) >> 32; for (int j = 1; j < n; j++) { c += (u64)q * m[j] + t[j]; t[j - 1] = (u32)c; c >>= 32; }
        c += t[n]; t[n - 1] = (u32)c; t[n] = t[n + 1] + (u32)(c >> 32);
    }
    if (t[n] || geq(t, m, n)) sub_(t, m, n); memcpy(r, t, n * 4);
}
static int rsa_ok(El *spki, int k, const u8 *h, const u8 *s, const u8 *se) { // firma PKCS#1 v1.5
    const u8 *p = spki->v; El a, o, b, q, nn, ex; if (!next(&p, spki->e, 0x30, &a) || !next(&p, spki->e, 3, &b)) return 0;
    p = a.v; if (!next(&p, a.e, 6, &o) || !OID(o, "\x2A\x86\x48\x86\xF7\x0D\x01\x01\x01") || b.e - b.v < 2 || *b.v) return 0;
    p = b.v + 1; if (!next(&p, b.e, 0x30, &q)) return 0; p = q.v; if (!next(&p, q.e, 2, &nn) || !next(&p, q.e, 2, &ex)) return 0;
    while (nn.v < nn.e && !*nn.v) nn.v++; int z = (int)(nn.e - nn.v), n = (z + 3) / 4; if (z < 128 || n > NL || !(nn.e[-1] & 1) || ex.e - ex.v > 4 || se - s != z) return 0;
    u32 m[NL], x[NL], r[NL], one[NL], e = 0; for (const u8 *w = ex.v; w < ex.e; w++) e = e << 8 | *w; if (e < 3) return 0;
    if (!big(m, nn.v, nn.e, n) || !big(x, s, se, n) || geq(x, m, n)) return 0;
    u32 inv = 1; for (int i = 0; i < 5; i++) inv *= 2 - m[0] * inv; inv = -inv;
    memset(one, 0, n * 4); one[0] = 1; memcpy(r, x, n * 4); // x*R modulo m, un bit alla volta
    for (int i = 0; i < n * 32; i++) { u32 c = r[n - 1] >> 31; for (int j = n; --j;) r[j] = r[j] << 1 | r[j - 1] >> 31; r[0] <<= 1; if (c || geq(r, m, n)) sub_(r, m, n); }
    memcpy(x, r, n * 4); int t = 31; while (!(e >> t)) t--; while (t--) { mont(r, r, r, m, inv, n); if (e >> t & 1) mont(r, r, x, m, inv, n); } mont(r, r, one, m, inv, n);
    static const char *const di[] = { 0, 0, "\x30\x21\x30\x09\x06\x05\x2B\x0E\x03\x02\x1A\x05\x00\x04\x14", "\x30\x31\x30\x0D\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x01\x05\x00\x04\x20",
        "\x30\x41\x30\x0D\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x02\x05\x00\x04\x30", "\x30\x51\x30\x0D\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x03\x05\x00\x04\x40" };
    u8 w[NL * 4], g[NL * 4]; int hl = lens[k], dl = k == 2 ? 15 : 19; for (int i = 0; i < z; i++) g[z - 1 - i] = (u8)(r[i / 4] >> i % 4 * 8);
    memset(w, 0xFF, z); w[0] = 0; w[1] = 1; w[z - hl - dl - 1] = 0; memcpy(w + z - hl - dl, di[k], dl); memcpy(w + z - hl, h, hl); return !memcmp(w, g, z);
}

// ---------------- certificati ----------------
typedef struct { El all, tbs, serial, issuer, subj, spki, sig; u64 da, a; int k, ca, code, stamp, eku; } Cert;
static u64 when(const El *x) { // AAAAMMGGhhmmss
    const u8 *v = x->v; int n = (int)(x->e - v); u64 r = 0; if (n < 13) return 0; if (x->t == 0x17) { r = (v[0] - '0') * 10 + v[1] - '0' < 50 ? 20 : 19; n = 12; } else if (x->t == 0x18 && n >= 15) n = 14; else return 0;
    for (int i = 0; i < n; i++) { if (v[i] < '0' || v[i] > '9') return 0; r = r * 10 + v[i] - '0'; } return r;
}
static int cert(const u8 *p, const u8 *e, Cert *c) {
    memset(c, 0, sizeof *c); El x, y, z; if (!next(&p, e, 0x30, &c->all)) return 0; p = c->all.v; const u8 *q; e = c->all.e;
    if (!next(&p, e, 0x30, &c->tbs)) return 0; c->k = alg(p, e); if (!der(&p, e, &x) || !next(&p, e, 3, &c->sig) || c->sig.e == c->sig.v) return 0; c->sig.v++;
    p = c->tbs.v; e = c->tbs.e; if (!der(&p, e, &x)) return 0; if (x.t == 0xA0 && !der(&p, e, &x)) return 0; c->serial = x;
    if (!next(&p, e, 0x30, &x) || !next(&p, e, 0x30, &c->issuer) || !next(&p, e, 0x30, &x)) return 0;
    q = x.v; if (!der(&q, x.e, &y) || !der(&q, x.e, &z)) return 0; c->da = when(&y); c->a = when(&z);
    if (!next(&p, e, 0x30, &c->subj) || !next(&p, e, 0x30, &c->spki)) return 0;
    while (der(&p, e, &x)) if (x.t == 0xA3) {
        q = x.v; if (!next(&q, x.e, 0x30, &x)) return 0; const u8 *l = x.v; El s;
        while (next(&l, x.e, 0x30, &s)) {
            const u8 *i = s.v; El o, v; if (!next(&i, s.e, 6, &o)) return 0; do if (!der(&i, s.e, &v)) return 0; while (v.t == 1); if (v.t != 4) return 0; i = v.v;
            if (OID(o, "\x55\x1D\x13")) { if (next(&i, v.e, 0x30, &y)) { const u8 *b = y.v; if (next(&b, y.e, 1, &z) && z.e > z.v && *z.v) c->ca = 1; } }
            else if (OID(o, "\x55\x1D\x25")) { c->eku = 1; if (next(&i, v.e, 0x30, &y)) { const u8 *b = y.v; while (der(&b, y.e, &z)) { if (OID(z, "\x2B\x06\x01\x05\x05\x07\x03\x03")) c->code = 1; if (OID(z, "\x2B\x06\x01\x05\x05\x07\x03\x08")) c->stamp = 1; if (OID(z, "\x55\x1D\x25\x00")) c->code = c->stamp = 1; } } }
        }
        break;
    }
    return 1;
}
static int cert_ok(const Cert *c, El *spki) { u8 h[64]; if (!c->k) return 0; hash(c->k, c->tbs.p, c->tbs.e - c->tbs.p, 0, 0, h); return rsa_ok(spki, c->k, h, c->sig.v, c->sig.e); }
static struct { const u8 *p; size_t n; } g_cat[8]; static int g_ncat; static Lock g_catl;   // i certificati della catena di chi firma, per WTHelper...
static LONG chain(Cert c, const El *bag, u64 t, int stamp) {
    if (stamp ? !c.stamp : c.eku && !c.code) return CERT_E_WRONG_USAGE;
    for (int d = 0; d < 8; d++) {
        if (!stamp) { g_cat[d].p = c.all.p; g_cat[d].n = c.all.e - c.all.p; g_ncat = d + 1; }
        if (t < c.da || t > c.a) return CERT_E_EXPIRED; if (d && !c.ca) return TRUST_E_BASIC_CONSTRAINTS;
        for (int i = 0; i < LEN(radici); i++) {
            const u8 *p = (const u8 *)radici[i].d, *e = p + radici[i].n; El s, k; if (!next(&p, e, 0x30, &s) || !next(&p, e, 0x30, &k)) continue;
            if (same(s.p, s.e, c.subj.p, c.subj.e) && same(k.p, k.e, c.spki.p, c.spki.e)) return 0;
            if (same(s.p, s.e, c.issuer.p, c.issuer.e) && cert_ok(&c, &k)) return 0;
        }
        const u8 *p = bag->v; El x; int found = 0; Cert n;
        while (!found && der(&p, bag->e, &x)) if (x.t == 0x30 && cert(x.p, x.e, &n) && same(n.subj.p, n.subj.e, c.issuer.p, c.issuer.e) && !same(n.all.p, n.all.e, c.all.p, c.all.e) && cert_ok(&c, &n.spki)) found = 1;
        if (!found) return CERT_E_UNTRUSTEDROOT; c = n;
    }
    return CERT_E_CHAINING;
}

// ---------------- PKCS #7 ----------------
typedef struct { El ctype, body, bag, si; } P7; // tipo e contenuto firmato, certificati, chi firma
static int p7(const u8 *p, const u8 *e, P7 *r) {
    El x, o; memset(r, 0, sizeof *r); if (!next(&p, e, 0x30, &x)) return 0; p = x.v; e = x.e; if (!next(&p, e, 6, &o) || !OID(o, PKCS7) || !next(&p, e, 0xA0, &x)) return 0;
    p = x.v; if (!next(&p, x.e, 0x30, &x)) return 0; p = x.v; e = x.e; if (!next(&p, e, 2, &x) || !next(&p, e, 0x31, &x) || !next(&p, e, 0x30, &x)) return 0;
    const u8 *q = x.v; if (!next(&q, x.e, 6, &r->ctype) || !next(&q, x.e, 0xA0, &o)) return 0; q = o.v; if (!der(&q, o.e, &r->body)) return 0;
    while (der(&p, e, &x)) { if (x.t == 0xA0) r->bag = x; if (x.t == 0x31) { q = x.v; return next(&q, x.e, 0x30, &r->si); } } return 0;
}
static int attr(const El *set, const void *oid, int n, El *v) { // primo valore di un attributo
    const u8 *p = set->v; El s, o, w; while (next(&p, set->e, 0x30, &s)) { const u8 *q = s.v; if (next(&q, s.e, 6, &o) && o.e - o.v == n && !memcmp(o.v, oid, n) && next(&q, s.e, 0x31, &w)) { q = w.v; return der(&q, w.e, v); } } return 0;
}
#define ATTR(s, o, v) attr(s, o, sizeof(o) - 1, v)
// Controlla una voce SignerInfo sui byte firmati; `una` riceve gli attributi non firmati, `val` il valore della firma.
static LONG signer(const El *si, const El *bag, const El *ctype, const u8 *b, const u8 *be, Cert *who, El *aa, El *una, El *val) {
    const u8 *p = si->v, *e = si->e; El x, iss, ser, da; memset(una, 0, sizeof *una); memset(aa, 0, sizeof *aa);
    if (!next(&p, e, 2, &x) || !next(&p, e, 0x30, &x)) return TRUST_E_NO_SIGNER_CERT; const u8 *q = x.v; if (!next(&q, x.e, 0x30, &iss) || !next(&q, x.e, 2, &ser)) return TRUST_E_NO_SIGNER_CERT;
    int k = alg(p, e); if (!k || !der(&p, e, &da)) return TRUST_E_BAD_DIGEST; const u8 *s = p; if (!der(&p, e, &x)) return TRUST_E_BAD_DIGEST; if (x.t == 0xA0) { *aa = x; if (!der(&p, e, &x)) return TRUST_E_BAD_DIGEST; } (void)s;
    if (!next(&p, e, 4, val)) return TRUST_E_BAD_DIGEST; if (der(&p, e, &x) && x.t == 0xA1) *una = x;
    p = bag->v; int found = 0; while (!found && der(&p, bag->e, &x)) if (x.t == 0x30 && cert(x.p, x.e, who) && same(who->serial.v, who->serial.e, ser.v, ser.e) && same(who->issuer.p, who->issuer.e, iss.p, iss.e)) found = 1;
    if (!found) return TRUST_E_NO_SIGNER_CERT;
    u8 h[64]; hash(k, b, be - b, 0, 0, h);
    if (aa->p) {
        El md, ct; if (!ATTR(aa, "\x2A\x86\x48\x86\xF7\x0D\x01\x09\x04", &md) || md.t != 4 || !same(md.v, md.e, h, h + lens[k])) return TRUST_E_BAD_DIGEST;
        if (ctype && (!ATTR(aa, "\x2A\x86\x48\x86\xF7\x0D\x01\x09\x03", &ct) || !same(ct.v, ct.e, ctype->v, ctype->e))) return TRUST_E_BAD_DIGEST;
        hash(k, (const u8 *)"\x31", 1, aa->p + 1, aa->e - aa->p - 1, h);
    }
    return rsa_ok(&who->spki, k, h, val->v, val->e) ? 0 : TRUST_E_CERT_SIGNATURE;
}
static u64 stamped(const El *una, const El *bag, const El *val) { // data certificata, o 0
    El x, aa, un, v; Cert c;
    if (ATTR(una, "\x2B\x06\x01\x04\x01\x82\x37\x03\x03\x01", &x) || ATTR(una, "\x2A\x86\x48\x86\xF7\x0D\x01\x09\x10\x02\x0E", &x)) { // RFC 3161
        P7 z; if (!p7(x.p, x.e, &z) || z.body.t != 4 || !OID(z.ctype, "\x2A\x86\x48\x86\xF7\x0D\x01\x09\x10\x01\x04") || signer(&z.si, &z.bag, &z.ctype, z.body.v, z.body.e, &c, &aa, &un, &v)) return 0;
        const u8 *p = z.body.v; if (!next(&p, z.body.e, 0x30, &x)) return 0; p = x.v; El a, h; u8 b[64]; if (!next(&p, x.e, 2, &a) || !next(&p, x.e, 6, &a) || !next(&p, x.e, 0x30, &a)) return 0;
        const u8 *q = a.v; int k = alg(q, a.e); if (!k || !der(&q, a.e, &h) || !next(&q, a.e, 4, &h)) return 0; hash(k, val->v, val->e - val->v, 0, 0, b); if (!same(h.v, h.e, b, b + lens[k])) return 0;
        if (!next(&p, x.e, 2, &a) || !next(&p, x.e, 0x18, &a)) return 0; u64 t = when(&a); return t && !chain(c, &z.bag, t, 1) ? t : 0;
    }
    if (ATTR(una, "\x2A\x86\x48\x86\xF7\x0D\x01\x09\x06", &x) && x.t == 0x30) { // forma vecchia
        El t; if (signer(&x, bag, 0, val->v, val->e, &c, &aa, &un, &v) || !ATTR(&aa, "\x2A\x86\x48\x86\xF7\x0D\x01\x09\x05", &t)) return 0; u64 w = when(&t); return w && !chain(c, bag, w, 1) ? w : 0;
    }
    return 0;
}
static LONG verify(const u8 *f, size_t n) {
    if (n < 512 || f[0] != 'M' || f[1] != 'Z') return TRUST_E_SUBJECT_FORM_UNKNOWN; u32 o = *(u32 *)(f + 60); if (o > n - 400 || memcmp(f + o, "PE\0", 4)) return TRUST_E_SUBJECT_FORM_UNKNOWN;
    o += 24; u32 d = o + (*(u16 *)(f + o) == 0x20B ? 112 : 96) + 32, va = *(u32 *)(f + d), sz = *(u32 *)(f + d + 4); if (!va || sz < 16) return TRUST_E_NOSIGNATURE; if (va > n || sz > n - va || va < d + 8) return TRUST_E_BAD_DIGEST;
    u32 l = *(u32 *)(f + va); if (l < 16 || l > sz || *(u16 *)(f + va + 6) != 2) return TRUST_E_NOSIGNATURE;
    P7 z; if (!p7(f + va + 8, f + va + l, &z) || z.body.t != 0x30 || !OID(z.ctype, "\x2B\x06\x01\x04\x01\x82\x37\x02\x01\x04")) return TRUST_E_NOSIGNATURE;
    const u8 *p = z.body.v; El x, g; if (!next(&p, z.body.e, 0x30, &x) || !next(&p, z.body.e, 0x30, &x)) return TRUST_E_BAD_DIGEST; p = x.v; int k = alg(p, x.e); if (!k || !der(&p, x.e, &g) || !next(&p, x.e, 4, &g)) return TRUST_E_BAD_DIGEST;
    u8 h[64]; BCRYPT_HASH_HANDLE q; BCryptCreateHash((void *)(ULONG_PTR)k, &q, 0, 0, 0, 0, 0); // tutto il file, meno somma di controllo e firma
#define PEZZO(a, b) BCryptHashData(q, (u8 *)f + (a), (ULONG)((b) - (a)), 0)
    PEZZO(0, o + 64); PEZZO(o + 68, d); PEZZO(d + 8, va); if (n > (size_t)va + sz) PEZZO(va + sz, n); BCryptFinishHash(q, h, lens[k], 0); BCryptDestroyHash(q);
    if (!same(g.v, g.e, h, h + lens[k])) return TRUST_E_BAD_DIGEST;
    Cert c; El aa, un, v; LONG r = signer(&z.si, &z.bag, &z.ctype, z.body.v, z.body.e, &c, &aa, &un, &v); if (r) return r;
    u64 t = un.p ? stamped(&un, &z.bag, &v) : 0; if (!t) { SYSTEMTIME s; GetSystemTime(&s); t = ((((s.wYear * 100ull + s.wMonth) * 100 + s.wDay) * 100 + s.wHour) * 100 + s.wMinute) * 100 + s.wSecond; }
    return chain(c, &z.bag, t, 0);
}
// Lo stato che resta dopo una verifica (WTD_STATEACTION_VERIFY): chi ha firmato e la sua catena, per chi vuole guardare i certificati (VeraCrypt).
typedef struct { u32 segno; CRYPT_PROVIDER_DATA pd; CRYPT_PROVIDER_SGNR sg; CRYPT_PROVIDER_CERT ce[8]; } Stato;
static Stato *stato_di(HANDLE h) { Stato *s = (Stato *)h; return (ULONG_PTR)h > 0x10000 && s->segno == 0x57565453 ? s : 0; }
static void stato_via(HANDLE h) { Stato *s = stato_di(h); if (!s) return; for (DWORD i = 0; i < s->sg.csCertChain; i++) if (s->ce[i].pCert) CertFreeCertificateContext(s->ce[i].pCert); s->segno = 0; xfree(s); }
static HANDLE stato_nuovo(const u8 *f, LONG r) {   // con g_catl preso, prima di lasciare il file
    if (!g_ncat) return (HANDLE)1; Stato *s = xalloc(sizeof *s); s->segno = 0x57565453; s->pd.cbStruct = sizeof s->pd; s->pd.csSigners = 1; s->pd.pasSigners = &s->sg; s->pd.dwFinalError = r;
    s->sg.cbStruct = sizeof s->sg; s->sg.pasCertChain = s->ce; s->sg.dwError = r; GetSystemTimeAsFileTime(&s->sg.sftVerifyAsOf);
    for (int i = 0; i < g_ncat; i++) { PCCERT_CONTEXT c = CertCreateCertificateContext(X509_ASN_ENCODING, g_cat[i].p, (DWORD)g_cat[i].n); if (!c) break; s->ce[i].cbStruct = sizeof s->ce[i]; s->ce[i].pCert = c; s->ce[i].fCommercial = TRUE; s->ce[i].fTrustedRoot = !r && i == g_ncat - 1; s->sg.csCertChain = i + 1; }
    return s;
}
CRYPT_PROVIDER_DATA *WINAPI WTHelperProvDataFromStateData(HANDLE h) { Stato *s = stato_di(h); return s ? &s->pd : 0; }
CRYPT_PROVIDER_SGNR *WINAPI WTHelperGetProvSignerFromChain(CRYPT_PROVIDER_DATA *p, DWORD i, BOOL contro, DWORD ic) { return p && !i && !contro && p->csSigners ? p->pasSigners : 0; }
CRYPT_PROVIDER_CERT *WINAPI WTHelperGetProvCertFromChain(CRYPT_PROVIDER_SGNR *g, DWORD i) { return g && i < g->csCertChain ? &g->pasCertChain[i] : 0; }
LONG WINAPI WinVerifyTrust(HWND w, GUID *a, LPVOID dd) {
    WINTRUST_DATA *d = dd; if (!d) return ERROR_INVALID_PARAMETER; if (d->dwStateAction == WTD_STATEACTION_CLOSE) { stato_via(d->hWVTStateData); d->hWVTStateData = 0; return 0; }
    HANDLE st = (HANDLE)1; lock(&g_catl); g_ncat = 0;
    LONG r = TRUST_E_SUBJECT_FORM_UNKNOWN; HANDLE h = INVALID_HANDLE_VALUE; int mine = 0;
    if (d->dwUnionChoice == WTD_CHOICE_BLOB && d->pBlob) { r = verify(d->pBlob->pbMemObject, d->pBlob->cbMemObject); if (d->dwStateAction == WTD_STATEACTION_VERIFY) st = stato_nuovo(d->pBlob->pbMemObject, r); }
    else if (d->dwUnionChoice == WTD_CHOICE_FILE && d->pFile) {
        if (d->pFile->hFile && d->pFile->hFile != INVALID_HANDLE_VALUE) h = d->pFile->hFile;
        else if (d->pFile->pcwszFilePath) { h = CreateFileW(d->pFile->pcwszFilePath, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING, 0, 0); mine = 1; }
        LARGE_INTEGER z; if (h == INVALID_HANDLE_VALUE || !GetFileSizeEx(h, &z)) r = CRYPT_E_FILE_ERROR;
        else { HANDLE m = CreateFileMappingW(h, 0, PAGE_READONLY, 0, 0, 0); const u8 *p = m ? MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0) : 0; if (p) { r = verify(p, (size_t)z.QuadPart); if (d->dwStateAction == WTD_STATEACTION_VERIFY) st = stato_nuovo(p, r); UnmapViewOfFile(p); } if (m) CloseHandle(m); }
        if (mine && h != INVALID_HANDLE_VALUE) CloseHandle(h);
    }
    if (uenv("OSU_DEBUG")) LOG("firma %S: %x", d->dwUnionChoice == WTD_CHOICE_FILE && d->pFile && d->pFile->pcwszFilePath ? d->pFile->pcwszFilePath : L"?", (u32)r);
    unlock(&g_catl); if (d->dwStateAction == WTD_STATEACTION_VERIFY) d->hWVTStateData = st; SetLastError(r); return r;
}
LONG WINAPI WinVerifyTrustEx(HWND w, GUID *a, WINTRUST_DATA *d) { return WinVerifyTrust(w, a, d); }

// ---------------- certificati per i programmi (crypt32): lettura di firme e certificati ----------------
typedef struct St St; typedef struct Cx { CERT_CONTEXT c; CERT_INFO i; int ref; St *st; struct Cx *next; Cert d; u8 *serial; CERT_EXTENSION *ext; char *oids; } Cx;
struct St { int ref; Cx *head; };
typedef struct { u8 *der; size_t n; P7 z; } Msg;
#define NOPE(e, r) do { SetLastError(e); return r; } while (0)
static char *oid_str(const El *o, char *b) { // almeno 80 caratteri
    char *q = b; u32 v = 0; int first = 1; for (const u8 *p = o->v; p < o->e && q - b < 64; p++) { v = v << 7 | (*p & 127); if (*p & 128) continue; if (first) { u32 a = v < 80 ? v / 40 : 2; q += wsprintfA(q, "%u.%u", a, v - a * 40); first = 0; } else q += wsprintfA(q, ".%u", v); v = 0; } *q = 0; return b;
}
static Cx *cx_new(const u8 *p, size_t n) {
    Cert t; if (!cert(p, p + n, &t)) return 0; n = t.all.e - t.all.p; Cx *x = xalloc(sizeof *x); u8 *d = xmalloc(n); memcpy(d, p, n); cert(d, d + n, &x->d); Cert *c = &x->d; x->ref = 1;
    CERT_INFO *i = &x->i; x->c.dwCertEncodingType = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING; x->c.pbCertEncoded = d; x->c.cbCertEncoded = (DWORD)n; x->c.pCertInfo = i; i->dwVersion = CERT_V3;
    int m = (int)(c->serial.e - c->serial.v); x->serial = xmalloc(m + 1); for (int k = 0; k < m; k++) x->serial[k] = c->serial.e[-1 - k]; i->SerialNumber.cbData = m; i->SerialNumber.pbData = x->serial;
#define BLOB(b, a, z) ((b).pbData = (u8 *)(a), (b).cbData = (DWORD)((z) - (a)))
    BLOB(i->Issuer, c->issuer.p, c->issuer.e); BLOB(i->Subject, c->subj.p, c->subj.e);
    for (int k = 0; k < 2; k++) { u64 w = k ? c->a : c->da; SYSTEMTIME s = { w / 10000000000ull, w / 100000000 % 100, 0, w / 1000000 % 100, w / 10000 % 100, w / 100 % 100, w % 100 }; SystemTimeToFileTime(&s, k ? &i->NotAfter : &i->NotBefore); }
    x->oids = xalloc(80 * 40); int no = 0; El s, o, b; const u8 *q = c->tbs.v; 
    while (der(&q, c->tbs.e, &s)) if (s.t == 0x30) { const u8 *r = s.v; if (next(&r, s.e, 6, &o)) { i->SignatureAlgorithm.pszObjId = oid_str(&o, x->oids + 80 * no++); BLOB(i->SignatureAlgorithm.Parameters, r, s.e); } break; }
    q = c->spki.v; if (next(&q, c->spki.e, 0x30, &s) && next(&q, c->spki.e, 3, &b) && b.e > b.v) { const u8 *r = s.v; if (next(&r, s.e, 6, &o)) { i->SubjectPublicKeyInfo.Algorithm.pszObjId = oid_str(&o, x->oids + 80 * no++); BLOB(i->SubjectPublicKeyInfo.Algorithm.Parameters, r, s.e); } i->SubjectPublicKeyInfo.PublicKey.pbData = (u8 *)b.v + 1; i->SubjectPublicKeyInfo.PublicKey.cbData = (DWORD)(b.e - b.v - 1); i->SubjectPublicKeyInfo.PublicKey.cUnusedBits = *b.v; }
    x->ext = xalloc(32 * sizeof *x->ext); i->rgExtension = x->ext; q = c->tbs.v;
    while (der(&q, c->tbs.e, &s)) if (s.t == 0xA3) { const u8 *l = s.v; if (!next(&l, s.e, 0x30, &b)) break; l = b.v; El e; while (i->cExtension < 32 && no < 40 && next(&l, b.e, 0x30, &e)) { const u8 *r = e.v; if (!next(&r, e.e, 6, &o)) break; CERT_EXTENSION *g = x->ext + i->cExtension; El v; while (der(&r, e.e, &v)) { if (v.t == 1) g->fCritical = 1; if (v.t == 4) { BLOB(g->Value, v.v, v.e); g->pszObjId = oid_str(&o, x->oids + 80 * no++); i->cExtension++; break; } } } }
    return x;
}
BOOL WINAPI CertFreeCertificateContext(PCCERT_CONTEXT c) { Cx *x = (Cx *)c; if (x && !--x->ref) { xfree(x->c.pbCertEncoded); xfree(x->serial); xfree(x->oids); xfree(x->ext); xfree(x); } return TRUE; }
PCCERT_CONTEXT WINAPI CertDuplicateCertificateContext(PCCERT_CONTEXT c) { if (c) ((Cx *)c)->ref++; return c; }
PCCERT_CONTEXT WINAPI CertCreateCertificateContext(DWORD t, const BYTE *b, DWORD n) { Cx *x = b ? cx_new(b, n) : 0; if (!x) NOPE(CRYPT_E_ASN1_BADTAG, 0); return &x->c; }
static void st_add(St *s, Cx *x) { Cx **t = &s->head; while (*t) t = &(*t)->next; *t = x; x->st = s; x->c.hCertStore = s; }
HCERTSTORE WINAPI CertOpenStore(LPCSTR a, DWORD b, HCRYPTPROV_LEGACY c, DWORD d, const void *e) { St *s = xalloc(sizeof *s); s->ref = 1; return s; }
HCERTSTORE WINAPI CertOpenSystemStoreA(HCRYPTPROV_LEGACY p, LPCSTR n) { return CertOpenStore(0, 0, 0, 0, 0); } HCERTSTORE WINAPI CertOpenSystemStoreW(HCRYPTPROV_LEGACY p, LPCWSTR n) { return CertOpenStore(0, 0, 0, 0, 0); }
HCERTSTORE WINAPI CertDuplicateStore(HCERTSTORE h) { if (h) ((St *)h)->ref++; return h; }
BOOL WINAPI CertCloseStore(HCERTSTORE h, DWORD f) { St *s = h; if (s && !--s->ref) { for (Cx *x = s->head, *n; x; x = n) { n = x->next; x->next = 0; x->st = 0; x->c.hCertStore = 0; CertFreeCertificateContext(&x->c); } xfree(s); } return TRUE; }
BOOL WINAPI CertAddEncodedCertificateToStore(HCERTSTORE h, DWORD t, const BYTE *b, DWORD n, DWORD d, PCCERT_CONTEXT *o) { Cx *x = b ? cx_new(b, n) : 0; if (!x) NOPE(CRYPT_E_ASN1_BADTAG, FALSE); if (h) st_add(h, x); if (o) { *o = &x->c; if (h) x->ref++; } else if (!h) CertFreeCertificateContext(&x->c); return TRUE; }
BOOL WINAPI CertAddCertificateContextToStore(HCERTSTORE h, PCCERT_CONTEXT c, DWORD d, PCCERT_CONTEXT *o) { if (!c) NOPE(E_INVALIDARG, FALSE); return CertAddEncodedCertificateToStore(h, 1, c->pbCertEncoded, c->cbCertEncoded, d, o); }
BOOL WINAPI CertCompareCertificateName(DWORD e, PCERT_NAME_BLOB a, PCERT_NAME_BLOB b) { return a->cbData == b->cbData && !memcmp(a->pbData, b->pbData, a->cbData); }
BOOL WINAPI CertCompareCertificate(DWORD e, PCERT_INFO a, PCERT_INFO b) { return CertCompareCertificateName(e, &a->Issuer, &b->Issuer) && a->SerialNumber.cbData == b->SerialNumber.cbData && !memcmp(a->SerialNumber.pbData, b->SerialNumber.pbData, a->SerialNumber.cbData); }
// Il nome si legge come lista di RDN: SEQUENCE { SET { SEQUENCE { oid, valore } } }
static int rdn(const u8 **p, const u8 *e, El *o, El *v) { El s, q; if (!next(p, e, 0x31, &s)) return 0; const u8 *a = s.v; if (!next(&a, s.e, 0x30, &q)) return 0; a = q.v; return next(&a, q.e, 6, o) && der(&a, q.e, v); }
static WCHAR *txt(const El *v) { int n = (int)(v->e - v->v); WCHAR *w = xalloc((n + 1) * 2); if (v->t == 30) for (int i = 0; i < n / 2; i++) w[i] = v->v[i * 2] << 8 | v->v[i * 2 + 1]; else MultiByteToWideChar(v->t == 12 ? CP_UTF8 : 1252, 0, (const char *)v->v, n, w, n); return w; }
static WCHAR *name_get(const CERT_NAME_BLOB *b, const char *oid) { char t[80]; const u8 *p = b->pbData; El s, o, v; if (!next(&p, p + b->cbData, 0x30, &s)) return 0; p = s.v; while (rdn(&p, s.e, &o, &v)) if (!strcmp(oid_str(&o, t), oid)) return txt(&v); return 0; }
static WCHAR *name_all(const CERT_NAME_BLOB *b, DWORD t) {
    static const char *const k[][2] = { { "2.5.4.3", "CN" }, { "2.5.4.6", "C" }, { "2.5.4.7", "L" }, { "2.5.4.8", "S" }, { "2.5.4.10", "O" }, { "2.5.4.11", "OU" }, { "2.5.4.5", "SERIALNUMBER" }, { "2.5.4.9", "STREET" }, { "2.5.4.17", "PostalCode" }, { "1.2.840.113549.1.9.1", "E" }, { "0.9.2342.19200300.100.1.25", "DC" } };
    WCHAR *r = xalloc((b->cbData * 4 + 2) * 2); char d[80]; const u8 *p = b->pbData; El s, o, v; if (!next(&p, p + b->cbData, 0x30, &s)) return r; p = s.v; const WCHAR *sep = t & CERT_NAME_STR_SEMICOLON_FLAG ? L"; " : t & CERT_NAME_STR_CRLF_FLAG ? L"\r\n" : L", ";
    WCHAR *one[32]; int n = 0; while (n < 32 && rdn(&p, s.e, &o, &v)) { oid_str(&o, d); const char *g = d; for (int i = 0; i < LEN(k); i++) if (!strcmp(d, k[i][0])) g = k[i][1]; WCHAR *w = txt(&v), *x = xalloc((wcslen(w) + 84) * 2); if ((t & 0xFF) != CERT_SIMPLE_NAME_STR) { for (int i = 0; g[i]; i++) x[i] = g[i]; wcscat(x, L"="); } int q = wcspbrk(w, L",;+=\"") && !(t & CERT_NAME_STR_NO_QUOTING_FLAG); if (q) wcscat(x, L"\""); wcscat(x, w); if (q) wcscat(x, L"\""); xfree(w); one[n++] = x; }
    for (int i = 0; i < n; i++) { WCHAR *x = one[t & CERT_NAME_STR_REVERSE_FLAG ? n - 1 - i : i]; if (wcslen(r) + wcslen(x) + 3 < b->cbData * 4) { if (i) wcscat(r, sep); wcscat(r, x); } } for (int i = 0; i < n; i++) xfree(one[i]); return r;
}
static DWORD give(WCHAR *w, LPWSTR o, DWORD n) { DWORD l = w ? (DWORD)wcslen(w) : 0; if (o && n) { l = MINI(l, n - 1); if (l) memcpy(o, w, l * 2); o[l] = 0; } if (w) xfree(w); return l + 1; }
DWORD WINAPI CertNameToStrW(DWORD e, PCERT_NAME_BLOB b, DWORD t, LPWSTR o, DWORD n) { return give(name_all(b, t), o, n); }
DWORD WINAPI CertGetNameStringW(PCCERT_CONTEXT c, DWORD t, DWORD f, void *p, LPWSTR o, DWORD n) {
    if (!c) return give(0, o, n); CERT_NAME_BLOB *b = f & CERT_NAME_ISSUER_FLAG ? &c->pCertInfo->Issuer : &c->pCertInfo->Subject; WCHAR *w = 0;
    if (t == CERT_NAME_RDN_TYPE) w = name_all(b, p ? *(DWORD *)p : CERT_X500_NAME_STR); else if (t == CERT_NAME_ATTR_TYPE) w = name_get(b, p); else if (t == CERT_NAME_EMAIL_TYPE) w = name_get(b, "1.2.840.113549.1.9.1");
    else if (t == CERT_NAME_SIMPLE_DISPLAY_TYPE || t == CERT_NAME_FRIENDLY_DISPLAY_TYPE) { static const char *const k[] = { "2.5.4.3", "2.5.4.11", "2.5.4.10", "1.2.840.113549.1.9.1" }; for (int i = 0; i < 4 && !w; i++) w = name_get(b, k[i]); }
    return give(w, o, n);
}
DWORD WINAPI CertGetNameStringA(PCCERT_CONTEXT c, DWORD t, DWORD f, void *p, LPSTR o, DWORD n) { DWORD l = CertGetNameStringW(c, t, f, p, 0, 0); WCHAR *w = xalloc(l * 2 + 2); CertGetNameStringW(c, t, f, p, w, l); char *a = W2A(w); xfree(w); l = (DWORD)strlen(a); if (o && n) { l = MINI(l, n - 1); memcpy(o, a, l); o[l] = 0; } xfree(a); return l + 1; }
PCCERT_CONTEXT WINAPI CertFindCertificateInStore(HCERTSTORE h, DWORD e, DWORD f, DWORD t, const void *p, PCCERT_CONTEXT prev) {
    St *s = h; Cx *x = prev ? ((Cx *)prev)->next : s ? s->head : 0; if (prev) CertFreeCertificateContext(prev);
    for (; x; x = x->next) {
        int ok = 0; CERT_INFO *i = &x->i; const CERT_NAME_BLOB *b = p; u8 k[20];
        if (t == CERT_FIND_ANY) ok = 1; else if (t == CERT_FIND_SUBJECT_CERT) ok = CertCompareCertificate(e, i, (CERT_INFO *)p); else if (t == CERT_FIND_EXISTING) { PCCERT_CONTEXT o = p; ok = o->cbCertEncoded == x->c.cbCertEncoded && !memcmp(o->pbCertEncoded, x->c.pbCertEncoded, o->cbCertEncoded); }
        else if (t == CERT_FIND_SUBJECT_NAME) ok = CertCompareCertificateName(e, &i->Subject, (CERT_NAME_BLOB *)b); else if (t == CERT_FIND_ISSUER_NAME) ok = CertCompareCertificateName(e, &i->Issuer, (CERT_NAME_BLOB *)b);
        else if (t == CERT_FIND_SHA1_HASH) { hash(2, x->c.pbCertEncoded, x->c.cbCertEncoded, 0, 0, k); ok = b->cbData == 20 && !memcmp(k, b->pbData, 20); }
        else if (t == CERT_FIND_SUBJECT_STR_W || t == CERT_FIND_ISSUER_STR_W) { WCHAR *w = name_all(t == CERT_FIND_SUBJECT_STR_W ? &i->Subject : &i->Issuer, CERT_SIMPLE_NAME_STR), *q = wdup(p); CharLowerW(w); CharLowerW(q); ok = wcsstr(w, q) != 0; xfree(w); xfree(q); }
        if (ok) { x->ref++; return &x->c; }
    }
    NOPE(CRYPT_E_NOT_FOUND, 0);
}
PCCERT_CONTEXT WINAPI CertEnumCertificatesInStore(HCERTSTORE s, PCCERT_CONTEXT c) { return CertFindCertificateInStore(s, 1, 0, CERT_FIND_ANY, 0, c); }
LONG WINAPI CertVerifyTimeValidity(LPFILETIME t, PCERT_INFO i) { FILETIME n; if (!t) { GetSystemTimeAsFileTime(&n); t = &n; } return CompareFileTime(t, &i->NotBefore) < 0 ? -1 : CompareFileTime(t, &i->NotAfter) > 0 ? 1 : 0; }
BOOL WINAPI CertGetCertificateContextProperty(PCCERT_CONTEXT c, DWORD p, void *d, DWORD *n) {
    if (!c || !n) NOPE(E_INVALIDARG, FALSE); u8 h[64]; int k = p == CERT_SHA1_HASH_PROP_ID ? 2 : p == 107 ? 3 : 0; if (!k) NOPE(CRYPT_E_NOT_FOUND, FALSE); DWORD z = *n; *n = lens[k]; if (!d) return TRUE; if (z < lens[k]) NOPE(ERROR_MORE_DATA, FALSE); hash(k, c->pbCertEncoded, c->cbCertEncoded, 0, 0, h); memcpy(d, h, lens[k]); return TRUE;
}
BOOL WINAPI CryptQueryObject(DWORD a, const void *b, DWORD want, DWORD fm, DWORD fl, DWORD *enc, DWORD *what, DWORD *form, HCERTSTORE *st, HCRYPTMSG *msg, const void **ctx) {
    if (st) *st = 0; if (msg) *msg = 0; if (ctx) *ctx = 0; const u8 *f = 0; u8 *own = 0; size_t n = 0;
    if (a == CERT_QUERY_OBJECT_BLOB) { const CERT_BLOB *q = b; f = q->pbData; n = q->cbData; }
    else { HANDLE h = CreateFileW(b, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING, 0, 0); if (h == INVALID_HANDLE_VALUE) return FALSE; LARGE_INTEGER z; HANDLE m = GetFileSizeEx(h, &z) ? CreateFileMappingW(h, 0, PAGE_READONLY, 0, 0, 0) : 0; f = own = m ? MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0) : 0; n = (size_t)z.QuadPart; if (m) CloseHandle(m); CloseHandle(h); if (!f) NOPE(CRYPT_E_NO_MATCH, FALSE); }
    const u8 *s = f; size_t l = n; DWORD k = CERT_QUERY_CONTENT_PKCS7_SIGNED; BOOL ok = FALSE; P7 z; Cx *x;
    if (n > 512 && f[0] == 'M' && f[1] == 'Z') { u32 o = *(u32 *)(f + 60); l = 0; if (o < n - 400 && !memcmp(f + o, "PE\0", 4)) { o += 24; o += (*(u16 *)(f + o) == 0x20B ? 112 : 96) + 32; u32 va = *(u32 *)(f + o), sz = *(u32 *)(f + o + 4); if (va && sz > 16 && va <= n && sz <= n - va) { u32 q = *(u32 *)(f + va); if (q > 16 && q <= sz) { s = f + va + 8; l = q - 8; k = CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED; } } } }
    if (l && want & 1u << k && p7(s, s + l, &z)) {
        if (st) { const u8 *p = z.bag.v; El c; *st = CertOpenStore(0, 0, 0, 0, 0); while (der(&p, z.bag.e, &c)) if (c.t == 0x30 && (x = cx_new(c.p, c.e - c.p))) st_add(*st, x); }
        if (msg) { Msg *m = xalloc(sizeof *m); m->der = xmalloc(l); m->n = l; memcpy(m->der, s, l); p7(m->der, m->der + l, &m->z); *msg = m; } ok = TRUE;
    } else if (l && want & 1u << CERT_QUERY_CONTENT_CERT && (x = cx_new(s, l))) { k = CERT_QUERY_CONTENT_CERT; if (st) { *st = CertOpenStore(0, 0, 0, 0, 0); x->ref++; st_add(*st, x); } if (ctx) *ctx = x; else CertFreeCertificateContext(&x->c); ok = TRUE; }
    if (own) UnmapViewOfFile(own); if (!ok) NOPE(CRYPT_E_NO_MATCH, FALSE); if (enc) *enc = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING; if (what) *what = k; if (form) *form = CERT_QUERY_FORMAT_BINARY; return TRUE;
}
BOOL WINAPI CryptMsgClose(HCRYPTMSG h) { Msg *m = h; if (m) { xfree(m->der); xfree(m); } return TRUE; }
typedef struct { u8 *b; size_t at, max; } Out; // prima si misura, poi si scrive
static void *put(Out *o, const void *p, size_t n) { o->at = (o->at + 7) & ~(size_t)7; u8 *r = o->b && o->at + n <= o->max ? o->b + o->at : 0; o->at += n; if (r) { if (p) memcpy(r, p, n); else memset(r, 0, n); } return r; }
static void put_alg(Out *o, const El *s, CRYPT_ALGORITHM_IDENTIFIER *a) { const u8 *p = s->v; El x; char t[80] = ""; CRYPT_ALGORITHM_IDENTIFIER k = { 0 }; if (next(&p, s->e, 6, &x)) oid_str(&x, t); k.pszObjId = put(o, t, strlen(t) + 1); k.Parameters.cbData = (DWORD)(s->e - p); k.Parameters.pbData = put(o, p, s->e - p); if (a) *a = k; }
static void put_attrs(Out *o, const El *s, CRYPT_ATTRIBUTES *a) {
    if (!s->p) return; const u8 *p = s->v; El x, i, v; int n = 0; while (next(&p, s->e, 0x30, &x)) n++; CRYPT_ATTRIBUTE *r = put(o, 0, n * sizeof *r); if (a) { a->cAttr = n; a->rgAttr = r; } p = s->v;
    for (int j = 0; j < n && next(&p, s->e, 0x30, &x); j++) { const u8 *q = x.v; char t[80]; if (!next(&q, x.e, 6, &i) || !next(&q, x.e, 0x31, &v)) continue; oid_str(&i, t); CRYPT_ATTRIBUTE k = { 0 }; k.pszObjId = put(o, t, strlen(t) + 1); El w; const u8 *u = v.v; while (der(&u, v.e, &w)) k.cValue++; k.rgValue = put(o, 0, k.cValue * sizeof *k.rgValue); u = v.v; for (DWORD c = 0; c < k.cValue && der(&u, v.e, &w); c++) { u8 *g = put(o, w.p, w.e - w.p); if (k.rgValue) { k.rgValue[c].pbData = g; k.rgValue[c].cbData = (DWORD)(w.e - w.p); } } if (r) r[j] = k; }
}
static void put_int(Out *o, const El *x, CRYPT_INTEGER_BLOB *b) { int n = (int)(x->e - x->v); u8 *r = put(o, 0, n); if (r) for (int i = 0; i < n; i++) r[i] = x->e[-1 - i]; if (b) { b->cbData = n; b->pbData = r; } }
static int put_signer(Out *o, const El *si) {
    CMSG_SIGNER_INFO *r = put(o, 0, sizeof *r), k = { 0 }; const u8 *p = si->v, *q; El x, y; if (!next(&p, si->e, 2, &x)) return 0; k.dwVersion = x.v < x.e ? *x.v : 1; if (!next(&p, si->e, 0x30, &x)) return 0;
    q = x.v; if (!next(&q, x.e, 0x30, &y)) return 0; k.Issuer.pbData = put(o, y.p, y.e - y.p); k.Issuer.cbData = (DWORD)(y.e - y.p); if (!next(&q, x.e, 2, &y)) return 0; put_int(o, &y, &k.SerialNumber);
    if (!next(&p, si->e, 0x30, &x)) return 0; put_alg(o, &x, &k.HashAlgorithm); if (!der(&p, si->e, &x)) return 0; if (x.t == 0xA0) { put_attrs(o, &x, &k.AuthAttrs); if (!der(&p, si->e, &x)) return 0; }
    put_alg(o, &x, &k.HashEncryptionAlgorithm); if (!next(&p, si->e, 4, &x)) return 0; k.EncryptedHash.pbData = put(o, x.v, x.e - x.v); k.EncryptedHash.cbData = (DWORD)(x.e - x.v); if (der(&p, si->e, &x) && x.t == 0xA1) put_attrs(o, &x, &k.UnauthAttrs); if (r) *r = k; return 1;
}
BOOL WINAPI CryptMsgGetParam(HCRYPTMSG h, DWORD t, DWORD i, void *p, DWORD *n) {
    Msg *m = h; if (!m || !n) NOPE(E_INVALIDARG, FALSE); Out o = { 0 }; DWORD v; El x; const void *s = 0; size_t l = 0; int c = 0; const u8 *q = m->z.bag.v; char id[80];
    switch (t) {
    case CMSG_TYPE_PARAM: v = CMSG_SIGNED; s = &v; l = 4; break; case CMSG_SIGNER_COUNT_PARAM: v = 1; s = &v; l = 4; break;
    case CMSG_CERT_COUNT_PARAM: while (der(&q, m->z.bag.e, &x)) c++; v = c; s = &v; l = 4; break;
    case CMSG_CERT_PARAM: while (der(&q, m->z.bag.e, &x)) if (c++ == (int)i) { s = x.p; l = x.e - x.p; } if (!s) NOPE(CRYPT_E_INVALID_INDEX, FALSE); break;
    case CMSG_CONTENT_PARAM: s = m->z.body.p; l = m->z.body.e - m->z.body.p; break; case CMSG_INNER_CONTENT_TYPE_PARAM: s = oid_str(&m->z.ctype, id); l = strlen(id) + 1; break;
    case CMSG_SIGNER_INFO_PARAM: case CMSG_SIGNER_CERT_INFO_PARAM:
        if (i) NOPE(CRYPT_E_INVALID_INDEX, FALSE);
        for (int w = 0; w < 2; w++) {
            o.at = 0; if (t == CMSG_SIGNER_INFO_PARAM) { if (!put_signer(&o, &m->z.si)) NOPE(CRYPT_E_ASN1_BADTAG, FALSE); }
            else { CERT_INFO *r = put(&o, 0, sizeof *r); const u8 *a = m->z.si.v; El y; if (!next(&a, m->z.si.e, 2, &x) || !next(&a, m->z.si.e, 0x30, &x)) NOPE(CRYPT_E_ASN1_BADTAG, FALSE); a = x.v; if (!next(&a, x.e, 0x30, &y)) NOPE(CRYPT_E_ASN1_BADTAG, FALSE); u8 *g = put(&o, y.p, y.e - y.p); if (r) { r->Issuer.pbData = g; r->Issuer.cbData = (DWORD)(y.e - y.p); } if (next(&a, x.e, 2, &y)) put_int(&o, &y, r ? &r->SerialNumber : 0); }
            if (w || !p) break; if (*n < o.at) { *n = (DWORD)o.at; NOPE(ERROR_MORE_DATA, FALSE); } o.b = p; o.max = *n;
        }
        *n = (DWORD)o.at; return TRUE;
    default: NOPE(CRYPT_E_INVALID_MSG_TYPE, FALSE);
    }
    DWORD z = *n; *n = (DWORD)l; if (!p) return TRUE; if (z < l) NOPE(ERROR_MORE_DATA, FALSE); memcpy(p, s, l); return TRUE;
}
