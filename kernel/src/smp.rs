//! Piu' core: avvio dei processori secondari, interrupt tra processori, blocco del kernel.
//!
//! I programmi girano in parallelo su tutti i core. Il codice del kernel che tocca le
//! strutture condivise gira invece uno alla volta, protetto dal "blocco grande" (BKL).

use crate::gdt::{self, MAX_CPUS, NCPU, cpu, this};
#[cfg(target_arch = "x86_64")]
use crate::gdt::{rdmsr, wrmsr};
#[cfg(target_arch = "aarch64")]
pub use crate::arm::gic::{deep_idle, eoi, init_bsp, look_host, own, own_timer, start_aps};
#[cfg(target_arch = "aarch64")]
use crate::arm::gic::send_ipi;
use crate::paging;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
#[cfg(target_arch = "x86_64")]
use limine::mp::MpInfo;

pub const V_RESCHED: u8 = 0xF0;
pub const V_FLUSH: u8 = 0xF1;
/// Avvisi di Hyper-V: contano solo i messaggi, letti a giri.
pub const V_HOST: u8 = 0xEE;
pub const V_TIMER: u8 = 0xEF;
pub const V_SPURIOUS: u8 = 0xFF;

#[cfg(target_arch = "x86_64")]
static LAPIC: AtomicU64 = AtomicU64::new(0);
#[cfg(target_arch = "x86_64")]
static X2: AtomicBool = AtomicBool::new(false);

#[cfg(target_arch = "x86_64")]
fn lapic_w(reg: u32, v: u32) {
    if X2.load(Ordering::Relaxed) {
        wrmsr(0x800 + (reg >> 4), v as u64);
    } else {
        let b = LAPIC.load(Ordering::Relaxed);
        if b != 0 {
            unsafe { core::ptr::write_volatile((b + reg as u64) as *mut u32, v) };
        }
    }
}
#[cfg(target_arch = "x86_64")]
fn lapic_r(reg: u32) -> u32 {
    if X2.load(Ordering::Relaxed) {
        rdmsr(0x800 + (reg >> 4)) as u32
    } else {
        let b = LAPIC.load(Ordering::Relaxed);
        if b == 0 { 0 } else { unsafe { core::ptr::read_volatile((b + reg as u64) as *const u32) } }
    }
}
#[cfg(target_arch = "x86_64")]
pub fn eoi() {
    lapic_w(0xB0, 0);
}

#[cfg(target_arch = "x86_64")]
fn lapic_init(bsp: bool) {
    let base = rdmsr(0x1B);
    if base & (1 << 10) != 0 {
        X2.store(true, Ordering::Relaxed);
    } else if bsp {
        LAPIC.store(paging::map_mmio(base & 0xF_FFFF_F000, 4096).unwrap_or(0), Ordering::Relaxed);
    }
    wrmsr(0x1B, base | 1 << 11);
    lapic_w(0x80, 0);
    // Tastiera, mouse e timer arrivano dal vecchio PIC tramite LINT0 del primo core.
    lapic_w(0x350, if bsp { 0x700 } else { 0x1_0000 });
    lapic_w(0x360, 0x400);
    lapic_w(0x320, 0x1_0000);
    lapic_w(0x370, 0x1_00FE);
    lapic_w(0xF0, 0x100 | V_SPURIOUS as u32);
}

#[cfg(target_arch = "x86_64")]
static OWN: AtomicBool = AtomicBool::new(false);
#[cfg(target_arch = "x86_64")]
pub fn own() -> bool {
    OWN.load(Ordering::Relaxed)
}
/// Il timer del primo core al posto del PIT, regolato sul contatore della CPU.
#[cfg(target_arch = "x86_64")]
pub fn own_timer() {
    OWN.store(true, Ordering::Relaxed);
    x86_64::instructions::interrupts::without_interrupts(|| {
        lapic_w(0x350, 0x1_0000);
        lapic_w(0x3E0, 0b0011); // diviso 16
        lapic_w(0x320, 0x1_0000);
        lapic_w(0x380, u32::MAX);
        let t0 = crate::time::mono_ns();
        crate::interrupts::pause_ms(20);
        let n = (u32::MAX - lapic_r(0x390)) as u64;
        let ns = crate::time::mono_ns() - t0;
        let count = n * (1_000_000_000 / crate::interrupts::TIMER_HZ) / ns.max(1);
        lapic_w(0x320, 1 << 17 | V_TIMER as u32);
        lapic_w(0x380, (count as u32).max(1));
    });
}

