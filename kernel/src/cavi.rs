//! Altre schede di rete via cavo dei PC veri: Broadcom NetXtreme (BCM57xx), Atheros AR816x/AR817x
//! e Killer E2200-E2500, 3Com 3C905 e Intel PRO/100.
//!
//! Sequenze di accensione ricavate dai driver tg3, alx, 3c59x ed e100 di Linux (GPL versione 2).
//! Delle quattro famiglie QEMU sa imitare solo la PRO/100: le altre aspettano una prova su PC veri.

use crate::audio::low;
use crate::cavo::{r8, r16, w8, w16};
use crate::nic::{Card, Ring, buffers, copy, inw, outb, inb, outl, inl, outw, paste, pause, ports};
use crate::paging::map_mmio;
use crate::pci::{self, Device};
use crate::scsi::{rd, until, wr};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};

pub fn supported(d: &Device) -> Option<&'static str> {
    Some(match (d.vendor, d.device) {
        (0x1969, 0x1091 | 0x1090) => "Atheros AR8161/AR8162",
        (0x1969, 0x10A1 | 0x10A0) => "Atheros AR8171/AR8172",
        (0x1969, 0xE091 | 0xE0A1 | 0xE0B1) => "Killer E2200/E2400/E2500",
        (0x10B7, 0x9000 | 0x9001 | 0x9004..=0x9006 | 0x9050 | 0x9051 | 0x9054..=0x9056 | 0x9058 | 0x9200..=0x9202 | 0x9210) => "3Com 3C900/3C905",
        (0x8086, 0x1229 | 0x1209 | 0x1030..=0x1034 | 0x1038..=0x103E | 0x1050..=0x1057 | 0x1059 | 0x1064..=0x106B | 0x1091..=0x1095 | 0x10FE | 0x2449 | 0x2459 | 0x245D | 0x27DC) => "Intel PRO/100",
        // Rame soltanto: le versioni in fibra vogliono un'altra negoziazione.
        (0x14E4, 0x1653 | 0x1654 | 0x165D | 0x165E | 0x166E | 0x1696) => "Broadcom BCM5705/5788",
        (0x14E4, 0x1658 | 0x1659 | 0x1676 | 0x1677 | 0x167C..=0x167E | 0x16DD | 0x16F7 | 0x16FD | 0x16FE | 0x1600 | 0x1601) => "Broadcom BCM5750/5751/5752",
        (0x14E4, 0x1673 | 0x1674 | 0x167A | 0x167B | 0x1672 | 0x169A..=0x169C | 0x1693 | 0x166A | 0x166B | 0x1668 | 0x1669 | 0x1678 | 0x1679) => "Broadcom BCM5755/5787/5714",
        (0x14E4, 0x1712 | 0x1713) => "Broadcom BCM5906",
        (0x14E4, 0x1684 | 0x1698 | 0x165A | 0x165B | 0x1680 | 0x1681 | 0x1690..=0x1692 | 0x1694) => "Broadcom BCM5761/5784/5778x",
        (0x14E4, 0x16B0..=0x16B7 | 0x1682 | 0x1686) => "Broadcom BCM5776x/5778x",
        (0x14E4, 0x1655..=0x1657 | 0x165F | 0x1665 | 0x1641..=0x1643 | 0x1683 | 0x1687 | 0x16F3) => "Broadcom BCM5717/5719/5720/5762",
        _ => return None,
    })
}

pub fn init(d: &Device) -> Option<Box<dyn Card>> {
    Some(match d.vendor {
        0x1969 => Box::new(Alx::new(d)?),
        0x10B7 => Box::new(Vortex::new(d)?),
        0x8086 => Box::new(Pro100::new(d)?),
        _ => Box::new(Tg3::new(d)?),
    })
}

/// Velocita' e doppio senso concordati, dai registri comuni a tutti i chip del cavo.
fn agreed(mii: impl Fn(u32) -> u16) -> Option<(u32, bool)> {
    mii(1); // la prima lettura ricorda l'ultima caduta
    let s = mii(1);
    if s == 0xFFFF || s & 4 == 0 {
        return None;
    }
    let giga = if s & 1 << 8 != 0 { mii(9) & mii(10) >> 2 } else { 0 };
    if giga & 0x200 != 0 {
        return Some((1000, true));
    }
    if giga & 0x100 != 0 {
        return Some((1000, false));
    }
    let c = mii(4) & mii(5);
    Some(match () {
        _ if c & 0x100 != 0 => (100, true),
        _ if c & 0x80 != 0 => (100, false),
        _ if c & 0x40 != 0 => (10, true),
        _ => (10, false),
    })
}

/// Ogni quanto ricontrollare il cavo: lo dice una volta ogni mezzo secondo.
struct Every(u64);
impl Every {
    fn due(&mut self) -> bool {
        let now = crate::time::mono_ns();
        let r = now >= self.0;
        if r {
            self.0 = now + 500_000_000;
        }
        r
    }
}

// ---------------- Atheros AR816x, AR817x, Killer ----------------

const AT: usize = 256;

struct Alx {
    g: u64,
    mac: [u8; 6],
    tx: Ring,
    rfd: Ring,
    rrd: Ring,
    rx_buf: Vec<u64>,
    tx_buf: Vec<u64>,
    r: usize,
    t: usize,
    ctrl: u32,
    link: Option<(u32, bool)>,
    check: Every,
}
unsafe impl Send for Alx {}

impl Alx {
    fn mii(&self, reg: u32) -> u16 {
        let g = self.g;
        wr(g + 0x1414, 1 << 23 | 1 << 22 | 1 << 21 | 7 << 24 | reg << 16);
        until(20, || rd(g + 0x1414) & 1 << 27 == 0);
        rd(g + 0x1414) as u16
    }
    fn set_mii(&self, reg: u32, v: u16) {
        let g = self.g;
        wr(g + 0x1414, 1 << 23 | 1 << 22 | 7 << 24 | reg << 16 | v as u32);
        until(20, || rd(g + 0x1414) & 1 << 27 == 0);
    }
    fn set_dbg(&self, reg: u16, v: u16) {
        self.set_mii(0x1D, reg);
        self.set_mii(0x1E, v);
    }
    fn set_ext(&self, dev: u32, reg: u32, v: u16) {
        let g = self.g;
        wr(g + 0x1448, dev << 16 | reg);
        wr(g + 0x1414, 1 << 30 | 1 << 23 | 1 << 22 | 7 << 24 | v as u32);
        until(20, || rd(g + 0x1414) & 1 << 27 == 0);
    }

