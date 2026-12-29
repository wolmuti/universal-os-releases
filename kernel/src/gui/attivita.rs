//! Gestione attivita': che cosa e' aperto, quanto usa il computer, e come chiuderlo.

use super::*;
use crate::gfx::Icon;
use crate::lingua::t;
use crate::process::Info;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec;
use core::sync::atomic::AtomicU64;

pub const SIZE: (i32, i32) = (820, 540);
const RAIL: i32 = 168;
const ROW: i32 = 28;
const MINUTE: usize = 60;
const APPS: usize = 0;
const POWER: usize = 1;
const START: usize = 2;
const DETAILS: usize = 3;
/// Righe che non sono processi: le finestre del sistema.
const OWN: u32 = 1 << 31;

/// Le pagine, con la loro icona.
pub(super) fn tabs() -> [(&'static str, Icon); 4] {
    [(t("Processi", "Processes"), Icon::Grid), (t("Prestazioni", "Performance"), Icon::Pulse), (t("Avvio", "Startup"), Icon::Play), (t("Dettagli", "Details"), Icon::Table)]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum At {
    Tab(usize),
    Sort(usize),
    Pick(u32),
    /// Prestazioni: quale grafico.
    Graph(usize),
    End,
    Sure,
    No,
    Front,
    Close,
    Details,
    Clear,
}

struct Row {
    /// Gruppo, processo, oppure OWN e la finestra.
    key: u32,
    pid: u32,
    name: String,
    /// 0 con finestre, 1 programmi senza finestre, 2 sistema.
    kind: u8,
    look: (u32, Icon),
    /// Decimi di percento di tutto il computer; None se non si misura.
    cpu: Option<u32>,
    mem: u64,
    disk: u64,
    net: u64,
    pids: Vec<(u32, String)>,
    wins: Vec<usize>,
    path: String,
    state: String,
    uid: u32,
    threads: usize,
}

#[derive(Default)]
struct Past {
    cpu: VecDeque<u32>,
    cores: Vec<u32>,
    mem: VecDeque<u32>,
    disk: VecDeque<(u64, u64)>,
}

#[derive(Default)]
pub struct State {
    tab: usize,
    /// Colonna dell'ordine; 0 e' il nome.
    sort: [usize; 4],
    sel: Option<u32>,
    find: String,
    scroll: usize,
    rows: core::cell::Cell<(usize, usize)>,
    graph: usize,
    /// Chiusura da confermare.
    ask: bool,
    message: String,
    apps: Vec<Row>,
    all: Vec<Row>,
    /// Programmi e se si aprono all'ingresso: posizione nell'elenco del pannello.
    start: Option<Vec<(usize, String, bool)>>,
    before: BTreeMap<u32, (u64, u64, u64)>,
    at: u64,
    past: Past,
    last: (u64, Vec<u64>, u64, u64),
}

// ---------------- misure fuori dal blocco del desktop ----------------

static WATCH: AtomicBool = AtomicBool::new(false);
static FRESH: spin::Mutex<Option<(u64, Vec<Info>)>> = spin::Mutex::new(None);
static DOOMED: spin::Mutex<Vec<(u32, String)>> = spin::Mutex::new(Vec::new());

/// Dal ciclo principale, senza il blocco del desktop: conta i processi e chiude quelli scelti.
pub fn sample() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let doomed = without_interrupts(|| core::mem::take(&mut *DOOMED.lock()));
    let now = interrupts::uptime_ms();
    if !doomed.is_empty() {
        let l = process::list();
        // Nel frattempo un numero puo' essere passato a un altro programma.
        for (pid, _) in doomed.iter().filter(|d| l.iter().any(|p| (p.pid, &p.name) == (d.0, &d.1))) {
            process::kill(*pid);
        }
        NEXT.store(now + 150, Ordering::Relaxed);
    }
    if !WATCH.load(Ordering::Relaxed) || now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 1000, Ordering::Relaxed);
    let l = process::list();
    without_interrupts(|| *FRESH.lock() = Some((now, l)));
}

/// Nomi comprensibili per i pezzi del sistema.
fn known(name: &str) -> Option<&'static str> {
    Some(match name {
        "kernel" => "Universal OS",
        "Xvfb" | "Xorg" => t("Finestre dei programmi Linux", "Windows of Linux programs"),
        "ponte" => t("Collegamento delle finestre Linux", "Linux windows bridge"),
        "openbox" => t("Gestore delle finestre Linux", "Linux window manager"),
        "osu-schede" => t("Driver delle schede", "Card drivers"),
        "osu-energia" => t("Batteria e sospensione", "Battery and suspend"),
        n if n.starts_with("wolmuti-ia") => "Wolmuti AI",
        n if n.starts_with("dbus-") => t("Messaggi tra programmi", "Messages between programs"),
        n if n.starts_with("pulse") || n.starts_with("pipewire") => t("Suono dei programmi", "Program sound"),
        "gdnc" | "gpbs" | "gdomap" => t("Servizi dei programmi Mac", "Services of Mac programs"),
        n if n.starts_with("cupsd") => t("Stampa", "Printing"),
        _ => return None,
    })
}

