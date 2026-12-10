//! OS Universale: kernel della Fase 0.
//!
//! Avvio tramite Limine (BIOS e UEFI), console grafica, seriale, GDT/IDT,
//! interrupt, timer, tastiera, memoria fisica, heap e una shell minima.

#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod console;
mod elf;
mod gfx;
mod gui;
mod mouse;
mod paging;
mod process;
mod programs;
mod gdt;
mod interrupts;
mod memory;
mod print;
mod serial;
mod shell;

use console::{ACCENT, ERR, FG};
use core::fmt::Write;
use limine::firmware;
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use limine::request::{
    BootloaderInfoRequest, FirmwareTypeRequest, FramebufferRequest, HhdmRequest, MemmapRequest,
};
use print::{set_color, status};

#[used]
#[unsafe(link_section = ".limine_requests")]
static BASE_REVISION: BaseRevision = BaseRevision::with_revision(3);

#[used]
#[unsafe(link_section = ".limine_requests")]
static FRAMEBUFFER: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static MEMMAP: MemmapRequest = MemmapRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static HHDM: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static BOOTLOADER: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static FIRMWARE: FirmwareTypeRequest = FirmwareTypeRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests_start")]
static _START: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static _END: RequestsEndMarker = RequestsEndMarker::new();

#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    serial::SERIAL.lock().init();
    let _ = writeln!(serial::SERIAL.lock(), "\n[serial] OS Universale: avvio del kernel");

    if !BASE_REVISION.is_supported() {
        let _ = writeln!(serial::SERIAL.lock(), "Revisione del protocollo Limine non supportata");
        halt();
    }

    let mut resolution = (0, 0);
    if let Some(resp) = FRAMEBUFFER.response() {
        if let Some(fb) = resp.framebuffers().first() {
            let c = console::Console::new(fb);
            resolution = c.resolution();
            *console::CONSOLE.lock() = Some(c);
        }
    }

    banner();
    status(resolution.0 > 0, format_args!("Schermo grafico {} x {}", resolution.0, resolution.1));
    status(true, format_args!("Porta seriale COM1 a 115200 baud"));

    gdt::init();
    status(true, format_args!("GDT e TSS caricati (stack dedicato per il double fault)"));

    interrupts::init();
    status(true, format_args!("IDT, eccezioni della CPU e PIC 8259 configurati"));

    let hhdm = HHDM.response().map(|r| r.offset).unwrap_or(0);
    let entries = MEMMAP.response().map(|r| r.entries()).unwrap_or(&[]);
    let heap_ok = memory::init(entries, hhdm);
    {
        let s = memory::STATS.lock();
        status(heap_ok, format_args!("Memoria: {} MiB liberi, heap del kernel da {} MiB", s.total_usable / 1024 / 1024, s.heap_size / 1024 / 1024));
    }
    if !heap_ok {
        panic!("RAM insufficiente: servono almeno 16 MiB");
    }

    paging::init(hhdm);
    process::init();
    status(true, format_args!("Processi: scheduler round-robin, {} slot, syscall native via int 0x80", process::MAX_PROCS));

    let mouse_ok = mouse::init();
    status(mouse_ok, format_args!("Mouse PS/2"));

    x86_64::instructions::interrupts::enable();
    status(true, format_args!("Interrupt attivi: timer a {} Hz, tastiera PS/2", interrupts::TIMER_HZ));

    let (bl_name, bl_ver) = BOOTLOADER
        .response()
        .map(|r| (r.name(), r.version()))
        .unwrap_or(("sconosciuto", ""));
    let firmware = match FIRMWARE.response().map(|r| r.firmware_type) {
        Some(firmware::FIRMWARE_TYPE_X86BIOS) => "BIOS (legacy)",
        Some(firmware::FIRMWARE_TYPE_EFI64) => "UEFI 64 bit",
        Some(firmware::FIRMWARE_TYPE_EFI32) => "UEFI 32 bit",
        _ => "sconosciuto",
    };
    status(true, format_args!("Avviato da {} {} su firmware {}", bl_name, bl_ver, firmware));

    // Avvio del desktop grafico, dopo un attimo per leggere i messaggi di boot.
    let gui_on = match FRAMEBUFFER.response().and_then(|r| r.framebuffers().first().copied()) {
        Some(fb) => {
            let t0 = interrupts::uptime_ms();
            while interrupts::uptime_ms() < t0 + 1500 {
                x86_64::instructions::hlt();
            }
            gui::start(fb, mouse_ok)
        }
        None => false,
    };
    if gui_on {
        banner();
        let _ = writeln!(serial::SERIAL.lock(), "[serial] desktop grafico avviato");
    } else {
        status(false, format_args!("Desktop grafico non disponibile: resto in modalita' testo"));
    }
    kprintln!();
    kprintln!("Benvenuto! Scrivi 'aiuto' e premi Invio per vedere i comandi.");
    kprintln!();

    shell::run(shell::BootInfo {
        bootloader: bl_name,
        bootloader_version: bl_ver,
        firmware,
        resolution,
        memmap: entries,
        hhdm,
    })
}

fn banner() {
    set_color(ACCENT);
    kprintln!("  ___  ____    _   _       _                        _      ");
    kprintln!(" / _ \\/ ___|  | | | |_ __ (_)_   _____ _ __ ___  __ _| | ___ ");
    kprintln!("| | | \\___ \\  | | | | '_ \\| \\ \\ / / _ \\ '__/ __|/ _` | |/ _ \\");
    kprintln!("| |_| |___) | | |_| | | | | |\\ V /  __/ |  \\__ \\ (_| | |  __/");
    kprintln!(" \\___/|____/   \\___/|_| |_|_| \\_/ \\___|_|  |___/\\__,_|_|\\___|");
    set_color(FG);
    kprintln!("Versione {} - Fase 1: processi, scheduler e desktop", env!("CARGO_PKG_VERSION"));
    kprintln!();
}

pub fn memory_free() -> usize {
    memory::heap_free()
}

pub fn serial_backspace() {
    let _ = serial::SERIAL.lock().write_str("\u{8} \u{8}");
}

fn halt() -> ! {
    loop {
        x86_64::instructions::interrupts::disable();
        x86_64::instructions::hlt();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    x86_64::instructions::interrupts::disable();
    // Evita deadlock se il panico avviene mentre la console e' bloccata.
    unsafe {
        console::CONSOLE.force_unlock();
        serial::SERIAL.force_unlock();
    }
    set_color(ERR);
    kprintln!("\n*** PANICO DEL KERNEL ***");
    kprintln!("{}", info);
    set_color(FG);
    kprintln!("Il sistema e' fermo. Riavvia la macchina virtuale.");
    halt();
}
