//! Il menu a tendina della rete e la finestra di benvenuto di chi avvia dalla ISO.

use super::*;
use crate::gfx::Icon;
use crate::lingua::{en, t};

/// Misure del menu della rete: piu' alto se c'e' il Wi-Fi, senza grafico sugli schermi bassi.
fn net_size(air: bool, sh: i32) -> (i32, i32) {
    let base = 486 + if air { AIR_ROWS * radio::ROW } else { 0 };
    (372, if base + GRAPH + TOPBAR + 16 <= sh { base + GRAPH } else { base })
}
const AIR_ROWS: i32 = 3;
const GRAPH: i32 = 84;
pub const HELLO: (i32, i32) = (760, 330);

fn line(c: &mut Canvas, y: i32) {
    c.fill(18, y, c.w as i32 - 36, 1, C_BORDER());
}

/// Byte al secondo in parole: "2,4 MB/s", "180 kB/s".
pub fn rate(n: u64) -> String {
    let (n, unit) = match n {
        0..=999_499 => return format!("{} kB/s", n.div_ceil(1000)),
        1_000_000_000.. => (n / 1_000_000, "GB/s"),
        _ => (n / 1000, "MB/s"),
    };
    if n >= 99_500 {
        return format!("{} {unit}", (n + 500) / 1000);
    }
    format!("{}{}{} {unit}", n / 1000, if en() { "." } else { "," }, n % 1000 / 100)
}

/// L'ultimo minuto: la ricezione e' piena, l'invio solo una linea.
fn graph(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, s: &crate::conta::Speed) {
    let top = s.past.iter().map(|p| p.0.max(p.1)).max().unwrap_or(0).max(20_000);
    let gap = crate::conta::MINUTE - s.past.len();
    // Altezze in sedicesimi di pixel, dal basso.
    let get = |up: bool| {
        (0..crate::conta::MINUTE).map(|i| i.checked_sub(gap).map_or(0, |i| {
            let p = s.past[i];
            ((if up { p.1 } else { p.0 }) * (h as u64 - 4) * 16 / top) as i32
        })).collect::<Vec<i32>>()
    };
    let (down, up) = (get(false), get(true));
    c.chart(x, y, w, h, &up, C_DIM(), 0);
    c.chart(x, y, w, h, &down, settings::accent(), 60);
    c.fill(x, y + h, w, 1, C_BORDER());
}

/// Riquadro con un'icona dentro.
fn badge(c: &mut Canvas, x: i32, y: i32, i: Icon) {
    c.round_rect(x, y, 42, 42, 10, C_TITLE_ON());
    c.icon(i, x + 9, y + 9, settings::accent());
}

