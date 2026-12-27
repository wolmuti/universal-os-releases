//! EHCI: USB 2 dei computer fino al 2012 circa. I dispositivi lenti attaccati direttamente passano
//! al controller compagno; quelli dietro un hub veloce si raggiungono con le transazioni divise.

use super::{Endpoint, Fault, Host, Place, Speed, get, mem8, put, wait};
use crate::audio::low;
use crate::memory::free_order;
use crate::paging::map_mmio;
use crate::pci::{self, Device};
use crate::scsi::{rd, until, wr};
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};

pub struct Ehci {
    op: u64,
    ports: u8,
    /// Testa della lista dei canali di controllo e a blocchi.
    head: u64,
    /// Testa dei canali periodici.
    every: u64,
    devs: Vec<EDev>,
    pipes: Vec<EPipe>,
    flows: Vec<EFlow>,
    frames: u64,
}

/// I millisecondi di un canale a tempo: una descrizione ciascuno, che torna ogni TURNS.
const TURNS: usize = 128;

/// Un canale a tempo (webcam veloci).
struct EFlow {
    dev: usize,
    /// Le descrizioni, 128 byte l'una (i controller a 64 bit ne leggono 92).
    mem: u64,
    /// 32 KiB per millisecondo.
    bufs: Vec<u64>,
    addr: u32,
    ask: usize,
    /// Uno ogni quanti ottavi di millisecondo.
    every: usize,
    read: usize,
    live: bool,
}

impl EFlow {
    fn td(&self, i: usize) -> u64 {
        self.mem + (i * 128) as u64
    }
    fn buf(&self, i: usize) -> u64 {
        self.bufs[i / 2] + (i % 2 * 32768) as u64
    }
    /// Prepara un millisecondo.
    fn arm(&self, i: usize, e_size: u32) {
        let (t, b) = (self.td(i), self.buf(i));
        for k in 0..7 {
            let extra = match k {
                0 => self.addr,
                1 => 1 << 11 | e_size,
                2 => (self.ask as u32).div_ceil(e_size.max(1)).clamp(1, 3),
                _ => 0,
            };
            put(t, 9 + k, (b as u32 + k as u32 * 4096) | extra);
            put(t, 16 + k, 0);
        }
        fence(Ordering::SeqCst);
        for k in 0..8 {
            let at = k * self.ask;
            put(t, 1 + k, if k % self.every == 0 { ACTIVE << 24 | (self.ask as u32) << 16 | ((at >> 12) as u32) << 12 | (at & 0xFFF) as u32 } else { 0 });
        }
    }
}

struct EDev {
    addr: u32,
    speed: Speed,
    tt: u32,
    mem: u64,
    buf: u64,
    size: u16,
    live: bool,
}

struct EPipe {
    /// Una pagina: intestazione (0) e fino a quattro pezzi (0x80, 0xC0, ...).
    mem: u64,
    dev: usize,
    input: bool,
    periodic: bool,
    len: usize,
    count: usize,
    live: bool,
}

const ACTIVE: u32 = 1 << 7;
const HALTED: u32 = 1 << 6;
const PIECE: usize = 16384;
const QT: u64 = 0x80;

/// Un pezzo di trasferimento: `pid` 0 in uscita, 1 in arrivo, 2 richiesta.
fn qtd(at: u64, next: u32, pid: u32, toggle: u32, buf: u64, len: usize) {
    put(at, 0, next);
    put(at, 1, 1);
    for i in 0..5u64 {
        put(at, 3 + i as usize, if i == 0 { buf as u32 } else { (buf as u32 & !0xFFF) + i as u32 * 4096 });
        put(at, 8 + i as usize, 0);
    }
    put(at, 2, toggle << 31 | (len as u32) << 16 | 3 << 10 | pid << 8 | ACTIVE);
}

