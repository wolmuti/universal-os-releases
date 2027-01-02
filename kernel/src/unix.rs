//! Socket locali (AF_UNIX): flusso, datagrammi e pacchetti in sequenza, con passaggio di file
//! e credenziali. Le usa anche la rete per i collegamenti verso 127.0.0.1.

use crate::errno::*;
use crate::file::File;
use crate::fs::{self, Kind, Node, S_IFSOCK};
use crate::process::{NO_DEADLINE, Wake, WaitQueue, cur_proc, proc};
use crate::smp::Bkl;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

pub const STREAM: u32 = 1;
pub const DGRAM: u32 = 2;
pub const SEQPACKET: u32 = 5;
const LIMIT: usize = 256 * 1024;

pub struct Msg {
    pub data: Vec<u8>,
    pub off: usize,
    pub fds: Vec<Arc<File>>,
    pub cred: (u32, u32, u32),
    pub from: Vec<u8>,
}

pub struct UnixIn {
    pub peer: Weak<Unix>,
    pub connected: bool,
    pub rx: VecDeque<Msg>,
    pub rx_bytes: usize,
    pub listening: bool,
    pub backlog: VecDeque<Arc<Unix>>,
    pub addr: Vec<u8>,
    pub rd_closed: bool,
    pub wr_closed: bool,
    pub cred: (u32, u32, u32),
    pub peer_cred: (u32, u32, u32),
    pub passcred: bool,
    pub node: Option<Arc<Node>>,
}

pub struct Unix {
    pub ty: u32,
    pub i: Bkl<UnixIn>,
    pub rq: WaitQueue,
    pub wq: WaitQueue,
}

static ABSTRACT: Bkl<BTreeMap<Vec<u8>, Weak<Unix>>> = Bkl::new(BTreeMap::new());

pub fn my_cred() -> (u32, u32, u32) {
    let p = proc();
    // Chi sta in uno spazio dei processi si presenta col numero vero: e' quello che serve a chi lo ha creato.
    (if p.droid { crate::process::seen_pid(cur_proc().pid) } else { cur_proc().pid }, p.uid, p.gid)
}

impl Drop for Unix {
    fn drop(&mut self) {
        let i = self.i.g();
        if let Some(p) = i.peer.upgrade() {
            p.rq.wake_all();
            p.wq.wake_all();
        }
        if i.addr.first() == Some(&0) {
            ABSTRACT.g().remove(&i.addr);
        }
        for c in i.backlog.drain(..) {
            if let Some(p) = c.i.g().peer.upgrade() {
                p.i.g().rd_closed = true;
                p.rq.wake_all();
            }
        }
        // I file in transito si chiudono qui; la chiusura puo' essere ricorsiva ma finisce.
        i.rx.clear();
    }
}

impl Unix {
    pub fn new(ty: u32) -> Arc<Unix> {
        let c = my_cred();
        Arc::new(Unix {
            ty,
            i: Bkl::new(UnixIn {
                peer: Weak::new(), connected: false, rx: VecDeque::new(), rx_bytes: 0, listening: false, backlog: VecDeque::new(),
                addr: Vec::new(), rd_closed: false, wr_closed: false, cred: c, peer_cred: (0, u32::MAX, u32::MAX), passcred: false, node: None,
            }),
            rq: WaitQueue::new(),
            wq: WaitQueue::new(),
        })
    }

    pub fn pair(ty: u32) -> (Arc<Unix>, Arc<Unix>) {
        let (a, b) = (Unix::new(ty), Unix::new(ty));
        Unix::join(&a, &b);
        (a, b)
    }
    fn join(a: &Arc<Unix>, b: &Arc<Unix>) {
        let (x, y) = (a.i.g(), b.i.g());
        x.peer = Arc::downgrade(b);
        y.peer = Arc::downgrade(a);
        x.connected = true;
        y.connected = true;
        x.peer_cred = y.cred;
        y.peer_cred = x.cred;
    }

