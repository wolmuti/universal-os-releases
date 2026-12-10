//! Processi, scheduler preemptive round-robin e chiamate di sistema native (int 0x80).
//!
//! Il processo 0 e' il kernel stesso (la shell). Gli altri girano in ring 3, ognuno
//! con il proprio spazio di indirizzamento e il proprio stack del kernel.

use crate::console::{FG, WARN};
use crate::paging::{self, AddressSpace};
use crate::{elf, gdt, interrupts, kprint, kprintln};
use core::arch::naked_asm;
use spin::Mutex;

pub const MAX_PROCS: usize = 16;
const KSTACK: usize = 16 * 1024;
const USER_STACK_TOP: u64 = 0x0000_7fff_ffff_0000;
const USER_STACK_PAGES: u64 = 4;
const TIME_SLICE: u32 = 2; // tick da 10 ms

/// Registri salvati dagli stub in assembly, nell'ordine in cui stanno sullo stack.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Regs {
    pub r15: u64, pub r14: u64, pub r13: u64, pub r12: u64,
    pub r11: u64, pub r10: u64, pub r9: u64, pub r8: u64,
    pub rbp: u64, pub rdi: u64, pub rsi: u64, pub rdx: u64,
    pub rcx: u64, pub rbx: u64, pub rax: u64,
    // Frame dell'interrupt spinto dalla CPU.
    pub rip: u64, pub cs: u64, pub rflags: u64, pub rsp: u64, pub ss: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Free,
    Ready,
    Sleeping(u64),
    Dead,
}

#[derive(Clone, Copy)]
pub struct Proc {
    pub state: State,
    pub pid: u32,
    pub name: [u8; 16],
    pub pml4: u64,
    pub saved_rsp: u64,
    pub ticks: u64,
    pub syscalls: u64,
}

impl Proc {
    const EMPTY: Proc = Proc { state: State::Free, pid: 0, name: [0; 16], pml4: 0, saved_rsp: 0, ticks: 0, syscalls: 0 };
    pub fn name(&self) -> &str {
        let n = self.name.iter().position(|&b| b == 0).unwrap_or(16);
        core::str::from_utf8(&self.name[..n]).unwrap_or("?")
    }
}

pub struct Scheduler {
    pub procs: [Proc; MAX_PROCS],
    pub current: usize,
    next_pid: u32,
    slice: u32,
    pub switches: u64,
}

pub static SCHED: Mutex<Scheduler> = Mutex::new(Scheduler {
    procs: [Proc::EMPTY; MAX_PROCS],
    current: 0,
    next_pid: 1,
    slice: TIME_SLICE,
    switches: 0,
});

#[repr(C, align(16))]
struct KStack([u8; KSTACK]);
static mut KSTACKS: [KStack; MAX_PROCS] = [const { KStack([0; KSTACK]) }; MAX_PROCS];

fn kstack_top(slot: usize) -> u64 {
    unsafe { (&raw const KSTACKS[slot]) as u64 + KSTACK as u64 }
}

pub fn init() {
    let mut s = SCHED.lock();
    let k = &mut s.procs[0];
    k.state = State::Ready;
    k.pid = 0;
    k.name[..6].copy_from_slice(b"kernel");
    k.pml4 = paging::kernel_pml4();
}

/// Crea un processo utente da un'immagine ELF. Da chiamare dal kernel (la shell).
pub fn spawn(name: &str, image: &[u8]) -> Result<u32, &'static str> {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let slot = {
            let s = SCHED.lock();
            (1..MAX_PROCS).find(|&i| s.procs[i].state == State::Free).ok_or("troppi processi")?
        };
        let space = AddressSpace::new().ok_or("memoria esaurita")?;
        let entry = elf::load(image, &space).map_err(|_| "file ELF non valido")?;
        for i in 0..USER_STACK_PAGES {
            space.map_user_page(USER_STACK_TOP - (i + 1) * 4096, true).ok_or("memoria esaurita")?;
        }
        // Prepara sullo stack del kernel un contesto finto: al primo turno lo stub
        // fara' "iretq" direttamente nel punto d'ingresso del programma, in ring 3.
        let sel = gdt::selectors();
        let frame_addr = kstack_top(slot) - core::mem::size_of::<Regs>() as u64;
        let regs = Regs {
            rip: entry,
            cs: sel.user_code.0 as u64,
            rflags: 0x202,
            rsp: USER_STACK_TOP - 8,
            ss: sel.user_data.0 as u64,
            ..Default::default()
        };
        unsafe { (frame_addr as *mut Regs).write(regs) };

        let mut s = SCHED.lock();
        let pid = s.next_pid;
        s.next_pid += 1;
        let p = &mut s.procs[slot];
        *p = Proc::EMPTY;
        p.state = State::Ready;
        p.pid = pid;
        let n = name.len().min(15);
        p.name[..n].copy_from_slice(&name.as_bytes()[..n]);
        p.pml4 = space.pml4;
        p.saved_rsp = frame_addr;
        Ok(pid)
    })
}

pub fn kill(pid: u32) -> bool {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        for p in s.procs.iter_mut().skip(1) {
            if p.pid == pid && matches!(p.state, State::Ready | State::Sleeping(_)) {
                p.state = State::Dead;
                return true;
            }
        }
        false
    })
}

