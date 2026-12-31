//! Gestore pacchetti: scarica e installa programmi nativi da un "deposito".
//! Un deposito e' una cartella (sul CD o su un server http/https) con un file
//! indice.txt, una riga per pacchetto: nome|versione|descrizione|file

use crate::{http, vfs};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const APP_DIR: &str = "/sistema/app";
const INSTALLED: &str = "/sistema/app/installati.txt";
const SOURCES: &str = "/sistema/config/sorgenti.txt";

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub description: String,
    pub file: String,
    pub source: String,
}

fn parse_index(text: &str, source: &str) -> Vec<Package> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let p: Vec<&str> = l.split('|').map(|s| s.trim()).collect();
            if p.len() < 4 || p[0].is_empty() {
                return None;
            }
            Some(Package { name: String::from(p[0]), version: String::from(p[1]), description: String::from(p[2]), file: String::from(p[3]), source: String::from(source) })
        })
        .collect()
}

pub fn sources() -> Vec<String> {
    let mut v = alloc::vec![String::from("cd")];
    if let Ok(d) = vfs::with(|f| f.read(SOURCES)) {
        for l in String::from_utf8_lossy(&d).lines() {
            let l = l.trim();
            if !l.is_empty() && !l.starts_with('#') && !v.iter().any(|s| s == l) {
                v.push(String::from(l));
            }
        }
    }
    v
}

fn as_root<T>(f: impl FnOnce(&mut vfs::Vfs) -> T) -> T {
    vfs::with(|v| {
        let saved = v.cred;
        v.cred = crate::ufs::ROOT_CRED;
        let r = f(v);
        v.cred = saved;
        r
    })
}

pub fn add_source(url: &str) -> Result<(), String> {
    http::Url::parse(url)?;
    let mut list: Vec<String> = sources().into_iter().filter(|s| s != "cd").collect();
    if list.iter().any(|s| s == url) {
        return Ok(());
    }
    list.push(String::from(url.trim_end_matches('/')));
    let text = list.join("\n") + "\n";
    as_root(|v| {
        let _ = v.mkdir("/sistema/config");
        v.write(SOURCES, text.as_bytes())
    })
    .map_err(String::from)
}

fn fetch(source: &str, file: &str, progress: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
    if source == "cd" {
        return vfs::with(|v| v.read(&format!("/cd/pacchetti/{file}")).or_else(|_| v.read(&format!("/sistema/pacchetti/{file}"))))
            .map_err(|e| crate::tf!("CD e copia locale: {e}", "CD and local copy: {e}"));
    }
    let url = format!("{}/{}", source.trim_end_matches('/'), file);
    let r = http::get(&url, progress)?;
    if r.status != 200 {
        return Err(crate::tf!("{url}: errore {} {}", "{url}: error {} {}", r.status, http::status_text(r.status)));
    }
    Ok(r.body)
}

/// Tutti i pacchetti disponibili, e gli errori dei depositi irraggiungibili.
pub fn available() -> (Vec<Package>, Vec<String>) {
    let mut all: Vec<Package> = Vec::new();
    let mut errors = Vec::new();
    for s in sources() {
        match fetch(&s, "indice.txt", &mut |_| {}) {
            Ok(d) => {
                for p in parse_index(&String::from_utf8_lossy(&d), &s) {
                    if !all.iter().any(|q| q.name == p.name) {
                        all.push(p);
                    }
                }
            }
            Err(e) => errors.push(format!("{s}: {e}")),
        }
    }
    (all, errors)
}

pub fn installed() -> Vec<Package> {
    match vfs::with(|v| v.read(INSTALLED)) {
        Ok(d) => parse_index(&String::from_utf8_lossy(&d), "installato"),
        Err(_) => Vec::new(),
    }
}

fn save_installed(list: &[Package]) -> Result<(), String> {
    let mut t = String::from("# Pacchetti installati: nome|versione|descrizione|file\n");
    for p in list {
        t.push_str(&format!("{}|{}|{}|{}\n", p.name, p.version, p.description, p.file));
    }
    as_root(|v| v.write(INSTALLED, t.as_bytes())).map_err(String::from)
}

pub fn install(name: &str, progress: &mut dyn FnMut(usize)) -> Result<Package, String> {
    let (all, errors) = available();
    let Some(p) = all.into_iter().find(|p| p.name == name) else {
        let mut msg = crate::tf!("pacchetto '{name}' non trovato", "package '{name}' not found");
        if !errors.is_empty() {
            msg.push_str(&crate::tf!(" (depositi non raggiungibili: {})", " (sources not reachable: {})", errors.join("; ")));
        }
        return Err(msg);
    };
    let data = fetch(&p.source, &p.file, progress)?;
    if data.len() < 4 || &data[..4] != b"\x7fELF" {
        return Err(String::from("il file scaricato non e' un programma valido"));
    }
    as_root(|v| {
        let _ = v.mkdir(APP_DIR);
        v.write(&format!("{APP_DIR}/{}", p.name), &data)
    })
    .map_err(String::from)?;
    let mut list = installed();
    list.retain(|q| q.name != p.name);
    list.push(p.clone());
    save_installed(&list)?;
    Ok(p)
}

pub fn remove(name: &str) -> Result<(), String> {
    let mut list = installed();
    if !list.iter().any(|p| p.name == name) {
        return Err(crate::tf!("'{name}' non è installato", "'{name}' is not installed"));
    }
    as_root(|v| v.remove(&format!("{APP_DIR}/{name}"))).map_err(String::from)?;
    list.retain(|p| p.name != name);
    save_installed(&list)
}

/// Immagine ELF di un programma installato.
pub fn load(name: &str) -> Option<Vec<u8>> {
    if name.is_empty() || name.contains('/') {
        return None;
    }
    vfs::with(|v| v.read(&format!("{APP_DIR}/{name}"))).ok()
}
