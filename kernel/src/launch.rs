//! Avvio dei programmi Linux e Windows dal desktop e dal terminale.

use crate::errno::*;
use crate::file::{File, FileKind};
use crate::process::{self, Files};
use crate::smp::{self, Bkl};
use crate::gfx::Icon;
use crate::{elf, fs};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

/// Codici di uscita dei programmi avviati dal sistema.
static ENDED: Bkl<BTreeMap<u32, i32>> = Bkl::new(BTreeMap::new());
static WATCHED: Bkl<Vec<u32>> = Bkl::new(Vec::new());

pub fn process_ended(pid: u32, code: i32) {
    crate::schede::ended(pid);
    crate::energia::ended(pid);
    if let Some(i) = WATCHED.g().iter().position(|p| *p == pid) {
        WATCHED.g().remove(i);
        ENDED.g().insert(pid, code);
    }
}
pub fn exit_code(pid: u32) -> Option<i32> {
    smp::with_bkl(|| ENDED.g().remove(&pid))
}

pub fn console_write(b: &[u8]) {
    let s = String::from_utf8_lossy(b);
    crate::kprint!("{}", s);
}

pub fn env() -> Vec<Vec<u8>> {
    let mut v: Vec<String> = [
        "PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:/usr/games",
        "SHELL=/bin/bash", "TERM=xterm-256color",
        "DISPLAY=:0", "XDG_RUNTIME_DIR=/run/user/1000", "XDG_CURRENT_DESKTOP=WolmutiOS",
        "NO_AT_BRIDGE=1", "PULSE_SERVER=unix:/run/user/1000/pulse/native", "LIBGL_ALWAYS_SOFTWARE=1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (home, user) = (crate::utenti::home(), crate::utenti::current().dir);
    v.extend([
        format!("HOME={home}"), format!("USER={user}"), format!("LOGNAME={user}"), format!("XDG_CACHE_HOME={home}/.cache"),
        format!("TZ={}", crate::time::posix_zone(crate::settings::SETTINGS.lock().zone)), String::from("HOSTNAME=wolmuti-os"),
        format!("OSU_IMPOSTAZIONI=/sistema{}", crate::settings::file()),
    ]);
    let (short, _, lang) = crate::lingua::ALL[crate::lingua::code() as usize];
    v.push(format!("LANG={lang}.UTF-8"));
    v.push(format!("LANGUAGE={short}"));
    v.into_iter().map(|s| s.into_bytes()).collect()
}

fn errtext(e: i32) -> &'static str {
    match e {
        ENOENT => "programma non trovato",
        EACCES | EPERM => "permesso negato",
        ENOEXEC => "formato del programma non riconosciuto",
        ENOMEM => "memoria esaurita",
        _ => "il programma non si avvia",
    }
}

/// Avvia un programma Linux. `out` e' il file per ingresso, uscita ed errori.
pub fn start(argv: &[&str], cwd: &str, out: Option<Arc<File>>, tty: Option<Arc<crate::tty::Pty>>, extra_env: &[&str], uid: u32) -> Result<u32, String> {
    smp::with_bkl(|| {
        if !fs::ready() {
            return Err("le applicazioni Linux non sono installate".to_string());
        }
        let dir = fs::lookup(cwd).filter(|n| n.is_dir()).unwrap_or_else(fs::root);
        // Cerca il programma nel PATH.
        let prog = argv[0];
        let path = if prog.contains('/') {
            prog.to_string()
        } else {
            ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin", "/usr/games"]
                .iter()
                .map(|d| format!("{d}/{prog}"))
                .find(|p| fs::lookup(p).is_some())
                .ok_or_else(|| crate::tf!("'{prog}': programma non trovato", "'{prog}': program not found"))?
        };
        let mut e = env();
        for x in extra_env {
            let k = x.split('=').next().unwrap_or("");
            e.retain(|v| !(v.starts_with(k.as_bytes()) && v.get(k.len()) == Some(&b'=')));
            e.push(x.as_bytes().to_vec());
        }
        let l = elf::load(&dir, &path, None, argv.iter().map(|a| a.as_bytes().to_vec()).collect(), e, uid, 0).map_err(|e| format!("{prog}: {}", crate::lingua::err(errtext(e))))?;
        let con = out.unwrap_or_else(|| File::new(FileKind::Console, 2));
        let files = Arc::new(Bkl::new(Files { fds: (0..3).map(|_| Some((con.clone(), false))).collect() }));
        let regs = elf::user_regs(&l);
        let (p, t) = process::new_process(0, &l.name, Some(l.mm.clone()), files, dir).ok_or("memoria esaurita")?;
        let pp = p.p.g();
        (pp.uid, pp.gid) = (uid, uid);
        pp.app = crate::guardia::identity(&l.program);
        pp.exe = l.exe;
        pp.cmdline = l.cmdline;
        if let Some(t) = tty {
            (t.i.g().sid, t.i.g().pgrp) = (p.pid, p.pid);
            pp.tty = Some(t);
        }
        WATCHED.g().push(p.pid);
        #[cfg(target_arch = "x86_64")]
        if l.mm.g().i386 {
            t.sel = process::SEL32;
        }
        process::launch(t, &regs);
        Ok(p.pid)
    })
}

