//! Shell minimale in italiano: il primo programma interattivo del sistema.

use crate::console::{self, ACCENT, FG, OK, WARN};
use crate::print::set_color;
use crate::{interrupts, kprint, kprintln, memory};
use alloc::collections::VecDeque;
use crate::lingua::t;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use pc_keyboard::{DecodedKey, HandleControl, KeyCode, Keyboard, ScancodeSet1};
use spin::Mutex;
use x86_64::instructions::{interrupts as irq, port::Port};

pub struct BootInfo {
    pub bootloader: &'static str,
    pub bootloader_version: &'static str,
    pub firmware: &'static str,
    pub resolution: (usize, usize),
    pub memmap: &'static [&'static limine::memmap::Entry],
    pub hhdm: u64,
}

fn prompt() {
    set_color(ACCENT);
    kprint!("wolmuti ");
    set_color(crate::console::DIM);
    kprint!("{}", CWD.lock());
    set_color(FG);
    kprint!("> ");
}

/// Le frecce, nella coda dei tasti, sono due caratteri che nessuna tastiera produce.
const UP: char = '\u{F700}';
const DOWN: char = '\u{F701}';

/// Tasti destinati alla shell, in attesa che sia libera.
static TYPED: Mutex<VecDeque<char>> = Mutex::new(VecDeque::new());
static KEYS: Mutex<Option<Keyboard<crate::keyboard::Layout, ScancodeSet1>>> = Mutex::new(None);

/// L'ultimo codice era il prefisso dei tasti aggiunti.
static EXT: AtomicBool = AtomicBool::new(false);
/// Il volume prima del silenzio.
static LOUD: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(50);

fn volume(sc: u8) {
    let v = {
        let mut s = crate::settings::SETTINGS.lock();
        s.volume = match sc {
            0x30 => (s.volume + 5).min(100),
            0x2E => s.volume.saturating_sub(5),
            _ if s.volume > 0 => {
                LOUD.store(s.volume, Relaxed);
                0
            }
            _ => LOUD.load(Relaxed),
        };
        s.volume
    };
    crate::audio::VOLUME.store(v, Relaxed);
    crate::schede::SAVE.store(true, Relaxed);
    crate::gui::panel_changed();
}

static CTRL: AtomicBool = AtomicBool::new(false);
/// Ctrl+C: ferma il comando Linux in corso.
static STOP: AtomicBool = AtomicBool::new(false);

/// Ctrl+V: la prima riga degli appunti, come se fosse scritta a mano. Mai l'Invio: chi incolla
/// un comando deve poterlo leggere prima di eseguirlo.
/// Incolla chiesto dal menu del tasto destro.
pub static PASTE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn paste() {
    let text = crate::ospite::clipboard();
    if crate::gui::in_terminal() && text.trim_end().contains('\n') {
        // Piu' comandi: partono uno dopo l'altro, l'ultimo aspetta Invio.
        TYPED.lock().extend(text.trim_end().chars().filter(|c| *c == '\n' || !c.is_control()).take(8000));
        return;
    }
    for c in text.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(1000) {
        if !crate::gui::on_key(&DecodedKey::Unicode(c)) {
            TYPED.lock().push_back(c);
        }
    }
}

/// Smista la tastiera: applicazioni e finestre del desktop ricevono subito i loro tasti, quelli
/// della shell restano in coda. Si puo' chiamare anche mentre si aspetta la rete.
pub fn pump_keys() -> bool {
    let mut got = false;
    if PASTE.swap(false, Relaxed) {
        paste();
        got = true;
    }
    while let Some(sc) = interrupts::pop_scancode() {
        got = true;
        // I tasti del volume valgono ovunque.
        let loud = EXT.swap(sc == 0xE0, Relaxed) && matches!(sc, 0x20 | 0x2E | 0x30);
        let taken = crate::gui::on_scancode(sc) || loud;
        if loud {
            volume(sc);
        }
        match sc {
            0x1D | 0x9D => CTRL.store(sc == 0x1D, Relaxed),
            0x2E if CTRL.load(Relaxed) && !taken && !crate::gui::wants_ctrl() => {
                // Con del testo scelto nel Terminale Ctrl+C lo copia; senza, ferma il comando.
                if !crate::gui::term_copy() {
                    STOP.store(true, Relaxed);
                }
                continue;
            }
            0x2F if CTRL.load(Relaxed) && !taken && !crate::gui::wants_ctrl() => {
                paste();
                continue;
            }
            _ => {}
        }
        let key = {
            let mut g = KEYS.lock();
            let kb = g.get_or_insert_with(|| Keyboard::new(ScancodeSet1::new(), crate::keyboard::Layout, HandleControl::MapLettersToUnicode));
            kb.add_byte(sc).ok().flatten().and_then(|ev| kb.process_keyevent(ev))
        };
        let Some(key) = key.filter(|_| !taken) else { continue };
        for key in crate::keyboard::compose(key).into_iter().flatten() {
            if crate::gui::on_key(&key) {
                continue;
            }
            TYPED.lock().push_back(match key {
                DecodedKey::Unicode(c) => c,
                DecodedKey::RawKey(KeyCode::Return) => '\n',
                DecodedKey::RawKey(KeyCode::Backspace) => '\u{8}',
                DecodedKey::RawKey(KeyCode::ArrowUp) => UP,
                DecodedKey::RawKey(KeyCode::ArrowDown) => DOWN,
                _ => continue,
            });
        }
    }
    got
}

/// Ctrl+C premuto mentre lavorava un comando?
pub fn stopped() -> bool {
    STOP.swap(false, Relaxed)
}

/// Il pulsante Interrompi della finestra Wolmuti AI vale quanto Ctrl+C.
pub fn stop(on: bool) {
    STOP.store(on, Relaxed);
}

/// Comando confermato nella finestra Wolmuti AI: parte appena la shell e' libera, dalla cartella Dati.
pub static ASKED: Mutex<Option<String>> = Mutex::new(None);

fn asked(info: &BootInfo) {
    let Some(c) = irq::without_interrupts(|| ASKED.lock().take()) else { return };
    kprintln!("{}", c);
    let cwd = core::mem::replace(&mut *CWD.lock(), String::from("/dati"));
    irq::without_interrupts(|| *crate::print::TAPE.lock() = Some(String::new()));
    execute(&c, info);
    let out = irq::without_interrupts(|| crate::print::TAPE.lock().take()).unwrap_or_default();
    *CWD.lock() = cwd;
    prompt();
    crate::gui::assistant_ran(out);
}

/// Scrive ed esegue un comando come se fosse stato battuto (dal menu Orbita).
pub fn type_command(c: &str) {
    TYPED.lock().extend(c.chars().chain(['\n']));
}

