/* Ponte tra le applicazioni X11 e il desktop di Wolmuti OS.
 *
 * Fa da gestore delle finestre per un server X senza schermo (Xvfb): racconta al kernel,
 * tramite /dev/ponte, quali finestre esistono e dove sono; il kernel ne copia i pixel nel
 * desktop, disegna le cornici e rimanda qui mouse, tastiera, spostamenti e chiusure.
 */
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XTest.h>
#include <X11/extensions/Xdamage.h>
#include <X11/extensions/Xfixes.h>
#include <fcntl.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define BARRA 46   /* barra superiore del desktop: TOPBAR in kernel/src/settings.rs */
#define TITOLO 30  /* barra del titolo disegnata dal kernel */

enum { F_OVERRIDE = 1, F_SENZA_CORNICE = 2, F_SCHERMO_INTERO = 4, F_FISSA = 8, F_MAX = 16, F_AVVISO = 32 };
enum { A_FINESTRA = 1, A_VIA, A_TITOLO, A_DANNO, A_ATTIVA, A_TRASCINA, A_PRONTO, A_CURSORE };
enum { D_MOTO = 1, D_TASTO_MOUSE, D_TASTO, D_FUOCO, D_SPOSTA, D_CHIUDI, D_GEOMETRIA, D_TASTIERA, D_SOTTO, D_SCHERMO };

struct verso_kernel {
    uint32_t tipo, xid;
    int32_t x, y, w, h;
    uint32_t flag, extra;
    char testo[96];
};
struct dal_kernel {
    uint32_t tipo, xid;
    int32_t a, b, c, d;
};

struct fin {
    Window w;
    int x, y, ww, hh;       /* geometria attuale */
    int ox, oy, ow, oh;     /* prima di ingrandire */
    unsigned flag;
    Window padre;
    int mappata, nota;
    struct fin *succ;
};

static Display *dpy;
static Window root;
static int kfd, sw, sh, danno_ev;
static struct fin *lista;
static Window attiva, segnale;
static int cascata;

static Atom a_protocols, a_delete, a_takefocus, a_state, a_name, a_utf8, a_motif, a_type, a_wmstate;
static Atom a_active, a_clients, a_moveresize, a_extents, a_supported, a_check, a_workarea, a_ping, a_pid;
static Atom s_full, s_maxv, s_maxh, s_above, s_modal, s_hidden, s_focused, s_skip;
static Atom t_normal, t_dialog, t_menu, t_popup, t_dropdown, t_tooltip, t_notif, t_splash, t_dock, t_combo, t_dnd, t_utility, t_desktop;

static Atom at(const char *n) { return XInternAtom(dpy, n, False); }
static int nessun_errore(Display *d, XErrorEvent *e) { (void)d; (void)e; return 0; }

static void manda(uint32_t tipo, struct fin *f, const char *testo) {
    struct verso_kernel m = {0};
    m.tipo = tipo;
    if (f) {
        m.xid = f->w; m.x = f->x; m.y = f->y; m.w = f->ww; m.h = f->hh; m.flag = f->flag; m.extra = f->padre;
    }
    if (testo) strncpy(m.testo, testo, sizeof m.testo - 1);
    if (write(kfd, &m, sizeof m) < 0) { perror("ponte"); exit(1); }
}

static struct fin *trova(Window w) {
    for (struct fin *f = lista; f; f = f->succ) if (f->w == w) return f;
    return NULL;
}
static void togli(Window w) {
    for (struct fin **p = &lista; *p; p = &(*p)->succ)
        if ((*p)->w == w) { struct fin *f = *p; *p = f->succ; free(f); return; }
}

static unsigned char *prop(Window w, Atom p, Atom tipo, unsigned long *n) {
    Atom t; int f; unsigned long resto; unsigned char *d = NULL;
    *n = 0;
    if (XGetWindowProperty(dpy, w, p, 0, 1024, False, tipo, &t, &f, n, &resto, &d) != Success) return NULL;
    if (!*n && d) { XFree(d); d = NULL; }
    return d;
}

