//! xHCI: tutte le velocita', dai computer del 2010 in poi e nelle macchine virtuali recenti.

use super::{Endpoint, Fault, Host, Place, Speed, get, mem8, put, wait};
use crate::audio::low;
use crate::memory::free_order;
use crate::paging::map_mmio;
use crate::pci::{self, Device};
use crate::scsi::{rd, until, wr};
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};

/// Anello di comandi o trasferimenti: 255 posti e il rimando all'inizio.
struct Ring {
    mem: u64,
    at: usize,
    cycle: u32,
}

impl Ring {
    fn new() -> Option<Ring> {
        Some(Ring { mem: low(0)?, at: 0, cycle: 1 })
    }
    fn push(&mut self, t: [u32; 4]) {
        // Nel rimando il segno di catena segue il pezzo precedente, se la richiesta continua.
        let chain = t[3] & 1 << 4;
        self.write(t);
        if self.at == 255 {
            self.write([self.mem as u32, (self.mem >> 32) as u32, 0, 6 << 10 | 2 | chain]);
            self.at = 0;
            self.cycle ^= 1;
        }
    }
    fn write(&mut self, t: [u32; 4]) {
        (0..3).for_each(|i| put(self.mem, self.at * 4 + i, t[i]));
        fence(Ordering::SeqCst);
        put(self.mem, self.at * 4 + 3, t[3] & !1 | self.cycle);
        self.at += 1;
    }
    /// Il punto da cui riprendere, con il suo ciclo.
    fn here(&self) -> u32 {
        (self.mem + self.at as u64 * 16) as u32 | self.cycle
    }
}

/// Posti dell'anello degli eventi: una webcam ne riempie ottomila al secondo.
const EVENTS: usize = 4096;
/// Posti di un canale a tempo, senza il rimando.
const SLOTS: usize = 960;

/// Un canale a tempo: ogni posto ha il suo pezzo di memoria.
struct Flow {
    dev: usize,
    slot: u8,
    dci: u8,
    ring: u64,
    /// Posti usati, byte per posto e byte chiesti.
    n: usize,
    step: usize,
    ask: usize,
    /// Pezzi da 64 KiB.
    bufs: Vec<u64>,
    got: Vec<u16>,
    /// Letti e arrivati fin qui (numeri che crescono sempre).
    read: usize,
    seen: usize,
    /// Il prossimo da ridare al controller.
    next: usize,
    word: u32,
    live: bool,
    /// Verso il dispositivo (casse e cuffie): i posti si riempiono con `feed`.
    out: bool,
}

impl Flow {
    fn place(&self, i: usize) -> u64 {
        let k = i % self.n * self.step;
        self.bufs[k >> 16] + (k & 0xFFFF) as u64
    }
    fn give(&mut self) {
        self.give_len(self.ask);
    }
    fn give_len(&mut self, len: usize) {
        let (i, at) = (self.next % self.n, self.place(self.next));
        // Il segno cambia a ogni giro dell'anello.
        let cycle = (self.next / self.n) as u32 & 1 ^ 1;
        let w = |k: usize, v: u32| put(self.ring, i * 4 + k, v);
        w(0, at as u32);
        w(1, 0);
        w(2, len as u32);
        fence(Ordering::SeqCst);
        w(3, self.word | cycle);
        if i == self.n - 1 {
            put(self.ring, self.n * 4, self.ring as u32);
            put(self.ring, self.n * 4 + 1, 0);
            put(self.ring, self.n * 4 + 2, 0);
            fence(Ordering::SeqCst);
            put(self.ring, self.n * 4 + 3, 6 << 10 | 2 | cycle);
        }
        self.next += 1;
    }
}

pub struct Xhci {
    op: u64,
    run: u64,
    bells: u64,
    table: u64,
    ports: u8,
    /// Parole di un contesto: 8 o 16.
    ctx: usize,
    cmd: Ring,
    events: u64,
    at: usize,
    cycle: u32,
    devs: Vec<XDev>,
    pipes: Vec<XPipe>,
    flows: Vec<Flow>,
    /// Risposte ai trasferimenti non ancora lette: (posto, canale, codice, byte mancanti).
    done: Vec<(u8, u8, u8, usize)>,
}

