//! Avvio dei programmi Linux (e, tramite Wine, Windows) dal desktop e dal terminale.

use crate::errno::*;
use crate::file::{File, FileKind};
use crate::process::{self, Files};
use crate::smp::{self, Bkl};
use crate::{elf, fs};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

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
        "HOME=/home/utente", "USER=utente", "LOGNAME=utente", "SHELL=/bin/bash", "LANG=it_IT.UTF-8", "LANGUAGE=it", "TERM=xterm-256color",
        "DISPLAY=:0", "XDG_RUNTIME_DIR=/run/user/1000", "XDG_CACHE_HOME=/home/utente/.cache", "XDG_CURRENT_DESKTOP=OSUniversale", "TZ=Europe/Rome",
        "NO_AT_BRIDGE=1", "PULSE_SERVER=unix:/run/user/1000/pulse/native", "LIBGL_ALWAYS_SOFTWARE=1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.push(format!("HOSTNAME=universale"));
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
                .ok_or_else(|| format!("'{prog}': programma non trovato"))?
        };
        let mut e = env();
        for x in extra_env {
            let k = x.split('=').next().unwrap_or("");
            e.retain(|v| !(v.starts_with(k.as_bytes()) && v.get(k.len()) == Some(&b'=')));
            e.push(x.as_bytes().to_vec());
        }
        let l = elf::load(&dir, &path, None, argv.iter().map(|a| a.as_bytes().to_vec()).collect(), e, uid, 0).map_err(|e| format!("{prog}: {}", errtext(e)))?;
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

/// Cerca l'immagine delle applicazioni: quarta partizione, disco dati, CD.
fn find_image() -> Option<Arc<dyn crate::block::BlockDev>> {
    use crate::{block, ide, vfs};
    if vfs::with(|v| v.installed) {
        let disks: Vec<_> = ide::DRIVES.lock().iter().filter(|d| d.kind == ide::Kind::Ata).cloned().collect();
        for d in disks {
            if let Some(p) = block::read_mbr(&d) {
                if p[1].kind == 0x7F && p[3].count > 0 {
                    // Due copie, una per versione: si usa quella di questo kernel.
                    let half = |i: u64| Arc::new(block::Partition { drive: d.clone(), start: p[3].start + i * (p[3].count / 2), count: p[3].count / 2 });
                    let v = [0, 1].map(|i| crate::image::version(&*half(i)));
                    let i = v.iter().position(|v| v.as_deref() == Some(crate::install::VERSION)).or_else(|| v.iter().position(|v| v.is_some()));
                    if let Some(i) = i {
                        return Some(half(i as u64));
                    }
                }
            }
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
    smp::with_bkl(|| {
        *VERSION.g() = img.map(|i| i.version.clone());
        fs::init(img);
    });
}

/// Lo script che avvia il server X legge da qui la misura dello schermo.
pub fn set_screen(w: usize, h: usize) {
    let k = if crate::settings::SETTINGS.lock().keyboard == 0 { "it" } else { "us" };
    smp::with_bkl(|| {
        if fs::ready() {
            fs::put_file("/dev/ponte-schermo", format!("{w} {h} {k}\n").as_bytes(), 0o444);
        }
    });
}

// ---------------- elenco delle applicazioni ----------------

pub struct App {
    pub name: &'static str,
    pub group: &'static str,
    pub letter: &'static str,
    pub color: u32,
    pub cmd: &'static [&'static str],
}
const fn app(name: &'static str, group: &'static str, letter: &'static str, color: u32, cmd: &'static [&'static str]) -> App {
    App { name, group, letter, color, cmd }
}
const L: &str = "Applicazioni";
const W: &str = "Programmi Windows";
pub static APPS: [App; 11] = [
    app("Firefox", L, "F", 0xE66000, &["osu-avvia", "firefox"]),
    app("Video e musica", L, "VLC", 0xE88400, &["osu-avvia", "vlc"]),
    app("Lettore PDF", L, "PDF", 0xC03030, &["osu-avvia", "qpdfview"]),
    app("Scrittura", L, "W", 0x2060C0, &["osu-avvia", "soffice", "--writer"]),
    app("Tabelle", L, "C", 0x208040, &["osu-avvia", "soffice", "--calc"]),
    app("Presentazioni", L, "I", 0xB05020, &["osu-avvia", "soffice", "--impress"]),
    app("Shell Linux", L, ">_", 0x404860, &["osu-avvia", "xterm", "-ls"]),
    app("File Windows", W, "C:", 0x2070A0, &["osu-windows", "winefile"]),
    app("Blocco note", W, "TXT", 0x5080B0, &["osu-windows", "notepad"]),
    app("Disinstalla", W, "X", 0x806080, &["osu-windows", "uninstaller"]),
    app("Impostazioni", W, "W", 0x606878, &["osu-windows", "winecfg"]),
];

/// Tipi di file che si aprono con un'applicazione (e non nel visualizzatore interno).
pub fn opens(name: &str) -> bool {
    let e = name.rsplit('.').next().unwrap_or("");
    apps_version().is_some()
        && name.contains('.')
        && matches!(
            e,
            "exe" | "msi" | "bat" | "lnk" | "pdf" | "ps" | "djvu" | "mp4" | "mkv" | "avi" | "mov" | "webm" | "mpg" | "mpeg" | "wmv" | "flv" | "m4v" | "ts" | "ogv"
                | "mp3" | "ogg" | "oga" | "opus" | "flac" | "wav" | "m4a" | "aac" | "wma" | "mid" | "m3u" | "m3u8" | "pls" | "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "csv"
                | "ppt" | "pptx" | "odp" | "odg" | "dot" | "dotx" | "xlsm" | "sh"
        )
}