// ---------------- raccolta delle applicazioni ----------------

static VERSION: Bkl<Option<String>> = Bkl::new(None);

pub fn apps_version() -> Option<String> {
    smp::with_bkl(|| VERSION.g().clone())
}

/// Copia delle applicazioni in uso (0 o 1) quando il sistema e' installato.
static HALF: Bkl<Option<u64>> = Bkl::new(None);
static READY: AtomicBool = AtomicBool::new(false);

pub fn current_half() -> Option<u64> {
    smp::with_bkl(|| *HALF.g())
}

/// Le applicazioni ci sono? Si puo' chiedere anche dall'interno del desktop.
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

static LINUX: AtomicBool = AtomicBool::new(false);

/// I componenti Linux scaricati dallo Store ci sono?
pub fn linux() -> bool {
    LINUX.load(Ordering::Relaxed)
}
pub fn check_linux() {
    LINUX.store(smp::with_bkl(|| fs::ready() && fs::lookup(crate::negozio::DONE).is_some()), Ordering::Relaxed);
}

/// Versione delle applicazioni, vuota se mancano. Si puo' chiedere anche dall'interno del desktop.
pub fn version_text() -> String {
    x86_64::instructions::interrupts::without_interrupts(|| TEXT.lock().clone())
}
static TEXT: spin::Mutex<String> = spin::Mutex::new(String::new());

/// Cerca l'immagine delle applicazioni: quarta partizione, disco dati, CD.
fn find_image() -> Option<Arc<dyn crate::block::BlockDev>> {
    use crate::{install, vfs};
    if vfs::with(|v| v.installed) {
        let halves = [install::half(0), install::half(1)];
        let v = [0, 1].map(|i| halves[i].as_ref().and_then(|h| crate::image::version(h)));
        // La copia scelta per questo slot; in mancanza, quella della stessa versione del kernel.
        let chosen = install::read_slots().and_then(|s| install::apps_half(install::booted(&s))).map(|i| i as usize);
        let i = chosen.filter(|i| v[*i].is_some()).or_else(|| v.iter().position(|v| v.as_deref() == Some(install::VERSION))).or_else(|| v.iter().position(|v| v.is_some()));
        if let Some(i) = i {
            smp::with_bkl(|| *HALF.g() = Some(i as u64));
            return halves.into_iter().nth(i).flatten().map(|h| Arc::new(h) as _);
        }
    }
    for p in ["/dati/applicazioni.img", "/cd/applicazioni.img"] {
        if let Ok((_, d)) = vfs::with(|v| v.open_extents(p)) {
            return Some(d);
        }
    }
    None
}

pub fn mount_apps() {
    let img = find_image().and_then(crate::image::Image::open);
    READY.store(img.is_some(), Ordering::Relaxed);
    x86_64::instructions::interrupts::without_interrupts(|| *TEXT.lock() = img.map(|i| i.version.clone()).unwrap_or_default());
    smp::with_bkl(|| {
        *VERSION.g() = img.map(|i| i.version.clone());
        fs::init(img);
    });
    check_linux();
    crate::negozio::reload();
}

