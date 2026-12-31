/* Legge la descrizione HID di un touchpad di precisione e traduce le dita in mouse. */
#include "hid.h"
#include <string.h>
#include <stdlib.h>

struct globali { uint32_t pagina; int32_t lmin, lmax, pmin, pmax; int misura, quanti, unita, esp; uint8_t id; };

static int decimi(const struct globali *g)
{
    /* Lunghezza fisica in decimi di millimetro: unita' 0x11 centimetri, 0x13 pollici. */
    long v = g->pmax - g->pmin;
    int e = g->esp > 7 ? g->esp - 16 : g->esp;
    if (v <= 0 || (g->unita != 0x11 && g->unita != 0x13))
        return 0;
    v *= g->unita == 0x11 ? 100 : 254;
    for (; e < 0; e++)
        v /= 10;
    for (; e > 0 && v < 1000000; e--)
        v *= 10;
    return v > 100 && v < 10000 ? v : 0;
}

int hid_leggi(const uint8_t *d, int n, struct pad *p)
{
    struct globali g = { 0 }, pila[4];
    int np = 0, bit[256][3];
    uint32_t usi[64], umin = 0, umax = 0;
    int nu = 0, livello = 0, dentro = 0, dito = 0, qui = 0;
    memset(p, 0, sizeof *p);
    memset(bit, 0, sizeof bit);
    for (int i = 0; i < n;) {
        uint8_t t = d[i++];
        if (t == 0xFE) {                /* elemento lungo: non serve */
            if (i >= n)
                break;
            i += d[i] + 2;
            continue;
        }
        int k = t & 3;
        k = k == 3 ? 4 : k;
        if (i + k > n)
            break;
        uint32_t u = 0;
        for (int j = 0; j < k; j++)
            u |= (uint32_t)d[i + j] << (8 * j);
        int32_t s = k == 1 ? (int8_t)u : k == 2 ? (int16_t)u : (int32_t)u;
        i += k;
        switch (t & 0xFC) {
        case 0x04: g.pagina = u; break;
        case 0x14: g.lmin = s; break;
        case 0x24: g.lmax = g.lmin >= 0 ? (int32_t)u : s; break;
        case 0x34: g.pmin = s; break;
        case 0x44: g.pmax = g.pmin >= 0 ? (int32_t)u : s; break;
        case 0x54: g.esp = u & 0xF; break;
        case 0x64: g.unita = u; break;
        case 0x74: g.misura = u; break;
        case 0x84: g.id = u; p->con_id = 1; break;
        case 0x94: g.quanti = u; break;
        case 0xA4: if (np < 4) pila[np++] = g; break;
        case 0xB4: if (np) g = pila[--np]; break;
        case 0x08: if (nu < 64) usi[nu++] = k == 4 ? u : g.pagina << 16 | u; break;
        case 0x18: umin = k == 4 ? u : g.pagina << 16 | u; break;
        case 0x28: umax = k == 4 ? u : g.pagina << 16 | u; break;
        case 0xA0: {
            uint32_t uso = nu ? usi[nu - 1] : 0;
            livello++;
            if (uso == 0x000D0005 || uso == 0x000D0004) {
                dentro = livello;
                p->schermo = uso == 0x000D0004;
            }
            if (uso == 0x000D0022 && dentro && p->nd < 10) {
                dito = livello;
                qui = p->nd++;
            }
            nu = 0; umin = umax = 0;
            break;
        }
        case 0xC0:
            if (livello == dito)
                dito = 0;
            if (livello == dentro)
                dentro = 0;
            livello--;
            nu = 0; umin = umax = 0;
            break;
        case 0x80: case 0x90: case 0xB0: {
            int tipo = (t & 0xFC) == 0x80 ? 0 : (t & 0xFC) == 0x90 ? 1 : 2;
            if (g.misura < 0 || g.misura > 32 * 64 || g.quanti < 0 || g.quanti > 4096)
                return 0;
            for (int j = 0; j < g.quanti; j++) {
                uint32_t uso = nu ? usi[j < nu ? j : nu - 1] : umin && umin + j <= umax ? umin + j : 0;
                struct campo c = { g.id, bit[g.id][tipo], g.misura, g.lmin, g.lmax };
                bit[g.id][tipo] += g.misura;
                if (u & 1 || g.misura > 32)
                    continue;           /* riempitivo */
                if (tipo == 2) {
                    if (uso == 0x000D0052)
                        p->modo = c;
                    continue;
                }
                if (tipo || !dentro)
                    continue;
                if (dito) {
                    struct dito *f = &p->d[qui];
                    if (uso == 0x000D0042) f->giu = c;
                    if (uso == 0x000D0047) f->certo = c;
                    if (uso == 0x000D0051) f->num = c;
                    if (uso == 0x00010030) { f->x = c; if (!p->largo) p->largo = decimi(&g); }
                    if (uso == 0x00010031) { f->y = c; if (!p->alto) p->alto = decimi(&g); }
                } else {
                    if (uso == 0x000D0054) p->quanti = c;
                    if (uso >= 0x00090001 && uso <= 0x00090003) p->tasto[uso - 0x00090001] = c;
                }
            }
            nu = 0; umin = umax = 0;
            break;
        }
        default: break;
        }
    }
    if (p->modo.n)
        p->misura_modo = (bit[p->modo.id][2] + 7) / 8;
    return p->nd && p->d[0].giu.n && p->d[0].x.n && p->d[0].y.n && p->d[0].x.max > p->d[0].x.min && p->d[0].y.max > p->d[0].y.min;
}

