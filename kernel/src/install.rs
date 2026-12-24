//! Installazione sul disco e aggiornamenti A/B.
//!
//! Disco installato (MBR se il computer parte con il BIOS, GPT con UEFI):
//!   1. Avvio  FAT16, 32 MiB  (Limine, kernel-a, kernel-b, limine.conf, slots.txt)
//!   2. Sistema UFS           (journaling e permessi)
//!   3. Dati   exFAT          (condivisa con gli altri sistemi operativi)
//!   4. App    due copie dell'immagine delle applicazioni, una per slot
//!
//! Aggiornamento (aggiorna.rs): il kernel nuovo va nello slot non in uso, limine.conf punta
//! al nuovo slot e il vecchio resta nel menu come "versione precedente". Sistema e dati
//! non vengono toccati, quindi non serve reinstallare.
//!
//! Lo stesso si puo' fare partendo dal CD di una versione nuova: i file restano. Vale anche per
//! la 0.7, che dal proprio Aggiorna ora accetta solo aggiornamenti firmati.

use crate::block::{self, BlockDev, MbrPart, Partition};
use crate::exfat::{self, ExFat};
use crate::lingua::{err, t};
use crate::tf;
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
    /// Copia delle applicazioni nella prima meta' della quarta partizione.
    Apps { done: u64, total: u64 },
    /// Dal CD: sistema nuovo nello slot libero di un disco gia' installato.
    Upgrade,
    Done,
    Failed(String),
}

pub struct Installer {
    pub step: Step,
    disk: Option<Drive>,
    image: Option<crate::iso9660::Entry>,
    apps: Option<crate::iso9660::Entry>,
    /// Aggiornamento dal CD: in quale meta' vanno le applicazioni.
    half: Option<u64>,
}

pub static INSTALLER: Mutex<Installer> = Mutex::new(Installer { step: Step::Idle, disk: None, image: None, apps: None, half: None });

/// Slot da cui e' partito il kernel ("a", "b") o None se dal CD.
pub static BOOT_SLOT: Mutex<Option<char>> = Mutex::new(None);

/// Avviati da firmware UEFI?
pub static UEFI: Mutex<bool> = Mutex::new(false);

/// Il disco scelto nel pannello.
static TARGET: Mutex<Option<usize>> = Mutex::new(None);

/// I dischi su cui si puo' installare: non quello da cui siamo partiti. Prima quelli interni.
pub fn targets() -> alloc::vec::Vec<Drive> {
    let boot = vfs::boot_cd();
    let mut l: alloc::vec::Vec<Drive> = ide::DRIVES.lock().iter().filter(|d| d.kind == Kind::Ata && Some(d.id) != boot).cloned().collect();
    l.sort_by_key(|d| d.usb.is_some());
    l
}

pub fn choose(id: usize) {
    *TARGET.lock() = Some(id);
}

pub fn target_disk() -> Option<Drive> {
    let l = targets();
    let want = *TARGET.lock();
    // Senza una scelta: il disco che ha gia' il sistema, poi il primo.
    l.iter().find(|d| Some(d.id) == want).or_else(|| l.iter().find(|d| ours(d))).or(l.first()).cloned()
}

