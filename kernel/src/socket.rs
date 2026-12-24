//! Chiamate di sistema delle socket: indirizzi, messaggi con dati ausiliari, opzioni.

use crate::errno::*;
use crate::file::{self, File, FileKind};
use crate::inet::{Addr, Inet};
use crate::mm::{self, get, put};
use crate::process::{NO_DEADLINE, cur_proc, proc};
use crate::unix::{self, Unix};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

const MSG_PEEK: u32 = 2;
const MSG_TRUNC: u32 = 0x20;
const MSG_DONTWAIT: u32 = 0x40;
const MSG_WAITALL: u32 = 0x100;
const MSG_NOSIGNAL: u32 = 0x4000;
const MSG_CMSG_CLOEXEC: u32 = 0x4000_0000;

type R = Result<u64, i32>;

fn sock(fd: i32) -> Result<Arc<File>, i32> {
    let f = file::get(fd)?;
    match f.kind {
        FileKind::Unix(_) | FileKind::Inet(_) | FileKind::Netlink(_) => Ok(f),
        _ => Err(ENOTSOCK),
    }
}

pub fn socket(dom: u32, ty: u32, proto: u32) -> R {
    let flags = ty & file::O_NONBLOCK | 2;
    let ce = ty & file::O_CLOEXEC != 0;
    let t = ty & 0xF;
    let kind = match dom {
        1 if matches!(t, 1 | 2 | 5) => FileKind::Unix(Unix::new(t)),
        2 if t == 1 => FileKind::Inet(Inet::new(true)),
        2 if t == 2 && proto != 1 => FileKind::Inet(Inet::new(false)),
        2 => return Err(EPERM),
        // Android ascolta anche uevent, netfilter e altri: accettati, senza eventi.
        16 if proto == 0 || proc().droid && proto < 22 => FileKind::Netlink(crate::smp::Bkl::new(Default::default())),
        1 => return Err(ESOCKTNOSUPPORT),
        16 => return Err(EPROTONOSUPPORT),
        _ => return Err(EAFNOSUPPORT),
    };
    file::install(File::new(kind, flags), ce, 0).map(|f| f as u64)
}

pub fn socketpair(dom: u32, ty: u32, out: u64) -> R {
    if dom != 1 {
        return Err(EOPNOTSUPP);
    }
    let flags = ty & file::O_NONBLOCK | 2;
    let ce = ty & file::O_CLOEXEC != 0;
    let (a, b) = Unix::pair(ty & 0xF);
    let x = file::install(File::new(FileKind::Unix(a), flags), ce, 0)?;
    let y = file::install(File::new(FileKind::Unix(b), flags), ce, 0)?;
    put(out, [x, y])?;
    Ok(0)
}

fn unix_addr(a: u64, len: u32) -> Result<Vec<u8>, i32> {
    if len < 2 || len > 110 {
        return Err(EINVAL);
    }
    let v = mm::read_vec(a, len as usize)?;
    if u16::from_le_bytes([v[0], v[1]]) != 1 {
        return Err(EINVAL);
    }
    let p = &v[2..];
    Ok(if p.first() == Some(&0) { p.to_vec() } else { p[..p.iter().position(|&c| c == 0).unwrap_or(p.len())].to_vec() })
}
fn inet_addr(a: u64, len: u32) -> Result<Addr, i32> {
    if len < 8 {
        return Err(EINVAL);
    }
    let b: [u8; 8] = get(a)?;
    if u16::from_le_bytes([b[0], b[1]]) != 2 {
        return Err(EAFNOSUPPORT);
    }
    Ok((Ipv4Addr::new(b[4], b[5], b[6], b[7]), u16::from_be_bytes([b[2], b[3]])))
}
/// Il programma puo' parlare con altri computer?
fn allowed(to: &Addr) -> Result<(), i32> {
    if to.0.is_loopback() || to.0.is_unspecified() { Ok(()) } else { crate::guardia::internet() }
}
fn put_addr(a: u64, lenp: u64, v: &[u8]) -> Result<(), i32> {
    if a == 0 || lenp == 0 {
        return Ok(());
    }
    let cap: u32 = get(lenp)?;
    mm::copy_out(a, &v[..v.len().min(cap as usize)])?;
    put(lenp, v.len() as u32)
}
fn enc_unix(p: &[u8]) -> Vec<u8> {
    let mut v = alloc::vec![1u8, 0];
    if !p.is_empty() {
        v.extend_from_slice(p);
        if p[0] == 1 {
            v[2] = 0;
        } else if p[0] != 0 {
            v.push(0);
        }
    }
    v
}
fn enc_inet(a: Addr) -> Vec<u8> {
    let mut v = alloc::vec![2u8, 0];
    v.extend_from_slice(&a.1.to_be_bytes());
    v.extend_from_slice(&a.0.octets());
    v.extend_from_slice(&[0; 8]);
    v
}

