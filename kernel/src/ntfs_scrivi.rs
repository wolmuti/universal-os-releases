//! Scrittura su NTFS. Niente registro delle operazioni ($LogFile): come fa ntfs-3g, prima di
//! scrivere il registro si svuota e il volume si segna "da controllare"; il segno si toglie quando
//! non c'e' piu' nulla in sospeso. Se il computer si spegne a meta', Windows controlla il disco.
//! Non si scrive se Windows ha lasciato il volume in sospeso (ibernazione, avvio rapido, errori).

use super::*;
use alloc::collections::BTreeMap;
use core::cmp::Ordering;

const FULL: &str = "disco pieno";
const EXISTS: &str = "esiste gia'";
const MISSING: &str = "file non trovato";
const FOLDER: &str = "e' una cartella";
const WINDOWS: &str = "file speciale di Windows: non si puo' cambiare";
const HIBERNATED: &str = "Windows e' in sospeso: spegnilo del tutto per scrivere qui";
const UNCLEAN: &str = "disco da controllare in Windows prima di scriverci";
const OLD: &str = "versione di NTFS troppo vecchia per scriverci";
const CROWDED: &str = "tabella dei file troppo frammentata: serve una deframmentazione da Windows";

const STD: u32 = 0x10;
const LIST: u32 = 0x20;
const NAME: u32 = 0x30;
const OBJECT: u32 = 0x40;
const SECURITY: u32 = 0x50;
const DATA: u32 = 0x80;
const ROOT_IX: u32 = 0x90;
const BLOCKS: u32 = 0xA0;
const BITS: u32 = 0xB0;
const REPARSE: u32 = 0xC0;

/// I primi registri servono a NTFS; fino al 64 si lasciano liberi, come fa Windows.
const OURS: u64 = 24;
const FIRST: u64 = 64;
const REF: u64 = 0xFFFF_FFFF_FFFF;
const IS_DIR: u32 = 0x1000_0000;

pub struct State {
    /// Perche' non si puo' scrivere, se non si puo'.
    pub why: Option<&'static str>,
    upcase: Arc<Vec<u16>>,
    bitmap: Arc<Vec<Run>>,
    /// Da dove cercare spazio e registri liberi.
    hint: u64,
    record: u64,
    /// Il volume e' segnato "da controllare" da noi; quando si e' scritto l'ultima volta.
    dirty: bool,
    last: u64,
    logged: bool,
    /// Blocchi liberi, contati alla prima scrittura.
    free: Option<u64>,
    acl: Option<(u32, bool, Vec<u8>)>,
}

impl State {
    pub fn new() -> State {
        State { why: Some(UNCLEAN), upcase: Arc::new(Vec::new()), bitmap: Arc::new(Vec::new()), hint: 0, record: FIRST, dirty: false, last: 0, logged: false, free: None, acl: None }
    }
}

fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
fn wide_bytes(b: &[u8]) -> Vec<u16> {
    b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}
/// L'ora nel conto di Windows.
fn now() -> u64 {
    (crate::time::real_s() + 11_644_473_600) * 10_000_000
}

/// Scrive in un punto qualsiasi, anche non allineato ai settori.
fn write_bytes(dev: &dyn BlockDev, at: u64, buf: &[u8]) -> R<()> {
    if at % 512 == 0 && buf.len() % 512 == 0 {
        return dev.write(at / 512, buf);
    }
    let (s, o) = (at / 512, (at % 512) as usize);
    let mut t = vec![0u8; (o + buf.len()).next_multiple_of(512)];
    dev.read(s, &mut t)?;
    t[o..o + buf.len()].copy_from_slice(buf);
    dev.write(s, &t)
}

enum Body {
    In(Vec<u8>),
    Out { runs: Vec<Run>, size: u64, valid: u64, alloc: u64, unit: u16, total: u64 },
}

/// Un attributo intero, anche se sul disco e' spezzato in piu' registri.
struct Raw {
    kind: u32,
    name: Vec<u16>,
    flags: u16,
    indexed: u8,
    body: Body,
}

impl Raw {
    fn new(kind: u32, name: &str, v: Vec<u8>) -> Raw {
        Raw { kind, name: wide(name), flags: 0, indexed: (kind == NAME) as u8, body: Body::In(v) }
    }
    fn value(&self) -> R<&Vec<u8>> {
        match &self.body {
            Body::In(v) => Ok(v),
            _ => Err(BAD),
        }
    }
    fn value_mut(&mut self) -> R<&mut Vec<u8>> {
        match &mut self.body {
            Body::In(v) => Ok(v),
            _ => Err(BAD),
        }
    }
    fn runs(&self) -> &[Run] {
        match &self.body {
            Body::Out { runs, .. } => runs,
            _ => &[],
        }
    }
    fn is(&self, kind: u32, name: &str) -> bool {
        self.kind == kind && self.name.iter().copied().eq(name.encode_utf16())
    }

    /// Come sta sul disco; di un attributo lungo, solo i tratti chiesti.
    fn bytes(&self, part: core::ops::Range<usize>) -> Vec<u8> {
        let nl = self.name.len() * 2;
        let (head, mut b) = match &self.body {
            Body::In(v) => {
                let at = (24 + nl).next_multiple_of(8);
                let mut b = vec![0u8; (at + v.len()).next_multiple_of(8)];
                put32(&mut b, 16, v.len() as u32);
                put16(&mut b, 20, at as u16);
                b[22] = self.indexed;
                b[at..at + v.len()].copy_from_slice(v);
                (24, b)
            }
            Body::Out { runs, size, valid, alloc, unit, total } => {
                let head = if self.flags & 0x80FF != 0 { 72 } else { 64 };
                let at = (head + nl).next_multiple_of(8);
                let r = &runs[part];
                let map = encode(r);
                let mut b = vec![0u8; (at + map.len()).next_multiple_of(8)];
                let low = r.first().map_or(0, |r| r.0);
                b[8] = 1;
                put64(&mut b, 16, low);
                put64(&mut b, 24, r.last().map_or(u64::MAX, |r| r.0 + r.2 - 1));
                put16(&mut b, 32, at as u16);
                put16(&mut b, 34, *unit);
                if low == 0 {
                    put64(&mut b, 40, *alloc);
                    put64(&mut b, 48, *size);
                    put64(&mut b, 56, *valid);
                    if head == 72 {
                        put64(&mut b, 64, *total);
                    }
                }
                b[at..at + map.len()].copy_from_slice(&map);
                (head, b)
            }
        };
        let len = b.len() as u32;
        put32(&mut b, 0, self.kind);
        put32(&mut b, 4, len);
        b[9] = self.name.len() as u8;
        put16(&mut b, 10, head as u16);
        put16(&mut b, 12, self.flags);
        for (i, c) in self.name.iter().enumerate() {
            put16(&mut b, head + i * 2, *c);
        }
        b
    }
    fn whole(&self) -> Vec<u8> {
        self.bytes(0..self.runs().len())
    }
}

/// I tratti nel formato compatto di NTFS.
fn encode(runs: &[Run]) -> Vec<u8> {
    let (mut out, mut last) = (Vec::new(), 0i64);
    for &(_, disk, n) in runs {
        // Quanti byte bastano, contando il segno.
        let small = |v: i64| (1..8).find(|k| v >= -(1i64 << (k * 8 - 1)) && v < 1i64 << (k * 8 - 1)).unwrap_or(8);
        let l = small(n as i64);
        match disk {
            Some(d) => {
                let step = d as i64 - last;
                last = d as i64;
                let m = small(step);
                out.push((m << 4 | l) as u8);
                out.extend(&n.to_le_bytes()[..l]);
                out.extend(&step.to_le_bytes()[..m]);
            }
            None => {
                out.push(l as u8);
                out.extend(&n.to_le_bytes()[..l]);
            }
        }
    }
    out.push(0);
    out
}

/// Aggiunge tratti in fondo, unendo quelli vicini.
fn append(runs: &mut Vec<Run>, more: &[(u64, u64)]) {
    for &(d, n) in more {
        let v = runs.last().map_or(0, |r| r.0 + r.2);
        match runs.last_mut() {
            Some(r) if r.1.is_some_and(|x| x + r.2 == d) => r.2 += n,
            _ => runs.push((v, Some(d), n)),
        }
    }
}
fn to_runs(l: &[(u64, u64)]) -> Vec<Run> {
    let mut r = Vec::new();
    append(&mut r, l);
    r
}
fn count(runs: &[Run]) -> u64 {
    runs.iter().map(|r| r.2).sum()
}

/// Un file (o cartella) con tutti i suoi attributi.
struct Node {
    n: u64,
    /// Intestazione del registro, fino al primo attributo.
    head: Vec<u8>,
    attrs: Vec<Raw>,
    /// Gli altri registri dello stesso file, e lo spazio del loro elenco.
    ext: Vec<u64>,
    list: Vec<Run>,
}

impl Node {
    fn at(&self, kind: u32, name: &str) -> Option<usize> {
        self.attrs.iter().position(|a| a.is(kind, name))
    }
    fn get(&self, kind: u32, name: &str) -> Option<&Raw> {
        self.at(kind, name).map(|i| &self.attrs[i])
    }
    fn is_dir(&self) -> bool {
        u16a(&self.head, 22) & 2 != 0
    }
    fn reference(&self) -> u64 {
        self.n | (u16a(&self.head, 16) as u64) << 48
    }
    fn std_flags(&self) -> u32 {
        self.get(STD, "").and_then(|a| a.value().ok()).map_or(0, |v| u32a(v, 32))
    }
    fn touch(&mut self, set: u32, clear: u32) -> R<()> {
        let i = self.at(STD, "").ok_or(BAD)?;
        let v = self.attrs[i].value_mut()?;
        if v.len() < 48 {
            return Err(BAD);
        }
        let t = now();
        put64(v, 8, t);
        put64(v, 16, t);
        let f = u32a(v, 32) & !clear | set;
        put32(v, 32, f);
        Ok(())
    }
    fn add_links(&mut self, by: i32) {
        let n = (u16a(&self.head, 18) as i32 + by).max(0) as u16;
        put16(&mut self.head, 18, n);
    }
    /// Spazio che resta nel registro principale.
    fn room(&self, record: usize) -> usize {
        (record - self.head.len() - 8).saturating_sub(self.attrs.iter().map(|a| a.whole().len()).sum())
    }
}

