//! OHCI: USB 1 dei computer AMD, NVIDIA e SiS piu' vecchi e di alcune macchine virtuali.

use super::{Endpoint, Fault, Host, Place, Speed, get, mem8, put, wait};
use crate::audio::low;
use crate::memory::free_order;
use crate::paging::map_mmio;
use crate::pci::{self, Device};
use crate::scsi::{rd, until, wr};
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};

pub struct Ohci {
    r: u64,
    ports: u8,
    /// Coda vuota da cui partono i canali periodici.
    idle: u64,
    devs: Vec<ODev>,
    pipes: Vec<OPipe>,
}

struct ODev {
    addr: u32,
    slow: bool,
    /// Una pagina: canale di controllo (0), pacchetti (0x20..), richiesta (0x200) e dati a parte.
    mem: u64,
    buf: u64,
    size: u16,
    live: bool,
}

struct OPipe {
    mem: u64,
    dev: usize,
    head: u32,
    periodic: bool,
    phys: u64,
    len: usize,
    busy: bool,
    live: bool,
}

const FREE: u32 = 0xF << 28;

/// Un pacchetto di lavoro: `pid` 0 richiesta, 1 in uscita, 2 in arrivo.
fn td(at: u64, next: u64, pid: u32, toggle: u32, buf: u64, len: usize) {
    put(at, 1, if len > 0 { buf as u32 } else { 0 });
    put(at, 2, next as u32);
    put(at, 3, if len > 0 { (buf + len as u64 - 1) as u32 } else { 0 });
    put(at, 0, FREE | toggle << 24 | 7 << 21 | pid << 19 | 1 << 18);
}

impl Ohci {
    pub fn new(d: &Device) -> Option<Ohci> {
        pci::enable_bus_master(d);
        let r = map_mmio(pci::bar_mem(d, 0)?, 0x1000)?;
        if rd(r) & 0xF0 != 0x10 {
            return None;
        }
        // Il BIOS lascia il controller.
        if rd(r + 4) & 0x100 != 0 {
            wr(r + 0x10, 1 << 30);
            wr(r + 8, 8);
            until(500, || rd(r + 4) & 0x100 == 0);
        }
        wr(r + 0x14, 1 << 31);
        let frame = rd(r + 0x34) & 0x3FFF;
        let frame = if frame < 0x2000 { 0x2EDF } else { frame };
        wr(r + 4, 0);
        wait(50);
        wr(r + 8, 1);
        if !until(20, || rd(r + 8) & 1 == 0) {
            return None;
        }
        let (hcca, idle) = (low(0)?, low(0)?);
        put(idle, 0, 1 << 14);
        (0..32).for_each(|i| put(hcca, i, idle as u32));
        wr(r + 0x18, hcca as u32);
        wr(r + 0x20, 0);
        wr(r + 0x28, 0);
        wr(r + 0x34, frame | ((frame - 210) * 6 / 7) << 16 | 1 << 31);
        wr(r + 0x40, frame * 9 / 10);
        wr(r + 0x44, 0x628);
        // Tutte le code accese, controller in funzione.
        wr(r + 4, 0x3 | 1 << 2 | 1 << 4 | 1 << 5 | 2 << 6);
        wr(r + 0x50, 1 << 16);
        let ports = (rd(r + 0x48) & 0xFF).min(15) as u8;
        wait((rd(r + 0x48) >> 24) as u64 * 2 + 10);
        Some(Ohci { r, ports, idle, devs: Vec::new(), pipes: Vec::new() })
    }

    /// Rifa' le tre liste di canali.
    fn relink(&self) {
        let keep = rd(self.r + 4);
        wr(self.r + 4, keep & !(0x34));
        wait(2);
        let mut head = 0;
        for d in self.devs.iter().filter(|d| d.live) {
            put(d.mem, 3, head);
            head = d.mem as u32;
        }
        wr(self.r + 0x20, head);
        wr(self.r + 0x24, 0);
        let (mut bulk, mut every) = (0, 0);
        for p in self.pipes.iter().filter(|p| p.live) {
            let l = if p.periodic { &mut every } else { &mut bulk };
            put(p.mem, 3, *l);
            *l = p.mem as u32;
        }
        wr(self.r + 0x28, bulk);
        wr(self.r + 0x2C, 0);
        put(self.idle, 3, every);
        fence(Ordering::SeqCst);
        wr(self.r + 4, keep);
    }

    fn head(&self, dev: usize) {
        let d = &self.devs[dev];
        put(d.mem, 0, d.addr | (d.slow as u32) << 13 | (d.size as u32) << 16);
    }
}

impl Host for Ohci {
    fn ports(&self) -> u8 {
        self.ports
    }

    fn status(&mut self, port: u8) -> (bool, bool) {
        let p = self.r + 0x50 + port as u64 * 4;
        let v = rd(p);
        if v & 1 << 16 != 0 {
            wr(p, 1 << 16);
        }
        (v & 1 != 0, v & 1 << 16 != 0)
    }

    fn unplugged(&self, port: u8) -> bool {
        rd(self.r + 0x50 + port as u64 * 4) & 0x1_0001 != 1
    }

    fn reset(&mut self, port: u8) -> Option<Speed> {
        let p = self.r + 0x50 + port as u64 * 4;
        for _ in 0..5 {
            wr(p, 1 << 4);
            until(100, || rd(p) & 1 << 20 != 0);
            wr(p, 1 << 20);
            wait(10);
        }
        wr(p, 2);
        wait(2);
        wr(p, 0x1F << 16);
        let v = rd(p);
        (v & 3 == 3).then_some(if v & 0x200 != 0 { Speed::Low } else { Speed::Full })
    }

