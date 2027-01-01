//! Wolmuti AI: un modello linguistico piccolo che gira tutto su questo computer, senza rete.
//!
//! wolmuti-ia comando <it|en|fr|pt|es> <richiesta>   scrive il comando adatto, o niente
//! wolmuti-ia spiega <it|en|fr|pt|es> <messaggio>    spiega un errore
//! wolmuti-ia riassumi|inglese <it|en|fr|pt|es> <testo>  riassume un testo o lo traduce in inglese
//! wolmuti-ia prepara <file>                legge una volta i testi fissi e conserva lo stato
//! wolmuti-ia prova <it|en|fr|pt|es> <file>          prova le richieste di un file `richiesta<TAB>comandi giusti` (`|` = oppure, `*` = qualunque seguito)

mod aiuto;
mod calcolo;
mod gguf;
mod modello;
mod parole;
mod riuso;
mod servizio;

use modello::{Memoria, Modello};
use std::io::{BufReader, BufWriter, Read, Result, Write};
use std::time::Instant;

#[global_allocator]
static MEMORIA: riuso::Riuso = riuso::Riuso::nuovo();

/// Posti in cui puo' stare il modello: sul disco dopo l'installazione, oppure sul CD.
const CARTELLE: [&str; 3] = ["/sistema/ia", "/cd/ia", "/usr/share/osu/ia"];
/// Con WOLMUTI_IA_MODELLO=grande si usa il modello piu' capace, che si scarica a parte.
fn grande() -> bool {
    std::env::var("WOLMUTI_IA_MODELLO").is_ok_and(|m| m == "grande")
}
pub fn modello() -> &'static str {
    if grande() { "modello-grande.gguf" } else { "modello.gguf" }
}
fn stato_pronto() -> &'static str {
    if grande() { "modello-grande.stato" } else { "modello.stato" }
}

/// Le lingue, nell'ordine di kernel/src/lingua.rs.
const LINGUE: [&str; 5] = ["it", "en", "fr", "pt", "es"];

fn cerca(nome: &str) -> Option<String> {
    let mia = std::env::var("WOLMUTI_IA").ok();
    let r = mia.iter().map(|s| s.as_str()).chain(CARTELLE).map(|c| format!("{c}/{nome}")).find(|p| std::path::Path::new(p).exists());
    r
}

pub struct Pronto {
    m: Modello,
    base: [Option<Memoria>; 5],
}

impl Pronto {
    fn carica(avanti: &mut dyn FnMut(usize)) -> Result<Pronto> {
        let p = cerca(modello()).ok_or_else(|| gguf::rotto("manca il modello"))?;
        calcolo::scegli(std::env::var("WOLMUTI_IA_LENTO").is_ok());
        let core = std::env::var("WOLMUTI_IA_CORE").ok().and_then(|x| x.parse().ok());
        // Un core resta al desktop.
        let core = core.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1)).clamp(1, 8);
        let m = Modello::carica(&p, core, avanti)?;
        let base = cerca(stato_pronto()).and_then(|s| Self::stato(&m, &s).ok()).unwrap_or([None, None]);
        let [it, en] = base;
        Ok(Pronto { m, base: [it, en, None, None, None] })
    }
    fn stato(m: &Modello, p: &str) -> Result<[Option<Memoria>; 2]> {
        let mut f = BufReader::with_capacity(1 << 20, std::fs::File::open(p)?);
        let mut h = [0; 8];
        f.read_exact(&mut h)?;
        if u64::from_le_bytes(h) != aiuto::impronta() {
            return Err(gguf::rotto("stato di un'altra versione"));
        }
        Ok([Some(Memoria::riprendi(m, &mut f)?), Some(Memoria::riprendi(m, &mut f)?)])
    }
    fn base(&mut self, l: usize) -> Result<()> {
        if self.base[l].is_none() {
            let b = if l > 1 {
                // Le altre lingue continuano dall'inglese.
                match self.copia(l) {
                    Some(b) => b,
                    None => {
                        self.base(1)?;
                        let mut b = self.base[1].clone().unwrap();
                        self.m.leggi(&mut b, &aiuto::seguito(&self.m, l)?);
                        let _ = tieni(l, &b);
                        b
                    }
                }
            } else if let Some(b) = self.copia(l) {
                b
            } else {
                // Senza lo stato pubblicato (modello piu' capace) la prima volta si legge tutto e si tiene.
                let mut b = self.m.vuota();
                self.m.leggi(&mut b, &aiuto::inizio(&self.m, l)?);
                let _ = tieni(l, &b);
                b
            };
            self.base[l] = Some(b);
        }
        Ok(())
    }
    /// Lo stato di un'altra lingua, tenuto da un'accensione precedente.
    fn copia(&self, l: usize) -> Option<Memoria> {
        let mut f = BufReader::with_capacity(1 << 20, std::fs::File::open(posto(l)?).ok()?);
        let mut h = [0; 8];
        f.read_exact(&mut h).ok()?;
        (u64::from_le_bytes(h) == impronta_di(l)).then(|| Memoria::riprendi(&self.m, &mut f).ok()).flatten()
    }
    pub fn comando(&mut self, l: usize, r: &str) -> Result<Option<String>> {
        self.base(l)?;
        aiuto::comando(&self.m, self.base[l].as_ref().unwrap(), l, r)
    }
    pub fn spiega(&self, l: usize, r: &str, scrivi: &mut dyn FnMut(&str) -> bool) -> Result<()> {
        aiuto::spiega(&self.m, l, r, scrivi)
    }
}

