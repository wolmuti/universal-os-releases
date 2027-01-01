//! Avanzamento delle installazioni: una finestra sola per .apk, .deb, .AppImage, .dmg e archivi.
//!
//! Gli script (tools/linux/osu-installa, osu-android-servizio) scrivono righe in /dev/progresso, con i
//! campi separati da tabulazioni:
//!   apri   chiave nome tipo file fase|fase|...
//!   nome   chiave nome
//!   fase   chiave numero cosa-dire-di-quella-appena-finita
//!   va     chiave percentuale(-1 se non si sa) testo
//!   fine   chiave testo comando...
//!   errore chiave testo

use super::*;
use crate::gfx::Icon;
use crate::lingua::t;

pub const SIZE: (i32, i32) = (520, 372);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pr {
    Open,
    Hide,
    Stop,
    Show(usize),
}

enum End {
    Done(Vec<String>),
    Failed,
    Stopped,
}

pub struct Inst {
    key: String,
    name: String,
    kind: String,
    file: String,
    /// Gruppo di processi dello script. Zero per Android: li' il lavoro lo fa un servizio.
    group: u32,
    uid: u32,
    steps: Vec<(String, String)>,
    at: usize,
    percent: i32,
    text: String,
    end: Option<End>,
    /// Ultima notizia ricevuta e fine del lavoro.
    news: u64,
}

impl Inst {
    fn running(&self) -> bool {
        self.end.is_none()
    }
}

/// Una riga scritta in /dev/progresso dal processo `group` dell'utente `uid`.
///
/// Chi scrive possiede il blocco del kernel, e il desktop mentre lavora puo' volerlo: se qui si
/// aspettasse il desktop i due si fermerebbero a vicenda (visto il 1/1/2027: computer bloccato durante
/// un'installazione). Percio' la riga si mette in coda e la legge il desktop al prossimo giro.
pub fn told(s: &str, group: u32, uid: u32) {
    let mut q = TOLD.lock();
    if q.len() < 4096 {
        q.push((String::from(s.trim_end_matches('\n')), group, uid));
    }
    drop(q);
    super::DIRTY.store(true, core::sync::atomic::Ordering::Release);
    crate::process::input_event();
}
static TOLD: spin::Mutex<Vec<(String, u32, u32)>> = spin::Mutex::new(Vec::new());
/// Le righe arrivate dall'ultimo giro. Interrupt spenti, desktop gia' preso.
pub(super) fn told_queue(g: &mut Gui) {
    let l = core::mem::take(&mut *TOLD.lock());
    for (s, group, uid) in l {
        let v: Vec<&str> = s.split('\t').collect();
        g.told(&v, group, uid);
    }
}

