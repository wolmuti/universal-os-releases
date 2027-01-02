//! Salvataggio di cio' che i programmi creano o cambiano (/home, /etc, programmi Windows...).
//!
//! Le applicazioni vivono in un'immagine di sola lettura; le differenze stanno in memoria e, sul
//! sistema installato, vengono copiate nella partizione di sistema:
//!   /sistema/linux/f/XX/N     contenuto del file numero N
//!   /sistema/linux/albero-0|1 elenco (nomi, permessi, cancellazioni), scritto a turno: se la
//!                             corrente salta resta valido quello precedente.

use crate::block::BlockDev;
use crate::cassaforte::Want;
use crate::fs::{self, Kind, Node};
use crate::smp::Bkl;
use crate::ufs::ROOT_CRED;
use crate::vfs;
use crate::xts::{Clear, Xts};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

const MAGIC: &[u8; 8] = b"OSUALB01";
const MAGIC_INDEX: &[u8; 8] = b"OSUIND01";
const INDEX: &str = "/linux/indice";
/// Su quale base poggiano le modifiche salvate (manca nei dischi della 0.7).
const BASE: &str = "/linux/base";
const EVERY: u64 = 15_000;

/// Oltre questa misura un file si salva un pezzo per volta, senza copiarlo tutto in memoria.
const LONG: u64 = 16 << 20;
const PIECE: u64 = 4 << 20;

/// I file con questo bit nel numero sono cifrati (cassaforte.rs). A ogni salvataggio prendono un numero
/// nuovo: cosi' un settore non si cifra mai due volte con lo stesso numero.
const HIDDEN: u32 = 1 << 31;

/// Il primo settore di un file cifrato, per il calcolo.
fn first(id: u32) -> u64 {
    ((id & !HIDDEN) as u64) << 32
}

fn new_id(hide: bool) -> u32 {
    let id = fs::NodeIn::new_store_id();
    if !hide {
        return id;
    }
    ST.g().marks.insert(id | HIDDEN, crate::cassaforte::home_mark());
    id | HIDDEN
}

/// Un file cifrato di un altro utente: con la chiave aperta adesso si leggerebbe, e si riscriverebbe, roba senza senso.
fn foreign(id: u32) -> bool {
    let k = crate::cassaforte::home_mark();
    id & HIDDEN != 0 && (k == 0 || ST.g().marks.get(&id) != Some(&k))
}

/// Va salvato di nuovo solo perche' deve diventare cifrato, o smettere di esserlo?
fn turned(id: u32, p: &str) -> bool {
    match crate::cassaforte::want(p) {
        Want::Leave => false,
        _ if foreign(id) => false,
        w => id != 0 && (w == Want::Hidden) != (id & HIDDEN != 0),
    }
}

/// File lungo a meta' del salvataggio.
struct Long {
    /// Con che chiave, se va cifrato.
    key: Option<Arc<Xts>>,
    node: Arc<Node>,
    id: u32,
    size: u64,
    at: u64,
    hash: u64,
    /// Primo giro: si controlla solo se il contenuto e' cambiato davvero.
    check: bool,
}

struct State {
    long: Option<Long>,
    seq: u64,
    todo: Vec<Arc<Node>>,
    /// Si sta salvando: finiti i file va scritto l'elenco.
    busy: bool,
    tree: bool,
    last: u64,
    ids: BTreeSet<u32>,
    /// Il segno della chiave di ogni file cifrato: sta nel suo nome.
    marks: BTreeMap<u32, u32>,
    /// Copie in chiaro di file che ora sono cifrati: prima di toglierle si coprono di zeri.
    wipe: BTreeSet<u32>,
    /// Impronta dell'ultimo contenuto salvato, per i file che i programmi tengono in memoria.
    sums: BTreeMap<u32, u64>,
    error: bool,
    /// Misura su disco di ogni file salvato, per l'indice dello spegnimento.
    sizes: BTreeMap<u32, u64>,
    /// Una misura non si e' potuta annotare: l'indice si rifa' dalle cartelle.
    unsure: bool,
}

static ST: Bkl<State> = Bkl::new(State { long: None, seq: 0, todo: Vec::new(), busy: false, tree: false, last: 0, ids: BTreeSet::new(), marks: BTreeMap::new(), wipe: BTreeSet::new(), sums: BTreeMap::new(), error: false, sizes: BTreeMap::new(), unsure: false });