/// Un utente e' uscito: chi entra dopo non deve trovare i suoi comandi.
pub static FORGET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Il Terminale e' stato chiuso: quando si riapre e' pulito, con i comandi di prima da richiamare con le frecce.
pub static CLOSED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// E' cambiata la lingua: il saluto iniziale, se e' ancora l'unica cosa scritta, la segue.
pub static GREET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn run(info: BootInfo) -> ! {
    let mut line = String::new();
    let mut serial_line = String::new();
    let mut blink = 0u64;
    // Comandi gia' scritti e posizione mentre li si richiama con le frecce.
    let mut history: Vec<String> = Vec::new();
    let mut at = 0;
    *CWD.lock() = String::from("/dati");
    prompt();
    loop {
        let forget = FORGET.swap(false, core::sync::atomic::Ordering::AcqRel);
        if CLOSED.swap(false, core::sync::atomic::Ordering::AcqRel) || forget {
            if forget {
                history.clear();
            }
            line.clear();
            at = history.len();
            TYPED.lock().clear();
            *CWD.lock() = String::from("/dati");
            execute("pulisci", &info);
            prompt();
        }
        if GREET.swap(false, core::sync::atomic::Ordering::AcqRel) && history.is_empty() && line.is_empty() {
            execute("pulisci", &info);
            crate::banner();
            crate::welcome();
            prompt();
        }
        let got = pump_keys();
        loop {
            let Some(c) = TYPED.lock().pop_front() else { break };
            cursor(false);
            match c {
                '\n' | '\r' => {
                    kprintln!();
                    execute(line.trim(), &info);
                    if !line.trim().is_empty() && history.last() != Some(&line) {
                        history.push(line.clone());
                        if history.len() > 100 {
                            history.remove(0);
                        }
                    }
                    at = history.len();
                    line.clear();
                    prompt();
                }
                '\u{8}' | '\u{7f}' => {
                    if line.pop().is_some() {
                        erase(1);
                    }
                }
                '\t' => {
                    let cwd = CWD.lock().clone();
                    let (new, choices) = crate::comandi::complete(&line, &cwd);
                    if choices.is_empty() {
                        replace(&mut line, new);
                    } else {
                        kprintln!();
                        for (i, c) in choices.iter().take(60).enumerate() {
                            kprint!("  {:<22}", c);
                            if i % 4 == 3 {
                                kprintln!();
                            }
                        }
                        if choices.len().min(60) % 4 != 0 {
                            kprintln!();
                        }
                        prompt();
                        kprint!("{}", line);
                    }
                }
                UP if at > 0 => {
                    at -= 1;
                    replace(&mut line, history[at].clone());
                }
                DOWN if at < history.len() => {
                    at += 1;
                    replace(&mut line, history.get(at).cloned().unwrap_or_default());
                }
                UP | DOWN => {}
                c if !c.is_control() && line.len() < 1000 => {
                    line.push(c);
                    kprint!("{}", c);
                }
                _ => {}
            }
        }
        if ASKED.lock().is_some() {
            cursor(false);
            asked(&info);
            kprint!("{}", line);
        }
        // Comandi dalla porta seriale: utile per le prove e la diagnosi.
        while let Some(b) = crate::serial::read() {
            match b {
                b'\r' | b'\n' => {
                    let l = core::mem::take(&mut serial_line);
                    kprintln!("{}", l);
                    // La seriale non deve scavalcare la password di chi usa il computer.
                    if crate::gui::locked() {
                        say!("Prima entra dalla schermata del desktop.", "Log in on the desktop first.");
                    } else {
                        execute(l.trim(), &info);
                    }
                    prompt();
                }
                _ => serial_line.push(b as char),
            }
        }
        // Cursore lampeggiante (2 volte al secondo).
        let t = interrupts::uptime_ms() / 500;
        if t != blink || got {
            blink = t;
            cursor(t % 2 == 0);
        }
        pulse();
        crate::negozio::tick();
    }
}

/// Porta avanti la copia dei file e ne mostra l'avanzamento.
fn copy_tick() {
    if crate::copia::busy() {
        static SHOWN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
        let end = crate::copia::tick().map(|r| r.map_err(crate::lingua::err));
        if let Some(r) = &end {
            crate::backup::ended(r);
        }
        let now = crate::interrupts::uptime_ms();
        if end.is_some() || now > SHOWN.load(core::sync::atomic::Ordering::Relaxed) {
            SHOWN.store(now + 300, core::sync::atomic::Ordering::Relaxed);
            crate::gui::copy_changed(end);
        }
    }
}

/// Un giro di tutto cio' che deve andare avanti anche durante un lavoro lungo.
/// Anche la tastiera passa di qui: mentre un comando gira o lo Store installa, si scrive nelle altre finestre.
pub fn pulse() {
    pump_keys();
    crate::net::poll();
    crate::audio::tick();
    crate::parla::tick();
    crate::usb::suono::tick();
    crate::dente::legame::settle();
    crate::store::tick();
    crate::raid::tick();
    crate::smb::tick();
    crate::condividi::tick();
    crate::lontano::tick();
    crate::telefono::tick();
    crate::ospite::tick();
    copy_tick();
    crate::zip::tick();
    crate::backup::tick();
    crate::intera::tick();
    if let Some((root, list, seen, done)) = crate::cerca::tick() {
        crate::gui::found(&root, list, seen, done);
    }
    crate::gui::poll();
    crate::gui::browser_tick();
    crate::aggiorna::tick();
    crate::servizi::tick();
    crate::ia::tick();
    crate::guardia::tick();
    crate::process::relax();
}

/// Cancella gli ultimi `n` caratteri scritti.
fn erase(n: usize) {
    for _ in 0..n {
        irq::without_interrupts(|| {
            if let Some(c) = console::CONSOLE.lock().as_mut() {
                c.backspace();
            }
        });
        crate::serial_backspace();
    }
}

fn replace(line: &mut String, new: String) {
    erase(line.chars().count());
    kprint!("{}", new);
    *line = new;
}

fn cursor(on: bool) {
    irq::without_interrupts(|| {
        if let Some(c) = console::CONSOLE.lock().as_mut() {
            c.draw_cursor(on);
        }
    });
    crate::gui::TERM.store(true, core::sync::atomic::Ordering::Release);
}

/// Altri nomi, per chi arriva da altri sistemi, e le parole chiave inglesi dei comandi.
const ALIASES: [(&str, &str); 12] = [
    ("?", "aiuto"), ("dir", "ls"), ("vai", "cd"), ("dove", "pwd"), ("leggi", "cat"), ("cp", "copia"), ("mv", "rinomina"), ("ren", "rinomina"),
    ("cls", "pulisci"), ("processes", "ps"), ("guida", "manuale"), ("guide", "manuale"),
];
const WORDS_EN: [(&str, &str, &str); 22] = [
    ("ripristina", "all", "tutti"),
    ("store", "search", "cerca"), ("store", "install", "installa"), ("store", "remove", "togli"), ("store", "update", "aggiorna"), ("store", "components", "componenti"),
    ("rete", "search", "cerca"), ("rete", "add", "aggiungi"), ("rete", "login", "accedi"),
    ("pacchetti", "list", "elenco"), ("pacchetti", "install", "installa"), ("pacchetti", "remove", "rimuovi"), ("pacchetti", "installed", "installati"),
    ("pacchetti", "source", "sorgente"), ("pacchetti", "sources", "sorgenti"),
    ("aggiorna", "search", "cerca"), ("aggiorna", "install", "installa"), ("aggiorna", "back", "indietro"), ("aggiorna", "app-back", "app-indietro"),
    ("aggiorna", "key", "chiave"), ("installa", "confirm", "conferma"), ("installa", "update", "aggiorna"),
];

fn install_progress() {
    let mut last = String::new();
    while crate::install::tick() {
        if let Some((t, p)) = crate::install::progress_text() {
            let line = alloc::format!("  {} ({}%)", t, p);
            if line != last {
                kprintln!("{}", line);
                last = line;
            }
        }
    }
    if let Some((t, _)) = crate::install::progress_text() {
        kprintln!("{}", t);
    }
}

/// Una riga scritta nel Terminale: un comando nostro, o uno di Linux, Windows o Mac.
fn execute(cmd: &str, info: &BootInfo) {
    use crate::altri::{To, translate};
    let cmd = cmd.trim();
    let (name, arg) = cmd.split_once(' ').unwrap_or((cmd, ""));
    // Dentro una cartella copia e sposta il nostro comando, che mostra l'avanzamento; con un nome nuovo ci pensa la shell.
    let to = match &*name.to_ascii_lowercase() {
        "cp" | "copy" => "copia",
        "mv" | "move" => "sposta",
        _ => "",
    };
    if !to.is_empty() && !arg.contains(['*', '?', '>', '|']) && !arg.split(' ').any(|a| a.starts_with('-') || (a.starts_with('/') && a.len() < 3)) {
        if let Some((a, b)) = pair(arg) {
            let (a, b) = (path(&crate::altri::path(&a)), path(&crate::altri::path(&b)));
            if crate::vfs::with(|v| v.list(&b)).is_ok() {
                return copy(&a, &b, to == "sposta");
            }
            if is_linux(name) || name.eq_ignore_ascii_case("copy") || name.eq_ignore_ascii_case("move") {
                return linux(&alloc::format!("{} {} {}", if to == "copia" { "cp -r" } else { "mv" }, quoted(&a), quoted(&b)));
            }
        }
    }
    let root = crate::vfs::with(|v| v.cred.uid) == 0;
    match translate(cmd, root, &is_linux) {
        None => ours(cmd, info),
        Some(To::Ours(c)) => ours(&c, info),
        Some(To::Shell(c)) => linux(&c),
        Some(To::Clip(c)) => {
            linux(&alloc::format!("{{ {c}\n}} > /tmp/.appunti"));
            match crate::fs::lookup("/tmp/.appunti").and_then(|n| n.bytes().ok()) {
                Some(d) => crate::ospite::copy(&String::from_utf8_lossy(&d)),
                None => err(t("non riesco a copiare negli appunti", "cannot copy to the clipboard")),
            }
        }
        Some(To::Window(w)) => crate::gui::window(w),
        Some(To::Start(w)) => start(&w),
        Some(To::Say(it, en)) => explain(&it, &en),
    }
}

