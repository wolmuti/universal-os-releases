//! Impostazioni dell'utente, salvate in /sistema/config/impostazioni.txt.

use crate::gfx::rgb;
use crate::lingua;
use crate::{sfondi, time, ufs};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

pub struct Settings {
    pub accent: usize,
    pub wallpaper: usize,
    /// Ora e riquadri sulla scrivania.
    pub cards: bool,
    /// Quali riquadri: bit 0 Oggi, 1 Computer, 2 Note, 3 Meteo.
    pub shown: u8,
    /// Le finestre compaiono sfumando.
    pub motion: bool,
    /// Scritta sullo sfondo: posizione in `sfondi::TEXTS`.
    pub lettering: usize,
    /// Immagine scelta dall'utente (sfondo `sfondi::OWN`).
    pub picture: String,
    pub mouse_speed: usize,
    pub real_clock: bool,
    /// Posizione in KEYBOARDS, nello stesso ordine delle lingue.
    pub keyboard: usize,
    /// Luce notturna: 0 spenta, 1 sempre, 2 dalle `night.0` alle `night.1`; quanto e' calda (0..2).
    pub night_mode: usize,
    pub warmth: usize,
    pub night: (u8, u8),
    /// Se un programma Windows chiede funzioni che ci mancano, lo si prova con Wine.
    pub wine: bool,
    /// Controllo quotidiano degli aggiornamenti.
    pub daily: bool,
    /// La velocita' della rete nella barra in alto.
    pub net_speed: bool,
    /// Luminosita' scelta (0 se mai toccata), e se chiudere il coperchio sospende.
    pub light: u32,
    pub lid: bool,
    /// Difesa dai ransomware con copie automatiche dei documenti.
    pub protect: bool,
    /// Avviso prima di aprire programmi senza firma valida.
    pub warn: bool,
    /// Posizione in `time::ZONES`.
    pub zone: usize,
    /// Server dell'ora, vuoto se non si vuole usare.
    pub clock_server: String,
    /// Volume da 0 a 100.
    pub volume: u32,
    /// Risoluzione chiesta all'avvio: posizione in RESOLUTIONS.
    pub resolution: usize,
    /// Ingrandimento di tutto lo schermo: posizione in ZOOMS.
    pub zoom: usize,
    /// Indirizzo di rete fisso "indirizzo/maschera gateway dns", vuoto per l'automatico.
    pub address: String,
    /// Programmi della raccolta tolti dal menu e programmi da aprire all'ingresso.
    pub hidden: Vec<String>,
    /// Scorciatoie scelte dall'utente: il programma (chiave di Orbita) che Ctrl+Alt+1..9 apre, vuoto se libera.
    pub shortcuts: Vec<String>,
    pub autostart: Vec<String>,
    /// Reti Wi-Fi a cui collegarsi da soli: nome in esadecimale ':' chiave gia' calcolata.
    pub networks: Vec<String>,
}

const fn fresh(keyboard: usize) -> Settings {
    Settings {
        accent: 0, wallpaper: 0, cards: true, shown: 15, motion: true, lettering: 0, picture: String::new(), mouse_speed: 1, real_clock: true, keyboard, night_mode: 0, warmth: 1, night: (20, 7), wine: true, daily: true, net_speed: true, light: 0, lid: true,
        protect: true, warn: true, zone: 0, clock_server: String::new(), volume: 100, resolution: 0, zoom: 0, address: String::new(),
        hidden: Vec::new(), shortcuts: Vec::new(), autostart: Vec::new(), networks: Vec::new(),
    }
}
pub static SETTINGS: Mutex<Settings> = Mutex::new(fresh(0));

pub const CLOCK_SERVER: &str = "pool.ntp.org";
/// La prima voce lascia scegliere al computer.
/// Ingrandimenti, in quarti: 100, 125, 150 e 200%.
pub const ZOOMS: [usize; 4] = [4, 5, 6, 8];
pub const RESOLUTIONS: [&str; 7] = ["", "1024x768", "1280x720", "1280x800", "1366x768", "1600x900", "1920x1080"];

