//! /dev/finestra: finestre dei programmi Windows (e di chiunque sappia disegnare in un file di /tmp).
//!
//! Ogni programma apre il dispositivo, scrive comandi da 512 byte e legge eventi da 32.
//! I pixel stanno in un file che il programma mappa in memoria: il desktop usa le stesse pagine.

use crate::errno::*;
use crate::process::{NO_DEADLINE, WaitQueue, Wake};
use crate::{fs, memory, mm, paging};
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use spin::Mutex;

/// Come una finestra vuole essere trattata (campo `flags` dei comandi).
pub const UF_NOFRAME: u32 = 1;
pub const UF_NOSIZE: u32 = 4;
pub const UF_NOMIN: u32 = 8;
pub const UF_NOMAX: u32 = 16;
pub const UF_NOACT: u32 = 128;

/// Eventi per il programma.
pub const E_MOTION: i32 = 1;
pub const E_BUTTON: i32 = 2;
pub const E_WHEEL: i32 = 3;
pub const E_KEY: i32 = 4;
pub const E_FOCUS: i32 = 5;
pub const E_CONFIG: i32 = 6;
pub const E_CLOSE: i32 = 7;
pub const E_STATE: i32 = 8;
const E_SCREEN: i32 = 9;

pub struct Surf {
    base: u64,
    size: usize,
    pub px: *const u32,
    /// Pixel per riga e righe disponibili.
    pub stride: usize,
    pub rows: usize,
}
unsafe impl Send for Surf {}
unsafe impl Sync for Surf {}
impl Drop for Surf {
    fn drop(&mut self) {
        paging::vfree(self.base, self.size);
    }
}

pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub enum What {
    Create { r: Rect, flags: u32, owner: u32, title: String },
    Destroy,
    Title(String),
    /// Superficie nuova (o la stessa di prima) con le misure da usare.
    Buffer(Option<Arc<Surf>>, i32, i32),
    Damage(Rect),
    Move { r: Rect, flags: u32, max: bool },
    Show(bool, bool),
    Cursor(u32),
    Raise(bool),
    State(u32),
    Grab(u32),
    Warp(i32, i32),
    Alpha(u32),
    /// Il programma e' finito.
    Bye,
}

pub struct Conn {
    id: u32,
    /// Il processo che l'ha aperto.
    pid: u32,
    out: Mutex<VecDeque<[i32; 8]>>,
    q: WaitQueue,
}

struct State {
    inbox: Vec<(u32, What)>,
    conns: Vec<Arc<Conn>>,
}
static ST: Mutex<State> = Mutex::new(State { inbox: Vec::new(), conns: Vec::new() });
static NEXT: AtomicU32 = AtomicU32::new(1);
static PENDING: AtomicBool = AtomicBool::new(false);
pub static SCREEN: Mutex<(i32, i32)> = Mutex::new((0, 0));

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut ST.lock()))
}

// I numeri delle finestre nel desktop: bit 31, programma (14 bit), finestra (17 bit).
fn wid(conn: u32, id: u32) -> u32 {
    if id == 0 { 0 } else { 1 << 31 | conn << 17 | id & 0x1FFFF }
}
/// La finestra appartiene a un programma collegato qui (e non al server X)?
pub fn mine(xid: u32) -> bool {
    xid >> 31 != 0
}
pub fn conn_of(xid: u32) -> u32 {
    if mine(xid) { xid >> 17 & 0x3FFF } else { 0 }
}

/// Il processo di una finestra.
pub fn pid_of(xid: u32) -> u32 {
    st(|s| s.conns.iter().find(|c| mine(xid) && c.id == conn_of(xid)).map_or(0, |c| c.pid))
}

/// Apertura del dispositivo.
pub fn open() -> Result<Arc<Conn>, i32> {
    let (w, h) = x86_64::instructions::interrupts::without_interrupts(|| *SCREEN.lock());
    if w == 0 {
        return Err(ENXIO);
    }
    let c = Arc::new(Conn { pid: crate::process::cur_proc().pid, id: NEXT.fetch_add(1, Ordering::Relaxed) & 0x3FFF, out: Mutex::new(VecDeque::new()), q: WaitQueue::new() });
    let a = crate::settings::accent();
    let colorref = (a & 0xFF) << 16 | a & 0xFF00 | a >> 16;
    c.out.lock().push_back([E_SCREEN, 0, w, h, colorref as i32, crate::settings::bars_packed(), 0, 0]);
    st(|s| s.conns.push(c.clone()));
    Ok(c)
}

impl Conn {
    pub fn close(&self) {
        st(|s| {
            s.conns.retain(|c| c.id != self.id);
            s.inbox.push((wid(self.id, 1), What::Bye));
        });
        wake_gui();
    }

    pub fn write(&self, a: u64, n: usize) -> Result<usize, i32> {
        if n == 0 || n % 512 != 0 {
            return Err(EINVAL);
        }
        for k in 0..n / 512 {
            self.command(&mm::read_vec(a + k as u64 * 512, 512)?)?;
        }
        Ok(n)
    }

