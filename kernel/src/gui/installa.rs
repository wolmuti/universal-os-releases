//! L'installazione guidata: disco, spazio, utente, riepilogo. Fino al riepilogo non scrive nulla.

use super::dialogo::{textbox, type_in};
use super::*;
use crate::block::{self, GptPart};
use crate::gfx::{Font, Icon};
use crate::ide::Drive;
use crate::install::{Place, Plan};
use crate::lingua::t;
use crate::raid;

pub const SIZE: (i32, i32) = (820, 566);
const RAIL: i32 = 200;
/// Righe visibili nell'elenco delle partizioni.
const ROWS: usize = 6;
const GIB: u64 = 1 << 30;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Su {
    Group(bool),
    Disk(usize),
    Level(u8),
    Beside(bool),
    Part(usize),
    Gap(u64),
    More,
    System(bool),
    Field(usize),
    /// Cifra tutto il disco.
    Seal,
    Accept,
    Next,
    Back,
    Upgrade,
    /// Ripristino di una copia: apre e chiude l'elenco, sceglie la copia, comincia.
    Copies(bool),
    Copy(usize),
    CopyPassword,
    Restore,
    /// Il disco che sostituisce quello rotto del RAID.
    Repair(usize),
}

#[derive(Default)]
pub struct Setup {
    page: usize,
    group: bool,
    level: u8,
    picked: Vec<usize>,
    /// Le partizioni del disco scelto, lette una volta.
    parts: Vec<GptPart>,
    gpt: bool,
    beside: bool,
    remove: Vec<usize>,
    gap: Option<u64>,
    top: usize,
    /// GB per il sistema; None: la misura consigliata.
    system: Option<u64>,
    /// Nome, password e ripetizione; poi password del disco e ripetizione.
    user: [String; 5],
    seal: bool,
    focus: usize,
    accepted: bool,
    error: String,
    old: Option<String>,
    /// Le copie dell'intero computer trovate, quella scelta e la sua password.
    copies: Option<Vec<crate::intera::Point>>,
    copy: usize,
    secret: String,
}

enum Row {
    Part(usize),
    Free(u64, u64),
}

fn name(d: &Drive) -> String {
    let m = d.model.trim();
    if m.is_empty() { String::from(d.bus_name()) } else { m.into() }
}

fn drives(ids: &[usize]) -> Vec<Drive> {
    let l = install::targets();
    ids.iter().filter_map(|i| l.iter().find(|d| d.id == *i).cloned()).collect()
}

impl Setup {
    pub fn new() -> Setup {
        let first = install::target_disk();
        let mut s = Setup { level: 1, picked: first.iter().map(|d| d.id).collect(), old: install::installed_version().map(|v| v.1), ..Default::default() };
        s.read_disk();
        s
    }

    fn read_disk(&mut self) {
        (self.remove, self.gap, self.top, self.system, self.beside) = (Vec::new(), None, 0, None, false);
        let d = drives(&self.picked[..self.picked.len().min(1)]);
        let l = d.first().and_then(block::read_gpt);
        self.gpt = l.is_some();
        self.parts = l.unwrap_or_default();
    }

    /// Partizioni e spazi liberi, nell'ordine del disco.
    fn rows(&self) -> Vec<Row> {
        let Some(d) = drives(&self.picked).into_iter().next() else { return Vec::new() };
        let mut l: Vec<(u64, Row)> = self.parts.iter().enumerate().filter(|(i, p)| p.count > 0 && !self.remove.contains(i)).map(|(i, p)| (p.start, Row::Part(i))).collect();
        // Sotto i 100 MB sono solo resti dell'allineamento.
        l.extend(block::gaps(&d, &self.parts, &self.remove).into_iter().filter(|g| g.1 > 200_000).map(|g| (g.0, Row::Free(g.0, g.1))));
        l.sort_by_key(|r| r.0);
        l.into_iter().map(|r| r.1).collect()
    }

    fn plan(&self) -> Plan {
        let disks = drives(&self.picked);
        let place = match (self.beside, self.gap) {
            (true, Some(at)) => {
                let count = disks.first().and_then(|d| block::gaps(d, &self.parts, &self.remove).into_iter().find(|g| g.0 == at)).map(|g| g.1).unwrap_or(0);
                Place::Beside { remove: self.remove.clone(), start: at, count }
            }
            _ => Place::Whole,
        };
        let user = (!self.user[0].trim().is_empty()).then(|| (self.user[0].trim().into(), self.user[1].clone()));
        Plan { disks, level: self.group.then_some(self.level), place, system: self.system.map(|g| g * (GIB / 512)), user, seal: self.seal.then(|| self.user[3].clone()) }
    }