/// Nome italiano, nome inglese, colore.
// lingue
pub const ACCENTS: [(&str, &str, u32); 5] = [
    ("Blu", "Blue", rgb(0x5B, 0xB8, 0xFF)),
    ("Verde", "Green", rgb(0x4C, 0xD1, 0x8C)),
    ("Viola", "Purple", rgb(0xB0, 0x8C, 0xFF)),
    ("Arancio", "Orange", rgb(0xFF, 0xA9, 0x4D)),
    ("Rosa", "Pink", rgb(0xFF, 0x7A, 0xB6)),
];
/// Stili pronti: nome, sfondo, colore, chiaro.
// lingue
pub const LOOKS: [(&str, &str, usize, usize, bool); 5] = [("Alba", "Dawn", 0, 0, false), ("Aurora", "Aurora", 3, 1, false), ("Tramonto", "Sunset", 5, 3, false), ("Laguna", "Lagoon", 8, 0, true), ("Neve", "Snow", 9, 2, true)];
// lingue
pub const KEYBOARDS: [(&str, &str); 5] = [("italiana", "Italian"), ("americana", "American"), ("francese", "French"), ("portoghese", "Portuguese"), ("spagnola", "Spanish")];
/// Come le chiama X11.
pub const LAYOUTS: [&str; 5] = ["it", "us", "fr", "pt", "es"];
// lingue
pub const NIGHT: [(&str, &str); 3] = [("spenta", "off"), ("sempre accesa", "always on"), ("accesa la sera", "on in the evening")];
// lingue
pub const WARMTH: [(&str, &str); 3] = [("poco caldi", "slightly warm"), ("caldi", "warm"), ("molto caldi", "very warm")];
// lingue
pub const SPEEDS: [(&str, &str, i32); 3] = [("lenta", "slow", 1), ("normale", "normal", 2), ("veloce", "fast", 3)];

/// Tema chiaro. Sta fuori da `SETTINGS` perche' i colori si chiedono anche mentre e' bloccato.
pub static LIGHT: AtomicBool = AtomicBool::new(false);
pub fn light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}
/// Alto contrasto: fondo nero, scritte bianche, evidenza gialla, niente trasparenze.
pub static CONTRAST: AtomicBool = AtomicBool::new(false);
pub fn contrast() -> bool {
    CONTRAST.load(Ordering::Relaxed)
}

/// Lettore dello schermo acceso.
pub static READER: AtomicBool = AtomicBool::new(false);
pub fn reader() -> bool {
    READER.load(Ordering::Relaxed)
}

/// Altezza della fascia in alto, con le isole, e di quella in basso, con la barra dei programmi.
pub const TOPBAR: i32 = 46;
pub const DOCK_H: i32 = 78;

/// Il blu dei programmi Wolmuti: e' quello che c'e' se l'utente non ne sceglie un altro.
pub fn blue() -> bool {
    SETTINGS.lock().accent % ACCENTS.len() == 0
}
/// Il fondo di pulsanti e interruttori accesi. Sul blu la scritta e' sempre bianca.
pub fn fill() -> u32 {
    if contrast() {
        return 0xFFFF00;
    }
    if blue() { 0x1C74BD } else { accent() }
}
/// Il colore di scritte e segni in evidenza: si legge sul fondo del tema.
pub fn accent() -> u32 {
    if contrast() {
        return 0xFFFF00;
    }
    if blue() {
        return if light() { 0x155C96 } else { 0x8CCBFF };
    }
    let c = ACCENTS[SETTINGS.lock().accent % ACCENTS.len()].2;
    // Sul chiaro serve lo stesso colore piu' scuro, altrimenti le scritte non si leggono.
    if light() { crate::gfx::blend(c, 0x004A9C, 120) } else { c }
}

/// Spazio che le barre tolgono alle finestre: a sinistra, in alto, in basso.
pub fn bars() -> (i32, i32, i32) {
    (0, TOPBAR, DOCK_H)
}
pub fn bars_packed() -> i32 {
    let (l, t, b) = bars();
    l | t << 10 | b << 20
}

/// Dove le leggono gli script.
pub fn file() -> String {
    path()
}

fn path() -> String {
    format!("/config/impostazioni{}.txt", crate::utenti::suffix())
}

