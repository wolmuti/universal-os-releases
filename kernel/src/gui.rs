//! Desktop di OS Universale: compositore a doppio buffer, finestre trascinabili,
//! barra superiore, dock, cursore e le applicazioni Esplora, Plancia e Processi.

use crate::console::{self, Console};
use crate::gfx::{Canvas, FONT_H, blend, rgb, text_width};
use crate::settings::{self, SETTINGS};
use crate::{html, http, install, interrupts, mouse, net, process, rtc, vfs};
use pc_keyboard::{DecodedKey, KeyCode};
use alloc::format;
use alloc::string::String;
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Accent,
    Wallpaper,
    MouseSpeed,
    Clock,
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
    title: &'static str,
    x: i32,
    y: i32,
    content: Canvas,
    visible: bool,
    hits: Vec<Hit>,
    stale: bool,
}

impl Window {
    fn w(&self) -> i32 {
        self.content.w as i32 + 2
    }
    fn h(&self) -> i32 {
        self.content.h as i32 + TITLE + 1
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
    left: bool,
    drag: Option<(usize, i32, i32)>,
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
    let mk = |kind, title, x, y, cw: i32, ch: i32, visible| Window {
        kind,
        title,
        x,
        y,
        content: Canvas::new(cw as usize, ch as usize, C_PANEL),
        visible,
        hits: Vec::new(),
        stale: true,
    };
    let windows = alloc::vec![
        mk(Kind::Processes, "Processi", wi - 520, TOPBAR + 60, 460, 220, false),
        mk(Kind::Terminal, "Terminale", 60, TOPBAR + 40, (wi - 140).min(780), avail_h.min(460), false),
        mk(Kind::Files, "Esplora", 24, TOPBAR + 16, fw, avail_h.min(470), true),
        mk(Kind::Panel, "Plancia", wi - pw - 26, TOPBAR + 16, pw, avail_h.min(600), true),
        mk(Kind::Browser, "Navigatore", 40, TOPBAR + 12, (wi - 80).min(980), (avail_h + 10).min(680), false),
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
        order: alloc::vec![4, 0, 1, 2, 3],
        mx: wi / 2,
        my: hi / 2,
        left: false,
        drag: None,
        decoder: mouse::Decoder::new(),
        last_second: u64::MAX,
        last_render: 0,
        mouse_ok,
        files: FilesState { cwd: String::from("/dati"), entries: Vec::new(), selected: None, last_click: (usize::MAX, 0), preview: None, message: (String::new(), C_DIM) },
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
    drop(s);
    y = heading(c, x, y, "Aspetto");
    y = sentence(c, hits, x, y, maxw, &[("Il colore principale e'", None), (acc, Some(Action::Accent)), ("e lo sfondo e'", None), (wall, Some(Action::Wallpaper)), (".", None)], C_TEXT);
    y = sentence(c, hits, x, y, maxw, &[("Il puntatore si muove a velocita'", None), (speed, Some(Action::MouseSpeed)), ("e in alto vedo", None), (if clock { "l'ora esatta" } else { "da quanto e' acceso" }, Some(Action::Clock)), (".", None)], C_TEXT);
    y += 6;

    let (installed, cred, sys_use, data_use) = vfs::with(|v| {
        (v.installed, v.cred, v.system.as_ref().and_then(|f| f.usage().ok()), v.data.as_ref().map(|d| (d.total_bytes(), d.total_bytes() - d.free_bytes())))
    });
    y = heading(c, x, y, "Disco");
    if installed {
        let d = install::target_disk();
        let name = d.as_ref().map(|d| d.model.clone()).unwrap_or_default();
        y = sentence(c, hits, x, y, maxw, &[("Il sistema e' installato sul disco", None), (&name, None), (".", None)], C_TEXT);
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
                    y = sentence(c, hits, x, y, maxw, &[("Ho trovato il disco", None), (&d.model, None), ("da", None), (&size, None), (": tre partizioni, avvio, sistema (con journaling e permessi) e dati exFAT da usare anche con gli altri sistemi.", None)], C_TEXT);
                    button(c, hits, x, y, "Installa su questo disco", Action::InstallAsk, true);
                    y += 34;
                }
            }
            None => y = sentence(c, hits, x, y, maxw, &[("Non vedo dischi su cui installare. Aggiungi alla VM un disco IDE di almeno 1 GB.", None)], C_DIM),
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
            button(c, hits, bx, y, "Riavvia", Action::Reboot, false);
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
    if !st.message.0.is_empty() {
        sentence(c, hits, x, y + 4, maxw, &[(&st.message.0, None)], st.message.1);
    }
}

// ---------------- Esplora ----------------

const PLACES: [(&str, &str, &str); 4] = [("Dati", "/dati", "exFAT, condivisa"), ("Sistema", "/sistema", "UFS, con permessi"), ("Avvio", "/avvio", "FAT, sola lettura"), ("CD", "/cd", "ISO, sola lettura")];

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
            _ => v.cd.is_some(),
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
    } else {
        bx += button(c, hits, bx, 8, "Nuova cartella", Action::NewFolder, false) + 8;
        bx += button(c, hits, bx, 8, "Nuovo file", Action::NewFile, false) + 8;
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
        for (i, e) in st.entries.iter().enumerate() {
            let yy = list_top + i as i32 * ROW_H;
            if yy + ROW_H > list_bottom {
                c.text(x0, yy, &format!("... e altri {} elementi", st.entries.len() - i), C_DIM);
                break;
            }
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
            c.text(x0, list_top, "Questa cartella e' vuota.", C_DIM);
        }
    }
    c.fill(150, h - 26, w - 150, 1, C_BORDER);
    let status = if st.message.0.is_empty() { format!("{} elementi. Doppio clic per aprire.", st.entries.len()) } else { st.message.0.clone() };
    c.text(x0, h - 21, &status, if st.message.0.is_empty() { C_DIM } else { st.message.1 });
}

