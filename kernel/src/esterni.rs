//! /esterni: chiavette, dischi USB e gli altri dischi del computer. Si scrive su FAT, exFAT e
//! NTFS (se Windows lo ha chiuso bene); ext4 (Linux) e le ISO copiate su chiavetta si leggono soltanto.

use crate::block::{BlockDev, CdFile, Extents, Partition};
use crate::exfat::ExFat;
use crate::ext4::Ext4;
use crate::fat::Fat;
use crate::ide::{self, Drive, Kind};
use crate::iso9660::Iso;
use crate::lingua::t;
use crate::ntfs::Ntfs;
use crate::vfs::VEntry;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Mutex;

type R<T> = Result<T, &'static str>;
const RO: &str = "questo disco si puo' solo leggere";
const GONE: &str = "il disco non e' piu' collegato";

enum Fs {
    Fat(Fat),
    ExFat(ExFat),
    Ntfs(Arc<Ntfs>),
    Ext(Arc<Ext4>),
    Iso(Iso),
    /// I documenti dentro una copia dell'intero computer: si leggono soltanto.
    Copy(ExFat),
}

/// Il disco finto a cui appartengono le copie aperte.
const COPY: usize = usize::MAX;

struct Item {
    /// Nome della cartella dentro /esterni.
    name: String,
    drive: usize,
    fs: Fs,
}

/// Cio' che serve a mostrare un disco esterno.
#[derive(Clone)]
pub struct Info {
    pub name: String,
    pub kind: &'static str,
    pub writable: bool,
    /// Perche' non si scrive, se c'e' una ragione da dire.
    pub why: Option<&'static str>,
    pub usb: bool,
    pub total: u64,
}

static ALL: Mutex<Vec<Item>> = Mutex::new(Vec::new());
/// Dischi gia' guardati, e quelli tolti a mano: restano nascosti finche' non si staccano.
static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static DIRTY: AtomicBool = AtomicBool::new(true);
/// Cambia a ogni disco che arriva o se ne va: Esplora si ridisegna.
pub static TURN: AtomicU64 = AtomicU64::new(0);

/// Un disco e' arrivato o e' stato staccato.
pub fn changed() {
    DIRTY.store(true, Ordering::Release);
}

/// Dal ciclo principale: apre i dischi nuovi e toglie quelli staccati. Restituisce i nomi nuovi.
pub fn tick() -> Option<Vec<String>> {
    calm(None, false);
    if !DIRTY.swap(false, Ordering::AcqRel) {
        return None;
    }
    let drives = ide::DRIVES.lock().clone();
    let mut fresh = Vec::new();
    let here = |id: usize| drives.iter().any(|d| d.id == id);
    ALL.lock().retain(|i| i.drive == COPY || here(i.drive));
    SEEN.lock().retain(|i| here(*i));
    let installed = crate::vfs::with(|v| v.installed);
    let boot = crate::vfs::boot_cd();
    for d in drives.iter().filter(|d| Some(d.id) != boot) {
        if SEEN.lock().contains(&d.id) {
            continue;
        }
        SEEN.lock().push(d.id);
        for (label, fs) in volumes(d, &if installed { crate::install::hidden(d) } else { Vec::new() }) {
            let mut all = ALL.lock();
            let clean: String = label.chars().map(|c| if c == '/' || c.is_control() { '_' } else { c }).collect();
            let base = match clean.trim() {
                "" => format!("{} {}", if d.usb.is_some() { t("Chiavetta", "USB drive") } else { t("Disco", "Disk") }, size_text(&fs)),
                s => s.into(),
            };
            let name = (1..100).map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") }).find(|n| !all.iter().any(|i| i.name.to_lowercase() == n.to_lowercase()));
            let Some(name) = name else { continue };
            if d.usb.is_some() {
                fresh.push(name.clone());
            }
            crate::serial_log(format_args!("[esterni] /esterni/{name} ({})", kind(&fs)));
            all.push(Item { name, drive: d.id, fs });
        }
    }
    TURN.fetch_add(1, Ordering::Relaxed);
    crate::vfs::touch();
    Some(fresh)
}

/// Lascia in ordine i volumi NTFS su cui si e' scritto: quelli di un disco o tutti. Senza `now`,
/// solo se sono fermi da un po'. Non aspetta: se il disco e' occupato ci si torna dopo.
pub fn calm(id: Option<usize>, now: bool) {
    let Some(all) = (if now { Some(ALL.lock()) } else { ALL.try_lock() }) else { return };
    for i in all.iter().filter(|i| id.is_none_or(|d| d == i.drive)) {
        if let Fs::Ntfs(f) = &i.fs {
            f.rest(now);
        }
    }
}