/// Lo script che avvia il server X legge da qui la misura dello schermo.
pub fn set_screen(w: usize, h: usize) {
    let k = crate::settings::LAYOUTS[crate::settings::SETTINGS.lock().keyboard];
    let (l, t, b) = crate::settings::bars();
    let (mw, mh) = if crate::schermo::can_change() { (1920, 1200) } else { (w, h) };
    smp::with_bkl(|| {
        if fs::ready() {
            fs::put_file("/dev/ponte-schermo", format!("{w} {h} {k} {l} {t} {b} {mw} {mh}\n").as_bytes(), 0o444);
        }
    });
}

// ---------------- elenco delle applicazioni ----------------

pub struct App {
    pub name: (&'static str, &'static str),
    pub group: (&'static str, &'static str),
    pub icon: Icon,
    pub color: u32,
    pub cmd: &'static [&'static str],
}
const fn app(name: (&'static str, &'static str), group: (&'static str, &'static str), icon: Icon, color: u32, cmd: &'static [&'static str]) -> App {
    App { name, group, icon, color, cmd }
}
/// I nostri. Tutto il resto arriva dallo Store o lo installa l'utente.
// lingue
pub static APPS: [App; 2] = [
    app(("Blocco note", "Notepad"), ("Windows", "Windows"), Icon::Note, 0xB08CFF, &["osu-windows", "/usr/lib/osu-windows/bloccnote.exe"]),
    app(("Shell Linux", "Linux shell"), ("Sistema", "System"), Icon::Terminal, 0xA9B2C0, &["osu-avvia", "xterm", "-ls"]),
];
/// Di APPS, quelli che si possono aprire adesso.
pub fn usable(i: usize) -> bool {
    i == 0 || linux()
}

/// I programmi Windows installati: (nome, percorso, "e' il principale della sua cartella").
pub fn windows_programs() -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = Vec::new();
    smp::with_bkl(|| {
        if !fs::ready() {
            return;
        }
        let home = crate::utenti::home();
        for home in [format!("{home}/Windows"), format!("{home}/.wine/drive_c")] {
            for base in ["Program Files", "Program Files (x86)"] {
                let root = format!("{home}/{base}");
                let Some(d) = fs::lookup(&root) else { continue };
                for (name, ..) in d.names() {
                    if ["Common Files", "Internet Explorer", "Windows Media Player", "Windows NT"].contains(&name.as_str()) {
                        continue;
                    }
                    let Some(d) = fs::lookup(&format!("{root}/{name}")).filter(|d| d.is_dir()) else { continue };
                    // Chi ha installato il programma ha lasciato le voci del menu (tools/linux/osu-msi).
                    if let Some(b) = fs::lookup(&format!("{root}/{name}/programmi.osu")).and_then(|f| f.prepare().ok().and_then(|_| f.bytes().ok())) {
                        let before = out.len();
                        for l in String::from_utf8_lossy(&b).lines() {
                            let Some((n, p)) = l.split_once('\t') else { continue };
                            let p = format!("{home}/{p}");
                            if !p.contains("/../") && fs::lookup(&p).is_some_and(|f| !f.is_dir()) && !out.iter().any(|o| o.0 == n) {
                                out.push((n.to_string(), p, out.len() == before));
                            }
                        }
                        if out.len() > before {
                            continue;
                        }
                    }
                    let skip = ["unins", "setup", "update", "crash", "helper", "install"];
                    let mut l: Vec<(String, u64)> = d
                        .names()
                        .into_iter()
                        .filter(|(n, ..)| n.to_ascii_lowercase().ends_with(".exe") && !skip.iter().any(|s| n.to_ascii_lowercase().contains(s)))
                        .map(|(n, ..)| (n.clone(), fs::lookup(&format!("{root}/{name}/{n}")).map(|f| f.size()).unwrap_or(0)))
                        .collect();
                    // Il programma principale: quello che si chiama come la cartella, altrimenti il piu' grande.
                    let plain = |s: &str| s.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
                    let folder = plain(&name);
                    l.sort_by_key(|(n, size)| (!folder.contains(&plain(&n[..n.len() - 4])), core::cmp::Reverse(*size)));
                    if let Some((n, _)) = l.first() {
                        if !out.iter().any(|o| o.0 == name) {
                            out.push((name.clone(), format!("{root}/{name}/{n}"), true));
                        }
                    }
                }
            }
        }
    });
    out
}

