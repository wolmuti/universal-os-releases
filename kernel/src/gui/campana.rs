//! Il centro notifiche: la campanella nella barra in alto e l'elenco degli avvisi.

use super::*;
use crate::avvisi;
use crate::gfx::Icon;
use crate::lingua::t;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Nt {
    Clear,
    Quiet,
    Remove(usize),
}

const W: i32 = 380;
const ROW: i32 = 64;
const SHOWN: usize = 7;

fn height(n: usize) -> i32 {
    76 + if n == 0 { 56 } else { n.min(SHOWN) as i32 * ROW } + 58
}

/// Spezza il testo in al massimo due righe; la seconda si accorcia con i puntini.
fn two_lines(s: &str, room: i32) -> (String, String) {
    if text_width(s) <= room {
        return (s.into(), String::new());
    }
    let mut first = String::new();
    let mut rest = s;
    for (i, _) in s.match_indices(' ') {
        if text_width(&s[..i]) > room {
            break;
        }
        (first, rest) = (s[..i].into(), &s[i + 1..]);
    }
    if first.is_empty() {
        return (gfx::fit(Font::Ui, s, room), String::new());
    }
    (first, gfx::fit(Font::Ui, rest, room))
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let (list, _, quiet) = avvisi::state();
    let acc = settings::accent();
    hits.push(Hit { x: 0, y: 0, w, h, a: Action::Nothing });
    c.fill(0, 0, w, h, C_PANEL());
    c.round_rect(18, 18, 42, 42, 10, C_TITLE_ON());
    c.icon(Icon::Bell, 27, 27, acc);
    c.write(Font::Bold, 74, 20, t("Notifiche", "Notifications"), C_TEXT());
    let sub = match list.len() {
        0 => String::from(t("Nessun avviso", "No notifications")),
        1 => String::from(t("1 avviso", "1 notification")),
        n => tf!("{} avvisi", "{} notifications", n),
    };
    c.text(74, 41, &sub, C_DIM());
    let mut y = 76;
    c.fill(18, y, w - 36, 1, C_BORDER());
    if list.is_empty() {
        c.text(18, y + 20, t("Qui restano gli avvisi del sistema e dei programmi.", "Notices from the system and from programs stay here."), C_DIM());
        y += 56;
    }
    for (i, n) in list.iter().take(SHOWN).enumerate() {
        let from = if n.from.is_empty() { "Wolmuti OS" } else { &n.from };
        c.write(Font::Bold, 18, y + 9, &gfx::fit(Font::Bold, from, w - 130), C_TEXT());
        c.text(w - 44 - text_width(&n.time), y + 9, &n.time, C_DIM());
        c.icon(Icon::Close, w - 40, y + 5, C_DIM());
        hits.push(Hit { x: w - 44, y: y + 2, w: 32, h: 30, a: Action::Notice(Nt::Remove(i)) });
        let (a, b) = two_lines(&n.text, w - 36);
        c.text(18, y + 27, &a, C_TEXT());
        if !b.is_empty() {
            c.text(18, y + 43, &b, C_TEXT());
        }
        y += ROW;
        c.fill(18, y - 1, w - 36, 1, C_BORDER());
    }
    let mut x = 18;
    x += button(c, hits, x, y + 14, if quiet { t("Non disturbare: acceso", "Do not disturb: on") } else { t("Non disturbare: spento", "Do not disturb: off") }, Action::Notice(Nt::Quiet), quiet) + 8;
    if !list.is_empty() {
        button(c, hits, x, y + 14, t("Cancella tutto", "Clear all"), Action::Notice(Nt::Clear), false);
    }
}

impl Gui {
    /// La campanella nell'isola in alto, con un pallino se c'e' qualcosa di non visto.
    pub(super) fn draw_bell(&mut self, x: i32, y: i32) {
        self.bell_at = x;
        let i = self.index_of(Kind::Notices);
        if self.windows[i].visible || self.on_bell() {
            self.back.round_alpha(x - 7, settings::TOPBAR / 2 - 13, 38, 26, 13, C_TEXT(), 32);
        }
        self.back.icon(Icon::Bell, x, y, if avvisi::quiet() { C_DIM() } else { C_TEXT() });
        if avvisi::unread() > 0 {
            self.back.circle((x + 19) * 4, (y + 5) * 4, 16, 0, settings::accent());
        }
    }

    pub(super) fn on_bell(&self) -> bool {
        self.my < TOPBAR && (self.bell_at - 7..self.bell_at + 31).contains(&self.mx)
    }

    pub(super) fn toggle_bell(&mut self) {
        let i = self.index_of(Kind::Notices);
        if self.windows[i].visible {
            return self.close_bell();
        }
        self.dismiss();
        let (sw, h) = (self.fb.w as i32, height(avvisi::state().0.len()));
        let win = &mut self.windows[i];
        if (win.cw, win.ch) != (W, h) {
            win.content = Canvas::new(W as usize, h as usize, C_PANEL());
            (win.cw, win.ch) = (W, h);
        }
        (win.x, win.y) = ((self.bell_at + 12 - W / 2).clamp(8, sw - W - 12), TOPBAR + 8);
        win.visible = true;
        win.stale = true;
        avvisi::seen();
        self.raise(i);
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn close_bell(&mut self) {
        let i = self.index_of(Kind::Notices);
        if self.windows[i].visible {
            self.windows[i].visible = false;
            self.sync_focus();
            DIRTY.store(true, Ordering::Release);
        }
    }

    pub(super) fn notice_act(&mut self, a: Nt) {
        match a {
            Nt::Clear => avvisi::clear(),
            Nt::Quiet => avvisi::toggle_quiet(),
            Nt::Remove(i) => avvisi::remove(i),
        }
        // L'elenco ha cambiato altezza: la finestra si rifa' della misura giusta.
        let i = self.index_of(Kind::Notices);
        let h = height(avvisi::state().0.len());
        let win = &mut self.windows[i];
        if win.ch != h {
            win.content = Canvas::new(W as usize, h as usize, C_PANEL());
            win.ch = h;
        }
        win.stale = true;
        DIRTY.store(true, Ordering::Release);
    }

    /// Un avviso mostrato in alto abbastanza a lungo finisce anche nel centro notifiche.
    pub(super) fn notice_log(&mut self) {
        let now = interrupts::uptime_ms();
        if self.toast.1 > now + 5000 && self.toast.0 != self.toast_logged {
            self.toast_logged = self.toast.0.clone();
            avvisi::add("", &self.toast.0);
        }
    }
}
