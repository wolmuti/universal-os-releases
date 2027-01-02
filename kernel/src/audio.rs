//! Suono: schede HD Audio, AC97 (VirtualBox) ed Ensoniq (VMware), sempre a 48 kHz stereo 16 bit.
//!
//! I programmi mandano il suono a PulseAudio, che lo mescola e lo scrive qui. La scheda legge
//! in cerchio un buffer in memoria; noi scriviamo davanti a lei.

use crate::errno::{EAGAIN, ERESTART};
use crate::paging::{map_mmio, phys_to_virt};
use crate::process::{self, WaitQueue, Wake};
use crate::smp::Bkl;
use crate::{memory, mm, pci};
use core::sync::atomic::{AtomicU32, Ordering};
use alloc::string::String;
use alloc::vec::Vec;
use x86_64::instructions::port::Port;

const RING: usize = 65536;
/// Quanto suono si tiene pronto: 125 ms.
const AHEAD: u64 = 24000;

struct Dev {
    card: Card,
    buf: *mut u8,
    /// Byte suonati e scritti dall'inizio.
    played: u64,
    written: u64,
    /// Chi sta suonando: processo e punto a cui e' arrivato. Piu' programmi insieme si sommano.
    voices: [(u32, u64); 16],
    pos: usize,
    running: bool,
    name: String,
}
unsafe impl Send for Dev {}

enum Card {
    Hda { base: u64, sd: u64 },
    Ac97 { bm: u16 },
    Es { io: u16 },
    /// Cuffie Bluetooth: il tempo lo da' `dente`.
    Air,
}

static DEV: Bkl<Option<Dev>> = Bkl::new(None);
static WQ: WaitQueue = WaitQueue::new();

fn outl(p: u16, v: u32) {
    unsafe { Port::new(p).write(v) }
}
fn inl(p: u16) -> u32 {
    unsafe { Port::new(p).read() }
}
fn outw(p: u16, v: u16) {
    unsafe { Port::new(p).write(v) }
}
fn inw(p: u16) -> u16 {
    unsafe { Port::new(p).read() }
}
fn outb(p: u16, v: u8) {
    unsafe { Port::new(p).write(v) }
}
fn inb(p: u16) -> u8 {
    unsafe { Port::new(p).read() }
}
fn w32(a: u64, v: u32) {
    unsafe { (a as *mut u32).write_volatile(v) }
}
fn r32(a: u64) -> u32 {
    unsafe { (a as *const u32).read_volatile() }
}
fn w16(a: u64, v: u16) {
    unsafe { (a as *mut u16).write_volatile(v) }
}
fn r16(a: u64) -> u16 {
    unsafe { (a as *const u16).read_volatile() }
}
fn w8(a: u64, v: u8) {
    unsafe { (a as *mut u8).write_volatile(v) }
}
fn r8(a: u64) -> u8 {
    unsafe { (a as *const u8).read_volatile() }
}
fn delay(us: u64) {
    let t = crate::time::mono_ns();
    while crate::time::mono_ns() - t < us * 1000 {
        core::hint::spin_loop();
    }
}
fn until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    for _ in 0..ms * 20 {
        if f() {
            return true;
        }
        delay(50);
    }
    false
}

/// Memoria contigua sotto i 4 GiB (le schede vecchie non arrivano oltre).
pub fn low(order: usize) -> Option<u64> {
    let p = memory::alloc_order_low(order)?;
    unsafe { core::ptr::write_bytes(phys_to_virt(p), 0, 4096 << order) };
    Some(p)
}

pub fn init() {
    for d in pci::scan() {
        if d.class != 4 {
            continue;
        }
        let Some(buf) = low(4) else { return };
        let r = match (d.vendor, d.device, d.subclass) {
            (_, _, 3) => hda(&d, buf).map(|c| (c, "HD Audio")),
            (0x1274, 0x5000, _) => ensoniq(&d, buf, true).map(|c| (c, "Ensoniq ES1370")),
            (0x1274, _, _) => ensoniq(&d, buf, false).map(|c| (c, "Ensoniq ES1371")),
            (_, _, 1) => ac97(&d, buf).map(|c| (c, "AC97")),
            _ => None,
        };
        match r {
            Some((card, name)) => {
                crate::serial_log(format_args!("[suono] scheda {name}"));
                let d = Dev { card, buf: phys_to_virt(buf), played: 0, written: 0, voices: [(0, 0); 16], pos: 0, running: false, name: String::from(name) };
                // Casse o cuffie USB trovate prima della scheda: il suono resta a loro, la scheda aspetta.
                if DEV.g().as_ref().is_some_and(|d| matches!(d.card, Card::Air)) {
                    *SPARE.g() = Some(d);
                } else {
                    *DEV.g() = Some(d);
                }
                return;
            }
            None => memory::free_order(buf, 4),
        }
    }
}

