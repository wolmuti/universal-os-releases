//! Il menu del tasto destro, uguale per la scrivania e per le finestre del sistema.

use super::*;
use crate::gfx::Icon;
use crate::lingua::t;

pub struct Item {
    icon: Option<Icon>,
    label: String,
    key: &'static str,
    a: Action,
    /// Sotto questa voce c'e' una riga.
    line: bool,
    /// Un gruppo di voci: vuoto mentre e' aperto accanto.
    group: bool,
    sub: Vec<Item>,
}

pub fn item(icon: Icon, label: &str, key: &'static str, a: Action) -> Item {
    Item { icon: Some(icon), label: label.into(), key, a, line: false, group: false, sub: Vec::new() }
}
pub fn group(icon: Icon, label: &str, sub: Vec<Item>) -> Item {
    Item { sub, group: true, ..item(icon, label, "", Action::Nothing) }
}
/// Voce di una scelta: il segno sta su quella in uso.
pub fn choice(label: &str, on: bool, a: Action) -> Item {
    Item { icon: None, key: if on { "✓" } else { "" }, ..item(Icon::Text, label, "", a) }
}

struct Column {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    items: Vec<Item>,
    hot: Option<usize>,
}

pub struct Menu {
    main: Column,
    /// Il gruppo aperto accanto; `usize` e' la voce da cui viene.
    side: Option<(usize, Column)>,
}

const ROW: i32 = 28;
const GAP: i32 = 9;

impl Column {
    fn new(items: Vec<Item>) -> Column {
        let w = items.iter().map(|i| 46 + text_width(&i.label) + if i.key.is_empty() { 0 } else { 28 + width(Font::Small, i.key) } + if i.group { 24 } else { 0 } + 18).max().unwrap_or(0).max(190);
        let h = 12 + items.iter().map(|i| ROW + if i.line { GAP } else { 0 }).sum::<i32>();
        Column { x: 0, y: 0, w, h, items, hot: None }
    }
    /// Dove comincia una voce, dall'alto dello schermo.
    fn top(&self, n: usize) -> i32 {
        self.y + 6 + self.items.iter().take(n).map(|i| ROW + if i.line { GAP } else { 0 }).sum::<i32>()
    }
    fn inside(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
    fn at(&self, y: i32) -> Option<usize> {
        (0..self.items.len()).find(|&i| (self.top(i)..self.top(i) + ROW).contains(&y))
    }
    fn draw(&self, c: &mut Canvas, soft: &Canvas) {
        let acc = settings::accent();
        c.shadow(self.x, self.y + 5, self.w, self.h, 16, if settings::light() { 60 } else { 120 });
        c.glass(soft, self.x - 1, self.y - 1, self.w + 2, self.h + 2, 14, C_PANEL(), 215, vetro::edge());
        for (n, i) in self.items.iter().enumerate() {
            let y = self.top(n);
            if self.hot == Some(n) {
                c.round_alpha(self.x + 5, y, self.w - 10, ROW, 9, acc, 60);
            }
            if let Some(k) = i.icon {
                c.icon(k, self.x + 12, y + 2, acc);
            }
            c.text(self.x + 46, y + 6, &i.label, C_TEXT());
            let r = self.x + self.w - 14;
            if i.group {
                // Freccia verso destra.
                for k in 0..5 {
                    c.fill(r - 8 + k, y + 10 + k, 2, 1, C_DIM());
                    c.fill(r - 8 + k, y + 18 - k, 2, 1, C_DIM());
                }
            } else if !i.key.is_empty() {
                let f = if i.key == "✓" { Font::Bold } else { Font::Small };
                c.write(f, r - width(f, i.key), y + 8, i.key, if i.key == "✓" { acc } else { C_DIM() });
            }
            if i.line {
                c.fill(self.x + 12, y + ROW + GAP / 2, self.w - 24, 1, C_BORDER());
            }
        }
    }
}

impl Menu {
    pub fn draw(&self, c: &mut Canvas, soft: &Canvas) {
        self.main.draw(c, soft);
        if let Some((_, s)) = &self.side {
            s.draw(c, soft);
        }
    }
}

/// Riga di separazione sotto l'ultima voce.
pub fn line(l: &mut Vec<Item>) {
    if let Some(i) = l.last_mut() {
        i.line = true;
    }
}

impl Gui {
    pub(super) fn menu_open(&mut self, mut items: Vec<Item>) {
        if let Some(i) = items.last_mut() {
            i.line = false;
        }
        if items.is_empty() {
            return;
        }
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let mut m = Column::new(items);
        // Contro il bordo si apre dall'altra parte del puntatore.
        m.x = if self.mx + 2 + m.w > w - 4 { (self.mx - m.w - 2).max(4) } else { self.mx + 2 };
        m.y = (self.my + 2).min(h - m.h - 4).max(TOPBAR + 2);
        if self.on_dock() {
            // Sopra la barra: un clic sulla voce non deve toccare anche il pulsante sotto.
            m.y = self.dock_zone().1 + 44 - m.h;
        }
        self.menu = Some(Menu { main: m, side: None });
        DIRTY.store(true, Ordering::Release);
    }

