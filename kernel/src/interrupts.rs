//! IDT, PIC 8259, timer (PIT) e tastiera PS/2.

#[cfg(target_arch = "x86_64")]
use crate::gdt::KERNEL_CS;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
#[cfg(target_arch = "x86_64")]
use pic8259::ChainedPics;
use spin::Mutex;
#[cfg(target_arch = "x86_64")]
use x86_64::instructions::port::Port;

#[cfg(target_arch = "x86_64")]
pub const PIC1: u8 = 32;
#[cfg(target_arch = "x86_64")]
pub const PIC2: u8 = PIC1 + 8;
pub const TIMER_HZ: u64 = 500;
/// Quando non succede niente.
pub const CALM_HZ: u64 = 100;

#[cfg(target_arch = "x86_64")]
pub static PICS: Mutex<ChainedPics> = Mutex::new(unsafe { ChainedPics::new(PIC1, PIC2) });
pub static TICKS: AtomicU64 = AtomicU64::new(0);

/// Coda circolare degli scancode: l'interrupt scrive, il ciclo principale legge. In ogni posto il codice
/// (8 bit bassi) e i millisecondi dell'arrivo.
const QLEN: usize = 128;
static QUEUE: [AtomicU64; QLEN] = [const { AtomicU64::new(0) }; QLEN];
static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);

fn pop_raw() -> Option<(u8, u64)> {
    let t = TAIL.load(Ordering::Acquire);
    if t == HEAD.load(Ordering::Acquire) {
        return None;
    }
    let v = QUEUE[t].load(Ordering::Relaxed);
    TAIL.store((t + 1) % QLEN, Ordering::Release);
    Some((v as u8, v >> 8))
}

/// In coda c'e' gia' il rilascio di questo tasto?
fn released(code: u8) -> bool {
    let (mut t, h) = (TAIL.load(Ordering::Acquire), HEAD.load(Ordering::Acquire));
    while t != h {
        if QUEUE[t].load(Ordering::Relaxed) as u8 == code | 0x80 {
            return true;
        }
        t = (t + 1) % QLEN;
    }
    false
}

/// Le ripetizioni di un tasto tenuto premuto le manda la tastiera. Se la macchina virtuale o noi restiamo
/// indietro ne arrivano a mucchi, anche dopo il rilascio: passano solo quelle credibili.
struct Repeats {
    ext: bool,
    skip: u8,
    second: Option<u8>,
    key: Option<(bool, u8)>,
    since: u64,
    last: u64,
}
static REPEATS: Mutex<Repeats> = Mutex::new(Repeats { ext: false, skip: 0, second: None, key: None, since: 0, last: 0 });
/// Prima di questo tempo un tasto non si ripete, e poi mai piu' in fretta di cosi' (millisecondi).
const HOLD: u64 = 300;
const GAP: u64 = 15;

impl Repeats {
    fn next(&mut self) -> Option<u8> {
        if let Some(b) = self.second.take() {
            return Some(b);
        }
        while let Some((b, at)) = pop_raw() {
            if self.skip > 0 {
                self.skip -= 1;
                return Some(b);
            }
            if !self.ext && b == 0xE0 {
                self.ext = true;
                continue;
            }
            if !self.ext && b == 0xE1 {
                self.skip = 2; // Pausa
                return Some(b);
            }
            let ext = core::mem::take(&mut self.ext);
            let k = Some((ext, b & 0x7F));
            if b & 0x80 != 0 {
                if self.key == k {
                    self.key = None;
                }
            } else if self.key != k {
                (self.key, self.since, self.last) = (k, at, at);
            } else {
                let early = at < self.since + HOLD || at < self.last + GAP;
                if early || released(b) {
                    continue;
                }
                self.last = at;
            }
            if ext {
                self.second = Some(b);
                return Some(0xE0);
            }
            return Some(b);
        }
        None
    }
}

pub fn pop_scancode() -> Option<u8> {
    x86_64::instructions::interrupts::without_interrupts(|| REPEATS.lock().next())
}

/// Un tasto dalla tastiera PS/2 (dall'interrupt) o USB.
pub fn push_scancode(sc: u8) {
    if sc < 0x80 {
        crate::energia::stir();
    }
    let now = uptime_ms();
    static ONE: Mutex<()> = Mutex::new(());
    x86_64::instructions::interrupts::without_interrupts(|| {
        let _g = ONE.lock();
        let h = HEAD.load(Ordering::Acquire);
        let next = (h + 1) % QLEN;
        if next != TAIL.load(Ordering::Acquire) {
            QUEUE[h].store(sc as u64 | now << 8, Ordering::Relaxed);
            HEAD.store(next, Ordering::Release);
        }
    });
    crate::process::input_event();
}

// Un ingresso per ogni vettore: mette sullo stack codice di errore (0 se la CPU non lo
// fornisce) e numero, poi va al codice comune. Ogni ingresso occupa 16 byte.
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".balign 16",
    "osu_stubs:",
    ".set v, 0",
    ".rept 256",
    ".balign 16",
    ".if (v == 8) || (v >= 10 && v <= 14) || (v == 17) || (v == 21) || (v == 29) || (v == 30)",
    ".else",
    "push 0",
    ".endif",
    ".byte 0x68", ".long v", // push imm32
    "jmp {common}",
    ".set v, v + 1",
    ".endr",
    common = sym crate::process::trap_common,
);
#[cfg(target_arch = "x86_64")]
unsafe extern "C" {
    static osu_stubs: u8;
}

#[cfg(target_arch = "x86_64")]
#[repr(C, align(16))]
struct Idt([[u64; 2]; 256]);
#[cfg(target_arch = "x86_64")]
static mut IDT: Idt = Idt([[0; 2]; 256]);

