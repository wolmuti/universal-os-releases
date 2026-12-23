//! Dischi e lettori CD: elenco comune e driver IDE/ATA in modalita' PIO (porte classiche).
//! I dischi SATA passano dal driver `ahci`.

use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;
use x86_64::instructions::port::Port;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Ata,
    Atapi,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bus {
    Ide { base: u16, ctrl: u16, slave: bool },
    Ahci(usize),
}

#[derive(Clone, Debug)]
pub struct Drive {
    pub id: usize,
    pub bus: Bus,
    pub kind: Kind,
    pub model: String,
    pub sectors: u64, // settori da 512 byte (ATA)
    pub lba48: bool,
}

pub static DRIVES: Mutex<Vec<Drive>> = Mutex::new(Vec::new());

const DATA: u16 = 0;
const ERROR: u16 = 1;
const COUNT: u16 = 2;
const LBA0: u16 = 3;
const LBA1: u16 = 4;
const LBA2: u16 = 5;
const DEVSEL: u16 = 6;
const STATUS: u16 = 7;
const BSY: u8 = 0x80;
const DRQ: u8 = 0x08;
const ERR: u8 = 0x01;
const DF: u8 = 0x20;

fn inb(p: u16) -> u8 {
    unsafe { Port::<u8>::new(p).read() }
}
fn outb(p: u16, v: u8) {
    unsafe { Port::<u8>::new(p).write(v) }
}
fn inw(p: u16) -> u16 {
    unsafe { Port::<u16>::new(p).read() }
}

fn delay400(ctrl: u16) {
    for _ in 0..4 {
        inb(ctrl);
    }
}

fn wait_not_busy(base: u16) -> Result<u8, &'static str> {
    for _ in 0..5_000_000 {
        let s = inb(base + STATUS);
        if s & BSY == 0 {
            return Ok(s);
        }
    }
    Err("disco non risponde (timeout)")
}

fn wait_drq(base: u16) -> Result<(), &'static str> {
    for _ in 0..5_000_000 {
        let s = inb(base + STATUS);
        if s & BSY != 0 {
            continue;
        }
        if s & DF != 0 {
            return Err("guasto del dispositivo (DF)");
        }
        if s & ERR != 0 {
            let e = inb(base + ERROR);
            return Err(if e & 0x04 != 0 {
                "comando rifiutato dal disco (ABRT)"
            } else if e & 0x10 != 0 {
                "settore non trovato (IDNF)"
            } else if e & 0x40 != 0 {
                "settore illeggibile (UNC)"
            } else {
                "errore del disco"
            });
        }
        if s & DRQ != 0 {
            return Ok(());
        }
    }
    Err("disco non risponde (timeout)")
}

pub fn ident_string(words: &[u16]) -> String {
    let mut s = String::new();
    for w in words {
        for b in [(w >> 8) as u8, *w as u8] {
            if b.is_ascii_graphic() || b == b' ' {
                s.push(b as char);
            }
        }
    }
    String::from(s.trim())
}

fn probe(base: u16, ctrl: u16, slave: bool) -> Option<(Kind, String, u64, bool)> {
    outb(ctrl, 0x02); // niente interrupt: lavoriamo a polling
    outb(base + DEVSEL, if slave { 0xB0 } else { 0xA0 });
    delay400(ctrl);
    if inb(base + STATUS) == 0xFF {
        return None; // canale vuoto
    }
    outb(base + COUNT, 0);
    outb(base + LBA0, 0);
    outb(base + LBA1, 0);
    outb(base + LBA2, 0);
    outb(base + STATUS, 0xEC); // IDENTIFY
    delay400(ctrl);
    if inb(base + STATUS) == 0 {
        return None;
    }
    let _ = wait_not_busy(base).ok()?;
    let (m, h) = (inb(base + LBA1), inb(base + LBA2));
    let kind = if m == 0x14 && h == 0xEB || m == 0x69 && h == 0x96 {
        outb(base + STATUS, 0xA1); // IDENTIFY PACKET DEVICE
        delay400(ctrl);
        Kind::Atapi
    } else if m == 0 && h == 0 {
        Kind::Ata
    } else {
        return None;
    };
    wait_drq(base).ok()?;
    let mut id = [0u16; 256];
    for w in id.iter_mut() {
        *w = inw(base + DATA);
    }
    let model = ident_string(&id[27..47]);
    // LBA48 solo se il disco lo dichiara supportato (parola 83) e attivo (parola 86).
    let lba48 = kind == Kind::Ata && (id[83] & (1 << 10)) != 0 && (id[86] & (1 << 10)) != 0;
    let sectors = match kind {
        Kind::Ata => {
            let n48 = id[100] as u64 | (id[101] as u64) << 16 | (id[102] as u64) << 32 | (id[103] as u64) << 48;
            let n28 = id[60] as u64 | (id[61] as u64) << 16;
            if lba48 && n48 > 0 { n48 } else { n28 }
        }
        Kind::Atapi => 0,
    };
    Some((kind, model, sectors, lba48))
}