pub fn name() -> Option<String> {
    crate::smp::with_bkl(|| DEV.g().as_ref().map(|d| d.name.clone()))
}

// ---------------- HD Audio ----------------

struct Codec {
    base: u64,
    corb: *mut u32,
    rirb: *mut u64,
    wp: usize,
    rp: usize,
    addr: u32,
}

impl Codec {
    fn cmd(&mut self, nid: u32, v: u32) -> u32 {
        self.wp = (self.wp + 1) % 256;
        unsafe { self.corb.add(self.wp).write_volatile(self.addr << 28 | nid << 20 | v) };
        w16(self.base + 0x48, self.wp as u16);
        loop {
            let b = self.base;
            let rp = self.rp;
            if !until(50, || r16(b + 0x58) as usize & 0xFF != rp) {
                return 0;
            }
            self.rp = (self.rp + 1) % 256;
            w8(b + 0x5D, 5);
            let r = unsafe { self.rirb.add(self.rp).read_volatile() };
            // Le risposte "spontanee" non interessano.
            if r >> 36 & 1 == 0 {
                return r as u32;
            }
        }
    }
    fn param(&mut self, nid: u32, p: u32) -> u32 {
        self.cmd(nid, 0xF0000 | p)
    }
    fn connections(&mut self, nid: u32) -> Vec<u32> {
        let n = self.param(nid, 0x0E);
        let (count, long) = (n & 0x7F, n & 0x80 != 0);
        let (per, bits) = if long { (2, 16) } else { (4, 8) };
        let mut v: Vec<u32> = Vec::new();
        let mut i = 0;
        while i < count {
            let r = self.cmd(nid, 0xF0200 | i);
            for k in 0..per.min(count - i) {
                let e = r >> (k * bits) & ((1 << bits) - 1);
                let (range, id) = (e >> (bits - 1) != 0, e & ((1 << (bits - 1)) - 1));
                match v.last().copied() {
                    Some(l) if range && l < id => v.extend(l + 1..=id),
                    _ => v.push(id),
                }
            }
            i += per;
        }
        v
    }
    /// Apre la strada dal connettore `nid` fino a un convertitore.
    fn route(&mut self, nid: u32, depth: u32) -> bool {
        let cap = self.param(nid, 9);
        let kind = cap >> 20 & 0xF;
        self.cmd(nid, 0x70500);
        if kind == 0 {
            self.cmd(nid, 0x20000 | 0x11); // 48 kHz, 16 bit, stereo
            self.cmd(nid, 0x70610); // flusso 1
            self.gain(nid, 0);
            return true;
        }
        if depth > 5 {
            return false;
        }
        for (i, c) in self.connections(nid).into_iter().enumerate() {
            if matches!(self.param(c, 9) >> 20 & 0xF, 0 | 2 | 3) && self.route(c, depth + 1) {
                if kind != 2 {
                    self.cmd(nid, 0x70100 | i as u32);
                }
                self.gain(nid, i as u32);
                return true;
            }
        }
        false
    }
    /// Apre la strada da `nid` (convertitore d'ingresso, mixer o selettore) fino al connettore `pin`.
    fn route_in(&mut self, nid: u32, pin: u32, depth: u32) -> bool {
        let kind = self.param(nid, 9) >> 20 & 0xF;
        self.cmd(nid, 0x70500);
        for (i, c) in self.connections(nid).into_iter().enumerate() {
            let there = c == pin || (depth < 4 && matches!(self.param(c, 9) >> 20 & 0xF, 2 | 3) && self.route_in(c, pin, depth + 1));
            if there {
                if kind != 2 {
                    self.cmd(nid, 0x70100 | i as u32);
                }
                self.gain(nid, i as u32);
                return true;
            }
        }
        false
    }
    /// Il microfono (o l'ingresso di linea) del gruppo `fg`, portato a un convertitore sul flusso 2.
    fn ear(&mut self, fg: u32) -> bool {
        let n = self.param(fg, 4);
        let all = (n >> 16 & 0xFF)..(n >> 16 & 0xFF) + (n & 0xFF);
        // Prima i microfoni (0xA), poi l'ingresso di linea (8).
        for want in [0xA, 8] {
            for pin in all.clone() {
                if self.param(pin, 9) >> 20 & 0xF != 4 || self.param(pin, 0x0C) & 0x20 == 0 {
                    continue;
                }
                let cfg = self.cmd(pin, 0xF1C00);
                if cfg >> 30 == 1 || cfg >> 20 & 0xF != want {
                    continue;
                }
                for adc in all.clone() {
                    if self.param(adc, 9) >> 20 & 0xF == 1 && self.route_in(adc, pin, 0) {
                        self.cmd(pin, 0x70500);
                        self.cmd(pin, if want == 0xA { 0x70724 } else { 0x70720 });
                        self.cmd(adc, 0x20000 | 0x11);
                        self.cmd(adc, 0x70620);
                        return true;
                    }
                }
            }
        }
        false
    }
    /// Volume pieno in uscita e sull'ingresso `i`.
    fn gain(&mut self, nid: u32, i: u32) {
        let cap = self.param(nid, 9);
        let own = cap & 8 != 0;
        let g = |c: u32| (c & 0x7F).min(0x7F);
        if cap & 4 != 0 {
            let a = if own { self.param(nid, 0x12) } else { self.param(1, 0x12) };
            self.cmd(nid, 0x3B000 | g(a));
        }
        if cap & 2 != 0 {
            let a = if own { self.param(nid, 0x0D) } else { self.param(1, 0x0D) };
            self.cmd(nid, 0x37000 | (i & 15) << 8 | g(a));
        }
    }
}

