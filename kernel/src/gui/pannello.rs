//! Il pannello di controllo: a sinistra le sezioni, a destra le scelte.

use super::*;
use crate::gfx::{Font, Icon, width};
use crate::guardia::{self, Copy};
use crate::launch::{Origin, Program, Remove};
use crate::lingua::t;
use crate::servizi::{self, Job};
use crate::time;
use crate::utenti;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pa {
    Chime,
    Section(usize),
    NewUser,
    Password(u32),
    RenameUser(u32),
    ToggleAdmin(u32),
    /// Accende o spegne l'utente ospite.
    Guest,
    /// Riporta il sistema come nuovo.
    Fresh,
    ShopAuto,
    MoveIn,
    /// Desktop remoto: acceso o spento, password, via chi e' collegato.
    Remote,
    RemotePassword,
    RemoteDrop,
    Vpn(bool),
    VpnFile,
    VpnForget,
    /// Firewall acceso o spento, e le porte aperte.
    Wall,
    WallPorts,
    /// Controllo dei genitori per questo utente.
    Limits(u32),
    Vault,
    RemoveUser(u32),
    Lock,
    NetSpeed,
    Contrast,
    Reader,
    Lens,
    Logout,
    Run(usize),
    Uninstall(usize),
    Unhide(usize),
    Auto(usize),
    Grant(usize, usize),
    Forget(usize),
    Warn,
    Wine,
    RestoreWave,
    /// Controlla i documenti con l'antivirus.
    Virus,
    Protect,
    Restore(usize),
    Address,
    AutoAddress,
    Server,
    Zone(bool),
    SyncNow,
    Volume(bool),
    Resolution(bool),
    Zoom(bool),
    /// Copia di sicurezza: dove, ogni quanto, Scaricati, adesso, ripresa.
    Place(usize),
    Every(u32),
    Downloads,
    Backup,
    Recover,
    /// Copia dell'intero computer: scheda, dove, ogni quanto, quante, password, adesso, ferma, apri, controlla.
    CopyTab(usize),
    WholePlace(usize),
    WholeEvery(u32),
    WholeKeep(u32),
    WholeKey,
    DiskKey,
    WholeNow,
    WholeStop,
    WholeOpen(usize),
    WholeCheck,
    AddPrinter,
    FindPrinters,
    Prefer(usize),
    NoPrinter(usize),
    ShareOn,
    ShareWho(usize, u32),
    Unshare(usize),
    NetPassword(u32),
    ShareNew,
    /// Scheda della sezione Rete: cavo, Wi-Fi, Bluetooth.
    NetTab(usize),
}

// lingue
pub(super) const SECTIONS: [((&str, &str), Icon); 16] = [
    (("Generale", "General"), Icon::Gear),
    (("Utenti", "Users"), Icon::Text),
    (("Programmi", "Programs"), Icon::Windows),
    (("Permessi", "Permissions"), Icon::Note),
    (("Protezione", "Protection"), Icon::Pulse),
    (("Rete e Wi-Fi", "Network and Wi-Fi"), Icon::Globe),
    (("Schermo", "Screen"), Icon::Palette),
    (("Suono", "Sound"), Icon::Play),
    (("Dischi", "Disks"), Icon::Folder),
    (("Data e ora", "Date and time"), Icon::Table),
    (("Aggiornamenti", "Updates"), Icon::Update),
    (("Copia di sicurezza", "Backup"), Icon::Shield),
    (("Stampanti", "Printers"), Icon::Printer),
    (("Condivisioni", "Sharing"), Icon::Share),
    (("Informazioni", "About"), Icon::Book),
    (("Accessibilità", "Accessibility"), Icon::Eye),
];
pub const ACCESS: usize = 15;
pub const SCREEN: usize = 0;
pub const USERS: usize = 1;
pub const PROGRAMS: usize = 2;
const PERMITS: usize = 3;
const PROTECT: usize = 4;
pub const NETWORK: usize = 5;
pub const SOUND: usize = 7;
pub const DISKS: usize = 8;
const BACKUP: usize = 11;
pub const PRINTERS: usize = 12;
pub const SHARES: usize = 13;

const SIDE: i32 = 186;
const ROW: i32 = 40;

pub struct PanelState {
    pub section: usize,
    pub scroll: usize,
    /// Righe dell'elenco della sezione e quante ne stanno nella finestra.
    pub rows: core::cell::Cell<(usize, usize)>,
    pub confirm: bool,
    pub net_tab: usize,
    copy_tab: usize,
    /// Copie dell'intero computer trovate.
    points: Vec<crate::intera::Point>,
    /// Reti senza fili, com'erano all'ultimo disegno.
    pub air: Option<crate::schede::Wifi>,
    /// Schede senza fili trovate all'avvio.
    radio: Radio,
    pub message: (String, u32),
    /// Vuoto finche' l'elenco non e' pronto.
    pub programs: Option<Vec<Program>>,
    pub copies: Vec<Copy>,
    /// Posti in cui si puo' fare la copia di sicurezza.
    places: Vec<String>,
    /// Scheda audio trovata all.avvio.
    pub card: Option<String>,
}

impl PanelState {
    /// Schede Wi-Fi e Bluetooth trovate all'avvio.
    pub fn radio(&self) -> (&[String], &[String]) {
        (&self.radio.wifi, &self.radio.bluetooth)
    }
    pub fn new() -> PanelState {
        PanelState { section: 0, scroll: 0, rows: Default::default(), confirm: false, net_tab: 0, copy_tab: 0, points: Vec::new(), air: None, radio: Radio::find(), message: (String::new(), C_DIM()), programs: None, copies: Vec::new(), places: Vec::new(), card: crate::smp::with_bkl(crate::audio::name) }
    }
}

/// Riga dell'elenco dei programmi: titolo di un gruppo o programma.
enum Line {
    Head(Origin),
    Item(usize),
}

fn lines(l: &[Program]) -> Vec<Line> {
    let mut v = Vec::new();
    for o in launch::ORIGINS {
        v.push(Line::Head(o));
        v.extend(l.iter().enumerate().filter(|(_, p)| p.origin == o).map(|(i, _)| Line::Item(i)));
    }
    v
}

fn pill(c: &mut Canvas, x: i32, y: i32, s: &str, color: u32) -> i32 {
    let w = width(Font::Small, s) + 14;
    c.round_rect(x, y, w, 18, 9, blend(C_PANEL(), color, 70));
    c.write(Font::Small, x + 7, y + 3, s, color);
    w
}

pub fn toggle(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, on: bool, a: Pa) {
    c.round_rect(x, y, 40, 22, 11, if on { settings::fill() } else { C_EDGE() });
    c.circle((if on { x + 29 } else { x + 11 }) * 4, (y + 11) * 4, 32, 0, if on { ink() } else if settings::contrast() { 0 } else { C_TEXT() });
    hits.push(Hit { x: x - 4, y: y - 4, w: 48, h: 30, a: Action::Panel(a) });
    // Per il lettore dello schermo: lo stato non ha una scritta sua.
    if crate::parla::LISTEN.load(Ordering::Relaxed) {
        crate::parla::heard(x, y, if on { t("acceso", "on") } else { t("spento", "off") });
    }
}

/// Riga con spiegazione e interruttore a destra.
fn option(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, maxw: i32, title: &str, text: &str, on: bool, a: Pa) -> i32 {
    c.write(Font::Bold, x, y, title, C_TEXT());
    toggle(c, hits, x + maxw - 40, y, on, a);
    sentence(c, hits, x, y + 22, maxw - 60, &[(text, None)], C_DIM()) + 12
}

/// Riga "nome: valore".
fn fact(c: &mut Canvas, x: i32, y: i32, maxw: i32, k: &str, v: &str) -> i32 {
    c.text(x, y, k, C_DIM());
    let k = (text_width(k) + 16).max(190);
    c.text(x + k, y, &gfx::fit(Font::Ui, v, maxw - k), C_TEXT());
    y + 26
}

/// Valore con i pulsanti per andare indietro e avanti.
fn stepper(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, w: i32, v: &str, back: Pa, next: Pa) -> i32 {
    button(c, hits, x, y, "<", Action::Panel(back), false);
    c.round_rect(x + 36, y, w, 26, 6, C_SIDE());
    c.text(x + 36 + (w - text_width(v)) / 2, y + 5, v, C_TEXT());
    button(c, hits, x + w + 44, y, ">", Action::Panel(next), false);
    y + 40
}

/// Barra di scorrimento a destra, e quante righe si vedono.
fn scrollbar(c: &mut Canvas, st: &PanelState, top: i32, bottom: i32, total: usize) -> usize {
    let n = ((bottom - top) / ROW).max(1) as usize;
    st.rows.set((total, n));
    if total > n {
        let full = bottom - top;
        let h = (full * n as i32 / total as i32).max(24);
        let y = (full - h) * st.scroll.min(total - n) as i32 / (total - n) as i32;
        c.round_rect(c.w as i32 - 9, top + y, 5, h, 2, C_BORDER());
    }
    n
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    st.rows.set((0, 1));
    c.fill(0, 0, w, h, C_PANEL());
    c.fill(0, 0, SIDE, h, C_SIDE());
    let step = ((h - 60) / SECTIONS.len() as i32).min(42);
    for (i, (name, icon)) in SECTIONS.iter().enumerate() {
        let y = 10 + i as i32 * step;
        let on = st.section == i;
        if on {
            c.round_rect(8, y, SIDE - 16, step - 4, 7, C_CHOSEN());
        }
        c.icon(*icon, 16, y + (step - 4) / 2 - 12, if on { acc } else { C_DIM() });
        c.text(48, y + (step - 4) / 2 - 8, t(name.0, name.1), if on { C_TEXT() } else { C_DIM() });
        hits.push(Hit { x: 8, y, w: SIDE - 16, h: step, a: Action::Panel(Pa::Section(i)) });
    }
    c.write(Font::Small, 18, h - 26, install::VERSION, C_DIM());
    c.write(Font::Small, 18, h - 42, "Wolmuti OS beta", C_DIM());
    let x = SIDE + 24;
    let maxw = w - x - 24;
    let title = SECTIONS[st.section].0;
    c.write(Font::Title, x, 14, t(title.0, title.1), C_TEXT());
    let y = 58;
    let bottom = h - 34;
    match st.section {
        0 => general(c, hits, x, y, maxw),
        USERS => users(c, hits, x, y, maxw),
        PROGRAMS => programs(c, hits, st, x, y, maxw, bottom),
        PERMITS => permits(c, hits, st, x, y, maxw, bottom),
        PROTECT => protection(c, hits, st, x, y, maxw, bottom),
        NETWORK => network(c, hits, st, x, y, maxw),
        6 => screen(c, hits, x, y, maxw),
        7 => sound(c, hits, st, x, y, maxw),
        DISKS => disks(c, hits, st, x, y, maxw),
        9 => clock(c, hits, x, y, maxw),
        10 => updates(c, hits, x, y, maxw),
        BACKUP => backup(c, hits, st, x, y, maxw),
        PRINTERS => printers(c, hits, x, y, maxw),
        SHARES => shares(c, hits, st, x, y, maxw, bottom),
        ACCESS => access(c, hits, x, y, maxw),
        _ => about(c, hits, x, y, maxw),
    }
    if !st.message.0.is_empty() {
        c.text(x, h - 26, &gfx::fit(Font::Ui, &st.message.0, maxw), st.message.1);
    }
}