fn sum(d: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ d.len() as u64;
    let mut it = d.chunks_exact(8);
    for c in &mut it {
        h = (h ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0x0000_0100_0000_01B3).rotate_left(23);
    }
    for b in it.remainder() {
        h = (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn sys_write(p: &str, d: &[u8]) -> Result<(), &'static str> {
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(p, ROOT_CRED, d))
}
fn sys_read(p: &str) -> Option<Vec<u8>> {
    vfs::with(|v| v.system.as_ref()?.read(p, ROOT_CRED).ok())
}
pub fn file_path(id: u32) -> String {
    match ST.g().marks.get(&id) {
        Some(m) => format!("/linux/f/{:02x}/{}.{:08x}", id & 0xFF, id, m),
        None => format!("/linux/f/{:02x}/{}", id & 0xFF, id),
    }
}

fn installed() -> bool {
    vfs::with(|v| v.installed)
}

// ---------------- elenco ----------------

struct Out(Vec<u8>);
impl Out {
    fn s(&mut self, s: &str) {
        self.0.extend((s.len() as u16).to_le_bytes());
        self.0.extend(s.as_bytes());
    }
    fn n(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }
}
struct In<'a>(&'a [u8]);
impl In<'_> {
    fn n(&mut self) -> Option<u64> {
        let (a, b) = self.0.split_at_checked(8)?;
        self.0 = b;
        Some(u64::from_le_bytes(a.try_into().unwrap()))
    }
    fn s(&mut self) -> Option<String> {
        let (a, b) = self.0.split_at_checked(2)?;
        let (s, r) = b.split_at_checked(u16::from_le_bytes([a[0], a[1]]) as usize)?;
        self.0 = r;
        Some(String::from_utf8_lossy(s).into_owned())
    }
    fn b(&mut self) -> Option<u8> {
        let (a, b) = self.0.split_first()?;
        self.0 = b;
        Some(*a)
    }
}

fn walk(n: &Arc<Node>, path: &str, f: &mut dyn FnMut(&Arc<Node>, &str)) {
    let i = n.i.g();
    if i.volatile || i.host {
        return;
    }
    f(n, path);
    if let Kind::Dir(m) = &i.kind {
        for (name, c) in m {
            walk(c, &format!("{}/{}", path, name), f);
        }
    }
}

fn dump(ids: &mut BTreeSet<u32>) -> Vec<u8> {
    let mut o = Out(MAGIC.to_vec());
    o.n(ST.g().seq + 1);
    walk(&fs::root(), "", &mut |n, p| {
        let i = n.i.g();
        for r in &i.removed {
            o.0.push(b'R');
            o.s(&format!("{p}/{r}"));
        }
        if !i.upper {
            return;
        }
        let link = match &i.kind {
            Kind::Dir(_) => {
                o.0.push(b'D');
                None
            }
            Kind::File if i.store_id != 0 => {
                o.0.push(b'F');
                ids.insert(i.store_id);
                None
            }
            Kind::Link(t) => {
                o.0.push(b'L');
                Some(t.clone())
            }
            _ => return,
        };
        o.s(p);
        o.n(i.mode as u64 | (i.uid as u64) << 32);
        o.n(i.gid as u64 | (i.store_id as u64) << 32);
        o.n(i.mtime);
        if let Some(t) = link {
            o.s(&t);
        }
    });
    let s = sum(&o.0);
    o.n(s);
    o.0
}

/// Numero, misura e segno di ogni file salvato, letti dalle cartelle (lento con molte migliaia di file).
fn listing() -> (BTreeMap<u32, u64>, BTreeMap<u32, u32>) {
    let (mut sizes, mut marks) = (BTreeMap::new(), BTreeMap::new());
    vfs::with(|v| {
        if let Some(s) = v.system.as_ref() {
            for (d, _) in s.list("/linux/f", ROOT_CRED).unwrap_or_default() {
                for (e, n) in s.list(&format!("/linux/f/{}", d.name), ROOT_CRED).unwrap_or_default() {
                    let (id, mark) = e.name.split_once('.').unwrap_or((&e.name, ""));
                    if let Ok(id) = id.parse() {
                        sizes.insert(id, n.size);
                        if let Ok(m) = u32::from_str_radix(mark, 16) {
                            marks.insert(id, m);
                        }
                    }
                }
            }
        }
    });
    (sizes, marks)
}

