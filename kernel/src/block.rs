//! Dispositivi a blocchi da 512 byte: partizioni, file su CD, file sparsi su un disco, dischi in RAM.

use crate::ide::{self, Drive};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

pub trait BlockDev: Send + Sync {
    fn sectors(&self) -> u64;
    fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str>;
    fn write(&self, lba: u64, buf: &[u8]) -> Result<(), &'static str>;
    /// Quanto ci sta davvero, per i dischi che crescono man mano.
    fn spare(&self) -> Option<u64> {
        None
    }
}

pub struct Partition {
    pub drive: Drive,
    pub start: u64,
    pub count: u64,
}

impl BlockDev for Partition {
    fn sectors(&self) -> u64 {
        self.count
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        if lba + (buf.len() / 512) as u64 > self.count {
            return Err("lettura oltre la fine della partizione");
        }
        ide::read(&self.drive, self.start + lba, buf)
    }
    fn write(&self, lba: u64, buf: &[u8]) -> Result<(), &'static str> {
        if lba + (buf.len() / 512) as u64 > self.count {
            return Err("scrittura oltre la fine della partizione");
        }
        ide::write(&self.drive, self.start + lba, buf)
    }
}

/// Un pezzo di un altro dispositivo.
pub struct Area {
    pub dev: Arc<dyn BlockDev>,
    pub start: u64,
    pub count: u64,
}

impl BlockDev for Area {
    fn sectors(&self) -> u64 {
        self.count
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        if lba + (buf.len() / 512) as u64 > self.count {
            return Err("lettura oltre la fine della partizione");
        }
        self.dev.read(self.start + lba, buf)
    }
    fn write(&self, lba: u64, buf: &[u8]) -> Result<(), &'static str> {
        if lba + (buf.len() / 512) as u64 > self.count {
            return Err("scrittura oltre la fine della partizione");
        }
        self.dev.write(self.start + lba, buf)
    }
}

/// File su un CD (settori da 2048 byte) visto come dispositivo da 512.
pub struct CdFile {
    pub drive: Drive,
    pub lba: u32,
    pub size: u64,
}

impl BlockDev for CdFile {
    fn sectors(&self) -> u64 {
        self.size.div_ceil(2048) * 4
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        if lba + (buf.len() / 512) as u64 > self.sectors() {
            return Err("lettura oltre la fine del file");
        }
        if lba % 4 == 0 && buf.len() % 2048 == 0 {
            return ide::read_cd(&self.drive, self.lba + (lba / 4) as u32, buf);
        }
        let (s, e) = (lba / 4, (lba + (buf.len() / 512) as u64).div_ceil(4));
        let mut t = vec![0u8; (e - s) as usize * 2048];
        ide::read_cd(&self.drive, self.lba + s as u32, &mut t)?;
        let o = (lba % 4) as usize * 512;
        buf.copy_from_slice(&t[o..o + buf.len()]);
        Ok(())
    }
    fn write(&self, _lba: u64, _buf: &[u8]) -> Result<(), &'static str> {
        Err("il CD e' di sola lettura")
    }
}

/// Un tratto di un altro dispositivo.
pub struct Slice {
    pub dev: Arc<dyn BlockDev>,
    pub start: u64,
    pub count: u64,
}

impl BlockDev for Slice {
    fn sectors(&self) -> u64 {
        self.count
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        if lba + (buf.len() / 512) as u64 > self.count {
            return Err("lettura oltre la fine del file");
        }
        self.dev.read(self.start + lba, buf)
    }
    fn write(&self, _lba: u64, _buf: &[u8]) -> Result<(), &'static str> {
        Err("sola lettura")
    }
}

/// File sparso in piu' tratti di un altro dispositivo.
pub struct Extents {
    dev: Arc<dyn BlockDev>,
    list: Vec<(u64, u64, u64)>, // (primo settore nel file, settore sul disco, quanti)
    total: u64,
}

impl Extents {
    pub fn new(dev: Arc<dyn BlockDev>, l: &[(u64, u64)]) -> Arc<Extents> {
        let mut o = 0;
        let mut list = Vec::with_capacity(l.len());
        for &(s, n) in l {
            list.push((o, s, n));
            o += n;
        }
        Arc::new(Extents { dev, list, total: o })
    }
}

