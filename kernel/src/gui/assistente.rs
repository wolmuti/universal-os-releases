//! La finestra Wolmuti AI: si scrive una richiesta o si racconta un problema. L'AI capisce, il sistema
//! controlla, e niente parte senza un pulsante premuto da chi usa il computer. Alla fine un problema
//! diventa un feedback con la soluzione, da rileggere prima di mandarlo.

use super::*;
use crate::diagnosi::{self, Fix, Found, Row};
use crate::gfx::Icon;
use crate::ia::Answer;
use crate::lingua::t;
use crate::servizi::{self, Job};
use crate::subito::{self, Now, Page, Source};
use super::orbita::Run;

pub const SIZE: (i32, i32) = (480, 620);
const LEFT: i32 = 20;
/// Riga in fondo con la casella.
const FOOT: i32 = 148;
/// Quante righe dell'uscita di un comando stanno nella risposta.
const OUTPUT: usize = 14;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum As {
    Field,
    Send,
    Stop,
    /// Una conversazione nuova.
    New,
    /// Un esempio: finisce nella casella.
    Example(usize),
    /// L'inizio di una richiesta, da completare.
    Begin(usize),
    /// Un pulsante dell'ultima risposta.
    Do(usize),
    /// Scegliere il modello.
    Model,
}

#[derive(Clone)]
enum Deed {
    Run(String),
    Cancel,
    Look(usize),
    Fix(Fix, String),
    Solved(bool),
    Report,
    Fetch,
    Terminal,
    /// Apre un programma, un file o una cartella.
    Open(Run, String),
    /// Una richiesta gia' capita: serve anche per tornare indietro.
    Now(Now),
    Manual(String),
    Copy(String),
    /// Mostra un'altra risposta del manuale.
    Page(Page),
    /// Il manuale non basta: ci pensa il modello.
    Think(String),
    /// Il modello piu' capace: scaricarlo, usarlo (o tornare al piccolo), toglierlo.
    FetchBig,
    UseBig(bool),
    DropBig,
}

#[derive(Default)]
struct Reply {
    /// Il paragrafo del manuale da cui viene.
    title: String,
    rows: Vec<Row>,
    say: String,
    /// Il comando, e poi la sua uscita.
    code: String,
    output: Vec<String>,
    buttons: Vec<(String, Deed)>,
    note: &'static str,
}

enum Entry {
    Me(String),
    It(Reply),
}

/// Il problema di cui si sta parlando.
struct Case {
    kind: usize,
    words: String,
    rows: Vec<Row>,
    notes: Vec<String>,
    tech: String,
}

pub struct State {
    text: String,
    last: String,
    log: Vec<Entry>,
    /// Che cosa si sta facendo, e da quando.
    busy: Option<(String, u64)>,
    /// Si puo' interrompere: il modello sta pensando, o si scarica.
    stoppable: bool,
    /// Quanto si e' risaliti dal fondo, e quanto si puo'.
    up: i32,
    room: i32,
    case: Option<Case>,
    here: bool,
    /// MB da scaricare, se il modello manca.
    missing: Option<u64>,
    fetching: bool,
    /// Avanzamento della copia, da 0 a 100.
    part: Option<u32>,
    pub seen: u64,
}

fn examples() -> [&'static str; 4] {
    [
        t("metti il tema chiaro", "switch to the light theme"), t("come si stampa un documento?", "how do I print a document?"),
        t("quanto fa il 22% di 1500?", "what is 22% of 1500?"), t("non sento più la musica", "I can't hear the music"),
    ]
}

/// Le frasi da completare: etichetta e inizio della richiesta.
fn begins() -> [(&'static str, &'static str); 4] {
    [
        (t("Riassumi", "Summarize"), t("riassumi il testo copiato", "summarize the copied text")), (t("Traduci in inglese", "Translate"), t("traduci in inglese il testo copiato", "translate the copied text into English")),
        (t("Trova un file", "Find a file"), t("trova il file ", "find the file ")),
        (t("Come si fa", "How to"), t("come si ", "how do I ")),
    ]
}

impl State {
    pub const fn new() -> State {
        State { text: String::new(), last: String::new(), log: Vec::new(), busy: None, stoppable: false, up: 0, room: 0, case: None, here: true, missing: None, fetching: false, part: None, seen: 0 }
    }
    pub fn waiting(&self) -> bool {
        self.busy.is_some()
    }
    fn say(&mut self, r: Reply) {
        self.busy = None;
        self.part = None;
        self.up = 0;
        self.log.push(Entry::It(r));
        if self.log.len() > 60 {
            self.log.remove(0);
        }
    }
    fn wait(&mut self, s: &str, stoppable: bool) {
        self.busy = Some((s.into(), interrupts::uptime_ms()));
        self.stoppable = stoppable;
        self.up = 0;
    }
}

/// I problemi tra cui scegliere, quando l'AI non c'e' o non ha capito.
fn choices() -> Vec<(String, Deed)> {
    (0..diagnosi::NAMES.len()).map(|i| (diagnosi::title(i).into(), Deed::Look(i))).collect()
}

/// Pulsanti in fila, che vanno a capo; restituisce la riga dopo.
fn buttons(c: &mut Canvas, hits: &mut Vec<Hit>, x0: i32, mut y: i32, w: i32, l: &[(String, Action, bool)]) -> i32 {
    let mut x = x0;
    for (s, a, first) in l {
        let bw = button_width(s);
        if x > x0 && x + bw > x0 + w {
            (x, y) = (x0, y + 32);
        }
        button(c, hits, x, y, s, *a, *first);
        x += bw + 8;
    }
    y + 26
}

