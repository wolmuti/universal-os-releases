//! Socket di rete (TCP e UDP su IPv4) per i programmi, sopra lo stack del kernel.
//! I collegamenti verso 127.0.0.1 restano dentro il sistema e usano le socket locali.

use crate::conta;
use crate::errno::*;
use crate::mm;
use crate::net;
use crate::process::{NO_DEADLINE, WaitQueue, Wake, begin_wait, block};
use crate::smp::Bkl;
use crate::unix::{self, Unix};
use alloc::collections::BTreeMap;
use alloc::sync::{Arc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicU16, Ordering};
use smoltcp::iface::SocketHandle;
use smoltcp::socket::{tcp, udp};
use smoltcp::wire::{IpAddress, IpEndpoint};

pub static NETWQ: WaitQueue = WaitQueue::new();
/// Porte in ascolto su questo computer.
static LISTEN: Bkl<BTreeMap<u16, Weak<Unix>>> = Bkl::new(BTreeMap::new());
/// Socket UDP con traffico interno (127.0.0.1).
static UDPLOCAL: Bkl<BTreeMap<u16, Weak<Inet>>> = Bkl::new(BTreeMap::new());
static LPORT: AtomicU16 = AtomicU16::new(33000);

pub type Addr = (Ipv4Addr, u16);

enum St {
    New,
    Listen(Arc<Unix>, Vec<SocketHandle>),
    Local(Arc<Unix>),
    Tcp(SocketHandle),
    Udp(SocketHandle),
    UdpLocal,
}

pub struct Inet {
    /// Aperto come IPv6: gli indirizzi si scambiano in quella forma.
    pub v6: core::sync::atomic::AtomicBool,
    pub stream: bool,
    st: Bkl<St>,
    pub local: Bkl<Addr>,
    pub remote: Bkl<Option<Addr>>,
    pub error: Bkl<i32>,
    connecting: Bkl<bool>,
    /// Datagrammi arrivati dall'interno.
    dq: Bkl<alloc::collections::VecDeque<(Vec<u8>, Addr)>>,
}

impl Drop for Inet {
    fn drop(&mut self) {
        match core::mem::replace(self.st.g(), St::New) {
            St::Tcp(h) => {
                net::with(|n| {
                    n.socks().get_mut::<tcp::Socket>(h).close();
                    n.linger(h);
                });
            }
            St::Udp(h) => {
                net::with(|n| n.socks().remove(h));
            }
            St::Listen(_, hs) => {
                LISTEN.g().remove(&self.local.g().1);
                net::with(|n| {
                    for h in hs {
                        n.socks().get_mut::<tcp::Socket>(h).abort();
                        n.linger(h);
                    }
                });
            }
            _ => {}
        }
        UDPLOCAL.g().retain(|_, w| w.strong_count() > 0);
    }
}

fn tcp_socket() -> tcp::Socket<'static> {
    let mut s = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 262_144]), tcp::SocketBuffer::new(vec![0; 65536]));
    s.set_nagle_enabled(false);
    s.set_keep_alive(Some(smoltcp::time::Duration::from_secs(60)));
    s
}
fn is_local(a: Ipv4Addr) -> bool {
    a.is_loopback() || a.is_unspecified() || my_ip() == Some(a)
}
pub fn my_ip() -> Option<Ipv4Addr> {
    net::NET.lock().as_ref().and_then(|n| n.ip).map(|c| c.address())
}

impl Inet {
    pub fn new(stream: bool) -> Arc<Inet> {
        Arc::new(Inet {
            stream,
            v6: Default::default(),
            st: Bkl::new(St::New),
            local: Bkl::new((Ipv4Addr::UNSPECIFIED, 0)),
            remote: Bkl::new(None),
            error: Bkl::new(0),
            connecting: Bkl::new(false),
            dq: Bkl::new(Default::default()),
        })
    }
    pub fn from_local(u: Arc<Unix>, local: Addr, remote: Addr) -> Arc<Inet> {
        let i = Inet::new(true);
        *i.st.g() = St::Local(u);
        *i.local.g() = local;
        *i.remote.g() = Some(remote);
        i
    }

