//! Chiamate di sistema con numeri e convenzioni di Linux x86_64.

use crate::errno::*;
use crate::file::{self, *};
use crate::fs::{self, Dev, Kind, Node, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG, S_IFSOCK};
use crate::mm::{self, PROT_WRITE, Vma, get, put, read_cstr, read_vec};
use crate::pipe::Pipe;
use crate::process::{self, NO_DEADLINE, PosixTimer, Process, Regs, WaitQueue, Wake, begin_wait, block, cur_proc, current, proc};
use crate::signal::{self, SigInfo};
use crate::smp::Bkl;
use crate::time::{mono_ns, real_ns};
use crate::{elf, futex, guardia, gdt, memory, paging, socket};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

type R = Result<u64, i32>;
const AT_FDCWD: i32 = -100;
const AT_EMPTY_PATH: u32 = 0x1000;
const NS: u64 = 1_000_000_000;

/// Registro delle chiamate sulla seriale (comando `traccia`).
pub static TRACE: AtomicBool = AtomicBool::new(false);
static UNKNOWN: Bkl<[u64; 8]> = Bkl::new([0; 8]);

/// Ultime chiamate non riuscite dei programmi Android (solo con android::TRACE).
static FAILED: Bkl<alloc::collections::VecDeque<(u32, u32, u32, [u64; 4], i32)>> = Bkl::new(alloc::collections::VecDeque::new());

fn failures(tid: u32) {
    let pid = cur_proc().pid;
    for f in FAILED.g().iter().filter(|f| f.0 == pid).rev().take(20) {
        crate::serial_log(format_args!("[errori] {} {tid} chiamata {} {:x?} errore {}", f.1, f.2, f.3, f.4));
    }
}

/// Opzioni che nessun nucleo conosce: Chromium e altri le provano apposta e si fermano se vengono accettate.
pub fn unknown_flags(nr: u64, a: &[u64; 6]) -> bool {
    let nb = O_NONBLOCK | O_CLOEXEC;
    let (f, known) = match nr {
        290 => (a[1], nb | 1),
        283 => (a[1], nb),
        288 | 289 => (a[3], nb),
        291 => (a[0], O_CLOEXEC),
        292 => (a[2], O_CLOEXEC),
        293 => (a[1], nb | 0x4080),
        294 => (a[0], nb),
        316 => (a[4], 7),
        318 => (a[2], 7),
        332 => (a[2], 0x7900),
        434 => (a[1], O_NONBLOCK | 0x80),
        _ => return false,
    };
    f as u32 & !known != 0
}

/// Come ci presentiamo ai filtri sulle chiamate di sistema.
#[cfg(target_arch = "x86_64")]
const ARCH: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const ARCH: u32 = 0xC000_00B7;

pub fn dispatch(regs: &mut Regs) {
    #[cfg(target_arch = "x86_64")]
    let (nr, a) = (regs.orig, regs.args());
    // Su ARM64 numeri e qualche argomento sono diversi: da qui in poi valgono quelli dei PC.
    #[cfg(target_arch = "aarch64")]
    let (nr, a) = {
        let mut a = regs.args();
        match crate::arm::chiamate::traduci(regs.orig, &mut a) {
            Some(n) => (n, a),
            None => {
                if TRACE.load(Ordering::Relaxed) {
                    crate::serial_log(format_args!("[{}] chiamata ARM64 {} sconosciuta", current().tid, regs.orig));
                }
                return regs.set_ret(-(ENOSYS as i64) as u64);
            }
        }
    };
    if TRACE.load(Ordering::Relaxed) {
        crate::serial_log(format_args!("[{}] {} {:x} {:x} {:x} {:x} {:x} {:x}", current().tid, nr, a[0], a[1], a[2], a[3], a[4], a[5]));
    }
    if let Some(r) = crate::seccomp::check(regs, ARCH) {
        regs.set_ret(r);
        return;
    }
    let r = match nr {
        15 => {
            if signal::sigreturn(regs).is_err() {
                process::exit_group(11);
            }
            regs.vector = 0;
            return;
        }
        56 => clone(regs, a[0], a[1], a[2], a[3], a[4]),
        57 => clone(regs, 17, 0, 0, 0, 0),
        58 => clone(regs, 0x4111, 0, 0, 0, 0),
        59 => return exec(regs, AT_FDCWD, a[0], a[1], a[2], 0),
        322 => return exec(regs, a[0] as i32, a[1], a[2], a[3], a[4] as u32),
        _ if unknown_flags(nr, &a) => Err(EINVAL),
        _ => call(nr, a),
    };
    regs.set_ret(match r {
        #[cfg(target_arch = "aarch64")]
        Ok(v) => crate::arm::chiamate::risultato(regs.orig, &regs.args(), v),
        #[cfg(target_arch = "x86_64")]
        Ok(v) => v,
        Err(e) => -(e as i64) as u64,
    });
    crate::guardia::hold();
    if crate::android::TRACE && proc().droid {
        if let Err(e) = r {
            if ![EAGAIN, EINTR, ENOENT, ETIMEDOUT].contains(&e) && ![3, 157].contains(&nr) {
                let mut l = FAILED.g();
                if l.len() >= 400 {
                    l.pop_front();
                }
                l.push_back((cur_proc().pid, current().tid, nr as u32, [a[0], a[1], a[2], a[3]], e));
            }
        }
    }
    if TRACE.load(Ordering::Relaxed) {
        crate::serial_log(format_args!("[{}] {} = {:x}", current().tid, nr, regs.ret()));
    }
}

/// int 0x80 dai programmi a 64 bit: Wine lo usa solo per set_thread_area.
#[cfg(target_arch = "x86_64")]
pub fn int80(regs: &mut Regs) {
    if crate::compat::active() {
        return crate::compat::dispatch(regs);
    }
    // Le chiamate a 32 bit hanno altri numeri: chi ha dei filtri non le puo' usare per aggirarli.
    if current().seccomp.is_some() {
        process::exit_group(31);
    }
    regs.rax = match regs.rax as u32 {
        243 => match set_thread_area(regs.rbx & 0xFFFF_FFFF) {
            Ok(_) => 0,
            Err(e) => -(e as i64) as u64,
        },
        _ => -(ENOSYS as i64) as u64,
    };
}

#[cfg(target_arch = "x86_64")]
pub fn set_thread_area(p: u64) -> R {
    let mut d: [u32; 4] = get(p)?;
    let t = current();
    if d[0] == u32::MAX {
        let i = (0..3).find(|&i| t.tls[i] == 0).ok_or(ESRCH)?;
        d[0] = (gdt::TLS_FIRST + i) as u32;
        put(p, d[0])?;
    }
    let i = (d[0] as usize).wrapping_sub(gdt::TLS_FIRST);
    if i >= 3 {
        return Err(EINVAL);
    }
    t.tls[i] = gdt::user_desc(&d);
    gdt::load_tls(&t.tls);
    Ok(0)
}

/// Piccola area del processo, una per thread, per ricomporre dati prima di spedirli.
pub fn scratch(len: usize) -> Result<u64, i32> {
    let size = 0x11000u64;
    if len as u64 > size {
        return Err(EMSGSIZE);
    }
    let a = mm::MMAP_TOP + current().slot as u64 * size;
    let m = proc().mm.as_ref().ok_or(EFAULT)?.g();
    if m.find(a).is_none() {
        m.insert(a, Vma { end: a + size, prot: 3, shared: false, node: None, grows: false });
    }
    Ok(a)
}

pub fn path(a: u64) -> Result<String, i32> {
    let v = read_cstr(a, 4096)?;
    Ok(match String::from_utf8(v) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    })
}
/// Toglie le barre finali, lasciando "/" quando il percorso e' la radice.
fn no_slash(p: &str) -> &str {
    match p.trim_end_matches('/') {
        "" if !p.is_empty() => "/",
        t => t,
    }
}
fn base(fd: i32, p: &str) -> Result<Arc<Node>, i32> {
    if p.starts_with('/') || fd == AT_FDCWD {
        return Ok(proc().cwd.clone());
    }
    file::get(fd)?.node().cloned().ok_or(ENOTDIR)
}
fn find(fd: i32, p: &str, follow: bool) -> Result<Arc<Node>, i32> {
    fs::walk(&base(fd, p)?, p, follow)?.node.ok_or(ENOENT)
}
fn secs(ts: [i64; 2]) -> Result<u64, i32> {
    if ts[0] < 0 || ts[1] < 0 || ts[1] >= NS as i64 {
        return Err(EINVAL);
    }
    Ok((ts[0] as u64).saturating_mul(NS).saturating_add(ts[1] as u64))
}
fn rel(a: u64) -> Result<u64, i32> {
    if a == 0 {
        return Ok(NO_DEADLINE);
    }
    let t = secs(get(a)?)?;
    Ok(if t == 0 { 0 } else { mono_ns().saturating_add(t) })
}
fn ts(v: u64) -> [u64; 2] {
    [v / NS, v % NS]
}