struct XDev {
    slot: u8,
    speed: Speed,
    /// Le prime tre parole che descrivono il dispositivo.
    head: [u32; 3],
    /// Il canale piu' alto aperto finora.
    top: u32,
    input: u64,
    out: u64,
    ep0: Ring,
    buf: u64,
    live: bool,
}

struct XPipe {
    dev: usize,
    slot: u8,
    /// Numero del canale secondo l'xHCI.
    dci: u8,
    ring: Ring,
    len: usize,
    busy: bool,
    live: bool,
}

impl Xhci {
    pub fn new(d: &Device) -> Option<Xhci> {
        pci::enable_bus_master(d);
        if d.vendor == 0x8086 && matches!(d.device, 0x1E31 | 0x8C31 | 0x9C31 | 0x8CB1 | 0x9CB1) {
            // Serie 7, 8 e 9: le porte stanno in comune con l'EHCI, le prende tutte l'xHCI.
            pci::write32(d, 0xD8, pci::read32(d, 0xDC));
            pci::write32(d, 0xD0, pci::read32(d, 0xD4));
        }
        let base = map_mmio(pci::bar_mem(d, 0)?, 0x10000)?;
        let caps = rd(base + 0x10);
        if caps == u32::MAX {
            return None;
        }
        // Il BIOS lascia il controller.
        let mut x = (caps >> 16) as u64 * 4;
        for _ in 0..64 {
            if x == 0 || x >= 0xFFF0 {
                break;
            }
            let v = rd(base + x);
            if v & 0xFF == 1 {
                wr(base + x, v | 1 << 24);
                until(1000, || rd(base + x) & 1 << 16 == 0);
                wr(base + x + 4, rd(base + x + 4) & 0x1F_1FEE | 0xE000_0000);
                break;
            }
            let next = (v >> 8 & 0xFF) as u64 * 4;
            x = if next == 0 { 0 } else { x + next };
        }
        let op = base + (rd(base) & 0xFF) as u64;
        until(1000, || rd(op + 4) & 1 << 11 == 0);
        wr(op, rd(op) & !5);
        until(50, || rd(op + 4) & 1 != 0);
        wr(op, 2);
        wait(2);
        if !until(1000, || rd(op) & 2 == 0 && rd(op + 4) & 1 << 11 == 0) {
            return None;
        }
        let (slots, ports) = (rd(base + 4) & 0xFF, (rd(base + 4) >> 24) as u8);
        wr(op + 0x38, slots);
        let table = low(0)?;
        let p2 = rd(base + 8);
        let scratch = ((p2 >> 21 & 31) << 5 | p2 >> 27) as usize;
        if scratch > 0 {
            let list = low(1)?;
            for i in 0..scratch {
                put(list, i * 2, low(0)? as u32);
            }
            put(table, 0, list as u32);
        }
        let wr64 = |a: u64, v: u64| {
            wr(a, v as u32);
            wr(a + 4, (v >> 32) as u32);
        };
        wr64(op + 0x30, table);
        let cmd = Ring::new()?;
        wr64(op + 0x18, cmd.mem | 1);
        let (events, seg) = (low(4)?, low(0)?);
        put(seg, 0, events as u32);
        put(seg, 2, EVENTS as u32);
        let run = base + (rd(base + 0x18) & !31) as u64;
        wr(run + 0x28, 1);
        wr64(run + 0x38, events);
        wr64(run + 0x30, seg);
        wr(op, 1);
        if !until(100, || rd(op + 4) & 1 == 0) {
            return None;
        }
        for p in 0..ports as u64 {
            let r = op + 0x400 + p * 16;
            if rd(r) & 1 << 9 == 0 {
                wr(r, 1 << 9);
            }
        }
        let bells = base + (rd(base + 0x14) & !3) as u64;
        let ctx = if caps & 4 != 0 { 16 } else { 8 };
        Some(Xhci { op, run, bells, table, ports, ctx, cmd, events, at: 0, cycle: 1, devs: Vec::new(), pipes: Vec::new(), flows: Vec::new(), done: Vec::new() })
    }

