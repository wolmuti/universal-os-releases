//! Calendario con gli appuntamenti dell'utente. Il promemoria compare nella barra in alto.

use super::dialogo::{textbox, type_in};
use super::*;
use crate::gfx::{Font, width};
use crate::lingua::t;
use crate::time;

/// Anno, mese, giorno.
type Day = (u16, u8, u8);

#[derive(Clone)]
struct Event {
    day: Day,
    /// Minuti dalla mezzanotte; niente se dura tutto il giorno.
    at: Option<u16>,
    text: String,
}

pub struct State {
    day: Day,
    events: Vec<Event>,
    text: String,
    message: (String, u32),
    /// Ultimo minuto per cui si sono guardati i promemoria.
    minute: u64,
    scroll: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ca {
    Day(u16, u8, u8),
    Month(i8),
    Today,
    Text,
    Add,
    Remove(usize),
}

pub const SIZE: (i32, i32) = (740, 440);
// lingue
pub(super) const WEEK: [(&str, &str); 7] = [("lun", "Mon"), ("mar", "Tue"), ("mer", "Wed"), ("gio", "Thu"), ("ven", "Fri"), ("sab", "Sat"), ("dom", "Sun")];
// lingue
const MONTHS: [(&str, &str); 12] = [
    ("gennaio", "January"), ("febbraio", "February"), ("marzo", "March"), ("aprile", "April"), ("maggio", "May"), ("giugno", "June"),
    ("luglio", "July"), ("agosto", "August"), ("settembre", "September"), ("ottobre", "October"), ("novembre", "November"), ("dicembre", "December"),
];

fn seconds(d: Day) -> u64 {
    time::unix(&rtc::DateTime { year: d.0, month: d.1, day: d.2, hour: 12, minute: 0, second: 0 })
}

fn plus(d: Day, days: i64) -> Day {
    let c = time::civil((seconds(d) as i64 + days * 86_400).max(0) as u64);
    (c.year, c.month, c.day)
}

/// 0 per il lunedi'.
pub(super) fn weekday(d: Day) -> i64 {
    // Il 1/1/1970 era giovedi'.
    ((seconds(d) / 86_400 + 3) % 7) as i64
}

fn month_len(y: u16, m: u8) -> u8 {
    (28..=31).rev().find(|&d| plus((y, m, d), 0) == (y, m, d)).unwrap_or(28)
}

fn today() -> Day {
    let n = time::now_local();
    (n.year, n.month, n.day)
}

/// La data di oggi per esteso.
pub fn long_day() -> String {
    let d = today();
    // lingue
    let long = [("lunedì", "Monday"), ("martedì", "Tuesday"), ("mercoledì", "Wednesday"), ("giovedì", "Thursday"), ("venerdì", "Friday"), ("sabato", "Saturday"), ("domenica", "Sunday")];
    let (w, m) = (long[weekday(d) as usize], MONTHS[d.1 as usize - 1]);
    format!("{} {} {}", t(w.0, w.1), d.2, t(m.0, m.1))
}

/// "15:30 Dentista" ha un'ora, "Compleanno di Ada" no.
fn parse(s: &str) -> (Option<u16>, &str) {
    let s = s.trim();
    let (first, rest) = s.split_once(' ').unwrap_or((s, ""));
    let at = first.split_once([':', '.']).and_then(|(h, m)| {
        let (h, n): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (m.len() == 2 && h < 24 && n < 60).then_some(h * 60 + n)
    });
    if at.is_some() { (at, rest.trim()) } else { (None, s) }
}

fn clock(at: Option<u16>) -> String {
    at.map(|m| format!("{:02}:{:02} ", m / 60, m % 60)).unwrap_or_default()
}

fn file() -> String {
    format!("/config/agenda{}.txt", crate::utenti::suffix())
}

impl State {
    pub fn new() -> State {
        State { day: (1970, 1, 1), events: Vec::new(), text: String::new(), message: (String::new(), C_DIM()), minute: 0, scroll: 0 }
    }

    /// Gli appuntamenti dell'utente appena entrato.
    pub fn load() -> State {
        let raw = vfs::with(|v| v.system.as_ref().and_then(|fs| fs.read(&file(), crate::ufs::ROOT_CRED).ok())).unwrap_or_default();
        let mut events: Vec<Event> = String::from_utf8_lossy(&raw)
            .lines()
            .filter_map(|l| {
                let (d, rest) = l.split_once(' ')?;
                let mut n = d.split('-').map(|x| x.parse::<u16>());
                let day = (n.next()?.ok()?, n.next()?.ok()? as u8, n.next()?.ok()? as u8);
                let (at, text) = parse(rest);
                ((1..=12).contains(&day.1) && (1..=31).contains(&day.2) && !text.is_empty()).then(|| Event { day, at, text: text.into() })
            })
            .collect();
        events.sort_by_key(|e| (e.day, e.at));
        State { day: today(), events, ..State::new() }
    }