fn general(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    y = heading(c, x, y, t("Lingua", "Language"));
    let mut bx = x;
    for (i, l) in crate::lingua::ALL.iter().enumerate() {
        bx += button(c, hits, bx, y, l.1, Action::Language(i as u8), i as u8 == crate::lingua::code()) + 8;
    }
    y += 44;
    let (speed, clock, kbd) = {
        let s = SETTINGS.lock();
        (settings::SPEEDS[s.mouse_speed], s.real_clock, settings::KEYBOARDS[s.keyboard])
    };
    y = heading(c, x, y, t("Tastiera, mouse e barra", "Keyboard, mouse and top bar"));
    y = sentence(
        c, hits, x, y, maxw,
        &[
            (t("La tastiera è", "The keyboard is"), None), (t(kbd.0, kbd.1), Some(Action::Keyboard)), (t(", il puntatore si muove a velocità", ", the pointer speed is"), None),
            (t(speed.0, speed.1), Some(Action::MouseSpeed)), (t("e in alto vedo", "and the top bar shows"), None),
            (if clock { t("data e ora", "date and time") } else { t("da quanto è acceso", "how long it has been on") }, Some(Action::Clock)), (".", None),
        ],
        C_TEXT(),
    );
    c.text(x, y, t("Tocca le parole colorate per cambiarle.", "Click the coloured words to change them."), C_DIM());
    y += 34;
    y = heading(c, x, y, t("Spegnimento", "Power"));
    let mut bx = x;
    for (label, a) in [(t("Spegni", "Shut down"), Action::PowerOff), (t("Riavvia", "Restart"), Action::Reboot), (t("Esci", "Sign out"), Action::Panel(Pa::Logout)), (t("Blocca", "Lock"), Action::Panel(Pa::Lock)), (t("Sospendi", "Sleep"), Action::Energy(super::energia::En::Sleep))] {
        bx += button(c, hits, bx, y, label, a, false) + 8;
    }
    y += 44;
    y = heading(c, x, y, t("Aiutaci a migliorare", "Help us improve"));
    y = sentence(c, hits, x, y, maxw, &[(t("Segnala un problema, manda un parere o un'idea a wolmuti.", "Report a problem, send feedback or an idea to wolmuti."), None)], C_TEXT());
    button(c, hits, x, y, t("Invia feedback", "Send feedback"), Action::Open(Kind::Feedback), true);
}

fn users(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    let me = utenti::current();
    for u in utenti::list() {
        c.circle((x + 15) * 4, (y + 15) * 4, 60, 0, avatar(u.uid));
        let letter: String = u.name.chars().take(1).flat_map(|c| c.to_uppercase()).collect();
        c.write(Font::Bold, x + 15 - width(Font::Bold, &letter) / 2, y + 7, &letter, 0x0B1018);
        let mut tx = x + 40 + c.write(Font::Bold, x + 40, y + 7, &gfx::fit(Font::Bold, &u.name, 170), C_TEXT()) + 10;
        if u.uid == me.uid {
            tx += pill(c, tx, y + 6, t("tu", "you"), C_OK()) + 6;
        }
        if u.admin {
            tx += pill(c, tx, y + 6, t("amministratore", "administrator"), C_WARN()) + 6;
        }
        let lim = crate::genitori::get(u.uid);
        if u.uid == utenti::GUEST {
            pill(c, tx, y + 6, t("quando esce non resta niente", "nothing is kept on sign out"), C_DIM());
        } else if lim.any() {
            let mut s = lim.hours();
            if lim.daily != 0 {
                s = format!("{}{}{} min", s, if s.is_empty() { "" } else { ", " }, lim.daily);
            }
            if !lim.net {
                s = format!("{}{}{}", s, if s.is_empty() { "" } else { ", " }, t("senza Internet", "no Internet"));
            }
            pill(c, tx, y + 6, &s, settings::accent());
        } else if !u.locked() {
            pill(c, tx, y + 6, t("senza password", "no password"), C_DIM());
        } else if u.uid == me.uid && crate::cassaforte::active() {
            pill(c, tx, y + 6, t("documenti cifrati", "encrypted documents"), C_OK());
        }
        y += 38;
        if u.uid == utenti::GUEST {
            c.fill(x, y - 4, maxw, 1, C_BORDER());
            y += 6;
            continue;
        }
        if me.admin || u.uid == me.uid {
            let mut bx = x + 40;
            bx += button(c, hits, bx, y, t("Password", "Password"), Action::Panel(Pa::Password(u.uid)), false) + 8;
            bx += button(c, hits, bx, y, t("Cambia nome", "Rename"), Action::Panel(Pa::RenameUser(u.uid)), false) + 8;
            if u.uid == me.uid {
                bx += button(c, hits, bx, y, if crate::cassaforte::active() { t("Togli la cifratura", "Remove encryption") } else { t("Cifra i documenti", "Encrypt documents") }, Action::Panel(Pa::Vault), false) + 8;
            }
            if me.admin && u.uid != utenti::FIRST {
                bx += button(c, hits, bx, y, if u.admin { t("Togli amministratore", "Make standard") } else { t("Rendi amministratore", "Make administrator") }, Action::Panel(Pa::ToggleAdmin(u.uid)), false) + 8;
                if u.uid != me.uid {
                    bx += button(c, hits, bx, y, t("Elimina", "Delete"), Action::Panel(Pa::RemoveUser(u.uid)), false) + 8;
                }
                if !u.admin {
                    button(c, hits, bx, y, t("Limiti", "Limits"), Action::Panel(Pa::Limits(u.uid)), false);
                }
            }
            y += 38;
        }
        c.fill(x, y - 4, maxw, 1, C_BORDER());
        y += 6;
        if y > c.h as i32 - 130 {
            break;
        }
    }
    let mut bx = x;
    if me.admin {
        bx += button(c, hits, bx, y + 4, t("+ Nuovo utente", "+ New user"), Action::Panel(Pa::NewUser), true) + 8;
        bx += button(c, hits, bx, y + 4, if utenti::guest_on() { t("Togli l'ospite", "Remove the guest") } else { t("+ Ospite", "+ Guest") }, Action::Panel(Pa::Guest), false) + 8;
        let root = vfs::with(|v| v.cred.uid == 0);
        bx += button(c, hits, bx, y + 4, if root { t("Torna utente normale", "Stop being administrator") } else { t("Lavora come amministratore", "Work as administrator") }, Action::Admin, false) + 8;
    }
    bx += button(c, hits, bx, y + 4, t("Blocca", "Lock"), Action::Panel(Pa::Lock), false) + 8;
    button(c, hits, bx, y + 4, t("Esci", "Sign out"), Action::Panel(Pa::Logout), false);
    sentence(c, hits, x, y + 44, maxw, &[(t("Ogni utente ha i suoi documenti, le sue impostazioni e i suoi programmi. La partizione Dati si legge anche da altri sistemi: lì le cartelle degli utenti non sono protette da password, a meno di cifrarle.", "Each user has their own documents, settings and programs. Other systems can read the Data partition too: there, user folders are not protected by a password unless they are encrypted."), None)], C_DIM());
}

pub fn avatar(uid: u32) -> u32 {
    [0x5AB4FF, 0x4CD18C, 0xFFA94D, 0xFF7AB6, 0xB08CFF, 0xFFC857][(uid % 1000) as usize % 6]
}

fn programs(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, y: i32, maxw: i32, bottom: i32) {
    let Some(l) = &st.programs else {
        c.text(x, y, t("Leggo l'elenco dei programmi…", "Reading the list of programs…"), C_DIM());
        return;
    };
    let (auto, wine) = {
        let s = SETTINGS.lock();
        (s.autostart.clone(), s.wine)
    };
    let bottom = bottom - 34;
    sentence(
        c, hits, x, bottom + 10, maxw,
        &[(t("I programmi Windows si aprono con il nostro strato; se non basta,", "Windows programs open with our own layer; if it is not enough,"), None), (if wine { t("si prova con Wine", "Wine is tried") } else { t("non si aprono", "they do not open") }, Some(Action::Panel(Pa::Wine))), (".", None)],
        C_DIM(),
    );
    let rows = lines(l);
    let n = scrollbar(c, st, y, bottom, rows.len());
    for (k, line) in rows.iter().enumerate().skip(st.scroll).take(n) {
        let yy = y + (k - st.scroll) as i32 * ROW;
        let i = match line {
            Line::Head(o) => {
                let some = l.iter().filter(|p| p.origin == *o).count();
                let hw = c.write(Font::Bold, x, yy + 14, &tf!("Programmi {}", "{} programs", o.name()), o.color());
                c.write(Font::Small, x + hw + 10, yy + 16, &if some == 0 { t("nessuno installato", "none installed").into() } else { format!("{some}") }, C_DIM());
                c.fill(x, yy + 34, maxw, 1, C_BORDER());
                continue;
            }
            Line::Item(i) => *i,
        };
        let p = &l[i];
        c.circle((x + 9) * 4, (yy + 19) * 4, 24, 0, p.origin.color());
        // Pulsanti da destra a sinistra.
        let mut bx = x + maxw;
        let mut put = |c: &mut Canvas, label: &str, a: Pa, primary: bool| {
            bx -= button_width(label);
            button(c, hits, bx, yy + 7, label, Action::Panel(a), primary);
            bx -= 8;
        };
        if p.hidden {
            put(c, t("Rimetti nel menu", "Back to menu"), Pa::Unhide(i), false);
        } else {
            put(c, if matches!(p.remove, Remove::Hide) { t("Togli dal menu", "Hide from menu") } else { t("Disinstalla", "Uninstall") }, Pa::Uninstall(i), false);
            put(c, t("Apri", "Open"), Pa::Run(i), false);
            put(c, t("All'avvio", "At sign-in"), Pa::Auto(i), auto.contains(&p.id));
        }
        let mut right = bx;
        let pw = width(Font::Small, p.origin.name()) + 14;
        right -= pw;
        pill(c, right, yy + 11, p.origin.name(), p.origin.color());
        if p.size > 0 {
            let s = human(p.size);
            right -= width(Font::Small, &s) + 10;
            c.write(Font::Small, right, yy + 14, &s, C_DIM());
        }
        c.text(x + 24, yy + 11, &gfx::fit(Font::Ui, &p.name, right - x - 34), if p.hidden { C_DIM() } else { C_TEXT() });
    }
}

fn permits(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32, bottom: i32) {
    y = sentence(c, hits, x, y, maxw, &[(t("Ogni programma vede solo le cartelle che gli concedi. Un clic cambia il permesso: verde concesso, rosso negato, grigio chiede la prossima volta.", "Each program only sees the folders you allow. Click to change: green allowed, red denied, grey asks next time."), None)], C_DIM()) + 4;
    let l = guardia::table();
    if l.is_empty() {
        c.text(x, y, t("Nessun programma ha ancora chiesto permessi.", "No program has asked for permissions yet."), C_TEXT());
        return;
    }
    // Ogni programma occupa due righe: nome e permessi.
    let n = scrollbar(c, st, y, bottom, l.len() * 2) / 2;
    for (k, (_, name, grants)) in l.iter().enumerate().skip(st.scroll / 2).take(n) {
        let yy = y + (k - st.scroll / 2) as i32 * ROW * 2;
        c.write(Font::Bold, x, yy + 8, &gfx::fit(Font::Bold, name, maxw - 120), C_TEXT());
        let label = t("Dimentica", "Forget");
        button(c, hits, x + maxw - text_width(label) - 20, yy + 4, label, Action::Panel(Pa::Forget(k)), false);
        let mut bx = x;
        for (j, (it, en)) in guardia::PERMITS.iter().enumerate() {
            let color = [C_DIM(), C_OK(), C_ERR()][grants[j] as usize % 3];
            let w = pill(c, bx, yy + 38, t(it, en), color);
            hits.push(Hit { x: bx, y: yy + 32, w, h: 28, a: Action::Panel(Pa::Grant(k, j)) });
            bx += w + 6;
        }
        c.fill(x, yy + 2 * ROW - 6, maxw, 1, C_BORDER());
    }
}

