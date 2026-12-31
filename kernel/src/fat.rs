//! FAT12, FAT16 e FAT32: la piccola partizione di avvio (il formato che il bootloader sa leggere) e
//! le chiavette. Lettura e scrittura complete; gli aggiornamenti A/B usano `overwrite`, che riscrive un
//! file senza cambiarne la dimensione.

use crate::block::BlockDev;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

type R<T> = Result<T, &'static str>;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub cluster: u32,
    pub size: u32,
    /// Ultima modifica: data nei 16 bit alti, ora in quelli bassi.
    pub modified: u32,
    /// Voci occupate nella cartella madre: dalla prima all'ultima, comprese quelle del nome lungo.
    span: (usize, usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    F12,
    F16,
    F32,
}

pub struct Fat {
    dev: Arc<dyn BlockDev>,
    kind: Kind,
    spc: u32,
    fat_start: u64,
    fat_size: u64,
    nfats: u64,
    root_start: u64,   // FAT12 e FAT16: settore della directory radice
    root_sectors: u64, // FAT12 e FAT16
    root_cluster: u32, // FAT32
    data_start: u64,
    clusters: u32,
    info: u64,
    /// Pezzi della tabella gia' letti, da 32 KiB.
    cache: Mutex<BTreeMap<u64, Vec<u8>>>,
    /// Da dove cercare il prossimo posto libero.
    next_free: Mutex<u32>,
    pub label: String,
}

const PIECE: u64 = 64; // settori
const FULL: &str = "disco pieno";
const LINE: usize = 32;

impl Fat {
    pub fn open(dev: Arc<dyn BlockDev>) -> Option<Fat> {
        let mut b = [0u8; 512];
        dev.read(0, &mut b).ok()?;
        if b[510] != 0x55 || b[511] != 0xAA || !matches!(b[0], 0xEB | 0xE9) {
            return None;
        }
        let w = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as u64;
        let l = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as u64;
        let (spc, reserved, nfats, root_entries) = (b[13] as u32, w(14), b[16] as u64, w(17));
        let fat_size = if w(22) != 0 { w(22) } else { l(36) };
        // Tutto si conta in settori da 512 byte, anche se il disco ne ha di piu' grandi.
        let unit = w(11) / 512;
        if ![512, 1024, 2048, 4096].contains(&w(11)) || !spc.is_power_of_two() || !(1..=2).contains(&nfats) || fat_size == 0 || reserved == 0 {
            return None;
        }
        let (spc, reserved, fat_size) = (spc * unit as u32, reserved * unit, fat_size * unit);
        let root_start = reserved + nfats * fat_size;
        let root_sectors = (root_entries * 32).div_ceil(512).next_multiple_of(unit);
        let data_start = root_start + root_sectors;
        let total = if w(19) != 0 { w(19) } else { l(32) } * unit;
        let clusters = (total.checked_sub(data_start)? / spc as u64) as u32;
        let kind = if w(22) == 0 { Kind::F32 } else if clusters < 4085 { Kind::F12 } else { Kind::F16 };
        let raw = if kind == Kind::F32 { &b[71..82] } else { &b[43..54] };
        let mut f = Fat {
            dev,
            kind,
            spc,
            fat_start: reserved,
            fat_size,
            nfats,
            root_start,
            root_sectors,
            root_cluster: if kind == Kind::F32 { l(44) as u32 } else { 0 },
            data_start,
            clusters,
            info: if kind == Kind::F32 { w(48) * unit } else { 0 },
            cache: Mutex::new(BTreeMap::new()),
            next_free: Mutex::new(2),
            label: String::from(String::from_utf8_lossy(raw).trim()),
        };
        // Il nome vero sta nella cartella principale; quello qui sopra spesso resta "NO NAME".
        let root = f.read_dir_raw(0).ok()?;
        f.label = root.chunks(LINE).take_while(|e| e[0] != 0).find(|e| e[0] != 0xE5 && e[11] & 0x3F == 8).map(|e| String::from(String::from_utf8_lossy(&e[..11]).trim())).unwrap_or(f.label);
        if f.label == "NO NAME" {
            f.label.clear();
        }
        Some(f)
    }