/// Una voce di un indice, senza il puntatore al ramo. La chiave parte dal byte 16.
#[derive(Clone)]
struct Ent {
    raw: Vec<u8>,
    sub: Option<u64>,
}

impl Ent {
    fn end(sub: Option<u64>) -> Ent {
        let mut raw = vec![0u8; 16];
        raw[12] = 2;
        Ent { raw, sub }
    }
    fn is_end(&self) -> bool {
        self.raw[12] & 2 != 0
    }
    fn key(&self) -> &[u8] {
        &self.raw[16..(16 + u16a(&self.raw, 10) as usize).min(self.raw.len())]
    }
    fn len(&self) -> usize {
        self.raw.len() + if self.sub.is_some() { 8 } else { 0 }
    }
}

fn size_of(l: &[Ent]) -> usize {
    l.iter().map(Ent::len).sum()
}

/// Le voci di un pezzo di indice, dalla sua intestazione.
fn parse_ents(b: &[u8]) -> R<Vec<Ent>> {
    let mut o = u32a(b, 0) as usize;
    let end = u32a(b, 4) as usize;
    if end > b.len() {
        return Err(BAD);
    }
    let mut out = Vec::new();
    while o + 16 <= end {
        let (len, flags) = (u16a(b, o + 8) as usize, b[o + 12]);
        let tail = if flags & 1 != 0 { 8 } else { 0 };
        if len % 8 != 0 || len < 16 + tail || o + len > end {
            return Err(BAD);
        }
        let e = Ent { raw: b[o..o + len - tail].to_vec(), sub: (tail > 0).then(|| u64a(b, o + len - 8)) };
        let last = e.is_end();
        out.push(e);
        if last {
            return Ok(out);
        }
        o += len;
    }
    Err(BAD)
}

fn put_ents(b: &mut [u8], first: usize, room: usize, l: &[Ent]) {
    let mut o = first;
    for e in l {
        b[o..o + e.raw.len()].copy_from_slice(&e.raw);
        put16(b, o + 8, e.len() as u16);
        b[o + 12] = e.raw[12] & !1 | e.sub.is_some() as u8;
        if let Some(s) = e.sub {
            put64(b, o + e.raw.len(), s);
        }
        o += e.len();
    }
    put32(b, 0, first as u32);
    put32(b, 4, o as u32);
    put32(b, 8, room as u32);
    b[12] = l.iter().any(|e| e.sub.is_some()) as u8;
}

/// Come si ordinano le chiavi di un indice.
#[derive(Clone)]
enum Order {
    /// Nomi di file; vero: maiuscole e minuscole contano a parita' del resto.
    Names(Arc<Vec<u16>>, bool),
    Words,
}

impl Order {
    fn cmp(&self, a: &[u8], b: &[u8]) -> Ordering {
        match self {
            Order::Names(up, exact) => {
                let name = |k: &[u8]| wide_bytes(k.get(66..).unwrap_or(&[]).get(..k.get(64).map_or(0, |n| *n as usize * 2)).unwrap_or(&[]));
                let (a, b) = (name(a), name(b));
                let big = |c: &u16| up.get(*c as usize).copied().unwrap_or(*c);
                let o = a.iter().map(big).cmp(b.iter().map(big));
                if *exact { o.then_with(|| a.cmp(&b)) } else { o }
            }
            Order::Words => {
                let w = |k: &[u8]| -> Vec<u32> { k.chunks_exact(4).map(|c| u32a(c, 0)).collect() };
                w(a).cmp(&w(b))
            }
        }
    }
}

/// Un indice da cambiare: le modifiche restano in memoria fino a `finish`.
struct Tree<'a> {
    fs: &'a Ntfs,
    f: Node,
    name: &'static str,
    order: Order,
    /// Byte per ogni passo dei puntatori, e passi per pezzo.
    step: u64,
    per: u64,
    pend: BTreeMap<u64, Vec<Ent>>,
    bits: Option<Vec<u8>>,
    got: Vec<(u64, u64)>,
    drop: Vec<Run>,
}

type Path = Vec<(Option<u64>, usize)>;

