//! Le poche cose del processore che servono in giro per il nucleo, uguali per Intel/AMD e ARM64.

#[cfg(target_arch = "x86_64")]
pub use core::arch::x86_64::CpuidResult;
/// Su ARM64 non c'e' CPUID: tutte le risposte sono zero, cioe' "questa funzione non c'e'".
#[cfg(target_arch = "aarch64")]
#[derive(Clone, Copy, Default, Debug)]
pub struct CpuidResult {
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

#[cfg(target_arch = "x86_64")]
#[inline]
pub fn cpuid(leaf: u32) -> CpuidResult {
    core::arch::x86_64::__cpuid(leaf)
}
#[cfg(target_arch = "x86_64")]
#[inline]
pub fn cpuid_count(leaf: u32, sub: u32) -> CpuidResult {
    core::arch::x86_64::__cpuid_count(leaf, sub)
}
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn cpuid(_leaf: u32) -> CpuidResult {
    CpuidResult::default()
}
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn cpuid_count(_leaf: u32, _sub: u32) -> CpuidResult {
    CpuidResult::default()
}

/// Il contatore del processore: cresce sempre, alla frequenza che misura time.rs.
#[cfg(target_arch = "x86_64")]
#[inline]
pub fn rdtsc() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn rdtsc() -> u64 {
    let v: u64;
    unsafe { core::arch::asm!("mrs {}, cntvct_el0", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}

/// Le capacita' del processore che i programmi leggono all'avvio (AT_HWCAP).
#[cfg(target_arch = "x86_64")]
pub fn hwcap() -> u64 {
    cpuid(1).edx as u64
}
/// Virgola mobile e NEON sempre; cifratura, CRC e operazioni atomiche se il processore le dichiara.
#[cfg(target_arch = "aarch64")]
pub fn hwcap() -> u64 {
    let i: u64;
    unsafe { core::arch::asm!("mrs {}, id_aa64isar0_el1", out(reg) i, options(nomem, nostack, preserves_flags)) };
    let f = |s: u32| i >> s & 0xF;
    let mut h = 3;
    if f(4) >= 1 { h |= 1 << 3 }
    if f(4) >= 2 { h |= 1 << 4 }
    if f(8) >= 1 { h |= 1 << 5 }
    if f(12) >= 1 { h |= 1 << 6 }
    if f(16) >= 1 { h |= 1 << 7 }
    if f(20) >= 2 { h |= 1 << 8 }
    h
}
