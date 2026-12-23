//! Tempo: orologio monotono dal contatore della CPU (TSC) e ora reale dall'RTC.

use core::sync::atomic::{AtomicU64, Ordering};
use x86_64::instructions::port::Port;

static BASE: AtomicU64 = AtomicU64::new(0);
/// Nanosecondi per tick del TSC, in virgola fissa 32.32.
static SCALE: AtomicU64 = AtomicU64::new(1 << 32);
static LAST: AtomicU64 = AtomicU64::new(0);
/// Ora Unix (ns) corrispondente a mono = 0.
static EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn tsc() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Misura la frequenza del TSC con il canale 2 del PIT (50 ms).
pub fn init() {
    let mut best = u64::MAX;
    for _ in 0..3 {
        unsafe {
            let mut gate = Port::<u8>::new(0x61);
            let g = gate.read() & !0x02 | 0x01;
            gate.write(g & !1);
            Port::<u8>::new(0x43).write(0xB0);
            let n: u16 = 23864; // 20 ms
            Port::<u8>::new(0x42).write(n as u8);
            Port::<u8>::new(0x42).write((n >> 8) as u8);
            gate.write(g);
            let t0 = tsc();
            let mut spin = 0u64;
            while gate.read() & 0x20 == 0 && spin < 5_000_000 {
                spin += 1;
            }
            best = best.min(tsc() - t0);
        }
    }
    let ns = 23864u128 * 1_000_000_000 / 1_193_182;
    SCALE.store(((ns << 32) / best.max(1) as u128) as u64, Ordering::Relaxed);
    BASE.store(tsc(), Ordering::Relaxed);
    let t = crate::rtc::now();
    EPOCH.store(unix(&t) * 1_000_000_000, Ordering::Relaxed);
}

pub fn mhz() -> u64 {
    (1000u128 << 32).checked_div(SCALE.load(Ordering::Relaxed) as u128).unwrap_or(0) as u64
}

pub fn mono_ns() -> u64 {
    let d = tsc().wrapping_sub(BASE.load(Ordering::Relaxed));
    let v = if d >> 63 != 0 { 0 } else { ((d as u128 * SCALE.load(Ordering::Relaxed) as u128) >> 32) as u64 };
    // I core possono avere TSC leggermente diversi: il tempo non torna mai indietro.
    LAST.fetch_max(v, Ordering::Relaxed).max(v)
}

/// Dal timer del primo core: se il contatore e' tornato indietro (macchina virtuale sospesa,
/// spostata o ripristinata) riallinea l'orologio, che altrimenti resterebbe fermo.
pub fn check() {
    let d = tsc().wrapping_sub(BASE.load(Ordering::Relaxed)) as i64;
    let scale = SCALE.load(Ordering::Relaxed) as i128;
    let v = (d as i128 * scale) >> 32;
    let behind = LAST.load(Ordering::Relaxed) as i128 - v;
    if behind > 50_000_000 {
        BASE.fetch_sub(((behind << 32) / scale) as u64, Ordering::Relaxed);
    }
}

/// Fuso orario: l'RTC delle macchine virtuali puo' essere locale o UTC. Qui e' trattato come
/// ora locale per il desktop; per i programmi vale come UTC piu' lo scarto configurato.
pub static TZ_OFFSET_S: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);

pub fn real_ns() -> u64 {
    (EPOCH.load(Ordering::Relaxed) as i64 - TZ_OFFSET_S.load(Ordering::Relaxed) * 1_000_000_000) as u64 + mono_ns()
}
pub fn real_s() -> u64 {
    real_ns() / 1_000_000_000
}

pub fn unix(t: &crate::rtc::DateTime) -> u64 {
    let (y, m) = if t.month <= 2 { (t.year as i64 - 1, t.month as i64 + 9) } else { (t.year as i64, t.month as i64 - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + t.day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    (days * 86400 + t.hour as i64 * 3600 + t.minute as i64 * 60 + t.second as i64).max(0) as u64
}

/// Data e ora da secondi Unix.
pub fn civil(s: u64) -> crate::rtc::DateTime {
    let z = (s / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let r = s % 86400;
    crate::rtc::DateTime {
        year: (yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as u16,
        month,
        day,
        hour: (r / 3600) as u8,
        minute: (r / 60 % 60) as u8,
        second: (r % 60) as u8,
    }
}
