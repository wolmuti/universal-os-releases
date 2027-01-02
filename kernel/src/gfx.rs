//! Grafica 2D di base su buffer in memoria (pixel 0x00RRGGBB).

use alloc::vec;
use alloc::vec::Vec;

/// Larghezza di una colonna del Navigatore: quella delle lettere a larghezza fissa.
pub const FONT_W: usize = 8;
pub const FONT_H: usize = 16;

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

#[inline]
#[optimize(speed)]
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
    #[optimize(speed)]
    pub fn new(w: usize, h: usize, color: u32) -> Self {
        Canvas { w, h, px: vec![color; w * h], clip: (0, 0, w as i32, h as i32) }
    }

    #[inline]
    #[optimize(speed)]
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if x >= self.clip.0 && y >= self.clip.1 && x < self.clip.2 && y < self.clip.3 {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    #[optimize(speed)]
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
    #[optimize(speed)]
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

    /// Rettangolo con angoli arrotondati (raggio r) e bordi sfumati.
    #[optimize(speed)]
    pub fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        self.round_with(x, y, w, h, r, 255, |_, _, _| c);
    }
    #[optimize(speed)]
    pub fn round_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32, a: u32) {
        self.round_with(x, y, w, h, r, a, |_, _, _| c);
    }

    /// Riquadro arrotondato colorato punto per punto: `paint(x, y, sotto)`, con x e y dal suo angolo.
    #[optimize(speed)]
    pub fn round_with(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, a: u32, paint: impl Fn(i32, i32, u32) -> u32) {
        let r = r.min(w / 2).min(h / 2).max(0);
        for yy in (self.clip.1 - y).max(0)..h.min(self.clip.3 - y) {
            let row = (y + yy) as usize * self.w;
            for xx in (self.clip.0 - x).max(0)..w.min(self.clip.2 - x) {
                let k = corner(xx, yy, w, h, r) * a / 255;
                if k == 0 {
                    continue;
                }
                let i = row + (x + xx) as usize;
                let c = paint(xx, yy, self.px[i]);
                self.px[i] = if k >= 255 { c } else { blend(self.px[i], c, k) };
            }
        }
    }

    /// Vetro: lo sfondo sfocato, velato di `tint`, con il filo di luce sul bordo.
    #[allow(clippy::too_many_arguments)]
    #[optimize(speed)]
    pub fn glass(&mut self, soft: &Canvas, x: i32, y: i32, w: i32, h: i32, r: i32, tint: u32, a: u32, edge: u32) {
        let (sw, sh) = (soft.w as i32 - 1, soft.h as i32 - 1);
        self.round_with(x, y, w, h, r, 255, |xx, yy, _| {
            let g = blend(soft.px[(y + yy).clamp(0, sh) as usize * soft.w + (x + xx).clamp(0, sw) as usize], tint, a);
            let near = xx < r || yy < r || xx >= w - r || yy >= h - r;
            let inside = if near && w > 2 && h > 2 { if xx == 0 || yy == 0 || xx == w - 1 || yy == h - 1 { 0 } else { corner(xx - 1, yy - 1, w - 2, h - 2, r - 1) } } else { 255 };
            if inside == 255 {
                return g;
            }
            // Piu' chiaro in alto, dove batte la luce.
            let e = edge * (h - yy / 2) as u32 / h as u32;
            blend(g, 0xFF_FFFF, e * (255 - inside) / 255)
        });
    }

    /// Icona a colori: un riquadro sfumato con il disegno bianco sopra.
    #[optimize(speed)]
    pub fn tile(&mut self, i: Icon, x: i32, y: i32, s: i32, c: u32) {
        let (top, low) = tile_colours(c);
        self.shade(x, y, s, s, s * 27 / 100, top, low);
        let k = s * 54 / 100;
        self.icon_at(i, x + (s - k) / 2, y + (s - k) / 2, k, 0xFF_FFFF);
    }

    /// Sfumatura dall'alto in basso, con un filo di luce in cima.
    #[allow(clippy::too_many_arguments)]
    #[optimize(speed)]
    pub fn shade(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, top: u32, low: u32) {
        self.round_with(x, y, w, h, r, 255, |xx, yy, _| {
            let c = blend(top, low, ((yy * 4 + xx) * 255 / (h * 4 + w)) as u32);
            if yy == 0 || yy == 1 && corner(xx, 0, w, h, r) < 255 { blend(c, 0xFF_FFFF, 90) } else { c }
        });
    }

    /// Gli angoli di un riquadro, da rimettere con `corners_back` dopo averci disegnato sopra.
    #[optimize(speed)]
    pub fn corners(&self, x: i32, y: i32, w: i32, h: i32, r: i32, all: bool) -> Vec<(i32, i32, u32, u32)> {
        let mut v = Vec::new();
        for yy in (0..r).filter(|_| all).chain(h - r..h) {
            for xx in (0..r).chain(w - r..w) {
                let k = corner(xx, yy, w, h, r);
                let (px, py) = (x + xx, y + yy);
                if k < 255 && px >= self.clip.0 && py >= self.clip.1 && px < self.clip.2 && py < self.clip.3 {
                    v.push((px, py, self.px[py as usize * self.w + px as usize], 255 - k));
                }
            }
        }
        v
    }
    /// I punti di una zona, per rimetterli (in parte) con `blend_zone`.
    #[optimize(speed)]
    pub fn copy_zone(&self, z: (i32, i32, i32, i32)) -> Vec<u32> {
        let mut v = Vec::new();
        for y in z.1..z.3 {
            v.extend_from_slice(&self.px[y as usize * self.w + z.0 as usize..y as usize * self.w + z.2.max(z.0) as usize]);
        }
        v
    }
    #[optimize(speed)]
    pub fn blend_zone(&mut self, z: (i32, i32, i32, i32), old: &[u32], a: u32) {
        let w = (z.2 - z.0).max(0) as usize;
        for (k, y) in (z.1..z.3).enumerate() {
            let row = &mut self.px[y as usize * self.w + z.0 as usize..y as usize * self.w + z.0 as usize + w];
            for (p, o) in row.iter_mut().zip(&old[k * w..(k + 1) * w]) {
                *p = blend(*p, *o, a);
            }
        }
    }
    #[optimize(speed)]
    pub fn corners_back(&mut self, v: &[(i32, i32, u32, u32)]) {
        for &(x, y, c, k) in v {
            let i = y as usize * self.w + x as usize;
            self.px[i] = blend(self.px[i], c, k);
        }
    }

    /// Copia una tela facendo diventare vetro i suoi colori di fondo: (colore, velatura).
    #[optimize(speed)]
    pub fn blit_glass(&mut self, src: &Canvas, soft: &Canvas, x: i32, y: i32, keys: &[(u32, u32)]) {
        let (x0, x1) = (x.max(self.clip.0), (x + src.w as i32).min(self.clip.2));
        let (y0, y1) = (y.max(self.clip.1), (y + src.h as i32).min(self.clip.3));
        for yy in y0..y1 {
            for xx in x0..x1 {
                let p = src.px[(yy - y) as usize * src.w + (xx - x) as usize] & 0xFF_FFFF;
                let i = yy as usize * self.w + xx as usize;
                let mut out = p;
                for &(k, a) in keys {
                    let d = |s: u32| ((p >> s & 255) as i32 - (k >> s & 255) as i32).unsigned_abs();
                    let far = d(16) + d(8) + d(0);
                    // I bordi delle lettere sono vicini al colore di fondo: passano al vetro poco alla volta.
                    if far < 64 {
                        let g = blend(soft.px[yy as usize * soft.w + xx as usize], k, a);
                        out = if far == 0 { g } else { blend(p, g, 255 - far * 4) };
                        break;
                    }
                }
                self.px[i] = out;
            }
        }
    }

    #[allow(dead_code)]
    /// Ombra morbida attorno a un riquadro arrotondato: si disegna solo fuori, prima del riquadro.
    #[optimize(speed)]
    pub fn shadow(&mut self, x: i32, y: i32, w: i32, h: i32, size: i32, a: u32) {
        let r = 12;
        for yy in (y - size).max(self.clip.1)..(y + h + size).min(self.clip.3) {
            let dy = (y + r - yy).max(yy - (y + h - 1 - r)).max(0);
            for xx in (x - size).max(self.clip.0)..(x + w + size).min(self.clip.2) {
                let dx = (x + r - xx).max(xx - (x + w - 1 - r)).max(0);
                // L'interno lo copre la finestra, tranne in fondo: l'ombra e' spostata in basso.
                if (dx == 0 && dy < r || dy == 0 && dx < r) && yy < y + h - 24 {
                    continue;
                }
                let d = if dx == 0 { dy * 16 } else if dy == 0 { dx * 16 } else { ((dx * dx + dy * dy) as u32 * 256).isqrt() as i32 } - r * 16;
                let k = (size * 16 - d.max(0)).max(0) as u32;
                if k > 0 {
                    let i = yy as usize * self.w + xx as usize;
                    self.px[i] = blend(self.px[i], 0, a * k / (size as u32 * 16) * k / (size as u32 * 16));
                }
            }
        }
    }

    #[optimize(speed)]
    pub fn rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }

    /// Scrive testo con il carattere dell'interfaccia; restituisce la larghezza in pixel.
    #[optimize(speed)]
    pub fn text(&mut self, x: i32, y: i32, s: &str, c: u32) -> i32 {
        self.write(Font::Ui, x, y, s, c)
    }

    #[optimize(speed)]
    pub fn write(&mut self, f: Font, x: i32, y: i32, s: &str, c: u32) -> i32 {
        let t = table(f);
        if y >= self.clip.3 || y + t.line as i32 + 4 <= self.clip.1 {
            return width(f, s);
        }
        if crate::parla::LISTEN.load(core::sync::atomic::Ordering::Relaxed) {
            crate::parla::heard(x, y, s);
        }
        let mut at = x * 64;
        let mut before = '\0';
        let thick = weight(c);
        for ch in s.chars() {
            let g = t.glyph(ch);
            at += t.pair(before, ch);
            before = ch;
            // Quale dei quattro disegni, a un quarto di pixel l'uno dall'altro.
            let near = at + 8;
            let dots = g.at + (near >> 4 & 3) as usize * g.w as usize * g.h as usize;
            let (gx, gy) = ((near >> 6) + g.left as i32, y + t.base as i32 + g.top as i32);
            for dy in 0..g.h as i32 {
                let py = gy + dy;
                if py < self.clip.1 || py >= self.clip.3 {
                    continue;
                }
                for dx in 0..g.w as i32 {
                    let px = gx + dx;
                    let v = t.dots[dots + (dy * g.w as i32 + dx) as usize];
                    if v > 0 && px >= self.clip.0 && px < self.clip.2 {
                        let i = py as usize * self.w + px as usize;
                        self.px[i] = blend(self.px[i], c, thick[v as usize] as u32);
                    }
                }
            }
            at += g.adv as i32;
        }
        (at + 63 >> 6) - x
    }

    /// Testo a larghezza fissa (8 pixel), per codice e tabelle.
    #[optimize(speed)]
    pub fn mono(&mut self, x: i32, y: i32, s: &str, c: u32) {
        self.write(Font::Mono, x, y, s, c);
    }

    /// Icona 24x24 di un solo colore.
    #[optimize(speed)]
    pub fn icon(&mut self, i: Icon, x: i32, y: i32, c: u32) {
        let d = &ICONS[i as usize * 576..i as usize * 576 + 576];
        for (k, &v) in d.iter().enumerate() {
            let (px, py) = (x + k as i32 % 24, y + k as i32 / 24);
            if v > 0 && px >= self.clip.0 && py >= self.clip.1 && px < self.clip.2 && py < self.clip.3 {
                let i = py as usize * self.w + px as usize;
                self.px[i] = blend(self.px[i], c, v as u32);
            }
        }
    }

    /// Icona in una misura qualsiasi fino a 40 pixel (oltre si ingrandisce).
    #[optimize(speed)]
    pub fn icon_at(&mut self, i: Icon, x: i32, y: i32, s: i32, c: u32) {
        const B: i32 = 40;
        let d = &BIG[i as usize * 1600..i as usize * 1600 + 1600];
        for yy in (self.clip.1 - y).max(0)..s.min(self.clip.3 - y) {
            for xx in (self.clip.0 - x).max(0)..s.min(self.clip.2 - x) {
                // Media dei punti coperti, in sedicesimi.
                let (l, r, t, b) = (xx * B * 16 / s, (xx + 1) * B * 16 / s, yy * B * 16 / s, (yy + 1) * B * 16 / s);
                let (mut sum, mut all) = (0u32, 0u32);
                for v in t >> 4..=(b - 1 >> 4).min(B - 1) {
                    let ky = (b.min(v * 16 + 16) - t.max(v * 16)) as u32;
                    for u in l >> 4..=(r - 1 >> 4).min(B - 1) {
                        let k = ky * (r.min(u * 16 + 16) - l.max(u * 16)) as u32;
                        sum += d[(v * B + u) as usize] as u32 * k;
                        all += k;
                    }
                }
                let v = sum / all.max(1);
                if v > 0 {
                    let i = (y + yy) as usize * self.w + (x + xx) as usize;
                    self.px[i] = blend(self.px[i], c, v);
                }
            }
        }
    }

    /// Grafico: valori a distanza uguale, in sedicesimi di pixel dal basso; sotto la linea il colore e' velato di `under`.
    #[optimize(speed)]
    pub fn chart(&mut self, x: i32, y: i32, w: i32, h: i32, v: &[i32], c: u32, under: u32) {
        let at = |i: i32| {
            let p = i.clamp(0, w - 1) * (v.len() as i32 - 1) * 256 / (w - 1).max(1);
            let (k, f) = ((p >> 8) as usize, p & 255);
            h * 16 - (v[k] * (256 - f) + v.get(k + 1).unwrap_or(&v[k]) * f) / 256 - 12
        };
        for i in 0..w {
            let (a, b, z) = (at(i - 1), at(i), at(i + 1));
            // La linea copre tutto il tratto fra le mezze vie dai vicini, cosi' non si spezza nelle salite.
            let (l, r) = ((a + b) / 2, (b + z) / 2);
            let (t, e) = (l.min(r).min(b) - 11, l.max(r).max(b) + 11);
            for j in (t >> 4).max(0)..h {
                let on = ((j * 16 + 16).min(e) - (j * 16).max(t)).max(0) as u32 * 16;
                if under > 0 && j * 16 > b {
                    self.fill_alpha(x + i, y + j, 1, 1, c, under);
                }
                if on > 0 {
                    self.fill_alpha(x + i, y + j, 1, 1, c, on.min(255));
                } else if under == 0 {
                    break;
                }
            }
        }
    }

    /// Cerchio con i bordi sfumati: pieno, o solo il contorno se `thick4` > 0. Misure in quarti di pixel.
    #[optimize(speed)]
    pub fn circle(&mut self, cx4: i32, cy4: i32, r4: i32, thick4: i32, c: u32) {
        let (x0, x1) = ((cx4 - r4) / 4 - 1, (cx4 + r4) / 4 + 1);
        let (y0, y1) = ((cy4 - r4) / 4 - 1, (cy4 + r4) / 4 + 1);
        let inner = if thick4 > 0 { (r4 - thick4).max(0) } else { 0 };
        let (out2, in2) = (r4 * r4, inner * inner);
        for y in y0.max(self.clip.1)..=y1.min(self.clip.3 - 1) {
            for x in x0.max(self.clip.0)..=x1.min(self.clip.2 - 1) {
                // Lontano dal bordo basta il centro del pixel.
                let (dx, dy) = (x * 4 + 2 - cx4, y * 4 + 2 - cy4);
                let d = dx * dx + dy * dy;
                let far = |r: i32| (d - r * r).abs() > 16 * r.max(1) / 2 + 64;
                let n = if far(r4) && (inner == 0 || far(inner)) {
                    if d < out2 && d >= in2 { 16 } else { 0 }
                } else {
                    let mut n = 0;
                    for sy in 0..4 {
                        for sx in 0..4 {
                            let (dx, dy) = ((x * 4 + sx) * 2 + 1 - cx4 * 2, (y * 4 + sy) * 2 + 1 - cy4 * 2);
                            let d = dx * dx + dy * dy;
                            n += (d < out2 * 4 && d >= in2 * 4) as u32;
                        }
                    }
                    n
                };
                if n > 0 {
                    let i = y as usize * self.w + x as usize;
                    self.px[i] = blend(self.px[i], c, (n * 16).min(255));
                }
            }
        }
    }

    /// Alone attorno a un cerchio: pieno fino al raggio `r`, poi sfuma in `size` pixel.
    #[allow(clippy::too_many_arguments)]
    #[optimize(speed)]
    pub fn glow(&mut self, cx: i32, cy: i32, r: i32, size: i32, c: u32, a: u32) {
        let m = r + size;
        for y in (cy - m).max(self.clip.1)..(cy + m).min(self.clip.3) {
            for x in (cx - m).max(self.clip.0)..(cx + m).min(self.clip.2) {
                let d = ((((x - cx).pow(2) + (y - cy).pow(2)) * 64) as u32).isqrt() as i32;
                let k = (m * 8 - d).clamp(0, size * 8) as u32;
                if k > 0 {
                    let i = y as usize * self.w + x as usize;
                    let q = size as u32 * 8;
                    self.px[i] = blend(self.px[i], c, a * k / q * k / q);
                }
            }
        }
    }

    /// Il contorno sfumato di un'ellisse.
    #[optimize(speed)]
    pub fn ellipse(&mut self, cx: i32, cy: i32, rx: i32, ry: i32, c: u32, a: u32) {
        let (a2, b2) = ((rx * rx) as i64 * 4, (ry * ry) as i64 * 4);
        // Oltre questo valore si e' di sicuro lontani dal bordo.
        let far = 4 * rx.max(ry) as i64 * a2.max(b2);
        for y in (cy - ry - 2).max(self.clip.1)..(cy + ry + 2).min(self.clip.3) {
            for x in (cx - rx - 2).max(self.clip.0)..(cx + rx + 2).min(self.clip.2) {
                let (dx, dy) = (((x - cx) * 2 + 1) as i64, ((y - cy) * 2 + 1) as i64);
                let f = dx * dx * b2 + dy * dy * a2 - a2 * b2;
                if f.abs() > 2 * far {
                    continue;
                }
                // Distanza dal bordo in 1/256 di mezzo punto: valore diviso pendenza.
                let g = (2 * ((dx * b2) >> 8).pow(2).wrapping_add(((dy * a2) >> 8).pow(2)).cast_unsigned().isqrt() as i64).max(1);
                let d = f.abs() / g;
                let k = (420 - d).clamp(0, 255) as u32 * a / 255;
                if k > 0 {
                    let i = y as usize * self.w + x as usize;
                    self.px[i] = blend(self.px[i], c, k);
                }
            }
        }
    }

    /// Copia un'altra tela in (x, y), con ritaglio.
    #[optimize(speed)]
    pub fn blit(&mut self, src: &Canvas, x: i32, y: i32) {
        self.blit_raw(src.px.as_ptr(), src.w, src.w as i32, src.h as i32, x, y);
    }

    /// Copia un'altra tela con gli angoli arrotondati.
    #[optimize(speed)]
    pub fn blit_round(&mut self, src: &Canvas, x: i32, y: i32, r: i32) {
        self.round_with(x, y, src.w as i32, src.h as i32, r, 255, |xx, yy, _| src.px[yy as usize * src.w + xx as usize]);
    }

    /// Copia un'immagine `w` x `h` (righe lunghe `stride` pixel) in (x, y).
    #[optimize(speed)]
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
    #[optimize(speed)]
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

