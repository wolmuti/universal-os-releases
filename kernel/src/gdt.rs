//! Dati per core: GDT, TSS e struttura raggiungibile dal registro GS.
//! I selettori sono gli stessi di Linux: i programmi (Wine in particolare) li danno per scontati.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

pub const MAX_CPUS: usize = 32;
pub const KERNEL_CS: u16 = 0x10;
pub const KERNEL_DS: u16 = 0x18;
pub const USER32_CS: u16 = 0x23;
pub const USER_DS: u16 = 0x2b;
pub const USER_CS: u16 = 0x33;
const TSS_SEL: u16 = 0x40;
/// Prima voce TLS della GDT (tre voci per thread, come Linux).
pub const TLS_FIRST: usize = 12;

#[repr(C, packed(4))]
struct Tss {
    _r0: u32,
    rsp: [u64; 3],
    _r1: u64,
    ist: [u64; 7],
    _r2: u64,
    _r3: u16,
    iomap: u16,
}

const IST_SIZE: usize = 16 * 1024;

/// L'ordine dei primi campi e' usato dall'assembly in process.rs.
#[repr(C, align(64))]
pub struct Cpu {
    pub this: u64,          // gs:0
    pub kernel_rsp: u64,    // gs:8
    pub user_rsp: u64,      // gs:16
    pub id: usize,          // gs:24
    pub current: usize,     // indice del thread in esecuzione
    pub lapic_id: u32,
    pub online: AtomicBool,
    pub idle: AtomicBool,
    pub resched: AtomicBool,
    pub flush: AtomicBool,
    pub active_mm: AtomicU64,
    pub ticks_busy: AtomicU64,
    pub ticks_idle: AtomicU64,
    /// Tempo passato a lavorare, e da quando dura il lavoro in corso (0: a riposo).
    pub busy_ns: AtomicU64,
    pub since: AtomicU64,
    gdt: [u64; 16],
    tss: Tss,
}

const EMPTY: Cpu = Cpu {
    this: 0, kernel_rsp: 0, user_rsp: 0, id: 0, current: 0, lapic_id: 0,
    online: AtomicBool::new(false), idle: AtomicBool::new(false), resched: AtomicBool::new(false), flush: AtomicBool::new(false),
    active_mm: AtomicU64::new(0), ticks_busy: AtomicU64::new(0), ticks_idle: AtomicU64::new(0), busy_ns: AtomicU64::new(0), since: AtomicU64::new(0),
    gdt: [0; 16],
    tss: Tss { _r0: 0, rsp: [0; 3], _r1: 0, ist: [0; 7], _r2: 0, _r3: 0, iomap: 104 },
};
static mut CPUS: [Cpu; MAX_CPUS] = [EMPTY; MAX_CPUS];
pub static NCPU: AtomicUsize = AtomicUsize::new(1);
pub static ONLINE: AtomicU32 = AtomicU32::new(0);

#[allow(static_mut_refs)]
pub fn cpu(i: usize) -> &'static mut Cpu {
    unsafe { &mut CPUS[i] }
}
#[inline]
pub fn this() -> &'static mut Cpu {
    let p: u64;
    unsafe { asm!("mov {}, gs:[0]", out(reg) p, options(nostack, preserves_flags, readonly)) };
    unsafe { &mut *(p as *mut Cpu) }
}

pub fn wrmsr(r: u32, v: u64) {
    unsafe { asm!("wrmsr", in("ecx") r, in("eax") v as u32, in("edx") (v >> 32) as u32, options(nostack, preserves_flags)) };
}
pub fn rdmsr(r: u32) -> u64 {
    let (a, d): (u32, u32);
    unsafe { asm!("rdmsr", in("ecx") r, out("eax") a, out("edx") d, options(nostack, preserves_flags)) };
    a as u64 | (d as u64) << 32
}
pub const FS_BASE: u32 = 0xC000_0100;
pub const GS_BASE: u32 = 0xC000_0101;
pub const KERNEL_GS_BASE: u32 = 0xC000_0102;

pub fn set_kernel_stack(top: u64) {
    let c = this();
    c.kernel_rsp = top;
    c.tss.rsp[0] = top;
}

/// Carica i descrittori TLS del thread nella GDT di questo core.
/// Descrittore di segmento da un `struct user_desc` di Linux; 0 se e' vuoto.
pub fn user_desc(d: &[u32; 4]) -> u64 {
    let (base, limit, f) = (d[1] as u64, d[2] as u64, d[3] as u64);
    // f: bit0 32 bit, 1-2 tipo, 3 sola lettura, 4 limite in pagine, 5 assente, 6 utilizzabile
    if f & 0x28 == 0x28 && base == 0 && limit == 0 {
        return 0;
    }
    let ty = 0x10 | (f >> 1 & 3) << 2 | (!f >> 3 & 1) << 1 | 1;
    limit & 0xFFFF | (base & 0xFF_FFFF) << 16 | ty << 40 | 3 << 45 | (!f >> 5 & 1) << 47 | (limit >> 16 & 0xF) << 48 | (f >> 6 & 1) << 52 | (f & 1) << 54 | (f >> 4 & 1) << 55 | (base >> 24 & 0xFF) << 56
}

