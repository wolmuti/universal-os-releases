//! Utilita' disco: cancellare, partizionare, formattare e cambiare nome ai dischi collegati.
//! Il disco del sistema in uso, quello di avvio e quelli del RAID non si toccano.

use crate::block::{self, BlockDev, MbrPart, Partition};
use crate::ide::{self, Drive, Kind};
use crate::lingua::{err, t};
use crate::{esterni, exfat, fat, install, raid, tf, vfs};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

const MIB: u64 = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    ExFat,
    Fat32,
}

/// Dove sta scritto un pezzo del disco.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Free,
    /// Voce della tabella GPT o MBR.
    Entry(usize),
    /// Dentro una partizione estesa: si guarda e si rinomina soltanto.
    Logical,
    /// Volume che occupa il disco intero, senza tabella.
    Whole,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub start: u64,
    pub count: u64,
    pub slot: Slot,
    /// Nome del volume, se si legge.
    pub label: String,
    /// "exFAT", "NTFS"... oppure che cosa dice la tabella.
    pub what: String,
    /// Si puo' cambiare nome.
    pub writable: bool,
    /// Fa parte del sistema in uso.
    pub locked: bool,
    /// Serve ad altri sistemi per avviarsi.
    pub vital: bool,
}

#[derive(Default)]
pub struct Map {
    /// Some(true) GPT, Some(false) MBR, None nessuna tabella.
    pub gpt: Option<bool>,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug)]
pub enum Op {
    /// Via tutto: una partizione sola su tutto il disco.
    Erase { name: String, format: Format },
    /// Via tutto e nessuna partizione.
    Clear,
    Create { start: u64, count: u64, name: String, format: Format },
    Format { start: u64, name: String, format: Format },
    Rename { start: u64, name: String },
    Delete { start: u64 },
    /// Chiavetta di installazione: un'immagine .iso (o, senza percorso, l'installatore da cui si e' partiti) su tutto il disco.
    Stick { source: String },
}

/// A che punto e' la scrittura della chiavetta, in centesimi (0: niente in corso).
pub static STICK: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// C'e' l'installatore da cui copiare (il computer e' partito dal CD o da una chiavetta)?
pub fn installer() -> bool {
    vfs::boot_cd().is_some()
}

/// Da dove si copia: (byte, lettore a settori da 512).
fn image(source: &str, target: usize) -> Result<(u64, Arc<dyn BlockDev>), String> {
    let (size, dev): (u64, Arc<dyn BlockDev>) = if source.is_empty() {
        let id = vfs::boot_cd().ok_or_else(|| String::from(t("Questo computer non è partito dall'installatore: indica un file .iso.", "This computer did not start from the installer: give an .iso file.")))?;
        let d = ide::drive(id).ok_or_else(|| String::from(t("Il disco non è più collegato.", "The disk is no longer connected.")))?;
        if id == target {
            return Err(t("Il sistema è partito da questo disco.", "The system started from this disk.").into());
        }
        let dev: Arc<dyn BlockDev> = if d.kind == Kind::Atapi { Arc::new(crate::block::CdFile { drive: d, lba: 0, size: 1 << 40 }) } else { Arc::new(Partition { count: d.sectors, drive: d, start: 0 }) };
        (0, dev)
    } else {
        if !source.to_ascii_lowercase().ends_with(".iso") {
            return Err(t("Serve un file .iso.", "An .iso file is needed.").into());
        }
        vfs::with(|v| v.open_extents(source)).map_err(|e| err(e))?
    };
    // Dev'essere un'immagine di CD; la misura vera e' scritta dentro.
    let mut head = alloc::vec![0u8; 2048];
    dev.read(16 * 4, &mut head).map_err(|e| err(e))?;
    if &head[1..6] != b"CD001" {
        return Err(t("Questo file non è un'immagine di CD.", "This file is not a CD image.").into());
    }
    let inside = u32::from_le_bytes([head[80], head[81], head[82], head[83]]) as u64 * 2048;
    Ok((if size == 0 { inside } else { size.max(inside) }, dev))
}

