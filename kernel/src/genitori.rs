//! Controllo dei genitori: per ogni utente non amministratore un orario permesso, un tempo massimo al giorno
//! e Internet acceso o spento. Li sceglie un amministratore dal Pannello.
//!
//! /config/genitori.txt: numero dell'utente, da, a (minuti dalla mezzanotte), minuti al giorno (0 = senza limite), Internet (1/0).
//! /config/genitori-uso.txt: numero dell'utente, giorno, minuti usati.

use crate::lingua::t;
use crate::ufs::ROOT_CRED;
use crate::{tf, time, utenti, vfs};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

const PATH: &str = "/config/genitori.txt";
const USED: &str = "/config/genitori-uso.txt";

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub uid: u32,
    /// Orario permesso; uguali vuol dire sempre.
    pub from: u16,
    pub to: u16,
    /// Minuti al giorno; 0 vuol dire senza limite.
    pub daily: u16,
    pub net: bool,
}

impl Limit {
    fn free(uid: u32) -> Limit {
        Limit { uid, from: 0, to: 0, daily: 0, net: true }
    }
    pub fn any(&self) -> bool {
        self.from != self.to || self.daily != 0 || !self.net
    }
    /// L'orario come lo scrive una persona: "8:00-20:30", vuoto se non c'e'.
    pub fn hours(&self) -> String {
        if self.from == self.to { String::new() } else { format!("{}:{:02}-{}:{:02}", self.from / 60, self.from % 60, self.to / 60, self.to % 60) }
    }
    fn inside(&self, minute: u16) -> bool {
        if self.from == self.to {
            true
        } else if self.from < self.to {
            (self.from..self.to).contains(&minute)
        } else {
            // A cavallo della mezzanotte.
            minute >= self.from || minute < self.to
        }
    }
}

struct State {
    limits: Vec<Limit>,
    /// Utente, giorno (dal 1970), minuti usati.
    used: Vec<(u32, u32, u16)>,
    /// L'ultimo minuto contato.
    minute: u64,
}

static STATE: Mutex<State> = Mutex::new(State { limits: Vec::new(), used: Vec::new(), minute: 0 });

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    without_interrupts(|| f(&mut STATE.lock()))
}

fn read(path: &str) -> String {
    String::from_utf8_lossy(&vfs::with(|v| v.system.as_ref().and_then(|f| f.read(path, ROOT_CRED).ok())).unwrap_or_default()).into_owned()
}

fn write(path: &str, s: &str) -> Result<(), &'static str> {
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(path, ROOT_CRED, s.as_bytes()))
}

pub fn load() {
    let limits = read(PATH)
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 5).then(|| Some(Limit { uid: f[0].parse().ok()?, from: f[1].parse().ok()?, to: f[2].parse().ok()?, daily: f[3].parse().ok()?, net: f[4] == "1" }))?
        })
        .filter(|l| l.from < 1440 && l.to < 1440)
        .collect();
    let used = read(USED)
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some((f.next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()?.parse().ok()?))
        })
        .collect();
    st(|s| (s.limits, s.used) = (limits, used));
}

pub fn get(uid: u32) -> Limit {
    st(|s| s.limits.iter().find(|l| l.uid == uid).copied()).unwrap_or(Limit::free(uid))
}

/// "8:00-20:30", "8-20" oppure vuoto.
fn parse_hours(s: &str) -> Result<(u16, u16), String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok((0, 0));
    }
    let bad = || String::from(t("Scrivi l'orario così: 8:00-20:30 (vuoto = sempre).", "Type the hours like this: 8:00-20:30 (empty = always)."));
    let one = |x: &str| {
        let (h, m) = x.trim().split_once([':', '.']).unwrap_or((x.trim(), "0"));
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    let (a, b) = s.split_once('-').ok_or_else(bad)?;
    match (one(a), one(b)) {
        (Some(a), Some(b)) if a != b => Ok((a, b)),
        _ => Err(bad()),
    }
}