pub fn load_tls(d: &[u64; 3]) {
    this().gdt[TLS_FIRST..TLS_FIRST + 3].copy_from_slice(d);
}

/// Prepara GDT, TSS, GS e le funzioni della CPU usate dal kernel. Una volta per core.
pub fn init(id: usize, lapic_id: u32) {
    let c = cpu(id);
    c.this = c as *const Cpu as u64;
    c.id = id;
    c.lapic_id = lapic_id;
    static mut IST: [[[u8; IST_SIZE]; 2]; MAX_CPUS] = [[[0; IST_SIZE]; 2]; MAX_CPUS];
    for i in 0..2 {
        c.tss.ist[i] = (&raw const IST as u64) + ((id * 2 + i + 1) * IST_SIZE) as u64;
    }
    let t = &raw const c.tss as u64;
    let lim = core::mem::size_of::<Tss>() as u64 - 1;
    c.gdt = [0; 16];
    c.gdt[1] = 0x00cf_9b00_0000_ffff; // codice kernel a 32 bit (non usato)
    c.gdt[2] = 0x00af_9b00_0000_ffff; // codice kernel
    c.gdt[3] = 0x00cf_9300_0000_ffff; // dati kernel
    c.gdt[4] = 0x00cf_fb00_0000_ffff; // codice utente a 32 bit
    c.gdt[5] = 0x00cf_f300_0000_ffff; // dati utente
    c.gdt[6] = 0x00af_fb00_0000_ffff; // codice utente a 64 bit
    c.gdt[8] = lim & 0xFFFF | (t & 0xFF_FFFF) << 16 | 0x89 << 40 | (t >> 24 & 0xFF) << 56;
    c.gdt[9] = t >> 32;
    #[repr(C, packed)]
    struct Ptr(u16, u64);
    let p = Ptr(127, c.gdt.as_ptr() as u64);
    unsafe {
        asm!(
            "lgdt [{p}]",
            "push {cs}", "lea {t}, [rip + 2f]", "push {t}", "retfq", "2:",
            "mov ds, {ds:x}", "mov es, {ds:x}", "mov ss, {ds:x}",
            "xor {t:e}, {t:e}", "mov fs, {t:x}", "mov gs, {t:x}",
            "ltr {tss:x}",
            p = in(reg) &p, cs = const KERNEL_CS as u64, t = out(reg) _, ds = in(reg) KERNEL_DS as u32, tss = in(reg) TSS_SEL as u32,
        );
    }
    wrmsr(GS_BASE, c.this);
    wrmsr(KERNEL_GS_BASE, 0);
    cpu_features();
    c.online.store(true, Ordering::Release);
    ONLINE.fetch_add(1, Ordering::AcqRel);
}

/// Dimensione dell'area xsave (0 = si usa fxsave).
pub static XSAVE: AtomicUsize = AtomicUsize::new(0);
pub static XCR0: AtomicU64 = AtomicU64::new(0);
pub static FSGSBASE: AtomicBool = AtomicBool::new(false);

fn cpu_features() {
    use crate::arch::{cpuid as __cpuid, cpuid_count as __cpuid_count};
    let f1 = __cpuid(1);
    let f7 = if __cpuid(0).eax >= 7 { __cpuid_count(7, 0).ebx } else { 0 };
    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0);
        cr0 = (cr0 | 1 << 1 | 1 << 5 | 1 << 16) & !(1 << 2 | 1 << 3); // MP, NE, WP; niente emulazione
        asm!("mov cr0, {}", in(reg) cr0);
        let mut cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4);
        cr4 |= 1 << 9 | 1 << 10; // SSE
        cr4 &= !(1 << 7 | 1 << 20 | 1 << 21); // niente pagine globali, SMEP o SMAP
        if f7 & 1 != 0 {
            cr4 |= 1 << 16;
            FSGSBASE.store(true, Ordering::Relaxed);
        }
        if f1.ecx & (1 << 26) != 0 {
            cr4 |= 1 << 18;
        }
        asm!("mov cr4, {}", in(reg) cr4);
        if f1.ecx & (1 << 26) != 0 {
            let avx = __cpuid_count(13, 0).eax & 4 != 0 && f1.ecx & (1 << 28) != 0;
            let x: u32 = if avx { 7 } else { 3 };
            asm!("xsetbv", in("ecx") 0, in("eax") x, in("edx") 0);
            XCR0.store(x as u64, Ordering::Relaxed);
            XSAVE.store(__cpuid_count(13, 0).ebx as usize, Ordering::Relaxed);
        }
    }
    // NX e chiamate di sistema veloci (istruzione syscall).
    wrmsr(0xC000_0080, rdmsr(0xC000_0080) | 1 | 1 << 11);
    wrmsr(0xC000_0081, (KERNEL_CS as u64) << 32 | (0x23u64) << 48);
    wrmsr(0xC000_0082, crate::process::syscall_entry as *const () as u64);
    wrmsr(0xC000_0084, 0x4_7700); // IF, TF, DF, AC, NT... azzerati all'ingresso
}