    /// Che cosa manca per andare avanti.
    fn missing(&self) -> Result<(), String> {
        let s = |x: &str| Err(String::from(x));
        match self.page {
            0 => {
                if self.picked.is_empty() {
                    return s(t("Scegli un disco.", "Choose a disk."));
                }
                if self.group && !raid::fits(self.level, self.picked.len()) {
                    return match self.level {
                        10 => s(t("Il RAID 10 vuole 4, 6 o 8 dischi.", "RAID 10 needs 4, 6 or 8 disks.")),
                        1 => s(t("Il RAID 1 vuole da 2 a 4 dischi.", "RAID 1 needs 2 to 4 disks.")),
                        _ => s(t("Il RAID 0 vuole da 2 a 8 dischi.", "RAID 0 needs 2 to 8 disks.")),
                    };
                }
                drives(&self.picked).iter().try_for_each(install::usable).map_err(|e| err(&e))
            }
            1 if self.beside && self.gap.is_none() => s(t("Scegli uno spazio libero con Installa qui.", "Choose a free space with Install here.")),
            1 => self.plan().layout().map(|_| ()).map_err(|e| err(&e)),
            2 => {
                crate::utenti::valid_name(&self.user[0]).map_err(err)?;
                if self.user[1] != self.user[2] {
                    return s(t("Le due password sono diverse.", "The two passwords are different."));
                }
                if self.seal && self.group {
                    return s(t("La cifratura di tutto il disco non si usa insieme al RAID.", "Whole-disk encryption cannot be used together with RAID."));
                }
                if self.seal && self.user[3].chars().count() < crate::serratura::MIN {
                    return s(t("La password del disco deve avere almeno 8 caratteri.", "The disk password needs at least 8 characters."));
                }
                if self.seal && self.user[3] != self.user[4] {
                    return s(t("Le due password del disco sono diverse.", "The two disk passwords are different."));
                }
                Ok(())
            }
            3 if !self.accepted => s(t("Prima accetta l'avviso.", "Accept the notice first.")),
            _ => Ok(()),
        }
    }
}

/// Scheda che si sceglie con un clic.
fn choice(c: &mut Canvas, hits: &mut Vec<Hit>, (x, y, w, h): (i32, i32, i32, i32), on: bool, a: Action) {
    let e = if on { 2 } else { 1 };
    c.round_rect(x, y, w, h, 10, if on { settings::accent() } else { C_BORDER() });
    c.round_rect(x + e, y + e, w - 2 * e, h - 2 * e, 9, if on { C_TITLE_ON() } else { C_TITLE_OFF() });
    hits.push(Hit { x, y, w, h, a });
}

/// Casella con il segno di spunta.
fn tick(c: &mut Canvas, x: i32, y: i32, on: bool) {
    c.round_rect(x, y, 18, 18, 5, if on { settings::fill() } else { C_DIM() });
    if on {
        for k in 0..4 {
            c.fill(x + 4 + k, y + 8 + k, 2, 2, ink());
        }
        for k in 0..6 {
            c.fill(x + 7 + k, y + 11 - k, 2, 2, ink());
        }
    } else {
        c.round_rect(x + 1, y + 1, 16, 16, 4, C_PANEL());
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &Setup) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    c.fill(0, 0, RAIL, h, C_SIDE());
    let running = install::working();
    let page = if running { 4 } else { st.page };
    c.icon(Icon::Disk, 22, 24, acc);
    c.write(Font::Bold, 56, 27, "Wolmuti OS", C_TEXT());
    let steps = [t("Disco", "Disk"), t("Spazio", "Space"), t("Utente", "User"), t("Riepilogo", "Summary"), t("Installazione", "Installation")];
    for (i, s) in steps.iter().enumerate() {
        let y = 84 + i as i32 * 46;
        let (done, on) = (i < page, i == page);
        c.circle(36 * 4, (y + 8) * 4, 13 * 4, 0, if done || on { settings::fill() } else { C_BORDER() });
        let n = format!("{}", i + 1);
        c.write(Font::Bold, 36 - gfx::width(Font::Bold, &n) / 2, y, &n, if done || on { ink() } else { C_DIM() });
        c.write(if on { Font::Bold } else { Font::Ui }, 60, y, s, if on { C_TEXT() } else { C_DIM() });
        if i + 1 < steps.len() {
            c.fill(35, y + 24, 2, 18, if done { acc } else { C_BORDER() });
        }
    }
    c.write(Font::Small, 22, h - 28, &format!("{} beta", install::VERSION), C_DIM());
    let (x, maxw) = (RAIL + 28, w - RAIL - 56);
    let title = if st.copies.is_some() && !running { t("Ripristina una copia del computer", "Restore a copy of the computer") } else { [
        t("Dove installo Wolmuti OS?", "Where should Wolmuti OS go?"),
        t("Quanto spazio e dove", "How much space and where"),
        t("Chi userà il computer?", "Who will use the computer?"),
        t("Controlla prima di scrivere", "Check before writing"),
        t("Installazione", "Installation"),
    ][page] };
    c.write(Font::Title, x, 22, title, C_TEXT());
    if let (Some(l), false) = (&st.copies, running) {
        return draw_copies(c, hits, st, l, (x, maxw, w, h));
    }
    match page {
        0 => draw_disks(c, hits, st, x, 62, maxw),
        1 => draw_space(c, hits, st, x, 62, maxw),
        2 => draw_user(c, hits, st, x, 66, maxw),
        3 => draw_summary(c, hits, st, x, 66, maxw),
        _ => return draw_progress(c, hits, x, 80, maxw),
    }
    let y = h - 56;
    c.fill(RAIL, y - 12, w - RAIL, 1, C_BORDER());
    let next = if page == 3 { t("Installa", "Install") } else { t("Avanti", "Next") };
    let nw = big_width(next);
    let ok = st.missing();
    big_button(c, hits, w - 28 - nw, y, next, if ok.is_ok() { Action::Setup(Su::Next) } else { Action::Nothing }, ok.is_ok());
    let mut left = x;
    if page > 0 {
        left += big_button(c, hits, x, y, t("Indietro", "Back"), Action::Setup(Su::Back), false) + 14;
    }
    let msg = if !st.error.is_empty() { st.error.clone() } else { ok.err().filter(|_| page != 2 || !st.user[0].is_empty()).unwrap_or_default() };
    if page == 0 && !st.group {
        let s = t("Ripristina una copia…", "Restore a copy…");
        left += big_button(c, hits, x, y, s, Action::Setup(Su::Copies(true)), false) + 14;
    }
    c.text(left, y + 11, &gfx::fit(Font::Ui, &msg, w - 42 - nw - left), C_WARN());
}