/// Copia l'immagine sul disco e rilegge ogni pezzo per controllo.
fn stick(d: &Drive, source: &str) -> Result<String, String> {
    use core::sync::atomic::Ordering;
    let (size, from) = image(source, d.id)?;
    if size > d.sectors * 512 {
        return Err(tf!("La chiavetta è troppo piccola: servono {}.", "The stick is too small: {} are needed.", crate::gui::human(size)));
    }
    const STEP: usize = 2 << 20;
    let mut buf = alloc::vec![0u8; STEP];
    let mut back = alloc::vec![0u8; STEP];
    let total = size.div_ceil(512);
    let mut at = 0u64;
    STICK.store(1, Ordering::Relaxed);
    let r = (|| {
        while at < total {
            let n = ((total - at) as usize * 512).min(STEP);
            from.read(at, &mut buf[..n]).map_err(|e| err(e))?;
            ide::write(d, at, &buf[..n]).map_err(|e| err(e))?;
            ide::read(d, at, &mut back[..n]).map_err(|e| err(e))?;
            if buf[..n] != back[..n] {
                return Err(String::from(t("Rileggendo la chiavetta i dati non tornano: potrebbe essere guasta. Prova con un'altra.", "Reading the stick back the data does not match: it may be faulty. Try another one.")));
            }
            at += (n / 512) as u64;
            STICK.store((at * 99 / total) as u32 + 1, Ordering::Relaxed);
            // La scrivania resta viva e mostra a che punto siamo.
            crate::gui::disks_step();
            crate::gui::poll();
            crate::process::relax();
        }
        Ok(())
    })();
    STICK.store(0, Ordering::Relaxed);
    r?;
    // La copia di riserva della tabella GPT, se c'era, ora e' nel posto sbagliato: non serve all'avvio.
    Ok(t("Chiavetta pronta: rimuovila in sicurezza, poi avvia da lì l'altro computer.", "Stick ready: remove it safely, then start the other computer from it.").into())
}

/// I dischi da mostrare; i lettori CD no.
pub fn list() -> Vec<Drive> {
    let mut l: Vec<Drive> = ide::DRIVES.lock().iter().filter(|d| d.kind == Kind::Ata).cloned().collect();
    l.sort_by_key(|d| (d.usb.is_some(), d.id));
    l
}

/// Perche' il disco intero non si puo' cancellare.
pub fn locked(d: &Drive) -> Option<&'static str> {
    if vfs::boot_cd() == Some(d.id) {
        Some(t("Il sistema è partito da questo disco.", "The system started from this disk."))
    } else if raid::uses(d.id) {
        Some(t("Questo disco fa parte del RAID del sistema.", "This disk is part of the system RAID."))
    } else if ours(d) {
        Some(t("Su questo disco c'è Wolmuti OS in uso.", "Wolmuti OS is running from this disk."))
    } else {
        None
    }
}

fn ours(d: &Drive) -> bool {
    vfs::with(|v| v.installed) && install::our_disk().is_some_and(|o| o.id == d.id)
}

fn part(d: &Drive, start: u64, count: u64) -> Arc<dyn BlockDev> {
    Arc::new(Partition { drive: d.clone(), start, count })
}

/// Fin dove arrivano le partizioni.
fn end(d: &Drive, gpt: bool) -> u64 {
    let unit = (d.block as u64 / 512).max(1);
    if gpt { (d.sectors - 34 * unit) / MIB * MIB } else { d.sectors.min(0xFFFF_FFFF) / MIB * MIB }
}

pub fn map(d: &Drive) -> Map {
    // I volumi in uso si lasciano in ordine, altrimenti sembrano da controllare.
    esterni::calm(Some(d.id), true);
    let whole = locked(d).is_some() && !ours(d);
    let hidden = if ours(d) || raid::uses(d.id) { install::hidden(d) } else { Vec::new() };
    let piece = |start: u64, count: u64, slot: Slot, what: &str, vital: bool| {
        let seen = esterni::look(part(d, start, count));
        Piece {
            start,
            count,
            slot,
            writable: seen.as_ref().is_some_and(|s| s.2),
            what: seen.as_ref().map_or(what.into(), |s| if vital { alloc::format!("{what}, {}", s.1) } else { s.1.into() }),
            label: seen.map(|s| s.0).unwrap_or_default(),
            locked: whole || hidden.contains(&start),
            vital,
        }
    };
    let mbr = block::read_mbr(d);
    // Una chiavetta senza partizioni ha comunque la firma in fondo al primo settore.
    if let Some((label, kind, writable)) = esterni::look(part(d, 0, d.sectors)) {
        let p = Piece { start: 0, count: d.sectors, slot: Slot::Whole, label, what: kind.into(), writable, locked: whole, vital: false };
        return Map { gpt: None, pieces: alloc::vec![p] };
    }
    let Some(mbr) = mbr else { return Map::default() };
    let mut pieces = Vec::new();
    let mut used: Vec<(u64, u64)> = Vec::new();
    let gpt = mbr.iter().any(|p| p.kind == 0xEE);
    if gpt {
        let Some(l) = block::read_gpt(d) else { return Map::default() };
        for (i, g) in l.iter().enumerate().filter(|(_, g)| g.count > 0) {
            let what = block::describe(&g.guid);
            let vital = !matches!(what.1, "Windows or data" | "Other");
            pieces.push(piece(g.start, g.count, Slot::Entry(i), t(what.0, what.1), vital));
            used.push((g.start, g.start + g.count));
        }
    } else {
        for (i, p) in mbr.iter().enumerate().filter(|(_, p)| p.kind != 0 && p.count > 0 && p.start > 0 && p.start < d.sectors) {
            let count = p.count.min(d.sectors - p.start);
            used.push((p.start, p.start + count));
            if !matches!(p.kind, 5 | 0xF | 0x85) {
                let what = match p.kind {
                    0x7F => "Wolmuti OS",
                    0xEF => t("Avvio (EFI)", "Boot (EFI)"),
                    0x82 | 0x83 | 0x8E => "Linux",
                    0xFD => t("RAID di Linux", "Linux RAID"),
                    0xAF => "macOS",
                    0x27 => t("Ripristino di Windows", "Windows recovery"),
                    _ => t("Contenuto sconosciuto", "Unknown content"),
                };
                pieces.push(piece(p.start, count, Slot::Entry(i), what, matches!(p.kind, 0x7F | 0xEF | 0x27 | 0xFD)));
            }
        }
        for (s, n) in esterni::parts(d).into_iter().filter(|(s, _)| !pieces.iter().any(|p: &Piece| p.start == *s)).collect::<Vec<_>>() {
            pieces.push(piece(s, n, Slot::Logical, t("Contenuto sconosciuto", "Unknown content"), false));
        }
    }
    let end = end(d, gpt);
    used.sort();
    used.push((end, end));
    let mut at = MIB;
    for (s, e) in used {
        let (from, to) = (at.next_multiple_of(MIB), s / MIB * MIB);
        // Sotto i 16 MB sono solo resti dell'allineamento.
        if to >= from + 16 * MIB {
            pieces.push(Piece { start: from, count: to - from, slot: Slot::Free, label: String::new(), what: t("Spazio libero", "Free space").into(), writable: false, locked: whole, vital: false });
        }
        at = at.max(e);
    }
    pieces.sort_by_key(|p| p.start);
    Map { gpt: Some(gpt), pieces }
}

