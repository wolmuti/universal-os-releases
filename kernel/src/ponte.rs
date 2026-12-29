//! /dev/ponte: collega le finestre delle applicazioni X11 al desktop.
//!
//! Il programma `ponte` (tools/linux/ponte.c) gestisce le finestre dentro un server X senza
//! schermo e scrive qui cosa cambia; il desktop legge i pixel direttamente dalla memoria del
//! server X e rimanda mouse, tastiera e spostamenti.

use crate::errno::*;
use crate::fs::{self, Node};
use crate::process::{NO_DEADLINE, WaitQueue, Wake};
use crate::{mm, paging};
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

pub const F_OVERRIDE: u32 = 1;
pub const F_NOFRAME: u32 = 2;
pub const F_FULL: u32 = 4;
pub const F_FIXED: u32 = 8;
pub const F_MAX: u32 = 16;

/// Messaggi dal ponte al desktop.
pub enum Msg {
    Win { id: u32, x: i32, y: i32, w: i32, h: i32, flags: u32, parent: u32 },
    Gone(u32),
    /// Finestra, titolo e processo (0: non lo dice).
    Title(u32, String, u32),
    Damage(i32, i32, i32, i32),
    Activate(u32),
    Drag(u32, u32),
    Ready,
    Closed,
}

/// Messaggi dal desktop al ponte.
#[derive(Clone, Copy)]
pub enum Ev {
    Motion(i32, i32),
    Button(i32, bool),
    Key(u8, bool),
    Focus(u32),
    Move(u32, i32, i32),
    Close(u32),
    Geometry(u32, i32, i32, i32, i32),
    ToggleMax(u32),
    Keyboard(i32),
    Lower(u32),
    Screen,
}

struct State {
    inbox: Vec<Msg>,
    outbox: VecDeque<[u8; 24]>,
    open: bool,
}
static ST: Mutex<State> = Mutex::new(State { inbox: Vec::new(), outbox: VecDeque::new(), open: false });
static PENDING: AtomicBool = AtomicBool::new(false);
static Q: WaitQueue = WaitQueue::new();

/// Immagine dello schermo del server X.
pub struct Screen {
    pub px: *const u32,
    pub stride: usize,
    pub w: i32,
    pub h: i32,
    _node: Arc<Node>,
}
unsafe impl Send for Screen {}
pub static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut ST.lock()))
}

fn map_screen() -> Option<Screen> {
    let n = fs::lookup("/run/user/1000/x/Xvfb_screen0")?;
    let mut h = [0u8; 100];
    n.read_at(0, &mut h).ok()?;
    let be = |i: usize| u32::from_be_bytes(h[i * 4..i * 4 + 4].try_into().unwrap());
    let (head, w, hh, stride, ncol) = (be(0), be(4), be(5), be(12), be(19));
    if w == 0 || w > 8192 || hh > 8192 {
        return None;
    }
    let off = head as u64 + ncol as u64 * 12;
    let len = off + stride as u64 * hh as u64;
    let mut pages = Vec::new();
    for i in 0..len.div_ceil(4096) {
        pages.push(n.page(i, true)?);
    }
    let base = paging::vmap(&pages)?;
    Some(Screen { px: (base + off) as *const u32, stride: stride as usize / 4, w: w as i32, h: hh as i32, _node: n })
}

pub fn closed() {
    *SCREEN.lock() = None;
    st(|s| {
        s.open = false;
        s.outbox.clear();
        s.inbox.push(Msg::Closed);
    });
    wake_gui();
}

fn wake_gui() {
    crate::gui::DIRTY.store(true, Ordering::Release);
    crate::process::input_event();
}