/// Quanto il punto (x, y) di un riquadro arrotondato e' coperto, da 0 a 255.
#[inline]
#[optimize(speed)]
fn corner(x: i32, y: i32, w: i32, h: i32, r: i32) -> u32 {
    let dy = if y < r { r - y } else if y >= h - r { y - (h - r) + 1 } else { return 255 };
    let dx = if x < r { r - x } else if x >= w - r { x - (w - r) + 1 } else { return 255 };
    let (dx, dy) = (2 * dx - 1, 2 * dy - 1);
    let d = (((dx * dx + dy * dy) * 64) as u32).isqrt() as i32;
    ((r * 16 + 8 - d) * 16).clamp(0, 255) as u32
}

/// I due estremi della sfumatura di un'icona, dal suo colore.
#[optimize(speed)]
fn tile_colours(c: u32) -> (u32, u32) {
    let low = |s: u32| {
        let v = c >> s & 255;
        (v * v / 255 * 235 / 255) << s
    };
    (blend(c, 0xFF_FFFF, 30), low(16) | low(8) | low(0))
}

/// Una copia sfocata e un po' piu' viva: e' quello che si vede dietro il vetro.
#[optimize(speed)]
pub fn soften(src: &Canvas) -> Canvas {
    const Q: usize = 8;
    let (w, h) = (src.w.div_ceil(Q), src.h.div_ceil(Q));
    let mut a: Vec<[i32; 3]> = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let mut t = [0; 3];
            // Quattro punti per quadretto bastano: poi si sfoca.
            for (u, v) in [(2, 2), (6, 2), (2, 6), (6, 6)] {
                let p = src.px[(y * Q + v).min(src.h - 1) * src.w + (x * Q + u).min(src.w - 1)];
                t = [t[0] + (p >> 16 & 255) as i32 * 16, t[1] + (p >> 8 & 255) as i32 * 16, t[2] + (p & 255) as i32 * 16];
            }
            a.push(t);
        }
    }
    const R: usize = 4;
    let mut line: Vec<[i32; 3]> = vec![[0; 3]; w.max(h)];
    let mut run = |a: &mut [[i32; 3]], start: usize, step: usize, n: usize| {
        for k in 0..n {
            line[k] = a[start + k * step];
        }
        let at = |k: isize| line[k.clamp(0, n as isize - 1) as usize];
        let mut s = [0; 3];
        for k in -(R as isize)..=R as isize {
            let v = at(k);
            s = [s[0] + v[0], s[1] + v[1], s[2] + v[2]];
        }
        for k in 0..n {
            a[start + k * step] = s.map(|v| v / (2 * R as i32 + 1));
            let (p, q) = (at(k as isize + R as isize + 1), at(k as isize - R as isize));
            s = [s[0] + p[0] - q[0], s[1] + p[1] - q[1], s[2] + p[2] - q[2]];
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            run(&mut a, y * w, 1, w);
        }
        for x in 0..w {
            run(&mut a, x, w, h);
        }
    }
    for p in a.iter_mut() {
        let m = (p[0] + 2 * p[1] + p[2]) / 4;
        *p = p.map(|v| (m + (v - m) * 5 / 4).clamp(0, 255 * 64));
    }
    let mut out = Canvas::new(src.w, src.h, 0);
    let q = Q as i32;
    for y in 0..src.h {
        let fy = (y as i32 * 2 + 1 - q).max(0);
        let (y0, ky) = (((fy / (2 * q)) as usize).min(h - 1), fy % (2 * q));
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..src.w {
            let fx = (x as i32 * 2 + 1 - q).max(0);
            let (x0, kx) = (((fx / (2 * q)) as usize).min(w - 1), fx % (2 * q));
            let x1 = (x0 + 1).min(w - 1);
            let mut c = 0u32;
            for k in 0..3 {
                let up = a[y0 * w + x0][k] * (2 * q - kx) + a[y0 * w + x1][k] * kx;
                let dn = a[y1 * w + x0][k] * (2 * q - kx) + a[y1 * w + x1][k] * kx;
                // Un disturbo piccolissimo evita le righe nelle sfumature.
                let noise = ((x * 7 + y * 13 + (x * y) % 5) % 8) as i32 * 2048;
                c = c << 8 | (((up * (2 * q - ky) + dn * ky) + noise) >> 14).clamp(0, 255) as u32;
            }
            out.px[y * src.w + x] = c;
        }
    }
    out
}