impl BlockDev for Extents {
    fn sectors(&self) -> u64 {
        self.total
    }
    fn read(&self, mut lba: u64, mut buf: &mut [u8]) -> Result<(), &'static str> {
        while !buf.is_empty() {
            let i = self.list.partition_point(|e| e.0 <= lba);
            let &(o, s, n) = self.list.get(i.wrapping_sub(1)).ok_or("lettura fuori dal file")?;
            if lba >= o + n {
                return Err("lettura oltre la fine del file");
            }
            let k = ((o + n - lba) as usize * 512).min(buf.len());
            let (a, b) = buf.split_at_mut(k);
            self.dev.read(s + lba - o, a)?;
            lba += (k / 512) as u64;
            buf = b;
        }
        Ok(())
    }
    fn write(&self, _lba: u64, _buf: &[u8]) -> Result<(), &'static str> {
        Err("sola lettura")
    }
}

pub struct RamDisk {
    data: Mutex<Vec<u8>>,
}

impl RamDisk {
    pub fn new(bytes: usize) -> Arc<RamDisk> {
        Arc::new(RamDisk { data: Mutex::new(vec![0; bytes]) })
    }
    pub fn from(mut d: Vec<u8>) -> Arc<RamDisk> {
        d.resize(d.len().div_ceil(512) * 512, 0);
        Arc::new(RamDisk { data: Mutex::new(d) })
    }
}

impl BlockDev for RamDisk {
    fn sectors(&self) -> u64 {
        (self.data.lock().len() / 512) as u64
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        let d = self.data.lock();
        let o = lba as usize * 512;
        if o + buf.len() > d.len() {
            return Err("fuori dal disco in RAM");
        }
        buf.copy_from_slice(&d[o..o + buf.len()]);
        Ok(())
    }
    fn write(&self, lba: u64, buf: &[u8]) -> Result<(), &'static str> {
        let mut d = self.data.lock();
        let o = lba as usize * 512;
        if o + buf.len() > d.len() {
            return Err("fuori dal disco in RAM");
        }
        d[o..o + buf.len()].copy_from_slice(buf);
        Ok(())
    }
}

/// Voce della tabella delle partizioni MBR.
#[derive(Clone, Copy, Debug)]
pub struct MbrPart {
    pub kind: u8,
    pub start: u64,
    pub count: u64,
}

pub fn read_mbr(d: &Drive) -> Option<[MbrPart; 4]> {
    let mut s = [0u8; 512];
    ide::read(d, 0, &mut s).ok()?;
    if s[510] != 0x55 || s[511] != 0xAA {
        return None;
    }
    let mut parts = [MbrPart { kind: 0, start: 0, count: 0 }; 4];
    for (i, p) in parts.iter_mut().enumerate() {
        let e = 446 + i * 16;
        p.kind = s[e + 4];
        p.start = u32::from_le_bytes(s[e + 8..e + 12].try_into().unwrap()) as u64;
        p.count = u32::from_le_bytes(s[e + 12..e + 16].try_into().unwrap()) as u64;
    }
    Some(parts)
}

// ---------------- GPT ----------------

/// I tipi di partizione GPT, con i byte nell'ordine del disco.
const ESP: [u8; 16] = [0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B];
const BASIC: [u8; 16] = [0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99, 0xC7];
/// Il nostro: gli altri sistemi non lo conoscono e lo lasciano stare.
pub const OURS: [u8; 16] = *b"UniversalOS\x4A\x90by\x01";

/// Le partizioni di un RAID di Linux.
const LINUX_RAID: [u8; 16] = [0x0F, 0x88, 0x9D, 0xA1, 0xFC, 0x05, 0x3B, 0x4D, 0xA0, 0x06, 0x74, 0x3F, 0x0F, 0x84, 0x91, 0x1E];
/// I nomi delle nostre partizioni: avvio, sistema, dati, programmi.
pub const NAMES: [&str; 4] = ["Avvio", "Universal OS", "Dati", "Programmi"];

