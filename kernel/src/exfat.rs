//! exFAT in lettura e scrittura: il file system dei dati utente.
//! Windows, macOS, Linux e Android lo leggono e scrivono senza programmi aggiuntivi,
//! e non ha i limiti di FAT32 (file oltre 4 GiB, volumi enormi).
//!
//! Scelte di questa prima versione: i file nuovi sono contigui (flag NoFatChain), le
//! cartelle che crescono passano alla catena FAT; i file scritti da altri sistemi si
//! leggono in entrambi i modi.

use crate::block::BlockDev;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

const ATTR_DIR: u16 = 0x10;
const T_BITMAP: u8 = 0x81;
const T_UPCASE: u8 = 0x82;
const T_LABEL: u8 = 0x83;
const T_FILE: u8 = 0x85;
const T_STREAM: u8 = 0xC0;
const T_NAME: u8 = 0xC1;
const EOC: u32 = 0xFFFF_FFFF;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub first_cluster: u32,
    pub contiguous: bool,
    pub modified: u32,
    /// Posizione dell'insieme di voci nella cartella madre (in byte) e numero di voci.
    pub offset: usize,
    pub count: usize,
}

/// Dove sta una cartella: per la radice non c'e' una voce nella cartella madre.
#[derive(Clone, Debug)]
struct Dir {
    first: u32,
    contiguous: bool,
    size: u64,
    parent: Option<(String, Entry)>, // percorso della madre e voce di questa cartella
}

pub struct ExFat {
    dev: Arc<dyn BlockDev>,
    fat_off: u64,
    heap_off: u64,
    spc_shift: u8,
    clusters: u32,
    root: u32,
    bitmap: Vec<u8>,
    bitmap_first: u32,
    upcase: Vec<u16>,
    pub label: String,
    /// Cambia a ogni modifica di nomi o posizioni: chi tiene un file aperto sa di doverlo ricercare.
    pub turn: u64,
    /// Chi cancella copre anche i nomi, non solo le voci (documenti che passano nella cartella cifrata).
    pub scrub: bool,
}

fn up(table: &[u16], c: u16) -> u16 {
    table.get(c as usize).copied().unwrap_or(c)
}

fn upcase_table() -> Vec<u16> {
    let mut t: Vec<u16> = (0..0x100u16).collect();
    for c in b'a'..=b'z' {
        t[c as usize] = (c - 32) as u16;
    }
    for c in 0xE0..=0xFEu16 {
        if c != 0xF7 {
            t[c as usize] = c - 0x20;
        }
    }
    t[0xFF] = 0x178;
    t
}

/// Tabella nel formato su disco: 256 voci esplicite, poi "identita'" compressa per il resto.
fn upcase_disk() -> Vec<u8> {
    let mut v = Vec::new();
    for c in upcase_table() {
        v.extend_from_slice(&c.to_le_bytes());
    }
    v.extend_from_slice(&0xFFFFu16.to_le_bytes());
    v.extend_from_slice(&0xFF00u16.to_le_bytes());
    v
}

fn decode_upcase(raw: &[u8]) -> Vec<u16> {
    let mut t = Vec::with_capacity(0x10000);
    let mut i = 0;
    while i + 1 < raw.len() && t.len() < 0x10000 {
        let v = u16::from_le_bytes([raw[i], raw[i + 1]]);
        if v == 0xFFFF && i + 3 < raw.len() {
            let n = u16::from_le_bytes([raw[i + 2], raw[i + 3]]) as usize;
            for _ in 0..n {
                let c = t.len() as u16;
                t.push(c);
            }
            i += 4;
        } else {
            t.push(v);
            i += 2;
        }
    }
    t
}

fn checksum32(data: &[u8]) -> u32 {
    data.iter().fold(0u32, |c, &b| c.rotate_right(1).wrapping_add(b as u32))
}

fn set_checksum(set: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for (i, &b) in set.iter().enumerate() {
        if i == 2 || i == 3 {
            continue;
        }
        c = c.rotate_right(1).wrapping_add(b as u16);
    }
    c
}

fn name_hash(table: &[u16], name: &[u16]) -> u16 {
    let mut h: u16 = 0;
    for &c in name {
        let u = up(table, c);
        h = h.rotate_right(1).wrapping_add(u & 0xFF);
        h = h.rotate_right(1).wrapping_add(u >> 8);
    }
    h
}

fn valid_name(name: &str) -> Result<Vec<u16>, &'static str> {
    let u: Vec<u16> = name.encode_utf16().collect();
    if u.is_empty() || u.len() > 255 || name == "." || name == ".." {
        return Err("nome non valido");
    }
    if name.chars().any(|c| (c as u32) < 0x20 || "\"*/:<>?\\|".contains(c)) {
        return Err("il nome contiene caratteri non permessi");
    }
    Ok(u)
}