/// Quale copia dell'intero computer riportare sul disco scelto.
fn draw_copies(c: &mut Canvas, hits: &mut Vec<Hit>, st: &Setup, l: &[crate::intera::Point], (x, maxw, w, h): (i32, i32, i32, i32)) {
    let mut y = 62;
    let y_end = h - 56;
    if l.is_empty() {
        paragraph(c, x, y, maxw, t("Non trovo copie. Collega il disco esterno che le contiene, oppure apri la cartella di rete in Esplora; poi torna indietro e riprova.", "No copies found. Plug in the external disk that holds them, or open the network folder in the file manager; then go back and try again."));
    } else {
        y = paragraph_in(c, x, y, maxw, t("Scegli la copia da riportare. Le più recenti sono in alto.", "Choose the copy to bring back. The most recent ones are at the top."), C_DIM()) + 10;
        for (i, p) in l.iter().take(5).enumerate() {
            choice(c, hits, (x, y, maxw, 38), st.copy == i, Action::Setup(Su::Copy(i)));
            c.text(x + 14, y + 11, &gfx::fit(Font::Ui, &if p.locked { tf!("{}, con password", "{}, with a password", p.text()) } else { p.text() }, maxw - 28), C_TEXT());
            y += 44;
        }
        if l.get(st.copy).is_some_and(|p| p.locked) {
            c.write(Font::Small, x, y + 2, t("Password della copia", "Password of the copy"), C_DIM());
            textbox(c, hits, x, y + 20, 340.min(maxw), &st.secret, true, true, Action::Setup(Su::CopyPassword));
            y += 62;
        }
        if let Some(d) = drives(&st.picked).first() {
            y = paragraph_in(c, x, y + 6, maxw, &tf!("Tutto il contenuto del disco {} ({}) verrà cancellato.", "Everything on disk {} ({}) will be erased.", name(d), human(d.sectors * 512)), C_WARN()) + 10;
        }
        tick(c, x, y, st.accepted);
        c.text(x + 28, y + 1, t("Ho capito, cancella questo disco.", "I understand, erase this disk."), C_TEXT());
        hits.push(Hit { x: x - 4, y: y - 4, w: maxw, h: 28, a: Action::Setup(Su::Accept) });
        let s = t("Ripristina", "Restore");
        let ok = st.accepted && !st.picked.is_empty();
        big_button(c, hits, w - 28 - big_width(s), y_end, s, if ok { Action::Setup(Su::Restore) } else { Action::Nothing }, ok);
    }
    c.fill(RAIL, y_end - 12, w - RAIL, 1, C_BORDER());
    let bw = big_button(c, hits, x, y_end, t("Indietro", "Back"), Action::Setup(Su::Copies(false)), false) + 14;
    c.text(x + bw, y_end + 11, &gfx::fit(Font::Ui, &st.error, maxw - bw - 120), C_ERR());
}

