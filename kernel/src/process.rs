//! Processi, thread, scheduler e ingressi nel kernel (interrupt, eccezioni, syscall).
//!
//! Il thread 0 e' il ciclo principale del kernel (desktop, rete, terminale). Ogni core ha un
//! thread di riposo. I processi hanno uno spazio di indirizzamento proprio; i thread di un
//! processo lo condividono. Quando un processo finisce, la sua memoria viene recuperata.

use crate::gdt::{self, MAX_CPUS, this};
use crate::interrupts;
use crate::mm::{self, Fault, Mm, MmRef};
use crate::paging;
use crate::signal::{self, SigInfo, SigState};
use crate::smp::{self, Bkl};
use crate::time::mono_ns;
use crate::{errno, memory};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::{String, ToString};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
#[cfg(target_arch = "x86_64")]
use core::arch::naked_asm;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

#[cfg(target_arch = "aarch64")]
#[path = "arm/processo.rs"]
mod arco;
#[cfg(target_arch = "aarch64")]
pub use arco::{Fpu, Regs, inherit, launch, reset_cpu_state, spawn};
#[cfg(target_arch = "aarch64")]
pub(crate) use arco::trap_rust;
#[cfg(target_arch = "aarch64")]
use arco::{arch_in, arch_out, setup_kthread, switch_stack};

/// Registri salvati all'ingresso nel kernel, nell'ordine in cui stanno sullo stack.
#[cfg(target_arch = "x86_64")]
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Regs {
    pub r15: u64, pub r14: u64, pub r13: u64, pub r12: u64,
    pub r11: u64, pub r10: u64, pub r9: u64, pub r8: u64,
    pub rbp: u64, pub rdi: u64, pub rsi: u64, pub rdx: u64,
    pub rcx: u64, pub rbx: u64, pub rax: u64,
    /// Numero dell'interrupt e codice di errore (o rax originale per le syscall).
    pub vector: u64, pub orig: u64,
    pub rip: u64, pub cs: u64, pub rflags: u64, pub rsp: u64, pub ss: u64,
}

#[cfg(target_arch = "x86_64")]
impl Regs {
    /// Registri di un programma che parte da `entry` con lo stack `sp`.
    pub fn user(entry: u64, sp: u64, bits32: bool) -> Regs {
        Regs { rip: entry, rsp: sp, cs: if bits32 { gdt::USER32_CS } else { gdt::USER_CS } as u64, ss: gdt::USER_DS as u64, rflags: 0x202, ..Default::default() }
    }
    #[inline]
    pub fn args(&self) -> [u64; 6] {
        [self.rdi, self.rsi, self.rdx, self.r10, self.r8, self.r9]
    }
    #[inline]
    pub fn ret(&self) -> u64 {
        self.rax
    }
    #[inline]
    pub fn set_ret(&mut self, v: u64) {
        self.rax = v;
    }
    #[inline]
    pub fn ip(&self) -> u64 {
        self.rip
    }
    #[inline]
    pub fn stack(&self) -> u64 {
        self.rsp
    }
    #[inline]
    pub fn set_stack(&mut self, v: u64) {
        self.rsp = v;
    }
    /// Fa ripetere la chiamata di sistema interrotta.
    pub fn restart(&mut self) {
        self.rax = self.orig;
        self.rip -= 2;
    }
}

pub const V_SYSCALL: u64 = 0x100;
/// Chiamata di sistema da un programma a 32 bit.
pub const V_INT80: u64 = 0x101;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Ready,
    Running,
    Blocked,
    Dead,
}

const KSTACK_ORDER: usize = 3; // 32 KiB
const KSTACK: u64 = 4096 << KSTACK_ORDER;
const SLICE: u32 = 4;
pub const NO_DEADLINE: u64 = u64::MAX;

pub struct Thread {
    pub tid: u32,
    pub slot: usize,
    pub proc: Option<Arc<Process>>,
    pub state: State,
    pub name: [u8; 16],
    kstack: u64,
    krsp: u64,
    pub fs_base: u64,
    pub gs_base: u64,
    pub sel: [u16; 4],
    pub tls: [u64; 3],
    fpu: Box<Fpu>,
    pub sigmask: u64,
    /// Segnali aspettati con sigwait: arrivano anche se il programma li ignora.
    pub awaited: u64,
    pub saved_mask: Option<u64>,
    pub sig: SigState,
    pub altstack: (u64, u64, u32),
    pub clear_tid: u64,
    pub robust: u64,
    /// Numero dell'attesa corrente: le registrazioni vecchie nelle code non contano.
    pub seq: u64,
    pub deadline: u64,
    timed_out: bool,
    slice: u32,
    pub ticks: u64,
    pub cpu_ns: u64,
    switched_in: u64,
    pub syscalls: u64,
    pub killed: bool,
    pub vfork_done: Option<Arc<WaitQueue>>,
    pub uaddr_futex: u64,
    /// Filtri sulle chiamate di sistema (seccomp.rs).
    pub seccomp: Option<Arc<crate::seccomp::Filter>>,
}

/// Stato di x87/SSE/AVX, allineato a 64 byte.
#[cfg(target_arch = "x86_64")]
#[repr(C, align(64))]
pub struct Fpu(pub [u8; 2752]);

#[cfg(target_arch = "x86_64")]
impl Fpu {
    fn fresh() -> Box<Fpu> {
        let mut f = Box::new(Fpu([0; 2752]));
        f.0[0..2].copy_from_slice(&0x37Fu16.to_le_bytes());
        f.0[24..28].copy_from_slice(&0x1F80u32.to_le_bytes());
        f.0[512..520].copy_from_slice(&3u64.to_le_bytes()); // XSTATE_BV
        f
    }
    fn save(&mut self) {
        unsafe {
            if gdt::XSAVE.load(Ordering::Relaxed) != 0 {
                core::arch::asm!("xsave64 [{}]", in(reg) self, in("eax") u32::MAX, in("edx") u32::MAX, options(nostack));
            } else {
                core::arch::asm!("fxsave64 [{}]", in(reg) self, options(nostack));
            }
        }
    }
    fn load(&self) {
        unsafe {
            if gdt::XSAVE.load(Ordering::Relaxed) != 0 {
                core::arch::asm!("xrstor64 [{}]", in(reg) self, in("eax") u32::MAX, in("edx") u32::MAX, options(nostack));
            } else {
                core::arch::asm!("fxrstor64 [{}]", in(reg) self, options(nostack));
            }
        }
    }
}

/// Copia lo stato FPU del thread corrente dai registri / nei registri (per i segnali).
pub fn fpu_sync_out() -> &'static mut [u8] {
    let t = current();
    t.fpu.save();
    &mut t.fpu.0
}
pub fn fpu_sync_in() {
    current().fpu.load();
}

pub struct Files {
    pub fds: Vec<Option<(Arc<crate::file::File>, bool)>>,
}