/// Una spiegazione di altri.rs. Quelle che cominciano con il nome del comando si traducono senza di lui.
fn explain(it: &str, en: &str) {
    if let Some((name, p)) = en.split_once("' comes from the Store: type 'store install ") {
        let (name, p) = (name.trim_start_matches('\''), p.trim_end_matches("'."));
        return say!("'{}' si aggiunge dallo Store: scrivi 'store installa {}'.", "'{}' comes from the Store: type 'store install {}'.", name, p);
    }
    match (it.split_once("' "), en.split_once("' ")) {
        (Some((name, i)), Some((_, e))) if name.starts_with('\'') => kprintln!("{}' {}", name, t(i, e)),
        _ => kprintln!("{}", t(it, en)),
    }
}

/// Un percorso per la shell, tutto fra apici.
fn quoted(s: &str) -> String {
    alloc::format!("'{}'", s.replace('\'', "'\\''"))
}

/// Quello che fanno `start` di Windows e `open` del Mac: un indirizzo, un file o un programma.
fn start(w: &str) {
    let p = path(w);
    if w.contains("://") || w.starts_with("www.") {
        crate::gui::open_browser(Some(w));
    } else if crate::vfs::with(|v| v.exists(&p)) {
        crate::gui::open_path(&p);
    } else {
        let low = w.to_lowercase();
        let low = low.strip_suffix(".exe").or(low.strip_suffix(".app")).unwrap_or(&low);
        let list = crate::launch::programs();
        match list.iter().find(|p| p.name.to_lowercase() == low).or_else(|| list.iter().find(|p| p.name.to_lowercase().contains(low))) {
            Some(p) => {
                say!("Apro {}.", "Opening {}.", p.name);
                crate::gui::run_later(p.run.clone());
            }
            None => err(&tf!("non trovo un file o un programma che si chiama {}", "no file or program is called {}", w)),
        }
    }
}

