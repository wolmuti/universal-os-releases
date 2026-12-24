//! Shell minimale in italiano: il primo programma interattivo del sistema.

use crate::console::{self, ACCENT, FG, OK, WARN};
use crate::print::set_color;
use crate::{interrupts, kprint, kprintln, memory};
use alloc::collections::VecDeque;
use crate::lingua::t;
use alloc::string::String;
use alloc::vec::Vec;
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
    kprint!("universal");
    set_color(FG);
    kprint!("> ");
}

/// Tasti destinati alla shell, in attesa che sia libera.
static TYPED: Mutex<VecDeque<char>> = Mutex::new(VecDeque::new());
static KEYS: Mutex<Option<Keyboard<crate::keyboard::Layout, ScancodeSet1>>> = Mutex::new(None);

/// Smista la tastiera: applicazioni e finestre del desktop ricevono subito i loro tasti, quelli
/// della shell restano in coda. Si puo' chiamare anche mentre si aspetta la rete.
pub fn pump_keys() -> bool {
    let mut got = false;
    while let Some(sc) = interrupts::pop_scancode() {
        got = true;
        let taken = crate::gui::on_scancode(sc);
        let key = {
            let mut g = KEYS.lock();
            let kb = g.get_or_insert_with(|| Keyboard::new(ScancodeSet1::new(), crate::keyboard::Layout, HandleControl::Ignore));
            kb.add_byte(sc).ok().flatten().and_then(|ev| kb.process_keyevent(ev))
        };
        let Some(key) = key else { continue };
        if taken || crate::gui::on_key(&key) {
            continue;
        }
        TYPED.lock().push_back(match key {
            DecodedKey::Unicode(c) => c,
            DecodedKey::RawKey(KeyCode::Return) => '\n',
            DecodedKey::RawKey(KeyCode::Backspace) => '\u{8}',
            _ => continue,
        });
    }
    got
}

/// Scrive ed esegue un comando come se fosse stato battuto (dal menu Orbita).
pub fn type_command(c: &str) {
    TYPED.lock().extend(c.chars().chain(['\n']));
}

