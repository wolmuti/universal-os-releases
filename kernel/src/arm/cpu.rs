//! ARM64: dati per core (al posto di gdt.rs dei PC). La struttura del core si raggiunge dal registro TPIDR_EL1.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

pub const MAX_CPUS: usize = 32;

#[repr(C, align(64))]
pub struct Cpu {
    pub this: u64,
    pub kernel_rsp: u64,
    pub user_rsp: u64,
    pub id: usize,
    /// Indice del thread in esecuzione.
    pub current: usize,
    /// Qui e' l'identificativo MPIDR del core (nei PC quello dell'APIC).
    pub lapic_id: u32,
    pub online: AtomicBool,
    pub idle: AtomicBool,
    pub resched: AtomicBool,
    pub flush: AtomicBool,
    pub active_mm: AtomicU64,
    pub ticks_busy: AtomicU64,
    pub ticks_idle: AtomicU64,
    /// Tempo passato a lavorare, e da quando dura il lavoro in corso (0: a riposo).
    pub busy_ns: AtomicU64,
    pub since: AtomicU64,
    /// MPIDR intero, per gli interrupt fra core.
    pub mpidr: u64,
}

const EMPTY: Cpu = Cpu {
    this: 0, kernel_rsp: 0, user_rsp: 0, id: 0, current: 0, lapic_id: 0,
    online: AtomicBool::new(false), idle: AtomicBool::new(false), resched: AtomicBool::new(false), flush: AtomicBool::new(false),
    active_mm: AtomicU64::new(0), ticks_busy: AtomicU64::new(0), ticks_idle: AtomicU64::new(0), busy_ns: AtomicU64::new(0), since: AtomicU64::new(0),
    mpidr: 0,
};
static mut CPUS: [Cpu; MAX_CPUS] = [EMPTY; MAX_CPUS];
pub static NCPU: AtomicUsize = AtomicUsize::new(1);
pub static ONLINE: AtomicU32 = AtomicU32::new(0);

#[allow(static_mut_refs)]
pub fn cpu(i: usize) -> &'static mut Cpu {
    unsafe { &mut CPUS[i] }
}
#[inline]
pub fn this() -> &'static mut Cpu {
    let p: u64;
    unsafe { asm!("mrs {}, tpidr_el1", out(reg) p, options(nomem, nostack, preserves_flags)) };
    unsafe { &mut *(p as *mut Cpu) }
}

/// Entrando dal programma il processore passa da solo allo stack del nucleo (SP_EL1), che al ritorno
/// resta in cima: non c'e' niente da preparare.
pub fn set_kernel_stack(top: u64) {
    this().kernel_rsp = top;
}

pub fn mpidr() -> u64 {
    let v: u64;
    unsafe { asm!("mrs {}, mpidr_el1", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v & 0xFF_00FF_FFFF
}

/// Prepara il core: struttura, vettori delle eccezioni, registri in virgola mobile per i programmi. Una volta per core.
pub fn init(id: usize, _apic: u32) {
    let c = cpu(id);
    c.this = c as *const Cpu as u64;
    c.id = id;
    c.mpidr = mpidr();
    c.lapic_id = c.mpidr as u32;
    unsafe {
        asm!("msr tpidr_el1, {}", in(reg) c.this, options(nomem, nostack, preserves_flags));
        // FPEN = 11: i programmi usano liberamente virgola mobile e NEON (il nucleo non li tocca mai).
        asm!("mrs {t}, cpacr_el1", "orr {t}, {t}, #(3 << 20)", "msr cpacr_el1, {t}", "isb", t = out(reg) _, options(nomem, nostack));
        // I programmi possono leggere contatore, frequenza e tipo di cache (CTR_EL0, DC ZVA, svuotamento della cache).
        asm!("mrs {t}, sctlr_el1", "orr {t}, {t}, #(1 << 26)", "orr {t}, {t}, #(1 << 15)", "orr {t}, {t}, #(1 << 14)", "msr sctlr_el1, {t}", "isb", t = out(reg) _, options(nomem, nostack));
        asm!("mrs {t}, cntkctl_el1", "orr {t}, {t}, #3", "msr cntkctl_el1, {t}", t = out(reg) _, options(nomem, nostack));
    }
    crate::arm::vettori::load();
    c.online.store(true, Ordering::Release);
    ONLINE.fetch_add(1, Ordering::AcqRel);
}
