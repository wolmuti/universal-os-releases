//! Luce notturna, scorciatoie del tasto Windows, cronologia degli appunti e il pallino di Orbita.

use super::*;
use crate::lingua::t;
use core::sync::atomic::AtomicU32;

/// Quanto e' calda la luce adesso, da 0 a 256: di sera ci si arriva un po' alla volta.
static NOW: AtomicU32 = AtomicU32::new(0);
/// Quanto verde e quanto blu restano, su 256: dal bianco appena caldo alla luce di una candela.
const WARM: [(u32, u32); 3] = [(232, 200), (212, 160), (180, 105)];

/// Le parti di verde e di blu da mostrare con la luminosita' `dim`.
pub fn scale(dim: u32) -> (u32, u32) {
    let k = NOW.load(Ordering::Relaxed);
    if k == 0 {
        return (dim, dim);
    }
    let (g, b) = WARM[(k >> 16) as usize % 3];
    let k = k & 0xFFFF;
    let part = |v: u32| dim * (256 - (256 - v) * k / 256) / 256;
    (part(g), part(b))
}

/// L'ora `h` sta fra `from` e `to`, anche a cavallo della mezzanotte.
fn between(h: u8, (from, to): (u8, u8)) -> bool {
    if from <= to { (from..to).contains(&h) } else { h >= from || h < to }
}

/// Le voci del pannello: la frase con le parole da toccare.
pub fn sentence() -> Vec<(String, Option<Action>)> {
    let s = SETTINGS.lock();
    let (m, w, n) = (settings::NIGHT[s.night_mode], settings::WARMTH[s.warmth], s.night);
    let mode = s.night_mode;
    drop(s);
    let mut l = alloc::vec![(t("È", "It is").into(), None), (t(m.0, m.1).into(), Some(Action::Night(0)))];
    if mode == 2 {
        l.push((t(", dalle", ", from").into(), None));
        l.push((format!("{}:00", n.0), Some(Action::Night(2))));
        l.push((t("alle", "to").into(), None));
        l.push((format!("{}:00", n.1), Some(Action::Night(3))));
    }
    if mode != 0 {
        l.push((t(", con colori", ", with colours that are").into(), None));
        l.push((t(w.0, w.1).into(), Some(Action::Night(1))));
    }
    l.push((".".into(), None));
    l
}

impl Gui {
    pub(super) fn night_change(&mut self, what: u8) {
        {
            let mut s = SETTINGS.lock();
            match what {
                0 => s.night_mode = (s.night_mode + 1) % settings::NIGHT.len(),
                1 => s.warmth = (s.warmth + 1) % settings::WARMTH.len(),
                2 => s.night.0 = (s.night.0 + 1) % 24,
                _ => s.night.1 = (s.night.1 + 1) % 24,
            }
        }
        self.save_settings();
        self.stale(Kind::Panel);
        self.night_tick(true);
    }

    /// Una volta al secondo; con `now` subito, senza passaggio.
    pub(super) fn night_tick(&mut self, now: bool) {
        let (mode, warmth, hours) = {
            let s = SETTINGS.lock();
            (s.night_mode, s.warmth as u32, s.night)
        };
        let on = mode == 1 || mode == 2 && between(crate::time::now_local().hour as u8, hours);
        let old = NOW.load(Ordering::Relaxed);
        let (k, end) = (old & 0xFFFF, if on { 256 } else { 0 });
        // Appena acceso il computer non si parte dal bianco.
        let k = if now || interrupts::uptime_ms() < 60_000 { end } else if k < end { (k + 8).min(end) } else { k.saturating_sub(8).max(end) };
        let new = if k == 0 { 0 } else { warmth << 16 | k };
        if new != old {
            NOW.store(new, Ordering::Relaxed);
            DIRTY.store(true, Ordering::Release);
        }
    }

    /// Passa alla tastiera seguente e lo dice in alto.
    pub(super) fn next_keyboard(&mut self) {
        let k = {
            let mut s = SETTINGS.lock();
            s.keyboard = (s.keyboard + 1) % settings::KEYBOARDS.len();
            s.keyboard
        };
        ponte::send(Ev::Keyboard(k as i32));
        self.jobs.keyboard = true;
        // Prima di entrare vale solo per scrivere la password.
        if self.login.is_none() {
            self.save_settings();
            self.toast = (tf!("Tastiera {}", "{} keyboard", t(settings::KEYBOARDS[k].0, settings::KEYBOARDS[k].1)), interrupts::uptime_ms() + 3000);
        }
        self.windows.iter_mut().for_each(|w| w.stale = true);
        DIRTY.store(true, Ordering::Release);
    }