/// Barra: con la percentuale si riempie, senza scorre un pezzo avanti e indietro.
fn bar(c: &mut Canvas, x: i32, y: i32, w: i32, percent: i32) {
    c.round_rect(x, y, w, 8, 4, C_BORDER());
    if percent >= 0 {
        let n = w * percent.min(100) / 100;
        if n > 0 {
            c.round_rect(x, y, n.max(8), 8, 4, settings::accent());
        }
        return;
    }
    let (n, room) = (w / 4, w - w / 4);
    let k = (interrupts::uptime_ms() / 4 % (2 * room as u64)) as i32;
    c.round_rect(x + if k < room { k } else { 2 * room - k }, y, n, 8, 4, settings::accent());
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, list: &[Inst], shown: usize) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    let Some(i) = list.get(shown) else {
        c.text(24, 30, t("Nessuna installazione in corso.", "No installation in progress."), C_DIM());
        return;
    };
    let icon = match i.kind.as_str() {
        "android" => Icon::Bag,
        "archivio" => Icon::Folder,
        _ => Icon::Gear,
    };
    c.round_rect(24, 20, 56, 56, 13, C_BORDER());
    c.round_rect(25, 21, 54, 54, 12, C_TITLE_ON());
    c.icon(icon, 40, 36, acc);
    c.write(Font::Title, 98, 22, &gfx::fit(Font::Title, &i.name, w - 122), C_TEXT());
    let from = match i.kind.as_str() {
        "android" => tf!("App Android, dal file {}", "Android app, from the file {}", i.file),
        "mac" => tf!("Programma Mac, dal file {}", "Mac program, from the file {}", i.file),
        "windows" => tf!("Programma Windows, dal file {}", "Windows program, from the file {}", i.file),
        "archivio" => tf!("Archivio {}", "Archive {}", i.file),
        _ => tf!("Programma Linux, dal file {}", "Linux program, from the file {}", i.file),
    };
    c.text(98, 52, &gfx::fit(Font::Ui, &from, w - 122), C_DIM());
    let mut y = 100;
    for (n, (label, note)) in i.steps.iter().enumerate() {
        let done = n < i.at || matches!(i.end, Some(End::Done(_)));
        let now = n == i.at && !done;
        let (cx, cy) = (35, y + 9);
        if done {
            // Segno di spunta.
            for k in 0..4 {
                c.fill(cx - 5 + k, cy + k, 2, 2, C_OK());
            }
            for k in 0..8 {
                c.fill(cx - 2 + k, cy + 3 - k, 2, 2, C_OK());
            }
        } else if now {
            let col = match i.end {
                Some(_) => C_ERR(),
                None => acc,
            };
            c.circle(cx * 4, cy * 4, 20, 0, col);
        } else {
            c.circle(cx * 4, cy * 4, 20, 0, C_BORDER());
            c.circle(cx * 4, cy * 4, 14, 0, C_PANEL());
        }
        let right = if now && i.running() && i.percent >= 0 { format!("{}%", i.percent) } else { gfx::fit(Font::Ui, note, 200) };
        let font = if now { Font::Bold } else { Font::Ui };
        let rw = text_width(&right);
        c.write(font, 56, y, &gfx::fit(font, label, w - 100 - rw), if done || now { C_TEXT() } else { C_DIM() });
        c.text(w - 24 - rw, y, &right, if now { acc } else { C_DIM() });
        y += 32;
    }
    y += 10;
    match &i.end {
        None => {
            bar(c, 24, y, w - 48, i.percent);
            c.write(Font::Small, 24, y + 17, &gfx::fit(Font::Small, &i.text, w - 48), C_DIM());
        }
        Some(e) => {
            let col = match e {
                End::Done(_) => C_OK(),
                End::Failed => C_ERR(),
                End::Stopped => C_WARN(),
            };
            // Un punto esclamativo davanti: riuscita, ma c'e' qualcosa da sapere.
            let (s, col) = i.text.strip_prefix('!').map(|s| (s, C_WARN())).unwrap_or((&i.text, col));
            dialogo::paragraphs(c, 24, y - 6, w - 48, s, col);
        }
    }
    let mut right = |c: &mut Canvas, label: &str, a: Pr, main: bool, x: i32| {
        let x = x - text_width(label) - 20;
        button(c, hits, x, h - 44, label, Action::Progress(a), main);
        x - 10
    };
    let mut x = w - 24;
    match &i.end {
        None => {
            x = right(c, t("Continua in secondo piano", "Continue in background"), Pr::Hide, true, x);
            // La finestra resta aperta finche' lo script non ha davvero smesso.
            right(c, t("Annulla", "Cancel"), Pr::Stop, false, x);
        }
        Some(End::Done(cmd)) if !cmd.is_empty() => {
            x = right(c, t("Apri", "Open"), Pr::Open, true, x);
            right(c, t("Chiudi", "Close"), Pr::Hide, false, x);
        }
        Some(_) => {
            right(c, t("Chiudi", "Close"), Pr::Hide, true, x);
        }
    }
    // Piu' installazioni insieme: si passa dall'una all'altra.
    if list.len() > 1 {
        let next = (shown + 1) % list.len();
        button(c, hits, 24, h - 44, &tf!("{} di {}", "{} of {}", shown + 1, list.len()), Action::Progress(Pr::Show(next)), false);
    }
}

impl Gui {
    fn told(&mut self, v: &[&str], group: u32, uid: u32) {
        let now = interrupts::uptime_ms();
        let get = |i: usize| v.get(i).copied().unwrap_or("").trim();
        let key = get(1);
        if key.is_empty() || key.contains(['/', '.']) || self.login.is_some() {
            return;
        }
        if v[0] == "apri" {
            // Lo stesso file aperto di nuovo prende il posto di prima.
            self.inst.retain(|i| i.key != key && (i.running() || now < i.news + 60_000));
            if self.inst.len() > 8 {
                return;
            }
            let steps: Vec<_> = get(5).split('|').take(5).map(|s| (String::from(s), String::new())).collect();
            let group = if get(3) == "android" { 0 } else { group };
            self.inst.push(Inst { key: key.into(), name: get(2).into(), kind: get(3).into(), file: get(4).into(), group, uid, steps, at: 0, percent: -1, text: String::new(), end: None, news: now });
            self.inst_shown = self.inst.len() - 1;
            self.show(Kind::Install);
            return;
        }
        // Solo chi ha cominciato (o l'amministratore, per Android) puo' andare avanti.
        let Some(n) = self.inst.iter().position(|i| i.key == key && i.running() && (uid == 0 || uid == i.uid)) else { return };
        let i = &mut self.inst[n];
        i.news = now;
        match v[0] {
            "nome" => i.name = get(2).into(),
            "fase" => {
                let to = get(2).parse::<usize>().unwrap_or(1).clamp(1, i.steps.len()) - 1;
                if to > i.at {
                    i.steps[to - 1].1 = get(3).into();
                }
                (i.at, i.percent, i.text) = (to, -1, String::new());
            }
            "va" => (i.percent, i.text) = (get(2).parse().unwrap_or(-1), get(3).into()),
            "fine" => {
                (i.at, i.text) = (i.steps.len(), get(2).into());
                i.end = Some(End::Done(v.iter().skip(3).filter(|s| !s.is_empty()).map(|s| String::from(*s)).collect()));
                self.inst_ended(n);
            }
            "errore" => {
                (i.end, i.text) = (Some(End::Failed), get(2).into());
                self.inst_ended(n);
            }
            _ => {}
        }
        self.stale(Kind::Install);
    }