/// Pezzi senza i quali il computer si ferma.
fn vital(r: &Row) -> bool {
    r.key == 0 || r.pids.iter().any(|p| p.0 == 0 || crate::schede::ours(p.0) || crate::energia::awake(p.0))
}

fn percent(v: Option<u32>) -> String {
    match v {
        None => "-".into(),
        Some(0) => "0%".into(),
        Some(v) if v >= 100 => format!("{}%", (v + 5) / 10),
        Some(v) => format!("{}{}{}%", v / 10, t(",", "."), v % 10),
    }
}
fn mega(kb: u64) -> String {
    if kb >= 10 << 20 { format!("{} GB", kb >> 20) } else if kb >= 1 << 20 { format!("{}{}{} GB", kb >> 20, t(",", "."), (kb & 0xFFFFF) * 10 >> 20) } else { format!("{} MB", kb.div_ceil(1024)) }
}
fn speed(n: u64) -> String {
    if n == 0 { "0".into() } else { tendine::rate(n) }
}

impl State {
    fn list(&self) -> &[Row] {
        if self.tab == DETAILS { &self.all } else { &self.apps }
    }

    /// Le righe da mostrare; nell'ordine per nome i programmi vengono prima del sistema.
    fn shown(&self) -> Vec<&Row> {
        let f = self.find.to_lowercase();
        let mut l: Vec<&Row> = self.list().iter().filter(|r| f.is_empty() || r.name.to_lowercase().contains(&f) || r.path.to_lowercase().contains(&f) || format!("{}", r.pid) == f).collect();
        let by = self.sort[self.tab];
        l.sort_by(|a, b| {
            let name = || a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.key.cmp(&b.key));
            match (self.tab, by) {
                (_, 1) => b.cpu.cmp(&a.cpu).then_with(name),
                (_, 2) => b.mem.cmp(&a.mem).then_with(name),
                (DETAILS, 3) => a.pid.cmp(&b.pid),
                (_, 3) => b.disk.cmp(&a.disk).then_with(name),
                (_, 4) => b.net.cmp(&a.net).then_with(name),
                (DETAILS, _) => name(),
                _ => a.kind.cmp(&b.kind).then_with(name),
            }
        });
        l
    }

    fn chosen(&self) -> Option<&Row> {
        self.list().iter().find(|r| Some(r.key) == self.sel)
    }
}

// ---------------- disegno ----------------

/// Il testo finisce a `x`.
fn right(c: &mut Canvas, f: Font, x: i32, y: i32, s: &str, col: u32) {
    c.write(f, x - width(f, s), y, s, col);
}

/// Le altezze di un grafico: il minuto intero, vuoto a sinistra se e' appena cominciato.
fn curve(v: &VecDeque<u32>, top: u32, h: i32) -> Vec<i32> {
    let gap = MINUTE - v.len().min(MINUTE);
    (0..MINUTE).map(|i| i.checked_sub(gap).map_or(0, |i| (v[i].min(top) as i64 * (h - 4) as i64 * 16 / top.max(1) as i64) as i32)).collect()
}

fn plot(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, l: &[(Vec<i32>, u32, u32)]) {
    for k in 1..4 {
        c.fill_alpha(x, y + h * k / 4, w, 1, C_BORDER(), 110);
        c.fill_alpha(x + w * k / 4, y, 1, h, C_BORDER(), 110);
    }
    for (v, col, under) in l {
        c.chart(x, y, w, h, v, *col, *under);
    }
    c.rect_outline(x, y, w, h, C_BORDER());
}

const BLUE: u32 = 0x5AB4FF;
const VIOLET: u32 = 0xB08CFF;
const GREEN: u32 = 0x4CD18C;
const ORANGE: u32 = 0xFFA94D;

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    c.fill(0, 0, RAIL, h, C_SIDE());
    for (i, (name, icon)) in tabs().into_iter().enumerate() {
        let y = 14 + i as i32 * 38;
        if st.tab == i {
            c.round_rect(8, y, RAIL - 16, 34, 9, blend(C_SIDE(), acc, 55));
        }
        c.icon(icon, 18, y + 5, if st.tab == i { acc } else { C_DIM() });
        c.write(if st.tab == i { Font::Bold } else { Font::Ui }, 50, y + 9, name, C_TEXT());
        hits.push(Hit { x: 8, y, w: RAIL - 16, h: 34, a: Action::Tasks(At::Tab(i)) });
    }
    let up = interrupts::uptime_ms() / 60_000;
    let on = if up >= 60 { format!("{} h {} min", up / 60, up % 60) } else { format!("{up} min") };
    c.write(Font::Small, 18, h - 44, t("Acceso da", "On for"), C_DIM());
    c.write(Font::Small, 18, h - 26, &on, C_TEXT());
    match st.tab {
        POWER => performance(c, hits, st, RAIL + 18, w, h),
        START => startup(c, hits, st, RAIL + 18, w, h),
        _ => table(c, hits, st, RAIL + 10, w, h),
    }
}

