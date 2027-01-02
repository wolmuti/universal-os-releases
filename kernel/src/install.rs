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

use crate::block::{self, BlockDev, MbrPart, Partition, Area};
use crate::exfat::{self, ExFat};
use crate::lingua::{err, t};
use crate::tf;
use crate::ide::{self, Drive, Kind};
use crate::raid;
use crate::ufs::{self, Ufs};
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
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
    /// Il modello di Wolmuti AI, se sulla ISO c'e' e sul disco ci sta.
    Model { done: u64, total: u64 },
    /// Una copia dell'intero computer torna sul disco.
    Restore { done: u64, total: u64 },
    /// Dal CD: sistema nuovo nello slot libero di un disco gia' installato.
    Upgrade,
    Done,
    Failed(String),
}

/// Dove si installa.
#[derive(Clone, PartialEq, Eq)]
pub enum Place {
    /// Tutto il disco, cancellando cio' che contiene.
    Whole,
    /// Accanto ad altri sistemi (solo UEFI, disco GPT): uno spazio libero, dopo aver tolto le partizioni in `remove`.
    Beside { remove: Vec<usize>, start: u64, count: u64 },
}

#[derive(Clone)]
pub struct Plan {
    /// Piu' di uno solo con il RAID.
    pub disks: Vec<Drive>,
    pub level: Option<u8>,
    pub place: Place,
    /// Settori per il sistema e i programmi; il resto va ai dati.
    pub system: Option<u64>,
    /// Nome e password del primo utente.
    pub user: Option<(String, String)>,
    /// Cifratura di tutto il disco: la password del disco.
    pub seal: Option<String>,
}

/// La partizione di avvio: 32 MiB, come la crea tools/mkdisk.py.
const BOOT: u64 = 32 * MIB;
const NO_PARTS: [MbrPart; 4] = [MbrPart { kind: 0, start: 0, count: 0 }; 4];

impl Plan {
    pub fn whole(d: Drive) -> Plan {
        Plan { disks: vec![d], level: None, place: Place::Whole, system: None, user: None, seal: None }
    }

    /// Le quattro partizioni, uguali su tutti i dischi.
    pub fn layout(&self) -> Result<[MbrPart; 4], String> {
        let small = |have: u64| tf!("lo spazio e' troppo piccolo ({} MiB, ne servono almeno 2048)", "not enough space ({} MiB, at least 2048 are needed)", have / MIB);
        // Con UEFI la tabella e' GPT: va bene anche oltre 2 TB, e i Mac la preferiscono.
        let gpt = *UEFI.lock();
        let (start, end) = match &self.place {
            Place::Beside { start, count, .. } => (*start, start + count),
            Place::Whole => (MIB, self.disks.iter().map(|d| if gpt { d.sectors - 34 * (d.block as u64 / 512).max(1) } else { d.sectors.min(0xFFFF_FFFF) - 34 }).min().ok_or("disco assente")?),
        };
        if end < start + 2000 * MIB {
            return Err(small(end.saturating_sub(start)));
        }
        // Con il RAID ogni disco tiene una parte, piu' un MiB per l'intestazione.
        let cols = raid::capacity(self.level.unwrap_or(1), self.disks.len(), 1);
        let head = if self.level.is_some() { MIB } else { 0 };
        let each = |total: u64| total.div_ceil(cols).div_ceil(MIB) * MIB + head;
        let app_start = start + BOOT;
        let avail = (end - app_start) / MIB * MIB;
        // Applicazioni: posto per due versioni, con margine perche' crescano.
        let app = cd_apps().map(|e| each((e.size as u64 * 13 / 10).div_ceil(512).div_ceil(MIB).max(32) * MIB * 2)).unwrap_or(0);
        let app = if avail * cols > app * cols + 1536 * MIB { app } else { 0 };
        let avail = avail - app;
        // I programmi dello Store stanno qui: a questa parte tocca meta' del disco.
        let half = (avail / 2).min(65536 * MIB / cols);
        let sys = self.system.map(each).unwrap_or(half).clamp(256 * MIB, avail - 256 * MIB) / MIB * MIB;
        let part = |kind: u8, start: u64, count: u64| MbrPart { kind: if count > 0 { kind } else { 0 }, start, count };
        // 0x7F: partizione per sistemi sperimentali; 0x07: exFAT/NTFS; 0xFD: RAID di Linux.
        Ok([
            part(if gpt { 0xEF } else { 0x0E }, start, BOOT),
            part(0x7F, app_start + app, sys),
            part(if self.level.is_some() { 0xFD } else { 7 }, app_start + app + sys, avail - sys),
            part(0x7F, app_start, app),
        ])
    }