    /// Cambia il nome del volume. FAT lo tiene in lettere maiuscole senza accenti.
    pub fn set_label(&mut self, name: &str) -> R<()> {
        let l = label(name).ok_or("con FAT32 il nome puo' avere solo lettere senza accenti, numeri, spazi, - e _")?;
        let mut raw = self.read_dir_raw(0)?;
        let mut it = raw.chunks(LINE);
        let old = it.clone().take_while(|e| e[0] != 0).position(|e| e[0] != 0xE5 && e[11] & 0x3F == 8);
        let at = old.or_else(|| it.position(|e| matches!(e[0], 0 | 0xE5))).ok_or("la cartella principale e' piena")?;
        let e = &mut raw[at * LINE..(at + 1) * LINE];
        e.fill(0);
        e[..11].copy_from_slice(&l);
        fill(e, 0, 0, 8);
        self.write_dir_raw(0, &raw)?;
        // La copia nel settore di avvio, che alcuni programmi guardano per prima.
        let mut b = [0u8; 512];
        self.dev.read(0, &mut b)?;
        let o = if self.kind == Kind::F32 { 71 } else { 43 };
        b[o..o + 11].copy_from_slice(&l);
        self.dev.write(0, &b)?;
        // FAT32 tiene anche una copia di riserva di quel settore.
        let copy = u16::from_le_bytes([b[50], b[51]]) as u64 * (u16::from_le_bytes([b[11], b[12]]) as u64 / 512);
        if self.kind == Kind::F32 && (1..self.fat_start).contains(&copy) {
            self.dev.write(copy, &b)?;
        }
        self.label = String::from(String::from_utf8_lossy(&l).trim());
        Ok(())
    }

    pub fn device(&self) -> Arc<dyn BlockDev> {
        self.dev.clone()
    }
    pub fn total_bytes(&self) -> u64 {
        self.clusters as u64 * self.spc as u64 * 512
    }
    pub fn free_bytes(&self) -> u64 {
        (2..self.clusters + 2).filter(|c| self.entry(*c) == Ok(0)).count() as u64 * self.spc as u64 * 512
    }

    fn cluster_lba(&self, c: u32) -> u64 {
        self.data_start + (c as u64 - 2) * self.spc as u64
    }
    fn csize(&self) -> usize {
        self.spc as usize * 512
    }

    // ---- tabella ----

    /// `n` byte della tabella (al massimo 4), da un punto qualsiasi.
    fn table<T>(&self, at: u64, f: impl Fn(&mut [u8], usize) -> T) -> R<T> {
        let (piece, o) = (at / (PIECE * 512), (at % (PIECE * 512)) as usize);
        let mut c = self.cache.lock();
        if !c.contains_key(&piece) {
            if c.len() > 512 {
                c.clear();
            }
            let n = PIECE.min(self.fat_size.checked_sub(piece * PIECE).ok_or("tabella FAT rovinata")?);
            let mut b = vec![0u8; n as usize * 512];
            self.dev.read(self.fat_start + piece * PIECE, &mut b)?;
            c.insert(piece, b);
        }
        Ok(f(c.get_mut(&piece).unwrap(), o))
    }
    fn byte(&self, at: u64) -> R<u8> {
        self.table(at, |b, o| b.get(o).copied().unwrap_or(0))
    }

