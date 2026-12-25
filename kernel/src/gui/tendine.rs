//! Il menu a tendina della rete e la finestra di benvenuto di chi avvia dalla ISO.

use super::*;
use crate::gfx::Icon;
use crate::lingua::{en, t};

/// Misure del menu della rete: piu' alto se c'e' il Wi-Fi.
fn net_size(air: bool) -> (i32, i32) {
    (372, if air { 356 + AIR_ROWS * radio::ROW } else { 356 })
}
const AIR_ROWS: i32 = 5;
pub const HELLO: (i32, i32) = (760, 330);

fn line(c: &mut Canvas, y: i32) {
    c.fill(18, y, c.w as i32 - 36, 1, C_BORDER());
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
            (tf!("Collegata, {}", "Connected, {}", speed), C_OK())
        }
    };
    c.text(74, 41, &gfx::fit(Font::Ui, &state, w - 92), col);
    let n = n.filter(|n| n.link);
    let show = |v: Option<String>| v.unwrap_or_else(|| "-".into());
    let rows = [
        (t("Indirizzo", "Address"), show(n.as_ref().and_then(|n| n.ip).map(|i| format!("{}", i.address())))),
        ("Gateway", show(n.as_ref().and_then(|n| n.gateway).map(|g| format!("{g}")))),
        ("DNS", show(n.as_ref().and_then(|n| n.dns.first()).map(|d| format!("{d}")))),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = 78 + i as i32 * 24;
        c.text(18, y, k, C_DIM());
        c.text(120, y, &gfx::fit(Font::Ui, v, w - 138), C_TEXT());
    }
    let mut y = 160;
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
        (Icon::Play, t("Prova senza installare", "Try without installing"), t("Si apre la scrivania vuota. Il disco non viene toccato e allo spegnimento non resta nulla.", "The empty desktop opens. The disk is not touched and nothing is kept after shutdown."), Action::HelloTry),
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
        let (w, h) = net_size(air);
        let sw = self.fb.w as i32;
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
