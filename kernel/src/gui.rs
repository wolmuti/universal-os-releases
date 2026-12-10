//! Primo desktop di OS Universale: compositore a doppio buffer, finestre trascinabili,
//! barra superiore, dock e cursore del mouse.

use crate::console::{self, Console};
use crate::gfx::{Canvas, FONT_H, FONT_W, rgb, text_width};
use crate::{interrupts, memory, mouse, process};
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
const BTN_W: i32 = 120;

const C_TOP: u32 = rgb(0x0E, 0x12, 0x1A);
const C_TEXT: u32 = rgb(0xE6, 0xE6, 0xE6);
const C_DIM: u32 = rgb(0x9A, 0xA4, 0xB2);
const C_ACCENT: u32 = rgb(0x5A, 0xB4, 0xFF);
const C_TITLE_ON: u32 = rgb(0x26, 0x30, 0x42);
const C_TITLE_OFF: u32 = rgb(0x1C, 0x22, 0x2E);
const C_BORDER: u32 = rgb(0x3A, 0x46, 0x5C);
const C_PANEL: u32 = rgb(0x16, 0x1B, 0x25);
const C_CLOSE: u32 = rgb(0xFF, 0x5F, 0x57);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Terminal,
    System,
    Processes,
}

struct Window {
    kind: Kind,
    title: &'static str,
    x: i32,
    y: i32,
    content: Canvas,
    visible: bool,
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

pub struct Gui {
    fb: Fb,
    back: Canvas,
    wallpaper: Canvas,
    windows: Vec<Window>,
    order: Vec<usize>, // ordine di disegno: l'ultimo e' in primo piano
    mx: i32,
    my: i32,
    left: bool,
    drag: Option<(usize, i32, i32)>,
    decoder: mouse::Decoder,
    last_second: u64,
    last_render: u64,
    pub mouse_ok: bool,
}

fn wallpaper(w: usize, h: usize) -> Canvas {
    let mut c = Canvas::new(w, h, 0);
    // Sfumatura diagonale dal blu notte al viola.
    for y in 0..h {
        for x in 0..w {
            let t = ((x * 255 / w.max(1)) + (y * 255 / h.max(1))) / 2;
            let r = 0x0B + (t * 0x2A / 255) as u32;
            let g = 0x10 + (t * 0x12 / 255) as u32;
            let b = 0x24 + (t * 0x40 / 255) as u32;
            c.px[y * w + x] = (r << 16) | (g << 8) | b;
        }
    }
    // Cerchi luminosi sfumati.
    let circles = [(w as i32 * 3 / 4, h as i32 / 3, h as i32 / 3, rgb(0x5A, 0xB4, 0xFF)), (w as i32 / 5, h as i32 * 3 / 4, h as i32 / 4, rgb(0xB0, 0x6C, 0xFF))];
    for (cx, cy, r, col) in circles {
        for y in (cy - r).max(0)..(cy + r).min(h as i32) {
            for x in (cx - r).max(0)..(cx + r).min(w as i32) {
                let d2 = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                if d2 < r * r {
                    let a = (40 * (r * r - d2) / (r * r)) as u32;
                    let i = y as usize * w + x as usize;
                    c.px[i] = crate::gfx::blend(c.px[i], col, a);
                }
            }
        }
    }
    let label = "OS Universale";
    let lw = text_width(label);
    c.text((w as i32 - lw) / 2, h as i32 / 2 - 8, label, rgb(0x3C, 0x48, 0x6A));
    c
}

/// Avvia il desktop. Restituisce false (resta la console a schermo intero) se la memoria non basta.
pub fn start(fb: &limine::framebuffer::Framebuffer, mouse_ok: bool) -> bool {
    let (w, h) = (fb.width as usize, fb.height as usize);
    let need = w * h * 4 * 2 + 2 * 1024 * 1024;
    if fb.bpp < 24 || memory::heap_free() < need || w < 640 || h < 480 {
        return false;
    }
    let wide = w >= 1200;
    let tw = if wide { (w as i32 - 560).min(780) } else { (w as i32 - 100).min(780) } as usize;
    let th = (h as i32 - TOPBAR - DOCK_H - 120).min(480) as usize;
    let mut windows = Vec::new();
    windows.push(Window {
        kind: Kind::System,
        title: "Sistema",
        x: w as i32 - 470,
        y: TOPBAR + 24,
        content: Canvas::new(440, 230, C_PANEL),
        visible: wide,
    });
    windows.push(Window {
        kind: Kind::Processes,
        title: "Processi",
        x: w as i32 - 470,
        y: TOPBAR + 300,
        content: Canvas::new(440, 220, C_PANEL),
        visible: wide,
    });
    windows.push(Window {
        kind: Kind::Terminal,
        title: "Terminale",
        x: 40,
        y: TOPBAR + 40,
        content: Canvas::new(tw, th, rgb(0x10, 0x14, 0x1C)),
        visible: true,
    });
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
        wallpaper: wallpaper(w, h),
        windows,
        order: alloc::vec![0, 1, 2],
        mx: w as i32 / 2,
        my: h as i32 / 2,
        left: false,
        drag: None,
        decoder: mouse::Decoder::new(),
        last_second: u64::MAX,
        last_render: 0,
        mouse_ok,
    };
    draw_system(&mut g.windows[0].content, mouse_ok);
    // La console della shell ora disegna dentro la finestra Terminale.
    let term = &mut g.windows[2].content;
    let con = Console::with_buffer(term.px.as_mut_ptr() as *mut u8, term.w, term.h, term.w * 4);
    without_interrupts(|| {
        *console::CONSOLE.lock() = Some(con);
        *GUI.lock() = Some(g);
    });
    DIRTY.store(true, Ordering::Release);
    true
}

