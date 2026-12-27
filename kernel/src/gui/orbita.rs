//! Orbita, il menu principale: ricerca in alto, luoghi a sinistra, i programmi preferiti in cerchio
//! attorno all'ora, tutti i programmi a destra. Si apre con il pulsante della barra o con il tasto Windows.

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
}

impl State {
    pub const fn new() -> State {
        State { text: String::new(), sel: 0, scroll: 0, all: Vec::new(), installed: Vec::new(), files: Vec::new(), shown: Vec::new() }
    }

    /// Rifa' l'elenco dei programmi (la lingua o i programmi installati possono essere cambiati).
    pub fn rebuild(&mut self) {
        let native: [(&str, u32, Icon, Kind); 18] = [
            ("Wolmuti IA", 0x7CB8FF, Icon::Spark, Kind::Assistant),
            ("Store", 0xFF7A7A, Icon::Bag, Kind::Shop),
            (t("Esplora", "Files"), 0xE8C06A, Icon::Folder, Kind::Files),
            (t("Terminale", "Terminal"), 0xA9B2C0, Icon::Terminal, Kind::Terminal),
            (t("Navigatore", "Navigator"), 0x7CB8FF, Icon::Globe, Kind::Browser),
            (t("Invia feedback", "Send feedback"), 0x5AB4FF, Icon::Text, Kind::Feedback),
            (t("Pannello di controllo", "Control panel"), 0xA9B2C0, Icon::Gear, Kind::Panel),
            (t("Personalizza", "Personalize"), 0xFF7AB6, Icon::Palette, Kind::Custom),
            (t("Aggiorna ora", "Update now"), 0x4CD18C, Icon::Update, Kind::Update),
            (t("Processi", "Processes"), 0xFFC857, Icon::Pulse, Kind::Processes),
            (t("Blocco note", "Notepad"), 0x5AB4FF, Icon::Note, Kind::Notes),
            (t("Calcolatrice", "Calculator"), 0xB08CFF, Icon::Calc, Kind::Calc),
            (t("Calendario", "Calendar"), 0xFFA94D, Icon::Calendar, Kind::Calendar),
            (t("Gestione periferiche", "Device manager"), 0x7CB8FF, Icon::Cable, Kind::Devices),
            (t("Utilità disco", "Disk utility"), 0x4CD18C, Icon::Disk, Kind::Disks),
            (t("Scansione", "Scan"), 0x7CB8FF, Icon::Scanner, Kind::Scan),
            (t("Fotocamera", "Camera"), 0xFF7AB6, Icon::Camera, Kind::Camera),
            (t("Prova sul computer", "Computer check"), 0x4CD18C, Icon::Pulse, Kind::Trial),
        ];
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
            let (color, icon) = if *dir { (0xE8C06A, Icon::Folder) } else { file_look(name) };
            let group = if *dir { t("Cartella", "Folder") } else { "File" };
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

/// Le cartelle della colonna di sinistra.
const PLACES: [((&str, &str), &str); 7] = [
    (("Documenti", "Documents"), "/dati/Documenti"), (("Immagini", "Pictures"), "/dati/Immagini"), (("Musica", "Music"), "/dati/Musica"),
    (("Scaricati", "Downloads"), "/dati/Scaricati"), (("Rete", "Network"), "/rete"), (("Dischi", "Disks"), "/"), (("Cestino", "Trash"), vfs::TRASH),
];

/// I programmi attorno all'ora: prima quelli scelti dall'utente (al massimo quattro), poi i nostri.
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

// Seno e coseno degli otto punti del cerchio, in millesimi.
const RING: [(i32, i32); 8] = [(0, -1000), (707, -707), (1000, 0), (707, 707), (0, 1000), (-707, 707), (-1000, 0), (-707, -707)];

const SEARCH_H: i32 = 76;
const FOOT_H: i32 = 60;
const ROW: i32 = 38;
const LEFT_W: i32 = 176;

pub fn size(sw: i32, sh: i32) -> (i32, i32) {
    let (l, top, b) = settings::bars();
    (900.min(sw - l - 40), 580.min(sh - top - b - 24))
}

fn rows(c: &Canvas) -> usize {
    ((c.h as i32 - SEARCH_H - FOOT_H - 46) / ROW).max(1) as usize
}

pub fn day() -> String {
    let d = crate::time::now_local();
    // Il 1/1/1970 era giovedi'.
    let w = (crate::time::unix(&rtc::DateTime { hour: 12, ..d }) / 86400 + 4) as usize % 7;
    let week = [("dom", "Sun"), ("lun", "Mon"), ("mar", "Tue"), ("mer", "Wed"), ("gio", "Thu"), ("ven", "Fri"), ("sab", "Sat")][w];
    let month = [("gen", "Jan"), ("feb", "Feb"), ("mar", "Mar"), ("apr", "Apr"), ("mag", "May"), ("giu", "Jun"), ("lug", "Jul"), ("ago", "Aug"), ("set", "Sep"), ("ott", "Oct"), ("nov", "Nov"), ("dic", "Dec")][(d.month as usize).clamp(1, 12) - 1];
    format!("{} {} {}", t(week.0, week.1), d.day, t(month.0, month.1))
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State, open: &[(usize, String)]) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    hits.push(Hit { x: 0, y: 0, w, h, a: Action::Nothing });
    c.fill(0, 0, w, h, C_PANEL());
    // Ricerca.
    c.round_rect(18, 16, w - 36, 44, 8, acc);
    c.round_rect(19, 17, w - 38, 42, 7, C_FIELD());
    c.icon(Icon::Search, 30, 26, C_DIM());
    if st.text.is_empty() {
        c.text(65, 30, t("Cerca un programma, un file o un comando", "Search for a program, a file or a command"), C_DIM());
        c.fill(63, 28, 1, 20, C_TEXT());
    } else {
        let s = gfx::fit_tail(&st.text, w - 110);
        let e = c.text(65, 30, s, C_TEXT());
        c.fill(67 + e, 28, 1, 20, C_TEXT());
    }
    c.fill(0, SEARCH_H, w, 1, C_BORDER());
    // Luoghi.
    let bottom = h - FOOT_H;
    c.fill(0, SEARCH_H + 1, LEFT_W, bottom - SEARCH_H - 1, C_SIDE());
    // Prima le finestre aperte: la barra non le elenca piu'.
    let mut y0 = SEARCH_H;
    if !open.is_empty() {
        c.write(Font::Bold, 18, y0 + 14, t("Aperti adesso", "Open now"), acc);
        let n = open.len().min(((bottom - y0 - 46 - PLACES.len() as i32 * 26 - 46) / 30).max(1) as usize);
        for (k, (i, name)) in open.iter().take(n).enumerate() {
            let y = y0 + 38 + k as i32 * 30;
            c.text(18, y + 7, &gfx::fit(Font::Ui, name, LEFT_W - 50), C_TEXT());
            c.icon(Icon::Close, LEFT_W - 30, y + 3, C_DIM());
            hits.push(Hit { x: 6, y, w: LEFT_W - 38, h: 30, a: Action::OrbOpen(*i) });
            hits.push(Hit { x: LEFT_W - 32, y, w: 28, h: 30, a: Action::OrbShut(*i) });
        }
        y0 += 38 + n as i32 * 30;
    }
    c.write(Font::Bold, 18, y0 + 14, t("Luoghi", "Places"), acc);
    let step = ((bottom - y0 - 46) / PLACES.len() as i32).min(40);
    for (i, (name, _)) in PLACES.iter().enumerate() {
        let y = y0 + 40 + i as i32 * step;
        c.text(18, y + (step - 16) / 2, t(name.0, name.1), C_TEXT());
        hits.push(Hit { x: 6, y, w: LEFT_W - 12, h: step, a: Action::OrbPlace(i) });
    }
    // Tutti i programmi, o i risultati della ricerca.
    let rw = 272.min(w / 3);
    let rx = w - rw;
    c.fill(rx, SEARCH_H, 1, bottom - SEARCH_H, C_BORDER());
    c.write(Font::Bold, rx + 20, SEARCH_H + 14, if st.text.trim().is_empty() { t("Tutti i programmi", "All programs") } else { t("Risultati", "Results") }, acc);
    let n = rows(c);
    for (k, it) in st.shown.iter().enumerate().skip(st.scroll).take(n) {
        let y = SEARCH_H + 40 + (k - st.scroll) as i32 * ROW;
        if k == st.sel && !st.text.trim().is_empty() {
            c.round_rect(rx + 10, y, rw - 20, ROW - 2, 6, blend(C_PANEL(), acc, 60));
        }
        c.circle((rx + 25) * 4, (y + ROW / 2 - 1) * 4, 20, 0, it.color);
        let gw = c_right(c, w - 20, y + 11, &it.group);
        c.text(rx + 40, y + 10, &gfx::fit(Font::Ui, &it.name, rw - 68 - gw), C_TEXT());
        hits.push(Hit { x: rx + 10, y, w: rw - 20, h: ROW, a: Action::OrbItem(k) });
    }
    if st.shown.len() > n {
        let full = n as i32 * ROW;
        let bh = (full * n as i32 / st.shown.len() as i32).max(24);
        let by = (full - bh) * st.scroll as i32 / (st.shown.len() - n) as i32;
        c.round_rect(w - 7, SEARCH_H + 40 + by, 4, bh, 2, C_BORDER());
    }
    // Il cerchio dei preferiti.
    let (cx, cy) = ((LEFT_W + rx) / 2, (SEARCH_H + bottom) / 2);
    let r = 172.min((rx - LEFT_W) / 2 - 46).min((bottom - SEARCH_H) / 2 - 44);
    c.circle(cx * 4, cy * 4, r * 4, 5, C_BORDER());
    c.circle(cx * 4, cy * 4, r * 4 * 102 / 172, 4, C_TITLE_ON());
    c.circle(cx * 4, cy * 4, 240.min(r * 2), 0, acc);
    let ink = 0x0B1018;
    let hour = super::ink();
    let now = crate::time::now_local();
    let clock = format!("{:02}:{:02}", now.hour, now.minute);
    c.write(Font::Title, cx - width(Font::Title, &clock) / 2, cy - 20, &clock, hour);
    let d = day();
    c.text(cx - text_width(&d) / 2, cy + 6, &d, hour);
    for (i, it) in favorites(st).iter().enumerate() {
        let (x, y) = (cx + r * RING[i].0 / 1000, cy + r * RING[i].1 / 1000);
        // Il nome copre il cerchio disegnato sotto.
        c.round_rect(x - 44, y - 34, 88, 72, 10, C_PANEL());
        c.circle(x * 4, (y - 8) * 4, 23 * 4, 0, it.color);
        c.icon(it.icon, x - 12, y - 20, ink);
        let name = gfx::fit(Font::Small, &it.name, 124);
        c.write(Font::Small, x - width(Font::Small, &name) / 2, y + 20, &name, C_TEXT());
        hits.push(Hit { x: x - 44, y: y - 34, w: 88, h: 74, a: Action::OrbFavorite(i) });
    }
    // In basso: aggiornamento, aspetto e spegnimento.
    c.fill(0, bottom, w, FOOT_H, C_SIDE());
    c.fill(0, bottom, w, 1, C_BORDER());
    let mut x = 14;
    x += big_button(c, hits, x, bottom + 11, t("Aggiorna ora", "Update now"), Action::Open(Kind::Update), true) + 8;
    x += big_button(c, hits, x, bottom + 11, t("Personalizza", "Personalize"), Action::Open(Kind::Custom), false) + 8;
    x += big_button(c, hits, x, bottom + 11, t("Pannello", "Control panel"), Action::Open(Kind::Panel), false) + 8;
    big_button(c, hits, x, bottom + 11, "Feedback", Action::Open(Kind::Feedback), false);
    let off = t("Spegni", "Shut down");
    let again = t("Riavvia", "Restart");
    let x = w - 14 - big_width(off);
    big_button(c, hits, x, bottom + 11, off, Action::PowerOff, false);
    let x = x - 8 - big_width(again);
    big_button(c, hits, x, bottom + 11, again, Action::Reboot, false);
    let out = t("Esci", "Sign out");
    big_button(c, hits, x - 8 - big_width(out), bottom + 11, out, Action::Panel(pannello::Pa::Logout), false);
}

fn c_right(c: &mut Canvas, x: i32, y: i32, s: &str) -> i32 {
    let w = width(Font::Small, s);
    c.write(Font::Small, x - w, y, s, C_DIM());
    w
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
        (win.x, win.y) = (14, sh - settings::DOCK_H - h - 6);
        win.visible = true;
        self.orbita.text.clear();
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
            DecodedKey::RawKey(KeyCode::ArrowDown) => st.sel = (st.sel + 1).min(last),
            DecodedKey::RawKey(KeyCode::ArrowUp) => st.sel = st.sel.saturating_sub(1),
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
        st.scroll = st.scroll.clamp((st.sel + 1).saturating_sub(n), st.sel);
        self.stale(Kind::Orbita);
    }