fn hda(d: &pci::Device, buf: u64) -> Option<Card> {
    let base = map_mmio(pci::bar_mem(d, 0)?, 0x4000)?;
    pci::enable_bus_master(d);
    w32(base + 8, 0);
    until(20, || r32(base + 8) & 1 == 0);
    delay(200);
    w32(base + 8, 1);
    if !until(100, || r32(base + 8) & 1 != 0) {
        return None;
    }
    delay(2000);
    let codecs = r16(base + 0x0E);
    let page = low(1)?;
    let (corb, rirb) = (page, page + 2048);
    w8(base + 0x4C, 0);
    w8(base + 0x5C, 0);
    w32(base + 0x40, corb as u32);
    w32(base + 0x44, (corb >> 32) as u32);
    w8(base + 0x4E, 2);
    w32(base + 0x50, rirb as u32);
    w32(base + 0x54, (rirb >> 32) as u32);
    w8(base + 0x5E, 2);
    w16(base + 0x4A, 0x8000);
    until(5, || r16(base + 0x4A) & 0x8000 != 0);
    w16(base + 0x4A, 0);
    until(5, || r16(base + 0x4A) & 0x8000 == 0);
    w16(base + 0x48, 0);
    w16(base + 0x58, 0x8000);
    w16(base + 0x5A, 1);
    // Il bit di "interrupt" delle risposte serve solo a non fermare la coda: gli interrupt restano spenti.
    w8(base + 0x5C, 3);
    w8(base + 0x4C, 2);
    let mut found = false;
    let mut ear = false;
    let mut c = Codec { base, corb: phys_to_virt(corb) as *mut u32, rirb: phys_to_virt(rirb) as *mut u64, wp: 0, rp: 0, addr: 0 };
    for a in (0..15).filter(|a| codecs & 1 << a != 0) {
        c.addr = a;
        let n = c.param(0, 4);
        for fg in (n >> 16 & 0xFF)..(n >> 16 & 0xFF) + (n & 0xFF) {
            if c.param(fg, 5) & 0xFF != 1 {
                continue;
            }
            c.cmd(fg, 0x70500);
            delay(1000);
            let n = c.param(fg, 4);
            for nid in (n >> 16 & 0xFF)..(n >> 16 & 0xFF) + (n & 0xFF) {
                if c.param(nid, 9) >> 20 & 0xF != 4 || c.param(nid, 0x0C) & 0x10 == 0 {
                    continue;
                }
                // Solo uscita di linea, altoparlanti e cuffie, se c'e' qualcosa di collegato.
                let cfg = c.cmd(nid, 0xF1C00);
                if cfg >> 30 == 1 || cfg >> 20 & 0xF > 2 {
                    continue;
                }
                if c.route(nid, 0) {
                    c.cmd(nid, 0x707C0);
                    c.cmd(nid, 0x70C02);
                    found = true;
                }
            }
            if found {
                ear = c.ear(fg);
                break;
            }
        }
        if found {
            break;
        }
    }
    if !found {
        return None;
    }
    let bdl = low(0)?;
    for i in 0..2u64 {
        let e = phys_to_virt(bdl + i * 16) as *mut u32;
        let p = buf + i * (RING as u64 / 2);
        unsafe {
            e.write_volatile(p as u32);
            e.add(1).write_volatile((p >> 32) as u32);
            e.add(2).write_volatile(RING as u32 / 2);
            e.add(3).write_volatile(0);
        }
    }
    let sd = base + 0x80 + 0x20 * (r16(base) as u64 >> 8 & 15);
    w8(sd, 1);
    until(5, || r8(sd) & 1 != 0);
    w8(sd, 0);
    until(5, || r8(sd) & 1 == 0);
    w32(sd + 8, RING as u32);
    w16(sd + 0x0C, 1);
    w16(sd + 0x12, 0x11);
    w32(sd + 0x18, bdl as u32);
    w32(sd + 0x1C, (bdl >> 32) as u32);
    w8(sd + 2, 0x10);
    // Il primo flusso d'ingresso, per il microfono.
    if let (true, true, Some(ring), Some(bdl)) = (ear, r16(base) >> 8 & 15 > 0, low(EAR_ORDER), low(0)) {
        for i in 0..2u64 {
            let e = phys_to_virt(bdl + i * 16) as *mut u32;
            let p = ring + i * (EAR_RING as u64 / 2);
            unsafe {
                e.write_volatile(p as u32);
                e.add(1).write_volatile((p >> 32) as u32);
                e.add(2).write_volatile(EAR_RING as u32 / 2);
                e.add(3).write_volatile(0);
            }
        }
        let sd = base + 0x80;
        w8(sd, 1);
        until(5, || r8(sd) & 1 != 0);
        w8(sd, 0);
        until(5, || r8(sd) & 1 == 0);
        w32(sd + 8, EAR_RING as u32);
        w16(sd + 0x0C, 1);
        w16(sd + 0x12, 0x11);
        w32(sd + 0x18, bdl as u32);
        w32(sd + 0x1C, (bdl >> 32) as u32);
        w8(sd + 2, 0x20);
        *MIC.g() = Some(Mic::new(Ear::Hda { sd }, ring));
    }
    Some(Card::Hda { base, sd })
}

