//! Shell minimale in italiano: il primo programma interattivo del sistema.

use crate::console::{self, ACCENT, FG, OK, WARN};
use crate::print::set_color;
use crate::{interrupts, kprint, kprintln, memory};
use alloc::string::String;
use alloc::vec::Vec;
use pc_keyboard::{DecodedKey, HandleControl, KeyCode, Keyboard, ScancodeSet1, layouts};
use x86_64::instructions::{hlt, interrupts as irq, port::Port};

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
    kprint!("universale");
    set_color(FG);
    kprint!("> ");
}

pub fn run(info: BootInfo) -> ! {
    let mut kb = Keyboard::new(ScancodeSet1::new(), layouts::Us104Key, HandleControl::Ignore);
    let mut line = String::new();
    let mut blink = 0u64;
    prompt();
    loop {
        let mut got = false;
        while let Some(sc) = interrupts::pop_scancode() {
            got = true;
            if let Ok(Some(ev)) = kb.add_byte(sc) {
                if let Some(key) = kb.process_keyevent(ev) {
                    crate::gui::on_key();
                    cursor(false);
                    match key {
                        DecodedKey::Unicode('\n') | DecodedKey::RawKey(KeyCode::Return) => {
                            kprintln!();
                            execute(line.trim(), &info);
                            line.clear();
                            prompt();
                        }
                        DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) => {
                            if line.pop().is_some() {
                                irq::without_interrupts(|| {
                                    if let Some(c) = console::CONSOLE.lock().as_mut() {
                                        c.backspace();
                                    }
                                });
                                crate::serial_backspace();
                            }
                        }
                        DecodedKey::Unicode(c) if !c.is_control() && line.len() < 200 => {
                            line.push(c);
                            kprint!("{}", c);
                        }
                        _ => {}
                    }
                }
            }
        }
        // Cursore lampeggiante (2 volte al secondo).
        let t = interrupts::uptime_ms() / 500;
        if t != blink || got {
            blink = t;
            cursor(t % 2 == 0);
        }
        crate::gui::poll();
        hlt();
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

fn execute(cmd: &str, info: &BootInfo) {
    let (name, arg) = match cmd.split_once(' ') {
        Some((a, b)) => (a, b.trim()),
        None => (cmd, ""),
    };
    match name {
        "" => {}
        "aiuto" | "help" | "?" => help(),
        "info" => sysinfo(info),
        "mem" => mem(),
        "mappa" => memmap(info),
        "cpu" => cpu(),
        "tempo" | "uptime" => {
            let ms = interrupts::uptime_ms();
            kprintln!("Acceso da {}.{:02} secondi ({} tick del timer)", ms / 1000, (ms % 1000) / 10, interrupts::TICKS.load(core::sync::atomic::Ordering::Relaxed));
        }
        "eco" | "echo" => kprintln!("{}", arg),
        "alloca" => alloc_test(arg),
        "frame" => {
            let f = memory::FRAMES.lock().alloc();
            match f {
                Some(p) => kprintln!("Nuovo frame fisico da 4 KiB: {:#x}", p),
                None => kprintln!("Memoria fisica esaurita"),
            }
        }
        "colori" => colors(),
        "programmi" => {
            for (n, d, img) in crate::programs::PROGRAMS {
                set_color(ACCENT);
                kprint!("  {:<12}", n);
                set_color(FG);
                kprintln!("{} ({} byte, ELF64)", d, img.len());
            }
        }
        "esegui" | "run" => match crate::programs::find(arg) {
            Some(img) => match crate::process::spawn(arg, img) {
                Ok(pid) => kprintln!("[avviato '{}' come processo {}]", arg, pid),
                Err(e) => {
                    set_color(WARN);
                    kprintln!("Impossibile avviare '{}': {}", arg, e);
                    set_color(FG);
                }
            },
            None => {
                set_color(WARN);
                kprintln!("Programma '{}' non trovato. Scrivi 'programmi' per l'elenco.", arg);
                set_color(FG);
            }
        },
        "ps" => ps(),
        "uccidi" | "kill" => match arg.parse::<u32>() {
            Ok(pid) if pid > 0 && crate::process::kill(pid) => kprintln!("Processo {} terminato.", pid),
            _ => kprintln!("Nessun processo utente con pid '{}'.", arg),
        },
        "pulisci" | "clear" | "cls" => irq::without_interrupts(|| {
            if let Some(c) = console::CONSOLE.lock().as_mut() {
                c.clear();
            }
        }),
        "riavvia" | "reboot" => {
            kprintln!("Riavvio...");
            crate::reboot()
        }
        "ls" | "dir" => fs_ls(if arg.is_empty() { "/" } else { arg }),
        "cat" | "leggi" => match crate::vfs::with(|v| v.read(arg)) {
            Ok(d) => kprintln!("{}", String::from_utf8_lossy(&d[..d.len().min(4096)])),
            Err(e) => err(e),
        },
        "rinomina" => match arg.split_once(' ') {
            Some((p, n)) => report(crate::vfs::with(|v| v.rename(p, n))),
            None => err("uso: rinomina <percorso> <nuovo nome>"),
        },
        "mkdir" => report(crate::vfs::with(|v| v.mkdir(arg))),
        "rm" => report(crate::vfs::with(|v| v.remove(arg))),
        "scrivi" => match arg.split_once(' ') {
            Some((p, t)) => report(crate::vfs::with(|v| v.write(p, alloc::format!("{t}\n").as_bytes()))),
            None => err("uso: scrivi <percorso> <testo>"),
        },
        "permessi" | "chmod" => match arg.split_once(' ') {
            Some((m, p)) => match u16::from_str_radix(m, 8) {
                Ok(perm) => report(crate::vfs::with(|v| v.chmod(p, perm))),
                Err(_) => err("uso: permessi <ottale, es. 640> <percorso>"),
            },
            None => err("uso: permessi <ottale, es. 640> <percorso>"),
        },
        "chi" | "whoami" => {
            let c = crate::vfs::with(|v| v.cred);
            kprintln!("{} (uid {}, gid {})", crate::vfs::user_name(c.uid), c.uid, c.gid);
        }
        "admin" => {
            let now_admin = crate::vfs::with(|v| {
                v.cred = if v.cred.uid == 0 { crate::vfs::USER } else { crate::ufs::ROOT_CRED };
                v.cred.uid == 0
            });
            kprintln!("{}", if now_admin { "Ora sei amministratore: attenzione, puoi modificare i file di sistema." } else { "Sei tornato utente normale." });
        }
        "dischi" => {
            for d in crate::ide::DRIVES.lock().iter() {
                kprintln!("  {:?} {:<28} {} MiB", d.kind, d.model, d.sectors / 2048);
            }
        }
        "installa" => match crate::install::can_install() {
            Err(e) => err(&e),
            Ok(d) if arg == "conferma" => {
                kprintln!("Installo su {} ({} MiB)...", d.model, d.sectors / 2048);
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
                kprintln!("Il disco {} ({} MiB) verra' cancellato del tutto.", d.model, d.sectors / 2048);
                set_color(FG);
                kprintln!("Scrivi 'installa conferma' per procedere, oppure usa la Plancia.");
            }
        },
        "versioni" => match crate::install::read_slots() {
            Some(sl) => {
                let booted = crate::install::BOOT_SLOT.lock().unwrap_or('?');
                kprintln!("Slot A: {}{}", sl.a, if booted == 'a' { "  (in uso)" } else { "" });
                kprintln!("Slot B: {}{}", sl.b, if booted == 'b' { "  (in uso)" } else { "" });
                kprintln!("Al prossimo avvio: slot {}", sl.active.to_ascii_uppercase());
                if let Some(v) = crate::install::cd_version() {
                    kprintln!("Nel CD: versione {}", v);
                }
            }
            None => err("il sistema non e' installato su disco"),
        },
        "cambiaslot" => match crate::install::rollback() {
            Ok(m) => kprintln!("{}", m),
            Err(e) => err(e),
        },
        "aggiorna" => match crate::install::update_from_cd() {
            Ok(m) => kprintln!("{}", m),
            Err(e) => err(e),
        },
        "provagiornale" => {
            let r = crate::vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.simulate_crash("/registro/prova.txt", crate::ufs::ROOT_CRED, b"scritto durante un crash simulato\n"));
            match r {
                Ok(n) => kprintln!("Scritti giornale e commit ({} blocchi) senza aggiornare il file system. Riavvia: il giornale verra' rigiocato e /sistema/registro/prova.txt apparira'.", n),
                Err(e) => err(e),
            }
        }
        "spegni" | "shutdown" => shutdown(),
        "panico" => panic!("panico richiesto dall'utente (test del gestore errori)"),
        "int3" => x86_64::instructions::interrupts::int3(),
        _ => {
            set_color(WARN);
            kprintln!("Comando sconosciuto: '{}'. Scrivi 'aiuto' per l'elenco.", name);
            set_color(FG);
        }
    }
}

