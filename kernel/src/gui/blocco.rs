//! Blocco note: scrive e corregge file di testo, senza bisogno di altri programmi.

use super::dialogo::{textbox, type_in};
use super::*;
use crate::gfx::Font;
use crate::lingua::t;

/// Riga del testo e byte al suo interno.
type Pos = (usize, usize);

pub struct State {
    /// Vuoto per un testo nuovo, che si salva in Documenti con il nome scelto.
    path: String,
    name: String,
    naming: bool,
    lines: Vec<String>,
    at: Pos,
    /// L'altro capo della selezione.
    mark: Option<Pos>,
    /// Righe come si vedono, gia' andate a capo: (riga, inizio, fine).
    rows: Vec<(usize, usize, usize)>,
    cols: usize,
    top: usize,
    pub dirty: bool,
    crlf: bool,
    message: (String, u32),
    undo: Vec<(Vec<String>, Pos)>,
    /// L'ultima modifica era una lettera: le lettere di fila si annullano insieme.
    typing: bool,
    /// File da aprire dopo la domanda sulle modifiche non salvate.
    next: Option<String>,
    pub selecting: bool,
    /// Gia' avvisato che spegnendo si perde il testo.
    pub warned: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum No {
    New,
    Save,
    Undo,
    Copy,
    Cut,
    Paste,
    All,
    Name,
    Text,
    KeepAndGo,
    DropAndGo,
    Stay,
    Print,
}

pub const MAX: u64 = 1 << 20;
const TOP: i32 = 78;
const LINE: i32 = 18;

impl State {
    pub fn new() -> State {
        State {
            path: String::new(), name: t("Nota.txt", "Note.txt").into(), naming: false, lines: alloc::vec![String::new()], at: (0, 0), mark: None, rows: alloc::vec![(0, 0, 0)], cols: 80,
            top: 0, dirty: false, crlf: false, message: (String::new(), C_DIM()), undo: Vec::new(), typing: false, next: None, selecting: false, warned: false,
        }
    }

    fn open(path: &str, cols: usize) -> Result<State, &'static str> {
        let raw = vfs::with(|v| v.read(path))?;
        let mut st = State::new();
        let text = match String::from_utf8(raw) {
            Ok(s) => s,
            Err(e) => {
                // I vecchi file di Windows: ogni byte e' una lettera.
                st.message = (t("Era in un vecchio formato di Windows: salvando diventa UTF-8.", "It was in an old Windows format: saving turns it into UTF-8.").into(), C_DIM());
                e.into_bytes().iter().map(|&b| if b == 0x80 { '€' } else { b as char }).collect()
            }
        };
        let text = text.trim_start_matches('\u{feff}');
        st.crlf = text.contains("\r\n");
        st.lines = text.split('\n').map(|l| String::from(l.strip_suffix('\r').unwrap_or(l))).collect();
        (st.path, st.cols) = (path.into(), cols);
        st.name = path.rsplit('/').next().unwrap_or("").into();
        st.wrap();
        Ok(st)
    }

    /// Si sta scrivendo il nome del file.
    pub fn naming(&self) -> bool {
        self.naming
    }

    fn text(&self) -> String {
        self.lines.join(if self.crlf { "\r\n" } else { "\n" })
    }

    /// Manda a capo le righe lunghe, agli spazi quando si puo'.
    fn wrap(&mut self) {
        self.rows.clear();
        for (i, l) in self.lines.iter().enumerate() {
            let (mut from, mut n, mut space) = (0, 0, 0);
            for (b, c) in l.char_indices() {
                if n == self.cols {
                    let cut = if space > from { space } else { b };
                    self.rows.push((i, from, cut));
                    n = l[cut..b].chars().count();
                    from = cut;
                }
                n += 1;
                if c == ' ' {
                    space = b + 1;
                }
            }
            self.rows.push((i, from, l.len()));
        }
    }

    /// Riga e colonna in cui si vede una posizione.
    fn seen(&self, p: Pos) -> (usize, usize) {
        // L'ultima riga visibile che comincia prima o nel punto cercato.
        let k = self.rows.partition_point(|r| (r.0, r.1) <= p).saturating_sub(1);
        let (l, a, _) = self.rows[k];
        (k, self.lines[l][a..p.1.max(a)].chars().count())
    }