pub fn draw_net(c: &mut Canvas, hits: &mut Vec<Hit>, cards: (&[String], &[String]), air: Option<&crate::schede::Wifi>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    hits.push(Hit { x: 0, y: 0, w, h, a: Action::Nothing });
    c.fill(0, 0, w, h, C_PANEL());
    let on_air = pannello::on_air();
    let n = net::status();
    // La scheda in uso e' il Wi-Fi ma non e' collegata.
    let away = n.as_ref().is_some_and(|n| !n.link && n.nic.starts_with("Wi-Fi"));
    badge(c, 18, 18, if on_air { Icon::Wifi } else { Icon::Cable });
    let title = match air {
        Some(a) if on_air => gfx::fit(Font::Bold, &a.ssid, w - 92),
        _ if away => t("Nessuna rete", "No network").into(),
        _ => t("Rete via cavo", "Wired network").into(),
    };
    c.write(Font::Bold, 74, 20, &title, C_TEXT());
    let (state, col) = match &n {
        None => (String::from(t("Nessuna scheda riconosciuta", "No supported card")), C_WARN()),
        Some(_) if away => (t("Scegli una rete qui sotto", "Choose a network below").into(), C_DIM()),
        Some(n) if !n.link => (t("Cavo scollegato", "Cable unplugged").into(), C_WARN()),
        Some(n) if n.ip.is_none() => (t("Chiedo un indirizzo…", "Asking for an address…").into(), C_DIM()),
        Some(n) => {
            let speed = if n.speed >= 1000 { format!("{}{} Gbit/s", n.speed / 1000, if n.speed % 1000 >= 100 { format!("{}{}", if en() { "." } else { "," }, n.speed % 1000 / 100) } else { String::new() }) } else { format!("{} Mbit/s", n.speed) };
            (format!("{}, {}, {speed}", t("Collegata", "Connected"), n.ip.map(|i| format!("{}", i.address())).unwrap_or_default()), C_OK())
        }
    };
    c.text(74, 41, &gfx::fit(Font::Ui, &state, w - 92), col);
    line(c, 76);
    let s = crate::conta::speed();
    for (x, k, v) in [(18, t("Ricezione", "Download"), s.now.0), (w / 2 + 8, t("Invio", "Upload"), s.now.1)] {
        c.write(Font::Small, x, 86, k, C_DIM());
        c.write(Font::Title, x, 102, &rate(v), C_TEXT());
    }
    let mut y = 138;
    if h - 486 - air.map_or(0, |_| AIR_ROWS * radio::ROW) >= GRAPH {
        graph(c, 18, y, w - 36, 60, &s);
        c.write(Font::Small, 18, y + 63, t("Ultimo minuto", "Last minute"), C_DIM());
        y += GRAPH;
    }
    line(c, y);
    c.write(Font::Bold, 18, y + 10, t("Chi usa la rete", "Using the network"), C_TEXT());
    if s.who.is_empty() {
        c.text(18, y + 34, t("Nessuno in questo momento", "Nothing right now"), C_DIM());
    }
    for (i, (name, n)) in s.who.iter().take(3).enumerate() {
        let (y, v) = (y + 34 + i as i32 * 24, rate(*n));
        c.text(18, y, &gfx::fit(Font::Ui, name, w - 60 - text_width(&v)), C_TEXT());
        c.text(w - 18 - text_width(&v), y, &v, C_DIM());
    }
    y += 114;
    line(c, y);
    c.text(18, y + 13, t("Mostra la velocità nella barra", "Show the speed in the bar"), C_TEXT());
    // Prima si legge e poi si disegna: anche il disegno chiede le impostazioni.
    let shown = settings::SETTINGS.lock().net_speed;
    pannello::toggle(c, hits, w - 58, y + 11, shown, pannello::Pa::NetSpeed);
    y += 44;
    if let Some(a) = air {
        line(c, y);
        c.icon(Icon::Wifi, 18, y + 16, settings::accent());
        c.write(Font::Bold, 54, y + 10, "Wi-Fi", C_TEXT());
        let b = t("Cerca", "Search");
        button(c, hits, w - 38 - text_width(b), y + 16, b, Action::AirSearch, false);
        let (s, col) = radio::state(a);
        c.text(54, y + 30, gfx::fit(Font::Ui, &s, w - 92 - text_width(b)).as_ref(), col);
        y += 62;
        for i in 0..a.found.len().min(AIR_ROWS as usize) {
            radio::row(c, hits, 20, y + i as i32 * radio::ROW, w - 40, a, i);
        }
        y += AIR_ROWS * radio::ROW;
    }
    let rows = [
        (Icon::Wifi, "Wi-Fi", cards.0, t("Nessuna scheda in questo computer", "No card in this computer")),
        (Icon::Bluetooth, "Bluetooth", cards.1, t("Nessuna scheda trovata", "No adapter found")),
    ];
    for (icon, name, cards, none) in rows.into_iter().skip(air.is_some() as usize) {
        line(c, y);
        c.icon(icon, 18, y + 16, if cards.is_empty() { C_DIM() } else { settings::accent() });
        c.write(Font::Bold, 54, y + 10, name, C_TEXT());
        let blue = (icon == Icon::Bluetooth).then(crate::dente::legame::view).flatten();
        if let Some(v) = blue {
            let used: Vec<&str> = v.devices.iter().filter(|d| d.works).map(|d| d.name.as_str()).collect();
            let s = match (v.on, used.is_empty()) {
                (false, _) => t("Spento", "Off").into(),
                (_, true) => t("Acceso, nessun dispositivo in uso", "On, no device in use").into(),
                _ => used.join(", "),
            };
            c.icon(icon, 18, y + 16, if v.on { settings::accent() } else { C_DIM() });
            let b = t("Apri", "Open");
            c.text(54, y + 30, &gfx::fit(Font::Ui, &s, w - 92 - text_width(b)), C_DIM());
            button(c, hits, w - 38 - text_width(b), y + 16, b, Action::Devices(periferiche::Pe::Blue), false);
            y += 62;
            continue;
        }
        let s = cards.first().map(|n| tf!("{} senza driver", "{} has no driver", n)).unwrap_or_else(|| none.into());
        c.text(54, y + 30, &gfx::fit(Font::Ui, &s, w - 72), C_DIM());
        y += 62;
    }
    line(c, y);
    let a = t("Computer in rete", "Network computers");
    let bw = big_button(c, hits, 18, h - 54, a, Action::NetBrowse, false);
    let _ = bw;
    let b = t("Impostazioni", "Settings");
    big_button(c, hits, w - 18 - big_width(b), h - 54, b, Action::NetSettings, false);
}