/// Per quale sistema operativo e' fatto un programma.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Ours,
    Linux,
    Windows,
    Mac,
    Android,
}
pub const ORIGINS: [Origin; 5] = [Origin::Ours, Origin::Linux, Origin::Windows, Origin::Mac, Origin::Android];

impl Origin {
    pub fn name(self) -> &'static str {
        match self {
            Origin::Ours => "Wolmuti OS",
            Origin::Linux => "Linux",
            Origin::Windows => "Windows",
            Origin::Mac => "Mac",
            Origin::Android => "Android",
        }
    }
    pub fn color(self) -> u32 {
        match self {
            Origin::Ours => 0x5AB4FF,
            Origin::Linux => 0xFFC857,
            Origin::Windows => 0xB08CFF,
            Origin::Mac => 0xC8D0DC,
            Origin::Android => 0x7BD88F,
        }
    }
}

#[derive(Clone)]
pub enum Remove {
    /// Fa parte della raccolta: si puo' solo togliere dal menu.
    Hide,
    /// Pacchetto del gestore di Wolmuti OS.
    Package(String),
    /// Programma dello Store.
    Shop(String),
    /// Cartelle e file da cancellare.
    Delete(Vec<String>),
}

/// Un programma dell'elenco del pannello e del menu.
#[derive(Clone)]
pub struct Program {
    pub id: String,
    /// Genere (Office, Graphics...), dalle schede dello Store.
    pub kind: String,
    pub name: String,
    pub origin: Origin,
    /// Comando che lo apre.
    pub run: Vec<String>,
    pub remove: Remove,
    pub size: u64,
    pub hidden: bool,
}

fn tree_size(n: &Arc<fs::Node>, depth: u32) -> u64 {
    if !n.is_dir() {
        return n.size();
    }
    if depth > 24 {
        return 0;
    }
    n.entries().map(|m| m.values().map(|c| tree_size(c, depth + 1)).sum()).unwrap_or(0)
}

