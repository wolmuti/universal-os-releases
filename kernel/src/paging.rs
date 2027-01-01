//! Tabelle delle pagine. La meta' alta (kernel) e' condivisa da tutti gli spazi di
//! indirizzamento; la meta' bassa appartiene al processo.

use crate::memory;
use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

#[cfg(target_arch = "x86_64")]
mod bit {
    pub const P: u64 = 1;
    pub const W: u64 = 2;
    pub const U: u64 = 4;
    pub const PWT: u64 = 8;
    pub const PCD: u64 = 16;
    pub const ACCESSED: u64 = 32;
    pub const DIRTY: u64 = 64;
    pub const NX: u64 = 1 << 63;
    /// Bit libero per il software: la pagina non ha contatore (memoria di dispositivo).
    pub const DEV: u64 = 1 << 9;
    /// Voce che porta a un'altra tabella.
    pub const TBL: u64 = P | W;
    /// Scritture raggruppate per la memoria video (voce 5 della tabella PAT di Limine).
    pub const VIDEO: u64 = PWT | 1 << 7;
}
/// ARM64: i permessi stanno in bit liberi per il software, con lo stesso significato dei PC; `fix` ne ricava
/// quelli che legge il processore (li' la scrittura e' al contrario: un bit dice "sola lettura").
#[cfg(target_arch = "aarch64")]
mod bit {
    pub const P: u64 = 1;
    pub const U: u64 = 1 << 6;
    pub const ACCESSED: u64 = 1 << 10;
    pub const W: u64 = 1 << 55;
    pub const NX: u64 = 1 << 56;
    pub const DIRTY: u64 = 1 << 57;
    pub const DEV: u64 = 1 << 58;
    pub const PCD: u64 = 1 << 59;
    pub const PWT: u64 = 1 << 60;
    pub const TBL: u64 = 3;
    pub const VIDEO: u64 = PWT;
}
pub use bit::*;
pub const ADDR: u64 = 0x000F_FFFF_FFFF_F000;

static HHDM: AtomicU64 = AtomicU64::new(0);
static KERNEL_PML4: AtomicU64 = AtomicU64::new(0);

/// Regioni virtuali del kernel, una voce di primo livello ciascuna.
const MMIO_BASE: u64 = 0xffff_fd00_0000_0000;
const VMALLOC_BASE: u64 = 0xffff_fe00_0000_0000;
const VMALLOC_END: u64 = 0xffff_fe80_0000_0000;
static VNEXT: AtomicU64 = AtomicU64::new(VMALLOC_BASE);

#[cfg(target_arch = "x86_64")]
pub fn read_cr3() -> u64 {
    let v: u64;
    unsafe { asm!("mov {}, cr3", out(reg) v, options(nostack, preserves_flags)) };
    v
}
#[cfg(target_arch = "x86_64")]
pub fn write_cr3(v: u64) {
    unsafe { asm!("mov cr3, {}", in(reg) v, options(nostack, preserves_flags)) };
}
#[cfg(target_arch = "x86_64")]
pub fn invlpg(a: u64) {
    unsafe { asm!("invlpg [{}]", in(reg) a, options(nostack, preserves_flags)) };
}
/// Nei PC non c'e' niente da ricavare.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn fix(_e: &mut u64) {}
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn big(e: u64) -> bool {
    e & 0x80 != 0
}

// ---------------- ARM64 ----------------
// La meta' alta (nucleo) ha la sua tabella in TTBR1 e non cambia mai; quella del programma sta in TTBR0.
// "cr3" qui e' TTBR0; lo spazio del nucleo, visto da li', e' una tabella vuota.

/// Tabella vuota per la meta' bassa quando non gira nessun programma.
#[cfg(target_arch = "aarch64")]
static EMPTY: AtomicU64 = AtomicU64::new(0);
/// Posizioni nella tabella MAIR: memoria normale, scritture raggruppate, registri di dispositivi.
#[cfg(target_arch = "aarch64")]
static ATTR: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