static int32_t valore(const struct campo *c, const uint8_t *d, int n)
{
    uint32_t v = 0;
    for (int i = 0; i < c->n; i++) {
        int b = c->bit + i;
        if (b / 8 >= n)
            return 0;
        v |= (uint32_t)(d[b / 8] >> (b % 8) & 1) << i;
    }
    if (c->min < 0 && c->n < 32 && v >> (c->n - 1))
        v |= ~0u << c->n;
    return v;
}

/* Posizioni in centesimi di millimetro; se la misura non si sa, si suppone 105 x 65 mm. */
static int scala(int v, const struct campo *c, int decimi, int di_solito)
{
    return (int)((int64_t)(v - c->min) * (decimi ? decimi : di_solito) * 10 / (c->max - c->min));
}

static void clic(const struct uscita *u, struct gesti *g, int tasti) { g->tasti = tasti; u->muovi(0, 0, 0, 0, tasti); }

void gesti_tempo(struct pad *p, struct gesti *g, uint64_t ms, const struct uscita *u)
{
    /* Dopo un tocco il tasto resta giu' un attimo: se torna il dito, si trascina. */
    if (g->sospeso && ms >= g->sospeso) {
        g->sospeso = 0;
        if (!g->trascina)
            clic(u, g, 0);
    }
}