    /// Finita: se la finestra e' chiusa lo dice la barra in alto.
    fn inst_ended(&mut self, n: usize) {
        self.jobs.scan = true;
        let w = self.index_of(Kind::Install);
        let i = &self.inst[n];
        if !self.windows[w].visible {
            self.toast = (if matches!(i.end, Some(End::Done(_))) { i.text.trim_start_matches('!').into() } else { format!("{}: {}", i.name, i.text) }, interrupts::uptime_ms() + 9000);
            if matches!(i.end, Some(End::Failed)) {
                self.inst_shown = n;
                self.show(Kind::Install);
            }
        } else {
            self.inst_shown = n;
        }
    }

    pub(super) fn inst_act(&mut self, a: Pr) {
        let w = self.index_of(Kind::Install);
        match a {
            Pr::Show(n) => self.inst_shown = n,
            Pr::Hide => {
                self.windows[w].visible = false;
                self.sync_focus();
                let now = interrupts::uptime_ms();
                self.inst.retain(|i| i.running() || now < i.news + 1000);
                self.inst_shown = self.inst.len().saturating_sub(1);
            }
            Pr::Open => {
                self.windows[w].visible = false;
                self.sync_focus();
                if let Some(Inst { end: Some(End::Done(cmd)), name, .. }) = self.inst.get(self.inst_shown) {
                    let (cmd, name) = (cmd.clone(), name.clone());
                    // Un archivio estratto si apre in Esplora.
                    if let [a, dir] = &cmd[..] {
                        if a == "osu-esplora" {
                            self.go_to(dir);
                            return self.show(Kind::Files);
                        }
                    }
                    self.open(&name, cmd);
                }
            }
            Pr::Stop => {
                let Some(i) = self.inst.get_mut(self.inst_shown).filter(|i| i.running()) else { return };
                i.end = Some(End::Stopped);
                i.text = t("Installazione annullata: non è rimasto niente sul computer.", "Installation cancelled: nothing was left on the computer.").into();
                i.news = interrupts::uptime_ms();
                self.stops.push((i.key.clone(), i.group));
            }
        }
        self.stale(Kind::Install);
        DIRTY.store(true, Ordering::Release);
    }

    /// Ogni secondo: uno script morto senza dire niente e' un'installazione non riuscita.
    pub(super) fn inst_tick(&mut self) {
        let now = interrupts::uptime_ms();
        // Android si apre mentre installa una sua app, e non deve coprire l'avanzamento.
        let w = self.index_of(Kind::Install);
        if self.inst_front && self.top().is_some_and(|i| self.windows[i].is_app()) {
            self.inst_front = false;
            if self.windows[w].visible && self.inst.iter().any(|i| i.running()) {
                self.raise(w);
                self.sync_focus();
                DIRTY.store(true, Ordering::Release);
            }
        }
        for n in 0..self.inst.len() {
            let i = &self.inst[n];
            if i.running() && i.group != 0 && now > i.news + 3000 && !process::group_alive(i.group) {
                let i = &mut self.inst[n];
                (i.end, i.text) = (Some(End::Failed), t("L'installazione si è fermata prima della fine. Riprova.", "The installation stopped before the end. Try again.").into());
                self.inst_ended(n);
            }
        }
    }

    /// Quello che sta succedendo, per la barra in alto e l'anello attorno a Orbita: testo e percentuale.
    pub(super) fn inst_now(&self) -> Option<(String, i32)> {
        if let Some(i) = self.inst.iter().rev().find(|i| i.running()) {
            let s = if i.kind == "archivio" { tf!("Estraggo {}", "Extracting {}", i.name) } else { tf!("Installo {}", "Installing {}", i.name) };
            // La percentuale di tutta l'installazione: le fasi contano in parti uguali.
            let p = (i.at as i32 * 100 + i.percent.max(0)) / i.steps.len().max(1) as i32;
            return Some((if i.percent >= 0 { format!("{s}: {}%", i.percent) } else { format!("{s}…") }, p));
        }
        let (p, s) = crate::negozio::doing()?;
        Some((format!("Store: {} {p}%", s.trim_end_matches('.')), p as i32))
    }
}

/// Le installazioni annullate: qui i processi si possono fermare, il desktop non e' bloccato.
pub(super) fn stop(l: Vec<(String, u32)>) {
    for (key, group) in l {
        // Lo script Android legge questo segno; gli altri si fermano subito e puliscono da soli.
        crate::smp::with_bkl(|| crate::fs::put_file(&format!("/tmp/.osu-annulla-{key}"), b"1", 0o644));
        if group != 0 {
            process::term_group(group);
        }
    }
}
