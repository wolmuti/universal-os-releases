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
        "PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:/usr/games:/opt/wine/bin",
        "HOME=/home/utente", "USER=utente", "LOGNAME=utente", "SHELL=/bin/bash", "TERM=xterm-256color",
        "DISPLAY=:0", "XDG_RUNTIME_DIR=/run/user/1000", "XDG_CACHE_HOME=/home/utente/.cache", "XDG_CURRENT_DESKTOP=UniversalOS", "TZ=Europe/Rome",
        "NO_AT_BRIDGE=1", "PULSE_SERVER=unix:/run/user/1000/pulse/native", "LIBGL_ALWAYS_SOFTWARE=1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.push(format!("HOSTNAME=universal-os"));
    let (lang, short) = if crate::lingua::en() { ("en_US", "en") } else { ("it_IT", "it") };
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
            ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin", "/usr/games", "/opt/wine/bin"]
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
        pp.exe = l.exe;
        pp.cmdline = l.cmdline;
        if let Some(t) = tty {
            (t.i.g().sid, t.i.g().pgrp) = (p.pid, p.pid);
            pp.tty = Some(t);
        }
        WATCHED.g().push(p.pid);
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
}

/// Lo script che avvia il server X legge da qui la misura dello schermo.
pub fn set_screen(w: usize, h: usize) {
    let k = if crate::settings::SETTINGS.lock().keyboard == 0 { "it" } else { "us" };
    let (l, t, b) = crate::settings::bars();
    smp::with_bkl(|| {
        if fs::ready() {
            fs::put_file("/dev/ponte-schermo", format!("{w} {h} {k} {l} {t} {b}\n").as_bytes(), 0o444);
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
const OFFICE: (&str, &str) = ("Ufficio", "Office");
/// L'ordine conta: i preferiti di Orbita usano queste posizioni.
pub static APPS: [App; 8] = [
    app(("Firefox", "Firefox"), ("Internet", "Internet"), Icon::Globe, 0xFFA94D, &["osu-avvia", "firefox"]),
    app(("Video e musica", "Video and music"), ("Video", "Video"), Icon::Play, 0xFFC857, &["osu-avvia", "vlc"]),
    app(("Lettore PDF", "PDF reader"), ("Documenti", "Documents"), Icon::Book, 0xFF7A7A, &["osu-avvia", "qpdfview"]),
    app(("Scrittura", "Writer"), OFFICE, Icon::Text, 0x5AB4FF, &["osu-avvia", "soffice", "--writer"]),
    app(("Tabelle", "Sheets"), OFFICE, Icon::Table, 0x4CD18C, &["osu-avvia", "soffice", "--calc"]),
    app(("Presentazioni", "Slides"), OFFICE, Icon::Slides, 0xFFA94D, &["osu-avvia", "soffice", "--impress"]),
    app(("Blocco note", "Notepad"), ("Windows", "Windows"), Icon::Note, 0xB08CFF, &["osu-windows", "/usr/lib/osu-windows/bloccnote.exe"]),
    app(("Shell Linux", "Linux shell"), ("Sistema", "System"), Icon::Terminal, 0xA9B2C0, &["osu-avvia", "xterm", "-ls"]),
];

/// I programmi Windows installati: (nome, percorso).
pub fn windows_programs() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    smp::with_bkl(|| {
        if !fs::ready() {
            return;
        }
        for home in ["/home/utente/Windows", "/home/utente/.wine/drive_c"] {
            for base in ["Program Files", "Program Files (x86)"] {
                let root = format!("{home}/{base}");
                let Some(d) = fs::lookup(&root) else { continue };
                for (name, ..) in d.names() {
                    if ["Common Files", "Internet Explorer", "Windows Media Player", "Windows NT"].contains(&name.as_str()) {
                        continue;
                    }
                    let Some(d) = fs::lookup(&format!("{root}/{name}")).filter(|d| d.is_dir()) else { continue };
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
                            out.push((name.clone(), format!("{root}/{name}/{n}")));
                        }
                    }
                }
            }
        }
    });
    out
}

/// Tipi di file che si aprono con un'applicazione (e non nel visualizzatore interno).
pub fn opens(name: &str) -> bool {
    let e = name.rsplit('.').next().unwrap_or("");
    ready()
        && name.contains('.')
        && matches!(
            e,
            "exe" | "msi" | "bat" | "lnk" | "pdf" | "ps" | "djvu" | "mp4" | "mkv" | "avi" | "mov" | "webm" | "mpg" | "mpeg" | "wmv" | "flv" | "m4v" | "ts" | "ogv"
                | "mp3" | "ogg" | "oga" | "opus" | "flac" | "wav" | "m4a" | "aac" | "wma" | "mid" | "m3u" | "m3u8" | "pls" | "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "csv"
                | "ppt" | "pptx" | "odp" | "odg" | "dot" | "dotx" | "xlsm" | "sh"
        )
}
