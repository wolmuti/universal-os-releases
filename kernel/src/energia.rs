//! Batteria, alimentatore, coperchio, tasti, luminosita', touchpad e sospensione.
//!
//! Il firmware descrive tutto questo con un programma suo (ACPI): lo esegue `osu-energia`, fuori dal nucleo,
//! con il codice di riferimento di Intel. Attraverso `/dev/osu-energia`, che solo lui puo' aprire, legge porte,
//! registri e memoria del firmware, e ci racconta quello che trova, una riga per volta.
//!
//! La sospensione e' leggera: schermo spento, programmi fermi e processore nel suo sonno piu' profondo.
//! Quella che toglie corrente a tutto spegne anche la scheda video, e senza il suo driver non si riaccenderebbe.

use crate::errno::*;
use crate::fs::{self, Node};
use crate::lingua::t;
use crate::mm;
use crate::ospite::Pointer;
use crate::paging::{PCD, PWT};
use crate::pci::{self, Device};
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake};
use crate::settings::SETTINGS;
use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;
use x86_64::instructions::port::Port;

pub const PROGRAM: &str = "/usr/local/bin/osu-energia";

#[derive(Clone, Default)]
pub struct Battery {
    /// -1 assente, 0 ferma, 1 si scarica, 2 si carica.
    pub state: i32,
    /// Milliwattora (o milliamperora); -1 se il firmware non lo sa.
    pub now: i64,
    pub full: i64,
    pub design: i64,
    pub rate: i64,
    pub cycles: i64,
    pub name: String,
}

#[derive(Clone)]
pub struct State {
    pub ready: bool,
    pub batteries: Vec<Battery>,
    /// Collegato alla corrente?
    pub mains: Option<bool>,
    pub open: Option<bool>,
    /// 0..100, e chi la regola: "intel", "firmware" o "no".
    pub light: i32,
    pub how: String,
    pub pads: i32,
    pub screens: i32,
    /// Le note del programma, per il resoconto di prova.
    pub notes: Vec<String>,
}

static STATE: Mutex<State> = Mutex::new(State { ready: false, batteries: Vec::new(), mains: None, open: None, light: -1, how: String::new(), pads: 0, screens: 0, notes: Vec::new() });
static OUT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static MOVES: Mutex<Vec<Pointer>> = Mutex::new(Vec::new());
static OUTQ: WaitQueue = WaitQueue::new();
static DRIVER: AtomicU32 = AtomicU32::new(0);
/// Cambia quando cambia qualcosa da mostrare.
pub static CHANGES: AtomicU64 = AtomicU64::new(0);
/// Tasti e coperchio, da trattare nel ciclo principale.
static EVENTS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
/// Quanto dell'immagine arriva allo schermo, su 256: per chi non ha la luce regolabile.
pub static DIM: AtomicU32 = AtomicU32::new(256);
static ASLEEP: AtomicBool = AtomicBool::new(false);
static WOKEN: AtomicBool = AtomicBool::new(false);
static SINCE: AtomicU64 = AtomicU64::new(0);
static OFF: AtomicBool = AtomicBool::new(false);

pub fn state() -> State {
    without_interrupts(|| STATE.lock().clone())
}

/// Tutte le batterie insieme: percento, si carica, minuti che mancano (alla fine o alla carica piena).
pub fn charge() -> Option<(u32, bool, Option<u32>)> {
    let s = state();
    let l: Vec<&Battery> = s.batteries.iter().filter(|b| b.state >= 0 && b.now >= 0 && b.full > 0).collect();
    if l.is_empty() {
        return None;
    }
    let sum = |f: fn(&Battery) -> i64| l.iter().map(|b| f(b).max(0)).sum::<i64>();
    let (now, full, rate) = (sum(|b| b.now), sum(|b| b.full), sum(|b| b.rate));
    let up = l.iter().any(|b| b.state == 2) || s.mains == Some(true);
    let down = l.iter().any(|b| b.state == 1);
    let left = if up { (full - now).max(0) } else { now };
    let mins = (rate > 0 && (down || left > 0)).then(|| (left * 60 / rate) as u32).filter(|m| *m > 0 && *m < 48 * 60);
    Some(((now * 100 / full).clamp(0, 100) as u32, up, mins))
}