/// Il ponte scrive un messaggio da 128 byte alla volta.
pub fn write(a: u64, n: usize) -> Result<usize, i32> {
    if n != 128 {
        return Err(EINVAL);
    }
    let m = mm::read_vec(a, 128)?;
    let u = |i: usize| u32::from_le_bytes(m[i * 4..i * 4 + 4].try_into().unwrap());
    let s = |i: usize| u(i) as i32;
    let msg = match u(0) {
        1 => Msg::Win { id: u(1), x: s(2), y: s(3), w: s(4), h: s(5), flags: u(6), parent: u(7) },
        2 => Msg::Gone(u(1)),
        3 => {
            let t = &m[32..];
            let k = t.iter().position(|&c| c == 0).unwrap_or(96);
            let t = String::from_utf8_lossy(&t[..k]);
            Msg::Title(u(1), t.trim_end_matches('\u{FFFD}').into(), if u(6) >> 31 != 0 { u(6) & 0x7FFF_FFFF } else { 0 })
        }
        4 => Msg::Damage(s(2), s(3), s(4), s(5)),
        5 => Msg::Activate(u(1)),
        6 => Msg::Drag(u(1), u(6)),
        7 => {
            let m = map_screen();
            if m.is_none() {
                crate::serial_log(format_args!("[ponte] schermo del server X non leggibile"));
            }
            *SCREEN.lock() = m;
            Msg::Ready
        }
        _ => return Err(EINVAL),
    };
    let damage = matches!(msg, Msg::Damage(..));
    st(|s| {
        s.open = true;
        s.inbox.push(msg);
    });
    if damage {
        crate::process::input_event();
    } else {
        wake_gui();
    }
    Ok(n)
}

pub fn read(a: u64, n: usize, nb: bool) -> Result<usize, i32> {
    loop {
        let v: Vec<u8> = st(|s| {
            let k = (n / 24).min(s.outbox.len());
            s.outbox.drain(..k).flatten().collect()
        });
        if !v.is_empty() {
            mm::copy_out(a, &v)?;
            return Ok(v.len());
        }
        if nb {
            return Err(EAGAIN);
        }
        if Q.wait(NO_DEADLINE, || st(|s| !s.outbox.is_empty())) == Wake::Signal {
            return Err(ERESTART);
        }
    }
}

pub fn poll(w: Option<(usize, u64)>) -> u32 {
    if let Some(w) = w {
        Q.add(w);
    }
    4 | st(|s| !s.outbox.is_empty()) as u32
}

// ---------------- dalla parte del desktop ----------------

pub fn take() -> Vec<Msg> {
    st(|s| core::mem::take(&mut s.inbox))
}

pub fn send(e: Ev) {
    let (t, id, a, b, c, d) = match e {
        Ev::Motion(x, y) => (1, 0, x, y, 0, 0),
        Ev::Button(n, p) => (2, 0, n, p as i32, 0, 0),
        Ev::Key(k, p) => (3, 0, k as i32, p as i32, 0, 0),
        Ev::Focus(id) => (4, id, 0, 0, 0, 0),
        Ev::Move(id, x, y) => (5, id, x, y, 0, 0),
        Ev::Close(id) => (6, id, 0, 0, 0, 0),
        Ev::Geometry(id, x, y, w, h) => (7, id, x, y, w, h),
        Ev::ToggleMax(id) => (7, id, 0, 0, -1, 0),
        Ev::Keyboard(l) => (8, 0, l, 0, 0, 0),
        Ev::Lower(id) => (9, id, 0, 0, 0, 0),
        Ev::Screen => (10, 0, 0, 0, 0, 0),
    };
    let mut m = [0u8; 24];
    for (i, v) in [t, id as i32, a, b, c, d].iter().enumerate() {
        m[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    st(|s| {
        if !s.open {
            return;
        }
        // Movimenti consecutivi: conta solo l'ultimo.
        if matches!(e, Ev::Motion(..) | Ev::Move(..) | Ev::Geometry(..)) {
            if let Some(l) = s.outbox.back_mut() {
                if l[..8] == m[..8] && l[16..20] != [255; 4] {
                    *l = m;
                    return;
                }
            }
        }
        if s.outbox.len() < 4096 {
            s.outbox.push_back(m);
        }
    });
    PENDING.store(true, Ordering::Release);
}

/// Sveglia il ponte se ci sono messaggi. Da chiamare fuori dai blocchi del desktop.
pub fn flush() {
    if PENDING.swap(false, Ordering::AcqRel) {
        crate::smp::with_bkl(|| Q.wake_all());
    }
}
