//! Desktop di OS Universale: compositore a doppio buffer, finestre trascinabili,
//! barra superiore, dock, cursore e le applicazioni Esplora, Plancia e Processi.

use crate::console::{self, Console};
use crate::gfx::{Canvas, FONT_H, blend, rgb, text_width};
use crate::settings::{self, SETTINGS};
use crate::pic::{self, Pic};
use crate::ponte::{self, Ev, F_FIXED, F_FULL, F_NOFRAME, F_OVERRIDE, Msg};
use crate::finestre::{self, Surf, What};
use crate::{html, http, install, interrupts, launch, mouse, net, process, rtc, vfs};
use pc_keyboard::{DecodedKey, KeyCode};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub static DIRTY: AtomicBool = AtomicBool::new(true);
static GUI: Mutex<Option<Gui>> = Mutex::new(None);

const TOPBAR: i32 = 28;
const TITLE: i32 = 30;
const DOCK_H: i32 = 52;
const BTN_W: i32 = 112;
const ROW_H: i32 = 22;

const C_TOP: u32 = rgb(0x0E, 0x12, 0x1A);
const C_TEXT: u32 = rgb(0xE6, 0xE6, 0xE6);
const C_DIM: u32 = rgb(0x9A, 0xA4, 0xB2);
const C_TITLE_ON: u32 = rgb(0x26, 0x30, 0x42);
const C_TITLE_OFF: u32 = rgb(0x1C, 0x22, 0x2E);
const C_BORDER: u32 = rgb(0x3A, 0x46, 0x5C);
const C_PANEL: u32 = rgb(0x16, 0x1B, 0x25);
const C_SIDE: u32 = rgb(0x12, 0x16, 0x1F);
const C_CLOSE: u32 = rgb(0xFF, 0x5F, 0x57);
const C_WARN: u32 = rgb(0xFF, 0xC8, 0x57);
const C_ERR: u32 = rgb(0xFF, 0x6B, 0x6B);
const C_OK: u32 = rgb(0x6C, 0xD4, 0x8A);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Terminal,
    Files,
    Panel,
    Processes,
    Browser,
    Apps,
    /// Finestra di un'applicazione Linux o Windows.
    App,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Accent,
    Wallpaper,
    MouseSpeed,
    Clock,
    Keyboard,
    Launch(usize),
    PowerOff,
    InstallAsk,
    InstallYes,
    InstallNo,
    Update,
    Rollback,
    Reboot,
    Admin,
    Place(u8),
    Up,
    NewFolder,
    NewFile,
    Delete,
    Private,
    Row(usize),
    ClosePreview,
    NetSearch,
    NetAdd,
    NetLogin,
    Rename,
    AskField(usize),
    AskOk,
    AskCancel,
    BrBack,
    BrReload,
    BrHome,
    BrAddress,
    BrLink(usize),
    BrField(usize),
    BrSubmit(usize),
    BrUp,
    BrDown,
}

#[derive(Clone, Copy)]
struct Hit {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    a: Action,
}

struct Window {
    kind: Kind,
    title: String,
    x: i32,
    y: i32,
    /// Dimensioni del contenuto.
    cw: i32,
    ch: i32,
    /// Vuoto per le applicazioni: i loro pixel stanno nella memoria del server X.
    content: Canvas,
    xid: u32,
    flags: u32,
    parent: u32,
    visible: bool,
    hits: Vec<Hit>,
    stale: bool,
    /// Il programma l'ha mostrata (una finestra ridotta resta "mostrata").
    mapped: bool,
    /// Pixel delle finestre di /dev/finestra, trasparenza (bit 8: per pixel) e puntatore.
    surf: Option<Arc<Surf>>,
    alpha: u32,
    cursor: u32,
}

/// Opzioni oltre a quelle del ponte.
const F_NOMAX: u32 = 1 << 8;
const F_NOMIN: u32 = 1 << 9;

impl Window {
    fn frame(&self) -> bool {
        self.flags & (F_NOFRAME | F_FULL | F_OVERRIDE) == 0
    }
    fn w(&self) -> i32 {
        if self.frame() { self.cw + 2 } else { self.cw }
    }
    fn h(&self) -> i32 {
        if self.frame() { self.ch + TITLE + 1 } else { self.ch }
    }
    /// Angolo in alto a sinistra del contenuto.
    fn origin(&self) -> (i32, i32) {
        if self.frame() { (self.x + 1, self.y + TITLE) } else { (self.x, self.y) }
    }
    fn is_app(&self) -> bool {
        self.kind == Kind::App
    }
    /// Centri dei pulsanti "riduci" e "ingrandisci" (solo applicazioni).
    fn min_center(&self) -> (i32, i32) {
        (self.x + self.w() - 64, self.y + TITLE / 2)
    }
    fn max_center(&self) -> (i32, i32) {
        (self.x + self.w() - 42, self.y + TITLE / 2)
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w() && y < self.y + self.h()
    }
    fn close_center(&self) -> (i32, i32) {
        (self.x + self.w() - 20, self.y + TITLE / 2)
    }
}

struct Fb {
    base: *mut u8,
    w: usize,
    h: usize,
    pitch: usize,
    bpp: usize,
    shifts: (u8, u8, u8),
}

unsafe impl Send for Fb {}

struct FilesState {
    cwd: String,
    entries: Vec<vfs::VEntry>,
    selected: Option<usize>,
    last_click: (usize, u64),
    preview: Option<(String, Vec<String>)>,
    message: (String, u32),
    ask: Option<Ask>,
    scroll: usize,
    /// Cartella a cui si riferisce lo scorrimento.
    shown: String,
}