pub struct GptPart {
    pub guid: [u8; 16],
    /// Identificativo unico della partizione.
    pub id: [u8; 16],
    pub name: alloc::string::String,
    pub start: u64,
    pub count: u64,
}

pub fn crc32(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }))
}

/// Le partizioni di un disco GPT; se la prima copia della tabella e' rovinata vale quella in fondo.
pub fn read_gpt(d: &Drive) -> Option<Vec<GptPart>> {
    let unit = (d.block as u64 / 512).max(1);
    let at = |lba: u64| -> Option<Vec<GptPart>> {
        let mut h = [0u8; 512];
        ide::read(d, lba, &mut h).ok()?;
        let l = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let len = l(&h, 12) as u32 as usize;
        if h[..8] != *b"EFI PART" || !(92..=512).contains(&len) {
            return None;
        }
        let want = u32::from_le_bytes(h[16..20].try_into().unwrap());
        h[16..20].fill(0);
        let (table, n, size) = (l(&h, 72).checked_mul(unit)?, (l(&h, 80) as u32).min(1024) as usize, (l(&h, 80) >> 32) as usize);
        if crc32(&h[..len]) != want || !(128..=512).contains(&size) || table >= d.sectors {
            return None;
        }
        let mut b = vec![0u8; (n * size).next_multiple_of(512)];
        ide::read(d, table, &mut b).ok()?;
        if crc32(&b[..n * size]) != u32::from_le_bytes(h[88..92].try_into().unwrap()) {
            return None;
        }
        Some(
            b.chunks_exact(size)
                .take(n)
                .map(|e| {
                    let (s, end) = (l(e, 32).saturating_mul(unit), l(e, 40).saturating_add(1).saturating_mul(unit));
                    let ok = e[..16] != [0; 16] && s > 0 && end > s && end <= d.sectors;
                    let name: Vec<u16> = e[56..128].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
                    GptPart { guid: e[..16].try_into().unwrap(), id: e[16..32].try_into().unwrap(), name: alloc::string::String::from_utf16_lossy(&name), start: if ok { s } else { 0 }, count: if ok { end - s } else { 0 } }
                })
                .collect(),
        )
    };
    at(unit).or_else(|| at(d.sectors.checked_sub(unit)?))
}

/// Avvio, sistema, dati e programmi, da una tabella MBR o GPT: le nostre hanno sempre tipo 0x7F.
/// Accanto ad altri sistemi non sono le prime quattro e si riconoscono dal nome.
pub fn read_table(d: &Drive) -> Option<[MbrPart; 4]> {
    let mbr = read_mbr(d)?;
    if mbr[0].kind != 0xEE {
        return Some(mbr);
    }
    let l = read_gpt(d)?;
    let named = |i: usize| l.iter().position(|g| g.count > 0 && g.name == NAMES[i] && (i % 2 == 0 || g.guid == OURS));
    let at = match named(1) {
        Some(sys) => [named(0), Some(sys), named(2), named(3)],
        None => [Some(0), Some(1), Some(2), Some(3)],
    };
    Some(at.map(|i| match i.and_then(|i| l.get(i)) {
        Some(g) if g.count > 0 => MbrPart {
            kind: match g.guid {
                ESP => 0xEF,
                OURS => 0x7F,
                LINUX_RAID => 0xFD,
                _ => 7,
            },
            start: g.start,
            count: g.count,
        },
        _ => MbrPart { kind: 0, start: 0, count: 0 },
    }))
}