impl Ehci {
    pub fn new(d: &Device) -> Option<Ehci> {
        pci::enable_bus_master(d);
        let base = map_mmio(pci::bar_mem(d, 0)?, 0x1000)?;
        let cap = (rd(base + 8) >> 8) as u8;
        if cap >= 0x40 {
            // Il BIOS lascia il controller.
            pci::write32(d, cap, pci::read32(d, cap) | 1 << 24);
            until(500, || pci::read32(d, cap) & 1 << 16 == 0);
            pci::write32(d, cap + 4, 0);
        }
        let op = base + (rd(base) & 0xFF) as u64;
        wr(op, rd(op) & !1);
        until(50, || rd(op + 4) & 1 << 12 != 0);
        wr(op, 2);
        if !until(250, || rd(op) & 2 == 0) {
            return None;
        }
        let (head, every, frames) = (low(0)?, low(0)?, low(0)?);
        put(head, 0, head as u32 | 2);
        put(head, 1, 1 << 15 | 2 << 12);
        put(head, 2, 1 << 30);
        put(head, 4, 1);
        put(head, 5, 1);
        put(head, 6, HALTED);
        put(every, 0, 1);
        put(every, 1, 2 << 12);
        put(every, 2, 1 << 30 | 1);
        put(every, 4, 1);
        put(every, 5, 1);
        put(every, 6, HALTED);
        (0..1024).for_each(|i| put(frames, i, every as u32 | 2));
        wr(op + 0x10, 0);
        wr(op + 8, 0);
        wr(op + 0x14, frames as u32);
        wr(op + 0x18, head as u32);
        wr(op, 1 | 1 << 4 | 1 << 5 | 1 << 16);
        if !until(100, || rd(op + 4) & 1 << 12 == 0) {
            return None;
        }
        wr(op + 0x40, 1);
        wait(10);
        let ports = (rd(base + 4) & 15) as u8;
        if rd(base + 4) & 1 << 4 != 0 {
            for p in 1..=ports {
                let r = op + 0x40 + p as u64 * 4;
                wr(r, rd(r) & !0x2A | 1 << 12);
            }
        }
        Some(Ehci { op, ports, head, every, devs: Vec::new(), pipes: Vec::new(), flows: Vec::new(), frames })
    }

    fn port(&self, p: u8) -> u64 {
        self.op + 0x40 + p as u64 * 4
    }

    /// Rifa' le due liste e aspetta che il controller dimentichi i canali tolti.
    fn relink(&self) {
        let mut last = self.head;
        for m in self.devs.iter().filter(|d| d.live).map(|d| d.mem).chain(self.pipes.iter().filter(|p| p.live && !p.periodic).map(|p| p.mem)) {
            put(m, 0, self.head as u32 | 2);
            fence(Ordering::SeqCst);
            put(last, 0, m as u32 | 2);
            last = m;
        }
        put(last, 0, self.head as u32 | 2);
        let mut last = self.every;
        for m in self.pipes.iter().filter(|p| p.live && p.periodic).map(|p| p.mem) {
            put(last, 0, m as u32 | 2);
            last = m;
        }
        put(last, 0, 1);
        fence(Ordering::SeqCst);
        wr(self.op + 4, 1 << 5);
        wr(self.op, rd(self.op) | 1 << 6);
        until(20, || rd(self.op + 4) & 1 << 5 != 0);
        wr(self.op + 4, 1 << 5); // finche' resta acceso, alcuni controller tengono ferma la lista
        wait(2);
    }

    /// Le parole che descrivono un canale.
    fn shape(&self, d: &EDev, ep: u32, size: u16, control: bool) -> (u32, u32) {
        let eps = match d.speed {
            Speed::Full => 0,
            Speed::Low => 1,
            _ => 2,
        };
        let slow = eps != 2;
        (d.addr | ep << 8 | eps << 12 | (control as u32) << 14 | (size as u32) << 16 | ((slow && control) as u32) << 27, 1 << 30 | d.tt)
    }

    fn head_of(&self, dev: usize) {
        let d = &self.devs[dev];
        let (a, b) = self.shape(d, 0, d.size, true);
        put(d.mem, 1, a);
        put(d.mem, 2, b);
    }
}

impl Host for Ehci {
    fn ports(&self) -> u8 {
        self.ports
    }

    fn status(&mut self, port: u8) -> (bool, bool) {
        let p = self.port(port);
        let v = rd(p);
        if v & 2 != 0 {
            wr(p, v & !0x2A | 2);
        }
        (v & 1 != 0 && v & 1 << 13 == 0, v & 2 != 0)
    }

    fn unplugged(&self, port: u8) -> bool {
        rd(self.port(port)) & 3 != 1
    }

    fn reset(&mut self, port: u8) -> Option<Speed> {
        let p = self.port(port);
        // Un dispositivo lento si riconosce subito dalle due linee: va al compagno.
        if rd(p) >> 10 & 3 != 1 {
            wr(p, rd(p) & !0x2E | 1 << 8);
            wait(55);
            wr(p, rd(p) & !0x12A);
            until(20, || rd(p) & 1 << 8 == 0);
            wait(12);
            if rd(p) & 5 == 5 {
                return Some(Speed::High);
            }
        }
        wr(p, rd(p) & !0x2A | 1 << 13);
        None
    }

    fn attach(&mut self, at: &Place) -> Option<usize> {
        let tt = at.tt.map_or(0, |(hub, port)| (port as u32) << 23 | self.devs[hub].addr << 16);
        let d = EDev { addr: 0, speed: at.speed, tt, mem: low(0)?, buf: low(0)?, size: if at.speed == Speed::High { 64 } else { 8 }, live: true };
        put(d.mem, 4, 1);
        put(d.mem, 5, 1);
        let dev = match self.devs.iter().position(|d| !d.live) {
            Some(i) => {
                self.devs[i] = d;
                i
            }
            None => {
                self.devs.push(d);
                self.devs.len() - 1
            }
        };
        self.head_of(dev);
        self.relink();
        if self.control(dev, [0, 5, dev as u8 + 1, 0, 0, 0, 0, 0], &mut []).is_none() {
            self.detach(dev);
            return None;
        }
        wait(5);
        self.devs[dev].addr = dev as u32 + 1;
        self.head_of(dev);
        self.relink();
        Some(dev)
    }

