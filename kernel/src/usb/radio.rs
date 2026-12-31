//! Radio Bluetooth USB, date in mano ai driver di Linux dentro `osu-schede`.
//!
//! Il programma manda richieste e riceve esiti (i messaggi sono descritti in
//! `tools/linux/schede/osu_hcd.c`); qui diventano trasferimenti veri. Un dispositivo e' gia' stato
//! riconosciuto e configurato da noi: le richieste che lo rifarebbero si danno per fatte.

use super::{Endpoint, Fault, Handle, Speed};
use crate::audio::low;
use crate::paging::phys_to_virt;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use spin::Mutex;

const MOST: usize = 4096;

pub struct Radio {
    pub dev: Handle,
    pub eps: Vec<Endpoint>,
    pub speed: Speed,
    /// Numero della configurazione in uso.
    pub conf: u8,
}

struct Work {
    tag: u32,
    /// In partenza: i dati; in arrivo: quanti se ne vogliono.
    data: Vec<u8>,
    want: usize,
}

struct Pipe {
    end: Endpoint,
    id: usize,
    page: u64,
    queue: VecDeque<Work>,
    running: Option<u32>,
    /// Dati arrivati, con l'ora, che aspettano gli eventi.
    kept: Option<(u64, Result<usize, Fault>)>,
}

struct Slot {
    r: Radio,
    pipes: Vec<Pipe>,
    /// Variante di ogni interfaccia, come la vuole il driver.
    alts: Vec<(u8, u8)>,
    /// Da quando il canale degli eventi e' in ascolto e tace; 0: non e' in ascolto.
    quiet: u64,
}

/// Le porte che vede il programma.
static SLOTS: Mutex<[Option<Slot>; 8]> = Mutex::new([const { None }; 8]);

fn locked<T>(f: impl FnOnce(&mut [Option<Slot>; 8]) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut SLOTS.lock()))
}

pub fn present() -> bool {
    locked(|s| s.iter().any(|s| s.is_some()))
}
pub fn ours(h: Handle) -> bool {
    locked(|s| s.iter().flatten().any(|s| s.r.dev == h))
}

/// I canali utili: niente quelli a tempo, che servono solo alle telefonate.
pub(super) fn know(dev: Handle, d: &[u8; 18], conf: u8, faces: &[super::Face], speed: Speed) -> Option<Radio> {
    let is = |c: u8, s: u8, p: u8| matches!((c, s, p), (0xE0, 1, 1) | (0xFF, 1, 1));
    let f = faces.iter().find(|f| f.alt == 0 && is(f.class, f.sub, f.proto)).or_else(|| faces.first().filter(|_| (d[4], d[5], d[6]) == (0xE0, 1, 1)))?;
    let eps: Vec<Endpoint> = f.eps.iter().filter(|e| e.kind != 1).copied().collect();
    (eps.len() >= 3).then_some(Radio { dev, eps, speed, conf })
}

pub fn add(r: Radio) {
    let speed = r.speed;
    let n = locked(|s| {
        let n = s.iter().position(|s| s.is_none())?;
        s[n] = Some(Slot { r, pipes: Vec::new(), alts: Vec::new(), quiet: 0 });
        Some(n)
    });
    if let Some(n) = n {
        plug(n, speed);
    }
}
fn plug(n: usize, s: Speed) {
    crate::schede::usb_send(alloc::vec![b'A', n as u8, match s { Speed::Low => 0, Speed::Full => 1, _ => 2 }, 0]);
}

pub fn gone(h: Handle) {
    let n = locked(|s| {
        let n = s.iter().position(|s| s.as_ref().is_some_and(|s| s.r.dev == h))?;
        s[n].take().map(|s| free(s.pipes));
        Some(n)
    });
    if let Some(n) = n {
        crate::schede::usb_send(alloc::vec![b'D', n as u8, 0, 0]);
    }
}
fn free(p: Vec<Pipe>) {
    p.iter().for_each(|p| crate::memory::free_order(p.page, 0));
}