    fn command(&self, m: &[u8]) -> Result<(), i32> {
        let u = |i: usize| u32::from_le_bytes(m[i * 4..i * 4 + 4].try_into().unwrap());
        let s = |i: usize| (u(i) as i32).clamp(-32768, 32767);
        let r = Rect { x: s(2), y: s(3), w: s(4), h: s(5) };
        let (flags, arg) = (u(6), u(7));
        let text = || {
            let t = &m[32..];
            let k = t.iter().position(|&c| c == 0).unwrap_or(t.len());
            String::from(String::from_utf8_lossy(&t[..k]).trim_end_matches('\u{FFFD}'))
        };
        let what = match u(0) {
            1 => What::Create { r, flags, owner: wid(self.id, arg), title: text() },
            2 => What::Destroy,
            3 => What::Title(text()),
            4 => {
                let surf = if flags & 1 != 0 { Some(map(&text(), arg as usize, r.w, r.h)?) } else { None };
                if surf.is_some() && text() == "/dev/graphics/fb0" {
                    crate::android::shown(wid(self.id, u(1)));
                }
                What::Buffer(surf, r.w, r.h)
            }
            5 => What::Damage(r),
            6 => What::Move { r, flags, max: arg != 0 },
            7 => What::Show(arg & 1 != 0, arg & 2 != 0),
            8 => What::Cursor(arg),
            9 => What::Raise(arg != 0),
            10 => What::State(arg),
            11 => What::Grab(arg),
            12 => What::Warp(r.x, r.y),
            13 => return Ok(()),
            14 => What::Alpha(arg),
            _ => return Err(EINVAL),
        };
        let light = matches!(what, What::Damage(..) | What::Cursor(_) | What::Buffer(None, ..));
        st(|s| s.inbox.push((wid(self.id, u(1)), what)));
        if light {
            crate::process::input_event();
        } else {
            wake_gui();
        }
        Ok(())
    }

    fn ready(&self) -> bool {
        x86_64::instructions::interrupts::without_interrupts(|| !self.out.lock().is_empty())
    }

    pub fn read(&self, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
        loop {
            let v: Vec<u8> = x86_64::instructions::interrupts::without_interrupts(|| {
                let mut o = self.out.lock();
                let k = (n / 32).min(o.len());
                o.drain(..k).flatten().flat_map(|x| x.to_le_bytes()).collect()
            });
            if !v.is_empty() {
                mm::copy_out(a, &v)?;
                return Ok(v.len());
            }
            if nb {
                return Err(EAGAIN);
            }
            if self.q.wait(NO_DEADLINE, || self.ready()) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            self.q.add(w);
        }
        4 | self.ready() as u32
    }
}

/// Android ha ridisegnato delle righe del suo schermo.
pub fn damage(win: u32, y: i32, w: i32, h: i32) {
    st(|s| s.inbox.push((win, What::Damage(Rect { x: 0, y, w, h }))));
    crate::process::input_event();
}

/// Rende visibili al desktop le pagine del file con i pixel.
fn map(path: &str, stride: usize, w: i32, h: i32) -> Result<Arc<Surf>, i32> {
    if !path.starts_with("/tmp/.fin-") && path != "/dev/graphics/fb0" || w <= 0 || h <= 0 || stride < w as usize || stride > 32768 {
        return Err(EINVAL);
    }
    let n = if path == "/dev/graphics/fb0" { crate::android::screen().ok_or(ENODEV)? } else { fs::walk(&fs::root(), path, false)?.node.ok_or(ENOENT)? };
    if n.i.g().uid != crate::process::proc().uid {
        return Err(EACCES);
    }
    let len = (n.size() as usize).min(1 << 28);
    if len < stride * h as usize * 4 {
        return Err(EINVAL);
    }
    let mut pages = Vec::new();
    for i in 0..len.div_ceil(4096) as u64 {
        pages.push(n.page(i, true).ok_or(ENOMEM)?);
    }
    let base = paging::vmap(&pages).ok_or(ENOMEM)?;
    for p in pages {
        memory::incref(p);
    }
    Ok(Arc::new(Surf { base, size: len, px: base as *const u32, stride, rows: len / 4 / stride }))
}

fn wake_gui() {
    crate::gui::DIRTY.store(true, Ordering::Release);
    crate::process::input_event();
}

// ---------------- dalla parte del desktop ----------------

pub fn take() -> Vec<(u32, What)> {
    st(|s| core::mem::take(&mut s.inbox))
}

/// Le barre del desktop si sono spostate: lo dice a tutti i programmi.
pub fn screen_changed() {
    let (w, h) = x86_64::instructions::interrupts::without_interrupts(|| *SCREEN.lock());
    st(|s| s.conns.iter().for_each(|c| c.out.lock().push_back([E_SCREEN, 0, w, h, 0, crate::settings::bars_packed(), 0, 0])));
    PENDING.store(true, Ordering::Release);
}

/// Manda un evento alla finestra `xid`.
pub fn send(xid: u32, t: i32, x: i32, y: i32, a: i32, b: i32, mods: i32) {
    let time = crate::interrupts::uptime_ms() as i32;
    let e = [t, (xid & 0x1FFFF) as i32, x, y, a, b, time, mods];
    st(|s| {
        let Some(c) = s.conns.iter().find(|c| c.id == conn_of(xid)) else { return };
        let mut o = c.out.lock();
        // Di movimenti consecutivi conta solo l'ultimo.
        if let Some(l) = o.back_mut() {
            if (t == E_MOTION || t == E_CONFIG) && l[0] == t && l[1] == e[1] {
                *l = e;
                return;
            }
        }
        if o.len() < 4096 {
            o.push_back(e);
        }
    });
    PENDING.store(true, Ordering::Release);
}

/// Sveglia i programmi che hanno eventi da leggere. Da chiamare fuori dai blocchi del desktop.
pub fn flush() {
    if PENDING.swap(false, Ordering::AcqRel) {
        let l: Vec<Arc<Conn>> = st(|s| s.conns.iter().filter(|c| !c.out.lock().is_empty()).cloned().collect());
        crate::smp::with_bkl(|| {
            for c in l {
                c.q.wake_all();
            }
        });
    }
}
