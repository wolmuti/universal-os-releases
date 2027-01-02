//! "Aggiorna ora": cerca versioni nuove, ne controlla la firma e le installa accanto a quella in uso.
//!
//! Un aggiornamento e' un file di testo, `aggiornamento.txt`, con la sua firma Ed25519
//! (`aggiornamento.firma`): elenca versione, dimensione e impronta SHA-256 del sistema e delle
//! applicazioni, che si aggiornano separatamente. Senza una firma valida non si installa nulla, da
//! qualunque parte arrivi: CD, file .iso, cartella, computer in rete o Internet.
//!
//! Il sistema nuovo va nello slot non in uso, le applicazioni nella copia non in uso: la versione
//! precedente resta sul disco.

use crate::block::{BlockDev, Area};
use crate::install::{self, Slots};
use crate::iso9660::Iso;
use crate::lingua::{err, t};
use crate::{http, interrupts, launch, net, tf, ufs, vfs};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use sha2::{Digest, Sha256};
use spin::Mutex;

const HEADER: &str = "UniversalOS aggiornamento 1\n";
/// La firma copre questo testo seguito dal file (lo stesso in tools/firma/firma.c).
const CONTEXT: &[u8] = b"UniversalOS-aggiornamento-v1\n";
const MANIFEST: &str = "aggiornamento.txt";
const SIGNATURE: &str = "aggiornamento.firma";
/// Chiave pubblica di chi pubblica gli aggiornamenti.
const BUILT_IN_KEY: &str = include_str!("../../chiavi/aggiornamenti.pub");
const KEY_FILE: &str = "chiave-aggiornamenti.txt";
const STATE_PATH: &str = "/config/aggiornamento.txt";
/// Facoltativo: un altro indirizzo da cui scaricare (per esempio una copia nella rete locale).
const ADDRESS_PATH: &str = "/config/indirizzo-aggiornamenti.txt";
const WEB: &str = "https://raw.githubusercontent.com/wolmuti/wolmuti-os-releases/main";
const WEB_FILES: &str = "https://github.com/wolmuti/wolmuti-os-releases/releases/download";

const CHUNK: usize = 1 << 20;
/// L'intestazione delle applicazioni si scrive per ultima: una copia interrotta non e' valida.
const HEAD: usize = 64 * 1024;
const MAX_KERNEL: u64 = 64 << 20;

/// L'indirizzo scelto al posto di quello pubblico, se c'e'.
pub fn address() -> Option<String> {
    system_read(ADDRESS_PATH).and_then(|s| s.lines().next().map(|l| String::from(l.trim().trim_end_matches('/')))).filter(|s| s.contains("://"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Search,
    /// Sistema e applicazioni.
    All,
    /// Solo le applicazioni.
    Apps,
    BackSystem,
    BackApps,
    ImportKey,
}

#[derive(Clone, Default)]
pub struct Payload {
    pub version: String,
    file: String,
    bytes: u64,
    sha: [u8; 32],
}

#[derive(Clone, Default)]
pub struct Manifest {
    number: u64,
    pub date: String,
    tag: String,
    pub critical: bool,
    system: Option<Payload>,
    apps: Option<Payload>,
    note: (String, String),
    /// (ultima versione toccata, testo italiano, testo inglese)
    notices: Vec<(String, String, String)>,
}

/// Da dove si leggono i file di un aggiornamento.
#[derive(Clone)]
enum Origin {
    Folder(String),
    Iso(Arc<Iso>, String),
    Web(String),
}

#[derive(Clone)]
pub struct Offer {
    pub m: Manifest,
    from: Origin,
    pub place: String,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Searching,
    Working { what: String, done: u64, total: u64 },
    /// Installato: serve il riavvio.
    Ready,
    Failed(String),
}

pub struct State {
    pub phase: Phase,
    /// Esito per ogni luogo: testo e se c'e' una novita'.
    pub places: [(String, bool); 4],
    pub offer: Option<Offer>,
    pub message: String,
    /// Avvisi di sicurezza dell'ultimo controllo su Internet.
    pub notices: Vec<(String, String, String)>,
    number: u64,
    pub last_check: u64,
    loaded: bool,
}

pub static STATE: Mutex<State> = Mutex::new(State {
    phase: Phase::Idle,
    places: [const { (String::new(), false) }; 4],
    offer: None,
    message: String::new(),
    notices: Vec::new(),
    number: 0,
    last_check: 0,
    loaded: false,
});

static ASKED: Mutex<VecDeque<Ask>> = Mutex::new(VecDeque::new());
static NEXT_DAILY: AtomicU64 = AtomicU64::new(90_000);

/// Il lavoro in corso.
static WORK: Mutex<Option<Work>> = Mutex::new(None);

enum Work {
    Search(usize),
    Copy(Copy),
}

struct Copy {
    offer: Offer,
    todo: VecDeque<bool>, // true = applicazioni
    cur: Option<Current>,
    /// Meta' della partizione delle applicazioni appena scritta.
    half: Option<u64>,
    kernel: Option<char>,
}

struct Current {
    apps: bool,
    p: Payload,
    src: Reader,
    hash: Sha256,
    done: u64,
    /// Il kernel intero, oppure l'inizio delle applicazioni.
    ram: Vec<u8>,
    dest: Option<Area>,
}

enum Reader {
    Dev(Arc<dyn BlockDev>),
    Web { url: String, s: Option<http::Stream>, tries: u32 },
}

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let r = x86_64::instructions::interrupts::without_interrupts(|| f(&mut STATE.lock()));
    crate::gui::update_changed();
    r
}

pub fn ask(a: Ask) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut q = ASKED.lock();
        if !q.contains(&a) {
            q.push_back(a);
        }
    });
}