    pub fn bind(self: &Arc<Inet>, a: Addr) -> Result<(), i32> {
        let port = if a.1 != 0 { a.1 } else { LPORT.fetch_add(1, Ordering::Relaxed) };
        if self.stream {
            if LISTEN.g().get(&port).map(|w| w.strong_count() > 0).unwrap_or(false) {
                return Err(EADDRINUSE);
            }
        } else {
            self.udp_open(port, a.0.is_loopback())?;
        }
        *self.local.g() = (a.0, port);
        Ok(())
    }

    fn udp_open(self: &Arc<Inet>, port: u16, only_local: bool) -> Result<(), i32> {
        if !matches!(self.st.g(), St::New) {
            return Ok(());
        }
        let mk = || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 64], vec![0; 131_072]);
        let h = if only_local {
            None
        } else {
            net::with(|n| {
                let mut s = udp::Socket::new(mk(), mk());
                s.bind(port).ok()?;
                Some(n.socks().add(s))
            })
            .flatten()
        };
        *self.st.g() = h.map(St::Udp).unwrap_or(St::UdpLocal);
        UDPLOCAL.g().insert(port, Arc::downgrade(self));
        self.local.g().1 = port;
        Ok(())
    }

    pub fn listen(&self) -> Result<(), i32> {
        if !self.stream {
            return Err(EOPNOTSUPP);
        }
        if matches!(self.st.g(), St::Listen(..)) {
            return Ok(());
        }
        if self.local.g().1 == 0 {
            self.local.g().1 = LPORT.fetch_add(1, Ordering::Relaxed);
        }
        let port = self.local.g().1;
        let u = Unix::new(unix::STREAM);
        u.listen()?;
        LISTEN.g().insert(port, Arc::downgrade(&u));
        // Socket di riserva per i collegamenti che arrivano dalla rete.
        let mut hs = Vec::new();
        if !self.local.g().0.is_loopback() {
            net::with(|n| {
                for _ in 0..4 {
                    let mut s = tcp_socket();
                    if s.listen(port).is_ok() {
                        hs.push(n.socks().add(s));
                    }
                }
            });
        }
        *self.st.g() = St::Listen(u, hs);
        Ok(())
    }

    fn accept_net(&self) -> Option<Arc<Inet>> {
        let St::Listen(_, hs) = self.st.g() else { return None };
        let port = self.local.g().1;
        net::with(|n| {
            for h in hs.iter_mut() {
                let s = n.socks().get_mut::<tcp::Socket>(*h);
                if s.may_send() {
                    let rem = s.remote_endpoint()?;
                    let IpAddress::Ipv4(ip) = rem.addr;
                    let mut fresh = tcp_socket();
                    let _ = fresh.listen(port);
                    let got = core::mem::replace(h, n.socks().add(fresh));
                    let i = Inet::new(true);
                    *i.st.g() = St::Tcp(got);
                    *i.local.g() = (n.ip.map(|c| c.address()).unwrap_or(Ipv4Addr::UNSPECIFIED), port);
                    *i.remote.g() = Some((ip, rem.port));
                    return Some(i);
                }
            }
            None
        })
        .flatten()
    }

    pub fn accept(&self, nonblock: bool) -> Result<Arc<Inet>, i32> {
        loop {
            let St::Listen(u, _) = self.st.g() else { return Err(EINVAL) };
            if let Ok(c) = u.accept(true) {
                let l = (Ipv4Addr::LOCALHOST, self.local.g().1);
                return Ok(Inet::from_local(c, l, (Ipv4Addr::LOCALHOST, LPORT.fetch_add(1, Ordering::Relaxed))));
            }
            if let Some(i) = self.accept_net() {
                return Ok(i);
            }
            if nonblock {
                return Err(EAGAIN);
            }
            let w = begin_wait();
            u.rq.add(w);
            NETWQ.add(w);
            if block(NO_DEADLINE) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    pub fn connect(self: &Arc<Inet>, a: Addr, nonblock: bool) -> Result<(), i32> {
        if crate::process::proc().sp.rete {
            return Err(crate::errno::ENETUNREACH);
        }
        if !self.stream {
            let p = self.local.g().1;
            self.udp_open(if p != 0 { p } else { LPORT.fetch_add(1, Ordering::Relaxed) }, false)?;
            *self.remote.g() = Some(a);
            if self.local.g().0.is_unspecified() {
                self.local.g().0 = if a.0.is_loopback() { Ipv4Addr::LOCALHOST } else { my_ip().unwrap_or(Ipv4Addr::UNSPECIFIED) };
            }
            return Ok(());
        }
        match self.st.g() {
            St::New => {}
            St::Tcp(_) if *self.connecting.g() => return self.finish(nonblock),
            _ => return Err(EISCONN),
        }
        if is_local(a.0) {
            let srv = LISTEN.g().get(&a.1).and_then(|w| w.upgrade()).ok_or(ECONNREFUSED)?;
            let u = Unix::new(unix::STREAM);
            u.connect_to(&srv)?;
            *self.st.g() = St::Local(u);
            *self.local.g() = (Ipv4Addr::LOCALHOST, LPORT.fetch_add(1, Ordering::Relaxed));
            *self.remote.g() = Some(a);
            return Ok(());
        }
        let r = net::with(|n| {
            n.ip?;
            let lp = if self.local.g().1 != 0 { self.local.g().1 } else { n.port() };
            let h = n.socks().add(tcp_socket());
            let (cx, ss) = n.context();
            if ss.get_mut::<tcp::Socket>(h).connect(cx, (IpAddress::Ipv4(a.0), a.1), lp).is_err() {
                ss.remove(h);
                return None;
            }
            Some((h, lp, n.ip.unwrap().address()))
        })
        .flatten()
        .ok_or(ENETUNREACH)?;
        *self.st.g() = St::Tcp(r.0);
        *self.local.g() = (r.2, r.1);
        *self.remote.g() = Some(a);
        *self.connecting.g() = true;
        if nonblock {
            return Err(EINPROGRESS);
        }
        self.finish(false)
    }

    /// Aggiorna l'esito di un collegamento in corso: Some(Ok/Err) quando e' finito.
    fn progress(&self) -> Option<Result<(), i32>> {
        let St::Tcp(h) = self.st.g() else { return Some(Ok(())) };
        if !*self.connecting.g() {
            return Some(Ok(()));
        }
        let h = *h;
        let (ok, dead) = net::with(|n| {
            let s = n.socks().get_mut::<tcp::Socket>(h);
            (s.may_send() || s.may_recv(), s.state() == tcp::State::Closed)
        })?;
        if ok {
            *self.connecting.g() = false;
            return Some(Ok(()));
        }
        if dead {
            *self.connecting.g() = false;
            *self.error.g() = ECONNREFUSED;
            return Some(Err(ECONNREFUSED));
        }
        None
    }

    fn finish(&self, nonblock: bool) -> Result<(), i32> {
        let end = crate::time::mono_ns() + 30_000_000_000;
        loop {
            if let Some(r) = self.progress() {
                if r.is_err() {
                    *self.error.g() = 0;
                }
                return r;
            }
            if nonblock {
                return Err(EALREADY);
            }
            let w = begin_wait();
            NETWQ.add(w);
            match block(end) {
                Wake::Signal => return Err(EINTR),
                Wake::Timeout => return Err(ETIMEDOUT),
                _ => {}
            }
        }
    }

    pub fn send(self: &Arc<Inet>, a: u64, len: usize, to: Option<Addr>, nonblock: bool, deadline: u64) -> Result<usize, i32> {
        if !self.stream {
            let to = to.or(*self.remote.g()).ok_or(EDESTADDRREQ)?;
            let p = self.local.g().1;
            self.udp_open(if p != 0 { p } else { LPORT.fetch_add(1, Ordering::Relaxed) }, false)?;
            let v = mm::read_vec(a, len.min(65507))?;
            if is_local(to.0) {
                if let Some(d) = UDPLOCAL.g().get(&to.1).and_then(|w| w.upgrade()) {
                    d.dq.g().push_back((v, (Ipv4Addr::LOCALHOST, self.local.g().1)));
                    NETWQ.wake_all();
                    return Ok(len);
                }
                return Err(ECONNREFUSED);
            }
            let St::Udp(h) = self.st.g() else { return Err(ENETUNREACH) };
            let h = *h;
            net::with(|n| n.socks().get_mut::<udp::Socket>(h).send_slice(&v, IpEndpoint { addr: IpAddress::Ipv4(to.0), port: to.1 }).is_ok());
            conta::program(true, v.len());
            return Ok(len);
        }
        if let St::Local(u) = self.st.g() {
            return crate::socket::send_simple(u, a, len, nonblock, deadline);
        }
        if *self.connecting.g() {
            match self.progress() {
                None if nonblock => return Err(EAGAIN),
                None => self.finish(false)?,
                Some(r) => r?,
            }
        }
        let St::Tcp(h) = self.st.g() else { return Err(ENOTCONN) };
        let h = *h;
        let mut done = 0;
        while done < len {
            let v = mm::read_vec(a + done as u64, (len - done).min(65536))?;
            let r = net::with(|n| {
                let s = n.socks().get_mut::<tcp::Socket>(h);
                if !s.may_send() { None } else { Some(s.send_slice(&v).unwrap_or(0)) }
            })
            .ok_or(ENETUNREACH)?;
            match r {
                None => return if done > 0 { Ok(done) } else { Err(EPIPE) },
                Some(0) => {
                    if nonblock {
                        return if done > 0 { Ok(done) } else { Err(EAGAIN) };
                    }
                    let w = begin_wait();
                    NETWQ.add(w);
                    match block(deadline) {
                        Wake::Signal => return if done > 0 { Ok(done) } else { Err(ERESTART) },
                        Wake::Timeout => return if done > 0 { Ok(done) } else { Err(EAGAIN) },
                        _ => {}
                    }
                }
                Some(k) => {
                    conta::program(true, k);
                    done += k;
                }
            }
        }
        Ok(done)
    }

    /// Riceve; restituisce byte e mittente.
    pub fn recv(&self, a: u64, len: usize, nonblock: bool, deadline: u64, peek: bool) -> Result<(usize, Option<Addr>), i32> {
        if let St::Local(u) = self.st.g() {
            return crate::socket::recv_flags(u, a, len, nonblock, deadline, peek).map(|n| (n, None));
        }
        loop {
            let r: Option<Result<(Vec<u8>, Option<Addr>), i32>> = match self.st.g() {
                St::Udp(_) | St::UdpLocal if !self.dq.g().is_empty() => {
                    let q = self.dq.g();
                    let (v, f) = if peek { q[0].clone() } else { q.pop_front().unwrap() };
                    Some(Ok((v, Some(f))))
                }
                St::Udp(h) => {
                    let h = *h;
                    net::with(|n| {
                        let s = n.socks().get_mut::<udp::Socket>(h);
                        let f = |(d, m): (&[u8], udp::UdpMetadata)| {
                            let IpAddress::Ipv4(ip) = m.endpoint.addr;
                            (d.to_vec(), Some((ip, m.endpoint.port)))
                        };
                        if peek { s.peek().ok().map(|(d, m)| f((d, *m))) } else { s.recv().ok().map(f) }
                    })
                    .flatten()
                    .map(Ok)
                }
                St::UdpLocal => None,
                St::Tcp(h) => {
                    let h = *h;
                    if *self.connecting.g() {
                        match self.progress() {
                            Some(Err(e)) => return Err(e),
                            _ => {}
                        }
                    }
                    let conn = *self.connecting.g();
                    net::with(|n| {
                        let s = n.socks().get_mut::<tcp::Socket>(h);
                        if s.can_recv() {
                            let mut v = vec![0u8; len.min(s.recv_queue())];
                            let k = if peek { s.peek_slice(&mut v) } else { s.recv_slice(&mut v) }.unwrap_or(0);
                            v.truncate(k);
                            Some(Ok((v, None)))
                        } else if !s.may_recv() && !conn {
                            Some(Ok((Vec::new(), None)))
                        } else {
                            None
                        }
                    })
                    .flatten()
                }
                _ => return Err(ENOTCONN),
            };
            if let Some(r) = r {
                let (v, f) = r?;
                let k = v.len().min(len);
                mm::copy_out(a, &v[..k])?;
                if !peek && matches!(self.st.g(), St::Tcp(_) | St::Udp(_)) {
                    conta::program(false, v.len());
                }
                return Ok((k, f));
            }
            if nonblock {
                return Err(EAGAIN);
            }
            let w = begin_wait();
            NETWQ.add(w);
            match block(deadline) {
                Wake::Signal => return Err(ERESTART),
                Wake::Timeout => return Err(EAGAIN),
                _ => {}
            }
        }
    }

    pub fn shutdown(&self, how: u32) {
        match self.st.g() {
            St::Local(u) => u.shutdown(how),
            St::Tcp(h) if how != 0 => {
                let h = *h;
                net::with(|n| n.socks().get_mut::<tcp::Socket>(h).close());
            }
            _ => {}
        }
        NETWQ.wake_all();
    }

    pub fn events(&self) -> u64 {
        let e = |q: &WaitQueue| q.events.load(Ordering::Relaxed);
        e(&NETWQ) + match self.st.g() {
            St::Local(u) | St::Listen(u, _) => e(&u.rq) + e(&u.wq) + u.i.g().peer.upgrade().map(|p| e(&p.wq)).unwrap_or(0),
            _ => 0,
        }
    }

    pub fn available(&self) -> usize {
        match self.st.g() {
            St::Local(u) => u.i.g().rx_bytes,
            St::Tcp(h) => {
                let h = *h;
                net::with(|n| n.socks().get_mut::<tcp::Socket>(h).recv_queue()).unwrap_or(0)
            }
            _ => self.dq.g().front().map(|m| m.0.len()).unwrap_or(0),
        }
    }

    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            NETWQ.add(w);
        }
        match self.st.g() {
            St::New => if self.stream { 0x14 } else { 4 },
            St::Local(u) => u.poll(w),
            St::Listen(u, hs) => {
                let r = u.poll(w);
                let net_ready = net::NET.lock().as_mut().map(|n| hs.iter().any(|h| n.socks().get_mut::<tcp::Socket>(*h).may_send())).unwrap_or(false);
                r | net_ready as u32
            }
            St::UdpLocal => 4 | !self.dq.g().is_empty() as u32,
            St::Udp(h) => {
                let r = net::NET.lock().as_mut().map(|n| n.socks().get_mut::<udp::Socket>(*h).can_recv()).unwrap_or(false);
                4 | (r || !self.dq.g().is_empty()) as u32
            }
            St::Tcp(h) => {
                let h = *h;
                if *self.connecting.g() {
                    match self.progress() {
                        None => return 0,
                        Some(Err(_)) => return 0x1D,
                        _ => {}
                    }
                }
                let g = net::NET.lock().as_mut().map(|n| {
                    let s = n.socks().get_mut::<tcp::Socket>(h);
                    (s.can_recv(), s.may_recv(), s.can_send(), s.may_send(), s.state() == tcp::State::Closed)
                });
                let Some((cr, mr, cs, ms, closed)) = g else { return 0x18 };
                let mut r = 0;
                if cr {
                    r |= 1;
                }
                if !mr {
                    r |= 0x2001;
                }
                if cs || !ms {
                    r |= 4;
                }
                if closed {
                    r |= 0x10;
                }
                r
            }
        }
    }
}
