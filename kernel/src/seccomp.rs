//! Filtri sulle chiamate di sistema (seccomp-BPF): un programma rinuncia per sempre a cio' che non
//! gli serve. Li usa il recinto di sicurezza di Firefox. I filtri si aggiungono e non si tolgono, e
//! passano ai thread e ai processi figli.

use crate::errno::*;
use crate::mm::get;
use crate::process::{self, Regs, cur_proc, current, proc};
use crate::signal::{self, SigInfo};
use alloc::sync::Arc;
use alloc::vec::Vec;

const ARCH_X86_64: u32 = 0xC000_003E;
const SIGSYS: i32 = 31;

const KILL_PROCESS: u32 = 0x8000_0000;
const KILL_THREAD: u32 = 0;
const TRAP: u32 = 0x0003_0000;
const ERRNO: u32 = 0x0005_0000;
const TRACE: u32 = 0x7FF0_0000;
const LOG: u32 = 0x7FFC_0000;
const ALLOW: u32 = 0x7FFF_0000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Op {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

pub struct Filter {
    prog: Vec<Op>,
    prev: Option<Arc<Filter>>,
    /// Lunghezza della catena, per non farla crescere senza limite.
    total: usize,
}

/// Un programma e' accettato solo se ogni istruzione e' tra quelle permesse e ogni salto resta dentro:
/// cosi' `run` non ha bisogno di difendersi.
fn valid(p: &[Op]) -> bool {
    let n = p.len();
    if n == 0 || n > 4096 || p[n - 1].code & 7 != 6 {
        return false;
    }
    p.iter().enumerate().all(|(i, o)| {
        let left = n - i - 1;
        match o.code {
            0x20 => o.k < 64 && o.k % 4 == 0,            // A = dati[k]
            0x80 | 0x81 | 0x00 | 0x01 | 0x07 | 0x87 => true, // lunghezza, costanti, scambi con X
            0x60 | 0x61 | 0x02 | 0x03 => o.k < 16,       // memoria
            0x34 => o.k != 0,                            // divisione per una costante
            0x64 | 0x74 => o.k < 32,
            0x04 | 0x0C | 0x14 | 0x1C | 0x24 | 0x2C | 0x3C | 0x44 | 0x4C | 0x54 | 0x5C | 0x6C | 0x7C | 0x84 | 0xA4 | 0xAC => true,
            0x05 => (o.k as usize) < left,
            0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D | 0x45 | 0x4D => (o.jt as usize) < left && (o.jf as usize) < left,
            0x06 | 0x16 => true,
            _ => false,
        }
    })
}

fn run(p: &[Op], data: &[u32; 16]) -> u32 {
    let (mut a, mut x, mut m, mut i) = (0u32, 0u32, [0u32; 16], 0usize);
    loop {
        let o = p[i];
        i += 1;
        // Il bit 3 sceglie X invece della costante.
        let v = if o.code & 8 != 0 { x } else { o.k };
        match o.code {
            0x20 => a = data[o.k as usize / 4],
            0x80 => a = 64,
            0x81 => x = 64,
            0x00 => a = o.k,
            0x01 => x = o.k,
            0x60 => a = m[o.k as usize],
            0x61 => x = m[o.k as usize],
            0x02 => m[o.k as usize] = a,
            0x03 => m[o.k as usize] = x,
            0x07 => x = a,
            0x87 => a = x,
            0x04 | 0x0C => a = a.wrapping_add(v),
            0x14 | 0x1C => a = a.wrapping_sub(v),
            0x24 | 0x2C => a = a.wrapping_mul(v),
            0x34 | 0x3C => a = match a.checked_div(v) {
                Some(q) => q,
                None => return KILL_THREAD,
            },
            0x44 | 0x4C => a |= v,
            0x54 | 0x5C => a &= v,
            0x64 | 0x6C => a = a.checked_shl(v).unwrap_or(0),
            0x74 | 0x7C => a = a.checked_shr(v).unwrap_or(0),
            0x84 => a = a.wrapping_neg(),
            0xA4 | 0xAC => a ^= v,
            0x05 => i += o.k as usize,
            0x06 => return o.k,
            0x16 => return a,
            _ => {
                let yes = match o.code & 0xF0 {
                    0x10 => a == v,
                    0x20 => a > v,
                    0x30 => a >= v,
                    _ => a & v != 0,
                };
                i += if yes { o.jt } else { o.jf } as usize;
            }
        }
    }
}

/// Decide su una chiamata. `Some(r)`: non va eseguita e il risultato e' `r` (in rax).
pub fn check(regs: &Regs, arch: u32) -> Option<u64> {
    let t = current();
    let mut f = t.seccomp.as_ref()?;
    let a = [regs.rdi, regs.rsi, regs.rdx, regs.r10, regs.r8, regs.r9];
    let mut d = [0u32; 16];
    (d[0], d[1], d[2], d[3]) = (regs.orig as u32, arch, regs.rip as u32, (regs.rip >> 32) as u32);
    for (i, v) in a.iter().enumerate() {
        (d[4 + i * 2], d[5 + i * 2]) = (*v as u32, (*v >> 32) as u32);
    }
    // Vale la risposta piu' severa: la piu' piccola come numero con segno.
    let mut r = ALLOW;
    loop {
        let v = run(&f.prog, &d);
        if ((v & 0xFFFF_0000) as i32) < (r & 0xFFFF_0000) as i32 {
            r = v;
        }
        match &f.prev {
            Some(p) => f = p,
            None => break,
        }
    }
    let data = r & 0xFFFF;
    match r & 0xFFFF_0000 {
        ALLOW | LOG => None,
        ERRNO => Some(-(data.min(4095) as i64) as u64),
        TRACE => Some(-(ENOSYS as i64) as u64),
        TRAP => {
            let mut s = SigInfo::new(SIGSYS, 1);
            (s.errno, s.addr, s.value) = (data as i32, regs.rip, regs.orig | (arch as u64) << 32);
            signal::force(t, s, regs);
            // Il programma vede rax com'era prima della chiamata: di solito il risultato lo mette lui.
            Some(regs.orig)
        }
        k => {
            crate::serial_log(format_args!("[recinto] {} ({}): chiamata {} non permessa, chiuso", proc().name, cur_proc().pid, regs.orig));
            if k == KILL_THREAD && cur_proc().p.g().threads.len() > 1 {
                process::exit_thread(SIGSYS);
            }
            process::exit_group(SIGSYS)
        }
    }
}

const TSYNC: u64 = 1;

/// seccomp(2).
pub fn seccomp(op: u64, flags: u64, arg: u64) -> Result<u64, i32> {
    match op {
        0 if flags == 0 && arg == 0 => {
            // Modo stretto: solo read, write, exit e rt_sigreturn.
            let mut p = Vec::new();
            p.push(Op { code: 0x20, k: 0, ..Default::default() });
            for (i, n) in [0u32, 1, 60, 15].iter().enumerate() {
                p.push(Op { code: 0x15, jt: 4 - i as u8, jf: 0, k: *n });
            }
            p.push(Op { code: 0x06, k: KILL_THREAD, ..Default::default() });
            p.push(Op { code: 0x06, k: ALLOW, ..Default::default() });
            install(p, 0)
        }
        1 => {
            // 1 = tutti i thread, 2 = registra, 4 = mitigazioni: gli altri qui non ci sono.
            if flags & !7 != 0 {
                return Err(EINVAL);
            }
            // L'indirizzo si legge prima di tutto: i programmi provano con uno nullo se i filtri ci sono.
            let (len, at): (u64, u64) = (get::<u16>(arg)? as u64, get(arg + 8)?);
            if len == 0 || len > 4096 {
                return Err(EINVAL);
            }
            // Senza rinunciare a nuovi privilegi un filtro potrebbe ingannare un programma di sistema.
            if !proc().no_new_privs && proc().uid != 0 {
                return Err(EACCES);
            }
            let p: Vec<Op> = (0..len).map(|i| get::<Op>(at + i * 8)).collect::<Result<_, _>>()?;
            if !valid(&p) {
                return Err(EINVAL);
            }
            install(p, flags)
        }
        2 => match get::<u32>(arg)? {
            KILL_PROCESS | KILL_THREAD | TRAP | ERRNO | TRACE | LOG | ALLOW => Ok(0),
            _ => Err(EOPNOTSUPP),
        },
        _ => Err(EINVAL),
    }
}

fn install(prog: Vec<Op>, flags: u64) -> Result<u64, i32> {
    let t = current();
    let prev = t.seccomp.clone();
    let total = prog.len() + 4 + prev.as_ref().map_or(0, |p| p.total);
    if total > 32768 {
        return Err(ENOMEM);
    }
    if flags & TSYNC != 0 {
        // Un thread con filtri diversi dai miei non si puo' allineare: si risponde con il suo numero.
        for &s in &proc().threads {
            let Some(o) = process::thread(s) else { continue };
            let ok = match (&o.seccomp, &prev) {
                (None, _) => true,
                (Some(theirs), mine) => {
                    let mut f = mine.as_ref();
                    loop {
                        match f {
                            Some(m) if Arc::ptr_eq(m, theirs) => break true,
                            Some(m) => f = m.prev.as_ref(),
                            None => break false,
                        }
                    }
                }
            };
            if !ok {
                return Ok(o.tid as u64);
            }
        }
    }
    let f = Arc::new(Filter { prog, prev, total });
    if flags & TSYNC != 0 {
        for &s in &proc().threads {
            if let Some(o) = process::thread(s) {
                o.seccomp = Some(f.clone());
            }
        }
    }
    current().seccomp = Some(f);
    Ok(0)
}
