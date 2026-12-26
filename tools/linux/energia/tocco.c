/* Touchpad e schermi tattili HID sul bus I2C, con i controllori DesignWare di Intel e AMD.
 * Il firmware dice dove sono; poi un filo a parte li interroga, senza interruzioni. */
#include "acpi.h"
#include "osu.h"
#include "hid.h"
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

struct bus { volatile uint32_t *r; uint64_t base; int guasto; };
struct pezzo {
    struct bus *b;
    uint16_t ind, reg, rapporto, lungo, massimo, comando, dati, chi, che;
    struct pad pad;
    struct gesti g;
    uint64_t visto;
    int errori;
};
static struct bus bus[8];
static struct pezzo pezzi[4];
static int nb, np;
static volatile int fermo;

/* ---------------- controllore DesignWare ---------------- */
#define R(b, o) hw_reg((b)->r + (o) / 4)
#define W(b, o, v) hw_scrivi_reg((b)->r + (o) / 4, v)
static int acceso(struct bus *b, int si)
{
    W(b, 0x6C, si);
    for (int i = 0; i < 100; i++) {
        if ((R(b, 0x9C) & 1) == (uint32_t)si)
            return 0;
        aspetta_us(25);
    }
    return -1;
}
/* Scrive `ns` byte e poi ne legge `nl`, in un solo scambio. */
static int i2c(struct bus *b, uint16_t ind, const uint8_t *s, int ns, uint8_t *l, int nl)
{
    int su = 0, chiesti = 0, letti = 0, tot = ns + nl;
    uint64_t fine = adesso_ns() + 60000000ull + tot * 100000ull;
    if (b->guasto > 50)
        return -1;
    if (acceso(b, 0))
        return b->guasto++, -1;
    W(b, 0x00, 0x65);                  /* padrone, 400 kHz, ripartenza, niente schiavo */
    W(b, 0x04, ind);
    W(b, 0x30, 0);
    W(b, 0x38, 0);
    W(b, 0x3C, 0);
    (void)R(b, 0x40);
    if (acceso(b, 1))
        return b->guasto++, -1;
    /* Finito quando tutto e' partito e arrivato, e il bus e' fermo. */
    while (letti < nl || su + chiesti < tot || (R(b, 0x70) & 0x24) != 4) {
        if (R(b, 0x34) & 0x40) {        /* nessuno risponde a quell'indirizzo */
            (void)R(b, 0x54);
            acceso(b, 0);
            return -2;
        }
        if (adesso_ns() > fine) {
            W(b, 0x6C, 3);             /* abbandona */
            aspetta_us(200);
            acceso(b, 0);
            b->guasto++;
            return -1;
        }
        int mosso = 0;
        while (su + chiesti < tot && R(b, 0x70) & 2 && chiesti - letti < 8) {
            uint32_t ultimo = su + chiesti == tot - 1 ? 0x200 : 0;
            if (su < ns)
                W(b, 0x10, s[su++] | ultimo);
            else {
                W(b, 0x10, 0x100 | ultimo | (ns && !chiesti ? 0x400 : 0));
                chiesti++;
            }
            mosso = 1;
        }
        while (R(b, 0x78) && letti < nl) {
            l[letti++] = R(b, 0x10);
            mosso = 1;
        }
        if (!mosso)
            aspetta_us(40);
    }
    acceso(b, 0);
    b->guasto = 0;
    return 0;
}

static void accendi(ACPI_HANDLE h)
{
    ACPI_BUFFER b = { ACPI_ALLOCATE_BUFFER, NULL };
    if (ACPI_SUCCESS(AcpiEvaluateObjectTyped(h, "_PR0", NULL, &b, ACPI_TYPE_PACKAGE))) {
        ACPI_OBJECT *o = b.Pointer;
        for (UINT32 i = 0; i < o->Package.Count; i++)
            if (o->Package.Elements[i].Type == ACPI_TYPE_LOCAL_REFERENCE)
                AcpiEvaluateObject(o->Package.Elements[i].Reference.Handle, "_ON", NULL, NULL);
        AcpiOsFree(b.Pointer);
    }
    AcpiEvaluateObject(h, "_PS0", NULL, NULL);
}