fn ours(cmd: &str, info: &BootInfo) {
    let (name, arg) = match cmd.split_once(' ') {
        Some((a, b)) => (a, b.trim()),
        None => (cmd, ""),
    };
    let name = ALIASES.iter().find(|x| x.0 == name).map(|x| x.1).or_else(|| crate::comandi::canonical(name)).unwrap_or(name);
    let (word, rest) = arg.split_at(arg.find(' ').unwrap_or(arg.len()));
    let translated = WORDS_EN.iter().find(|x| x.0 == name && x.1 == word).map(|x| alloc::format!("{}{}", x.2, rest));
    let arg = translated.as_deref().unwrap_or(arg);
    // Una riga da shell (con | > &&) la capisce bash, anche se comincia con un nome che è pure nostro.
    let first = cmd.split(' ').next().unwrap_or("");
    if [" | ", " > ", " >> ", " && "].iter().any(|x| cmd.contains(x)) && is_linux(first) {
        return linux(cmd);
    }
    match name {
        "" => {}
        "aiuto" if matches!(arg, "windows" | "mac" | "linux" | "powershell") => {
            say!("I comandi di Windows, Mac e Linux si scrivono come sull'altro sistema:", "Windows, Mac and Linux commands are typed as on the other system:");
            for (n, l) in crate::altri::examples() {
                set_color(ACCENT);
                kprint!("  {:<12}", n);
                set_color(FG);
                kprintln!("{}", l);
            }
            say!("Dischi di Windows: D: e C:\\Users sono i tuoi documenti, Z: tutto il sistema.", "Windows drives: D: and C:\\Users are your documents, Z: is the whole system.");
        }
        // I comandi di Linux si spiegano da soli.
        "aiuto" if !arg.contains(' ') && crate::comandi::canonical(arg).is_none() && is_linux(arg) => linux(&alloc::format!("{arg} --help 2>&1")),
        "aiuto" if crate::altri::names().any(|n| n.eq_ignore_ascii_case(arg)) && crate::comandi::canonical(arg).is_none() => {
            say!("'{}' funziona come nel suo sistema, nelle forme più comuni. 'aiuto windows' mostra gli altri.", "'{}' works as in its own system, in its most common forms. 'help windows' shows the others.", arg);
        }
        "aiuto" => crate::comandi::help(arg),
        "manuale" => {
            crate::gui::open_browser(Some(t("about:manuale", "about:manual")));
            say!("Apro il manuale.", "Opening the manual.");
        }
        "info" => sysinfo(info),
        "mem" => mem(),
        "mappa" => memmap(info),
        "cpu" => cpu(),
        // Per le prove: il calcolo della cifratura del disco, su un disco in memoria.
        "prova-cifratura" => match crate::serratura::selftest() {
            Ok(()) => kprintln!("cifratura del disco: prove riuscite"),
            Err(e) => kprintln!("cifratura del disco: {}", e),
        },
        // Per le prove: tempo di disegno della scrivania.
        "misura-schermo" => match crate::gui::bench() {
            Some((all, small)) => kprintln!("schermo intero {} us, riquadro 200x200 {} us", all, small),
            None => kprintln!("-"),
        },
        "tempo" | "uptime" => {
            let ms = interrupts::uptime_ms();
            say!("Acceso da {}.{:02} secondi ({} tick del timer)", "On for {}.{:02} seconds ({} timer ticks)", ms / 1000, (ms % 1000) / 10, interrupts::TICKS.load(core::sync::atomic::Ordering::Relaxed));
        }
        "eco" | "echo" => kprintln!("{}", arg),
        "alloca" => alloc_test(arg),
        "frame" => {
            match memory::alloc_frame() {
                Some(p) => {
                    say!("Frame fisico da 4 KiB: {:#x} (subito restituito)", "4 KiB physical frame: {:#x} (returned at once)", p);
                    memory::decref(p);
                }
                None => say!("Memoria fisica esaurita", "Out of physical memory"),
            }
        }
        "colori" => colors(),
        "programmi" => {
            for p in crate::launch::programs().iter().filter(|p| !p.hidden) {
                set_color(ACCENT);
                kprint!("  {:<32}", p.name);
                set_color(FG);
                kprintln!("{}", p.origin.name());
            }
            say!("Si aprono con 'start' e il nome, oppure dal menu Orbita.", "Open them with 'start' and the name, or from the Orbita menu.");
            say!("Prove del nucleo, con 'esegui': {}", "Kernel tests, with 'run': {}", crate::programs::PROGRAMS.iter().map(|p| p.0).collect::<Vec<_>>().join(", "));
        }
        "esegui" | "run" => match crate::programs::find(arg).map(alloc::borrow::Cow::Borrowed).or_else(|| crate::pkg::load(arg).map(alloc::borrow::Cow::Owned)) {
            Some(img) => match crate::process::spawn(arg, &img) {
                Ok(pid) => say!("[avviato '{}' come processo {}]", "[started '{}' as process {}]", arg, pid),
                Err(e) => {
                    set_color(WARN);
                    say!("Impossibile avviare '{}': {}", "Cannot start '{}': {}", arg, e);
                    set_color(FG);
                }
            },
            None if crate::vfs::with(|v| v.exists(&path(arg)) && v.list(&path(arg)).is_err()) => start(arg),
            None => {
                set_color(WARN);
                say!("Programma '{}' non trovato. Scrivi 'programmi' per l'elenco.", "Program '{}' not found. Type 'programs' for the list.", arg);
                set_color(FG);
            }
        },
        "ps" => ps(),
        "linux" | "sh" => linux(arg),
        "traccia" => {
            let on = !crate::syscall::TRACE.load(core::sync::atomic::Ordering::Relaxed);
            crate::syscall::TRACE.store(on, core::sync::atomic::Ordering::Relaxed);
            say!("Traccia delle chiamate di sistema: {}", "System call trace: {}", if on { t("attiva", "on") } else { t("spenta", "off") });
        }
        "rete" if arg.starts_with("cerca") => {
            crate::smb::search();
            crate::smb::tick();
            match crate::smb::list("") {
                Ok(l) if !l.is_empty() => l.iter().for_each(|e| kprintln!("  /rete/{}", e.name)),
                _ => say!("Nessun computer condivide cartelle in questa rete.", "No computer shares folders on this network."),
            }
        }
        "rete" if arg.starts_with("aggiungi ") => match crate::smb::add_now(arg[9..].trim()) {
            Ok(n) => say!("Trovato: /rete/{n}", "Found: /rete/{n}"),
            Err(e) => say!("Non riuscito: {e}", "Failed: {e}"),
        },
        "rete" if arg.starts_with("accedi ") => {
            let v: Vec<&str> = arg.split_whitespace().skip(1).collect();
            match v[..] {
                [pc, utente] => kprintln!("{}", crate::smb::login(pc, utente, "").map(|_| t("Accesso riuscito.", "Signed in.")).unwrap_or_else(|e| e)),
                [pc, utente, pass] => kprintln!("{}", crate::smb::login(pc, utente, pass).map(|_| t("Accesso riuscito.", "Signed in.")).unwrap_or_else(|e| e)),
                _ => say!("Uso: rete accedi <computer> <utente> <password>", "Usage: network login <computer> <user> <password>"),
            }
        }
        "rete" | "net" => match arg.strip_prefix("dns") {
            Some(list) if !list.trim().is_empty() => {
                let ips: Vec<core::net::Ipv4Addr> = list.split_whitespace().filter_map(|a| a.parse().ok()).collect();
                if ips.is_empty() {
                    err(t("uso: rete dns <indirizzo> [altro indirizzo]", "usage: network dns <address> [another address]"));
                } else {
                    report(crate::net::set_dns(&ips));
                }
            }
            _ => net_status(),
        },
        "ping" => ping(arg),
        "condividi" => {
            use crate::condividi as c;
            if !arg.is_empty() && !crate::utenti::current().admin {
                err(t("Serve un amministratore.", "An administrator is needed."));
                return;
            }
            let (first, rest) = arg.split_once(' ').unwrap_or((arg, ""));
            match first {
                "" => {}
                "password" => report(c::set_key(crate::utenti::uid(), rest.trim())),
                "togli" => report(match c::shares().iter().position(|s| s.name.to_lowercase() == rest.trim().to_lowercase()) {
                    Some(i) => c::unshare(i),
                    None => Err("cartella non trovata"),
                }),
                "accendi" | "spegni" => report(c::set_on(first == "accendi")),
                _ => {
                    let p = path(arg);
                    report(c::share(&p, p.rsplit('/').next().unwrap_or("")));
                }
            }
            c::describe().lines().for_each(|l| kprintln!("{l}"));
        }
        "risolvi" | "nslookup" => match crate::net::resolve(arg) {
            Ok(ip) => kprintln!("{} -> {}", arg, ip),
            Err(e) => err(e),
        },
        "scarica" | "wget" => download(arg),
        "naviga" | "browser" => {
            crate::gui::open_browser(if arg.is_empty() { None } else { Some(arg) });
            say!("Apro il Navigatore.", "Opening the Navigator.");
        }
        "pacchetti" | "pkg" => packages(arg),
        "store" => store(arg),
        "pci" => {
            for d in crate::pci::scan() {
                let drv = if crate::nic::supported(&d).is_some() { "  [driver]" } else { "" };
                kprintln!("  {:02x}:{:02x}.{} {:04x}:{:04x} {}{}", d.bus, d.dev, d.func, d.vendor, d.device, crate::pci::class_name(d.class, d.subclass), drv);
            }
        }
        "uccidi" | "kill" => match arg.parse::<u32>() {
            Ok(pid) if pid > 0 && crate::process::kill(pid) => say!("Processo {} terminato.", "Process {} ended.", pid),
            _ => say!("Nessun processo utente con pid '{}'.", "No user process with pid '{}'.", arg),
        },
        "pulisci" | "clear" | "cls" => irq::without_interrupts(|| {
            if let Some(c) = console::CONSOLE.lock().as_mut() {
                c.clear();
            }
        }),
        "riavvia" | "reboot" => {
            say!("Riavvio...", "Restarting...");
            crate::reboot()
        }
        "ls" => fs_ls(&path(arg)),
        "cd" => {
            // Senza cartella si torna ai propri dati.
            let p = if arg.is_empty() || arg == "~" { String::from("/dati") } else { path(arg) };
            match crate::vfs::with(|v| v.list(&p)) {
                Ok(_) => *CWD.lock() = p,
                Err(e) => err(e),
            }
        }
        "pwd" => kprintln!("{}", CWD.lock()),
        "cat" => match crate::vfs::with(|v| v.read(&path(arg))) {
            Ok(d) => kprintln!("{}", String::from_utf8_lossy(&d[..d.len().min(4096)])),
            Err(e) => err(e),
        },
        "rinomina" => match arg.split_once(' ') {
            Some((p, n)) => report(crate::vfs::with(|v| v.rename(&path(p), n))),
            None => err(t("uso: rinomina <percorso> <nuovo nome>", "usage: rename <path> <new name>")),
        },
        "mkdir" | "rm" | "cestina" | "apri" if arg.is_empty() => crate::comandi::help(name),
        "mkdir" => report(crate::vfs::with(|v| v.mkdir(&path(arg)))),
        "rm" => {
            crate::guardia::keep_before(&path(arg), true);
            report(crate::vfs::with(|v| v.remove(&path(arg))))
        }
        "ripristina" => restore(arg),
        "appunti" if arg.is_empty() => match crate::ospite::clipboard() {
            s if s.is_empty() => say!("Gli appunti sono vuoti.", "The clipboard is empty."),
            s => kprintln!("{}", s),
        },
        "appunti" => crate::ospite::copy(arg),
        "cestina" => match crate::vfs::with(|v| v.trash(&path(arg))) {
            Ok(true) => say!("Spostato nel Cestino.", "Moved to the Trash."),
            Ok(false) => say!("Eliminato.", "Deleted."),
            Err(e) => err(e),
        },
        "copia" | "sposta" => match pair(arg) {
            Some((from, to)) => copy(&path(&from), &path(&to), name == "sposta"),
            None => crate::comandi::help(name),
        },
        "espelli" if arg.is_empty() => crate::comandi::help(name),
        "espelli" => match crate::esterni::eject(arg.trim_start_matches("/esterni/").trim_matches(['/', '"', '\''])) {
            Ok(()) => say!("Ora si può staccare.", "It is now safe to unplug it."),
            Err(e) => err(e),
        },
        "ia" | "calcola" | "cerca" | "modifica" | "stampa" if arg.is_empty() => crate::comandi::help(name),
        "calcola" => match crate::gui::calcola::compute(&arg.replace("sqrt", "√")) {
            Ok(s) => kprintln!("{}", s),
            Err(e) => err(e),
        },
        "ia" => {
            STOP.store(false, Relaxed);
            let cwd = CWD.lock().clone();
            if let Some(c) = crate::ia::ask(arg, &cwd) {
                // Senza Invio: chi legge decide.
                TYPED.lock().extend(c.chars());
            }
        }
        "schermata" => crate::gui::take_shot(),
        "modifica" => crate::gui::open_note(&path(unquoted(arg))),
        "stampa" if matches!(arg.split(' ').next(), Some("aggiungi" | "add")) => match crate::stampa::add(arg.split_once(' ').map(|a| a.1).unwrap_or("")) {
            Ok(s) => kprintln!("{}", s),
            Err(e) => err(&e),
        },
        "stampa" => {
            say!("Preparo e mando alla stampante...", "Preparing and sending to the printer...");
            match crate::stampa::print(crate::stampa::What::File(path(unquoted(arg)))) {
                Ok(s) => kprintln!("{}", s),
                Err(e) => err(&e),
            }
        }
        "backup" if matches!(arg.split(' ').next(), Some("computer" | "copie" | "copies" | "apri" | "open" | "controlla" | "check" | "torna" | "bring" | "tieni" | "keep" | "ogni" | "every")) => whole_copy(arg),
        "backup" => {
            match if matches!(arg, "riprendi" | "restore") { crate::backup::restore() } else { crate::backup::start() } {
                Ok(()) => wait_copy(),
                Err(e) => err(&e),
            }
        }
        "cerca" => {
            crate::cerca::start(&CWD.lock().clone(), unquoted(arg));
            while let Some((_, list, seen, done)) = crate::cerca::tick() {
                if done {
                    for e in &list {
                        kprintln!("  {}", e.name);
                    }
                    say!("Trovati {} su {} file.", "Found {} of {} files.", list.len(), seen);
                }
                crate::gui::poll();
            }
        }
        "impronta" if arg.is_empty() => crate::comandi::help(name),
        "impronta" => match fingerprint(&path(unquoted(arg))) {
            Ok(s) => kprintln!("{}", s),
            Err(e) => err(e),
        },
        "apri" => {
            let p = path(arg);
            if crate::vfs::with(|v| v.exists(&p)) {
                crate::gui::open_path(&p);
                say!("Apro {}.", "Opening {}.", p);
            } else {
                err("file non trovato");
            }
        }
        "scrivi" => match arg.split_once(' ') {
            Some((p, t)) => {
                crate::guardia::keep_before(&path(p), false);
                report(crate::vfs::with(|v| v.write(&path(p), alloc::format!("{t}\n").as_bytes())))
            }
            None => err(t("uso: scrivi <percorso> <testo>", "usage: write <path> <text>")),
        },
        "permessi" | "chmod" => match arg.split_once(' ') {
            Some((m, p)) => match u16::from_str_radix(m, 8) {
                Ok(perm) => report(crate::vfs::with(|v| v.chmod(&path(p), perm))),
                Err(_) => err(t("uso: permessi <ottale, es. 640> <percorso>", "usage: chmod <octal, e.g. 640> <path>")),
            },
            None => err(t("uso: permessi <ottale, es. 640> <percorso>", "usage: chmod <octal, e.g. 640> <path>")),
        },
        "chi" | "whoami" => {
            let c = crate::vfs::with(|v| v.cred);
            kprintln!("{} (uid {}, gid {})", crate::vfs::user_name(c.uid), c.uid, c.gid);
        }
        "admin" => {
            let u = crate::utenti::current();
            if crate::vfs::with(|v| v.cred.uid) != 0 && (!u.admin || u.locked()) {
                return err(t("si diventa amministratore dal pannello di controllo, con la password", "become an administrator from the control panel, with your password"));
            }
            let now_admin = crate::vfs::with(|v| {
                v.cred = if v.cred.uid == 0 { crate::utenti::cred() } else { crate::ufs::ROOT_CRED };
                v.cred.uid == 0
            });
            kprintln!("{}", if now_admin { t("Ora sei amministratore: attenzione, puoi modificare i file di sistema.", "You are now an administrator: careful, you can change system files.") } else { t("Sei tornato utente normale.", "You are a normal user again.") });
        }
        "errori" | "errors" => {
            // Lo scrive osu-windows quando un programma si chiude da solo.
            let f = alloc::format!("{}/.programmi/errori.log", crate::utenti::home());
            match crate::smp::with_bkl(|| crate::fs::lookup(&f).and_then(|n| n.prepare().ok().and_then(|_| n.bytes().ok()).map(|b| b.to_vec()))) {
                Some(b) if !b.is_empty() => kprintln!("{}", String::from_utf8_lossy(&b).trim_end()),
                _ => say!("Nessun programma si è chiuso da solo.", "No program has closed by itself."),
            }
        }
        "usb" => {
            let l = crate::usb::names();
            if l.is_empty() {
                say!("Nessun dispositivo USB collegato.", "No USB device connected.");
            }
            for n in l {
                kprintln!("  {}", n);
            }
        }
        "dischi" => {
            for d in crate::ide::DRIVES.lock().iter() {
                kprintln!("  {:?} {:<28} {} MiB", d.kind, d.model, d.sectors / 2048);
            }
            for i in crate::esterni::infos() {
                kprintln!("  /esterni/{:<19} {} {}{}", i.name, i.kind, crate::gui::human(i.total), if i.writable { "" } else { t(", sola lettura", ", read only") });
            }
        }
        "installa" => match crate::install::can_install() {
            _ if arg == "aggiorna" && crate::install::BOOT_SLOT.lock().is_some() => say!(
                "Questo sistema è già installato e in uso. Per aggiornarlo da Internet scrivi 'aggiorna'; per aggiornarlo dal CD avvia il computer dal CD e scegli Aggiorna un'installazione.",
                "This system is already installed and running. To update it from the Internet type 'update'; to update it from the CD start the computer from the CD and choose Update an installation."
            ),
            _ if arg == "aggiorna" => {
                crate::install::start_upgrade();
                install_progress();
            }
            Err(e) => err(&e),
            Ok(d) if arg == "conferma" => {
                say!("Installo su {} ({} MiB)...", "Installing on {} ({} MiB)...", d.model.clone(), d.sectors / 2048);
                crate::install::start(crate::install::Plan::whole(d));
                install_progress();
            }
            Ok(d) => {
                set_color(WARN);
                say!("Il disco {} ({} MiB) verrà cancellato del tutto.", "The disk {} ({} MiB) will be completely erased.", d.model, d.sectors / 2048);
                set_color(FG);
                if let Some((_, v)) = crate::install::installed_version() {
                    say!("Sul disco c'è già Wolmuti OS {}: 'installa aggiorna' lo porta alla {} tenendo documenti, impostazioni e utenti.", "Wolmuti OS {} is already on the disk: 'install update' brings it to {} and keeps documents, settings and users.", v, crate::install::VERSION);
                }
                say!("È una versione beta, solo per studio e test, senza garanzia: scrivendo 'installa conferma' la accetti e procedi.", "This is a beta version, for study and testing only, without warranty: type 'install confirm' to accept and proceed.");
            }
        },
        "versioni" => match crate::install::read_slots() {
            Some(sl) => {
                let booted = crate::install::booted(&sl);
                for slot in ['a', 'b'] {
                    let half = crate::install::apps_half(slot).map(|h| tf!(", applicazioni nella copia {}", ", apps in copy {}", h + 1)).unwrap_or_default();
                    kprintln!("Slot {}: {}{}{}", slot.to_ascii_uppercase(), sl.version(slot), half, if booted == slot { t("  (in uso)", "  (in use)") } else { "" });
                }
                say!("Al prossimo avvio: slot {}", "Next start: slot {}", sl.active.to_ascii_uppercase());
                say!("Applicazioni in uso: {}", "Apps in use: {}", crate::launch::version_text());
            }
            None => err(t("il sistema non è installato su disco", "the system is not installed on a disk")),
        },
        "cambiaslot" => match crate::install::rollback() {
            Ok(m) => kprintln!("{}", m),
            Err(e) => err(e),
        },
        "aggiorna" => update(arg),
        "provagiornale" => {
            let r = crate::vfs::with(|v| v.system.as_mut().ok_or(t("sistema non montato", "system not mounted"))?.simulate_crash("/registro/prova.txt", crate::ufs::ROOT_CRED, b"scritto durante un crash simulato\n"));
            match r {
                Ok(n) => say!("Scritti giornale e commit ({} blocchi) senza aggiornare il file system. Riavvia: il giornale verrà rigiocato e /sistema/registro/prova.txt apparirà.", "Journal and commit written ({} blocks) without updating the file system. Restart: the journal will be replayed and /sistema/registro/prova.txt will appear.", n),
                Err(e) => err(e),
            }
        }
        "spegni" | "shutdown" => shutdown(),
        "panico" => panic!("panico richiesto dall'utente (test del gestore errori)"),
        #[cfg(target_arch = "x86_64")]
        "int3" => x86_64::instructions::interrupts::int3(),
        // I comandi Linux si scrivono come gli altri.
        // I programmi con finestre si aprono a parte: il Terminale resta libero.
        _ if let Some(p) = crate::launch::programs().into_iter().find(|p| p.run.len() > 1 && p.run[0] == "osu-avvia" && p.run[1] == name) => {
            let mut v = p.run;
            v.truncate(2);
            v.extend(arg.split_whitespace().map(|a| if a.starts_with('-') || a.contains("://") { String::from(a) } else { path(a) }));
            say!("Apro {}.", "Opening {}.", p.name);
            crate::gui::run_later(v);
        }
        _ if is_linux(name) => linux(cmd),
        _ => crate::comandi::unknown(name),
    }
}