/* Con il titolo va il numero del processo (bit 31: c'e'), per Gestione attivita'. */
static void manda_titolo(struct fin *f, const char *t) {
    unsigned long n; unsigned char *d = prop(f->w, a_pid, XA_CARDINAL, &n);
    unsigned prima = f->flag;
    if (d) { f->flag = 0x80000000u | (unsigned)*(unsigned long *)d; XFree(d); } else f->flag = 0;
    manda(A_TITOLO, f, t);
    f->flag = prima;
}
static void titolo(struct fin *f) {
    unsigned long n; char *t = NULL; unsigned char *d = prop(f->w, a_name, a_utf8, &n);
    if (d) { manda_titolo(f, (char *)d); XFree(d); return; }
    XTextProperty tp; char **l; int k;
    if (XGetWMName(dpy, f->w, &tp) && tp.value) {
        if (Xutf8TextPropertyToTextList(dpy, &tp, &l, &k) >= Success && k > 0 && l) { manda_titolo(f, l[0]); XFreeStringList(l); }
        XFree(tp.value);
        return;
    }
    (void)t;
    manda_titolo(f, "Applicazione");
}

static int ha_protocollo(Window w, Atom p) {
    Atom *l; int n, si = 0;
    if (XGetWMProtocols(dpy, w, &l, &n)) { for (int i = 0; i < n; i++) si |= l[i] == p; XFree(l); }
    return si;
}
static void messaggio(Window w, Atom p) {
    XEvent e = {0};
    e.xclient.type = ClientMessage; e.xclient.window = w; e.xclient.message_type = a_protocols;
    e.xclient.format = 32; e.xclient.data.l[0] = p; e.xclient.data.l[1] = CurrentTime;
    XSendEvent(dpy, w, False, NoEventMask, &e);
}

static void stato(struct fin *f) {
    Atom l[8]; int n = 0;
    if (f->flag & F_SCHERMO_INTERO) l[n++] = s_full;
    if (f->flag & F_MAX) { l[n++] = s_maxv; l[n++] = s_maxh; }
    if (f->w == attiva) l[n++] = s_focused;
    XChangeProperty(dpy, f->w, a_state, XA_ATOM, 32, PropModeReplace, (unsigned char *)l, n);
}
static void estensioni(struct fin *f) {
    long e[4] = {1, 1, TITOLO, 1};
    if (f->flag & (F_SENZA_CORNICE | F_SCHERMO_INTERO)) memset(e, 0, sizeof e);
    XChangeProperty(dpy, f->w, a_extents, XA_CARDINAL, 32, PropModeReplace, (unsigned char *)e, 4);
}
static void elenco(void) {
    Window l[256]; int n = 0;
    for (struct fin *f = lista; f && n < 256; f = f->succ) if (f->mappata && !(f->flag & F_OVERRIDE)) l[n++] = f->w;
    XChangeProperty(dpy, root, a_clients, XA_WINDOW, 32, PropModeReplace, (unsigned char *)l, n);
}

static void applica(struct fin *f) {
    XMoveResizeWindow(dpy, f->w, f->x, f->y, f->ww, f->hh);
    XEvent e = {0};
    e.xconfigure.type = ConfigureNotify; e.xconfigure.display = dpy; e.xconfigure.event = e.xconfigure.window = f->w;
    e.xconfigure.x = f->x; e.xconfigure.y = f->y; e.xconfigure.width = f->ww; e.xconfigure.height = f->hh;
    XSendEvent(dpy, f->w, False, StructureNotifyMask, &e);
    if (f->mappata) manda(A_FINESTRA, f, NULL);
}

/* Rispetta le dimensioni minime, massime e i passi chiesti dal programma. */
static void limiti(struct fin *f, int *w, int *h) {
    XSizeHints s; long d;
    if (!XGetWMNormalHints(dpy, f->w, &s, &d)) return;
    int bw = s.flags & PBaseSize ? s.base_width : s.flags & PMinSize ? s.min_width : 0;
    int bh = s.flags & PBaseSize ? s.base_height : s.flags & PMinSize ? s.min_height : 0;
    if (s.flags & PMinSize) { if (*w < s.min_width) *w = s.min_width; if (*h < s.min_height) *h = s.min_height; }
    if (s.flags & PMaxSize && s.max_width > 0 && s.max_height > 0) { if (*w > s.max_width) *w = s.max_width; if (*h > s.max_height) *h = s.max_height; }
    if (s.flags & PResizeInc && s.width_inc > 1) *w = bw + (*w - bw) / s.width_inc * s.width_inc;
    if (s.flags & PResizeInc && s.height_inc > 1) *h = bh + (*h - bh) / s.height_inc * s.height_inc;
    if (s.flags & PMinSize && s.flags & PMaxSize && s.min_width == s.max_width && s.min_height == s.max_height) f->flag |= F_FISSA;
    else f->flag &= ~F_FISSA;
    if (*w < 1) *w = 1;
    if (*h < 1) *h = 1;
}

