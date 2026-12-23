//! Impostazioni dell'utente, salvate in /sistema/config/impostazioni.txt.

use crate::gfx::rgb;
use crate::ufs;
use alloc::format;
use spin::Mutex;

pub struct Settings {
    pub accent: usize,
    pub wallpaper: usize,
    pub mouse_speed: usize,
    pub real_clock: bool,
    /// 0 italiana, 1 americana
    pub keyboard: usize,
}

pub static SETTINGS: Mutex<Settings> = Mutex::new(Settings { accent: 0, wallpaper: 0, mouse_speed: 1, real_clock: true, keyboard: 0 });

pub const ACCENTS: [(&str, u32); 5] = [
    ("blu", rgb(0x5A, 0xB4, 0xFF)),
    ("verde", rgb(0x4C, 0xD1, 0x8C)),
    ("viola", rgb(0xB0, 0x8C, 0xFF)),
    ("arancio", rgb(0xFF, 0xA9, 0x4D)),
    ("rosa", rgb(0xFF, 0x7A, 0xB6)),
];
pub const WALLPAPERS: [&str; 3] = ["aurora", "notte", "tramonto"];
pub const KEYBOARDS: [&str; 2] = ["italiana", "americana"];
pub const SPEEDS: [(&str, i32); 3] = [("lenta", 1), ("normale", 2), ("veloce", 3)];

pub fn accent() -> u32 {
    ACCENTS[SETTINGS.lock().accent % ACCENTS.len()].1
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
            "sfondo" => s.wallpaper = n % WALLPAPERS.len(),
            "mouse" => s.mouse_speed = n % SPEEDS.len(),
            "tastiera" => s.keyboard = n % KEYBOARDS.len(),
            "orologio" => s.real_clock = n == 1,
            _ => {}
        }
    }
}

pub fn save() -> Result<(), &'static str> {
    let text = {
        let s = SETTINGS.lock();
        format!("colore={}\nsfondo={}\nmouse={}\norologio={}\ntastiera={}\n", s.accent, s.wallpaper, s.mouse_speed, s.real_clock as u8, s.keyboard)
    };
    crate::vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(PATH, ufs::ROOT_CRED, text.as_bytes()))
}
