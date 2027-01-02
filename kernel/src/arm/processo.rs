//! ARM64: la parte di process.rs che dipende dal processore (registri salvati, primo avvio dei thread,
//! ingresso da eccezioni, interrupt e chiamate di sistema).

use super::*;
use crate::arm::{gic, vettori};

/// Registri salvati all'ingresso nel nucleo, nell'ordine in cui stanno sullo stack (vedi arm/vettori.rs).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Regs {
    pub x: [u64; 31],
    pub sp: u64,
    pub pc: u64,
    pub pstate: u64,
    /// Da dove si e' entrati; per le chiamate di sistema V_SYSCALL.
    pub vector: u64,
    /// Numero della chiamata di sistema e primo argomento com'erano all'ingresso (per ripeterla).
    pub orig: u64,
    pub orig_x0: u64,
    pub esr: u64,
}

impl Regs {
    /// Registri di un programma che parte da `entry` con lo stack `sp`.
    pub fn user(entry: u64, sp: u64, _bits32: bool) -> Regs {
        Regs { pc: entry, sp, ..Default::default() }
    }
    #[inline]
    pub fn args(&self) -> [u64; 6] {
        [self.orig_x0, self.x[1], self.x[2], self.x[3], self.x[4], self.x[5]]
    }
    #[inline]
    pub fn ret(&self) -> u64 {
        self.x[0]
    }
    #[inline]
    pub fn set_ret(&mut self, v: u64) {
        self.x[0] = v;
    }
    #[inline]
    pub fn ip(&self) -> u64 {
        self.pc
    }
    #[inline]
    pub fn stack(&self) -> u64 {
        self.sp
    }
    #[inline]
    pub fn set_stack(&mut self, v: u64) {
        self.sp = v;
    }
    /// Fa ripetere la chiamata di sistema interrotta.
    pub fn restart(&mut self) {
        self.x[0] = self.orig_x0;
        self.pc -= 4;
    }
}

/// Registri in virgola mobile e NEON: 32 da 128 bit, poi stato e controllo.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Fpu(pub [u8; 528]);

impl Fpu {
    pub(super) fn fresh() -> Box<Fpu> {
        Box::new(Fpu([0; 528]))
    }
    pub(super) fn save(&mut self) {
        unsafe { vettori::osu_fpu_salva(self.0.as_mut_ptr()) }
    }
    pub(super) fn load(&self) {
        unsafe { vettori::osu_fpu_carica(self.0.as_ptr()) }
    }
}

pub(super) fn arch_out(prev: &mut Thread) {
    prev.fpu.save();
    prev.fs_base = vettori::tls();
}
pub(super) fn arch_in(next: &mut Thread) {
    vettori::set_tls(next.fs_base);
    next.fpu.load();
}
pub(super) unsafe fn switch_stack(save: *mut u64, to: u64) {
    unsafe { vettori::osu_switch_stack(save, to) }
}

pub(super) fn setup_kthread(t: &mut Thread, f: extern "C" fn() -> !) {
    // Lo stack iniziale imita quello lasciato da switch_stack: x19...x30.
    let top = paging::phys_to_virt(t.kstack) as u64 + KSTACK;
    let sp = (top - 96) as *mut u64;
    unsafe {
        for i in 0..12 {
            *sp.add(i) = 0;
        }
        *sp = f as *const () as u64;
        *sp.add(11) = vettori::osu_kthread_start as *const () as u64;
    }
    t.krsp = sp as u64;
}

/// Prepara lo stack del kernel di un thread perche' al primo avvio salti in modalita' utente.
pub fn launch(t: &mut Thread, regs: &Regs) {
    let top = paging::phys_to_virt(t.kstack) as u64 + KSTACK;
    let r = (top - size_of::<Regs>() as u64) as *mut Regs;
    unsafe {
        *r = *regs;
        // Si torna sempre a un programma a 64 bit con gli interrupt accesi.
        (*r).pstate = regs.pstate & 0xF000_0000;
        let sp = (r as *mut u64).sub(12);
        for i in 0..12 {
            *sp.add(i) = 0;
        }
        *sp.add(11) = vettori::osu_user_start as *const () as u64;
        t.krsp = sp as u64;
    }
    t.state = State::Ready;
    enqueue(t.slot, true);
}

pub fn inherit(t: &mut Thread) {
    let c = current();
    c.fpu.save();
    t.fpu.0.copy_from_slice(&c.fpu.0);
    t.fs_base = vettori::tls();
    t.tls = c.tls;
    t.sigmask = c.sigmask;
}