pub fn can_install() -> Result<Drive, String> {
    let d = target_disk().ok_or_else(|| {
        // Molti portatili tengono i dischi NVMe dietro il RAID di Intel (RST, VMD).
        if crate::pci::scan().iter().any(|d| d.vendor == 0x8086 && d.class == 1 && d.subclass == 4) {
            return String::from(t("nessun disco trovato: questo computer usa la modalità RAID di Intel (RST o VMD). Nelle impostazioni del BIOS scegli AHCI. Se c'è Windows, prima cerca come farlo senza bloccarne l'avvio", "no disk found: this computer uses Intel RAID mode (RST or VMD). Choose AHCI in the BIOS settings. If Windows is there, first look up how to do it without breaking its startup"));
        }
        String::from("nessun disco trovato")
    })?;
    if d.block > 512 && (!*UEFI.lock() || d.block > 4096) {
        // Il BIOS sa leggere solo settori da 512 byte.
        return Err(tf!("il disco {} usa blocchi da {} byte: per avviare il sistema da qui serve l'avvio UEFI, non BIOS", "disk {} uses {}-byte blocks: starting the system from it needs UEFI, not BIOS", d.model, d.block));
    }
    if d.sectors < 2048 * MIB {
        return Err(tf!("il disco e' troppo piccolo ({} MiB, ne servono almeno 2048)", "the disk is too small ({} MiB, at least 2048 are needed)", d.sectors / MIB));
    }
    let ok = vfs::with(|v| v.cd.as_ref().and_then(|c| c.find("/boot/disco.img")).is_some());
    if !ok {
        return Err(String::from("il CD o la chiavetta di installazione non c'e'"));
    }
    Ok(d)
}

fn cd_apps() -> Option<crate::iso9660::Entry> {
    vfs::with(|v| v.cd.as_ref().and_then(|c| c.find("/applicazioni.img")))
}

/// Il sistema gia' installato sul disco, se siamo partiti dal CD: disco e versione.
pub fn installed_version() -> Option<(Drive, String)> {
    if vfs::with(|v| v.installed) {
        return None;
    }
    let d = our_disk()?;
    let s = read_slots_of(&d)?;
    let v = String::from(s.version(s.active));
    Some((d, v))
}

/// Aggiorna dal CD il sistema installato: documenti, impostazioni e versione vecchia restano.
pub fn start_upgrade() {
    let mut ins = INSTALLER.lock();
    let r = (|| {
        let (d, _) = installed_version().ok_or("nessun Universal OS su questo disco")?;
        let s = read_slots_of(&d).ok_or("slots.txt mancante")?;
        let apps = cd_apps().ok_or("il CD o la chiavetta di installazione non c'e'")?;
        let p = block::read_table(&d).ok_or("tabella delle partizioni non valida")?[3];
        if (apps.size as u64).div_ceil(512) > p.count / 2 {
            return Err("sul disco manca il posto per lo strato dei programmi: serve reinstallare");
        }
        let used = if s.active == 'a' { s.app_a } else { s.app_b };
        Ok((d, apps, 1 - used.unwrap_or(0)))
    })();
    match r {
        Ok((d, apps, half)) => {
            ins.step = Step::Apps { done: 0, total: apps.size as u64 };
            (ins.disk, ins.apps, ins.half) = (Some(d), Some(apps), Some(half));
        }
        Err(e) => ins.step = Step::Failed(e.into()),
    }
}

/// L'ultimo passo dell'aggiornamento dal CD: kernel nello slot libero, poi il menu di avvio.
fn upgrade_kernel(disk: &Drive, half: u64) -> Result<(), &'static str> {
    let data = vfs::with(|v| v.read("/cd/boot/kernel"))?;
    let mut s = read_slots_of(disk).ok_or("slots.txt mancante")?;
    let slot = other(s.active);
    let fat = boot_of(disk).ok_or("partizione di avvio assente")?;
    let f = fat.find(if slot == 'a' { "/kernel-a" } else { "/kernel-b" }).ok_or("slot mancante")?;
    fat.overwrite(&f, &data)?;
    if !fat.read_file(&f)?.starts_with(&data) {
        return Err("il disco non ha scritto bene il sistema nuovo");
    }
    *s.version_mut(slot) = VERSION.into();
    *s.half_mut(slot) = Some(half);
    s.active = slot;
    write_config(&fat, &s)
}

