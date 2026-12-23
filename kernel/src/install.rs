//! Installazione sul disco e aggiornamenti A/B.
//!
//! Disco installato (MBR):
//!   1. Avvio  FAT16, 32 MiB  (Limine, kernel-a, kernel-b, limine.conf, slots.txt)
//!   2. Sistema UFS           (journaling e permessi)
//!   3. Dati   exFAT          (condivisa con gli altri sistemi operativi)
//!   4. App    due copie dell'immagine delle applicazioni, una per slot
//!
//! Aggiornamento: il nuovo kernel dal CD va nello slot non in uso, limine.conf punta
//! al nuovo slot e il vecchio resta nel menu come "versione precedente". Sistema e dati
//! non vengono toccati, quindi non serve reinstallare.

use crate::block::{self, BlockDev, Partition};
use crate::exfat::{self, ExFat};
use crate::ide::{self, Drive, Kind};
use crate::ufs::{self, Ufs};
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use spin::Mutex;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const MIB: u64 = 2048; // settori in un MiB

#[derive(Clone, PartialEq, Eq)]
pub enum Step {
    Idle,
    Copying { done: u64, total: u64 },
    Partitioning,
    FormatSystem,
    FormatData,
    /// Copia delle applicazioni nella meta' `half` della quarta partizione.
    Apps { done: u64, total: u64, half: u64, update: bool },
    Done,
    Failed(String),
}

pub struct Installer {
    pub step: Step,
    disk: Option<Drive>,
    image: Option<crate::iso9660::Entry>,
    apps: Option<crate::iso9660::Entry>,
    /// Aggiornamento: lo slot diventa quello attivo solo alla fine.
    slots: Option<Slots>,
}

pub static INSTALLER: Mutex<Installer> = Mutex::new(Installer { step: Step::Idle, disk: None, image: None, apps: None, slots: None });

/// Slot da cui e' partito il kernel ("a", "b") o None se dal CD.
pub static BOOT_SLOT: Mutex<Option<char>> = Mutex::new(None);

pub fn target_disk() -> Option<Drive> {
    ide::first(Kind::Ata)
}

pub fn can_install() -> Result<Drive, String> {
    let d = target_disk().ok_or_else(|| String::from("nessun disco trovato"))?;
    if d.sectors < 2048 * MIB {
        return Err(format!("il disco e' troppo piccolo ({} MiB, ne servono almeno 2048)", d.sectors / MIB));
    }
    let ok = vfs::with(|v| v.cd.as_ref().and_then(|c| c.find("/boot/disco.img")).is_some());
    if !ok {
        return Err(String::from("il CD di installazione non e' inserito"));
    }
    Ok(d)
}

fn cd_apps() -> Option<crate::iso9660::Entry> {
    vfs::with(|v| v.cd.as_ref().and_then(|c| c.find("/applicazioni.img")))
}

pub fn start() {
    let mut ins = INSTALLER.lock();
    match can_install() {
        Ok(d) => {
            let img = vfs::with(|v| v.cd.as_ref().and_then(|c| c.find("/boot/disco.img")));
            let total = img.as_ref().map(|e| e.size as u64).unwrap_or(0);
            ins.disk = Some(d);
            ins.image = img;
            ins.apps = cd_apps();
            ins.step = Step::Copying { done: 0, total };
        }
        Err(e) => ins.step = Step::Failed(e),
    }
}