pub fn call(nr: u64, a: [u64; 6]) -> R {
    let (fd, fd2) = (a[0] as i32, a[1] as i32);
    let ok = Ok(0);
    match nr {
        0 => rw(fd, a[1], a[2] as usize, None, false),
        1 => rw(fd, a[1], a[2] as usize, None, true),
        2 => open(AT_FDCWD, a[0], a[1] as u32, a[2] as u32),
        3 => {
            if let Ok(f) = file::get(fd) {
                if let Some(n) = f.node() {
                    unlock_pid(n.ino);
                }
            }
            file::close(fd).map(|_| 0)
        }
        4 => stat_out(&find(AT_FDCWD, &path(a[0])?, true)?, a[1]),
        5 => fstat(fd, a[1]),
        6 => stat_out(&find(AT_FDCWD, &path(a[0])?, false)?, a[1]),
        7 => poll(a[0], a[1] as usize, if (a[2] as i32) < 0 { NO_DEADLINE } else if a[2] == 0 { 0 } else { mono_ns() + a[2] * 1_000_000 }),
        8 => lseek(fd, a[1] as i64, a[2] as u32),
        9 => mmap(a[0], a[1], a[2] as u32, a[3] as u32, a[4] as i32, a[5]),
        10 => {
            let (s, e) = range(a[0], a[1])?;
            if s == e {
                return ok;
            }
            let m = proc().mm.as_ref().unwrap().g();
            let mut prot = a[2] as u32 & 7;
            let mut s = s;
            if a[2] & 0x0100_0000 != 0 {
                s = m.find(s).ok_or(ENOMEM)?.0; // PROT_GROWSDOWN
            }
            if prot != 0 {
                prot |= 1;
            }
            if m.protect(s, e, prot) { ok } else { Err(ENOMEM) }
        }
        11 => {
            let (s, e) = range(a[0], a[1])?;
            if s == e {
                return Err(EINVAL);
            }
            proc().mm.as_ref().unwrap().g().unmap(s, e);
            ok
        }
        12 => brk(a[0]),
        13 => {
            let s = a[0] as i32;
            if !(1..=64).contains(&s) || a[1] != 0 && (s == 9 || s == 19) {
                return Err(EINVAL);
            }
            let act = &mut proc().actions.g()[s as usize];
            let old = *act;
            if a[1] != 0 {
                let n: [u64; 4] = get(a[1])?;
                *act = signal::Action { handler: n[0], flags: n[1], restorer: n[2], mask: n[3] };
            }
            if a[2] != 0 {
                put(a[2], [old.handler, old.flags, old.restorer, old.mask])?;
            }
            ok
        }
        14 => {
            let t = current();
            let old = t.sigmask;
            if a[1] != 0 {
                let s: u64 = get(a[1])?;
                t.sigmask = match a[0] {
                    0 => old | s,
                    1 => old & !s,
                    2 => s,
                    _ => return Err(EINVAL),
                } & !(1 << 8 | 1 << 18);
            }
            if a[2] != 0 {
                put(a[2], old)?;
            }
            ok
        }
        16 => ioctl(fd, a[1] as u32, a[2]),
        17 => rw(fd, a[1], a[2] as usize, Some(a[3]), false),
        18 => rw(fd, a[1], a[2] as usize, Some(a[3]), true),
        19 => vec(fd, a[1], a[2] as usize, None, false),
        20 => vec(fd, a[1], a[2] as usize, None, true),
        295 | 327 => vec(fd, a[1], a[2] as usize, if a[3] as i64 == -1 { None } else { Some(a[3]) }, false),
        296 | 328 => vec(fd, a[1], a[2] as usize, if a[3] as i64 == -1 { None } else { Some(a[3]) }, true),
        21 => access(AT_FDCWD, a[0], a[1] as u32, 0),
        269 => access(fd, a[1], a[2] as u32, 0),
        439 => access(fd, a[1], a[2] as u32, a[3] as u32),
        22 => pipe(a[0], 0),
        293 => pipe(a[0], a[1] as u32),
        23 => {
            let dl = if a[4] == 0 {
                NO_DEADLINE
            } else {
                let t: [u64; 2] = get(a[4])?;
                let v = t[0] * NS + t[1] * 1000;
                if v == 0 { 0 } else { mono_ns().saturating_add(v) }
            };
            select(a[0] as usize, a[1], a[2], a[3], dl)
        }
        270 => {
            if a[5] != 0 {
                let m: [u64; 2] = get(a[5])?;
                if m[0] != 0 {
                    temp_mask(get(m[0])?);
                }
            }
            select(a[0] as usize, a[1], a[2], a[3], rel(a[4])?)
        }
        271 => {
            if a[3] != 0 {
                temp_mask(get(a[3])?);
            }
            poll(a[0], a[1] as usize, rel(a[2])?)
        }
        24 => {
            process::yield_now();
            ok
        }
        25 => mremap(a[0], a[1], a[2], a[3] as u32, a[4]),
        26 => ok, // msync: le pagine condivise sono quelle della cache
        27 => {
            let n = a[1].div_ceil(4096);
            for i in 0..n {
                let m = proc().mm.as_ref().unwrap().g();
                if m.find(a[0] + i * 4096).is_none() {
                    return Err(ENOMEM);
                }
                let p = paging::pte(m.pml4, a[0] + i * 4096, false, true).map(|e| *e & paging::P != 0).unwrap_or(false);
                put(a[2] + i, p as u8)?;
            }
            ok
        }
        28 => {
            let (s, e) = range(a[0], a[1])?;
            let m = proc().mm.as_ref().unwrap().g();
            match a[2] {
                4 | 8 => {
                    let l: Vec<(u64, u64)> = m.vmas.range(..e).filter(|(_, v)| v.end > s && !(v.shared && v.node.is_none())).map(|(k, v)| (s.max(*k), e.min(v.end))).collect();
                    if a[2] == 8 && l.iter().any(|&(k, _)| m.find(k).map(|x| x.1.node.is_some()).unwrap_or(false)) {
                        return Err(EINVAL);
                    }
                    for (x, y) in l {
                        m.discard(x, y);
                    }
                    ok
                }
                0..=3 | 10..=21 => ok,
                _ => Err(EINVAL),
            }
        }
        29 => shmget(a[0] as i32, a[1], a[2] as u32),
        64 => crate::sem::semget(a[0] as i32, a[1] as usize, a[2] as u32),
        65 => crate::sem::semop(a[0] as u32, a[1], a[2] as usize, 0),
        66 => crate::sem::semctl(a[0] as u32, a[1] as usize, a[2] as u32, a[3]),
        220 => crate::sem::semop(a[0] as u32, a[1], a[2] as usize, a[3]),
        30 => shmat(a[0] as u32, a[1], a[2] as u32),
        31 => shmctl(a[0] as u32, a[1] as u32, a[2]),
        67 => shmdt(a[0]),
        32 => file::install(file::get(fd)?, false, 0).map(|x| x as u64),
        33 | 292 => {
            let f = file::get(fd)?;
            if fd == fd2 {
                return if nr == 33 { Ok(a[1]) } else { Err(EINVAL) };
            }
            if a[1] >= proc().rlimit[7].0 {
                return Err(EBADF);
            }
            file::install_at(f, a[1] as usize, nr == 292 && a[2] as u32 & O_CLOEXEC != 0);
            Ok(a[1])
        }
        34 => {
            begin_wait();
            block(NO_DEADLINE);
            Err(EINTR)
        }
        35 => sleep(secs(get(a[0])?)?, a[1]),
        230 => {
            let t = secs(get(a[2])?)?;
            if a[1] & 1 == 0 {
                return sleep(t, a[3]);
            }
            let now = clock(a[0] as i32)?;
            if t <= now {
                return ok;
            }
            begin_wait();
            while {
                match block(mono_ns() + (t - now)) {
                    Wake::Signal => return Err(ERESTART),
                    Wake::Timeout => false,
                    Wake::Event => clock(a[0] as i32)? < t,
                }
            } {
                begin_wait();
            }
            ok
        }
        36 => {
            put(a[1], itimer(None))?;
            ok
        }
        37 => {
            let o = itimer(Some([0, 0, a[0], 0]));
            Ok(o[2] + (o[3] > 0) as u64)
        }
        38 => {
            let v = if a[1] != 0 { get(a[1])? } else { [0; 4] };
            if a[0] != 0 {
                return ok; // ITIMER_VIRTUAL e PROF: accettati, mai scattati
            }
            let o = itimer(Some(v));
            if a[2] != 0 {
                put(a[2], o)?;
            }
            ok
        }
        39 => Ok(process::seen_pid(cur_proc().pid) as u64),
        40 => sendfile(fd, fd2, a[2], a[3] as usize),
        326 => copy_range(fd, a[1], a[2] as i32, a[3], a[4] as usize),
        41 => socket::socket(a[0] as u32, a[1] as u32, a[2] as u32),
        42 => socket::connect(fd, a[1], a[2] as u32),
        43 => socket::accept(fd, a[1], a[2], 0),
        288 => socket::accept(fd, a[1], a[2], a[3] as u32),
        44 => socket::sendto(fd, a[1], a[2] as usize, a[3] as u32, a[4], a[5] as u32),
        45 => socket::recvfrom(fd, a[1], a[2] as usize, a[3] as u32, a[4], a[5]),
        46 => socket::sendmsg(fd, a[1], a[2] as u32),
        47 => socket::recvmsg(fd, a[1], a[2] as u32),
        307 => {
            let mut n = 0;
            for i in 0..a[2].min(1024) {
                match socket::sendmsg(fd, a[1] + i * 64, a[3] as u32) {
                    Ok(k) => put(a[1] + i * 64 + 56, k as u32)?,
                    Err(e) => return if n > 0 { Ok(n) } else { Err(e) },
                }
                n += 1;
            }
            Ok(n)
        }
        299 => {
            let mut n = 0;
            for i in 0..a[2].min(1024) {
                // Dopo il primo messaggio non aspetta piu'.
                match socket::recvmsg(fd, a[1] + i * 64, a[3] as u32 | if n > 0 { 0x40 } else { 0 }) {
                    Ok(k) => put(a[1] + i * 64 + 56, k as u32)?,
                    Err(e) => return if n > 0 { Ok(n) } else { Err(e) },
                }
                n += 1;
            }
            Ok(n)
        }
        48 => socket::shutdown(fd, a[1] as u32),
        49 => socket::bind(fd, a[1], a[2] as u32),
        50 => socket::listen(fd),
        51 => socket::getname(fd, a[1], a[2], false),
        52 => socket::getname(fd, a[1], a[2], true),
        53 => socket::socketpair(a[0] as u32, a[1] as u32, a[3]),
        54 => socket::setsockopt(fd, a[1] as u32, a[2] as u32, a[3], a[4] as u32),
        55 => socket::getsockopt(fd, a[1] as u32, a[2] as u32, a[3], a[4]),
        60 => process::exit_thread(a[0] as i32),
        231 => process::exit_group((a[0] as i32 & 0xFF) << 8),
        61 => wait4(a[0] as i32, a[1], a[2] as u32, a[3]),
        247 => waitid(a[0] as u32, a[1] as i32, a[2], a[3] as u32),
        // Il segnale con cui Android chiede a un processo di descriversi: serve ptrace, che non c'e'.
        62 | 129 if a[1] == 35 && proc().droid => Err(EPERM),
        200 | 234 | 297 if a[if nr == 200 { 1 } else { 2 }] == 35 && proc().droid => Err(EPERM),
        62 => kill(a[0] as i32, a[1] as i32),
        200 => tkill(None, a[0] as u32, a[1] as i32),
        234 => tkill(Some(a[0] as u32), a[1] as u32, a[2] as i32),
        129 | 297 => {
            let (tid, s, p) = if nr == 129 { (None, a[1] as i32, a[2]) } else { (Some(a[1] as u32), a[2] as i32, a[3]) };
            let raw: [u8; 128] = get(p)?;
            let mut si = SigInfo::from_user(s);
            si.code = i32::from_le_bytes(raw[8..12].try_into().unwrap());
            si.value = u64::from_le_bytes(raw[24..32].try_into().unwrap());
            if !(1..=64).contains(&s) {
                return Err(EINVAL);
            }
            let dest = tid.and_then(process::by_tid).and_then(|t| t.proc.clone()).or_else(|| process::by_pid(a[0] as u32)).ok_or(ESRCH)?;
            if !may_signal(&dest) {
                return Err(EPERM);
            }
            if s == 6 && crate::android::TRACE && proc().droid {
                crate::binder::history(process::current().tid);
                failures(process::current().tid);
            }
            match tid {
                Some(t) => signal::send_thread(process::by_tid(t).ok_or(ESRCH)?, si),
                None => signal::send_process(&process::by_pid(a[0] as u32).ok_or(ESRCH)?, si),
            }
            ok
        }
        63 => {
            let mut b = [0u8; 390];
            for (i, s) in ["Linux", "wolmuti-os", "6.8.0-osu", "#1 SMP PREEMPT Wolmuti OS", MACCHINA, "(none)"].iter().enumerate() {
                b[i * 65..i * 65 + s.len()].copy_from_slice(s.as_bytes());
            }
            put(a[0], b)?;
            ok
        }
        72 => fcntl(fd, a[1] as u32, a[2]),
        73 => flock(fd, a[1] as u32),
        74 | 75 => {
            if let Some(n) = file::get(fd)?.node() {
                n.flush_host()?;
            }
            ok
        }
        162 | 306 | 277 => ok,
        76 => {
            let n = find(AT_FDCWD, &path(a[0])?, true)?;
            writable(&n)?;
            n.prepare()?;
            n.truncate(a[1]);
            n.flush_host()?;
            ok
        }
        77 => {
            let f = file::get(fd)?;
            let n = f.node().ok_or(EINVAL)?;
            if !f.writable() {
                return Err(EINVAL);
            }
            n.truncate(a[1]);
            ok
        }
        285 => {
            let f = file::get(fd)?;
            let n = f.node().ok_or(ENODEV)?;
            let end = a[2].checked_add(a[3]).ok_or(EFBIG)?;
            match a[1] {
                0 => {
                    if end > n.size() {
                        n.truncate(end);
                    }
                    ok
                }
                1 => ok,
                3 => {
                    let z = [0u8; 4096];
                    let e = end.min(n.size());
                    let mut o = a[2];
                    while o < e {
                        let k = (e - o).min(4096);
                        n.write_at(o, &z[..k as usize])?;
                        o += k;
                    }
                    ok
                }
                _ => Err(EOPNOTSUPP),
            }
        }
        78 | 217 => getdents(fd, a[1], a[2] as usize, nr == 217),
        79 => {
            let p = fs::seen(&proc().cwd.path());
            if p.len() + 1 > a[1] as usize {
                return Err(ERANGE);
            }
            mm::copy_out(a[0], p.as_bytes())?;
            put(a[0] + p.len() as u64, 0u8)?;
            Ok(p.len() as u64 + 1)
        }
        80 | 81 => {
            let (n, m) = if nr == 80 { punto(&path(a[0])?, true)? } else { (file::get(fd)?.node().cloned().ok_or(ENOTDIR)?, u32::MAX) };
            if !n.is_dir() {
                return Err(ENOTDIR);
            }
            if !fs::may(&n, proc().uid, 1) {
                return Err(EACCES);
            }
            (proc().cwd, proc().sp.cwd_m) = (n, m);
            fs_shared();
            ok
        }
        161 => {
            let (n, m) = punto(&path(a[0])?, true)?;
            if !n.is_dir() {
                return Err(ENOTDIR);
            }
            // Senza essere amministratore va bene solo una radice preparata dall'amministratore: in una
            // propria si potrebbero ingannare i programmi con privilegi.
            let safe = |n: &Arc<Node>| n.i.g().uid == 0 && n.i.g().mode & 0o022 == 0;
            // In uno spazio degli utenti chi ha la capacita' puo' chiudersi dove vuole, ma da li' in poi
            // nessun programma gli dara' privilegi.
            let isolato = proc().sp.utente && proc().sp.caps.eff >> 18 & 1 != 0;
            if proc().uid != 0 && !isolato && !(safe(&n) && n.lookup("etc").is_some_and(|e| safe(&e))) {
                return Err(EPERM);
            }
            if isolato {
                (proc().no_new_privs, proc().sp.stretta) = (true, true);
            }
            proc().root = (!Arc::ptr_eq(&n, &fs::root())).then_some(n);
            proc().sp.radice_m = m;
            fs_shared();
            ok
        }
        82 => rename(AT_FDCWD, a[0], AT_FDCWD, a[1], 0),
        264 => rename(fd, a[1], a[2] as i32, a[3], 0),
        316 => rename(fd, a[1], a[2] as i32, a[3], a[4] as u32),
        83 => mkdir(AT_FDCWD, a[0], a[1] as u32),
        258 => mkdir(fd, a[1], a[2] as u32),
        84 => unlink(AT_FDCWD, a[0], true),
        87 => unlink(AT_FDCWD, a[0], false),
        263 => unlink(fd, a[1], a[2] & 0x200 != 0),
        85 => open(AT_FDCWD, a[0], O_CREAT | O_WRONLY | O_TRUNC, a[1] as u32),
        257 => open(fd, a[1], a[2] as u32, a[3] as u32),
        437 => {
            let h: [u64; 3] = get(a[2])?;
            open(fd, a[1], h[0] as u32, h[1] as u32)
        }
        86 => link(AT_FDCWD, a[0], AT_FDCWD, a[1], 0),
        265 => link(fd, a[1], a[2] as i32, a[3], a[4] as u32),
        88 => symlink(a[0], AT_FDCWD, a[1]),
        266 => symlink(a[0], a[1] as i32, a[2]),
        89 => readlink(AT_FDCWD, a[0], a[1], a[2] as usize),
        267 => readlink(fd, a[1], a[2], a[3] as usize),
        90 => chmod(&find(AT_FDCWD, &path(a[0])?, true)?, a[1] as u32),
        91 => match file::get(fd)?.node() {
            Some(n) => chmod(n, a[1] as u32),
            None => ok,
        },
        268 => chmod(&find(fd, &path(a[1])?, true)?, a[2] as u32),
        // fchmodat2 con AT_SYMLINK_NOFOLLOW: i collegamenti non hanno permessi propri.
        452 => {
            let n = find(fd, &path(a[1])?, a[3] & 0x100 == 0)?;
            if matches!(n.i.g().kind, Kind::Link(_)) { Err(EOPNOTSUPP) } else { chmod(&n, a[2] as u32) }
        }
        92 | 94 => chown(&find(AT_FDCWD, &path(a[0])?, nr == 92)?, a[1] as u32, a[2] as u32),
        93 => match file::get(fd)?.node() {
            Some(n) => chown(n, a[1] as u32, a[2] as u32),
            None => ok,
        },
        260 => {
            let p = path(a[1])?;
            if p.is_empty() {
                return ok;
            }
            chown(&find(fd, &p, a[4] & 0x100 == 0)?, a[2] as u32, a[3] as u32)
        }
        95 => {
            let o = proc().umask;
            proc().umask = a[0] as u32 & 0o777;
            fs_shared();
            Ok(o as u64)
        }
        96 => {
            if a[0] != 0 {
                let t = real_ns();
                put(a[0], [t / NS, t % NS / 1000])?;
            }
            if a[1] != 0 {
                put(a[1], 0u64)?;
            }
            ok
        }
        97 => {
            let l = proc().rlimit.get(a[0] as usize).ok_or(EINVAL)?;
            put(a[1], [l.0, l.1])?;
            ok
        }
        160 => {
            *proc().rlimit.get_mut(a[0] as usize).ok_or(EINVAL)? = get(a[1])?;
            ok
        }
        302 => {
            let p = if a[0] == 0 { cur_proc().clone() } else { process::by_pid(a[0] as u32).ok_or(ESRCH)? };
            let l = p.p.g().rlimit.get_mut(a[1] as usize).ok_or(EINVAL)?;
            let old = *l;
            if a[2] != 0 {
                let n: [u64; 2] = get(a[2])?;
                *l = (n[0], n[1]);
            }
            if a[3] != 0 {
                put(a[3], [old.0, old.1])?;
            }
            ok
        }
        98 => {
            let mut v = [0u64; 18];
            let t: u64 = proc().threads.iter().filter_map(|&s| process::thread(s)).map(|t| t.cpu_ns).sum();
            if a[0] as i32 != -1 {
                v[0] = t / NS;
                v[1] = t % NS / 1000;
                v[4] = proc().mm.as_ref().map(|m| m.g().rss * 4).unwrap_or(0);
            }
            put(a[1], v)?;
            ok
        }
        99 => {
            let mut v = [0u64; 14];
            v[0] = mono_ns() / NS;
            v[4] = memory::total_pages() as u64 * 4096;
            v[5] = memory::free_pages() as u64 * 4096 + fs::cached_pages() * 2048;
            v[10] = process::PROCS.g().len() as u64;
            v[13] = 1;
            put(a[0], v)?;
            ok
        }
        100 => {
            if a[0] != 0 {
                put(a[0], [current().cpu_ns / 10_000_000, 0, 0, 0])?;
            }
            Ok(mono_ns() / 10_000_000)
        }
        102 | 104 | 107 | 108 | 105 | 106 | 113 | 114 | 117 | 119 | 116 | 118 | 120 | 115 | 122 | 123 if proc().sp.utente => spazi_ids(nr, a),
        102 if proc().droid => Ok(proc().ruid as u64),
        102 | 107 => Ok(proc().uid as u64),
        105 | 106 | 113 | 114 | 117 | 119 | 116 | 118 | 115 if proc().droid => droid_ids(nr, a),
        104 | 108 => Ok(proc().gid as u64),
        105 | 106 => if a[0] as u32 == proc().uid || proc().uid == 0 { proc().uid = a[0] as u32; ok } else { Err(EPERM) },
        113 | 117 | 114 | 119 => {
            let want = a[0] as u32;
            if want != u32::MAX && proc().uid != 0 && want != if matches!(nr, 113 | 117) { proc().uid } else { proc().gid } {
                return Err(EPERM);
            }
            ok
        }
        118 | 120 => {
            let v = if nr == 118 { proc().uid } else { proc().gid };
            for p in &a[..3] {
                put(*p, v)?;
            }
            ok
        }
        115 => {
            if a[0] > 0 {
                put(a[1], proc().gid)?;
            }
            Ok(1)
        }
        116 => ok,
        122 => Ok(proc().uid as u64),
        123 => Ok(proc().gid as u64),
        109 => {
            let p = if a[0] == 0 { cur_proc().clone() } else { process::by_pid(a[0] as u32).ok_or(ESRCH)? };
            p.p.g().pgid = if a[1] == 0 { p.pid } else { a[1] as u32 };
            ok
        }
        110 if proc().sp.init == cur_proc().pid => Ok(0),
        110 => Ok(process::seen_pid(proc().ppid) as u64),
        111 => Ok(proc().pgid as u64),
        121 => Ok(if a[0] == 0 { proc().pgid } else { process::by_pid(a[0] as u32).ok_or(ESRCH)?.p.g().pgid } as u64),
        112 => {
            let pid = cur_proc().pid;
            (proc().sid, proc().pgid, proc().tty) = (pid, pid, None);
            Ok(pid as u64)
        }
        124 => Ok(if a[0] == 0 { proc().sid } else { process::by_pid(a[0] as u32).ok_or(ESRCH)?.p.g().sid } as u64),
        125 => {
            let h: [u32; 2] = get(a[0])?;
            if h[0] != 0x2008_0522 {
                put(a[0], 0x2008_0522u32)?;
                return if a[1] == 0 { ok } else { Err(EINVAL) };
            }
            if a[1] != 0 {
                let who = if h[1] == 0 { cur_proc().clone() } else { process::by_pid(h[1]).ok_or(ESRCH)? };
                let c = *caps_of(who.p.g());
                let w = |s: u32| [(c.eff >> s) as u32, (c.perm >> s) as u32, (c.inh >> s) as u32];
                put(a[1], [w(0), w(32)])?;
            }
            ok
        }
        126 if proc().droid || proc().sp.utente => {
            let d: [[u32; 3]; 2] = get(a[1])?;
            let w = |i: usize| d[0][i] as u64 | (d[1][i] as u64) << 32;
            let c = caps_of(proc());
            if w(1) & !c.perm != 0 || w(0) & !w(1) != 0 {
                return Err(EPERM);
            }
            (c.eff, c.perm, c.inh) = (w(0), w(1), w(2));
            c.amb &= c.perm & c.inh;
            ok
        }
        126 => ok,
        127 => {
            put(a[0], current().sig.set | proc().sig.set)?;
            ok
        }
        128 => {
            let set: u64 = get(a[0])?;
            let dl = rel(a[2])?;
            loop {
                if let Some(s) = signal::dequeue(set) {
                    if a[1] != 0 {
                        mm::copy_out(a[1], &s.encode())?;
                    }
                    return Ok(s.signo as u64);
                }
                if dl == 0 {
                    return Err(EAGAIN);
                }
                // Mentre aspetta, i segnali attesi devono poterlo svegliare.
                let t = current();
                let old = t.sigmask;
                t.sigmask &= !set;
                t.awaited = old & set;
                begin_wait();
                let r = block(dl);
                (t.sigmask, t.awaited) = (old, 0);
                match r {
                    Wake::Timeout => return Err(EAGAIN),
                    Wake::Signal if (t.sig.set | proc().sig.set) & set == 0 => return Err(EINTR),
                    _ => {}
                }
            }
        }
        130 => {
            temp_mask(get(a[0])?);
            begin_wait();
            block(NO_DEADLINE);
            Err(EINTR)
        }
        131 => {
            let t = current();
            let old = t.altstack;
            let on = 0;
            if a[0] != 0 {
                let n: [u64; 3] = get(a[0])?;
                t.altstack = if n[1] as u32 & 2 != 0 { (0, 0, 2) } else { (n[0], n[2], 0) };
            }
            if a[1] != 0 {
                put(a[1], [old.0, if old.2 & 2 != 0 { 2 } else { on }, old.1])?;
            }
            ok
        }
        132 | 235 | 261 | 280 => utimes(nr, a),
        133 => mknod(AT_FDCWD, a[0], a[1] as u32),
        259 => mknod(fd, a[1], a[2] as u32),
        135 => ok,
        137 | 138 => {
            let node = if nr == 137 { Some(find(AT_FDCWD, &path(a[0])?, true)?) } else { file::get(fd)?.node().cloned() };
            let data = node.is_some_and(|n| n.path().starts_with("/dati"));
            let (all, free) = space(data);
            let t = memory::total_pages() as u64;
            put(a[1], [0xEF53u64, 4096, all / 4096, free / 4096, free / 4096, 1 << 20, 1 << 19, t, 255, 4096, 0x20, 0, 0, 0, 0])?;
            ok
        }
        140 => Ok(20),
        141 | 142 | 144 | 251 | 314 => ok,
        143 => {
            put(a[1], 0u32)?;
            ok
        }
        145 | 252 => ok,
        146 => Ok(99),
        147 => Ok(1),
        148 => {
            put(a[1], ts(4_000_000))?;
            ok
        }
        315 => {
            let mut v = [0u8; 48];
            v[0] = 48;
            mm::copy_out(a[1], &v)?;
            ok
        }
        149 | 150 | 151 | 152 | 325 => ok, // mlock: non c'e' swap
        157 => prctl(a),
        317 => crate::seccomp::seccomp(a[0], a[1], a[2]),
        #[cfg(target_arch = "x86_64")]
        158 => {
            match a[0] {
                0x1002 => {
                    if a[1] >> 47 != 0 {
                        return Err(EPERM);
                    }
                    current().fs_base = a[1];
                    gdt::wrmsr(gdt::FS_BASE, a[1]);
                }
                0x1001 => {
                    if a[1] >> 47 != 0 {
                        return Err(EPERM);
                    }
                    current().gs_base = a[1];
                    gdt::wrmsr(gdt::KERNEL_GS_BASE, a[1]);
                }
                0x1003 => put(a[1], gdt::rdmsr(gdt::FS_BASE))?,
                0x1004 => put(a[1], gdt::rdmsr(gdt::KERNEL_GS_BASE))?,
                _ => return Err(EINVAL),
            }
            ok
        }
        186 => Ok(process::seen_pid(current().tid) as u64),
        187 | 221 => ok,
        // Le etichette di sicurezza di Android si accettano e si ignorano: qui i permessi li decide altro.
        188..=190 if android_root() && path(a[1])?.starts_with("security.") => ok,
        188..=199 if proc().droid => xattr(nr, a),
        188..=190 => Err(EOPNOTSUPP),
        191..=193 => Err(ENODATA),
        194..=196 => ok,
        197..=199 => Err(ENODATA),
        201 => {
            let t = real_ns() / NS;
            if a[0] != 0 {
                put(a[0], t)?;
            }
            Ok(t)
        }
        202 => futex::futex(a[0], a[1] as u32, a[2] as u32, a[3], a[4], a[5] as u32),
        203 => ok,
        204 => {
            let n = (a[1] as usize).min(128) & !7;
            if n == 0 {
                return Err(EINVAL);
            }
            let mut v = [0u8; 128];
            let m = if gdt::NCPU.load(Ordering::Relaxed) >= 64 { u64::MAX } else { (1u64 << gdt::NCPU.load(Ordering::Relaxed)) - 1 };
            v[..8].copy_from_slice(&m.to_le_bytes());
            mm::copy_out(a[2], &v[..n])?;
            Ok(n as u64)
        }
        #[cfg(target_arch = "x86_64")]
        205 => set_thread_area(a[0]),
        213 | 291 => {
            let fl = if nr == 291 { a[0] as u32 & O_CLOEXEC != 0 } else { false };
            file::install(File::new(FileKind::Epoll(Epoll::new()), 2), fl, 0).map(|x| x as u64)
        }
        232 | 281 | 441 => {
            let f = file::get(fd)?;
            let FileKind::Epoll(e) = &f.kind else { return Err(EINVAL) };
            if nr != 232 && a[4] != 0 {
                temp_mask(get(a[4])?);
            }
            let dl = if nr == 441 {
                rel(a[3])?
            } else if (a[3] as i32) < 0 {
                NO_DEADLINE
            } else if a[3] == 0 {
                0
            } else {
                mono_ns() + a[3] * 1_000_000
            };
            if a[2] as i32 <= 0 {
                return Err(EINVAL);
            }
            e.wait(a[1], a[2] as usize, dl).map(|x| x as u64)
        }
        233 => {
            let f = file::get(fd)?;
            let FileKind::Epoll(e) = &f.kind else { return Err(EINVAL) };
            let t = file::get(a[2] as i32)?;
            let (ev, d) = if a[1] != 2 { (get::<u32>(a[3])?, get::<u64>(a[3] + file::EPOLL_DATO)?) } else { (0, 0) };
            e.ctl(a[1] as i32, a[2] as i32, &t, ev, d).map(|_| 0)
        }
        218 => {
            current().clear_tid = a[0];
            Ok(current().tid as u64)
        }
        222 => timer_create(a[0] as i32, a[1], a[2]),
        223 => {
            let v: [u64; 4] = get(a[2])?;
            let clk_real = false;
            let _ = clk_real;
            let old = timer_get(a[0] as usize)?;
            if a[3] != 0 {
                put(a[3], old)?;
            }
            let t = proc().timers[a[0] as usize].as_mut().unwrap();
            t.interval = v[0] * NS + v[1];
            let val = v[2] * NS + v[3];
            t.next = if val == 0 { 0 } else if a[1] & 1 != 0 { val } else { mono_ns() + val };
            if t.next != 0 {
                process::add_alarm(t.next, cur_proc().pid);
            }
            ok
        }
        224 => {
            put(a[1], timer_get(a[0] as usize)?)?;
            ok
        }
        225 => ok,
        226 => {
            *proc().timers.get_mut(a[0] as usize).ok_or(EINVAL)? = None;
            ok
        }
        227 => Err(EPERM),
        228 => {
            put(a[1], ts(clock(a[0] as i32)?))?;
            ok
        }
        229 => {
            clock(a[0] as i32)?;
            if a[1] != 0 {
                put(a[1], ts(1))?;
            }
            ok
        }
        237 | 238 | 256 | 279 => ok, // NUMA: un solo nodo
        239 => {
            if a[0] != 0 {
                put(a[0], 0u32)?;
            }
            if a[1] != 0 && a[2] > 0 {
                for i in 0..(a[2].div_ceil(64)).min(16) {
                    put(a[1] + i * 8, (i == 0) as u64)?;
                }
            }
            ok
        }
        253 => file::install(File::new(FileKind::Inotify, 0), false, 0).map(|x| x as u64),
        294 => file::install(File::new(FileKind::Inotify, a[0] as u32 & O_NONBLOCK), a[0] as u32 & O_CLOEXEC != 0, 0).map(|x| x as u64),
        254 => {
            static WD: AtomicU32 = AtomicU32::new(1);
            find(AT_FDCWD, &path(a[1])?, true)?;
            Ok(WD.fetch_add(1, Ordering::Relaxed) as u64)
        }
        255 => ok,
        262 => {
            let p = path(a[1])?;
            if p.is_empty() && a[3] as u32 & AT_EMPTY_PATH != 0 {
                return if fd == AT_FDCWD { stat_out(&proc().cwd.clone(), a[2]) } else { fstat(fd, a[2]) };
            }
            stat_out(&find(fd, &p, a[3] & 0x100 == 0)?, a[2])
        }
        332 => statx(fd, a[1], a[2] as u32, a[4]),
        273 => {
            current().robust = a[0];
            ok
        }
        274 => {
            put(a[1], current().robust)?;
            put(a[2], 24u64)?;
            ok
        }
        275 => splice(fd, a[1], a[2] as i32, a[3], a[4] as usize),
        276 | 278 => Err(EINVAL), // tee, vmsplice
        284 | 290 => {
            let fl = if nr == 290 { a[1] as u32 } else { 0 };
            let e = Arc::new(EventFd { v: Bkl::new(a[0] as u32 as u64), sem: fl & 1 != 0, q: WaitQueue::new() });
            file::install(File::new(FileKind::Event(e), 2 | fl & O_NONBLOCK), fl & O_CLOEXEC != 0, 0).map(|x| x as u64)
        }
        282 | 289 => {
            let fl = if nr == 289 { a[3] as u32 } else { 0 };
            let m: u64 = get(a[1])?;
            if fd >= 0 {
                let f = file::get(fd)?;
                let FileKind::Signal(s) = &f.kind else { return Err(EINVAL) };
                *s.g() = m;
                return Ok(a[0]);
            }
            file::install(File::new(FileKind::Signal(Bkl::new(m)), fl & O_NONBLOCK), fl & O_CLOEXEC != 0, 0).map(|x| x as u64)
        }
        283 => {
            let fl = a[1] as u32;
            clock(a[0] as i32)?;
            file::install(File::new(FileKind::Timer(TimerFd::new(a[0] == 0)), 2 | fl & O_NONBLOCK), fl & O_CLOEXEC != 0, 0).map(|x| x as u64)
        }
        286 => {
            let f = file::get(fd)?;
            let FileKind::Timer(t) = &f.kind else { return Err(EINVAL) };
            let v = get(a[2])?;
            if a[3] != 0 {
                put(a[3], t.get())?;
            }
            t.set(a[1] & 1 != 0, v);
            ok
        }
        287 => {
            let f = file::get(fd)?;
            let FileKind::Timer(t) = &f.kind else { return Err(EINVAL) };
            put(a[1], t.get())?;
            ok
        }
        309 => {
            if a[0] != 0 {
                put(a[0], gdt::this().id as u32)?;
            }
            if a[1] != 0 {
                put(a[1], 0u32)?;
            }
            ok
        }
        310 | 311 => vm_rw(a[0] as u32, a[1], a[2] as usize, a[3], a[4] as usize, nr == 311),
        318 => {
            let mut b = [0u8; 256];
            let mut n = 0;
            while n < a[1] {
                let k = (a[1] - n).min(256) as usize;
                crate::random::fill(&mut b[..k]);
                mm::copy_out(a[0] + n, &b[..k])?;
                n += k as u64;
            }
            Ok(n)
        }
        319 => {
            // I programmi provano opzioni inesistenti per riconoscere il nucleo: vanno rifiutate.
            let known = if a[1] & 4 != 0 { 0x1F | 0x3F << 26 } else { 0x1F };
            if a[1] as u32 & !known != 0 {
                return Err(EINVAL);
            }
            let name = path(a[0])?;
            let n = Node::anon(&format!("/memfd:{name}"));
            n.i.g().mode = S_IFREG | 0o777;
            n.i.g().uid = proc().uid;
            n.i.g().gid = proc().gid;
            n.i.g().nlink = 0;
            if a[1] & 2 == 0 {
                n.i.g().seals = 1;
            }
            file::install(File::named(FileKind::Node(n), 2, format!("/memfd:{name} (deleted)")), a[1] & 1 != 0, 0).map(|x| x as u64)
        }
        324 => if a[0] == 0 { ok } else { Err(EINVAL) },
        424 => {
            let f = file::get(fd)?;
            let FileKind::PidFd(p) = &f.kind else { return Err(EBADF) };
            if p.p.g().zombie {
                return Err(ESRCH);
            }
            if a[1] != 0 {
                signal::send_process(p, SigInfo::from_user(a[1] as i32));
            }
            ok
        }
        434 => {
            let p = process::by_pid(a[0] as u32).ok_or(ESRCH)?;
            file::install(File::new(FileKind::PidFd(p), a[1] as u32 & O_NONBLOCK), true, 0).map(|x| x as u64)
        }
        436 => {
            let fds = &mut proc().files.g().fds;
            let mut dead = Vec::new();
            for i in a[0] as usize..=(a[1] as usize).min(fds.len().wrapping_sub(1)) {
                if fds.is_empty() {
                    break;
                }
                if a[2] & 4 != 0 {
                    if let Some(x) = fds.get_mut(i).and_then(|x| x.as_mut()) {
                        x.1 = true;
                    }
                } else if let Some(x) = fds.get_mut(i) {
                    dead.push(x.take());
                }
            }
            drop(dead);
            ok
        }
        165 | 166 if android_root() => {
            let s = |x: u64| if x == 0 { String::new() } else { path(x).map(|s| s.into()).unwrap_or_default() };
            let (from, to): (String, String) = if nr == 165 { (s(a[0]), s(a[1])) } else { (s(a[0]), String::new()) };
            if crate::android::TRACE {
                crate::serial_log(format_args!("[mount] {nr} '{from}' '{to}' {:#x}", a[3]));
            }
            // Solo il montaggio vero: vold smonta /mnt/pass_through anche subito dopo aver aperto /dev/fuse.
            if nr == 166 && from.starts_with("/mnt/user/") && from.ends_with("/emulated") {
                crate::android::Fuse::end();
            }
            ok
        }
        321 if proc().droid => crate::bpf::call(a[0] as u32, a[1], a[2] as usize),
        272 | 308 if android_root() => ok,
        272 => unshare(a[0]),
        // Montaggi dentro uno spazio isolato (vedi monta.rs).
        165 if proc().sp.monta != 0 => {
            let s = |x: u64| if x == 0 { Ok(String::new()) } else { path(x).map(String::from) };
            let (da, tipo, dati) = (s(a[0])?, s(a[2])?, s(a[4]).unwrap_or_default());
            let su = punto(&path(a[1])?, true)?;
            let da = if a[3] & 0x1000 != 0 && a[3] & 0x20 == 0 { Some(find(AT_FDCWD, &da, true)?) } else { None };
            crate::monta::monta(da, su, &tipo, a[3], &dati).map(|_| 0)
        }
        166 if proc().sp.monta != 0 => crate::monta::smonta(punto(&path(a[0])?, a[1] & 8 == 0)?).map(|_| 0),
        155 if proc().sp.monta != 0 => crate::monta::scambia(punto(&path(a[0])?, true)?, punto(&path(a[1])?, true)?).map(|_| 0),
        101 | 155 | 165 | 166 | 167 | 168 | 169 | 170 | 171 | 308 | 298 | 103 | 175 | 176 | 321 => Err(EPERM),
        _ => {
            // Ogni numero sconosciuto viene segnalato una volta sola.
            let w = &mut UNKNOWN.g()[(nr as usize / 64) & 7];
            if *w >> (nr & 63) & 1 == 0 {
                *w |= 1 << (nr & 63);
                if !matches!(nr, 334 | 435 | 425 | 444 | 449 | 64..=66 | 219) {
                    crate::serial_log(format_args!("[linux] chiamata {nr} non prevista ({})", proc().name));
                }
            }
            Err(ENOSYS)
        }
    }
}