/// Una piccola domanda con una o due caselle, dentro Esplora.
struct Ask {
    what: AskKind,
    text: [String; 2],
    field: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AskKind {
    Rename,
    AddHost,
    Login,
}

struct PanelState {
    confirm: bool,
    message: (String, u32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Address,
    Field(usize),
}

struct BrowserState {
    address: String,
    focus: Option<Focus>,
    page: Option<html::Page>,
    scroll: usize,
    status: (String, u32),
    history: Vec<String>,
    current: String,
    pending: Option<(String, bool)>,
    loading: bool,
    secure: bool,
    /// Testo della pagina e indirizzo di base, per ridisegnarla quando arrivano le immagini.
    source: Option<(String, http::Url)>,
    pics: Vec<(String, Pic)>,
    want_pics: bool,
}

/// Spostamento o ridimensionamento di un'applicazione.
#[derive(Clone, Copy)]
struct AppDrag {
    xid: u32,
    /// 0 = sposta; altrimenti i lati che si muovono: 1 sinistra, 2 destra, 4 alto, 8 basso.
    edges: u8,
    mx: i32,
    my: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct DockItem {
    x: i32,
    w: i32,
    win: usize,
    label: String,
}

pub struct Gui {
    fb: Fb,
    back: Canvas,
    wallpaper: Canvas,
    wallpaper_style: usize,
    windows: Vec<Window>,
    order: Vec<usize>,
    mx: i32,
    my: i32,
    buttons: (bool, bool, bool),
    drag: Option<(usize, i32, i32)>,
    app_drag: Option<AppDrag>,
    /// Un tasto del mouse e' stato premuto dentro un'applicazione: tutto va a lei fino al rilascio.
    app_grab: bool,
    /// Il puntatore dell'applicazione e' "parcheggiato" fuori.
    parked: bool,
    xfocus: u32,
    /// Finestra di /dev/finestra che ha catturato il mouse, e quella sotto il puntatore.
    cap: u32,
    over: u32,
    cursor_img: (u32, [u32; 24], [u32; 24]),
    title_click: (usize, u64),
    keys: crate::keyboard::Raw,
    damage: Option<(i32, i32, i32, i32)>,
    cursor_at: (i32, i32),
    hover: usize,
    todo: Vec<Vec<String>>,
    /// 1 = spegnere, 2 = riavviare (fuori dal blocco del desktop).
    power: u8,
    toast: (String, u64),
    decoder: mouse::Decoder,
    last_second: u64,
    last_render: u64,
    mouse_ok: bool,
    files: FilesState,
    panel: PanelState,
    browser: BrowserState,
}

fn wallpaper(w: usize, h: usize, style: usize) -> Canvas {
    let mut c = Canvas::new(w, h, 0);
    let (a, b, glow1, glow2) = match style {
        1 => ((0x06, 0x08, 0x10), (0x10, 0x16, 0x26), rgb(0x30, 0x50, 0x90), rgb(0x20, 0x30, 0x60)),
        2 => ((0x2A, 0x10, 0x30), (0x60, 0x28, 0x30), rgb(0xFF, 0x9A, 0x50), rgb(0xD0, 0x50, 0x90)),
        _ => ((0x0B, 0x10, 0x24), (0x35, 0x22, 0x64), rgb(0x5A, 0xB4, 0xFF), rgb(0xB0, 0x6C, 0xFF)),
    };
    for y in 0..h {
        for x in 0..w {
            let t = ((x * 255 / w.max(1)) + (y * 255 / h.max(1))) / 2;
            let m = |p: u32, q: u32| p + (q.saturating_sub(p)) * t as u32 / 255;
            c.px[y * w + x] = (m(a.0, b.0) << 16) | (m(a.1, b.1) << 8) | m(a.2, b.2);
        }
    }
    let circles = [(w as i32 * 3 / 4, h as i32 / 3, h as i32 / 3, glow1), (w as i32 / 5, h as i32 * 3 / 4, h as i32 / 4, glow2)];
    for (cx, cy, r, col) in circles {
        for y in (cy - r).max(0)..(cy + r).min(h as i32) {
            for x in (cx - r).max(0)..(cx + r).min(w as i32) {
                let d2 = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                if d2 < r * r {
                    let al = (40 * (r * r - d2) / (r * r)) as u32;
                    let i = y as usize * w + x as usize;
                    c.px[i] = blend(c.px[i], col, al);
                }
            }
        }
    }
    c
}

pub fn start(fb: &limine::framebuffer::Framebuffer, mouse_ok: bool) -> bool {
    let (w, h) = (fb.width as usize, fb.height as usize);
    let need = w * h * 4 * 2 + 3 * 1024 * 1024;
    if fb.bpp < 24 || crate::memory::heap_free() < need || w < 800 || h < 600 {
        return false;
    }
    settings::load();
    let (wi, hi) = (w as i32, h as i32);
    let avail_h = hi - TOPBAR - DOCK_H - TITLE - 24;
    let fw = (wi / 2 - 40).clamp(520, 660);
    let pw = (wi - fw - 3 * 24).clamp(480, 600);
    let mk = |kind, title: &str, x, y, cw: i32, ch: i32, visible| Window {
        kind,
        title: String::from(title),
        x,
        y,
        cw,
        ch,
        xid: 0,
        flags: 0,
        parent: 0,
        content: Canvas::new(cw as usize, ch as usize, C_PANEL),
        visible,
        hits: Vec::new(),
        stale: true,
        mapped: true,
        surf: None,
        alpha: 255,
        cursor: 0,
    };
    let windows = alloc::vec![
        mk(Kind::Processes, "Processi", wi - 600, TOPBAR + 60, 540, 330, false),
        mk(Kind::Terminal, "Terminale", 60, TOPBAR + 40, (wi - 140).min(780), avail_h.min(460), false),
        mk(Kind::Files, "Esplora", 24, TOPBAR + 16, fw, avail_h.min(470), true),
        mk(Kind::Panel, "Plancia", wi - pw - 26, TOPBAR + 16, pw, avail_h.min(600), true),
        mk(Kind::Browser, "Navigatore", 40, TOPBAR + 12, (wi - 80).min(980), (avail_h + 10).min(680), false),
        mk(Kind::Apps, "Applicazioni", (wi - 620) / 2, TOPBAR + 50, 620, avail_h.min(430), false),
    ];
    let style = SETTINGS.lock().wallpaper;
    let mut g = Gui {
        fb: Fb {
            base: fb.address() as *mut u8,
            w,
            h,
            pitch: fb.pitch as usize,
            bpp: fb.bpp as usize / 8,
            shifts: (fb.red_mask_shift, fb.green_mask_shift, fb.blue_mask_shift),
        },
        back: Canvas::new(w, h, 0),
        wallpaper: wallpaper(w, h, style),
        wallpaper_style: style,
        windows,
        order: alloc::vec![5, 4, 0, 1, 2, 3],
        mx: wi / 2,
        my: hi / 2,
        buttons: (false, false, false),
        drag: None,
        app_drag: None,
        app_grab: false,
        parked: true,
        xfocus: 0,
        cap: 0,
        over: 0,
        cursor_img: (0, [0; 24], [0; 24]),
        title_click: (usize::MAX, 0),
        keys: crate::keyboard::Raw::new(),
        damage: None,
        cursor_at: (0, 0),
        hover: usize::MAX,
        todo: Vec::new(),
        power: 0,
        toast: (String::new(), 0),
        decoder: mouse::Decoder::new(),
        last_second: u64::MAX,
        last_render: 0,
        mouse_ok,
        files: FilesState { cwd: String::from("/dati"), entries: Vec::new(), selected: None, last_click: (usize::MAX, 0), preview: None, message: (String::new(), C_DIM), ask: None, scroll: 0, shown: String::new() },
        panel: PanelState { confirm: false, message: (String::new(), C_DIM) },
        browser: BrowserState {
            address: String::new(),
            focus: None,
            page: None,
            scroll: 0,
            status: (String::new(), C_DIM),
            history: Vec::new(),
            current: String::new(),
            pending: Some((String::from(HOME), false)),
            loading: false,
            secure: false,
            source: None,
            pics: Vec::new(),
            want_pics: false,
        },
    };
    g.files_refresh();
    g.windows[1].content.fill(0, 0, 10_000, 10_000, rgb(0x10, 0x14, 0x1C));
    let term = &mut g.windows[1].content;
    let con = Console::with_buffer(term.px.as_mut_ptr() as *mut u8, term.w, term.h, term.w * 4);
    without_interrupts(|| {
        *console::CONSOLE.lock() = Some(con);
        *GUI.lock() = Some(g);
    });
    DIRTY.store(true, Ordering::Release);
    launch::set_screen(w, h);
    without_interrupts(|| *finestre::SCREEN.lock() = (w as i32, h as i32));
    true
}

// ---------------- piccoli componenti ----------------

fn chip(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, label: &str, a: Action) -> i32 {
    let acc = settings::accent();
    let w = text_width(label) + 12;
    c.round_rect(x, y - 2, w, 20, 6, blend(C_PANEL, acc, 60));
    c.text(x + 6, y, label, acc);
    hits.push(Hit { x, y: y - 2, w, h: 20, a });
    w
}

fn button(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, label: &str, a: Action, primary: bool) -> i32 {
    let acc = settings::accent();
    let w = text_width(label) + 20;
    if primary {
        c.round_rect(x, y, w, 26, 6, acc);
        c.text(x + 10, y + 5, label, rgb(0x0C, 0x10, 0x18));
    } else {
        c.round_rect(x, y, w, 26, 6, C_BORDER);
        c.round_rect(x + 1, y + 1, w - 2, 24, 5, C_TITLE_OFF);
        c.text(x + 10, y + 5, label, C_TEXT);
    }
    hits.push(Hit { x, y, w, h: 26, a });
    w
}

/// Scrive una frase che va a capo da sola; le parti con un'azione diventano "chip" cliccabili.
fn sentence(c: &mut Canvas, hits: &mut Vec<Hit>, x0: i32, mut y: i32, maxw: i32, parts: &[(&str, Option<Action>)], color: u32) -> i32 {
    let mut x = x0;
    for (idx, (text, act)) in parts.iter().enumerate() {
        // Spazio tra un pezzo e l'altro, tranne prima della punteggiatura.
        if idx > 0 && x > x0 && !text.starts_with(['.', ',', ':', ';', ')']) {
            x += text_width(" ");
        }
        match act {
            Some(a) => {
                let w = text_width(text) + 12;
                if x + w > x0 + maxw {
                    x = x0;
                    y += 24;
                }
                x += chip(c, hits, x, y, text, *a);
            }
            None => {
                for (i, word) in text.split(' ').enumerate() {
                    let piece = if i == 0 { String::from(word) } else { format!(" {word}") };
                    let w = text_width(&piece);
                    if x + w > x0 + maxw && x > x0 {
                        x = x0;
                        y += 24;
                        let t = word;
                        x += c.text(x, y, t, color);
                        continue;
                    }
                    x += c.text(x, y, &piece, color);
                }
            }
        }
    }
    y + 24
}

fn heading(c: &mut Canvas, x: i32, y: i32, t: &str) -> i32 {
    c.text(x, y, t, settings::accent());
    c.fill(x, y + 19, c.w as i32 - 2 * x, 1, C_BORDER);
    y + 28
}

fn human(n: u64) -> String {
    if n >= 1 << 30 {
        format!("{}.{} GB", n >> 30, ((n % (1 << 30)) * 10) >> 30)
    } else if n >= 1 << 20 {
        format!("{} MB", n >> 20)
    } else if n >= 1024 {
        format!("{} KB", n >> 10)
    } else {
        format!("{n} byte")
    }
}

// ---------------- Plancia ----------------

fn draw_panel(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState) {
    hits.clear();
    c.fill(0, 0, c.w as i32, c.h as i32, C_PANEL);
    let maxw = c.w as i32 - 40;
    let x = 20;
    c.text(x, 14, "Tocca le parole colorate per cambiarle.", C_DIM);
    let mut y = 44;
    let s = SETTINGS.lock();
    let (acc, wall, speed, clock) = (settings::ACCENTS[s.accent].0, settings::WALLPAPERS[s.wallpaper], settings::SPEEDS[s.mouse_speed].0, s.real_clock);
    let kbd = settings::KEYBOARDS[s.keyboard];
    drop(s);
    y = heading(c, x, y, "Aspetto");
    y = sentence(c, hits, x, y, maxw, &[("Il colore principale e'", None), (acc, Some(Action::Accent)), ("e lo sfondo e'", None), (wall, Some(Action::Wallpaper)), (".", None)], C_TEXT);
    y = sentence(c, hits, x, y, maxw, &[("Il puntatore si muove a velocita'", None), (speed, Some(Action::MouseSpeed)), ("e in alto vedo", None), (if clock { "l'ora esatta" } else { "da quanto e' acceso" }, Some(Action::Clock)), (". La tastiera e'", None), (kbd, Some(Action::Keyboard)), (".", None)], C_TEXT);
    y += 6;

    let (installed, cred, sys_use, data_use) = vfs::with(|v| {
        (v.installed, v.cred, v.system.as_ref().and_then(|f| f.usage().ok()), v.data.as_ref().map(|d| (d.total_bytes(), d.total_bytes() - d.free_bytes())))
    });
    y = heading(c, x, y, "Disco");
    if installed {
        let d = install::target_disk();
        let name = d.as_ref().map(|d| d.model.clone()).unwrap_or_default();
        y = sentence(c, hits, x, y, maxw, &[("Il sistema e' installato sul disco", None), (&name, None), (".", None)], C_TEXT);
        if let Some((text, pct)) = install::progress_text() {
            c.text(x, y, &text, if pct == 0 { C_ERR } else { C_TEXT });
            y += 22;
            c.round_rect(x, y, maxw, 10, 5, C_BORDER);
            c.round_rect(x, y, (maxw * pct as i32 / 100).max(10), 10, 5, settings::accent());
            y += 22;
        }
    } else {
        y = sentence(c, hits, x, y, maxw, &[("Il sistema sta girando dal CD: cio' che salvi resta in memoria e si perde allo spegnimento.", None)], C_WARN);
        match install::target_disk() {
            Some(d) => {
                let size = human(d.sectors * 512);
                if let Some((text, pct)) = install::progress_text() {
                    let color = if pct == 0 { C_ERR } else if pct == 100 { C_OK } else { C_TEXT };
                    c.text(x, y, &text, color);
                    y += 22;
                    if pct > 0 && pct < 100 {
                        c.round_rect(x, y, maxw, 10, 5, C_BORDER);
                        c.round_rect(x, y, (maxw * pct as i32 / 100).max(10), 10, 5, settings::accent());
                        y += 22;
                    }
                    if pct == 100 {
                        button(c, hits, x, y, "Riavvia ora", Action::Reboot, true);
                        y += 34;
                    }
                } else if st.confirm {
                    y = sentence(c, hits, x, y, maxw, &[("Tutto il contenuto del disco verra' cancellato. Sei sicuro?", None)], C_WARN);
                    let bw = button(c, hits, x, y, "Si', installa", Action::InstallYes, true);
                    button(c, hits, x + bw + 10, y, "Annulla", Action::InstallNo, false);
                    y += 34;
                } else {
                    y = sentence(c, hits, x, y, maxw, &[("Ho trovato il disco", None), (&d.model, None), ("da", None), (&size, None), (": avvio, sistema (con journaling e permessi), dati exFAT da usare anche con gli altri sistemi e applicazioni.", None)], C_TEXT);
                    button(c, hits, x, y, "Installa su questo disco", Action::InstallAsk, true);
                    y += 34;
                }
            }
            None => y = sentence(c, hits, x, y, maxw, &[("Non vedo dischi su cui installare. Aggiungi alla VM un disco (SATA, NVMe, SCSI, SAS o IDE) di almeno 8 GB.", None)], C_DIM),
        }
    }
    if let Some((t, u)) = sys_use {
        y = sentence(c, hits, x, y, maxw, &[(&format!("Sistema: {} usati su {}.", human(u), human(t)), None)], C_DIM);
    }
    if let Some((t, u)) = data_use {
        y = sentence(c, hits, x, y, maxw, &[(&format!("Dati condivisi (exFAT): {} usati su {}.", human(u), human(t)), None)], C_DIM);
    }
    y += 6;

    y = heading(c, x, y, "Aggiornamenti");
    match install::read_slots() {
        Some(sl) if installed => {
            let booted = install::BOOT_SLOT.lock().unwrap_or(sl.active);
            let (cur, other, other_slot) = if booted == 'a' { (&sl.a, &sl.b, 'B') } else { (&sl.b, &sl.a, 'A') };
            y = sentence(c, hits, x, y, maxw, &[(&format!("Stai usando la versione {cur} (slot {}). Nell'altro slot c'e' la {other}.", booted.to_ascii_uppercase()), None)], C_TEXT);
            let cdv = install::cd_version();
            let mut bx = x;
            match cdv {
                Some(v) if &v != cur => {
                    y = sentence(c, hits, x, y, maxw, &[(&format!("Nel CD c'e' la versione {v}: la installo nello slot {other_slot} senza toccare i tuoi file."), None)], C_TEXT);
                    bx += button(c, hits, bx, y, "Aggiorna ora", Action::Update, true) + 10;
                }
                _ => y = sentence(c, hits, x, y, maxw, &[("Inserisci un CD con una nuova versione per aggiornare.", None)], C_DIM),
            }
            bx += button(c, hits, bx, y, "Usa l'altro slot", Action::Rollback, false) + 10;
            let _ = bx;
            y += 34;
        }
        _ => y = sentence(c, hits, x, y, maxw, &[("Gli aggiornamenti senza reinstallare funzionano dopo l'installazione: ogni versione nuova va nello slot libero e puoi sempre tornare indietro.", None)], C_DIM),
    }
    y += 6;
    y = heading(c, x, y, "Rete");
    match net::status() {
        Some(n) if !n.link => y = sentence(c, hits, x, y, maxw, &[("La scheda", None), (&n.nic, None), ("non ha il cavo collegato: controlla la rete nelle impostazioni della VM.", None)], C_WARN),
        Some(n) => match n.ip {
            Some(ip) => y = sentence(c, hits, x, y, maxw, &[(&format!("Sono in rete con l'indirizzo {} tramite {}.", ip.address(), n.nic), None)], C_TEXT),
            None => y = sentence(c, hits, x, y, maxw, &[("Chiedo un indirizzo alla rete (DHCP)...", None)], C_DIM),
        },
        None => y = sentence(c, hits, x, y, maxw, &[("Non ho trovato una scheda di rete compatibile: nella VM scegli Intel PRO/1000 (e1000).", None)], C_DIM),
    }
    y += 6;
    y = heading(c, x, y, "Sicurezza");
    let who = if cred.uid == 0 { "amministratore" } else { "utente" };
    y = sentence(c, hits, x, y, maxw, &[("Stai lavorando come", None), (who, Some(Action::Admin)), (if cred.uid == 0 { ": puoi modificare tutto, anche i file di sistema." } else { ": i file di sistema sono protetti." }, None)], if cred.uid == 0 { C_WARN } else { C_TEXT });
    y += 6;
    let bw = button(c, hits, x, y, "Spegni", Action::PowerOff, false);
    button(c, hits, x + bw + 10, y, "Riavvia", Action::Reboot, false);
    y += 34;
    if !st.message.0.is_empty() {
        sentence(c, hits, x, y + 4, maxw, &[(&st.message.0, None)], st.message.1);
    }
}

// ---------------- Esplora ----------------

const PLACES: [(&str, &str, &str); 5] = [("Dati", "/dati", "exFAT, condivisa"), ("Sistema", "/sistema", "UFS, con permessi"), ("Avvio", "/avvio", "FAT, sola lettura"), ("CD", "/cd", "ISO, sola lettura"), ("Rete", "/rete", "altri computer")];

fn draw_files(c: &mut Canvas, hits: &mut Vec<Hit>, st: &FilesState) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL);
    // Barra laterale con i luoghi.
    c.fill(0, 0, 150, h, C_SIDE);
    let mut y = 12;
    for (i, (name, path, desc)) in PLACES.iter().enumerate() {
        let mounted = vfs::with(|v| match i {
            0 => v.data.is_some(),
            1 => v.system.is_some(),
            2 => v.boot.is_some(),
            3 => v.cd.is_some(),
            _ => true,
        });
        if !mounted {
            continue;
        }
        let active = st.cwd.starts_with(path);
        if active {
            c.round_rect(6, y - 4, 138, 42, 6, blend(C_SIDE, acc, 50));
        }
        c.text(16, y, name, if active { acc } else { C_TEXT });
        c.text(16, y + 18, desc, C_DIM);
        hits.push(Hit { x: 6, y: y - 4, w: 138, h: 42, a: Action::Place(i as u8) });
        y += 50;
    }
    // Barra degli strumenti.
    let x0 = 162;
    let mut bx = x0;
    bx += button(c, hits, bx, 8, "Su", Action::Up, false) + 8;
    if st.preview.is_some() {
        button(c, hits, bx, 8, "Chiudi", Action::ClosePreview, false);
    } else if st.cwd == "/rete" {
        bx += button(c, hits, bx, 8, "Cerca computer", Action::NetSearch, false) + 8;
        button(c, hits, bx, 8, "Aggiungi computer", Action::NetAdd, false);
    } else if vfs::parent(&st.cwd) == "/rete" {
        button(c, hits, bx, 8, "Accedi con nome e password", Action::NetLogin, false);
    } else {
        bx += button(c, hits, bx, 8, "+ Cartella", Action::NewFolder, false) + 8;
        bx += button(c, hits, bx, 8, "+ File", Action::NewFile, false) + 8;
        bx += button(c, hits, bx, 8, "Rinomina", Action::Rename, false) + 8;
        bx += button(c, hits, bx, 8, "Elimina", Action::Delete, false) + 8;
        if st.cwd.starts_with("/sistema") {
            button(c, hits, bx, 8, "Privato", Action::Private, false);
        }
    }
    c.text(x0, 44, &st.cwd, C_DIM);
    c.fill(x0, 64, w - x0 - 12, 1, C_BORDER);
    let list_top = 72;
    let list_bottom = h - 28;
    if let Some((name, lines)) = &st.preview {
        c.text(x0, list_top, name, acc);
        for (i, l) in lines.iter().enumerate() {
            let yy = list_top + 24 + i as i32 * 18;
            if yy > list_bottom - 18 {
                break;
            }
            c.text(x0, yy, l, C_TEXT);
        }
    } else {
        let show_perm = st.cwd.starts_with("/sistema");
        let rows = ((list_bottom - list_top) / ROW_H).max(1) as usize;
        if st.entries.len() > rows {
            // Barra di scorrimento.
            let full = list_bottom - list_top;
            let bh = (full * rows as i32 / st.entries.len() as i32).max(24);
            let by = (full - bh) * st.scroll as i32 / (st.entries.len() - rows) as i32;
            c.round_rect(w - 9, list_top + by, 5, bh, 2, C_BORDER);
        }
        for (i, e) in st.entries.iter().enumerate().skip(st.scroll).take(rows) {
            let yy = list_top + (i - st.scroll) as i32 * ROW_H;
            if st.selected == Some(i) {
                c.round_rect(x0 - 4, yy - 2, w - x0 - 8, ROW_H, 4, blend(C_PANEL, acc, 60));
            }
            // Icona: cartella o foglio.
            if e.is_dir {
                c.fill(x0, yy + 4, 8, 3, rgb(0xE8, 0xB8, 0x4A));
                c.fill(x0, yy + 6, 16, 11, rgb(0xE8, 0xB8, 0x4A));
            } else {
                c.fill(x0 + 2, yy + 2, 12, 15, rgb(0xC8, 0xD0, 0xDC));
                c.fill(x0 + 4, yy + 7, 8, 1, rgb(0x70, 0x78, 0x88));
                c.fill(x0 + 4, yy + 10, 8, 1, rgb(0x70, 0x78, 0x88));
            }
            c.text(x0 + 24, yy + 2, &e.name, C_TEXT);
            let right = if show_perm {
                format!("{}  {:<8} {:>8}", e.perm.clone().unwrap_or_default(), vfs::user_name(e.owner.unwrap_or(0)), if e.is_dir { String::new() } else { human(e.size) })
            } else if e.is_dir {
                String::from("cartella")
            } else {
                human(e.size)
            };
            let rw = text_width(&right);
            c.text(w - 16 - rw, yy + 2, &right, C_DIM);
            hits.push(Hit { x: x0 - 4, y: yy - 2, w: w - x0 - 8, h: ROW_H, a: Action::Row(i) });
        }
        if st.entries.is_empty() {
            c.text(x0, list_top, if st.cwd == "/rete" { "Nessun computer: premi Cerca, oppure Aggiungi per scriverne il nome o l'indirizzo." } else { "Questa cartella e' vuota." }, C_DIM);
        }
    }
    if let Some(a) = &st.ask {
        let (title, labels): (&str, &[&str]) = match a.what {
            AskKind::Rename => ("Nuovo nome", &["Nome"]),
            AskKind::AddHost => ("Aggiungi un computer", &["Nome o indirizzo IP"]),
            AskKind::Login => ("Accedi al computer", &["Nome utente", "Password"]),
        };
        let bh = 84 + labels.len() as i32 * 34;
        let (bw, bx, by) = ((w - x0 - 40).min(460), x0 + 8, list_top + 16);
        hits.clear();
        hits.push(Hit { x: 0, y: 0, w, h, a: Action::AskField(a.field) });
        c.round_rect(bx - 1, by - 1, bw + 2, bh + 2, 8, C_BORDER);
        c.round_rect(bx, by, bw, bh, 8, C_SIDE);
        c.text(bx + 14, by + 10, title, acc);
        for (i, l) in labels.iter().enumerate() {
            let fy = by + 36 + i as i32 * 34;
            c.text(bx + 14, fy + 5, l, C_DIM);
            let fx = bx + 178;
            c.round_rect(fx, fy, bw - 192, 28, 4, if a.field == i { acc } else { C_BORDER });
            c.round_rect(fx + 1, fy + 1, bw - 194, 26, 4, C_PANEL);
            let t: String = if a.what == AskKind::Login && i == 1 { a.text[1].chars().map(|_| '*').collect() } else { a.text[i].clone() };
            let t = tail(&t, ((bw - 210) / crate::gfx::FONT_W as i32) as usize);
            c.text(fx + 7, fy + 5, &if a.field == i { format!("{t}_") } else { t }, C_TEXT);
            hits.push(Hit { x: fx, y: fy, w: bw - 192, h: 28, a: Action::AskField(i) });
        }
        let bw2 = button(c, hits, bx + 14, by + bh - 38, "Conferma", Action::AskOk, true);
        button(c, hits, bx + 22 + bw2, by + bh - 38, "Annulla", Action::AskCancel, false);
    }
    c.fill(150, h - 26, w - 150, 1, C_BORDER);
    let status = if st.message.0.is_empty() { format!("{} elementi. Doppio clic per aprire.", st.entries.len()) } else { st.message.0.clone() };
    c.text(x0, h - 21, &status, if st.message.0.is_empty() { C_DIM } else { st.message.1 });
}

fn draw_processes(c: &mut Canvas) {
    c.fill(0, 0, c.w as i32, c.h as i32, C_PANEL);
    c.text(16, 10, "PID   NOME             STATO          CPU s   MEMORIA", settings::accent());
    c.fill(16, 30, c.w as i32 - 32, 1, C_BORDER);
    let mut l = process::list();
    l.sort_by(|a, b| b.cpu_ms.cmp(&a.cpu_ms));
    let rows: Vec<String> = l
        .iter()
        .map(|p| format!("{:<5} {:<16} {:<13} {:>4}.{} {:>6} MiB", p.pid, p.name.chars().take(16).collect::<String>(), p.state, p.cpu_ms / 1000, p.cpu_ms / 100 % 10, p.mem_kb / 1024))
        .collect();
    let switches = process::SWITCHES.load(Ordering::Relaxed);
    for (i, r) in rows.iter().take(((c.h as i32 - 70) / 19).max(1) as usize).enumerate() {
        c.text(16, 38 + i as i32 * 19, r, C_TEXT);
    }
    let foot = format!("Cambi di contesto: {}   Acceso da {} s", switches, interrupts::uptime_ms() / 1000);
    c.text(16, c.h as i32 - 26, &foot, C_DIM);
}

const CURSOR: [&str; 19] = [
    "X", "XX", "X.X", "X..X", "X...X", "X....X", "X.....X", "X......X", "X.......X", "X........X",
    "X.........X", "X..........X", "X......XXXXX", "X...X..X", "X..XX..X", "X.X  X..X", "XX   X..X", "      X..X", "       XX",
];

/// Puntatori diversi dalla freccia: 24 righe da 24 bit con il centro in (12, 12), tratto e contorno.
fn cursor_image(shape: u32) -> ([u32; 24], [u32; 24]) {
    let mut a = [0u32; 24];
    let mut put = |x: i32, y: i32| {
        if (0..24).contains(&x) && (0..24).contains(&y) {
            a[y as usize] |= 1 << x;
        }
    };
    // Doppia freccia lungo (dx, dy).
    let mut arrows = |dx: i32, dy: i32| {
        let n = if dx != 0 && dy != 0 { 6 } else { 8 };
        for i in -n..=n {
            put(12 + i * dx, 12 + i * dy);
            if dx != 0 && dy != 0 {
                put(13 + i * dx, 12 + i * dy);
            }
        }
        for s in [-1, 1] {
            for k in 1..=4 {
                if dx != 0 && dy != 0 {
                    put(12 + s * n * dx - s * dx * k, 12 + s * n * dy);
                    put(12 + s * n * dx, 12 + s * n * dy - s * dy * k);
                } else {
                    for o in -k..=k {
                        put(12 + (s * (n - k)) * dx + o * dy, 12 + (s * (n - k)) * dy + o * dx);
                    }
                }
            }
        }
    };
    match shape {
        5 => arrows(1, 1),
        6 => arrows(1, -1),
        7 => arrows(1, 0),
        8 => arrows(0, 1),
        9 => {
            arrows(1, 0);
            arrows(0, 1);
        }
        1 => {
            for y in 4..=20 {
                put(12, y);
            }
            for x in [9, 10, 14, 15] {
                put(x, 3);
                put(x, 21);
            }
            for x in [11, 13] {
                put(x, 4);
                put(x, 20);
            }
        }
        2 => {
            // Clessidra.
            for x in 6..=18 {
                for y in [3, 4, 20, 21] {
                    put(x, y);
                }
            }
            for k in 0..=5 {
                for (x, y) in [(7 + k, 5 + k), (17 - k, 5 + k), (7 + k, 19 - k), (17 - k, 19 - k)] {
                    put(x, y);
                    put(x, y + if y < 12 { 1 } else { -1 });
                }
                for x in 12 - k..=12 + k {
                    if k < 4 {
                        put(x, 15 + k);
                    }
                }
            }
        }
        3 => {
            for i in 3..=21 {
                put(i, 12);
                put(12, i);
            }
        }
        10 => {
            for y in -9..=9i32 {
                for x in -9..=9i32 {
                    let d = x * x + y * y;
                    if (50..=84).contains(&d) || d < 60 && (x - y).abs() <= 1 {
                        put(12 + x, 12 + y);
                    }
                }
            }
        }
        11 => {
            // Mano: la punta dell'indice e' il punto attivo.
            const HAND: [&str; 12] = ["XX", "XX", "XX", "XX", "XXXX", "XXXXXX", "XXXXXXXX", "XXXXXXXX", "XXXXXXXX", "XXXXXXXX", " XXXXXX", " XXXXXX"];
            for (y, r) in HAND.iter().enumerate() {
                for (x, c) in r.bytes().enumerate() {
                    if c == b'X' {
                        put(12 + x as i32, 12 + y as i32);
                    }
                }
            }
            for (x, y) in [(11, 18), (10, 18), (11, 19), (10, 17), (9, 17), (11, 20)] {
                put(x, y);
            }
        }
        255 => {}
        _ => arrows(0, 1),
    }
    let mut e = [0u32; 24];
    for y in 0..24usize {
        for k in y.saturating_sub(1)..=(y + 1).min(23) {
            e[y] |= a[k] | a[k] << 1 | a[k] >> 1;
        }
    }
    (a, e)
}

impl Gui {
    fn dock_items(&self) -> Vec<DockItem> {
        let native = [(Kind::Apps, "Applicazioni"), (Kind::Files, "Esplora"), (Kind::Panel, "Plancia"), (Kind::Terminal, "Terminale"), (Kind::Browser, "Navigatore"), (Kind::Processes, "Processi")];
        let mut v: Vec<DockItem> = native.iter().map(|(k, l)| DockItem { x: 0, w: 0, win: self.index_of(*k), label: String::from(*l) }).collect();
        for (i, w) in self.windows.iter().enumerate() {
            if w.is_app() && w.xid != 0 && w.mapped && w.flags & F_OVERRIDE == 0 && !self.windows.iter().any(|p| p.xid != 0 && p.xid == w.parent) {
                v.push(DockItem { x: 0, w: 0, win: i, label: w.title.clone() });
            }
        }
        let n = v.len() as i32;
        let bw = BTN_W.min((self.fb.w as i32 - 40) / n - 6).max(30);
        let mut x = (self.fb.w as i32 - n * (bw + 6) + 6) / 2;
        for d in v.iter_mut() {
            (d.x, d.w) = (x, bw);
            x += bw + 6;
        }
        v
    }

