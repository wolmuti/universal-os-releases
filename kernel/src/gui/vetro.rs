//! La scrivania di vetro: le isole in alto, la barra dei programmi in basso a sinistra, l'ora grande
//! e i riquadri "Oggi" e "Computer".

use super::orbita::look;
use super::*;
use crate::gfx::{Font, Icon};
use crate::lingua::t;

/// Le isole in alto.
const ISLE_Y: i32 = 8;
const ISLE_H: i32 = 32;
/// La barra dei programmi.
const BAR_H: i32 = 60;
const TILE: i32 = 42;
const GAP: i32 = 9;
/// Larghezza dei riquadri a destra.
const CARD_W: i32 = 262;

/// I programmi sempre presenti nella barra.
const PINS: [Kind; 5] = [Kind::Files, Kind::Browser, Kind::Shop, Kind::Notes, Kind::Terminal];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dk {
    Orbita,
    Pin(Kind),
    Win(usize),
    Ia,
}

/// Velature del vetro e filo di luce.
pub fn veil() -> u32 {
    if settings::contrast() {
        return 255;
    }
    if settings::light() { 190 } else { 168 }
}
pub fn edge() -> u32 {
    if settings::contrast() {
        return 255;
    }
    if settings::light() { 200 } else { 62 }
}

/// I colori di fondo delle finestre che diventano vetro.
pub fn keys() -> [(u32, u32); 3] {
    let k = if settings::contrast() { 255 } else if settings::light() { 215 } else { 205 };
    [(C_PANEL(), k), (C_SIDE(), k), (0x10141C, 228)]
}

fn rail(c: &mut Canvas, x: i32, y: i32, w: i32, pct: u64, col: u32) {
    c.round_rect(x, y, w, 6, 3, C_BORDER());
    let n = (w as u64 * pct.min(100) / 100) as i32;
    if n > 0 {
        c.round_rect(x, y, n.max(6), 6, 3, col);
    }
}

fn gb(b: u64) -> String {
    if b < 1 << 30 {
        return format!("{} MB", b >> 20);
    }
    let n = b * 10 >> 30;
    if n >= 1000 { format!("{} GB", n / 10) } else { format!("{}{}{} GB", n / 10, t(",", "."), n % 10) }
}

/// Misure per il riquadro "Computer", aggiornate ogni due secondi.
#[derive(Default)]
pub struct Meter {
    at: u64,
    busy: u64,
    disk_at: u64,
    pub cpu: u64,
    /// Usati e totali, in byte.
    pub mem: (u64, u64),
    pub disk: (u64, u64),
}
impl Meter {
    pub fn tick(&mut self, now: u64) -> bool {
        if now < self.at + 2000 {
            return false;
        }
        let busy = process::busy().iter().sum::<u64>() / 1_000_000;
        let span = (now - self.at) * crate::gdt::NCPU.load(Ordering::Relaxed).max(1) as u64;
        self.cpu = if self.at == 0 { 0 } else { (busy.saturating_sub(self.busy) * 100 / span.max(1)).min(100) };
        (self.at, self.busy) = (now, busy);
        let all = crate::memory::STATS.lock().total_usable;
        self.mem = (all.saturating_sub(crate::memory::free_pages() * crate::memory::PAGE), all);
        // Contare lo spazio libero costa: basta ogni tanto.
        if self.disk_at == 0 || now > self.disk_at + 60_000 {
            let [d, s] = crate::diagnosi::room();
            self.disk = (d.1 - d.0 + s.1 - s.0, d.1 + s.1);
            self.disk_at = now;
        }
        true
    }
}

