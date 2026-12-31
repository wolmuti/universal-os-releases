//! Un ospite Hyper-V finto, per provare questo modulo senza Hyper-V (`--features hvprova`): risponde
//! ai messaggi e muove gli anelli come descritto nei documenti pubblici. Dietro i dischi e la rete
//! simulati ci sono quelli veri della macchina di prova.

use super::{Guid, PAGES, guid, u16a, u32a, u64a, words};
use crate::ide::{self, Drive, Kind};
use crate::nic::Nic;
use crate::paging::phys_to_virt;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;
use spin::Mutex;

struct Chan {
    /// Le pagine dei due anelli: prima quello dalla macchina all'ospite.
    pages: Vec<u64>,
}
#[derive(Default)]
struct State {
    inbox: u64,
    queue: VecDeque<Vec<u8>>,
    shared: BTreeMap<u32, (usize, Vec<u64>)>,
    chans: BTreeMap<u32, Chan>,
    drives: Vec<Drive>,
    nic: Option<Nic>,
    rx: Vec<u64>,
    frames: VecDeque<Vec<u8>>,
    /// Pezzi della memoria di ricezione in attesa di conferma.
    busy: Vec<bool>,
    turns: u64,
}
static S: Mutex<Option<State>> = Mutex::new(None);

const CHUNK: usize = 4096;
const DATA: usize = (PAGES - 1) * 4096;

fn kinds() -> [Guid; 4] {
    [
        guid(0xBA61_63D9, 0x04A1, 0x4D29, [0xB6, 0x05, 0x72, 0xE2, 0xFF, 0xB1, 0xDC, 0x7F]),
        guid(0xF861_5163, 0xDF3E, 0x46C5, [0x91, 0x3F, 0xF2, 0xD2, 0xF9, 0x65, 0xED, 0x0E]),
        guid(0xF912_AD6D, 0x2B17, 0x48EA, [0xBD, 0x65, 0xF9, 0x27, 0xA6, 0x1C, 0x76, 0x84]),
        guid(0xCFA8_B69E, 0x5B4A, 0x4CC0, [0xB9, 0x8B, 0x8B, 0xA1, 0xA1, 0xF3, 0xF9, 0x5A]),
    ]
}

/// I dischi veri passano all'ospite: il sistema li ritrova solo attraverso il bus.
pub fn take(list: &mut Vec<Drive>) {
    let nic = crate::pci::scan().iter().find_map(crate::nic::init);
    *S.lock() = Some(State { drives: core::mem::take(list), nic, busy: alloc::vec![false; 256], ..Default::default() });
}

pub fn msr(reg: u32, v: u64) {
    let mut g = S.lock();
    let s = g.as_mut().unwrap();
    match reg {
        0x4000_0083 => s.inbox = v & !0xFFF,
        0x4000_0084 => s.deliver(),
        _ => {}
    }
}

pub fn call(control: u64, input: u64) -> u64 {
    let mut g = S.lock();
    let s = g.as_mut().unwrap();
    match control & 0xFFFF {
        0x5C => {
            let b = unsafe { core::slice::from_raw_parts(phys_to_virt(input), 256) };
            assert!(u32a(b, 8) == 1 && u32a(b, 12) <= 240);
            let m = b[16..16 + u32a(b, 12) as usize].to_vec();
            s.message(&m);
            s.deliver();
            0
        }
        0x5D => 0,
        _ => 2,
    }
}

pub fn run() {
    if let Some(s) = S.lock().as_mut() {
        s.run();
    }
}

fn load(p: u64) -> u32 {
    unsafe { core::ptr::read_volatile(phys_to_virt(p) as *const u32) }
}
fn store(p: u64, v: u32) {
    unsafe { core::ptr::write_volatile(phys_to_virt(p) as *mut u32, v) }
}
fn bytes(p: u64, n: usize) -> &'static mut [u8] {
    unsafe { core::slice::from_raw_parts_mut(phys_to_virt(p), n) }
}

impl State {
    fn deliver(&mut self) {
        let slot = self.inbox + 512;
        if load(slot) != 0 {
            return;
        }
        let Some(m) = self.queue.pop_front() else { return };
        let b = bytes(slot, 256);
        b[16..16 + m.len()].copy_from_slice(&m);
        b[4] = m.len() as u8;
        b[5] = !self.queue.is_empty() as u8;
        store(slot, 1);
    }