    fn address(g: u64) -> Option<[u8; 6]> {
        let (a, b) = (rd(g + 0x1488).to_be_bytes(), rd(g + 0x148C).to_be_bytes());
        let m = [b[2], b[3], a[0], a[1], a[2], a[3]];
        (m != [0; 6] && m != [0xFF; 6] && m[0] & 1 == 0).then_some(m)
    }

    fn new(d: &Device) -> Option<Alx> {
        let g = map_mmio(pci::bar_mem(d, 0)?, 0x2000)?;
        if rd(g + 0x1400) == u32::MAX {
            return None;
        }
        let id = pci::read32(d, 8) & 0xFF;
        let (rev, cr) = (id >> 3, id & 1 != 0);
        let a_cr = rev < 2 && cr;
        // Risparmio energetico del bus: si parte con tutto acceso.
        wr(g + 0x14A0, 0);
        wr(g + 0x1104, rd(g + 0x1104) & !(1 << 11));
        let m = rd(g + 0x1400);
        wr(g + 0x1400, if a_cr { m | 1 << 12 } else { m & !(1 << 12) } | 1 << 5);
        let pm = rd(g + 0x12F8) & !(0xF << 24 | 0xF << 20 | 7 << 16 | 0xB9 | 1 << 29 | 1 << 31 | 1 << 12 | 1 << 30 | 1 << 19 | 1 << 11 | 1 << 4);
        wr(g + 0x12F8, pm | 0xC << 24 | 0xF << 20 | 4 << 16 | 1 << 15 | 1 << 13 | 1 << 6 | if a_cr { 0x30 } else { 0 });
        pause(10);

        // Reset della scheda.
        wr(g + 0x1604, 0);
        wr(g + 0x1600, 1 << 31);
        wr(g + 0x15A0, rd(g + 0x15A0) & !(1 << 31));
        wr(g + 0x1590, rd(g + 0x1590) & !(1 << 5));
        pause(40);
        wr(g + 0x1480, rd(g + 0x1480) & !3);
        until(10, || rd(g + 0x1410) & 0xF == 0);
        wr(g + 0x15E0, 1);
        wr(g + 0x1400, rd(g + 0x1400) | 1 | 1 << 6);
        pause(10);
        until(10, || rd(g + 0x15E0) == 0);
        if !until(10, || rd(g + 0x1400) & 1 == 0) {
            return None;
        }
        pause(10);
        if a_cr {
            wr(g + 0x1400, rd(g + 0x1400) | 1 << 12);
        }
        wr(g + 0x19CC, rd(g + 0x19CC) & !2 | 1);
        let mut v = rd(g + 0x19C0) & !(1 << 3);
        if rev >= 2 {
            v = v & !(7 << 21) | 7 << 21;
            wr(g + 0x19C0, v);
            wr(g + 0x19C0, v | 1 << 3);
            let c = rd(g + 0x19C8) & !1;
            wr(g + 0x19C8, c);
            wr(g + 0x19C8, c | 1);
        } else {
            v &= !(1 << 12);
            wr(g + 0x19C0, v | 1 << 3);
            wr(g + 0x19C0, v);
        }
        pause(20);
        wr(g + 0x19C0, rd(g + 0x19C0) & !(1 << 3 | if rev < 2 { 1 << 12 } else { 0 }));
        pause(20);
        wr(g + 0x1424, rd(g + 0x1424) | 3 << 17);

        let mac = Alx::address(g).or_else(|| {
            until(100, || rd(g + 0x218) & 3 << 11 == 0);
            wr(g + 0x218, rd(g + 0x218) | 1 << 11);
            until(100, || rd(g + 0x218) & 1 << 11 == 0);
            Alx::address(g)
        })?;

        let mut c = Alx {
            g,
            mac,
            tx: Ring { phys: low(0)? },
            rfd: Ring { phys: low(0)? },
            rrd: Ring { phys: low(0)? },
            rx_buf: buffers(AT)?,
            tx_buf: buffers(AT)?,
            r: 0,
            t: 0,
            ctrl: 1 << 30 | 1 << 29 | 1 << 26 | 1 << 25 | 1 << 7 | 1 << 6 | 1 << 3 | 1 << 2 | 7 << 10,
            link: None,
            check: Every(0),
        };
        c.wake_phy();
        c.start();
        Some(c)
    }

    fn wake_phy(&self) {
        let g = self.g;
        let v = rd(g + 0x140C) & !(1 | 1 << 7 | 1 << 5 | 1 << 14 | 1 << 2 | 1 << 17 | 1 << 13) | 1 << 12 | 1 << 11 | 1 << 10;
        wr(g + 0x140C, v);
        pause(10);
        wr(g + 0x140C, v | 1);
        pause(1000);
        for (r, v) in [(0x29, 0x129D), (4, 0xBB8B)] {
            self.set_dbg(r, v);
        }
        self.set_ext(3, 0x8062, 3);
        wr(g + 0x1440, rd(g + 0x1440) & !1);
        self.set_ext(7, 0x3C, 0);
        for (r, v) in [(0x12, 0x4C04), (5, 0x2C46), (0x36, 0xE12C), (0, 0x02EF)] {
            self.set_dbg(r, v);
        }
        self.set_mii(0x1D, 0x3D);
        let green = self.mii(0x1E);
        self.set_dbg(0x3D, green & !0x80);
        self.set_ext(7, 0x8027, 0x8A05);
        self.set_ext(7, 0x8023, 0);
        self.set_mii(0x1D, 0);
        self.set_mii(4, 0x0DE1);
        self.set_mii(9, 0x0200);
        self.set_mii(0, 0x9200);
    }

