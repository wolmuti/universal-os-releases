//! Driver per le schede di rete Intel PRO/1000 (famiglia e1000/e1000e).
//! Sono le schede virtuali predefinite di VirtualBox (82540EM), VMware (82545EM,
//! 82574L) e QEMU (82540EM). Funziona a polling, con anelli di descrittori in DMA.

use crate::paging::{map_mmio, phys_to_virt};
use crate::pci;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};

const CTRL: usize = 0x0000;
const STATUS: usize = 0x0008;
const EERD: usize = 0x0014;
const ICR: usize = 0x00C0;
const IMC: usize = 0x00D8;
const RCTL: usize = 0x0100;
const TCTL: usize = 0x0400;
const TIPG: usize = 0x0410;
const RDBAL: usize = 0x2800;
const RDBAH: usize = 0x2804;
const RDLEN: usize = 0x2808;
const RDH: usize = 0x2810;
const RDT: usize = 0x2818;
const TDBAL: usize = 0x3800;
const TDBAH: usize = 0x3804;
const TDLEN: usize = 0x3808;
const TDH: usize = 0x3810;
const TDT: usize = 0x3818;
const MTA: usize = 0x5200;
const RAL: usize = 0x5400;
const RAH: usize = 0x5404;

const NRX: usize = 256;
const NTX: usize = 256;
const BUF: usize = 2048;

#[repr(C)]
#[derive(Clone, Copy)]
struct RxDesc {
    addr: u64,
    len: u16,
    csum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TxDesc {
    addr: u64,
    len: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

pub struct E1000 {
    regs: u64,
    rx: *mut RxDesc,
    tx: *mut TxDesc,
    rx_buf: [u64; NRX],
    tx_buf: [u64; NTX],
    rx_cur: usize,
    tx_cur: usize,
    pub mac: [u8; 6],
    pub name: String,
    pub rx_packets: u64,
    pub tx_packets: u64,
    /// Durante la ricerca in rete: chi ha risposto alle domande ARP.
    pub seen: Option<alloc::vec::Vec<core::net::Ipv4Addr>>,
}

unsafe impl Send for E1000 {}

const IDS: &[(u16, &str)] = &[
    (0x100E, "Intel 82540EM (PRO/1000 MT Desktop)"),
    (0x100F, "Intel 82545EM (PRO/1000 MT)"),
    (0x1004, "Intel 82543GC"),
    (0x1011, "Intel 82545EM fibra"),
    (0x1026, "Intel 82545GM"),
    (0x1076, "Intel 82541GI"),
    (0x107C, "Intel 82541PI"),
    (0x10D3, "Intel 82574L (e1000e)"),
    (0x10EA, "Intel 82577LM"),
    (0x153A, "Intel I217-LM"),
];

pub fn supported(d: &pci::Device) -> Option<&'static str> {
    if d.vendor != 0x8086 {
        return None;
    }
    IDS.iter().find(|i| i.0 == d.device).map(|i| i.1)
}

fn dma_page() -> Option<u64> {
    crate::memory::alloc_zeroed()
}

impl E1000 {
    fn r(&self, reg: usize) -> u32 {
        unsafe { read_volatile((self.regs + reg as u64) as *const u32) }
    }
    fn w(&self, reg: usize, v: u32) {
        unsafe { write_volatile((self.regs + reg as u64) as *mut u32, v) }
    }