/* Spazio occupato dalle barre del desktop: cambia quando l'utente sposta la barra dei programmi. */
static void barre(int *sinistra, int *alto, int *basso) {
    char t[8]; int w, h;
    *sinistra = 0; *alto = BARRA; *basso = 78;
    FILE *f = fopen("/dev/ponte-schermo", "r");
    if (!f) return;
    if (fscanf(f, "%d %d %7s %d %d %d", &w, &h, t, sinistra, alto, basso) != 6) { *sinistra = 0; *alto = BARRA; *basso = 78; }
    else {
        /* Lo schermo di X puo' essere piu' grande di quello vero, che cambia con la finestra della macchina virtuale. */
        sw = w < DisplayWidth(dpy, 0) ? w : DisplayWidth(dpy, 0);
        sh = h < DisplayHeight(dpy, 0) ? h : DisplayHeight(dpy, 0);
    }
    fclose(f);
}

static void area(struct fin *f, int *x, int *y, int *w, int *h) {
    int t = f->flag & F_SENZA_CORNICE ? 0 : TITOLO, b = t ? 1 : 0, sin, alto, basso;
    barre(&sin, &alto, &basso);
    *x = sin + b; *y = alto + t; *w = sw - sin - 2 * b; *h = sh - alto - basso - t - b;
}

/* Riporta la finestra dentro lo spazio libero, con i pulsanti del titolo raggiungibili. */
static void nello_schermo(struct fin *f) {
    int ax, ay, aw, ah; area(f, &ax, &ay, &aw, &ah);
    if (!(f->flag & F_FISSA)) {
        if (f->ww > aw) f->ww = aw;
        if (f->hh > ah) f->hh = ah;
    }
    if (f->x + f->ww > ax + aw) f->x = ax + aw - f->ww;
    if (f->y + f->hh > ay + ah) f->y = ay + ah - f->hh;
    if (f->x < ax) f->x = ax;
    if (f->y < ay) f->y = ay;
}

static void ingrandisci(struct fin *f, int si, unsigned come) {
    int gia = f->flag & (F_MAX | F_SCHERMO_INTERO);
    if (si) {
        if (!gia) { f->ox = f->x; f->oy = f->y; f->ow = f->ww; f->oh = f->hh; }
        f->flag |= come;
    } else f->flag &= ~come;
    if (f->flag & F_SCHERMO_INTERO) { f->x = f->y = 0; f->ww = sw; f->hh = sh; }
    else if (f->flag & F_MAX) area(f, &f->x, &f->y, &f->ww, &f->hh);
    else if (gia) { f->x = f->ox; f->y = f->oy; f->ww = f->ow; f->hh = f->oh; }
    estensioni(f); stato(f); applica(f);
}

static void area_libera(void) {
    int sin, alto, basso;
    barre(&sin, &alto, &basso);
    long wa[4] = {sin, alto, sw - sin, sh - alto - basso};
    XChangeProperty(dpy, root, a_workarea, XA_CARDINAL, 32, PropModeReplace, (unsigned char *)wa, 4);
}

/* Lo schermo o le barre sono cambiati: le finestre si adeguano. */
static void schermo(void) {
    area_libera();
    for (struct fin *f = lista; f; f = f->succ) {
        if (!f->mappata || f->flag & F_OVERRIDE) continue;
        if (f->flag & F_SCHERMO_INTERO) { f->x = f->y = 0; f->ww = sw; f->hh = sh; }
        else if (f->flag & F_MAX) area(f, &f->x, &f->y, &f->ww, &f->hh);
        else nello_schermo(f);
        applica(f);
    }
}

static void leggi_stile(struct fin *f) {
    unsigned long n; unsigned char *d = prop(f->w, a_motif, a_motif, &n);
    f->flag &= ~F_SENZA_CORNICE;
    if (d) { long *m = (long *)d; if (n >= 3 && m[0] & 2 && m[2] == 0) f->flag |= F_SENZA_CORNICE; XFree(d); }
    d = prop(f->w, a_type, XA_ATOM, &n);
    if (d) {
        Atom t = ((Atom *)d)[0];
        if (t == t_splash || t == t_dock || t == t_desktop || t == t_menu || t == t_popup || t == t_dropdown || t == t_tooltip || t == t_notif || t == t_combo || t == t_dnd) f->flag |= F_SENZA_CORNICE;
        XFree(d);
    }
}