/// Mostra una copia di sicurezza accanto ai dischi.
pub fn show_copy(name: &str, dev: Arc<dyn BlockDev>) -> R<()> {
    let fs = ExFat::open(dev)?;
    let mut all = ALL.lock();
    all.retain(|i| i.name != name);
    all.push(Item { name: name.into(), drive: COPY, fs: Fs::Copy(fs) });
    drop(all);
    TURN.fetch_add(1, Ordering::Relaxed);
    crate::vfs::touch();
    Ok(())
}

/// Chi entra dopo non deve trovare aperti i documenti di tutti.
pub fn hide_copies() {
    ALL.lock().retain(|i| i.drive != COPY);
    TURN.fetch_add(1, Ordering::Relaxed);
}

/// Il disco sta per essere cancellato: i suoi file non si vedono piu'.
pub fn leave(id: usize) {
    calm(Some(id), true);
    ALL.lock().retain(|i| i.drive != id);
    TURN.fetch_add(1, Ordering::Relaxed);
}

/// Il disco e' cambiato (formattato, partizioni nuove): si riapre da capo.
pub fn again(id: usize) {
    leave(id);
    SEEN.lock().retain(|i| *i != id);
    changed();
}

/// Le cartelle aperte da questo disco.
pub fn names_on(id: usize) -> Vec<String> {
    ALL.lock().iter().filter(|i| i.drive == id).map(|i| i.name.clone()).collect()
}

/// Nome e tipo del volume che sta su una partizione, e se ci si puo' scrivere.
pub fn look(dev: Arc<dyn BlockDev>) -> Option<(String, &'static str, bool)> {
    probe(dev).map(|(l, fs)| (l, kind(&fs), writable(&fs)))
}

/// Cambia il nome di un volume FAT, exFAT o NTFS.
pub fn set_label(dev: Arc<dyn BlockDev>, name: &str) -> R<()> {
    match probe(dev).ok_or("volume non riconosciuto")?.1 {
        Fs::Fat(mut f) => f.set_label(name),
        Fs::ExFat(mut f) => f.set_label(name),
        Fs::Ntfs(f) => f.set_label(name),
        _ => Err(RO),
    }
}

fn size_text(fs: &Fs) -> String {
    let n = total(fs);
    if n >= 1 << 30 { format!("{} GB", (n + (1 << 29)) >> 30) } else { format!("{} MB", n >> 20) }
}
fn total(fs: &Fs) -> u64 {
    match fs {
        Fs::Fat(f) => f.total_bytes(),
        Fs::ExFat(f) | Fs::Copy(f) => f.total_bytes(),
        Fs::Ntfs(f) => f.total_bytes(),
        Fs::Ext(f) => f.total_bytes(),
        Fs::Iso(_) => 0,
    }
}
fn kind(fs: &Fs) -> &'static str {
    match fs {
        Fs::Fat(_) => "FAT",
        Fs::ExFat(_) => "exFAT",
        Fs::Copy(_) => t("copia", "copy"),
        Fs::Ntfs(_) => "NTFS",
        Fs::Ext(_) => "ext4",
        Fs::Iso(_) => "ISO",
    }
}

fn writable(fs: &Fs) -> bool {
    match fs {
        Fs::Fat(_) | Fs::ExFat(_) => true,
        Fs::Ntfs(f) => f.read_only().is_none(),
        _ => false,
    }
}

fn probe(dev: Arc<dyn BlockDev>) -> Option<(String, Fs)> {
    if let Some(f) = Ntfs::open(dev.clone()) {
        return Some((f.label.clone(), Fs::Ntfs(Arc::new(f))));
    }
    if let Ok(f) = ExFat::open(dev.clone()) {
        return Some((f.label.clone(), Fs::ExFat(f)));
    }
    if let Some(f) = Fat::open(dev.clone()) {
        return Some((f.label.clone(), Fs::Fat(f)));
    }
    Ext4::open(dev).map(|f| (f.label.clone(), Fs::Ext(Arc::new(f))))
}

