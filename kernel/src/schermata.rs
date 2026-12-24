//! Cattura dello schermo: i punti diventano un file PNG nella cartella Immagini.

use crate::{block, gfx::Canvas, time, vfs};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub fn png(c: &Canvas) -> Vec<u8> {
    let mut raw = Vec::with_capacity((c.w * 3 + 1) * c.h);
    for row in c.px.chunks_exact(c.w) {
        // Differenza dal punto a sinistra: le zone di un colore diventano zeri.
        raw.push(1);
        let mut old = 0u32;
        for &p in row {
            for s in [16, 8, 0] {
                raw.push(((p >> s) as u8).wrapping_sub((old >> s) as u8));
            }
            old = p;
        }
    }
    let mut o = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], d: &[u8]| {
        o.extend_from_slice(&(d.len() as u32).to_be_bytes());
        let at = o.len();
        o.extend_from_slice(kind);
        o.extend_from_slice(d);
        let sum = block::crc32(&o[at..]);
        o.extend_from_slice(&sum.to_be_bytes());
    };
    let mut head = [0u8; 13];
    head[..4].copy_from_slice(&(c.w as u32).to_be_bytes());
    head[4..8].copy_from_slice(&(c.h as u32).to_be_bytes());
    // 8 bit per colore, rosso verde e blu.
    (head[8], head[9]) = (8, 2);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 3));
    chunk(b"IEND", &[]);
    o
}

/// Salva e restituisce il percorso.
pub fn save(c: &Canvas) -> Result<String, &'static str> {
    let d = time::now_local();
    let dir = "/dati/Immagini";
    let base = crate::tf!("Schermata {}-{:02}-{:02} {:02}.{:02}.{:02}", "Screenshot {}-{:02}-{:02} {:02}.{:02}.{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second);
    vfs::with(|v| {
        if !v.exists(dir) {
            v.mkdir(dir)?;
        }
        let p = (1..100).map(|n| if n == 1 { format!("{dir}/{base}.png") } else { format!("{dir}/{base} ({n}).png") }).find(|p| !v.exists(p)).ok_or("troppi file con lo stesso nome")?;
        v.write(&p, &png(c))?;
        Ok(p)
    })
}