    fn start(&mut self) {
        let g = self.g;
        let a = self.mac;
        wr(g + 0x1488, u32::from_be_bytes([a[2], a[3], a[4], a[5]]));
        wr(g + 0x148C, u32::from_be_bytes([0, 0, a[0], a[1]]));
        wr(g + 0x1814, 0x3F);
        wr(g + 0x1474, 0x400);
        wr(g + 0x15C4, 400 * 500);
        wr(g + 0x1400, rd(g + 0x1400) | 1 << 11 | 1 << 10 | 1 << 7);
        wr(g + 0x1408, 100);
        wr(g + 0x1608, 20000);
        wr(g + 0x15C8, 85);
        wr(g + 0x15CC, 200);
        wr(g + 0x149C, 1522);
        wr(g + 0x1594, (1522 + 7) >> 3 | 1 << 11);
        wr(g + 0x1590, 5 | 1 << 6 | 1 << 7 | 1 << 4 | 0x200 << 16);
        wr(g + 0x159C, 1 << 31 | 0x555);
        let fifo = (rd(g + 0x1524) & 0xFFF) << 3;
        let on = if fifo > 8192 { fifo - 3212 } else { fifo.saturating_sub(1536) } >> 3;
        wr(g + 0x15A8, (1536 >> 3) << 16 | on);
        wr(g + 0x15A0, 8 << 20 | 0x100 << 8 | 1 << 7 | 0xF << 2 | 3);
        wr(g + 0x15C0, 4 | 1 << 10 | 2 << 4 | 4 << 16 | 15 << 11 | 3 << 26);
        wr(g + 0x1490, u32::MAX);
        wr(g + 0x1494, u32::MAX);
        wr(g + 0x1480, self.ctrl);
        // Anelli: tutti sotto i 4 GB.
        wr(g + 0x1580, self.tx.phys as u32);
        wr(g + 0x1568, self.rrd.phys as u32);
        wr(g + 0x1550, self.rfd.phys as u32);
        wr(g + 0x1544, 0);
        wr(g + 0x1584, AT as u32);
        wr(g + 0x1540, 0);
        wr(g + 0x1578, AT as u32);
        wr(g + 0x1560, AT as u32);
        wr(g + 0x1564, 1536);
        wr(g + 0x1534, 1);
        for i in 0..AT {
            self.rfd.set64(i * 2, self.rx_buf[i]);
            self.rrd.set(i * 4 + 3, 0);
        }
        fence(Ordering::SeqCst);
        w16(g + 0x15E0, (AT - 1) as u16);
        wr(g + 0x1600, !(1 << 31));
        wr(g + 0x1604, 0);
    }

    /// Il cavo e' stato attaccato, staccato o ha cambiato velocita'.
    fn follow(&mut self) {
        let l = agreed(|r| self.mii(r));
        if l == self.link {
            return;
        }
        self.link = l;
        let g = self.g;
        if let Some((s, full)) = l {
            wr(g + 0x15A0, rd(g + 0x15A0) | 1 << 31);
            wr(g + 0x1590, rd(g + 0x1590) | 1 << 5);
            self.ctrl = self.ctrl & !(3 << 20 | 1 << 5) | if s == 1000 { 2 } else { 1 } << 20 | (full as u32) << 5 | 3;
        } else {
            self.ctrl &= !3;
        }
        wr(g + 0x1480, self.ctrl);
    }
}

impl Card for Alx {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.link.is_some()
    }
    fn speed(&self) -> u32 {
        self.link.map_or(0, |l| l.0)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        if self.check.due() {
            self.follow();
        }
        let i = self.r;
        let st = self.rrd.get(i * 4 + 3);
        if st >> 31 == 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (st & 0x3FFF) as usize;
        let from = (self.rrd.get(i * 4) >> 20) as usize % AT;
        let p = if st & (1 << 20 | 1 << 30) == 0 && (18..=1536).contains(&n) { copy(self.rx_buf[from], n - 4) } else { Vec::new() };
        self.rrd.set(i * 4 + 3, 0);
        fence(Ordering::SeqCst);
        // Il buffer appena letto torna in fondo alla fila.
        w16(self.g + 0x15E0, i as u16);
        self.r = (i + 1) % AT;
        Some(p)
    }
    fn can_send(&self) -> bool {
        self.link.is_some() && (self.t + 1) % AT != r16(self.g + 0x15F6) as usize
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.t;
        paste(self.tx_buf[i], d);
        self.tx.set(i * 4, d.len() as u32);
        self.tx.set(i * 4 + 1, 1 << 31);
        self.tx.set64(i * 4 + 2, self.tx_buf[i]);
        fence(Ordering::SeqCst);
        self.t = (i + 1) % AT;
        w16(self.g + 0x15F2, self.t as u16);
    }
}

// ---------------- Broadcom NetXtreme ----------------

/// L'anello di ricezione ha sempre 512 posti; ne teniamo pieni un po' alla volta.
const BR: usize = 512;
const BN: usize = 128;

struct Tg3 {
    g: u64,
    mac: [u8; 6],
    rx: Ring,
    back: Ring,
    tx: Ring,
    status: Ring,
    rx_buf: Vec<u64>,
    tx_buf: Vec<u64>,
    /// Prossimo posto da rifornire, prossima risposta da leggere, prossimo da spedire.
    p: usize,
    r: usize,
    t: usize,
    phy: u32,
    mode: u32,
    /// Spostamento delle "caselle" sulla serie 5906.
    boxes: u64,
    link: Option<(u32, bool)>,
    check: Every,
}
unsafe impl Send for Tg3 {}

