//! Spazio dei montaggi di un gruppo di processi isolati (CLONE_NEWNS): una tabella "su questa cartella si
//! vede quest'altra". Serve ai programmi che costruiscono un recinto con una radice loro (bubblewrap e
//! chi lo usa): montano cartelle vuote in memoria, vi collegano i pezzi del sistema che servono e poi
//! scambiano la radice. Il sistema vero non cambia: la tabella vale solo per chi sta nello spazio.

use crate::errno::*;
use crate::fs::{self, Kind, Node, S_IFDIR};
use crate::process::{self, proc};
use crate::smp::Bkl;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicU32, Ordering};

struct Voce {
    /// Numero del montaggio: chi ci passa attraverso si trova "dentro" questo numero.
    id: u32,
    su: Arc<Node>,
    /// Il montaggio in cui stava `su` quando e' stato coperto: la stessa cartella puo' vedersi da piu'
    /// strade (per esempio dalla radice vecchia e da quella nuova) e solo in una e' coperta.
    dentro: u32,
    cosa: Arc<Node>,
    tipo: &'static str,
    ro: bool,
}

const OVUNQUE: u32 = u32::MAX;

static TAVOLE: Bkl<BTreeMap<u32, Vec<Voce>>> = Bkl::new(BTreeMap::new());
static PROSSIMO: AtomicU32 = AtomicU32::new(1);

/// Uno spazio nuovo, che parte uguale a quello di chi lo chiede.
pub fn nuovo(da: u32) -> u32 {
    let id = PROSSIMO.fetch_add(1, Ordering::Relaxed);
    let t = TAVOLE.g();
    let v = t.get(&da).map(|v| v.iter().map(|x| Voce { id: x.id, su: x.su.clone(), dentro: x.dentro, cosa: x.cosa.clone(), tipo: x.tipo, ro: x.ro }).collect()).unwrap_or_default();
    t.insert(id, v);
    id
}

/// Alla fine di un processo: lo spazio che nessuno usa piu' viene dimenticato.
pub fn lascia(ns: u32, pid: u32) {
    if ns != 0 && !process::PROCS.g().values().any(|p| p.pid != pid && p.p.g().sp.monta == ns) {
        let old = TAVOLE.g().remove(&ns);
        drop(old);
    }
}

/// Lo stesso file? Quelli di /proc nascono nuovi a ogni ricerca: si riconoscono dal nome.
fn uguale(a: &Arc<Node>, b: &Arc<Node>) -> bool {
    if Arc::ptr_eq(a, b) {
        return true;
    }
    match (&a.i.g().kind, &b.i.g().kind) {
        (Kind::ProcFile(x), Kind::ProcFile(y)) | (Kind::ProcDir(x), Kind::ProcDir(y)) => x == y,
        _ => false,
    }
}

fn stesso(a: u32, b: u32) -> bool {
    a == b || a == OVUNQUE || b == OVUNQUE
}

/// Da quale montaggio parte un percorso: dalla radice se e' assoluto, altrimenti dalla cartella corrente.
pub fn partenza(start: &Arc<Node>, path: &str) -> u32 {
    let p = proc();
    if path.starts_with('/') {
        p.sp.radice_m
    } else if Arc::ptr_eq(start, &p.cwd) {
        p.sp.cwd_m
    } else {
        OVUNQUE
    }
}

/// `n`, raggiunto nel montaggio `m`, e' la radice di chi chiama?
pub fn e_radice(n: &Arc<Node>, m: u32) -> bool {
    Arc::ptr_eq(n, &radice()) && stesso(m, proc().sp.radice_m)
}

/// Che cosa si vede al posto di `n` (raggiunto nel montaggio `m`), se sopra c'e' montato qualcosa.
pub fn sopra(ns: u32, n: &Arc<Node>, m: u32) -> Option<(Arc<Node>, u32)> {
    let t = TAVOLE.g();
    let v = t.get(&ns)?;
    let mut cur: Option<(Arc<Node>, u32)> = None;
    for _ in 0..8 {
        let (at, m) = cur.as_ref().map(|c| (&c.0, c.1)).unwrap_or((n, m));
        match v.iter().rev().find(|x| uguale(&x.su, at) && stesso(x.dentro, m)) {
            Some(x) => cur = Some((x.cosa.clone(), x.id)),
            None => break,
        }
    }
    cur
}

