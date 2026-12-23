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
    /// Zona in cui si puo' disegnare: (x0, y0, x1, y1).
    pub clip: (i32, i32, i32, i32),
}

impl Canvas {
    pub fn new(w: usize, h: usize, color: u32) -> Self {
        Canvas { w, h, px: vec![color; w * h], clip: (0, 0, w as i32, h as i32) }
    }

    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if x >= self.clip.0 && y >= self.clip.1 && x < self.clip.2 && y < self.clip.3 {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let x0 = x.max(self.clip.0) as usize;
        let y0 = y.max(self.clip.1) as usize;
        let x1 = (x + w).min(self.clip.2).max(0) as usize;
        let y1 = (y + h).min(self.clip.3).max(0) as usize;
        if x0 >= x1 {
            return;
        }
        for yy in y0..y1 {
            self.px[yy * self.w + x0..yy * self.w + x1].fill(c);
        }
    }

    /// Rettangolo semitrasparente (alpha 0-255).
    pub fn fill_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: u32) {
        let x0 = x.max(self.clip.0) as usize;
        let y0 = y.max(self.clip.1) as usize;
        let x1 = (x + w).min(self.clip.2).max(0) as usize;
        let y1 = (y + h).min(self.clip.3).max(0) as usize;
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
        if y >= self.clip.3 || y + FONT_H as i32 <= self.clip.1 {
            return text_width(s);
        }
        for ch in s.chars() {
            if cx >= self.clip.2 || cx + FONT_W as i32 <= self.clip.0 {
                cx += FONT_W as i32;
                continue;
            }
            if let Some(g) = get_raster(ch, FontWeight::Regular, RasterHeight::Size16)
                .or_else(|| get_raster('?', FontWeight::Regular, RasterHeight::Size16))
            {
                for (dy, line) in g.raster().iter().enumerate() {
                    for (dx, &v) in line.iter().enumerate() {
                        if v > 0 {
                            let px = cx + dx as i32;
                            let py = y + dy as i32;
                            if px >= self.clip.0 && py >= self.clip.1 && px < self.clip.2 && py < self.clip.3 {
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
        self.blit_raw(src.px.as_ptr(), src.w, src.w as i32, src.h as i32, x, y);
    }

    /// Copia un'immagine `w` x `h` (righe lunghe `stride` pixel) in (x, y).
    pub fn blit_raw(&mut self, src: *const u32, stride: usize, w: i32, h: i32, x: i32, y: i32) {
        let (x0, x1) = (x.max(self.clip.0), (x + w).min(self.clip.2));
        let (y0, y1) = (y.max(self.clip.1), (y + h).min(self.clip.3));
        if x0 >= x1 {
            return;
        }
        for dy in y0..y1 {
            let d = dy as usize * self.w + x0 as usize;
            let s = (dy - y) as usize * stride + (x0 - x) as usize;
            let n = (x1 - x0) as usize;
            unsafe { core::ptr::copy_nonoverlapping(src.add(s), self.px[d..d + n].as_mut_ptr(), n) };
        }
    }

    /// Come `blit_raw`, con trasparenza: `a` per tutta l'immagine e, se `per_pixel`, quella di ogni
    /// punto (con i colori gia' moltiplicati, come li passano i programmi Windows).
    #[allow(clippy::too_many_arguments)]
    pub fn blend_raw(&mut self, src: *const u32, stride: usize, w: i32, h: i32, x: i32, y: i32, a: u32, per_pixel: bool) {
        for yy in y.max(self.clip.1)..(y + h).min(self.clip.3) {
            for xx in x.max(self.clip.0)..(x + w).min(self.clip.2) {
                let p = unsafe { *src.add((yy - y) as usize * stride + (xx - x) as usize) };
                let i = yy as usize * self.w + xx as usize;
                if per_pixel {
                    let k = 255 - (p >> 24) * a / 255;
                    let ch = |s: u32| (((p >> s & 0xFF) * a + (self.px[i] >> s & 0xFF) * k) / 255).min(255) << s;
                    self.px[i] = ch(16) | ch(8) | ch(0);
                } else {
                    self.px[i] = blend(self.px[i], p & 0xFF_FFFF, a);
                }
            }
        }
    }
}

pub fn text_width(s: &str) -> i32 {
    (s.chars().count() * FONT_W) as i32
}
