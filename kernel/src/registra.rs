//! Registrazione dello schermo: un file GIF animato nella cartella Immagini, senza suono.
//! Ogni fotogramma tiene solo il rettangolo cambiato; i punti rimasti uguali sono "trasparenti",
//! cosi' una scrivania quasi ferma occupa pochissimo. Tutto resta in memoria fino alla fine.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

/// Un fotogramma ogni tanti millesimi.
pub const STEP: u64 = 200;
/// Oltre questa misura o questa durata la registrazione si ferma da sola.
const MAX_BYTES: usize = 96 << 20;
const MAX_MS: u64 = 5 * 60_000;
const CLEAR: u8 = 255;

struct Rec {
    w: usize,
    h: usize,
    prev: Vec<u32>,
    out: Vec<u8>,
    /// Dove sta, nel file, la durata dell'ultimo fotogramma scritto, e quando e' stato preso.
    delay_at: usize,
    last: u64,
    begun: u64,
}
static REC: Mutex<Option<Rec>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Sei livelli per colore (216 colori), poi i grigi; l'ultimo e' il "non cambiato".
fn palette() -> Vec<u8> {
    let mut p = Vec::with_capacity(768);
    for i in 0..216u32 {
        p.extend_from_slice(&[(i / 36 * 51) as u8, (i / 6 % 6 * 51) as u8, (i % 6 * 51) as u8]);
    }
    for i in 0..40u32 {
        let g = (i * 255 / 39) as u8;
        p.extend_from_slice(&[g, g, g]);
    }
    p
}

/// Una retinatura ordinata nasconde i gradini delle sfumature e non cambia da un fotogramma all'altro.
const BAYER: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

#[inline]
fn index(p: u32, x: usize, y: usize) -> u8 {
    let d = (BAYER[(y & 3) * 4 + (x & 3)] * 51 >> 4) - 24;
    let q = |s: u32| (((p >> s & 0xFF) as i32 + d).clamp(0, 255) as u32 * 5 + 127) / 255;
    (q(16) * 36 + q(8) * 6 + q(0)) as u8
}

/// La compressione LZW dei file GIF, con codici da 9 a 12 bit, in blocchi da 255 byte.
fn lzw(data: &[u8], out: &mut Vec<u8>) {
    const BITS: u32 = 8;
    const SIZE: usize = 1 << 14;
    let (clear, end) = (1u32 << BITS, (1u32 << BITS) + 1);
    let mut keys = alloc::vec![u32::MAX; SIZE];
    let mut vals = alloc::vec![0u16; SIZE];
    let (mut next, mut width) = (end + 1, BITS + 1);
    let (mut acc, mut n) = (0u64, 0u32);
    let mut block: Vec<u8> = Vec::with_capacity(256);
    out.push(BITS as u8);
    let mut put = |code: u32, width: u32, acc: &mut u64, n: &mut u32, out: &mut Vec<u8>| {
        *acc |= (code as u64) << *n;
        *n += width;
        while *n >= 8 {
            block.push(*acc as u8);
            *acc >>= 8;
            *n -= 8;
            if block.len() == 255 {
                out.push(255);
                out.extend_from_slice(&block);
                block.clear();
            }
        }
    };
    put(clear, width, &mut acc, &mut n, out);
    let mut it = data.iter();
    let Some(&first) = it.next() else {
        put(end, width, &mut acc, &mut n, out);
        put(0, 7, &mut acc, &mut n, out);
        out.push(0);
        return;
    };
    let mut cur = first as u32;
    for &b in it {
        let key = cur << 8 | b as u32;
        let mut slot = (key.wrapping_mul(0x9E37_79B1) >> 18) as usize & (SIZE - 1);
        let found = loop {
            if keys[slot] == key {
                break true;
            }
            if keys[slot] == u32::MAX {
                break false;
            }
            slot = (slot + 1) & (SIZE - 1);
        };
        if found {
            cur = vals[slot] as u32;
            continue;
        }
        put(cur, width, &mut acc, &mut n, out);
        if next < 4096 {
            (keys[slot], vals[slot]) = (key, next as u16);
            if next == 1 << width {
                width += 1;
            }
            next += 1;
        } else {
            put(clear, width, &mut acc, &mut n, out);
            keys.iter_mut().for_each(|k| *k = u32::MAX);
            (next, width) = (end + 1, BITS + 1);
        }
        cur = b as u32;
    }
    put(cur, width, &mut acc, &mut n, out);
    // Chi legge, dopo questo codice, aggiunge una voce: se con quella i bit crescono, crescono anche qui.
    if next == 1 << width && width < 12 {
        width += 1;
    }
    put(end, width, &mut acc, &mut n, out);
    // Gli ultimi bit rimasti.
    put(0, 7, &mut acc, &mut n, out);
    drop(put);
    if !block.is_empty() {
        out.push(block.len() as u8);
        out.extend_from_slice(&block);
    }
    out.push(0);
}