pub fn busy() -> bool {
    WORK.lock().is_some() || !ASKED.lock().is_empty()
}

/// 0.7.10 viene dopo 0.7.9.
fn number(v: &str) -> [u32; 4] {
    let mut o = [0; 4];
    for (d, p) in o.iter_mut().zip(v.trim().split(['.', '-'])) {
        *d = p.parse().unwrap_or(0);
    }
    o
}
fn newer(a: &str, than: &str) -> bool {
    number(a) > number(than)
}

impl Offer {
    /// Versione del sistema, se e' una novita'.
    pub fn system(&self) -> Option<&Payload> {
        self.m.system.as_ref().filter(|p| newer(&p.version, &running_system()))
    }
    pub fn apps(&self) -> Option<&Payload> {
        self.m.apps.as_ref().filter(|p| newer(&p.version, &running_apps()))
    }
    pub fn note(&self) -> &str {
        t(&self.m.note.0, &self.m.note.1)
    }
}

/// La versione che partira' al prossimo avvio (dopo un aggiornamento non ancora riavviato e' quella nuova).
fn running_system() -> String {
    match install::read_slots() {
        Some(s) => s.version(s.active).into(),
        None => install::VERSION.into(),
    }
}
fn running_apps() -> String {
    let next = install::read_slots().and_then(|s| install::apps_half(s.active).and_then(|i| crate::image::version(&install::half(i)?)));
    next.unwrap_or_else(launch::version_text)
}

// ---------------- firma ----------------

fn hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim().as_bytes();
    let mut o = [0; N];
    if s.len() != N * 2 {
        return None;
    }
    for (i, b) in o.iter_mut().enumerate() {
        *b = u8::from_str_radix(core::str::from_utf8(&s[i * 2..i * 2 + 2]).ok()?, 16).ok()?;
    }
    Some(o)
}

fn system_read(path: &str) -> Option<String> {
    vfs::with(|v| v.system.as_ref().and_then(|f| f.read(path, ufs::ROOT_CRED).ok())).and_then(|d| String::from_utf8(d).ok())
}

fn keys() -> Vec<[u8; 32]> {
    let mut v: Vec<[u8; 32]> = BUILT_IN_KEY.lines().filter_map(hex).collect();
    v.extend(system_read(&format!("/config/{KEY_FILE}")).iter().flat_map(|s| s.lines()).filter_map(hex::<32>));
    v
}

pub fn have_key() -> bool {
    !keys().is_empty()
}

