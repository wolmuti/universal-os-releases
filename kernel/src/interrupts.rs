//! IDT, eccezioni della CPU, PIC 8259, timer (PIT a 100 Hz) e tastiera PS/2.

use crate::{gdt, kprintln};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use pic8259::ChainedPics;
use spin::{Lazy, Mutex};
use x86_64::instructions::port::Port;
use x86_64::structures::idt::{InterruptDescriptorTable, InterruptStackFrame, PageFaultErrorCode};

pub const PIC1: u8 = 32;
pub const PIC2: u8 = PIC1 + 8;
pub const TIMER_HZ: u64 = 100;

const TIMER: u8 = PIC1;
const _: () = assert!(TIMER == PIC1);
const KEYBOARD: u8 = PIC1 + 1;
const MOUSE: u8 = PIC2 + 4;

pub static PICS: Mutex<ChainedPics> = Mutex::new(unsafe { ChainedPics::new(PIC1, PIC2) });
pub static TICKS: AtomicU64 = AtomicU64::new(0);

/// Coda circolare degli scancode: l'interrupt scrive, la shell legge.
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

static IDT: Lazy<InterruptDescriptorTable> = Lazy::new(|| {
    let mut idt = InterruptDescriptorTable::new();
    idt.breakpoint.set_handler_fn(breakpoint);
    idt.divide_error.set_handler_fn(divide_error);
    idt.invalid_opcode.set_handler_fn(invalid_opcode);
    idt.general_protection_fault.set_handler_fn(gpf);
    idt.page_fault.set_handler_fn(page_fault);
    unsafe {
        idt.double_fault.set_handler_fn(double_fault).set_stack_index(gdt::DOUBLE_FAULT_IST);
    }
    idt[KEYBOARD].set_handler_fn(keyboard);
    idt[MOUSE].set_handler_fn(mouse);
    unsafe {
        use x86_64::{PrivilegeLevel, VirtAddr};
        idt[TIMER].set_handler_addr(VirtAddr::new(crate::process::timer_stub as *const () as u64));
        idt[0x80]
            .set_handler_addr(VirtAddr::new(crate::process::syscall_stub as *const () as u64))
            .set_privilege_level(PrivilegeLevel::Ring3);
    }
    idt
});

pub fn init() {
    IDT.load();
    unsafe {
        let mut pics = PICS.lock();
        pics.initialize();
        // Abilita timer (IRQ0), tastiera (IRQ1), la cascata (IRQ2) e il mouse (IRQ12).
        pics.write_masks(0b1111_1000, 0b1110_1111); // + IRQ12 (mouse)
    }
    // PIT canale 0, modo 3, 100 Hz.
    let divisor: u16 = (1_193_182 / TIMER_HZ) as u16;
    unsafe {
        Port::<u8>::new(0x43).write(0x36);
        Port::<u8>::new(0x40).write((divisor & 0xFF) as u8);
        Port::<u8>::new(0x40).write((divisor >> 8) as u8);
    }
}

extern "x86-interrupt" fn breakpoint(f: InterruptStackFrame) {
    kprintln!("Eccezione BREAKPOINT gestita a {:?}: il kernel continua a funzionare.", f.instruction_pointer);
}

extern "x86-interrupt" fn divide_error(f: InterruptStackFrame) {
    if from_user(&f) {
        crate::process::fault_in_user("divisione per zero", f.instruction_pointer.as_u64());
    }
    panic!("Eccezione: divisione per zero a {:?}", f.instruction_pointer);
}

extern "x86-interrupt" fn invalid_opcode(f: InterruptStackFrame) {
    if from_user(&f) {
        crate::process::fault_in_user("istruzione non valida", f.instruction_pointer.as_u64());
    }
    panic!("Eccezione: istruzione non valida a {:?}", f.instruction_pointer);
}

fn from_user(f: &InterruptStackFrame) -> bool {
    f.code_segment.0 & 3 == 3
}

extern "x86-interrupt" fn gpf(f: InterruptStackFrame, code: u64) {
    if from_user(&f) {
        crate::process::fault_in_user("general protection fault", f.instruction_pointer.as_u64());
    }
    panic!("Eccezione: general protection fault (codice {code:#x}) a {:?}", f.instruction_pointer);
}

extern "x86-interrupt" fn page_fault(f: InterruptStackFrame, code: PageFaultErrorCode) {
    let addr = x86_64::registers::control::Cr2::read_raw();
    if from_user(&f) {
        crate::process::fault_in_user("accesso a memoria non permessa", addr);
    }
    panic!("Eccezione: page fault all'indirizzo {addr:#x} ({code:?}) a {:?}", f.instruction_pointer);
}

extern "x86-interrupt" fn double_fault(f: InterruptStackFrame, _code: u64) -> ! {
    panic!("Eccezione: DOUBLE FAULT\n{:#?}", f);
}

extern "x86-interrupt" fn keyboard(_f: InterruptStackFrame) {
    let sc: u8 = unsafe { Port::new(0x60).read() };
    let h = HEAD.load(Ordering::Acquire);
    let next = (h + 1) % QLEN;
    if next != TAIL.load(Ordering::Acquire) {
        QUEUE[h].store(sc, Ordering::Relaxed);
        HEAD.store(next, Ordering::Release);
    }
    unsafe { PICS.lock().notify_end_of_interrupt(KEYBOARD) };
}

pub fn uptime_ms() -> u64 {
    TICKS.load(Ordering::Relaxed) * (1000 / TIMER_HZ)
}

extern "x86-interrupt" fn mouse(_f: InterruptStackFrame) {
    let b: u8 = unsafe { Port::new(0x60).read() };
    crate::mouse::push(b);
    unsafe { PICS.lock().notify_end_of_interrupt(MOUSE) };
}