    /// Spazio utile per il sistema e per i dati, in byte.
    pub fn sizes(&self) -> Result<(u64, u64), String> {
        let l = self.layout()?;
        let cols = raid::capacity(self.level.unwrap_or(1), self.disks.len(), 1);
        let head = if self.level.is_some() { MIB } else { 0 };
        Ok(((l[1].count - head) * cols * 512, (l[2].count - head) * cols * 512))
    }

    fn check(&self) -> Result<(), String> {
        for d in &self.disks {
            usable(d)?;
        }
        if self.disks.is_empty() || self.level.is_some() != (self.disks.len() > 1) || self.level.is_some_and(|l| !raid::fits(l, self.disks.len())) {
            return Err(String::from("numero di dischi non adatto a questo RAID"));
        }
        if let Some(p) = &self.seal {
            if self.level.is_some() {
                return Err(String::from("la cifratura di tutto il disco non si usa insieme al RAID"));
            }
            if crate::serratura::on() {
                return Err(String::from("da un sistema cifrato in uso non si prepara un altro disco cifrato: avvia dal CD"));
            }
            if p.chars().count() < crate::serratura::MIN {
                return Err(String::from("la password del disco deve avere almeno 8 caratteri"));
            }
        }
        if self.place != Place::Whole && (self.level.is_some() || !*UEFI.lock()) {
            return Err(String::from("accanto ad altri sistemi si installa solo con UEFI e senza RAID"));
        }
        self.layout().map(|_| ())
    }
}

pub struct Installer {
    pub step: Step,
    disk: Option<Drive>,
    plan: Option<Plan>,
    parts: [MbrPart; 4],
    image: Option<crate::iso9660::Entry>,
    apps: Option<crate::iso9660::Entry>,
    /// Aggiornamento dal CD: in quale meta' vanno le applicazioni.
    half: Option<u64>,
    model: Option<crate::ia::Fetch>,
    /// Disco cifrato: il codice di recupero, da mostrare alla fine.
    pub recovery: Option<String>,
}

pub static INSTALLER: Mutex<Installer> = Mutex::new(Installer { step: Step::Idle, disk: None, plan: None, parts: NO_PARTS, image: None, apps: None, half: None, model: None, recovery: None });

/// Slot da cui e' partito il kernel ("a", "b") o None se dal CD.
pub static BOOT_SLOT: Mutex<Option<char>> = Mutex::new(None);

/// Avviati da firmware UEFI?
pub static UEFI: Mutex<bool> = Mutex::new(false);

/// Il disco scelto nel pannello.
static TARGET: Mutex<Option<usize>> = Mutex::new(None);

/// I dischi su cui si puo' installare: non quello da cui siamo partiti. Prima quelli interni.
pub fn targets() -> Vec<Drive> {
    let boot = vfs::boot_cd();
    let mut l: Vec<Drive> = ide::DRIVES.lock().iter().filter(|d| d.kind == Kind::Ata && Some(d.id) != boot).cloned().collect();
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
    let d = target_disk().ok_or_else(no_disk)?;
    usable(&d)?;
    Ok(d)
}

fn no_disk() -> String {
        // Molti portatili tengono i dischi NVMe dietro il RAID di Intel (RST, VMD).
        if crate::pci::scan().iter().any(|d| d.vendor == 0x8086 && d.class == 1 && d.subclass == 4) {
            return String::from(t("nessun disco trovato: questo computer usa la modalità RAID di Intel (RST o VMD). Nelle impostazioni del BIOS scegli AHCI. Se c'è Windows, prima cerca come farlo senza bloccarne l'avvio", "no disk found: this computer uses Intel RAID mode (RST or VMD). Choose AHCI in the BIOS settings. If Windows is there, first look up how to do it without breaking its startup"));
        }
        String::from("nessun disco trovato")
}

