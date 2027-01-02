//! File aperti: tutto cio' che un programma vede come "descrittore".

use crate::errno::*;
use crate::fs::{Dev, Kind, Node};
use crate::mm;
use crate::pipe::Pipe;
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake, begin_wait, block, proc};
use crate::smp::Bkl;
use crate::time::{mono_ns, real_ns};
use crate::unix::Unix;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::{Arc, Weak};

use core::sync::atomic::{AtomicU64, Ordering};

pub const O_WRONLY: u32 = 1;
pub const O_RDWR: u32 = 2;
pub const O_CREAT: u32 = 0o100;
pub const O_EXCL: u32 = 0o200;
pub const O_TRUNC: u32 = 0o1000;
pub const O_APPEND: u32 = 0o2000;
pub const O_NONBLOCK: u32 = 0o4000;
/// Una voce di epoll nella memoria del programma: nei PC e' compatta (12 byte), su ARM64 allineata (16).
#[cfg(target_arch = "x86_64")]
pub const EPOLL_VOCE: u64 = 12;
#[cfg(target_arch = "x86_64")]
pub const EPOLL_DATO: u64 = 4;
#[cfg(target_arch = "aarch64")]
pub const EPOLL_VOCE: u64 = 16;
#[cfg(target_arch = "aarch64")]
pub const EPOLL_DATO: u64 = 8;
pub const O_DIRECTORY: u32 = 0o200000;
pub const O_NOFOLLOW: u32 = 0o400000;
pub const O_CLOEXEC: u32 = 0o2000000;
pub const O_PATH: u32 = 0o10000000;
pub const O_TMPFILE: u32 = 0o20000000;

pub const IN: u32 = 1;
pub const OUT: u32 = 4;
pub const ERR: u32 = 8;
pub const HUP: u32 = 16;

pub struct EventFd {
    pub v: Bkl<u64>,
    pub sem: bool,
    pub q: WaitQueue,
}
pub struct TimerFd {
    pub id: u64,
    pub real: bool,
    pub next: Bkl<u64>, // tempo monotono
    pub interval: Bkl<u64>,
    pub count: Bkl<u64>,
    pub q: WaitQueue,
}
struct Interest {
    file: Weak<File>,
    events: u32,
    data: u64,
    last: u64,
    off: bool,
}
pub struct Epoll {
    items: Bkl<BTreeMap<(i32, usize), Interest>>,
    q: WaitQueue,
}

pub enum FileKind {
    /// Una tabella degli utenti di uno spazio isolato (/proc/N/uid_map e simili), aperta per scriverla.
    Mappa(String),
    Node(Arc<Node>),
    PipeR(Arc<Pipe>),
    PipeW(Arc<Pipe>),
    Unix(Arc<Unix>),
    Inet(Arc<crate::inet::Inet>),
    Netlink(Arc<crate::socket::Netlink>),
    Event(Arc<EventFd>),
    Timer(Arc<TimerFd>),
    Epoll(Arc<Epoll>),
    Signal(Bkl<u64>),
    PtyM(Arc<crate::tty::Pty>),
    PtyS(Arc<crate::tty::Pty>),
    Inotify,
    Ponte,
    Finestra(Arc<crate::finestre::Conn>),
    Audio,
    /// Uscita di un programma verso il terminale del sistema.
    Console,
    PidFd(Arc<process::Process>),
    /// Domanda all'utente: la risposta aspetta di essere letta.
    Domanda(Bkl<Option<u8>>),
    Binder(Arc<crate::binder::Proc>),
    Input(Arc<crate::android::Input>),
    Fuse(Arc<crate::android::Fuse>),
    Bpf(Arc<crate::bpf::Map>),
    Scheda,
    Rete,
    Radio,
    Energia,
}

