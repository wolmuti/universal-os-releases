//! Wolmuti AI dal lato del sistema: chiede un comando al programma `wolmuti-ia` (cartella ia/), lo
//! controlla e lo scrive nella riga del Terminale o nella finestra Wolmuti AI. Non lo esegue mai da
//! solo: l'Invio, o il pulsante Esegui, resta a chi usa il computer. Qui si prende anche il modello,
//! dal CD o da Internet, quando sul disco non c'e'.

use crate::console::{ACCENT, DIM, FG, WARN};
use crate::file::{File, FileKind, O_WRONLY};
use crate::lingua::t;
use crate::print::set_color;
use crate::smp::with_bkl;
use crate::{kprint, kprintln, say, tf, vfs};
use alloc::string::{String, ToString};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use crate::ufs::{Ufs, ROOT_CRED};
use sha2::{Digest, Sha256};
use spin::Mutex;

const PROGRAM: &str = "/usr/local/bin/wolmuti-ia";
/// Pagine libere che servono per caricare il modello (1,3 GiB): con meno il sistema va avanti senza AI.
const NEED: u64 = (1300 << 20) / 4096;
/// Lo stesso per il modello piu' capace (2,8 GiB).
const NEED_BIG: u64 = (2800 << 20) / 4096;
/// Comandi che l'AI non puo' proporre (oltre a quelli tecnici). Lo stesso elenco sta in ia/src/aiuto.rs.
const NEVER: [&str; 16] = ["rm", "linux", "admin", "permessi", "cambiaslot", "versioni", "installa", "esegui", "programmi", "pacchetti", "manuale", "aiuto", "impronta", "risolvi", "ia", "spiega"];
/// Comandi con file che devono gia' esserci: (nome, quante parole sono file).
const FILES: [(&str, usize); 10] = [("ls", 1), ("cd", 1), ("cat", 1), ("copia", 2), ("sposta", 2), ("rinomina", 1), ("cestina", 1), ("apri", 1), ("modifica", 1), ("stampa", 1)];
// lingue
const FOLDERS: [(&str, &str); 6] = [("Documenti", "Documents"), ("Scrivania", "Desktop"), ("Scaricati", "Downloads"), ("Immagini", "Pictures"), ("Musica", "Music"), ("Video", "Videos")];

fn model() -> bool {
    ["/sistema/ia/modello.gguf", "/cd/ia/modello.gguf"].iter().any(|p| vfs::with(|v| v.entry(p)).is_ok())
}