/// Questo disco va bene?
pub fn usable(d: &Drive) -> Result<(), String> {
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
    Ok(())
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
        let (d, _) = installed_version().ok_or("nessun Wolmuti OS su questo disco")?;
        let s = read_slots_of(&d).ok_or("slots.txt mancante")?;
        let apps = cd_apps().ok_or("il CD o la chiavetta di installazione non c'e'")?;
        let p = apps_of(&d).ok_or("tabella delle partizioni non valida")?;
        if (apps.size as u64).div_ceil(512) > p.sectors() / 2 {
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

pub fn start(plan: Plan) {
    let ready = plan.check().and_then(|_| plan.layout());
    let mut ins = INSTALLER.lock();
    (ins.half, ins.model, ins.recovery) = (None, None, None);
    // Disco cifrato: la chiave si prepara adesso, le partizioni la riceveranno appena create.
    let ready = ready.and_then(|parts| {
        if let Some(p) = &plan.seal {
            ins.recovery = Some(crate::serratura::create(p).map_err(String::from)?);
        }
        Ok(parts)
    });
    match ready {
        Ok(parts) => {
            let img = vfs::with(|v| v.cd.as_ref().and_then(|c| c.find("/boot/disco.img")));
            let total = img.as_ref().map(|e| e.size as u64).unwrap_or(0);
            raid::forget();
            plan.disks.iter().for_each(|d| crate::esterni::leave(d.id));
            ins.disk = plan.disks.first().cloned();
            ins.image = img;
            ins.apps = cd_apps().filter(|_| parts[3].count > 0);
            // Accanto ad altri sistemi si salta la tabella delle partizioni dell'immagine.
            let done = if plan.place == Place::Whole { 0 } else { MIB * 512 };
            (ins.parts, ins.plan) = (parts, Some(plan));
            ins.step = Step::Copying { done, total };
        }
        Err(e) => ins.step = Step::Failed(e),
    }
}

/// Il ripristino e' pronto (`intera::restore`): lo si porta avanti da qui.
pub fn start_restore(d: &Drive) {
    let mut ins = INSTALLER.lock();
    raid::forget();
    (ins.disk, ins.half) = (Some(d.clone()), None);
    ins.step = Step::Restore { done: 0, total: 1 };
}

/// Dopo un errore si puo' ricominciare.
pub fn reset() {
    let mut ins = INSTALLER.lock();
    if matches!(ins.step, Step::Failed(_)) {
        ins.step = Step::Idle;
    }
}
pub fn working() -> bool {
    !matches!(INSTALLER.lock().step, Step::Idle)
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
                let plan = ins.plan.as_ref().ok_or("disco assente")?;
                for d in &plan.disks {
                    ide::write(d, done / 512 - MIB + if plan.place == Place::Whole { MIB } else { ins.parts[0].start }, &buf)?;
                }
                let done = done + n;
                Ok(if done >= total { Step::Partitioning } else { Step::Copying { done, total } })
            }
            Step::Partitioning => {
                let plan = ins.plan.as_ref().ok_or("disco assente")?;
                for d in &plan.disks {
                    if d.block > 512 {
                        block::enlarge_sectors(d, ins.parts[0].start)?;
                    }
                    match &plan.place {
                        Place::Whole => block::write_table(d, &ins.parts, *UEFI.lock())?,
                        Place::Beside { remove, .. } => {
                            let mut b = [0u8; 512];
                            ide::read(d, ins.parts[0].start, &mut b)?;
                            b[28..32].copy_from_slice(&((ins.parts[0].start / (d.block as u64 / 512).max(1)) as u32).to_le_bytes());
                            ide::write(d, ins.parts[0].start, &b)?;
                            block::edit_gpt(d, remove, &ins.parts)?;
                        }
                    }
                }
                if let Some(level) = plan.level {
                    for i in (1..4).filter(|i| ins.parts[*i].count > 0) {
                        let p = &ins.parts[i];
                        raid::create(level, block::NAMES[i], plan.disks.iter().map(|d| Partition { drive: d.clone(), start: p.start, count: p.count }).collect())?;
                    }
                }
                // Cifratura: l'intestazione all'inizio di sistema e dati; senza, via quella di un'installazione di prima.
                let raw = volumes_raw(&disk).ok_or(TABLE)?;
                for dev in raw[1..3].iter().flatten() {
                    if plan.seal.is_some() {
                        crate::serratura::stamp(&**dev)?;
                    } else {
                        crate::serratura::clear(&**dev)?;
                    }
                }
                Ok(Step::FormatSystem)
            }
            Step::FormatSystem => {
                let [_, dev, ..] = volumes(&disk).ok_or(TABLE)?;
                let dev = dev.ok_or(TABLE)?;
                Ufs::format(dev.clone(), ufs::ROOT_CRED)?;
                let mut fs = Ufs::open(dev)?;
                vfs::populate_system(&mut fs)?;
                // Lingua, tastiera e aspetto scelti durante la prova.
                fs.write("/config/impostazioni.txt", ufs::ROOT_CRED, crate::settings::text().as_bytes())?;
                let users = match ins.plan.as_ref().and_then(|p| p.user.as_ref()) {
                    Some((name, password)) => crate::utenti::text_with(name, password)?,
                    None => crate::utenti::text(),
                };
                fs.write("/config/utenti.txt", ufs::ROOT_CRED, users.as_bytes())?;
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
                let [_, _, dev, _] = volumes(&disk).ok_or(TABLE)?;
                let dev = dev.ok_or(TABLE)?;
                let block = ins.plan.as_ref().and_then(|p| p.disks.iter().map(|d| d.block).max()).unwrap_or(512);
                exfat::format(&*dev, "DATI", block)?;
                let mut fs = ExFat::open(dev)?;
                vfs::populate_data(&mut fs)?;
                Ok(match &ins.apps {
                    Some(e) => Step::Apps { done: 0, total: e.size as u64 },
                    None => after(&mut ins, &disk)?,
                })
            }
            Step::Apps { done, total } => {
                let dev = apps_of(&disk).ok_or(TABLE)?;
                let half = dev.sectors() / 2;
                let start = ins.half.unwrap_or(0) * half;
                if total.div_ceil(512) > half {
                    return Err("la partizione delle applicazioni e' troppo piccola");
                }
                let img = ins.apps.clone().ok_or("applicazioni assenti")?;
                // L'intestazione va scritta per ultima: una copia interrotta non e' valida.
                const HEAD: u64 = 64 * 1024;
                let copy = |at: u64, n: u64| -> Result<(), &'static str> {
                    let mut buf = vec![0u8; (n as usize).div_ceil(2048) * 2048];
                    vfs::with(|v| v.cd.as_ref().ok_or("CD assente")?.read_part(&img, at, &mut buf))?;
                    dev.write(start + at / 512, &buf)
                };
                if done == 0 {
                    dev.write(start, &[0u8; 4096])?;
                    return Ok(Step::Apps { done: HEAD.min(total), total });
                }
                if done < total {
                    let n = (2 << 20).min(total - done);
                    copy(done, n)?;
                    return Ok(Step::Apps { done: done + n, total });
                }
                copy(0, HEAD.min(total))?;
                if ins.half.is_none() {
                    let mut s = read_slots_of(&disk).ok_or("slots.txt mancante")?;
                    (s.app_a, s.app_b) = (Some(0), Some(0));
                    write_config_of(&disk, &s)?;
                }
                after(&mut ins, &disk)
            }
            Step::Model { total, .. } => {
                let f = ins.model.as_mut().ok_or("disco assente")?;
                match f.step() {
                    Ok(false) => Ok(Step::Model { done: f.done(), total }),
                    r => {
                        // Senza modello il sistema va lo stesso: non e' un motivo per fermare tutto.
                        if let Err(e) = r {
                            crate::serial_log(format_args!("[installa] Wolmuti AI: {e}"));
                        }
                        ins.model = None;
                        last(&ins)
                    }
                }
            }
            Step::Restore { .. } => Ok(match crate::intera::restore_step()? {
                (done, total) if done == total => Step::Done,
                (done, total) => Step::Restore { done, total },
            }),
            Step::Upgrade => {
                upgrade_kernel(&disk, ins.half.ok_or("disco assente")?)?;
                raid::stop();
                Ok(Step::Done)
            }
            s => Ok(s),
        }
    })()
    .map_err(|e: &str| String::from(e));
    ins.step = match result {
        Ok(s) => s,
        Err(e) => {
            if ins.recovery.take().is_some() {
                crate::serratura::forget();
            }
            Step::Failed(e)
        }
    };
    busy
}

