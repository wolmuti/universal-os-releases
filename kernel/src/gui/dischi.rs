//! La finestra Utilita' disco: i dischi collegati, le loro partizioni e che cosa farne.

use super::dialogo::{Dialog, What, textbox, type_in};
use super::*;
use crate::dischi::{self, Format, Map, Op, Piece, Slot};
use crate::gfx::{Font, Icon};
use crate::ide::Drive;
use crate::lingua::t;

pub const SIZE: (i32, i32) = (860, 566);
const LEFT: i32 = 244;
const ROWS: usize = 6;
const GIB: u64 = 1 << 21; // settori

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Di {
    Disk(usize),
    Piece(u64),
    More,
    Open(Task),
    Format(Format),
    Field(usize),
    Go,
    Close,
    Eject,
    /// Chiavetta di installazione.
    Stick,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Task {
    New,
    Format,
    Rename,
    Delete,
    Erase,
    Clear,
}

struct Form {
    task: Task,
    /// Nome e misura in GB.
    text: [String; 2],
    /// La misura proposta: se resta quella si usa tutto lo spazio.
    full: String,
    focus: usize,
    format: Format,
}

#[derive(Default)]
pub struct State {
    disk: Option<usize>,
    map: Map,
    /// Inizio del pezzo scelto.
    sel: Option<u64>,
    form: Option<Form>,
    top: usize,
    busy: bool,
    message: (String, bool),
}

fn name(d: &Drive) -> String {
    let m = d.model.trim();
    if m.is_empty() { String::from(d.bus_name()) } else { m.into() }
}

fn size(sectors: u64) -> String {
    human(sectors * 512)
}

fn title(p: &Piece) -> &str {
    if p.label.trim().is_empty() { if p.slot == Slot::Free || p.vital { &p.what } else { t("Senza nome", "Unnamed") } } else { &p.label }
}

fn color(p: &Piece) -> u32 {
    if p.slot == Slot::Free {
        return C_BORDER();
    }
    if p.locked {
        return 0x8A94A6;
    }
    match p.what.as_str() {
        "exFAT" | "FAT" => settings::fill(),
        "NTFS" => 0xB08CFF,
        "ext4" | "Linux" => 0xFFA94D,
        _ => 0x4CD18C,
    }
}

impl State {
    fn drive(&self) -> Option<Drive> {
        let l = dischi::list();
        l.iter().find(|d| Some(d.id) == self.disk).cloned()
    }
    fn piece(&self) -> Option<&Piece> {
        self.map.pieces.iter().find(|p| Some(p.start) == self.sel)
    }

    /// Rilegge i dischi; la scelta resta, se c'e' ancora.
    pub fn reload(&mut self) {
        let l = dischi::list();
        if !l.iter().any(|d| Some(d.id) == self.disk) {
            // Di solito si apre per una chiavetta: e' anche la scelta meno pericolosa.
            self.disk = l.iter().rev().find(|d| d.usb.is_some()).or(l.first()).map(|d| d.id);
            (self.sel, self.form, self.top) = (None, None, 0);
        }
        self.map = self.drive().map(|d| dischi::map(&d)).unwrap_or_default();
        if self.piece().is_none() {
            (self.sel, self.form) = (self.map.pieces.first().map(|p| p.start), None);
        }
    }
}

/// Un formato da scegliere, con che cosa comporta.
fn choice(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, w: i32, on: bool, (name, text): (&str, &str), a: Action) {
    let e = if on { 2 } else { 1 };
    c.round_rect(x, y, w, 46, 8, if on { settings::accent() } else { C_BORDER() });
    c.round_rect(x + e, y + e, w - 2 * e, 46 - 2 * e, 7, if on { C_TITLE_ON() } else { C_TITLE_OFF() });
    c.write(Font::Bold, x + 12, y + 6, name, C_TEXT());
    c.write(Font::Small, x + 12, y + 26, &gfx::fit(Font::Small, text, w - 24), C_DIM());
    hits.push(Hit { x, y, w, h: 46, a });
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    c.fill(0, 0, LEFT, h, C_SIDE());
    let disks = dischi::list();
    let mut y = 14;
    for (usb, head) in [(false, t("Dischi del computer", "Computer disks")), (true, t("Chiavette e dischi USB", "USB sticks and disks"))] {
        if !disks.iter().any(|d| d.usb.is_some() == usb) {
            continue;
        }
        c.write(Font::Small, 18, y, head, C_DIM());
        y += 22;
        for d in disks.iter().filter(|d| d.usb.is_some() == usb) {
            if y + 48 > h - 30 {
                break;
            }
            let on = Some(d.id) == st.disk;
            if on {
                c.round_rect(8, y, LEFT - 16, 46, 7, C_CHOSEN());
            }
            c.icon(Icon::Disk, 16, y + 11, if on { acc } else { C_DIM() });
            c.text(48, y + 6, &gfx::fit(Font::Ui, &name(d), LEFT - 66), C_TEXT());
            c.write(Font::Small, 48, y + 26, &format!("{}, {}", size(d.sectors), if usb { "USB" } else { d.bus_name() }), C_DIM());
            hits.push(Hit { x: 8, y, w: LEFT - 16, h: 46, a: Action::Disks(Di::Disk(d.id)) });
            y += 50;
        }
        y += 10;
    }
    c.write(Font::Small, 18, h - 26, &format!("{} beta", install::VERSION), C_DIM());

    let (x, maxw) = (LEFT + 26, w - LEFT - 52);
    let Some(d) = st.drive() else {
        c.write(Font::Title, x, 16, t("Utilità disco", "Disk utility"), C_TEXT());
        sentence(c, hits, x, 58, maxw, &[(t("Non c'è nessun disco. Collega una chiavetta: comparirà qui da sola.", "There are no disks. Plug in a USB stick: it will show up here by itself."), None)], C_TEXT());
        return;
    };
    let locked = dischi::locked(&d);
    c.write(Font::Title, x, 14, &gfx::fit(Font::Title, &name(&d), maxw), C_TEXT());
    let table = match st.map.gpt {
        Some(true) => t("tabella GPT", "GPT table"),
        Some(false) => t("tabella MBR", "MBR table"),
        None if st.map.pieces.is_empty() => t("vuoto o non riconosciuto", "empty or not recognised"),
        None => t("senza partizioni", "no partitions"),
    };
    c.text(x, 46, &format!("{}, {}, {table}", size(d.sectors), if d.usb.is_some() { "USB" } else { d.bus_name() }), C_DIM());

    // Il disco in una striscia: larghezze in proporzione, ma nessun pezzo sparisce.
    let total: u64 = st.map.pieces.iter().map(|p| p.count).sum::<u64>().max(1);
    let n = st.map.pieces.len() as i32;
    let spare = (maxw - n * 14).max(0) as u64;
    let mut bx = x;
    c.round_rect(x, 74, maxw, 34, 6, C_FIELD());
    for p in &st.map.pieces {
        let pw = 14 + (spare * (p.count >> 11) / (total >> 11).max(1)) as i32;
        let on = Some(p.start) == st.sel;
        if on {
            c.round_rect(bx, 74, pw - 2, 34, 6, C_TEXT());
        }
        c.round_rect(bx + 2, 76, pw - 6, 30, 5, color(p));
        if pw > 60 && p.slot != Slot::Free {
            c.write(Font::Small, bx + 10, 84, &gfx::fit(Font::Small, title(p), pw - 22), ink());
        }
        hits.push(Hit { x: bx, y: 74, w: pw, h: 34, a: Action::Disks(Di::Piece(p.start)) });
        bx += pw;
    }

    let mut y = 118;
    for p in st.map.pieces.iter().skip(st.top).take(ROWS) {
        let on = Some(p.start) == st.sel;
        if on {
            c.round_rect(x - 8, y, maxw + 16, 30, 6, C_CHOSEN());
        }
        c.round_rect(x, y + 9, 12, 12, 4, color(p));
        let right = size(p.count);
        c.text(x + maxw - text_width(&right), y + 7, &right, C_TEXT());
        c.text(x + 22, y + 7, &gfx::fit(Font::Ui, title(p), maxw / 2 - 30), C_TEXT());
        let what = if p.locked { t("in uso dal sistema", "used by the system") } else if p.slot == Slot::Free || title(p) == p.what { "" } else { &p.what };
        c.text(x + maxw / 2, y + 7, &gfx::fit(Font::Ui, what, maxw / 2 - 90), C_DIM());
        hits.push(Hit { x: x - 8, y, w: maxw + 16, h: 30, a: Action::Disks(Di::Piece(p.start)) });
        y += 32;
    }
    if st.map.pieces.len() > ROWS {
        chip(c, hits, x, y + 4, &tf!("Altre partizioni ({} in tutto)", "More partitions ({} in total)", st.map.pieces.len()), Action::Disks(Di::More));
    }

    let y = 118 + (ROWS as i32) * 32 + 12;
    c.fill(x, y - 8, maxw, 1, C_BORDER());
    match &st.form {
        _ if st.busy => {
            let p = dischi::STICK.load(core::sync::atomic::Ordering::Relaxed);
            let y = sentence(c, hits, x, y + 8, maxw, &[(t("Sto lavorando sul disco. Non staccarlo.", "Working on the disk. Do not unplug it."), None)], C_WARN());
            if p > 0 {
                c.text(x, y + 6, &tf!("Chiavetta di installazione: {}%", "Installation stick: {}%", p.min(100)), C_TEXT());
                c.fill(x, y + 32, maxw, 6, C_BORDER());
                c.fill(x, y + 32, maxw * p.min(100) as i32 / 100, 6, settings::accent());
            }
        }
        Some(f) => form(c, hits, st, f, x, y, maxw),
        None => actions(c, hits, st, &d, locked, x, y, maxw),
    }
    if !st.message.0.is_empty() {
        c.text(x, h - 30, &gfx::fit(Font::Ui, &st.message.0, maxw), if st.message.1 { C_OK() } else { C_ERR() });
    }
}

fn actions(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State, d: &Drive, locked: Option<&str>, x: i32, y: i32, maxw: i32) {
    let mut y = y;
    let open = |k| Action::Disks(Di::Open(k));
    if let Some(p) = st.piece() {
        c.write(Font::Bold, x, y, &gfx::fit(Font::Bold, title(p), maxw), C_TEXT());
        y += 24;
        if p.locked {
            y = sentence(c, hits, x, y, maxw, &[(t("Serve al sistema in uso: non si può cambiare.", "The running system needs it: it cannot be changed."), None)], C_DIM());
        } else if p.slot == Slot::Free {
            button(c, hits, x, y, t("Crea partizione", "Create partition"), open(Task::New), true);
            y += 36;
        } else {
            let mut bx = x;
            if p.writable {
                bx += button(c, hits, bx, y, t("Cambia nome", "Rename"), open(Task::Rename), true) + 8;
            }
            if p.slot != Slot::Logical {
                bx += button(c, hits, bx, y, t("Formatta", "Format"), open(Task::Format), !p.writable) + 8;
            }
            if matches!(p.slot, Slot::Entry(_)) {
                button(c, hits, bx, y, t("Elimina partizione", "Delete partition"), open(Task::Delete), false);
            }
            y += 36;
            if p.slot == Slot::Logical {
                y = sentence(c, hits, x, y, maxw, &[(t("È dentro una partizione estesa: per cambiarla bisogna cancellare tutto il disco.", "It is inside an extended partition: to change it, erase the whole disk."), None)], C_DIM());
            } else if !p.writable && p.what.contains("NTFS") {
                y = sentence(c, hits, x, y, maxw, &[(t("I file si leggono soltanto: Windows non ha chiuso bene questo disco. Avvia Windows, controlla il disco e spegni del tutto (senza ibernazione né avvio rapido).", "Its files are read-only here: Windows did not close this disk properly. Start Windows, check the disk and shut down completely (no hibernation or fast startup)."), None)], C_DIM());
            } else if !p.writable && p.what == "ext4" {
                y = sentence(c, hits, x, y, maxw, &[(t("I file si leggono soltanto. Formattandola potrai anche scriverci, ma perderai il contenuto.", "Its files are read-only here. Formatting lets you write to it, but erases its content."), None)], C_DIM());
            }
        }
    }
    y += 6;
    c.write(Font::Bold, x, y, t("Tutto il disco", "Whole disk"), C_TEXT());
    y += 24;
    if let Some(e) = locked {
        sentence(c, hits, x, y, maxw, &[(e, None)], C_DIM());
        return;
    }
    let mut bx = x + button(c, hits, x, y, t("Cancella e formatta", "Erase and format"), open(Task::Erase), st.map.pieces.is_empty()) + 8;
    bx += button(c, hits, bx, y, if st.map.pieces.is_empty() { t("Prepara senza partizioni", "Prepare with no partitions") } else { t("Togli tutte le partizioni", "Remove all partitions") }, open(Task::Clear), false) + 8;
    if d.usb.is_some() {
        bx += button(c, hits, bx, y, t("Rimuovi in sicurezza", "Remove safely"), Action::Disks(Di::Eject), false) + 8;
        let _ = bx;
        button(c, hits, x, y + 40, t("Chiavetta di installazione…", "Installation stick…"), Action::Disks(Di::Stick), false);
    }
}

fn form(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State, f: &Form, x: i32, y: i32, maxw: i32) {
    let head = match f.task {
        Task::New => t("Nuova partizione", "New partition"),
        Task::Format => t("Formatta la partizione", "Format the partition"),
        Task::Rename => t("Cambia nome", "Rename"),
        _ => t("Cancella e formatta tutto il disco", "Erase and format the whole disk"),
    };
    c.write(Font::Bold, x, y, head, C_TEXT());
    let mut y = y + 26;
    c.write(Font::Small, x, y, t("Nome", "Name"), C_DIM());
    textbox(c, hits, x, y + 16, 220, &f.text[0], false, f.focus == 0, Action::Disks(Di::Field(0)));
    if f.task == Task::New {
        let max = st.piece().map_or(0, |p| p.count);
        c.write(Font::Small, x + 236, y, &tf!("Misura in GB (al massimo {})", "Size in GB (up to {})", size(max)), C_DIM());
        textbox(c, hits, x + 236, y + 16, 120, &f.text[1], false, f.focus == 1, Action::Disks(Di::Field(1)));
    }
    y += 54;
    if f.task != Task::Rename {
        let half = (maxw - 12) / 2;
        choice(c, hits, x, y, half, f.format == Format::ExFat, (t("exFAT (consigliato)", "exFAT (recommended)"), t("Windows, Mac e Linux, file di ogni misura", "Windows, Mac and Linux, files of any size")), Action::Disks(Di::Format(Format::ExFat)));
        choice(c, hits, x + half + 12, y, half, f.format == Format::Fat32, ("FAT32", t("Per autoradio e TV vecchie, file fino a 4 GB", "For car radios and old TVs, files up to 4 GB")), Action::Disks(Di::Format(Format::Fat32)));
        y += 56;
    }
    let go = if f.task == Task::Rename { t("Salva", "Save") } else if f.task == Task::New { t("Crea", "Create") } else { t("Continua", "Continue") };
    let bw = button(c, hits, x, y, go, Action::Disks(Di::Go), true);
    button(c, hits, x + bw + 8, y, t("Annulla", "Cancel"), Action::Disks(Di::Close), false);
}

impl Gui {
    pub(super) fn disks_open(&mut self) {
        self.disks.message.0.clear();
        self.disks.reload();
    }

    /// Un disco e' arrivato o se n'e' andato.
    pub(super) fn disks_changed(&mut self) {
        if self.windows[self.index_of(Kind::Disks)].visible && !self.disks.busy {
            self.disks.reload();
            self.stale(Kind::Disks);
        }
    }

    pub(super) fn disks_done(&mut self, r: Result<String, String>) {
        let s = &mut self.disks;
        s.busy = false;
        s.message = match r {
            Ok(m) => (m, true),
            Err(e) => (e, false),
        };
        s.form = None;
        s.reload();
        self.stale(Kind::Disks);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn disks_run(&mut self, id: usize, op: Op) {
        self.disks.busy = true;
        self.disks.message.0.clear();
        crate::servizi::push(crate::servizi::Job::Disk(id, op));
        self.stale(Kind::Disks);
    }

    /// Che cosa si perde, prima di cancellare.
    fn disks_ask(&mut self, d: &Drive, op: Op, pieces: &[Piece]) {
        let mut text = match &op {
            Op::Erase { .. } | Op::Clear => tf!("Tutto il contenuto di {} ({}) verrà cancellato.", "Everything on {} ({}) will be erased.", name(d), size(d.sectors)),
            _ => tf!("Il contenuto di questa partizione su {} verrà cancellato.", "The content of this partition on {} will be erased.", name(d)),
        };
        let lost: Vec<String> = pieces.iter().filter(|p| p.slot != Slot::Free).take(5).map(|p| format!("{} ({}, {})", title(p), p.what, size(p.count))).collect();
        if !lost.is_empty() {
            text += "\n";
            text += &tf!("Perderai: {}.", "You will lose: {}.", lost.join(", "));
        }
        if pieces.iter().any(|p| p.vital) {
            text += "\n";
            text += t("Attenzione: qui c'è una parte che serve ad avviare un altro sistema. Senza, quel sistema potrebbe non partire più.", "Warning: one of these parts is used to start another system. Without it, that system may no longer start.");
        }
        text += "\n";
        text += t("I file non si potranno recuperare.", "The files cannot be recovered.");
        let go = match op {
            Op::Delete { .. } => t("Elimina", "Delete"),
            Op::Clear => t("Cancella", "Erase"),
            _ => t("Cancella e formatta", "Erase and format"),
        };
        let mut dlg = Dialog::new(What::Disk(d.id, op), t("Conferma", "Confirm"), &text).careful();
        dlg.buttons = alloc::vec![go.into(), t("Annulla", "Cancel").into()];
        self.dialog_open(dlg);
    }

    pub(super) fn disks_act(&mut self, a: Di) {
        if self.disks.busy {
            return;
        }
        let s = &mut self.disks;
        s.message.0.clear();
        let Some(d) = s.drive() else { return };
        match a {
            Di::Disk(id) => {
                (s.disk, s.sel, s.form, s.top) = (Some(id), None, None, 0);
                s.reload();
            }
            Di::Piece(at) => (s.sel, s.form) = (Some(at), None),
            Di::More => s.top = if s.top + ROWS < s.map.pieces.len() { s.top + ROWS } else { 0 },
            Di::Stick => {
                let here = dischi::installer();
                let text = tf!("Tutto il contenuto di {} ({}) verrà cancellato e al suo posto andrà l'installatore di Wolmuti OS, per installarlo su un altro computer. {}", "Everything on {} ({}) will be erased and replaced by the Wolmuti OS installer, to install it on another computer. {}", name(&d), size(d.sectors),
                    if here { t("Lascia vuoto il percorso per copiare l'installatore da cui è partito questo computer, oppure scrivi dove si trova un file .iso.", "Leave the path empty to copy the installer this computer started from, or type where an .iso file is.") } else { t("Scrivi dove si trova il file .iso scaricato da wolmuti.com, per esempio /dati/Scaricati/wolmuti-os.iso.", "Type where the .iso file downloaded from wolmuti.com is, for example /dati/Scaricati/wolmuti-os.iso.") });
                let mut dl = Dialog::new(What::Stick(d.id), t("Chiavetta di installazione", "Installation stick"), &text);
                dl.field(t("File .iso", ".iso file"), if here { "" } else { "/dati/Scaricati/" }, false);
                dl.buttons = alloc::vec![t("Cancella e scrivi", "Erase and write").into(), t("Annulla", "Cancel").into()];
                self.dialog_open(dl);
            }
            Di::Open(k @ (Task::Delete | Task::Clear)) => {
                let one = s.piece().cloned();
                let all = s.map.pieces.clone();
                match (k, one) {
                    (Task::Clear, _) => self.disks_ask(&d, Op::Clear, &all),
                    (_, Some(p)) => self.disks_ask(&d, Op::Delete { start: p.start }, &[p]),
                    _ => {}
                }
            }
            Di::Open(k) => {
                let p = s.piece();
                let old = p.map(|p| p.label.clone()).filter(|l| !l.is_empty());
                let count = p.map_or(0, |p| p.count);
                let full = format!("{}.{}", count / GIB, count % GIB * 10 / GIB);
                let start = match k {
                    Task::New => t("Dati", "Data").into(),
                    _ => old.unwrap_or_else(|| String::from(if d.usb.is_some() { t("Chiavetta", "USB") } else { t("Disco", "Disk") })),
                };
                let format = if p.is_some_and(|p| p.what == "FAT") { Format::Fat32 } else { Format::ExFat };
                s.form = Some(Form { task: k, text: [start, full.clone()], full, focus: 0, format });
            }
            Di::Format(f) => {
                if let Some(x) = &mut s.form {
                    x.format = f;
                }
            }
            Di::Field(i) => {
                if let Some(x) = &mut s.form {
                    x.focus = i;
                }
            }
            Di::Close => s.form = None,
            Di::Go => {
                if let Err(e) = self.disks_go(&d) {
                    self.disks.message = (e, false);
                }
            }
            Di::Eject => {
                let l: Vec<String> = crate::esterni::names_on(d.id);
                let r = match l.first() {
                    Some(n) => crate::esterni::eject(n).map_err(err),
                    None => {
                        crate::ide::stop(&d);
                        Ok(())
                    }
                };
                s.message = match r {
                    Ok(()) => (t("Ora puoi staccarlo.", "You can unplug it now.").into(), true),
                    Err(e) => (e, false),
                };
            }
        }
        self.stale(Kind::Disks);
        DIRTY.store(true, Ordering::Release);
    }

    fn disks_go(&mut self, d: &Drive) -> Result<(), String> {
        let s = &self.disks;
        let Some(f) = &s.form else { return Ok(()) };
        let (name, format) = (String::from(f.text[0].trim()), f.format);
        let p = s.piece().cloned();
        if f.task != Task::Rename || p.as_ref().is_some_and(|p| p.what.contains("exFAT")) {
            dischi::check_name(if f.task == Task::Rename { Format::ExFat } else { format }, &name)?;
        } else {
            dischi::check_name(Format::Fat32, &name)?;
        }
        match (f.task, p) {
            (Task::Rename, Some(p)) => self.disks_run(d.id, Op::Rename { start: p.start, name }),
            (Task::New, Some(p)) => {
                let count = if f.text[1].trim() == f.full { p.count } else { gigas(&f.text[1]).unwrap_or(0) / 2048 * 2048 };
                if count < 16 * 2048 || count > p.count {
                    return Err(tf!("Scrivi una misura fino a {}.", "Type a size up to {}.", size(p.count)));
                }
                self.disks_run(d.id, Op::Create { start: p.start, count, name, format });
            }
            (Task::Format, Some(p)) => self.disks_ask(d, Op::Format { start: p.start, name, format }, &[p]),
            (Task::Erase, _) => {
                let all = self.disks.map.pieces.clone();
                self.disks_ask(d, Op::Erase { name, format }, &all);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn disks_key(&mut self, key: &DecodedKey) -> bool {
        let Some(f) = self.disks.form.as_mut().filter(|_| !self.disks.busy) else { return false };
        self.disks.message.0.clear();
        match key {
            DecodedKey::Unicode('\t') if f.task == Task::New => f.focus = 1 - f.focus,
            DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => self.disks.form = None,
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => self.disks_act(Di::Go),
            DecodedKey::Unicode(c) => type_in(&mut f.text[f.focus], *c, if f.focus == 0 { 11 } else { 8 }),
            _ => {}
        }
        self.stale(Kind::Disks);
        true
    }
}

/// "12", "12.5" o "12,5" GB, in settori.
fn gigas(s: &str) -> Option<u64> {
    let s = s.trim().replace(',', ".");
    let (a, b) = s.split_once('.').unwrap_or((&s, "0"));
    let b = &b[..b.len().min(3)];
    let whole: u64 = if a.is_empty() { 0 } else { a.parse().ok()? };
    let part: u64 = if b.is_empty() { 0 } else { b.parse().ok()? };
    whole.checked_mul(GIB)?.checked_add(part * GIB / 10u64.pow(b.len() as u32))
}