fn protection(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32, bottom: i32) {
    let (warn, protect) = {
        let s = SETTINGS.lock();
        (s.warn, s.protect)
    };
    y = option(c, hits, x, y, maxw, t("Avvisa sui programmi senza firma", "Warn about unsigned programs"), t("Prima di aprire un programma scaricato che non ha una firma valida, il sistema chiede conferma.", "Before opening a downloaded program without a valid signature, the system asks you to confirm."), warn, Pa::Warn);
    y = option(c, hits, x, y, maxw, t("Difesa dai ransomware", "Ransomware defence"), t("Un programma che cambia molti documenti in poco tempo viene fermato finché non decidi tu. Prima di ogni modifica o cancellazione si tiene una copia del documento per 30 giorni.", "A program that changes many documents quickly is stopped until you decide. Before every change or deletion a copy of the document is kept for 30 days."), protect, Pa::Protect);
    if crate::serratura::on() {
        y = heading(c, x, y, t("Disco cifrato", "Encrypted disk"));
        let bw = button(c, hits, x, y + 2, t("Cambia la password del disco…", "Change the disk password…"), Action::Panel(Pa::DiskKey), false);
        y = sentence(c, hits, x + bw + 14, y, maxw - bw - 14, &[(t("Sistema e documenti sono cifrati: a ogni accensione serve la password del disco o il codice di recupero.", "System and documents are encrypted: every start needs the disk password or the recovery code."), None)], C_DIM()).max(y + 40) + 6;
    }
    y = heading(c, x, y, "Antivirus");
    let bw = button(c, hits, x, y + 2, t("Controlla i documenti", "Check the documents"), Action::Panel(Pa::Virus), false);
    y = sentence(c, hits, x + bw + 14, y, maxw - bw - 14, &[(t("Cerca i virus in tutta la cartella Dati con ClamAV (si installa dallo Store). Un solo file: tasto destro in Esplora. Guarda solo quando lo chiedi.", "Looks for viruses in the whole Data folder with ClamAV (install it from the Store). A single file: right-click in Files. It only looks when you ask."), None)], C_DIM()).max(y + 40) + 6;
    let wave = guardia::last_wave(&st.copies).len();
    if wave > 2 {
        let label = tf!("Recupera gli ultimi {wave} insieme", "Restore the last {wave} together");
        button(c, hits, x + maxw - text_width(&label) - 20, y - 8, &label, Action::Panel(Pa::RestoreWave), false);
    }
    y = heading(c, x, y, t("Copie dei documenti", "Document copies"));
    if st.copies.is_empty() {
        c.text(x, y, t("Nessuna copia per ora.", "No copies yet."), C_DIM());
        return;
    }
    let n = scrollbar(c, st, y, bottom, st.copies.len());
    for (k, f) in st.copies.iter().enumerate().skip(st.scroll).take(n) {
        let yy = y + (k - st.scroll) as i32 * ROW;
        let d = time::local(f.when);
        let when = format!("{:02}/{:02} {:02}:{:02}  {}", d.day, d.month, d.hour, d.minute, human(f.size));
        let label = t("Recupera", "Restore");
        let bx = x + maxw - text_width(label) - 20;
        button(c, hits, bx, yy + 5, label, Action::Panel(Pa::Restore(k)), false);
        let ww = width(Font::Small, &when);
        c.write(Font::Small, bx - ww - 12, yy + 12, &when, C_DIM());
        c.text(x, yy + 10, gfx::fit_tail(f.path.trim_start_matches("/dati/"), bx - ww - x - 24), C_TEXT());
    }
}

/// Le schede senza fili del computer, dall'elenco PCI.
struct Radio {
    wifi: Vec<String>,
    bluetooth: Vec<String>,
}
impl Radio {
    fn find() -> Radio {
        let maker = |v: u16| match v {
            0x8086 => "Intel",
            0x168C | 0x17CB => "Qualcomm Atheros",
            0x10EC => "Realtek",
            0x14E4 => "Broadcom",
            0x14C3 => "MediaTek",
            0x1814 => "Ralink",
            0x11AB => "Marvell",
            _ => "?",
        };
        let l = crate::pci::scan();
        let named = |f: &dyn Fn(&crate::pci::Device) -> bool| l.iter().filter(|d| f(d)).map(|d| format!("{} [{:04x}:{:04x}]", maker(d.vendor), d.vendor, d.device)).collect();
        Radio {
            wifi: named(&|d| d.class == 2 && d.subclass == 0x80 || d.class == 0x0D && matches!(d.subclass, 0x20 | 0x21)),
            bluetooth: named(&|d| d.class == 0x0D && d.subclass == 0x11),
        }
    }
}

/// La scheda in uso e' senza fili?
pub fn on_air() -> bool {
    net::status().is_some_and(|n| n.link && n.nic.starts_with("Wi-Fi"))
}

/// La scritta nella barra in alto, e se la rete funziona.
pub fn net_label() -> (String, bool) {
    match net::status() {
        Some(n) if n.link => match n.ip {
            Some(_) if on_air() => (crate::schede::wifi().map(|w| gfx::fit(Font::Ui, &w.ssid, 150)).unwrap_or_default(), true),
            Some(_) => (t("Rete", "Network").into(), true),
            None => (t("Rete: attendo…", "Network: waiting…").into(), false),
        },
        _ => (t("Rete assente", "No network").into(), false),
    }
}

fn network(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32) {
    let mut bx = x;
    for (i, name) in [t("Collegamento", "Connection"), "Wi-Fi", "Bluetooth", t("VPN e firewall", "VPN and firewall"), t("Desktop remoto", "Remote desktop")].iter().enumerate() {
        bx += button(c, hits, bx, y, name, Action::Panel(Pa::NetTab(i)), st.net_tab == i) + 8;
    }
    y += 44;
    match st.net_tab {
        0 => wired(c, hits, x, y, maxw),
        1 => {
            let l = &st.radio.wifi;
            y = heading(c, x, y, t("Schede Wi-Fi", "Wi-Fi cards"));
            if l.is_empty() {
                y = sentence(c, hits, x, y, maxw, &[(t("Nessuna scheda Wi-Fi trovata. Una macchina virtuale non ne ha: usa il Wi-Fi del computer che la ospita, e qui si vede come rete via cavo.", "No Wi-Fi card found. A virtual machine has none: it uses the Wi-Fi of the computer that hosts it, shown here as a wired network."), None)], C_TEXT()) + 10;
            }
            for n in l {
                y = fact(c, x, y, maxw, n, &match &st.air {
                    Some(a) if !a.driver.is_empty() => tf!("driver {}", "{} driver", a.driver),
                    Some(a) if a.starting => t("si prepara…", "getting ready…").into(),
                    _ => String::from(t("riconosciuta, senza driver", "recognised, no driver")),
                });
            }
            let Some(a) = &st.air else { return };
            y = heading(c, x, y + 6, t("Reti senza fili", "Wireless networks"));
            let (s, col) = radio::state(a);
            c.text(x, y + 4, gfx::fit(Font::Ui, &s, maxw - 120).as_ref(), col);
            let b = t("Cerca", "Search");
            button(c, hits, x + maxw - text_width(b) - 20, y, b, Action::AirSearch, false);
            y += 36;
            let room = ((c.h as i32 - y - 60) / radio::ROW).max(1) as usize;
            for i in 0..a.found.len().min(room) {
                radio::row(c, hits, x + 8, y, maxw - 16, a, i);
                y += radio::ROW;
            }
            c.write(Font::Small, x, y + 8, gfx::fit(Font::Small, t("I driver Wi-Fi sono quelli originali di Linux: qui non sono ancora stati provati su schede vere.", "The Wi-Fi drivers are the original ones from Linux: they have not been tested here on real cards yet."), maxw).as_ref(), C_DIM());
        }
        3 => shelter(c, hits, x, y, maxw),
        4 => faraway(c, hits, x, y, maxw),
        _ => {
            let r = &st.radio;
            y = heading(c, x, y, "Bluetooth");
            if let Some(v) = crate::dente::legame::view() {
                return bluetooth::draw(c, hits, x, y, maxw, &v);
            }
            for n in &r.bluetooth {
                y = fact(c, x, y, maxw, n, t("riconosciuta, senza driver", "recognised, no driver"));
            }
            if crate::dente::legame::starting() {
                sentence(c, hits, x, y, maxw, &[(t("Preparo la radio Bluetooth… Se resta così, questa radio non risponde ai driver di questa versione.", "Getting the Bluetooth radio ready… If it stays like this, this radio does not respond to the drivers in this version."), None)], C_DIM());
            } else if r.bluetooth.is_empty() {
                sentence(c, hits, x, y, maxw, &[(t("Nessuna radio Bluetooth trovata. Si può aggiungere con una chiavetta Bluetooth USB; in una macchina virtuale va collegata dal menu USB.", "No Bluetooth radio found. You can add one with a USB Bluetooth dongle; in a virtual machine, connect it from the USB menu."), None)], C_TEXT());
            }
        }
    }
}

fn wired(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    let Some(n) = net::status() else {
        sentence(c, hits, x, y, maxw, &[(t("Non ho trovato una scheda di rete compatibile: nella macchina virtuale scegli Intel PRO/1000 (e1000).", "No supported network card found: choose Intel PRO/1000 (e1000) in the virtual machine."), None)], C_WARN());
        return;
    };
    let state = if !n.link && n.nic.starts_with("Wi-Fi") {
        (t("Non collegato: scegli una rete nella scheda Wi-Fi.", "Not connected: choose a network in the Wi-Fi tab."), C_WARN())
    } else if !n.link {
        (t("Cavo scollegato: controlla che sia inserito, o la rete nelle impostazioni della macchina virtuale.", "Cable unplugged: check that it is plugged in, or the network settings of the virtual machine."), C_WARN())
    } else if n.ip.is_some() {
        (t("Collegato alla rete.", "Connected to the network."), C_OK())
    } else {
        (t("Chiedo un indirizzo alla rete…", "Asking the network for an address…"), C_DIM())
    };
    y = sentence(c, hits, x, y, maxw, &[(state.0, None)], state.1) + 8;
    let none = String::from("-");
    y = fact(c, x, y, maxw, t("Scheda", "Card"), &format!("{} ({} Mbit/s)", n.nic, n.speed));
    y = fact(c, x, y, maxw, t("Indirizzo", "Address"), &n.ip.map(|i| format!("{i}")).unwrap_or(none.clone()));
    y = fact(c, x, y, maxw, "Gateway", &n.gateway.map(|i| format!("{i}")).unwrap_or(none.clone()));
    y = fact(c, x, y, maxw, "DNS", &n.dns.iter().map(|d| format!("{d}")).collect::<Vec<_>>().join(", "));
    y = fact(c, x, y, maxw, "MAC", &n.mac);
    y = fact(c, x, y, maxw, t("Traffico", "Traffic"), &tf!("{} pacchetti ricevuti, {} inviati", "{} packets received, {} sent", n.rx, n.tx)) + 8;
    let fixed = !SETTINGS.lock().address.is_empty();
    let bw = button(c, hits, x, y, t("Indirizzo automatico", "Automatic address"), Action::Panel(Pa::AutoAddress), !fixed);
    button(c, hits, x + bw + 8, y, t("Indirizzo fisso…", "Fixed address…"), Action::Panel(Pa::Address), fixed);
    sentence(c, hits, x, y + 44, maxw, &[(t("Computer e cartelle condivise si aprono da Esplora, alla voce Rete.", "Computers and shared folders open from Files, under Network."), None)], C_DIM());
}

/// Desktop remoto: la scrivania vista e usata da un altro computer.
fn faraway(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    use crate::lontano;
    let on = lontano::enabled();
    y = option(c, hits, x, y, maxw, t("Consenti il controllo da un altro computer", "Allow control from another computer"), t("Da un altro computer della tua rete si vede e si usa questa scrivania con un programma VNC (per esempio TigerVNC o RealVNC).", "From another computer on your network this desktop can be seen and used with a VNC program (for example TigerVNC or RealVNC)."), on, Pa::Remote);
    if on {
        let at = crate::net::with(|n| n.ip.map(|c| format!("{}", c.address()))).flatten().unwrap_or_else(|| String::from(t("nessuna rete", "no network")));
        y = fact(c, x, y, maxw, t("Indirizzo da scrivere nel programma", "Address to type in the program"), &format!("{at}:{}", lontano::PORT));
        y = fact(c, x, y, maxw, "Password", &lontano::password()) + 6;
        let bw = button(c, hits, x, y, t("Cambia password…", "Change password…"), Action::Panel(Pa::RemotePassword), false);
        match lontano::guest() {
            Some((who, secs)) => {
                button(c, hits, x + bw + 8, y, t("Scollega", "Disconnect"), Action::Panel(Pa::RemoteDrop), true);
                y += 44;
                y = sentence(c, hits, x, y, maxw, &[(&tf!("Collegato adesso: {} (da {} min).", "Connected now: {} (for {} min).", who, secs / 60), None)], C_WARN()) + 4;
            }
            None => {
                y += 44;
                y = sentence(c, hits, x, y, maxw, &[(t("Adesso non è collegato nessuno.", "Nobody is connected now."), None)], C_DIM()) + 4;
            }
        }
    }
    let y = 8 + sentence(c, hits, x, y, maxw, &[(t("Risponde solo ai computer della rete locale o della VPN, uno alla volta. Chi si collega vede tutto e può fare tutto quello che fai tu. Questo collegamento non è cifrato: fuori casa usalo solo dentro una VPN, e spegnilo quando non serve.", "It answers only computers on the local network or on the VPN, one at a time. Whoever connects sees everything and can do everything you do. This connection is not encrypted: away from home use it only inside a VPN, and turn it off when not needed."), None)], C_DIM());
    sentence(c, hits, x, y, maxw, &[(t("Per collegarti tu a un altro computer (Windows, Mac, Linux) installa Remmina dallo Store.", "To connect yourself to another computer (Windows, Mac, Linux) install Remmina from the Store."), None)], C_TEXT());
}

