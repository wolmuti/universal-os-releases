//! Orologio CMOS (RTC): data e ora reali, letti all'avvio e quando servono.

use x86_64::instructions::port::Port;

#[derive(Clone, Copy, Default, Debug)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn reg(r: u8) -> u8 {
    unsafe {
        Port::<u8>::new(0x70).write(r);
        Port::<u8>::new(0x71).read()
    }
}

fn updating() -> bool {
    reg(0x0A) & 0x80 != 0
}

fn raw() -> [u8; 7] {
    for _ in 0..20_000 {
        if !updating() {
            break;
        }
    }
    [reg(0x00), reg(0x02), reg(0x04), reg(0x07), reg(0x08), reg(0x09), reg(0x32)]
}

/// Ora data dal firmware all'avvio (secondi Unix), per i computer senza orologio CMOS.
pub static AT_BOOT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub fn now() -> DateTime {
    let t = cmos();
    let good = (1..=12).contains(&t.month) && (1..=31).contains(&t.day) && t.hour < 24 && t.minute < 60 && t.second < 61 && (2000..2200).contains(&t.year);
    if good {
        return t;
    }
    crate::time::civil(AT_BOOT.load(core::sync::atomic::Ordering::Relaxed) + crate::time::mono_ns() / 1_000_000_000)
}

fn cmos() -> DateTime {
    x86_64::instructions::interrupts::without_interrupts(|| {
        // Legge due volte finche' i valori coincidono, per evitare un aggiornamento a meta'.
        let mut a = raw();
        for _ in 0..10 {
            let b = raw();
            if a == b {
                break;
            }
            a = b;
        }
        let status_b = reg(0x0B);
        let bcd = |v: u8| if status_b & 0x04 == 0 { (v & 0x0F).wrapping_add((v >> 4).wrapping_mul(10)) } else { v };
        let mut hour = a[2];
        let pm = hour & 0x80 != 0;
        hour = bcd(hour & 0x7F);
        if status_b & 0x02 == 0 && pm {
            hour = (hour % 12) + 12;
        }
        let century = if a[6] != 0 { bcd(a[6]) as u16 } else { 20 };
        DateTime {
            second: bcd(a[0]),
            minute: bcd(a[1]),
            hour,
            day: bcd(a[3]),
            month: bcd(a[4]),
            year: (century * 100).wrapping_add(bcd(a[5]) as u16),
        }
    })
}

impl DateTime {
    /// Formato dei timestamp exFAT/FAT.
    pub fn to_fat(&self) -> u32 {
        let y = self.year.saturating_sub(1980) as u32;
        (y << 25) | (self.month as u32) << 21 | (self.day as u32) << 16 | (self.hour as u32) << 11 | (self.minute as u32) << 5 | (self.second as u32 / 2)
    }

    pub fn from_fat(v: u32) -> DateTime {
        DateTime {
            year: 1980 + (v >> 25) as u16,
            month: ((v >> 21) & 0xF) as u8,
            day: ((v >> 16) & 0x1F) as u8,
            hour: ((v >> 11) & 0x1F) as u8,
            minute: ((v >> 5) & 0x3F) as u8,
            second: ((v & 0x1F) * 2) as u8,
        }
    }
}