/// Un passo di lavoro: chiamato dal ciclo principale, cosi' l'interfaccia resta reattiva.
pub fn tick() -> bool {
    let mut ins = INSTALLER.lock();
    let step = ins.step.clone();
    let busy = !matches!(step, Step::Idle | Step::Done | Step::Failed(_));
    if !busy {
        return false;
    }
    let result: Result<Step, String> = (|| {
        let disk = ins.disk.clone().ok_or("disco assente")?;
        match step.clone() {
            Step::Copying { done, total } => {
                let chunk: u64 = 512 * 1024; // 512 KiB per passo
                let n = chunk.min(total - done);
                let mut buf = vec![0u8; (n as usize).div_ceil(2048) * 2048];
                let img = ins.image.clone().ok_or("immagine assente")?;
                vfs::with(|v| v.cd.as_ref().ok_or("CD assente")?.read_part(&img, done, &mut buf))?;
                buf.resize((n as usize).div_ceil(512) * 512, 0);
                ide::write(&disk, done / 512, &buf)?;
                let done = done + n;
                Ok(if done >= total { Step::Partitioning } else { Step::Copying { done, total } })
            }
            Step::Partitioning => {
                let mut mbr = [0u8; 512];
                ide::read(&disk, 0, &mut mbr)?;
                let p1 = block::read_mbr(&disk).ok_or("tabella delle partizioni non valida")?[0];
                let sys_start = (p1.start + p1.count).div_ceil(MIB) * MIB;
                let avail = disk.sectors.min(0xFFFF_FFFF) - sys_start;
                // Applicazioni: posto per due versioni, con margine perche' crescano.
                let app = ins.apps.as_ref().map(|e| (e.size as u64 * 13 / 10).div_ceil(512).div_ceil(MIB) * MIB * 2).unwrap_or(0);
                let app = if avail > app + 1536 * MIB { app } else { 0 };
                if app == 0 {
                    ins.apps = None;
                }
                let app_start = sys_start;
                let avail = avail - app;
                let sys_start = app_start + app;
                let sys_len = ((avail / 3).clamp(256 * MIB, 16384 * MIB) / MIB) * MIB;
                let data_start = sys_start + sys_len;
                let data_len = (disk.sectors.min(0xFFFF_FFFF) - data_start) / MIB * MIB;
                let mut put = |i: usize, kind: u8, start: u64, len: u64| {
                    let e = 446 + i * 16;
                    mbr[e..e + 16].fill(0);
                    mbr[e + 1..e + 4].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
                    mbr[e + 4] = kind;
                    mbr[e + 5..e + 8].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
                    mbr[e + 8..e + 12].copy_from_slice(&(start as u32).to_le_bytes());
                    mbr[e + 12..e + 16].copy_from_slice(&(len as u32).to_le_bytes());
                };
                put(1, 0x7F, sys_start, sys_len); // 0x7F: partizione per sistemi sperimentali
                put(2, 0x07, data_start, data_len); // 0x07: exFAT/NTFS
                put(3, if app > 0 { 0x7F } else { 0 }, if app > 0 { app_start } else { 0 }, app);
                ide::write(&disk, 0, &mbr)?;
                Ok(Step::FormatSystem)
            }
            Step::FormatSystem => {
                let p = block::read_mbr(&disk).ok_or("MBR illeggibile")?[1];
                let dev: Arc<dyn BlockDev> = Arc::new(Partition { drive: disk.clone(), start: p.start, count: p.count });
                Ufs::format(dev.clone(), ufs::ROOT_CRED)?;
                let mut fs = Ufs::open(dev)?;
                vfs::populate_system(&mut fs)?;
                // Copia il deposito di pacchetti del CD, cosi' resta disponibile senza CD.
                if let Ok(index) = vfs::with(|v| v.read("/cd/pacchetti/indice.txt")) {
                    let _ = fs.mkdir("/pacchetti", ufs::ROOT_CRED, 0o755);
                    let _ = fs.write("/pacchetti/indice.txt", ufs::ROOT_CRED, &index);
                    for line in String::from_utf8_lossy(&index).lines().filter(|l| !l.starts_with('#')) {
                        if let Some(file) = line.split('|').nth(3).map(|f| f.trim()) {
                            if let Ok(d) = vfs::with(|v| v.read(&format!("/cd/pacchetti/{file}"))) {
                                let _ = fs.write(&format!("/pacchetti/{file}"), ufs::ROOT_CRED, &d);
                            }
                        }
                    }
                }
                Ok(Step::FormatData)
            }
            Step::FormatData => {
                let p = block::read_mbr(&disk).ok_or("MBR illeggibile")?[2];
                let dev: Arc<dyn BlockDev> = Arc::new(Partition { drive: disk.clone(), start: p.start, count: p.count });
                exfat::format(&*dev, "DATI")?;
                let mut fs = ExFat::open(dev)?;
                vfs::populate_data(&mut fs)?;
                Ok(match &ins.apps {
                    Some(e) => Step::Apps { done: 0, total: e.size as u64, half: 0, update: false },
                    None => Step::Done,
                })
            }
            Step::Apps { done, total, half, update } => {
                let p = block::read_mbr(&disk).ok_or("MBR illeggibile")?[3];
                let start = p.start + half * (p.count / 2);
                if total.div_ceil(512) > p.count / 2 {
                    return Err("la partizione delle applicazioni e' troppo piccola");
                }
                let img = ins.apps.clone().ok_or("applicazioni assenti")?;
                // L'intestazione va scritta per ultima: una copia interrotta non e' valida.
                const HEAD: u64 = 64 * 1024;
                let copy = |at: u64, n: u64| -> Result<(), &'static str> {
                    let mut buf = vec![0u8; (n as usize).div_ceil(2048) * 2048];
                    vfs::with(|v| v.cd.as_ref().ok_or("CD assente")?.read_part(&img, at, &mut buf))?;
                    ide::write(&disk, start + at / 512, &buf)
                };
                if done == 0 {
                    ide::write(&disk, start, &[0u8; 4096])?;
                    return Ok(Step::Apps { done: HEAD.min(total), total, half, update });
                }
                if done < total {
                    let n = (2 << 20).min(total - done);
                    copy(done, n)?;
                    return Ok(Step::Apps { done: done + n, total, half, update });
                }
                copy(0, HEAD.min(total))?;
                if let Some(s) = ins.slots.take() {
                    write_boot_config(&s)?;
                }
                Ok(Step::Done)
            }
            s => Ok(s),
        }
    })()
    .map_err(|e: &str| String::from(e));
    ins.step = match result {
        Ok(s) => s,
        Err(e) => Step::Failed(e),
    };
    busy
}