pub struct Proc {
    pub ppid: u32,
    pub pgid: u32,
    pub sid: u32,
    pub name: String,
    pub exe: String,
    pub cmdline: Vec<u8>,
    pub mm: Option<MmRef>,
    pub files: Arc<Bkl<Files>>,
    pub cwd: Arc<crate::fs::Node>,
    /// La radice vista dal processo, se diversa da quella del sistema (chroot).
    pub root: Option<Arc<crate::fs::Node>>,
    pub umask: u32,
    pub uid: u32,
    pub gid: u32,
    pub actions: Arc<Bkl<[signal::Action; 65]>>,
    pub sig: SigState,
    pub threads: Vec<usize>,
    pub exiting: bool,
    pub zombie: bool,
    pub code: i32,
    pub native: bool,
    pub started: u64,
    pub dead_ns: u64,
    pub rlimit: [(u64, u64); 16],
    pub itimer: (u64, u64),
    pub alarm_seq: u64,
    pub exit_signal: i32,
    pub tty: Option<Arc<crate::tty::Pty>>,
    pub timers: Vec<Option<PosixTimer>>,
    pub dumpable: u32,
    pub subreaper: bool,
    pub io: (u64, u64),
    /// Byte scambiati con Internet.
    pub net: u64,
    /// Il programma a cui appartiene, per i permessi (vedi guardia.rs).
    pub app: Option<Arc<crate::guardia::App>>,
    /// Rinuncia a nuovi privilegi: serve per i filtri di seccomp.rs.
    pub no_new_privs: bool,
    /// Fa parte di Android completo: utenti e gruppi veri, e il suo init ha il numero 1.
    pub droid: bool,
    /// Utente reale, quando e' diverso da quello effettivo (solo Android).
    pub ruid: u32,
    pub groups: Vec<u32>,
    pub caps: Caps,
    pub sp: Spazi,
}

/// Capacita' dei processi di Android: le leggono e le cambiano init e zygote.
#[derive(Clone, Copy)]
pub struct Caps {
    pub eff: u64,
    pub perm: u64,
    pub inh: u64,
    pub amb: u64,
    /// Restano dopo setuid.
    pub keep: bool,
}
pub const ALL_CAPS: u64 = (1 << 41) - 1;
impl Caps {
    pub const NONE: Caps = Caps { eff: 0, perm: 0, inh: 0, amb: 0, keep: false };
    pub const FULL: Caps = Caps { eff: ALL_CAPS, perm: ALL_CAPS, inh: 0, amb: 0, keep: false };
}

/// Spazi isolati di un processo (clone e unshare con CLONE_NEW...): li usano i programmi che chiudono
/// in un recinto le loro parti esposte a Internet. Un processo isolato non guadagna mai nulla sul sistema:
/// utente e capacita' qui dentro valgono solo come li vede lui.
#[derive(Clone, Copy)]
pub struct Spazi {
    /// Il primo processo del suo spazio dei processi, che lui vede col numero 1; 0 se non e' isolato.
    pub init: u32,
    /// Ha chiesto uno spazio dei processi nuovo per i prossimi figli.
    pub prossimo: bool,
    /// Senza rete.
    pub rete: bool,
    /// Ha un suo spazio degli utenti: `uid`, `gid` e `caps` sono quelli che vede.
    pub utente: bool,
    pub uid: u32,
    pub gid: u32,
    pub caps: Caps,
    /// Gruppo di processi che condividono cartella corrente e radice (CLONE_FS); 0 = nessuno.
    pub fs: u32,
    /// Utente e gruppo come li vede lo spazio di fuori: servono a leggere le tabelle uid_map e gid_map.
    pub fuori: (u32, u32),
    /// Tabelle gia' scritte: 1 utenti, 2 gruppi.
    pub scritte: u8,
    /// La radice scelta (chroot) e' stretta: non mostra nemmeno le cartelle in comune col sistema.
    pub stretta: bool,
    /// Ha un suo spazio dei montaggi.
    pub monta: u32,
    /// I montaggi in cui si trovano la sua radice e la sua cartella corrente (u32::MAX = non si sa).
    pub radice_m: u32,
    pub cwd_m: u32,
}
impl Proc {
    /// Entra in uno spazio degli utenti nuovo: finche' non scrive le tabelle e' "nessuno".
    pub fn new_user_space(&mut self) {
        let s = &mut self.sp;
        s.fuori = if s.utente { (s.uid, s.gid) } else { (self.uid, self.gid) };
        (s.utente, s.uid, s.gid, s.caps, s.scritte) = (true, 65534, 65534, Caps::FULL, 0);
    }
}
impl Spazi {
    pub const NONE: Spazi = Spazi { init: 0, prossimo: false, rete: false, utente: false, uid: 0, gid: 0, caps: Caps::NONE, fs: 0, fuori: (0, 0), scritte: 0, stretta: false, monta: 0, radice_m: 0, cwd_m: 0 };
}
pub static FS_GROUP: AtomicU32 = AtomicU32::new(1);

/// Il numero vero del processo che chi chiama vede come `pid`.
pub fn real_pid(pid: u32) -> u32 {
    if pid != 1 || this().current == 0 {
        return pid;
    }
    match current().proc.as_ref() {
        Some(p) => {
            let p = p.p.g();
            if p.sp.init != 0 { p.sp.init } else if p.droid { DROID.load(Ordering::Relaxed) } else { pid }
        }
        None => pid,
    }
}

/// L'init di Android: per i processi della sua radice e' il numero 1.
pub static DROID: AtomicU32 = AtomicU32::new(0);

/// Il numero con cui un processo di Android vede `pid`.
pub fn seen_pid(pid: u32) -> u32 {
    let p = proc();
    if pid != 0 && (pid == p.sp.init || pid == DROID.load(Ordering::Relaxed) && p.droid) { 1 } else { pid }
}

#[derive(Clone, Copy)]
pub struct PosixTimer {
    pub sig: i32,
    pub value: u64,
    pub tid: u32,
    pub next: u64,
    pub interval: u64,
}

pub struct Process {
    pub pid: u32,
    pub p: Bkl<Proc>,
    pub child_wq: WaitQueue,
    pub exit_wq: WaitQueue,
}

static THREADS: Bkl<Vec<Option<Box<Thread>>>> = Bkl::new(Vec::new());
static TIDS: Bkl<BTreeMap<u32, usize>> = Bkl::new(BTreeMap::new());
pub static PROCS: Bkl<BTreeMap<u32, Arc<Process>>> = Bkl::new(BTreeMap::new());
static HIGH: Bkl<VecDeque<usize>> = Bkl::new(VecDeque::new());
static LOW: Bkl<VecDeque<usize>> = Bkl::new(VecDeque::new());
static TIMERS: Bkl<BTreeSet<(u64, usize, u64)>> = Bkl::new(BTreeSet::new());
static NEXT_TIMER: AtomicU64 = AtomicU64::new(NO_DEADLINE);
static RUNNABLE: AtomicUsize = AtomicUsize::new(0);
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);
pub static SWITCHES: AtomicU64 = AtomicU64::new(0);
/// Stack di thread terminati, da liberare quando nessuno ci sta piu' sopra.
static DEAD: Bkl<Vec<Box<Thread>>> = Bkl::new(Vec::new());
static IDLE: Bkl<[usize; MAX_CPUS]> = Bkl::new([0; MAX_CPUS]);
static MAIN_WAKE: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);

impl Thread {
    /// Tempo di processore usato, compreso il turno in corso.
    pub fn running_ns(&self) -> u64 {
        self.cpu_ns + if self.state == State::Running { mono_ns().saturating_sub(self.switched_in) } else { 0 }
    }
}

pub fn thread(slot: usize) -> Option<&'static mut Thread> {
    THREADS.g().get_mut(slot)?.as_deref_mut().map(|t| unsafe { &mut *(t as *mut Thread) })
}
pub fn current() -> &'static mut Thread {
    thread(this().current).expect("thread corrente")
}
pub fn cur_proc() -> &'static Arc<Process> {
    current().proc.as_ref().expect("processo corrente")
}
pub fn proc() -> &'static mut Proc {
    unsafe { &mut *(cur_proc().p.g() as *mut Proc) }
}
pub fn by_tid(tid: u32) -> Option<&'static mut Thread> {
    TIDS.g().get(&real_pid(tid)).and_then(|s| thread(*s))
}
pub fn by_pid(pid: u32) -> Option<Arc<Process>> {
    let pid = real_pid(pid);
    PROCS.g().get(&pid).cloned()
}

