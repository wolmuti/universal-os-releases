//! Memoria fisica e heap del kernel.
//!
//! - Allocatore "buddy": blocchi contigui da 2^n pagine, con recupero e fusione.
//! - Contatore di riferimenti per ogni pagina: serve a condividere le pagine tra processi
//!   (copia alla scrittura) e con la cache dei file, e a liberarle quando nessuno le usa piu'.
//! - Heap: classi di dimensione fissa fino a 2 KiB (slab), blocchi buddy fino a 64 KiB e
//!   una regione virtuale dedicata per le allocazioni grandi.

use crate::paging;
use core::alloc::{GlobalAlloc, Layout};
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use limine::memmap::{self, Entry};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub const PAGE: u64 = 4096;
const MAX_ORDER: usize = 11; // 8 MiB
const FREE: u8 = 1;
const USED: u8 = 0;

pub struct Stats {
    pub total_usable: u64,
    pub regions: usize,
}
pub static STATS: Mutex<Stats> = Mutex::new(Stats { total_usable: 0, regions: 0 });

#[repr(C)]
struct Meta {
    refs: AtomicU32,
    order: u8,
    state: u8,
    _pad: u16,
}

#[repr(C)]
struct Link {
    prev: u64,
    next: u64,
}

const NIL: u64 = u64::MAX;

pub struct Buddy {
    meta: *mut Meta,
    frames: usize,
    lists: [u64; MAX_ORDER + 1],
    hhdm: u64,
}
unsafe impl Send for Buddy {}

static BUDDY: Mutex<Buddy> = Mutex::new(Buddy { meta: core::ptr::null_mut(), frames: 0, lists: [NIL; MAX_ORDER + 1], hhdm: 0 });
static FREE_PAGES: AtomicU64 = AtomicU64::new(0);
static TOTAL_PAGES: AtomicU64 = AtomicU64::new(0);
static META: AtomicU64 = AtomicU64::new(0);
static META_N: AtomicUsize = AtomicUsize::new(0);

impl Buddy {
    fn m(&mut self, pfn: usize) -> &mut Meta {
        unsafe { &mut *self.meta.add(pfn) }
    }
    fn link(&self, p: u64) -> &'static mut Link {
        unsafe { &mut *((self.hhdm + p) as *mut Link) }
    }
    fn push(&mut self, p: u64, order: usize) {
        let head = self.lists[order];
        *self.link(p) = Link { prev: NIL, next: head };
        if head != NIL {
            self.link(head).prev = p;
        }
        self.lists[order] = p;
        let m = self.m((p / PAGE) as usize);
        m.order = order as u8;
        m.state = FREE;
    }
    fn unlink(&mut self, p: u64, order: usize) {
        let (prev, next) = { let l = self.link(p); (l.prev, l.next) };
        if prev == NIL { self.lists[order] = next } else { self.link(prev).next = next }
        if next != NIL {
            self.link(next).prev = prev;
        }
        self.m((p / PAGE) as usize).state = USED;
    }
    fn alloc(&mut self, order: usize) -> Option<u64> {
        let mut o = order;
        while o <= MAX_ORDER && self.lists[o] == NIL {
            o += 1;
        }
        if o > MAX_ORDER {
            return None;
        }
        let p = self.lists[o];
        self.unlink(p, o);
        while o > order {
            o -= 1;
            self.push(p + (PAGE << o), o);
        }
        FREE_PAGES.fetch_sub(1 << order, Ordering::Relaxed);
        Some(p)
    }
    fn free(&mut self, mut p: u64, mut order: usize) {
        FREE_PAGES.fetch_add(1 << order, Ordering::Relaxed);
        while order < MAX_ORDER {
            let b = p ^ (PAGE << order);
            let pfn = (b / PAGE) as usize;
            if pfn >= self.frames {
                break;
            }
            let m = self.m(pfn);
            if m.state != FREE || m.order as usize != order {
                break;
            }
            self.unlink(b, order);
            p = p.min(b);
            order += 1;
        }
        self.push(p, order);
    }
}

pub fn type_name(t: u64) -> &'static str {
    match t {
        memmap::MEMMAP_USABLE => "libera",
        memmap::MEMMAP_RESERVED => "riservata",
        memmap::MEMMAP_ACPI_RECLAIMABLE => "ACPI recuperabile",
        memmap::MEMMAP_ACPI_NVS => "ACPI NVS",
        memmap::MEMMAP_BAD_MEMORY => "difettosa",
        memmap::MEMMAP_BOOTLOADER_RECLAIMABLE => "bootloader",
        memmap::MEMMAP_EXECUTABLE_AND_MODULES => "kernel",
        memmap::MEMMAP_FRAMEBUFFER => "framebuffer",
        _ => "altro",
    }
}