static void sopra(Window w) {
    XRaiseWindow(dpy, w);
    for (struct fin *f = lista; f; f = f->succ) if (f->padre == w && f->mappata && f->w != w) sopra(f->w);
}

static void nuova(Window w) {
    struct fin *f = trova(w);
    XWindowAttributes a;
    if (!XGetWindowAttributes(dpy, w, &a)) return;
    if (!f) { f = calloc(1, sizeof *f); f->w = w; f->succ = lista; lista = f; f->ww = a.width; f->hh = a.height; f->x = a.x; f->y = a.y; }
    XSelectInput(dpy, w, PropertyChangeMask | StructureNotifyMask);
    leggi_stile(f);
    Window tr = 0; XGetTransientForHint(dpy, w, &tr);
    f->padre = tr == root ? 0 : tr;
    XSizeHints s = {0}; long d; XGetWMNormalHints(dpy, w, &s, &d);
    limiti(f, &f->ww, &f->hh);
    int ax, ay, aw, ah; area(f, &ax, &ay, &aw, &ah);
    if (f->ww > aw && !(f->flag & F_FISSA)) f->ww = aw;
    if (f->hh > ah && !(f->flag & F_FISSA)) f->hh = ah;
    struct fin *p = f->padre ? trova(f->padre) : NULL;
    if (!(s.flags & (USPosition | PPosition)) || (f->x <= 1 && f->y <= BARRA + TITOLO)) {   /* anche l'angolo e' una posizione non scelta */
        if (p) { f->x = p->x + (p->ww - f->ww) / 2; f->y = p->y + (p->hh - f->hh) / 2; }
        else if (f->flag & F_SENZA_CORNICE && f->ww < aw) { f->x = (sw - f->ww) / 2; f->y = (sh - f->hh) / 2; }
        else {
            f->x = ax + (aw - f->ww) / 2 + (cascata % 6) * 28 - 60; f->y = ay + (ah - f->hh) / 3 + (cascata % 6) * 28 - 40; cascata++;
        }
    }
    nello_schermo(f);
    /* Stato iniziale chiesto dal programma. */
    unsigned long n; unsigned char *st = prop(w, a_state, XA_ATOM, &n); int full = 0, max = 0;
    if (st) { for (unsigned long i = 0; i < n; i++) { full |= ((Atom *)st)[i] == s_full; max |= ((Atom *)st)[i] == s_maxv; } XFree(st); }
    long ws[2] = {NormalState, None};
    XChangeProperty(dpy, w, a_wmstate, a_wmstate, 32, PropModeReplace, (unsigned char *)ws, 2);
    f->mappata = 1;
    if (full || max) ingrandisci(f, 1, (full ? F_SCHERMO_INTERO : 0) | (max ? F_MAX : 0));
    else { estensioni(f); applica(f); }
    XMapRaised(dpy, w);
    sopra(w); /* i suoi dialoghi, se erano gia' aperti, restano davanti */
    titolo(f);
    manda(A_ATTIVA, f, NULL);
    elenco();
}

static void via(Window w, int distrutta) {
    struct fin *f = trova(w);
    if (!f) return;
    if (f->mappata) manda(A_VIA, f, NULL);
    f->mappata = 0;
    if (attiva == w) attiva = 0;
    if (distrutta) togli(w);
    else if (!(f->flag & F_OVERRIDE)) { long ws[2] = {WithdrawnState, None}; XChangeProperty(dpy, w, a_wmstate, a_wmstate, 32, PropModeReplace, (unsigned char *)ws, 2); }
    elenco();
}

static void fuoco(Window w) {
    struct fin *f = trova(w), *v = trova(attiva);
    attiva = f ? w : 0;
    if (v && v != f) stato(v);
    if (f) {
        /* Con una finestra di dialogo sale tutta la famiglia, a partire dalla finestra principale. */
        struct fin *capo = f, *p;
        for (int i = 0; i < 16 && capo->padre && (p = trova(capo->padre)) && p->mappata; i++) capo = p;
        sopra(capo->w);
        if (capo != f) sopra(w);
        XWMHints *h = XGetWMHints(dpy, w); int prende = !h || !(h->flags & InputHint) || h->input; if (h) XFree(h);
        if (prende) XSetInputFocus(dpy, w, RevertToPointerRoot, CurrentTime);
        if (ha_protocollo(w, a_takefocus)) messaggio(w, a_takefocus);
        stato(f);
    } else XSetInputFocus(dpy, segnale, RevertToPointerRoot, CurrentTime);
    XChangeProperty(dpy, root, a_active, XA_WINDOW, 32, PropModeReplace, (unsigned char *)&attiva, 1);
}

