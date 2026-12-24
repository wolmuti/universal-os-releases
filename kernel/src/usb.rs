//! USB: mouse, tavolette (il puntatore preciso di Proxmox e KVM) e tastiere, sui controller UHCI e
//! xHCI. Gli EHCI si lasciano da parte: le loro porte passano all'UHCI compagno.
//! Tutto a controllo diretto dal ciclo principale, senza interrupt. Niente hub, per ora.

use crate::audio::low;
use crate::ospite::Pointer;
use crate::paging::{map_mmio, phys_to_virt};
use crate::pci::{self, Device};
use crate::scsi::{rd, until, wr};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};
use spin::Mutex;
use x86_64::instructions::port::Port;

/// Un controller. I dispositivi si indicano con un numero deciso da lui.
trait Host: Send {
    /// Una richiesta sul canale di controllo; restituisce i byte ricevuti.
    fn control(&mut self, dev: usize, req: [u8; 8], data: &mut [u8]) -> Option<usize>;
    /// La dimensione vera dei pacchetti del canale di controllo, letta dal descrittore.
    fn packet(&mut self, dev: usize, size: u16) -> bool;
    /// Apre un canale periodico in arrivo.
    fn open(&mut self, dev: usize, ep: u8, size: u16, interval: u8) -> Option<usize>;
    /// Un rapporto arrivato, se c'e'.
    fn poll(&mut self, pipe: usize) -> Option<Vec<u8>>;
}

static BUS: Mutex<Vec<(Box<dyn Host>, Vec<Hid>)>> = Mutex::new(Vec::new());

fn mem8(p: u64, at: usize) -> *mut u8 {
    unsafe { phys_to_virt(p).add(at) }
}
fn put(p: u64, at: usize, v: u32) {
    unsafe { write_volatile(mem8(p, at * 4) as *mut u32, v) }
}
fn get(p: u64, at: usize) -> u32 {
    unsafe { read_volatile(mem8(p, at * 4) as *const u32) }
}
fn wait(ms: u64) {
    until(ms, || false);
}

pub fn init() {
    let all: Vec<(Device, u8)> = pci::scan().into_iter().filter(|d| (d.class, d.subclass) == (0x0C, 0x03)).map(|d| (d, (pci::read32(&d, 8) >> 8) as u8)).collect();
    all.iter().filter(|d| d.1 == 0x20).for_each(|d| release_ehci(&d.0));
    let mut found = [0; 3];
    for (d, kind) in all {
        let host: Option<(Box<dyn Host>, usize)> = match kind {
            0x00 => Uhci::new(&d).map(|(h, n)| (Box::new(h) as Box<dyn Host>, n)),
            0x30 => Xhci::new(&d).map(|(h, n)| (Box::new(h) as Box<dyn Host>, n)),
            _ => None,
        };
        let Some((mut host, n)) = host else { continue };
        let mut hids = Vec::new();
        for dev in 0..n {
            hids.extend(setup(host.as_mut(), dev).unwrap_or_default());
        }
        for h in &hids {
            found[match &h.what {
                What::Keyboard { .. } => 0,
                What::Pointer(m) if m.x.rel => 1,
                What::Pointer(_) => 2,
            }] += 1;
        }
        if !hids.is_empty() {
            BUS.lock().push((host, hids));
        }
    }
    if found != [0; 3] {
        crate::boot!(true, "USB: tastiere {}, mouse {}, puntatori precisi {}", "USB: keyboards {}, mice {}, precise pointers {}", found[0], found[1], found[2]);
    }
}

/// Toglie l'EHCI al BIOS e lo ferma: le porte vanno all'UHCI compagno.
fn release_ehci(d: &Device) {
    pci::enable_bus_master(d);
    let Some(base) = pci::bar_mem(d, 0).and_then(|b| map_mmio(b, 0x1000)) else { return };
    let cap = (rd(base + 8) >> 8) as u8;
    if cap >= 0x40 {
        pci::write32(d, cap, pci::read32(d, cap) | 1 << 24);
        until(200, || pci::read32(d, cap) & 1 << 16 == 0);
        pci::write32(d, cap + 4, 0);
    }
    let op = base + (rd(base) & 0xFF) as u64;
    wr(op, rd(op) & !1);
    until(50, || rd(op + 4) & 1 << 12 != 0);
    wr(op, rd(op) | 2);
    until(250, || rd(op) & 2 == 0);
    wr(op + 0x40, 0);
    wait(20);
}

// ---------------- dispositivi di puntamento e tastiere ----------------

