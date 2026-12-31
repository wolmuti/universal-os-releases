//! UFS ("Universale File System"): il file system della partizione di sistema.
//!
//! - Journaling: ogni operazione e' una transazione. I blocchi modificati vengono scritti
//!   prima nel giornale, poi viene scritto un record di commit e solo dopo i blocchi vanno
//!   al loro posto. Se la corrente salta a meta', al montaggio successivo il giornale viene
//!   rigiocato (o scartato se il commit non c'e'): il file system resta sempre coerente.
//! - Permessi in stile Unix: proprietario, gruppo e bit rwx per proprietario/gruppo/altri.
//!
//! Layout (blocchi da 4 KiB): 0 superblocco | giornale | bitmap | tabella inode | dati.

use crate::block::BlockDev;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

pub const BS: usize = 4096;
const SPB: u64 = (BS / 512) as u64;
const MAGIC: &[u8; 8] = b"UFS-OSU1";
const J_DESC: u32 = 0x4A44_4553; // "JDES"
const J_COMMIT: u32 = 0x4A43_4F4D; // "JCOM"
const INODE_SIZE: usize = 256;
const IPB: u32 = (BS / INODE_SIZE) as u32;
const DIRECT: usize = 12;
const PTRS: usize = BS / 8;
const DENT: usize = 256;
const ROOT: u32 = 1;

pub const S_DIR: u16 = 0o040000;
pub const S_FILE: u16 = 0o100000;

#[derive(Clone, Copy, Default)]
pub struct Inode {
    pub mode: u16,
    pub uid: u16,
    pub gid: u16,
    pub links: u16,
    pub size: u64,
    pub ctime: u32,
    pub mtime: u32,
    direct: [u64; DIRECT],
    indirect: u64,
    dindirect: u64,
    /// Terzo livello, per i file oltre 1 GB (dalla 1.0).
    tindirect: u64,
}

impl Inode {
    fn load(b: &[u8]) -> Inode {
        let u16a = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
        let u32a = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let u64a = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let mut direct = [0u64; DIRECT];
        for (i, d) in direct.iter_mut().enumerate() {
            *d = u64a(32 + i * 8);
        }
        Inode {
            mode: u16a(0),
            uid: u16a(2),
            gid: u16a(4),
            links: u16a(6),
            size: u64a(8),
            ctime: u32a(16),
            mtime: u32a(20),
            direct,
            indirect: u64a(32 + DIRECT * 8),
            dindirect: u64a(40 + DIRECT * 8),
            tindirect: u64a(48 + DIRECT * 8),
        }
    }

    fn store(&self, b: &mut [u8]) {
        b.fill(0);
        b[0..2].copy_from_slice(&self.mode.to_le_bytes());
        b[2..4].copy_from_slice(&self.uid.to_le_bytes());
        b[4..6].copy_from_slice(&self.gid.to_le_bytes());
        b[6..8].copy_from_slice(&self.links.to_le_bytes());
        b[8..16].copy_from_slice(&self.size.to_le_bytes());
        b[16..20].copy_from_slice(&self.ctime.to_le_bytes());
        b[20..24].copy_from_slice(&self.mtime.to_le_bytes());
        for (i, d) in self.direct.iter().enumerate() {
            b[32 + i * 8..40 + i * 8].copy_from_slice(&d.to_le_bytes());
        }
        b[32 + DIRECT * 8..40 + DIRECT * 8].copy_from_slice(&self.indirect.to_le_bytes());
        b[40 + DIRECT * 8..48 + DIRECT * 8].copy_from_slice(&self.dindirect.to_le_bytes());
        b[48 + DIRECT * 8..56 + DIRECT * 8].copy_from_slice(&self.tindirect.to_le_bytes());
    }

    pub fn is_dir(&self) -> bool {
        self.mode & 0o170000 == S_DIR
    }

    pub fn perm_string(&self) -> String {
        let mut s = String::from(if self.is_dir() { "d" } else { "-" });
        for shift in [6, 3, 0] {
            let p = (self.mode >> shift) & 7;
            s.push(if p & 4 != 0 { 'r' } else { '-' });
            s.push(if p & 2 != 0 { 'w' } else { '-' });
            s.push(if p & 1 != 0 { 'x' } else { '-' });
        }
        s
    }
}

#[derive(Clone, Debug)]
pub struct DirEntry {
    pub name: String,
    pub ino: u32,
}

/// Chi sta facendo l'operazione: serve al controllo dei permessi.
#[derive(Clone, Copy)]
pub struct Cred {
    pub uid: u16,
    pub gid: u16,
}

pub const ROOT_CRED: Cred = Cred { uid: 0, gid: 0 };

struct Super {
    blocks: u64,
    journal_start: u64,
    journal_len: u64,
    bitmap_start: u64,
    bitmap_len: u64,
    itable_start: u64,
    inodes: u32,
    data_start: u64,
    seq: u64,
}