    /// Chiede di aprire un'applicazione (parte appena il desktop e' libero).
    fn open(&mut self, name: &str, cmd: Vec<String>) {
        if launch::apps_version().is_none() {
            self.toast = (String::from("Le applicazioni non sono installate: servono il CD completo o l'installazione su disco."), interrupts::uptime_ms() + 7000);
        } else {
            self.toast = (format!("Avvio {name}..."), interrupts::uptime_ms() + 9000);
            self.todo.push(cmd);
        }
        DIRTY.store(true, Ordering::Release);
    }

    fn app(&self, xid: u32) -> Option<usize> {
        self.windows.iter().position(|w| w.xid == xid && xid != 0)
    }

    /// La finestra in primo piano (menu e suggerimenti esclusi).
    fn top(&self) -> Option<usize> {
        self.order.iter().rev().copied().find(|&i| self.windows[i].visible && self.windows[i].flags & F_OVERRIDE == 0)
    }

    fn fullscreen(&self) -> bool {
        self.top().map(|i| self.windows[i].flags & F_FULL != 0).unwrap_or(false)
    }

    fn window_at(&self, x: i32, y: i32) -> Option<usize> {
        self.order.iter().rev().copied().find(|&i| self.windows[i].visible && self.windows[i].contains(x, y))
    }

    /// Comunica alle applicazioni quale finestra ha la tastiera.
    fn sync_focus(&mut self) {
        let id = self.top().map(|i| self.windows[i].xid).unwrap_or(0);
        if id != self.xfocus {
            let old = core::mem::replace(&mut self.xfocus, id);
            if finestre::mine(old) {
                finestre::send(old, finestre::E_FOCUS, 0, 0, 0, 0, 0);
            }
            if finestre::mine(id) {
                finestre::send(id, finestre::E_FOCUS, 0, 0, 1, 0, 0);
            }
            ponte::send(Ev::Focus(if finestre::mine(id) { 0 } else { id }));
        }
    }

    fn app_messages(&mut self) {
        for m in ponte::take() {
            match m {
                Msg::Ready => {
                    self.xfocus = 0;
                    ponte::send(Ev::Keyboard(SETTINGS.lock().keyboard as i32));
                }
                Msg::Closed => {
                    for i in 0..self.windows.len() {
                        if self.windows[i].is_app() && !finestre::mine(self.windows[i].xid) {
                            self.forget(i);
                        }
                    }
                    if !finestre::mine(self.xfocus) {
                        self.xfocus = 0;
                    }
                    (self.app_grab, self.app_drag, self.parked) = (false, None, true);
                }
                Msg::Win { id, x, y, w, h, flags, parent } => {
                    let i = match self.app(id) {
                        Some(i) => i,
                        None => {
                            let i = self.new_app(id, flags, parent);
                            self.toast.1 = 0;
                            self.raise(i);
                            i
                        }
                    };
                    let win = &mut self.windows[i];
                    (win.flags, win.parent, win.cw, win.ch) = (flags, parent, w, h);
                    (win.x, win.y) = if win.frame() { (x - 1, y - TITLE) } else { (x, y) };
                }
                Msg::Gone(id) => {
                    if let Some(i) = self.app(id) {
                        self.forget(i);
                    }
                }
                Msg::Title(id, t) => {
                    if let Some(i) = self.app(id) {
                        self.windows[i].title = t.replace(['\u{2013}', '\u{2014}'], "-").replace('\u{2019}', "'");
                    }
                }
                Msg::Activate(id) => {
                    if let Some(i) = self.app(id) {
                        self.windows[i].visible = true;
                        self.raise(i);
                    }
                }
                Msg::Damage(x, y, w, h) => {
                    self.damage((x, y, x + w, y + h));
                }
                Msg::Drag(id, dir) => {
                    if self.buttons.0 && dir <= 8 {
                        let edges = [5u8, 4, 6, 2, 10, 8, 9, 1, 0][dir as usize];
                        self.start_drag(id, edges);
                        self.app_grab = false;
                    }
                }
            }
        }
    }

    fn new_app(&mut self, id: u32, flags: u32, parent: u32) -> usize {
        let nw = Window {
            kind: Kind::App, title: String::new(), x: 0, y: 0, cw: 0, ch: 0, content: Canvas::new(0, 0, 0), xid: id, flags, parent,
            visible: true, hits: Vec::new(), stale: false, mapped: true, surf: None, alpha: 255, cursor: 0,
        };
        match self.windows.iter().position(|w| w.is_app() && w.xid == 0) {
            Some(i) => {
                self.windows[i] = nw;
                i
            }
            None => {
                self.windows.push(nw);
                self.windows.len() - 1
            }
        }
    }

    fn damage(&mut self, r: (i32, i32, i32, i32)) {
        self.damage = Some(match self.damage {
            Some(d) => (d.0.min(r.0), d.1.min(r.1), d.2.max(r.2), d.3.max(r.3)),
            None => r,
        });
    }