pub struct File {
    pub kind: FileKind,
    pub pos: Bkl<u64>,
    pub flags: Bkl<u32>,
    pub path: String,
    pub owner: Bkl<i32>,
    /// SO_RCVTIMEO e SO_SNDTIMEO, in nanosecondi; 0 = si aspetta quanto serve.
    pub timeo: Bkl<[u64; 2]>,
    /// L'elenco di una cartella, fermato alla prima lettura: chi la svuota mentre la legge non salta nessuno.
    pub elenco: Bkl<Option<Arc<alloc::vec::Vec<(String, u64, u32)>>>>,
}

pub static SIGNALFD_WQ: WaitQueue = WaitQueue::new();
static TIMERFDS: Bkl<BTreeMap<u64, Weak<TimerFd>>> = Bkl::new(BTreeMap::new());

impl Drop for File {
    fn drop(&mut self) {
        match &self.kind {
            FileKind::PipeR(p) => {
                *p.readers.g() -= 1;
                p.wq.wake_all();
            }
            FileKind::PipeW(p) => {
                *p.writers.g() -= 1;
                p.rq.wake_all();
            }
            FileKind::Node(n) => {
                if *self.flags.g() & 3 != 0 {
                    let _ = n.flush_host();
                }
            }
            FileKind::Timer(t) => {
                TIMERFDS.g().remove(&t.id);
            }
            FileKind::PtyM(p) => p.close_master(),
            FileKind::PtyS(p) => p.close_slave(),
            FileKind::Ponte => crate::ponte::closed(),
            FileKind::Finestra(c) => c.close(),
            FileKind::Audio => crate::audio::closed(),
            FileKind::Binder(p) => p.close(),
            _ => {}
        }
    }
}

pub fn timerfd_fire(id: u64) {
    if let Some(t) = TIMERFDS.g().get(&id).and_then(|w| w.upgrade()) {
        t.update();
    }
}

impl TimerFd {
    pub fn new(real: bool) -> Arc<TimerFd> {
        static N: AtomicU64 = AtomicU64::new(1);
        let t = Arc::new(TimerFd { id: N.fetch_add(1, Ordering::Relaxed), real, next: Bkl::new(0), interval: Bkl::new(0), count: Bkl::new(0), q: WaitQueue::new() });
        TIMERFDS.g().insert(t.id, Arc::downgrade(&t));
        t
    }
    fn update(&self) {
        let now = mono_ns();
        let n = self.next.g();
        if *n != 0 && *n <= now {
            let iv = *self.interval.g();
            if iv == 0 {
                *self.count.g() += 1;
                *n = 0;
            } else {
                let k = (now - *n) / iv + 1;
                *self.count.g() += k;
                *n += k * iv;
                process::add_timerfd(*n, self.id);
            }
            self.q.wake_all();
        }
    }
    pub fn get(&self) -> [u64; 4] {
        self.update();
        let left = self.next.g().saturating_sub(mono_ns());
        let iv = *self.interval.g();
        [iv / 1_000_000_000, iv % 1_000_000_000, left / 1_000_000_000, left % 1_000_000_000]
    }
    pub fn set(&self, abs: bool, v: [u64; 4]) {
        let val = v[2] * 1_000_000_000 + v[3];
        *self.interval.g() = v[0] * 1_000_000_000 + v[1];
        *self.count.g() = 0;
        *self.next.g() = if val == 0 {
            0
        } else if !abs {
            mono_ns() + val
        } else if self.real {
            (mono_ns() + val).saturating_sub(real_ns()).max(1)
        } else {
            val
        };
        if *self.next.g() != 0 {
            process::add_timerfd(*self.next.g(), self.id);
        }
        self.q.wake_all();
    }
}

