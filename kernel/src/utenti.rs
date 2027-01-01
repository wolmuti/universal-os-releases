//! Utenti del computer: nomi, password, cartelle e impostazioni separate.
//!
//! L'elenco sta in /sistema/config/utenti.txt. L'utente 1000 e' quello creato con il sistema, sempre
//! amministratore, e vede tutta la partizione dati; per gli altri "/dati" e' la loro cartella
//! /dati/Utenti/<cartella>.

use crate::lingua::t;
use crate::ufs::{Cred, ROOT_CRED};
use crate::vfs;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use sha2::{Digest, Sha256};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub const FIRST: u32 = 1000;
/// L'ospite: entra senza password e quando esce non resta niente di suo.
pub const GUEST: u32 = 59_999;
const GUEST_DIR: &str = "ospite";
const PATH: &str = "/config/utenti.txt";
const ROUNDS: u32 = 60_000;
const MAX: usize = 12;

#[derive(Clone)]
pub struct User {
    pub uid: u32,
    /// Nome mostrato.
    pub name: String,
    /// Nome della cartella: non cambia piu' dopo la creazione.
    pub dir: String,
    pub admin: bool,
    salt: String,
    /// Vuoto: nessuna password.
    hash: String,
}

impl User {
    pub fn locked(&self) -> bool {
        !self.hash.is_empty()
    }
}

static USERS: Mutex<Vec<User>> = Mutex::new(Vec::new());
static CURRENT: AtomicU32 = AtomicU32::new(FIRST);

fn with<T>(f: impl FnOnce(&mut Vec<User>) -> T) -> T {
    without_interrupts(|| f(&mut USERS.lock()))
}

pub fn list() -> Vec<User> {
    with(|l| l.clone())
}
pub fn uid() -> u32 {
    CURRENT.load(Ordering::Relaxed)
}
pub fn current() -> User {
    let id = uid();
    with(|l| l.iter().find(|u| u.uid == id).cloned()).unwrap_or(User { uid: FIRST, name: t("Utente", "User").into(), dir: "utente".into(), admin: true, salt: String::new(), hash: String::new() })
}
pub fn cred() -> Cred {
    Cred { uid: uid() as u16, gid: uid() as u16 }
}
pub fn home() -> String {
    format!("/home/{}", current().dir)
}
/// Le impostazioni degli altri utenti stanno in file con il loro numero.
pub fn suffix() -> String {
    if uid() == FIRST { String::new() } else { format!("-{}", uid()) }
}
/// Serve chiedere chi sta usando il computer?
pub fn must_ask() -> bool {
    with(|l| l.len() > 1 || l.iter().any(|u| u.locked()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Una chiave ricavata dalla password.
pub fn stretch(salt: &str, password: &str) -> [u8; 32] {
    use hmac::Mac;
    let mac = |d: &[u8]| {
        let mut m = <hmac::Hmac<Sha256> as Mac>::new_from_slice(password.as_bytes()).expect("chiave");
        m.update(d);
        <[u8; 32]>::from(m.finalize().into_bytes())
    };
    // PBKDF2 con un solo blocco.
    let mut u = mac(&[salt.as_bytes(), &[0, 0, 0, 1]].concat());
    let mut out = u;
    for _ in 1..ROUNDS {
        u = mac(&u);
        out.iter_mut().zip(u).for_each(|(a, b)| *a ^= b);
    }
    out
}

fn digest(salt: &str, password: &str) -> String {
    hex(&stretch(salt, password))
}

pub fn check(u: &User, password: &str) -> bool {
    // Il confronto tra le impronte non rivela nulla: chi chiama non conosce il sale.
    !u.locked() || Sha256::digest(digest(&u.salt, password)) == Sha256::digest(&u.hash)
}

pub fn load() {
    let raw = vfs::with(|v| v.system.as_ref().and_then(|f| f.read(PATH, ROOT_CRED).ok())).unwrap_or_default();
    let mut l: Vec<User> = String::from_utf8_lossy(&raw)
        .lines()
        .filter_map(|x| {
            let f: Vec<&str> = x.split('\t').collect();
            (f.len() == 6).then(|| Some(User { uid: f[0].parse().ok()?, name: f[1].into(), dir: f[2].into(), admin: f[3] == "1", salt: f[4].into(), hash: f[5].into() }))?
        })
        .filter(|u| u.uid >= FIRST && u.uid < 60_000)
        .collect();
    if !l.iter().any(|u| u.uid == FIRST) {
        l.insert(0, User { uid: FIRST, name: t("Utente", "User").into(), dir: "utente".into(), admin: true, salt: String::new(), hash: String::new() });
    }
    with(|x| *x = l);
}

/// Il contenuto del file: serve anche a chi installa.
pub fn text() -> String {
    with(|l| l.iter().map(|u| format!("{}\t{}\t{}\t{}\t{}\t{}\n", u.uid, u.name, u.dir, u.admin as u8, u.salt, u.hash)).collect())
}

/// Come `text`, con il nome e la password scelti nell'installazione per il primo utente.
pub fn text_with(name: &str, password: &str) -> Result<String, &'static str> {
    let name = valid_name(name)?;
    let (salt, hash) = hash_of(password);
    let first = format!("{FIRST}\t{name}\tutente\t1\t{salt}\t{hash}\n");
    Ok(with(|l| l.iter().filter(|u| u.uid != FIRST && u.name.to_lowercase() != name.to_lowercase()).fold(first, |s, u| s + &format!("{}\t{}\t{}\t{}\t{}\t{}\n", u.uid, u.name, u.dir, u.admin as u8, u.salt, u.hash))))
}

fn save() -> Result<(), &'static str> {
    let text = text();
    vfs::with(|v| {
        let f = v.system.as_mut().ok_or("sistema non montato")?;
        f.write(PATH, ROOT_CRED, text.as_bytes())?;
        f.chmod(PATH, 0o600, ROOT_CRED)
    })
}

pub fn valid_name(name: &str) -> Result<String, &'static str> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 32 || n.contains(['\t', '\n', '/', ':']) {
        return Err("nome non valido");
    }
    Ok(n.to_string())
}

