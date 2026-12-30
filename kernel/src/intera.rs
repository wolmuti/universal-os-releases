//! Copia dell'intero computer: sistema, programmi, impostazioni e documenti di tutti, mentre si
//! lavora. Dopo la prima volta si scrivono solo i pezzi cambiati; ogni copia si riapre da sola.
//!
//! Sul disco esterno o nella cartella di rete:
//!   Wolmuti OS - computer/<codice del computer>/<data e ora>/0000.dat ...  i pezzi nuovi
//!                                                            /indice.uos   che cosa contiene la copia
//! L'indice si scrive per ultimo: senza, la copia non e' finita e la prossima la toglie. I pezzi
//! sono compressi (LZ4) e, con una password, cifrati (ChaCha20-Poly1305).

use crate::block::{self, BlockDev, MbrPart, Partition};
use crate::ide::{self, Drive};
use crate::istantanea::{self, CHUNK, Volume};
use crate::lingua::{err, t};
use crate::{esterni, install, interrupts, random, tf, time, ufs, utenti, vfs};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use chacha20poly1305::{AeadInPlace, ChaCha20Poly1305, KeyInit};
use core::sync::atomic::{AtomicU64, Ordering};
use sha2::{Digest, Sha256};
use spin::Mutex;

type R<T> = Result<T, &'static str>;
const FOLDER: &str = "Wolmuti OS - computer";
/// Il nome fino alla 1.4.0: chi ha gia' delle copie continua a trovarle e ad aggiungerle li'.
const FOLDER_OLD: &str = "Universal OS - computer";

fn root(place: &str) -> String {
    let old = format!("{place}/{FOLDER_OLD}");
    if vfs::with(|v| v.exists(&old)) { old } else { format!("{place}/{FOLDER}") }
}
const INDEX: &str = "indice.uos";
const MAGIC: &[u8; 8] = b"UOSCOPIA";
const FORMAT: u8 = 1;
/// Grandezza di un file di pezzi.
const PACK: usize = 16 << 20;
/// La parte del disco prima delle partizioni, con il programma di avvio del BIOS.
const HEAD: u8 = 4;
const CONFIG: &str = "/config/copia-computer.txt";
const BAD: &str = "la copia e' rovinata";
const PASSWORD: &str = "password della copia sbagliata";
pub const KEEP: [u32; 3] = [7, 14, 30];

// ---------------- impostazioni ----------------

#[derive(Clone, Default)]
pub struct Config {
    /// Dove si salva, vuoto se non e' stato scelto.
    pub place: String,
    /// Ogni quanti giorni: 0 solo a mano.
    pub every: u32,
    /// Quante copie tenere.
    pub keep: u32,
    /// Ultima copia riuscita, in secondi dal 1970.
    pub last: u64,
    /// Il nome della cartella di questo computer.
    id: String,
    /// Sale e chiave, se la copia e' cifrata.
    key: Option<(String, [u8; 32])>,
    /// Se si salva in rete: indirizzo del computer, nome utente e password, per le copie da sole dopo un riavvio.
    net: Option<(core::net::Ipv4Addr, Option<(String, String)>)>,
}

impl Config {
    pub fn locked(&self) -> bool {
        self.key.is_some()
    }
    fn folder(&self) -> String {
        format!("{}/{}", root(&self.place), self.id)
    }
}

static CFG: Mutex<Option<Config>> = Mutex::new(None);

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn new_code() -> String {
    format!("{:08x}", random::u64() as u32)
}

pub fn config() -> Config {
    if let Some(c) = CFG.lock().as_ref() {
        return c.clone();
    }
    let raw = vfs::with(|v| v.system.as_ref().and_then(|s| s.read(CONFIG, ufs::ROOT_CRED).ok())).unwrap_or_default();
    let mut c = Config { keep: KEEP[1], ..Default::default() };
    let (mut salt, mut key) = (String::new(), None);
    for l in String::from_utf8_lossy(&raw).lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        match k {
            "dove" => c.place = v.into(),
            "ogni" => c.every = v.parse().unwrap_or(0),
            "tieni" => c.keep = v.parse().unwrap_or(KEEP[1]).max(1),
            "ultima" => c.last = v.parse().unwrap_or(0),
            "codice" => c.id = v.into(),
            "rete" => {
                let mut p = v.splitn(3, '\t');
                c.net = p.next().and_then(|ip| ip.parse().ok()).map(|ip| (ip, p.next().zip(p.next()).map(|(u, w)| (u.into(), w.into()))));
            }
            "sale" => salt = v.into(),
            "chiave" => key = (v.len() == 64 && v.is_ascii()).then(|| core::array::from_fn(|i| u8::from_str_radix(&v[i * 2..i * 2 + 2], 16).unwrap_or(0))),
            _ => {}
        }
    }
    c.key = key.map(|k| (salt, k));
    if c.id.is_empty() {
        c.id = new_code();
    }
    *CFG.lock() = Some(c.clone());
    c
}

/// Cambia le impostazioni: spetta a chi amministra il computer.
pub fn change(f: impl FnOnce(&mut Config)) -> R<()> {
    if !utenti::current().admin {
        return Err("serve un amministratore");
    }
    let mut c = config();
    f(&mut c);
    save_config(c)
}