    fn message(&mut self, m: &[u8]) {
        match u32a(m, 0) {
            14 => {
                assert_eq!(m.len(), 40);
                // Rifiuta la prima versione, per provare anche le successive.
                let ok = u32a(m, 8) == 3 << 16;
                self.queue.push_back(words(&[15, 0, ok as u32, 1]));
            }
            3 => {
                for (i, k) in kinds().iter().enumerate() {
                    let mut o = words(&[1, 0]);
                    o.extend(k);
                    o.resize(196, 0);
                    o[184..188].copy_from_slice(&(i as u32 + 1).to_le_bytes());
                    o[192..196].copy_from_slice(&(i as u32 + 0x101).to_le_bytes());
                    self.queue.push_back(o);
                }
                self.queue.push_back(words(&[4, 0]));
            }
            8 => {
                let n = u32a(m, 20) as usize / 4096;
                assert_eq!(u16a(m, 16) as usize, (8 + n * 8) & 0xFFFF);
                assert_eq!(u16a(m, 18), 1);
                let f = m[28..].chunks_exact(8).map(|c| u64a(c, 0) * 4096).collect();
                self.shared.insert(u32a(m, 12), (n, f));
                self.complete(u32a(m, 12), u32a(m, 8));
            }
            9 => {
                let id = u32a(m, 12);
                self.shared.get_mut(&id).unwrap().1.extend(m[16..].chunks_exact(8).map(|c| u64a(c, 0) * 4096));
                self.complete(id, 0);
            }
            5 => {
                assert_eq!(m.len(), 148);
                let (n, f) = self.shared[&u32a(m, 16)].clone();
                assert!(n == f.len() && u32a(m, 24) as usize == PAGES);
                self.chans.insert(u32a(m, 8), Chan { pages: f });
                self.queue.push_back(words(&[6, 0, u32a(m, 8), u32a(m, 12), 0]));
            }
            _ => {}
        }
    }
    fn complete(&mut self, id: u32, relid: u32) {
        let (n, f) = &self.shared[&id];
        if f.len() == *n {
            self.queue.push_back(words(&[10, 0, relid, id, 0]));
        }
    }

    fn read(&self, ch: u32) -> Option<(Vec<u8>, Vec<u8>)> {
        let p = &self.chans.get(&ch)?.pages;
        let (w, r) = (load(p[0]) as usize, load(p[0] + 4) as usize);
        if w == r {
            return None;
        }
        let take = |at: usize| bytes(p[1 + at % DATA / 4096] + (at % 4096) as u64, 1)[0];
        let h: Vec<u8> = (r..r + 16).map(take).collect();
        let (head, len) = (u16a(&h, 2) as usize * 8, u16a(&h, 4) as usize * 8);
        let all: Vec<u8> = (r..r + len).map(take).collect();
        let tail: Vec<u8> = (r + len..r + len + 8).map(take).collect();
        assert_eq!(u64a(&tail, 0) >> 32, r as u64);
        store(p[0] + 4, ((r + len + 8) % DATA) as u32);
        Some((all[..head].to_vec(), all[head..].to_vec()))
    }

    fn write(&self, ch: u32, kind: u16, id: u64, extra: &[u8], data: &[u8]) {
        let p = &self.chans[&ch].pages[PAGES..];
        let w = load(p[0]) as usize;
        let len = (16 + extra.len() + data.len()).next_multiple_of(8);
        let mut v = Vec::new();
        for x in [kind, (16 + extra.len()) as u16 / 8, len as u16 / 8, 0] {
            v.extend(x.to_le_bytes());
        }
        v.extend(id.to_le_bytes());
        v.extend(extra);
        v.extend(data);
        v.resize(len, 0);
        v.extend(((w as u64) << 32).to_le_bytes());
        for (i, b) in v.iter().enumerate() {
            let at = (w + i) % DATA;
            bytes(p[1 + at / 4096] + (at % 4096) as u64, 1)[0] = *b;
        }
        store(p[0], ((w + v.len()) % DATA) as u32);
    }