/// Comincia: servono le misure dello schermo. Falso se manca la memoria.
pub fn start(w: usize, h: usize, now: u64) -> bool {
    if crate::memory::heap_free() < w * h * 8 + (32 << 20) {
        return false;
    }
    let mut out = b"GIF89a".to_vec();
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    // Tavolozza comune di 256 colori.
    out.extend_from_slice(&[0xF7, 0, 0]);
    out.extend_from_slice(&palette());
    // Una volta sola, senza ripetere.
    *REC.lock() = Some(Rec { w, h, prev: Vec::new(), out, delay_at: 0, last: now, begun: now });
    ON.store(true, Ordering::Relaxed);
    true
}

/// Un fotogramma: `px` sono i punti dello schermo. Vero se bisogna fermarsi (tempo, spazio o memoria).
pub fn frame(px: &[u32], now: u64) -> bool {
    let mut g = REC.lock();
    let Some(r) = g.as_mut() else { return false };
    if px.len() != r.w * r.h {
        return true;
    }
    let first = r.prev.is_empty();
    // Il rettangolo dei punti cambiati.
    let (mut x0, mut y0, mut x1, mut y1) = (r.w, r.h, 0, 0);
    if first {
        (x0, y0, x1, y1) = (0, 0, r.w, r.h);
    } else {
        for y in 0..r.h {
            let (a, b) = (&px[y * r.w..(y + 1) * r.w], &r.prev[y * r.w..(y + 1) * r.w]);
            if a == b {
                continue;
            }
            let l = a.iter().zip(b).position(|(p, q)| p != q).unwrap_or(0);
            let e = r.w - a.iter().rev().zip(b.iter().rev()).position(|(p, q)| p != q).unwrap_or(0);
            (x0, x1, y0, y1) = (x0.min(l), x1.max(e), y0.min(y), y + 1);
        }
    }
    // La durata del fotogramma di prima arriva fin qui.
    let cs = ((now - r.last) / 10).clamp(2, 60_000) as u16;
    if r.delay_at != 0 {
        r.out[r.delay_at..r.delay_at + 2].copy_from_slice(&cs.to_le_bytes());
    }
    if x1 <= x0 {
        // Niente di nuovo: il fotogramma di prima dura di piu'.
        return now - r.begun > MAX_MS;
    }
    r.last = now;
    let (fw, fh) = (x1 - x0, y1 - y0);
    let mut data = Vec::with_capacity(fw * fh);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = px[y * r.w + x];
            data.push(if !first && r.prev[y * r.w + x] == p { CLEAR } else { index(p, x, y) });
        }
    }
    // Come mostrarlo: lasciare sotto quello che c'era, con un colore trasparente.
    r.out.extend_from_slice(&[0x21, 0xF9, 4, 0x05]);
    r.delay_at = r.out.len();
    r.out.extend_from_slice(&[(STEP / 10) as u8, 0, CLEAR, 0]);
    r.out.push(0x2C);
    for v in [x0, y0, fw, fh] {
        r.out.extend_from_slice(&(v as u16).to_le_bytes());
    }
    r.out.push(0);
    lzw(&data, &mut r.out);
    if first {
        r.prev = px.to_vec();
    } else {
        for y in y0..y1 {
            r.prev[y * r.w + x0..y * r.w + x1].copy_from_slice(&px[y * r.w + x0..y * r.w + x1]);
        }
    }
    r.out.len() > MAX_BYTES || now - r.begun > MAX_MS || crate::memory::heap_free() < (24 << 20)
}

/// Finisce e salva: torna il percorso del file.
pub fn stop() -> Result<String, &'static str> {
    ON.store(false, Ordering::Relaxed);
    let Some(mut r) = REC.lock().take() else { return Err("nessuna registrazione in corso") };
    if r.delay_at == 0 {
        return Err("nessuna registrazione in corso");
    }
    r.out.push(0x3B);
    drop(r.prev);
    let d = crate::time::now_local();
    let dir = "/dati/Immagini";
    let base = crate::tf!("Registrazione {}-{:02}-{:02} {:02}.{:02}.{:02}", "Recording {}-{:02}-{:02} {:02}.{:02}.{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second);
    crate::vfs::with(|v| {
        if !v.exists(dir) {
            v.mkdir(dir)?;
        }
        let p = alloc::format!("{dir}/{base}.gif");
        v.write(&p, &r.out)?;
        Ok(p)
    })
}
