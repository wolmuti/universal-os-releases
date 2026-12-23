//! Impostazioni dell'utente, salvate in /sistema/config/impostazioni.txt.

use crate::gfx::rgb;
use crate::lingua;
use crate::{sfondi, ufs};
use alloc::format;
use alloc::string::String;
use core::sync::atomic::Ordering;
use spin::Mutex;

pub struct Settings {
    pub accent: usize,
    pub wallpaper: usize,
    /// Immagine scelta dall'utente (sfondo `sfondi::OWN`).
    pub picture: String,
    pub mouse_speed: usize,
    pub real_clock: bool,
    /// 0 italiana, 1 americana
    pub keyboard: usize,
    /// Barra dei programmi: 0 in basso, 1 a sinistra, 2 in alto.
    pub bar: usize,
    /// Se un programma Windows chiede funzioni che ci mancano, lo si prova con Wine.
    pub wine: bool,
    /// Controllo quotidiano degli aggiornamenti.
    pub daily: bool,
}

pub static SETTINGS: Mutex<Settings> = Mutex::new(Settings {
    accent: 0, wallpaper: 0, picture: String::new(), mouse_speed: 1, real_clock: true, keyboard: 0, bar: 0, wine: true, daily: true,
});

/// Nome italiano, nome inglese, colore.
pub const ACCENTS: [(&str, &str, u32); 5] = [
    ("Blu", "Blue", rgb(0x5A, 0xB4, 0xFF)),
    ("Verde", "Green", rgb(0x4C, 0xD1, 0x8C)),
    ("Viola", "Purple", rgb(0xB0, 0x8C, 0xFF)),
    ("Arancio", "Orange", rgb(0xFF, 0xA9, 0x4D)),
    ("Rosa", "Pink", rgb(0xFF, 0x7A, 0xB6)),
];
pub const KEYBOARDS: [(&str, &str); 2] = [("italiana", "Italian"), ("americana", "American")];
pub const SPEEDS: [(&str, &str, i32); 3] = [("lenta", "slow", 1), ("normale", "normal", 2), ("veloce", "fast", 3)];
pub const BARS: [(&str, &str); 3] = [("In basso", "Bottom"), ("A sinistra", "Left"), ("In alto", "Top")];

/// Altezza della barra superiore, altezza e larghezza della barra dei programmi.
pub const TOPBAR: i32 = 28;
pub const DOCK_H: i32 = 62;
pub const DOCK_W: i32 = 132;

pub fn accent() -> u32 {
    ACCENTS[SETTINGS.lock().accent % ACCENTS.len()].2
}

/// Spazio che le barre tolgono alle finestre: a sinistra, in alto, in basso.
pub fn bars() -> (i32, i32, i32) {
    match SETTINGS.lock().bar {
        1 => (DOCK_W, TOPBAR, 0),
        2 => (0, TOPBAR + DOCK_H, 0),
        _ => (0, TOPBAR, DOCK_H),
    }
}
pub fn bars_packed() -> i32 {
    let (l, t, b) = bars();
    l | t << 10 | b << 20
}

const PATH: &str = "/config/impostazioni.txt";

pub fn load() {
    let raw = crate::vfs::with(|v| v.system.as_ref().and_then(|fs| fs.read(PATH, ufs::ROOT_CRED).ok()));
    let Some(raw) = raw else { return };
    let Ok(text) = core::str::from_utf8(&raw) else { return };
    let mut s = SETTINGS.lock();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let n: usize = v.trim().parse().unwrap_or(0);
        match k.trim() {
            "colore" => s.accent = n % ACCENTS.len(),
            "sfondo" => s.wallpaper = n % sfondi::NAMES.len(),
            "immagine" => s.picture = v.trim().into(),
            "mouse" => s.mouse_speed = n % SPEEDS.len(),
            "tastiera" => s.keyboard = n % KEYBOARDS.len(),
            "orologio" => s.real_clock = n == 1,
            "barra" => s.bar = n % BARS.len(),
            "lingua" => lingua::ENGLISH.store(n == 1, Ordering::Relaxed),
            "wine" => s.wine = n == 1,
            "controllo" => s.daily = n == 1,
            _ => {}
        }
    }
}

/// Il contenuto del file: serve anche a chi installa, per portare le scelte sul disco.
pub fn text() -> String {
    let s = SETTINGS.lock();
    format!(
        "colore={}\nsfondo={}\nimmagine={}\nmouse={}\norologio={}\ntastiera={}\nbarra={}\nlingua={}\nwine={}\ncontrollo={}\n",
        s.accent, s.wallpaper, s.picture, s.mouse_speed, s.real_clock as u8, s.keyboard, s.bar, lingua::en() as u8, s.wine as u8, s.daily as u8
    )
}

pub fn save() -> Result<(), &'static str> {
    let text = text();
    crate::vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(PATH, ufs::ROOT_CRED, text.as_bytes()))
}