pub struct Ufs {
    dev: Arc<dyn BlockDev>,
    sb: Super,
    /// Blocchi modificati nella transazione in corso.
    txn: BTreeMap<u64, Vec<u8>>,
    pub replayed: usize,
    /// Da dove cominciare a cercare un blocco libero.
    hint: u64,
    /// Da dove cercare un inode libero.
    ihint: u32,
    /// Blocchi tenuti per un file lungo che si sta scrivendo (solo in memoria: se manca la
    /// corrente tornano liberi da soli), con le relative maschere della bitmap.
    held: Vec<u64>,
    mask: BTreeMap<u64, Vec<u8>>,
    /// Come `mask`, per il file che si scrive in tanto tempo con `reserve`.
    aside: BTreeMap<u64, Vec<u8>>,
}

const R: u16 = 4;
const W: u16 = 2;
const X: u16 = 1;

impl Ufs {
    fn raw_read(dev: &dyn BlockDev, b: u64) -> Result<Vec<u8>, &'static str> {
        let mut buf = vec![0u8; BS];
        dev.read(b * SPB, &mut buf)?;
        Ok(buf)
    }

    fn raw_write(dev: &dyn BlockDev, b: u64, data: &[u8]) -> Result<(), &'static str> {
        dev.write(b * SPB, data)
    }

    pub fn format(dev: Arc<dyn BlockDev>, owner: Cred) -> Result<(), &'static str> {
        let blocks = dev.sectors() / SPB;
        if blocks < 512 {
            return Err("partizione troppo piccola");
        }
        let journal_len = (blocks / 32).clamp(64, 2048);
        let inodes = ((blocks / 4) as u32).clamp(256, 262_144) / IPB * IPB;
        let bitmap_len = blocks.div_ceil(BS as u64 * 8);
        let journal_start = 1;
        let bitmap_start = journal_start + journal_len;
        let itable_start = bitmap_start + bitmap_len;
        let data_start = itable_start + (inodes / IPB) as u64;
        let zero = vec![0u8; BS];
        // Azzera giornale, bitmap e tabella degli inode.
        for b in journal_start..data_start {
            Self::raw_write(&*dev, b, &zero)?;
        }
        let mut sbb = vec![0u8; BS];
        sbb[0..8].copy_from_slice(MAGIC);
        for (i, v) in [blocks, journal_start, journal_len, bitmap_start, bitmap_len, itable_start, inodes as u64, data_start, 1].iter().enumerate() {
            sbb[8 + i * 8..16 + i * 8].copy_from_slice(&v.to_le_bytes());
        }
        Self::raw_write(&*dev, 0, &sbb)?;
        let mut fs = Ufs::open(dev)?;
        // Blocchi di metadati segnati come usati; inode 0 riservato.
        for b in 0..data_start {
            fs.set_bit(b, true)?;
        }
        let now = crate::time::now_local().to_fat();
        let mut root = Inode { mode: S_DIR | 0o755, uid: owner.uid, gid: owner.gid, links: 2, ctime: now, mtime: now, ..Default::default() };
        fs.put_inode(0, &Inode { mode: 0xFFFF, ..Default::default() })?;
        fs.write_dir_entries(&mut root, &[])?;
        fs.put_inode(ROOT, &root)?;
        fs.commit()
    }

    pub fn open(dev: Arc<dyn BlockDev>) -> Result<Ufs, &'static str> {
        let b = Self::raw_read(&*dev, 0)?;
        if &b[0..8] != MAGIC {
            return Err("non e' un volume UFS");
        }
        let v = |i: usize| u64::from_le_bytes(b[8 + i * 8..16 + i * 8].try_into().unwrap());
        let sb = Super {
            blocks: v(0),
            journal_start: v(1),
            journal_len: v(2),
            bitmap_start: v(3),
            bitmap_len: v(4),
            itable_start: v(5),
            inodes: v(6) as u32,
            data_start: v(7),
            seq: v(8),
        };
        let mut fs = Ufs { dev, sb, txn: BTreeMap::new(), replayed: 0, hint: 0, ihint: 2, held: Vec::new(), mask: BTreeMap::new(), aside: BTreeMap::new() };
        fs.replay()?;
        Ok(fs)
    }

    // ---- giornale ----

    /// Al montaggio: se nel giornale c'e' una transazione completa (con commit), la riapplica.
    fn replay(&mut self) -> Result<(), &'static str> {
        let js = self.sb.journal_start;
        let desc = Self::raw_read(&*self.dev, js)?;
        if u32::from_le_bytes(desc[0..4].try_into().unwrap()) != J_DESC {
            return Ok(());
        }
        let seq = u64::from_le_bytes(desc[4..12].try_into().unwrap());
        let n = u32::from_le_bytes(desc[12..16].try_into().unwrap()) as u64;
        if n == 0 || n + 2 > self.sb.journal_len {
            return Ok(());
        }
        let commit = Self::raw_read(&*self.dev, js + 1 + n)?;
        let ok = u32::from_le_bytes(commit[0..4].try_into().unwrap()) == J_COMMIT && u64::from_le_bytes(commit[4..12].try_into().unwrap()) == seq;
        if ok {
            for i in 0..n {
                let target = u64::from_le_bytes(desc[16 + i as usize * 8..24 + i as usize * 8].try_into().unwrap());
                let data = Self::raw_read(&*self.dev, js + 1 + i)?;
                Self::raw_write(&*self.dev, target, &data)?;
            }
            self.replayed = n as usize;
        }
        // Transazione completata o incompleta: in entrambi i casi il giornale si svuota.
        Self::raw_write(&*self.dev, js, &vec![0u8; BS])?;
        Ok(())
    }

    /// Scrive la transazione: giornale, commit, blocchi al loro posto, giornale vuoto.
    pub fn commit(&mut self) -> Result<(), &'static str> {
        if self.txn.is_empty() {
            return Ok(());
        }
        let blocks: Vec<(u64, Vec<u8>)> = core::mem::take(&mut self.txn).into_iter().collect();
        let max = ((self.sb.journal_len - 2) as usize).min((BS - 16) / 8);
        for chunk in blocks.chunks(max) {
            self.sb.seq += 1;
            let js = self.sb.journal_start;
            let mut all: Vec<u8> = Vec::with_capacity(chunk.len() * BS);
            let mut desc = vec![0u8; BS];
            desc[0..4].copy_from_slice(&J_DESC.to_le_bytes());
            desc[4..12].copy_from_slice(&self.sb.seq.to_le_bytes());
            desc[12..16].copy_from_slice(&(chunk.len() as u32).to_le_bytes());
            for (i, (b, data)) in chunk.iter().enumerate() {
                desc[16 + i * 8..24 + i * 8].copy_from_slice(&b.to_le_bytes());
                all.extend_from_slice(data);
            }
            Self::raw_write(&*self.dev, js + 1, &all)?;
            Self::raw_write(&*self.dev, js, &desc)?;
            let mut commit = vec![0u8; BS];
            commit[0..4].copy_from_slice(&J_COMMIT.to_le_bytes());
            commit[4..12].copy_from_slice(&self.sb.seq.to_le_bytes());
            Self::raw_write(&*self.dev, js + 1 + chunk.len() as u64, &commit)?;
            let mut i = 0;
            while i < chunk.len() {
                let mut k = 1;
                while i + k < chunk.len() && chunk[i + k].0 == chunk[i].0 + k as u64 {
                    k += 1;
                }
                Self::raw_write(&*self.dev, chunk[i].0, &all[i * BS..(i + k) * BS])?;
                i += k;
            }
            Self::raw_write(&*self.dev, js, &vec![0u8; BS])?;
        }
        Ok(())
    }

    fn abort(&mut self) {
        self.txn.clear();
    }

    fn rb(&self, b: u64) -> Result<Vec<u8>, &'static str> {
        if let Some(d) = self.txn.get(&b) {
            return Ok(d.clone());
        }
        Self::raw_read(&*self.dev, b)
    }

    fn wb(&mut self, b: u64, data: Vec<u8>) {
        self.txn.insert(b, data);
    }

    // ---- bitmap e inode ----

    fn set_bit(&mut self, b: u64, used: bool) -> Result<(), &'static str> {
        let blk = self.sb.bitmap_start + b / (BS as u64 * 8);
        if !self.txn.contains_key(&blk) {
            let d = Self::raw_read(&*self.dev, blk)?;
            self.wb(blk, d);
        }
        let d = self.txn.get_mut(&blk).unwrap();
        let i = (b % (BS as u64 * 8)) as usize;
        if used {
            d[i / 8] |= 1 << (i % 8);
        } else {
            d[i / 8] &= !(1 << (i % 8));
        }
        Ok(())
    }

    fn alloc_block(&mut self) -> Result<u64, &'static str> {
        let per = BS as u64 * 8;
        let start = self.hint / per;
        for i in 0..=self.sb.bitmap_len {
            let k = (start + i) % self.sb.bitmap_len;
            let blk = self.sb.bitmap_start + k;
            let from = if i == 0 { (self.hint % per) as usize / 8 } else { 0 };
            let found = {
                let tmp;
                let d: &[u8] = match self.txn.get(&blk) {
                    Some(d) => d,
                    None => {
                        tmp = Self::raw_read(&*self.dev, blk)?;
                        &tmp
                    }
                };
                let kept = |l: &BTreeMap<u64, Vec<u8>>, j: usize| l.get(&blk).map_or(0, |m| m[j]);
                let free = |j: usize, x: u8| x | kept(&self.mask, j) | kept(&self.aside, j);
                d[from..].iter().enumerate().find(|(j, x)| free(from + j, **x) != 0xFF).map(|(j, x)| (from + j, free(from + j, *x).trailing_ones() as u64))
            };
            if let Some((byte, bit)) = found {
                let b = k * per + byte as u64 * 8 + bit;
                if b >= self.sb.blocks {
                    continue;
                }
                self.set_bit(b, true)?;
                self.wb(b, vec![0u8; BS]);
                self.hint = b + 1;
                return Ok(b);
            }
        }
        Err("spazio esaurito")
    }

    /// Dove stanno sul disco i dati di un file: (dimensione, [(primo settore, settori)]).
    pub fn extents(&self, path: &str, who: Cred) -> Result<(u64, Vec<(u64, u64)>), &'static str> {
        let (_, n) = self.lookup(path, who)?;
        if !Self::allowed(&n, who, R) {
            return Err("permesso negato");
        }
        let mut out: Vec<(u64, u64)> = Vec::new();
        for b in self.file_blocks(&n)? {
            let l = b * SPB;
            match out.last_mut() {
                Some(x) if x.0 + x.1 == l => x.1 += SPB,
                _ => out.push((l, SPB)),
            }
        }
        Ok((n.size, out))
    }

    pub fn device(&self) -> Arc<dyn BlockDev> {
        self.dev.clone()
    }

    pub fn get_inode(&self, ino: u32) -> Result<Inode, &'static str> {
        if ino >= self.sb.inodes {
            return Err("inode non valido");
        }
        let blk = self.sb.itable_start + (ino / IPB) as u64;
        let d = self.rb(blk)?;
        let o = (ino % IPB) as usize * INODE_SIZE;
        Ok(Inode::load(&d[o..o + INODE_SIZE]))
    }

    fn put_inode(&mut self, ino: u32, n: &Inode) -> Result<(), &'static str> {
        let blk = self.sb.itable_start + (ino / IPB) as u64;
        let mut d = self.rb(blk)?;
        let o = (ino % IPB) as usize * INODE_SIZE;
        n.store(&mut d[o..o + INODE_SIZE]);
        self.wb(blk, d);
        Ok(())
    }

    fn alloc_inode(&mut self) -> Result<u32, &'static str> {
        for ino in (self.ihint.max(2)..self.sb.inodes).chain(2..self.ihint.max(2)) {
            if self.get_inode(ino)?.mode == 0 {
                self.ihint = ino + 1;
                return Ok(ino);
            }
        }
        Err("troppi file")
    }

    // ---- blocchi di un file ----

    /// Puntatori di un blocco indiretto; con `level` > 0 scende di altrettanti livelli.
    fn tree(&self, b: u64, level: u32, count: usize, data: &mut Vec<u64>, meta: &mut Vec<u64>) -> Result<(), &'static str> {
        if b == 0 {
            return Ok(());
        }
        meta.push(b);
        let d = self.rb(b)?;
        let span = PTRS.pow(level);
        for i in 0..count.div_ceil(span).min(PTRS) {
            let p = u64::from_le_bytes(d[i * 8..i * 8 + 8].try_into().unwrap());
            if level == 0 {
                data.push(p);
            } else {
                self.tree(p, level - 1, (count - i * span).min(span), data, meta)?;
            }
        }
        Ok(())
    }

    /// Blocchi dei dati, in ordine, e blocchi che ne tengono l'elenco.
    fn all_blocks(&self, n: &Inode) -> Result<(Vec<u64>, Vec<u64>), &'static str> {
        let mut left = (n.size as usize).div_ceil(BS);
        let mut v = Vec::with_capacity(left);
        let mut meta = Vec::new();
        v.extend_from_slice(&n.direct[..left.min(DIRECT)]);
        left -= left.min(DIRECT);
        for (level, b) in [n.indirect, n.dindirect, n.tindirect].into_iter().enumerate() {
            if left == 0 {
                break;
            }
            let k = left.min(PTRS.pow(level as u32 + 1));
            self.tree(b, level as u32, k, &mut v, &mut meta)?;
            left -= k;
        }
        Ok((v, meta))
    }

    fn file_blocks(&self, n: &Inode) -> Result<Vec<u64>, &'static str> {
        Ok(self.all_blocks(n)?.0)
    }

    fn free_blocks(&mut self, n: &mut Inode) -> Result<(), &'static str> {
        let (data, meta) = self.all_blocks(n)?;
        for b in data.into_iter().chain(meta) {
            self.set_bit(b, false)?;
        }
        n.direct = [0; DIRECT];
        (n.indirect, n.dindirect, n.tindirect) = (0, 0, 0);
        n.size = 0;
        Ok(())
    }

    /// Scrive un blocco con l'elenco `list` (o l'albero sotto di lui) e ne dice il numero. Sono
    /// blocchi nuovi, che nessuno usa finche' l'inode non cambia: nei file lunghi si scrivono
    /// subito, cosi' la transazione resta corta e sta tutta nel giornale.
    fn put_tree(&mut self, list: &[u64], level: u32, direct: bool) -> Result<u64, &'static str> {
        let mut d = vec![0u8; BS];
        for (i, part) in list.chunks(PTRS.pow(level)).enumerate() {
            let p = if level == 0 { part[0] } else { self.put_tree(part, level - 1, direct)? };
            d[i * 8..i * 8 + 8].copy_from_slice(&p.to_le_bytes());
        }
        let b = self.alloc_block()?;
        if direct {
            self.txn.remove(&b);
            Self::raw_write(&*self.dev, b, &d)?;
        } else {
            self.wb(b, d);
        }
        Ok(b)
    }

    /// Fa puntare l'inode ai blocchi dati.
    fn link_blocks(&mut self, n: &mut Inode, blocks: &[u64]) -> Result<(), &'static str> {
        n.direct = [0; DIRECT];
        (n.indirect, n.dindirect, n.tindirect) = (0, 0, 0);
        let k = blocks.len().min(DIRECT);
        n.direct[..k].copy_from_slice(&blocks[..k]);
        let mut rest = &blocks[k..];
        for level in 0..3 {
            if rest.is_empty() {
                break;
            }
            let (now, later) = rest.split_at(rest.len().min(PTRS.pow(level + 1)));
            let b = self.put_tree(now, level, blocks.len() > DIRECT + PTRS)?;
            *[&mut n.indirect, &mut n.dindirect, &mut n.tindirect][level as usize] = b;
            rest = later;
        }
        if rest.is_empty() { Ok(()) } else { Err("file troppo grande") }
    }

    fn set_content(&mut self, n: &mut Inode, data: &[u8]) -> Result<(), &'static str> {
        let count = data.len().div_ceil(BS);
        // I blocchi vecchi si liberano solo dopo avere occupato i nuovi.
        let mut old = *n;
        let mut blocks = Vec::with_capacity(count);
        // Contenuti lunghi: prima i dati in blocchi nuovi (scritti direttamente, a tratti), poi i
        // metadati con il giornale. Se la corrente salta il file resta quello di prima.
        let direct = data.len() > 65536;
        if direct {
            for _ in 0..count {
                let b = self.alloc_block()?;
                self.txn.remove(&b);
                blocks.push(b);
            }
            let mut i = 0;
            while i < count {
                let mut k = 1;
                while i + k < count && k < 256 && blocks[i + k] == blocks[i] + k as u64 {
                    k += 1;
                }
                let part = &data[i * BS..((i + k) * BS).min(data.len())];
                if part.len() == k * BS {
                    Self::raw_write(&*self.dev, blocks[i], part)?;
                } else {
                    let mut t = part.to_vec();
                    t.resize(k * BS, 0);
                    Self::raw_write(&*self.dev, blocks[i], &t)?;
                }
                i += k;
            }
        }
        for i in 0..if direct { 0 } else { count } {
            let b = self.alloc_block()?;
            let mut buf = vec![0u8; BS];
            let s = i * BS;
            let e = (s + BS).min(data.len());
            buf[..e - s].copy_from_slice(&data[s..e]);
            self.wb(b, buf);
            blocks.push(b);
        }
        self.link_blocks(n, &blocks)?;
        self.free_blocks(&mut old)?;
        n.size = data.len() as u64;
        n.mtime = crate::time::now_local().to_fat();
        Ok(())
    }

    fn content(&self, n: &Inode) -> Result<Vec<u8>, &'static str> {
        let blocks = self.file_blocks(n)?;
        let mut out = vec![0u8; blocks.len() * BS];
        let mut i = 0;
        while i < blocks.len() {
            if let Some(d) = self.txn.get(&blocks[i]) {
                out[i * BS..(i + 1) * BS].copy_from_slice(d);
                i += 1;
                continue;
            }
            let mut k = 1;
            while i + k < blocks.len() && k < 256 && blocks[i + k] == blocks[i] + k as u64 && !self.txn.contains_key(&blocks[i + k]) {
                k += 1;
            }
            self.dev.read(blocks[i] * SPB, &mut out[i * BS..(i + k) * BS])?;
            i += k;
        }
        out.truncate(n.size as usize);
        Ok(out)
    }

    // ---- cartelle ----

    fn dir_entries(&self, n: &Inode) -> Result<Vec<DirEntry>, &'static str> {
        let data = self.content(n)?;
        let mut v = Vec::new();
        for e in data.chunks(DENT) {
            let ino = u32::from_le_bytes(e[0..4].try_into().unwrap());
            let len = e[4] as usize;
            if ino != 0 && len > 0 && 5 + len <= DENT {
                v.push(DirEntry { name: String::from_utf8_lossy(&e[5..5 + len]).into_owned(), ino });
            }
        }
        Ok(v)
    }

    fn write_dir_entries(&mut self, n: &mut Inode, list: &[DirEntry]) -> Result<(), &'static str> {
        let mut data = vec![0u8; list.len() * DENT];
        for (i, e) in list.iter().enumerate() {
            let o = i * DENT;
            data[o..o + 4].copy_from_slice(&e.ino.to_le_bytes());
            let nb = e.name.as_bytes();
            data[o + 4] = nb.len() as u8;
            data[o + 5..o + 5 + nb.len()].copy_from_slice(nb);
        }
        self.set_content(n, &data)
    }

    fn allowed(n: &Inode, who: Cred, want: u16) -> bool {
        if who.uid == 0 {
            return true;
        }
        let bits = if who.uid == n.uid {
            n.mode >> 6
        } else if who.gid == n.gid {
            n.mode >> 3
        } else {
            n.mode
        } & 7;
        bits & want == want
    }

    fn lookup(&self, path: &str, who: Cred) -> Result<(u32, Inode), &'static str> {
        let mut ino = ROOT;
        let mut n = self.get_inode(ROOT)?;
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if !n.is_dir() {
                return Err("non e' una cartella");
            }
            if !Self::allowed(&n, who, X) {
                return Err("permesso negato");
            }
            let e = self.dir_entries(&n)?.into_iter().find(|e| e.name == part).ok_or("file non trovato")?;
            ino = e.ino;
            n = self.get_inode(ino)?;
        }
        Ok((ino, n))
    }

    fn split(path: &str) -> (String, String) {
        let p = path.trim_end_matches('/');
        match p.rfind('/') {
            Some(i) => (String::from(if i == 0 { "/" } else { &p[..i] }), String::from(&p[i + 1..])),
            None => (String::from("/"), String::from(p)),
        }
    }

    fn check_name(name: &str) -> Result<(), &'static str> {
        if name.is_empty() || name.len() > DENT - 5 || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
            return Err("nome non valido");
        }
        Ok(())
    }

    // ---- operazioni pubbliche ----

    pub fn list(&self, path: &str, who: Cred) -> Result<Vec<(DirEntry, Inode)>, &'static str> {
        let (_, n) = self.lookup(path, who)?;
        if !n.is_dir() {
            return Err("non e' una cartella");
        }
        if !Self::allowed(&n, who, R) {
            return Err("permesso negato");
        }
        let mut out = Vec::new();
        for e in self.dir_entries(&n)? {
            let i = self.get_inode(e.ino)?;
            out.push((e, i));
        }
        Ok(out)
    }

    pub fn stat(&self, path: &str, who: Cred) -> Result<Inode, &'static str> {
        Ok(self.lookup(path, who)?.1)
    }

    pub fn read(&self, path: &str, who: Cred) -> Result<Vec<u8>, &'static str> {
        let (_, n) = self.lookup(path, who)?;
        if n.is_dir() {
            return Err("e' una cartella");
        }
        if !Self::allowed(&n, who, R) {
            return Err("permesso negato");
        }
        self.content(&n)
    }

    fn create(&mut self, path: &str, who: Cred, mode: u16, data: Option<&[u8]>) -> Result<(), &'static str> {
        let (parent, name) = Self::split(path);
        Self::check_name(&name)?;
        let (pino, mut pn) = self.lookup(&parent, who)?;
        if !pn.is_dir() {
            return Err("non e' una cartella");
        }
        if !Self::allowed(&pn, who, W | X) {
            return Err("permesso negato");
        }
        let mut list = self.dir_entries(&pn)?;
        if list.iter().any(|e| e.name == name) {
            return Err("esiste gia'");
        }
        let ino = self.alloc_inode()?;
        let now = crate::time::now_local().to_fat();
        let mut n = Inode { mode, uid: who.uid, gid: who.gid, links: 1, ctime: now, mtime: now, ..Default::default() };
        if mode & 0o170000 == S_DIR {
            n.links = 2;
            self.write_dir_entries(&mut n, &[])?;
        } else if let Some(d) = data {
            self.set_content(&mut n, d)?;
        }
        self.put_inode(ino, &n)?;
        list.push(DirEntry { name, ino });
        self.write_dir_entries(&mut pn, &list)?;
        pn.mtime = now;
        self.put_inode(pino, &pn)
    }

    fn txn<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, &'static str>) -> Result<T, &'static str> {
        match f(self) {
            Ok(v) => {
                self.commit()?;
                Ok(v)
            }
            Err(e) => {
                self.abort();
                Err(e)
            }
        }
    }

    pub fn mkdir(&mut self, path: &str, who: Cred, perm: u16) -> Result<(), &'static str> {
        self.txn(|fs| fs.create(path, who, S_DIR | (perm & 0o777), None))
    }

    pub fn write(&mut self, path: &str, who: Cred, data: &[u8]) -> Result<(), &'static str> {
        self.txn(|fs| match fs.lookup(path, who) {
            Ok((ino, mut n)) => {
                if n.is_dir() {
                    return Err("e' una cartella");
                }
                if !Self::allowed(&n, who, W) {
                    return Err("permesso negato");
                }
                fs.set_content(&mut n, data)?;
                fs.put_inode(ino, &n)
            }
            Err("file non trovato") => fs.create(path, who, S_FILE | 0o644, Some(data)),
            Err(e) => Err(e),
        })
    }

    // ---- file lunghi, scritti un pezzo per volta ----

    /// Tiene da parte lo spazio per `size` byte. Una sola prenotazione per volta.
    pub fn hold(&mut self, size: u64) -> Result<(), &'static str> {
        self.release();
        let r = self.hold_blocks((size as usize).div_ceil(BS));
        if r.is_err() {
            self.release();
        }
        r
    }

    fn hold_blocks(&mut self, count: usize) -> Result<(), &'static str> {
        let per = BS as u64 * 8;
        let start = self.hint / per;
        self.held.reserve_exact(count);
        for i in 0..self.sb.bitmap_len {
            let k = (start + i) % self.sb.bitmap_len;
            let blk = self.sb.bitmap_start + k;
            let d = self.rb(blk)?;
            let mut m = vec![0u8; BS];
            for b in 0..per {
                let (j, bit) = (b as usize / 8, 1u8 << (b % 8));
                if self.held.len() == count || k * per + b >= self.sb.blocks {
                    break;
                }
                if (d[j] | self.aside.get(&blk).map_or(0, |a| a[j])) & bit == 0 {
                    m[j] |= bit;
                    self.held.push(k * per + b);
                }
            }
            self.mask.insert(blk, m);
            if self.held.len() == count {
                return Ok(());
            }
        }
        Err("spazio esaurito")
    }

    pub fn release(&mut self) {
        self.held = Vec::new();
        self.mask.clear();
    }

    /// Posto per un file che arriva piano (il modello di Wolmuti AI), mentre gli altri si salvano
    /// con `hold`. Uno solo alla volta; finisce con `settle` o `forsake`.
    pub fn reserve(&mut self, size: u64) -> Result<Vec<u64>, &'static str> {
        self.aside.clear();
        let (held, mask) = (core::mem::take(&mut self.held), core::mem::take(&mut self.mask));
        // I blocchi degli altri restano fuori anche da questa ricerca.
        self.aside = mask;
        let r = self.hold_blocks((size as usize).div_ceil(BS));
        let mine = core::mem::take(&mut self.mask);
        self.mask = core::mem::replace(&mut self.aside, mine);
        let blocks = core::mem::replace(&mut self.held, held);
        r.inspect_err(|_| self.aside.clear()).map(|_| blocks)
    }

    pub fn write_reserved(&self, blocks: &[u64], off: u64, data: &[u8]) -> Result<(), &'static str> {
        Self::spread(&*self.dev, blocks, off, data)
    }

    pub fn settle(&mut self, path: &str, who: Cred, size: u64, blocks: Vec<u64>) -> Result<(), &'static str> {
        let r = self.adopt_blocks(path, who, size, &blocks);
        self.aside.clear();
        r
    }

    pub fn forsake(&mut self) {
        self.aside.clear();
    }

    /// Scrive nello spazio tenuto da parte; `off` e' multiplo di un blocco.
    pub fn write_held(&mut self, off: u64, data: &[u8]) -> Result<(), &'static str> {
        Self::spread(&*self.dev, &self.held, off, data)
    }

    fn spread(dev: &dyn BlockDev, held: &[u64], off: u64, data: &[u8]) -> Result<(), &'static str> {
        let first = off as usize / BS;
        let blocks = held.get(first..first + data.len().div_ceil(BS)).ok_or("scrittura fuori dal file")?;
        let mut i = 0;
        while i < blocks.len() {
            let mut k = 1;
            while i + k < blocks.len() && k < 256 && blocks[i + k] == blocks[i] + k as u64 {
                k += 1;
            }
            let part = &data[i * BS..((i + k) * BS).min(data.len())];
            if part.len() == k * BS {
                Self::raw_write(dev, blocks[i], part)?;
            } else {
                let mut t = part.to_vec();
                t.resize(k * BS, 0);
                Self::raw_write(dev, blocks[i], &t)?;
            }
            i += k;
        }
        Ok(())
    }

    /// Il file `path` prende i blocchi tenuti da parte: fino a qui resta quello di prima.
    pub fn adopt(&mut self, path: &str, who: Cred, size: u64) -> Result<(), &'static str> {
        let blocks = core::mem::take(&mut self.held);
        let r = self.adopt_blocks(path, who, size, &blocks);
        self.release();
        r
    }

    fn adopt_blocks(&mut self, path: &str, who: Cred, size: u64, blocks: &[u64]) -> Result<(), &'static str> {
        self.txn(|fs| {
            for &b in blocks {
                fs.set_bit(b, true)?;
            }
            if fs.lookup(path, who).is_err() {
                fs.create(path, who, S_FILE | 0o644, Some(&[]))?;
            }
            let (ino, mut n) = fs.lookup(path, who)?;
            if n.is_dir() || blocks.len() != (size as usize).div_ceil(BS) {
                return Err("nome non valido");
            }
            let mut old = n;
            fs.link_blocks(&mut n, blocks)?;
            fs.free_blocks(&mut old)?;
            n.size = size;
            n.mtime = crate::time::now_local().to_fat();
            fs.put_inode(ino, &n)
        })
    }

    pub fn remove(&mut self, path: &str, who: Cred) -> Result<(), &'static str> {
        self.txn(|fs| fs.remove_inner(path, who))
    }

    fn remove_inner(&mut self, path: &str, who: Cred) -> Result<(), &'static str> {
        let (parent, name) = Self::split(path);
        let (pino, mut pn) = self.lookup(&parent, who)?;
        if !Self::allowed(&pn, who, W | X) {
            return Err("permesso negato");
        }
        let (ino, mut n) = self.lookup(path, who)?;
        if ino == ROOT {
            return Err("non si puo' eliminare la radice");
        }
        if n.is_dir() {
            for e in self.dir_entries(&n)? {
                let child = if path.ends_with('/') { alloc::format!("{path}{}", e.name) } else { alloc::format!("{path}/{}", e.name) };
                self.remove_inner(&child, who)?;
            }
            n = self.get_inode(ino)?;
        }
        self.free_blocks(&mut n)?;
        self.put_inode(ino, &Inode::default())?;
        let list: Vec<DirEntry> = self.dir_entries(&pn)?.into_iter().filter(|e| e.name != name).collect();
        self.write_dir_entries(&mut pn, &list)?;
        self.put_inode(pino, &pn)
    }

    pub fn rename(&mut self, path: &str, new_name: &str, who: Cred) -> Result<(), &'static str> {
        Self::check_name(new_name)?;
        self.txn(|fs| {
            let (parent, name) = Self::split(path);
            let (pino, mut pn) = fs.lookup(&parent, who)?;
            if !Self::allowed(&pn, who, W | X) {
                return Err("permesso negato");
            }
            let mut list = fs.dir_entries(&pn)?;
            if list.iter().any(|e| e.name == new_name) {
                return Err("esiste gia'");
            }
            let e = list.iter_mut().find(|e| e.name == name).ok_or("file non trovato")?;
            e.name = String::from(new_name);
            fs.write_dir_entries(&mut pn, &list)?;
            fs.put_inode(pino, &pn)
        })
    }

    /// Cambia i permessi: solo il proprietario o l'amministratore.
    pub fn chmod(&mut self, path: &str, perm: u16, who: Cred) -> Result<(), &'static str> {
        self.txn(|fs| {
            let (ino, mut n) = fs.lookup(path, who)?;
            if who.uid != 0 && who.uid != n.uid {
                return Err("solo il proprietario puo' cambiare i permessi");
            }
            n.mode = (n.mode & 0o170000) | (perm & 0o777);
            fs.put_inode(ino, &n)
        })
    }

    pub fn chown(&mut self, path: &str, uid: u16, gid: u16, who: Cred) -> Result<(), &'static str> {
        self.txn(|fs| {
            if who.uid != 0 {
                return Err("solo l'amministratore puo' cambiare il proprietario");
            }
            let (ino, mut n) = fs.lookup(path, who)?;
            n.uid = uid;
            n.gid = gid;
            fs.put_inode(ino, &n)
        })
    }

    /// La mappa dei blocchi occupati, un bit per blocco da 4 KiB.
    pub fn used_map(&self) -> Result<Vec<u8>, &'static str> {
        let mut m = Vec::with_capacity(self.sb.bitmap_len as usize * BS);
        for k in 0..self.sb.bitmap_len {
            m.extend(self.rb(self.sb.bitmap_start + k)?);
        }
        m.truncate(self.sb.blocks.div_ceil(8) as usize);
        Ok(m)
    }

    pub fn usage(&self) -> Result<(u64, u64), &'static str> {
        let mut used = 0u64;
        for k in 0..self.sb.bitmap_len {
            for &byte in self.rb(self.sb.bitmap_start + k)?.iter() {
                used += byte.count_ones() as u64;
            }
        }
        Ok((self.sb.blocks * BS as u64, used.min(self.sb.blocks) * BS as u64))
    }

    /// Test del giornale: scrive solo la meta' "giornale + commit" di una transazione
    /// e si ferma come se mancasse la corrente. Al prossimo montaggio va rigiocata.
    pub fn simulate_crash(&mut self, path: &str, who: Cred, data: &[u8]) -> Result<usize, &'static str> {
        let r = match self.lookup(path, who) {
            Ok((ino, mut n)) => self.set_content(&mut n, data).and_then(|_| self.put_inode(ino, &n)),
            Err(_) => self.create(path, who, S_FILE | 0o644, Some(data)),
        };
        r?;
        let blocks: Vec<(u64, Vec<u8>)> = core::mem::take(&mut self.txn).into_iter().collect();
        if blocks.len() + 2 > self.sb.journal_len as usize {
            return Err("transazione troppo grande per il test");
        }
        self.sb.seq += 1;
        let js = self.sb.journal_start;
        let mut desc = vec![0u8; BS];
        desc[0..4].copy_from_slice(&J_DESC.to_le_bytes());
        desc[4..12].copy_from_slice(&self.sb.seq.to_le_bytes());
        desc[12..16].copy_from_slice(&(blocks.len() as u32).to_le_bytes());
        for (i, (b, d)) in blocks.iter().enumerate() {
            desc[16 + i * 8..24 + i * 8].copy_from_slice(&b.to_le_bytes());
            Self::raw_write(&*self.dev, js + 1 + i as u64, d)?;
        }
        Self::raw_write(&*self.dev, js, &desc)?;
        let mut commit = vec![0u8; BS];
        commit[0..4].copy_from_slice(&J_COMMIT.to_le_bytes());
        commit[4..12].copy_from_slice(&self.sb.seq.to_le_bytes());
        Self::raw_write(&*self.dev, js + 1 + blocks.len() as u64, &commit)?;
        Ok(blocks.len())
    }
}
