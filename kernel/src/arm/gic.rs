//! ARM64: controllore degli interrupt (GIC versione 2 o 3), timer del processore e avvio degli altri core.
//!
//! I dispositivi vengono interrogati a tempo, come nei PC: dal GIC servono solo il timer e i richiami fra core.

use crate::gdt::{self, MAX_CPUS, NCPU, cpu, this};
use crate::paging;
use core::arch::asm;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use limine::mp::MpInfo;

/// Richiami fra core: "guarda se c'e' da lavorare" e "svuota la memoria delle traduzioni".
pub const SGI_RESCHED: u32 = 0;
pub const SGI_FLUSH: u32 = 1;
/// Timer virtuale del processore.
pub const PPI_TIMER: u32 = 27;
/// Lo stesso timer quando il nucleo gira un livello piu' su (avviato da un firmware che lo permette).
pub const PPI_TIMER_EL2: u32 = 28;

/// Versione del controllore, registri comuni, registri del core (v2) o dei core (v3).
static VER: AtomicU32 = AtomicU32::new(0);
static DIST: AtomicU64 = AtomicU64::new(0);
static IFACE: AtomicU64 = AtomicU64::new(0);
static REDIST: AtomicU64 = AtomicU64::new(0);
static REDIST_LEN: AtomicU64 = AtomicU64::new(0);
/// Ultimo interrupt preso da ogni core, da chiudere con `eoi`.
static LAST: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(1023) }; MAX_CPUS];
/// Tick del contatore fra due battiti del timer.
static PERIOD: AtomicU64 = AtomicU64::new(0);
static MAIR: AtomicU64 = AtomicU64::new(0);

