//! Dischi e lettori CD SCSI e SAS. Qui stanno i comandi comuni e tre famiglie di controller:
//! VMware PVSCSI, LSI Fusion-MPT (le schede "LSI Logic" parallela e SAS di VMware, SAS 1064/1068)
//! e LSI MegaRAID SAS. I dischi virtio-scsi passano di qui con il trasporto di `virtio`.

use crate::ide::{Bus, Drive, Kind};
use crate::{memory, paging, pci, time};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};
use spin::Mutex;

/// Memoria di appoggio per i trasferimenti: 128 KiB contigui.
pub const BOUNCE_ORDER: usize = 5;
pub const BOUNCE: usize = 4096 << BOUNCE_ORDER;
const SILENT: &str = "il controller dei dischi non risponde";

pub fn rd(a: u64) -> u32 {
    unsafe { read_volatile(a as *const u32) }
}
pub fn wr(a: u64, v: u32) {
    unsafe { write_volatile(a as *mut u32, v) }
}
pub fn until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = time::mono_ns() + ms * 1_000_000;
    loop {
        if f() {
            return true;
        }
        if time::mono_ns() > end {
            return false;
        }
        core::hint::spin_loop();
    }
}

/// Una pagina di memoria vista dal controller (fisica) e da noi.
#[derive(Clone, Copy)]
pub struct Page {
    pub phys: u64,
    pub at: u64,
}
impl Page {
    pub fn new() -> Option<Page> {
        // Sotto i 4 GiB se si puo': diverse schede, e VirtualBox, hanno indirizzi da 32 bit.
        let phys = crate::audio::low(0).or_else(memory::alloc_zeroed)?;
        Some(Page { phys, at: paging::phys_to_virt(phys) as u64 })
    }
    pub fn put(&self, o: usize, d: &[u8]) {
        unsafe { core::ptr::copy_nonoverlapping(d.as_ptr(), (self.at as usize + o) as *mut u8, d.len()) }
    }
    pub fn clear(&self, o: usize, n: usize) {
        unsafe { core::ptr::write_bytes((self.at as usize + o) as *mut u8, 0, n) }
    }
    pub fn get8(&self, o: usize) -> u8 {
        unsafe { read_volatile((self.at as usize + o) as *const u8) }
    }
    pub fn get16(&self, o: usize) -> u16 {
        unsafe { read_volatile((self.at as usize + o) as *const u16) }
    }
    pub fn get32(&self, o: usize) -> u32 {
        rd(self.at + o as u64)
    }
    pub fn put32(&self, o: usize, v: u32) {
        wr(self.at + o as u64, v)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    None,
    In,
    Out,
}

/// Un controller capace di eseguire un comando SCSI alla volta.
pub trait Hba: Send {
    fn name(&self) -> &'static str;
    fn targets(&self) -> core::ops::Range<u8>;
    /// Esegue `cdb`; restituisce lo stato SCSI (0 = riuscito).
    fn exec(&mut self, target: u8, cdb: &[u8], buf: u64, len: usize, dir: Dir) -> Result<u8, &'static str>;
}

struct Card {
    hba: Box<dyn Hba>,
    buf: u64,
}
struct Disk {
    card: usize,
    target: u8,
    block: usize,
    big: bool,
    no_flush: bool,
}
struct All {
    cards: Vec<Card>,
    disks: Vec<Disk>,
}
static ALL: Mutex<All> = Mutex::new(All { cards: Vec::new(), disks: Vec::new() });

pub fn init(list: &mut Vec<Drive>) {
    let mut cards: Vec<Box<dyn Hba>> = Vec::new();
    for d in pci::scan().iter().filter(|d| d.class == 1 || d.vendor == 0x1AF4) {
        let r: Option<Result<Box<dyn Hba>, &'static str>> = match (d.vendor, d.device) {
            (0x15AD, 0x07C0) => Some(Pvscsi::new(d)),
            (0x1000, 0x0030 | 0x0032 | 0x0050 | 0x0054 | 0x0056 | 0x0058 | 0x005A) => Some(Mpt::new(d)),
            (0x1000, 0x0060 | 0x007C | 0x0078 | 0x0079 | 0x005B | 0x005D) => Some(Mega::new(d)),
            (0x1AF4, 0x1004 | 0x1048) => Some(crate::virtio::Scsi::new(d)),
            _ => None,
        };
        match r {
            Some(Ok(h)) => cards.push(h),
            Some(Err(e)) => crate::serial_log(format_args!("[scsi] {:04x}:{:04x}: {e}", d.vendor, d.device)),
            None => {}
        }
    }
    for hba in cards {
        let n = list.len();
        add(hba, n, list);
    }
}