/// Famiglia del chip, come la chiama Broadcom.
fn tigon(d: &Device) -> u32 {
    let id = pci::read32(d, 0x68) >> 16;
    if id >> 12 != 0xF {
        return id >> 12;
    }
    let at = match d.device {
        0x1655..=0x1657 | 0x165F | 0x1665 | 0x1641..=0x1643 | 0x1683 | 0x1687 | 0x16F3 => 0xF4,
        0x16B0..=0x16B7 | 0x1682 | 0x1686 => 0xFC,
        _ => 0xBC,
    };
    match pci::read32(d, at) {
        0x5717_0200 | 0x0571_7200 => 0x5720,
        v => v >> 12,
    }
}

impl Tg3 {
    fn mii(&self, reg: u32) -> u16 {
        let g = self.g;
        wr(g + 0x44C, 0x2800_0000 | self.phy << 21 | reg << 16);
        until(10, || rd(g + 0x44C) & 1 << 29 == 0);
        rd(g + 0x44C) as u16
    }
    fn set_mii(&self, reg: u32, v: u16) {
        let g = self.g;
        wr(g + 0x44C, 0x2400_0000 | self.phy << 21 | reg << 16 | v as u32);
        until(10, || rd(g + 0x44C) & 1 << 29 == 0);
    }
    /// Memoria interna della scheda, attraverso la finestra.
    fn mem(g: u64, at: u32) -> u32 {
        wr(g + 0x7C, at);
        let v = rd(g + 0x84);
        wr(g + 0x7C, 0);
        v
    }
    fn set_mem(g: u64, at: u32, v: u32) {
        wr(g + 0x7C, at);
        wr(g + 0x84, v);
        wr(g + 0x7C, 0);
    }