    /// Il valore scritto nella tabella per un blocco; la fine di un file vale u32::MAX.
    fn entry(&self, c: u32) -> R<u32> {
        let v = match self.kind {
            Kind::F32 => self.table(c as u64 * 4, |b, o| b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()) & 0x0FFF_FFFF))?,
            Kind::F16 => self.table(c as u64 * 2, |b, o| b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes(x.try_into().unwrap()) as u32))?,
            Kind::F12 => {
                let at = c as u64 * 3 / 2;
                let v = self.byte(at)? as u32 | (self.byte(at + 1)? as u32) << 8;
                if c & 1 != 0 { v >> 4 } else { v & 0xFFF }
            }
        };
        let end = match self.kind {
            Kind::F32 => 0x0FFF_FFF8,
            Kind::F16 => 0xFFF8,
            Kind::F12 => 0xFF8,
        };
        Ok(if v >= end { u32::MAX } else { v })
    }

    /// Cambia piu' voci della tabella, poi le scrive in tutte le copie.
    fn set(&self, list: &[(u32, u32)]) -> R<()> {
        let mut touched: Vec<u64> = Vec::new();
        for &(c, v) in list {
            let (at, bytes): (u64, Vec<u8>) = match self.kind {
                Kind::F32 => {
                    let top = self.table(c as u64 * 4, |b, o| b.get(o + 3).map_or(0, |x| x & 0xF0))?;
                    let mut x = (v & 0x0FFF_FFFF).to_le_bytes();
                    x[3] |= top;
                    (c as u64 * 4, x.to_vec())
                }
                Kind::F16 => (c as u64 * 2, (v as u16).to_le_bytes().to_vec()),
                Kind::F12 => {
                    let at = c as u64 * 3 / 2;
                    let old = self.byte(at)? as u32 | (self.byte(at + 1)? as u32) << 8;
                    let x = if c & 1 != 0 { old & 0xF | (v & 0xFFF) << 4 } else { old & 0xF000 | v & 0xFFF };
                    (at, vec![x as u8, (x >> 8) as u8])
                }
            };
            for (i, x) in bytes.into_iter().enumerate() {
                let p = at + i as u64;
                self.table(p, |b, o| b[o] = x)?;
                if touched.last() != Some(&(p / 512)) {
                    touched.push(p / 512);
                }
            }
        }
        touched.sort_unstable();
        touched.dedup();
        // Settori vicini in una scrittura sola.
        let mut i = 0;
        while i < touched.len() {
            let mut n = 1;
            while i + n < touched.len() && touched[i + n] == touched[i] + n as u64 && touched[i] / PIECE == touched[i + n] / PIECE {
                n += 1;
            }
            let s = touched[i];
            let b = self.table(s * 512, |b, o| b[o..o + n * 512].to_vec())?;
            for k in 0..self.nfats {
                self.dev.write(self.fat_start + k * self.fat_size + s, &b)?;
            }
            i += n;
        }
        Ok(())
    }

    fn chain(&self, first: u32) -> Vec<u32> {
        let mut v = Vec::new();
        let mut c = first;
        while c >= 2 && c < self.clusters + 2 && v.len() <= self.clusters as usize {
            v.push(c);
            c = self.entry(c).unwrap_or(0);
        }
        v
    }

    fn allocate(&self, n: usize) -> R<Vec<u32>> {
        let mut out = Vec::with_capacity(n);
        let from = *self.next_free.lock();
        for k in 0..self.clusters {
            if out.len() == n {
                break;
            }
            let c = (from - 2 + k) % self.clusters + 2;
            if self.entry(c)? == 0 {
                out.push(c);
            }
        }
        if out.len() < n {
            return Err(FULL);
        }
        if let Some(l) = out.last() {
            *self.next_free.lock() = (*l - 1) % self.clusters + 2;
        }
        self.forget_count()?;
        Ok(out)
    }

    /// Il conto dello spazio libero scritto sul disco non vale piu': gli altri sistemi lo rifanno.
    fn forget_count(&self) -> R<()> {
        if self.info > 0 {
            let mut b = [0u8; 512];
            self.dev.read(self.info, &mut b)?;
            if b[..4] == *b"RRaA" && b[488..496] != [0xFF; 8] {
                b[488..496].fill(0xFF);
                self.dev.write(self.info, &b)?;
            }
        }
        Ok(())
    }

    fn link(&self, c: &[u32]) -> R<()> {
        let l: Vec<(u32, u32)> = c.iter().enumerate().map(|(i, x)| (*x, c.get(i + 1).copied().unwrap_or(u32::MAX))).collect();
        self.set(&l)
    }
    fn release(&self, first: u32) -> R<()> {
        let l: Vec<(u32, u32)> = self.chain(first).into_iter().map(|c| (c, 0)).collect();
        self.set(&l)
    }

    /// Tratti vicini, per leggere e scrivere in pochi comandi.
    fn runs(&self, c: &[u32]) -> Vec<(u64, u64)> {
        let mut out: Vec<(u64, u64)> = Vec::new();
        for c in c {
            let l = self.cluster_lba(*c);
            match out.last_mut() {
                Some(x) if x.0 + x.1 == l => x.1 += self.spc as u64,
                _ => out.push((l, self.spc as u64)),
            }
        }
        out
    }
    fn read_runs(&self, c: &[u32]) -> R<Vec<u8>> {
        let mut out = vec![0u8; c.len() * self.csize()];
        let mut o = 0;
        for (l, n) in self.runs(c) {
            let e = o + n as usize * 512;
            self.dev.read(l, &mut out[o..e])?;
            o = e;
        }
        Ok(out)
    }
    fn write_runs(&self, c: &[u32], d: &[u8]) -> R<()> {
        let mut o = 0;
        for (l, n) in self.runs(c) {
            let e = o + n as usize * 512;
            if e <= d.len() {
                self.dev.write(l, &d[o..e])?;
            } else {
                let mut b = d[o.min(d.len())..].to_vec();
                b.resize(e - o, 0);
                self.dev.write(l, &b)?;
            }
            o = e;
        }
        Ok(())
    }

    // ---- cartelle ----

    fn dir_clusters(&self, cluster: u32) -> Vec<u32> {
        self.chain(if cluster == 0 { self.root_cluster } else { cluster })
    }

    fn read_dir_raw(&self, cluster: u32) -> R<Vec<u8>> {
        if cluster == 0 && self.kind != Kind::F32 {
            let mut buf = vec![0u8; self.root_sectors as usize * 512];
            self.dev.read(self.root_start, &mut buf)?;
            return Ok(buf);
        }
        self.read_runs(&self.dir_clusters(cluster))
    }

    fn write_dir_raw(&self, cluster: u32, d: &[u8]) -> R<()> {
        if cluster == 0 && self.kind != Kind::F32 {
            return self.dev.write(self.root_start, d);
        }
        self.write_runs(&self.dir_clusters(cluster), d)
    }

    pub fn list(&self, cluster: u32) -> R<Vec<Entry>> {
        let raw = self.read_dir_raw(cluster)?;
        let mut out = Vec::new();
        let mut lfn: Vec<u16> = Vec::new();
        let mut start = 0;
        for (i, e) in raw.chunks(LINE).enumerate() {
            if e[0] == 0 {
                break;
            }
            if e[0] == 0xE5 {
                lfn.clear();
                continue;
            }
            let attr = e[11];
            if attr & 0x3F == 0x0F {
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
                    start = i;
                }
                part.extend_from_slice(&lfn);
                lfn = part;
                continue;
            }
            if attr & 0x08 != 0 {
                lfn.clear();
                continue; // etichetta del volume
            }
            let first = if lfn.is_empty() { i } else { start };
            let name = if !lfn.is_empty() {
                char::decode_utf16(lfn.iter().copied()).map(|c| c.unwrap_or('?')).collect()
            } else {
                // Windows segna cosi' i nomi brevi scritti in minuscolo.
                let part = |b: &[u8], low: bool| -> String {
                    let s: String = b.iter().enumerate().map(|(i, &b)| if i == 0 && b == 5 { 'å' } else { b as char }).collect();
                    if low || self.fixed() { s.trim_end().to_lowercase() } else { String::from(s.trim_end()) }
                };
                let (base, ext) = (part(&e[0..8], e[12] & 8 != 0), part(&e[8..11], e[12] & 16 != 0));
                if ext.is_empty() { base } else { alloc::format!("{base}.{ext}") }
            };
            lfn.clear();
            if name == "." || name == ".." {
                continue;
            }
            let w = |i: usize| u16::from_le_bytes([e[i], e[i + 1]]) as u32;
            let hi = if self.kind == Kind::F32 { w(20) } else { 0 };
            out.push(Entry {
                name,
                is_dir: attr & 0x10 != 0,
                cluster: (hi << 16) | w(26),
                size: u32::from_le_bytes(e[28..32].try_into().unwrap()),
                modified: w(24) << 16 | w(22),
                span: (first, i),
            });
        }
        Ok(out)
    }

    /// La partizione di avvio, piccola e scritta da noi: i nomi brevi si mostrano in minuscolo.
    fn fixed(&self) -> bool {
        self.label == "OSU-AVVIO"
    }

    pub fn find(&self, path: &str) -> Option<Entry> {
        let mut cur = Entry { name: String::from("/"), is_dir: true, cluster: 0, size: 0, modified: 0, span: (0, 0) };
        for part in path.split('/').filter(|p| !p.is_empty()) {
            cur = self.list(cur.cluster).ok()?.into_iter().find(|e| same(&e.name, part))?;
        }
        Some(cur)
    }

    pub fn read_file(&self, e: &Entry) -> R<Vec<u8>> {
        let mut c = self.chain(e.cluster);
        c.truncate((e.size as usize).div_ceil(self.csize()));
        let mut out = self.read_runs(&c)?;
        if out.len() < e.size as usize {
            return Err("file rovinato");
        }
        out.truncate(e.size as usize);
        Ok(out)
    }

    /// Dove stanno sul disco i dati di un file: (primo settore, settori).
    pub fn extents(&self, e: &Entry) -> Vec<(u64, u64)> {
        self.runs(&self.chain(e.cluster))
    }

    /// Sovrascrive il contenuto di un file esistente; il resto del file viene azzerato.
    pub fn overwrite(&self, e: &Entry, data: &[u8]) -> R<()> {
        if data.len() > e.size as usize {
            return Err("i dati non entrano nello spazio riservato al file");
        }
        let mut c = self.chain(e.cluster);
        c.truncate((e.size as usize).div_ceil(self.csize()));
        self.write_runs(&c, data)
    }

    // ---- scrittura ----

    fn parent(&self, path: &str) -> R<(Entry, String)> {
        let p = path.trim_matches('/');
        let (d, n) = p.rsplit_once('/').unwrap_or(("", p));
        if n.is_empty() || n.len() > 240 || n.chars().any(|c| (c as u32) < 32 || "\"*/:<>?\\|".contains(c)) || n.ends_with([' ', '.']) {
            return Err("nome non valido");
        }
        let d = self.find(d).filter(|d| d.is_dir).ok_or("cartella non trovata")?;
        Ok((d, n.into()))
    }

    pub fn write(&self, path: &str, data: &[u8]) -> R<()> {
        // Prima i dati nuovi in posti liberi, poi la voce, per ultimi si liberano i vecchi.
        self.renew(path, data.len() as u64, |f, c| f.write_runs(c, data)).map(|_| ())
    }

    /// Un file nuovo lungo `len` byte, ancora da riempire: i suoi settori.
    pub fn reserve(&self, path: &str, len: u64) -> R<Vec<(u64, u64)>> {
        self.renew(path, len, |_, _| Ok(())).map(|c| self.runs(&c))
    }

    fn renew(&self, path: &str, len: u64, fill_in: impl FnOnce(&Fat, &[u32]) -> R<()>) -> R<Vec<u32>> {
        if len > u32::MAX as u64 {
            return Err("troppo grande per una chiavetta FAT32: il limite e' 4 GB");
        }
        let (dir, name) = self.parent(path)?;
        let old = self.list(dir.cluster)?.into_iter().find(|e| same(&e.name, &name));
        if old.as_ref().is_some_and(|e| e.is_dir) {
            return Err("e' una cartella");
        }
        let c = self.allocate(len.div_ceil(self.csize() as u64) as usize)?;
        fill_in(self, &c)?;
        self.link(&c)?;
        let first = c.first().copied().unwrap_or(0);
        match &old {
            Some(e) => {
                self.edit(dir.cluster, e.span.1, |l| fill(l, first, len as u32, 0x20))?;
                self.release(e.cluster)?;
            }
            None => self.insert(&dir, &name, first, len as u32, 0x20)?,
        }
        Ok(c)
    }

    pub fn mkdir(&self, path: &str) -> R<()> {
        let (dir, name) = self.parent(path)?;
        if self.list(dir.cluster)?.iter().any(|e| same(&e.name, &name)) {
            return Err("esiste gia'");
        }
        let c = self.allocate(1)?;
        let mut b = vec![0u8; self.csize()];
        for (i, (n, at)) in [(b".          ", c[0]), (b"..         ", dir.cluster)].into_iter().enumerate() {
            let l = &mut b[i * LINE..(i + 1) * LINE];
            l[..11].copy_from_slice(n);
            fill(l, at, 0, 0x10);
        }
        self.write_runs(&c, &b)?;
        self.link(&c)?;
        self.insert(&dir, &name, c[0], 0, 0x10)
    }

    pub fn remove(&self, path: &str) -> R<()> {
        let (dir, name) = self.parent(path)?;
        let e = self.list(dir.cluster)?.into_iter().find(|e| same(&e.name, &name)).ok_or("file non trovato")?;
        if e.is_dir {
            for x in self.list(e.cluster)? {
                self.remove(&alloc::format!("{}/{}", path.trim_end_matches('/'), x.name))?;
            }
        }
        self.erase(dir.cluster, e.span)?;
        self.release(e.cluster)
    }

    pub fn rename(&self, path: &str, new: &str) -> R<()> {
        let (dir, name) = self.parent(path)?;
        let (_, new) = self.parent(&alloc::format!("/{new}"))?;
        let all = self.list(dir.cluster)?;
        let e = all.iter().find(|e| same(&e.name, &name)).ok_or("file non trovato")?;
        if !same(&name, &new) && all.iter().any(|x| same(&x.name, &new)) {
            return Err("esiste gia'");
        }
        let raw = self.read_dir_raw(dir.cluster)?;
        let old: Vec<u8> = raw[e.span.1 * LINE..(e.span.1 + 1) * LINE].to_vec();
        self.erase(dir.cluster, e.span)?;
        self.insert(&dir, &new, e.cluster, e.size, old[11] & 0x37)
    }

    fn edit(&self, dir: u32, i: usize, f: impl FnOnce(&mut [u8])) -> R<()> {
        let mut raw = self.read_dir_raw(dir)?;
        f(&mut raw[i * LINE..(i + 1) * LINE]);
        self.write_dir_raw(dir, &raw)
    }
    fn erase(&self, dir: u32, span: (usize, usize)) -> R<()> {
        let mut raw = self.read_dir_raw(dir)?;
        (span.0..=span.1).for_each(|i| raw[i * LINE] = 0xE5);
        self.write_dir_raw(dir, &raw)
    }

    /// Aggiunge una voce, con il nome lungo se serve.
    fn insert(&self, dir: &Entry, name: &str, first: u32, size: u32, attr: u8) -> R<()> {
        let mut raw = self.read_dir_raw(dir.cluster)?;
        let taken: Vec<[u8; 11]> = raw.chunks(LINE).take_while(|e| e[0] != 0).filter(|e| e[0] != 0xE5).map(|e| e[..11].try_into().unwrap()).collect();
        let (short, exact) = short_name(name, &taken).ok_or("troppi file con lo stesso nome")?;
        let mut lines: Vec<[u8; LINE]> = Vec::new();
        if !exact {
            let sum = short.iter().fold(0u8, |a, b| a.rotate_right(1).wrapping_add(*b));
            let mut w: Vec<u16> = name.encode_utf16().collect();
            let n = w.len().div_ceil(13);
            if w.len() % 13 != 0 {
                w.push(0);
            }
            w.resize(n * 13, 0xFFFF);
            for i in (0..n).rev() {
                let mut l = [0u8; LINE];
                l[0] = i as u8 + 1 | if i + 1 == n { 0x40 } else { 0 };
                (l[11], l[13]) = (0x0F, sum);
                for (k, at) in (1..11).chain(14..26).chain(28..32).step_by(2).zip(&w[i * 13..]).map(|(at, v)| (v, at)) {
                    l[at..at + 2].copy_from_slice(&k.to_le_bytes());
                }
                lines.push(l);
            }
        }
        let mut l = [0u8; LINE];
        l[..11].copy_from_slice(&short);
        fill(&mut l, first, size, attr);
        l[14..18].copy_from_slice(&now().to_le_bytes()); // creato
        lines.push(l);
        // Un tratto libero abbastanza lungo.
        let (mut run, mut at) = (0, None);
        for (i, e) in raw.chunks(LINE).enumerate() {
            run = if e[0] == 0 || e[0] == 0xE5 { run + 1 } else { 0 };
            if run == lines.len() {
                at = Some(i + 1 - run);
                break;
            }
        }
        let at = match at {
            Some(a) => a,
            None if dir.cluster == 0 && self.kind != Kind::F32 => return Err("la cartella principale e' piena"),
            None => {
                let have = self.dir_clusters(dir.cluster);
                let more = self.allocate(1)?;
                self.write_runs(&more, &vec![0u8; self.csize()])?;
                self.set(&[(more[0], u32::MAX), (*have.last().ok_or("cartella rovinata")?, more[0])])?;
                let a = raw.len() / LINE - run;
                raw.resize(raw.len() + self.csize(), 0);
                a
            }
        };
        let end = at + lines.len();
        let was_end = raw[(end - 1) * LINE] == 0;
        for (i, l) in lines.iter().enumerate() {
            raw[(at + i) * LINE..(at + i + 1) * LINE].copy_from_slice(l);
        }
        // Dopo l'ultima voce ci deve essere uno zero.
        if was_end && end * LINE < raw.len() {
            raw[end * LINE] = 0;
        }
        self.write_dir_raw(dir.cluster, &raw)
    }
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

