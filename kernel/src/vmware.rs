//! VMware (e QEMU, che ne imita una parte): la "porta di servizio" 0x5658. Mouse a posizione
//! assoluta, dimensione dello schermo chiesta dalla finestra e appunti.

use crate::ospite::Pointer;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

const MAGIC: u32 = 0x564D_5868;
const PORT: u32 = 0x5658;

static MOUSE: AtomicBool = AtomicBool::new(false);
/// VMware vero, non un'imitazione.
static REAL: AtomicBool = AtomicBool::new(false);
static TOOLS: Mutex<Tools> = Mutex::new(Tools { ch: None, text: None, said: String::new() });

/// Il cursore sta sotto il controllo di VMware: i pacchetti PS/2 sono finti.
pub fn absolute() -> bool {
    MOUSE.load(Ordering::Relaxed)
}

/// (eax, ebx, ecx, edx) dopo il comando. `si` e `di` servono solo ai canali.
fn door(cmd: u32, arg: u32, dx: u32, si: u32, di: u32) -> [u32; 6] {
    #[allow(unused_mut)]
    let (mut a, mut b, mut c, mut d, mut s, mut e) = (MAGIC as u64, arg as u64, cmd as u64, (dx | PORT) as u64, si as u64, di as u64);
    // La porta di VMware esiste solo nei PC.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::asm!("xchg {t}, rbx", "in eax, dx", "xchg {t}, rbx", t = inout(reg) b, inout("rax") a, inout("rcx") c, inout("rdx") d, inout("rsi") s, inout("rdi") e);
    }
    [a as u32, b as u32, c as u32, d as u32, s as u32, e as u32]
}

pub fn init() {
    // La porta esiste solo dentro una macchina virtuale.
    let f = crate::arch::cpuid(1);
    if f.ecx & 1 << 31 == 0 || crate::vbox::present() {
        return;
    }
    let r = crate::arch::cpuid(0x4000_0000);
    if r.ebx == u32::from_le_bytes(*b"Micr") {
        return;
    }
    let v = door(10, !MAGIC, 0, 0, 0);
    if v[1] != MAGIC || v[0] == u32::MAX {
        return;
    }
    REAL.store(r.ebx == u32::from_le_bytes(*b"VMwa"), Ordering::Relaxed);
    let on = enable();
    MOUSE.store(on, Ordering::Release);
    if on {
        crate::boot!(true, "VMware: mouse preciso", "VMware: precise mouse");
    }
}

fn enable() -> bool {
    door(41, 0x4541_4552, 0, 0, 0);
    let s = door(40, 0, 0, 0, 0)[0];
    if s & 0xFFFF == 0 || s >> 16 == 0xFFFF {
        return false;
    }
    if door(39, 1, 0, 0, 0)[0] != 0x3442_554A {
        return false;
    }
    door(41, 0x5342_4152, 0, 0, 0); // posizioni assolute
    true
}

pub fn pointer() -> Vec<Pointer> {
    let mut v = Vec::new();
    // Ogni domanda ferma la macchina virtuale un istante: 125 al secondo bastano per un mouse fluido.
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let now = crate::interrupts::uptime_ms();
    if !absolute() || now < NEXT.load(Ordering::Relaxed) {
        return v;
    }
    NEXT.store(now + 8, Ordering::Relaxed);
    for _ in 0..64 {
        let s = door(40, 0, 0, 0, 0)[0];
        if s >> 16 == 0xFFFF {
            door(41, 0xF5, 0, 0, 0);
            MOUSE.store(enable(), Ordering::Relaxed);
            break;
        }
        if s & 0xFFFF < 4 {
            break;
        }
        let r = door(39, 4, 0, 0, 0);
        let k = r[0];
        let buttons = (k >> 5 & 1 | (k >> 4 & 1) << 1 | (k >> 3 & 1) << 2) as u8;
        v.push(Pointer { x: r[1] & 0xFFFF, y: r[2] & 0xFFFF, buttons: Some(buttons), wheel: r[3] as i8 as i32, step: None });
    }
    v
}

// ---------------- messaggi con gli strumenti di VMware ----------------

#[derive(Clone, Copy)]
struct Channel {
    id: u32,
    c1: u32,
    c2: u32,
}

struct Tools {
    ch: Option<Channel>,
    /// Testo copiato qui, da offrire a VMware.
    text: Option<String>,
    said: String,
}

