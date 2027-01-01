//! ARM64: spegnere e riavviare si chiede al firmware (PSCI).

use core::arch::asm;

fn call(f: u64) {
    // Le tabelle dicono se il firmware si chiama con `hvc` (macchine virtuali) o con `smc`.
    let hvc = crate::acpi::tabella(b"FACP").and_then(|t| t.get(129).copied()).is_none_or(|b| b & 2 != 0);
    unsafe {
        if hvc {
            asm!("hvc #0", inout("x0") f => _, inout("x1") 0u64 => _, inout("x2") 0u64 => _, inout("x3") 0u64 => _, options(nomem, nostack));
        } else {
            asm!("smc #0", inout("x0") f => _, inout("x1") 0u64 => _, inout("x2") 0u64 => _, inout("x3") 0u64 => _, options(nomem, nostack));
        }
    }
}
pub fn off() {
    call(0x8400_0008);
}
pub fn reset() {
    call(0x8400_0009);
}
