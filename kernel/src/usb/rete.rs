//! Adattatori di rete USB con i protocolli comuni: CDC ECM e NCM (anche i Realtek, nella loro
//! seconda configurazione) e RNDIS, usato dai telefoni Android che condividono la connessione.
//! In piu' il protocollo proprio degli ASIX AX88179, ricavato dal driver di Linux (GPL versione 2):
//! QEMU non lo imita, quindi aspetta una prova su un adattatore vero.

use super::{Handle, wait};
use crate::audio::low;
use crate::memory::free_order;
use crate::nic::Card;
use crate::paging::phys_to_virt;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Ecm,
    Ncm,
    Rndis,
    Asix,
}

pub struct Spec {
    pub kind: Kind,
    /// Interfaccia di controllo e interfaccia dei dati, con la sua variante attiva.
    pub control: u8,
    pub data: (u8, u8),
    pub input: usize,
    pub output: usize,
    pub ends: (u8, u8),
    pub packet: usize,
    pub mac: Option<[u8; 6]>,
}

const ORDER: usize = 2;
const ROOM: usize = 4096 << ORDER;
const RNDIS_HEAD: usize = 44;

struct UsbNet {
    dev: Handle,
    s: Spec,
    mac: [u8; 6],
    rx: u64,
    tx: u64,
    /// Quanto si chiede per volta.
    ask: usize,
    listening: bool,
    sending: bool,
    /// Il pacchetto finisce esatto: serve un pacchetto vuoto per dirlo.
    empty: bool,
    ready: VecDeque<Vec<u8>>,
    queue: VecDeque<Vec<u8>>,
    failures: u32,
    seq: u16,
    /// NCM: allineamento dei pacchetti in uscita (divisore, resto).
    align: (usize, usize),
    /// ASIX: quando ricontrollare il cavo, e cosa ha detto l'ultima volta.
    check: u64,
    cable: u16,
}

fn u16a(b: &[u8], o: usize) -> usize {
    b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as usize)
}
fn u32a(b: &[u8], o: usize) -> usize {
    b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()) as usize)
}

/// Una domanda RNDIS e la sua risposta.
fn ask(dev: &Handle, face: u8, words: &[u32]) -> Option<Vec<u8>> {
    let mut m: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let n = m.len() as u16;
    m[4..8].copy_from_slice(&(n as u32).to_le_bytes());
    dev.control([0x21, 0, 0, 0, face, 0, n as u8, (n >> 8) as u8], &mut m)?;
    let mut r = alloc::vec![0u8; 1024];
    for _ in 0..50 {
        wait(10);
        let Some(k) = dev.control([0xA1, 1, 0, 0, face, 0, 0, 4], &mut r) else { continue };
        if k >= 16 && u32a(&r, 0) == (words[0] | 1 << 31) as usize {
            r.truncate(k);
            return (u32a(&r, 12) == 0).then_some(r);
        }
    }
    None
}

/// Registri ASIX: 1 la scheda, 2 il cavo.
fn asix_set(dev: &Handle, what: u8, at: u8, index: u8, v: &[u8]) -> Option<usize> {
    dev.control([0x40, what, at, 0, index, 0, v.len() as u8, 0], &mut v.to_vec())
}

