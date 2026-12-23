//! Gli sfondi del desktop: sette disegni calcolati al momento e l'immagine scelta dall'utente.

use crate::gfx::Canvas;
use alloc::vec;
use alloc::vec::Vec;

pub const NAMES: [(&str, &str); 8] = [
    ("Aurora", "Aurora"), ("Notte", "Night"), ("Tramonto", "Sunset"), ("Dune", "Dunes"), ("Orbite", "Orbits"), ("Laguna", "Lagoon"), ("Neve", "Snow"),
    ("Una tua immagine", "Your own picture"),
];
/// Posizione dell'immagine personale in `NAMES`.
pub const OWN: usize = 7;

type Rgb = [i32; 3];
const fn c(v: u32) -> Rgb {
    [(v >> 16 & 255) as i32, (v >> 8 & 255) as i32, (v & 255) as i32]
}
fn mix(a: Rgb, b: Rgb, k: i32) -> Rgb {
    // k da 0 a 1024
    [a[0] + (b[0] - a[0]) * k / 1024, a[1] + (b[1] - a[1]) * k / 1024, a[2] + (b[2] - a[2]) * k / 1024]
}

fn sqrt(v: i64) -> i32 {
    if v <= 0 {
        return 0;
    }
    let mut x = 1i64 << ((64 - v.leading_zeros() as i64) / 2 + 1);
    loop {
        let y = (x + v / x) / 2;
        if y >= x {
            return x as i32;
        }
        x = y;
    }
}

/// Punti di una curva di Bézier fatta di tratti cubici, su una griglia 1280x800: altezza per ogni x.
fn hill(points: &[(i32, i32)], w: usize, h: usize) -> Vec<i32> {
    let mut y = vec![0; w];
    for s in points.windows(4).step_by(3) {
        let mut last = 0usize;
        for i in 0..=256i64 {
            let j = 256 - i;
            let b = [j * j * j, 3 * j * j * i, 3 * j * i * i, i * i * i];
            let at = |f: fn(&(i32, i32)) -> i32| s.iter().zip(b).map(|(p, k)| f(p) as i64 * k).sum::<i64>();
            let x = (at(|p| p.0) * w as i64 / 1280 >> 24).clamp(0, w as i64 - 1) as usize;
            // Altezze in sedicesimi di pixel, per i bordi morbidi.
            let v = (at(|p| p.1) * h as i64 * 16 / 800 >> 24) as i32;
            let from = if i == 0 { x } else { last + 1 };
            for q in from.min(x)..=x {
                y[q] = v;
            }
            last = x;
        }
    }
    y
}

