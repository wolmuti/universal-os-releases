/* Lo strato che ACPICA chiede al sistema: un programma con un filo solo, i lavori in coda. */
#include "acpi.h"
#include "accommon.h"
#include "osu.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

ACPI_STATUS AcpiOsInitialize(void) { return AE_OK; }
ACPI_STATUS AcpiOsTerminate(void) { return AE_OK; }

ACPI_PHYSICAL_ADDRESS AcpiOsGetRootPointer(void)
{
    uint64_t v = 0;
    return hw(H_RSDP, 0, 8, &v) ? 0 : v;
}
ACPI_STATUS AcpiOsPredefinedOverride(const ACPI_PREDEFINED_NAMES *i, ACPI_STRING *n) { *n = NULL; return AE_OK; }
ACPI_STATUS AcpiOsTableOverride(ACPI_TABLE_HEADER *e, ACPI_TABLE_HEADER **n) { *n = NULL; return AE_OK; }
ACPI_STATUS AcpiOsPhysicalTableOverride(ACPI_TABLE_HEADER *e, ACPI_PHYSICAL_ADDRESS *a, UINT32 *l) { *a = 0; return AE_OK; }

void *AcpiOsAllocate(ACPI_SIZE n) { return malloc(n); }
void AcpiOsFree(void *p) { free(p); }
void *AcpiOsMapMemory(ACPI_PHYSICAL_ADDRESS a, ACPI_SIZE n) { return hw_mappa(a, n); }
void AcpiOsUnmapMemory(void *p, ACPI_SIZE n) { hw_lascia(p, n); }

/* I registri fissi in memoria si leggono spesso: poche pagine, si tengono. */
static volatile uint8_t *finestra(uint64_t a, unsigned n)
{
    static struct { uint64_t p; uint8_t *v; } t[32];
    static unsigned giro;
    uint64_t p = a & ~0xFFFull;
    for (int i = 0; i < 32; i++)
        if (t[i].v && t[i].p == p)
            return t[i].v + (a - p);
    uint8_t *v = hw_mappa(p, 8192);
    if (!v)
        return NULL;
    unsigned k = giro++ % 32;
    if (t[k].v)
        hw_lascia(t[k].v, 8192);
    t[k].p = p;
    t[k].v = v;
    return v + (a - p);
}
ACPI_STATUS AcpiOsReadMemory(ACPI_PHYSICAL_ADDRESS a, UINT64 *v, UINT32 w)
{
    volatile uint8_t *p = finestra(a, w / 8);
    if (!p)
        return AE_BAD_ADDRESS;
    *v = w == 8 ? *p : w == 16 ? *(volatile uint16_t *)p : w == 32 ? *(volatile uint32_t *)p : *(volatile uint64_t *)p;
    return AE_OK;
}
ACPI_STATUS AcpiOsWriteMemory(ACPI_PHYSICAL_ADDRESS a, UINT64 v, UINT32 w)
{
    volatile uint8_t *p = finestra(a, w / 8);
    if (!p)
        return AE_BAD_ADDRESS;
    if (w == 8) *p = v;
    else if (w == 16) *(volatile uint16_t *)p = v;
    else if (w == 32) *(volatile uint32_t *)p = v;
    else *(volatile uint64_t *)p = v;
    return AE_OK;
}
ACPI_STATUS AcpiOsReadPort(ACPI_IO_ADDRESS a, UINT32 *v, UINT32 w)
{
    uint64_t x = 0;
    int e = hw(H_IN, a, w / 8, &x);
    *v = x;
    return e ? AE_BAD_ADDRESS : AE_OK;
}
ACPI_STATUS AcpiOsWritePort(ACPI_IO_ADDRESS a, UINT32 v, UINT32 w)
{
    uint64_t x = v;
    return hw(H_OUT, a, w / 8, &x) ? AE_BAD_ADDRESS : AE_OK;
}
static uint64_t posto(ACPI_PCI_ID *i, UINT32 r) { return (uint64_t)i->Bus << 20 | i->Device << 15 | i->Function << 12 | r; }
ACPI_STATUS AcpiOsReadPciConfiguration(ACPI_PCI_ID *i, UINT32 r, UINT64 *v, UINT32 w)
{
    uint64_t x = 0;
    *v = 0;
    if (i->Segment || hw(H_PCI_R, posto(i, r), w / 8, &x))
        return AE_NOT_FOUND;
    *v = x;
    return AE_OK;
}
ACPI_STATUS AcpiOsWritePciConfiguration(ACPI_PCI_ID *i, UINT32 r, UINT64 v, UINT32 w)
{
    uint64_t x = v;
    return i->Segment || hw(H_PCI_W, posto(i, r), w / 8, &x) ? AE_NOT_FOUND : AE_OK;
}

