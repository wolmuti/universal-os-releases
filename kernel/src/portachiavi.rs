//! Il portachiavi: le password dell'utente in un file chiuso con una password principale.
//!
//! /config/portachiavi<utente>.txt: poche righe di testo; i dati sono cifrati con ChaCha20-Poly1305,
//! la chiave viene dalla password principale con Argon2id. Senza la password non si apre e non si recupera.

use crate::cassaforte::{hex, stretch, unhex};
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use chacha20poly1305::{AeadInPlace, ChaCha20Poly1305, KeyInit};

type R<T> = Result<T, &'static str>;

const MARK: &[u8] = b"osu-portachiavi";
const BAD: &str = "il file del portachiavi è rovinato";

#[derive(Clone, Default)]
pub struct Entry {
    pub name: String,
    pub user: String,
    pub secret: String,
}

/// Il portachiavi aperto: la chiave resta in memoria finche' non si chiude.
pub struct Ring {
    key: [u8; 32],
    salt: [u8; 16],
    memory: u32,
    rounds: u32,
    pub entries: Vec<Entry>,
}

fn file() -> String {
    format!("/config/portachiavi{}.txt", crate::utenti::suffix())
}

pub fn exists() -> bool {
    vfs::with(|v| v.system.as_ref().is_some_and(|fs| fs.read(&file(), crate::ufs::ROOT_CRED).is_ok()))
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

impl Ring {
    /// Un portachiavi nuovo e vuoto, gia' scritto sul disco.
    pub fn create(master: &str) -> R<Ring> {
        let mut salt = [0; 16];
        crate::random::fill(&mut salt);
        // 32 MiB, meno sui computer con poca memoria.
        let memory = ((crate::memory::total_pages() * 4 / 32) as u32).clamp(8 * 1024, 32 * 1024);
        let r = Ring { key: stretch(master, &salt, memory, 3)?, salt, memory, rounds: 3, entries: Vec::new() };
        r.save()?;
        Ok(r)
    }

    /// Apre quello che c'e': niente se la password e' sbagliata.
    pub fn open(master: &str) -> R<Option<Ring>> {
        let raw = vfs::with(|v| v.system.as_ref().ok_or("sistema non montato")?.read(&file(), crate::ufs::ROOT_CRED))?;
        let text = String::from_utf8_lossy(&raw);
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim()).ok_or(BAD);
        let memory: u32 = get("memoria ")?.parse().map_err(|_| BAD)?;
        let rounds: u32 = get("giri ")?.parse().map_err(|_| BAD)?;
        let salt: [u8; 16] = unhex(get("sale ")?).and_then(|v| v.try_into().ok()).ok_or(BAD)?;
        let nonce: [u8; 12] = unhex(get("nonce ")?).and_then(|v| v.try_into().ok()).ok_or(BAD)?;
        let mut data = unhex(get("dati ")?).ok_or(BAD)?;
        // Un file manomesso non deve poter chiedere tutta la memoria.
        if memory > 256 * 1024 {
            return Err(BAD);
        }
        let key = stretch(master, &salt, memory, rounds).map_err(|_| BAD)?;
        if ChaCha20Poly1305::new(&key.into()).decrypt_in_place(&nonce.into(), MARK, &mut data).is_err() {
            return Ok(None);
        }
        let entries = String::from_utf8_lossy(&data)
            .lines()
            .filter_map(|l| {
                let mut p = l.split('\t');
                Some(Entry { name: p.next()?.into(), user: p.next()?.into(), secret: p.next()?.into() })
            })
            .collect();
        data.fill(0);
        Ok(Some(Ring { key, salt, memory, rounds, entries }))
    }

    pub fn save(&self) -> R<()> {
        let mut data: Vec<u8> = Vec::new();
        for e in &self.entries {
            data.extend_from_slice(format!("{}\t{}\t{}\n", clean(&e.name), clean(&e.user), clean(&e.secret)).as_bytes());
        }
        let mut nonce = [0; 12];
        crate::random::fill(&mut nonce);
        ChaCha20Poly1305::new(&self.key.into()).encrypt_in_place(&nonce.into(), MARK, &mut data).map_err(|_| "cifratura non riuscita")?;
        let s = format!("portachiavi 1\nmemoria {}\ngiri {}\nsale {}\nnonce {}\ndati {}\n", self.memory, self.rounds, hex(&self.salt), hex(&nonce), hex(&data));
        vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&file(), crate::ufs::ROOT_CRED, s.as_bytes()))
    }
}

impl Drop for Ring {
    /// Chiuso il portachiavi, chiave e password non restano in memoria.
    fn drop(&mut self) {
        self.key.fill(0);
        for e in &mut self.entries {
            for s in [&mut e.name, &mut e.user, &mut e.secret] {
                // Sicuro: zeri al posto dei byte, e subito dopo la stringa viene svuotata.
                unsafe { s.as_bytes_mut().fill(0) };
                s.clear();
            }
        }
    }
}

/// Una password casuale di 18 caratteri: lettere, cifre e segni, senza quelli che si confondono.
pub fn invent() -> String {
    const SET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789-_.!+=";
    let mut out = String::new();
    while out.len() < 18 {
        let mut b = [0u8; 32];
        crate::random::fill(&mut b);
        // Si scartano i byte che farebbero uscire alcuni caratteri piu' spesso degli altri.
        let top = 256 - 256 % SET.len();
        for x in b.into_iter().filter(|x| (*x as usize) < top).take(18 - out.len()) {
            out.push(SET[x as usize % SET.len()] as char);
        }
    }
    out
}