/// La cartella su cui e' montato `n`, e il montaggio in cui sta: serve per salire con "..".
pub fn sotto(ns: u32, n: &Arc<Node>, m: u32) -> Option<(Arc<Node>, u32)> {
    TAVOLE.g().get(&ns)?.iter().rev().find(|x| uguale(&x.cosa, n) && stesso(x.id, m)).map(|x| (x.su.clone(), x.dentro))
}

/// Il montaggio `m` dello spazio di chi chiama e' di sola lettura?
pub fn sola_lettura(m: u32) -> bool {
    m != OVUNQUE && TAVOLE.g().get(&proc().sp.monta).is_some_and(|v| v.iter().any(|x| x.id == m && x.ro))
}

fn puo() -> Result<u32, i32> {
    let p = proc();
    if p.sp.monta == 0 || !p.sp.utente || p.sp.caps.eff >> 21 & 1 == 0 {
        return Err(EPERM);
    }
    Ok(p.sp.monta)
}

fn radice() -> Arc<Node> {
    proc().root.clone().unwrap_or_else(fs::root)
}

/// mount: `su` e' la cartella di arrivo col suo montaggio, `da` l'origine per i collegamenti (MS_BIND).
pub fn monta(da: Option<Arc<Node>>, su: (Arc<Node>, u32), tipo: &str, flags: u64, dati: &str) -> Result<(), i32> {
    let ns = puo()?;
    let (su, dentro) = su;
    let t = TAVOLE.g();
    let v = t.entry(ns).or_default();
    // Solo opzioni: sola lettura, propagazione, rimontaggio.
    if flags & 0x20 != 0 {
        if let Some(x) = v.iter_mut().rev().find(|x| uguale(&x.cosa, &su) && stesso(x.id, dentro)) {
            x.ro = flags & 1 != 0;
        }
        return Ok(());
    }
    if flags & (0x4_0000 | 0x8_0000 | 0x10_0000 | 0x2_0000) != 0 {
        return Ok(());
    }
    let (cosa, tipo): (Arc<Node>, &'static str) = if flags & 0x1000 != 0 {
        (da.ok_or(ENOENT)?, "bind")
    } else {
        let sys = |p: &str| fs::lookup(p).ok_or(ENODEV);
        match tipo {
            "tmpfs" | "mqueue" | "ramfs" => {
                let mode = dati.split(',').find_map(|o| o.strip_prefix("mode=")).and_then(|m| u32::from_str_radix(m, 8).ok()).unwrap_or(0o1777);
                let n = Node::new(Kind::Dir(BTreeMap::new()), S_IFDIR | mode & 0o7777);
                let i = n.i.g();
                (i.volatile, i.uid, i.gid) = (true, proc().uid, proc().gid);
                (n, "tmpfs")
            }
            "proc" => (sys("/proc")?, "proc"),
            "sysfs" => (sys("/sys")?, "sysfs"),
            "devtmpfs" => (sys("/dev")?, "devtmpfs"),
            "devpts" => (sys("/dev/pts")?, "devpts"),
            _ => return Err(ENODEV),
        }
    };
    if su.is_dir() != cosa.is_dir() {
        return Err(ENOTDIR);
    }
    v.push(Voce { id: PROSSIMO.fetch_add(1, Ordering::Relaxed), su, dentro, cosa, tipo, ro: flags & 1 != 0 });
    Ok(())
}

pub fn smonta(n: (Arc<Node>, u32)) -> Result<(), i32> {
    let ns = puo()?;
    let (n, m) = n;
    let t = TAVOLE.g();
    let v = t.entry(ns).or_default();
    match v.iter().rposition(|x| uguale(&x.cosa, &n) && stesso(x.id, m)) {
        Some(k) => {
            let old = v.remove(k);
            drop(old);
            Ok(())
        }
        // Dopo pivot_root(".", ".") la vecchia radice si "smonta" dalla nuova: qui non c'e' piu'.
        None if Arc::ptr_eq(&n, &radice()) => Ok(()),
        None => Err(EINVAL),
    }
}