static ACPI_STATUS memoria(ACPI_RESOURCE *r, void *c)
{
    uint64_t *b = c;
    ACPI_RESOURCE_ADDRESS64 a;
    if (*b)
        return AE_OK;
    if (r->Type == ACPI_RESOURCE_TYPE_FIXED_MEMORY32)
        *b = r->Data.FixedMemory32.Address;
    else if (r->Type == ACPI_RESOURCE_TYPE_MEMORY32)
        *b = r->Data.Memory32.Minimum;
    else if (ACPI_SUCCESS(AcpiResourceToAddress64(r, &a)) && a.ResourceType == ACPI_MEMORY_RANGE)
        *b = a.Address.Minimum;
    return AE_OK;
}

/* Controllore Intel sul bus PCI: lo sveglia e da' l'indirizzo dei registri, 0 se non c'e'. */
static uint64_t su_pci(uint64_t adr)
{
    uint64_t p = (adr >> 16 & 31) << 15 | (adr & 7) << 12, v = 0, lo = 0, hi = 0, c = 0, cap = 0;
    if (hw(H_PCI_R, p, 4, &v) || (v & 0xFFFF) == 0xFFFF || hw(H_PCI_R, p | 8, 4, &v) || v >> 16 != 0x0C80)
        return 0;
    hw(H_PCI_R, p | 0x34, 1, &cap);
    for (int i = 0; i < 40 && cap >= 0x40; i++) {   /* via dal sonno D3 */
        uint64_t t = 0, s = 0;
        hw(H_PCI_R, p | cap, 2, &t);
        if ((t & 0xFF) == 1) {
            hw(H_PCI_R, p | (cap + 4), 2, &s);
            if (s & 3) {
                s &= ~3ull;
                hw(H_PCI_W, p | (cap + 4), 2, &s);
                aspetta_us(12000);
            }
        }
        cap = t >> 8 & 0xFC;
    }
    hw(H_PCI_R, p | 0x10, 4, &lo);
    if ((lo & 6) == 4)
        hw(H_PCI_R, p | 0x14, 4, &hi);
    hw(H_PCI_R, p | 4, 2, &c);
    c |= 6;
    hw(H_PCI_W, p | 4, 2, &c);
    return (lo & ~0xFull) | hi << 32;
}

static struct bus *controllore(const char *percorso)
{
    ACPI_HANDLE h;
    ACPI_OBJECT o;
    ACPI_BUFFER rb = { sizeof o, &o };
    uint64_t base = 0;
    int lpss;
    if (ACPI_FAILURE(AcpiGetHandle(NULL, (char *)percorso, &h)))
        return NULL;
    accendi(h);
    if (ACPI_SUCCESS(AcpiEvaluateObjectTyped(h, "_ADR", NULL, &rb, ACPI_TYPE_INTEGER)))
        base = su_pci(o.Integer.Value);
    lpss = base != 0;
    if (!base)
        AcpiWalkResources(h, "_CRS", memoria, &base);
    if (!base)
        return NULL;
    for (int i = 0; i < nb; i++)
        if (bus[i].base == base)
            return &bus[i];
    if (nb == 8)
        return NULL;
    struct bus *b = &bus[nb];
    b->base = base;
    if (!(b->r = hw_mappa(base, 4096)))
        return NULL;
    if (lpss) {                         /* il blocco Intel parte tenuto fermo */
        W(b, 0x204, 0);
        W(b, 0x204, 3);
        aspetta_us(100);
    }
    uint32_t tipo = R(b, 0xFC);
    if (tipo != 0x44570140) {
        hw_nota("bus I2C a %llx: controllore sconosciuto (%x)", (unsigned long long)base, tipo);
        return NULL;
    }
    /* I tempi del bus: quelli del firmware, se li da'; altrimenti prudenti per 133 MHz. */
    ACPI_BUFFER t = { ACPI_ALLOCATE_BUFFER, NULL };
    uint32_t v[3] = { 80, 180, 40 };
    acceso(b, 0);
    if (ACPI_SUCCESS(AcpiEvaluateObjectTyped(h, "FMCN", NULL, &t, ACPI_TYPE_PACKAGE))) {
        ACPI_OBJECT *x = t.Pointer;
        for (int i = 0; i < 3 && x->Package.Count >= 3; i++)
            if (x->Package.Elements[i].Type == ACPI_TYPE_INTEGER && x->Package.Elements[i].Integer.Value)
                v[i] = x->Package.Elements[i].Integer.Value;
        AcpiOsFree(t.Pointer);
    }
    W(b, 0x1C, v[0]);
    W(b, 0x20, v[1]);
    if (R(b, 0xF8) >= 0x3131312A)
        W(b, 0x7C, v[2]);
    nb++;
    return b;
}