/// Formatta un volume exFAT vuoto sul dispositivo.
/// `sector`: byte per blocco del disco. Qui dentro si conta sempre in settori da 512 byte.
pub fn format(dev: &dyn BlockDev, label: &str, sector: usize) -> Result<(), &'static str> {
    let unit = (sector as u64 / 512).max(1);
    let sector = unit as usize * 512;
    let total = dev.sectors() / unit * unit;
    let spc_shift: u8 = if total <= 512 * 1024 { 3 } else if total <= 64 * 1024 * 1024 { 6 } else { 8 }; // 4K / 32K / 128K
    let spc = 1u64 << spc_shift;
    let fat_off: u64 = 128;
    let mut clusters = (total - fat_off) / spc;
    let mut fat_len;
    let mut heap_off;
    loop {
        fat_len = ((clusters + 2) * 4).div_ceil(512).next_multiple_of(unit);
        heap_off = (fat_off + fat_len).div_ceil(spc) * spc;
        let fit = (total - heap_off) / spc;
        if fit >= clusters {
            break;
        }
        clusters = fit;
    }
    if clusters < 16 {
        return Err("volume troppo piccolo");
    }
    let cbytes = (spc * 512) as usize;
    let bitmap_len = (clusters as usize).div_ceil(8);
    let bitmap_clusters = bitmap_len.div_ceil(cbytes) as u32;
    let upcase = upcase_disk();
    let up_first = 2 + bitmap_clusters;
    let root = up_first + 1;
    let used = root - 1; // cluster 2..=root

    // Settore di avvio.
    let mut bs = vec![0u8; 512];
    bs[0..3].copy_from_slice(&[0xEB, 0x76, 0x90]);
    bs[3..11].copy_from_slice(b"EXFAT   ");
    bs[72..80].copy_from_slice(&(total / unit).to_le_bytes());
    bs[80..84].copy_from_slice(&((fat_off / unit) as u32).to_le_bytes());
    bs[84..88].copy_from_slice(&((fat_len / unit) as u32).to_le_bytes());
    bs[88..92].copy_from_slice(&((heap_off / unit) as u32).to_le_bytes());
    bs[92..96].copy_from_slice(&(clusters as u32).to_le_bytes());
    bs[96..100].copy_from_slice(&root.to_le_bytes());
    let serial = crate::interrupts::TICKS.load(core::sync::atomic::Ordering::Relaxed) as u32 ^ crate::time::now_local().to_fat();
    bs[100..104].copy_from_slice(&serial.to_le_bytes());
    bs[104..106].copy_from_slice(&0x0100u16.to_le_bytes());
    let shift = unit.trailing_zeros() as u8;
    bs[108] = 9 + shift;
    bs[109] = spc_shift - shift;
    bs[110] = 1;
    bs[111] = 0x80;
    for b in bs[120..510].iter_mut() {
        *b = 0xF4;
    }
    bs[510] = 0x55;
    bs[511] = 0xAA;
    let mut region = vec![0u8; 12 * sector];
    region[..512].copy_from_slice(&bs);
    for s in 1..=8 {
        region[(s + 1) * sector - 2] = 0x55;
        region[(s + 1) * sector - 1] = 0xAA;
    }
    let mut c: u32 = 0;
    for (i, &b) in region[..11 * sector].iter().enumerate() {
        if i == 106 || i == 107 || i == 112 {
            continue;
        }
        c = c.rotate_right(1).wrapping_add(b as u32);
    }
    for k in 0..sector / 4 {
        region[11 * sector + k * 4..11 * sector + k * 4 + 4].copy_from_slice(&c.to_le_bytes());
    }
    dev.write(0, &region)?;
    dev.write(12 * unit, &region)?; // copia di riserva

    // FAT: voci 0 e 1, poi le catene di bitmap, tabella maiuscole e radice.
    // A pezzi: su un disco grande la tabella passa i cento MB.
    const STEP: u64 = 2048;
    let mut fat = vec![0u8; fat_len.min(STEP) as usize * 512];
    let mut set = |i: u32, v: u32| fat[i as usize * 4..i as usize * 4 + 4].copy_from_slice(&v.to_le_bytes());
    set(0, 0xFFFF_FFF8);
    set(1, EOC);
    for cl in 2..up_first {
        set(cl, if cl + 1 < up_first { cl + 1 } else { EOC });
    }
    set(up_first, EOC);
    set(root, EOC);
    dev.write(fat_off, &fat)?;
    fat.fill(0);
    for at in (STEP..fat_len).step_by(STEP as usize) {
        dev.write(fat_off + at, &fat[..(fat_len - at).min(STEP) as usize * 512])?;
    }

    let cl_lba = |cl: u32| heap_off + (cl as u64 - 2) * spc;
    let mut bitmap = vec![0u8; bitmap_clusters as usize * cbytes];
    for i in 0..used {
        bitmap[(i / 8) as usize] |= 1 << (i % 8);
    }
    dev.write(cl_lba(2), &bitmap)?;
    let mut upc = vec![0u8; cbytes];
    upc[..upcase.len()].copy_from_slice(&upcase);
    dev.write(cl_lba(up_first), &upc)?;

    let mut rootd = vec![0u8; cbytes];
    let lab: Vec<u16> = label.encode_utf16().take(11).collect();
    rootd[0] = T_LABEL;
    rootd[1] = lab.len() as u8;
    for (i, ch) in lab.iter().enumerate() {
        rootd[2 + i * 2..4 + i * 2].copy_from_slice(&ch.to_le_bytes());
    }
    rootd[32] = T_BITMAP;
    rootd[32 + 20..32 + 24].copy_from_slice(&2u32.to_le_bytes());
    rootd[32 + 24..32 + 32].copy_from_slice(&(bitmap_len as u64).to_le_bytes());
    rootd[64] = T_UPCASE;
    rootd[64 + 4..64 + 8].copy_from_slice(&checksum32(&upcase).to_le_bytes());
    rootd[64 + 20..64 + 24].copy_from_slice(&up_first.to_le_bytes());
    rootd[64 + 24..64 + 32].copy_from_slice(&(upcase.len() as u64).to_le_bytes());
    dev.write(cl_lba(root), &rootd)?;
    Ok(())
}