    /// Il menu appena aperto va sotto la sua voce della barra del titolo.
    pub(super) fn menu_put(&mut self, x: i32, y: i32) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        if let Some(m) = &mut self.menu {
            m.main.x = x.min(w - m.main.w - 4).max(4);
            m.main.y = y.min(h - m.main.h - 4).max(TOPBAR + 2);
        }
    }

    /// Sceglie la prima voce: chi apre il menu dalla tastiera continua da li'.
    pub(super) fn menu_first(&mut self) {
        if let Some(m) = &mut self.menu {
            m.main.hot = Some(0);
        }
    }

    pub(super) fn menu_close(&mut self) {
        if self.menu.take().is_some() {
            DIRTY.store(true, Ordering::Release);
        }
    }

    fn menu_side(&mut self, n: usize) {
        let w = self.fb.w as i32;
        let h = self.fb.h as i32;
        let Some(m) = &mut self.menu else { return };
        if m.side.as_ref().is_some_and(|s| s.0 == n) {
            return;
        }
        if let Some((k, s)) = m.side.take() {
            m.main.items[k].sub = s.items;
        }
        if m.main.items.get(n).is_some_and(|i| i.group) {
            let y = m.main.top(n) - 6;
            let mut c = Column::new(core::mem::take(&mut m.main.items[n].sub));
            c.x = if m.main.x + m.main.w + 4 + c.w > w - 4 { (m.main.x - c.w - 4).max(4) } else { m.main.x + m.main.w + 4 };
            c.y = y.min(h - c.h - 4);
            m.side = Some((n, c));
        }
    }

    /// Mouse mentre il menu e' aperto. Dice se il clic e' stato usato.
    pub(super) fn menu_mouse(&mut self, press: bool) -> bool {
        let (x, y) = (self.mx, self.my);
        let Some(m) = &mut self.menu else { return false };
        if let Some((_, s)) = m.side.as_mut().filter(|s| s.1.inside(x, y)) {
            let hot = s.at(y);
            if hot != s.hot {
                s.hot = hot;
                DIRTY.store(true, Ordering::Release);
            }
            if let (true, Some(n)) = (press, hot) {
                let a = s.items[n].a;
                self.menu_close();
                self.act(a);
            }
            // Un clic dentro il menu non deve arrivare a quello che c'e' sotto.
            return !press;
        }
        if m.main.inside(x, y) {
            let hot = m.main.at(y);
            if hot != m.main.hot {
                m.main.hot = hot;
                DIRTY.store(true, Ordering::Release);
            }
            let Some(n) = hot else { return !press };
            self.menu_side(n);
            let open = self.menu.as_ref().is_some_and(|m| m.side.is_some());
            if press && !open {
                let a = self.menu.as_ref().map(|m| m.main.items[n].a).unwrap_or(Action::Nothing);
                self.menu_close();
                self.act(a);
            }
            return !press;
        }
        if press {
            self.menu_close();
        }
        true
    }

    /// Tasti mentre il menu e' aperto: frecce, Invio, Esc.
    pub(super) fn menu_key(&mut self, key: &DecodedKey) {
        let Some(m) = &mut self.menu else { return };
        let inside = m.side.as_ref().is_some_and(|s| s.1.hot.is_some());
        let step = |c: &mut Column, by: i32| {
            let n = c.items.len() as i32;
            c.hot = Some(match c.hot {
                None => if by > 0 { 0 } else { n - 1 },
                Some(h) => (h as i32 + by).rem_euclid(n),
            } as usize);
        };
        match key {
            DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => return self.menu_close(),
            DecodedKey::RawKey(k @ (KeyCode::ArrowDown | KeyCode::ArrowUp)) => {
                let by = if *k == KeyCode::ArrowDown { 1 } else { -1 };
                match &mut m.side {
                    Some((_, s)) if inside => step(s, by),
                    _ => {
                        step(&mut m.main, by);
                        let n = m.main.hot.unwrap_or(0);
                        self.menu_side(n);
                    }
                }
            }
            DecodedKey::RawKey(KeyCode::ArrowRight) => {
                if let Some((_, s)) = &mut m.side {
                    s.hot = s.hot.or(Some(0));
                }
            }
            DecodedKey::RawKey(KeyCode::ArrowLeft) => {
                if let Some((_, s)) = &mut m.side {
                    s.hot = None;
                }
            }
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => {
                let a = match &mut m.side {
                    Some((_, s)) if inside => s.hot.map(|n| s.items[n].a),
                    Some((_, s)) => {
                        s.hot = Some(0);
                        None
                    }
                    None => m.main.hot.map(|n| m.main.items[n].a),
                };
                if let Some(a) = a {
                    self.menu_close();
                    self.act(a);
                }
            }
            _ => {}
        }
        DIRTY.store(true, Ordering::Release);
    }