/// Cartella in cui si trova la shell.
static CWD: Mutex<String> = Mutex::new(String::new());

fn path(p: &str) -> String {
    crate::comandi::absolute(&CWD.lock(), unquoted(p))
}

fn unquoted(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))).unwrap_or(s)
}

/// Due percorsi; quelli con gli spazi vanno tra virgolette.
fn pair(arg: &str) -> Option<(String, String)> {
    let arg = arg.trim();
    let (a, b) = match arg.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        Some(q) => arg[1..].split_once(q)?,
        None => arg.split_once(' ')?,
    };
    let b = unquoted(b);
    (!a.is_empty() && !b.is_empty()).then(|| (String::from(a), String::from(b)))
}

/// SHA-256 di un file, letto a pezzi.
fn fingerprint(p: &str) -> Result<String, &'static str> {
    use sha2::{Digest, Sha256};
    let (size, dev) = crate::vfs::with(|v| v.open_extents(p))?;
    let (mut h, mut at, mut buf) = (Sha256::new(), 0, alloc::vec![0u8; 1 << 20]);
    while at < size {
        let n = (size - at).min(1 << 20) as usize;
        dev.read(at / 512, &mut buf[..n.next_multiple_of(512)])?;
        h.update(&buf[..n]);
        at += n as u64;
    }
    Ok(h.finalize().iter().map(|b| alloc::format!("{b:02x}")).collect())
}

/// I comandi di BusyBox, che ci sono anche senza i componenti Linux.
const COMMANDS: &str = "/usr/lib/osu-comandi/";