/// Per lo sviluppo: nome, stato e registri dei thread fermi di un processo.
pub fn threads_of(p: &Process) -> Vec<(String, State, Regs)> {
    let f = |&s: &usize| {
        let t = thread(s)?;
        let r = unsafe { *((paging::phys_to_virt(t.kstack) as u64 + KSTACK - core::mem::size_of::<Regs>() as u64) as *const Regs) };
        Some((String::from_utf8_lossy(&t.name).trim_end_matches('\0').into(), t.state, r))
    };
    p.p.g().threads.iter().filter_map(f).collect()
}

fn new_thread(name: &str, proc: Option<Arc<Process>>, stack: bool) -> Option<&'static mut Thread> {
    let kstack = if stack { memory::alloc_order(KSTACK_ORDER)? } else { 0 };
    let tid = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let v = THREADS.g();
    let slot = match v.iter().position(|t| t.is_none()) {
        Some(i) => i,
        None => {
            v.push(None);
            v.len() - 1
        }
    };
    let mut n = [0u8; 16];
    let b = name.as_bytes();
    let l = b.len().min(15);
    n[..l].copy_from_slice(&b[..l]);
    v[slot] = Some(Box::new(Thread {
        tid, slot, proc, state: State::Blocked, name: n, kstack, krsp: 0, fs_base: 0, gs_base: 0, sel: [0; 4], tls: [0; 3],
        fpu: Fpu::fresh(), sigmask: 0, awaited: 0, saved_mask: None, sig: SigState::new(), altstack: (0, 0, 2), clear_tid: 0, robust: 0,
        seq: 0, deadline: NO_DEADLINE, timed_out: false, slice: SLICE, ticks: 0, cpu_ns: 0, switched_in: 0, syscalls: 0,
        killed: false, vfork_done: None, uaddr_futex: 0, seccomp: None,
    }));
    TIDS.g().insert(tid, slot);
    thread(slot)
}

/// Trasforma il flusso di avvio nel thread principale del kernel.
pub fn init() {
    NEXT_ID.store(0, Ordering::Relaxed);
    let t = new_thread("kernel", None, false).unwrap();
    t.state = State::Running;
    let slot = t.slot;
    this().current = slot;
    prepare_idle(0);
}

pub fn prepare_idle(cpu: usize) {
    smp::with_bkl(|| {
        let t = new_thread("riposo", None, true).unwrap();
        t.state = State::Ready;
        TIDS.g().remove(&t.tid);
        IDLE.g()[cpu] = t.slot;
        if cpu != 0 {
            gdt::cpu(cpu).current = t.slot;
        } else {
            setup_kthread(t, idle_main);
        }
    })
}

#[cfg(target_arch = "x86_64")]
fn setup_kthread(t: &mut Thread, f: extern "C" fn() -> !) {
    // Lo stack iniziale imita quello lasciato da switch_stack.
    let top = paging::phys_to_virt(t.kstack) as u64 + KSTACK;
    let sp = (top - 8 * 9) as *mut u64;
    unsafe {
        for i in 0..6 {
            *sp.add(i) = 0;
        }
        *sp.add(6) = kthread_start as *const () as u64;
        *sp.add(7) = f as *const () as u64;
        *sp.add(8) = 0;
    }
    t.krsp = sp as u64;
}

/// Ingresso degli altri core: diventano il proprio thread di riposo.
pub fn enter_idle(_cpu: usize) -> ! {
    idle_main()
}

extern "C" fn idle_main() -> ! {
    let c = this();
    if smp::owned() {
        smp::unlock();
    }
    loop {
        x86_64::instructions::interrupts::disable();
        c.active_mm.store(0, Ordering::Release);
        c.idle.store(true, Ordering::Release);
        let due = c.id == 0 && mono_ns() >= NEXT_TIMER.load(Ordering::Acquire);
        if READY.load(Ordering::Acquire) && (RUNNABLE.load(Ordering::Acquire) > 0 || due || c.resched.load(Ordering::Relaxed) && c.id == 0) {
            c.idle.store(false, Ordering::Release);
            c.resched.store(false, Ordering::Relaxed);
            smp::lock();
            run_timers();
            if RUNNABLE.load(Ordering::Relaxed) > 0 {
                current().state = State::Ready;
                schedule();
            }
            smp::unlock();
            continue;
        }
        smp::ack_flush();
        if crate::energia::asleep() {
            smp::deep_idle();
        } else {
            x86_64::instructions::interrupts::enable_and_hlt();
        }
    }
}

// ---------------- scheduler ----------------

fn enqueue(slot: usize, high: bool) {
    if high { HIGH.g().push_back(slot) } else { LOW.g().push_back(slot) }
    let before = RUNNABLE.fetch_add(1, Ordering::AcqRel);
    // Un core a riposo che sveglia un solo thread lo esegue da se': chiamarne un altro costa a tutti e due.
    if before > 0 || this().current != IDLE.g()[this().id] {
        smp::kick_idle();
    }
}

fn pick() -> Option<usize> {
    static STREAK: AtomicU32 = AtomicU32::new(0);
    let (h, l) = (HIGH.g(), LOW.g());
    let s = if !h.is_empty() && (l.is_empty() || STREAK.fetch_add(1, Ordering::Relaxed) % 6 != 5) { h.pop_front() } else { l.pop_front() };
    if s.is_some() {
        RUNNABLE.fetch_sub(1, Ordering::AcqRel);
    }
    s
}

/// Rende pronto un thread bloccato.
pub fn wake(slot: usize) {
    if let Some(t) = thread(slot) {
        if t.state == State::Blocked {
            t.state = State::Ready;
            if t.deadline != NO_DEADLINE {
                TIMERS.g().remove(&(t.deadline, slot, t.seq));
                t.deadline = NO_DEADLINE;
            }
            enqueue(slot, true);
        }
    }
}

fn run_timers() {
    let now = mono_ns();
    if now < NEXT_TIMER.load(Ordering::Relaxed) {
        return;
    }
    crate::schede::wake();
    crate::energia::wake();
    let q = TIMERS.g();
    while let Some(&(d, slot, seq)) = q.first() {
        if d > now {
            break;
        }
        q.pop_first();
        if slot == usize::MAX {
            signal::alarm(seq as u32);
            continue;
        }
        if slot == usize::MAX - 1 {
            crate::file::timerfd_fire(seq);
            continue;
        }
        if let Some(t) = thread(slot) {
            if t.seq == seq && t.state == State::Blocked {
                t.timed_out = true;
                t.deadline = NO_DEADLINE;
                t.state = State::Ready;
                enqueue(slot, true);
            }
        }
    }
    NEXT_TIMER.store(q.first().map(|x| x.0).unwrap_or(NO_DEADLINE), Ordering::Release);
}

fn add_timer(d: u64, slot: usize, seq: u64) {
    TIMERS.g().insert((d, slot, seq));
    NEXT_TIMER.fetch_min(d, Ordering::AcqRel);
}
/// Sveglia per i timer di un processo.
pub fn add_alarm(d: u64, pid: u32) {
    add_timer(d, usize::MAX, pid as u64);
}

pub fn add_timerfd(d: u64, id: u64) {
    add_timer(d, usize::MAX - 1, id);
}