#[cfg(target_arch = "aarch64")]
pub fn read_cr3() -> u64 {
    let v: u64;
    unsafe { asm!("mrs {}, ttbr0_el1", out(reg) v, options(nomem, nostack, preserves_flags)) };
    if v & ADDR == EMPTY.load(Ordering::Relaxed) { kernel_pml4() } else { v & ADDR }
}
#[cfg(target_arch = "aarch64")]
pub fn write_cr3(v: u64) {
    let t = if v & ADDR == kernel_pml4() { EMPTY.load(Ordering::Relaxed) } else { v & ADDR };
    unsafe { asm!("msr ttbr0_el1, {}", "isb", "tlbi vmalle1", "dsb nsh", "isb", in(reg) t, options(nostack, preserves_flags)) };
}
/// Toglie l'indirizzo dalla memoria delle traduzioni di tutti i core.
#[cfg(target_arch = "aarch64")]
pub fn invlpg(a: u64) {
    unsafe { asm!("tlbi vaae1is, {}", "dsb ish", "isb", in(reg) (a >> 12) & 0xFFF_FFFF_FFFF, options(nostack, preserves_flags)) };
}
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn big(e: u64) -> bool {
    e & 2 == 0
}
/// Ricava dai permessi i bit che legge il processore. Da chiamare dopo ogni scrittura di una voce di pagina.
#[cfg(target_arch = "aarch64")]
pub fn fix(e: &mut u64) {
    const HW: u64 = 0xF9E | 3 << 53;
    let v = *e & !HW;
    if v & P == 0 {
        *e = v;
        return;
    }
    let kind = if v & PCD != 0 { 2 } else if v & PWT != 0 { 1 } else { 0 };
    let mut h = v | 2 | ACCESSED | ATTR[kind].load(Ordering::Relaxed) << 2;
    if kind == 0 {
        h |= 3 << 8; // condivisa fra i core
    }
    if v & W == 0 {
        h |= 1 << 7;
    }
    if v & U != 0 {
        // Il nucleo non esegue mai le pagine dei programmi.
        h |= 1 << 11 | 1 << 53 | if v & NX != 0 { 1 << 54 } else { 0 };
        if v & NX == 0 && v & DEV == 0 {
            // Codice appena scritto: il processore deve rileggerlo (cache delle istruzioni separata da quella dei dati).
            let p = phys_to_virt(v & ADDR) as u64;
            unsafe {
                let mut a = p;
                while a < p + 4096 {
                    asm!("dc cvau, {}", in(reg) a, options(nostack, preserves_flags));
                    a += 16;
                }
                asm!("dsb ish", "ic ialluis", "dsb ish", "isb", options(nostack, preserves_flags));
            }
        }
    } else {
        h |= 1 << 54 | if v & NX != 0 { 1 << 53 } else { 0 };
    }
    *e = h;
}
#[cfg(target_arch = "aarch64")]
fn arm_init() -> u64 {
    let (t1, mut mair): (u64, u64);
    unsafe {
        asm!("mrs {}, ttbr1_el1", out(reg) t1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, mair_el1", out(reg) mair, options(nomem, nostack, preserves_flags));
    }
    // La memoria normale usa la voce che Limine ha gia' preparato; le nostre due stanno in fondo.
    let normal = (0..8).find(|i| mair >> (8 * i) & 0xFF == 0xFF).unwrap_or(0);
    mair = mair & !(0xFFFF << 48) | 0x44 << 48;
    unsafe { asm!("msr mair_el1, {}", "isb", in(reg) mair, options(nomem, nostack, preserves_flags)) };
    ATTR[0].store(normal, Ordering::Relaxed);
    ATTR[1].store(6, Ordering::Relaxed);
    ATTR[2].store(7, Ordering::Relaxed);
    t1 & ADDR
}
/// Dopo che il nucleo ha la sua tabella: la meta' bassa lasciata dal caricatore non serve piu'.
#[cfg(target_arch = "aarch64")]
fn arm_low() {
    EMPTY.store(memory::alloc_zeroed().expect("memoria"), Ordering::Relaxed);
    write_cr3(kernel_pml4());
    crate::arm::porte::presto();
}

/// Da chiamare prima di qualunque uso dell'heap.
pub fn set_hhdm(h: u64) {
    HHDM.store(h, Ordering::Relaxed);
}

pub fn init() {
    #[cfg(target_arch = "x86_64")]
    let pml4 = read_cr3() & ADDR;
    #[cfg(target_arch = "aarch64")]
    let pml4 = arm_init();
    KERNEL_PML4.store(pml4, Ordering::Relaxed);
    #[cfg(target_arch = "aarch64")]
    arm_low();
    // Le voci di primo livello delle regioni dinamiche esistono da subito, cosi' ogni
    // spazio di indirizzamento le eredita e vede tutte le mappature future.
    for base in [MMIO_BASE, VMALLOC_BASE] {
        let e = unsafe { &mut *table(pml4).add(index(base, 3)) };
        if *e & P == 0 {
            *e = memory::alloc_zeroed().expect("memoria") | TBL;
        }
    }
}

#[inline]
pub fn hhdm() -> u64 {
    HHDM.load(Ordering::Relaxed)
}
pub fn kernel_pml4() -> u64 {
    KERNEL_PML4.load(Ordering::Relaxed)
}
#[inline]
pub fn phys_to_virt(p: u64) -> *mut u8 {
    (hhdm() + p) as *mut u8
}
#[inline]
fn table(p: u64) -> *mut u64 {
    phys_to_virt(p) as *mut u64
}
#[inline]
fn index(a: u64, level: u32) -> usize {
    (a >> (12 + 9 * level)) as usize & 511
}

/// Voce della tabella per un indirizzo (pagine da 4 KiB); `create` aggiunge i livelli mancanti.
pub fn pte(pml4: u64, a: u64, create: bool, user: bool) -> Option<&'static mut u64> {
    let mut t = pml4;
    for level in (1..4).rev() {
        let e = unsafe { &mut *table(t).add(index(a, level)) };
        if *e & P == 0 {
            if !create {
                return None;
            }
            *e = memory::alloc_zeroed()? | TBL | if user { U } else { 0 };
        } else if big(*e) {
            return None; // pagina grande (solo nel kernel)
        }
        t = *e & ADDR;
    }
    Some(unsafe { &mut *table(t).add(index(a, 0)) })
}