/// Le cartelle dei documenti di un utente che non sia il primo.
fn folders(v: &mut vfs::Vfs, dir: &str) -> Result<(), &'static str> {
    if !v.exists("/dati/Utenti") {
        v.mkdir("/dati/Utenti")?;
    }
    let base = format!("/dati/Utenti/{dir}");
    if !v.exists(&base) {
        v.mkdir(&base)?;
        for d in ["Documenti", "Immagini", "Musica", "Scaricati"] {
            v.mkdir(&format!("{base}/{d}"))?;
        }
    }
    Ok(())
}

pub fn add(name: &str, password: &str, admin: bool) -> Result<(), &'static str> {
    let name = valid_name(name)?;
    let l = list();
    if l.len() >= MAX {
        return Err("troppi utenti");
    }
    if l.iter().any(|u| u.name.to_lowercase() == name.to_lowercase()) {
        return Err("esiste gia' un utente con questo nome");
    }
    let id = l.iter().map(|u| u.uid).filter(|u| *u != GUEST).max().unwrap_or(FIRST) + 1;
    let plain: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    // Un utente tolto puo' aver lasciato la sua cartella cifrata: il nome non si riusa.
    let dir = if plain.trim_matches('-').is_empty() || l.iter().any(|u| u.dir == plain) || plain == "utente" || crate::cassaforte::has_dir(&plain) { format!("{plain}{id}") } else { plain };
    with(|l| l.push(User { uid: id, name, dir: dir.clone(), admin, salt: String::new(), hash: String::new() }));
    if !password.is_empty() {
        set_hash(id, password);
    }
    vfs::with(|v| {
        // Se chi lo crea ha la cartella cifrata, "Dati" e' solo la sua: le cartelle nascono al primo ingresso.
        if !crate::cassaforte::active() {
            folders(v, &dir)?;
        }
        let f = v.system.as_mut().ok_or("sistema non montato")?;
        let p = format!("/utenti/{dir}");
        let _ = f.mkdir(&p, ROOT_CRED, 0o700);
        f.chown(&p, id as u16, id as u16, ROOT_CRED)
    })?;
    save()
}

fn hash_of(password: &str) -> (String, String) {
    if password.is_empty() {
        (String::new(), String::new())
    } else {
        let mut b = [0u8; 16];
        crate::random::fill(&mut b);
        let s = hex(&b);
        let h = digest(&s, password);
        (s, h)
    }
}

fn set_hash(id: u32, password: &str) {
    let (salt, hash) = hash_of(password);
    with(|l| {
        if let Some(u) = l.iter_mut().find(|u| u.uid == id) {
            (u.salt, u.hash) = (salt, hash);
        }
    });
}

pub fn set_password(id: u32, password: &str) -> Result<(), &'static str> {
    if id == GUEST {
        return Err("l'ospite non ha password");
    }
    set_hash(id, password);
    save()
}

pub fn rename(id: u32, name: &str) -> Result<(), &'static str> {
    let name = valid_name(name)?;
    with(|l| {
        if l.iter().any(|u| u.uid != id && u.name.to_lowercase() == name.to_lowercase()) {
            return Err("esiste gia' un utente con questo nome");
        }
        if let Some(u) = l.iter_mut().find(|u| u.uid == id) {
            u.name = name;
        }
        Ok(())
    })?;
    save()
}