    /// Posizione e opzioni di una finestra di /dev/finestra.
    fn place(&mut self, i: usize, r: &finestre::Rect, flags: u32, max: bool) {
        let (sw, sh) = (self.fb.w as i32, self.fb.h as i32);
        let bit = |f: u32, g: u32| if flags & f != 0 { g } else { 0 };
        let mut f = bit(finestre::UF_NOFRAME, F_NOFRAME) | bit(finestre::UF_NOSIZE, F_FIXED) | bit(finestre::UF_NOACT, F_OVERRIDE | F_NOFRAME) | bit(finestre::UF_NOMAX, F_NOMAX) | bit(finestre::UF_NOMIN, F_NOMIN);
        if max {
            f |= ponte::F_MAX;
        }
        if f & (F_NOFRAME | F_OVERRIDE) == F_NOFRAME && r.x <= 0 && r.y <= 0 && r.x + r.w >= sw && r.y + r.h >= sh {
            f |= F_FULL;
        }
        // Mentre la si trascina, comanda il mouse.
        let moving = self.app_drag.map(|d| d.xid == self.windows[i].xid && d.edges == 0).unwrap_or(false);
        let w = &mut self.windows[i];
        w.flags = f;
        (w.cw, w.ch) = (r.w.max(1), r.h.max(1));
        if !moving {
            (w.x, w.y) = if w.frame() { (r.x - 1, r.y - TITLE) } else { (r.x, r.y) };
        }
    }

    fn window_messages(&mut self) {
        for (id, m) in finestre::take() {
            if let What::Bye = m {
                for i in 0..self.windows.len() {
                    if finestre::conn_of(self.windows[i].xid) == finestre::conn_of(id) {
                        self.forget(i);
                    }
                }
                continue;
            }
            if let What::Warp(x, y) = m {
                (self.mx, self.my) = (x.clamp(0, self.fb.w as i32 - 1), y.clamp(0, self.fb.h as i32 - 1));
                continue;
            }
            if let What::Create { r, flags, owner, title } = m {
                let i = self.new_app(id, 0, owner);
                self.windows[i].title = title;
                (self.windows[i].visible, self.windows[i].mapped) = (false, false);
                self.place(i, &r, flags, false);
                continue;
            }
            let Some(i) = self.app(id) else { continue };
            match m {
                What::Destroy => self.forget(i),
                What::Title(t) => self.windows[i].title = t,
                What::Buffer(s, ..) => {
                    if s.is_some() {
                        self.windows[i].surf = s;
                    }
                }
                What::Damage(r) => {
                    let (x, y) = self.windows[i].origin();
                    if self.windows[i].visible {
                        self.damage((x + r.x, y + r.y, x + r.x + r.w, y + r.y + r.h));
                    }
                }
                What::Move { r, flags, max } => self.place(i, &r, flags, max),
                What::Show(on, quiet) => {
                    self.windows[i].mapped = on;
                    self.windows[i].visible = on;
                    if on {
                        self.toast.1 = 0;
                        let top = self.top();
                        self.raise(i);
                        if let (true, Some(t), 0) = (quiet, top, self.windows[i].flags & F_OVERRIDE) {
                            // Mostrata senza darle la tastiera.
                            if t != i {
                                self.raise(t);
                            }
                        }
                    } else {
                        self.order.retain(|&j| j != i);
                        self.order.insert(0, i);
                    }
                }
                What::Cursor(c) => {
                    for w in self.windows.iter_mut().filter(|w| finestre::conn_of(w.xid) == finestre::conn_of(id)) {
                        w.cursor = c;
                    }
                    let (x, y) = self.cursor_at;
                    self.damage((x - 12, y - 12, x + 14, y + 20));
                }
                What::Raise(on) => {
                    if self.windows[i].mapped && (on || self.windows[i].flags & F_OVERRIDE != 0) {
                        self.windows[i].visible = true;
                        self.raise(i);
                    }
                }
                What::State(1) => self.minimize(i),
                What::State(_) => {
                    if self.windows[i].mapped && !self.windows[i].visible {
                        self.windows[i].visible = true;
                        self.raise(i);
                    }
                }
                What::Grab(1) => self.cap = id,
                What::Grab(2) => {
                    self.cap = 0;
                    if self.buttons.0 {
                        self.start_drag(id, 0);
                    }
                }
                What::Grab(_) => {
                    if finestre::conn_of(self.cap) == finestre::conn_of(id) {
                        self.cap = 0;
                    }
                }
                What::Alpha(a) => self.windows[i].alpha = a,
                What::Create { .. } | What::Warp(..) | What::Bye => {}
            }
        }
    }

    /// Mouse per una finestra di /dev/finestra: posizione, tasti cambiati e rotella.
    fn window_mouse(&mut self, i: usize, old: (bool, bool, bool), wheel: i32) {
        let id = self.windows[i].xid;
        let (ox, oy) = self.windows[i].origin();
        let (x, y) = (self.mx - ox, self.my - oy);
        self.hover_window(id);
        finestre::send(id, finestre::E_MOTION, x, y, 0, 0, 0);
        let b = self.buttons;
        for (n, was, is) in [(1, old.0, b.0), (2, old.1, b.1), (3, old.2, b.2)] {
            if was != is {
                finestre::send(id, finestre::E_BUTTON, x, y, n, is as i32, 0);
            }
        }
        if wheel != 0 {
            finestre::send(id, finestre::E_WHEEL, x, y, 0, -120 * wheel, 0);
        }
    }

    fn hover_window(&mut self, id: u32) {
        if self.over != id {
            if self.over != 0 {
                finestre::send(self.over, finestre::E_MOTION, -9999, -9999, 0, 0, 0);
            }
            self.over = id;
        }
    }

    /// Il puntatore da disegnare: quello chiesto dal programma o le frecce sui bordi.
    fn cursor_shape(&self) -> u32 {
        let by_edges = |e: u8| match e {
            5 | 10 => 5,
            6 | 9 => 6,
            1 | 2 => 7,
            4 | 8 => 8,
            _ => 0,
        };
        if let Some(d) = self.app_drag {
            return by_edges(d.edges);
        }
        if let Some(i) = self.app(self.cap).or_else(|| self.app(self.over)) {
            return self.windows[i].cursor;
        }
        self.window_at(self.mx, self.my).map(|i| by_edges(self.edge_at(i))).unwrap_or(0)
    }

    fn forget(&mut self, i: usize) {
        let id = self.windows[i].xid;
        if self.cap == id {
            self.cap = 0;
        }
        if self.over == id {
            self.over = 0;
        }
        if self.app_drag.map(|d| d.xid == id).unwrap_or(false) {
            self.app_drag = None;
        }
        self.windows[i].surf = None;
        self.windows[i].xid = 0;
        self.windows[i].visible = false;
        self.order.retain(|&j| j != i);
    }

    fn start_drag(&mut self, xid: u32, edges: u8) {
        let Some(i) = self.app(xid) else { return };
        let w = &self.windows[i];
        if w.flags & F_FULL != 0 || finestre::mine(xid) && w.flags & ponte::F_MAX != 0 || edges != 0 && w.flags & F_FIXED != 0 {
            return;
        }
        let (x, y) = w.origin();
        self.app_drag = Some(AppDrag { xid, edges, mx: self.mx, my: self.my, x, y, w: w.cw, h: w.ch });
    }

    fn drag_app(&mut self, d: AppDrag) {
        let (dx, dy) = (self.mx - d.mx, self.my - d.my);
        if d.edges == 0 {
            let top = TOPBAR + self.app(d.xid).map(|i| if self.windows[i].frame() { TITLE } else { 0 }).unwrap_or(0);
            let (x, y) = (d.x + dx, (d.y + dy).max(top));
            if finestre::mine(d.xid) {
                if let Some(i) = self.app(d.xid) {
                    let w = &mut self.windows[i];
                    (w.x, w.y) = if w.frame() { (x - 1, y - TITLE) } else { (x, y) };
                    finestre::send(d.xid, finestre::E_CONFIG, x, y, w.cw, w.ch, 0);
                    DIRTY.store(true, Ordering::Release);
                }
                return;
            }
            ponte::send(Ev::Move(d.xid, x, y));
            return;
        }
        let (mut x, mut y, mut w, mut h) = (d.x, d.y, d.w, d.h);
        if d.edges & 2 != 0 {
            w += dx;
        }
        if d.edges & 8 != 0 {
            h += dy;
        }
        if d.edges & 1 != 0 {
            let k = dx.min(d.w - 80);
            x += k;
            w -= k;
        }
        if d.edges & 4 != 0 {
            let k = dy.min(d.h - 40);
            y += k;
            h -= k;
        }
        if finestre::mine(d.xid) {
            finestre::send(d.xid, finestre::E_CONFIG, x, y, w.max(80), h.max(40), 1);
            return;
        }
        ponte::send(Ev::Geometry(d.xid, x, y, w.max(80), h.max(40)));
    }

    /// Lato della cornice di un'applicazione sotto il puntatore (0 = nessuno).
    fn edge_at(&self, i: usize) -> u8 {
        let w = &self.windows[i];
        if !w.is_app() || !w.frame() || w.flags & (F_FIXED | ponte::F_MAX) != 0 {
            return 0;
        }
        let (r, b) = (w.x + w.w(), w.y + w.h());
        let corner = self.mx >= r - 14 && self.my >= b - 14;
        (if self.mx <= w.x + 2 { 1 } else { 0 }) | (if self.mx >= r - 4 || corner { 2 } else { 0 }) | (if self.my <= w.y + 2 { 4 } else { 0 }) | if self.my >= b - 4 || corner { 8 } else { 0 }
    }

    /// Tasto per l'applicazione in primo piano; false se in primo piano c'e' altro.
    fn scancode(&mut self, sc: u8) -> bool {
        let Some((code, press, repeat)) = self.keys.add(sc) else {
            return self.xfocus != 0;
        };
        let alt = self.keys.held(64);
        // Tasto Windows: applicazioni. Alt+Tab: finestra successiva. Alt+F4: chiudi.
        if press && (code == 133 || code == 134) {
            let i = self.index_of(Kind::Apps);
            self.windows[i].visible = !self.windows[i].visible;
            self.windows[i].stale = true;
            self.raise(i);
            DIRTY.store(true, Ordering::Release);
            return true;
        }
        if press && alt && code == 23 {
            if let Some(i) = self.order.iter().copied().find(|&i| self.windows[i].visible && self.windows[i].flags & F_OVERRIDE == 0) {
                self.raise(i);
                self.sync_focus();
                DIRTY.store(true, Ordering::Release);
            }
            return true;
        }
        if press && alt && code == 70 {
            if let Some(i) = self.top() {
                self.close(i);
            }
            return true;
        }
        if self.xfocus == 0 {
            if !press {
                ponte::send(Ev::Key(code, false));
            }
            return false;
        }
        if finestre::mine(self.xfocus) {
            finestre::send(self.xfocus, finestre::E_KEY, 0, 0, code as i32, press as i32, 0);
        } else if !repeat {
            ponte::send(Ev::Key(code, press));
        }
        true
    }

    fn close(&mut self, i: usize) {
        if self.windows[i].is_app() {
            let id = self.windows[i].xid;
            if finestre::mine(id) {
                finestre::send(id, finestre::E_CLOSE, 0, 0, 0, 0, 0);
            } else {
                ponte::send(Ev::Close(id));
            }
        } else {
            self.windows[i].visible = false;
        }
        DIRTY.store(true, Ordering::Release);
    }

    fn minimize(&mut self, i: usize) {
        self.windows[i].visible = false;
        if self.windows[i].is_app() {
            let id = self.windows[i].xid;
            if finestre::mine(id) {
                finestre::send(id, finestre::E_STATE, 0, 0, 1, 0, 0);
            } else {
                ponte::send(Ev::Lower(id));
            }
            for w in self.windows.iter_mut().filter(|w| w.is_app() && w.xid != 0 && w.parent == id) {
                w.visible = false;
                if !finestre::mine(w.xid) {
                    ponte::send(Ev::Lower(w.xid));
                }
            }
        }
    }

    fn index_of(&self, k: Kind) -> usize {
        self.windows.iter().position(|w| w.kind == k).unwrap_or(0)
    }

    /// Porta davanti una finestra con tutta la sua famiglia (finestra principale e dialoghi).
    fn raise(&mut self, i: usize) {
        let mut top = i;
        for _ in 0..16 {
            let p = self.windows[top].parent;
            match self.app(p) {
                Some(k) if k != top && self.windows[k].visible => top = k,
                _ => break,
            }
        }
        self.raise_tree(top);
        if top != i {
            self.raise_tree(i);
        }
    }

    fn raise_tree(&mut self, i: usize) {
        self.order.retain(|&j| j != i);
        self.order.push(i);
        // Le finestre di dialogo seguono la loro finestra; i menu stanno sempre sopra.
        let id = self.windows[i].xid;
        if id != 0 {
            for k in self.order.clone() {
                if k != i && self.windows[k].xid != 0 && self.windows[k].parent == id && self.windows[k].flags & F_OVERRIDE == 0 {
                    self.windows[k].visible |= self.windows[i].visible && self.windows[k].mapped;
                    self.raise_tree(k);
                }
            }
        }
        let w = &self.windows;
        self.order.sort_by_key(|&k| w[k].flags & F_OVERRIDE);
    }

    fn stale(&mut self, k: Kind) {
        let i = self.index_of(k);
        self.windows[i].stale = true;
    }

    fn ask(&mut self, what: AskKind, start: &str) {
        self.files.ask = Some(Ask { what, text: [String::from(start), String::new()], field: 0 });
    }

    fn ask_done(&mut self) {
        let Some(a) = self.files.ask.take() else { return };
        let t = String::from(a.text[0].trim());
        if t.is_empty() {
            return;
        }
        match a.what {
            AskKind::Rename => {
                if let Some(e) = self.files.selected.and_then(|i| self.files.entries.get(i)) {
                    let path = vfs::join(&self.files.cwd, &e.name);
                    let r = if t.contains('/') { Err("il nome non puo' contenere /") } else { vfs::with(|v| v.rename(&path, &t)).map(|_| format!("Ora si chiama '{t}'")) };
                    self.files_refresh();
                    self.files_msg(r);
                }
            }
            AskKind::AddHost => {
                self.files.message = (format!("Cerco {t}..."), C_DIM);
                crate::smb::add(&t);
            }
            AskKind::Login => {
                let host = String::from(self.files.cwd.trim_start_matches("/rete/").split('/').next().unwrap_or(""));
                let r = crate::smb::login(&host, &t, &a.text[1]).map(|_| format!("Accesso riuscito come {t}"));
                self.files_refresh();
                self.files_msg(r);
            }
        }
    }