impl Channel {
    fn open(proto: u32) -> Option<Channel> {
        let r = door(0x1E, proto | 0x8000_0000, 0, 0, 0);
        (r[2] >> 16 & 1 != 0).then_some(Channel { id: r[3] & 0xFFFF_0000, c1: r[4], c2: r[5] })
    }
    fn msg(&self, kind: u32, arg: u32) -> [u32; 6] {
        door(kind << 16 | 0x1E, arg, self.id, self.c1, self.c2)
    }
    fn send(&self, s: &[u8]) -> bool {
        if self.msg(1, s.len() as u32)[2] >> 16 & 1 == 0 {
            return false;
        }
        s.chunks(4).all(|c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            self.msg(2, u32::from_le_bytes(w))[2] >> 16 & 1 != 0
        })
    }
    /// La risposta, vuota se non c'e' niente. None: canale chiuso.
    fn recv(&self) -> Option<Vec<u8>> {
        let r = self.msg(3, 0);
        let st = r[2] >> 16;
        if st & 1 == 0 {
            return None;
        }
        if st & 2 == 0 {
            return Some(Vec::new());
        }
        let (n, id) = (r[1] as usize, r[3] >> 16);
        if n > 1 << 16 {
            return None;
        }
        let mut v = Vec::new();
        while v.len() < n {
            let r = self.msg(4, id);
            if r[2] >> 16 & 1 == 0 {
                return None;
            }
            v.extend(r[1].to_le_bytes());
        }
        v.truncate(n);
        self.msg(5, id);
        Some(v)
    }
    fn close(&self) {
        self.msg(6, 0);
    }
}

/// Una domanda sola, con risposta.
fn rpc(s: &str) -> Option<Vec<u8>> {
    let c = Channel::open(0x4943_5052)?;
    let r = c.send(s.as_bytes()).then(|| c.recv()).flatten();
    c.close();
    r
}

pub fn tick(copied: Option<&str>) -> Option<(usize, usize)> {
    if !REAL.load(Ordering::Relaxed) {
        return None;
    }
    let mut t = TOOLS.lock();
    if let Some(s) = copied {
        t.text = Some(String::from(s));
    }
    clipboard(&mut t);
    let Some(ch) = t.ch else {
        t.ch = Channel::open(0x4F4C_4354);
        if let Some(c) = t.ch {
            c.send(b"");
        }
        return None;
    };
    let mut size = None;
    let answer = match ch.recv() {
        None => {
            ch.close();
            t.ch = None;
            return None;
        }
        Some(m) => {
            let m = String::from_utf8_lossy(&m).into_owned();
            let m = m.trim_end_matches('\0');
            match m {
                "" => "",
                "reset" => "OK ATR toolbox",
                "ping" => "OK ",
                "Capabilities_Register" => {
                    for c in ["tools.set.version 2147483647", "tools.capability.resolution_set 1", "tools.capability.resolution_server toolbox 1"] {
                        rpc(c);
                    }
                    "OK "
                }
                _ if m.starts_with("Resolution_Set ") => {
                    let mut n = m.split_whitespace().skip(1).filter_map(|x| x.parse().ok());
                    size = n.next().zip(n.next());
                    "OK "
                }
                _ if m.starts_with("Set_Option ") => "OK ",
                _ => "ERROR Unknown command",
            }
        }
    };
    if !ch.send(answer.as_bytes()) {
        ch.close();
        t.ch = None;
    }
    size
}

/// Gli appunti con i vecchi comandi della porta di servizio, a 4 byte per volta.
fn clipboard(t: &mut Tools) {
    let n = door(6, 0, 0, 0, 0)[0];
    if n != u32::MAX && n > 0 && n <= 65436 {
        let mut b = Vec::new();
        while b.len() < n as usize {
            b.extend(door(7, 0, 0, 0, 0)[0].to_le_bytes());
        }
        b.truncate(n as usize);
        let s = String::from_utf8_lossy(&b).replace("\r\n", "\n");
        if s != t.said {
            crate::ospite::set_clipboard(&s);
            t.said = s;
        }
    }
    if let Some(s) = t.text.take().filter(|s| s.len() <= 65436 && *s != t.said) {
        door(8, s.len() as u32, 0, 0, 0);
        for c in s.as_bytes().chunks(4) {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            door(9, u32::from_le_bytes(w), 0, 0, 0);
        }
        t.said = s;
    }
}