pub fn progress_text() -> Option<(String, u32)> {
    match &INSTALLER.lock().step {
        Step::Idle => None,
        Step::Copying { done, total } => Some((String::from("Copio il sistema sul disco"), (done * 10 / (*total).max(1)) as u32 + 1)),
        Step::Partitioning => Some((String::from("Creo le partizioni"), 12)),
        Step::FormatSystem => Some((String::from("Preparo la partizione di sistema (UFS)"), 14)),
        Step::FormatData => Some((String::from("Preparo la partizione dati (exFAT)"), 17)),
        Step::Apps { done, total, .. } => Some((format!("Copio le applicazioni: {} MB su {}", done >> 20, total >> 20), 20 + (done * 79 / (*total).max(1)) as u32)),
        Step::Done => Some((String::from("Fatto: togli il CD e riavvia"), 100)),
        Step::Failed(e) => Some((format!("Installazione non riuscita: {e}"), 0)),
    }
}

// ---------------- aggiornamenti A/B ----------------

pub struct Slots {
    pub active: char,
    pub a: String,
    pub b: String,
}

pub fn read_slots() -> Option<Slots> {
    let raw = vfs::with(|v| v.read("/avvio/slots.txt")).ok()?;
    let text = core::str::from_utf8(&raw).ok()?;
    let mut s = Slots { active: 'a', a: String::from("?"), b: String::from("?") };
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("attivo=") {
            s.active = v.chars().next().unwrap_or('a');
        } else if let Some(v) = line.strip_prefix("a=") {
            s.a = String::from(v);
        } else if let Some(v) = line.strip_prefix("b=") {
            s.b = String::from(v);
        }
    }
    Some(s)
}

fn pad(mut text: String, size: usize) -> alloc::vec::Vec<u8> {
    // Riempie con una riga di commento fino alla dimensione fissa del file.
    if text.len() + 2 <= size {
        text.push('#');
        while text.len() < size - 1 {
            text.push(' ');
        }
        text.push('\n');
    }
    text.into_bytes()
}

