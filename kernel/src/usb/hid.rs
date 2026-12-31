//! Mouse, tavolette e tastiere USB: descrizione dei rapporti, movimenti e tasti.

use super::Host;
use crate::audio::low;
use crate::ospite::Pointer;
use alloc::vec::Vec;

#[derive(Clone, Copy, Default)]
pub struct Field {
    bit: usize,
    size: usize,
    min: i32,
    max: i32,
    rel: bool,
}

impl Field {
    fn read(&self, r: &[u8]) -> i32 {
        let mut v = 0u32;
        for i in 0..self.size.min(32) {
            let b = self.bit + i;
            v |= (r.get(b / 8).copied().unwrap_or(0) as u32 >> (b % 8) & 1) << i;
        }
        if self.min < 0 && self.size > 0 && self.size < 32 && v >> (self.size - 1) != 0 {
            v |= u32::MAX << self.size;
        }
        v as i32
    }
    /// Tra 0 e 65535.
    fn scaled(&self, r: &[u8]) -> u32 {
        let range = (self.max as i64 - self.min as i64 + 1).max(1);
        ((self.read(r) as i64 - self.min as i64).clamp(0, range - 1) * 65536 / range) as u32
    }
}

#[derive(Clone, Copy, Default)]
pub struct Map {
    /// Numero del rapporto; 0 se il dispositivo ne ha uno solo.
    id: u8,
    x: Field,
    y: Field,
    wheel: Option<Field>,
    buttons: [Option<Field>; 3],
}

enum What {
    Keyboard { held: [u8; 8], last: u8, again: u64 },
    Pointer(Map),
}

/// Un'interfaccia aperta, con la pagina in cui arrivano i suoi rapporti.
pub struct Hid {
    pub pipe: usize,
    page: u64,
    size: usize,
    what: What,
}

impl Hid {
    /// `keys`: tastiera; altrimenti dalla descrizione dei rapporti `desc` si capisce il puntatore.
    pub(super) fn new(h: &mut dyn Host, pipe: usize, size: usize, keys: bool, desc: &[u8]) -> Option<Hid> {
        let what = if keys { What::Keyboard { held: [0; 8], last: 0, again: 0 } } else { What::Pointer(layout(desc)?) };
        let d = Hid { pipe, page: low(0)?, size: size.clamp(1, 1024), what };
        h.start(pipe, d.page, d.size);
        Some(d)
    }
    pub fn is_keyboard(&self) -> bool {
        matches!(self.what, What::Keyboard { .. })
    }
    pub fn is_precise(&self) -> bool {
        matches!(&self.what, What::Pointer(m) if !m.x.rel)
    }
    pub fn free(self) {
        if let What::Keyboard { held, .. } = &self.what {
            // I tasti premuti mentre si stacca la tastiera vanno lasciati.
            held[2..].iter().filter(|k| **k > 3).for_each(|k| key(*k, false));
            (0..8).filter(|i| held[0] >> i & 1 != 0).for_each(|i| key(0xE0 + i, false));
        }
        crate::memory::free_order(self.page, 0);
    }

    /// I rapporti arrivati: i movimenti in `out`, i tasti nella coda della tastiera.
    pub(super) fn read(&mut self, h: &mut dyn Host, out: &mut Vec<Pointer>) {
        for _ in 0..32 {
            let Some(got) = h.done(self.pipe) else { break };
            // Un errore ferma il canale: succede quando il dispositivo viene staccato.
            let Ok(n) = got else { break };
            let r = unsafe { core::slice::from_raw_parts(crate::paging::phys_to_virt(self.page), n.min(self.size)) }.to_vec();
            h.start(self.pipe, self.page, self.size);
            self.report(&r, out);
        }
        // La ripetizione dei tasti tenuti premuti qui tocca a noi.
        if let What::Keyboard { held, last, again } = &mut self.what {
            let now = crate::interrupts::uptime_ms();
            if held[2..].contains(last) && *last != 0 && now >= *again {
                key(*last, true);
                *again = now + 40;
            }
        }
    }