#[cfg(target_arch = "x86_64")]
fn build() {
    let base = &raw const osu_stubs as u64;
    for v in 0..256usize {
        let a = base + v as u64 * 16;
        let dpl: u64 = if v == 3 || v == 4 || v == 0x80 { 3 } else { 0 };
        let ist: u64 = if v == 8 { 1 } else { 0 };
        let lo = a & 0xFFFF | (KERNEL_CS as u64) << 16 | ist << 32 | (0x8E | dpl << 5) << 40 | (a >> 16 & 0xFFFF) << 48;
        unsafe { IDT.0[v] = [lo, a >> 32] };
    }
}

/// Carica la IDT su questo core.
#[cfg(target_arch = "x86_64")]
pub fn load() {
    #[repr(C, packed)]
    struct Ptr(u16, u64);
    let p = Ptr(4095, &raw const IDT as u64);
    unsafe { core::arch::asm!("lidt [{}]", in(reg) &p) };
}

#[cfg(target_arch = "x86_64")]
pub fn init() {
    build();
    load();
    unsafe {
        let mut pics = PICS.lock();
        pics.initialize();
        // Abilita timer (IRQ0), tastiera (IRQ1), la cascata (IRQ2) e il mouse (IRQ12).
        pics.write_masks(0b1111_1000, 0b1110_1111);
    }
    // PIT canale 0, modo 2.
    let divisor: u16 = (1_193_182 / TIMER_HZ) as u16;
    unsafe {
        Port::<u8>::new(0x43).write(0x34);
        Port::<u8>::new(0x40).write((divisor & 0xFF) as u8);
        Port::<u8>::new(0x40).write((divisor >> 8) as u8);
    }
}

/// Mentre si dorme bastano 18 battiti al secondo: fra uno e l'altro il processore si spegne quasi del tutto.
#[cfg(target_arch = "x86_64")]
pub fn slow(on: bool) {
    set_divisor(if on { 0 } else { (1_193_182 / TIMER_HZ) as u16 });
}
#[cfg(target_arch = "x86_64")]
pub fn set_rate(hz: u64) {
    if !crate::smp::own() {
        set_divisor((1_193_182 / hz) as u16);
    }
}
#[cfg(target_arch = "x86_64")]
fn set_divisor(divisor: u16) {
    x86_64::instructions::interrupts::without_interrupts(|| unsafe {
        Port::<u8>::new(0x43).write(0x34);
        Port::<u8>::new(0x40).write((divisor & 0xFF) as u8);
        Port::<u8>::new(0x40).write((divisor >> 8) as u8);
    });
}

/// Attesa senza interrupt, sul contatore della CPU.
pub fn pause_ms(ms: u64) {
    crate::scsi::until(ms, || false);
}

/// Il timer classico arriva davvero? Nei PC recenti e nelle macchine virtuali nuove puo' mancare.
pub fn ticking() -> bool {
    let t = TICKS.load(Ordering::Relaxed);
    crate::scsi::until(60, || TICKS.load(Ordering::Relaxed) > t + 2)
}

/// Un battito del timer del processore, al posto di PIT e PIC.
pub fn own_tick() {
    TICKS.fetch_add(1, Ordering::Relaxed);
    crate::time::check();
    crate::schede::tick();
    // Senza PIC nemmeno la tastiera avvisa: si guarda se ha qualcosa da dire.
    #[cfg(target_arch = "x86_64")]
    read_ps2();
}

/// Tastiera e mouse PS/2 parlano dalla stessa porta: lo stato dice se c'e' un byte e di chi e'. Leggere senza
/// guardarlo ripete l'ultimo tasto o scambia i byte dei due.
#[cfg(target_arch = "x86_64")]
fn read_ps2() {
    for _ in 0..8 {
        let st: u8 = unsafe { Port::new(0x64).read() };
        if st == 0xFF || st & 1 == 0 {
            break;
        }
        let b: u8 = unsafe { Port::new(0x60).read() };
        if st & 0x20 != 0 {
            crate::mouse::push(b);
            crate::process::input_event();
        } else {
            push_scancode(b);
        }
    }
}

/// Per chi aspetta un tasto prima che la scrivania esista (password del disco cifrato).
#[cfg(target_arch = "x86_64")]
pub fn poll_ps2() {
    x86_64::instructions::interrupts::without_interrupts(read_ps2);
}

/// Interrupt dei dispositivi (dal PIC). Chiamata con gli interrupt spenti.
#[cfg(target_arch = "x86_64")]
pub fn irq(v: u8) {
    match v - PIC1 {
        0 => {
            TICKS.fetch_add(1, Ordering::Relaxed);
            crate::time::check();
            crate::schede::tick();
            // Un tasto arrivato mentre il PIC non guardava (per esempio alla domanda della password del
            // disco) non da' piu' il suo avviso e fermerebbe la tastiera per sempre: si guarda anche da qui.
            read_ps2();
        }
        1 | 12 => read_ps2(),
        _ => {}
    }
    unsafe { PICS.lock().notify_end_of_interrupt(v) };
}

pub fn uptime_ms() -> u64 {
    crate::time::mono_ns() / 1_000_000
}

// ---------------- ARM64: il timer del processore, niente PIC ----------------

#[cfg(target_arch = "aarch64")]
pub fn init() {}
#[cfg(target_arch = "aarch64")]
pub fn load() {}
/// A riposo il timer batte piu' piano.
#[cfg(target_arch = "aarch64")]
pub fn slow(on: bool) {
    crate::arm::gic::rate(if on { 18 } else { TIMER_HZ });
}
#[cfg(target_arch = "aarch64")]
pub fn set_rate(hz: u64) {
    crate::arm::gic::rate(hz);
}