pub fn new_space() -> Option<u64> {
    let p = memory::alloc_zeroed()?;
    unsafe { core::ptr::copy_nonoverlapping(table(kernel_pml4()).add(256), table(p).add(256), 256) };
    Some(p)
}

/// Libera le tabelle (non le pagine) della meta' bassa e la radice.
pub fn free_space(pml4: u64) {
    fn walk(t: u64, level: u32) {
        if level > 0 {
            for i in 0..512 {
                let e = unsafe { *table(t).add(i) };
                if e & P != 0 {
                    walk(e & ADDR, level - 1);
                }
            }
        }
        memory::decref(t);
    }
    for i in 0..256 {
        let e = unsafe { *table(pml4).add(i) };
        if e & P != 0 {
            walk(e & ADDR, 2);
        }
    }
    memory::decref(pml4);
}

/// Mappa registri di un dispositivo, senza cache.
pub fn map_mmio(phys: u64, size: u64) -> Option<u64> {
    let mut p = phys & !0xFFF;
    let end = (phys + size + 0xFFF) & !0xFFF;
    while p < end {
        let e = pte(kernel_pml4(), MMIO_BASE + p, true, false)?;
        if *e & P == 0 {
            *e = p | P | W | PCD | PWT | NX;
            fix(e);
            invlpg(MMIO_BASE + p);
        }
        p += 4096;
    }
    Some(MMIO_BASE + phys)
}

/// Memoria normale che sta fuori dalla mappa diretta (tabelle del firmware), in sola lettura.
#[cfg(target_arch = "aarch64")]
pub fn map_ram(phys: u64, size: u64) -> Option<u64> {
    const RAM_BASE: u64 = 0xffff_fc00_0000_0000;
    let mut p = phys & !0xFFF;
    let end = (phys + size + 0xFFF) & !0xFFF;
    while p < end {
        let e = pte(kernel_pml4(), RAM_BASE + p, true, false)?;
        if *e & P == 0 {
            *e = p | P | NX;
            fix(e);
        }
        p += 4096;
    }
    Some(RAM_BASE + phys)
}

/// Una pagina di codice fornita dall'ospite (chiamate a Hyper-V).
pub fn map_code(phys: u64) -> Option<u64> {
    let e = pte(kernel_pml4(), MMIO_BASE + phys, true, false)?;
    *e = phys | P;
    fix(e);
    invlpg(MMIO_BASE + phys);
    Some(MMIO_BASE + phys)
}

/// Memoria di una scheda video: scritture raggruppate (voce 5 della tabella PAT di Limine).
pub fn map_video(phys: u64, size: u64) -> Option<u64> {
    let mut p = phys & !0xFFF;
    while p < phys + size {
        let e = pte(kernel_pml4(), MMIO_BASE + p, true, false)?;
        *e = p | P | W | VIDEO | NX;
        fix(e);
        invlpg(MMIO_BASE + p);
        p += 4096;
    }
    Some(MMIO_BASE + phys)
}

static VLOCK: spin::Mutex<()> = spin::Mutex::new(());

/// Memoria virtualmente contigua per allocazioni grandi. Gli indirizzi non vengono
/// riusati: cosi' non serve avvisare gli altri core quando si libera.
pub fn vmalloc(size: usize) -> Option<u64> {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let _g = VLOCK.lock();
        let n = (size as u64).div_ceil(4096);
        if memory::free_pages() < n + 64 {
            return None;
        }
        let base = VNEXT.fetch_add((n + 1) * 4096, Ordering::Relaxed);
        if base + n * 4096 > VMALLOC_END {
            return None;
        }
        for i in 0..n {
            let f = memory::alloc_frame()?;
            let e = pte(kernel_pml4(), base + i * 4096, true, false)?;
            *e = f | P | W | NX;
            fix(e);
        }
        Some(base)
    })
}

/// Rende contigue nello spazio del kernel delle pagine gia' esistenti (che restano di chi le ha).
pub fn vmap(pages: &[u64]) -> Option<u64> {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let _g = VLOCK.lock();
        let base = VNEXT.fetch_add((pages.len() as u64 + 1) * 4096, Ordering::Relaxed);
        for (i, f) in pages.iter().enumerate() {
            let e = pte(kernel_pml4(), base + i as u64 * 4096, true, false)?;
            *e = f | P | W | NX;
            fix(e);
        }
        Some(base)
    })
}

pub fn vfree(base: u64, size: usize) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let _g = VLOCK.lock();
        for i in 0..(size as u64).div_ceil(4096) {
            if let Some(e) = pte(kernel_pml4(), base + i * 4096, false, false) {
                let f = *e & ADDR;
                *e = 0;
                invlpg(base + i * 4096);
                memory::decref(f);
            }
        }
    })
}