    fn files_key(&mut self, key: &DecodedKey) {
        let Some(a) = &mut self.files.ask else { return };
        let two = a.what == AskKind::Login;
        match key {
            DecodedKey::Unicode('\u{1b}') => self.files.ask = None,
            DecodedKey::Unicode('\t') => a.field = if two { 1 - a.field } else { 0 },
            DecodedKey::Unicode('\n' | '\r') => {
                if two && a.field == 0 {
                    a.field = 1;
                } else {
                    self.ask_done();
                }
            }
            DecodedKey::Unicode('\u{8}' | '\u{7f}') => {
                a.text[a.field].pop();
            }
            DecodedKey::Unicode(c) if !c.is_control() && a.text[a.field].chars().count() < 120 => a.text[a.field].push(*c),
            _ => {}
        }
        self.stale(Kind::Files);
    }

    fn files_rows(&self) -> usize {
        ((self.windows[self.index_of(Kind::Files)].ch - 72 - 28) / ROW_H).max(1) as usize
    }

    fn files_scroll(&mut self, by: i32) {
        let max = self.files.entries.len().saturating_sub(self.files_rows()) as i32;
        self.files.scroll = (self.files.scroll as i32 + by).clamp(0, max) as usize;
        self.stale(Kind::Files);
    }

    fn files_refresh(&mut self) {
        let cwd = self.files.cwd.clone();
        match vfs::with(|v| v.list(&cwd)) {
            Ok(list) => self.files.entries = list,
            Err(e) => {
                self.files.entries.clear();
                if e == crate::smb::NEED_LOGIN {
                    self.ask(AskKind::Login, "");
                }
                self.files.message = (format!("Impossibile aprire {cwd}: {e}"), C_ERR);
            }
        }
        self.files.selected = None;
        let rows = self.files_rows();
        self.files.scroll = if cwd == self.files.shown { self.files.scroll.min(self.files.entries.len().saturating_sub(rows)) } else { 0 };
        self.files.shown = cwd;
        self.stale(Kind::Files);
    }

    fn files_msg(&mut self, r: Result<String, &'static str>) {
        self.files.message = match r {
            Ok(m) => (m, C_OK),
            Err(e) => (format!("Non riuscito: {e}"), C_ERR),
        };
    }

    fn unique_name(&self, base: &str, ext: &str) -> String {
        for n in 1..1000 {
            let name = if n == 1 { format!("{base}{ext}") } else { format!("{base} {n}{ext}") };
            if !self.files.entries.iter().any(|e| e.name == name) {
                return name;
            }
        }
        String::from(base)
    }

    fn act(&mut self, a: Action) {
        let now = interrupts::uptime_ms();
        match a {
            Action::Accent | Action::Wallpaper | Action::MouseSpeed | Action::Clock | Action::Keyboard => {
                {
                    let mut s = SETTINGS.lock();
                    match a {
                        Action::Accent => s.accent = (s.accent + 1) % settings::ACCENTS.len(),
                        Action::Wallpaper => s.wallpaper = (s.wallpaper + 1) % settings::WALLPAPERS.len(),
                        Action::MouseSpeed => s.mouse_speed = (s.mouse_speed + 1) % settings::SPEEDS.len(),
                        Action::Keyboard => {
                            s.keyboard = (s.keyboard + 1) % settings::KEYBOARDS.len();
                            ponte::send(Ev::Keyboard(s.keyboard as i32));
                        }
                        _ => s.real_clock = !s.real_clock,
                    }
                }
                let saved = settings::save();
                self.panel.message = match saved {
                    Ok(_) if vfs::with(|v| v.installed) => (String::from("Salvato."), C_OK),
                    Ok(_) => (String::from("Salvato in memoria (dal CD non resta dopo lo spegnimento)."), C_DIM),
                    Err(e) => (format!("Non salvato: {e}"), C_ERR),
                };
                for k in [Kind::Panel, Kind::Files, Kind::Processes] {
                    self.stale(k);
                }
            }
            Action::Launch(i) => {
                let a = &launch::APPS[i];
                self.open(a.name, a.cmd.iter().map(|s| String::from(*s)).collect());
                let w = self.index_of(Kind::Apps);
                self.windows[w].visible = false;
            }
            Action::PowerOff => self.power = 1,
            Action::InstallAsk => self.panel.confirm = true,
            Action::InstallNo => self.panel.confirm = false,
            Action::InstallYes => {
                self.panel.confirm = false;
                install::start();
            }
            Action::Update => {
                self.panel.message = match install::update_from_cd() {
                    Ok(m) => (m, C_OK),
                    Err(e) => (format!("Aggiornamento non riuscito: {e}"), C_ERR),
                }
            }
            Action::Rollback => {
                self.panel.message = match install::rollback() {
                    Ok(m) => (m, C_OK),
                    Err(e) => (format!("Non riuscito: {e}"), C_ERR),
                }
            }
            Action::Reboot => self.power = 2,
            Action::Admin => {
                vfs::with(|v| v.cred = if v.cred.uid == 0 { vfs::USER } else { crate::ufs::ROOT_CRED });
                self.files_refresh();
            }
            Action::Place(i) => {
                self.files.cwd = String::from(PLACES[i as usize].1);
                self.files.ask = None;
                self.files.preview = None;
                self.files.message = (String::new(), C_DIM);
                self.files_refresh();
            }
            Action::Up => {
                self.files.preview = None;
                let p = vfs::parent(&self.files.cwd);
                if p != "/" {
                    self.files.ask = None;
                    self.files.cwd = p;
                }
                self.files.message = (String::new(), C_DIM);
                self.files_refresh();
            }
            Action::ClosePreview => self.files.preview = None,
            Action::NetSearch => {
                self.files.message = (String::from("Cerco i computer della rete..."), C_DIM);
                crate::smb::search();
            }
            Action::NetAdd => self.ask(AskKind::AddHost, ""),
            Action::NetLogin => self.ask(AskKind::Login, ""),
            Action::Rename => match self.files.selected.and_then(|i| self.files.entries.get(i)).map(|e| e.name.clone()) {
                Some(n) => self.ask(AskKind::Rename, &n),
                None => self.files.message = (String::from("Seleziona prima un elemento."), C_WARN),
            },
            Action::AskField(i) => {
                if let Some(a) = &mut self.files.ask {
                    a.field = i;
                }
            }
            Action::AskOk => self.ask_done(),
            Action::AskCancel => self.files.ask = None,
            Action::BrBack => {
                if let Some(u) = self.browser.history.pop() {
                    self.browser.pending = Some((u, false));
                }
            }
            Action::BrReload => {
                let u = self.browser.current.clone();
                self.browser.pending = Some((u, false));
            }
            Action::BrHome => self.browser.pending = Some((String::from(HOME), true)),
            Action::BrAddress => {
                self.browser.focus = Some(Focus::Address);
                self.browser.address.clear();
            }
            Action::BrLink(i) => {
                if let Some(u) = self.browser.page.as_ref().and_then(|p| p.links.get(i)).cloned() {
                    self.browser.status = (format!("Apro {u}"), C_DIM);
                    self.browser.pending = Some((u, true));
                }
            }
            Action::BrField(f) => self.browser.focus = Some(Focus::Field(f)),
            Action::BrSubmit(f) => {
                if let Some(u) = self.browser.page.as_ref().and_then(|p| p.forms.get(f)).map(|f| f.submit_url()) {
                    self.browser.pending = Some((u, true));
                }
            }
            Action::BrUp => self.browser_scroll(-10),
            Action::BrDown => self.browser_scroll(10),
            Action::NewFolder => {
                let name = self.unique_name("Nuova cartella", "");
                let path = vfs::join(&self.files.cwd, &name);
                let r = vfs::with(|v| v.mkdir(&path)).map(|_| format!("Creata '{name}'"));
                self.files_refresh();
                self.files_msg(r);
            }
            Action::NewFile => {
                let name = self.unique_name("Nota", ".txt");
                let path = vfs::join(&self.files.cwd, &name);
                let t = rtc::now();
                let text = format!("Nota creata il {:02}/{:02}/{} alle {:02}:{:02} con OS Universale.\n", t.day, t.month, t.year, t.hour, t.minute);
                let r = vfs::with(|v| v.write(&path, text.as_bytes())).map(|_| format!("Creato '{name}'"));
                self.files_refresh();
                self.files_msg(r);
            }
            Action::Delete => {
                if let Some(e) = self.files.selected.and_then(|i| self.files.entries.get(i)) {
                    let name = e.name.clone();
                    let path = vfs::join(&self.files.cwd, &name);
                    let r = vfs::with(|v| v.remove(&path)).map(|_| format!("Eliminato '{name}'"));
                    self.files_refresh();
                    self.files_msg(r);
                } else {
                    self.files.message = (String::from("Seleziona prima un elemento."), C_WARN);
                }
            }
            Action::Private => {
                if let Some(e) = self.files.selected.and_then(|i| self.files.entries.get(i)) {
                    let name = e.name.clone();
                    let private = e.perm.as_ref().map(|p| &p[4..] == "------").unwrap_or(false);
                    let perm = match (e.is_dir, private) {
                        (true, true) => 0o755,
                        (true, false) => 0o700,
                        (false, true) => 0o644,
                        (false, false) => 0o600,
                    };
                    let path = vfs::join(&self.files.cwd, &name);
                    let r = vfs::with(|v| v.chmod(&path, perm))
                        .map(|_| if private { format!("'{name}' ora e' leggibile da tutti") } else { format!("'{name}' ora e' privato") });
                    let sel = self.files.selected;
                    self.files_refresh();
                    self.files.selected = sel;
                    self.files_msg(r);
                } else {
                    self.files.message = (String::from("Seleziona prima un elemento."), C_WARN);
                }
            }
            Action::Row(i) => {
                let double = self.files.last_click.0 == i && now - self.files.last_click.1 < 500;
                self.files.last_click = (i, now);
                self.files.selected = Some(i);
                self.files.message = (String::new(), C_DIM);
                if double {
                    if let Some(e) = self.files.entries.get(i) {
                        let path = vfs::join(&self.files.cwd, &e.name);
                        let lower = e.name.to_ascii_lowercase();
                        if e.is_dir {
                            self.files.cwd = path;
                            self.files_refresh();
                        } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                            self.browser.pending = Some((format!("file:{path}"), true));
                            let bi = self.index_of(Kind::Browser);
                            self.windows[bi].visible = true;
                            self.raise(bi);
                        } else if pic::is_image(&lower) {
                            self.browser.pending = Some((format!("file:{path}"), true));
                            let b = self.index_of(Kind::Browser);
                            self.windows[b].visible = true;
                            self.raise(b);
                        } else if launch::opens(&lower) {
                            let name = e.name.clone();
                            self.open(&name, alloc::vec![String::from("osu-apri"), path]);
                        } else if e.size > 32 << 20 {
                            self.files.message = (format!("'{}' e' grande ({}) e di un tipo che non so aprire.", e.name, human(e.size)), C_WARN);
                        } else {
                            let name = e.name.clone();
                            match vfs::with(|v| v.read(&path)) {
                                Ok(data) if data.starts_with(b"\x7fELF") && launch::apps_version().is_some() => {
                                    self.open(&name, alloc::vec![String::from("osu-apri"), path]);
                                }
                                Ok(data) => {
                                    let lines: Vec<String> = if data.iter().take(4096).any(|&b| b == 0) {
                                        alloc::vec![format!("File binario di {}.", human(data.len() as u64))]
                                    } else {
                                        String::from_utf8_lossy(&data[..data.len().min(8192)]).lines().take(40).map(|l| l.chars().take(90).collect()).collect()
                                    };
                                    self.files.preview = Some((name, lines));
                                }
                                Err(e) => self.files.message = (format!("Impossibile aprire '{name}': {e}"), C_ERR),
                            }
                        }
                    }
                }
            }
        }
        self.stale(Kind::Files);
        self.stale(Kind::Panel);
        self.stale(Kind::Browser);
    }

    fn browser_scroll(&mut self, d: i32) {
        let i = self.index_of(Kind::Browser);
        let rows = browser_rows(&self.windows[i].content);
        let total = self.browser.page.as_ref().map(|p| p.lines.len()).unwrap_or(0);
        let max = total.saturating_sub(rows.saturating_sub(2));
        self.browser.scroll = (self.browser.scroll as i32 + d).clamp(0, max as i32) as usize;
        self.windows[i].stale = true;
    }