impl Gui {
    /// La barra dei programmi: il suo riquadro e ogni pulsante (x, larghezza).
    fn dock(&self) -> ((i32, i32, i32, i32), Vec<(i32, i32, Dk)>) {
        let y = self.fb.h as i32 - BAR_H - 12;
        let (x0, room) = (14, self.fb.w as i32 - 28);
        let ia = 46 + width(Font::Bold, "Wolmuti AI");
        let mut v = alloc::vec![(x0 + 9, TILE, Dk::Orbita)];
        let mut x = x0 + 9 + TILE + 2 * GAP + 1;
        for k in PINS {
            v.push((x, TILE, Dk::Pin(k)));
            x += TILE + GAP;
        }
        // Le altre finestre aperte, sempre nello stesso ordine.
        let mut l: Vec<usize> = self.open_windows().into_iter().filter(|&i| !PINS.contains(&self.windows[i].kind) && self.windows[i].kind != Kind::Assistant).collect();
        l.sort_unstable();
        for i in l {
            if x + TILE + 3 * GAP + ia + 9 > room {
                break;
            }
            v.push((x, TILE, Dk::Win(i)));
            x += TILE + GAP;
        }
        x += GAP + 1;
        v.push((x, ia, Dk::Ia));
        ((x0, y, x + ia + 9 - x0, BAR_H), v)
    }

    pub(super) fn on_dock(&self) -> bool {
        let ((x, y, w, h), _) = self.dock();
        self.login.is_none() && (x..x + w).contains(&self.mx) && (y..y + h).contains(&self.my)
    }

    /// Il pulsante della barra sotto il puntatore.
    pub(super) fn dock_at(&self) -> Option<Dk> {
        if !self.on_dock() {
            return None;
        }
        self.dock().1.into_iter().find(|b| (b.0 - 4..b.0 + b.1 + 4).contains(&self.mx)).map(|b| b.2)
    }

    /// La zona da ridisegnare quando cambia un'installazione.
    pub(super) fn dock_zone(&self) -> (i32, i32, i32, i32) {
        let ((x, y, w, h), _) = self.dock();
        (x - 20, y - 50, x + w + 20, y + h + 12)
    }

    pub(super) fn dock_press(&mut self, d: Dk) {
        match d {
            Dk::Orbita => self.toggle_orbita(),
            Dk::Ia => self.assistant_toggle(),
            Dk::Pin(k) => {
                self.close_orbita();
                let i = self.index_of(k);
                if self.windows[i].visible && self.top() == Some(i) {
                    self.minimize(i);
                    self.sync_focus();
                } else {
                    self.act(Action::Open(k));
                }
            }
            Dk::Win(i) => {
                self.close_orbita();
                if self.windows[i].visible && self.top() == Some(i) {
                    self.minimize(i);
                    self.sync_focus();
                } else {
                    self.bring(i);
                }
            }
        }
        DIRTY.store(true, Ordering::Release);
    }

    /// Tasto destro sulla barra: apri o chiudi.
    pub(super) fn dock_menu(&mut self, d: Dk) {
        let i = match d {
            Dk::Pin(k) if self.windows[self.index_of(k)].visible => self.index_of(k),
            Dk::Win(i) => i,
            _ => {
                let l = alloc::vec![tasto::item(Icon::Pulse, t("Gestione attività", "Task manager"), t("Ctrl+Maiusc+Esc", "Ctrl+Shift+Esc"), Action::Open(Kind::Processes))];
                return self.menu_open(l);
            }
        };
        let l = alloc::vec![tasto::item(Icon::Grid, t("Porta davanti", "Bring to front"), "", Action::OrbOpen(i)), tasto::item(Icon::Close, t("Chiudi", "Close"), "", Action::OrbShut(i))];
        self.menu_open(l);
    }