pub fn start() {
    let mut ins = INSTALLER.lock();
    ins.half = None;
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
                let p1 = block::read_table(&disk).ok_or("tabella delle partizioni non valida")?[0];
                let sys_start = (p1.start + p1.count).div_ceil(MIB) * MIB;
                // Con UEFI la tabella e' GPT: va bene anche oltre 2 TB, e i Mac la preferiscono.
                let gpt = *UEFI.lock();
                let end = if gpt { disk.sectors - 34 * (disk.block as u64 / 512).max(1) } else { disk.sectors.min(0xFFFF_FFFF) - 34 };
                let avail = end - sys_start;
                // Applicazioni: posto per due versioni, con margine perche' crescano.
                let app = ins.apps.as_ref().map(|e| (e.size as u64 * 13 / 10).div_ceil(512).div_ceil(MIB) * MIB).map(|x| x.max(32 * MIB) * 2).unwrap_or(0);
                let app = if avail > app + 1536 * MIB { app } else { 0 };
                if app == 0 {
                    ins.apps = None;
                }
                let app_start = sys_start;
                let avail = avail - app;
                let sys_start = app_start + app;
                // I programmi dello Store stanno qui: a questa parte tocca meta' del disco.
                let sys_len = ((avail / 2).clamp(256 * MIB, 65536 * MIB) / MIB) * MIB;
                let data_start = sys_start + sys_len;
                let data_len = (end - data_start) / MIB * MIB;
                let part = |kind: u8, start: u64, count: u64| MbrPart { kind, start, count };
                let app = if app > 0 { part(0x7F, app_start, app) } else { part(0, 0, 0) };
                if disk.block > 512 {
                    block::enlarge_sectors(&disk, p1.start)?;
                }
                // 0x7F: partizione per sistemi sperimentali; 0x07: exFAT/NTFS.
                block::write_table(&disk, &[p1, part(0x7F, sys_start, sys_len), part(7, data_start, data_len), app], gpt)?;
                Ok(Step::FormatSystem)
            }
            Step::FormatSystem => {
                let p = block::read_table(&disk).ok_or("tabella delle partizioni non valida")?[1];
                let dev: Arc<dyn BlockDev> = Arc::new(Partition { drive: disk.clone(), start: p.start, count: p.count });
                Ufs::format(dev.clone(), ufs::ROOT_CRED)?;
                let mut fs = Ufs::open(dev)?;
                vfs::populate_system(&mut fs)?;
                // Lingua, tastiera e aspetto scelti durante la prova.
                fs.write("/config/impostazioni.txt", ufs::ROOT_CRED, crate::settings::text().as_bytes())?;
                fs.write("/config/utenti.txt", ufs::ROOT_CRED, crate::utenti::text().as_bytes())?;
                fs.chmod("/config/utenti.txt", 0o600, ufs::ROOT_CRED)?;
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
                let p = block::read_table(&disk).ok_or("tabella delle partizioni non valida")?[2];
                let dev: Arc<dyn BlockDev> = Arc::new(Partition { drive: disk.clone(), start: p.start, count: p.count });
                exfat::format(&*dev, "DATI", disk.block)?;
                let mut fs = ExFat::open(dev)?;
                vfs::populate_data(&mut fs)?;
                Ok(match &ins.apps {
                    Some(e) => Step::Apps { done: 0, total: e.size as u64 },
                    None => Step::Done,
                })
            }
            Step::Apps { done, total } => {
                let p = block::read_table(&disk).ok_or("tabella delle partizioni non valida")?[3];
                let start = p.start + ins.half.unwrap_or(0) * (p.count / 2);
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
                    return Ok(Step::Apps { done: HEAD.min(total), total });
                }
                if done < total {
                    let n = (2 << 20).min(total - done);
                    copy(done, n)?;
                    return Ok(Step::Apps { done: done + n, total });
                }
                copy(0, HEAD.min(total))?;
                if ins.half.is_some() {
                    return Ok(Step::Upgrade);
                }
                let mut s = read_slots_of(&disk).ok_or("slots.txt mancante")?;
                (s.app_a, s.app_b) = (Some(0), Some(0));
                write_config_of(&disk, &s)?;
                Ok(Step::Done)
            }
            Step::Upgrade => {
                upgrade_kernel(&disk, ins.half.ok_or("disco assente")?)?;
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
    let say = |it: &str, en: &str| String::from(t(it, en));
    match &INSTALLER.lock().step {
        Step::Idle => None,
        Step::Copying { done, total } => Some((say("Copio il sistema sul disco", "Copying the system to the disk"), (done * 10 / (*total).max(1)) as u32 + 1)),
        Step::Partitioning => Some((say("Creo le partizioni", "Creating the partitions"), 12)),
        Step::FormatSystem => Some((say("Preparo la partizione di sistema (UFS)", "Preparing the system partition (UFS)"), 14)),
        Step::FormatData => Some((say("Preparo la partizione dati (exFAT)", "Preparing the data partition (exFAT)"), 17)),
        Step::Apps { done, total } => Some((tf!("Copio lo strato per i programmi: {} MB su {}", "Copying the program layer: {} of {} MB", done >> 20, total >> 20), 20 + (done * 79 / (*total).max(1)) as u32)),
        Step::Upgrade => Some((say("Scrivo il sistema nuovo", "Writing the new system"), 99)),
        Step::Done => Some((say("Fatto: togli il CD o la chiavetta e riavvia", "Done: remove the CD or USB stick and restart"), 100)),
        Step::Failed(e) => Some((tf!("Installazione non riuscita: {}", "Installation failed: {}", err(e)), 0)),
    }
}

