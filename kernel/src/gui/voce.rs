//! Registratore vocale: file WAV nella cartella Musica.

use super::*;
use crate::audio;
use crate::gfx::{Font, Icon, width};
use crate::lingua::t;

pub struct State {
    rec: bool,
    /// Quando e' cominciata (ms dall'avvio).
    since: u64,
    level: u16,
    list: Vec<(String, u64)>,
    message: (String, u32),
    busy: bool,
    /// Il file che si sta ascoltando.
    playing: Option<String>,
    shown: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Vo {
    Rec,
    Play(usize),
    Quiet,
}

pub const SIZE: (i32, i32) = (480, 440);
pub const DIR: &str = "/dati/Musica";
const ROWS: usize = 6;

fn clock(s: u64) -> String {
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Un file WAV a 16 bit, una voce.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let n = samples.len() as u32 * 2;
    let mut o = Vec::with_capacity(n as usize + 44);
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(n + 36).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&audio::EAR_HZ.to_le_bytes());
    o.extend_from_slice(&(audio::EAR_HZ * 2).to_le_bytes());
    o.extend_from_slice(&2u16.to_le_bytes());
    o.extend_from_slice(&16u16.to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&n.to_le_bytes());
    for s in samples {
        o.extend_from_slice(&s.to_le_bytes());
    }
    o
}

/// I campioni di un file WAV a 16 bit non compresso, portati a una voce e 24 kHz.
pub fn unwav(b: &[u8]) -> Result<Vec<i16>, &'static str> {
    let bad = "non è un file WAV a 16 bit";
    if b.len() < 44 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(bad);
    }
    let le = |i: usize, n: usize| b[i..i + n].iter().rev().fold(0u32, |a, x| a << 8 | *x as u32);
    let (mut i, mut voices, mut hz) = (12, 0usize, 0u32);
    while i + 8 <= b.len() {
        let (id, n) = (&b[i..i + 4], le(i + 4, 4) as usize);
        let body = i + 8;
        if id == b"fmt " && body + 16 <= b.len() {
            if le(body, 2) != 1 || le(body + 14, 2) != 16 {
                return Err(bad);
            }
            (voices, hz) = (le(body + 2, 2) as usize, le(body + 4, 4));
        } else if id == b"data" {
            if voices == 0 || voices > 8 || !(4000..=192_000).contains(&hz) {
                return Err(bad);
            }
            let data = &b[body..(body + n).min(b.len())];
            let frame = voices * 2;
            let frames = data.len() / frame;
            let out = (frames as u64 * audio::EAR_HZ as u64 / hz as u64) as usize;
            let mut v = Vec::with_capacity(out);
            for k in 0..out {
                let f = (k as u64 * hz as u64 / audio::EAR_HZ as u64) as usize * frame;
                let sum: i32 = data[f..f + frame].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as i32).sum();
                v.push((sum / voices as i32) as i16);
            }
            return Ok(v);
        }
        i = body + n + (n & 1);
    }
    Err(bad)
}

/// Fuori dal blocco del desktop: scrive la registrazione e dice dove.
pub fn save(samples: Vec<i16>) -> Result<String, &'static str> {
    let d = crate::time::now_local();
    let base = tf!("Registrazione {}-{:02}-{:02} {:02}.{:02}.{:02}", "Recording {}-{:02}-{:02} {:02}.{:02}.{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second);
    let data = wav(&samples);
    drop(samples);
    vfs::with(|v| {
        if !v.exists(DIR) {
            v.mkdir(DIR)?;
        }
        let p = format!("{DIR}/{base}.wav");
        v.write(&p, &data)?;
        Ok(p)
    })
}

pub fn load(path: &str) -> Result<Vec<i16>, &'static str> {
    unwav(&vfs::with(|v| v.read(path))?)
}

fn files() -> Vec<(String, u64)> {
    let mut l = vfs::with(|v| v.list(DIR)).unwrap_or_default();
    l.retain(|e| !e.is_dir && e.name.to_ascii_lowercase().ends_with(".wav"));
    l.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.name.cmp(&a.name)));
    l.into_iter().take(ROWS).map(|e| (e.name, e.size)).collect()
}