    /// La posizione che si vede in quella riga e colonna.
    fn point(&self, row: usize, col: usize) -> Pos {
        let k = row.min(self.rows.len() - 1);
        let (l, a, b) = self.rows[k];
        let s = &self.lines[l][a..b];
        let mut at = s.char_indices().nth(col).map(|x| a + x.0).unwrap_or(b);
        // La fine di una riga andata a capo appartiene alla riga dopo.
        if at == b && b < self.lines[l].len() {
            at = a + s.char_indices().last().map(|x| x.0).unwrap_or(0);
        }
        (l, at)
    }

    fn selection(&self) -> Option<(Pos, Pos)> {
        self.mark.filter(|m| *m != self.at).map(|m| (m.min(self.at), m.max(self.at)))
    }

    fn selected(&self) -> String {
        let Some((a, b)) = self.selection() else { return String::new() };
        if a.0 == b.0 {
            return self.lines[a.0][a.1..b.1].into();
        }
        let mut s = String::from(&self.lines[a.0][a.1..]);
        for l in &self.lines[a.0 + 1..b.0] {
            s.push('\n');
            s += l;
        }
        s.push('\n');
        s += &self.lines[b.0][..b.1];
        s
    }

    /// Da chiamare prima di ogni modifica.
    fn change(&mut self, typing: bool) {
        if !(typing && self.typing) {
            let size: usize = self.lines.iter().map(|l| l.len()).sum();
            // Con i testi enormi si annulla solo l'ultimo passo.
            let keep = if size > 100_000 { 0 } else { 99 };
            if self.undo.len() > keep {
                self.undo.drain(..self.undo.len() - keep);
            }
            self.undo.push((self.lines.clone(), self.at));
        }
        self.typing = typing;
        (self.dirty, self.warned) = (true, false);
        self.message.0.clear();
    }

    fn erase(&mut self) -> bool {
        let Some((a, b)) = self.selection() else {
            self.mark = None;
            return false;
        };
        let tail = String::from(&self.lines[b.0][b.1..]);
        self.lines[a.0].truncate(a.1);
        self.lines[a.0] += &tail;
        self.lines.drain(a.0 + 1..=b.0);
        (self.at, self.mark) = (a, None);
        true
    }

    fn insert(&mut self, s: &str) {
        self.erase();
        let tail = self.lines[self.at.0].split_off(self.at.1);
        for (i, p) in s.split('\n').enumerate() {
            if i > 0 {
                self.at.0 += 1;
                self.lines.insert(self.at.0, String::new());
            }
            self.lines[self.at.0] += p.trim_end_matches('\r');
        }
        self.at.1 = self.lines[self.at.0].len();
        self.lines[self.at.0] += &tail;
    }

    fn before(&self) -> Pos {
        let (l, b) = self.at;
        match self.lines[l][..b].chars().last() {
            Some(c) => (l, b - c.len_utf8()),
            None if l > 0 => (l - 1, self.lines[l - 1].len()),
            None => (l, b),
        }
    }

    fn after(&self) -> Pos {
        let (l, b) = self.at;
        match self.lines[l][b..].chars().next() {
            Some(c) => (l, b + c.len_utf8()),
            None if l + 1 < self.lines.len() => (l + 1, 0),
            None => (l, b),
        }
    }

    fn save(&mut self) -> bool {
        if self.path.is_empty() {
            let mut n: String = self.name.trim().chars().map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
            if n.is_empty() {
                n = t("Nota.txt", "Note.txt").into();
            }
            if !n.contains('.') {
                n += ".txt";
            }
            // Un file con lo stesso nome non si tocca.
            let (base, ext) = n.rsplit_once('.').map(|(a, b)| (String::from(a), String::from(b))).unwrap();
            let free = (1..1000).map(|i| if i == 1 { format!("/dati/Documenti/{n}") } else { format!("/dati/Documenti/{base} {i}.{ext}") }).find(|p| !vfs::with(|v| v.exists(p)));
            self.path = free.unwrap_or_default();
        }
        let text = self.text();
        let new = !vfs::with(|v| v.exists(&self.path));
        match vfs::with(|v| v.write(&self.path, text.as_bytes())) {
            Ok(()) => {
                self.name = self.path.rsplit('/').next().unwrap_or("").into();
                (self.dirty, self.naming, self.typing) = (false, false, false);
                self.message = (tf!("Salvato in {}", "Saved in {}", vfs::parent(&self.path)), C_OK());
                true
            }
            Err(e) => {
                self.message = (tf!("Non salvato: {}", "Not saved: {}", err(e)), C_ERR());
                if new {
                    self.path.clear();
                }
                false
            }
        }
    }
}