/// L'indice scritto allo spegnimento (`seal`): vale una volta sola e solo per l'elenco con lo stesso numero.
/// Si toglie prima di usarlo: se poi la corrente salta, al prossimo avvio si rileggono le cartelle.
fn index(seq: u64) -> Option<(BTreeMap<u32, u64>, BTreeMap<u32, u32>)> {
    let d = sys_read(INDEX)?;
    vfs::with(|v| v.system.as_mut().map(|s| s.remove(INDEX, ROOT_CRED)))?.ok()?;
    if d.len() < 24 || &d[..8] != MAGIC_INDEX || sum(&d[..d.len() - 8]).to_le_bytes() != d[d.len() - 8..] || u64::from_le_bytes(d[8..16].try_into().ok()?) != seq {
        return None;
    }
    let (mut sizes, mut marks) = (BTreeMap::new(), BTreeMap::new());
    for c in d[16..d.len() - 8].chunks_exact(16) {
        let id = u32::from_le_bytes(c[..4].try_into().ok()?);
        let mark = u32::from_le_bytes(c[4..8].try_into().ok()?);
        sizes.insert(id, u64::from_le_bytes(c[8..].try_into().ok()?));
        if mark != 0 {
            marks.insert(id, mark);
        }
    }
    Some((sizes, marks))
}

/// Allo spegnimento o al riavvio, dopo `flush`: lascia l'indice per un avvio piu' rapido.
pub fn seal() {
    if !installed() {
        return;
    }
    crate::smp::with_bkl(|| {
        let st = ST.g();
        if st.busy || st.error || !fs::ready() {
            return;
        }
        // Se in questa seduta qualche misura non si e' potuta annotare, si rileggono le cartelle.
        let sizes = if st.unsure || !st.sizes.keys().eq(st.ids.iter()) { listing().0 } else { st.sizes.clone() };
        if !sizes.keys().eq(st.ids.iter()) {
            return;
        }
        let mut d = MAGIC_INDEX.to_vec();
        d.extend_from_slice(&st.seq.to_le_bytes());
        for (id, size) in &sizes {
            d.extend_from_slice(&id.to_le_bytes());
            d.extend_from_slice(&st.marks.get(id).copied().unwrap_or(0).to_le_bytes());
            d.extend_from_slice(&size.to_le_bytes());
        }
        let s = sum(&d);
        d.extend_from_slice(&s.to_le_bytes());
        let _ = sys_write(INDEX, &d);
    });
}