impl<'a> Tree<'a> {
    fn open(fs: &'a Ntfs, f: Node, name: &'static str, order: Order) -> R<Tree<'a>> {
        let r = f.get(ROOT_IX, name).ok_or("non e' una cartella")?.value()?;
        if u32a(r, 8) as usize != fs.index {
            return Err(BAD);
        }
        let step = if fs.cluster <= fs.index as u64 { fs.cluster } else { 512 };
        let bits = match f.get(BITS, name) {
            Some(b) => Some(fs.value_of(b)?),
            None => None,
        };
        Ok(Tree { fs, f, name, order, step, per: fs.index as u64 / step, pend: BTreeMap::new(), bits, got: Vec::new(), drop: Vec::new() })
    }

    fn node(&self, at: Option<u64>) -> R<Vec<Ent>> {
        let Some(v) = at else {
            return parse_ents(self.f.get(ROOT_IX, self.name).ok_or(BAD)?.value()?.get(16..).ok_or(BAD)?);
        };
        if let Some(l) = self.pend.get(&v) {
            return Ok(l.clone());
        }
        let mut b = vec![0u8; self.fs.index];
        self.fs.read_runs(self.f.get(BLOCKS, self.name).ok_or(BAD)?.runs(), v * self.step, &mut b)?;
        Ntfs::fix(&mut b, b"INDX")?;
        if u64a(&b, 16) != v {
            return Err(BAD);
        }
        parse_ents(&b[24..])
    }

    fn first(&self) -> usize {
        (40 + (self.fs.index / 512 + 1) * 2).next_multiple_of(8)
    }
    fn cap(&self) -> usize {
        self.fs.index - self.first()
    }
    fn root_fits(&self, l: &[Ent]) -> bool {
        let old = self.f.get(ROOT_IX, self.name).map_or(0, |a| a.whole().len());
        let room = if self.f.ext.is_empty() { (self.f.room(self.fs.record) + old).saturating_sub(32) } else { 300 };
        l.len() == 1 || 32 + size_of(l) <= room.min(1024)
    }
    fn set(&mut self, at: Option<u64>, l: Vec<Ent>) -> R<()> {
        match at {
            Some(v) => {
                self.pend.insert(v, l);
            }
            None => {
                let i = self.f.at(ROOT_IX, self.name).ok_or(BAD)?;
                let r = self.f.attrs[i].value_mut()?;
                let n = 16 + size_of(&l);
                r.resize(16 + n, 0);
                r[16..].fill(0);
                put_ents(&mut r[16..], 16, n, &l);
            }
        }
        Ok(())
    }

    /// La strada fino alla chiave, e se c'e'.
    fn path(&self, key: &[u8]) -> R<(Path, bool)> {
        let (mut out, mut at) = (Path::new(), None);
        for _ in 0..24 {
            let l = self.node(at)?;
            let mut hit = false;
            let i = l
                .iter()
                .position(|e| {
                    let o = if e.is_end() { Ordering::Less } else { self.order.cmp(key, e.key()) };
                    hit = o == Ordering::Equal;
                    o != Ordering::Greater
                })
                .ok_or(BAD)?;
            out.push((at, i));
            if hit {
                return Ok((out, true));
            }
            match l[i].sub {
                Some(v) => at = Some(v),
                None => return Ok((out, false)),
            }
        }
        Err(BAD)
    }

    fn lookup(&self, key: &[u8]) -> R<Option<Ent>> {
        let (p, hit) = self.path(key)?;
        let &(at, i) = p.last().ok_or(BAD)?;
        Ok(if hit { Some(self.node(at)?.swap_remove(i)) } else { None })
    }

    /// Un pezzo libero dell'indice; se non ce n'e', l'indice si allunga.
    fn fresh(&mut self) -> R<u64> {
        let have = self.f.get(BLOCKS, self.name).map_or(0, |a| match &a.body {
            Body::Out { size, .. } => size / self.fs.index as u64,
            _ => 0,
        });
        let bits = self.bits.get_or_insert_with(Vec::new);
        if let Some(i) = (0..have).find(|i| bits.get((i / 8) as usize).is_none_or(|b| b >> (i % 8) & 1 == 0)) {
            let need = (i as usize / 8 + 1).next_multiple_of(8);
            if bits.len() < need {
                bits.resize(need, 0);
            }
            bits[(i / 8) as usize] |= 1 << (i % 8);
            return Ok(i * self.per);
        }
        let old = self.f.get(BLOCKS, self.name).map_or(Vec::new(), |a| a.runs().to_vec());
        let c = self.fs.cluster;
        let more = ((have / 2).clamp(1, 16) * self.fs.index as u64).div_ceil(c);
        let near = old.last().and_then(|r| r.1.map(|d| d + r.2));
        let l = self.fs.alloc(more, near)?;
        self.got.extend(&l);
        let mut runs = old;
        append(&mut runs, &l);
        let size = count(&runs) * c / self.fs.index as u64 * self.fs.index as u64;
        for i in have..size / self.fs.index as u64 {
            self.pend.insert(i * self.per, vec![Ent::end(None)]);
        }
        let body = Body::Out { alloc: count(&runs) * c, runs, size, valid: size, unit: 0, total: 0 };
        match self.f.at(BLOCKS, self.name) {
            Some(i) => self.f.attrs[i].body = body,
            None => self.f.attrs.push(Raw { kind: BLOCKS, name: wide(self.name), flags: 0, indexed: 0, body }),
        }
        self.fresh()
    }

    fn insert(&mut self, raw: Vec<u8>) -> R<()> {
        let mut e = Ent { raw, sub: None };
        let (path, hit) = self.path(e.key())?;
        if hit {
            return Err(EXISTS);
        }
        for (at, i) in path.into_iter().rev() {
            let mut l = self.node(at)?;
            l.insert(i, e);
            if at.is_none() {
                if self.root_fits(&l) {
                    return self.set(None, l);
                }
                // La radice trabocca: scende in un pezzo suo.
                let v = self.fresh()?;
                self.set(Some(v), l)?;
                return self.set(None, vec![Ent::end(Some(v))]);
            }
            if size_of(&l) <= self.cap() {
                return self.set(at, l);
            }
            // Pieno: meta' a sinistra in un pezzo nuovo, la voce di mezzo sale.
            let half = size_of(&l) / 2;
            let mut sum = 0;
            let m = l.iter().position(|e| {
                sum += e.len();
                sum > half
            });
            let m = m.unwrap_or(1).clamp(1, l.len() - 2);
            let right = l.split_off(m + 1);
            let mid = l.pop().ok_or(BAD)?;
            l.push(Ent::end(mid.sub));
            let v = self.fresh()?;
            self.set(Some(v), l)?;
            self.set(at, right)?;
            e = Ent { raw: mid.raw, sub: Some(v) };
        }
        Err(BAD)
    }

    fn remove(&mut self, key: &[u8]) -> R<()> {
        let (path, hit) = self.path(key)?;
        let &(at, i) = path.last().ok_or(BAD)?;
        if !hit {
            return Err(MISSING);
        }
        let mut l = self.node(at)?;
        let Some(mut v) = l[i].sub else {
            l.remove(i);
            if at.is_some() && l.len() == 1 {
                return self.rebuild(key);
            }
            return self.set(at, l);
        };
        // Voce interna: al suo posto va la piu' grande del ramo a sinistra.
        let mut leaf = self.node(Some(v))?;
        for _ in 0..24 {
            let Some(s) = leaf.last().ok_or(BAD)?.sub else { break };
            v = s;
            leaf = self.node(Some(v))?;
        }
        if leaf.len() < 3 || leaf[leaf.len() - 2].sub.is_some() {
            return self.rebuild(key);
        }
        l[i].raw = leaf[leaf.len() - 2].raw.clone();
        if if at.is_none() { !self.root_fits(&l) } else { size_of(&l) > self.cap() } {
            return self.rebuild(key);
        }
        leaf.remove(leaf.len() - 2);
        self.set(Some(v), leaf)?;
        self.set(at, l)
    }

    /// Tutte le voci, in ordine.
    fn all(&self) -> R<Vec<Ent>> {
        let mut out = Vec::new();
        // Pezzi aperti, dal piu' alto: le voci ancora da vedere.
        let mut open = vec![self.node(None)?.into_iter()];
        while let Some(top) = open.last_mut() {
            let Some(e) = top.next() else {
                open.pop();
                continue;
            };
            let sub = e.sub;
            if !e.is_end() {
                // Va dopo il suo ramo: si rimette in coda da sola.
                if sub.is_some() {
                    open.push(vec![Ent { raw: e.raw, sub: None }].into_iter());
                } else {
                    out.push(e);
                }
            }
            if let Some(v) = sub {
                if open.len() > 48 {
                    return Err(BAD);
                }
                open.push(self.node(Some(v))?.into_iter());
            }
        }
        Ok(out)
    }

    /// Rifa' l'indice da capo senza una voce: quando un pezzo resta vuoto.
    fn rebuild(&mut self, without: &[u8]) -> R<()> {
        let mut l = self.all()?;
        l.retain(|e| self.order.cmp(e.key(), without) != Ordering::Equal);
        // Si riusano gli stessi pezzi: funziona anche a disco pieno.
        if let Some(b) = &mut self.bits {
            b.fill(0);
        }
        self.pend.clear();
        let limit = self.cap() * 85 / 100;
        let mut end = None;
        loop {
            l.push(Ent::end(end));
            if self.root_fits(&l) {
                if end.is_none() {
                    // Tutto nella radice: i pezzi non servono piu'.
                    for kind in [BLOCKS, BITS] {
                        if let Some(i) = self.f.at(kind, self.name) {
                            let old = self.f.attrs.remove(i);
                            self.drop.extend(old.runs());
                        }
                    }
                    self.bits = None;
                }
                return self.set(None, l);
            }
            l.pop();
            let (mut up, mut cur) = (Vec::new(), Vec::new());
            let n = l.len();
            for (i, e) in l.into_iter().enumerate() {
                if size_of(&cur) + e.len() + 24 > limit && i + 1 < n && !cur.is_empty() {
                    let v = self.fresh()?;
                    cur.push(Ent::end(e.sub));
                    self.set(Some(v), core::mem::take(&mut cur))?;
                    up.push(Ent { raw: e.raw, sub: Some(v) });
                } else {
                    cur.push(e);
                }
            }
            cur.push(Ent::end(end));
            if size_of(&cur) > self.cap() {
                return Err(BAD);
            }
            let v = self.fresh()?;
            self.set(Some(v), cur)?;
            end = Some(v);
            l = up;
        }
    }

    /// Cambia sul posto i dati di una voce.
    fn edit(&mut self, key: &[u8], f: impl FnOnce(&mut [u8])) -> R<()> {
        let (path, hit) = self.path(key)?;
        let &(at, i) = path.last().ok_or(BAD)?;
        if !hit {
            return Err(MISSING);
        }
        let mut l = self.node(at)?;
        f(&mut l[i].raw);
        self.set(at, l)
    }

    /// Scrive tutto: prima i pezzi, poi il registro, infine lo spazio che non serve piu'.
    fn finish(mut self, record: bool) -> R<()> {
        let r = self.save(record);
        if r.is_err() {
            let _ = self.fs.release(&to_runs(&self.got));
        }
        r
    }
    fn save(&mut self, record: bool) -> R<()> {
        let runs = self.f.get(BLOCKS, self.name).map_or(Vec::new(), |a| a.runs().to_vec());
        for (&v, l) in &self.pend {
            let mut b = vec![0u8; self.fs.index];
            b[..4].copy_from_slice(b"INDX");
            put16(&mut b, 4, 40);
            put16(&mut b, 6, (self.fs.index / 512 + 1) as u16);
            put64(&mut b, 16, v);
            let first = self.first() - 24;
            put_ents(&mut b[24..], first, self.fs.index - 24, l);
            // Il numero di controllo cambia a ogni scrittura.
            put16(&mut b, 40, (now() / 10_000_000) as u16 % 0xFFF0 + 1);
            Ntfs::seal(&mut b);
            self.fs.write_runs(&runs, v * self.step, &b)?;
        }
        if !record && self.got.is_empty() && self.drop.is_empty() && !self.pend.is_empty() {
            return Ok(());
        }
        if let Some(b) = self.bits.take() {
            let i = match self.f.at(BITS, self.name) {
                Some(i) => i,
                None => {
                    self.f.attrs.push(Raw::new(BITS, self.name, Vec::new()));
                    self.f.attrs.len() - 1
                }
            };
            let free = self.fs.set_value(&mut self.f.attrs[i], b, 128)?;
            self.drop.extend(free);
        }
        self.fs.store(&mut self.f)?;
        self.fs.release(&core::mem::take(&mut self.drop))
    }
}

/// La chiave per cercare un nome.
fn name_key(name: &[u16]) -> Vec<u8> {
    let mut k = vec![0u8; 66];
    k[64] = name.len() as u8;
    name.iter().for_each(|c| k.extend(c.to_le_bytes()));
    k
}
/// La voce di indice di un file.
fn name_ent(at: u64, key: &[u8]) -> Vec<u8> {
    let mut raw = vec![0u8; (16 + key.len()).next_multiple_of(8)];
    put64(&mut raw, 0, at);
    let n = raw.len() as u16;
    put16(&mut raw, 8, n);
    put16(&mut raw, 10, key.len() as u16);
    raw[16..16 + key.len()].copy_from_slice(key);
    raw
}

fn check_name(name: &str) -> R<Vec<u16>> {
    let w = wide(name);
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    if name.is_empty() || w.len() > 255 || device || name.ends_with([' ', '.']) || name.chars().any(|c| c < ' ' || "\"*/:<>?\\|".contains(c)) {
        return Err("nome non valido per Windows");
    }
    Ok(w)
}

