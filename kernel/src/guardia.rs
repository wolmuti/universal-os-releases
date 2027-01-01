//! La guardia: permessi dei programmi, difesa dai ransomware e copie automatiche dei documenti.
//!
//! Ogni programma aperto dal desktop ha un'identita' (`App`) che passa a tutti i suoi processi.
//! I programmi dello Store partono con i permessi concessi; quelli scaricati o installati
//! dall'utente chiedono la prima volta che toccano una cartella o la rete.

use crate::errno::*;
use crate::fs::Node;
use crate::lingua::t;
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake, proc};
use crate::{time, ufs, utenti, vfs};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

/// Che cosa puo' chiedere un programma.
// lingue
pub const PERMITS: [(&str, &str); 7] = [
    ("Documenti", "Documents"),
    ("Immagini", "Pictures"),
    ("Musica", "Music"),
    ("Scaricati", "Downloads"),
    ("Altri file in Dati", "Other files in Data"),
    ("Rete e dischi esterni", "Network and external disks"),
    ("Internet", "Internet"),
];
pub const INTERNET: usize = 6;
const FOLDERS: [&str; 4] = ["/dati/Documenti", "/dati/Immagini", "/dati/Musica", "/dati/Scaricati"];

/// 0 da chiedere, 1 concesso, 2 negato.
pub type Grants = [u8; 7];

pub struct App {
    /// Percorso del programma, o il nome per quelli dello Store.
    pub id: String,
    pub name: String,
    /// Viene dallo Store: non chiede, ma i permessi si possono togliere.
    pub known: bool,
    /// Documenti cambiati da poco: (quando, percorso).
    recent: Mutex<Vec<(u64, String)>>,
    alarm: AtomicBool,
    trusted: AtomicBool,
    /// Permessi dati "solo questa volta": valgono finche' il programma resta aperto (un bit ciascuno).
    once: AtomicU8,
}

pub enum Ask {
    Permit(usize),
    /// Molti documenti cambiati in poco tempo.
    Mass(usize),
    /// Domanda di uno script del sistema: titolo, testo, pulsanti.
    Free(String, String, Vec<String>),
}

pub struct Request {
    pub id: u64,
    pub app: String,
    pub ask: Ask,
    pub shown: bool,
    answer: Option<u8>,
}

struct State {
    requests: Vec<Request>,
    /// (identita', nome, permessi)
    table: Vec<(String, String, Grants)>,
    dirty: bool,
    wake: bool,
}
static ST: Mutex<State> = Mutex::new(State { requests: Vec::new(), table: Vec::new(), dirty: false, wake: false });
static WQ: WaitQueue = WaitQueue::new();
static NEXT: AtomicU64 = AtomicU64::new(1);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    without_interrupts(|| f(&mut ST.lock()))
}

// ---------------- identita' ----------------

fn file_name(id: &str) -> String {
    let n = id.rsplit('/').next().unwrap_or(id);
    String::from(n.strip_suffix(".exe").or_else(|| n.strip_suffix(".EXE")).unwrap_or(n))
}

/// Un programma installato e' tutta la sua cartella: ~/Applicazioni/Nome o Program Files/Nome.
fn folder_of(path: &str) -> &str {
    for d in ["/Applicazioni/", "/Windows/Program Files/", "/Windows/Program Files (x86)/"] {
        if let Some(i) = path.find(d).filter(|_| path.starts_with("/home/")) {
            let at = i + d.len();
            return path[at..].find('/').map(|e| &path[..at + e]).unwrap_or(path);
        }
    }
    path
}