/// Mette in funzione un controller e aggiunge i suoi dischi, numerati da `id`.
pub fn add(hba: Box<dyn Hba>, mut id: usize, list: &mut Vec<Drive>) {
    let Some(buf) = crate::audio::low(BOUNCE_ORDER) else { return };
    let mut c = Card { hba, buf };
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut all = ALL.lock();
        let k = all.cards.iter().position(|c| c.buf == 0).unwrap_or(all.cards.len());
        for t in c.hba.targets() {
            if let Some((disk, drive)) = c.probe(k, t, id) {
                id += 1;
                all.disks.push(disk);
                list.push(Drive { bus: Bus::Scsi(all.disks.len() - 1), ..drive });
            }
        }
        if k < all.cards.len() { all.cards[k] = c } else { all.cards.push(c) }
    });
}

/// Un disco staccato: il suo controller lascia la memoria.
pub fn remove(i: usize) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut a = ALL.lock();
        let Some(k) = a.disks.get(i).map(|d| d.card) else { return };
        a.disks[i].card = usize::MAX;
        if a.cards.get(k).is_some_and(|c| c.buf != 0) {
            let c = core::mem::replace(&mut a.cards[k], Card { hba: Box::new(Nothing), buf: 0 });
            memory::free_order(c.buf, BOUNCE_ORDER);
        }
    })
}

/// Ferma i motori e scrive cio' che resta.
pub fn stop(i: usize) {
    let _ = with(i, |c, d| {
        let _ = c.hba.exec(d.target, &[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], c.buf, 0, Dir::None);
        c.hba.exec(d.target, &[0x1B, 0, 0, 0, 0, 0], c.buf, 0, Dir::None).map(|_| ())
    });
}

struct Nothing;
impl Hba for Nothing {
    fn name(&self) -> &'static str {
        "USB"
    }
    fn targets(&self) -> core::ops::Range<u8> {
        0..0
    }
    fn exec(&mut self, _: u8, _: &[u8], _: u64, _: usize, _: Dir) -> Result<u8, &'static str> {
        Err("il disco non e' piu' collegato")
    }
}

pub fn bus_name(i: usize) -> &'static str {
    let a = ALL.lock();
    a.disks.get(i).and_then(|d| a.cards.get(d.card)).map(|c| c.hba.name()).unwrap_or("SCSI")
}