fn volumes(d: &Drive, hide: &[u64]) -> Vec<(String, Fs)> {
    if d.kind == Kind::Atapi {
        return Iso::open(d.clone()).map(|i| (i.label.clone(), Fs::Iso(i))).into_iter().collect();
    }
    let part = |start: u64, count: u64| -> Arc<dyn BlockDev> { Arc::new(Partition { drive: d.clone(), start, count }) };
    let whole = part(0, d.sectors);
    if let Some(i) = Iso::open_on(whole.clone()) {
        return alloc::vec![(i.label.clone(), Fs::Iso(i))];
    }
    // Molte chiavette non hanno partizioni.
    if let Some(v) = probe(whole) {
        return alloc::vec![v];
    }
    parts(d).into_iter().filter(|(s, _)| !hide.contains(s)).filter_map(|(s, n)| probe(part(s, n))).collect()
}

/// Le partizioni di un disco (GPT o MBR, anche dentro la partizione estesa).
pub fn parts(d: &Drive) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let Some(mbr) = crate::block::read_mbr(d) else { return out };
    let fits = |s: u64, n: u64| n > 0 && s > 0 && s < d.sectors && n <= d.sectors - s;
    if mbr.iter().any(|p| p.kind == 0xEE) {
        if let Some(l) = crate::block::read_gpt(d) {
            return l.iter().filter(|g| g.guid != crate::block::OURS && fits(g.start, g.count)).map(|g| (g.start, g.count)).collect();
        }
    }
    for p in mbr {
        if matches!(p.kind, 5 | 0xF | 0x85) {
            // Catena di partizioni logiche.
            let mut at = p.start;
            for _ in 0..32 {
                let mut s = [0u8; 512];
                if at >= d.sectors || ide::read(d, at, &mut s).is_err() || s[510..] != [0x55, 0xAA] {
                    break;
                }
                let e = |o: usize| u32::from_le_bytes(s[o..o + 4].try_into().unwrap()) as u64;
                if fits(at + e(454), e(458)) {
                    out.push((at + e(454), e(458)));
                }
                if e(470) == 0 {
                    break;
                }
                at = p.start + e(470);
            }
        } else if p.kind != 0 && p.kind != 0x7F && fits(p.start, p.count) {
            out.push((p.start, p.count));
        }
    }
    out
}

pub fn infos() -> Vec<Info> {
    let usb: Vec<usize> = ide::DRIVES.lock().iter().filter(|d| d.usb.is_some()).map(|d| d.id).collect();
    ALL.lock().iter().map(|i| Info { name: i.name.clone(), kind: kind(&i.fs), writable: writable(&i.fs), why: if let Fs::Ntfs(f) = &i.fs { f.read_only() } else { None }, usb: usb.contains(&i.drive), total: total(&i.fs) }).collect()
}
pub fn any() -> bool {
    !ALL.lock().is_empty()
}

/// Rimozione sicura: tutto e' gia' scritto, il disco sparisce dall'elenco e si ferma.
pub fn eject(name: &str) -> R<()> {
    let id = ALL.lock().iter().find(|i| i.name == name).map(|i| i.drive).ok_or(GONE)?;
    calm(Some(id), true);
    ALL.lock().retain(|i| i.drive != id || id == COPY && i.name != name);
    if let Some(d) = ide::drive(id) {
        ide::stop(&d);
    }
    TURN.fetch_add(1, Ordering::Relaxed);
    crate::vfs::touch();
    Ok(())
}

fn with<T>(path: &str, f: impl FnOnce(&mut Fs, &str) -> R<T>) -> R<T> {
    let p = path.trim_start_matches('/');
    let (name, rest) = p.split_once('/').map_or((p, "/"), |(n, _)| (n, &p[n.len()..]));
    let mut all = ALL.lock();
    let i = all.iter_mut().find(|i| i.name == name).ok_or(GONE)?;
    f(&mut i.fs, rest)
}

pub fn list(path: &str) -> R<Vec<VEntry>> {
    let folder = |name: String, is_dir, size, modified| VEntry { name, is_dir, size, perm: None, owner: None, modified };
    if path.trim_matches('/').is_empty() {
        return Ok(ALL.lock().iter().map(|i| folder(i.name.clone(), true, 0, 0)).collect());
    }
    with(path, |fs, p| match fs {
        Fs::Fat(f) => {
            let d = f.find(p).filter(|d| d.is_dir).ok_or("cartella non trovata")?;
            Ok(f.list(d.cluster)?.into_iter().map(|e| folder(e.name, e.is_dir, e.size as u64, e.modified)).collect())
        }
        Fs::ExFat(f) | Fs::Copy(f) => Ok(f.list(p)?.into_iter().map(|e| folder(e.name, e.is_dir, e.size, e.modified)).collect()),
        Fs::Ntfs(f) => f.list(p),
        Fs::Ext(f) => f.list(p),
        Fs::Iso(f) => {
            let d = f.find(p).filter(|d| d.is_dir).ok_or("cartella non trovata")?;
            Ok(f.list_dir(&d)?.into_iter().map(|e| folder(e.name, e.is_dir, e.size as u64, 0)).collect())
        }
    })
}

