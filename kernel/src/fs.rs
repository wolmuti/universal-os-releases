//! Albero dei file visto dai programmi Linux e Windows.
//!
//! I nodi stanno in memoria; il contenuto arriva su richiesta da:
//!  - l'immagine delle applicazioni (compressa, sola lettura, dal CD o dal disco);
//!  - i dischi del sistema (/dati, /sistema, /cd...), tramite il VFS del kernel;
//!  - i dati salvati in /sistema/linux, che conservano le modifiche tra un avvio e l'altro.
//!
//! Le pagine lette restano in memoria come cache e vengono mappate direttamente nei processi.

use crate::block::BlockDev;
use crate::errno::*;
use crate::image::Image;
use crate::memory;
use crate::paging::phys_to_virt;
use crate::smp::Bkl;
use crate::vfs;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::{Arc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub const S_IFMT: u32 = 0o170000;
pub const S_IFDIR: u32 = 0o040000;
pub const S_IFREG: u32 = 0o100000;
pub const S_IFLNK: u32 = 0o120000;
pub const S_IFCHR: u32 = 0o020000;
pub const S_IFIFO: u32 = 0o010000;
pub const S_IFSOCK: u32 = 0o140000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dev {
    Null,
    Zero,
    Full,
    Random,
    Tty,
    Ptmx,
    Pts(u32),
    Ponte,
    Finestra,
    /// Una riga scritta qui compare nella barra del desktop.
    Avviso,
    /// A che punto e' un'installazione (gui/progresso.rs).
    Progresso,
    /// Le stampanti: si leggono i nomi, si scrive "numero, file, titolo" per stampare.
    Stampa,
    /// Il testo copiato, per il servizio degli appunti di Android.
    Appunti,
    /// Domanda all'utente con pulsanti: si scrive il testo, si legge la risposta.
    Domanda,
    /// Il programma dice chi e' (per i permessi).
    Programma,
    Audio,
    /// Comunicazione tra i processi di Android: binder, hwbinder, vndbinder.
    Binder(u8),
    /// Il diario del nucleo: le righe di init di Android finiscono sulla seriale.
    Kmsg,
    /// Schermo di Android.
    Fb,
    /// Memoria condivisa dei decodificatori di Android (DMA-BUF): qui e' memoria normale.
    Memoria,
    /// Dito (0) e tastiera (1) di Android.
    Input(u8),
    Fuse,
    /// Schede PCI e rete per i driver di Linux.
    Scheda,
    Rete,
    Radio,
    /// Il firmware, per osu-energia.
    Energia,
}

pub enum Kind {
    Dir(BTreeMap<String, Arc<Node>>),
    File,
    Link(String),
    /// Collegamento di /proc che porta direttamente a un nodo.
    Magic(Arc<Node>, String),
    Dev(Dev),
    Fifo(Arc<crate::pipe::Pipe>),
    Sock(Weak<crate::unix::Unix>),
    ProcDir(String),
    ProcFile(String),
}

pub enum Back {
    None,
    Image(&'static Image, u32),
    Ext(Arc<dyn BlockDev>),
}

pub struct NodeIn {
    pub kind: Kind,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub nlink: u32,
    pub size: u64,
    pub atime: u64,
    pub mtime: u64,
    pub ctime: u64,
    pub parent: Weak<Node>,
    pub name: String,
    pages: BTreeMap<u64, u64>,
    back: Back,
    back_len: u64,
    /// Il punto piu' basso scritto da quando e' cominciato l'ultimo salvataggio.
    pub low: u64,
    /// Contenuto cambiato rispetto a `back`: le pagine non si possono scartare.
    pub modified: bool,
    pub mmap_w: bool,
    /// Da salvare in modo permanente (creato o cambiato rispetto all'immagine).
    pub upper: bool,
    pub dirty: bool,
    pub store_id: u32,
    /// Cartella (o file) di un disco del sistema, gestita dal VFS.
    pub host: bool,
    listed: u64,
    /// Non va salvato (/tmp, /run, cache...).
    pub volatile: bool,
    pub removed: Vec<String>,
    in_cache_list: bool,
    /// Scritture negate/lette per memfd sigillati.
    pub seals: u32,
}

pub struct Node {
    pub ino: u64,
    pub i: Bkl<NodeIn>,
}

static NEXT_INO: AtomicU64 = AtomicU64::new(2);
static NEXT_STORE: AtomicU32 = AtomicU32::new(1);
pub static TREE_DIRTY: AtomicBool = AtomicBool::new(false);
static ROOT: Bkl<Option<Arc<Node>>> = Bkl::new(None);
static CACHED: Bkl<Vec<Weak<Node>>> = Bkl::new(Vec::new());

pub const NAME_MAX: usize = 255;

impl Drop for Node {
    fn drop(&mut self) {
        for (_, f) in core::mem::take(&mut self.i.g().pages) {
            memory::decref(f);
        }
    }
}

pub fn now() -> u64 {
    crate::time::real_ns()
}

impl Node {
    pub fn new(kind: Kind, mode: u32) -> Arc<Node> {
        let t = now();
        Arc::new(Node {
            ino: NEXT_INO.fetch_add(1, Ordering::Relaxed),
            i: Bkl::new(NodeIn {
                kind, mode, uid: 0, gid: 0, nlink: 1, size: 0, atime: t, mtime: t, ctime: t,
                parent: Weak::new(), name: String::new(), pages: BTreeMap::new(), back: Back::None, back_len: 0, low: u64::MAX,
                modified: false, mmap_w: false, upper: false, dirty: false, store_id: 0, host: false, listed: 0,
                volatile: false, removed: Vec::new(), in_cache_list: false, seals: 0,
            }),
        })
    }
    pub fn dir(mode: u32) -> Arc<Node> {
        Node::new(Kind::Dir(BTreeMap::new()), S_IFDIR | mode)
    }
    pub fn file(mode: u32) -> Arc<Node> {
        Node::new(Kind::File, S_IFREG | mode)
    }
    /// File anonimo in memoria (memfd, memoria condivisa, contenuti di /proc).
    pub fn anon(name: &str) -> Arc<Node> {
        let n = Node::file(0o600);
        n.i.g().name = name.to_string();
        n.i.g().volatile = true;
        n.i.g().modified = true;
        n
    }
    pub fn from_bytes(name: &str, data: &[u8]) -> Arc<Node> {
        let n = Node::anon(name);
        let _ = n.write_at(0, data);
        n.i.g().mode = S_IFREG | 0o444;
        n
    }
    pub fn from_image(kind: Kind, mode: u32, img: &'static Image, first: u32, size: u64) -> Arc<Node> {
        let n = Node::new(kind, mode);
        let i = n.i.g();
        if size > 0 {
            i.back = Back::Image(img, first);
        }
        i.back_len = size;
        i.size = size;
        n
    }

    pub fn is_dir(&self) -> bool {
        matches!(self.i.g().kind, Kind::Dir(_) | Kind::ProcDir(_))
    }
    pub fn size(&self) -> u64 {
        self.i.g().size
    }

    pub fn path(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut name = self.i.g().name.clone();
        let mut p = self.i.g().parent.upgrade();
        while let Some(n) = p {
            parts.push(name);
            name = n.i.g().name.clone();
            p = n.i.g().parent.upgrade();
        }
        if parts.is_empty() {
            return if self.is_dir() { String::from("/") } else { name };
        }
        let mut s = String::new();
        for x in parts.iter().rev() {
            s.push('/');
            s.push_str(x);
        }
        s
    }

    /// Segna il nodo come cambiato (per il salvataggio).
    pub fn touch(&self) {
        let i = self.i.g();
        if !i.volatile && !i.host {
            i.upper = true;
            TREE_DIRTY.store(true, Ordering::Release);
        }
    }

    // ---- contenuto ----

    pub fn device_page(&self, off: u64) -> Option<u64> {
        match self.i.g().kind {
            Kind::Dev(Dev::Scheda) => crate::schede::page(off),
            Kind::Dev(Dev::Energia) => crate::energia::page(off),
            _ => None,
        }
    }
    pub fn cached(&self, idx: u64) -> Option<u64> {
        self.i.g().pages.get(&idx).copied()
    }

    pub fn mark_dirty(&self, idx: u64) {
        let i = self.i.g();
        i.low = i.low.min(idx << 12);
        i.modified = true;
        i.mmap_w = true;
        self.first_change();
        i.dirty = true;
        self.touch();
    }

    /// Un documento gia' su disco sta per cambiare: prima se ne tiene una copia.
    fn first_change(&self) {
        let i = self.i.g();
        if i.host && !i.dirty && i.nlink > 0 {
            crate::guardia::changing(self, true, false);
        }
    }

    fn list_cached(self: &Node) {
        // Registrazione pigra per il recupero di memoria: fatta da `page`.
        let _ = self;
    }

    /// Pagina `idx` del file, caricandola se serve. Il riferimento resta alla cache.
    pub fn page(&self, idx: u64, _map: bool) -> Option<u64> {
        let i = self.i.g();
        if let Some(f) = i.pages.get(&idx) {
            return Some(*f);
        }
        let off = idx << 12;
        if off >= i.size {
            return None;
        }
        if off < i.back_len {
            // Chi legge senza `prepare` non deve trovare zeri al posto del contenuto salvato.
            if matches!(i.back, Back::None) && i.store_id != 0 && !i.host {
                i.back = Back::Ext(self.saved().ok()?.1);
            }
            match &i.back {
                Back::Image(img, first) => {
                    let c = idx / img.per;
                    let mut buf = crate::image::BUF.lock();
                    let n = img.chunk(first + c as u32, &mut buf)?;
                    let base = c * img.per;
                    for k in 0..(n as u64).div_ceil(4096) {
                        if i.pages.contains_key(&(base + k)) || (base + k) << 12 >= i.back_len {
                            continue;
                        }
                        let f = crate::mm::alloc_user(false)?;
                        let s = (k as usize) << 12;
                        let e = (s + 4096).min(n);
                        let d = unsafe { core::slice::from_raw_parts_mut(phys_to_virt(f), 4096) };
                        d[..e - s].copy_from_slice(&buf.data[s..e]);
                        d[e - s..].fill(0);
                        i.pages.insert(base + k, f);
                    }
                }
                Back::Ext(dev) => {
                    let base = idx & !31;
                    // Chi legge di seguito riceve un pezzo piu' lungo: su un disco lento conta quante volte si chiede.
                    let ahead = if base > 0 && i.pages.contains_key(&(base - 1)) { 128 } else { 32 };
                    let end = (base + ahead).min(i.back_len.div_ceil(4096));
                    let mut buf = vec![0u8; ((end - base) as usize) << 12];
                    let avail = (dev.sectors() * 512).saturating_sub(base << 12).min(buf.len() as u64) as usize & !511;
                    if dev.read(base * 8, &mut buf[..avail]).is_err() {
                        crate::serial_log(format_args!("[file] errore di lettura di {}", self.path()));
                        return None;
                    }
                    let valid = (i.back_len - (base << 12)).min(buf.len() as u64) as usize;
                    buf[valid..].fill(0);
                    for k in 0..end - base {
                        if i.pages.contains_key(&(base + k)) {
                            continue;
                        }
                        let f = crate::mm::alloc_user(false)?;
                        let s = (k as usize) << 12;
                        unsafe { core::ptr::copy_nonoverlapping(buf[s..].as_ptr(), phys_to_virt(f), 4096) };
                        i.pages.insert(base + k, f);
                    }
                }
                Back::None => {}
            }
            if let Some(f) = i.pages.get(&idx) {
                return Some(*f);
            }
        }
        let f = crate::mm::alloc_user(true)?;
        i.pages.insert(idx, f);
        i.modified |= matches!(i.back, Back::None);
        Some(f)
    }

    pub fn enlist(self: &Arc<Node>) {
        let i = self.i.g();
        if !i.in_cache_list && !matches!(i.back, Back::None) {
            i.in_cache_list = true;
            CACHED.g().push(Arc::downgrade(self));
        }
    }

    pub fn read_at(&self, off: u64, out: &mut [u8]) -> Result<usize, i32> {
        let size = self.size();
        if off >= size {
            return Ok(0);
        }
        let n = (out.len() as u64).min(size - off) as usize;
        let mut done = 0;
        while done < n {
            let p = off + done as u64;
            let o = (p & 4095) as usize;
            let k = (4096 - o).min(n - done);
            let f = self.page(p >> 12, false).ok_or(EIO)?;
            unsafe { core::ptr::copy_nonoverlapping(phys_to_virt(f).add(o), out[done..].as_mut_ptr(), k) };
            done += k;
        }
        Ok(n)
    }

    /// Legge direttamente nella memoria del processo.
    pub fn read_user(&self, off: u64, a: u64, len: usize) -> Result<usize, i32> {
        let size = self.size();
        if off >= size {
            return Ok(0);
        }
        let n = (len as u64).min(size - off) as usize;
        let mut done = 0;
        while done < n {
            let p = off + done as u64;
            let o = (p & 4095) as usize;
            let k = (4096 - o).min(n - done);
            let f = self.page(p >> 12, false).ok_or(EIO)?;
            // Tiene la pagina: la copia puo' provocare un fault che svuota la cache.
            memory::incref(f);
            let r = crate::mm::copy_out(a + done as u64, unsafe { core::slice::from_raw_parts(phys_to_virt(f).add(o), k) });
            memory::decref(f);
            r?;
            done += k;
        }
        Ok(n)
    }

    fn wpage(&self, idx: u64, whole: bool) -> Result<u64, i32> {
        let i = self.i.g();
        if let Some(f) = i.pages.get(&idx) {
            return Ok(*f);
        }
        if !whole && (idx << 12) < i.back_len {
            return self.page(idx, false).ok_or(ENOSPC);
        }
        let f = crate::mm::alloc_user(true).ok_or(ENOSPC)?;
        i.pages.insert(idx, f);
        Ok(f)
    }

    pub fn write_at(&self, off: u64, data: &[u8]) -> Result<usize, i32> {
        if !matches!(self.i.g().kind, Kind::File) {
            return Err(EINVAL);
        }
        let mut done = 0;
        self.i.g().change(off);
        while done < data.len() {
            let p = off + done as u64;
            let o = (p & 4095) as usize;
            let k = (4096 - o).min(data.len() - done);
            let f = self.wpage(p >> 12, k == 4096)?;
            unsafe { core::ptr::copy_nonoverlapping(data[done..].as_ptr(), phys_to_virt(f).add(o), k) };
            done += k;
        }
        self.wrote(off + done as u64);
        Ok(done)
    }

    pub fn write_user(&self, off: u64, a: u64, len: usize) -> Result<usize, i32> {
        let mut done = 0;
        self.i.g().change(off);
        while done < len {
            let p = off + done as u64;
            let o = (p & 4095) as usize;
            let k = (4096 - o).min(len - done);
            let f = self.wpage(p >> 12, false)?;
            crate::mm::copy_in(unsafe { core::slice::from_raw_parts_mut(phys_to_virt(f).add(o), k) }, a + done as u64)?;
            done += k;
            self.i.g().size = self.i.g().size.max(off + done as u64);
        }
        self.wrote(off + done as u64);
        Ok(done)
    }

    fn wrote(&self, end: u64) {
        let i = self.i.g();
        i.size = i.size.max(end);
        i.mtime = now();
        i.ctime = i.mtime;
        self.first_change();
        i.dirty = true;
        self.touch();
    }

    pub fn truncate(&self, n: u64) {
        let i = self.i.g();
        if n < i.size {
            let first = n.div_ceil(4096);
            let gone: Vec<u64> = i.pages.range(first..).map(|x| *x.0).collect();
            for k in gone {
                memory::decref(i.pages.remove(&k).unwrap());
            }
            if n & 4095 != 0 && ((n >> 12) << 12) < i.back_len.max(i.size) {
                if let Some(f) = self.page(n >> 12, false) {
                    unsafe { core::ptr::write_bytes(phys_to_virt(f).add((n & 4095) as usize), 0, 4096 - (n & 4095) as usize) };
                }
            }
            i.back_len = i.back_len.min(n);
        }
        i.change(n);
        i.size = n;
        self.wrote(n.min(i.size));
    }

    pub fn bytes(&self) -> Result<Vec<u8>, i32> {
        let n = self.size() as usize;
        let mut v = Vec::new();
        v.try_reserve_exact(n).map_err(|_| ENOMEM)?;
        v.resize(n, 0);
        self.read_at(0, &mut v)?;
        Ok(v)
    }

    /// Legge un tratto senza tenere in memoria quello che sta gia' su disco (`off` e la
    /// lunghezza multipli di una pagina): serve a salvare i file lunghi.
    pub fn peek(&self, off: u64, out: &mut [u8]) -> Result<(), i32> {
        let i = self.i.g();
        out.fill(0);
        if matches!(i.back, Back::None) && i.store_id != 0 && !i.host && i.back_len > 0 {
            i.back = Back::Ext(self.saved()?.1);
        }
        let mut at = 0;
        while at < out.len() && off + (at as u64) < i.size {
            let p = off + at as u64;
            let k = (out.len() - at).min(4096);
            let have = i.pages.get(&(p >> 12)).copied();
            let f = match (&i.back, have) {
                (_, Some(f)) => Some(f),
                (Back::Ext(dev), None) if p < i.back_len => {
                    // Tutte le pagine di seguito che mancano, in una lettura sola.
                    let mut e = at + k;
                    while e < out.len() && off + (e as u64) < i.back_len && !i.pages.contains_key(&((off + e as u64) >> 12)) {
                        e = (e + 4096).min(out.len());
                    }
                    let whole = (e - at) & !511;
                    let avail = (dev.sectors() * 512).saturating_sub(p).min(whole as u64) as usize;
                    dev.read(p / 512, &mut out[at..at + avail]).map_err(|_| EIO)?;
                    let valid = (i.back_len - p).min((e - at) as u64) as usize;
                    out[at + valid..e].fill(0);
                    at = e;
                    continue;
                }
                (Back::None, None) => None,
                (_, None) if p < i.back_len => Some(self.page(p >> 12, false).ok_or(EIO)?),
                _ => None,
            };
            if let Some(f) = f {
                unsafe { core::ptr::copy_nonoverlapping(phys_to_virt(f), out[at..].as_mut_ptr(), k) };
            }
            at += k;
        }
        Ok(())
    }

    // ---- cartelle ----

    pub fn entries(&self) -> Option<&mut BTreeMap<String, Arc<Node>>> {
        match &mut self.i.g().kind {
            Kind::Dir(m) => Some(m),
            _ => None,
        }
    }

    fn host_path(&self) -> String {
        self.path()
    }

    /// Aggiorna l'elenco di una cartella dei dischi del sistema.
    fn refresh(self: &Arc<Node>) {
        let i = self.i.g();
        if !i.host || !self.is_dir() {
            return;
        }
        let t = crate::time::mono_ns();
        if i.listed != 0 && t - i.listed < 1_000_000_000 && i.listed > vfs::TOUCHED.load(Ordering::Relaxed) {
            return;
        }
        i.listed = t.max(1);
        let path = self.host_path();
        let Ok(list) = vfs::with(|v| v.list(&path)) else { return };
        let Kind::Dir(map) = &mut i.kind else { return };
        map.retain(|n, c| c.i.g().dirty || list.iter().any(|e| &e.name == n));
        for e in list {
            let t = if e.modified > 0 { crate::time::from_fat(e.modified) } else { now() };
            if let Some(c) = map.get(&e.name) {
                let ci = c.i.g();
                if !ci.dirty && !e.is_dir && (ci.size != e.size || ci.mtime != t) && Arc::strong_count(c) == 1 {
                    map.remove(&e.name);
                } else {
                    continue;
                }
            }
            let c = if e.is_dir { Node::dir(0o755) } else { Node::file(0o644) };
            let ci = c.i.g();
            ci.host = true;
            ci.name = e.name.clone();
            ci.parent = Arc::downgrade(self);
            (ci.uid, ci.gid) = (i.uid, i.gid);
            (ci.atime, ci.mtime, ci.ctime) = (t, t, t);
            ci.size = e.size;
            ci.back_len = e.size;
            map.insert(e.name, c);
        }
    }

    /// Lunghezza e posizione su disco del contenuto salvato.
    fn saved(&self) -> Result<(u64, Arc<dyn BlockDev>), i32> {
        crate::store::place(self.i.g().store_id).ok_or(EIO)
    }

    /// Prepara la lettura di un file dei dischi del sistema.
    pub fn prepare(self: &Arc<Node>) -> Result<(), i32> {
        let i = self.i.g();
        if i.host && !i.modified && i.back_len > 0 && matches!(i.back, Back::None) && matches!(i.kind, Kind::File) {
            let p = self.host_path();
            let (len, dev) = vfs::with(|v| v.open_extents(&p)).map_err(|_| EACCES)?;
            i.back_len = len;
            i.size = len;
            i.back = Back::Ext(dev);
        }
        if i.store_id != 0 && !i.host && !i.modified && i.back_len > 0 && matches!(i.back, Back::None) {
            let (len, dev) = self.saved()?;
            i.set_back(dev, len);
        }
        self.enlist();
        Ok(())
    }

    /// Scrive su disco un file di /dati o /sistema.
    pub fn flush_host(self: &Arc<Node>) -> Result<(), i32> {
        let i = self.i.g();
        if !i.host || !i.dirty || !matches!(i.kind, Kind::File) || i.nlink == 0 {
            return Ok(());
        }
        let p = self.host_path();
        let fail = |e: &str| {
            crate::serial_log(format_args!("[file] {p}: {e}"));
            if e.contains("permesso") { EACCES } else if e.contains("nome") { EINVAL } else { ENOSPC }
        };
        // Un file lungo tutto in memoria va sul disco a pezzi, senza farne un'altra copia.
        let long = i.size > 16 << 20 && (i.pages.len() as u64) << 12 >= i.size;
        let place = if long { on_disk(|v| v.reserve(&p, i.size)).map_err(fail)? } else { None };
        if let Some((dev, runs)) = place {
            let mut buf = vec![0u8; 4 << 20];
            let mut at = 0;
            while at < i.size {
                let k = (i.size - at).min(buf.len() as u64) as usize;
                self.peek(at, &mut buf[..k])?;
                buf[k..].fill(0);
                crate::copia::put(&*dev, &runs, at / 512, &buf[..k.next_multiple_of(512)]).map_err(fail)?;
                at += k as u64;
            }
            i.dirty = i.mmap_w;
        } else {
            let data = self.bytes()?;
            i.dirty = i.mmap_w;
            on_disk(|v| v.write(&p, &data)).map_err(fail)?;
        }
        if let Ok(mut t) = vfs::with(|v| v.stat_time(&p)).map(|t| crate::time::from_fat(t)) {
            core::mem::swap(&mut i.mtime, &mut t);
        }
        Ok(())
    }

    /// (modifica, dimensione): cambia quando cambia il contenuto.
    pub fn stamp(&self) -> (u64, u64) {
        let i = self.i.g();
        (i.mtime, i.size)
    }

    pub fn lookup(self: &Arc<Node>, name: &str) -> Option<Arc<Node>> {
        if name == "." {
            return Some(self.clone());
        }
        if name == ".." {
            return Some(self.i.g().parent.upgrade().unwrap_or_else(|| self.clone()));
        }
        self.refresh();
        match &self.i.g().kind {
            Kind::Dir(m) => m.get(name).cloned(),
            Kind::ProcDir(p) => {
                let n = crate::proc::child(p, name)?;
                n.i.g().parent = Arc::downgrade(self);
                n.i.g().name = name.to_string();
                Some(n)
            }
            _ => None,
        }
    }

    pub fn names(self: &Arc<Node>) -> Vec<(String, u64, u32)> {
        self.refresh();
        match &self.i.g().kind {
            Kind::Dir(m) => m.iter().map(|(n, c)| (n.clone(), c.ino, c.i.g().mode)).collect(),
            Kind::ProcDir(p) => crate::proc::list(p),
            _ => Vec::new(),
        }
    }

    pub fn attach(self: &Arc<Node>, name: &str, n: Arc<Node>) {
        let i = n.i.g();
        i.parent = Arc::downgrade(self);
        i.name = name.to_string();
        if self.i.g().volatile {
            i.volatile = true;
        }
        if let Some(m) = self.entries() {
            m.insert(name.to_string(), n);
        }
    }

    /// Lo stesso nodo raggiungibile anche da qui, come con un montaggio "bind".
    pub fn alias(self: &Arc<Node>, name: &str, n: Arc<Node>) {
        if let Some(m) = self.entries() {
            m.insert(name.to_string(), n);
        }
    }

    /// Sta nella memoria comune di Android (foto, documenti)? La usano tutte le sue app.
    fn in_media(&self) -> bool {
        let Some(top) = crate::android::MEDIA.g().upgrade().filter(|_| crate::process::proc().droid) else { return false };
        let common = crate::android::common();
        if core::ptr::eq(self, &*top) || common.as_ref().is_some_and(|c| core::ptr::eq(self, &**c)) {
            return true;
        }
        let mut p = self.i.g().parent.upgrade();
        for _ in 0..64 {
            let Some(x) = p else { return false };
            if Arc::ptr_eq(&x, &top) || common.as_ref().is_some_and(|c| Arc::ptr_eq(&x, c)) {
                return true;
            }
            p = x.i.g().parent.upgrade();
        }
        false
    }

    /// Aggiunge un nodo nuovo creato da un programma.
    pub fn create(self: &Arc<Node>, name: &str, n: Arc<Node>, uid: u32, gid: u32) -> Result<(), i32> {
        let me = self.i.g();
        if me.nlink == 0 || self.entries().is_none() {
            return Err(if self.is_dir() { ENOENT } else { ENOTDIR });
        }
        if name.len() > NAME_MAX {
            return Err(ENAMETOOLONG);
        }
        let i = n.i.g();
        (i.uid, i.gid) = (uid, gid);
        i.host = me.host;
        if me.host && crate::process::proc().droid {
            (i.uid, i.gid) = (me.uid, me.gid);
            i.mode |= if n.is_dir() { 0o755 } else { 0o644 };
        }
        self.attach(name, n.clone());
        if me.host {
            let p = n.path();
            let r = match &i.kind {
                Kind::Dir(_) => on_disk(|v| v.mkdir(&p)),
                Kind::File => {
                    i.dirty = true;
                    i.modified = true;
                    on_disk(|v| v.write(&p, &[]))
                }
                _ => Err("non supportato"),
            };
            if let Err(e) = r {
                self.entries().unwrap().remove(name);
                if e.contains("spazio") {
                    return Err(ENOSPC);
                }
                return Err(if matches!(i.kind, Kind::Dir(_) | Kind::File) { EACCES } else { EPERM });
            }
        } else {
            i.dirty = matches!(i.kind, Kind::File);
            n.touch();
        }
        me.mtime = now();
        me.ctime = me.mtime;
        Ok(())
    }

    pub fn remove(self: &Arc<Node>, name: &str, dir: bool) -> Result<(), i32> {
        self.refresh();
        let Some(m) = self.entries() else { return Err(ENOTDIR) };
        let n = m.get(name).cloned().ok_or(ENOENT)?;
        if n.is_dir() != dir {
            return Err(if dir { ENOTDIR } else { EISDIR });
        }
        if dir && !n.names().is_empty() {
            return Err(ENOTEMPTY);
        }
        if self.i.g().host {
            // Chi ha il file aperto continua a leggerlo: serve averlo tutto in memoria.
            if Arc::strong_count(&n) > 2 && !dir {
                let _ = n.prepare();
                for k in 0..n.size().div_ceil(4096) {
                    n.page(k, false);
                }
                n.i.g().modified = true;
            }
            let p = n.path();
            if !dir {
                crate::guardia::changing(&n, true, true);
            }
            on_disk(|v| v.remove(&p)).map_err(|_| EACCES)?;
        }
        m.remove(name);
        let i = n.i.g();
        i.nlink = if dir { 0 } else { i.nlink.saturating_sub(1) };
        self.whiteout(name, &n);
        self.i.g().mtime = now();
        Ok(())
    }

    fn whiteout(&self, name: &str, _n: &Arc<Node>) {
        let i = self.i.g();
        if !i.volatile && !i.host {
            if !i.removed.iter().any(|x| x == name) {
                i.removed.push(name.to_string());
            }
            TREE_DIRTY.store(true, Ordering::Release);
        }
    }
}

pub fn rename(od: &Arc<Node>, on: &str, nd: &Arc<Node>, nn: &str, flags: u32) -> Result<(), i32> {
    let n = od.lookup(on).ok_or(ENOENT)?;
    let target = nd.lookup(nn);
    if let Some(t) = &target {
        if Arc::ptr_eq(t, &n) {
            return Ok(());
        }
        if flags & 1 != 0 {
            return Err(EEXIST);
        }
        if flags & 2 != 0 {
            return Err(EINVAL);
        }
        if t.is_dir() != n.is_dir() {
            return Err(if t.is_dir() { EISDIR } else { ENOTDIR });
        }
        if t.is_dir() && !t.names().is_empty() {
            return Err(ENOTEMPTY);
        }
    }
    // Una cartella non puo' finire dentro se stessa.
    if n.is_dir() {
        let mut p = Some(nd.clone());
        while let Some(x) = p {
            if Arc::ptr_eq(&x, &n) {
                return Err(EINVAL);
            }
            p = x.i.g().parent.upgrade();
        }
    }
    let (oh, nh) = (od.i.g().host, nd.i.g().host);
    if (oh || nh) && n.is_dir() {
        if !(oh && nh && Arc::ptr_eq(od, nd)) {
            return Err(EXDEV);
        }
        let p = n.path();
        on_disk(|v| v.rename(&p, nn)).map_err(|_| EACCES)?;
        od.entries().unwrap().remove(on);
        nd.attach(nn, n);
        return Ok(());
    }
    if oh || nh {
        // Tra dischi diversi: porta il contenuto in memoria e riscrivilo a destinazione.
        n.prepare()?;
        for k in 0..n.size().div_ceil(4096) {
            n.page(k, false).ok_or(EIO)?;
        }
    }
    if target.is_some() {
        nd.remove(nn, n.is_dir())?;
    }
    if oh {
        crate::guardia::changing(&n, false, false);
        let p = n.path();
        on_disk(|v| v.remove(&p)).map_err(|_| EACCES)?;
    }
    od.entries().ok_or(ENOTDIR)?.remove(on);
    od.whiteout(on, &n);
    nd.attach(nn, n.clone());
    let i = n.i.g();
    i.host = nh;
    i.volatile = nd.i.g().volatile;
    i.ctime = now();
    if oh || nh {
        i.modified = true;
        i.dirty = true;
        i.back = Back::None;
        i.back_len = 0;
        i.low = 0;
        n.flush_host()?;
    }
    mark_tree(&n);
    od.i.g().mtime = i.ctime;
    nd.i.g().mtime = i.ctime;
    Ok(())
}

/// Dopo uno spostamento tutto il ramo va salvato al nuovo posto.
fn mark_tree(n: &Arc<Node>) {
    n.touch();
    let i = n.i.g();
    if matches!(i.kind, Kind::File) && i.upper && i.store_id == 0 {
        i.dirty = true;
    }
    if let Some(m) = n.entries() {
        for c in m.values() {
            c.i.g().volatile = i.volatile;
            mark_tree(c);
        }
    }
}

/// Libera pagine di file non modificati e non mappati.
pub fn shrink_cache(want: u64) {
    static CURSOR: AtomicU64 = AtomicU64::new(0);
    let list = CACHED.g();
    list.retain(|w| w.strong_count() > 0);
    let n = list.len();
    let mut freed = 0;
    for k in 0..n {
        let i = (CURSOR.load(Ordering::Relaxed) as usize + k) % n;
        if let Some(node) = list[i].upgrade() {
            let ni = node.i.g();
            if ni.modified {
                continue;
            }
            let drop: Vec<u64> = ni.pages.iter().filter(|p| memory::refcount(*p.1) == 1).map(|p| *p.0).collect();
            for d in drop {
                memory::decref(ni.pages.remove(&d).unwrap());
                freed += 1;
            }
        }
        if freed >= want {
            CURSOR.store(i as u64 + 1, Ordering::Relaxed);
            break;
        }
    }
}

pub fn cached_pages() -> u64 {
    CACHED.g().iter().filter_map(|w| w.upgrade()).map(|n| n.i.g().pages.len() as u64).sum()
}

// ---------------- percorsi ----------------

pub fn root() -> Arc<Node> {
    ROOT.g().as_ref().expect("radice").clone()
}
pub fn ready() -> bool {
    ROOT.g().is_some()
}

pub struct Walk {
    pub parent: Arc<Node>,
    pub name: String,
    pub node: Option<Arc<Node>>,
    /// Il percorso finiva con '/'.
    pub slash: bool,
    /// Il montaggio in cui si trova il punto d'arrivo (vedi monta.rs); 0 fuori dagli spazi dei montaggi.
    pub m: u32,
}

/// Cartelle in comune fra il sistema e chi ha una radice sua (le app Android).
const SHARED: [&str; 7] = ["proc", "dev", "sys", "tmp", "run", "home", "dati"];
/// Android completo vede i documenti solo dalla sua cartella in comune (android::common).
fn shared(name: &str) -> bool {
    let p = crate::process::proc();
    !p.sp.stretta && SHARED[..if p.droid { 3 } else { 7 }].contains(&name)
}
/// Anche utenti, nomi di rete e ora sono quelli del sistema.
const SHARED_ETC: [&str; 5] = ["passwd", "group", "hosts", "resolv.conf", "localtime"];

/// I percorsi assoluti partono dalla radice del processo.
pub fn walk(start: &Arc<Node>, path: &str, follow: bool) -> Result<Walk, i32> {
    let ns = crate::process::mount_ns();
    walk_d(start, path, follow, 0, crate::process::own_root().as_ref(), ns, if ns != 0 { crate::monta::partenza(start, path) } else { 0 })
}

/// Il percorso come lo vede il processo in esecuzione.
pub fn seen(path: &str) -> String {
    let Some(r) = crate::process::own_root().map(|r| r.path()) else { return path.into() };
    match path.strip_prefix(&r) {
        Some("") => "/".into(),
        // Le app Android trovano la memoria comune dove la vedono sui telefoni.
        Some(p) if crate::process::proc().droid && p.starts_with("/data/media/") => p.replacen("/data/media", "/storage/emulated", 1),
        Some(p) if p.starts_with('/') => p.into(),
        _ => match path.strip_prefix(crate::android::SHARE) {
            Some(p) if crate::process::proc().droid && (p.is_empty() || p.starts_with('/')) => format!("/storage/emulated/0/{}{p}", crate::android::COMMON),
            _ => path.into(),
        },
    }
}

fn walk_d(start: &Arc<Node>, path: &str, follow: bool, depth: u32, own: Option<&Arc<Node>>, ns: u32, mut m: u32) -> Result<Walk, i32> {
    if depth > 40 {
        return Err(ELOOP);
    }
    if path.is_empty() {
        return Err(ENOENT);
    }
    let mut cur = if path.starts_with('/') { own.cloned().unwrap_or_else(root) } else { start.clone() };
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let slash = path.ends_with('/');
    if parts.is_empty() {
        return Ok(Walk { parent: cur.clone(), name: String::from("."), node: Some(cur), slash, m });
    }
    for (k, part) in parts.iter().enumerate() {
        let last = k + 1 == parts.len();
        if !cur.is_dir() {
            return Err(ENOTDIR);
        }
        // In uno spazio dei montaggi: da una cartella montata ".." porta sopra il punto in cui e' montata.
        let su = if ns != 0 && *part == ".." && !crate::monta::e_radice(&cur, m) { crate::monta::sotto(ns, &cur, m) } else { None };
        let mut next = match own {
            _ if su.is_some() => su.and_then(|(s, d)| {
                m = d;
                s.lookup("..")
            }),
            Some(o) if Arc::ptr_eq(&cur, o) && shared(part) => root().lookup(part),
            Some(_) if (*part == crate::android::COMMON || *part == crate::android::COMMON_OLD) && crate::android::shares(&cur) => crate::android::common(),
            Some(_) if *part == ".." && crate::android::common().is_some_and(|c| Arc::ptr_eq(&c, &cur)) => crate::android::shelf(),
            Some(o) if SHARED_ETC.contains(part) && !crate::process::proc().sp.stretta && o.lookup("etc").is_some_and(|e| Arc::ptr_eq(&e, &cur)) => root().lookup("etc").and_then(|e| e.lookup(part)),
            // Non si sale sopra la propria radice, nemmeno passando da una cartella in comune.
            Some(o) if *part == ".." && (Arc::ptr_eq(&cur, o) || cur.lookup("..").is_some_and(|n| Arc::ptr_eq(&n, &root()))) => Some(o.clone()),
            _ => cur.lookup(part),
        };
        if ns != 0 {
            if let Some((x, id)) = next.as_ref().and_then(|n| crate::monta::sopra(ns, n, m)) {
                (next, m) = (Some(x), id);
            }
        }
        if let Some(n) = &next {
            if !last || follow || slash {
                match &n.i.g().kind {
                    Kind::Link(t) => {
                        let w = walk_d(&cur, t, true, depth + 1, own, ns, if t.starts_with('/') && ns != 0 { crate::monta::partenza(&cur, t) } else { m })?;
                        if last {
                            return Ok(Walk { slash, ..w });
                        }
                        (next, m) = (w.node, w.m);
                    }
                    Kind::Magic(t, _) => next = Some(t.clone()),
                    _ => {}
                }
            }
        }
        if last {
            return Ok(Walk { parent: cur, name: part.to_string(), node: next, slash, m });
        }
        cur = next.ok_or(ENOENT)?;
    }
    Err(ENOENT)
}

pub fn lookup(path: &str) -> Option<Arc<Node>> {
    if !ready() {
        return None;
    }
    walk_d(&root(), path, true, 0, None, 0, 0).ok()?.node
}

pub fn link_node(to: &str) -> Arc<Node> {
    Node::new(Kind::Link(to.to_string()), S_IFLNK | 0o777)
}

/// Crea le cartelle mancanti e restituisce l'ultima.
pub fn mkdirs(path: &str, mode: u32, uid: u32) -> Arc<Node> {
    mkdirs_at(root(), path, mode, uid)
}
pub fn mkdirs_at(mut cur: Arc<Node>, path: &str, mode: u32, uid: u32) -> Arc<Node> {
    for p in path.split('/').filter(|p| !p.is_empty()) {
        cur = match walk_d(&cur, p, true, 0, None, 0, 0).ok().and_then(|w| w.node) {
            Some(n) => n,
            None => {
                let d = Node::dir(mode);
                (d.i.g().uid, d.i.g().gid) = (uid, uid);
                cur.attach(p, d.clone());
                d
            }
        };
    }
    cur
}

pub fn put_file(path: &str, data: &[u8], mode: u32) {
    put_file_at(root(), path, data, mode)
}
pub fn put_file_at(base: Arc<Node>, path: &str, data: &[u8], mode: u32) {
    let (d, n) = path.rsplit_once('/').unwrap_or(("", path));
    let dir = mkdirs_at(base, d, 0o755, 0);
    let f = Node::file(mode);
    dir.attach(n, f.clone());
    let _ = f.write_at(0, data);
}

// ---------------- montaggio ----------------

/// Prepara l'albero: immagine delle applicazioni, dispositivi, /proc, dischi del sistema.
pub fn init(img: Option<&'static Image>) {
    let root = match img {
        Some(i) => i.build_tree(),
        None => Node::dir(0o755),
    };
    *ROOT.g() = Some(root.clone());
    let volatile = |p: &str, mode: u32, uid: u32| {
        let d = mkdirs(p, mode, uid);
        let i = d.i.g();
        i.volatile = true;
        i.mode = S_IFDIR | mode;
        (i.uid, i.gid) = (uid, uid);
        d
    };
    volatile("/tmp", 0o1777, 0);
    volatile("/tmp/.X11-unix", 0o1777, 0);
    volatile("/tmp/.ICE-unix", 0o1777, 0);
    volatile("/run", 0o755, 0);
    volatile("/var/tmp", 0o1777, 0);
    let dev = volatile("/dev", 0o755, 0);
    for (n, k) in [("null", Dev::Null), ("zero", Dev::Zero), ("full", Dev::Full), ("random", Dev::Random), ("urandom", Dev::Random), ("tty", Dev::Tty), ("ptmx", Dev::Ptmx), ("ponte", Dev::Ponte), ("finestra", Dev::Finestra), ("avviso", Dev::Avviso), ("progresso", Dev::Progresso), ("osu-stampa", Dev::Stampa), ("appunti", Dev::Appunti), ("domanda", Dev::Domanda), ("programma", Dev::Programma), ("audio-osu", Dev::Audio), ("binder", Dev::Binder(0)), ("hwbinder", Dev::Binder(1)), ("vndbinder", Dev::Binder(2)), ("kmsg", Dev::Kmsg), ("osu-scheda", Dev::Scheda), ("osu-rete", Dev::Rete), ("osu-usb", Dev::Radio), ("osu-energia", Dev::Energia)] {
        dev.attach(n, Node::new(Kind::Dev(k), S_IFCHR | 0o666));
    }
    for (d, n, k) in [("/dev/graphics", "fb0", Dev::Fb), ("/dev/dma_heap", "system", Dev::Memoria), ("/dev/dma_heap", "system-uncached", Dev::Memoria), ("/dev/input", "event0", Dev::Input(0)), ("/dev/input", "event1", Dev::Input(1))] {
        volatile(d, 0o755, 0).attach(n, Node::new(Kind::Dev(k), S_IFCHR | 0o666));
    }
    volatile("/dev/shm", 0o1777, 0);
    volatile("/dev/pts", 0o755, 0);
    for (n, t) in [("fd", "/proc/self/fd"), ("stdin", "/proc/self/fd/0"), ("stdout", "/proc/self/fd/1"), ("stderr", "/proc/self/fd/2")] {
        dev.attach(n, Node::new(Kind::Link(t.to_string()), S_IFLNK | 0o777));
    }
    let proc = Node::new(Kind::ProcDir(String::new()), S_IFDIR | 0o555);
    proc.i.g().volatile = true;
    root.attach("proc", proc);
    let sys = volatile("/sys", 0o555, 0);
    // Le cartelle che ogni Linux ha: c'e' chi le collega in blocco dentro i suoi recinti.
    for d in ["block", "bus", "class", "dev", "devices", "firmware", "fs", "kernel", "module", "power"] {
        mkdirs(&format!("/sys/{d}"), 0o755, 0);
    }
    let _ = sys;
    let cpus = crate::gdt::NCPU.load(Ordering::Relaxed);
    let range = if cpus > 1 { format!("0-{}\n", cpus - 1) } else { String::from("0\n") };
    for n in ["online", "possible", "present"] {
        put_file(&format!("/sys/devices/system/cpu/{n}"), range.as_bytes(), 0o444);
    }
    for c in 0..cpus {
        mkdirs(&format!("/sys/devices/system/cpu/cpu{c}"), 0o755, 0);
    }
    for m in ["dati", "sistema", "cd", "avvio", "rete", "esterni", "condivise"] {
        let d = Node::dir(0o755);
        let i = d.i.g();
        i.host = true;
        root.attach(m, d);
    }
    crate::store::load();
    TREE_DIRTY.store(false, Ordering::Release);
}

/// Prepara la sessione di un utente: cartella personale, dischi, elenco degli utenti.
pub fn enter(uid: u32, home: &str, accounts: &str) {
    if !ready() {
        return;
    }
    let own = |n: &Arc<Node>| (n.i.g().uid, n.i.g().gid) = (uid, uid);
    for m in ["dati", "sistema", "cd", "avvio", "rete", "esterni", "condivise"] {
        if let Some(d) = lookup(&format!("/{m}")) {
            own(&d);
            d.i.g().listed = 0;
            if let Some(l) = d.entries() {
                l.clear();
            }
        }
    }
    let h = mkdirs(home, 0o700, uid);
    own(&h);
    if h.lookup(".profile").is_none() {
        if let Some(s) = lookup("/etc/skel") {
            copy_tree(&s, &h, uid);
        }
    }
    for (l, t) in [("Documenti", "/dati/Documenti"), ("Immagini", "/dati/Immagini"), ("Musica", "/dati/Musica"), ("Scaricati", "/dati/Scaricati")] {
        if h.lookup(l).is_none() {
            h.attach(l, Node::new(Kind::Link(t.to_string()), S_IFLNK | 0o777));
        }
    }
    // Cache personale: resta in memoria e non passa da un utente all'altro.
    let c = Node::dir(0o700);
    own(&c);
    h.attach(".cache", c.clone());
    c.i.g().volatile = true;
    let r = Node::dir(0o700);
    own(&r);
    mkdirs("/run/user", 0o755, 0).attach("1000", r);
    // /etc/passwd e /etc/group seguono l'elenco degli utenti del pannello.
    for (f, group) in [("passwd", false), ("group", true)] {
        let Some(etc) = lookup("/etc") else { return };
        let old = match etc.lookup(f).map(|n| n.bytes()) {
            Some(Ok(b)) => b,
            None => Vec::new(),
            // Meglio un elenco vecchio che uno senza gli utenti di servizio.
            Some(Err(_)) => continue,
        };
        let id = |l: &str| l.split(':').nth(2).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
        let mut text: String = String::from_utf8_lossy(&old).lines().filter(|l| !(1000..60_000).contains(&id(l))).map(|l| format!("{l}\n")).collect();
        for l in accounts.lines() {
            let p: Vec<&str> = l.split(':').collect();
            text += &if group { format!("{}:x:{}:\n", p[0], p[2]) } else { format!("{l}\n") };
        }
        // Si riscrivono solo se cambiano, e restano sul disco: ci sono anche gli utenti di servizio dei programmi.
        if old != text.as_bytes() {
            match etc.lookup(f) {
                Some(n) => {
                    n.truncate(0);
                    let _ = n.write_at(0, text.as_bytes());
                }
                None => put_file(&format!("/etc/{f}"), text.as_bytes(), 0o644),
            }
        }
    }
}

/// L'utente e' uscito: il contenuto dei suoi file sparisce dalla memoria e si riapre dal disco.
pub fn forget_under(path: &str) {
    fn go(n: &Arc<Node>) {
        let i = n.i.g();
        match &i.kind {
            Kind::Dir(m) => m.values().for_each(go),
            Kind::File if i.store_id != 0 && !i.dirty && !i.host => {
                for (_, f) in core::mem::take(&mut i.pages) {
                    memory::decref(f);
                }
                (i.back, i.back_len, i.modified, i.mmap_w) = (Back::None, i.size, false, false);
            }
            _ => {}
        }
    }
    // Si chiama anche dal nucleo, senza un processo: niente lookup, che guarda i permessi di chi chiede.
    if ready() && let Some(n) = path.split('/').filter(|s| !s.is_empty()).try_fold(root(), |n, s| n.lookup(s)) {
        go(&n);
    }
}

fn copy_tree(from: &Arc<Node>, to: &Arc<Node>, uid: u32) {
    for (name, ..) in from.names() {
        let Some(n) = from.lookup(&name) else { continue };
        let mode = n.i.g().mode & 0o777;
        if n.is_dir() {
            let d = Node::dir(mode);
            if to.create(&name, d.clone(), uid, uid).is_ok() {
                copy_tree(&n, &d, uid);
            }
        } else if let Ok(b) = n.bytes() {
            let f = Node::file(mode);
            if to.create(&name, f.clone(), uid, uid).is_ok() {
                let _ = f.write_at(0, &b);
            }
        }
    }
}

/// Controllo dei permessi in stile Unix (il proprietario "sistema" puo' tutto).
pub fn may(n: &Node, uid: u32, want: u32) -> bool {
    if uid == 0 {
        return true;
    }
    let i = n.i.g();
    let m = i.mode;
    let group = |g: u32| match crate::process::current().proc.as_ref().map(|p| p.p.g()) {
        Some(p) if p.droid => p.gid == g || p.groups.contains(&g),
        _ => g == uid,
    };
    let bits = if i.uid == uid { m >> 6 } else if group(i.gid) { m >> 3 } else { m };
    bits & want == want || n.in_media()
}

/// Una modifica chiesta da un programma Linux: i nodi sono gia' aggiornati, gli elenchi non vanno riletti.
fn on_disk<R>(f: impl FnOnce(&mut vfs::Vfs) -> R) -> R {
    let t = vfs::TOUCHED.load(Ordering::Relaxed);
    let r = vfs::with(f);
    vfs::TOUCHED.store(t, Ordering::Relaxed);
    r
}

impl NodeIn {
    pub fn set_back(&mut self, dev: Arc<dyn BlockDev>, len: u64) {
        self.back = Back::Ext(dev);
        self.back_len = len;
        self.size = len;
    }
    fn change(&mut self, off: u64) {
        self.modified = true;
        self.low = self.low.min(off);
    }
    /// Come `set_back`, ma il file e' cambiato mentre si salvava: su disco vale quello che c'era
    /// gia' e quello che sta prima di `low`. Il resto e' in memoria e ci rimane.
    pub fn rebase(&mut self, dev: Arc<dyn BlockDev>, len: u64) {
        let same = self.low.min(len) & !4095;
        self.back = Back::Ext(dev);
        self.back_len = self.back_len.min(len).max(same);
        if self.mmap_w {
            return;
        }
        let old: Vec<u64> = self.pages.range(..same >> 12).filter(|p| memory::refcount(*p.1) == 1).map(|p| *p.0).collect();
        for k in old {
            memory::decref(self.pages.remove(&k).unwrap());
        }
    }
    /// File ripreso dal salvataggio: il contenuto si apre alla prima lettura.
    pub fn set_saved(&mut self, id: u32, len: u64) {
        self.store_id = id;
        self.back_len = len;
        self.size = len;
    }
    pub fn new_store_id() -> u32 {
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    }
    pub fn bump_store(id: u32) {
        NEXT_STORE.fetch_max(id + 1, Ordering::Relaxed);
    }
}