impl File {
    /// Fino a quando aspettare nel ricevere (0) o nello spedire (1) su questo socket.
    pub fn until(&self, way: usize) -> u64 {
        match self.timeo.g()[way] {
            0 => NO_DEADLINE,
            t => crate::time::mono_ns().saturating_add(t),
        }
    }
    pub fn new(kind: FileKind, flags: u32) -> Arc<File> {
        Self::named(kind, flags, String::new())
    }
    pub fn named(kind: FileKind, flags: u32, path: String) -> Arc<File> {
        match &kind {
            FileKind::PipeR(p) => *p.readers.g() += 1,
            FileKind::PipeW(p) => *p.writers.g() += 1,
            _ => {}
        }
        Arc::new(File { kind, pos: Bkl::new(0), flags: Bkl::new(flags & !(O_CREAT | O_EXCL | O_TRUNC | O_CLOEXEC | 0o400)), path, owner: Bkl::new(0), timeo: Bkl::new([0; 2]), elenco: Bkl::new(None) })
    }
    pub fn nonblock(&self) -> bool {
        *self.flags.g() & O_NONBLOCK != 0
    }
    pub fn node(&self) -> Option<&Arc<Node>> {
        match &self.kind {
            FileKind::Node(n) => Some(n),
            _ => None,
        }
    }
    pub fn readable(&self) -> bool {
        *self.flags.g() & 3 != 1
    }
    pub fn writable(&self) -> bool {
        *self.flags.g() & 3 != 0
    }

    pub fn read(&self, a: u64, n: usize, at: Option<u64>) -> Result<usize, i32> {
        if !self.readable() || *self.flags.g() & O_PATH != 0 {
            return Err(EBADF);
        }
        let nb = self.nonblock();
        match &self.kind {
            FileKind::Node(node) => {
                match &node.i.g().kind {
                    Kind::Dev(d) => return dev_read(*d, a, n),
                    Kind::Dir(_) | Kind::ProcDir(_) => return Err(EISDIR),
                    _ => {}
                }
                let off = at.unwrap_or(*self.pos.g());
                let k = node.read_user(off, a, n)?;
                if at.is_none() {
                    *self.pos.g() = off + k as u64;
                }
                Ok(k)
            }
            FileKind::Scheda => crate::schede::card_read(a, n, at, nb),
            _ if at.is_some() => Err(ESPIPE),
            FileKind::Rete => crate::schede::net_read(a, n, nb),
            FileKind::Radio => crate::schede::usb_read(a, n, nb),
            FileKind::Energia => crate::energia::read(a, n, nb),
            FileKind::PipeR(p) => p.read(a, n, nb),
            FileKind::Unix(u) => crate::socket::recv_flags(u, a, n, nb, self.until(0), false),
            FileKind::Inet(s) => s.recv(a, n, nb, self.until(0), false).map(|r| r.0),
            FileKind::Event(e) => {
                if n < 8 {
                    return Err(EINVAL);
                }
                while *e.v.g() == 0 {
                    if nb {
                        return Err(EAGAIN);
                    }
                    if e.q.wait(NO_DEADLINE, || *e.v.g() != 0) == Wake::Signal {
                        return Err(ERESTART);
                    }
                }
                let v = if e.sem { 1 } else { *e.v.g() };
                *e.v.g() -= v;
                e.q.wake_all();
                mm::put(a, v)?;
                Ok(8)
            }
            FileKind::Timer(t) => {
                if n < 8 {
                    return Err(EINVAL);
                }
                t.update();
                while *t.count.g() == 0 {
                    if nb {
                        return Err(EAGAIN);
                    }
                    if t.q.wait(NO_DEADLINE, || *t.count.g() != 0) == Wake::Signal {
                        return Err(ERESTART);
                    }
                }
                let v = core::mem::take(t.count.g());
                mm::put(a, v)?;
                Ok(8)
            }
            FileKind::Signal(mask) => loop {
                if let Some(si) = crate::signal::dequeue(*mask.g()) {
                    let mut b = [0u8; 128];
                    b[0..4].copy_from_slice(&si.signo.to_le_bytes());
                    b[8..12].copy_from_slice(&si.code.to_le_bytes());
                    b[12..16].copy_from_slice(&si.pid.to_le_bytes());
                    b[16..20].copy_from_slice(&si.uid.to_le_bytes());
                    b[40..44].copy_from_slice(&si.status.to_le_bytes());
                    mm::copy_out(a, &b[..n.min(128)])?;
                    return Ok(n.min(128));
                }
                if nb {
                    return Err(EAGAIN);
                }
                let w = begin_wait();
                SIGNALFD_WQ.add(w);
                if block(NO_DEADLINE) == Wake::Signal {
                    return Err(ERESTART);
                }
            },
            FileKind::PtyM(p) => p.master_read(a, n, nb),
            FileKind::PtyS(p) => p.slave_read(a, n, nb),
            FileKind::Ponte => crate::ponte::read(a, n, nb),
            FileKind::Finestra(c) => c.read(a, n, nb),
            FileKind::Input(i) => i.read(a, n, nb),
            FileKind::Fuse(x) => x.read(a, n, nb),
            FileKind::Inotify => {
                if nb {
                    return Err(EAGAIN);
                }
                begin_wait();
                block(NO_DEADLINE);
                Err(ERESTART)
            }
            FileKind::Console => Ok(0),
            FileKind::Domanda(r) => match r.g().take() {
                Some(k) => {
                    mm::copy_out(a, &[b'0' + k, b'\n'][..n.min(2)])?;
                    Ok(n.min(2))
                }
                None => Ok(0),
            },
            FileKind::Netlink(q) => {
                let m = q.pop(nb, false)?.1;
                let k = n.min(m.len());
                mm::copy_out(a, &m[..k])?;
                Ok(k)
            }
            _ => Err(EINVAL),
        }
    }