/* ---------------- appunti ----------------
 * Il testo copiato sta in un file comune ai programmi Linux, a quelli Windows e al desktop
 * (che lo scambia con il computer ospite). Qui si collega alla selezione CLIPBOARD di X. */
#define APPUNTI "/tmp/.osu-appunti"
static Atom a_clip, a_targets, a_mio;
static int fixes_ev;
static char *copiato; static size_t ncopiato;
static struct timespec visto; static off_t vista;

static int nuovo_file(void) {
    struct stat s;
    if (stat(APPUNTI, &s) || (s.st_mtim.tv_sec == visto.tv_sec && s.st_mtim.tv_nsec == visto.tv_nsec && s.st_size == vista)) return 0;
    visto = s.st_mtim; vista = s.st_size;
    return 1;
}
static void dal_file(void) {
    if (!nuovo_file() || vista <= 0 || vista > 4 << 20) return;
    int f = open(APPUNTI, O_RDONLY); if (f < 0) return;
    char *b = malloc(vista); ssize_t n = read(f, b, vista); close(f);
    if (n <= 0 || ((size_t)n == ncopiato && !memcmp(b, copiato, n))) { free(b); return; }
    free(copiato); copiato = b; ncopiato = n;
    XSetSelectionOwner(dpy, a_clip, segnale, CurrentTime);
}
static void nel_file(void) {
    Atom t; int fo; unsigned long n, resto; unsigned char *d = NULL;
    if (XGetWindowProperty(dpy, segnale, a_mio, 0, 1 << 20, True, AnyPropertyType, &t, &fo, &n, &resto, &d) != Success || !d) return;
    if (fo == 8 && n && (n != ncopiato || memcmp(d, copiato, n))) {
        free(copiato); copiato = malloc(n); memcpy(copiato, d, n); ncopiato = n;
        int f = open(APPUNTI, O_WRONLY | O_CREAT | O_TRUNC, 0666);
        if (f >= 0) { if (write(f, d, n) < 0) {} close(f); nuovo_file(); }
    }
    XFree(d);
}
static void incolla(XSelectionRequestEvent *r) {
    XEvent e = {0}; Atom p = r->property ? r->property : r->target;
    e.xselection.type = SelectionNotify; e.xselection.requestor = r->requestor; e.xselection.selection = r->selection;
    e.xselection.target = r->target; e.xselection.time = r->time; e.xselection.property = p;
    Atom si[] = {a_targets, a_utf8, XA_STRING, at("text/plain;charset=utf-8"), at("text/plain")};
    if (r->target == a_targets) XChangeProperty(dpy, r->requestor, p, XA_ATOM, 32, PropModeReplace, (unsigned char *)si, 5);
    else if (copiato && (r->target == si[1] || r->target == si[2] || r->target == si[3] || r->target == si[4]))
        XChangeProperty(dpy, r->requestor, p, r->target, 8, PropModeReplace, (unsigned char *)copiato, ncopiato);
    else e.xselection.property = None;
    XSendEvent(dpy, r->requestor, False, NoEventMask, &e);
}

