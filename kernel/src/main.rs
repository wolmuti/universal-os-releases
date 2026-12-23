//! OS Universale: kernel.
//!
//! Avvio tramite Limine (BIOS e UEFI), piu' core, memoria virtuale, processi nativi e
//! programmi Linux, dischi IDE e SATA, rete, desktop grafico.

#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]
#![allow(dead_code)]

extern crate alloc;

mod acpi;
mod ahci;
mod audio;
mod console;
mod errno;
mod file;
mod fs;
mod futex;
mod image;
mod inet;
mod keyboard;
mod launch;
mod mm;
mod pic;
mod pipe;
mod ponte;
mod finestre;
mod nvme;
mod scsi;
mod virtio;
mod proc;
mod signal;
mod smb;
mod smp;
mod socket;
mod store;
mod syscall;
mod time;
mod tty;
mod unix;
mod e1000;
mod net;
mod pci;
mod random;
mod http;
mod html;
mod pkg;
mod block;
mod elf;
mod exfat;
mod fat;
mod ide;
mod install;
mod iso9660;
mod rtc;
mod settings;
mod ufs;
mod vfs;
mod aggiorna;
#[macro_use]
mod lingua;
mod sfondi;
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
    BootloaderInfoRequest, ExecutableCmdlineRequest, FirmwareTypeRequest, FramebufferRequest, HhdmRequest, MemmapRequest, MpRequest, RsdpRequest,
    StackSizeRequest,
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
static RSDP: RsdpRequest = RsdpRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static MP: MpRequest = MpRequest::new(0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static STACK: StackSizeRequest = StackSizeRequest::new(512 * 1024);

#[used]
#[unsafe(link_section = ".limine_requests")]
static BOOTLOADER: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static CMDLINE: ExecutableCmdlineRequest = ExecutableCmdlineRequest::new();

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

    let hhdm = HHDM.response().map(|r| r.offset).unwrap_or(0);
    let entries = MEMMAP.response().map(|r| r.entries()).unwrap_or(&[]);
    paging::set_hhdm(hhdm);
    let heap_ok = memory::init(entries, hhdm);
    if !heap_ok {
        panic!("RAM insufficiente: servono almeno 64 MiB");
    }
    paging::init();
    gdt::init(0, 0);
    interrupts::init();
    time::init();
    status(true, format_args!("Memoria: {} MiB, recuperata alla chiusura dei programmi", memory::STATS.lock().total_usable / 1024 / 1024));
    status(true, format_args!("Processore a {} MHz, eccezioni e interrupt configurati", time::mhz()));
    if let Some(r) = RSDP.response() {
        acpi::init(r.address as u64);
    }
    process::init();
    smp::init_bsp();
    let cores = MP.response().map(|r| smp::start_aps(r)).unwrap_or(1);
    status(true, format_args!("Processore: {} core in uso", cores));

    let ndrives = ide::init();
    for d in ide::DRIVES.lock().iter() {
        let what = if d.kind == ide::Kind::Ata { alloc::format!("disco {} MiB", d.sectors / 2048) } else { alloc::string::String::from("lettore CD") };
        status(true, format_args!("{}: {} ({})", d.bus_name(), d.model, what));
    }
    if ndrives == 0 {
        status(false, format_args!("Nessun disco trovato (sono supportati IDE, SATA, NVMe, SCSI, SAS e virtio)"));
    }
    smp::with_bkl(audio::init);
    match audio::name() {
        Some(n) => status(true, format_args!("Suono: scheda {}", n)),
        None => status(false, format_args!("Suono: nessuna scheda riconosciuta (HD Audio, AC97, Ensoniq)")),
    }
    for (ok, line) in net::init() {
        status(ok, format_args!("{}", line));
    }
    let cmdline = CMDLINE.response().map(|r| r.cmdline()).unwrap_or("");
    let slot = cmdline.split_whitespace().find_map(|w| w.strip_prefix("slot=")).and_then(|v| v.chars().next());
    *install::BOOT_SLOT.lock() = slot;
    for line in vfs::mount_all(slot.is_some()) {
        status(true, format_args!("{}", line));
    }
    // La lingua scelta nel menu di avvio vale finche' non se ne salva una nelle impostazioni.
    if cmdline.split_whitespace().any(|w| w == "lingua=en") {
        lingua::ENGLISH.store(true, core::sync::atomic::Ordering::Relaxed);
    }
    settings::load();
    let installed = vfs::with(|v| v.installed);
    status(true, format_args!("Avvio {}", if installed { alloc::format!("dal disco, slot {}", slot.unwrap_or('?').to_ascii_uppercase()) } else { alloc::string::String::from("dal CD (modalita' prova)") }));

    launch::mount_apps();
    if let Some(v) = launch::apps_version() {
        status(true, format_args!("Applicazioni Linux e Windows: raccolta {}", v));
    } else {
        status(false, format_args!("Raccolta di applicazioni assente: niente app Linux e Windows"));
    }

    let mouse_ok = mouse::init();
    status(mouse_ok, format_args!("Mouse PS/2"));

    process::start_scheduling();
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
            while interrupts::uptime_ms() < t0 + 800 {
                process::relax();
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
    kprintln!("Versione {} - app Linux e Windows, rete, desktop", env!("CARGO_PKG_VERSION"));
    kprintln!();
}

pub fn reboot() -> ! {
    store::flush();
    unsafe {
        let mut status = x86_64::instructions::port::Port::<u8>::new(0x64);
        for _ in 0..100_000 {
            if status.read() & 0x02 == 0 {
                break;
            }
        }
        status.write(0xFE);
        let empty = x86_64::structures::DescriptorTablePointer { limit: 0, base: x86_64::VirtAddr::zero() };
        x86_64::instructions::tables::lidt(&empty);
        core::arch::asm!("int3");
    }
    halt();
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

pub fn serial_log(args: core::fmt::Arguments) {
    let mut s = serial::SERIAL.lock();
    let _ = s.write_fmt(args);
    let _ = s.write_str("\n");
}
