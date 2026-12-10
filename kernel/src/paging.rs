//! Paginazione: spazi di indirizzamento separati per ogni processo.
//! La meta' alta (kernel, HHDM) e' condivisa; la meta' bassa appartiene al processo.

use crate::memory::FRAMES;
use x86_64::registers::control::Cr3;
use x86_64::structures::paging::{
    FrameAllocator, Mapper, OffsetPageTable, Page, PageTable, PageTableFlags as F, PhysFrame, Size4KiB,
};
use x86_64::{PhysAddr, VirtAddr};

static mut HHDM: u64 = 0;
static mut KERNEL_PML4: u64 = 0;

pub fn init(hhdm: u64) {
    unsafe {
        HHDM = hhdm;
        KERNEL_PML4 = Cr3::read().0.start_address().as_u64();
    }
}

pub fn hhdm() -> u64 {
    unsafe { HHDM }
}

pub fn kernel_pml4() -> u64 {
    unsafe { KERNEL_PML4 }
}

pub fn phys_to_virt(p: u64) -> *mut u8 {
    (hhdm() + p) as *mut u8
}

struct Frames;

unsafe impl FrameAllocator<Size4KiB> for Frames {
    fn allocate_frame(&mut self) -> Option<PhysFrame<Size4KiB>> {
        let p = FRAMES.lock().alloc()?;
        unsafe { core::ptr::write_bytes(phys_to_virt(p), 0, 4096) };
        Some(PhysFrame::containing_address(PhysAddr::new(p)))
    }
}

pub fn alloc_zeroed_frame() -> Option<u64> {
    Frames.allocate_frame().map(|f| f.start_address().as_u64())
}

pub struct AddressSpace {
    pub pml4: u64,
}

impl AddressSpace {
    /// Nuovo spazio: tabella di primo livello vuota con la meta' alta copiata dal kernel.
    pub fn new() -> Option<Self> {
        let pml4 = alloc_zeroed_frame()?;
        unsafe {
            let src = &*(phys_to_virt(kernel_pml4()) as *const PageTable);
            let dst = &mut *(phys_to_virt(pml4) as *mut PageTable);
            for i in 256..512 {
                dst[i] = src[i].clone();
            }
        }
        Some(AddressSpace { pml4 })
    }

    fn mapper(&self) -> OffsetPageTable<'static> {
        unsafe {
            let t = &mut *(phys_to_virt(self.pml4) as *mut PageTable);
            OffsetPageTable::new(t, VirtAddr::new(hhdm()))
        }
    }

    /// Mappa una pagina utente nuova (azzerata) e restituisce il suo indirizzo fisico.
    pub fn map_user_page(&self, virt: u64, writable: bool) -> Option<u64> {
        let mut m = self.mapper();
        let page: Page<Size4KiB> = Page::containing_address(VirtAddr::new(virt));
        if let Ok(f) = m.translate_page(page) {
            return Some(f.start_address().as_u64());
        }
        let phys = alloc_zeroed_frame()?;
        let mut flags = F::PRESENT | F::USER_ACCESSIBLE;
        if writable {
            flags |= F::WRITABLE;
        }
        let parent = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
        unsafe {
            m.map_to_with_table_flags(page, PhysFrame::containing_address(PhysAddr::new(phys)), flags, parent, &mut Frames)
                .ok()?
                .ignore();
        }
        Some(phys)
    }
}

pub fn switch_to(pml4: u64) {
    let (cur, fl) = Cr3::read();
    if cur.start_address().as_u64() != pml4 {
        unsafe { Cr3::write(PhysFrame::containing_address(PhysAddr::new(pml4)), fl) };
    }
}

/// Regione virtuale del kernel dove vengono mappati i registri dei dispositivi (MMIO).
const MMIO_BASE: u64 = 0xffff_fd00_0000_0000;

/// Mappa `size` byte di registri fisici di un dispositivo, senza cache.
/// Va chiamata prima di creare processi: la meta' alta viene copiata alla creazione.
pub fn map_mmio(phys: u64, size: u64) -> Option<u64> {
    let start = phys & !0xFFF;
    let end = (phys + size + 0xFFF) & !0xFFF;
    let mut m = unsafe {
        let t = &mut *(phys_to_virt(kernel_pml4()) as *mut PageTable);
        OffsetPageTable::new(t, VirtAddr::new(hhdm()))
    };
    let mut p = start;
    while p < end {
        let page: Page<Size4KiB> = Page::containing_address(VirtAddr::new(MMIO_BASE + p));
        if m.translate_page(page).is_err() {
            let flags = F::PRESENT | F::WRITABLE | F::NO_CACHE | F::WRITE_THROUGH | F::NO_EXECUTE;
            unsafe {
                m.map_to_with_table_flags(page, PhysFrame::containing_address(PhysAddr::new(p)), flags, F::PRESENT | F::WRITABLE, &mut Frames)
                    .ok()?
                    .flush();
            }
        }
        p += 4096;
    }
    Some(MMIO_BASE + phys)
}