fn write_boot_config(s: &Slots) -> Result<(), &'static str> {
    let default = if s.active == 'a' { 1 } else { 2 };
    let tag = |slot: char| if slot == s.active { "" } else { ", precedente" };
    let conf = format!(
        "timeout: 3\ndefault_entry: {default}\ninterface_branding: OS Universale\n\n/OS Universale {} (slot A{})\n    protocol: limine\n    path: boot():/kernel-a\n    cmdline: slot=a\n\n/OS Universale {} (slot B{})\n    protocol: limine\n    path: boot():/kernel-b\n    cmdline: slot=b\n",
        s.a,
        tag('a'),
        s.b,
        tag('b')
    );
    let slots = format!("attivo={}\na={}\nb={}\n", s.active, s.a, s.b);
    vfs::with(|v| -> Result<(), &'static str> {
        let fat = v.boot.as_ref().ok_or("partizione di avvio assente")?;
        let c = fat.find("/limine.conf").ok_or("limine.conf mancante")?;
        fat.overwrite(&c, &pad(conf, c.size as usize))?;
        let t = fat.find("/slots.txt").ok_or("slots.txt mancante")?;
        fat.overwrite(&t, &pad(slots, t.size as usize))
    })
}

/// Versione disponibile sul CD, se diversa da quella in uso.
pub fn cd_version() -> Option<String> {
    let raw = vfs::with(|v| v.read("/cd/boot/versione.txt")).ok()?;
    Some(String::from(core::str::from_utf8(&raw).ok()?.trim()))
}

fn our_disk() -> Option<Drive> {
    let disks = ide::DRIVES.lock().clone();
    disks.into_iter().find(|d| d.kind == Kind::Ata && block::read_mbr(d).map(|p| p[1].kind == 0x7F).unwrap_or(false))
}

pub fn update_from_cd() -> Result<String, &'static str> {
    let slots = read_slots().ok_or("questo sistema non e' installato su disco")?;
    let new_version = cd_version().ok_or("nessun CD di OS Universale inserito")?;
    let kernel = vfs::with(|v| v.read("/cd/boot/kernel"))?;
    let target = if slots.active == 'a' { 'b' } else { 'a' };
    vfs::with(|v| -> Result<(), &'static str> {
        let fat = v.boot.as_ref().ok_or("partizione di avvio assente")?;
        let f = fat.find(if target == 'a' { "/kernel-a" } else { "/kernel-b" }).ok_or("slot mancante")?;
        fat.overwrite(&f, &kernel)
    })?;
    let mut s = slots;
    if target == 'a' {
        s.a = new_version.clone();
    } else {
        s.b = new_version.clone();
    }
    s.active = target;
    // Anche le applicazioni hanno due copie: si scrive quella che non e' in uso.
    if let (Some(e), Some(disk)) = (cd_apps(), our_disk()) {
        let p = block::read_mbr(&disk).ok_or("MBR illeggibile")?[3];
        let half = |i: u64| block::Partition { drive: disk.clone(), start: p.start + i * (p.count / 2), count: p.count / 2 };
        if p.count > 0 {
            let v = [0, 1].map(|i| crate::image::version(&half(i)));
            if !v.iter().any(|v| v.as_deref() == Some(new_version.as_str())) {
                let used = v.iter().position(|v| v.as_deref() == Some(VERSION)).or_else(|| v.iter().position(|v| v.is_some())).unwrap_or(1);
                let mut ins = INSTALLER.lock();
                ins.step = Step::Apps { done: 0, total: e.size as u64, half: 1 - used as u64, update: true };
                (ins.disk, ins.apps, ins.slots) = (Some(disk), Some(e), Some(s));
                return Ok(String::from("Copio le applicazioni nuove: ci vuole qualche minuto"));
            }
        }
    }
    write_boot_config(&s)?;
    Ok(format!("Versione {new_version} scritta nello slot {}: riavvia per usarla", target.to_ascii_uppercase()))
}

pub fn rollback() -> Result<String, &'static str> {
    let mut s = read_slots().ok_or("questo sistema non e' installato su disco")?;
    s.active = if s.active == 'a' { 'b' } else { 'a' };
    write_boot_config(&s)?;
    let v = if s.active == 'a' { &s.a } else { &s.b };
    Ok(format!("Al prossimo avvio partira' la versione {v} (slot {})", s.active.to_ascii_uppercase()))
}
