//! Meteo: tempo di adesso e dei prossimi giorni per una citta' scelta. I dati vengono da Open-Meteo.

use super::dialogo::{textbox, type_in};
use super::*;
use crate::gfx::{Font, Icon, width};
use crate::lingua::t;

#[derive(Clone, Default)]
pub struct Place {
    pub name: String,
    pub lat: String,
    pub lon: String,
}

#[derive(Clone, Default)]
pub struct Sky {
    /// Decimi di grado.
    now: i32,
    code: i32,
    wind: i32,
    wet: i32,
    /// Data (AAAA-MM-GG), codice, massima, minima.
    days: Vec<(String, i32, i32, i32)>,
}

pub struct State {
    text: String,
    place: Place,
    sky: Option<Sky>,
    message: (String, u32),
    busy: bool,
    /// Quando si sono presi i dati (ms dall'avvio).
    at: u64,
    /// Ultimo tentativo fatto per il riquadro della scrivania.
    tried: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Me {
    Text,
    Find,
    Again,
}

pub const SIZE: (i32, i32) = (560, 400);

fn file() -> String {
    format!("/config/meteo{}.txt", crate::utenti::suffix())
}

/// Il pezzo di JSON dopo `"chiave":`.
fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{}\":", key);
    s.find(&k).map(|i| s[i + k.len()..].trim_start())
}

/// Un numero in decimi: "-3.47" da' -35.
fn tenths(s: &str) -> Option<i32> {
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.')).unwrap_or(s.len());
    let s = &s[..end];
    let neg = s.starts_with('-');
    let (a, b) = s.trim_start_matches('-').split_once('.').unwrap_or((s.trim_start_matches('-'), "0"));
    let mut d = b.bytes().take(2).map(|c| (c - b'0') as i32);
    let v = a.parse::<i32>().ok()? * 10 + d.next().unwrap_or(0) + (d.next().unwrap_or(0) >= 5) as i32;
    Some(if neg { -v } else { v })
}

fn number(s: &str, key: &str) -> Option<i32> {
    tenths(after(s, key)?)
}

fn raw<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let s = after(s, key)?;
    Some(s[..s.find([',', '}'])?].trim())
}

fn string(s: &str, key: &str) -> Option<String> {
    let s = after(s, key)?.strip_prefix('"')?;
    Some(s[..s.find('"')?].into())
}

fn list<'a>(s: &'a str, key: &str) -> Vec<&'a str> {
    let Some(s) = after(s, key).and_then(|s| s.strip_prefix('[')) else { return Vec::new() };
    s[..s.find(']').unwrap_or(0)].split(',').map(|x| x.trim().trim_matches('"')).collect()
}

fn encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.trim().bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' {
            o.push(b as char);
        } else {
            o += &format!("%{:02X}", b);
        }
    }
    o
}

fn body(url: &str) -> Result<String, String> {
    let r = crate::http::get(url, &mut |_| {})?;
    if r.status != 200 {
        return Err(format!("HTTP {}", r.status));
    }
    Ok(String::from_utf8_lossy(&r.body).into_owned())
}

/// Cerca la citta' (se c'e' un nome da cercare) e prende il tempo. Fuori dal blocco del desktop.
pub fn fetch(find: Option<String>, place: Place) -> Result<(Place, Sky), String> {
    let mut place = place;
    if crate::genitori::net_blocked() {
        return Err(String::from(t("Internet è spento dal controllo dei genitori.", "Internet is turned off by parental controls.")));
    }
    if let Some(name) = find {
        let lang = crate::lingua::short();
        let s = body(&format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language={}&format=json", encode(&name), lang))?;
        let Some(r) = after(&s, "results") else { return Err(String::from(t("Città non trovata.", "City not found."))) };
        let (lat, lon) = (raw(r, "latitude").unwrap_or(""), raw(r, "longitude").unwrap_or(""));
        if tenths(lat).is_none() || tenths(lon).is_none() {
            return Err(String::from(t("Città non trovata.", "City not found.")));
        }
        let mut n = string(r, "name").unwrap_or(name);
        if let Some(c) = string(r, "country") {
            n = format!("{}, {}", n, c);
        }
        place = Place { name: n, lat: lat.into(), lon: lon.into() };
    }
    let s = body(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=6&timezone=auto",
        place.lat, place.lon
    ))?;
    let bad = || String::from(t("Risposta non capita.", "Answer not understood."));
    let now = after(&s, "current").ok_or_else(bad)?;
    let daily = after(&s, "daily").ok_or_else(bad)?;
    let mut sky = Sky {
        now: number(now, "temperature_2m").ok_or_else(bad)?,
        code: number(now, "weather_code").ok_or_else(bad)? / 10,
        wind: number(now, "wind_speed_10m").unwrap_or(0),
        wet: number(now, "relative_humidity_2m").unwrap_or(0) / 10,
        days: Vec::new(),
    };
    let (d, c, hi, lo) = (list(daily, "time"), list(daily, "weather_code"), list(daily, "temperature_2m_max"), list(daily, "temperature_2m_min"));
    for i in 0..d.len().min(c.len()).min(hi.len()).min(lo.len()) {
        if let (Some(c), Some(hi), Some(lo)) = (tenths(c[i]), tenths(hi[i]), tenths(lo[i])) {
            sky.days.push((d[i].into(), c / 10, hi, lo));
        }
    }
    Ok((place, sky))
}