const TABLE: &str = "tabella delle partizioni non valida";

/// Dopo le applicazioni: il modello di Wolmuti AI, se c'e' e se dopo resta posto.
fn after(ins: &mut Installer, disk: &Drive) -> Result<Step, &'static str> {
    let fs = volumes(disk).and_then(|v| v[1].clone()).and_then(|d| Ufs::open(d).ok());
    ins.model = fs.and_then(|fs| crate::ia::Fetch::from_cd(Some(fs)));
    match &ins.model {
        Some(f) => Ok(Step::Model { done: 0, total: f.total() }),
        None => last(ins),
    }
}

fn last(ins: &Installer) -> Result<Step, &'static str> {
    if ins.half.is_some() { Ok(Step::Upgrade) } else { finish(ins) }
}

/// Ultimo passo: con UEFI il firmware deve sapere da dove partire.
fn finish(ins: &Installer) -> Result<Step, &'static str> {
    raid::stop();
    // Il disco cifrato appena fatto non e' quello in uso: la sua chiave non serve piu' (il codice resta da mostrare).
    if ins.recovery.is_some() {
        crate::serratura::forget();
    }
    if *UEFI.lock() {
        let plan = ins.plan.as_ref().ok_or("disco assente")?;
        // L'ultimo inserito va per primo: il disco scelto per primo.
        plan.disks.iter().rev().for_each(|d| boot_entry(d, ins.parts[0].start));
    }
    Ok(Step::Done)
}

