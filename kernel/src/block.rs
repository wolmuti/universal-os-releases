//! Dispositivi a blocchi da 512 byte: partizioni di un disco IDE o un disco in RAM.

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

pub struct RamDisk {
    data: Mutex<Vec<u8>>,
}

impl RamDisk {
    pub fn new(bytes: usize) -> Arc<RamDisk> {
        Arc::new(RamDisk { data: Mutex::new(vec![0; bytes]) })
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