pub fn read(path: &str) -> R<Vec<u8>> {
    with(path, |fs, p| match fs {
        Fs::Fat(f) => f.read_file(&f.find(p).filter(|e| !e.is_dir).ok_or("file non trovato")?),
        Fs::ExFat(f) | Fs::Copy(f) => f.read(p),
        Fs::Ntfs(f) => f.read(p),
        Fs::Ext(f) => f.read(p),
        Fs::Iso(f) => f.read_file(&f.find(p).filter(|e| !e.is_dir).ok_or("file non trovato")?),
    })
}

pub fn open(path: &str) -> R<(u64, Arc<dyn BlockDev>)> {
    with(path, |fs, p| match fs {
        Fs::Fat(f) => {
            let e = f.find(p).filter(|e| !e.is_dir).ok_or("file non trovato")?;
            Ok((e.size as u64, Extents::new(f.device(), &f.extents(&e)) as Arc<dyn BlockDev>))
        }
        Fs::ExFat(f) | Fs::Copy(f) => {
            let (n, x) = f.extents(p)?;
            Ok((n, Extents::new(f.device(), &x) as Arc<dyn BlockDev>))
        }
        Fs::Ntfs(f) => f.open_file(p),
        Fs::Ext(f) => f.open_file(p),
        Fs::Iso(f) => {
            let e = f.find(p).filter(|e| !e.is_dir).ok_or("file non trovato")?;
            Ok((e.size as u64, f.file(&e)))
        }
    })
}

pub fn write(path: &str, d: &[u8]) -> R<()> {
    with(path, |fs, p| match fs {
        Fs::Fat(f) => f.write(p, d),
        Fs::ExFat(f) => f.write(p, d),
        Fs::Ntfs(f) => f.write(p, d),
        _ => Err(RO),
    })
}
pub fn reserve(path: &str, len: u64) -> R<(Arc<dyn BlockDev>, Vec<(u64, u64)>)> {
    with(path, |fs, p| match fs {
        Fs::Fat(f) => Ok((f.device(), f.reserve(p, len)?)),
        Fs::ExFat(f) => Ok((f.device(), f.reserve(p, len)?)),
        Fs::Ntfs(f) => Ok((f.device(), f.reserve(p, len)?)),
        _ => Err(RO),
    })
}
pub fn mkdir(path: &str) -> R<()> {
    with(path, |fs, p| match fs {
        Fs::Fat(f) => f.mkdir(p),
        Fs::ExFat(f) => f.mkdir(p),
        Fs::Ntfs(f) => f.mkdir(p),
        _ => Err(RO),
    })
}
pub fn remove(path: &str) -> R<()> {
    with(path, |fs, p| match fs {
        _ if p == "/" => Err("non si puo' eliminare un disco"),
        Fs::Fat(f) => f.remove(p),
        Fs::ExFat(f) => f.remove(p),
        Fs::Ntfs(f) => f.remove(p),
        _ => Err(RO),
    })
}
pub fn rename(path: &str, new: &str) -> R<()> {
    with(path, |fs, p| match fs {
        Fs::Fat(f) => f.rename(p, new),
        Fs::ExFat(f) => f.rename(p, new),
        Fs::Ntfs(f) => f.rename(p, new),
        _ => Err(RO),
    })
}

/// Il CD di installazione, anche se e' stato copiato su una chiavetta.
pub fn find_cd() -> Option<(Iso, usize)> {
    let drives = ide::DRIVES.lock().clone();
    let ours = |i: &Iso| i.find("/boot/disco.img").is_some();
    for d in drives.iter().filter(|d| d.kind == Kind::Atapi) {
        if let Some(i) = Iso::open_on(Arc::new(CdFile { drive: d.clone(), lba: 0, size: 1 << 40 })).filter(ours) {
            return Some((i, d.id));
        }
    }
    for d in drives.iter().filter(|d| d.kind == Kind::Ata) {
        if let Some(i) = Iso::open_on(Arc::new(Partition { drive: d.clone(), start: 0, count: d.sectors })).filter(ours) {
            return Some((i, d.id));
        }
    }
    drives.into_iter().filter(|d| d.kind == Kind::Atapi).find_map(|d| Some((d.id, Iso::open(d)?))).map(|(id, i)| (i, id))
}