fn temp_mask(m: u64) {
    let t = current();
    t.saved_mask = Some(t.sigmask);
    t.sigmask = m & !(1 << 8 | 1 << 18);
}

pub fn clock(id: i32) -> Result<u64, i32> {
    Ok(match id {
        0 | 5 | 8 | 11 => real_ns(),
        1 | 4 | 6 | 7 | 9 => mono_ns(),
        2 => proc().threads.iter().filter_map(|&s| process::thread(s)).map(|t| t.running_ns()).sum(),
        3 => current().running_ns(),
        x if x < 0 => {
            // Orologio di un altro thread o processo.
            let pid = !(x >> 3) as u32;
            if x & 4 != 0 {
                process::by_tid(pid).ok_or(EINVAL)?.running_ns()
            } else {
                let p = if pid == 0 { cur_proc().clone() } else { process::by_pid(pid).ok_or(EINVAL)? };
                p.p.g().threads.iter().filter_map(|&s| process::thread(s)).map(|t| t.running_ns()).sum()
            }
        }
        _ => return Err(EINVAL),
    })
}

fn sleep(ns: u64, rem: u64) -> R {
    if ns == 0 {
        process::yield_now();
        return Ok(0);
    }
    let end = mono_ns().saturating_add(ns);
    loop {
        begin_wait();
        match block(end) {
            Wake::Timeout => return Ok(0),
            Wake::Signal => {
                if rem != 0 {
                    put(rem, ts(end.saturating_sub(mono_ns())))?;
                }
                return Err(EINTR);
            }
            Wake::Event => {}
        }
    }
}

