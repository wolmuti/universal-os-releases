//! IDT, PIC 8259, timer (PIT) e tastiera PS/2.

use crate::gdt::KERNEL_CS;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use pic8259::ChainedPics;
use spin::Mutex;
use x86_64::instructions::port::Port;

pub const PIC1: u8 = 32;
pub const PIC2: u8 = PIC1 + 8;
pub const TIMER_HZ: u64 = 500;
/// Quando non succede niente.
pub const CALM_HZ: u64 = 100;

pub static PICS: Mutex<ChainedPics> = Mutex::new(unsafe { ChainedPics::new(PIC1, PIC2) });
pub static TICKS: AtomicU64 = AtomicU64::new(0);

/// Coda circolare degli scancode: l'interrupt scrive, il ciclo principale legge.
const QLEN: usize = 128;
static QUEUE: [core::sync::atomic::AtomicU8; QLEN] = [const { core::sync::atomic::AtomicU8::new(0) }; QLEN];
static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);

pub fn pop_scancode() -> Option<u8> {
    let t = TAIL.load(Ordering::Acquire);
    if t == HEAD.load(Ordering::Acquire) {
        return None;
    }
    let v = QUEUE[t].load(Ordering::Relaxed);
    TAIL.store((t + 1) % QLEN, Ordering::Release);
    Some(v)
}

/// Un tasto dalla tastiera PS/2 (dall'interrupt) o USB.
pub fn push_scancode(sc: u8) {
    if sc < 0x80 {
        crate::energia::stir();
    }
    static ONE: Mutex<()> = Mutex::new(());
    x86_64::instructions::interrupts::without_interrupts(|| {
        let _g = ONE.lock();
        let h = HEAD.load(Ordering::Acquire);
        let next = (h + 1) % QLEN;
        if next != TAIL.load(Ordering::Acquire) {
            QUEUE[h].store(sc, Ordering::Relaxed);
            HEAD.store(next, Ordering::Release);
        }
    });
    crate::process::input_event();
}

// Un ingresso per ogni vettore: mette sullo stack codice di errore (0 se la CPU non lo
// fornisce) e numero, poi va al codice comune. Ogni ingresso occupa 16 byte.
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
unsafe extern "C" {
    static osu_stubs: u8;
}

#[repr(C, align(16))]
struct Idt([[u64; 2]; 256]);
static mut IDT: Idt = Idt([[0; 2]; 256]);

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
pub fn load() {
    #[repr(C, packed)]
    struct Ptr(u16, u64);
    let p = Ptr(4095, &raw const IDT as u64);
    unsafe { core::arch::asm!("lidt [{}]", in(reg) &p) };
}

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
pub fn slow(on: bool) {
    set_divisor(if on { 0 } else { (1_193_182 / TIMER_HZ) as u16 });
}
pub fn set_rate(hz: u64) {
    if !crate::smp::own() {
        set_divisor((1_193_182 / hz) as u16);
    }
}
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

/// Interrupt dei dispositivi (dal PIC). Chiamata con gli interrupt spenti.
pub fn irq(v: u8) {
    match v - PIC1 {
        0 => {
            TICKS.fetch_add(1, Ordering::Relaxed);
            crate::time::check();
            crate::schede::tick();
        }
        1 => {
            let sc: u8 = unsafe { Port::new(0x60).read() };
            push_scancode(sc);
        }
        12 => {
            let b: u8 = unsafe { Port::new(0x60).read() };
            crate::mouse::push(b);
            crate::process::input_event();
        }
        _ => {}
    }
    unsafe { PICS.lock().notify_end_of_interrupt(v) };
}

pub fn uptime_ms() -> u64 {
    crate::time::mono_ns() / 1_000_000
}
