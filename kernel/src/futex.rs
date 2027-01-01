//! Futex: attese veloci su una parola di memoria, base di mutex e thread.

use crate::errno::*;
use crate::mm::{self, get, put};
use crate::paging::{ADDR, P, pte};
use crate::process::{self, NO_DEADLINE, Thread, Wake, proc};
use crate::smp::Bkl;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

struct Waiter {
    slot: usize,
    seq: u64,
    bits: u32,
}
/// La chiave e' (spazio, indirizzo) per i futex privati, (0, indirizzo fisico) per i condivisi.
type Key = (u64, u64);
static TABLE: Bkl<BTreeMap<Key, Vec<Waiter>>> = Bkl::new(BTreeMap::new());

fn key(a: u64) -> Result<Key, i32> {
    let _: u32 = get(a)?; // carica la pagina
    let m = proc().mm.as_ref().ok_or(EFAULT)?.g();
    match m.find(a) {
        Some((_, v)) if v.shared => match pte(m.pml4, a, false, true) {
            Some(e) if *e & P != 0 => Ok((0, (*e & ADDR) + (a & 4095))),
            _ => Err(EFAULT),
        },
        _ => Ok((m.pml4, a)),
    }
}

fn wake_key(k: Key, n: u32, bits: u32) -> u32 {
    let mut done = 0;
    let t = TABLE.g();
    if let Some(l) = t.get_mut(&k) {
        let mut i = 0;
        while i < l.len() && done < n {
            if l[i].bits & bits == 0 {
                i += 1;
                continue;
            }
            let w = l.remove(i);
            if process::thread(w.slot).map(|t| t.seq == w.seq).unwrap_or(false) {
                process::thread(w.slot).unwrap().uaddr_futex = 1;
                process::wake(w.slot);
                done += 1;
            }
        }
        if l.is_empty() {
            t.remove(&k);
        }
    }
    done
}

pub fn wake_addr(a: u64, n: u32) {
    if let Ok(k) = key(a) {
        wake_key(k, n, u32::MAX);
    }
}

fn wait(a: u64, val: u32, bits: u32, deadline: u64) -> Result<u64, i32> {
    let k = key(a)?;
    if get::<u32>(a)? != val {
        return Err(EAGAIN);
    }
    let (slot, seq) = process::begin_wait();
    process::current().uaddr_futex = 0;
    TABLE.g().entry(k).or_default().push(Waiter { slot, seq, bits });
    let r = process::block(deadline);
    if process::current().uaddr_futex == 1 {
        return Ok(0);
    }
    // Non e' stato un risveglio: togliersi dalla coda (che puo' essere cambiata con requeue).
    for l in TABLE.g().values_mut() {
        l.retain(|w| w.seq != seq);
    }
    TABLE.g().retain(|_, l| !l.is_empty());
    match r {
        Wake::Timeout => Err(ETIMEDOUT),
        Wake::Signal => Err(if deadline == NO_DEADLINE { ERESTART } else { EINTR }),
        Wake::Event => Ok(0),
    }
}