static void quadro(struct pad *p, struct gesti *g, uint64_t ms, int fisico, const struct uscita *u)
{
    int n = g->visti;
    int stesse = n == g->nprima, dx = 0, dy = 0;
    if (p->schermo) {
        if (n)
            u->punta(g->ora[0].x, g->ora[0].y, 1);
        else if (g->nprima)
            u->punta(g->prima[0].x, g->prima[0].y, 0);
        goto fine;
    }
    if (n && !g->nprima) {              /* arriva il primo dito */
        g->inizio = ms;
        g->mosso = g->massimo = 0;
        g->restox = g->restoy = g->scorso = g->scorsol = 0;
        if (g->sospeso) {
            g->sospeso = 0;
            g->trascina = 1;
        }
    }
    if (n > g->massimo)
        g->massimo = n;
    if (stesse && n) {
        int k = 0;
        for (int i = 0; i < n; i++)
            for (int j = 0; j < g->nprima; j++)
                if (g->ora[i].num == g->prima[j].num) {
                    dx += g->ora[i].x - g->prima[j].x;
                    dy += g->ora[i].y - g->prima[j].y;
                    k++;
                }
        if (k) {
            dx /= k;
            dy /= k;
        }
        g->mosso += abs(dx) + abs(dy);
    }
    /* Clic vero: con due dita, o in basso a destra, e' il destro. */
    if (fisico && !(g->tasti & 8)) {
        int destro = fisico & 2 || n == 2 || (n == 1 && !p->tasto[1].n && g->ora[0].x > (p->largo ? p->largo : 1050) * 6 && g->ora[0].y > (p->alto ? p->alto : 650) * 8);
        g->sospeso = 0;
        g->trascina = 0;
        g->mosso = 9999;
        g->tasti = 8 | (destro ? 2 : 1);
        u->muovi(0, 0, 0, 0, g->tasti & 7);
        goto fine;
    }
    if (!fisico && g->tasti & 8)
        clic(u, g, 0);
    /* I primi 0,6 mm non contano: un tocco non e' mai del tutto fermo. */
    if (g->mosso > 60 && (dx || dy)) {
        if (n == 1 || g->tasti & 8) {
            /* Piu' veloce va il dito, piu' strada fa il puntatore. */
            int v = abs(dx) + abs(dy), f = 10 + (v > 150 ? 150 : v) / 10;
            int mx = dx * f + g->restox, my = dy * f + g->restoy;
            g->restox = mx % 100;
            g->restoy = my % 100;
            if (mx / 100 || my / 100)
                u->muovi(mx / 100, my / 100, 0, 0, g->tasti & 7);
        } else if (n == 2) {
            /* Le dita spingono la pagina. Uno scatto ogni 3 mm. */
            g->scorso -= dy;
            g->scorsol -= dx;
            int r = g->scorso / 300, l = g->scorsol / 300;
            g->scorso -= r * 300;
            g->scorsol -= l * 300;
            if (r || l)
                u->muovi(0, 0, r, l, g->tasti & 7);
        }
    }
    if (!n && g->nprima) {              /* via tutte le dita */
        int tocco = ms - g->inizio < 220 && g->mosso <= 60;
        if (tocco && g->massimo == 1) {
            clic(u, g, 0);
            clic(u, g, 1);
            g->sospeso = ms + 180;
        } else if (tocco && g->massimo <= 3) {
            clic(u, g, g->massimo == 2 ? 2 : 4);
            clic(u, g, 0);
        } else if (g->trascina)
            clic(u, g, 0);
        g->trascina = 0;
    }
fine:
    memcpy(g->prima, g->ora, sizeof g->ora);
    g->nprima = n;
}

void gesti_rapporto(struct pad *p, struct gesti *g, const uint8_t *d, int n, uint64_t ms, const struct uscita *u)
{
    uint8_t id = 0;
    if (p->con_id) {
        if (n < 1)
            return;
        id = *d++;
        n--;
    }
    gesti_tempo(p, g, ms, u);
    if (id != p->d[0].giu.id)
        return;
    /* Con molte dita il quadro arriva in piu' rapporti: il numero sta nel primo. */
    int q = p->quanti.n ? valore(&p->quanti, d, n) : p->nd;
    if (q || g->attesi <= 0) {
        g->attesi = q;
        g->visti = 0;
    }
    for (int i = 0; i < p->nd; i++) {
        struct dito *f = &p->d[i];
        if (f->giu.id != id || g->attesi <= 0)
            continue;
        g->attesi--;
        if (!valore(&f->giu, d, n) || (f->certo.n && !valore(&f->certo, d, n)) || g->visti >= 10)
            continue;                   /* dito alzato, o il palmo */
        int k = g->visti++;
        g->ora[k].num = f->num.n ? valore(&f->num, d, n) : i;
        int x = valore(&f->x, d, n), y = valore(&f->y, d, n);
        if (p->schermo) {
            g->ora[k].x = (int64_t)(x - f->x.min) * 65535 / (f->x.max - f->x.min);
            g->ora[k].y = (int64_t)(y - f->y.min) * 65535 / (f->y.max - f->y.min);
        } else {
            g->ora[k].x = scala(x, &f->x, p->largo, 1050);
            g->ora[k].y = scala(y, &f->y, p->alto, 650);
        }
    }
    if (g->attesi > 0 && p->quanti.n)
        return;
    g->attesi = 0;
    int t = 0;
    for (int i = 0; i < 3; i++)
        if (p->tasto[i].n && p->tasto[i].id == id && valore(&p->tasto[i], d, n))
            t |= 1 << i;
    quadro(p, g, ms, t, u);
}