fn r32(a: u64) -> u32 {
    unsafe { core::ptr::read_volatile(a as *const u32) }
}
fn w32(a: u64, v: u32) {
    unsafe { core::ptr::write_volatile(a as *mut u32, v) }
}
fn le32(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
fn le64(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}

/// Dove sta il controllore: dalle tabelle del firmware, altrimenti i posti della macchina "virt" di QEMU.
fn discover() {
    let (mut dist, mut iface, mut redist, mut rlen, mut ver) = (0x0800_0000u64, 0x0801_0000u64, 0u64, 0u64, 0u32);
    if let Some(m) = crate::acpi::tabella(b"APIC") {
        let mut o = 44;
        while o + 2 <= m.len() {
            let (kind, len) = (m[o], m[o + 1] as usize);
            if len < 2 || o + len > m.len() {
                break;
            }
            let e = &m[o..o + len];
            match kind {
                0x0B => {
                    if le64(e, 32) != 0 {
                        iface = le64(e, 32);
                    }
                    if redist == 0 && le64(e, 60) != 0 {
                        (redist, rlen) = (le64(e, 60), 0x2_0000 * MAX_CPUS as u64);
                    }
                }
                0x0C => {
                    dist = le64(e, 8);
                    ver = e.get(20).copied().unwrap_or(0) as u32;
                }
                0x0E => (redist, rlen) = (le64(e, 4), le32(e, 12) as u64),
                _ => {}
            }
            o += len;
        }
    }
    if ver == 0 {
        let pfr: u64;
        unsafe { asm!("mrs {}, id_aa64pfr0_el1", out(reg) pfr, options(nomem, nostack, preserves_flags)) };
        ver = if redist != 0 && pfr >> 24 & 0xF != 0 { 3 } else { 2 };
    }
    VER.store(ver.min(3), Ordering::Relaxed);
    DIST.store(paging::map_mmio(dist, 0x1_0000).unwrap_or(0), Ordering::Relaxed);
    if ver >= 3 {
        REDIST.store(paging::map_mmio(redist, rlen).unwrap_or(0), Ordering::Relaxed);
        REDIST_LEN.store(rlen, Ordering::Relaxed);
    } else {
        IFACE.store(paging::map_mmio(iface, 0x2000).unwrap_or(0), Ordering::Relaxed);
    }
}

/// La parte del controllore che appartiene a un core.
fn core_init() {
    let d = DIST.load(Ordering::Relaxed);
    if d == 0 {
        return;
    }
    let on = 1 << PPI_TIMER | 1 << PPI_TIMER_EL2 | 0xFFFF;
    if VER.load(Ordering::Relaxed) >= 3 {
        // Il blocco di registri del core si riconosce dall'identificativo.
        let (base, len, me) = (REDIST.load(Ordering::Relaxed), REDIST_LEN.load(Ordering::Relaxed), gdt::mpidr());
        let aff = (me >> 32 & 0xFF) << 24 | me & 0xFF_FFFF;
        let mut o = 0;
        while o + 0x2_0000 <= len {
            let typer = r32(base + o + 8) as u64 | (r32(base + o + 12) as u64) << 32;
            if typer >> 32 == aff {
                let waker = r32(base + o + 0x14);
                w32(base + o + 0x14, waker & !2);
                let t0 = crate::arch::rdtsc();
                while r32(base + o + 0x14) & 4 != 0 && crate::arch::rdtsc() - t0 < 10_000_000 {
                    core::hint::spin_loop();
                }
                let s = base + o + 0x1_0000;
                w32(s + 0x80, u32::MAX);
                for i in (0..32).step_by(4) {
                    w32(s + 0x400 + i, 0xA0A0_A0A0);
                }
                w32(s + 0x100, on);
                break;
            }
            // I controllori v4 hanno blocchi doppi.
            o += if typer & 2 != 0 { 0x4_0000 } else { 0x2_0000 };
            if typer & 1 << 4 != 0 {
                break;
            }
        }
        unsafe {
            asm!("mrs {t}, s3_0_c12_c12_5", "orr {t}, {t}, #1", "msr s3_0_c12_c12_5, {t}", "isb", t = out(reg) _, options(nomem, nostack));
            asm!("msr s3_0_c4_c6_0, {}", in(reg) 0xFFu64, options(nomem, nostack));
            asm!("msr s3_0_c12_c12_3, {}", in(reg) 0u64, options(nomem, nostack));
            asm!("msr s3_0_c12_c12_4, {}", in(reg) 0u64, options(nomem, nostack));
            asm!("msr s3_0_c12_c12_7, {}", "isb", in(reg) 1u64, options(nomem, nostack));
        }
    } else {
        for i in (0..32).step_by(4) {
            w32(d + 0x400 + i, 0xA0A0_A0A0);
        }
        w32(d + 0x100, on);
        let c = IFACE.load(Ordering::Relaxed);
        w32(c + 4, 0xFF);
        w32(c, 1);
    }
}

/// Prende l'interrupt in arrivo: il suo numero (1020 o piu': nessuno).
pub fn ack() -> u32 {
    let raw = if VER.load(Ordering::Relaxed) >= 3 {
        let v: u64;
        unsafe { asm!("mrs {}, s3_0_c12_c12_0", out(reg) v, options(nomem, nostack)) };
        v as u32
    } else {
        let c = IFACE.load(Ordering::Relaxed);
        if c == 0 { 1023 } else { r32(c + 0x0C) }
    };
    LAST[this().id].store(raw, Ordering::Relaxed);
    raw & 0x3FF
}
/// Chiude l'ultimo interrupt preso da questo core.
pub fn eoi() {
    let raw = LAST[this().id].swap(1023, Ordering::Relaxed);
    if raw & 0x3FF >= 1020 {
        return;
    }
    if VER.load(Ordering::Relaxed) >= 3 {
        unsafe { asm!("msr s3_0_c12_c12_1, {}", in(reg) raw as u64, options(nomem, nostack)) };
    } else {
        w32(IFACE.load(Ordering::Relaxed) + 0x10, raw);
    }
}

pub fn send_ipi(target: usize, vector: u8) {
    let n = if vector == crate::smp::V_FLUSH { SGI_FLUSH } else { SGI_RESCHED };
    let c = cpu(target);
    if VER.load(Ordering::Relaxed) >= 3 {
        let m = c.mpidr;
        let v = (m >> 32 & 0xFF) << 48 | (m >> 16 & 0xFF) << 32 | (m >> 8 & 0xFF) << 16 | (n as u64) << 24 | 1 << (m & 0xF);
        unsafe { asm!("msr s3_0_c12_c11_5, {}", "isb", in(reg) v, options(nomem, nostack)) };
    } else {
        let d = DIST.load(Ordering::Relaxed);
        if d != 0 {
            w32(d + 0xF00, 1 << (16 + (target & 7)) | n);
        }
    }
}

// ---------------- timer ----------------

fn freq() -> u64 {
    let f: u64;
    unsafe { asm!("mrs {}, cntfrq_el0", out(reg) f, options(nomem, nostack, preserves_flags)) };
    f.max(1)
}
/// Cambia il passo del timer.
pub fn rate(hz: u64) {
    PERIOD.store((freq() / hz.max(1)).max(1), Ordering::Relaxed);
}
/// Prossimo battito: da chiamare a ogni interrupt del timer, prima di chiuderlo.
pub fn rearm() {
    unsafe {
        asm!("msr cntv_tval_el0, {}", in(reg) PERIOD.load(Ordering::Relaxed), options(nomem, nostack, preserves_flags));
        asm!("msr cntv_ctl_el0, {}", in(reg) 1u64, options(nomem, nostack, preserves_flags));
    }
}
pub fn own() -> bool {
    false
}
/// Il timer e' gia' quello del processore.
pub fn own_timer() {}

pub fn deep_idle() {
    x86_64::instructions::interrupts::enable_and_hlt()
}
/// Per ora ARM64 si prova solo in macchina virtuale: il blocco del nucleo va al primo che passa.
pub fn look_host() {
    crate::smp::VIRTUAL.store(true, Ordering::Relaxed);
}

pub fn init_bsp() {
    look_host();
    let m: u64;
    unsafe { asm!("mrs {}, mair_el1", out(reg) m, options(nomem, nostack, preserves_flags)) };
    MAIR.store(m, Ordering::Relaxed);
    discover();
    let d = DIST.load(Ordering::Relaxed);
    if d != 0 {
        w32(d, if VER.load(Ordering::Relaxed) >= 3 { 0x12 } else { 1 });
    }
    core_init();
    rate(crate::interrupts::TIMER_HZ);
    rearm();
    crate::arm::porte::scopri();
}

unsafe extern "C" fn ap_entry(info: &MpInfo) -> ! {
    unsafe { asm!("mov {t}, sp", "msr spsel, #1", "mov sp, {t}", t = out(reg) _, options(nomem, preserves_flags)) };
    let id = info.extra_argument() as usize;
    unsafe { asm!("msr mair_el1, {}", "isb", in(reg) MAIR.load(Ordering::Relaxed), options(nomem, nostack, preserves_flags)) };
    paging::write_cr3(paging::kernel_pml4());
    gdt::init(id, 0);
    core_init();
    crate::process::enter_idle(id)
}

/// Avvia gli altri core. Restituisce quanti ne sono attivi in tutto.
pub fn start_aps(resp: &limine::mp::MpRespData) -> usize {
    let bsp = resp.bsp_mpidr;
    let mut n = 1;
    for c in resp.cpus() {
        if c.mpidr == bsp || n >= MAX_CPUS {
            continue;
        }
        crate::process::prepare_idle(n);
        c.bootstrap(ap_entry, n as u64);
        let t0 = crate::time::mono_ns();
        while !cpu(n).online.load(Ordering::Acquire) && crate::time::mono_ns() - t0 < 200_000_000 {
            core::hint::spin_loop();
        }
        if !cpu(n).online.load(Ordering::Acquire) {
            break;
        }
        n += 1;
    }
    NCPU.store(n, Ordering::Release);
    n
}