impl Card {
    fn data(&self, n: usize) -> &'static mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(paging::phys_to_virt(self.buf), n) }
    }

    fn probe(&mut self, card: usize, target: u8, id: usize) -> Option<(Disk, Drive)> {
        self.data(256).fill(0);
        let mut r = Err("");
        for _ in 0..2 {
            r = self.hba.exec(target, &[0x12, 0, 0, 0, 36, 0], self.buf, 36, Dir::In);
            if r == Ok(0) {
                break;
            }
            if r.is_err() {
                return None;
            }
        }
        if r != Ok(0) {
            return None;
        }
        let q: Vec<u8> = self.data(36).to_vec();
        let kind = match q[0] {
            0 => Kind::Ata,
            5 => Kind::Atapi,
            _ => return None,
        };
        let text = |r: core::ops::Range<usize>| String::from(String::from_utf8_lossy(&q[r]).trim());
        let model = String::from(format!("{} {}", text(8..16), text(16..32)).trim());
        // Pronto? Dopo l'accensione i primi comandi falliscono sempre ("unit attention").
        for _ in 0..5 {
            if self.hba.exec(target, &[0; 6], self.buf, 0, Dir::None) == Ok(0) {
                break;
            }
            let _ = self.hba.exec(target, &[3, 0, 0, 0, 18, 0], self.buf, 18, Dir::In);
        }
        let mut d = Disk { card, target, block: 2048, big: false, no_flush: false };
        let mut sectors = 0;
        if kind == Kind::Ata {
            if self.hba.exec(target, &[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], self.buf, 8, Dir::In) != Ok(0) {
                return None;
            }
            let b = self.data(32);
            let (mut last, mut size) = (u32::from_be_bytes(b[..4].try_into().unwrap()) as u64, u32::from_be_bytes(b[4..8].try_into().unwrap()));
            if last == 0xFFFF_FFFF {
                // Oltre 2 TB servono indirizzi da 64 bit.
                let mut c = [0u8; 16];
                (c[0], c[1], c[13]) = (0x9E, 0x10, 32);
                if self.hba.exec(target, &c, self.buf, 32, Dir::In) != Ok(0) {
                    return None;
                }
                last = u64::from_be_bytes(b[..8].try_into().unwrap());
                size = u32::from_be_bytes(b[8..12].try_into().unwrap());
                d.big = true;
            }
            if size != 512 && size != 4096 {
                return None;
            }
            d.block = size as usize;
            // I dischi di VMware rispondono quando i dati sono gia' al sicuro (niente cache di scrittura):
            // chiedere ogni volta di svuotarla raddoppia l'attesa sui datastore lenti.
            if model.starts_with("VMware") && self.hba.exec(target, &[0x1A, 8, 8, 0, 36, 0], self.buf, 36, Dir::In) == Ok(0) {
                let m = self.data(36);
                d.no_flush = m[4] & 0x3F == 8 && m[6] & 4 == 0;
            }
            sectors = (last + 1) * (size as u64 / 512);
        }
        let block = d.block;
        Some((d, Drive { id, bus: Bus::Scsi(0), kind, model, sectors, lba48: true, block, usb: None }))
    }

    fn rw(&mut self, d: &Disk, lba: u64, n: usize, write: bool) -> Result<(), &'static str> {
        let count = (n / d.block) as u32;
        let mut c = [0u8; 16];
        let len = if d.big {
            c[0] = if write { 0x8A } else { 0x88 };
            c[2..10].copy_from_slice(&lba.to_be_bytes());
            c[10..14].copy_from_slice(&count.to_be_bytes());
            16
        } else {
            c[0] = if write { 0x2A } else { 0x28 };
            c[2..6].copy_from_slice(&(lba as u32).to_be_bytes());
            c[7..9].copy_from_slice(&(count as u16).to_be_bytes());
            10
        };
        for _ in 0..4 {
            match self.hba.exec(d.target, &c[..len], self.buf, n, if write { Dir::Out } else { Dir::In })? {
                0 => return Ok(()),
                2 if !write => {
                    // Il motivo dell'errore va letto, poi si riprova.
                    let p = Page::new().ok_or("memoria esaurita")?;
                    let _ = self.hba.exec(d.target, &[3, 0, 0, 0, 18, 0], p.phys, 18, Dir::In);
                    memory::decref(p.phys);
                }
                8 | 0x28 => {
                    until(20, || false);
                }
                _ => {}
            }
        }
        Err("errore del disco")
    }
}

fn with<T>(i: usize, f: impl FnOnce(&mut Card, &mut Disk) -> Result<T, &'static str>) -> Result<T, &'static str> {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut a = ALL.lock();
        let a = &mut *a;
        let d = a.disks.get_mut(i).ok_or("disco assente")?;
        f(a.cards.get_mut(d.card).ok_or("il disco non e' piu' collegato")?, d)
    })
}

/// `s` in settori da 512 byte; i dischi con blocchi da 4 KiB si leggono a blocchi interi.
pub fn read(i: usize, mut s: u64, buf: &mut [u8]) -> Result<(), &'static str> {
    let mut o = 0;
    while o < buf.len() {
        let k = with(i, |c, d| {
            let per = d.block as u64 / 512;
            let skip = (s % per) as usize * 512;
            let k = (buf.len() - o).min(BOUNCE - skip);
            c.rw(d, s / per, (skip + k).next_multiple_of(d.block), false)?;
            buf[o..o + k].copy_from_slice(&c.data(skip + k)[skip..]);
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
        let k = with(i, |c, d| {
            let per = d.block as u64 / 512;
            let skip = (s % per) as usize * 512;
            let k = (buf.len() - o).min(BOUNCE - skip);
            let all = (skip + k).next_multiple_of(d.block);
            if all != k {
                c.rw(d, s / per, all, false)?;
            }
            c.data(skip + k)[skip..].copy_from_slice(&buf[o..o + k]);
            c.rw(d, s / per, all, true)?;
            Ok::<usize, &'static str>(k)
        })?;
        o += k;
        s += k as u64 / 512;
    }
    with(i, |c, d| {
        // Svuota la cache; alcuni controller non conoscono il comando.
        if !d.no_flush && c.hba.exec(d.target, &[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], c.buf, 0, Dir::None)? != 0 {
            d.no_flush = true;
        }
        Ok(())
    })
}

pub fn read_cd(i: usize, lba: u32, buf: &mut [u8]) -> Result<(), &'static str> {
    read(i, lba as u64 * 4, buf)
}

