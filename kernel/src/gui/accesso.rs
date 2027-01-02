//! Accessibilita': la lente attorno al puntatore e l'uso delle finestre del sistema dalla tastiera.

use super::*;
use core::sync::atomic::AtomicBool;

/// La lente e' accesa: lo legge il Pannello di controllo.
pub static LENS: AtomicBool = AtomicBool::new(false);

impl Gui {
    /// Piu' o meno ingrandimento della lente: da spenta a 2, 3 e 4 volte.
    pub(super) fn lens_step(&mut self, d: i32) {
        self.lens = match (self.lens as i32 + d).max(0) {
            0 => 0,
            1 => if d > 0 { 2 } else { 0 },
            n => n.min(4) as u8,
        };
        LENS.store(self.lens != 0, Ordering::Relaxed);
        let now = interrupts::uptime_ms();
        self.toast = (if self.lens == 0 { String::from(t("Lente spenta", "Magnifier off")) } else { tf!("Lente: {} volte", "Magnifier: {} times", self.lens) }, now + 1800);
        self.stale(Kind::Panel);
        DIRTY.store(true, Ordering::Release);
    }

    /// Il riquadro ingrandito, centrato sul puntatore.
    pub(super) fn lens_draw(&mut self) {
        let f = self.lens as i32;
        if f < 2 || self.login.is_some() {
            return;
        }
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let (lw, lh) = (480.min(w - 12) / f * f, 300.min(h - 12) / f * f);
        let (sw, sh) = (lw / f, lh / f);
        let (sx, sy) = ((self.mx - sw / 2).clamp(0, w - sw), (self.my - sh / 2).clamp(0, h - sh));
        let mut src = Vec::with_capacity((sw * sh) as usize);
        for y in sy..sy + sh {
            let at = y as usize * self.back.w + sx as usize;
            src.extend_from_slice(&self.back.px[at..at + sw as usize]);
        }
        let (dx, dy) = ((self.mx - lw / 2).clamp(6, w - lw - 6), (self.my - lh / 2).clamp(6, h - lh - 6));
        self.back.fill(dx - 3, dy - 3, lw + 6, lh + 6, settings::accent());
        self.back.fill(dx - 1, dy - 1, lw + 2, lh + 2, 0);
        for y in 0..lh {
            let row = &src[(y / f * sw) as usize..((y / f + 1) * sw) as usize];
            for x in 0..lw {
                self.back.put(dx + x, dy + y, row[(x / f) as usize]);
            }
        }
    }

    /// La finestra del sistema in cui Tab sceglie i pulsanti: non quelle in cui si scrive.
    fn nav_window(&self) -> Option<usize> {
        if self.windows[self.index_of(Kind::Orbita)].visible || self.desk.focus {
            return None;
        }
        let i = self.top()?;
        let w = &self.windows[i];
        (!w.is_app() && !matches!(w.kind, Kind::Terminal | Kind::Notes | Kind::Browser | Kind::Feedback | Kind::Assistant | Kind::Orbita | Kind::Login | Kind::Dialog | Kind::Emoji | Kind::Keys | Kind::Setup)).then_some(i)
    }

    /// I pulsanti veri della finestra, nell'ordine in cui sono disegnati.
    fn nav_hits(&self, i: usize) -> Vec<usize> {
        let l = &self.windows[i].hits;
        (0..l.len()).filter(|&k| l[k].a != Action::Nothing && l[k].w > 0 && l[k].h > 0 && (k == 0 || l[k - 1].a != l[k].a)).collect()
    }