    pub fn write(&self, a: u64, n: usize, at: Option<u64>) -> Result<usize, i32> {
        if !self.writable() || *self.flags.g() & O_PATH != 0 {
            return Err(EBADF);
        }
        let nb = self.nonblock();
        match &self.kind {
            FileKind::Node(node) => {
                match &node.i.g().kind {
                    Kind::Dev(Dev::Full) => return Err(ENOSPC),
                    Kind::Dev(Dev::Kmsg) => {
                        // Il nostro avvio di Android ha finito le impostazioni: puo' vedere il cavo.
                        if n == 8 && proc().uid == 0 && mm::read_vec(a, n)?[..] == b"RETE SU\n"[..] {
                            crate::android::LINK.store(true, Ordering::Relaxed);
                            crate::socket::link_up();
                            return Ok(n);
                        }
                        if crate::android::TRACE && n < 32 {
                            let v = mm::read_vec(a, n)?;
                            if let Some(k) = core::str::from_utf8(&v).ok().and_then(|s| s.strip_prefix("TRACCIA ")?.trim().parse().ok()) {
                                crate::android::dump(k);
                                return Ok(n);
                            }
                        }
                        crate::serial_log(format_args!("[kmsg] {}", String::from_utf8_lossy(&mm::read_vec(a, n.min(900))?).trim_end()));
                        return Ok(n);
                    }
                    Kind::Dev(Dev::Avviso) => {
                        {
                            // Gli script del sistema parlano a nome del sistema; gli altri programmi col proprio nome.
                            let name = crate::process::cur_proc().p.g().name.clone();
                            let from = if name.starts_with("osu-") || matches!(name.as_str(), "sh" | "bash" | "dash" | "busybox") { "" } else { name.as_str() };
                            let text = String::from_utf8_lossy(&mm::read_vec(a, n.min(500))?).into_owned();
                            // Il servizio degli avvisi dei programmi Linux dice anche chi manda: \1 nome \1 testo.
                            match text.strip_prefix('\u{1}').and_then(|r| r.split_once('\u{1}')) {
                                Some((who, what)) => crate::gui::message_from(who.trim(), what.trim()),
                                None => crate::gui::message_from(from, text.trim()),
                            }
                        }
                        return Ok(n);
                    }
                    Kind::Dev(Dev::Progresso) => {
                        let p = crate::process::cur_proc();
                        let (group, uid) = (p.p.g().pgid, p.p.g().uid);
                        for l in String::from_utf8_lossy(&mm::read_vec(a, n.min(2048))?).lines() {
                            crate::gui::told(l, group, uid);
                        }
                        return Ok(n);
                    }
                    Kind::Dev(Dev::Stampa) => {
                        crate::stampa::told(&String::from_utf8_lossy(&mm::read_vec(a, n.min(2048))?))?;
                        return Ok(n);
                    }
                    Kind::Dev(Dev::Programma) => {
                        crate::guardia::declare(String::from_utf8_lossy(&mm::read_vec(a, n.min(1024))?).trim())?;
                        return Ok(n);
                    }
                    Kind::Dev(_) => return Ok(n),
                    Kind::ProcFile(_) => return Ok(n),
                    _ => {}
                }
                let off = if *self.flags.g() & O_APPEND != 0 { node.size() } else { at.unwrap_or(*self.pos.g()) };
                if !node.i.g().host {
                    crate::store::relieve();
                }
                let k = node.write_user(off, a, n)?;
                if at.is_none() {
                    *self.pos.g() = off + k as u64;
                }
                Ok(k)
            }
            FileKind::Mappa(c) => crate::proc::write_map(c, &mm::read_vec(a, n.min(4000))?).map(|_| n),
            FileKind::Domanda(r) => {
                *r.g() = Some(crate::guardia::free_question(&String::from_utf8_lossy(&mm::read_vec(a, n.min(4000))?))?);
                Ok(n)
            }
            FileKind::Scheda => crate::schede::card_write(a, n, at),
            _ if at.is_some() => Err(ESPIPE),
            FileKind::Rete => crate::schede::net_write(a, n),
            FileKind::Radio => crate::schede::usb_write(a, n),
            FileKind::Energia => crate::energia::write(a, n),
            FileKind::PipeW(p) => p.write(a, n, nb),
            FileKind::Unix(u) => crate::socket::send_simple(u, a, n, nb, self.until(1)),
            FileKind::Inet(s) => s.send(a, n, None, nb, self.until(1)),
            FileKind::Netlink(q) => {
                crate::socket::netlink(q, &mm::read_vec(a, n.min(65536))?);
                Ok(n)
            }
            FileKind::Event(e) => {
                let v: u64 = mm::get(a)?;
                if v == u64::MAX {
                    return Err(EINVAL);
                }
                while *e.v.g() + v < v || *e.v.g() + v == u64::MAX {
                    if nb {
                        return Err(EAGAIN);
                    }
                    if e.q.wait(NO_DEADLINE, || *e.v.g() == 0) == Wake::Signal {
                        return Err(ERESTART);
                    }
                }
                *e.v.g() += v;
                e.q.wake_all();
                Ok(8)
            }
            FileKind::PtyM(p) => p.master_write(a, n),
            FileKind::PtyS(p) => p.slave_write(a, n, nb),
            FileKind::Ponte => crate::ponte::write(a, n),
            FileKind::Finestra(c) => c.write(a, n),
            FileKind::Input(i) => i.write(a, n),
            FileKind::Fuse(_) => Ok(n),
            FileKind::Audio => crate::audio::write(a, n, nb),
            FileKind::Console => {
                let v = mm::read_vec(a, n.min(8192))?;
                crate::launch::console_write(&v);
                Ok(v.len())
            }
            _ => Err(EINVAL),
        }
    }

