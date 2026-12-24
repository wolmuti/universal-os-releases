//! NTFS: i dischi e le chiavette di Windows. Qui la lettura; la scrittura e' in `ntfs_scrivi.rs`.
//! File normali, sparsi e compressi
//! (LZNT1); quelli cifrati e quelli compressi dal sistema (WOF) si vedono ma non si aprono.

use crate::block::{BlockDev, RamDisk};
use crate::vfs::VEntry;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

#[path = "ntfs_scrivi.rs"]
mod scrivi;

type R<T> = Result<T, &'static str>;
const BAD: &str = "disco NTFS rovinato";
const ROOT: u64 = 5;

fn u16a(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes(x.try_into().unwrap()))
}
fn u32a(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()))
}
fn u64a(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap()))
}

/// Un tratto di file: primo blocco nel file, blocco sul disco (nessuno: zeri), quanti.
type Run = (u64, Option<u64>, u64);

pub struct Ntfs {
    dev: Arc<dyn BlockDev>,
    /// Byte per blocco, per registro e per pezzo di indice.
    cluster: u64,
    record: usize,
    index: usize,
    /// Quanti blocchi ha il volume.
    clusters: u64,
    mft: Mutex<Arc<Vec<Run>>>,
    w: Mutex<scrivi::State>,
    pub label: String,
}

/// Il contenuto di un attributo.
enum Data {
    Here(Vec<u8>),
    Away { runs: Vec<Run>, size: u64, valid: u64, unit: u64 },
}

struct Attr {
    kind: u32,
    name: String,
    flags: u16,
    data: Data,
}

struct Item {
    name: String,
    at: u64,
    dir: bool,
    size: u64,
    time: u64,
}

impl Ntfs {
    pub fn open(dev: Arc<dyn BlockDev>) -> Option<Ntfs> {
        let mut b = [0u8; 512];
        dev.read(0, &mut b).ok()?;
        if b[3..11] != *b"NTFS    " || !matches!(u16a(&b, 11), 512 | 1024 | 2048 | 4096) {
            return None;
        }
        let spc = if b[13] > 128 { 1u64 << (256 - b[13] as u32) } else { b[13] as u64 };
        let sector = u16a(&b, 11) as u64;
        let cluster = spc * sector;
        let size = |v: u8| if v as i8 > 0 { v as u64 * cluster } else { 1u64 << -(v as i8 as i32) } as usize;
        let (record, index) = (size(b[64]), size(b[68]));
        if spc == 0 || !(512..=65536).contains(&record) || !(512..=1 << 20).contains(&index) {
            return None;
        }
        let first = u64a(&b, 48);
        let start = vec![(0, Some(first), (record as u64 * 16).div_ceil(cluster))];
        let clusters = u64a(&b, 40).min(dev.sectors() * 512 / sector) / spc;
        let mut n = Ntfs { dev, cluster, record, index, clusters, mft: Mutex::new(Arc::new(start)), w: Mutex::new(scrivi::State::new()), label: String::new() };
        // La tabella dei file descrive anche se stessa.
        let all = n.attrs(0).ok()?;
        let mft = all.into_iter().find_map(|a| match a.data {
            Data::Away { runs, .. } if a.kind == 0x80 => Some(runs),
            _ => None,
        })?;
        *n.mft.lock() = Arc::new(mft);
        if let Some(Data::Here(l)) = n.attrs(3).ok()?.into_iter().find(|a| a.kind == 0x60).map(|a| a.data) {
            n.label = text(&l);
        }
        n.examine();
        Some(n)
    }

    pub fn total_bytes(&self) -> u64 {
        self.dev.sectors() * 512
    }

    fn read_runs(&self, runs: &[Run], at: u64, buf: &mut [u8]) -> R<()> {
        let mut o = 0;
        while o < buf.len() {
            let p = at + o as u64;
            let v = p / self.cluster;
            let i = runs.partition_point(|r| r.0 <= v);
            let &(first, disk, n) = runs.get(i.wrapping_sub(1)).filter(|r| v < r.0 + r.2).ok_or(BAD)?;
            let k = (((first + n) * self.cluster - p) as usize).min(buf.len() - o);
            match disk {
                Some(d) => {
                    let s = d * self.cluster + (p - first * self.cluster);
                    read_bytes(&*self.dev, s, &mut buf[o..o + k])?;
                }
                None => buf[o..o + k].fill(0),
            }
            o += k;
        }
        Ok(())
    }

