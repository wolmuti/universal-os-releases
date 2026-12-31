/* Luminosita' dello schermo: i registri della grafica Intel, o i metodi del firmware. */
#include "acpi.h"
#include "osu.h"
#include <stdlib.h>
#include <string.h>

/* ---------------- grafica Intel ---------------- */
static volatile uint32_t *intel;
static uint32_t r_duty, r_freq, r_ctl;
static int parte;                       /* 0: registri interi; 1: massimo nei 16 bit alti e luce nei bassi; 2: in due registri */
static uint32_t massimo;

static uint32_t rd(uint32_t r) { return intel[r / 4]; }
static void wr(uint32_t r, uint32_t v) { intel[r / 4] = v; }

/* I registri cambiano con le generazioni: si riconoscono da quello che il firmware ci ha scritto. */
static int intel_cerca(void)
{
    uint64_t v = 0, bar = 0, alto = 0, cmd = 0;
    const uint64_t vga = 2 << 15;
    if (hw(H_PCI_R, vga, 4, &v) || (v & 0xFFFF) != 0x8086 || hw(H_PCI_R, vga | 8, 4, &v) || v >> 24 != 3)
        return 0;
    if (hw(H_PCI_R, vga | 4, 2, &cmd) || !(cmd & 2) || hw(H_PCI_R, vga | 0x10, 4, &bar) || bar & 1)
        return 0;
    if ((bar & 6) == 4)
        hw(H_PCI_R, vga | 0x14, 4, &alto);
    bar = (bar & ~0xFull) | alto << 32;
    if (!bar || !(intel = hw_mappa(bar, 0x100000)))
        return 0;
    /* CannonLake e successive, Apollo Lake e simili: controllo, periodo, luce. */
    for (uint32_t b = 0xC8250; b <= 0xC8350; b += 0x100) {
        uint32_t f = rd(b + 4), d = rd(b + 8);
        if (rd(b) >> 31 && f > 100 && f < 10000000 && d && d <= f) {
            r_ctl = b, r_freq = b + 4, r_duty = b + 8, massimo = f;
            return 1;
        }
    }
    uint32_t p = rd(0xC8254);
    if (rd(0x48250) >> 31 && p >> 16 && p != ~0u) {        /* Ironlake, Sandy Bridge, Ivy Bridge */
        r_ctl = 0x48250, r_freq = 0xC8254, r_duty = 0x48254, parte = 2, massimo = p >> 16;
        return 1;
    }
    if (rd(0xC8250) >> 31 && p >> 16 && p != ~0u && (p & 0xFFFF) <= p >> 16) {  /* Haswell ... Kaby Lake */
        r_ctl = 0xC8250, r_freq = r_duty = 0xC8254, parte = 1, massimo = p >> 16;
        return 1;
    }
    hw_nota("luminosita': grafica Intel senza regolazione riconosciuta");
    intel = NULL;
    return 0;
}
static uint32_t intel_leggi(void) { uint32_t d = rd(r_duty); return parte ? d & 0xFFFF : d; }
static void intel_metti(uint32_t d) { wr(r_duty, parte ? (rd(r_duty) & 0xFFFF0000u) | d : d); }

/* ---------------- firmware ---------------- */
static ACPI_HANDLE lcd;
static int livelli[128], nl;
static int scelto = -1;

static int intero(ACPI_HANDLE h, char *m, int no)
{
    ACPI_OBJECT o;
    ACPI_BUFFER b = { sizeof o, &o };
    return ACPI_SUCCESS(AcpiEvaluateObjectTyped(h, m, NULL, &b, ACPI_TYPE_INTEGER)) ? (int)o.Integer.Value : no;
}
static void dai(ACPI_HANDLE h, char *m, uint64_t v)
{
    ACPI_OBJECT o = { .Integer = { ACPI_TYPE_INTEGER, v } };
    ACPI_OBJECT_LIST l = { 1, &o };
    AcpiEvaluateObject(h, m, &l, NULL);
}
static int crescenti(const void *a, const void *b) { return *(int *)a - *(int *)b; }

static ACPI_STATUS uscita(ACPI_HANDLE h, UINT32 l, void *c, void **r)
{
    ACPI_HANDLE x;
    ACPI_BUFFER b = { ACPI_ALLOCATE_BUFFER, NULL };
    if (lcd || ACPI_FAILURE(AcpiGetHandle(h, "_BCM", &x)) || ACPI_FAILURE(AcpiEvaluateObjectTyped(h, "_BCL", NULL, &b, ACPI_TYPE_PACKAGE)))
        return AE_OK;
    ACPI_OBJECT *o = b.Pointer;
    /* I primi due sono i valori per la corrente e per la batteria. */
    for (UINT32 i = 2; i < o->Package.Count && nl < 128; i++)
        if (o->Package.Elements[i].Type == ACPI_TYPE_INTEGER && o->Package.Elements[i].Integer.Value <= 100)
            livelli[nl++] = o->Package.Elements[i].Integer.Value;
    AcpiOsFree(b.Pointer);
    if (nl < 2) {
        nl = 0;
        return AE_OK;
    }
    qsort(livelli, nl, sizeof *livelli, crescenti);
    lcd = h;
    ACPI_HANDLE su;
    if (ACPI_SUCCESS(AcpiGetParent(h, &su)))
        dai(su, "_DOS", 4);             /* i tasti li gestiamo noi, non il firmware */
    return AE_OK;
}

void luce_cerca(void)
{
    AcpiWalkNamespace(ACPI_TYPE_DEVICE, ACPI_ROOT_OBJECT, 20, uscita, NULL, NULL, NULL);
    int i = intel_cerca();
    hw_nota("luminosita': %s", luce_modo());
    if (i)
        hw_nota("grafica Intel: registro %x, %u di %u", r_duty, intel_leggi(), massimo);
}
const char *luce_modo(void) { return intel ? "intel" : lcd ? "firmware" : "no"; }

int luce_ora(void)
{
    if (intel)
        return massimo ? (int)((uint64_t)intel_leggi() * 100 / massimo) : -1;
    if (!lcd)
        return -1;
    int v = intero(lcd, "_BQC", scelto);
    return v < 0 || v > 100 ? 100 : v;
}
void luce_metti(int p)
{
    /* Mai del tutto spento: non si troverebbe piu' la strada per riaccenderlo. */
    p = p < 3 ? 3 : p > 100 ? 100 : p;
    if (intel) {
        uint32_t d = (uint64_t)massimo * p / 100;
        intel_metti(d ? d : 1);
    } else if (lcd) {
        int m = livelli[0];
        for (int i = 0; i < nl; i++)
            if (abs(livelli[i] - p) < abs(m - p))
                m = livelli[i];
        scelto = m;
        dai(lcd, "_BCM", m);
    }
}
/* Per la sospensione: dietro lo schermo non resta luce. */
void luce_accesa(int si)
{
    static uint32_t prima;
    static int spenta;
    if (!intel || spenta == !si)
        return;
    spenta = !si;
    if (!si) {
        prima = intel_leggi();
        intel_metti(0);
    } else
        intel_metti(prima);
}