#[derive(Clone, Copy, Default)]
struct Field {
    bit: usize,
    size: usize,
    min: i32,
    max: i32,
    rel: bool,
}

impl Field {
    fn read(&self, r: &[u8]) -> i32 {
        let mut v = 0u32;
        for i in 0..self.size.min(32) {
            let b = self.bit + i;
            v |= (r.get(b / 8).copied().unwrap_or(0) as u32 >> (b % 8) & 1) << i;
        }
        if self.min < 0 && self.size > 0 && self.size < 32 && v >> (self.size - 1) != 0 {
            v |= u32::MAX << self.size;
        }
        v as i32
    }
    /// Tra 0 e 65535.
    fn scaled(&self, r: &[u8]) -> u32 {
        let range = (self.max as i64 - self.min as i64 + 1).max(1);
        ((self.read(r) as i64 - self.min as i64).clamp(0, range - 1) * 65536 / range) as u32
    }
}

#[derive(Clone, Copy, Default)]
struct Map {
    /// Numero del rapporto; 0 se il dispositivo ne ha uno solo.
    id: u8,
    x: Field,
    y: Field,
    wheel: Option<Field>,
    buttons: [Option<Field>; 3],
}

enum What {
    Keyboard { held: [u8; 8], last: u8, again: u64 },
    Pointer(Map),
}

struct Hid {
    pipe: usize,
    what: What,
}

