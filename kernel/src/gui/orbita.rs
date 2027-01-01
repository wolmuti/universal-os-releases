//! Orbita, il menu principale: ricerca in alto, i programmi preferiti in orbita attorno al pianeta di
//! wolmuti, o tutti i programmi in griglia; in basso i luoghi e lo spegnimento. Si apre con il pulsante
//! della barra o con il tasto Windows.

use super::*;
use crate::gfx::{Font, Icon, width};
use crate::lingua::t;

#[derive(Clone)]
pub enum Run {
    Window(Kind),
    App(usize),
    /// Programma installato: il comando che lo apre.
    Program(Vec<String>),
    /// File o cartella da aprire.
    Path(String, bool),
    /// Comando per il Terminale.
    Command(String),
}

#[derive(Clone)]
pub struct Item {
    pub name: String,
    pub group: String,
    pub color: u32,
    pub icon: Icon,
    pub run: Run,
}

/// Il nome con cui un collegamento ritrova il programma: non cambia con la lingua.
pub fn key(i: &Item) -> String {
    match &i.run {
        Run::Window(k) => format!("sistema:{}", match k {
            Kind::Shop => "store",
            Kind::Assistant => "ia",
            Kind::Files => "esplora",
            Kind::Terminal => "terminale",
            Kind::Browser => "navigatore",
            Kind::Feedback => "feedback",
            Kind::Panel => "pannello",
            Kind::Custom => "personalizza",
            Kind::Update => "aggiorna",
            Kind::Processes => "processi",
            Kind::Notes => "note",
            Kind::Calc => "calcolatrice",
            Kind::Calendar => "calendario",
            Kind::Clock => "orologio",
            Kind::Weather => "meteo",
            Kind::Memo => "foglietti",
            Kind::Voice => "registratore",
            Kind::Keys => "portachiavi",
            Kind::Phone => "telefono",
            Kind::Devices => "periferiche",
            Kind::Disks => "dischi",
            Kind::Scan => "scansione",
            Kind::Camera => "fotocamera",
            Kind::Trial => "prova",
            _ => "",
        }),
        Run::App(n) => format!("app:{}", launch::APPS[*n].name.0),
        Run::Program(c) => format!("programma:{}", c.join(" ")),
        _ => String::new(),
    }
}

pub struct State {
    pub text: String,
    pub sel: usize,
    pub scroll: usize,
    /// Tutti i programmi, in ordine alfabetico.
    pub all: Vec<Item>,
    /// Programmi di Linux, Windows e Mac, compresi quelli tolti dal menu.
    pub installed: Vec<launch::Program>,
    /// File dell'utente per la ricerca: (percorso, cartella).
    pub files: Vec<(String, bool)>,
    pub shown: Vec<Item>,
    /// Tutti i programmi in griglia, al posto dell'orbita.
    pub grid: bool,
    /// Dove sta il pallino sulla sua orbita, da 0 a 149.
    pub dot: usize,
}