impl State {
    pub fn new() -> State {
        State { rec: false, since: 0, level: 0, list: Vec::new(), message: (String::new(), C_DIM()), busy: false, playing: None, shown: 0 }
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let now = interrupts::uptime_ms();
    c.fill(0, 0, w, h, C_PANEL());
    let s = clock(if st.rec { now.saturating_sub(st.since) / 1000 } else { 0 });
    c.write(Font::Huge, (w - width(Font::Huge, &s)) / 2, 24, &s, if st.rec { C_TEXT() } else { C_DIM() });
    // Il livello: una barra che segue la voce.
    let (bx, bw) = (w / 2 - 120, 240);
    c.round_rect(bx, 78, bw, 8, 4, C_SIDE());
    if st.rec {
        let lit = (st.level as i32 * bw / 12_000).clamp(4, bw);
        c.round_rect(bx, 78, lit, 8, 4, if st.level > 30_000 { C_ERR() } else { C_OK() });
    }
    let label = if st.rec { t("Ferma e salva", "Stop and save") } else { t("Registra", "Record") };
    let lw = width(Font::Button, label) + 58;
    let (x, y) = ((w - lw) / 2, 104);
    c.round_rect(x, y, lw, 40, 20, if st.rec { C_ERR() } else { settings::fill() });
    c.icon(if st.rec { Icon::Close } else { Icon::Mic }, x + 14, y + 10, if st.rec { 0xFFFFFF } else { ink() });
    c.write(Font::Button, x + 42, y + 12, label, if st.rec { 0xFFFFFF } else { ink() });
    hits.push(Hit { x, y, w: lw, h: 40, a: Action::Tape(Vo::Rec) });
    let message = if st.busy { (t("Un momento…", "One moment…"), C_DIM()) } else { (st.message.0.as_str(), st.message.1) };
    for (i, l) in super::dialogo::wrap(message.0, w - 48).iter().take(2).enumerate() {
        c.write(Font::Small, 24, 156 + i as i32 * 16, l, message.1);
    }
    c.write(Font::Bold, 24, 196, t("Ultime registrazioni (cartella Musica)", "Latest recordings (Music folder)"), C_TEXT());
    if st.list.is_empty() {
        c.text(24, 226, t("Ancora nessuna.", "None yet."), C_DIM());
    }
    for (i, (name, size)) in st.list.iter().enumerate() {
        let y = 222 + i as i32 * 32;
        let on = st.playing.as_deref() == Some(name.as_str());
        c.round_rect(24, y, w - 48, 28, 8, if on { C_CHOSEN() } else { C_SIDE() });
        c.icon(if on { Icon::Close } else { Icon::Play }, 32, y + 4, settings::accent());
        let len = human(*size);
        c.text(60, y + 5, &gfx::fit(Font::Ui, name.trim_end_matches(".wav"), w - 48 - 110), C_TEXT());
        c.write(Font::Small, w - 24 - 12 - width(Font::Small, &len), y + 7, &len, C_DIM());
        hits.push(Hit { x: 24, y, w: w - 48, h: 28, a: Action::Tape(if on { Vo::Quiet } else { Vo::Play(i) }) });
    }
}

impl Gui {
    pub(super) fn voice_opened(&mut self) {
        self.voice.list = files();
        if !audio::mic() {
            self.voice.message = (t("Non trovo un microfono che so usare su questo computer.", "I cannot find a microphone I can use on this computer.").into(), C_WARN());
        }
    }

    pub(super) fn voice_act(&mut self, a: Vo) {
        let now = interrupts::uptime_ms();
        let st = &mut self.voice;
        match a {
            Vo::Rec if st.busy => {}
            Vo::Rec if st.rec => {
                st.rec = false;
                st.busy = true;
                self.jobs.voice = Some(audio::listen(false));
            }
            Vo::Rec if !audio::mic() => st.message = (t("Non trovo un microfono che so usare su questo computer.", "I cannot find a microphone I can use on this computer.").into(), C_WARN()),
            Vo::Rec => {
                audio::play(Vec::new());
                audio::listen(true);
                (st.rec, st.since, st.playing) = (true, now, None);
                st.message = (t("Sto registrando dal microfono. Al massimo venti minuti.", "Recording from the microphone. Twenty minutes at most.").into(), C_DIM());
            }
            Vo::Play(i) if i < st.list.len() && !st.rec && !st.busy => {
                st.busy = true;
                st.playing = Some(st.list[i].0.clone());
                self.jobs.voice_play = Some(format!("{DIR}/{}", st.list[i].0));
            }
            Vo::Play(_) => {}
            Vo::Quiet => {
                audio::play(Vec::new());
                st.playing = None;
            }
        }
        self.stale(Kind::Voice);
    }

    pub(super) fn voice_saved(&mut self, r: Result<String, &'static str>) {
        let st = &mut self.voice;
        st.busy = false;
        st.message = match r {
            Ok(p) => (tf!("Salvata in Musica: {}", "Saved in Music: {}", p.rsplit('/').next().unwrap_or("")), C_OK()),
            Err(e) => (tf!("Non salvata: {}", "Not saved: {}", err(e)), C_ERR()),
        };
        st.list = files();
        self.stale(Kind::Voice);
        if self.files.cwd == DIR && !self.files.searched {
            self.files_refresh();
        }
    }

    pub(super) fn voice_loaded(&mut self, r: Result<Vec<i16>, &'static str>) {
        let st = &mut self.voice;
        st.busy = false;
        match r {
            Ok(v) => audio::play(v),
            Err(e) => {
                st.playing = None;
                st.message = (tf!("Non riesco a farla sentire: {}", "I cannot play it: {}", err(e)), C_ERR());
            }
        }
        self.stale(Kind::Voice);
    }

    /// A ogni giro del desktop: il tempo che corre, il livello, la fine dell'ascolto.
    pub(super) fn voice_tick(&mut self, now: u64) {
        let visible = self.windows[self.index_of(Kind::Voice)].visible;
        let st = &mut self.voice;
        if !st.rec && st.playing.is_none() || now / 100 == st.shown {
            return;
        }
        st.shown = now / 100;
        if st.rec {
            let (_, full, peak) = audio::heard();
            st.level = peak.max(st.level / 2);
            // Chiusa la finestra non si registra di nascosto.
            if full || !visible {
                self.voice_act(Vo::Rec);
            }
        } else if !st.busy && audio::playing() == 0 {
            st.playing = None;
        }
        self.stale(Kind::Voice);
        DIRTY.store(true, Ordering::Release);
    }
}
