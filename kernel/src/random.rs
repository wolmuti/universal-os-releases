//! Numeri casuali: ChaCha20 inizializzato con RDRAND (se c'e'), TSC e orologio.

use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use spin::Mutex;

static RNG: Mutex<Option<ChaCha20Rng>> = Mutex::new(None);

/// ARM64: l'istruzione RNDR, se il processore ce l'ha.
#[cfg(target_arch = "aarch64")]
fn rdrand() -> Option<u64> {
    let f: u64;
    unsafe { core::arch::asm!("mrs {}, id_aa64isar0_el1", out(reg) f, options(nomem, nostack, preserves_flags)) };
    if f >> 60 == 0 {
        return None;
    }
    for _ in 0..10 {
        let (v, z): (u64, u64);
        // RNDR = S3_3_C2_C4_0; Z a uno dice che il numero non e' arrivato.
        unsafe { core::arch::asm!("mrs {v}, s3_3_c2_c4_0", "cset {z}, eq", v = out(reg) v, z = out(reg) z, options(nomem, nostack)) };
        if z == 0 {
            return Some(v);
        }
    }
    None
}

#[cfg(target_arch = "x86_64")]
fn rdrand() -> Option<u64> {
    let c = crate::arch::cpuid(1);
    if c.ecx & (1 << 30) == 0 {
        return None;
    }
    for _ in 0..10 {
        let mut v: u64 = 0;
        let ok: u8;
        unsafe { core::arch::asm!("rdrand {v}", "setc {ok}", v = inout(reg) v, ok = out(reg_byte) ok) };
        if ok == 1 {
            return Some(v);
        }
    }
    None
}

fn tsc() -> u64 {
    crate::arch::rdtsc()
}

fn seed() -> [u8; 32] {
    let t = crate::rtc::now();
    let mut s = [0u8; 32];
    let parts = [
        rdrand().unwrap_or(0x9E37_79B9_7F4A_7C15) ^ tsc(),
        rdrand().unwrap_or(0) ^ tsc().rotate_left(17),
        crate::interrupts::uptime_ms() ^ ((t.second as u64) << 8 | (t.minute as u64) << 16 | (t.hour as u64) << 24 | (t.day as u64) << 32 | (t.year as u64) << 40),
        tsc().rotate_left(41) ^ rdrand().unwrap_or(0x1234_5678),
    ];
    for (i, p) in parts.iter().enumerate() {
        s[i * 8..i * 8 + 8].copy_from_slice(&p.to_le_bytes());
    }
    s
}

pub fn u64() -> u64 {
    let mut g = RNG.lock();
    let r = g.get_or_insert_with(|| ChaCha20Rng::from_seed(seed()));
    r.next_u64() ^ tsc()
}

/// Un generatore nuovo e indipendente (per esempio per una sessione TLS).
pub fn rng() -> ChaCha20Rng {
    let mut s = seed();
    let extra = u64().to_le_bytes();
    for i in 0..8 {
        s[i] ^= extra[i];
    }
    ChaCha20Rng::from_seed(s)
}

pub fn fill(b: &mut [u8]) {
    let mut g = RNG.lock();
    g.get_or_insert_with(|| ChaCha20Rng::from_seed(seed())).fill_bytes(b);
}

fn custom(b: &mut [u8]) -> Result<(), getrandom::Error> {
    fill(b);
    Ok(())
}
getrandom::register_custom_getrandom!(custom);