/// VPN e firewall.
fn shelter(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    use crate::{muro, vpn};
    y = heading(c, x, y, "VPN (WireGuard)");
    match (vpn::status(), vpn::saved()) {
        (Some(s), _) => {
            let (state, col) = match s.agreed {
                Some(ms) => (tf!("Collegata a {}. Chiave rinnovata {} s fa.", "Connected to {}. Key renewed {} s ago.", s.host, ms / 1000), C_OK()),
                None if !s.error.is_empty() => (s.error.clone(), C_ERR()),
                None => (tf!("Mi collego a {}…", "Connecting to {}…", s.host), C_WARN()),
            };
            y = sentence(c, hits, x, y, maxw, &[(&state, None)], col) + 4;
            y = fact(c, x, y, maxw, t("Traffico nel tunnel", "Traffic in the tunnel"), &tf!("{} ricevuti, {} inviati", "{} received, {} sent", human(s.rx), human(s.tx))) + 8;
            button(c, hits, x, y, t("Spegni la VPN", "Turn the VPN off"), Action::Panel(Pa::Vpn(false)), true);
            y += 44;
            y = sentence(c, hits, x, y, maxw, &[(t("Finché è accesa, quello che va verso Internet passa solo dal tunnel: se il server non risponde, non esce niente.", "While it is on, what goes to the Internet only travels through the tunnel: if the server does not answer, nothing gets out."), None)], C_DIM());
        }
        (None, Some(cfg)) => {
            y = sentence(c, hits, x, y, maxw, &[(&tf!("Spenta. Server: {}, porta {}.", "Off. Server: {}, port {}.", cfg.host, cfg.port), None)], C_TEXT()) + 4;
            let bw = button(c, hits, x, y, t("Accendi la VPN", "Turn the VPN on"), Action::Panel(Pa::Vpn(true)), true);
            let bw2 = button(c, hits, x + bw + 8, y, t("Cambia file…", "Change file…"), Action::Panel(Pa::VpnFile), false);
            button(c, hits, x + bw + bw2 + 16, y, t("Togli", "Remove"), Action::Panel(Pa::VpnForget), false);
            y += 44;
        }
        (None, None) => {
            y = sentence(c, hits, x, y, maxw, &[(t("Con una VPN il traffico verso Internet passa cifrato da un server scelto da te. Serve il file .conf che ti dà chi gestisce il server WireGuard (un servizio VPN, l'ufficio, il router di casa).", "With a VPN the traffic to the Internet travels encrypted through a server you choose. You need the .conf file given by whoever runs the WireGuard server (a VPN service, the office, the home router)."), None)], C_TEXT()) + 4;
            button(c, hits, x, y, t("Importa il file…", "Import the file…"), Action::Panel(Pa::VpnFile), true);
            y += 44;
        }
    }
    y += 6;
    y = heading(c, x, y, "Firewall");
    y = option(c, hits, x, y, maxw, t("Blocca le connessioni in entrata", "Block incoming connections"), t("Dall'esterno entra solo ciò che il computer ha chiesto. Le cartelle condivise restano raggiungibili.", "From outside only what the computer asked for gets in. Shared folders stay reachable."), muro::on(), Pa::Wall);
    let ports = muro::ports();
    let list = if ports.is_empty() { String::from(t("nessuna", "none")) } else { ports.iter().map(|p| format!("{p}")).collect::<Vec<_>>().join(", ") };
    y = fact(c, x, y, maxw, t("Porte aperte", "Open ports"), &list) + 6;
    button(c, hits, x, y, t("Porte aperte…", "Open ports…"), Action::Panel(Pa::WallPorts), false);
    y += 44;
    y = fact(c, x, y, maxw, t("Tentativi fermati", "Attempts stopped"), &format!("{}", muro::blocked()));
    for (from, kind, port, ago) in muro::last().into_iter().take(4) {
        let what = match kind {
            6 => format!("TCP {port}"),
            17 => format!("UDP {port}"),
            _ => String::from("ping"),
        };
        y = fact(c, x, y, maxw, &format!("{from}"), &tf!("{}, {} s fa", "{}, {} s ago", what, ago));
    }
    let _ = y;
}

/// Accessibilita': contrasto, ingrandimento, lente e uso dalla tastiera.
fn access(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    y = option(c, hits, x, y, maxw, t("Alto contrasto", "High contrast"), t("Fondo nero, scritte bianche, evidenza gialla e niente trasparenze.", "Black background, white text, yellow highlights and no transparency."), settings::contrast(), Pa::Contrast);
    y = option(c, hits, x, y, maxw, t("Lente", "Magnifier"), t("Ingrandisce la zona attorno al puntatore. Dalla tastiera: Win e + per accenderla o ingrandire di più, Win e - per ridurre e spegnere.", "Magnifies the area around the pointer. From the keyboard: Win and + to turn it on or magnify more, Win and - to reduce and turn off."), lens_on(), Pa::Lens);
    y = option(c, hits, x, y, maxw, t("Lettore dello schermo", "Screen reader"), t("Dice a voce la finestra che si apre, il pulsante scelto con Tab, la scritta su cui si ferma il puntatore e gli avvisi. Win+Ctrl+Invio lo accende e lo spegne, Win+Ctrl+R legge tutta la finestra. Legge le finestre del sistema; dei programmi dice solo il titolo. Serve «eSpeak NG» dallo Store.", "Speaks the window that opens, the button chosen with Tab, the text the pointer rests on and the notices. Win+Ctrl+Enter turns it on and off, Win+Ctrl+R reads the whole window. It reads the system's windows; of programs it only says the title. It needs eSpeak NG from the Store."), settings::reader(), Pa::Reader);
    y = heading(c, x, y, t("Testo e tutto il resto più grandi", "Bigger text and everything else"));
    let zoom = SETTINGS.lock().zoom.min(3);
    y = stepper(c, hits, x, y, 170, ["100%", "125%", "150%", "200%"][zoom], Pa::Zoom(false), Pa::Zoom(true)) + 6;
    y = heading(c, x, y, t("Uso dalla tastiera", "Keyboard use"));
    for s in [
        t("Tab e Maiusc+Tab passano da un pulsante all'altro nelle finestre del sistema; Invio o Spazio lo premono, Esc toglie il riquadro.", "Tab and Shift+Tab move from one button to the next in system windows; Enter or Space presses it, Esc removes the frame."),
        t("Win apre Orbita. Alt+Tab cambia finestra, Alt+F4 la chiude. Win con le frecce affianca, ingrandisce o riduce la finestra.", "Win opens Orbit. Alt+Tab switches window, Alt+F4 closes it. Win with the arrows tiles, maximizes or minimizes the window."),
        t("Win+Ctrl con le frecce cambia scrivania. Win+N apre le notifiche, Win+I il Pannello di controllo, Win+E Esplora, Win+L blocca.", "Win+Ctrl with the arrows changes desktop. Win+N opens notifications, Win+I the Control panel, Win+E Files, Win+L locks."),
    ] {
        y = sentence(c, hits, x, y, maxw, &[(s, None)], C_TEXT()) + 4;
    }
    let _ = y;
}

fn lens_on() -> bool {
    super::accesso::LENS.load(Ordering::Relaxed)
}

fn screen(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    let r = SETTINGS.lock().resolution;
    let (w, h) = without_interrupts(|| *finestre::SCREEN.lock());
    y = fact(c, x, y, maxw, t("Risoluzione in uso", "Current resolution"), &format!("{w} x {h}")) + 6;
    y = heading(c, x, y, t("Risoluzione", "Resolution"));
    let v = if r == 0 { t("automatica", "automatic") } else { settings::RESOLUTIONS[r] };
    y = stepper(c, hits, x, y, 170, v, Pa::Resolution(false), Pa::Resolution(true));
    y = heading(c, x, y + 6, t("Ingrandimento", "Scaling"));
    // Il valore si legge prima: chi disegna chiede a sua volta le impostazioni.
    let zoom = SETTINGS.lock().zoom.min(3);
    y = stepper(c, hits, x, y, 170, ["100%", "125%", "150%", "200%"][zoom], Pa::Zoom(false), Pa::Zoom(true));
    y = sentence(c, hits, x, y, maxw, &[(t("Ingrandisce tutto: scritte, finestre e programmi. Utile sugli schermi con molti punti. Se lo schermo è piccolo si ferma prima.", "Makes everything bigger: text, windows and programs. Useful on screens with many pixels. On a small screen it stops earlier."), None)], C_DIM()) + 6;
    let installed = vfs::with(|v| v.installed);
    y = sentence(c, hits, x, y, maxw, &[(if crate::schermo::can_change() { t("Cambia subito, e resta per i prossimi avvii se il sistema è sul disco. In VirtualBox e VMware lo schermo segue anche la finestra.", "Changes at once, and stays for the next starts if the system is on the disk. In VirtualBox and VMware the screen also follows the window.") } else if installed { t("Vale dal prossimo avvio. Se lo schermo non la può mostrare, se ne sceglie un'altra.", "Applies from the next start. If the screen cannot show it, another one is chosen.") } else { t("Si può scegliere solo dopo aver installato il sistema sul disco.", "This works only after installing the system on the disk.") }, None)], C_DIM()) + 10;
    y = heading(c, x, y, t("Luce notturna", "Night light"));
    let l = super::notte::sentence();
    y = sentence(c, hits, x, y, maxw, &l.iter().map(|(s, a)| (s.as_str(), *a)).collect::<Vec<_>>(), C_TEXT()) + 10;
    y = heading(c, x, y, t("Aspetto", "Appearance"));
    y = sentence(c, hits, x, y, maxw, &[(t("Sfondo, colore e posizione della barra.", "Wallpaper, colour and taskbar position."), None)], C_TEXT());
    button(c, hits, x, y, t("Personalizza", "Personalize"), Action::Open(Kind::Custom), true);
}

fn sound(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32) {
    let v = SETTINGS.lock().volume;
    y = heading(c, x, y, t("Volume generale", "Master volume"));
    let bw = maxw - 160;
    button(c, hits, x, y, "-", Action::Panel(Pa::Volume(false)), false);
    c.round_rect(x + 44, y + 9, bw, 8, 4, C_BORDER());
    c.round_rect(x + 44, y + 9, (bw * v as i32 / 100).max(8), 8, 4, settings::accent());
    button(c, hits, x + bw + 56, y, "+", Action::Panel(Pa::Volume(true)), false);
    c.text(x + bw + 96, y + 5, &format!("{v}%"), C_TEXT());
    y += 50;
    let card = &st.card;
    y = fact(c, x, y, maxw, t("Si sente da", "Playing through"), card.as_deref().unwrap_or(t("nessuna riconosciuta", "none recognised")));
    if card.is_none() {
        sentence(c, hits, x, y, maxw, &[(t("Nella macchina virtuale scegli una scheda Intel HD Audio.", "In the virtual machine choose an Intel HD Audio card."), None)], C_WARN());
    } else {
        button(c, hits, x, y + 6, t("Prova il suono", "Test the sound"), Action::Panel(Pa::Chime), false);
    }
}

fn disks(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32) {
    let (installed, sys, data) = vfs::with(|v| (v.installed, v.system.as_ref().and_then(|f| f.usage().ok()), v.data.as_ref().map(|d| (d.total_bytes(), d.total_bytes() - d.free_bytes()))));
    for (name, u) in [(t("Sistema e programmi installati", "System and installed programs"), sys), (t("Dati", "Data"), data)] {
        let Some((total, used)) = u else { continue };
        c.text(x, y, name, C_TEXT());
        let s = tf!("{} usati su {}", "{} of {} used", human(used), human(total));
        c.text(x + maxw - text_width(&s), y, &s, C_DIM());
        c.round_rect(x, y + 24, maxw, 8, 4, C_BORDER());
        let pct = (used * 100 / total.max(1)) as i32;
        c.round_rect(x, y + 24, (maxw * pct / 100).max(8), 8, 4, if pct > 90 { C_ERR() } else { settings::accent() });
        y += 48;
    }
    y = heading(c, x, y, t("Dischi collegati", "Connected disks"));
    for d in crate::ide::DRIVES.lock().iter().take(6) {
        let v = if d.kind == crate::ide::Kind::Ata { human(d.sectors * 512) } else { t("lettore CD", "CD drive").into() };
        y = fact(c, x, y, maxw, d.bus_name(), &format!("{}, {}", d.model.trim(), v));
    }
    let bw = button(c, hits, x, y + 4, t("Apri Utilità disco", "Open Disk utility"), Action::Open(Kind::Disks), false);
    button(c, hits, x + bw + 8, y + 4, t("Gestione periferiche", "Device manager"), Action::Open(Kind::Devices), false);
    y += 44;
    y = heading(c, x, y, t("Installazione", "Installation"));
    if installed {
        y = sentence(c, hits, x, y, maxw, &[(t("Il sistema è installato su questo computer.", "The system is installed on this computer."), None)], C_OK());
        raid_state(c, hits, st, x, y, maxw);
        return;
    }
    y = sentence(c, hits, x, y, maxw, &[(t("Il sistema sta girando dal CD o dalla chiavetta: ciò che salvi resta in memoria e si perde allo spegnimento.", "The system is running from the CD or USB stick: what you save stays in memory and is lost at shutdown."), None)], C_WARN());
    if let Some((text, pct)) = install::progress_text() {
        y = sentence(c, hits, x, y, maxw, &[(&text, None)], if pct == 0 { C_ERR() } else if pct == 100 { C_OK() } else { C_TEXT() });
    }
    button(c, hits, x, y + 6, t("Installa Wolmuti OS", "Install Wolmuti OS"), Action::HelloInstall, true);
}