fn draw_processes(c: &mut Canvas) {
    use process::{SCHED, State};
    c.fill(0, 0, c.w as i32, c.h as i32, C_PANEL);
    c.text(16, 10, "PID  NOME         STATO          TICK", settings::accent());
    c.fill(16, 30, c.w as i32 - 32, 1, C_BORDER);
    let (rows, switches) = without_interrupts(|| {
        let s = SCHED.lock();
        let mut v: Vec<String> = Vec::new();
        for (i, p) in s.procs.iter().enumerate() {
            let st = match p.state {
                State::Free => continue,
                State::Ready if i == s.current => "in esecuzione",
                State::Ready => "pronto",
                State::Sleeping(_) => "dorme",
                State::Dead => "terminato",
            };
            v.push(format!("{:>3}  {:<12} {:<14} {}", p.pid, p.name(), st, p.ticks));
        }
        (v, s.switches)
    });
    for (i, r) in rows.iter().take(8).enumerate() {
        c.text(16, 38 + i as i32 * 19, r, C_TEXT);
    }
    let foot = format!("Cambi di contesto: {}   Acceso da {} s", switches, interrupts::uptime_ms() / 1000);
    c.text(16, c.h as i32 - 26, &foot, C_DIM);
}

const CURSOR: [&str; 19] = [
    "X", "XX", "X.X", "X..X", "X...X", "X....X", "X.....X", "X......X", "X.......X", "X........X",
    "X.........X", "X..........X", "X......XXXXX", "X...X..X", "X..XX..X", "X.X  X..X", "XX   X..X", "      X..X", "       XX",
];

