//! Console grafica sul framebuffer fornito da Limine (GOP in UEFI, VBE in BIOS).

use core::fmt::{self, Write};
use crate::gfx::{FONT_H, FONT_W, mono_dots};
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

const LINE_H: usize = FONT_H + 2;
const MARGIN: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

pub const FG: Color = Color(0xE6, 0xE6, 0xE6);
pub const BG: Color = Color(0x10, 0x14, 0x1C);
pub const ACCENT: Color = Color(0x5A, 0xB4, 0xFF);
pub const DIM: Color = Color(0x8A, 0x94, 0xA6);
pub const OK: Color = Color(0x6C, 0xD4, 0x8A);
pub const WARN: Color = Color(0xFF, 0xC8, 0x57);
pub const ERR: Color = Color(0xFF, 0x6B, 0x6B);

pub struct Console {
    base: *mut u8,
    width: usize,
    height: usize,
    pitch: usize,
    bpp: usize,
    shifts: (u8, u8, u8),
    col: usize,
    row: usize,
    fg: Color,
    /// I caratteri sullo schermo, riga per riga: solo per la finestra del Terminale.
    text: Vec<char>,
    /// Testo scelto con il mouse: prima e ultima casella, contate dall'inizio.
    sel: Option<(usize, usize)>,
    /// Le righe uscite in alto, quante se ne stanno guardando e i pixel da rimettere.
    past: VecDeque<String>,
    back: usize,
    kept: Vec<u32>,
}

unsafe impl Send for Console {}

pub static CONSOLE: Mutex<Option<Console>> = Mutex::new(None);

impl Console {
    pub fn new(fb: &limine::framebuffer::Framebuffer) -> Self {
        let mut c = Console {
            base: fb.address() as *mut u8,
            width: fb.width as usize,
            height: fb.height as usize,
            pitch: fb.pitch as usize,
            bpp: fb.bpp as usize / 8,
            shifts: (fb.red_mask_shift, fb.green_mask_shift, fb.blue_mask_shift),
            col: 0,
            row: 0,
            fg: FG,
            text: Vec::new(),
            sel: None,
            past: VecDeque::new(),
            back: 0,
            kept: Vec::new(),
        };
        c.clear();
        c
    }

    /// Console che disegna in un buffer in memoria (pixel 0x00RRGGBB), per esempio una finestra.
    pub fn with_buffer(base: *mut u8, width: usize, height: usize, pitch: usize) -> Self {
        let mut c = Console { base, width, height, pitch, bpp: 4, shifts: (16, 8, 0), col: 0, row: 0, fg: FG, text: Vec::new(), sel: None, past: VecDeque::new(), back: 0, kept: Vec::new() };
        c.text = alloc::vec![' '; c.cols() * c.rows()];
        c.clear();
        c
    }

    pub fn resolution(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn cols(&self) -> usize {
        (self.width - 2 * MARGIN) / FONT_W
    }

    fn rows(&self) -> usize {
        (self.height - 2 * MARGIN) / LINE_H
    }

    fn pack(&self, c: Color) -> u32 {
        ((c.0 as u32) << self.shifts.0) | ((c.1 as u32) << self.shifts.1) | ((c.2 as u32) << self.shifts.2)
    }

    #[inline]
    fn put(&mut self, x: usize, y: usize, c: Color) {
        if x >= self.width || y >= self.height {
            return;
        }
        let off = y * self.pitch + x * self.bpp;
        let px = self.pack(c);
        unsafe {
            match self.bpp {
                4 => (self.base.add(off) as *mut u32).write_volatile(px),
                3 => {
                    let b = px.to_le_bytes();
                    for i in 0..3 {
                        self.base.add(off + i).write_volatile(b[i]);
                    }
                }
                _ => {}
            }
        }
    }

    pub fn fill_rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: Color) {
        for yy in y..(y + h).min(self.height) {
            for xx in x..(x + w).min(self.width) {
                self.put(xx, yy, c);
            }
        }
    }