pub fn reset_cpu_state() {
    let t = current();
    *t.fpu = *Fpu::fresh();
    t.fpu.load();
    t.fs_base = 0;
    vettori::set_tls(0);
}

/// I programmi d'esempio interni esistono solo per i PC.
pub fn spawn(_name: &str, _image: &[u8]) -> Result<u32, &'static str> {
    Err(crate::lingua::t("non disponibile su ARM64", "not available on ARM64"))
}

fn fault_signal(regs: &mut Regs, sig: i32, code: i32, addr: u64) {
    if crate::android::TRACE && proc().droid {
        crate::android::trace(regs.pc, regs.sp, addr);
    }
    let mut si = SigInfo::new(sig, code);
    si.addr = addr;
    let t = current();
    t.sig.trap = (regs.esr >> 26, regs.esr, addr);
    signal::force(t, si, regs);
}

pub(crate) extern "C" fn trap_rust(regs: &mut Regs) {
    let kind = regs.vector;
    let user = kind == 2 || kind == 3;
    regs.vector = 0;
    match kind {
        1 | 3 => irq(regs, user),
        0 | 2 => sync(regs, user),
        _ => panic!("ingresso nel nucleo non previsto ({kind}) a {:#x}, esr {:#x}", regs.pc, vettori::esr()),
    }
}

fn irq(regs: &mut Regs, user: bool) {
    match gic::ack() {
        gic::PPI_TIMER | gic::PPI_TIMER_EL2 => {
            gic::rearm();
            interrupts::own_tick();
            smp::eoi();
            smp::broadcast_tick();
            this().resched.store(true, Ordering::Relaxed);
        }
        gic::SGI_RESCHED => {
            smp::eoi();
            this().idle.store(false, Ordering::Relaxed);
            this().resched.store(true, Ordering::Relaxed);
        }
        gic::SGI_FLUSH => {
            smp::ack_flush();
            smp::eoi();
            return;
        }
        1020.. => return,
        _ => {
            smp::eoi();
            return;
        }
    }
    if user {
        smp::lock();
        tick_current();
        exit_to_user(regs);
    }
}

fn sync(regs: &mut Regs, user: bool) {
    let (esr, addr) = (vettori::esr(), vettori::far());
    let ec = esr >> 26 & 0x3F;
    regs.esr = esr;
    if user && ec == 0x15 {
        (regs.orig, regs.orig_x0, regs.vector) = (regs.x[8], regs.x[0], V_SYSCALL);
        smp::lock();
        current().syscalls += 1;
        crate::syscall::dispatch(regs);
        exit_to_user(regs);
        return;
    }
    let had = smp::owned();
    if !had {
        smp::lock();
    }
    // Pagina mancante o non permessa, per il codice (0x20, 0x21) o per i dati (0x24, 0x25).
    let abort = matches!(ec, 0x20 | 0x21 | 0x24 | 0x25);
    if abort && addr < 1 << 47 && current().proc.is_some() {
        let (write, exec) = (ec >= 0x24 && esr & 1 << 6 != 0, ec < 0x24);
        let mm = current().proc.as_ref().unwrap().p.g().mm.clone();
        let r = match &mm {
            Some(m) => m.g().fault(addr, write, exec),
            None => Fault::NoMap,
        };
        drop(mm);
        if r == Fault::Ok {
            if user { exit_to_user(regs) } else if !had { smp::unlock() }
            return;
        }
        if user {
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
        match ec {
            0x20 | 0x24 => fault_signal(regs, 11, 1, addr),
            0x22 | 0x26 => fault_signal(regs, 7, 1, addr),
            0x2C => fault_signal(regs, 8, 7, regs.pc),
            0x30..=0x3C => fault_signal(regs, 5, 1, regs.pc),
            _ => fault_signal(regs, 4, 1, regs.pc),
        }
        exit_to_user(regs);
        return;
    }
    if let Some(f) = mm::fixup(regs.pc) {
        regs.pc = f;
        if !had {
            smp::unlock();
        }
        return;
    }
    // Il ritorno in modalita' utente e' fallito (registri rovinati dal programma).
    if regs.pc == &raw const vettori::osu_eret as u64 {
        exit_group(11);
    }
    if ec == 0x3C {
        crate::say!("Eccezione BREAKPOINT gestita a {:#x}: il kernel continua a funzionare.", "BREAKPOINT exception handled at {:#x}: the kernel keeps running.", regs.pc);
        regs.pc += 4;
        if !had {
            smp::unlock();
        }
        return;
    }
    panic!("eccezione {ec:#x} (esr {esr:#x}, indirizzo {addr:#x}) a {:#x}\n{regs:x?}", regs.pc);
}