fn visible(h: i32) -> usize {
    ((h - TOP - 34) / LINE).max(1) as usize
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    let mut x = 12;
    let a = Action::Note;
    x += button(c, hits, x, 10, t("Nuovo", "New"), a(No::New), false) + 6;
    x += button(c, hits, x, 10, t("Salva", "Save"), a(No::Save), st.dirty) + 6;
    x += button(c, hits, x, 10, t("Annulla modifica", "Undo"), a(No::Undo), false) + 6;
    x += button(c, hits, x, 10, t("Copia", "Copy"), a(No::Copy), false) + 6;
    x += button(c, hits, x, 10, t("Taglia", "Cut"), a(No::Cut), false) + 6;
    x += button(c, hits, x, 10, t("Incolla", "Paste"), a(No::Paste), false) + 6;
    x += button(c, hits, x, 10, t("Tutto", "All"), a(No::All), false) + 6;
    button(c, hits, x, 10, t("Stampa", "Print"), a(No::Print), false);
    if st.path.is_empty() {
        let e = c.text(14, 48, t("Nome del file:", "File name:"), C_DIM());
        textbox(c, hits, 22 + e, 42, 280, &st.name, false, st.naming, a(No::Name));
        c.write(Font::Small, 312 + e, 50, t("in Documenti", "in Documents"), C_DIM());
    } else {
        c.text(14, 48, &gfx::fit(Font::Ui, &format!("{}{}", if st.dirty { "• " } else { "" }, st.path), w - 28), if st.dirty { C_TEXT() } else { C_DIM() });
    }
    c.fill(0, TOP - 4, w, h - TOP - 24, C_SIDE());
    hits.push(Hit { x: 0, y: TOP - 4, w, h: h - TOP - 24, a: a(No::Text) });
    let n = visible(h);
    let sel = st.selection();
    for (k, &(l, from, to)) in st.rows.iter().enumerate().skip(st.top).take(n) {
        let y = TOP + (k - st.top) as i32 * LINE;
        if let Some((a, b)) = sel.filter(|(a, b)| *a <= (l, to) && *b > (l, from)) {
            let col = |p: Pos| if p.0 < l { 0 } else if p.0 > l { st.lines[l][from..to].chars().count() + 1 } else { st.lines[l][from..p.1.clamp(from, to)].chars().count() };
            let (a, b) = (col(a) as i32, col(b) as i32);
            c.fill(12 + a * 8, y, (b - a) * 8, LINE, blend(C_SIDE(), acc, 90));
        }
        // I tabulatori occupano una colonna sola: qui contano i caratteri.
        let s: String = st.lines[l][from..to].chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        c.mono(12, y + 1, &s, C_TEXT());
    }
    let (row, col) = st.seen(st.at);
    if (st.top..st.top + n).contains(&row) && !st.naming {
        c.fill(12 + col as i32 * 8, TOP + (row - st.top) as i32 * LINE, 2, LINE, acc);
    }
    if st.rows.len() > n {
        let full = n as i32 * LINE;
        let bh = (full * n as i32 / st.rows.len() as i32).max(24);
        let by = ((full - bh) as i64 * st.top as i64 / (st.rows.len() - n) as i64) as i32;
        c.round_rect(w - 9, TOP + by, 5, bh, 2, C_BORDER());
    }
    if st.message.0.is_empty() {
        c.write(Font::Small, 14, h - 21, &tf!("Riga {}, colonna {}. Righe: {}. Ctrl+S salva, Ctrl+Z annulla.", "Line {}, column {}. Lines: {}. Ctrl+S saves, Ctrl+Z undoes.", st.at.0 + 1, st.lines[st.at.0][..st.at.1].chars().count() + 1, st.lines.len()), C_DIM());
    } else {
        c.text(14, h - 22, &gfx::fit(Font::Ui, &st.message.0, w - 28), st.message.1);
    }
    if st.next.is_some() {
        let (bw, bx, by) = (w - 120, 60, 130);
        hits.clear();
        hits.push(Hit { x: 0, y: 0, w, h, a: Action::Nothing });
        c.round_rect(bx - 1, by - 1, bw + 2, 112, 8, C_BORDER());
        c.round_rect(bx, by, bw, 110, 8, C_PANEL());
        c.text(bx + 18, by + 18, &gfx::fit(Font::Ui, &tf!("Il testo di '{}' non è ancora salvato.", "The text of '{}' is not saved yet.", st.name), bw - 36), C_TEXT());
        let mut x = bx + 18;
        x += button(c, hits, x, by + 62, t("Salva e continua", "Save and go on"), a(No::KeepAndGo), true) + 8;
        x += button(c, hits, x, by + 62, t("Non salvare", "Don't save"), a(No::DropAndGo), false) + 8;
        button(c, hits, x, by + 62, t("Resta qui", "Stay here"), a(No::Stay), false);
    }
}