    /// Icona e colore di una finestra: quelli del suo programma, se si riconosce dal titolo.
    pub(super) fn face(&self, i: usize) -> (u32, Icon) {
        let w = &self.windows[i];
        if !w.is_app() {
            return look(w.kind);
        }
        let title = w.title.to_lowercase();
        let known = self.orbita.all.iter().filter(|p| matches!(p.run, orbita::Run::Program(_) | orbita::Run::App(_)));
        let same = |n: &str| n.split_whitespace().next().is_some_and(|f| f.len() > 2 && title.contains(&f.to_lowercase()));
        known.clone().find(|p| title.contains(&p.name.to_lowercase())).or_else(|| known.clone().find(|p| same(&p.name))).map(|p| (p.color, p.icon)).unwrap_or(if finestre::mine(w.xid) { (0xB08CFF, Icon::Windows) } else { (0x7CB8FF, Icon::Grid) })
    }

    pub(super) fn draw_dock(&mut self, r: (i32, i32, i32, i32)) {
        let ((x, y, w, h), l) = self.dock();
        if x - 14 >= r.2 || y - 44 >= r.3 || x + w + 14 <= r.0 {
            return;
        }
        let acc = settings::accent();
        let light = settings::light();
        self.back.shadow(x, y + 5, w, h, 16, if light { 45 } else { 95 });
        self.back.glass(&self.soft, x, y, w, h, 22, C_PANEL(), veil(), edge());
        let (ty, top) = (y + (h - TILE) / 2 - 1, self.top());
        let sep = |c: &mut Canvas, x: i32| c.fill_alpha(x, y + 16, 1, h - 32, C_TEXT(), 50);
        sep(&mut self.back, l[0].0 + TILE + GAP);
        sep(&mut self.back, l[l.len() - 1].0 - GAP - 1);
        let (hot, work) = (self.dock_hot, self.inst_now().map(|w| w.1));
        for &(bx, bw, d) in &l {
            let over = hot == Some(d);
            let lift = if over { 2 } else { 0 };
            let mut open = false;
            match d {
                Dk::Orbita => {
                    if self.windows[self.index_of(Kind::Orbita)].visible {
                        self.back.round_rect(bx - 3, ty - 3, TILE + 6, TILE + 6, 14, acc);
                    }
                    self.back.shade(bx, ty, TILE, TILE, 11, 0xFFFFFF, if over { 0xBCD2F5 } else { 0xCFDDF5 });
                    symbol(&mut self.back, bx + 3, ty + 3, TILE - 6, 148);
                    if let Some(p) = work {
                        rail(&mut self.back, bx, y + h - 8, TILE, p.clamp(3, 100) as u64, acc);
                    }
                }
                Dk::Pin(k) => {
                    let (c, i) = look(k);
                    let n = self.index_of(k);
                    open = self.windows[n].visible || self.windows[n].low;
                    self.back.tile(i, bx, ty - lift, TILE, c);
                    if open {
                        self.back.round_rect(bx + TILE / 2 - if top == Some(n) { 8 } else { 3 }, y + h - 6, if top == Some(n) { 16 } else { 6 }, 3, 1, acc);
                    }
                }
                Dk::Win(n) => {
                    let (c, i) = self.face(n);
                    self.back.tile(i, bx, ty - lift, TILE, c);
                    self.back.round_rect(bx + TILE / 2 - if top == Some(n) { 8 } else { 3 }, y + h - 6, if top == Some(n) { 16 } else { 6 }, 3, 1, acc);
                }
                Dk::Ia => {
                    let on = self.windows[self.index_of(Kind::Assistant)].visible;
                    self.back.round_alpha(bx, ty, bw, TILE, 14, if on { acc } else { C_TEXT() }, if on { 90 } else if over { 48 } else { 28 });
                    self.back.icon(Icon::Spark, bx + 9, ty + 9, acc);
                    self.back.write(Font::Bold, bx + 36, ty + 13, "Wolmuti AI", C_TEXT());
                }
            }
            let _ = open;
            // Il nome, sopra al pulsante.
            if over && self.menu.is_none() && !matches!(d, Dk::Ia) {
                let name = match d {
                    Dk::Win(n) => gfx::fit(Font::Ui, &self.windows[n].title, 260),
                    Dk::Pin(k) => orbita::title(k),
                    _ => orbita::title(Kind::Orbita),
                };
                let nw = text_width(&name) + 24;
                let nx = (bx + TILE / 2 - nw / 2).max(8);
                self.back.glass(&self.soft, nx, y - 36, nw, 28, 14, C_PANEL(), 225, edge());
                self.back.text(nx + 12, y - 30, &name, C_TEXT());
            }
        }
    }