/// Che cosa contiene una partizione, dal tipo: (italiano, inglese).
pub fn describe(guid: &[u8; 16]) -> (&'static str, &'static str) {
    // lingue
    match *guid {
        ESP => ("Avvio (EFI)", "Boot (EFI)"),
        OURS => ("Wolmuti OS", "Wolmuti OS"),
        LINUX_RAID => ("RAID di Linux", "Linux RAID"),
        BASIC => ("Windows o dati", "Windows or data"),
        [0x16, 0xE3, 0xC9, 0xE3, ..] => ("Riservata a Windows", "Reserved by Windows"),
        [0xA4, 0xBB, 0x94, 0xDE, ..] => ("Ripristino di Windows", "Windows recovery"),
        [0xAF, 0x3D, 0xC6, 0x0F, ..] => ("Linux", "Linux"),
        [0x6D, 0xFD, 0x57, 0x06, ..] => ("Memoria di Linux (swap)", "Linux swap"),
        [0xEF, 0x57, 0x34, 0x7C, ..] => ("macOS (APFS)", "macOS (APFS)"),
        [0x00, 0x53, 0x46, 0x48, ..] => ("macOS (HFS+)", "macOS (HFS+)"),
        _ => ("Altro", "Other"),
    }
}

/// Gli spazi liberi di un disco GPT (inizio e misura, in MiB interi), senza contare le partizioni
/// in `without`, che si stanno per togliere.
pub fn gaps(d: &Drive, l: &[GptPart], without: &[usize]) -> Vec<(u64, u64)> {
    let mut used: Vec<(u64, u64)> = l.iter().enumerate().filter(|(i, g)| g.count > 0 && !without.contains(i)).map(|(_, g)| (g.start, g.start + g.count)).collect();
    used.sort();
    let end = (d.sectors - 34 * (d.block as u64 / 512).max(1)) / 2048 * 2048;
    used.push((end, end));
    let (mut at, mut out) = (2048u64, Vec::new());
    for (s, e) in used {
        let (from, to) = (at.next_multiple_of(2048), s / 2048 * 2048);
        if to > from {
            out.push((from, to - from));
        }
        at = at.max(e);
    }
    out
}

fn entry_kind(kind: u8) -> [u8; 16] {
    match kind {
        0xEF => ESP,
        0x7F => OURS,
        0xFD => LINUX_RAID,
        _ => BASIC,
    }
}

fn new_id(b: &mut [u8]) {
    crate::random::fill(b);
    b[7] = b[7] & 0x0F | 0x40;
    b[8] = b[8] & 0x3F | 0x80;
}

fn entry(e: &mut [u8], p: &MbrPart, name: &str, unit: u64) {
    e.fill(0);
    e[..16].copy_from_slice(&entry_kind(p.kind));
    new_id(&mut e[16..32]);
    e[32..40].copy_from_slice(&(p.start / unit).to_le_bytes());
    e[40..48].copy_from_slice(&((p.start + p.count) / unit - 1).to_le_bytes());
    name.encode_utf16().take(35).enumerate().for_each(|(k, c)| e[56 + k * 2..58 + k * 2].copy_from_slice(&c.to_le_bytes()));
}

/// Cambia la tabella GPT di un disco con altri sistemi: toglie le partizioni in `remove` e
/// aggiunge le nostre quattro. Le altre voci restano identiche.
pub fn edit_gpt(d: &Drive, remove: &[usize], parts: &[MbrPart; 4]) -> Result<(), &'static str> {
    edit_named(d, remove, &named(parts))
}

