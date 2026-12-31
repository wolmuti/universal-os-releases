/* Il controllore incorporato dei portatili: batteria, coperchio e tasti passano da lui. */
#include "acpi.h"
#include "accommon.h"
#include "osu.h"
#include <stdio.h>
#include <string.h>

static uint16_t DATI, STATO;
static ACPI_HANDLE ec;
static int blocco;                      /* il firmware vuole il blocco globale */
static int occupato, rotto;

static uint8_t leggi(uint16_t p) { uint64_t v = 0xFF; hw(H_IN, p, 1, &v); return v; }
static void scrivi(uint16_t p, uint8_t b) { uint64_t v = b; hw(H_OUT, p, 1, &v); }

/* Aspetta che il bit `b` dello stato valga `v`, al massimo mezzo secondo. */
static int attendi(uint8_t b, int v)
{
    uint64_t fine = adesso_ns() + 500000000ull;
    for (int i = 0;; i++) {
        if (!!(leggi(STATO) & b) == v)
            return 0;
        if (adesso_ns() > fine)
            return -1;
        if (i > 100)
            aspetta_us(50);
    }
}
static int scambio(uint8_t c, const uint8_t *su, int nsu, uint8_t *giu)
{
    /* Un controllore che non risponde mai non deve fermare tutto il resto. */
    if (rotto > 20)
        return -1;
    if (attendi(2, 0))
        return rotto++, -1;
    scrivi(STATO, c);
    for (int i = 0; i < nsu; i++) {
        if (attendi(2, 0))
            return rotto++, -1;
        scrivi(DATI, su[i]);
    }
    if (attendi(2, 0) || (giu && attendi(1, 1)))
        return rotto++, -1;
    if (giu)
        *giu = leggi(DATI);
    rotto = 0;
    return 0;
}

static ACPI_STATUS spazio(UINT32 f, ACPI_PHYSICAL_ADDRESS a, UINT32 bit, UINT64 *v, void *c, void *r)
{
    UINT32 g = 0;
    ACPI_STATUS s = AE_OK;
    if (a + bit / 8 > 256)
        return AE_BAD_PARAMETER;
    if (blocco && ACPI_FAILURE(AcpiAcquireGlobalLock(500, &g)))
        return AE_TIME;
    occupato++;
    if ((f & ACPI_IO_MASK) == ACPI_READ)
        *v = 0;
    for (UINT32 i = 0; i < bit / 8 && s == AE_OK; i++) {
        uint8_t b[2] = { a + i, *v >> (8 * i) }, x;
        if ((f & ACPI_IO_MASK) == ACPI_READ) {
            if (scambio(0x80, b, 1, &x))
                s = AE_TIME;
            else
                *v |= (UINT64)x << (8 * i);
        } else if (scambio(0x81, b, 2, NULL))
            s = AE_TIME;
    }
    occupato--;
    if (blocco)
        AcpiReleaseGlobalLock(g);
    return s;
}

static ACPI_STATUS porte(ACPI_RESOURCE *r, void *c)
{
    uint16_t p = r->Type == ACPI_RESOURCE_TYPE_IO ? r->Data.Io.Minimum : r->Type == ACPI_RESOURCE_TYPE_FIXED_IO ? r->Data.FixedIo.Address : 0;
    if (p) {
        if (!DATI)
            DATI = p;
        else if (!STATO)
            STATO = p;
    }
    return AE_OK;
}
static ACPI_STATUS trovato(ACPI_HANDLE h, UINT32 l, void *c, void **r)
{
    DATI = STATO = 0;
    AcpiWalkResources(h, "_CRS", porte, NULL);
    if (!STATO)
        return AE_OK;
    ec = h;
    return AE_CTRL_TERMINATE;
}

/* Va chiamata due volte: prima di preparare i dispositivi (con la tavola ECDT) e dopo. */
void ec_cerca(void)
{
    static int messo;
    ACPI_TABLE_ECDT *t;
    ACPI_OBJECT o;
    ACPI_BUFFER b = { sizeof o, &o };
    if (messo)
        return;
    if (ACPI_SUCCESS(AcpiGetTable("ECDT", 1, (ACPI_TABLE_HEADER **)&t)) && t->Control.SpaceId == ACPI_ADR_SPACE_SYSTEM_IO && t->Control.Address) {
        STATO = t->Control.Address;
        DATI = t->Data.Address;
        AcpiGetHandle(NULL, (char *)t->Id, &ec);
    }
    if (!ec)
        AcpiGetDevices("PNP0C09", trovato, NULL, NULL);
    if (!ec || !STATO)
        return;
    messo = 1;
    blocco = ACPI_SUCCESS(AcpiEvaluateObject(ec, "_GLK", NULL, &b)) && o.Type == ACPI_TYPE_INTEGER && o.Integer.Value;
    ACPI_STATUS s = AcpiInstallAddressSpaceHandler(ec, ACPI_ADR_SPACE_EC, spazio, NULL, NULL);
    hw_nota("controllore incorporato alle porte %x e %x: %s", DATI, STATO, AcpiFormatException(s));
}

static void chiamata(void *c)
{
    char n[5];
    snprintf(n, sizeof n, "_Q%02X", (unsigned)(uintptr_t)c & 0xFF);
    AcpiEvaluateObject(ec, n, NULL, NULL);
}
/* Il controllore ha qualcosa da dire? */
void ec_guarda(void)
{
    uint8_t q;
    if (!ec || !STATO || occupato || rotto > 20)
        return;
    for (int i = 0; i < 16; i++) {
        uint8_t s = leggi(STATO);
        if (s == 0xFF || !(s & 0x20))
            return;
        occupato++;
        int e = scambio(0x84, NULL, 0, &q);
        occupato--;
        if (e || !q)
            return;
        AcpiOsExecute(OSL_NOTIFY_HANDLER, chiamata, (void *)(uintptr_t)q);
    }
}