/* ---------------- HID su I2C ---------------- */
static int leggi_reg(struct pezzo *p, uint16_t reg, uint8_t *d, int n)
{
    uint8_t s[2] = { reg, reg >> 8 };
    return i2c(p->b, p->ind, s, 2, d, n);
}
static int comando(struct pezzo *p, uint8_t basso, uint8_t alto)
{
    uint8_t s[4] = { p->comando, p->comando >> 8, basso, alto };
    return i2c(p->b, p->ind, s, 4, NULL, 0);
}
static uint16_t u16(const uint8_t *d) { return d[0] | d[1] << 8; }

/* Da mouse a touchpad di precisione: modo 3. */
static int precisione(struct pezzo *p)
{
    uint8_t s[80] = { p->comando, p->comando >> 8 };
    int k = 2, id = p->pad.modo.id, m = p->pad.misura_modo;
    if (m < 1 || m > 32)
        return 0;
    s[k++] = 3 << 4 | (id < 15 ? id : 15);
    s[k++] = 3;
    if (id >= 15)
        s[k++] = id;
    s[k++] = p->dati;
    s[k++] = p->dati >> 8;
    int l = 2 + (id ? 1 : 0) + m;
    s[k++] = l;
    s[k++] = l >> 8;
    if (id)
        s[k++] = id;
    for (int i = 0; i < 2 && i < p->pad.modo.n; i++)
        s[k + (p->pad.modo.bit + i) / 8] |= 1 << ((p->pad.modo.bit + i) % 8);
    return i2c(p->b, p->ind, s, k + m, NULL, 0);
}

static int sveglia(struct pezzo *p)
{
    uint8_t d[2];
    for (int i = 0; i < 3 && comando(p, 0, 8); i++)
        aspetta_us(5000);
    aspetta_us(60000);
    if (comando(p, 0, 1))
        return -1;
    /* La risposta all'azzeramento e' un rapporto vuoto. */
    for (int i = 0; i < 50; i++) {
        aspetta_us(5000);
        if (!i2c(p->b, p->ind, NULL, 0, d, 2) && u16(d) == 0)
            break;
    }
    memset(&p->g, 0, sizeof p->g);
    return !p->pad.schermo && p->pad.modo.n ? precisione(p) : 0;
}

static int prepara(struct pezzo *p)
{
    uint8_t d[30], *r;
    if (leggi_reg(p, p->reg, d, 30) || u16(d) != 30 || u16(d + 2) != 0x100) {
        hw_nota("I2C %02x: non risponde come un dispositivo HID", p->ind);
        return -1;
    }
    p->lungo = u16(d + 4);
    p->rapporto = u16(d + 6);
    p->massimo = u16(d + 10);
    p->comando = u16(d + 16);
    p->dati = u16(d + 18);
    p->chi = u16(d + 20);
    p->che = u16(d + 22);
    if (p->lungo < 10 || p->lungo > 4096 || p->massimo < 3 || p->massimo > 1024 || !(r = malloc(p->lungo)))
        return -1;
    int e = leggi_reg(p, p->rapporto, r, p->lungo), si = !e && hid_leggi(r, p->lungo, &p->pad);
    free(r);
    hw_nota("I2C %02x: dispositivo %04x:%04x, %s", p->ind, p->chi, p->che, e ? "descrizione illeggibile" : !si ? "non e' un touchpad" : p->pad.schermo ? "schermo tattile" : "touchpad");
    return si ? sveglia(p) : -1;
}