impl Gui {
    /// La finestra ha cambiato misura.
    pub(super) fn note_fit(&mut self) {
        self.note.cols = self.note_cols();
        self.note.wrap();
    }

    fn note_cols(&self) -> usize {
        ((self.windows[self.index_of(Kind::Notes)].cw - 32) / 8).max(20) as usize
    }

    /// Apre un file di testo; vuoto per un testo nuovo.
    pub(super) fn note_open(&mut self, path: &str) {
        if self.note.dirty {
            self.note.next = Some(path.into());
        } else {
            let cols = self.note_cols();
            self.note = if path.is_empty() {
                State { cols, ..State::new() }
            } else {
                State::open(path, cols).unwrap_or_else(|e| State { cols, message: (tf!("Impossibile aprire {}: {}", "Cannot open {}: {}", path, err(e)), C_ERR()), ..State::new() })
            };
        }
        self.show(Kind::Notes);
    }

    /// Spegnere con un testo non salvato: la prima volta si avvisa e basta.
    pub(super) fn note_unsaved(&mut self) -> bool {
        if !self.note.dirty || self.note.warned {
            return false;
        }
        self.note.warned = true;
        self.note.message = (t("Questo testo non è salvato. Salvalo, oppure ripeti il comando per lasciarlo perdere.", "This text is not saved. Save it, or repeat the command to discard it.").into(), C_WARN());
        self.show(Kind::Notes);
        true
    }

    /// Il cursore resta dentro la finestra.
    fn note_follow(&mut self) {
        let n = visible(self.windows[self.index_of(Kind::Notes)].ch);
        let row = self.note.seen(self.note.at).0;
        self.note.top = self.note.top.clamp((row + 1).saturating_sub(n), row);
        self.stale(Kind::Notes);
    }

    pub(super) fn note_scroll(&mut self, by: i32) {
        let n = visible(self.windows[self.index_of(Kind::Notes)].ch);
        self.note.top = (self.note.top as i32 + by).clamp(0, self.note.rows.len().saturating_sub(n) as i32) as usize;
        self.stale(Kind::Notes);
    }

    /// Il testo sotto il puntatore del mouse.
    pub(super) fn note_mouse(&mut self, press: bool) {
        let (ox, oy) = self.windows[self.index_of(Kind::Notes)].origin();
        let row = (self.my - oy - TOP).div_euclid(LINE) + self.note.top as i32;
        let p = self.note.point(row.max(0) as usize, ((self.mx - ox - 12 + 4) / 8).max(0) as usize);
        let st = &mut self.note;
        if press {
            let shift = self.keys.held(50) || self.keys.held(62);
            st.mark = if shift { st.mark.or(Some(st.at)) } else { Some(p) };
            (st.naming, st.typing, st.selecting) = (false, false, true);
        }
        if press || st.at != p {
            st.at = p;
            self.note_follow();
        }
    }

    pub(super) fn note_act(&mut self, a: No) {
        let st = &mut self.note;
        match a {
            No::New => return self.note_open(""),
            No::Save => {
                st.save();
                self.files_refresh();
            }
            No::Undo => {
                if let Some((l, at)) = st.undo.pop() {
                    (st.lines, st.at, st.mark, st.typing) = (l, at, None, false);
                    st.dirty = true;
                    st.wrap();
                }
            }
            No::Copy | No::Cut => {
                let s = st.selected();
                if s.is_empty() {
                    st.message = (t("Prima seleziona il testo, con il mouse o con Maiusc e le frecce.", "First select the text, with the mouse or with Shift and the arrows.").into(), C_WARN());
                } else {
                    crate::ospite::copy(&s);
                    if a == No::Cut {
                        st.change(false);
                        st.erase();
                        st.wrap();
                    }
                }
            }
            No::Paste => {
                let s = crate::ospite::clipboard();
                if !s.is_empty() {
                    st.change(false);
                    st.insert(&s);
                    st.wrap();
                }
            }
            No::All => {
                let last = st.lines.len() - 1;
                (st.mark, st.at) = (Some((0, 0)), (last, st.lines[last].len()));
            }
            No::Name => st.naming = true,
            No::Text => return self.note_mouse(true),
            No::KeepAndGo | No::DropAndGo => {
                if a == No::DropAndGo || st.save() {
                    st.dirty = false;
                    let p = st.next.take().unwrap_or_default();
                    return self.note_open(&p);
                }
                st.next = None;
            }
            No::Stay => st.next = None,
            No::Print => {
                let (name, text) = (st.name.clone(), st.text());
                st.message = (t("Mando il testo alla stampante…", "Sending the text to the printer…").into(), C_DIM());
                crate::servizi::push(crate::servizi::Job::Print(crate::stampa::What::Text(name, text)));
            }
        }
        self.note_follow();
    }

