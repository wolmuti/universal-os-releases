//! ACPI, il minimo indispensabile: spegnere davvero il computer.

use crate::paging::map_mmio;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use x86_64::instructions::port::Port;

static RSDP: AtomicU64 = AtomicU64::new(0);
static PM1: AtomicU32 = AtomicU32::new(0);
static TYP: AtomicU32 = AtomicU32::new(0);
static SMI: AtomicU32 = AtomicU32::new(0);
/// Porta del contatore a 3,58 MHz.
static CLOCK: AtomicU32 = AtomicU32::new(0);
/// Registro di riavvio: tipo di spazio, valore, indirizzo.
static RESET: spin::Mutex<Option<(u8, u8, u64)>> = spin::Mutex::new(None);

fn bytes(phys: u64, n: usize) -> Option<&'static [u8]> {
    if phys == 0 {
        return None;
    }
    // Su ARM64 le tabelle sono memoria normale: mappate come registri non si potrebbero leggere a cavallo delle parole.
    #[cfg(target_arch = "aarch64")]
    return Some(unsafe { core::slice::from_raw_parts(crate::paging::map_ram(phys, n as u64)? as *const u8, n) });
    #[cfg(target_arch = "x86_64")]
    Some(unsafe { core::slice::from_raw_parts(map_mmio(phys, n as u64)? as *const u8, n) })
}

/// Una tabella ACPI qualsiasi, per nome (MADT = "APIC", "MCFG", "SPCR"...).
pub fn tabella(nome: &[u8; 4]) -> Option<&'static [u8]> {
    let r = bytes(RSDP.load(Ordering::Relaxed), 36)?;
    if &r[..8] != b"RSD PTR " {
        return None;
    }
    let xsdt = u64::from_le_bytes(r[24..32].try_into().unwrap());
    let (t, w) = if r[15] >= 2 && xsdt != 0 { (table(xsdt)?, 8) } else { (table(u32a(r, 16) as u64)?, 4) };
    for e in t[36..].chunks_exact(w) {
        let p = if w == 8 { u64::from_le_bytes(e.try_into().unwrap()) } else { u32a(e, 0) as u64 };
        if let Some(f) = table(p) {
            if &f[..4] == nome {
                return Some(f);
            }
        }
    }
    None
}
fn u32a(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
fn table(phys: u64) -> Option<&'static [u8]> {
    let n = u32a(bytes(phys, 36)?, 4) as usize;
    if !(36..16 << 20).contains(&n) { None } else { bytes(phys, n) }
}

/// `rsdp` e' l'indirizzo dato dal bootloader (fisico o nella mappa diretta).
pub fn init(rsdp: u64) -> bool {
    let h = crate::paging::hhdm();
    RSDP.store(if rsdp >= h { rsdp - h } else { rsdp }, Ordering::Relaxed);
    find().is_some()
}

/// Dove cominciano le tabelle, per chi le legge tutte.
pub fn root() -> u64 {
    RSDP.load(Ordering::Relaxed)
}

fn find() -> Option<()> {
    let r = bytes(RSDP.load(Ordering::Relaxed), 36)?;
    if &r[..8] != b"RSD PTR " {
        return None;
    }
    let xsdt = u64::from_le_bytes(r[24..32].try_into().unwrap());
    let (t, w) = if r[15] >= 2 && xsdt != 0 { (table(xsdt)?, 8) } else { (table(u32a(r, 16) as u64)?, 4) };
    for e in t[36..].chunks_exact(w) {
        let p = if w == 8 { u64::from_le_bytes(e.try_into().unwrap()) } else { u32a(e, 0) as u64 };
        let Some(f) = table(p) else { continue };
        if &f[..4] != b"FACP" {
            continue;
        }
        let long = |o: usize| u32a(f, o) as u64 | (u32a(f, o + 4) as u64) << 32;
        CLOCK.store(if u32a(f, 76) != 0 { u32a(f, 76) } else if f.get(208) == Some(&1) { u32a(f, 212) } else { 0 }, Ordering::Relaxed);
        if u32a(f, 112) & 1 << 10 != 0 && f.len() >= 129 {
            *RESET.lock() = Some((f[116], f[128], long(120)));
        }
        // Nei firmware recenti contano gli indirizzi a 64 bit.
        let d = table(if long(140) != 0 { long(140) } else { u32a(f, 40) as u64 })?;
        let i = d.windows(4).position(|x| x == b"_S5_")?;
        // _S5_ = Package(n) { tipo_a, tipo_b, ... }
        let mut p = d.get(i + 4..i + 32)?;
        if p[0] != 0x12 {
            return None;
        }
        p = &p[2 + (p[1] >> 6) as usize + 1..];
        let mut val = || {
            let v = match p[0] {
                0x0A => {
                    p = &p[1..];
                    p[0]
                }
                1 => 1,
                _ => 0,
            };
            p = &p[1..];
            v as u32
        };
        let (a, b) = (val(), val());
        TYP.store(a | b << 8, Ordering::Relaxed);
        let pm1a = if u32a(f, 64) != 0 { u32a(f, 64) } else if f.get(148) == Some(&1) { u32a(f, 152) } else { 0 };
        PM1.store(pm1a & 0xFFFF | u32a(f, 68) << 16, Ordering::Relaxed);
        SMI.store(u32a(f, 48) & 0xFFFF | (f[52] as u32) << 16, Ordering::Relaxed);
        return Some(());
    }
    None
}

/// Il contatore ACPI, se c'e': 3.579.545 tick al secondo, 24 bit.
pub fn clock() -> Option<u32> {
    #[cfg(target_arch = "aarch64")]
    return None;
    #[cfg(target_arch = "x86_64")]
    {
    let p = CLOCK.load(Ordering::Relaxed);
    (p != 0 && p < 0x1_0000).then(|| unsafe { Port::<u32>::new(p as u16).read() } & 0xFF_FFFF)
    }
}

pub fn reset() {
    #[cfg(target_arch = "aarch64")]
    crate::arm::psci::reset();
    match *RESET.lock() {
        Some((1, v, port)) if port < 0x1_0000 => unsafe { Port::<u8>::new(port as u16).write(v) },
        Some((0, v, at)) => {
            if let Some(m) = map_mmio(at, 1) {
                unsafe { core::ptr::write_volatile(m as *mut u8, v) };
            }
        }
        _ => {}
    }
}

pub fn power_off() {
    #[cfg(target_arch = "aarch64")]
    crate::arm::psci::off();
    let (pm, ty, smi) = (PM1.load(Ordering::Relaxed), TYP.load(Ordering::Relaxed), SMI.load(Ordering::Relaxed));
    let (a, b) = (pm as u16, (pm >> 16) as u16);
    if a == 0 {
        return;
    }
    unsafe {
        let mut pa = Port::<u16>::new(a);
        if pa.read() & 1 == 0 && smi & 0xFFFF != 0 && smi >> 16 != 0 {
            Port::<u8>::new(smi as u16).write((smi >> 16) as u8);
            for _ in 0..3_000_000 {
                if pa.read() & 1 != 0 {
                    break;
                }
            }
        }
        let v = pa.read() & !(7 << 10);
        pa.write(v | ((ty & 7) as u16) << 10 | 1 << 13);
        if b != 0 {
            let mut pb = Port::<u16>::new(b);
            let v = pb.read() & !(7 << 10);
            pb.write(v | ((ty >> 8 & 7) as u16) << 10 | 1 << 13);
        }
    }
}