    fn new(d: &Device) -> Option<Tg3> {
        let g = map_mmio(pci::bar_mem(d, 0)?, 0x10000)?;
        // Finestra sulla memoria interna, registri nell'ordine del PC, interrupt spenti.
        let host = pci::read32(d, 0x68) & 0xFFFF_0000 | 0x80 | 0x10 | 8 | 2;
        pci::write32(d, 0x68, host);
        let chip = tigon(d);
        let new = matches!(chip, 0x5717 | 0x5719 | 0x5720 | 0x5762 | 0x57765 | 0x57766 | 0x57785);
        let plus55 = new || matches!(chip, 0xA | 0xB | 0x5784 | 0x5761 | 0x5785 | 0x57780);
        let c57765 = matches!(chip, 0x57765 | 0x57766 | 0x57785);
        let old = matches!(chip, 0 | 1 | 2 | 7); // 5700-5704: altra struttura interna
        if old || rd(g + 0x6800) == u32::MAX {
            return None;
        }
        let cpmu = chip > 0xF;
        let express = !matches!(chip, 3 | 8 | 9);
        let ape = matches!(chip, 0x5761 | 0x5717 | 0x5719 | 0x5720 | 0x5762);

        // L'indirizzo lo ha gia' messo la scheda stessa all'accensione.
        let (hi, lo) = (Tg3::mem(g, 0xC14), Tg3::mem(g, 0xC18));
        let (hi, lo) = if hi >> 16 == 0x484B { (hi & 0xFFFF, lo) } else { (rd(g + 0x410) & 0xFFFF, rd(g + 0x414)) };
        let (h, l) = (hi.to_be_bytes(), lo.to_be_bytes());
        let mac = [h[2], h[3], l[0], l[1], l[2], l[3]];
        if mac == [0; 6] || mac == [0xFF; 6] || mac[0] & 1 != 0 {
            return None;
        }

        // Reset del cuore: durante il reset la scheda sparisce dal bus.
        let boxes = if chip == 0xC { 0x5600 } else { 0 };
        wr(g + boxes + 0x204, 1);
        wr(g + 0x7020, 2);
        until(160, || rd(g + 0x7020) & 0x200 != 0);
        Tg3::set_mem(g, 0xB50, 0x4B65_7654);
        if chip == 6 || plus55 {
            wr(g + 0x6894, 0);
        }
        let saved = [4, 0xC, 0x10, 0x14, 0x18, 0x1C].map(|o| (o, pci::read32(d, o)));
        let keep = rd(g + 0x6800) & (0x40 | 0x80 | 0x8000 | 0x4_0000);
        let mut v = 1;
        if express {
            if chip != 0x5785 && !new && rd(g + 0x7E2C) == 0x60 {
                wr(g + 0x7E2C, 0x20);
            }
            wr(g + 0x6804, 1 << 29);
            v |= 1 << 29;
        }
        if chip == 0xC {
            wr(g + 0x5100, rd(g + 0x5100) | 1 << 27);
            wr(g + 0x6890, rd(g + 0x6890) & !(1 << 22));
        }
        if !cpmu {
            v |= 1 << 26; // il cavo resta acceso
        }
        wr(g + 0x6804, v);
        pause(300);
        pci::read32(d, 4);
        pause(300);
        pci::write32(d, 0x68, host);
        saved.iter().rev().for_each(|&(o, v)| pci::write32(d, o, if o == 4 { v & 0xFFFF } else { v }));
        wr(g + 0x4000, rd(g + 0x4000) | 2);
        // Il programma interno risponde quando ha finito di ripartire; su qualche scheda non c'e'.
        if chip == 0xC {
            until(50, || rd(g + 0x5100) & 1 << 26 != 0);
        } else {
            until(1500, || Tg3::mem(g, 0xB50) == !0x4B65_7654);
        }
        let grc = 0x20 | 0x10 | 4 | if matches!(chip, 0x5720 | 0x5762) { keep } else { 0 };
        wr(g + 0x6800, grc);
        wr(g + 0x400, 0);
        rd(g + 0x400);
        pause(40);
        if express && chip != 0x5785 && !new {
            wr(g + 0x7C00, rd(g + 0x7C00) | 1 << 25);
        }
        if c57765 {
            wr(g + 0x3668, rd(g + 0x3668) | 1 << 18);
        }
        if ape {
            wr(g + 0x70, rd(g + 0x70) | 7 << 16);
        }

        // Anelli.
        let c = Tg3 {
            g,
            mac,
            rx: Ring { phys: low(2)? },
            back: Ring { phys: low(2)? },
            tx: Ring { phys: low(1)? },
            status: Ring { phys: low(0)? },
            rx_buf: buffers(BN)?,
            tx_buf: buffers(BN)?,
            p: BN,
            r: 0,
            t: 0,
            phy: if matches!(chip, 0x5717 | 0x5719 | 0x5720) { d.func as u32 + 1 } else { 1 },
            mode: (1 << 14 | 1 << 11 | 7 << 21) | if ape { 3 << 27 } else { 0 },
            boxes,
            link: None,
            check: Every(0),
        };
        for i in 0..BR {
            let b = i % BN;
            c.rx.set(i * 8, 0);
            c.rx.set(i * 8 + 1, c.rx_buf[b] as u32);
            c.rx.set(i * 8, (c.rx_buf[b] >> 32) as u32);
            c.rx.set(i * 8 + 2, (i as u32) << 16 | 1536);
            c.rx.set(i * 8 + 3, 4);
            c.rx.set(i * 8 + 7, 1 << 16 | i as u32);
        }
        if new {
            let v = rd(g + 0x6C) & !1 | if !c57765 && !matches!(chip, 0x5717 | 0x5762) { 0x80 } else { 0 };
            wr(g + 0x6C, v | 1);
        } else if !matches!(chip, 0x5784 | 0x5761) {
            wr(g + 0x6C, 0x7600_0000 | match chip {
                3 | 4 if !express => 0x3F_0000,
                8 => 0x14_4000,
                9 => 0x14_8000,
                3 => 0x3F_0000,
                _ => 0x18_0000,
            });
        }
        wr(g + 0x6800, grc | 1 << 17 | 1 << 20 | 1 << 26 | 1 << 16);
        wr(g + 0x6804, rd(g + 0x6804) & !0xFF | 65 << 1);
        // Serbatoio dei pacchetti.
        let (rx_low, high) = match chip {
            0xC => (4, 0x10),
            _ if new => (0x2A, 0xA0),
            _ => (0x10, 0x60),
        };
        for (o, v) in [(0x4410, 0), (0x4414, rx_low), (0x4418, high), (0x4434, 5), (0x4438, 10)] {
            wr(g + o, v);
        }
        wr(g + 0x4400, 2 | 4 | if chip == 0x5719 { 1 << 31 } else { 0 } | if matches!(chip, 0x5717 | 0x5762) { 0x10 } else { 0 });
        if !until(50, || rd(g + 0x4400) & 2 != 0) {
            return None;
        }
        wr(g + 0x2C18, 8);
        if new {
            wr(g + 0x2D00, 128);
        }
        wr(g + 0x2450, (c.rx.phys >> 32) as u32);
        wr(g + 0x2454, c.rx.phys as u32);
        if !matches!(chip, 0x5717 | 0x5719 | 0x5720) {
            wr(g + 0x245C, 0x6000);
        }
        wr(g + 0x2458, (BR as u32) << 16 | if new { 1536 << 2 } else { 0 });
        fence(Ordering::SeqCst);
        // Gli altri anelli restano spenti.
        for k in 1..if chip == 0x5762 { 2 } else if new { 4 } else { 1 } {
            Tg3::set_mem(g, 0x100 + k * 16 + 8, 2);
        }
        for k in 1..if new { 4 } else { 1 } {
            Tg3::set_mem(g, 0x200 + k * 16 + 8, 2);
        }
        wr(g + boxes + 0x204, 1);
        wr(g + boxes + 0x304, 0);
        wr(g + boxes + 0x284, 0);
        wr(g + 0x3C38, (c.status.phys >> 32) as u32);
        wr(g + 0x3C3C, c.status.phys as u32);
        for (at, r, n) in [(0x100, c.tx, 512u32), (0x200, c.back, 512)] {
            Tg3::set_mem(g, at, (r.phys >> 32) as u32);
            Tg3::set_mem(g, at + 4, r.phys as u32);
            Tg3::set_mem(g, at + 8, n << 16);
        }
        wr(g + boxes + 0x26C, BN as u32);

        wr(g + 0x410, u32::from_be_bytes([0, 0, mac[0], mac[1]]));
        wr(g + 0x414, u32::from_be_bytes([mac[2], mac[3], mac[4], mac[5]]));
        wr(g + 0x438, mac.iter().map(|b| *b as u32).sum::<u32>() & 0x3FF);
        wr(g + 0x43C, 1522);
        wr(g + 0x464, 2 << 12 | 6 << 8 | 32 | if matches!(chip, 0x5720 | 0x5762) { rd(g + 0x464) & 0xFFFF_0000 } else { 0 });
        wr(g + 0x500, 8);
        wr(g + 0x2010, 0x181);
        let mut dma = 0x3FE;
        dma |= match chip {
            0x5717 => 1 << 24,
            0x5784 | 0x5785 | 0x57780 => 0x3800,
            _ => 0,
        };
        if express {
            dma |= 3 << 16;
        }
        if chip == 0x57766 {
            dma |= 1 << 23;
        }
        if matches!(chip, 0x5720 | 0x5762) {
            dma |= rd(g + 0x4800) & 1 << 29;
        }
        if new || matches!(chip, 0x5761 | 0x5784 | 0x5785 | 0x57780) {
            let o = if chip == 0x5762 { 0x4890 } else { 0x4900 };
            let mut v = rd(g + o);
            if chip == 0x5762 {
                v = v & !(0xFFE0_0000 | 0xF_F000 | 0xFF0) | 0x2800_0000 | 0xC_0000 | 0xC00;
            }
            wr(g + o, v | 4);
        }
        if matches!(chip, 0x5719 | 0x5720 | 0x5762) {
            let o = if chip == 0x5762 { 0x48A0 } else { 0x4910 };
            wr(g + o, rd(g + o) | 0xF_0000);
        }
        wr(g + 0x2018, if chip == 3 { 0xFF_FFFF } else { rd(g + 0x2018) & !(1 << 18) });
        wr(g + 0x2014, 1);
        wr(g + 0xC0C, 0xFF_FFFF);
        wr(g + 0xC08, 3);
        // Lo stato in memoria si aggiorna a ogni pacchetto.
        wr(g + 0x3C00, 0);
        until(50, || rd(g + 0x3C00) & 2 == 0);
        for (o, v) in [(0x3C08, 20), (0x3C0C, 72), (0x3C10, 1), (0x3C14, 1), (0x3C20, 1), (0x3C24, 1)] {
            wr(g + o, v);
        }
        wr(g + 0x3C00, 2);
        wr(g + 0x3000, 6);
        wr(g + 0x2000, 2);
        wr(g + 0x400, c.mode);
        rd(g + 0x400);
        pause(40);
        wr(g + 0x4C00, 0x3FE | if plus55 { 1 << 29 } else { 0 } | if chip == 0x5785 { 3 << 30 } else { 0 });
        rd(g + 0x4C00);
        pause(40);
        wr(g + 0x4800, dma);
        rd(g + 0x4800);
        pause(40);
        for (o, v) in [(0x2800, 6), (0x1000, if chip == 0x5761 { 0x12 } else { 2 }), (0x1C00, 6), (0x2C00, 6), (0x2400, 0x12), (0xC00, 2), (0x1800, 6), (0x1400, 6)] {
            wr(g + o, v);
        }
        wr(g + 0x45C, 2 | if plus55 || chip == 0xC { 0x100 } else { 0 } | if matches!(chip, 0x5720 | 0x5762) { rd(g + 0x45C) & 0xC0_0000 } else { 0 });
        rd(g + 0x45C);
        pause(100);
        // Riceve anche i gruppi: tutte le caselle del filtro aperte.
        (0..4).for_each(|i| wr(g + 0x470 + i * 4, u32::MAX));
        wr(g + 0x480, 0);
        wr(g + 0x488, 0);
        wr(g + 0x468, 2 | if chip == 0x5762 { 1 << 25 } else { 0 });
        rd(g + 0x468);
        wr(g + 0x504, if c57765 { 1 } else { 2 });
        // Il cavo si interroga a mano, non in automatico.
        wr(g + 0x454, 0xC_0000);
        pause(80);
        if agreed(|r| c.mii(r)).is_none() {
            c.set_mii(0, 0x1200);
        }
        Some(c)
    }

