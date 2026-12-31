//! Driver SATA (AHCI): dischi ATA e lettori CD ATAPI, con DMA.

use crate::ide::{Bus, Drive, Kind};
use crate::{memory, paging, pci, time};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use spin::Mutex;

/// Memoria di appoggio per i trasferimenti: 128 KiB contigui.
const BOUNCE_ORDER: usize = 5;
const BOUNCE: usize = 4096 << BOUNCE_ORDER;

struct Port {
    regs: u64,
    list: u64,  // tabella dei comandi (fisico)
    table: u64, // descrizione del comando 0 (fisico)
    buf: u64,
}
static PORTS: Mutex<Vec<Port>> = Mutex::new(Vec::new());

fn rd(a: u64) -> u32 {
    unsafe { read_volatile(a as *const u32) }
}
fn wr(a: u64, v: u32) {
    unsafe { write_volatile(a as *mut u32, v) }
}
fn until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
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

const CLB: u64 = 0x00;
const FB: u64 = 0x08;
const IS: u64 = 0x10;
const CMD: u64 = 0x18;
const TFD: u64 = 0x20;
const SIG: u64 = 0x24;
const SSTS: u64 = 0x28;
const SCTL: u64 = 0x2C;
const SERR: u64 = 0x30;
const CI: u64 = 0x38;

/// I controller Intel in modalita' RAID (RST) hanno gli stessi registri di quelli AHCI.
fn intel_raid(d: &pci::Device) -> bool {
    d.class == 1 && d.subclass == 4 && d.vendor == 0x8086 && matches!(d.device, 0x2822 | 0x2826 | 0x2827 | 0x282A | 0x282F)
}

/// Il disco fa parte di un vero RAID? Intel lo segna nel penultimo settore: da solo non va toccato.
fn raid_member(x: &Drive) -> bool {
    let mut b = [0u8; 512];
    x.kind == Kind::Ata && x.sectors > 2 && crate::ide::read(x, x.sectors - 2, &mut b).is_ok() && b.starts_with(b"Intel Raid ISM Cfg Sig")
}

/// Cerca i controller e aggiunge i dischi trovati alla lista.
pub fn init(list: &mut Vec<Drive>) {
    for d in pci::scan().iter().filter(|d| d.class == 1 && d.subclass == 6 || intel_raid(d)) {
        let Some(bar) = pci::bar_mem(d, 5) else { continue };
        pci::enable_bus_master(d);
        let Some(hba) = paging::map_mmio(bar, 0x1100) else { continue };
        // Passaggio di consegne dal BIOS, se previsto.
        if rd(hba + 0x24) & 1 != 0 {
            wr(hba + 0x28, rd(hba + 0x28) | 2);
            until(50, || rd(hba + 0x28) & 1 == 0);
        }
        wr(hba + 4, rd(hba + 4) | 1 << 31);
        wr(hba + 4, rd(hba + 4) & !2); // niente interrupt: si lavora a controllo diretto
        let pi = rd(hba + 0x0C);
        for i in 0..32u64 {
            if pi >> i & 1 != 0 {
                if let Some(x) = port(hba + 0x100 + i * 0x80, list.len()) {
                    if raid_member(&x) {
                        crate::serial_log(format_args!("[ahci] {}: fa parte di un RAID Intel, non lo uso", x.model));
                        continue;
                    }
                    list.push(x);
                }
            }
        }
    }
}