    pub fn init(d: &pci::Device, name: &str) -> Option<E1000> {
        let phys = pci::bar_mem(d, 0)?;
        pci::enable_bus_master(d);
        let regs = map_mmio(phys, 0x20000)?;
        // Anelli: 64 descrittori da 16 byte = 1 pagina ciascuno.
        let rx_ring = dma_page()?;
        let tx_ring = dma_page()?;
        let mut nic = E1000 {
            regs,
            rx: phys_to_virt(rx_ring) as *mut RxDesc,
            tx: phys_to_virt(tx_ring) as *mut TxDesc,
            rx_buf: [0; NRX],
            tx_buf: [0; NTX],
            rx_cur: 0,
            tx_cur: 0,
            mac: [0; 6],
            name: String::from(name),
            rx_packets: 0,
            tx_packets: 0,
            seen: None,
        };
        // Reset della scheda.
        nic.w(IMC, 0xFFFF_FFFF);
        nic.w(CTRL, nic.r(CTRL) | (1 << 26));
        for _ in 0..100_000 {
            if nic.r(CTRL) & (1 << 26) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        // ~20 ms di attesa (gli interrupt non sono ancora attivi): ogni accesso alla porta 0x80 dura ~1 us.
        for _ in 0..20_000 {
            unsafe { x86_64::instructions::port::Port::<u8>::new(0x80).write(0) };
        }
        nic.w(IMC, 0xFFFF_FFFF);
        let _ = nic.r(ICR);
        // Link su, autonegoziazione della velocita'.
        nic.w(CTRL, (nic.r(CTRL) | (1 << 6) | (1 << 5)) & !((1 << 3) | (1 << 31) | (1 << 7)));

        // Indirizzo MAC: dai registri RAL/RAH, altrimenti dalla EEPROM.
        let (lo, hi) = (nic.r(RAL), nic.r(RAH));
        if lo != 0 && lo != 0xFFFF_FFFF {
            nic.mac = [lo as u8, (lo >> 8) as u8, (lo >> 16) as u8, (lo >> 24) as u8, hi as u8, (hi >> 8) as u8];
        } else {
            for i in 0..3u32 {
                nic.w(EERD, 1 | (i << 8));
                let mut v = 0;
                for _ in 0..100_000 {
                    v = nic.r(EERD);
                    if v & (1 << 4) != 0 {
                        break;
                    }
                }
                let word = (v >> 16) as u16;
                nic.mac[2 * i as usize] = word as u8;
                nic.mac[2 * i as usize + 1] = (word >> 8) as u8;
            }
            let m = nic.mac;
            nic.w(RAL, u32::from_le_bytes([m[0], m[1], m[2], m[3]]));
            nic.w(RAH, u32::from_le_bytes([m[4], m[5], 0, 0]) | (1 << 31));
        }
        for i in 0..128 {
            nic.w(MTA + 4 * i, 0);
        }

        // Ricezione: buffer da 2 KiB (due per pagina).
        for i in 0..NRX / 2 {
            let p = dma_page()?;
            nic.rx_buf[2 * i] = p;
            nic.rx_buf[2 * i + 1] = p + BUF as u64;
        }
        for i in 0..NRX {
            unsafe { write_volatile(nic.rx.add(i), RxDesc { addr: nic.rx_buf[i], len: 0, csum: 0, status: 0, errors: 0, special: 0 }) };
        }
        nic.w(RDBAL, rx_ring as u32);
        nic.w(RDBAH, (rx_ring >> 32) as u32);
        nic.w(RDLEN, (NRX * 16) as u32);
        nic.w(RDH, 0);
        nic.w(RDT, (NRX - 1) as u32);
        // EN | BAM (broadcast) | BSIZE 2048 | SECRC (togli il CRC).
        nic.w(RCTL, (1 << 1) | (1 << 15) | (1 << 26));

        // Trasmissione.
        for i in 0..NTX / 2 {
            let p = dma_page()?;
            nic.tx_buf[2 * i] = p;
            nic.tx_buf[2 * i + 1] = p + BUF as u64;
        }
        for i in 0..NTX {
            unsafe { write_volatile(nic.tx.add(i), TxDesc { addr: nic.tx_buf[i], len: 0, cso: 0, cmd: 0, status: 1, css: 0, special: 0 }) };
        }
        nic.w(TDBAL, tx_ring as u32);
        nic.w(TDBAH, (tx_ring >> 32) as u32);
        nic.w(TDLEN, (NTX * 16) as u32);
        nic.w(TDH, 0);
        nic.w(TDT, 0);
        // EN | PSP | CT=0x10 | COLD=0x40.
        nic.w(TCTL, (1 << 1) | (1 << 3) | (0x10 << 4) | (0x40 << 12));
        nic.w(TIPG, 0x0060_200A);
        Some(nic)
    }

    pub fn link_up(&self) -> bool {
        self.r(STATUS) & 2 != 0
    }

    pub fn speed_mbps(&self) -> u32 {
        match (self.r(STATUS) >> 6) & 3 {
            0 => 10,
            1 => 100,
            _ => 1000,
        }
    }

    /// Prende un pacchetto ricevuto, se c'e'.
    pub fn recv(&mut self) -> Option<Vec<u8>> {
        let i = self.rx_cur;
        let d = unsafe { read_volatile(self.rx.add(i)) };
        if d.status & 1 == 0 {
            return None;
        }
        let ok = d.status & 2 != 0 && d.errors == 0 && (d.len as usize) <= BUF;
        let data = if ok {
            let src = phys_to_virt(self.rx_buf[i]);
            Some(unsafe { core::slice::from_raw_parts(src, d.len as usize) }.to_vec())
        } else {
            None
        };
        unsafe { write_volatile(self.rx.add(i), RxDesc { addr: self.rx_buf[i], len: 0, csum: 0, status: 0, errors: 0, special: 0 }) };
        self.w(RDT, i as u32);
        self.rx_cur = (i + 1) % NRX;
        if ok {
            self.rx_packets += 1;
        }
        // Pacchetto scartato: restituisci comunque un vettore vuoto per continuare.
        Some(data.unwrap_or_default())
    }

    pub fn can_send(&self) -> bool {
        unsafe { read_volatile(self.tx.add(self.tx_cur)).status & 1 != 0 }
    }

    /// Spedisce un pacchetto: `fill` riempie il buffer di `len` byte.
    pub fn send<R>(&mut self, len: usize, fill: impl FnOnce(&mut [u8]) -> R) -> R {
        let i = self.tx_cur;
        let len = len.min(BUF);
        let buf = unsafe { core::slice::from_raw_parts_mut(phys_to_virt(self.tx_buf[i]), len) };
        let r = fill(buf);
        // EOP | IFCS | RS
        unsafe { write_volatile(self.tx.add(i), TxDesc { addr: self.tx_buf[i], len: len as u16, cso: 0, cmd: 1 | 2 | 8, status: 0, css: 0, special: 0 }) };
        self.tx_cur = (i + 1) % NTX;
        self.w(TDT, self.tx_cur as u32);
        self.tx_packets += 1;
        r
    }
}