    fn follow(&mut self) {
        let l = agreed(|r| self.mii(r));
        if l == self.link {
            return;
        }
        self.link = l;
        if let Some((s, full)) = l {
            let port = if s == 1000 { 2 << 2 } else { 1 << 2 };
            wr(self.g + 0x400, self.mode | port | if full { 0 } else { 2 });
            let t = rd(self.g + 0x464) & !0xFF;
            wr(self.g + 0x464, t | if s == 1000 && !full { 0xFF } else { 32 });
        }
    }
}

impl Card for Tg3 {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.link.is_some()
    }
    fn speed(&self) -> u32 {
        self.link.map_or(0, |l| l.0)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        if self.check.due() {
            self.follow();
        }
        let i = self.r;
        if self.status.get(4) as usize % BR == i {
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (self.back.get(i * 8 + 2) & 0xFFFF) as usize;
        let bad = self.back.get(i * 8 + 5) & 0x01EF_0000 != 0;
        let b = self.back.get(i * 8 + 7) as usize % BN;
        let p = if !bad && (18..=1536).contains(&n) { copy(self.rx_buf[b], n - 4) } else { Vec::new() };
        // I posti si riusano nell'ordine: 512 descrittori girano sugli stessi 128 buffer.
        self.p = (self.p + 1) % BR;
        self.r = (i + 1) % BR;
        fence(Ordering::SeqCst);
        wr(self.g + self.boxes + 0x284, self.r as u32);
        wr(self.g + self.boxes + 0x26C, self.p as u32);
        Some(p)
    }
    fn can_send(&self) -> bool {
        let done = (self.status.get(4) >> 16) as usize % BR;
        self.link.is_some() && (self.t + BR - done) % BR < BN - 1
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.t;
        let b = self.tx_buf[i % BN];
        paste(b, d);
        self.tx.set(i * 4, (b >> 32) as u32);
        self.tx.set(i * 4 + 1, b as u32);
        self.tx.set(i * 4 + 2, (d.len() as u32) << 16 | 4);
        self.tx.set(i * 4 + 3, 0);
        fence(Ordering::SeqCst);
        self.t = (i + 1) % BR;
        wr(self.g + self.boxes + 0x304, self.t as u32);
    }
}

// ---------------- 3Com 3C905 ----------------

const VN: usize = 32;

struct Vortex {
    io: u16,
    mac: [u8; 6],
    rx: Ring,
    tx: Ring,
    rx_buf: Vec<u64>,
    tx_buf: Vec<u64>,
    r: usize,
    t: usize,
    phy: u32,
    link: Option<(u32, bool)>,
    check: Every,
}

impl Vortex {
    fn cmd(&self, c: u16) {
        outw(self.io + 0xE, c);
    }
    fn wait(&self, c: u16) {
        self.cmd(c);
        until(100, || inw(self.io + 0xE) & 1 << 12 == 0);
    }
    fn window(&self, n: u16) {
        self.cmd(1 << 11 | n);
    }
    /// Registri del cavo, un bit alla volta (finestra 4).
    fn mii(&self, reg: u32) -> u16 {
        self.window(4);
        let p = self.io + 8;
        let bit = |v: u16| {
            outw(p, v);
            inw(p);
            outw(p, v | 1);
            inw(p);
        };
        (0..32).for_each(|_| bit(6));
        let cmd = 0xF6u32 << 10 | self.phy << 5 | reg;
        (0..14).rev().for_each(|i| bit(if cmd >> i & 1 != 0 { 6 } else { 4 }));
        let mut v = 0u32;
        for _ in 0..19 {
            outw(p, 0);
            inw(p);
            v = v << 1 | (inw(p) >> 1 & 1) as u32;
            outw(p, 1);
            inw(p);
        }
        if v & 0x20000 != 0 { 0xFFFF } else { (v >> 1) as u16 }
    }