static void da_x(XEvent *e) {
    struct fin *f;
    switch (e->type) {
    case MapRequest: nuova(e->xmaprequest.window); break;
    case MapNotify:
        if (e->xmap.override_redirect && e->xmap.window != segnale && e->xmap.event == root) {
            XWindowAttributes a;
            if (!XGetWindowAttributes(dpy, e->xmap.window, &a) || a.class == InputOnly) break;
            f = trova(e->xmap.window);
            if (!f) { f = calloc(1, sizeof *f); f->w = e->xmap.window; f->succ = lista; lista = f; }
            f->x = a.x; f->y = a.y; f->ww = a.width; f->hh = a.height; f->flag = F_OVERRIDE | F_SENZA_CORNICE; f->mappata = 1;
            manda(A_FINESTRA, f, NULL);
        }
        break;
    case UnmapNotify: if (e->xunmap.event == root || e->xunmap.send_event) via(e->xunmap.window, 0); break;
    case DestroyNotify: via(e->xdestroywindow.window, 1); break;
    case ConfigureNotify:
        f = trova(e->xconfigure.window);
        if (f && f->flag & F_OVERRIDE && e->xconfigure.event == root) {
            f->x = e->xconfigure.x; f->y = e->xconfigure.y; f->ww = e->xconfigure.width; f->hh = e->xconfigure.height;
            if (f->mappata) manda(A_FINESTRA, f, NULL);
        }
        break;
    case ConfigureRequest: {
        XConfigureRequestEvent *c = &e->xconfigurerequest;
        f = trova(c->window);
        if (f && f->mappata) {
            if (!(f->flag & (F_MAX | F_SCHERMO_INTERO))) {
                if (c->value_mask & CWX) f->x = c->x;
                if (c->value_mask & CWY) f->y = c->y;
                int prima_w = f->ww, prima_h = f->hh;
                if (c->value_mask & CWWidth) f->ww = c->width;
                if (c->value_mask & CWHeight) f->hh = c->height;
                /* Anche senza cornice nostra: GTK 4 mostra la finestra piccola e poi la ingrandisce. */
                if (f->ww > prima_w || f->hh > prima_h) nello_schermo(f);
                int t = f->flag & F_SENZA_CORNICE ? 0 : TITOLO;
                if (f->y < BARRA + t && !(f->flag & F_SENZA_CORNICE)) f->y = BARRA + t;
            }
            applica(f);
        } else {
            XWindowChanges w = {c->x, c->y, c->width, c->height, c->border_width, c->above, c->detail};
            XConfigureWindow(dpy, c->window, c->value_mask & ~(CWSibling | CWStackMode), &w);
        }
        break;
    }
    case PropertyNotify:
        f = trova(e->xproperty.window);
        if (!f || !f->mappata || f->flag & F_OVERRIDE) break;
        if (e->xproperty.atom == a_name || e->xproperty.atom == XA_WM_NAME) titolo(f);
        else if (e->xproperty.atom == a_motif) { unsigned v = f->flag; leggi_stile(f); if (v != f->flag) { if (f->y < BARRA + TITOLO && !(f->flag & F_SENZA_CORNICE)) f->y = BARRA + TITOLO; estensioni(f); applica(f); } }
        else if (e->xproperty.atom == XA_WM_TRANSIENT_FOR) { Window t = 0; XGetTransientForHint(dpy, f->w, &t); f->padre = t == root ? 0 : t; if (f->mappata && f->padre) sopra(f->w); manda(A_FINESTRA, f, NULL); }
        break;
    case ClientMessage:
        f = trova(e->xclient.window);
        if (e->xclient.message_type == a_state && f) {
            long az = e->xclient.data.l[0];
            for (int i = 1; i < 3; i++) {
                Atom s = e->xclient.data.l[i]; unsigned b = s == s_full ? F_SCHERMO_INTERO : s == s_maxv || s == s_maxh ? F_MAX : 0;
                if (!b) continue;
                int si = az == 1 || (az == 2 && !(f->flag & b));
                if (i == 2 && b == F_MAX && (Atom)e->xclient.data.l[1] != s_full && e->xclient.data.l[1]) break;
                if (si != !!(f->flag & b)) ingrandisci(f, si, b);
            }
        } else if (e->xclient.message_type == a_active && f) manda(A_ATTIVA, f, NULL);
        else if (e->xclient.message_type == a_moveresize && f) {
            struct verso_kernel m = {.tipo = A_TRASCINA, .xid = f->w, .flag = e->xclient.data.l[2]};
            XTestFakeButtonEvent(dpy, 1, False, CurrentTime);
            if (write(kfd, &m, sizeof m) < 0) exit(1);
        }
        break;
    case SelectionNotify: if (e->xselection.property == a_mio) nel_file(); break;
    case SelectionRequest: incolla(&e->xselectionrequest); break;
    default:
        if (fixes_ev && e->type == fixes_ev + XFixesSelectionNotify) {
            XFixesSelectionNotifyEvent *s = (XFixesSelectionNotifyEvent *)e;
            if (s->owner && s->owner != segnale) XConvertSelection(dpy, a_clip, a_utf8, a_mio, segnale, s->selection_timestamp);
        }
        if (e->type == danno_ev + XDamageNotify) {
            XDamageNotifyEvent *d = (XDamageNotifyEvent *)e;
            struct verso_kernel m = {.tipo = A_DANNO, .x = d->area.x, .y = d->area.y, .w = d->area.width, .h = d->area.height};
            XDamageSubtract(dpy, d->damage, None, None);
            if (write(kfd, &m, sizeof m) < 0) exit(1);
        }
    }
}