#[optimize(speed)]
pub fn text_width(s: &str) -> i32 {
    width(Font::Ui, s)
}

#[optimize(speed)]
pub fn width(f: Font, s: &str) -> i32 {
    let t = table(f);
    let mut before = '\0';
    let all: i32 = s.chars().map(|c| t.pair(core::mem::replace(&mut before, c), c) + t.glyph(c).adv as i32).sum();
    (all + 63) >> 6
}

/// La parte iniziale di `s` che sta in `room` pixel, con i puntini se e' tagliata.
#[optimize(speed)]
pub fn fit(f: Font, s: &str, room: i32) -> alloc::string::String {
    if width(f, s) <= room {
        return s.into();
    }
    let t = table(f);
    let mut left = room * 64 - t.glyph('…').adv as i32;
    let mut o = alloc::string::String::new();
    for c in s.chars() {
        left -= t.glyph(c).adv as i32;
        if left < 0 {
            break;
        }
        o.push(c);
    }
    o.push('…');
    o
}

/// La parte finale di `s` che sta in `room` pixel (per le caselle in cui si scrive).
#[optimize(speed)]
pub fn fit_tail(s: &str, room: i32) -> &str {
    let t = table(Font::Ui);
    let mut left = room * 64;
    for (i, c) in s.char_indices().rev() {
        left -= t.glyph(c).adv as i32;
        if left < 0 {
            return &s[i + c.len_utf8()..];
        }
    }
    s
}