/// Il primo indirizzo di memoria del dispositivo.
pub fn memory_bar(d: &pci::Device) -> Option<u64> {
    let mut n = 0;
    while n < 6 {
        let v = pci::read32(d, 0x10 + 4 * n);
        if v & 1 == 0 && v & !0xF != 0 {
            return pci::bar_mem(d, n);
        }
        n += if v & 7 == 4 { 2 } else { 1 };
    }
    None
}

// ---------------- VMware PVSCSI ----------------

struct Pvscsi {
    regs: u64,
    state: Page,
    req: Page,
    cmp: Page,
    sense: Page,
}

impl Pvscsi {
    fn new(d: &pci::Device) -> Result<Box<dyn Hba>, &'static str> {
        pci::enable_bus_master(d);
        let regs = memory_bar(d).and_then(|b| paging::map_mmio(b, 0x8000)).ok_or("registri non trovati")?;
        let page = || Page::new().ok_or("memoria esaurita");
        let p = Pvscsi { regs, state: page()?, req: page()?, cmp: page()?, sense: page()? };
        p.command(1, &[]); // riparte da zero
        let mut s = [0u32; 132];
        (s[0], s[1]) = (1, 1);
        for (i, a) in [(2, p.state.phys), (4, p.req.phys), (68, p.cmp.phys)] {
            (s[i], s[i + 1]) = ((a >> 12) as u32, (a >> 44) as u32);
        }
        p.command(3, &s);
        if rd(regs + 8) != 0 {
            return Err("il controller non accetta le code");
        }
        wr(regs + 0x2010, 0); // niente interrupt
        Ok(Box::new(p))
    }
    fn command(&self, c: u32, data: &[u32]) {
        wr(self.regs, c);
        for v in data {
            wr(self.regs + 4, *v);
        }
    }
}

impl Hba for Pvscsi {
    fn name(&self) -> &'static str {
        "SCSI (VMware)"
    }
    fn targets(&self) -> core::ops::Range<u8> {
        0..16
    }
    fn exec(&mut self, target: u8, cdb: &[u8], buf: u64, len: usize, dir: Dir) -> Result<u8, &'static str> {
        let prod = self.state.get32(0);
        let n = 1usize << (self.state.get32(8) & 31).min(5);
        let mut r = [0u8; 128];
        r[0..8].copy_from_slice(&1u64.to_le_bytes());
        r[8..16].copy_from_slice(&if len > 0 { buf } else { 0 }.to_le_bytes());
        r[16..24].copy_from_slice(&(len as u64).to_le_bytes());
        r[24..32].copy_from_slice(&self.sense.phys.to_le_bytes());
        r[32..36].copy_from_slice(&96u32.to_le_bytes());
        r[36..40].copy_from_slice(&match dir { Dir::None => 4u32, Dir::In => 8, Dir::Out => 16 }.to_le_bytes());
        r[40..40 + cdb.len()].copy_from_slice(cdb);
        r[56] = cdb.len() as u8;
        r[65] = 0x20;
        r[67] = target;
        self.req.put((prod as usize % n) * 128, &r);
        fence(Ordering::SeqCst);
        self.state.put32(0, prod.wrapping_add(1));
        fence(Ordering::SeqCst);
        wr(self.regs + if len > 512 { 0x4018 } else { 0x3014 }, 0);
        let cons = self.state.get32(16);
        if !until(20_000, || self.state.get32(12) != cons) {
            return Err(SILENT);
        }
        fence(Ordering::SeqCst);
        let m = 1usize << (self.state.get32(20) & 31).min(7);
        let e = (cons as usize % m) * 32;
        let (host, scsi) = (self.cmp.get16(e + 20), self.cmp.get16(e + 22));
        self.state.put32(16, cons.wrapping_add(1));
        wr(self.regs + 0x100C, rd(self.regs + 0x100C));
        match host {
            0 | 0x0A | 0x0B | 0x0C => Ok(scsi as u8),
            _ if scsi != 0 => Ok(scsi as u8),
            _ => Err("nessun disco"),
        }
    }
}

