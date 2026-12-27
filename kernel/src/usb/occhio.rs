//! Webcam USB (classe video, UVC): quelle dei portatili e quelle da mettere sullo schermo, senza driver
//! del produttore. Si accende solo mentre qualcuno la guarda e si spegne subito dopo.

use super::{Endpoint, Face, Handle};
use crate::audio::low;
use crate::memory::free_order;
use crate::paging::phys_to_virt;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Mjpeg,
    /// Due punti in quattro byte: Y U Y V.
    Yuy2,
    /// Luminosita' intera, colori a meta'.
    Nv12,
}

/// Una misura che la webcam sa fare.
#[derive(Clone, Copy, Debug)]
pub struct Mode {
    pub kind: Kind,
    pub w: usize,
    pub h: usize,
    format: u8,
    frame: u8,
    /// Fra un'immagine e l'altra, in decimilionesimi di secondo.
    gap: u32,
}

#[derive(Clone)]
pub struct Eye {
    pub dev: Handle,
    pub name: String,
    /// Interfaccia delle immagini e versione della classe.
    face: u8,
    version: u16,
    pub modes: Vec<Mode>,
    /// Varianti dell'interfaccia, ognuna con il suo canale.
    ways: Vec<(u8, Endpoint)>,
}

static LIST: Mutex<Vec<Eye>> = Mutex::new(Vec::new());

pub fn list() -> Vec<Eye> {
    without_interrupts(|| LIST.lock().clone())
}
pub(super) fn add(e: Eye) {
    crate::serial_log(format_args!("[usb] webcam {}: {} misure", e.name, e.modes.len()));
    without_interrupts(|| LIST.lock().push(e));
}
pub(super) fn gone(dev: Handle) {
    without_interrupts(|| LIST.lock().retain(|e| e.dev != dev));
}

