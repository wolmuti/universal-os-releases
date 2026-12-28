//! La finestra Wolmuti AI: si scrive una richiesta o si racconta un problema. L'AI capisce, il sistema
//! controlla, e niente parte senza un pulsante premuto da chi usa il computer. Alla fine un problema
//! diventa un feedback con la soluzione, da rileggere prima di mandarlo.

use super::*;
use crate::diagnosi::{self, Fix, Found, Row};
use crate::gfx::Icon;
use crate::ia::Answer;
use crate::lingua::t;
use crate::servizi::{self, Job};

pub const SIZE: (i32, i32) = (720, 620);
const LEFT: i32 = 20;
/// Riga in fondo con la casella.
const FOOT: i32 = 52;
/// Quante righe dell'uscita di un comando stanno nella risposta.
const OUTPUT: usize = 14;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum As {
    Field,
    Send,
    Stop,
    /// Un esempio: finisce nella casella.
    Example(usize),
    /// Un pulsante dell'ultima risposta.
    Do(usize),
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
}

#[derive(Default)]
struct Reply {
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
        t("crea una cartella che si chiama Vacanze", "create a folder called Holidays"), t("quanta memoria sto usando?", "how much memory am I using?"),
        t("non sento più la musica", "I can't hear the music"), t("internet non va", "the internet is not working"),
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
        let bw = text_width(s) + 20;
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
            c.write(Font::Small, x, y + 2, r.note, C_DIM());
            y += 18;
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
            c.round_rect(w - LEFT - bw, y, bw, h, 10, settings::accent());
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
    para(c, &mut y, t("Scrivi una richiesta o racconta un problema. Lavora tutto su questo computer, senza Internet, e non faccio niente finché non premi il pulsante.", "Write a request or describe a problem. Everything runs on this computer, without the Internet, and I do nothing until you press the button."), C_DIM());
    y += 12;
    if !st.here {
        match st.missing {
            Some(mb) => {
                para(c, &mut y, &tf!("Per capire le frasi mi serve il modello, che non è ancora su questo disco: {} MB, una volta sola.", "To understand sentences I need the model, which is not on this disk yet: {} MB, only once.", mb), C_TEXT());
                y = buttons(c, hits, x, y + 6, w, &[(t("Scarica Wolmuti AI", "Download Wolmuti AI").into(), Action::Assistant(As::Do(0)), true)]) + 14;
            }
            None => {
                para(c, &mut y, t("Su questa ISO il modello non c'è: puoi comunque scegliere un problema qui sotto.", "This ISO does not have the model: you can still choose a problem below."), C_TEXT());
                y += 10;
            }
        }
    } else {
        c.write(Font::Bold, x, y, t("Per esempio", "For example"), settings::accent());
        y += 24;
        for (i, e) in examples().iter().enumerate() {
            c.round_rect(x, y, w - 2 * x, 32, 8, C_SIDE());
            c.text(x + 12, y + 8, e, C_TEXT());
            hits.push(Hit { x, y, w: w - 2 * x, h: 32, a: Action::Assistant(As::Example(i)) });
            y += 38;
        }
        y += 8;
    }
    c.write(Font::Bold, x, y, t("Oppure scegli che cosa non va", "Or choose what is wrong"), settings::accent());
    let l: Vec<_> = choices().into_iter().enumerate().map(|(i, b)| (b.0, Action::Assistant(As::Do(i + 1)), false)).collect();
    buttons(c, hits, x, y + 24, w - 2 * x, &l);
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
    let (label, a) = if stop { (t("Interrompi", "Stop"), As::Stop) } else { (t("Chiedi", "Ask"), As::Send) };
    let bw = text_width(label) + 20;
    dialogo::textbox(c, hits, LEFT, bottom + 12, w - 2 * LEFT - bw - 10, &st.text, false, true, Action::Assistant(As::Field));
    if st.text.is_empty() {
        c.text(LEFT + 16, bottom + 18, t("Scrivi una richiesta o un problema…", "Write a request or a problem…"), C_DIM());
    }
    button(c, hits, w - LEFT - bw, bottom + 13, label, Action::Assistant(a), !stop);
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
        if !a.here {
            let say = if a.missing.is_some() { t("Senza il modello non capisco le frasi. Scegli che cosa non va, oppure scaricalo.", "Without the model I do not understand sentences. Choose what is wrong, or download it.") } else { t("Su questa ISO il modello non c'è, quindi non capisco le frasi. Scegli che cosa non va.", "This ISO does not have the model, so I do not understand sentences. Choose what is wrong.") };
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
            As::Stop if st.fetching => crate::ia::stop_fetch(),
            As::Stop => crate::shell::stop(true),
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
            Deed::Terminal => self.show(Kind::Terminal),
        }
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