// ---------------- caratteri ----------------

/// Il carattere del desktop nelle sue misure, e quello a larghezza fissa (disegnati da tools/mkfont.py).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Ui,
    Bold,
    Small,
    Title,
    Huge,
    Mono,
    /// L'ora sulla scrivania: solo cifre.
    Clock,
    /// Le scritte dei pulsanti (Montserrat).
    Button,
}

#[derive(Clone, Copy)]
struct Glyph {
    left: i8,
    top: i8,
    w: u8,
    h: u8,
    adv: u16,
    at: usize,
}
struct Table {
    line: u8,
    base: u8,
    list: &'static [u8],
    pairs: &'static [u8],
    dots: &'static [u8],
}
static PACKED_FONTS: &[u8] = include_bytes!("caratteri.bin");

/// I caratteri, decompressi la prima volta che servono. Succede prima che ci sia l'heap: la memoria e' fissa.
#[optimize(speed)]
fn fonts() -> &'static [u8] {
    const ROOM: usize = 1 << 20;
    static READY: spin::Once<&'static [u8]> = spin::Once::new();
    static mut OUT: [u8; ROOM] = [0; ROOM];
    static mut WORK: [u64; 24 << 10] = [0; 24 << 10];
    READY.call_once(|| {
        let len = u32::from_le_bytes(PACKED_FONTS[..4].try_into().unwrap()) as usize;
        // Solo qui dentro, una volta sola.
        let (work, out) = unsafe { (&mut *(&raw mut WORK), &mut *(&raw mut OUT)) };
        assert!(crate::image::unzstd(work, &PACKED_FONTS[4..], &mut out[..len]) == Some(len), "caratteri rovinati");
        &out[..len]
    })
}
static ICONS: &[u8] = include_bytes!("icone.bin");
/// Le stesse icone in 40x40, con il tratto piu' fine.
static BIG: &[u8] = include_bytes!("icone40.bin");