// ---------------- versioni installate ----------------

/// Le due versioni sul disco e, per ognuna, quale copia delle applicazioni usa.
#[derive(Clone)]
pub struct Slots {
    pub active: char,
    a: String,
    b: String,
    app_a: Option<u64>,
    app_b: Option<u64>,
}

impl Slots {
    pub fn version(&self, slot: char) -> &str {
        if slot == 'a' { &self.a } else { &self.b }
    }
    pub fn version_mut(&mut self, slot: char) -> &mut String {
        if slot == 'a' { &mut self.a } else { &mut self.b }
    }
    pub fn half_mut(&mut self, slot: char) -> &mut Option<u64> {
        if slot == 'a' { &mut self.app_a } else { &mut self.app_b }
    }
}

pub fn other(slot: char) -> char {
    if slot == 'a' { 'b' } else { 'a' }
}

/// Lo slot da cui e' partito il sistema.
pub fn booted(s: &Slots) -> char {
    BOOT_SLOT.lock().unwrap_or(s.active)
}

pub fn read_slots() -> Option<Slots> {
    parse_slots(&vfs::with(|v| v.read("/avvio/slots.txt")).ok()?)
}

fn boot_of(disk: &Drive) -> Option<crate::fat::Fat> {
    let p = block::read_table(disk)?[0];
    crate::fat::Fat::open(Arc::new(Partition { drive: disk.clone(), start: p.start, count: p.count }))
}

fn read_slots_of(disk: &Drive) -> Option<Slots> {
    let f = boot_of(disk)?;
    parse_slots(&f.read_file(&f.find("/slots.txt")?).ok()?)
}

fn parse_slots(raw: &[u8]) -> Option<Slots> {
    let text = core::str::from_utf8(raw).ok()?;
    let mut s = Slots { active: 'a', a: String::from("?"), b: String::from("?"), app_a: None, app_b: None };
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        match k {
            "attivo" => s.active = if v == "b" { 'b' } else { 'a' },
            "a" => s.a = v.into(),
            "b" => s.b = v.into(),
            "appa" => s.app_a = v.parse().ok().filter(|n| *n < 2),
            "appb" => s.app_b = v.parse().ok().filter(|n| *n < 2),
            _ => {}
        }
    }
    Some(s)
}

/// La copia delle applicazioni scelta per uno slot, se scritta nella configurazione.
pub fn apps_half(slot: char) -> Option<u64> {
    let s = read_slots()?;
    if slot == 'a' { s.app_a } else { s.app_b }
}

