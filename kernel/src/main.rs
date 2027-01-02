//! Wolmuti OS: kernel.
//!
//! Avvio tramite Limine (BIOS e UEFI), piu' core, memoria virtuale, processi nativi e
//! programmi Linux, dischi IDE e SATA, rete, desktop grafico.

#![no_std]
#![no_main]
#![allow(dead_code)]

extern crate alloc;

// Su ARM64 i nomi `x86_64::instructions::...` usati in tutto il nucleo portano a src/arm (vedi arm/mod.rs).
#[cfg(target_arch = "aarch64")]
extern crate self as x86_64;
#[cfg(target_arch = "aarch64")]
mod arm;
#[cfg(target_arch = "aarch64")]
pub use arm::instructions;
mod arch;

mod acpi;
mod ahci;
mod altri;
mod android;
mod audio;
mod avvisi;
mod backup;
mod cassaforte;
mod portachiavi;
mod genitori;
mod vpn;
mod muro;
mod nuovo;
mod provati;
mod telefono;
mod trasloco;
mod lontano;
mod cavi;
mod cavo;
mod cerca;
mod comandi;
mod console;
mod diagnosi;
mod conta;
#[cfg(target_arch = "x86_64")]
mod compat;
// Su ARM64 non ci sono programmi Intel a 32 bit.
#[cfg(target_arch = "aarch64")]
mod compat {
    pub fn active() -> bool {
        false
    }
    pub fn dispatch(_regs: &mut crate::process::Regs) {}
}
mod copia;
mod errno;
mod dente;
mod dischi;
mod esterni;
mod ext4;
mod file;
mod fs;
mod futex;
mod image;
mod ia;
mod inet;
mod keyboard;
mod launch;
mod mm;
mod monta;
mod pic;
mod pipe;
mod ponte;
mod finestre;
mod ntfs;
mod nvme;
mod scansione;
mod energia;
mod schede;
mod scsi;
mod seccomp;
mod sem;
mod virtio;
mod proc;
mod signal;
mod schermata;
mod schermo;
mod condividi;
mod rpc;
mod smb;
mod smp;
mod stampa;
mod subito;
mod socket;
mod store;
mod syscall;
mod time;
mod tty;
mod unix;
mod usb;
mod e1000;
mod negozio;
mod net;
mod pci;
mod raid;
mod registra;
mod random;
mod http;
mod html;
mod pkg;
mod binder;
mod bpf;
mod block;
mod efi;
mod elf;
mod exfat;
mod fat;
mod hyperv;
mod ide;
mod install;
mod intera;
mod iso9660;
mod istantanea;
mod rtc;
mod parla;
mod serratura;
mod servizi;
mod settings;
mod ufs;
mod utenti;
mod vbox;
mod vfs;
mod vmware;
mod xts;
mod zip;
mod aggiorna;
#[macro_use]
mod lingua;
mod sfondi;
mod gfx;
mod guardia;
mod gui;
mod modello;
mod mouse;
mod nic;
mod ospite;
mod pagine;
mod paging;
mod parole;
mod tastiere;
mod process;
mod programs;
#[cfg(target_arch = "x86_64")]
mod gdt;
// Su ARM64 i dati per core stanno in arm/cpu.rs, con gli stessi nomi.
#[cfg(target_arch = "aarch64")]
#[path = "arm/cpu.rs"]
mod gdt;
mod interrupts;
mod memory;
mod print;
mod serial;
mod shell;

use console::{ACCENT, ERR, FG};
use core::fmt::Write;
use lingua::t;
use limine::firmware;
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use limine::request::{EfiMemmapRequest, EfiRequest,
    BootloaderInfoRequest, DateAtBootRequest, ExecutableCmdlineRequest, FirmwareTypeRequest, FramebufferRequest, HhdmRequest, MemmapRequest, MpRequest, RsdpRequest, SmbiosRequest,
    StackSizeRequest,
};
use print::{set_color, status};