    /// Le due isole in alto: dove siamo, e lo stato del computer.
    pub(super) fn draw_isles(&mut self, r: (i32, i32, i32, i32)) {
        if r.1 >= TOPBAR + 14 {
            return;
        }
        let w = self.fb.w as i32;
        let acc = settings::accent();
        let (ty, iy) = (ISLE_Y + 8, ISLE_Y + 4);
        // Destra: si misura da destra a sinistra, poi si disegna.
        let (date, clock) = if SETTINGS.lock().real_clock {
            let d = crate::time::now_local();
            (orbita::day(), format!("{:02}:{:02}", d.hour, d.minute))
        } else {
            let ms = interrupts::uptime_ms();
            (t("acceso da", "on for").into(), format!("{:02}:{:02}", ms / 3_600_000, (ms / 60_000) % 60))
        };
        let end = w - 14;
        let clock_x = end - 16 - width(Font::Bold, &clock);
        let date_x = clock_x - 12 - text_width(&date);
        self.clock_at = date_x - 8;
        let sep_x = date_x - 14;
        let lang = ["IT", "EN", "FR", "PT", "ES"][crate::lingua::code() as usize];
        let lang_x = sep_x - 14 - text_width(lang);
        self.lang_at = lang_x - 7;
        let sound_x = lang_x - 38;
        self.sound_at = sound_x - 3;
        let bat = energia::battery_width();
        let bat_x = sound_x - bat;
        let (label, ok) = pannello::net_label();
        // Il nome della rete serve solo quando qualcosa non va.
        let nw = if ok { 0 } else { text_width(&label) + 6 };
        let bell_x = bat_x - 14 - nw - 24;
        let net_x = bell_x - 38;
        self.net_at = (net_x + 28, nw);
        let speed = ok && SETTINGS.lock().net_speed && w >= 1000;
        let x = net_x - 16 - if speed { 168 } else { 0 };
        self.back.shadow(x, ISLE_Y + 3, end - x, ISLE_H, 10, if settings::light() { 40 } else { 80 });
        self.back.glass(&self.soft, x, ISLE_Y, end - x, ISLE_H, 16, C_PANEL(), veil(), edge());
        if speed {
            // Posti fissi: l'isola non deve ballare quando cambiano le cifre.
            let (down, up) = crate::conta::speed().now;
            for (k, (arrow, n)) in [('↓', down), ('↑', up)].into_iter().enumerate() {
                self.back.text(x + 16 + k as i32 * 82, ty, &format!("{arrow} {}", tendine::rate(n)), acc);
            }
        }
        if self.windows[self.index_of(Kind::Net)].visible || self.my < TOPBAR && self.on_net() {
            self.back.round_alpha(net_x - 7, ISLE_Y + 3, 38 + nw, ISLE_H - 6, 13, C_TEXT(), 32);
        }
        let ink = if ok { C_TEXT() } else { C_WARN() };
        self.back.icon(if pannello::on_air() { Icon::Wifi } else { Icon::Cable }, net_x, iy, ink);
        if !ok {
            self.back.text(net_x + 28, ty, &label, ink);
        }
        self.draw_battery(bat_x, ty);
        self.draw_bell(bell_x, iy);
        self.notice_log();
        self.back.icon(Icon::Sound, sound_x, iy, C_TEXT());
        self.back.text(lang_x, ty, lang, C_TEXT());
        self.back.fill_alpha(sep_x, ISLE_Y + 8, 1, ISLE_H - 16, C_TEXT(), 50);
        self.back.text(date_x, ty, &date, C_TEXT());
        self.back.write(Font::Bold, clock_x, ty, &clock, C_TEXT());
        // Sinistra: il programma davanti, un avviso o un'installazione in corso.
        let work = self.inst_now();
        let (info, col) = if self.toast.1 > interrupts::uptime_ms() {
            (self.toast.0.clone(), C_WARN())
        } else if let Some(w) = work {
            (w.0, acc)
        } else {
            (self.top().map(|i| self.windows[i].title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| t("Scrivania", "Desktop").into()), C_DIM())
        };
        let (installed, admin) = vfs::with(|v| (v.installed, v.cred.uid == 0));
        let (note, nc) = if admin { (t("amministratore", "administrator"), C_WARN()) } else if !installed { (t("in prova, non installato", "trial, not installed"), C_DIM()) } else { ("", 0) };
        let name = width(Font::Bold, "Wolmuti OS");
        let tail = if note.is_empty() { 0 } else { text_width(note) + 14 };
        let info = gfx::fit(Font::Ui, &info, (x - 14 - 14 - 32 - name - 14 - tail).max(40));
        let lw = 32 + name + 14 + text_width(&info) + tail;
        self.back.shadow(14, ISLE_Y + 3, lw, ISLE_H, 10, if settings::light() { 40 } else { 80 });
        self.back.glass(&self.soft, 14, ISLE_Y, lw, ISLE_H, 16, C_PANEL(), veil(), edge());
        self.back.write(Font::Bold, 30, ty, "Wolmuti OS", C_TEXT());
        self.back.text(30 + name + 14, ty, &info, col);
        if !note.is_empty() {
            self.back.text(14 + lw - 16 - text_width(note), ty, note, nc);
        }
    }

