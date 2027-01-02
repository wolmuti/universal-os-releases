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