fn save_config(c: Config) -> R<()> {
    let mut s = format!("dove={}\nogni={}\ntieni={}\nultima={}\ncodice={}\n", c.place, c.every, c.keep, c.last, c.id);
    if let Some((salt, key)) = &c.key {
        s += &format!("sale={salt}\nchiave={}\n", hex(key));
    }
    match &c.net {
        Some((ip, Some((user, pass)))) => s += &format!("rete={ip}\t{user}\t{pass}\n"),
        Some((ip, None)) => s += &format!("rete={ip}\n"),
        None => {}
    }
    *CFG.lock() = Some(c);
    vfs::with(|v| {
        let fs = v.system.as_mut().ok_or("sistema non montato")?;
        // I permessi vengono prima del contenuto: dentro c'e' la chiave.
        if fs.stat(CONFIG, ufs::ROOT_CRED).is_err() {
            fs.write(CONFIG, ufs::ROOT_CRED, b"")?;
        }
        fs.chmod(CONFIG, 0o600, ufs::ROOT_CRED)?;
        fs.write(CONFIG, ufs::ROOT_CRED, s.as_bytes())
    })
}

/// Con una password nuova (o senza) si ricomincia in un'altra cartella: le copie di prima restano
/// com'erano, con la password di prima.
pub fn set_password(password: &str) -> R<()> {
    let key = (!password.is_empty()).then(|| {
        let salt = hex(&random::u64().to_le_bytes()) + &hex(&random::u64().to_le_bytes());
        let key = utenti::stretch(&salt, password);
        (salt, key)
    });
    change(|c| (c.key, c.id, c.last) = (key, new_code(), 0))
}

pub fn last_text() -> String {
    match config().last {
        0 => t("mai", "never").into(),
        s => when(s),
    }
}

fn when(s: u64) -> String {
    let d = time::local(s);
    format!("{:02}/{:02}/{} {:02}:{:02}", d.day, d.month, d.year, d.hour, d.minute)
}

// ---------------- formato ----------------

/// Dove sta un pezzo gia' salvato.
#[derive(Clone, Copy)]
struct Loc {
    run: u16,
    pack: u32,
    off: u32,
    /// Zero: il pezzo e' tutto vuoto.
    len: u32,
    lz: bool,
}

#[derive(Clone)]
struct Piece {
    volume: u8,
    at: u32,
    sha: [u8; 32],
    loc: Loc,
}

#[derive(Clone, Default)]
struct Index {
    version: String,
    time: u64,
    gpt: bool,
    block: u32,
    /// Settori di avvio, sistema, dati e programmi; zero se manca.
    volumes: [u64; 4],
    /// Le cartelle delle copie che contengono i pezzi.
    runs: Vec<String>,
    pieces: Vec<Piece>,
    /// Byte scritti da questa copia.
    fresh: u64,
}

struct Take<'a>(&'a [u8]);
impl<'a> Take<'a> {
    fn n(&mut self, n: usize) -> R<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or(BAD)?;
        self.0 = b;
        Ok(a)
    }
    fn int(&mut self, n: usize) -> R<u64> {
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(self.n(n)?);
        Ok(u64::from_le_bytes(b))
    }
    fn text(&mut self) -> R<String> {
        let n = self.int(1)? as usize;
        Ok(String::from_utf8_lossy(self.n(n)?).into())
    }
}

fn seal(key: &[u8; 32], d: &mut Vec<u8>) -> R<()> {
    let mut nonce = [0u8; 12];
    random::fill(&mut nonce);
    ChaCha20Poly1305::new(key.into()).encrypt_in_place(&nonce.into(), b"", d).map_err(|_| "cifratura non riuscita")?;
    d.extend_from_slice(&nonce);
    Ok(())
}

fn unseal(key: &[u8; 32], d: &mut Vec<u8>, why: &'static str) -> R<()> {
    let at = d.len().checked_sub(28).ok_or(BAD)?;
    let nonce: [u8; 12] = d.split_off(at + 16).try_into().map_err(|_| BAD)?;
    ChaCha20Poly1305::new(key.into()).decrypt_in_place(&nonce.into(), b"", d).map_err(|_| why)
}

impl Index {
    fn encode(&self, key: Option<&(String, [u8; 32])>) -> R<Vec<u8>> {
        let mut b = Vec::with_capacity(self.pieces.len() * 52 + 1024);
        let text = |b: &mut Vec<u8>, s: &str| {
            b.push(s.len().min(255) as u8);
            b.extend_from_slice(&s.as_bytes()[..s.len().min(255)]);
        };
        text(&mut b, &self.version);
        b.extend_from_slice(&self.time.to_le_bytes());
        b.push(self.gpt as u8);
        b.extend_from_slice(&self.block.to_le_bytes());
        self.volumes.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b.extend_from_slice(&self.fresh.to_le_bytes());
        b.extend_from_slice(&(self.runs.len() as u16).to_le_bytes());
        self.runs.iter().for_each(|r| text(&mut b, r));
        b.extend_from_slice(&(self.pieces.len() as u32).to_le_bytes());
        for p in &self.pieces {
            b.push(p.volume);
            b.extend_from_slice(&p.at.to_le_bytes());
            b.extend_from_slice(&p.sha);
            b.extend_from_slice(&p.loc.run.to_le_bytes());
            for n in [p.loc.pack, p.loc.off, p.loc.len | (p.loc.lz as u32) << 31] {
                b.extend_from_slice(&n.to_le_bytes());
            }
        }
        let mut out = MAGIC.to_vec();
        out.push(FORMAT);
        text(&mut out, key.map_or("", |k| &k.0));
        if let Some((_, k)) = key {
            seal(k, &mut b)?;
        }
        out.extend_from_slice(&(b.len() as u64).to_le_bytes());
        out.append(&mut b);
        let sum = Sha256::digest(&out);
        out.extend_from_slice(&sum);
        Ok(out)
    }

