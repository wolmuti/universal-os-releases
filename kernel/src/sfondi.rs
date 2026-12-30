//! Gli sfondi del desktop: Alba, nove immagini con la scritta in rilievo (sfondi/sorgenti le disegna)
//! e quella scelta dall'utente. Di ognuna ci sono tre versioni: scritta intera, piccola e senza.

use crate::gfx::Canvas;
use crate::pic::{self, Pic};
use alloc::format;
use alloc::vec::Vec;

// lingue
pub const NAMES: [(&str, &str); 11] = [
    ("Alba", "Dawn"),
    ("Wolmuti", "Wolmuti"), ("Wolmuti orbita", "Wolmuti orbit"), ("Aurora", "Aurora"), ("Notte", "Night"), ("Tramonto", "Sunset"),
    ("Dune", "Dunes"), ("Orbite", "Orbits"), ("Laguna", "Lagoon"), ("Neve", "Snow"), ("Una tua immagine", "Your own picture"),
];
/// Posizione dell'immagine personale in `NAMES`.
pub const OWN: usize = 10;
/// Quanto si vede la scritta.
// lingue
pub const TEXTS: [(&str, &str); 3] = [("Intera", "Full"), ("Piccola", "Small"), ("Nessuna", "None")];

/// Il primo sfondo sta nel nucleo, per il tema scuro e per quello chiaro: c'e' sempre, anche senza la raccolta dei programmi.
static FIRST: [&[u8]; 2] = [include_bytes!("../../sfondi/alba.jpg"), include_bytes!("../../sfondi/alba-chiaro.jpg")];
/// Gli altri stanno nella raccolta, in /usr/share/osu/sfondi.
const FILES: [&str; OWN] = ["alba", "wolmuti", "wolmuti-orbita", "aurora", "notte", "tramonto", "dune", "orbite", "laguna", "neve"];
static SMALL: &[u8] = include_bytes!("../../sfondi/miniature.jpg");

/// Lo sfondo `style` nella misura richiesta.
pub fn draw(w: usize, h: usize, style: usize, text: usize) -> Canvas {
    let (style, text) = (style % OWN, text % 3);
    let file = if style == 0 { None } else { crate::fs::lookup(&format!("/usr/share/osu/sfondi/{}-{}.jpg", FILES[style], ["a", "b", "c"][text])).and_then(|n| n.bytes().ok()) };
    match file.and_then(|d| pic::decode(&d).ok()).or_else(|| pic::decode(FIRST[crate::settings::light() as usize]).ok()) {
        Some(p) => cover(&p, w, h),
        None => Canvas::new(w, h, 0x0B1F3A),
    }
}

/// Le miniature: stanno una sotto l'altra in un'immagine sola.
pub fn thumbnails(w: usize, h: usize) -> Vec<Canvas> {
    let Ok(p) = pic::decode(SMALL) else { return Vec::new() };
    let px = p.scaled(w, h * OWN, 0);
    px.chunks_exact(w * h)
        .map(|s| {
            let mut c = Canvas::new(w, h, 0);
            c.px.copy_from_slice(s);
            c
        })
        .collect()
}

/// Ingrandisce l'immagine fino a coprire tutto lo schermo.
pub fn cover(p: &Pic, w: usize, h: usize) -> Canvas {
    let mut out = Canvas::new(w, h, 0);
    if p.w == 0 || p.h == 0 {
        return out;
    }
    let (sw, sh) = if p.w * h > p.h * w { (p.w * h / p.h, h) } else { (w, p.h * w / p.w) };
    let px = p.smooth(sw.max(w), sh.max(h));
    let (ox, oy) = ((sw.max(w) - w) / 2, (sh.max(h) - h) / 2);
    for y in 0..h {
        let s = (y + oy) * sw.max(w) + ox;
        out.px[y * w..(y + 1) * w].copy_from_slice(&px[s..s + w]);
    }
    out
}
