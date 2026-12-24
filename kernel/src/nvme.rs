//! Dischi NVMe: una coda di amministrazione e una coda di lettura/scrittura, a controllo diretto.

use crate::ide::{Bus, Drive, Kind};
use crate::scsi::{BOUNCE, BOUNCE_ORDER, rd, until, wr};
use crate::{memory, paging, pci};
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};
use spin::Mutex;

const DEPTH: u16 = 32;
const APPLE: u16 = 0x106B;

struct Queue {
    sq: u64,
    cq: u64,
    depth: u16,
    tail: u16,
    head: u16,
    phase: u16,
    id: u16,
    /// Registri "campanello": comandi inviati, risposte lette.
    bells: (u64, u64),
}

impl Queue {
    fn new(regs: u64, stride: u64, n: u64, depth: u16) -> Option<Queue> {
        Some(Queue { sq: memory::alloc_zeroed()?, cq: memory::alloc_zeroed()?, depth, tail: 0, head: 0, phase: 1, id: 0, bells: (regs + 0x1000 + 2 * n * stride, regs + 0x1000 + (2 * n + 1) * stride) })
    }

    /// Invia un comando e aspetta la risposta; restituisce la prima parola.
    fn run(&mut self, mut c: [u32; 16], ms: u64) -> Result<u32, &'static str> {
        self.id = self.id.wrapping_add(1);
        c[0] |= (self.id as u32) << 16;
        unsafe {
            let p = (paging::phys_to_virt(self.sq) as *mut u32).add(self.tail as usize * 16);
            for (i, v) in c.iter().enumerate() {
                write_volatile(p.add(i), *v);
            }
        }
        self.tail = (self.tail + 1) % self.depth;
        fence(Ordering::SeqCst);
        wr(self.bells.0, self.tail as u32);
        let e = unsafe { (paging::phys_to_virt(self.cq) as *const u32).add(self.head as usize * 4) };
        if !until(ms, || unsafe { read_volatile(e.add(3)) >> 16 & 1 } == self.phase as u32) {
            return Err("il disco NVMe non risponde");
        }
        fence(Ordering::SeqCst);
        let (r, st) = unsafe { (read_volatile(e), read_volatile(e.add(3)) >> 17) };
        self.head += 1;
        if self.head == self.depth {
            self.head = 0;
            self.phase ^= 1;
        }
        wr(self.bells.1, self.head as u32);
        if st & 0x7FF != 0 { Err("errore del disco NVMe") } else { Ok(r) }
    }
}

struct Disk {
    io: Queue,
    ns: u32,
    /// Byte per blocco.
    block: usize,
    buf: u64,
    /// Elenco delle pagine di `buf` dopo la prima.
    prp: u64,
    max: usize,
}
static DISKS: Mutex<Vec<Disk>> = Mutex::new(Vec::new());

pub fn init(list: &mut Vec<Drive>) {
    for d in pci::scan().iter().filter(|d| d.class == 1 && d.subclass == 8 || d.vendor == APPLE && matches!(d.device, 0x2001 | 0x2003)) {
        // I Mac dal 2015 al 2017 hanno un NVMe che non si presenta come tale; il primo regge solo code corte.
        let depth = if (d.vendor, d.device) == (APPLE, 0x2001) { 2 } else { DEPTH };
        let Some(bar) = pci::bar_mem(d, 0) else { continue };
        pci::enable_bus_master(d);
        let Some(r) = paging::map_mmio(bar, 0x4000) else { continue };
        if let Err(e) = controller(r, depth, list) {
            crate::serial_log(format_args!("[nvme] {e}"));
        }
    }
}

