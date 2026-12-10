//! FAT16/FAT32 per la piccola partizione di avvio (il formato che il bootloader sa leggere).
//! Lettura completa; in scrittura sovrascrive file esistenti senza cambiarne la dimensione,
//! che e' tutto cio' che serve agli aggiornamenti A/B.

use crate::block::BlockDev;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub cluster: u32,
    pub size: u32,
}

pub struct Fat {
    dev: Arc<dyn BlockDev>,
    fat32: bool,
    spc: u32,
    fat_start: u64,
    root_start: u64,    // FAT16: settore della directory radice
    root_sectors: u64,  // FAT16
    root_cluster: u32,  // FAT32
    data_start: u64,
}

impl Fat {
    pub fn open(dev: Arc<dyn BlockDev>) -> Option<Fat> {
        let mut b = [0u8; 512];
        dev.read(0, &mut b).ok()?;
        if b[510] != 0x55 || b[511] != 0xAA {
            return None;
        }
        let bps = u16::from_le_bytes([b[11], b[12]]) as u64;
        if bps != 512 {
            return None;
        }
        let spc = b[13] as u32;
        let reserved = u16::from_le_bytes([b[14], b[15]]) as u64;
        let nfats = b[16] as u64;
        let root_entries = u16::from_le_bytes([b[17], b[18]]) as u64;
        let fat16_size = u16::from_le_bytes([b[22], b[23]]) as u64;
        let fat32_size = u32::from_le_bytes(b[36..40].try_into().unwrap()) as u64;
        let fat32 = fat16_size == 0;
        let fat_size = if fat32 { fat32_size } else { fat16_size };
        if spc == 0 || nfats == 0 || fat_size == 0 {
            return None;
        }
        let fat_start = reserved;
        let root_start = reserved + nfats * fat_size;
        let root_sectors = (root_entries * 32).div_ceil(512);
        Some(Fat {
            dev,
            fat32,
            spc,
            fat_start,
            root_start,
            root_sectors,
            root_cluster: if fat32 { u32::from_le_bytes(b[44..48].try_into().unwrap()) } else { 0 },
            data_start: root_start + root_sectors,
        })
    }

    fn cluster_lba(&self, c: u32) -> u64 {
        self.data_start + (c as u64 - 2) * self.spc as u64
    }

    fn next(&self, c: u32) -> Option<u32> {
        let mut s = [0u8; 512];
        let (off, end) = if self.fat32 { (c as u64 * 4, 0x0FFF_FFF8) } else { (c as u64 * 2, 0xFFF8) };
        self.dev.read(self.fat_start + off / 512, &mut s).ok()?;
        let o = (off % 512) as usize;
        let v = if self.fat32 {
            u32::from_le_bytes(s[o..o + 4].try_into().unwrap()) & 0x0FFF_FFFF
        } else {
            u16::from_le_bytes([s[o], s[o + 1]]) as u32
        };
        if v >= end || v < 2 { None } else { Some(v) }
    }

    fn chain(&self, first: u32) -> Vec<u32> {
        let mut v = Vec::new();
        let mut c = first;
        while c >= 2 && v.len() < 1_000_000 {
            v.push(c);
            match self.next(c) {
                Some(n) => c = n,
                None => break,
            }
        }
        v
    }

    fn read_dir_raw(&self, cluster: u32) -> Result<Vec<u8>, &'static str> {
        if cluster == 0 && !self.fat32 {
            let mut buf = vec![0u8; self.root_sectors as usize * 512];
            self.dev.read(self.root_start, &mut buf)?;
            return Ok(buf);
        }
        let first = if cluster == 0 { self.root_cluster } else { cluster };
        let mut out = Vec::new();
        for c in self.chain(first) {
            let mut buf = vec![0u8; self.spc as usize * 512];
            self.dev.read(self.cluster_lba(c), &mut buf)?;
            out.extend_from_slice(&buf);
        }
        Ok(out)
    }

    pub fn list(&self, cluster: u32) -> Result<Vec<Entry>, &'static str> {
        let raw = self.read_dir_raw(cluster)?;
        let mut out = Vec::new();
        let mut lfn: Vec<u16> = Vec::new();
        for e in raw.chunks(32) {
            if e[0] == 0 {
                break;
            }
            if e[0] == 0xE5 {
                lfn.clear();
                continue;
            }
            let attr = e[11];
            if attr == 0x0F {
                // Voce di nome lungo: i pezzi arrivano in ordine inverso.
                let mut part = Vec::new();
                for r in [1..11, 14..26, 28..32] {
                    for w in e[r].chunks(2) {
                        let c = u16::from_le_bytes([w[0], w[1]]);
                        if c == 0 || c == 0xFFFF {
                            break;
                        }
                        part.push(c);
                    }
                }
                if e[0] & 0x40 != 0 {
                    lfn.clear();
                }
                part.extend_from_slice(&lfn);
                lfn = part;
                continue;
            }
            if attr & 0x08 != 0 {
                lfn.clear();
                continue; // etichetta del volume
            }
            let name = if !lfn.is_empty() {
                char::decode_utf16(lfn.iter().copied()).map(|c| c.unwrap_or('?')).collect()
            } else {
                let base: String = e[0..8].iter().map(|&b| b as char).collect::<String>().trim_end().to_lowercase();
                let ext: String = e[8..11].iter().map(|&b| b as char).collect::<String>().trim_end().to_lowercase();
                if ext.is_empty() { base } else { alloc::format!("{base}.{ext}") }
            };
            lfn.clear();
            if name == "." || name == ".." {
                continue;
            }
            let hi = u16::from_le_bytes([e[20], e[21]]) as u32;
            let lo = u16::from_le_bytes([e[26], e[27]]) as u32;
            out.push(Entry {
                name,
                is_dir: attr & 0x10 != 0,
                cluster: (hi << 16) | lo,
                size: u32::from_le_bytes(e[28..32].try_into().unwrap()),
            });
        }
        Ok(out)
    }

    pub fn find(&self, path: &str) -> Option<Entry> {
        let mut cur = Entry { name: String::from("/"), is_dir: true, cluster: 0, size: 0 };
        for part in path.split('/').filter(|p| !p.is_empty()) {
            cur = self.list(cur.cluster).ok()?.into_iter().find(|e| e.name.eq_ignore_ascii_case(part))?;
        }
        Some(cur)
    }

    pub fn read_file(&self, e: &Entry) -> Result<Vec<u8>, &'static str> {
        let mut out = Vec::with_capacity(e.size as usize);
        for c in self.chain(e.cluster) {
            let mut buf = vec![0u8; self.spc as usize * 512];
            self.dev.read(self.cluster_lba(c), &mut buf)?;
            out.extend_from_slice(&buf);
            if out.len() >= e.size as usize {
                break;
            }
        }
        out.truncate(e.size as usize);
        Ok(out)
    }

    /// Sovrascrive il contenuto di un file esistente; il resto del file viene azzerato.
    pub fn overwrite(&self, e: &Entry, data: &[u8]) -> Result<(), &'static str> {
        if data.len() > e.size as usize {
            return Err("i dati non entrano nello spazio riservato al file");
        }
        let csize = self.spc as usize * 512;
        let mut written = 0usize;
        for c in self.chain(e.cluster) {
            if written >= e.size as usize {
                break;
            }
            let mut buf = vec![0u8; csize];
            if written < data.len() {
                let n = (data.len() - written).min(csize);
                buf[..n].copy_from_slice(&data[written..written + n]);
            }
            self.dev.write(self.cluster_lba(c), &buf)?;
            written += csize;
        }
        Ok(())
    }
}