    fn port(&self, p: u8) -> u64 {
        self.op + 0x400 + (p as u64 - 1) * 16
    }

    fn ep0(&self, d: &XDev, size: u32) {
        let e = self.ctx * 2;
        put(d.input, e, 0);
        put(d.input, e + 1, size << 16 | 4 << 3 | 3 << 1);
        put(d.input, e + 2, d.ep0.here());
        put(d.input, e + 3, 0);
        put(d.input, e + 4, 8);
    }

    /// Legge gli eventi arrivati. Restituisce l'esito di un comando, se c'era.
    fn events(&mut self) -> Option<(u8, u8)> {
        let mut r = None;
        let first = (self.at, self.cycle);
        while r.is_none() && get(self.events, self.at * 4 + 3) & 1 == self.cycle {
            fence(Ordering::SeqCst);
            let e: [u32; 4] = core::array::from_fn(|i| get(self.events, self.at * 4 + i));
            let (code, slot) = ((e[2] >> 24) as u8, (e[3] >> 24) as u8);
            let dci = (e[3] >> 16 & 31) as u8;
            match e[3] >> 10 & 63 {
                32 if self.flows.iter().any(|f| f.live && (f.slot, f.dci) == (slot, dci)) => {
                    let f = self.flows.iter_mut().find(|f| f.live && (f.slot, f.dci) == (slot, dci)).unwrap();
                    let i = (e[0] as u64).wrapping_sub(f.ring) as usize / 16;
                    // Anello vuoto e turni saltati non indicano un posto.
                    if i < f.n && !matches!(code, 14 | 15) {
                        f.got[i] = if matches!(code, 1 | 13) { f.ask.saturating_sub((e[2] & 0xFF_FFFF) as usize) as u16 } else { 0 };
                        f.seen = f.seen.max(f.read + (i + f.n - f.read % f.n) % f.n + 1);
                    }
                }
                32 if self.done.len() < 256 => self.done.push((slot, dci, code, (e[2] & 0xFF_FFFF) as usize)),
                33 => r = Some((code, slot)),
                _ => {}
            }
            self.at += 1;
            if self.at == EVENTS {
                self.at = 0;
                self.cycle ^= 1;
            }
        }
        if first != (self.at, self.cycle) {
            let p = self.events + self.at as u64 * 16;
            wr(self.run + 0x38, p as u32 | 8);
            wr(self.run + 0x3C, (p >> 32) as u32);
        }
        r
    }

    /// Un comando al controller; restituisce il posto assegnato.
    fn command(&mut self, t: [u32; 4]) -> Option<u8> {
        self.cmd.push(t);
        fence(Ordering::SeqCst);
        wr(self.bells, 0);
        let mut r = None;
        until(2000, || {
            r = self.events();
            r.is_some()
        });
        r.filter(|r| r.0 == 1).map(|r| r.1)
    }

    fn take(&mut self, slot: u8, dci: u8) -> Option<(u8, usize)> {
        self.events();
        let i = self.done.iter().position(|d| (d.0, d.1) == (slot, dci))?;
        let d = self.done.remove(i);
        Some((d.2, d.3))
    }

    /// Riporta un canale fermo al punto in cui siamo.
    fn resume(&mut self, slot: u8, dci: u8, at: u32, halted: bool) {
        let who = (dci as u32) << 16 | (slot as u32) << 24;
        self.command([0, 0, 0, if halted { 14 } else { 15 } << 10 | who]);
        self.command([at, 0, 0, 16 << 10 | who]);
        self.events();
        self.done.retain(|d| (d.0, d.1) != (slot, dci));
    }

    fn bell(&self, slot: u8, dci: u8) {
        fence(Ordering::SeqCst);
        wr(self.bells + slot as u64 * 4, dci as u32);
    }