fn verify(text: &[u8], sig: &[u8]) -> Result<(), &'static str> {
    let keys = keys();
    if keys.is_empty() {
        return Err("manca la chiave pubblica: senza non posso controllare la firma");
    }
    let sig: [u8; 64] = core::str::from_utf8(sig).ok().and_then(hex).ok_or("la firma non e' leggibile")?;
    let sig = ed25519_dalek::Signature::from_bytes(&sig);
    let mut all = CONTEXT.to_vec();
    all.extend_from_slice(text);
    let good = keys.iter().filter_map(|k| ed25519_dalek::VerifyingKey::from_bytes(k).ok()).any(|k| k.verify_strict(&all, &sig).is_ok());
    if good { Ok(()) } else { Err("la firma non e' valida: aggiornamento rifiutato") }
}

fn parse(text: &[u8]) -> Result<Manifest, &'static str> {
    const BAD: &str = "il file dell'aggiornamento non e' leggibile";
    let s = core::str::from_utf8(text).map_err(|_| BAD)?.strip_prefix(HEADER).ok_or(BAD)?;
    let mut m = Manifest::default();
    let (mut sys, mut app) = (Payload::default(), Payload::default());
    for line in s.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let (part, field) = match k.split_once('.') {
            // Su ARM64 valgono solo le voci con il suo nome: il nucleo e i programmi per PC li' non partirebbero.
            Some((n, f)) if n == if cfg!(target_arch = "aarch64") { "sistema-arm64" } else { "sistema" } => (&mut sys, f),
            Some((n, f)) if n == if cfg!(target_arch = "aarch64") { "app-arm64" } else { "app" } => (&mut app, f),
            _ => (&mut sys, ""),
        };
        match field {
            "file" if !v.contains(['/', '\\', ':']) && !v.starts_with('.') => part.file = v.into(),
            "byte" => part.bytes = v.parse().map_err(|_| BAD)?,
            "sha256" => part.sha = hex(v).ok_or(BAD)?,
            _ => {}
        }
        match k {
            "numero" => m.number = v.parse().map_err(|_| BAD)?,
            "data" => m.date = v.into(),
            "tag" if v.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)) => m.tag = v.into(),
            "critico" => m.critical = v == "1",
            n if n == if cfg!(target_arch = "aarch64") { "sistema-arm64" } else { "sistema" } => sys.version = v.into(),
            n if n == if cfg!(target_arch = "aarch64") { "app-arm64" } else { "app" } => app.version = v.into(),
            "note.it" => m.note.0 = v.into(),
            "note.en" => m.note.1 = v.into(),
            "avviso" => {
                let mut p = v.splitn(3, '|').map(String::from);
                if let (Some(a), Some(b), Some(c)) = (p.next(), p.next(), p.next()) {
                    m.notices.push((a, b, c));
                }
            }
            _ => {}
        }
    }
    let whole = |p: Payload| (!p.version.is_empty() && !p.file.is_empty() && p.bytes > 0).then_some(p);
    (m.system, m.apps) = (whole(sys), whole(app));
    Ok(m)
}

// ---------------- ricerca ----------------

impl Origin {
    fn small(&self, name: &str) -> Result<Vec<u8>, String> {
        match self {
            Origin::Folder(d) => vfs::with(|v| v.read(&vfs::join(d, name))).map_err(String::from),
            Origin::Iso(i, _) => i.find(name).filter(|e| e.size < 1 << 20).ok_or("file non trovato").and_then(|e| i.read_file(&e)).map_err(String::from),
            Origin::Web(base) => {
                let r = http::get(&format!("{base}/{name}"), &mut |_| {})?;
                if r.status == 200 { Ok(r.body) } else { Err(format!("{} {}", r.status, http::status_text(r.status))) }
            }
        }
    }

    fn open(&self, m: &Manifest, p: &Payload, apps: bool) -> Result<Reader, String> {
        // Sul CD di installazione gli stessi file hanno un nome fisso.
        let names = [p.file.as_str(), if apps { "applicazioni.img" } else { "boot/kernel" }];
        match self {
            Origin::Folder(d) => {
                for n in names {
                    if let Ok((size, dev)) = vfs::with(|v| v.open_extents(&vfs::join(d, n))) {
                        if size == p.bytes {
                            return Ok(Reader::Dev(dev));
                        }
                    }
                }
                Err(String::from("file non trovato"))
            }
            Origin::Iso(i, _) => {
                let e = names.iter().find_map(|n| i.find(n).filter(|e| e.size as u64 == p.bytes)).ok_or("file non trovato")?;
                Ok(Reader::Dev(i.file(&e)))
            }
            Origin::Web(base) => {
                let url = if base == WEB { format!("{WEB_FILES}/{}/{}", m.tag, p.file) } else { format!("{base}/{}", p.file) };
                Ok(Reader::Web { url, s: None, tries: 0 })
            }
        }
    }
}