#[used]
#[unsafe(link_section = ".limine_requests")]
#[cfg(target_arch = "x86_64")]
static BASE_REVISION: BaseRevision = BaseRevision::with_revision(3);
// Su ARM64 il caricatore accetta solo la revisione piu' recente.
#[used]
#[unsafe(link_section = ".limine_requests")]
#[cfg(target_arch = "aarch64")]
static BASE_REVISION: BaseRevision = BaseRevision::with_revision(6);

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
static SMBIOS: SmbiosRequest = SmbiosRequest::new();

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
#[unsafe(link_section = ".limine_requests")]
static EFI_TABLE: EfiRequest = EfiRequest::new();
#[used]
#[unsafe(link_section = ".limine_requests")]
static EFI_MAP: EfiMemmapRequest = EfiMemmapRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static DATE: DateAtBootRequest = DateAtBootRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests_start")]
static _START: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static _END: RequestsEndMarker = RequestsEndMarker::new();

#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    // Il caricatore ci lascia sullo stack "dei programmi": il nucleo lavora su quello suo, con lo stesso indirizzo.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("mov {t}, sp", "msr spsel, #1", "mov sp, {t}", t = out(reg) _, options(nomem, preserves_flags));
    }
    serial::SERIAL.lock().init();
    let _ = writeln!(serial::SERIAL.lock(), "\n[serial] Wolmuti OS: avvio del kernel");

    if !BASE_REVISION.is_supported() {
        let _ = writeln!(serial::SERIAL.lock(), "Revisione del protocollo Limine non supportata");
        halt();
    }

    // La lingua scelta nel menu di avvio vale finche' non se ne salva una nelle impostazioni.
    let cmdline = CMDLINE.response().map(|r| r.cmdline()).unwrap_or("");
    lingua::from_boot(cmdline);
    // La tastiera segue la lingua: l'ordine e' lo stesso.
    settings::SETTINGS.lock().keyboard = lingua::code() as usize;

    let mut resolution = (0, 0);
    if let Some(resp) = FRAMEBUFFER.response() {
        if let Some(fb) = resp.framebuffers().first() {
            let c = console::Console::new(fb);
            resolution = c.resolution();
            *console::CONSOLE.lock() = Some(c);
        }
    }

    banner();
    boot!(resolution.0 > 0, "Schermo grafico {} x {}", "Graphics screen {} x {}", resolution.0, resolution.1);
    boot!(true, "Porta seriale COM1 a 115200 baud", "Serial port COM1 at 115200 baud");

    let hhdm = HHDM.response().map(|r| r.offset).unwrap_or(0);
    let entries = MEMMAP.response().map(|r| r.entries()).unwrap_or(&[]);
    paging::set_hhdm(hhdm);
    let heap_ok = memory::init(entries, hhdm);
    if !heap_ok {
        panic!("{}", t("RAM insufficiente: servono almeno 64 MiB", "Not enough RAM: at least 64 MiB needed"));
    }
    paging::init();
    gdt::init(0, 0);
    interrupts::init();
    rtc::AT_BOOT.store(DATE.response().map_or(0, |d| d.timestamp.max(0) as u64), core::sync::atomic::Ordering::Relaxed);
    time::init();
    // I primi file creati all'avvio devono avere gia' l'ora giusta.
    time::zone_changed();
    boot!(true, "Memoria: {} MiB, recuperata alla chiusura dei programmi", "Memory: {} MiB, reclaimed when programs close", memory::STATS.lock().total_usable / 1024 / 1024);
    if let Some(r) = RSDP.response() {
        acpi::init(r.address as u64);
    }
    if let Some(r) = SMBIOS.response() {
        modello::init(r.entry_32 as u64, r.entry_64 as u64);
    }
    let clock = time::settle();
    boot!(clock, "Processore a {} MHz, eccezioni e interrupt configurati", "Processor at {} MHz, exceptions and interrupts set up", time::mhz());
    process::init();
    smp::init_bsp();
    let cores = MP.response().map(|r| smp::start_aps(r)).unwrap_or(1);
    boot!(true, "Processore: {} core in uso", "Processor: {} cores in use", cores);

    let ndrives = ide::init();
    for d in ide::DRIVES.lock().iter() {
        let what = if d.kind == ide::Kind::Ata { tf!("disco {} MiB", "disk {} MiB", d.sectors / 2048) } else { alloc::string::String::from(t("lettore CD", "CD drive")) };
        status(true, format_args!("{}: {} ({})", d.bus_name(), d.model, what));
    }
    if ndrives == 0 {
        boot!(false, "Nessun disco trovato (sono supportati IDE, SATA, NVMe, SCSI, SAS e virtio)", "No disk found (IDE, SATA, NVMe, SCSI, SAS and virtio are supported)");
    }
    if let Some([k, m, p, d]) = usb::summary() {
        boot!(true, "USB: tastiere {}, mouse {}, puntatori precisi {}, dischi {}", "USB: keyboards {}, mice {}, precise pointers {}, disks {}", k, m, p, d);
    }
    smp::with_bkl(audio::init);
    match audio::name() {
        Some(n) => boot!(true, "Suono: scheda {}", "Sound: {} card", n),
        None => boot!(false, "Suono: nessuna scheda riconosciuta (HD Audio, AC97, Ensoniq)", "Sound: no known card (HD Audio, AC97, Ensoniq)"),
    }
    // Per le prove, o se un nostro driver fa i capricci: tutte le schede di rete ai driver di Linux.
    for (ok, line) in net::init(cmdline.split_whitespace().any(|w| w == "retelinux")) {
        status(ok, format_args!("{}", line));
    }
    let slot = cmdline.split_whitespace().find_map(|w| w.strip_prefix("slot=")).and_then(|v| v.chars().next());
    *install::BOOT_SLOT.lock() = slot;
    if let (Some(t), Some(m)) = (EFI_TABLE.response(), EFI_MAP.response()) {
        if FIRMWARE.response().is_some_and(|r| r.firmware_type == firmware::FIRMWARE_TYPE_EFI64) {
            let a = t.address as u64;
            efi::init(if a >= hhdm { a - hhdm } else { a }, m.memmap(), m.desc_size as usize);
        }
    }
    *install::UEFI.lock() = FIRMWARE.response().is_some_and(|r| r.firmware_type != firmware::FIRMWARE_TYPE_X86BIOS);
    // Disco cifrato: la password si chiede qui, prima di montare qualsiasi cosa.
    if slot.is_some() {
        if let Some(dev) = install::our_disk().as_ref().and_then(install::volumes_raw).and_then(|v| v[1].clone()) {
            serratura::ask_at_boot(&*dev);
        }
    }
    for line in vfs::mount_all(slot.is_some()) {
        status(true, format_args!("{}", line));
    }
    if nuovo::pending() {
        status(true, format_args!("{}", lingua::t("Riporto il sistema come nuovo: può durare qualche minuto, non spegnere il computer.", "Resetting the system as new: it can take a few minutes, do not switch the computer off.")));
    }
    if let Some(line) = nuovo::at_boot() {
        status(true, format_args!("{}", line));
        avvisi::add("Wolmuti OS", &line);
    }
    utenti::load();
    genitori::load();
    muro::load();
    lontano::load();
    condividi::load();
    let installed = vfs::with(|v| v.installed);
    boot!(true, "Avvio {}", "Started {}", if installed { tf!("dal disco, slot {}", "from disk, slot {}", slot.unwrap_or('?').to_ascii_uppercase()) } else { alloc::string::String::from(t("dal CD o dalla chiavetta (modalità prova)", "from the CD or USB stick (trial mode)")) });

    launch::mount_apps();
    utenti::enter(&utenti::current());
    settings::apply();
    if let Some(v) = launch::apps_version() {
        boot!(true, "Strato per programmi Linux, Windows e Mac: versione {}", "Layer for Linux, Windows and Mac programs: version {}", v);
    } else {
        boot!(false, "Strato per i programmi assente: niente programmi Linux, Windows e Mac", "Program layer missing: no Linux, Windows and Mac programs");
    }

    let mouse_ok = mouse::init();
    status(mouse_ok, format_args!("Mouse PS/2"));
    ospite::init();

    process::start_scheduling();
    x86_64::instructions::interrupts::enable();
    let pit = interrupts::ticking();
    if !pit {
        smp::own_timer();
    }
    boot!(true, "Interrupt attivi: timer {} a {} Hz", "Interrupts on: {} timer at {} Hz", if pit { "PIT" } else { "APIC" }, interrupts::TIMER_HZ);

    schede::start();
    energia::start();

    let (bl_name, bl_ver) = BOOTLOADER
        .response()
        .map(|r| (r.name(), r.version()))
        .unwrap_or((t("sconosciuto", "unknown"), ""));
    let firmware = match FIRMWARE.response().map(|r| r.firmware_type) {
        Some(firmware::FIRMWARE_TYPE_X86BIOS) => "BIOS (legacy)",
        Some(firmware::FIRMWARE_TYPE_EFI64) => "UEFI 64 bit",
        Some(firmware::FIRMWARE_TYPE_EFI32) => "UEFI 32 bit",
        _ => t("sconosciuto", "unknown"),
    };
    boot!(true, "Avviato da {} {} su firmware {}", "Booted by {} {} on {} firmware", bl_name, bl_ver, firmware);

    // Avvio del desktop grafico, dopo un attimo per leggere i messaggi di boot.
    let gui_on = match FRAMEBUFFER.response().and_then(|r| r.framebuffers().first().copied()) {
        Some(fb) => {
            let t0 = interrupts::uptime_ms();
            while interrupts::uptime_ms() < t0 + 200 {
                process::relax();
            }
            schermo::init(fb.address() as *mut u8, fb.width as usize, fb.height as usize);
            gui::start(fb, mouse_ok)
        }
        None => {
            boot!(false, "Il computer non offre uno schermo grafico", "The computer does not offer a graphical screen");
            false
        }
    };
    if gui_on {
        banner();
        schermo::desktop();
        let _ = writeln!(serial::SERIAL.lock(), "[serial] desktop grafico avviato");
    } else {
        boot!(false, "Desktop grafico non disponibile: resto in modalità testo", "Graphical desktop not available: staying in text mode");
    }
    welcome();

    shell::run(shell::BootInfo {
        bootloader: bl_name,
        bootloader_version: bl_ver,
        firmware,
        resolution,
        memmap: entries,
        hhdm,
    })
}

