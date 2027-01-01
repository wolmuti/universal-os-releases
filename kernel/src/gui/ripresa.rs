//! Cattura di una zona dello schermo (Win+Maiusc+S) e registrazione dello schermo (Win+Alt+R).

use super::*;
use crate::registra;

impl Gui {
    /// Comincia la scelta della zona: lo schermo si scurisce e si trascina un rettangolo.
    pub(super) fn pick_start(&mut self) {
        if self.login.is_some() || self.dialog.is_some() {
            return;
        }
        self.close_orbita();
        self.menu = None;
        self.dismiss();
        self.pick = Some(None);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn pick_cancel(&mut self) {
        self.pick = None;
        DIRTY.store(true, Ordering::Release);
    }

    fn pick_rect(&self, from: (i32, i32)) -> (i32, i32, i32, i32) {
        (from.0.min(self.mx), from.1.min(self.my), from.0.max(self.mx) + 1, from.1.max(self.my) + 1)
    }

    /// Il mouse mentre si sceglie la zona: niente arriva alle finestre.
    pub(super) fn pick_mouse(&mut self, pressed: bool, released: bool, right: bool) {
        if right {
            return self.pick_cancel();
        }
        match self.pick {
            Some(None) if pressed => self.pick = Some(Some((self.mx, self.my))),
            Some(Some(from)) if released => {
                let r = self.pick_rect(from);
                self.pick = None;
                if r.2 - r.0 >= 8 && r.3 - r.1 >= 8 {
                    self.jobs.area = Some(r);
                }
            }
            _ => {}
        }
        DIRTY.store(true, Ordering::Release);
    }

    /// Il velo scuro e il rettangolo scelto, sopra tutto il resto.
    pub(super) fn pick_draw(&mut self) {
        let Some(p) = self.pick else { return };
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let Some(from) = p else {
            self.back.fill_alpha(0, 0, w, h, 0, 110);
            let s = t("Trascina per scegliere la zona da catturare. Esc annulla.", "Drag to choose the area to capture. Esc cancels.");
            let tw = text_width(s);
            self.back.round_rect((w - tw) / 2 - 16, h / 2 - 20, tw + 32, 40, 12, C_PANEL());
            self.back.text((w - tw) / 2, h / 2 - 8, s, C_TEXT());
            return;
        };
        let (x0, y0, x1, y1) = self.pick_rect(from);
        for (x, y, rw, rh) in [(0, 0, w, y0), (0, y1, w, h - y1), (0, y0, x0, y1 - y0), (x1, y0, w - x1, y1 - y0)] {
            if rw > 0 && rh > 0 {
                self.back.fill_alpha(x, y, rw, rh, 0, 110);
            }
        }
        let acc = settings::accent();
        for (x, y, rw, rh) in [(x0 - 1, y0 - 1, x1 - x0 + 2, 1), (x0 - 1, y1, x1 - x0 + 2, 1), (x0 - 1, y0, 1, y1 - y0), (x1, y0, 1, y1 - y0)] {
            self.back.fill(x, y, rw, rh, acc);
        }
        let s = format!("{} x {}", x1 - x0, y1 - y0);
        let ty = if y0 > 30 { y0 - 26 } else { y1 + 6 };
        self.back.round_rect(x0, ty, text_width(&s) + 16, 22, 6, C_PANEL());
        self.back.text(x0 + 8, ty + 3, &s, C_TEXT());
    }

    /// I punti di una zona dello schermo, senza puntatore e senza velo.
    pub(super) fn shot_area(&mut self, r: (i32, i32, i32, i32)) -> Canvas {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let mouse = core::mem::replace(&mut self.mouse_ok, false);
        self.render((0, 0, w, h));
        self.mouse_ok = mouse;
        let (x0, y0, x1, y1) = (r.0.clamp(0, w - 1), r.1.clamp(0, h - 1), r.2.clamp(1, w), r.3.clamp(1, h));
        let mut c = Canvas::new((x1 - x0).max(1) as usize, (y1 - y0).max(1) as usize, 0);
        let (cw, ch) = (c.w as i32, c.h as i32);
        c.blit_raw(unsafe { self.back.px.as_ptr().add(y0 as usize * self.back.w + x0 as usize) }, self.back.w, cw, ch, 0, 0);
        DIRTY.store(true, Ordering::Release);
        c
    }

    /// Avvia o ferma la registrazione dello schermo.
    pub(super) fn record_toggle(&mut self) {
        if self.login.is_some() {
            return;
        }
        let now = interrupts::uptime_ms();
        if registra::on() {
            self.jobs.rec_stop = true;
        } else if registra::start(self.fb.w, self.fb.h, now) {
            self.rec_next = now;
            self.toast = (t("Registrazione dello schermo avviata: Win+Alt+R la ferma.", "Screen recording started: Win+Alt+R stops it.").into(), now + 4000);
        } else {
            self.toast = (t("Non c'è abbastanza memoria per registrare lo schermo.", "There is not enough memory to record the screen.").into(), now + 6000);
        }
        DIRTY.store(true, Ordering::Release);
    }

    /// Dal ciclo del desktop: e' ora di un altro fotogramma?
    pub(super) fn record_tick(&mut self, now: u64) {
        if registra::on() && now >= self.rec_next {
            self.rec_next = now + registra::STEP;
            self.jobs.rec = true;
        }
    }
}