// ---------------- file ----------------

fn rw(fd: i32, a: u64, n: usize, at: Option<u64>, w: bool) -> R {
    let f = file::get(fd)?;
    let n = n.min(0x7FFF_F000);
    if at.map(|x| x >> 63 != 0).unwrap_or(false) {
        return Err(EINVAL);
    }
    let r = if w { f.write(a, n, at) } else { f.read(a, n, at) };
    match r {
        Ok(k) => {
            let io = &mut proc().io;
            if w { io.1 += k as u64 } else { io.0 += k as u64 }
            Ok(k as u64)
        }
        Err(EPIPE) => {
            signal::send_thread(current(), SigInfo::from_user(13));
            Err(EPIPE)
        }
        Err(e) => Err(e),
    }
}

fn vec(fd: i32, iov: u64, n: usize, at: Option<u64>, w: bool) -> R {
    let v = socket::iovec(iov, n)?;
    let mut done = 0u64;
    // Un datagramma o un messaggio va scritto intero.
    if w && v.len() > 1 && match &file::get(fd)?.kind {
        FileKind::Unix(_) | FileKind::Netlink(_) => true,
        FileKind::Inet(i) => !i.stream,
        _ => false,
    } {
        let m = [0u64, 0, iov, n as u64, 0, 0, 0];
        let s = scratch(56)?;
        put(s, m)?;
        return socket::sendmsg(fd, s, 0);
    }
    for (a, l) in v {
        if l == 0 {
            continue;
        }
        match rw(fd, a, l, at.map(|x| x + done), w) {
            Ok(k) => {
                done += k;
                if (k as usize) < l {
                    break;
                }
                if !w && !matches!(file::get(fd)?.kind, FileKind::Node(_)) && file::get(fd)?.poll(None) & IN == 0 {
                    break;
                }
            }
            Err(_) if done > 0 => break,
            Err(e) => return Err(e),
        }
    }
    Ok(done)
}

fn writable(n: &Arc<Node>) -> Result<(), i32> {
    if fs::may(n, proc().uid, 2) { guardia::access(n, true) } else { Err(EACCES) }
}

/// Percorsi come /dev/stdin o /proc/self/fd/3: riaprono un descrittore esistente.
fn fd_alias(p: &str) -> Option<i32> {
    match p {
        "/dev/stdin" => return Some(0),
        "/dev/stdout" => return Some(1),
        "/dev/stderr" => return Some(2),
        _ => {}
    }
    let me = format!("/proc/{}/fd/", cur_proc().pid);
    p.strip_prefix("/proc/self/fd/").or_else(|| p.strip_prefix("/dev/fd/")).or_else(|| p.strip_prefix(me.as_str()))?.parse().ok()
}

fn open(dir: i32, pa: u64, flags: u32, mode: u32) -> R {
    let p = path(pa)?;
    if TRACE.load(Ordering::Relaxed) {
        crate::serial_log(format_args!("    apre '{p}'"));
    }
    let cloexec = flags & O_CLOEXEC != 0;
    if let Some(n) = fd_alias(&p) {
        let f = file::get(n)?;
        if f.node().is_none() {
            return file::install(f, cloexec, 0).map(|x| x as u64);
        }
    }
    if flags & O_TMPFILE == O_TMPFILE {
        return Err(EOPNOTSUPP);
    }
    let w = fs::walk(&base(dir, &p)?, &p, flags & O_NOFOLLOW == 0 && flags & (O_CREAT | O_EXCL) != O_CREAT | O_EXCL)?;
    // Un montaggio di sola lettura non lascia scrivere ne' creare file (i dispositivi restano scrivibili).
    if w.m != 0 && crate::monta::sola_lettura(w.m) {
        let scrive = match &w.node {
            Some(n) => flags & 3 != 0 && flags & O_PATH == 0 && matches!(n.i.g().kind, Kind::File | Kind::Dir(_)),
            None => flags & O_CREAT != 0,
        };
        if scrive {
            return Err(EROFS);
        }
    }
    let uid = proc().uid;
    let n = match w.node {
        Some(n) => {
            if flags & O_CREAT != 0 && flags & O_EXCL != 0 {
                return Err(EEXIST);
            }
            n
        }
        None => {
            if flags & O_CREAT == 0 {
                return Err(ENOENT);
            }
            if w.slash {
                return Err(EISDIR);
            }
            if !fs::may(&w.parent, uid, 3) {
                return Err(EACCES);
            }
            let n = Node::file(mode & 0o7777 & !proc().umask);
            guardia::access(&w.parent, true)?;
            w.parent.create(&w.name, n.clone(), uid, proc().gid)?;
            return finish_open(n, flags & !O_TRUNC, p, cloexec);
        }
    };
    if w.slash && !n.is_dir() {
        return Err(ENOTDIR);
    }
    if flags & O_PATH == 0 {
        if matches!(n.i.g().kind, Kind::Link(_)) {
            return Err(ELOOP);
        }
        let want = match flags & 3 {
            0 => 4,
            1 => 2,
            _ => 6,
        };
        if !fs::may(&n, uid, want) {
            return Err(EACCES);
        }
        if n.is_dir() && (flags & 3 != 0 || flags & O_CREAT != 0) {
            return Err(EISDIR);
        }
        guardia::access(&n, flags & 3 != 0)?;
    }
    if flags & O_DIRECTORY != 0 && !n.is_dir() {
        return Err(ENOTDIR);
    }
    finish_open(n, flags, p, cloexec)
}

fn finish_open(n: Arc<Node>, flags: u32, p: String, cloexec: bool) -> R {
    let mut n = n;
    if flags & O_PATH == 0 {
        let kind = match &n.i.g().kind {
            Kind::Dev(Dev::Ptmx) => Some(FileKind::PtyM(crate::tty::new())),
            Kind::Dev(Dev::Pts(k)) => {
                let t = crate::tty::find(*k).ok_or(EIO)?;
                Some(slave(t, flags))
            }
            Kind::Dev(Dev::Tty) => Some(slave(proc().tty.clone().ok_or(ENXIO)?, flags)),
            Kind::Dev(Dev::Ponte) => Some(FileKind::Ponte),
            Kind::Dev(Dev::Finestra) => Some(FileKind::Finestra(crate::finestre::open()?)),
            Kind::Dev(Dev::Audio) => Some(FileKind::Audio),
            Kind::Dev(Dev::Fb | Dev::Fuse | Dev::Input(_)) if !crate::android::allowed() => return Err(EACCES),
            Kind::Dev(Dev::Fuse) => Some(FileKind::Fuse(Arc::new(crate::android::Fuse::new()))),
            Kind::Dev(Dev::Input(k)) => Some(FileKind::Input(crate::android::open(*k))),
            Kind::Dev(Dev::Scheda) => crate::schede::open().map(|_| Some(FileKind::Scheda))?,
            Kind::Dev(Dev::Rete) => crate::schede::open().map(|_| Some(FileKind::Rete))?,
            Kind::Dev(Dev::Radio) => crate::schede::open().map(|_| Some(FileKind::Radio))?,
            Kind::Dev(Dev::Energia) => crate::energia::open().map(|_| Some(FileKind::Energia))?,
            Kind::Dev(Dev::Binder(c)) => Some(FileKind::Binder(crate::binder::open(*c))),
            // Un programma qualsiasi non deve poter imitare le domande del sistema.
            Kind::Dev(Dev::Domanda) if guardia::stranger() => return Err(EACCES),
            // Le app passano dal servizio di Android, che controlla chi puo' leggere.
            Kind::Dev(Dev::Appunti) if !crate::android::allowed() || proc().uid >= 10000 => return Err(EACCES),
            Kind::Dev(Dev::Appunti) => Some(FileKind::Node(crate::ospite::clip_file(flags & 3 != 0)?)),
            Kind::Dev(Dev::Domanda) => Some(FileKind::Domanda(Bkl::new(None))),
            Kind::Fifo(q) => Some(if flags & 3 == 0 { FileKind::PipeR(q.clone()) } else { FileKind::PipeW(q.clone()) }),
            Kind::Sock(_) => return Err(ENXIO),
            Kind::ProcFile(c) if flags & 3 != 0 && crate::proc::is_map(c) => Some(FileKind::Mappa(c.clone())),
            Kind::ProcFile(c) => {
                let t = crate::proc::content(c);
                let name = n.i.g().name.clone();
                let m = Node::from_bytes(&name, &t);
                m.i.g().parent = n.i.g().parent.clone();
                n = m;
                None
            }
            _ => None,
        };
        if let Some(k) = kind {
            return file::install(File::named(k, flags, p), cloexec, 0).map(|x| x as u64);
        }
        n.prepare()?;
        if flags & O_TRUNC != 0 && flags & 3 != 0 && matches!(n.i.g().kind, Kind::File) {
            n.truncate(0);
        }
    }
    // In uno spazio dei montaggi il nome e' quello per cui si e' passati, non quello della cartella collegata.
    let full = if process::mount_ns() != 0 && p.starts_with('/') {
        let mut v: Vec<&str> = Vec::new();
        for x in p.split('/') {
            match x {
                "" | "." => {}
                ".." => drop(v.pop()),
                x => v.push(x),
            }
        }
        format!("/{}", v.join("/"))
    } else if process::mount_ns() != 0 {
        crate::monta::nome_di(&n).unwrap_or_else(|| n.path())
    } else {
        n.path()
    };
    file::install(File::named(FileKind::Node(n), flags, full), cloexec, 0).map(|x| x as u64)
}

fn slave(t: Arc<crate::tty::Pty>, flags: u32) -> FileKind {
    t.open_slave();
    let p = proc();
    if flags & 0o400 == 0 && p.tty.is_none() && p.sid == cur_proc().pid && t.i.g().sid == 0 {
        t.i.g().sid = p.sid;
        t.i.g().pgrp = p.pgid;
        p.tty = Some(t.clone());
    }
    FileKind::PtyS(t)
}

fn lseek(fd: i32, o: i64, wh: u32) -> R {
    let f = file::get(fd)?;
    let Some(n) = f.node() else { return Err(ESPIPE) };
    let size = n.size() as i64;
    let v = match wh {
        0 => o,
        1 => *f.pos.g() as i64 + o,
        2 => size + o,
        3 => if o >= size { return Err(ENXIO) } else { o },
        4 => if o >= size { return Err(ENXIO) } else { size },
        _ => return Err(EINVAL),
    };
    if v < 0 {
        return Err(EINVAL);
    }
    *f.pos.g() = v as u64;
    Ok(v as u64)
}

fn dev_of(n: &Node) -> u64 {
    let i = n.i.g();
    match i.kind {
        Kind::ProcDir(_) | Kind::ProcFile(_) | Kind::Magic(..) => 0x15,
        _ if i.host => 0x802,
        _ if i.volatile => 0x16,
        _ => 0x801,
    }
}
/// L'amministratore dentro una radice propria: e' il caso di Android completo.
fn android_root() -> bool {
    (proc().uid == 0 || proc().droid) && proc().root.is_some()
}

/// Attributi dei file per Android: restano finche' il sistema e' acceso, chi li usa li rimette.
fn xattr(nr: u64, a: [u64; 6]) -> R {
    static ATTRS: Bkl<BTreeMap<(u64, String), Vec<u8>>> = Bkl::new(BTreeMap::new());
    let (op, how) = ((nr - 188) / 3, (nr - 188) % 3);
    let n = if how == 2 { file::get(a[0] as i32)?.node().cloned().ok_or(EOPNOTSUPP)? } else { find(AT_FDCWD, &path(a[0])?, how == 0)? };
    let fill = |v: &[u8], at: u64, cap: u64| -> R {
        if cap != 0 {
            if v.len() as u64 > cap {
                return Err(ERANGE);
            }
            mm::copy_out(at, v)?;
        }
        Ok(v.len() as u64)
    };
    if op == 2 {
        let v: Vec<u8> = ATTRS.g().range((n.ino, String::new())..(n.ino + 1, String::new())).flat_map(|((_, k), _)| k.bytes().chain([0])).collect();
        return fill(&v, a[1], a[2]);
    }
    let k = (n.ino, path(a[1])?);
    match op {
        0 if !fs::may(&n, proc().uid, 2) => Err(EACCES),
        0 => {
            if a[3] > 4096 || ATTRS.g().len() > 100_000 {
                return Err(ENOSPC);
            }
            ATTRS.g().insert(k, read_vec(a[2], a[3] as usize)?);
            Ok(0)
        }
        1 => {
            let v = ATTRS.g().get(&k).cloned().ok_or(ENODATA)?;
            fill(&v, a[2], a[3])
        }
        _ => ATTRS.g().remove(&k).map(|_| 0).ok_or(ENODATA),
    }
}

/// Utenti e gruppi dei processi di Android: qui contano davvero, perche' ogni app ha il suo.
/// Utenti e gruppi dentro uno spazio degli utenti: cambiano solo quello che il processo vede di se',
/// sui file continua a valere l'utente vero.
fn spazi_ids(nr: u64, a: [u64; 6]) -> R {
    let sp = &mut proc().sp;
    let keep = u32::MAX;
    match nr {
        102 | 107 | 122 => Ok(sp.uid as u64),
        104 | 108 | 123 => Ok(sp.gid as u64),
        105 | 106 | 113 | 114 | 117 | 119 | 116 => {
            let user = matches!(nr, 105 | 113 | 117);
            if sp.caps.eff >> (if user { 7 } else { 6 }) & 1 == 0 {
                let cur = if user { sp.uid } else { sp.gid };
                let n = if matches!(nr, 105 | 106) { 1 } else if matches!(nr, 113 | 114) { 2 } else { 3 };
                if nr == 116 || a[..n].iter().any(|x| *x as u32 != keep && *x as u32 != cur) {
                    return Err(EPERM);
                }
                return Ok(0);
            }
            let e = if matches!(nr, 105 | 106) { a[0] as u32 } else { a[1] as u32 };
            if nr != 116 && e != keep {
                if user {
                    // Chi lascia l'utente 0 perde le capacita', come fuori.
                    if sp.uid == 0 && e != 0 && !sp.caps.keep {
                        sp.caps = process::Caps { eff: 0, perm: 0, amb: 0, ..sp.caps };
                    }
                    sp.uid = e;
                } else {
                    sp.gid = e;
                }
            }
            Ok(0)
        }
        118 | 120 => {
            let v = if nr == 118 { sp.uid } else { sp.gid };
            for p in &a[..3] {
                put(*p, v)?;
            }
            Ok(0)
        }
        _ => {
            if a[0] > 0 {
                put(a[1], sp.gid)?;
            }
            Ok(1)
        }
    }
}

/// Le capacita' che contano per chi chiama: in uno spazio degli utenti sono quelle dello spazio.
fn caps_of(p: &mut process::Proc) -> &mut process::Caps {
    if p.sp.utente { &mut p.sp.caps } else { &mut p.caps }
}

/// Cartella corrente, radice e maschera passano ai processi che le condividono (CLONE_FS).
fn fs_shared() {
    let p = proc();
    if p.sp.fs == 0 {
        return;
    }
    let (g, cwd, root, umask, me, stretta, m) = (p.sp.fs, p.cwd.clone(), p.root.clone(), p.umask, cur_proc().pid, p.sp.stretta, (p.sp.radice_m, p.sp.cwd_m));
    let l: Vec<Arc<process::Process>> = process::PROCS.g().values().filter(|x| x.pid != me && x.p.g().sp.fs == g).cloned().collect();
    for x in l {
        let x = x.p.g();
        (x.cwd, x.root, x.umask) = (cwd.clone(), root.clone(), umask);
        (x.sp.radice_m, x.sp.cwd_m) = m;
        if stretta {
            (x.sp.stretta, x.no_new_privs) = (true, true);
        }
    }
}

/// Una cartella e il montaggio in cui la si e' trovata.
fn punto(p: &str, follow: bool) -> Result<(Arc<Node>, u32), i32> {
    let w = fs::walk(&base(AT_FDCWD, p)?, p, follow)?;
    Ok((w.node.ok_or(ENOENT)?, w.m))
}

fn unshare(flags: u64) -> R {
    let p = proc();
    let nuovi = flags & 0x7E02_0000;
    if flags & !(0x7E02_0000 | 0x200 | 0x400 | 0x4_0000 | 0x800 | 0x100 | 0x10000) != 0 {
        return Err(EINVAL);
    }
    if nuovi != 0 && (p.droid || nuovi & 0x1000_0000 == 0 && !p.sp.utente) {
        return Err(EPERM);
    }
    if flags & (0x1000_0000 | 0x800 | 0x100 | 0x10000) != 0 && p.threads.len() > 1 {
        return Err(EINVAL);
    }
    if flags & 0x1000_0000 != 0 {
        p.new_user_space();
    }
    p.sp.prossimo |= nuovi & 0x2000_0000 != 0;
    p.sp.rete |= nuovi & 0x4000_0000 != 0;
    if nuovi & 0x2_0000 != 0 {
        (p.sp.monta, p.sp.fs) = (crate::monta::nuovo(p.sp.monta), 0);
    }
    if flags & (0x200 | 0x1000_0000) != 0 {
        p.sp.fs = 0;
    }
    if flags & 0x400 != 0 && Arc::strong_count(&p.files) > 1 {
        let f = Arc::new(Bkl::new(process::Files { fds: p.files.g().fds.clone() }));
        p.files = f;
    }
    Ok(0)
}