static void dal(struct dal_kernel *k) {
    struct fin *f = k->xid ? trova(k->xid) : NULL;
    switch (k->tipo) {
    case D_MOTO: XTestFakeMotionEvent(dpy, 0, k->a, k->b, CurrentTime); break;
    case D_TASTO_MOUSE: XTestFakeButtonEvent(dpy, k->a, k->b, CurrentTime); break;
    case D_TASTO: XTestFakeKeyEvent(dpy, k->a, k->b, CurrentTime); break;
    case D_FUOCO: fuoco(k->xid); break;
    case D_SPOSTA: if (f) { f->x = k->a; f->y = k->b; applica(f); } break;
    case D_GEOMETRIA:
        if (!f) break;
        if (k->c == -1) { ingrandisci(f, !(f->flag & F_MAX), F_MAX); break; }
        f->flag &= ~F_MAX; f->x = k->a; f->y = k->b; f->ww = k->c; f->hh = k->d;
        limiti(f, &f->ww, &f->hh); stato(f); applica(f);
        break;
    case D_CHIUDI: if (f) { if (ha_protocollo(f->w, a_delete)) messaggio(f->w, a_delete); else XKillClient(dpy, f->w); } break;
    case D_SCHERMO: schermo(); break;
    case D_SOTTO: XLowerWindow(dpy, k->xid); break;
    case D_TASTIERA: {
        static const char *nomi[] = {"it", "us", "fr", "pt", "es"}; char c[64];
        snprintf(c, sizeof c, "setxkbmap -rules evdev -model pc105 %s", nomi[k->a < 0 || k->a > 4 ? 0 : k->a]);
        if (system(c)) {}
        break;
    }
    }
}

