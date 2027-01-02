//! Semafori System V (semget, semop, semtimedop, semctl).
//! Li usano Audacity e altri programmi per accorgersi di una seconda copia aperta e per coordinare piu' processi.

use crate::errno::*;
use crate::mm::{get, put};
use crate::process::{self, NO_DEADLINE, Wake, cur_proc};
use crate::smp::Bkl;
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

const EIDRM: i32 = 43;
const IPC_CREAT: u32 = 0o1000;
const IPC_EXCL: u32 = 0o2000;
const IPC_NOWAIT: i16 = 0o4000;
const SEM_UNDO: i16 = 0x1000;
/// Come Linux: al massimo 32000 semafori per insieme e 32767 di valore.
const MAX_SEMS: usize = 32000;
const MAX_VAL: i32 = 32767;

struct Set {
    key: i32,
    mode: u32,
    vals: Vec<u16>,
    pids: Vec<u32>,
    cpid: u32,
    /// Chi aspetta: (posto del thread, numero dell'attesa).
    waiters: Vec<(usize, u64)>,
    /// Correzioni da disfare quando un processo esce: (processo, semaforo, quanto).
    undo: Vec<(u32, usize, i32)>,
    otime: u64,
    ctime: u64,
}

static SETS: Bkl<BTreeMap<u32, Set>> = Bkl::new(BTreeMap::new());

fn wake_all(s: &mut Set) {
    for (slot, seq) in s.waiters.drain(..) {
        if process::thread(slot).map(|t| t.seq == seq).unwrap_or(false) {
            process::wake(slot);
        }
    }
}

pub fn semget(key: i32, n: usize, flags: u32) -> Result<u64, i32> {
    let t = SETS.g();
    if key != 0 {
        if let Some((id, s)) = t.iter().find(|x| x.1.key == key) {
            if flags & (IPC_CREAT | IPC_EXCL) == IPC_CREAT | IPC_EXCL {
                return Err(EEXIST);
            }
            return if n > s.vals.len() { Err(EINVAL) } else { Ok(*id as u64) };
        }
        if flags & IPC_CREAT == 0 {
            return Err(ENOENT);
        }
    }
    if n == 0 || n > MAX_SEMS {
        return Err(EINVAL);
    }
    let id = t.keys().next_back().map(|x| x + 1).unwrap_or(1);
    let now = crate::time::real_ns() / 1_000_000_000;
    t.insert(id, Set { key, mode: flags & 0o777, vals: vec![0; n], pids: vec![0; n], cpid: cur_proc().pid, waiters: Vec::new(), undo: Vec::new(), otime: 0, ctime: now });
    Ok(id as u64)
}

/// Prova tutte le operazioni insieme: o passano tutte o nessuna. Err(true) = bisogna aspettare.
fn attempt(s: &mut Set, ops: &[(usize, i16, i16)], pid: u32) -> Result<(), bool> {
    let mut v = s.vals.clone();
    for &(n, op, _) in ops {
        let cur = v[n] as i32;
        if op == 0 {
            if cur != 0 {
                return Err(true);
            }
        } else {
            let new = cur + op as i32;
            if new < 0 {
                return Err(true);
            }
            if new > MAX_VAL {
                return Err(false);
            }
            v[n] = new as u16;
        }
    }
    for &(n, op, flg) in ops {
        if op != 0 {
            s.pids[n] = pid;
            if flg & SEM_UNDO != 0 {
                match s.undo.iter_mut().find(|u| u.0 == pid && u.1 == n) {
                    Some(u) => u.2 -= op as i32,
                    None => s.undo.push((pid, n, -(op as i32))),
                }
            }
        }
    }
    s.vals = v;
    s.otime = crate::time::real_ns() / 1_000_000_000;
    Ok(())
}

