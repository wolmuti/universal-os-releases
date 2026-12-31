//! UHCI: USB 1 dei computer Intel e VIA piu' vecchi e delle macchine virtuali. Solo porte di ingresso e uscita.

use super::{Endpoint, Fault, Host, Place, Speed, get, mem8, put, wait};
use crate::audio::low;
use crate::memory::free_order;
use crate::pci::{self, Device};
use crate::scsi::until;
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use x86_64::instructions::port::Port;

pub struct Uhci {
    io: u16,
    /// Una pagina: canale di controllo (richiesta, dati, intestazione della coda).
    page: u64,
    devs: Vec<UDev>,
    pipes: Vec<UPipe>,
}

struct UDev {
    addr: u32,
    slow: bool,
    size: u16,
    live: bool,
}

struct UPipe {
    /// Una pagina: intestazione della coda e fino a 126 pacchetti.
    mem: u64,
    dev: usize,
    ep: u32,
    input: bool,
    size: u16,
    toggle: u32,
    count: usize,
    live: bool,
}

const TD: usize = 0x40;
const UDATA: usize = 0x400;
const ACTIVE: u32 = 1 << 23;

impl Uhci {
    fn r(&self, o: u16) -> u16 {
        unsafe { Port::new(self.io + o).read() }
    }
    fn w(&self, o: u16, v: u16) {
        unsafe { Port::new(self.io + o).write(v) }
    }

    pub fn new(d: &Device) -> Option<Uhci> {
        let bar = pci::read32(d, 0x20);
        if bar & 1 == 0 {
            return None;
        }
        pci::enable_bus_master(d);
        pci::write32(d, 4, pci::read32(d, 4) & 0xFFFF | 1);
        if d.vendor == 0x8086 {
            pci::write32(d, 0xC0, pci::read32(d, 0xC0) & 0xFFFF_0000 | 0x8F00); // via l'imitazione PS/2 del BIOS
        }
        let page = low(0)?;
        let frames = low(0)?;
        let u = Uhci { io: (bar & 0xFFE0) as u16, page, devs: Vec::new(), pipes: Vec::new() };
        u.w(0, 4);
        wait(12);
        u.w(0, 0);
        u.w(0, 2);
        if !until(50, || u.r(0) & 2 == 0) {
            return None;
        }
        // Tutti i millisecondi passano dalla coda di controllo e poi dagli altri canali.
        put(page, 0, 1);
        put(page, 1, 1);
        (0..1024).for_each(|i| put(frames, i, page as u32 | 2));
        u.w(4, 0);
        u.w(6, 0);
        unsafe { Port::<u32>::new(u.io + 8).write(frames as u32) };
        u.w(0, 0xC1);
        Some(u)
    }

    /// Un pacchetto sul canale di controllo: i byte passati, o niente se e' andata male.
    fn packet_now(&self, dev: usize, pid: u32, toggle: u32, at: usize, len: usize) -> Option<usize> {
        let d = &self.devs[dev];
        put(self.page, TD / 4, 1);
        put(self.page, TD / 4 + 2, (len as u32).wrapping_sub(1) << 21 | toggle << 19 | d.addr << 8 | pid);
        put(self.page, TD / 4 + 3, self.page as u32 + at as u32);
        put(self.page, TD / 4 + 1, 3 << 27 | (d.slow as u32) << 26 | ACTIVE);
        fence(Ordering::SeqCst);
        put(self.page, 1, self.page as u32 + TD as u32);
        let ok = until(300, || get(self.page, TD / 4 + 1) & ACTIVE == 0);
        put(self.page, 1, 1);
        fence(Ordering::SeqCst);
        let st = get(self.page, TD / 4 + 1);
        if !ok {
            wait(2);
        }
        (ok && st & 0x7E_0000 == 0).then_some((st as usize + 1) & 0x7FF)
    }

    /// Rifa' la catena delle code vive.
    fn relink(&self) {
        let mut last = self.page;
        for p in self.pipes.iter().filter(|p| p.live) {
            put(last, 0, p.mem as u32 | 2);
            last = p.mem;
        }
        put(last, 0, 1);
        fence(Ordering::SeqCst);
        wait(2);
    }
}

impl Host for Uhci {
    fn ports(&self) -> u8 {
        2
    }

    fn status(&mut self, port: u8) -> (bool, bool) {
        let p = 0x0E + port as u16 * 2;
        let v = self.r(p);
        if v == 0xFFFF {
            return (false, false);
        }
        if v & 2 != 0 {
            self.w(p, v & 0x1004 | 2);
        }
        (v & 1 != 0, v & 2 != 0)
    }

    fn unplugged(&self, port: u8) -> bool {
        self.r(0x0E + port as u16 * 2) & 3 != 1
    }

    fn reset(&mut self, port: u8) -> Option<Speed> {
        let p = 0x0E + port as u16 * 2;
        self.w(p, 0x200);
        wait(50);
        self.w(p, 0);
        wait(2);
        for _ in 0..10 {
            self.w(p, self.r(p) & 0x1000 | 0x0E);
            wait(10);
            if self.r(p) & 0x0E == 4 {
                break;
            }
        }
        let v = self.r(p);
        wait(10);
        (v & 5 == 5).then_some(if v & 0x100 != 0 { Speed::Low } else { Speed::Full })
    }