/// Accende l'adattatore. Da chiamare senza tenere bloccati i controller.
pub fn start(dev: Handle, mut s: Spec) -> Option<alloc::boxed::Box<dyn Card>> {
    let mut want = ROOM.min(dev.most()?);
    let mut align = (4, 0);
    let mut mac = s.mac;
    match s.kind {
        Kind::Rndis => {
            let r = ask(&dev, s.control, &[2, 0, 1, 1, 0, want as u32])?;
            if u32a(&r, 36) > ROOM {
                return None;
            }
            let r = ask(&dev, s.control, &[4, 0, 2, 0x0101_0101, 0, 0, 0])?;
            let at = 8 + u32a(&r, 20);
            mac = r.get(at..at + 6)?.try_into().ok();
            // Pacchetti per noi, per tutti e per i gruppi.
            ask(&dev, s.control, &[5, 0, 3, 0x0001_010E, 4, 20, 0, 0x0B])?;
        }
        Kind::Ncm => {
            let mut p = [0u8; 28];
            dev.control([0xA1, 0x80, 0, 0, s.control, 0, 28, 0], &mut p)?;
            let most = u32a(&p, 4).clamp(2048, want.max(2048));
            align = (u16a(&p, 20).max(4), u16a(&p, 22));
            dev.control([0x21, 0x86, 0, 0, s.control, 0, 4, 0], &mut (most as u32).to_le_bytes());
            want = most;
        }
        Kind::Ecm => want = 2048,
        Kind::Asix => {
            asix_set(&dev, 1, 0x26, 2, &[0, 0])?;
            asix_set(&dev, 1, 0x26, 2, &[0x20, 0])?;
            wait(500);
            asix_set(&dev, 1, 0x33, 1, &[3])?;
            wait(200);
            let mut m = [0u8; 6];
            dev.control([0xC0, 1, 0x10, 0, 6, 0, 6, 0], &mut m).filter(|n| *n == 6)?;
            mac = Some(m);
            asix_set(&dev, 1, 0x55, 1, &[0x34]);
            asix_set(&dev, 1, 0x54, 1, &[0x52]);
            // Controlli dei pacchetti: li facciamo noi.
            asix_set(&dev, 1, 0x34, 1, &[0]);
            asix_set(&dev, 1, 0x35, 1, &[0]);
            asix_set(&dev, 1, 0x0B, 2, &0x03AAu16.to_le_bytes())?;
            asix_set(&dev, 1, 0x24, 1, &[0x64]);
            asix_set(&dev, 1, 0x22, 2, &0x0133u16.to_le_bytes());
            asix_set(&dev, 2, 3, 0, &0x1200u16.to_le_bytes());
            want = want.min(14 * 1024);
        }
    }
    if s.data.1 > 0 {
        dev.control([1, 11, s.data.1, 0, s.data.0, 0, 0, 0], &mut [])?;
    }
    if matches!(s.kind, Kind::Ecm | Kind::Ncm) {
        dev.control([0x21, 0x43, 0x0E, 0, s.control, 0, 0, 0], &mut []);
    }
    s.packet = s.packet.max(8);
    let mac = mac.filter(|m| *m != [0; 6] && m[0] & 1 == 0)?;
    let (rx, tx) = (low(ORDER)?, low(ORDER)?);
    Some(alloc::boxed::Box::new(UsbNet { dev, s, mac, rx, tx, ask: want, listening: false, sending: false, empty: false, ready: VecDeque::new(), queue: VecDeque::new(), failures: 0, seq: 0, align, check: 0, cable: 0 }))
}

impl UsbNet {
    fn unpack(&mut self, b: &[u8]) {
        let mut take = |at: usize, n: usize| {
            if let Some(p) = b.get(at..at.saturating_add(n)).filter(|p| (14..=1518).contains(&p.len())) {
                self.ready.push_back(p.to_vec());
            }
        };
        match self.s.kind {
            Kind::Asix => {
                // In coda: quanti pacchetti e dove comincia l'elenco delle lunghezze.
                let Some(end) = b.len().checked_sub(4) else { return };
                let (count, list) = (u16a(b, end), u16a(b, end + 2));
                if list + count * 4 > end {
                    return;
                }
                let mut at = 0;
                for i in 0..count {
                    let h = u32a(b, list + i * 4);
                    let n = h >> 16 & 0x1FFF;
                    if at + n > list {
                        break;
                    }
                    if n > 16 && h & (1 << 29 | 1 << 31) == 0 {
                        take(at + 2, n - 2);
                    }
                    at += n.next_multiple_of(8);
                }
            }
            Kind::Ecm => take(0, b.len()),
            Kind::Rndis => {
                let mut at = 0;
                while at + RNDIS_HEAD <= b.len() && u32a(b, at) == 1 {
                    take((at + 8).saturating_add(u32a(b, at + 8)), u32a(b, at + 12));
                    let n = u32a(b, at + 4);
                    if n < RNDIS_HEAD {
                        break;
                    }
                    at = at.saturating_add(n);
                }
            }
            Kind::Ncm => {
                if b.len() < 12 || b[..4] != *b"NCMH" {
                    return;
                }
                let mut ndp = u16a(b, 10);
                for _ in 0..16 {
                    if ndp < 12 || !matches!(b.get(ndp..ndp + 4), Some(b"NCM0" | b"NCM1")) {
                        break;
                    }
                    let mut e = ndp + 8;
                    while e + 4 <= (ndp + u16a(b, ndp + 4)).min(b.len()) && u16a(b, e) != 0 && u16a(b, e + 2) != 0 {
                        take(u16a(b, e), u16a(b, e + 2));
                        e += 4;
                    }
                    ndp = u16a(b, ndp + 6);
                }
            }
        }
    }