pub fn semop(id: u32, ptr: u64, n: usize, timeout: u64) -> Result<u64, i32> {
    if n == 0 || n > 500 {
        return Err(if n == 0 { EINVAL } else { E2BIG });
    }
    let mut ops = Vec::with_capacity(n);
    for i in 0..n {
        let o: [u16; 3] = get(ptr + i as u64 * 6)?;
        ops.push((o[0] as usize, o[1] as i16, o[2] as i16));
    }
    let deadline = if timeout == 0 {
        NO_DEADLINE
    } else {
        let ts: [i64; 2] = get(timeout)?;
        if ts[0] < 0 || ts[1] < 0 || ts[1] >= 1_000_000_000 {
            return Err(EINVAL);
        }
        crate::time::mono_ns().saturating_add((ts[0] as u64).saturating_mul(1_000_000_000).saturating_add(ts[1] as u64))
    };
    let pid = cur_proc().pid;
    loop {
        {
            let t = SETS.g();
            let s = t.get_mut(&id).ok_or(EINVAL)?;
            if ops.iter().any(|o| o.0 >= s.vals.len()) {
                return Err(EFBIG);
            }
            match attempt(s, &ops, pid) {
                Ok(()) => {
                    wake_all(s);
                    return Ok(0);
                }
                Err(false) => return Err(ERANGE),
                Err(true) => {}
            }
            if ops.iter().any(|o| o.2 & IPC_NOWAIT != 0) {
                return Err(EAGAIN);
            }
            let w = process::begin_wait();
            s.waiters.push(w);
        }
        let r = process::block(deadline);
        match SETS.g().get_mut(&id) {
            None => return Err(EIDRM),
            Some(s) => {
                let me = process::current().slot;
                s.waiters.retain(|w| w.0 != me);
            }
        }
        match r {
            Wake::Timeout => return Err(EAGAIN),
            Wake::Signal => return Err(EINTR),
            Wake::Event => {}
        }
    }
}

pub fn semctl(id: u32, num: usize, cmd: u32, arg: u64) -> Result<u64, i32> {
    let t = SETS.g();
    let cmd = cmd & 0xFF;
    // IPC_INFO e SEM_INFO: i limiti del sistema.
    if cmd == 3 || cmd == 19 {
        let info: [i32; 10] = [32000, 32000, 32000, 1024000000, 500, 32000, 32, 32000, MAX_VAL, 32000];
        put(arg, info)?;
        return Ok(t.keys().next_back().copied().unwrap_or(0) as u64);
    }
    let s = t.get_mut(&id).ok_or(EINVAL)?;
    let one = |n: usize, len: usize| if n < len { Ok(n) } else { Err(EINVAL) };
    match cmd {
        // IPC_RMID
        0 => {
            let mut s = t.remove(&id).unwrap();
            wake_all(&mut s);
            Ok(0)
        }
        // IPC_SET
        1 => {
            let mode: u32 = get(arg + 20)?;
            s.mode = mode & 0o777;
            Ok(0)
        }
        // IPC_STAT, SEM_STAT: struct semid64_ds (104 byte)
        2 | 18 => {
            let mut b = [0u64; 13];
            b[0] = s.key as u32 as u64;
            b[2] = (s.mode as u64) << 32;
            b[6] = s.otime;
            b[8] = s.ctime;
            b[10] = s.vals.len() as u64;
            put(arg, b)?;
            Ok(if cmd == 18 { id as u64 } else { 0 })
        }
        // GETPID, GETVAL
        11 => Ok(s.pids[one(num, s.vals.len())?] as u64),
        12 => Ok(s.vals[one(num, s.vals.len())?] as u64),
        // GETALL
        13 => {
            for (i, v) in s.vals.iter().enumerate() {
                put(arg + i as u64 * 2, *v)?;
            }
            Ok(0)
        }
        // GETNCNT, GETZCNT: quanti aspettano (non distinguiamo i due casi)
        14 | 15 => {
            one(num, s.vals.len())?;
            Ok(s.waiters.len() as u64)
        }
        // SETVAL
        16 => {
            let n = one(num, s.vals.len())?;
            let v = arg as i32;
            if !(0..=MAX_VAL).contains(&v) {
                return Err(ERANGE);
            }
            s.vals[n] = v as u16;
            s.pids[n] = cur_proc().pid;
            s.undo.retain(|u| u.1 != n);
            s.ctime = crate::time::real_ns() / 1_000_000_000;
            wake_all(s);
            Ok(0)
        }
        // SETALL
        17 => {
            let mut v = Vec::with_capacity(s.vals.len());
            for i in 0..s.vals.len() {
                let x: u16 = get(arg + i as u64 * 2)?;
                if x as i32 > MAX_VAL {
                    return Err(ERANGE);
                }
                v.push(x);
            }
            s.vals = v;
            s.undo.clear();
            s.ctime = crate::time::real_ns() / 1_000_000_000;
            wake_all(s);
            Ok(0)
        }
        _ => Err(EINVAL),
    }
}

/// Un processo e' uscito: si disfano le sue operazioni fatte con SEM_UNDO, cosi' un blocco non resta per sempre.
pub fn exit(pid: u32) {
    for s in SETS.g().values_mut() {
        let mut changed = false;
        s.undo.retain(|&(p, n, adj)| {
            if p != pid {
                return true;
            }
            if n < s.vals.len() {
                s.vals[n] = (s.vals[n] as i32 + adj).clamp(0, MAX_VAL) as u16;
                changed = true;
            }
            false
        });
        if changed {
            wake_all(s);
        }
    }
}