pub fn load() {
    if !installed() {
        return;
    }
    let mut best: Option<(u64, Vec<u8>)> = None;
    for k in 0..2 {
        if let Some(d) = sys_read(&format!("/linux/albero-{k}")) {
            if d.len() < 24 || &d[..8] != MAGIC || sum(&d[..d.len() - 8]).to_le_bytes() != d[d.len() - 8..] {
                continue;
            }
            let seq = u64::from_le_bytes(d[8..16].try_into().unwrap());
            if best.as_ref().map(|b| seq > b.0).unwrap_or(true) {
                best = Some((seq, d));
            }
        }
    }
    let st = ST.g();
    // Dimensioni dei file salvati: dall'indice lasciato dall'ultimo spegnimento pulito, altrimenti leggendo le cartelle.
    let seq_now = best.as_ref().map(|b| b.0).unwrap_or(0);
    let sizes = match index(seq_now) {
        Some((sizes, marks)) => {
            st.marks = marks;
            sizes
        }
        None => {
            let (sizes, marks) = listing();
            st.marks = marks;
            sizes
        }
    };
    st.sizes = sizes.clone();
    st.ids = sizes.keys().copied().collect();
    if let Some(m) = st.ids.iter().map(|i| i & !HIDDEN).max() {
        fs::NodeIn::bump_store(m);
    }
    // Fino alla 0.7 i programmi stavano in una raccolta di Wolmuti OS: di quella restano solo i
    // file degli utenti, perche' il resto cambiava pezzi che ora non ci sono piu'.
    let old = sys_read(BASE).is_none();
    if old {
        let _ = vfs::with(|v| v.system.as_mut().map(|s| s.mkdir("/linux", ROOT_CRED, 0o700)));
        let _ = sys_write(BASE, b"store\n");
    }
    let Some((seq, d)) = best else { return };
    st.seq = seq;
    let mut r = In(&d[16..d.len() - 8]);
    let mut links: BTreeMap<u32, Arc<Node>> = BTreeMap::new();
    let mut count = 0;
    // I file arrivano cartella per cartella: la cartella dell'ultimo si tiene a portata di mano.
    let mut near: Option<(String, Arc<Node>)> = None;
    let mut folder = |dir: &str, near: &mut Option<(String, Arc<Node>)>| -> Arc<Node> {
        if let Some((d, n)) = near.as_ref() {
            if d == dir {
                return n.clone();
            }
        }
        let n = fs::mkdirs(dir, 0o755, 0);
        *near = Some((dir.to_string(), n.clone()));
        n
    };
    while let Some(k) = r.b() {
        let Some(p) = r.s() else { break };
        let keep = !old || p == "/home" || p.starts_with("/home/");
        let (dir, name) = p.rsplit_once('/').unwrap_or(("", &p));
        if k == b'R' && !keep {
            continue;
        }
        if k != b'F' && k != b'L' {
            near = None;
        }
        if k == b'R' {
            if let Some(parent) = fs::lookup(if dir.is_empty() { "/" } else { dir }) {
                if let Some(m) = parent.entries() {
                    if m.remove(name).is_some() {
                        parent.i.g().removed.push(name.to_string());
                    }
                }
            }
            continue;
        }
        let (Some(a), Some(b), Some(t)) = (r.n(), r.n(), r.n()) else { break };
        let id = (b >> 32) as u32;
        if !keep {
            if k == b'L' {
                r.s();
            }
            continue;
        }
        let node = match k {
            b'D' => {
                if p.is_empty() {
                    fs::root()
                } else {
                    fs::mkdirs(&p, 0o755, 0)
                }
            }
            b'F' => {
                let Some(size) = sizes.get(&id) else { continue };
                let parent = folder(dir, &mut near);
                let n = links.entry(id).or_insert_with(|| {
                    let n = Node::file(0o644);
                    n.i.g().set_saved(id, *size);
                    n.i.g().nlink = 0;
                    n
                });
                n.i.g().nlink += 1;
                parent.attach(name, n.clone());
                n.clone()
            }
            b'L' => {
                let Some(t) = r.s() else { break };
                let n = Node::new(Kind::Link(t), fs::S_IFLNK | 0o777);
                folder(dir, &mut near).attach(name, n.clone());
                n
            }
            _ => break,
        };
        let i = node.i.g();
        (i.mode, i.uid, i.gid, i.mtime, i.ctime, i.upper) = (a as u32, (a >> 32) as u32, b as u32, t, t, true);
        count += 1;
    }
    crate::serial_log(format_args!("[salvataggio] ripresi {count} file e cartelle cambiati dai programmi"));
}

// ---------------- scrittura ----------------

fn collect() {
    let st = ST.g();
    st.todo.clear();
    walk(&fs::root(), "", &mut |n, p| {
        let i = n.i.g();
        if matches!(i.kind, Kind::File) && i.upper && (i.dirty || i.mmap_w || i.store_id == 0 || turned(i.store_id, p)) {
            st.todo.push(n.clone());
        }
    });
    st.tree = fs::TREE_DIRTY.swap(false, Ordering::AcqRel);
    st.busy = true;
}

fn save(n: &Arc<Node>) -> Result<(), &'static str> {
    let st = ST.g();
    let i = n.i.g();
    if i.nlink == 0 {
        return Ok(());
    }
    // Senza la sua chiave il contenuto non si legge: resta com'e' finche' non torna l'utente.
    if foreign(i.store_id) {
        return Ok(());
    }
    let path = n.path();
    let hide = match crate::cassaforte::want(&path) {
        Want::Leave => i.store_id & HIDDEN != 0,
        w => w == Want::Hidden,
    };
    let key = if hide { crate::cassaforte::home_key() } else { None };
    if hide && key.is_none() {
        return Ok(());
    }
    let old = i.store_id;
    let fresh = old == 0 || turned(old, &path);
    if fresh {
        st.tree = true;
    }
    if i.size > LONG {
        let check = !fresh && !i.dirty && st.sums.contains_key(&old);
        if !check {
            vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.hold(i.size))?;
        }
        (i.dirty, i.low) = (false, u64::MAX);
        let id = if check || !fresh && !hide { old } else { new_id(hide) };
        st.long = Some(Long { key, node: n.clone(), id, size: i.size, at: 0, hash: 0, check });
        return Ok(());
    }
    let mut data = n.bytes().map_err(|_| "memoria esaurita")?;
    i.dirty = false;
    let h = sum(&data);
    if !fresh && st.sums.get(&old) == Some(&h) {
        return Ok(());
    }
    let id = if fresh || hide { new_id(hide) } else { old };
    if let Some(k) = &key {
        Clear::hide(k, first(id), 0, &mut data);
    }
    let p = file_path(id);
    if let Err(e) = sys_write(&p, &data) {
        // La prima volta mancano le cartelle.
        folders(&p);
        if e == "spazio esaurito" || sys_write(&p, &data).is_err() {
            i.dirty = true;
            return Err(e);
        }
    }
    settled(n, id, h);
    Ok(())
}