fn new_app(id: &str) -> Arc<App> {
    let id = folder_of(id);
    let known = !id.starts_with('/');
    let name = match id {
        "soffice" => "LibreOffice".into(),
        "vlc" => "VLC".into(),
        "firefox" => "Firefox".into(),
        "qpdfview" => t("Lettore PDF", "PDF reader").into(),
        _ if known => crate::negozio::name_of(id).into(),
        _ => file_name(id),
    };
    st(|s| {
        if !s.table.iter().any(|x| x.0 == id) {
            s.table.push((id.into(), name.clone(), if known { [1; 7] } else { [0; 7] }));
            s.dirty = true;
        }
    });
    Arc::new(App { id: id.into(), name, known, recent: Mutex::new(Vec::new()), alarm: AtomicBool::new(false), trusted: AtomicBool::new(false), once: AtomicU8::new(0) })
}

/// Il processo corrente dichiara di essere il programma `id`. Vale una volta sola.
pub fn declare(id: &str) -> Result<(), i32> {
    let p = proc();
    if p.app.is_none() && !id.is_empty() && id.len() < 1024 {
        p.app = Some(new_app(id));
    }
    Ok(())
}

/// L'identita' che spetta a chi esegue `n`: solo i file messi dall'utente ne hanno una.
pub fn identity(n: &Arc<Node>) -> Option<Arc<App>> {
    let i = n.i.g();
    if !(i.host || i.upper || i.volatile) {
        return None;
    }
    // Cio' che installa lo Store appartiene al sistema e l'utente non puo' cambiarlo.
    let p = n.path();
    let system = i.uid == 0 && i.mode & 0o022 == 0 && ["/usr/", "/opt/", "/etc/", "/var/lib/"].iter().any(|d| p.starts_with(d));
    (!system).then(|| new_app(&p))
}
pub fn executed(n: &Arc<Node>) {
    if proc().app.is_none() {
        proc().app = identity(n);
    }
}

/// `p` appartiene allo stesso programma (o chi chiede e' fidato)?
pub fn same(p: &process::Process) -> bool {
    match mine() {
        Some(a) if !a.known => p.p.g().app.as_ref().is_some_and(|b| b.id == a.id),
        _ => true,
    }
}

fn mine() -> Option<Arc<App>> {
    process::current().proc.as_ref()?.p.g().app.clone()
}

/// Il processo corrente e' un programma non fidato?
pub fn stranger() -> bool {
    mine().is_some_and(|a| !a.known)
}

// ---------------- permessi ----------------

fn category(path: &str, app: &App) -> Option<usize> {
    let inside = |d: &str| path == d || path.starts_with(d) && path.as_bytes().get(d.len()) == Some(&b'/');
    if inside("/rete") || inside("/esterni") || inside("/condivise") {
        return Some(5);
    }
    if !inside("/dati") || path == "/dati" || path == app.id {
        return None;
    }
    if let Some(i) = FOLDERS.iter().position(|d| inside(d)) {
        return Some(i);
    }
    // La cartella da cui il programma e' partito e' sua.
    let home = vfs::parent(&app.id);
    if home != "/dati" && inside(&home) { None } else { Some(4) }
}

/// I documenti aperti dall'utente (doppio clic, "Apri con", Terminale): averli scelti e' gia' il permesso.
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn opened(path: &str) {
    without_interrupts(|| {
        let mut l = OPENED.lock();
        l.retain(|x| x != path);
        if l.len() >= 64 {
            l.remove(0);
        }
        l.push(path.into());
    })
}
/// `p` e' un documento aperto dall'utente o, solo per vedere i nomi, la sua cartella.
fn chosen(p: &str, write: bool) -> bool {
    without_interrupts(|| OPENED.lock().iter().any(|x| x == p || !write && x.strip_prefix(p).is_some_and(|r| r.starts_with('/') && !r[1..].contains('/'))))
}

