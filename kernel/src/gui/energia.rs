//! Il menu della batteria nella barra in alto, i tasti di accensione e la sospensione.

use super::*;
use crate::energia;
use crate::gfx::Icon;
use crate::lingua::t;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum En {
    Light(u32),
    Lid,
    Sleep,
    Lock,
}

const W: i32 = 340;

/// La batteria nella barra: contorno, carica e fulmine se e' attaccata alla corrente.
/// Quanto spazio prende la batteria nell'isola: niente, se non c'e'.
pub fn battery_width() -> i32 {
    energia::charge().map(|c| 52 + text_width(&format!("{}%", c.0))).unwrap_or(0)
}

fn picture(c: &mut Canvas, x: i32, y: i32, p: u32, up: bool, ink: u32) {
    let fill = if up { C_OK() } else if p <= 10 { C_ERR() } else if p <= 20 { C_WARN() } else { ink };
    c.round_rect(x, y, 26, 13, 4, ink);
    c.round_rect(x + 1, y + 1, 24, 11, 3, C_TOP());
    c.round_rect(x + 26, y + 4, 2, 5, 1, ink);
    c.round_rect(x + 3, y + 3, (20 * p as i32 / 100).max(2), 7, 2, fill);
}

/// Quanto e' alto il menu: dipende da quello che questo computer ha.
fn height(s: &energia::State) -> i32 {
    let live = s.batteries.iter().filter(|b| b.state >= 0).count() as i32;
    76 + if energia::light().is_some() { 78 } else { 0 } + if live > 0 { 20 + 44 * live } else { 0 } + if s.open.is_some() { 46 } else { 0 } + 72
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let s = energia::state();
    let acc = settings::accent();
    hits.push(Hit { x: 0, y: 0, w, h, a: Action::Nothing });
    c.fill(0, 0, w, h, C_PANEL());
    let line = |c: &mut Canvas, y: i32| c.fill(18, y, w - 36, 1, C_BORDER());
    c.round_rect(18, 18, 42, 42, 10, C_TITLE_ON());
    c.icon(Icon::Battery, 27, 27, acc);
    let title = energia::charge().map(|(p, ..)| tf!("Batteria {}%", "Battery {}%", p)).unwrap_or_else(|| t("Energia", "Power").into());
    c.write(Font::Bold, 74, 20, &title, C_TEXT());
    c.text(74, 41, &gfx::fit(Font::Ui, &energia::line(), w - 92), C_DIM());
    let mut y = 76;
    if let Some(p) = energia::light() {
        line(c, y);
        c.write(Font::Bold, 18, y + 12, t("Luminosità", "Brightness"), C_TEXT());
        let v = format!("{p}%");
        c.text(w - 18 - text_width(&v), y + 12, &v, C_DIM());
        c.icon(Icon::Sun, 18, y + 39, acc);
        let (bx, bw) = (54, w - 72);
        c.round_rect(bx, y + 47, bw, 8, 4, C_BORDER());
        let at = bw * p as i32 / 100;
        c.round_rect(bx, y + 47, at.max(8), 8, 4, acc);
        c.circle((bx + at.clamp(8, bw - 8)) * 4, (y + 51) * 4, 32, 0, C_TEXT());
        // Un clic lungo la barra porta la luce fin li', a passi di cinque.
        for i in 0..20 {
            hits.push(Hit { x: bx + bw * i / 20, y: y + 36, w: bw / 20 + 1, h: 30, a: Action::Energy(En::Light(5 * (i as u32 + 1))) });
        }
        y += 78;
    }
    let live: Vec<_> = s.batteries.iter().filter(|b| b.state >= 0).collect();
    if !live.is_empty() {
        line(c, y);
        y += 12;
        for b in &live {
            let name = if b.name.is_empty() { String::from(t("Batteria", "Battery")) } else { tf!("Batteria {}", "Battery {}", b.name) };
            c.text(18, y, &gfx::fit(Font::Ui, &name, w - 36), C_TEXT());
            let mut l = Vec::new();
            if b.design > 0 && b.full > 0 {
                l.push(tf!("Tiene ancora il {}% di quando era nuova", "Holds {}% of what it did when new", (b.full * 100 / b.design).min(100)));
            }
            if b.cycles > 0 {
                l.push(tf!("{} cariche", "{} cycles", b.cycles));
            }
            c.write(Font::Small, 18, y + 20, &gfx::fit(Font::Small, &l.join(", "), w - 36), C_DIM());
            y += 44;
        }
        y += 8;
    }
    if s.open.is_some() {
        line(c, y);
        c.text(18, y + 14, t("Sospendi quando chiudo il coperchio", "Sleep when I close the lid"), C_TEXT());
        let on = settings::SETTINGS.lock().lid;
        c.round_rect(w - 58, y + 12, 40, 22, 11, if on { settings::fill() } else { C_EDGE() });
        c.circle((w - 58 + if on { 29 } else { 11 }) * 4, (y + 23) * 4, 32, 0, if on { ink() } else { C_TEXT() });
        hits.push(Hit { x: w - 62, y: y + 8, w: 48, h: 30, a: Action::Energy(En::Lid) });
        y += 46;
    }
    line(c, y);
    let mut x = 18;
    for (s, a) in [(t("Sospendi", "Sleep"), Action::Energy(En::Sleep)), (t("Blocca", "Lock"), Action::Energy(En::Lock)), (t("Spegni", "Shut down"), Action::PowerOff)] {
        x += button(c, hits, x, y + 22, s, a, false) + 8;
    }
}