pub fn load() {
    let raw = crate::vfs::with(|v| v.system.as_ref().and_then(|fs| fs.read(&path(), ufs::ROOT_CRED).ok()));
    let raw = raw.unwrap_or_default();
    let Ok(text) = core::str::from_utf8(&raw) else { return };
    let mut s = SETTINGS.lock();
    *s = fresh(s.keyboard);
    LIGHT.store(false, Ordering::Relaxed);
    CONTRAST.store(false, Ordering::Relaxed);
    s.clock_server = CLOCK_SERVER.to_string();
    let list = |v: &str| v.split('|').filter(|x| !x.is_empty()).map(|x| x.to_string()).collect::<Vec<_>>();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let n: usize = v.trim().parse().unwrap_or(0);
        match k.trim() {
            "colore" => s.accent = n % ACCENTS.len(),
            "quadro" => s.wallpaper = n % sfondi::NAMES.len(),
            "riquadri" => s.cards = n == 1,
            "schede" => s.shown = n as u8 & 15,
            "movimento" => s.motion = n == 1,
            // Fino alla 1.2 il primo sfondo era Wolmuti: chi non aveva scelto riceve quello nuovo.
            "fondo" => s.wallpaper = if n == 0 { 0 } else { (n + 1) % sfondi::NAMES.len() },
            // Fino alla 0.9 gli sfondi erano altri: chi non aveva scelto riceve quello nuovo.
            "sfondo" => s.wallpaper = match n {
                0 => 0,
                7 => sfondi::OWN,
                n => (n + 3) % sfondi::OWN,
            },
            "scritta" => s.lettering = n % sfondi::TEXTS.len(),
            "chiaro" => LIGHT.store(n == 1, Ordering::Relaxed),
            "contrasto" => CONTRAST.store(n == 1, Ordering::Relaxed),
            "lettore" => READER.store(n == 1, Ordering::Relaxed),
            "immagine" => s.picture = v.trim().into(),
            "mouse" => s.mouse_speed = n % SPEEDS.len(),
            "tastiera" => s.keyboard = n % KEYBOARDS.len(),
            "notte" => s.night_mode = n % NIGHT.len(),
            "calore" => s.warmth = n % WARMTH.len(),
            "notte-dalle" => s.night.0 = (n % 24) as u8,
            "notte-alle" => s.night.1 = (n % 24) as u8,
            "orologio" => s.real_clock = n == 1,
            "lingua" => lingua::set(n as u8),
            "wine" => s.wine = n == 1,
            "controllo" => s.daily = n == 1,
            "luce" => s.light = (n as u32).min(100),
            "coperchio" => s.lid = n == 1,
            "velocita" => s.net_speed = n == 1,
            "ingrandimento" => s.zoom = n.min(ZOOMS.len() - 1),
            "difesa" => s.protect = n == 1,
            "firme" => s.warn = n == 1,
            "fuso" => s.zone = time::ZONES.iter().position(|z| z.0 == v.trim()).unwrap_or(0),
            "ora" => s.clock_server = v.trim().into(),
            "volume" => s.volume = (n as u32).min(100),
            "schermo" => s.resolution = RESOLUTIONS.iter().position(|r| *r == v.trim()).unwrap_or(0),
            "rete" => s.address = v.trim().into(),
            "nascosti" => s.hidden = list(v.trim()),
            "scorciatoie" => s.shortcuts = v.trim().split('|').map(|x| x.to_string()).collect(),
            "avvio" => s.autostart = list(v.trim()),
            "wifi" => s.networks = list(v.trim()),
            _ => {}
        }
    }
}

/// Il contenuto del file: serve anche a chi installa, per portare le scelte sul disco.
pub fn text() -> String {
    let s = SETTINGS.lock();
    format!(
        "colore={}\nquadro={}\nriquadri={}\nscritta={}\nchiaro={}\nimmagine={}\nmouse={}\norologio={}\ntastiera={}\nnotte={}\ncalore={}\nnotte-dalle={}\nnotte-alle={}\nlingua={}\nwine={}\ncontrollo={}\nvelocita={}\nluce={}\ncoperchio={}\ndifesa={}\nfirme={}\nfuso={}\nora={}\nvolume={}\nschermo={}\nrete={}\nnascosti={}\navvio={}\nwifi={}\ningrandimento={}\ncontrasto={}\nscorciatoie={}\nschede={}\nmovimento={}\nlettore={}\n",
        s.accent, s.wallpaper, s.cards as u8, s.lettering, light() as u8, s.picture, s.mouse_speed, s.real_clock as u8, s.keyboard, s.night_mode, s.warmth, s.night.0, s.night.1, lingua::code(), s.wine as u8, s.daily as u8, s.net_speed as u8, s.light, s.lid as u8, s.protect as u8, s.warn as u8,
        time::ZONES[s.zone].0, s.clock_server, s.volume, RESOLUTIONS[s.resolution], s.address, s.hidden.join("|"), s.autostart.join("|"), s.networks.join("|"), s.zoom, contrast() as u8, s.shortcuts.join("|"), s.shown, s.motion as u8, reader() as u8
    )
}

/// Applica le scelte che riguardano altre parti del sistema.
pub fn apply() {
    let (volume, address) = {
        let s = SETTINGS.lock();
        (s.volume, s.address.clone())
    };
    crate::audio::VOLUME.store(volume, Ordering::Relaxed);
    time::zone_changed();
    crate::net::set_address(&address);
    crate::schede::user_changed();
}

pub fn save() -> Result<(), &'static str> {
    let text = text();
    crate::vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&path(), ufs::ROOT_CRED, text.as_bytes()))
}
