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
        for yy in (self.clip.1 - y).max(0)..h.min(self.clip.3 - y) {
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
    /// Ombra morbida attorno a un riquadro arrotondato: si disegna solo fuori, prima del riquadro.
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

    pub fn rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }

    /// Scrive testo con il carattere dell'interfaccia; restituisce la larghezza in pixel.
    pub fn text(&mut self, x: i32, y: i32, s: &str, c: u32) -> i32 {
        self.write(Font::Ui, x, y, s, c)
    }

    pub fn write(&mut self, f: Font, x: i32, y: i32, s: &str, c: u32) -> i32 {
        let t = table(f);
        if y >= self.clip.3 || y + t.line as i32 + 4 <= self.clip.1 {
            return width(f, s);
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
    pub fn mono(&mut self, x: i32, y: i32, s: &str, c: u32) {
        self.write(Font::Mono, x, y, s, c);
    }

    /// Icona 24x24 di un solo colore.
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

    /// Grafico: valori a distanza uguale, in sedicesimi di pixel dal basso; sotto la linea il colore e' velato di `under`.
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

    /// Copia un'altra tela in (x, y), con ritaglio.
    pub fn blit(&mut self, src: &Canvas, x: i32, y: i32) {
        self.blit_raw(src.px.as_ptr(), src.w, src.w as i32, src.h as i32, x, y);
    }

    /// Copia un'altra tela con gli angoli arrotondati.
    pub fn blit_round(&mut self, src: &Canvas, x: i32, y: i32, r: i32) {
        let (w, h) = (src.w as i32, src.h as i32);
        for dy in 0..h {
            let k = if dy < r { r - dy } else if dy >= h - r { dy - (h - r) + 1 } else { 0 };
            let mut inset = 0;
            while (r - inset) * (r - inset) + k * k > r * r + r && inset < r {
                inset += 1;
            }
            self.blit_raw(unsafe { src.px.as_ptr().add(dy as usize * src.w + inset as usize) }, src.w, w - 2 * inset, 1, x + inset, y + dy);
        }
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
    width(Font::Ui, s)
}

pub fn width(f: Font, s: &str) -> i32 {
    let t = table(f);
    let mut before = '\0';
    let all: i32 = s.chars().map(|c| t.pair(core::mem::replace(&mut before, c), c) + t.glyph(c).adv as i32).sum();
    (all + 63) >> 6
}

/// La parte iniziale di `s` che sta in `room` pixel, con i puntini se e' tagliata.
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
static FONTS: &[u8] = include_bytes!("caratteri.bin");
static ICONS: &[u8] = include_bytes!("icone.bin");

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
}

fn table(f: Font) -> Table {
    let word = |o: usize| u16::from_le_bytes([FONTS[o], FONTS[o + 1]]) as usize;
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
    Table { line: FONTS[mine], base: FONTS[mine + 1], list: &FONTS[list..pairs], pairs: &FONTS[pairs..pairs + word(mine + 4) * 5], dots: &FONTS[o..] }
}

/// Quanto pesa la copertura di un punto: chiaro su scuro le aste sembrano piu' sottili, scuro su
/// chiaro piu' spesse. Cosi' il testo ha lo stesso peso su ogni fondo.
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