fn droid_ids(nr: u64, a: [u64; 6]) -> R {
    let p = proc();
    // CAP_SETUID per gli utenti, CAP_SETGID per i gruppi: li usa anche chi prepara i processi isolati del web.
    let cap = if matches!(nr, 105 | 113 | 117) { 7 } else { 6 };
    let root = p.uid == 0 || p.ruid == 0 || p.caps.eff >> cap & 1 != 0;
    let keep = u32::MAX;
    let v = [a[0] as u32, a[1] as u32, a[2] as u32];
    match nr {
        // setuid, setreuid, setresuid
        105 | 113 | 117 => {
            let (r, e) = if nr == 105 { (if p.uid == 0 { v[0] } else { keep }, v[0]) } else { (v[0], v[1]) };
            if !root && [r, e].iter().any(|x| ![keep, p.uid, p.ruid].contains(x)) {
                return Err(EPERM);
            }
            if r != keep {
                p.ruid = r;
            }
            if e != keep {
                // Un cambio momentaneo dell'utente effettivo spegne le capacita' senza perderle.
                if p.uid == 0 && e != 0 && !p.caps.keep {
                    p.caps = process::Caps { eff: 0, amb: 0, perm: if p.ruid == 0 { p.caps.perm } else { 0 }, ..p.caps };
                } else if p.uid != 0 && e == 0 {
                    p.caps.eff = p.caps.perm;
                }
                p.uid = e;
            }
            Ok(0)
        }
        106 | 114 | 119 => {
            let g = if nr == 106 { v[0] } else if v[1] != keep { v[1] } else { v[0] };
            if g != keep {
                if !root && g != p.gid && !p.groups.contains(&g) {
                    return Err(EPERM);
                }
                p.gid = g;
            }
            Ok(0)
        }
        116 => {
            if !root {
                return Err(EPERM);
            }
            let n = (a[0] as usize).min(1024);
            let raw = read_vec(a[1], if n == 0 { 0 } else { n * 4 })?;
            p.groups = raw.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            Ok(0)
        }
        118 => {
            for (d, x) in a[..3].iter().zip([p.ruid, p.uid, p.ruid]) {
                put(*d, x)?;
            }
            Ok(0)
        }
        _ => {
            if a[0] > 0 {
                if (a[0] as usize) < p.groups.len() {
                    return Err(EINVAL);
                }
                for (i, g) in p.groups.iter().enumerate() {
                    put(a[1] + i as u64 * 4, *g)?;
                }
            }
            Ok(p.groups.len() as u64)
        }
    }
}
fn rdev(k: &Kind) -> u64 {
    let (a, b) = match k {
        Kind::Dev(Dev::Null) => (1, 3),
        Kind::Dev(Dev::Zero) => (1, 5),
        Kind::Dev(Dev::Fb) => (29, 0),
        Kind::Dev(Dev::Input(k)) => (13, 64 + *k as u64),
        Kind::Dev(Dev::Fuse) => (10, 229),
        Kind::Dev(Dev::Full) => (1, 7),
        Kind::Dev(Dev::Random) => (1, 9),
        Kind::Dev(Dev::Tty) => (5, 0),
        Kind::Dev(Dev::Ptmx) => (5, 2),
        Kind::Dev(Dev::Pts(n)) => (136, *n as u64),
        Kind::Dev(_) => (10, 200),
        _ => return 0,
    };
    a << 8 | b
}
fn node_size(n: &Node) -> u64 {
    match &n.i.g().kind {
        Kind::Link(t) => t.len() as u64,
        Kind::Magic(..) => 64,
        Kind::Dir(_) | Kind::ProcDir(_) => 4096,
        _ => n.size(),
    }
}

#[cfg(target_arch = "x86_64")]
const MACCHINA: &str = "x86_64";
#[cfg(target_arch = "aarch64")]
const MACCHINA: &str = "aarch64";

type StatBuf = [u64; 18];

/// Scrive `struct stat` nella memoria del programma: su ARM64 e' piu' corta e in un altro ordine.
#[cfg(target_arch = "x86_64")]
fn put_stat(a: u64, s: StatBuf) -> Result<(), i32> {
    put(a, s)
}
#[cfg(target_arch = "aarch64")]
fn put_stat(a: u64, s: StatBuf) -> Result<(), i32> {
    let mut g = [0u64; 16];
    g[0] = s[0];
    g[1] = s[1];
    g[2] = s[3] & 0xFFFF_FFFF | s[2].min(u32::MAX as u64) << 32;
    g[3] = s[3] >> 32 | (s[4] & 0xFFFF_FFFF) << 32;
    g[4] = s[5];
    g[6] = s[6];
    g[7] = s[7] & 0xFFFF_FFFF;
    g[8] = s[8];
    g[9..15].copy_from_slice(&s[9..15]);
    put(a, g)
}

fn stat_buf(dev: u64, ino: u64, nlink: u64, mode: u32, uid: u32, gid: u32, rd: u64, size: u64, t: [u64; 3]) -> StatBuf {
    let mut s = [0u64; 18];
    s[0] = dev;
    s[1] = ino;
    s[2] = nlink;
    s[3] = mode as u64 | (uid as u64) << 32;
    s[4] = gid as u64;
    s[5] = rd;
    s[6] = size;
    s[7] = 4096;
    s[8] = size.div_ceil(512);
    for i in 0..3 {
        s[9 + i * 2] = t[i] / NS;
        s[10 + i * 2] = t[i] % NS;
    }
    s
}
fn node_stat(n: &Arc<Node>) -> StatBuf {
    let i = n.i.g();
    stat_buf(dev_of(n), n.ino, i.nlink.max(if n.is_dir() { 2 } else { 0 }) as u64, i.mode, i.uid, i.gid, rdev(&i.kind), node_size(n), [i.atime, i.mtime, i.ctime])
}
fn stat_out(n: &Arc<Node>, a: u64) -> R {
    put_stat(a, node_stat(n))?;
    Ok(0)
}
fn file_stat(f: &Arc<File>) -> StatBuf {
    if let Some(n) = f.node() {
        return node_stat(n);
    }
    let (mode, rd) = match &f.kind {
        FileKind::PipeR(_) | FileKind::PipeW(_) => (S_IFIFO | 0o600, 0),
        FileKind::Audio => (S_IFIFO | 0o666, 0),
        FileKind::Unix(_) | FileKind::Inet(_) | FileKind::Netlink(_) => (S_IFSOCK | 0o777, 0),
        FileKind::PtyM(_) => (S_IFCHR | 0o666, 5 << 8 | 2),
        FileKind::PtyS(p) => (S_IFCHR | 0o620, 136 << 8 | p.n as u64),
        FileKind::Input(i) => (S_IFCHR | 0o666, 13 << 8 | 64 + i.number()),
        FileKind::Fuse(_) => (S_IFCHR | 0o666, 10 << 8 | 229),
        FileKind::Console | FileKind::Ponte | FileKind::Finestra(_) => (S_IFCHR | 0o666, 5 << 8 | 1),
        _ => (0o600, 0),
    };
    let ino = match &f.kind {
        FileKind::PipeR(p) | FileKind::PipeW(p) => Arc::as_ptr(p) as usize as u64,
        FileKind::PtyS(p) => 0x1000 + p.n as u64,
        _ => Arc::as_ptr(f) as usize as u64,
    } >> 4 & 0xFFFF_FFFF;
    stat_buf(0xD, ino, 1, mode, proc().uid, if rd >> 8 == 136 { 5 } else { proc().gid }, rd, 0, [real_ns(); 3])
}
fn fstat(fd: i32, a: u64) -> R {
    put_stat(a, file_stat(&file::get(fd)?))?;
    Ok(0)
}

fn statx(fd: i32, pa: u64, flags: u32, out: u64) -> R {
    let p = if pa == 0 { String::new() } else { path(pa)? };
    let s = if p.is_empty() {
        if flags & AT_EMPTY_PATH == 0 {
            return Err(ENOENT);
        }
        if fd == AT_FDCWD { node_stat(&proc().cwd) } else { file_stat(&file::get(fd)?) }
    } else {
        node_stat(&find(fd, &p, flags & 0x100 == 0)?)
    };
    let mut b = [0u8; 256];
    let mut w = |o: usize, v: &[u8]| b[o..o + v.len()].copy_from_slice(v);
    w(0, &0x17FFu32.to_le_bytes()); // campi validi, compreso il mount id
    w(4, &4096u32.to_le_bytes());
    w(16, &(s[2] as u32).to_le_bytes());
    w(20, &((s[3] >> 32) as u32).to_le_bytes());
    w(24, &(s[4] as u32).to_le_bytes());
    w(28, &(s[3] as u16).to_le_bytes());
    w(32, &s[1].to_le_bytes());
    w(40, &s[6].to_le_bytes());
    w(48, &s[8].to_le_bytes());
    for (o, i) in [(64, 9), (80, 13), (96, 13), (112, 11)] {
        w(o, &s[i].to_le_bytes());
        w(o + 8, &(s[i + 1] as u32).to_le_bytes());
    }
    w(128, &((s[5] >> 8) as u32).to_le_bytes());
    w(132, &((s[5] & 0xFF) as u32).to_le_bytes());
    w(136, &((s[0] >> 8) as u32).to_le_bytes());
    w(140, &((s[0] & 0xFF) as u32).to_le_bytes());
    w(144, &1u64.to_le_bytes());
    mm::copy_out(out, &b)?;
    Ok(0)
}

fn access(fd: i32, pa: u64, mode: u32, flags: u32) -> R {
    let p = path(pa)?;
    if p.is_empty() && flags & AT_EMPTY_PATH != 0 {
        return Ok(0);
    }
    let n = find(fd, &p, flags & 0x100 == 0)?;
    if fs::may(&n, proc().uid, mode & 7) { Ok(0) } else { Err(EACCES) }
}

fn pipe(out: u64, flags: u32) -> R {
    let p = Pipe::new();
    let fl = flags & O_NONBLOCK;
    let ce = flags & O_CLOEXEC != 0;
    let r = file::install(File::new(FileKind::PipeR(p.clone()), fl), ce, 0)?;
    let w = file::install(File::new(FileKind::PipeW(p), 1 | fl), ce, 0)?;
    put(out, [r, w])?;
    Ok(0)
}

fn poll_files(v: &mut [(Option<Arc<File>>, u32, u32)], dl: u64) -> R {
    let mut last = false;
    loop {
        let w = begin_wait();
        let mut n = 0;
        for (f, ev, r) in v.iter_mut() {
            *r = match f {
                Some(f) => f.poll(Some(w)) & (*ev | ERR | HUP),
                None => 0x20,
            };
            // Per i file normali e per chi usa RDNORM/WRNORM.
            if *r & IN != 0 {
                *r |= *ev & 0x40;
            }
            if *r & OUT != 0 {
                *r |= *ev & 0x100;
            }
            n += (*r != 0) as u64;
        }
        if n > 0 || last || dl == 0 {
            return Ok(n);
        }
        match block(dl) {
            Wake::Signal => return Err(EINTR),
            Wake::Timeout => last = true,
            Wake::Event => {}
        }
    }
}

fn poll(a: u64, n: usize, dl: u64) -> R {
    if n > 65536 {
        return Err(EINVAL);
    }
    let raw = read_vec(a, n * 8)?;
    let mut v = Vec::with_capacity(n);
    let mut idx = Vec::with_capacity(n);
    for (i, c) in raw.chunks_exact(8).enumerate() {
        let fd = i32::from_le_bytes(c[..4].try_into().unwrap());
        if fd < 0 {
            put(a + i as u64 * 8 + 6, 0u16)?;
            continue;
        }
        let ev = u16::from_le_bytes([c[4], c[5]]) as u32;
        // RDNORM equivale a IN, WRNORM a OUT.
        let e = ev | if ev & 0x40 != 0 { IN } else { 0 } | if ev & 0x100 != 0 { OUT } else { 0 };
        v.push((file::get(fd).ok(), e, 0));
        idx.push((i as u64, ev));
    }
    let r = poll_files(&mut v, dl)?;
    for ((i, ev), x) in idx.iter().zip(&v) {
        put(a + i * 8 + 6, (x.2 & (ev | 0x38)) as u16)?;
    }
    Ok(r)
}

fn select(n: usize, rp: u64, wp: u64, ep: u64, dl: u64) -> R {
    let n = n.min(1024);
    let words = n.div_ceil(64);
    let rd = |p: u64| -> Result<[u64; 16], i32> {
        let mut s = [0u64; 16];
        if p != 0 {
            for (i, w) in s[..words].iter_mut().enumerate() {
                *w = get(p + i as u64 * 8)?;
            }
        }
        Ok(s)
    };
    let (r, w, e) = (rd(rp)?, rd(wp)?, rd(ep)?);
    let mut v = Vec::new();
    let mut fds = Vec::new();
    for i in 0..n {
        let b = |s: &[u64; 16]| s[i / 64] >> (i % 64) & 1 != 0;
        let ev = if b(&r) { IN } else { 0 } | if b(&w) { OUT } else { 0 } | if b(&e) { 2 } else { 0 };
        if ev != 0 {
            v.push((Some(file::get(i as i32)?), ev, 0));
            fds.push(i);
        }
    }
    // HUP conta come "leggibile", ERR come entrambi; un fd chiesto solo in scrittura ignora HUP.
    poll_files(&mut v, dl)?;
    let mut out = [[0u64; 16]; 3];
    let mut c = 0;
    for (&i, (_, ev, got)) in fds.iter().zip(&v) {
        for (k, (m, hit)) in [(IN, IN | HUP | ERR), (OUT, OUT | ERR), (2, 2)].iter().enumerate() {
            if ev & m != 0 && got & hit != 0 {
                out[k][i / 64] |= 1 << (i % 64);
                c += 1;
            }
        }
    }
    for (p, s) in [rp, wp, ep].iter().zip(&out) {
        if *p != 0 {
            for (i, w) in s[..words].iter().enumerate() {
                put(p + i as u64 * 8, *w)?;
            }
        }
    }
    Ok(c)
}

fn getdents(fd: i32, a: u64, len: usize, new: bool) -> R {
    let f = file::get(fd)?;
    let n = f.node().filter(|n| n.is_dir()).ok_or(ENOTDIR)?;
    let mut i = *f.pos.g() as usize;
    let vecchio = f.elenco.g().clone().filter(|_| i > 0);
    let l = match vecchio {
        Some(l) => l,
        None => {
            let mut l: Vec<(String, u64, u32)> = alloc::vec![(".".into(), n.ino, S_IFDIR), ("..".into(), n.ino, S_IFDIR)];
            l.extend(n.names());
            if let Some(c) = crate::android::shares(n).then(crate::android::common).flatten() {
                l.push((crate::android::COMMON.into(), c.ino, S_IFDIR));
            }
            let l = Arc::new(l);
            *f.elenco.g() = Some(l.clone());
            l
        }
    };
    let mut o = 0;
    while i < l.len() {
        let (name, ino, mode) = &l[i];
        let r = (if new { 19 } else { 18 } + name.len() + 1 + if new { 0 } else { 1 } + 7) & !7;
        if o + r > len {
            if o == 0 {
                return Err(EINVAL);
            }
            break;
        }
        let mut b = alloc::vec![0u8; r];
        b[..8].copy_from_slice(&ino.to_le_bytes());
        b[8..16].copy_from_slice(&(i as u64 + 1).to_le_bytes());
        b[16..18].copy_from_slice(&(r as u16).to_le_bytes());
        let ty = (mode >> 12 & 15) as u8;
        if new {
            b[18] = ty;
            b[19..19 + name.len()].copy_from_slice(name.as_bytes());
        } else {
            b[18..18 + name.len()].copy_from_slice(name.as_bytes());
            b[r - 1] = ty;
        }
        mm::copy_out(a + o as u64, &b)?;
        o += r;
        i += 1;
    }
    *f.pos.g() = i as u64;
    Ok(o as u64)
}

fn mkdir(fd: i32, pa: u64, mode: u32) -> R {
    let p = path(pa)?;
    let w = fs::walk(&base(fd, &p)?, no_slash(&p), false)?;
    if w.node.is_some() {
        return Err(EEXIST);
    }
    if !fs::may(&w.parent, proc().uid, 3) {
        return Err(EACCES);
    }
    guardia::access(&w.parent, true)?;
    w.parent.create(&w.name, Node::dir(mode & 0o1777 & !proc().umask), proc().uid, proc().gid)?;
    Ok(0)
}