fn table(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State, x: i32, w: i32, h: i32) {
    let acc = settings::accent();
    let details = st.tab == DETAILS;
    // Ricerca: si scrive e basta.
    let l = st.shown();
    let title = if details { tf!("{} processi", "{} processes", st.all.len()) } else { t("Che cosa è aperto", "What is open").into() };
    c.write(Font::Title, x + 8, 14, &title, C_TEXT());
    let fw = 200;
    c.round_rect(w - fw - 16, 12, fw, 28, 14, C_FIELD());
    c.icon_at(Icon::Search, w - fw - 6, 18, 16, C_DIM());
    if st.find.is_empty() {
        c.text(w - fw + 16, 18, t("Scrivi per cercare", "Type to search"), C_DIM());
    } else {
        c.text(w - fw + 16, 18, &gfx::fit(Font::Ui, &st.find, fw - 60), C_TEXT());
        c.icon_at(Icon::Close, w - 40, 18, 16, C_DIM());
        hits.push(Hit { x: w - 48, y: 12, w: 32, h: 28, a: Action::Tasks(At::Clear) });
    }
    // Colonne, da destra: (titolo, larghezza, totale).
    let past = &st.past;
    let cpu = percent(past.cpu.back().copied());
    let mem = percent(past.mem.back().copied());
    let disk = past.disk.back().map_or(0, |d| d.0 + d.1);
    let net = crate::conta::speed().now;
    let mut cols: Vec<(&str, i32, String, usize)> = vec![(t("Processore", "Processor"), 86, cpu, 1), (t("Memoria", "Memory"), 82, mem, 2)];
    if details {
        cols.push((t("Numero", "Number"), 74, String::new(), 3));
        cols.push((t("Stato", "State"), 104, String::new(), 9));
    } else {
        cols.push((t("Disco", "Disk"), 82, speed(disk), 3));
        cols.push((t("Rete", "Network"), 82, speed(net.0 + net.1), 4));
    }
    let edge = w - 18;
    let first = edge - cols.iter().map(|k| k.1).sum::<i32>();
    let by = st.sort[st.tab];
    let head = 52;
    c.write(if by == 0 { Font::Bold } else { Font::Small }, x + 10, head + 20, t("Nome", "Name"), if by == 0 { acc } else { C_DIM() });
    hits.push(Hit { x, y: head, w: first - x, h: 40, a: Action::Tasks(At::Sort(0)) });
    let mut cx = first;
    for (name, cw, total, n) in &cols {
        right(c, Font::Bold, cx + cw - 8, head + 1, total, C_TEXT());
        right(c, if by == *n { Font::Bold } else { Font::Small }, cx + cw - 8, head + 20, name, if by == *n { acc } else { C_DIM() });
        if *n < 9 {
            hits.push(Hit { x: cx, y: head, w: *cw, h: 40, a: Action::Tasks(At::Sort(*n)) });
        }
        cx += cw;
    }
    c.fill(x, head + 42, edge - x, 1, C_BORDER());
    let (top, bottom) = (head + 46, h - 48);
    // Con i titoli dei gruppi, se l'ordine e' per nome.
    let grouped = !details && by == 0;
    let mut lines: Vec<Result<&Row, (u8, usize)>> = Vec::new();
    for (i, r) in l.iter().enumerate() {
        if grouped && (i == 0 || l[i - 1].kind != r.kind) {
            lines.push(Err((r.kind, l.iter().filter(|x| x.kind == r.kind).count())));
        }
        lines.push(Ok(r));
    }
    let fit = ((bottom - top) / ROW).max(1) as usize;
    st.rows.set((lines.len(), fit));
    let scroll = st.scroll.min(lines.len().saturating_sub(fit));
    for (k, line) in lines.iter().skip(scroll).take(fit).enumerate() {
        let y = top + k as i32 * ROW;
        let r = match line {
            Err((kind, n)) => {
                let s = [t("Programmi aperti", "Open programs"), t("Programmi senza finestre", "Programs without windows"), t("Parti del sistema", "Parts of the system")][*kind as usize];
                c.write(Font::Bold, x + 10, y + 7, &format!("{s} ({n})"), acc);
                continue;
            }
            Ok(r) => *r,
        };
        let sel = st.sel == Some(r.key);
        if sel {
            c.round_rect(x, y + 1, edge - x, ROW - 2, 7, blend(C_PANEL(), acc, 60));
        }
        let mut nx = x + 10;
        if !details {
            c.tile(r.look.1, nx, y + 4, 20, r.look.0);
            nx += 30;
        }
        let name = if r.pids.len() > 1 && !details { format!("{} ({})", r.name, r.pids.len()) } else { r.name.clone() };
        c.text(nx, y + 6, &gfx::fit(Font::Ui, &name, first - nx - 8), C_TEXT());
        // Piu' un valore pesa, piu' la sua casella e' accesa.
        let heat = |v: u64, full: u64| (v.min(full) * 120 / full.max(1)) as u32 + if v > 0 { 14 } else { 0 };
        let all = crate::memory::total_pages() * 4;
        let cells: [(String, u32); 4] = [
            (percent(r.cpu), heat(r.cpu.unwrap_or(0) as u64, 600)),
            (if r.cpu.is_none() { "-".into() } else { mega(r.mem) }, heat(r.mem, all / 3)),
            if details { (format!("{}", r.pid), 0) } else { (if r.cpu.is_none() { "-".into() } else { speed(r.disk) }, heat(r.disk, 40_000_000)) },
            if details { (r.state.clone(), 0) } else { (if r.cpu.is_none() { "-".into() } else { speed(r.net) }, heat(r.net, 8_000_000)) },
        ];
        let mut cx = first;
        for ((s, a), k) in cells.iter().zip(&cols) {
            if *a > 0 {
                c.fill_alpha(cx + 1, y + 1, k.1 - 2, ROW - 2, ORANGE, *a);
            }
            right(c, if details && k.3 == 9 { Font::Small } else { Font::Ui }, cx + k.1 - 8, y + 6, s, if s == "0" || s == "0%" || s == "-" { C_DIM() } else { C_TEXT() });
            cx += k.1;
        }
        hits.push(Hit { x, y, w: edge - x, h: ROW, a: Action::Tasks(At::Pick(r.key)) });
    }
    if lines.is_empty() {
        c.text(x + 10, top + 10, if st.find.is_empty() { t("Conto i programmi…", "Counting the programs…") } else { t("Nessun programma con questo nome.", "No program with this name.") }, C_DIM());
    }
    if lines.len() > fit {
        let (track, n) = (fit as i32 * ROW, lines.len() as i32);
        let bar = (track * fit as i32 / n).max(24);
        c.round_rect(w - 9, top + (track - bar) * scroll as i32 / (n - fit as i32).max(1), 4, bar, 2, C_BORDER());
    }
    // In basso: che cosa e' scelto e che cosa si puo' fare.
    c.fill(x, h - 45, edge - x, 1, C_BORDER());
    let y = h - 35;
    let Some(r) = st.chosen() else {
        let s = if st.message.is_empty() { t("Scegli una riga per chiuderla. Ctrl+Maiusc+Esc apre questa finestra.", "Pick a row to close it. Ctrl+Shift+Esc opens this window.") } else { &st.message };
        c.write(Font::Small, x + 8, y + 6, &gfx::fit(Font::Small, s, edge - x - 16), C_DIM());
        return;
    };
    let mut bx = edge;
    let mut put = |c: &mut Canvas, label: &str, a: At, main: bool| {
        bx -= text_width(label) + 20;
        button(c, hits, bx, y, label, Action::Tasks(a), main);
        bx -= 8;
    };
    let note = if st.ask {
        put(c, t("Annulla", "Cancel"), At::No, false);
        put(c, t("Termina lo stesso", "End anyway"), At::Sure, true);
        t("È una parte del sistema: i programmi aperti potrebbero chiudersi.", "This is part of the system: open programs may close.").into()
    } else if vital(r) {
        t("Serve al computer: non si può chiudere.", "The computer needs it: it cannot be closed.").into()
    } else {
        put(c, if r.key & OWN != 0 { t("Chiudi", "Close") } else { t("Termina", "End task") }, At::End, true);
        if !r.wins.is_empty() {
            put(c, t("Porta davanti", "Bring to front"), At::Front, false);
        }
        if !details && r.key & OWN == 0 {
            put(c, t("Dettagli", "Details"), At::Details, false);
        }
        if !st.message.is_empty() { st.message.clone() } else if r.path.is_empty() { r.name.clone() } else { r.path.clone() }
    };
    c.write(Font::Small, x + 8, y + 6, &gfx::fit(Font::Small, &note, bx - x - 8), if st.ask { C_WARN() } else { C_DIM() });
}

