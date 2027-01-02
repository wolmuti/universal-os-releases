//! ARM64: la cornice dei segnali sullo stack del programma, come la prepara Linux (rt_sigframe).
//!
//! siginfo (128 byte), poi ucontext: bandiere, collegamento, stack alternativo, maschera (a 40), registri (a 176:
//! indirizzo dell'errore, x0...x30, sp, pc, stato), e da 464 i registri in virgola mobile.

use super::*;

const INFO: u64 = 128;
const CTX: u64 = 176;
const EXTRA: u64 = 464;
const SIZE: u64 = INFO + EXTRA + 4096;
const FPSIMD_MAGIC: u32 = 0x4650_8001;
/// Il programma torna dai gestori con questo pezzetto di codice (mov x8, #139; svc #0), messo dal caricatore
/// in cima allo stack: su ARM64 i programmi non ne forniscono uno loro.
pub const CODE: [u8; 8] = [0x68, 0x11, 0x80, 0xD2, 0x01, 0x00, 0x00, 0xD4];

pub(super) fn setup_frame(regs: &mut Regs, t: &mut Thread, si: &SigInfo, act: &Action) -> Result<(), i32> {
    let mut sp = regs.sp;
    let on = on_altstack(t, sp);
    if act.flags & SA_ONSTACK != 0 && t.altstack.2 & 2 == 0 && !on {
        sp = t.altstack.0 + t.altstack.1;
    }
    let frame = (sp - SIZE) & !15;
    let uc = frame + INFO;
    let stack_flags = if t.altstack.2 & 2 != 0 { 2u64 } else if on { 1 } else { 0 };
    mm::copy_out(frame, &si.encode())?;
    put(uc, [0u64, 0, t.altstack.0, stack_flags, t.altstack.1, t.saved_mask.unwrap_or(t.sigmask)])?;
    put(uc + CTX, t.sig.trap.2)?;
    put(uc + CTX + 8, regs.x)?;
    put(uc + CTX + 256, [regs.sp, regs.pc, regs.pstate])?;
    // Virgola mobile: intestazione, stato e controllo, 32 registri; poi la voce vuota che chiude l'elenco.
    let f = process::fpu_sync_out();
    let mut b = [0u8; 544];
    b[0..4].copy_from_slice(&FPSIMD_MAGIC.to_le_bytes());
    b[4..8].copy_from_slice(&528u32.to_le_bytes());
    b[8..16].copy_from_slice(&f[512..520]);
    b[16..528].copy_from_slice(&f[..512]);
    mm::copy_out(uc + EXTRA, &b)?;
    let tramp = if act.flags & 0x0400_0000 != 0 { act.restorer } else { proc().mm.as_ref().map(|m| m.g().stack_top).unwrap_or(0) };
    regs.sp = frame;
    regs.pc = act.handler;
    (regs.x[0], regs.x[1], regs.x[2]) = (si.signo as u64, frame, uc);
    regs.x[29] = 0;
    regs.x[30] = tramp;
    Ok(())
}

/// rt_sigreturn: ripristina tutto lo stato salvato da setup_frame.
pub fn sigreturn(regs: &mut Regs) -> Result<(), i32> {
    let uc = regs.sp + INFO;
    let head: [u64; 6] = get(uc)?;
    regs.x = get(uc + CTX + 8)?;
    let [sp, pc, pstate]: [u64; 3] = get(uc + CTX + 256)?;
    if pc >> 47 != 0 {
        return Err(EFAULT);
    }
    // Dello stato il programma decide solo le bandiere dei confronti.
    (regs.sp, regs.pc, regs.pstate) = (sp, pc, pstate & 0xF000_0000);
    let b: [u8; 528] = get(uc + EXTRA)?;
    if u32::from_le_bytes(b[0..4].try_into().unwrap()) == FPSIMD_MAGIC {
        let f = process::fpu_sync_out();
        f[..512].copy_from_slice(&b[16..528]);
        f[512..520].copy_from_slice(&b[8..16]);
        process::fpu_sync_in();
    }
    let t = current();
    t.sigmask = head[5] & !(1 << (SIGKILL - 1) | 1 << (SIGSTOP - 1));
    t.saved_mask = None;
    if !on_altstack(t, regs.sp) {
        t.altstack = (head[2], head[4], head[3] as u32 & 2);
    }
    Ok(())
}