fn is_linux(name: &str) -> bool {
    !name.is_empty() && (name.contains('/') || ["/usr/local/bin/", "/usr/bin/", "/usr/sbin/", COMMANDS].iter().any(|d| crate::fs::lookup(&alloc::format!("{d}{name}")).is_some()))
}

/// La copia dell'intero computer: fa, elenca, apre, controlla, riporta su un disco.
fn whole_copy(arg: &str) {
    use crate::intera;
    let mut w = arg.splitn(4, ' ');
    let (what, a, b, c) = (w.next().unwrap_or(""), w.next().unwrap_or(""), w.next().unwrap_or(""), w.next().unwrap_or(""));
    let wait = || {
        let (mut last, mut next) = (String::new(), 0);
        while intera::busy() {
            let now = crate::interrupts::uptime_ms();
            if let Some(p) = intera::progress().filter(|p| *p != last && now > next) {
                kprintln!("  {}", p);
                (last, next) = (p, now + 2000);
            }
            if let Some(r) = intera::step() {
                match r {
                    Ok(s) => kprintln!("{}", s),
                    Err(e) => err(&e),
                }
            }
            crate::gui::poll();
        }
    };
    if what == "computer" {
        // Con un posto dopo, lo sceglie; se no usa quello del Pannello.
        let place = unquoted(arg["computer".len()..].trim());
        if !place.is_empty() {
            if let Err(e) = intera::change(|c| c.place = path(place)) {
                return err(e);
            }
        }
        return match intera::start() {
            Ok(()) => wait(),
            Err(e) => err(&e),
        };
    }
    if matches!(what, "tieni" | "keep" | "ogni" | "every") {
        let keep = matches!(what, "tieni" | "keep");
        let Some(n) = a.parse::<u32>().ok().filter(|n| *n <= 365 && (*n > 0 || !keep)) else {
            return err(t("scrivi un numero: 'backup tieni 14' oppure 'backup ogni 1' (giorni, 0 solo a mano)", "type a number: 'backup keep 14' or 'backup every 1' (days, 0 only by hand)"));
        };
        return report(intera::change(|c| if keep { c.keep = n } else { c.every = n }));
    }
    let l = intera::points(&intera::places(&CWD.lock().clone()));
    if matches!(what, "copie" | "copies") {
        for (i, p) in l.iter().enumerate() {
            kprintln!("  {}. {}{}", i + 1, p.text(), if p.locked { t(", con password", ", with a password") } else { "" });
        }
        if l.is_empty() {
            say!("Nessuna copia: collega il disco che le contiene.", "No copies: plug in the disk that holds them.");
        }
        return;
    }
    let Some(p) = a.parse::<usize>().ok().and_then(|n| l.get(n.wrapping_sub(1))) else {
        return err(t("scrivi il numero della copia: li elenca 'backup copie'", "type the number of the copy: 'backup copies' lists them"));
    };
    match what {
        "apri" | "open" => match intera::browse(p, b) {
            Ok(d) => say!("I documenti della copia sono in {}.", "The documents of the copy are in {}.", d),
            Err(e) => err(&e),
        },
        "controlla" | "check" => match intera::check(p, b) {
            Ok(()) => wait(),
            Err(e) => err(&e),
        },
        _ => {
            let (yes, password) = if matches!(b, "conferma" | "confirm") { (true, c) } else { (false, b) };
            match crate::install::can_install() {
                Err(e) => err(&e),
                Ok(d) if yes => match intera::restore(p, password, &d) {
                    Ok(()) => {
                        crate::install::start_restore(&d);
                        install_progress();
                    }
                    Err(e) => err(&e),
                },
                Ok(d) => {
                    set_color(WARN);
                    say!("Il disco {} ({} MiB) verrà cancellato del tutto.", "The disk {} ({} MiB) will be completely erased.", d.model, d.sectors / 2048);
                    set_color(FG);
                    say!("Per procedere scrivi 'backup torna {} conferma', seguito dalla password se la copia ne ha una.", "To proceed type 'backup bring {} confirm', followed by the password if the copy has one.", a);
                }
            }
        }
    }
}

/// Porta in fondo la copia cominciata, con il desktop vivo.
fn wait_copy() {
    let mut next = 0;
    while crate::copia::busy() {
        if let Some(r) = crate::copia::tick() {
            match &r {
                Ok(s) => kprintln!("{}", s),
                Err(e) => err(e),
            }
            crate::backup::ended(&r.map_err(crate::lingua::err));
        }
        let now = crate::interrupts::uptime_ms();
        if now > next {
            next = now + 200;
            crate::gui::poll();
        }
    }
}

fn copy(from: &str, to: &str, moving: bool) {
    let folder = |p: &str| crate::vfs::with(|v| v.list(p).is_ok());
    if folder(to) || moving || folder(from) {
        // Una destinazione che non c'e' ancora diventa una cartella nuova.
        let r = if folder(to) { Ok(()) } else { crate::vfs::with(|v| v.mkdir(to)) };
        if let Err(e) = r.and_then(|_| crate::copia::start(&[String::from(from)], to, moving)) {
            return err(e);
        }
        wait_copy();
        return;
    }
    let r = crate::vfs::with(|v| {
        let to = if v.list(to).is_ok() { crate::vfs::join(to, from.rsplit('/').next().unwrap_or("")) } else { String::from(to) };
        if to == from {
            return Err("la copia ha lo stesso nome dell'originale");
        }
        let d = v.read(from)?;
        v.write(&to, &d)
    });
    report(r)
}

fn restore(arg: &str) {
    use crate::guardia;
    let l = guardia::copies();
    let r = match arg {
        "" => {
            for (i, c) in l.iter().enumerate() {
                let d = crate::time::local(c.when);
                kprintln!("  {:>3}  {:02}/{:02} {:02}:{:02}  {:>8}  {}", i + 1, d.day, d.month, d.hour, d.minute, crate::gui::human(c.size), c.path);
            }
            return if l.is_empty() { say!("Nessuna copia per ora. I file eliminati da Esplora sono nel Cestino.", "No copies yet. Files deleted in Files are in the Trash.") } else { say!("Per recuperarne uno: ripristina <numero>.", "To restore one: restore <number>.") };
        }
        "tutti" => guardia::restore_wave().map(|n| tf!("Documenti recuperati: {n}.", "Documents restored: {n}.")),
        n => match n.parse::<usize>().ok().and_then(|n| l.get(n.wrapping_sub(1))) {
            Some(c) => guardia::restore(&c.file).map(|p| tf!("Recuperato: {p}", "Restored: {p}")),
            None => return err(t("numero non in elenco: scrivi 'ripristina' per vederlo", "number not in the list: type 'restore' to see it")),
        },
    };
    match r {
        Ok(s) => kprintln!("{}", s),
        Err(e) => err(e),
    }
}

fn store(arg: &str) {
    use crate::negozio::{self, CATALOG, Op};
    let (verb, name) = arg.split_once(' ').unwrap_or((arg, ""));
    let name = String::from(name.trim());
    let op = match verb {
        "" => {
            let s = negozio::state();
            for (g, n) in negozio::GROUPS.iter().enumerate() {
                kprintln!("{}", t(n.0, n.1));
                for i in CATALOG.iter().filter(|i| i.group == g) {
                    let there = if s.installed.iter().any(|x| x == i.id) { t("installato", "installed") } else { "" };
                    kprintln!("  {:<14} {} {}", i.id, t(i.about.0, i.about.1), there);
                }
            }
            return say!("Per installare: store installa <nome>. Lo Store si apre anche dal menu Orbita.", "To install: store install <name>. The Store also opens from the Orbit menu.");
        }
        "componenti" => Op::Base,
        "aggiorna" => Op::Upgrade,
        "cerca" if !name.is_empty() => Op::Search(name),
        "installa" if !name.is_empty() => Op::Install(name),
        "togli" if !name.is_empty() => Op::Remove(name, false),
        _ => return err(t("uso: store [cerca|installa|togli|aggiorna|componenti] <nome>", "usage: store [search|install|remove|update|components] <name>")),
    };
    let search = matches!(op, Op::Search(_));
    negozio::push(op);
    // Il lavoro si svolge qui, raccontandolo; la finestra dello Store mostra le stesse cose.
    negozio::TELL.store(true, core::sync::atomic::Ordering::Relaxed);
    negozio::tick();
    negozio::TELL.store(false, core::sync::atomic::Ordering::Relaxed);
    let s = negozio::state();
    if search {
        for (p, d) in &s.found {
            kprintln!("  {:<24} {}", p, d);
        }
    }
    if s.failed { err(&s.text) } else { kprintln!("{}", s.text) }
}

