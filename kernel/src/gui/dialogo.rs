//! Finestre di dialogo del sistema, schermata d'ingresso e invio dei feedback.

use super::*;
use crate::gfx::{Font, width};
use crate::guardia::{self, Ask as Guard};
use crate::launch::{Program, Remove};
use crate::lingua::t;
use crate::servizi::{self, Feedback, Job};
use crate::utenti;

// ---------------- dialoghi ----------------

pub enum What {
    /// Domanda della guardia: si risponde con il numero del pulsante.
    Guard(u64),
    NewUser,
    Password(u32),
    RenameUser(u32),
    RemoveUser(u32),
    Admin,
    Logout,
    Uninstall(Program),
    Address,
    ClockServer,
    Printer,
    NetPassword(u32),
    /// Password della copia dell'intero computer.
    CopyPassword,
    DiskPassword,
    /// Rete senza fili, con il nome in esadecimale.
    Wifi(String),
    BlueNumber,
    /// Un disco da cancellare o partizionare.
    Disk(usize, crate::dischi::Op),
    /// Cartella da condividere.
    Share(String),
    /// Nuovo nome per questo file.
    Rename(String),
    /// Cifrare i documenti: password, poi il codice da ricopiare.
    Vault,
    VaultCode(String),
    VaultOff,
    /// Controllo dei genitori per questo utente.
    Limits(u32),
    VpnFile,
    /// Riporta il sistema come nuovo, dopo la parola di conferma.
    Fresh,
    /// Togliere un programma dello Store: il secondo pulsante toglie anche le sue impostazioni.
    ShopRemove(String),
    MoveIn,
    /// Scrive la chiavetta di installazione su questo disco.
    Stick(usize),
    WallPorts,
    RemotePassword,
    /// Solo da leggere.
    Info,
}

pub struct Field {
    label: String,
    text: String,
    secret: bool,
}

pub struct Dialog {
    what: What,
    title: String,
    text: String,
    fields: Vec<Field>,
    focus: usize,
    /// Il testo della casella e' tutto scelto: il primo carattere lo sostituisce.
    pub fresh: bool,
    /// Il primo e' quello principale, l'ultimo annulla.
    pub buttons: Vec<String>,
    error: String,
    /// Chiede un permesso.
    permit: bool,
}

const DIALOG_W: i32 = 480;

impl Dialog {
    pub fn new(what: What, title: &str, text: &str) -> Dialog {
        Dialog { what, title: title.into(), text: text.into(), fields: Vec::new(), focus: 0, fresh: false, buttons: Vec::new(), error: String::new(), permit: false }
    }
    /// In risalto Annulla: Invio non cancella un disco per sbaglio.
    pub fn careful(mut self) -> Dialog {
        self.permit = true;
        self
    }
    pub fn field(&mut self, label: &str, text: &str, secret: bool) {
        self.fields.push(Field { label: label.into(), text: text.into(), secret });
    }
    fn value(&self, i: usize) -> &str {
        self.fields.get(i).map(|f| f.text.trim()).unwrap_or("")
    }
    /// Altezza necessaria: il testo va a capo come quando si disegna.
    fn height(&self) -> i32 {
        let mut c = Canvas::new(DIALOG_W as usize, 1, 0);
        let y = if self.text.is_empty() { 20 } else { paragraphs(&mut c, 24, 20, DIALOG_W - 48, &self.text, 0) };
        y + self.fields.len() as i32 * 54 + 80
    }
}

/// Testo con a capo automatici; ogni riga del testo e' un paragrafo.
pub fn paragraphs(c: &mut Canvas, x: i32, mut y: i32, w: i32, text: &str, color: u32) -> i32 {
    for p in text.split('\n') {
        y = sentence(c, &mut Vec::new(), x, y, w, &[(p, None)], color);
    }
    y
}

/// Casella di testo con il cursore.
pub(super) fn textbox(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, w: i32, text: &str, secret: bool, focus: bool, a: Action) {
    c.round_rect(x, y, w, 28, 6, if focus { settings::accent() } else { C_BORDER() });
    c.round_rect(x + 1, y + 1, w - 2, 26, 5, C_SIDE());
    let stars: String = text.chars().map(|_| '•').collect();
    let s = gfx::fit_tail(if secret { &stars } else { text }, w - 24);
    let e = c.text(x + 9, y + 6, s, C_TEXT());
    if focus {
        c.fill(x + 10 + e, y + 5, 1, 18, C_TEXT());
    }
    hits.push(Hit { x, y, w, h: 28, a });
}