fn draw_disks(c: &mut Canvas, hits: &mut Vec<Hit>, st: &Setup, x: i32, mut y: i32, maxw: i32) {
    let all = install::targets();
    if all.is_empty() {
        sentence(c, hits, x, y, maxw, &[(t("Non vedo dischi su cui installare. In una macchina virtuale aggiungi un disco di almeno 8 GB; su un portatile controlla nel BIOS che i dischi siano in modalità AHCI e non RAID.", "No disk to install on. In a virtual machine add a disk of at least 8 GB; on a laptop check in the BIOS that disks are in AHCI mode and not RAID."), None)], C_WARN());
        return;
    }
    if let Some(v) = &st.old {
        c.round_rect(x, y, maxw, 62, 10, C_TITLE_OFF());
        let label = t("Aggiorna", "Update");
        let bw = big_width(label);
        let text = if v == install::VERSION {
            tf!("C'è già Wolmuti OS {}: puoi rimetterlo a nuovo tenendo documenti, impostazioni e utenti.", "Wolmuti OS {} is already here: you can refresh it and keep documents, settings and users.", v)
        } else {
            tf!("C'è già Wolmuti OS {}: puoi portarlo alla {} tenendo documenti, impostazioni e utenti.", "Wolmuti OS {} is already here: you can bring it to {} and keep documents, settings and users.", v, install::VERSION)
        };
        paragraph(c, x + 14, y + 12, maxw - bw - 40, &text);
        big_button(c, hits, x + maxw - bw - 12, y + 12, label, Action::Setup(Su::Upgrade), true);
        y += 74;
    }
    if all.len() > 1 {
        let mut bx = x;
        bx += big_button(c, hits, bx, y, t("Un disco", "One disk"), Action::Setup(Su::Group(false)), !st.group) + 8;
        big_button(c, hits, bx, y, t("Più dischi insieme (RAID)", "Several disks together (RAID)"), Action::Setup(Su::Group(true)), st.group);
        y += 50;
    }
    // Due colonne se i dischi sono tanti.
    let cols = if all.len() > 3 { 2 } else { 1 };
    let cw = (maxw - (cols - 1) * 10) / cols;
    for (i, d) in all.iter().take(8).enumerate() {
        let (dx, dy) = (x + i as i32 % cols * (cw + 10), y + i as i32 / cols * 54);
        let on = st.picked.contains(&d.id);
        choice(c, hits, (dx, dy, cw, 46), on, Action::Setup(Su::Disk(d.id)));
        if st.group {
            tick(c, dx + 13, dy + 14, on);
        } else {
            c.icon(Icon::Disk, dx + 11, dy + 11, if on { settings::accent() } else { C_DIM() });
        }
        c.write(Font::Bold, dx + 46, dy + 6, &gfx::fit(Font::Bold, &if all.len() > 1 { tf!("{}. {}", "{}. {}", i + 1, name(d)) } else { name(d) }, cw - 60), C_TEXT());
        c.write(Font::Small, dx + 46, dy + 26, &format!("{}, {}", human(d.sectors * 512), d.bus_name()), C_DIM());
    }
    y += (all.len().min(8) as i32 + cols - 1) / cols * 54 + 8;
    if !st.group {
        return;
    }
    let each = drives(&st.picked).iter().map(|d| d.sectors * 512).min().unwrap_or(0);
    let lw = (maxw - 20) / 3;
    for (i, (l, name, text)) in [
        (1u8, t("Copia (RAID 1)", "Mirror (RAID 1)"), t("Se un disco si rompe non perdi nulla.", "If a disk breaks you lose nothing.")),
        (0, t("Veloce (RAID 0)", "Fast (RAID 0)"), t("Spazio sommato, ma un disco rotto porta via tutto.", "Space adds up, but one broken disk takes everything.")),
        (10, t("Entrambi (RAID 10)", "Both (RAID 10)"), t("Copie e velocità, con almeno 4 dischi.", "Copies and speed, with at least 4 disks.")),
    ].into_iter().enumerate() {
        let bx = x + i as i32 * (lw + 10);
        choice(c, hits, (bx, y, lw, 132), st.level == l, Action::Setup(Su::Level(l)));
        c.write(Font::Bold, bx + 12, y + 10, name, C_TEXT());
        let e = paragraph_in(c, bx + 12, y + 31, lw - 20, text, C_DIM());
        if raid::fits(l, st.picked.len()) {
            c.text(bx + 12, (y + 104).max(e), &tf!("Spazio: {}", "Space: {}", human(raid::capacity(l, st.picked.len(), each))), if st.level == l { settings::accent() } else { C_DIM() });
        }
    }
}

fn paragraph(c: &mut Canvas, x: i32, y: i32, w: i32, s: &str) -> i32 {
    paragraph_in(c, x, y, w, s, C_TEXT())
}
fn paragraph_in(c: &mut Canvas, x: i32, y: i32, w: i32, s: &str, color: u32) -> i32 {
    dialogo::paragraphs(c, x, y, w, s, color)
}