    /// Tasto destro su una finestra del sistema.
    pub(super) fn right_click(&mut self, i: usize) {
        self.dismiss();
        self.raise(i);
        self.sync_focus();
        let (cx, cy) = self.windows[i].origin();
        let (lx, ly) = (self.mx - cx, self.my - cy);
        if ly < 0 {
            return;
        }
        let hit = self.windows[i].hits.iter().rev().find(|h| lx >= h.x && lx < h.x + h.w && ly >= h.y && ly < h.y + h.h).map(|h| h.a);
        let full = !crate::ospite::clipboard().is_empty();
        let mut l = Vec::new();
        match self.windows[i].kind {
            Kind::Files if self.files.preview.is_none() && self.files.ask.is_none() => {
                if lx < 150 {
                    return;
                }
                l = self.files_menu(match hit {
                    Some(Action::Row(n)) => Some(n),
                    _ => None,
                });
            }
            Kind::Processes => {
                if let Some(Action::Tasks(attivita::At::Pick(k))) = hit {
                    l = self.tasks_menu(k);
                }
            }
            Kind::Notes => {
                l.push(item(Icon::Close, t("Taglia", "Cut"), "Ctrl+X", Action::Note(blocco::No::Cut)));
                l.push(item(Icon::Text, t("Copia", "Copy"), "Ctrl+C", Action::Note(blocco::No::Copy)));
                if full {
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", Action::Note(blocco::No::Paste)));
                }
                line(&mut l);
                l.push(item(Icon::Table, t("Seleziona tutto", "Select all"), "Ctrl+A", Action::Note(blocco::No::All)));
            }
            Kind::Terminal => {
                if self.term_chosen() {
                    l.push(item(Icon::Text, t("Copia", "Copy"), "Ctrl+C", Action::TermCopy));
                }
                if full {
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", Action::TextPaste));
                }
                line(&mut l);
                l.push(item(Icon::Table, t("Seleziona tutto", "Select all"), "", Action::TermAll));
            }
            Kind::Orbita => {
                if let Some(Action::OrbItem(n)) = hit {
                    l.push(item(Icon::Play, t("Apri", "Open"), "", Action::OrbItem(n)));
                    l.push(item(Icon::Share, t("Metti sulla scrivania", "Add to desktop"), "", Action::OrbLink(n)));
                    // Una scorciatoia a scelta: Ctrl+Alt e un numero.
                    if let Some(k) = self.orbita.shown.get(n).map(orbita::key).filter(|k| !k.is_empty()) {
                        let now = SETTINGS.lock().shortcuts.clone();
                        const KEYS: [&str; 9] = ["Ctrl+Alt+1", "Ctrl+Alt+2", "Ctrl+Alt+3", "Ctrl+Alt+4", "Ctrl+Alt+5", "Ctrl+Alt+6", "Ctrl+Alt+7", "Ctrl+Alt+8", "Ctrl+Alt+9"];
                        let mut sub: Vec<Item> = (0..9).map(|d| choice(KEYS[d], now.get(d) == Some(&k), Action::Shortcut(n, d as u8 + 1))).collect();
                        sub.push(choice(t("Nessuna", "None"), !now.contains(&k), Action::Shortcut(n, 0)));
                        l.push(group(Icon::Key, t("Scorciatoia da tastiera", "Keyboard shortcut"), sub));
                    }
                }
            }
            // Dove si scrive in una casella: indirizzi, ricerche, domande.
            Kind::Browser | Kind::Shop | Kind::Dialog | Kind::Login | Kind::Setup | Kind::Feedback | Kind::Files => {
                if self.windows[i].kind == Kind::Browser && !self.browser.current.is_empty() {
                    l.push(item(Icon::Text, t("Copia indirizzo", "Copy address"), "", Action::BrCopy));
                }
                if full {
                    if let Some(a) = hit.filter(|a| matches!(a, Action::DlgField(_) | Action::FbField(_) | Action::BrAddress | Action::BrField(_) | Action::AskField(_))) {
                        self.act(a);
                    }
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", Action::TextPaste));
                }
            }
            _ => {}
        }
        self.menu_open(l);
    }
}