fn mknod(fd: i32, pa: u64, mode: u32) -> R {
    let p = path(pa)?;
    let w = fs::walk(&base(fd, &p)?, &p, false)?;
    if w.node.is_some() {
        return Err(EEXIST);
    }
    let perm = mode & 0o777 & !proc().umask;
    let n = match mode & S_IFMT {
        // Il "tubo" in cui PulseAudio scrive i suoni porta diritto alla scheda audio.
        S_IFIFO if w.name == "audio-osu" => Node::new(Kind::Dev(Dev::Audio), S_IFIFO | perm),
        S_IFIFO => Node::new(Kind::Fifo(Pipe::new()), S_IFIFO | perm),
        0 | S_IFREG => Node::file(perm),
        _ => return Err(EPERM),
    };
    if !fs::may(&w.parent, proc().uid, 3) {
        return Err(EACCES);
    }
    guardia::access(&w.parent, true)?;
    w.parent.create(&w.name, n, proc().uid, proc().gid)?;
    Ok(0)
}

fn unlink(fd: i32, pa: u64, dir: bool) -> R {
    let p = path(pa)?;
    let w = fs::walk(&base(fd, &p)?, no_slash(&p), false)?;
    let n = w.node.ok_or(ENOENT)?;
    if !fs::may(&w.parent, proc().uid, 3) || w.parent.i.g().mode & 0o1000 != 0 && proc().uid != 0 && n.i.g().uid != proc().uid {
        return Err(EACCES);
    }
    guardia::access(&n, true)?;
    drop(n);
    w.parent.remove(&w.name, dir)?;
    Ok(0)
}

fn rename(f1: i32, p1: u64, f2: i32, p2: u64, flags: u32) -> R {
    let (a, b) = (path(p1)?, path(p2)?);
    let x = fs::walk(&base(f1, &a)?, a.trim_end_matches('/'), false)?;
    let y = fs::walk(&base(f2, &b)?, b.trim_end_matches('/'), false)?;
    let n = x.node.as_ref().ok_or(ENOENT)?;
    if !fs::may(&x.parent, proc().uid, 3) || !fs::may(&y.parent, proc().uid, 3) {
        return Err(EACCES);
    }
    guardia::access(n, true)?;
    guardia::access(y.node.as_ref().unwrap_or(&y.parent), true)?;
    drop((x.node, y.node));
    fs::rename(&x.parent, &x.name, &y.parent, &y.name, flags)?;
    Ok(0)
}

fn link(f1: i32, p1: u64, f2: i32, p2: u64, flags: u32) -> R {
    let (a, b) = (path(p1)?, path(p2)?);
    let n = if a.is_empty() && flags & AT_EMPTY_PATH != 0 { file::get(f1)?.node().cloned().ok_or(ENOENT)? } else { find(f1, &a, flags & 0x400 != 0)? };
    let w = fs::walk(&base(f2, &b)?, &b, false)?;
    if w.node.is_some() {
        return Err(EEXIST);
    }
    if n.is_dir() || n.i.g().host || w.parent.i.g().host {
        return Err(EPERM);
    }
    if !fs::may(&w.parent, proc().uid, 3) {
        return Err(EACCES);
    }
    let (u, g) = (n.i.g().uid, n.i.g().gid);
    n.i.g().nlink += 1;
    w.parent.create(&w.name, n, u, g)?;
    Ok(0)
}

fn symlink(t: u64, fd: i32, pa: u64) -> R {
    let (t, p) = (path(t)?, path(pa)?);
    let w = fs::walk(&base(fd, &p)?, &p, false)?;
    if w.node.is_some() {
        return Err(EEXIST);
    }
    if !fs::may(&w.parent, proc().uid, 3) {
        return Err(EACCES);
    }
    w.parent.create(&w.name, Node::new(Kind::Link(t), S_IFLNK | 0o777), proc().uid, proc().gid)?;
    Ok(0)
}

fn readlink(fd: i32, pa: u64, out: u64, len: usize) -> R {
    let p = path(pa)?;
    let n = if p.is_empty() { file::get(fd)?.node().cloned().ok_or(ENOENT)? } else { find(fd, &p, false)? };
    let i = n.i.g();
    let t = match &i.kind {
        Kind::Link(t) => t.clone(),
        Kind::Magic(_, t) => fs::seen(t),
        _ => return Err(EINVAL),
    };
    let t = t.as_bytes();
    let k = t.len().min(len);
    mm::copy_out(out, &t[..k])?;
    Ok(k as u64)
}

fn chmod(n: &Arc<Node>, mode: u32) -> R {
    let i = n.i.g();
    // Nella cartella in comune con Android i file restano dell'utente di Wolmuti OS.
    if proc().droid && i.host {
        return Ok(0);
    }
    if proc().uid != 0 && i.uid != proc().uid {
        return Err(EPERM);
    }
    i.mode = i.mode & S_IFMT | mode & 0o7777;
    i.ctime = fs::now();
    if !i.host {
        n.touch();
    }
    Ok(0)
}
fn chown(n: &Arc<Node>, u: u32, g: u32) -> R {
    let i = n.i.g();
    let me = proc();
    if me.droid && i.host {
        return Ok(0);
    }
    if me.uid != 0 && (u != u32::MAX && u != i.uid || g != u32::MAX && g != i.gid && !(me.droid && me.uid == i.uid && (g == me.gid || me.groups.contains(&g)))) {
        return Err(EPERM);
    }
    if u != u32::MAX {
        i.uid = u;
    }
    if g != u32::MAX {
        i.gid = g;
    }
    Ok(0)
}

fn utimes(nr: u64, a: [u64; 6]) -> R {
    let now = real_ns();
    let (n, tp, unit) = match nr {
        132 => (find(AT_FDCWD, &path(a[0])?, true)?, a[1], 0),
        235 => (find(AT_FDCWD, &path(a[0])?, true)?, a[1], 1000),
        261 => (find(a[0] as i32, &path(a[1])?, true)?, a[2], 1000),
        _ => {
            let n = if a[1] == 0 {
                match file::get(a[0] as i32)?.node() {
                    Some(n) => n.clone(),
                    None => return Ok(0),
                }
            } else {
                find(a[0] as i32, &path(a[1])?, a[3] & 0x100 == 0)?
            };
            (n, a[2], 1)
        }
    };
    let i = n.i.g();
    let mut v = [Some(now), Some(now)];
    if tp != 0 {
        if unit == 0 {
            let t: [u64; 2] = get(tp)?;
            v = [Some(t[0] * NS), Some(t[1] * NS)];
        } else {
            let t: [u64; 4] = get(tp)?;
            for k in 0..2 {
                v[k] = match t[k * 2 + 1] {
                    0x3FFF_FFFF => Some(now),
                    0x3FFF_FFFE => None,
                    f => Some(t[k * 2].wrapping_mul(NS) + f * unit),
                };
            }
        }
    }
    if let Some(t) = v[0] {
        i.atime = t;
    }
    if let Some(t) = v[1] {
        if i.mtime != t {
            i.mtime = t;
            if !i.host {
                n.touch();
                i.mtime = t;
            }
        }
    }
    i.ctime = now;
    Ok(0)
}

fn sendfile(out: i32, inp: i32, offp: u64, n: usize) -> R {
    let f = file::get(inp)?;
    let node = f.node().ok_or(EINVAL)?.clone();
    let o = file::get(out)?;
    let mut off = if offp != 0 { get::<u64>(offp)? } else { *f.pos.g() };
    let mut done = 0;
    let mut b = alloc::vec![0u8; 65536];
    let s = scratch(65536)?;
    while done < n {
        let k = node.read_at(off, &mut b[..(n - done).min(65536)])?;
        if k == 0 {
            break;
        }
        mm::copy_out(s, &b[..k])?;
        match o.write(s, k, None) {
            Ok(w) => {
                done += w;
                off += w as u64;
                if w < k {
                    break;
                }
            }
            Err(e) => {
                if done == 0 {
                    return Err(e);
                }
                break;
            }
        }
    }
    if offp != 0 { put(offp, off)? } else { *f.pos.g() = off }
    Ok(done as u64)
}

/// Da un tubo a un altro file: passa da qui, i dati si copiano.
fn splice(inp: i32, ip: u64, out: i32, op: u64, n: usize) -> R {
    let (f, o) = (file::get(inp)?, file::get(out)?);
    let pipe = |f: &File| matches!(f.kind, FileKind::PipeR(_) | FileKind::PipeW(_));
    if matches!(f.kind, FileKind::Fuse(_)) {
        return f.read(0, 0, None).map(|n| n as u64);
    }
    // Senza attese una scrittura a meta' perderebbe quello che e' gia' stato letto.
    if !pipe(&f) && !pipe(&o) || pipe(&o) && o.nonblock() {
        return Err(EINVAL);
    }
    let s = scratch(65536)?;
    let at = |p: u64| if p != 0 { get::<u64>(p).map(Some) } else { Ok(None) };
    let (x, y) = (at(ip)?, at(op)?);
    let k = f.read(s, n.min(65536), x)?;
    let mut done = 0;
    while done < k {
        done += o.write(s + done as u64, k - done, y.map(|y| y + done as u64))?;
    }
    if let Some(x) = x {
        put(ip, x + k as u64)?;
    }
    if let Some(y) = y {
        put(op, y + k as u64)?;
    }
    Ok(k as u64)
}

fn copy_range(i: i32, ip: u64, o: i32, op: u64, n: usize) -> R {
    let (f, g) = (file::get(i)?, file::get(o)?);
    let (a, b) = (f.node().ok_or(EINVAL)?, g.node().ok_or(EINVAL)?);
    let mut x = if ip != 0 { get::<u64>(ip)? } else { *f.pos.g() };
    let mut y = if op != 0 { get::<u64>(op)? } else { *g.pos.g() };
    let mut buf = alloc::vec![0u8; 65536];
    let mut done = 0;
    while done < n.min(16 << 20) {
        let k = a.read_at(x, &mut buf[..(n - done).min(65536)])?;
        if k == 0 {
            break;
        }
        b.write_at(y, &buf[..k])?;
        x += k as u64;
        y += k as u64;
        done += k;
    }
    if ip != 0 { put(ip, x)? } else { *f.pos.g() = x }
    if op != 0 { put(op, y)? } else { *g.pos.g() = y }
    Ok(done as u64)
}

fn ioctl(fd: i32, cmd: u32, a: u64) -> R {
    let f = file::get(fd)?;
    match cmd {
        0x5421 => {
            let v: i32 = get(a)?;
            if v != 0 { *f.flags.g() |= O_NONBLOCK } else { *f.flags.g() &= !O_NONBLOCK }
            return Ok(0);
        }
        0x5450 | 0x5451 => {
            if let Some(Some(x)) = proc().files.g().fds.get_mut(fd as usize) {
                x.1 = cmd == 0x5451;
            }
            return Ok(0);
        }
        _ => {}
    }
    match &f.kind {
        FileKind::PtyM(p) => {
            if cmd == 0x5441 {
                p.open_slave();
                return file::install(File::new(FileKind::PtyS(p.clone()), a as u32), a as u32 & O_CLOEXEC != 0, 0).map(|x| x as u64);
            }
            p.ioctl(cmd, a, true)
        }
        FileKind::PtyS(p) => p.ioctl(cmd, a, false),
        FileKind::Binder(p) => p.ioctl(cmd, a, f.nonblock()),
        FileKind::Input(i) => i.ioctl(cmd, a),
        FileKind::Scheda => crate::schede::card_ioctl(cmd, a),
        FileKind::Energia => crate::energia::ioctl(cmd, a),
        // DMA_HEAP_IOCTL_ALLOC: un file anonimo della misura chiesta; DMA_BUF_IOCTL_SYNC non serve.
        FileKind::Node(n) if cmd == 0xC018_4800 && matches!(n.i.g().kind, Kind::Dev(Dev::Memoria)) => {
            let len: u64 = get(a)?;
            if len == 0 || len > 1 << 30 {
                return Err(EINVAL);
            }
            let b = Node::anon("/dmabuf:");
            b.i.g().nlink = 0;
            b.truncate(len.next_multiple_of(4096));
            let fd = file::install(File::named(FileKind::Node(b), 2, String::from("/dmabuf:")), true, 0)?;
            put(a + 8, fd as u32)?;
            Ok(0)
        }
        FileKind::Node(n) if cmd == 0x4008_6200 && matches!(n.i.g().kind, Kind::File) => Ok(0),
        FileKind::Node(n) if matches!(n.i.g().kind, Kind::Dev(Dev::Fb)) => crate::android::fb_ioctl(cmd, a),
        _ if cmd == 0x541B => {
            let n = match &f.kind {
                FileKind::PipeR(p) => p.buf.g().len(),
                FileKind::Unix(u) => u.i.g().rx_bytes,
                FileKind::Inet(i) => i.available(),
                FileKind::Node(n) => n.size().saturating_sub(*f.pos.g()) as usize,
                FileKind::Inotify => 0,
                _ => return Err(ENOTTY),
            };
            put(a, n as u32)?;
            Ok(0)
        }
        FileKind::Inet(_) | FileKind::Unix(_) | FileKind::Netlink(_) => ifconf(cmd, a),
        _ => Err(ENOTTY),
    }
}

/// SIOCGIFCONF e simili: due interfacce, lo ed eth0.
fn ifconf(cmd: u32, a: u64) -> R {
    let ip = crate::inet::my_ip().map(|i| i.octets()).unwrap_or([0; 4]);
    let sa = |ip: [u8; 4]| {
        let mut s = [0u8; 24];
        s[0] = 2;
        s[4..8].copy_from_slice(&ip);
        s
    };
    if cmd == 0x8912 {
        let l: i32 = get(a)?;
        let p: u64 = get(a + 8)?;
        let mut o = 0;
        for (n, i) in [("lo", [127, 0, 0, 1]), ("eth0", ip)] {
            if i == [0; 4] {
                continue;
            }
            if p != 0 && o + 40 <= l {
                let mut b = [0u8; 40];
                b[..n.len()].copy_from_slice(n.as_bytes());
                b[16..].copy_from_slice(&sa(i));
                mm::copy_out(p + o as u64, &b)?;
            }
            o += 40;
        }
        put(a, o)?;
        return Ok(0);
    }
    let nb: [u8; 16] = get(a)?;
    let n = nb.iter().position(|&c| c == 0).unwrap_or(16);
    let lo = match &nb[..n] {
        b"lo" => true,
        b"eth0" => false,
        _ if cmd == 0x8910 => {
            let i: i32 = get(a + 16)?;
            let n = match i { 1 => *b"lo\0\0\0", 2 => *b"eth0\0", _ => return Err(ENODEV) };
            put(a, n)?;
            return Ok(0);
        }
        _ => return Err(if matches!(cmd, 0x8910..=0x8970) { ENODEV } else { ENOTTY }),
    };
    match cmd {
        0x8913 => put(a + 16, if lo { 0x49u16 } else { crate::android::link_flags() as u16 })?,
        0x8915 | 0x8917 => put(a + 16, sa(if lo { [127, 0, 0, 1] } else { ip }))?,
        0x8919 => put(a + 16, sa(if lo { [127, 255, 255, 255] } else { [ip[0], ip[1], ip[2], 255] }))?,
        0x891B => put(a + 16, sa(if lo { [255, 0, 0, 0] } else { [255, 255, 255, 0] }))?,
        0x891D => put(a + 16, 0i32)?,
        0x8921 => put(a + 16, if lo { 65536i32 } else { 1500 })?,
        0x8927 => {
            let mut b = [0u8; 24];
            b[0] = if lo { 4 } else { 1 };
            b[1] = 3;
            if !lo {
                b[2..8].copy_from_slice(&crate::net::mac());
            }
            mm::copy_out(a + 16, &b[..16])?
        }
        0x8933 => put(a + 16, if lo { 1i32 } else { 2 })?,
        // Android configura le sue interfacce: quella vera la gestisce il nucleo.
        0x8914 | 0x8916 | 0x891A | 0x891C | 0x8922 | 0x8943 if proc().droid => {}
        _ => return Err(ENOTTY),
    }
    Ok(0)
}

// ---------------- blocchi sui file ----------------

struct Lock {
    pid: u32,
    file: Weak<File>, // per i blocchi "della descrizione" (OFD e flock)
    s: u64,
    e: u64,
    excl: bool,
}
static LOCKS: Bkl<BTreeMap<(u64, bool), Vec<Lock>>> = Bkl::new(BTreeMap::new());
static LOCKQ: WaitQueue = WaitQueue::new();

fn unlock_pid(ino: u64) {
    if let Some(l) = LOCKS.g().get_mut(&(ino, false)) {
        let pid = cur_proc().pid;
        l.retain(|x| x.pid != pid);
        LOCKQ.wake_all();
    }
}