    /// I riquadri ci sono se l'utente li vuole e lo schermo ha posto.
    fn cards(&self) -> bool {
        SETTINGS.lock().cards && self.fb.w >= 1000 && self.fb.h >= 640 && self.login.is_none() && !self.windows[self.index_of(Kind::Hello)].visible
    }

    /// Il riquadro da ridisegnare quando cambiano le misure.
    pub(super) fn card_zone(&self) -> Option<(i32, i32, i32, i32)> {
        let x = self.fb.w as i32 - 14 - CARD_W;
        self.cards().then_some((x, TOPBAR + 8, x + CARD_W, TOPBAR + 8 + 660))
    }

    /// Quello che sta sullo sfondo, sotto le finestre.
    pub(super) fn draw_back(&mut self, r: (i32, i32, i32, i32)) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let foot = format!("Wolmuti OS {} - {}", env!("CARGO_PKG_VERSION"), crate::pagine::tag());
        let fw = width(Font::Small, &foot);
        if r.3 > h - 34 && r.2 > w - fw - 40 {
            let (ink, a) = if self.bright(w - fw / 2 - 16, h - 20) { (0xFFFFFF, 120) } else { (0x080C1A, 110) };
            self.back.round_alpha(w - fw - 34, h - 32, fw + 20, 20, 10, ink, a);
            self.back.write(Font::Small, w - fw - 24, h - 29, &foot, if ink == 0 || ink == 0x080C1A { 0xD5DCEA } else { 0x1B2233 });
        }
        if !self.cards() {
            return;
        }
        let (style, text) = {
            let s = SETTINGS.lock();
            (s.wallpaper, s.lettering)
        };
        // Gli sfondi con la scritta grande al centro non lasciano posto all'ora.
        if (style == 0 || style == sfondi::OWN || text != 0) && SETTINGS.lock().real_clock {
            let d = crate::time::now_local();
            let clock = format!("{:02}:{:02}", d.hour, d.minute);
            let y = h * 23 / 100;
            if r.1 < y + 140 && r.3 > y {
                let ink = if self.bright(w / 2, y + 50) { 0x1B2233 } else { 0xF8FAFF };
                self.back.write(Font::Clock, (w - width(Font::Clock, &clock)) / 2, y, &clock, ink);
                let day = agenda::long_day();
                self.back.write(Font::Title, (w - width(Font::Title, &day)) / 2, y + 108, &day, ink);
            }
        }
        let x = w - 14 - CARD_W;
        if r.2 <= x - 14 {
            return;
        }
        let (tx, tw) = (x + 18, CARD_W - 36);
        let light = settings::light();
        let shown = SETTINGS.lock().shown;
        let mut y = TOPBAR + 8;
        let right = |c: &mut Canvas, y: i32, s: &str| c.write(Font::Small, tx + tw - width(Font::Small, s), y, s, C_DIM());
        if shown & 1 != 0 {
        // Oggi.
        let l = self.agenda.today();
        let n = l.len().min(3) as i32;
        let ch = 52 + if n == 0 { 26 } else { n * 42 };
        self.back.shadow(x, y + 5, CARD_W, ch, 16, if light { 40 } else { 80 });
        self.back.glass(&self.soft, x, y, CARD_W, ch, 20, C_PANEL(), veil(), edge());
        self.back.write(Font::Bold, tx, y + 16, t("Oggi", "Today"), C_TEXT());
        if n == 0 {
            self.back.text(tx, y + 44, t("Nessun impegno", "Nothing planned"), C_DIM());
        } else {
            right(&mut self.back, y + 17, &if l.len() == 1 { String::from(t("1 impegno", "1 event")) } else { tf!("{} impegni", "{} events", l.len()) });
        }
        for (k, (at, what)) in l.iter().take(3).enumerate() {
            let y = y + 46 + k as i32 * 42;
            self.back.round_rect(tx, y, 4, 32, 2, [0xFFB26B, 0x7CC4FF, 0xC3A5FF][k]);
            self.back.text(tx + 14, y, &gfx::fit(Font::Ui, what, tw - 14), C_TEXT());
            self.back.write(Font::Small, tx + 14, y + 17, if at.is_empty() { t("Tutto il giorno", "All day") } else { at.trim() }, C_DIM());
        }
        y += ch + 14;
        }
        if shown & 2 != 0 {
        // Computer. In prova dalla ISO non c'e' un disco.
        let m = &self.meter;
        let live = m.disk.1 == 0;
        let ch = if live { 133 } else { 174 };
        self.back.shadow(x, y + 5, CARD_W, ch, 16, if light { 40 } else { 80 });
        self.back.glass(&self.soft, x, y, CARD_W, ch, 20, C_PANEL(), veil(), edge());
        self.back.write(Font::Bold, tx, y + 16, t("Computer", "Computer"), C_TEXT());
        let of = |(a, b): (u64, u64)| tf!("{} di {}", "{} of {}", gb(a), gb(b));
        let pct = |(a, b): (u64, u64)| a * 100 / b.max(1);
        let rows = [(t("Memoria", "Memory"), of(m.mem), pct(m.mem), 0x7CC4FF), (t("Disco", "Disk"), of(m.disk), pct(m.disk), 0xC3A5FF), (t("Processore", "Processor"), format!("{}%", m.cpu), m.cpu, 0x7FE3B0)];
        for (k, (name, v, p, c)) in rows.into_iter().filter(|r| !live || r.0 != t("Disco", "Disk")).enumerate() {
            let y = y + 44 + k as i32 * 41;
            self.back.text(tx, y, name, C_TEXT());
            right(&mut self.back, y + 1, &v);
            rail(&mut self.back, tx, y + 22, tw, p, if light { blend(c, 0x0040A0, 60) } else { c });
        }
        y += ch + 14;
        }
        // Note veloci: i primi foglietti, se ce ne sono.
        let notes = self.memo.first();
        let ch = 52 + notes.len() as i32 * 26;
        if shown & 4 != 0 && !notes.is_empty() && y + ch < h - 40 {
            self.back.shadow(x, y + 5, CARD_W, ch, 16, if light { 40 } else { 80 });
            self.back.glass(&self.soft, x, y, CARD_W, ch, 20, C_PANEL(), veil(), edge());
            self.back.write(Font::Bold, tx, y + 16, t("Note", "Notes"), C_TEXT());
            for (k, n) in notes.iter().enumerate() {
                let yy = y + 46 + k as i32 * 26;
                self.back.round_rect(tx, yy + 2, 4, 16, 2, [0xFFC857, 0x7CB8FF, 0x4CD18C][k % 3]);
                self.back.text(tx + 14, yy, &gfx::fit(Font::Ui, n, tw - 14), C_TEXT());
            }
            y += ch + 14;
        }
        // Meteo: solo se in Meteo e' stata scelta una citta'.
        if let Some((city, now, say, sun)) = self.weather.card().filter(|_| shown & 8 != 0 && y + 96 < h - 40) {
            self.back.shadow(x, y + 5, CARD_W, 96, 16, if light { 40 } else { 80 });
            self.back.glass(&self.soft, x, y, CARD_W, 96, 20, C_PANEL(), veil(), edge());
            self.back.write(Font::Bold, tx, y + 16, &gfx::fit(Font::Bold, city, tw - 60), C_TEXT());
            right(&mut self.back, y + 17, "Open-Meteo");
            Self::mark_at(&mut self.back, tx, y + 48, 28, sun);
            let nw = self.back.write(Font::Title, tx + 40, y + 48, &now, C_TEXT());
            self.back.text(tx + 40 + nw + 12, y + 54, &gfx::fit(Font::Ui, say, tw - 52 - nw), C_DIM());
        }
    }

    /// Lo sfondo in quel punto e' chiaro?
    fn bright(&self, x: i32, y: i32) -> bool {
        let p = self.soft.px[y.clamp(0, self.soft.h as i32 - 1) as usize * self.soft.w + x.clamp(0, self.soft.w as i32 - 1) as usize];
        (p >> 16 & 255) + (p >> 8 & 255) * 2 + (p & 255) > 640
    }
}