fn draw_space(c: &mut Canvas, hits: &mut Vec<Hit>, st: &Setup, x: i32, mut y: i32, maxw: i32) {
    let l = drives(&st.picked);
    let Some(d) = l.first() else { return };
    let cw = (maxw - 12) / 2;
    let can = !st.group && st.gpt && *install::UEFI.lock();
    choice(c, hits, (x, y, cw, 86), !st.beside, Action::Setup(Su::Beside(false)));
    c.write(Font::Bold, x + 14, y + 11, if st.group { t("Usa tutti i dischi scelti", "Use all the chosen disks") } else { t("Usa tutto il disco", "Use the whole disk") }, C_TEXT());
    paragraph_in(c, x + 14, y + 33, cw - 28, t("Cancella ciò che contiene. È la scelta più semplice.", "Erases what it contains. The simplest choice."), C_DIM());
    let bx = x + cw + 12;
    choice(c, hits, (bx, y, cw, 86), st.beside, if can { Action::Setup(Su::Beside(true)) } else { Action::Nothing });
    c.write(Font::Bold, bx + 14, y + 11, t("Scegli le partizioni", "Choose the partitions"), if can { C_TEXT() } else { C_DIM() });
    let why = if can {
        t("Tieni gli altri sistemi e usa uno spazio libero.", "Keep other systems and use a free space.")
    } else if st.group {
        t("Con il RAID si usano dischi interi.", "RAID uses whole disks.")
    } else if !*install::UEFI.lock() {
        t("Serve l'avvio UEFI: ora il computer usa il BIOS.", "Needs UEFI startup: this computer now uses the BIOS.")
    } else {
        t("Il disco è vuoto o senza tabella GPT.", "The disk is empty or has no GPT table.")
    };
    paragraph_in(c, bx + 14, y + 33, cw - 28, why, C_DIM());
    y += 100;
    if st.beside {
        let rows = st.rows();
        c.write(Font::Small, x, y, &tf!("{}, {}. Windows si restringe prima da Gestione disco di Windows.", "{}, {}. Shrink Windows first from its own Disk Management.", name(d), human(d.sectors * 512)), C_DIM());
        y += 20;
        for r in rows.iter().skip(st.top).take(ROWS) {
            match r {
                Row::Part(i) => {
                    let p = &st.parts[*i];
                    let kind = block::describe(&p.guid);
                    let label = if p.name.is_empty() || ["Basic data partition", "EFI system partition", "Microsoft reserved partition"].contains(&p.name.as_str()) { t(kind.0, kind.1).into() } else { format!("{} ({})", t(kind.0, kind.1), p.name) };
                    c.round_rect(x, y, maxw, 32, 7, C_TITLE_OFF());
                    c.text(x + 12, y + 8, &gfx::fit(Font::Ui, &label, maxw - 230), C_TEXT());
                    c.text(x + maxw - 210, y + 8, &human(p.count * 512), C_DIM());
                    let s = t("Elimina", "Delete");
                    button(c, hits, x + maxw - text_width(s) - 28, y + 3, s, Action::Setup(Su::Part(*i)), false);
                }
                Row::Free(at, n) => {
                    let on = st.gap == Some(*at);
                    c.round_rect(x, y, maxw, 32, 7, if on { settings::accent() } else { C_BORDER() });
                    c.round_rect(x + 1, y + 1, maxw - 2, 30, 6, C_PANEL());
                    c.text(x + 12, y + 8, t("Spazio libero", "Free space"), C_OK());
                    c.text(x + maxw - 210, y + 8, &human(n * 512), C_DIM());
                    let s = if on { t("Scelto", "Chosen") } else { t("Installa qui", "Install here") };
                    if *n * 512 >= 2 * GIB {
                        button(c, hits, x + maxw - text_width(s) - 28, y + 3, s, Action::Setup(Su::Gap(*at)), on);
                    }
                }
            }
            y += 36;
        }
        if rows.len() > ROWS {
            button(c, hits, x, y, t("Altre…", "More…"), Action::Setup(Su::More), false);
        }
        if !st.remove.is_empty() {
            let s = tf!("Da eliminare: {}. Rimetti", "To delete: {}. Restore", st.remove.len());
            button(c, hits, x + maxw - text_width(&s) - 20, y, &s, Action::Setup(Su::Part(usize::MAX)), false);
        }
        y += 34;
    }
    if st.beside && st.gap.is_none() {
        return;
    }
    let Ok((sys, data)) = st.plan().sizes() else { return };
    // Barra con le due parti e i pulsanti per spostare il confine.
    let bar = maxw - 84;
    c.round_rect(x, y, bar, 26, 7, C_OK());
    let sw = ((bar as u64 * sys / (sys + data).max(1)) as i32).clamp(14, bar - 14);
    c.round_rect(x, y, sw, 26, 7, settings::accent());
    c.fill(x + sw - 7, y, 7, 26, settings::accent());
    for (k, s) in ["-", "+"].iter().enumerate() {
        let px = x + bar + 12 + k as i32 * 38;
        c.round_rect(px, y - 2, 32, 30, 7, C_BORDER());
        c.write(Font::Bold, px + 16 - gfx::width(Font::Bold, s) / 2, y + 5, s, C_TEXT());
        hits.push(Hit { x: px, y: y - 2, w: 32, h: 30, a: Action::Setup(Su::System(k == 1)) });
    }
    y += 36;
    c.text(x, y, &tf!("Sistema e programmi: {}", "System and programs: {}", human(sys)), settings::accent());
    let s = tf!("Documenti: {}", "Documents: {}", human(data));
    c.text(x + bar - text_width(&s), y, &s, C_OK());
    if !st.beside {
        paragraph_in(c, x, y + 28, maxw, t("I documenti stanno in una parte exFAT, che si legge anche da Windows, Mac e Linux.", "Documents live in an exFAT part that Windows, Mac and Linux can read too."), C_DIM());
    }
}