    /// Un registro o un pezzo di indice: le ultime due parole di ogni settore stanno a parte.
    fn fix(b: &mut [u8], magic: &[u8; 4]) -> R<()> {
        if b[..4] != *magic {
            return Err(BAD);
        }
        let (o, n) = (u16a(b, 4) as usize, u16a(b, 6) as usize);
        for i in 1..n {
            let end = i * 512 - 2;
            if end + 2 > b.len() || o + i * 2 + 2 > b.len() || b[end..end + 2] != b[o..o + 2] {
                return Err(BAD);
            }
            let (x, y) = (b[o + i * 2], b[o + i * 2 + 1]);
            (b[end], b[end + 1]) = (x, y);
        }
        Ok(())
    }

    fn record(&self, n: u64) -> R<Vec<u8>> {
        let mut b = vec![0u8; self.record];
        let mft = self.mft.lock().clone();
        self.read_runs(&mft, n * self.record as u64, &mut b)?;
        Self::fix(&mut b, b"FILE")?;
        Ok(b)
    }

    fn parse(&self, r: &[u8], out: &mut Vec<Attr>) -> R<()> {
        let mut o = u16a(r, 20) as usize;
        while o + 16 <= r.len() {
            let kind = u32a(r, o);
            let len = u32a(r, o + 4) as usize;
            if kind == u32::MAX || len < 16 || o + len > r.len() {
                break;
            }
            let a = &r[o..o + len];
            o += len;
            let (nl, no) = (a[9] as usize * 2, u16a(a, 10) as usize);
            let name = a.get(no..no + nl).map(text).unwrap_or_default();
            let flags = u16a(a, 12);
            if a[8] == 0 {
                let (n, at) = (u32a(a, 16) as usize, u16a(a, 20) as usize);
                out.push(Attr { kind, name, flags, data: Data::Here(a.get(at..at + n).ok_or(BAD)?.to_vec()) });
                continue;
            }
            let start = u64a(a, 16);
            let runs = runs(a.get(u16a(a, 32) as usize..).ok_or(BAD)?, start);
            // Un attributo lungo puo' continuare in un altro registro.
            if start > 0 {
                if let Some(Data::Away { runs: old, .. }) = out.iter_mut().find(|x| x.kind == kind && x.name == name).map(|x| &mut x.data) {
                    old.extend(runs);
                    old.sort_by_key(|r| r.0);
                    continue;
                }
            }
            let unit = if flags & 1 != 0 { 1u64 << u16a(a, 34).min(8) } else { 0 };
            let old = out.iter().position(|x| x.kind == kind && x.name == name);
            let mut data = Data::Away { runs, size: u64a(a, 48), valid: u64a(a, 56), unit };
            if let (Some(i), Data::Away { runs, .. }) = (old, &mut data) {
                if let Data::Away { runs: more, .. } = out.remove(i).data {
                    runs.extend(more);
                    runs.sort_by_key(|r| r.0);
                }
            }
            out.push(Attr { kind, name, flags, data });
        }
        Ok(())
    }

    fn attrs(&self, n: u64) -> R<Vec<Attr>> {
        let mut out = Vec::new();
        self.parse(&self.record(n)?, &mut out)?;
        // Elenco degli altri registri dello stesso file.
        if let Some(i) = out.iter().position(|a| a.kind == 0x20) {
            let l = self.whole(&out[i].data)?;
            let mut more: Vec<u64> = Vec::new();
            let mut o = 0;
            while o + 26 <= l.len() {
                let len = u16a(&l, o + 4) as usize;
                let r = u64a(&l, o + 16) & 0xFFFF_FFFF_FFFF;
                if r != n && !more.contains(&r) {
                    more.push(r);
                }
                if len < 26 {
                    break;
                }
                o += len;
            }
            for r in more {
                self.parse(&self.record(r)?, &mut out)?;
            }
        }
        Ok(out)
    }

    fn whole(&self, d: &Data) -> R<Vec<u8>> {
        match d {
            Data::Here(b) => Ok(b.clone()),
            Data::Away { runs, size, valid, unit } => {
                let mut b = Vec::new();
                b.try_reserve_exact(*size as usize).map_err(|_| "memoria esaurita")?;
                b.resize(*size as usize, 0);
                if *unit > 0 {
                    self.unpack(runs, *unit, &mut b)?;
                } else {
                    let n = (*valid).min(*size) as usize;
                    self.read_runs(runs, 0, &mut b[..n])?;
                }
                Ok(b)
            }
        }
    }

