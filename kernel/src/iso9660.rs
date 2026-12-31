//! Lettore ISO 9660 (sola lettura), per un CD o per un file .iso: serve all'installazione
//! e agli aggiornamenti, e permette di sfogliare il CD.

use crate::block::{BlockDev, CdFile, Slice};
use crate::ide::Drive;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub lba: u32,
    pub size: u32,
}

fn clean_name(raw: &[u8]) -> String {
    let mut s: String = raw.iter().map(|&b| b as char).collect();
    if let Some(p) = s.find(';') {
        s.truncate(p);
    }
    if s.ends_with('.') {
        s.pop();
    }
    s.to_lowercase()
}

/// Nome Rock Ridge ("NM") se presente nell'area di sistema del record.
fn rock_ridge_name(rec: &[u8], name_len: usize) -> Option<String> {
    let mut i = 33 + name_len;
    if i % 2 == 1 {
        i += 1;
    }
    while i + 4 <= rec.len() {
        let len = rec[i + 2] as usize;
        if len < 4 || i + len > rec.len() {
            break;
        }
        if &rec[i..i + 2] == b"NM" && len > 5 {
            return Some(rec[i + 5..i + len].iter().map(|&b| b as char).collect());
        }
        i += len;
    }
    None
}

pub struct Iso {
    dev: Arc<dyn BlockDev>,
    root: Entry,
    pub label: String,
}

impl Iso {
    /// Il CD in un lettore.
    pub fn open(drive: Drive) -> Option<Iso> {
        Iso::open_on(Arc::new(CdFile { drive, lba: 0, size: 1 << 40 }))
    }

    pub fn open_on(dev: Arc<dyn BlockDev>) -> Option<Iso> {
        let mut pvd = vec![0u8; 2048];
        dev.read(16 * 4, &mut pvd).ok()?;
        if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
            return None;
        }
        let r = &pvd[156..190];
        let root = Entry {
            name: String::from("/"),
            is_dir: true,
            lba: u32::from_le_bytes(r[2..6].try_into().unwrap()),
            size: u32::from_le_bytes(r[10..14].try_into().unwrap()),
        };
        let label = String::from(core::str::from_utf8(&pvd[40..72]).unwrap_or("CD").trim());
        Some(Iso { dev, root, label })
    }

    /// Un file come dispositivo, per leggerlo a pezzi.
    pub fn file(&self, e: &Entry) -> Arc<dyn BlockDev> {
        Arc::new(Slice { dev: self.dev.clone(), start: e.lba as u64 * 4, count: e.size.div_ceil(2048) as u64 * 4 })
    }

    pub fn list_dir(&self, dir: &Entry) -> Result<Vec<Entry>, &'static str> {
        let sectors = dir.size.div_ceil(2048);
        let mut buf = vec![0u8; sectors as usize * 2048];
        self.dev.read(dir.lba as u64 * 4, &mut buf)?;
        let mut out = Vec::new();
        let mut off = 0usize;
        while off < buf.len() {
            let len = buf[off] as usize;
            if len == 0 {
                off = (off / 2048 + 1) * 2048; // i record non attraversano i settori
                continue;
            }
            let rec = &buf[off..(off + len).min(buf.len())];
            // Un disco graffiato non deve fermare il sistema.
            let name_len = rec.get(32).map_or(0, |n| *n as usize);
            let raw = rec.get(33..33 + name_len).filter(|r| !r.is_empty()).ok_or("cartella rovinata")?;
            if !(name_len == 1 && (raw[0] == 0 || raw[0] == 1)) {
                let name = rock_ridge_name(rec, name_len).unwrap_or_else(|| clean_name(raw));
                out.push(Entry {
                    name,
                    is_dir: rec[25] & 2 != 0,
                    lba: u32::from_le_bytes(rec[2..6].try_into().unwrap()),
                    size: u32::from_le_bytes(rec[10..14].try_into().unwrap()),
                });
            }
            off += len;
        }
        Ok(out)
    }

    pub fn find(&self, path: &str) -> Option<Entry> {
        let mut cur = self.root.clone();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if !cur.is_dir {
                return None;
            }
            let list = self.list_dir(&cur).ok()?;
            cur = list.into_iter().find(|e| e.name.eq_ignore_ascii_case(part))?;
        }
        Some(cur)
    }

    pub fn read_file(&self, e: &Entry) -> Result<Vec<u8>, &'static str> {
        let mut buf = vec![0u8; e.size.div_ceil(2048) as usize * 2048];
        self.dev.read(e.lba as u64 * 4, &mut buf)?;
        buf.truncate(e.size as usize);
        Ok(buf)
    }

    /// Legge una parte di un file grande (offset e lunghezza multipli di 2048).
    pub fn read_part(&self, e: &Entry, offset: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        self.dev.read(e.lba as u64 * 4 + offset / 512, buf)
    }
}