/// I codici dell'Organizzazione meteorologica mondiale, in parole. Vero se c'e' il sole.
fn words(code: i32) -> (&'static str, bool) {
    match code {
        0 => (t("Sereno", "Clear sky"), true),
        1 => (t("Quasi sereno", "Mainly clear"), true),
        2 => (t("Poco nuvoloso", "Partly cloudy"), true),
        3 => (t("Coperto", "Overcast"), false),
        45 | 48 => (t("Nebbia", "Fog"), false),
        51..=57 => (t("Pioviggine", "Drizzle"), false),
        61..=67 => (t("Pioggia", "Rain"), false),
        71..=77 => (t("Neve", "Snow"), false),
        80..=82 => (t("Rovesci", "Showers"), false),
        85 | 86 => (t("Rovesci di neve", "Snow showers"), false),
        95..=99 => (t("Temporale", "Thunderstorm"), false),
        _ => (t("Variabile", "Changeable"), false),
    }
}

fn degrees(v: i32) -> String {
    let r = if v >= 0 { (v + 5) / 10 } else { (v - 5) / 10 };
    format!("{}°", r)
}

fn mark(c: &mut Canvas, x: i32, y: i32, s: i32, sun: bool) {
    if sun {
        c.circle((x + s / 2) * 4, (y + s / 2) * 4, s * 2 - 6, 0, 0xFFC857);
    } else {
        c.icon_at(Icon::Cloud, x, y, s, C_DIM());
    }
}

impl State {
    pub fn new() -> State {
        State { text: String::new(), place: Place::default(), sky: None, message: (String::new(), C_DIM()), busy: false, at: 0, tried: 0 }
    }

    /// Per il riquadro della scrivania: citta', gradi, parole, sole. Niente se non c'e' una citta' scelta.
    pub(super) fn card(&self) -> Option<(&str, String, &'static str, bool)> {
        if self.place.lat.is_empty() {
            return None;
        }
        Some(match &self.sky {
            Some(s) => {
                let (say, sun) = words(s.code);
                (&self.place.name, degrees(s.now), say, sun)
            }
            None => (&self.place.name, String::from("--"), t("Apri Meteo per aggiornare", "Open Weather to update"), false),
        })
    }