/// Per il programma le radio si staccano e si riattaccano: capita che una non risponda al primo colpo,
/// per esempio se il computer era occupato ad avviarsi.
pub fn again() {
    let l: Vec<(usize, Speed)> = locked(|s| s.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s.r.speed))).collect());
    down();
    for (n, s) in l {
        crate::schede::usb_send(alloc::vec![b'D', n as u8, 0, 0]);
        plug(n, s);
    }
}

/// Il programma si e' chiuso: cio' che aspettava non interessa piu'.
pub fn down() {
    locked(|s| {
        for s in s.iter_mut().flatten() {
            for p in &mut s.pipes {
                p.queue.clear();
                p.kept = None;
                if p.running.take().is_some() {
                    s.r.dev.cancel(p.id);
                }
            }
            s.alts.clear();
        }
    });
}

fn reply(n: u8, status: u8, tag: u32, d: &[u8]) {
    let mut v = Vec::with_capacity(8 + d.len());
    v.extend_from_slice(&[b'R', n, status, 0]);
    v.extend_from_slice(&tag.to_le_bytes());
    v.extend_from_slice(d);
    crate::schede::usb_send(v);
}

/// Una richiesta del programma. Dal ciclo principale.
pub fn message(m: &[u8]) {
    let Some(&[kind, n, ep, _]) = m.first_chunk::<4>() else { return };
    if kind == b'P' {
        let l: Vec<(usize, Speed)> = locked(|s| s.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s.r.speed))).collect());
        l.into_iter().for_each(|(i, s)| plug(i, s));
        return;
    }
    let Some(tag) = m.get(4..8).map(|t| u32::from_le_bytes([t[0], t[1], t[2], t[3]])) else { return };
    let d = &m[8..];
    let r = locked(|s| {
        let Some(s) = s.get_mut(n as usize).and_then(|s| s.as_mut()) else { return Some((2, Vec::new())) };
        match kind {
            b'C' => {
                let Some(q) = d.first_chunk::<8>() else { return Some((2, Vec::new())) };
                Some(control(s, *q, &d[8..]))
            }
            b'T' => {
                let Some(p) = pipe(s, ep) else { return Some((2, Vec::new())) };
                let input = ep & 0x80 != 0;
                let want = if input { d.first_chunk::<4>().map_or(0, |x| u32::from_le_bytes(*x) as usize).min(MOST) } else { 0 };
                p.queue.push_back(Work { tag, data: if input { Vec::new() } else { d[..d.len().min(MOST)].to_vec() }, want });
                None
            }
            b'X' => {
                for p in &mut s.pipes {
                    p.queue.retain(|w| w.tag != tag);
                    if p.running == Some(tag) {
                        s.r.dev.cancel(p.id);
                        p.running = None;
                        p.kept = None;
                    }
                }
                None
            }
            _ => None,
        }
    });
    if let Some((st, d)) = r {
        reply(n, st, tag, &d);
    }
}

fn control(s: &mut Slot, q: [u8; 8], out: &[u8]) -> (u8, Vec<u8>) {
    let len = u16::from_le_bytes([q[6], q[7]]) as usize;
    match (q[0], q[1]) {
        // Gia' configurato: rifarlo confonderebbe i canali aperti.
        (0, 9) if q[2] == s.r.conf => return (0, Vec::new()),
        (1, 11) => {
            let now = s.alts.iter().find(|a| a.0 == q[4]).map_or(0, |a| a.1);
            if now == q[2] {
                return (0, Vec::new());
            }
            s.alts.retain(|a| a.0 != q[4]);
            s.alts.push((q[4], q[2]));
        }
        (2, 1) if q[2] == 0 => {
            if let Some(p) = s.pipes.iter().find(|p| p.end.addr == q[4]) {
                s.r.dev.unhalt(p.id, q[4]);
                return (0, Vec::new());
            }
        }
        _ => {}
    }
    let mut b = alloc::vec![0u8; len.min(MOST)];
    if q[0] & 0x80 == 0 {
        let k = out.len().min(b.len());
        b[..k].copy_from_slice(&out[..k]);
    }
    match s.r.dev.control(q, &mut b) {
        Some(n) if q[0] & 0x80 != 0 => {
            b.truncate(n);
            (0, b)
        }
        Some(_) => (0, Vec::new()),
        None => (if s.r.dev.here() { 1 } else { 2 }, Vec::new()),
    }
}