fn performance(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State, x: i32, w: i32, h: i32) {
    let p = &st.past;
    let net = crate::conta::speed();
    let (used, all) = memory_now();
    let disk = p.disk.back().copied().unwrap_or_default();
    let top_disk = p.disk.iter().map(|d| d.0.max(d.1)).max().unwrap_or(0).max(1_000_000);
    let top_net = net.past.iter().map(|d| d.0.max(d.1)).max().unwrap_or(0).max(100_000);
    let pick = |l: &VecDeque<(u64, u64)>, second: bool, top: u64| l.iter().map(|d| ((if second { d.1 } else { d.0 }) * 1000 / top) as u32).collect::<VecDeque<u32>>();
    let (dr, dw) = (pick(&p.disk, false, top_disk), pick(&p.disk, true, top_disk));
    let (nr, nw) = (pick(&net.past, false, top_net), pick(&net.past, true, top_net));
    let curves = |i: usize, h: i32| match i {
        0 => vec![(curve(&p.cpu, 1000, h), BLUE, 70)],
        1 => vec![(curve(&p.mem, 1000, h), VIOLET, 70)],
        2 => vec![(curve(&dw, 1000, h), C_DIM(), 0), (curve(&dr, 1000, h), GREEN, 70)],
        _ => vec![(curve(&nw, 1000, h), C_DIM(), 0), (curve(&nr, 1000, h), ORANGE, 70)],
    };
    let now = percent(p.cpu.back().copied());
    let tiles = [
        (t("Processore", "Processor"), now.clone(), BLUE),
        (t("Memoria", "Memory"), format!("{} / {}", mega(used), mega(all)), VIOLET),
        (t("Disco", "Disk"), tendine::rate(disk.0 + disk.1), GREEN),
        (t("Rete", "Network"), tendine::rate(net.now.0 + net.now.1), ORANGE),
    ];
    let tw = 188;
    for (i, (name, v, col)) in tiles.iter().enumerate() {
        let y = 16 + i as i32 * 78;
        if st.graph == i {
            c.round_rect(x - 6, y, tw, 70, 10, blend(C_PANEL(), *col, 45));
        }
        plot(c, x + 4, y + 12, 62, 46, &curves(i, 46));
        c.write(Font::Bold, x + 76, y + 14, name, C_TEXT());
        c.write(Font::Small, x + 76, y + 36, &gfx::fit(Font::Small, v, tw - 88), C_DIM());
        hits.push(Hit { x: x - 6, y, w: tw, h: 70, a: Action::Tasks(At::Graph(i)) });
    }
    let (gx, gw) = (x + tw + 14, w - x - tw - 34);
    let g = st.graph.min(3);
    let (name, value, col) = &tiles[g];
    c.write(Font::Title, gx, 16, name, C_TEXT());
    right(c, Font::Title, gx + gw, 16, if g == 1 { "" } else { value }, *col);
    if g == 1 {
        right(c, Font::Title, gx + gw, 16, &percent(p.mem.back().copied()), *col);
    }
    let gh = (h - 300).clamp(110, 230);
    let gy = 68;
    let sub = match g {
        0 => crate::proc::cpu().1.trim().into(),
        1 => mega(all),
        2 => tf!("Scala: {}", "Scale: {}", tendine::rate(top_disk)),
        _ => tf!("Scala: {}", "Scale: {}", tendine::rate(top_net)),
    };
    c.write(Font::Small, gx, 46, &gfx::fit(Font::Small, &sub, gw), C_DIM());
    plot(c, gx, gy, gw, gh, &curves(g, gh));
    c.write(Font::Small, gx, gy + gh + 5, t("60 secondi", "60 seconds"), C_DIM());
    right(c, Font::Small, gx + gw, gy + gh + 5, t("adesso", "now"), C_DIM());
    let mut y = gy + gh + 30;
    let mut facts: Vec<(&str, String)> = Vec::new();
    match g {
        0 => {
            // Un trattino per ogni core.
            let n = p.cores.len().max(1) as i32;
            let per = if n > 16 { 16 } else { n };
            let cw = (gw - (per - 1) * 6) / per;
            for (i, v) in p.cores.iter().take(32).enumerate() {
                let (bx, by) = (gx + (i as i32 % per) * (cw + 6), y + i as i32 / per * 22);
                c.round_rect(bx, by, cw, 14, 4, C_BORDER());
                c.round_rect(bx, by, (cw * (*v).min(1000) as i32 / 1000).max(3), 14, 4, BLUE);
            }
            y += (n.min(32) + per - 1) / per * 22 + 8;
            facts.push((t("Core", "Cores"), format!("{n}")));
            facts.push((t("Velocità", "Speed"), format!("{} MHz", crate::time::mhz())));
            facts.push((t("Processi", "Processes"), format!("{}", st.all.len())));
            facts.push((t("Thread", "Threads"), format!("{}", st.all.iter().map(|r| r.threads).sum::<usize>())));
        }
        1 => {
            let cache = crate::fs::cached_pages() * 4;
            facts.push((t("In uso", "In use"), mega(used)));
            facts.push((t("Libera", "Free"), mega(all.saturating_sub(used))));
            facts.push((t("File tenuti pronti", "Files kept ready"), mega(cache)));
            facts.push((t("Totale", "Total"), mega(all)));
        }
        2 => {
            facts.push((t("Lettura", "Reading"), tendine::rate(disk.0)));
            facts.push((t("Scrittura", "Writing"), tendine::rate(disk.1)));
            let m = &crate::ide::MOVED;
            facts.push((t("Letti dall'accensione", "Read since power on"), human(m[0].load(Ordering::Relaxed))));
            facts.push((t("Scritti dall'accensione", "Written since power on"), human(m[1].load(Ordering::Relaxed))));
        }
        _ => {
            let k = crate::conta::totals();
            facts.push((t("Ricezione", "Download"), tendine::rate(net.now.0)));
            facts.push((t("Invio", "Upload"), tendine::rate(net.now.1)));
            facts.push((t("Ricevuti dall'accensione", "Received since power on"), human(k[1])));
            facts.push((t("Inviati dall'accensione", "Sent since power on"), human(k[3])));
        }
    }
    for (i, (k, v)) in facts.iter().enumerate() {
        let (fx, fy) = (gx + (i as i32 % 2) * (gw / 2), y + i as i32 / 2 * 46);
        c.write(Font::Small, fx, fy, k, C_DIM());
        c.write(Font::Bold, fx, fy + 17, v, C_TEXT());
    }
}