/// Le icone, nell'ordine di tools/mkicone.js.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Globe,
    Text,
    Table,
    Play,
    Book,
    Folder,
    Terminal,
    Note,
    Slides,
    Windows,
    Gear,
    Update,
    Pulse,
    Palette,
    Calc,
    Calendar,
    Printer,
    Shield,
    Cable,
    Wifi,
    Bluetooth,
    Sound,
    Trash,
    Disk,
    Person,
    Search,
    Close,
    Lock,
    Bag,
    Share,
    Scanner,
    Battery,
    Sun,
    Camera,
    Spark,
    Power,
    Grid,
    Exit,
    Restart,
    Bell,
    Record,
    Key,
    Clock,
    Mic,
    Cloud,
    Phone,
    Smile,
    Screen,
    Eye,
}

#[optimize(speed)]
fn table(f: Font) -> Table {
    let all = fonts();
    let word = |o: usize| u16::from_le_bytes([all[o], all[o + 1]]) as usize;
    let mut o = 2;
    let mut mine = 2;
    for i in 0..word(0) {
        if i == f as usize {
            mine = o;
        }
        o += 6 + word(o + 2) * 12 + word(o + 4) * 5;
    }
    let list = mine + 6;
    let pairs = list + word(mine + 2) * 12;
    Table { line: all[mine], base: all[mine + 1], list: &all[list..pairs], pairs: &all[pairs..pairs + word(mine + 4) * 5], dots: &all[o..] }
}