/// Legge e controlla l'aggiornamento che sta in `o`. None se li' non ce n'e'.
fn look(o: Origin, place: String) -> Result<Option<Offer>, String> {
    let text = match (o.small(MANIFEST), &o) {
        (Ok(t), _) => t,
        (Err(e), Origin::Web(_)) if !e.starts_with("404") => return Err(e),
        _ => return Ok(None),
    };
    let sig = o.small(SIGNATURE).map_err(|_| "l'aggiornamento non e' firmato: rifiutato")?;
    verify(&text, &sig)?;
    let m = parse(&text)?;
    if m.number < state(|s| s.number) {
        return Err(String::from("e' piu' vecchio di un aggiornamento gia' visto: rifiutato"));
    }
    Ok(Some(Offer { m, from: o, place }))
}

/// Un aggiornamento in una cartella, oppure dentro i file .iso che contiene.
fn look_folder(d: &str) -> Result<Option<Offer>, String> {
    let list = vfs::with(|v| v.list(d)).unwrap_or_default();
    let mut best: Result<Option<Offer>, String> = Ok(None);
    if list.iter().any(|e| e.name == MANIFEST) {
        best = better(best, look(Origin::Folder(d.into()), d.into()));
    }
    for e in list.iter().filter(|e| !e.is_dir && e.name.to_ascii_lowercase().ends_with(".iso")).take(20) {
        let path = vfs::join(d, &e.name);
        let iso = vfs::with(|v| v.open_extents(&path)).ok().and_then(|(_, dev)| Iso::open_on(dev));
        if let Some(i) = iso {
            best = better(best, look(Origin::Iso(Arc::new(i), path.clone()), path));
        }
    }
    best
}

/// Tra due ricerche vince la versione piu' nuova; un errore conta solo se non c'e' di meglio.
fn better(a: Result<Option<Offer>, String>, b: Result<Option<Offer>, String>) -> Result<Option<Offer>, String> {
    match (a, b) {
        (Ok(Some(x)), Ok(Some(y))) => Ok(Some(if y.m.number > x.m.number { y } else { x })),
        (x @ Ok(Some(_)), _) => x,
        (_, y @ Ok(Some(_))) => y,
        (x @ Err(_), _) => x,
        (_, y) => y,
    }
}

fn search_place(i: usize) -> Result<Option<Offer>, String> {
    match i {
        0 => {
            if vfs::with(|v| v.cd.is_none()) {
                return Err(t("nessun CD", "no CD").into());
            }
            look(Origin::Folder("/cd".into()), "CD".into())
        }
        1 => ["/dati", "/dati/Scaricati", "/dati/Aggiornamenti"].iter().fold(Ok(None), |b, d| better(b, look_folder(d))),
        2 => {
            let mut best = Ok(None);
            for pc in vfs::with(|v| v.list("/rete")).unwrap_or_default().iter().take(8) {
                let pc = vfs::join("/rete", &pc.name);
                for share in vfs::with(|v| v.list(&pc)).unwrap_or_default().iter().take(12) {
                    best = better(best, look_folder(&vfs::join(&pc, &share.name)));
                }
            }
            best
        }
        _ => {
            if !net::available() {
                return Err(t("nessuna rete", "no network").into());
            }
            look(Origin::Web(address().unwrap_or_else(|| WEB.into())), "Internet".into())
        }
    }
}