/// Passa a un altro thread. Il chiamante possiede il BKL e ha gia' cambiato il proprio stato.
/// Thread fermi mentre il computer dorme.
static PARKED: Bkl<Vec<usize>> = Bkl::new(Vec::new());
fn freezes(t: &Thread) -> bool {
    crate::energia::asleep() && t.proc.as_ref().is_some_and(|p| !crate::energia::awake(p.pid))
}
/// Al risveglio ripartono tutti.
pub fn thaw() {
    for s in core::mem::take(PARKED.g()) {
        enqueue(s, false);
    }
}

fn schedule() {
    let c = this();
    let prev_slot = c.current;
    let prev = thread(prev_slot).unwrap();
    let idle = IDLE.g()[c.id];
    if prev.state == State::Running && prev_slot != idle && freezes(prev) {
        prev.state = State::Ready;
        PARKED.g().push(prev_slot);
    }
    loop {
        let next_slot = match pick() {
            Some(s) => s,
            None if prev.state == State::Running => return,
            None => idle,
        };
        if next_slot == prev_slot {
            prev.state = State::Running;
            return;
        }
        let Some(next) = thread(next_slot) else { continue };
        if next_slot != idle && next.state != State::Ready {
            continue;
        }
        if next_slot != idle && freezes(next) {
            PARKED.g().push(next_slot);
            continue;
        }
        if prev.state == State::Running {
            prev.state = State::Ready;
            if prev_slot != idle {
                enqueue(prev_slot, false);
            }
        }
        switch(prev, next);
        return;
    }
}

/// Lo stato del processore che appartiene al programma (virgola mobile, registri del thread) esce dal core...
#[cfg(target_arch = "x86_64")]
fn arch_out(prev: &mut Thread) {
    prev.fpu.save();
    prev.fs_base = gdt::rdmsr(gdt::FS_BASE);
    prev.gs_base = gdt::rdmsr(gdt::KERNEL_GS_BASE);
    unsafe {
        core::arch::asm!("mov {0:x}, ds", "mov {1:x}, es", "mov {2:x}, fs", "mov {3:x}, gs",
            out(reg) prev.sel[0], out(reg) prev.sel[1], out(reg) prev.sel[2], out(reg) prev.sel[3], options(nostack, preserves_flags));
    }
}
/// ... e ci rientra.
#[cfg(target_arch = "x86_64")]
fn arch_in(next: &mut Thread) {
    gdt::load_tls(&next.tls);
    load_segments(next);
    next.fpu.load();
}

fn switch(prev: &mut Thread, next: &mut Thread) {
    let c = this();
    let now = mono_ns();
    prev.cpu_ns += now - prev.switched_in.min(now);
    let rest = IDLE.g()[c.id];
    if prev.slot != rest {
        c.busy_ns.fetch_add(now - prev.switched_in.min(now), Ordering::Relaxed);
    }
    c.since.store(if next.slot != rest { now.max(1) } else { 0 }, Ordering::Relaxed);
    if prev.proc.is_some() && prev.state != State::Dead {
        arch_out(prev);
    }
    if next.proc.is_some() {
        STIRRED.store(now, Ordering::Relaxed);
    }
    next.state = State::Running;
    next.slice = SLICE;
    next.switched_in = now;
    c.current = next.slot;
    if next.kstack != 0 {
        gdt::set_kernel_stack(paging::phys_to_virt(next.kstack) as u64 + KSTACK);
    }
    match next.proc.as_ref().and_then(|p| p.p.g().mm.as_ref()) {
        Some(mm) => {
            let m = mm.g().pml4;
            c.active_mm.store(m, Ordering::SeqCst);
            if paging::read_cr3() & paging::ADDR != m {
                paging::write_cr3(m);
            }
        }
        None => {
            c.active_mm.store(0, Ordering::SeqCst);
            if paging::read_cr3() & paging::ADDR != paging::kernel_pml4() {
                paging::write_cr3(paging::kernel_pml4());
            }
        }
    }
    if next.proc.is_some() {
        arch_in(next);
    }
    SWITCHES.fetch_add(1, Ordering::Relaxed);
    unsafe { switch_stack(&mut prev.krsp, next.krsp) };
    finish_switch();
}

#[cfg(target_arch = "x86_64")]
fn load_segments(t: &Thread) {
    let gs = this().this;
    unsafe {
        core::arch::asm!("mov ds, {0:x}", "mov es, {1:x}", "mov fs, {2:x}", "mov gs, {3:x}",
            in(reg) t.sel[0] as u32, in(reg) t.sel[1] as u32, in(reg) t.sel[2] as u32, in(reg) t.sel[3] as u32, options(nostack, preserves_flags));
    }
    gdt::wrmsr(gdt::GS_BASE, gs);
    gdt::wrmsr(gdt::FS_BASE, t.fs_base);
    gdt::wrmsr(gdt::KERNEL_GS_BASE, t.gs_base);
}

/// Ricarica i descrittori TLS del thread corrente dopo set_thread_area.
#[cfg(target_arch = "x86_64")]
pub fn reload_tls() {
    let t = current();
    gdt::load_tls(&t.tls);
}

fn finish_switch() {
    let me = this().current;
    let d = DEAD.g();
    let mut i = 0;
    while i < d.len() {
        if d[i].slot != me {
            let t = d.swap_remove(i);
            memory::free_order(t.kstack, KSTACK_ORDER);
        } else {
            i += 1;
        }
    }
}

#[unsafe(naked)]
#[cfg(target_arch = "x86_64")]
unsafe extern "C" fn switch_stack(save: *mut u64, to: u64) {
    naked_asm!(
        "push rbx", "push rbp", "push r12", "push r13", "push r14", "push r15",
        "mov [rdi], rsp", "mov rsp, rsi",
        "pop r15", "pop r14", "pop r13", "pop r12", "pop rbp", "pop rbx", "ret",
    )
}

pub(crate) extern "C" fn after_switch() {
    finish_switch();
}

#[unsafe(naked)]
#[cfg(target_arch = "x86_64")]
extern "C" fn kthread_start() {
    naked_asm!("call {f}", "pop rax", "add rsp, 8", "and rsp, -16", "call rax", "ud2", f = sym after_switch)
}

/// Primo ritorno in modalita' utente di un thread nuovo: sullo stack ci sono gia' i registri.
#[unsafe(naked)]
#[cfg(target_arch = "x86_64")]
extern "C" fn user_start() {
    naked_asm!("call {f}", "mov rdi, rsp", "call {x}", "jmp {r}", f = sym after_switch, x = sym user_exit, r = sym trap_return)
}

pub(crate) extern "C" fn user_exit(regs: &mut Regs) {
    exit_to_user(regs);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    Event,
    Timeout,
    Signal,
}

/// Prepara un'attesa: da qui in poi le code possono registrare questo thread.
pub fn begin_wait() -> (usize, u64) {
    let t = current();
    t.seq = NEXT_SEQ.fetch_add(1, Ordering::Relaxed);
    t.timed_out = false;
    (t.slot, t.seq)
}

/// Blocca il thread corrente fino a un evento, alla scadenza (tempo monotono) o a un segnale.
pub fn block(deadline: u64) -> Wake {
    let t = current();
    if t.proc.is_some() && signal::interrupted(t) {
        t.seq = 0;
        return Wake::Signal;
    }
    t.state = State::Blocked;
    if deadline != NO_DEADLINE {
        t.deadline = deadline;
        add_timer(deadline, t.slot, t.seq);
    }
    schedule();
    let t = current();
    t.seq = 0;
    if t.timed_out {
        Wake::Timeout
    } else if t.proc.is_some() && signal::interrupted(t) {
        Wake::Signal
    } else {
        Wake::Event
    }
}

pub fn yield_now() {
    current().state = State::Running;
    run_timers();
    schedule();
}

