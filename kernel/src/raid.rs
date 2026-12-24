//! RAID software (0, 1 e 10) nel formato "md" di Linux, intestazione 1.2: gli stessi dischi si
//! possono leggere da un Linux con mdadm.
//!
//! Le copie si aggiornano insieme. Un disco che da' errore esce dal gruppo e la sua intestazione
//! resta indietro: cosi' al prossimo avvio non viene scambiato per buono. Dopo uno spegnimento
//! brusco, o quando un disco torna o viene sostituito, le copie si riallineano un pezzo alla volta
//! mentre il computer si usa.

use crate::block::{BlockDev, Partition};
use crate::ide::{self, Drive};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

const MAGIC: u32 = 0xA92B_4EFC;
/// Settore dell'intestazione dentro la partizione (versione 1.2).
const HEAD: u64 = 8;
/// Settore in cui cominciano i dati: un MiB, tutto allineato.
const DATA: u64 = 2048;
/// Un pezzo su ogni disco (settori) per RAID 0 e 10: 256 KiB.
const CHUNK: u64 = 512;
const ROLES: usize = 128;
const HEAD_LEN: usize = 512;
const SPARE: u16 = 0xFFFF;
const FAULTY: u16 = 0xFFFE;
/// Settori riallineati per passo.
const STEP: u64 = 256;

type R<T> = Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Health {
    Good,
    /// Riceve le scritture ma non si legge ancora.
    Catching,
    Gone,
}

struct State {
    parts: Vec<Option<Partition>>,
    ids: Vec<[u8; 16]>,
    health: Vec<Health>,
    events: u64,
    /// Scritture in corso: allo spegnimento va scritto che le copie sono uguali.
    open: bool,
    /// Fin dove sono riallineate le copie; None se non serve.
    sync: Option<u64>,
}

pub struct Raid {
    pub uuid: [u8; 16],
    pub level: u8,
    name: [u8; 32],
    /// Settori usati su ogni disco.
    size: u64,
    st: Mutex<State>,
}

static ALL: Mutex<Vec<Arc<Raid>>> = Mutex::new(Vec::new());

/// Quanti dischi servono e quanti ne puo' perdere ogni livello.
pub fn fits(level: u8, disks: usize) -> bool {
    match level {
        0 => (2..=8).contains(&disks),
        1 => (2..=4).contains(&disks),
        10 => (4..=8).contains(&disks) && disks % 2 == 0,
        _ => false,
    }
}

/// Lo spazio utile, dato quello del disco piu' piccolo.
pub fn capacity(level: u8, disks: usize, each: u64) -> u64 {
    match level {
        0 => each * disks as u64,
        10 => each * disks as u64 / 2,
        _ => each,
    }
}

struct Head {
    uuid: [u8; 16],
    name: [u8; 32],
    level: u32,
    chunk: u32,
    layout: u32,
    size: u64,
    disks: usize,
    data: u64,
    number: usize,
    id: [u8; 16],
    events: u64,
    resync: u64,
    roles: Vec<u16>,
}

fn sum(b: &[u8]) -> u32 {
    let s: u64 = b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as u64).sum();
    (s as u32).wrapping_add((s >> 32) as u32)
}