// ---------------- AC97 ----------------

fn bar_io(d: &pci::Device, n: u8) -> u16 {
    let c = pci::read32(d, 4);
    pci::write32(d, 4, c & 0xFFFF | 5);
    (pci::read32(d, 0x10 + 4 * n) & 0xFFFC) as u16
}

fn ac97(d: &pci::Device, buf: u64) -> Option<Card> {
    let (mix, bm) = (bar_io(d, 0), bar_io(d, 1));
    if mix == 0 || bm == 0 {
        return None;
    }
    outl(bm + 0x2C, 2);
    until(100, || inl(bm + 0x30) & 0x100 != 0);
    outw(mix, 0);
    outw(mix + 0x02, 0);
    outw(mix + 0x04, 0);
    outw(mix + 0x18, 0x0808);
    outw(mix + 0x2A, inw(mix + 0x2A) | 1);
    outw(mix + 0x2C, 48000);
    let p = low(0)?;
    for i in 0..32u64 {
        let e = phys_to_virt(p + i * 8) as *mut u32;
        unsafe {
            e.write_volatile((buf + i * 2048) as u32);
            e.add(1).write_volatile(1024);
        }
    }
    outb(bm + 0x1B, 2);
    until(5, || inb(bm + 0x1B) & 2 == 0);
    outl(bm + 0x10, p as u32);
    outb(bm + 0x15, 31);
    // L'ingresso: microfono, guadagno medio, 48 kHz.
    if let (Some(ring), Some(p)) = (low(EAR_ORDER), low(0)) {
        outw(mix + 0x1A, 0);
        outw(mix + 0x1C, 0x0808);
        outw(mix + 0x0E, 0x8048);
        outw(mix + 0x32, 48000);
        for i in 0..32u64 {
            let e = phys_to_virt(p + i * 8) as *mut u32;
            unsafe {
                e.write_volatile((ring + i * (EAR_RING as u64 / 32)) as u32);
                e.add(1).write_volatile(EAR_RING as u32 / 64);
            }
        }
        outb(bm + 0x0B, 2);
        until(5, || inb(bm + 0x0B) & 2 == 0);
        outl(bm, p as u32);
        outb(bm + 0x05, 31);
        *MIC.g() = Some(Mic::new(Ear::Ac97 { bm }, ring));
    }
    Some(Card::Ac97 { bm })
}

// ---------------- Ensoniq ----------------

fn src_ready(io: u16) -> u32 {
    until(5, || inl(io + 0x10) & 1 << 23 == 0);
    inl(io + 0x10)
}
fn src_write(io: u16, reg: u32, v: u32) {
    let r = src_ready(io) & 0x78_0000;
    outl(io + 0x10, r | reg << 25 | 1 << 24 | v & 0xFFFF);
}
fn src_read(io: u16, reg: u32) -> u32 {
    let r = src_ready(io) & 0x78_0000;
    outl(io + 0x10, r | reg << 25);
    src_ready(io) & 0xFFFF
}
fn es_codec(io: u16, reg: u32, v: u32) {
    until(5, || inl(io + 0x14) & 1 << 30 == 0);
    let old = src_ready(io) & 0x78_0000;
    outl(io + 0x14, reg << 16 | v);
    src_ready(io);
    outl(io + 0x10, old);
}

