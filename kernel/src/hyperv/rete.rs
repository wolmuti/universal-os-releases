//! La scheda di rete di Hyper-V: messaggi NVSP, con dentro messaggi RNDIS.

use super::{Channel, Packet, guid, offers, u32a, words};
use crate::audio::low;
use crate::nic::{Card, Nic};
use crate::paging::phys_to_virt;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// Memoria in cui l'ospite lascia i pacchetti: 1 MB.
const ORDER: usize = 8;
const POSTS: usize = 32;

struct Net {
    c: Channel,
    mac: [u8; 6],
    rx: u64,
    tx: Vec<u64>,
    /// Posti di trasmissione liberi.
    free: Vec<usize>,
    ready: VecDeque<Vec<u8>>,
    replies: VecDeque<Vec<u8>>,
    ctl: u64,
    link: bool,
}

pub fn cards() -> Vec<Nic> {
    let kind = guid(0xF861_5163, 0xDF3E, 0x46C5, [0x91, 0x3F, 0xF2, 0xD2, 0xF9, 0x65, 0xED, 0x0E]);
    let mut out = Vec::new();
    for o in offers(kind) {
        match Channel::open(&o).and_then(Net::new) {
            Some(n) => out.push(Nic::new(Box::new(n), "Hyper-V")),
            None => crate::serial_log(format_args!("[hyperv] rete non avviata")),
        }
    }
    out
}

/// Messaggio NVSP: tipo e contenuto, sempre 40 posizioni.
fn nvsp(w: &[u32]) -> Vec<u8> {
    let mut m = words(w);
    m.resize(40, 0);
    m
}

impl Net {
    fn new(mut c: Channel) -> Option<Net> {
        let version = [0x5_0000u32, 0x4_0000, 0x3_0002, 2].into_iter().find(|v| {
            let r = c.ask(&nvsp(&[1, *v, *v]), None, 5000, |_, _| {});
            // Versione accettata, lunghezza massima, stato (1 = bene).
            r.is_some_and(|r| u32a(&r, 0) == 2 && u32a(&r, 12) == 1)
        })?;
        if version != 2 {
            c.send(6, 0, false, None, &nvsp(&[125, 1514, 0, 0, 0]));
        }
        let ndis = if version > 0x4_0000 { 30 } else { 1 };
        c.send(6, 0, false, None, &nvsp(&[100, 6, ndis]));
        let rx = low(ORDER)?;
        let id = c.share(rx, 1 << ORDER)?;
        let r = c.ask(&nvsp(&[101, id, 0xCAFE]), None, 5000, |_, _| {})?;
        if u32a(&r, 0) != 102 || u32a(&r, 4) != 1 {
            return None;
        }
        let mut n = Net { c, mac: [0; 6], rx, tx: crate::nic::buffers(POSTS)?, free: (0..POSTS).collect(), ready: VecDeque::new(), replies: VecDeque::new(), ctl: low(0)?, link: true };
        n.rndis(&[2, 0, 1, 1, 0, 0x4000])?;
        let r = n.rndis(&[4, 0, 2, 0x0101_0101, 0, 0, 0])?;
        let at = 8 + u32a(&r, 20) as usize;
        n.mac = r.get(at..at + 6)?.try_into().ok()?;
        // Pacchetti per noi, per tutti e per i gruppi.
        n.rndis(&[5, 0, 3, 0x0001_010E, 4, 20, 0, 0x0B])?;
        Some(n)
    }

    /// Una domanda RNDIS sul canale di controllo, e la sua risposta.
    fn rndis(&mut self, w: &[u32]) -> Option<Vec<u8>> {
        let mut m = words(w);
        let len = m.len();
        m[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        unsafe { core::ptr::copy_nonoverlapping(m.as_ptr(), phys_to_virt(self.ctl), len) };
        self.c.send(6, u64::MAX, true, Some((self.ctl, len)), &nvsp(&[107, 1, u32::MAX, 0]));
        let mut out = None;
        crate::scsi::until(5000, || {
            self.pump();
            if let Some(i) = self.replies.iter().position(|r| u32a(r, 0) == w[0] | 1 << 31 && u32a(r, 8) == w[2]) {
                out = self.replies.remove(i);
            }
            out.is_some()
        });
        out.filter(|r| u32a(r, 12) == 0)
    }

    fn pump(&mut self) {
        for _ in 0..64 {
            let Some(p) = self.c.recv() else { return };
            match p.kind {
                // Conferma di una nostra spedizione: il suo posto torna libero.
                11 if p.id != u64::MAX && p.id >= 1 << 32 => self.free.push((p.id & 0xFFFF_FFFF) as usize % POSTS),
                7 => self.arrived(&p),
                _ => {}
            }
        }
    }

    fn arrived(&mut self, p: &Packet) {
        let n = u32a(&p.head, 4).min(512) as usize;
        for i in 0..n {
            let (len, at) = (u32a(&p.head, 8 + i * 8) as usize, u32a(&p.head, 12 + i * 8) as usize);
            if at.saturating_add(len) > 4096 << ORDER || len < 8 {
                continue;
            }
            let b = unsafe { core::slice::from_raw_parts(phys_to_virt(self.rx + at as u64), len) };
            match u32a(b, 0) {
                1 => {
                    let mut at = 0;
                    while at + 44 <= len && u32a(b, at) == 1 {
                        let (off, k, all) = (u32a(b, at + 8) as usize, u32a(b, at + 12) as usize, u32a(b, at + 4) as usize);
                        if let Some(d) = b.get((at + 8).saturating_add(off)..).and_then(|b| b.get(..k)).filter(|d| (14..=1518).contains(&d.len())) {
                            self.ready.push_back(d.to_vec());
                        }
                        if all < 44 {
                            break;
                        }
                        at = at.saturating_add(all);
                    }
                }
                // Il cavo virtuale e' stato collegato o staccato.
                7 => match u32a(b, 8) {
                    0x4001_000B => self.link = true,
                    0x4001_000C => self.link = false,
                    _ => {}
                },
                _ => self.replies.push_back(b[..len.min(1024)].to_vec()),
            }
        }
        // L'ospite riprende la memoria solo dopo la conferma.
        self.c.send(11, p.id, false, None, &nvsp(&[108, 1]));
    }
}

impl Card for Net {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.link
    }
    fn speed(&self) -> u32 {
        10_000
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        if self.ready.is_empty() {
            self.pump();
        }
        self.ready.pop_front()
    }
    fn can_send(&self) -> bool {
        !self.free.is_empty()
    }
    fn send(&mut self, d: &[u8]) {
        let Some(i) = self.free.pop() else { return };
        let mut m = words(&[1, d.len() as u32 + 44, 36, d.len() as u32, 0, 0, 0, 0, 0, 0, 0]);
        m.extend(d);
        unsafe { core::ptr::copy_nonoverlapping(m.as_ptr(), phys_to_virt(self.tx[i]), m.len()) };
        if !self.c.send(6, 1 << 32 | i as u64, true, Some((self.tx[i], m.len())), &nvsp(&[107, 0, u32::MAX, 0])) {
            self.free.push(i);
        }
    }
}