    fn run(&mut self) {
        self.turns += 1;
        while let Some((h, d)) = self.read(1) {
            self.scsi(&h, &d);
        }
        while let Some((h, d)) = self.read(2) {
            self.net(&h, &d);
        }
        while let Some((h, d)) = self.read(3) {
            assert!(u32a(&d, 0) == 1 && u32a(&d, 4) == 1 << 16);
            self.write(3, 6, u64a(&h, 8), &[], &words(&[2, 1]));
        }
        while let Some((_, d)) = self.read(4) {
            assert!(u32a(&d, 0) == 1);
            if u32a(&d, 8) == 0 {
                self.write(4, 6, 0, &[], &words(&[1, 13, 1, 5, 2 << 16, 1]));
                // Un puntatore assoluto con cinque tasti e rotella, come quello vero.
                let r: &[u8] = &[0x05, 1, 0x09, 2, 0xA1, 1, 0x09, 1, 0xA1, 0, 0x05, 9, 0x19, 1, 0x29, 5, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 5, 0x81, 2, 0x75, 3, 0x95, 1, 0x81, 3, 0x05, 1, 0x09, 0x30, 0x09, 0x31, 0x15, 0, 0x26, 0xFF, 0x7F, 0x75, 16, 0x95, 2, 0x81, 2, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7F, 0x75, 8, 0x95, 1, 0x81, 6, 0xC0, 0xC0];
                let mut b = words(&[1, 0, 2, (32 + 9 + r.len()) as u32, 32]);
                b.resize(16 + 32, 0);
                b.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, r.len() as u8, 0]);
                b.extend(r);
                self.write(4, 6, 0, &[], &b);
            }
        }
        if self.turns % 4000 == 0 && self.chans.contains_key(&4) {
            let k = self.turns / 4000;
            if k < 40 {
                let mut m = words(&[1, 14, 4, 6]);
                let (x, y) = ((k * 800) as u16, (k * 700) as u16);
                m.extend([0, x as u8, (x >> 8) as u8, y as u8, (y >> 8) as u8, 0]);
                self.write(4, 6, 0, &[], &m);
            }
            if k == 40 {
                // Il tasto Windows, premuto e lasciato: apre il menu.
                self.write(3, 6, 0, &[], &words(&[3, 0x5B, 4]));
                self.write(3, 6, 0, &[], &words(&[3, 0x5B, 6]));
            }
        }
        if let Some(n) = &mut self.nic {
            while let Some(p) = n.recv() {
                if !p.is_empty() {
                    self.frames.push_back(p);
                }
            }
        }
        while !self.rx.is_empty() && !self.frames.is_empty() {
            let Some(i) = self.busy.iter().position(|b| !b) else { break };
            let p = self.frames.pop_front().unwrap();
            let mut m = words(&[1, p.len() as u32 + 44, 36, p.len() as u32, 0, 0, 0, 0, 0, 0, 0]);
            m.extend(p);
            self.give(i, &m);
        }
    }

    /// Lascia un messaggio RNDIS nella memoria di ricezione.
    fn give(&mut self, i: usize, m: &[u8]) {
        self.busy[i] = true;
        bytes(self.rx[i], m.len()).copy_from_slice(m);
        let mut x = words(&[0xCAFE, 1, m.len() as u32, (i * CHUNK) as u32]);
        x.resize(16, 0);
        self.write(2, 7, i as u64, &x, &[]);
    }

    fn net(&mut self, h: &[u8], d: &[u8]) {
        let id = u64a(h, 8);
        let done = |s: &State, w: &[u32]| {
            let mut m = words(w);
            m.resize(40, 0);
            s.write(2, 11, id, &[], &m);
        };
        match (u16a(h, 0), u32a(d, 0)) {
            (11, 108) => self.busy[id as usize] = false,
            (_, 1) => done(self, &[2, u32a(d, 4), 0, (u32a(d, 4) <= 0x4_0000) as u32]),
            (_, 125 | 100) => {}
            (_, 101) => {
                self.rx = self.shared[&u32a(d, 4)].1.clone();
                done(self, &[102, 1, 1, 0, CHUNK as u32, 256, 256 * CHUNK as u32]);
            }
            (9, 107) => {
                let (len, off, pages) = (u32a(h, 24) as usize, u32a(h, 28) as usize, &h[32..]);
                let m: Vec<u8> = (off..off + len).map(|i| bytes(u64a(pages, i / 4096 * 8) * 4096 + (i % 4096) as u64, 1)[0]).collect();
                assert_eq!(u32a(&m, 4) as usize, len);
                done(self, &[108, 1]);
                let mac = self.nic.as_ref().map_or([2, 0, 0, 0, 0, 1], |n| n.mac);
                let reply = match u32a(&m, 0) {
                    1 => {
                        assert_eq!(u32a(d, 4), 0);
                        let p = &m[8 + u32a(&m, 8) as usize..];
                        assert_eq!(p.len(), u32a(&m, 12) as usize);
                        if let Some(n) = &mut self.nic {
                            n.send(p.len(), |b| b.copy_from_slice(p));
                        }
                        return;
                    }
                    2 => words(&[1 << 31 | 2, 52, u32a(&m, 8), 0, 1, 0, 1, 0, 1, 0x4000, 0, 0, 0]),
                    4 => {
                        let mut r = words(&[1 << 31 | 4, 30, u32a(&m, 8), 0, 6, 16]);
                        r.extend(mac);
                        r
                    }
                    _ => words(&[1 << 31 | 5, 16, u32a(&m, 8), 0]),
                };
                let i = self.busy.iter().position(|b| !b).unwrap();
                self.give(i, &reply);
            }
            _ => {}
        }
    }

    fn scsi(&mut self, h: &[u8], d: &[u8]) {
        assert_eq!(d.len(), 64);
        let id = u64a(h, 8);
        let mut a = d.to_vec();
        a[..4].copy_from_slice(&1u32.to_le_bytes());
        a[8..12].fill(0);
        if u32a(d, 0) == 9 && u16a(d, 12) != 0x0600 {
            a[8] = 1;
        }
        if u32a(d, 0) == 3 {
            let r = &d[12..];
            let cdb = &r[16..32];
            let len = u32a(r, 12) as usize;
            let mut data = alloc::vec![0u8; len];
            let mut each = |f: &mut dyn FnMut(&mut [u8], usize)| {
                if u16a(h, 0) == 9 {
                    assert!(u32a(h, 20) == 1 && u32a(h, 24) as usize == len);
                    let (mut at, mut off) = (0, u32a(h, 28) as usize);
                    for p in h[32..].chunks_exact(8) {
                        let n = (4096 - off).min(len - at);
                        f(bytes(u64a(p, 0) * 4096 + off as u64, n), at);
                        (at, off) = (at + n, 0);
                    }
                    assert_eq!(at, len);
                }
            };
            let (mut srb, mut st) = (1, 0);
            match self.drives.get(r[7] as usize) {
                None => srb = 0x20,
                Some(k) => {
                    let cd = k.kind == Kind::Atapi;
                    let lba = u32::from_be_bytes(cdb[2..6].try_into().unwrap()) as u64;
                    let mut put = |b: &[u8]| data[..b.len().min(len)].copy_from_slice(&b[..b.len().min(len)]);
                    match cdb[0] {
                        0x12 => {
                            let mut q = [b' '; 36];
                            q[..8].copy_from_slice(&[if cd { 5 } else { 0 }, 0, 5, 2, 31, 0, 0, 0]);
                            q[8..32].copy_from_slice(b"Msft    Virtual Disk    ");
                            put(&q);
                        }
                        0x25 => {
                            put(&(k.sectors as u32 - 1).to_be_bytes());
                            data[4..8].copy_from_slice(&512u32.to_be_bytes());
                        }
                        0x28 => {
                            if (if cd { ide::read_cd(k, lba as u32, &mut data) } else { ide::read(k, lba, &mut data) }).is_err() {
                                (srb, st) = (4, 2);
                            }
                        }
                        0x2A => {
                            each(&mut |p, at| data[at..at + p.len()].copy_from_slice(p));
                            if ide::write(k, lba, &data).is_err() {
                                (srb, st) = (4, 2);
                            }
                        }
                        0 | 3 | 0x35 | 0x1B | 0x1E => {}
                        _ => (srb, st) = (4, 2),
                    }
                }
            }
            if r[10] == 1 {
                each(&mut |p, at| p.copy_from_slice(&data[at..at + p.len()]));
            }
            (a[14], a[15]) = (srb, st);
        }
        self.write(1, 11, id, &[], &a);
    }
}