pub fn welcome() {
    kprintln!();
    say!("Benvenuto! Scrivi 'aiuto' e premi Invio per vedere i comandi.", "Welcome! Type 'help' and press Enter to see the commands.");
    kprintln!();
}

pub fn banner() {
    set_color(ACCENT);
    kprintln!("__        __    _                 _   _    ___  ____  ");
    kprintln!("\\ \\      / /__ | |_ __ ___  _   _| |_(_)  / _ \\/ ___| ");
    kprintln!(" \\ \\ /\\ / / _ \\| | '_ ` _ \\| | | | __| | | | | \\___ \\ ");
    kprintln!("  \\ V  V / (_) | | | | | | | |_| | |_| | | |_| |___) |");
    kprintln!("   \\_/\\_/ \\___/|_|_| |_| |_|\\__,_|\\__|_|  \\___/|____/ ");
    set_color(FG);
    say!("versione {} {}", "version {} {}", env!("CARGO_PKG_VERSION"), pagine::tag());
    say!("Scrivi 'aiuto' per i comandi, 'manuale' per la guida completa.", "Type 'help' for the commands, 'manual' for the full guide.");
    kprintln!();
}

pub fn reboot() -> ! {
    serratura::follow(&install::sealed_parts());
    store::flush();
    store::seal();
    esterni::calm(None, true);
    raid::stop();
    unsafe {
        let mut status = x86_64::instructions::port::Port::<u8>::new(0x64);
        for _ in 0..100_000 {
            if status.read() & 0x02 == 0 {
                break;
            }
        }
        status.write(0xFE);
        interrupts::pause_ms(50);
        // I PC senza controller della tastiera si riavviano dal firmware o dal chipset.
        acpi::reset();
        interrupts::pause_ms(50);
        let mut reset = x86_64::instructions::port::Port::<u8>::new(0xCF9);
        reset.write(2);
        reset.write(6);
        interrupts::pause_ms(50);
        #[cfg(target_arch = "x86_64")]
        {
            let empty = x86_64::structures::DescriptorTablePointer { limit: 0, base: x86_64::VirtAddr::zero() };
            x86_64::instructions::tables::lidt(&empty);
            core::arch::asm!("int3");
        }
        #[cfg(target_arch = "aarch64")]
        arm::psci::reset();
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
    schermo::emergency();
    set_color(ERR);
    say!("\n*** PANICO DEL KERNEL ***", "\n*** KERNEL PANIC ***");
    kprintln!("{}", info);
    set_color(FG);
    say!("Il sistema è fermo. Riavvia la macchina virtuale.", "The system has stopped. Restart the virtual machine.");
    halt();
}

pub fn serial_log(args: core::fmt::Arguments) {
    let mut s = serial::SERIAL.lock();
    let _ = s.write_fmt(args);
    let _ = s.write_str("\n");
}