/// Il nome che un formato accetta.
pub fn check_name(f: Format, name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(t("Scrivi un nome.", "Type a name.").into());
    }
    match f {
        Format::Fat32 if fat::label(n).is_none() => Err(t("Con FAT32: al massimo 11 lettere senza accenti, numeri, spazi, - e _.", "With FAT32: up to 11 unaccented letters, digits, spaces, - and _.").into()),
        Format::ExFat if n.encode_utf16().count() > 11 => Err(t("Il nome può avere al massimo 11 lettere.", "The name can have up to 11 letters.").into()),
        Format::ExFat if n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) => Err(t("Nel nome non si possono usare / \\ : * ? \" < > |", "The name cannot contain / \\ : * ? \" < > |").into()),
        _ => Ok(()),
    }
}

fn kind_of(f: Format) -> u8 {
    if f == Format::Fat32 { 0x0C } else { 7 }
}

fn make(d: &Drive, start: u64, count: u64, name: &str, f: Format) -> Result<(), String> {
    let dev = part(d, start, count);
    // Via le intestazioni di prima: altri sistemi crederebbero di trovare il vecchio contenuto.
    let zero = alloc::vec![0u8; count.min(MIB) as usize * 512];
    dev.write(0, &zero).map_err(err)?;
    dev.write(count - zero.len() as u64 / 512, &zero).map_err(err)?;
    match f {
        Format::ExFat => exfat::format(&*dev, name, d.block),
        Format::Fat32 => fat::format(&*dev, name, d.block, start),
    }
    .map_err(err)?;
    // Si rilegge: un disco rotto o finto accetta le scritture ma non le conserva.
    match esterni::look(dev) {
        Some((l, k, _)) if k == if f == Format::Fat32 { "FAT" } else { "exFAT" } && l.eq_ignore_ascii_case(name) => Ok(()),
        _ => Err(t("Ho scritto sul disco ma rileggendolo non trovo il volume: il disco potrebbe essere guasto.", "The disk was written but the volume cannot be read back: the disk may be faulty.").into()),
    }
}

/// Esegue un'operazione. Rilegge il disco prima di toccarlo: puo' essere cambiato nel frattempo.
pub fn run(id: usize, op: Op) -> Result<String, String> {
    let d = ide::drive(id).filter(|d| d.kind == Kind::Ata).ok_or_else(|| String::from(t("Il disco non è più collegato.", "The disk is no longer connected.")))?;
    if !crate::utenti::current().admin {
        return Err(t("Serve un amministratore.", "An administrator is needed.").into());
    }
    let r = work(&d, op);
    esterni::again(id);
    if let Err(e) = &r {
        crate::serial_log(format_args!("[dischi] {}: {e}", d.model.trim()));
    }
    r
}