// ---------------- LSI Fusion-MPT ----------------

struct Mpt {
    regs: u64,
    frame: Page, // richiesta, sense (a 0x200), risposte (da 0x400)
    sas: bool,
}
const MPT_REPLY: usize = 0x400;

impl Mpt {
    fn new(d: &pci::Device) -> Result<Box<dyn Hba>, &'static str> {
        pci::enable_bus_master(d);
        let regs = memory_bar(d).and_then(|b| paging::map_mmio(b, 0x100)).ok_or("registri non trovati")?;
        let m = Mpt { regs, frame: Page::new().ok_or("memoria esaurita")?, sas: d.device >= 0x50 };
        wr(regs + 0x34, 0x9); // niente interrupt
        if rd(regs) >> 28 != 1 {
            wr(regs, 0x40 << 24); // riparte: il BIOS potrebbe averlo gia' usato
            if !until(15_000, || rd(regs) >> 28 == 1) {
                return Err("il controller non e' pronto");
            }
        }
        // Presentazione, una parola alla volta attraverso il "campanello".
        let high = (m.frame.phys >> 32) as u32;
        let init: [u32; 6] = [0x0200_0004, 0x0001_1000, 0, 128, high, high];
        m.handshake(&init)?;
        if !until(10_000, || rd(regs) >> 28 == 2) {
            return Err("il controller non parte");
        }
        for i in 0..4 {
            wr(regs + 0x44, m.frame.phys as u32 + (MPT_REPLY + i * 128) as u32);
        }
        // Accende la porta (sulle schede SAS serve per vedere i dischi).
        m.frame.clear(0, 0x80);
        m.frame.put32(0, 0x0600_0000);
        m.frame.put32(8, 1);
        let _ = m.send(10_000);
        Ok(Box::new(m))
    }

    fn handshake(&self, msg: &[u32]) -> Result<(), &'static str> {
        let r = self.regs;
        let ack = || if until(5_000, || rd(r + 0x30) & 1 << 31 == 0) { Ok(()) } else { Err(SILENT) };
        let word = || {
            if !until(10_000, || rd(r + 0x30) & 1 != 0) {
                return Err(SILENT);
            }
            let v = rd(r) as u16;
            wr(r + 0x30, 0);
            Ok(v)
        };
        wr(r + 0x30, 0);
        wr(r, 0x42 << 24 | (msg.len() as u32) << 16);
        if !until(5_000, || rd(r + 0x30) & 1 != 0) {
            return Err(SILENT);
        }
        wr(r + 0x30, 0);
        ack()?;
        for v in msg {
            wr(r, *v);
            ack()?;
        }
        let mut reply = [0u16; 32];
        reply[0] = word()?;
        reply[1] = word()?;
        let n = (reply[1] as usize & 0xFF) * 2;
        for i in 2..n {
            let v = word()?;
            if i < 32 {
                reply[i] = v;
            }
        }
        until(1_000, || rd(r + 0x30) & 1 != 0);
        wr(r + 0x30, 0);
        if reply[7] & 0x7FFF != 0 { Err("il controller rifiuta la presentazione") } else { Ok(()) }
    }

    /// Manda la richiesta preparata nella pagina e aspetta: None = riuscita, altrimenti (stato del controller, stato SCSI).
    fn send(&self, ms: u64) -> Result<Option<(u16, u8)>, &'static str> {
        fence(Ordering::SeqCst);
        wr(self.regs + 0x40, self.frame.phys as u32);
        let mut v = u32::MAX;
        let end = until(ms, || {
            v = rd(self.regs + 0x44);
            v != u32::MAX
        });
        if !end {
            return Err(SILENT);
        }
        fence(Ordering::SeqCst);
        if v >> 31 == 0 {
            return Ok(None);
        }
        let phys = v << 1;
        let o = (phys & 0xFFF) as usize;
        let r = (self.frame.get16(o + 14) & 0x7FFF, self.frame.get8(o + 12));
        wr(self.regs + 0x44, phys);
        Ok(Some(r))
    }
}