/// Un processo vuole aprire, elencare o cambiare `n`.
pub fn access(n: &Arc<Node>, write: bool) -> Result<(), i32> {
    let i = n.i.g();
    let Some(app) = mine() else {
        return if i.host && proc().uid != 0 && n.path().starts_with(COPIES) { Err(EACCES) } else { Ok(()) };
    };
    if i.volatile && !i.host {
        return Ok(());
    }
    let p = n.path();
    if p.starts_with(COPIES) {
        return Err(EACCES);
    }
    if i.host {
        if p.starts_with("/sistema") {
            let fine = app.known || !write && (!p.starts_with("/sistema/config") || p.starts_with("/sistema/config/impostazioni"));
            return if fine { Ok(()) } else { Err(EACCES) };
        }
        // Vedere i nomi nella cartella da cui e' partito non e' leggere i documenti.
        if !write && p == vfs::parent(&app.id) {
            return Ok(());
        }
        if chosen(&p, write) {
            return Ok(());
        }
        return match category(&p, &app) {
            Some(k) => permit(&app, k),
            None => Ok(()),
        };
    }
    if !app.known {
        // Password e sessioni di Firefox, file che partono da soli: non riguardano gli altri programmi.
        if let Some(r) = p.strip_prefix("/home/").and_then(|r| r.split_once('/')).map(|r| r.1) {
            let private = [".mozilla", ".config/libreoffice", ".programmi"].iter().any(|d| r.starts_with(d));
            let startup = write && [".bashrc", ".profile", ".bash_profile", ".Xresources"].contains(&r);
            if private || startup {
                return Err(EACCES);
            }
        }
    }
    Ok(())
}

pub fn internet() -> Result<(), i32> {
    // Il controllo dei genitori vale per tutti i programmi dell'utente.
    if crate::genitori::net_blocked() {
        return Err(EACCES);
    }
    match mine() {
        Some(a) => permit(&a, INTERNET),
        None => Ok(()),
    }
}

fn permit(app: &App, k: usize) -> Result<(), i32> {
    loop {
        match st(|s| s.table.iter().find(|x| x.0 == app.id).map(|x| x.2[k])).unwrap_or(0) {
            1 => return Ok(()),
            2 => return Err(EACCES),
            _ if app.once.load(Ordering::Relaxed) >> k & 1 != 0 => return Ok(()),
            _ => {}
        }
        // Piu' thread possono chiedere la stessa cosa: la domanda e' una sola.
        let mut a = ask_with(&app.name, Ask::Permit(k), &|r| r.app == app.name && matches!(r.ask, Ask::Permit(j) if j == k))?;
        if a == 1 {
            app.once.fetch_or(1 << k, Ordering::Relaxed);
            return Ok(());
        }
        a = if a == 0 { 1 } else { 2 };
        set(&app.id, k, a);
    }
}

pub fn set(id: &str, k: usize, v: u8) {
    st(|s| {
        if let Some(x) = s.table.iter_mut().find(|x| x.0 == id) {
            x.2[k] = v;
            s.dirty = true;
        }
    });
}
pub fn forget(id: &str) {
    st(|s| {
        s.table.retain(|x| x.0 != id);
        s.dirty = true;
    });
}
/// Toglie i permessi dei programmi dentro una cartella cancellata.
pub fn forget_under(dir: &str) {
    st(|s| {
        s.table.retain(|x| !x.0.starts_with(dir));
        s.dirty = true;
    });
}
/// Programmi conosciuti con i loro permessi.
pub fn table() -> Vec<(String, String, Grants)> {
    st(|s| s.table.clone())
}

fn store_path() -> String {
    format!("/config/permessi{}.txt", utenti::suffix())
}

pub fn load() {
    let raw = vfs::with(|v| v.system.as_ref().and_then(|f| f.read(&store_path(), ufs::ROOT_CRED).ok())).unwrap_or_default();
    let mut l = Vec::new();
    for line in String::from_utf8_lossy(&raw).lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() == 3 && f[1].len() == 7 {
            let mut g = [0u8; 7];
            for (a, b) in g.iter_mut().zip(f[1].bytes()) {
                *a = b.wrapping_sub(b'0').min(2);
            }
            l.push((f[0].to_string(), f[2].to_string(), g));
        }
    }
    st(|s| (s.table, s.dirty) = (l, false));
}