fn ensoniq(d: &pci::Device, buf: u64, old: bool) -> Option<Card> {
    let io = bar_io(d, 0);
    if io == 0 {
        return None;
    }
    outl(io + 0x20, 0);
    if old {
        // ES1370: divisore per 48 kHz, uscita accesa.
        outl(io, 1 << 1 | 1 << 30 | ((1411200 / 48000 - 2) << 16));
        for (r, v) in [(0x16u16, 3u16), (0x17, 0), (0x18, 0), (0, 0), (1, 0), (2, 0), (3, 0), (0x0F, 0)] {
            outw(io + 0x10, r << 8 | v);
            delay(100);
        }
    } else {
        outl(io, 0);
        delay(100);
        // Riavvio del codec AC97.
        outl(io, 1 << 14);
        delay(30);
        outl(io, 0);
        delay(20_000);
        // Convertitore di frequenza: tutto a zero, poi 48 kHz.
        src_ready(io);
        outl(io + 0x10, 1 << 22);
        for r in 0..0x80 {
            src_write(io, r, 0);
        }
        for r in [0x70, 0x74] {
            src_write(io, r, 16 << 4);
            src_write(io, r + 1, 16 << 10);
        }
        for r in [0x6C, 0x6D, 0x7C, 0x7D, 0x7E, 0x7F] {
            src_write(io, r, 1 << 12);
        }
        let freq = ((48000u32 << 15) + 1500) / 3000;
        for r in [0x70, 0x74] {
            let v = src_read(io, r + 1) & 0xFF | freq >> 5 & 0xFC00;
            src_write(io, r + 1, v);
            src_write(io, r + 3, freq & 0x7FFF);
        }
        src_ready(io);
        outl(io + 0x10, 0);
        es_codec(io, 0x00, 0);
        delay(1000);
        es_codec(io, 0x02, 0);
        es_codec(io, 0x04, 0);
        es_codec(io, 0x18, 0x0808);
        es_codec(io, 0x26, 0);
    }
    outl(io + 0x0C, 0xC);
    outl(io + 0x38, buf as u32);
    outl(io + 0x3C, RING as u32 / 4 - 1);
    outl(io + 0x28, RING as u32 / 4 - 1);
    Some(Card::Es { io })
}

// ---------------- riproduzione ----------------

impl Dev {
    fn hw(&self) -> usize {
        (match self.card {
            Card::Hda { sd, .. } => r32(sd + 4) as usize,
            Card::Ac97 { bm } => {
                // Se il blocco cambia mentre leggiamo si riprova.
                loop {
                    let c = inb(bm + 0x14);
                    let left = inw(bm + 0x18) as usize * 2;
                    if inb(bm + 0x14) == c {
                        break c as usize * 2048 + 2048usize.saturating_sub(left);
                    }
                }
            }
            Card::Es { io } => {
                outl(io + 0x0C, 0xC);
                (inl(io + 0x3C) >> 16) as usize * 4
            }
            Card::Air => AIR.load(Ordering::Relaxed),
        }) % RING
            & !3
    }
    fn run(&mut self, on: bool) {
        match self.card {
            Card::Hda { base, sd } => {
                w8(sd, if on { 2 } else { 0 });
                let _ = base;
            }
            Card::Ac97 { bm } => {
                outb(bm + 0x15, (inb(bm + 0x14).wrapping_sub(1)) & 31);
                outb(bm + 0x1B, on as u8);
            }
            Card::Es { io } => {
                let c = inl(io) & !(1 << 5);
                if on {
                    outl(io + 0x20, 2 << 19 | 3 << 2);
                }
                outl(io, if on { c | 1 << 5 } else { c });
            }
            Card::Air => {}
        }
        self.running = on;
    }
    /// Aggiorna il conto di quanto e' stato suonato.
    fn update(&mut self) {
        if !self.running {
            return;
        }
        let h = self.hw();
        self.played += ((h + RING - self.pos) % RING) as u64;
        self.pos = h;
        if let Card::Ac97 { bm } = self.card {
            outb(bm + 0x15, (inb(bm + 0x14).wrapping_sub(1)) & 31);
        }
        if self.played >= self.written {
            // Finito: silenzio e scheda ferma.
            self.run(false);
            unsafe { core::ptr::write_bytes(self.buf, 0, RING) };
            self.pos = self.hw();
            self.written = self.played;
        }
    }
    fn room(&mut self) -> usize {
        AHEAD.saturating_sub(self.cursor() - self.played) as usize & !3
    }
    /// La voce del processo attuale: la sua, oppure la piu' vecchia.
    fn voice(&mut self) -> &mut (u32, u64) {
        let me = process::current().proc.as_ref().map_or(0, |p| p.pid);
        let i = self.voices.iter().position(|v| v.0 == me).unwrap_or_else(|| {
            let i = (0..self.voices.len()).min_by_key(|&i| self.voices[i].1).unwrap_or(0);
            self.voices[i] = (me, 0);
            i
        });
        &mut self.voices[i]
    }
    /// Dove scrive adesso: subito dopo i suoi campioni ancora da suonare, oppure da adesso.
    fn cursor(&mut self) -> u64 {
        let p = self.played;
        let v = self.voice();
        v.1 = v.1.max(p);
        v.1
    }
}