    fn attach(&mut self, at: &Place) -> Option<usize> {
        let d = ODev { addr: 0, slow: at.speed == Speed::Low, mem: low(0)?, buf: low(0)?, size: 8, live: true };
        put(d.mem, 1, d.mem as u32 + 0x20);
        put(d.mem, 2, d.mem as u32 + 0x20);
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
        self.head(dev);
        self.relink();
        if self.control(dev, [0, 5, dev as u8 + 1, 0, 0, 0, 0, 0], &mut []).is_none() {
            self.detach(dev);
            return None;
        }
        wait(5);
        self.devs[dev].addr = dev as u32 + 1;
        self.head(dev);
        Some(dev)
    }

    fn detach(&mut self, dev: usize) {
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
        unsafe { core::ptr::copy_nonoverlapping(req.as_ptr(), mem8(m, 0x200), 8) };
        if !input {
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), mem8(d.buf, 0), len) };
        }
        let t = |i: u64| m + 0x20 + i * 16;
        put(m, 0, get(m, 0) | 1 << 14);
        let mut n = 0;
        td(t(0), t(1), 0, 2, m + 0x200, 8);
        n += 1;
        if len > 0 {
            td(t(n), t(n + 1), if input { 2 } else { 1 }, 3, d.buf, len);
            n += 1;
        }
        td(t(n), t(n + 1), if input && len > 0 { 1 } else { 2 }, 3, 0, 0);
        n += 1;
        put(m, 1, t(n) as u32);
        put(m, 2, t(0) as u32);
        fence(Ordering::SeqCst);
        put(m, 0, get(m, 0) & !(1 << 14));
        wr(self.r + 8, 2);
        let ok = until(800, || get(m, 2) & 1 != 0 || get(m, 2) & !0xF == get(m, 1) & !0xF);
        let halted = get(m, 2) & 1 != 0;
        put(m, 0, get(m, 0) | 1 << 14);
        if !ok {
            wait(2);
        }
        put(m, 2, get(m, 1) & !0xF);
        if !ok || halted {
            return None;
        }
        if len == 0 {
            return Some(0);
        }
        let left = get(t(1), 1);
        let got = if left == 0 { len } else { (left - d.buf as u32) as usize }.min(len);
        if input {
            unsafe { core::ptr::copy_nonoverlapping(mem8(d.buf, 0), data.as_mut_ptr(), got) };
        }
        Some(got)
    }

    fn packet(&mut self, dev: usize, size: u16) -> bool {
        self.devs[dev].size = size;
        self.head(dev);
        matches!(size, 8 | 16 | 32 | 64)
    }

    fn open(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        let mem = low(0)?;
        let d = &self.devs[dev];
        let head = d.addr | (e.addr as u32 & 15) << 7 | if e.addr & 0x80 != 0 { 2 } else { 1 } << 11 | (d.slow as u32) << 13 | (e.size.clamp(1, 1023) as u32) << 16;
        put(mem, 0, head | 1 << 14);
        put(mem, 1, mem as u32 + 0x20);
        put(mem, 2, mem as u32 + 0x20);
        self.pipes.push(OPipe { mem, dev, head, periodic: e.kind == 3, phys: 0, len: 0, busy: false, live: true });
        self.relink();
        Some(self.pipes.len() - 1)
    }

    fn most(&self) -> usize {
        4096
    }

    fn start(&mut self, pipe: usize, phys: u64, len: usize) {
        let p = &mut self.pipes[pipe];
        if !p.live {
            return;
        }
        // Due posti usati a turno: la coda e' vuota quando inizio e fine coincidono.
        let now = get(p.mem, 2) & !0xF;
        let next = if now == p.mem as u32 + 0x20 { p.mem + 0x40 } else { p.mem + 0x20 };
        let pid = p.head >> 11 & 3;
        td(p.mem + (now - p.mem as u32) as u64, next, pid, 0, phys, len);
        (p.phys, p.len, p.busy) = (phys, len, true);
        fence(Ordering::SeqCst);
        put(p.mem, 1, next as u32);
        put(p.mem, 0, p.head);
        if !p.periodic {
            wr(self.r + 8, 4);
        }
    }

    fn done(&mut self, pipe: usize) -> Option<Result<usize, Fault>> {
        let p = &mut self.pipes[pipe];
        if !p.busy {
            return None;
        }
        let head = get(p.mem, 2);
        let tail = get(p.mem, 1) & !0xF;
        let used = if tail == p.mem as u32 + 0x20 { p.mem + 0x40 } else { p.mem + 0x20 };
        if head & 1 != 0 {
            p.busy = false;
            let code = get(used, 0) >> 28;
            put(p.mem, 0, p.head | 1 << 14);
            put(p.mem, 2, tail | head & 2);
            return Some(Err(if code == 4 { Fault::Stall } else { Fault::Broken }));
        }
        if head & !0xF != tail {
            return None;
        }
        p.busy = false;
        let left = get(used, 1);
        Some(Ok(if left == 0 { p.len } else { (left - p.phys as u32) as usize }.min(p.len)))
    }

    fn cancel(&mut self, pipe: usize) {
        let p = &mut self.pipes[pipe];
        put(p.mem, 0, p.head | 1 << 14);
        wait(2);
        put(p.mem, 2, get(p.mem, 1) & !0xF | get(p.mem, 2) & 2);
        p.busy = false;
    }

    fn unhalt(&mut self, pipe: usize) {
        let p = &self.pipes[pipe];
        put(p.mem, 2, get(p.mem, 1) & !0xF);
    }
}