    fn free(&mut self, dev: usize) {
        let d = &self.devs[dev];
        put(self.table, d.slot as usize * 2, 0);
        [d.input, d.out, d.buf, d.ep0.mem].into_iter().for_each(|p| free_order(p, 0));
        self.devs[dev].live = false;
    }
}

impl Xhci {
    /// Apre un canale a tempo, in arrivo o in partenza.
    fn stream(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        let out = e.addr & 0x80 == 0;
        let d = &self.devs[dev];
        let (slot, speed, top0) = (d.slot, d.speed, d.top);
        let dci = (e.addr as u32 & 15) * 2 + !out as u32;
        let ask = e.turn();
        let step = ask.next_power_of_two().max(1024);
        if ask == 0 || step > 65536 {
            return None;
        }
        // Un decimo di secondo di riserva, senza passare i 4 MiB.
        let slow = matches!(speed, Speed::Full | Speed::Low);
        let n = if slow { 240 } else { SLOTS }.min((4 << 20) / step).max(64);
        let ring = low(2)?;
        unsafe { core::ptr::write_bytes(mem8(ring, 0), 0, 16384) };
        let mut bufs = Vec::new();
        for _ in 0..(n * step).div_ceil(65536) {
            match low(4) {
                Some(b) => bufs.push(b),
                None => {
                    bufs.into_iter().for_each(|b| free_order(b, 4));
                    free_order(ring, 2);
                    return None;
                }
            }
        }
        let c = self.ctx;
        let top = top0.max(dci);
        let every = if slow { e.interval.clamp(1, 8) as u32 + 2 } else { e.interval.clamp(1, 16) as u32 - 1 };
        let d = &self.devs[dev];
        put(d.input, 0, 0);
        put(d.input, 1, 1 | 1 << dci);
        put(d.input, c, top << 27 | d.head[0]);
        put(d.input, c + 1, d.head[1]);
        put(d.input, c + 2, d.head[2]);
        put(d.input, c + 3, 0);
        let i = c * (dci as usize + 1);
        put(d.input, i, every << 16 | (e.mult as u32) << 8);
        put(d.input, i + 1, (e.size as u32) << 16 | (e.burst as u32) << 8 | if out { 1 } else { 5 } << 3);
        put(d.input, i + 2, ring as u32 | 1);
        put(d.input, i + 3, 0);
        put(d.input, i + 4, (ask as u32) << 16 | ask as u32);
        let block = d.input as u32;
        // Appena si puo', con l'esito di ogni posto; l'ultimo gruppo ha `burst`+1 pacchetti.
        let word = 1 << 31 | 5 << 10 | 1 << 5 | if out { 0 } else { 1 << 2 | (e.mult as u32) << 7 | (e.burst as u32) << 16 };
        let mut f = Flow { dev, slot, dci: dci as u8, ring, n, step, ask, bufs, got: alloc::vec![0; n], read: 0, seen: 0, next: 0, word, live: true, out };
        if self.command([block, 0, 0, 12 << 10 | (slot as u32) << 24]).is_none() {
            f.bufs.into_iter().for_each(|b| free_order(b, 4));
            free_order(ring, 2);
            return None;
        }
        self.devs[dev].top = top;
        if !out {
            for _ in 0..n - 8 {
                f.give();
            }
        }
        self.flows.push(f);
        if !out {
            self.bell(slot, dci as u8);
        }
        Some(self.flows.len() - 1)
    }
}

impl Host for Xhci {
    fn ports(&self) -> u8 {
        self.ports
    }

    fn status(&mut self, port: u8) -> (bool, bool) {
        let r = self.port(port);
        let v = rd(r);
        if v & 0xFE_0000 != 0 {
            wr(r, v & 0x0E00_C200 | v & 0xFE_0000);
        }
        (v & 1 != 0, v & 1 << 17 != 0)
    }

    fn unplugged(&self, port: u8) -> bool {
        rd(self.port(port)) & 0x2_0001 != 1
    }

