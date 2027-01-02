//! Note veloci: foglietti di poche righe, tenuti per ogni utente.

use super::dialogo::{textbox, type_in, wrap};
use super::*;
use crate::gfx::Font;
use crate::lingua::t;

pub struct State {
    notes: Vec<String>,
    text: String,
    /// Il foglietto che si sta correggendo.
    edit: Option<usize>,
    message: (String, u32),
    scroll: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fo {
    Text,
    Save,
    Edit(usize),
    Remove(usize),
    Copy(usize),
    Cancel,
}

pub const SIZE: (i32, i32) = (620, 460);
const TINTS: [u32; 5] = [0xFFC857, 0x7CB8FF, 0x4CD18C, 0xFF7AB6, 0xB08CFF];
const MAX: usize = 300;

fn file() -> String {
    format!("/config/foglietti{}.txt", crate::utenti::suffix())
}

impl State {
    pub fn new() -> State {
        State { notes: Vec::new(), text: String::new(), edit: None, message: (String::new(), C_DIM()), scroll: 0 }
    }

    /// I primi foglietti, per il riquadro della scrivania.
    pub(super) fn first(&self) -> &[String] {
        &self.notes[..self.notes.len().min(3)]
    }

    pub fn load() -> State {
        let raw = vfs::with(|v| v.system.as_ref().and_then(|fs| fs.read(&file(), crate::ufs::ROOT_CRED).ok())).unwrap_or_default();
        let notes = String::from_utf8_lossy(&raw).lines().map(|l| String::from(l.trim())).filter(|l| !l.is_empty()).take(200).collect();
        State { notes, ..State::new() }
    }

    fn save(&mut self) {
        let s: String = self.notes.iter().map(|n| format!("{}\n", n)).collect();
        let r = vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&file(), crate::ufs::ROOT_CRED, s.as_bytes()));
        self.message = match r {
            Ok(()) => (String::new(), C_DIM()),
            Err(e) => (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR()),
        };
    }
}

const COLS: i32 = 3;
const CARD_H: i32 = 118;

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let label = if st.edit.is_some() { t("Correggi il foglietto", "Edit the note") } else { t("Nuovo foglietto", "New note") };
    c.write(Font::Small, 24, 14, label, C_DIM());
    textbox(c, hits, 24, 32, w - 48 - 210, &st.text, false, true, Action::Memo(Fo::Text));
    let x = w - 24 - 200;
    let bw = button(c, hits, x, 32, if st.edit.is_some() { t("Salva", "Save") } else { t("Aggiungi", "Add") }, Action::Memo(Fo::Save), true);
    if st.edit.is_some() {
        button(c, hits, x + bw + 8, 32, t("Annulla", "Cancel"), Action::Memo(Fo::Cancel), false);
    }
    c.write(Font::Small, 24, h - 24, &gfx::fit(Font::Small, &st.message.0, w - 48), st.message.1);
    if st.notes.is_empty() {
        c.text(24, 92, t("Nessun foglietto. Scrivi qualcosa qui sopra e premi Invio.", "No notes yet. Type something above and press Enter."), C_DIM());
        return;
    }
    let cw = (w - 48 + 10) / COLS;
    let rows = ((h - 84 - 30) / (CARD_H + 10)).max(1);
    let first = st.scroll * COLS as usize;
    for (k, (i, n)) in st.notes.iter().enumerate().skip(first).take((rows * COLS) as usize).enumerate() {
        let (x, y) = (24 + (k as i32 % COLS) * cw, 84 + (k as i32 / COLS) * (CARD_H + 10));
        let tint = TINTS[i % TINTS.len()];
        c.round_rect(x, y, cw - 10, CARD_H, 10, if st.edit == Some(i) { C_CHOSEN() } else { C_SIDE() });
        c.round_rect(x, y, 5, CARD_H, 2, tint);
        for (r, line) in wrap(n, cw - 10 - 30).iter().take(4).enumerate() {
            c.text(x + 16, y + 10 + r as i32 * 20, line, C_TEXT());
        }
        hits.push(Hit { x, y, w: cw - 10, h: CARD_H - 26, a: Action::Memo(Fo::Edit(i)) });
        let cy = y + CARD_H - 24;
        let s = t("Copia", "Copy");
        c.write(Font::Small, x + 16, cy, s, settings::accent());
        hits.push(Hit { x: x + 8, y: cy - 4, w: gfx::width(Font::Small, s) + 16, h: 24, a: Action::Memo(Fo::Copy(i)) });
        c.text(x + cw - 10 - 22, cy - 4, "×", C_DIM());
        hits.push(Hit { x: x + cw - 10 - 32, y: cy - 6, w: 32, h: 28, a: Action::Memo(Fo::Remove(i)) });
    }
    if st.notes.len() > (rows * COLS) as usize {
        let s = tf!("{} foglietti: gira la rotella per vederli tutti", "{} notes: turn the wheel to see them all", st.notes.len());
        c.write(Font::Small, w - 24 - gfx::width(Font::Small, &s), h - 24, &s, C_DIM());
    }
}

impl Gui {
    pub(super) fn memo_act(&mut self, a: Fo) {
        let st = &mut self.memo;
        st.message.0.clear();
        match a {
            Fo::Text => {}
            Fo::Save => {
                let s: String = st.text.trim().chars().filter(|c| !c.is_control()).collect();
                if s.is_empty() {
                    st.message = (t("Scrivi prima il testo.", "Type the text first.").into(), C_WARN());
                } else {
                    match st.edit.take().filter(|&i| i < st.notes.len()) {
                        Some(i) => st.notes[i] = s,
                        None => st.notes.insert(0, s),
                    }
                    st.text.clear();
                    st.save();
                }
            }
            Fo::Edit(i) if i < st.notes.len() => (st.edit, st.text) = (Some(i), st.notes[i].clone()),
            Fo::Remove(i) if i < st.notes.len() => {
                st.notes.remove(i);
                st.edit = None;
                st.save();
            }
            Fo::Copy(i) if i < st.notes.len() => {
                let s = st.notes[i].clone();
                st.message = (t("Copiato.", "Copied.").into(), C_OK());
                crate::ospite::copy(&s);
            }
            Fo::Cancel => {
                st.edit = None;
                st.text.clear();
            }
            _ => {}
        }
        self.stale(Kind::Memo);
    }

    pub(super) fn memo_key(&mut self, key: &DecodedKey) {
        match key {
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => return self.memo_act(Fo::Save),
            DecodedKey::Unicode('\u{1b}') => return self.memo_act(Fo::Cancel),
            DecodedKey::Unicode(c) => type_in(&mut self.memo.text, *c, MAX),
            _ => {}
        }
        self.stale(Kind::Memo);
    }

    pub(super) fn memo_scroll(&mut self, by: i32) {
        let rows = (self.memo.notes.len() as i32 + COLS - 1) / COLS;
        self.memo.scroll = (self.memo.scroll as i32 + by).clamp(0, (rows - 1).max(0)) as usize;
        self.stale(Kind::Memo);
    }
}
