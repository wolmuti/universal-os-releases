//! Schermo e tastiera di Android: /dev/graphics/fb0 e /dev/input/event*.
//!
//! Un programma nostro ("la cornice") tiene la finestra sul desktop: fissa le misure dello schermo,
//! mostra le pagine di fb0 e scrive qui gli eventi del mouse e della tastiera.

use crate::errno::*;
use crate::fs::Node;
use crate::mm::{self, get, put};
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake, proc};
use crate::smp::Bkl;
use alloc::collections::VecDeque;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

struct Screen {
    node: Arc<Node>,
    w: u32,
    h: u32,
    /// Utente della cornice: solo lui e Android vedono schermo e tasti.
    uid: u32,
    /// Finestra che lo mostra.
    win: u32,
}
static FB: Bkl<Option<Screen>> = Bkl::new(None);
static INPUTS: Bkl<Vec<Weak<Input>>> = Bkl::new(Vec::new());

/// Dito sullo schermo e tastiera.
pub const TOUCH: u8 = 0;
const NAMES: [&[u8]; 2] = [b"Universal OS touch\0", b"Universal OS keyboard\0"];

pub fn allowed() -> bool {
    proc().droid || FB.g().as_ref().is_none_or(|s| s.uid == proc().uid)
}

/// Memoria dello schermo, per chi la mappa.
pub fn screen() -> Option<Arc<Node>> {
    FB.g().as_ref().map(|s| s.node.clone())
}

/// La finestra `win` mostra lo schermo di Android.
pub fn shown(win: u32) {
    if let Some(s) = FB.g().as_mut() {
        s.win = win;
    }
}

/// Richieste su /dev/graphics/fb0.
pub fn fb_ioctl(cmd: u32, a: u64) -> Result<u64, i32> {
    // La cornice fissa le misure: larghezza nei 16 bit bassi, altezza negli alti.
    if cmd == 0x4F01 {
        if proc().droid {
            return Err(EPERM);
        }
        let (w, h) = (a as u32 & 0xFFFF, (a >> 16) as u32 & 0xFFFF);
        if !(64..=8192).contains(&w) || !(64..=8192).contains(&h) {
            return Err(EINVAL);
        }
        let node = Node::anon("/dev/graphics/fb0");
        node.truncate((w * h) as u64 * 4);
        node.i.g().uid = proc().uid;
        *FB.g() = Some(Screen { node, w, h, uid: proc().uid, win: 0 });
        return Ok(0);
    }
    let (w, h) = FB.g().as_ref().map(|s| (s.w, s.h)).ok_or(ENODEV)?;
    match cmd {
        // Righe cambiate: prima e ultima esclusa.
        0x4F02 => {
            let (y, e) = ((a as u32 & 0xFFFF).min(h), ((a >> 16) as u32 & 0xFFFF).min(h));
            let win = FB.g().as_ref().map_or(0, |s| s.win);
            if e > y && win != 0 {
                crate::finestre::damage(win, y as i32, w as i32, (e - y) as i32);
            }
        }
        0x4600 => {
            let mut v = [0u32; 40];
            v[..7].copy_from_slice(&[w, h, w, h, 0, 0, 32]);
            // Rosso, verde, blu, trasparenza: posto e numero di bit.
            for (i, o) in [16u32, 8, 0, 24].into_iter().enumerate() {
                (v[8 + i * 3], v[9 + i * 3]) = (o, 8);
            }
            // Millimetri, a 160 punti per pollice.
            (v[22], v[23]) = (h * 254 / 1600, w * 254 / 1600);
            put(a, v)?;
        }
        0x4601 => {
            let v: [u32; 40] = get(a)?;
            // Una pagina sola: chi ne vuole due copia i pixel.
            if v[0] != w || v[1] != h || v[2] > w || v[3] > h || v[6] != 32 {
                return Err(EINVAL);
            }
        }
        0x4602 => {
            let mut b = [0u8; 80];
            b[..6].copy_from_slice(b"osu-fb");
            b[24..28].copy_from_slice(&(w * h * 4).to_le_bytes());
            b[36] = 2;
            b[48..52].copy_from_slice(&(w * 4).to_le_bytes());
            put(a, b)?;
        }
        0x4606 | 0x4611 => {}
        _ => return Err(ENOTTY),
    }
    Ok(0)
}