/// `pid` = 0: il blocco appartiene al file aperto. `ty`: 0 lettura, 1 scrittura, 2 rilascio.
fn lock(f: &Arc<File>, flk: bool, pid: u32, s: u64, e: u64, ty: u32, wait: bool, test: bool) -> Result<Option<(u64, u64, bool, u32)>, i32> {
    let Some(n) = f.node() else { return if flk { Ok(None) } else { Err(EBADF) } };
    let key = (n.ino, flk);
    loop {
        let l = LOCKS.g().entry(key).or_default();
        l.retain(|x| if x.pid == 0 { x.file.strong_count() > 0 } else { process::by_pid(x.pid).map(|p| !p.p.g().zombie).unwrap_or(false) });
        let mine = |x: &Lock| if pid == 0 { x.pid == 0 && x.file.as_ptr() == Arc::as_ptr(f) } else { x.pid == pid };
        let hit = l.iter().find(|x| ty != 2 && !mine(x) && x.s < e && s < x.e && (x.excl || ty == 1)).map(|x| (x.s, x.e, x.excl, x.pid));
        if test {
            return Ok(hit);
        }
        if hit.is_none() {
            let mut keep = Vec::new();
            for x in core::mem::take(l) {
                if !mine(&x) || x.e <= s || x.s >= e {
                    keep.push(x);
                    continue;
                }
                if x.s < s {
                    keep.push(Lock { pid, file: x.file.clone(), s: x.s, e: s, excl: x.excl });
                }
                if x.e > e {
                    keep.push(Lock { pid, file: x.file.clone(), s: e, e: x.e, excl: x.excl });
                }
            }
            if ty != 2 {
                keep.push(Lock { pid, file: Arc::downgrade(f), s, e, excl: ty == 1 });
            }
            if keep.is_empty() { LOCKS.g().remove(&key); } else { *l = keep }
            LOCKQ.wake_all();
            return Ok(None);
        }
        if !wait {
            return Err(EAGAIN);
        }
        let w = begin_wait();
        LOCKQ.add(w);
        // Il proprietario puo' anche chiudere il file senza sbloccarlo: si ricontrolla spesso.
        if block(mono_ns() + 20_000_000) == Wake::Signal {
            return Err(ERESTART);
        }
    }
}

fn flock(fd: i32, op: u32) -> R {
    let f = file::get(fd)?;
    let ty = match op & !4 {
        1 => 0,
        2 => 1,
        8 => 2,
        _ => return Err(EINVAL),
    };
    lock(&f, true, 0, 0, u64::MAX, ty, op & 4 == 0, false).map(|_| 0)
}

fn fcntl(fd: i32, cmd: u32, a: u64) -> R {
    let f = file::get(fd)?;
    match cmd {
        0 | 1030 => file::install(f, cmd == 1030, a as usize).map(|x| x as u64),
        1 => Ok(proc().files.g().fds[fd as usize].as_ref().map(|x| x.1).unwrap_or(false) as u64),
        2 => {
            if let Some(x) = proc().files.g().fds[fd as usize].as_mut() {
                x.1 = a & 1 != 0;
            }
            Ok(0)
        }
        3 => Ok(*f.flags.g() as u64 | 0o100000),
        4 => {
            let m = O_APPEND | O_NONBLOCK | 0o20000 | 0o40000;
            *f.flags.g() = *f.flags.g() & !m | a as u32 & m;
            Ok(0)
        }
        5..=7 | 36..=38 => {
            let l: [u64; 4] = get(a)?;
            let ty = l[0] as u32 & 0xFFFF;
            let wh = l[0] >> 16 & 0xFFFF;
            let (st, len) = (l[1] as i64, l[2] as i64);
            let b = match wh {
                0 => 0,
                1 => *f.pos.g() as i64,
                _ => f.node().map(|n| n.size()).unwrap_or(0) as i64,
            } + st;
            let (s, e) = if len == 0 { (b, i64::MAX) } else if len > 0 { (b, b + len) } else { (b + len, b) };
            if s < 0 {
                return Err(EINVAL);
            }
            let pid = if cmd >= 36 { 0 } else { cur_proc().pid };
            if cmd == 5 || cmd == 36 {
                match lock(&f, false, pid, s as u64, e as u64, ty, false, true)? {
                    None => put(a, 2u16)?,
                    Some((s, e, x, p)) => {
                        put(a, [x as u64, s, if e >= i64::MAX as u64 { 0 } else { e - s }, if p == 0 { u32::MAX as u64 } else { p as u64 }])?;
                    }
                }
                return Ok(0);
            }
            lock(&f, false, pid, s as u64, e as u64, ty, cmd == 7 || cmd == 38, false).map(|_| 0)
        }
        8 => {
            *f.owner.g() = a as i32;
            Ok(0)
        }
        9 => Ok(*f.owner.g() as u64),
        10 | 11 | 15 | 16 | 1026 | 1024 => Ok(0),
        1031 => {
            let (FileKind::PipeR(p) | FileKind::PipeW(p)) = &f.kind else { return Err(EBADF) };
            *p.cap.g() = (a as usize).clamp(4096, 1 << 20);
            Ok(*p.cap.g() as u64)
        }
        1032 => {
            let (FileKind::PipeR(p) | FileKind::PipeW(p)) = &f.kind else { return Err(EBADF) };
            Ok(*p.cap.g() as u64)
        }
        1033 => {
            let n = f.node().ok_or(EINVAL)?;
            if n.i.g().seals & 1 != 0 {
                return Err(EPERM);
            }
            n.i.g().seals |= a as u32;
            Ok(0)
        }
        1034 => Ok(f.node().ok_or(EINVAL)?.i.g().seals as u64),
        _ => Err(EINVAL),
    }
}

// ---------------- memoria ----------------

fn range(a: u64, len: u64) -> Result<(u64, u64), i32> {
    if a & 4095 != 0 {
        return Err(EINVAL);
    }
    let e = a.checked_add(len).and_then(|x| x.checked_add(4095)).ok_or(EINVAL)? & !4095;
    if e > mm::USER_TOP {
        return Err(ENOMEM);
    }
    Ok((a, e))
}

fn mmap(hint: u64, len: u64, prot: u32, flags: u32, fd: i32, off: u64) -> R {
    if len == 0 || off & 4095 != 0 {
        return Err(EINVAL);
    }
    let len = len.checked_add(4095).ok_or(ENOMEM)? & !4095;
    let m = proc().mm.as_ref().ok_or(ENOMEM)?.clone();
    let m = m.g();
    let shared = flags & 0xF == 1 || flags & 0xF == 3;
    let mut prot = prot & 7;
    if prot & 6 != 0 {
        prot |= 1;
    }
    let mut node = None;
    let mut binder = None;
    if flags & 0x20 == 0 {
        let f = file::get(fd)?;
        if let FileKind::Binder(p) = &f.kind {
            if prot & PROT_WRITE != 0 {
                return Err(EPERM);
            }
            node = Some((p.mmap(len)?, 0));
            binder = Some(p.clone());
        } else if f.node().is_some_and(|n| matches!(n.i.g().kind, Kind::Dev(Dev::Fb))) {
            node = Some((crate::android::screen().ok_or(ENODEV)?, off));
        } else if matches!(f.kind, FileKind::Scheda) {
            node = Some((crate::schede::node(), off));
        } else if matches!(f.kind, FileKind::Energia) {
            node = Some((crate::energia::node(), off));
        }
        let n = match &node {
            Some((n, _)) => n,
            None => f.node().ok_or(ENODEV)?,
        }.clone();
        if !f.readable() {
            return Err(EACCES);
        }
        match &n.i.g().kind {
            Kind::File => {}
            Kind::Dev(Dev::Zero | Dev::Scheda | Dev::Energia) => {}
            _ => return Err(ENODEV),
        }
        if shared && prot & PROT_WRITE != 0 {
            if !f.writable() {
                return Err(EACCES);
            }
            n.i.g().mmap_w = true;
        }
        if matches!(n.i.g().kind, Kind::File) {
            n.prepare()?;
            node = Some((n.clone(), off));
        }
    }
    if node.is_none() && shared {
        let n = Node::anon("/dev/zero (deleted)");
        n.truncate(len);
        node = Some((n, 0));
    }
    let a = if flags & 0x10_0010 != 0 {
        if hint & 4095 != 0 || hint < mm::MIN_ADDR && proc().uid != 0 {
            return Err(if hint & 4095 != 0 { EINVAL } else { EPERM });
        }
        if hint.checked_add(len).map(|e| e > mm::USER_TOP).unwrap_or(true) {
            return Err(ENOMEM);
        }
        if flags & 0x10_0000 != 0 {
            if m.vmas.range(..hint + len).next_back().map(|(_, v)| v.end > hint).unwrap_or(false) {
                return Err(EEXIST);
            }
        } else {
            m.unmap(hint, hint + len);
        }
        hint
    } else {
        let h = hint & !4095;
        let free = h >= 0x1_0000 && h.checked_add(len).map(|e| e <= m.top()).unwrap_or(false) && m.vmas.range(..h + len).next_back().map(|(_, v)| v.end <= h).unwrap_or(true);
        if free {
            h
        } else {
            // In un programma Windows a 32 bit lo stack sta in cima a questa zona: sotto gli si lasciano gli 8 MiB in cui puo' crescere.
            let low = if m.stack_top <= 0x8000_0000 { m.stack_top.saturating_sub(9 << 20) } else { 0x8000_0000 };
            let top = if flags & 0x40 != 0 { low } else { m.top() };
            // Le mappe grandi si allineano a 2 MiB, cosi' le tabelle restano compatte.
            let al = if len >= 0x20_0000 && node.is_none() { 0x20_0000 } else { 4096 };
            m.find_hole(len, top, al).or_else(|| m.find_hole(len, top, 4096)).ok_or(ENOMEM)?
        }
    };
    m.insert(a, Vma { end: a + len, prot, shared, node, grows: flags & 0x100 != 0 });
    if let Some(p) = binder {
        p.mapped(a);
    }
    Ok(a)
}

fn mremap(a: u64, old: u64, new: u64, flags: u32, to: u64) -> R {
    if a & 4095 != 0 || new == 0 {
        return Err(EINVAL);
    }
    let old = (old + 4095) & !4095;
    let new = (new + 4095) & !4095;
    let m = proc().mm.as_ref().unwrap().clone();
    let m = m.g();
    let (s, v) = m.find(a).map(|(s, v)| (s, v.clone())).ok_or(EFAULT)?;
    if a + old > v.end {
        return Err(EFAULT);
    }
    if new <= old && flags & 2 == 0 {
        if new < old {
            m.unmap(a + new, a + old);
        }
        return Ok(a);
    }
    let node = v.node.as_ref().map(|(n, o)| (n.clone(), o + (a - s)));
    if flags & 2 == 0 {
        // Prova ad allargare sul posto.
        let e = a + old;
        let free = m.vmas.range(e..).next().map(|(k, _)| *k >= a + new).unwrap_or(true) && a + new <= m.top();
        if e == v.end && free {
            m.insert(e, Vma { end: a + new, node: node.map(|(n, o)| (n, o + old)), ..v });
            return Ok(a);
        }
        if flags & 1 == 0 {
            return Err(ENOMEM);
        }
    }
    let dst = if flags & 2 != 0 {
        if to & 4095 != 0 {
            return Err(EINVAL);
        }
        m.unmap(to, to + new);
        to
    } else {
        m.find_hole(new, m.top(), if new >= 0x20_0000 { 0x20_0000 } else { 4096 }).ok_or(ENOMEM)?
    };
    m.insert(dst, Vma { end: dst + new, node, ..v });
    m.move_pages(a, dst, old.min(new));
    if flags & 4 == 0 {
        m.unmap(a, a + old);
    }
    Ok(dst)
}

fn brk(a: u64) -> R {
    let m = proc().mm.as_ref().unwrap().g();
    if a < m.brk_start {
        return Ok(m.brk);
    }
    let (o, n) = ((m.brk + 4095) & !4095, (a + 4095) & !4095);
    if n > o {
        if m.vmas.range(..n).next_back().map(|(_, v)| v.end > o).unwrap_or(false) || n > m.top() {
            return Ok(m.brk);
        }
        m.insert(o, Vma { end: n, prot: 3, shared: false, node: None, grows: false });
    } else if n < o {
        m.unmap(n, o);
    }
    m.brk = a;
    Ok(a)
}

struct Shm {
    key: i32,
    node: Arc<Node>,
    size: u64,
    removed: bool,
    cpid: u32,
}
static SHMS: Bkl<BTreeMap<u32, Shm>> = Bkl::new(BTreeMap::new());

fn shmget(key: i32, size: u64, flags: u32) -> R {
    let t = SHMS.g();
    if key != 0 {
        if let Some((id, _)) = t.iter().find(|x| x.1.key == key && !x.1.removed) {
            return if flags & 0o3000 == 0o3000 { Err(EEXIST) } else { Ok(*id as u64) };
        }
        if flags & 0o1000 == 0 {
            return Err(ENOENT);
        }
    }
    if size == 0 {
        return Err(EINVAL);
    }
    let id = t.keys().next_back().map(|x| x + 1).unwrap_or(1);
    let node = Node::anon("/SYSV00000000 (deleted)");
    let size4 = (size + 4095) & !4095;
    node.truncate(size4);
    t.insert(id, Shm { key, node, size, removed: false, cpid: cur_proc().pid });
    Ok(id as u64)
}
fn shm_gc() {
    SHMS.g().retain(|_, s| !s.removed || Arc::strong_count(&s.node) > 1);
}
fn shmat(id: u32, a: u64, flags: u32) -> R {
    let s = SHMS.g().get(&id).ok_or(EINVAL)?;
    let len = (s.size + 4095) & !4095;
    let m = proc().mm.as_ref().unwrap().g();
    let at = if a != 0 { a & !4095 } else { m.find_hole(len, m.top(), 4096).ok_or(ENOMEM)? };
    if a != 0 {
        if m.vmas.range(..at + len).next_back().map(|(_, v)| v.end > at).unwrap_or(false) {
            return Err(EINVAL);
        }
    }
    s.node.i.g().mmap_w = true;
    m.insert(at, Vma { end: at + len, prot: if flags & 0o10000 != 0 { 1 } else { 3 }, shared: true, node: Some((s.node.clone(), 0)), grows: false });
    Ok(at)
}
fn shmdt(a: u64) -> R {
    let m = proc().mm.as_ref().unwrap().g();
    let v = m.vmas.get(&a).ok_or(EINVAL)?.clone();
    if !v.node.as_ref().map(|n| n.0.i.g().name.starts_with("/SYSV")).unwrap_or(false) {
        return Err(EINVAL);
    }
    m.unmap(a, v.end);
    drop(v);
    shm_gc();
    Ok(0)
}
fn shmctl(id: u32, cmd: u32, a: u64) -> R {
    shm_gc();
    match cmd & 0xFF {
        0 => {
            SHMS.g().get_mut(&id).ok_or(EINVAL)?.removed = true;
            shm_gc();
            Ok(0)
        }
        1 => Ok(0),
        2 => {
            let s = SHMS.g().get(&id).ok_or(EINVAL)?;
            let mut b = [0u32; 28];
            (b[0], b[1], b[2], b[3], b[4], b[5]) = (s.key as u32, proc().uid, proc().gid, proc().uid, proc().gid, 0o666 | if s.removed { 0o1000 } else { 0 });
            b[12] = s.size as u32;
            b[13] = (s.size >> 32) as u32;
            b[20] = s.cpid;
            b[22] = Arc::strong_count(&s.node) as u32 - 1;
            put(a, b)?;
            Ok(0)
        }
        3 | 14 => Err(EINVAL),
        _ => Err(EINVAL),
    }
}

/// process_vm_readv / writev.
fn vm_rw(pid: u32, l: u64, ln: usize, r: u64, rn: usize, w: bool) -> R {
    let p = process::by_pid(pid).ok_or(ESRCH)?;
    if !guardia::same(&p) {
        return Err(EPERM);
    }
    let m = p.p.g().mm.clone().ok_or(ESRCH)?;
    let mut lv = socket::iovec(l, ln)?.into_iter();
    let mut cur = lv.next().unwrap_or((0, 0));
    let mut done = 0;
    for (mut ra, mut n) in socket::iovec(r, rn)? {
        while n > 0 {
            while cur.1 == 0 {
                match lv.next() {
                    Some(x) => cur = x,
                    None => return Ok(done),
                }
            }
            let k = n.min(cur.1).min(65536);
            let got = if w {
                let v = read_vec(cur.0, k)?;
                if elf::poke(m.g(), ra, &v).is_ok() { k } else { 0 }
            } else {
                let v = crate::proc::peek(m.g(), ra, k);
                mm::copy_out(cur.0, &v)?;
                v.len()
            };
            done += got as u64;
            if got < k {
                return if done > 0 { Ok(done) } else { Err(EFAULT) };
            }
            ra += k as u64;
            n -= k;
            cur = (cur.0 + k as u64, cur.1 - k);
        }
    }
    Ok(done)
}

// ---------------- processi ----------------