fn named(parts: &[MbrPart; 4]) -> [(MbrPart, &'static str); 4] {
    core::array::from_fn(|i| (parts[i], NAMES[i]))
}

/// Come `edit_gpt`, con il nome di ogni partizione da aggiungere.
pub fn edit_named(d: &Drive, remove: &[usize], parts: &[(MbrPart, &str)]) -> Result<(), &'static str> {
    const BAD: &str = "la tabella delle partizioni e' rovinata: riparala prima con il suo sistema";
    let unit = (d.block as u64 / 512).max(1);
    let last = d.sectors / unit - 1;
    let mut h = [0u8; 512];
    ide::read(d, unit, &mut h)?;
    let l = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let len = l(&h, 12) as u32 as usize;
    let (n, size) = (l(&h, 80) as u32 as usize, (l(&h, 80) >> 32) as usize);
    // La prima copia dev'essere sana e con le misure di sempre.
    let mut c = h;
    c[16..20].fill(0);
    if h[..8] != *b"EFI PART" || !(92..=512).contains(&len) || crc32(&c[..len]) != u32::from_le_bytes(h[16..20].try_into().unwrap()) || size != 128 || !(4..=1024).contains(&n) || l(&h, 72) != 2 {
        return Err(BAD);
    }
    let span = ((n * size) as u64).div_ceil(512 * unit);
    let mut t = vec![0u8; (span * unit) as usize * 512];
    ide::read(d, 2 * unit, &mut t)?;
    if crc32(&t[..n * size]) != u32::from_le_bytes(h[88..92].try_into().unwrap()) {
        return Err(BAD);
    }
    remove.iter().filter(|i| **i < n).for_each(|i| t[i * size..(i + 1) * size].fill(0));
    for (p, name) in parts.iter().filter(|(p, _)| p.count > 0) {
        let clash = t[..n * size].chunks_exact(size).any(|e| e[..16] != [0; 16] && l(e, 32) * unit < p.start + p.count && (l(e, 40) + 1) * unit > p.start);
        if clash || p.start < l(&h, 40) * unit || p.start + p.count > (l(&h, 48) + 1) * unit {
            return Err("lo spazio scelto non e' piu' libero");
        }
        let i = t[..n * size].chunks_exact(size).position(|e| e[..16] == [0; 16]).ok_or("la tabella delle partizioni e' piena")?;
        entry(&mut t[i * size..(i + 1) * size], p, name, unit);
    }
    let crc = crc32(&t[..n * size]);
    let head = |me: u64, other: u64, at: u64| {
        let mut h = h;
        for (o, v) in [(24, me), (32, other), (72, at)] {
            h[o..o + 8].copy_from_slice(&v.to_le_bytes());
        }
        h[88..92].copy_from_slice(&crc.to_le_bytes());
        h[16..20].fill(0);
        let c = crc32(&h[..len]);
        h[16..20].copy_from_slice(&c.to_le_bytes());
        h
    };
    // Prima la copia in fondo: se salta la corrente una delle due e' sempre intera.
    ide::write(d, (last - span) * unit, &t)?;
    ide::write(d, last * unit, &head(last, 1, last - span))?;
    ide::write(d, 2 * unit, &t)?;
    ide::write(d, unit, &head(1, last, 2))
}

/// Adatta la partizione di avvio (cluster da 4 KiB, tutto allineato) a un disco con blocchi piu'
/// grandi di 512 byte: cambiano solo le misure scritte nell'intestazione.
pub fn enlarge_sectors(d: &Drive, start: u64) -> Result<(), &'static str> {
    let unit = d.block / 512;
    let mut b = [0u8; 512];
    ide::read(d, start, &mut b)?;
    let get = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let total = if get(&b, 19) != 0 { get(&b, 19) } else { u32::from_le_bytes(b[32..36].try_into().unwrap()) as usize };
    let (spc, reserved, size) = (b[13] as usize, get(&b, 14), get(&b, 22));
    if get(&b, 11) != 512 || [spc, reserved, size, total].iter().any(|x| *x == 0 || x % unit != 0) {
        return Err("partizione di avvio non adatta a questo disco");
    }
    b[11..13].copy_from_slice(&(d.block as u16).to_le_bytes());
    b[13] = (spc / unit) as u8;
    b[14..16].copy_from_slice(&((reserved / unit) as u16).to_le_bytes());
    b[19..21].fill(0);
    b[22..24].copy_from_slice(&((size / unit) as u16).to_le_bytes());
    b[28..32].copy_from_slice(&((start as usize / unit) as u32).to_le_bytes());
    b[32..36].copy_from_slice(&((total / unit) as u32).to_le_bytes());
    ide::write(d, start, &b)
}

/// Scrive la tabella: GPT con la copia in fondo al disco, oppure MBR.
pub fn write_table(d: &Drive, parts: &[MbrPart; 4], gpt: bool) -> Result<(), &'static str> {
    write_named(d, &named(parts), gpt)
}