impl Ntfs {
    /// Guarda se si puo' scrivere; si fa all'apertura.
    pub(super) fn examine(&self) {
        let why = self.reason().unwrap_or_else(Some);
        self.w.lock().why = why;
    }
    pub fn read_only(&self) -> Option<&'static str> {
        self.w.lock().why
    }

    fn reason(&self) -> Result<Option<&'static str>, &'static str> {
        let vol = self.load(3)?;
        let info = vol.get(0x70, "").ok_or(BAD)?.value()?;
        if info.len() < 12 {
            return Err(BAD);
        }
        if info[8] != 3 {
            return Ok(Some(OLD));
        }
        // Da controllare, registro da rifare, aggiornamento o controllo in corso.
        if u16a(info, 10) & 0x4027 != 0 {
            return Ok(Some(UNCLEAN));
        }
        let up = self.load(10)?;
        let up = wide_bytes(&self.value_of(up.get(DATA, "").ok_or(BAD)?)?);
        if up.len() != 65536 {
            return Err(BAD);
        }
        let map = self.load(6)?.get(DATA, "").ok_or(BAD)?.runs().to_vec();
        if count(&map) * self.cluster * 8 < self.clusters {
            return Err(BAD);
        }
        {
            let mut w = self.w.lock();
            w.upcase = Arc::new(up);
            w.bitmap = Arc::new(map);
            // Lontano dalla tabella dei file, che cosi' puo' crescere senza spezzarsi.
            let mft = self.mft.lock().first().and_then(|r| r.1).unwrap_or(0);
            w.hint = (mft + self.clusters / 8) % self.clusters;
        }
        if let Some(e) = self.entry(ROOT, "hiberfil.sys")? {
            let f = self.load(u64a(&e.raw, 0) & REF)?;
            let mut b = [0u8; 4];
            match f.get(DATA, "") {
                Some(a) if !a.runs().is_empty() => self.read_runs(a.runs(), 0, &mut b)?,
                _ => {}
            }
            if b.eq_ignore_ascii_case(b"hibr") {
                return Ok(Some(HIBERNATED));
            }
        }
        Ok((!self.log_clean()?).then_some(HIBERNATED))
    }

    /// Il registro delle operazioni non ha niente in sospeso.
    fn log_clean(&self) -> R<bool> {
        let log = self.load(2)?;
        let runs = log.get(DATA, "").ok_or(BAD)?.runs();
        let mut best: Option<(u64, bool)> = None;
        let (mut at, mut empty) = (0, 0);
        for _ in 0..2 {
            let mut b = vec![0u8; 4096];
            self.read_runs(runs, at, &mut b)?;
            at = 4096;
            if b[..4] == [0xFF; 4] {
                empty += 1;
                continue;
            }
            if b[..4] != *b"RSTR" && b[..4] != *b"CHKD" {
                continue;
            }
            let page = u32a(&b, 16) as u64;
            if (4096..=65536).contains(&page) {
                at = page;
            }
            let area = u16a(&b, 24) as usize;
            // Dalla versione 2 il registro resta aperto: Windows lo riporta alla 1.1 quando chiude bene.
            let clean = u16a(&b, 28) < 2 && (u16a(&b, area + 12) == 0xFFFF || u16a(&b, area + 14) & 2 != 0);
            let lsn = u64a(&b, area);
            if best.is_none_or(|x| lsn > x.0) {
                best = Some((lsn, clean));
            }
        }
        Ok(best.map_or(empty == 2, |x| x.1))
    }

    /// Spazio che resta sempre libero, perche' indici e tabelle possano crescere.
    fn spare(&self) -> u64 {
        (256 * 1024u64).div_ceil(self.cluster).max(8)
    }
    fn free_blocks(&self) -> R<u64> {
        let (map, known) = {
            let w = self.w.lock();
            (w.bitmap.clone(), w.free)
        };
        if let Some(n) = known {
            return Ok(n);
        }
        let (mut at, mut used) = (0, 0u64);
        let end = self.clusters.div_ceil(8);
        let mut b = vec![0u8; 1 << 18];
        while at < end {
            let k = (end - at).next_multiple_of(512).min(b.len() as u64).min(count(&map) * self.cluster - at) as usize;
            if k == 0 {
                return Err(BAD);
            }
            self.read_runs(&map, at, &mut b[..k])?;
            let n = (end - at).min(k as u64) as usize;
            used += b[..n].iter().map(|x| x.count_ones() as u64).sum::<u64>();
            at += k as u64;
        }
        // Dopo l'ultimo blocco i bit sono accesi.
        let n = (end * 8).saturating_sub(used);
        self.w.lock().free = Some(n);
        Ok(n)
    }
    fn begin_more(&self) -> R<()> {
        if let Some(e) = self.read_only() {
            return Err(e);
        }
        if self.free_blocks()? < self.spare() {
            return Err(FULL);
        }
        self.begin()
    }

    /// Da chiamare prima di ogni modifica.
    fn begin(&self) -> R<()> {
        let (dirty, logged) = {
            let mut w = self.w.lock();
            if let Some(e) = w.why {
                return Err(e);
            }
            w.last = crate::time::mono_ns();
            (w.dirty, w.logged)
        };
        if !dirty {
            self.mark(true)?;
            self.w.lock().dirty = true;
        }
        if !logged {
            // Registro vuoto: Windows lo rifa' da solo.
            let log = self.load(2)?;
            let a = log.get(DATA, "").ok_or(BAD)?;
            let Body::Out { runs, size, .. } = &a.body else { return Err(BAD) };
            let blank = vec![0xFFu8; 1 << 18];
            let mut old = vec![0u8; 1 << 18];
            let mut o = 0;
            while o < *size {
                let n = (*size - o).min(blank.len() as u64) as usize;
                self.read_runs(runs, o, &mut old[..n])?;
                if old[..n].iter().any(|x| *x != 0xFF) {
                    self.write_runs(runs, o, &blank[..n])?;
                }
                o += n as u64;
            }
            self.w.lock().logged = true;
        }
        Ok(())
    }

    fn mark(&self, on: bool) -> R<()> {
        let mut v = self.load(3)?;
        let i = v.at(0x70, "").ok_or(BAD)?;
        let b = v.attrs[i].value_mut()?;
        b[10] = b[10] & !1 | on as u8;
        self.store(&mut v)
    }

    /// Non si scrive da un po' (o il disco si sta per togliere): il volume torna in ordine.
    pub fn rest(&self, force: bool) {
        let ready = {
            let w = self.w.lock();
            w.dirty && (force || crate::time::mono_ns().saturating_sub(w.last) > 2_000_000_000)
        };
        if ready && self.mark(false).is_ok() {
            self.w.lock().dirty = false;
        }
    }

    // --- Registri e attributi ---

    fn write_runs(&self, runs: &[Run], at: u64, buf: &[u8]) -> R<()> {
        let mut o = 0;
        while o < buf.len() {
            let p = at + o as u64;
            let v = p / self.cluster;
            let i = runs.partition_point(|r| r.0 <= v);
            let &(first, disk, n) = runs.get(i.wrapping_sub(1)).filter(|r| v < r.0 + r.2).ok_or(BAD)?;
            let k = (((first + n) * self.cluster - p) as usize).min(buf.len() - o);
            write_bytes(&*self.dev, disk.ok_or(BAD)? * self.cluster + (p - first * self.cluster), &buf[o..o + k])?;
            o += k;
        }
        Ok(())
    }

    /// Mette da parte le ultime due parole di ogni settore, con un numero di controllo nuovo.
    fn seal(b: &mut [u8]) {
        let (o, n) = (u16a(b, 4) as usize, u16a(b, 6) as usize);
        let next = match u16a(b, o).wrapping_add(1) {
            0 | 0xFFFF => 1,
            v => v,
        };
        put16(b, o, next);
        for i in 1..n {
            let end = i * 512 - 2;
            let v = u16a(b, end);
            put16(b, o + i * 2, v);
            put16(b, end, next);
        }
    }

    fn put_record(&self, n: u64, mut b: Vec<u8>) -> R<()> {
        Self::seal(&mut b);
        let mft = self.mft.lock().clone();
        self.write_runs(&mft, n * self.record as u64, &b)?;
        // I primi registri hanno una copia di riserva.
        let copies = (self.cluster / self.record as u64).max(4);
        if n < copies {
            let a = self.load(1)?;
            let a = a.get(DATA, "").ok_or(BAD)?;
            if (n + 1) * self.record as u64 <= count(a.runs()) * self.cluster {
                self.write_runs(a.runs(), n * self.record as u64, &b)?;
            }
        }
        Ok(())
    }

    fn load(&self, n: u64) -> R<Node> {
        let r = self.record(n)?;
        let off = u16a(&r, 20) as usize;
        if u16a(&r, 22) & 1 == 0 || u64a(&r, 32) != 0 || off % 8 != 0 || !(48..r.len()).contains(&off) {
            return Err(BAD);
        }
        let mut f = Node { n, head: r[..off].to_vec(), attrs: Vec::new(), ext: Vec::new(), list: Vec::new() };
        self.gather(&r, &mut f.attrs)?;
        if let Some(i) = f.attrs.iter().position(|a| a.kind == LIST) {
            let a = f.attrs.remove(i);
            let l = self.value_of(&a)?;
            f.list = a.runs().to_vec();
            let mut o = 0;
            while o + 26 <= l.len() {
                let (len, r) = (u16a(&l, o + 4) as usize, u64a(&l, o + 16) & REF);
                if len < 26 {
                    return Err(BAD);
                }
                if r != n && !f.ext.contains(&r) {
                    f.ext.push(r);
                }
                o += len;
            }
            for &x in &f.ext {
                let r = self.record(x)?;
                if u64a(&r, 32) & REF != n {
                    return Err(BAD);
                }
                self.gather(&r, &mut f.attrs)?;
            }
        }
        // I tratti devono essere di seguito e completi.
        for a in &mut f.attrs {
            if let Body::Out { runs, .. } = &mut a.body {
                runs.sort_by_key(|r| r.0);
                let mut v = 0;
                for r in runs.iter() {
                    if r.0 != v || r.1.is_some_and(|d| d + r.2 > self.clusters) {
                        return Err(BAD);
                    }
                    v += r.2;
                }
            }
        }
        Ok(f)
    }

    fn gather(&self, r: &[u8], out: &mut Vec<Raw>) -> R<()> {
        let mut o = u16a(r, 20) as usize;
        loop {
            if o + 8 > r.len() {
                return Err(BAD);
            }
            let (kind, len) = (u32a(r, o), u32a(r, o + 4) as usize);
            if kind == u32::MAX {
                return Ok(());
            }
            if len < 24 || len % 8 != 0 || o + len > r.len() {
                return Err(BAD);
            }
            let a = &r[o..o + len];
            o += len;
            let (nl, no) = (a[9] as usize * 2, u16a(a, 10) as usize);
            let name = wide_bytes(a.get(no..no + nl).ok_or(BAD)?);
            let flags = u16a(a, 12);
            if a[8] == 0 {
                let (n, at) = (u32a(a, 16) as usize, u16a(a, 20) as usize);
                out.push(Raw { kind, name, flags, indexed: a[22], body: Body::In(a.get(at..at + n).ok_or(BAD)?.to_vec()) });
                continue;
            }
            if len < 64 {
                return Err(BAD);
            }
            let (low, high) = (u64a(a, 16), u64a(a, 24));
            let piece = runs(a.get(u16a(a, 32) as usize..).ok_or(BAD)?, low);
            if count(&piece) != high.wrapping_add(1).wrapping_sub(low) {
                return Err(BAD);
            }
            let i = match out.iter().position(|x| x.kind == kind && x.name == name && !x.runs().is_empty()) {
                Some(i) => i,
                None => {
                    out.push(Raw { kind, name, flags, indexed: 0, body: Body::Out { runs: Vec::new(), size: 0, valid: 0, alloc: 0, unit: 0, total: 0 } });
                    out.len() - 1
                }
            };
            if let Body::Out { runs, size, valid, alloc, unit, total } = &mut out[i].body {
                runs.extend(piece);
                if low == 0 {
                    (*alloc, *size, *valid, *unit) = (u64a(a, 40), u64a(a, 48), u64a(a, 56), u16a(a, 34));
                    *total = if flags & 0x80FF != 0 { u64a(a, 64) } else { 0 };
                }
            }
        }
    }

    fn value_of(&self, a: &Raw) -> R<Vec<u8>> {
        match &a.body {
            Body::In(v) => Ok(v.clone()),
            Body::Out { runs, size, valid, .. } => {
                if *size > 64 << 20 || a.flags & 0x40FF != 0 {
                    return Err(BAD);
                }
                let mut b = vec![0u8; *size as usize];
                self.read_runs(runs, 0, &mut b[..(*valid).min(*size) as usize])?;
                Ok(b)
            }
        }
    }

    /// Cambia un attributo piccolo; restituisce lo spazio da liberare dopo.
    fn set_value(&self, a: &mut Raw, v: Vec<u8>, limit: usize) -> R<Vec<Run>> {
        if v.len() <= limit {
            let old = a.runs().to_vec();
            a.body = Body::In(v);
            return Ok(old);
        }
        let want = (v.len() as u64).div_ceil(self.cluster);
        let mut full = v.clone();
        full.resize((want * self.cluster) as usize, 0);
        if count(a.runs()) == want {
            self.write_runs(a.runs(), 0, &full)?;
            if let Body::Out { size, valid, .. } = &mut a.body {
                (*size, *valid) = (v.len() as u64, v.len() as u64);
            }
            return Ok(Vec::new());
        }
        let runs = to_runs(&self.alloc(want, None)?);
        self.write_runs(&runs, 0, &full)?;
        let old = a.runs().to_vec();
        a.body = Body::Out { runs, size: v.len() as u64, valid: v.len() as u64, alloc: want * self.cluster, unit: 0, total: 0 };
        Ok(old)
    }

    /// Compone un registro.
    fn compose(&self, head: &[u8], attrs: &[Vec<u8>]) -> R<Vec<u8>> {
        let mut b = head.to_vec();
        for (i, a) in attrs.iter().enumerate() {
            let o = b.len();
            b.extend(a);
            put16(&mut b, o + 14, i as u16);
        }
        b.extend([0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
        let used = b.len();
        if used > self.record {
            return Err(BAD);
        }
        b.resize(self.record, 0);
        put32(&mut b, 24, used as u32);
        put16(&mut b, 40, attrs.len() as u16);
        Ok(b)
    }

    /// Scrive un file con tutti i suoi attributi; se non stanno in un registro, ne usa altri.
    fn store(&self, f: &mut Node) -> R<()> {
        f.attrs.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
        let all: Vec<Vec<u8>> = f.attrs.iter().map(Raw::whole).collect();
        let cap = self.record - f.head.len() - 8;
        let (old_ext, old_list) = (core::mem::take(&mut f.ext), core::mem::take(&mut f.list));
        if all.iter().map(Vec::len).sum::<usize>() <= cap {
            self.put_record(f.n, self.compose(&f.head, &all)?)?;
        } else {
            if f.n < OURS {
                (f.ext, f.list) = (old_ext, old_list);
                return Err(CROWDED);
            }
            if let Err(e) = self.store_wide(f, all, cap) {
                core::mem::replace(&mut f.ext, old_ext).into_iter().for_each(|x| drop(self.free_record(x)));
                let _ = self.release(&core::mem::replace(&mut f.list, old_list));
                return Err(e);
            }
        }
        for x in old_ext {
            self.free_record(x)?;
        }
        self.release(&old_list)
    }

    fn store_wide(&self, f: &mut Node, all: Vec<Vec<u8>>, cap: usize) -> R<()> {
        struct Piece {
            attr: usize,
            low: u64,
            home: usize,
            bytes: Vec<u8>,
        }
        let entry = |a: &Raw| (26 + a.name.len() * 2).next_multiple_of(8);
        // L'elenco sta nel registro solo se e' corto.
        let guess: usize = f.attrs.iter().map(entry).sum::<usize>() + 4 * 40;
        let inside = guess <= 320;
        let pinned = |a: &Raw| matches!(a.kind, STD | ROOT_IX);
        let fixed: usize = f.attrs.iter().zip(&all).filter(|(a, _)| pinned(a)).map(|(_, b)| b.len()).sum();
        let mut left = cap.checked_sub(fixed + if inside { guess + 24 } else { 104 }).ok_or(CROWDED)?;
        let (mut out, mut homes, mut room) = (Vec::<Piece>::new(), 0usize, 0usize);
        let full = self.record - self.blank_head() - 8;
        for (i, (a, b)) in f.attrs.iter().zip(all).enumerate() {
            if pinned(a) || b.len() <= left {
                if !pinned(a) {
                    left -= b.len();
                }
                out.push(Piece { attr: i, low: 0, home: 0, bytes: b });
                continue;
            }
            if b.len() <= room || (b.len() <= full && a.runs().is_empty()) {
                if b.len() > room {
                    (homes, room) = (homes + 1, full);
                }
                room -= b.len();
                out.push(Piece { attr: i, low: 0, home: homes, bytes: b });
                continue;
            }
            // Tratti troppo numerosi: divisi fra piu' registri.
            let l = a.runs();
            if l.is_empty() {
                return Err(CROWDED);
            }
            let mut from = 0;
            while from < l.len() {
                if room < 256 {
                    (homes, room) = (homes + 1, full);
                }
                let (mut lo, mut hi) = (1, l.len() - from);
                while lo < hi {
                    let m = (lo + hi).div_ceil(2);
                    if a.bytes(from..from + m).len() <= room { lo = m } else { hi = m - 1 }
                }
                let b = a.bytes(from..from + lo);
                room = room.checked_sub(b.len()).ok_or(BAD)?;
                out.push(Piece { attr: i, low: l[from].0, home: homes, bytes: b });
                from += lo;
            }
        }
        let base = f.reference();
        let mut refs = vec![base];
        let mut heads = Vec::new();
        for _ in 0..homes {
            let r = self.take_record().map(|mut h| {
                put16(&mut h.1, 22, 1);
                put64(&mut h.1, 32, base);
                h
            });
            match r {
                Ok((n, h)) => {
                    refs.push(n | (u16a(&h, 16) as u64) << 48);
                    f.ext.push(n);
                    heads.push(h);
                }
                Err(e) => {
                    core::mem::take(&mut f.ext).into_iter().for_each(|x| drop(self.free_record(x)));
                    return Err(e);
                }
            }
        }
        // I numeri degli attributi seguono l'ordine in ogni registro; nel principale c'e' anche l'elenco.
        let mut next = vec![0u16; homes + 1];
        let mut list = Vec::new();
        for p in &out {
            let a = &f.attrs[p.attr];
            if p.home == 0 && a.kind > LIST && next[0] < 0x8000 {
                next[0] = next[0] + 1 | 0x8000;
            }
            let at = list.len();
            list.resize(at + entry(a), 0);
            let e = &mut list[at..];
            put32(e, 0, a.kind);
            let n = e.len() as u16;
            put16(e, 4, n);
            e[6] = a.name.len() as u8;
            e[7] = 26;
            put64(e, 8, p.low);
            put64(e, 16, refs[p.home]);
            put16(e, 24, next[p.home] & 0x7FFF);
            next[p.home] += 1;
            for (i, c) in a.name.iter().enumerate() {
                put16(e, 26 + i * 2, *c);
            }
        }
        let mut l = Raw::new(LIST, "", Vec::new());
        self.set_value(&mut l, list, if inside { 400 } else { 0 })?;
        f.list = l.runs().to_vec();
        for h in 1..=homes {
            let l: Vec<Vec<u8>> = out.iter().filter(|p| p.home == h).map(|p| p.bytes.clone()).collect();
            self.put_record(f.ext[h - 1], self.compose(&heads[h - 1], &l)?)?;
        }
        let mut b: Vec<Vec<u8>> = out.into_iter().filter(|p| p.home == 0).map(|p| p.bytes).collect();
        let at = b.iter().position(|x| u32a(x, 0) > LIST).unwrap_or(b.len());
        b.insert(at, l.whole());
        self.put_record(f.n, self.compose(&f.head, &b)?)
    }

    // --- Spazio ---

    /// Cerca spazio libero e lo segna occupato: un tratto solo se c'e', altrimenti i piu' grandi.
    fn alloc(&self, want: u64, near: Option<u64>) -> R<Vec<(u64, u64)>> {
        if want == 0 {
            return Ok(Vec::new());
        }
        let (map, hint) = {
            let w = self.w.lock();
            (w.bitmap.clone(), w.hint)
        };
        let from = near.unwrap_or(hint) % self.clusters;
        let mut found: Vec<(u64, u64)> = Vec::new();
        let mut one = None;
        'all: for (lo, hi) in [(from, self.clusters), (0, from)] {
            let mut run = (lo, 0u64);
            let mut at = lo;
            while at < hi {
                let byte = at / 8 / 512 * 512;
                let mut b = vec![0u8; ((hi.div_ceil(8) - byte).next_multiple_of(512)).min(1 << 16) as usize];
                let have = count(&map) * self.cluster - byte;
                b.truncate(have.min(b.len() as u64) as usize);
                self.read_runs(&map, byte, &mut b)?;
                let end = ((byte + b.len() as u64) * 8).min(hi);
                while at < end {
                    let i = (at / 8 - byte) as usize;
                    let v = b[i];
                    let (free, n) = match v {
                        0 | 0xFF if at % 8 == 0 && at + 8 <= end => (v == 0, 8),
                        _ => (v >> (at % 8) & 1 == 0, 1),
                    };
                    if free {
                        if run.1 == 0 {
                            run.0 = at;
                        }
                        run.1 += n;
                        if run.1 >= want {
                            one = Some((run.0, want));
                            break 'all;
                        }
                    } else if run.1 > 0 {
                        found.push(run);
                        run.1 = 0;
                        if found.len() > 8192 {
                            found.sort_by_key(|r| core::cmp::Reverse(r.1));
                            found.truncate(4096);
                        }
                    }
                    at += n;
                }
            }
            if run.1 > 0 {
                found.push(run);
            }
        }
        let out = match one {
            Some(r) => vec![r],
            None => {
                found.sort_by_key(|r| core::cmp::Reverse(r.1));
                let (mut out, mut left) = (Vec::new(), want);
                for (s, n) in found {
                    let k = n.min(left);
                    out.push((s, k));
                    left -= k;
                    if left == 0 {
                        break;
                    }
                }
                if left > 0 {
                    return Err(FULL);
                }
                out.sort();
                out
            }
        };
        for (i, &(s, n)) in out.iter().enumerate() {
            if let Err(e) = self.set_bits(&map, s, n, true) {
                out[..i].iter().for_each(|&(s, n)| drop(self.set_bits(&map, s, n, false)));
                return Err(e);
            }
        }
        let mut w = self.w.lock();
        w.free = w.free.map(|n| n.saturating_sub(want));
        if near.is_none() {
            w.hint = out.last().map_or(0, |r| r.0 + r.1);
        }
        drop(w);
        Ok(out)
    }

    fn release(&self, runs: &[Run]) -> R<()> {
        if runs.is_empty() {
            return Ok(());
        }
        let map = self.w.lock().bitmap.clone();
        for &(_, disk, n) in runs {
            if let Some(d) = disk {
                self.set_bits(&map, d, n, false)?;
                let mut w = self.w.lock();
                w.free = w.free.map(|x| x + n);
            }
        }
        Ok(())
    }

    /// Accende o spegne bit di una mappa; se uno e' gia' cosi', la mappa e' rovinata.
    fn set_bits(&self, map: &[Run], start: u64, n: u64, on: bool) -> R<()> {
        let (mut at, end) = (start, start + n);
        // Prima si controlla tutto, poi si scrive.
        for write in [false, true] {
            while at < end {
                let byte = at / 8 / 512 * 512;
                let size = ((end.div_ceil(8) - byte).next_multiple_of(512)).min(1 << 16).min(count(map) * self.cluster - byte);
                let mut b = vec![0u8; size as usize];
                self.read_runs(map, byte, &mut b)?;
                let stop = ((byte + size) * 8).min(end);
                while at < stop {
                    let i = (at / 8 - byte) as usize;
                    let (mask, k) = if at % 8 == 0 && at + 8 <= stop { (0xFF, 8) } else { (1u8 << (at % 8), 1) };
                    if b[i] & mask != if on { 0 } else { mask } {
                        if !write {
                            self.w.lock().why = Some(UNCLEAN);
                            return Err(BAD);
                        }
                    }
                    b[i] = if on { b[i] | mask } else { b[i] & !mask };
                    at += k;
                }
                if write {
                    self.write_runs(map, byte, &b)?;
                }
            }
            at = start;
        }
        Ok(())
    }

    /// Un registro libero, segnato occupato: numero e intestazione pronta.
    fn take_record(&self) -> R<(u64, Vec<u8>)> {
        for _ in 0..2 {
            let t = self.load(0)?;
            let total = match &t.get(DATA, "").ok_or(BAD)?.body {
                Body::Out { size, valid, .. } => size.min(valid) / self.record as u64,
                _ => return Err(BAD),
            };
            let bits = t.get(BITS, "").ok_or(BAD)?;
            let limit = match &bits.body {
                Body::In(v) => v.len() as u64,
                Body::Out { size, .. } => *size,
            };
            let mut at = self.w.lock().record / 8;
            while at < limit && at * 8 < total {
                let k = (limit - at).min(4096) as usize;
                let mut b = vec![0u8; k];
                match &bits.body {
                    Body::In(v) => b.copy_from_slice(&v[at as usize..at as usize + k]),
                    Body::Out { runs, .. } => self.read_runs(runs, at, &mut b)?,
                }
                if let Some(i) = b.iter().position(|x| *x != 0xFF) {
                    let n = (at + i as u64) * 8 + b[i].trailing_ones() as u64;
                    if n >= total {
                        break;
                    }
                    let old = self.record(n).ok();
                    if old.as_ref().is_some_and(|r| u16a(r, 22) & 1 != 0) {
                        self.w.lock().why = Some(UNCLEAN);
                        return Err(BAD);
                    }
                    self.record_bit(n, true)?;
                    self.w.lock().record = n + 1;
                    let mut h = self.head(n);
                    if let Some(r) = old {
                        // Il numero di serie va avanti: i vecchi riferimenti non valgono piu'.
                        put16(&mut h, 16, u16a(&r, 16).max(1));
                        put16(&mut h, 48, u16a(&r, u16a(&r, 4) as usize));
                    }
                    return Ok((n, h));
                }
                at += k as u64;
            }
            self.grow(t, total)?;
        }
        Err(FULL)
    }

    fn blank_head(&self) -> usize {
        (48 + (self.record / 512 + 1) * 2).next_multiple_of(8)
    }
    fn head(&self, n: u64) -> Vec<u8> {
        let mut h = vec![0u8; self.blank_head()];
        h[..4].copy_from_slice(b"FILE");
        put16(&mut h, 4, 48);
        put16(&mut h, 6, (self.record / 512 + 1) as u16);
        put16(&mut h, 16, 1);
        let n2 = h.len() as u16;
        put16(&mut h, 20, n2);
        put32(&mut h, 28, self.record as u32);
        put32(&mut h, 44, n as u32);
        h
    }

    fn record_bit(&self, n: u64, on: bool) -> R<()> {
        let mut t = self.load(0)?;
        let i = t.at(BITS, "").ok_or(BAD)?;
        match &mut t.attrs[i].body {
            Body::Out { runs, .. } => self.set_bits(&runs.clone(), n, 1, on),
            Body::In(v) => {
                let b = v.get_mut(n as usize / 8).ok_or(BAD)?;
                *b = *b & !(1 << (n % 8)) | (on as u8) << (n % 8);
                self.store(&mut t)
            }
        }
    }

    fn free_record(&self, n: u64) -> R<()> {
        if n < OURS {
            return Err(BAD);
        }
        let mut r = self.record(n)?;
        let f = u16a(&r, 22) & !1;
        put16(&mut r, 22, f);
        let s = match u16a(&r, 16).wrapping_add(1) {
            0 => 1,
            v => v,
        };
        put16(&mut r, 16, s);
        self.put_record(n, r)?;
        self.record_bit(n, false)?;
        if n >= FIRST {
            let mut w = self.w.lock();
            w.record = w.record.min(n);
        }
        Ok(())
    }

    /// Allunga la tabella dei file.
    fn grow(&self, mut t: Node, total: u64) -> R<()> {
        let rec = self.record as u64;
        let more = ((total / 8).clamp(64, 2048) * rec).div_ceil(self.cluster);
        let d = t.at(DATA, "").ok_or(BAD)?;
        let near = t.attrs[d].runs().last().and_then(|r| r.1.map(|x| x + r.2));
        let l = self.alloc(more, near).or_else(|_| self.alloc((8 * rec).div_ceil(self.cluster), near))?;
        let r = self.grow_on(&mut t, d, &l);
        if r.is_err() {
            self.release(&to_runs(&l))?;
        }
        r
    }
    fn grow_on(&self, t: &mut Node, d: usize, l: &[(u64, u64)]) -> R<()> {
        let rec = self.record as u64;
        let Body::Out { runs, size, valid, alloc, .. } = &mut t.attrs[d].body else { return Err(BAD) };
        let old = *size / rec;
        append(runs, l);
        *alloc = count(runs) * self.cluster;
        *size = *alloc / rec * rec;
        *valid = *size;
        let (new, all) = (*size / rec, runs.clone());
        // Registri nuovi, vuoti ma gia' in ordine.
        let mut b = Vec::with_capacity(64 * self.record);
        let mut at = old;
        for n in old..new {
            let mut r = self.compose(&self.head(n), &[])?;
            Self::seal(&mut r);
            b.extend(r);
            if b.len() == 64 * self.record || n + 1 == new {
                self.write_runs(&all, at * rec, &b)?;
                at = n + 1;
                b.clear();
            }
        }
        let i = t.at(BITS, "").ok_or(BAD)?;
        let need = new.div_ceil(8).next_multiple_of(8);
        let mut got = Vec::new();
        match &mut t.attrs[i].body {
            Body::In(v) => v.resize(need.max(v.len() as u64) as usize, 0),
            Body::Out { runs, size, valid, alloc, .. } if need > *size => {
                if need > *alloc {
                    got = self.alloc(1, runs.last().and_then(|r| r.1.map(|x| x + r.2)))?;
                    append(runs, &got);
                    *alloc += self.cluster;
                }
                self.write_runs(runs, *valid, &vec![0u8; (need - *valid) as usize])?;
                (*size, *valid) = (need, need);
            }
            _ => {}
        }
        if let Err(e) = self.store(t) {
            self.release(&to_runs(&got))?;
            return Err(e);
        }
        *self.mft.lock() = Arc::new(all);
        Ok(())
    }

    // --- Cartelle e file ---

    fn tree(&self, dir: u64, exact: bool) -> R<Tree<'_>> {
        let up = self.w.lock().upcase.clone();
        Tree::open(self, self.load(dir)?, "$I30", Order::Names(up, exact))
    }

    /// La voce di un nome in una cartella; prima uguale, poi senza badare alle maiuscole.
    fn entry(&self, dir: u64, name: &str) -> R<Option<Ent>> {
        let k = name_key(&wide(name));
        let mut t = self.tree(dir, true)?;
        if let Some(e) = t.lookup(&k)? {
            return Ok(Some(e));
        }
        t.order = Order::Names(self.w.lock().upcase.clone(), false);
        t.lookup(&k)
    }

    /// Cerca un nome dall'indice, senza leggere tutta la cartella.
    pub(super) fn quick(&self, dir: u64, name: &str) -> Option<(u64, bool)> {
        if self.w.lock().upcase.is_empty() || wide(name).len() > 255 {
            return None;
        }
        let e = self.entry(dir, name).ok()??;
        Some((u64a(&e.raw, 0) & REF, u32a(&e.raw, 16 + 56) & IS_DIR != 0))
    }

    fn split<'p>(&self, path: &'p str) -> R<(u64, &'p str)> {
        let p = path.trim_matches('/');
        let (dir, name) = p.rsplit_once('/').unwrap_or(("", p));
        if name.is_empty() {
            return Err("non si puo' cambiare la radice del disco");
        }
        match self.find(dir)? {
            (n, true) if n == ROOT || n >= OURS => Ok((n, name)),
            (_, true) => Err(WINDOWS),
            _ => Err("non e' una cartella"),
        }
    }

    pub fn write(&self, path: &str, data: &[u8]) -> R<()> {
        self.put(path, data.len() as u64, Some(data)).map(drop)
    }

    /// Prepara un file di quella lunghezza: dove stanno i suoi settori.
    pub fn reserve(&self, path: &str, len: u64) -> R<Vec<(u64, u64)>> {
        let k = self.cluster / 512;
        Ok(self.put(path, len, None)?.iter().filter_map(|r| Some((r.1? * k, r.2 * k))).collect())
    }
    pub fn device(&self) -> Arc<dyn BlockDev> {
        self.dev.clone()
    }

    fn put(&self, path: &str, len: u64, data: Option<&[u8]>) -> R<Vec<Run>> {
        let (dir, name) = self.split(path)?;
        if let Some(e) = self.entry(dir, name)? {
            let f = self.load(u64a(&e.raw, 0) & REF)?;
            if f.is_dir() {
                return Err(FOLDER);
            }
            // Cifrati, collegamenti, file nel cloud, compressi dal sistema.
            if f.n < OURS || f.std_flags() & 0x4400 != 0 || f.get(REPARSE, "").is_some() {
                return Err(WINDOWS);
            }
            self.begin_more()?;
            return self.replace(f, len, data);
        }
        let w = check_name(name)?;
        self.begin_more()?;
        let mut f = self.create(dir, &w, false)?;
        let mut done = || {
            f.attrs.push(Raw::new(DATA, "", Vec::new()));
            self.fill(&mut f, len, data)?;
            self.refresh(&mut f)?;
            self.store(&mut f)?;
            self.enter(dir, &f)
        };
        let r = done();
        self.undo(r, &f)?;
        Ok(f.get(DATA, "").map_or(Vec::new(), |a| a.runs().to_vec()))
    }

    /// Se qualcosa e' andato storto, il file a meta' sparisce.
    fn undo(&self, r: R<()>, f: &Node) -> R<()> {
        if r.is_err() {
            f.attrs.iter().for_each(|a| drop(self.release(a.runs())));
            let _ = self.release(&f.list);
            f.ext.iter().chain([&f.n]).for_each(|n| {
                if self.free_record(*n).is_err() {
                    let _ = self.record_bit(*n, false);
                }
            });
        }
        r
    }

    fn replace(&self, mut f: Node, len: u64, data: Option<&[u8]>) -> R<Vec<Run>> {
        let old = match f.at(DATA, "") {
            Some(i) => core::mem::replace(&mut f.attrs[i], Raw::new(DATA, "", Vec::new())).runs().to_vec(),
            None => {
                f.attrs.push(Raw::new(DATA, "", Vec::new()));
                Vec::new()
            }
        };
        self.fill(&mut f, len, data)?;
        let new = f.get(DATA, "").map_or(Vec::new(), |a| a.runs().to_vec());
        f.touch(0x20, 0xA00)?;
        self.refresh(&mut f)?;
        if let Err(e) = self.store(&mut f) {
            self.release(&new)?;
            return Err(e);
        }
        self.release(&old)?;
        self.publish(&f)?;
        Ok(new)
    }

    /// Il contenuto: dentro il registro se e' piccolo, altrimenti in blocchi suoi.
    fn fill(&self, f: &mut Node, len: u64, data: Option<&[u8]>) -> R<()> {
        let room = f.room(self.record);
        let i = f.at(DATA, "").ok_or(BAD)?;
        if let Some(d) = data.filter(|d| d.len() + 16 <= room && d.len() <= 1024) {
            f.attrs[i].body = Body::In(d.to_vec());
            return Ok(());
        }
        if len == 0 {
            return Ok(());
        }
        let n = len.div_ceil(self.cluster);
        if self.free_blocks()? < n + self.spare() {
            return Err(FULL);
        }
        let runs = to_runs(&self.alloc(n, None)?);
        if let Some(d) = data {
            let r = (|| {
                let whole = d.len() / self.cluster as usize * self.cluster as usize;
                self.write_runs(&runs, 0, &d[..whole])?;
                if whole < d.len() {
                    let mut last = d[whole..].to_vec();
                    last.resize(self.cluster as usize, 0);
                    self.write_runs(&runs, whole as u64, &last)?;
                }
                Ok(())
            })();
            if r.is_err() {
                self.release(&runs)?;
                return r;
            }
        }
        f.attrs[i].body = Body::Out { runs, size: len, valid: len, alloc: n * self.cluster, unit: 0, total: 0 };
        Ok(())
    }

    /// Registro nuovo con date, nome e permessi; ancora fuori dalla cartella.
    fn create(&self, dir: u64, name: &[u16], folder: bool) -> R<Node> {
        let parent = self.load(dir)?;
        let sd = self.permissions(&parent, folder);
        let (n, mut head) = self.take_record()?;
        put16(&mut head, 18, 1);
        put16(&mut head, 22, if folder { 3 } else { 1 });
        let t = now();
        let mut std = vec![0u8; 48];
        (0..4).for_each(|i| put64(&mut std, i * 8, t));
        put32(&mut std, 32, parent.std_flags() & 0x2000 | if folder { 0 } else { 0x20 });
        let mut key = name_key(name);
        put64(&mut key, 0, parent.reference());
        (1..5).for_each(|i| put64(&mut key, i * 8, t));
        let attrs = vec![Raw::new(STD, "", std), Raw::new(NAME, "", key), Raw::new(SECURITY, "", sd)];
        Ok(Node { n, head, attrs, ext: Vec::new(), list: Vec::new() })
    }

    /// Mette il file nella cartella.
    fn enter(&self, dir: u64, f: &Node) -> R<()> {
        let key = f.get(NAME, "").ok_or(BAD)?.value()?;
        let mut t = self.tree(dir, true)?;
        let r = t.insert(name_ent(f.reference(), key)).and_then(|()| t.f.touch(0, 0));
        if r.is_err() {
            self.release(&to_runs(&t.got))?;
            return r;
        }
        t.finish(true)
    }

    /// Dimensioni, date e tipo ripetuti accanto al nome.
    fn refresh(&self, f: &mut Node) -> R<()> {
        let (alloc, size) = match f.get(DATA, "").map(|a| &a.body) {
            Some(Body::In(v)) => (v.len().next_multiple_of(8) as u64, v.len() as u64),
            Some(Body::Out { size, alloc, .. }) => (*alloc, *size),
            None => (0, 0),
        };
        let flags = f.std_flags() & 0x7FFF | if f.is_dir() { IS_DIR } else { 0 };
        let times = f.get(STD, "").ok_or(BAD)?.value()?[..32].to_vec();
        for a in f.attrs.iter_mut().filter(|a| a.kind == NAME) {
            let v = a.value_mut()?;
            if v.len() < 66 {
                return Err(BAD);
            }
            v[8..40].copy_from_slice(&times);
            put64(v, 40, alloc);
            put64(v, 48, size);
            put32(v, 56, flags);
        }
        Ok(())
    }

    /// Aggiorna le voci nelle cartelle che contengono il file.
    fn publish(&self, f: &Node) -> R<()> {
        for a in f.attrs.iter().filter(|a| a.kind == NAME) {
            let k = a.value()?;
            let mut t = self.tree(u64a(k, 0) & REF, true)?;
            if t.edit(k, |raw| raw[24..80].copy_from_slice(&k[8..64])).is_ok() {
                t.finish(false)?;
            }
        }
        Ok(())
    }

    pub fn mkdir(&self, path: &str) -> R<()> {
        let (dir, name) = self.split(path)?;
        if self.entry(dir, name)?.is_some() {
            return Err(EXISTS);
        }
        let w = check_name(name)?;
        self.begin_more()?;
        let mut f = self.create(dir, &w, true)?;
        let mut done = || {
            let mut r = vec![0u8; 48];
            put32(&mut r, 0, NAME);
            put32(&mut r, 4, 1);
            put32(&mut r, 8, self.index as u32);
            r[12] = (self.index as u64 / if self.cluster <= self.index as u64 { self.cluster } else { 512 }) as u8;
            put_ents(&mut r[16..], 16, 32, &[Ent::end(None)]);
            f.attrs.push(Raw::new(ROOT_IX, "$I30", r));
            self.refresh(&mut f)?;
            self.store(&mut f)?;
            self.enter(dir, &f)
        };
        let r = done();
        self.undo(r, &f)
    }

    /// Posizione dei nomi da togliere insieme a questo: quello corto in stile DOS lo accompagna.
    fn names(f: &Node, dir: u64, key: &[u8]) -> R<Vec<usize>> {
        let l: Vec<(usize, &Vec<u8>)> = f.attrs.iter().enumerate().filter(|(_, a)| a.kind == NAME).filter_map(|(i, a)| Some((i, a.value().ok()?))).filter(|(_, v)| v.len() >= 66 && u64a(v, 0) & REF == dir).collect();
        let same = l.iter().find(|(_, v)| v[64] == key[64] && v[66..] == key[66..]).ok_or(BAD)?;
        // I due nomi di una coppia sono di tipo 1 (Windows) e 2 (DOS).
        let mate = match same.1[65] {
            1 => l.iter().find(|(_, v)| v[65] == 2),
            2 => l.iter().find(|(_, v)| v[65] == 1),
            _ => None,
        };
        Ok([Some(same), mate].into_iter().flatten().map(|x| x.0).collect())
    }

    pub fn remove(&self, path: &str) -> R<()> {
        let (dir, name) = self.split(path)?;
        let e = self.entry(dir, name)?.ok_or(MISSING)?;
        let mut f = self.load(u64a(&e.raw, 0) & REF)?;
        if f.n < OURS {
            return Err(WINDOWS);
        }
        let mut l = Self::names(&f, dir, e.key())?;
        self.begin()?;
        let mut t = self.tree(dir, true)?;
        for &i in &l {
            let r = t.remove(f.attrs[i].value()?);
            if r.is_err() {
                self.release(&to_runs(&t.got))?;
                return r;
            }
        }
        t.f.touch(0, 0)?;
        t.finish(true)?;
        l.sort();
        l.iter().rev().for_each(|&i| drop(f.attrs.remove(i)));
        f.add_links(-(l.len() as i32));
        self.discard(f)
    }

    /// Il file ha perso dei nomi: se non ne ha altri si libera, con tutto cio' che contiene.
    fn discard(&self, f: Node) -> R<()> {
        let mut open = vec![f];
        while let Some(mut f) = open.pop() {
            if f.attrs.iter().any(|a| a.kind == NAME) {
                self.store(&mut f)?;
                continue;
            }
            if f.is_dir() {
                let mut seen: Vec<u64> = Vec::new();
                for e in self.tree(f.n, true)?.all()? {
                    let n = u64a(&e.raw, 0) & REF;
                    if seen.contains(&n) || n < OURS {
                        continue;
                    }
                    seen.push(n);
                    let mut c = self.load(n)?;
                    let had = c.attrs.len();
                    c.attrs.retain(|a| a.kind != NAME || a.value().is_ok_and(|v| u64a(v, 0) & REF != f.n));
                    let gone = had - c.attrs.len();
                    c.add_links(-(gone as i32));
                    if c.is_dir() {
                        open.push(c);
                    } else {
                        self.discard_one(c)?;
                    }
                }
            }
            self.erase(f)?;
        }
        Ok(())
    }
    fn discard_one(&self, mut c: Node) -> R<()> {
        if c.attrs.iter().any(|a| a.kind == NAME) { self.store(&mut c) } else { self.erase(c) }
    }

    fn erase(&self, f: Node) -> R<()> {
        // Gli elenchi di Windows che nominano il file; se mancano non importa.
        if let Some(k) = f.get(OBJECT, "").and_then(|a| a.value().ok()).filter(|v| v.len() >= 16) {
            let _ = self.forget("$ObjId", "$O", &k[..16]);
        }
        if let Some(v) = f.get(REPARSE, "").and_then(|a| self.value_of(a).ok()).filter(|v| v.len() >= 4) {
            let mut k = v[..4].to_vec();
            k.extend(f.reference().to_le_bytes());
            let _ = self.forget("$Reparse", "$R", &k);
        }
        for a in &f.attrs {
            self.release(a.runs())?;
        }
        self.release(&f.list)?;
        for &x in &f.ext {
            self.free_record(x)?;
        }
        self.free_record(f.n)
    }

    fn forget(&self, file: &str, index: &'static str, key: &[u8]) -> R<()> {
        let e = self.entry(11, file)?.ok_or(MISSING)?;
        let mut t = Tree::open(self, self.load(u64a(&e.raw, 0) & REF)?, index, Order::Words)?;
        t.remove(key)?;
        t.finish(true)
    }

    pub fn rename(&self, path: &str, new: &str) -> R<()> {
        let (dir, name) = self.split(path)?;
        let e = self.entry(dir, name)?.ok_or(MISSING)?;
        let n = u64a(&e.raw, 0) & REF;
        let w = check_name(new)?;
        if n < OURS {
            return Err(WINDOWS);
        }
        if self.entry(dir, new)?.is_some_and(|x| u64a(&x.raw, 0) & REF != n) {
            return Err(EXISTS);
        }
        let mut f = self.load(n)?;
        let mut l = Self::names(&f, dir, e.key())?;
        self.begin_more()?;
        // Windows non aggiorna le dimensioni nel file, solo nella cartella: qui si rimettono giuste.
        self.refresh(&mut f)?;
        let mut key = name_key(&w);
        key[..64].copy_from_slice(&f.attrs[l[0]].value()?[..64]);
        let mut t = self.tree(dir, true)?;
        let r = (|| {
            for &i in &l {
                t.remove(f.attrs[i].value()?)?;
            }
            t.insert(name_ent(f.reference(), &key))?;
            t.f.touch(0, 0)
        })();
        if r.is_err() {
            self.release(&to_runs(&t.got))?;
            return r;
        }
        t.finish(true)?;
        l.sort();
        l.iter().rev().for_each(|&i| drop(f.attrs.remove(i)));
        f.add_links(1 - l.len() as i32);
        f.attrs.push(Raw::new(NAME, "", key));
        self.store(&mut f)
    }

    /// Cambia il nome del volume.
    pub fn set_label(&self, name: &str) -> R<()> {
        self.begin()?;
        let r = (|| {
            let mut v = self.load(3)?;
            let b: Vec<u8> = name.encode_utf16().take(32).flat_map(u16::to_le_bytes).collect();
            match v.at(0x60, "") {
                Some(i) => v.attrs[i].body = Body::In(b),
                None => v.attrs.push(Raw::new(0x60, "", b)),
            }
            self.store(&mut v)
        })();
        self.rest(true);
        r
    }

    // --- Permessi ---

    /// I permessi che un file nuovo eredita dalla cartella; se non si leggono, tutti possono usarlo.
    fn permissions(&self, parent: &Node, folder: bool) -> Vec<u8> {
        let id = parent.get(STD, "").and_then(|a| a.value().ok()).filter(|v| v.len() >= 72).map_or(0, |v| u32a(v, 52));
        if let Some((i, d, sd)) = &self.w.lock().acl {
            if id != 0 && *i == id && *d == folder {
                return sd.clone();
            }
        }
        let sd = match parent.get(SECURITY, "") {
            Some(a) => self.value_of(a),
            None => self.shared(id),
        };
        let out = sd.ok().and_then(|s| inherit(&s, folder)).unwrap_or_else(everyone);
        if id != 0 {
            self.w.lock().acl = Some((id, folder, out.clone()));
        }
        out
    }

    /// I permessi con quel numero, dall'elenco comune del volume.
    fn shared(&self, id: u32) -> R<Vec<u8>> {
        let f = self.load(9)?;
        let map = f.get(DATA, "$SDS").ok_or(BAD)?.runs().to_vec();
        let t = Tree::open(self, f, "$SII", Order::Words)?;
        let e = t.lookup(&id.to_le_bytes())?.ok_or(BAD)?;
        let d = u16a(&e.raw, 0) as usize;
        let (at, n) = (u64a(&e.raw, d + 8), u32a(&e.raw, d + 16) as usize);
        if !(20..=65536).contains(&n) {
            return Err(BAD);
        }
        let mut b = vec![0u8; n];
        self.read_runs(&map, at, &mut b)?;
        if u32a(&b, 4) != id {
            return Err(BAD);
        }
        b.drain(..20);
        Ok(b)
    }
}