fn work(d: &Drive, op: Op) -> Result<String, String> {
    let changed = || String::from(t("Il disco è cambiato: controlla l'elenco e riprova.", "The disk has changed: check the list and try again."));
    let m = map(d);
    let find = |start: u64| m.pieces.iter().find(|p| p.start == start).cloned().ok_or_else(changed);
    let busy = || String::from(t("Questa parte del disco serve al sistema in uso.", "This part of the disk is used by the running system."));
    let old = |s: &str| err(s);
    esterni::leave(d.id);
    match op {
        Op::Stick { source } => {
            if let Some(e) = locked(d) {
                return Err(e.into());
            }
            if d.usb.is_none() {
                return Err(t("La chiavetta di installazione si prepara solo su un disco USB.", "The installation stick can only be made on a USB disk.").into());
            }
            stick(d, source.trim())
        }
        Op::Erase { .. } | Op::Clear => {
            if let Some(e) = locked(d) {
                return Err(e.into());
            }
            // Oltre i 2 TB la tabella MBR non arriva.
            let gpt = d.usb.is_none() || d.sectors > 0xFFFF_FFFF;
            let count = end(d, gpt).saturating_sub(MIB);
            if count < 16 * MIB {
                return Err(t("Il disco è troppo piccolo.", "The disk is too small.").into());
            }
            if let Op::Erase { name, format } = &op {
                check_name(*format, name)?;
            }
            let zero = alloc::vec![0u8; MIB as usize * 512];
            ide::write(d, 0, &zero).map_err(old)?;
            ide::write(d, d.sectors - MIB, &zero).map_err(old)?;
            let Op::Erase { name, format } = op else {
                block::write_named(d, &[], gpt).map_err(old)?;
                return Ok(t("Disco cancellato: ora è tutto spazio libero.", "Disk erased: it is now all free space.").into());
            };
            let name = name.trim();
            block::write_named(d, &[(MbrPart { kind: kind_of(format), start: MIB, count }, name)], gpt).map_err(old)?;
            make(d, MIB, count, name, format)?;
            Ok(tf!("{} è pronto.", "{} is ready.", name))
        }
        Op::Create { start, count, name, format } => {
            check_name(format, &name)?;
            let p = find(start)?;
            if p.slot != Slot::Free || p.locked || count > p.count || count < 16 * MIB {
                return Err(changed());
            }
            let (e, name) = (MbrPart { kind: kind_of(format), start, count: count / MIB * MIB }, name.trim());
            if m.gpt == Some(true) {
                block::edit_named(d, &[], &[(e, name)]).map_err(old)?;
            } else {
                let slot = block::read_mbr(d).and_then(|l| l.iter().position(|p| p.kind == 0 || p.count == 0));
                let slot = slot.ok_or_else(|| String::from(t("Questo disco (tabella MBR) accetta al massimo quattro partizioni.", "This disk (MBR table) accepts at most four partitions.")))?;
                block::edit_mbr(d, slot, &e).map_err(old)?;
            }
            make(d, start, e.count, name, format)?;
            Ok(tf!("{} è pronta.", "{} is ready.", name))
        }
        Op::Format { start, name, format } => {
            check_name(format, &name)?;
            let (p, name) = (find(start)?, name.trim());
            if p.locked {
                return Err(busy());
            }
            let e = MbrPart { kind: kind_of(format), start, count: p.count };
            match p.slot {
                Slot::Free | Slot::Logical => return Err(changed()),
                Slot::Whole => {}
                Slot::Entry(i) if m.gpt == Some(true) => block::edit_named(d, &[i], &[(e, name)]).map_err(old)?,
                Slot::Entry(i) => block::edit_mbr(d, i, &e).map_err(old)?,
            }
            make(d, start, p.count, name, format)?;
            Ok(tf!("{} è formattata e pronta.", "{} is formatted and ready.", name))
        }
        Op::Rename { start, name } => {
            let p = find(start)?;
            if p.locked || !p.writable {
                return Err(busy());
            }
            if p.what.contains("NTFS") {
                if name.trim().chars().count() > 32 || name.chars().any(char::is_control) {
                    return Err(t("Il nome può avere al massimo 32 caratteri.", "The name can have at most 32 characters.").into());
                }
            } else {
                check_name(if p.what.contains("exFAT") { Format::ExFat } else { Format::Fat32 }, &name)?;
            }
            esterni::set_label(part(d, start, p.count), name.trim()).map_err(old)?;
            Ok(t("Nome cambiato.", "Name changed.").into())
        }
        Op::Delete { start } => {
            let p = find(start)?;
            if p.locked {
                return Err(busy());
            }
            match p.slot {
                Slot::Entry(i) if m.gpt == Some(true) => block::edit_named(d, &[i], &[]).map_err(old)?,
                Slot::Entry(i) => block::edit_mbr(d, i, &MbrPart { kind: 0, start: 0, count: 0 }).map_err(old)?,
                _ => return Err(changed()),
            }
            Ok(t("Partizione eliminata.", "Partition deleted.").into())
        }
    }
}