    fn browser_key(&mut self, key: &DecodedKey) {
        let b = &mut self.browser;
        match b.focus {
            Some(focus) => {
                let text: Option<&mut String> = match focus {
                    Focus::Address => Some(&mut b.address),
                    Focus::Field(f) => b.page.as_mut().and_then(|p| p.forms.get_mut(f)).map(|f| &mut f.value),
                };
                let Some(text) = text else {
                    b.focus = None;
                    return;
                };
                match key {
                    DecodedKey::Unicode('\n') | DecodedKey::RawKey(KeyCode::Return) => {
                        let url = match focus {
                            Focus::Address => text.clone(),
                            Focus::Field(f) => b.page.as_ref().map(|p| p.forms[f].submit_url()).unwrap_or_default(),
                        };
                        b.focus = None;
                        if !url.trim().is_empty() {
                            b.pending = Some((url, true));
                        }
                    }
                    DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) => {
                        text.pop();
                    }
                    DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => {
                        if focus == Focus::Address {
                            b.address = b.current.clone();
                        }
                        b.focus = None;
                    }
                    DecodedKey::Unicode(c) if !c.is_control() && text.len() < 300 => text.push(*c),
                    _ => {}
                }
            }
            None => match key {
                DecodedKey::RawKey(KeyCode::ArrowDown) => self.browser_scroll(3),
                DecodedKey::RawKey(KeyCode::ArrowUp) => self.browser_scroll(-3),
                DecodedKey::RawKey(KeyCode::PageDown) | DecodedKey::Unicode(' ') => self.browser_scroll(25),
                DecodedKey::RawKey(KeyCode::PageUp) => self.browser_scroll(-25),
                DecodedKey::RawKey(KeyCode::Home) => self.browser_scroll(-1_000_000),
                DecodedKey::RawKey(KeyCode::End) => self.browser_scroll(1_000_000),
                DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) => self.act(Action::BrBack),
                DecodedKey::Unicode(c) if !c.is_control() => {
                    b.focus = Some(Focus::Address);
                    b.address = String::from(*c);
                }
                _ => {}
            },
        }
        self.stale(Kind::Browser);
    }

    fn handle_mouse(&mut self, ev: mouse::Event) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let k = settings::SPEEDS[SETTINGS.lock().mouse_speed].1;
        self.mx = (self.mx + ev.dx * k / 2).clamp(0, w - 1);
        self.my = (self.my + ev.dy * k / 2).clamp(0, h - 1);
        let old = self.buttons;
        self.buttons = (ev.left, ev.middle, ev.right);
        let pressed = ev.left && !old.0;
        let released = !ev.left && old.0;
        let hover = self.dock_items().iter().position(|d| self.in_dock(d)).unwrap_or(usize::MAX);
        if hover != self.hover {
            self.hover = hover;
            DIRTY.store(true, Ordering::Release);
        }

        if self.cap != 0 && self.app_drag.is_none() {
            // Un programma Windows ha catturato il mouse (menu aperto, trascinamento...).
            let Some(i) = self.app(self.cap) else {
                self.cap = 0;
                return;
            };
            let press = pressed || ev.middle && !old.1 || ev.right && !old.2;
            let same = self.window_at(self.mx, self.my).map(|j| finestre::conn_of(self.windows[j].xid) == finestre::conn_of(self.cap)).unwrap_or(false);
            self.window_mouse(i, old, ev.wheel);
            if !press || same || old != (false, false, false) {
                return;
            }
            // Clic fuori da tutte le sue finestre: la cattura finisce e il clic vale per chi sta sotto.
            self.cap = 0;
        }
        // Un'applicazione tiene il mouse finche' non si rilasciano i tasti.
        if self.app_grab {
            ponte::send(Ev::Motion(self.mx, self.my));
            self.app_buttons(old, ev.wheel);
            if self.buttons == (false, false, false) {
                self.app_grab = false;
            }
            return;
        }
        if let Some(d) = self.app_drag {
            self.drag_app(d);
            if released {
                self.app_drag = None;
            }
            return;
        }
        if let Some((i, ox, oy)) = self.drag {
            let win = &mut self.windows[i];
            win.x = (self.mx - ox).clamp(-win.w() + 60, w - 60);
            win.y = (self.my - oy).clamp(TOPBAR, h - DOCK_H - TITLE);
            DIRTY.store(true, Ordering::Release);
        }
        if released {
            self.drag = None;
        }

        let bars = !self.fullscreen() && (self.my < TOPBAR || self.my >= h - DOCK_H && self.hover != usize::MAX);
        let over = if bars && self.window_at(self.mx, self.my).map(|i| self.windows[i].flags & F_OVERRIDE == 0).unwrap_or(true) { None } else { self.window_at(self.mx, self.my) };
        let inside = over.filter(|&i| {
            let win = &self.windows[i];
            let (cx, cy) = win.origin();
            win.is_app() && self.mx >= cx && self.my >= cy && self.mx < cx + win.cw && self.my < cy + win.ch
        });
        if let Some(i) = inside.filter(|&i| finestre::mine(self.windows[i].xid)) {
            if pressed || ev.middle && !old.1 || ev.right && !old.2 {
                self.dismiss();
                if self.windows[i].flags & F_OVERRIDE == 0 {
                    self.raise(i);
                    self.sync_focus();
                }
                DIRTY.store(true, Ordering::Release);
            }
            self.window_mouse(i, old, ev.wheel);
            return;
        }
        self.hover_window(0);
        if let Some(i) = inside {
            ponte::send(Ev::Motion(self.mx, self.my));
            self.parked = false;
            let any = self.buttons != old && (pressed || ev.middle && !old.1 || ev.right && !old.2);
            if any {
                if self.windows[i].flags & F_OVERRIDE == 0 {
                    self.raise(i);
                    self.sync_focus();
                    DIRTY.store(true, Ordering::Release);
                }
                self.app_grab = true;
            }
            self.app_buttons(old, ev.wheel);
            return;
        }
        if !self.parked {
            self.parked = true;
            ponte::send(Ev::Motion(0, 0));
        }
        if ev.wheel != 0 {
            let i = self.index_of(Kind::Browser);
            if over == Some(i) {
                self.browser_scroll(ev.wheel * 3);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Files)) {
                self.files_scroll(ev.wheel * 3);
                DIRTY.store(true, Ordering::Release);
            }
        }
        if !pressed {
            return;
        }
        DIRTY.store(true, Ordering::Release);
        if bars {
            // Un clic fuori chiude i menu aperti delle applicazioni.
            self.dismiss();
            if let Some(d) = self.dock_items().into_iter().find(|d| self.in_dock(d)) {
                let i = d.win;
                if self.windows[i].visible && self.top() == Some(i) {
                    self.minimize(i);
                } else {
                    if finestre::mine(self.windows[i].xid) && !self.windows[i].visible {
                        finestre::send(self.windows[i].xid, finestre::E_STATE, 0, 0, 0, 0, 0);
                    }
                    self.windows[i].visible = true;
                    self.windows[i].stale = true;
                    self.raise(i);
                }
                self.sync_focus();
            }
            return;
        }
        let Some(i) = over else {
            self.dismiss();
            return;
        };
        let win = &self.windows[i];
        let near = |(cx, cy): (i32, i32)| (self.mx - cx).pow(2) + (self.my - cy).pow(2) <= 81;
        let (wx, wy, xid, app) = (win.x, win.y, win.xid, win.is_app());
        let (c, m, r) = (near(win.close_center()), app && win.flags & F_NOMIN == 0 && near(win.min_center()), app && win.flags & (F_NOMAX | F_FIXED) == 0 && near(win.max_center()));
        self.dismiss();
        self.raise(i);
        self.sync_focus();
        let now = interrupts::uptime_ms();
        let edge = self.edge_at(i);
        if c {
            self.close(i);
        } else if m {
            self.minimize(i);
            self.sync_focus();
        } else if r {
            self.toggle_max(i);
        } else if edge != 0 {
            self.start_drag(xid, edge);
        } else if self.my < wy + TITLE {
            if app {
                if self.title_click.0 == i && now - self.title_click.1 < 400 {
                    self.toggle_max(i);
                    self.title_click = (usize::MAX, 0);
                } else {
                    self.title_click = (i, now);
                    self.start_drag(xid, 0);
                }
            } else {
                self.drag = Some((i, self.mx - wx, self.my - wy));
            }
        } else {
            let (lx, ly) = (self.mx - wx - 1, self.my - wy - TITLE);
            let hit = self.windows[i].hits.iter().find(|h| lx >= h.x && lx < h.x + h.w && ly >= h.y && ly < h.y + h.h).map(|h| h.a);
            if let Some(a) = hit {
                self.act(a);
            }
        }
    }

    fn toggle_max(&mut self, i: usize) {
        let w = &self.windows[i];
        if !finestre::mine(w.xid) {
            ponte::send(Ev::ToggleMax(w.xid));
        } else if w.flags & (F_NOMAX | F_FIXED) == 0 {
            finestre::send(w.xid, finestre::E_STATE, 0, 0, if w.flags & ponte::F_MAX != 0 { 0 } else { 2 }, 0, 0);
        }
    }

    fn in_dock(&self, d: &DockItem) -> bool {
        let y = self.fb.h as i32 - DOCK_H + 8;
        self.mx >= d.x && self.mx < d.x + d.w && self.my >= y && self.my < y + DOCK_H - 16
    }

    /// Se un'applicazione ha un menu aperto, un clic altrove deve chiuderlo.
    fn dismiss(&mut self) {
        if self.windows.iter().any(|w| w.xid != 0 && !finestre::mine(w.xid) && w.visible && w.flags & F_OVERRIDE != 0) {
            for (x, y, p) in [(1, 1, true), (1, 1, false)] {
                ponte::send(Ev::Motion(x, y));
                ponte::send(Ev::Button(1, p));
            }
        }
    }

    fn app_buttons(&self, old: (bool, bool, bool), wheel: i32) {
        let b = self.buttons;
        for (n, was, is) in [(1, old.0, b.0), (2, old.1, b.1), (3, old.2, b.2)] {
            if was != is {
                ponte::send(Ev::Button(n, is));
            }
        }
        for _ in 0..wheel.abs() {
            let n = if wheel > 0 { 5 } else { 4 };
            ponte::send(Ev::Button(n, true));
            ponte::send(Ev::Button(n, false));
        }
    }

    fn redraw_stale(&mut self) {
        for i in 0..self.windows.len() {
            if !self.windows[i].stale || !self.windows[i].visible {
                continue;
            }
            self.windows[i].stale = false;
            let mut hits = core::mem::take(&mut self.windows[i].hits);
            match self.windows[i].kind {
                Kind::Panel => draw_panel(&mut self.windows[i].content, &mut hits, &self.panel),
                Kind::Files => draw_files(&mut self.windows[i].content, &mut hits, &self.files),
                Kind::Processes => draw_processes(&mut self.windows[i].content),
                Kind::Browser => draw_browser(&mut self.windows[i].content, &mut hits, &self.browser),
                Kind::Apps => draw_apps(&mut self.windows[i].content, &mut hits),
                Kind::Terminal | Kind::App => {}
            }
            self.windows[i].hits = hits;
        }
    }

    fn draw_window(back: &mut Canvas, win: &Window, focused: bool) {
        let (x, y, w, h) = (win.x, win.y, win.w(), win.h());
        if win.frame() {
            back.fill_alpha(x + 6, y + 8, w, h, 0, 70);
            back.round_rect(x, y, w, h, 8, C_BORDER);
            let tc = if focused { C_TITLE_ON } else { C_TITLE_OFF };
            back.round_rect(x + 1, y + 1, w - 2, TITLE, 7, tc);
            back.fill(x + 1, y + TITLE - 6, w - 2, 6, tc);
            if focused {
                back.fill(x + 12, y + TITLE - 2, 28, 2, settings::accent());
            }
            let room = ((w - if win.is_app() { 170 } else { 70 }) / crate::gfx::FONT_W as i32).max(3) as usize;
            let title = head(&win.title, room);
            back.text(x + (w - text_width(&title)) / 2, y + (TITLE - FONT_H as i32) / 2, &title, if focused { C_TEXT } else { C_DIM });
            let mut dot = |(cx, cy): (i32, i32), col: u32| {
                for yy in -6..=6 {
                    for xx in -6..=6 {
                        if xx * xx + yy * yy <= 36 {
                            back.put(cx + xx, cy + yy, if focused { col } else { C_BORDER });
                        }
                    }
                }
            };
            dot(win.close_center(), C_CLOSE);
            if win.is_app() {
                if win.flags & F_NOMIN == 0 {
                    dot(win.min_center(), C_WARN);
                }
                if win.flags & (F_FIXED | F_NOMAX) == 0 {
                    dot(win.max_center(), C_OK);
                }
            }
        }
        let (cx, cy) = win.origin();
        if !win.is_app() {
            back.blit(&win.content, cx, cy);
            return;
        }
        if finestre::mine(win.xid) {
            let Some(s) = &win.surf else { return };
            let (w, h) = (win.cw.min(s.stride as i32), win.ch.min(s.rows as i32));
            if win.alpha == 255 {
                back.blit_raw(s.px, s.stride, w, h, cx, cy);
            } else {
                back.blend_raw(s.px, s.stride, w, h, cx, cy, win.alpha & 255, win.alpha & 256 != 0);
            }
            return;
        }
        // I pixel dell'applicazione stanno nello schermo del server X, alla stessa posizione.
        if let Some(s) = ponte::SCREEN.lock().as_ref() {
            let (x0, y0) = (cx.max(0), cy.max(0));
            let (x1, y1) = ((cx + win.cw).min(s.w), (cy + win.ch).min(s.h));
            if x0 < x1 && y0 < y1 {
                back.blit_raw(unsafe { s.px.add(y0 as usize * s.stride + x0 as usize) }, s.stride, x1 - x0, y1 - y0, x0, y0);
            }
        }
    }

    /// Ridisegna la zona `r` dello schermo.
    fn render(&mut self, r: (i32, i32, i32, i32)) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let r = (r.0.clamp(0, w), r.1.clamp(0, h), r.2.clamp(0, w), r.3.clamp(0, h));
        if r.0 >= r.2 || r.1 >= r.3 {
            return;
        }
        let style = SETTINGS.lock().wallpaper;
        if style != self.wallpaper_style {
            self.wallpaper = wallpaper(self.fb.w, self.fb.h, style);
            self.wallpaper_style = style;
        }
        self.redraw_stale();
        self.back.clip = r;
        let top = self.top();
        let full = self.fullscreen();
        if !full {
            self.back.blit(&self.wallpaper, 0, 0);
        }
        for &i in &self.order {
            let win = &self.windows[i];
            let hit = win.x < r.2 && win.y < r.3 && win.x + win.w() + 6 > r.0 && win.y + win.h() + 8 > r.1;
            if win.visible && hit && (!full || Some(i) == top || win.flags & F_OVERRIDE != 0 || self.order.iter().position(|&k| k == i) > self.order.iter().position(|&k| Some(k) == top)) {
                Self::draw_window(&mut self.back, win, Some(i) == top);
            }
        }
        if !full {
            self.draw_bars(r);
            // I menu delle applicazioni possono coprire le barre.
            for &i in &self.order {
                if self.windows[i].visible && self.windows[i].flags & F_OVERRIDE != 0 {
                    Self::draw_window(&mut self.back, &self.windows[i], false);
                }
            }
        }
        if self.mouse_ok {
            let shape = self.cursor_shape();
            if self.cursor_img.0 != shape {
                let (ink, edge) = cursor_image(shape);
                self.cursor_img = (shape, ink, edge);
            }
            if shape == 0 || shape == 12 {
                for (dy, row) in CURSOR.iter().enumerate() {
                    for (dx, ch) in row.bytes().enumerate() {
                        let c = match ch {
                            b'X' => 0x000000,
                            b'.' => 0xFFFFFF,
                            _ => continue,
                        };
                        self.back.put(self.mx + dx as i32, self.my + dy as i32, c);
                    }
                }
            } else {
                for dy in 0..24 {
                    for dx in 0..24 {
                        let c = if self.cursor_img.1[dy] >> dx & 1 != 0 { 0 } else if self.cursor_img.2[dy] >> dx & 1 != 0 { 0xFFFFFF } else { continue };
                        self.back.put(self.mx + dx as i32 - 12, self.my + dy as i32 - 12, c);
                    }
                }
            }
            self.cursor_at = (self.mx, self.my);
        }
        self.back.clip = (0, 0, w, h);
        self.present(r);
    }

    fn draw_bars(&mut self, r: (i32, i32, i32, i32)) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let acc = settings::accent();
        if r.1 < TOPBAR {
            self.back.fill_alpha(0, 0, w, TOPBAR, C_TOP, 220);
            self.back.text(12, 6, "OS Universale", acc);
            let clock = if SETTINGS.lock().real_clock {
                let t = crate::time::civil(crate::time::real_s());
                format!("{:02}/{:02}/{}  {:02}:{:02}", t.day, t.month, t.year, t.hour, t.minute)
            } else {
                let ms = interrupts::uptime_ms();
                format!("acceso da {:02}:{:02}:{:02}", ms / 3_600_000, (ms / 60_000) % 60, (ms / 1000) % 60)
            };
            let cw = text_width(&clock);
            self.back.text(w - cw - 12, 6, &clock, C_TEXT);
            let (installed, admin) = vfs::with(|v| (v.installed, v.cred.uid == 0));
            let (info, col) = if self.toast.1 > interrupts::uptime_ms() {
                (self.toast.0.clone(), C_WARN)
            } else {
                (format!("{}{}", if installed { "installato su disco" } else { "dal CD" }, if admin { "  -  amministratore" } else { "" }), if admin { C_WARN } else { C_DIM })
            };
            self.back.text(w / 2 - text_width(&info) / 2, 6, &info, col);
        }
        if r.3 > h - DOCK_H {
            let items = self.dock_items();
            let dx = items[0].x - 10;
            let dw = items.last().map(|d| d.x + d.w).unwrap_or(0) + 10 - dx;
            self.back.fill_alpha(dx, h - DOCK_H, dw, DOCK_H - 4, C_TOP, 200);
            let by = h - DOCK_H + 8;
            for (k, d) in items.iter().enumerate() {
                let win = &self.windows[d.win];
                self.back.round_rect(d.x, by, d.w, DOCK_H - 16, 6, if self.hover == k { C_TITLE_ON } else { C_TITLE_OFF });
                let label = head(&d.label, ((d.w - 8) / crate::gfx::FONT_W as i32).max(1) as usize);
                self.back.text(d.x + (d.w - text_width(&label)) / 2, by + 6, &label, if win.is_app() { acc } else if win.visible { C_TEXT } else { C_DIM });
                if win.visible {
                    self.back.fill(d.x + d.w / 2 - 8, by + DOCK_H - 19, 16, 2, acc);
                }
            }
        }
    }

    fn present(&mut self, r: (i32, i32, i32, i32)) {
        let fb = &self.fb;
        let fast = fb.bpp == 4 && fb.shifts == (16, 8, 0);
        let (x0, x1) = (r.0 as usize, r.2 as usize);
        for y in r.1 as usize..r.3 as usize {
            let src = &self.back.px[y * fb.w + x0..y * fb.w + x1];
            unsafe {
                let row = fb.base.add(y * fb.pitch + x0 * fb.bpp);
                if fast {
                    core::ptr::copy_nonoverlapping(src.as_ptr() as *const u8, row, src.len() * 4);
                } else {
                    for (x, &p) in src.iter().enumerate() {
                        let (r, g, b) = ((p >> 16) & 0xFF, (p >> 8) & 0xFF, p & 0xFF);
                        let v = (r << fb.shifts.0) | (g << fb.shifts.1) | (b << fb.shifts.2);
                        let o = row.add(x * fb.bpp);
                        for k in 0..fb.bpp {
                            o.add(k).write((v >> (8 * k)) as u8);
                        }
                    }
                }
            }
        }
    }
}