/// Disegna una risposta da `y` e dice dove finisce.
fn reply(c: &mut Canvas, hits: &mut Vec<Hit>, y0: i32, w: i32, r: &Reply, live: bool) -> i32 {
    let (x, iw) = (LEFT + 14, w - 28);
    let mut y = y0 + 10;
    c.write(Font::Small, x, y, "Wolmuti AI", settings::accent());
    y += 20;
    for r in &r.rows {
        c.write(Font::Bold, x + 2, y, if r.good { "✓" } else { "!" }, if r.good { C_OK() } else { C_WARN() });
        for l in dialogo::wrap(&r.text, iw - 24) {
            c.text(x + 22, y, &l, C_TEXT());
            y += 20;
        }
    }
    if !r.rows.is_empty() && !r.say.is_empty() {
        y += 4;
    }
    if !r.title.is_empty() {
        c.write(Font::Bold, x, y, &r.title, C_TEXT());
        y += 22;
    }
    if !r.say.is_empty() {
        for l in dialogo::wrap(&r.say, iw) {
            c.text(x, y, &l, C_TEXT());
            y += 19;
        }
    }
    if !r.code.is_empty() || !r.output.is_empty() {
        y += 4;
        let n = r.output.len() as i32 + !r.code.is_empty() as i32;
        c.round_rect(x, y, iw, n * 18 + 12, 6, C_FIELD());
        let mut ly = y + 6;
        let fit = (iw / 8 - 3).max(10) as usize;
        for (i, l) in core::iter::once(&r.code).filter(|c| !c.is_empty()).chain(&r.output).enumerate() {
            let l: String = l.chars().take(fit).collect();
            c.mono(x + 10, ly, &l, if i == 0 && !r.code.is_empty() { C_TEXT() } else { C_PRE() });
            ly += 18;
        }
        y += n * 18 + 16;
    }
    if live && !r.buttons.is_empty() {
        // Un elenco di problemi non ha una scelta principale.
        let list = matches!(r.buttons[0].1, Deed::Look(_));
        let l: Vec<_> = r.buttons.iter().enumerate().map(|(i, b)| (b.0.clone(), Action::Assistant(As::Do(i)), i == 0 && !list)).collect();
        y = buttons(c, hits, x, y + 6, iw, &l) + 4;
        if !r.note.is_empty() {
            // L'avviso va a capo: in certe lingue e' piu' largo del riquadro.
            for l in dialogo::wrap(r.note, iw + 40) {
                c.write(Font::Small, x, y + 2, &l, C_DIM());
                y += 17;
            }
        }
    }
    y + 8
}

fn entry(c: &mut Canvas, hits: &mut Vec<Hit>, y: i32, e: &Entry, live: bool) -> i32 {
    let w = c.w as i32;
    match e {
        Entry::Me(s) => {
            let l = dialogo::wrap(s, w * 6 / 10);
            let bw = l.iter().map(|l| text_width(l.trim_end())).max().unwrap_or(0) + 26;
            let h = l.len() as i32 * 19 + 14;
            c.round_rect(w - LEFT - bw, y, bw, h, 10, settings::fill());
            for (i, l) in l.iter().enumerate() {
                c.text(w - LEFT - bw + 13, y + 7 + i as i32 * 19, l, ink());
            }
            y + h
        }
        Entry::It(r) => {
            // Prima si misura, poi si disegna sopra al riquadro.
            let bw = w - 2 * LEFT - 60;
            let clip = core::mem::replace(&mut c.clip, (0, 0, 0, 0));
            let end = reply(c, &mut Vec::new(), y, bw, r, live);
            c.clip = clip;
            c.round_rect(LEFT, y, bw, end - y, 10, C_BORDER());
            c.round_rect(LEFT + 1, y + 1, bw - 2, end - y - 2, 9, C_SIDE());
            reply(c, hits, y, bw, r, live)
        }
    }
}