/// Riconosce il dispositivo e apre i canali dei suoi mouse e delle sue tastiere.
fn setup(h: &mut dyn Host, dev: usize) -> Option<Vec<Hid>> {
    let mut d = [0u8; 18];
    h.control(dev, [0x80, 6, 0, 1, 0, 0, 8, 0], &mut d[..8]).filter(|n| *n >= 8)?;
    if !h.packet(dev, d[7] as u16) {
        return None;
    }
    let mut c = [0u8; 9];
    h.control(dev, [0x80, 6, 0, 2, 0, 0, 9, 0], &mut c).filter(|n| *n == 9)?;
    let total = u16::from_le_bytes([c[2], c[3]]).clamp(9, 2048);
    let mut conf = alloc::vec![0u8; total as usize];
    let [lo, hi] = total.to_le_bytes();
    let n = h.control(dev, [0x80, 6, 0, 2, 0, 0, lo, hi], &mut conf)?;
    conf.truncate(n);
    h.control(dev, [0, 9, c[5], 0, 0, 0, 0, 0], &mut [])?;
    let mut out = Vec::new();
    // (interfaccia, e' una tastiera, lunghezza della descrizione dei rapporti)
    let mut face: Option<(u8, bool, u16)> = None;
    let mut at = 0;
    while at + 2 <= conf.len() {
        let len = conf[at] as usize;
        if len < 2 || at + len > conf.len() {
            break;
        }
        let e = &conf[at..at + len];
        at += len;
        match e[1] {
            4 if len >= 9 => face = (e[5] == 3 && e[3] == 0).then_some((e[2], (e[6], e[7]) == (1, 1), 0)),
            0x21 if len >= 9 => {
                if let Some(f) = &mut face {
                    f.2 = u16::from_le_bytes([e[7], e[8]]);
                }
            }
            5 if len >= 7 && e[2] & 0x80 != 0 && e[3] & 3 == 3 => {
                let Some((n, keys, rlen)) = face.take() else { continue };
                let size = u16::from_le_bytes([e[4], e[5]]) & 0x7FF;
                let what = if keys {
                    h.control(dev, [0x21, 0x0B, 0, 0, n, 0, 0, 0], &mut []); // rapporti semplici, come nel BIOS
                    What::Keyboard { held: [0; 8], last: 0, again: 0 }
                } else {
                    let rlen = rlen.min(1024);
                    let mut r = alloc::vec![0u8; rlen as usize];
                    let [lo, hi] = rlen.to_le_bytes();
                    let Some(got) = h.control(dev, [0x81, 6, 0, 0x22, n, 0, lo, hi], &mut r) else { continue };
                    let Some(m) = layout(&r[..got]) else { continue };
                    What::Pointer(m)
                };
                h.control(dev, [0x21, 0x0A, 0, 0, n, 0, 0, 0], &mut []); // solo quando cambia qualcosa
                if let Some(pipe) = h.open(dev, e[2] & 15, size, e[6]) {
                    out.push(Hid { pipe, what });
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// Dalla descrizione dei rapporti: dove stanno posizione, rotella e tasti.
fn layout(d: &[u8]) -> Option<Map> {
    let (mut page, mut min, mut max, mut size, mut count, mut id) = (0u32, 0i32, 0i32, 0usize, 0usize, 0u8);
    let mut stack = Vec::new();
    let mut usages: Vec<u32> = Vec::new();
    let mut span = (0u32, 0u32);
    let mut bits = [0usize; 256];
    let mut maps: Vec<(Map, bool, bool)> = Vec::new();
    let mut at = 0;
    while at < d.len() {
        let b = d[at];
        if b == 0xFE {
            at += 3 + d.get(at + 1).copied().unwrap_or(0) as usize;
            continue;
        }
        let n = [0, 1, 2, 4][b as usize & 3];
        let raw = d.get(at + 1..at + 1 + n)?;
        at += 1 + n;
        let v = raw.iter().rev().fold(0u32, |a, x| a << 8 | *x as u32);
        let signed = if n > 0 && n < 4 && v >> (n * 8 - 1) != 0 { (v | u32::MAX << (n * 8)) as i32 } else { v as i32 };
        let full = |v: u32| if n == 4 { v } else { page << 16 | v };
        match b & 0xFC {
            0x04 => page = v,
            0x14 => min = signed,
            0x24 => max = if min >= 0 { v as i32 } else { signed },
            0x74 => size = (v as usize).min(1024),
            0x94 => count = (v as usize).min(1024),
            0x84 => {
                id = v as u8;
                if bits[id as usize] == 0 {
                    bits[id as usize] = 8;
                }
            }
            0xA4 => stack.push((page, min, max, size, count, id)),
            0xB4 => (page, min, max, size, count, id) = stack.pop()?,
            0x08 => usages.push(full(v)),
            0x18 => span.0 = full(v),
            0x28 => span.1 = full(v),
            0x80 => {
                let start = bits[id as usize];
                bits[id as usize] += size * count;
                if v & 1 == 0 && v & 2 != 0 {
                    let i = maps.iter().position(|m| m.0.id == id).unwrap_or_else(|| {
                        maps.push((Map { id, ..Default::default() }, false, false));
                        maps.len() - 1
                    });
                    let (m, x, y) = &mut maps[i];
                    for k in 0..count {
                        let u = match usages.get(k).or(usages.last()) {
                            Some(u) => *u,
                            None if span.0 + k as u32 <= span.1 => span.0 + k as u32,
                            None => break,
                        };
                        let f = Field { bit: start + k * size, size, min, max, rel: v & 4 != 0 };
                        match u {
                            0x1_0030 if !*x => (m.x, *x) = (f, true),
                            0x1_0031 if !*y => (m.y, *y) = (f, true),
                            0x1_0038 => m.wheel = Some(f),
                            0x9_0001..=0x9_0003 => m.buttons[(u - 0x9_0001) as usize] = Some(f),
                            _ => {}
                        }
                    }
                }
                usages.clear();
                span = (0, 0);
            }
            0x90 | 0xB0 | 0xA0 | 0xC0 => {
                usages.clear();
                span = (0, 0);
            }
            _ => {}
        }
    }
    maps.into_iter().find(|m| m.1 && m.2).map(|m| m.0)
}

/// Dal ciclo principale: i movimenti; i tasti finiscono nella coda della tastiera.
pub fn pointer() -> Vec<Pointer> {
    let mut out = Vec::new();
    for (h, hids) in BUS.lock().iter_mut() {
        for d in hids {
            for _ in 0..32 {
                let Some(r) = h.poll(d.pipe) else { break };
                match &mut d.what {
                    What::Pointer(m) => {
                        if r.is_empty() || m.id != 0 && r[0] != m.id {
                            continue;
                        }
                        let mut b = 0;
                        for (i, f) in m.buttons.iter().enumerate() {
                            b |= f.is_some_and(|f| f.read(&r) != 0) as u8 * [1, 2, 4][i];
                        }
                        let wheel = -m.wheel.map_or(0, |f| f.read(&r)).clamp(-8, 8);
                        out.push(if m.x.rel {
                            Pointer { step: Some((m.x.read(&r), m.y.read(&r))), buttons: Some(b), wheel, ..Default::default() }
                        } else {
                            Pointer { x: m.x.scaled(&r), y: m.y.scaled(&r), buttons: Some(b), wheel, step: None }
                        });
                    }
                    What::Keyboard { held, last, again } => {
                        let Some(new) = r.first_chunk::<8>() else { continue };
                        if new[2] == 1 {
                            continue; // troppi tasti insieme
                        }
                        for i in 0..8 {
                            if (held[0] ^ new[0]) >> i & 1 != 0 {
                                key(0xE0 + i, new[0] >> i & 1 != 0);
                            }
                        }
                        held[2..].iter().filter(|k| **k > 3 && !new[2..].contains(k)).for_each(|k| key(*k, false));
                        for k in new[2..].iter().filter(|k| **k > 3 && !held[2..].contains(k)) {
                            key(*k, true);
                            (*last, *again) = (*k, crate::interrupts::uptime_ms() + 450);
                        }
                        *held = *new;
                    }
                }
            }
            // La ripetizione dei tasti tenuti premuti qui tocca a noi.
            if let What::Keyboard { held, last, again } = &mut d.what {
                let now = crate::interrupts::uptime_ms();
                if held[2..].contains(last) && *last != 0 && now >= *again {
                    key(*last, true);
                    *again = now + 40;
                }
            }
        }
    }
    out
}

/// Codici USB da 4 a 0x64 nei codici delle tastiere PS/2 (con 0x80: preceduti da E0).
#[rustfmt::skip]
const CODES: [u8; 97] = [
    0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13, 0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
    0x1C, 0x01, 0x0E, 0x0F, 0x39, 0x0C, 0x0D, 0x1A, 0x1B, 0x2B, 0x2B, 0x27, 0x28, 0x29, 0x33, 0x34, 0x35, 0x3A,
    0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58,
    0xB7, 0x46, 0, 0xD2, 0xC7, 0xC9, 0xD3, 0xCF, 0xD1, 0xCD, 0xCB, 0xD0, 0xC8,
    0x45, 0xB5, 0x37, 0x4A, 0x4E, 0x9C, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49, 0x52, 0x53,
    0x56,
];

fn key(k: u8, down: bool) {
    let c = match k {
        4..=0x64 => CODES[k as usize - 4],
        0x65 => 0xDD,
        0xE0..=0xE7 => [0x1D, 0x2A, 0x38, 0xDB, 0x9D, 0x36, 0xB8, 0xDC][k as usize - 0xE0],
        _ => 0,
    };
    if c == 0 {
        return;
    }
    if c & 0x80 != 0 {
        crate::interrupts::push_scancode(0xE0);
    }
    crate::interrupts::push_scancode(c & 0x7F | (!down as u8) << 7);
}

// ---------------- UHCI ----------------

struct Uhci {
    io: u16,
    /// Una pagina: canale di controllo (richiesta, dati, intestazione della coda).
    page: u64,
    devs: Vec<UDev>,
    pipes: Vec<UPipe>,
    /// Dove si aggancia il prossimo canale periodico.
    last: u64,
}

struct UDev {
    addr: u32,
    slow: bool,
    size: u16,
}

struct UPipe {
    mem: u64,
    dev: usize,
    ep: u32,
    size: u16,
    toggle: u32,
}

const TD: usize = 0x40;
const UDATA: usize = 0x400;

impl Uhci {
    fn r(&self, o: u16) -> u16 {
        unsafe { Port::new(self.io + o).read() }
    }
    fn w(&self, o: u16, v: u16) {
        unsafe { Port::new(self.io + o).write(v) }
    }

    fn new(d: &Device) -> Option<(Uhci, usize)> {
        let bar = pci::read32(d, 0x20);
        if bar & 1 == 0 {
            return None;
        }
        pci::enable_bus_master(d);
        pci::write32(d, 4, pci::read32(d, 4) & 0xFFFF | 1);
        if d.vendor == 0x8086 {
            pci::write32(d, 0xC0, pci::read32(d, 0xC0) & 0xFFFF_0000 | 0x8F00); // via l'imitazione PS/2 del BIOS
        }
        let page = low(0)?;
        let frames = low(0)?;
        let mut u = Uhci { io: (bar & 0xFFE0) as u16, page, devs: Vec::new(), pipes: Vec::new(), last: page };
        u.w(0, 4);
        wait(12);
        u.w(0, 0);
        u.w(0, 2);
        if !until(50, || u.r(0) & 2 == 0) {
            return None;
        }
        // Tutti i millisecondi passano dalla coda di controllo e poi dai canali periodici.
        put(page, 0, 1);
        put(page, 1, 1);
        (0..1024).for_each(|i| put(frames, i, page as u32 | 2));
        u.w(4, 0);
        u.w(6, 0);
        unsafe { Port::<u32>::new(u.io + 8).write(frames as u32) };
        u.w(0, 0xC1);
        wait(120);
        for p in [0x10, 0x12] {
            if u.r(p) & 0x81 != 0x81 {
                continue;
            }
            u.w(p, 0x200);
            wait(50);
            u.w(p, 0);
            wait(2);
            for _ in 0..10 {
                u.w(p, u.r(p) & 0x1000 | 0x0E);
                wait(10);
                if u.r(p) & 0x0E == 4 {
                    break;
                }
            }
            if u.r(p) & 5 != 5 {
                continue;
            }
            wait(10);
            let slow = u.r(p) & 0x100 != 0;
            u.devs.push(UDev { addr: 0, slow, size: 8 });
            let (dev, addr) = (u.devs.len() - 1, u.devs.len() as u8);
            if u.control(dev, [0, 5, addr, 0, 0, 0, 0, 0], &mut []).is_none() {
                u.devs.pop();
                u.w(p, 0);
                continue;
            }
            wait(5);
            u.devs[dev].addr = addr as u32;
        }
        let n = u.devs.len();
        Some((u, n))
    }

    /// Un pacchetto sul canale di controllo: i byte passati, o niente se e' andata male.
    fn packet_now(&self, dev: usize, pid: u32, toggle: u32, at: usize, len: usize) -> Option<usize> {
        let d = &self.devs[dev];
        put(self.page, TD / 4, 1);
        put(self.page, TD / 4 + 2, (len as u32).wrapping_sub(1) << 21 | toggle << 19 | d.addr << 8 | pid);
        put(self.page, TD / 4 + 3, self.page as u32 + at as u32);
        put(self.page, TD / 4 + 1, 3 << 27 | (d.slow as u32) << 26 | 1 << 23);
        fence(Ordering::SeqCst);
        put(self.page, 1, self.page as u32 + TD as u32);
        let ok = until(300, || get(self.page, TD / 4 + 1) & 1 << 23 == 0);
        put(self.page, 1, 1);
        fence(Ordering::SeqCst);
        let st = get(self.page, TD / 4 + 1);
        if !ok {
            wait(2);
        }
        (ok && st & 0x7E_0000 == 0).then_some((st as usize + 1) & 0x7FF)
    }
}

impl Host for Uhci {
    fn control(&mut self, dev: usize, req: [u8; 8], data: &mut [u8]) -> Option<usize> {
        let size = self.devs[dev].size.clamp(8, 64) as usize;
        unsafe { core::ptr::copy_nonoverlapping(req.as_ptr(), mem8(self.page, UDATA), 8) };
        self.packet_now(dev, 0x2D, 0, UDATA, 8)?;
        let (mut n, mut toggle) = (0, 1);
        while n < data.len() {
            let k = self.packet_now(dev, 0x69, toggle, UDATA, size.min(data.len() - n))?;
            unsafe { core::ptr::copy_nonoverlapping(mem8(self.page, UDATA), data[n..].as_mut_ptr(), k) };
            n += k;
            toggle ^= 1;
            if k < size {
                break;
            }
        }
        // La conferma va nel verso opposto ai dati.
        self.packet_now(dev, if data.is_empty() { 0x69 } else { 0xE1 }, 1, UDATA, 0)?;
        Some(n)
    }

    fn packet(&mut self, dev: usize, size: u16) -> bool {
        self.devs[dev].size = size;
        matches!(size, 8 | 16 | 32 | 64)
    }

    fn open(&mut self, dev: usize, ep: u8, size: u16, _: u8) -> Option<usize> {
        let mem = low(0)?;
        put(mem, 0, 1);
        put(mem, 1, 1);
        self.pipes.push(UPipe { mem, dev, ep: ep as u32, size: size.clamp(1, 64), toggle: 0 });
        self.arm(self.pipes.len() - 1);
        put(self.last, 0, mem as u32 | 2);
        self.last = mem;
        Some(self.pipes.len() - 1)
    }

    fn poll(&mut self, pipe: usize) -> Option<Vec<u8>> {
        let p = &mut self.pipes[pipe];
        let st = get(p.mem, TD / 4 + 1);
        if st & 1 << 23 != 0 {
            return None;
        }
        let good = st & 0x7E_0000 == 0;
        let n = if good { (st as usize + 1) & 0x7FF } else { 0 }.min(p.size as usize);
        let v = unsafe { core::slice::from_raw_parts(mem8(p.mem, UDATA), n) }.to_vec();
        p.toggle ^= good as u32;
        // Un canale bloccato (dispositivo staccato) resta fermo.
        if st & 1 << 22 == 0 {
            self.arm(pipe);
        }
        good.then_some(v)
    }
}

impl Uhci {
    fn arm(&self, pipe: usize) {
        let p = &self.pipes[pipe];
        let d = &self.devs[p.dev];
        put(p.mem, TD / 4, 1);
        put(p.mem, TD / 4 + 2, (p.size as u32 - 1) << 21 | p.toggle << 19 | p.ep << 15 | d.addr << 8 | 0x69);
        put(p.mem, TD / 4 + 3, p.mem as u32 + UDATA as u32);
        put(p.mem, TD / 4 + 1, 3 << 27 | (d.slow as u32) << 26 | 1 << 23);
        fence(Ordering::SeqCst);
        put(p.mem, 1, p.mem as u32 + TD as u32);
    }
}

// ---------------- xHCI ----------------

/// Anello di comandi o trasferimenti: 255 posti e il rimando all'inizio.
struct Ring {
    mem: u64,
    at: usize,
    cycle: u32,
}

impl Ring {
    fn new() -> Option<Ring> {
        Some(Ring { mem: low(0)?, at: 0, cycle: 1 })
    }
    fn push(&mut self, t: [u32; 4]) -> u64 {
        let here = self.mem + self.at as u64 * 16;
        self.write(t);
        if self.at == 255 {
            self.write([self.mem as u32, (self.mem >> 32) as u32, 0, 6 << 10 | 2]);
            self.at = 0;
            self.cycle ^= 1;
        }
        here
    }
    fn write(&mut self, t: [u32; 4]) {
        (0..3).for_each(|i| put(self.mem, self.at * 4 + i, t[i]));
        fence(Ordering::SeqCst);
        put(self.mem, self.at * 4 + 3, t[3] & !1 | self.cycle);
        self.at += 1;
    }
}

struct Xhci {
    op: u64,
    run: u64,
    bells: u64,
    /// Parole di un contesto: 8 o 16.
    ctx: usize,
    cmd: Ring,
    events: u64,
    at: usize,
    cycle: u32,
    devs: Vec<XDev>,
    pipes: Vec<XPipe>,
    /// Risposte ai trasferimenti non ancora lette: (posto, canale, codice, byte mancanti).
    done: Vec<(u8, u8, u8, usize)>,
}

struct XDev {
    slot: u8,
    speed: u32,
    port: u32,
    input: u64,
    ep0: Ring,
    buf: u64,
}

struct XPipe {
    slot: u8,
    /// Numero del canale secondo l'xHCI.
    dci: u8,
    ring: Ring,
    buf: u64,
    size: usize,
}

impl Xhci {
    fn new(d: &Device) -> Option<(Xhci, usize)> {
        pci::enable_bus_master(d);
        let base = map_mmio(pci::bar_mem(d, 0)?, 0x10000)?;
        let caps = rd(base + 0x10);
        // Il BIOS lascia il controller.
        let mut x = (caps >> 16) as u64 * 4;
        for _ in 0..64 {
            if x == 0 || x >= 0xFFF0 {
                break;
            }
            let v = rd(base + x);
            if v & 0xFF == 1 {
                wr(base + x, v | 1 << 24);
                until(500, || rd(base + x) & 1 << 16 == 0);
                wr(base + x + 4, rd(base + x + 4) & 0x1F_1FEE | 0xE000_0000);
                break;
            }
            let next = (v >> 8 & 0xFF) as u64 * 4;
            x = if next == 0 { 0 } else { x + next };
        }
        let op = base + (rd(base) & 0xFF) as u64;
        wr(op, rd(op) & !1);
        until(50, || rd(op + 4) & 1 != 0);
        wr(op, 2);
        if !until(1000, || rd(op) & 2 == 0 && rd(op + 4) & 1 << 11 == 0) {
            return None;
        }
        let (slots, ports) = (rd(base + 4) & 0xFF, rd(base + 4) >> 24);
        wr(op + 0x38, slots);
        let table = low(0)?;
        let p2 = rd(base + 8);
        let scratch = (p2 >> 21 & 31) << 5 | p2 >> 27;
        if scratch > 0 {
            let list = low(1)?;
            for i in 0..scratch as usize {
                put(list, i * 2, low(0)? as u32);
            }
            put(table, 0, list as u32);
        }
        let wr64 = |a: u64, v: u64| {
            wr(a, v as u32);
            wr(a + 4, (v >> 32) as u32);
        };
        wr64(op + 0x30, table);
        let cmd = Ring::new()?;
        wr64(op + 0x18, cmd.mem | 1);
        let (events, seg) = (low(0)?, low(0)?);
        put(seg, 0, events as u32);
        put(seg, 2, 256);
        let run = base + (rd(base + 0x18) & !31) as u64;
        wr(run + 0x28, 1);
        wr64(run + 0x38, events);
        wr64(run + 0x30, seg);
        wr(op, 1);
        if !until(100, || rd(op + 4) & 1 == 0) {
            return None;
        }
        let bells = base + (rd(base + 0x14) & !3) as u64;
        let ctx = if caps & 4 != 0 { 16 } else { 8 };
        let mut x = Xhci { op, run, bells, ctx, cmd, events, at: 0, cycle: 1, devs: Vec::new(), pipes: Vec::new(), done: Vec::new() };
        wait(120);
        for p in 1..=ports {
            if let Some(d) = x.attach(p, table) {
                x.devs.push(d);
            }
        }
        let n = x.devs.len();
        Some((x, n))
    }

    fn attach(&mut self, port: u32, table: u64) -> Option<XDev> {
        let r = self.op + 0x400 + (port as u64 - 1) * 16;
        // I bit da non azzerare per sbaglio: solo alimentazione e spie.
        let keep = |v: u32| v & 0x0E00_C200;
        if rd(r) & 1 == 0 {
            return None;
        }
        if rd(r) & 2 == 0 {
            wr(r, keep(rd(r)) | 1 << 4);
            until(300, || rd(r) & 1 << 21 != 0 || rd(r) & 2 != 0);
        }
        wr(r, keep(rd(r)) | 0xFE_0000);
        wait(15);
        let v = rd(r);
        if v & 3 != 3 {
            return None;
        }
        let speed = v >> 10 & 15;
        let slot = self.command([0, 0, 0, 9 << 10])?;
        let d = XDev { slot, speed, port, input: low(0)?, ep0: Ring::new()?, buf: low(0)? };
        let out = low(0)?;
        put(table, slot as usize * 2, out as u32);
        let c = self.ctx;
        put(d.input, 1, 3);
        put(d.input, c, 1 << 27 | speed << 20);
        put(d.input, c + 1, port << 16);
        let size = match speed {
            4.. => 512,
            3 => 64,
            _ => 8,
        };
        self.ep0(&d, size);
        self.command([d.input as u32, 0, 0, 11 << 10 | (slot as u32) << 24])?;
        wait(5);
        Some(d)
    }

    fn ep0(&self, d: &XDev, size: u32) {
        let e = self.ctx * 2;
        put(d.input, e + 1, size << 16 | 4 << 3 | 3 << 1);
        put(d.input, e + 2, (d.ep0.mem + d.ep0.at as u64 * 16) as u32 | d.ep0.cycle);
        put(d.input, e + 4, 8);
    }

    /// Legge gli eventi arrivati. Restituisce l'esito di un comando, se c'era.
    fn events(&mut self) -> Option<(u8, u8)> {
        let mut r = None;
        while r.is_none() && get(self.events, self.at * 4 + 3) & 1 == self.cycle {
            fence(Ordering::SeqCst);
            let e: [u32; 4] = core::array::from_fn(|i| get(self.events, self.at * 4 + i));
            let (code, slot) = ((e[2] >> 24) as u8, (e[3] >> 24) as u8);
            match e[3] >> 10 & 63 {
                32 if self.done.len() < 256 => self.done.push((slot, (e[3] >> 16 & 31) as u8, code, (e[2] & 0xFF_FFFF) as usize)),
                33 => r = Some((code, slot)),
                _ => {}
            }
            self.at += 1;
            if self.at == 256 {
                self.at = 0;
                self.cycle ^= 1;
            }
            let p = self.events + self.at as u64 * 16;
            wr(self.run + 0x38, p as u32 | 8);
            wr(self.run + 0x3C, (p >> 32) as u32);
        }
        r
    }

    /// Un comando al controller; restituisce il posto assegnato.
    fn command(&mut self, t: [u32; 4]) -> Option<u8> {
        self.cmd.push(t);
        fence(Ordering::SeqCst);
        wr(self.bells, 0);
        let mut r = None;
        until(1000, || {
            r = self.events();
            r.is_some()
        });
        r.filter(|r| r.0 == 1).map(|r| r.1)
    }

    fn take(&mut self, slot: u8, dci: u8) -> Option<(u8, usize)> {
        self.events();
        let i = self.done.iter().position(|d| (d.0, d.1) == (slot, dci))?;
        let d = self.done.remove(i);
        Some((d.2, d.3))
    }
}

impl Host for Xhci {
    fn control(&mut self, dev: usize, req: [u8; 8], data: &mut [u8]) -> Option<usize> {
        let d = &mut self.devs[dev];
        let slot = d.slot;
        let w = |i: usize| u32::from_le_bytes([req[i], req[i + 1], req[i + 2], req[i + 3]]);
        let input = !data.is_empty();
        d.ep0.push([w(0), w(4), 8, 2 << 10 | 1 << 6 | (input as u32 * 3) << 16]);
        if input {
            d.ep0.push([d.buf as u32, 0, data.len() as u32, 3 << 10 | 1 << 16 | 1 << 2 | 1 << 5]);
        }
        d.ep0.push([0, 0, 0, 4 << 10 | (!input as u32) << 16 | 1 << 5]);
        fence(Ordering::SeqCst);
        wr(self.bells + slot as u64 * 4, 1);
        let mut n = 0;
        for step in 0..1 + input as usize {
            let mut r = None;
            until(500, || {
                r = self.take(slot, 1);
                r.is_some()
            });
            match r {
                Some((1 | 13, left)) if input && step == 0 => n = data.len().saturating_sub(left),
                Some((1 | 13, _)) => {}
                Some((6, _)) => {
                    // Richiesta rifiutata: il canale va riaperto dal punto in cui siamo.
                    self.command([0, 0, 0, 14 << 10 | 1 << 16 | (slot as u32) << 24]);
                    let e = &self.devs[dev].ep0;
                    let at = e.mem + e.at as u64 * 16;
                    self.command([at as u32 | e.cycle, 0, 0, 16 << 10 | 1 << 16 | (slot as u32) << 24]);
                    return None;
                }
                _ => return None,
            }
        }
        unsafe { core::ptr::copy_nonoverlapping(mem8(self.devs[dev].buf, 0), data.as_mut_ptr(), n) };
        Some(n)
    }

    fn packet(&mut self, dev: usize, size: u16) -> bool {
        // Solo alla velocita' normale la misura non si sa in partenza.
        if self.devs[dev].speed != 1 || size == 8 {
            return true;
        }
        self.ep0(&self.devs[dev], size as u32);
        let (input, slot) = (self.devs[dev].input, self.devs[dev].slot);
        put(input, 1, 2);
        self.command([input as u32, 0, 0, 13 << 10 | (slot as u32) << 24]).is_some()
    }

    fn open(&mut self, dev: usize, ep: u8, size: u16, interval: u8) -> Option<usize> {
        let ring = Ring::new()?;
        let d = &self.devs[dev];
        let (input, slot, speed) = (d.input, d.slot, d.speed);
        let dci = ep as u32 * 2 + 1;
        let every = match speed {
            1 | 2 => (interval.max(1) as u32 * 8).ilog2().clamp(3, 10),
            _ => (interval.clamp(1, 16) - 1) as u32,
        };
        // Il numero di canali cresce con ogni interfaccia aperta.
        let top = self.pipes.iter().filter(|p| p.slot == slot).map(|p| p.dci as u32).max().unwrap_or(0).max(dci);
        put(input, 0, 0);
        put(input, 1, 1 | 1 << dci);
        put(input, self.ctx, top << 27 | speed << 20);
        put(input, self.ctx + 1, d.port << 16);
        let e = self.ctx * (dci as usize + 1);
        put(input, e, every << 16);
        put(input, e + 1, (size as u32) << 16 | 7 << 3 | 3 << 1);
        put(input, e + 2, ring.mem as u32 | 1);
        put(input, e + 3, 0);
        put(input, e + 4, (size as u32) << 16 | size as u32);
        self.command([input as u32, 0, 0, 12 << 10 | (slot as u32) << 24])?;
        self.pipes.push(XPipe { slot, dci: dci as u8, ring, buf: low(0)?, size: (size as usize).clamp(1, 1024) });
        let n = self.pipes.len() - 1;
        self.arm(n);
        Some(n)
    }

    fn poll(&mut self, pipe: usize) -> Option<Vec<u8>> {
        let (slot, dci) = (self.pipes[pipe].slot, self.pipes[pipe].dci);
        let (code, left) = self.take(slot, dci)?;
        if !matches!(code, 1 | 13) {
            return None; // staccato o bloccato: il canale resta fermo
        }
        let p = &self.pipes[pipe];
        let v = unsafe { core::slice::from_raw_parts(mem8(p.buf, 0), p.size.saturating_sub(left)) }.to_vec();
        self.arm(pipe);
        Some(v)
    }
}

impl Xhci {
    fn arm(&mut self, pipe: usize) {
        let p = &mut self.pipes[pipe];
        p.ring.push([p.buf as u32, 0, p.size as u32, 1 << 10 | 1 << 5 | 1 << 2]);
        fence(Ordering::SeqCst);
        wr(self.bells + p.slot as u64 * 4, p.dci as u32);
    }
}
