// Finestre e grafica: strutture condivise tra gdi.c, font.c, user.c, controlli e finestre di dialogo.
#pragma once
#include "osu.h"
#include <commctrl.h>
#include <commdlg.h>
#include <shellapi.h>

// ---- superfici e regioni
typedef struct { u32 *px; int w, h, st; } Surf; // st in pixel, negativo per le immagini dal basso in alto
typedef struct { int n, cap; RECT *r; } Rg_;
void rg_free(Rg_ *g); void rg_set(Rg_ *g, const RECT *r); void rg_copy(Rg_ *d, const Rg_ *s); void rg_add(Rg_ *g, const RECT *r); void rg_sub(Rg_ *g, const RECT *r); void rg_and(Rg_ *g, const RECT *r); void rg_andg(Rg_ *g, const Rg_ *s); void rg_subg(Rg_ *g, const Rg_ *s); void rg_addg(Rg_ *g, const Rg_ *s); void rg_off(Rg_ *g, int x, int y); void rg_box(const Rg_ *g, RECT *r);
BOOL isect(RECT *d, const RECT *a, const RECT *b);
#define R_(l, t, r, b) ((RECT) { l, t, r, b })
#define EMPTY(r) ((r).right <= (r).left || (r).bottom <= (r).top)

// ---- oggetti grafici
enum { G_PEN = 1, G_BRUSH, G_FONT, G_BITMAP, G_RGN, G_PAL, G_DC, G_ICON, G_IML, G_MENU, G_ACCEL, G_DWP };
typedef struct { int type, refs, stock, del; } GO;
typedef struct { GO g; int style, w; COLORREF c; } Pen;
typedef struct { GO g; int style, hatch; COLORREF c; struct Bmp *bm; } Brush;
typedef struct Bmp { GO g; int w, h, bpp; Surf s; int own; u8 *bits; int stride, up; u32 pal[256]; HANDLE sec; void *base; u32 masks[3]; SIZE dim; } Bmp;
typedef struct { GO g; Rg_ r; } Rgn;
typedef struct { GO g; int n; PALETTEENTRY e[256]; } Pal;
typedef struct Glyph { short x, y, w, h, adv; u8 *a; } Glyph;
typedef struct Face Face;
typedef struct Real { Face *f; int px, bold, ital, sim; int asc, desc, avg, maxw; float sc; Glyph **g[512]; struct Real *next; } Real; // g: prima le lettere, poi i disegni del carattere per numero (GI)
#define GI 0x1000000u
typedef struct { GO g; LOGFONTW lf; Real *re; } Font;
typedef struct { GO g; int w, h, hx, hy, cur, mono; u32 *px; u8 *mask; int shape; } Icon; // px: ARGB premoltiplicato no
typedef struct DC_ {
    GO g; Surf s; Bmp *bm; HWND hw; struct Wnd *w; int ox, oy; // origine nella superficie
    RECT lim; Rg_ vis, eff; Rgn *clip; int effok;
    Pen *pen; Brush *br; Font *font; Pal *pal; HGDIOBJ hpen, hbr, hfont, hbm, hpal;
    COLORREF tc, bk, dcb, dcp; int bkm, rop, align, mm, smode, fill, gm; POINT wo, vo, pos, bo; SIZE we, ve; int extra, arc; int layout;
    struct DC_ *save; int nsave; int type; RECT dirty; int cls, mem;
    int inpath; POINT *pp; int *pn; int npp, npn, cpp, cpn; float mt;
    void *stm; // lavoro di stampa (stampa.c)
    int bounds; // SetBoundsRect
    XFORM xf; int mondo; // trasformazione del mondo: 0 nessuna, 1 scala e spostamento, 2 anche rotazione
} DC_;
enum { D_WIN = 0, D_MEM = 1, D_INFO = 2 };
HGDIOBJ gnew(void *o, int type); void *gget(HGDIOBJ h, int type); void *gtake(HGDIOBJ h, int type); void gdrop(void *o);
DC_ *dcget(HDC h);
u32 rgbx(COLORREF c); // COLORREF -> pixel
void dc_reset(DC_ *d);
void dc_fill(DC_ *d, RECT r, u32 px); // rettangolo in coordinate del contesto (dispositivo)
int sysmet(int i);
Real *font_real(Font *f); Glyph *glyph(Real *r, u32 c); int text_w(Real *r, const WCHAR *s, int n);
// Caratteri per DirectWrite: misure nelle unita' del disegno, tabelle, segni ruotati.
typedef struct { int upm, asc, desc, gap, cap, xh, upos, uspess, spos, sspess, ng, bold, ital, mono; } Misure;
Face *font_face(Real *r); int font_aggiungi(u8 *d, u32 n, void **prima); int font_file(const WCHAR *p); void font_togli(void *f); const WCHAR *font_altra(int i); int font_stile(const WCHAR *n, int bold, int it); const WCHAR *face_nome(Face *f); Face *face_da(void *primo, u32 i); // caratteri dei programmi
const WCHAR *osu_famiglia(int i); int osu_nfam(void);
 Real *face_real(Face *f, float em, int bold, int ital); void face_misure(Face *f, Misure *m); void face_segno(Face *f, u32 g, int *av, int bb[4]); int face_indice(Face *f, u32 c); u8 *face_tabella(Face *f, u32 tag, u32 *n); Glyph *segno_mat(Face *f, u32 g, const float m[6], int grosso); int text_wm(Real *r, const WCHAR *s, int n, u32 m);