pub fn futex(a: u64, op: u32, val: u32, t: u64, a2: u64, v3: u32) -> Result<u64, i32> {
    let cmd = op & 0x7F;
    if a & 3 != 0 {
        return Err(EINVAL);
    }
    let deadline = |rel: bool| -> Result<u64, i32> {
        if t == 0 {
            return Ok(NO_DEADLINE);
        }
        let ts: [i64; 2] = get(t)?;
        if ts[0] < 0 || ts[1] < 0 || ts[1] >= 1_000_000_000 {
            return Err(if ts[0] < 0 { ETIMEDOUT } else { EINVAL });
        }
        let ns = (ts[0] as u64).saturating_mul(1_000_000_000).saturating_add(ts[1] as u64);
        let now = crate::time::mono_ns();
        Ok(if rel {
            now.saturating_add(ns)
        } else if op & 0x100 != 0 {
            (now.saturating_add(ns)).saturating_sub(crate::time::real_ns()).max(1)
        } else {
            ns.max(1)
        })
    };
    match cmd {
        0 => wait(a, val, u32::MAX, deadline(true)?),
        9 => {
            if v3 == 0 {
                return Err(EINVAL);
            }
            wait(a, val, v3, deadline(false)?)
        }
        1 => Ok(wake_key(key(a)?, val, u32::MAX) as u64),
        10 => Ok(wake_key(key(a)?, val, v3) as u64),
        3 | 4 => {
            if cmd == 4 && get::<u32>(a)? != v3 {
                return Err(EAGAIN);
            }
            let (k1, k2) = (key(a)?, key(a2)?);
            let n = wake_key(k1, val, u32::MAX);
            let max = t as u32 as usize;
            let tb = TABLE.g();
            let mut moved: Vec<Waiter> = Vec::new();
            if k1 != k2 {
                if let Some(l) = tb.get_mut(&k1) {
                    moved = l.drain(..max.min(l.len())).collect();
                    if l.is_empty() {
                        tb.remove(&k1);
                    }
                }
            }
            let m = moved.len();
            if m > 0 {
                tb.entry(k2).or_default().extend(moved);
            }
            Ok(n as u64 + m as u64)
        }
        5 => {
            // WAKE_OP
            let (opc, cmp) = (v3 >> 28 & 0xF, v3 >> 24 & 0xF);
            let mut arg = v3 >> 12 & 0xFFF;
            let carg = v3 & 0xFFF;
            if opc & 8 != 0 {
                arg = 1 << (arg & 31);
            }
            let old: u32 = get(a2)?;
            let new = match opc & 7 {
                0 => arg,
                1 => old.wrapping_add(arg),
                2 => old | arg,
                3 => old & !arg,
                _ => old ^ arg,
            };
            // Nessun altro core puo' cambiarla a meta': confronto e scambio atomico.
            let mut cur = old;
            loop {
                let r = cas(a2, cur, match opc & 7 { 0 => arg, 1 => cur.wrapping_add(arg), 2 => cur | arg, 3 => cur & !arg, _ => cur ^ arg })?;
                if r == cur {
                    break;
                }
                cur = r;
            }
            let _ = new;
            let mut n = wake_key(key(a)?, val, u32::MAX);
            let (c, d) = (cur as i32, carg as i32);
            if match cmp { 0 => c == d, 1 => c != d, 2 => c < d, 3 => c <= d, 4 => c > d, _ => c >= d } {
                n += wake_key(key(a2)?, t as u32, u32::MAX);
            }
            Ok(n as u64)
        }
        6 | 8 | 13 => {
            // Mutex con eredita' della priorita' (qui senza priorita').
            let me = process::current().tid;
            let dl = if cmd == 8 || t == 0 { NO_DEADLINE } else { deadline(false)? };
            loop {
                let v = cas(a, 0, me)?;
                if v == 0 {
                    return Ok(0);
                }
                if v & 0x3FFF_FFFF == me {
                    return Err(EDEADLK);
                }
                if v & 0x4000_0000 != 0 && v & 0x3FFF_FFFF == 0 {
                    if cas(a, v, me | 0x8000_0000)? == v {
                        return Ok(0);
                    }
                    continue;
                }
                if cmd == 8 {
                    return Err(EAGAIN);
                }
                let w = v | 0x8000_0000;
                if w != v && cas(a, v, w)? != v {
                    continue;
                }
                match wait(a, w, u32::MAX, dl) {
                    Ok(_) | Err(EAGAIN) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        7 => {
            put(a, 0u32)?;
            wake_key(key(a)?, 1, u32::MAX);
            Ok(0)
        }
        _ => Err(ENOSYS),
    }
}

/// Confronto e scambio atomico su memoria utente; restituisce il valore trovato.
pub fn cas(a: u64, old: u32, new: u32) -> Result<u32, i32> {
    // Una scrittura dello stesso valore rende la pagina presente e scrivibile.
    let m = proc().mm.as_ref().ok_or(EFAULT)?.g();
    let _: u32 = get(a)?;
    if pte(m.pml4, a, false, true).map(|e| *e & crate::paging::W == 0).unwrap_or(true) && m.fault(a, true, false) != mm::Fault::Ok {
        return Err(EFAULT);
    }
    // La pagina e' presente e scrivibile, e il blocco del nucleo impedisce che cambi: l'operazione atomica del processore basta.
    let p = unsafe { &*(a as *const core::sync::atomic::AtomicU32) };
    Ok(match p.compare_exchange(old, new, core::sync::atomic::Ordering::SeqCst, core::sync::atomic::Ordering::SeqCst) {
        Ok(v) | Err(v) => v,
    })
}

/// Alla fine di un thread libera i mutex "robusti" che possedeva.
pub fn exit_robust(t: &mut Thread) {
    let head = core::mem::take(&mut t.robust);
    if head == 0 || proc().mm.is_none() {
        return;
    }
    let run = || -> Result<(), i32> {
        let off: i64 = get(head + 8)?;
        let mut e: u64 = get(head)?;
        let mut n = 0;
        while e & !1 != head && n < 2048 {
            let a = ((e & !1) as i64 + off) as u64;
            let v: u32 = get(a)?;
            if v & 0x3FFF_FFFF == t.tid {
                put(a, v & 0x8000_0000 | 0x4000_0000)?;
                wake_addr(a, 1);
            }
            e = get(e & !1)?;
            n += 1;
        }
        Ok(())
    };
    let _ = run();
}