pub fn clone(regs: &Regs, flags: u64, sp: u64, ptid: u64, ctid: u64, tls: u64) -> R {
    // Spazi separati: utenti, processi, rete, nome del computer, memoria condivisa, gruppi di controllo.
    let nuovi = flags & 0x7E02_0000;
    if nuovi != 0 {
        let p = proc();
        if flags & 0x10000 != 0 || p.droid || nuovi & 0x1000_0000 == 0 && !p.sp.utente {
            return Err(if flags & 0x10000 != 0 { EINVAL } else { EPERM });
        }
    }
    let me = current();
    let p = cur_proc().clone();
    let pp = p.p.g();
    let mut r = *regs;
    r.set_ret(0);
    r.vector = 0;
    if sp != 0 {
        r.set_stack(sp);
    }
    let settle = |t: &mut process::Thread| {
        process::inherit(t);
        t.seccomp = me.seccomp.clone();
        if flags & 0x80000 != 0 {
            t.fs_base = tls;
        }
        if flags & 0x20_0000 != 0 {
            t.clear_tid = ctid;
        }
    };
    if flags & 0x10000 != 0 {
        if pp.exiting {
            return Err(EAGAIN);
        }
        let t = process::add_thread(&p, &me.name).ok_or(EAGAIN)?;
        settle(t);
        let tid = t.tid;
        if flags & 0x10_0000 != 0 {
            put(ptid, tid)?;
        }
        if flags & 0x100_0000 != 0 {
            put(ctid, tid)?;
        }
        process::launch(t, &r);
        return Ok(tid as u64);
    }
    let mm = if flags & 0x100 != 0 { pp.mm.clone().unwrap() } else { pp.mm.as_ref().unwrap().g().fork().ok_or(ENOMEM)? };
    let files = if flags & 0x400 != 0 { pp.files.clone() } else { Arc::new(Bkl::new(process::Files { fds: pp.files.g().fds.clone() })) };
    let (c, t) = process::new_process(cur_proc().pid, &pp.name, Some(mm.clone()), files, pp.cwd.clone()).ok_or(EAGAIN)?;
    let cp = c.p.g();
    (cp.pgid, cp.sid, cp.umask, cp.uid, cp.gid) = (pp.pgid, pp.sid, pp.umask, pp.uid, pp.gid);
    cp.exe = pp.exe.clone();
    cp.root = pp.root.clone();
    cp.app = pp.app.clone();
    cp.no_new_privs = pp.no_new_privs;
    (cp.droid, cp.ruid, cp.groups, cp.caps) = (pp.droid, pp.ruid, pp.groups.clone(), pp.caps);
    if flags & 0x200 != 0 && pp.sp.fs == 0 {
        pp.sp.fs = process::FS_GROUP.fetch_add(1, Ordering::Relaxed);
    }
    cp.sp = pp.sp;
    if flags & 0x200 == 0 {
        cp.sp.fs = 0;
    }
    if cp.sp.prossimo || nuovi & 0x2000_0000 != 0 {
        (cp.sp.init, cp.sp.prossimo) = (c.pid, false);
    }
    if nuovi & 0x1000_0000 != 0 {
        cp.new_user_space();
    }
    cp.sp.rete |= nuovi & 0x4000_0000 != 0;
    if nuovi & 0x2_0000 != 0 {
        cp.sp.monta = crate::monta::nuovo(pp.sp.monta);
    }
    cp.cmdline = pp.cmdline.clone();
    cp.tty = pp.tty.clone();
    cp.rlimit = pp.rlimit;
    cp.dumpable = pp.dumpable;
    cp.exit_signal = (flags & 0xFF) as i32;
    cp.actions = if flags & 0x800 != 0 { pp.actions.clone() } else { Arc::new(Bkl::new(*pp.actions.g())) };
    if flags & 0x8000 != 0 {
        cp.ppid = pp.ppid;
    }
    t.name = me.name;
    settle(t);
    t.altstack = if flags & 0x100 != 0 && flags & 0x4000 == 0 { (0, 0, 2) } else { me.altstack };
    if flags & 0x10_0000 != 0 {
        put(ptid, c.pid)?;
    }
    if flags & 0x1000 != 0 {
        let fd = file::install(File::new(FileKind::PidFd(c.clone()), 2), true, 0)?;
        put(ptid, fd)?;
    }
    if flags & 0x100_0000 != 0 {
        let _ = elf::poke(mm.g(), ctid, &c.pid.to_le_bytes());
    }
    let done = if flags & 0x4000 != 0 {
        let q = Arc::new(WaitQueue::new());
        t.vfork_done = Some(q.clone());
        Some((q, t.slot, t.tid))
    } else {
        None
    };
    process::launch(t, &r);
    if let Some((q, slot, tid)) = done {
        // Il padre resta fermo finche' il figlio non esegue un programma o termina.
        loop {
            let w = begin_wait();
            q.add(w);
            if !process::thread(slot).map(|t| t.tid == tid && t.vfork_done.is_some()).unwrap_or(false) || me.killed {
                break;
            }
            block(mono_ns() + 50_000_000);
        }
    }
    Ok(c.pid as u64)
}

fn strings(mut a: u64) -> Result<Vec<Vec<u8>>, i32> {
    let small = crate::compat::active();
    let mut v = Vec::new();
    if a == 0 {
        return Ok(v);
    }
    loop {
        let p = if small { get::<u32>(a)? as u64 } else { get(a)? };
        if p == 0 {
            return Ok(v);
        }
        v.push(read_cstr(p, 1 << 20)?);
        a += if small { 4 } else { 8 };
        if v.len() > 100_000 {
            return Err(E2BIG);
        }
    }
}

pub fn exec(regs: &mut Regs, fd: i32, pa: u64, av: u64, ev: u64, flags: u32) {
    let r: Result<(), i32> = (|| {
        let p = path(pa)?;
        let (argv, envp) = (strings(av)?, strings(ev)?);
        let node = if p.is_empty() && flags & AT_EMPTY_PATH != 0 {
            Some(file::get(fd)?.node().cloned().ok_or(EACCES)?)
        } else if fd != AT_FDCWD && !p.starts_with('/') {
            Some(find(fd, &p, true)?)
        } else {
            None
        };
        if TRACE.load(Ordering::Relaxed) {
            crate::serial_log(format_args!("    esegue '{p}'"));
        }
        if android_root() && p == "/system/bin/init" && argv.get(1).is_some_and(|x| x[..] == b"second_stage"[..]) {
            process::DROID.store(cur_proc().pid, Ordering::Relaxed);
            crate::android::prepare();
            (proc().droid, proc().ruid, proc().subreaper) = (true, 0, true);
        }
        elf::exec(regs, &p, node, argv, envp)?;
        if proc().droid || proc().sp.utente {
            let zero = if proc().sp.utente { proc().sp.uid == 0 } else { proc().uid == 0 };
            let c = caps_of(proc());
            *c = if zero { process::Caps::FULL } else { process::Caps { eff: c.amb, perm: c.amb, inh: c.inh, amb: c.amb, keep: false } };
        }
        Ok(())
    })();
    match r {
        Ok(()) => {}
        Err(e) => regs.set_ret(-(e as i64) as u64),
    }
}

fn matches_child(c: &Process, kind: u32, id: u32) -> bool {
    match kind {
        0 => true,
        1 => c.pid == id,
        2 => c.p.g().pgid == id,
        _ => false,
    }
}

/// Cerca (e aspetta) un figlio terminato.
fn wait_child(kind: u32, id: u32, nohang: bool, keep: bool) -> Result<Option<(u32, i32, u32)>, i32> {
    let me = cur_proc().clone();
    loop {
        let w = begin_wait();
        me.child_wq.add(w);
        let mut any = false;
        let mut hit = None;
        for c in process::PROCS.g().values() {
            if c.p.g().ppid == me.pid && matches_child(c, kind, id) {
                any = true;
                if c.p.g().zombie {
                    hit = Some((c.pid, c.p.g().code, c.p.g().uid));
                    break;
                }
            }
        }
        if let Some(h) = hit {
            if !keep {
                process::PROCS.g().remove(&h.0);
            }
            return Ok(Some(h));
        }
        if !any {
            return Err(ECHILD);
        }
        if nohang {
            return Ok(None);
        }
        if block(NO_DEADLINE) == Wake::Signal {
            return Err(ERESTART);
        }
    }
}

fn wait4(pid: i32, st: u64, opt: u32, ru: u64) -> R {
    let (k, id) = match pid {
        -1 => (0, 0),
        0 => (2, proc().pgid),
        p if p > 0 => (1, p as u32),
        p => (2, -p as u32),
    };
    match wait_child(k, id, opt & 1 != 0, false)? {
        None => Ok(0),
        Some((p, code, _)) => {
            if st != 0 {
                put(st, code)?;
            }
            if ru != 0 {
                put(ru, [0u64; 18])?;
            }
            Ok(p as u64)
        }
    }
}

fn waitid(kind: u32, id: i32, info: u64, opt: u32) -> R {
    let (k, id) = if kind == 3 {
        let f = file::get(id)?;
        let FileKind::PidFd(p) = &f.kind else { return Err(EBADF) };
        (1, p.pid)
    } else {
        (kind, id as u32)
    };
    let r = wait_child(k, id, opt & 1 != 0, opt & 0x0100_0000 != 0)?;
    if info != 0 {
        let mut b = [0u8; 128];
        if let Some((pid, code, uid)) = r {
            let mut si = SigInfo::new(17, if code & 0x7F != 0 { 2 } else { 1 });
            (si.pid, si.uid) = (pid, uid);
            si.status = if code & 0x7F != 0 { code & 0x7F } else { code >> 8 };
            b = si.encode();
        }
        put(info, b)?;
    }
    Ok(0)
}

/// Un utente comune tocca solo i propri programmi; in Android anche il gestore del sistema puo' tutto.
fn may_signal(t: &Process) -> bool {
    let (me, it) = (proc(), t.p.g());
    let mine = [me.uid, me.ruid];
    me.uid == 0 || me.droid && it.droid && me.uid == 1000 || mine.contains(&it.uid) || mine.contains(&it.ruid) || t.pid == cur_proc().pid
}

fn kill(pid: i32, s: i32) -> R {
    if !(0..=64).contains(&s) {
        return Err(EINVAL);
    }
    let me = proc().pgid;
    let l: Vec<Arc<Process>> = process::PROCS
        .g()
        .values()
        .filter(|p| match pid {
            0 => p.p.g().pgid == me,
            // Android non esce dalla sua radice.
            -1 if proc().droid && !p.p.g().droid => false,
            -1 => p.pid != cur_proc().pid && !p.p.g().native,
            -1 if proc().sp.init != 0 && p.p.g().sp.init != proc().sp.init => false,
            1 => p.pid == process::real_pid(1),
            x if x > 0 => p.pid == x as u32,
            x => p.p.g().pgid == -x as u32,
        })
        .cloned()
        .collect();
    if l.is_empty() {
        // Un thread si puo' raggiungere anche col suo numero.
        let t = if pid > 0 { process::by_tid(pid as u32) } else { None };
        let p = t.and_then(|t| t.proc.clone()).ok_or(ESRCH)?;
        if !may_signal(&p) {
            return Err(EPERM);
        }
        if s != 0 {
            signal::send_process(&p, SigInfo::from_user(s));
        }
        return Ok(0);
    }
    let l: Vec<_> = l.into_iter().filter(|p| may_signal(p)).collect();
    if l.is_empty() {
        return Err(EPERM);
    }
    if s != 0 {
        for p in l {
            signal::send_process(&p, SigInfo::from_user(s));
        }
    }
    Ok(0)
}

fn tkill(tgid: Option<u32>, tid: u32, s: i32) -> R {
    if s == 6 && crate::android::TRACE && proc().droid {
        crate::binder::history(tid);
        failures(tid);
    }
    if !(0..=64).contains(&s) {
        return Err(EINVAL);
    }
    let t = process::by_tid(tid).ok_or(ESRCH)?;
    let p = t.proc.as_ref().ok_or(ESRCH)?;
    if tgid.map(|g| process::real_pid(g) != p.pid).unwrap_or(false) {
        return Err(ESRCH);
    }
    if !may_signal(p) {
        return Err(EPERM);
    }
    if s != 0 {
        let mut si = SigInfo::from_user(s);
        si.code = -6;
        signal::send_thread(t, si);
    }
    Ok(0)
}

/// setitimer(ITIMER_REAL): valori in secondi e microsecondi.
fn itimer(new: Option<[u64; 4]>) -> [u64; 4] {
    let p = proc();
    let left = p.itimer.0.saturating_sub(mono_ns());
    let old = [p.itimer.1 / NS, p.itimer.1 % NS / 1000, left / NS, left % NS / 1000];
    if let Some(v) = new {
        let val = v[2] * NS + v[3] * 1000;
        p.itimer = (if val == 0 { 0 } else { mono_ns() + val }, v[0] * NS + v[1] * 1000);
        if val != 0 {
            process::add_alarm(p.itimer.0, cur_proc().pid);
        }
    }
    old
}

fn timer_create(clk: i32, sev: u64, out: u64) -> R {
    clock(clk)?;
    let mut t = PosixTimer { sig: 14, value: 0, tid: 0, next: 0, interval: 0 };
    let v = &mut proc().timers;
    let id = v.iter().position(|x| x.is_none()).unwrap_or(v.len());
    t.value = id as u64;
    if sev != 0 {
        let e: [u64; 3] = get(sev)?;
        t.value = e[0];
        t.sig = e[1] as i32;
        match e[1] >> 32 {
            0 => {}
            1 => t.sig = 0,
            4 => t.tid = e[2] as u32,
            _ => return Err(EINVAL),
        }
    }
    if id == v.len() {
        v.push(None);
    }
    v[id] = Some(t);
    put(out, id as u32)?;
    Ok(0)
}
fn timer_get(i: usize) -> Result<[u64; 4], i32> {
    let t = proc().timers.get(i).and_then(|x| x.as_ref()).ok_or(EINVAL)?;
    let l = t.next.saturating_sub(mono_ns());
    Ok([t.interval / NS, t.interval % NS, l / NS, l % NS])
}

fn prctl(a: [u64; 6]) -> R {
    match a[0] {
        15 => {
            let mut n = [0u8; 16];
            let s = read_cstr(a[1], 16).or_else(|e| if e == ENAMETOOLONG { read_vec(a[1], 15) } else { Err(e) })?;
            let k = s.len().min(15);
            n[..k].copy_from_slice(&s[..k]);
            current().name = n;
            if current().tid == cur_proc().pid {
                proc().name = crate::proc::thread_name(current());
            }
            Ok(0)
        }
        16 => {
            put(a[1], current().name)?;
            Ok(0)
        }
        38 => {
            if a[1] != 1 {
                return Err(EINVAL);
            }
            proc().no_new_privs = true;
            Ok(0)
        }
        39 => Ok(proc().no_new_privs as u64),
        21 => Ok(if current().seccomp.is_some() { 2 } else { 0 }),
        22 => match a[1] {
            1 => crate::seccomp::seccomp(0, 0, 0),
            2 => crate::seccomp::seccomp(1, 0, a[2]),
            _ => Err(EINVAL),
        },
        1 | 29 | 0x5961_6D61 | 41 | 33 => Ok(0),
        2 => {
            put(a[1], 0u32)?;
            Ok(0)
        }
        3 => Ok(proc().dumpable as u64),
        4 => {
            proc().dumpable = a[1] as u32;
            Ok(0)
        }
        23 if a[1] > 40 => Err(EINVAL),
        23 => Ok((proc().droid || proc().sp.utente) as u64),
        // Capacita' che restano dopo il cambio di utente: per init contano come concesse.
        8 | 28 if proc().droid || proc().sp.utente => {
            caps_of(proc()).keep = a[1] != 0;
            Ok(0)
        }
        7 if proc().droid || proc().sp.utente => Ok(caps_of(proc()).keep as u64),
        47 if proc().droid || proc().sp.utente => {
            let c = caps_of(proc());
            let bit = 1u64 << (a[2] & 63);
            match a[1] {
                1 => return Ok((c.amb & bit != 0) as u64),
                2 => c.amb |= bit,
                3 => c.amb &= !bit,
                _ => c.amb = 0,
            }
            Ok(0)
        }
        24 | 26 if proc().droid || proc().sp.utente => Ok(0),
        30 => Ok(50_000),
        36 => {
            proc().subreaper = a[1] != 0;
            Ok(0)
        }
        37 => {
            put(a[1], proc().subreaper as u32)?;
            Ok(0)
        }
        _ => Err(EINVAL),
    }
}

/// Byte totali e liberi del posto in cui finiscono i file: Dati, la partizione di sistema o, dal CD, la memoria.
fn space(data: bool) -> (u64, u64) {
    let disk = crate::vfs::with(|v| {
        if data {
            v.data.as_ref().map(|d| (d.total_bytes(), d.free_bytes()))
        } else if v.installed {
            v.system.as_ref().and_then(|s| s.usage().ok()).map(|(all, used)| (all, all - used))
        } else {
            None
        }
    });
    disk.unwrap_or_else(|| (memory::total_pages() * 4096, memory::free_pages() * 4096))
}