    /// File compresso: a gruppi di blocchi, ognuno intero, di zeri o compresso.
    fn unpack(&self, all: &[Run], unit: u64, out: &mut [u8]) -> R<()> {
        let group = (unit * self.cluster) as usize;
        for (i, piece) in out.chunks_mut(group).enumerate() {
            let v = i as u64 * unit;
            // Quanti blocchi del gruppo stanno davvero sul disco.
            let mut have = 0;
            while have < unit {
                let j = all.partition_point(|r| r.0 <= v + have);
                match all.get(j.wrapping_sub(1)) {
                    Some(r) if v + have < r.0 + r.2 && r.1.is_some() => have += 1,
                    _ => break,
                }
            }
            if have == 0 {
                piece.fill(0);
                continue;
            }
            let mut b = vec![0u8; (have * self.cluster) as usize];
            self.read_runs(all, v * self.cluster, &mut b)?;
            if have == unit {
                let n = piece.len();
                piece.copy_from_slice(&b[..n]);
            } else {
                lznt1(&b, piece);
            }
        }
        Ok(())
    }

    fn items(&self, dir: u64) -> R<Vec<Item>> {
        let a = self.attrs(dir)?;
        let pick = |k: u32| a.iter().find(|a| a.kind == k && a.name == "$I30");
        let root = self.whole(&pick(0x90).ok_or("non e' una cartella")?.data)?;
        let mut out = Vec::new();
        entries(root.get(16..).ok_or(BAD)?, &mut out);
        if let Some(x) = pick(0xA0) {
            let map = a.iter().find(|a| a.kind == 0xB0 && a.name == "$I30").map(|a| self.whole(&a.data)).transpose()?;
            let mut d = self.whole(&x.data)?;
            for (i, b) in d.chunks_exact_mut(self.index).enumerate() {
                let used = map.as_ref().is_none_or(|m| m.get(i / 8).is_some_and(|v| v >> (i % 8) & 1 != 0));
                if used && Self::fix(b, b"INDX").is_ok() {
                    entries(&b[24..], &mut out);
                }
            }
        }
        Ok(out)
    }

    fn find(&self, path: &str) -> R<(u64, bool)> {
        let mut at = (ROOT, true);
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if let Some(e) = self.quick(at.0, part) {
                at = e;
                continue;
            }
            let l = self.items(at.0)?;
            let low = part.to_lowercase();
            at = l.iter().find(|e| e.name == part).or_else(|| l.iter().find(|e| e.name.to_lowercase() == low)).map(|e| (e.at, e.dir)).ok_or("file non trovato")?;
        }
        Ok(at)
    }

    pub fn list(&self, path: &str) -> R<Vec<VEntry>> {
        let (at, dir) = self.find(path)?;
        if !dir {
            return Err("non e' una cartella");
        }
        // I file di servizio della radice non servono a nessuno.
        Ok(self
            .items(at)?
            .into_iter()
            .filter(|e| e.at >= 16)
            .map(|e| VEntry { name: e.name, is_dir: e.dir, size: e.size, perm: None, owner: None, modified: fat_time(e.time) })
            .collect())
    }

    fn data(&self, path: &str) -> R<Data> {
        let (at, dir) = self.find(path)?;
        if dir {
            return Err("e' una cartella");
        }
        let mut a = self.attrs(at)?;
        if a.iter().any(|a| a.name == "WofCompressedData") {
            return Err("file compresso dal sistema di Windows: non si puo' leggere");
        }
        let i = a.iter().position(|a| a.kind == 0x80 && a.name.is_empty()).ok_or("file senza contenuto")?;
        if a[i].flags & 0x4000 != 0 {
            return Err("file cifrato da Windows");
        }
        Ok(a.swap_remove(i).data)
    }

    pub fn read(&self, path: &str) -> R<Vec<u8>> {
        self.whole(&self.data(path)?)
    }

    pub fn open_file(self: &Arc<Ntfs>, path: &str) -> R<(u64, Arc<dyn BlockDev>)> {
        match self.data(path)? {
            Data::Away { runs, size, valid, unit: 0 } => Ok((size, Arc::new(File { fs: self.clone(), runs, size, valid }))),
            d => {
                let b = self.whole(&d)?;
                Ok((b.len() as u64, RamDisk::from(b)))
            }
        }
    }
}

/// Un file letto a pezzi.
struct File {
    fs: Arc<Ntfs>,
    runs: Vec<Run>,
    size: u64,
    valid: u64,
}

impl BlockDev for File {
    fn sectors(&self) -> u64 {
        self.size.div_ceil(512)
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        let at = lba * 512;
        let n = (self.valid.saturating_sub(at) as usize).min(buf.len());
        let (a, b) = buf.split_at_mut(n);
        b.fill(0);
        self.fs.read_runs(&self.runs, at, a)
    }
    fn write(&self, _: u64, _: &[u8]) -> R<()> {
        Err("sola lettura")
    }
}