    /// `addr`: percorso, oppure nome astratto che inizia con un byte zero.
    pub fn bind(self: &Arc<Unix>, addr: &[u8]) -> Result<(), i32> {
        let i = self.i.g();
        if !i.addr.is_empty() {
            return Err(EINVAL);
        }
        if addr.is_empty() {
            // Nome automatico.
            static N: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);
            let mut a = alloc::vec![0u8];
            a.extend_from_slice(alloc::format!("{:05x}", N.fetch_add(1, core::sync::atomic::Ordering::Relaxed)).as_bytes());
            ABSTRACT.g().insert(a.clone(), Arc::downgrade(self));
            i.addr = a;
            return Ok(());
        }
        if addr[0] == 0 {
            if ABSTRACT.g().get(addr).map(|w| w.strong_count() > 0).unwrap_or(false) {
                return Err(EADDRINUSE);
            }
            ABSTRACT.g().insert(addr.to_vec(), Arc::downgrade(self));
        } else {
            let p = core::str::from_utf8(addr).map_err(|_| EINVAL)?;
            let w = fs::walk(&proc().cwd, p, true)?;
            if w.node.is_some() {
                return Err(EADDRINUSE);
            }
            let n = Node::new(Kind::Sock(Arc::downgrade(self)), S_IFSOCK | (0o777 & !proc().umask));
            w.parent.create(&w.name, n.clone(), proc().uid, proc().gid)?;
            n.i.g().upper = false;
            i.node = Some(n);
        }
        i.addr = addr.to_vec();
        Ok(())
    }

    pub fn find(addr: &[u8]) -> Result<Arc<Unix>, i32> {
        if addr.first() == Some(&0) {
            return ABSTRACT.g().get(addr).and_then(|w| w.upgrade()).ok_or(ECONNREFUSED);
        }
        let p = core::str::from_utf8(addr).map_err(|_| EINVAL)?;
        let n = fs::walk(&proc().cwd, p, true)?.node.ok_or(ENOENT)?;
        match &n.i.g().kind {
            Kind::Sock(w) => w.upgrade().ok_or(ECONNREFUSED),
            _ => Err(ECONNREFUSED),
        }
    }

    pub fn listen(&self) -> Result<(), i32> {
        if self.ty == DGRAM {
            return Err(EOPNOTSUPP);
        }
        self.i.g().listening = true;
        self.i.g().cred = my_cred();
        Ok(())
    }

    pub fn connect_to(self: &Arc<Unix>, srv: &Arc<Unix>) -> Result<(), i32> {
        let i = self.i.g();
        if self.ty == DGRAM {
            i.peer = Arc::downgrade(srv);
            i.connected = true;
            return Ok(());
        }
        if i.connected {
            return Err(EISCONN);
        }
        let s = srv.i.g();
        if !s.listening || srv.ty != self.ty {
            return Err(if srv.ty != self.ty { EPROTOTYPE } else { ECONNREFUSED });
        }
        i.cred = my_cred();
        let c = Unix::new(self.ty);
        c.i.g().addr = Vec::new();
        c.i.g().cred = s.cred;
        Unix::join(self, &c);
        c.i.g().addr = s.addr.clone();
        // L'indirizzo appartiene al socket in ascolto: qui e' solo informativo.
        if c.i.g().addr.first() == Some(&0) {
            c.i.g().addr[0] = 1;
        }
        s.backlog.push_back(c);
        srv.rq.wake_all();
        Ok(())
    }

    pub fn accept(&self, nonblock: bool) -> Result<Arc<Unix>, i32> {
        loop {
            let i = self.i.g();
            if !i.listening {
                return Err(EINVAL);
            }
            if let Some(c) = i.backlog.pop_front() {
                return Ok(c);
            }
            if nonblock {
                return Err(EAGAIN);
            }
            if self.rq.wait(NO_DEADLINE, || !self.i.g().backlog.is_empty()) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    fn space(&self) -> bool {
        self.i.g().rx_bytes < LIMIT
    }

    /// Spedisce; `to` serve per i datagrammi con destinatario esplicito.
    pub fn send(self: &Arc<Unix>, data: Vec<u8>, fds: Vec<Arc<File>>, to: Option<Arc<Unix>>, nonblock: bool, deadline: u64) -> Result<usize, i32> {
        let i = self.i.g();
        if i.wr_closed {
            return Err(EPIPE);
        }
        let n = data.len();
        let peer = match to {
            Some(p) => p,
            None => {
                if !i.connected {
                    return Err(if self.ty == DGRAM { EDESTADDRREQ } else { ENOTCONN });
                }
                i.peer.upgrade().ok_or(if self.ty == DGRAM { ECONNREFUSED } else { EPIPE })?
            }
        };
        if !peer.space() {
            if nonblock {
                return Err(EAGAIN);
            }
            let w = Arc::downgrade(&peer);
            drop(peer);
            // Mentre aspetta non tiene vivo l'altro capo.
            loop {
                let Some(p) = w.upgrade() else { return Err(EPIPE) };
                if p.space() || p.i.g().rd_closed {
                    break;
                }
                let t = crate::process::begin_wait();
                p.wq.add(t);
                self.wq.add(t);
                drop(p);
                match crate::process::block(deadline) {
                    Wake::Signal => return Err(ERESTART),
                    Wake::Timeout => return Err(EAGAIN),
                    Wake::Event => {}
                }
            }
            return match w.upgrade() {
                Some(p) => self.push(&p, data, fds, n),
                None => Err(EPIPE),
            };
        }
        self.push(&peer, data, fds, n)
    }

    fn push(&self, peer: &Arc<Unix>, data: Vec<u8>, fds: Vec<Arc<File>>, n: usize) -> Result<usize, i32> {
        let p = peer.i.g();
        if p.rd_closed {
            return Err(EPIPE);
        }
        p.rx_bytes += n;
        p.rx.push_back(Msg { data, off: 0, fds, cred: my_cred(), from: self.i.g().addr.clone() });
        peer.rq.wake_all();
        Ok(n)
    }

    pub fn eof(&self) -> bool {
        let i = self.i.g();
        i.rd_closed || i.connected && self.ty != DGRAM && i.peer.upgrade().map(|p| p.i.g().wr_closed).unwrap_or(true)
    }

    pub fn wait_readable(&self, nonblock: bool, deadline: u64) -> Result<bool, i32> {
        loop {
            if !self.i.g().rx.is_empty() {
                return Ok(true);
            }
            if self.eof() {
                return Ok(false);
            }
            if self.ty == STREAM && !self.i.g().connected {
                return Err(if self.i.g().listening { EINVAL } else { ENOTCONN });
            }
            if nonblock {
                return Err(EAGAIN);
            }
            match self.rq.wait(deadline, || !self.i.g().rx.is_empty() || self.eof()) {
                Wake::Signal => return Err(ERESTART),
                Wake::Timeout => return Err(EAGAIN),
                _ => {}
            }
        }
    }

    pub fn shutdown(&self, how: u32) {
        let i = self.i.g();
        if how != 1 {
            i.rd_closed = true;
        }
        if how != 0 {
            i.wr_closed = true;
        }
        self.rq.wake_all();
        self.wq.wake_all();
        if let Some(p) = i.peer.upgrade() {
            p.rq.wake_all();
            p.wq.wake_all();
        }
    }

    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        let i = self.i.g();
        if let Some(w) = w {
            self.rq.add(w);
            self.wq.add(w);
        }
        if i.listening {
            return if i.backlog.is_empty() { 0 } else { 1 };
        }
        let mut r = 0;
        if !i.rx.is_empty() {
            r |= 1;
        }
        match i.peer.upgrade() {
            Some(p) => {
                if let Some(w) = w {
                    p.wq.add(w);
                }
                if p.space() && !i.wr_closed {
                    r |= 4;
                }
                if self.ty != DGRAM && p.i.g().wr_closed || i.rd_closed {
                    r |= 0x2001;
                    if i.wr_closed {
                        r |= 0x10;
                    }
                }
            }
            None if i.connected && self.ty != DGRAM => r |= 0x2015,
            None if self.ty == DGRAM => r |= 4,
            None => r |= 0x14,
        }
        r
    }
}
