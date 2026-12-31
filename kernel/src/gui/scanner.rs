//! La finestra Scansione: scanner USB e in rete, PDF di piu' pagine o immagini.

use super::*;
use crate::gfx::Icon;
use crate::lingua::t;
use crate::scansione::{Done, Scanner, Wish};
use crate::servizi::{self, Job};

pub const SIZE: (i32, i32) = (760, 520);
const LEFT: i32 = 300;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sa {
    Find,
    Next,
    Feeder(bool),
    Color(bool),
    Dpi(u32),
    Pdf(bool),
    /// true: un foglio in piu' nello stesso documento.
    Go(bool),
    Stop,
    Open,
    Folder,
}

pub struct State {
    list: Vec<Scanner>,
    at: usize,
    feeder: bool,
    color: bool,
    dpi: u32,
    pdf: bool,
    /// Che cosa sta facendo: cerca o scansiona, con il testo da mostrare.
    busy: Option<(bool, String)>,
    message: (String, u32),
    done: Option<(Done, Wish)>,
    /// L'ultimo foglio, gia' rimpicciolito.
    view: Option<(Vec<u32>, usize, usize)>,
    looked: bool,
}

impl State {
    pub const fn new() -> State {
        State { list: Vec::new(), at: 0, feeder: false, color: true, dpi: 300, pdf: true, busy: None, message: (String::new(), 0), done: None, view: None, looked: false }
    }
    fn now(&self) -> Option<&Scanner> {
        self.list.get(self.at)
    }
    /// Lo scanner scelto non fa tutto: le scelte si adattano a lui.
    fn settle(&mut self) {
        let Some(s) = self.list.get(self.at) else { return };
        self.feeder = s.glass.is_none() || self.feeder && s.feeder.is_some();
        self.color = !s.gray || self.color && s.color;
        if !s.dpi.contains(&self.dpi) {
            self.dpi = s.dpi.iter().copied().min_by_key(|d| d.abs_diff(self.dpi)).unwrap_or(300);
        }
    }
}

