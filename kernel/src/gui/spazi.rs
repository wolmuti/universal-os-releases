//! Scrivanie multiple e finestre affiancate con la tastiera.
//! Win+Ctrl+freccia cambia scrivania, con Maiusc porta con se' la finestra davanti;
//! Win+freccia mette la finestra davanti a sinistra, a destra, a tutto schermo o la riduce.
use super::*;

pub(super) const SPACES: u8 = 4;

impl Gui {
    /// La finestra appartiene a una scrivania (menu, avvisi e finestre figlie seguono il resto).
    fn roams(&self, i: usize) -> bool {
        let w = &self.windows[i];
        if w.is_app() {
            return w.xid != 0 && w.flags & F_OVERRIDE == 0 && !self.windows.iter().any(|p| p.xid != 0 && p.xid == w.parent);
        }
        !matches!(w.kind, Kind::Orbita | Kind::Net | Kind::Energy | Kind::Notices | Kind::Emoji | Kind::Hello | Kind::Login | Kind::Dialog)
    }

    /// Passa alla scrivania `n`: le finestre di questa si mettono da parte, tornano quelle dell'altra.
    pub(super) fn go_space(&mut self, n: u8) {
        if n >= SPACES || n == self.space || self.login.is_some() || self.dialog.is_some() {
            return;
        }
        self.close_orbita();
        self.menu = None;
        let here: Vec<usize> = self.order.iter().copied().filter(|&i| self.windows[i].visible && self.roams(i)).collect();
        for i in here {
            self.minimize(i);
            (self.windows[i].away, self.windows[i].desk) = (true, self.space);
        }
        self.space = n;
        let back: Vec<usize> = self.order.iter().copied().filter(|&i| self.windows[i].away && self.windows[i].desk == n).collect();
        for i in back {
            self.windows[i].away = false;
            self.bring(i);
        }
        self.toast = (tf!("Scrivania {} di {}", "Desktop {} of {}", n + 1, SPACES), interrupts::uptime_ms() + 1800);
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    /// Scrivania accanto: `step` vale -1 o 1; con `carry` la finestra davanti viene con noi.
    pub(super) fn step_space(&mut self, step: i32, carry: bool) {
        let n = self.space as i32 + step;
        if n < 0 || n >= SPACES as i32 {
            return;
        }
        let with = if carry { self.top().filter(|&i| self.roams(i)) } else { None };
        self.go_space(n as u8);
        if let Some(i) = with {
            if self.windows[i].away {
                self.windows[i].away = false;
                self.bring(i);
            }
        }
    }

    /// Una finestra messa da parte torna davanti: prima si va alla sua scrivania.
    pub(super) fn space_of(&mut self, i: usize) {
        if self.windows[i].away {
            let d = self.windows[i].desk;
            self.windows[i].away = false;
            if d != self.space {
                self.go_space(d);
            }
        }
    }

    /// Mette la finestra davanti a sinistra (0), a destra (1), grande (2) o la rimpicciolisce (3).
    pub(super) fn tile(&mut self, side: u8) {
        let Some(i) = self.top().filter(|&i| self.roams(i)) else {
            return;
        };
        let (app, mine, flags, big) = {
            let w = &self.windows[i];
            (w.is_app(), finestre::mine(w.xid), w.flags, if w.is_app() { w.flags & ponte::F_MAX != 0 } else { w.old.is_some() })
        };
        if app && flags & F_FULL != 0 {
            return;
        }
        match side {
            2 if !big => {
                if app {
                    self.toggle_max(i)
                } else {
                    self.own_max(i)
                }
            }
            3 if big => {
                if app {
                    self.toggle_max(i)
                } else {
                    self.own_max(i)
                }
            }
            3 => self.minimize(i),
            0 | 1 => {
                let (l, top, b) = settings::bars();
                let half = (self.fb.w as i32 - l) / 2;
                let (x, h) = (if side == 0 { l } else { l + half }, self.fb.h as i32 - top - b);
                if !app {
                    if self.windows[i].old.is_none() {
                        let w = &self.windows[i];
                        self.windows[i].old = Some((w.x, w.y, w.cw, w.ch));
                    }
                    self.own_size(i, (x, top, half - 2, h - TITLE - 1));
                } else if flags & F_FIXED == 0 {
                    let (x, y, w, h) = if self.windows[i].frame() { (x + 1, top + TITLE, half - 2, h - TITLE - 1) } else { (x, top, half, h) };
                    if mine {
                        finestre::send(self.windows[i].xid, finestre::E_CONFIG, x, y, w, h, 1);
                    } else {
                        ponte::send(Ev::Geometry(self.windows[i].xid, x, y, w, h));
                    }
                }
            }
            _ => {}
        }
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }
}