    pub fn load() -> State {
        let raw = vfs::with(|v| v.system.as_ref().and_then(|fs| fs.read(&file(), crate::ufs::ROOT_CRED).ok())).unwrap_or_default();
        let s = String::from_utf8_lossy(&raw);
        let mut l = s.lines();
        let place = match (l.next(), l.next(), l.next()) {
            (Some(lat), Some(lon), Some(name)) if tenths(lat).is_some() && tenths(lon).is_some() => Place { name: name.into(), lat: lat.into(), lon: lon.into() },
            _ => Place::default(),
        };
        State { place, ..State::new() }
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    textbox(c, hits, 24, 18, 300, &st.text, false, true, Action::Weather(Me::Text));
    let bw = button(c, hits, 336, 18, t("Cerca la città", "Find the city"), Action::Weather(Me::Find), true);
    if !st.place.lat.is_empty() {
        button(c, hits, 336 + bw + 8, 18, t("Aggiorna", "Refresh"), Action::Weather(Me::Again), false);
    }
    let note = t("Dati di Open-Meteo (open-meteo.com). Al servizio arriva il nome della città cercata.", "Data by Open-Meteo (open-meteo.com). The service receives the name of the city you search.");
    for (i, l) in super::dialogo::wrap(note, w - 48).iter().take(2).enumerate() {
        c.write(Font::Small, 24, h - 44 + i as i32 * 16, l, C_DIM());
    }
    let message = if st.busy { (t("Un momento…", "One moment…"), C_DIM()) } else { (st.message.0.as_str(), st.message.1) };
    c.write(Font::Small, 24, 58, &gfx::fit(Font::Small, message.0, w - 48), message.1);
    let Some(sky) = &st.sky else {
        if st.place.lat.is_empty() && !st.busy {
            c.text(24, 100, t("Scrivi il nome di una città e premi Invio.", "Type the name of a city and press Enter."), C_DIM());
        } else {
            c.write(Font::Title, 24, 86, &gfx::fit(Font::Title, &st.place.name, w - 48), C_TEXT());
        }
        return;
    };
    c.write(Font::Title, 24, 86, &gfx::fit(Font::Title, &st.place.name, w - 48), C_TEXT());
    let (say, sun) = words(sky.code);
    mark(c, 24, 126, 56, sun);
    // Le cifre grandi non hanno il segno dei gradi.
    let big = degrees(sky.now);
    let mut tw = c.write(Font::Huge, 96, 128, big.trim_end_matches('°'), C_TEXT());
    tw += c.write(Font::Title, 96 + tw + 4, 132, "°C", C_DIM()) + 4;
    c.write(Font::Bold, 96 + tw + 20, 134, say, settings::accent());
    let more = tf!("Vento {} km/h, umidità {}%", "Wind {} km/h, humidity {}%", (sky.wind + 5) / 10, sky.wet);
    c.text(96 + tw + 20, 158, &more, C_DIM());
    let n = sky.days.len().min(6) as i32;
    if n > 0 {
        let cw = (w - 48) / n;
        for (i, (day, code, hi, lo)) in sky.days.iter().take(6).enumerate() {
            let x = 24 + i as i32 * cw;
            c.round_rect(x + 3, 204, cw - 6, 132, 10, C_SIDE());
            let mut p = day.split('-').filter_map(|x| x.parse::<u16>().ok());
            let name = match (p.next(), p.next(), p.next()) {
                (Some(y), Some(m), Some(d)) if i > 0 => {
                    let wd = super::agenda::WEEK[super::agenda::weekday((y, m as u8, d as u8)) as usize];
                    format!("{} {}", t(wd.0, wd.1), d)
                }
                _ => String::from(t("Oggi", "Today")),
            };
            let mid = x + cw / 2;
            c.write(Font::Bold, mid - width(Font::Bold, &name) / 2, 214, &name, C_TEXT());
            let (say, sun) = words(*code);
            mark(c, mid - 14, 240, 28, sun);
            let say = gfx::fit(Font::Small, say, cw - 12);
            c.write(Font::Small, mid - width(Font::Small, &say) / 2, 278, &say, C_DIM());
            let s = format!("{} / {}", degrees(*hi), degrees(*lo));
            c.write(Font::Ui, mid - width(Font::Ui, &s) / 2, 302, &s, C_TEXT());
        }
    }
}

impl Gui {
    pub(super) fn weather_act(&mut self, a: Me) {
        let st = &mut self.weather;
        match a {
            Me::Text => {}
            Me::Find if st.text.trim().is_empty() => st.message = (t("Scrivi il nome di una città.", "Type the name of a city.").into(), C_WARN()),
            Me::Find | Me::Again => {
                if !st.busy && (a == Me::Find || !st.place.lat.is_empty()) {
                    st.busy = true;
                    self.jobs.weather = Some(((a == Me::Find).then(|| st.text.trim().into()), st.place.clone()));
                }
            }
        }
        self.stale(Kind::Weather);
    }

    pub(super) fn weather_key(&mut self, key: &DecodedKey) {
        match key {
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => return self.weather_act(Me::Find),
            DecodedKey::Unicode(c) => type_in(&mut self.weather.text, *c, 60),
            _ => {}
        }
        self.stale(Kind::Weather);
    }

    /// Il riquadro della scrivania tiene i dati freschi da solo: ogni mezz'ora, e dopo un errore non prima di dieci minuti.
    pub(super) fn weather_card_tick(&mut self, now: u64) {
        let st = &self.weather;
        if st.busy || st.place.lat.is_empty() || now < st.tried + 10 * 60_000 && st.tried != 0 || st.sky.is_some() && now < st.at + 30 * 60_000 {
            return;
        }
        if !self.session || SETTINGS.lock().shown & 8 == 0 || !SETTINGS.lock().cards || !pannello::net_label().1 {
            return;
        }
        self.weather.tried = now.max(1);
        self.weather_act(Me::Again);
    }

    pub(super) fn mark_at(c: &mut Canvas, x: i32, y: i32, s: i32, sun: bool) {
        mark(c, x, y, s, sun);
    }

    /// Aperta la finestra: dati nuovi se quelli che ci sono hanno piu' di mezz'ora.
    pub(super) fn weather_opened(&mut self) {
        let now = interrupts::uptime_ms();
        if self.weather.sky.is_none() || now > self.weather.at + 30 * 60_000 {
            self.weather_act(Me::Again);
        }
    }

    pub(super) fn weather_done(&mut self, r: Result<(Place, Sky), String>) {
        let st = &mut self.weather;
        st.busy = false;
        match r {
            Ok((place, sky)) => {
                if place.name != st.place.name || place.lat != st.place.lat {
                    let s = format!("{}\n{}\n{}\n", place.lat, place.lon, place.name);
                    let _ = vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&file(), crate::ufs::ROOT_CRED, s.as_bytes()));
                }
                (st.place, st.sky, st.at) = (place, Some(sky), interrupts::uptime_ms());
                st.text.clear();
                st.message = (String::new(), C_DIM());
            }
            Err(e) => st.message = (tf!("Non riuscito: {}", "It did not work: {}", e), C_ERR()),
        }
        self.stale(Kind::Weather);
    }
}