/// Due o tre scelte affiancate.
fn choice(c: &mut Canvas, hits: &mut Vec<Hit>, y: i32, title: &str, l: &[(String, Sa, bool)]) -> i32 {
    c.write(Font::Small, 24, y, title, C_DIM());
    let mut x = 24;
    for (s, a, on) in l {
        x += button(c, hits, x, y + 18, s, Action::Scan(*a), *on) + 8;
    }
    y + 58
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    c.round_rect(24, 20, 42, 42, 10, C_TITLE_ON());
    c.icon(Icon::Scanner, 33, 29, acc);
    let room = LEFT - 24 - 78;
    match st.now() {
        Some(s) => {
            c.write(Font::Bold, 78, 22, &gfx::fit(Font::Bold, &s.name, room), C_TEXT());
            let place = if s.at.starts_with("usb-") { String::from(t("Cavo USB", "USB cable")) } else { tf!("Rete, {}", "Network, {}", s.at) };
            c.text(78, 43, &gfx::fit(Font::Ui, &place, room), C_DIM());
        }
        None => {
            c.write(Font::Bold, 78, 22, t("Nessuno scanner", "No scanner"), C_TEXT());
            c.text(78, 43, t("Accendilo e premi Cerca", "Turn it on and press Search"), C_DIM());
        }
    }
    let free = st.busy.is_none();
    let mut y = 78;
    let mut x = 24;
    if free {
        x += button(c, hits, x, y, t("Cerca", "Search"), Action::Scan(Sa::Find), st.list.is_empty()) + 8;
        if st.list.len() > 1 {
            button(c, hits, x, y, &tf!("Un altro ({} di {})", "Another ({} of {})", st.at + 1, st.list.len()), Action::Scan(Sa::Next), false);
        }
    }
    y += 42;
    if let Some(s) = st.now() {
        if s.glass.is_some() && s.feeder.is_some() {
            y = choice(c, hits, y, t("Prendi il foglio da", "Take the sheet from"), &[(t("Vetro", "Glass").into(), Sa::Feeder(false), !st.feeder), (t("Caricatore", "Feeder").into(), Sa::Feeder(true), st.feeder)]);
        }
        if s.color && s.gray {
            y = choice(c, hits, y, t("Colori", "Colours"), &[(t("A colori", "Colour").into(), Sa::Color(true), st.color), (t("Grigi", "Greys").into(), Sa::Color(false), !st.color)]);
        }
        // Tre qualita' fra quelle che ha: per leggere, normale, per le foto.
        let mut l: Vec<u32> = [150, 300, 600].iter().filter_map(|k| s.dpi.iter().copied().min_by_key(|d| d.abs_diff(*k))).collect();
        l.dedup();
        let l: Vec<_> = l.into_iter().map(|d| (format!("{d} dpi"), Sa::Dpi(d), d == st.dpi)).collect();
        y = choice(c, hits, y, t("Qualità", "Quality"), &l);
        y = choice(c, hits, y, t("Salva come", "Save as"), &[("PDF".into(), Sa::Pdf(true), st.pdf), (t("Immagine", "Image").into(), Sa::Pdf(false), !st.pdf)]);
        if free {
            big_button(c, hits, 24, h - 62, t("Scansiona", "Scan"), Action::Scan(Sa::Go(false)), true);
        } else {
            big_button(c, hits, 24, h - 62, t("Annulla", "Cancel"), Action::Scan(Sa::Stop), false);
        }
    }
    let _ = y;
    // A destra il foglio e com'e' andata.
    let (px, pw, ph) = (LEFT + 12, w - LEFT - 36, h - 128);
    c.round_rect(px, 20, pw, ph, 10, C_TITLE_OFF());
    match &st.view {
        Some((v, vw, vh)) => {
            let (x, y) = (px + (pw - *vw as i32) / 2, 20 + (ph - *vh as i32) / 2);
            c.blit_raw(v.as_ptr(), *vw, *vw as i32, *vh as i32, x, y);
        }
        None => c.icon(Icon::Scanner, px + pw / 2 - 12, 20 + ph / 2 - 12, C_DIM()),
    }
    let y = h - 96;
    if let Some((_, s)) = &st.busy {
        c.text(px, y, &gfx::fit(Font::Ui, s, pw), C_TEXT());
        c.round_rect(px, y + 28, pw, 6, 3, C_BORDER());
        let at = (interrupts::uptime_ms() / 6 % (pw as u64 + 90)) as i32 - 90;
        let (a, b) = (at.max(0), (at + 90).min(pw));
        if b > a + 6 {
            c.round_rect(px + a, y + 28, b - a, 6, 3, acc);
        }
        return;
    }
    c.text(px, y, &gfx::fit(Font::Ui, &st.message.0, pw), st.message.1);
    if st.done.is_some() {
        let mut x = px;
        for (s, a, on) in [(t("Apri", "Open"), Sa::Open, true), (t("Aggiungi un foglio", "Add a sheet"), Sa::Go(true), false), (t("Mostra in Esplora", "Show in Files"), Sa::Folder, false)] {
            if a != Sa::Go(true) || st.pdf {
                x += button(c, hits, x, h - 58, s, Action::Scan(a), on) + 8;
            }
        }
    }
}

impl Gui {
    /// Aprendo la finestra si guardano subito quelli attaccati al cavo.
    pub(super) fn scan_opened(&mut self) {
        if !self.scan.looked && self.scan.busy.is_none() {
            self.scan.looked = true;
            self.scan.busy = Some((false, t("Cerco gli scanner…", "Looking for scanners…").into()));
            servizi::push(Job::FindScanners(false));
        }
    }

