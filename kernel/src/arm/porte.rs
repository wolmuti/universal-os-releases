//! ARM64: le poche "porte" dei PC che hanno un equivalente. Il nucleo continua a parlare con la porta seriale
//! COM1 e con le porte del bus PCI: qui quelle letture e scritture arrivano alla seriale PL011 e allo spazio
//! di configurazione PCI in memoria (ECAM). A tutte le altre porte non risponde nessuno.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

static UART: AtomicU64 = AtomicU64::new(0);
/// Spazio di configurazione PCI: dove comincia, primo e ultimo bus.
static ECAM: AtomicU64 = AtomicU64::new(0);
static BUSES: AtomicU32 = AtomicU32::new(0);
/// Indirizzo scritto sulla porta 0xCF8.
static LATCH: AtomicU32 = AtomicU32::new(0);

/// Appena esistono le tabelle delle pagine: la seriale della macchina "virt" di QEMU.
pub fn presto() {
    UART.store(crate::paging::map_mmio(0x0900_0000, 4096).unwrap_or(0), Ordering::Relaxed);
}

/// Quando le tabelle del firmware sono note: seriale e bus PCI veri.
pub fn scopri() {
    if let Some(t) = crate::acpi::tabella(b"SPCR") {
        let a = t.get(44..52).map(|x| u64::from_le_bytes(x.try_into().unwrap())).unwrap_or(0);
        // Solo le seriali di tipo PL011 (3) e la sua forma ridotta (14).
        if a != 0 && matches!(t.get(36), Some(3 | 14)) && a != 0x0900_0000 {
            UART.store(crate::paging::map_mmio(a, 4096).unwrap_or(0), Ordering::Relaxed);
        }
    }
    if let Some(t) = crate::acpi::tabella(b"MCFG") {
        if let Some(e) = t.get(44..60) {
            let base = u64::from_le_bytes(e[..8].try_into().unwrap());
            let (first, last) = (e[10] as u64, e[11] as u64);
            if let Some(m) = crate::paging::map_mmio(base + (first << 20), (last - first + 1) << 20) {
                BUSES.store(first as u32 | (last as u32) << 8, Ordering::Relaxed);
                ECAM.store(m - (first << 20), Ordering::Release);
            }
        }
    }
}

fn pci(off: u16) -> Option<u64> {
    let (e, a, b) = (ECAM.load(Ordering::Acquire), LATCH.load(Ordering::Relaxed), BUSES.load(Ordering::Relaxed));
    let bus = a >> 16 & 0xFF;
    if e == 0 || a >> 31 == 0 || bus < b & 0xFF || bus > b >> 8 {
        return None;
    }
    Some(e + ((bus as u64) << 20 | (a as u64 >> 8 & 0xFF) << 12 | (a as u64 & 0xFC) + off as u64))
}

pub fn leggi(port: u16, n: u8) -> u32 {
    let vuoto = if n >= 4 { u32::MAX } else { (1 << (8 * n)) - 1 };
    let u = UART.load(Ordering::Relaxed);
    unsafe {
        match port {
            0x3F8 if u != 0 => core::ptr::read_volatile(u as *const u32) & 0xFF,
            // Stato: pronta a spedire, e se c'e' un byte arrivato.
            0x3FD if u != 0 => {
                let f = core::ptr::read_volatile((u + 0x18) as *const u32);
                (if f & 1 << 5 == 0 { 0x60 } else { 0 }) | (if f & 1 << 4 == 0 { 1 } else { 0 })
            }
            0x3F8..=0x3FF => 0,
            0xCF8 => LATCH.load(Ordering::Relaxed),
            0xCFC..=0xCFF => match (pci(port - 0xCFC), n) {
                (Some(a), 1) => core::ptr::read_volatile(a as *const u8) as u32,
                (Some(a), 2) => core::ptr::read_volatile(a as *const u16) as u32,
                (Some(a), _) => core::ptr::read_volatile(a as *const u32),
                _ => vuoto,
            },
            _ => vuoto,
        }
    }
}

pub fn scrivi(port: u16, n: u8, v: u32) {
    let u = UART.load(Ordering::Relaxed);
    unsafe {
        match port {
            0x3F8 if u != 0 => core::ptr::write_volatile(u as *mut u32, v & 0xFF),
            0xCF8 => LATCH.store(v, Ordering::Relaxed),
            0xCFC..=0xCFF => match (pci(port - 0xCFC), n) {
                (Some(a), 1) => core::ptr::write_volatile(a as *mut u8, v as u8),
                (Some(a), 2) => core::ptr::write_volatile(a as *mut u16, v as u16),
                (Some(a), _) => core::ptr::write_volatile(a as *mut u32, v),
                _ => {}
            },
            _ => {}
        }
    }
}
