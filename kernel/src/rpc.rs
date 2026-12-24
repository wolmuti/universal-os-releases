//! Il servizio "srvsvc", con cui Windows chiede l'elenco delle cartelle condivise.

use crate::condividi::W;
use crate::smb::{u16a, u32a, wide};
use alloc::string::String;
use alloc::vec::Vec;

/// Sintassi di trasferimento NDR a 32 bit, l'unica che parliamo.
const NDR: [u8; 20] = [0x04, 0x5D, 0x88, 0x8A, 0xEB, 0x1C, 0xC9, 0x11, 0x9F, 0xE8, 0x08, 0x00, 0x2B, 0x10, 0x48, 0x60, 2, 0, 0, 0];

fn packet(kind: u8, call: u32, body: &[u8]) -> Vec<u8> {
    let mut b = W(Vec::new());
    b.raw(&[5, 0, kind, 3, 16, 0, 0, 0]).u16(16 + body.len() as u16).u16(0).u32(call).raw(body);
    b.0
}

fn text(b: &mut W, s: &str) {
    let w = wide(s);
    let n = w.len() as u32 / 2 + 1;
    b.u32(n).u32(0).u32(n).raw(&w).u16(0);
    while b.0.len() % 4 != 0 {
        b.u8(0);
    }
}

/// Risponde a un messaggio; `shares` sono le cartelle che chi chiede puo' vedere.
pub fn answer(m: &[u8], shares: &[String]) -> Vec<u8> {
    if m.len() < 24 || m[0] != 5 {
        return Vec::new();
    }
    let call = u32a(m, 12);
    match m[2] {
        11 | 14 => {
            let mut b = W(Vec::new());
            b.u16(4280).u16(4280).u32(0x5355).u16(13).raw(b"\\PIPE\\srvsvc\0");
            while (b.0.len() + 16) % 4 != 0 {
                b.u8(0);
            }
            let n = m[24].min(8);
            b.u8(n).u8(0).u16(0);
            let mut o = 28;
            for _ in 0..n {
                let k = m.get(o + 2).copied().unwrap_or(0) as usize;
                let good = (0..k).any(|i| m.get(o + 24 + i * 20..o + 44 + i * 20) == Some(&NDR));
                if good {
                    b.u32(0).raw(&NDR);
                } else {
                    b.u16(2).u16(2).raw(&[0; 20]);
                }
                o += 24 + k * 20;
            }
            packet(12, call, &b.0)
        }
        0 => {
            let mut b = W(Vec::new());
            // Lunghezza (messa alla fine), contesto.
            b.u32(0).u32(0);
            let q = m.get(24..).unwrap_or(&[]);
            let mut d = W(Vec::new());
            match u16a(m, 22) {
                15 => list(&mut d, q, shares),
                16 => one(&mut d, q, shares),
                21 => server(&mut d, q),
                _ => {
                    b.u32(0x1C01_0002).u32(0);
                    return packet(3, call, &b.0);
                }
            }
            let n = d.0.len() as u32;
            b.0[..4].copy_from_slice(&n.to_le_bytes());
            b.raw(&d.0);
            packet(2, call, &b.0)
        }
        _ => Vec::new(),
    }
}

/// Salta una stringa facoltativa e dice dove comincia cio' che segue.
fn skip(q: &[u8], o: usize) -> usize {
    if u32a(q, o) == 0 { o + 4 } else { after(q, o + 4) }
}
fn after(q: &[u8], o: usize) -> usize {
    (o + 12 + (u32a(q, o + 8) as usize).min(4096) * 2 + 3) & !3
}

fn all(shares: &[String]) -> Vec<(&str, u32)> {
    shares.iter().map(|s| (s.as_str(), 0)).chain([("IPC$", 0x8000_0003)]).collect()
}

fn list(d: &mut W, q: &[u8], shares: &[String]) {
    let level = u32a(q, skip(q, 0));
    let l = all(shares);
    d.u32(level).u32(level).u32(0x20004);
    if level > 1 {
        d.u32(0).u32(0).u32(0).u32(0).u32(124); // livello sconosciuto
        return;
    }
    d.u32(l.len() as u32).u32(0x20008).u32(l.len() as u32);
    for (i, x) in l.iter().enumerate() {
        d.u32(0x20010 + i as u32 * 8);
        if level == 1 {
            d.u32(x.1).u32(0x20014 + i as u32 * 8);
        }
    }
    for x in &l {
        text(d, x.0);
        if level == 1 {
            text(d, "");
        }
    }
    d.u32(l.len() as u32).u32(0).u32(0);
}

fn one(d: &mut W, q: &[u8], shares: &[String]) {
    let o = skip(q, 0);
    let n = (u32a(q, o + 8) as usize).min(256);
    let name = crate::smb::unwide(q.get(o + 12..o + 12 + n * 2).unwrap_or(&[]));
    let name = name.trim_end_matches('\0').to_lowercase();
    let level = u32a(q, after(q, o));
    d.u32(level);
    match all(shares).into_iter().find(|x| x.0.to_lowercase() == name) {
        Some(x) if level <= 1 => {
            d.u32(0x20004).u32(0x20008);
            if level == 1 {
                d.u32(x.1).u32(0x2000C);
            }
            text(d, x.0);
            if level == 1 {
                text(d, "");
            }
            d.u32(0);
        }
        Some(_) => {
            d.u32(0).u32(124);
        }
        None => {
            d.u32(0).u32(2310);
        }
    }
}

fn server(d: &mut W, q: &[u8]) {
    let level = u32a(q, skip(q, 0));
    d.u32(level);
    if !matches!(level, 100 | 101) {
        d.u32(0).u32(124);
        return;
    }
    d.u32(0x20004).u32(500).u32(0x20008);
    if level == 101 {
        d.u32(10).u32(0).u32(0x0000_9003).u32(0x2000C);
    }
    text(d, &crate::condividi::computer());
    if level == 101 {
        text(d, "Universal OS");
    }
    d.u32(0);
}