fn pipe(s: &mut Slot, addr: u8) -> Option<&mut Pipe> {
    if let Some(i) = s.pipes.iter().position(|p| p.end.addr == addr) {
        return Some(&mut s.pipes[i]);
    }
    let end = *s.r.eps.iter().find(|e| e.addr == addr)?;
    let page = low(0)?;
    let Some(id) = s.r.dev.open(&end) else {
        crate::memory::free_order(page, 0);
        return None;
    };
    s.pipes.push(Pipe { end, id, page, queue: VecDeque::new(), running: None, kept: None });
    s.pipes.last_mut()
}

/// Ci sono dati in partenza.
pub fn lively() -> bool {
    locked(|s| s.iter().flatten().flat_map(|s| &s.pipes).any(|p| p.end.addr & 0x80 == 0 && (p.running.is_some() || !p.queue.is_empty())))
}

/// Dal ciclo principale: raccoglie gli esiti e fa partire cio' che aspetta.
pub fn tick() {
    let mut out = Vec::new();
    let now = crate::interrupts::uptime_ms();
    locked(|all| {
        for (n, s) in all.iter_mut().enumerate() {
            let Some(s) = s else { continue };
            // Eventi e dati viaggiano su canali diversi, ma l'ordine conta: "da adesso si cifra" deve
            // arrivare prima dei dati cifrati. I dati aspettano che gli eventi tacciano, non troppo.
            s.pipes.sort_by_key(|p| p.end.kind != 3);
            for p in &mut s.pipes {
                let input = p.end.addr & 0x80 != 0;
                let event = p.end.kind == 3;
                for _ in 0..8 {
                    if let Some(tag) = p.running {
                        let Some((at, r)) = p.kept.take().or_else(|| s.r.dev.done(p.id).map(|r| (now, r))) else { break };
                        if event {
                            s.quiet = 0;
                        } else if input && now < at + 60 && (now < at + 3 || s.quiet == 0 || now < s.quiet + 3) {
                            p.kept = Some((at, r));
                            break;
                        }
                        p.running = None;
                        out.push((n as u8, tag, match r {
                            Ok(k) if input => Ok(unsafe { core::slice::from_raw_parts(phys_to_virt(p.page), k.min(MOST)) }.to_vec()),
                            Ok(_) => Ok(Vec::new()),
                            Err(Fault::Stall) => Err(1),
                            Err(Fault::Broken) => Err(2),
                        }));
                    }
                    let Some(w) = p.queue.pop_front() else { break };
                    let len = if input {
                        // Pacchetti interi: chi manda di piu' non deve rompere il canale.
                        w.want.next_multiple_of((p.end.size as usize).max(1)).min(MOST)
                    } else {
                        unsafe { core::slice::from_raw_parts_mut(phys_to_virt(p.page), w.data.len()) }.copy_from_slice(&w.data);
                        w.data.len()
                    };
                    s.r.dev.start(p.id, p.page, len);
                    p.running = Some(w.tag);
                    if event {
                        s.quiet = now;
                    }
                }
            }
        }
    });
    for (n, tag, r) in out {
        match r {
            Ok(d) => reply(n, 0, tag, &d),
            Err(e) => reply(n, e, tag, &[]),
        }
    }
}
