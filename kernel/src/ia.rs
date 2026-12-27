//! Wolmuti IA dal lato del sistema: chiede un comando al programma `wolmuti-ia` (cartella ia/), lo
//! controlla e lo scrive nella riga del Terminale. Non lo esegue mai: l'Invio resta a chi usa il computer.

use crate::console::{ACCENT, DIM, FG, WARN};
use crate::file::{File, FileKind, O_WRONLY};
use crate::lingua::{en, t};
use crate::print::set_color;
use crate::smp::with_bkl;
use crate::{kprint, kprintln, say, tf, vfs};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

const PROGRAM: &str = "/usr/local/bin/wolmuti-ia";
/// Pagine libere che servono per caricare il modello (1,3 GiB): con meno il sistema va avanti senza AI.
const NEED: u64 = (1300 << 20) / 4096;
/// Comandi che l'AI non puo' proporre (oltre a quelli tecnici). Lo stesso elenco sta in ia/src/aiuto.rs.
const NEVER: [&str; 16] = ["rm", "linux", "admin", "permessi", "cambiaslot", "versioni", "installa", "esegui", "programmi", "pacchetti", "manuale", "aiuto", "impronta", "risolvi", "ia", "spiega"];
/// Comandi con file che devono gia' esserci: (nome, quante parole sono file).
const FILES: [(&str, usize); 10] = [("ls", 1), ("cd", 1), ("cat", 1), ("copia", 2), ("sposta", 2), ("rinomina", 1), ("cestina", 1), ("apri", 1), ("modifica", 1), ("stampa", 1)];
const FOLDERS: [&str; 6] = ["Documenti", "Scrivania", "Scaricati", "Immagini", "Musica", "Video"];

fn model() -> bool {
    ["/sistema/ia/modello.gguf", "/cd/ia/modello.gguf"].iter().any(|p| vfs::with(|v| v.entry(p)).is_ok())
}

/// Il comando `ia`. Restituisce la riga da scrivere nel Terminale, se c'e'.
pub fn ask(arg: &str, cwd: &str) -> Option<String> {
    if !model() || with_bkl(|| crate::fs::lookup(PROGRAM)).is_none() {
        warn(t("Wolmuti IA non c'è: serve la ISO con il modello.", "Wolmuti IA is missing: it needs the ISO with the model."));
        return None;
    }
    let (what, text) = match arg.split_once(' ') {
        Some(("spiega" | "explain", x)) => ("spiega", x.trim()),
        _ => ("comando", arg),
    };
    let r = match run(what, text) {
        Ok(r) => r,
        Err(e) => {
            warn(&e);
            return None;
        }
    };
    if what == "spiega" {
        set_color(DIM);
        say!("Risposta di Wolmuti IA: può sbagliare.", "Answer by Wolmuti IA: it can be wrong.");
        set_color(FG);
        return None;
    }
    if r.is_empty() {
        say!("Non ho un comando per questo. So usare i file, i programmi, la rete e le impostazioni di base.", "I have no command for that. I can use files, programs, the network and basic settings.");
        return None;
    }
    let Some((c, what)) = check(&r) else {
        warn(t("La risposta non è un comando permesso.", "The answer is not an allowed command."));
        return None;
    };
    set_color(ACCENT);
    kprint!("{}", t("Wolmuti IA propone: ", "Wolmuti IA suggests: "));
    set_color(FG);
    kprintln!("{}", what);
    set_color(DIM);
    say!("Controlla e premi Invio, oppure correggi o cancella.", "Check it and press Enter, or change or delete it.");
    set_color(FG);
    Some(resolve(&c, cwd))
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

/// Avvia il programma e raccoglie la risposta: per i comandi e' cio' che segue il byte 1, il resto
/// (avanzamento ed errori) si vede subito.
fn run(what: &str, text: &str) -> Result<String, String> {
    if !loaded() && crate::memory::free_pages() + (crate::fs::cached_pages() as u64) < NEED {
        return Err(t("Memoria libera insufficiente per Wolmuti IA: ne servono 1,3 GB.", "Not enough free memory for Wolmuti IA: it needs 1.3 GB.").to_string());
    }
    let p = crate::pipe::Pipe::new();
    let out = with_bkl(|| {
        *p.readers.g() += 1;
        File::new(FileKind::PipeW(p.clone()), O_WRONLY)
    });
    let pid = crate::launch::start(&[PROGRAM, what, if en() { "en" } else { "it" }, text], "/", Some(out), None, &[], crate::utenti::uid())?;
    let mut answer: Option<Vec<u8>> = None;
    let mut live: Vec<u8> = Vec::new();
    loop {
        let end = crate::launch::exit_code(pid);
        let new: Vec<u8> = with_bkl(|| {
            let v = p.buf.g().drain(..).collect();
            p.wq.wake_all();
            v
        });
        for b in new {
            match &mut answer {
                Some(a) => a.push(b),
                None if b == 1 => answer = Some(Vec::new()),
                None => live.push(b),
            }
        }
        // Una lettera accentata puo' essere arrivata a meta'.
        let n = match core::str::from_utf8(&live) {
            Ok(_) => live.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => live.len(),
        };
        if n > 0 {
            kprint!("{}", String::from_utf8_lossy(&live[..n]));
            live.drain(..n);
        }
        if let Some(c) = end {
            with_bkl(|| *p.readers.g() -= 1);
            return if c == 0 { Ok(String::from_utf8_lossy(&answer.unwrap_or_default()).trim().to_string()) } else { Err(tf!("Wolmuti IA si è fermata (codice {}).", "Wolmuti IA stopped (code {}).", c >> 8)) };
        }
        if crate::shell::stopped() {
            kprintln!("^C");
            crate::process::kill_group(pid);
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
        let there = |p: &str| vfs::with(|v| v.entry(p)).is_ok();
        if there(&crate::comandi::absolute(cwd, x)) {
            continue;
        }
        let places = core::iter::once(alloc::format!("/dati/{x}")).chain(FOLDERS.iter().map(|f| alloc::format!("/dati/{f}/{x}")));
        if let Some(p) = places.into_iter().find(|p| there(p)) {
            *x = p;
        }
    }
    w.join(" ")
}

fn quote(s: String) -> String {
    if s.contains(' ') { alloc::format!("\"{s}\"") } else { s }
}