// ---------------- domande ----------------

/// Mostra una domanda e aspetta la risposta (il numero del pulsante).
pub fn ask(app: &str, what: Ask) -> Result<u8, i32> {
    ask_with(app, what, &|_| false)
}

fn ask_with(app: &str, what: Ask, same: &dyn Fn(&Request) -> bool) -> Result<u8, i32> {
    if !crate::gui::active() {
        return Ok(0);
    }
    let id = st(|s| match s.requests.iter().find(|r| r.answer.is_none() && same(r)) {
        Some(r) => r.id,
        None => {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            s.requests.push(Request { id, app: app.into(), ask: what, shown: false, answer: None });
            id
        }
    });
    process::wake_main();
    let read = || st(|s| s.requests.iter().find(|r| r.id == id).map(|r| r.answer).unwrap_or(Some(255)));
    let r = WQ.wait(NO_DEADLINE, || read().is_some());
    if r == Wake::Signal {
        if process::current().killed {
            st(|s| s.requests.retain(|r| r.id != id));
        }
        return Err(EINTR);
    }
    Ok(read().unwrap_or(255))
}

/// La prossima domanda da mostrare. La chiama il desktop.
pub fn next<T>(f: impl FnOnce(&Request) -> T) -> Option<T> {
    st(|s| {
        if s.requests.iter().any(|r| r.shown && r.answer.is_none()) {
            return None;
        }
        let r = s.requests.iter_mut().find(|r| r.answer.is_none())?;
        r.shown = true;
        Some(f(r))
    })
}
/// Le domande dei programmi che nel frattempo sono finiti spariscono.
pub fn pending(id: u64) -> bool {
    st(|s| s.requests.iter().any(|r| r.id == id && r.answer.is_none()))
}
pub fn answer(id: u64, n: u8) {
    st(|s| {
        if let Some(r) = s.requests.iter_mut().find(|r| r.id == id) {
            r.answer = Some(n);
            s.wake = true;
        }
    });
}

/// Dal ciclo principale: sveglia chi aspettava e salva i permessi cambiati.
pub fn tick() {
    let (wake, save) = st(|s| {
        // Le risposte gia' lette si buttano quando se ne accumulano.
        let done = s.requests.iter().filter(|r| r.answer.is_some()).count();
        if done > 32 {
            let mut drop = done - 32;
            s.requests.retain(|r| {
                let old = r.answer.is_some() && drop > 0;
                drop -= old as usize;
                !old
            });
        }
        let text = core::mem::take(&mut s.dirty).then(|| {
            s.table.iter().map(|(id, name, g)| format!("{id}\t{}\t{name}\n", g.iter().map(|x| (b'0' + x) as char).collect::<String>())).collect::<String>()
        });
        (core::mem::take(&mut s.wake), text)
    });
    if wake {
        crate::smp::with_bkl(|| WQ.wake_all());
    }
    if let Some(text) = save {
        let _ = vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&store_path(), ufs::ROOT_CRED, text.as_bytes()));
    }
}

// ---------------- ransomware e copie ----------------

/// Oltre questi documenti diversi in un minuto il programma viene fermato.
const MANY: usize = 12;
const WINDOW: u64 = 60_000_000_000;
pub const COPIES: &str = "/dati/.copie";
const INDEX: &str = "/dati/.copie/indice.txt";
const BIGGEST: u64 = 32 << 20;
const PER_FILE: usize = 8;
const KEEP_S: u64 = 30 * 86400;

fn protected() -> bool {
    without_interrupts(|| crate::settings::SETTINGS.lock().protect)
}