fn folders(p: &str) {
    vfs::with(|v| {
        if let Some(s) = v.system.as_mut() {
            for d in ["/linux", "/linux/f", &p[..p.rfind('/').unwrap()]] {
                let _ = s.mkdir(d, ROOT_CRED, 0o700);
            }
        }
    });
}

/// Un pezzo del file lungo che si sta salvando.
fn piece(l: &mut Long) -> Result<bool, &'static str> {
    if l.at < l.size {
        let mut buf = Vec::new();
        let k = (l.size - l.at).min(PIECE) as usize;
        buf.try_reserve_exact(k.next_multiple_of(4096)).map_err(|_| "memoria esaurita")?;
        buf.resize(k.next_multiple_of(4096), 0);
        l.node.peek(l.at, &mut buf).map_err(|_| "errore di lettura")?;
        buf.truncate(k);
        l.hash = l.hash.rotate_left(7) ^ sum(&buf);
        if !l.check {
            if let Some(k) = &l.key {
                Clear::hide(k, first(l.id), l.at / 512, &mut buf);
            }
            vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write_held(l.at, &buf))?;
        }
        l.at += k as u64;
        return Ok(false);
    }
    let i = l.node.i.g();
    if l.check {
        if ST.g().sums.get(&l.id) == Some(&l.hash) {
            return Ok(true);
        }
        vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.hold(i.size))?;
        (l.check, l.at, l.hash, l.size) = (false, 0, 0, i.size);
        if l.key.is_some() {
            l.id = new_id(true);
        }
        (i.dirty, i.low) = (false, u64::MAX);
        return Ok(false);
    }
    if i.nlink == 0 {
        vfs::with(|v| v.system.as_mut().map(|s| s.release()));
        return Ok(true);
    }
    let p = file_path(l.id);
    folders(&p);
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.adopt(&p, ROOT_CRED, l.size))?;
    if i.dirty || i.size != l.size {
        // Cambiato nel frattempo: si risalva al prossimo giro.
        ST.g().ids.insert(l.id);
        ST.g().sums.remove(&l.id);
        renumber(i, l.id);
        i.dirty = true;
        if let Some((len, dev)) = place(l.id) {
            i.rebase(dev, len);
        }
        return Ok(true);
    }
    settled(&l.node, l.id, l.hash);
    Ok(true)
}

/// Dove sta il file salvato.
pub fn place(id: u32) -> Option<(u64, Arc<dyn BlockDev>)> {
    if foreign(id) {
        return None;
    }
    let (len, dev) = vfs::with(|v| {
        let s = v.system.as_ref()?;
        let (len, x) = s.extents(&file_path(id), ROOT_CRED).ok()?;
        Some((len, crate::block::Extents::new(s.device(), &x) as Arc<dyn BlockDev>))
    })?;
    if id & HIDDEN == 0 {
        return Some((len, dev));
    }
    Some((len, Arc::new(Clear { dev, key: crate::cassaforte::home_key()?, base: first(id), len })))
}

/// Il file da adesso e' quello con questo numero: il vecchio se ne va quando l'elenco e' sul disco.
fn renumber(i: &mut fs::NodeIn, id: u32) {
    let st = ST.g();
    let old = core::mem::replace(&mut i.store_id, id);
    if old != id {
        st.tree = true;
        st.sums.remove(&old);
        if id & HIDDEN != 0 && old & HIDDEN == 0 && old != 0 {
            st.wipe.insert(old);
        }
    }
}

/// Resta qualche file cifrato con la chiave aperta adesso?
pub fn any_hidden() -> bool {
    crate::smp::with_bkl(|| {
        let mut any = false;
        walk(&fs::root(), "", &mut |n, _| {
            let id = n.i.g().store_id;
            any |= id & HIDDEN != 0 && !foreign(id);
        });
        any
    })
}

fn settled(n: &Arc<Node>, id: u32, h: u64) {
    let (st, i) = (ST.g(), n.i.g());
    renumber(i, id);
    st.sums.insert(id, h);
    st.ids.insert(id);
    // Ora il contenuto sta su disco: le pagine in memoria si possono liberare.
    let where_ = place(id);
    match &where_ {
        Some((len, _)) => {
            st.sizes.insert(id, *len);
        }
        None => st.unsure = true,
    }
    if let Some((len, dev)) = where_ {
        i.set_back(dev, len);
        i.modified = i.mmap_w;
        n.enlist();
    }
}

