//! Orologio: sveglie, conto alla rovescia e cronometro.

use super::dialogo::{textbox, type_in};
use super::*;
use crate::gfx::{Font, width};
use crate::lingua::t;
use crate::time;

struct Alarm {
    /// Minuti dalla mezzanotte.
    at: u16,
    on: bool,
    text: String,
}

pub struct State {
    tab: u8,
    alarms: Vec<Alarm>,
    text: String,
    message: (String, u32),
    /// Ultimo minuto per cui si sono guardate le sveglie.
    minute: u64,
    /// Conto alla rovescia: secondi scelti, fine (in ms dall'avvio) se corre, resto se e' in pausa.
    set: u32,
    end: Option<u64>,
    left: Option<u64>,
    /// Cronometro: partenza se corre, tempo gia' contato, giri.
    start: Option<u64>,
    run: u64,
    laps: Vec<u64>,
    /// Suona fino a questo momento.
    ring: u64,
    rung: u64,
    shown: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ck {
    Tab(u8),
    Text,
    Add,
    Toggle(usize),
    Remove(usize),
    /// Secondi in piu' o in meno.
    Set(i32),
    Go,
    Reset,
    Watch,
    Lap,
    Clear,
    Quiet,
}

pub const SIZE: (i32, i32) = (520, 430);

fn file() -> String {
    format!("/config/sveglie{}.txt", crate::utenti::suffix())
}

/// "7:30 Palestra" oppure "07.30".
fn parse(s: &str) -> Option<(u16, &str)> {
    let s = s.trim();
    let (first, rest) = s.split_once(' ').unwrap_or((s, ""));
    let (h, m) = first.split_once([':', '.'])?;
    let (h, n): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (m.len() == 2 && h < 24 && n < 60).then_some((h * 60 + n, rest.trim()))
}

fn span(ms: u64, tenths: bool) -> String {
    let s = ms / 1000;
    let mut o = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) };
    if tenths {
        o += &format!(".{}", ms / 100 % 10);
    }
    o
}

impl State {
    pub fn new() -> State {
        State {
            tab: 0,
            alarms: Vec::new(),
            text: String::new(),
            message: (String::new(), C_DIM()),
            minute: 0,
            set: 300,
            end: None,
            left: None,
            start: None,
            run: 0,
            laps: Vec::new(),
            ring: 0,
            rung: 0,
            shown: 0,
        }
    }

    /// Le sveglie dell'utente appena entrato.
    pub fn load() -> State {
        let raw = vfs::with(|v| v.system.as_ref().and_then(|fs| fs.read(&file(), crate::ufs::ROOT_CRED).ok())).unwrap_or_default();
        let mut alarms: Vec<Alarm> = String::from_utf8_lossy(&raw)
            .lines()
            .filter_map(|l| {
                let (on, rest) = l.split_once(' ')?;
                let (at, text) = parse(rest)?;
                Some(Alarm { at, on: on == "1", text: text.into() })
            })
            .collect();
        alarms.sort_by_key(|a| a.at);
        State { alarms, ..State::new() }
    }