/// Lo stato del RAID e, se manca un disco, con che cosa sostituirlo.
fn raid_state(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, y: i32, maxw: i32) {
    let Some(r) = crate::raid::report() else { return };
    let mut y = heading(c, x, y + 8, "RAID");
    y = fact(c, x, y, maxw, &tf!("Livello {}", "Level {}", r.level), &tf!("a posto {} di {} dischi", "{} of {} disks healthy", r.alive, r.disks));
    if let Some(p) = r.sync {
        y = sentence(c, hits, x, y, maxw, &[(&tf!("Riallineo le copie: {}%. Puoi usare il computer.", "Aligning the copies: {}%. You can use the computer.", p), None)], C_TEXT());
    } else if r.alive < r.disks {
        y = sentence(c, hits, x, y, maxw, &[(t("Un disco non risponde più. I dati sono salvi, ma un altro guasto li farebbe perdere: spegni, sostituisci il disco e torna qui.", "A disk no longer responds. Your data is safe, but another failure would lose it: shut down, replace the disk and come back here."), None)], C_WARN());
        // Un disco non ancora nel gruppo.
        if let Some(d) = install::targets().iter().find(|d| !crate::raid::uses(d.id) && d.usb.is_none()) {
            let what = format!("{}, {}", d.model.trim(), human(d.sectors * 512));
            if st.confirm {
                y = sentence(c, hits, x, y, maxw, &[(&tf!("Tutto il contenuto di {} verrà cancellato.", "Everything on {} will be erased.", what), None)], C_WARN());
                let bw = button(c, hits, x, y, t("Cancella e aggiungi", "Erase and add"), Action::Setup(installa::Su::Repair(d.id)), true);
                button(c, hits, x + bw + 10, y, t("Annulla", "Cancel"), Action::DiskAsk(false), false);
            } else {
                button(c, hits, x, y, &tf!("Aggiungi {} al RAID", "Add {} to the RAID", what), Action::DiskAsk(true), true);
            }
        }
    }
}

fn clock(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    let d = time::now_local();
    c.write(Font::Title, x, y, &format!("{:02}/{:02}/{}   {:02}:{:02}:{:02}", d.day, d.month, d.year, d.hour, d.minute, d.second), settings::accent());
    y += 50;
    y = heading(c, x, y, t("Fuso orario", "Time zone"));
    let (zone, server) = {
        let s = SETTINGS.lock();
        (time::ZONES[s.zone], s.clock_server.clone())
    };
    y = stepper(c, hits, x, y, 280, t(zone.1, zone.2), Pa::Zone(false), Pa::Zone(true));
    y = sentence(c, hits, x, y, maxw, &[(t("L'ora legale cambia da sola.", "Daylight saving time changes by itself."), None)], C_DIM()) + 10;
    y = heading(c, x, y, t("Ora esatta da internet", "Exact time from the internet"));
    let text = if server.is_empty() {
        t("Spenta: vale l'orologio del computer.", "Off: the computer clock is used.").into()
    } else if time::synced() {
        tf!("L'ora arriva da {server}.", "Time comes from {server}.")
    } else {
        tf!("Server: {server}. Non ancora aggiornata: vale l'orologio del computer.", "Server: {server}. Not updated yet: the computer clock is used.")
    };
    y = sentence(c, hits, x, y, maxw, &[(&text, None)], C_TEXT());
    let bw = button(c, hits, x, y, t("Aggiorna l'ora adesso", "Update time now"), Action::Panel(Pa::SyncNow), !server.is_empty());
    button(c, hits, x + bw + 8, y, t("Cambia server…", "Change server…"), Action::Panel(Pa::Server), false);
}

fn updates(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    y = fact(c, x, y, maxw, t("Sistema", "System"), install::VERSION);
    let v = launch::version_text();
    y = fact(c, x, y, maxw, t("Applicazioni", "Applications"), if v.is_empty() { t("assenti", "missing") } else { &v }) + 8;
    let daily = SETTINGS.lock().daily;
    y = sentence(
        c, hits, x, y, maxw,
        &[(t("Il controllo quotidiano è", "The daily check is"), None), (if daily { t("acceso", "on") } else { t("spento", "off") }, Some(Action::Daily)), (t(". Si installano solo aggiornamenti firmati, e si può tornare alla versione precedente.", ". Only signed updates are installed, and you can go back to the previous version."), None)],
        C_TEXT(),
    ) + 6;
    button(c, hits, x, y, t("Aggiorna ora", "Update now"), Action::Open(Kind::Update), true);
    y += 52;
    y = heading(c, x, y, t("Programmi dello Store", "Store programs"));
    let when = match crate::negozio::auto_age() {
        None => String::from(t("Mai aggiornati finora.", "Never updated so far.")),
        Some(0) => String::from(t("Ultimo aggiornamento: oggi.", "Last update: today.")),
        Some(n) => tf!("Ultimo aggiornamento: {} giorni fa.", "Last update: {} days ago.", n),
    };
    y = option(c, hits, x, y, maxw, t("Aggiornali da soli, una volta alla settimana", "Update them automatically, once a week"), &format!("{} {}", t("Scarica le versioni nuove e le correzioni di sicurezza mentre lavori, dagli stessi archivi da cui sono arrivati. Quando vuoi puoi farlo a mano dallo Store.", "Downloads new versions and security fixes while you work, from the same archives they came from. You can do it by hand from the Store at any time."), when), crate::negozio::auto(), Pa::ShopAuto) - 40;
    if crate::nuovo::possible() {
        y += 52;
        y = heading(c, x, y, t("Riporta il sistema come nuovo", "Reset the system as new"));
        y = sentence(c, hits, x, y, maxw, &[(t("Se il sistema non va più bene: toglie i programmi installati e le impostazioni, e lascia dove sono gli utenti e tutto quello che c'è in Dati. Poi i programmi si rimettono dallo Store.", "If the system no longer works well: it removes the installed programs and the settings, and leaves the users and everything in Data where they are. Programs can then be installed again from the Store."), None)], C_DIM()) + 6;
        button(c, hits, x, y, t("Riporta come nuovo…", "Reset as new…"), Action::Panel(Pa::Fresh), false);
    }
}

fn about(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    let nw = c.write(Font::Title, x, y, "Wolmuti OS", settings::accent());
    pill(c, x + nw + 10, y + 6, "BETA", 0x5BB8FF);
    y += 34;
    c.text(x, y, crate::pagine::tag(), C_WARN());
    y += 30;
    y = fact(c, x, y, maxw, t("Versione", "Version"), &format!("{} beta", install::VERSION));
    let mem = crate::memory::STATS.lock().total_usable / 1024 / 1024;
    y = fact(c, x, y, maxw, t("Processore", "Processor"), &tf!("{} core a {} MHz", "{} cores at {} MHz", crate::gdt::NCPU.load(Ordering::Relaxed), time::mhz()));
    if let Some(n) = crate::ospite::name() {
        y = fact(c, x, y, maxw, t("Macchina virtuale", "Virtual machine"), n);
    }
    y = fact(c, x, y, maxw, t("Memoria", "Memory"), &format!("{mem} MB"));
    let ms = interrupts::uptime_ms() / 1000;
    y = fact(c, x, y, maxw, t("Acceso da", "On for"), &format!("{}:{:02}:{:02}", ms / 3600, ms / 60 % 60, ms % 60));
    y = fact(c, x, y, maxw, t("Avviato da", "Started from"), if vfs::with(|v| v.installed) { t("disco", "disk") } else { t("CD o chiavetta, in prova", "CD or USB stick, trial mode") });
    y = fact(c, x, y, maxw, t("Licenza", "Licence"), t("GNU GPL versione 2, software libero", "GNU GPL version 2, free software")) + 8;
    y = sentence(c, hits, x, y, maxw, &[(t("Un sistema operativo nuovo, con un nucleo proprio scritto in Rust, che apre programmi Linux, Windows, Android e Mac.", "A new operating system, with its own kernel written in Rust, that opens Linux, Windows, Android and Mac programs."), None)], C_DIM());
    y = sentence(c, hits, x, y, maxw, &[(t("Viene fornito senza garanzia: usalo su computer o macchine virtuali di prova.", "It comes without warranty: use it on test computers or virtual machines."), None)], C_DIM()) + 8;
    let mut bx = x;
    bx += button(c, hits, bx, y, t("Licenze open source", "Open source licences"), Action::Page("about:licenze"), true) + 8;
    bx += button(c, hits, bx, y, t("Avviso legale", "Legal notice"), Action::Page("about:avviso"), false) + 8;
    bx += button(c, hits, bx, y, t("Manuale", "Manual"), Action::Page(t("about:manuale", "about:manual")), false) + 8;
    button(c, hits, bx, y, t("Feedback", "Feedback"), Action::Open(Kind::Feedback), false);
}

fn backup(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32) {
    use crate::backup;
    let mut bx = x;
    for (i, name) in [t("Documenti", "Documents"), t("Tutto il computer", "The whole computer")].iter().enumerate() {
        bx += button(c, hits, bx, y, name, Action::Panel(Pa::CopyTab(i)), st.copy_tab == i) + 8;
    }
    y += 44;
    if st.copy_tab == 1 {
        return whole(c, hits, st, x, y, maxw);
    }
    let b = backup::config();
    y = sentence(c, hits, x, y, maxw, &[(t("Copia i tuoi documenti su una chiavetta, un disco esterno o una cartella di rete. Dopo la prima volta copia solo ciò che è cambiato, e di ogni file cambiato tiene anche la versione di prima.", "Copies your documents to a USB stick, an external disk or a network folder. After the first time it copies only what changed, and it also keeps the previous version of each changed file."), None)], C_TEXT()) + 8;
    y = heading(c, x, y, t("Dove", "Where"));
    if st.places.is_empty() {
        y = sentence(c, hits, x, y, maxw, &[(t("Collega una chiavetta o un disco. Per una cartella di rete aprila prima in Esplora, poi torna qui.", "Plug in a USB stick or disk. For a network folder, open it in the file manager first, then come back here."), None)], C_WARN());
    }
    y = pick_place(c, hits, st, x, y, maxw, &b.place, Pa::Place);
    y = heading(c, x, y + 8, t("Quando", "When"));
    let mut bx = x;
    for (n, i, e) in backup::EVERY {
        bx += button(c, hits, bx, y, t(i, e), Action::Panel(Pa::Every(n)), b.every == n) + 8;
    }
    y += 40;
    y = option(c, hits, x, y, maxw, t("Anche la cartella Scaricati", "The Downloads folder too"), t("Può essere grande: spegnila per risparmiare spazio.", "It can be large: turn it off to save space."), b.downloads, Pa::Downloads);
    y = fact(c, x, y, maxw, t("Ultima copia", "Last backup"), &backup::last_text()) + 8;
    if let Some(p) = crate::copia::progress() {
        y = sentence(c, hits, x, y, maxw, &[(&p, None)], settings::accent());
        button(c, hits, x, y, t("Interrompi", "Stop"), Action::FileStop, false);
    } else {
        let bw = button(c, hits, x, y, t("Fai la copia adesso", "Back up now"), Action::Panel(Pa::Backup), true);
        button(c, hits, x + bw + 8, y, t("Riprendi i file mancanti", "Restore missing files"), Action::Panel(Pa::Recover), false);
        y = heading(c, x, y + 52, t("Da un altro computer", "From another computer"));
        y = sentence(c, hits, x, y, maxw, &[(t("Porta qui documenti, foto, musica e video del vecchio computer: collega il suo disco (o una chiavetta con le sue cartelle), oppure apri in Esplora la sua cartella di rete. Programmi e impostazioni non si portano.", "Bring the documents, photos, music and videos of the old computer here: plug in its disk (or a stick with its folders), or open its network folder in the file manager. Programs and settings are not carried over."), None)], C_DIM());
        button(c, hits, x, y, t("Porta i file dal vecchio computer…", "Bring the files from the old computer…"), Action::Panel(Pa::MoveIn), false);
    }
}

