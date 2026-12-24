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

pub struct GptPart {
    pub guid: [u8; 16],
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
                    GptPart { guid: e[..16].try_into().unwrap(), start: if ok { s } else { 0 }, count: if ok { end - s } else { 0 } }
                })
                .collect(),
        )
    };
    at(unit).or_else(|| at(d.sectors.checked_sub(unit)?))
}

/// Le prime quattro partizioni, da una tabella MBR o GPT: le nostre hanno sempre tipo 0x7F.
pub fn read_table(d: &Drive) -> Option<[MbrPart; 4]> {
    let mbr = read_mbr(d)?;
    if mbr[0].kind != 0xEE {
        return Some(mbr);
    }
    let mut out = [MbrPart { kind: 0, start: 0, count: 0 }; 4];
    for (o, g) in out.iter_mut().zip(read_gpt(d)?) {
        let kind = match g.guid {
            _ if g.count == 0 => 0,
            ESP => 0xEF,
            OURS => 0x7F,
            _ => 7,
        };
        *o = MbrPart { kind, start: g.start, count: g.count };
    }
    Some(out)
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
    let mut mbr = [0u8; 512];
    ide::read(d, 0, &mut mbr)?;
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
        parts.iter().enumerate().for_each(|(i, p)| put(i, if i == 0 { 0x80 } else { 0 }, p.kind, p.start, p.count));
        // Una vecchia GPT in fondo al disco confonderebbe altri programmi.
        ide::write(d, d.sectors - 34, &[0u8; 34 * 512])?;
        return ide::write(d, 0, &mbr);
    }
    put(0, 0, 0xEE, 1, last.min(0xFFFF_FFFF));
    (1..4).for_each(|i| put(i, 0, 0, 0, 0));
    let names = ["Avvio", "Universal OS", "Dati", "Programmi"];
    let id = |b: &mut [u8]| {
        crate::random::fill(b);
        b[7] = b[7] & 0x0F | 0x40;
        b[8] = b[8] & 0x3F | 0x80;
    };
    let mut table = vec![0u8; 128 * 128];
    for (i, p) in parts.iter().enumerate().filter(|(_, p)| p.count > 0) {
        let e = &mut table[i * 128..(i + 1) * 128];
        e[..16].copy_from_slice(&match p.kind {
            0xEF => ESP,
            0x7F => OURS,
            _ => BASIC,
        });
        id(&mut e[16..32]);
        e[32..40].copy_from_slice(&(p.start / unit).to_le_bytes());
        e[40..48].copy_from_slice(&((p.start + p.count) / unit - 1).to_le_bytes());
        names[i].encode_utf16().enumerate().for_each(|(k, c)| e[56 + k * 2..58 + k * 2].copy_from_slice(&c.to_le_bytes()));
    }
    let mut disk_id = [0u8; 16];
    id(&mut disk_id);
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