/// Coda di thread in attesa di un evento.
pub struct WaitQueue {
    list: Bkl<Vec<(usize, u64)>>,
    /// Cresce a ogni evento: serve a epoll in modalita' "edge".
    pub events: AtomicU64,
}

impl WaitQueue {
    pub const fn new() -> Self {
        WaitQueue { list: Bkl::new(Vec::new()), events: AtomicU64::new(1) }
    }
    pub fn add(&self, w: (usize, u64)) {
        let l = self.list.g();
        if l.len() > 32 {
            l.retain(|(s, q)| thread(*s).map(|t| t.seq == *q).unwrap_or(false));
        }
        l.push(w);
    }
    pub fn wake_all(&self) {
        self.events.fetch_add(1, Ordering::Relaxed);
        for (s, q) in core::mem::take(self.list.g()) {
            if thread(s).map(|t| t.seq == q).unwrap_or(false) {
                wake(s);
            }
        }
    }
    /// Aspetta che `cond` diventi vera.
    pub fn wait(&self, deadline: u64, mut cond: impl FnMut() -> bool) -> Wake {
        loop {
            if cond() {
                return Wake::Event;
            }
            let w = begin_wait();
            self.add(w);
            match block(deadline) {
                Wake::Event => {}
                Wake::Timeout => return if cond() { Wake::Event } else { Wake::Timeout },
                Wake::Signal => return if cond() { Wake::Event } else { Wake::Signal },
            }
        }
    }
}

/// L'ultima volta che e' successo qualcosa: un tasto, un pacchetto, un programma al lavoro.
static STIRRED: AtomicU64 = AtomicU64::new(0);
pub fn stir() {
    STIRRED.store(mono_ns(), Ordering::Relaxed);
}
/// Ogni quanto gira il ciclo principale. Quando da un po' non succede niente il timer rallenta: in una
/// macchina virtuale ogni battito costa anche al server che la ospita.
fn pace() -> u64 {
    static CALM: AtomicBool = AtomicBool::new(false);
    let calm = mono_ns() > STIRRED.load(Ordering::Relaxed) + 1_500_000_000;
    if calm != CALM.load(Ordering::Relaxed) && !crate::energia::asleep() {
        CALM.store(calm, Ordering::Relaxed);
        interrupts::set_rate(if calm { interrupts::CALM_HZ } else { interrupts::TIMER_HZ });
    }
    1_000_000_000 / if calm { interrupts::CALM_HZ } else { interrupts::TIMER_HZ }
}

/// Dal ciclo principale: cede il processore fino al prossimo tick (o a un evento di input).
pub fn relax() {
    if !READY.load(Ordering::Acquire) {
        x86_64::instructions::hlt();
        return;
    }
    let on = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable();
    smp::lock();
    run_timers();
    if !MAIN_WAKE.swap(false, Ordering::AcqRel) {
        begin_wait();
        block(mono_ns() + pace());
    } else {
        stir();
        pace();
    }
    smp::unlock();
    if on {
        x86_64::instructions::interrupts::enable();
    }
}

/// Chiamato dagli interrupt di tastiera e mouse.
pub fn input_event() {
    MAIN_WAKE.store(true, Ordering::Release);
    NEXT_TIMER.fetch_min(1, Ordering::AcqRel);
}
/// C'e' qualcosa da guardare subito tra le attese a tempo.
pub fn due_now() {
    NEXT_TIMER.fetch_min(1, Ordering::AcqRel);
}
/// Il ciclo principale (thread 0) deve ripartire subito.
pub fn wake_main() {
    MAIN_WAKE.store(true, Ordering::Release);
    wake(0);
}

pub fn start_scheduling() {
    READY.store(true, Ordering::Release);
}

// ---------------- creazione ----------------

pub fn new_process(ppid: u32, name: &str, mm: Option<MmRef>, files: Arc<Bkl<Files>>, cwd: Arc<crate::fs::Node>) -> Option<(Arc<Process>, &'static mut Thread)> {
    let t = new_thread(name, None, true)?;
    let inf = u64::MAX;
    let mut rl = [(inf, inf); 16];
    rl[3] = (8 << 20, inf);
    rl[4] = (0, inf);
    rl[7] = (4096, 65536);
    rl[6] = (4096, 4096);
    rl[13] = (0, 0);
    rl[14] = (0, 0);
    let p = Arc::new(Process {
        pid: t.tid,
        p: Bkl::new(Proc {
            ppid, pgid: t.tid, sid: t.tid, name: name.to_string(), exe: String::new(), cmdline: Vec::new(), mm, files, cwd, root: None,
            umask: 0o022, uid: 1000, gid: 1000, actions: Arc::new(Bkl::new([signal::Action::default(); 65])), sig: SigState::new(),
            threads: alloc::vec![t.slot], exiting: false, zombie: false, code: 0, native: false, started: mono_ns(), dead_ns: 0, rlimit: rl,
            itimer: (0, 0), alarm_seq: 0, exit_signal: 17, tty: None, timers: Vec::new(), dumpable: 1, subreaper: false, io: (0, 0), net: 0, app: None, no_new_privs: false, droid: false, ruid: 0, groups: Vec::new(), caps: Caps::NONE, sp: Spazi::NONE,
        }),
        child_wq: WaitQueue::new(),
        exit_wq: WaitQueue::new(),
    });
    t.proc = Some(p.clone());
    PROCS.g().insert(p.pid, p.clone());
    Some((p, t))
}

/// Lo spazio dei montaggi del processo in esecuzione; 0 = quello del sistema.
pub fn mount_ns() -> u32 {
    if !READY.load(Ordering::Acquire) {
        return 0;
    }
    current().proc.as_ref().map(|p| p.p.g().sp.monta).unwrap_or(0)
}

/// La radice del processo in esecuzione, se ne ha una sua.
pub fn own_root() -> Option<Arc<crate::fs::Node>> {
    if !READY.load(Ordering::Acquire) {
        return None;
    }
    current().proc.as_ref()?.p.g().root.clone()
}

/// Aggiunge un thread al processo corrente.
pub fn add_thread(p: &Arc<Process>, name: &[u8; 16]) -> Option<&'static mut Thread> {
    let t = new_thread("", Some(p.clone()), true)?;
    t.name = *name;
    p.p.g().threads.push(t.slot);
    Some(t)
}

/// Fissa i registri con cui il thread entrera' in modalita' utente e lo rende pronto.
#[cfg(target_arch = "x86_64")]
pub fn launch(t: &mut Thread, regs: &Regs) {
    let top = paging::phys_to_virt(t.kstack) as u64 + KSTACK;
    let r = (top - size_of::<Regs>() as u64) as *mut Regs;
    unsafe {
        *r = *regs;
        let sp = (r as *mut u64).sub(7);
        for i in 0..6 {
            *sp.add(i) = 0;
        }
        *sp.add(6) = user_start as *const () as u64;
        t.krsp = sp as u64;
    }
    t.state = State::Ready;
    enqueue(t.slot, true);
}

/// I selettori ds, es, fs e gs del programma in corso.
#[cfg(target_arch = "x86_64")]
pub fn selectors() -> [u16; 4] {
    let mut s = [0u16; 4];
    unsafe {
        core::arch::asm!("mov {0:x}, ds", "mov {1:x}, es", "mov {2:x}, fs", "mov {3:x}, gs",
            out(reg) s[0], out(reg) s[1], out(reg) s[2], out(reg) s[3], options(nomem, nostack, preserves_flags));
    }
    s
}

