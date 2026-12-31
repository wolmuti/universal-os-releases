//! Tastiera e mouse di Hyper-V.

use super::{Channel, guid, offers, u16a, u32a, words};
use crate::interrupts::push_scancode;
use crate::ospite::Pointer;
use crate::usb::hid;
use alloc::vec::Vec;
use spin::Mutex;

struct Hands {
    keys: Option<Channel>,
    mouse: Option<(Channel, Option<hid::Map>)>,
}
static HANDS: Mutex<Hands> = Mutex::new(Hands { keys: None, mouse: None });

/// Il mouse parla attraverso una "pipe": due parole prima di ogni messaggio.
fn piped(kind: u32, body: &[u32]) -> Vec<u8> {
    let n = body.len() as u32 * 4;
    let mut m = words(&[1, n + 8, kind, n]);
    m.extend(words(body));
    m
}

pub fn init() {
    let mut h = HANDS.lock();
    let kind = guid(0xF912_AD6D, 0x2B17, 0x48EA, [0xBD, 0x65, 0xF9, 0x27, 0xA6, 0x1C, 0x76, 0x84]);
    h.keys = offers(kind).first().and_then(Channel::open).and_then(|mut c| {
        c.send(6, 1, true, None, &words(&[1, 1 << 16]));
        for _ in 0..10 {
            let p = c.wait(2000)?;
            let ok = p.kind == 6 && u32a(p.data(), 0) == 2;
            if ok {
                return (u32a(p.data(), 4) & 1 != 0).then_some(c);
            }
        }
        None
    });
    let kind = guid(0xCFA8_B69E, 0x5B4A, 0x4CC0, [0xB9, 0x8B, 0x8B, 0xA1, 0xA1, 0xF3, 0xF9, 0x5A]);
    h.mouse = offers(kind).first().and_then(Channel::open).map(|mut c| {
        c.send(6, 1, true, None, &piped(0, &[2 << 16]));
        let mut map = None;
        for _ in 0..10 {
            let Some(p) = c.wait(2000) else { break };
            map = map.or(hello(&mut c, p.kind, p.data()));
            if map.is_some() {
                break;
            }
        }
        (c, map)
    });
    crate::serial_log(format_args!("[hyperv] tastiera {}, mouse {}", h.keys.is_some(), h.mouse.as_ref().is_some_and(|m| m.1.is_some())));
}

/// La descrizione del mouse, da confermare.
fn hello(c: &mut Channel, kind: u16, d: &[u8]) -> Option<hid::Map> {
    if kind != 6 || u32a(d, 0) != 1 || u32a(d, 8) != 2 {
        return None;
    }
    // 32 posizioni di dati generali, poi il descrittore HID e quello dei rapporti.
    let h = d.get(16 + 32..)?;
    let n = u16a(h, 7) as usize;
    let at = (h.first().copied()? as usize).max(9);
    let map = hid::layout(h.get(at..(at + n).min(h.len()))?);
    c.send(6, 2, false, None, &piped(3, &[0]));
    map
}

/// Dal ciclo principale: tasti nella coda comune, movimenti a chi disegna.
pub fn pointer() -> Vec<Pointer> {
    let mut out = Vec::new();
    let Some(mut h) = HANDS.try_lock() else { return out };
    if let Some(c) = &mut h.keys {
        while let Some(p) = c.recv() {
            let d = p.data();
            if p.kind != 6 || u32a(d, 0) != 3 {
                continue;
            }
            let (code, info) = (u16a(d, 4), u32a(d, 8));
            if info & 1 != 0 || code == 0 || code > 0x7F {
                continue; // testo gia' composto: arriva solo incollando dalla console
            }
            if info & 4 != 0 {
                push_scancode(0xE0);
            }
            if info & 8 != 0 {
                push_scancode(0xE1);
            }
            push_scancode(code as u8 | if info & 2 != 0 { 0x80 } else { 0 });
        }
    }
    if let Some((c, map)) = &mut h.mouse {
        while let Some(p) = c.recv() {
            let d = p.data();
            if p.kind == 6 && u32a(d, 0) == 1 && u32a(d, 8) == 4 {
                if let (Some(m), Some(r)) = (map.as_ref(), d.get(16..)) {
                    out.extend(m.pointer(&r[..r.len().min(u32a(d, 12) as usize)]));
                }
            } else if let Some(m) = hello(c, p.kind, d) {
                *map = Some(m);
            }
        }
    }
    out
}