/// Come `write_table`, con i nomi: al massimo quattro partizioni.
pub fn write_named(d: &Drive, parts: &[(MbrPart, &str)], gpt: bool) -> Result<(), &'static str> {
    let mut mbr = [0u8; 512];
    ide::read(d, 0, &mut mbr)?;
    (mbr[510], mbr[511]) = (0x55, 0xAA);
    let mut put = |i: usize, active: u8, kind: u8, start: u64, len: u64| {
        let e = 446 + i * 16;
        mbr[e..e + 16].fill(0);
        if kind != 0 {
            mbr[e] = active;
            mbr[e + 1..e + 4].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
            mbr[e + 4] = kind;
            mbr[e + 5..e + 8].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
            mbr[e + 8..e + 12].copy_from_slice(&(start as u32).to_le_bytes());
            mbr[e + 12..e + 16].copy_from_slice(&(len as u32).to_le_bytes());
        }
    };
    // Con blocchi da 4 KiB la GPT conta in quelli; le partizioni partono sempre da un MiB intero.
    let unit = (d.block as u64 / 512).max(1);
    let last = d.sectors / unit - 1;
    let span = 32u64.div_ceil(unit); // blocchi occupati dalle 128 voci
    if !gpt {
        (0..4).for_each(|i| put(i, 0, 0, 0, 0));
        parts.iter().enumerate().for_each(|(i, (p, _))| put(i, if i == 0 { 0x80 } else { 0 }, p.kind, p.start, p.count));
        // Una vecchia GPT in fondo al disco confonderebbe altri programmi.
        ide::write(d, d.sectors - 34, &[0u8; 34 * 512])?;
        return ide::write(d, 0, &mbr);
    }
    put(0, 0, 0xEE, 1, last.min(0xFFFF_FFFF));
    (1..4).for_each(|i| put(i, 0, 0, 0, 0));
    let mut table = vec![0u8; 128 * 128];
    for (i, (p, name)) in parts.iter().enumerate().filter(|(_, (p, _))| p.count > 0) {
        entry(&mut table[i * 128..(i + 1) * 128], p, name, unit);
    }
    let mut disk_id = [0u8; 16];
    new_id(&mut disk_id);
    let head = |me: u64, other: u64, at: u64| {
        let mut h = [0u8; 512];
        h[..8].copy_from_slice(b"EFI PART");
        h[8..16].copy_from_slice(&[0, 0, 1, 0, 92, 0, 0, 0]);
        for (o, v) in [(24, me), (32, other), (40, 2 + span), (48, last - span - 1), (72, at)] {
            h[o..o + 8].copy_from_slice(&v.to_le_bytes());
        }
        h[56..72].copy_from_slice(&disk_id);
        h[80..88].copy_from_slice(&[128, 0, 0, 0, 128, 0, 0, 0]);
        h[88..92].copy_from_slice(&crc32(&table).to_le_bytes());
        let c = crc32(&h[..92]);
        h[16..20].copy_from_slice(&c.to_le_bytes());
        h
    };
    ide::write(d, (last - span) * unit, &table)?;
    ide::write(d, last * unit, &head(last, 1, last - span))?;
    ide::write(d, 2 * unit, &table)?;
    ide::write(d, unit, &head(1, last, 2))?;
    ide::write(d, 0, &mbr)
}

/// Cambia una delle quattro voci di una tabella MBR; il resto del settore resta com'e'.
pub fn edit_mbr(d: &Drive, slot: usize, p: &MbrPart) -> Result<(), &'static str> {
    let mut mbr = [0u8; 512];
    ide::read(d, 0, &mut mbr)?;
    if slot > 3 || mbr[510..] != [0x55, 0xAA] {
        return Err("la tabella delle partizioni e' rovinata: riparala prima con il suo sistema");
    }
    let e = 446 + slot * 16;
    mbr[e..e + 16].fill(0);
    if p.count > 0 {
        mbr[e + 1..e + 8].copy_from_slice(&[0xFE, 0xFF, 0xFF, p.kind, 0xFE, 0xFF, 0xFF]);
        mbr[e + 8..e + 12].copy_from_slice(&(p.start as u32).to_le_bytes());
        mbr[e + 12..e + 16].copy_from_slice(&(p.count as u32).to_le_bytes());
    }
    ide::write(d, 0, &mbr)
}
