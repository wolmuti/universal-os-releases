//! Pipe: un buffer con lettori e scrittori.

use crate::errno::*;
use crate::mm;
use crate::process::{NO_DEADLINE, Wake, WaitQueue};
use crate::smp::Bkl;
use alloc::collections::VecDeque;
use alloc::sync::Arc;

pub struct Pipe {
    pub buf: Bkl<VecDeque<u8>>,
    pub readers: Bkl<u32>,
    pub writers: Bkl<u32>,
    pub cap: Bkl<usize>,
    pub rq: WaitQueue,
    pub wq: WaitQueue,
}

impl Pipe {
    pub fn new() -> Arc<Pipe> {
        Arc::new(Pipe { buf: Bkl::new(VecDeque::new()), readers: Bkl::new(0), writers: Bkl::new(0), cap: Bkl::new(65536), rq: WaitQueue::new(), wq: WaitQueue::new() })
    }

    pub fn read(&self, a: u64, n: usize, nonblock: bool) -> Result<usize, i32> {
        if n == 0 {
            return Ok(0);
        }
        loop {
            let b = self.buf.g();
            if !b.is_empty() {
                let k = drain_to_user(b, a, n)?;
                self.wq.wake_all();
                return Ok(k);
            }
            if *self.writers.g() == 0 {
                return Ok(0);
            }
            if nonblock {
                return Err(EAGAIN);
            }
            if self.rq.wait(NO_DEADLINE, || !self.buf.g().is_empty() || *self.writers.g() == 0) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    pub fn write(&self, a: u64, n: usize, nonblock: bool) -> Result<usize, i32> {
        let mut done = 0;
        while done < n {
            if *self.readers.g() == 0 {
                crate::signal::send_thread(crate::process::current(), crate::signal::SigInfo::from_user(13));
                return if done > 0 { Ok(done) } else { Err(EPIPE) };
            }
            let free = self.cap.g().saturating_sub(self.buf.g().len());
            // Le scritture fino a 4 KiB sono indivisibili.
            let need = if n - done <= 4096 { n - done } else { 1 };
            if free >= need {
                let k = free.min(n - done);
                let v = mm::read_vec(a + done as u64, k)?;
                self.buf.g().extend(v);
                done += k;
                self.rq.wake_all();
                continue;
            }
            if nonblock {
                return if done > 0 { Ok(done) } else { Err(EAGAIN) };
            }
            let w = self.wq.wait(NO_DEADLINE, || self.cap.g().saturating_sub(self.buf.g().len()) >= need || *self.readers.g() == 0);
            if w == Wake::Signal {
                return if done > 0 { Ok(done) } else { Err(ERESTART) };
            }
        }
        Ok(done)
    }
}

/// Sposta fino a `n` byte dalla coda alla memoria utente.
pub fn drain_to_user(b: &mut VecDeque<u8>, a: u64, n: usize) -> Result<usize, i32> {
    let k = n.min(b.len());
    let (x, y) = b.as_slices();
    let kx = k.min(x.len());
    mm::copy_out(a, &x[..kx])?;
    if k > kx {
        mm::copy_out(a + kx as u64, &y[..k - kx])?;
    }
    b.drain(..k);
    Ok(k)
}
