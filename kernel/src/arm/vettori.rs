//! ARM64: ingresso nel nucleo (eccezioni, interrupt, chiamate di sistema), cambio di thread e registri in virgola mobile.

use core::arch::{asm, global_asm};

// I registri vengono salvati sullo stack del nucleo nell'ordine di `process::Regs` (304 byte).
global_asm!(
    ".macro osu_vett tipo",
    ".balign 0x80",
    "sub sp, sp, #304",
    "stp x0, x1, [sp]",
    "mov x0, #\\tipo",
    "b osu_trap",
    ".endm",
    ".balign 0x800",
    ".global osu_vettori",
    "osu_vettori:",
    // Dal nucleo con lo stack dei programmi: non capita.
    "osu_vett 5", "osu_vett 5", "osu_vett 5", "osu_vett 5",
    // Dal nucleo: eccezione, interrupt, FIQ, errore.
    "osu_vett 0", "osu_vett 1", "osu_vett 4", "osu_vett 4",
    // Da un programma a 64 bit.
    "osu_vett 2", "osu_vett 3", "osu_vett 4", "osu_vett 4",
    // Da un programma a 32 bit: non previsti.
    "osu_vett 5", "osu_vett 5", "osu_vett 5", "osu_vett 5",
    ".balign 0x80",
    "osu_trap:",
    "stp x2, x3, [sp, #16]", "stp x4, x5, [sp, #32]", "stp x6, x7, [sp, #48]", "stp x8, x9, [sp, #64]",
    "stp x10, x11, [sp, #80]", "stp x12, x13, [sp, #96]", "stp x14, x15, [sp, #112]", "stp x16, x17, [sp, #128]",
    "stp x18, x19, [sp, #144]", "stp x20, x21, [sp, #160]", "stp x22, x23, [sp, #176]", "stp x24, x25, [sp, #192]",
    "stp x26, x27, [sp, #208]", "stp x28, x29, [sp, #224]",
    "mrs x1, sp_el0",
    "stp x30, x1, [sp, #240]",
    "mrs x1, elr_el1",
    "mrs x2, spsr_el1",
    "stp x1, x2, [sp, #256]",
    "stp x0, xzr, [sp, #272]",
    "stp xzr, xzr, [sp, #288]",
    "mov x29, #0",
    "mov x0, sp",
    "bl {trap}",
    ".global osu_trap_return",
    "osu_trap_return:",
    "ldp x1, x2, [sp, #256]",
    "msr elr_el1, x1",
    "msr spsr_el1, x2",
    "ldp x30, x1, [sp, #240]",
    "msr sp_el0, x1",
    "ldp x0, x1, [sp]", "ldp x2, x3, [sp, #16]", "ldp x4, x5, [sp, #32]", "ldp x6, x7, [sp, #48]", "ldp x8, x9, [sp, #64]",
    "ldp x10, x11, [sp, #80]", "ldp x12, x13, [sp, #96]", "ldp x14, x15, [sp, #112]", "ldp x16, x17, [sp, #128]",
    "ldp x18, x19, [sp, #144]", "ldp x20, x21, [sp, #160]", "ldp x22, x23, [sp, #176]", "ldp x24, x25, [sp, #192]",
    "ldp x26, x27, [sp, #208]", "ldp x28, x29, [sp, #224]",
    "add sp, sp, #304",
    ".global osu_eret",
    "osu_eret:",
    "eret",

    // switch_stack(salva: *mut u64, a: u64): mette da parte i registri che il chiamante si aspetta intatti.
    ".global osu_switch_stack",
    "osu_switch_stack:",
    "sub sp, sp, #96",
    "stp x19, x20, [sp]", "stp x21, x22, [sp, #16]", "stp x23, x24, [sp, #32]", "stp x25, x26, [sp, #48]",
    "stp x27, x28, [sp, #64]", "stp x29, x30, [sp, #80]",
    "mov x9, sp",
    "str x9, [x0]",
    "mov sp, x1",
    "ldp x19, x20, [sp]", "ldp x21, x22, [sp, #16]", "ldp x23, x24, [sp, #32]", "ldp x25, x26, [sp, #48]",
    "ldp x27, x28, [sp, #64]", "ldp x29, x30, [sp, #80]",
    "add sp, sp, #96",
    "ret",
    // Primo avvio di un thread del nucleo: la funzione e' in x19.
    ".global osu_kthread_start",
    "osu_kthread_start:",
    "bl {after}",
    "blr x19",
    "brk #1",
    // Primo ritorno a un programma: sullo stack ci sono gia' i registri.
    ".global osu_user_start",
    "osu_user_start:",
    "bl {after}",
    "mov x0, sp",
    "bl {exit}",
    "b osu_trap_return",

    // Registri in virgola mobile dei programmi (il nucleo non li usa mai): 32 da 128 bit, stato e controllo.
    ".arch_extension fp",
    ".arch_extension simd",
    ".global osu_fpu_salva",
    "osu_fpu_salva:",
    "stp q0, q1, [x0]", "stp q2, q3, [x0, #32]", "stp q4, q5, [x0, #64]", "stp q6, q7, [x0, #96]",
    "stp q8, q9, [x0, #128]", "stp q10, q11, [x0, #160]", "stp q12, q13, [x0, #192]", "stp q14, q15, [x0, #224]",
    "stp q16, q17, [x0, #256]", "stp q18, q19, [x0, #288]", "stp q20, q21, [x0, #320]", "stp q22, q23, [x0, #352]",
    "stp q24, q25, [x0, #384]", "stp q26, q27, [x0, #416]", "stp q28, q29, [x0, #448]", "stp q30, q31, [x0, #480]",
    "mrs x1, fpsr", "str w1, [x0, #512]",
    "mrs x1, fpcr", "str w1, [x0, #516]",
    "ret",
    ".global osu_fpu_carica",
    "osu_fpu_carica:",
    "ldp q0, q1, [x0]", "ldp q2, q3, [x0, #32]", "ldp q4, q5, [x0, #64]", "ldp q6, q7, [x0, #96]",
    "ldp q8, q9, [x0, #128]", "ldp q10, q11, [x0, #160]", "ldp q12, q13, [x0, #192]", "ldp q14, q15, [x0, #224]",
    "ldp q16, q17, [x0, #256]", "ldp q18, q19, [x0, #288]", "ldp q20, q21, [x0, #320]", "ldp q22, q23, [x0, #352]",
    "ldp q24, q25, [x0, #384]", "ldp q26, q27, [x0, #416]", "ldp q28, q29, [x0, #448]", "ldp q30, q31, [x0, #480]",
    "ldr w1, [x0, #512]", "msr fpsr, x1",
    "ldr w1, [x0, #516]", "msr fpcr, x1",
    "ret",
    trap = sym crate::process::trap_rust,
    after = sym crate::process::after_switch,
    exit = sym crate::process::user_exit,
);

unsafe extern "C" {
    static osu_vettori: u8;
    pub static osu_eret: u8;
    pub fn osu_switch_stack(save: *mut u64, to: u64);
    pub fn osu_kthread_start();
    pub fn osu_user_start();
    pub fn osu_fpu_salva(p: *mut u8);
    pub fn osu_fpu_carica(p: *const u8);
}

/// Dice al core dove entrare per eccezioni e interrupt.
pub fn load() {
    unsafe { asm!("msr vbar_el1, {}", "isb", in(reg) &raw const osu_vettori as u64, options(nomem, nostack, preserves_flags)) };
}

pub fn esr() -> u64 {
    let v: u64;
    unsafe { asm!("mrs {}, esr_el1", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}
pub fn far() -> u64 {
    let v: u64;
    unsafe { asm!("mrs {}, far_el1", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}
pub fn tls() -> u64 {
    let v: u64;
    unsafe { asm!("mrs {}, tpidr_el0", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}
pub fn set_tls(v: u64) {
    unsafe { asm!("msr tpidr_el0, {}", in(reg) v, options(nomem, nostack, preserves_flags)) };
}