/// pivot_root: `nuova` diventa la radice e quella di prima resta visibile su `vecchia`.
pub fn scambia(nuova: (Arc<Node>, u32), vecchia: (Arc<Node>, u32)) -> Result<(), i32> {
    let ns = puo()?;
    let ((nuova, nm), (vecchia, vm)) = (nuova, vecchia);
    if !nuova.is_dir() || !vecchia.is_dir() {
        return Err(ENOTDIR);
    }
    let (prima, pm) = (radice(), proc().sp.radice_m);
    if !Arc::ptr_eq(&nuova, &vecchia) {
        // La radice di prima, vista da li', e' ancora "dentro" il suo montaggio.
        TAVOLE.g().entry(ns).or_default().push(Voce { id: pm, su: vecchia, dentro: vm, cosa: prima.clone(), tipo: "bind", ro: false });
    }
    // Vale per tutti i processi dello spazio che avevano la radice di prima.
    let l: Vec<Arc<process::Process>> = process::PROCS.g().values().filter(|x| x.p.g().sp.monta == ns).cloned().collect();
    for x in l {
        let x = x.p.g();
        if Arc::ptr_eq(&x.root.clone().unwrap_or_else(fs::root), &prima) && stesso(x.sp.radice_m, pm) {
            x.root = (!Arc::ptr_eq(&nuova, &fs::root())).then(|| nuova.clone());
            (x.sp.stretta, x.no_new_privs, x.sp.radice_m) = (true, true, nm);
        }
    }
    Ok(())
}

/// Il nome di `n` (raggiunto nel montaggio `m`) per chi ha la radice `root`: si sale passando dai montaggi.
fn nome(v: &[Voce], n: &Arc<Node>, mut m: u32, root: &(Arc<Node>, u32)) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = n.clone();
    for _ in 0..4096 {
        if Arc::ptr_eq(&cur, &root.0) && stesso(m, root.1) {
            let mut s = String::new();
            for p in parts.iter().rev() {
                s.push('/');
                s.push_str(p);
            }
            if s.is_empty() {
                s.push('/');
            }
            return Some(s);
        }
        if let Some(x) = v.iter().rev().find(|x| uguale(&x.cosa, &cur) && stesso(x.id, m)) {
            (cur, m) = (x.su.clone(), x.dentro);
            continue;
        }
        // I file di /proc non hanno una cartella sopra: il loro posto e' scritto nel nome.
        let dentro_proc = match &cur.i.g().kind {
            Kind::ProcFile(p) | Kind::ProcDir(p) if !p.is_empty() && cur.i.g().parent.upgrade().is_none() => Some(p.clone()),
            _ => None,
        };
        if let Some(p) = dentro_proc {
            parts.extend(p.rsplit('/').map(String::from));
            cur = fs::lookup("/proc")?;
            continue;
        }
        let p = cur.i.g().parent.upgrade()?;
        parts.push(cur.i.g().name.clone());
        cur = p;
    }
    None
}

/// Il nome di un file aperto, come lo vede il processo in esecuzione nel suo spazio.
pub fn nome_di(n: &Arc<Node>) -> Option<String> {
    let t = TAVOLE.g();
    nome(t.get(&proc().sp.monta)?, n, OVUNQUE, &(radice(), proc().sp.radice_m))
}

/// Le righe di /proc/N/mountinfo (o di mounts) per lo spazio `ns`, viste dalla radice `root`.
pub fn elenco(ns: u32, root: Option<&Arc<Node>>, rm: u32, info: bool) -> String {
    let mut s = String::new();
    let root = (root.cloned().unwrap_or_else(fs::root), rm);
    let t = TAVOLE.g();
    let Some(v) = t.get(&ns) else { return s };
    for (i, x) in v.iter().enumerate() {
        let Some(p) = nome(v, &x.su, x.dentro, &root) else { continue };
        let o = if x.ro { "ro" } else { "rw" };
        let (tipo, da) = if x.tipo == "bind" { ("ext4", "/dev/root") } else { (x.tipo, x.tipo) };
        let _ = if info { write!(s, "{} 20 0:{} / {p} {o},relatime - {tipo} {da} {o}\n", 40 + i, 40 + i) } else { write!(s, "{da} {p} {tipo} {o},relatime 0 0\n") };
    }
    s
}