    fn report(&mut self, r: &[u8], out: &mut Vec<Pointer>) {
        match &mut self.what {
            What::Pointer(m) => out.extend(m.pointer(r)),
            What::Keyboard { held, last, again } => {
                let Some(new) = r.first_chunk::<8>() else { return };
                if new[2] == 1 {
                    return; // troppi tasti insieme
                }
                for i in 0..8 {
                    if (held[0] ^ new[0]) >> i & 1 != 0 {
                        key(0xE0 + i, new[0] >> i & 1 != 0);
                    }
                }
                held[2..].iter().filter(|k| **k > 3 && !new[2..].contains(k)).for_each(|k| key(*k, false));
                for k in new[2..].iter().filter(|k| **k > 3 && !held[2..].contains(k)) {
                    key(*k, true);
                    (*last, *again) = (*k, crate::interrupts::uptime_ms() + 450);
                }
                *held = *new;
            }
        }
    }
}

impl Map {
    /// Un rapporto diventato movimento, se e' quello del puntatore.
    pub fn pointer(&self, r: &[u8]) -> Option<Pointer> {
        if r.is_empty() || self.id != 0 && r[0] != self.id {
            return None;
        }
        let mut b = 0;
        for (i, f) in self.buttons.iter().enumerate() {
            b |= f.is_some_and(|f| f.read(r) != 0) as u8 * [1, 2, 4][i];
        }
        let wheel = -self.wheel.map_or(0, |f| f.read(r)).clamp(-8, 8);
        Some(if self.x.rel {
            Pointer { step: Some((self.x.read(r), self.y.read(r))), buttons: Some(b), wheel, ..Default::default() }
        } else {
            Pointer { x: self.x.scaled(r), y: self.y.scaled(r), buttons: Some(b), wheel, step: None }
        })
    }
}

/// Dalla descrizione dei rapporti: dove stanno posizione, rotella e tasti.
pub fn layout(d: &[u8]) -> Option<Map> {
    let (mut page, mut min, mut max, mut size, mut count, mut id) = (0u32, 0i32, 0i32, 0usize, 0usize, 0u8);
    let mut stack = Vec::new();
    let mut usages: Vec<u32> = Vec::new();
    let mut span = (0u32, 0u32);
    let mut bits = [0usize; 256];
    let mut maps: Vec<(Map, bool, bool)> = Vec::new();
    let mut at = 0;
    while at < d.len() {
        let b = d[at];
        if b == 0xFE {
            at += 3 + d.get(at + 1).copied().unwrap_or(0) as usize;
            continue;
        }
        let n = [0, 1, 2, 4][b as usize & 3];
        let raw = d.get(at + 1..at + 1 + n)?;
        at += 1 + n;
        let v = raw.iter().rev().fold(0u32, |a, x| a << 8 | *x as u32);
        let signed = if n > 0 && n < 4 && v >> (n * 8 - 1) != 0 { (v | u32::MAX << (n * 8)) as i32 } else { v as i32 };
        let full = |v: u32| if n == 4 { v } else { page << 16 | v };
        match b & 0xFC {
            0x04 => page = v,
            0x14 => min = signed,
            0x24 => max = if min >= 0 { v as i32 } else { signed },
            0x74 => size = (v as usize).min(1024),
            0x94 => count = (v as usize).min(1024),
            0x84 => {
                id = v as u8;
                if bits[id as usize] == 0 {
                    bits[id as usize] = 8;
                }
            }
            0xA4 => stack.push((page, min, max, size, count, id)),
            0xB4 => (page, min, max, size, count, id) = stack.pop()?,
            0x08 => usages.push(full(v)),
            0x18 => span.0 = full(v),
            0x28 => span.1 = full(v),
            0x80 => {
                let start = bits[id as usize];
                bits[id as usize] += size * count;
                if v & 1 == 0 && v & 2 != 0 {
                    let i = maps.iter().position(|m| m.0.id == id).unwrap_or_else(|| {
                        maps.push((Map { id, ..Default::default() }, false, false));
                        maps.len() - 1
                    });
                    let (m, x, y) = &mut maps[i];
                    for k in 0..count {
                        let u = match usages.get(k).or(usages.last()) {
                            Some(u) => *u,
                            None if span.0 + k as u32 <= span.1 => span.0 + k as u32,
                            None => break,
                        };
                        let f = Field { bit: start + k * size, size, min, max, rel: v & 4 != 0 };
                        match u {
                            0x1_0030 if !*x => (m.x, *x) = (f, true),
                            0x1_0031 if !*y => (m.y, *y) = (f, true),
                            0x1_0038 => m.wheel = Some(f),
                            0x9_0001..=0x9_0003 => m.buttons[(u - 0x9_0001) as usize] = Some(f),
                            _ => {}
                        }
                    }
                }
                usages.clear();
                span = (0, 0);
            }
            0x90 | 0xB0 | 0xA0 | 0xC0 => {
                usages.clear();
                span = (0, 0);
            }
            _ => {}
        }
    }
    maps.into_iter().find(|m| m.1 && m.2).map(|m| m.0)
}