fn help() {
    let cmds: [(&str, &str); 33] = [
        ("versioni", "mostra le versioni negli slot A e B"),
        ("cambiaslot", "al prossimo avvio usa l'altro slot"),
        ("installa", "installa il sistema sul disco (come la Plancia)"),
        ("aggiorna", "aggiorna dal CD nello slot libero"),
        ("rinomina <p> <nome>", "rinomina un file o una cartella"),
        ("ls <percorso>", "elenca una cartella (/dati, /sistema, /avvio, /cd)"),
        ("cat <file>", "mostra il contenuto di un file"),
        ("scrivi <file> <testo>", "crea o sovrascrive un file"),
        ("mkdir <percorso>", "crea una cartella"),
        ("rm <percorso>", "elimina un file o una cartella"),
        ("permessi <ottale> <p>", "cambia i permessi (solo in /sistema)"),
        ("chi", "mostra l'utente attuale"),
        ("admin", "passa da utente ad amministratore e viceversa"),
        ("dischi", "elenca dischi e lettori"),
        ("provagiornale", "simula un crash per provare il journaling"),
        ("aiuto", "mostra questo elenco"),
        ("programmi", "elenca i programmi utente disponibili"),
        ("esegui <nome>", "avvia un programma come processo in ring 3"),
        ("ps", "elenca i processi in esecuzione"),
        ("uccidi <pid>", "termina un processo"),
        ("info", "informazioni sul sistema e sul boot"),
        ("cpu", "modello e caratteristiche del processore"),
        ("mem", "RAM disponibile, heap e frame usati"),
        ("mappa", "mappa della memoria fornita dal firmware"),
        ("tempo", "da quanto tempo e' acceso il sistema"),
        ("eco <testo>", "ripete il testo"),
        ("alloca <n>", "prova l'heap allocando n KiB"),
        ("frame", "alloca un frame fisico da 4 KiB"),
        ("colori", "prova la palette dello schermo"),
        ("pulisci", "pulisce lo schermo"),
        ("int3", "prova il gestore delle eccezioni"),
        ("riavvia", "riavvia la macchina"),
        ("spegni", "spegne la VM (QEMU, VirtualBox)"),
    ];
    for (c, d) in cmds {
        set_color(ACCENT);
        kprint!("  {:<14}", c);
        set_color(FG);
        kprintln!("{}", d);
    }
}

