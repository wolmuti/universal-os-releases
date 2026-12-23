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
