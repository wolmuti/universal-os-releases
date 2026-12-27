//! Memoria riusata: i vettori grandi del calcolo tornano in un cassetto invece che al sistema, che
//! altrimenti dovrebbe ridare e azzerare le stesse pagine migliaia di volte.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, Ordering::*};

const DA: u32 = 15; // 32 KiB
const A: u32 = 24; // 16 MiB

pub struct Riuso {
    chiuso: AtomicBool,
    cassetti: std::cell::UnsafeCell<[*mut *mut u8; (A - DA + 1) as usize]>,
}
unsafe impl Sync for Riuso {}

impl Riuso {
    pub const fn nuovo() -> Riuso {
        Riuso { chiuso: AtomicBool::new(false), cassetti: std::cell::UnsafeCell::new([std::ptr::null_mut(); (A - DA + 1) as usize]) }
    }
    fn cassetto(l: &Layout) -> Option<u32> {
        let k = l.size().max(1).next_power_of_two().trailing_zeros();
        (l.size() > 1 << (DA - 1) && k <= A && l.align() <= 64).then_some(k.max(DA))
    }
    /// Il primo blocco libero di ogni cassetto tiene l'indirizzo del seguente.
    unsafe fn con<T>(&self, k: u32, f: impl FnOnce(&mut *mut *mut u8) -> T) -> T {
        while self.chiuso.swap(true, Acquire) {
            std::hint::spin_loop();
        }
        let r = f(&mut (*self.cassetti.get())[(k - DA) as usize]);
        self.chiuso.store(false, Release);
        r
    }
    unsafe fn prendi(&self, k: u32) -> *mut u8 {
        self.con(k, |c| {
            let p = *c;
            if !p.is_null() {
                *c = *p as *mut *mut u8;
            }
            p as *mut u8
        })
    }
}

unsafe impl GlobalAlloc for Riuso {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let Some(k) = Self::cassetto(&l) else { return System.alloc(l) };
        let p = self.prendi(k);
        if p.is_null() { System.alloc(Layout::from_size_align_unchecked(1 << k, 64)) } else { p }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let Some(k) = Self::cassetto(&l) else { return System.alloc_zeroed(l) };
        let p = self.prendi(k);
        if p.is_null() {
            return System.alloc_zeroed(Layout::from_size_align_unchecked(1 << k, 64));
        }
        p.write_bytes(0, l.size());
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some(k) = Self::cassetto(&l) else { return System.dealloc(p, l) };
        self.con(k, |c| {
            let p = p as *mut *mut u8;
            *p = *c as *mut u8;
            *c = p;
        })
    }
}
