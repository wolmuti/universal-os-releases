//! File system virtuale: un unico albero di cartelle sopra dischi e formati diversi.
//!
//!   /cd       CD del sistema (ISO 9660, sola lettura)
//!   /avvio    partizione di avvio (FAT, sola lettura: la gestisce l'aggiornamento)
//!   /sistema  partizione di sistema (UFS: journaling e permessi)
//!   /rete     computer e cartelle condivise della rete locale (SMB)
//!   /esterni  chiavette, dischi USB e gli altri dischi del computer
//!   /condivise cartelle del computer ospite (VirtualBox)
//!   /dati     partizione dati condivisa (exFAT: leggibile da Windows, macOS, Linux, Android)

use crate::block::{BlockDev, Extents, RamDisk};
use crate::exfat::ExFat;
use crate::fat::Fat;
use crate::iso9660::Iso;
use crate::ufs::{self, Cred, Ufs};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use spin::Mutex;

#[derive(Clone)]
pub struct VEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub perm: Option<String>,
    pub owner: Option<u16>,
    pub modified: u32,
}

pub struct Vfs {
    pub cd: Option<Iso>,
    pub boot: Option<Fat>,
    pub system: Option<Ufs>,
    pub data: Option<ExFat>,
    pub installed: bool,
    pub cred: Cred,
    /// Cartella dell'utente dentro la partizione dati (vuota per il primo).
    pub base: String,
}

pub static VFS: Mutex<Vfs> = Mutex::new(Vfs { cd: None, boot: None, system: None, data: None, installed: false, cred: USER, base: String::new() });

/// Il disco su cui sta /cd.
static BOOT_CD: AtomicUsize = AtomicUsize::new(usize::MAX);
pub fn boot_cd() -> Option<usize> {
    Some(BOOT_CD.load(Ordering::Relaxed)).filter(|i| *i != usize::MAX)
}

pub const USER: Cred = Cred { uid: 1000, gid: 1000 };

pub fn user_name(uid: u16) -> String {
    match uid {
        0 => String::from("sistema"),
        1000 => String::from("utente"),
        n => format!("{n}"),
    }
}

/// Crea le cartelle di base della partizione di sistema con i loro permessi.
pub fn populate_system(fs: &mut Ufs) -> Result<(), &'static str> {
    let root = ufs::ROOT_CRED;
    for (p, perm) in [("/config", 0o755), ("/programmi", 0o755), ("/registro", 0o750), ("/utenti", 0o755)] {
        let _ = fs.mkdir(p, root, perm);
    }
    let _ = fs.mkdir("/utenti/utente", root, 0o700);
    fs.chown("/utenti/utente", USER.uid, USER.gid, root)?;
    fs.write("/config/sistema.txt", root, b"nome=Universal OS\nproprietario=sistema\n")?;
    fs.write("/utenti/utente/benvenuto.txt", USER, "Questa e' la tua cartella personale.\nSolo tu (e l'amministratore) puoi leggerla.\n".as_bytes())?;
    Ok(())
}

pub fn populate_data(fs: &mut ExFat) -> Result<(), &'static str> {
    for d in ["/Documenti", "/Immagini", "/Musica", "/Scaricati", "/Scrivania"] {
        let _ = fs.mkdir(d);
    }
    fs.write(
        "/Documenti/Leggimi.txt",
        "Questa partizione usa exFAT: puoi leggerla e scriverla anche da Windows, macOS, Linux e Android.\n".as_bytes(),
    )
}