/// Quanto pesa la copertura di un punto: chiaro su scuro le aste sembrano piu' sottili, scuro su
/// chiaro piu' spesse. Cosi' il testo ha lo stesso peso su ogni fondo.
#[optimize(speed)]
fn weight(c: u32) -> &'static [u8; 256] {
    const fn curve(light: bool) -> [u8; 256] {
        let mut t = [0u8; 256];
        let mut i = 1;
        while i < 256 {
            // Tra la retta e la radice quadrata: basta a imitare la potenza.
            let mut r = 0u32;
            while (r + 1) * (r + 1) <= i as u32 * 255 {
                r += 1;
            }
            t[i] = if light { (i as u32 * 6 + r * 4) / 10 } else { (i as u32 * 9 + r) / 10 } as u8;
            i += 1;
        }
        t
    }
    static LIGHT: [u8; 256] = curve(true);
    static DARK: [u8; 256] = curve(false);
    let y = (c >> 16 & 0xFF) * 3 + (c >> 8 & 0xFF) * 6 + (c & 0xFF);
    if y > 1100 { &LIGHT } else { &DARK }
}

/// Il disegno di una lettera a larghezza fissa: per ogni punto acceso chiama `put(x, y, copertura)`.
#[optimize(speed)]
pub fn mono_dots(c: char, mut put: impl FnMut(usize, usize, u8)) {
    let t = table(Font::Mono);
    let g = t.glyph(c);
    for dy in 0..g.h as usize {
        for dx in 0..g.w as usize {
            let (x, y) = (dx as i32 + g.left as i32, dy as i32 + t.base as i32 + g.top as i32);
            let v = t.dots[g.at + dy * g.w as usize + dx];
            if v > 0 && (0..FONT_W as i32).contains(&x) && (0..FONT_H as i32 + 2).contains(&y) {
                put(x as usize, y as usize, weight(0xFF_FFFF)[v as usize]);
            }
        }
    }
}

