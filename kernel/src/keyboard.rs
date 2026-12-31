//! Disposizioni della tastiera, una per lingua: si scelgono nel Pannello di controllo o con Win+Spazio.

use pc_keyboard::{DecodedKey, HandleControl, KeyCode, KeyboardLayout, Modifiers, layouts::Us104Key};

pub struct Layout;

impl KeyboardLayout for Layout {
    fn map_keycode(&self, k: KeyCode, m: &Modifiers, h: HandleControl) -> DecodedKey {
        let n = crate::settings::SETTINGS.lock().keyboard;
        if n == 1 {
            return Us104Key.map_keycode(k, m, h);
        }
        if n > 1 {
            return other(n, k, m, h);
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

/// Francese, portoghese e spagnola: tutto cio' che non e' in tabella sta dov'e' sull'americana.
fn other(n: usize, k: KeyCode, m: &Modifiers, h: HandleControl) -> DecodedKey {
    let french = n == 2;
    let k = match k {
        KeyCode::Q if french => KeyCode::A,
        KeyCode::A if french => KeyCode::Q,
        KeyCode::W if french => KeyCode::Z,
        KeyCode::Z if french => KeyCode::W,
        // La M sta accanto alla L: con Ctrl vale come sulle altre.
        KeyCode::Oem1 if french && m.is_ctrl() && !m.is_altgr() => KeyCode::M,
        k => k,
    };
    let table = match n {
        2 => &crate::tastiere::FR,
        3 => &crate::tastiere::PT,
        _ => &crate::tastiere::ES,
    };
    let ctrl_m = french && k == KeyCode::M && m.is_ctrl() && !m.is_altgr();
    let Some(t) = table.iter().find(|t| t.0 == k).filter(|_| !ctrl_m && (k != KeyCode::E || m.is_altgr())) else {
        return Us104Key.map_keycode(k, m, h);
    };
    let c = |v: u16| char::from_u32(v as u32).unwrap_or('\0');
    let letter = c(t.1).is_lowercase() && c(t.1).to_uppercase().eq([c(t.2)]);
    let v = if m.is_altgr() && t.3 != 0 { t.3 } else if if letter { m.is_caps() } else { m.is_shifted() } { t.2 } else { t.1 };
    DecodedKey::Unicode(c(v))
}

/// I segni che aspettano la lettera: da soli, e che cosa diventano.
const DEAD: [(char, char, &str, &str); 5] = [
    ('\u{300}', '`', "aeiou", "àèìòù"),
    ('\u{301}', '´', "aeiouyc", "áéíóúýç"),
    ('\u{302}', '^', "aeiou", "âêîôû"),
    ('\u{303}', '~', "aon", "ãõñ"),
    ('\u{308}', '¨', "aeiouy", "äëïöüÿ"),
];
static WAITING: spin::Mutex<Option<char>> = spin::Mutex::new(None);

/// Un tasto battuto, con gli accenti messi insieme alla lettera: nessuno, uno o due segni.
pub fn compose(key: DecodedKey) -> [Option<DecodedKey>; 2] {
    let mut w = WAITING.lock();
    let one = |k| [Some(k), None];
    let c = match key {
        DecodedKey::Unicode(c) => c,
        // Maiusc, Ctrl e simili non tolgono l'accento in attesa.
        DecodedKey::RawKey(k) => {
            if !matches!(k, KeyCode::LShift | KeyCode::RShift | KeyCode::LControl | KeyCode::RControl | KeyCode::LAlt | KeyCode::RAltGr | KeyCode::RAlt2 | KeyCode::CapsLock) {
                *w = None;
            }
            return one(key);
        }
    };
    let dead = DEAD.iter().find(|d| d.0 == c);
    let Some(d) = w.take().and_then(|p| DEAD.iter().find(|d| d.0 == p)) else {
        return match dead {
            Some(_) => {
                *w = Some(c);
                [None, None]
            }
            None => one(key),
        };
    };
    let alone = DecodedKey::Unicode(d.1);
    if c == ' ' || c == d.0 {
        return one(alone);
    }
    if let Some(e) = dead {
        return [Some(alone), Some(DecodedKey::Unicode(e.1))];
    }
    // Cancella ed Esc tolgono solo l'accento.
    if c == '\u{8}' || c == '\u{1b}' {
        return [None, None];
    }
    if c.is_control() {
        return one(key);
    }
    let low = c.to_lowercase().next().unwrap_or(c);
    match d.2.chars().position(|x| x == low).and_then(|i| d.3.chars().nth(i)) {
        Some(r) => one(DecodedKey::Unicode(if c == low { r } else { r.to_uppercase().next().unwrap_or(r) })),
        None => [Some(alone), Some(key)],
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