/// Una tastiera di qualunque forma, dalla descrizione dei rapporti: anche i tasti multimediali.
pub struct Keys {
    /// (rapporto, bit, uso) dei tasti con un bit ciascuno.
    bits: Vec<(u8, usize, u32)>,
    /// (rapporto, bit, misura, quanti, uso del primo valore, primo valore) degli elenchi.
    lists: Vec<(u8, usize, usize, usize, u32, u32)>,
    held: Vec<(u8, u32)>,
    last: u32,
    again: u64,
}

const KEYS: u32 = 7 << 16;
const MEDIA: u32 = 0xC << 16;

impl Keys {
    pub fn new(d: &[u8]) -> Option<Keys> {
        let mut k = Keys { bits: Vec::new(), lists: Vec::new(), held: Vec::new(), last: 0, again: 0 };
        // Come in `layout`, ma servono solo gli usi delle pagine 7 (tasti) e 12 (multimediali).
        let (mut page, mut min, mut size, mut count, mut id) = (0u32, 0u32, 0usize, 0usize, 0u8);
        let (mut stack, mut usages, mut span) = (Vec::new(), Vec::new(), (0u32, 0u32));
        let mut at = [0usize; 256];
        let mut i = 0;
        while i < d.len() {
            let b = d[i];
            if b == 0xFE {
                i += 3 + d.get(i + 1).copied().unwrap_or(0) as usize;
                continue;
            }
            let n = [0, 1, 2, 4][b as usize & 3];
            let v = d.get(i + 1..i + 1 + n)?.iter().rev().fold(0u32, |a, x| a << 8 | *x as u32);
            i += 1 + n;
            let full = |v: u32| if n == 4 { v } else { page << 16 | v };
            match b & 0xFC {
                0x04 => page = v,
                0x14 => min = v,
                0x74 => size = (v as usize).min(1024),
                0x94 => count = (v as usize).min(1024),
                0x84 => {
                    id = v as u8;
                    at[id as usize] = at[id as usize].max(8);
                }
                0xA4 => stack.push((page, min, size, count, id)),
                0xB4 => (page, min, size, count, id) = stack.pop()?,
                0x08 => usages.push(full(v)),
                0x18 => span.0 = full(v),
                0x28 => span.1 = full(v),
                0x80 => {
                    let start = at[id as usize];
                    at[id as usize] += size * count;
                    let ours = |u: u32| matches!(u >> 16, 7 | 0xC);
                    if v & 3 == 2 && size == 1 {
                        for k2 in 0..count {
                            let u = usages.get(k2).copied().unwrap_or(span.0 + k2 as u32);
                            if ours(u) && (k2 < usages.len() || u <= span.1) {
                                k.bits.push((id, start + k2, u));
                            }
                        }
                    } else if v & 3 == 0 && usages.is_empty() && ours(span.0) && (1..=32).contains(&size) {
                        k.lists.push((id, start, size, count.min(32), span.0, min));
                    } else if v & 3 == 0 && (1..=32).contains(&size) {
                        // Un elenco con usi sparsi: ogni valore e' un posto nell'elenco.
                        for (j, u) in usages.iter().enumerate().filter(|(_, u)| ours(**u)) {
                            k.lists.push((id, start, size, count.min(32), *u, 1 << 31 | (min + j as u32)));
                        }
                    }
                    usages.clear();
                    span = (0, 0);
                }
                0x90 | 0xB0 | 0xA0 | 0xC0 => {
                    usages.clear();
                    span = (0, 0);
                }
                _ => {}
            }
        }
        (!k.bits.is_empty() || !k.lists.is_empty()).then_some(k)
    }

