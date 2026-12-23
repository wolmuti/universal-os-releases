//! Pseudo-terminali: il capo "master" e' di chi disegna il terminale, lo "slave" della shell.

use crate::errno::*;
use crate::mm;
use crate::pipe::drain_to_user;
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake};
use crate::signal::SigInfo;
use crate::smp::Bkl;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::sync::{Arc, Weak};

pub struct PtyIn {
    pub termios: [u8; 60],
    pub size: [u16; 4],
    line: alloc::vec::Vec<u8>,
    to_slave: VecDeque<u8>,
    to_master: VecDeque<u8>,
    eof: bool,
    pub masters: u32,
    pub slaves: u32,
    opened: bool,
    pub pgrp: u32,
    pub sid: u32,
}
pub struct Pty {
    pub n: u32,
    pub i: Bkl<PtyIn>,
    pub q: WaitQueue,
}
static PTYS: Bkl<BTreeMap<u32, Weak<Pty>>> = Bkl::new(BTreeMap::new());

fn default_termios() -> [u8; 60] {
    let mut t = [0u8; 60];
    t[0..4].copy_from_slice(&0x4500u32.to_le_bytes()); // ICRNL IXON IUTF8
    t[4..8].copy_from_slice(&5u32.to_le_bytes()); // OPOST ONLCR
    t[8..12].copy_from_slice(&0xBFu32.to_le_bytes());
    t[12..16].copy_from_slice(&0x8A3Bu32.to_le_bytes()); // ISIG ICANON ECHO...
    t[17..25].copy_from_slice(&[3, 28, 127, 21, 4, 0, 1, 0]);
    t[25..34].copy_from_slice(&[17, 19, 26, 0, 18, 15, 23, 22, 0]);
    t
}

pub fn new() -> Arc<Pty> {
    let m = PTYS.g();
    m.retain(|_, w| w.strong_count() > 0);
    let n = (0..).find(|n| !m.contains_key(n)).unwrap();
    let p = Arc::new(Pty {
        n,
        i: Bkl::new(PtyIn {
            termios: default_termios(), size: [24, 80, 0, 0], line: Default::default(), to_slave: VecDeque::new(), to_master: VecDeque::new(),
            eof: false, masters: 1, slaves: 0, opened: false, pgrp: 0, sid: 0,
        }),
        q: WaitQueue::new(),
    });
    m.insert(n, Arc::downgrade(&p));
    if let Some(d) = crate::fs::lookup("/dev/pts") {
        let node = crate::fs::Node::new(crate::fs::Kind::Dev(crate::fs::Dev::Pts(n)), crate::fs::S_IFCHR | 0o620);
        (node.i.g().uid, node.i.g().gid) = (process::proc().uid, 5);
        d.attach(&alloc::format!("{n}"), node);
    }
    p
}
pub fn find(n: u32) -> Option<Arc<Pty>> {
    PTYS.g().get(&n).and_then(|w| w.upgrade())
}

impl Pty {
    fn flag(&self, word: usize, bit: u32) -> bool {
        u32::from_le_bytes(self.i.g().termios[word * 4..word * 4 + 4].try_into().unwrap()) & bit != 0
    }
    pub fn open_slave(&self) {
        self.i.g().slaves += 1;
        self.i.g().opened = true;
    }
    pub fn close_master(&self) {
        self.i.g().masters -= 1;
        if self.i.g().masters == 0 {
            if let Some(m) = crate::fs::lookup("/dev/pts").as_ref().and_then(|d| d.entries()) {
                m.remove(&alloc::format!("{}", self.n));
            }
            self.signal(1);
        }
        self.q.wake_all();
    }
    pub fn close_slave(&self) {
        self.i.g().slaves -= 1;
        self.q.wake_all();
    }
    pub fn leader_gone(&self) {
        self.i.g().sid = 0;
        self.q.wake_all();
    }
    fn signal(&self, s: i32) {
        let g = self.i.g().pgrp;
        if g != 0 {
            let l: alloc::vec::Vec<_> = process::PROCS.g().values().filter(|p| p.p.g().pgid == g).cloned().collect();
            for p in l {
                crate::signal::send_process(&p, SigInfo::new(s, 0x80));
            }
        }
    }
    fn echo(&self, b: &[u8]) {
        let i = self.i.g();
        for &c in b {
            if c == b'\n' && self.flag(1, 4) {
                i.to_master.push_back(b'\r');
            }
            if c < 32 && c != b'\n' && c != b'\r' && c != 8 && c != 9 {
                i.to_master.extend([b'^', c + 64]);
            } else {
                i.to_master.push_back(c);
            }
        }
    }