impl Dev {
    /// Mette al massimo `k` byte (non piu' di `room`) dopo quelli gia' scritti da questa voce.
    fn add(&mut self, k: usize, fill: impl FnOnce(&mut [u8]) -> Result<(), i32>) -> Result<usize, i32> {
        let d = self;
        // La posizione di scrittura nel cerchio: quanto manca da suonare, dopo il punto attuale.
        let cur = d.cursor();
        let at = (d.pos + (cur - d.played) as usize) % RING;
        let k = k.min(RING - at);
        // Dove un altro programma ha gia' scritto si somma, il resto si copia.
        let mixed = (d.written.saturating_sub(cur) as usize).min(k) & !1;
        let old = unsafe { core::slice::from_raw_parts(d.buf.add(at) as *const i16, mixed / 2) }.to_vec();
        fill(unsafe { core::slice::from_raw_parts_mut(d.buf.add(at), k) })?;
        let v = VOLUME.load(Ordering::Relaxed);
        if v < 100 {
            // Campioni a 16 bit; la scala quadratica segue meglio l'orecchio.
            let gain = (v * v * 65536 / 10_000) as i32;
            for s in unsafe { core::slice::from_raw_parts_mut(d.buf.add(at) as *mut i16, k / 2) } {
                *s = ((*s as i32 * gain) >> 16) as i16;
            }
        }
        for (i, o) in old.iter().enumerate() {
            let s = unsafe { &mut *(d.buf.add(at) as *mut i16).add(i) };
            *s = s.saturating_add(*o);
        }
        d.voice().1 = cur + k as u64;
        d.written = d.written.max(cur + k as u64);
        if !d.running && d.written - d.played >= AHEAD / 2 {
            d.run(true);
        }
        Ok(k)
    }
}

/// Dove sono arrivate le cuffie nel cerchio.
static AIR: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// La scheda vera mentre suonano le cuffie, e il cerchio delle cuffie.
static SPARE: Bkl<Option<Dev>> = Bkl::new(None);
static AIR_BUF: Bkl<Option<u64>> = Bkl::new(None);

/// Il suono va alle cuffie con questo nome, o torna alla scheda.
pub fn air(name: Option<&str>) {
    static NOW: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if NOW.load(Ordering::Relaxed) == name.is_some() {
        return;
    }
    crate::smp::with_bkl(|| {
        match name {
            Some(n) => {
                let b = AIR_BUF.g();
                if b.is_none() {
                    *b = low(4);
                }
                let Some(b) = *b else { return };
                if let Some(d) = DEV.g().as_mut().filter(|d| d.running) {
                    d.run(false);
                }
                *SPARE.g() = DEV.g().take();
                AIR.store(0, Ordering::Relaxed);
                *DEV.g() = Some(Dev { card: Card::Air, buf: phys_to_virt(b), played: 0, written: 0, voices: [(0, 0); 16], pos: 0, running: false, name: String::from(n) });
            }
            None => {
                *DEV.g() = SPARE.g().take().map(|mut d| {
                    // Cio' che era rimasto a meta' non si riprende.
                    unsafe { core::ptr::write_bytes(d.buf, 0, RING) };
                    (d.played, d.written, d.voices) = (0, 0, [(0, 0); 16]);
                    d.pos = d.hw();
                    d
                });
            }
        }
        NOW.store(name.is_some(), Ordering::Relaxed);
        WQ.wake_all();
    });
}
pub fn air_running() -> bool {
    crate::smp::with_bkl(|| DEV.g().as_ref().is_some_and(|d| matches!(d.card, Card::Air) && d.running))
}
/// I prossimi campioni per le cuffie, al massimo `n` coppie: solo quelli gia' scritti.
pub fn air_take(n: usize) -> Vec<i16> {
    crate::smp::with_bkl(|| {
        let Some(d) = DEV.g().as_mut().filter(|d| matches!(d.card, Card::Air)) else { return Vec::new() };
        d.update();
        let mut left = (d.written - d.played).min(n as u64 * 4) as usize & !3;
        let mut out = Vec::with_capacity(left / 2);
        let mut at = AIR.load(Ordering::Relaxed);
        while left > 0 {
            let k = left.min(RING - at);
            out.extend_from_slice(unsafe { core::slice::from_raw_parts(d.buf.add(at) as *const i16, k / 2) });
            at = (at + k) % RING;
            left -= k;
        }
        AIR.store(at, Ordering::Relaxed);
        d.update();
        if d.room() >= 2048 {
            WQ.wake_all();
        }
        out
    })
}