#[allow(dead_code)]
pub fn active() -> bool {
    without_interrupts(|| GUI.lock().is_some())
}

fn draw_system(c: &mut Canvas, mouse_ok: bool) {
    c.fill(0, 0, c.w as i32, c.h as i32, C_PANEL);
    let s = memory::STATS.lock();
    let lines = [
        (String::from("OS Universale"), C_ACCENT),
        (format!("Versione {} - Fase 1", env!("CARGO_PKG_VERSION")), C_TEXT),
        (String::from("Microkernel in Rust, x86_64"), C_TEXT),
        (String::new(), C_TEXT),
        (format!("Memoria libera: {} MiB", s.total_usable / 1024 / 1024), C_TEXT),
        (format!("Heap del kernel: {} MiB", s.heap_size / 1024 / 1024), C_TEXT),
        (format!("Mouse PS/2: {}", if mouse_ok { "attivo" } else { "non trovato" }), C_TEXT),
        (String::from("Processi: scheduler preemptive"), C_TEXT),
        (String::new(), C_TEXT),
        (String::from("Trascina le finestre dalla barra del titolo."), C_DIM),
        (String::from("Scrivi nel Terminale: prova 'aiuto'."), C_DIM),
    ];
    for (i, (l, col)) in lines.iter().enumerate() {
        c.text(16, 12 + i as i32 * 19, l, *col);
    }
}

