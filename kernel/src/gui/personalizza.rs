//! Personalizza: sfondo, scritta, colore e tema.

use super::*;
use crate::gfx::Font;
use crate::lingua::t;
use crate::sfondi;

const TW: usize = 112;
const TH: usize = 62;

/// Le miniature degli sfondi, aperte la prima volta che servono.
pub fn thumbnails() -> Vec<Canvas> {
    sfondi::thumbnails(TW, TH)
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, thumbs: &[Canvas]) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let acc = settings::accent();
    let (wall, accent, lettering, cards, shown, motion) = {
        let s = SETTINGS.lock();
        (s.wallpaper, s.accent, s.lettering, s.cards, s.shown, s.motion)
    };
    c.write(Font::Bold, 24, 18, t("Sfondo", "Wallpaper"), acc);
    let (tw, th) = (TW as i32, TH as i32);
    let gap = (w - 48 - 6 * (tw + 6)) / 5;
    for (i, name) in sfondi::NAMES.iter().enumerate() {
        let (x, y) = (24 + i as i32 % 6 * (tw + 6 + gap), 46 + i as i32 / 6 * (th + 38));
        let on = i == wall;
        c.round_rect(x, y, tw + 6, th + 6, 8, if on { acc } else { C_BORDER() });
        c.round_rect(x + 2, y + 2, tw + 2, th + 2, 6, C_PANEL());
        match thumbs.get(i) {
            Some(p) => c.blit_round(p, x + 3, y + 3, 5),
            None => {
                let plus = if i == sfondi::OWN { "+" } else { "" };
                c.write(Font::Title, x + (tw + 6) / 2 - 8, y + 22, plus, C_DIM());
            }
        }
        c.text(x + 2, y + th + 10, &gfx::fit(Font::Ui, t(name.0, name.1), tw + 4), if on { C_TEXT() } else { C_DIM() });
        hits.push(Hit { x, y, w: tw + 6, h: th + 30, a: Action::Wallpaper(i) });
    }
    // Stili pronti: sfondo, colore e tema con un clic.
    let mut y = 46 + 2 * (th + 38) + 4;
    c.fill(24, y, w - 48, 1, C_BORDER());
    c.write(Font::Bold, 24, y + 14, t("Stili pronti", "Ready-made styles"), acc);
    let mut x = 24;
    for (i, l) in settings::LOOKS.iter().enumerate() {
        let on = wall == l.2 && accent == l.3 && settings::light() == l.4;
        x += big_button(c, hits, x, y + 40, t(l.0, l.1), Action::Look(i), on) + 8;
    }
    // La scrivania: ora e riquadri, quali riquadri, finestre che compaiono sfumando.
    y += 92;
    c.fill(24, y, w - 48, 1, C_BORDER());
    c.write(Font::Bold, 24, y + 14, t("Scrivania", "Desktop"), acc);
    let mut x = 24;
    x += big_button(c, hits, x, y + 40, if cards { t("Ora e riquadri: sì", "Clock and cards: on") } else { t("Ora e riquadri: no", "Clock and cards: off") }, Action::Cards, cards) + 16;
    for (b, name) in [t("Oggi", "Today"), t("Computer", "Computer"), t("Note", "Notes"), t("Meteo", "Weather")].into_iter().enumerate() {
        x += big_button(c, hits, x, y + 40, name, Action::Card(b as u8), cards && shown >> b & 1 != 0) + 6;
    }
    big_button(c, hits, w - 24 - big_width(t("Animazioni", "Animations")), y + 40, t("Animazioni", "Animations"), Action::Motion, motion);
    y += 92;
    c.fill(24, y, w - 48, 1, C_BORDER());
    c.write(Font::Bold, 24, y + 14, t("Colore", "Colour"), acc);
    for (i, a) in settings::ACCENTS.iter().enumerate() {
        let cx = 46 + i as i32 * 48;
        if i == accent {
            c.circle(cx * 4, (y + 60) * 4, 88, 12, C_TEXT());
        }
        c.circle(cx * 4, (y + 60) * 4, 56, 0, a.2);
        hits.push(Hit { x: cx - 22, y: y + 38, w: 44, h: 44, a: Action::Accent(i) });
    }
    let mut x = 24 + 5 * 48 + 24;
    c.write(Font::Bold, x, y + 14, t("Tema", "Theme"), acc);
    x += big_button(c, hits, x, y + 41, t("Scuro", "Dark"), Action::Theme(false), !settings::light()) + 8;
    x += big_button(c, hits, x, y + 41, t("Chiaro", "Light"), Action::Theme(true), settings::light()) + 24;
    c.write(Font::Bold, x, y + 14, t("Scritta sullo sfondo", "Wallpaper lettering"), acc);
    for (i, b) in sfondi::TEXTS.iter().enumerate() {
        x += big_button(c, hits, x, y + 41, t(b.0, b.1), Action::Lettering(i), i == lettering) + 8;
    }
}