fn search_step(i: usize, quiet: bool) {
    let r = search_place(i);
    let now = crate::time::real_s();
    if let (3, Ok(o)) = (i, &r) {
        // Il controllo su Internet aggiorna anche gli avvisi di sicurezza.
        let (n, notices) = o.as_ref().map(|o| (o.m.number, o.m.notices.clone())).unwrap_or_default();
        state(|s| {
            (s.last_check, s.notices) = (now, notices);
            s.number = s.number.max(n);
        });
        save_state();
    }
    let fresh = matches!(&r, Ok(Some(o)) if o.system().is_some() || o.apps().is_some());
    let text = match &r {
        Ok(Some(o)) if fresh => {
            let v = o.system().or(o.apps()).map(|p| p.version.clone()).unwrap_or_default();
            tf!("versione {}", "version {}", v)
        }
        Ok(_) => t("nessuna novità", "nothing new").into(),
        Err(e) => err(e),
    };
    state(|s| {
        s.places[i] = (text, fresh);
        if let (true, Ok(Some(o))) = (fresh, r) {
            if s.offer.as_ref().is_none_or(|b| o.m.number > b.m.number) {
                s.offer = Some(o);
            }
        }
    });
    if quiet && fresh {
        let critical = state(|s| s.offer.as_ref().is_some_and(|o| o.m.critical));
        crate::gui::message(if critical {
            t("C'è un aggiornamento di sicurezza importante: apri Aggiorna ora.", "An important security update is available: open Update now.")
        } else {
            t("C'è una versione nuova: apri Aggiorna ora.", "A new version is available: open Update now.")
        });
    }
}

/// Gli avvisi che riguardano le versioni in uso.
pub fn notices() -> Vec<String> {
    let l = STATE.lock().notices.clone();
    l.iter().filter(|n| !newer(&running_system(), &n.0) || !newer(&running_apps(), &n.0)).map(|n| t(&n.1, &n.2).into()).collect()
}

fn load_state() {
    if state(|s| core::mem::replace(&mut s.loaded, true)) {
        return;
    }
    let text = system_read(STATE_PATH).unwrap_or_default();
    state(|s| {
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k {
                "numero" => s.number = v.parse().unwrap_or(0),
                "controllo" => s.last_check = v.parse().unwrap_or(0),
                "avviso" => {
                    let p: Vec<&str> = v.splitn(3, '|').collect();
                    if let [a, b, c] = p[..] {
                        s.notices.push((a.into(), b.into(), c.into()));
                    }
                }
                _ => {}
            }
        }
    });
}

fn save_state() {
    let text = state(|s| {
        let mut o = format!("numero={}\ncontrollo={}\n", s.number, s.last_check);
        for n in &s.notices {
            o += &format!("avviso={}|{}|{}\n", n.0, n.1, n.2);
        }
        o
    });
    let _ = vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(STATE_PATH, ufs::ROOT_CRED, text.as_bytes()));
}

// ---------------- copia ----------------

impl Reader {
    fn read(&mut self, at: u64, buf: &mut [u8]) -> Result<(), String> {
        match self {
            Reader::Dev(d) => {
                let mut b = vec![0u8; buf.len().div_ceil(2048) * 2048];
                // L'ultimo tratto di un file puo' finire prima di un settore intero del CD.
                let n = b.len().min((d.sectors() * 512 - at) as usize);
                d.read(at / 512, &mut b[..n]).map_err(String::from)?;
                buf.copy_from_slice(&b[..buf.len()]);
                Ok(())
            }
            Reader::Web { url, s, tries } => loop {
                let r = match s {
                    Some(x) => x.read(buf).and_then(|n| if n == buf.len() { Ok(()) } else { Err(String::from("il file e' piu' corto del previsto")) }),
                    None => match http::Stream::open(url, at) {
                        Ok(x) => {
                            *s = Some(x);
                            continue;
                        }
                        Err(e) => Err(e),
                    },
                };
                match r {
                    Ok(()) => {
                        *tries = 0;
                        return Ok(());
                    }
                    // La rete va e viene: si riprende da dove si era arrivati.
                    Err(e) => {
                        (*s, *tries) = (None, *tries + 1);
                        if *tries > 5 {
                            return Err(e);
                        }
                        let t0 = interrupts::uptime_ms();
                        while interrupts::uptime_ms() < t0 + 1500 * *tries as u64 {
                            net::poll();
                            crate::shell::pump_keys();
                            crate::gui::poll();
                            crate::process::relax();
                        }
                    }
                }
            },
        }
    }
}