fn w16(d: &[u8], at: usize) -> usize {
    d.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize)
}
fn w32(d: &[u8], at: usize) -> u32 {
    d.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Il ritmo piu' vicino a 30 immagini al secondo fra quelli dichiarati.
fn pace(d: &[u8]) -> u32 {
    const WANT: u32 = 333_333;
    let n = d.get(25).copied().unwrap_or(0) as usize;
    let l: Vec<u32> = (0..n.max(1)).map(|i| w32(d, 26 + i * 4)).filter(|g| *g > 0).collect();
    if n == 0 {
        // Da un minimo a un massimo.
        return if l.is_empty() { w32(d, 21) } else { WANT.clamp(l[0], w32(d, 30).max(l[0])) };
    }
    l.into_iter().min_by_key(|g| g.abs_diff(WANT)).unwrap_or(w32(d, 21))
}

/// Una webcam, se fra le interfacce ce n'e' una con immagini che sappiamo leggere.
pub(super) fn know(dev: Handle, name: &str, all: &[Face]) -> Option<Eye> {
    let control = all.iter().find(|f| (f.class, f.sub) == (14, 1))?;
    let version = w16(&control.own, 3) as u16;
    for first in all.iter().filter(|f| (f.class, f.sub, f.alt) == (14, 2, 0)) {
        let mut modes = Vec::new();
        let (mut at, mut now) = (0, None);
        while let Some(&n) = first.own.get(at).filter(|n| **n > 2) {
            let Some(d) = first.own.get(at..at + n as usize) else { break };
            at += n as usize;
            match d[2] {
                4 if d.len() >= 9 => now = match &d[5..9] {
                    b"YUY2" => Some((Kind::Yuy2, d[3])),
                    b"NV12" => Some((Kind::Nv12, d[3])),
                    _ => None,
                },
                6 => now = d.get(3).map(|f| (Kind::Mjpeg, *f)),
                16 => now = None,
                5 | 7 if d.len() >= 30 => {
                    if let Some((kind, format)) = now {
                        let (w, h) = (w16(d, 5), w16(d, 7));
                        if (16..=4096).contains(&w) && (16..=4096).contains(&h) {
                            modes.push(Mode { kind, w, h, format, frame: d[3], gap: pace(d) });
                        }
                    }
                }
                _ => {}
            }
        }
        let ways: Vec<(u8, Endpoint)> = all.iter().filter(|f| f.number == first.number).filter_map(|f| f.eps.iter().find(|e| e.addr & 0x80 != 0 && matches!(e.kind, 1 | 2)).map(|e| (f.alt, *e))).collect();
        if !modes.is_empty() && !ways.is_empty() {
            return Some(Eye { dev, name: name.into(), face: first.number, version, modes, ways });
        }
    }
    None
}

/// Le misure da proporre, dalla piu' grande: per ognuna il modo meno pesante per il cavo.
pub fn sizes(e: &Eye) -> Vec<Mode> {
    let mut l: Vec<Mode> = Vec::new();
    for m in &e.modes {
        match l.iter_mut().find(|o| (o.w, o.h) == (m.w, m.h)) {
            Some(o) => {
                if m.kind == Kind::Mjpeg && o.kind != Kind::Mjpeg {
                    *o = *m;
                }
            }
            None => l.push(*m),
        }
    }
    l.sort_by_key(|m| core::cmp::Reverse(m.w * m.h));
    l
}

const BULK: usize = 65536;

/// Una webcam accesa.
pub struct Live {
    eye: Eye,
    pub mode: Mode,
    pipe: usize,
    way: Endpoint,
    /// Per i canali a blocchi: la memoria in cui arrivano.
    page: Option<u64>,
    /// Quanto e' lungo un gruppo, quanto ne e' passato e quanto se n'e' chiesto ora.
    group: usize,
    past: usize,
    ask: usize,
    joint: Joint,
}

/// Rimette insieme le immagini dai pacchetti.
struct Joint {
    now: Vec<u8>,
    side: u8,
    spoiled: bool,
    most: usize,
    /// L'ultima immagine finita.
    done: Option<Vec<u8>>,
}

impl Joint {
    fn end(&mut self) {
        let d = core::mem::take(&mut self.now);
        if !d.is_empty() && !self.spoiled {
            self.done = Some(d);
        }
        self.spoiled = false;
    }
    fn packet(&mut self, p: &[u8]) {
        let n = p.first().copied().unwrap_or(0) as usize;
        if n < 2 || n > p.len() {
            return;
        }
        let bits = p[1];
        if bits & 1 != self.side {
            // Cambia il lato: comincia un'altra immagine, anche se la fine non e' stata annunciata.
            self.side = bits & 1;
            self.end();
        }
        self.spoiled |= bits & 0x40 != 0;
        self.more(&p[n..]);
        if bits & 2 != 0 {
            self.end();
        }
    }
    fn more(&mut self, d: &[u8]) {
        if self.now.len() + d.len() > self.most {
            self.spoiled = true;
        } else if self.now.try_reserve(d.len()).is_ok() {
            self.now.extend_from_slice(d);
        }
    }
}

const E_GONE: &str = "la webcam non e' piu' collegata";

impl Live {
    pub fn open(eye: &Eye, mode: Mode) -> Result<Live, &'static str> {
        let dev = eye.dev;
        // Che cosa si vuole; la webcam risponde con quello che fara' davvero.
        let len = match eye.version {
            0..0x110 => 26,
            0x110..0x150 => 34,
            _ => 48,
        };
        let mut ask = alloc::vec![0u8; len];
        ask[0] = 1;
        ask[2] = mode.format;
        ask[3] = mode.frame;
        ask[4..8].copy_from_slice(&mode.gap.to_le_bytes());
        let set = |what: u8, d: &mut [u8]| dev.control([0x21, 1, 0, what, eye.face, 0, len as u8, 0], d);
        let get = |code: u8, d: &mut [u8]| dev.control([0xA1, code, 0, 1, eye.face, 0, len as u8, 0], d);
        // Se l'avevamo lasciata accesa.
        dev.control([1, 11, 0, 0, eye.face, 0, 0, 0], &mut []);
        const E: &str = "la webcam non accetta questa misura";
        set(1, &mut ask).ok_or(E)?;
        let mut got = alloc::vec![0u8; len];
        let n = get(0x81, &mut got).ok_or(E)?;
        if n < 26 || (got[2], got[3]) != (mode.format, mode.frame) {
            return Err(E);
        }
        let (mut frame, need) = (w32(&got, 18) as usize, w32(&got, 22) as usize);
        set(2, &mut got).ok_or(E)?;
        let raw = match mode.kind {
            Kind::Mjpeg => 0,
            Kind::Yuy2 => mode.w * mode.h * 2,
            Kind::Nv12 => mode.w * mode.h * 3 / 2,
        };
        frame = frame.max(raw).max(mode.w * mode.h * 2).min(32 << 20);
        // Il canale piu' piccolo che basta: gli altri togono posto ai vicini.
        let mut ways = eye.ways.clone();
        ways.sort_by_key(|w| w.1.turn());
        let first = ways.iter().position(|w| w.1.kind == 2 || w.1.turn() >= need).unwrap_or(ways.len() - 1);
        ways.rotate_left(first);
        for (alt, way) in ways {
            if way.kind == 1 && dev.control([1, 11, alt, 0, eye.face, 0, 0, 0], &mut []).is_none() {
                continue;
            }
            let Some(pipe) = dev.open(&way) else { continue };
            let page = if way.kind == 2 { Some(low(4).ok_or("memoria esaurita")?) } else { None };
            if let Some(p) = page {
                dev.start(pipe, p, need.clamp(512, BULK));
            }
            let joint = Joint { now: Vec::new(), side: 2, spoiled: false, most: frame, done: None };
            return Ok(Live { eye: eye.clone(), mode, pipe, way, page, group: need.max(512), past: 0, ask: need.clamp(512, BULK), joint });
        }
        dev.control([1, 11, 0, 0, eye.face, 0, 0, 0], &mut []);
        Err("la webcam e' attaccata a una porta che non regge le immagini: prova una porta USB 3")
    }

    /// Raccoglie quello che e' arrivato; restituisce l'ultima immagine intera, se ce n'e' una nuova.
    pub fn look(&mut self) -> Result<Option<Vec<u8>>, &'static str> {
        let j = &mut self.joint;
        match self.page {
            None => {
                if !self.eye.dev.pour(self.pipe, &mut |p| j.packet(p)) {
                    return Err(E_GONE);
                }
            }
            Some(page) => {
                for _ in 0..64 {
                    let Some(r) = self.eye.dev.done(self.pipe) else { break };
                    let n = match r {
                        Ok(n) => n,
                        Err(super::Fault::Stall) => {
                            self.eye.dev.unhalt(self.pipe, self.way.addr);
                            0
                        }
                        Err(_) => return Err(E_GONE),
                    };
                    let d = unsafe { core::slice::from_raw_parts(phys_to_virt(page) as *const u8, n) };
                    // L'intestazione sta solo all'inizio di ogni gruppo.
                    if self.past > 0 { j.more(d) } else { j.packet(d) }
                    self.past += n;
                    if n < self.ask || self.past >= self.group {
                        self.past = 0;
                    }
                    self.ask = (self.group - self.past).min(BULK);
                    self.eye.dev.start(self.pipe, page, self.ask);
                }
            }
        }
        Ok(j.done.take())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let dev = self.eye.dev;
        match self.page {
            None => dev.shut(self.pipe),
            Some(p) => {
                dev.cancel(self.pipe);
                free_order(p, 4);
            }
        }
        // La variante zero non passa niente: la spia si spegne.
        dev.control([1, 11, 0, 0, self.eye.face, 0, 0, 0], &mut []);
        if self.way.kind == 2 {
            dev.control([2, 1, 0, 0, self.way.addr, 0, 0, 0], &mut []);
        }
    }
}