/// I programmi del sistema: nome, colore, icona, finestra.
fn native() -> [(&'static str, u32, Icon, Kind); 24] {
    [
        ("Wolmuti AI", 0x7CB8FF, Icon::Spark, Kind::Assistant),
        ("Store", 0xFF7A7A, Icon::Bag, Kind::Shop),
        (t("Esplora", "Files"), 0xFFB45E, Icon::Folder, Kind::Files),
        (t("Terminale", "Terminal"), 0x5A6788, Icon::Terminal, Kind::Terminal),
        (t("Navigatore", "Navigator"), 0x7CB8FF, Icon::Globe, Kind::Browser),
        (t("Invia feedback", "Send feedback"), 0x5AB4FF, Icon::Text, Kind::Feedback),
        (t("Pannello di controllo", "Control panel"), 0xA9B2C0, Icon::Gear, Kind::Panel),
        (t("Personalizza", "Personalize"), 0xFF7AB6, Icon::Palette, Kind::Custom),
        (t("Aggiorna ora", "Update now"), 0x4CD18C, Icon::Update, Kind::Update),
        (t("Gestione attività", "Task manager"), 0xFFC857, Icon::Pulse, Kind::Processes),
        (t("Blocco note", "Notepad"), 0x5FD3A0, Icon::Note, Kind::Notes),
        (t("Calcolatrice", "Calculator"), 0xB08CFF, Icon::Calc, Kind::Calc),
        (t("Calendario", "Calendar"), 0xFFA94D, Icon::Calendar, Kind::Calendar),
        (t("Orologio e sveglie", "Clock and alarms"), 0x7CB8FF, Icon::Clock, Kind::Clock),
        (t("Meteo", "Weather"), 0x5FD3A0, Icon::Cloud, Kind::Weather),
        (t("Note veloci", "Quick notes"), 0xFFC857, Icon::Note, Kind::Memo),
        (t("Registratore vocale", "Voice recorder"), 0xFF7A7A, Icon::Mic, Kind::Voice),
        (t("Portachiavi", "Keyring"), 0xB08CFF, Icon::Key, Kind::Keys),
        (t("Telefono", "Phone"), 0x5FD3A0, Icon::Share, Kind::Phone),
        (t("Gestione periferiche", "Device manager"), 0x7CB8FF, Icon::Cable, Kind::Devices),
        (t("Utilità disco", "Disk utility"), 0x4CD18C, Icon::Disk, Kind::Disks),
        (t("Scansione", "Scan"), 0x7CB8FF, Icon::Scanner, Kind::Scan),
        (t("Fotocamera", "Camera"), 0xFF7AB6, Icon::Camera, Kind::Camera),
        (t("Prova sul computer", "Computer check"), 0x4CD18C, Icon::Pulse, Kind::Trial),
    ]
}

/// Colore e icona di una finestra del sistema.
pub fn look(k: Kind) -> (u32, Icon) {
    match k {
        Kind::Setup | Kind::Install => (0x4CD18C, Icon::Update),
        Kind::Dialog => (0xFFC857, Icon::Shield),
        _ => native().iter().find(|n| n.3 == k).map(|n| (n.1, n.2)).unwrap_or((0x7CB8FF, Icon::Grid)),
    }
}

impl State {
    pub const fn new() -> State {
        State { text: String::new(), sel: 0, scroll: 0, all: Vec::new(), installed: Vec::new(), files: Vec::new(), shown: Vec::new(), grid: false, dot: 148 }
    }

    /// Rifa' l'elenco dei programmi (la lingua o i programmi installati possono essere cambiati).
    pub fn rebuild(&mut self) {
        let native = native();
        let system = t("Sistema", "System");
        self.all = native.iter().map(|&(n, color, icon, k)| Item { name: n.into(), group: system.into(), color, icon, run: Run::Window(k) }).collect();
        let hidden = SETTINGS.lock().hidden.clone();
        if launch::ready() {
            for (i, a) in launch::APPS.iter().enumerate().filter(|(i, _)| launch::usable(*i) && !hidden.contains(&format!("app:{i}"))) {
                self.all.push(Item { name: t(a.name.0, a.name.1).into(), group: t(a.group.0, a.group.1).into(), color: a.color, icon: a.icon, run: Run::App(i) });
            }
        }
        for p in self.installed.iter().filter(|p| !matches!(p.remove, launch::Remove::Hide)) {
            let (color, icon) = match p.kind.as_str() {
                "browser" => (0xFFA94D, Icon::Globe),
                "ufficio" => (0x5AB4FF, Icon::Text),
                "tabelle" => (0x4CD18C, Icon::Table),
                "presentazioni" => (0xFFA94D, Icon::Slides),
                "video" => (0xFFC857, Icon::Play),
                "grafica" => (0xFF7AB6, Icon::Palette),
                "lettura" => (0xFF7A7A, Icon::Book),
                "terminale" => (0xA9B2C0, Icon::Terminal),
                _ => (p.origin.color(), if p.origin == launch::Origin::Windows { Icon::Windows } else { Icon::Gear }),
            };
            self.all.push(Item { name: p.name.clone(), group: p.origin.name().into(), color, icon, run: Run::Program(p.run.clone()) });
        }
        self.all.sort_by_key(|i| i.name.to_lowercase());
        self.filter();
    }

    pub fn filter(&mut self) {
        let q = String::from(self.text.trim()).to_lowercase();
        (self.sel, self.scroll) = (0, 0);
        if q.is_empty() {
            self.shown = self.all.clone();
            return;
        }
        let hit = |s: &str| {
            let s = s.to_lowercase();
            q.split_whitespace().all(|w| s.contains(w))
        };
        self.shown = self.all.iter().filter(|i| hit(&i.name) || hit(&i.group) || matches!(&i.run, Run::Program(v) if v.len() > 1 && hit(&v[1]))).cloned().collect();
        self.shown.sort_by_key(|i| !i.name.to_lowercase().starts_with(&q));
        for (p, dir) in self.files.iter().filter(|(p, _)| hit(p.rsplit('/').next().unwrap_or(""))).take(40) {
            let name = p.rsplit('/').next().unwrap_or("");
            let (color, icon) = if *dir { (0xFFB45E, Icon::Folder) } else { file_look(name) };
            let group = if *dir { t("Cartella", "Folder") } else { t("File", "File") };
            self.shown.push(Item { name: name.into(), group: group.into(), color, icon, run: Run::Path(p.clone(), *dir) });
        }
        self.shown.push(Item { name: self.text.trim().into(), group: t("Comando", "Command").into(), color: 0xA9B2C0, icon: Icon::Terminal, run: Run::Command(self.text.trim().into()) });
    }
}

/// Colore e icona di un file, dall'estensione.
pub fn file_look(name: &str) -> (u32, Icon) {
    let e = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match e.as_str() {
        "exe" | "msi" | "bat" | "lnk" | "dll" => (0xB08CFF, Icon::Windows),
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" => (0x5AB4FF, Icon::Text),
        "xls" | "xlsx" | "ods" | "csv" => (0x4CD18C, Icon::Table),
        "ppt" | "pptx" | "odp" => (0xFFA94D, Icon::Slides),
        "pdf" | "ps" | "djvu" => (0xFF7A7A, Icon::Book),
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "mp3" | "ogg" | "flac" | "wav" | "m4a" => (0xFFC857, Icon::Play),
        "png" | "jpg" | "jpeg" | "gif" => (0xFF7AB6, Icon::Palette),
        "html" | "htm" => (0x7CB8FF, Icon::Globe),
        _ => (0xC8D0DC, Icon::Note),
    }
}

/// Le cartelle in basso.
// lingue
const PLACES: [((&str, &str), Icon, &str); 6] = [
    (("Documenti", "Documents"), Icon::Text, "/dati/Documenti"), (("Immagini", "Pictures"), Icon::Palette, "/dati/Immagini"), (("Musica", "Music"), Icon::Sound, "/dati/Musica"),
    (("Scaricati", "Downloads"), Icon::Folder, "/dati/Scaricati"), (("Dischi", "Disks"), Icon::Disk, "/"), (("Cestino", "Trash"), Icon::Trash, vfs::TRASH),
];

/// I programmi in orbita: prima quelli scelti dall'utente (al massimo quattro), poi i nostri.
fn favorites(st: &State) -> Vec<Item> {
    let mut v: Vec<Item> = st.all.iter().filter(|i| matches!(i.run, Run::Program(_))).take(4).cloned().collect();
    // Chi apre il browser lo cerca in cima.
    v.sort_by_key(|i| i.icon != Icon::Globe);
    for k in [Kind::Shop, Kind::Files, Kind::Browser, Kind::Terminal, Kind::Panel, Kind::Update, Kind::Custom] {
        v.extend(st.all.iter().find(|i| matches!(i.run, Run::Window(x) if x == k)).cloned());
    }
    v.insert(v.len().min(7), st.all.iter().find(|i| matches!(i.run, Run::App(0))).cloned().unwrap_or_else(|| v[0].clone()));
    v.truncate(8);
    v
}

// Coseno e seno degli otto posti dell'orbita, in millesimi: il primo e' quello piu' vicino.
const RING: [(i32, i32); 8] = [(0, 1000), (707, 707), (-707, 707), (1000, 0), (-1000, 0), (707, -707), (-707, -707), (0, -1000)];

const SEARCH_H: i32 = 84;
const FOOT_H: i32 = 74;
const COLS: usize = 6;
const CELL_H: i32 = 104;

pub fn size(sw: i32, sh: i32) -> (i32, i32) {
    let (l, top, b) = settings::bars();
    (900.min(sw - l - 28), 600.min(sh - top - b - 12))
}

/// Righe intere della griglia.
fn rows(c: &Canvas) -> usize {
    ((c.h as i32 - SEARCH_H - FOOT_H) / CELL_H).max(1) as usize
}

pub fn day() -> String {
    let d = crate::time::now_local();
    // Il 1/1/1970 era giovedi'.
    let w = (crate::time::unix(&rtc::DateTime { hour: 12, ..d }) / 86400 + 4) as usize % 7;
    // lingue
    let week = [("dom", "Sun"), ("lun", "Mon"), ("mar", "Tue"), ("mer", "Wed"), ("gio", "Thu"), ("ven", "Fri"), ("sab", "Sat")][w];
    // lingue
    let month = [("gen", "Jan"), ("feb", "Feb"), ("mar", "Mar"), ("apr", "Apr"), ("mag", "May"), ("giu", "Jun"), ("lug", "Jul"), ("ago", "Aug"), ("set", "Sep"), ("ott", "Oct"), ("nov", "Nov"), ("dic", "Dec")][(d.month as usize).clamp(1, 12) - 1];
    format!("{} {} {}", t(week.0, week.1), d.day, t(month.0, month.1))
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    hits.push(Hit { x: 0, y: 0, w, h, a: Action::Nothing });
    c.fill(0, 0, w, h, C_PANEL());
    let find = !st.text.trim().is_empty();
    // Ricerca, e a destra il passaggio tra orbita e griglia.
    let label = if st.grid { t("Preferiti", "Favorites") } else { t("Tutti i programmi", "All programs") };
    let bw = width(Font::Bold, label) + 62;
    let sw = w - 48 - bw - 12;
    c.round_rect(24, 22, sw, 46, 23, if find { acc } else { C_BORDER() });
    c.round_rect(25, 23, sw - 2, 44, 22, C_FIELD());
    c.icon(Icon::Search, 42, 33, C_DIM());
    if st.text.is_empty() {
        c.text(78, 37, &gfx::fit(Font::Ui, t("Cerca un programma, un file o un comando", "Search for a program, a file or a command"), sw - 80), C_DIM());
        c.fill(76, 35, 1, 20, C_TEXT());
    } else {
        let e = c.text(78, 37, gfx::fit_tail(&st.text, sw - 90), C_TEXT());
        c.fill(80 + e, 35, 1, 20, C_TEXT());
    }
    let bx = w - 24 - bw;
    c.round_alpha(bx, 22, bw, 46, 23, C_TEXT(), 26);
    c.icon(if st.grid { Icon::Globe } else { Icon::Grid }, bx + 16, 33, acc);
    c.write(Font::Bold, bx + 46, 37, label, C_TEXT());
    hits.push(Hit { x: bx, y: 22, w: bw, h: 46, a: Action::OrbGrid });
    if find || st.grid { draw_grid(c, hits, st, find) } else { draw_ring(c, hits, st) }
    // In basso i luoghi, e a destra uscita, riavvio e spegnimento.
    let y = h - 58;
    let mut x = 24;
    for (i, (name, icon, _)) in PLACES.iter().enumerate() {
        let name = t(name.0, name.1);
        let bw = text_width(name) + 52;
        if x + bw > w - 24 - 3 * 48 {
            break;
        }
        c.round_alpha(x, y, bw, 38, 19, C_TEXT(), 20);
        c.icon_at(*icon, x + 14, y + 10, 18, acc);
        c.text(x + 38, y + 11, name, C_TEXT());
        hits.push(Hit { x, y, w: bw, h: 38, a: Action::OrbPlace(i) });
        x += bw + 8;
    }
    for (k, (icon, a, col)) in [(Icon::Power, Action::PowerOff, C_CLOSE()), (Icon::Restart, Action::Reboot, C_TEXT()), (Icon::Exit, Action::Panel(pannello::Pa::Logout), C_TEXT())].into_iter().enumerate() {
        let x = w - 24 - 38 - k as i32 * 46;
        c.round_alpha(x, y, 38, 38, 19, col, if k == 0 { 50 } else { 24 });
        c.icon_at(icon, x + 9, y + 9, 20, C_TEXT());
        hits.push(Hit { x, y, w: 38, h: 38, a });
    }
}

/// Centro e raggio del pianeta.
fn center(c: &Canvas) -> (i32, i32, i32) {
    let (w, h) = (c.w as i32, c.h as i32);
    let ry = ((h - SEARCH_H - FOOT_H) / 2 - 62).clamp(70, 165);
    (w / 2, SEARCH_H + (h - SEARCH_H - FOOT_H) / 2 - 12, (ry * 42 / 100).clamp(34, 62))
}

/// Il pianeta con il simbolo e il pallino. Restituisce il riquadro del simbolo, che sta tutto dentro il disco.
fn globe(c: &mut Canvas, dot: usize) -> (i32, i32, i32) {
    let (cx, cy, r) = center(c);
    c.round_with(cx - r, cy - r, 2 * r, 2 * r, r, 255, |x, y, _| {
        // Luce in alto a sinistra.
        let (dx, dy) = (x - r * 68 / 100, y - r * 52 / 100);
        let d = (((dx * dx + dy * dy) * 65536 / (r * r)) as u32).isqrt() as i32;
        let mix = |a: u32, b: u32, from: i32, to: i32| blend(a, b, ((d - from) * 255 / (to - from)).clamp(0, 255) as u32);
        if d < 200 { mix(0xFFFFFF, 0xBFD8FA, 0, 200) } else if d < 340 { mix(0xBFD8FA, 0x5E8FE0, 200, 340) } else { mix(0x5E8FE0, 0x3A5FBF, 340, 430) }
    });
    let s = r * 138 / 100;
    vetro::symbol(c, cx - s / 2, cy - s / 2, s, dot);
    (cx - s / 2, cy - s / 2, s)
}

/// Ridisegna solo il pianeta, con il pallino al posto `dot`.
pub fn planet(c: &mut Canvas, dot: usize) -> (i32, i32, i32) {
    let (cx, cy, r) = center(c);
    let s = r * 138 / 100;
    let old = core::mem::replace(&mut c.clip, (cx - s / 2, cy - s / 2, cx - s / 2 + s, cy - s / 2 + s));
    let z = globe(c, dot);
    c.clip = old;
    z
}

fn draw_ring(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    let (cx, cy) = (w / 2, SEARCH_H + (h - SEARCH_H - FOOT_H) / 2 - 12);
    let (rx, ry) = ((w * 37 / 100).min(340), ((h - SEARCH_H - FOOT_H) / 2 - 62).clamp(70, 165));
    c.ellipse(cx, cy, rx, ry, acc, 130);
    c.ellipse(cx, cy, rx * 62 / 100, ry * 55 / 100, C_TEXT(), 40);
    let l = favorites(st);
    let place = |k: usize| (cx + rx * RING[k].0 / 1000, cy + ry * RING[k].1 / 1000, RING[k].1);
    let mut one = |c: &mut Canvas, k: usize| {
        let Some(it) = l.get(k) else { return };
        let (x, y, z) = place(k);
        // Piu' vicino, piu' grande; lontano un po' velato.
        let s = 58 + z * 13 / 1000;
        c.shadow(x - s / 2, y - s / 2 + 5, s, s, 9, 60);
        c.tile(it.icon, x - s / 2, y - s / 2, s, if z < 0 { blend(it.color, C_PANEL(), 60) } else { it.color });
        let name = gfx::fit(Font::Bold, &it.name, 176);
        c.write(Font::Bold, x - width(Font::Bold, &name) / 2, y + s / 2 + 8, &name, if z < 0 { blend(C_TEXT(), C_PANEL(), 60) } else { C_TEXT() });
        hits.push(Hit { x: x - 50, y: y - s / 2 - 4, w: 100, h: s + 34, a: Action::OrbFavorite(k) });
    };
    // Prima chi sta dietro il pianeta.
    for k in [7, 5, 6] {
        one(c, k);
    }
    c.glow(cx, cy, center(c).2, 40, 0x6EAAFF, if settings::light() { 90 } else { 110 });
    globe(c, st.dot);
    for k in [3, 4, 1, 2, 0] {
        one(c, k);
    }
}

fn draw_grid(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State, find: bool) {
    let w = c.w as i32;
    let (cw, n) = ((w - 40) / COLS as i32, rows(c));
    for (k, it) in st.shown.iter().enumerate().skip(st.scroll * COLS).take(n * COLS) {
        let at = k - st.scroll * COLS;
        let (x, y) = (20 + (at % COLS) as i32 * cw, SEARCH_H + (at / COLS) as i32 * CELL_H);
        if k == st.sel && find {
            c.round_alpha(x + 3, y, cw - 6, CELL_H - 4, 16, settings::accent(), 60);
        }
        c.tile(it.icon, x + (cw - 46) / 2, y + 9, 46, it.color);
        let name = gfx::fit(Font::Ui, &it.name, cw - 14);
        c.text(x + (cw - text_width(&name)) / 2, y + 62, &name, C_TEXT());
        let group = gfx::fit(Font::Small, &it.group, cw - 14);
        c.write(Font::Small, x + (cw - width(Font::Small, &group)) / 2, y + 80, &group, C_DIM());
        hits.push(Hit { x, y, w: cw, h: CELL_H, a: Action::OrbItem(k) });
    }
    let all = st.shown.len().div_ceil(COLS);
    if all > n {
        let full = n as i32 * CELL_H;
        let bh = (full * n as i32 / all as i32).max(24);
        let by = (full - bh) * st.scroll as i32 / (all - n) as i32;
        c.round_rect(w - 12, SEARCH_H + by, 5, bh, 2, C_BORDER());
    }
}

impl Gui {
    pub(super) fn toggle_orbita(&mut self) {
        let i = self.index_of(Kind::Orbita);
        if self.windows[i].visible {
            self.close_orbita();
            return;
        }
        self.dismiss();
        let (sw, sh) = (self.fb.w as i32, self.fb.h as i32);
        let (w, h) = size(sw, sh);
        let win = &mut self.windows[i];
        if (win.cw, win.ch) != (w, h) {
            win.content = Canvas::new(w as usize, h as usize, C_PANEL());
            (win.cw, win.ch) = (w, h);
        }
        (win.x, win.y) = ((sw - w) / 2, TOPBAR + (sh - TOPBAR - settings::DOCK_H - h) / 2);
        win.visible = true;
        self.orbita.text.clear();
        self.orbita.grid = false;
        self.orbita.rebuild();
        self.jobs.scan = true;
        self.stale(Kind::Orbita);
        self.raise(i);
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn close_orbita(&mut self) {
        let i = self.index_of(Kind::Orbita);
        if self.windows[i].visible {
            self.windows[i].visible = false;
            self.sync_focus();
            DIRTY.store(true, Ordering::Release);
        }
    }

    pub(super) fn orbita_key(&mut self, key: &DecodedKey) {
        let n = rows(&self.windows[self.index_of(Kind::Orbita)].content);
        let st = &mut self.orbita;
        let last = st.shown.len().saturating_sub(1);
        match key {
            DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => {
                self.close_orbita();
                return;
            }
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => {
                if !st.text.trim().is_empty() {
                    let k = st.sel;
                    self.orbita_run(k);
                }
                return;
            }
            DecodedKey::RawKey(KeyCode::ArrowRight) => st.sel = (st.sel + 1).min(last),
            DecodedKey::RawKey(KeyCode::ArrowLeft) => st.sel = st.sel.saturating_sub(1),
            DecodedKey::RawKey(KeyCode::ArrowDown) => st.sel = (st.sel + COLS).min(last),
            DecodedKey::RawKey(KeyCode::ArrowUp) => st.sel = st.sel.checked_sub(COLS).unwrap_or(st.sel),
            DecodedKey::Unicode('\u{8}' | '\u{7f}') => {
                st.text.pop();
                st.filter();
            }
            DecodedKey::Unicode(c) if !c.is_control() && st.text.len() < 200 => {
                st.text.push(*c);
                st.filter();
            }
            _ => return,
        }
        let st = &mut self.orbita;
        let row = st.sel / COLS;
        st.scroll = st.scroll.clamp((row + 1).saturating_sub(n), row);
        self.stale(Kind::Orbita);
    }

    pub(super) fn orbita_scroll(&mut self, by: i32) {
        let n = rows(&self.windows[self.index_of(Kind::Orbita)].content);
        let max = self.orbita.shown.len().div_ceil(COLS).saturating_sub(n) as i32;
        self.orbita.scroll = (self.orbita.scroll as i32 + by).clamp(0, max) as usize;
        self.stale(Kind::Orbita);
    }

    pub(super) fn orbita_favorite(&mut self, i: usize) {
        if let Some(it) = favorites(&self.orbita).into_iter().nth(i) {
            self.run_item(it.run, &it.name);
        }
    }

    /// Assegna (o toglie, con 0) la scorciatoia Ctrl+Alt+numero alla voce `n` di Orbita.
    pub(super) fn shortcut_set(&mut self, n: usize, digit: u8) {
        let Some(it) = self.orbita.shown.get(n).cloned() else { return };
        let k = key(&it);
        {
            let mut s = SETTINGS.lock();
            s.shortcuts.resize(9, String::new());
            s.shortcuts.iter_mut().filter(|x| **x == k).for_each(|x| x.clear());
            if digit > 0 {
                s.shortcuts[digit as usize - 1] = k;
            }
        }
        self.save_settings();
        self.toast = (if digit > 0 { tf!("Ctrl+Alt+{} ora apre {}.", "Ctrl+Alt+{} now opens {}.", digit, it.name) } else { tf!("{} non ha più una scorciatoia.", "{} no longer has a shortcut.", it.name) }, interrupts::uptime_ms() + 4000);
    }

    /// Ctrl+Alt+numero: apre il programma scelto. Falso se il numero e' libero.
    pub(super) fn shortcut_run(&mut self, d: usize) -> bool {
        let Some(k) = SETTINGS.lock().shortcuts.get(d).filter(|k| !k.is_empty()).cloned() else { return false };
        let Some(it) = self.orbita.all.iter().find(|i| key(i) == k).cloned() else { return false };
        self.run_item(it.run, &it.name);
        true
    }

    pub(super) fn orbita_place(&mut self, i: usize) {
        self.run_item(Run::Path(PLACES[i].2.into(), true), "");
    }

    pub(super) fn orbita_run(&mut self, k: usize) {
        if let Some(it) = self.orbita.shown.get(k).cloned() {
            self.run_item(it.run, &it.name);
        }
    }

    pub(super) fn run_item(&mut self, r: Run, name: &str) {
        // Il fuoco si decide alla fine: se passasse un attimo dal programma sotto, quello si
        // riporterebbe davanti alla finestra appena scelta.
        let i = self.index_of(Kind::Orbita);
        self.windows[i].visible = false;
        DIRTY.store(true, Ordering::Release);
        self.run_shown(r, name);
        self.sync_focus();
    }

    fn run_shown(&mut self, r: Run, name: &str) {
        match r {
            Run::Window(k) => self.show(k),
            Run::App(i) => {
                let a = &launch::APPS[i];
                self.open(t(a.name.0, a.name.1), a.cmd.iter().map(|s| String::from(*s)).collect());
            }
            Run::Program(cmd) => self.open(name, cmd),
            Run::Path(p, true) => {
                self.go_to(&p);
                self.show(Kind::Files);
            }
            Run::Path(p, false) => {
                self.go_to(&vfs::parent(&p));
                let n = p.rsplit('/').next().unwrap_or("");
                if let Some(i) = self.files.entries.iter().position(|e| e.name == n) {
                    (self.files.selected, self.files.chosen) = (Some(i), alloc::vec![i]);
                    self.open_entry(i);
                    // Un'anteprima si vede in Esplora; il resto si apre nella sua finestra.
                    if self.files.preview.is_some() || !self.files.message.0.is_empty() {
                        self.show(Kind::Files);
                    }
                }
            }
            Run::Command(c) => {
                self.show(Kind::Terminal);
                crate::shell::type_command(&c);
            }
        }
    }
}

/// Cerca i programmi installati e i file dell'utente. Fuori dal blocco del desktop.
pub fn scan() -> (Vec<launch::Program>, Vec<(String, bool)>) {
    let installed = launch::programs();
    let mut files = Vec::new();
    let mut todo = alloc::vec![(String::from("/dati"), 0)];
    while let Some((d, depth)) = todo.pop() {
        for e in vfs::with(|v| v.list(&d)).unwrap_or_default() {
            let p = vfs::join(&d, &e.name);
            if e.name.starts_with('.') || p == vfs::TRASH || files.len() > 4000 {
                continue;
            }
            if e.is_dir && depth < 5 {
                todo.push((p.clone(), depth + 1));
            }
            files.push((p, e.is_dir));
        }
    }
    (installed, files)
}

/// Il titolo che appare nella barra per una finestra del sistema.
pub fn title(k: Kind) -> String {
    let s = match k {
        Kind::Terminal => t("Terminale", "Terminal"),
        Kind::Files => t("Esplora", "Files"),
        Kind::Panel => t("Pannello di controllo", "Control panel"),
        Kind::Processes => t("Gestione attività", "Task manager"),
        Kind::Browser => t("Navigatore", "Navigator"),
        Kind::Orbita => t("Orbita", "Orbit"),
        Kind::Custom => t("Personalizza", "Personalize"),
        Kind::Setup => t("Installa Wolmuti OS", "Install Wolmuti OS"),
        Kind::Devices => t("Gestione periferiche", "Device manager"),
        Kind::Disks => t("Utilità disco", "Disk utility"),
        Kind::Scan => t("Scansione", "Scan"),
        Kind::Camera => t("Fotocamera", "Camera"),
        Kind::Trial => t("Prova sul computer", "Computer check"),
        Kind::Update => t("Aggiorna ora", "Update now"),
        Kind::Feedback => t("Invia feedback", "Send feedback"),
        Kind::Shop => "Store",
        Kind::Assistant => "Wolmuti AI",
        Kind::Notes => t("Blocco note", "Notepad"),
        Kind::Calc => t("Calcolatrice", "Calculator"),
        Kind::Calendar => t("Calendario", "Calendar"),
        Kind::Clock => t("Orologio e sveglie", "Clock and alarms"),
        Kind::Weather => t("Meteo", "Weather"),
        Kind::Memo => t("Note veloci", "Quick notes"),
        Kind::Voice => t("Registratore vocale", "Voice recorder"),
        Kind::Keys => t("Portachiavi", "Keyring"),
        Kind::Phone => t("Telefono", "Phone"),
        Kind::Install => t("Installazione", "Installation"),
        Kind::Login | Kind::Dialog | Kind::App | Kind::Net | Kind::Energy | Kind::Notices | Kind::Emoji | Kind::Hello => "",
    };
    s.into()
}

pub fn count_text(n: usize) -> String {
    tf!("Elementi: {}. Doppio clic per aprire.", "Items: {}. Double-click to open.", n)
}
