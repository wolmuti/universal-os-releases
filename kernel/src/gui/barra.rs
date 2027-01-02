//! La barra del titolo delle finestre del sistema: i menu File, Modifica, Visualizza e Finestra, e i
//! pulsanti per ridurle, ingrandirle e chiuderle come quelle dei programmi.

use super::tasto::{Item, choice, item, line};
use super::*;
use crate::gfx::Icon;
use crate::lingua::t;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ba {
    Min,
    Max,
    Close,
    Center,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    File,
    Edit,
    View,
    Go,
    Window,
    Help,
}

/// Queste si adattano a qualunque misura.
pub fn wide(k: Kind) -> bool {
    matches!(k, Kind::Files | Kind::Browser | Kind::Shop | Kind::Notes | Kind::Processes | Kind::Terminal | Kind::Panel)
}

fn voices(k: Kind) -> &'static [Voice] {
    use Voice::*;
    match k {
        Kind::Files => &[File, Edit, View, Go, Window, Help],
        Kind::Notes => &[File, Edit, Window, Help],
        Kind::Terminal => &[File, Edit, View, Window, Help],
        Kind::Browser => &[File, Edit, View, Go, Window, Help],
        Kind::Shop => &[File, Go, Window, Help],
        Kind::Calc => &[Edit, Window, Help],
        Kind::Calendar | Kind::Panel => &[Go, Window, Help],
        Kind::Clock | Kind::Weather | Kind::Memo | Kind::Voice | Kind::Keys | Kind::Phone => &[Window, Help],
        Kind::Processes => &[View, Window, Help],
        Kind::Assistant | Kind::Devices => &[File, Window, Help],
        Kind::Dialog | Kind::Login | Kind::App | Kind::Orbita | Kind::Net | Kind::Energy | Kind::Notices | Kind::Emoji | Kind::Hello | Kind::Install => &[],
        _ => &[Window, Help],
    }
}

fn label(v: Voice) -> &'static str {
    match v {
        Voice::File => t("File", "File"),
        Voice::Edit => t("Modifica", "Edit"),
        Voice::View => t("Visualizza", "View"),
        Voice::Go => t("Vai", "Go"),
        Voice::Window => t("Finestra", "Window"),
        Voice::Help => t("Aiuto", "Help"),
    }
}

/// Le voci con il loro posto, dal bordo della finestra. Se non ci stanno tutte, niente voci a meta'.
pub fn places(win: &Window) -> Vec<(Voice, &'static str, i32, i32)> {
    let mut x = 18 + width(Font::Bold, &win.title) + 22;
    let end = win.w() - 82;
    let mut out = Vec::new();
    for &v in voices(win.kind) {
        let s = label(v);
        let w = text_width(s) + 18;
        if x + w > end {
            break;
        }
        out.push((v, s, x, w));
        x += w;
    }
    out
}

impl Gui {
    /// Clic sulla barra del titolo: apre il menu sotto il puntatore, se c'e'.
    pub(super) fn bar_press(&mut self, i: usize) -> bool {
        let w = &self.windows[i];
        if w.is_app() || !w.frame() {
            return false;
        }
        let (wx, wy) = (w.x, w.y);
        let Some((v, _, x, _)) = places(w).into_iter().find(|p| (wx + p.2..wx + p.2 + p.3).contains(&self.mx)) else { return false };
        let l = self.bar_items(i, v);
        self.menu_open(l);
        self.menu_put(wx + x, wy + TITLE);
        true
    }