pub fn bind(fd: i32, a: u64, len: u32) -> R {
    let f = sock(fd)?;
    match &f.kind {
        FileKind::Unix(u) => u.bind(&unix_addr(a, len)?)?,
        FileKind::Inet(i) => i.bind(inet_addr(a, len)?)?,
        _ => {}
    }
    Ok(0)
}
pub fn listen(fd: i32) -> R {
    match &sock(fd)?.kind {
        FileKind::Unix(u) => u.listen()?,
        FileKind::Inet(i) => i.listen()?,
        _ => return Err(EOPNOTSUPP),
    }
    Ok(0)
}
pub fn connect(fd: i32, a: u64, len: u32) -> R {
    let f = sock(fd)?;
    match &f.kind {
        FileKind::Unix(u) => {
            let fam: u16 = get(a)?;
            if fam == 0 {
                u.i.g().connected = false;
                return Ok(0);
            }
            let s = Unix::find(&unix_addr(a, len)?)?;
            u.connect_to(&s)?
        }
        FileKind::Inet(i) => {
            let fam: u16 = get(a)?;
            if fam == 0 {
                *i.remote.g() = None;
                return Ok(0);
            }
            let to = inet_addr(a, len)?;
            allowed(&to)?;
            i.connect(to, f.nonblock())?
        }
        _ => {}
    }
    Ok(0)
}
pub fn accept(fd: i32, a: u64, lenp: u64, flags: u32) -> R {
    let f = sock(fd)?;
    let (kind, addr) = match &f.kind {
        FileKind::Unix(u) => {
            let c = u.accept(f.nonblock())?;
            let from = c.i.g().peer.upgrade().map(|p| p.i.g().addr.clone()).unwrap_or_default();
            (FileKind::Unix(c), enc_unix(&from))
        }
        FileKind::Inet(i) => {
            let c = i.accept(f.nonblock())?;
            let r = c.remote.g().unwrap_or((Ipv4Addr::UNSPECIFIED, 0));
            (FileKind::Inet(c), enc_inet(r))
        }
        _ => return Err(EOPNOTSUPP),
    };
    put_addr(a, lenp, &addr)?;
    file::install(File::new(kind, flags & file::O_NONBLOCK | 2), flags & file::O_CLOEXEC != 0, 0).map(|f| f as u64)
}
pub fn getname(fd: i32, a: u64, lenp: u64, peer: bool) -> R {
    let f = sock(fd)?;
    let v = match &f.kind {
        FileKind::Unix(u) => {
            if peer {
                if !u.i.g().connected {
                    return Err(ENOTCONN);
                }
                enc_unix(&u.i.g().peer.upgrade().map(|p| p.i.g().addr.clone()).unwrap_or_default())
            } else {
                enc_unix(&u.i.g().addr)
            }
        }
        FileKind::Inet(i) => enc_inet(if peer { i.remote.g().ok_or(ENOTCONN)? } else { *i.local.g() }),
        _ => {
            let mut v = alloc::vec![16u8, 0, 0, 0];
            v.extend_from_slice(&cur_proc().pid.to_le_bytes());
            v.extend_from_slice(&[0; 4]);
            v
        }
    };
    put_addr(a, lenp, &v)?;
    Ok(0)
}
pub fn shutdown(fd: i32, how: u32) -> R {
    match &sock(fd)?.kind {
        FileKind::Unix(u) => u.shutdown(how),
        FileKind::Inet(i) => i.shutdown(how),
        _ => {}
    }
    Ok(0)
}