    pub(super) fn scan_act(&mut self, a: Sa) {
        let s = &mut self.scan;
        match a {
            Sa::Find => {
                s.busy = Some((false, t("Cerco gli scanner accesi, anche nella rete…", "Looking for scanners that are on, also on the network…").into()));
                s.message.0.clear();
                servizi::push(Job::FindScanners(true));
            }
            Sa::Next => {
                s.at = (s.at + 1) % s.list.len().max(1);
                s.settle();
            }
            Sa::Feeder(v) => s.feeder = v,
            Sa::Color(v) => s.color = v,
            Sa::Dpi(v) => s.dpi = v,
            Sa::Pdf(v) => s.pdf = v,
            Sa::Go(more) => {
                let Some(from) = s.now().cloned() else { return };
                let w = match s.done.take().filter(|_| more) {
                    // Stesso documento, stesse scelte: cambia solo da dove arriva il foglio.
                    Some((d, w)) => Wish { from, feeder: s.feeder, before: d.sheets, file: d.files.into_iter().next(), ..w },
                    None => Wish { from, feeder: s.feeder, color: s.color, dpi: s.dpi, pdf: s.pdf, before: Vec::new(), file: None },
                };
                s.busy = Some((true, t("Preparo lo scanner…", "Getting the scanner ready…").into()));
                s.message.0.clear();
                servizi::push(Job::Scan(w));
            }
            Sa::Stop => {
                crate::scansione::STOP.store(true, Ordering::Release);
                if let Some(b) = &mut s.busy {
                    b.1 = t("Mi fermo appena lo scanner ha finito il foglio…", "Stopping as soon as the scanner finishes the sheet…").into();
                }
            }
            Sa::Open => {
                if let Some(p) = s.done.as_ref().and_then(|d| d.0.files.first().cloned()) {
                    self.open_at(&p);
                }
            }
            Sa::Folder => {
                self.go_to(&crate::scansione::folder());
                self.show(Kind::Files);
            }
        }
        self.stale(Kind::Scan);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn scan_busy(&self) -> bool {
        self.scan.busy.is_some()
    }
}

pub fn scanners_found(l: Vec<Scanner>, wide: bool) {
    change(|g| {
        let s = &mut g.scan;
        s.busy = None;
        s.at = 0;
        if l.is_empty() {
            s.message = if wide { (t("Nessuno trovato: serve un modello che faccia AirScan o AirPrint.", "None found: it needs a model with AirScan or AirPrint.").into(), C_WARN()) } else { (String::new(), 0) };
        }
        s.list = l;
        s.settle();
        g.stale(Kind::Scan);
    });
}

pub fn scan_step(sheet: usize, bytes: usize) {
    change(|g| {
        if let Some((true, s)) = &mut g.scan.busy {
            if !crate::scansione::STOP.load(Ordering::Acquire) {
                *s = if bytes == 0 { tf!("Foglio {}: lo scanner sta leggendo…", "Sheet {}: the scanner is reading…", sheet) } else { tf!("Foglio {}: {} arrivati", "Sheet {}: {} received", sheet, human(bytes as u64)) };
            }
        }
        g.stale(Kind::Scan);
    });
}

pub fn scanned(r: Result<Done, String>, w: Wish) {
    // Il foglio si rimpicciolisce fuori dal desktop: e' un'immagine grande.
    let view = r.as_ref().ok().and_then(|d| d.sheets.last()).and_then(|s| crate::pic::decode(&s.0).ok()).map(|p| {
        let (mw, mh) = ((SIZE.0 - LEFT - 60) as usize, (SIZE.1 - 152) as usize);
        let (vw, vh) = if p.w * mh > p.h * mw { (mw, p.h * mw / p.w) } else { (p.w * mh / p.h, mh) };
        (p.scaled(vw, vh, 0xFF_FFFF), vw.max(1), vh.max(1))
    });
    change(|g| {
        let s = &mut g.scan;
        s.busy = None;
        match r {
            Ok(d) => {
                let n = d.sheets.len();
                s.message = (if n > 1 { tf!("{} fogli salvati in Documenti/Scansioni", "{} sheets saved in Documenti/Scans", n) } else { String::from(t("Salvata in Documenti/Scansioni", "Saved in Documenti/Scans")) }, C_OK());
                s.view = view;
                s.done = Some((d, w));
            }
            Err(e) => {
                let mut m = err(&e);
                if let Some(c) = m.get_mut(..1) {
                    c.make_ascii_uppercase();
                }
                s.message = (m, if crate::scansione::STOP.load(Ordering::Acquire) { C_DIM() } else { C_ERR() });
                // I fogli gia' presi restano: si puo' riprovare ad aggiungerne uno.
                if !w.before.is_empty() {
                    let d = Done { sheets: w.before.clone(), files: w.file.clone().into_iter().collect() };
                    s.done = Some((d, w));
                }
            }
        }
        g.stale(Kind::Scan);
        g.files_refresh();
    });
}