const EVERYONE: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
const ADMINS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0];
const SYSTEM: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
const CREATOR: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0];

fn ace(kind: u8, flags: u8, mask: u32, sid: &[u8]) -> Vec<u8> {
    let mut a = vec![kind, flags, 0, 0];
    a.extend(mask.to_le_bytes());
    a.extend(sid);
    let n = a.len() as u16;
    put16(&mut a, 2, n);
    a
}

fn describe(owner: &[u8], group: &[u8], aces: &[Vec<u8>]) -> Vec<u8> {
    let n = 8 + aces.iter().map(Vec::len).sum::<usize>();
    let mut b = vec![0u8; 20];
    b[0] = 1;
    // Il descrittore e' in un pezzo solo e ha un elenco di permessi, ereditato.
    put16(&mut b, 2, 0x8404);
    put32(&mut b, 4, 20 + n as u32);
    put32(&mut b, 8, (20 + n + owner.len()) as u32);
    put32(&mut b, 16, 20);
    b.extend([2, 0]);
    b.extend((n as u16).to_le_bytes());
    b.extend((aces.len() as u32).to_le_bytes());
    aces.iter().for_each(|a| b.extend(a));
    b.extend(owner);
    b.extend(group);
    b
}

fn everyone() -> Vec<u8> {
    describe(&ADMINS, &ADMINS, &[ace(0, 3, 0x1F_01FF, &EVERYONE)])
}

