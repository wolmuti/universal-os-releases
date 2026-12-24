//! Schede di rete via cavo dei PC veri: Intel serie I210, I350, 82576 e I225/I226 (stessi registri)
//! e Realtek 8168, 8111, 8169 e 8125, le piu' diffuse sulle schede madri.

use crate::audio::low;
use crate::nic::{Card, Ring, buffers, copy, paste, pause};
use crate::paging::map_mmio;
use crate::pci::{self, Device};
use crate::scsi::{rd, until, wr};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

const N: usize = 256;

pub fn supported(d: &Device) -> Option<&'static str> {
    Some(match (d.vendor, d.device) {
        (0x8086, 0x10A7 | 0x10A9 | 0x10D6) => "Intel 82575",
        (0x8086, 0x10C9 | 0x10E6..=0x10E8 | 0x150A | 0x150D | 0x1518 | 0x1526) => "Intel 82576",
        (0x8086, 0x150E | 0x150F | 0x1510 | 0x1511 | 0x1516 | 0x1527) => "Intel 82580",
        (0x8086, 0x1521..=0x1524) => "Intel I350",
        (0x8086, 0x1533 | 0x1536..=0x1538 | 0x157B | 0x157C) => "Intel I210",
        (0x8086, 0x1539) => "Intel I211",
        (0x8086, 0x1F40 | 0x1F41 | 0x1F45) => "Intel I354",
        (0x8086, 0x15F2 | 0x15F3 | 0x15F7 | 0x15F8 | 0x3100 | 0x3101 | 0x0D9F | 0x5502) => "Intel I225 (2,5 Gb)",
        (0x8086, 0x125B..=0x125D | 0x3102 | 0x5503) => "Intel I226 (2,5 Gb)",
        (0x10EC, 0x8168 | 0x8161) | (0x10FF, 0x8168) => "Realtek 8168/8111",
        (0x10EC, 0x8136) => "Realtek 8101/8102",
        (0x10EC, 0x8167 | 0x8169 | 0x8129) | (0x1186, 0x4300 | 0x4302) => "Realtek 8169",
        (0x10EC, 0x8125 | 0x3000) => "Realtek 8125 (2,5 Gb)",
        _ => return None,
    })
}

pub fn init(d: &Device) -> Option<alloc::boxed::Box<dyn Card>> {
    Some(if d.vendor == 0x8086 { alloc::boxed::Box::new(Igb::new(d)?) } else { alloc::boxed::Box::new(Rtl::new(d)?) })
}

// ---------------- Intel igb e igc ----------------

/// Anelli "avanzati" da 16 byte. L'indirizzo del buffer si riscrive ogni volta, perche' la scheda
/// mette l'esito al suo posto.
struct Igb {
    regs: u64,
    mac: [u8; 6],
    rx: Ring,
    tx: Ring,
    rx_buf: Vec<u64>,
    tx_buf: Vec<u64>,
    r: usize,
    t: usize,
    fast: bool,
}
unsafe impl Send for Igb {}

impl Igb {
    fn new(d: &Device) -> Option<Igb> {
        let g = map_mmio(pci::bar_mem(d, 0)?, 0x20000)?;
        wr(g + 0x150C, u32::MAX); // interrupt spenti
        wr(g + 0x100, 0);
        wr(g + 0x400, 8);
        pause(10_000);
        wr(g, rd(g) | 1 << 26);
        pause(20_000);
        until(200, || rd(g) & 1 << 26 == 0);
        // La memoria della scheda ha finito di ricaricare l'indirizzo.
        until(200, || rd(g + 0x10) & 1 << 9 != 0);
        wr(g + 0x150C, u32::MAX);
        wr(g + 0x1528, u32::MAX);
        rd(g + 0x1500);
        wr(g, rd(g) & !(1 << 31 | 1 << 11 | 1 << 12) | 1 << 6);
        let (lo, hi) = (rd(g + 0x5400), rd(g + 0x5404));
        if lo == 0 && hi & 0xFFFF == 0 || lo == u32::MAX {
            return None;
        }
        let mac = [lo as u8, (lo >> 8) as u8, (lo >> 16) as u8, (lo >> 24) as u8, hi as u8, (hi >> 8) as u8];
        wr(g + 0x5404, hi | 1 << 31);
        (0..128).for_each(|i| wr(g + 0x5200 + i * 4, 0));
        wr(g + 0x5818, 0); // una coda sola
        let c = Igb { regs: g, mac, rx: Ring { phys: low(0)? }, tx: Ring { phys: low(0)? }, rx_buf: buffers(N)?, tx_buf: buffers(N)?, r: 0, t: 0, fast: matches!(d.device, 0x15F2..=0x15F8 | 0x3100..=0x3102 | 0x0D9F | 0x5502 | 0x5503 | 0x125B..=0x125D) };
        (0..N).for_each(|i| c.arm(i));
        for (at, ring) in [(0xC000, c.rx), (0xE000, c.tx)] {
            wr(g + at + 0x28, 0);
            wr(g + at, ring.phys as u32);
            wr(g + at + 4, (ring.phys >> 32) as u32);
            wr(g + at + 8, (N * 16) as u32);
            wr(g + at + 0x10, 0);
            wr(g + at + 0x18, 0);
        }
        wr(g + 0xC00C, 1 << 25 | 2); // un descrittore, un buffer da 2 KB
        wr(g + 0xC028, 1 << 25 | 1 << 16 | 8 << 8 | 8);
        wr(g + 0xE028, 1 << 25 | 1 << 16 | 1 << 8 | 8);
        until(50, || rd(g + 0xC028) & rd(g + 0xE028) & 1 << 25 != 0);
        wr(g + 0x400, 1 << 1 | 1 << 3 | 0x0F << 4 | 0x40 << 12 | 1 << 24);
        wr(g + 0x100, 1 << 1 | 1 << 15 | 1 << 26);
        wr(g + 0xC018, (N - 1) as u32);
        if !until(50, || c.link()) {
            // Il cavo puo' essere stato lasciato spento: si chiede di rinegoziare (registro 0).
            wr(g + 0x20, 1 << 26 | 1 << 21 | 0x1200);
            until(50, || rd(g + 0x20) & 1 << 28 != 0);
        }
        Some(c)
    }
    fn arm(&self, i: usize) {
        self.rx.set64(i * 4, self.rx_buf[i]);
        self.rx.set64(i * 4 + 2, 0);
    }
}