/// Data e ora nel formato delle voci: ora nei primi 16 bit, data nei secondi.
fn now() -> u32 {
    crate::time::now_local().to_fat()
}

fn fill(l: &mut [u8], first: u32, size: u32, attr: u8) {
    let t = now().to_le_bytes();
    l[11] = attr;
    // l[12] resta: dice se il nome breve va mostrato in minuscolo.
    l[18..20].copy_from_slice(&t[2..]);
    l[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    l[22..26].copy_from_slice(&t);
    l[26..28].copy_from_slice(&(first as u16).to_le_bytes());
    l[28..32].copy_from_slice(&size.to_le_bytes());
}

/// Il nome breve (8 + 3 lettere) e se basta da solo.
fn short_name(name: &str, taken: &[[u8; 11]]) -> Option<([u8; 11], bool)> {
    let clean = |s: &str, n: usize| -> (Vec<u8>, bool) {
        let mut v = Vec::new();
        let mut exact = true;
        for c in s.chars() {
            let ok = c.is_ascii_uppercase() || c.is_ascii_digit() || "$%'-_@~`!(){}^#&".contains(c);
            exact &= ok;
            match c {
                _ if ok => v.push(c as u8),
                'a'..='z' => v.push(c.to_ascii_uppercase() as u8),
                ' ' | '.' => {}
                _ => v.push(b'_'),
            }
        }
        exact &= v.len() <= n;
        v.truncate(n);
        (v, exact)
    };
    let (b, e) = name.rsplit_once('.').filter(|x| !x.0.is_empty()).unwrap_or((name, ""));
    let ((base, x), (ext, y)) = (clean(b, 8), clean(e, 3));
    let build = |base: &[u8]| {
        let mut s = [b' '; 11];
        s[..base.len()].copy_from_slice(base);
        s[8..8 + ext.len()].copy_from_slice(&ext);
        s
    };
    if x && y && !base.is_empty() && !taken.contains(&build(&base)) {
        return Some((build(&base), true));
    }
    (1..100_000).find_map(|i| {
        let tail = alloc::format!("~{i}");
        let mut s: Vec<u8> = base.iter().copied().take(8 - tail.len()).collect();
        s.extend_from_slice(tail.as_bytes());
        let s = build(&s);
        (!taken.contains(&s)).then_some((s, false))
    })
}

/// Il nome del volume come lo vuole FAT: undici lettere maiuscole, completate con spazi.
pub fn label(name: &str) -> Option<[u8; 11]> {
    let n = name.trim();
    if n.is_empty() || n.len() > 11 || !n.chars().all(|c| c.is_ascii_alphanumeric() || " -_".contains(c)) {
        return None;
    }
    let mut l = [b' '; 11];
    l[..n.len()].copy_from_slice(n.to_ascii_uppercase().as_bytes());
    Some(l)
}

/// Crea un volume FAT32 vuoto. `sector`: byte per blocco del disco; `start`: dove comincia la
/// partizione, in settori da 512. Qui dentro si conta in settori da 512 byte.
pub fn format(dev: &dyn BlockDev, name: &str, sector: usize, start: u64) -> R<()> {
    let l = label(name).ok_or("con FAT32 il nome puo' avere solo lettere senza accenti, numeri, spazi, - e _")?;
    let unit = (sector as u64 / 512).max(1);
    let total = dev.sectors() / unit * unit;
    const GB: u64 = 1 << 21;
    if total > 256 * GB {
        return Err("troppo grande per FAT32: scegli exFAT");
    }
    let spc = match total {
        n if n <= GB / 4 => 1,
        n if n <= 8 * GB => 8,
        n if n <= 16 * GB => 16,
        n if n <= 32 * GB => 32,
        _ => 64,
    }
    .max(unit);
    // La tabella comincia dopo 1 MiB meno la sua misura, cosi' i dati partono allineati.
    let mut fat = 0;
    let mut clusters = 0;
    let mut reserved = 32 * unit;
    for _ in 0..8 {
        let data = (reserved + 2 * fat).next_multiple_of(2048.min(total / 64 / spc * spc).max(spc).max(unit));
        reserved = data - 2 * fat;
        clusters = total.saturating_sub(data) / spc;
        let need = ((clusters + 2) * 4).div_ceil(512).next_multiple_of(unit);
        if need <= fat {
            break;
        }
        fat = need;
    }
    // Sotto questa soglia gli altri sistemi lo leggerebbero come FAT16.
    if clusters < 65_525 || reserved / unit > 0xFFFF {
        return Err("troppo piccolo per FAT32: scegli exFAT");
    }
    let zero = vec![0u8; 2048 * 512];
    let end = reserved + 2 * fat + spc;
    for at in (0..end).step_by(2048) {
        dev.write(at, &zero[..(end - at).min(2048) as usize * 512])?;
    }
    let mut b = vec![0u8; sector.max(512)];
    b[..11].copy_from_slice(b"\xEB\x58\x90MSWIN4.1");
    b[11..13].copy_from_slice(&(sector.max(512) as u16).to_le_bytes());
    b[13] = (spc / unit) as u8;
    b[14..16].copy_from_slice(&((reserved / unit) as u16).to_le_bytes());
    b[16] = 2;
    b[21] = 0xF8;
    b[24..28].copy_from_slice(&[63, 0, 255, 0]);
    b[28..32].copy_from_slice(&((start / unit) as u32).to_le_bytes());
    b[32..36].copy_from_slice(&((total / unit) as u32).to_le_bytes());
    b[36..40].copy_from_slice(&((fat / unit) as u32).to_le_bytes());
    b[44] = 2;
    (b[48], b[50], b[64], b[66]) = (1, 6, 0x80, 0x29);
    crate::random::fill(&mut b[67..71]);
    b[71..82].copy_from_slice(&l);
    b[82..90].copy_from_slice(b"FAT32   ");
    // Senza sistema: chi prova ad avviarlo si ferma qui.
    b[90..93].copy_from_slice(&[0xF4, 0xEB, 0xFD]);
    (b[510], b[511]) = (0x55, 0xAA);
    let mut info = vec![0u8; sector.max(512)];
    info[..4].copy_from_slice(b"RRaA");
    info[484..488].copy_from_slice(b"rrAa");
    info[488..492].copy_from_slice(&(clusters as u32 - 1).to_le_bytes());
    info[492..496].copy_from_slice(&3u32.to_le_bytes());
    (info[510], info[511]) = (0x55, 0xAA);
    let mut first = vec![0u8; sector.max(512)];
    for (i, v) in [0x0FFF_FFF8u32, 0x0FFF_FFFF, 0x0FFF_FFFF].iter().enumerate() {
        first[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    (0..2).try_for_each(|k| dev.write(reserved + k * fat, &first))?;
    let mut root = vec![0u8; sector.max(512)];
    root[..11].copy_from_slice(&l);
    fill(&mut root[..LINE], 0, 0, 8);
    dev.write(reserved + 2 * fat, &root)?;
    for at in [6 * unit, 0] {
        dev.write(at + unit, &info)?;
        dev.write(at, &b)?;
    }
    Ok(())
}