/// Il simbolo di wolmuti, scuro, in un quadrato di lato `s`, con il pallino al posto `dot` dell'orbita.
/// Nella meta' alta dell'orbita il pallino passa dietro la W.
pub fn symbol(c: &mut Canvas, x: i32, y: i32, s: i32, dot: usize) {
    const N: i32 = 96;
    let layer = |c: &mut Canvas, l: usize, col: u32| {
        for v in 0..s {
            for u in 0..s {
                // Quattro punti a meta' strada bastano per misure vicine all'originale.
                let a: u32 = [(1, 1), (3, 1), (1, 3), (3, 3)].iter().map(|(du, dv)| SYMBOL[((((v * 4 + dv) * N / (s * 4)).min(N - 1) * N + ((u * 4 + du) * N / (s * 4)).min(N - 1)) * 2) as usize + l] as u32).sum();
                if a != 0 {
                    c.fill_alpha(x + u, y + v, 1, 1, col, a / 4);
                }
            }
        }
    };
    let at = (N * N * 2) as usize + dot % 150 * 4;
    let p = |k: usize| i16::from_le_bytes([SYMBOL[at + k], SYMBOL[at + k + 1]]) as i32;
    let ball = |c: &mut Canvas| c.circle((x + s / 2) * 4 + p(0) * s / 4096, (y + s / 2) * 4 + p(2) * s / 4096, (s * 4 * 50 / 1000).max(8), 0, 0x0B1F3A);
    layer(c, 0, 0x778198);
    if dot % 150 >= 75 {
        ball(c);
    }
    layer(c, 1, 0x4FA1E0);
    if dot % 150 < 75 {
        ball(c);
    }
}