    fn decode(raw: &[u8], key: Option<&[u8; 32]>) -> R<Index> {
        let at = raw.len().checked_sub(32).ok_or(BAD)?;
        if Sha256::digest(&raw[..at])[..] != raw[at..] {
            return Err(BAD);
        }
        let (salt, mut h) = header(raw)?;
        let n = h.int(8)? as usize;
        let mut b = h.n(n)?.to_vec();
        if !salt.is_empty() {
            unseal(key.ok_or(PASSWORD)?, &mut b, PASSWORD)?;
        }
        let mut b = Take(&b);
        let mut x = Index { version: b.text()?, time: b.int(8)?, gpt: b.int(1)? != 0, block: b.int(4)? as u32, ..Default::default() };
        for v in &mut x.volumes {
            *v = b.int(8)?;
        }
        x.fresh = b.int(8)?;
        for _ in 0..b.int(2)? {
            x.runs.push(b.text()?);
        }
        let n = b.int(4)? as usize;
        x.pieces.reserve(n.min(b.0.len() / 51));
        for _ in 0..n {
            let (volume, at, sha) = (b.int(1)? as u8, b.int(4)? as u32, b.n(32)?.try_into().map_err(|_| BAD)?);
            let (run, pack, off, len) = (b.int(2)? as u16, b.int(4)? as u32, b.int(4)? as u32, b.int(4)? as u32);
            let loc = Loc { run, pack, off, len: len & !(1 << 31), lz: len >> 31 != 0 };
            // Un indice sbagliato non deve far scrivere fuori dal suo volume.
            let room = if volume == HEAD { 2048 } else { *x.volumes.get(volume as usize).ok_or(BAD)? };
            if loc.len > 0 && run as usize >= x.runs.len() || at as u64 * (CHUNK as u64 / 512) >= room || loc.len as usize > CHUNK + 28 {
                return Err(BAD);
            }
            x.pieces.push(Piece { volume, at, sha, loc });
        }
        Ok(x)
    }

    /// Byte occupati nel computer.
    fn size(&self) -> u64 {
        self.pieces.len() as u64 * CHUNK as u64
    }
}

/// Il sale (vuoto se non e' cifrata) e il resto dell'indice.
fn header(raw: &[u8]) -> R<(String, Take<'_>)> {
    let mut h = Take(raw);
    if h.n(8)? != MAGIC {
        return Err(BAD);
    }
    if h.int(1)? != FORMAT as u64 {
        return Err("la copia viene da una versione piu' nuova: usa il suo CD");
    }
    let salt = h.text()?;
    Ok((salt, h))
}

// ---------------- copie esistenti ----------------

/// Una copia finita, trovata in un posto.
#[derive(Clone, PartialEq, Eq)]
pub struct Point {
    /// Cartella del computer e cartella della copia.
    dir: String,
    run: String,
    /// Chiede la password.
    pub locked: bool,
}

impl Point {
    /// "25/12/2026 19:30, computer a1b2c3d4".
    pub fn text(&self) -> String {
        let r = &self.run;
        let day = match (r.get(..4), r.get(5..7), r.get(8..10), r.get(11..16)) {
            (Some(y), Some(m), Some(d), Some(h)) => format!("{d}/{m}/{y} {}", h.replace('.', ":")),
            _ => r.clone(),
        };
        format!("{day}, computer {}", self.dir.rsplit('/').next().unwrap_or(""))
    }
}

fn dirs(path: &str) -> Vec<String> {
    vfs::with(|v| v.list(path)).map(|l| l.into_iter().filter(|e| e.is_dir).map(|e| e.name).collect()).unwrap_or_default()
}