/// Il figlio eredita FPU e segmenti del thread corrente.
#[cfg(target_arch = "x86_64")]
pub fn inherit(t: &mut Thread) {
    let c = current();
    c.fpu.save();
    t.fpu.0.copy_from_slice(&c.fpu.0);
    t.fs_base = gdt::rdmsr(gdt::FS_BASE);
    t.gs_base = gdt::rdmsr(gdt::KERNEL_GS_BASE);
    t.tls = c.tls;
    t.sigmask = c.sigmask;
    t.sel = selectors();
}

#[cfg(target_arch = "x86_64")]
pub fn reset_cpu_state() {
    let t = current();
    *t.fpu = *Fpu::fresh();
    t.fpu.load();
    t.sel = [0; 4];
    t.tls = [0; 3];
    t.fs_base = 0;
    t.gs_base = 0;
    gdt::load_tls(&t.tls);
    if proc().mm.as_ref().is_some_and(|m| m.g().i386) {
        t.sel = SEL32;
    }
    load_segments(t);
}
/// Un programma a 32 bit parte con ds ed es validi.
#[cfg(target_arch = "x86_64")]
pub const SEL32: [u16; 4] = [gdt::USER_DS, gdt::USER_DS, 0, 0];

/// Sostituisce lo spazio di indirizzamento del processo corrente (exec).
pub fn switch_mm(new: MmRef) {
    let m = new.g().pml4;
    let old = proc().mm.replace(new);
    this().active_mm.store(m, Ordering::SeqCst);
    paging::write_cr3(m);
    drop(old);
}

/// Avvia uno dei programmi nativi inclusi nel kernel (chiamate via int 0x80).
#[cfg(target_arch = "x86_64")]
pub fn spawn(name: &str, image: &[u8]) -> Result<u32, &'static str> {
    smp::with_bkl(|| {
        let mm = Mm::new().ok_or("memoria esaurita")?;
        let info = crate::elf::load_bytes(image, mm.g()).map_err(|_| "file ELF non valido")?;
        let top = mm::USER_TOP & !0xF_FFFF;
        mm.g().insert(top - 65536, mm::Vma { end: top, prot: 3, shared: false, node: None, grows: false });
        let files = Arc::new(Bkl::new(Files { fds: Vec::new() }));
        let cwd = if crate::fs::ready() { crate::fs::root() } else { crate::fs::Node::dir(0o755) };
        let (p, t) = new_process(0, name, Some(mm), files, cwd).ok_or("memoria esaurita")?;
        p.p.g().native = true;
        p.p.g().exe = name.to_string();
        launch(t, &Regs { rip: info, cs: gdt::USER_CS as u64, rflags: 0x202, rsp: top - 8, ss: gdt::USER_DS as u64, ..Default::default() });
        Ok(p.pid)
    })
}

// ---------------- fine ----------------

/// Termina il thread corrente (e il processo, se era l'ultimo).
pub fn exit_thread(code: i32) -> ! {
    let t = current();
    let p = t.proc.clone().unwrap();
    let pp = p.p.g();
    if t.clear_tid != 0 && pp.mm.is_some() {
        let a = t.clear_tid;
        t.clear_tid = 0;
        let _ = mm::put(a, 0u32);
        crate::futex::wake_addr(a, 1);
    }
    crate::futex::exit_robust(t);
    if let Some(v) = t.vfork_done.take() {
        v.wake_all();
    }
    pp.threads.retain(|&s| s != t.slot);
    if pp.threads.is_empty() {
        crate::sem::exit(p.pid);
        crate::monta::lascia(pp.sp.monta, p.pid);
        if !pp.exiting {
            pp.code = (code & 0xFF) << 8;
        }
        end_process(&p);
    }
    TIDS.g().remove(&t.tid);
    t.state = State::Dead;
    // Torna sulle tabelle del kernel prima di lasciare andare lo spazio del processo.
    this().active_mm.store(0, Ordering::SeqCst);
    paging::write_cr3(paging::kernel_pml4());
    t.proc = None;
    drop(p);
    // Il thread esce dalla tabella, ma il suo stack resta vivo finche' non si cambia thread.
    let slot = t.slot;
    let c = this();
    let next = loop {
        match pick() {
            Some(s) => {
                if let Some(n) = thread(s) {
                    if n.state == State::Ready {
                        break n;
                    }
                }
            }
            None => break thread(IDLE.g()[c.id]).unwrap(),
        }
    };
    let mut b = THREADS.g()[slot].take().unwrap();
    let prev = &mut *b as *mut Thread;
    DEAD.g().push(b);
    switch(unsafe { &mut *prev }, next);
    unreachable!()
}

fn end_process(p: &Arc<Process>) {
    let pp = p.p.g();
    pp.exiting = true;
    pp.zombie = true;
    pp.dead_ns = mono_ns();
    let native = pp.native;
    // Chiude i file prima di liberare la memoria.
    let old = core::mem::replace(&mut pp.files, Arc::new(Bkl::new(Files { fds: Vec::new() })));
    drop(old);
    if let Some(tty) = pp.tty.take() {
        if pp.sid == p.pid {
            tty.leader_gone();
        }
    }
    paging::write_cr3(paging::kernel_pml4());
    this().active_mm.store(0, Ordering::SeqCst);
    pp.mm = None;
    pp.timers.clear();
    // I figli orfani passano al primo antenato "subreaper", altrimenti al kernel.
    let kids: Vec<Arc<Process>> = PROCS.g().values().filter(|c| c.p.g().ppid == p.pid).cloned().collect();
    let mut heir = 0;
    let mut a = pp.ppid;
    // In uno spazio dei processi gli orfani vanno al suo primo processo; se e' lui a finire, finiscono tutti.
    if pp.sp.init == p.pid {
        let all: Vec<Arc<Process>> = PROCS.g().values().filter(|c| c.pid != p.pid && c.p.g().sp.init == p.pid).cloned().collect();
        for c in all {
            signal::send_process(&c, signal::SigInfo::new(9, 0x80));
        }
    } else if pp.sp.init != 0 && PROCS.g().get(&pp.sp.init).is_some_and(|i| !i.p.g().exiting) {
        (heir, a) = (pp.sp.init, 0);
    }
    while let Some(x) = by_pid(a) {
        if x.p.g().subreaper {
            heir = a;
            break;
        }
        a = x.p.g().ppid;
    }
    for c in kids {
        c.p.g().ppid = heir;
        if heir == 0 && c.p.g().zombie {
            PROCS.g().remove(&c.pid);
        }
    }
    p.exit_wq.wake_all();
    if native {
        crate::say!("[processo {} '{}' terminato con codice {}]", "[process {} '{}' ended with code {}]", p.pid, pp.name, pp.code >> 8);
    }
    crate::launch::process_ended(p.pid, pp.code);
    match by_pid(pp.ppid) {
        Some(par) => {
            let ign = par.p.g().actions.g()[17];
            if pp.exit_signal != 0 {
                let mut si = SigInfo::new(pp.exit_signal, if pp.code & 0x7F != 0 { 2 } else { 1 });
                si.pid = p.pid;
                si.uid = pp.uid;
                si.status = if pp.code & 0x7F != 0 { pp.code & 0x7F } else { pp.code >> 8 };
                signal::send_process(&par, si);
            }
            if ign.handler == 1 || ign.flags & 2 != 0 {
                PROCS.g().remove(&p.pid);
            }
            par.child_wq.wake_all();
        }
        None => {
            PROCS.g().remove(&p.pid);
        }
    }
}

/// Termina tutto il processo corrente.
pub fn exit_group(code: i32) -> ! {
    let p = cur_proc().clone();
    begin_exit(&p, code);
    drop(p);
    exit_thread(0)
}