/// Sceglie il prossimo processo pronto e prepara CPU e TSS. Restituisce lo stack da ripristinare.
fn switch(s: &mut Scheduler, cur_rsp: u64) -> u64 {
    let now = interrupts::TICKS.load(core::sync::atomic::Ordering::Relaxed);
    let cur = s.current;
    s.procs[cur].saved_rsp = cur_rsp;
    for (i, p) in s.procs.iter_mut().enumerate() {
        if p.state == State::Dead && i != cur {
            p.state = State::Free;
        }
        if let State::Sleeping(until) = p.state {
            if now >= until {
                p.state = State::Ready;
            }
        }
    }
    let mut next = cur;
    for i in 1..=MAX_PROCS {
        let c = (cur + i) % MAX_PROCS;
        if s.procs[c].state == State::Ready {
            next = c;
            break;
        }
    }
    if s.procs[next].state != State::Ready {
        next = 0; // il kernel e' sempre pronto
    }
    if s.procs[cur].state == State::Dead && cur != next {
        s.procs[cur].state = State::Free; // la memoria verra' recuperata in una fase successiva
    }
    if next != cur {
        s.switches += 1;
    }
    s.current = next;
    s.slice = TIME_SLICE;
    let p = &s.procs[next];
    if next != 0 {
        gdt::set_kernel_stack(kstack_top(next));
    }
    paging::switch_to(p.pml4);
    p.saved_rsp
}

extern "C" fn timer_rust(rsp: u64) -> u64 {
    interrupts::TICKS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    unsafe { interrupts::PICS.lock().notify_end_of_interrupt(interrupts::PIC1) };
    let mut s = SCHED.lock();
    let cur = s.current;
    s.procs[cur].ticks += 1;
    let dead = s.procs[cur].state == State::Dead;
    if s.slice > 1 && !dead {
        s.slice -= 1;
        return rsp;
    }
    switch(&mut s, rsp)
}

/// Numeri delle chiamate di sistema native.
pub mod nr {
    pub const WRITE: u64 = 0;
    pub const EXIT: u64 = 1;
    pub const YIELD: u64 = 2;
    pub const SLEEP: u64 = 3;
    pub const GETPID: u64 = 4;
    pub const UPTIME: u64 = 5;
}

extern "C" fn syscall_rust(rsp: u64) -> u64 {
    let regs = unsafe { &mut *(rsp as *mut Regs) };
    let mut s = SCHED.lock();
    let cur = s.current;
    s.procs[cur].syscalls += 1;
    let (a0, a1) = (regs.rdi, regs.rsi);
    match regs.rax {
        nr::WRITE => {
            let ok = a1 <= 4096 && a0.checked_add(a1).map_or(false, |e| e <= elf::USER_LIMIT);
            if ok {
                let bytes = unsafe { core::slice::from_raw_parts(a0 as *const u8, a1 as usize) };
                let text = core::str::from_utf8(bytes).unwrap_or("<testo non UTF-8>");
                drop(s);
                kprint!("{}", text);
                regs.rax = a1;
                return rsp;
            }
            regs.rax = u64::MAX;
            rsp
        }
        nr::EXIT => {
            let name = s.procs[cur].name;
            let pid = s.procs[cur].pid;
            s.procs[cur].state = State::Dead;
            let n = name.iter().position(|&b| b == 0).unwrap_or(16);
            let new = switch(&mut s, rsp);
            drop(s);
            crate::print::set_color(FG);
            kprintln!("[processo {} '{}' terminato con codice {}]", pid, core::str::from_utf8(&name[..n]).unwrap_or("?"), a0 as i64);
            new
        }
        nr::YIELD => {
            regs.rax = 0;
            switch(&mut s, rsp)
        }
        nr::SLEEP => {
            regs.rax = 0;
            let ticks = (a0 / (1000 / interrupts::TIMER_HZ)).max(1);
            let now = interrupts::TICKS.load(core::sync::atomic::Ordering::Relaxed);
            s.procs[cur].state = State::Sleeping(now + ticks);
            switch(&mut s, rsp)
        }
        nr::GETPID => {
            regs.rax = s.procs[cur].pid as u64;
            rsp
        }
        nr::UPTIME => {
            regs.rax = interrupts::uptime_ms();
            rsp
        }
        _ => {
            regs.rax = u64::MAX;
            rsp
        }
    }
}

/// Chiamato dai gestori di eccezione quando l'errore nasce in ring 3:
/// il processo viene terminato, il kernel continua.
pub fn fault_in_user(what: &str, addr: u64) -> ! {
    let (pid, name) = {
        let mut s = SCHED.lock();
        let cur = s.current;
        s.procs[cur].state = State::Dead;
        (s.procs[cur].pid, s.procs[cur].name)
    };
    let n = name.iter().position(|&b| b == 0).unwrap_or(16);
    crate::print::set_color(WARN);
    kprintln!("[processo {} '{}' terminato: {} ({:#x}). Il kernel e' protetto.]", pid, core::str::from_utf8(&name[..n]).unwrap_or("?"), what, addr);
    crate::print::set_color(FG);
    // Al prossimo tick lo scheduler passera' a un altro processo e liberera' questo.
    x86_64::instructions::interrupts::enable();
    loop {
        x86_64::instructions::hlt();
    }
}

macro_rules! isr_stub {
    ($name:ident, $target:path) => {
        #[unsafe(naked)]
        pub extern "C" fn $name() {
            naked_asm!(
                "push rax", "push rbx", "push rcx", "push rdx", "push rsi", "push rdi", "push rbp",
                "push r8", "push r9", "push r10", "push r11", "push r12", "push r13", "push r14", "push r15",
                "mov rdi, rsp",
                "call {target}",
                "mov rsp, rax",
                "pop r15", "pop r14", "pop r13", "pop r12", "pop r11", "pop r10", "pop r9", "pop r8",
                "pop rbp", "pop rdi", "pop rsi", "pop rdx", "pop rcx", "pop rbx", "pop rax",
                "iretq",
                target = sym $target,
            )
        }
    };
}

isr_stub!(timer_stub, timer_rust);
isr_stub!(syscall_stub, syscall_rust);