impl Card for Igb {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        rd(self.regs + 8) & 2 != 0
    }
    fn speed(&self) -> u32 {
        let s = rd(self.regs + 8);
        match s >> 6 & 3 {
            0 => 10,
            1 => 100,
            _ if self.fast && s & 1 << 22 != 0 => 2500,
            _ => 1000,
        }
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        let i = self.r;
        let st = self.rx.get(i * 4 + 2);
        if st & 1 == 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (self.rx.get(i * 4 + 3) & 0xFFFF) as usize;
        let p = if st & 2 != 0 && st >> 31 == 0 && (14..=2048).contains(&n) { copy(self.rx_buf[i], n) } else { Vec::new() };
        self.arm(i);
        fence(Ordering::SeqCst);
        wr(self.regs + 0xC018, i as u32);
        self.r = (i + 1) % N;
        Some(p)
    }
    fn can_send(&self) -> bool {
        // Il descrittore dopo resta sempre libero, per non confondere pieno e vuoto.
        let head = rd(self.regs + 0xE010) as usize;
        (self.t + 1) % N != head
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.t;
        paste(self.tx_buf[i], d);
        self.tx.set64(i * 4, self.tx_buf[i]);
        self.tx.set(i * 4 + 2, d.len() as u32 | 3 << 20 | 1 << 24 | 1 << 25 | 1 << 27 | 1 << 29);
        self.tx.set(i * 4 + 3, (d.len() as u32) << 14);
        fence(Ordering::SeqCst);
        self.t = (i + 1) % N;
        wr(self.regs + 0xE018, self.t as u32);
    }
}

// ---------------- Realtek da un gigabit in su ----------------

const OWN: u32 = 1 << 31;
const END: u32 = 1 << 30;

struct Rtl {
    regs: u64,
    mac: [u8; 6],
    rx: Ring,
    tx: Ring,
    rx_buf: Vec<u64>,
    tx_buf: Vec<u64>,
    r: usize,
    t: usize,
    /// La serie da 2,5 gigabit sposta alcuni registri.
    new: bool,
}
unsafe impl Send for Rtl {}

pub fn r8(a: u64) -> u8 {
    unsafe { read_volatile(a as *const u8) }
}
pub fn w8(a: u64, v: u8) {
    unsafe { write_volatile(a as *mut u8, v) }
}
pub fn r16(a: u64) -> u16 {
    unsafe { read_volatile(a as *const u16) }
}
pub fn w16(a: u64, v: u16) {
    unsafe { write_volatile(a as *mut u16, v) }
}