fn sigpipe(e: i32, flags: u32) -> i32 {
    if e == EPIPE && flags & MSG_NOSIGNAL == 0 {
        crate::signal::send_thread(crate::process::current(), crate::signal::SigInfo::from_user(13));
    }
    e
}

pub fn send_simple(u: &Arc<Unix>, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
    if u.ty != unix::STREAM {
        return u.send(mm::read_vec(a, n)?, Vec::new(), None, nb, NO_DEADLINE).map_err(|e| sigpipe(e, 0));
    }
    let mut done = 0;
    loop {
        let k = (n - done).min(65536);
        match u.send(mm::read_vec(a + done as u64, k)?, Vec::new(), None, nb, NO_DEADLINE) {
            Ok(_) => done += k,
            Err(_) if done > 0 => return Ok(done),
            Err(e) => return Err(sigpipe(e, 0)),
        }
        if done >= n {
            return Ok(done);
        }
    }
}
pub fn recv_simple(u: &Arc<Unix>, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
    recv_flags(u, a, n, nb, NO_DEADLINE, false)
}
pub fn recv_flags(u: &Arc<Unix>, a: u64, n: usize, nb: bool, dl: u64, peek: bool) -> Result<usize, i32> {
    let iov = [(a, n)];
    recv_unix(u, &iov, nb, dl, peek, false).map(|r| r.n)
}

struct Got {
    n: usize,
    full: usize,
    fds: Vec<Arc<File>>,
    cred: (u32, u32, u32),
    from: Vec<u8>,
}

/// Riceve da una socket locale nei buffer `iov`.
fn recv_unix(u: &Arc<Unix>, iov: &[(u64, usize)], nb: bool, dl: u64, peek: bool, waitall: bool) -> Result<Got, i32> {
    let mut got = Got { n: 0, full: 0, fds: Vec::new(), cred: (0, 0, 0), from: Vec::new() };
    let total: usize = iov.iter().map(|x| x.1).sum();
    loop {
        if !u.wait_readable(nb || got.n > 0 && !waitall, dl)
            .or_else(|e| if got.n > 0 { Ok(false) } else { Err(e) })? {
            return Ok(got);
        }
        let i = u.i.g();
        let mut k = 0; // indice del messaggio (serve a peek)
        while got.n < total || u.ty != unix::STREAM || total == 0 {
            let Some(m) = i.rx.get_mut(k) else { break };
            if got.n > 0 && !m.fds.is_empty() || got.n > 0 && !got.fds.is_empty() {
                return Ok(got); // i file viaggiano con il primo byte del loro messaggio
            }
            let avail = &m.data[m.off..];
            let c = avail.len().min(total - got.n);
            scatter(iov, got.n, &avail[..c])?;
            got.full += avail.len();
            got.cred = m.cred;
            got.from = m.from.clone();
            got.n += c;
            if peek {
                got.fds = m.fds.clone();
                k += 1;
            } else {
                got.fds = core::mem::take(&mut m.fds);
                m.off += c;
                let gone = m.off >= m.data.len() || u.ty != unix::STREAM;
                if gone {
                    let m = i.rx.pop_front().unwrap();
                    i.rx_bytes -= m.data.len();
                }
                u.wq.wake_all();
            }
            if u.ty != unix::STREAM || total == 0 {
                return Ok(got);
            }
        }
        if !waitall || got.n >= total || peek {
            return Ok(got);
        }
    }
}

fn scatter(iov: &[(u64, usize)], mut skip: usize, mut d: &[u8]) -> Result<(), i32> {
    for &(a, l) in iov {
        if skip >= l {
            skip -= l;
            continue;
        }
        let k = (l - skip).min(d.len());
        mm::copy_out(a + skip as u64, &d[..k])?;
        d = &d[k..];
        skip = 0;
        if d.is_empty() {
            break;
        }
    }
    Ok(())
}