fn port(r: u64, id: usize) -> Option<Drive> {
    // Spegne il motore dei comandi prima di cambiare le tabelle.
    wr(r + CMD, rd(r + CMD) & !1);
    until(500, || rd(r + CMD) & 1 << 15 == 0);
    wr(r + CMD, rd(r + CMD) & !(1 << 4));
    until(500, || rd(r + CMD) & 1 << 14 == 0);
    wr(r + CMD, rd(r + CMD) | 2 | 4); // accende la porta
    if !until(30, || rd(r + SSTS) & 0xF == 3) {
        wr(r + SCTL, rd(r + SCTL) & !0xF | 1);
        until(2, || false);
        wr(r + SCTL, rd(r + SCTL) & !0xF);
        if !until(100, || rd(r + SSTS) & 0xF == 3) {
            return None;
        }
    }
    wr(r + SERR, u32::MAX);
    let page = memory::alloc_zeroed()?; // 1 KiB comandi, 256 byte risposte, poi la tabella
    let buf = memory::alloc_order(BOUNCE_ORDER)?;
    let p = Port { regs: r, list: page, table: page + 0x800, buf };
    wr(r + CLB, page as u32);
    wr(r + CLB + 4, (page >> 32) as u32);
    wr(r + FB, page as u32 + 0x400);
    wr(r + FB + 4, (page >> 32) as u32);
    wr(r + IS, u32::MAX);
    wr(r + 0x14, 0);
    wr(r + CMD, rd(r + CMD) | 1 << 4);
    until(3000, || rd(r + TFD) & 0x88 == 0);
    wr(r + CMD, rd(r + CMD) | 1);
    let kind = if rd(r + SIG) == 0xEB14_0101 { Kind::Atapi } else { Kind::Ata };
    let mut idb = [0u8; 512];
    let mut fis = [0u8; 20];
    fis[2] = if kind == Kind::Atapi { 0xA1 } else { 0xEC };
    p.run(&mut fis, None, 512, false).ok()?;
    unsafe { core::ptr::copy_nonoverlapping(paging::phys_to_virt(p.buf), idb.as_mut_ptr(), 512) };
    let w = |i: usize| u16::from_le_bytes([idb[i * 2], idb[i * 2 + 1]]);
    let words: Vec<u16> = (27..47).map(w).collect();
    let n48 = w(100) as u64 | (w(101) as u64) << 16 | (w(102) as u64) << 32 | (w(103) as u64) << 48;
    let n28 = w(60) as u64 | (w(61) as u64) << 16;
    let lba48 = w(83) & 1 << 10 != 0;
    let mut l = PORTS.lock();
    l.push(p);
    Some(Drive {
        id,
        bus: Bus::Ahci(l.len() - 1),
        kind,
        model: crate::ide::ident_string(&words),
        sectors: if kind == Kind::Atapi { 0 } else if lba48 && n48 > 0 { n48 } else { n28 },
        lba48,
        block: 512,
        usb: None,
    })
}