/// Un byte dalla tastiera: true se lo riceve un'applicazione o e' una scorciatoia del desktop.
pub fn on_scancode(sc: u8) -> bool {
    let r = without_interrupts(|| GUI.lock().as_mut().map(|g| g.scancode(sc)).unwrap_or(false));
    ponte::flush();
    finestre::flush();
    r
}

// ---------------- Applicazioni ----------------

fn draw_apps(c: &mut Canvas, hits: &mut Vec<Hit>) {
    hits.clear();
    c.fill(0, 0, c.w as i32, c.h as i32, C_PANEL);
    let (tw, th) = ((c.w as i32 - 40) / 4, 92);
    let mut y = 12;
    for group in ["Applicazioni", "Programmi Windows"] {
        y = heading(c, 20, y, group);
        let mut n = 0;
        for (i, a) in launch::APPS.iter().enumerate().filter(|(_, a)| a.group == group) {
            let (x, yy) = (20 + n % 4 * tw, y + n / 4 * th);
            c.round_rect(x + (tw - 44) / 2, yy + 4, 44, 44, 10, a.color);
            let l = text_width(a.letter);
            c.text(x + (tw - l) / 2, yy + 18, a.letter, 0xFFFFFF);
            c.text(x + (tw - l) / 2 + 1, yy + 18, a.letter, 0xFFFFFF);
            c.text(x + (tw - text_width(a.name)) / 2, yy + 54, a.name, C_TEXT);
            hits.push(Hit { x: x + 4, y: yy, w: tw - 8, h: th - 14, a: Action::Launch(i) });
            n += 1;
        }
        y += (n + 3) / 4 * th + 4;
    }
    c.text(20, c.h as i32 - 26, "I file .exe, .msi, .pdf, i video e i documenti si aprono con doppio clic in Esplora.", C_DIM);
}

/// Un tasto premuto. Se in primo piano c'e' il Navigatore lo riceve lui (true);
/// altrimenti porta in primo piano il Terminale, che riceve la tastiera.
pub fn on_key(key: &DecodedKey) -> bool {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            let b = g.index_of(Kind::Browser);
            if g.windows[b].visible && g.order.last() == Some(&b) {
                g.browser_key(key);
                DIRTY.store(true, Ordering::Release);
                return true;
            }
            let f = g.index_of(Kind::Files);
            let front = g.windows[f].visible && g.order.last() == Some(&f);
            let page = g.files_rows() as i32;
            let step = match key {
                DecodedKey::RawKey(KeyCode::ArrowDown) => 1,
                DecodedKey::RawKey(KeyCode::ArrowUp) => -1,
                DecodedKey::RawKey(KeyCode::PageDown) => page,
                DecodedKey::RawKey(KeyCode::PageUp) => -page,
                _ => 0,
            };
            if front && (g.files.ask.is_some() || step != 0) {
                if g.files.ask.is_some() {
                    g.files_key(key);
                } else {
                    g.files_scroll(step);
                }
                DIRTY.store(true, Ordering::Release);
                return true;
            }
            let i = g.index_of(Kind::Terminal);
            if !g.windows[i].visible || g.order.last() != Some(&i) {
                g.windows[i].visible = true;
                g.raise(i);
                DIRTY.store(true, Ordering::Release);
            }
        }
        false
    })
}

pub fn poll() {
    let busy = install::tick();
    without_interrupts(|| {
        let mut guard = GUI.lock();
        let Some(g) = guard.as_mut() else { return };
        g.app_messages();
        g.window_messages();
        while let Some(ev) = g.decoder.next() {
            g.handle_mouse(ev);
        }
        g.sync_focus();
        let now = interrupts::uptime_ms();
        if busy {
            g.stale(Kind::Panel);
            DIRTY.store(true, Ordering::Release);
        }
        if now / 1000 != g.last_second {
            g.last_second = now / 1000;
            g.stale(Kind::Processes);
            g.stale(Kind::Panel);
            DIRTY.store(true, Ordering::Release);
        }
        if now < g.last_render + 16 {
            return;
        }
        let (w, h) = (g.fb.w as i32, g.fb.h as i32);
        if DIRTY.swap(false, Ordering::AcqRel) {
            g.damage = None;
            g.last_render = now;
            g.render((0, 0, w, h));
            return;
        }
        if let Some(d) = g.damage.take() {
            g.last_render = now;
            g.render(d);
        }
        let (cx, cy) = g.cursor_at;
        if (cx, cy) != (g.mx, g.my) {
            g.last_render = now;
            // Vecchia e nuova posizione del puntatore: insieme se vicine, altrimenti separate.
            if (cx - g.mx).abs() < 60 && (cy - g.my).abs() < 60 {
                g.render((cx.min(g.mx) - 12, cy.min(g.my) - 12, cx.max(g.mx) + 13, cy.max(g.my) + 19));
            } else {
                g.render((cx - 12, cy - 12, cx + 13, cy + 19));
                g.render((g.mx - 12, g.my - 12, g.mx + 13, g.my + 19));
            }
        }
    });
    ponte::flush();
    finestre::flush();
    // Avvio delle applicazioni, fuori dal blocco del desktop.
    let todo = without_interrupts(|| GUI.lock().as_mut().map(|g| core::mem::take(&mut g.todo)).unwrap_or_default());
    match without_interrupts(|| GUI.lock().as_mut().map(|g| core::mem::take(&mut g.power)).unwrap_or(0)) {
        1 => crate::shell::shutdown(),
        2 => crate::reboot(),
        _ => {}
    }
    for cmd in todo {
        let v: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
        if let Err(e) = launch::start(&v, "/home/utente", None, None, &[], 1000) {
            message(&format!("Non riuscito: {e}"));
        }
    }
}

/// La ricerca dei computer in rete ha qualcosa di nuovo da mostrare in Esplora.
pub fn network_changed(msg: String) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            if g.files.cwd == "/rete" {
                g.files_refresh();
                g.files.message = (msg, C_DIM);
                g.stale(Kind::Files);
            }
        }
    });
    DIRTY.store(true, Ordering::Release);
}

/// Avviso temporaneo nella barra in alto.
pub fn message(t: &str) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            g.toast = (String::from(t), interrupts::uptime_ms() + 7000);
        }
    });
    DIRTY.store(true, Ordering::Release);
}

// ---------------- Navigatore ----------------

const HOME: &str = "about:inizio";
const TOOL_H: i32 = 42;
const STATUS_H: i32 = 26;
const LINE_H: i32 = 18;
const C_LINK: u32 = rgb(0x7C, 0xB8, 0xFF);
const C_PRE: u32 = rgb(0xB8, 0xE0, 0xA0);
const SEARCH: &str = "https://lite.duckduckgo.com/lite/?q=";

const HOME_HTML: &str = r#"<html><head><title>Inizio</title></head><body>
<h1>Navigatore di OS Universale</h1>
<p>Scrivi un indirizzo nella barra in alto (per esempio <b>example.com</b>) oppure delle parole da cercare, poi premi Invio.</p>
<form action="https://lite.duckduckgo.com/lite/"><input type="text" name="q"> <input type="submit" value="Cerca sul web"></form>
<h2>Siti leggeri da provare</h2>
<ul>
<li><a href="http://info.cern.ch/hypertext/WWW/TheProject.html">Il primo sito web della storia (CERN)</a></li>
<li><a href="https://example.com">example.com</a></li>
<li><a href="https://it.m.wikipedia.org/wiki/Sistema_operativo">Wikipedia: Sistema operativo</a></li>
<li><a href="https://text.npr.org">NPR in solo testo (notizie in inglese)</a></li>
<li><a href="https://lite.cnn.com">CNN Lite (notizie in inglese)</a></li>
<li><a href="http://frogfind.com">FrogFind: motore di ricerca che semplifica le pagine</a></li>
<li><a href="https://wiby.me">Wiby: motore di ricerca di siti semplici</a></li>
</ul>
<h2>Cosa sa fare</h2>
<ul>
<li>Pagine HTML: testo, titoli, elenchi, tabelle semplici, link e moduli di ricerca.</li>
<li>Immagini PNG, JPEG e GIF.</li>
<li>HTTPS con TLS 1.2 e 1.3: il certificato del sito viene verificato, e se non e' valido la pagina non si apre.</li>
<li>Non esegue JavaScript: per i siti moderni usa Firefox, nel menu Applicazioni.</li>
<li>Apre anche i file .html che fai doppio clic in Esplora.</li>
</ul>
<h2>Tasti</h2>
<p>Frecce, PagSu/PagGiu, spazio e rotellina per scorrere. Backspace torna indietro. Inizia a scrivere per andare a un indirizzo. Il Terminale riprende la tastiera quando lo clicchi.</p>
</body></html>"#;

fn browser_rows(c: &Canvas) -> usize {
    ((c.h as i32 - TOOL_H - STATUS_H - 8) / LINE_H).max(1) as usize
}

fn browser_cols(c: &Canvas) -> usize {
    ((c.w as i32 - 28) / crate::gfx::FONT_W as i32).max(20) as usize
}

fn tail(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { String::from(s) } else { s.chars().skip(n - max).collect() }
}

fn head(s: &str, max: usize) -> String {
    if s.chars().count() <= max { String::from(s) } else { s.chars().take(max.saturating_sub(3)).collect::<String>() + "..." }
}