pub(super) fn type_in(text: &mut String, c: char, max: usize) {
    if c == '\u{8}' || c == '\u{7f}' {
        text.pop();
    } else if !c.is_control() && text.chars().count() < max {
        text.push(c);
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, d: Option<&Dialog>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let Some(d) = d else { return };
    let mut y = 20;
    if !d.text.is_empty() {
        y = paragraphs(c, 24, y, w - 48, &d.text, C_TEXT());
    }
    for (i, f) in d.fields.iter().enumerate() {
        c.write(Font::Small, 24, y, &f.label, C_DIM());
        textbox(c, hits, 24, y + 17, w - 48, &f.text, f.secret, i == d.focus, Action::DlgField(i));
        if d.fresh && i == d.focus {
            let s = if f.secret { f.text.chars().map(|_| '•').collect() } else { f.text.clone() };
            c.fill_alpha(33, y + 21, text_width(gfx::fit_tail(&s, w - 72)), 20, settings::accent(), 90);
        }
        y += 54;
    }
    if !d.error.is_empty() {
        c.text(24, y, &gfx::fit(Font::Ui, &d.error, w - 48), C_ERR());
    }
    // Pulsanti da destra, il principale per primo a sinistra.
    let total: i32 = d.buttons.iter().map(|b| text_width(b) + 28).sum();
    let mut x = w - 24 - total + 8;
    // In risalto la scelta prudente: per un permesso e' l'ultima (Nega), altrove la prima.
    let strong = if d.permit { d.buttons.len() - 1 } else { 0 };
    for (i, b) in d.buttons.iter().enumerate() {
        x += button(c, hits, x, h - 44, b, Action::DlgButton(i), i == strong) + 8;
    }
}

/// Testo e pulsanti di una domanda della guardia.
fn guard_dialog(r: &guardia::Request) -> Dialog {
    let app = &r.app;
    let (title, text, buttons): (String, String, Vec<String>) = match &r.ask {
        Guard::Permit(k) => {
            let p = guardia::PERMITS[*k];
            let text = if *k == guardia::INTERNET {
                tf!("{app} vuole collegarsi a internet o alla rete.", "{app} wants to connect to the internet or the network.")
            } else {
                tf!("{app} vuole leggere e cambiare: {}.", "{app} wants to read and change: {}.", t(p.0, p.1))
            };
            (
                t("Permesso", "Permission").into(),
                format!("{text}\n{}", t("Puoi cambiare idea nel pannello, alla voce Permessi.", "You can change your mind in the control panel, under Permissions.")),
                [t("Consenti", "Allow"), t("Solo questa volta", "Just this once"), t("Nega", "Deny")].map(String::from).to_vec(),
            )
        }
        Guard::Mass(n) => (
            t("Programma fermato", "Program stopped").into(),
            tf!(
                "{app} ha cambiato {} documenti in meno di un minuto. È il comportamento dei ransomware, che rendono illeggibili i file.\nSe non lo hai chiesto tu, chiudi il programma: le copie dei documenti sono nel pannello, alla voce Protezione.",
                "{app} changed {} documents in less than a minute. This is what ransomware does to make files unreadable.\nIf you did not ask for it, close the program: copies of the documents are in the control panel, under Protection.", n
            ),
            [t("Chiudi il programma", "Close the program"), t("È normale, continua", "It is fine, continue")].map(String::from).to_vec(),
        ),
        Guard::Free(title, text, b) => (title.clone(), text.clone(), b.clone()),
    };
    let mut d = Dialog::new(What::Guard(r.id), &title, &text);
    d.buttons = buttons;
    d.permit = matches!(r.ask, Guard::Permit(_));
    d
}

impl Gui {
    pub(super) fn dialog_open(&mut self, d: Dialog) {
        let i = self.index_of(Kind::Dialog);
        let (sw, sh) = (self.fb.w as i32, self.fb.h as i32);
        let w = &mut self.windows[i];
        (w.cw, w.ch) = (DIALOG_W, d.height().min(sh - 80));
        w.content = Canvas::new(w.cw as usize, w.ch as usize, C_PANEL());
        (w.x, w.y) = ((sw - w.cw) / 2, ((sh - w.ch) / 2 - 40).max(TOPBAR + 6));
        w.title = d.title.clone();
        self.dialog = Some(d);
        self.show(Kind::Dialog);
    }

    fn dialog_close(&mut self) {
        self.dialog = None;
        let i = self.index_of(Kind::Dialog);
        self.windows[i].visible = false;
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    /// Chiusa dalla croce o con Esc: vale il pulsante che non concede nulla.
    pub(super) fn dialog_cancel(&mut self) {
        let last = self.dialog.as_ref().map(|d| match d.what {
            What::Guard(_) if !d.permit => 0,
            _ => d.buttons.len().saturating_sub(1),
        });
        if let Some(i) = last {
            self.dialog_button(i);
        }
    }

    /// Mostra le domande dei programmi, una alla volta.
    pub(super) fn guard_questions(&mut self) {
        match &self.dialog {
            Some(Dialog { what: What::Guard(id), .. }) if !guardia::pending(*id) => self.dialog_close(),
            Some(_) => {}
            None if self.login.is_none() => {
                if let Some(d) = guardia::next(guard_dialog) {
                    self.dialog_open(d);
                }
            }
            None => {}
        }
    }

    pub(super) fn dialog_focus(&mut self, i: usize) {
        if let Some(d) = &mut self.dialog {
            d.focus = i;
        }
        self.stale(Kind::Dialog);
    }

    pub(super) fn dialog_key(&mut self, key: &DecodedKey) {
        let Some(d) = &mut self.dialog else { return };
        let n = d.fields.len();
        match key {
            DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => return self.dialog_cancel(),
            DecodedKey::Unicode('\t') if n > 0 => {
                d.focus = (d.focus + 1) % n;
                crate::parla::say(&d.fields[d.focus].label);
            }
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => {
                // Invio non concede mai un permesso: serve un clic.
                if d.focus + 1 < n {
                    d.focus += 1;
                } else if !matches!(d.what, What::Guard(_) | What::Disk(..)) {
                    return self.dialog_button(0);
                }
            }
            DecodedKey::Unicode('\u{1}') if n > 0 => d.fresh = true,
            DecodedKey::RawKey(KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::Home | KeyCode::End) => d.fresh = false,
            DecodedKey::Unicode(c) if n > 0 => {
                if core::mem::take(&mut d.fresh) {
                    d.fields[d.focus].text.clear();
                }
                type_in(&mut d.fields[d.focus].text, *c, 120);
            }
            _ => {}
        }
        self.stale(Kind::Dialog);
    }

    pub(super) fn dialog_button(&mut self, i: usize) {
        let Some(mut d) = self.dialog.take() else { return };
        if let What::Guard(id) = d.what {
            guardia::answer(id, i as u8);
            return self.dialog_close();
        }
        let second = i == 1 && d.buttons.len() == 3 && matches!(d.what, What::ShopRemove(_) | What::Uninstall(_));
        if i > 0 && !second {
            return self.dialog_close();
        }
        // Un errore lascia la finestra aperta con la spiegazione.
        let twice = |d: &Dialog, a: usize| if d.fields[a].text == d.fields[a + 1].text { Ok(()) } else { Err(String::from(t("Le due password sono diverse.", "The two passwords are different."))) };
        let r: Result<(), String> = (|| {
            match &d.what {
                What::NewUser => {
                    if d.value(0).is_empty() {
                        return Err(t("Scrivi un nome.", "Type a name.").into());
                    }
                    twice(&d, 1)?;
                    servizi::push(Job::AddUser(d.value(0).into(), d.fields[1].text.clone(), false));
                }
                What::Password(id) => {
                    twice(&d, 0)?;
                    servizi::push(Job::Password(*id, d.fields[0].text.clone()));
                }
                What::Vault => servizi::push(Job::VaultStart(d.fields[0].text.clone())),
                What::VaultCode(c) => {
                    let last = c.rsplit('-').next().unwrap_or("");
                    if !d.value(0).eq_ignore_ascii_case(last) {
                        return Err(t("Non è l'ultimo gruppo del codice.", "That is not the last group of the code.").into());
                    }
                    servizi::push(Job::VaultGo);
                }
                What::VaultOff => servizi::push(Job::VaultOff(d.fields[0].text.clone())),
                What::RenameUser(id) => {
                    let r = utenti::rename(*id, d.value(0));
                    if let Err(e) = r {
                        return Err(err(e));
                    }
                    self.panel_say(r, t("Nome cambiato.", "Name changed."));
                }
                What::VpnFile => {
                    let text = vfs::with(|v| v.read(d.value(0))).map_err(|e| err(e))?;
                    if text.len() > 8192 {
                        return Err(t("Questo non è un file di WireGuard.", "This is not a WireGuard file.").into());
                    }
                    crate::vpn::stop();
                    let c = crate::vpn::import(&String::from_utf8_lossy(&text))?;
                    self.panel_say(Ok(()), &tf!("File importato: server {}. Ora puoi accendere la VPN.", "File imported: server {}. You can now turn the VPN on.", c.host));
                }
                What::RemotePassword => {
                    if crate::lontano::set_password(d.value(0)).is_err() {
                        return Err(t("Servono esattamente otto caratteri: lettere senza accenti, cifre e segni.", "Exactly eight characters are needed: unaccented letters, digits and signs.").into());
                    }
                    self.panel_say(Ok(()), t("Password cambiata.", "Password changed."));
                }
                What::Stick(id) => {
                    let source = String::from(d.value(0).trim());
                    if source.is_empty() && !crate::dischi::installer() {
                        return Err(t("Scrivi dove si trova il file .iso.", "Type where the .iso file is.").into());
                    }
                    self.disks_run(*id, crate::dischi::Op::Stick { source });
                }
                What::MoveIn => {
                    let found = crate::trasloco::find(&self.files.cwd);
                    let n = if found.len() > 1 { d.value(0).trim().parse::<usize>().unwrap_or(0) } else { 1 };
                    let Some(s) = n.checked_sub(1).and_then(|n| found.get(n)) else {
                        return Err(t("Scrivi uno dei numeri dell'elenco.", "Type one of the numbers in the list.").into());
                    };
                    crate::trasloco::start(s).map_err(|e| err(e))?;
                    self.panel.message = (t("Copia cominciata: va avanti da sola, puoi continuare a lavorare.", "Copy started: it goes on by itself, you can keep working.").into(), C_OK());
                    self.stale(Kind::Panel);
                }
                What::Fresh => {
                    if !d.value(0).trim().eq_ignore_ascii_case(t("NUOVO", "NEW")) {
                        return Err(t("Per confermare scrivi NUOVO.", "To confirm type NEW.").into());
                    }
                    crate::nuovo::ask().map_err(|e| err(e))?;
                    self.power = 2;
                }
                What::WallPorts => {
                    if let Err(e) = crate::muro::set_ports(d.value(0)) {
                        return Err(err(e));
                    }
                    self.panel_say(Ok(()), t("Porte salvate.", "Ports saved."));
                }
                What::Limits(id) => {
                    let net = !matches!(d.value(2).to_lowercase().as_str(), "no" | "n" | "non" | "não" | "nao" | "0");
                    if let Err(e) = crate::genitori::set(*id, d.value(0), d.value(1), net) {
                        return Err(e);
                    }
                    self.panel_say(Ok(()), t("Limiti salvati.", "Limits saved."));
                }
                What::RemoveUser(id) => {
                    let r = utenti::remove(*id);
                    self.panel_say(r, t("Utente eliminato.", "User deleted."));
                }
                What::Admin => servizi::push(Job::BecomeAdmin(d.fields[0].text.clone())),
                What::Logout => servizi::push(Job::Logout),
                What::Uninstall(p) => {
                    self.panel.message = (tf!("Tolgo {}…", "Removing {}…", p.name), C_DIM());
                    match &p.remove {
                        Remove::Shop(id) if second => crate::negozio::push(crate::negozio::Op::Remove(id.clone(), true)),
                        _ => servizi::push(Job::Remove(p.clone())),
                    }
                }
                What::ShopRemove(id) => crate::negozio::push(crate::negozio::Op::Remove(id.clone(), second)),
                What::Address => {
                    // La maschera si puo' scrivere anche come numero di bit.
                    let bits = d.value(1).parse::<core::net::Ipv4Addr>().ok().map(u32::from).filter(|m| m.leading_ones() + m.trailing_zeros() >= 32).map(|m| m.leading_ones());
                    let bits = bits.or_else(|| d.value(1).trim_start_matches('/').parse().ok()).unwrap_or(0);
                    let s = format!("{}/{bits} {} {}", d.value(0), d.value(2), d.value(3));
                    if net::parse_address(&s).is_none() {
                        return Err(t("Indirizzi non validi: controlla i numeri.", "Invalid addresses: check the numbers.").into());
                    }
                    SETTINGS.lock().address = s.trim().into();
                    net::set_address(&s);
                    self.save_settings();
                }
                What::Printer => {
                    self.panel.message = (t("Chiedo alla stampante…", "Asking the printer…").into(), C_DIM());
                    servizi::push(Job::AddPrinter(d.value(0).into()));
                }
                What::ClockServer => {
                    SETTINGS.lock().clock_server = d.value(0).into();
                    self.save_settings();
                    if !d.value(0).is_empty() {
                        servizi::push(Job::Clock);
                    }
                }
                What::Wifi(raw) => {
                    let p = &d.fields[0].text;
                    if !(8..=63).contains(&p.len()) {
                        return Err(t("La password di una rete ha da 8 a 63 caratteri.", "A network password has 8 to 63 characters.").into());
                    }
                    crate::schede::join(raw, p);
                }
                What::BlueNumber => {
                    if d.value(0).trim().parse::<u32>().is_err() {
                        return Err(t("Scrivi solo le cifre.", "Type digits only.").into());
                    }
                    crate::dente::legame::answer(true, d.value(0));
                }
                What::CopyPassword => {
                    twice(&d, 0)?;
                    crate::intera::set_password(&d.fields[0].text).map_err(err)?;
                    self.panel_say(Ok(()), t("Salvato: la prossima copia ricomincia da capo.", "Saved: the next copy starts from the beginning."));
                }
                What::DiskPassword => {
                    twice(&d, 1)?;
                    crate::serratura::change(&crate::install::sealed_parts(), &d.fields[0].text, &d.fields[1].text).map_err(err)?;
                    self.panel_say(Ok(()), t("Password del disco cambiata. Il codice di recupero resta lo stesso.", "Disk password changed. The recovery code stays the same."));
                }
                What::NetPassword(id) => {
                    twice(&d, 0)?;
                    let r = crate::condividi::set_key(*id, &d.fields[0].text);
                    if let Err(e) = r {
                        return Err(err(e));
                    }
                    self.panel_say(r, if d.fields[0].text.is_empty() { t("Password di rete tolta.", "Network password removed.") } else { t("Password di rete salvata.", "Network password saved.") });
                }
                What::Share(p) => {
                    crate::condividi::share(p, d.value(0)).map_err(err)?;
                    self.panel_section(pannello::SHARES);
                    self.show(Kind::Panel);
                    self.panel_say(Ok(()), t("Cartella condivisa. Ora scegli chi può entrare.", "Folder shared. Now choose who can open it."));
                }
                What::Disk(id, op) => self.disks_run(*id, op.clone()),
                What::Rename(p) => self.rename_at(p, d.value(0)).map_err(err)?,
                What::Guard(_) | What::Info => {}
            }
            Ok(())
        })();
        match r {
            Ok(_) => self.dialog_close(),
            Err(e) => {
                crate::parla::say(&e);
                d.error = e;
                self.dialog = Some(d);
                self.stale(Kind::Dialog);
            }
        }
        self.stale(Kind::Panel);
        DIRTY.store(true, Ordering::Release);
    }

    /// Il codice di recupero: si va avanti solo dopo averne ricopiato un pezzo.
    pub(super) fn vault_code(&mut self, c: String) {
        let mut d = Dialog::new(
            What::VaultCode(c.clone()),
            t("Codice di recupero", "Recovery code"),
            &tf!("Scrivi questo codice su un foglio e conservalo lontano dal computer. Se dimentichi la password è l'unico modo per riavere i documenti: nessuno, nemmeno noi, può aprirli senza.\n \n{c}\n \nQuando continui, i programmi si chiudono e torni alla schermata d'ingresso.", "Write this code on paper and keep it away from the computer. If you forget the password it is the only way to get the documents back: nobody, not even us, can open them without it.\n \n{c}\n \nWhen you continue, the programs close and you return to the sign-in screen."),
        );
        d.field(t("Ricopia l'ultimo gruppo di cinque caratteri", "Type the last group of five characters"), "", false);
        d.buttons = alloc::vec![t("Cifra i documenti", "Encrypt the documents").into(), t("Annulla", "Cancel").into()];
        self.dialog_open(d);
    }

    /// Da utente normale ad amministratore (con la password, se c'e') e ritorno.
    pub(super) fn toggle_admin(&mut self) {
        let u = utenti::current();
        if vfs::with(|v| v.cred.uid == 0) {
            vfs::with(|v| v.cred = utenti::cred());
        } else if !u.admin {
            self.panel.message = (t("Serve un amministratore.", "An administrator is needed.").into(), C_WARN());
        } else if u.locked() {
            let mut d = Dialog::new(What::Admin, t("Amministratore", "Administrator"), t("Da amministratore puoi cambiare anche i file di sistema. Scrivi la tua password.", "As administrator you can also change system files. Type your password."));
            d.field(t("Password", "Password"), "", true);
            d.buttons = alloc::vec![t("Conferma", "Confirm").into(), t("Annulla", "Cancel").into()];
            self.dialog_open(d);
        } else {
            vfs::with(|v| v.cred = crate::ufs::ROOT_CRED);
        }
        self.files_refresh();
    }
}

// ---------------- ingresso ----------------

pub struct Login {
    /// Utente scelto, o nessuno se ce ne sono molti.
    sel: usize,
    password: String,
    error: String,
    checking: bool,
    /// Che cosa si sta facendo, o un avviso.
    step: String,
}

impl Login {
    pub fn step(&mut self, s: String) {
        (self.checking, self.step) = (true, s);
    }
    pub fn note(&mut self, s: String) {
        self.step = s;
    }

    pub fn new() -> Login {
        let me = utenti::uid();
        Login { sel: utenti::list().iter().position(|u| u.uid == me).unwrap_or(0), password: String::new(), error: String::new(), checking: false, step: String::new() }
    }
    pub fn refused(old: Option<Login>, error: String) -> Login {
        Login { error, step: String::new(), checking: false, password: String::new(), ..old.unwrap_or_else(Login::new) }
    }
}

pub fn draw_login(c: &mut Canvas, hits: &mut Vec<Hit>, back: &Canvas, l: Option<&Login>, session: bool) {
    hits.clear();
    c.px.copy_from_slice(&back.px);
    let Some(l) = l else { return };
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill_alpha(0, 0, w, h, C_SIDE(), 165);
    let d = crate::time::now_local();
    let clock = format!("{:02}:{:02}", d.hour, d.minute);
    c.write(Font::Title, (w - width(Font::Title, &clock)) / 2, 60, &clock, C_TEXT());
    let brand = format!("{} - {}", crate::pagine::BRAND, crate::pagine::tag());
    c.text((w - text_width(&brand)) / 2, h - 44, &brand, C_DIM());
    // A sessione aperta entra solo chi l'ha aperta.
    let me = utenti::uid();
    let users: Vec<_> = utenti::list().into_iter().enumerate().filter(|(_, u)| !session || u.uid == me).collect();
    let n = users.len() as i32;
    let step = 130.min((w - 60) / n.max(1));
    let y = h / 2 - 110;
    let mut x = w / 2 - step * n / 2 + step / 2;
    for (i, u) in &users {
        let on = *i == l.sel;
        if on {
            c.circle(x * 4, y * 4, 41 * 4, 8, settings::accent());
        }
        c.circle(x * 4, y * 4, 36 * 4, 0, pannello::avatar(u.uid));
        let letter: String = u.name.chars().take(1).flat_map(|c| c.to_uppercase()).collect();
        c.write(Font::Title, x - width(Font::Title, &letter) / 2, y - 14, &letter, 0x0B1018);
        let name = gfx::fit(Font::Bold, &u.name, step - 10);
        c.write(Font::Bold, x - width(Font::Bold, &name) / 2, y + 52, &name, if on { C_TEXT() } else { C_DIM() });
        hits.push(Hit { x: x - step / 2, y: y - 44, w: step, h: 120, a: Action::LogUser(*i) });
        x += step;
    }
    let y = y + 96;
    let bx = w / 2 - 130;
    if users.iter().any(|(i, u)| *i == l.sel && u.locked()) {
        textbox(c, hits, bx, y, 260, &l.password, true, true, Action::Nothing);
    }
    let label = if session { t("Sblocca", "Unlock") } else { t("Entra", "Sign in") };
    let bw = big_width(label);
    big_button(c, hits, (w - bw) / 2, y + 42, label, Action::LogOk, true);
    let msg = if !l.error.is_empty() { &l.error } else if !l.step.is_empty() { &l.step } else if l.checking { t("Un momento…", "One moment…") } else { "" };
    for (i, s) in wrap(msg, (w - 60).min(560)).iter().enumerate() {
        c.text((w - text_width(s)) / 2, y + 96 + i as i32 * 20, s, if l.error.is_empty() { C_TEXT() } else { C_ERR() });
    }
    // Chi scrive la password deve sapere con quale tastiera.
    let k = settings::KEYBOARDS[SETTINGS.lock().keyboard];
    button(c, hits, 20, h - 50, &tf!("Tastiera {}", "{} keyboard", t(k.0, k.1)), Action::Keyboard, false);
    let off = t("Spegni", "Shut down");
    button(c, hits, w - text_width(off) - 44, h - 50, off, Action::PowerOff, false);
}

impl Gui {
    pub(super) fn lock(&mut self) {
        self.close_orbita();
        self.menu = None;
        self.term_drag = false;
        term(|c| c.unselect());
        let (w, h) = (self.fb.w, self.fb.h);
        self.login = Some(Login::new());
        let i = self.index_of(Kind::Login);
        self.windows[i].content = Canvas::new(w, h, 0);
        // Le barre che cambiano altezza spostano tutte le finestre: questa copre sempre lo schermo intero.
        (self.windows[i].x, self.windows[i].y) = (0, 0);
        self.app_grab = false;
        self.app_drag = None;
        self.cap = 0;
        self.show(Kind::Login);
    }

    pub(super) fn login_select(&mut self, i: usize) {
        if let Some(l) = &mut self.login {
            (l.sel, l.password, l.error) = (i, String::new(), String::new());
        }
        self.stale(Kind::Login);
        // Senza password basta il clic sul nome.
        if utenti::list().get(i).is_some_and(|u| !u.locked()) {
            self.login_go();
        }
    }

    pub(super) fn login_go(&mut self) {
        if let Some(l) = &mut self.login {
            if let Some(u) = utenti::list().get(l.sel).filter(|_| !l.checking) {
                l.checking = true;
                l.step.clear();
                l.error.clear();
                servizi::push(Job::Login(u.uid, core::mem::take(&mut l.password)));
            }
        }
        self.stale(Kind::Login);
    }

    pub(super) fn login_key(&mut self, key: &DecodedKey) {
        let n = utenti::list().len();
        let Some(l) = &mut self.login else { return };
        match key {
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => return self.login_go(),
            DecodedKey::Unicode('\t') if !self.session => {
                (l.sel, l.password) = ((l.sel + 1) % n.max(1), String::new());
            }
            DecodedKey::Unicode('\u{1b}') => l.password.clear(),
            DecodedKey::Unicode(c) => type_in(&mut l.password, *c, 120),
            _ => {}
        }
        l.error.clear();
        self.stale(Kind::Login);
    }
}

// ---------------- feedback ----------------

// lingue
const KINDS: [(&str, &str, &str); 3] = [("problema", "Un problema", "A problem"), ("feedback", "Un parere", "An opinion"), ("idea", "Un'idea", "An idea")];

pub struct FeedState {
    kind: usize,
    /// Nome, email, messaggio.
    text: [String; 3],
    focus: usize,
    /// Allegare i dati tecnici?
    tech: bool,
    report: String,
    /// Si sta guardando tutto cio' che parte.
    preview: bool,
    /// Riga da cui si legge l'anteprima, righe in tutto e quante se ne vedono.
    from: usize,
    lines: core::cell::Cell<(usize, usize)>,
    /// Il resoconto della prova sul computer, al posto dei dati tecnici.
    trial: Option<String>,
    sending: bool,
    pub failed: Option<Feedback>,
    message: (String, u32),
}

impl FeedState {
    pub fn new() -> FeedState {
        FeedState { kind: 0, text: Default::default(), focus: 2, tech: true, report: String::new(), preview: false, from: 0, lines: Default::default(), trial: None, sending: false, failed: None, message: (String::new(), C_DIM()) }
    }
    fn build(&self) -> Feedback {
        let [name, mail, message] = self.text.each_ref().map(|s| String::from(s.trim()));
        let mut text = format!("Tipo: {}\nNome: {}\nEmail: {}\n\n{}\n", KINDS[self.kind].0, if name.is_empty() { "-" } else { &name }, if mail.is_empty() { "-" } else { &mail }, message);
        if self.tech {
            text += &format!("\n----- SISTEMA -----\n{}", self.trial.as_ref().unwrap_or(&self.report));
        }
        Feedback { kind: KINDS[self.kind].0, name, mail, message, text }
    }
}

/// Spezza il testo in righe larghe al massimo `w`.
pub(super) fn wrap(text: &str, w: i32) -> Vec<String> {
    let mut out = Vec::new();
    for p in text.split('\n') {
        let mut line = String::new();
        for word in p.split_inclusive(' ') {
            if !line.is_empty() && text_width(&line) + text_width(word.trim_end()) > w {
                out.push(core::mem::take(&mut line));
            }
            line.push_str(word);
            // Lo spazio in fondo non conta: se no finirebbe da solo all'inizio della riga dopo.
            while text_width(line.trim_end()) > w && line.chars().count() > 1 {
                let mut rest = String::new();
                while text_width(&line) > w {
                    rest.insert(0, line.pop().unwrap());
                }
                out.push(core::mem::replace(&mut line, rest));
            }
        }
        out.push(line);
    }
    out
}

pub fn draw_feedback(c: &mut Canvas, hits: &mut Vec<Hit>, st: &FeedState) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let x = 24;
    let maxw = w - 48;
    if st.preview {
        c.write(Font::Bold, x, 18, t("Ecco tutto ciò che viene inviato a wolmuti", "This is everything that is sent to wolmuti"), settings::accent());
        c.round_rect(x, 46, maxw, h - 110, 6, C_SIDE());
        let lines = wrap(&st.build().text, maxw - 36);
        let fit = ((h - 110 - 16) / 18).max(1) as usize;
        st.lines.set((lines.len(), fit));
        for (i, l) in lines.iter().skip(st.from).take(fit).enumerate() {
            c.text(x + 12, 56 + i as i32 * 18, l, C_TEXT());
        }
        if lines.len() > fit {
            let (track, total) = (h - 122, lines.len() as i32);
            let bar = (track * fit as i32 / total).max(24);
            c.round_rect(x + maxw - 10, 52 + (track - bar) * st.from as i32 / (total - fit as i32).max(1), 4, bar, 2, C_BORDER());
        }
        let bx = x + button(c, hits, x, h - 44, t("Torna indietro", "Go back"), Action::FbPreview, st.trial.is_none()) + 8;
        if st.trial.is_some() {
            let bx = bx + button(c, hits, bx, h - 44, t("Invia", "Send"), Action::FbSend, true) + 8;
            let bx = bx + button(c, hits, bx, h - 44, t("Salva in un file", "Save to a file"), Action::FbSave, false) + 12;
            c.write(Font::Small, bx, h - 38, &gfx::fit(Font::Small, &st.message.0, x + maxw - bx), st.message.1);
        }
        return;
    }
    let mut bx = x;
    for (i, k) in KINDS.iter().enumerate() {
        bx += button(c, hits, bx, 18, t(k.1, k.2), Action::FbKind(i), i == st.kind) + 8;
    }
    let half = (maxw - 12) / 2;
    for (i, label) in [t("Nome (facoltativo)", "Name (optional)"), t("Email per ricevere risposta (facoltativa)", "Email to get an answer (optional)")].iter().enumerate() {
        let fx = x + i as i32 * (half + 12);
        c.write(Font::Small, fx, 58, label, C_DIM());
        textbox(c, hits, fx, 75, half, &st.text[i], false, st.focus == i, Action::FbField(i));
    }
    c.write(Font::Small, x, 114, t("Messaggio", "Message"), C_DIM());
    let bh = h - 131 - 118 - 56;
    c.round_rect(x, 131, maxw, bh, 6, if st.focus == 2 { settings::accent() } else { C_BORDER() });
    c.round_rect(x + 1, 132, maxw - 2, bh - 2, 5, C_SIDE());
    hits.push(Hit { x, y: 131, w: maxw, h: bh, a: Action::FbField(2) });
    let lines = wrap(&st.text[2], maxw - 24);
    let room = ((bh - 14) / 18).max(1) as usize;
    let skip = lines.len().saturating_sub(room);
    let mut end = (x + 11, 138);
    for (i, l) in lines.iter().skip(skip).enumerate() {
        let y = 138 + i as i32 * 18;
        end = (x + 12 + c.text(x + 11, y, l, C_TEXT()), y);
    }
    if st.focus == 2 {
        c.fill(end.0, end.1, 1, 17, C_TEXT());
    }
    let y = h - 162;
    c.round_rect(x, y, 20, 20, 5, C_BORDER());
    c.round_rect(x + 1, y + 1, 18, 18, 4, if st.tech { settings::accent() } else { C_SIDE() });
    c.text(x + 30, y + 2, t("Aggiungi i dati tecnici (versione, memoria, schede: nessun documento)", "Add technical data (version, memory, cards: no documents)"), C_TEXT());
    hits.push(Hit { x, y: y - 4, w: maxw, h: 28, a: Action::FbTech });
    let privacy = t(
        "Privacy: il messaggio arriva a wolmuti (support@wolmuti.com) attraverso il sito wolmuti.com e serve solo a risponderti e a migliorare il sistema. Nome ed email sono facoltativi; per farli cancellare scrivi allo stesso indirizzo.",
        "Privacy: the message goes to wolmuti (support@wolmuti.com) through the wolmuti.com website and is used only to answer you and improve the system. Name and email are optional; to have them deleted, write to the same address.",
    );
    for (i, l) in wrap(privacy, maxw * 100 / 90).iter().take(3).enumerate() {
        c.write(Font::Small, x, h - 132 + i as i32 * 15, l, C_DIM());
    }
    c.text(x, h - 74, &gfx::fit(Font::Ui, &st.message.0, maxw), st.message.1);
    let mut bx = x + button(c, hits, x, h - 44, t("Invia", "Send"), Action::FbSend, true) + 8;
    bx += button(c, hits, bx, h - 44, t("Vedi cosa si invia", "See what is sent"), Action::FbPreview, false) + 8;
    if st.failed.is_some() {
        button(c, hits, bx, h - 44, t("Salva in un file", "Save to a file"), Action::FbSave, false);
    }
}

impl Gui {
    pub(super) fn feedback_open(&mut self) {
        if self.feed.report.is_empty() {
            self.jobs.report = true;
        }
    }

    /// Il resoconto della prova: si apre gia' in anteprima, cosi' chi lo manda lo rilegge.
    pub(super) fn feedback_trial(&mut self, text: String, model: &str) {
        let f = &mut self.feed;
        if f.sending {
            return;
        }
        (f.kind, f.tech, f.preview, f.from, f.failed) = (1, true, true, 0, None);
        f.message.0.clear();
        if f.text[2].trim().is_empty() || f.trial.is_some() {
            f.text[2] = tf!("Prova sul computer: {}", "Computer check: {}", if model.is_empty() { "?" } else { model });
        }
        f.trial = Some(text);
        self.show(Kind::Feedback);
    }

    /// Un problema controllato da Wolmuti AI: anche questo si apre in anteprima, e parte solo con Invia.
    /// Quello che uno stava gia' scrivendo resta sopra.
    pub(super) fn feedback_solution(&mut self, text: String, tech: String) {
        let f = &mut self.feed;
        if f.sending {
            return;
        }
        (f.kind, f.tech, f.preview, f.from, f.failed) = (0, true, true, 0, None);
        f.message.0.clear();
        let draft = f.text[2].trim();
        f.text[2] = if f.trial.is_some() || draft.is_empty() { text } else { format!("{draft}\n\n{text}") };
        f.trial = Some(tech);
        self.show(Kind::Feedback);
    }

    pub(super) fn feedback_scroll(&mut self, n: i32) {
        let f = &mut self.feed;
        let (all, fit) = f.lines.get();
        if f.preview {
            f.from = (f.from as i32 + n).clamp(0, all.saturating_sub(fit) as i32) as usize;
            self.stale(Kind::Feedback);
            DIRTY.store(true, Ordering::Release);
        }
    }

    pub(super) fn feedback_report(&mut self, r: String) {
        self.feed.report = r;
        self.stale(Kind::Feedback);
    }

    pub(super) fn feedback_act(&mut self, a: Action) {
        let f = &mut self.feed;
        match a {
            Action::FbKind(i) => f.kind = i,
            Action::FbField(i) => f.focus = i,
            Action::FbTech => f.tech = !f.tech,
            Action::FbPreview => (f.preview, f.from) = (!f.preview, 0),
            Action::FbSend if !f.sending => {
                let b = f.build();
                if b.message.chars().count() < 5 {
                    f.message = (t("Scrivi almeno qualche parola.", "Write at least a few words.").into(), C_WARN());
                } else if !b.mail.is_empty() && (!b.mail.contains('@') || b.mail.contains(' ')) {
                    f.message = (t("L'indirizzo email non è valido.", "The email address is not valid.").into(), C_WARN());
                } else {
                    (f.sending, f.failed) = (true, None);
                    f.message = (t("Invio…", "Sending…").into(), C_DIM());
                    servizi::push(Job::Feedback(b));
                }
            }
            Action::FbSave => {
                if let Some(b) = f.failed.take().or_else(|| f.trial.is_some().then(|| f.build())) {
                    f.message = match servizi::save_feedback(&b) {
                        // Dalla chiavetta i documenti stanno in memoria.
                        Ok(_) if !vfs::with(|v| v.installed) => (t("Salvato in Documenti: copialo su un'altra chiavetta.", "Saved in Documents: copy it to another USB stick.").into(), C_OK()),
                        Ok(p) => (tf!("Salvato in {p}: puoi spedirlo a support@wolmuti.com.", "Saved in {p}: you can email it to support@wolmuti.com."), C_OK()),
                        Err(e) => (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR()),
                    };
                }
            }
            _ => {}
        }
        self.stale(Kind::Feedback);
    }

    pub(super) fn feedback_done(&mut self, r: Result<(), String>) {
        let f = &mut self.feed;
        f.sending = false;
        match r {
            Ok(_) => {
                f.text[2].clear();
                f.failed = None;
                f.trial = None;
                f.preview = false;
                f.message = (t("Inviato. Grazie!", "Sent. Thank you!").into(), C_OK());
            }
            Err(e) => {
                f.failed = Some(f.build());
                f.message = (tf!("Non inviato: {e}. Il messaggio resta qui.", "Not sent: {e}. Your message is still here."), C_ERR());
            }
        }
        self.stale(Kind::Feedback);
    }

    pub(super) fn feedback_key(&mut self, key: &DecodedKey) {
        let f = &mut self.feed;
        if f.preview {
            let page = f.lines.get().1 as i32;
            match key {
                DecodedKey::RawKey(KeyCode::ArrowDown) => self.feedback_scroll(1),
                DecodedKey::RawKey(KeyCode::ArrowUp) => self.feedback_scroll(-1),
                DecodedKey::RawKey(KeyCode::PageDown) => self.feedback_scroll(page),
                DecodedKey::RawKey(KeyCode::PageUp) => self.feedback_scroll(-page),
                _ => {}
            }
            return;
        }
        match key {
            DecodedKey::Unicode('\t') => f.focus = (f.focus + 1) % 3,
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => {
                if f.focus == 2 {
                    f.text[2].push('\n');
                } else {
                    f.focus += 1;
                }
            }
            DecodedKey::Unicode(c) => type_in(&mut f.text[f.focus], *c, if f.focus == 2 { 9000 } else { 120 }),
            _ => {}
        }
        self.stale(Kind::Feedback);
    }
}