    /// Stato per poll/epoll; se `w` e' presente il thread viene registrato per il risveglio.
    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        let add = |q: &WaitQueue| {
            if let Some(w) = w {
                q.add(w);
            }
        };
        match &self.kind {
            FileKind::Node(_) => IN | OUT,
            FileKind::PipeR(p) => {
                add(&p.rq);
                (if !p.buf.g().is_empty() { IN } else { 0 }) | if *p.writers.g() == 0 { HUP } else { 0 }
            }
            FileKind::PipeW(p) => {
                add(&p.wq);
                (if p.cap.g().saturating_sub(p.buf.g().len()) >= 4096 { OUT } else { 0 }) | if *p.readers.g() == 0 { ERR } else { 0 }
            }
            FileKind::Unix(u) => u.poll(w),
            FileKind::Inet(s) => s.poll(w),
            FileKind::Netlink(q) => {
                add(&q.w);
                OUT | if q.q.g().is_empty() { 0 } else { IN }
            }
            FileKind::Event(e) => {
                add(&e.q);
                (if *e.v.g() > 0 { IN } else { 0 }) | OUT
            }
            FileKind::Timer(t) => {
                add(&t.q);
                t.update();
                if *t.count.g() > 0 { IN } else { 0 }
            }
            FileKind::Epoll(e) => {
                add(&e.q);
                let mut any = 0;
                for (_, i) in e.items.g().iter() {
                    if let Some(f) = i.file.upgrade() {
                        if !i.off && f.poll(w) & (i.events | ERR | HUP) != 0 {
                            any = IN;
                        }
                    }
                }
                any
            }
            FileKind::Signal(m) => {
                add(&SIGNALFD_WQ);
                let t = process::current();
                if (t.sig.set | proc().sig.set) & *m.g() != 0 { IN } else { 0 }
            }
            FileKind::PtyM(p) => p.poll_master(w),
            FileKind::PtyS(p) => p.poll_slave(w),
            FileKind::Ponte => crate::ponte::poll(w),
            FileKind::Finestra(c) => c.poll(w),
            FileKind::Audio => crate::audio::poll(w),
            FileKind::Binder(p) => p.poll(w),
            FileKind::Input(i) => i.poll(w),
            FileKind::Fuse(x) => x.poll(w),
            FileKind::Scheda => crate::schede::card_poll(w),
            FileKind::Rete => crate::schede::net_poll(w),
            FileKind::Radio => crate::schede::usb_poll(w),
            FileKind::Energia => crate::energia::poll_file(w),
            FileKind::Inotify => 0,
            FileKind::Domanda(_) | FileKind::Console | FileKind::Bpf(_) | FileKind::Mappa(_) => OUT,
            FileKind::PidFd(p) => {
                add(&p.exit_wq);
                if p.p.g().zombie { IN } else { 0 }
            }
        }
    }

    /// Contatore di eventi, per le notifiche "edge" di epoll.
    fn events(&self) -> u64 {
        let e = |q: &WaitQueue| q.events.load(Ordering::Relaxed);
        match &self.kind {
            FileKind::PipeR(p) => e(&p.rq),
            FileKind::PipeW(p) => e(&p.wq),
            FileKind::Unix(u) => e(&u.rq) + e(&u.wq) + u.i.g().peer.upgrade().map(|p| e(&p.wq)).unwrap_or(0),
            FileKind::Inet(s) => s.events(),
            FileKind::Netlink(q) => e(&q.w),
            FileKind::Event(x) => e(&x.q),
            FileKind::Timer(t) => e(&t.q),
            FileKind::Input(i) => e(&i.q),
            FileKind::Scheda => crate::schede::card_events(),
            FileKind::Rete => crate::schede::net_events(),
            FileKind::Radio => crate::schede::usb_events(),
            FileKind::Energia => crate::energia::events(),
            FileKind::PtyM(p) | FileKind::PtyS(p) => e(&p.q),
            _ => crate::process::SWITCHES.load(Ordering::Relaxed),
        }
    }
}

