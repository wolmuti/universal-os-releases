//! Il pannello delle emoji (Win e punto): un clic mette la faccina negli appunti e la incolla nel programma davanti.
//! I disegni vengono dal carattere Noto Color Emoji (licenza OFL 1.1), preparati da tools/mkemoji.js.

use super::*;
use crate::lingua::t;

static PACK: &[u8] = include_bytes!("../emoji.bin");
const SIDE: usize = 28;
const COLS: i32 = 12;
const CELL: i32 = 36;
const W: i32 = COLS * CELL + 24;

/// Le faccine scompattate: testo e punti. Si preparano alla prima apertura.
pub struct Set {
    list: Vec<(String, Vec<u8>)>,
}

impl Set {
    fn load() -> Set {
        let mut list = Vec::new();
        let Ok(raw) = miniz_oxide::inflate::decompress_to_vec_with_limit(PACK, 2 << 20) else { return Set { list } };
        let n = raw.get(..2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).unwrap_or(0);
        let mut at = 2;
        for _ in 0..n {
            let Some(&len) = raw.get(at) else { break };
            let (a, b) = (at + 1, at + 1 + len as usize);
            let Some(px) = raw.get(b..b + SIDE * SIDE * 4) else { break };
            let Ok(s) = core::str::from_utf8(&raw[a..b]) else { break };
            list.push((s.into(), px.to_vec()));
            at = b + SIDE * SIDE * 4;
        }
        Set { list }
    }
}

fn height(n: usize) -> i32 {
    58 + (n as i32 + COLS - 1) / COLS * CELL + 14
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, set: &Option<Set>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    hits.push(Hit { x: 0, y: 0, w, h, a: Action::Nothing });
    c.fill(0, 0, w, h, C_PANEL());
    c.write(Font::Bold, 18, 14, t("Emoji", "Emoji"), C_TEXT());
    c.text(18, 33, t("Un clic la scrive nel programma davanti.", "A click writes it in the program in front."), C_DIM());
    let Some(set) = set else { return };
    let bg = C_PANEL();
    for (i, (_, px)) in set.list.iter().enumerate() {
        let (x, y) = (12 + (i as i32 % COLS) * CELL, 58 + (i as i32 / COLS) * CELL);
        hits.push(Hit { x, y, w: CELL, h: CELL, a: Action::Emoji(i) });
        for (k, p) in px.chunks_exact(4).enumerate() {
            if p[3] != 0 {
                let col = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
                c.put(x + 4 + (k % SIDE) as i32, y + 4 + (k / SIDE) as i32, blend(bg, col, p[3] as u32));
            }
        }
    }
}

impl Gui {
    pub(super) fn toggle_emoji(&mut self) {
        let i = self.index_of(Kind::Emoji);
        if self.windows[i].visible {
            return self.close_emoji();
        }
        if self.login.is_some() || self.dialog.is_some() {
            return;
        }
        if self.emoji.is_none() {
            self.emoji = Some(Set::load());
        }
        // La finestra che aveva la tastiera: la faccina va li'.
        self.emoji_for = self.top();
        let (sw, sh) = (self.fb.w as i32, self.fb.h as i32);
        let h = height(self.emoji.as_ref().map(|s| s.list.len()).unwrap_or(0)).min(sh - TOPBAR - 24);
        let win = &mut self.windows[i];
        if (win.cw, win.ch) != (W, h) {
            win.content = Canvas::new(W as usize, h as usize, C_PANEL());
            (win.cw, win.ch) = (W, h);
        }
        (win.x, win.y) = ((sw - W) / 2, ((sh - h) / 2).max(TOPBAR + 8));
        win.visible = true;
        win.stale = true;
        self.raise(i);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn close_emoji(&mut self) {
        let i = self.index_of(Kind::Emoji);
        if self.windows[i].visible {
            self.windows[i].visible = false;
            self.sync_focus();
            DIRTY.store(true, Ordering::Release);
        }
    }

    /// Scelta una faccina: negli appunti, poi Ctrl+V nella finestra di prima.
    pub(super) fn emoji_use(&mut self, n: usize) {
        let Some(s) = self.emoji.as_ref().and_then(|e| e.list.get(n)).map(|e| e.0.clone()) else { return };
        self.close_emoji();
        crate::ospite::copy(&s);
        if let Some(i) = self.emoji_for.take().filter(|&i| self.windows[i].visible) {
            self.raise(i);
            self.sync_focus();
        }
        self.paste_at = interrupts::uptime_ms() + 350;
        self.toast = (tf!("{} copiata: Ctrl+V la incolla di nuovo.", "{} copied: Ctrl+V pastes it again.", s), interrupts::uptime_ms() + 2500);
    }
}
