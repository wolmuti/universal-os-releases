//! Tabelle delle pagine. La meta' alta (kernel) e' condivisa da tutti gli spazi di
//! indirizzamento; la meta' bassa appartiene al processo.

use crate::memory;
use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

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
pub const ADDR: u64 = 0x000F_FFFF_FFFF_F000;

static HHDM: AtomicU64 = AtomicU64::new(0);
static KERNEL_PML4: AtomicU64 = AtomicU64::new(0);

/// Regioni virtuali del kernel, una voce di primo livello ciascuna.
const MMIO_BASE: u64 = 0xffff_fd00_0000_0000;
const VMALLOC_BASE: u64 = 0xffff_fe00_0000_0000;
const VMALLOC_END: u64 = 0xffff_fe80_0000_0000;
static VNEXT: AtomicU64 = AtomicU64::new(VMALLOC_BASE);

pub fn read_cr3() -> u64 {
    let v: u64;
    unsafe { asm!("mov {}, cr3", out(reg) v, options(nostack, preserves_flags)) };
    v
}
pub fn write_cr3(v: u64) {
    unsafe { asm!("mov cr3, {}", in(reg) v, options(nostack, preserves_flags)) };
}
pub fn invlpg(a: u64) {
    unsafe { asm!("invlpg [{}]", in(reg) a, options(nostack, preserves_flags)) };
}

/// Da chiamare prima di qualunque uso dell'heap.
pub fn set_hhdm(h: u64) {
    HHDM.store(h, Ordering::Relaxed);
}

pub fn init() {
    let pml4 = read_cr3() & ADDR;
    KERNEL_PML4.store(pml4, Ordering::Relaxed);
    // Le voci di primo livello delle regioni dinamiche esistono da subito, cosi' ogni
    // spazio di indirizzamento le eredita e vede tutte le mappature future.
    for base in [MMIO_BASE, VMALLOC_BASE] {
        let e = unsafe { &mut *table(pml4).add(index(base, 3)) };
        if *e & P == 0 {
            *e = memory::alloc_zeroed().expect("memoria") | P | W;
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
            *e = memory::alloc_zeroed()? | P | W | if user { U } else { 0 };
        } else if *e & 0x80 != 0 {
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
            invlpg(MMIO_BASE + p);
        }
        p += 4096;
    }
    Some(MMIO_BASE + phys)
}

/// Una pagina di codice fornita dall'ospite (chiamate a Hyper-V).
pub fn map_code(phys: u64) -> Option<u64> {
    *pte(kernel_pml4(), MMIO_BASE + phys, true, false)? = phys | P;
    invlpg(MMIO_BASE + phys);
    Some(MMIO_BASE + phys)
}

/// Memoria di una scheda video: scritture raggruppate (voce 5 della tabella PAT di Limine).
pub fn map_video(phys: u64, size: u64) -> Option<u64> {
    let mut p = phys & !0xFFF;
    while p < phys + size {
        *pte(kernel_pml4(), MMIO_BASE + p, true, false)? = p | P | W | PWT | 1 << 7 | NX;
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
            *pte(kernel_pml4(), base + i * 4096, true, false)? = f | P | W | NX;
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
            *pte(kernel_pml4(), base + i as u64 * 4096, true, false)? = f | P | W | NX;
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