/// Suono di prova: campioni che mancano. Si chiede da dove il blocco del nucleo non si puo' prendere.
static CHIME: AtomicU32 = AtomicU32::new(0);
const CHIME_LEN: u32 = 48_000;

/// Due note, per sentire se l'audio va.
pub fn chime() {
    CHIME.store(CHIME_LEN, Ordering::Release);
}

/// I prossimi campioni delle due note, finche' c'e' posto.
fn ring(d: &mut Dev) {
    let left = CHIME.load(Ordering::Acquire);
    if left == 0 {
        return;
    }
    d.update();
    let mut n = CHIME_LEN - left;
    while n < CHIME_LEN {
        let k = d.room().min(((CHIME_LEN - n) * 4) as usize);
        if k == 0 {
            break;
        }
        let first = n;
        let r = d.add(k, |to| {
            for (i, s) in to.chunks_exact_mut(4).enumerate() {
                let v = note(first + i as u32).to_le_bytes();
                s[..2].copy_from_slice(&v);
                s[2..].copy_from_slice(&v);
            }
            Ok(())
        });
        n += r.unwrap_or(0) as u32 / 4;
    }
    CHIME.store(CHIME_LEN - n, Ordering::Release);
}

/// La (659 e 880 Hz): onda morbida fatta di parabole, che si spegne piano.
fn note(n: u32) -> i16 {
    let half = CHIME_LEN / 2;
    let (hz, at) = if n < half { (659, n) } else { (880, n - half) };
    let phase = (at as u64 * hz * 65536 / 48_000 % 65536) as i64;
    let x = phase % 32768;
    let wave = x * (32768 - x) * 4 / 32768 * if phase < 32768 { 1 } else { -1 };
    let attack = (at as i64).min(480) * 65536 / 480;
    let fade = (half - at) as i64 * 65536 / half as i64;
    (wave * attack / 65536 * fade / 65536 * fade / 65536 * 2 / 5) as i16
}

// ---------------- microfono ----------------

const EAR_ORDER: usize = 6;
/// Il cerchio d'ingresso: poco piu' di un secondo a 48 kHz stereo.
const EAR_RING: usize = 4096 << EAR_ORDER;
/// I campioni che escono da qui: una sola voce, 24 kHz.
pub const EAR_HZ: u32 = 24_000;
/// Venti minuti.
const EAR_MAX: usize = EAR_HZ as usize * 60 * 20;

enum Ear {
    Hda { sd: u64 },
    Ac97 { bm: u16 },
}

struct Mic {
    ear: Ear,
    buf: u64,
    pos: usize,
    on: bool,
    take: Vec<i16>,
    peak: u16,
}

static MIC: Bkl<Option<Mic>> = Bkl::new(None);

impl Mic {
    fn new(ear: Ear, ring: u64) -> Mic {
        Mic { ear, buf: phys_to_virt(ring) as u64, pos: 0, on: false, take: Vec::new(), peak: 0 }
    }
    fn hw(&self) -> usize {
        (match self.ear {
            Ear::Hda { sd } => r32(sd + 4) as usize,
            Ear::Ac97 { bm } => {
                let block = EAR_RING / 32;
                loop {
                    let c = inb(bm + 0x04);
                    let left = inw(bm + 0x08) as usize * 2;
                    if inb(bm + 0x04) == c {
                        break c as usize * block + block.saturating_sub(left);
                    }
                }
            }
        }) % EAR_RING
            & !7
    }
    fn run(&mut self, on: bool) {
        match self.ear {
            Ear::Hda { sd } => w8(sd, if on { 2 } else { 0 }),
            Ear::Ac97 { bm } => {
                outb(bm + 0x05, inb(bm + 0x04).wrapping_sub(1) & 31);
                outb(bm + 0x0B, on as u8);
            }
        }
        self.on = on;
        self.pos = self.hw();
    }
    /// Porta via quello che e' arrivato: due coppie stereo diventano un campione.
    fn gather(&mut self) {
        if !self.on {
            return;
        }
        let h = self.hw();
        let ring = unsafe { core::slice::from_raw_parts(self.buf as *const i16, EAR_RING / 2) };
        while self.pos != h {
            let i = self.pos / 2;
            let v = (ring[i] as i32 + ring[i + 1] as i32 + ring[i + 2] as i32 + ring[i + 3] as i32) / 4;
            self.peak = self.peak.max(v.unsigned_abs() as u16);
            if self.take.len() < EAR_MAX {
                self.take.push(v as i16);
            }
            self.pos = (self.pos + 8) % EAR_RING;
        }
        if let Ear::Ac97 { bm } = self.ear {
            outb(bm + 0x05, inb(bm + 0x04).wrapping_sub(1) & 31);
        }
    }
}