fn dev_read(d: Dev, a: u64, n: usize) -> Result<usize, i32> {
    match d {
        Dev::Null => Ok(0),
        Dev::Zero | Dev::Full => {
            let z = [0u8; 4096];
            let mut k = 0;
            while k < n {
                let c = (n - k).min(4096);
                mm::copy_out(a + k as u64, &z[..c])?;
                k += c;
            }
            Ok(n)
        }
        Dev::Stampa => {
            let s: String = crate::stampa::printers().into_iter().map(|p| p.name + "\n").collect();
            let k = s.len().min(n);
            mm::copy_out(a, &s.as_bytes()[..k])?;
            Ok(k)
        }
        Dev::Random => {
            let n = n.min(1 << 20);
            let mut v = alloc::vec![0u8; n];
            crate::random::fill(&mut v);
            mm::copy_out(a, &v)?;
            Ok(n)
        }
        _ => Err(EIO),
    }
}

// ---------------- epoll ----------------

const EPOLLET: u32 = 1 << 31;
const EPOLLONESHOT: u32 = 1 << 30;

impl Epoll {
    pub fn new() -> Arc<Epoll> {
        Arc::new(Epoll { items: Bkl::new(BTreeMap::new()), q: WaitQueue::new() })
    }
    pub fn ctl(&self, op: i32, fd: i32, f: &Arc<File>, ev: u32, data: u64) -> Result<(), i32> {
        if matches!(&f.kind, FileKind::Node(n) if !f.path.ends_with("/mounts") && !matches!(n.i.g().kind, Kind::Dev(_) | Kind::ProcFile(_))) {
            return Err(EPERM);
        }
        let m = self.items.g();
        m.retain(|_, i| i.file.strong_count() > 0);
        let key = (fd, Arc::as_ptr(f) as usize);
        match op {
            1 => {
                if m.contains_key(&key) {
                    return Err(EEXIST);
                }
                m.insert(key, Interest { file: Arc::downgrade(f), events: ev, data, last: 0, off: false });
            }
            2 => {
                m.remove(&key).ok_or(ENOENT)?;
            }
            3 => {
                let i = m.get_mut(&key).ok_or(ENOENT)?;
                (i.events, i.data, i.last, i.off) = (ev, data, 0, false);
            }
            _ => return Err(EINVAL),
        }
        self.q.wake_all();
        Ok(())
    }