    fn pack(&mut self, d: &[u8]) -> Vec<u8> {
        let mut v = Vec::with_capacity(d.len() + 64);
        match self.s.kind {
            Kind::Ecm => v.extend(d),
            Kind::Asix => {
                let pad = (d.len() + 8) % self.s.packet == 0;
                v.extend((d.len() as u32).to_le_bytes());
                v.extend(if pad { 0x8000_8000u32 } else { 0 }.to_le_bytes());
                v.extend(d);
            }
            Kind::Rndis => {
                let n = (d.len() + RNDIS_HEAD) as u32;
                [1, n, 36, d.len() as u32, 0, 0, 0, 0, 0, 0, 0].iter().for_each(|w: &u32| v.extend(w.to_le_bytes()));
                v.extend(d);
                if v.len() % self.s.packet == 0 {
                    v.push(0); // un byte in piu' chiude il trasferimento
                }
            }
            Kind::Ncm => {
                let (div, rem) = self.align;
                let at = 28usize.next_multiple_of(div) + rem % div;
                let mut n = at + d.len();
                n += (n % self.s.packet == 0) as usize;
                v.extend(b"NCMH");
                for w in [12, self.seq, n as u16, 12] {
                    v.extend(w.to_le_bytes());
                }
                v.extend(b"NCM0");
                for w in [16, 0, at as u16, d.len() as u16, 0, 0] {
                    v.extend(w.to_le_bytes());
                }
                v.resize(at, 0);
                v.extend(d);
                v.resize(n, 0);
                self.seq = self.seq.wrapping_add(1);
            }
        }
        v
    }

    /// La velocita' va detta alla scheda ogni volta che il cavo la ridecide.
    fn asix_cable(&mut self) {
        let now = crate::time::mono_ns();
        if now < self.check {
            return;
        }
        self.check = now + 1_000_000_000;
        let mut b = [0u8; 2];
        if self.dev.control([0xC0, 2, 3, 0, 0x11, 0, 2, 0], &mut b) != Some(2) {
            return;
        }
        let s = u16::from_le_bytes(b) & 0xE400;
        if s == self.cable {
            return;
        }
        self.cable = s;
        if s & 0x400 == 0 {
            return;
        }
        let (mut mode, q) = match s & 0xC000 {
            0x8000 => (0x0139u16, [7, 0x4F, 0, 12, 0xFF]),
            0x4000 => (0x0330, [7, 0xAE, 7, 12, 0xFF]),
            _ => (0x0130, [7, 0xCC, 0x4C, 12, 8]),
        };
        if s & 0x2000 != 0 {
            mode |= 2;
        }
        asix_set(&self.dev, 1, 0x0B, 2, &[0, 0]);
        asix_set(&self.dev, 1, 0x0B, 2, &0x03AAu16.to_le_bytes());
        asix_set(&self.dev, 1, 0x2E, 5, &q);
        asix_set(&self.dev, 1, 0x22, 2, &mode.to_le_bytes());
    }

    fn pump(&mut self) {
        if self.failures > 20 {
            return;
        }
        if self.s.kind == Kind::Asix {
            self.asix_cable();
        }
        if self.sending {
            match self.dev.done(self.s.output) {
                None => {}
                Some(r) => {
                    self.sending = false;
                    if r.is_err() {
                        self.failures += 1;
                        self.dev.unhalt(self.s.output, self.s.ends.1);
                    } else if core::mem::take(&mut self.empty) {
                        self.dev.start(self.s.output, self.tx, 0);
                        self.sending = true;
                    }
                }
            }
        }
        if !self.sending {
            if let Some(d) = self.queue.pop_front() {
                let v = self.pack(&d);
                unsafe { core::ptr::copy_nonoverlapping(v.as_ptr(), phys_to_virt(self.tx), v.len()) };
                self.empty = self.s.kind == Kind::Ecm && v.len() % self.s.packet == 0;
                self.dev.start(self.s.output, self.tx, v.len());
                self.sending = true;
            }
        }
        if self.listening {
            match self.dev.done(self.s.input) {
                None => return,
                Some(Ok(n)) => {
                    self.failures = 0;
                    let b = unsafe { core::slice::from_raw_parts(phys_to_virt(self.rx), n.min(ROOM)) };
                    self.unpack(b);
                }
                Some(Err(_)) => {
                    self.failures += 1;
                    self.dev.unhalt(self.s.input, self.s.ends.0);
                }
            }
        }
        self.dev.start(self.s.input, self.rx, self.ask);
        self.listening = true;
    }
}

impl Card for UsbNet {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.failures <= 20 && self.dev.here() && (self.s.kind != Kind::Asix || self.cable & 0x400 != 0)
    }
    fn gone(&self) -> bool {
        !self.dev.here()
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        if self.ready.is_empty() {
            self.pump();
        }
        self.ready.pop_front()
    }
    fn can_send(&self) -> bool {
        self.queue.len() < 32
    }
    fn send(&mut self, d: &[u8]) {
        self.queue.push_back(d.to_vec());
        self.pump();
    }
}

impl Drop for UsbNet {
    fn drop(&mut self) {
        // Se il dispositivo c'e' ancora i canali potrebbero scrivere qui: prima si fermano.
        self.dev.cancel(self.s.input);
        self.dev.cancel(self.s.output);
        free_order(self.rx, ORDER);
        free_order(self.tx, ORDER);
    }
}