#[cfg(target_arch = "x86_64")]
fn send_ipi(target: usize, vector: u8) {
    let id = cpu(target).lapic_id;
    x86_64::instructions::interrupts::without_interrupts(|| {
        if X2.load(Ordering::Relaxed) {
            wrmsr(0x830, (id as u64) << 32 | 0x4000 | vector as u64);
        } else {
            while lapic_r(0x300) & (1 << 12) != 0 {
                core::hint::spin_loop();
            }
            lapic_w(0x310, id << 24);
            lapic_w(0x300, 0x4000 | vector as u32);
        }
    });
}

pub fn kick(target: usize) {
    if NCPU.load(Ordering::Relaxed) > 1 && target != this().id {
        send_ipi(target, V_RESCHED);
    }
}

/// Sveglia un core fermo, se c'e'.
pub fn kick_idle() {
    for i in 0..NCPU.load(Ordering::Relaxed) {
        if cpu(i).idle.swap(false, Ordering::AcqRel) {
            if i != this().id {
                send_ipi(i, V_RESCHED);
            }
            return;
        }
    }
}

/// Attesa nel sonno piu' profondo che il processore sa fare; con gli interrupt spenti, come `hlt`.
#[cfg(target_arch = "x86_64")]
pub fn deep_idle() {
    use crate::arch::{cpuid as __cpuid, cpuid_count as __cpuid_count};
    static LINE: AtomicU64 = AtomicU64::new(0);
    let c = __cpuid(1);
    // Il contatore del tempo deve continuare anche nel sonno profondo, e il timer deve stare fuori dal processore.
    let steady = __cpuid(0x8000_0000).eax >= 0x8000_0007 && __cpuid(0x8000_0007).edx & 1 << 8 != 0;
    if c.ecx & 1 << 3 == 0 || is_virtual() || !steady || OWN.load(Ordering::Relaxed) || __cpuid(0).eax < 5 {
        return x86_64::instructions::interrupts::enable_and_hlt();
    }
    let states = __cpuid_count(5, 0).edx;
    let deepest = (1..8).rev().find(|i| states >> (4 * i) & 0xF != 0).unwrap_or(1);
    unsafe {
        core::arch::asm!("monitor", in("rax") &LINE, in("ecx") 0, in("edx") 0, options(nostack));
        core::arch::asm!("sti", "mwait", in("eax") (deepest - 1) << 4, in("ecx") 0, options(nostack));
    }
}

/// Il primo core riceve il timer e lo inoltra a quelli che stanno eseguendo programmi.
pub fn broadcast_tick() {
    let me = this().id;
    for i in 0..NCPU.load(Ordering::Relaxed) {
        let c = cpu(i);
        if c.idle.load(Ordering::Relaxed) {
            c.ticks_idle.fetch_add(1, Ordering::Relaxed);
        } else {
            c.ticks_busy.fetch_add(1, Ordering::Relaxed);
            if i != me && c.active_mm.load(Ordering::Relaxed) != 0 {
                send_ipi(i, V_RESCHED);
            }
        }
    }
}

/// Svuota la TLB di chi sta usando lo spazio `pml4`. Il chiamante possiede il BKL.
pub fn shootdown(pml4: u64) {
    let me = this().id;
    let n = NCPU.load(Ordering::Relaxed);
    if n == 1 {
        return;
    }
    let mut wait = [false; MAX_CPUS];
    for i in 0..n {
        if i != me && cpu(i).active_mm.load(Ordering::Acquire) == pml4 {
            cpu(i).flush.store(true, Ordering::Release);
            wait[i] = true;
            send_ipi(i, V_FLUSH);
        }
    }
    for i in 0..n {
        while wait[i] && cpu(i).flush.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }
}

/// Risponde a una richiesta di svuotamento della TLB (da interrupt o durante l'attesa del BKL).
pub fn ack_flush() {
    let c = this();
    if c.flush.load(Ordering::Acquire) {
        paging::write_cr3(paging::read_cr3());
        c.flush.store(false, Ordering::Release);
    }
}