fn read_head(p: &Partition) -> Option<Head> {
    let mut b = [0u8; HEAD_LEN];
    if p.count < DATA * 2 {
        return None;
    }
    p.read(HEAD, &mut b).ok()?;
    let w = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let l = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let n = w(220) as usize;
    if w(0) != MAGIC || w(4) != 1 || l(144) != HEAD || n > ROLES || !n.is_multiple_of(2) {
        return None;
    }
    let mut c = b;
    c[216..220].fill(0);
    if sum(&c[..256 + n * 2]) != w(216) {
        return None;
    }
    Some(Head {
        uuid: b[16..32].try_into().unwrap(),
        name: b[32..64].try_into().unwrap(),
        level: w(72),
        layout: w(76),
        size: l(80),
        chunk: w(88),
        disks: w(92) as usize,
        data: l(128),
        number: w(160) as usize,
        id: b[168..184].try_into().unwrap(),
        events: l(200),
        resync: l(208),
        roles: b[256..256 + n * 2].chunks_exact(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect(),
    })
}

impl State {
    fn alive(&self) -> usize {
        self.health.iter().filter(|h| **h != Health::Gone).count()
    }
}

impl Raid {
    fn cols(&self, n: usize) -> usize {
        match self.level {
            1 => 1,
            0 => n,
            _ => n / 2,
        }
    }

    /// Colonna, settore sui dischi della colonna e quanti settori di fila ci stanno.
    fn place(&self, n: usize, lba: u64, want: u64) -> (usize, u64, u64) {
        if self.level == 1 {
            return (0, lba, want);
        }
        let cols = self.cols(n) as u64;
        let (c, o) = (lba / CHUNK, lba % CHUNK);
        ((c % cols) as usize, c / cols * CHUNK + o, want.min(CHUNK - o))
    }

    fn mirrors(&self, n: usize, col: usize) -> core::ops::Range<usize> {
        match self.level {
            1 => 0..n,
            0 => col..col + 1,
            _ => col * 2..col * 2 + 2,
        }
    }

    fn head(&self, s: &State, i: usize) -> [u8; HEAD_LEN] {
        let n = s.parts.len();
        let mut b = [0u8; HEAD_LEN];
        let mut w = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        w(0, MAGIC);
        w(4, 1);
        w(72, self.level as u32);
        // RAID 10: due copie vicine. RAID 0: la disposizione di sempre.
        w(76, match self.level { 10 => 0x102, 0 => 2, _ => 0 });
        w(88, if self.level == 1 { 0 } else { CHUNK as u32 });
        w(92, n as u32);
        w(160, i as u32);
        w(220, ROLES as u32);
        let mut l = |o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
        let now = crate::time::unix(&crate::time::now_local());
        l(64, now);
        l(80, self.size);
        l(128, DATA);
        l(136, self.size);
        l(144, HEAD);
        l(192, now);
        l(200, s.events);
        l(208, if self.level == 0 { u64::MAX } else { s.sync.unwrap_or(if s.open { 0 } else { u64::MAX }) });
        b[16..32].copy_from_slice(&self.uuid);
        b[32..64].copy_from_slice(&self.name);
        b[168..184].copy_from_slice(&s.ids[i]);
        for k in 0..ROLES {
            let r = match s.health.get(k) {
                None => SPARE,
                Some(Health::Good) => k as u16,
                Some(_) => FAULTY,
            };
            b[256 + k * 2..258 + k * 2].copy_from_slice(&r.to_le_bytes());
        }
        let c = sum(&b);
        b[216..220].copy_from_slice(&c.to_le_bytes());
        b
    }

    /// Scrive le intestazioni dei dischi buoni; quelli rimasti indietro non si toccano.
    fn stamp(&self, s: &mut State) {
        s.events += 1;
        for i in 0..s.parts.len() {
            if s.health[i] == Health::Good {
                let h = self.head(s, i);
                if s.parts[i].as_ref().is_none_or(|p| p.write(HEAD, &h).is_err()) {
                    s.health[i] = Health::Gone;
                }
            }
        }
    }

    /// Un disco ha dato errore. Falso se senza di lui i dati non ci sono piu'.
    fn lose(&self, s: &mut State, i: usize) -> bool {
        let n = s.parts.len();
        let col = match self.level {
            1 => 0,
            0 => i,
            _ => i / 2,
        };
        if s.health[i] == Health::Good && !self.mirrors(n, col).any(|k| k != i && s.health[k] == Health::Good) {
            return false;
        }
        crate::serial_log(format_args!("[raid] disco {} fuori dal gruppo", i + 1));
        s.health[i] = Health::Gone;
        self.stamp(s);
        true
    }

    fn sectors_in(&self, n: usize) -> u64 {
        self.size * self.cols(n) as u64
    }

    fn check(&self, n: usize, lba: u64, len: usize) -> R<()> {
        if lba + (len / 512) as u64 > self.sectors_in(n) { Err("lettura oltre la fine della partizione") } else { Ok(()) }
    }

    fn read_col(&self, s: &mut State, col: usize, at: u64, buf: &mut [u8]) -> R<()> {
        let n = s.parts.len();
        for i in self.mirrors(n, col) {
            if s.health[i] != Health::Good {
                continue;
            }
            let r = s.parts[i].as_ref().ok_or("disco assente").and_then(|p| p.read(DATA + at, buf));
            match r {
                Ok(()) => return Ok(()),
                Err(e) if !self.lose(s, i) => return Err(e),
                Err(_) => {}
            }
        }
        Err("nessun disco del RAID ha questi dati")
    }

    fn write_col(&self, s: &mut State, col: usize, at: u64, buf: &[u8]) -> R<()> {
        let n = s.parts.len();
        let mut done = false;
        for i in self.mirrors(n, col) {
            if s.health[i] == Health::Gone {
                continue;
            }
            match s.parts[i].as_ref().ok_or("disco assente").and_then(|p| p.write(DATA + at, buf)) {
                Ok(()) => done |= s.health[i] == Health::Good,
                Err(e) if !self.lose(s, i) => return Err(e),
                Err(_) => {}
            }
        }
        if done { Ok(()) } else { Err("nessun disco del RAID ha questi dati") }
    }

    /// Un passo di riallineamento: legge la copia buona e corregge le altre dove sono diverse.
    fn step(&self) -> bool {
        without_interrupts(|| {
            let mut g = self.st.lock();
            let s = &mut *g;
            let Some(at) = s.sync else { return false };
            let n = s.parts.len();
            let len = STEP.min(self.size - at);
            let (mut good, mut other) = (vec![0u8; len as usize * 512], vec![0u8; len as usize * 512]);
            for col in 0..self.cols(n) {
                if self.read_col(s, col, at, &mut good).is_err() {
                    s.sync = None;
                    return false;
                }
                let first = self.mirrors(n, col).find(|i| s.health[*i] == Health::Good);
                for i in self.mirrors(n, col).filter(|i| Some(*i) != first) {
                    if s.health[i] == Health::Gone {
                        continue;
                    }
                    let r = s.parts[i].as_ref().ok_or("disco assente").and_then(|p| {
                        p.read(DATA + at, &mut other)?;
                        if other != good { p.write(DATA + at, &good) } else { Ok(()) }
                    });
                    if r.is_err() {
                        self.lose(s, i);
                    }
                }
            }
            s.sync = Some(at + len);
            if at + len >= self.size {
                s.sync = None;
                for h in s.health.iter_mut().filter(|h| **h == Health::Catching) {
                    *h = Health::Good;
                }
                self.stamp(s);
                crate::serial_log(format_args!("[raid] copie riallineate"));
            }
            true
        })
    }
}

impl BlockDev for Raid {
    fn sectors(&self) -> u64 {
        without_interrupts(|| self.sectors_in(self.st.lock().parts.len()))
    }
    fn read(&self, mut lba: u64, buf: &mut [u8]) -> R<()> {
        without_interrupts(|| {
            let mut buf = buf;
            let mut s = self.st.lock();
            let n = s.parts.len();
            self.check(n, lba, buf.len())?;
            while !buf.is_empty() {
                let (col, at, k) = self.place(n, lba, (buf.len() / 512) as u64);
                let (a, b) = buf.split_at_mut(k as usize * 512);
                self.read_col(&mut s, col, at, a)?;
                (buf, lba) = (b, lba + k);
            }
            Ok(())
        })
    }
    fn write(&self, mut lba: u64, mut buf: &[u8]) -> R<()> {
        without_interrupts(|| {
            let mut s = self.st.lock();
            let n = s.parts.len();
            self.check(n, lba, buf.len())?;
            if !s.open {
                s.open = true;
                self.stamp(&mut s);
            }
            while !buf.is_empty() {
                let (col, at, k) = self.place(n, lba, (buf.len() / 512) as u64);
                let (a, b) = buf.split_at(k as usize * 512);
                self.write_col(&mut s, col, at, a)?;
                (buf, lba) = (b, lba + k);
            }
            Ok(())
        })
    }
}

/// Crea un gruppo nuovo su partizioni vuote.
pub fn create(level: u8, name: &str, parts: Vec<Partition>) -> R<Arc<Raid>> {
    if !fits(level, parts.len()) {
        return Err("numero di dischi non adatto a questo RAID");
    }
    let size = parts.iter().map(|p| p.count).min().unwrap_or(0).saturating_sub(DATA) / CHUNK * CHUNK;
    if size < CHUNK {
        return Err("il disco e' troppo piccolo");
    }
    let mut uuid = [0u8; 16];
    crate::random::fill(&mut uuid);
    let mut label = [0u8; 32];
    label[..name.len().min(32)].copy_from_slice(&name.as_bytes()[..name.len().min(32)]);
    let n = parts.len();
    let ids = (0..n).map(|_| { let mut i = [0u8; 16]; crate::random::fill(&mut i); i }).collect();
    // I resti di un file system farebbero credere che la partizione sia da sola.
    for p in &parts {
        p.write(0, &vec![0u8; 64 * 512])?;
    }
    let r = Arc::new(Raid { uuid, level, name: label, size, st: Mutex::new(State { health: vec![Health::Good; n], parts: parts.into_iter().map(Some).collect(), ids, events: 0, open: false, sync: None }) });
    without_interrupts(|| {
        let mut s = r.st.lock();
        r.stamp(&mut s);
        if s.alive() < n { Err("un disco non accetta scritture") } else { Ok(()) }
    })?;
    without_interrupts(|| ALL.lock().push(r.clone()));
    Ok(r)
}

/// Il gruppo di cui fa parte questa partizione, se ne fa parte. `parts` sono tutte quelle in cui cercare.
pub fn of(part: &Partition, parts: impl Fn() -> Vec<Partition>) -> Option<R<Arc<Raid>>> {
    let h = read_head(part)?;
    if let Some(r) = without_interrupts(|| ALL.lock().iter().find(|r| r.uuid == h.uuid).cloned()) {
        return Some(Ok(r));
    }
    Some(assemble(h.uuid, parts()))
}

fn assemble(uuid: [u8; 16], parts: Vec<Partition>) -> R<Arc<Raid>> {
    let mut found: Vec<(Head, Partition)> = parts.into_iter().filter_map(|p| Some((read_head(&p)?, p))).filter(|(h, _)| h.uuid == uuid).collect();
    // Vale chi ha visto piu' cambiamenti.
    found.sort_by_key(|(h, _)| core::cmp::Reverse(h.events));
    let top = found.first().ok_or("disco assente")?;
    let (level, n, size, events, resync, name) = (top.0.level as u8, top.0.disks, top.0.size, top.0.events, top.0.resync, top.0.name);
    let roles = top.0.roles.clone();
    let ok = fits(level, n) && top.0.data == DATA && size > 0 && match level { 1 => true, 0 => top.0.chunk == CHUNK as u32, _ => top.0.chunk == CHUNK as u32 && top.0.layout == 0x102 };
    if !ok {
        return Err("RAID creato da un altro programma: non e' supportato");
    }
    let mut s = State { parts: (0..n).map(|_| None).collect(), ids: vec![[0; 16]; n], health: vec![Health::Gone; n], events, open: false, sync: None };
    for (h, p) in found {
        let i = h.number;
        if i >= n || s.parts[i].is_some() || h.size != size || p.count < DATA + size {
            continue;
        }
        // Rimasto indietro: un errore o un disco staccato. Si rifa' da capo.
        let fresh = h.events == events && roles.get(i) == Some(&(i as u16));
        // Un evento di differenza e' solo la corrente saltata mentre si scrivevano le intestazioni.
        let near = h.events + 1 == events && roles.get(i) == Some(&(i as u16));
        s.health[i] = if fresh || near { Health::Good } else { Health::Catching };
        (s.parts[i], s.ids[i]) = (Some(p), h.id);
    }
    let r = Raid { uuid, level, name, size, st: Mutex::new(s) };
    {
        let mut s = r.st.lock();
        for col in 0..r.cols(n) {
            if !r.mirrors(n, col).any(|i| s.health[i] == Health::Good) {
                return Err("mancano dischi del RAID: collegali tutti e riavvia");
            }
        }
        // Con una copia sola non c'e' niente da confrontare.
        let twice = (0..r.cols(n)).any(|col| r.mirrors(n, col).filter(|i| s.health[*i] != Health::Gone).count() > 1);
        if twice && (resync != u64::MAX || s.health.contains(&Health::Catching)) {
            s.sync = Some(0);
        }
        crate::serial_log(format_args!("[raid] livello {} con {} dischi su {}{}", level, s.alive(), n, if s.sync.is_some() { ", copie da riallineare" } else { "" }));
    }
    let r = Arc::new(r);
    without_interrupts(|| ALL.lock().push(r.clone()));
    Ok(r)
}

/// Dimentica i gruppi: prima di cancellare i loro dischi.
pub fn forget() {
    without_interrupts(|| ALL.lock().clear());
}

/// Dal ciclo principale: riallinea le copie senza occupare tutto il computer.
pub fn tick() {
    static LAST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    use core::sync::atomic::Ordering::Relaxed;
    let start = crate::interrupts::uptime_ms();
    if start < LAST.load(Relaxed) {
        return;
    }
    let Some(r) = without_interrupts(|| ALL.lock().iter().find(|r| r.st.lock().sync.is_some()).cloned()) else {
        LAST.store(start + 1000, Relaxed);
        return;
    };
    while crate::interrupts::uptime_ms() < start + 10 && r.step() {}
    // Meta' del tempo resta agli altri.
    LAST.store(crate::interrupts::uptime_ms() * 2 - start, Relaxed);
}

/// Allo spegnimento: le copie sono uguali, al prossimo avvio non serve confrontarle.
pub fn stop() {
    let l = without_interrupts(|| ALL.lock().clone());
    for r in l {
        without_interrupts(|| {
            let mut s = r.st.lock();
            if s.open || s.sync.is_some() {
                s.open = false;
                r.stamp(&mut s);
            }
        });
    }
}

pub struct Report {
    pub level: u8,
    pub disks: usize,
    pub alive: usize,
    /// Percentuale di riallineamento.
    pub sync: Option<u32>,
}

pub fn report() -> Option<Report> {
    without_interrupts(|| {
        let l = ALL.lock();
        let mut out: Option<Report> = None;
        // Riallineati e totale, sommati su tutti i gruppi.
        let (mut done, mut all) = (0, 0);
        for r in l.iter() {
            let s = r.st.lock();
            let good = s.health.iter().filter(|h| **h == Health::Good).count();
            all += r.size;
            done += s.sync.unwrap_or(r.size);
            let o = out.get_or_insert(Report { level: r.level, disks: s.parts.len(), alive: good, sync: None });
            o.alive = o.alive.min(good);
        }
        if done < all {
            out.iter_mut().for_each(|o| o.sync = Some((done * 100 / all) as u32));
        }
        out
    })
}

/// Il disco e' uno di quelli in uso?
pub fn uses(id: usize) -> bool {
    without_interrupts(|| {
        ALL.lock().iter().any(|r| {
            let s = r.st.lock();
            s.parts.iter().zip(&s.health).any(|(p, h)| *h != Health::Gone && p.as_ref().is_some_and(|p| p.drive.id == id))
        })
    })
}

/// Mette un disco nuovo al posto di quello perso; `parts` da' la sua partizione per ogni gruppo.
pub fn replace(parts: impl Fn(&Raid) -> Option<Partition>) -> R<()> {
    let l = without_interrupts(|| ALL.lock().clone());
    for r in l {
        without_interrupts(|| {
            let mut s = r.st.lock();
            let Some(i) = s.health.iter().position(|h| *h == Health::Gone) else { return Ok(()) };
            let p = parts(&r).ok_or("il disco nuovo e' troppo piccolo")?;
            if r.level == 0 || p.count < DATA + r.size {
                return Err("il disco nuovo e' troppo piccolo");
            }
            p.write(0, &vec![0u8; 64 * 512])?;
            crate::random::fill(&mut s.ids[i]);
            s.parts[i] = Some(p);
            s.health[i] = Health::Catching;
            s.sync = Some(0);
            // Intestazione vecchia di proposito: se la copia si interrompe, ricomincia.
            let mut h = r.head(&s, i);
            h[200..208].fill(0);
            h[216..220].fill(0);
            let c = sum(&h);
            h[216..220].copy_from_slice(&c.to_le_bytes());
            s.parts[i].as_ref().ok_or("disco assente")?.write(HEAD, &h)
        })?;
    }
    Ok(())
}

impl Raid {
    /// Il nome dato alla creazione: dice a quale partizione corrisponde.
    pub fn named(&self, n: &str) -> bool {
        self.name.starts_with(n.as_bytes()) && self.name.get(n.len()).is_none_or(|b| *b == 0)
    }
}

/// Le partizioni di avvio, una per disco: si leggono dalla prima e si scrivono tutte.
pub struct Mirror(pub Vec<Partition>);

impl BlockDev for Mirror {
    fn sectors(&self) -> u64 {
        self.0.iter().map(|p| p.count).min().unwrap_or(0)
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        let mut e = Err("disco assente");
        for p in &self.0 {
            e = p.read(lba, buf);
            if e.is_ok() {
                break;
            }
        }
        e
    }
    fn write(&self, lba: u64, buf: &[u8]) -> R<()> {
        let mut e = Err("disco assente");
        for p in &self.0 {
            let r = p.write(lba, buf);
            if e.is_err() {
                e = r;
            }
        }
        e
    }
}

/// Copia grezza da un disco all'altro, per la partizione di avvio.
pub fn clone_start(from: &Drive, to: &Drive, sectors: u64) -> R<()> {
    let mut b = vec![0u8; 1 << 20];
    let mut at = 0;
    while at < sectors {
        let n = (sectors - at).min(2048) as usize * 512;
        ide::read(from, at, &mut b[..n])?;
        ide::write(to, at, &b[..n])?;
        at += 2048;
    }
    Ok(())
}
