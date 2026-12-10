//! Grafica 2D di base su buffer in memoria (pixel 0x00RRGGBB).

use alloc::vec;
use alloc::vec::Vec;
use noto_sans_mono_bitmap::{FontWeight, RasterHeight, get_raster, get_raster_width};

pub const FONT_W: usize = get_raster_width(FontWeight::Regular, RasterHeight::Size16);
pub const FONT_H: usize = 16;

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

#[inline]
pub fn blend(bg: u32, fg: u32, a: u32) -> u32 {
    let ch = |s: u32| {
        let b = (bg >> s) & 0xFF;
        let f = (fg >> s) & 0xFF;
        ((b * (255 - a) + f * a) / 255) << s
    };
    ch(16) | ch(8) | ch(0)
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, color: u32) -> Self {
        Canvas { w, h, px: vec![color; w * h] }
    }

    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = ((x + w).max(0) as usize).min(self.w);
        let y1 = ((y + h).max(0) as usize).min(self.h);
        if x0 >= x1 {
            return;
        }
        for yy in y0..y1 {
            self.px[yy * self.w + x0..yy * self.w + x1].fill(c);
        }
    }

    /// Rettangolo semitrasparente (alpha 0-255).
    pub fn fill_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: u32) {
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = ((x + w).max(0) as usize).min(self.w);
        let y1 = ((y + h).max(0) as usize).min(self.h);
        for yy in y0..y1 {
            for xx in x0..x1 {
                let i = yy * self.w + xx;
                self.px[i] = blend(self.px[i], c, a);
            }
        }
    }

    /// Rettangolo con angoli arrotondati (raggio r).
    pub fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        for yy in 0..h {
            let dy = if yy < r { r - yy } else if yy >= h - r { yy - (h - r - 1) } else { 0 };
            let mut inset = 0;
            if dy > 0 {
                while inset < r {
                    let dx = r - inset;
                    if dx * dx + dy * dy <= r * r + r {
                        break;
                    }
                    inset += 1;
                }
            }
            self.fill(x + inset, y + yy, w - 2 * inset, 1, c);
        }
    }

    #[allow(dead_code)]
    pub fn rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }

    /// Scrive testo con antialiasing; restituisce la larghezza in pixel.
    pub fn text(&mut self, x: i32, y: i32, s: &str, c: u32) -> i32 {
        let mut cx = x;
        for ch in s.chars() {
            if let Some(g) = get_raster(ch, FontWeight::Regular, RasterHeight::Size16)
                .or_else(|| get_raster('?', FontWeight::Regular, RasterHeight::Size16))
            {
                for (dy, line) in g.raster().iter().enumerate() {
                    for (dx, &v) in line.iter().enumerate() {
                        if v > 0 {
                            let px = cx + dx as i32;
                            let py = y + dy as i32;
                            if px >= 0 && py >= 0 && (px as usize) < self.w && (py as usize) < self.h {
                                let i = py as usize * self.w + px as usize;
                                self.px[i] = blend(self.px[i], c, v as u32);
                            }
                        }
                    }
                }
            }
            cx += FONT_W as i32;
        }
        cx - x
    }

    /// Copia un'altra tela in (x, y), con ritaglio.
    pub fn blit(&mut self, src: &Canvas, x: i32, y: i32) {
        for sy in 0..src.h as i32 {
            let dy = y + sy;
            if dy < 0 || dy as usize >= self.h {
                continue;
            }
            let sx0 = (-x).max(0);
            let sx1 = (src.w as i32).min(self.w as i32 - x);
            if sx0 >= sx1 {
                continue;
            }
            let d = dy as usize * self.w + (x + sx0) as usize;
            let s = sy as usize * src.w + sx0 as usize;
            let n = (sx1 - sx0) as usize;
            self.px[d..d + n].copy_from_slice(&src.px[s..s + n]);
        }
    }
}

pub fn text_width(s: &str) -> i32 {
    (s.chars().count() * FONT_W) as i32
}