pub fn init() -> usize {
    let mut list = Vec::new();
    for (base, ctrl) in [(0x1F0u16, 0x3F6u16), (0x170, 0x376)] {
        for slave in [false, true] {
            if let Some((kind, model, sectors, lba48)) = probe(base, ctrl, slave) {
                list.push(Drive { id: list.len(), bus: Bus::Ide { base, ctrl, slave }, kind, model, sectors, lba48 });
            }
        }
    }
    crate::ahci::init(&mut list);
    let n = list.len();
    *DRIVES.lock() = list;
    n
}

pub fn drive(id: usize) -> Option<Drive> {
    DRIVES.lock().get(id).cloned()
}

pub fn first(kind: Kind) -> Option<Drive> {
    DRIVES.lock().iter().find(|d| d.kind == kind).cloned()
}

/// LBA28 (comandi classici, supportati da tutti i dischi IDE, VMware compreso) quando
/// l'indirizzo ci sta; LBA48 solo oltre i 128 GiB e solo se il disco lo supporta.
fn use_lba48(d: &Drive, lba: u64, count: u16) -> Result<bool, &'static str> {
    if lba + count as u64 <= 0x0FFF_FFFF && count <= 256 {
        Ok(false)
    } else if d.lba48 {
        Ok(true)
    } else {
        Err("indirizzo oltre il limite LBA28 e il disco non supporta LBA48")
    }
}

/// Blocco del canale IDE: due core non devono parlargli insieme.
static CHANNEL: Mutex<()> = Mutex::new(());

struct Ide {
    base: u16,
    ctrl: u16,
    slave: bool,
}

/// Trasferisce parole da 16 bit con una sola istruzione (molto piu' veloce in macchina virtuale).
fn insw(p: u16, b: &mut [u8]) {
    unsafe { core::arch::asm!("rep insw", in("dx") p, inout("rdi") b.as_mut_ptr() => _, inout("rcx") b.len() / 2 => _, options(nostack, preserves_flags)) };
}
fn outsw(p: u16, b: &[u8]) {
    unsafe { core::arch::asm!("rep outsw", in("dx") p, inout("rsi") b.as_ptr() => _, inout("rcx") b.len() / 2 => _, options(nostack, preserves_flags)) };
}

fn select_lba28(d: &Ide, lba: u64, count: u16) {
    let base = d.base;
    outb(base + DEVSEL, 0xE0 | if d.slave { 0x10 } else { 0 } | ((lba >> 24) & 0x0F) as u8);
    delay400(d.ctrl);
    outb(base + ERROR, 0);
    outb(base + COUNT, count as u8); // 0 = 256 settori
    outb(base + LBA0, lba as u8);
    outb(base + LBA1, (lba >> 8) as u8);
    outb(base + LBA2, (lba >> 16) as u8);
}

fn select_lba(d: &Ide, lba: u64, count: u16) {
    let base = d.base;
    outb(base + DEVSEL, if d.slave { 0x50 } else { 0x40 }); // LBA
    delay400(d.ctrl);
    outb(base + ERROR, 0);
    // LBA48: prima i byte alti, poi quelli bassi.
    outb(base + COUNT, (count >> 8) as u8);
    outb(base + LBA0, (lba >> 24) as u8);
    outb(base + LBA1, (lba >> 32) as u8);
    outb(base + LBA2, (lba >> 40) as u8);
    outb(base + COUNT, count as u8);
    outb(base + LBA0, lba as u8);
    outb(base + LBA1, (lba >> 8) as u8);
    outb(base + LBA2, (lba >> 16) as u8);
}

