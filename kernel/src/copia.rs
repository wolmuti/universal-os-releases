//! Copia e spostamento di file e cartelle tra tutti i dischi, a piccoli passi: il desktop resta
//! reattivo e la memoria usata non dipende dalla grandezza dei file.

use crate::block::BlockDev;
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

type R<T> = Result<T, &'static str>;
const STEP: usize = 1 << 20;

enum Work {
    Copy { from: String, to: String },
    Remove(String),
}

/// Dove finisce il file in corso.
enum Out {
    /// Posto gia' riservato sul disco.
    Disk { dev: Arc<dyn BlockDev>, runs: Vec<(u64, u64)> },
    /// Dischi che scrivono solo file interi.
    Memory(Vec<u8>),
}

struct Open {
    dev: Arc<dyn BlockDev>,
    size: u64,
    at: u64,
    to: String,
    out: Out,
}

struct Job {
    todo: Vec<Work>,
    open: Option<Open>,
    files: usize,
    bytes: u64,
    moving: bool,
    /// Copia di sicurezza: i file gia' uguali si saltano.
    update: bool,
    skipped: usize,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

pub fn busy() -> bool {
    JOB.lock().is_some()
}

/// Comincia a copiare (o spostare) `from` nella cartella `dir`.
pub fn start(from: &[String], dir: &str, moving: bool) -> R<()> {
    let mut j = JOB.lock();
    if j.is_some() {
        return Err("c'e' gia' una copia in corso");
    }
    let mut todo = Vec::new();
    let mut last = Vec::new();
    for f in from {
        if format!("{dir}/").starts_with(&format!("{f}/")) {
            return Err("una cartella non puo' finire dentro se stessa");
        }
        let name = f.rsplit('/').next().unwrap_or("");
        if moving && vfs::parent(f) == dir {
            continue;
        }
        let to = vfs::with(|v| free_name(v, dir, name))?;
        todo.push(Work::Copy { from: f.clone(), to });
        if moving {
            last.push(Work::Remove(f.clone()));
        }
    }
    // L'elenco si consuma dal fondo: gli originali si tolgono solo quando e' tutto copiato.
    last.extend(todo.into_iter().rev());
    if !last.is_empty() {
        *j = Some(Job { todo: last, open: None, files: 0, bytes: 0, moving, update: false, skipped: 0 });
    }
    Ok(())
}

/// Aggiorna `to` con il contenuto di `from`: si copiano solo i file nuovi o cambiati.
pub fn sync(list: Vec<(String, String)>) -> R<()> {
    let mut j = JOB.lock();
    if j.is_some() {
        return Err("c'e' gia' una copia in corso");
    }
    let todo = list.into_iter().rev().map(|(from, to)| Work::Copy { from, to }).collect();
    *j = Some(Job { todo, open: None, files: 0, bytes: 0, moving: false, update: true, skipped: 0 });
    Ok(())
}

pub fn cancel() {
    if let Some(j) = JOB.lock().take() {
        if let Some(o) = j.open {
            let _ = vfs::with(|v| v.remove(&o.to));
        }
    }
}

fn free_name(v: &vfs::Vfs, dir: &str, name: &str) -> R<String> {
    let taken: Vec<String> = v.list(dir)?.into_iter().map(|e| e.name.to_lowercase()).collect();
    let (base, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (1..10_000).map(|n| if n == 1 { String::from(name) } else { format!("{base} ({n}){ext}") }).find(|n| !taken.contains(&n.to_lowercase())).map(|n| vfs::join(dir, &n)).ok_or("troppi file con lo stesso nome")
}

/// A che punto siamo, per chi mostra l'avanzamento.
pub fn progress() -> Option<String> {
    let g = JOB.lock();
    let j = g.as_ref()?;
    let now = j.open.as_ref().map(|o| format!("{} {}%", o.to.rsplit('/').next().unwrap_or(""), o.at * 100 / o.size.max(1))).unwrap_or_default();
    Some(if j.moving {
        crate::tf!("Sposto: {} file, {}. {}", "Moving: {} files, {}. {}", j.files, crate::gui::human(j.bytes), now)
    } else {
        crate::tf!("Copio: {} file, {}. {}", "Copying: {} files, {}. {}", j.files, crate::gui::human(j.bytes), now)
    })
}

/// Dal ciclo principale. L'esito, quando il lavoro e' finito.
pub fn tick() -> Option<Result<String, &'static str>> {
    let mut g = JOB.lock();
    let j = g.as_mut()?;
    let end = crate::interrupts::uptime_ms() + 25;
    loop {
        if let Err(e) = j.step() {
            if let Some(o) = j.open.take() {
                let _ = vfs::with(|v| v.remove(&o.to));
            }
            *g = None;
            return Some(Err(e));
        }
        if j.open.is_none() && j.todo.is_empty() {
            let (n, b, s) = (j.files, crate::gui::human(j.bytes), j.skipped);
            let m = if j.update {
                crate::tf!("Copia di sicurezza fatta: {} file nuovi o cambiati ({}), {} già aggiornati.", "Backup done: {} new or changed files ({}), {} already up to date.", n, b, s)
            } else if j.moving {
                crate::tf!("Spostati {} file ({}).", "Moved {} files ({}).", n, b)
            } else {
                crate::tf!("Copiati {} file ({}).", "Copied {} files ({}).", n, b)
            };
            *g = None;
            return Some(Ok(m));
        }
        if crate::interrupts::uptime_ms() >= end {
            return None;
        }
    }
}

impl Job {
    fn step(&mut self) -> R<()> {
        if let Some(o) = &mut self.open {
            if o.at < o.size {
                let n = STEP.min((o.size - o.at) as usize);
                let mut b = vec![0u8; n.next_multiple_of(512)];
                o.dev.read(o.at / 512, &mut b)?;
                match &mut o.out {
                    Out::Disk { dev, runs } => put(&**dev, runs, o.at / 512, &b)?,
                    Out::Memory(v) => v.extend_from_slice(&b[..n]),
                }
                o.at += n as u64;
                self.bytes += n as u64;
                return Ok(());
            }
            let o = self.open.take().unwrap();
            if let Out::Memory(v) = o.out {
                vfs::with(|x| x.write(&o.to, &v))?;
            }
            self.files += 1;
            vfs::touch();
            return Ok(());
        }
        match self.todo.pop() {
            None => Ok(()),
            Some(Work::Remove(p)) => vfs::with(|v| v.remove(&p)),
            Some(Work::Copy { from, to }) => vfs::with(|v| {
                let e = v.entry(&from)?;
                if e.is_dir {
                    if !v.exists(&to) {
                        v.mkdir(&to)?;
                    }
                    for c in v.list(&from)?.into_iter().rev() {
                        self.todo.push(Work::Copy { from: vfs::join(&from, &c.name), to: vfs::join(&to, &c.name) });
                    }
                    return Ok(());
                }
                if self.update {
                    if let Ok(old) = v.entry(&to) {
                        // Le date FAT hanno passi di due secondi, e la copia e' sempre piu' recente.
                        if old.size == e.size && old.modified >= e.modified {
                            self.skipped += 1;
                            return Ok(());
                        }
                    }
                }
                if e.size == 0 {
                    self.files += 1;
                    return v.write(&to, &[]);
                }
                let (size, dev) = v.open_extents(&from)?;
                let out = match v.reserve(&to, size)? {
                    Some((dev, runs)) => Out::Disk { dev, runs },
                    None => {
                        let mut m = Vec::new();
                        m.try_reserve_exact(size as usize).map_err(|_| "file troppo grande per questa destinazione")?;
                        Out::Memory(m)
                    }
                };
                self.open = Some(Open { dev, size, at: 0, to, out });
                Ok(())
            }),
        }
    }
}

/// Scrive nei tratti riservati, a partire dal settore `at` del file.
fn put(dev: &dyn BlockDev, runs: &[(u64, u64)], mut at: u64, mut b: &[u8]) -> R<()> {
    for &(s, n) in runs {
        if b.is_empty() {
            break;
        }
        if at >= n {
            at -= n;
            continue;
        }
        let k = (((n - at) * 512) as usize).min(b.len());
        dev.write(s + at, &b[..k])?;
        b = &b[k..];
        at = 0;
    }
    if b.is_empty() { Ok(()) } else { Err("spazio su disco insufficiente") }
}