/// Le tabelle che quasi tutte le webcam danno per scontate e che un file JPEG deve avere.
fn tables() -> Vec<u8> {
    const DC: [([u8; 16], [u8; 12]); 2] = [([0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]), ([0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0], [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11])];
    const AC: [([u8; 16], &[u8; 162]); 2] = [
        ([0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7D], b"\x01\x02\x03\x00\x04\x11\x05\x12\x21\x31\x41\x06\x13\x51\x61\x07\x22\x71\x14\x32\x81\x91\xa1\x08\x23\x42\xb1\xc1\x15\x52\xd1\xf0\x24\x33\x62\x72\x82\x09\x0a\x16\x17\x18\x19\x1a\x25\x26\x27\x28\x29\x2a\x34\x35\x36\x37\x38\x39\x3a\x43\x44\x45\x46\x47\x48\x49\x4a\x53\x54\x55\x56\x57\x58\x59\x5a\x63\x64\x65\x66\x67\x68\x69\x6a\x73\x74\x75\x76\x77\x78\x79\x7a\x83\x84\x85\x86\x87\x88\x89\x8a\x92\x93\x94\x95\x96\x97\x98\x99\x9a\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xe1\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xf1\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa"),
        ([0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77], b"\x00\x01\x02\x03\x11\x04\x05\x21\x31\x06\x12\x41\x51\x07\x61\x71\x13\x22\x32\x81\x08\x14\x42\x91\xa1\xb1\xc1\x09\x23\x33\x52\xf0\x15\x62\x72\xd1\x0a\x16\x24\x34\xe1\x25\xf1\x17\x18\x19\x1a\x26\x27\x28\x29\x2a\x35\x36\x37\x38\x39\x3a\x43\x44\x45\x46\x47\x48\x49\x4a\x53\x54\x55\x56\x57\x58\x59\x5a\x63\x64\x65\x66\x67\x68\x69\x6a\x73\x74\x75\x76\x77\x78\x79\x7a\x82\x83\x84\x85\x86\x87\x88\x89\x8a\x92\x93\x94\x95\x96\x97\x98\x99\x9a\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa"),
    ];
    let mut o = alloc::vec![0xFF, 0xC4, 0x01, 0xA2];
    for i in 0..2 {
        o.push(i as u8);
        o.extend_from_slice(&DC[i].0);
        o.extend_from_slice(&DC[i].1);
        o.push(0x10 | i as u8);
        o.extend_from_slice(&AC[i].0);
        o.extend_from_slice(AC[i].1);
    }
    o
}