    /// Un tasto premuto insieme a quello Windows.
    pub(super) fn win_key(&mut self, code: u8) {
        if code == 65 {
            return self.next_keyboard();
        }
        if self.login.is_some() || self.dialog.is_some() {
            return;
        }
        // Frecce: con Ctrl cambiano scrivania (con Maiusc la finestra davanti viene dietro), da sole affiancano.
        if let 111 | 113 | 114 | 116 = code {
            if self.keys.held(37) || self.keys.held(105) {
                match code {
                    113 | 114 => self.step_space(if code == 113 { -1 } else { 1 }, self.keys.held(50) || self.keys.held(62)),
                    _ => {}
                }
            } else {
                self.tile(match code {
                    113 => 0,
                    114 => 1,
                    111 => 2,
                    _ => 3,
                });
            }
            return;
        }
        match code {
            // V: appunti. E: Esplora. L: blocca. I: pannello.
            55 => self.clip_menu(),
            26 => self.show(Kind::Files),
            46 if self.session => self.lock(),
            31 => self.show(Kind::Panel),
            // Maiusc+S: cattura di una zona. Alt+R: registra lo schermo.
            39 if self.keys.held(50) || self.keys.held(62) => self.pick_start(),
            27 if self.keys.held(64) => self.record_toggle(),
            // + e -: la lente.
            21 | 86 => self.lens_step(1),
            20 | 82 => self.lens_step(-1),
            // Punto: le emoji.
            60 => self.toggle_emoji(),
            // Ctrl+Invio: lettore dello schermo. Ctrl+R: legge la finestra.
            36 | 104 if self.keys.held(37) || self.keys.held(105) => self.reader_toggle(),
            27 if self.keys.held(37) || self.keys.held(105) => self.reader_all(),
            // N: notifiche.
            57 => self.toggle_bell(),
            _ => return,
        }
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    fn clip_menu(&mut self) {
        self.close_orbita();
        let l = crate::ospite::history();
        if l.is_empty() {
            self.toast = (t("Non hai ancora copiato nessun testo.", "You have not copied any text yet.").into(), interrupts::uptime_ms() + 4000);
            return;
        }
        let mut items: Vec<_> = l.iter().enumerate().map(|(i, s)| {
            let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
            tasto::item(gfx::Icon::Text, &gfx::fit(Font::Ui, &one, 420), "", Action::Clip(i))
        }).collect();
        tasto::line(&mut items);
        items.push(tasto::item(gfx::Icon::Trash, t("Svuota la cronologia", "Clear the history"), "", Action::ClipClear));
        let h = items.len() as i32 * 28 + 24;
        self.menu_open(items);
        self.menu_put((self.fb.w as i32 - 500) / 2, (self.fb.h as i32 - h) / 2);
        self.menu_first();
    }

    pub(super) fn clip_use(&mut self, i: usize) {
        if let Some(s) = crate::ospite::history().get(i) {
            crate::ospite::copy(s);
            // Il tempo perche' anche i programmi Linux vedano il testo nuovo.
            self.paste_at = interrupts::uptime_ms() + 350;
        }
    }

    pub(super) fn clip_tick(&mut self, now: u64) {
        if self.paste_at != 0 && now >= self.paste_at {
            self.paste_at = 0;
            for sc in [0x1D, 0x2F, 0xAF, 0x9D] {
                interrupts::push_scancode(sc);
            }
        }
    }

    /// Il pallino gira solo mentre Orbita e' aperta, un giro ogni sei secondi.
    pub(super) fn planet_tick(&mut self, now: u64) {
        let i = self.index_of(Kind::Orbita);
        let w = &mut self.windows[i];
        if !w.visible || w.stale || self.orbita.grid || !self.orbita.text.trim().is_empty() {
            if !w.visible {
                (self.orbita.dot, self.planet) = (148, 0);
            }
            return;
        }
        let n = (now / 40) as usize;
        if n == self.planet {
            return;
        }
        let step = if self.planet == 0 { 0 } else { n - self.planet };
        self.planet = n;
        self.orbita.dot = (self.orbita.dot + step.min(5)) % 150;
        let (x, y, s) = orbita::planet(&mut w.content, self.orbita.dot);
        let r = (w.x + x, w.y + y, w.x + x + s, w.y + y + s);
        self.damage(r);
    }
}
