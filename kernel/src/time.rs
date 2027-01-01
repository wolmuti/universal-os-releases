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
    crate::arch::rdtsc()
}

/// Un contatore appena acceso vale solo se la misura e' credibile.
static MEASURED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn set_rate(ticks: u64, ns: u128) -> bool {
    let hz = ticks as u128 * 1_000_000_000 / ns;
    if !(200_000_000..20_000_000_000).contains(&hz) {
        return false;
    }
    SCALE.store(((ns << 32) / ticks as u128) as u64, Ordering::Relaxed);
    MEASURED.store(true, Ordering::Relaxed);
    true
}

/// Misura la frequenza del TSC con il canale 2 del PIT (20 ms).
#[cfg(target_arch = "x86_64")]
fn with_pit() -> bool {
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
            while gate.read() & 0x20 == 0 {
                spin += 1;
                if spin > 500_000 {
                    return false;
                }
            }
            // Nei PC recenti il PIT puo' mancare: la risposta e' immediata.
            if spin < 50 {
                return false;
            }
            best = best.min(tsc() - t0);
        }
    }
    set_rate(best, 23864u128 * 1_000_000_000 / 1_193_182)
}

/// Con il contatore ACPI (40 ms), presente anche dove il PIT e' spento.
fn with_acpi() -> bool {
    let Some(a) = crate::acpi::clock() else { return false };
    let t0 = tsc();
    for _ in 0..20_000_000u32 {
        let n = crate::acpi::clock().unwrap_or(a).wrapping_sub(a) & 0xFF_FFFF;
        if n >= 143_182 {
            return set_rate(tsc() - t0, n as u128 * 1_000_000_000 / 3_579_545);
        }
    }
    false
}

/// Su ARM64 il contatore dichiara da solo la sua frequenza.
#[cfg(target_arch = "aarch64")]
fn declared() -> bool {
    let f: u64;
    unsafe { core::arch::asm!("mrs {}, cntfrq_el0", out(reg) f, options(nomem, nostack, preserves_flags)) };
    if f < 1_000_000 {
        return false;
    }
    SCALE.store(((1_000_000_000u128 << 32) / f as u128) as u64, Ordering::Relaxed);
    MEASURED.store(true, Ordering::Relaxed);
    true
}
/// La frequenza dichiarata: da Hyper-V, o dal processore.
#[cfg(target_arch = "x86_64")]
fn declared() -> bool {
    let c = |l: u32| crate::arch::cpuid(l);
    if c(1).ecx >> 31 != 0 && c(0x4000_0000).ebx == u32::from_le_bytes(*b"Micr") && c(0x4000_0003).eax & 1 << 11 != 0 {
        return set_rate(crate::gdt::rdmsr(0x4000_0022), 1_000_000_000);
    }
    let top = c(0).eax;
    if top >= 0x15 {
        let r = c(0x15);
        // I primi Core con questa foglia non dicono il cristallo: 24 MHz.
        let crystal = if r.ecx == 0 { 24_000_000 } else { r.ecx as u64 };
        if r.eax != 0 && r.ebx != 0 && set_rate(crystal * r.ebx as u64 / r.eax as u64, 1_000_000_000) {
            return true;
        }
    }
    top >= 0x16 && set_rate((c(0x16).eax & 0xFFFF) as u64 * 1_000_000, 1_000_000_000)
}

pub fn init() {
    #[cfg(target_arch = "x86_64")]
    let _ = with_pit();
    #[cfg(target_arch = "aarch64")]
    let _ = declared();
    BASE.store(tsc(), Ordering::Relaxed);
    let t = crate::rtc::now();
    EPOCH.store(unix(&t) * 1_000_000_000, Ordering::Relaxed);
}