    /// Gli impegni di oggi: (ora, testo).
    pub fn today(&self) -> Vec<(String, String)> {
        let d = today();
        self.events.iter().filter(|e| e.day == d).map(|e| (clock(e.at), e.text.clone())).collect()
    }

    fn save(&mut self) {
        let mut s = String::new();
        for e in &self.events {
            s += &format!("{}-{:02}-{:02} {}{}\n", e.day.0, e.day.1, e.day.2, clock(e.at), e.text);
        }
        let r = vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(&file(), crate::ufs::ROOT_CRED, s.as_bytes()));
        self.message = match r {
            Ok(()) => (t("Salvato.", "Saved.").into(), C_OK()),
            Err(e) => (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR()),
        };
    }

    fn month(&mut self, by: i32) {
        let n = self.day.0 as i32 * 12 + self.day.1 as i32 - 1 + by;
        let (y, m) = (n.div_euclid(12).clamp(1970, 2105) as u16, n.rem_euclid(12) as u8 + 1);
        self.day = (y, m, self.day.2.min(month_len(y, m)));
        self.scroll = 0;
    }

    fn go(&mut self, d: Day) {
        if (1970..=2105).contains(&d.0) {
            self.day = d;
            self.scroll = 0;
        }
    }

    fn act(&mut self, a: Ca) {
        self.message.0.clear();
        match a {
            Ca::Day(y, m, d) => self.go((y, m, d)),
            Ca::Month(by) => self.month(by as i32),
            Ca::Today => self.go(today()),
            Ca::Text => {}
            Ca::Add => {
                let (at, text) = parse(&self.text);
                if text.is_empty() {
                    self.message = (t("Scrivi che cosa ricordare, per esempio: 15:30 Dentista", "Type what to remember, for example: 15:30 Dentist").into(), C_WARN());
                    return;
                }
                self.events.push(Event { day: self.day, at, text: text.into() });
                self.events.sort_by_key(|e| (e.day, e.at));
                self.text.clear();
                self.save();
            }
            Ca::Remove(i) if i < self.events.len() => {
                self.events.remove(i);
                self.save();
            }
            Ca::Remove(_) => {}
        }
    }