impl Table {
    /// Quanto avvicinare (o allontanare) due lettere, in 1/64 di pixel.
    #[optimize(speed)]
    fn pair(&self, a: char, b: char) -> i32 {
        let want = (a as u32, b as u32);
        let (mut lo, mut hi) = (0, self.pairs.len() / 5);
        while lo < hi {
            let m = (lo + hi) / 2;
            let e = &self.pairs[m * 5..m * 5 + 5];
            match (u16::from_le_bytes([e[0], e[1]]) as u32, u16::from_le_bytes([e[2], e[3]]) as u32).cmp(&want) {
                core::cmp::Ordering::Equal => return e[4] as i8 as i32,
                core::cmp::Ordering::Less => lo = m + 1,
                core::cmp::Ordering::Greater => hi = m,
            }
        }
        0
    }
    #[optimize(speed)]
    fn glyph(&self, c: char) -> Glyph {
        let find = |c: u32| {
            let (mut a, mut b) = (0, self.list.len() / 12);
            while a < b {
                let m = (a + b) / 2;
                let e = &self.list[m * 12..m * 12 + 12];
                match (u16::from_le_bytes([e[0], e[1]]) as u32).cmp(&c) {
                    core::cmp::Ordering::Equal => {
                        return Some(Glyph { left: e[2] as i8, top: e[3] as i8, w: e[4], h: e[5], adv: u16::from_le_bytes([e[6], e[7]]), at: u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize });
                    }
                    core::cmp::Ordering::Less => a = m + 1,
                    core::cmp::Ordering::Greater => b = m,
                }
            }
            None
        };
        // Le lettere di altri alfabeti qui mancano.
        find(c as u32).or_else(|| find('?' as u32)).unwrap_or(Glyph { left: 0, top: 0, w: 0, h: 0, adv: 512, at: 0 })
    }
}