fn startup(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State, x: i32, w: i32, h: i32) {
    c.write(Font::Title, x, 14, t("Si aprono quando entri", "Open when you sign in"), C_TEXT());
    c.write(Font::Small, x, 44, t("Meno programmi sono accesi qui, prima il computer è pronto.", "The fewer programs are on here, the sooner the computer is ready."), C_DIM());
    let Some(l) = &st.start else {
        c.text(x, 80, t("Leggo l'elenco dei programmi…", "Reading the list of programs…"), C_DIM());
        return;
    };
    if l.is_empty() {
        c.text(x, 80, t("Non c'è ancora nessun programma installato.", "No program is installed yet."), C_DIM());
    }
    let (top, row) = (74, 40);
    let fit = ((h - top - 12) / row).max(1) as usize;
    st.rows.set((l.len(), fit));
    let scroll = st.scroll.min(l.len().saturating_sub(fit));
    for (k, (i, name, on)) in l.iter().skip(scroll).take(fit).enumerate() {
        let y = top + k as i32 * row;
        c.text(x, y + 11, &gfx::fit(Font::Ui, name, w - x - 100), C_TEXT());
        pannello::toggle(c, hits, w - 62, y + 9, *on, pannello::Pa::Auto(*i));
        c.fill_alpha(x, y + row - 1, w - x - 20, 1, C_BORDER(), 150);
    }
}