fn begin(all: bool) -> Result<Work, String> {
    let o = state(|s| s.offer.clone()).ok_or("nessun aggiornamento trovato")?;
    if install::read_slots().is_none() || !vfs::with(|v| v.installed) {
        return Err(String::from("questo sistema non e' installato su disco"));
    }
    let mut todo = VecDeque::new();
    let system = all && o.system().is_some();
    if let Some(p) = o.apps() {
        // Su un disco piccolo c'e' posto per una sola copia: il sistema si aggiorna lo stesso.
        let fits = install::half(1 - launch::current_half().unwrap_or(1)).is_some_and(|d| p.bytes.div_ceil(512) <= d.count);
        if fits || !system {
            todo.push_back(true);
        }
    }
    if system {
        todo.push_back(false);
    }
    if todo.is_empty() {
        return Err(String::from("nessun aggiornamento trovato"));
    }
    Ok(Work::Copy(Copy { offer: o, todo, cur: None, half: None, kernel: None }))
}

impl Copy {
    fn next(&mut self, apps: bool) -> Result<Current, String> {
        let p = if apps { self.offer.m.apps.clone() } else { self.offer.m.system.clone() }.ok_or("file non trovato")?;
        let src = self.offer.from.open(&self.offer.m, &p, apps)?;
        let mut dest = None;
        if apps {
            let i = 1 - launch::current_half().unwrap_or(1);
            let d = install::half(i).ok_or("sul disco manca la partizione delle applicazioni")?;
            if p.bytes.div_ceil(512) > d.count || p.bytes < HEAD as u64 {
                return Err(String::from("la partizione delle applicazioni e' troppo piccola"));
            }
            d.write(0, &[0u8; 4096])?;
            self.half = Some(i);
            dest = Some(d);
        } else if p.bytes > MAX_KERNEL {
            return Err(String::from("il sistema nuovo non entra nello spazio riservato"));
        }
        Ok(Current { apps, p, src, hash: Sha256::new(), done: 0, ram: Vec::new(), dest })
    }

    /// Un pezzo di lavoro. Ok(true) quando tutto e' finito.
    fn step(&mut self) -> Result<bool, String> {
        let Some(c) = &mut self.cur else {
            let Some(apps) = self.todo.pop_front() else {
                self.finish()?;
                return Ok(true);
            };
            let c = self.next(apps)?;
            show_progress(&c);
            self.cur = Some(c);
            return Ok(false);
        };
        if c.done < c.p.bytes {
            let n = (CHUNK as u64).min(c.p.bytes - c.done) as usize;
            let mut b = vec![0u8; n];
            c.src.read(c.done, &mut b)?;
            c.hash.update(&b);
            match &c.dest {
                None => c.ram.extend_from_slice(&b),
                Some(d) => {
                    b.resize(n.div_ceil(512) * 512, 0);
                    let skip = if c.done == 0 { HEAD } else { 0 };
                    if skip > 0 {
                        c.ram = b[..HEAD].to_vec();
                    }
                    d.write((c.done + skip as u64) / 512, &b[skip..])?;
                }
            }
            c.done += n as u64;
            show_progress(c);
            return Ok(false);
        }
        let c = self.cur.take().ok_or("")?;
        if c.hash.finalize()[..] != c.p.sha[..] {
            return Err(String::from("il file scaricato non corrisponde a quello firmato: rifiutato"));
        }
        match &c.dest {
            Some(d) => d.write(0, &c.ram)?,
            None => {
                if !c.ram.starts_with(b"\x7fELF") {
                    return Err(String::from("il sistema nuovo non e' valido"));
                }
                self.kernel = Some(install::write_kernel(&c.ram)?);
            }
        }
        Ok(false)
    }

    fn finish(&mut self) -> Result<(), String> {
        let mut s = install::read_slots().ok_or("questo sistema non e' installato su disco")?;
        let booted = install::booted(&s);
        let used = launch::current_half();
        let target = self.kernel.unwrap_or(s.active);
        if self.kernel.is_some() {
            let v = self.offer.m.system.as_ref().map(|p| p.version.clone()).unwrap_or_default();
            *s.version_mut(target) = v;
            s.active = target;
            // La versione di prima continua a usare le applicazioni di prima.
            *s.half_mut(booted) = used;
        }
        *s.half_mut(target) = self.half.or(used);
        install::write_boot_config(&s)?;
        let n = self.offer.m.number;
        state(|s| s.number = s.number.max(n));
        save_state();
        Ok(())
    }
}

fn show_progress(c: &Current) {
    let what = if c.apps { tf!("Applicazioni {}", "Applications {}", c.p.version) } else { tf!("Sistema {}", "System {}", c.p.version) };
    state(|s| s.phase = Phase::Working { what, done: c.done, total: c.p.bytes });
}

