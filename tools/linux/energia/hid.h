/* Descrizione di un touchpad o di uno schermo tattile HID, e i gesti. */
#ifndef HID_H
#define HID_H
#include <stdint.h>
struct campo { uint8_t id; int bit, n; int32_t min, max; };
struct dito { struct campo giu, x, y, num, certo; };
struct pad {
    int schermo;                        /* schermo tattile, non touchpad */
    struct dito d[10];
    int nd;
    struct campo quanti, tasto[3], modo;
    int misura_modo;                    /* byte del rapporto che sceglie il modo */
    int con_id;
    int largo, alto;                    /* in decimi di millimetro, 0 se non lo dice */
};
/* Riempie `p`; 1 se e' un touchpad o uno schermo a dita. */
int hid_leggi(const uint8_t *d, int n, struct pad *p);

struct gesti {
    int attesi, visti;
    struct { int num, x, y; } ora[10], prima[10];
    int nprima;
    uint64_t inizio, tolto, sospeso;
    int mosso, massimo;                 /* quanto si sono mosse le dita, quante ne ha visto */
    int restox, restoy, scorso, scorsol;
    int tasti, trascina, fermo;
};
struct uscita { void (*muovi)(int dx, int dy, int rotella, int lato, int tasti); void (*punta)(int x, int y, int tasti); };
/* Un rapporto arrivato dal dispositivo (con il numero, se li usa). */
void gesti_rapporto(struct pad *p, struct gesti *g, const uint8_t *d, int n, uint64_t ms, const struct uscita *u);
/* Da chiamare anche quando non arriva niente: chiude i tocchi in sospeso. */
void gesti_tempo(struct pad *p, struct gesti *g, uint64_t ms, const struct uscita *u);
#endif