impl Rtl {
    fn new(d: &Device) -> Option<Rtl> {
        let bar = (1..=2).find_map(|i| pci::bar_mem(d, i).filter(|a| *a != 0))?;
        let g = map_mmio(bar, 0x4000)?;
        let new = matches!(d.device, 0x8125 | 0x3000);
        if r8(g + 0x37) == 0xFF {
            return None;
        }
        // Interrupt spenti, poi reset.
        if new { wr(g + 0x38, 0) } else { w16(g + 0x3C, 0) }
        w8(g + 0x37, 0x10);
        if !until(200, || r8(g + 0x37) & 0x10 == 0) {
            return None;
        }
        if new { wr(g + 0x3C, u32::MAX) } else { w16(g + 0x3E, 0xFFFF) }
        let mut mac = [0u8; 6];
        mac.iter_mut().enumerate().for_each(|(i, b)| *b = r8(g + i as u64));
        if mac == [0; 6] || mac == [0xFF; 6] {
            return None;
        }
        // Quale chip: serve per sapere se la ricezione parte con un fermo da togliere.
        let chip = rd(g + 0x40) >> 20 & 0x7CF;
        w8(g + 0x50, 0xC0); // configurazione modificabile
        if new {
            wr(g + 0x4500, 0);
            w16(g + 0x4800, 0);
            Rtl::ocp(g, 0xC140, |_| 0xFFFF);
            Rtl::ocp(g, 0xC142, |_| 0xFFFF);
            Rtl::ocp(g, 0xEB58, |v| v & !1); // descrittori di sempre
        }
        if new || chip >= 0x4C0 {
            wr(g + 0xF0, rd(g + 0xF0) & !(1 << 19));
        }
        let c = Rtl { regs: g, mac, rx: Ring { phys: low(0)? }, tx: Ring { phys: low(0)? }, rx_buf: buffers(N)?, tx_buf: buffers(N)?, r: 0, t: 0, new };
        (0..N).for_each(|i| c.arm(i));
        c.tx.set((N - 1) * 4, END);
        w16(g + 0xE0, r16(g + 0xE0) & !(1 << 5 | 1 << 6 | 3) | 1 << 3);
        w16(g + 0xDA, 2047);
        if !new {
            w8(g + 0xEC, 0x3B);
        }
        for (at, phys) in [(0x20, c.tx.phys), (0xE4, c.rx.phys)] {
            wr(g + at + 4, (phys >> 32) as u32);
            wr(g + at, phys as u32);
        }
        // Le vecchie 8169 vogliono ricezione e trasmissione accese prima delle impostazioni.
        w8(g + 0x37, 0x0C);
        wr(g + 0x40, 7 << 8 | 3 << 24);
        // Per noi, per tutti e per i gruppi; blocchi senza limite.
        let base = if new { 1 << 30 | 1 << 22 } else if chip >= 0x4C0 { 1 << 15 | 1 << 14 | 1 << 11 } else if chip >= 0x340 { 1 << 15 | 1 << 14 } else { 7 << 13 };
        wr(g + 0x44, base | 7 << 8 | 0x0E);
        wr(g + 8, u32::MAX);
        wr(g + 12, u32::MAX);
        w8(g + 0x50, 0);
        w8(g + 0x37, 0x0C);
        c.wake_phy();
        Some(c)
    }

    /// Registri interni della serie nuova.
    fn ocp(g: u64, reg: u32, f: impl Fn(u32) -> u32) {
        wr(g + 0xB0, reg << 15);
        let v = rd(g + 0xB0) & 0xFFFF;
        wr(g + 0xB0, 1 << 31 | reg << 15 | f(v) & 0xFFFF);
    }

    /// Il cavo puo' essere stato lasciato spento dal sistema di prima: si riaccende e si rinegozia.
    fn wake_phy(&self) {
        let g = self.regs;
        if self.link() {
            return;
        }
        w8(g + 0x6F, r8(g + 0x6F) | 0xC0);
        if self.new {
            // I registri del cavo stanno nello spazio interno, da 0xA400.
            let set = |v: u32| {
                wr(g + 0xB8, 1 << 31 | 0xA400 << 15 | v);
                until(10, || rd(g + 0xB8) >> 31 == 0);
            };
            set(0x1200);
        } else {
            wr(g + 0x60, 1 << 31 | 0x1200);
            until(10, || rd(g + 0x60) >> 31 == 0);
        }
    }

    fn arm(&self, i: usize) {
        self.rx.set(i * 4 + 1, 0);
        self.rx.set64(i * 4 + 2, self.rx_buf[i]);
        fence(Ordering::SeqCst);
        self.rx.set(i * 4, OWN | if i == N - 1 { END } else { 0 } | 2040);
    }
}

impl Card for Rtl {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        r8(self.regs + 0x6C) & 2 != 0
    }
    fn speed(&self) -> u32 {
        let s = r16(self.regs + 0x6C);
        if self.new && s & 1 << 10 != 0 {
            2500
        } else if s & 1 << 4 != 0 {
            1000
        } else if s & 1 << 3 != 0 {
            100
        } else {
            10
        }
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        let i = self.r;
        let st = self.rx.get(i * 4);
        if st & OWN != 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (st & 0x3FFF) as usize;
        // Tutto in un pezzo (primo e ultimo), senza errori; gli ultimi 4 byte sono il controllo.
        let good = st & 3 << 28 == 3 << 28 && st & 1 << 21 == 0 && (18..=2040).contains(&n);
        let p = if good { copy(self.rx_buf[i], n - 4) } else { Vec::new() };
        self.arm(i);
        self.r = (i + 1) % N;
        Some(p)
    }
    fn can_send(&self) -> bool {
        self.tx.get(self.t * 4) & OWN == 0
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.t;
        paste(self.tx_buf[i], d);
        self.tx.set(i * 4 + 1, 0);
        self.tx.set64(i * 4 + 2, self.tx_buf[i]);
        fence(Ordering::SeqCst);
        self.tx.set(i * 4, OWN | if i == N - 1 { END } else { 0 } | 3 << 28 | d.len() as u32);
        fence(Ordering::SeqCst);
        self.t = (i + 1) % N;
        if self.new { w16(self.regs + 0x90, 1) } else { w8(self.regs + 0x38, 0x40) }
    }
}