    pub fn wait(&self, a: u64, max: usize, deadline: u64) -> Result<usize, i32> {
        let mut last_chance = false;
        loop {
            let w = begin_wait();
            self.q.add(w);
            let mut n = 0;
            for (_, i) in self.items.g().iter_mut() {
                if n >= max {
                    break;
                }
                if i.off {
                    continue;
                }
                let Some(f) = i.file.upgrade() else { continue };
                let r = f.poll(Some(w)) & (i.events & 0x3FFF | ERR | HUP);
                if r == 0 {
                    continue;
                }
                if i.events & EPOLLET != 0 {
                    let g = f.events();
                    if i.last == g {
                        continue;
                    }
                    i.last = g;
                }
                if i.events & EPOLLONESHOT != 0 {
                    i.off = true;
                }
                mm::put(a + n as u64 * EPOLL_VOCE, r)?;
                mm::put(a + n as u64 * EPOLL_VOCE + EPOLL_DATO, i.data)?;
                n += 1;
            }
            if n > 0 || last_chance || deadline == 0 {
                return Ok(n);
            }
            match block(deadline) {
                Wake::Signal => return Err(EINTR),
                Wake::Timeout => last_chance = true,
                Wake::Event => {}
            }
        }
    }
}

// ---------------- tabella dei descrittori ----------------

pub fn get(fd: i32) -> Result<Arc<File>, i32> {
    proc().files.g().fds.get(fd as usize).and_then(|x| x.as_ref()).map(|x| x.0.clone()).ok_or(EBADF)
}
pub fn install(f: Arc<File>, cloexec: bool, min: usize) -> Result<i32, i32> {
    let lim = proc().rlimit[7].0 as usize;
    let v = &mut proc().files.g().fds;
    let i = match v.iter().skip(min).position(|x| x.is_none()) {
        Some(i) => i + min,
        None => v.len().max(min),
    };
    if i >= lim {
        return Err(EMFILE);
    }
    while v.len() <= i {
        v.push(None);
    }
    v[i] = Some((f, cloexec));
    Ok(i as i32)
}
pub fn install_at(f: Arc<File>, fd: usize, cloexec: bool) {
    let v = &mut proc().files.g().fds;
    while v.len() <= fd {
        v.push(None);
    }
    let old = v[fd].replace((f, cloexec));
    drop(old);
}
pub fn close(fd: i32) -> Result<(), i32> {
    let f = proc().files.g().fds.get_mut(fd as usize).and_then(|x| x.take()).ok_or(EBADF)?;
    if let FileKind::Binder(p) = &f.0.kind {
        p.flush();
    }
    drop(f);
    Ok(())
}