/// Esegue un comando nella shell Linux e aspetta che finisca.
fn linux(cmd: &str) {
    if cmd.is_empty() {
        return err(t("uso: linux <comando>, per esempio: linux ls /usr/bin", "usage: linux <command>, for example: linux ls /usr/bin"));
    }
    let cwd = CWD.lock().clone();
    let line = alloc::format!(". /usr/local/bin/osu-comandi\n{cmd}");
    let bash: &[&str] = if crate::fs::lookup("/bin/bash").is_some() { &["/bin/bash", "-c", &line] } else { &["/usr/lib/osu-comandi/busybox", "sh", "-c", &line] };
    match crate::launch::start(bash, if cwd == "/" { "/dati" } else { &cwd }, None, None, &[], if crate::vfs::with(|v| v.cred.uid) == 0 { 0 } else { crate::utenti::uid() }) {
        Err(e) => err(&e),
        Ok(pid) => {
            STOP.store(false, Relaxed);
            loop {
            if STOP.swap(false, Relaxed) {
                kprintln!("^C");
                crate::process::kill_group(pid);
            }
            if let Some(c) = crate::launch::exit_code(pid) {
                if c != 0 {
                    let t = if c & 0x7F != 0 { tf!("interrotto dal segnale {}", "stopped by signal {}", c & 0x7F) } else { tf!("uscito con codice {}", "exited with code {}", c >> 8) };
                    kprintln!("[{}]", t);
                }
                break;
            }
            pulse();
            }
        }
    }
}

fn ps() {
    kprintln!("  {:>5}  {:<16} {:<14} {:>6} {:>8} {:>8}", "PID", t("NOME", "NAME"), t("STATO", "STATE"), "THREAD", "CPU ms", "MEM KiB");
    for p in crate::process::list() {
        kprintln!("  {:>5}  {:<16} {:<14} {:>6} {:>8} {:>8}", p.pid, p.name.chars().take(16).collect::<String>(), crate::lingua::err(p.state), p.threads, p.cpu_ms, p.mem_kb);
    }
    say!("  Cambi di contesto totali: {}", "  Total context switches: {}", crate::process::SWITCHES.load(core::sync::atomic::Ordering::Relaxed));
}

fn net_status() {
    let Some(s) = crate::net::status() else {
        err(t("nessuna scheda di rete supportata (in VirtualBox/VMware usa una scheda Intel PRO/1000 o e1000)", "no supported network card (in VirtualBox/VMware use an Intel PRO/1000 or e1000 card)"));
        return;
    };
    say!("  Scheda:   {}", "  Card:     {}", s.nic);
    kprintln!("  MAC:      {}", s.mac);
    say!("  Cavo:     {}", "  Cable:    {}", if s.link { tf!("collegato, {} Mbit/s", "connected, {} Mbit/s", s.speed) } else { String::from(t("scollegato", "disconnected")) });
    match s.ip {
        Some(ip) => say!("  Indirizzo: {}", "  Address:  {}", ip),
        None => say!("  Indirizzo: in attesa del DHCP...", "  Address:  waiting for DHCP..."),
    }
    if let Some(g) = s.gateway {
        kprintln!("  Gateway:  {}", g);
    }
    if !s.dns.is_empty() {
        let d: Vec<String> = s.dns.iter().map(|a| alloc::format!("{a}")).collect();
        kprintln!("  DNS:      {}", d.join(", "));
    }
    say!("  Pacchetti: {} ricevuti, {} inviati", "  Packets:  {} received, {} sent", s.rx, s.tx);
}

fn ping(host: &str) {
    if host.is_empty() {
        return err(t("uso: ping <nome o indirizzo>", "usage: ping <name or address>"));
    }
    let ip = match crate::net::resolve(host) {
        Ok(ip) => ip,
        Err(e) => return err(e),
    };
    kprintln!("Ping {} ({}):", host, ip);
    let mut ok = 0;
    for seq in 1..=4u16 {
        match crate::net::ping(ip, seq) {
            Ok(Some(ms)) => {
                ok += 1;
                say!("  risposta da {}: seq={} tempo={} ms", "  reply from {}: seq={} time={} ms", ip, seq, ms);
            }
            Ok(None) => say!("  seq={}: nessuna risposta", "  seq={}: no reply", seq),
            Err(e) => return err(e),
        }
    }
    say!("{} risposte su 4", "{} replies out of 4", ok);
}

fn download(arg: &str) {
    let Some((url, path)) = arg.split_once(' ') else {
        return err(t("uso: scarica <url> <percorso>, es. scarica example.com /dati/pagina.html", "usage: download <url> <path>, e.g. download example.com /dati/page.html"));
    };
    say!("Scarico {}...", "Downloading {}...", url);
    let mut last = 0;
    let r = crate::http::get(url, &mut |n| {
        if n / 262_144 != last {
            last = n / 262_144;
            kprintln!("  {} KiB", n / 1024);
        }
    });
    match r {
        Ok(r) if r.status == 200 => {
            say!("Ricevuti {} byte ({}).", "Received {} bytes ({}).", r.body.len(), r.header("content-type").unwrap_or(t("tipo sconosciuto", "unknown type")));
            report(crate::vfs::with(|v| v.write(&self::path(path.trim()), &r.body)));
        }
        Ok(r) => err(&tf!("il server ha risposto {} {}", "the server answered {} {}", r.status, crate::http::status_text(r.status))),
        Err(e) => err(&e),
    }
}

fn packages(arg: &str) {
    let (cmd, name) = match arg.split_once(' ') {
        Some((a, b)) => (a, b.trim()),
        None => (arg, ""),
    };
    match cmd {
        "" | "elenco" | "cerca" => {
            let (all, errors) = crate::pkg::available();
            let inst = crate::pkg::installed();
            for e in errors {
                set_color(WARN);
                say!("  deposito non raggiungibile: {}", "  source not reachable: {}", e);
                set_color(FG);
            }
            if all.is_empty() {
                say!("Nessun pacchetto disponibile.", "No packages available.");
            }
            for p in all.iter().filter(|p| name.is_empty() || p.name.contains(name) || p.description.contains(name)) {
                set_color(ACCENT);
                kprint!("  {:<14}", p.name);
                set_color(FG);
                let mark = if inst.iter().any(|q| q.name == p.name) { t("  [installato]", "  [installed]") } else { "" };
                kprintln!("{} {} ({}){}", p.version, p.description, p.source, mark);
            }
            say!("Per installare: pacchetti installa <nome>", "To install: packages install <name>");
        }
        "installa" | "install" => {
            if name.is_empty() {
                return err(t("uso: pacchetti installa <nome>", "usage: packages install <name>"));
            }
            say!("Installo {}...", "Installing {}...", name);
            match crate::pkg::install(name, &mut |_| {}) {
                Ok(p) => {
                    set_color(OK);
                    say!("Installato {} {}. Avvialo con: esegui {}", "Installed {} {}. Start it with: run {}", p.name, p.version, p.name);
                    set_color(FG);
                }
                Err(e) => err(&e),
            }
        }
        "rimuovi" | "remove" => match crate::pkg::remove(name) {
            Ok(()) => say!("Rimosso {}.", "Removed {}.", name),
            Err(e) => err(&e),
        },
        "installati" => {
            let l = crate::pkg::installed();
            if l.is_empty() {
                say!("Nessun pacchetto installato.", "No packages installed.");
            }
            for p in l {
                kprintln!("  {:<14}{} {}", p.name, p.version, p.description);
            }
        }
        "sorgente" | "deposito" => match crate::pkg::add_source(name) {
            Ok(()) => say!("Deposito aggiunto: {}", "Source added: {}", name),
            Err(e) => err(&e),
        },
        "sorgenti" | "depositi" => {
            for s in crate::pkg::sources() {
                kprintln!("  {}", if s == "cd" { t("cd (cartella /cd/pacchetti, copiata in /sistema/pacchetti all'installazione)", "cd (folder /cd/pacchetti, copied to /sistema/pacchetti at installation)") } else { &s });
            }
        }
        _ => err(t("uso: pacchetti [elenco|installa|rimuovi|installati|sorgente|sorgenti]", "usage: packages [list|install|remove|installed|source|sources]")),
    }
}

fn err(e: &str) {
    set_color(WARN);
    say!("Errore: {}", "Error: {}", crate::lingua::err(e));
    set_color(FG);
}

fn report(r: Result<(), &'static str>) {
    match r {
        Ok(()) => say!("Fatto.", "Done."),
        Err(e) => err(e),
    }
}