/// C'e' un ingresso da cui registrare?
pub fn mic() -> bool {
    crate::smp::with_bkl(|| MIC.g().is_some())
}

/// Comincia o smette di ascoltare. Smettendo restituisce tutto quello che ha sentito.
pub fn listen(on: bool) -> Vec<i16> {
    crate::smp::with_bkl(|| {
        let Some(m) = MIC.g() else { return Vec::new() };
        if on {
            m.take = Vec::new();
            m.peak = 0;
            m.run(true);
            Vec::new()
        } else {
            m.gather();
            m.run(false);
            core::mem::take(&mut m.take)
        }
    })
}

/// Quanti campioni finora, se si e' arrivati al massimo, e il picco dall'ultima domanda (0-32767).
pub fn heard() -> (usize, bool, u16) {
    crate::smp::with_bkl(|| MIC.g().as_mut().map(|m| (m.take.len(), m.take.len() >= EAR_MAX, core::mem::take(&mut m.peak))).unwrap_or((0, false, 0)))
}

/// Una registrazione da far sentire (una voce, 24 kHz), e a che punto e'.
static PLAY: Bkl<(Vec<i16>, usize)> = Bkl::new((Vec::new(), 0));

/// Fa sentire questi campioni; una lista vuota ferma.
pub fn play(samples: Vec<i16>) {
    crate::smp::with_bkl(|| *PLAY.g() = (samples, 0));
}

/// Quanti campioni restano da far sentire.
pub fn playing() -> usize {
    crate::smp::with_bkl(|| {
        let p = PLAY.g();
        p.0.len() - p.1
    })
}

fn replay(d: &mut Dev) {
    let p = PLAY.g();
    if p.1 >= p.0.len() {
        if !p.0.is_empty() {
            *p = (Vec::new(), 0);
        }
        return;
    }
    d.update();
    loop {
        // Ogni campione diventa due coppie stereo: 8 byte.
        let k = d.room().min((p.0.len() - p.1) * 8) & !7;
        if k == 0 {
            break;
        }
        let from = &p.0[p.1..];
        let r = d.add(k, |to| {
            for (s, v) in to.chunks_exact_mut(8).zip(from) {
                let v = v.to_le_bytes();
                for c in s.chunks_exact_mut(2) {
                    c.copy_from_slice(&v);
                }
            }
            Ok(())
        });
        let done = r.unwrap_or(0) / 8;
        if done == 0 {
            break;
        }
        p.1 += done;
        if p.1 >= p.0.len() {
            break;
        }
    }
}

/// Dal ciclo principale, circa 100 volte al secondo.
pub fn tick() {
    crate::smp::with_bkl(|| {
        if let Some(m) = MIC.g() {
            m.gather();
        }
        if let Some(d) = DEV.g() {
            ring(d);
            replay(d);
            if d.running {
                d.update();
                if d.room() >= 2048 {
                    WQ.wake_all();
                }
            }
        }
    });
}

/// Volume generale, da 0 a 100.
pub static VOLUME: AtomicU32 = AtomicU32::new(100);

pub fn closed() {}

pub fn write(a: u64, n: usize, nb: bool) -> Result<usize, i32> {
    let Some(d) = DEV.g() else {
        // Nessuna scheda: il tempo deve passare lo stesso, altrimenti i video correrebbero.
        static DUE: Bkl<u64> = Bkl::new(0);
        let now = crate::time::mono_ns();
        let due = DUE.g();
        *due = (*due).max(now) + n as u64 * 1_000_000_000 / 192_000;
        if *due > now + 125_000_000 {
            process::begin_wait();
            if process::block(*due - 125_000_000) == Wake::Signal {
                return Err(ERESTART);
            }
        }
        return Ok(n);
    };
    let mut done = 0;
    while done < n {
        d.update();
        let k = d.room().min(n - done);
        if k == 0 {
            if nb {
                return if done > 0 { Ok(done) } else { Err(EAGAIN) };
            }
            let t = crate::time::mono_ns() + 20_000_000;
            if WQ.wait(t, || d.room() > 0) == Wake::Signal {
                return if done > 0 { Ok(done) } else { Err(ERESTART) };
            }
            continue;
        }
        let from = a + done as u64;
        done += d.add(k, |to| mm::copy_in(to, from))?;
    }
    Ok(done)
}

pub fn poll(w: Option<(usize, u64)>) -> u32 {
    let Some(d) = DEV.g() else { return 4 };
    d.update();
    if d.room() >= 2048 {
        return 4;
    }
    if let Some(w) = w {
        WQ.add(w);
    }
    0
}
