//! Immagini PNG, JPEG e GIF (primo fotogramma) per il Navigatore.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use zune_png::zune_core::bytestream::ZCursor;
use zune_png::zune_core::colorspace::ColorSpace;
use zune_png::zune_core::options::DecoderOptions;

pub struct Pic {
    pub w: usize,
    pub h: usize,
    /// 0xAARRGGBB
    pub px: Vec<u32>,
}

const MAX: usize = 40_000_000;

#[optimize(speed)]
pub fn decode(d: &[u8]) -> Result<Pic, &'static str> {
    if d.starts_with(b"\x89PNG") {
        png(d)
    } else if d.starts_with(&[0xFF, 0xD8]) {
        jpeg(d)
    } else if d.starts_with(b"GIF8") {
        gif(d)
    } else {
        Err("formato di immagine non riconosciuto")
    }
}

#[optimize(speed)]
fn pack(w: usize, h: usize, comps: usize, b: &[u8]) -> Result<Pic, &'static str> {
    if w == 0 || h == 0 || w * h > MAX || b.len() < w * h * comps {
        return Err("immagine non valida");
    }
    let px = b
        .chunks_exact(comps)
        .take(w * h)
        .map(|p| {
            let (r, g, b, a) = match comps {
                1 => (p[0], p[0], p[0], 255),
                2 => (p[0], p[0], p[0], p[1]),
                3 => (p[0], p[1], p[2], 255),
                _ => (p[0], p[1], p[2], p[3]),
            };
            (a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
        })
        .collect();
    Ok(Pic { w, h, px })
}

#[optimize(speed)]
fn options() -> DecoderOptions {
    DecoderOptions::default().set_max_width(12_000).set_max_height(12_000).png_set_strip_to_8bit(true).jpeg_set_out_colorspace(ColorSpace::RGB)
}

#[optimize(speed)]
fn png(d: &[u8]) -> Result<Pic, &'static str> {
    let mut p = zune_png::PngDecoder::new_with_options(ZCursor::new(d), options());
    let raw = p.decode_raw().map_err(|_| "PNG non valido")?;
    let (w, h) = p.dimensions().ok_or("PNG non valido")?;
    let n = p.colorspace().ok_or("PNG non valido")?.num_components();
    pack(w, h, n, &raw)
}

/// Larghezza e altezza di un JPEG, senza aprirlo tutto.
#[optimize(speed)]
pub fn size(d: &[u8]) -> Option<(usize, usize)> {
    let mut p = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(d), options());
    p.decode_headers().ok()?;
    p.dimensions().map(|(w, h)| (w as usize, h as usize)).filter(|p| p.0 > 0 && p.1 > 0)
}

#[optimize(speed)]
fn jpeg(d: &[u8]) -> Result<Pic, &'static str> {
    let mut p = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(d), options());
    let raw = p.decode().map_err(|_| "JPEG non valido")?;
    let (w, h) = p.dimensions().ok_or("JPEG non valido")?;
    pack(w as usize, h as usize, 3, &raw)
}

#[optimize(speed)]
fn gif(d: &[u8]) -> Result<Pic, &'static str> {
    const E: &str = "GIF non valida";
    let u16a = |o: usize| -> Result<usize, &'static str> { Ok(*d.get(o).ok_or(E)? as usize | (*d.get(o + 1).ok_or(E)? as usize) << 8) };
    let (w, h) = (u16a(6)?, u16a(8)?);
    if w == 0 || h == 0 || w * h > MAX {
        return Err(E);
    }
    let f = *d.get(10).ok_or(E)?;
    let mut o = 13;
    let mut global: &[u8] = &[];
    if f & 0x80 != 0 {
        let n = 3 << ((f & 7) + 1);
        global = d.get(o..o + n).ok_or(E)?;
        o += n;
    }
    let mut trans: Option<u8> = None;
    let mut px = vec![0u32; w * h];
    loop {
        match *d.get(o).ok_or(E)? {
            0x21 => {
                if d.get(o + 1) == Some(&0xF9) && d.get(o + 3).ok_or(E)? & 1 != 0 {
                    trans = d.get(o + 6).copied();
                }
                o += 2;
                while *d.get(o).ok_or(E)? != 0 {
                    o += d[o] as usize + 1;
                }
                o += 1;
            }
            0x2C => {
                let (x0, y0, iw, ih) = (u16a(o + 1)?, u16a(o + 3)?, u16a(o + 5)?, u16a(o + 7)?);
                let f = *d.get(o + 9).ok_or(E)?;
                o += 10;
                let mut pal = global;
                if f & 0x80 != 0 {
                    let n = 3 << ((f & 7) + 1);
                    pal = d.get(o..o + n).ok_or(E)?;
                    o += n;
                }
                let min = *d.get(o).ok_or(E)?;
                o += 1;
                let mut data = Vec::new();
                while let Some(&n) = d.get(o) {
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(d.get(o + 1..(o + 1 + n as usize).min(d.len())).unwrap_or(&[]));
                    o += n as usize + 1;
                }
                if !(1..=8).contains(&min) {
                    return Err(E);
                }
                let idx = lzw(&data, min as u32, iw * ih);
                // Righe intrecciate: 0,8,16... poi 4,12... poi 2,6... poi 1,3...
                let order: Vec<usize> = if f & 0x40 != 0 {
                    (0..ih).step_by(8).chain((4..ih).step_by(8)).chain((2..ih).step_by(4)).chain((1..ih).step_by(2)).collect()
                } else {
                    (0..ih).collect()
                };
                for (r, &y) in order.iter().enumerate() {
                    for x in 0..iw {
                        let Some(&i) = idx.get(r * iw + x) else { break };
                        if Some(i) == trans || x0 + x >= w || y0 + y >= h {
                            continue;
                        }
                        if let Some(c) = pal.get(i as usize * 3..i as usize * 3 + 3) {
                            px[(y0 + y) * w + x0 + x] = 0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
                        }
                    }
                }
                return Ok(Pic { w, h, px });
            }
            _ => return Err(E),
        }
    }
}

