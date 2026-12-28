//! Personalizza: sfondo, scritta, colore e tema.

use super::*;
use crate::gfx::Font;
use crate::lingua::t;
use crate::sfondi;

const TW: usize = 170;
const TH: usize = 92;

/// Le miniature degli sfondi, aperte la prima volta che servono.
pub fn thumbnails() -> Vec<Canvas> {
    sfondi::thumbnails(TW, TH)
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, thumbs: &[Canvas]) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let acc = settings::accent();
    let (wall, accent, lettering, cards) = {
        let s = SETTINGS.lock();
        (s.wallpaper, s.accent, s.lettering, s.cards)
    };
    c.write(Font::Bold, 24, 18, t("Sfondo", "Wallpaper"), acc);
    let (tw, th) = (TW as i32, TH as i32);
    let gap = (w - 48 - 4 * (tw + 6)) / 3;
    for (i, name) in sfondi::NAMES.iter().enumerate() {
        let (x, y) = (24 + i as i32 % 4 * (tw + 6 + gap), 46 + i as i32 / 4 * (th + 40));
        let on = i == wall;
        c.round_rect(x, y, tw + 6, th + 6, 8, if on { acc } else { C_BORDER() });
        c.round_rect(x + 2, y + 2, tw + 2, th + 2, 6, C_PANEL());
        match thumbs.get(i) {
            Some(p) => c.blit_round(p, x + 3, y + 3, 5),
            None => {
                let plus = if i == sfondi::OWN { "+" } else { "" };
                c.write(Font::Title, x + (tw + 6) / 2 - 8, y + 38, plus, C_DIM());
            }
        }
        c.text(x + 2, y + th + 11, t(name.0, name.1), if on { C_TEXT() } else { C_DIM() });
        hits.push(Hit { x, y, w: tw + 6, h: th + 30, a: Action::Wallpaper(i) });
    }
    let y = 46 + 3 * (th + 40) + 8;
    c.fill(24, y, w - 48, 1, C_BORDER());
    c.write(Font::Bold, 24, y + 18, t("Colore", "Colour"), acc);
    for (i, a) in settings::ACCENTS.iter().enumerate() {
        let cx = 46 + i as i32 * 48;
        if i == accent {
            c.circle(cx * 4, (y + 66) * 4, 88, 12, C_TEXT());
        }
        c.circle(cx * 4, (y + 66) * 4, 56, 0, a.2);
        hits.push(Hit { x: cx - 22, y: y + 44, w: 44, h: 44, a: Action::Accent(i) });
    }
    // Tema e scritta stanno accanto alle ultime due miniature e al colore.
    let mut x = 24 + 5 * 48 + 24;
    c.write(Font::Bold, x, y + 18, t("Tema", "Theme"), acc);
    x += big_button(c, hits, x, y + 47, t("Scuro", "Dark"), Action::Theme(false), !settings::light()) + 8;
    x += big_button(c, hits, x, y + 47, t("Chiaro", "Light"), Action::Theme(true), settings::light()) + 24;
    c.write(Font::Bold, x, y + 18, t("Scritta sullo sfondo", "Wallpaper lettering"), acc);
    for (i, b) in sfondi::TEXTS.iter().enumerate() {
        x += big_button(c, hits, x, y + 47, t(b.0, b.1), Action::Lettering(i), i == lettering) + 8;
    }
    // Accanto alle tre miniature dell'ultima riga.
    let x = 24 + 3 * (tw + 6 + gap);
    c.write(Font::Bold, x, 46 + 2 * (th + 40) + 8, t("Ora e riquadri", "Clock and cards"), acc);
    big_button(c, hits, x, 46 + 2 * (th + 40) + 34, if cards { t("Visibili", "Shown") } else { t("Nascosti", "Hidden") }, Action::Cards, cards);
}