/// Un documento che esisteva gia' sta per cambiare, essere cancellato o cambiare nome.
/// `copy`: il vecchio contenuto andrebbe perso; `gone`: il documento sparisce del tutto.
pub fn changing(n: &Node, copy: bool, gone: bool) {
    let Some(p) = process::current().proc.as_ref() else { return };
    if n.i.g().host && protected() {
        let path = n.path();
        if !path.starts_with("/dati/") || path.starts_with(COPIES) || path.starts_with(vfs::TRASH) {
            return;
        }
        if copy {
            keep(&path, gone);
        }
        if let Some(a) = &p.p.g().app {
            let now = time::mono_ns();
            let mut r = a.recent.lock();
            r.retain(|x| now - x.0 < WINDOW);
            if !r.iter().any(|x| x.1 == path) {
                r.push((now, path));
            }
            if r.len() >= MANY && !a.trusted.load(Ordering::Relaxed) {
                a.alarm.store(true, Ordering::Release);
            }
        }
    }
}

/// Alla fine di ogni chiamata di sistema: se il programma e' in allarme resta fermo qui
/// finche' l'utente non decide.
pub fn hold() {
    let Some(a) = proc().app.clone() else { return };
    while a.alarm.load(Ordering::Acquire) {
        let n = a.recent.lock().len();
        match ask_with(&a.name, Ask::Mass(n), &|r| r.app == a.name && matches!(r.ask, Ask::Mass(_))) {
            Ok(1) => {
                a.trusted.store(true, Ordering::Relaxed);
                a.alarm.store(false, Ordering::Release);
                WQ.wake_all();
            }
            Ok(_) => {
                crate::serial_log(format_args!("[guardia] fermato {}: {n} documenti cambiati in un minuto", a.id));
                stop(&a);
                return;
            }
            Err(_) => return,
        }
    }
}

/// Termina tutti i processi di un programma.
fn stop(a: &Arc<App>) {
    for p in process::PROCS.g().values() {
        if p.p.g().app.as_ref().is_some_and(|b| b.id == a.id) && !p.p.g().zombie {
            process::begin_exit(p, 9);
        }
    }
}

pub struct Copy {
    pub when: u64,
    pub file: String,
    pub size: u64,
    pub path: String,
}

pub fn copies() -> Vec<Copy> {
    let raw = vfs::with(|v| v.read(INDEX)).unwrap_or_default();
    String::from_utf8_lossy(&raw)
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(4, '\t');
            Some(Copy { when: f.next()?.parse().ok()?, file: f.next()?.into(), size: f.next()?.parse().ok()?, path: f.next()?.into() })
        })
        .collect()
}

fn write_index(l: &[Copy]) {
    let s: String = l.iter().map(|c| format!("{}\t{}\t{}\t{}\n", c.when, c.file, c.size, c.path)).collect();
    let _ = vfs::with(|v| v.write(INDEX, s.as_bytes()));
}

/// Come `keep`, per i comandi del Terminale: solo i documenti in /dati.
pub fn keep_before(path: &str, gone: bool) {
    if protected() && path.starts_with("/dati/") && !path.starts_with(COPIES) && !path.starts_with(vfs::TRASH) {
        keep(path, gone);
    }
}