/// Che cosa ha capito Wolmuti AI.
pub enum Answer {
    /// Riga da eseguire e che cosa fa.
    Command(String, &'static str),
    /// Un problema che il sistema sa controllare: indice in `diagnosi::NAMES`.
    Problem(usize),
    Nothing,
}

/// Il programma c'e' e il modello pure?
pub fn here() -> bool {
    model() && with_bkl(|| crate::fs::lookup(PROGRAM)).is_some()
}

/// Capisce una richiesta; `live` riceve l'avanzamento.
pub fn understand(text: &str, cwd: &str, live: &mut dyn FnMut(&str)) -> Result<Answer, String> {
    let r = run("comando", text, live)?;
    if r.is_empty() {
        return Ok(Answer::Nothing);
    }
    if let Some(i) = crate::diagnosi::NAMES.iter().position(|n| n.0 == r || n.1 == r) {
        return Ok(Answer::Problem(i));
    }
    let (c, what) = check(&r).ok_or(t("La risposta non è un comando permesso.", "The answer is not an allowed command."))?;
    Ok(Answer::Command(resolve(&c, cwd), what))
}

/// I lavori su un testo, nell'ordine di `subito::Now::Text`: nome per il programma e lingua in cui gli si
/// danno le istruzioni (per tradurre, quella di arrivo: il modello sbaglia meno).
pub const JOBS: [(&str, Option<&str>); 6] = [("riassumi", None), ("inglese", None), ("Italiano", Some("it")), ("Francese", Some("fr")), ("Portoghese", Some("pt")), ("Spagnolo", Some("es"))];

/// Riassume un testo o lo traduce: `job` e' la posizione in `JOBS`.
pub fn write(job: usize, text: &str, live: &mut dyn FnMut(&str)) -> Result<String, String> {
    let (name, lang) = JOBS[job.min(JOBS.len() - 1)];
    let r = run_in(name, lang.unwrap_or(crate::lingua::short()), text, live)?;
    if r.is_empty() { Err(t("Non ho trovato niente da scrivere.", "I found nothing to write.").into()) } else { Ok(r) }
}

/// Il comando `ia`. Restituisce la riga da scrivere nel Terminale, se c'e'.
pub fn ask(arg: &str, cwd: &str) -> Option<String> {
    if !here() {
        warn(t("Wolmuti AI non c'è ancora: aprila dal pulsante in basso per scaricarla.", "Wolmuti AI is not here yet: open it from the button at the bottom to download it."));
        return None;
    }
    let (c, what) = match understand(arg, cwd, &mut |s| kprint!("{}", s)) {
        Ok(Answer::Command(c, what)) => (c, what),
        Ok(Answer::Problem(i)) => {
            say!("Controllo nella finestra Wolmuti AI.", "Checking in the Wolmuti AI window.");
            crate::gui::assistant_problem(arg, i);
            return None;
        }
        Ok(Answer::Nothing) => {
            say!("Non ho un comando per questo. So usare i file, i programmi, la rete e le impostazioni di base.", "I have no command for that. I can use files, programs, the network and basic settings.");
            return None;
        }
        Err(e) => {
            warn(&e);
            return None;
        }
    };
    set_color(ACCENT);
    kprint!("{}", t("Wolmuti AI propone: ", "Wolmuti AI suggests: "));
    set_color(FG);
    kprintln!("{}", what);
    set_color(DIM);
    say!("Controlla e premi Invio, oppure correggi o cancella.", "Check it and press Enter, or change or delete it.");
    set_color(FG);
    Some(c)
}

/// Il modello e' gia' in memoria da una domanda di poco fa?
fn loaded() -> bool {
    crate::process::list().iter().any(|p| p.name.starts_with("wolmuti-ia") && p.mem_kb > 500_000)
}

fn warn(s: &str) {
    set_color(WARN);
    kprintln!("{}", s);
    set_color(FG);
}

/// Avvia il programma e raccoglie la risposta, cioe' quello che segue il byte 1; il resto
/// (avanzamento ed errori) va subito a `show`.
fn run(job: &str, text: &str, show: &mut dyn FnMut(&str)) -> Result<String, String> {
    run_in(job, crate::lingua::short(), text, show)
}

fn run_in(job: &str, lang: &str, text: &str, show: &mut dyn FnMut(&str)) -> Result<String, String> {
    let big = big();
    let free = crate::memory::free_pages() + (crate::fs::cached_pages() as u64);
    if !loaded() && big && free < NEED_BIG {
        return Err(t("Memoria libera insufficiente per il modello più capace: ne servono 2,8 GB. Chiudi qualche programma, oppure torna al modello piccolo.", "Not enough free memory for the more capable model: it needs 2.8 GB. Close some programs, or go back to the small model.").to_string());
    }
    if !loaded() && free < NEED {
        return Err(t("Memoria libera insufficiente per Wolmuti AI: ne servono 1,3 GB.", "Not enough free memory for Wolmuti AI: it needs 1.3 GB.").to_string());
    }
    let p = crate::pipe::Pipe::new();
    let out = with_bkl(|| {
        *p.readers.g() += 1;
        File::new(FileKind::PipeW(p.clone()), O_WRONLY)
    });
    let env: &[&str] = if big { &["WOLMUTI_IA_MODELLO=grande"] } else { &[] };
    let pid = crate::launch::start(&[PROGRAM, job, lang, text], "/", Some(out), None, env, crate::utenti::uid())?;
    let mut answer: Option<Vec<u8>> = None;
    let mut live: Vec<u8> = Vec::new();
    let mut halted = false;
    loop {
        let end = crate::launch::exit_code(pid);
        let new: Vec<u8> = with_bkl(|| {
            let v = p.buf.g().drain(..).collect();
            p.wq.wake_all();
            v
        });
        let fresh = !new.is_empty();
        for b in new {
            match &mut answer {
                Some(a) => a.push(b),
                None if b == 1 => answer = Some(Vec::new()),
                None => live.push(b),
            }
        }
        // Un testo lungo si vede mentre nasce.
        if let (true, Some(a)) = (job != "comando" && fresh, &answer) {
            let s = String::from_utf8_lossy(a);
            let n = s.chars().count();
            show(&alloc::format!("\n{}{}", if n > 44 { "…" } else { "" }, s.chars().skip(n.saturating_sub(44)).map(|c| if c.is_control() { ' ' } else { c }).collect::<String>()));
        }
        // Una lettera accentata puo' essere arrivata a meta'.
        let n = match core::str::from_utf8(&live) {
            Ok(_) => live.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => live.len(),
        };
        if n > 0 {
            show(&String::from_utf8_lossy(&live[..n]));
            live.drain(..n);
        }
        if let Some(c) = end {
            with_bkl(|| *p.readers.g() -= 1);
            if halted {
                return Err(t("Interrotto.", "Stopped.").into());
            }
            let s = String::from_utf8_lossy(&answer.unwrap_or_default()).trim().to_string();
            // Le istruzioni del modello (aiuto.rs, legate a modello.stato) hanno ancora il nome vecchio.
            let s = if text.contains("Universal OS") { s } else { s.replace("Universal OS", "Wolmuti OS") };
            return if c == 0 { Ok(s) } else { Err(tf!("Wolmuti AI si è fermata (codice {}).", "Wolmuti AI stopped (code {}).", c >> 8)) };
        }
        if crate::shell::stopped() {
            show("^C\n");
            crate::process::kill_group(pid);
            halted = true;
        }
        crate::shell::pulse();
    }
}

/// Il comando e' nell'elenco e non contiene niente che la shell legga in altro modo?
/// Restituisce anche la sua spiegazione.
fn check(r: &str) -> Option<(String, &'static str)> {
    let name = crate::comandi::canonical(r.split(' ').next()?)?;
    let ok = !NEVER.contains(&name) && r.len() < 400 && !r.chars().any(|c| c.is_control() || "|<>&;`$[]{}\\".contains(c));
    ok.then_some(())?;
    Some((r.to_string(), crate::comandi::summary(name)?))
}

/// Trova i file indicati solo per nome nelle cartelle dell'utente, e la chiavetta se ce n'e' una sola.
fn resolve(c: &str, cwd: &str) -> String {
    let mut w: Vec<String> = c.split(' ').map(|s| s.to_string()).collect();
    let name = crate::comandi::canonical(&w[0]).unwrap_or("");
    let stick = || {
        let l = crate::esterni::list("/").unwrap_or_default();
        (l.len() == 1).then(|| l[0].name.clone())
    };
    let is_stick = |s: &str| ["chiavetta", "usb", "stick", "pendrive"].contains(&s.to_lowercase().as_str());
    if matches!(name, "copia" | "sposta") && w.len() > 2 && is_stick(&w[w.len() - 1]) {
        if let Some(s) = stick() {
            w.truncate(2);
            w.push(quote(alloc::format!("/esterni/{s}")));
        }
    }
    if name == "espelli" && w.len() == 2 && is_stick(&w[1]) {
        if let Some(s) = stick() {
            w[1] = s;
        }
    }
    let n = FILES.iter().find(|f| f.0 == name).map_or(0, |f| f.1);
    for x in w.iter_mut().skip(1).take(n) {
        if x.contains('/') || x.contains(['"', '\'']) {
            continue;
        }
        // Le cartelle dell'utente anche con il nome che si vede: "Documents", "Imagens", "Descargas".
        if let Some(f) = FOLDERS.iter().find(|f| [f.0, f.1, t(f.0, f.1)].iter().any(|n| crate::subito::words(n) == crate::subito::words(x))) {
            *x = alloc::format!("/dati/{}", f.0);
            continue;
        }
        let there = |p: &str| vfs::with(|v| v.entry(p)).is_ok();
        if there(&crate::comandi::absolute(cwd, x)) {
            continue;
        }
        let places = core::iter::once(alloc::format!("/dati/{x}")).chain(FOLDERS.iter().map(|f| alloc::format!("/dati/{}/{x}", f.0)));
        if let Some(p) = places.into_iter().find(|p| there(p)) {
            *x = p;
        }
    }
    w.join(" ")
}

fn quote(s: String) -> String {
    if s.contains(' ') { alloc::format!("\"{s}\"") } else { s }
}

// ---------------- il modello sul disco ----------------

/// Nome, misura e impronta dei file, scritti da tools/mkia.py.
const FILES_IA: &str = include_str!("ia.txt");
/// Il modello non cambia a ogni versione: resta quello pubblicato con la 1.2.0.
const WEB: &str = "https://github.com/wolmuti/wolmuti-os-releases/releases/download/v1.2.0";
const PIECE: usize = 1 << 20;
/// Quanto deve restare libero dopo averlo copiato.
const SPARE: u64 = 1 << 30;

enum Source {
    Cd(crate::iso9660::Entry),
    Web { stream: Option<crate::http::Stream>, tries: u32, wait: u64 },
}

struct One {
    name: &'static str,
    size: u64,
    sha: &'static str,
}

struct Current {
    f: One,
    from: Source,
    hash: Sha256,
    blocks: Vec<u64>,
    at: u64,
}

/// La copia del modello in /sistema/ia, un pezzo per volta.
pub struct Fetch {
    /// Il disco appena installato; senza, quello in uso.
    fs: Option<Ufs>,
    web: bool,
    /// Da dove si scarica.
    base: &'static str,
    todo: VecDeque<One>,
    cur: Option<Current>,
    done: u64,
    total: u64,
}

fn files() -> impl Iterator<Item = One> {
    FILES_IA.lines().filter_map(|l| {
        let mut p = l.split(' ');
        Some(One { name: p.next()?, size: p.next()?.parse().ok()?, sha: p.next()? })
    })
}

fn on_cd(f: &One) -> Option<crate::iso9660::Entry> {
    vfs::with(|v| v.cd.as_ref().and_then(|c| c.find(&format!("/ia/{}", f.name)))).filter(|e| e.size as u64 == f.size)
}

impl Fetch {
    /// Dal CD, se li' c'e' e il posto basta.
    pub fn from_cd(fs: Option<Ufs>) -> Option<Fetch> {
        files().all(|f| on_cd(&f).is_some()).then(|| Self::new(fs, false).ok()).flatten()
    }

