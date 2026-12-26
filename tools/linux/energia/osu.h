/* Quello che i pezzi di osu-energia hanno in comune. */
#ifndef OSU_H
#define OSU_H
#include <stdint.h>
#include <stddef.h>

/* /dev/osu-energia: una richiesta alla volta. */
#define OSU_ENERGIA 0x4F530101u
enum { H_RSDP, H_IN, H_OUT, H_PCI_R, H_PCI_W, H_CMOS_R, H_CMOS_W };
struct richiesta { uint32_t che, misura; uint64_t dove, valore; };

int hw_apri(void);
/* 0 se riesce. Per le schede PCI `dove` e' bus<<20 | scheda<<15 | funzione<<12 | registro. */
int hw(uint32_t che, uint64_t dove, uint32_t misura, uint64_t *valore);
void *hw_mappa(uint64_t fisico, size_t n);
void hw_lascia(void *p, size_t n);
/* Un registro di una scheda, gia' mappato. */
uint32_t hw_reg(volatile uint32_t *r);
void hw_scrivi_reg(volatile uint32_t *r, uint32_t v);
/* Righe di testo da e per il sistema, e movimenti del touchpad. */
void hw_dici(const char *f, ...) __attribute__((format(printf, 1, 2)));
int hw_ascolta(char *riga, int n, int ms);
void hw_muovi(int dx, int dy, int rotella, int lato, int tasti);
void hw_nota(const char *f, ...) __attribute__((format(printf, 1, 2)));
uint64_t adesso_ns(void);
void aspetta_us(unsigned us);

/* osl.c: esegue i lavori messi in coda da ACPICA; quanti ne ha fatti. */
int osl_lavora(void);
void osl_interruzione(void);

/* ec.c */
void ec_cerca(void);
void ec_guarda(void);

/* luce.c */
void luce_cerca(void);
int luce_ora(void);                     /* 0..100, -1 se non si puo' */
void luce_metti(int percento);
void luce_accesa(int si);
const char *luce_modo(void);

/* tocco.c */
void tocco_cerca(void);
void tocco_sonno(int dorme);
#endif