/// Aggiunge al firmware UEFI la voce per partire da questa partizione.
pub fn boot_entry(d: &Drive, start: u64) {
    if !*UEFI.lock() {
        return;
    }
    let unit = (d.block as u64 / 512).max(1);
    let l = block::read_gpt(d).unwrap_or_default();
    if let Some((i, g)) = l.iter().enumerate().find(|(_, g)| g.start == start) {
        // Molti firmware partono anche senza: un rifiuto non blocca l'installazione.
        if let Err(e) = crate::efi::add_boot_entry(i as u32 + 1, g.start / unit, g.count / unit, &g.id) {
            crate::serial_log(format_args!("[installa] voce di avvio: {e}"));
        }
    }
}

pub fn progress_text() -> Option<(String, u32)> {
    let say = String::from;
    match &INSTALLER.lock().step {
        Step::Idle => None,
        Step::Copying { done, total } => Some((say(t("Copio il sistema sul disco", "Copying the system to the disk")), (done * 10 / (*total).max(1)) as u32 + 1)),
        Step::Partitioning => Some((say(t("Creo le partizioni", "Creating the partitions")), 12)),
        Step::FormatSystem => Some((say(t("Preparo la partizione di sistema (UFS)", "Preparing the system partition (UFS)")), 14)),
        Step::FormatData => Some((say(t("Preparo la partizione dati (exFAT)", "Preparing the data partition (exFAT)")), 17)),
        Step::Apps { done, total } => Some((tf!("Copio lo strato per i programmi: {} MB su {}", "Copying the program layer: {} of {} MB", done >> 20, total >> 20), 20 + (done * 59 / (*total).max(1)) as u32)),
        Step::Model { done, total } => Some((tf!("Copio Wolmuti AI: {} MB su {}", "Copying Wolmuti AI: {} of {} MB", done >> 20, total >> 20), 79 + (done * 20 / (*total).max(1)) as u32)),
        Step::Restore { done, total } => Some((tf!("Riporto la copia sul disco: {} MB su {}", "Writing the copy to the disk: {} of {} MB", done, total), 1 + (done * 98 / (*total).max(1)) as u32)),
        Step::Upgrade => Some((say(t("Scrivo il sistema nuovo", "Writing the new system")), 99)),
        Step::Done => Some((say(t("Fatto: togli il CD o la chiavetta e riavvia", "Done: remove the CD or USB stick and restart")), 100)),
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
    let [boot, ..] = volumes(disk)?;
    crate::fat::Fat::open(boot?)
}

fn ata() -> Vec<Drive> {
    ide::DRIVES.lock().iter().filter(|d| d.kind == Kind::Ata).cloned().collect()
}

/// Avvio, sistema, dati e programmi dell'installazione su questo disco; con il RAID anche sugli altri.
pub fn volumes(d: &Drive) -> Option<[Option<Arc<dyn BlockDev>>; 4]> {
    volumes_how(d, true)
}

/// Le stesse, ma sistema e dati cosi' come stanno sul disco anche se cifrati: per chi scrive o legge l'intestazione.
pub fn volumes_raw(d: &Drive) -> Option<[Option<Arc<dyn BlockDev>>; 4]> {
    volumes_how(d, false)
}

/// Le partizioni cifrate del sistema in uso, senza velo.
pub fn sealed_parts() -> Vec<Arc<dyn BlockDev>> {
    let Some(raw) = our_disk().as_ref().and_then(volumes_raw) else { return Vec::new() };
    raw.into_iter().skip(1).take(2).flatten().filter(|d| crate::serratura::sealed(&**d)).collect()
}

fn volumes_how(d: &Drive, clear: bool) -> Option<[Option<Arc<dyn BlockDev>>; 4]> {
    let l = block::read_table(d)?;
    let part = |d: &Drive, p: &MbrPart| Partition { drive: d.clone(), start: p.start, count: p.count };
    let all = || ata().iter().filter_map(|d| Some((d.clone(), block::read_table(d)?))).flat_map(|(d, l)| (1..4).filter(|i| l[*i].count > 0).map(|i| part(&d, &l[i])).collect::<Vec<_>>()).collect::<Vec<_>>();
    let mut out: [Option<Arc<dyn BlockDev>>; 4] = [None, None, None, None];
    let mut group = false;
    for i in 1..4 {
        if l[i].count == 0 {
            continue;
        }
        let p = part(d, &l[i]);
        out[i] = match raid::of(&p, all) {
            None => Some(Arc::new(p)),
            Some(Ok(r)) => {
                group = true;
                Some(r)
            }
            Some(Err(e)) => {
                crate::serial_log(format_args!("[raid] {e}"));
                None
            }
        };
    }
    // Ogni disco del RAID ha la sua copia dell'avvio: si aggiornano tutte.
    let boots = if group { ata().iter().filter(|x| raid::uses(x.id)).filter_map(|x| Some(part(x, &block::read_table(x)?[0]))).filter(|p| p.count > 0).collect() } else { vec![part(d, &l[0])] };
    if l[0].count > 0 && !boots.is_empty() {
        out[0] = Some(Arc::new(raid::Mirror(boots)));
    }
    if !clear {
        return Some(out);
    }
    // Disco cifrato: sistema e dati si vedono in chiaro se la chiave e' aperta, altrimenti non ci sono.
    for i in 1..3 {
        if let Some(dev) = out[i].take() {
            out[i] = crate::serratura::wrap(dev, i);
        }
    }
    // Quelli del sistema in uso si possono copiare mentre si lavora.
    if BOOT_SLOT.lock().is_some() && (group || our_disk().is_some_and(|o| o.id == d.id)) {
        out = core::array::from_fn(|i| out[i].take().map(|dev| Arc::new(crate::istantanea::Watched { dev, volume: i }) as Arc<dyn BlockDev>));
    }
    Some(out)
}

fn apps_of(d: &Drive) -> Option<Arc<dyn BlockDev>> {
    let [_, _, _, apps] = volumes(d)?;
    apps
}

/// Le partizioni del sistema in uso, che non vanno mostrate tra i dischi esterni.
pub fn hidden(d: &Drive) -> Vec<u64> {
    if our_disk().is_some_and(|o| o.id == d.id) || raid::uses(d.id) { block::read_table(d).map(|l| l.iter().map(|p| p.start).collect()).unwrap_or_default() } else { Vec::new() }
}

/// Un disco vuoto prende il posto di quello che manca nel RAID. Cancella il suo contenuto.
pub fn repair(new: &Drive) -> Result<(), String> {
    usable_size(new)?;
    let from = our_disk().ok_or("disco assente")?;
    let l = block::read_table(&from).ok_or(TABLE)?;
    let end = l.iter().map(|p| p.start + p.count).max().unwrap_or(0);
    if new.block != from.block {
        return Err(String::from("il disco nuovo usa blocchi di misura diversa"));
    }
    if new.sectors < end + 34 * (new.block as u64 / 512).max(1) {
        return Err(String::from("il disco nuovo e' troppo piccolo"));
    }
    crate::esterni::leave(new.id);
    raid::clone_start(&from, new, l[0].start + l[0].count)?;
    block::write_table(new, &l, block::read_mbr(&from).is_some_and(|m| m[0].kind == 0xEE))?;
    raid::replace(|r| (1..4).find(|i| r.named(block::NAMES[*i])).map(|i| Partition { drive: new.clone(), start: l[i].start, count: l[i].count }))?;
    // Da ora anche l'avvio si scrive su tutti i dischi.
    let boot = volumes(&from).and_then(|[b, ..]| b).and_then(crate::fat::Fat::open);
    vfs::with(|v| v.boot = boot.or(v.boot.take()));
    Ok(())
}
fn usable_size(d: &Drive) -> Result<(), String> {
    if targets().iter().any(|t| t.id == d.id) && !raid::uses(d.id) { Ok(()) } else { Err(String::from("disco non adatto")) }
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
pub fn half(i: u64) -> Option<Area> {
    let dev = apps_of(&our_disk()?)?;
    let count = dev.sectors() / 2;
    Some(Area { start: i * count, count, dev })
}

fn pad(mut text: String, size: usize) -> Vec<u8> {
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
    let lang = format!(" lingua={}", crate::lingua::short());
    let res = match crate::settings::RESOLUTIONS[crate::settings::SETTINGS.lock().resolution] {
        // Su ARM64 lo schermo predefinito di alcune macchine virtuali (800x600) viene rifiutato dal caricatore.
        #[cfg(target_arch = "aarch64")]
        "" => String::from("    resolution: 1024x768\n"),
        #[cfg(target_arch = "x86_64")]
        "" => String::new(),
        r => format!("    resolution: {r}\n"),
    };
    let mut conf = format!(
        "timeout: 3\ndefault_entry: {default}\ninterface_branding: Wolmuti OS - beta, solo per studio e test / for study and testing only\n\n/Wolmuti OS {} beta (A{})\n    protocol: limine\n    path: boot():/kernel-a\n    cmdline: slot=a{lang}\n{res}\n/Wolmuti OS {} beta (B{})\n    protocol: limine\n    path: boot():/kernel-b\n    cmdline: slot=b{lang}\n{res}",
        s.a,
        tag('a'),
        s.b,
        tag('b')
    );
    for (name, id, file) in others() {
        conf += &format!("\n/{name}\n    protocol: efi\n    path: guid({id}):{file}\n");
    }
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

/// Gli altri sistemi avviabili con UEFI, da mettere nel menu: nome, partizione, file.
fn others() -> Vec<(&'static str, String, &'static str)> {
    const KNOWN: [(&str, &str); 9] = [
        ("Windows", "/EFI/Microsoft/Boot/bootmgfw.efi"),
        ("Ubuntu", "/EFI/ubuntu/shimx64.efi"),
        ("Debian", "/EFI/debian/shimx64.efi"),
        ("Fedora", "/EFI/fedora/shimx64.efi"),
        ("openSUSE", "/EFI/opensuse/shim.efi"),
        ("Linux Mint", "/EFI/linuxmint/shimx64.efi"),
        ("Arch Linux", "/EFI/arch/grubx64.efi"),
        ("Linux", "/EFI/systemd/systemd-bootx64.efi"),
        ("macOS", "/System/Library/CoreServices/boot.efi"),
    ];
    let mut out: Vec<(&str, String, &str)> = Vec::new();
    if !*UEFI.lock() {
        return out;
    }
    for d in ata().iter().filter(|d| d.usb.is_none()) {
        for g in block::read_gpt(d).unwrap_or_default() {
            if g.count == 0 || block::describe(&g.guid).1 != "Boot (EFI)" || g.name == block::NAMES[0] {
                continue;
            }
            let Some(f) = crate::fat::Fat::open(Arc::new(Partition { drive: d.clone(), start: g.start, count: g.count })) else { continue };
            for (name, file) in KNOWN {
                if out.len() < 4 && f.find(file).is_some() {
                    let i = &g.id;
                    let hex = |r: &[u8]| r.iter().map(|b| format!("{b:02x}")).collect::<String>();
                    let id = format!("{}-{}-{}-{}-{}", hex(&[i[3], i[2], i[1], i[0]]), hex(&[i[5], i[4]]), hex(&[i[7], i[6]]), hex(&i[8..10]), hex(&i[10..]));
                    out.push((name, id, file));
                }
            }
        }
    }
    out
}

fn ours(d: &Drive) -> bool {
    d.kind == Kind::Ata && block::read_table(d).is_some_and(|p| p[1].kind == 0x7F)
}

pub fn our_disk() -> Option<Drive> {
    let disks = ide::DRIVES.lock().clone();
    let want = *TARGET.lock();
    // Con il RAID vale un disco ancora nel gruppo.
    disks.iter().find(|d| Some(d.id) == want && ours(d)).or_else(|| disks.iter().find(|d| ours(d) && raid::uses(d.id))).or_else(|| disks.iter().find(|d| ours(d))).cloned()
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
