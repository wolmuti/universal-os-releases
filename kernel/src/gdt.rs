//! GDT e TSS: segmenti kernel e utente a 64 bit, stack per il double fault
//! e stack del kernel usato quando un processo utente viene interrotto.

use spin::Lazy;
use x86_64::VirtAddr;
use x86_64::instructions::segmentation::{CS, DS, ES, SS, Segment};
use x86_64::instructions::tables::load_tss;
use x86_64::structures::gdt::{Descriptor, GlobalDescriptorTable, SegmentSelector};
use x86_64::structures::tss::TaskStateSegment;

pub const DOUBLE_FAULT_IST: u16 = 0;
const STACK_SIZE: usize = 4096 * 5;
static mut DF_STACK: [u8; STACK_SIZE] = [0; STACK_SIZE];

static mut TSS: TaskStateSegment = TaskStateSegment::new();

pub struct Selectors {
    pub kernel_code: SegmentSelector,
    pub kernel_data: SegmentSelector,
    pub user_data: SegmentSelector,
    pub user_code: SegmentSelector,
    tss: SegmentSelector,
}

static GDT: Lazy<(GlobalDescriptorTable, Selectors)> = Lazy::new(|| {
    unsafe {
        let tss = &mut *(&raw mut TSS);
        tss.interrupt_stack_table[DOUBLE_FAULT_IST as usize] =
            VirtAddr::from_ptr(&raw const DF_STACK) + STACK_SIZE as u64;
    }
    let mut gdt = GlobalDescriptorTable::new();
    // Ordine compatibile con syscall/sysret: kernel code, kernel data, user data, user code.
    let kernel_code = gdt.append(Descriptor::kernel_code_segment());
    let kernel_data = gdt.append(Descriptor::kernel_data_segment());
    let user_data = gdt.append(Descriptor::user_data_segment());
    let user_code = gdt.append(Descriptor::user_code_segment());
    let tss = gdt.append(Descriptor::tss_segment(unsafe { &*(&raw const TSS) }));
    (gdt, Selectors { kernel_code, kernel_data, user_data, user_code, tss })
});

pub fn selectors() -> &'static Selectors {
    &GDT.1
}

/// Imposta lo stack del kernel su cui la CPU salta quando un processo in ring 3 viene interrotto.
pub fn set_kernel_stack(top: u64) {
    unsafe {
        (*(&raw mut TSS)).privilege_stack_table[0] = VirtAddr::new(top);
    }
}

pub fn init() {
    GDT.0.load();
    unsafe {
        CS::set_reg(GDT.1.kernel_code);
        DS::set_reg(GDT.1.kernel_data);
        ES::set_reg(GDT.1.kernel_data);
        SS::set_reg(GDT.1.kernel_data);
        load_tss(GDT.1.tss);
    }
}
