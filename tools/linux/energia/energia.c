/* osu-energia: batteria, alimentatore, coperchio, tasti, luminosita' e touchpad.
 * Esegue il codice ACPI del firmware con ACPICA fuori dal nucleo: se il firmware sbaglia, si ferma solo questo. */
#include "acpi.h"
#include "accommon.h"
#include "osu.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static ACPI_HANDLE batterie[4], rete, coperchio;
static int nbat, cambiato = 1;

static int64_t intero(ACPI_HANDLE h, char *m, int64_t no)
{
    ACPI_OBJECT o;
    ACPI_BUFFER b = { sizeof o, &o };
    return h && ACPI_SUCCESS(AcpiEvaluateObjectTyped(h, m, NULL, &b, ACPI_TYPE_INTEGER)) ? (int64_t)o.Integer.Value : no;
}
static ACPI_OBJECT *pacco(ACPI_HANDLE h, char *m, UINT32 almeno)
{
    ACPI_BUFFER b = { ACPI_ALLOCATE_BUFFER, NULL };
    if (ACPI_FAILURE(AcpiEvaluateObjectTyped(h, m, NULL, &b, ACPI_TYPE_PACKAGE)))
        return NULL;
    ACPI_OBJECT *o = b.Pointer;
    if (o->Package.Count >= almeno)
        return o;
    AcpiOsFree(o);
    return NULL;
}
/* -1 dove non c'e' un numero, o il firmware dice "sconosciuto". */
static long num(ACPI_OBJECT *o, UINT32 i)
{
    if (i >= o->Package.Count || o->Package.Elements[i].Type != ACPI_TYPE_INTEGER)
        return -1;
    UINT64 v = o->Package.Elements[i].Integer.Value & 0xFFFFFFFF;
    return v == 0xFFFFFFFF ? -1 : (long)v;
}
static void testo(ACPI_OBJECT *o, UINT32 i, char *s, size_t n)
{
    s[0] = 0;
    if (i < o->Package.Count && o->Package.Elements[i].Type == ACPI_TYPE_STRING && o->Package.Elements[i].String.Pointer)
        snprintf(s, n, "%s", o->Package.Elements[i].String.Pointer);
    for (; *s; s++)
        if (*s < ' ')
            *s = ' ';
}

/* Una riga per batteria: numero, stato (-1 assente, 0 ferma, 1 si scarica, 2 si carica), ora, piena, di fabbrica,
 * consumo, cicli, volt, unita' (0 mWh, 1 mAh), nome. -1 dove il firmware non lo sa. */
static void racconta(void)
{
    for (int i = 0; i < nbat; i++) {
        int c_e = intero(batterie[i], "_STA", 0x1F) & 0x10;
        long piena = -1, nuova = -1, cicli = -1, stato = 0, ritmo = -1, ora = -1, volt = -1, unita = 0;
        char nome[64] = "";
        ACPI_OBJECT *o;
        if (c_e) {
            if ((o = pacco(batterie[i], "_BIX", 20))) {
                unita = num(o, 1), nuova = num(o, 2), piena = num(o, 3), cicli = num(o, 8);
                testo(o, 16, nome, sizeof nome);
                AcpiOsFree(o);
            } else if ((o = pacco(batterie[i], "_BIF", 13))) {
                unita = num(o, 0), nuova = num(o, 1), piena = num(o, 2);
                testo(o, 9, nome, sizeof nome);
                AcpiOsFree(o);
            }
            if ((o = pacco(batterie[i], "_BST", 4))) {
                stato = num(o, 0), ritmo = num(o, 1), ora = num(o, 2), volt = num(o, 3);
                AcpiOsFree(o);
            }
        }
        hw_dici("batteria\t%d\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%d\t%s", i, !c_e ? -1 : stato < 0 ? 0 : stato & 3, ora, piena, nuova, ritmo, cicli, volt, unita == 1, nome);
    }
    if (rete)
        hw_dici("rete\t%d", intero(rete, "_PSR", 1) != 0);
    if (coperchio)
        hw_dici("coperchio\t%d", intero(coperchio, "_LID", 1) != 0);
}
static void di_luce(void) { hw_dici("luce\t%d\t%s", luce_ora(), luce_modo()); }