fn draw_processes(c: &mut Canvas) {
    use process::{SCHED, State};
    c.fill(0, 0, c.w as i32, c.h as i32, C_PANEL);
    c.text(16, 10, "PID  NOME         STATO          TICK", C_ACCENT);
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
    fn dock_buttons(&self) -> [(i32, i32, Kind, &'static str); 3] {
        let total = 3 * BTN_W + 2 * 8;
        let x0 = (self.fb.w as i32 - total) / 2;
        let y = self.fb.h as i32 - DOCK_H + 8;
        [
            (x0, y, Kind::Terminal, "Terminale"),
            (x0 + BTN_W + 8, y, Kind::System, "Sistema"),
            (x0 + 2 * (BTN_W + 8), y, Kind::Processes, "Processi"),
        ]
    }

    fn index_of(&self, k: Kind) -> usize {
        self.windows.iter().position(|w| w.kind == k).unwrap_or(0)
    }

    fn raise(&mut self, i: usize) {
        self.order.retain(|&j| j != i);
        self.order.push(i);
    }

    fn handle_mouse(&mut self, ev: mouse::Event) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        self.mx = (self.mx + ev.dx).clamp(0, w - 1);
        self.my = (self.my + ev.dy).clamp(0, h - 1);
        let pressed = ev.left && !self.left;
        let released = !ev.left && self.left;
        self.left = ev.left;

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
        // Dock.
        for (bx, by, kind, _) in self.dock_buttons() {
            if self.mx >= bx && self.mx < bx + BTN_W && self.my >= by && self.my < by + DOCK_H - 16 {
                let i = self.index_of(kind);
                let top = self.order.last() == Some(&i);
                if self.windows[i].visible && top {
                    self.windows[i].visible = false;
                } else {
                    self.windows[i].visible = true;
                    self.raise(i);
                }
                return;
            }
        }
        // Finestre, dalla piu' in alto.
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
            }
            return;
        }
    }

    fn draw_window(back: &mut Canvas, win: &Window, focused: bool) {
        let (x, y, w, h) = (win.x, win.y, win.w(), win.h());
        back.fill_alpha(x + 6, y + 8, w, h, 0, 70); // ombra
        back.round_rect(x, y, w, h, 8, C_BORDER);
        back.round_rect(x + 1, y + 1, w - 2, TITLE, 7, if focused { C_TITLE_ON } else { C_TITLE_OFF });
        back.fill(x + 1, y + TITLE - 6, w - 2, 6, if focused { C_TITLE_ON } else { C_TITLE_OFF });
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
        self.back.px.copy_from_slice(&self.wallpaper.px);
        let top = self.order.last().copied();
        for &i in &self.order {
            if self.windows[i].visible {
                Self::draw_window(&mut self.back, &self.windows[i], Some(i) == top);
            }
        }
        // Barra superiore.
        self.back.fill_alpha(0, 0, w, TOPBAR, C_TOP, 220);
        self.back.text(12, 6, "OS Universale", C_ACCENT);
        let ms = interrupts::uptime_ms();
        let clock = format!("acceso da {:02}:{:02}:{:02}", ms / 3_600_000, (ms / 60_000) % 60, (ms / 1000) % 60);
        let cw = text_width(&clock);
        self.back.text(w - cw - 12, 6, &clock, C_TEXT);
        let nproc = without_interrupts(|| process::SCHED.lock().procs.iter().filter(|p| p.state != process::State::Free).count());
        let info = format!("{} processi", nproc);
        self.back.text(w / 2 - text_width(&info) / 2, 6, &info, C_DIM);
        // Dock.
        let buttons = self.dock_buttons();
        let dx = buttons[0].0 - 10;
        let dw = 3 * BTN_W + 16 + 20;
        self.back.fill_alpha(dx, h - DOCK_H, dw, DOCK_H - 4, C_TOP, 200);
        for (bx, by, kind, label) in buttons {
            let i = self.index_of(kind);
            let on = self.windows[i].visible;
            let hover = self.mx >= bx && self.mx < bx + BTN_W && self.my >= by && self.my < by + DOCK_H - 16;
            self.back.round_rect(bx, by, BTN_W, DOCK_H - 16, 6, if hover { C_TITLE_ON } else { C_TITLE_OFF });
            let lw = text_width(label);
            self.back.text(bx + (BTN_W - lw) / 2, by + 6, label, if on { C_TEXT } else { C_DIM });
            if on {
                self.back.fill(bx + BTN_W / 2 - 8, by + DOCK_H - 19, 16, 2, C_ACCENT);
            }
        }
        // Cursore.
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

    /// Copia il buffer posteriore sullo schermo, convertendo il formato se serve.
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

/// Da chiamare spesso dal ciclo principale: legge il mouse, aggiorna e ridisegna se serve.
pub fn poll() {
    without_interrupts(|| {
        let mut guard = GUI.lock();
        let Some(g) = guard.as_mut() else { return };
        while let Some(ev) = g.decoder.next() {
            g.handle_mouse(ev);
            DIRTY.store(true, Ordering::Release);
        }
        let now = interrupts::uptime_ms();
        if now / 1000 != g.last_second {
            g.last_second = now / 1000;
            let i = g.index_of(Kind::Processes);
            if g.windows[i].visible {
                draw_processes(&mut g.windows[i].content);
            }
            DIRTY.store(true, Ordering::Release);
        }
        if DIRTY.load(Ordering::Acquire) && now >= g.last_render + 20 {
            DIRTY.store(false, Ordering::Release);
            g.last_render = now;
            g.render();
        }
    });
}

#[allow(dead_code)]
pub fn font_cell() -> (usize, usize) {
    (FONT_W, FONT_H)
}