    /// Guarda le righe gia' passate: `up` positivo va indietro, `i32::MIN` torna in fondo.
    pub fn view(&mut self, up: i32) {
        if self.text.is_empty() {
            return;
        }
        let to = if up == i32::MIN { 0 } else { (self.back as i32 + up).clamp(0, self.past.len() as i32) as usize };
        if to == self.back {
            return;
        }
        let n = self.pitch / 4 * self.height;
        let px = self.base as *mut u32;
        if self.back == 0 {
            self.kept = unsafe { core::slice::from_raw_parts(px, n) }.to_vec();
        }
        self.back = to;
        self.sel = None;
        if to == 0 {
            unsafe { core::ptr::copy_nonoverlapping(self.kept.as_ptr(), px, n) };
            self.kept = Vec::new();
            return;
        }
        let (cols, rows) = (self.cols(), self.rows());
        let text = core::mem::take(&mut self.text);
        let fg = core::mem::replace(&mut self.fg, FG);
        self.text = alloc::vec![' '; text.len()];
        let (w, h) = (self.width, self.height);
        self.fill_rect(0, 0, w, h, BG);
        let first = self.past.len() - to;
        for r in 0..rows {
            let line: Vec<char> = match self.past.get(first + r) {
                Some(l) => l.chars().take(cols).collect(),
                None => {
                    let k = first + r - self.past.len();
                    text[k * cols..(k + 1) * cols].to_vec()
                }
            };
            for (c, ch) in line.into_iter().enumerate().filter(|x| x.1 != ' ') {
                self.draw_char(ch, c, r);
            }
        }
        (self.text, self.fg) = (text, fg);
    }

    /// Altri pixel, di un'altra misura: si riscrivono le ultime righe.
    pub fn rebuffer(&mut self, base: *mut u8, width: usize, height: usize, pitch: usize) {
        self.view(i32::MIN);
        let cols = self.cols();
        let mut lines: Vec<String> = self.past.drain(..).collect();
        for r in 0..self.row {
            lines.push(self.text[r * cols..(r + 1) * cols].iter().collect::<String>().trim_end().into());
        }
        let last: String = self.text[self.row * cols..self.row * cols + self.col.min(cols)].iter().collect();
        (self.base, self.width, self.height, self.pitch) = (base, width, height, pitch);
        self.text = alloc::vec![' '; self.cols() * self.rows()];
        self.clear();
        let fg = core::mem::replace(&mut self.fg, FG);
        for l in lines {
            for c in l.chars() {
                self.put_char(c);
            }
            self.put_char('\n');
        }
        self.fg = fg;
        for c in last.chars() {
            self.put_char(c);
        }
    }

    pub fn clear(&mut self) {
        self.back = 0;
        self.kept = Vec::new();
        self.past.clear();
        let (w, h) = (self.width, self.height);
        self.fill_rect(0, 0, w, h, BG);
        self.col = 0;
        self.row = 0;
        self.text.fill(' ');
        self.sel = None;
    }

    /// Il mouse sceglie il testo: `start` al primo punto, poi l'altro capo.
    pub fn select(&mut self, x: i32, y: i32, start: bool) {
        if self.text.is_empty() {
            return;
        }
        let row = ((y - MARGIN as i32).max(0) as usize / LINE_H).min(self.rows() - 1);
        let col = ((x - MARGIN as i32).max(0) as usize / FONT_W).min(self.cols() - 1);
        let at = row * self.cols() + col;
        self.sel = Some((if start { at } else { self.sel.map(|s| s.0).unwrap_or(at) }, at));
    }

    pub fn select_all(&mut self) {
        let end = self.row * self.cols() + self.col;
        self.sel = Some((0, end.min(self.text.len().saturating_sub(1))));
    }

    pub fn unselect(&mut self) {
        self.sel = None;
    }

    /// I rettangoli da evidenziare. Un clic senza trascinare non sceglie niente.
    pub fn selected(&self, mut f: impl FnMut(i32, i32, i32, i32)) {
        let Some((a, b)) = self.sel.filter(|s| s.0 != s.1).map(|s| (s.0.min(s.1), s.0.max(s.1))) else { return };
        let n = self.cols();
        for r in a / n..=b / n {
            let (from, to) = (if r == a / n { a % n } else { 0 }, if r == b / n { b % n } else { n - 1 });
            f((MARGIN + from * FONT_W) as i32, (MARGIN + r * LINE_H) as i32, ((to - from + 1) * FONT_W) as i32, LINE_H as i32);
        }
    }

