//! Dischi virtio (QEMU, KVM, Proxmox, VirtualBox): virtio-blk e virtio-scsi, versione 1 del protocollo.

use crate::ide::{Bus, Drive, Kind};
use crate::scsi::{BOUNCE, BOUNCE_ORDER, Dir, Hba, Page, rd, until, wr};
use crate::{memory, paging, pci};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};
use spin::Mutex;

const DEPTH: u16 = 16;
// Disposizione della pagina di una coda: descrittori, richieste, risposte, testa e coda del comando.
const AVAIL: usize = 0x400;
const USED: usize = 0x800;
const HEAD: usize = 0xC00;
const TAIL: usize = 0xE00;

fn wr8(a: u64, v: u8) {
    unsafe { write_volatile(a as *mut u8, v) }
}
fn wr16(a: u64, v: u16) {
    unsafe { write_volatile(a as *mut u16, v) }
}
pub fn rd8(a: u64) -> u8 {
    unsafe { read_volatile(a as *const u8) }
}
pub fn rd16(a: u64) -> u16 {
    unsafe { read_volatile(a as *const u16) }
}

struct Queue {
    page: Page,
    bell: u64,
    n: u16,
}

pub struct Regs {
    common: u64,
    notify: u64,
    step: u64,
    pub config: u64,
}

pub fn attach(d: &pci::Device) -> Option<Regs> {
    pci::enable_bus_master(d);
    let mut r = Regs { common: 0, notify: 0, step: 0, config: 0 };
    let mut c = pci::read32(d, 0x34) as u8 & 0xFC;
    for _ in 0..32 {
        if c == 0 {
            break;
        }
        let h = pci::read32(d, c);
        if h as u8 == 9 {
            let (kind, bar) = ((h >> 24) as u8, pci::read32(d, c + 4) as u8);
            let (off, len) = (pci::read32(d, c + 8) as u64, pci::read32(d, c + 12) as u64);
            if matches!(kind, 1 | 2 | 4) && bar < 6 {
                let a = paging::map_mmio(pci::bar_mem(d, bar)? + off, len.clamp(64, 0x4000))?;
                match kind {
                    1 => r.common = a,
                    2 => (r.notify, r.step) = (a, pci::read32(d, c + 16) as u64),
                    _ => r.config = a,
                }
            }
        }
        c = (h >> 8) as u8 & 0xFC;
    }
    (r.common != 0 && r.notify != 0).then_some(r)
}

impl Regs {
    /// Accordo sulle funzioni: serve la versione 1; `want` sono quelle facoltative (parola bassa).
    pub fn negotiate(&self, want: u32) -> Result<u32, &'static str> {
        let c = self.common;
        wr8(c + 0x14, 0);
        until(100, || rd8(c + 0x14) == 0);
        wr8(c + 0x14, 1);
        wr8(c + 0x14, 3);
        wr(c, 0);
        let low = rd(c + 4) & want;
        wr(c, 1);
        if rd(c + 4) & 1 == 0 {
            return Err("versione troppo vecchia");
        }
        wr(c + 8, 0);
        wr(c + 12, low);
        wr(c + 8, 1);
        wr(c + 12, 1);
        wr8(c + 0x14, 11);
        if rd8(c + 0x14) & 8 == 0 { Err("funzioni rifiutate") } else { Ok(low) }
    }

    fn queue(&self, i: u16) -> Result<Queue, &'static str> {
        let c = self.common;
        let page = Page::new().ok_or("memoria esaurita")?;
        wr16(c + 0x16, i);
        let n = rd16(c + 0x18).min(DEPTH);
        if n < 4 {
            return Err("coda assente");
        }
        wr16(c + 0x18, n);
        for (o, a) in [(0x20, page.phys), (0x28, page.phys + AVAIL as u64), (0x30, page.phys + USED as u64)] {
            wr(c + o, a as u32);
            wr(c + o + 4, (a >> 32) as u32);
        }
        unsafe { write_volatile((page.at + AVAIL as u64) as *mut u16, 1) }; // niente interrupt
        let bell = self.notify + rd16(c + 0x1E) as u64 * self.step;
        wr16(c + 0x1C, 1);
        Ok(Queue { page, bell, n })
    }
}