/* Con un filo solo un semaforo occupato non si libera aspettando: prima si svuota la coda, poi si rinuncia. */
struct sem { UINT32 n; };
ACPI_STATUS AcpiOsCreateSemaphore(UINT32 max, UINT32 n, ACPI_SEMAPHORE *h)
{
    struct sem *s = malloc(sizeof *s);
    if (!s)
        return AE_NO_MEMORY;
    s->n = n;
    *h = (void *)s;
    return AE_OK;
}
ACPI_STATUS AcpiOsDeleteSemaphore(ACPI_SEMAPHORE h) { free(h); return AE_OK; }
ACPI_STATUS AcpiOsWaitSemaphore(ACPI_SEMAPHORE h, UINT32 k, UINT16 ms)
{
    struct sem *s = (void *)h;
    uint64_t fine = adesso_ns() + (ms == 0xFFFF ? 2000 : ms) * 1000000ull;
    if (!s)
        return AE_BAD_PARAMETER;
    while (s->n < k) {
        if (adesso_ns() >= fine)
            return AE_TIME;
        ec_guarda();
        osl_interruzione();
        if (!osl_lavora())
            aspetta_us(1000);
    }
    s->n -= k;
    return AE_OK;
}
ACPI_STATUS AcpiOsSignalSemaphore(ACPI_SEMAPHORE h, UINT32 k)
{
    if (!h)
        return AE_BAD_PARAMETER;
    ((struct sem *)h)->n += k;
    return AE_OK;
}
ACPI_STATUS AcpiOsCreateLock(ACPI_SPINLOCK *l) { *l = malloc(1); return *l ? AE_OK : AE_NO_MEMORY; }
void AcpiOsDeleteLock(ACPI_SPINLOCK l) { free(l); }
ACPI_CPU_FLAGS AcpiOsAcquireLock(ACPI_SPINLOCK l) { return 0; }
void AcpiOsReleaseLock(ACPI_SPINLOCK l, ACPI_CPU_FLAGS f) { }

static UINT32 sorda(void *c) { return 0; }
static ACPI_OSD_HANDLER interrotto = sorda;
static void *interrotto_dati;
ACPI_STATUS AcpiOsInstallInterruptHandler(UINT32 n, ACPI_OSD_HANDLER f, void *c)
{
    interrotto = f;
    interrotto_dati = c;
    return AE_OK;
}
ACPI_STATUS AcpiOsRemoveInterruptHandler(UINT32 n, ACPI_OSD_HANDLER f) { interrotto = sorda; return AE_OK; }
/* La linea SCI resta chiusa nel nucleo: si guardano i registri piu' volte al secondo. */
void osl_interruzione(void) { interrotto(interrotto_dati); }

struct lavoro { ACPI_OSD_EXEC_CALLBACK f; void *c; };
static struct lavoro coda[256];
static unsigned testa, fondo;
/* Un lavoro che non avanza non deve chiamare se stesso senza fine. */
static int dentro;
ACPI_STATUS AcpiOsExecute(ACPI_EXECUTE_TYPE t, ACPI_OSD_EXEC_CALLBACK f, void *c)
{
    if (fondo - testa >= 256)
        return AE_NO_MEMORY;
    coda[fondo++ % 256] = (struct lavoro){ f, c };
    return AE_OK;
}
int osl_lavora(void)
{
    int n = 0;
    if (dentro >= 4)
        return 0;
    dentro++;
    while (testa != fondo && n < 64) {
        struct lavoro l = coda[testa++ % 256];
        l.f(l.c);
        n++;
    }
    dentro--;
    return n;
}
void AcpiOsWaitEventsComplete(void) { osl_lavora(); }
ACPI_THREAD_ID AcpiOsGetThreadId(void) { return 1 + dentro; }
void AcpiOsSleep(UINT64 ms) { aspetta_us((ms > 5000 ? 5000 : ms) * 1000); }
void AcpiOsStall(UINT32 us) { uint64_t f = adesso_ns() + us * 1000ull; while (adesso_ns() < f); }
UINT64 AcpiOsGetTimer(void) { return adesso_ns() / 100; }
ACPI_STATUS AcpiOsSignal(UINT32 f, void *i) { if (f == ACPI_SIGNAL_FATAL) hw_nota("ACPI: errore grave del firmware"); return AE_OK; }
ACPI_STATUS AcpiOsEnterSleep(UINT8 s, UINT32 a, UINT32 b) { return AE_OK; }

void AcpiOsVprintf(const char *f, va_list a)
{
    /* Le lamentele sul firmware vanno nel registro, una riga per volta e non all'infinito. */
    static char riga[400];
    static unsigned n, righe;
    n += vsnprintf(riga + n, sizeof riga - n, f, a);
    if (n >= sizeof riga - 1 || (n && riga[n - 1] == '\n')) {
        riga[sizeof riga - 1] = 0;
        if (n < sizeof riga)
            riga[n - 1] = 0;
        n = 0;
        if (righe++ < 60)
            hw_nota("%s", riga);
    }
}
void AcpiOsPrintf(const char *f, ...)
{
    va_list a;
    va_start(a, f);
    AcpiOsVprintf(f, a);
    va_end(a);
}