    fn reset(&mut self, port: u8) -> Option<Speed> {
        let r = self.port(port);
        // I bit da non azzerare per sbaglio: solo alimentazione e spie.
        let keep = |v: u32| v & 0x0E00_C200;
        // Le porte veloci si accendono da sole; le altre chiedono un risveglio.
        if rd(r) & 2 == 0 || rd(r) >> 10 & 15 < 4 {
            wr(r, keep(rd(r)) | 1 << 4);
            until(500, || rd(r) & 1 << 21 != 0);
        }
        wait(15);
        wr(r, keep(rd(r)) | 0xFE_0000);
        let v = rd(r);
        if v & 3 != 3 {
            return None;
        }
        Some(match v >> 10 & 15 {
            1 => Speed::Full,
            2 => Speed::Low,
            3 => Speed::High,
            _ => Speed::Super,
        })
    }

    fn attach(&mut self, at: &Place) -> Option<usize> {
        let speed = match at.speed {
            Speed::Full => 1,
            Speed::Low => 2,
            Speed::High => 3,
            // Il numero vero, che per le velocita' oltre USB 3.0 cambia.
            Speed::Super if at.depth == 0 => rd(self.port(at.root)) >> 10 & 15,
            Speed::Super => 4,
        };
        let slot = self.command([0, 0, 0, 9 << 10])?;
        let tt = at.tt.map_or(0, |(hub, port)| self.devs[hub].slot as u32 | (port as u32) << 8);
        let head = [speed << 20 | at.route, (at.root as u32) << 16, tt];
        let d = XDev { slot, speed: at.speed, head, top: 1, input: low(0)?, out: low(0)?, ep0: Ring::new()?, buf: low(0)?, live: true };
        put(self.table, slot as usize * 2, d.out as u32);
        put(d.input, 1, 3);
        put(d.input, self.ctx, 1 << 27 | head[0]);
        put(d.input, self.ctx + 1, head[1]);
        put(d.input, self.ctx + 2, head[2]);
        self.ep0(&d, match at.speed {
            Speed::Super => 512,
            Speed::High => 64,
            _ => 8,
        });
        let input = d.input as u32;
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
        if self.command([input, 0, 0, 11 << 10 | (slot as u32) << 24]).is_none() {
            self.detach(dev);
            return None;
        }
        wait(5);
        Some(dev)
    }

    fn detach(&mut self, dev: usize) {
        let slot = self.devs[dev].slot;
        for i in 0..self.flows.len() {
            if self.flows[i].live && self.flows[i].dev == dev {
                self.shut(i);
            }
        }
        self.command([0, 0, 0, 10 << 10 | (slot as u32) << 24]);
        self.events();
        self.done.retain(|d| d.0 != slot);
        for p in self.pipes.iter_mut().filter(|p| p.live && p.dev == dev) {
            p.live = false;
            free_order(p.ring.mem, 0);
        }
        self.free(dev);
    }

    fn hub(&mut self, dev: usize, ports: u8, think: u8) {
        let c = self.ctx;
        let d = &mut self.devs[dev];
        d.head[0] |= 1 << 26;
        d.head[1] |= (ports as u32) << 24;
        if d.speed == Speed::High {
            d.head[2] |= (think as u32) << 16;
        }
        put(d.input, 0, 0);
        put(d.input, 1, 1);
        put(d.input, c, d.top << 27 | d.head[0]);
        put(d.input, c + 1, d.head[1]);
        put(d.input, c + 2, d.head[2]);
        put(d.input, c + 3, 0);
        let (input, slot) = (d.input as u32, d.slot as u32);
        self.command([input, 0, 0, 12 << 10 | slot << 24]);
    }