/// Memoria usata e totale, in KB.
fn memory_now() -> (u64, u64) {
    let all = crate::memory::total_pages() * 4;
    (all.saturating_sub(crate::memory::free_pages() * 4), all)
}

// ---------------- azioni ----------------

impl Gui {
    pub(super) fn tasks_open(&mut self) {
        let s = &mut self.tasks;
        (s.ask, s.sel, s.scroll) = (false, None, 0);
        s.message.clear();
        s.find.clear();
        WATCH.store(true, Ordering::Relaxed);
    }

    /// Una volta al secondo: i grafici crescono sempre, l'elenco solo se la finestra si vede.
    pub(super) fn tasks_tick(&mut self, now: u64) {
        let seen = self.windows[self.index_of(Kind::Processes)].visible;
        WATCH.store(seen, Ordering::Relaxed);
        let s = &mut self.tasks;
        let cores = process::busy();
        let m = &crate::ide::MOVED;
        let (r, w) = (m[0].load(Ordering::Relaxed), m[1].load(Ordering::Relaxed));
        let span = now.saturating_sub(s.last.0).max(1);
        if s.last.0 != 0 && s.last.1.len() == cores.len() {
            s.past.cores = cores.iter().zip(&s.last.1).map(|(a, b)| (a.saturating_sub(*b) / 1000 / span).min(1000) as u32).collect();
            let all = s.past.cores.iter().sum::<u32>() / cores.len() as u32;
            s.past.cpu.push_back(all);
            s.past.disk.push_back((r.saturating_sub(s.last.2) * 1000 / span, w.saturating_sub(s.last.3) * 1000 / span));
            let (used, total) = memory_now();
            s.past.mem.push_back((used * 1000 / total.max(1)) as u32);
            while s.past.cpu.len() > MINUTE {
                s.past.cpu.pop_front();
                s.past.disk.pop_front();
                s.past.mem.pop_front();
            }
        }
        s.last = (now, cores, r, w);
        if seen {
            self.tasks_list();
        }
    }

