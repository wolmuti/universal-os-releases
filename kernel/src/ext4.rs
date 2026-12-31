//! ext2, ext3 ed ext4 in sola lettura: i dischi dei computer Linux.

use crate::block::{BlockDev, RamDisk};
use crate::ntfs::read_bytes;
use crate::vfs::VEntry;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

type R<T> = Result<T, &'static str>;
const BAD: &str = "disco ext4 rovinato";

fn u16a(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32a(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub struct Ext4 {
    dev: Arc<dyn BlockDev>,
    block: u64,
    per_group: u32,
    inode: u64,
    /// Primo blocco della tabella dei nodi di ogni gruppo.
    tables: Vec<u64>,
    total: u64,
    free: u64,
    pub label: String,
}

struct Node {
    mode: u16,
    size: u64,
    time: u32,
    flags: u32,
    /// Le 60 byte che dicono dove sono i dati.
    map: [u8; 60],
}

impl Node {
    fn is_dir(&self) -> bool {
        self.mode & 0xF000 == 0x4000
    }
}

/// Un tratto: primo blocco nel file, blocco sul disco, quanti. Cio' che manca vale zero.
type Run = (u64, u64, u64);

impl Ext4 {
    pub fn open(dev: Arc<dyn BlockDev>) -> Option<Ext4> {
        let mut s = [0u8; 1024];
        dev.read(2, &mut s).ok()?;
        if u16a(&s, 56) != 0xEF53 || u32a(&s, 24) > 6 {
            return None;
        }
        let block = 1024u64 << u32a(&s, 24);
        let need = u32a(&s, 96);
        // Funzioni che cambiano la disposizione e che non conosciamo: meglio non leggere male.
        if need & !(0x2 | 0x4 | 0x40 | 0x80 | 0x100 | 0x200 | 0x2000 | 0x10 | 0x8000 | 0x20000) != 0 {
            return None;
        }
        let wide = need & 0x80 != 0;
        let desc = if wide { (u16a(&s, 254) as usize).max(64) } else { 32 };
        let hi = |o: usize| if wide { (u32a(&s, o) as u64) << 32 } else { 0 };
        let blocks = u32a(&s, 4) as u64 | hi(0x150);
        let (bpg, per_group) = (u32a(&s, 32) as u64, u32a(&s, 40));
        if bpg == 0 || per_group == 0 || need & 0x10 != 0 {
            return None;
        }
        let first = u32a(&s, 20) as u64;
        let groups = (blocks - first).div_ceil(bpg) as usize;
        let mut d = Vec::new();
        d.try_reserve_exact(groups * desc).ok()?;
        d.resize(groups * desc, 0);
        read_bytes(&*dev, (first + 1) * block, &mut d).ok()?;
        let tables = d.chunks_exact(desc).map(|g| u32a(g, 8) as u64 | if wide { (u32a(g, 40) as u64) << 32 } else { 0 }).collect();
        Some(Ext4 {
            dev,
            block,
            per_group,
            inode: if u32a(&s, 76) == 0 { 128 } else { u16a(&s, 88) as u64 },
            tables,
            total: blocks * block,
            free: (u32a(&s, 12) as u64 | hi(0x158)) * block,
            label: String::from_utf8_lossy(&s[120..136]).trim_end_matches('\0').into(),
        })
    }

    pub fn total_bytes(&self) -> u64 {
        self.total
    }
    pub fn free_bytes(&self) -> u64 {
        self.free
    }

    fn node(&self, n: u32) -> R<Node> {
        let (g, i) = ((n.wrapping_sub(1) / self.per_group) as usize, (n.wrapping_sub(1) % self.per_group) as u64);
        let mut b = [0u8; 128];
        read_bytes(&*self.dev, self.tables.get(g).ok_or(BAD)? * self.block + i * self.inode, &mut b)?;
        let mode = u16a(&b, 0);
        Ok(Node { mode, size: u32a(&b, 4) as u64 | (u32a(&b, 108) as u64) << 32, time: u32a(&b, 16), flags: u32a(&b, 32), map: b[40..100].try_into().unwrap() })
    }

    fn at(&self, n: u64) -> R<Vec<u8>> {
        let mut b = vec![0u8; self.block as usize];
        self.dev.read(n * self.block / 512, &mut b)?;
        Ok(b)
    }

    fn extents(&self, b: &[u8], depth: u16, out: &mut Vec<Run>) -> R<()> {
        if u16a(b, 0) != 0xF30A || u16a(b, 6) > depth || (u16a(b, 2) as usize + 1) * 12 > b.len() {
            return Err(BAD);
        }
        for e in b[12..].chunks_exact(12).take(u16a(b, 2) as usize) {
            if u16a(b, 6) == 0 {
                let n = u16a(e, 4) as u64;
                // Oltre 32768: riservato ma mai scritto, quindi zeri.
                if n <= 32768 {
                    out.push((u32a(e, 0) as u64, u32a(e, 8) as u64 | (u16a(e, 6) as u64) << 32, n));
                }
            } else {
                let next = self.at(u32a(e, 4) as u64 | (u16a(e, 8) as u64) << 32)?;
                self.extents(&next, u16a(b, 6) - 1, out)?;
            }
        }
        Ok(())
    }

    /// Lo schema di ext2 ed ext3: blocchi diretti e rimandi a uno, due e tre livelli.
    fn blocks(&self, at: u32, level: u32, v: &mut u64, end: u64, out: &mut Vec<Run>) -> R<()> {
        let span = (self.block / 4).pow(level);
        if at == 0 {
            *v += span;
            return Ok(());
        }
        if level == 0 {
            match out.last_mut() {
                Some(r) if r.0 + r.2 == *v && r.1 + r.2 == at as u64 => r.2 += 1,
                _ => out.push((*v, at as u64, 1)),
            }
            *v += 1;
            return Ok(());
        }
        for p in self.at(at as u64)?.chunks_exact(4) {
            if *v >= end {
                break;
            }
            self.blocks(u32a(p, 0), level - 1, v, end, out)?;
        }
        Ok(())
    }

    fn runs(&self, n: &Node) -> R<Vec<Run>> {
        let mut out = Vec::new();
        if n.flags & 0x80000 != 0 {
            self.extents(&n.map, 5, &mut out)?;
        } else {
            let (mut v, end) = (0, n.size.div_ceil(self.block));
            for i in 0..15 {
                if v >= end {
                    break;
                }
                self.blocks(u32a(&n.map, i * 4), (i as u32).saturating_sub(11), &mut v, end, &mut out)?;
            }
        }
        out.sort_by_key(|r| r.0);
        Ok(out)
    }

    fn read_runs(&self, runs: &[Run], at: u64, buf: &mut [u8]) -> R<()> {
        let mut o = 0;
        while o < buf.len() {
            let p = at + o as u64;
            let v = p / self.block;
            let i = runs.partition_point(|r| r.0 <= v);
            let here = runs.get(i.wrapping_sub(1)).filter(|r| v < r.0 + r.2);
            let end = here.map(|r| r.0 + r.2).or(runs.get(i).map(|r| r.0)).unwrap_or(u64::MAX / self.block);
            let k = ((end * self.block - p) as usize).min(buf.len() - o);
            match here {
                Some(r) => read_bytes(&*self.dev, r.1 * self.block + p - r.0 * self.block, &mut buf[o..o + k])?,
                None => buf[o..o + k].fill(0),
            }
            o += k;
        }
        Ok(())
    }

    fn whole(&self, n: &Node) -> R<Vec<u8>> {
        if n.flags & 0x1000_0000 != 0 || n.mode & 0xF000 == 0xA000 && n.size < 60 {
            return Ok(n.map[..(n.size as usize).min(60)].to_vec());
        }
        let mut b = Vec::new();
        b.try_reserve_exact(n.size as usize).map_err(|_| "memoria esaurita")?;
        b.resize(n.size as usize, 0);
        self.read_runs(&self.runs(n)?, 0, &mut b)?;
        Ok(b)
    }

    fn names(&self, dir: &Node) -> R<Vec<(String, u32)>> {
        if !dir.is_dir() {
            return Err("non e' una cartella");
        }
        let d = self.whole(dir)?;
        let mut out = Vec::new();
        for b in d.chunks(self.block as usize) {
            let mut o = 0;
            while o + 8 <= b.len() {
                let len = u16a(b, o + 4) as usize;
                if len < 8 || o + len > b.len() {
                    break;
                }
                let (n, name) = (u32a(b, o), &b[o + 8..(o + 8 + b[o + 6] as usize).min(o + len)]);
                if n != 0 && name != b"." && name != b".." && !name.is_empty() {
                    out.push((String::from_utf8_lossy(name).into_owned(), n));
                }
                o += len;
            }
        }
        Ok(out)
    }

    /// Il nodo di un percorso, seguendo i collegamenti dentro lo stesso disco.
    fn find(&self, path: &str) -> R<Node> {
        let mut parts: Vec<String> = path.split('/').filter(|p| !p.is_empty()).rev().map(String::from).collect();
        let mut trail: Vec<u32> = vec![2];
        let mut hops = 0;
        while let Some(p) = parts.pop() {
            if p == "." {
                continue;
            }
            if p == ".." {
                if trail.len() > 1 {
                    trail.pop();
                }
                continue;
            }
            let dir = self.node(*trail.last().unwrap())?;
            let n = self.names(&dir)?.into_iter().find(|e| e.0 == p).ok_or("file non trovato")?.1;
            let node = self.node(n)?;
            if node.mode & 0xF000 == 0xA000 {
                hops += 1;
                if hops > 20 {
                    return Err("troppi collegamenti");
                }
                let to = String::from_utf8_lossy(&self.whole(&node)?).into_owned();
                if to.starts_with('/') {
                    trail.truncate(1);
                }
                parts.extend(to.split('/').filter(|p| !p.is_empty()).rev().map(String::from));
                continue;
            }
            trail.push(n);
        }
        self.node(*trail.last().unwrap())
    }

    pub fn list(&self, path: &str) -> R<Vec<VEntry>> {
        let base = path.trim_end_matches('/');
        let mut out = Vec::new();
        for (name, n) in self.names(&self.find(path)?)? {
            let Ok(mut node) = self.node(n) else { continue };
            if node.mode & 0xF000 == 0xA000 {
                let Ok(to) = self.find(&alloc::format!("{base}/{name}")) else { continue };
                node = to;
            }
            if node.is_dir() || node.mode & 0xF000 == 0x8000 {
                out.push(VEntry { name, is_dir: node.is_dir(), size: if node.is_dir() { 0 } else { node.size }, perm: None, owner: None, modified: crate::time::local(node.time as u64).to_fat() });
            }
        }
        Ok(out)
    }

    fn file(&self, path: &str) -> R<Node> {
        let n = self.find(path)?;
        if n.is_dir() {
            return Err("e' una cartella");
        }
        if n.flags & 0x800 != 0 {
            return Err("file cifrato");
        }
        Ok(n)
    }

    pub fn read(&self, path: &str) -> R<Vec<u8>> {
        self.whole(&self.file(path)?)
    }

    pub fn open_file(self: &Arc<Ext4>, path: &str) -> R<(u64, Arc<dyn BlockDev>)> {
        let n = self.file(path)?;
        if n.flags & 0x1000_0000 != 0 {
            let b = self.whole(&n)?;
            return Ok((b.len() as u64, RamDisk::from(b)));
        }
        Ok((n.size, Arc::new(File { fs: self.clone(), runs: self.runs(&n)?, size: n.size })))
    }
}

struct File {
    fs: Arc<Ext4>,
    runs: Vec<Run>,
    size: u64,
}

impl BlockDev for File {
    fn sectors(&self) -> u64 {
        self.size.div_ceil(512)
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        self.fs.read_runs(&self.runs, lba * 512, buf)
    }
    fn write(&self, _: u64, _: &[u8]) -> R<()> {
        Err("sola lettura")
    }
}