int main(void) {
    kfd = open("/dev/ponte", O_RDWR);
    if (kfd < 0) { perror("/dev/ponte"); return 1; }
    for (int i = 0; !(dpy = XOpenDisplay(NULL)); i++) { if (i > 300) { fprintf(stderr, "ponte: server X assente\n"); return 1; } usleep(100000); }
    XSetErrorHandler(nessun_errore);
    root = DefaultRootWindow(dpy); sw = DisplayWidth(dpy, 0); sh = DisplayHeight(dpy, 0);
#define A(v, n) v = at(n)
    A(a_protocols, "WM_PROTOCOLS"); A(a_delete, "WM_DELETE_WINDOW"); A(a_takefocus, "WM_TAKE_FOCUS"); A(a_state, "_NET_WM_STATE"); A(a_name, "_NET_WM_NAME");
    A(a_utf8, "UTF8_STRING"); A(a_motif, "_MOTIF_WM_HINTS"); A(a_type, "_NET_WM_WINDOW_TYPE"); A(a_wmstate, "WM_STATE"); A(a_active, "_NET_ACTIVE_WINDOW");
    A(a_clients, "_NET_CLIENT_LIST"); A(a_moveresize, "_NET_WM_MOVERESIZE"); A(a_extents, "_NET_FRAME_EXTENTS"); A(a_supported, "_NET_SUPPORTED");
    A(a_check, "_NET_SUPPORTING_WM_CHECK"); A(a_workarea, "_NET_WORKAREA"); A(a_ping, "_NET_WM_PING"); A(a_pid, "_NET_WM_PID");
    A(s_full, "_NET_WM_STATE_FULLSCREEN"); A(s_maxv, "_NET_WM_STATE_MAXIMIZED_VERT"); A(s_maxh, "_NET_WM_STATE_MAXIMIZED_HORZ"); A(s_above, "_NET_WM_STATE_ABOVE");
    A(s_modal, "_NET_WM_STATE_MODAL"); A(s_hidden, "_NET_WM_STATE_HIDDEN"); A(s_focused, "_NET_WM_STATE_FOCUSED"); A(s_skip, "_NET_WM_STATE_SKIP_TASKBAR");
    A(t_normal, "_NET_WM_WINDOW_TYPE_NORMAL"); A(t_dialog, "_NET_WM_WINDOW_TYPE_DIALOG"); A(t_menu, "_NET_WM_WINDOW_TYPE_MENU"); A(t_popup, "_NET_WM_WINDOW_TYPE_POPUP_MENU");
    A(t_dropdown, "_NET_WM_WINDOW_TYPE_DROPDOWN_MENU"); A(t_tooltip, "_NET_WM_WINDOW_TYPE_TOOLTIP"); A(t_notif, "_NET_WM_WINDOW_TYPE_NOTIFICATION"); A(t_splash, "_NET_WM_WINDOW_TYPE_SPLASH");
    A(t_dock, "_NET_WM_WINDOW_TYPE_DOCK"); A(t_combo, "_NET_WM_WINDOW_TYPE_COMBO"); A(t_dnd, "_NET_WM_WINDOW_TYPE_DND"); A(t_utility, "_NET_WM_WINDOW_TYPE_UTILITY"); A(t_desktop, "_NET_WM_WINDOW_TYPE_DESKTOP");

    XSetWindowAttributes sa = {.override_redirect = True};
    segnale = XCreateWindow(dpy, root, -10, -10, 1, 1, 0, CopyFromParent, InputOnly, CopyFromParent, CWOverrideRedirect, &sa);
    XMapWindow(dpy, segnale);
    XChangeProperty(dpy, root, a_check, XA_WINDOW, 32, PropModeReplace, (unsigned char *)&segnale, 1);
    XChangeProperty(dpy, segnale, a_check, XA_WINDOW, 32, PropModeReplace, (unsigned char *)&segnale, 1);
    XChangeProperty(dpy, segnale, a_name, a_utf8, 8, PropModeReplace, (unsigned char *)"WolmutiOS", 9);
    Atom sup[] = {a_state, a_name, a_type, a_active, a_clients, a_moveresize, a_extents, a_check, a_workarea, s_full, s_maxv, s_maxh, s_focused, s_modal, t_normal, t_dialog, t_menu, t_popup, t_dropdown, t_tooltip, t_splash, t_utility};
    XChangeProperty(dpy, root, a_supported, XA_ATOM, 32, PropModeReplace, (unsigned char *)sup, sizeof sup / sizeof *sup);
    area_libera();
    long uno = 1, zero = 0;
    XChangeProperty(dpy, root, at("_NET_NUMBER_OF_DESKTOPS"), XA_CARDINAL, 32, PropModeReplace, (unsigned char *)&uno, 1);
    XChangeProperty(dpy, root, at("_NET_CURRENT_DESKTOP"), XA_CARDINAL, 32, PropModeReplace, (unsigned char *)&zero, 1);

    /* Quanto e' grande la nostra cornice, per i 15 stili di finestra di GNUstep: altrimenti apre finestre di prova per misurarla. */
    unsigned short cornici[60];
    for (int i = 0; i < 60; i++) cornici[i] = i % 4 == 2 ? TITOLO : 1;
    XChangeProperty(dpy, root, at("_GNUSTEP_FRAME_OFFSETS"), XA_CARDINAL, 16, PropModeReplace, (unsigned char *)cornici, 60);
    XSelectInput(dpy, root, SubstructureRedirectMask | SubstructureNotifyMask | PropertyChangeMask);
    int err;
    if (XDamageQueryExtension(dpy, &danno_ev, &err)) XDamageCreate(dpy, root, XDamageReportNonEmpty);
    a_clip = at("CLIPBOARD"); a_targets = at("TARGETS"); a_mio = at("OSU_APPUNTI");
    if (XFixesQueryExtension(dpy, &fixes_ev, &err)) XFixesSelectSelectionInput(dpy, segnale, a_clip, XFixesSetSelectionOwnerNotifyMask);
    XTestGrabControl(dpy, True);
    XTestFakeMotionEvent(dpy, 0, 0, 0, CurrentTime);
    XSync(dpy, False);
    manda(A_PRONTO, NULL, NULL);

    struct pollfd p[2] = {{ConnectionNumber(dpy), POLLIN, 0}, {kfd, POLLIN, 0}};
    for (;;) {
        while (XPending(dpy)) { XEvent e; XNextEvent(dpy, &e); da_x(&e); }
        dal_file();
        XFlush(dpy);
        if (poll(p, 2, 500) < 0) continue;
        if (p[1].revents & POLLIN) {
            struct dal_kernel b[32];
            int n = read(kfd, b, sizeof b);
            for (int i = 0; i < n / (int)sizeof *b; i++) dal(&b[i]);
            XFlush(dpy);
        }
        if (p[0].revents & (POLLERR | POLLHUP)) return 0;
    }
}