/// Dove l'utente tiene lo stato della sua lingua: la prima volta ci vogliono alcuni secondi, poi e' pronto.
fn posto(l: usize) -> Option<String> {
    let h = std::env::var("HOME").ok().filter(|h| h.starts_with('/') && h.len() > 1)?;
    Some(format!("{h}/.cache/wolmuti-ai/{}{}.stato", LINGUE[l], if grande() { "-grande" } else { "" }))
}

/// L'impronta dei testi fissi letti per la lingua `l`.
fn impronta_di(l: usize) -> u64 {
    if l > 1 { aiuto::impronta_seguito(l) } else { aiuto::impronta() ^ (l as u64 + 1) }
}

/// Un file a meta' non deve restare: si scrive accanto e poi gli si da' il nome.
fn tieni(l: usize, b: &Memoria) -> Result<()> {
    let Some(p) = posto(l) else { return Ok(()) };
    std::fs::create_dir_all(p.rsplit_once('/').unwrap().0)?;
    let q = format!("{p}.nuovo");
    let scrivi = || -> Result<()> {
        let mut f = BufWriter::new(std::fs::File::create(&q)?);
        f.write_all(&impronta_di(l).to_le_bytes())?;
        b.salva(&mut f)?;
        f.flush()?;
        std::fs::rename(&q, &p)
    };
    scrivi().inspect_err(|_| {
        let _ = std::fs::remove_file(&q);
    })
}

fn prepara(uscita: &str) -> Result<()> {
    let mut p = Pronto::carica(&mut |_| {})?;
    p.base = [const { None }; 5];
    let mut f = BufWriter::new(std::fs::File::create(uscita)?);
    f.write_all(&aiuto::impronta().to_le_bytes())?;
    for l in 0..2 {
        p.base(l)?;
        p.base[l].as_ref().unwrap().salva(&mut f)?;
        eprintln!("testo fisso {l}: {} pezzi", p.base[l].as_ref().unwrap().letti);
    }
    f.flush()
}

fn prova(l: usize, file: &str) -> Result<()> {
    let t = Instant::now();
    let mut p = Pronto::carica(&mut |_| {})?;
    p.base(l)?;
    println!("pronto in {:.1} s", t.elapsed().as_secs_f32());
    let (mut ok, mut n, t) = (0, 0, Instant::now());
    for r in std::fs::read_to_string(file)?.lines().filter(|r| !r.is_empty()) {
        let (r, attesi) = r.split_once('\t').ok_or_else(|| gguf::rotto("manca il comando atteso"))?;
        let c = p.comando(l, r)?.unwrap_or_else(|| "-".into());
        let giusto = attesi.split('|').any(|a| a.strip_suffix('*').map_or(c.eq_ignore_ascii_case(a), |a| c.to_lowercase().starts_with(&a.to_lowercase())));
        ok += giusto as usize;
        n += 1;
        println!("{} {r} -> {c}", if giusto { "ok" } else { "NO" });
    }
    println!("{ok} su {n}, {:.2} s per richiesta", t.elapsed().as_secs_f32() / n as f32);
    Ok(())
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let v: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
    let l = |s: &str| LINGUE.iter().position(|l| *l == s).unwrap_or(1);
    let r = match v.as_slice() {
        ["comando" | "spiega" | "riassumi" | "inglese" | "Italiano" | "Francese" | "Portoghese" | "Spagnolo", lingua, resto @ ..] if !resto.is_empty() => servizio::chiedi(v[0], l(lingua), &resto.join(" ")),
        ["servizio"] => servizio::servi(),
        ["prepara", f] => prepara(f),
        ["prova", lingua, f] => prova(l(lingua), f),
        _ => {
            eprintln!("uso: wolmuti-ia comando|spiega it|en|fr|pt|es <testo>");
            std::process::exit(2);
        }
    };
    if let Err(e) = r {
        eprintln!("Wolmuti AI: {e}");
        std::process::exit(1);
    }
}