pub fn set_admin(id: u32, on: bool) -> Result<(), &'static str> {
    with(|l| {
        if let Some(u) = l.iter_mut().find(|u| u.uid == id && u.uid != FIRST && u.uid != GUEST) {
            u.admin = on;
        }
    });
    save()
}

/// Toglie un utente. I suoi documenti restano in /dati/Utenti.
pub fn remove(id: u32) -> Result<(), &'static str> {
    if id == FIRST || id == uid() {
        return Err("questo utente non si puo' togliere");
    }
    with(|l| l.retain(|u| u.uid != id));
    crate::condividi::forget(id);
    crate::genitori::forget(id);
    save()
}

/// L'utente ospite c'e'?
pub fn guest_on() -> bool {
    with(|l| l.iter().any(|u| u.uid == GUEST))
}

/// Accende o spegne l'utente ospite.
pub fn set_guest(on: bool) -> Result<(), &'static str> {
    if uid() == GUEST {
        return Err("questo utente non si puo' togliere");
    }
    if on == guest_on() {
        return Ok(());
    }
    if on {
        let name = t("Ospite", "Guest");
        if with(|l| l.iter().any(|u| u.name.to_lowercase() == name.to_lowercase() || u.dir == GUEST_DIR)) {
            return Err("esiste gia' un utente con questo nome");
        }
        with(|l| l.push(User { uid: GUEST, name: name.into(), dir: GUEST_DIR.into(), admin: false, salt: String::new(), hash: String::new() }));
        vfs::with(|v| {
            let f = v.system.as_mut().ok_or("sistema non montato")?;
            let p = format!("/utenti/{GUEST_DIR}");
            let _ = f.mkdir(&p, ROOT_CRED, 0o700);
            f.chown(&p, GUEST as u16, GUEST as u16, ROOT_CRED)
        })?;
    } else {
        wipe_guest();
        with(|l| l.retain(|u| u.uid != GUEST));
    }
    save()
}

/// Toglie tutto cio' che l'ospite ha lasciato: documenti, impostazioni, file dei programmi.
pub fn wipe_guest() {
    let suffix = format!("-{GUEST}");
    vfs::with(|v| {
        let (base, cred) = (core::mem::take(&mut v.base), v.cred);
        v.cred = ROOT_CRED;
        let dir = format!("/dati/Utenti/{GUEST_DIR}");
        if v.exists(&dir) {
            if let Err(e) = v.remove(&dir) {
                crate::serial_log(format_args!("[utenti] ospite: {e}"));
            }
        }
        // Le impostazioni dell'ospite hanno il suo numero nel nome.
        for e in v.list("/sistema/config").unwrap_or_default() {
            if !e.is_dir && e.name.contains(&suffix) {
                let _ = v.remove(&format!("/sistema/config/{}", e.name));
            }
        }
        (v.base, v.cred) = (base, cred);
    });
    crate::smp::with_bkl(|| {
        if let Some(h) = crate::fs::lookup(&format!("/home/{GUEST_DIR}")) {
            empty(&h, 0);
        }
    });
}

/// Svuota una cartella dei programmi, con tutto quello che contiene.
fn empty(dir: &alloc::sync::Arc<crate::fs::Node>, depth: u32) {
    for (name, ..) in dir.names() {
        let Some(n) = dir.lookup(&name) else { continue };
        let is_dir = n.is_dir();
        if is_dir && depth < 32 {
            empty(&n, depth + 1);
        }
        let _ = dir.remove(&name, is_dir);
    }
}

/// Entra nel sistema come `u`: da qui cartelle, impostazioni e programmi sono i suoi.
pub fn enter(u: &User) {
    if u.uid == GUEST {
        wipe_guest();
    }
    CURRENT.store(u.uid, Ordering::Relaxed);
    crate::esterni::hide_copies();
    vfs::with(|v| {
        v.cred = cred();
        if u.uid != FIRST {
            v.base.clear();
            if let Err(e) = folders(v, &u.dir) {
                crate::serial_log(format_args!("[utenti] cartelle di {}: {e}", u.dir));
            }
        }
        v.base = if u.uid == FIRST { String::new() } else { format!("/Utenti/{}", u.dir) };
    });
    crate::settings::load();
    crate::guardia::load();
    let mut accounts = String::new();
    for x in list() {
        accounts.push_str(&format!("{}:x:{}:{}:{}:/home/{}:/bin/bash\n", x.dir, x.uid, x.uid, x.name, x.dir));
    }
    crate::smp::with_bkl(|| crate::fs::enter(u.uid, &format!("/home/{}", u.dir), &accounts));
}