/// I posti dove salvare, con quello scelto.
fn pick_place(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32, now: &str, a: fn(usize) -> Pa) -> i32 {
    for (i, p) in st.places.iter().take(4).enumerate() {
        let on = p == now;
        c.circle((x + 9) * 4, (y + 9) * 4, 28, 6, if on { settings::accent() } else { C_DIM() });
        if on {
            c.circle((x + 9) * 4, (y + 9) * 4, 14, 0, settings::accent());
        }
        c.text(x + 28, y + 1, &gfx::fit(Font::Ui, p, maxw - 28), if on { C_TEXT() } else { C_DIM() });
        hits.push(Hit { x, y: y - 4, w: maxw, h: 26, a: Action::Panel(a(i)) });
        y += 28;
    }
    y
}

/// La copia dell'intero computer.
fn whole(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32) {
    use crate::intera;
    let b = intera::config();
    if !vfs::with(|v| v.installed) {
        sentence(c, hits, x, y, maxw, &[(t("Qui si copia un computer con Wolmuti OS installato. Per riportare una copia su un disco apri Installa sul computer e scegli Ripristina una copia.", "This copies a computer with Wolmuti OS installed. To bring a copy back to a disk, open Install on this computer and choose Restore a copy."), None)], C_TEXT());
        return;
    }
    y = sentence(c, hits, x, y, maxw, &[(t("Copia sistema, programmi, impostazioni e documenti di tutti gli utenti, mentre continui a lavorare. Se il disco si rompe riporti tutto su uno nuovo partendo dal CD.", "Copies the system, programs, settings and documents of all users while you keep working. If the disk breaks, start from the CD and bring everything back to a new one."), None)], C_TEXT()) + 4;
    if st.places.is_empty() {
        y = sentence(c, hits, x, y, maxw, &[(t("Collega un disco esterno. Per una cartella di rete aprila prima in Esplora, poi torna qui.", "Plug in an external disk. For a network folder, open it in the file manager first, then come back here."), None)], C_WARN());
    }
    y = pick_place(c, hits, st, x, y + 4, maxw, &b.place, Pa::WholePlace) + 6;
    let mut bx = x;
    for (n, i, e) in crate::backup::EVERY {
        bx += button(c, hits, bx, y, t(i, e), Action::Panel(Pa::WholeEvery(n)), b.every == n) + 8;
    }
    (bx, y) = (x, y + 34);
    for n in intera::KEEP {
        bx += button(c, hits, bx, y, &tf!("Tieni {} copie", "Keep {} copies", n), Action::Panel(Pa::WholeKeep(n)), b.keep == n) + 8;
    }
    y += 40;
    let k = if b.locked() { t("Cambia la password…", "Change the password…") } else { t("Metti una password…", "Set a password…") };
    let bw = button(c, hits, x, y, k, Action::Panel(Pa::WholeKey), false);
    c.text(x + bw + 12, y + 4, &gfx::fit(Font::Ui, if b.locked() { t("La copia è cifrata.", "The copy is encrypted.") } else { t("Senza password chi ha il disco legge tutto.", "Without a password, whoever has the disk can read everything.") }, maxw - bw - 12), if b.locked() { C_OK() } else { C_WARN() });
    y += 38;
    y = fact(c, x, y, maxw, t("Ultima copia", "Last copy"), &intera::last_text()) + 6;
    if let Some(p) = intera::progress() {
        y = sentence(c, hits, x, y, maxw, &[(&p, None)], settings::accent());
        button(c, hits, x, y, t("Interrompi", "Stop"), Action::Panel(Pa::WholeStop), false);
        return;
    }
    let bw = button(c, hits, x, y, t("Copia adesso", "Copy now"), Action::Panel(Pa::WholeNow), true);
    if !st.points.is_empty() {
        button(c, hits, x + bw + 8, y, t("Controlla l'ultima", "Check the latest"), Action::Panel(Pa::WholeCheck), false);
        y = heading(c, x, y + 42, t("Riprendi un documento da una copia", "Get a document back from a copy"));
        for (i, p) in st.points.iter().take(4).enumerate() {
            c.text(x, y + 4, &gfx::fit(Font::Ui, &p.text(), maxw - 90), C_TEXT());
            let s = t("Apri", "Open");
            button(c, hits, x + maxw - text_width(s) - 20, y, s, Action::Panel(Pa::WholeOpen(i)), false);
            y += 30;
        }
    }
}

fn printers(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, maxw: i32) {
    y = sentence(c, hits, x, y, maxw, &[(t("Le stampanti in rete degli ultimi anni (AirPrint, IPP Everywhere o Mopria) funzionano senza driver. Anche con il cavo USB: basta attaccarle.", "Network printers of recent years (AirPrint, IPP Everywhere or Mopria) work without drivers. By USB cable too: just plug them in."), None)], C_TEXT()) + 8;
    let l = crate::stampa::printers();
    for (i, p) in l.iter().take(6).enumerate() {
        c.icon(Icon::Printer, x, y - 2, if i == 0 { settings::accent() } else { C_DIM() });
        let mut rx = x + maxw;
        let mut put = |c: &mut Canvas, s: &str, a: Pa| {
            rx -= button_width(s);
            button(c, hits, rx, y - 2, s, Action::Panel(a), false);
            rx -= 6;
        };
        put(c, t("Togli", "Remove"), Pa::NoPrinter(i));
        if i > 0 {
            put(c, t("Usa questa", "Use this one"), Pa::Prefer(i));
        }
        c.text(x + 34, y - 3, &gfx::fit(Font::Ui, &p.name, rx - x - 40), C_TEXT());
        c.write(Font::Small, x + 34, y + 15, &if i == 0 { tf!("Predefinita - {}", "Default - {}", p.at) } else { p.at.clone() }, C_DIM());
        y += 44;
    }
    if l.is_empty() {
        y = sentence(c, hits, x, y, maxw, &[(t("Nessuna stampante.", "No printers."), None)], C_DIM());
    }
    let bw = button(c, hits, x, y, t("Cerca nella rete", "Search the network"), Action::Panel(Pa::FindPrinters), l.is_empty());
    button(c, hits, x + bw + 8, y, t("Aggiungi con l'indirizzo…", "Add by address…"), Action::Panel(Pa::AddPrinter), false);
    y += 44;
    sentence(c, hits, x, y, maxw, &[(t("Per stampare: in Esplora scegli un'immagine, un PDF o un testo e premi Stampa. Dagli altri programmi salva in PDF e stampa quello.", "To print: in the file manager pick an image, a PDF or a text and press Print. From other programs, save as PDF and print that."), None)], C_DIM());
}

fn shares(c: &mut Canvas, hits: &mut Vec<Hit>, st: &PanelState, x: i32, mut y: i32, maxw: i32, bottom: i32) {
    use crate::condividi::{self, Right};
    let on = condividi::enabled();
    let l = condividi::shares();
    let users = utenti::list();
    y = option(c, hits, x, y, maxw, t("Condividi con gli altri computer", "Share with other computers"), t("Chi è nella tua rete apre le cartelle scelte qui, con il suo nome e la sua password di rete.", "People on your network open the folders chosen here, with their name and network password."), on, Pa::ShareOn);
    if on {
        let at = condividi::address();
        y = fact(c, x, y, maxw, t("Da Windows, in Esplora file", "From Windows, in File Explorer"), &format!("\\\\{at}"));
        y = fact(c, x, y, maxw, t("Da Mac e Linux", "From Mac and Linux"), &format!("smb://{at}"));
        let g = condividi::guests();
        if !g.is_empty() {
            y = fact(c, x, y, maxw, t("Collegati adesso", "Connected now"), &g.iter().map(|g| format!("{} ({})", g.0, g.1)).collect::<Vec<_>>().join(", "));
        }
    }
    y = heading(c, x, y + 6, t("Password di rete", "Network passwords"));
    let mut bx = x;
    for u in &users {
        let ok = condividi::has_key(u.uid);
        let label = format!("{}: {}", gfx::fit(Font::Ui, &u.name, 120), if ok { t("cambia", "change") } else { t("scegli…", "choose…") });
        if bx + button_width(&label) > x + maxw {
            (bx, y) = (x, y + 32);
        }
        bx += button(c, hits, bx, y, &label, Action::Panel(Pa::NetPassword(u.uid)), !ok) + 8;
    }
    y = heading(c, x, y + 40, t("Cartelle", "Folders"));
    if l.is_empty() {
        y = sentence(c, hits, x, y, maxw, &[(t("Nessuna cartella condivisa. In Esplora scegline una dentro Dati e premi Condividi.", "No shared folders. In the file manager pick one inside Data and press Share."), None)], C_DIM());
    } else {
        c.write(Font::Small, x, y - 4, t("Tocca un nome per cambiare: non entra, legge, legge e scrive.", "Click a name to change it: no access, reads, reads and writes."), C_DIM());
        y += 18;
    }
    let n = scrollbar(c, st, y, bottom - 44, l.len() * 2) / 2;
    for (i, s) in l.iter().enumerate().skip(st.scroll / 2).take(n.max(1)) {
        c.icon(Icon::Folder, x, y - 2, settings::accent());
        let del = t("Togli", "Remove");
        let rx = x + maxw - text_width(del) - 20;
        button(c, hits, rx, y - 2, del, Action::Panel(Pa::Unshare(i)), false);
        let nw = c.write(Font::Bold, x + 32, y + 2, &gfx::fit(Font::Bold, &s.name, 200), C_TEXT());
        c.write(Font::Small, x + 44 + nw, y + 5, &gfx::fit(Font::Small, &format!("Dati{}", s.path), rx - x - nw - 56), C_DIM());
        let mut px = x + 32;
        for u in &users {
            let (word, color) = match s.right(u.uid) {
                Right::None => (t("non entra", "no access"), C_DIM()),
                Right::Read => (t("legge", "reads"), C_WARN()),
                Right::Write => (t("legge e scrive", "reads and writes"), C_OK()),
            };
            let label = format!("{}: {word}", gfx::fit(Font::Small, &u.name, 110));
            let w = width(Font::Small, &label) + 14;
            if px + w > x + maxw {
                break;
            }
            pill(c, px, y + 26, &label, color);
            hits.push(Hit { x: px, y: y + 24, w, h: 22, a: Action::Panel(Pa::ShareWho(i, u.uid)) });
            px += w + 6;
        }
        y += ROW * 2;
    }
    button(c, hits, x, y + 2, t("+ Scegli una cartella in Esplora", "+ Pick a folder in the file manager"), Action::Panel(Pa::ShareNew), l.is_empty());
}

// ---------------- azioni ----------------

impl Gui {
    pub(super) fn panel_section(&mut self, i: usize) {
        self.panel.section = i;
        self.panel.scroll = 0;
        self.panel.confirm = false;
        self.panel.message.0.clear();
        self.panel_reload();
    }

    /// Rilegge cio' che la sezione mostra e che non si puo' leggere mentre si disegna.
    pub(super) fn panel_reload(&mut self) {
        self.jobs.programs |= self.panel.section == PROGRAMS;
        self.jobs.copies |= self.panel.section == PROTECT;
        if self.panel.section == BACKUP {
            self.panel.places = crate::backup::places(&self.files.cwd);
            let now = crate::intera::config().place;
            if !now.is_empty() && !self.panel.places.contains(&now) {
                self.panel.places.push(now);
            }
            if self.panel.copy_tab == 1 {
                self.panel.points = crate::intera::points(&crate::intera::places(&self.files.cwd));
            }
        }
        self.stale(Kind::Panel);
    }

    pub(super) fn panel_scroll(&mut self, by: i32) {
        let (total, n) = self.panel.rows.get();
        self.panel.scroll = (self.panel.scroll as i32 + by).clamp(0, total.saturating_sub(n) as i32) as usize;
        self.stale(Kind::Panel);
    }

    /// Salva le impostazioni e lo dice.
    pub(super) fn save_settings(&mut self) {
        self.panel.message = match settings::save() {
            Ok(_) if vfs::with(|v| v.installed) => (t("Salvato.", "Saved.").into(), C_OK()),
            Ok(_) => (t("Salvato in memoria: finché non installi il sistema non resta dopo lo spegnimento.", "Saved in memory: until you install the system it is lost at shutdown.").into(), C_DIM()),
            Err(e) => (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR()),
        };
    }