void dc_segni(HDC h, const RECT *lim, int ox, int oy, Glyph **g, const int *xy, int n, u32 col, int alfa); void face_contorno(Face *f, u32 g, const float m[6], void (*fn)(void *, const float *, int), void *x);
void font_drawm(DC_ *d, Real *r, int x, int y, const WCHAR *s, int n, const int *dx, u32 col, const RECT *clip, u32 m);
void font_draw(DC_ *d, Real *r, int x, int y, const WCHAR *s, int n, const int *dx, u32 col, const RECT *clip);
void blend(Surf *s, const RECT *clip, int x, int y, Glyph *g, u32 col);

// ---- finestre
typedef struct Prop { struct Prop *next; WCHAR *n; ATOM a; HANDLE v; } Prop;
typedef struct Cls { struct Cls *next; WCHAR *name; WNDPROC proc; int uni, style, cbw, sys, cbc; HINSTANCE inst; HICON ic, ics; HCURSOR cur; HBRUSH br; WCHAR *menu; ATOM atom; u8 *ext; } Cls;
typedef struct Wnd {
    HWND h; struct Wnd *par, *kid, *next, *own; Cls *c; WNDPROC proc; int uni; DWORD st, ex; RECT r, cr; // r: rispetto al genitore; cr: area utente rispetto a r
    WCHAR *txt; HINSTANCE inst; UINT_PTR id; LONG_PTR ud; u8 *ext; int cbw; struct Queue *q; Rg_ inv; int erase, ncp, dead, inpaint; Prop *props; SCROLLINFO si[2]; int sbh[2]; HMENU menu, sysm;
    int gid, mapped, zoom, icon, active; Surf s; char *path; size_t mapn; RECT dirty; RECT norm; void *data; HFONT font; HICON hic, hics; struct Subc *sub; HRGN rgn; int dlg; int alpha; HWND lastact; WCHAR *title; HDC odc; int shown, maxed, mined, perpx, inhit; int bits_clip; DWORD helpid; struct Tt *tips;
} Wnd;
Wnd *wget(HWND h); Wnd *wtop(Wnd *w); void worg(Wnd *w, int client, int *x, int *y); // origine nella superficie della finestra principale
void wscr(Wnd *w, int client, int *x, int *y); // origine sullo schermo
typedef struct Pm { struct Pm *next; MSG m; } Pm;
typedef struct Sm { struct Sm *next; HWND h; UINT msg; WPARAM w; LPARAM l; LRESULT r; volatile LONG done; int uni, kind; struct Queue *from; SENDASYNCPROC cb; ULONG_PTR cd; } Sm;
typedef struct Ge { u32 t, id; int x, y, a, b; u32 time, mods; } Ge; // evento del desktop
typedef struct Tm_ { struct Tm_ *next; HWND h; UINT_PTR id; UINT ms; u64 due; TIMERPROC p; } Tm_;
typedef struct Queue {
    u32 tid; Lock l; Pm *ph, *pt; Sm *sh, *st; Tm_ *tm; int quit, qcode; Ge *ev; int en, ec; u8 ks[256]; WCHAR morto; /* accento in attesa */ int capfermo; /* mentre un menu e' aperto il programma non puo' togliergli il mouse */ HWND focus, active, cap, moveh, hov, menuw; int hovt; POINT cur; DWORD time; LPARAM extra; Sm *cursm; HCURSOR cu; int cuc; u32 ldt; int ldb; HWND ldw; POINT ldp; HWND caret; int cx, cy, cw, ch, chid, con; HBITMAP cbm; u64 cblink; HHOOK hooks[16]; u32 bits; int tm_leave; HWND tmh; int dblpend;
} Queue;
Queue *myq(void); Queue *qmake(void);
LRESULT callproc(WNDPROC p, int punicode, HWND h, UINT m, WPARAM w, LPARAM l, int from_uni);
LRESULT sendW(HWND h, UINT m, WPARAM w, LPARAM l);
void inval(Wnd *w, const RECT *r, int erase); // r in coordinate utente
void inval_all(Wnd *w); // con cornice e figli
void dirty(Wnd *top, RECT r);
int pump_one(MSG *m, HWND h, UINT a, UINT b, int remove); // 1 messaggio, 0 niente
void wait_input(u32 ms);
void ctl_init(void); void dlg_init(void); void cc_init(void);
Cls *cls_find(HINSTANCE i, const WCHAR *n);
void reg_sys(const WCHAR *n, WNDPROC p, int style, int extra, int cur);
void track_menu_bar(Wnd *w, int x, int key); int menu_bar_h(Wnd *w); void draw_menu_bar(Wnd *w, DC_ *d, RECT r);
int menu_key(Wnd *w, WCHAR c); int accel_menu(Wnd *w, int vk);
void draw_nc(Wnd *w); void calc_client(Wnd *w); void nc_size(DWORD st, DWORD ex, int menu, int top, RECT *o); // bordi non utente
void outer(Wnd *w, int *l, int *t, int *r, int *b); // cornice disegnata dal desktop
HDC getdc(Wnd *w, int client, int nochild); void enddc(HDC h); extern Wnd g_desk; int child_of(Wnd *w, Wnd *p); int visible(Wnd *w);
Wnd *hit(Wnd *w, int sx, int sy, int *ht); void set_cursor(HCURSOR c); int next_ev(Queue *q, Ge *e); void key_state(Queue *q, int vk, int down); int vk_of(int code); int vk_char(int vk, u8 *ks, WCHAR *o);
void redraw_nc(Wnd *w); void postinput(Queue *q, HWND h, UINT m, WPARAM w, LPARAM l); int hook_call(int id, int code, WPARAM w, LPARAM l); HWND activate(Wnd *w, int click); LRESULT osu_menu_loop(void);
int track_popup(Wnd *own, HMENU m, int x, int y, int fl, HWND not, int bar); void menu_free(HMENU h); int menu_count(HMENU h); int proc_uni(WNDPROC p, int flag);
#define SX(l) ((int)(short)LOWORD(l))
#define SY(l) ((int)(short)HIWORD(l))
void sb_draw(DC_ *d, RECT r, int vert, SCROLLINFO *si, int en, int hot);
int sb_track(HWND h, int bar, RECT r, int vert, POINT p); // r e p in coordinate dello schermo
void frame3d(DC_ *d, RECT r, int style);
HFONT ui_font(void); extern u32 g_accent; HWND osu_active(void);
int utf16len(const WCHAR *);
WCHAR *gtext(HWND h); // testo di una finestra, da liberare
int dlg_key(HWND dlg, MSG *m);
void wtext(HDC d, const WCHAR *s, int n, RECT r, UINT f);
extern int g_sw, g_sh;
// ---- desktop
void ui_cmd(u32 op, u32 id, int x, int y, int w, int h, u32 fl, u32 arg, const char *t);
enum { U_CREATE = 1, U_DESTROY, U_TITLE, U_BUFFER, U_DAMAGE, U_MOVE, U_SHOW, U_CURSOR, U_RAISE, U_STATE, U_GRAB, U_WARP, U_FLASH, U_ALPHA };
enum { E_MOTION = 1, E_BUTTON, E_WHEEL, E_KEY, E_FOCUS, E_CONFIG, E_CLOSE, E_STATE, E_SCREEN };
enum { UF_NOFRAME = 1, UF_MENU = 2, UF_NOSIZE = 4, UF_NOMIN = 8, UF_NOMAX = 16, UF_TOPMOST = 32, UF_DIALOG = 64, UF_NOACT = 128 };
#define FR_T 30 // barra del titolo disegnata dal desktop
#define FR_B 1
#define MDI_T 24 // titolo e bordo dei documenti dentro la finestra
#define MDI_B 4
int mdi_bottone(Wnd *w, int x, int y); // HTCLOSE, HTMAXBUTTON o 0
void mdi_bottoni(Wnd *w); // li disegna
void mdi_trascina(Wnd *w, int ht);
HWND mdi_ingrandita(Wnd *cornice); // il documento ingrandito, se c'e'
int osu_lin(void); // la lingua scelta nel sistema: 0 italiano, 1 inglese, 2 francese, 3 portoghese, 4 spagnolo
#define osu_en() (osu_lin() == 1)
const WCHAR *osu_t(const WCHAR *it, const WCHAR *en); // il testo nella lingua scelta (tools/lingue)
const char *osu_ta(const char *it, const char *en);
#define T_(it, en) osu_t(L##it, L##en)
#define TA_(it, en) osu_ta(it, en)
RECT osu_work(void); void txt(HDC h, int x, int y, const WCHAR *s);
Icon *icon_px(int w, int h); void icon_draw(DC_ *d, Icon *i, int x, int y, int w, int h, int gray);