    /// Tab, Maiusc+Tab, Invio, Spazio ed Esc per il riquadro dei pulsanti. Vero se il tasto e' stato usato.
    pub(super) fn nav_key(&mut self, key: &DecodedKey) -> bool {
        let Some(i) = self.nav_window() else {
            self.nav = None;
            return false;
        };
        if self.nav.is_some_and(|n| n.0 != i) {
            self.nav = None;
        }
        let l = self.nav_hits(i);
        match key {
            DecodedKey::Unicode('\t') if !l.is_empty() => {
                let back = self.keys.held(50) || self.keys.held(62);
                let at = self.nav.and_then(|n| l.iter().position(|&k| k == n.1));
                let next = match (at, back) {
                    (None, false) => 0,
                    (None, true) => l.len() - 1,
                    (Some(p), false) => (p + 1) % l.len(),
                    (Some(p), true) => (p + l.len() - 1) % l.len(),
                };
                self.nav = Some((i, l[next]));
                let label = self.label(i, l[next]);
                crate::parla::say(&label);
                true
            }
            DecodedKey::Unicode('\n' | '\r' | ' ') | DecodedKey::RawKey(KeyCode::Return) if self.nav.is_some() => {
                let k = self.nav.unwrap().1;
                match self.windows[i].hits.get(k).map(|h| h.a) {
                    Some(a) => {
                        self.act(a);
                        self.windows[i].stale = true;
                    }
                    None => self.nav = None,
                }
                true
            }
            DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) if self.nav.is_some() => {
                self.nav = None;
                true
            }
            _ => false,
        }
    }

    /// Per il lettore dello schermo: le scritte della finestra riunite in righe (posto, fine, testo). Le parole
    /// di una stessa riga stanno insieme se non c'e' un vuoto largo fra l'una e l'altra.
    fn lines(&self, i: usize) -> Vec<(i32, i32, i32, String)> {
        let mut l: Vec<&(i32, i32, String)> = self.windows[i].words.iter().collect();
        l.sort_by_key(|t| (t.1, t.0));
        let mut out: Vec<(i32, i32, i32, String)> = Vec::new();
        for (x, y, s) in l {
            let end = x + crate::gfx::text_width(s);
            match out.last_mut() {
                Some(r) if r.1 == *y && *x - r.2 < 16 => {
                    r.3.push(' ');
                    r.3.push_str(s);
                    r.2 = r.2.max(end);
                }
                _ => out.push((*x, *y, end, s.clone())),
            }
        }
        out
    }

    /// Il nome del pulsante `k` della finestra `i`: le scritte dentro il suo riquadro o, se non ne ha (un
    /// interruttore), la riga piu' vicina a sinistra.
    fn label(&self, i: usize, k: usize) -> String {
        let Some(h) = self.windows[i].hits.get(k) else { return String::new() };
        let l = self.lines(i);
        let inside: Vec<&str> = l.iter().filter(|r| r.0 >= h.x - 2 && r.0 < h.x + h.w && r.1 >= h.y - 6 && r.1 < h.y + h.h).map(|r| r.3.as_str()).collect();
        let inside = inside.join(", ");
        if inside.chars().count() >= 12 {
            return inside;
        }
        // Un nome corto («Recupera», «acceso») o nessun nome: serve anche la riga a cui si riferisce, cioe' le
        // scritte alla stessa altezza a sinistra che non sono il nome di un altro pulsante.
        let near = if inside.is_empty() { h.h.max(24) } else { 12 };
        let hits = &self.windows[i].hits;
        let other = |r: &(i32, i32, i32, String)| hits.iter().enumerate().any(|(n, o)| n != k && o.a != h.a && r.0 >= o.x - 2 && r.0 < o.x + o.w && r.1 >= o.y - 6 && r.1 < o.y + o.h);
        let mut row: Vec<&(i32, i32, i32, String)> = l.iter().filter(|r| r.0 < h.x - 2 && (r.1 - h.y).abs() < near && !other(r)).collect();
        row.sort_by_key(|r| r.0);
        let mut parts: Vec<&str> = row.iter().map(|r| r.3.as_str()).collect();
        if !inside.is_empty() {
            parts.push(&inside);
        }
        if parts.is_empty() { String::from(t("pulsante", "button")) } else { parts.join(", ") }
    }

    /// Tutte le scritte della finestra: una colonna alla volta da sinistra, ciascuna dall'alto in basso. Le
    /// righe di uno stesso paragrafo (stesso inizio, una sotto l'altra) si leggono di seguito.
    fn all_words(&self, i: usize) -> String {
        let mut l = self.lines(i);
        // Le colonne: gli inizi di riga a meno di 24 punti l'uno dall'altro sono la stessa colonna.
        let mut starts: Vec<i32> = l.iter().map(|r| r.0).collect();
        starts.sort_unstable();
        let mut cols: Vec<i32> = Vec::new();
        for x in starts {
            if cols.last().is_none_or(|c| x - *c >= 24) {
                cols.push(x);
            }
        }
        let col = |x: i32| cols.iter().rposition(|c| *c <= x).unwrap_or(0);
        l.sort_by_key(|r| (col(r.0), r.1, r.0));
        let mut out = String::new();
        let mut before: Option<(i32, i32)> = None;
        for r in &l {
            if let Some((x, y)) = before {
                out.push_str(if x == r.0 && r.1 - y <= 28 { " " } else { ". " });
            }
            out.push_str(&r.3);
            before = Some((r.0, r.1));
        }
        out
    }

    /// Win+Ctrl+Invio: accende o spegne il lettore dello schermo.
    pub(super) fn reader_toggle(&mut self) {
        let on = !settings::reader();
        if on && !crate::parla::ready() {
            crate::avvisi::add(t("Accessibilità", "Accessibility"), t("Per il lettore dello schermo installa prima «eSpeak NG» dallo Store.", "For the screen reader, first install eSpeak NG from the Store."));
            return;
        }
        if !on {
            crate::parla::hush();
        }
        settings::READER.store(on, Ordering::Relaxed);
        self.save_settings();
        self.read_top = None;
        self.windows.iter_mut().for_each(|w| w.stale = true);
        crate::avvisi::add(t("Accessibilità", "Accessibility"), if on { t("Lettore dello schermo acceso. Win+Ctrl+Invio lo spegne.", "Screen reader on. Win+Ctrl+Enter turns it off.") } else { t("Lettore dello schermo spento.", "Screen reader off.") });
    }

    /// Win+Ctrl+R: legge tutta la finestra davanti.
    pub(super) fn reader_all(&mut self) {
        if let Some(i) = self.top() {
            let s = format!("{}. {}", self.windows[i].title, self.all_words(i));
            crate::parla::say(&s);
        }
    }

    /// A ogni giro: dice la finestra che e' venuta davanti e la scritta su cui il puntatore si e' fermato.
    pub(super) fn reader_tick(&mut self, now: u64) {
        if !settings::reader() {
            return;
        }
        let top = self.top().map(|i| (i, self.windows[i].title.clone()));
        // Una finestra appena comparsa non ha ancora le sue scritte: si aspetta che sia disegnata.
        if top.as_ref().is_some_and(|t| self.windows[t.0].stale) {
            return;
        }
        if top != self.read_top {
            self.read_top = top.clone();
            if let Some((i, title)) = top {
                // Le finestre di domanda e di benvenuto si leggono intere: vanno capite prima di rispondere.
                let s = match self.windows[i].kind {
                    Kind::Dialog | Kind::Hello | Kind::Notices => format!("{}. {}", title, self.all_words(i)),
                    Kind::App => format!("{}, {}", title, t("programma", "program")),
                    _ => format!("{}, {}", title, t("finestra", "window")),
                };
                crate::parla::say(&s);
            }
            return;
        }
        if (self.mx, self.my) != (self.read_at.0, self.read_at.1) {
            self.read_at = (self.mx, self.my, now, false);
            return;
        }
        if self.read_at.3 || now < self.read_at.2 + 450 {
            return;
        }
        self.read_at.3 = true;
        let Some(i) = self.top() else { return };
        let (ox, oy) = self.windows[i].origin();
        let (lx, ly) = (self.mx - ox, self.my - oy);
        if lx < 0 || ly < 0 || lx >= self.windows[i].cw || ly >= self.windows[i].ch {
            return;
        }
        let under = self.lines(i).into_iter().find(|r| lx >= r.0 - 2 && lx < r.2 + 4 && ly >= r.1 - 4 && ly < r.1 + 22);
        if let Some(r) = under {
            crate::parla::say(&r.3);
        }
    }

    /// Il riquadro attorno al pulsante scelto con Tab.
    pub(super) fn nav_draw(&mut self) {
        let Some((i, k)) = self.nav else { return };
        if self.nav_window() != Some(i) {
            return;
        }
        let Some(h) = self.windows[i].hits.get(k) else { return };
        let (cx, cy) = self.windows[i].origin();
        let (x, y, w, hh) = (cx + h.x - 2, cy + h.y - 2, h.w + 4, h.h + 4);
        let c = settings::accent();
        for (x, y, w, hh) in [(x, y, w, 2), (x, y + hh - 2, w, 2), (x, y, 2, hh), (x + w - 2, y, 2, hh)] {
            self.back.fill(x, y, w, hh, c);
        }
    }
}