/// I pezzi di RAM a disposizione del sistema: inizio e fine.
static FREE_AT: [(AtomicU64, AtomicU64); 128] = [const { (AtomicU64::new(0), AtomicU64::new(0)) }; 128];
/// Questo indirizzo e' RAM nostra, e non una tabella del firmware o i registri di una scheda?
pub fn usable(p: u64) -> bool {
    FREE_AT.iter().any(|f| (f.0.load(Ordering::Relaxed)..f.1.load(Ordering::Relaxed)).contains(&p))
}

/// Inizializza l'allocatore. Restituisce false se la RAM non basta.
pub fn init(entries: &[&Entry], hhdm: u64) -> bool {
    let mut stats = STATS.lock();
    let mut b = BUDDY.lock();
    b.hhdm = hhdm;
    let usable = || entries.iter().filter(|e| e.type_ == memmap::MEMMAP_USABLE);
    let top = usable().map(|e| e.base + e.length).max().unwrap_or(0);
    let frames = (top / PAGE) as usize;
    let meta_bytes = ((frames * core::mem::size_of::<Meta>()) as u64 + PAGE - 1) & !(PAGE - 1);
    let Some(home) = usable().filter(|e| e.base >= 0x10_0000 && e.length > meta_bytes + 8 * 1024 * 1024).map(|e| (e.base + PAGE - 1) & !(PAGE - 1)).next() else {
        return false;
    };
    unsafe { core::ptr::write_bytes((hhdm + home) as *mut u8, 0, meta_bytes as usize) };
    b.meta = (hhdm + home) as *mut Meta;
    b.frames = frames;
    META.store(hhdm + home, Ordering::Relaxed);
    META_N.store(frames, Ordering::Relaxed);
    for (i, e) in usable().take(FREE_AT.len()).enumerate() {
        FREE_AT[i].0.store(e.base, Ordering::Relaxed);
        FREE_AT[i].1.store(e.base + e.length, Ordering::Relaxed);
    }
    for e in usable() {
        stats.total_usable += e.length;
        stats.regions += 1;
        // Il primo MiB resta libero da usi: vi abitano strutture del firmware.
        let mut p = ((e.base + PAGE - 1) & !(PAGE - 1)).max(0x10_0000);
        let end = (e.base + e.length) & !(PAGE - 1);
        if p <= home && home < end {
            p = home + meta_bytes;
        }
        while p < end {
            let mut o = MAX_ORDER.min((p / PAGE).trailing_zeros() as usize);
            while p + (PAGE << o) > end {
                o -= 1;
            }
            b.free(p, o);
            p += PAGE << o;
        }
    }
    TOTAL_PAGES.store(FREE_PAGES.load(Ordering::Relaxed), Ordering::Relaxed);
    true
}

pub fn free_pages() -> u64 {
    FREE_PAGES.load(Ordering::Relaxed)
}
pub fn total_pages() -> u64 {
    TOTAL_PAGES.load(Ordering::Relaxed)
}

/// Blocco contiguo di 2^order pagine (contenuto indefinito).
pub fn alloc_order(order: usize) -> Option<u64> {
    without_interrupts(|| {
        let mut b = BUDDY.lock();
        let p = b.alloc(order)?;
        b.m((p / PAGE) as usize).refs = AtomicU32::new(1);
        Some(p)
    })
}
pub fn free_order(p: u64, order: usize) {
    without_interrupts(|| BUDDY.lock().free(p, order));
}

/// Come `alloc_order`, ma sotto i 4 GiB: dove arrivano le schede.
pub fn alloc_order_low(order: usize) -> Option<u64> {
    without_interrupts(|| {
        let mut b = BUDDY.lock();
        for o in order..=MAX_ORDER {
            // I blocchi piccoli possono essere tantissimi: se tra i primi non c'e', si spezza uno grande.
            let mut left = if o == MAX_ORDER { usize::MAX } else { 1024 };
            let mut p = b.lists[o];
            while p != NIL && left > 0 && p + (PAGE << o) > 1 << 32 {
                p = b.link(p).next;
                left -= 1;
            }
            if p == NIL || left == 0 {
                continue;
            }
            b.unlink(p, o);
            for k in (order..o).rev() {
                b.push(p + (PAGE << k), k);
            }
            FREE_PAGES.fetch_sub(1 << order, Ordering::Relaxed);
            b.m((p / PAGE) as usize).refs = AtomicU32::new(1);
            return Some(p);
        }
        None
    })
}