/// Segna il processo come in chiusura e sveglia i suoi thread, che termineranno da soli.
pub fn begin_exit(p: &Arc<Process>, status: i32) {
    let pp = p.p.g();
    if !pp.exiting {
        pp.exiting = true;
        pp.code = status;
    }
    kill_threads(p, None);
}

pub fn kill_threads(p: &Arc<Process>, except: Option<usize>) {
    for &s in &p.p.g().threads {
        if Some(s) == except {
            continue;
        }
        if let Some(t) = thread(s) {
            t.killed = true;
            notify(t);
        }
    }
}

/// Fa notare a un thread che ha un segnale: lo sveglia o interrompe il core su cui gira.
pub fn notify(t: &mut Thread) {
    match t.state {
        State::Blocked => wake(t.slot),
        State::Running => {
            for i in 0..gdt::NCPU.load(Ordering::Relaxed) {
                let c = gdt::cpu(i);
                if c.current == t.slot {
                    c.resched.store(true, Ordering::Release);
                    smp::kick(i);
                }
            }
        }
        _ => {}
    }
}

/// Dal terminale o dal desktop.
pub fn kill(pid: u32) -> bool {
    smp::with_bkl(|| match by_pid(pid) {
        Some(p) if !p.p.g().zombie => {
            begin_exit(&p, 9);
            true
        }
        _ => false,
    })
}

/// Termina un comando e tutti i programmi che ha avviato nello stesso gruppo.
pub fn kill_group(pgid: u32) {
    smp::with_bkl(|| {
        for p in PROCS.g().values().filter(|p| (p.p.g().pgid == pgid || p.pid == pgid) && !p.p.g().zombie) {
            begin_exit(p, 2);
        }
    })
}

/// Chiede di smettere a un comando e a tutti i programmi del suo gruppo (SIGTERM): possono fare pulizia.
pub fn term_group(pgid: u32) {
    smp::with_bkl(|| {
        let l: Vec<_> = PROCS.g().values().filter(|p| (p.p.g().pgid == pgid || p.pid == pgid) && !p.p.g().zombie).cloned().collect();
        for p in l {
            crate::signal::send_process(&p, crate::signal::SigInfo::new(15, 0));
        }
    })
}

/// C'e' ancora qualcuno al lavoro in questo gruppo?
pub fn group_alive(pgid: u32) -> bool {
    smp::with_bkl(|| PROCS.g().values().any(|p| (p.p.g().pgid == pgid || p.pid == pgid) && !p.p.g().zombie))
}

pub fn alive(pid: u32) -> bool {
    smp::with_bkl(|| by_pid(pid).map(|p| !p.p.g().zombie).unwrap_or(false))
}

pub struct Info {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub state: &'static str,
    pub threads: usize,
    pub cpu_ms: u64,
    pub mem_kb: u64,
    /// Il gruppo di processi: un programma con tutti i suoi aiutanti.
    pub group: u32,
    pub uid: u32,
    pub droid: bool,
    /// Il nome del programma, per quelli installati o aperti da chi usa il computer.
    pub app: Option<String>,
    pub exe: String,
    /// Byte letti e scritti, e scambiati con Internet, dall'inizio.
    pub io: u64,
    pub net: u64,
}

/// Quanto ha lavorato ogni core dall'accensione, in nanosecondi.
pub fn busy() -> Vec<u64> {
    let now = mono_ns();
    (0..gdt::NCPU.load(Ordering::Relaxed)).map(|i| {
        let c = gdt::cpu(i);
        let t = c.since.load(Ordering::Relaxed);
        c.busy_ns.load(Ordering::Relaxed) + if t == 0 { 0 } else { now.saturating_sub(t) }
    }).collect()
}

pub fn list() -> Vec<Info> {
    smp::with_bkl(|| {
        let mut v = Vec::new();
        if let Some(t) = thread(0) {
            v.push(Info { pid: 0, ppid: 0, name: "kernel".into(), state: "in esecuzione", threads: 1, cpu_ms: t.running_ns() / 1_000_000, mem_kb: memory::heap_used() as u64 / 1024, group: 0, uid: 0, droid: false, app: None, exe: String::new(), io: 0, net: 0 });
        }
        for p in PROCS.g().values() {
            let pp = p.p.g();
            let ts: Vec<&Thread> = pp.threads.iter().filter_map(|&s| thread(s).map(|t| &*t)).collect();
            let state = if pp.zombie {
                "terminato"
            } else if ts.iter().any(|t| t.state == State::Running) {
                "in esecuzione"
            } else if ts.iter().any(|t| t.state == State::Ready) {
                "pronto"
            } else {
                "dorme"
            };
            v.push(Info {
                pid: p.pid,
                ppid: pp.ppid,
                name: pp.name.clone(),
                state,
                threads: ts.len(),
                cpu_ms: ts.iter().map(|t| t.running_ns()).sum::<u64>() / 1_000_000,
                mem_kb: pp.mm.as_ref().map(|m| m.g().rss * 4).unwrap_or(0),
                group: pp.pgid,
                uid: pp.uid,
                droid: pp.droid,
                app: pp.app.as_ref().map(|a| a.name.clone()).filter(|n| !n.is_empty()),
                exe: pp.exe.clone(),
                io: pp.io.0 + pp.io.1,
                net: pp.net,
            });
        }
        v
    })
}

// ---------------- ingressi ----------------

/// Ultimi controlli prima di tornare in modalita' utente. Rilascia il BKL.
fn exit_to_user(regs: &mut Regs) {
    loop {
        let c = this();
        let t = current();
        if t.killed {
            exit_thread(0);
        }
        if c.resched.swap(false, Ordering::AcqRel) || mono_ns() >= NEXT_TIMER.load(Ordering::Relaxed) {
            run_timers();
            if t.slice == 0 || !HIGH.g().is_empty() {
                if t.slice == 0 || t.slice < SLICE - 1 {
                    schedule();
                }
            }
            continue;
        }
        if signal::pending(t) {
            signal::deliver(regs);
            continue;
        }
        if let Some(m) = t.saved_mask.take() {
            t.sigmask = m;
            continue;
        }
        break;
    }
    smp::unlock();
}