/// Coda per dispositivi che lavorano da soli (rete, mouse): un descrittore per buffer, con il suo
/// stesso numero. Sta in una pagina: descrittori, richieste a 0x800, risposte a 0xA00.
pub struct Ring {
    page: Page,
    bell: u64,
    index: u16,
    pub n: u16,
    posted: u16,
    seen: u16,
}

impl Regs {
    pub fn ready(&self) {
        wr8(self.common + 0x14, 15);
    }

    pub fn ring(&self, i: u16) -> Option<Ring> {
        let c = self.common;
        let page = Page::new()?;
        wr16(c + 0x16, i);
        let n = rd16(c + 0x18).min(128);
        if n < 2 {
            return None;
        }
        wr16(c + 0x18, n);
        for (o, a) in [(0x20, page.phys), (0x28, page.phys + 0x800), (0x30, page.phys + 0xA00)] {
            wr(c + o, a as u32);
            wr(c + o + 4, (a >> 32) as u32);
        }
        page.put(0x800, &1u16.to_le_bytes()); // niente interrupt
        let bell = self.notify + rd16(c + 0x1E) as u64 * self.step;
        wr16(c + 0x1C, 1);
        Some(Ring { page, bell, index: i, n, posted: 0, seen: 0 })
    }
}

impl Ring {
    pub fn post(&mut self, id: u16, addr: u64, len: u32, device_writes: bool) {
        let (p, k) = (&self.page, id as usize * 16);
        p.put(k, &addr.to_le_bytes());
        p.put32(k + 8, len);
        p.put32(k + 12, (device_writes as u32) << 1);
        p.put(0x804 + (self.posted % self.n) as usize * 2, &id.to_le_bytes());
        fence(Ordering::SeqCst);
        self.posted = self.posted.wrapping_add(1);
        p.put(0x802, &self.posted.to_le_bytes());
        fence(Ordering::SeqCst);
    }
    pub fn bell(&self) {
        wr16(self.bell, self.index);
    }
    /// Un buffer restituito dal dispositivo: numero e byte scritti.
    pub fn done(&mut self) -> Option<(u16, u32)> {
        if self.page.get16(0xA02) == self.seen {
            return None;
        }
        fence(Ordering::SeqCst);
        let e = 0xA04 + (self.seen % self.n) as usize * 8;
        self.seen = self.seen.wrapping_add(1);
        Some((self.page.get32(e) as u16, self.page.get32(e + 4)))
    }
    /// Per chi spedisce a turno: il prossimo posto, e se e' libero.
    pub fn slot(&self) -> u16 {
        self.posted % self.n
    }
    pub fn free(&self) -> bool {
        self.posted.wrapping_sub(self.page.get16(0xA02)) < self.n
    }
}

impl Queue {
    /// Un comando: (indirizzo, lunghezza, lo scrive il dispositivo).
    fn run(&self, i: u16, parts: &[(u64, u32, bool)]) -> bool {
        let p = &self.page;
        let parts: Vec<_> = parts.iter().filter(|x| x.1 > 0).collect();
        for (k, (a, l, w)) in parts.iter().enumerate() {
            let last = k + 1 == parts.len();
            p.put(k * 16, &a.to_le_bytes());
            p.put32(k * 16 + 8, *l);
            p.put32(k * 16 + 12, (!last as u32) | (*w as u32) << 1 | (k as u32 + 1) << 16);
        }
        let idx = p.get16(AVAIL + 2);
        p.put(AVAIL + 4 + (idx % self.n) as usize * 2, &0u16.to_le_bytes());
        fence(Ordering::SeqCst);
        p.put(AVAIL + 2, &idx.wrapping_add(1).to_le_bytes());
        fence(Ordering::SeqCst);
        wr16(self.bell, i);
        let ok = until(20_000, || p.get16(USED + 2) == idx.wrapping_add(1));
        fence(Ordering::SeqCst);
        ok
    }
}

// ---------------- virtio-blk ----------------

struct Blk {
    q: Queue,
    buf: u64,
    flush: bool,
}
static DISKS: Mutex<Vec<Blk>> = Mutex::new(Vec::new());