fn draw_user(c: &mut Canvas, hits: &mut Vec<Hit>, st: &Setup, x: i32, y: i32, maxw: i32) {
    let top = y;
    // Due colonne: a sinistra l'utente, a destra la cifratura del disco.
    let (full, maxw) = (maxw, if maxw >= 520 { (maxw - 28) / 2 } else { maxw });
    let mut y = paragraph_in(c, x, y, maxw, t("È il primo utente e amministra il computer. Altri utenti si aggiungono poi dal Pannello di controllo.", "This is the first user and manages the computer. Add other users later from the Control panel."), C_DIM()) + 12;
    let labels = [t("Nome", "Name"), t("Password (facoltativa)", "Password (optional)"), t("Ripeti la password", "Repeat the password")];
    for (i, l) in labels.iter().enumerate() {
        c.write(Font::Small, x, y, l, C_DIM());
        textbox(c, hits, x, y + 18, maxw, &st.user[i], i > 0, i == st.focus, Action::Setup(Su::Field(i)));
        y += 62;
    }
    let text = if st.user[1].is_empty() { t("Senza password il computer si apre da solo all'avvio.", "Without a password the computer opens by itself at startup.") } else { t("La password verrà chiesta a ogni avvio. Non c'è modo di recuperarla.", "The password will be asked at every start. It cannot be recovered.") };
    paragraph_in(c, x, y, maxw, text, C_DIM());
    if full < 520 {
        return;
    }
    let x = x + maxw + 28;
    let mut y = top;
    tick(c, x, y, st.seal);
    c.write(Font::Bold, x + 28, y, t("Cifra tutto il disco", "Encrypt the whole disk"), C_TEXT());
    hits.push(Hit { x: x - 4, y: y - 4, w: maxw, h: 26, a: Action::Setup(Su::Seal) });
    y += 30;
    if !st.seal {
        paragraph_in(c, x, y, maxw, t("Per un portatile che può essere perso o rubato: senza la password del disco nessuno legge programmi e documenti. La password si scrive a ogni avvio.", "For a laptop that may be lost or stolen: without the disk password nobody can read programs and documents. You type the password at every start."), C_DIM());
        return;
    }
    for (i, l) in [t("Password del disco (almeno 8 caratteri)", "Disk password (at least 8 characters)"), t("Ripeti la password del disco", "Repeat the disk password")].iter().enumerate() {
        c.write(Font::Small, x, y, l, C_DIM());
        textbox(c, hits, x, y + 18, maxw, &st.user[3 + i], true, 3 + i == st.focus, Action::Setup(Su::Field(3 + i)));
        y += 62;
    }
    paragraph_in(c, x, y, maxw, t("Alla fine ricevi un codice di recupero da scrivere su carta: se dimentichi la password e perdi il codice, i dati sono persi per sempre. Un po' più lento sui computer vecchi.", "At the end you get a recovery code to write down on paper: if you forget the password and lose the code, the data is lost for ever. A little slower on old computers."), C_WARN());
}