    fn save(&mut self) {
        let mut s = String::new();
        for a in &self.alarms {
            s += &format!("{} {:02}:{:02} {}\n", a.on as u8, a.at / 60, a.at % 60, a.text);
        }
        let r = vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&file(), crate::ufs::ROOT_CRED, s.as_bytes()));
        self.message = match r {
            Ok(()) => (String::new(), C_DIM()),
            Err(e) => (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR()),
        };
    }

    fn watch(&self, now: u64) -> u64 {
        self.run + self.start.map(|s| now.saturating_sub(s)).unwrap_or(0)
    }

    fn rest(&self, now: u64) -> u64 {
        match (self.end, self.left) {
            (Some(e), _) => e.saturating_sub(now),
            (None, Some(l)) => l,
            _ => self.set as u64 * 1000,
        }
    }

    fn act(&mut self, a: Ck, now: u64) {
        self.message.0.clear();
        match a {
            Ck::Tab(n) => self.tab = n,
            Ck::Text => {}
            Ck::Add => {
                let Some((at, text)) = parse(&self.text) else {
                    self.message = (t("Scrivi l'ora, per esempio: 7:30 Palestra", "Type the time, for example: 7:30 Gym").into(), C_WARN());
                    return;
                };
                self.alarms.push(Alarm { at, on: true, text: text.into() });
                self.alarms.sort_by_key(|a| a.at);
                self.text.clear();
                self.save();
            }
            Ck::Toggle(i) if i < self.alarms.len() => {
                self.alarms[i].on ^= true;
                self.save();
            }
            Ck::Remove(i) if i < self.alarms.len() => {
                self.alarms.remove(i);
                self.save();
            }
            Ck::Toggle(_) | Ck::Remove(_) => {}
            Ck::Set(by) => {
                if self.end.is_none() && self.left.is_none() {
                    self.set = (self.set as i32 + by).clamp(10, 24 * 3600 - 1) as u32;
                }
            }
            Ck::Go => match (self.end, self.left) {
                (Some(e), _) => (self.end, self.left) = (None, Some(e.saturating_sub(now))),
                (None, Some(l)) => (self.end, self.left) = (Some(now + l), None),
                _ => self.end = Some(now + self.set as u64 * 1000),
            },
            Ck::Reset => (self.end, self.left) = (None, None),
            Ck::Watch => match self.start.take() {
                Some(s) => self.run += now.saturating_sub(s),
                None => self.start = Some(now),
            },
            Ck::Lap => {
                if self.start.is_some() && self.laps.len() < 99 {
                    self.laps.push(self.watch(now));
                }
            }
            Ck::Clear => (self.start, self.run, self.laps) = (None, 0, Vec::new()),
            Ck::Quiet => self.ring = 0,
        }
    }

    /// A ogni giro: che cosa annunciare, e se la finestra va ridisegnata.
    fn tick(&mut self, now: u64) -> (Option<String>, bool) {
        let mut say = None;
        if self.end.is_some_and(|e| now >= e) {
            (self.end, self.left) = (None, None);
            say = Some(tf!("Tempo scaduto ({}).", "Time is up ({}).", span(self.set as u64 * 1000, false)));
        }
        let n = time::now_local();
        let minute = time::unix(&n) / 60;
        if minute != self.minute {
            let first = self.minute == 0;
            self.minute = minute;
            let at = n.hour as u16 * 60 + n.minute as u16;
            if let (false, Some(a)) = (first, self.alarms.iter().find(|a| a.on && a.at == at)) {
                let name = if a.text.is_empty() { String::new() } else { format!(" {}", a.text) };
                say = Some(tf!("Sveglia delle {:02}:{:02}.{}", "Alarm for {:02}:{:02}.{}", at / 60, at % 60, name));
            }
        }
        if say.is_some() {
            self.ring = now + 30_000;
        }
        if now < self.ring && now >= self.rung + 1500 {
            self.rung = now;
            crate::audio::chime();
        }
        let moving = self.end.is_some() || self.start.is_some() || now < self.ring + 1000;
        let stale = moving && now / 100 != self.shown;
        if stale {
            self.shown = now / 100;
        }
        (say, stale)
    }
}

fn pill(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, label: &str, on: bool, a: Ck) -> i32 {
    let w = width(Font::Button, label) + 28;
    c.round_rect(x, y, w, 30, 15, if on { settings::fill() } else { C_TITLE_ON() });
    c.write(Font::Button, x + 14, y + 7, label, if on { ink() } else { C_TEXT() });
    hits.push(Hit { x, y, w, h: 30, a: Action::Alarm(a) });
    w
}