/// Le scelte dell'amministratore per un utente, come le ha scritte.
pub fn set(uid: u32, hours: &str, daily: &str, net: bool) -> Result<(), String> {
    if utenti::list().iter().any(|u| u.uid == uid && u.admin) {
        return Err(t("I limiti valgono solo per gli utenti non amministratori.", "Limits only apply to users who are not administrators.").into());
    }
    let (from, to) = parse_hours(hours)?;
    let daily: u16 = match daily.trim() {
        "" => 0,
        d => d.parse().ok().filter(|m| (5..=1439).contains(m)).ok_or_else(|| String::from(t("I minuti al giorno vanno da 5 a 1439 (vuoto = senza limite).", "Minutes a day go from 5 to 1439 (empty = no limit).")))?,
    };
    let l = Limit { uid, from, to, daily, net };
    let text = st(|s| {
        s.limits.retain(|x| x.uid != uid);
        if l.any() {
            s.limits.push(l);
        }
        s.limits.iter().map(|l| format!("{}\t{}\t{}\t{}\t{}\n", l.uid, l.from, l.to, l.daily, l.net as u8)).collect::<String>()
    });
    write(PATH, &text).map_err(|e| crate::lingua::err(e))
}

/// Tolto un utente, i suoi limiti non servono piu'.
pub fn forget(uid: u32) {
    let text = st(|s| {
        s.limits.retain(|x| x.uid != uid);
        s.used.retain(|x| x.0 != uid);
        s.limits.iter().map(|l| format!("{}\t{}\t{}\t{}\t{}\n", l.uid, l.from, l.to, l.daily, l.net as u8)).collect::<String>()
    });
    let _ = write(PATH, &text);
}

fn today() -> (u32, u16) {
    let n = time::now_local();
    ((time::unix(&n) / 86_400) as u32, n.hour as u16 * 60 + n.minute as u16)
}

fn used_today(s: &State, uid: u32, day: u32) -> u16 {
    s.used.iter().find(|u| u.0 == uid && u.1 == day).map(|u| u.2).unwrap_or(0)
}

/// Quanti minuti restano adesso a questo utente: niente se non ha limiti, zero se non puo' usare il computer.
pub fn left(uid: u32) -> Option<u16> {
    let l = get(uid);
    if l.from == l.to && l.daily == 0 {
        return None;
    }
    let (day, minute) = today();
    if !l.inside(minute) {
        return Some(0);
    }
    let mut left = u16::MAX;
    if l.from != l.to {
        left = (l.to + 1440 - minute) % 1440;
    }
    if l.daily != 0 {
        left = left.min(l.daily.saturating_sub(st(|s| used_today(s, uid, day))));
    }
    Some(left)
}

/// Puo' entrare adesso? Se no, la frase da mostrargli.
pub fn allowed(uid: u32) -> Result<(), String> {
    let l = get(uid);
    let (_, minute) = today();
    if !l.inside(minute) {
        return Err(tf!("A quest'ora non puoi usare il computer. Orario permesso: {}.", "You cannot use the computer at this time. Allowed hours: {}.", l.hours()));
    }
    match left(uid) {
        Some(0) => Err(t("Per oggi il tuo tempo al computer è finito.", "Your computer time for today is over.").into()),
        _ => Ok(()),
    }
}

/// Internet e' spento per chi sta usando il computer?
pub fn net_blocked() -> bool {
    !get(utenti::uid()).net
}

/// Dal desktop, a sessione aperta: conta i minuti. Restituisce i minuti rimasti quando sono 5, 1 o 0.
pub fn tick() -> Option<u16> {
    let uid = utenti::uid();
    let minute = time::real_s() / 60;
    let first = st(|s| {
        let first = s.minute == 0;
        if s.minute == minute {
            return None;
        }
        s.minute = minute;
        Some(first)
    })?;
    let l = get(uid);
    if l.from == l.to && l.daily == 0 {
        return None;
    }
    let (day, _) = today();
    if !first && l.daily != 0 {
        let text = st(|s| {
            // Restano solo i conti di oggi.
            s.used.retain(|u| u.1 == day);
            match s.used.iter_mut().find(|u| u.0 == uid) {
                Some(u) => u.2 = u.2.saturating_add(1),
                None => s.used.push((uid, day, 1)),
            }
            s.used.iter().map(|u| format!("{}\t{}\t{}\n", u.0, u.1, u.2)).collect::<String>()
        });
        let _ = write(USED, &text);
    }
    left(uid).filter(|m| matches!(m, 0 | 1 | 5))
}

/// Uscito l'utente, il conto dei minuti riparte dal prossimo ingresso.
pub fn pause() {
    st(|s| s.minute = 0);
}