    fn detach(&mut self, dev: usize) {
        for i in 0..self.flows.len() {
            if self.flows[i].live && self.flows[i].dev == dev {
                self.shut(i);
            }
        }
        let mine: Vec<usize> = (0..self.pipes.len()).filter(|i| self.pipes[*i].live && self.pipes[*i].dev == dev).collect();
        mine.iter().for_each(|i| self.pipes[*i].live = false);
        self.devs[dev].live = false;
        self.relink();
        mine.iter().for_each(|i| free_order(self.pipes[*i].mem, 0));
        free_order(self.devs[dev].mem, 0);
        free_order(self.devs[dev].buf, 0);
    }

    fn control(&mut self, dev: usize, req: [u8; 8], data: &mut [u8]) -> Option<usize> {
        let d = &self.devs[dev];
        let (m, input, len) = (d.mem, req[0] & 0x80 != 0, data.len().min(4096));
        unsafe { core::ptr::copy_nonoverlapping(req.as_ptr(), mem8(m, 0x400), 8) };
        if !input {
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), mem8(d.buf, 0), len) };
        }
        let t = |i: u64| m + QT + i * 0x40;
        let last = if len > 0 { t(2) } else { t(1) };
        qtd(last, 1, if input && len > 0 { 0 } else { 1 }, 1, 0, 0);
        if len > 0 {
            qtd(t(1), last as u32, input as u32, 1, d.buf, len);
            put(t(1), 1, last as u32); // anche se arriva meno del previsto
        }
        qtd(t(0), if len > 0 { t(1) } else { last } as u32, 2, 0, m + 0x400, 8);
        put(m, 5, 1);
        put(m, 6, 0);
        fence(Ordering::SeqCst);
        put(m, 4, t(0) as u32);
        let failed = || (0..3).any(|i| get(t(i), 2) & HALTED != 0 && (len > 0 || i < 2));
        let ok = until(800, || get(last, 2) & ACTIVE == 0 || failed());
        let bad = !ok || failed();
        if bad {
            // La coda si stacca e si riattacca pulita.
            put(m, 4, 1);
            put(m, 6, HALTED);
            self.relink();
            return None;
        }
        put(m, 4, 1);
        if len == 0 {
            return Some(0);
        }
        let got = len - (get(t(1), 2) >> 16 & 0x7FFF) as usize;
        if input {
            unsafe { core::ptr::copy_nonoverlapping(mem8(d.buf, 0), data.as_mut_ptr(), got) };
        }
        Some(got)
    }

    fn packet(&mut self, dev: usize, size: u16) -> bool {
        if self.devs[dev].size != size {
            self.devs[dev].size = size;
            self.head_of(dev);
            self.relink();
        }
        matches!(size, 8 | 16 | 32 | 64)
    }

    fn open(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        let mem = low(0)?;
        let d = &self.devs[dev];
        let (a, mut b) = self.shape(d, e.addr as u32 & 15, e.size.clamp(1, 1024), false);
        let periodic = e.kind == 3;
        if periodic {
            // Un ottavo di millisecondo per canale; quelli divisi hanno anche i momenti della risposta.
            let turn = self.pipes.iter().filter(|p| p.live && p.periodic).count() as u32 % 4;
            b |= 1 << turn | if d.speed == Speed::High { 0 } else { 0x1C << turn << 8 & 0xFF00 };
        }
        put(mem, 1, a);
        put(mem, 2, b);
        put(mem, 4, 1);
        put(mem, 5, 1);
        self.pipes.push(EPipe { mem, dev, input: e.addr & 0x80 != 0, periodic, len: 0, count: 0, live: true });
        self.relink();
        Some(self.pipes.len() - 1)
    }

    fn most(&self) -> usize {
        4 * PIECE
    }

    fn start(&mut self, pipe: usize, phys: u64, len: usize) {
        let p = &mut self.pipes[pipe];
        if !p.live {
            return;
        }
        let n = len.div_ceil(PIECE).clamp(1, 4);
        for i in (0..n).rev() {
            let k = (len - i * PIECE).min(PIECE);
            let next = if i + 1 < n { (p.mem + QT + (i as u64 + 1) * 0x40) as u32 } else { 1 };
            qtd(p.mem + QT + i as u64 * 0x40, next, p.input as u32, 0, phys + (i * PIECE) as u64, k);
        }
        (p.len, p.count) = (len, n);
        put(p.mem, 5, 1);
        put(p.mem, 6, get(p.mem, 6) & 1 << 31);
        fence(Ordering::SeqCst);
        put(p.mem, 4, (p.mem + QT) as u32);
    }

    fn done(&mut self, pipe: usize) -> Option<Result<usize, Fault>> {
        let p = &mut self.pipes[pipe];
        let mut n = 0;
        for i in 0..p.count {
            let t = get(p.mem + QT + i as u64 * 0x40, 2);
            if t & ACTIVE != 0 {
                return None;
            }
            if t & HALTED != 0 {
                p.count = 0;
                return Some(Err(if t & 0x38 == 0 && t >> 10 & 3 != 0 { Fault::Stall } else { Fault::Broken }));
            }
            let left = (t >> 16 & 0x7FFF) as usize;
            n += (p.len - i * PIECE).min(PIECE) - left;
            if left > 0 && i + 1 < p.count {
                // Arrivato meno del previsto: i pezzi dopo non partono.
                put(p.mem, 4, 1);
                let keep = get(p.mem, 6) & 1 << 31;
                p.count = 0;
                put(p.mem, 6, keep | HALTED);
                self.relink();
                return Some(Ok(n));
            }
        }
        if p.count == 0 {
            return None;
        }
        p.count = 0;
        Some(Ok(n))
    }

    fn cancel(&mut self, pipe: usize) {
        let m = self.pipes[pipe].mem;
        self.pipes[pipe].count = 0;
        put(m, 4, 1);
        put(m, 6, get(m, 6) & 1 << 31 | HALTED);
        self.relink();
    }

    fn unhalt(&mut self, pipe: usize) {
        let m = self.pipes[pipe].mem;
        put(m, 4, 1);
        put(m, 6, HALTED); // il primo pacchetto riparte da zero
    }

    fn flow(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        let d = &self.devs[dev];
        let ask = e.turn();
        // Un canale per volta, e solo per i dispositivi veloci: la lista dei tempi e' tutta sua.
        if d.speed != Speed::High || e.addr & 0x80 == 0 || ask == 0 || ask > 3072 || self.flows.iter().any(|f| f.live) {
            return None;
        }
        let mem = low(2)?;
        let mut bufs = Vec::new();
        for _ in 0..TURNS / 2 {
            match low(4) {
                Some(b) => bufs.push(b),
                None => {
                    bufs.into_iter().for_each(|b| free_order(b, 4));
                    free_order(mem, 2);
                    return None;
                }
            }
        }
        let every = 1usize << (e.interval.clamp(1, 4) - 1);
        let f = EFlow { dev, mem, bufs, addr: d.addr | (e.addr as u32 & 15) << 8, ask, every, read: 0, live: true };
        let now = (rd(self.op + 12) >> 3) as usize;
        (0..TURNS).for_each(|i| f.arm(i, e.size as u32));
        for i in 0..TURNS {
            put(f.td(i), 0, self.every as u32 | 2);
        }
        fence(Ordering::SeqCst);
        (0..1024).for_each(|i| put(self.frames, i, f.td(i % TURNS) as u32));
        let f = EFlow { read: (now + 2) % TURNS, ..f };
        self.flows.push(f);
        Some(self.flows.len() - 1)
    }

    fn pour(&mut self, pipe: usize, sink: &mut dyn FnMut(&[u8])) {
        let now = (rd(self.op + 12) >> 3) as usize % TURNS;
        let Some(f) = self.flows.get_mut(pipe).filter(|f| f.live) else { return };
        // Il millisecondo in corso e quello appena finito si lasciano al controller.
        while (now + TURNS - f.read) % TURNS > 1 {
            let (t, b) = (f.td(f.read), f.buf(f.read));
            for k in (0..8).step_by(f.every) {
                let v = get(t, 1 + k);
                let n = (v >> 16 & 0xFFF) as usize;
                if v >> 28 == 0 && n > 0 && n <= f.ask {
                    sink(unsafe { core::slice::from_raw_parts(mem8(b, k * f.ask), n) });
                }
            }
            let size = get(t, 10) & 0x7FF;
            f.arm(f.read, size);
            f.read = (f.read + 1) % TURNS;
        }
    }

    fn shut(&mut self, pipe: usize) {
        let Some(f) = self.flows.get_mut(pipe).filter(|f| f.live) else { return };
        f.live = false;
        (0..1024).for_each(|i| put(self.frames, i, self.every as u32 | 2));
        fence(Ordering::SeqCst);
        // Il controller puo' avere ancora in mano due millisecondi.
        wait(3);
        let f = &mut self.flows[pipe];
        core::mem::take(&mut f.bufs).into_iter().for_each(|b| free_order(b, 4));
        free_order(f.mem, 2);
    }
}