impl Hba for Mpt {
    fn name(&self) -> &'static str {
        if self.sas { "SAS (LSI)" } else { "SCSI (LSI)" }
    }
    fn targets(&self) -> core::ops::Range<u8> {
        0..16
    }
    fn exec(&mut self, target: u8, cdb: &[u8], buf: u64, len: usize, dir: Dir) -> Result<u8, &'static str> {
        if !self.sas && target == 7 {
            return Err("e' il controller");
        }
        let f = &self.frame;
        f.clear(0, 0x80);
        f.put(0, &[target, 0, 0, 0, cdb.len() as u8, 96, 0, 0]);
        f.put32(8, 1);
        f.put32(20, match dir { Dir::None => 0, Dir::In => 0x0200_0000, Dir::Out => 0x0100_0000 });
        f.put(24, cdb);
        f.put32(40, len as u32);
        f.put32(44, f.phys as u32 + 0x200);
        // Un solo blocco di dati, indirizzo da 64 bit.
        f.put32(48, (if dir == Dir::Out { 0xD700_0000 } else { 0xD300_0000 }) | len as u32);
        f.put32(52, buf as u32);
        f.put32(56, (buf >> 32) as u32);
        match self.send(20_000)? {
            None => Ok(0),
            Some((0 | 0x45 | 0x40, s)) => Ok(s),
            Some((_, s)) if s != 0 => Ok(s),
            Some(_) => Err("nessun disco"),
        }
    }
}

// ---------------- LSI MegaRAID SAS ----------------

struct Mega {
    regs: u64,
    /// Dalla seconda generazione la coda dei comandi ha registri diversi.
    second: bool,
    frame: Page,
}

impl Mega {
    fn new(d: &pci::Device) -> Result<Box<dyn Hba>, &'static str> {
        pci::enable_bus_master(d);
        let regs = memory_bar(d).and_then(|b| paging::map_mmio(b, 0x100)).ok_or("registri non trovati")?;
        let m = Mega { regs, second: !matches!(d.device, 0x60 | 0x7C), frame: Page::new().ok_or("memoria esaurita")? };
        if m.frame.phys >> 32 != 0 {
            return Err("memoria oltre i 4 GB");
        }
        wr(regs + 0x34, u32::MAX); // niente interrupt
        let state = || rd(regs + 0xB0) >> 28;
        let mut asked = 0;
        let ok = until(30_000, || {
            let s = state();
            if s != asked {
                asked = s;
                match s {
                    6 => wr(regs + 0x20, 0x08), // aspetta un saluto
                    8 => wr(regs + 0x20, 0x10), // aspetta conferma dal BIOS
                    0xC => wr(regs + 0x20, 0x07), // gia' in uso: torna pronto
                    _ => {}
                }
            }
            s == 0xB
        });
        if ok { Ok(Box::new(m)) } else { Err("il controller non e' pronto") }
    }
}

impl Hba for Mega {
    fn name(&self) -> &'static str {
        "SAS (MegaRAID)"
    }
    fn targets(&self) -> core::ops::Range<u8> {
        0..64
    }
    fn exec(&mut self, target: u8, cdb: &[u8], buf: u64, len: usize, dir: Dir) -> Result<u8, &'static str> {
        let f = &self.frame;
        f.clear(0, 0x80);
        f.put(0, &[3, 0, 0xFF, 0, target, 0, cdb.len() as u8, (len > 0) as u8]);
        f.put32(8, 1);
        let flags: u16 = 3 | match dir { Dir::None => 0, Dir::Out => 8, Dir::In => 0x10 };
        f.put(16, &flags.to_le_bytes());
        f.put32(20, len as u32);
        f.put(32, cdb);
        f.put32(48, buf as u32);
        f.put32(52, (buf >> 32) as u32);
        f.put32(56, len as u32);
        fence(Ordering::SeqCst);
        if self.second {
            wr(self.regs + 0xC4, 0);
            wr(self.regs + 0xC0, f.phys as u32 | 1);
        } else {
            wr(self.regs + 0x40, f.phys as u32 | 1);
        }
        if !until(20_000, || f.get8(2) != 0xFF) {
            return Err(SILENT);
        }
        match (f.get8(2), f.get8(3)) {
            (0, s) => Ok(s),
            (0x2D, s) if s != 0 => Ok(s),
            _ => Err("nessun disco"),
        }
    }
}