fn controller(r: u64, depth: u16, list: &mut Vec<Drive>) -> Result<(), &'static str> {
    const NOMEM: &str = "memoria esaurita";
    let cap = rd(r) as u64 | (rd(r + 4) as u64) << 32;
    let depth = depth.min((cap as u16).saturating_add(1));
    let stride = 4u64 << (cap >> 32 & 0xF);
    let wait = (cap >> 24 & 0xFF).max(4) * 500;
    if cap >> 48 & 0xF != 0 {
        return Err("il controller non usa pagine da 4 KiB");
    }
    // Spento, code nuove, riacceso.
    wr(r + 0x14, rd(r + 0x14) & !1);
    if !until(wait, || rd(r + 0x1C) & 1 == 0) {
        return Err("il controller non si ferma");
    }
    let mut admin = Queue::new(r, stride, 0, depth).ok_or(NOMEM)?;
    wr(r + 0x24, (depth as u32 - 1) << 16 | (depth as u32 - 1));
    for (o, a) in [(0x28, admin.sq), (0x30, admin.cq)] {
        wr(r + o, a as u32);
        wr(r + o + 4, (a >> 32) as u32);
    }
    wr(r + 0x0C, u32::MAX); // niente interrupt
    wr(r + 0x14, 4 << 20 | 6 << 16 | 1);
    if !until(wait, || rd(r + 0x1C) & 3 != 0) || rd(r + 0x1C) & 2 != 0 {
        return Err("il controller non parte");
    }
    let page = memory::alloc_zeroed().ok_or(NOMEM)?;
    let bytes = unsafe { core::slice::from_raw_parts(paging::phys_to_virt(page), 4096) };
    let mut identify = |ns: u32, what: u32| {
        let mut c = [0u32; 16];
        (c[0], c[1], c[6], c[7], c[10]) = (6, ns, page as u32, (page >> 32) as u32, what);
        admin.run(c, 10_000)
    };
    identify(0, 1)?;
    let model = String::from(String::from_utf8_lossy(&bytes[24..64]).trim());
    let limit = if bytes[77] == 0 { BOUNCE } else { 4096usize.checked_shl(bytes[77] as u32).unwrap_or(BOUNCE).min(BOUNCE) };
    let namespaces = u32::from_le_bytes(bytes[516..520].try_into().unwrap()).min(16);
    let mut found = Vec::new();
    for ns in 1..=namespaces {
        if identify(ns, 0).is_err() {
            continue;
        }
        let size = u64::from_le_bytes(bytes[..8].try_into().unwrap());
        let f = 128 + 4 * (bytes[26] & 0xF) as usize;
        let shift = bytes[f + 2];
        let meta = u16::from_le_bytes([bytes[f], bytes[f + 1]]);
        if size > 0 && (9..=12).contains(&shift) && meta == 0 {
            found.push((ns, size, 1usize << shift));
        }
    }
    for (n, (ns, size, block)) in found.iter().enumerate() {
        // Ogni disco ha la sua coda.
        let q = n as u64 + 1;
        let io = Queue::new(r, stride, q, depth).ok_or(NOMEM)?;
        let mut c = [0u32; 16];
        (c[0], c[6], c[7], c[10], c[11]) = (5, io.cq as u32, (io.cq >> 32) as u32, (depth as u32 - 1) << 16 | q as u32, 1);
        admin.run(c, 10_000)?;
        let mut c = [0u32; 16];
        (c[0], c[6], c[7], c[10], c[11]) = (1, io.sq as u32, (io.sq >> 32) as u32, (depth as u32 - 1) << 16 | q as u32, (q as u32) << 16 | 1);
        admin.run(c, 10_000)?;
        let buf = memory::alloc_order(BOUNCE_ORDER).ok_or(NOMEM)?;
        let prp = memory::alloc_zeroed().ok_or(NOMEM)?;
        for i in 1..BOUNCE / 4096 {
            unsafe { write_volatile((paging::phys_to_virt(prp) as *mut u64).add(i - 1), buf + i as u64 * 4096) };
        }
        let mut l = DISKS.lock();
        l.push(Disk { io, ns: *ns, block: *block, buf, prp, max: limit });
        list.push(Drive { id: list.len(), bus: Bus::Nvme(l.len() - 1), kind: Kind::Ata, model: model.clone(), sectors: size * (*block as u64 / 512), lba48: true, block: *block, usb: None });
    }
    Ok(())
}

impl Disk {
    /// Trasferisce `n` byte tra il disco e la memoria di appoggio.
    fn rw(&mut self, lba: u64, n: usize, write: bool) -> Result<(), &'static str> {
        let mut c = [0u32; 16];
        c[0] = if write { 1 } else { 2 };
        c[1] = self.ns;
        (c[6], c[7]) = (self.buf as u32, (self.buf >> 32) as u32);
        let second = if n <= 4096 { 0 } else if n <= 8192 { self.buf + 4096 } else { self.prp };
        (c[8], c[9]) = (second as u32, (second >> 32) as u32);
        (c[10], c[11]) = (lba as u32, (lba >> 32) as u32);
        c[12] = (n / self.block) as u32 - 1;
        self.io.run(c, 30_000).map(|_| ())
    }
}

fn with<T>(i: usize, f: impl FnOnce(&mut Disk) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut DISKS.lock()[i]))
}

pub fn read(i: usize, mut s: u64, buf: &mut [u8]) -> Result<(), &'static str> {
    let mut o = 0;
    while o < buf.len() {
        let k = with(i, |d| {
            // I dischi con blocchi da 4 KiB si leggono a blocchi interi.
            let per = d.block as u64 / 512;
            let skip = (s % per) as usize * 512;
            let k = (buf.len() - o).min(d.max - skip);
            d.rw(s / per, (skip + k).next_multiple_of(d.block), false)?;
            unsafe { core::ptr::copy_nonoverlapping(paging::phys_to_virt(d.buf).add(skip), buf[o..].as_mut_ptr(), k) };
            Ok::<usize, &'static str>(k)
        })?;
        o += k;
        s += k as u64 / 512;
    }
    Ok(())
}

pub fn write(i: usize, mut s: u64, buf: &[u8]) -> Result<(), &'static str> {
    let mut o = 0;
    while o < buf.len() {
        let k = with(i, |d| {
            let per = d.block as u64 / 512;
            let skip = (s % per) as usize * 512;
            let k = (buf.len() - o).min(d.max - skip);
            let all = (skip + k).next_multiple_of(d.block);
            if all != k {
                d.rw(s / per, all, false)?;
            }
            unsafe { core::ptr::copy_nonoverlapping(buf[o..].as_ptr(), paging::phys_to_virt(d.buf).add(skip), k) };
            d.rw(s / per, all, true)?;
            Ok::<usize, &'static str>(k)
        })?;
        o += k;
        s += k as u64 / 512;
    }
    with(i, |d| {
        let mut c = [0u32; 16];
        (c[0], c[1]) = (0, d.ns); // svuota la cache
        d.io.run(c, 30_000).map(|_| ())
    })
}