    /// Una volta al secondo: il promemoria di questo minuto, se c'e'.
    pub fn remind(&mut self) -> Option<String> {
        let n = time::now_local();
        let minute = time::unix(&n) / 60;
        if minute == self.minute || self.events.is_empty() {
            return None;
        }
        self.minute = minute;
        let at = n.hour as u16 * 60 + n.minute as u16;
        let l: Vec<String> = self.events.iter().filter(|e| e.day == (n.year, n.month, n.day) && e.at == Some(at)).map(|e| format!("{}{}", clock(e.at), e.text)).collect();
        (!l.is_empty()).then(|| tf!("Promemoria: {}", "Reminder: {}", l.join(", ")))
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    let mut hit = |x: i32, y: i32, w: i32, h: i32, a: Ca| hits.push(Hit { x, y, w, h, a: Action::Cal(a) });
    let (y, m, _) = st.day;
    let name = MONTHS[m as usize - 1];
    let grid = 7 * 58;
    c.write(Font::Title, 24, 16, &format!("{} {}", t(name.0, name.1), y), C_TEXT());
    let mut x = 24 + grid;
    for (s, a) in [("→", Ca::Month(1)), (t("Oggi", "Today"), Ca::Today), ("←", Ca::Month(-1))] {
        let bw = button_width(s);
        x -= bw;
        c.round_rect(x, 16, bw, 26, 8, C_TITLE_ON());
        c.write(Font::Button, x + 10, 21, s, C_TEXT());
        hit(x, 16, bw, 26, a);
        x -= 6;
    }
    for (i, d) in WEEK.iter().enumerate() {
        let s = t(d.0, d.1);
        c.write(Font::Small, 24 + i as i32 * 58 + 29 - width(Font::Small, s) / 2, 58, s, if i > 4 { acc } else { C_DIM() });
    }
    // Sei settimane, dal lunedi' che precede il primo del mese.
    let first = plus((y, m, 1), -weekday((y, m, 1)));
    let now = today();
    let rh = (h - 82 - 40) / 6;
    for i in 0..42 {
        let d = plus(first, i);
        let (x, y) = (24 + (i as i32 % 7) * 58, 78 + i as i32 / 7 * rh);
        if d == st.day {
            c.round_rect(x + 2, y + 1, 54, rh - 3, 8, C_CHOSEN());
        }
        let s = format!("{}", d.2);
        let (cx, cy) = (x + 29, y + rh / 2 - 3);
        if d == now {
            c.circle(cx * 4, cy * 4, 14 * 4, 0, settings::fill());
        }
        let col = if d == now { ink() } else if d.1 != m { C_BORDER() } else { C_TEXT() };
        c.write(Font::Bold, cx - width(Font::Bold, &s) / 2, cy - 8, &s, col);
        if st.events.iter().any(|e| e.day == d) {
            c.circle(cx * 4, (y + rh - 9) * 4, 10, 0, if d == st.day { C_TEXT() } else { acc });
        }
        hit(x, y, 58, rh, Ca::Day(d.0, d.1, d.2));
    }
    // Il giorno scelto.
    let x = 24 + grid + 24;
    c.fill(x - 12, 0, w, h, C_SIDE());
    let week = WEEK[weekday(st.day) as usize];
    let room = w - x - 16;
    c.write(Font::Bold, x, 22, &format!("{} {} {}", t(week.0, week.1), st.day.2, t(name.0, name.1)), acc);
    let n = ((h - 58 - 106) / 26).max(1) as usize;
    let list: Vec<(usize, &Event)> = st.events.iter().enumerate().filter(|(_, e)| e.day == st.day).collect();
    if list.is_empty() {
        c.text(x, 56, t("Niente in programma.", "Nothing planned."), C_DIM());
    }
    for (k, (i, e)) in list.iter().skip(st.scroll.min(list.len().saturating_sub(n))).take(n).enumerate() {
        let y = 54 + k as i32 * 26;
        let tw = c.text(x, y + 2, &clock(e.at), acc);
        c.text(x + tw, y + 2, &gfx::fit(Font::Ui, &e.text, room - tw - 26), C_TEXT());
        c.text(x + room - 12, y + 2, "×", C_DIM());
        hit(x + room - 22, y, 26, 24, Ca::Remove(*i));
    }
    let y = h - 104;
    c.write(Font::Small, x, y, t("Nuovo (l'ora all'inizio dà un promemoria)", "New (a time at the start sets a reminder)"), C_DIM());
    textbox(c, hits, x, y + 18, room, &st.text, false, true, Action::Cal(Ca::Text));
    button(c, hits, x, y + 54, t("Aggiungi", "Add"), Action::Cal(Ca::Add), true);
    c.write(Font::Small, 24, h - 28, &gfx::fit(Font::Small, &st.message.0, grid), st.message.1);
}

impl Gui {
    pub(super) fn cal_act(&mut self, a: Ca) {
        self.agenda.act(a);
        self.stale(Kind::Calendar);
    }

    pub(super) fn cal_scroll(&mut self, by: i32) {
        let n = self.agenda.events.iter().filter(|e| e.day == self.agenda.day).count();
        self.agenda.scroll = (self.agenda.scroll as i32 + by).clamp(0, n as i32) as usize;
        self.stale(Kind::Calendar);
    }

    pub(super) fn cal_key(&mut self, key: &DecodedKey) {
        let st = &mut self.agenda;
        match key {
            DecodedKey::RawKey(KeyCode::ArrowLeft) => st.go(plus(st.day, -1)),
            DecodedKey::RawKey(KeyCode::ArrowRight) => st.go(plus(st.day, 1)),
            DecodedKey::RawKey(KeyCode::ArrowUp) => st.go(plus(st.day, -7)),
            DecodedKey::RawKey(KeyCode::ArrowDown) => st.go(plus(st.day, 7)),
            DecodedKey::RawKey(KeyCode::PageUp) => st.month(-1),
            DecodedKey::RawKey(KeyCode::PageDown) => st.month(1),
            DecodedKey::RawKey(KeyCode::Home) => st.go(today()),
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => st.act(Ca::Add),
            DecodedKey::Unicode(c) => type_in(&mut st.text, *c, 100),
            _ => {}
        }
        self.stale(Kind::Calendar);
    }
}