    pub fn chosen_text(&self) -> String {
        let mut s = String::new();
        let Some((a, b)) = self.sel.filter(|s| s.0 != s.1).map(|s| (s.0.min(s.1), s.0.max(s.1))) else { return s };
        let n = self.cols();
        for r in a / n..=b / n {
            let line: String = self.text[a.max(r * n)..=b.min(r * n + n - 1)].iter().collect();
            s.push_str(line.trim_end());
            // Una riga piena continua in quella dopo.
            if r < b / n && self.text[r * n + n - 1] == ' ' {
                s.push('\n');
            }
        }
        String::from(s.trim_end())
    }

    pub fn set_color(&mut self, c: Color) {
        self.fg = c;
    }

    fn blend(a: Color, b: Color, t: u8) -> Color {
        let m = |x: u8, y: u8| ((x as u16 * (255 - t) as u16 + y as u16 * t as u16) / 255) as u8;
        Color(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
    }

    fn draw_char(&mut self, ch: char, col: usize, row: usize) {
        let x0 = MARGIN + col * FONT_W;
        let y0 = MARGIN + row * LINE_H;
        self.fill_rect(x0, y0, FONT_W, LINE_H, BG);
        let k = row * self.cols() + col;
        if let Some(t) = self.text.get_mut(k) {
            *t = ch;
        }
        let fg = self.fg;
        mono_dots(ch, |dx, dy, v| self.put(x0 + dx, y0 + dy, Self::blend(BG, fg, v)));
    }

    fn newline(&mut self) {
        self.col = 0;
        self.row += 1;
        if self.row >= self.rows() {
            self.scroll();
            self.row = self.rows() - 1;
        }
    }

    fn scroll(&mut self) {
        let top = MARGIN * self.pitch;
        let line_bytes = LINE_H * self.pitch;
        let used = self.rows() * line_bytes;
        unsafe {
            core::ptr::copy(self.base.add(top + line_bytes), self.base.add(top), used - line_bytes);
        }
        let n = self.cols();
        if self.text.len() > n {
            self.past.push_back(self.text[..n].iter().collect::<String>().trim_end().into());
            if self.past.len() > 2000 {
                self.past.pop_front();
            }
            self.text.copy_within(n.., 0);
            let l = self.text.len();
            self.text[l - n..].fill(' ');
            // Quello che esce in alto non si puo' piu' copiare.
            self.sel = self.sel.and_then(|s| Some((s.0.checked_sub(n)?, s.1.checked_sub(n)?)));
        }
        let y = MARGIN + (self.rows() - 1) * LINE_H;
        let w = self.width;
        self.fill_rect(0, y, w, LINE_H, BG);
    }

    pub fn backspace(&mut self) {
        self.view(i32::MIN);
        if self.col == 0 && self.row > 0 {
            // La riga scritta andava a capo.
            self.row -= 1;
            self.col = self.cols();
        }
        if self.col > 0 {
            self.col -= 1;
            let (c, r) = (self.col, self.row);
            self.draw_char(' ', c, r);
        }
    }

    pub fn put_char(&mut self, ch: char) {
        self.view(i32::MIN);
        match ch {
            '\n' => self.newline(),
            '\r' => self.col = 0,
            '\t' => {
                for _ in 0..4 {
                    self.put_char(' ');
                }
            }
            c => {
                if self.col >= self.cols() {
                    self.newline();
                }
                let (cc, r) = (self.col, self.row);
                self.draw_char(c, cc, r);
                self.col += 1;
            }
        }
    }

    pub fn draw_cursor(&mut self, on: bool) {
        if self.back > 0 {
            return;
        }
        let x0 = MARGIN + self.col * FONT_W;
        let y0 = MARGIN + self.row * LINE_H + FONT_H;
        let c = if on { self.fg } else { BG };
        self.fill_rect(x0, y0, FONT_W, 2, c);
    }
}

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for ch in s.chars() {
            self.put_char(ch);
        }
        Ok(())
    }
}