struct cerca { char bus[128]; uint16_t ind; };
static ACPI_STATUS filo(ACPI_RESOURCE *r, void *c)
{
    struct cerca *k = c;
    if (r->Type == ACPI_RESOURCE_TYPE_SERIAL_BUS && r->Data.CommonSerialBus.Type == ACPI_RESOURCE_SERIAL_TYPE_I2C && !k->ind) {
        ACPI_RESOURCE_I2C_SERIALBUS *s = &r->Data.I2cSerialBus;
        k->ind = s->SlaveAddress;
        if (s->ResourceSource.StringPtr)
            strncpy(k->bus, s->ResourceSource.StringPtr, sizeof k->bus - 1);
    }
    return AE_OK;
}
static ACPI_STATUS trovato(ACPI_HANDLE h, UINT32 l, void *c, void **rv)
{
    static UINT8 uuid[16] = { 0xF7, 0xF6, 0xDF, 0x3C, 0x67, 0x42, 0x55, 0x45, 0xAD, 0x05, 0xB3, 0x0A, 0x3D, 0x89, 0x38, 0xDE };
    struct cerca k = { "", 0 };
    ACPI_OBJECT a[4], o;
    ACPI_OBJECT_LIST lista = { 4, a };
    ACPI_BUFFER b = { sizeof o, &o };
    AcpiWalkResources(h, "_CRS", filo, &k);
    if (!k.ind || np == 4)
        return AE_OK;
    accendi(h);
    a[0].Type = ACPI_TYPE_BUFFER; a[0].Buffer.Length = 16; a[0].Buffer.Pointer = uuid;
    a[1].Type = ACPI_TYPE_INTEGER; a[1].Integer.Value = 1;
    a[2].Type = ACPI_TYPE_INTEGER; a[2].Integer.Value = 1;
    a[3].Type = ACPI_TYPE_PACKAGE; a[3].Package.Count = 0; a[3].Package.Elements = NULL;
    if (ACPI_FAILURE(AcpiEvaluateObjectTyped(h, "_DSM", &lista, &b, ACPI_TYPE_INTEGER)))
        return AE_OK;
    struct pezzo *p = &pezzi[np];
    memset(p, 0, sizeof *p);
    p->ind = k.ind;
    p->reg = o.Integer.Value;
    if (!(p->b = controllore(k.bus))) {
        hw_nota("touchpad su %s: bus non raggiungibile", k.bus);
        return AE_OK;
    }
    if (!prepara(p))
        np++;
    return AE_OK;
}

static void punta(int x, int y, int t) { hw_muovi(x, y, 0x7FFF, 0, t); }

static void *guarda(void *x)
{
    static const struct uscita u = { hw_muovi, punta };
    static uint8_t d[1024];
    for (;;) {
        int attivo = 0;
        for (int i = 0; i < np && !fermo; i++) {
            struct pezzo *p = &pezzi[i];
            uint64_t ms = adesso_ns() / 1000000;
            /* Piu' rapporti insieme: si svuota, senza restare qui per sempre. */
            for (int k = 0; k < 4 && p->errori < 200; k++) {
                if (i2c(p->b, p->ind, NULL, 0, d, p->massimo)) {
                    if (++p->errori % 50 == 0)
                        sveglia(p);
                    break;
                }
                p->errori = 0;
                int n = u16(d);
                if (n < 3 || n > p->massimo)
                    break;
                p->visto = ms;
                gesti_rapporto(&p->pad, &p->g, d + 2, n - 2, ms, &u);
            }
            gesti_tempo(&p->pad, &p->g, ms, &u);
            attivo |= ms - p->visto < 1500;
        }
        aspetta_us(fermo ? 200000 : attivo ? 7000 : 40000);
    }
    return NULL;
}

void tocco_cerca(void)
{
    pthread_t t;
    AcpiGetDevices("PNP0C50", trovato, NULL, NULL);
    AcpiGetDevices("ACPI0C50", trovato, NULL, NULL);
    if (!np)
        return;
    int pad = 0, sch = 0;
    for (int i = 0; i < np; i++)
        pezzi[i].pad.schermo ? sch++ : pad++;
    hw_dici("tocco\t%d\t%d", pad, sch);
    pthread_create(&t, NULL, guarda, NULL);
}
void tocco_sonno(int dorme)
{
    if (!np)
        return;
    fermo = 1;
    aspetta_us(120000);
    for (int i = 0; i < np; i++)
        dorme ? (void)comando(&pezzi[i], 1, 8) : (void)sveglia(&pezzi[i]);
    fermo = dorme;
}