fn fs_ls(path: &str) {
    match crate::vfs::with(|v| v.list(path)) {
        Ok(list) => {
            for e in list {
                let perm = e.perm.unwrap_or_else(|| String::from(if e.is_dir { "d" } else { "-" }));
                let owner = e.owner.map(crate::vfs::user_name).unwrap_or_default();
                set_color(if e.is_dir { ACCENT } else { FG });
                kprint!("  {:<24}", e.name);
                set_color(FG);
                kprintln!(" {:<10} {:<8} {:>10}", perm, owner, if e.is_dir { String::new() } else { alloc::format!("{}", e.size) });
            }
        }
        Err(e) => err(e),
    }
}

fn sysinfo(info: &BootInfo) {
    say!("Sistema:      Wolmuti OS {} {} (kernel in Rust)", "System:       Wolmuti OS {} {} (kernel in Rust)", env!("CARGO_PKG_VERSION"), crate::pagine::tag());
    kprintln!("Bootloader:   {} {}", info.bootloader, info.bootloader_version);
    kprintln!("Firmware:     {}", info.firmware);
    say!("Schermo:      {} x {}", "Screen:       {} x {}", info.resolution.0, info.resolution.1);
    kprintln!("HHDM:         {:#x}", info.hhdm);
    say!("Architettura: x86_64, modalità long, paginazione a 4 livelli", "Architecture: x86_64, long mode, 4-level paging");
}

fn mem() {
    let (total, regions) = {
        let s = memory::STATS.lock();
        (s.total_usable, s.regions)
    };
    let free = memory::free_pages() as u64 * 4;
    say!("RAM utilizzabile: {} MiB in {} regioni", "Usable RAM:       {} MiB in {} regions", total / 1024 / 1024, regions);
    say!("Libera:           {} MiB", "Free:             {} MiB", free / 1024);
    say!("Cache dei file:   {} MiB (si libera quando serve)", "File cache:       {} MiB (freed when needed)", crate::fs::cached_pages() * 4 / 1024);
    say!("Usata dal kernel: {} KiB", "Used by kernel:   {} KiB", memory::heap_used() / 1024);
}

fn alloc_free() -> usize {
    // L'allocatore non espone le statistiche dal trait: le chiediamo direttamente.
    crate::memory_free()
}

fn memmap(info: &BootInfo) {
    for e in info.memmap {
        kprintln!("  {:#014x} - {:#014x}  {:>8} KiB  {}", e.base, e.base + e.length, e.length / 1024, memory::type_name(e.type_));
    }
}

fn cpu() {
    use crate::arch::cpuid as __cpuid;
    let v = __cpuid(0);
    let mut vendor = [0u8; 12];
    vendor[0..4].copy_from_slice(&v.ebx.to_le_bytes());
    vendor[4..8].copy_from_slice(&v.edx.to_le_bytes());
    vendor[8..12].copy_from_slice(&v.ecx.to_le_bytes());
    say!("Produttore: {}", "Vendor:     {}", core::str::from_utf8(&vendor).unwrap_or("?"));
    let ext = __cpuid(0x8000_0000).eax;
    if ext >= 0x8000_0004 {
        let mut brand = [0u8; 48];
        for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
            let r = __cpuid(leaf);
            for (j, reg) in [r.eax, r.ebx, r.ecx, r.edx].iter().enumerate() {
                brand[i * 16 + j * 4..i * 16 + j * 4 + 4].copy_from_slice(&reg.to_le_bytes());
            }
        }
        let s = core::str::from_utf8(&brand).unwrap_or("?").trim_matches(char::from(0)).trim();
        say!("Modello:    {}", "Model:      {}", s);
    }
    let f = __cpuid(1);
    let feats = [
        (f.edx & (1 << 25) != 0, "SSE"),
        (f.edx & (1 << 26) != 0, "SSE2"),
        (f.ecx & (1 << 0) != 0, "SSE3"),
        (f.ecx & (1 << 19) != 0, "SSE4.1"),
        (f.ecx & (1 << 20) != 0, "SSE4.2"),
        (f.ecx & (1 << 28) != 0, "AVX"),
        (f.ecx & (1 << 5) != 0, "VMX"),
        (f.ecx & (1 << 31) != 0, "hypervisor"),
        (f.edx & (1 << 9) != 0, "APIC"),
        (f.ecx & (1 << 21) != 0, "x2APIC"),
    ];
    let list: Vec<&str> = feats.iter().filter(|(on, _)| *on).map(|(_, n)| *n).collect();
    say!("Funzioni:   {}", "Features:   {}", list.join(" "));
}

fn alloc_test(arg: &str) {
    let kib: usize = arg.parse().unwrap_or(64).clamp(1, 2048);
    let mut v: Vec<u8> = Vec::new();
    if v.try_reserve_exact(kib * 1024).is_err() {
        set_color(WARN);
        say!("Heap insufficiente per {} KiB", "Not enough heap for {} KiB", kib);
        set_color(FG);
        return;
    }
    v.resize(kib * 1024, 0xAB);
    let ok = v.iter().all(|&b| b == 0xAB);
    set_color(if ok { OK } else { WARN });
    say!("Allocati e verificati {} KiB a {:p}; ora li libero.", "Allocated and checked {} KiB at {:p}; freeing them now.", kib, v.as_ptr());
    set_color(FG);
}

fn colors() {
    for (c, n) in [(console::FG, t("testo", "text")), (ACCENT, t("accento", "accent")), (OK, "ok"), (WARN, t("avviso", "warning")), (console::ERR, t("errore", "error"))] {
        set_color(c);
        kprint!("{} ", n);
    }
    set_color(FG);
    kprintln!();
}

pub fn shutdown() {
    say!("Salvo i dati e spengo...", "Saving data and shutting down...");
    crate::serratura::follow(&crate::install::sealed_parts());
    crate::store::flush();
    crate::store::seal();
    crate::esterni::calm(None, true);
    crate::raid::stop();
    crate::energia::before_off();
    crate::acpi::power_off();
    unsafe {
        Port::<u16>::new(0x604).write(0x2000); // QEMU
        Port::<u16>::new(0x4004).write(0x3400); // VirtualBox
        Port::<u16>::new(0xB004).write(0x2000); // Bochs / vecchio QEMU
    }
    // Lo spegnimento non e' immediato: prima di dire che non riesce si aspetta un po'.
    let from = crate::time::mono_ns();
    while crate::time::mono_ns() < from + 3_000_000_000 {
        core::hint::spin_loop();
    }
    set_color(WARN);
    say!("Non riesco a spegnere questa macchina: i dati sono salvati, puoi chiuderla.", "I can't power off this machine: your data is saved, you can close it.");
    set_color(FG);
}

/// aggiorna [installa|app|indietro|app-indietro|chiave]
fn update(arg: &str) {
    use crate::aggiorna::{self, Ask, Phase, STATE};
    aggiorna::ask(match arg {
        "" | "cerca" => Ask::Search,
        "installa" => Ask::All,
        "app" => Ask::Apps,
        "indietro" => Ask::BackSystem,
        "app-indietro" => Ask::BackApps,
        "chiave" => Ask::ImportKey,
        _ => return err(t("uso: aggiorna [cerca|installa|app|indietro|app-indietro|chiave]", "usage: update [search|install|app|back|app-back|key]")),
    });
    let mut last = 0;
    while aggiorna::busy() {
        aggiorna::tick();
        crate::gui::poll();
        if let Phase::Working { what, done, total } = &STATE.lock().phase {
            let pct = done * 10 / (*total).max(1);
            if pct != last {
                last = pct;
                kprintln!("  {}: {}0%", what, pct);
            }
        }
    }
    let s = STATE.lock();
    if arg.is_empty() || arg == "cerca" {
        for (n, p) in ["CD", t("Dati", "Data"), t("Rete", "Network"), "Internet"].iter().zip(&s.places) {
            kprintln!("  {:<9} {}", n, p.0);
        }
    }
    if matches!(arg, "indietro" | "app-indietro" | "chiave") {
        kprintln!("{}", s.message);
        return;
    }
    match &s.phase {
        Phase::Failed(e) => err(&tf!("non riuscito: {e}", "failed: {e}")),
        Phase::Ready => say!("Aggiornamento pronto: riavvia per usarlo.", "Update ready: restart to use it."),
        _ if s.offer.is_some() => say!("Scrivi 'aggiorna installa' per procedere.", "Type 'update install' to proceed."),
        _ => {}
    }
    if !s.message.is_empty() {
        kprintln!("{}", s.message);
    }
}