/// Legge `buf.len() / 512` settori (a blocchi di 64).
pub fn read(d: &Drive, mut lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
    if d.kind != Kind::Ata {
        return Err("non e' un disco");
    }
    let io = match d.bus {
        Bus::Ide { base, ctrl, slave } => Ide { base, ctrl, slave },
        Bus::Ahci(i) => return crate::ahci::read(d, i, lba, buf),
    };
    let _g = CHANNEL.lock();
    for chunk in buf.chunks_mut(64 * 512) {
        let n = (chunk.len() / 512) as u16;
        x86_64::instructions::interrupts::without_interrupts(|| -> Result<(), &'static str> {
            wait_not_busy(io.base)?;
            if use_lba48(d, lba, n)? {
                select_lba(&io, lba, n);
                outb(io.base + STATUS, 0x24); // READ SECTORS EXT
            } else {
                select_lba28(&io, lba, n);
                outb(io.base + STATUS, 0x20); // READ SECTORS
            }
            for s in 0..n as usize {
                wait_drq(io.base)?;
                insw(io.base + DATA, &mut chunk[s * 512..s * 512 + 512]);
            }
            Ok(())
        })?;
        lba += n as u64;
    }
    Ok(())
}

pub fn write(d: &Drive, mut lba: u64, buf: &[u8]) -> Result<(), &'static str> {
    if d.kind != Kind::Ata {
        return Err("non e' un disco");
    }
    let io = match d.bus {
        Bus::Ide { base, ctrl, slave } => Ide { base, ctrl, slave },
        Bus::Ahci(i) => return crate::ahci::write(d, i, lba, buf),
    };
    let _g = CHANNEL.lock();
    for chunk in buf.chunks(64 * 512) {
        let n = (chunk.len() / 512) as u16;
        x86_64::instructions::interrupts::without_interrupts(|| -> Result<(), &'static str> {
            wait_not_busy(io.base)?;
            let ext = use_lba48(d, lba, n)?;
            if ext {
                select_lba(&io, lba, n);
                outb(io.base + STATUS, 0x34); // WRITE SECTORS EXT
            } else {
                select_lba28(&io, lba, n);
                outb(io.base + STATUS, 0x30); // WRITE SECTORS
            }
            for s in 0..n as usize {
                wait_drq(io.base)?;
                outsw(io.base + DATA, &chunk[s * 512..s * 512 + 512]);
            }
            // Fine dell'ultimo settore, poi svuota la cache del disco.
            let st = wait_not_busy(io.base)?;
            if st & (ERR | DF) != 0 {
                return Err("errore del disco in scrittura");
            }
            outb(io.base + STATUS, if ext { 0xEA } else { 0xE7 }); // FLUSH CACHE (EXT)
            wait_not_busy(io.base)?;
            Ok(())
        })?;
        lba += n as u64;
    }
    Ok(())
}

/// Legge settori da 2048 byte da un lettore CD ATAPI, molti per comando.
pub fn read_cd(d: &Drive, lba: u32, buf: &mut [u8]) -> Result<(), &'static str> {
    if d.kind != Kind::Atapi {
        return Err("non e' un lettore CD");
    }
    let (base, ctrl, slave) = match d.bus {
        Bus::Ide { base, ctrl, slave } => (base, ctrl, slave),
        Bus::Ahci(i) => return crate::ahci::read_cd(i, lba, buf),
    };
    let _g = CHANNEL.lock();
    let mut l = lba;
    for chunk in buf.chunks_mut(32 * 2048) {
        let n = chunk.len().div_ceil(2048) as u32;
        x86_64::instructions::interrupts::without_interrupts(|| -> Result<(), &'static str> {
            wait_not_busy(base)?;
            outb(base + DEVSEL, if slave { 0xB0 } else { 0xA0 });
            delay400(ctrl);
            outb(base + ERROR, 0); // PIO
            outb(base + LBA1, 0x00);
            outb(base + LBA2, 0x08); // 2048 byte per trasferimento
            outb(base + STATUS, 0xA0); // PACKET
            wait_drq(base)?;
            let (a, c) = (l.to_be_bytes(), n.to_be_bytes());
            outsw(base + DATA, &[0xA8, 0, a[0], a[1], a[2], a[3], c[0], c[1], c[2], c[3], 0, 0]);
            let mut o = 0;
            while o < chunk.len() {
                wait_drq(base)?;
                let bytes = (inb(base + LBA1) as usize | (inb(base + LBA2) as usize) << 8).min(chunk.len() - o) & !1;
                if bytes == 0 {
                    return Err("il lettore CD non manda dati");
                }
                insw(base + DATA, &mut chunk[o..o + bytes]);
                o += bytes;
            }
            wait_not_busy(base)?;
            Ok(())
        })?;
        l += n;
    }
    Ok(())
}