/// Un dispositivo aperto da Android in lettura (o dalla cornice in scrittura).
pub struct Input {
    n: u8,
    ev: Bkl<VecDeque<[u8; 24]>>,
    pub q: WaitQueue,
}

pub fn open(n: u8) -> Arc<Input> {
    let i = Arc::new(Input { n, ev: Bkl::new(VecDeque::new()), q: WaitQueue::new() });
    INPUTS.g().retain(|w| w.strong_count() > 0);
    INPUTS.g().push(Arc::downgrade(&i));
    i
}

impl Input {
    pub fn number(&self) -> u64 {
        self.n as u64
    }

    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            self.q.add(w);
        }
        4 | !self.ev.g().is_empty() as u32
    }

    pub fn read(&self, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
        if n < 24 {
            return Err(EINVAL);
        }
        loop {
            let k = (n / 24).min(self.ev.g().len());
            if k > 0 {
                let v: Vec<u8> = self.ev.g().drain(..k).flatten().collect();
                mm::copy_out(a, &v)?;
                return Ok(v.len());
            }
            if nb {
                return Err(EAGAIN);
            }
            if self.q.wait(NO_DEADLINE, || !self.ev.g().is_empty()) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    /// Eventi della cornice: 8 byte ciascuno (tipo, codice, valore).
    pub fn write(&self, a: u64, n: usize) -> Result<usize, i32> {
        if proc().droid {
            return Err(EPERM);
        }
        if n % 8 != 0 || n > 4096 {
            return Err(EINVAL);
        }
        let v = mm::read_vec(a, n)?;
        let ns = crate::time::mono_ns();
        let l: Vec<Arc<Input>> = INPUTS.g().iter().filter_map(|w| w.upgrade()).filter(|i| i.n == self.n && !core::ptr::eq(&**i, self)).collect();
        for i in l {
            for e in v.chunks_exact(8) {
                let mut o = [0u8; 24];
                o[..8].copy_from_slice(&(ns / 1_000_000_000).to_le_bytes());
                o[8..16].copy_from_slice(&(ns % 1_000_000_000 / 1000).to_le_bytes());
                o[16..].copy_from_slice(e);
                if i.ev.g().len() < 4096 {
                    i.ev.g().push_back(o);
                }
            }
            i.q.wake_all();
        }
        Ok(n)
    }

    pub fn ioctl(&self, cmd: u32, a: u64) -> Result<u64, i32> {
        if cmd >> 8 & 0xFF != 0x45 {
            return Err(ENOTTY);
        }
        let (nr, size) = (cmd & 0xFF, (cmd >> 16 & 0x3FFF) as usize);
        let touch = self.n == TOUCH;
        // Insieme di bit: gli intervalli sono compresi.
        let bits = |l: &[(usize, usize)]| {
            let mut b = [0u8; 96];
            for &(x, y) in l {
                (x..=y).for_each(|k| b[k / 8] |= 1 << (k % 8));
            }
            b.to_vec()
        };
        let out: Vec<u8> = match nr {
            0x01 => 0x1_0001u32.to_le_bytes().to_vec(),
            0x02 => [6u16, 0x1209, 0x0051 + self.n as u16, 1].iter().flat_map(|x| x.to_le_bytes()).collect(),
            0x06 => NAMES[self.n as usize & 1].to_vec(),
            0x07 | 0x08 => return Err(ENOENT),
            0x09 => bits(if touch { &[(1, 1)] } else { &[] }),
            0x18..=0x1B => bits(&[]),
            0x20 => bits(if touch { &[(0, 1), (3, 3)] } else { &[(0, 1)] }),
            0x21 => bits(if touch { &[(0x14A, 0x14A)] } else { &[(1, 0xF8)] }),
            0x23 => bits(if touch { &[(0x2F, 0x2F), (0x35, 0x36), (0x39, 0x39)] } else { &[] }),
            0x22 | 0x24..=0x3F => bits(&[]),
            0x40..=0x7F if touch => {
                let (w, h) = FB.g().as_ref().map(|s| (s.w, s.h)).ok_or(ENODEV)?;
                let max = match nr - 0x40 {
                    0x2F => 9,
                    0x35 => w - 1,
                    0x36 => h - 1,
                    0x39 => 65535,
                    _ => return Err(EINVAL),
                };
                [0, 0, max, 0, 0, 0].iter().flat_map(|x: &u32| x.to_le_bytes()).collect()
            }
            0x0A => alloc::vec![0; size],
            0x03 | 0x90 | 0xA0 => return Ok(0),
            _ => return Err(EINVAL),
        };
        let k = out.len().min(size);
        mm::copy_out(a, &out[..k])?;
        Ok(if nr < 0x20 { k as u64 } else { 0 })
    }
}

/// Per lo sviluppo: dove si e' fermato un programma di Android, sulla seriale.
pub const TRACE: bool = true;
pub fn trace(rip: u64, rsp: u64, addr: u64) {
    // I riferimenti nulli di Java li gestisce da se' la macchina virtuale.
    if addr < 4096 {
        return;
    }
    crate::serial_log(format_args!("[traccia] indirizzo {addr:#x}"));
    if let Some(m) = proc().mm.clone() {
        stack(&m, rip, rsp, 20);
    }
}

fn stack(m: &mm::MmRef, rip: u64, rsp: u64, most: usize) {
    let at = |x: u64| -> Option<alloc::string::String> {
        let (a, v) = m.g().vmas.range(..=x).next_back()?;
        if x >= v.end || v.prot & 4 == 0 {
            return None;
        }
        let Some((n, o)) = v.node.as_ref() else { return Some(alloc::format!("?{x:#x}")) };
        Some(alloc::format!("{}+{:#x}", n.path().rsplit('/').next().unwrap_or(""), x - a + o))
    };
    // Legge la memoria di un altro processo dalle sue tabelle, senza far entrare pagine.
    let word = |a: u64| -> Option<u64> {
        let mut t = m.g().pml4;
        for l in (0..4).rev() {
            let e = unsafe { *(crate::paging::phys_to_virt(t) as *const u64).add((a >> (12 + 9 * l)) as usize & 511) };
            if e & 1 == 0 || l > 0 && e & 0x80 != 0 {
                return None;
            }
            t = e & 0x000F_FFFF_FFFF_F000;
        }
        Some(unsafe { *(crate::paging::phys_to_virt(t + (a & 0xFF8)) as *const u64) })
    };
    let mut o = at(rip).unwrap_or_else(|| alloc::format!("{rip:#x}"));
    for t in (0..800).map_while(|i| word(rsp + i * 8)).filter_map(at).take(most) {
        o.push_str(" < ");
        o.push_str(&t);
    }
    crate::serial_log(format_args!("[traccia]   {o}"));
}

/// Tutti i thread di un processo: `echo TRACCIA pid > /dev/kmsg`.
pub fn dump(pid: u32) {
    let Some(p) = process::by_pid(pid) else { return };
    let Some(m) = p.p.g().mm.clone() else { return };
    for (n, s, r) in process::threads_of(&p) {
        crate::serial_log(format_args!("[traccia] {pid} '{n}' {s:?} chiamata {} ({:#x}, {:#x}, {:#x})", r.orig as i64, r.rdi, r.rsi, r.rdx));
        stack(&m, r.rip, r.rsp, 14);
    }
}