    pub(super) fn panel_act(&mut self, a: Pa) {
        use super::dialogo::{Dialog, What};
        let admin = utenti::current().admin;
        let program = |g: &Gui, i: usize| g.panel.programs.as_ref().and_then(|l| l.get(i)).cloned();
        let name_of = |id: u32| utenti::list().into_iter().find(|u| u.uid == id).map(|u| u.name).unwrap_or_default();
        let ok = || String::from(t("Conferma", "Confirm"));
        let cancel = || String::from(t("Annulla", "Cancel"));
        self.panel.message.0.clear();
        match a {
            Pa::Section(i) => self.panel_section(i),
            Pa::Lock => self.lock(),
            Pa::Logout => {
                let mut d = Dialog::new(What::Logout, t("Esci", "Sign out"), t("I programmi aperti si chiudono. I documenti non salvati si perdono.", "Open programs will close. Unsaved documents will be lost."));
                d.buttons = alloc::vec![String::from(t("Esci", "Sign out")), cancel()];
                self.dialog_open(d);
            }
            Pa::NewUser if admin => {
                let mut d = Dialog::new(What::NewUser, t("Nuovo utente", "New user"), t("La password si può lasciare vuota. Per renderlo amministratore usa poi il pulsante accanto al suo nome.", "The password can be empty. To make them an administrator, use the button next to their name afterwards."));
                d.field(t("Nome", "Name"), "", false);
                d.field(t("Password", "Password"), "", true);
                d.field(t("Ripeti la password", "Repeat the password"), "", true);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::Password(id) if admin || id == utenti::uid() => {
                let mut d = Dialog::new(What::Password(id), &tf!("Password di {}", "Password for {}", name_of(id)), t("Lascia vuoto per togliere la password.", "Leave empty to remove the password."));
                d.field(t("Nuova password", "New password"), "", true);
                d.field(t("Ripeti la password", "Repeat the password"), "", true);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::RenameUser(id) if admin || id == utenti::uid() => {
                let mut d = Dialog::new(What::RenameUser(id), t("Cambia nome", "Rename"), "");
                d.field(t("Nome", "Name"), &name_of(id), false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::Vault => {
                let u = utenti::current();
                if !u.locked() {
                    self.panel.message = (t("Prima scegli una password: senza, cifrare non serve.", "First choose a password: without one, encryption is useless.").into(), C_WARN());
                    return;
                }
                let on = crate::cassaforte::active();
                let mut d = if on {
                    Dialog::new(What::VaultOff, t("Togli la cifratura", "Remove the encryption"), t("I programmi si chiudono. Al prossimo ingresso i documenti tornano leggibili anche da altri sistemi.", "The programs close. At the next sign-in the documents become readable from other systems too."))
                } else {
                    Dialog::new(What::Vault, t("Cifra i documenti", "Encrypt the documents"), t("I tuoi documenti e i dati dei tuoi programmi si apriranno solo con la password. Chi legge il disco da un altro computer non vedrà niente, e nemmeno tu da Windows o macOS. Prima fai una copia dei documenti importanti.", "Your documents and your programs' data will open only with your password. Anyone reading the disk from another computer will see nothing, and neither will you from Windows or macOS. First make a copy of important documents."))
                };
                d.field(t("La tua password", "Your password"), "", true);
                d.buttons = alloc::vec![t("Continua", "Continue").into(), cancel()];
                self.dialog_open(d);
            }
            Pa::ShopAuto if admin => {
                let on = !crate::negozio::auto();
                self.panel_say(crate::negozio::set_auto(on), if on { t("I programmi dello Store si aggiornano da soli.", "Store programs update automatically.") } else { t("I programmi dello Store si aggiornano solo a mano.", "Store programs are updated only by hand.") });
            }
            Pa::Fresh if admin => {
                let mut d = Dialog::new(What::Fresh, t("Riporta il sistema come nuovo", "Reset the system as new"), t("Verranno tolti: tutti i programmi presi dallo Store o installati a mano (Linux, Windows, Mac, Android) con i loro dati, le impostazioni, le reti Wi-Fi salvate, la VPN, le cartelle condivise e le stampanti. Restano: gli utenti con le loro password, i documenti in Dati, il Portachiavi, le note e il calendario. Il computer si riavvia subito: salva prima il lavoro aperto. Per confermare scrivi NUOVO.", "These will be removed: every program taken from the Store or installed by hand (Linux, Windows, Mac, Android) with its data, the settings, the saved Wi-Fi networks, the VPN, the shared folders and the printers. These stay: the users with their passwords, the documents in Data, the Keyring, the notes and the calendar. The computer restarts at once: save your open work first. To confirm type NEW."));
                d.field(t("Conferma", "Confirm"), "", false);
                d.buttons = alloc::vec![t("Riporta come nuovo e riavvia", "Reset as new and restart").into(), t("Annulla", "Cancel").into()];
                self.dialog_open(d);
            }
            Pa::Remote if admin => {
                let on = !crate::lontano::enabled();
                self.panel_say(crate::lontano::set_on(on), if on { t("Desktop remoto acceso.", "Remote desktop on.") } else { t("Desktop remoto spento.", "Remote desktop off.") });
            }
            Pa::RemotePassword if admin => {
                let mut d = Dialog::new(What::RemotePassword, t("Password del desktop remoto", "Remote desktop password"), t("Esattamente otto caratteri: lettere senza accenti, cifre e segni. Chi è collegato adesso viene scollegato.", "Exactly eight characters: unaccented letters, digits and signs. Whoever is connected now is disconnected."));
                d.field("Password", &crate::lontano::password(), false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::RemoteDrop if admin => {
                crate::lontano::drop_guest();
                self.panel_say(Ok(()), t("Scollegato.", "Disconnected."));
            }
            Pa::Vpn(on) if admin => {
                self.panel.message = (t("Un momento…", "One moment…").into(), C_DIM());
                crate::servizi::push(crate::servizi::Job::Vpn(on));
            }
            Pa::VpnFile if admin => {
                let mut d = Dialog::new(What::VpnFile, t("File della VPN", "VPN file"), t("Scrivi dove si trova il file .conf di WireGuard, per esempio /dati/Scaricati/casa.conf. Dentro c'è una chiave privata: dopo averlo importato puoi cancellarlo.", "Type where the WireGuard .conf file is, for example /dati/Scaricati/casa.conf. It holds a private key: after importing it you can delete it."));
                d.field(t("Percorso del file", "Path of the file"), "/dati/Scaricati/", false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::VpnForget if admin => {
                crate::vpn::forget();
                crate::muro::set_vpn(false);
                self.panel.message = (t("Configurazione della VPN tolta.", "VPN configuration removed.").into(), C_OK());
            }
            Pa::Wall if admin => {
                let on = !crate::muro::on();
                self.panel_say(crate::muro::set_on(on), if on { t("Firewall acceso.", "Firewall on.") } else { t("Firewall spento: dalla rete si può arrivare a tutti i programmi in ascolto.", "Firewall off: every listening program can be reached from the network.") });
            }
            Pa::WallPorts if admin => {
                let mut d = Dialog::new(What::WallPorts, t("Porte aperte", "Open ports"), t("I numeri delle porte a cui si può arrivare da fuori, separati da virgole (per esempio 8080, 51413). Vuoto: nessuna.", "The numbers of the ports reachable from outside, separated by commas (for example 8080, 51413). Empty: none."));
                d.field(t("Porte", "Ports"), &crate::muro::ports().iter().map(|p| format!("{p}")).collect::<Vec<_>>().join(", "), false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::Guest if admin => {
                let on = !utenti::guest_on();
                self.panel_say(utenti::set_guest(on), if on { t("Utente ospite creato: entra senza password e quando esce non resta niente di suo.", "Guest user created: signs in without a password and nothing is kept on sign out.") } else { t("Utente ospite tolto.", "Guest user removed.") });
            }
            Pa::Limits(id) if admin => {
                let l = crate::genitori::get(id);
                let mut d = Dialog::new(What::Limits(id), &tf!("Limiti per {}", "Limits for {}", name_of(id)), t("Fuori orario o a tempo finito l'utente non entra; cinque minuti prima della fine riceve un avviso, poi i suoi programmi si chiudono. Lascia vuoto per non mettere limiti.", "Outside the hours or when time is up the user cannot sign in; five minutes before the end a notice appears, then the programs are closed. Leave empty for no limit."));
                d.field(t("Orario permesso (per esempio 8:00-20:30)", "Allowed hours (for example 8:00-20:30)"), &l.hours(), false);
                d.field(t("Minuti al giorno", "Minutes a day"), &if l.daily == 0 { String::new() } else { format!("{}", l.daily) }, false);
                d.field(t("Internet (sì o no)", "Internet (yes or no)"), if l.net { t("sì", "yes") } else { "no" }, false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::ToggleAdmin(id) if admin => {
                let on = utenti::list().iter().any(|u| u.uid == id && u.admin);
                self.panel_say(utenti::set_admin(id, !on), t("Fatto.", "Done."));
            }
            Pa::RemoveUser(id) if admin => {
                let mut d = Dialog::new(What::RemoveUser(id), t("Elimina utente", "Delete user"), &tf!("{} non potrà più entrare. I suoi documenti restano nella cartella Utenti di Dati.", "{} will no longer be able to sign in. Their documents stay in the Utenti folder in Data.", name_of(id)));
                d.buttons = alloc::vec![String::from(t("Elimina", "Delete")), cancel()];
                self.dialog_open(d);
            }
            Pa::NewUser | Pa::Password(_) | Pa::RenameUser(_) | Pa::ToggleAdmin(_) | Pa::RemoveUser(_) | Pa::Guest | Pa::Limits(_) | Pa::Fresh | Pa::ShopAuto | Pa::Remote | Pa::RemotePassword | Pa::RemoteDrop | Pa::Vpn(_) | Pa::VpnFile | Pa::VpnForget | Pa::Wall | Pa::WallPorts => {
                self.panel.message = (t("Serve un amministratore.", "An administrator is needed.").into(), C_WARN());
            }
            Pa::Run(i) => {
                if let Some(p) = program(self, i) {
                    self.open(&p.name, p.run);
                }
            }
            Pa::Uninstall(i) => {
                let Some(p) = program(self, i) else { return };
                let text = match p.remove {
                    Remove::Hide => tf!("{} fa parte del sistema: sparisce dal menu ma non libera spazio, e si può rimettere quando vuoi.", "{} is part of the system: it leaves the menu but frees no space, and you can bring it back any time.", p.name),
                    _ => tf!("{} (programma {}) verrà cancellato da questo computer. I tuoi documenti non si toccano.", "{} ({} program) will be deleted from this computer. Your documents are not touched.", p.name, p.origin.name()),
                };
                let shop = matches!(p.remove, Remove::Shop(_));
                let mut d = Dialog::new(What::Uninstall(p), t("Disinstalla", "Uninstall"), &text);
                d.buttons = alloc::vec![String::from(t("Togli", "Remove")), cancel()];
                if shop {
                    d.buttons.insert(1, t("Togli anche le impostazioni", "Remove the settings too").into());
                }
                self.dialog_open(d);
            }
            Pa::Unhide(i) | Pa::Auto(i) => {
                let Some(p) = program(self, i) else { return };
                {
                    let mut s = SETTINGS.lock();
                    let l = if matches!(a, Pa::Unhide(_)) { &mut s.hidden } else { &mut s.autostart };
                    if l.contains(&p.id) {
                        l.retain(|x| *x != p.id);
                    } else {
                        l.push(p.id);
                    }
                }
                self.save_settings();
                self.jobs.programs = true;
            }
            Pa::Grant(i, k) => {
                if let Some((id, _, g)) = guardia::table().get(i) {
                    guardia::set(id, k, (g[k] + 1) % 3);
                }
            }
            Pa::Forget(i) => {
                if let Some((id, ..)) = guardia::table().get(i) {
                    guardia::forget(id);
                }
            }
            Pa::Warn | Pa::Wine | Pa::Protect | Pa::NetSpeed => {
                {
                    let mut s = SETTINGS.lock();
                    let v = match a {
                        Pa::Warn => &mut s.warn,
                        Pa::Wine => &mut s.wine,
                        Pa::NetSpeed => &mut s.net_speed,
                        _ => &mut s.protect,
                    };
                    *v = !*v;
                }
                self.save_settings();
            }
            Pa::RestoreWave => servizi::push(Job::RestoreWave),
            Pa::Virus => self.open("Antivirus", alloc::vec![String::from("osu-antivirus"), String::from("/dati")]),
            Pa::Restore(i) => {
                if let Some(f) = self.panel.copies.get(i) {
                    servizi::push(Job::Restore(f.file.clone()));
                }
            }
            Pa::Place(i) => {
                if let Some(p) = self.panel.places.get(i).cloned() {
                    self.panel_say(crate::backup::set(crate::backup::Config { place: p, last: 0, ..crate::backup::config() }), t("Scelto.", "Chosen."));
                }
            }
            Pa::Every(n) => self.panel_say(crate::backup::set(crate::backup::Config { every: n, ..crate::backup::config() }), t("Salvato.", "Saved.")),
            Pa::Downloads => {
                let c = crate::backup::config();
                self.panel_say(crate::backup::set(crate::backup::Config { downloads: !c.downloads, ..c }), t("Salvato.", "Saved."));
            }
            Pa::MoveIn => {
                let found = crate::trasloco::find(&self.files.cwd);
                if found.is_empty() {
                    self.panel.message = (t("Non trovo cartelle personali (Documenti, Immagini, Musica…) da portare. Collega il disco del vecchio computer, oppure apri la sua cartella di rete in Esplora e torna qui. Senza cavi: apri «Telefono» e scrivi il suo indirizzo nel browser del vecchio computer.", "I cannot find personal folders (Documents, Pictures, Music…) to bring. Plug in the old computer's disk, or open its network folder in the file manager and come back here. Without cables: open “Phone” and type its address in the old computer's browser.").into(), C_WARN());
                } else {
                    let mut text = String::from(t("Ho trovato queste cartelle. Vengono copiate nelle cartelle di questo computer; ciò che c'è già non viene toccato e sul vecchio disco non si cancella niente.", "I found these folders. They are copied into this computer's folders; what is already here is not touched and nothing is deleted on the old disk."));
                    for (i, s) in found.iter().take(8).enumerate() {
                        text.push_str(&format!("\n{}. {}: {}", i + 1, s.label, s.names.join(", ")));
                    }
                    let mut d = Dialog::new(What::MoveIn, t("Porta i file dal vecchio computer", "Bring the files from the old computer"), &text);
                    if found.len() > 1 {
                        d.field(t("Numero da portare", "Number to bring"), "1", false);
                    }
                    d.buttons = alloc::vec![t("Porta qui", "Bring here").into(), t("Annulla", "Cancel").into()];
                    self.dialog_open(d);
                }
            }
            Pa::Backup | Pa::Recover => {
                let r = if matches!(a, Pa::Backup) { crate::backup::start() } else { crate::backup::restore() };
                if let Err(e) = r {
                    self.panel.message = (e, C_ERR());
                }
            }
            Pa::CopyTab(i) => {
                self.panel.copy_tab = i;
                self.panel_reload();
            }
            Pa::WholePlace(i) => {
                if let Some(p) = self.panel.places.get(i).cloned() {
                    self.panel_say(crate::intera::change(|c| (c.place, c.last) = (p, 0)), t("Scelto.", "Chosen."));
                }
            }
            Pa::WholeEvery(n) => self.panel_say(crate::intera::change(|c| c.every = n), t("Salvato.", "Saved.")),
            Pa::WholeKeep(n) => self.panel_say(crate::intera::change(|c| c.keep = n), t("Salvato.", "Saved.")),
            Pa::DiskKey if !admin => self.panel.message = (t("Serve un amministratore.", "An administrator is needed.").into(), C_ERR()),
            Pa::DiskKey => {
                let mut d = Dialog::new(What::DiskPassword, t("Password del disco", "Disk password"), t("È la password chiesta a ogni accensione, prima di tutto il resto. Al posto di quella di adesso puoi scrivere il codice di recupero. Il controllo dura qualche secondo.", "It is the password asked at every start, before anything else. Instead of the current one you can type the recovery code. The check takes a few seconds."));
                d.field(t("Password di adesso", "Current password"), "", true);
                d.field(t("Password nuova (almeno 8 caratteri)", "New password (at least 8 characters)"), "", true);
                d.field(t("Ripeti la password nuova", "Repeat the new password"), "", true);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::WholeKey if !admin => self.panel.message = (t("Serve un amministratore.", "An administrator is needed.").into(), C_ERR()),
            Pa::WholeKey => {
                let mut d = Dialog::new(What::CopyPassword, t("Password della copia", "Password of the copy"), t("Cifra le copie da qui in avanti e serve per ripristinarle: se la perdi non si recuperano. Le copie già fatte restano come sono. Vuota: nessuna cifratura.", "It encrypts copies from now on and is needed to restore them: if you lose it they cannot be recovered. Copies already made stay as they are. Empty: no encryption."));
                d.field(t("Password", "Password"), "", true);
                d.field(t("Ripeti la password", "Repeat the password"), "", true);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::WholeNow => self.panel.message = crate::intera::start().map_or_else(|e| (e, C_ERR()), |_| (String::new(), C_DIM())),
            Pa::WholeStop => {
                crate::intera::cancel();
                self.panel.message = (t("Copia interrotta.", "Copy stopped.").into(), C_DIM());
            }
            Pa::WholeCheck => {
                if let Some(p) = self.panel.points.first() {
                    self.panel.message = crate::intera::check(p, "").map_or_else(|e| (e, C_ERR()), |_| (String::new(), C_DIM()));
                }
            }
            Pa::WholeOpen(i) => {
                if let Some(p) = self.panel.points.get(i) {
                    match crate::intera::browse(p, "") {
                        Ok(dir) => {
                            self.go_to(&dir);
                            self.show(Kind::Files);
                        }
                        Err(e) => self.panel.message = (e, C_ERR()),
                    }
                }
            }
            Pa::AddPrinter => {
                let mut d = Dialog::new(What::Printer, t("Aggiungi una stampante", "Add a printer"), t("Scrivi il suo indirizzo nella rete, per esempio 192.168.1.20: di solito si legge nel suo menu Rete.", "Type its network address, for example 192.168.1.20: you usually find it in its Network menu."));
                d.field(t("Nome o indirizzo", "Name or address"), "", false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::FindPrinters => {
                self.panel.message = (t("Cerco le stampanti della rete…", "Looking for printers on the network…").into(), C_DIM());
                servizi::push(Job::FindPrinters);
            }
            Pa::Prefer(i) => self.panel_say(crate::stampa::prefer(i), t("Ora è la predefinita.", "It is now the default.")),
            Pa::NoPrinter(i) => self.panel_say(crate::stampa::remove(i), t("Tolta.", "Removed.")),
            Pa::Chime => crate::audio::chime(),
            Pa::NetTab(i) => {
                self.panel.net_tab = i;
                if i == 2 {
                    crate::dente::legame::seek();
                }
            }
            Pa::ShareNew => {
                self.go_to("/dati");
                self.show(Kind::Files);
                self.files.message = (t("Clicca una cartella, poi Condividi.", "Click a folder, then Share.").into(), C_TEXT());
            }
            // Ognuno sceglie la sua password; il resto spetta all'amministratore.
            Pa::NetPassword(id) if admin || id == utenti::uid() => {
                let mut d = Dialog::new(What::NetPassword(id), &tf!("Password di rete di {}", "Network password for {}", name_of(id)), t("Serve solo per aprire le cartelle condivise da un altro computer. Sceglila diversa da quella con cui entri qui, di almeno 8 caratteri. Vuota: niente ingresso dalla rete.", "It is only used to open shared folders from another computer. Choose one different from your sign-in password, at least 8 characters long. Empty: no access from the network."));
                d.field(t("Password di rete", "Network password"), "", true);
                d.field(t("Ripeti la password", "Repeat the password"), "", true);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::ShareOn if admin => self.panel_say(crate::condividi::set_on(!crate::condividi::enabled()), t("Salvato.", "Saved.")),
            Pa::ShareWho(i, id) if admin => self.panel_say(crate::condividi::turn_right(i, id), t("Salvato.", "Saved.")),
            Pa::Unshare(i) if admin => self.panel_say(crate::condividi::unshare(i), t("Non è più condivisa. I file restano al loro posto.", "No longer shared. The files stay where they are.")),
            Pa::NetPassword(_) | Pa::ShareOn | Pa::ShareWho(..) | Pa::Unshare(_) => {
                self.panel.message = (t("Serve un amministratore.", "An administrator is needed.").into(), C_WARN());
            }
            Pa::Address => {
                // Si parte dai valori in uso: spesso basta cambiare l'ultimo numero.
                let n = net::status();
                let text = |a: Option<String>| a.unwrap_or_default();
                let ip = text(n.as_ref().and_then(|n| n.ip).map(|i| format!("{}", i.address())));
                let mask = text(n.as_ref().and_then(|n| n.ip).map(|i| format!("{}", i.netmask())));
                let gateway = text(n.as_ref().and_then(|n| n.gateway).map(|i| format!("{i}")));
                let dns = text(n.as_ref().and_then(|n| n.dns.first().copied()).map(|i| format!("{i}")));
                let mut d = Dialog::new(What::Address, t("Indirizzo fisso", "Fixed address"), t("Per esempio indirizzo 192.168.1.50, maschera 255.255.255.0, gateway 192.168.1.1.", "For example address 192.168.1.50, mask 255.255.255.0, gateway 192.168.1.1."));
                d.field(t("Indirizzo IP", "IP address"), &ip, false);
                d.field(t("Maschera di rete", "Network mask"), &mask, false);
                d.field("Gateway", &gateway, false);
                d.field("DNS", &dns, false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::AutoAddress => {
                SETTINGS.lock().address.clear();
                net::set_address("");
                self.save_settings();
            }
            Pa::Server => {
                let now = SETTINGS.lock().clock_server.clone();
                let mut d = Dialog::new(What::ClockServer, t("Server dell'ora", "Time server"), t("Lascia vuoto per usare solo l'orologio del computer.", "Leave empty to use only the computer clock."));
                d.field("Server", &now, false);
                d.buttons = alloc::vec![ok(), cancel()];
                self.dialog_open(d);
            }
            Pa::Zone(next) => {
                {
                    let mut s = SETTINGS.lock();
                    let n = time::ZONES.len();
                    s.zone = (s.zone + if next { 1 } else { n - 1 }) % n;
                }
                time::zone_changed();
                self.save_settings();
            }
            Pa::SyncNow => {
                self.panel.message = (t("Chiedo l'ora…", "Asking for the time…").into(), C_DIM());
                servizi::push(Job::Clock);
            }
            Pa::Volume(up) => {
                let v = {
                    let mut s = SETTINGS.lock();
                    s.volume = if up { (s.volume + 10).min(100) } else { s.volume.saturating_sub(10) };
                    s.volume
                };
                crate::audio::VOLUME.store(v, Ordering::Relaxed);
                self.save_settings();
            }
            Pa::Contrast => {
                settings::CONTRAST.store(!settings::contrast(), Ordering::Relaxed);
                self.save_settings();
                self.jobs.wallpaper = true;
                self.windows.iter_mut().for_each(|w| w.stale = true);
            }
            Pa::Reader => self.reader_toggle(),
            Pa::Lens => self.lens_step(if self.lens == 0 { 1 } else { -9 }),
            Pa::Zoom(next) => {
                {
                    let mut s = SETTINGS.lock();
                    let n = settings::ZOOMS.len();
                    s.zoom = if next { (s.zoom + 1).min(n - 1) } else { s.zoom.saturating_sub(1) };
                }
                self.save_settings();
                self.jobs.rezoom = true;
            }
            Pa::Resolution(next) => {
                {
                    let mut s = SETTINGS.lock();
                    let n = settings::RESOLUTIONS.len();
                    s.resolution = (s.resolution + if next { 1 } else { n - 1 }) % n;
                }
                self.save_settings();
                self.jobs.resize = settings::RESOLUTIONS[SETTINGS.lock().resolution].split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                if let Some(s) = install::read_slots() {
                    if let Err(e) = install::write_boot_config(&s) {
                        self.panel.message = (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR());
                    }
                }
            }
        }
    }

    pub(super) fn panel_say(&mut self, r: Result<(), &'static str>, ok: &str) {
        self.panel.message = match r {
            Ok(_) => (ok.into(), C_OK()),
            Err(e) => (tf!("Non riuscito: {}", "Failed: {}", err(e)), C_ERR()),
        };
        self.stale(Kind::Panel);
    }
}