    fn new(d: &Device) -> Option<Vortex> {
        let io = ports(d)?;
        let mut c = Vortex { io, mac: [0; 6], rx: Ring { phys: low(0)? }, tx: Ring { phys: low(0)? }, rx_buf: buffers(VN)?, tx_buf: buffers(VN)?, r: 0, t: 0, phy: 24, link: None, check: Every(0) };
        c.wait(0 | 0x4); // reset, ma non del cavo
        pause(1000);
        c.window(0);
        for i in 0..3u16 {
            outw(io + 10, 0x80 + 10 + i);
            until(10, || inw(io + 10) & 0x8000 == 0);
            let w = inw(io + 12).to_be_bytes();
            c.mac[i as usize * 2..][..2].copy_from_slice(&w);
        }
        if c.mac == [0; 6] || c.mac == [0xFF; 6] {
            return None;
        }
        // Porta: negoziazione automatica sui modelli B e C, altrimenti il connettore interno.
        c.window(3);
        let nway = !matches!(d.device, 0x9000 | 0x9001 | 0x9050 | 0x9051);
        outl(io, inl(io) & !(0xF << 20) | if nway { 8 } else { 6 } << 20);
        if !matches!(c.mii(1), 1..=0xFFFE) {
            if let Some(p) = (0..32).find(|p| { c.phy = *p; matches!(c.mii(1), 1..=0xFFFE) }) {
                c.phy = p;
            }
        }
        c.wait(11 << 11);
        c.wait(5 << 11 | 4);
        c.cmd(15 << 11);
        c.window(2);
        (0..6).for_each(|i| outb(io + i, c.mac[i as usize]));
        (3..6).for_each(|i| outw(io + i * 2, 0));
        c.cmd(22 << 11);
        for i in 0..VN {
            let next = c.rx.phys as u32 + (i as u32 + 1) % VN as u32 * 16;
            [next, 0, c.rx_buf[i] as u32, 1 << 31 | 1536].into_iter().enumerate().for_each(|(k, v)| c.rx.set(i * 4 + k, v));
            c.tx.set(i * 4 + 1, 1 << 16);
        }
        fence(Ordering::SeqCst);
        c.cmd((17 << 11) + (1536 >> 2));
        outl(io + 0x20, 0x20);
        outl(io + 0x38, c.rx.phys as u32);
        outl(io + 0x24, 0);
        outb(io + 0x2F, (1536u32 >> 8) as u8);
        c.cmd(16 << 11 | 7);
        c.cmd(4 << 11);
        c.cmd(9 << 11);
        c.cmd(15 << 11 | 0x7FF);
        c.cmd(13 << 11 | 0x69);
        c.cmd(14 << 11);
        Some(c)
    }
    fn follow(&mut self) {
        let l = agreed(|r| self.mii(r));
        if l != self.link {
            self.link = l;
            self.window(3);
            outw(self.io + 6, inw(self.io + 6) & !0x20 | if l.is_some_and(|l| l.1) { 0x20 } else { 0 });
        }
        // Un errore di trasmissione ferma la scheda finche' non lo si legge.
        while inw(self.io + 0xE) & 4 != 0 {
            let s = inb(self.io + 0x1B);
            outb(self.io + 0x1B, 0);
            if s & 0x30 != 0 {
                self.wait(11 << 11);
            }
            self.cmd(9 << 11);
            if s & 0x80 == 0 {
                break;
            }
        }
    }
}

impl Card for Vortex {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.link.is_some()
    }
    fn speed(&self) -> u32 {
        self.link.map_or(0, |l| l.0)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        if self.check.due() {
            self.follow();
        }
        let i = self.r;
        let st = self.rx.get(i * 4 + 1);
        if st & 0x8000 == 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (st & 0x1FFF) as usize;
        let p = if st & 0x4000 == 0 && (14..=1536).contains(&n) { copy(self.rx_buf[i], n) } else { Vec::new() };
        self.rx.set(i * 4 + 1, 0);
        fence(Ordering::SeqCst);
        self.cmd((6 << 11) + 1);
        self.r = (i + 1) % VN;
        Some(p)
    }
    fn can_send(&self) -> bool {
        self.tx.get(self.t * 4 + 1) & 1 << 16 != 0 || inl(self.io + 0x24) == 0
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.t;
        paste(self.tx_buf[i], d);
        let at = self.tx.phys as u32 + i as u32 * 16;
        [0, d.len() as u32 | 0x8000, self.tx_buf[i] as u32, d.len() as u32 | 1 << 31].into_iter().enumerate().for_each(|(k, v)| self.tx.set(i * 4 + k, v));
        fence(Ordering::SeqCst);
        self.wait((6 << 11) + 2);
        self.tx.set((i + VN - 1) % VN * 4, at);
        if inl(self.io + 0x24) == 0 {
            outl(self.io + 0x24, at);
        }
        self.cmd((6 << 11) + 3);
        self.t = (i + 1) % VN;
    }
}

// ---------------- Intel PRO/100 ----------------

const PN: usize = 64;

struct Pro100 {
    g: u64,
    mac: [u8; 6],
    rx: Vec<Ring>,
    tx: Vec<Ring>,
    r: usize,
    t: usize,
    link: Option<(u32, bool)>,
    check: Every,
}
unsafe impl Send for Pro100 {}