fn finish() -> Result<(), &'static str> {
    let st = ST.g();
    st.busy = false;
    if !st.tree {
        return Ok(());
    }
    let mut live = BTreeSet::new();
    let d = dump(&mut live);
    let _ = vfs::with(|v| v.system.as_mut().map(|s| s.mkdir("/linux", ROOT_CRED, 0o700)));
    sys_write(&format!("/linux/albero-{}", (st.seq + 1) & 1), &d)?;
    st.seq += 1;
    st.tree = false;
    let gone: Vec<u32> = st.ids.difference(&live).copied().collect();
    for id in gone {
        if st.wipe.remove(&id) {
            cover(id);
        }
        let _ = vfs::with(|v| v.system.as_mut().map(|s| s.remove(&file_path(id), ROOT_CRED)));
        st.ids.remove(&id);
        st.sizes.remove(&id);
        st.sums.remove(&id);
        st.marks.remove(&id);
    }
    Ok(())
}

/// Copre di zeri un file in chiaro che non serve piu'.
fn cover(id: u32) {
    vfs::with(|v| {
        let Some(s) = v.system.as_ref() else { return };
        let Ok((_, x)) = s.extents(&file_path(id), ROOT_CRED) else { return };
        let (dev, zero) = (s.device(), alloc::vec![0u8; 256 * 1024]);
        for (a, n) in x {
            for o in (0..n).step_by(512) {
                let _ = dev.write(a + o, &zero[..(n - o).min(512) as usize * 512]);
            }
        }
    });
}

fn work() -> bool {
    let st = ST.g();
    let r = match st.long.take() {
        Some(mut l) => match piece(&mut l) {
            Ok(false) => {
                st.long = Some(l);
                Ok(())
            }
            Ok(true) => Ok(()),
            Err(e) => {
                l.node.i.g().dirty = true;
                Err(e)
            }
        },
        None => match st.todo.pop() {
            Some(n) => save(&n),
            None => finish(),
        },
    };
    if let Err(e) = r {
        vfs::with(|v| v.system.as_mut().map(|s| s.release()));
        st.todo.clear();
        st.busy = false;
        fs::TREE_DIRTY.store(true, Ordering::Release);
        if !st.error {
            crate::serial_log(format_args!("[salvataggio] {e}"));
            crate::gui::message(&crate::tf!("Non riesco a salvare i dati dei programmi: {e}", "I cannot save the programs' data: {e}"));
        }
        st.error = true;
        return false;
    }
    if !st.busy {
        st.error = false;
    }
    st.busy
}

/// Dal ciclo principale: un file alla volta, cosi' il desktop resta fluido.
pub fn tick() {
    let now = crate::interrupts::uptime_ms();
    crate::smp::with_bkl(|| {
        let st = ST.g();
        if st.busy {
            work();
            return;
        }
        let wait = if fs::TREE_DIRTY.load(Ordering::Relaxed) { EVERY } else { 4 * EVERY };
        if now < st.last + wait || !fs::ready() || !installed() {
            return;
        }
        st.last = now;
        collect();
    });
}

/// Un programma scrive e la memoria sta finendo: quello che ha scritto va sul disco adesso, cosi'
/// le sue pagine si possono liberare. La chiama chi scrive, che intanto aspetta.
pub fn relieve() {
    static LAST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let low = (crate::memory::total_pages() / 16).min(32_768);
    if crate::memory::free_pages() > low || !fs::ready() || !installed() {
        return;
    }
    // Di solito a riempirla e' la cache dei file, che si butta senza scrivere niente.
    fs::shrink_cache(low);
    if crate::memory::free_pages() > low {
        return;
    }
    let st = ST.g();
    if st.busy {
        work();
        return;
    }
    let now = crate::interrupts::uptime_ms();
    if now > LAST.load(Ordering::Relaxed) + 1000 {
        LAST.store(now, Ordering::Relaxed);
        collect();
    }
}

/// Salva tutto subito (spegnimento, riavvio).
pub fn flush() {
    if !installed() {
        return;
    }
    crate::smp::with_bkl(|| {
        if fs::ready() {
            // Prima si finisce quello che era cominciato.
            while ST.g().busy && work() {}
            collect();
            while work() {}
        }
    });
}