/// Monta tutto cio' che trova. In modalita' "live" (dal CD) sistema e dati stanno in RAM.
pub fn mount_all(installed_slot: bool) -> Vec<String> {
    let mut log = Vec::new();
    let mut v = VFS.lock();
    if let Some((iso, id)) = crate::esterni::find_cd() {
        log.push(crate::tf!("CD '{}' montato su /cd", "CD '{}' mounted on /cd", iso.label));
        BOOT_CD.store(id, Ordering::Relaxed);
        v.cd = Some(iso);
    }
    if installed_slot {
        if let Some([boot, system, data, _]) = crate::install::our_disk().as_ref().and_then(crate::install::volumes) {
            v.boot = boot.and_then(Fat::open);
            if let Some(dev) = system {
                match Ufs::open(dev) {
                    Ok(fs) => {
                        if fs.replayed > 0 {
                            log.push(crate::tf!("Giornale: recuperati {} blocchi di una scrittura interrotta", "Journal: recovered {} blocks of an interrupted write", fs.replayed));
                        }
                        v.system = Some(fs);
                    }
                    Err(e) => log.push(crate::tf!("Partizione di sistema non montata: {e}", "System partition not mounted: {e}")),
                }
            }
            if let Some(dev) = data {
                match ExFat::open(dev) {
                    Ok(fs) => v.data = Some(fs),
                    Err(e) => log.push(crate::tf!("Partizione dati non montata: {e}", "Data partition not mounted: {e}")),
                }
            }
            v.installed = v.boot.is_some() && v.system.is_some();
        }
        // Senza questo avviso si scriverebbero documenti che poi spariscono.
        if v.system.is_none() || v.data.is_none() {
            crate::guardia::notice(
                crate::lingua::t("Manca un disco", "A disk is missing"),
                crate::lingua::t("Non riesco ad aprire i tuoi documenti: forse un disco è scollegato o la sua copia non era finita. Quello che salvi adesso si perde allo spegnimento. Spegni, controlla i dischi e riavvia.", "Your documents cannot be opened: a disk may be unplugged or its copy was not finished. What you save now is lost at shutdown. Shut down, check the disks and restart."),
            );
        }
    }
    if v.system.is_none() {
        let ram: Arc<dyn BlockDev> = RamDisk::new(16 * 1024 * 1024);
        if Ufs::format(ram.clone(), ufs::ROOT_CRED).is_ok() {
            if let Ok(mut fs) = Ufs::open(ram) {
                let _ = populate_system(&mut fs);
                v.system = Some(fs);
                log.push(String::from(crate::lingua::t("Sistema in RAM (16 MiB): le modifiche si perdono allo spegnimento", "System in RAM (16 MiB): changes are lost at shutdown")));
            }
        }
    }
    if v.data.is_none() {
        let ram: Arc<dyn BlockDev> = RamDisk::new(16 * 1024 * 1024);
        if crate::exfat::format(&*ram, "DATI", 512).is_ok() {
            if let Ok(mut fs) = ExFat::open(ram) {
                let _ = populate_data(&mut fs);
                v.data = Some(fs);
            }
        }
    }
    log
}

fn split_mount(path: &str) -> (&str, String) {
    let p = path.trim_start_matches('/');
    match p.find('/') {
        Some(i) => (&p[..i], format!("/{}", &p[i + 1..])),
        None => (p, String::from("/")),
    }
}

/// Il cestino sta nei dati, cosi' svuotarlo o recuperare un file si fa anche da un altro sistema.
pub const TRASH: &str = "/dati/Cestino";
/// Per ogni elemento del cestino, il posto da cui viene: nome, tabulazione, percorso.
pub const ORIGINS: &str = "/dati/Cestino/.origini.txt";

pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') { format!("{dir}{name}") } else { format!("{dir}/{name}") }
}

pub fn parent(path: &str) -> String {
    let p = path.trim_end_matches('/');
    match p.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(i) => String::from(&p[..i]),
    }
}

/// Ultimo cambiamento fatto dal desktop o dal Terminale: i programmi Linux rileggono subito gli elenchi.
pub static TOUCHED: AtomicU64 = AtomicU64::new(0);
pub fn touch() {
    TOUCHED.store(crate::time::mono_ns(), Ordering::Relaxed);
}

