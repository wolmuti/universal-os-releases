//! Disposizioni della tastiera: italiana (predefinita) e americana, scelte nella Plancia.

use pc_keyboard::{DecodedKey, HandleControl, KeyCode, KeyboardLayout, Modifiers, layouts::Us104Key};

pub struct Layout;

impl KeyboardLayout for Layout {
    fn map_keycode(&self, k: KeyCode, m: &Modifiers, h: HandleControl) -> DecodedKey {
        if crate::settings::SETTINGS.lock().keyboard != 0 {
            return Us104Key.map_keycode(k, m, h);
        }
        // (normale, maiuscolo, AltGr, AltGr + maiuscolo)
        let t = match k {
            KeyCode::Oem8 => ('\\', '|', '\\', '|'),
            KeyCode::Key2 => ('2', '"', '2', '"'),
            KeyCode::Key3 => ('3', '£', '3', '£'),
            KeyCode::Key5 => ('5', '%', '€', '€'),
            KeyCode::Key6 => ('6', '&', '6', '&'),
            KeyCode::Key7 => ('7', '/', '{', '/'),
            KeyCode::Key8 => ('8', '(', '[', '('),
            KeyCode::Key9 => ('9', ')', ']', ')'),
            KeyCode::Key0 => ('0', '=', '}', '='),
            KeyCode::OemMinus => ('\'', '?', '`', '?'),
            KeyCode::OemPlus => ('ì', '^', '~', '^'),
            KeyCode::Oem4 => ('è', 'é', '[', '{'),
            KeyCode::Oem6 => ('+', '*', ']', '}'),
            KeyCode::Oem1 => ('ò', 'ç', '@', 'ç'),
            KeyCode::Oem3 => ('à', '°', '#', '°'),
            KeyCode::Oem7 => ('ù', '§', 'ù', '§'),
            KeyCode::Oem5 => ('<', '>', '<', '>'),
            KeyCode::OemComma => (',', ';', ',', ';'),
            KeyCode::OemPeriod => ('.', ':', '.', ':'),
            KeyCode::Oem2 => ('-', '_', '-', '_'),
            KeyCode::E if m.is_altgr() => ('€', '€', '€', '€'),
            _ => return Us104Key.map_keycode(k, m, h),
        };
        DecodedKey::Unicode(match (m.is_altgr(), m.is_shifted()) {
            (false, false) => t.0,
            (false, true) => t.1,
            (true, false) => t.2,
            (true, true) => t.3,
        })
    }
}

/// Codici della tastiera (insieme 1) convertiti in quelli usati dalle applicazioni X11.
pub struct Raw {
    ext: bool,
    skip: u8,
    down: [u64; 4],
}

impl Raw {
    pub const fn new() -> Self {
        Raw { ext: false, skip: 0, down: [0; 4] }
    }
    /// (codice, premuto, ripetizione)
    pub fn add(&mut self, b: u8) -> Option<(u8, bool, bool)> {
        if self.skip > 0 {
            self.skip -= 1;
            return None;
        }
        match b {
            0xE0 => {
                self.ext = true;
                return None;
            }
            0xE1 => {
                self.skip = 2; // Pausa
                return None;
            }
            0xFA | 0xFE if !self.ext => return None,
            _ => {}
        }
        let ext = core::mem::take(&mut self.ext);
        let c = b & 0x7F;
        let code = if ext {
            match c {
                0x1C => 96, 0x1D => 97, 0x35 => 98, 0x37 => 99, 0x38 => 100, 0x47 => 102, 0x48 => 103, 0x49 => 104, 0x4B => 105,
                0x4D => 106, 0x4F => 107, 0x50 => 108, 0x51 => 109, 0x52 => 110, 0x53 => 111, 0x5B => 125, 0x5C => 126, 0x5D => 127,
                0x20 => 113, 0x2E => 114, 0x30 => 115, 0x22 => 164, 0x24 => 166, 0x10 => 165, 0x19 => 163,
                _ => return None,
            }
        } else if (1..=0x58).contains(&c) {
            c
        } else {
            return None;
        } + 8;
        let press = b & 0x80 == 0;
        let (w, m) = (code as usize / 64, 1u64 << (code % 64));
        let was = self.down[w] & m != 0;
        if press { self.down[w] |= m } else { self.down[w] &= !m }
        Some((code, press, press && was))
    }
    pub fn held(&self, code: u8) -> bool {
        self.down[code as usize / 64] >> (code % 64) & 1 != 0
    }
}