/// Legge da un punto qualsiasi, anche non allineato ai settori.
pub fn read_bytes(dev: &dyn BlockDev, at: u64, buf: &mut [u8]) -> R<()> {
    if at % 512 == 0 && buf.len() % 512 == 0 {
        return dev.read(at / 512, buf);
    }
    let (s, o) = (at / 512, (at % 512) as usize);
    let mut t = vec![0u8; (o + buf.len()).next_multiple_of(512)];
    dev.read(s, &mut t)?;
    buf.copy_from_slice(&t[o..o + buf.len()]);
    Ok(())
}

fn text(b: &[u8]) -> String {
    char::decode_utf16(b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))).map(|c| c.unwrap_or('?')).collect()
}

fn runs(b: &[u8], start: u64) -> Vec<Run> {
    let (mut out, mut o, mut v, mut disk) = (Vec::new(), 0, start, 0i64);
    while let Some(&h) = b.get(o) {
        let (n, m) = ((h & 15) as usize, (h >> 4) as usize);
        if h == 0 || n > 8 || m > 8 || o + 1 + n + m > b.len() {
            break;
        }
        let len = b[o + 1..o + 1 + n].iter().rev().fold(0u64, |a, x| a << 8 | *x as u64);
        let raw = &b[o + 1 + n..o + 1 + n + m];
        let step = raw.iter().rev().fold(if raw.last().is_some_and(|x| x & 0x80 != 0) { -1i64 } else { 0 }, |a, x| a << 8 | *x as i64);
        disk += step;
        out.push((v, (m > 0).then_some(disk as u64), len));
        v += len;
        o += 1 + n + m;
    }
    out
}

/// Voci di un indice, dalla sua intestazione.
fn entries(b: &[u8], out: &mut Vec<Item>) {
    let mut o = u32a(b, 0) as usize;
    let end = (u32a(b, 4) as usize).min(b.len());
    while o + 16 <= end {
        let (len, key) = (u16a(b, o + 8) as usize, u16a(b, o + 10) as usize);
        if len < 16 || o + len > end || b[o + 12] & 2 != 0 {
            break;
        }
        let k = &b[o + 16..(o + 16 + key).min(end)];
        // I nomi corti in stile DOS (tipo 2) sono doppioni.
        if k.len() >= 66 && k[65] != 2 {
            let name = text(&k[66..(66 + k[64] as usize * 2).min(k.len())]);
            let flags = u32a(k, 56);
            let hidden_system = flags & 6 == 6;
            if !hidden_system || flags & 0x1000_0000 == 0 {
                out.push(Item { name, at: u64a(b, o) & 0xFFFF_FFFF_FFFF, dir: flags & 0x1000_0000 != 0, size: u64a(k, 48), time: u64a(k, 16) });
            }
        }
        o += len;
    }
}

/// Dal conto di Windows (centinaia di nanosecondi dal 1601) al formato FAT.
fn fat_time(t: u64) -> u32 {
    let s = (t / 10_000_000).saturating_sub(11_644_473_600);
    crate::time::local(s).to_fat()
}

/// Decompressione LZNT1, a pezzi da 4 KiB.
fn lznt1(src: &[u8], out: &mut [u8]) {
    let (mut s, mut base) = (0, 0);
    while s + 2 <= src.len() && base < out.len() {
        let h = u16a(src, s) as usize;
        s += 2;
        if h == 0 {
            break;
        }
        let end = (s + (h & 0xFFF) + 1).min(src.len());
        if h & 0x8000 == 0 {
            let n = (end - s).min(out.len() - base);
            out[base..base + n].copy_from_slice(&src[s..s + n]);
        } else {
            let mut o = 0;
            let room = 4096.min(out.len() - base);
            'piece: while s < end {
                let tags = src[s];
                s += 1;
                for bit in 0..8 {
                    if s >= end || o >= room {
                        break 'piece;
                    }
                    if tags >> bit & 1 == 0 {
                        out[base + o] = src[s];
                        (s, o) = (s + 1, o + 1);
                        continue;
                    }
                    let v = u16a(src, s) as usize;
                    s += 2;
                    // Quanti bit alla distanza dipende da quanto si e' gia' scritto.
                    let mut shift = 12;
                    let mut p = o.wrapping_sub(1);
                    while p >= 16 && p != usize::MAX {
                        p >>= 1;
                        shift -= 1;
                    }
                    let (back, n) = ((v >> shift) + 1, (v & ((1 << shift) - 1)) + 3);
                    if back > o {
                        return;
                    }
                    for _ in 0..n.min(room - o) {
                        out[base + o] = out[base + o - back];
                        o += 1;
                    }
                }
            }
        }
        s = end;
        base += 4096;
    }
}
