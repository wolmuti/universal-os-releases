//! Console grafica sul framebuffer fornito da Limine (GOP in UEFI, VBE in BIOS).

use core::fmt::{self, Write};
use noto_sans_mono_bitmap::{FontWeight, RasterHeight, get_raster, get_raster_width};
use spin::Mutex;

const FONT_H: usize = 16;
const FONT_W: usize = get_raster_width(FontWeight::Regular, RasterHeight::Size16);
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
        };
        c.clear();
        c
    }

    /// Console che disegna in un buffer in memoria (pixel 0x00RRGGBB), per esempio una finestra.
    pub fn with_buffer(base: *mut u8, width: usize, height: usize, pitch: usize) -> Self {
        let mut c = Console { base, width, height, pitch, bpp: 4, shifts: (16, 8, 0), col: 0, row: 0, fg: FG };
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

    pub fn clear(&mut self) {
        let (w, h) = (self.width, self.height);
        self.fill_rect(0, 0, w, h, BG);
        self.col = 0;
        self.row = 0;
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
        let glyph = get_raster(ch, FontWeight::Regular, RasterHeight::Size16)
            .or_else(|| get_raster('?', FontWeight::Regular, RasterHeight::Size16));
        self.fill_rect(x0, y0, FONT_W, LINE_H, BG);
        if let Some(g) = glyph {
            for (dy, line) in g.raster().iter().enumerate() {
                for (dx, &v) in line.iter().enumerate() {
                    if v > 0 {
                        let c = Self::blend(BG, self.fg, v);
                        self.put(x0 + dx, y0 + dy, c);
                    }
                }
            }
        }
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
        let y = MARGIN + (self.rows() - 1) * LINE_H;
        let w = self.width;
        self.fill_rect(0, y, w, LINE_H, BG);
    }

    pub fn backspace(&mut self) {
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
