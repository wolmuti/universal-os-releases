//! Bus PCI: lettura dello spazio di configurazione tramite le porte 0xCF8/0xCFC.

use alloc::vec::Vec;
use x86_64::instructions::port::Port;

#[derive(Clone, Copy, Debug, Default)]
pub struct Device {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor: u16,
    pub device: u16,
    pub class: u8,
    pub subclass: u8,
}

fn addr(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    0x8000_0000 | (bus as u32) << 16 | (dev as u32) << 11 | (func as u32) << 8 | (off as u32 & 0xFC)
}

pub fn read32(d: &Device, off: u8) -> u32 {
    raw_read(d.bus, d.dev, d.func, off)
}

fn raw_read(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    at(addr(bus, dev, func, off), || unsafe { Port::<u32>::new(0xCFC).read() })
}

/// L'indirizzo e il dato sono due porte: nessuno deve infilarsi in mezzo.
fn at<R>(a: u32, f: impl FnOnce() -> R) -> R {
    static ONE: spin::Mutex<()> = spin::Mutex::new(());
    x86_64::instructions::interrupts::without_interrupts(|| {
        let _g = ONE.lock();
        unsafe { Port::<u32>::new(0xCF8).write(a) };
        f()
    })
}

pub fn write32(d: &Device, off: u8, v: u32) {
    write(d, off, 4, v);
}

/// Legge 1, 2 o 4 byte.
pub fn read(d: &Device, off: u8, n: usize) -> u32 {
    let v = read32(d, off & 0xFC) >> ((off as u32 & 3) * 8);
    if n == 4 { v } else { v & ((1 << (n * 8)) - 1) }
}

/// Scrive proprio 1, 2 o 4 byte: alcuni bit vicini si azzerano scrivendoci sopra.
pub fn write(d: &Device, off: u8, n: usize, v: u32) {
    let p = 0xCFC + (off as u16 & 3);
    at(addr(d.bus, d.dev, d.func, off), || unsafe {
        match n {
            1 => Port::<u8>::new(p).write(v as u8),
            2 => Port::<u16>::new(p).write(v as u16),
            _ => Port::<u32>::new(0xCFC).write(v),
        }
    })
}

/// Indirizzo fisico di un BAR di memoria (32 o 64 bit).
pub fn bar_mem(d: &Device, n: u8) -> Option<u64> {
    let lo = read32(d, 0x10 + 4 * n);
    if lo & 1 != 0 {
        return None;
    }
    let mut a = (lo & !0xF) as u64;
    if (lo >> 1) & 3 == 2 {
        a |= (read32(d, 0x14 + 4 * n) as u64) << 32;
    }
    Some(a)
}

/// Abilita accesso alla memoria e DMA (bus master).
pub fn enable_bus_master(d: &Device) {
    let c = read32(d, 0x04);
    write32(d, 0x04, (c & 0xFFFF_0000) | (c & 0xFFFF) | 0x6);
}

pub fn scan() -> Vec<Device> {
    let mut out = Vec::new();
    for bus in 0..=255u8 {
        for dev in 0..32u8 {
            for func in 0..8u8 {
                let id = raw_read(bus, dev, func, 0);
                if id & 0xFFFF == 0xFFFF {
                    if func == 0 {
                        break;
                    }
                    continue;
                }
                let cls = raw_read(bus, dev, func, 0x08);
                out.push(Device {
                    bus,
                    dev,
                    func,
                    vendor: id as u16,
                    device: (id >> 16) as u16,
                    class: (cls >> 24) as u8,
                    subclass: (cls >> 16) as u8,
                });
                let hdr = (raw_read(bus, dev, func, 0x0C) >> 16) as u8;
                if func == 0 && hdr & 0x80 == 0 {
                    break;
                }
            }
        }
    }
    out
}

pub fn class_name(c: u8, s: u8) -> &'static str {
    match (c, s) {
        (0x01, 0x01) => "controller IDE",
        (0x01, 0x06) => "controller SATA (AHCI)",
        (0x01, 0x08) => "controller NVMe",
        (0x01, _) => crate::lingua::t("controller di memoria di massa", "mass storage controller"),
        (0x02, _) => crate::lingua::t("scheda di rete", "network card"),
        (0x03, _) => crate::lingua::t("scheda video", "video card"),
        (0x04, _) => "audio/multimedia",
        (0x06, _) => "bridge",
        (0x0C, 0x03) => "controller USB",
        (0x0C, _) => crate::lingua::t("bus seriale", "serial bus"),
        _ => "altro",
    }
}