pub fn init(list: &mut Vec<Drive>) {
    for d in pci::scan().iter().filter(|d| d.vendor == 0x1AF4 && matches!(d.device, 0x1001 | 0x1042)) {
        let start = || {
            let r = attach(d).ok_or("versione troppo vecchia")?;
            let f = r.negotiate(1 << 9)?;
            let q = r.queue(0)?;
            wr8(r.common + 0x14, 15);
            let sectors = rd(r.config) as u64 | (rd(r.config + 4) as u64) << 32;
            Ok::<_, &'static str>((Blk { q, buf: memory::alloc_order(BOUNCE_ORDER).ok_or("memoria esaurita")?, flush: f != 0 }, sectors))
        };
        match start() {
            Ok((b, sectors)) => {
                let mut l = DISKS.lock();
                l.push(b);
                list.push(Drive { id: list.len(), bus: Bus::Virtio(l.len() - 1), kind: Kind::Ata, model: String::from("Disco virtio"), sectors, lba48: true, block: 512, usb: None });
            }
            Err(e) => crate::serial_log(format_args!("[virtio] {e}")),
        }
    }
}

impl Blk {
    fn run(&self, kind: u32, sector: u64, len: usize) -> Result<(), &'static str> {
        let p = &self.q.page;
        p.put32(HEAD, kind);
        p.put32(HEAD + 4, 0);
        p.put(HEAD + 8, &sector.to_le_bytes());
        p.put(TAIL, &[0xFF]);
        if !self.q.run(0, &[(p.phys + HEAD as u64, 16, false), (self.buf, len as u32, kind == 0), (p.phys + TAIL as u64, 1, true)]) {
            return Err("il disco virtio non risponde");
        }
        if p.get8(TAIL) == 0 { Ok(()) } else { Err("errore del disco virtio") }
    }
}

fn with<T>(i: usize, f: impl FnOnce(&Blk) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&DISKS.lock()[i]))
}

pub fn read(i: usize, mut s: u64, buf: &mut [u8]) -> Result<(), &'static str> {
    for c in buf.chunks_mut(BOUNCE) {
        with(i, |b| {
            b.run(0, s, c.len())?;
            unsafe { core::ptr::copy_nonoverlapping(paging::phys_to_virt(b.buf), c.as_mut_ptr(), c.len()) };
            Ok::<(), &'static str>(())
        })?;
        s += c.len() as u64 / 512;
    }
    Ok(())
}

pub fn write(i: usize, mut s: u64, buf: &[u8]) -> Result<(), &'static str> {
    for c in buf.chunks(BOUNCE) {
        with(i, |b| {
            unsafe { core::ptr::copy_nonoverlapping(c.as_ptr(), paging::phys_to_virt(b.buf), c.len()) };
            b.run(1, s, c.len())
        })?;
        s += c.len() as u64 / 512;
    }
    with(i, |b| if b.flush { b.run(4, 0, 0) } else { Ok(()) })
}

// ---------------- virtio-scsi ----------------

pub struct Scsi {
    q: Queue,
}

impl Scsi {
    pub fn new(d: &pci::Device) -> Result<Box<dyn Hba>, &'static str> {
        let r = attach(d).ok_or("versione troppo vecchia")?;
        r.negotiate(0)?;
        // Le prime due code (controllo ed eventi) restano vuote.
        r.queue(0)?;
        r.queue(1)?;
        let q = r.queue(2)?;
        wr8(r.common + 0x14, 15);
        Ok(Box::new(Scsi { q }))
    }
}

impl Hba for Scsi {
    fn name(&self) -> &'static str {
        "SCSI (virtio)"
    }
    fn targets(&self) -> core::ops::Range<u8> {
        0..32
    }
    fn exec(&mut self, target: u8, cdb: &[u8], buf: u64, len: usize, dir: Dir) -> Result<u8, &'static str> {
        let p = &self.q.page;
        p.clear(HEAD, 0x200);
        p.clear(TAIL, 0x100);
        p.put(HEAD, &[1, target, 0x40, 0]);
        p.put32(HEAD + 8, 1);
        p.put(HEAD + 19, cdb);
        let (h, t) = ((p.phys + HEAD as u64, 51, false), (p.phys + TAIL as u64, 108, true));
        let ok = match dir {
            Dir::Out => self.q.run(2, &[h, (buf, len as u32, false), t]),
            _ => self.q.run(2, &[h, t, (buf, len as u32, true)]),
        };
        if !ok {
            return Err("il disco virtio non risponde");
        }
        if p.get8(TAIL + 11) == 0 { Ok(p.get8(TAIL + 10)) } else { Err("nessun disco") }
    }
}