fn draw_browser(c: &mut Canvas, hits: &mut Vec<Hit>, st: &BrowserState) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let fw = crate::gfx::FONT_W as i32;
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_SIDE);
    // Barra degli strumenti.
    c.fill(0, 0, w, TOOL_H, C_TITLE_OFF);
    let mut x = 8;
    x += button(c, hits, x, 8, "<", Action::BrBack, false) + 6;
    x += button(c, hits, x, 8, "Ricarica", Action::BrReload, false) + 6;
    x += button(c, hits, x, 8, "Inizio", Action::BrHome, false) + 10;
    let bw = w - x - 10;
    let focused = st.focus == Some(Focus::Address);
    c.round_rect(x, 8, bw, 26, 6, if focused { acc } else { C_BORDER });
    c.round_rect(x + 1, 9, bw - 2, 24, 5, C_PANEL);
    let mut tx = x + 8;
    if !focused && st.secure {
        tx += c.text(tx, 13, "sicuro", C_OK) + 8;
    }
    let room = ((x + bw - 10 - tx) / fw).max(4) as usize;
    if focused {
        let t = format!("{}_", st.address);
        c.text(tx, 13, &tail(&t, room), C_TEXT);
    } else {
        let t = if st.current == HOME { String::from("Pagina iniziale") } else { st.current.clone() };
        c.text(tx, 13, &head(&t, room), C_DIM);
    }
    hits.push(Hit { x, y: 8, w: bw, h: 26, a: Action::BrAddress });

    // Pagina.
    let y0 = TOOL_H + 6;
    let rows = browser_rows(c);
    if let Some(p) = &st.page {
        for (r, line) in p.lines.iter().skip(st.scroll).take(rows).enumerate() {
            let y = y0 + r as i32 * LINE_H;
            for sp in line {
                let sx = 14 + sp.col as i32 * fw;
                let sw = sp.text.chars().count() as i32 * fw;
                match sp.style {
                    html::Style::Text => {
                        c.text(sx, y, &sp.text, C_TEXT);
                    }
                    html::Style::Dim => {
                        c.text(sx, y, &sp.text, C_DIM);
                    }
                    html::Style::Pre => {
                        c.text(sx, y, &sp.text, C_PRE);
                    }
                    html::Style::Bold => {
                        c.text(sx, y, &sp.text, rgb(0xFF, 0xFF, 0xFF));
                        c.text(sx + 1, y, &sp.text, rgb(0xFF, 0xFF, 0xFF));
                    }
                    html::Style::Heading(n) => {
                        c.text(sx, y, &sp.text, acc);
                        if n <= 2 {
                            c.text(sx + 1, y, &sp.text, acc);
                        }
                    }
                    html::Style::Link(i) => {
                        c.text(sx, y, &sp.text, C_LINK);
                        if !sp.text.trim().is_empty() {
                            c.fill(sx, y + 16, sw, 1, C_LINK);
                        }
                        hits.push(Hit { x: sx, y, w: sw, h: LINE_H, a: Action::BrLink(i) });
                    }
                    html::Style::Input(f) => {
                        let on = st.focus == Some(Focus::Field(f));
                        c.round_rect(sx, y - 1, sw, LINE_H, 4, if on { acc } else { C_BORDER });
                        c.fill(sx + 1, y, sw - 2, LINE_H - 2, C_PANEL);
                        let v = p.forms.get(f).map(|f| f.value.clone()).unwrap_or_default();
                        let v = if on { format!("{v}_") } else { v };
                        c.text(sx + 4, y, &tail(&v, sp.text.chars().count().saturating_sub(1)), C_TEXT);
                        hits.push(Hit { x: sx, y, w: sw, h: LINE_H, a: Action::BrField(f) });
                    }
                    html::Style::Button(f) => {
                        c.round_rect(sx, y - 1, sw, LINE_H, 4, blend(C_SIDE, acc, 90));
                        c.text(sx, y, &sp.text, rgb(0xFF, 0xFF, 0xFF));
                        hits.push(Hit { x: sx, y, w: sw, h: LINE_H, a: Action::BrSubmit(f) });
                    }
                }
            }
        }
    }

    // Immagini: possono cominciare sopra la parte visibile.
    let sy = h - STATUS_H;
    if let Some(p) = &st.page {
        c.clip = (0, TOOL_H, w, sy);
        for b in &p.blocks {
            let y = y0 + (b.line as i32 - st.scroll as i32) * LINE_H;
            if y >= sy || y + b.h as i32 <= TOOL_H {
                continue;
            }
            let x = 14 + b.col as i32 * fw;
            if let Some((_, pic)) = st.pics.iter().find(|i| p.images.get(b.image) == Some(&i.0)) {
                if (pic.w, pic.h) == (b.w, b.h) {
                    c.blit_raw(pic.px.as_ptr(), pic.w, b.w as i32, b.h as i32, x, y);
                } else {
                    let px = pic.scaled(b.w, b.h, C_SIDE);
                    c.blit_raw(px.as_ptr(), b.w, b.w as i32, b.h as i32, x, y);
                }
            }
            if let Some(l) = b.link {
                let top = y.max(TOOL_H);
                hits.push(Hit { x, y: top, w: b.w as i32, h: (y + b.h as i32).min(sy) - top, a: Action::BrLink(l) });
            }
        }
        c.clip = (0, 0, w, h);
    }

    // Barra di stato.
    c.fill(0, sy, w, STATUS_H, C_TITLE_OFF);
    let total = st.page.as_ref().map(|p| p.lines.len()).unwrap_or(0);
    let pos = if total > rows { format!("{}%", ((st.scroll + rows).min(total) * 100 / total.max(1))) } else { String::new() };
    let mut rx = w - 8;
    for (label, a) in [("giu", Action::BrDown), ("su", Action::BrUp)] {
        let lw = text_width(label) + 12;
        rx -= lw;
        chip(c, hits, rx, sy + 5, label, a);
        rx -= 6;
    }
    rx -= text_width(&pos) + 8;
    c.text(rx, sy + 5, &pos, C_DIM);
    let room = ((rx - 20) / fw).max(4) as usize;
    let (msg, col) = if st.loading { (st.status.0.clone(), C_WARN) } else { st.status.clone() };
    c.text(10, sy + 5, &head(&msg, room), col);
}

/// Apre il Navigatore (dal terminale), eventualmente su un indirizzo.
pub fn open_browser(url: Option<&str>) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            let i = g.index_of(Kind::Browser);
            g.windows[i].visible = true;
            g.windows[i].stale = true;
            g.raise(i);
            if let Some(u) = url {
                g.browser.pending = Some((String::from(u), true));
            }
            DIRTY.store(true, Ordering::Release);
        }
    });
}

fn set_browser_status(text: String, color: u32) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            g.browser.status = (text, color);
            g.stale(Kind::Browser);
            DIRTY.store(true, Ordering::Release);
        }
    });
}

fn decode_body(body: &[u8], ctype: &str) -> String {
    let lower = ctype.to_ascii_lowercase();
    let latin = lower.contains("iso-8859") || lower.contains("windows-125") || lower.contains("latin");
    match core::str::from_utf8(body) {
        Ok(s) if !latin => String::from(s),
        _ if latin || core::str::from_utf8(body).is_err() => {
            // Se non e' UTF-8 valido, prova Latin-1 (ogni byte un carattere).
            if !latin && String::from_utf8_lossy(body).matches('\u{FFFD}').count() < 4 {
                String::from_utf8_lossy(body).into_owned()
            } else {
                body.iter().map(|&b| b as char).collect()
            }
        }
        _ => String::from_utf8_lossy(body).into_owned(),
    }
}

fn normalize(input: &str) -> String {
    let t = input.trim();
    if t.starts_with("about:") || t.starts_with("file:") || t.contains("://") {
        return String::from(t);
    }
    if t.starts_with('/') {
        return format!("file:{t}");
    }
    if t.contains(' ') || !t.contains('.') {
        return format!("{SEARCH}{}", html::urlencode(t));
    }
    format!("https://{t}")
}

/// Carica una pagina: (pagina, indirizzo finale, cifrata).
fn load(input: &str, cols: usize) -> (html::Page, String, bool, Option<(String, http::Url)>, Vec<(String, Pic)>) {
    let none = |_: &str| None;
    let url = normalize(input);
    let err_page = |title: &str, msg: &str, url: &str| -> html::Page {
        let src = format!(
            "<title>{title}</title><h1>{title}</h1><p>{msg}</p><p>Indirizzo: {url}</p><p>Se il sito usa HTTPS, puoi provare la versione semplificata: <a href=\"http://frogfind.com/read.php?a={u}\">apri con FrogFind</a>.</p><p><a href=\"{HOME}\">Torna alla pagina iniziale</a></p>",
            u = html::urlencode(url)
        );
        html::render(&src, &http::Url::parse("http://localhost/").unwrap(), cols, &none)
    };
    if url == HOME {
        return (html::render(HOME_HTML, &http::Url::parse("https://localhost/").unwrap(), cols, &none), String::from(HOME), false, None, Vec::new());
    }
    if let Some(path) = url.strip_prefix("file:") {
        let mut base = http::Url::parse("http://localhost/").unwrap();
        base.path = html::urlpath(path);
        if pic::is_image(path) {
            let name = path.rsplit('/').next().unwrap_or("");
            let src = format!("<title>{name}</title><img src=\"{}\"><p>{name}</p>", base.path);
            return (html::render(&src, &base, cols, &none), url.clone(), false, Some((src, base)), Vec::new());
        }
        return match vfs::with(|v| v.read(path)) {
            Ok(d) => {
                let s = decode_body(&d, "");
                if path.ends_with(".txt") {
                    return (html::plain(&s, cols), url.clone(), false, None, Vec::new());
                }
                (html::render(&s, &base, cols, &none), url.clone(), false, Some((s, base)), Vec::new())
            }
            Err(e) => (err_page("File non trovato", e, path), url.clone(), false, None, Vec::new()),
        };
    }
    if !net::available() {
        return (err_page("Nessuna rete", "Non ho trovato una scheda di rete compatibile. Nelle impostazioni della VM scegli una scheda Intel PRO/1000 (e1000) collegata in NAT.", &url), url.clone(), false, None, Vec::new());
    }
    let mut last = 0usize;
    let r = http::get(&url, &mut |n| {
        if n / 16384 != last {
            last = n / 16384;
            set_browser_status(format!("Ricevo... {} KB", n / 1024), C_WARN);
        }
    });
    match r {
        Ok(resp) => {
            let ctype = String::from(resp.header("content-type").unwrap_or("text/html"));
            let base = http::Url::parse(&resp.url).unwrap_or_else(|_| http::Url::parse("http://localhost/").unwrap());
            let mut source = None;
            let mut pics = Vec::new();
            let mut page = if ctype.contains("html") || ctype.contains("xml") {
                let s = decode_body(&resp.body, &ctype);
                let p = html::render(&s, &base, cols, &none);
                source = Some((s, base));
                p
            } else if let (true, Ok(p)) = (ctype.starts_with("image/"), pic::decode(&resp.body)) {
                let src = format!("<title>Immagine</title><img src=\"{0}\"><p>{0}</p>", resp.url);
                pics.push((resp.url.clone(), shrink(p, cols)));
                let p = render_with(&src, &base, cols, &pics);
                source = Some((src, base));
                p
            } else if ctype.starts_with("text/") || ctype.contains("json") {
                html::plain(&decode_body(&resp.body, &ctype), cols)
            } else {
                let msg = format!("Questo indirizzo contiene un file di tipo {} ({}). Per salvarlo usa nel Terminale: scarica {} /dati/nomefile", ctype, human(resp.body.len() as u64), resp.url);
                err_page("File da scaricare", &msg, &resp.url)
            };
            if resp.status >= 400 && page.lines.len() < 3 {
                source = None;
                page = err_page(&format!("Errore {}", resp.status), http::status_text(resp.status), &resp.url);
            }
            (page, resp.url.clone(), resp.secure, source, pics)
        }
        Err(e) => (err_page("Pagina non raggiungibile", &e, &url), url.clone(), false, None, Vec::new()),
    }
}

fn render_with(src: &str, base: &http::Url, cols: usize, pics: &[(String, Pic)]) -> html::Page {
    html::render(src, base, cols, &|u| pics.iter().find(|p| p.0 == u).map(|p| (p.1.w, p.1.h)))
}

/// Le foto grandi si riducono subito alla larghezza della pagina, per non tenere in memoria pixel inutili.
fn shrink(p: Pic, cols: usize) -> Pic {
    let max = cols * crate::gfx::FONT_W;
    let (w, h) = if p.w > max { (max, (p.h * max / p.w).max(1)) } else { (p.w, p.h) };
    Pic { w, h, px: p.scaled(w, h, C_SIDE).into_iter().map(|c| c | 0xFF00_0000).collect() }
}

/// Carica le immagini della pagina aperta, una alla volta, finche' non se ne chiede un'altra.
fn load_pictures() {
    const LIMIT: usize = 40;
    let req = without_interrupts(|| {
        let mut g = GUI.lock();
        let g = g.as_mut()?;
        if !core::mem::take(&mut g.browser.want_pics) {
            return None;
        }
        let i = g.index_of(Kind::Browser);
        let cols = browser_cols(&g.windows[i].content);
        let have: Vec<&String> = g.browser.pics.iter().map(|p| &p.0).collect();
        let list: Vec<String> = g.browser.page.as_ref()?.images.iter().filter(|u| !have.contains(u)).take(LIMIT).cloned().collect();
        Some((list, g.browser.current.clone(), cols))
    });
    let Some((list, page, cols)) = req else { return };
    let total = list.len();
    let mut ready = 0;
    for (k, u) in list.into_iter().enumerate() {
        set_browser_status(format!("Immagini: {} di {}", k + 1, total), C_WARN);
        let data = if page.starts_with("file:") {
            http::Url::parse(&u).ok().and_then(|u| vfs::with(|v| v.read(&html::unescape(&u.path))).ok())
        } else {
            http::get(&u, &mut |_| {}).ok().filter(|r| r.status == 200).map(|r| r.body)
        };
        let p = data.and_then(|d| pic::decode(&d).ok()).map(|p| shrink(p, cols));
        // Se intanto e' stata chiesta un'altra pagina si smette.
        let go = without_interrupts(|| {
            let mut g = GUI.lock();
            let Some(g) = g.as_mut() else { return false };
            let b = &mut g.browser;
            if b.pending.is_some() || b.current != page {
                return false;
            }
            if let Some(p) = p {
                b.pics.push((u, p));
                ready += 1;
            }
            true
        });
        if !go {
            return;
        }
        if (ready > 0 && ready % 6 == 0) || k + 1 == total {
            without_interrupts(|| {
                if let Some(g) = GUI.lock().as_mut() {
                    let b = &mut g.browser;
                    if let Some((src, base)) = &b.source {
                        let mut p = render_with(src, base, cols, &b.pics);
                        if let Some(old) = b.page.take() {
                            p.forms = old.forms;
                        }
                        b.page = Some(p);
                    }
                    g.stale(Kind::Browser);
                    DIRTY.store(true, Ordering::Release);
                }
            });
        }
    }
    if total > 0 {
        set_browser_status(format!("Pronto, {ready} immagini su {total}"), C_DIM);
    }
}

/// Esegue i caricamenti chiesti dal Navigatore. Va chiamata dal ciclo principale,
/// fuori dal lock del desktop, perche' aspetta la rete.
pub fn browser_tick() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.load(Ordering::Acquire) {
        return;
    }
    let req = without_interrupts(|| {
        let mut g = GUI.lock();
        let g = g.as_mut()?;
        let (url, push) = g.browser.pending.take()?;
        let i = g.index_of(Kind::Browser);
        let cols = browser_cols(&g.windows[i].content);
        g.browser.loading = true;
        g.browser.status = (format!("Carico {}...", head(&url, 70)), C_WARN);
        g.stale(Kind::Browser);
        DIRTY.store(true, Ordering::Release);
        Some((url, push, cols))
    });
    let Some((url, push, cols)) = req else {
        BUSY.store(true, Ordering::Release);
        load_pictures();
        BUSY.store(false, Ordering::Release);
        return;
    };
    BUSY.store(true, Ordering::Release);
    let t0 = interrupts::uptime_ms();
    let (page, final_url, secure, source, pics) = load(&url, cols);
    let ms = interrupts::uptime_ms() - t0;
    BUSY.store(false, Ordering::Release);
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            let b = &mut g.browser;
            if push && !b.current.is_empty() && b.current != final_url {
                b.history.push(b.current.clone());
                if b.history.len() > 50 {
                    b.history.remove(0);
                }
            }
            b.loading = false;
            b.status = (
                if page.title.is_empty() { format!("Pronto ({} ms)", ms) } else { format!("{} ({} ms)", page.title, ms) },
                C_DIM,
            );
            b.current = final_url.clone();
            b.address = final_url;
            b.secure = secure;
            b.want_pics = source.is_some();
            b.source = source;
            b.pics = pics;
            b.page = Some(page);
            b.scroll = 0;
            b.focus = None;
            g.stale(Kind::Browser);
            DIRTY.store(true, Ordering::Release);
        }
    });
}