    fn new(fs: Option<Ufs>, web: bool) -> Result<Fetch, String> {
        let mut f = Fetch { fs, web, base: WEB, todo: files().collect(), cur: None, done: 0, total: 0 };
        // Quello che c'e' gia' non si riscrive: lo stato invece cambia a ogni versione.
        let there = f.disk(|u| Ok(u.stat("/ia/modello.gguf", ROOT_CRED).map(|n| n.size).unwrap_or(0)))?;
        if f.todo.front().is_some_and(|g| g.size == there) {
            f.todo.pop_front();
        }
        f.total = f.todo.iter().map(|o| o.size).sum();
        let (all, used) = f.disk(|u| u.usage())?;
        if all - used < f.total + SPARE {
            return Err(tf!("Sul disco di sistema servono {} MB liberi, ce ne sono {}.", "The system disk needs {} MB free, it has {}.", (f.total + SPARE) >> 20, (all - used) >> 20));
        }
        f.disk(|u| {
            let _ = u.mkdir("/ia", ROOT_CRED, 0o755);
            Ok(())
        })?;
        Ok(f)
    }

    /// Solo il modello piu' capace, sempre da Internet.
    fn bigger() -> Result<Fetch, String> {
        let mut f = Fetch { fs: None, web: true, base: WEB_BIG, todo: [BIG].into(), cur: None, done: 0, total: BIG.size };
        let (all, used) = f.disk(|u| u.usage())?;
        if all - used < f.total + SPARE {
            return Err(tf!("Sul disco di sistema servono {} MB liberi, ce ne sono {}.", "The system disk needs {} MB free, it has {}.", (f.total + SPARE) >> 20, (all - used) >> 20));
        }
        Ok(f)
    }