fn hello(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    let (w, x) = (c.w as i32, LEFT + 4);
    c.icon(Icon::Spark, x, 20, settings::accent());
    c.write(Font::Title, x + 34, 18, t("Che cosa ti serve?", "What do you need?"), C_TEXT());
    let mut y = 56;
    let para = |c: &mut Canvas, y: &mut i32, s: &str, col: u32| {
        for l in dialogo::wrap(s, w - 2 * x) {
            c.text(x, *y, &l, col);
            *y += 19;
        }
    };
    para(c, &mut y, t("Scrivi una richiesta o racconta un problema. Apro programmi e cambio volume e tema subito; per tutto il resto aspetto il tuo pulsante.", "Write a request or describe a problem. Everything runs on this computer, without the Internet. I open programs and change volume and theme at once; for everything else I wait for your button."), C_DIM());
    y += 12;
    c.write(Font::Bold, x, y, t("Per esempio", "For example"), settings::accent());
    y += 24;
    for (i, e) in examples().iter().enumerate() {
        c.round_rect(x, y, w - 2 * x, 32, 8, C_SIDE());
        c.text(x + 12, y + 8, e, C_TEXT());
        hits.push(Hit { x, y, w: w - 2 * x, h: 32, a: Action::Assistant(As::Example(i)) });
        y += 38;
    }
    y += 8;
    if !st.here {
        match st.missing {
            Some(mb) => {
                para(c, &mut y, &tf!("Per le altre richieste mi serve il modello, che non è ancora su questo disco: {} MB, una volta sola.", "For other requests I need the model, which is not on this disk yet: {} MB, only once.", mb), C_TEXT());
                y = buttons(c, hits, x, y + 6, w, &[(t("Scarica Wolmuti AI", "Download Wolmuti AI").into(), Action::Assistant(As::Do(0)), true)]) + 14;
            }
            None => {
                para(c, &mut y, if cfg!(target_arch = "aarch64") { t("Sui computer ARM64 il modello non c'è ancora: capisco solo le richieste più comuni.", "On ARM64 computers the model is not available yet: I understand only the most common requests.") } else { t("Su questa ISO il modello non c'è: capisco solo le richieste più comuni.", "This ISO does not have the model: I understand only the most common requests.") }, C_TEXT());
                y += 10;
            }
        }
    }
    c.write(Font::Bold, x, y, t("Oppure scegli che cosa non va", "Or choose what is wrong"), settings::accent());
    let l: Vec<_> = choices().into_iter().enumerate().map(|(i, b)| (b.0, Action::Assistant(As::Do(i + 1)), false)).collect();
    let y = buttons(c, hits, x, y + 24, w - 2 * x, &l);
    if st.here {
        let s = t("Modello più capace…", "More capable model…");
        c.write(Font::Small, x, y + 10, s, settings::accent());
        hits.push(Hit { x: x - 4, y: y + 4, w: gfx::width(Font::Small, s) + 8, h: 26, a: Action::Assistant(As::Model) });
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &mut State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let bottom = h - FOOT;
    if st.log.is_empty() && st.busy.is_none() {
        hello(c, hits, st);
    } else {
        // Dal fondo: l'ultima risposta si vede sempre intera, se ci sta.
        let clip = core::mem::replace(&mut c.clip, (0, 0, 0, 0));
        let n = st.log.len();
        let mut tops = Vec::with_capacity(n);
        let mut y = 14;
        for (i, e) in st.log.iter().enumerate() {
            tops.push(y);
            y = entry(c, &mut Vec::new(), y, e, i + 1 == n && st.busy.is_none()) + 10;
        }
        if st.busy.is_some() {
            y += 36;
        }
        st.room = (y - bottom).max(0);
        st.up = st.up.clamp(0, st.room);
        let shift = st.up - st.room;
        c.clip = (clip.0, clip.1, clip.2, clip.3.min(bottom));
        for (i, e) in st.log.iter().enumerate() {
            let next = tops.get(i + 1).copied().unwrap_or(y) + shift;
            if next > 0 && tops[i] + shift < bottom {
                entry(c, hits, tops[i] + shift, e, i + 1 == n && st.busy.is_none());
            }
        }
        if let Some((s, since)) = &st.busy {
            let now = interrupts::uptime_ms();
            let by = y - 30 + shift;
            for i in 0..3 {
                let on = (now / 300 + 3 - i) % 3 == 0;
                c.circle((LEFT + 8 + i as i32 * 12) * 4, (by + 9) * 4, 4 * 4, 0, if on { settings::accent() } else { C_BORDER() });
            }
            let secs = (now - since) / 1000;
            let s = if secs >= 3 && st.part.is_none() { format!("{s}  {secs} s") } else { s.clone() };
            c.text(LEFT + 48, by, &gfx::fit(Font::Ui, &s, w - 220), C_DIM());
        }
        c.clip = clip;
        // I pulsanti risaliti sotto la casella non si devono poter premere.
        hits.retain(|b| b.y < bottom);
        if st.room > 0 {
            let track = bottom - 12;
            let bar = (track * bottom / (bottom + st.room)).max(24);
            c.round_rect(w - 9, 6 + (track - bar) * (st.room - st.up) / st.room, 4, bar, 2, C_BORDER());
        }
    }
    c.fill(0, bottom, w, FOOT, C_PANEL());
    c.fill(0, bottom, w, 1, C_BORDER());
    if let Some(p) = st.part {
        c.fill(0, bottom - 2, w * p as i32 / 100, 3, settings::accent());
    }
    let stop = st.busy.is_some() && st.stoppable;
    let mut x = LEFT;
    for (i, b) in begins().iter().enumerate() {
        let bw = button_width(b.0);
        if x + bw > w - LEFT {
            break;
        }
        button(c, hits, x, bottom + 10, b.0, Action::Assistant(As::Begin(i)), false);
        x += bw + 6;
    }
    // La casella: una pillola con il pulsante tondo dentro, a destra.
    let (y, fw) = (bottom + 46, w - 2 * LEFT);
    c.round_rect(LEFT, y, fw, 38, 19, settings::accent());
    c.round_rect(LEFT + 1, y + 1, fw - 2, 36, 18, C_SIDE());
    let e = if st.text.is_empty() {
        c.text(LEFT + 18, y + 11, t("Scrivi una richiesta o un problema", "Write a request or a problem"), C_DIM());
        0
    } else {
        c.text(LEFT + 16, y + 11, gfx::fit_tail(&st.text, fw - 72), C_TEXT())
    };
    c.fill(LEFT + 16 + e, y + 10, 1, 18, C_TEXT());
    hits.push(Hit { x: LEFT, y, w: fw - 42, h: 38, a: Action::Assistant(As::Field) });
    let (cx, cy) = (w - LEFT - 19, y + 19);
    c.circle(cx * 4, cy * 4, 15 * 4, 0, settings::fill());
    if stop {
        c.round_rect(cx - 5, cy - 5, 10, 10, 2, ink());
    } else {
        c.fill(cx - 1, cy - 5, 2, 12, ink());
        for i in 0..5 {
            c.fill(cx - 1 - i, cy - 6 + i, 2, 2, ink());
            c.fill(cx - 1 + i, cy - 6 + i, 2, 2, ink());
        }
    }
    hits.push(Hit { x: cx - 19, y, w: 38, h: 38, a: Action::Assistant(if stop { As::Stop } else { As::Send }) });
    // L'avviso sull'intelligenza artificiale si vede sempre, accanto alla casella.
    let (mut line, mut y) = (String::new(), bottom + 91);
    let notice = t("Stai scrivendo a un'intelligenza artificiale. Può sbagliare: controlla la proposta prima di confermare. Quello che scrivi resta sul tuo computer.",
        "You are writing to an artificial intelligence. It can be wrong: check the proposal before confirming. What you write stays on your computer.");
    for word in notice.split_inclusive(' ').chain(core::iter::once("")) {
        if word.is_empty() || width(Font::Small, &line) + width(Font::Small, word.trim_end()) > w - 2 * LEFT {
            c.write(Font::Small, LEFT, y, line.trim_end(), C_DIM());
            line.clear();
            y += 17;
        }
        line.push_str(word);
    }
}

impl Gui {
    pub(super) fn assistant_toggle(&mut self) {
        let i = self.index_of(Kind::Assistant);
        self.dismiss();
        if self.top() == Some(i) {
            self.windows[i].visible = false;
            self.sync_focus();
        } else {
            self.show(Kind::Assistant);
        }
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn assistant_state(&mut self, here: bool, missing: Option<u64>) {
        // Su ARM64 il programma del modello non c'è ancora (il calcolo è scritto per i processori Intel/AMD): non offrire il download.
        let missing = if cfg!(target_arch = "aarch64") { None } else { missing };
        (self.assistant.here, self.assistant.missing) = (here, missing);
        self.stale(Kind::Assistant);
    }

    pub(super) fn assistant_scroll(&mut self, n: i32) {
        let a = &mut self.assistant;
        a.up = (a.up + n).clamp(0, a.room);
        self.stale(Kind::Assistant);
    }

    fn assistant_send(&mut self) {
        let a = &mut self.assistant;
        let s = String::from(a.text.trim());
        if s.is_empty() || a.busy.is_some() {
            return;
        }
        a.text.clear();
        a.last = s.clone();
        a.log.push(Entry::Me(s.clone()));
        // Le parole servono solo se poi si prepara una segnalazione, e li' si rileggono.
        a.case = Some(Case { kind: diagnosi::OTHER, words: s.clone(), rows: Vec::new(), notes: Vec::new(), tech: String::new() });
        // Prima quello che si capisce senza modello: e' immediato e non consuma.
        let files: Vec<&str> = self.orbita.files.iter().map(|f| f.0.rsplit('/').next().unwrap_or("")).collect();
        let programs: Vec<&str> = self.orbita.all.iter().map(|i| i.name.as_str()).collect();
        if let Some(n) = subito::understand(&s, crate::lingua::code() as usize, &programs, &files) {
            return self.assistant_now(n);
        }
        let how = subito::question(&s, crate::lingua::code() as usize);
        if how && self.assistant_manual(&s, true) || !self.assistant.here && self.assistant_manual(&s, false) {
            return;
        }
        let a = &mut self.assistant;
        if !a.here {
            let say = if a.missing.is_some() { t("Senza il modello capisco solo le richieste più comuni, e questa no. Scegli che cosa non va, oppure scaricalo.", "Without the model I understand only the most common requests, and not this one. Choose what is wrong, or download it.") } else { if cfg!(target_arch = "aarch64") { t("Sui computer ARM64 il modello non c'è ancora: capisco solo le richieste più comuni, e questa no. Scegli che cosa non va.", "On ARM64 computers the model is not available yet: I understand only the most common requests, and not this one. Choose what is wrong.") } else { t("Su questa ISO il modello non c'è: capisco solo le richieste più comuni, e questa no. Scegli che cosa non va.", "This ISO does not have the model: I understand only the most common requests, and not this one. Choose what is wrong.") } };
            let mut b = choices();
            if a.missing.is_some() {
                b.push((t("Scarica Wolmuti AI", "Download Wolmuti AI").into(), Deed::Fetch));
            }
            a.say(Reply { say: say.into(), buttons: b, ..Default::default() });
        } else {
            a.wait(t("Leggo la richiesta…", "Reading the request…"), true);
            servizi::push(Job::Ask(s));
        }
    }

    pub(super) fn assistant_act(&mut self, a: As) {
        let st = &mut self.assistant;
        match a {
            As::Field => {}
            As::Send => self.assistant_send(),
            As::Example(i) => st.text = examples()[i].into(),
            As::Begin(i) => st.text = begins()[i].1.into(),
            As::Stop if st.fetching => crate::ia::stop_fetch(),
            As::Stop => crate::shell::stop(true),
            As::New if st.busy.is_some() => {}
            As::New => {
                st.log.clear();
                st.text.clear();
                st.last.clear();
                st.case = None;
                st.up = 0;
            }
            As::Model if st.busy.is_some() => {}
            As::Model => return self.assistant_do(t("Modello più capace", "More capable model").into(), Deed::Now(Now::Model)),
            As::Do(_) if st.busy.is_some() => {}
            As::Do(i) => {
                let deed = match st.log.last() {
                    Some(Entry::It(r)) => r.buttons.get(i).cloned(),
                    // Nella schermata iniziale il primo e' "Scarica".
                    None if i == 0 => Some((String::new(), Deed::Fetch)),
                    None => choices().get(i - 1).cloned(),
                    _ => None,
                };
                if let Some((label, d)) = deed {
                    self.assistant_do(label, d);
                }
            }
        }
        self.stale(Kind::Assistant);
        DIRTY.store(true, Ordering::Release);
    }

    fn assistant_do(&mut self, label: String, d: Deed) {
        let st = &mut self.assistant;
        // La scelta resta scritta nella conversazione; i pulsanti vecchi spariscono.
        if !label.is_empty() {
            st.log.push(Entry::Me(label));
        }
        match d {
            Deed::Run(c) => {
                let mut w = c.splitn(2, ' ');
                if crate::comandi::canonical(w.next().unwrap_or("")) == Some("cd") {
                    // Qui non c'e' una cartella corrente: si apre in Esplora.
                    let p = crate::comandi::absolute("/dati", w.next().unwrap_or("").trim_matches('"'));
                    st.say(Reply { say: t("L'ho aperta in Esplora.", "I opened it in Files.").into(), ..Default::default() });
                    return self.open_at(&p);
                }
                st.wait(t("Eseguo…", "Running…"), false);
                *crate::shell::ASKED.lock() = Some(c);
            }
            Deed::Cancel => st.say(Reply { say: t("Va bene, non ho fatto niente.", "All right, I did nothing.").into(), ..Default::default() }),
            Deed::Look(i) => {
                st.wait(t("Controllo il sistema…", "Checking the system…"), false);
                servizi::push(Job::Look(i));
            }
            Deed::Fix(f, note) => {
                let kind = st.case.as_ref().map_or(diagnosi::OTHER, |c| c.kind);
                if let (Some(c), false) = (&mut st.case, note.is_empty()) {
                    c.notes.push(note);
                }
                if let Fix::Open(k) = f {
                    // Il resto lo fa la persona in quella finestra: qui si aspetta che torni.
                    let mut b: Vec<(String, Deed)> = alloc::vec![(t("Controlla di nuovo", "Check again").into(), Deed::Look(kind))];
                    b.extend(solved());
                    b.rotate_left(1);
                    st.say(Reply { say: t("Ho aperto la finestra. Quando hai fatto torna qui: è risolto?", "I opened the window. When you are done come back here: is it solved?").into(), buttons: b, ..Default::default() });
                    return if k == Kind::Net { self.toggle_net() } else { self.show(k) };
                }
                if matches!(f, Fix::Update) {
                    self.show(Kind::Update);
                }
                self.assistant.wait(t("Ci provo…", "Trying…"), false);
                servizi::push(Job::Fix(kind, f));
            }
            Deed::Solved(true) => {
                st.say(Reply { say: t("Bene! Ho preparato il feedback con il problema e la soluzione: rileggilo e premi Invia, se vuoi mandarlo.", "Good! I prepared the feedback with the problem and the solution: read it and press Send, if you want to send it.").into(), ..Default::default() });
                self.assistant_report(true);
            }
            Deed::Solved(false) => {
                let mut b: Vec<(String, Deed)> = alloc::vec![(t("Prepara la segnalazione", "Prepare the report").into(), Deed::Report)];
                if let Some(c) = &st.case {
                    b.push((t("Controlla di nuovo", "Check again").into(), Deed::Look(c.kind)));
                }
                st.say(Reply { say: t("Mi dispiace, da sola non ci riesco. Posso preparare una segnalazione per wolmuti con i controlli fatti: la rileggi prima di mandarla.", "I am sorry, I cannot solve it by myself. I can prepare a report for wolmuti with the checks made: you read it before sending.").into(), buttons: b, ..Default::default() });
            }
            Deed::Report => {
                st.say(Reply { say: t("La segnalazione è pronta: rileggila e premi Invia, se vuoi mandarla.", "The report is ready: read it and press Send, if you want to send it.").into(), ..Default::default() });
                self.assistant_report(false);
            }
            Deed::Fetch => {
                st.wait(t("Preparo il download…", "Preparing the download…"), true);
                (st.fetching, st.part) = (true, Some(0));
                self.jobs.fetch = true;
            }
            Deed::FetchBig => {
                st.wait(t("Preparo il download…", "Preparing the download…"), true);
                (st.fetching, st.part) = (true, Some(0));
                self.jobs.fetch_big = true;
            }
            Deed::UseBig(on) => {
                let r = crate::ia::set_big(on);
                st.say(match r {
                    Ok(()) if on => Reply { say: t("Da ora uso il modello più capace. La prima richiesta in ogni lingua richiede circa un minuto, poi va spedito.", "From now on I use the more capable model. The first request in each language takes about a minute, then it is quick.").into(), ..Default::default() },
                    Ok(()) => Reply { say: t("Da ora uso il modello piccolo.", "From now on I use the small model.").into(), ..Default::default() },
                    Err(e) => Reply { rows: alloc::vec![Row { good: false, text: err(e) }], ..Default::default() },
                });
            }
            Deed::DropBig => {
                let r = crate::ia::drop_big();
                st.say(match r {
                    Ok(()) => Reply { say: t("Ho tolto dal disco il modello più capace. Resta quello piccolo.", "I removed the more capable model from the disk. The small one stays.").into(), ..Default::default() },
                    Err(e) => Reply { rows: alloc::vec![Row { good: false, text: err(e) }], ..Default::default() },
                });
            }
            Deed::Terminal => self.show(Kind::Terminal),
            Deed::Open(r, name) => {
                st.say(Reply { say: tf!("Apro {}.", "Opening {}.", name), ..Default::default() });
                self.run_item(r, &name);
            }
            Deed::Now(n) => self.assistant_now(n),
            Deed::Manual(url) => {
                st.say(Reply { say: t("L'ho aperto nel Navigatore.", "I opened it in the Navigator.").into(), ..Default::default() });
                self.browser.pending = Some((url, true));
                self.show(Kind::Browser);
            }
            Deed::Copy(s) => {
                crate::ospite::copy(&s);
                st.say(Reply { say: t("Copiato: incollalo dove vuoi con Ctrl+V.", "Copied: paste it wherever you like with Ctrl+V.").into(), ..Default::default() });
            }
            Deed::Page(p) => self.assistant_page(p, Vec::new()),
            Deed::Think(s) => {
                st.wait(t("Leggo la richiesta…", "Reading the request…"), true);
                servizi::push(Job::Ask(s));
            }
        }
    }

    /// Fa subito quello che si puo' rifare al contrario con un pulsante; il resto lo propone.
    fn assistant_now(&mut self, n: Now) {
        let back = |n: Now| alloc::vec![(String::from(t("Annulla la modifica", "Undo")), Deed::Now(n))];
        let done = |say: String, back: Vec<(String, Deed)>| Reply { rows: alloc::vec![Row { good: true, text: say }], buttons: back, ..Default::default() };
        let r = match n {
            Now::Open(l) => {
                let l: Vec<_> = l.into_iter().filter_map(|i| self.orbita.all.get(i).cloned()).collect();
                return self.assistant_choose(l.into_iter().map(|i| (i.name, i.run)).collect());
            }
            Now::Files(l) => {
                let l: Vec<_> = l.into_iter().filter_map(|i| self.orbita.files.get(i).cloned()).collect();
                return self.assistant_choose(l.into_iter().map(|(p, dir)| (p.rsplit('/').next().unwrap_or("").into(), Run::Path(p, dir))).collect());
            }
            Now::Folder(p) => {
                self.assistant.say(Reply { say: t("L'ho aperta in Esplora.", "I opened it in Files.").into(), ..Default::default() });
                return self.open_at(p);
            }
            Now::Section(i) => {
                self.assistant.say(Reply { say: t("Ho aperto il Pannello di controllo.", "I opened the Control panel.").into(), ..Default::default() });
                self.show(Kind::Panel);
                self.panel_section(i);
                return self.stale(Kind::Panel);
            }
            Now::Theme(l) => {
                let old = settings::light();
                if old != l {
                    self.act(Action::Theme(l));
                }
                done(if l { t("Tema chiaro.", "Light theme.") } else { t("Tema scuro.", "Dark theme.") }.into(), if old != l { back(Now::Theme(old)) } else { Vec::new() })
            }
            Now::Accent(i) => {
                let old = SETTINGS.lock().accent;
                self.act(Action::Accent(i));
                let c = settings::ACCENTS[i % settings::ACCENTS.len()];
                done(tf!("Colore: {}.", "Colour: {}.", t(c.0, c.1).to_lowercase()), back(Now::Accent(old)))
            }
            Now::Volume(v, by) => {
                let old = SETTINGS.lock().volume as i32;
                let v = (if by { old + v } else { v }).clamp(0, 100);
                SETTINGS.lock().volume = v as u32;
                crate::audio::VOLUME.store(v as u32, Ordering::Relaxed);
                self.save_settings();
                self.stale(Kind::Panel);
                done(tf!("Volume al {}%.", "Volume at {}%.", v), if v != old { back(Now::Volume(old, false)) } else { Vec::new() })
            }
            Now::Light(v, by) => match crate::energia::light() {
                Some(old) => {
                    let v = (if by { old as i32 + v } else { v }).clamp(5, 100);
                    crate::energia::set_light(v as u32);
                    self.save_settings();
                    done(tf!("Luminosità al {}%.", "Brightness at {}%.", v), if v != old as i32 { back(Now::Light(old as i32, false)) } else { Vec::new() })
                }
                None => Reply { say: t("Su questo computer la luce dello schermo non si regola da qui: usa i tasti del monitor.", "On this computer the screen brightness cannot be set from here: use the buttons of the monitor.").into(), ..Default::default() },
            },
            Now::Sum(s) => match calcola::compute(&s) {
                Ok(v) => Reply { say: format!("{} = {v}", s.replace('*', " × ").replace('/', " : ").replace('+', " + ").replace(" : 100 × ", "% × ")), ..Default::default() },
                Err(e) => Reply { rows: alloc::vec![Row { good: false, text: String::from(e) }], ..Default::default() },
            },
            Now::Clock => {
                let d = crate::time::now_local();
                Reply { say: tf!("Sono le {}:{:02}.", "It is {}:{:02}.", d.hour, d.minute), ..Default::default() }
            }
            Now::Day => Reply { say: tf!("Oggi è {}.", "Today is {}.", orbita::day()), ..Default::default() },
            Now::Text(job, from) => return self.assistant_write(job as usize, from),
            Now::Inside(words) => {
                self.open_at("/dati");
                crate::cerca::start("/dati", &words);
                self.files.message = (tf!("Cerco '{}'…", "Searching for '{}'…", words), C_DIM());
                self.stale(Kind::Files);
                Reply { say: tf!("Cerco «{}» nei nomi e dentro i file di testo di Dati: i risultati arrivano in Esplora. Guardo solo i testi semplici, non dentro documenti di Office o PDF.", "I am searching for “{}” in the names and inside the text files of Data: the results appear in Files. I only look at plain text, not inside Office documents or PDFs.", words), ..Default::default() }
            }
            Now::Setting(section, it, en) => {
                match section {
                    Some(i) => {
                        self.show(Kind::Panel);
                        self.panel_section(i);
                        self.stale(Kind::Panel);
                    }
                    None => self.show(Kind::Custom),
                }
                self.assistant.say(Reply { say: tf!("Si trova qui: {}. L'ho aperto.", "It is here: {}. I opened it.", t(it, en)), ..Default::default() });
                return;
            }
            Now::Model => {
                let (here, on) = (crate::ia::big_here(), crate::ia::big());
                let mut r = Reply { say: String::from(t("Il modello più capace capisce meglio le richieste e traduce anche in italiano, francese, portoghese e spagnolo. Pesa 2 GB, usa 2,8 GB di memoria mentre lavora (serve un computer con almeno 6 GB) ed è più lento. Quello piccolo resta sempre sul disco.", "The more capable model understands requests better and also translates into Italian, French, Portuguese and Spanish. It takes 2 GB, uses 2.8 GB of memory while working (the computer needs at least 6 GB) and is slower. The small one always stays on the disk.")), ..Default::default() };
                if !self.assistant.here {
                    r.rows.push(Row { good: false, text: t("Prima serve Wolmuti AI con il modello piccolo.", "Wolmuti AI with the small model is needed first.").into() });
                } else if here {
                    r.rows.push(Row { good: true, text: if on { t("In uso: il modello più capace.", "In use: the more capable model.").into() } else { t("In uso: il modello piccolo.", "In use: the small model.").into() } });
                    r.buttons.push(if on { (t("Usa il modello piccolo", "Use the small model").into(), Deed::UseBig(false)) } else { (t("Usa il modello più capace", "Use the more capable model").into(), Deed::UseBig(true)) });
                    r.buttons.push((t("Toglilo dal disco", "Remove it from the disk").into(), Deed::DropBig));
                } else {
                    r.buttons.push((tf!("Scaricalo ({} MB)", "Download it ({} MB)", crate::ia::big_mb()), Deed::FetchBig));
                }
                r
            }
            Now::Command(it, en) => return self.assistant_answer(Ok(Answer::Command(crate::lingua::two(it, en).into(), crate::comandi::summary(it).unwrap_or("")))),
            Now::Problem(i) => {
                self.assistant.wait(t("Controllo il sistema…", "Checking the system…"), false);
                return servizi::push(Job::Look(i));
            }
        };
        self.assistant.say(r);
    }

    /// Riassume o traduce: il testo si legge soltanto, e il risultato va copiato da chi lo vuole.
    fn assistant_write(&mut self, job: usize, from: Source) {
        let no = |s: &str| Reply { say: s.into(), ..Default::default() };
        // Verso le altre lingue il modello piccolo sbaglia troppo.
        if job >= 2 && self.assistant.here && !crate::ia::big() {
            let mut r = no(t("In questa lingua traduco solo con il modello più capace: quello piccolo sbaglia troppo. In inglese traduco anche adesso.", "I translate into this language only with the more capable model: the small one makes too many mistakes. I can translate into English right now."));
            r.buttons.push((t("Modello più capace", "More capable model").into(), Deed::Now(Now::Model)));
            return self.assistant.say(r);
        }
        if !self.assistant.here {
            let mut r = no(t("Per riassumere e tradurre serve il modello, che su questo computer non c'è ancora.", "Summarizing and translating need the model, which is not on this computer yet."));
            if self.assistant.missing.is_some() {
                r.buttons.push((t("Scarica Wolmuti AI", "Download Wolmuti AI").into(), Deed::Fetch));
            }
            return self.assistant.say(r);
        }
        let text = match from {
            Source::Words(s) => s,
            Source::Clipboard => crate::ospite::clipboard(),
            Source::File(i) => {
                let p = self.orbita.files.get(i).map(|f| f.0.clone()).unwrap_or_default();
                match vfs::with(|v| v.read(&p)).map(String::from_utf8) {
                    Ok(Ok(s)) if !s.contains('\0') => s,
                    _ => return self.assistant.say(no(t("Di un file so leggere solo il testo semplice (.txt). Dagli altri programmi copia il testo con Ctrl+C e chiedimi di riassumere il testo copiato.", "From a file I can read only plain text (.txt). In other programs copy the text with Ctrl+C and ask me to summarize the copied text."))),
                }
            }
        };
        let text = text.trim();
        if text.chars().count() < 20 {
            return self.assistant.say(no(t("Non c'è un testo copiato. Selezionalo nel programma, premi Ctrl+C e chiedimelo di nuovo.", "There is no copied text. Select it in the program, press Ctrl+C and ask me again.")));
        }
        if text.len() > 5000 {
            return self.assistant.say(no(t("Il testo è troppo lungo per me: arrivo a circa 5000 lettere. Copiane una parte alla volta.", "The text is too long for me: I can manage about 5000 letters. Copy one part at a time.")));
        }
        self.assistant.wait(t("Leggo il testo…", "Reading the text…"), true);
        servizi::push(Job::Write(job, text.into()));
    }

    pub(super) fn assistant_wrote(&mut self, r: Result<String, String>) {
        self.assistant.say(match r {
            Ok(s) => Reply {
                say: s.clone(),
                buttons: alloc::vec![(t("Copia", "Copy").into(), Deed::Copy(s))],
                note: t("Posso sbagliare, anche giorni, ore e numeri: rileggi sempre prima di usarlo.", "I can be wrong, even about days, times and numbers: always reread before using it."),
                ..Default::default()
            },
            Err(e) => Reply { rows: alloc::vec![Row { good: false, text: e }], ..Default::default() },
        });
        self.stale(Kind::Assistant);
    }

    /// Uno solo si apre; tra piu' d'uno si sceglie.
    fn assistant_choose(&mut self, mut l: Vec<(String, Run)>) {
        if l.len() == 1 {
            let (name, r) = l.remove(0);
            return self.assistant_do(String::new(), Deed::Open(r, name));
        }
        let b = l.into_iter().map(|(n, r)| (String::from(gfx::fit(Font::Ui, &n, 340)), Deed::Open(r, n))).collect();
        self.assistant.say(Reply { say: t("Ne ho trovati più di uno. Quale apro?", "I found more than one. Which one shall I open?").into(), buttons: b, ..Default::default() });
    }

    /// Risponde con il manuale, se c'e' il punto giusto.
    fn assistant_manual(&mut self, s: &str, sure: bool) -> bool {
        let mut l = subito::manual(s, crate::lingua::code() as usize, crate::pagine::manual().0, sure);
        if l.is_empty() {
            return false;
        }
        let first = l.remove(0);
        let mut more: Vec<(String, Deed)> = l.into_iter().map(|p| (p.title.clone(), Deed::Page(p))).collect();
        if self.assistant.here {
            more.push((t("Non è questo", "Not this").into(), Deed::Think(s.into())));
        }
        self.assistant_page(first, more);
        true
    }

    fn assistant_page(&mut self, p: Page, mut more: Vec<(String, Deed)>) {
        more.insert(0, (t("Apri il manuale", "Open the manual").into(), Deed::Manual(format!("{}#{}", crate::pagine::manual().1, p.anchor))));
        self.assistant.say(Reply { title: p.title, say: p.text, buttons: more, note: t("Dal manuale di Wolmuti OS.", "From the Wolmuti OS manual."), ..Default::default() });
    }

    fn assistant_report(&mut self, solved: bool) {
        let Some(c) = &self.assistant.case else { return };
        let mut s = diagnosi::report(c.kind, &c.rows, &c.notes, solved);
        // Le parole servono solo quando non si sa di che problema si tratta.
        if c.kind == diagnosi::OTHER && !c.words.is_empty() {
            s = format!("{}\n\n{s}", c.words);
        }
        let tech = c.tech.clone();
        self.feedback_solution(s, tech);
    }

    pub(super) fn assistant_step(&mut self, s: &str) {
        let a = &mut self.assistant;
        let since = a.busy.as_ref().map_or_else(interrupts::uptime_ms, |b| b.1);
        a.busy = Some((s.into(), since));
        self.stale(Kind::Assistant);
    }

    pub(super) fn assistant_answer(&mut self, r: Result<Answer, String>) {
        let asked = self.assistant.last.clone();
        // Se il manuale ha gia' risposto e non bastava, non lo si ripete.
        let seen = self.assistant.log.iter().rev().take(4).any(|e| matches!(e, Entry::It(r) if !r.title.is_empty()));
        if !matches!(r, Ok(Answer::Command(..))) && !seen && self.assistant_manual(&asked, false) {
            return self.stale(Kind::Assistant);
        }
        let a = &mut self.assistant;
        a.say(match r {
            Ok(Answer::Command(c, what)) => {
                let mut say: String = what.into();
                if let Some(f) = say.get(..1).map(|f| f.to_uppercase()) {
                    say.replace_range(..1, &f);
                }
                Reply {
                    say: say + ".",
                    code: c.clone(),
                    buttons: alloc::vec![(t("Esegui", "Run").into(), Deed::Run(c)), (t("Annulla", "Cancel").into(), Deed::Cancel)],
                    note: t("Controlla il comando: posso sbagliare. Non eseguo niente finché non premi Esegui.", "Check the command: I can be wrong. I run nothing until you press Run."),
                    ..Default::default()
                }
            }
            Ok(_) => Reply { say: t("Questo non so farlo. So usare i file, i programmi, la rete e le impostazioni di base. Se qualcosa non funziona, scegli che cosa:", "I cannot do that. I can use files, programs, the network and basic settings. If something does not work, choose what:").into(), buttons: choices(), ..Default::default() },
            Err(e) => Reply { rows: alloc::vec![Row { good: false, text: e }], say: t("Se qualcosa non funziona puoi scegliere che cosa: per i controlli l'IA non serve.", "If something does not work you can choose what: the checks do not need the AI.").into(), buttons: choices(), ..Default::default() },
        });
        self.stale(Kind::Assistant);
    }

    pub(super) fn assistant_found(&mut self, f: Found, tech: String) {
        let a = &mut self.assistant;
        let old = a.case.take();
        // "Controlla di nuovo" continua lo stesso problema.
        let same = old.as_ref().is_some_and(|c| c.kind == f.kind);
        let (words, notes) = old.map_or_else(Default::default, |c| (c.words, if same { c.notes } else { Vec::new() }));
        let mut b = Vec::new();
        if f.kind == diagnosi::OTHER {
            b.push((t("Prepara la segnalazione", "Prepare the report").into(), Deed::Report));
        }
        let mut say = f.say;
        match f.fix {
            Some((x, label, note)) => {
                b.push((label, Deed::Fix(x, note)));
                b.push((t("Annulla", "Cancel").into(), Deed::Cancel));
            }
            None if !f.ask.is_empty() => {
                say = format!("{say}\n{}", f.ask);
                b.extend(solved());
                b.push((t("Controlla di nuovo", "Check again").into(), Deed::Look(f.kind)));
            }
            None => {}
        }
        a.case = Some(Case { kind: f.kind, words, rows: f.rows.iter().map(|r| Row { good: r.good, text: r.text.clone() }).collect(), notes, tech });
        a.say(Reply { rows: f.rows, say, buttons: b, ..Default::default() });
        self.stale(Kind::Assistant);
    }

    /// Il rimedio e' stato provato: `f` e' il controllo fatto dopo.
    pub(super) fn assistant_fixed(&mut self, r: Result<String, String>, f: Found) {
        let a = &mut self.assistant;
        let mut rows = alloc::vec![match r {
            Ok(s) => Row { good: true, text: s },
            Err(s) => Row { good: false, text: s },
        }];
        // Di nuovo solo quello che ancora non va.
        rows.extend(f.rows.into_iter().filter(|r| !r.good));
        let mut b = Vec::from(solved());
        b.push((t("Controlla di nuovo", "Check again").into(), Deed::Look(f.kind)));
        a.say(Reply { rows, say: f.ask.into(), buttons: b, ..Default::default() });
        self.stale(Kind::Assistant);
    }

    pub(super) fn assistant_ran(&mut self, out: &str) {
        let l: Vec<String> = out.split('\n').map(|l| l.rsplit('\r').find(|p| !p.trim().is_empty()).unwrap_or("").trim_end().into()).skip_while(|l: &String| l.is_empty()).collect();
        let n = l.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1);
        let more = n > OUTPUT;
        let a = &mut self.assistant;
        a.say(Reply {
            say: if n == 0 { t("Fatto.", "Done.").into() } else if more { t("Ecco l'inizio della risposta: il resto è nel Terminale.", "Here is the start of the answer: the rest is in the Terminal.").into() } else { String::new() },
            output: l.into_iter().take(n.min(OUTPUT)).collect(),
            buttons: if more { alloc::vec![(t("Apri il Terminale", "Open the Terminal").into(), Deed::Terminal)] } else { Vec::new() },
            ..Default::default()
        });
        self.stale(Kind::Assistant);
        self.files_refresh();
    }

    pub(super) fn assistant_fetched(&mut self, end: Option<Result<(), String>>, done: u64, total: u64) {
        let a = &mut self.assistant;
        match end {
            None => {
                a.part = Some((done * 100 / total.max(1)) as u32);
                let s = tf!("Copio Wolmuti AI: {} MB su {}", "Copying Wolmuti AI: {} of {} MB", done, total);
                (a.fetching, a.stoppable) = (true, true);
                return self.assistant_step(&s);
            }
            Some(Ok(())) => {
                (a.here, a.missing) = (true, None);
                a.say(Reply { rows: alloc::vec![Row { good: true, text: t("Wolmuti AI è pronta.", "Wolmuti AI is ready.").into() }], say: t("Scrivi una richiesta o racconta un problema.", "Write a request or describe a problem.").into(), ..Default::default() });
            }
            Some(Err(e)) => a.say(Reply { rows: alloc::vec![Row { good: false, text: e }], say: t("Wolmuti AI non è stata scaricata. Il sistema funziona come prima.", "Wolmuti AI was not downloaded. The system works as before.").into(), buttons: alloc::vec![(t("Riprova", "Try again").into(), Deed::Fetch)], ..Default::default() }),
        }
        a.fetching = false;
        self.stale(Kind::Assistant);
    }

    pub(super) fn assistant_problem(&mut self, words: &str, kind: usize) {
        self.show(Kind::Assistant);
        let a = &mut self.assistant;
        if a.busy.is_some() {
            return;
        }
        a.log.push(Entry::Me(words.into()));
        a.case = Some(Case { kind, words: words.into(), rows: Vec::new(), notes: Vec::new(), tech: String::new() });
        a.wait(t("Controllo il sistema…", "Checking the system…"), false);
        servizi::push(Job::Look(kind));
    }

    pub(super) fn assistant_key(&mut self, key: &DecodedKey) {
        let a = &mut self.assistant;
        match key {
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => self.assistant_send(),
            DecodedKey::RawKey(KeyCode::PageUp) => self.assistant_scroll(200),
            DecodedKey::RawKey(KeyCode::PageDown) => self.assistant_scroll(-200),
            DecodedKey::RawKey(KeyCode::ArrowUp) if a.text.is_empty() => a.text = a.last.clone(),
            DecodedKey::Unicode(c) => dialogo::type_in(&mut a.text, *c, 400),
            _ => {}
        }
        self.stale(Kind::Assistant);
    }
}

fn solved() -> [(String, Deed); 2] {
    [(t("Sì, risolto", "Yes, solved").into(), Deed::Solved(true)), (t("No, ancora niente", "No, not yet").into(), Deed::Solved(false))]
}
