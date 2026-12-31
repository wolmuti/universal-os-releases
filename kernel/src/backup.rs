//! Copia di sicurezza dei documenti su una chiavetta, un disco esterno o una cartella di rete.
//! Si copiano solo i file nuovi o cambiati; di quelli cambiati resta anche la versione di prima.

use crate::lingua::{err, t};
use crate::{copia, esterni, interrupts, tf, time, ufs, utenti, vfs};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Mutex;

#[derive(Clone, Default)]
pub struct Config {
    /// Cartella che contiene la copia, vuota se non e' stata scelta.
    pub place: String,
    /// Ogni quanti giorni: 0 solo a mano.
    pub every: u32,
    /// Anche la cartella Scaricati.
    pub downloads: bool,
    /// Ultima copia riuscita, in secondi dal 1970.
    pub last: u64,
}

static CONFIG: Mutex<Option<(u32, Config)>> = Mutex::new(None);
/// La copia in corso e' la nostra.
static RUNNING: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);

pub const EVERY: [(u32, &str, &str); 3] = [(0, "Solo a mano", "Only by hand"), (1, "Ogni giorno", "Every day"), (7, "Ogni settimana", "Every week")];

fn file() -> String {
    format!("/config/backup{}.txt", utenti::suffix())
}

pub fn config() -> Config {
    let me = utenti::uid();
    if let Some((u, c)) = CONFIG.lock().as_ref() {
        if *u == me {
            return c.clone();
        }
    }
    let raw = vfs::with(|v| v.system.as_ref().and_then(|s| s.read(&file(), ufs::ROOT_CRED).ok())).unwrap_or_default();
    let mut c = Config { downloads: true, ..Default::default() };
    for l in String::from_utf8_lossy(&raw).lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        match k {
            "dove" => c.place = v.into(),
            "ogni" => c.every = v.parse().unwrap_or(0),
            "scaricati" => c.downloads = v == "1",
            "ultima" => c.last = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    *CONFIG.lock() = Some((me, c.clone()));
    c
}

pub fn set(c: Config) -> Result<(), &'static str> {
    let s = format!("dove={}\nogni={}\nscaricati={}\nultima={}\n", c.place, c.every, c.downloads as u8, c.last);
    *CONFIG.lock() = Some((utenti::uid(), c));
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&file(), ufs::ROOT_CRED, s.as_bytes()))
}

/// Dove si puo' salvare: i dischi esterni scrivibili e la cartella aperta in Esplora, se e' in rete.
pub fn places(open: &str) -> Vec<String> {
    let mut l: Vec<String> = esterni::infos().into_iter().filter(|d| d.writable).map(|d| format!("/esterni/{}", d.name)).collect();
    // Serve almeno /rete/computer/cartella.
    if open.starts_with("/rete/") && open.matches('/').count() >= 3 || open.starts_with("/condivise/") {
        l.push(open.into());
    }
    let now = config().place;
    if !now.is_empty() && !l.contains(&now) {
        l.push(now);
    }
    l
}

fn folder(c: &Config) -> String {
    let who = utenti::current().dir;
    // Fino alla 1.4.0 la cartella aveva il nome vecchio: chi ce l'ha continua li', senza rifare tutto.
    let old = vfs::join(&c.place, &format!("Universal OS - {who}"));
    if vfs::with(|v| v.exists(&old)) { old } else { vfs::join(&c.place, &format!("Wolmuti OS - {who}")) }
}

pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed) && copia::busy()
}

/// Comincia la copia, che va avanti da sola mentre si lavora.
pub fn start() -> Result<(), String> {
    let c = config();
    if c.place.is_empty() {
        return Err(t("Prima scegli dove salvare.", "First choose where to save.").into());
    }
    let there = vfs::with(|v| v.list(&c.place).is_ok());
    if !there {
        return Err(tf!("{} non è raggiungibile: collega il disco, oppure apri la cartella in Esplora.", "{} cannot be reached: plug in the disk, or open the folder in the file manager.", c.place));
    }
    let to = folder(&c);
    let r = (|| {
        if !vfs::with(|v| v.exists(&to)) {
            vfs::with(|v| v.mkdir(&to))?;
        }
        let list = vfs::with(|v| v.list("/dati"))?;
        let list = list.into_iter().filter(|e| !e.name.starts_with('.') && !matches!(e.name.as_str(), "Cestino" | "Utenti") && (c.downloads || e.name != "Scaricati"));
        copia::sync(list.map(|e| (vfs::join("/dati", &e.name), vfs::join(&to, &e.name))).collect(), true)
    })();
    r.map_err(|e| err(e))?;
    RUNNING.store(true, Ordering::Relaxed);
    Ok(())
}

/// Riporta nel computer cio' che manca, senza toccare quello che c'e'.
pub fn restore() -> Result<(), String> {
    let from = folder(&config());
    let list = vfs::with(|v| v.list(&from)).map_err(|_| tf!("In {} non c'è una copia da riprendere.", "There is no backup to restore in {}.", config().place))?;
    copia::sync(list.into_iter().map(|e| (vfs::join(&from, &e.name), vfs::join("/dati", &e.name))).collect(), false).map_err(|e| err(e))
}

/// Una copia e' finita: se era la nostra se ne prende nota.
pub fn ended(r: &Result<String, String>) {
    if !RUNNING.swap(false, Ordering::Relaxed) {
        return;
    }
    if r.is_ok() {
        let _ = set(Config { last: time::real_s(), ..config() });
    }
    crate::gui::panel_result(r.clone());
}

/// Dal ciclo principale: fa partire la copia quando e' ora.
pub fn tick() {
    let now = interrupts::uptime_ms();
    if now < NEXT.load(Ordering::Relaxed) || copia::busy() || !crate::gui::session_open() || vfs::with(|v| v.data.is_none()) {
        return;
    }
    NEXT.store(now + 15_000, Ordering::Relaxed);
    let c = config();
    if c.every == 0 || c.place.is_empty() || time::real_s() < c.last + c.every as u64 * 86_400 {
        return;
    }
    // Un disco esterno assente si vede subito; una cartella di rete si prova di rado.
    if let Some(d) = c.place.strip_prefix("/esterni/") {
        let d = d.split('/').next().unwrap_or("");
        if !esterni::infos().iter().any(|i| i.name == d) {
            return;
        }
    }
    match start() {
        Ok(()) => crate::gui::message(&tf!("Copia di sicurezza su {}…", "Backing up to {}…", c.place)),
        Err(e) => {
            NEXT.store(now + 30 * 60_000, Ordering::Relaxed);
            crate::serial_log(format_args!("[backup] {}", e));
        }
    }
}

/// "oggi alle 15:20", oppure la data.
pub fn last_text() -> String {
    let c = config();
    if c.last == 0 {
        return t("mai", "never").to_string();
    }
    let d = time::local(c.last);
    let n = time::now_local();
    if (d.year, d.month, d.day) == (n.year, n.month, n.day) {
        tf!("oggi alle {:02}:{:02}", "today at {:02}:{:02}", d.hour, d.minute)
    } else {
        format!("{:02}/{:02}/{} {:02}:{:02}", d.day, d.month, d.year, d.hour, d.minute)
    }
}