    fn disk<T>(&mut self, f: impl FnOnce(&mut Ufs) -> Result<T, &'static str>) -> Result<T, String> {
        match &mut self.fs {
            Some(u) => f(u),
            None => vfs::with(|v| f(v.system.as_mut().ok_or("sistema non montato")?)),
        }
        .map_err(crate::lingua::err)
    }

    pub fn done(&self) -> u64 {
        self.done
    }
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Un pezzo di lavoro; true quando e' tutto a posto.
    pub fn step(&mut self) -> Result<bool, String> {
        let r = self.work();
        if r.is_err() {
            self.cancel();
        }
        r
    }

    pub fn cancel(&mut self) {
        self.cur = None;
        let _ = self.disk(|u| {
            u.forsake();
            Ok(())
        });
    }

    fn work(&mut self) -> Result<bool, String> {
        let Some(mut c) = self.cur.take() else {
            let Some(f) = self.todo.pop_front() else { return Ok(true) };
            let from = if self.web { Source::Web { stream: None, tries: 0, wait: 0 } } else { Source::Cd(on_cd(&f).ok_or("CD assente")?) };
            let blocks = self.disk(|u| u.reserve(f.size))?;
            self.cur = Some(Current { f, from, hash: Sha256::new(), blocks, at: 0 });
            return Ok(false);
        };
        if c.at < c.f.size {
            let n = (PIECE as u64).min(c.f.size - c.at) as usize;
            let mut b = vec![0u8; n.next_multiple_of(2048)];
            match &mut c.from {
                Source::Cd(e) => vfs::with(|v| v.cd.as_ref().ok_or("CD assente")?.read_part(e, c.at, &mut b)).map_err(crate::lingua::err)?,
                Source::Web { stream, tries, wait } => {
                    if crate::interrupts::uptime_ms() < *wait {
                        self.cur = Some(c);
                        return Ok(false);
                    }
                    let r = match stream {
                        Some(s) => s.read(&mut b[..n]).and_then(|k| if k == n { Ok(true) } else { Err("il file e' piu' corto del previsto".into()) }),
                        None => crate::http::Stream::open(&format!("{}/{}", crate::aggiorna::address().as_deref().unwrap_or(self.base), c.f.name), c.at).map(|s| {
                            *stream = Some(s);
                            false
                        }),
                    };
                    match r {
                        Ok(true) => *tries = 0,
                        Ok(false) => {
                            self.cur = Some(c);
                            return Ok(false);
                        }
                        // La rete va e viene: si riprende da dove si era arrivati.
                        Err(e) => {
                            (*stream, *tries) = (None, *tries + 1);
                            if *tries > 6 {
                                return Err(crate::lingua::err(&e));
                            }
                            *wait = crate::interrupts::uptime_ms() + 2000 * *tries as u64;
                            self.cur = Some(c);
                            return Ok(false);
                        }
                    }
                }
            }
            c.hash.update(&b[..n]);
            self.disk(|u| u.write_reserved(&c.blocks, c.at, &b[..n]))?;
            c.at += n as u64;
            self.done += n as u64;
            self.cur = Some(c);
            return Ok(false);
        }
        let h: String = c.hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if h != c.f.sha {
            return Err(t("Il file non è quello pubblicato: rifiutato.", "The file is not the published one: refused.").into());
        }
        self.disk(|u| u.settle(&format!("/ia/{}", c.f.name), ROOT_CRED, c.f.size, c.blocks))?;
        Ok(false)
    }
}

// ---------------- il modello piu' capace, a scelta ----------------

/// Qwen3.5 da 2 miliardi di parametri, pesi a 8 bit (Docker Hub ai/qwen3.5, etichetta 2b-q8_0), licenza Apache 2.0.
const BIG: One = One { name: "modello-grande.gguf", size: 2_012_012_800, sha: "1b04acba824817554f4ce23639bc8495ff70453b8fcb047900c731521021f2c1" };
/// Si pubblica con la 2.0.0.
const WEB_BIG: &str = "https://github.com/wolmuti/wolmuti-os-releases/releases/download/v2.0.0";
const CHOICE: &str = "/config/ia.txt";
/// La scelta letta dal disco: 0 da leggere, 1 piccolo, 2 piu' capace.
static CHOSEN: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// Lo scaricamento in corso e' quello del modello piu' capace.
static BIGGER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Il modello piu' capace e' sul disco?
pub fn big_here() -> bool {
    ["/sistema/ia/modello-grande.gguf", "/cd/ia/modello-grande.gguf"].iter().any(|p| vfs::with(|v| v.entry(p)).is_ok_and(|e| e.size == BIG.size))
}

/// Si usa il modello piu' capace?
pub fn big() -> bool {
    use core::sync::atomic::Ordering::Relaxed;
    if CHOSEN.load(Relaxed) == 0 {
        let raw = vfs::with(|v| v.system.as_ref().and_then(|s| s.read(CHOICE, ROOT_CRED).ok())).unwrap_or_default();
        CHOSEN.store(if raw.starts_with(b"modello=grande") { 2 } else { 1 }, Relaxed);
    }
    CHOSEN.load(Relaxed) == 2 && big_here()
}

/// Megabyte da scaricare per il modello piu' capace.
pub fn big_mb() -> u64 {
    BIG.size >> 20
}

/// Sceglie il modello; quello in memoria si spegne, cosi' la prossima richiesta usa l'altro.
pub fn set_big(on: bool) -> Result<(), &'static str> {
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(CHOICE, ROOT_CRED, if on { b"modello=grande\n" } else { b"modello=piccolo\n" }))?;
    CHOSEN.store(if on { 2 } else { 1 }, core::sync::atomic::Ordering::Relaxed);
    for p in crate::process::list().iter().filter(|p| p.name.starts_with("wolmuti-ia")) {
        crate::process::kill_group(p.pid);
    }
    Ok(())
}