/// Un'immagine MJPEG come file JPEG completo.
pub fn whole(d: &[u8]) -> Option<Vec<u8>> {
    if !d.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let (mut at, mut have) = (2, false);
    // Si guarda ogni capitolo fino all'inizio dell'immagine vera.
    let sos = loop {
        let m = d.get(at..at + 4)?;
        if m[0] != 0xFF {
            return None;
        }
        match m[1] {
            0xFF => {
                at += 1;
                continue;
            }
            0xDA => break at,
            0xC4 => have = true,
            _ => {}
        }
        at += 2 + u16::from_be_bytes([m[2], m[3]]) as usize;
    };
    let mut o = Vec::with_capacity(d.len() + 424);
    o.extend_from_slice(&d[..sos]);
    if !have {
        o.extend_from_slice(&tables());
    }
    o.extend_from_slice(&d[sos..]);
    Some(o)
}

/// Punti da luminosita' e colore (BT.601, come fanno le webcam).
fn dot(y: i32, u: i32, v: i32) -> u32 {
    let (y, u, v) = ((y - 16) * 298, u - 128, v - 128);
    let c = |x: i32| (x + 128 >> 8).clamp(0, 255) as u32;
    0xFF00_0000 | c(y + 409 * v) << 16 | c(y - 100 * u - 208 * v) << 8 | c(y + 516 * u)
}

pub fn picture(m: &Mode, d: &[u8]) -> Option<crate::pic::Pic> {
    let (w, h) = (m.w, m.h);
    let px = match m.kind {
        Kind::Mjpeg => return crate::pic::decode(&whole(d)?).ok(),
        Kind::Yuy2 => {
            if d.len() < w * h * 2 {
                return None;
            }
            d[..w * h * 2].chunks_exact(4).flat_map(|p| [dot(p[0] as i32, p[1] as i32, p[3] as i32), dot(p[2] as i32, p[1] as i32, p[3] as i32)]).collect()
        }
        Kind::Nv12 => {
            if d.len() < w * h * 3 / 2 {
                return None;
            }
            let c = &d[w * h..];
            (0..w * h).map(|i| (i % w, i / w)).map(|(x, y)| {
                let k = y / 2 * w + (x & !1);
                dot(d[y * w + x] as i32, c[k] as i32, c[k + 1] as i32)
            }).collect()
        }
    };
    Some(crate::pic::Pic { w, h, px })
}