impl Vfs {
    /// Disco e percorso dentro il disco. Per gli utenti aggiunti /dati e' la loro cartella.
    fn split<'a>(&self, path: &'a str) -> (&'a str, String) {
        let (m, rest) = split_mount(path);
        if m == "dati" && !self.base.is_empty() { (m, format!("{}{}", self.base, rest.trim_end_matches('/'))) } else { (m, rest) }
    }

    pub fn list(&self, path: &str) -> Result<Vec<VEntry>, &'static str> {
        let (m, rest) = self.split(path);
        let mut out = Vec::new();
        match m {
            "" => {
                let mounts = [("cd", self.cd.is_some()), ("avvio", self.boot.is_some()), ("sistema", self.system.is_some()), ("dati", self.data.is_some()), ("rete", crate::net::configured()), ("esterni", crate::esterni::any()), ("condivise", crate::vbox::has_folders())];
                for (n, ok) in mounts {
                    if ok {
                        out.push(VEntry { name: String::from(n), is_dir: true, size: 0, perm: None, owner: None, modified: 0 });
                    }
                }
            }
            "cd" => {
                let iso = self.cd.as_ref().ok_or("nessun CD")?;
                let dir = iso.find(&rest).ok_or("cartella non trovata")?;
                for e in iso.list_dir(&dir)? {
                    out.push(VEntry { name: e.name, is_dir: e.is_dir, size: e.size as u64, perm: None, owner: None, modified: 0 });
                }
            }
            "avvio" => {
                let f = self.boot.as_ref().ok_or("partizione di avvio assente")?;
                let dir = f.find(&rest).ok_or("cartella non trovata")?;
                for e in f.list(dir.cluster)? {
                    out.push(VEntry { name: e.name, is_dir: e.is_dir, size: e.size as u64, perm: None, owner: None, modified: 0 });
                }
            }
            "sistema" => {
                let fs = self.system.as_ref().ok_or("sistema non montato")?;
                for (e, n) in fs.list(&rest, self.cred)? {
                    out.push(VEntry { name: e.name, is_dir: n.is_dir(), size: n.size, perm: Some(n.perm_string()), owner: Some(n.uid), modified: n.mtime });
                }
            }
            "dati" => {
                let fs = self.data.as_ref().ok_or("dati non montati")?;
                for e in fs.list(&rest)? {
                    // Le cartelle cifrate, viste da fuori, si possono solo rovinare.
                    if rest == "/" && e.name == crate::cassaforte::FOLDER {
                        continue;
                    }
                    out.push(VEntry { name: e.name, is_dir: e.is_dir, size: e.size, perm: None, owner: None, modified: e.modified });
                }
            }
            "rete" => out = crate::smb::list(&rest)?,
            "esterni" => out = crate::esterni::list(&rest)?,
            "condivise" => out = crate::vbox::list(&rest)?,
            _ => return Err("percorso inesistente"),
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(out)
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, &'static str> {
        let (m, rest) = self.split(path);
        match m {
            "cd" => {
                let iso = self.cd.as_ref().ok_or("nessun CD")?;
                let e = iso.find(&rest).ok_or("file non trovato")?;
                if e.is_dir {
                    return Err("e' una cartella");
                }
                iso.read_file(&e)
            }
            "avvio" => {
                let f = self.boot.as_ref().ok_or("partizione di avvio assente")?;
                let e = f.find(&rest).ok_or("file non trovato")?;
                f.read_file(&e)
            }
            "sistema" => self.system.as_ref().ok_or("sistema non montato")?.read(&rest, self.cred),
            "dati" => self.data.as_ref().ok_or("dati non montati")?.read(&rest),
            "rete" => crate::smb::read(&rest),
            "esterni" => crate::esterni::read(&rest),
            "condivise" => crate::vbox::read(&rest),
            _ => Err("percorso inesistente"),
        }
    }

    pub fn write(&mut self, path: &str, data: &[u8]) -> Result<(), &'static str> {
        touch();
        let (m, rest) = self.split(path);
        let cred = self.cred;
        match m {
            "sistema" => self.system.as_mut().ok_or("sistema non montato")?.write(&rest, cred, data),
            "dati" => self.data.as_mut().ok_or("dati non montati")?.write(&rest, data),
            "cd" | "avvio" => Err("sola lettura"),
            "rete" => crate::smb::write(&rest, data),
            "esterni" => crate::esterni::write(&rest, data),
            "condivise" => crate::vbox::write(&rest, data),
            _ => Err("percorso inesistente"),
        }
    }

    /// Un file o una cartella, con dimensione e data.
    pub fn entry(&self, path: &str) -> Result<VEntry, &'static str> {
        let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_lowercase();
        self.list(&parent(path))?.into_iter().find(|e| e.name.to_lowercase() == name).ok_or("file non trovato")
    }

    /// Crea un file lungo `len` byte e dice dove stanno i suoi settori, da riempire subito dopo.
    /// Niente per i dischi che scrivono solo file interi.
    #[allow(clippy::type_complexity)]
    pub fn reserve(&mut self, path: &str, len: u64) -> Result<Option<(Arc<dyn BlockDev>, Vec<(u64, u64)>)>, &'static str> {
        touch();
        let (m, rest) = self.split(path);
        match m {
            "dati" => {
                let fs = self.data.as_mut().ok_or("dati non montati")?;
                Ok(Some((fs.device(), fs.reserve(&rest, len)?)))
            }
            "esterni" => crate::esterni::reserve(&rest, len).map(Some),
            "cd" | "avvio" => Err("sola lettura"),
            _ => Ok(None),
        }
    }

    pub fn mkdir(&mut self, path: &str) -> Result<(), &'static str> {
        touch();
        let (m, rest) = self.split(path);
        let cred = self.cred;
        match m {
            "sistema" => self.system.as_mut().ok_or("sistema non montato")?.mkdir(&rest, cred, 0o755),
            "dati" => self.data.as_mut().ok_or("dati non montati")?.mkdir(&rest),
            "cd" | "avvio" => Err("sola lettura"),
            "rete" => crate::smb::mkdir(&rest),
            "esterni" => crate::esterni::mkdir(&rest),
            "condivise" => crate::vbox::mkdir(&rest),
            _ => Err("percorso inesistente"),
        }
    }

    pub fn remove(&mut self, path: &str) -> Result<(), &'static str> {
        touch();
        let (m, rest) = self.split(path);
        if rest == "/" || m == "dati" && rest == self.base {
            return Err("non si puo' eliminare un disco");
        }
        let cred = self.cred;
        match m {
            "sistema" => self.system.as_mut().ok_or("sistema non montato")?.remove(&rest, cred),
            "dati" => self.data.as_mut().ok_or("dati non montati")?.remove(&rest),
            "cd" | "avvio" => Err("sola lettura"),
            "rete" => crate::smb::remove(&rest),
            "esterni" => crate::esterni::remove(&rest),
            "condivise" => crate::vbox::remove(&rest),
            _ => Err("percorso inesistente"),
        }
    }

    pub fn rename(&mut self, path: &str, new_name: &str) -> Result<(), &'static str> {
        touch();
        let (m, rest) = self.split(path);
        let cred = self.cred;
        match m {
            "sistema" => self.system.as_mut().ok_or("sistema non montato")?.rename(&rest, new_name, cred),
            "dati" => self.data.as_mut().ok_or("dati non montati")?.rename(&rest, new_name),
            "rete" => crate::smb::rename(&rest, new_name),
            "esterni" => crate::esterni::rename(&rest, new_name),
            "condivise" => crate::vbox::rename(&rest, new_name),
            _ => Err("sola lettura"),
        }
    }

    /// Mette nel cestino un elemento di /dati (altrove lo elimina). Dice se ora sta nel cestino.
    pub fn trash(&mut self, path: &str) -> Result<bool, &'static str> {
        if !path.starts_with("/dati/") || path == TRASH || path.starts_with("/dati/Cestino/") {
            return self.remove(path).map(|_| false);
        }
        if !self.exists(TRASH) {
            self.mkdir(TRASH)?;
        }
        let name = path.rsplit('/').next().unwrap_or("");
        let (base, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (&name[..i], &name[i..]),
            _ => (name, ""),
        };
        let taken = self.list(TRASH)?;
        let new = (1..10_000).map(|n| if n == 1 { String::from(name) } else { format!("{base} ({n}){ext}") }).find(|n| !taken.iter().any(|e| e.name.to_lowercase() == n.to_lowercase()));
        let new = new.ok_or("il cestino e' pieno")?;
        let (from, to) = (self.split(path).1, self.split(&format!("{TRASH}/{new}")).1);
        self.data.as_mut().ok_or("dati non montati")?.move_to(&from, &to)?;
        // Da dove veniva, per poterlo rimettere al suo posto.
        let mut l = self.read(ORIGINS).unwrap_or_default();
        l.extend_from_slice(format!("{new}\t{path}\n").as_bytes());
        let _ = self.write(ORIGINS, &l);
        Ok(true)
    }

    /// Rimette al suo posto un elemento del cestino. Restituisce il percorso.
    pub fn untrash(&mut self, name: &str) -> Result<String, &'static str> {
        let raw = self.read(ORIGINS).unwrap_or_default();
        let list = String::from_utf8_lossy(&raw).into_owned();
        let old = list.lines().rev().filter_map(|l| l.split_once('\t')).find(|x| x.0 == name).map(|x| String::from(x.1));
        // Senza indicazioni (cestino di una versione precedente) torna nella cartella Dati.
        let old = old.unwrap_or_else(|| join("/dati", name));
        let mut dir = String::from("/dati");
        for p in parent(&old).split('/').skip(2).filter(|p| !p.is_empty()) {
            dir = join(&dir, p);
            if !self.exists(&dir) {
                self.mkdir(&dir)?;
            }
        }
        let file = old.rsplit('/').next().unwrap_or(name);
        let (base, ext) = match file.rfind('.') {
            Some(i) if i > 0 => (&file[..i], &file[i..]),
            _ => (file, ""),
        };
        let new = (1..10_000).map(|n| join(&dir, &if n == 1 { String::from(file) } else { format!("{base} ({n}){ext}") })).find(|p| !self.exists(p)).ok_or("troppi file con lo stesso nome")?;
        let (from, to) = (self.split(&join(TRASH, name)).1, self.split(&new).1);
        self.data.as_mut().ok_or("dati non montati")?.move_to(&from, &to)?;
        let left: String = list.lines().filter(|l| l.split_once('\t').is_none_or(|x| x.0 != name)).map(|l| format!("{l}\n")).collect();
        let _ = self.write(ORIGINS, left.as_bytes());
        Ok(new)
    }

    pub fn chmod(&mut self, path: &str, perm: u16) -> Result<(), &'static str> {
        let (m, rest) = self.split(path);
        let cred = self.cred;
        match m {
            "sistema" => self.system.as_mut().ok_or("sistema non montato")?.chmod(&rest, perm, cred),
            "dati" => Err("exFAT non ha permessi: sono disponibili solo in /sistema"),
            _ => Err("sola lettura"),
        }
    }

    /// Dove si trovano i dati di un file, per leggerlo a pezzi: (dimensione, dispositivo).
    pub fn open_extents(&self, path: &str) -> Result<(u64, Arc<dyn BlockDev>), &'static str> {
        let (m, rest) = self.split(path);
        match m {
            "cd" => {
                let iso = self.cd.as_ref().ok_or("nessun CD")?;
                let e = iso.find(&rest).ok_or("file non trovato")?;
                Ok((e.size as u64, iso.file(&e)))
            }
            "sistema" => {
                let fs = self.system.as_ref().ok_or("sistema non montato")?;
                let (n, x) = fs.extents(&rest, self.cred)?;
                Ok((n, Extents::new(fs.device(), &x)))
            }
            "dati" => {
                let fs = self.data.as_ref().ok_or("dati non montati")?;
                let (n, x) = fs.extents(&rest)?;
                Ok((n, Extents::new(fs.device(), &x)))
            }
            "rete" => crate::smb::open(&rest),
            "esterni" => crate::esterni::open(&rest),
            "condivise" => crate::vbox::open(&rest),
            _ => {
                let d = self.read(path)?;
                Ok((d.len() as u64, RamDisk::from(d)))
            }
        }
    }

    /// Data dell'ultima modifica (formato FAT).
    pub fn stat_time(&self, path: &str) -> Result<u32, &'static str> {
        let (m, rest) = self.split(path);
        match m {
            "sistema" => Ok(self.system.as_ref().ok_or("sistema non montato")?.stat(&rest, self.cred)?.mtime),
            "dati" => Ok(self.data.as_ref().ok_or("dati non montati")?.stat(&rest)?.modified),
            _ => Err("sola lettura"),
        }
    }

    pub fn exists(&self, path: &str) -> bool {
        let p = parent(path);
        let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        self.list(&p).map(|l| l.iter().any(|e| e.name == name)).unwrap_or(false)
    }
}

/// Esegue f con il VFS bloccato e gli interrupt spenti (le operazioni su disco sono brevi).
pub fn with<T>(f: impl FnOnce(&mut Vfs) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut VFS.lock()))
}
