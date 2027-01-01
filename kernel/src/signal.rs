//! Segnali in stile Unix: invio, consegna al programma e ritorno (rt_sigreturn).

use crate::errno::*;
use crate::mm::{self, get, put};
use crate::process::{self, Process, Regs, Thread, cur_proc, current, proc};
use alloc::collections::VecDeque;
use alloc::sync::Arc;

pub const SA_NOCLDWAIT: u64 = 2;
pub const SA_SIGINFO: u64 = 4;
pub const SA_ONSTACK: u64 = 0x0800_0000;
pub const SA_RESTART: u64 = 0x1000_0000;
pub const SA_NODEFER: u64 = 0x4000_0000;
pub const SA_RESETHAND: u64 = 0x8000_0000;

pub const SIGKILL: i32 = 9;
pub const SIGSTOP: i32 = 19;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Action {
    pub handler: u64,
    pub flags: u64,
    pub restorer: u64,
    pub mask: u64,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct SigInfo {
    pub signo: i32,
    pub code: i32,
    pub errno: i32,
    pub pid: u32,
    pub uid: u32,
    pub status: i32,
    pub value: u64,
    pub addr: u64,
}

impl SigInfo {
    pub fn new(signo: i32, code: i32) -> Self {
        SigInfo { signo, code, ..Default::default() }
    }
    pub fn from_user(signo: i32) -> Self {
        let mut s = SigInfo::new(signo, 0);
        // Anche il nucleo manda segnali (chiusura della sessione): li' non c'e' un processo.
        if let Some(p) = &process::current().proc {
            (s.pid, s.uid) = (p.pid, p.p.g().uid);
        }
        s
    }
    pub fn encode(&self) -> [u8; 128] {
        let mut b = [0u8; 128];
        b[0..4].copy_from_slice(&self.signo.to_le_bytes());
        b[4..8].copy_from_slice(&self.errno.to_le_bytes());
        b[8..12].copy_from_slice(&self.code.to_le_bytes());
        let fault = matches!(self.signo, 4 | 5 | 7 | 8 | 11) && self.code > 0;
        if self.signo == 31 && self.code > 0 {
            // Chiamata fermata da un filtro: indirizzo, numero e architettura.
            b[16..24].copy_from_slice(&self.addr.to_le_bytes());
            b[24..32].copy_from_slice(&self.value.to_le_bytes());
        } else if fault {
            b[16..24].copy_from_slice(&self.addr.to_le_bytes());
        } else {
            b[16..20].copy_from_slice(&self.pid.to_le_bytes());
            b[20..24].copy_from_slice(&self.uid.to_le_bytes());
            if self.signo == 17 {
                b[24..28].copy_from_slice(&self.status.to_le_bytes());
            } else {
                b[24..32].copy_from_slice(&self.value.to_le_bytes());
            }
        }
        b
    }
}

pub struct SigState {
    pub set: u64,
    pub queue: VecDeque<SigInfo>,
    /// Ultima eccezione: numero, codice di errore, CR2 (finiscono nel contesto del segnale).
    pub trap: (u64, u64, u64),
}

impl SigState {
    pub const fn new() -> Self {
        SigState { set: 0, queue: VecDeque::new(), trap: (0, 0, 0) }
    }
    fn add(&mut self, si: SigInfo) {
        let bit = 1u64 << (si.signo - 1);
        if self.set & bit != 0 && si.signo < 32 {
            return; // i segnali classici non si accumulano
        }
        self.set |= bit;
        if self.queue.len() < 1024 {
            self.queue.push_back(si);
        }
    }
    fn take(&mut self, allowed: u64) -> Option<SigInfo> {
        let ready = self.set & allowed;
        if ready == 0 {
            return None;
        }
        // Prima i segnali sincroni, poi in ordine di numero.
        let sync = ready & (1 << 10 | 1 << 6 | 1 << 7 | 1 << 3 | 1 << 4);
        let n = if sync != 0 { sync } else { ready }.trailing_zeros() as i32 + 1;
        let i = self.queue.iter().position(|s| s.signo == n);
        let si = i.and_then(|i| self.queue.remove(i)).unwrap_or(SigInfo::new(n, 0));
        if !self.queue.iter().any(|s| s.signo == n) {
            self.set &= !(1 << (n - 1));
        }
        Some(si)
    }
}

fn ignored(sig: i32, a: &Action) -> bool {
    a.handler == 1 || a.handler == 0 && matches!(sig, 17 | 18 | 23 | 28)
}

/// C'e' un segnale consegnabile al thread?
pub fn pending(t: &Thread) -> bool {
    let shared = t.proc.as_ref().map(|p| p.p.g().sig.set).unwrap_or(0);
    (t.sig.set | shared) & !t.sigmask != 0
}
pub fn interrupted(t: &Thread) -> bool {
    if t.killed {
        return true;
    }
    pending(t)
}

pub fn send_thread(t: &mut Thread, si: SigInfo) {
    let Some(p) = t.proc.clone() else { return };
    let a = p.p.g().actions.g()[si.signo as usize];
    if si.signo == SIGKILL {
        return process::begin_exit(&p, SIGKILL);
    }
    if ignored(si.signo, &a) && (t.sigmask | t.awaited) & (1 << (si.signo - 1)) == 0 {
        return;
    }
    t.sig.add(si);
    if t.sigmask & (1 << (si.signo - 1)) == 0 {
        process::notify(t);
    }
}

pub fn send_process(p: &Arc<Process>, si: SigInfo) {
    let pp = p.p.g();
    if pp.zombie {
        return;
    }
    if si.signo == SIGKILL {
        return process::begin_exit(p, SIGKILL);
    }
    let bit = 1u64 << (si.signo - 1);
    let threads: alloc::vec::Vec<usize> = pp.threads.clone();
    let blocked_everywhere = threads.iter().all(|&s| process::thread(s).map(|t| (t.sigmask | t.awaited) & bit != 0).unwrap_or(true));
    if ignored(si.signo, &pp.actions.g()[si.signo as usize]) && !blocked_everywhere {
        return;
    }
    pp.sig.add(si);
    for s in threads {
        if let Some(t) = process::thread(s) {
            if t.sigmask & bit == 0 {
                process::notify(t);
                break;
            }
        }
    }
    crate::file::SIGNALFD_WQ.wake_all();
}

/// Segnale provocato dal thread stesso (eccezione): non si puo' bloccare ne' ignorare.
pub fn force(t: &mut Thread, si: SigInfo, regs: &Regs) {
    let p = t.proc.clone().unwrap();
    let bit = 1u64 << (si.signo - 1);
    let a = &mut p.p.g().actions.g()[si.signo as usize];
    if t.sigmask & bit != 0 || a.handler <= 1 {
        a.handler = 0;
        t.sigmask &= !bit;
        crate::serial_log(format_args!(
            "[errore] {} ({}): segnale {} a {:#x}, indirizzo {:#x}, trap {} err {:#x} rsp {:#x} {}",
            p.p.g().name, p.pid, si.signo, regs.ip(), si.addr, t.sig.trap.0, t.sig.trap.1, regs.stack(), where_is(regs.ip())
        ));
        #[cfg(target_arch = "x86_64")]
        if regs.vector == 14 {
            if let Some(m) = proc().mm.clone() {
                let m = m.g();
                let prima = m.vmas.range(..=si.addr).next_back().map(|(s, v)| (*s, v.end, v.prot));
                let dopo = m.vmas.range(si.addr..).next().map(|(s, v)| (*s, v.end, v.prot));
                crate::serial_log(format_args!(
                    "[errore] dato {}; brk {:#x}-{:#x}; prima {:x?}; dopo {:x?}",
                    where_is(si.addr), m.brk_start, m.brk, prima, dopo
                ));
                drop(m);
                let codice = crate::mm::read_vec(regs.rip.saturating_sub(48), 80).unwrap_or_default();
                crate::serial_log(format_args!(
                    "[errore] codice (da rip-48) {:02x?}; rax {:x} rbx {:x} rcx {:x} rdx {:x} rsi {:x} rdi {:x} rbp {:x} r8 {:x} r9 {:x} r10 {:x} r11 {:x} r12 {:x} r13 {:x} r14 {:x} r15 {:x}",
                    codice, regs.rax, regs.rbx, regs.rcx, regs.rdx, regs.rsi, regs.rdi, regs.rbp, regs.r8, regs.r9, regs.r10, regs.r11, regs.r12, regs.r13, regs.r14, regs.r15
                ));
            }
        }
    }
    t.sig.add(si);
}

/// Descrive a quale file mappato appartiene un indirizzo (per la diagnosi).
pub fn where_is(a: u64) -> alloc::string::String {
    let Some(m) = proc().mm.clone() else { return Default::default() };
    match m.g().find(a) {
        Some((s, v)) => match &v.node {
            Some((n, off)) => alloc::format!("in {}+{:#x}", n.path(), a - s + off),
            None => alloc::format!("in memoria anonima {s:#x}"),
        },
        None => alloc::format!("non mappato"),
    }
}

/// Sveglia di un processo (alarm, setitimer, timer POSIX).
pub fn alarm(pid: u32) {
    let Some(p) = process::by_pid(pid) else { return };
    let pp = p.p.g();
    let now = crate::time::mono_ns();
    if pp.itimer.0 != 0 && pp.itimer.0 <= now {
        send_process(&p, SigInfo::new(14, 0x80));
        pp.itimer.0 = if pp.itimer.1 != 0 { now + pp.itimer.1 } else { 0 };
        if pp.itimer.0 != 0 {
            process::add_alarm(pp.itimer.0, pid);
        }
    }
    for i in 0..pp.timers.len() {
        let Some(t) = pp.timers[i].as_mut() else { continue };
        if t.next != 0 && t.next <= now {
            t.next = if t.interval != 0 { now + t.interval } else { 0 };
            let t = *t;
            if t.next != 0 {
                process::add_alarm(t.next, pid);
            }
            if t.sig != 0 {
                let mut si = SigInfo::new(t.sig, -2);
                si.value = t.value;
                match if t.tid != 0 { process::by_tid(t.tid) } else { None } {
                    Some(th) => send_thread(th, si),
                    None => send_process(&p, si),
                }
            }
        }
    }
}

/// Prende il prossimo segnale tra quelli in `set` (sigwait, signalfd).
pub fn dequeue(set: u64) -> Option<SigInfo> {
    let t = current();
    t.sig.take(set).or_else(|| proc().sig.take(set))
}

#[cfg(target_arch = "x86_64")]
const UC_SIZE: usize = 304; // ucontext fino alla maschera compresa
#[cfg(target_arch = "x86_64")]
const FP_MAGIC1: u32 = 0x4650_5853;
#[cfg(target_arch = "x86_64")]
const FP_MAGIC2: u32 = 0x4650_5845;

#[cfg(target_arch = "x86_64")]
fn sigcontext(regs: &Regs, t: &Thread, fp: u64) -> [u64; 32] {
    let mut m = [0u64; 32];
    m[..18].copy_from_slice(&[
        regs.r8, regs.r9, regs.r10, regs.r11, regs.r12, regs.r13, regs.r14, regs.r15,
        regs.rdi, regs.rsi, regs.rbp, regs.rbx, regs.rdx, regs.rax, regs.rcx, regs.rsp, regs.rip, regs.rflags,
    ]);
    let (gs, fs): (u16, u16);
    unsafe { core::arch::asm!("mov {0:x}, gs", "mov {1:x}, fs", out(reg) gs, out(reg) fs, options(nomem, nostack)) };
    m[18] = regs.cs & 0xFFFF | (gs as u64) << 16 | (fs as u64) << 32 | (regs.ss & 0xFFFF) << 48;
    m[19] = t.sig.trap.1;
    m[20] = t.sig.trap.0;
    m[21] = t.saved_mask.unwrap_or(t.sigmask);
    m[22] = t.sig.trap.2;
    m[23] = fp;
    m
}

/// Consegna un segnale al thread corrente, preparando la chiamata al gestore.
pub fn deliver(regs: &mut Regs) {
    let t = current();
    let allowed = !t.sigmask;
    let Some(si) = t.sig.take(allowed).or_else(|| proc().sig.take(allowed)) else { return };
    let sig = si.signo;
    let act = proc().actions.g()[sig as usize];
    // Una chiamata di sistema interrotta: si ripete o restituisce EINTR.
    let restart = matches!(regs.vector, process::V_SYSCALL | process::V_INT80) && regs.ret() as i64 == -(ERESTART as i64);
    if act.handler <= 1 {
        if restart {
            regs.restart();
            regs.vector = 0;
        }
        if act.handler == 1 || matches!(sig, 17 | 18 | 23 | 28) {
            return;
        }
        if matches!(sig, 19..=22) {
            return; // sospensione dei processi non prevista
        }
        process::exit_group(sig);
    }
    if restart {
        if act.flags & SA_RESTART != 0 {
            regs.restart();
        } else {
            regs.set_ret(-(EINTR as i64) as u64);
        }
    }
    regs.vector = 0;
    if setup_frame(regs, t, &si, &act).is_err() {
        crate::serial_log(format_args!("[segnali] {}: stack non valido per il segnale {} (rsp {:#x})", proc().name, sig, regs.stack()));
        process::exit_group(11);
    }
    t.saved_mask = None;
    t.sigmask |= act.mask;
    if act.flags & SA_NODEFER == 0 {
        t.sigmask |= 1 << (sig - 1);
    }
    t.sigmask &= !(1 << (SIGKILL - 1) | 1 << (SIGSTOP - 1));
    if act.flags & SA_RESETHAND != 0 {
        proc().actions.g()[sig as usize].handler = 0;
    }
}

pub fn on_altstack(t: &Thread, sp: u64) -> bool {
    t.altstack.2 & 2 == 0 && sp > t.altstack.0 && sp <= t.altstack.0 + t.altstack.1
}

/// Quanto occupa lo stato di FPU e registri vettoriali nella cornice.
#[cfg(target_arch = "x86_64")]
pub fn fpu_size() -> usize {
    crate::gdt::XSAVE.load(core::sync::atomic::Ordering::Relaxed).max(512)
}

#[cfg(target_arch = "x86_64")]
pub fn fpu_out(fp: u64, size: usize) -> Result<(), i32> {
    let f = process::fpu_sync_out();
    let mut sw = [0u8; 48];
    let xs = crate::gdt::XSAVE.load(core::sync::atomic::Ordering::Relaxed) != 0;
    if xs {
        sw[0..4].copy_from_slice(&FP_MAGIC1.to_le_bytes());
        sw[4..8].copy_from_slice(&(size as u32 + 4).to_le_bytes());
        sw[8..16].copy_from_slice(&crate::gdt::XCR0.load(core::sync::atomic::Ordering::Relaxed).to_le_bytes());
        sw[16..20].copy_from_slice(&(size as u32).to_le_bytes());
    }
    mm::copy_out(fp, &f[..464])?;
    mm::copy_out(fp + 464, &sw)?;
    if xs {
        mm::copy_out(fp + 512, &f[512..size])?;
        put(fp + size as u64, FP_MAGIC2)?;
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
pub fn fpu_in(fp: u64) -> Result<(), i32> {
    let xs = crate::gdt::XSAVE.load(core::sync::atomic::Ordering::Relaxed);
    let f = process::fpu_sync_out();
    mm::copy_in(&mut f[..512], fp)?;
    let magic = u32::from_le_bytes(f[464..468].try_into().unwrap());
    if xs != 0 {
        if magic == FP_MAGIC1 {
            mm::copy_in(&mut f[512..xs], fp + 512)?;
            // Solo gli stati attivi e un'intestazione valida: altrimenti xrstor fallirebbe.
            let bv = u64::from_le_bytes(f[512..520].try_into().unwrap()) & crate::gdt::XCR0.load(core::sync::atomic::Ordering::Relaxed);
            f[512..520].copy_from_slice(&bv.to_le_bytes());
            f[520..576].fill(0);
        } else {
            f[512..576].fill(0);
            f[512] = 3;
        }
    }
    // MXCSR: bit riservati a zero.
    let mx = u32::from_le_bytes(f[24..28].try_into().unwrap()) & 0xFFFF;
    f[24..28].copy_from_slice(&mx.to_le_bytes());
    process::fpu_sync_in();
    Ok(())
}

#[cfg(target_arch = "x86_64")]
fn setup_frame(regs: &mut Regs, t: &mut Thread, si: &SigInfo, act: &Action) -> Result<(), i32> {
    if crate::compat::active() {
        return crate::compat::setup_frame(regs, t, si, act);
    }
    let fsize = fpu_size();
    let mut sp = regs.rsp;
    let on = on_altstack(t, sp);
    if act.flags & SA_ONSTACK != 0 && t.altstack.2 & 2 == 0 && !on {
        sp = t.altstack.0 + t.altstack.1;
    } else {
        sp -= 128; // zona rossa
    }
    let fp = (sp - (fsize as u64 + 4)) & !63;
    fpu_out(fp, fsize)?;
    // Cornice: indirizzo di ritorno, ucontext, siginfo.
    let info = (fp - 128) & !15;
    let uc = (info - UC_SIZE as u64) & !15;
    let frame = uc - 8;
    let stack_flags = if t.altstack.2 & 2 != 0 { 2u64 } else if on { 1 } else { 0 };
    put(uc, [if fsize > 512 { 7u64 } else { 6 }, 0, t.altstack.0, stack_flags, t.altstack.1])?;
    put(uc + 40, sigcontext(regs, t, fp))?;
    put(uc + 296, t.saved_mask.unwrap_or(t.sigmask))?;
    mm::copy_out(info, &si.encode())?;
    put(frame, act.restorer)?;
    regs.rsp = frame;
    regs.rip = act.handler;
    regs.rdi = si.signo as u64;
    regs.rsi = info;
    regs.rdx = uc;
    regs.rax = 0;
    regs.rflags &= !(0x100 | 0x400 | 0x1_0000);
    regs.cs = crate::gdt::USER_CS as u64;
    regs.ss = crate::gdt::USER_DS as u64;
    Ok(())
}

/// rt_sigreturn: ripristina tutto lo stato salvato da setup_frame.
#[cfg(target_arch = "x86_64")]
pub fn sigreturn(regs: &mut Regs) -> Result<(), i32> {
    let uc = regs.rsp; // l'indirizzo di ritorno e' gia' stato tolto
    let m: [u64; 32] = get(uc + 40)?;
    let mask: u64 = get(uc + 296)?;
    let t = current();
    [regs.r8, regs.r9, regs.r10, regs.r11, regs.r12, regs.r13, regs.r14, regs.r15] = m[..8].try_into().unwrap();
    [regs.rdi, regs.rsi, regs.rbp, regs.rbx, regs.rdx, regs.rax, regs.rcx, regs.rsp] = m[8..16].try_into().unwrap();
    regs.rip = m[16];
    regs.rflags = m[17] & 0x24_4DD5 | 0x202;
    let cs = (m[18] & 0xFFFF) as u16;
    regs.cs = if cs == crate::gdt::USER32_CS { cs as u64 } else { crate::gdt::USER_CS as u64 };
    regs.ss = crate::gdt::USER_DS as u64;
    if regs.rip >> 47 != 0 {
        return Err(EFAULT);
    }
    let fp = m[23];
    if fp != 0 {
        fpu_in(fp)?;
    }
    t.sigmask = mask & !(1 << (SIGKILL - 1) | 1 << (SIGSTOP - 1));
    t.saved_mask = None;
    let ss: [u64; 3] = get(uc + 16)?;
    if !on_altstack(t, regs.rsp) {
        t.altstack = (ss[0], ss[2], ss[1] as u32 & 2);
    }
    Ok(())
}

#[cfg(target_arch = "aarch64")]
#[path = "arm/segnali.rs"]
mod arco;
#[cfg(target_arch = "aarch64")]
pub use arco::{CODE, sigreturn};
#[cfg(target_arch = "aarch64")]
use arco::setup_frame;