impl ExFat {
    pub fn open(dev: Arc<dyn BlockDev>) -> Result<ExFat, &'static str> {
        let mut bs = [0u8; 512];
        dev.read(0, &mut bs)?;
        if &bs[3..11] != b"EXFAT   " {
            return Err("non e' un volume exFAT");
        }
        if !(9..=12).contains(&bs[108]) || bs[109] > 25 {
            return Err("volume exFAT rovinato");
        }
        let more = bs[108] - 9;
        let mut fs = ExFat {
            turn: 0,
            scrub: false,
            dev,
            fat_off: (u32::from_le_bytes(bs[80..84].try_into().unwrap()) as u64) << more,
            heap_off: (u32::from_le_bytes(bs[88..92].try_into().unwrap()) as u64) << more,
            spc_shift: bs[109] + more,
            clusters: u32::from_le_bytes(bs[92..96].try_into().unwrap()),
            root: u32::from_le_bytes(bs[96..100].try_into().unwrap()),
            bitmap: Vec::new(),
            bitmap_first: 0,
            upcase: upcase_table(),
            label: String::new(),
        };
        let root = fs.root_dir();
        let (data, _) = fs.read_dir(&root)?;
        let mut bitmap = None;
        let mut upc = None;
        for e in data.chunks(32) {
            match e[0] {
                0 => break,
                T_BITMAP if e[1] & 1 == 0 => {
                    bitmap = Some((u32::from_le_bytes(e[20..24].try_into().unwrap()), u64::from_le_bytes(e[24..32].try_into().unwrap())))
                }
                T_UPCASE => upc = Some((u32::from_le_bytes(e[20..24].try_into().unwrap()), u64::from_le_bytes(e[24..32].try_into().unwrap()))),
                T_LABEL => {
                    let n = (e[1] as usize).min(11);
                    let u: Vec<u16> = (0..n).map(|i| u16::from_le_bytes([e[2 + i * 2], e[3 + i * 2]])).collect();
                    fs.label = String::from_utf16_lossy(&u);
                }
                _ => {}
            }
        }
        let (bf, bl) = bitmap.ok_or("bitmap di allocazione mancante")?;
        fs.bitmap_first = bf;
        fs.bitmap = fs.read_chain(bf, false, bl)?;
        if let Some((uf, ul)) = upc {
            let raw = fs.read_chain(uf, false, ul)?;
            fs.upcase = decode_upcase(&raw);
        }
        Ok(fs)
    }

    /// Cambia il nome del volume: al massimo 11 lettere.
    pub fn set_label(&mut self, name: &str) -> Result<(), &'static str> {
        let (mut data, cl) = self.read_dir(&self.root_dir())?;
        let mut l = data.chunks(32);
        // La voce del nome, o la prima libera (0: fine della cartella, dopo resta uno zero).
        let at = l.clone().take_while(|e| e[0] != 0).position(|e| e[0] == T_LABEL).or_else(|| l.position(|e| e[0] & 0x80 == 0)).ok_or("la cartella principale e' piena")?;
        let w: Vec<u16> = name.encode_utf16().take(11).collect();
        let e = &mut data[at * 32..at * 32 + 32];
        e.fill(0);
        (e[0], e[1]) = (T_LABEL, w.len() as u8);
        w.iter().enumerate().for_each(|(i, c)| e[2 + i * 2..4 + i * 2].copy_from_slice(&c.to_le_bytes()));
        self.write_dir(&data, &cl)?;
        self.label = String::from_utf16_lossy(&w);
        Ok(())
    }

    fn cbytes(&self) -> usize {
        512usize << self.spc_shift
    }

    fn cl_lba(&self, c: u32) -> u64 {
        self.heap_off + ((c as u64 - 2) << self.spc_shift)
    }

    /// La mappa dello spazio occupato, un bit per blocco da 4 KiB: prima dei dati e' tutto occupato.
    pub fn used_map(&self) -> Vec<u8> {
        let blocks = self.dev.sectors() / 8;
        let mut m = vec![0u8; blocks.div_ceil(8) as usize];
        let mut set = |from: u64, to: u64| (from / 8..to.div_ceil(8).min(blocks)).for_each(|b| m[b as usize / 8] |= 1 << (b % 8));
        set(0, self.heap_off);
        for i in (0..self.clusters as u64).filter(|i| self.bitmap[*i as usize / 8] & 1 << (i % 8) != 0) {
            set(self.heap_off + (i << self.spc_shift), self.heap_off + ((i + 1) << self.spc_shift));
        }
        m
    }

    pub fn total_bytes(&self) -> u64 {
        self.clusters as u64 * self.cbytes() as u64
    }

    pub fn free_bytes(&self) -> u64 {
        let mut free = 0u64;
        for i in 0..self.clusters as usize {
            if self.bitmap[i / 8] & (1 << (i % 8)) == 0 {
                free += 1;
            }
        }
        let free = free * self.cbytes() as u64;
        // Un volume che cresce man mano non puo' avere piu' posto del disco su cui sta.
        match self.dev.spare() {
            Some(s) => free.min(s.saturating_sub(self.total_bytes() - free)),
            None => free,
        }
    }

    /// In questi settori c'e' qualcosa? Prima dei dati la risposta e' sempre si'.
    pub fn any_used(&self, lba: u64, n: u64) -> bool {
        if lba < self.heap_off {
            return true;
        }
        let c = |l: u64| 2 + ((l - self.heap_off) >> self.spc_shift) as u32;
        (c(lba)..=c(lba + n - 1)).take_while(|c| *c < self.clusters + 2).any(|c| self.is_used(c))
    }

    fn fat_get(&self, c: u32) -> Result<u32, &'static str> {
        let mut s = [0u8; 512];
        let off = c as u64 * 4;
        self.dev.read(self.fat_off + off / 512, &mut s)?;
        let o = (off % 512) as usize;
        Ok(u32::from_le_bytes(s[o..o + 4].try_into().unwrap()))
    }

    fn fat_set(&self, c: u32, v: u32) -> Result<(), &'static str> {
        let mut s = [0u8; 512];
        let off = c as u64 * 4;
        let lba = self.fat_off + off / 512;
        self.dev.read(lba, &mut s)?;
        let o = (off % 512) as usize;
        s[o..o + 4].copy_from_slice(&v.to_le_bytes());
        self.dev.write(lba, &s)
    }

    fn clusters_of(&self, first: u32, contiguous: bool, len: u64) -> Result<Vec<u32>, &'static str> {
        let n = (len as usize).div_ceil(self.cbytes()).max(if len == 0 { 0 } else { 1 });
        if first < 2 {
            return Ok(Vec::new());
        }
        if contiguous {
            return Ok((0..n as u32).map(|i| first + i).collect());
        }
        let mut v = Vec::new();
        let mut c = first;
        while c >= 2 && c < self.clusters + 2 && v.len() < 4_000_000 {
            v.push(c);
            if len > 0 && v.len() >= n {
                break;
            }
            c = self.fat_get(c)?;
        }
        Ok(v)
    }

    fn read_chain(&self, first: u32, contiguous: bool, len: u64) -> Result<Vec<u8>, &'static str> {
        let cl = self.clusters_of(first, contiguous, len)?;
        let mut out = vec![0u8; cl.len() * self.cbytes()];
        // Raggruppa i cluster consecutivi in letture uniche.
        let mut i = 0;
        while i < cl.len() {
            let mut j = i + 1;
            while j < cl.len() && cl[j] == cl[j - 1] + 1 && j - i < 64 {
                j += 1;
            }
            let cb = self.cbytes();
            self.dev.read(self.cl_lba(cl[i]), &mut out[i * cb..j * cb])?;
            i = j;
        }
        if len > 0 {
            out.truncate(len as usize);
        }
        Ok(out)
    }

    fn root_dir(&self) -> Dir {
        Dir { first: self.root, contiguous: false, size: 0, parent: None }
    }

    fn read_dir(&self, d: &Dir) -> Result<(Vec<u8>, Vec<u32>), &'static str> {
        let cl = self.clusters_of(d.first, d.contiguous, d.size)?;
        let mut data = vec![0u8; cl.len() * self.cbytes()];
        for (i, &c) in cl.iter().enumerate() {
            let cb = self.cbytes();
            self.dev.read(self.cl_lba(c), &mut data[i * cb..(i + 1) * cb])?;
        }
        Ok((data, cl))
    }

    fn write_dir(&self, data: &[u8], cl: &[u32]) -> Result<(), &'static str> {
        let cb = self.cbytes();
        for (i, &c) in cl.iter().enumerate() {
            self.dev.write(self.cl_lba(c), &data[i * cb..(i + 1) * cb])?;
        }
        Ok(())
    }

    fn parse(&self, data: &[u8]) -> Vec<Entry> {
        let mut out = Vec::new();
        let mut i = 0;
        while i + 32 <= data.len() {
            let t = data[i];
            if t == 0 {
                break;
            }
            if t != T_FILE {
                i += 32;
                continue;
            }
            let count = data[i + 1] as usize;
            if count < 2 || i + (count + 1) * 32 > data.len() || data[i + 32] != T_STREAM {
                i += 32;
                continue;
            }
            let f = &data[i..i + 32];
            let s = &data[i + 32..i + 64];
            let name_len = s[3] as usize;
            let mut name: Vec<u16> = Vec::new();
            for k in 0..count - 1 {
                let n = &data[i + 64 + k * 32..i + 96 + k * 32];
                if n[0] != T_NAME {
                    break;
                }
                for j in 0..15 {
                    name.push(u16::from_le_bytes([n[2 + j * 2], n[3 + j * 2]]));
                }
            }
            name.truncate(name_len);
            out.push(Entry {
                name: String::from_utf16_lossy(&name),
                is_dir: u16::from_le_bytes([f[4], f[5]]) & ATTR_DIR != 0,
                size: u64::from_le_bytes(s[24..32].try_into().unwrap()),
                first_cluster: u32::from_le_bytes(s[20..24].try_into().unwrap()),
                contiguous: s[1] & 2 != 0,
                modified: u32::from_le_bytes(f[12..16].try_into().unwrap()),
                offset: i,
                count: count + 1,
            });
            i += (count + 1) * 32;
        }
        out
    }

    fn resolve_dir(&self, path: &str) -> Result<Dir, &'static str> {
        let mut d = self.root_dir();
        let mut cur_path = String::from("/");
        for part in path.split('/').filter(|p| !p.is_empty()) {
            let (data, _) = self.read_dir(&d)?;
            let e = self
                .parse(&data)
                .into_iter()
                .find(|e| self.same_name(&e.name, part))
                .ok_or("cartella non trovata")?;
            if !e.is_dir {
                return Err("non e' una cartella");
            }
            d = Dir { first: e.first_cluster, contiguous: e.contiguous, size: e.size, parent: Some((cur_path.clone(), e)) };
            if !cur_path.ends_with('/') {
                cur_path.push('/');
            }
            cur_path.push_str(part);
        }
        Ok(d)
    }

    fn same_name(&self, a: &str, b: &str) -> bool {
        let ua: Vec<u16> = a.encode_utf16().map(|c| up(&self.upcase, c)).collect();
        let ub: Vec<u16> = b.encode_utf16().map(|c| up(&self.upcase, c)).collect();
        ua == ub
    }

    fn split(path: &str) -> (String, String) {
        let p = path.trim_end_matches('/');
        match p.rfind('/') {
            Some(i) => (String::from(if i == 0 { "/" } else { &p[..i] }), String::from(&p[i + 1..])),
            None => (String::from("/"), String::from(p)),
        }
    }

    pub fn list(&self, path: &str) -> Result<Vec<Entry>, &'static str> {
        let d = self.resolve_dir(path)?;
        let (data, _) = self.read_dir(&d)?;
        Ok(self.parse(&data))
    }

    pub fn stat(&self, path: &str) -> Result<Entry, &'static str> {
        let (parent, name) = Self::split(path);
        self.list(&parent)?.into_iter().find(|e| self.same_name(&e.name, &name)).ok_or("file non trovato")
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, &'static str> {
        let e = self.stat(path)?;
        if e.is_dir {
            return Err("e' una cartella");
        }
        if e.size == 0 {
            return Ok(Vec::new());
        }
        self.read_chain(e.first_cluster, e.contiguous, e.size)
    }

    /// Dove stanno sul disco i dati di un file: (dimensione, [(primo settore, settori)]).
    pub fn extents(&self, path: &str) -> Result<(u64, Vec<(u64, u64)>), &'static str> {
        let e = self.stat(path)?;
        let spc = 1u64 << self.spc_shift;
        let mut out: Vec<(u64, u64)> = Vec::new();
        if e.size > 0 {
            for c in self.clusters_of(e.first_cluster, e.contiguous, e.size)? {
                let l = self.cl_lba(c);
                match out.last_mut() {
                    Some(x) if x.0 + x.1 == l => x.1 += spc,
                    _ => out.push((l, spc)),
                }
            }
        }
        Ok((e.size, out))
    }

    pub fn device(&self) -> Arc<dyn BlockDev> {
        self.dev.clone()
    }

    // ---- allocazione ----

    fn is_used(&self, c: u32) -> bool {
        let i = (c - 2) as usize;
        self.bitmap[i / 8] & (1 << (i % 8)) != 0
    }

    fn mark(&mut self, c: u32, used: bool) {
        let i = (c - 2) as usize;
        if used {
            self.bitmap[i / 8] |= 1 << (i % 8);
        } else {
            self.bitmap[i / 8] &= !(1 << (i % 8));
        }
    }

    fn flush_bitmap(&self) -> Result<(), &'static str> {
        let cl = self.clusters_of(self.bitmap_first, false, self.bitmap.len() as u64)?;
        let cb = self.cbytes();
        for (i, &c) in cl.iter().enumerate() {
            let mut buf = vec![0u8; cb];
            let s = i * cb;
            let e = (s + cb).min(self.bitmap.len());
            buf[..e - s].copy_from_slice(&self.bitmap[s..e]);
            self.dev.write(self.cl_lba(c), &buf)?;
        }
        Ok(())
    }

    /// Cerca n cluster consecutivi liberi.
    fn alloc_contiguous(&mut self, n: u32) -> Result<u32, &'static str> {
        let mut run = 0;
        let mut start = 2;
        for c in 2..self.clusters + 2 {
            if self.is_used(c) {
                run = 0;
                continue;
            }
            if run == 0 {
                start = c;
            }
            run += 1;
            if run == n {
                for k in start..start + n {
                    self.mark(k, true);
                }
                return Ok(start);
            }
        }
        Err("spazio su disco insufficiente")
    }

    fn free_entry_clusters(&mut self, e: &Entry) -> Result<(), &'static str> {
        let alloc_len = if e.size == 0 { 0 } else { e.size };
        for c in self.clusters_of(e.first_cluster, e.contiguous, alloc_len)? {
            self.mark(c, false);
            if !e.contiguous {
                self.fat_set(c, 0)?;
            }
        }
        Ok(())
    }

    fn write_data(&self, first: u32, data: &[u8]) -> Result<(), &'static str> {
        let cb = self.cbytes();
        let n = data.len().div_ceil(cb);
        let mut buf = vec![0u8; n * cb];
        buf[..data.len()].copy_from_slice(data);
        self.dev.write(self.cl_lba(first), &buf)
    }

    fn entry_set(&self, name: &[u16], attr: u16, first: u32, size: u64, contiguous: bool) -> Vec<u8> {
        let names = name.len().div_ceil(15);
        let mut set = vec![0u8; (2 + names) * 32];
        let now = crate::time::now_local().to_fat();
        set[0] = T_FILE;
        set[1] = (1 + names) as u8;
        set[4..6].copy_from_slice(&attr.to_le_bytes());
        set[8..12].copy_from_slice(&now.to_le_bytes());
        set[12..16].copy_from_slice(&now.to_le_bytes());
        set[16..20].copy_from_slice(&now.to_le_bytes());
        let s = &mut set[32..64];
        s[0] = T_STREAM;
        s[1] = 1 | if contiguous { 2 } else { 0 };
        s[3] = name.len() as u8;
        s[4..6].copy_from_slice(&name_hash(&self.upcase, name).to_le_bytes());
        s[8..16].copy_from_slice(&size.to_le_bytes());
        s[20..24].copy_from_slice(&(if size == 0 && attr & ATTR_DIR == 0 { 0 } else { first }).to_le_bytes());
        s[24..32].copy_from_slice(&size.to_le_bytes());
        for k in 0..names {
            let n = &mut set[64 + k * 32..96 + k * 32];
            n[0] = T_NAME;
            for j in 0..15 {
                if let Some(&c) = name.get(k * 15 + j) {
                    n[2 + j * 2..4 + j * 2].copy_from_slice(&c.to_le_bytes());
                }
            }
        }
        let c = set_checksum(&set);
        set[2..4].copy_from_slice(&c.to_le_bytes());
        set
    }

    /// Fa crescere una cartella di un cluster, passando alla catena FAT se serve.
    fn grow_dir(&mut self, d: &mut Dir) -> Result<(), &'static str> {
        let old = self.clusters_of(d.first, d.contiguous, d.size)?;
        let new = self.alloc_contiguous(1)?;
        if d.contiguous {
            for w in old.windows(2) {
                self.fat_set(w[0], w[1])?;
            }
        }
        if let Some(&last) = old.last() {
            self.fat_set(last, new)?;
        }
        self.fat_set(new, EOC)?;
        self.dev.write(self.cl_lba(new), &vec![0u8; self.cbytes()])?;
        self.flush_bitmap()?;
        d.contiguous = false;
        d.size += self.cbytes() as u64;
        // Aggiorna la voce della cartella nella madre (la radice non ha voce).
        if let Some((ppath, pe)) = d.parent.clone() {
            let pd = self.resolve_dir(&ppath)?;
            let (mut data, cl) = self.read_dir(&pd)?;
            let o = pe.offset;
            let s = &mut data[o + 32..o + 64];
            s[1] &= !2;
            s[8..16].copy_from_slice(&d.size.to_le_bytes());
            s[24..32].copy_from_slice(&d.size.to_le_bytes());
            let c = set_checksum(&data[o..o + pe.count * 32]);
            data[o + 2..o + 4].copy_from_slice(&c.to_le_bytes());
            self.write_dir(&data, &cl)?;
            if let Some((_, e)) = d.parent.as_mut() {
                e.contiguous = false;
                e.size = d.size;
            }
        }
        Ok(())
    }

    fn insert_set(&mut self, dir_path: &str, set: &[u8]) -> Result<(), &'static str> {
        let mut d = self.resolve_dir(dir_path)?;
        loop {
            let (mut data, cl) = self.read_dir(&d)?;
            let need = set.len() / 32;
            let mut run = 0;
            let mut i = 0;
            while i + 32 <= data.len() {
                if data[i] & 0x80 == 0 {
                    run += 1;
                    if run == need {
                        let start = i + 32 - need * 32;
                        data[start..start + set.len()].copy_from_slice(set);
                        return self.write_dir(&data, &cl);
                    }
                } else {
                    run = 0;
                }
                i += 32;
            }
            self.grow_dir(&mut d)?;
        }
    }

    fn remove_set(&self, dir_path: &str, e: &Entry) -> Result<(), &'static str> {
        let d = self.resolve_dir(dir_path)?;
        let (mut data, cl) = self.read_dir(&d)?;
        for k in 0..e.count {
            let v = &mut data[e.offset + k * 32..][..32];
            v[0] &= 0x7F; // voce eliminata
            if self.scrub {
                v[1..].fill(0);
            }
        }
        self.write_dir(&data, &cl)
    }

    // ---- operazioni pubbliche ----

    pub fn write(&mut self, path: &str, content: &[u8]) -> Result<(), &'static str> {
        self.renew(path, content.len() as u64, content)
    }

    /// Un file nuovo lungo `len` byte, ancora da riempire: i suoi settori.
    pub fn reserve(&mut self, path: &str, len: u64) -> Result<Vec<(u64, u64)>, &'static str> {
        self.renew(path, len, &[])?;
        Ok(self.extents(path)?.1)
    }

    /// Crea o sostituisce un file lungo `len`; i dati, se ci sono, arrivano sul disco prima della voce.
    fn renew(&mut self, path: &str, len: u64, content: &[u8]) -> Result<(), &'static str> {
        self.turn += 1;
        let (parent, name) = Self::split(path);
        let uname = valid_name(&name)?;
        self.resolve_dir(&parent)?;
        if let Ok(old) = self.stat(path) {
            if old.is_dir {
                return Err("esiste gia' una cartella con questo nome");
            }
            self.free_entry_clusters(&old)?;
            self.remove_set(&parent, &old)?;
        }
        let mut first = 0;
        if len > 0 {
            let n = u32::try_from(len.div_ceil(self.cbytes() as u64)).map_err(|_| "spazio su disco insufficiente")?;
            if self.dev.spare().is_some() && len > self.free_bytes() {
                return Err("spazio su disco insufficiente");
            }
            first = self.alloc_contiguous(n)?;
            if !content.is_empty() {
                self.write_data(first, content)?;
            }
        }
        self.flush_bitmap()?;
        let set = self.entry_set(&uname, 0x20, first, len, true);
        self.enlist(&parent, &set, first, len)
    }

    /// Mette la voce nella cartella; se non riesce, lo spazio gia' preso torna libero.
    fn enlist(&mut self, parent: &str, set: &[u8], first: u32, len: u64) -> Result<(), &'static str> {
        let r = self.insert_set(parent, set);
        if r.is_err() && len > 0 {
            for c in first..first + len.div_ceil(self.cbytes() as u64) as u32 {
                self.mark(c, false);
            }
            self.flush_bitmap()?;
        }
        r
    }

    pub fn mkdir(&mut self, path: &str) -> Result<(), &'static str> {
        self.turn += 1;
        let (parent, name) = Self::split(path);
        let uname = valid_name(&name)?;
        if self.stat(path).is_ok() {
            return Err("esiste gia'");
        }
        self.resolve_dir(&parent)?;
        let first = self.alloc_contiguous(1)?;
        self.dev.write(self.cl_lba(first), &vec![0u8; self.cbytes()])?;
        self.flush_bitmap()?;
        let set = self.entry_set(&uname, ATTR_DIR, first, self.cbytes() as u64, true);
        self.enlist(&parent, &set, first, self.cbytes() as u64)
    }

    /// Elimina un file o una cartella (con tutto il contenuto).
    pub fn remove(&mut self, path: &str) -> Result<(), &'static str> {
        self.turn += 1;
        let (parent, _) = Self::split(path);
        let e = self.stat(path)?;
        if e.is_dir {
            for child in self.list(path)? {
                let p = if path.ends_with('/') { alloc::format!("{path}{}", child.name) } else { alloc::format!("{path}/{}", child.name) };
                self.remove(&p)?;
            }
        }
        let e = self.stat(path)?;
        if self.scrub && e.is_dir {
            let zero = vec![0u8; self.cbytes()];
            for c in self.clusters_of(e.first_cluster, e.contiguous, e.size)? {
                self.dev.write(self.cl_lba(c), &zero)?;
            }
        }
        self.free_entry_clusters(&e)?;
        self.flush_bitmap()?;
        self.remove_set(&parent, &e)
    }

    pub fn rename(&mut self, from: &str, to_name: &str) -> Result<(), &'static str> {
        valid_name(to_name)?;
        let (parent, _) = Self::split(from);
        self.move_to(from, &if parent == "/" { alloc::format!("/{to_name}") } else { alloc::format!("{parent}/{to_name}") })
    }

    /// Sposta un file o una cartella, senza ricopiarne il contenuto.
    pub fn move_to(&mut self, from: &str, target: &str) -> Result<(), &'static str> {
        self.turn += 1;
        let (parent, _) = Self::split(from);
        let (new_parent, name) = Self::split(target);
        let uname = valid_name(&name)?;
        let e = self.stat(from)?;
        if e.is_dir && (new_parent.to_lowercase() + "/").starts_with(&(from.to_lowercase() + "/")) {
            return Err("una cartella non puo' finire dentro se stessa");
        }
        if self.stat(target).is_ok() {
            return Err("esiste gia' un elemento con questo nome");
        }
        let set = self.entry_set(&uname, if e.is_dir { ATTR_DIR } else { 0x20 }, e.first_cluster, e.size, e.contiguous);
        // Prima la voce nuova: se manca lo spazio, quella vecchia resta al suo posto.
        self.insert_set(&new_parent, &set)?;
        let e = self.stat(from)?;
        self.remove_set(&parent, &e)
    }

    /// Cambia la voce di un elemento sul posto e ne rifa' il controllo.
    fn patch(&self, path: &str, f: impl FnOnce(&mut [u8])) -> Result<(), &'static str> {
        let (parent, name) = Self::split(path);
        let d = self.resolve_dir(&parent)?;
        let (mut data, cl) = self.read_dir(&d)?;
        let e = self.parse(&data).into_iter().find(|e| self.same_name(&e.name, &name)).ok_or("file non trovato")?;
        let set = &mut data[e.offset..e.offset + e.count * 32];
        f(set);
        let c = set_checksum(set);
        set[2..4].copy_from_slice(&c.to_le_bytes());
        self.write_dir(&data, &cl)
    }

    /// Data dell'ultima modifica, in formato FAT.
    pub fn set_time(&mut self, path: &str, fat: u32) -> Result<(), &'static str> {
        self.patch(path, |s| {
            s[12..16].copy_from_slice(&fat.to_le_bytes());
            s[21] = 0; // centesimi di secondo
        })
    }

    /// Allunga o accorcia un file tenendo il contenuto. I byte da `valid` in poi non sono ancora
    /// stati scritti: gli altri sistemi li leggono come zeri.
    pub fn set_len(&mut self, path: &str, len: u64, valid: u64) -> Result<(), &'static str> {
        let e = self.stat(path)?;
        if e.is_dir {
            return Err("e' una cartella");
        }
        self.turn += 1;
        let old = if e.size == 0 { Vec::new() } else { self.clusters_of(e.first_cluster, e.contiguous, e.size)? };
        let want = usize::try_from(len.div_ceil(self.cbytes() as u64)).map_err(|_| "spazio su disco insufficiente")?;
        let mut contiguous = e.contiguous || old.is_empty();
        let mut all = old.clone();
        if want > old.len() {
            let missing = want - old.len();
            if missing as u64 * self.cbytes() as u64 > self.free_bytes() {
                return Err("spazio su disco insufficiente");
            }
            // Prima si prosegue dove il file finisce, poi il resto dove c'e' posto.
            if let Some(&last) = old.last() {
                let mut c = last + 1;
                while all.len() < want && c < self.clusters + 2 && !self.is_used(c) {
                    self.mark(c, true);
                    all.push(c);
                    c += 1;
                }
            }
            let mut piece = (want - all.len()) as u32;
            while all.len() < want {
                piece = piece.min((want - all.len()) as u32);
                match self.alloc_contiguous(piece) {
                    Ok(c) => {
                        contiguous &= all.last().is_none_or(|l| l + 1 == c);
                        all.extend(c..c + piece);
                    }
                    Err(_) if piece > 1 => piece = piece.div_ceil(2),
                    Err(x) => {
                        for c in &all[old.len()..] {
                            self.mark(*c, false);
                        }
                        return Err(x);
                    }
                }
            }
        } else {
            for c in all.drain(want..) {
                self.mark(c, false);
                if !e.contiguous {
                    self.fat_set(c, 0)?;
                }
            }
        }
        if all.len() != old.len() {
            if !contiguous {
                // Un file che era tutto di seguito non aveva catena: si scrive intera.
                let from = if e.contiguous { 0 } else { old.len().min(all.len()).saturating_sub(1) };
                self.chain(&all[from..])?;
            }
            self.flush_bitmap()?;
        }
        let first = all.first().copied().unwrap_or(0);
        let now = crate::time::now_local().to_fat();
        self.patch(path, |s| {
            s[12..16].copy_from_slice(&now.to_le_bytes());
            let s = &mut s[32..64];
            s[1] = 1 | if contiguous { 2 } else { 0 };
            s[8..16].copy_from_slice(&valid.min(len).to_le_bytes());
            s[20..24].copy_from_slice(&first.to_le_bytes());
            s[24..32].copy_from_slice(&len.to_le_bytes());
        })
    }

    /// Scrive nella tabella la catena di questi cluster, un blocco di tabella alla volta.
    fn chain(&self, cl: &[u32]) -> Result<(), &'static str> {
        let mut s = [0u8; 512];
        let mut at = u64::MAX;
        for (i, &c) in cl.iter().enumerate() {
            let lba = self.fat_off + c as u64 * 4 / 512;
            if lba != at {
                if at != u64::MAX {
                    self.dev.write(at, &s)?;
                }
                self.dev.read(lba, &mut s)?;
                at = lba;
            }
            let o = c as usize * 4 % 512;
            s[o..o + 4].copy_from_slice(&cl.get(i + 1).copied().unwrap_or(EOC).to_le_bytes());
        }
        if at != u64::MAX { self.dev.write(at, &s) } else { Ok(()) }
    }
}