/// Quando le tabelle ACPI sono note: se il PIT non ha risposto si misura in un altro modo.
pub fn settle() -> bool {
    if !MEASURED.load(Ordering::Relaxed) && (with_acpi() || declared()) {
        LAST.store(0, Ordering::Relaxed);
        BASE.store(tsc(), Ordering::Relaxed);
    }
    MEASURED.load(Ordering::Relaxed)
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

/// Fusi orari: nome per i programmi, nomi mostrati, minuti da UTC, regola dell'ora legale
/// (0 nessuna, 1 Europa, 2 Stati Uniti).
// lingue
pub const ZONES: [(&str, &str, &str, i32, u8); 16] = [
    ("Europe/Rome", "Roma, Parigi, Berlino", "Rome, Paris, Berlin", 60, 1),
    ("Europe/London", "Londra, Lisbona", "London, Lisbon", 0, 1),
    ("UTC", "UTC", "UTC", 0, 0),
    ("Europe/Athens", "Atene, Helsinki", "Athens, Helsinki", 120, 1),
    ("Europe/Moscow", "Mosca, Istanbul", "Moscow, Istanbul", 180, 0),
    ("Asia/Dubai", "Dubai", "Dubai", 240, 0),
    ("Asia/Kolkata", "India", "India", 330, 0),
    ("Asia/Bangkok", "Bangkok, Giacarta", "Bangkok, Jakarta", 420, 0),
    ("Asia/Shanghai", "Pechino, Singapore", "Beijing, Singapore", 480, 0),
    ("Asia/Tokyo", "Tokyo, Seul", "Tokyo, Seoul", 540, 0),
    ("Australia/Brisbane", "Brisbane", "Brisbane", 600, 0),
    ("America/Sao_Paulo", "San Paolo, Buenos Aires", "Sao Paulo, Buenos Aires", -180, 0),
    ("America/New_York", "New York, Toronto", "New York, Toronto", -300, 2),
    ("America/Chicago", "Chicago", "Chicago", -360, 2),
    ("America/Denver", "Denver", "Denver", -420, 2),
    ("America/Los_Angeles", "Los Angeles", "Los Angeles", -480, 2),
];
/// La variabile TZ dei programmi, nella forma POSIX: vale anche senza l'archivio dei fusi orari.
pub fn posix_zone(zone: usize) -> alloc::string::String {
    let (.., base, rule) = ZONES[zone];
    let west = |m: i32| alloc::format!("{}{}:{:02}", if m > 0 { "-" } else { "" }, m.abs() / 60, m.abs() % 60);
    let name = |m: i32| alloc::format!("<{}{:02}{:02}>", if m < 0 { '-' } else { '+' }, m.abs() / 60, m.abs() % 60);
    let mut s = name(base) + &west(base);
    if rule != 0 {
        s += &(name(base + 60) + &west(base + 60));
        // In Europa si cambia ovunque all'una UTC, negli Stati Uniti alle due locali.
        s += &if rule == 1 { alloc::format!(",M3.5.0/{},M10.5.0/{}", 1 + base / 60, 2 + base / 60) } else { ",M3.2.0/2,M11.1.0/2".into() };
    }
    s
}
static ZONE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// L'ora arriva da un server: non serve piu' supporre che l'orologio del computer sia locale.
static SYNCED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Domenica numero `n` (da 1; 0 = l'ultima) del mese, in giorni dal 1970.
fn sunday(year: u16, month: u8, n: i64) -> i64 {
    let day = |m: u8, d: u8| (unix(&crate::rtc::DateTime { year, month: m, day: d, ..Default::default() }) / 86400) as i64;
    // Il 1/1/1970 era giovedi': i giorni con (d + 4) % 7 == 0 sono domeniche.
    let first = day(month, 1);
    let s = first + (3 - first).rem_euclid(7);
    if n > 0 { s + 7 * (n - 1) } else { (day(month, 28)..day(month, 28) + 4).filter(|d| (d + 4) % 7 == 0 && civil(*d as u64 * 86400).month == month).last().unwrap_or(s + 21) }
}

/// Minuti da aggiungere a UTC nell'istante `s`.
fn offset_min(zone: usize, s: u64) -> i64 {
    let (.., base, rule) = ZONES[zone];
    let y = civil(s).year;
    let summer = match rule {
        1 => {
            let (a, b) = (sunday(y, 3, 0) * 86400 + 3600, sunday(y, 10, 0) * 86400 + 3600);
            (a..b).contains(&(s as i64))
        }
        2 => {
            let at = |d: i64, h: i64| d * 86400 + h * 3600 - base as i64 * 60;
            (at(sunday(y, 3, 2), 2)..at(sunday(y, 11, 1), 1)).contains(&(s as i64))
        }
        _ => false,
    };
    base as i64 + if summer { 60 } else { 0 }
}

/// Da chiamare quando cambia il fuso scelto. Finche' l'ora non arriva da un server, l'orologio
/// del computer vale come ora locale: e' cosi' in quasi tutte le macchine virtuali.
pub fn zone_changed() {
    let z = crate::settings::SETTINGS.lock().zone;
    ZONE.store(z, Ordering::Relaxed);
    if !SYNCED.load(Ordering::Relaxed) {
        let local = unix(&crate::rtc::now());
        let utc = (local as i64 - offset_min(z, local) * 60).max(0) as u64;
        EPOCH.store((utc * 1_000_000_000).saturating_sub(mono_ns()), Ordering::Relaxed);
    }
}

/// Ora esatta avuta da un server.
pub fn set_real(ns: u64) {
    EPOCH.store(ns.saturating_sub(mono_ns()), Ordering::Relaxed);
    SYNCED.store(true, Ordering::Relaxed);
}
pub fn synced() -> bool {
    SYNCED.load(Ordering::Relaxed)
}

pub fn real_ns() -> u64 {
    EPOCH.load(Ordering::Relaxed) + mono_ns()
}
pub fn real_s() -> u64 {
    real_ns() / 1_000_000_000
}
/// Data e ora del fuso scelto.
pub fn local(utc: u64) -> crate::rtc::DateTime {
    civil((utc as i64 + offset_min(ZONE.load(Ordering::Relaxed), utc) * 60).max(0) as u64)
}
pub fn now_local() -> crate::rtc::DateTime {
    local(real_s())
}
/// Dal formato FAT, che contiene l'ora locale, a nanosecondi UTC.
pub fn from_fat(v: u32) -> u64 {
    let l = unix(&crate::rtc::DateTime::from_fat(v));
    (l as i64 - offset_min(ZONE.load(Ordering::Relaxed), l) * 60).max(0) as u64 * 1_000_000_000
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