    fn control(&mut self, dev: usize, req: [u8; 8], data: &mut [u8]) -> Option<usize> {
        let d = &mut self.devs[dev];
        let slot = d.slot;
        let w = |i: usize| u32::from_le_bytes([req[i], req[i + 1], req[i + 2], req[i + 3]]);
        let (input, some) = (req[0] & 0x80 != 0, !data.is_empty());
        let len = data.len().min(4096);
        if some && !input {
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), mem8(d.buf, 0), len) };
        }
        d.ep0.push([w(0), w(4), 8, 2 << 10 | 1 << 6 | (some as u32 * (2 + input as u32)) << 16]);
        if some {
            d.ep0.push([d.buf as u32, 0, len as u32, 3 << 10 | (input as u32) << 16 | 1 << 2 | 1 << 5]);
        }
        d.ep0.push([0, 0, 0, 4 << 10 | (!(input && some) as u32) << 16 | 1 << 5]);
        self.bell(slot, 1);
        let mut n = 0;
        for step in 0..1 + some as usize {
            let mut r = None;
            until(1000, || {
                r = self.take(slot, 1);
                r.is_some()
            });
            match r {
                Some((1 | 13, left)) if some && step == 0 => n = len.saturating_sub(left),
                Some((1 | 13, _)) => {}
                other => {
                    let at = self.devs[dev].ep0.here();
                    self.resume(slot, 1, at, other.is_some());
                    return None;
                }
            }
        }
        if input {
            unsafe { core::ptr::copy_nonoverlapping(mem8(self.devs[dev].buf, 0), data.as_mut_ptr(), n) };
        }
        Some(n)
    }

    fn packet(&mut self, dev: usize, size: u16) -> bool {
        // Solo alla velocita' normale la misura non si sa in partenza.
        if self.devs[dev].speed != Speed::Full || size == 8 {
            return true;
        }
        self.ep0(&self.devs[dev], size as u32);
        let (input, slot) = (self.devs[dev].input, self.devs[dev].slot);
        put(input, 0, 0);
        put(input, 1, 2);
        self.command([input as u32, 0, 0, 13 << 10 | (slot as u32) << 24]).is_some()
    }

    fn open(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        let ring = Ring::new()?;
        let c = self.ctx;
        let d = &mut self.devs[dev];
        let input = e.addr & 0x80 != 0;
        let dci = (e.addr as u32 & 15) * 2 + input as u32;
        let periodic = e.kind == 3;
        let every = match (periodic, d.speed) {
            (false, _) => 0,
            (_, Speed::Low | Speed::Full) => (e.interval.max(1) as u32 * 8).ilog2().clamp(3, 10),
            _ => (e.interval.clamp(1, 16) - 1) as u32,
        };
        // Il numero di canali cresce con ogni interfaccia aperta.
        let top = d.top.max(dci);
        put(d.input, 0, 0);
        put(d.input, 1, 1 | 1 << dci);
        put(d.input, c, top << 27 | d.head[0]);
        put(d.input, c + 1, d.head[1]);
        put(d.input, c + 2, d.head[2]);
        put(d.input, c + 3, 0);
        let i = c * (dci as usize + 1);
        let (size, burst) = (e.size.max(1) as u32, e.burst as u32);
        put(d.input, i, every << 16);
        put(d.input, i + 1, size << 16 | burst << 8 | (input as u32 * 4 + if periodic { 3 } else { 2 }) << 3 | 3 << 1);
        put(d.input, i + 2, ring.here());
        put(d.input, i + 3, 0);
        put(d.input, i + 4, if periodic { size * (burst + 1) << 16 | size } else { 4096 });
        let (block, slot) = (d.input as u32, d.slot);
        self.command([block, 0, 0, 12 << 10 | (slot as u32) << 24])?;
        self.devs[dev].top = top;
        self.pipes.push(XPipe { dev, slot, dci: dci as u8, ring, len: 0, busy: false, live: true });
        Some(self.pipes.len() - 1)
    }

    fn most(&self) -> usize {
        65536
    }

    fn start(&mut self, pipe: usize, phys: u64, len: usize) {
        let p = &mut self.pipes[pipe];
        if !p.live {
            return;
        }
        // Un pezzo non puo' attraversare un confine di 64 KiB.
        let first = len.min(65536 - (phys & 0xFFFF) as usize);
        if first < len {
            p.ring.push([phys as u32, 0, first as u32 | 1 << 17, 1 << 10 | 1 << 4 | 1 << 2]);
            p.ring.push([(phys as usize + first) as u32, 0, (len - first) as u32, 1 << 10 | 1 << 5 | 1 << 2]);
        } else {
            p.ring.push([phys as u32, 0, len as u32, 1 << 10 | 1 << 5 | 1 << 2]);
        }
        (p.len, p.busy) = (len, true);
        let (slot, dci) = (p.slot, p.dci);
        self.bell(slot, dci);
    }

    fn done(&mut self, pipe: usize) -> Option<Result<usize, Fault>> {
        let p = &self.pipes[pipe];
        if !p.live || !p.busy {
            return None;
        }
        let (slot, dci) = (p.slot, p.dci);
        let (code, left) = self.take(slot, dci)?;
        let p = &mut self.pipes[pipe];
        p.busy = false;
        match code {
            1 | 13 => Some(Ok(p.len.saturating_sub(left))),
            6 => Some(Err(Fault::Stall)),
            _ => {
                let at = p.ring.here();
                self.resume(slot, dci, at, true);
                Some(Err(Fault::Broken))
            }
        }
    }

    fn cancel(&mut self, pipe: usize) {
        let p = &mut self.pipes[pipe];
        p.busy = false;
        if p.live {
            let (slot, dci, at) = (p.slot, p.dci, p.ring.here());
            self.resume(slot, dci, at, false);
        }
    }

    fn unhalt(&mut self, pipe: usize) {
        let p = &self.pipes[pipe];
        if p.live {
            let (slot, dci, at) = (p.slot, p.dci, p.ring.here());
            self.resume(slot, dci, at, true);
        }
    }

    fn gush(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        if e.addr & 0x80 != 0 {
            return None;
        }
        self.stream(dev, e)
    }

    fn feed(&mut self, pipe: usize, data: &[u8]) -> Option<usize> {
        self.events();
        let f = self.flows.get_mut(pipe).filter(|f| f.live && f.out)?;
        f.read = f.seen;
        if !data.is_empty() && data.len() <= f.ask && f.next - f.seen < f.n - 2 {
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), mem8(f.place(f.next), 0), data.len()) };
            f.give_len(data.len());
            let (slot, dci) = (f.slot, f.dci);
            let left = f.next - f.seen;
            self.bell(slot, dci);
            return Some(left);
        }
        Some(f.next - f.seen)
    }

    fn flow(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        if e.addr & 0x80 == 0 {
            return None;
        }
        self.stream(dev, e)
    }

    fn pour(&mut self, pipe: usize, sink: &mut dyn FnMut(&[u8])) {
        self.events();
        let Some(f) = self.flows.get_mut(pipe).filter(|f| f.live && !f.out) else { return };
        if f.read == f.seen {
            return;
        }
        while f.read < f.seen {
            let i = f.read % f.n;
            let k = core::mem::take(&mut f.got[i]) as usize;
            if k > 0 {
                sink(unsafe { core::slice::from_raw_parts(mem8(f.place(i), 0), k) });
            }
            f.read += 1;
            f.give();
        }
        let (slot, dci) = (f.slot, f.dci);
        self.bell(slot, dci);
    }

    fn shut(&mut self, pipe: usize) {
        let Some(f) = self.flows.get_mut(pipe).filter(|f| f.live) else { return };
        let (dev, slot, dci) = (f.dev, f.slot, f.dci as u32);
        self.command([0, 0, 0, 15 << 10 | dci << 16 | (slot as u32) << 24]);
        let c = self.ctx;
        let d = &self.devs[dev];
        put(d.input, 0, 1 << dci);
        put(d.input, 1, 1);
        put(d.input, c, d.top << 27 | d.head[0]);
        put(d.input, c + 1, d.head[1]);
        put(d.input, c + 2, d.head[2]);
        put(d.input, c + 3, 0);
        let block = d.input as u32;
        self.command([block, 0, 0, 12 << 10 | (slot as u32) << 24]);
        self.events();
        let f = &mut self.flows[pipe];
        f.live = false;
        core::mem::take(&mut f.bufs).into_iter().for_each(|b| free_order(b, 4));
        free_order(f.ring, 2);
    }
}