impl Port {
    /// Esegue un comando con i dati nella memoria di appoggio.
    fn run(&self, fis: &mut [u8; 20], packet: Option<&[u8; 12]>, len: usize, write: bool) -> Result<(), &'static str> {
        let r = self.regs;
        if !until(5000, || rd(r + TFD) & 0x88 == 0) {
            return Err("il disco SATA non risponde");
        }
        fis[0] = 0x27;
        fis[1] = 0x80;
        unsafe {
            let h = paging::phys_to_virt(self.list) as *mut u32;
            let t = paging::phys_to_virt(self.table);
            core::ptr::copy_nonoverlapping(fis.as_ptr(), t, 20);
            if let Some(p) = packet {
                core::ptr::write_bytes(t.add(0x40), 0, 16);
                core::ptr::copy_nonoverlapping(p.as_ptr(), t.add(0x40), 12);
            }
            let prd = t.add(0x80) as *mut u32;
            write_volatile(prd, self.buf as u32);
            write_volatile(prd.add(1), (self.buf >> 32) as u32);
            write_volatile(prd.add(2), 0);
            write_volatile(prd.add(3), len.max(2) as u32 - 1);
            write_volatile(h, 5 | (packet.is_some() as u32) << 5 | (write as u32) << 6 | ((len > 0) as u32) << 16);
            write_volatile(h.add(1), 0);
            write_volatile(h.add(2), self.table as u32);
            write_volatile(h.add(3), (self.table >> 32) as u32);
        }
        wr(r + IS, u32::MAX);
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        wr(r + CI, 1);
        let done = until(20_000, || rd(r + CI) & 1 == 0 || rd(r + IS) & 1 << 30 != 0);
        if !done || rd(r + IS) & 1 << 30 != 0 || rd(r + TFD) & 0x21 != 0 {
            // Riavvia la porta: un errore blocca i comandi successivi.
            wr(r + CMD, rd(r + CMD) & !1);
            until(500, || rd(r + CMD) & 1 << 15 == 0);
            wr(r + SERR, u32::MAX);
            wr(r + IS, u32::MAX);
            wr(r + CMD, rd(r + CMD) | 1);
            return Err(if done { "errore del disco SATA" } else { "il disco SATA non risponde" });
        }
        Ok(())
    }

    fn rw(&self, lba: u64, n: usize, write: bool, ext: bool) -> Result<(), &'static str> {
        let mut f = [0u8; 20];
        f[2] = match (write, ext) {
            (false, true) => 0x25,
            (true, true) => 0x35,
            (false, false) => 0xC8,
            (true, false) => 0xCA,
        };
        let b = lba.to_le_bytes();
        f[4..7].copy_from_slice(&b[..3]);
        f[7] = 0x40;
        if ext {
            f[8..11].copy_from_slice(&b[3..6]);
        } else {
            f[7] |= b[3] & 0xF;
        }
        f[12] = n as u8;
        f[13] = (n >> 8) as u8;
        self.run(&mut f, None, n * 512, write)
    }
}

fn with<T>(i: usize, f: impl FnOnce(&Port) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&PORTS.lock()[i]))
}

pub fn read(d: &Drive, i: usize, mut lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
    for c in buf.chunks_mut(BOUNCE) {
        with(i, |p| {
            p.rw(lba, c.len() / 512, false, d.lba48)?;
            unsafe { core::ptr::copy_nonoverlapping(paging::phys_to_virt(p.buf), c.as_mut_ptr(), c.len()) };
            Ok::<(), &'static str>(())
        })?;
        lba += (c.len() / 512) as u64;
    }
    Ok(())
}

pub fn write(d: &Drive, i: usize, mut lba: u64, buf: &[u8]) -> Result<(), &'static str> {
    for c in buf.chunks(BOUNCE) {
        with(i, |p| {
            unsafe { core::ptr::copy_nonoverlapping(c.as_ptr(), paging::phys_to_virt(p.buf), c.len()) };
            p.rw(lba, c.len() / 512, true, d.lba48)
        })?;
        lba += (c.len() / 512) as u64;
    }
    with(i, |p| {
        let mut f = [0u8; 20];
        f[2] = if d.lba48 { 0xEA } else { 0xE7 };
        p.run(&mut f, None, 0, false)
    })
}

pub fn read_cd(i: usize, mut lba: u32, buf: &mut [u8]) -> Result<(), &'static str> {
    for c in buf.chunks_mut(BOUNCE / 2) {
        let n = c.len().div_ceil(2048) as u32;
        let mut r = Err("");
        // Dopo l'inserimento del disco il primo comando fallisce sempre ("unit attention").
        for _ in 0..3 {
            r = with(i, |p| {
                let mut f = [0u8; 20];
                f[2] = 0xA0;
                f[3] = 1; // DMA
                let l = lba.to_be_bytes();
                let s = n.to_be_bytes();
                let pkt = [0xA8, 0, l[0], l[1], l[2], l[3], s[0], s[1], s[2], s[3], 0, 0];
                p.run(&mut f, Some(&pkt), n as usize * 2048, false)?;
                unsafe { core::ptr::copy_nonoverlapping(paging::phys_to_virt(p.buf), c.as_mut_ptr(), c.len()) };
                Ok(())
            });
            if r.is_ok() {
                break;
            }
        }
        r?;
        lba += n;
    }
    Ok(())
}