pub fn draw_hello(c: &mut Canvas, hits: &mut Vec<Hit>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    let e = c.write(Font::Title, 30, 24, "Universal OS", C_TEXT());
    c.text(30 + e + 8, 34, "by wolmuti", C_DIM());
    c.text(30, 60, t("Che cosa vuoi fare?", "What would you like to do?"), C_DIM());
    let x = w - 30 - big_width("English");
    big_button(c, hits, x, 26, "English", Action::Language(true), en());
    big_button(c, hits, x - 8 - big_width("Italiano"), 26, "Italiano", Action::Language(false), !en());
    let cw = (w - 60 - 16) / 2;
    let cards = [
        (Icon::Disk, t("Installa sul computer", "Install on this computer"), t("Scegli il disco e segui i passaggi. Prima di scrivere vedi un riepilogo.", "Choose the disk and follow the steps. You see a summary before anything is written."), Action::HelloInstall),
        (Icon::Play, t("Prova senza installare", "Try without installing"), t("Vedi che cosa funziona in questo computer. Il disco non viene toccato e allo spegnimento non resta nulla.", "See what works on this computer. The disk is not touched and nothing is kept after shutdown."), Action::HelloTry),
    ];
    for (i, (icon, title, text, a)) in cards.into_iter().enumerate() {
        let (x, y, ch) = (30 + i as i32 * (cw + 16), 96, 172);
        let edge = if i == 0 { 2 } else { 1 };
        c.round_rect(x, y, cw, ch, 12, if i == 0 { acc } else { C_BORDER() });
        c.round_rect(x + edge, y + edge, cw - 2 * edge, ch - 2 * edge, 11, C_TITLE_OFF());
        badge(c, x + 20, y + 18, icon);
        c.write(Font::Bold, x + 20, y + 74, title, C_TEXT());
        sentence(c, hits, x + 20, y + 98, cw - 40, &[(text, None)], C_DIM());
        hits.push(Hit { x, y, w: cw, h: ch, a });
    }
    c.text(30, h - 36, t("Versione beta, solo per studio e test.", "Beta version, for study and testing only."), C_DIM());
    let mut x = w - 30;
    for (s, a) in [(t("Spegni", "Shut down"), Action::PowerOff), (t("Aggiorna un'installazione", "Update an installation"), Action::HelloInstall)] {
        let tw = text_width(s);
        x -= tw;
        c.text(x, h - 36, s, acc);
        hits.push(Hit { x: x - 6, y: h - 44, w: tw + 12, h: 30, a });
        x -= 22;
    }
}

impl Gui {
    pub(super) fn toggle_net(&mut self) {
        let i = self.index_of(Kind::Net);
        if self.windows[i].visible {
            return self.close_net();
        }
        self.dismiss();
        let air = crate::schede::wifi().is_some();
        if air {
            crate::schede::search();
        }
        let sw = self.fb.w as i32;
        let (w, h) = net_size(air, self.fb.h as i32);
        let win = &mut self.windows[i];
        if (win.cw, win.ch) != (w, h) {
            win.content = Canvas::new(w as usize, h as usize, C_PANEL());
            (win.cw, win.ch) = (w, h);
        }
        (win.x, win.y) = ((self.net_at.0 + self.net_at.1 / 2 - w / 2).clamp(8, sw - w - 12), TOPBAR + 8);
        win.visible = true;
        win.stale = true;
        self.raise(i);
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn close_net(&mut self) {
        let i = self.index_of(Kind::Net);
        if self.windows[i].visible {
            self.windows[i].visible = false;
            self.sync_focus();
            DIRTY.store(true, Ordering::Release);
        }
    }
}