    fn tasks_list(&mut self) {
        if self.tasks.tab == START {
            match &self.panel.programs {
                None => self.jobs.programs = true,
                Some(l) => {
                    let auto = SETTINGS.lock().autostart.clone();
                    let mut v: Vec<_> = l.iter().enumerate().map(|(i, p)| (i, p.name.clone(), auto.contains(&p.id))).collect();
                    v.sort_by_key(|p| !p.2);
                    self.tasks.start = Some(v);
                }
            }
        }
        let Some((at, l)) = FRESH.lock().take() else { return };
        let span = at.saturating_sub(self.tasks.at).max(1);
        let cores = crate::gdt::NCPU.load(Ordering::Relaxed).max(1) as u64;
        let first = self.tasks.before.is_empty();
        let mut wins: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (i, w) in self.windows.iter().enumerate() {
            if w.is_app() && w.xid != 0 && w.parent == 0 && w.flags & F_OVERRIDE == 0 && !w.title.is_empty() {
                // Chi non dice il suo processo si riconosce dal nome del programma nel titolo.
                let title = w.title.to_lowercase();
                let pid = if w.pid != 0 { w.pid } else { l.iter().find(|p| p.app.as_ref().is_some_and(|n| title.contains(&n.to_lowercase()))).map_or(u32::MAX, |p| p.pid) };
                wins.entry(pid).or_default().push(i);
            }
        }
        let index: BTreeMap<u32, &Info> = l.iter().map(|p| (p.pid, p)).collect();
        let with_win: Vec<u32> = wins.keys().copied().collect();
        let mut all: Vec<Row> = Vec::with_capacity(l.len());
        let mut groups: BTreeMap<u32, Row> = BTreeMap::new();
        for p in l.iter().filter(|p| p.state != "terminato") {
            let old = self.tasks.before.get(&p.pid).copied().unwrap_or(if first { (p.cpu_ms, p.io, p.net) } else { (0, 0, 0) });
            let mine = wins.remove(&p.pid).unwrap_or_default();
            let row = Row {
                key: p.pid, pid: p.pid, name: if p.pid == 0 { "Universal OS".into() } else { p.name.clone() }, kind: 0, look: (0x8A94A6, Icon::Gear),
                cpu: Some((p.cpu_ms.saturating_sub(old.0) * 1000 / span / cores).min(1000) as u32),
                mem: p.mem_kb, disk: p.io.saturating_sub(old.1) * 1000 / span, net: p.net.saturating_sub(old.2) * 1000 / span,
                pids: vec![(p.pid, p.name.clone())], wins: mine.clone(), path: p.exe.clone(), state: err(p.state), uid: p.uid, threads: p.threads,
            };
            // Android e' un programma solo, con tutti i suoi pezzi.
            let key = if p.droid { u32::MAX >> 1 } else { family(p, &index, &with_win) };
            let nice = if p.droid { Some("Android".into()) } else { p.app.clone().or_else(|| known(&p.name).map(String::from)) };
            match groups.get_mut(&key) {
                Some(g) => {
                    g.cpu = Some(g.cpu.unwrap_or(0) + row.cpu.unwrap_or(0));
                    g.mem += row.mem;
                    g.disk += row.disk;
                    g.net += row.net;
                    g.threads += row.threads;
                    g.pids.push((p.pid, p.name.clone()));
                    g.wins.extend(mine);
                    if g.kind == 2 && p.app.is_some() && !p.droid {
                        (g.kind, g.name, g.path) = (1, p.app.clone().unwrap(), p.exe.clone());
                    }
                }
                None => {
                    let kind = if p.app.is_some() && !p.droid { 1 } else { 2 };
                    let name = nice.unwrap_or_else(|| p.name.clone());
                    groups.insert(key, Row { key, kind, name, pids: vec![(p.pid, p.name.clone())], wins: mine, path: p.exe.clone(), ..row_of(&row) });
                }
            }
            all.push(row);
        }
        let mut apps: Vec<Row> = Vec::new();
        for (_, mut g) in groups {
            if let Some(&i) = g.wins.first() {
                g.kind = 0;
                g.look = self.face(i);
            } else if g.kind == 1 {
                g.look = (0x7CB8FF, Icon::Grid);
            } else if g.key == 0 {
                g.look = (settings::accent(), Icon::Shield);
            }
            apps.push(g);
        }
        // Finestre senza un processo riconosciuto, e quelle del sistema stesso.
        let lost: Vec<usize> = wins.into_values().flatten().collect();
        let ours = self.windows.iter().enumerate().filter(|(_, w)| {
            !w.is_app() && (w.visible) && !matches!(w.kind, Kind::Processes | Kind::Login | Kind::Orbita | Kind::Net | Kind::Energy | Kind::Hello | Kind::Dialog)
        });
        for i in ours.map(|w| w.0).chain(lost).collect::<Vec<_>>() {
            apps.push(Row {
                key: OWN | i as u32, pid: 0, name: self.windows[i].title.clone(), kind: 0, look: self.face(i), cpu: None, mem: 0, disk: 0, net: 0,
                pids: Vec::new(), wins: vec![i], path: String::new(), state: String::new(), uid: 0, threads: 0,
            });
        }
        let s = &mut self.tasks;
        s.before = l.iter().map(|p| (p.pid, (p.cpu_ms, p.io, p.net))).collect();
        (s.at, s.apps, s.all) = (at, apps, all);
        if s.sel.is_some() && s.chosen().is_none() {
            (s.sel, s.ask) = (None, false);
        }
    }

    pub(super) fn tasks_scroll(&mut self, by: i32) {
        let (n, fit) = self.tasks.rows.get();
        self.tasks.scroll = (self.tasks.scroll as i32 - by).clamp(0, n.saturating_sub(fit) as i32) as usize;
        self.stale(Kind::Processes);
    }

    pub(super) fn tasks_menu(&mut self, key: u32) -> Vec<tasto::Item> {
        self.tasks_act(At::Pick(key));
        let mut l = Vec::new();
        let Some(r) = self.tasks.chosen() else { return l };
        if !r.wins.is_empty() {
            l.push(tasto::item(Icon::Grid, t("Porta davanti", "Bring to front"), "", Action::Tasks(At::Front)));
            l.push(tasto::item(Icon::Close, t("Chiudi la finestra", "Close the window"), "", Action::Tasks(At::Close)));
        }
        if r.key & OWN == 0 {
            if self.tasks.tab == APPS {
                l.push(tasto::item(Icon::Table, t("Dettagli", "Details"), "", Action::Tasks(At::Details)));
            }
            if !vital(r) {
                l.push(tasto::item(Icon::Trash, t("Termina", "End task"), t("Canc", "Del"), Action::Tasks(At::End)));
            }
        }
        l
    }