pub fn iovec(a: u64, n: usize) -> Result<Vec<(u64, usize)>, i32> {
    if n > 1024 {
        return Err(EINVAL);
    }
    let raw = mm::read_vec(a, n * 16)?;
    Ok(raw.chunks_exact(16).map(|c| (u64::from_le_bytes(c[..8].try_into().unwrap()), u64::from_le_bytes(c[8..].try_into().unwrap()) as usize)).collect())
}
fn gather(iov: &[(u64, usize)]) -> Result<Vec<u8>, i32> {
    let n: usize = iov.iter().map(|x| x.1).sum();
    if n > 64 << 20 {
        return Err(EMSGSIZE);
    }
    let mut v = alloc::vec![0u8; n];
    let mut o = 0;
    for &(a, l) in iov {
        mm::copy_in(&mut v[o..o + l], a)?;
        o += l;
    }
    Ok(v)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MsgHdr {
    name: u64,
    namelen: u32,
    _p: u32,
    iov: u64,
    iovlen: u64,
    control: u64,
    controllen: u64,
    flags: u32,
    _p2: u32,
}

pub fn sendto(fd: i32, a: u64, n: usize, flags: u32, addr: u64, alen: u32) -> R {
    let f = sock(fd)?;
    let nb = f.nonblock() || flags & MSG_DONTWAIT != 0;
    match &f.kind {
        FileKind::Unix(u) => {
            let to = if addr != 0 && alen > 0 && u.ty == unix::DGRAM { Some(Unix::find(&unix_addr(addr, alen)?)?) } else { None };
            if to.is_none() && u.ty == unix::STREAM {
                return u.send(mm::read_vec(a, n)?, Vec::new(), None, nb, NO_DEADLINE).map(|n| n as u64).map_err(|e| sigpipe(e, flags));
            }
            u.send(mm::read_vec(a, n)?, Vec::new(), to, nb, NO_DEADLINE).map(|n| n as u64).map_err(|e| sigpipe(e, flags))
        }
        FileKind::Inet(i) => {
            let to = if addr != 0 && !i.stream { Some(inet_addr(addr, alen)?) } else { None };
            if let Some(to) = &to {
                allowed(to)?;
            }
            i.send(a, n, to, nb, NO_DEADLINE).map(|n| n as u64).map_err(|e| sigpipe(e, flags))
        }
        FileKind::Netlink(q) => {
            netlink(q.g(), &mm::read_vec(a, n.min(4096))?);
            Ok(n as u64)
        }
        _ => Err(ENOTSOCK),
    }
}

pub fn recvfrom(fd: i32, a: u64, n: usize, flags: u32, addr: u64, alenp: u64) -> R {
    let f = sock(fd)?;
    let nb = f.nonblock() || flags & MSG_DONTWAIT != 0;
    let peek = flags & MSG_PEEK != 0;
    match &f.kind {
        FileKind::Unix(u) => {
            let g = recv_unix(u, &[(a, n)], nb, NO_DEADLINE, peek, flags & MSG_WAITALL != 0)?;
            if addr != 0 {
                put_addr(addr, alenp, &enc_unix(&g.from))?;
            }
            Ok(if flags & MSG_TRUNC != 0 && u.ty != unix::STREAM { g.full } else { g.n } as u64)
        }
        FileKind::Inet(i) => {
            let mut done = 0;
            loop {
                let (k, from) = match i.recv(a + done as u64, n - done, nb, NO_DEADLINE, peek) {
                    Err(e) if done == 0 => return Err(e),
                    Err(_) => break,
                    Ok(x) => x,
                };
                if let Some(x) = from {
                    put_addr(addr, alenp, &enc_inet(x))?;
                }
                done += k;
                if k == 0 || done >= n || !i.stream || flags & MSG_WAITALL == 0 {
                    break;
                }
            }
            Ok(done as u64)
        }
        FileKind::Netlink(_) => f.read(a, n, None).map(|n| n as u64),
        _ => Err(ENOTSOCK),
    }
}

pub fn sendmsg(fd: i32, mp: u64, flags: u32) -> R {
    let f = sock(fd)?;
    let m: MsgHdr = get(mp)?;
    let iov = iovec(m.iov, m.iovlen as usize)?;
    let nb = f.nonblock() || flags & MSG_DONTWAIT != 0;
    match &f.kind {
        FileKind::Unix(u) => {
            let mut fds = Vec::new();
            if m.control != 0 && m.controllen >= 16 {
                let c = mm::read_vec(m.control, m.controllen.min(8192) as usize)?;
                let mut o = 0;
                while o + 16 <= c.len() {
                    let l = u64::from_le_bytes(c[o..o + 8].try_into().unwrap()) as usize;
                    let (lv, ty) = (u32::from_le_bytes(c[o + 8..o + 12].try_into().unwrap()), u32::from_le_bytes(c[o + 12..o + 16].try_into().unwrap()));
                    if l < 16 || o + l > c.len() {
                        break;
                    }
                    if lv == 1 && ty == 1 {
                        for x in c[o + 16..o + l].chunks_exact(4) {
                            fds.push(file::get(i32::from_le_bytes(x.try_into().unwrap()))?);
                        }
                    }
                    o += (l + 7) & !7;
                }
            }
            let to = if m.name != 0 && m.namelen > 0 && u.ty == unix::DGRAM { Some(Unix::find(&unix_addr(m.name, m.namelen)?)?) } else { None };
            u.send(gather(&iov)?, fds, to, nb, NO_DEADLINE).map(|n| n as u64).map_err(|e| sigpipe(e, flags))
        }
        FileKind::Inet(i) => {
            let to = if m.name != 0 && !i.stream { Some(inet_addr(m.name, m.namelen)?) } else { None };
            if let Some(to) = &to {
                allowed(to)?;
            }
            if !i.stream && iov.len() != 1 {
                // Un datagramma in piu' pezzi: lo ricompone nella memoria del processo.
                let v = gather(&iov)?;
                let tmp = crate::syscall::scratch(v.len())?;
                mm::copy_out(tmp, &v)?;
                return i.send(tmp, v.len(), to, nb, NO_DEADLINE).map(|n| n as u64);
            }
            let mut done = 0;
            for (a, l) in iov {
                match i.send(a, l, to, nb, NO_DEADLINE) {
                    Ok(k) => {
                        done += k;
                        if k < l {
                            break;
                        }
                    }
                    Err(_) if done > 0 => break,
                    Err(e) => return Err(sigpipe(e, flags)),
                }
            }
            Ok(done as u64)
        }
        FileKind::Netlink(q) => {
            let v = gather(&iov)?;
            netlink(q.g(), &v);
            Ok(v.len() as u64)
        }
        _ => Err(ENOTSOCK),
    }
}

pub fn recvmsg(fd: i32, mp: u64, flags: u32) -> R {
    let f = sock(fd)?;
    let mut m: MsgHdr = get(mp)?;
    let iov = iovec(m.iov, m.iovlen as usize)?;
    let nb = f.nonblock() || flags & MSG_DONTWAIT != 0;
    let peek = flags & MSG_PEEK != 0;
    let mut out = 0;
    m.flags = 0;
    let n = match &f.kind {
        FileKind::Unix(u) => {
            let g = recv_unix(u, &iov, nb, NO_DEADLINE, peek, flags & MSG_WAITALL != 0)?;
            let mut ctl: Vec<u8> = Vec::new();
            let mut add = |ty: u32, d: &[u8]| {
                ctl.extend_from_slice(&(16 + d.len() as u64).to_le_bytes());
                ctl.extend_from_slice(&1u32.to_le_bytes());
                ctl.extend_from_slice(&ty.to_le_bytes());
                ctl.extend_from_slice(d);
                while ctl.len() % 8 != 0 {
                    ctl.push(0);
                }
            };
            if u.i.g().passcred {
                let mut d = [0u8; 12];
                d[0..4].copy_from_slice(&g.cred.0.to_le_bytes());
                d[4..8].copy_from_slice(&g.cred.1.to_le_bytes());
                d[8..12].copy_from_slice(&g.cred.2.to_le_bytes());
                add(2, &d);
            }
            if !g.fds.is_empty() {
                let room = (m.controllen as usize).saturating_sub(16) / 4;
                let mut d = Vec::new();
                for x in g.fds.iter().take(room) {
                    d.extend_from_slice(&file::install(x.clone(), flags & MSG_CMSG_CLOEXEC != 0, 0)?.to_le_bytes());
                }
                if !d.is_empty() {
                    add(1, &d);
                }
                if room < g.fds.len() {
                    m.flags |= 8;
                }
            }
            if m.control != 0 && !ctl.is_empty() {
                out = ctl.len().min(m.controllen as usize);
                mm::copy_out(m.control, &ctl[..out])?;
            }
            if u.ty != unix::STREAM && g.full > g.n {
                m.flags |= MSG_TRUNC;
            }
            if m.name != 0 {
                let e = enc_unix(&g.from);
                let e = if g.from.is_empty() { &e[..0] } else { &e[..] };
                mm::copy_out(m.name, &e[..e.len().min(m.namelen as usize)])?;
                m.namelen = e.len() as u32;
            }
            g.n
        }
        FileKind::Inet(i) => {
            let mut done = 0;
            for (k, &(a, l)) in iov.iter().enumerate() {
                if l == 0 {
                    continue;
                }
                match i.recv(a, l, nb || k > 0 && done > 0, NO_DEADLINE, peek) {
                    Ok((c, from)) => {
                        if let (Some(x), true) = (from, m.name != 0) {
                            let e = enc_inet(x);
                            mm::copy_out(m.name, &e[..e.len().min(m.namelen as usize)])?;
                            m.namelen = 16;
                        }
                        done += c;
                        if c < l || !i.stream {
                            break;
                        }
                    }
                    Err(_) if done > 0 => break,
                    Err(e) => return Err(e),
                }
            }
            done
        }
        FileKind::Netlink(q) => {
            let v = if peek { q.g().front().cloned() } else { q.g().pop_front() }.ok_or(EAGAIN)?;
            let t: usize = iov.iter().map(|x| x.1).sum();
            scatter(&iov, 0, &v[..v.len().min(t)])?;
            if m.name != 0 {
                put(m.name, [16u32, 0, 0])?;
                m.namelen = 12;
            }
            if v.len() > t {
                m.flags |= MSG_TRUNC;
            }
            if flags & MSG_TRUNC != 0 { v.len() } else { v.len().min(t) }
        }
        _ => return Err(ENOTSOCK),
    };
    m.controllen = out as u64;
    put(mp, m)?;
    Ok(n as u64)
}

/// Una spedizione puo' contenere piu' richieste, ognuna con la sua risposta.
fn netlink(q: &mut alloc::collections::VecDeque<Vec<u8>>, mut req: &[u8]) {
    while req.len() >= 16 {
        let n = u32::from_le_bytes(req[..4].try_into().unwrap()) as usize;
        if n < 16 || n > req.len() {
            return;
        }
        netlink_one(q, &req[..n]);
        req = &req[((n + 3) & !3).min(req.len())..];
    }
}

/// Risposte minime di rtnetlink: elenco di interfacce (lo, eth0) e indirizzi.
fn netlink_one(q: &mut alloc::collections::VecDeque<Vec<u8>>, req: &[u8]) {
    let ty = u16::from_le_bytes([req[4], req[5]]);
    let seq = &req[8..12];
    // Android configura la rete da se': gli si dice di si', la rete vera la gestisce il nucleo.
    if proc().droid && u16::from_le_bytes([req[6], req[7]]) & 0x304 == 4 {
        let mut o = Vec::from(36u32.to_le_bytes());
        o.extend_from_slice(&[2, 0, 0, 0]);
        o.extend_from_slice(seq);
        o.extend_from_slice(&[0; 8]);
        o.extend_from_slice(&req[..16]);
        q.push_back(o);
        return;
    }
    let pid = cur_proc().pid.to_le_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut msg = |t: u16, body: &[u8]| {
        out.extend_from_slice(&(16 + body.len() as u32).to_le_bytes());
        out.extend_from_slice(&t.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(seq);
        out.extend_from_slice(&pid);
        out.extend_from_slice(body);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    };
    let attr = |v: &mut Vec<u8>, t: u16, d: &[u8]| {
        v.extend_from_slice(&(4 + d.len() as u16).to_le_bytes());
        v.extend_from_slice(&t.to_le_bytes());
        v.extend_from_slice(d);
        while v.len() % 4 != 0 {
            v.push(0);
        }
    };
    let ip = crate::net::NET.lock().as_ref().and_then(|n| n.ip);
    match ty {
        18 => {
            for (idx, name, fl, t) in [(1i32, "lo", 0x1_0049u32, 772u16), (2, "eth0", 0x1_1043, 1)] {
                let mut b = alloc::vec![0u8, 0];
                b.extend_from_slice(&t.to_le_bytes());
                b.extend_from_slice(&idx.to_le_bytes());
                b.extend_from_slice(&fl.to_le_bytes());
                b.extend_from_slice(&[0; 4]);
                attr(&mut b, 3, &[name.as_bytes(), &[0]].concat());
                attr(&mut b, 4, &1500u32.to_le_bytes());
                attr(&mut b, 1, &[2, 0, 0, 0, 0, idx as u8]);
                msg(16, &b);
            }
        }
        22 => {
            let mut l = alloc::vec![(1u32, Ipv4Addr::LOCALHOST, 8u8, "lo", 254u8)];
            if let Some(c) = ip {
                l.push((2, c.address(), c.prefix_len(), "eth0", 0));
            }
            for (idx, a, plen, name, scope) in l {
                let mut b = alloc::vec![2u8, plen, 0x80, scope];
                b.extend_from_slice(&idx.to_le_bytes());
                attr(&mut b, 1, &a.octets());
                attr(&mut b, 2, &a.octets());
                attr(&mut b, 3, &[name.as_bytes(), &[0]].concat());
                msg(20, &b);
            }
        }
        _ => {}
    }
    msg(3, &[0; 4]);
    q.push_back(out);
}

pub fn setsockopt(fd: i32, level: u32, opt: u32, a: u64, len: u32) -> R {
    let f = sock(fd)?;
    if let FileKind::Unix(u) = &f.kind {
        if level == 1 && opt == 16 && len >= 4 {
            u.i.g().passcred = get::<u32>(a)? != 0;
        }
    }
    Ok(0)
}
pub fn getsockopt(fd: i32, level: u32, opt: u32, a: u64, lenp: u64) -> R {
    let f = sock(fd)?;
    let cap: u32 = get(lenp)?;
    let v: Vec<u8> = match (level, opt) {
        (1, 4) => match &f.kind {
            FileKind::Inet(i) => {
                i.poll(None);
                core::mem::take(i.error.g()).to_le_bytes().to_vec()
            }
            _ => alloc::vec![0; 4],
        },
        (1, 3) => (match &f.kind {
            FileKind::Unix(u) => u.ty,
            FileKind::Inet(i) => if i.stream { 1 } else { 2 },
            _ => 3,
        })
        .to_le_bytes()
        .to_vec(),
        (1, 7 | 8) => 262_144u32.to_le_bytes().to_vec(),
        (1, 17) => match &f.kind {
            FileKind::Unix(u) => {
                let c = u.i.g().peer_cred;
                [c.0.to_le_bytes(), c.1.to_le_bytes(), c.2.to_le_bytes()].concat()
            }
            _ => return Err(ENOPROTOOPT),
        },
        (1, 30) => (match &f.kind {
            FileKind::Unix(u) => u.i.g().listening as u32,
            _ => 0,
        })
        .to_le_bytes()
        .to_vec(),
        (1, 38) => 0u32.to_le_bytes().to_vec(),
        (1, 39) => (match &f.kind {
            FileKind::Unix(_) => 1u32,
            FileKind::Inet(_) => 2,
            _ => 16,
        })
        .to_le_bytes()
        .to_vec(),
        (1, 31 | 59 | 77) => return Err(ENOPROTOOPT),
        (6, 2) => 1460u32.to_le_bytes().to_vec(),
        (6, 11) => alloc::vec![0; 104],
        _ => alloc::vec![0; 4],
    };
    let k = v.len().min(cap as usize);
    mm::copy_out(a, &v[..k])?;
    put(lenp, k as u32)?;
    let _ = proc();
    Ok(0)
}