#[optimize(speed)]
fn lzw(d: &[u8], min: u32, want: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(want.min(MAX));
    let (clear, end) = (1usize << min, (1usize << min) + 1);
    // Ogni voce e' un tratto dell'uscita gia' scritta: (inizio, lunghezza).
    let mut table: Vec<(usize, usize)> = Vec::new();
    let mut bits = min + 1;
    let (mut acc, mut n) = (0u32, 0u32);
    let mut prev: Option<(usize, usize)> = None;
    for &b in d {
        acc |= (b as u32) << n;
        n += 8;
        while n >= bits {
            let c = (acc & ((1 << bits) - 1)) as usize;
            acc >>= bits;
            n -= bits;
            if c == clear {
                table.clear();
                bits = min + 1;
                prev = None;
                continue;
            }
            if c == end || out.len() >= want {
                return out;
            }
            let at = out.len();
            if c < clear {
                out.push(c as u8);
            } else if let Some(&(s, l)) = table.get(c - clear - 2) {
                for k in 0..l {
                    out.push(out[s + k]);
                }
            } else {
                let Some((s, l)) = prev else { return out };
                for k in 0..l {
                    out.push(out[s + k]);
                }
                out.push(out[s]);
            }
            if let Some((s, l)) = prev {
                if table.len() + clear + 2 < 4096 {
                    // La stringa precedente piu' il primo carattere di questa: sono vicine nell'uscita.
                    table.push((s, l + 1));
                    if table.len() + clear + 2 == 1 << bits && bits < 12 {
                        bits += 1;
                    }
                }
            }
            prev = Some((at, out.len() - at));
        }
    }
    out
}

impl Pic {
    /// Ridimensiona pesando ogni pixel per quanto ne serve davvero: bordi netti anche quando la
    /// misura cambia di poco. Per immagini senza trasparenza.
    #[optimize(speed)]
    pub fn smooth(&self, w: usize, h: usize) -> Vec<u32> {
        // Per ogni punto d'arrivo: primo punto di partenza e pesi, che sommano 256.
        #[optimize(speed)]
        fn weights(from: usize, to: usize) -> Vec<(usize, Vec<u32>)> {
            (0..to)
                .map(|i| {
                    let (a, b) = if from > to { (i * from * 256 / to, (i + 1) * from * 256 / to) } else {
                        // Ingrandire: media dei due vicini.
                        let c = ((2 * i + 1) * from * 128 / to).max(128).min(from * 256 - 128);
                        (c - 128, c + 128)
                    };
                    let (first, last) = (a / 256, (b - 1) / 256);
                    let mut v: Vec<u32> = (first..=last.min(from - 1)).map(|k| (((k + 1) * 256).min(b) - (k * 256).max(a)) as u32 * 256 / (b - a) as u32).collect();
                    let sum: u32 = v.iter().sum();
                    let mid = v.len() / 2;
                    v[mid] += 256 - sum;
                    (first, v)
                })
                .collect()
        }
        let (wx, wy) = (weights(self.w, w), weights(self.h, h));
        let mut mid: Vec<[u16; 3]> = Vec::with_capacity(w * self.h);
        for row in self.px.chunks_exact(self.w) {
            for (first, v) in &wx {
                let mut s = [0u32; 3];
                for (k, p) in v.iter().zip(&row[*first..]) {
                    s[0] += (p >> 16 & 255) * k;
                    s[1] += (p >> 8 & 255) * k;
                    s[2] += (p & 255) * k;
                }
                mid.push(s.map(|x| x as u16));
            }
        }
        let mut out = Vec::with_capacity(w * h);
        for (first, v) in &wy {
            for x in 0..w {
                let mut s = [0x8000u32; 3];
                for (i, k) in v.iter().enumerate() {
                    let p = mid[(first + i) * w + x];
                    for j in 0..3 {
                        s[j] += p[j] as u32 * k;
                    }
                }
                out.push((s[0] >> 16).min(255) << 16 | (s[1] >> 16).min(255) << 8 | (s[2] >> 16).min(255));
            }
        }
        out
    }

    /// Ridimensiona (media dei pixel) e appoggia su uno sfondo.
    #[optimize(speed)]
    pub fn scaled(&self, w: usize, h: usize, bg: u32) -> Vec<u32> {
        let (w, h) = (w.max(1), h.max(1));
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            let y0 = y * self.h / h;
            let y1 = ((y + 1) * self.h / h).max(y0 + 1);
            for x in 0..w {
                let x0 = x * self.w / w;
                let x1 = ((x + 1) * self.w / w).max(x0 + 1);
                let (mut a, mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
                for yy in y0..y1 {
                    for &p in &self.px[yy * self.w + x0..yy * self.w + x1] {
                        let k = (p >> 24) as u64;
                        a += k;
                        r += (p >> 16 & 255) as u64 * k;
                        g += (p >> 8 & 255) as u64 * k;
                        b += (p & 255) as u64 * k;
                        n += 1;
                    }
                }
                let t = n * 255;
                let mix = |c: u64, s: u32| ((c + (s & 255) as u64 * (t - a)) / t) as u32;
                out.push(mix(r, bg >> 16) << 16 | mix(g, bg >> 8) << 8 | mix(b, bg));
            }
        }
        out
    }
}

#[optimize(speed)]
pub fn is_image(name: &str) -> bool {
    let n: String = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif"].iter().any(|e| n.ends_with(e))
}