pub fn run(info: BootInfo) -> ! {
    let mut line = String::new();
    let mut serial_line = String::new();
    let mut blink = 0u64;
    prompt();
    loop {
        let got = pump_keys();
        loop {
            let Some(c) = TYPED.lock().pop_front() else { break };
            cursor(false);
            match c {
                '\n' | '\r' => {
                    kprintln!();
                    execute(line.trim(), &info);
                    line.clear();
                    prompt();
                }
                '\u{8}' | '\u{7f}' => {
                    if line.pop().is_some() {
                        irq::without_interrupts(|| {
                            if let Some(c) = console::CONSOLE.lock().as_mut() {
                                c.backspace();
                            }
                        });
                        crate::serial_backspace();
                    }
                }
                c if !c.is_control() && line.len() < 200 => {
                    line.push(c);
                    kprint!("{}", c);
                }
                _ => {}
            }
        }
        // Comandi dalla porta seriale: utile per le prove e la diagnosi.
        while let Some(b) = crate::serial::read() {
            match b {
                b'\r' | b'\n' => {
                    let l = core::mem::take(&mut serial_line);
                    kprintln!("{}", l);
                    execute(l.trim(), &info);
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
        crate::net::poll();
        crate::audio::tick();
        crate::store::tick();
        crate::smb::tick();
        crate::gui::poll();
        crate::gui::browser_tick();
        crate::aggiorna::tick();
        crate::servizi::tick();
        crate::guardia::tick();
        crate::process::relax();
    }
}

fn cursor(on: bool) {
    irq::without_interrupts(|| {
        if let Some(c) = console::CONSOLE.lock().as_mut() {
            c.draw_cursor(on);
        }
    });
    crate::gui::DIRTY.store(true, core::sync::atomic::Ordering::Release);
}

/// Nomi inglesi dei comandi e delle loro parole chiave.
const COMMANDS_EN: [(&str, &str); 21] = [
    ("network", "rete"), ("resolve", "risolvi"), ("download", "scarica"), ("browse", "naviga"), ("packages", "pacchetti"), ("versions", "versioni"),
    ("switchslot", "cambiaslot"), ("install", "installa"), ("update", "aggiorna"), ("rename", "rinomina"), ("write", "scrivi"), ("disks", "dischi"),
    ("journaltest", "provagiornale"), ("programs", "programmi"), ("map", "mappa"), ("alloc", "alloca"), ("colors", "colori"), ("trace", "traccia"),
    ("panic", "panico"), ("open", "apri"), ("processes", "ps"),
];
const WORDS_EN: [(&str, &str, &str); 15] = [
    ("rete", "search", "cerca"), ("rete", "add", "aggiungi"), ("rete", "login", "accedi"),
    ("pacchetti", "list", "elenco"), ("pacchetti", "install", "installa"), ("pacchetti", "remove", "rimuovi"), ("pacchetti", "installed", "installati"),
    ("pacchetti", "source", "sorgente"), ("pacchetti", "sources", "sorgenti"),
    ("aggiorna", "search", "cerca"), ("aggiorna", "install", "installa"), ("aggiorna", "back", "indietro"), ("aggiorna", "app-back", "app-indietro"),
    ("aggiorna", "key", "chiave"), ("installa", "confirm", "conferma"),
];

fn execute(cmd: &str, info: &BootInfo) {
    let (name, arg) = match cmd.split_once(' ') {
        Some((a, b)) => (a, b.trim()),
        None => (cmd, ""),
    };
    let name = COMMANDS_EN.iter().find(|x| x.0 == name).map_or(name, |x| x.1);
    let (word, rest) = arg.split_at(arg.find(' ').unwrap_or(arg.len()));
    let translated = WORDS_EN.iter().find(|x| x.0 == name && x.1 == word).map(|x| alloc::format!("{}{}", x.2, rest));
    let arg = translated.as_deref().unwrap_or(arg);
    match name {
        "" => {}
        "aiuto" | "help" | "?" => help(),
        "info" => sysinfo(info),
        "mem" => mem(),
        "mappa" => memmap(info),
        "cpu" => cpu(),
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
            for (n, d, img) in crate::programs::PROGRAMS {
                set_color(ACCENT);
                kprint!("  {:<12}", n);
                set_color(FG);
                kprintln!("{} ({} byte, ELF64)", crate::lingua::err(d), img.len());
            }
            for p in crate::pkg::installed() {
                set_color(ACCENT);
                kprint!("  {:<12}", p.name);
                set_color(FG);
                say!("{} (pacchetto {})", "{} (package {})", p.description, p.version);
            }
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
        "pci" => {
            for d in crate::pci::scan() {
                let drv = if crate::e1000::supported(&d).is_some() { "  [driver: e1000]" } else { "" };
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
        "ls" | "dir" => fs_ls(if arg.is_empty() { "/" } else { arg }),
        "cat" | "leggi" => match crate::vfs::with(|v| v.read(arg)) {
            Ok(d) => kprintln!("{}", String::from_utf8_lossy(&d[..d.len().min(4096)])),
            Err(e) => err(e),
        },
        "rinomina" => match arg.split_once(' ') {
            Some((p, n)) => report(crate::vfs::with(|v| v.rename(p, n))),
            None => err(t("uso: rinomina <percorso> <nuovo nome>", "usage: rename <path> <new name>")),
        },
        "mkdir" => report(crate::vfs::with(|v| v.mkdir(arg))),
        "rm" => report(crate::vfs::with(|v| v.remove(arg))),
        "scrivi" => match arg.split_once(' ') {
            Some((p, t)) => report(crate::vfs::with(|v| v.write(p, alloc::format!("{t}\n").as_bytes()))),
            None => err(t("uso: scrivi <percorso> <testo>", "usage: write <path> <text>")),
        },
        "permessi" | "chmod" => match arg.split_once(' ') {
            Some((m, p)) => match u16::from_str_radix(m, 8) {
                Ok(perm) => report(crate::vfs::with(|v| v.chmod(p, perm))),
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
        "dischi" => {
            for d in crate::ide::DRIVES.lock().iter() {
                kprintln!("  {:?} {:<28} {} MiB", d.kind, d.model, d.sectors / 2048);
            }
        }
        "installa" => match crate::install::can_install() {
            Err(e) => err(&e),
            Ok(d) if arg == "conferma" => {
                say!("Installo su {} ({} MiB)...", "Installing on {} ({} MiB)...", d.model, d.sectors / 2048);
                crate::install::start();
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
            Ok(d) => {
                set_color(WARN);
                say!("Il disco {} ({} MiB) verrà cancellato del tutto.", "The disk {} ({} MiB) will be completely erased.", d.model, d.sectors / 2048);
                set_color(FG);
                say!("Scrivi 'installa conferma' per procedere, oppure usa la finestra Impostazioni.", "Type 'install confirm' to proceed, or use Settings.");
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
        "int3" => x86_64::instructions::interrupts::int3(),
        _ => {
            set_color(WARN);
            say!("Comando sconosciuto: '{}'. Scrivi 'aiuto' per l'elenco.", "Unknown command: '{}'. Type 'help' for the list.", name);
            set_color(FG);
        }
    }
}

fn help() {
    let cmds: [((&str, &str), (&str, &str)); 44] = [
        (("rete", "stato della rete (indirizzo, gateway, DNS)"), ("network", "network status (address, gateway, DNS)")),
        (("rete dns <ip>", "usa un server DNS a scelta, es. rete dns 1.1.1.1"), ("network dns <ip>", "use a DNS server of your choice, e.g. network dns 1.1.1.1")),
        (("ping <host>", "verifica se un computer risponde"), ("ping <host>", "check whether a computer answers")),
        (("risolvi <nome>", "trova l'indirizzo IP di un nome (DNS)"), ("resolve <name>", "find the IP address of a name (DNS)")),
        (("scarica <url> <file>", "scarica un file da internet"), ("download <url> <file>", "download a file from the internet")),
        (("naviga <indirizzo>", "apre una pagina nel Navigatore"), ("browse <address>", "open a page in the Navigator")),
        (("pacchetti", "elenca i programmi installabili"), ("packages", "list the programs you can install")),
        (("pacchetti installa <n>", "installa un programma"), ("packages install <n>", "install a program")),
        (("pacchetti rimuovi <n>", "disinstalla un programma"), ("packages remove <n>", "uninstall a program")),
        (("pacchetti sorgente <url>", "aggiunge un deposito di pacchetti"), ("packages source <url>", "add a package source")),
        (("pci", "elenca le periferiche PCI"), ("pci", "list the PCI devices")),
        (("versioni", "mostra le versioni negli slot A e B"), ("versions", "show the versions in slots A and B")),
        (("cambiaslot", "al prossimo avvio usa l'altro slot"), ("switchslot", "use the other slot at the next start")),
        (("installa", "installa il sistema sul disco"), ("install", "install the system on the disk")),
        (("aggiorna", "cerca aggiornamenti firmati ('aggiorna installa' li installa)"), ("update", "look for signed updates ('update install' installs them)")),
        (("rinomina <p> <nome>", "rinomina un file o una cartella"), ("rename <p> <name>", "rename a file or folder")),
        (("ls <percorso>", "elenca una cartella (/dati, /sistema, /avvio, /cd)"), ("ls <path>", "list a folder (/dati, /sistema, /avvio, /cd)")),
        (("cat <file>", "mostra il contenuto di un file"), ("cat <file>", "show the contents of a file")),
        (("scrivi <file> <testo>", "crea o sovrascrive un file"), ("write <file> <text>", "create or overwrite a file")),
        (("mkdir <percorso>", "crea una cartella"), ("mkdir <path>", "create a folder")),
        (("rm <percorso>", "elimina un file o una cartella"), ("rm <path>", "delete a file or folder")),
        (("permessi <ottale> <p>", "cambia i permessi (solo in /sistema)"), ("chmod <octal> <p>", "change permissions (only in /sistema)")),
        (("chi", "mostra l'utente attuale"), ("whoami", "show the current user")),
        (("admin", "passa da utente ad amministratore e viceversa"), ("admin", "switch between user and administrator")),
        (("dischi", "elenca dischi e lettori"), ("disks", "list disks and drives")),
        (("provagiornale", "simula un crash per provare il journaling"), ("journaltest", "simulate a crash to test journaling")),
        (("aiuto", "mostra questo elenco"), ("help", "show this list")),
        (("programmi", "elenca i programmi utente disponibili"), ("programs", "list the user programs available")),
        (("esegui <nome>", "avvia un programma come processo in ring 3"), ("run <name>", "start a program as a ring 3 process")),
        (("ps", "elenca i processi in esecuzione"), ("ps", "list the running processes")),
        (("uccidi <pid>", "termina un processo"), ("kill <pid>", "end a process")),
        (("info", "informazioni sul sistema e sul boot"), ("info", "information on the system and boot")),
        (("cpu", "modello e caratteristiche del processore"), ("cpu", "processor model and features")),
        (("mem", "RAM disponibile, heap e frame usati"), ("mem", "available RAM, heap and frames used")),
        (("mappa", "mappa della memoria fornita dal firmware"), ("map", "memory map given by the firmware")),
        (("tempo", "da quanto tempo è acceso il sistema"), ("uptime", "how long the system has been on")),
        (("eco <testo>", "ripete il testo"), ("echo <text>", "repeat the text")),
        (("alloca <n>", "prova l'heap allocando n KiB"), ("alloc <n>", "test the heap by allocating n KiB")),
        (("frame", "alloca un frame fisico da 4 KiB"), ("frame", "allocate a 4 KiB physical frame")),
        (("colori", "prova la palette dello schermo"), ("colors", "test the screen palette")),
        (("pulisci", "pulisce lo schermo"), ("clear", "clear the screen")),
        (("int3", "prova il gestore delle eccezioni"), ("int3", "test the exception handler")),
        (("riavvia", "riavvia la macchina"), ("reboot", "restart the machine")),
        (("spegni", "spegne la macchina"), ("shutdown", "turn the machine off")),
    ];
    for (it, en) in cmds {
        let (c, d) = if crate::lingua::en() { en } else { it };
        set_color(ACCENT);
        kprint!("  {:<25}", c);
        set_color(FG);
        kprintln!("{}", d);
    }
}

/// Esegue un comando nella shell Linux e aspetta che finisca.
fn linux(cmd: &str) {
    if cmd.is_empty() {
        return err(t("uso: linux <comando>, per esempio: linux ls /usr/bin", "usage: linux <command>, for example: linux ls /usr/bin"));
    }
    match crate::launch::start(&["/bin/bash", "-c", cmd], &crate::utenti::home(), None, None, &[], crate::utenti::uid()) {
        Err(e) => err(&e),
        Ok(pid) => loop {
            if let Some(c) = crate::launch::exit_code(pid) {
                if c != 0 {
                    let t = if c & 0x7F != 0 { tf!("interrotto dal segnale {}", "stopped by signal {}", c & 0x7F) } else { tf!("uscito con codice {}", "exited with code {}", c >> 8) };
                    kprintln!("[{}]", t);
                }
                break;
            }
            crate::net::poll();
            crate::audio::tick();
            crate::gui::poll();
            crate::guardia::tick();
            crate::process::relax();
        },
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
            report(crate::vfs::with(|v| v.write(path.trim(), &r.body)));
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
    say!("Sistema:      Universal OS by wolmuti {} (kernel in Rust)", "System:       Universal OS by wolmuti {} (kernel in Rust)", env!("CARGO_PKG_VERSION"));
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
    use core::arch::x86_64::__cpuid;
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
    crate::store::flush();
    crate::acpi::power_off();
    unsafe {
        Port::<u16>::new(0x604).write(0x2000); // QEMU
        Port::<u16>::new(0x4004).write(0x3400); // VirtualBox
        Port::<u16>::new(0xB004).write(0x2000); // Bochs / vecchio QEMU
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
