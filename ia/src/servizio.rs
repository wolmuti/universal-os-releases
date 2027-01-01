//! Il modello resta in memoria in un processo a parte dello stesso utente, che risponde su una presa
//! locale e si chiude da solo dopo un po' che nessuno lo usa. Nessuno dei due puo' usare la rete.

use crate::aiuto;
use crate::gguf::rotto;
use crate::Pronto;
use std::io::{Read, Result, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;

/// Dopo quanto tempo senza domande la memoria torna libera.
const RIPOSO: Duration = Duration::from_secs(600);
/// Lunghezza massima di una domanda.
const MASSIMO: usize = 6000;

extern "C" {
    fn getuid() -> u32;
    fn setsid() -> i32;
    fn prctl(op: i32, ...) -> i32;
}

/// Da qui in poi il processo puo' aprire solo prese locali e non puo' avviare altri programmi.
fn chiudi_rete() -> Result<()> {
    #[repr(C)]
    struct Passo(u16, u8, u8, u32);
    #[repr(C)]
    struct Filtro(u16, *const Passo);
    const CARICA: u16 = 0x20;
    const UGUALE: u16 = 0x15;
    const ESCI: u16 = 0x06;
    let no = 0x0005_0000 | 13; // errore EACCES
    let p = [
        Passo(CARICA, 0, 0, 4),
        Passo(UGUALE, 1, 0, 0xC000_003E), // x86_64
        Passo(ESCI, 0, 0, no),
        Passo(CARICA, 0, 0, 0),
        Passo(UGUALE, 5, 0, 59),  // execve
        Passo(UGUALE, 4, 0, 322), // execveat
        Passo(UGUALE, 0, 2, 41),  // socket: guarda la famiglia
        Passo(CARICA, 0, 0, 16),
        Passo(UGUALE, 0, 1, 1), // AF_UNIX
        Passo(ESCI, 0, 0, 0x7FFF_0000),
        Passo(ESCI, 0, 0, no),
    ];
    let f = Filtro(p.len() as u16, p.as_ptr());
    let ok = unsafe { prctl(38, 1u64, 0u64, 0u64, 0u64) == 0 && prctl(22, 2u64, &f as *const Filtro) == 0 };
    if ok { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Cartella della presa, leggibile solo dal suo utente.
fn presa() -> Result<String> {
    let uid = unsafe { getuid() };
    let d = format!("/tmp/wolmuti-ia-{uid}");
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&d);
    let m = std::fs::symlink_metadata(&d)?;
    if !m.is_dir() || m.uid() != uid || m.mode() & 0o077 != 0 {
        return Err(rotto("cartella del servizio non sicura"));
    }
    Ok(format!("{d}/presa{}", if crate::modello().contains("grande") { "-grande" } else { "" }))
}

/// Risposta: pezzi di testo che cominciano con un byte. 'p' = avanzamento, 't' = testo, 'e' = errore, 'f' = fine.
fn manda(s: &mut UnixStream, tipo: u8, t: &str) -> Result<()> {
    let mut b = vec![tipo];
    b.extend((t.len() as u32).to_le_bytes());
    b.extend(t.as_bytes());
    s.write_all(&b)
}

pub fn servi() -> Result<()> {
    let p = presa()?;
    if UnixStream::connect(&p).is_ok() {
        return Ok(()); // ce n'e' gia' uno
    }
    let _ = std::fs::remove_file(&p);
    let porta = UnixListener::bind(&p)?;
    chiudi_rete()?;
    let (tx, rx) = channel::<UnixStream>();
    std::thread::spawn(move || {
        for s in porta.incoming().flatten() {
            if tx.send(s).is_err() {
                return;
            }
        }
    });
    let mut pronto: Option<Pronto> = None;
    loop {
        let mut s = match rx.recv_timeout(RIPOSO) {
            Ok(s) => s,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut d = vec![0; MASSIMO + 2];
        let mut n = 0;
        while n < d.len() && !d[..n].ends_with(b"\0") {
            match s.read(&mut d[n..]) {
                Ok(k) if k > 0 => n += k,
                _ => break,
            }
        }
        let Some(d) = d[..n].strip_suffix(b"\0") else { continue };
        let d = String::from_utf8_lossy(d).into_owned();
        let (Some(tipo), Some(l), Some(testo)) = (d.get(..1), d.get(1..2), d.get(2..)) else { continue };
        let l = l.parse().unwrap_or(1).min(crate::LINGUE.len() - 1);
        if pronto.is_none() {
            let (mut letti, mut detti) = (0, 0);
            let r = Pronto::carica(&mut |b| {
                letti += b;
                if letti / 40_000_000 > detti {
                    detti = letti / 40_000_000;
                    let _ = manda(&mut s, b'p', &format!("{}", letti / 1_000_000));
                }
            });
            match r {
                Ok(x) => {
                    pronto = Some(x);
                    // Avanzamento vuoto: caricato, da qui si legge la richiesta.
                    let _ = manda(&mut s, b'p', "");
                }
                Err(e) => {
                    let _ = manda(&mut s, b'e', &e.to_string());
                    break;
                }
            }
        }
        let q = pronto.as_mut().unwrap();
        let r = if tipo == "c" {
            q.comando(l, testo).and_then(|c| manda(&mut s, b't', &c.unwrap_or_default()))
        } else if let Some(x) = aiuto::LAVORI.iter().find(|x| x.0.starts_with(&tipo)) {
            aiuto::testo(&q.m, l, x.0, testo, &mut |t| manda(&mut s, b't', t).is_ok())
        } else {
            q.spiega(l, testo, &mut |t| manda(&mut s, b't', t).is_ok())
        };
        let _ = match r {
            Ok(()) => manda(&mut s, b'f', ""),
            Err(e) => manda(&mut s, b'e', &e.to_string()),
        };
    }
    let _ = std::fs::remove_file(&p);
    Ok(())
}

fn collega() -> Result<UnixStream> {
    let p = presa()?;
    if let Ok(s) = UnixStream::connect(&p) {
        return Ok(s);
    }
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut c = Command::new(std::env::current_exe()?);
    c.arg("servizio").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).current_dir("/");
    unsafe { c.pre_exec(|| { setsid(); Ok(()) }) };
    let mut figlio = c.spawn()?;
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(s) = UnixStream::connect(&p) {
            return Ok(s);
        }
        if let Some(x) = figlio.try_wait()? {
            if !x.success() {
                break;
            }
        }
    }
    Err(rotto("il servizio non parte"))
}

pub fn chiedi(tipo: &str, l: usize, testo: &str) -> Result<()> {
    if crate::cerca(crate::modello()).is_none() {
        return Err(rotto(["il modello non c'è", "the model is missing", "le modèle est absent", "falta o modelo", "falta el modelo"][l]));
    }
    let mut testo: String = testo.chars().filter(|c| *c != '\0').collect();
    while testo.len() > MASSIMO {
        testo.pop();
    }
    let mut s = collega()?;
    s.write_all(format!("{}{l}{testo}\0", &tipo[..1]).as_bytes())?;
    let mut avanza = false;
    // Il Terminale riconosce la proposta da questo byte: il resto e' avanzamento o errori.
    let mut segno = tipo != "spiega";
    loop {
        let mut h = [0; 5];
        s.read_exact(&mut h)?;
        let mut b = vec![0; u32::from_le_bytes(h[1..].try_into().unwrap()).min(1 << 16) as usize];
        s.read_exact(&mut b)?;
        let t = String::from_utf8_lossy(&b);
        if (h[0] != b'p' || t.is_empty()) && avanza {
            eprint!("\r{:48}\r", "");
            avanza = false;
        }
        match h[0] {
            b'p' if t.is_empty() => {}
            b'p' => {
                avanza = true;
                eprint!("\r{} {t} MB", ["Accendo Wolmuti AI...", "Starting Wolmuti AI...", "Démarrage de Wolmuti AI...", "A iniciar o Wolmuti AI...", "Iniciando Wolmuti AI..."][l]);
            }
            b't' => {
                if std::mem::take(&mut segno) {
                    print!("\x01");
                }
                print!("{t}");
                std::io::stdout().flush()?;
            }
            b'f' => {
                println!();
                return Ok(());
            }
            _ => return Err(rotto(&t)),
        }
    }
}