fn draw_summary(c: &mut Canvas, hits: &mut Vec<Hit>, st: &Setup, x: i32, mut y: i32, maxw: i32) {
    let p = st.plan();
    let mut row = |c: &mut Canvas, k: &str, v: &str| {
        c.text(x, y, k, C_DIM());
        c.text(x + 150, y, &gfx::fit(Font::Ui, v, maxw - 150), C_TEXT());
        y += 25;
    };
    if let Some(l) = p.level {
        row(c, "RAID", &tf!("livello {} su {} dischi", "level {} on {} disks", l, p.disks.len()));
    }
    for d in p.disks.iter().take(4) {
        row(c, t("Disco", "Disk"), &format!("{}, {}", name(d), human(d.sectors * 512)));
    }
    if p.disks.len() > 4 {
        row(c, "", &tf!("e altri {}", "and {} more", p.disks.len() - 4));
    }
    if let Ok((sys, data)) = p.sizes() {
        row(c, t("Spazio", "Space"), &tf!("sistema {}, documenti {}", "system {}, documents {}", human(sys), human(data)));
    }
    if let Some((n, pw)) = &p.user {
        row(c, t("Utente", "User"), &format!("{n}, {}", if pw.is_empty() { t("senza password", "no password") } else { t("con password", "with a password") }));
    }
    if p.seal.is_some() {
        row(c, t("Cifratura", "Encryption"), t("tutto il disco, password a ogni avvio", "whole disk, password at every start"));
    }
    y += 6;
    let lost: Vec<String> = st.remove.iter().filter_map(|i| st.parts.get(*i)).map(|g| { let k = block::describe(&g.guid); format!("{} ({})", if g.name.is_empty() { t(k.0, k.1) } else if g.name == block::NAMES[1] { "Wolmuti OS" } else { &g.name }, human(g.count * 512)) }).collect();
    let warn = match &p.place {
        Place::Whole if p.disks.len() > 1 => t("Tutto il contenuto di questi dischi verrà cancellato, compresi gli altri sistemi e i loro documenti.", "Everything on these disks will be erased, including other systems and their documents.").into(),
        Place::Whole => String::from(t("Tutto il contenuto del disco verrà cancellato, compresi gli altri sistemi e i loro documenti.", "Everything on the disk will be erased, including other systems and their documents.")),
        _ if lost.is_empty() => t("Le partizioni che ci sono già non vengono toccate. Fai comunque una copia dei documenti importanti.", "The existing partitions are not touched. Back up important documents anyway.").into(),
        _ => tf!("Verranno cancellate: {}. Le altre partizioni non vengono toccate; fai comunque una copia dei documenti importanti.", "These will be erased: {}. The other partitions are not touched; back up important documents anyway.", lost.join(", ")),
    };
    y = paragraph_in(c, x, y, maxw, &warn, C_WARN()) + 12;
    tick(c, x, y, st.accepted);
    let e = sentence(c, hits, x + 28, y, maxw - 28, &[(t("Ho capito. Accetto che questa versione beta è solo per studio e test, senza garanzia, e può perdere dati.", "I understand. I accept that this beta version is for study and testing only, without warranty, and may lose data."), None), (t("Avviso legale", "Legal notice"), Some(Action::Page("about:avviso")))], C_TEXT());
    hits.insert(0, Hit { x: x - 4, y: y - 4, w: maxw, h: 24, a: Action::Setup(Su::Accept) });
    hits.insert(0, Hit { x: x - 4, y: y - 4, w: 30, h: (e - y).max(26), a: Action::Setup(Su::Accept) });
}

fn draw_progress(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, maxw: i32) {
    let Some((text, pct)) = install::progress_text() else { return };
    let col = if pct == 0 { C_ERR() } else if pct == 100 { C_OK() } else { C_TEXT() };
    let y = paragraph_in(c, x, y, maxw, &text, col) + 14;
    if pct == 0 {
        big_button(c, hits, x, y, t("Torna indietro", "Go back"), Action::Setup(Su::Back), true);
    } else if pct == 100 {
        let mut y = y;
        // Disco cifrato: il codice di recupero si vede solo adesso.
        if let Some(code) = install::INSTALLER.lock().recovery.clone() {
            y = paragraph_in(c, x, y, maxw, t("Codice di recupero del disco cifrato. Scrivilo su carta adesso e tienilo lontano dal computer: apre il disco se dimentichi la password, e non verrà più mostrato.", "Recovery code of the encrypted disk. Write it down on paper now and keep it away from the computer: it opens the disk if you forget the password, and it will not be shown again."), C_WARN()) + 10;
            c.round_rect(x, y, maxw.min(520), 46, 10, C_SIDE());
            c.write(Font::Title, x + 16, y + 10, &code, C_TEXT());
            y += 62;
        }
        let e = paragraph_in(c, x, y, maxw, t("Al riavvio trovi il tuo utente e la scrivania come l'hai lasciata.", "After restarting you find your user and the desktop as you left it."), C_DIM());
        big_button(c, hits, x, e + 14, t("Riavvia ora", "Restart now"), Action::Reboot, true);
    } else {
        c.round_rect(x, y, maxw, 12, 6, C_BORDER());
        c.round_rect(x, y, (maxw * pct as i32 / 100).max(12), 12, 6, settings::accent());
        c.text(x, y + 26, &format!("{pct}%"), C_DIM());
        paragraph_in(c, x, y + 62, maxw, t("Non spegnere il computer. Intanto puoi continuare a usare le altre finestre.", "Do not turn off the computer. Meanwhile you can keep using the other windows."), C_DIM());
    }
}