impl Gui {
    fn dock_buttons(&self) -> [(i32, i32, Kind, &'static str); 5] {
        let total = 5 * BTN_W + 4 * 8;
        let x0 = (self.fb.w as i32 - total) / 2;
        let y = self.fb.h as i32 - DOCK_H + 8;
        [
            (x0, y, Kind::Files, "Esplora"),
            (x0 + BTN_W + 8, y, Kind::Panel, "Plancia"),
            (x0 + 2 * (BTN_W + 8), y, Kind::Terminal, "Terminale"),
            (x0 + 3 * (BTN_W + 8), y, Kind::Browser, "Navigatore"),
            (x0 + 4 * (BTN_W + 8), y, Kind::Processes, "Processi"),
        ]
    }

    fn index_of(&self, k: Kind) -> usize {
        self.windows.iter().position(|w| w.kind == k).unwrap_or(0)
    }

    fn raise(&mut self, i: usize) {
        self.order.retain(|&j| j != i);
        self.order.push(i);
    }

    fn stale(&mut self, k: Kind) {
        let i = self.index_of(k);
        self.windows[i].stale = true;
    }

    fn files_refresh(&mut self) {
        let cwd = self.files.cwd.clone();
        match vfs::with(|v| v.list(&cwd)) {
            Ok(list) => self.files.entries = list,
            Err(e) => {
                self.files.entries.clear();
                self.files.message = (format!("Impossibile aprire {cwd}: {e}"), C_ERR);
            }
        }
        self.files.selected = None;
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
            Action::Accent | Action::Wallpaper | Action::MouseSpeed | Action::Clock => {
                {
                    let mut s = SETTINGS.lock();
                    match a {
                        Action::Accent => s.accent = (s.accent + 1) % settings::ACCENTS.len(),
                        Action::Wallpaper => s.wallpaper = (s.wallpaper + 1) % settings::WALLPAPERS.len(),
                        Action::MouseSpeed => s.mouse_speed = (s.mouse_speed + 1) % settings::SPEEDS.len(),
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
            Action::Reboot => crate::reboot(),
            Action::Admin => {
                vfs::with(|v| v.cred = if v.cred.uid == 0 { vfs::USER } else { crate::ufs::ROOT_CRED });
                self.files_refresh();
            }
            Action::Place(i) => {
                self.files.cwd = String::from(PLACES[i as usize].1);
                self.files.preview = None;
                self.files.message = (String::new(), C_DIM);
                self.files_refresh();
            }
            Action::Up => {
                self.files.preview = None;
                let p = vfs::parent(&self.files.cwd);
                if p != "/" {
                    self.files.cwd = p;
                }
                self.files.message = (String::new(), C_DIM);
                self.files_refresh();
            }
            Action::ClosePreview => self.files.preview = None,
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
                        } else {
                            let name = e.name.clone();
                            match vfs::with(|v| v.read(&path)) {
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
        let pressed = ev.left && !self.left;
        let released = !ev.left && self.left;
        self.left = ev.left;

        if ev.wheel != 0 {
            let i = self.index_of(Kind::Browser);
            if self.windows[i].visible && self.windows[i].contains(self.mx, self.my) {
                self.browser_scroll(ev.wheel * 3);
            }
        }
        if let Some((i, ox, oy)) = self.drag {
            let win = &mut self.windows[i];
            win.x = (self.mx - ox).clamp(-win.w() + 60, w - 60);
            win.y = (self.my - oy).clamp(TOPBAR, h - DOCK_H - TITLE);
        }
        if released {
            self.drag = None;
        }
        if !pressed {
            return;
        }
        for (bx, by, kind, _) in self.dock_buttons() {
            if self.mx >= bx && self.mx < bx + BTN_W && self.my >= by && self.my < by + DOCK_H - 16 {
                let i = self.index_of(kind);
                let top = self.order.last() == Some(&i);
                if self.windows[i].visible && top {
                    self.windows[i].visible = false;
                } else {
                    self.windows[i].visible = true;
                    self.windows[i].stale = true;
                    self.raise(i);
                }
                return;
            }
        }
        for &i in self.order.clone().iter().rev() {
            let win = &self.windows[i];
            if !win.visible || !win.contains(self.mx, self.my) {
                continue;
            }
            let (cx, cy) = win.close_center();
            let (wx, wy) = (win.x, win.y);
            self.raise(i);
            if (self.mx - cx).pow(2) + (self.my - cy).pow(2) <= 64 {
                self.windows[i].visible = false;
            } else if self.my < wy + TITLE {
                self.drag = Some((i, self.mx - wx, self.my - wy));
            } else {
                let (lx, ly) = (self.mx - wx - 1, self.my - wy - TITLE);
                let hit = self.windows[i].hits.iter().find(|h| lx >= h.x && lx < h.x + h.w && ly >= h.y && ly < h.y + h.h).map(|h| h.a);
                if let Some(a) = hit {
                    self.act(a);
                }
            }
            return;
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
                Kind::Terminal => {}
            }
            self.windows[i].hits = hits;
        }
    }

    fn draw_window(back: &mut Canvas, win: &Window, focused: bool) {
        let (x, y, w, h) = (win.x, win.y, win.w(), win.h());
        back.fill_alpha(x + 6, y + 8, w, h, 0, 70);
        back.round_rect(x, y, w, h, 8, C_BORDER);
        let tc = if focused { C_TITLE_ON } else { C_TITLE_OFF };
        back.round_rect(x + 1, y + 1, w - 2, TITLE, 7, tc);
        back.fill(x + 1, y + TITLE - 6, w - 2, 6, tc);
        if focused {
            back.fill(x + 12, y + TITLE - 2, 28, 2, settings::accent());
        }
        let tw = text_width(win.title);
        back.text(x + (w - tw) / 2, y + (TITLE - FONT_H as i32) / 2, win.title, if focused { C_TEXT } else { C_DIM });
        let (cx, cy) = win.close_center();
        for yy in -6..=6 {
            for xx in -6..=6 {
                if xx * xx + yy * yy <= 36 {
                    back.put(cx + xx, cy + yy, if focused { C_CLOSE } else { C_BORDER });
                }
            }
        }
        back.blit(&win.content, x + 1, y + TITLE);
    }

    fn render(&mut self) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let style = SETTINGS.lock().wallpaper;
        if style != self.wallpaper_style {
            self.wallpaper = wallpaper(self.fb.w, self.fb.h, style);
            self.wallpaper_style = style;
        }
        self.redraw_stale();
        self.back.px.copy_from_slice(&self.wallpaper.px);
        let top = self.order.last().copied();
        for &i in &self.order {
            if self.windows[i].visible {
                Self::draw_window(&mut self.back, &self.windows[i], Some(i) == top);
            }
        }
        let acc = settings::accent();
        self.back.fill_alpha(0, 0, w, TOPBAR, C_TOP, 220);
        self.back.text(12, 6, "OS Universale", acc);
        let clock = if SETTINGS.lock().real_clock {
            let t = rtc::now();
            format!("{:02}/{:02}/{}  {:02}:{:02}", t.day, t.month, t.year, t.hour, t.minute)
        } else {
            let ms = interrupts::uptime_ms();
            format!("acceso da {:02}:{:02}:{:02}", ms / 3_600_000, (ms / 60_000) % 60, (ms / 1000) % 60)
        };
        let cw = text_width(&clock);
        self.back.text(w - cw - 12, 6, &clock, C_TEXT);
        let (installed, admin) = vfs::with(|v| (v.installed, v.cred.uid == 0));
        let info = format!("{}{}", if installed { "installato su disco" } else { "dal CD" }, if admin { "  -  amministratore" } else { "" });
        self.back.text(w / 2 - text_width(&info) / 2, 6, &info, if admin { C_WARN } else { C_DIM });
        let buttons = self.dock_buttons();
        let dx = buttons[0].0 - 10;
        let dw = 5 * BTN_W + 32 + 20;
        self.back.fill_alpha(dx, h - DOCK_H, dw, DOCK_H - 4, C_TOP, 200);
        for (bx, by, kind, label) in buttons {
            let i = self.index_of(kind);
            let on = self.windows[i].visible;
            let hover = self.mx >= bx && self.mx < bx + BTN_W && self.my >= by && self.my < by + DOCK_H - 16;
            self.back.round_rect(bx, by, BTN_W, DOCK_H - 16, 6, if hover { C_TITLE_ON } else { C_TITLE_OFF });
            let lw = text_width(label);
            self.back.text(bx + (BTN_W - lw) / 2, by + 6, label, if on { C_TEXT } else { C_DIM });
            if on {
                self.back.fill(bx + BTN_W / 2 - 8, by + DOCK_H - 19, 16, 2, acc);
            }
        }
        if self.mouse_ok {
            for (dy, row) in CURSOR.iter().enumerate() {
                for (dx, ch) in row.chars().enumerate() {
                    let c = match ch {
                        'X' => 0x000000,
                        '.' => 0xFFFFFF,
                        _ => continue,
                    };
                    self.back.put(self.mx + dx as i32, self.my + dy as i32, c);
                }
            }
        }
        self.present();
    }

    fn present(&mut self) {
        let fb = &self.fb;
        let fast = fb.bpp == 4 && fb.shifts == (16, 8, 0);
        for y in 0..fb.h {
            let src = &self.back.px[y * fb.w..(y + 1) * fb.w];
            unsafe {
                let row = fb.base.add(y * fb.pitch);
                if fast {
                    core::ptr::copy_nonoverlapping(src.as_ptr() as *const u8, row, fb.w * 4);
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
        while let Some(ev) = g.decoder.next() {
            g.handle_mouse(ev);
            DIRTY.store(true, Ordering::Release);
        }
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
        if DIRTY.load(Ordering::Acquire) && now >= g.last_render + 20 {
            DIRTY.store(false, Ordering::Release);
            g.last_render = now;
            g.render();
        }
    });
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
<li>Non esegue JavaScript e non mostra immagini: i siti moderni possono apparire incompleti.</li>
<li>HTTPS con TLS 1.3: il collegamento e' cifrato, ma il certificato del sito non viene ancora verificato.</li>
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
        tx += c.text(tx, 13, "cifrato", C_OK) + 8;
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

    // Barra di stato.
    let sy = h - STATUS_H;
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
fn load(input: &str, cols: usize) -> (html::Page, String, bool) {
    let url = normalize(input);
    let err_page = |title: &str, msg: &str, url: &str| -> html::Page {
        let src = format!(
            "<title>{title}</title><h1>{title}</h1><p>{msg}</p><p>Indirizzo: {url}</p><p>Se il sito usa HTTPS, puoi provare la versione semplificata: <a href=\"http://frogfind.com/read.php?a={u}\">apri con FrogFind</a>.</p><p><a href=\"{HOME}\">Torna alla pagina iniziale</a></p>",
            u = html::urlencode(url)
        );
        html::render(&src, &http::Url::parse("http://localhost/").unwrap(), cols)
    };
    if url == HOME {
        return (html::render(HOME_HTML, &http::Url::parse("https://localhost/").unwrap(), cols), String::from(HOME), false);
    }
    if let Some(path) = url.strip_prefix("file:") {
        let base = http::Url::parse("http://localhost/").unwrap();
        return match vfs::with(|v| v.read(path)) {
            Ok(d) => {
                let s = decode_body(&d, "");
                let p = if path.ends_with(".txt") { html::plain(&s, cols) } else { html::render(&s, &base, cols) };
                (p, url.clone(), false)
            }
            Err(e) => (err_page("File non trovato", e, path), url.clone(), false),
        };
    }
    if !net::available() {
        return (err_page("Nessuna rete", "Non ho trovato una scheda di rete compatibile. Nelle impostazioni della VM scegli una scheda Intel PRO/1000 (e1000) collegata in NAT.", &url), url.clone(), false);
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
            let mut page = if ctype.contains("html") || ctype.contains("xml") {
                html::render(&decode_body(&resp.body, &ctype), &base, cols)
            } else if ctype.starts_with("text/") || ctype.contains("json") {
                html::plain(&decode_body(&resp.body, &ctype), cols)
            } else {
                let msg = format!("Questo indirizzo contiene un file di tipo {} ({}). Per salvarlo usa nel Terminale: scarica {} /dati/nomefile", ctype, human(resp.body.len() as u64), resp.url);
                err_page("File da scaricare", &msg, &resp.url)
            };
            if resp.status >= 400 && page.lines.len() < 3 {
                page = err_page(&format!("Errore {}", resp.status), http::status_text(resp.status), &resp.url);
            }
            (page, resp.url.clone(), resp.secure)
        }
        Err(e) => (err_page("Pagina non raggiungibile", &e, &url), url.clone(), false),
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
    let Some((url, push, cols)) = req else { return };
    BUSY.store(true, Ordering::Release);
    let t0 = interrupts::uptime_ms();
    let (page, final_url, secure) = load(&url, cols);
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
            b.page = Some(page);
            b.scroll = 0;
            b.focus = None;
            g.stale(Kind::Browser);
            DIRTY.store(true, Ordering::Release);
        }
    });
}