    pub fn report(&mut self, r: &[u8]) {
        let numbered = self.bits.iter().map(|b| b.0).chain(self.lists.iter().map(|l| l.0)).any(|i| i != 0);
        let id = if numbered { r.first().copied().unwrap_or(0) } else { 0 };
        let read = |bit: usize, size: usize| Field { bit, size, min: 0, max: 0, rel: false }.read(r) as u32;
        let mut now: Vec<u32> = Vec::new();
        let mut mine = false;
        for b in self.bits.iter().filter(|b| b.0 == id) {
            mine = true;
            if read(b.1, 1) != 0 {
                now.push(b.2);
            }
        }
        for l in self.lists.iter().filter(|l| l.0 == id) {
            mine = true;
            for i in 0..l.3 {
                let v = read(l.1 + i * l.2, l.2);
                if l.5 >> 31 != 0 {
                    if v == l.5 & !(1 << 31) {
                        now.push(l.4);
                    }
                } else if v >= l.5 {
                    let u = l.4 + (v - l.5);
                    if u == KEYS | 1 {
                        return; // troppi tasti insieme
                    }
                    if u & 0xFFFF != 0 && (u >> 16 != 7 || u & 0xFFFF > 3) {
                        now.push(u);
                    }
                }
            }
        }
        if !mine {
            return;
        }
        let old: Vec<u32> = self.held.iter().filter(|h| h.0 == id).map(|h| h.1).collect();
        old.iter().filter(|u| !now.contains(u)).for_each(|u| press(*u, false));
        for u in now.iter().filter(|u| !old.contains(u)) {
            press(*u, true);
            if u >> 16 == 7 && u & 0xFF < 0xE0 {
                (self.last, self.again) = (*u, crate::interrupts::uptime_ms() + 450);
            }
        }
        self.held.retain(|h| h.0 != id);
        self.held.extend(now.into_iter().map(|u| (id, u)));
    }
    /// La ripetizione dei tasti tenuti premuti.
    pub fn again(&mut self) {
        let now = crate::interrupts::uptime_ms();
        if self.last != 0 && now >= self.again && self.held.iter().any(|h| h.1 == self.last) {
            press(self.last, true);
            self.again = now + 40;
        }
    }
    /// Il dispositivo se n'e' andato con dei tasti premuti.
    pub fn release(&mut self) {
        self.held.drain(..).for_each(|h| press(h.1, false));
    }
}

fn press(u: u32, down: bool) {
    match u & !0xFFFF {
        KEYS if u & 0xFFFF < 0x100 => key(u as u8, down),
        MEDIA => media((u & 0xFFFF) as u16, down),
        _ => {}
    }
}

/// Un tasto multimediale (pagina 12), con i codici delle tastiere PS/2.
pub fn media(u: u16, down: bool) {
    let c: u8 = match u {
        0xE9 => 0x30,
        0xEA => 0x2E,
        0xE2 => 0x20,
        0xCD => 0x22,
        0xB5 => 0x19,
        0xB6 => 0x10,
        0xB7 => 0x24,
        _ => return,
    };
    crate::interrupts::push_scancode(0xE0);
    crate::interrupts::push_scancode(c | (!down as u8) << 7);
}

/// Codici USB da 4 a 0x64 nei codici delle tastiere PS/2 (con 0x80: preceduti da E0).
#[rustfmt::skip]
const CODES: [u8; 97] = [
    0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13, 0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
    0x1C, 0x01, 0x0E, 0x0F, 0x39, 0x0C, 0x0D, 0x1A, 0x1B, 0x2B, 0x2B, 0x27, 0x28, 0x29, 0x33, 0x34, 0x35, 0x3A,
    0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58,
    0xB7, 0x46, 0, 0xD2, 0xC7, 0xC9, 0xD3, 0xCF, 0xD1, 0xCD, 0xCB, 0xD0, 0xC8,
    0x45, 0xB5, 0x37, 0x4A, 0x4E, 0x9C, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49, 0x52, 0x53,
    0x56,
];

fn key(k: u8, down: bool) {
    let c = match k {
        4..=0x64 => CODES[k as usize - 4],
        0x65 => 0xDD,
        0xE0..=0xE7 => [0x1D, 0x2A, 0x38, 0xDB, 0x9D, 0x36, 0xB8, 0xDC][k as usize - 0xE0],
        _ => 0,
    };
    if c == 0 {
        return;
    }
    if c & 0x80 != 0 {
        crate::interrupts::push_scancode(0xE0);
    }
    crate::interrupts::push_scancode(c & 0x7F | (!down as u8) << 7);
}