impl Gui {
    pub(super) fn setup_open(&mut self) {
        if !install::working() {
            self.setup = Setup::new();
        }
        self.show(Kind::Setup);
    }

    pub(super) fn setup_act(&mut self, a: Su) {
        let s = &mut self.setup;
        s.error.clear();
        match a {
            Su::Group(on) => {
                s.group = on;
                if !on {
                    s.picked.truncate(1);
                }
                s.read_disk();
            }
            Su::Disk(id) => {
                if !s.group {
                    s.picked = alloc::vec![id];
                } else if let Some(i) = s.picked.iter().position(|k| *k == id) {
                    s.picked.remove(i);
                } else {
                    s.picked.push(id);
                }
                s.read_disk();
            }
            Su::Level(l) => s.level = l,
            Su::Beside(on) => (s.beside, s.system) = (on, None),
            Su::Part(usize::MAX) => (s.remove, s.gap, s.top) = (Vec::new(), None, 0),
            Su::Part(i) => {
                s.remove.push(i);
                (s.gap, s.system) = (None, None);
            }
            Su::Gap(at) => (s.gap, s.system) = (Some(at), None),
            Su::More => s.top = if s.top + ROWS < s.rows().len() { s.top + ROWS } else { 0 },
            Su::System(more) => {
                if let Ok((sys, data)) = s.plan().sizes() {
                    let step = ((sys + data) / GIB / 20).max(1);
                    let now = sys.div_ceil(GIB);
                    let top = ((sys + data) / GIB).saturating_sub(1).max(1);
                    s.system = Some(if more { (now + step).min(top) } else { now.saturating_sub(step).max(2.min(top)) });
                }
            }
            Su::Field(i) => s.focus = i,
            Su::Seal => {
                s.seal = !s.seal;
                s.focus = if s.seal { 3 } else { 0 };
                (s.user[3], s.user[4]) = (String::new(), String::new());
            }
            Su::Accept => s.accepted = !s.accepted,
            Su::Copies(on) => {
                s.copies = on.then(|| crate::intera::points(&crate::intera::places(&self.files.cwd)));
                (s.copy, s.accepted) = (0, false);
                s.secret.clear();
            }
            Su::Copy(i) => (s.copy, s.secret) = (i, String::new()),
            Su::CopyPassword => {}
            Su::Restore => {
                let r = match (s.copies.as_ref().and_then(|l| l.get(s.copy)), drives(&s.picked).first()) {
                    (Some(p), Some(d)) => crate::intera::restore(p, &s.secret, d).map(|_| install::start_restore(d)),
                    _ => Err(String::from("disco assente")),
                };
                s.secret.clear();
                s.error = r.err().map(|e| err(&e)).unwrap_or_default();
            }
            Su::Back if install::working() => {
                install::reset();
                s.page = 0;
                s.read_disk();
            }
            Su::Back => s.page = s.page.saturating_sub(1),
            Su::Next => match s.missing() {
                Err(e) => s.error = e,
                Ok(()) if s.page == 3 => install::start(s.plan()),
                Ok(()) => {
                    s.page += 1;
                    (s.focus, s.accepted) = (0, false);
                }
            },
            Su::Upgrade => {
                if let Some(id) = s.picked.first() {
                    install::choose(*id);
                }
                install::start_upgrade();
            }
            Su::Repair(id) => {
                let r = install::targets().iter().find(|d| d.id == id).ok_or(String::from("disco assente")).and_then(install::repair);
                self.panel.message = match r {
                    Ok(()) => (t("Disco aggiunto: copio i dati mentre usi il computer.", "Disk added: data is copied while you use the computer.").into(), C_OK()),
                    Err(e) => (err(&e), C_ERR()),
                };
                self.panel.confirm = false;
                self.stale(Kind::Panel);
            }
        }
        self.stale(Kind::Setup);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn setup_key(&mut self, key: &DecodedKey) -> bool {
        if let (false, Some(l)) = (install::working(), &self.setup.copies) {
            if !l.get(self.setup.copy).is_some_and(|p| p.locked) {
                return false;
            }
            if let DecodedKey::Unicode(c) = key {
                type_in(&mut self.setup.secret, *c, 120);
            }
            self.stale(Kind::Setup);
            return true;
        }
        if install::working() || self.setup.page != 2 {
            return false;
        }
        let s = &mut self.setup;
        s.error.clear();
        match key {
            DecodedKey::Unicode('\t') => s.focus = (s.focus + 1) % if s.seal { 5 } else { 3 },
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => {
                if s.focus < if s.seal { 4 } else { 2 } {
                    s.focus += 1;
                } else {
                    self.setup_act(Su::Next);
                }
            }
            DecodedKey::Unicode(c) => type_in(&mut s.user[s.focus], *c, if s.focus == 0 { 32 } else { 120 }),
            _ => {}
        }
        self.stale(Kind::Setup);
        true
    }
}