/// Le copie che si trovano in questi posti, dalla piu' recente.
pub fn points(places: &[String]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for p in places {
        for id in dirs(&root(p)) {
            let dir = format!("{}/{id}", root(p));
            for run in dirs(&dir) {
                let Ok((n, dev)) = vfs::with(|v| v.open_extents(&format!("{dir}/{run}/{INDEX}"))) else { continue };
                let mut b = vec![0u8; 512];
                if n >= 512 && dev.read(0, &mut b).is_ok() {
                    if let Ok((salt, _)) = header(&b) {
                        out.push(Point { dir: dir.clone(), run, locked: !salt.is_empty() });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| b.run.cmp(&a.run));
    out.dedup();
    out
}

/// Dove cercare: i dischi collegati, il posto scelto e la cartella aperta in Esplora.
pub fn places(open: &str) -> Vec<String> {
    let mut l: Vec<String> = esterni::infos().into_iter().map(|d| format!("/esterni/{}", d.name)).collect();
    for p in [config().place, open.to_string()] {
        if !p.is_empty() && !l.contains(&p) && ["/rete/", "/condivise/", "/esterni/"].iter().any(|r| p.starts_with(r)) {
            l.push(p);
        }
    }
    l
}

/// Una copia aperta in lettura.
struct Reader {
    dir: String,
    index: Index,
    key: Option<[u8; 32]>,
    open: BTreeMap<(u16, u32), (u64, Arc<dyn BlockDev>)>,
}

impl Reader {
    /// `key`: quella delle impostazioni; altrimenti si ricava dalla password.
    fn new(p: &Point, password: &str) -> R<Reader> {
        let raw = vfs::with(|v| v.read(&format!("{}/{}/{INDEX}", p.dir, p.run)))?;
        let (salt, _) = header(&raw)?;
        let key = match config().key {
            _ if salt.is_empty() => None,
            Some((s, k)) if s == salt => Some(k),
            _ if password.is_empty() => return Err(PASSWORD),
            _ => Some(utenti::stretch(&salt, password)),
        };
        Ok(Reader { dir: p.dir.clone(), index: Index::decode(&raw, key.as_ref())?, key, open: BTreeMap::new() })
    }

    fn pack(&mut self, run: u16, pack: u32) -> R<(u64, Arc<dyn BlockDev>)> {
        if let Some(x) = self.open.get(&(run, pack)) {
            return Ok(x.clone());
        }
        let name = self.index.runs.get(run as usize).ok_or(BAD)?;
        let x = vfs::with(|v| v.open_extents(&format!("{}/{name}/{pack:04}.dat", self.dir)))?;
        self.open.insert((run, pack), x.clone());
        Ok(x)
    }

    /// Il contenuto di un pezzo, controllato.
    fn read(&mut self, i: usize) -> R<Vec<u8>> {
        let Piece { sha, loc, .. } = self.index.pieces.get(i).ok_or(BAD)?.clone();
        if loc.len == 0 {
            return Ok(vec![0; CHUNK]);
        }
        let (size, dev) = self.pack(loc.run, loc.pack)?;
        let (from, to) = (loc.off as u64, loc.off as u64 + loc.len as u64);
        if to > size {
            return Err(BAD);
        }
        let mut b = vec![0u8; (to.div_ceil(512) - from / 512) as usize * 512];
        dev.read(from / 512, &mut b)?;
        b.drain(..from as usize % 512);
        b.truncate(loc.len as usize);
        if let Some(k) = &self.key {
            unseal(k, &mut b, BAD)?;
        }
        if loc.lz {
            let mut out = vec![0u8; CHUNK];
            if lz4_flex::block::decompress_into(&b, &mut out).ok() != Some(CHUNK) {
                return Err(BAD);
            }
            b = out;
        }
        if b.len() != CHUNK || Sha256::digest(&b)[..] != sha { Err(BAD) } else { Ok(b) }
    }
}

// ---------------- copia ----------------

struct Save {
    cfg: Config,
    run: String,
    index: Index,
    todo: Vec<(u8, u32)>,
    /// Pezzi gia' fatti prima del loro turno.
    early: BTreeSet<(u8, u32)>,
    total: usize,
    known: BTreeMap<[u8; 32], Loc>,
    pack: Vec<u8>,
    packs: u32,
}

struct Check {
    reader: Reader,
    at: usize,
}

enum Job {
    Save(Save),
    Check(Check),
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(0);

pub fn busy() -> bool {
    JOB.lock().is_some()
}

pub fn progress() -> Option<String> {
    let g = JOB.lock();
    Some(match g.as_ref()? {
        Job::Save(s) => {
            let done = s.total - s.todo.len();
            tf!("Copio il computer: {}%, {} scritti.", "Copying the computer: {}%, {} written.", done * 100 / s.total.max(1), crate::gui::human(s.index.fresh))
        }
        Job::Check(c) => tf!("Controllo la copia: {}%.", "Checking the copy: {}%.", c.at * 100 / c.reader.index.pieces.len().max(1)),
    })
}

pub fn start() -> Result<(), String> {
    if !utenti::current().admin {
        return Err(t("Serve un amministratore.", "An administrator is needed.").into());
    }
    begin()
}

fn begin() -> Result<(), String> {
    let mut cfg = config();
    let pc = cfg.place.strip_prefix("/rete/").and_then(|p| p.split('/').next()).map(String::from);
    // L'accesso salvato e' di chi amministra: gli altri utenti non lo ricevono.
    if let (Some(pc), Some((ip, login)), true) = (&pc, &cfg.net, utenti::current().admin) {
        crate::smb::recall(pc, *ip, login.clone());
    }
    if !vfs::with(|v| v.installed) {
        return Err(t("Si copia solo un computer con Wolmuti OS installato.", "Only a computer with Wolmuti OS installed can be copied.").into());
    }
    if cfg.place.is_empty() {
        return Err(t("Prima scegli dove salvare.", "First choose where to save.").into());
    }
    if busy() {
        return Err(t("C'è già una copia in corso.", "A copy is already running.").into());
    }
    if !vfs::with(|v| v.list(&cfg.place).is_ok()) {
        return Err(tf!("{} non è raggiungibile: collega il disco, oppure apri la cartella in Esplora.", "{} cannot be reached: plug in the disk, or open the folder in the file manager.", cfg.place));
    }
    cfg.net = pc.and_then(|pc| crate::smb::known(&pc)).or(cfg.net.filter(|_| cfg.place.starts_with("/rete/")));
    // Il codice del computer va ricordato, se no la prossima copia ricomincia da capo.
    save_config(cfg.clone()).map_err(err)?;
    match prepare(cfg) {
        Ok(s) => {
            *JOB.lock() = Some(Job::Save(s));
            Ok(())
        }
        Err(e) => {
            istantanea::end();
            Err(err(e))
        }
    }
}

fn prepare(cfg: Config) -> R<Save> {
    let (dir, top) = (cfg.folder(), root(&cfg.place));   // prima di vfs::with, che non si annida
    vfs::with(|v| {
        for d in [top, dir.clone()] {
            if !v.exists(&d) {
                v.mkdir(&d)?;
            }
        }
        Ok::<(), &'static str>(())
    })?;
    let runs = dirs(&dir);
    let mut last = None;
    for r in runs.iter() {
        if vfs::with(|v| v.exists(&format!("{dir}/{r}/{INDEX}"))) {
            last = last.max(Some(r.clone()));
        } else {
            // Una copia interrotta.
            clear(&format!("{dir}/{r}"));
        }
    }
    let d = time::now_local();
    let run = format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second);
    if last.as_ref().is_some_and(|l| *l >= run) {
        return Err("la data del computer e' prima dell'ultima copia: controlla data e ora");
    }
    // I pezzi della copia di prima si riusano, se i loro file ci sono ancora.
    let (mut known, mut names) = (BTreeMap::new(), vec![run.clone()]);
    if let Some(l) = last {
        let p = Point { dir: dir.clone(), run: l, locked: cfg.locked() };
        // Se e' rovinata si ricopia tutto.
        if let Ok(old) = Reader::new(&p, "") {
            known = reusable(&dir, &old.index, &mut names);
        }
    }
    let disk = install::our_disk().ok_or("disco assente")?;
    let devs = install::volumes(&disk).ok_or("disco assente")?;
    crate::store::flush();
    // Con una cartella cifrata aperta conta la partizione vera, non il volume che ci sta dentro.
    let vault = crate::cassaforte::used_map();
    let maps = vfs::with(|v| {
        let all = |d: &Arc<dyn BlockDev>| vec![0xFFu8; (d.sectors() / 8).div_ceil(8) as usize];
        let maps = [
            devs[0].as_ref().map(all),
            Some(v.system.as_ref().ok_or("sistema non montato")?.used_map()?),
            Some(match &vault {
                Some(m) => m.clone(),
                None => v.data.as_ref().ok_or("dati non montati")?.used_map(),
            }),
            devs[3].as_ref().map(all),
        ];
        // Da qui in poi i dischi risultano fermi a questo momento.
        istantanea::begin(maps.iter().zip(&devs).map(|(m, d)| Some(Volume { dev: d.clone()?, used: m.clone()? })).collect());
        Ok::<_, &'static str>(maps)
    })?;
    let mut todo = Vec::new();
    for (i, m) in maps.iter().enumerate() {
        todo.extend(istantanea::chunks(m.as_deref().unwrap_or(&[])).into_iter().map(|c| (i as u8, c)));
    }
    todo.reverse();
    let mbr = block::read_mbr(&disk).ok_or("tabella delle partizioni non valida")?;
    let gpt = mbr[0].kind == 0xEE;
    let index = Index {
        version: install::VERSION.into(),
        time: time::real_s(),
        gpt,
        block: disk.block as u32,
        volumes: core::array::from_fn(|i| devs[i].as_ref().map_or(0, |d| d.sectors())),
        runs: names,
        pieces: Vec::with_capacity(todo.len() + 1),
        fresh: 0,
    };
    vfs::with(|v| v.mkdir(&format!("{dir}/{run}")))?;
    let mut s = Save { cfg, run, index, total: todo.len(), todo, early: BTreeSet::new(), known, pack: Vec::with_capacity(PACK + CHUNK + 64), packs: 0 };
    if !gpt {
        let mut b = vec![0u8; CHUNK];
        ide::read(&disk, 0, &mut b)?;
        s.add(HEAD, 0, b)?;
    }
    Ok(s)
}

/// I pezzi di una copia che si possono riusare. Quelli rimasti in pochi dentro un file grande si
/// riscrivono: cosi', quando le copie vecchie se ne vanno, il file si libera.
fn reusable(dir: &str, old: &Index, names: &mut Vec<String>) -> BTreeMap<[u8; 32], Loc> {
    let mut live: BTreeMap<(u16, u32), u64> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for l in old.pieces.iter().map(|p| p.loc).filter(|l| l.len > 0) {
        if seen.insert((l.run, l.pack, l.off)) {
            *live.entry((l.run, l.pack)).or_default() += l.len as u64;
        }
    }
    let mut size: BTreeMap<(u16, u32), u64> = BTreeMap::new();
    let mut run = vec![0u16; old.runs.len()];
    for (i, r) in old.runs.iter().enumerate() {
        for e in vfs::with(|v| v.list(&format!("{dir}/{r}"))).unwrap_or_default() {
            if let Some(n) = e.name.strip_suffix(".dat").and_then(|n| n.parse().ok()) {
                size.insert((i as u16, n), e.size);
            }
        }
        if live.keys().any(|k| k.0 == i as u16) {
            run[i] = names.len() as u16;
            names.push(r.clone());
        }
    }
    let good = |l: &Loc| size.get(&(l.run, l.pack)).is_some_and(|s| l.off as u64 + l.len as u64 <= *s && live[&(l.run, l.pack)] * 5 >= s * 2);
    old.pieces.iter().filter(|p| p.loc.len > 0 && good(&p.loc)).map(|p| (p.sha, Loc { run: run[p.loc.run as usize], ..p.loc })).collect()
}

/// Toglie una cartella di copia con i suoi file.
fn clear(dir: &str) {
    for e in vfs::with(|v| v.list(dir)).unwrap_or_default().iter().filter(|e| !e.is_dir) {
        let _ = vfs::with(|v| v.remove(&format!("{dir}/{}", e.name)));
    }
    let _ = vfs::with(|v| v.remove(dir));
}

impl Save {
    fn dir(&self) -> String {
        format!("{}/{}", self.cfg.folder(), self.run)
    }

    fn step(&mut self) -> R<bool> {
        let next = match istantanea::urgent() {
            Some((v, c)) => {
                self.early.insert((v as u8, c));
                Some((v as u8, c))
            }
            None => loop {
                match self.todo.pop() {
                    Some(x) if self.early.contains(&x) => continue,
                    x => break x,
                }
            },
        };
        match next {
            Some((v, c)) => {
                let b = istantanea::take(v as usize, c)?;
                self.add(v, c, b)?;
                Ok(false)
            }
            None => {
                istantanea::end();
                self.flush()?;
                let raw = self.index.encode(self.cfg.key.as_ref())?;
                let at = format!("{}/{INDEX}", self.dir());
                vfs::with(|v| v.write(&at, &raw))?;
                // Una copia che non si rilegge non e' una copia.
                if vfs::with(|v| v.read(&at))? != raw {
                    return Err("il disco non ha scritto bene la copia");
                }
                Ok(true)
            }
        }
    }

    fn add(&mut self, volume: u8, at: u32, b: Vec<u8>) -> R<()> {
        let sha: [u8; 32] = Sha256::digest(&b).into();
        let loc = if b.iter().all(|x| *x == 0) {
            Loc { run: 0, pack: 0, off: 0, len: 0, lz: false }
        } else if let Some(l) = self.known.get(&sha) {
            *l
        } else {
            let mut z = vec![0u8; lz4_flex::block::get_maximum_output_size(CHUNK)];
            let n = lz4_flex::block::compress_into(&b, &mut z).map_err(|_| "compressione non riuscita")?;
            let lz = n < CHUNK / 16 * 15;
            z.truncate(n);
            let mut d = if lz { z } else { b };
            if let Some((_, k)) = &self.cfg.key {
                seal(k, &mut d)?;
            }
            if self.pack.len() + d.len() > PACK {
                self.flush()?;
            }
            let l = Loc { run: 0, pack: self.packs, off: self.pack.len() as u32, len: d.len() as u32, lz };
            self.index.fresh += d.len() as u64;
            self.pack.append(&mut d);
            self.known.insert(sha, l);
            l
        };
        self.index.pieces.push(Piece { volume, at, sha, loc });
        Ok(())
    }

    fn flush(&mut self) -> R<()> {
        if !self.pack.is_empty() {
            let at = format!("{}/{:04}.dat", self.dir(), self.packs);
            vfs::with(|v| v.write(&at, &self.pack))?;
            self.pack.clear();
            self.packs += 1;
        }
        Ok(())
    }
}

/// Toglie le copie oltre il numero scelto e i file che non servono piu' a nessuna.
fn expire(cfg: &Config) {
    let dir = cfg.folder();
    let mut runs = dirs(&dir);
    runs.sort_by(|a, b| b.cmp(a));
    let mut used: BTreeSet<(String, u32)> = BTreeSet::new();
    let mut old = Vec::new();
    let mut n = 0;
    for r in &runs {
        if !vfs::with(|v| v.exists(&format!("{dir}/{r}/{INDEX}"))) {
            continue;
        }
        n += 1;
        if n > cfg.keep {
            old.push(r);
            continue;
        }
        // Se una non si legge non si sa che cosa le serve: non si toglie niente.
        let Ok(x) = Reader::new(&Point { dir: dir.clone(), run: r.clone(), locked: cfg.locked() }, "") else { return };
        used.extend(x.index.pieces.iter().filter(|p| p.loc.len > 0).map(|p| (p.loc.run, p.loc.pack)).collect::<BTreeSet<_>>().into_iter().map(|(r, k)| (x.index.runs[r as usize].clone(), k)));
    }
    for r in &old {
        let _ = vfs::with(|v| v.remove(&format!("{dir}/{r}/{INDEX}")));
    }
    for r in &runs {
        let at = format!("{dir}/{r}");
        let l = vfs::with(|v| v.list(&at)).unwrap_or_default();
        let gone: Vec<_> = l.iter().filter(|e| e.name.strip_suffix(".dat").and_then(|n| n.parse().ok()).is_some_and(|n| !used.contains(&(r.clone(), n)))).collect();
        for e in &gone {
            let _ = vfs::with(|v| v.remove(&format!("{at}/{}", e.name)));
        }
        if gone.len() == l.len() {
            let _ = vfs::with(|v| v.remove(&at));
        }
    }
}

/// Rilegge tutta una copia e ne controlla ogni pezzo.
pub fn check(p: &Point, password: &str) -> Result<(), String> {
    if busy() {
        return Err(t("C'è già una copia in corso.", "A copy is already running.").into());
    }
    let reader = Reader::new(p, password).map_err(err)?;
    *JOB.lock() = Some(Job::Check(Check { reader, at: 0 }));
    Ok(())
}

pub fn cancel() {
    let j = JOB.lock().take();
    if let Some(Job::Save(s)) = j {
        istantanea::end();
        clear(&s.dir());
    }
}

/// Dal ciclo principale: un pezzo di lavoro per volta. L'esito, quando e' finito.
pub fn step() -> Option<Result<String, String>> {
    let end = interrupts::uptime_ms() + 25;
    loop {
        let r = match JOB.lock().as_mut()? {
            Job::Save(s) => s.step(),
            Job::Check(c) if c.at < c.reader.index.pieces.len() => {
                let r = c.reader.read(c.at).map(|_| false);
                c.at += 1;
                r
            }
            Job::Check(_) => Ok(true),
        };
        match r {
            Ok(false) if interrupts::uptime_ms() < end => {}
            Ok(false) => return None,
            Err(e) => {
                cancel();
                return Some(Err(err(e)));
            }
            Ok(true) => {
                let j = JOB.lock().take()?;
                return Some(Ok(match j {
                    Job::Check(c) => tf!("La copia del {} è a posto: controllati {} pezzi.", "The copy of {} is fine: {} pieces checked.", when(c.reader.index.time), c.at),
                    Job::Save(s) => {
                        let _ = save_config(Config { last: s.index.time, ..config() });
                        expire(&s.cfg);
                        tf!("Copia del computer fatta: {} in tutto, {} nuovi.", "Computer copy done: {} in all, {} new.", crate::gui::human(s.index.size()), crate::gui::human(s.index.fresh))
                    }
                }));
            }
        }
    }
}

/// Dal ciclo principale: porta avanti il lavoro e lo comincia quando e' ora.
pub fn tick() {
    if busy() {
        static SHOWN: AtomicU64 = AtomicU64::new(0);
        let end = step();
        let now = interrupts::uptime_ms();
        if let Some(r) = end {
            crate::gui::message(r.as_ref().unwrap_or_else(|e| e));
            crate::gui::panel_result(r);
            crate::gui::points_changed();
        } else if now > SHOWN.load(Ordering::Relaxed) {
            SHOWN.store(now + 500, Ordering::Relaxed);
            crate::gui::panel_changed();
        }
        return;
    }
    let now = interrupts::uptime_ms();
    if now < NEXT.load(Ordering::Relaxed) || !crate::gui::session_open() || !vfs::with(|v| v.installed) {
        return;
    }
    NEXT.store(now + 20_000, Ordering::Relaxed);
    let c = config();
    if c.every == 0 || c.place.is_empty() || time::real_s() < c.last + c.every as u64 * 86_400 {
        return;
    }
    if let Some(d) = c.place.strip_prefix("/esterni/") {
        if !esterni::infos().iter().any(|i| Some(i.name.as_str()) == d.split('/').next()) {
            return;
        }
    }
    match begin() {
        Ok(()) => crate::gui::message(&tf!("Copia del computer su {}…", "Copying the computer to {}…", c.place)),
        Err(e) => {
            NEXT.store(now + 30 * 60_000, Ordering::Relaxed);
            crate::serial_log(format_args!("[copia] {}", e));
        }
    }
}

// ---------------- riaprire una copia ----------------

/// I documenti di una copia, visti come un disco di sola lettura.
struct Past {
    reader: Mutex<Reader>,
    at: BTreeMap<u32, usize>,
    cache: Mutex<Vec<(u32, Arc<Vec<u8>>)>>,
    sectors: u64,
}

impl BlockDev for Past {
    fn sectors(&self) -> u64 {
        self.sectors
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        const PER: u64 = CHUNK as u64 / 512;
        let mut o = 0;
        while o < buf.len() {
            let at = lba + o as u64 / 512;
            let (c, skip) = ((at / PER) as u32, (at % PER) as usize * 512);
            let n = (CHUNK - skip).min(buf.len() - o);
            match self.at.get(&c) {
                None => buf[o..o + n].fill(0),
                Some(i) => {
                    let mut l = self.cache.lock();
                    let hit = l.iter().position(|x| x.0 == c);
                    let x = match hit {
                        Some(k) => l.remove(k),
                        None => (c, Arc::new(self.reader.lock().read(*i)?)),
                    };
                    buf[o..o + n].copy_from_slice(&x.1[skip..skip + n]);
                    l.insert(0, x);
                    l.truncate(8);
                }
            }
            o += n;
        }
        Ok(())
    }
    fn write(&self, _lba: u64, _buf: &[u8]) -> R<()> {
        Err("una copia si puo' solo leggere")
    }
}

/// Mostra i documenti di una copia tra i dischi esterni. Restituisce la cartella.
pub fn browse(p: &Point, password: &str) -> Result<String, String> {
    if !utenti::current().admin {
        return Err(t("Serve un amministratore: la copia contiene i documenti di tutti.", "An administrator is needed: the copy contains everyone's documents.").into());
    }
    let mut r = Reader::new(p, password).map_err(err)?;
    let at: BTreeMap<u32, usize> = r.index.pieces.iter().enumerate().filter(|(_, x)| x.volume == 2).map(|(i, x)| (x.at, i)).collect();
    // I file si aprono adesso: chi legge dopo tiene gia' occupato l'elenco dei dischi.
    let need: BTreeSet<(u16, u32)> = at.values().map(|i| r.index.pieces[*i].loc).filter(|l| l.len > 0).map(|l| (l.run, l.pack)).collect();
    for (run, pack) in need {
        r.pack(run, pack).map_err(err)?;
    }
    let d = time::local(r.index.time);
    let name = tf!("Copia {}-{:02}-{:02} {:02}.{:02}", "Copy {}-{:02}-{:02} {:02}.{:02}", d.year, d.month, d.day, d.hour, d.minute);
    let dev = Past { sectors: r.index.volumes[2], reader: Mutex::new(r), at, cache: Mutex::new(Vec::new()) };
    esterni::show_copy(&name, Arc::new(dev)).map_err(err)?;
    Ok(format!("/esterni/{name}"))
}

// ---------------- ripristino su un disco ----------------

struct Restore {
    reader: Reader,
    disk: Drive,
    parts: [MbrPart; 4],
    gpt: bool,
    at: usize,
}

static RESTORE: Mutex<Option<Restore>> = Mutex::new(None);

/// Le partizioni della copia, una dopo l'altra come su un disco intero.
fn layout(x: &Index, gpt: bool) -> ([MbrPart; 4], u64) {
    const MIB: u64 = 2048;
    let mut parts = [MbrPart { kind: 0, start: 0, count: 0 }; 4];
    let mut at = MIB;
    for i in [0, 3, 1, 2] {
        let n = x.volumes[i];
        if n > 0 {
            let kind = [if gpt { 0xEF } else { 0x0E }, 0x7F, 7, 0x7F][i];
            parts[i] = MbrPart { kind, start: at, count: n };
            at = (at + n).next_multiple_of(MIB);
        }
    }
    (parts, at)
}

/// Che cosa contiene una copia: versione, data e spazio che serve, in byte.
pub fn describe(p: &Point, password: &str) -> Result<(String, String, u64), String> {
    let r = Reader::new(p, password).map_err(err)?;
    Ok((r.index.version.clone(), when(r.index.time), layout(&r.index, true).1 * 512))
}

/// Prepara il ripristino su un disco: da qui in poi il suo contenuto si perde.
pub fn restore(p: &Point, password: &str, disk: &Drive) -> Result<(), String> {
    install::usable(disk)?;
    if p.dir.strip_prefix("/esterni/").is_some_and(|d| esterni::names_on(disk.id).iter().any(|n| d.split('/').next() == Some(n))) {
        return Err(t("la copia sta su questo disco: scegline un altro", "the copy is on this disk: choose another one").into());
    }
    let reader = Reader::new(p, password).map_err(err)?;
    let gpt = *install::UEFI.lock();
    let (parts, end) = layout(&reader.index, gpt);
    if [0, 1, 2].iter().any(|i| parts[*i].count == 0) {
        return Err(err(BAD));
    }
    let room = if gpt { disk.sectors - 34 * (disk.block as u64 / 512).max(1) } else { disk.sectors.min(0xFFFF_FFFF) - 34 };
    if parts.iter().any(|p| p.start + p.count > room) {
        return Err(tf!("il disco è troppo piccolo: servono almeno {}", "the disk is too small: at least {} are needed", crate::gui::human(end * 512)));
    }
    if reader.index.block != disk.block as u32 {
        return Err(t("il disco usa blocchi di misura diversa da quello copiato", "the disk uses a different block size from the copied one").into());
    }
    esterni::leave(disk.id);
    *RESTORE.lock() = Some(Restore { reader, disk: disk.clone(), parts, gpt, at: 0 });
    Ok(())
}

/// Un pezzo del ripristino: quanti fatti e quanti in tutto. Con l'ultimo il disco si avvia.
pub fn restore_step() -> R<(u64, u64)> {
    let mut g = RESTORE.lock();
    let r = g.as_mut().ok_or("disco assente")?;
    let total = r.reader.index.pieces.len();
    if r.at == 0 {
        // Finche' non e' finito, il disco non deve sembrare un'installazione buona.
        ide::write(&r.disk, 0, &[0u8; 34 * 512])?;
        ide::write(&r.disk, r.disk.sectors - 34, &[0u8; 34 * 512])?;
        if !r.gpt && !r.reader.index.pieces.iter().any(|p| p.volume == HEAD) {
            // Copiato con UEFI e ripreso con il BIOS: l'avvio viene dal CD.
            let mut b = vec![0u8; CHUNK];
            vfs::with(|v| {
                let c = v.cd.as_ref().ok_or("CD assente")?;
                c.read_part(&c.find("/boot/disco.img").ok_or("immagine assente")?, 0, &mut b)
            })?;
            b[446..512].fill(0);
            ide::write(&r.disk, 0, &b)?;
        }
    }
    for _ in 0..4 {
        let Some(p) = r.reader.index.pieces.get(r.at).cloned() else { break };
        let mut b = r.reader.read(r.at)?;
        let at = p.at as u64 * (CHUNK as u64 / 512);
        if p.volume == HEAD {
            if !r.gpt {
                b[446..512].fill(0);
                ide::write(&r.disk, 0, &b)?;
            }
        } else {
            let part = r.parts[p.volume as usize];
            if p.volume == 0 && p.at == 0 {
                // La FAT dell'avvio ricorda da dove comincia la sua partizione.
                b[28..32].copy_from_slice(&((part.start / (r.disk.block as u64 / 512).max(1)) as u32).to_le_bytes());
            }
            let n = b.len().min((part.count - at) as usize * 512);
            Partition { drive: r.disk.clone(), start: part.start, count: part.count }.write(at, &b[..n])?;
        }
        r.at += 1;
    }
    if r.at == total {
        block::write_table(&r.disk, &r.parts, r.gpt)?;
        install::boot_entry(&r.disk, r.parts[0].start);
        *g = None;
        return Ok((total as u64, total as u64));
    }
    Ok((r.at as u64, total as u64 + 1))
}