    pub(super) fn orbita_scroll(&mut self, by: i32) {
        let n = rows(&self.windows[self.index_of(Kind::Orbita)].content);
        let max = self.orbita.shown.len().saturating_sub(n) as i32;
        self.orbita.scroll = (self.orbita.scroll as i32 + by).clamp(0, max) as usize;
        self.stale(Kind::Orbita);
    }

    pub(super) fn orbita_favorite(&mut self, i: usize) {
        if let Some(it) = favorites(&self.orbita).into_iter().nth(i) {
            self.run_item(it.run, &it.name);
        }
    }

    pub(super) fn orbita_place(&mut self, i: usize) {
        self.run_item(Run::Path(PLACES[i].1.into(), true), "");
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
        Kind::Processes => t("Processi", "Processes"),
        Kind::Browser => t("Navigatore", "Navigator"),
        Kind::Orbita => t("Orbita", "Orbit"),
        Kind::Custom => t("Personalizza", "Personalize"),
        Kind::Setup => t("Installa Universal OS", "Install Universal OS"),
        Kind::Devices => t("Gestione periferiche", "Device manager"),
        Kind::Disks => t("Utilità disco", "Disk utility"),
        Kind::Scan => t("Scansione", "Scan"),
        Kind::Camera => t("Fotocamera", "Camera"),
        Kind::Trial => t("Prova sul computer", "Computer check"),
        Kind::Update => t("Aggiorna ora", "Update now"),
        Kind::Feedback => t("Invia feedback", "Send feedback"),
        Kind::Shop => "Store",
        Kind::Assistant => "Wolmuti IA",
        Kind::Notes => t("Blocco note", "Notepad"),
        Kind::Calc => t("Calcolatrice", "Calculator"),
        Kind::Calendar => t("Calendario", "Calendar"),
        Kind::Install => t("Installazione", "Installation"),
        Kind::Login | Kind::Dialog | Kind::App | Kind::Net | Kind::Energy | Kind::Hello => "",
    };
    s.into()
}

pub fn count_text(n: usize) -> String {
    tf!("Elementi: {}. Doppio clic per aprire.", "Items: {}. Double-click to open.", n)
}