impl Pro100 {
    fn cmd(&self, c: u8) {
        until(20, || r8(self.g + 2) == 0);
        w8(self.g + 2, c);
    }
    fn mii(&self, reg: u32) -> u16 {
        wr(self.g + 0x10, 2 << 26 | 1 << 21 | reg << 16);
        until(10, || rd(self.g + 0x10) & 1 << 28 != 0);
        rd(self.g + 0x10) as u16
    }
    fn eeprom(g: u64, at: u32, bits: u32) -> (u16, bool) {
        let w = |v: u16| {
            w16(g + 0xE, v);
            r16(g + 0xE);
            pause(4);
        };
        w(2);
        let word = 6 << bits | at;
        let mut zero = false;
        for i in (0..bits + 3).rev() {
            let v = 2 | (word >> i & 1) as u16 * 4;
            w(v);
            w(v | 1);
            zero |= i == 0 && r16(g + 0xE) & 8 == 0;
            w(v);
        }
        let mut o = 0;
        for _ in 0..16 {
            w(3);
            o = o << 1 | r16(g + 0xE) >> 3 & 1;
            w(2);
        }
        w(0);
        (o, zero)
    }

    fn new(d: &Device) -> Option<Pro100> {
        let g = map_mmio(pci::bar_mem(d, 0)?, 0x1000)?;
        if rd(g + 8) == u32::MAX && rd(g) == u32::MAX {
            return None;
        }
        wr(g + 8, 2);
        pause(50);
        wr(g + 8, 0);
        pause(50);
        w8(g + 3, 1);
        // La memoria della scheda ha 64 o 256 parole: con l'indirizzo giusto risponde uno zero.
        let bits = if Pro100::eeprom(g, 0, 6).1 { 6 } else { 8 };
        let mut mac = [0u8; 6];
        (0..3).for_each(|i| mac[i * 2..][..2].copy_from_slice(&Pro100::eeprom(g, i as u32, bits).0.to_le_bytes()));
        if mac == [0; 6] || mac == [0xFF; 6] {
            return None;
        }
        let ring = |b: Vec<u64>| b.into_iter().map(|phys| Ring { phys }).collect::<Vec<_>>();
        let low_buffers = || (0..PN / 2).map(|_| low(0)).collect::<Option<Vec<u64>>>().map(|v| v.into_iter().flat_map(|p| [p, p + 2048]).collect::<Vec<_>>());
        let c = Pro100 { g, mac, rx: ring(low_buffers()?), tx: ring(low_buffers()?), r: 0, t: 0, link: None, check: Every(0) };
        for i in 0..PN {
            c.rx[i].set(1, c.rx[(i + 1) % PN].phys as u32);
            c.rx[i].set(2, u32::MAX);
            c.rx[i].set(3, 1536 << 16);
            c.rx[i].set(0, if i == PN - 1 { 1 << 31 } else { 0 });
            c.tx[i].set(0, 0x8000);
        }
        // Basi a zero: tutti gli indirizzi sono assoluti.
        wr(g + 4, 0);
        c.cmd(0x60);
        until(20, || r8(g + 2) == 0);
        c.cmd(0x06);
        until(20, || r8(g + 2) == 0);
        // Configurazione e indirizzo, poi la fila resta sospesa e si riprende a ogni pacchetto.
        let conf: [u8; 24] = [22, 8, 0, 0, 0, 0, 0x32, 3, 1, 0, 0x2E, 0, 0x60, 0, 0xF2, 0x48, 0, 0x40, 0xF2, 0x80, 0x3F, 0x0D, 0, 0];
        let one = |i: usize, cmd: u32, data: &[u8]| {
            c.tx[i].set(1, c.tx[i + 1].phys as u32);
            paste(c.tx[i].phys + 8, data);
            fence(Ordering::SeqCst);
            c.tx[i].set(0, cmd << 16);
        };
        one(0, 2, &conf);
        one(1, 1 | 0x4000, &mac);
        wr(g + 4, c.tx[0].phys as u32);
        c.cmd(0x10);
        until(50, || c.tx[1].get(0) & 0x8000 != 0);
        until(20, || r8(g + 2) == 0);
        wr(g + 4, c.rx[0].phys as u32);
        c.cmd(1);
        Some(Pro100 { t: 2, ..c })
    }
}

impl Card for Pro100 {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.link.is_some()
    }
    fn speed(&self) -> u32 {
        self.link.map_or(0, |l| l.0)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        if self.check.due() {
            self.link = agreed(|r| self.mii(r));
        }
        let i = self.r;
        let st = self.rx[i].get(0);
        if st & 0x8000 == 0 {
            // Fila piena: la ricezione si e' fermata e va fatta ripartire da qui.
            if r8(self.g) & 0x3C == 8 && self.rx[i].get(0) & 0x8000 == 0 {
                until(20, || r8(self.g + 2) == 0);
                wr(self.g + 4, self.rx[i].phys as u32);
                self.cmd(1);
            }
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (self.rx[i].get(3) & 0x3FFF) as usize;
        let p = if st & 0x2000 != 0 && (14..=1536).contains(&n) { copy(self.rx[i].phys + 16, n) } else { Vec::new() };
        // Questo diventa l'ultimo della fila e quello prima smette di esserlo.
        self.rx[i].set(3, 1536 << 16);
        self.rx[i].set(0, 1 << 31);
        fence(Ordering::SeqCst);
        let before = &self.rx[(i + PN - 1) % PN];
        before.set(0, before.get(0) & !(1 << 31));
        self.r = (i + 1) % PN;
        Some(p)
    }
    fn can_send(&self) -> bool {
        self.tx[self.t].get(0) & 0x8000 != 0 && self.tx[(self.t + 1) % PN].get(0) & 0x8000 != 0
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.t;
        let c = &self.tx[i];
        paste(c.phys + 16, d);
        c.set(1, self.tx[(i + 1) % PN].phys as u32);
        c.set(2, u32::MAX);
        c.set(3, d.len() as u32 | 0x8000 | 0xE0 << 16);
        fence(Ordering::SeqCst);
        c.set(0, (4 | 0x4000) << 16);
        fence(Ordering::SeqCst);
        // Prima si toglie la sospensione al comando di prima, poi si riprende.
        let before = &self.tx[(i + PN - 1) % PN];
        before.set(0, before.get(0) & !(0x4000 << 16));
        fence(Ordering::SeqCst);
        self.cmd(0x20);
        self.t = (i + 1) % PN;
    }
}