    pub fn master_write(&self, a: u64, n: usize) -> Result<usize, i32> {
        let v = mm::read_vec(a, n.min(4096))?;
        let i = self.i.g();
        for &c0 in &v {
            let mut c = c0;
            if c == b'\r' && self.flag(0, 0x100) {
                c = b'\n';
            }
            if self.flag(3, 1) {
                let s = if c == i.termios[17] { 2 } else if c == i.termios[18] { 3 } else if c == i.termios[27] { 20 } else { 0 };
                if s != 0 && c != 0 {
                    if self.flag(3, 8) {
                        self.echo(&[c]);
                    }
                    i.line.clear();
                    self.signal(s);
                    continue;
                }
            }
            if self.flag(3, 2) {
                if c == i.termios[19] || c == 8 {
                    if let Some(x) = i.line.pop() {
                        let mut x = x;
                        while x & 0xC0 == 0x80 {
                            x = i.line.pop().unwrap_or(0);
                        }
                        if self.flag(3, 8) {
                            i.to_master.extend(*b"\x08 \x08");
                        }
                    }
                    continue;
                }
                if c == i.termios[20] {
                    for _ in 0..i.line.len() {
                        i.to_master.extend(*b"\x08 \x08");
                    }
                    i.line.clear();
                    continue;
                }
                if c == i.termios[21] {
                    if i.line.is_empty() { i.eof = true } else { i.to_slave.extend(core::mem::take(&mut i.line)) }
                    continue;
                }
                i.line.push(c);
                if self.flag(3, 8) {
                    self.echo(&[c]);
                }
                if c == b'\n' {
                    i.to_slave.extend(core::mem::take(&mut i.line));
                }
            } else {
                i.to_slave.push_back(c);
                if self.flag(3, 8) {
                    self.echo(&[c]);
                }
            }
        }
        self.q.wake_all();
        Ok(v.len())
    }

    pub fn master_read(&self, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
        loop {
            let i = self.i.g();
            if !i.to_master.is_empty() {
                let k = drain_to_user(&mut i.to_master, a, n)?;
                self.q.wake_all();
                return Ok(k);
            }
            if i.opened && i.slaves == 0 {
                return Err(EIO);
            }
            if nb {
                return Err(EAGAIN);
            }
            if self.q.wait(NO_DEADLINE, || !self.i.g().to_master.is_empty() || self.i.g().opened && self.i.g().slaves == 0) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    pub fn slave_read(&self, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
        loop {
            let i = self.i.g();
            if !i.to_slave.is_empty() {
                let mut k = n.min(i.to_slave.len());
                if self.flag(3, 2) {
                    if let Some(p) = i.to_slave.iter().take(k).position(|&c| c == b'\n') {
                        k = p + 1;
                    }
                }
                return drain_to_user(&mut i.to_slave, a, k);
            }
            if i.eof {
                i.eof = false;
                return Ok(0);
            }
            if i.masters == 0 {
                return Ok(0);
            }
            if nb || !self.flag(3, 2) && i.termios[23] == 0 {
                return if nb { Err(EAGAIN) } else { Ok(0) };
            }
            if self.q.wait(NO_DEADLINE, || !self.i.g().to_slave.is_empty() || self.i.g().eof || self.i.g().masters == 0) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    pub fn slave_write(&self, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
        let mut done = 0;
        while done < n {
            if self.i.g().masters == 0 {
                return Err(EIO);
            }
            if self.i.g().to_master.len() > 65536 {
                if nb {
                    return if done > 0 { Ok(done) } else { Err(EAGAIN) };
                }
                if self.q.wait(NO_DEADLINE, || self.i.g().to_master.len() < 32768 || self.i.g().masters == 0) == Wake::Signal {
                    return if done > 0 { Ok(done) } else { Err(ERESTART) };
                }
                continue;
            }
            let v = mm::read_vec(a + done as u64, (n - done).min(4096))?;
            let post = self.flag(1, 1) && self.flag(1, 4);
            let i = self.i.g();
            for &c in &v {
                if c == b'\n' && post {
                    i.to_master.push_back(b'\r');
                }
                i.to_master.push_back(c);
            }
            done += v.len();
            self.q.wake_all();
        }
        Ok(done)
    }

    pub fn poll_master(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            self.q.add(w);
        }
        let i = self.i.g();
        4 | !i.to_master.is_empty() as u32 | if i.opened && i.slaves == 0 { 0x10 } else { 0 }
    }
    pub fn poll_slave(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            self.q.add(w);
        }
        let i = self.i.g();
        (!i.to_slave.is_empty() || i.eof) as u32 | if i.to_master.len() < 65536 { 4 } else { 0 } | if i.masters == 0 { 0x10 } else { 0 }
    }

    pub fn ioctl(self: &Arc<Pty>, cmd: u32, a: u64, master: bool) -> Result<u64, i32> {
        let i = self.i.g();
        match cmd {
            0x5401 => mm::copy_out(a, &i.termios[..36])?,
            0x5402..=0x5404 => {
                mm::copy_in(&mut i.termios[..36], a)?;
                self.q.wake_all();
            }
            0x802C_542A => mm::copy_out(a, &i.termios[..44])?,
            0x402C_542B..=0x402C_542D => mm::copy_in(&mut i.termios[..44], a)?,
            0x5413 => mm::put(a, i.size)?,
            0x5414 => {
                let s: [u16; 4] = mm::get(a)?;
                if s != i.size {
                    i.size = s;
                    self.signal(28);
                }
            }
            0x540F => mm::put(a, i.pgrp)?,
            0x5410 => i.pgrp = mm::get(a)?,
            0x5429 => mm::put(a, i.sid)?,
            0x540E if !master => {
                let p = process::proc();
                i.sid = p.sid;
                i.pgrp = p.pgid;
                p.tty = Some(self.clone());
            }
            0x5422 => process::proc().tty = None,
            0x541B => mm::put(a, if master { i.to_master.len() } else { i.to_slave.len() } as u32)?,
            0x8004_5430 if master => mm::put(a, self.n)?,
            0x4004_5431 if master => {}
            0x540B | 0x5409 | 0x540A | 0x5425 => {}
            _ => return Err(ENOTTY),
        }
        Ok(0)
    }
}
