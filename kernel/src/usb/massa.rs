//! Chiavette, dischi e lettori CD USB ("bulk only"): portano comandi SCSI, quindi dopo l'aggancio
//! ci pensa il modulo `scsi`.

use super::{Fault, Handle};
use crate::audio::low;
use crate::ide;
use crate::paging::phys_to_virt;
use crate::scsi::{Dir, Hba};
use alloc::boxed::Box;

pub struct Spec {
    pub face: u8,
    pub input: usize,
    pub output: usize,
    pub ends: (u8, u8),
    pub luns: u8,
}

struct Store {
    dev: Handle,
    s: Spec,
    page: u64,
    tag: u32,
}

pub fn add(dev: Handle, s: Spec) {
    let Some(page) = low(0) else { return };
    let mut list = alloc::vec::Vec::new();
    let next = ide::next_id();
    crate::scsi::add(Box::new(Store { dev, s, page, tag: 1 }), next, &mut list);
    let mut all = ide::DRIVES.lock();
    for d in &mut list {
        d.usb = Some(dev);
    }
    all.extend(list);
    drop(all);
    crate::esterni::changed();
}

pub fn gone(dev: Handle) {
    let mut all = ide::DRIVES.lock();
    let n = all.len();
    let left: alloc::vec::Vec<ide::Bus> = all.iter().filter(|d| d.usb == Some(dev)).map(|d| d.bus).collect();
    all.retain(|d| d.usb != Some(dev));
    if all.len() != n {
        drop(all);
        for b in left {
            if let ide::Bus::Scsi(i) = b {
                crate::scsi::remove(i);
            }
        }
        crate::esterni::changed();
    }
}

impl Store {
    /// Riporta il dispositivo a uno stato conosciuto dopo un errore.
    fn restart(&self) {
        self.dev.control([0x21, 0xFF, 0, 0, self.s.face, 0, 0, 0], &mut []);
        self.dev.unhalt(self.s.input, self.s.ends.0);
        self.dev.unhalt(self.s.output, self.s.ends.1);
    }

    fn status(&mut self) -> Result<u8, &'static str> {
        const BAD: &str = "il disco USB non risponde";
        for _ in 0..2 {
            match self.dev.bulk(self.s.input, self.page + 64, 13, 10_000) {
                Ok(13) => {
                    let b = unsafe { core::slice::from_raw_parts(phys_to_virt(self.page + 64), 13) };
                    if b[..4] == *b"USBS" && b[4..8] == self.tag.to_le_bytes() && b[12] < 2 {
                        return Ok(b[12] * 2);
                    }
                    break;
                }
                Ok(0) => {}
                Err(Fault::Stall) => self.dev.unhalt(self.s.input, self.s.ends.0),
                _ => break,
            }
        }
        self.restart();
        Err(BAD)
    }
}

impl Hba for Store {
    fn name(&self) -> &'static str {
        "USB"
    }
    fn targets(&self) -> core::ops::Range<u8> {
        0..self.s.luns
    }
    fn exec(&mut self, lun: u8, cdb: &[u8], buf: u64, len: usize, dir: Dir) -> Result<u8, &'static str> {
        const BAD: &str = "il disco USB non risponde";
        self.tag = self.tag.wrapping_add(1);
        let mut c = [0u8; 31];
        c[..4].copy_from_slice(b"USBC");
        c[4..8].copy_from_slice(&self.tag.to_le_bytes());
        c[8..12].copy_from_slice(&(len as u32).to_le_bytes());
        c[12] = if dir == Dir::In { 0x80 } else { 0 };
        c[13] = lun;
        c[14] = cdb.len() as u8;
        c[15..15 + cdb.len()].copy_from_slice(cdb);
        unsafe { core::ptr::copy_nonoverlapping(c.as_ptr(), phys_to_virt(self.page), 31) };
        if self.dev.bulk(self.s.output, self.page, 31, 5_000) != Ok(31) {
            self.restart();
            return Err(BAD);
        }
        if len > 0 && dir != Dir::None {
            let (pipe, end) = if dir == Dir::In { (self.s.input, self.s.ends.0) } else { (self.s.output, self.s.ends.1) };
            match self.dev.bulk(pipe, buf, len, 20_000) {
                Ok(_) => {}
                // Risposta piu' corta o comando rifiutato: lo dice lo stato.
                Err(Fault::Stall) => self.dev.unhalt(pipe, end),
                Err(Fault::Broken) => {
                    self.restart();
                    return Err(BAD);
                }
            }
        }
        self.status()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        crate::memory::free_order(self.page, 0);
    }
}