    fn bar_items(&mut self, i: usize, v: Voice) -> Vec<Item> {
        use Action::*;
        let k = self.windows[i].kind;
        let mut l = Vec::new();
        let full = !crate::ospite::clipboard().is_empty();
        match (v, k) {
            (Voice::Window, _) => {
                l.push(item(Icon::Exit, t("Riduci", "Minimize"), "", Bar(Ba::Min)));
                if wide(k) {
                    let s = if self.windows[i].old.is_some() { t("Ripristina", "Restore") } else { t("Ingrandisci", "Maximize") };
                    l.push(item(Icon::Grid, s, "", Bar(Ba::Max)));
                }
                l.push(item(Icon::Table, t("Al centro", "Center"), "", Bar(Ba::Center)));
                line(&mut l);
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            (Voice::Help, _) => {
                l.push(item(Icon::Book, t("Guida e video", "Guide and videos"), "", Page(t("about:manuale", "about:manual"))));
                l.push(item(Icon::Spark, "Wolmuti AI", "", Open(Kind::Assistant)));
                line(&mut l);
                l.push(item(Icon::Update, t("Aggiornamenti", "Updates"), "", Open(Kind::Update)));
                l.push(item(Icon::Note, t("Segnala un problema", "Report a problem"), "", Open(Kind::Feedback)));
            }
            (Voice::File, Kind::Files) => {
                l.push(item(Icon::Folder, t("Nuova cartella", "New folder"), "", NewFolder));
                l.push(item(Icon::Note, t("Nuovo documento", "New document"), "", NewFile));
                line(&mut l);
                if !self.files.chosen.is_empty() {
                    l.push(item(Icon::Play, t("Apri", "Open"), t("Invio", "Enter"), FileOpen));
                    if self.files.selected.and_then(|i| self.files.entries.get(i)).is_some_and(|e| !e.is_dir && crate::launch::with(&e.name)) {
                        l.push(item(Icon::Play, t("Apri con…", "Open with…"), "", FileWith));
                    }
                    l.push(item(Icon::Text, t("Rinomina", "Rename"), "F2", Rename));
                    l.push(item(Icon::Trash, t("Elimina", "Delete"), t("Canc", "Del"), Delete));
                    line(&mut l);
                }
                l.push(item(Icon::Terminal, t("Apri il Terminale qui", "Open Terminal here"), "", FileTerminal));
                l.push(item(Icon::Gear, t("Proprietà", "Properties"), "", FileInfo));
                line(&mut l);
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            (Voice::Edit, Kind::Files) => {
                if !self.files.chosen.is_empty() {
                    l.push(item(Icon::Close, t("Taglia", "Cut"), "Ctrl+X", FilePick(true)));
                    l.push(item(Icon::Text, t("Copia", "Copy"), "Ctrl+C", FilePick(false)));
                }
                if !self.files.held.0.is_empty() {
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", FilePaste));
                }
                line(&mut l);
                l.push(item(Icon::Table, t("Seleziona tutto", "Select all"), "Ctrl+A", FileAll));
            }
            (Voice::View, Kind::Files) => {
                l.push(item(Icon::Update, t("Aggiorna", "Refresh"), "F5", FileRefresh));
                l.push(item(Icon::Search, t("Cerca qui", "Search here"), "Ctrl+F", FileFind));
            }
            (Voice::Go, Kind::Files) => {
                l.push(item(Icon::Share, t("Cartella superiore", "Parent folder"), "", Up));
                line(&mut l);
                for (a, b, p) in [("Documenti", "Documents", "/dati/Documenti"), ("Immagini", "Pictures", "/dati/Immagini"), ("Musica", "Music", "/dati/Musica"), ("Scaricati", "Downloads", "/dati/Scaricati")] {
                    l.push(item(Icon::Folder, t(a, b), "", Folder(p)));
                }
                line(&mut l);
                l.push(item(Icon::Trash, t("Cestino", "Trash"), "", Folder(vfs::TRASH)));
            }
            (Voice::File, Kind::Notes) => {
                l.push(item(Icon::Note, t("Nuovo", "New"), "", Note(blocco::No::New)));
                l.push(item(Icon::Folder, t("Apri...", "Open..."), "", Folder("/dati/Documenti")));
                l.push(item(Icon::Disk, t("Salva", "Save"), "Ctrl+S", Note(blocco::No::Save)));
                l.push(item(Icon::Text, t("Cambia nome", "Change name"), "", Note(blocco::No::Name)));
                line(&mut l);
                l.push(item(Icon::Printer, t("Stampa", "Print"), "", Note(blocco::No::Print)));
                line(&mut l);
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            (Voice::Edit, Kind::Notes) => {
                l.push(item(Icon::Restart, t("Annulla", "Undo"), "Ctrl+Z", Note(blocco::No::Undo)));
                line(&mut l);
                l.push(item(Icon::Close, t("Taglia", "Cut"), "Ctrl+X", Note(blocco::No::Cut)));
                l.push(item(Icon::Text, t("Copia", "Copy"), "Ctrl+C", Note(blocco::No::Copy)));
                l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", Note(blocco::No::Paste)));
                line(&mut l);
                l.push(item(Icon::Table, t("Seleziona tutto", "Select all"), "Ctrl+A", Note(blocco::No::All)));
            }
            (Voice::File, Kind::Terminal) => {
                l.push(item(Icon::Update, t("Pulisci", "Clear"), "", TermRun("pulisci")));
                l.push(item(Icon::Text, t("Programmi chiusi da soli", "Programs that closed by themselves"), "", TermRun("errori")));
                l.push(item(Icon::Pulse, t("Gestione attività", "Task manager"), "", Open(Kind::Processes)));
                line(&mut l);
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            (Voice::Edit, Kind::Terminal) => {
                if self.term_chosen() {
                    l.push(item(Icon::Text, t("Copia", "Copy"), "Ctrl+C", TermCopy));
                }
                if full {
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", TextPaste));
                }
                l.push(item(Icon::Table, t("Seleziona tutto", "Select all"), "", TermAll));
            }
            (Voice::View, Kind::Terminal) => {
                l.push(item(Icon::Share, t("Righe precedenti", "Earlier lines"), t("PagSu", "PgUp"), TermView(12)));
                l.push(item(Icon::Share, t("Righe successive", "Later lines"), t("PagGiù", "PgDn"), TermView(-12)));
                l.push(item(Icon::Text, t("Vai in fondo", "Go to the end"), "", TermView(i32::MIN)));
            }
            (Voice::File, Kind::Browser) => {
                l.push(item(Icon::Globe, t("Pagina iniziale", "Home page"), "", BrHome));
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            (Voice::Edit, Kind::Browser) => {
                l.push(item(Icon::Text, t("Copia indirizzo", "Copy address"), "", BrCopy));
                if full {
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", TextPaste));
                }
            }
            (Voice::View, Kind::Browser) => l.push(item(Icon::Update, t("Ricarica", "Reload"), "", BrReload)),
            (Voice::Go, Kind::Browser) => {
                l.push(item(Icon::Share, t("Indietro", "Back"), "", BrBack));
                l.push(choice(t("Pagina iniziale", "Home page"), false, BrHome));
            }
            (Voice::Edit, Kind::Calc) => {
                l.push(item(Icon::Text, t("Copia il risultato", "Copy the result"), "Ctrl+C", CalcKey('\u{3}')));
                if full {
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", CalcKey('\u{16}')));
                }
                line(&mut l);
                l.push(item(Icon::Close, t("Cancella tutto", "Clear all"), "Esc", CalcKey('C')));
            }
            (Voice::Go, Kind::Calendar) => {
                l.push(item(Icon::Table, t("Oggi", "Today"), "", Cal(agenda::Ca::Today)));
                line(&mut l);
                l.push(item(Icon::Share, t("Mese precedente", "Previous month"), "", Cal(agenda::Ca::Month(-1))));
                l.push(item(Icon::Share, t("Mese successivo", "Next month"), "", Cal(agenda::Ca::Month(1))));
            }
            (Voice::Go, Kind::Panel) => l.extend(pannello::SECTIONS.iter().enumerate().map(|(i, s)| item(s.1, t(s.0.0, s.0.1), "", Panel(pannello::Pa::Section(i))))),
            (Voice::File, Kind::Shop) => {
                l.push(item(Icon::Update, t("Aggiorna tutti i programmi", "Update all programs"), "", Shop(negozio::Sh::Upgrade)));
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            (Voice::Go, Kind::Shop) => {
                let g = crate::negozio::GROUPS;
                l.extend(g.iter().enumerate().map(|(i, s)| item(Icon::Bag, t(s.0, s.1), "", Shop(negozio::Sh::Group(i)))));
                line(&mut l);
                l.push(item(Icon::Search, t("Cerca ovunque", "Search all"), "", Shop(negozio::Sh::Group(g.len()))));
            }
            (Voice::View, Kind::Processes) => l.extend(attivita::tabs().into_iter().enumerate().map(|(i, s)| item(s.1, s.0, "", Tasks(attivita::At::Tab(i))))),
            (Voice::File, Kind::Assistant) => {
                l.push(item(Icon::Spark, t("Nuova conversazione", "New conversation"), "", Assistant(assistente::As::New)));
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            (Voice::File, Kind::Devices) => {
                l.push(item(Icon::Update, t("Cerca le periferiche", "Look for devices"), "", Devices(periferiche::Pe::Refresh)));
                l.push(item(Icon::Disk, t("Salva l'elenco", "Save the list"), "", Devices(periferiche::Pe::Save)));
                line(&mut l);
                l.push(item(Icon::Close, t("Chiudi", "Close"), "Alt+F4", Bar(Ba::Close)));
            }
            _ => {}
        }
        l
    }

    pub(super) fn bar_act(&mut self, b: Ba) {
        let Some(i) = self.top().filter(|&i| !self.windows[i].is_app()) else { return };
        match b {
            Ba::Min => {
                self.minimize(i);
                self.sync_focus();
            }
            Ba::Max => self.own_max(i),
            Ba::Close => self.close(i),
            Ba::Center => {
                let (_, top, bottom) = settings::bars();
                let (wi, hi) = (self.fb.w as i32, self.fb.h as i32);
                let w = &mut self.windows[i];
                w.x = ((wi - w.w()) / 2).max(0);
                w.y = ((hi - top - bottom - w.h()) / 2 + top).max(top);
            }
        }
        DIRTY.store(true, Ordering::Release);
    }

    /// Ingrandisce una finestra del sistema, o la rimette com'era.
    pub(super) fn own_max(&mut self, i: usize) {
        if !wide(self.windows[i].kind) {
            return;
        }
        let w = &self.windows[i];
        let now = (w.x, w.y, w.cw, w.ch);
        match self.windows[i].old {
            Some(r) => {
                if self.own_size(i, r) {
                    self.windows[i].old = None;
                }
            }
            None => {
                if self.own_size(i, self.full_rect()) {
                    self.windows[i].old = Some(now);
                }
            }
        }
    }

    fn full_rect(&self) -> (i32, i32, i32, i32) {
        let (left, top, bottom) = settings::bars();
        (left, top, self.fb.w as i32 - left - 2, self.fb.h as i32 - top - bottom - TITLE - 1)
    }

    /// Lo schermo ha cambiato misura: le finestre ingrandite lo seguono.
    pub(super) fn own_fit(&mut self) {
        for i in 0..self.windows.len() {
            if self.windows[i].old.is_some() {
                self.own_size(i, self.full_rect());
            }
        }
    }

    pub(super) fn own_size(&mut self, i: usize, (x, y, cw, ch): (i32, i32, i32, i32)) -> bool {
        if cw < 200 || ch < 120 || crate::memory::heap_free() < (cw * ch * 12) as usize {
            return false;
        }
        let w = &mut self.windows[i];
        let mut c = Canvas::new(cw as usize, ch as usize, C_PANEL());
        if w.kind == Kind::Terminal {
            // La console scrive in questi pixel anche da un altro processore: si cambiano tenendola ferma.
            let mut done = false;
            term(|k| {
                k.rebuffer(c.px.as_mut_ptr() as *mut u8, c.w, c.h, c.w * 4);
                core::mem::swap(&mut w.content, &mut c);
                done = true;
            });
            if !done {
                return false;
            }
        } else {
            w.content = c;
        }
        (w.x, w.y, w.cw, w.ch, w.stale) = (x, y, cw, ch, true);
        if w.kind == Kind::Notes {
            self.note_fit();
        }
        if self.windows[i].kind == Kind::Browser {
            self.act(Action::BrReload);
        }
        DIRTY.store(true, Ordering::Release);
        true
    }
}