#[cfg(target_arch = "x86_64")]
extern "C" fn trap_rust(regs: &mut Regs) {
    let user = regs.cs & 3 == 3;
    let v = regs.vector;
    if v == V_SYSCALL {
        smp::lock();
        let t = current();
        t.syscalls += 1;
        crate::syscall::dispatch(regs);
        exit_to_user(regs);
        return;
    }
    if v == smp::V_FLUSH as u64 {
        smp::ack_flush();
        smp::eoi();
        return;
    }
    if v == smp::V_SPURIOUS as u64 {
        return;
    }
    if (crate::schede::V_FIRST as u64..crate::schede::V_FIRST as u64 + 8).contains(&v) {
        crate::schede::irq(v);
        smp::eoi();
        if user {
            smp::lock();
            exit_to_user(regs);
        }
        return;
    }
    if v == smp::V_HOST as u64 {
        smp::eoi();
        return;
    }
    if v == smp::V_TIMER as u64 {
        interrupts::own_tick();
        smp::eoi();
        smp::broadcast_tick();
        this().resched.store(true, Ordering::Relaxed);
        if user {
            smp::lock();
            tick_current();
            exit_to_user(regs);
        }
        return;
    }
    if v == smp::V_RESCHED as u64 {
        smp::eoi();
        this().idle.store(false, Ordering::Relaxed);
        this().resched.store(true, Ordering::Relaxed);
        if user {
            smp::lock();
            tick_current();
            exit_to_user(regs);
        }
        return;
    }
    if (32..48).contains(&v) {
        interrupts::irq(v as u8);
        if v == 32 {
            smp::broadcast_tick();
            this().resched.store(true, Ordering::Relaxed);
        }
        if user {
            smp::lock();
            if v == 32 {
                tick_current();
            }
            exit_to_user(regs);
        }
        return;
    }
    // Eccezioni e int 0x80.
    let addr = x86_64::registers::control::Cr2::read_raw();
    let had = smp::owned();
    if !had {
        smp::lock();
    }
    if v == 14 && addr < 1 << 47 && current().proc.is_some() {
        let mm = current().proc.as_ref().unwrap().p.g().mm.clone();
        let r = match &mm {
            Some(m) => m.g().fault(addr, regs.orig & 2 != 0, regs.orig & 16 != 0),
            None => Fault::NoMap,
        };
        drop(mm);
        if r == Fault::Ok {
            if user { exit_to_user(regs) } else if !had { smp::unlock() }
            return;
        }
        if !user {
            if let Some(f) = mm::fixup(regs.rip) {
                regs.rip = f;
                return;
            }
        } else {
            if r == Fault::Oom {
                crate::serial_log(format_args!("[memoria] esaurita: chiudo il processo {}", cur_proc().pid));
                exit_group(9);
            }
            let (s, code) = match r {
                Fault::Bus => (7, 2),
                Fault::Access => (11, 2),
                _ => (11, 1),
            };
            fault_signal(regs, s, code, addr);
            exit_to_user(regs);
            return;
        }
    }
    if user {
        match v {
            0x80 => {
                if proc().native { native_syscall(regs) } else { crate::syscall::int80(regs) }
            }
            0 => fault_signal(regs, 8, 1, regs.rip),
            1 => {
                regs.rflags &= !0x100;
                fault_signal(regs, 5, 2, regs.rip)
            }
            3 => fault_signal(regs, 5, 0x80, 0),
            4 | 5 => fault_signal(regs, 11, 0x80, 0),
            6 => fault_signal(regs, 4, 2, regs.rip),
            10..=13 => fault_signal(regs, 11, 0x80, 0),
            16 | 19 => fault_signal(regs, 8, 7, regs.rip),
            17 => fault_signal(regs, 7, 1, 0),
            _ => fault_signal(regs, 11, 0x80, 0),
        }
        exit_to_user(regs);
        return;
    }
    if !user {
        if let Some(f) = mm::fixup(regs.rip) {
            regs.rip = f;
            if !had {
                smp::unlock();
            }
            return;
        }
        // Il ritorno in modalita' utente e' fallito (registri rovinati dal programma).
        if regs.rip == &raw const osu_iret as u64 {
            exit_group(11);
        }
        if v == 3 {
            crate::say!("Eccezione BREAKPOINT gestita a {:#x}: il kernel continua a funzionare.", "BREAKPOINT exception handled at {:#x}: the kernel keeps running.", regs.rip);
            if !had {
                smp::unlock();
            }
            return;
        }
        panic!("eccezione {v} (codice {:#x}, indirizzo {addr:#x}) a {:#x}\n{regs:x?}", regs.orig, regs.rip);
    }
}

fn tick_current() {
    let t = current();
    t.ticks += 1;
    t.slice = t.slice.saturating_sub(1);
}

#[cfg(target_arch = "x86_64")]
fn fault_signal(regs: &mut Regs, sig: i32, code: i32, addr: u64) {
    if crate::android::TRACE && proc().droid {
        crate::android::trace(regs.rip, regs.rsp, addr);
    }
    if proc().native {
        let what = match regs.vector {
            0 => crate::lingua::t("divisione per zero", "division by zero"),
            6 => crate::lingua::t("istruzione non valida", "invalid instruction"),
            14 => crate::lingua::t("accesso a memoria non permessa", "access to memory not allowed"),
            _ => crate::lingua::t("errore del programma", "program error"),
        };
        crate::say!("[processo {} '{}' terminato: {} ({:#x}). Il kernel è protetto.]", "[process {} '{}' ended: {} ({:#x}). The kernel is protected.]", cur_proc().pid, proc().name, what, addr);
        exit_group(sig);
    }
    let mut si = SigInfo::new(sig, code);
    si.addr = addr;
    let t = current();
    t.sig.trap = (regs.vector, regs.orig, if regs.vector == 14 { x86_64::registers::control::Cr2::read_raw() } else { 0 });
    signal::force(t, si, regs);
}

/// Numeri delle chiamate di sistema native (programmi in user/).
#[cfg(target_arch = "x86_64")]
fn native_syscall(regs: &mut Regs) {
    let (a0, a1) = (regs.rdi, regs.rsi);
    regs.rax = match regs.rax {
        0 => match if a1 <= 4096 { mm::read_vec(a0, a1 as usize) } else { Err(errno::EINVAL) } {
            Ok(b) => {
                crate::kprint!("{}", core::str::from_utf8(&b).unwrap_or(crate::lingua::t("<testo non UTF-8>", "<text not UTF-8>")));
                a1
            }
            Err(_) => u64::MAX,
        },
        1 => exit_group((a0 as i32 & 0xFF) << 8),
        2 => {
            yield_now();
            0
        }
        3 => {
            begin_wait();
            block(mono_ns() + a0.max(1) * 1_000_000);
            0
        }
        4 => cur_proc().pid as u64,
        5 => interrupts::uptime_ms(),
        _ => u64::MAX,
    };
}

#[cfg(target_arch = "x86_64")]
unsafe extern "C" {
    static osu_iret: u8;
}

#[cfg(target_arch = "x86_64")]
macro_rules! save { () => { "push rax\npush rbx\npush rcx\npush rdx\npush rsi\npush rdi\npush rbp\npush r8\npush r9\npush r10\npush r11\npush r12\npush r13\npush r14\npush r15" } }

#[unsafe(naked)]
#[cfg(target_arch = "x86_64")]
pub extern "C" fn trap_common() {
    naked_asm!(
        save!(),
        "cld",
        "test byte ptr [rsp + 18*8], 3",
        "jnz 3f",
        // Un errore proprio nel ritorno all'utente: GS e' gia' quello del programma.
        "lea rax, [rip + osu_iret]",
        "cmp [rsp + 17*8], rax",
        "jne 2f",
        "3:",
        "swapgs",
        "2:",
        "mov rdi, rsp",
        "call {t}",
        "jmp {r}",
        t = sym trap_rust, r = sym trap_return,
    )
}

#[unsafe(naked)]
#[cfg(target_arch = "x86_64")]
extern "C" fn trap_return() {
    naked_asm!(
        "test byte ptr [rsp + 18*8], 3",
        "jz 2f",
        "swapgs",
        "2:",
        "pop r15", "pop r14", "pop r13", "pop r12", "pop r11", "pop r10", "pop r9", "pop r8",
        "pop rbp", "pop rdi", "pop rsi", "pop rdx", "pop rcx", "pop rbx", "pop rax",
        "add rsp, 16",
        ".global osu_iret", "osu_iret:", "iretq",
    )
}

#[unsafe(naked)]
#[cfg(target_arch = "x86_64")]
pub extern "C" fn syscall_entry() {
    naked_asm!(
        "swapgs",
        "mov gs:[16], rsp",
        "mov rsp, gs:[8]",
        "push {ss}",
        "push qword ptr gs:[16]",
        "push r11",
        "push {cs}",
        "push rcx",
        "push rax",
        "push {v}",
        save!(),
        "mov rdi, rsp",
        "call {t}",
        "jmp {r}",
        ss = const gdt::USER_DS as u64, cs = const gdt::USER_CS as u64, v = const V_SYSCALL,
        t = sym trap_rust, r = sym trap_return,
    )
}

pub type WeakProc = Weak<Process>;