/// Avvia il programma. Si chiama all'avvio, quando i programmi sono pronti.
pub fn start() {
    let r = crate::smp::with_bkl(|| crate::launch::start(&[PROGRAM], "/", None, None, &["HOME=/", "PATH=/usr/bin"], 0));
    match r {
        Ok(pid) => DRIVER.store(pid, Ordering::Relaxed),
        Err(e) => crate::serial_log(format_args!("[energia] {e}")),
    }
}

/// Il programma e' finito: quello che sapeva non vale piu'.
pub fn ended(pid: u32) {
    if pid == 0 || DRIVER.load(Ordering::Relaxed) != pid {
        return;
    }
    crate::serial_log(format_args!("[energia] il programma si e' chiuso"));
    without_interrupts(|| {
        let mut s = STATE.lock();
        (s.ready, s.mains, s.open, s.light) = (false, None, None, -1);
        s.batteries.clear();
        s.notes.push("osu-energia si e' chiuso".into());
    });
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// Questo programma continua anche mentre gli altri dormono.
pub fn awake(pid: u32) -> bool {
    pid == DRIVER.load(Ordering::Relaxed)
}

// ---------------- /dev/osu-energia ----------------

pub fn open() -> Result<(), i32> {
    let d = DRIVER.load(Ordering::Relaxed);
    // La prima apertura arriva prima che `start` abbia scritto il numero.
    let ok = process::proc().uid == 0 && process::proc().exe == PROGRAM && (d == 0 || d == process::cur_proc().pid);
    if ok { Ok(()) } else { Err(EACCES) }
}

/// Tabelle del firmware e registri delle schede, mai la memoria dei programmi.
pub fn page(at: u64) -> Option<u64> {
    (at < 1 << 46 && !crate::memory::usable(at)).then_some(at & !0xFFF | PCD | PWT)
}
pub fn node() -> Arc<Node> {
    Node::new(fs::Kind::Dev(fs::Dev::Energia), 0o20600)
}

pub fn ioctl(cmd: u32, a: u64) -> Result<u64, i32> {
    if cmd != 0x4F53_0101 {
        return Err(ENOTTY);
    }
    let mut b = [0u8; 24];
    mm::copy_in(&mut b, a)?;
    let u32a = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u64a = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let (what, n, at, v) = (u32a(0), u32a(4), u64a(8), u64a(16));
    let port = at as u16;
    let card = || Device { bus: (at >> 20) as u8, dev: (at >> 15 & 31) as u8, func: (at >> 12 & 7) as u8, ..Default::default() };
    if !matches!(n, 1 | 2 | 4 | 8) || n == 8 && what != 0 {
        return Err(EINVAL);
    }
    let mut out = v;
    match what {
        0 => out = crate::acpi::root(),
        1 if at < 0x1_0000 => unsafe {
            out = match n {
                1 => Port::<u8>::new(port).read() as u64,
                2 => Port::<u16>::new(port).read() as u64,
                _ => Port::<u32>::new(port).read() as u64,
            }
        },
        2 if at < 0x1_0000 => unsafe {
            match n {
                1 => Port::<u8>::new(port).write(v as u8),
                2 => Port::<u16>::new(port).write(v as u16),
                _ => Port::<u32>::new(port).write(v as u32),
            }
        },
        // Oltre i primi 256 byte serve un'altra strada: come se la scheda non rispondesse.
        3 if at & 0xFFF >= 0x100 => out = !0 >> (64 - 8 * n),
        3 => out = pci::read(&card(), at as u8, n as usize) as u64,
        4 if at & 0xFFF >= 0x100 => {}
        4 => pci::write(&card(), at as u8, n as usize, v as u32),
        _ => return Err(EINVAL),
    }
    mm::copy_out(a + 16, &out.to_le_bytes())?;
    Ok(0)
}

fn waiting() -> bool {
    without_interrupts(|| !OUT.lock().is_empty())
}

pub fn read(a: u64, n: usize, nb: bool) -> Result<usize, i32> {
    loop {
        if let Some(s) = without_interrupts(|| OUT.lock().pop_front()) {
            let k = s.len().min(n);
            mm::copy_out(a, &s.as_bytes()[..k])?;
            return Ok(k);
        }
        if nb {
            return Err(EAGAIN);
        }
        if OUTQ.wait(NO_DEADLINE, waiting) == Wake::Signal {
            return Err(ERESTART);
        }
    }
}
pub fn poll_file(w: Option<(usize, u64)>) -> u32 {
    if let Some(w) = w {
        OUTQ.add(w);
    }
    4 | waiting() as u32
}
pub fn events() -> u64 {
    OUTQ.events.load(Ordering::Relaxed)
}

/// Un comando per il programma: lo sveglia chi gestisce i timer, che ha gia' il blocco del nucleo.
fn say(s: String) {
    without_interrupts(|| OUT.lock().push_back(s));
    ALARM.store(true, Ordering::Release);
    process::due_now();
}
/// Chiamata da chi gestisce i timer, con il blocco del nucleo.
pub fn wake() {
    if ALARM.swap(false, Ordering::AcqRel) {
        OUTQ.wake_all();
    }
}
static ALARM: AtomicBool = AtomicBool::new(false);

pub fn write(a: u64, n: usize) -> Result<usize, i32> {
    let v = mm::read_vec(a, n.min(1024))?;
    match v.first() {
        Some(b'M') if v.len() == 21 => {
            let g = |i: usize| i32::from_le_bytes(v[1 + 4 * i..5 + 4 * i].try_into().unwrap());
            let (x, y, wheel, keys) = (g(0), g(1), g(2), g(4) as u8);
            // 0x7FFF al posto della rotellina: posizione su uno schermo tattile.
            let p = if wheel == 0x7FFF { Pointer { x: x.clamp(0, 65535) as u32, y: y.clamp(0, 65535) as u32, buttons: Some(keys), ..Default::default() } } else { Pointer { step: Some((x, y)), wheel, buttons: Some(keys), ..Default::default() } };
            without_interrupts(|| {
                let mut l = MOVES.lock();
                if l.len() < 256 {
                    l.push(p);
                }
            });
            process::input_event();
        }
        Some(b'T') => {
            let s = String::from_utf8_lossy(&v[1..]);
            news(&s.trim_end_matches('\0').split('\t').collect::<Vec<_>>());
            CHANGES.fetch_add(1, Ordering::Relaxed);
        }
        Some(b'N') => {
            let s: String = String::from_utf8_lossy(&v[1..]).chars().filter(|c| !c.is_control()).collect();
            crate::serial_log(format_args!("[energia] {s}"));
            without_interrupts(|| {
                let l = &mut STATE.lock().notes;
                if l.len() < 80 {
                    l.push(s);
                }
            });
        }
        _ => return Err(EINVAL),
    }
    Ok(n)
}

fn news(f: &[&str]) {
    let num = |i: usize| f.get(i).and_then(|x| x.parse::<i64>().ok()).unwrap_or(-1);
    crate::serial_log(format_args!("[energia] {}", f.join(" ")));
    let event = |e| without_interrupts(|| EVENTS.lock().push(e));
    without_interrupts(|| {
        let mut s = STATE.lock();
        match f[0] {
            "pronto" => s.ready = true,
            "batteria" => {
                let i = num(1).clamp(0, 3) as usize;
                if s.batteries.len() <= i {
                    s.batteries.resize(i + 1, Battery { state: -1, ..Default::default() });
                }
                s.batteries[i] = Battery { state: num(2) as i32, now: num(3), full: num(4), design: num(5), rate: num(6), cycles: num(7), name: f.get(10).unwrap_or(&"").trim().to_string() };
            }
            "rete" => s.mains = Some(num(1) == 1),
            "coperchio" => {
                let open = num(1) == 1;
                if s.open.is_some_and(|o| o != open) {
                    drop(s);
                    event(if open { "aperto" } else { "chiuso" });
                    s = STATE.lock();
                }
                s.open = Some(open);
            }
            "luce" => {
                let first = s.how.is_empty();
                (s.light, s.how) = (num(1) as i32, f.get(2).unwrap_or(&"").to_string());
                if first && s.light >= 0 {
                    drop(s);
                    event("luce");
                }
            }
            "tocco" => (s.pads, s.screens) = (num(1) as i32, num(2) as i32),
            "tasto" => {
                drop(s);
                event(match f.get(1).copied().unwrap_or("") {
                    "spegni" => "spegni",
                    "sospendi" => "sospendi",
                    "luce+" => "luce+",
                    "luce-" => "luce-",
                    _ => return,
                });
            }
            "fatto" => OFF.store(true, Ordering::Release),
            _ => {}
        }
    });
    process::input_event();
}

/// I movimenti del touchpad e dello schermo tattile.
pub fn pointer() -> Vec<Pointer> {
    without_interrupts(|| core::mem::take(&mut *MOVES.lock()))
}

// ---------------- luminosita' ----------------

/// La luce dello schermo, se c'e' modo di regolarla: 5..100.
pub fn light() -> Option<u32> {
    let s = state();
    if s.light >= 0 {
        return Some((s.light as u32).clamp(5, 100));
    }
    // Un portatile con una grafica che non si sa regolare: si scurisce l'immagine.
    (!s.batteries.is_empty()).then(|| (DIM.load(Ordering::Relaxed) * 100 / 256).max(5))
}

pub fn set_light(p: u32) {
    let p = p.clamp(5, 100);
    let real = without_interrupts(|| {
        let mut s = STATE.lock();
        if s.light >= 0 {
            s.light = p as i32;
        }
        s.light >= 0
    });
    if real {
        // Trascinando arrivano molti valori: conta l'ultimo.
        without_interrupts(|| OUT.lock().retain(|x| !x.starts_with("luce")));
        say(alloc::format!("luce\t{p}"));
    } else {
        DIM.store((p.max(20) * 256).div_ceil(100), Ordering::Relaxed);
    }
    SETTINGS.lock().light = p;
}

// ---------------- sospensione ----------------

pub fn asleep() -> bool {
    ASLEEP.load(Ordering::Acquire)
}

/// Un tasto o un clic mentre si dorme: sveglia. Anche con gli interrupt spenti.
pub fn stir() {
    if asleep() && crate::interrupts::uptime_ms() > SINCE.load(Ordering::Relaxed) + 800 {
        WOKEN.store(true, Ordering::Release);
    }
}

/// Va a dormire: il desktop ha gia' oscurato lo schermo e chiesto la password.
pub fn sleep() {
    crate::store::flush();
    SINCE.store(crate::interrupts::uptime_ms(), Ordering::Relaxed);
    WOKEN.store(false, Ordering::Release);
    ASLEEP.store(true, Ordering::Release);
    say("dormi".into());
    crate::interrupts::slow(true);
    crate::serial_log(format_args!("[energia] sospeso"));
}

/// Dal ciclo principale: vero quando e' ora di svegliarsi.
pub fn wake_up() -> bool {
    if !asleep() || !WOKEN.swap(false, Ordering::AcqRel) {
        return false;
    }
    ASLEEP.store(false, Ordering::Release);
    say("sveglia".into());
    crate::interrupts::slow(false);
    crate::smp::with_bkl(process::thaw);
    crate::serial_log(format_args!("[energia] sveglio dopo {} s", (crate::interrupts::uptime_ms() - SINCE.load(Ordering::Relaxed)) / 1000));
    true
}

/// Prima di togliere corrente il firmware si prepara; non si aspetta piu' di due secondi.
pub fn before_off() {
    if !state().ready {
        return;
    }
    OFF.store(false, Ordering::Release);
    say("spegni".into());
    let end = crate::interrupts::uptime_ms() + 2000;
    while !OFF.load(Ordering::Acquire) && crate::interrupts::uptime_ms() < end {
        process::relax();
    }
}

/// Quello che il desktop deve fare per gli avvisi arrivati.
pub fn take() -> Vec<&'static str> {
    let l = without_interrupts(|| core::mem::take(&mut *EVENTS.lock()));
    if asleep() {
        if l.iter().any(|e| matches!(*e, "aperto" | "spegni" | "sospendi")) {
            stir();
        }
        return Vec::new();
    }
    l
}

/// "2 ore e 15 minuti", per le batterie.
pub fn spell(m: u32) -> String {
    match (m / 60, m % 60) {
        (0, m) => crate::tf!("{} minuti", "{} minutes", m),
        (1, m) => crate::tf!("1 ora e {} min", "1 hour {} min", m),
        (h, m) => crate::tf!("{} ore e {} min", "{} hours {} min", h, m),
    }
}

/// Lo stato in una riga, per il menu e per il resoconto.
pub fn line() -> String {
    match charge() {
        None => t("Nessuna batteria: collegato alla corrente", "No battery: on mains power").into(),
        Some((p, true, _)) if p >= 99 => t("Carica, collegato alla corrente", "Full, on mains power").into(),
        Some((_, true, Some(m))) => crate::tf!("Si carica: piena fra {}", "Charging: full in {}", spell(m)),
        Some((_, true, None)) => t("Collegato alla corrente", "On mains power").into(),
        Some((_, false, Some(m))) => crate::tf!("Restano circa {}", "About {} left", spell(m)),
        Some((_, false, None)) => t("A batteria", "On battery").into(),
    }
}