    pub(super) fn tasks_act(&mut self, a: At) {
        let s = &mut self.tasks;
        if !matches!(a, At::Sure | At::End) {
            s.ask = false;
        }
        s.message.clear();
        match a {
            At::Tab(i) => {
                (s.tab, s.scroll, s.sel) = (i, 0, None);
                self.tasks_list();
            }
            At::Sort(n) => {
                s.sort[s.tab] = if s.sort[s.tab] == n { 0 } else { n };
                s.scroll = 0;
            }
            At::Pick(k) => s.sel = Some(k),
            At::Graph(i) => s.graph = i,
            At::Clear => (s.find, s.scroll) = (String::new(), 0),
            At::No => {}
            At::Front | At::Close => {
                if let Some(i) = s.chosen().and_then(|r| r.wins.first().copied()) {
                    if a == At::Front { self.bring(i) } else { self.close(i) }
                }
            }
            At::Details => {
                let pid = s.chosen().and_then(|r| r.pids.first()).map(|p| p.0);
                (s.tab, s.sel) = (DETAILS, pid);
                s.find.clear();
                // La riga scelta deve vedersi.
                let at = s.shown().iter().position(|r| Some(r.key) == pid).unwrap_or(0);
                s.scroll = at.saturating_sub(4);
            }
            At::End | At::Sure => {
                let Some(r) = s.chosen() else { return };
                if r.key & OWN != 0 {
                    let i = r.wins[0];
                    s.sel = None;
                    self.close(i);
                } else if vital(r) {
                } else if a == At::End && r.kind == 2 && s.tab == APPS || a == At::End && s.tab == DETAILS && known(&r.name).is_some() {
                    s.ask = true;
                } else {
                    let (name, pids) = (r.name.clone(), r.pids.clone());
                    DOOMED.lock().extend(pids);
                    s.message = tf!("{} è stato chiuso.", "{} was closed.", name);
                    (s.sel, s.ask) = (None, false);
                }
            }
        }
        self.stale(Kind::Processes);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn tasks_key(&mut self, key: &DecodedKey) {
        let s = &mut self.tasks;
        if s.tab != APPS && s.tab != DETAILS {
            return;
        }
        let step = match key {
            DecodedKey::RawKey(KeyCode::ArrowDown) => 1,
            DecodedKey::RawKey(KeyCode::ArrowUp) => -1,
            DecodedKey::RawKey(KeyCode::PageDown) => 12,
            DecodedKey::RawKey(KeyCode::PageUp) => -12,
            DecodedKey::RawKey(KeyCode::Delete) | DecodedKey::Unicode('\u{7f}') => return self.tasks_act(At::End),
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => return self.tasks_act(At::Front),
            DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => {
                if s.ask { s.ask = false } else if !s.find.is_empty() { s.find.clear() } else { s.sel = None }
                0
            }
            DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) => {
                s.find.pop();
                0
            }
            DecodedKey::Unicode(c) if !c.is_control() && s.find.len() < 40 => {
                s.find.push(*c);
                (s.scroll, s.ask, s.sel) = (0, false, None);
                0
            }
            _ => 0,
        };
        if step != 0 {
            let l: Vec<u32> = s.shown().iter().map(|r| r.key).collect();
            if !l.is_empty() {
                let at = l.iter().position(|k| Some(*k) == s.sel).map_or(if step > 0 { 0 } else { l.len() as i32 - 1 }, |i| (i as i32 + step).clamp(0, l.len() as i32 - 1)) as usize;
                (s.sel, s.ask) = (Some(l[at]), false);
                let fit = s.rows.get().1.saturating_sub(4).max(1);
                s.scroll = s.scroll.clamp(at.saturating_sub(fit), at);
            }
        }
        self.stale(Kind::Processes);
    }
}

/// Il capofamiglia: un programma si conta insieme agli aiutanti che ha avviato. I servizi del sistema,
/// i programmi con una finestra propria e quelli con un altro nome stanno da soli.
fn family(p: &Info, all: &BTreeMap<u32, &Info>, wins: &[u32]) -> u32 {
    let mut p = p;
    for _ in 0..12 {
        if known(&p.name).is_some() && p.app.is_none() || wins.contains(&p.pid) {
            break;
        }
        // Chi ha perso il padre resta con il suo gruppo.
        let up = all.get(&p.ppid).filter(|u| u.pid > 1).or_else(|| all.get(&p.group).filter(|u| u.pid > 1 && u.pid != p.pid));
        match up {
            Some(u) if known(&u.name).is_none() && !u.droid && (p.app.is_none() || p.app == u.app) => p = u,
            _ => break,
        }
    }
    p.pid
}

/// Copia delle misure di una riga, senza i nomi.
fn row_of(r: &Row) -> Row {
    Row { name: String::new(), pids: Vec::new(), wins: Vec::new(), path: String::new(), state: String::new(), ..*r }
}