/// Disegna lo sfondo `style` nella misura richiesta.
pub fn draw(w: usize, h: usize, style: usize) -> Canvas {
    let mut out = Canvas::new(w, h, 0);
    let (wi, hi) = (w as i32, h as i32);
    // Aloni: centro e raggio in millesimi, colore, forza in 1024-esimi.
    let glow = |p: Rgb, x: i32, y: i32, g: &[(i32, i32, i32, Rgb, i32)]| {
        g.iter().fold(p, |p, &(cx, cy, r, col, a)| {
            let (dx, dy) = ((x - wi * cx / 1000) as i64, (y - hi * cy / 1000) as i64);
            let r = (hi * r / 1000) as i64;
            let d2 = dx * dx + dy * dy;
            if d2 >= r * r {
                return p;
            }
            let k = 1024 - (d2 * 1024 / (r * r)) as i32;
            mix(p, col, a * k / 1024 * k / 1024)
        })
    };
    let hills = [
        hill(&[(0, 470), (240, 380), (420, 520), (680, 450), (940, 380), (1080, 340), (1280, 430)], w, h),
        hill(&[(0, 570), (220, 640), (420, 500), (700, 560), (980, 620), (1100, 640), (1280, 540)], w, h),
        hill(&[(0, 690), (300, 600), (520, 720), (800, 670), (1080, 620), (1140, 640), (1280, 690)], w, h),
    ];
    // Una trama leggerissima evita le strisce nelle sfumature.
    const DITHER: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    for y in 0..hi {
        let v = y * 1024 / hi.max(1);
        for x in 0..wi {
            let d = (x * 1024 / wi.max(1) + v) / 2;
            let p = match style {
                1 => glow(mix(c(0x060810), c(0x101626), d), x, y, &[(750, 330, 520, c(0x305090), 360)]),
                2 => glow(mix(c(0x2A1030), c(0x602830), d), x, y, &[(750, 330, 520, c(0xFF9A50), 420), (200, 750, 460, c(0xD05090), 360)]),
                3 => {
                    let mut p = mix(c(0xE98A5B), c(0xF0B27A), v);
                    let (dx, dy, r) = ((x - wi * 930 / 1280) as i64, (y - hi * 250 / 800) as i64, (hi * 78 / 800) as i64);
                    let k = ((r * 16 - sqrt((dx * dx + dy * dy) * 256) as i64).clamp(0, 16)) as i32;
                    p = mix(p, c(0xFFD9A0), k * 64);
                    for (hy, col) in hills.iter().zip([0xB4574A, 0x7E3A48, 0x43243A]) {
                        p = mix(p, c(col), (y * 16 + 16 - hy[x as usize]).clamp(0, 16) * 64);
                    }
                    p
                }
                4 => {
                    let (dx, dy) = ((x - wi * 78 / 100) as i64, (y - hi * 30 / 100) as i64);
                    let r = sqrt((dx * dx + dy * dy) * 256); // sedicesimi di pixel
                    let step = (hi * 74 / 800).max(9) * 16;
                    let m = (r + step / 2) % step - step / 2;
                    let line = (20 - m.abs()).clamp(0, 16) * 64;
                    mix(c(0x0B1B2B), c(0x1D425F), line)
                }
                5 => {
                    let p = mix(c(0x0C2F45), c(0x14566A), v);
                    let (dx, dy) = (((x - wi / 2) as i64 * 1000 / wi as i64), ((y - hi * 115 / 100) as i64 * 1000 / hi as i64));
                    let r = (sqrt(dx * dx * 2 + dy * dy / 2 * 3) * 1024 / 1300).min(1024);
                    if r < 430 { mix(c(0x58C7B4), c(0x1F7F86), r * 1024 / 430) } else { mix(c(0x1F7F86), p, ((r - 430) * 1024 / 290).min(1024)) }
                }
                6 => {
                    let p = mix(c(0x8FB0CF), c(0xD5E2EE), v);
                    let (dx, dy) = (((x - wi * 30 / 100) as i64 * 1000 / wi as i64), ((y - hi * 110 / 100) as i64 * 1000 / hi as i64));
                    let r = (sqrt(dx * dx + dy * dy) * 1024 / 780).min(1024);
                    mix([255; 3], p, r)
                }
                _ => glow(mix(c(0x0B1024), c(0x352264), d), x, y, &[(750, 330, 480, c(0x5AB4FF), 230), (200, 750, 420, c(0xB06CFF), 250)]),
            };
            let n = if style == 3 || style == 4 { 0 } else { DITHER[(y as usize & 3) * 4 + (x as usize & 3)] / 8 };
            let q = |i: usize| (p[i] + n).clamp(0, 255) as u32;
            out.px[y as usize * w + x as usize] = q(0) << 16 | q(1) << 8 | q(2);
        }
    }
    out
}

/// L'immagine dell'utente, ingrandita fino a coprire tutto lo schermo.
pub fn cover(p: &crate::pic::Pic, w: usize, h: usize) -> Canvas {
    let mut out = Canvas::new(w, h, 0);
    if p.w == 0 || p.h == 0 {
        return out;
    }
    let (sw, sh) = if p.w * h > p.h * w { (p.w * h / p.h, h) } else { (w, p.h * w / p.w) };
    let px = p.scaled(sw.max(w), sh.max(h), 0);
    let (ox, oy) = ((sw.max(w) - w) / 2, (sh.max(h) - h) / 2);
    for y in 0..h {
        let s = (y + oy) * sw.max(w) + ox;
        out.px[y * w..(y + 1) * w].copy_from_slice(&px[s..s + w]);
    }
    out
}