impl Gui {
    /// Disegna la batteria a sinistra di `e`; torna dove comincia.
    /// La batteria nell'isola in alto, da `x`.
    pub(super) fn draw_battery(&mut self, x: i32, y: i32) {
        let Some((p, up, _)) = energia::charge() else {
            self.energy_at = i32::MIN / 2;
            return;
        };
        self.energy_at = x;
        self.back.text(x + 36, y, &format!("{p}%"), if p <= 10 && !up { C_ERR() } else { C_TEXT() });
        picture(&mut self.back, x, y + 2, p, up, C_TEXT());
    }

    pub(super) fn on_energy(&self) -> bool {
        self.my < TOPBAR && (self.energy_at - 6..self.energy_at + 78).contains(&self.mx)
    }

    pub(super) fn toggle_energy(&mut self) {
        let i = self.index_of(Kind::Energy);
        if self.windows[i].visible {
            return self.close_energy();
        }
        self.dismiss();
        let (sw, h) = (self.fb.w as i32, height(&energia::state()));
        let win = &mut self.windows[i];
        if (win.cw, win.ch) != (W, h) {
            win.content = Canvas::new(W as usize, h as usize, C_PANEL());
            (win.cw, win.ch) = (W, h);
        }
        (win.x, win.y) = ((self.energy_at + 34 - W / 2).clamp(8, sw - W - 12), TOPBAR + 8);
        win.visible = true;
        win.stale = true;
        self.raise(i);
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn close_energy(&mut self) {
        let i = self.index_of(Kind::Energy);
        if self.windows[i].visible {
            self.windows[i].visible = false;
            self.sync_focus();
            DIRTY.store(true, Ordering::Release);
        }
    }

    pub(super) fn energy_act(&mut self, a: En) {
        match a {
            En::Light(p) => self.set_light(p),
            En::Lid => {
                {
                    let mut s = SETTINGS.lock();
                    s.lid = !s.lid;
                }
                self.save_settings();
            }
            En::Sleep => {
                self.close_energy();
                self.nap = 1;
            }
            En::Lock => {
                self.close_energy();
                self.lock();
            }
        }
        self.stale(Kind::Energy);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn light_step(&mut self, up: bool) {
        self.energy_events(alloc::vec![if up { "luce+" } else { "luce-" }]);
    }

    fn set_light(&mut self, p: u32) {
        energia::set_light(p);
        self.save_settings();
    }

    /// Tasti, coperchio e carica: dal ciclo principale, a schermo acceso.
    pub(super) fn energy_events(&mut self, l: Vec<&'static str>) {
        for e in l {
            match e {
                "luce+" | "luce-" => {
                    let Some(p) = energia::light() else { continue };
                    let p = if e == "luce+" { (p / 10 * 10 + 10).min(100) } else { p.div_ceil(10) * 10 - 10 }.max(5);
                    self.set_light(p);
                    self.toast = (tf!("Luminosità {}%", "Brightness {}%", p), interrupts::uptime_ms() + 1500);
                }
                // All'avvio torna la luce dell'ultima volta.
                "luce" => {
                    let p = SETTINGS.lock().light;
                    if p > 0 {
                        energia::set_light(p);
                    }
                }
                "chiuso" if SETTINGS.lock().lid => self.nap = 1,
                "sospendi" => self.nap = 1,
                // Un portatile dorme, un computer fisso (o una macchina virtuale) si spegne.
                "spegni" if energia::charge().is_some() => self.nap = 1,
                "spegni" => self.act(Action::PowerOff),
                _ => {}
            }
            self.stale(Kind::Energy);
            DIRTY.store(true, Ordering::Release);
        }
    }

    /// Una volta al secondo: avvisa quando la carica sta per finire, e spegne prima che manchi la corrente.
    pub(super) fn energy_tick(&mut self) {
        self.stale(Kind::Energy);
        let Some((p, up, _)) = energia::charge() else { return };
        let level = if up || p > 10 { 0 } else if p > 5 { 1 } else if p > 2 { 2 } else { 3 };
        let now = interrupts::uptime_ms();
        if level > self.low.0 {
            self.toast = (match level {
                1 => tf!("Batteria al {}%: collega l'alimentatore.", "Battery at {}%: plug in the charger.", p),
                2 => tf!("Batteria al {}%: salva il lavoro e collega l'alimentatore.", "Battery at {}%: save your work and plug in the charger.", p),
                _ => t("Batteria finita: fra un minuto spengo il computer.", "Battery empty: shutting down in one minute.").into(),
            }, now + if level == 3 { 60_000 } else { 15_000 });
            self.low.1 = now + 60_000;
        }
        self.low.0 = level;
        if level == 3 && now > self.low.1 {
            self.power = 1;
        }
    }

    /// Prima di dormire: schermo nero, e al risveglio serve la password.
    fn darken(&mut self) {
        self.menu = None;
        if self.login.is_none() && self.session {
            self.lock();
        }
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        self.back.clip = (0, 0, w, h);
        self.back.fill(0, 0, w, h, 0);
        self.present((0, 0, w, h));
    }
}

/// Dal ciclo principale. Vero se il computer dorme: allora il desktop non fa altro.
pub fn asleep() -> bool {
    let l = energia::take();
    if energia::asleep() {
        // Anche il pulsante del mouse sveglia; il movimento no, basta un urto al tavolo.
        let mut click = crate::ospite::pointer().iter().any(|p| p.buttons.is_some_and(|b| b != 0));
        without_interrupts(|| {
            if let Some(g) = GUI.lock().as_mut() {
                while let Some(ev) = g.decoder.next() {
                    click |= ev.left || ev.right || ev.middle;
                }
            }
        });
        if click {
            energia::stir();
        }
        if !energia::wake_up() {
            return true;
        }
        DIRTY.store(true, Ordering::Release);
    }
    let nap = without_interrupts(|| {
        let mut guard = GUI.lock();
        let Some(g) = guard.as_mut() else { return false };
        if !l.is_empty() {
            g.energy_events(l);
        }
        let nap = core::mem::take(&mut g.nap) != 0;
        if nap {
            g.darken();
        }
        nap
    });
    if nap {
        energia::sleep();
    }
    nap
}