    pub(super) fn note_say(&mut self, m: &str, ok: bool) {
        self.note.message = (m.into(), if ok { C_OK() } else { C_ERR() });
        self.stale(Kind::Notes);
    }

    pub(super) fn note_key(&mut self, key: &DecodedKey) {
        let page = visible(self.windows[self.index_of(Kind::Notes)].ch) - 1;
        let shift = self.keys.held(50) || self.keys.held(62);
        let ctrl = self.keys.held(37) || self.keys.held(105);
        let st = &mut self.note;
        if st.next.is_some() {
            return;
        }
        if st.naming {
            match key {
                DecodedKey::Unicode('\n' | '\r' | '\t' | '\u{1b}') | DecodedKey::RawKey(KeyCode::Return | KeyCode::Escape) => st.naming = false,
                DecodedKey::Unicode(c) => type_in(&mut st.name, *c, 80),
                _ => {}
            }
            return self.stale(Kind::Notes);
        }
        if ctrl {
            let a = match key {
                DecodedKey::Unicode('\u{13}') => No::Save,
                DecodedKey::Unicode('\u{1a}') => No::Undo,
                DecodedKey::Unicode('\u{3}') => No::Copy,
                DecodedKey::Unicode('\u{18}') => No::Cut,
                DecodedKey::Unicode('\u{16}') => No::Paste,
                DecodedKey::Unicode('\u{1}') => No::All,
                DecodedKey::Unicode('\u{e}') => No::New,
                DecodedKey::Unicode('\u{10}') => No::Print,
                _ => No::Text,
            };
            if a != No::Text {
                return self.note_act(a);
            }
        }
        let (row, col) = st.seen(st.at);
        // Movimento del cursore: con Maiusc allarga la selezione.
        let to = match key {
            DecodedKey::RawKey(KeyCode::ArrowLeft) => Some(st.before()),
            DecodedKey::RawKey(KeyCode::ArrowRight) => Some(st.after()),
            DecodedKey::RawKey(KeyCode::ArrowUp) => Some(if row > 0 { st.point(row - 1, col) } else { (0, 0) }),
            DecodedKey::RawKey(KeyCode::ArrowDown) => Some(st.point(row + 1, if row + 1 < st.rows.len() { col } else { usize::MAX })),
            DecodedKey::RawKey(KeyCode::PageUp) => Some(st.point(row.saturating_sub(page), col)),
            DecodedKey::RawKey(KeyCode::PageDown) => Some(st.point(row + page, col)),
            DecodedKey::RawKey(KeyCode::Home) if ctrl => Some((0, 0)),
            DecodedKey::RawKey(KeyCode::End) if ctrl => Some(st.point(usize::MAX, usize::MAX)),
            DecodedKey::RawKey(KeyCode::Home) => Some((st.rows[row].0, st.rows[row].1)),
            DecodedKey::RawKey(KeyCode::End) => Some(st.point(row, usize::MAX)),
            _ => None,
        };
        if let Some(p) = to {
            st.mark = if shift { st.mark.or(Some(st.at)) } else { None };
            (st.at, st.typing) = (p, false);
            return self.note_follow();
        }
        match key {
            DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) | DecodedKey::Unicode('\u{7f}') | DecodedKey::RawKey(KeyCode::Delete) => {
                let back = matches!(key, DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace));
                if st.selection().is_none() {
                    st.mark = Some(if back { st.before() } else { st.after() });
                }
                if st.selection().is_some() {
                    st.change(false);
                    st.erase();
                }
            }
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => {
                st.change(false);
                st.insert("\n");
            }
            DecodedKey::Unicode('\t') => {
                st.change(false);
                st.insert("    ");
            }
            DecodedKey::Unicode(c) if !c.is_control() => {
                let same = st.selection().is_none();
                st.change(same);
                st.insert(c.encode_utf8(&mut [0; 4]));
                if *c == ' ' {
                    st.typing = false;
                }
            }
            _ => return,
        }
        st.wrap();
        self.note_follow();
    }
}