    fn attach(&mut self, at: &Place) -> Option<usize> {
        let new = UDev { addr: 0, slow: at.speed == Speed::Low, size: 8, live: true };
        let dev = match self.devs.iter().position(|d| !d.live) {
            Some(i) => {
                self.devs[i] = new;
                i
            }
            None => {
                self.devs.push(new);
                self.devs.len() - 1
            }
        };
        let addr = dev as u8 + 1;
        if self.control(dev, [0, 5, addr, 0, 0, 0, 0, 0], &mut []).is_none() {
            self.devs[dev].live = false;
            return None;
        }
        wait(5);
        self.devs[dev].addr = addr as u32;
        Some(dev)
    }

    fn detach(&mut self, dev: usize) {
        let mine: Vec<usize> = (0..self.pipes.len()).filter(|i| self.pipes[*i].live && self.pipes[*i].dev == dev).collect();
        mine.iter().for_each(|i| self.pipes[*i].live = false);
        self.relink();
        mine.iter().for_each(|i| free_order(self.pipes[*i].mem, 0));
        self.devs[dev].live = false;
    }

    fn control(&mut self, dev: usize, req: [u8; 8], data: &mut [u8]) -> Option<usize> {
        let size = self.devs[dev].size.clamp(8, 64) as usize;
        unsafe { core::ptr::copy_nonoverlapping(req.as_ptr(), mem8(self.page, UDATA), 8) };
        self.packet_now(dev, 0x2D, 0, UDATA, 8)?;
        let input = req[0] & 0x80 != 0;
        let (mut n, mut toggle) = (0, 1);
        while n < data.len() {
            let want = size.min(data.len() - n);
            if !input {
                unsafe { core::ptr::copy_nonoverlapping(data[n..].as_ptr(), mem8(self.page, UDATA), want) };
            }
            let k = self.packet_now(dev, if input { 0x69 } else { 0xE1 }, toggle, UDATA, want)?;
            if input {
                unsafe { core::ptr::copy_nonoverlapping(mem8(self.page, UDATA), data[n..].as_mut_ptr(), k) };
            }
            n += k;
            toggle ^= 1;
            if k < size {
                break;
            }
        }
        // La conferma va nel verso opposto ai dati.
        self.packet_now(dev, if input && !data.is_empty() { 0xE1 } else { 0x69 }, 1, UDATA, 0)?;
        Some(n)
    }

    fn packet(&mut self, dev: usize, size: u16) -> bool {
        self.devs[dev].size = size;
        matches!(size, 8 | 16 | 32 | 64)
    }

    fn open(&mut self, dev: usize, e: &Endpoint) -> Option<usize> {
        let mem = low(0)?;
        put(mem, 0, 1);
        put(mem, 1, 1);
        self.pipes.push(UPipe { mem, dev, ep: e.addr as u32 & 15, input: e.addr & 0x80 != 0, size: e.size.clamp(1, 64), toggle: 0, count: 0, live: true });
        self.relink();
        Some(self.pipes.len() - 1)
    }

    fn most(&self) -> usize {
        // Multiplo di ogni misura possibile dei pacchetti a blocchi (8, 16, 32, 64) con 126 posti.
        4096
    }

    fn start(&mut self, pipe: usize, phys: u64, len: usize) {
        let p = &mut self.pipes[pipe];
        let d = &self.devs[p.dev];
        if !p.live {
            return;
        }
        let size = p.size as usize;
        // Con pacchetti minuscoli i posti non bastano: si manda quello che ci sta, e basta cosi'.
        let n = len.div_ceil(size).clamp(1, 126);
        let pid = if p.input { 0x69 } else { 0xE1 };
        for i in 0..n {
            let k = (len - (i * size).min(len)).min(size);
            let at = (TD + i * 32) / 4;
            let next = if i + 1 < n { p.mem as u32 + (TD + (i + 1) * 32) as u32 | 4 } else { 1 };
            put(p.mem, at, next);
            put(p.mem, at + 2, ((k as u32).wrapping_sub(1) & 0x7FF) << 21 | p.toggle << 19 | p.ep << 15 | d.addr << 8 | pid);
            put(p.mem, at + 3, phys as u32 + (i * size) as u32);
            put(p.mem, at + 1, 3 << 27 | (p.input as u32) << 29 | (d.slow as u32) << 26 | ACTIVE);
            p.toggle ^= 1;
        }
        p.count = n;
        fence(Ordering::SeqCst);
        put(p.mem, 1, p.mem as u32 + TD as u32);
    }

    fn done(&mut self, pipe: usize) -> Option<Result<usize, Fault>> {
        let p = &mut self.pipes[pipe];
        let mut n = 0;
        for i in 0..p.count {
            let at = (TD + i * 32) / 4;
            let st = get(p.mem, at + 1);
            if st & ACTIVE != 0 {
                return None;
            }
            let asked = (get(p.mem, at + 2) >> 21) + 1 & 0x7FF;
            let toggle = get(p.mem, at + 2) >> 19 & 1;
            if st & 0x7E_0000 != 0 {
                p.toggle = toggle;
                p.count = 0;
                put(p.mem, 1, 1);
                return Some(Err(if st & 0x7E_0000 == 1 << 22 { Fault::Stall } else { Fault::Broken }));
            }
            let got = st + 1 & 0x7FF;
            n += got as usize;
            if got < asked || i + 1 == p.count {
                p.toggle = toggle ^ 1;
                break;
            }
        }
        if p.count == 0 {
            return None;
        }
        p.count = 0;
        put(p.mem, 1, 1);
        Some(Ok(n))
    }

    fn cancel(&mut self, pipe: usize) {
        put(self.pipes[pipe].mem, 1, 1);
        self.pipes[pipe].count = 0;
        wait(2);
    }

    fn unhalt(&mut self, pipe: usize) {
        self.pipes[pipe].toggle = 0;
    }
}