fn ps() {
    use crate::process::{SCHED, State};
    let rows = irq::without_interrupts(|| {
        let s = SCHED.lock();
        let mut v: Vec<(u32, String, &'static str, u64, u64)> = Vec::new();
        for (i, p) in s.procs.iter().enumerate() {
            let st = match p.state {
                State::Free => continue,
                State::Ready if i == s.current => "in esecuzione",
                State::Ready => "pronto",
                State::Sleeping(_) => "dorme",
                State::Dead => "terminato",
            };
            v.push((p.pid, String::from(p.name()), st, p.ticks, p.syscalls));
        }
        (v, s.switches)
    });
    kprintln!("  {:>4}  {:<12} {:<14} {:>8} {:>8}", "PID", "NOME", "STATO", "TICK", "SYSCALL");
    for (pid, name, st, t, sc) in rows.0 {
        kprintln!("  {:>4}  {:<12} {:<14} {:>8} {:>8}", pid, name, st, t, sc);
    }
    kprintln!("  Cambi di contesto totali: {}", rows.1);
}

fn err(e: &str) {
    set_color(WARN);
    kprintln!("Errore: {}", e);
    set_color(FG);
}

fn report(r: Result<(), &'static str>) {
    match r {
        Ok(()) => kprintln!("Fatto."),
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
    kprintln!("Sistema:      OS Universale {} (microkernel in Rust)", env!("CARGO_PKG_VERSION"));
    kprintln!("Bootloader:   {} {}", info.bootloader, info.bootloader_version);
    kprintln!("Firmware:     {}", info.firmware);
    kprintln!("Schermo:      {} x {}", info.resolution.0, info.resolution.1);
    kprintln!("HHDM:         {:#x}", info.hhdm);
    kprintln!("Architettura: x86_64, modalita' long, paginazione a 4 livelli");
}

fn mem() {
    let s = memory::STATS.lock();
    let f = memory::FRAMES.lock();
    let heap = alloc_free();
    kprintln!("RAM utilizzabile: {} MiB in {} regioni", s.total_usable / 1024 / 1024, s.regions);
    kprintln!("Heap kernel:      {} KiB a {:#x} (fisico), {} KiB liberi", s.heap_size / 1024, s.heap_phys, heap / 1024);
    kprintln!("Frame allocati:   {} ({} KiB)", f.allocated, f.allocated * 4);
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
    kprintln!("Produttore: {}", core::str::from_utf8(&vendor).unwrap_or("?"));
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
        kprintln!("Modello:    {}", s);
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
    kprintln!("Funzioni:   {}", list.join(" "));
}

fn alloc_test(arg: &str) {
    let kib: usize = arg.parse().unwrap_or(64).clamp(1, 2048);
    let mut v: Vec<u8> = Vec::new();
    if v.try_reserve_exact(kib * 1024).is_err() {
        set_color(WARN);
        kprintln!("Heap insufficiente per {} KiB", kib);
        set_color(FG);
        return;
    }
    v.resize(kib * 1024, 0xAB);
    let ok = v.iter().all(|&b| b == 0xAB);
    set_color(if ok { OK } else { WARN });
    kprintln!("Allocati e verificati {} KiB a {:p}; ora li libero.", kib, v.as_ptr());
    set_color(FG);
}

fn colors() {
    for (c, n) in [(console::FG, "testo"), (ACCENT, "accento"), (OK, "ok"), (WARN, "avviso"), (console::ERR, "errore")] {
        set_color(c);
        kprint!("{} ", n);
    }
    set_color(FG);
    kprintln!();
}

fn shutdown() {
    kprintln!("Spegnimento...");
    unsafe {
        Port::<u16>::new(0x604).write(0x2000); // QEMU
        Port::<u16>::new(0x4004).write(0x3400); // VirtualBox
        Port::<u16>::new(0xB004).write(0x2000); // Bochs / vecchio QEMU
    }
    set_color(WARN);
    kprintln!("Spegnimento ACPI non ancora supportato su questa macchina (arriva con il driver ACPI). Puoi chiudere la VM.");
    set_color(FG);
}