/// Un blocco contiguo grande (multiplo di 8 MiB) sotto i 4 GiB, che non si restituisce piu'.
pub fn alloc_low(bytes: u64) -> Option<u64> {
    let block = PAGE << MAX_ORDER;
    let n = bytes.div_ceil(block) as usize;
    let mut l = alloc::vec::Vec::with_capacity(512);
    without_interrupts(|| {
        let mut b = BUDDY.lock();
        let mut p = b.lists[MAX_ORDER];
        while p != NIL && l.len() < 512 {
            if p + block <= 1 << 32 {
                l.push(p);
            }
            p = b.link(p).next;
        }
        l.sort_unstable();
        // I piu' alti: la memoria bassa serve anche ad altri.
        let i = (n - 1..l.len()).rev().find(|&i| l[i] - l[i + 1 - n] == block * (n as u64 - 1))?;
        let first = l[i + 1 - n];
        for k in 0..n as u64 {
            b.unlink(first + k * block, MAX_ORDER);
        }
        FREE_PAGES.fetch_sub((n as u64) << MAX_ORDER, Ordering::Relaxed);
        Some(first)
    })
}

/// Una pagina non azzerata, con un riferimento.
pub fn alloc_frame() -> Option<u64> {
    alloc_order(0)
}
pub fn alloc_zeroed() -> Option<u64> {
    let p = alloc_frame()?;
    unsafe { core::ptr::write_bytes(paging::phys_to_virt(p), 0, PAGE as usize) };
    Some(p)
}

fn refs(p: u64) -> Option<&'static AtomicU32> {
    let i = (p / PAGE) as usize;
    if i >= META_N.load(Ordering::Relaxed) {
        return None;
    }
    unsafe { Some(&(*(META.load(Ordering::Relaxed) as *const Meta).add(i)).refs) }
}
pub fn refcount(p: u64) -> u32 {
    refs(p).map(|r| r.load(Ordering::Acquire)).unwrap_or(2)
}
pub fn incref(p: u64) {
    if let Some(r) = refs(p) {
        r.fetch_add(1, Ordering::AcqRel);
    }
}
/// Toglie un riferimento; l'ultimo libera la pagina.
pub fn decref(p: u64) {
    if let Some(r) = refs(p) {
        let v = r.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(v > 0);
        if v == 1 {
            free_order(p, 0);
        }
    }
}

// ---------------- heap ----------------

const CLASSES: [usize; 12] = [16, 32, 48, 64, 96, 128, 192, 256, 512, 1024, 2048, 4096];
struct Slab {
    free: [usize; CLASSES.len()],
}
static SLAB: Mutex<Slab> = Mutex::new(Slab { free: [0; CLASSES.len()] });
static HEAP_USED: AtomicUsize = AtomicUsize::new(0);

pub struct KernelHeap;
#[global_allocator]
static HEAP: KernelHeap = KernelHeap;

fn class_of(l: &Layout) -> Option<usize> {
    let need = l.size().max(l.align());
    CLASSES.iter().position(|&c| c >= need && (l.align() <= 16 || c.is_power_of_two()))
}

const BIG: usize = 64 * 1024;

unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        HEAP_USED.fetch_add(l.size(), Ordering::Relaxed);
        if let Some(c) = class_of(&l) {
            return without_interrupts(|| {
                let mut s = SLAB.lock();
                if s.free[c] == 0 {
                    // Una nuova lastra: 4 pagine divise in pezzi uguali.
                    let Some(p) = alloc_order(2) else { return core::ptr::null_mut() };
                    let base = paging::phys_to_virt(p) as usize;
                    let n = 4 * 4096 / CLASSES[c];
                    for i in (0..n).rev() {
                        let q = base + i * CLASSES[c];
                        unsafe { *(q as *mut usize) = s.free[c] };
                        s.free[c] = q;
                    }
                }
                let q = s.free[c];
                s.free[c] = unsafe { *(q as *const usize) };
                q as *mut u8
            });
        }
        if l.size() <= BIG {
            let order = l.size().div_ceil(4096).next_power_of_two().trailing_zeros() as usize;
            return alloc_order(order).map(paging::phys_to_virt).unwrap_or(core::ptr::null_mut());
        }
        paging::vmalloc(l.size()).unwrap_or(0) as *mut u8
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        HEAP_USED.fetch_sub(l.size(), Ordering::Relaxed);
        if let Some(c) = class_of(&l) {
            without_interrupts(|| {
                let mut s = SLAB.lock();
                unsafe { *(p as *mut usize) = s.free[c] };
                s.free[c] = p as usize;
            });
        } else if l.size() <= BIG {
            let order = l.size().div_ceil(4096).next_power_of_two().trailing_zeros() as usize;
            free_order(p as u64 - paging::hhdm(), order);
        } else {
            paging::vfree(p as u64, l.size());
        }
    }
}

pub fn heap_used() -> usize {
    HEAP_USED.load(Ordering::Relaxed)
}
pub fn heap_free() -> usize {
    (free_pages() * PAGE) as usize
}