fn inherit(sd: &[u8], folder: bool) -> Option<Vec<u8>> {
    let sid = |o: usize| -> Option<&[u8]> { sd.get(o..o + 8 + *sd.get(o + 1)? as usize * 4).filter(|s| s[0] == 1 && s[1] <= 15) };
    let part = |at: usize| (u32a(sd, at) != 0).then(|| sid(u32a(sd, at) as usize)).flatten();
    let owner = part(4).unwrap_or(&ADMINS);
    let group = part(8).unwrap_or(owner);
    let acl = u32a(sd, 16) as usize;
    if sd.len() < 20 || u16a(sd, 2) & 4 == 0 || acl == 0 {
        return None;
    }
    let (n, mut o) = (u16a(sd, acl + 4), acl + 8);
    let mut out = Vec::new();
    for _ in 0..n {
        let (kind, flags, len) = (*sd.get(o)?, *sd.get(o + 1)?, u16a(sd, o + 2) as usize);
        let a = sd.get(o..o + len).filter(|_| len >= 8)?;
        o += len;
        // Solo i permessi semplici (concesso, negato) che passano ai file o alle cartelle.
        if kind > 1 || flags & if folder { 3 } else { 1 } == 0 {
            continue;
        }
        let real = |m: u32| {
            let g = [(28, 0x1F_01FF), (31, 0x12_0089), (30, 0x12_0116), (29, 0x12_00A0)];
            g.iter().fold(m & 0x0FFF_FFFF, |a, (b, v)| if m >> b & 1 != 0 { a | v } else { a })
        };
        let who = if a[8..] == CREATOR { owner } else { &a[8..] };
        let on = flags & 3;
        if folder && flags & 4 == 0 {
            if on & 2 != 0 && who == &a[8..] && real(u32a(a, 4)) == u32a(a, 4) {
                out.push(ace(kind, on | 0x10, u32a(a, 4), who));
                continue;
            }
            if on & 2 != 0 {
                out.push(ace(kind, 0x10, real(u32a(a, 4)), who));
            }
            out.push(ace(kind, on | 0x18, u32a(a, 4), &a[8..]));
        } else if !folder || on & 2 != 0 {
            out.push(ace(kind, 0x10, real(u32a(a, 4)), who));
        }
    }
    if out.is_empty() {
        out = vec![ace(0, 0, 0x1F_01FF, owner), ace(0, 0, 0x1F_01FF, &SYSTEM), ace(0, 0, 0x1F_01FF, &ADMINS)];
    }
    let b = describe(owner, group, &out);
    (b.len() <= 480).then_some(b)
}