/// Una delle due meta' della partizione delle applicazioni.
pub fn half(i: u64) -> Option<Partition> {
    let drive = our_disk()?;
    let p = block::read_table(&drive)?[3];
    (p.count > 0).then(|| Partition { start: p.start + i * (p.count / 2), count: p.count / 2, drive })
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

pub fn write_boot_config(s: &Slots) -> Result<(), &'static str> {
    vfs::with(|v| write_config(v.boot.as_ref().ok_or("partizione di avvio assente")?, s))
}
fn write_config_of(disk: &Drive, s: &Slots) -> Result<(), &'static str> {
    write_config(&boot_of(disk).ok_or("partizione di avvio assente")?, s)
}

fn write_config(fat: &crate::fat::Fat, s: &Slots) -> Result<(), &'static str> {
    let default = if s.active == 'a' { 1 } else { 2 };
    let tag = |slot: char| if slot == s.active { "" } else { t(", versione precedente", ", previous version") };
    // I messaggi di avvio arrivano prima delle impostazioni.
    let lang = if crate::lingua::en() { " lingua=en" } else { "" };
    let res = match crate::settings::RESOLUTIONS[crate::settings::SETTINGS.lock().resolution] {
        "" => String::new(),
        r => format!("    resolution: {r}\n"),
    };
    let conf = format!(
        "timeout: 3\ndefault_entry: {default}\ninterface_branding: Universal OS by wolmuti - beta, solo per studio e test / for study and testing only\n\n/Universal OS {} beta (A{})\n    protocol: limine\n    path: boot():/kernel-a\n    cmdline: slot=a{lang}\n{res}\n/Universal OS {} beta (B{})\n    protocol: limine\n    path: boot():/kernel-b\n    cmdline: slot=b{lang}\n{res}",
        s.a,
        tag('a'),
        s.b,
        tag('b')
    );
    let mut slots = format!("attivo={}\na={}\nb={}\n", s.active, s.a, s.b);
    for (k, h) in [("appa", s.app_a), ("appb", s.app_b)] {
        if let Some(h) = h {
            slots += &format!("{k}={h}\n");
        }
    }
    let c = fat.find("/limine.conf").ok_or("limine.conf mancante")?;
    let f = fat.find("/slots.txt").ok_or("slots.txt mancante")?;
    fat.overwrite(&f, &pad(slots, f.size as usize))?;
    fat.overwrite(&c, &pad(conf, c.size as usize))
}

fn ours(d: &Drive) -> bool {
    d.kind == Kind::Ata && block::read_table(d).is_some_and(|p| p[1].kind == 0x7F)
}

pub fn our_disk() -> Option<Drive> {
    let disks = ide::DRIVES.lock().clone();
    let want = *TARGET.lock();
    disks.iter().find(|d| Some(d.id) == want && ours(d)).or_else(|| disks.iter().find(|d| ours(d))).cloned()
}

/// Scrive un kernel nuovo nello slot non in uso e lo rilegge. Restituisce lo slot.
pub fn write_kernel(data: &[u8]) -> Result<char, &'static str> {
    let slot = other(booted(&read_slots().ok_or("questo sistema non e' installato su disco")?));
    vfs::with(|v| {
        let fat = v.boot.as_ref().ok_or("partizione di avvio assente")?;
        let f = fat.find(if slot == 'a' { "/kernel-a" } else { "/kernel-b" }).ok_or("slot mancante")?;
        fat.overwrite(&f, data)?;
        if fat.read_file(&f)?.starts_with(data) { Ok(slot) } else { Err("il disco non ha scritto bene il sistema nuovo") }
    })
}

/// Al prossimo avvio parte l'altra versione.
pub fn rollback() -> Result<String, &'static str> {
    let mut s = read_slots().ok_or("questo sistema non e' installato su disco")?;
    s.active = other(s.active);
    write_boot_config(&s)?;
    Ok(tf!("Al prossimo avvio partirà la versione {}.", "The next start will use version {}.", s.version(s.active)))
}