pub fn fetch_big() -> Result<(), String> {
    if !vfs::with(|v| v.installed) {
        return Err(t("Il modello più capace si può scaricare solo dopo aver installato il sistema sul disco.", "The more capable model can be downloaded only after installing the system on the disk.").into());
    }
    let f = Fetch::bigger()?;
    STOP.store(false, core::sync::atomic::Ordering::Relaxed);
    BIGGER.store(true, core::sync::atomic::Ordering::Relaxed);
    *FETCH.lock() = Some(f);
    Ok(())
}

/// Toglie dal disco il modello piu' capace e torna al piccolo.
pub fn drop_big() -> Result<(), &'static str> {
    set_big(false)?;
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.remove("/ia/modello-grande.gguf", ROOT_CRED))
}

static FETCH: Mutex<Option<Fetch>> = Mutex::new(None);
static STOP: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Quanti MB da copiare; None se il sistema non e' installato (dal CD il modello si usa da li').
pub fn missing() -> Option<u64> {
    (vfs::with(|v| v.installed) && !model()).then(|| files().map(|f| f.size).sum::<u64>() >> 20)
}

pub fn fetch() -> Result<(), String> {
    let f = match Fetch::from_cd(None) {
        Some(f) => f,
        None => Fetch::new(None, true)?,
    };
    BIGGER.store(false, core::sync::atomic::Ordering::Relaxed);
    STOP.store(false, core::sync::atomic::Ordering::Relaxed);
    *FETCH.lock() = Some(f);
    Ok(())
}

pub fn stop_fetch() {
    STOP.store(true, core::sync::atomic::Ordering::Relaxed);
}

/// Dal ciclo principale: porta avanti la copia e dice alla finestra a che punto e'.
pub fn tick() {
    let Some(mut f) = FETCH.try_lock().and_then(|mut l| l.take()) else { return };
    if STOP.swap(false, core::sync::atomic::Ordering::Relaxed) {
        f.cancel();
        return crate::gui::assistant_fetched(Some(Err(t("Interrotto.", "Stopped.").into())), 0, 0);
    }
    match f.step() {
        Ok(false) => {
            crate::gui::assistant_fetched(None, f.done >> 20, f.total >> 20);
            *FETCH.lock() = Some(f);
        }
        r => {
            // Scaricato il modello piu' capace, lo si usa subito.
            if r.is_ok() && BIGGER.swap(false, core::sync::atomic::Ordering::Relaxed) {
                let _ = set_big(true);
            }
            crate::gui::assistant_fetched(Some(r.map(|_| ())), 0, 0)
        }
    }
}