// ---------------- blocco del kernel ----------------

const NOBODY: usize = usize::MAX;
static OWNER: AtomicUsize = AtomicUsize::new(NOBODY);
static NEXT: AtomicUsize = AtomicUsize::new(0);
static SERVING: AtomicUsize = AtomicUsize::new(0);

pub fn owned() -> bool {
    OWNER.load(Ordering::Relaxed) == this().id
}

/// Siamo in una macchina virtuale? Un core puo' essere fermato dall'host in qualunque momento.
pub(crate) static VIRTUAL: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);
pub fn is_virtual() -> bool {
    VIRTUAL.load(Ordering::Relaxed)
}
/// Da chiamare con un core solo, prima di accendere gli altri.
#[cfg(target_arch = "x86_64")]
pub fn look_host() {
    VIRTUAL.store(crate::arch::cpuid(1).ecx >> 31 != 0, Ordering::Relaxed);
}

/// Prende il blocco del kernel. Interrupt spenti. Su un computer vero a turno, in ordine di arrivo.
/// In una macchina virtuale il primo che passa: se il turno fosse di un core che l'host tiene
/// fermo, tutti gli altri lo aspetterebbero girando a vuoto.
pub fn lock() {
    debug_assert!(!x86_64::instructions::interrupts::are_enabled());
    debug_assert!(!owned());
    if is_virtual() {
        while HELD.load(Ordering::Relaxed) || HELD.swap(true, Ordering::Acquire) {
            ack_flush();
            core::hint::spin_loop();
        }
        OWNER.store(this().id, Ordering::Relaxed);
        return;
    }
    let t = NEXT.fetch_add(1, Ordering::AcqRel);
    while SERVING.load(Ordering::Acquire) != t {
        ack_flush();
        core::hint::spin_loop();
    }
    OWNER.store(this().id, Ordering::Relaxed);
}
pub fn unlock() {
    debug_assert!(owned());
    OWNER.store(NOBODY, Ordering::Relaxed);
    if is_virtual() {
        return HELD.store(false, Ordering::Release);
    }
    SERVING.fetch_add(1, Ordering::Release);
}

/// Esegue `f` con il BKL, dal ciclo principale del kernel (che normalmente non lo possiede).
pub fn with_bkl<T>(f: impl FnOnce() -> T) -> T {
    let on = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable();
    let had = owned();
    if !had {
        lock();
    }
    let r = f();
    if !had {
        unlock();
    }
    if on {
        x86_64::instructions::interrupts::enable();
    }
    r
}

/// Dato protetto dal BKL. `g()` va usato solo possedendolo.
pub struct Bkl<T>(UnsafeCell<T>);
unsafe impl<T> Sync for Bkl<T> {}
unsafe impl<T> Send for Bkl<T> {}
impl<T> Bkl<T> {
    pub const fn new(v: T) -> Self {
        Bkl(UnsafeCell::new(v))
    }
    #[inline]
    #[allow(clippy::mut_from_ref)]
    pub fn g(&self) -> &mut T {
        unsafe { &mut *self.0.get() }
    }
}

// ---------------- avvio dei core ----------------

#[cfg(target_arch = "x86_64")]
unsafe extern "C" fn ap_entry(info: &MpInfo) -> ! {
    let id = info.extra_argument() as usize;
    paging::write_cr3(paging::kernel_pml4());
    gdt::init(id, info.lapic_id);
    crate::interrupts::load();
    lapic_init(false);
    crate::process::enter_idle(id)
}

#[cfg(target_arch = "x86_64")]
pub fn init_bsp() {
    look_host();
    lapic_init(true);
}

/// Avvia gli altri core. Restituisce quanti ne sono attivi in tutto.
#[cfg(target_arch = "x86_64")]
pub fn start_aps(resp: &limine::request::MpRespData) -> usize {
    let bsp = resp.bsp_lapic_id;
    cpu(0).lapic_id = bsp;
    let mut n = 1;
    for c in resp.cpus() {
        if c.lapic_id == bsp || n >= MAX_CPUS {
            continue;
        }
        crate::process::prepare_idle(n);
        cpu(n).lapic_id = c.lapic_id;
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