fn big(c: &mut Canvas, w: i32, y: i32, s: &str) {
    c.write(Font::Huge, (w - width(Font::Huge, s)) / 2, y, s, C_TEXT());
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let now = interrupts::uptime_ms();
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    let mut x = 24;
    for (i, s) in [t("Sveglie", "Alarms"), t("Conto alla rovescia", "Timer"), t("Cronometro", "Stopwatch")].into_iter().enumerate() {
        x += pill(c, hits, x, 18, s, st.tab == i as u8, Ck::Tab(i as u8)) + 8;
    }
    if now < st.ring {
        let s = t("Ferma il suono", "Stop the sound");
        button(c, hits, w - 24 - button_width(s), h - 52, s, Action::Alarm(Ck::Quiet), true);
    }
    match st.tab {
        0 => {
            let n = time::now_local();
            big(c, w, 64, &format!("{:02}:{:02}:{:02}", n.hour, n.minute, n.second));
            let s = super::agenda::long_day();
            c.write(Font::Ui, (w - width(Font::Ui, &s)) / 2, 112, &s, C_DIM());
            let room = w - 48;
            if st.alarms.is_empty() {
                c.text(24, 150, t("Nessuna sveglia.", "No alarms."), C_DIM());
            }
            for (i, a) in st.alarms.iter().take(5).enumerate() {
                let y = 146 + i as i32 * 32;
                c.round_rect(24, y, room, 28, 8, C_SIDE());
                let col = if a.on { C_TEXT() } else { C_DIM() };
                c.write(Font::Bold, 36, y + 5, &format!("{:02}:{:02}", a.at / 60, a.at % 60), if a.on { acc } else { C_DIM() });
                c.text(92, y + 5, &gfx::fit(Font::Ui, &a.text, room - 210), col);
                let s = if a.on { t("Accesa", "On") } else { t("Spenta", "Off") };
                c.write(Font::Small, 24 + room - 100, y + 7, s, col);
                hits.push(Hit { x: 24, y, w: room - 34, h: 28, a: Action::Alarm(Ck::Toggle(i)) });
                c.text(24 + room - 20, y + 5, "×", C_DIM());
                hits.push(Hit { x: 24 + room - 32, y, w: 32, h: 28, a: Action::Alarm(Ck::Remove(i)) });
            }
            let y = h - 112;
            c.write(Font::Small, 24, y, t("Nuova sveglia: ora e, se vuoi, un nome", "New alarm: time and, if you like, a name"), C_DIM());
            textbox(c, hits, 24, y + 18, 280, &st.text, false, true, Action::Alarm(Ck::Text));
            button(c, hits, 316, y + 18, t("Aggiungi", "Add"), Action::Alarm(Ck::Add), true);
            c.write(Font::Small, 24, h - 28, &gfx::fit(Font::Small, &st.message.0, room), st.message.1);
        }
        1 => {
            big(c, w, 90, &span(st.rest(now) + if st.end.is_some() { 999 } else { 0 }, false));
            let idle = st.end.is_none() && st.left.is_none();
            if idle {
                let mut x = 24;
                for (s, by) in [("-10 min", -600), ("-1 min", -60), ("-10 s", -10), ("+10 s", 10), ("+1 min", 60), ("+10 min", 600)] {
                    let bw = width(Font::Button, s) + 20;
                    c.round_rect(x, 170, bw, 28, 8, C_TITLE_ON());
                    c.write(Font::Button, x + 10, 176, s, C_TEXT());
                    hits.push(Hit { x, y: 170, w: bw, h: 28, a: Action::Alarm(Ck::Set(by)) });
                    x += bw + 6;
                }
            }
            let go = if st.end.is_some() { t("Pausa", "Pause") } else if idle { t("Avvia", "Start") } else { t("Riprendi", "Resume") };
            let bw = button(c, hits, 24, 230, go, Action::Alarm(Ck::Go), true);
            if !idle {
                button(c, hits, 24 + bw + 10, 230, t("Azzera", "Reset"), Action::Alarm(Ck::Reset), false);
            }
            c.write(Font::Small, 24, h - 28, t("Alla fine suona e compare un avviso.", "At the end it rings and a notice appears."), C_DIM());
        }
        _ => {
            // Le cifre grandi non hanno il punto: i decimi stanno accanto, piu' piccoli.
            let (ms, main) = (st.watch(now), span(st.watch(now), false));
            let x = (w - width(Font::Huge, &main) - 34) / 2;
            let tw = c.write(Font::Huge, x, 70, &main, C_TEXT());
            c.write(Font::Title, x + tw + 6, 88, &format!(".{}", ms / 100 % 10), C_DIM());
            let go = if st.start.is_some() { t("Ferma", "Stop") } else if st.run > 0 { t("Riprendi", "Resume") } else { t("Avvia", "Start") };
            let mut x = 24 + button(c, hits, 24, 140, go, Action::Alarm(Ck::Watch), true) + 10;
            if st.start.is_some() {
                x += button(c, hits, x, 140, t("Giro", "Lap"), Action::Alarm(Ck::Lap), false) + 10;
            }
            if st.run > 0 || st.start.is_some() {
                button(c, hits, x, 140, t("Azzera", "Reset"), Action::Alarm(Ck::Clear), false);
            }
            let rows = ((h - 190 - 16) / 24).max(1) as usize;
            let skip = st.laps.len().saturating_sub(rows);
            for (k, (i, l)) in st.laps.iter().enumerate().skip(skip).enumerate() {
                let y = 190 + k as i32 * 24;
                let before = if i > 0 { st.laps[i - 1] } else { 0 };
                c.text(24, y, &tf!("Giro {}", "Lap {}", i + 1), C_DIM());
                c.text(130, y, &span(l - before, true), C_TEXT());
                c.text(240, y, &span(*l, true), C_DIM());
            }
        }
    }
}

impl Gui {
    pub(super) fn clock_act(&mut self, a: Ck) {
        self.clock.act(a, interrupts::uptime_ms());
        self.stale(Kind::Clock);
    }

    pub(super) fn clock_key(&mut self, key: &DecodedKey) {
        let st = &mut self.clock;
        let now = interrupts::uptime_ms();
        match (st.tab, key) {
            (0, DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return)) => st.act(Ck::Add, now),
            (0, DecodedKey::Unicode(c)) => type_in(&mut st.text, *c, 60),
            (1, DecodedKey::Unicode(' ' | '\n' | '\r')) => st.act(Ck::Go, now),
            (2, DecodedKey::Unicode(' ' | '\n' | '\r')) => st.act(Ck::Watch, now),
            (2, DecodedKey::Unicode('g' | 'l')) => st.act(Ck::Lap, now),
            _ => {}
        }
        self.stale(Kind::Clock);
    }

    /// A ogni giro del desktop: sveglie, fine del conto alla rovescia, cifre che corrono.
    pub(super) fn clock_tick(&mut self, now: u64) {
        let (say, stale) = self.clock.tick(now);
        if let Some(m) = say {
            self.toast = (m, now + 60_000);
            self.show(Kind::Clock);
        }
        let i = self.index_of(Kind::Clock);
        if (stale || now / 1000 != self.last_second) && self.windows[i].visible {
            self.stale(Kind::Clock);
            DIRTY.store(true, Ordering::Release);
        }
    }
}
