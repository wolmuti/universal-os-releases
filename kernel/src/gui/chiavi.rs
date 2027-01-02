//! Portachiavi: la finestra. Il lavoro sta in `portachiavi`.

use super::dialogo::{textbox, type_in};
use super::*;
use crate::gfx::{Font, Icon, width};
use crate::lingua::t;
use crate::portachiavi::{self, Entry, Ring};

pub struct State {
    ring: Option<Ring>,
    /// C'e' gia' un portachiavi sul disco?
    made: bool,
    /// Password principale, e la sua ripetizione quando se ne crea uno.
    master: [String; 2],
    /// Nome, utente, password della voce che si scrive.
    form: [String; 3],
    focus: usize,
    edit: Option<usize>,
    find: String,
    /// La voce di cui si vede la password.
    shown: Option<usize>,
    /// La voce che si sta per eliminare.
    doomed: Option<usize>,
    message: (String, u32),
    busy: bool,
    scroll: usize,
    /// Ultimo gesto dell'utente: fermo da cinque minuti, si chiude.
    touched: u64,
    /// Quando togliere dagli appunti la password copiata, e qual e'.
    wipe: Option<(u64, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ky {
    Focus(usize),
    Unlock,
    Lock,
    Save,
    Cancel,
    Invent,
    User(usize),
    Secret(usize),
    Show(usize),
    Edit(usize),
    Remove(usize),
}

pub enum Job {
    Create(String),
    Open(String),
}

pub const SIZE: (i32, i32) = (680, 500);
const ROWS: usize = 7;
const IDLE: u64 = 5 * 60_000;
/// I campi: 0 e 1 password principale, 2 cerca, 3-5 la voce.
const FIND: usize = 2;
const FORM: usize = 3;

impl State {
    pub fn new() -> State {
        State {
            ring: None,
            made: false,
            master: [String::new(), String::new()],
            form: [String::new(), String::new(), String::new()],
            focus: 0,
            edit: None,
            find: String::new(),
            shown: None,
            doomed: None,
            message: (String::new(), C_DIM()),
            busy: false,
            scroll: 0,
            touched: 0,
            wipe: None,
        }
    }

    fn forget(&mut self) {
        for s in self.master.iter_mut().chain(self.form.iter_mut()) {
            // Sicuro: zeri al posto dei byte, e subito dopo la stringa viene svuotata.
            unsafe { s.as_bytes_mut().fill(0) };
            s.clear();
        }
        (self.edit, self.shown, self.doomed, self.scroll) = (None, None, None, 0);
        self.find.clear();
    }

    fn lock(&mut self) {
        self.ring = None;
        self.forget();
        self.focus = 0;
    }

    /// Le voci che corrispondono alla ricerca, con il loro posto vero.
    fn list(&self) -> Vec<(usize, &Entry)> {
        let f = self.find.to_lowercase();
        let Some(r) = &self.ring else { return Vec::new() };
        r.entries.iter().enumerate().filter(|(_, e)| f.is_empty() || e.name.to_lowercase().contains(&f) || e.user.to_lowercase().contains(&f)).collect()
    }

    fn field(&mut self) -> Option<&mut String> {
        match self.focus {
            0 | 1 => Some(&mut self.master[self.focus]),
            FIND => Some(&mut self.find),
            3..=5 => Some(&mut self.form[self.focus - FORM]),
            _ => None,
        }
    }
}

fn small(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, label: &str, a: Ky) -> i32 {
    let w = width(Font::Small, label) + 16;
    c.round_rect(x, y, w, 22, 7, C_TITLE_ON());
    c.write(Font::Small, x + 8, y + 5, label, C_TEXT());
    hits.push(Hit { x, y, w, h: 22, a: Action::Keys(a) });
    w
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let message = if st.busy { (t("Un momento: sto facendo i conti con la password…", "One moment: working on the password…"), C_DIM()) } else { (st.message.0.as_str(), st.message.1) };
    c.write(Font::Small, 24, h - 32, &gfx::fit(Font::Small, message.0, w - 48), message.1);
    let Some(ring) = &st.ring else {
        c.icon_at(Icon::Key, 24, 26, 40, settings::accent());
        c.write(Font::Title, 76, 30, t("Portachiavi", "Keyring"), C_TEXT());
        let lines: &[&str] = if st.made {
            &[t("Scrivi la password principale per aprirlo.", "Type the main password to open it.")]
        } else {
            &[
                t("Qui tieni le password dei tuoi siti e programmi, chiuse con una sola password principale.", "Keep the passwords of your sites and programs here, locked with one main password."),
                t("Sceglila lunga almeno 8 caratteri. Se la dimentichi, le password non si possono recuperare.", "Make it at least 8 characters long. If you forget it, the passwords cannot be recovered."),
            ]
        };
        let mut y = 84;
        for l in lines {
            for row in super::dialogo::wrap(l, w - 48) {
                c.text(24, y, &row, C_DIM());
                y += 22;
            }
        }
        y += 8;
        c.write(Font::Small, 24, y, t("Password principale", "Main password"), C_DIM());
        textbox(c, hits, 24, y + 18, 320, &st.master[0], true, st.focus == 0, Action::Keys(Ky::Focus(0)));
        y += 62;
        if !st.made {
            c.write(Font::Small, 24, y, t("Ancora una volta", "Once more"), C_DIM());
            textbox(c, hits, 24, y + 18, 320, &st.master[1], true, st.focus == 1, Action::Keys(Ky::Focus(1)));
            y += 62;
        }
        button(c, hits, 24, y, if st.made { t("Apri", "Open") } else { t("Crea il portachiavi", "Create the keyring") }, Action::Keys(Ky::Unlock), true);
        return;
    };
    // Aperto: ricerca, elenco, la voce che si scrive.
    c.icon(Icon::Search, 26, 22, C_DIM());
    textbox(c, hits, 52, 16, 300, &st.find, false, st.focus == FIND, Action::Keys(Ky::Focus(FIND)));
    let lock = t("Chiudi il portachiavi", "Lock the keyring");
    button(c, hits, w - 24 - button_width(lock), 16, lock, Action::Keys(Ky::Lock), false);
    let list = st.list();
    if ring.entries.is_empty() {
        c.text(24, 70, t("Ancora nessuna password. Aggiungi la prima qui sotto.", "No passwords yet. Add the first one below."), C_DIM());
    } else if list.is_empty() {
        c.text(24, 70, t("Nessuna voce con questo nome.", "No entry with this name."), C_DIM());
    }
    let skip = st.scroll.min(list.len().saturating_sub(ROWS));
    for (k, (i, e)) in list.iter().skip(skip).take(ROWS).enumerate() {
        let y = 62 + k as i32 * 36;
        c.round_rect(24, y, w - 48, 32, 8, if st.edit == Some(*i) { C_CHOSEN() } else { C_SIDE() });
        let mut x = w - 24 - 8;
        // I pulsanti, da destra.
        if st.doomed == Some(*i) {
            let s = t("Elimina davvero", "Really delete");
            x -= width(Font::Small, s) + 16;
            c.round_rect(x, y + 5, width(Font::Small, s) + 16, 22, 7, C_ERR());
            c.write(Font::Small, x + 8, y + 10, s, 0xFFFFFF);
            hits.push(Hit { x, y: y + 5, w: width(Font::Small, s) + 16, h: 22, a: Action::Keys(Ky::Remove(*i)) });
        } else {
            for (s, a) in [("×", Ky::Remove(*i)), (t("Modifica", "Edit"), Ky::Edit(*i)), (if st.shown == Some(*i) { t("Nascondi", "Hide") } else { t("Mostra", "Show") }, Ky::Show(*i)), (t("Copia password", "Copy password"), Ky::Secret(*i)), (t("Copia utente", "Copy user"), Ky::User(*i))] {
                x -= width(Font::Small, s) + 16;
                small(c, hits, x, y + 5, s, a);
                x -= 6;
            }
        }
        let room = x - 36;
        let nw = c.write(Font::Bold, 36, y + 7, &gfx::fit(Font::Bold, &e.name, room / 2), C_TEXT());
        let (s, col) = if st.shown == Some(*i) { (e.secret.as_str(), settings::accent()) } else { (e.user.as_str(), C_DIM()) };
        c.text(36 + nw + 14, y + 7, &gfx::fit(Font::Ui, s, room - nw - 14), col);
    }
    if list.len() > ROWS {
        let s = tf!("{} voci: gira la rotella", "{} entries: turn the wheel", list.len());
        c.write(Font::Small, w - 24 - width(Font::Small, &s), 62 + ROWS as i32 * 36, &s, C_DIM());
    }
    let y = h - 164;
    c.write(Font::Bold, 24, y, if st.edit.is_some() { t("Modifica la voce", "Edit the entry") } else { t("Nuova voce", "New entry") }, C_TEXT());
    let fw = (w - 48 - 24) / 3;
    for (i, label) in [t("Sito o programma", "Site or program"), t("Nome utente", "User name"), "Password"].into_iter().enumerate() {
        let x = 24 + i as i32 * (fw + 12);
        c.write(Font::Small, x, y + 24, label, C_DIM());
        textbox(c, hits, x, y + 42, fw, &st.form[i], false, st.focus == FORM + i, Action::Keys(Ky::Focus(FORM + i)));
    }
    let mut x = 24;
    x += button(c, hits, x, y + 86, if st.edit.is_some() { t("Salva", "Save") } else { t("Aggiungi", "Add") }, Action::Keys(Ky::Save), true) + 8;
    x += button(c, hits, x, y + 86, t("Inventa una password", "Make up a password"), Action::Keys(Ky::Invent), false) + 8;
    if st.edit.is_some() {
        button(c, hits, x, y + 86, t("Annulla", "Cancel"), Action::Keys(Ky::Cancel), false);
    }
}

impl Gui {
    pub(super) fn keys_opened(&mut self) {
        let st = &mut self.vault;
        st.made = portachiavi::exists();
        st.touched = interrupts::uptime_ms();
        if st.ring.is_none() {
            st.focus = 0;
            st.message = (String::new(), C_DIM());
        }
    }

    pub(super) fn keys_act(&mut self, a: Ky) {
        let now = interrupts::uptime_ms();
        let st = &mut self.vault;
        st.touched = now;
        if a != Ky::Remove(st.doomed.unwrap_or(usize::MAX)) {
            st.doomed = None;
        }
        if st.busy {
            return;
        }
        st.message = (String::new(), C_DIM());
        let copied = |s: &str| (String::from(s), C_OK());
        match a {
            Ky::Focus(i) => st.focus = i,
            Ky::Unlock if st.ring.is_some() => {}
            Ky::Unlock if st.made => {
                if !st.master[0].is_empty() {
                    st.busy = true;
                    self.jobs.keys = Some(Job::Open(st.master[0].clone()));
                }
            }
            Ky::Unlock => {
                if st.master[0].chars().count() < 8 {
                    st.message = (t("La password principale deve avere almeno 8 caratteri.", "The main password needs at least 8 characters.").into(), C_WARN());
                } else if st.master[0] != st.master[1] {
                    st.message = (t("Le due password non sono uguali.", "The two passwords are not the same.").into(), C_WARN());
                } else {
                    st.busy = true;
                    self.jobs.keys = Some(Job::Create(st.master[0].clone()));
                }
            }
            Ky::Lock => {
                st.lock();
                st.message = (t("Portachiavi chiuso.", "Keyring locked.").into(), C_DIM());
            }
            Ky::Cancel => {
                st.edit = None;
                st.form.iter_mut().for_each(|s| s.clear());
            }
            Ky::Invent => {
                st.form[2] = portachiavi::invent();
                st.focus = FORM + 2;
            }
            Ky::Save => {
                let Some(r) = &mut st.ring else { return };
                let e = Entry { name: st.form[0].trim().into(), user: st.form[1].trim().into(), secret: st.form[2].clone() };
                if e.name.is_empty() || e.secret.is_empty() {
                    st.message = (t("Servono almeno il nome e la password.", "At least the name and the password are needed.").into(), C_WARN());
                    return self.stale(Kind::Keys);
                }
                match st.edit.take().filter(|&i| i < r.entries.len()) {
                    Some(i) => r.entries[i] = e,
                    None => r.entries.push(e),
                }
                r.entries.sort_by_key(|e| e.name.to_lowercase());
                st.message = match r.save() {
                    Ok(()) => copied(t("Salvato.", "Saved.")),
                    Err(e) => (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR()),
                };
                st.form.iter_mut().for_each(|s| s.clear());
                st.focus = FORM;
            }
            Ky::User(i) | Ky::Secret(i) | Ky::Show(i) | Ky::Edit(i) | Ky::Remove(i) => {
                let Some(r) = st.ring.as_mut().filter(|r| i < r.entries.len()) else { return };
                match a {
                    Ky::User(_) => {
                        crate::ospite::copy(&r.entries[i].user);
                        st.message = copied(t("Nome utente copiato.", "User name copied."));
                    }
                    Ky::Secret(_) => {
                        crate::ospite::copy(&r.entries[i].secret);
                        st.wipe = Some((now + 30_000, r.entries[i].secret.clone()));
                        st.message = copied(t("Password copiata: fra 30 secondi la tolgo dagli appunti.", "Password copied: I will clear it from the clipboard in 30 seconds."));
                    }
                    Ky::Show(_) => st.shown = if st.shown == Some(i) { None } else { Some(i) },
                    Ky::Edit(_) => {
                        let e = &r.entries[i];
                        st.form = [e.name.clone(), e.user.clone(), e.secret.clone()];
                        (st.edit, st.focus) = (Some(i), FORM);
                    }
                    _ if st.doomed == Some(i) => {
                        r.entries.remove(i);
                        (st.doomed, st.edit, st.shown) = (None, None, None);
                        st.message = match r.save() {
                            Ok(()) => copied(t("Eliminata.", "Deleted.")),
                            Err(e) => (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR()),
                        };
                    }
                    _ => st.doomed = Some(i),
                }
            }
        }
        self.stale(Kind::Keys);
    }

    pub(super) fn keys_done(&mut self, r: Result<Option<Ring>, &'static str>) {
        let st = &mut self.vault;
        st.busy = false;
        match r {
            Ok(Some(ring)) => {
                st.forget();
                (st.ring, st.made, st.focus) = (Some(ring), true, FORM);
                st.message = (String::new(), C_DIM());
            }
            Ok(None) => {
                st.forget();
                st.message = (t("Password principale sbagliata.", "Wrong main password.").into(), C_ERR());
            }
            Err(e) => st.message = (tf!("Non riuscito: {}", "It did not work: {}", err(e)), C_ERR()),
        }
        st.touched = interrupts::uptime_ms();
        self.stale(Kind::Keys);
    }

    pub(super) fn keys_key(&mut self, key: &DecodedKey) {
        let st = &mut self.vault;
        st.touched = interrupts::uptime_ms();
        let open = st.ring.is_some();
        match key {
            DecodedKey::Unicode('\t') => {
                st.focus = match (open, st.made, st.focus) {
                    (false, false, 0) => 1,
                    (false, ..) => 0,
                    (true, _, f) if (FIND..FORM + 2).contains(&f) => f + 1,
                    (true, ..) => FIND,
                }
            }
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => {
                let a = if !open { Ky::Unlock } else if st.focus >= FORM { Ky::Save } else { Ky::Focus(FIND) };
                return self.keys_act(a);
            }
            DecodedKey::Unicode(c) => {
                if let Some(f) = st.field() {
                    type_in(f, *c, 120);
                }
                st.scroll = 0;
            }
            _ => {}
        }
        self.stale(Kind::Keys);
    }

    pub(super) fn keys_scroll(&mut self, by: i32) {
        let n = self.vault.list().len().saturating_sub(ROWS) as i32;
        self.vault.scroll = (self.vault.scroll as i32 + by).clamp(0, n) as usize;
        self.vault.touched = interrupts::uptime_ms();
        self.stale(Kind::Keys);
    }

    /// Una volta al secondo: appunti da pulire, portachiavi da chiudere se nessuno lo usa.
    pub(super) fn keys_tick(&mut self, now: u64) {
        let visible = self.windows[self.index_of(Kind::Keys)].visible;
        let st = &mut self.vault;
        if let Some((_, s)) = st.wipe.take_if(|w| now >= w.0) {
            // Solo se negli appunti c'e' ancora quella password.
            if crate::ospite::clipboard() == s {
                crate::ospite::copy("");
            }
        }
        if st.ring.is_some() && (!visible || now > st.touched + IDLE) {
            st.lock();
            st.message = (t("Portachiavi chiuso.", "Keyring locked.").into(), C_DIM());
            self.stale(Kind::Keys);
        }
    }
}