/// Tutti i programmi che si possono aprire o togliere. I programmi scritti dagli installatori
/// hanno una scheda in ~/.programmi: righe "nome=", "sistema=", "avvio=" (argomenti separati da
/// tabulazione) e "cartella=".
pub fn programs() -> Vec<Program> {
    use crate::lingua::t;
    let hidden = crate::settings::SETTINGS.lock().hidden.clone();
    let mut out = Vec::new();
    for p in crate::pkg::installed() {
        out.push(Program {
            kind: String::new(), id: format!("pkg:{}", p.name), size: 0, origin: Origin::Ours, run: alloc::vec!["@terminale".to_string(), format!("esegui {}", p.name)], hidden: false,
            remove: Remove::Package(p.name.clone()), name: p.name,
        });
    }
    if !ready() {
        return out;
    }
    for (i, a) in APPS.iter().enumerate().filter(|(i, _)| usable(*i)) {
        let id = format!("app:{i}");
        let origin = if a.group.0 == "Windows" { Origin::Windows } else { Origin::Linux };
        out.push(Program { kind: String::new(), hidden: hidden.contains(&id), id, name: t(a.name.0, a.name.1).into(), origin, run: a.cmd.iter().map(|s| s.to_string()).collect(), remove: Remove::Hide, size: 0 });
    }
    let size = |p: &str| smp::with_bkl(|| fs::lookup(p).map(|n| tree_size(&n, 0)).unwrap_or(0));
    let home = crate::utenti::home();
    let cards = |dir: String| -> Vec<(String, String)> {
        smp::with_bkl(|| {
            let Some(d) = fs::lookup(&dir) else { return Vec::new() };
            d.names()
                .into_iter()
                .filter_map(|(n, ..)| {
                    let f = d.lookup(&n)?;
                    f.prepare().ok()?;
                    Some((format!("{dir}/{n}"), String::from_utf8_lossy(&f.bytes().ok()?).into_owned()))
                })
                .collect()
        })
    };
    let field = |text: &str, k: &str| text.lines().filter_map(|l| l.split_once('=')).find(|x| x.0 == k).map(|x| x.1.trim().to_string()).unwrap_or_default();
    // Le schede dei programmi presi dallo Store le scrive osu-negozio.
    for (path, text) in cards(crate::negozio::CARDS.to_string()) {
        out.push(Program {
            id: format!("store:{}", path.rsplit('/').next().unwrap_or("")), name: field(&text, crate::lingua::two("nome", "name")), kind: field(&text, "genere"), origin: if field(&text, "sistema") == "android" { Origin::Android } else { Origin::Linux },
            run: field(&text, "avvio").split('\t').map(|s| s.to_string()).collect(), remove: Remove::Shop(field(&text, "programma")), size: 0, hidden: false,
        });
    }
    for (path, text) in cards(format!("{home}/.programmi")) {
        if !path.ends_with(".txt") {
            continue;
        }
        let get = |k: &str| field(&text, k);
        let folder = get("cartella");
        // Le schede le scrivono anche i programmi: si cancellano solo cartelle dell'utente.
        let safe = folder.starts_with(&format!("{home}/")) && !folder.contains("..") && folder.len() > home.len() + 1;
        let origin = match get("sistema").as_str() {
            "mac" => Origin::Mac,
            "windows" => Origin::Windows,
            "android" => Origin::Android,
            _ => Origin::Linux,
        };
        out.push(Program {
            kind: String::new(), id: format!("scheda:{}", path.rsplit('/').next().unwrap_or("")), name: get("nome"), origin, run: get("avvio").split('\t').map(|s| s.to_string()).collect(), hidden: false,
            size: if safe { size(&folder) } else { 0 },
            remove: Remove::Delete(if safe { alloc::vec![path, folder] } else { alloc::vec![path] }),
        });
    }
    for (name, exe, main) in windows_programs() {
        // La cartella del programma sta subito sotto Program Files.
        let at = exe.find("/Program Files").map_or(0, |i| i + 1);
        let folder = exe[at..].match_indices('/').nth(1).map(|x| exe[..at + x.0].to_string()).unwrap_or_else(|| crate::vfs::parent(&exe));
        out.push(Program { kind: String::new(), id: format!("win:{name}"), name, origin: Origin::Windows, run: alloc::vec!["osu-windows".to_string(), exe], size: if main { size(&folder) } else { 0 }, remove: if main { Remove::Delete(alloc::vec![folder]) } else { Remove::Hide }, hidden: false });
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// I file per cui ha senso scegliere il programma: tutti, tranne i programmi e gli archivi.
pub fn with(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    ready() && l.contains('.') && !matches!(l.rsplit('.').next().unwrap_or(""), "exe" | "msi" | "bat" | "cmd" | "lnk" | "deb" | "appimage" | "dmg" | "pkg" | "apk" | "app" | "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "sh" | "collegamento")
}

/// Tipi di file che si aprono con un'applicazione (e non nel visualizzatore interno).
pub fn opens(name: &str) -> bool {
    let e = name.rsplit('.').next().unwrap_or("");
    ready()
        && name.contains('.')
        && matches!(
            e,
            "exe" | "msi" | "bat" | "cmd" | "lnk" | "deb" | "appimage" | "dmg" | "pkg" | "apk" | "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "pdf" | "ps" | "djvu" | "mp4" | "mkv" | "avi" | "mov" | "webm" | "mpg" | "mpeg" | "wmv" | "flv" | "m4v" | "ts" | "ogv"
                | "mp3" | "ogg" | "oga" | "opus" | "flac" | "wav" | "m4a" | "aac" | "wma" | "mid" | "m3u" | "m3u8" | "pls" | "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "csv"
                | "ppt" | "pptx" | "odp" | "odg" | "dot" | "dotx" | "xlsm" | "sh"
        )
}