static int ha(ACPI_HANDLE h, char *m) { ACPI_HANDLE x; return ACPI_SUCCESS(AcpiGetHandle(h, m, &x)); }
static void avviso(ACPI_HANDLE h, UINT32 v, void *c)
{
    ACPI_DEVICE_INFO *i;
    int tasto = 0;
    if (h != coperchio && ACPI_SUCCESS(AcpiGetObjectInfo(h, &i))) {
        if (i->Valid & ACPI_VALID_HID && i->HardwareId.String)
            tasto = !strcmp(i->HardwareId.String, "PNP0C0C") ? 1 : !strcmp(i->HardwareId.String, "PNP0C0E") ? 2 : 0;
        AcpiOsFree(i);
    }
    if (tasto && v == 0x80)
        hw_dici("tasto\t%s", tasto == 1 ? "spegni" : "sospendi");
    else if ((v == 0x86 || v == 0x87) && (ha(h, "_BCL") || ha(h, "_DCS") || ha(h, "_DGS")))
        hw_dici("tasto\t%s", v == 0x86 ? "luce+" : "luce-");
    else
        cambiato = 1;
}
static UINT32 fisso_spegni(void *c) { hw_dici("tasto\tspegni"); return ACPI_INTERRUPT_HANDLED; }
static UINT32 fisso_sonno(void *c) { hw_dici("tasto\tsospendi"); return ACPI_INTERRUPT_HANDLED; }

static ACPI_STATUS una(ACPI_HANDLE h, UINT32 l, void *c, void **r)
{
    if (nbat < 4)
        batterie[nbat++] = h;
    return AE_OK;
}
static ACPI_STATUS metti(ACPI_HANDLE h, UINT32 l, void *c, void **r) { *(ACPI_HANDLE *)c = h; return AE_OK; }

/* Il firmware vuole sapere come arrivano le interruzioni: 0 = PIC, come fa il nostro nucleo. */
static void modo_pic(void)
{
    ACPI_OBJECT o = { .Integer = { ACPI_TYPE_INTEGER, 0 } };
    ACPI_OBJECT_LIST l = { 1, &o };
    AcpiEvaluateObject(NULL, "\\_PIC", &l, NULL);
}

static int riuscito(ACPI_STATUS s, const char *che)
{
    if (ACPI_SUCCESS(s))
        return 1;
    hw_nota("%s: %s", che, AcpiFormatException(s));
    return 0;
}

static void comando(char *r)
{
    if (!strncmp(r, "luce\t", 5)) {
        luce_metti(atoi(r + 5));
        di_luce();
    } else if (!strcmp(r, "dormi")) {
        luce_accesa(0);
        tocco_sonno(1);
    } else if (!strcmp(r, "sveglia")) {
        luce_accesa(1);
        tocco_sonno(0);
        cambiato = 1;
    } else if (!strcmp(r, "spegni")) {
        /* Alcuni portatili si spengono davvero solo dopo questo. */
        AcpiEnterSleepStatePrep(ACPI_STATE_S5);
        hw_dici("fatto\tspegni");
    }
}

int main(int argc, char **argv)
{
    char riga[256];
    uint64_t letto = 0;
    if (hw_apri())
        return 1;
    AcpiGbl_EnableInterpreterSlack = TRUE;
    AcpiGbl_CopyDsdtLocally = TRUE;
    if (!riuscito(AcpiInitializeSubsystem(), "preparazione") || !riuscito(AcpiInitializeTables(NULL, 32, TRUE), "tavole") || !riuscito(AcpiLoadTables(), "programma del firmware"))
        return 2;
    ec_cerca();
    if (!riuscito(AcpiEnableSubsystem(ACPI_FULL_INITIALIZATION), "accensione"))
        return 3;
    ec_cerca();
    riuscito(AcpiInitializeObjects(ACPI_FULL_INITIALIZATION), "dispositivi");
    modo_pic();
    AcpiInstallNotifyHandler(ACPI_ROOT_OBJECT, ACPI_ALL_NOTIFY, avviso, NULL);
    if (!AcpiGbl_ReducedHardware) {
        if (!(AcpiGbl_FADT.Flags & ACPI_FADT_POWER_BUTTON))
            AcpiInstallFixedEventHandler(ACPI_EVENT_POWER_BUTTON, fisso_spegni, NULL);
        if (!(AcpiGbl_FADT.Flags & ACPI_FADT_SLEEP_BUTTON))
            AcpiInstallFixedEventHandler(ACPI_EVENT_SLEEP_BUTTON, fisso_sonno, NULL);
    }
    AcpiGetDevices("PNP0C0A", una, NULL, NULL);
    AcpiGetDevices("ACPI0003", metti, &rete, NULL);
    AcpiGetDevices("PNP0C0D", metti, &coperchio, NULL);
    AcpiUpdateAllGpes();
    luce_cerca();
    hw_dici("pronto\t%d\t%d\t%d", nbat, rete != NULL, coperchio != NULL);
    di_luce();
    tocco_cerca();
    for (;;) {
        ec_guarda();
        osl_interruzione();
        while (osl_lavora());
        uint64_t ora = adesso_ns();
        /* Gli avvisi non arrivano sempre: ogni 15 secondi si guarda comunque. */
        if (cambiato || ora - letto > 15000000000ull) {
            cambiato = 0;
            letto = ora;
            racconta();
        }
        if (hw_ascolta(riga, sizeof riga, 100) > 0)
            comando(riga);
    }
}