/// Mette da parte il contenuto che `path` ha adesso sul disco.
fn keep(path: &str, always: bool) {
    let name = path.rsplit('/').next().unwrap_or("");
    // File di servizio dei programmi, non documenti.
    if name.starts_with(".~") || name.starts_with('.') || [".tmp", ".part", ".lock", ".log"].iter().any(|e| name.ends_with(e)) {
        return;
    }
    let Ok((size, _)) = vfs::with(|v| v.open_extents(path)) else { return };
    if size == 0 || size > BIGGEST {
        return;
    }
    let mut l = copies();
    let now = time::real_s();
    // Salvataggi ravvicinati dello stesso documento: basta la copia piu' vecchia.
    if !always && l.iter().any(|c| c.path == path && now.saturating_sub(c.when) < 600) {
        return;
    }
    let room = vfs::with(|v| v.data.as_ref().map(|d| (d.free_bytes(), d.total_bytes()))).unwrap_or((0, 0));
    if room.0 < size * 2 + (4 << 20) {
        return;
    }
    let Ok(data) = vfs::with(|v| v.read(path)) else { return };
    if !vfs::with(|v| v.exists(COPIES)) {
        let _ = vfs::with(|v| v.mkdir(COPIES));
    }
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = format!("{now}-{n}");
    if vfs::with(|v| v.write(&format!("{COPIES}/{file}"), &data)).is_err() {
        return;
    }
    l.push(Copy { when: now, file, size, path: path.into() });
    // Si buttano le copie vecchie, quelle in piu' dello stesso file e oltre il 10% del disco.
    let mut total: u64 = 0;
    let mut kept: Vec<Copy> = Vec::new();
    for c in l.into_iter().rev() {
        let same = kept.iter().filter(|k| k.path == c.path).count();
        total += c.size;
        if same >= PER_FILE || now.saturating_sub(c.when) > KEEP_S || total > room.1 / 10 {
            total -= c.size;
            let _ = vfs::with(|v| v.remove(&format!("{COPIES}/{}", c.file)));
        } else {
            kept.push(c);
        }
    }
    kept.reverse();
    write_index(&kept);
}

/// Rimette un documento com'era. La versione attuale diventa a sua volta una copia.
pub fn restore(file: &str) -> Result<String, &'static str> {
    let l = copies();
    let c = l.iter().find(|c| c.file == file).ok_or("file non trovato")?;
    let data = vfs::with(|v| v.read(&format!("{COPIES}/{file}")))?;
    let dir = vfs::parent(&c.path);
    if !vfs::with(|v| v.exists(&dir)) && dir != "/dati" {
        vfs::with(|v| v.mkdir(&dir))?;
    }
    keep(&c.path, true);
    vfs::with(|v| v.write(&c.path, &data))?;
    Ok(c.path.clone())
}

/// I documenti cambiati nell'ultima ondata (i due minuti prima della copia piu' recente), ognuno con
/// la copia piu' vecchia di quel momento: com'era prima che il programma iniziasse.
pub fn last_wave(l: &[Copy]) -> Vec<&Copy> {
    let newest = l.iter().map(|c| c.when).max().unwrap_or(0);
    let mut out: Vec<&Copy> = Vec::new();
    for c in l.iter().filter(|c| c.when + 120 >= newest) {
        match out.iter_mut().find(|o| o.path == c.path) {
            Some(o) if c.when < o.when => *o = c,
            Some(_) => {}
            None => out.push(c),
        }
    }
    out
}

/// Recupera l'ultima ondata. Restituisce quanti documenti.
pub fn restore_wave() -> Result<usize, &'static str> {
    let l = copies();
    let wave = last_wave(&l);
    for c in &wave {
        restore(&c.file)?;
    }
    Ok(wave.len())
}

// ---------------- /dev/domanda ----------------

/// Testo: titolo, corpo e pulsanti separati da \x1f; i pulsanti tra loro da |.
/// Un avviso che non aspetta risposta: si vede appena c'e' la scrivania.
pub fn notice(title: &str, body: &str) {
    st(|s| s.requests.push(Request { id: NEXT.fetch_add(1, Ordering::Relaxed), app: String::new(), ask: Ask::Free(title.into(), body.into(), alloc::vec!["OK".into()]), shown: false, answer: None }));
}

pub fn free_question(text: &str) -> Result<u8, i32> {
    let mut f = text.trim_end_matches('\n').split('\x1f');
    let (title, body) = (f.next().unwrap_or("").to_string(), f.next().unwrap_or("").to_string());
    let buttons: Vec<String> = f.next().unwrap_or("OK").split('|').take(4).map(|s| s.to_string()).collect();
    ask("", Ask::Free(title, body, buttons))
}