/// Rimette le applicazioni della copia precedente.
fn apps_back() -> Result<String, &'static str> {
    let mut s: Slots = install::read_slots().ok_or("questo sistema non e' installato su disco")?;
    let slot = s.active;
    let now = install::apps_half(slot).or_else(launch::current_half).ok_or("le applicazioni non sono installate")?;
    let other = 1 - now;
    let v = install::half(other).and_then(|d| crate::image::version(&d)).ok_or("non c'e' una copia precedente delle applicazioni")?;
    *s.half_mut(slot) = Some(other);
    install::write_boot_config(&s)?;
    Ok(tf!("Al prossimo avvio userai le applicazioni {}.", "The next start will use applications {}.", v))
}

fn import_key() -> Result<String, &'static str> {
    if vfs::with(|v| v.cred.uid) != 0 {
        return Err("serve l'amministratore: attivalo in Impostazioni, Sicurezza");
    }
    for d in ["/dati", "/dati/Scaricati", "/dati/Documenti"] {
        if let Ok(b) = vfs::with(|v| v.read(&vfs::join(d, KEY_FILE))) {
            let k = core::str::from_utf8(&b).ok().and_then(|s| s.lines().find_map(hex::<32>)).ok_or("il file non contiene una chiave pubblica")?;
            ed25519_dalek::VerifyingKey::from_bytes(&k).map_err(|_| "il file non contiene una chiave pubblica")?;
            let text: String = k.iter().map(|b| format!("{b:02x}")).collect::<String>() + "\n";
            vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&format!("/config/{KEY_FILE}"), ufs::ROOT_CRED, text.as_bytes()))?;
            return Ok(tf!("Chiave pubblica aggiunta: {}…", "Public key added: {}…", &text[..16]));
        }
    }
    Err("metti il file chiave-aggiornamenti.txt in Dati e riprova")
}

/// Un passo di lavoro, dal ciclo principale. Dice se c'e' ancora da fare.
pub fn tick() -> bool {
    load_state();
    let w = WORK.lock().take();
    let next = match w {
        Some(Work::Search(i)) => {
            search_step(i, false);
            if i < 3 {
                Some(Work::Search(i + 1))
            } else {
                state(|s| s.phase = Phase::Idle);
                None
            }
        }
        Some(Work::Copy(mut c)) => match c.step() {
            Ok(false) => Some(Work::Copy(c)),
            Ok(true) => {
                state(|s| (s.phase, s.offer) = (Phase::Ready, None));
                None
            }
            Err(e) => {
                state(|s| s.phase = Phase::Failed(err(&e)));
                None
            }
        },
        None => start_next(),
    };
    let more = next.is_some();
    *WORK.lock() = next;
    more
}

fn start_next() -> Option<Work> {
    let a = x86_64::instructions::interrupts::without_interrupts(|| ASKED.lock().pop_front());
    let done = |r: Result<String, &str>| {
        state(|s| s.message = r.unwrap_or_else(|e| tf!("Non riuscito: {}", "Failed: {}", err(e))));
        None
    };
    match a {
        Some(Ask::Search) => {
            state(|s| {
                (s.phase, s.offer) = (Phase::Searching, None);
                s.message.clear();
                s.places.iter_mut().for_each(|p| *p = (String::new(), false));
            });
            Some(Work::Search(0))
        }
        Some(a @ (Ask::All | Ask::Apps)) => match begin(a == Ask::All) {
            Ok(w) => {
                state(|s| s.message.clear());
                Some(w)
            }
            Err(e) => done(Err(&e)),
        },
        Some(Ask::BackSystem) => done(install::rollback()),
        Some(Ask::BackApps) => done(apps_back()),
        Some(Ask::ImportKey) => done(import_key()),
        None => {
            // Una volta al giorno, in silenzio.
            let now = interrupts::uptime_ms();
            if now > NEXT_DAILY.load(Ordering::Relaxed) {
                NEXT_DAILY.store(now + 30 * 60_000, Ordering::Relaxed);
                let last = state(|s| s.last_check);
                if crate::settings::SETTINGS.lock().daily && have_key() && net::configured() && crate::time::real_s().abs_diff(last) > 86_400 {
                    search_step(3, true);
                }
            }
            None
        }
    }
}

