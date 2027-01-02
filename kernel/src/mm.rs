//! Memoria dei processi: aree virtuali, paginazione su richiesta, copia alla scrittura,
//! mappature di file. Tutto e' protetto dal blocco del kernel.

use crate::fs::Node;
use crate::memory;
use crate::paging::{self, ADDR, DEV, DIRTY, NX, P, U, W, pte};
use crate::smp::{self, Bkl};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const PROT_EXEC: u32 = 4;
pub const USER_TOP: u64 = 0x0000_7fff_ffff_f000;
pub const MMAP_TOP: u64 = 0x0000_7fff_f000_0000;
/// Cima dello stack dei programmi Linux a 32 bit.
pub const STACK32: u64 = 0xFFFF_0000;
pub const MIN_ADDR: u64 = 0x1000;

#[derive(Clone)]
pub struct Vma {
    pub end: u64,
    pub prot: u32,
    pub shared: bool,
    pub node: Option<(Arc<Node>, u64)>,
    pub grows: bool,
}

pub struct Mm {
    pub pml4: u64,
    pub vmas: BTreeMap<u64, Vma>,
    pub brk_start: u64,
    pub brk: u64,
    pub stack_top: u64,
    pub rss: u64,
    pub arg: (u64, u64),
    pub env: (u64, u64),
    pub auxv: Vec<u8>,
    /// Programma Linux a 32 bit: tutto sta sotto i 4 GiB.
    pub i386: bool,
}

pub type MmRef = Arc<Bkl<Mm>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Ok,
    NoMap,
    Access,
    Bus,
    Oom,
}

fn flags_for(prot: u32, writable_now: bool) -> u64 {
    let mut f = P | U;
    if prot & PROT_WRITE != 0 && writable_now {
        f |= W;
    }
    if prot & PROT_EXEC == 0 {
        f |= NX;
    }
    f
}

impl Drop for Mm {
    fn drop(&mut self) {
        let all: Vec<(u64, u64)> = self.vmas.iter().map(|(s, v)| (*s, v.end)).collect();
        for (s, e) in all {
            self.zap(s, e, false);
        }
        paging::free_space(self.pml4);
    }
}

impl Mm {
    pub fn new() -> Option<MmRef> {
        Some(Arc::new(Bkl::new(Mm {
            pml4: paging::new_space()?,
            vmas: BTreeMap::new(),
            brk_start: 0,
            brk: 0,
            stack_top: 0,
            rss: 0,
            arg: (0, 0),
            env: (0, 0),
            auxv: Vec::new(),
            i386: false,
        })))
    }

    pub fn find(&self, a: u64) -> Option<(u64, &Vma)> {
        let (s, v) = self.vmas.range(..=a).next_back()?;
        if a < v.end { Some((*s, v)) } else { None }
    }

    /// Toglie le pagine da [s, e) e ne rilascia i riferimenti.
    fn zap(&mut self, s: u64, e: u64, flush: bool) {
        let mut freed: Vec<u64> = Vec::new();
        let mut any = false;
        let mut a = s;
        while a < e {
            // Salta intere tabelle vuote.
            match pte(self.pml4, a, false, true) {
                None => {
                    a = (a & !0x1F_FFFF) + 0x20_0000;
                    continue;
                }
                Some(p) => {
                    if *p & P != 0 || *p & ADDR != 0 {
                        let v = *p;
                        *p = 0;
                        any = true;
                        if v & DEV == 0 {
                            self.rss = self.rss.saturating_sub(1);
                            if flush { freed.push(v & ADDR) } else { memory::decref(v & ADDR) }
                        }
                    }
                }
            }
            a += 4096;
            if freed.len() >= 4096 {
                self.flush_all();
                freed.drain(..).for_each(memory::decref);
            }
        }
        if flush && any {
            self.flush_all();
            freed.drain(..).for_each(memory::decref);
        }
    }

    pub fn flush_all(&self) {
        if paging::read_cr3() & ADDR == self.pml4 {
            paging::write_cr3(self.pml4);
        }
        smp::shootdown(self.pml4);
    }
    fn flush_one(&self, a: u64) {
        if paging::read_cr3() & ADDR == self.pml4 {
            paging::invlpg(a);
        }
        smp::shootdown(self.pml4);
    }

    /// Divide un'area in modo che `a` sia un confine.
    fn split(&mut self, a: u64) {
        let Some((s, v)) = self.find(a) else { return };
        if s == a {
            return;
        }
        let mut hi = v.clone();
        if let Some((_, off)) = hi.node.as_mut() {
            *off += a - s;
        }
        self.vmas.get_mut(&s).unwrap().end = a;
        self.vmas.insert(a, hi);
    }

    pub fn unmap(&mut self, s: u64, e: u64) {
        self.split(s);
        self.split(e);
        let keys: Vec<u64> = self.vmas.range(s..e).map(|x| *x.0).collect();
        for k in keys {
            let v = self.vmas.remove(&k).unwrap();
            self.zap(k, v.end, true);
        }
    }

    fn try_merge(&mut self, s: u64) {
        let Some(v) = self.vmas.get(&s) else { return };
        let same = |a: &Vma, alen: u64, b: &Vma| {
            a.prot == b.prot && a.shared == b.shared && a.grows == b.grows
                && match (&a.node, &b.node) {
                    (None, None) => true,
                    (Some((n, o)), Some((m, p))) => Arc::ptr_eq(n, m) && *o + alen == *p,
                    _ => false,
                }
        };
        let end = v.end;
        if let Some(n) = self.vmas.get(&end) {
            if same(v, end - s, n) {
                let ne = n.end;
                self.vmas.remove(&end);
                self.vmas.get_mut(&s).unwrap().end = ne;
            }
        }
        if let Some((ps, pv)) = self.vmas.range(..s).next_back() {
            let ps = *ps;
            if pv.end == s && same(pv, s - ps, &self.vmas[&s]) {
                let e = self.vmas.remove(&s).unwrap().end;
                self.vmas.get_mut(&ps).unwrap().end = e;
            }
        }
    }

    pub fn protect(&mut self, s: u64, e: u64, prot: u32) -> bool {
        // Tutto l'intervallo deve essere mappato.
        let mut a = s;
        while a < e {
            match self.find(a) {
                Some((_, v)) => a = v.end,
                None => return false,
            }
        }
        self.split(s);
        self.split(e);
        let keys: Vec<u64> = self.vmas.range(s..e).map(|x| *x.0).collect();
        let mut changed = false;
        for k in &keys {
            let v = self.vmas.get_mut(k).unwrap();
            if v.prot == prot {
                continue;
            }
            v.prot = prot;
            let end = v.end;
            let mut a = *k;
            while a < end {
                let Some(p) = pte(self.pml4, a, false, true) else {
                    a = (a & !0x1F_FFFF) + 0x20_0000;
                    continue;
                };
                if *p & ADDR != 0 {
                    let keep = *p & (ADDR | DEV | DIRTY);
                    // La scrittura torna con un page fault, che decide se copiare la pagina.
                    let new = if prot == 0 { keep } else { keep | flags_for(prot, *p & DEV != 0) };
                    if new != *p {
                        *p = new;
                        paging::fix(p);
                        changed = true;
                    }
                }
                a += 4096;
            }
        }
        for k in keys {
            self.try_merge(k);
        }
        if changed {
            self.flush_all();
        }
        true
    }

    /// Cerca un buco libero di `len` byte, dall'alto verso il basso.
    /// Fin dove si mettono le mappe scelte dal sistema.
    pub fn top(&self) -> u64 {
        // Sotto lo stack restano gli 8 MiB in cui puo' crescere.
        if self.i386 { STACK32 - (9 << 20) } else { MMAP_TOP }
    }

    pub fn find_hole(&self, len: u64, top: u64, align: u64) -> Option<u64> {
        let mut hi = top;
        for (s, v) in self.vmas.range(..top).rev() {
            if v.end <= hi {
                let cand = hi.checked_sub(len)? & !(align - 1);
                if cand >= v.end {
                    return Some(cand);
                }
            }
            hi = hi.min(*s);
        }
        let cand = hi.checked_sub(len)? & !(align - 1);
        if cand >= 0x1_0000 { Some(cand) } else { None }
    }

    pub fn insert(&mut self, s: u64, v: Vma) {
        self.vmas.insert(s, v);
        self.try_merge(s);
    }

    /// Risolve un accesso a `a`. `write`/`exec` descrivono l'accesso.
    pub fn fault(&mut self, a: u64, write: bool, exec: bool) -> Fault {
        let page = a & !0xFFF;
        let (start, vma) = match self.find(page) {
            Some((s, v)) => (s, v.clone()),
            None => {
                // Pila che cresce verso il basso.
                let Some((s, v)) = self.vmas.range(page..).next().map(|(s, v)| (*s, v.clone())) else { return Fault::NoMap };
                if !v.grows || s - page > 8 * 1024 * 1024 || self.stack_top.saturating_sub(page) > 8 * 1024 * 1024 {
                    return Fault::NoMap;
                }
                if self.vmas.range(..s).next_back().map(|x| x.1.end + 65536 > page).unwrap_or(false) {
                    return Fault::NoMap;
                }
                self.vmas.remove(&s);
                self.vmas.insert(page, v.clone());
                (page, v)
            }
        };
        if vma.prot == 0 || write && vma.prot & PROT_WRITE == 0 || exec && vma.prot & PROT_EXEC == 0 {
            return Fault::Access;
        }
        let Some(e) = pte(self.pml4, page, true, true) else { return Fault::Oom };
        if *e & ADDR != 0 {
            let old = *e & ADDR;
            if *e & P == 0 {
                // Era PROT_NONE: la pagina c'e' ancora.
                *e = old | *e & (DEV | DIRTY) | flags_for(vma.prot, false);
                paging::fix(e);
                if !write {
                    return Fault::Ok;
                }
            }
            if !write || *e & W != 0 {
                *e = *e & !NX | flags_for(vma.prot, false) & NX;
                paging::fix(e);
                if paging::read_cr3() & ADDR == self.pml4 {
                    paging::invlpg(page);
                }
                return Fault::Ok; // un altro core l'ha gia' risolto
            }
            if vma.shared || *e & DEV != 0 {
                *e |= W | DIRTY;
                paging::fix(e);
                if let Some((n, off)) = &vma.node {
                    n.mark_dirty((off + page - start) >> 12);
                }
                if paging::read_cr3() & ADDR == self.pml4 {
                    paging::invlpg(page);
                }
                return Fault::Ok;
            }
            if memory::refcount(old) == 1 {
                *e |= W | DIRTY;
                paging::fix(e);
                if paging::read_cr3() & ADDR == self.pml4 {
                    paging::invlpg(page);
                }
                return Fault::Ok;
            }
            let Some(new) = alloc_user(false) else { return Fault::Oom };
            unsafe { core::ptr::copy_nonoverlapping(paging::phys_to_virt(old), paging::phys_to_virt(new), 4096) };
            *e = new | flags_for(vma.prot, true) | DIRTY;
            paging::fix(e);
            self.flush_one(page);
            memory::decref(old);
            return Fault::Ok;
        }
        match &vma.node {
            None => {
                let Some(new) = alloc_user(true) else { return Fault::Oom };
                *e = new | flags_for(vma.prot, true);
                paging::fix(e);
                self.rss += 1;
            }
            Some((node, off)) => {
                if let Some(dev) = node.device_page(off + page - start) {
                    *e = dev | flags_for(vma.prot, true) | DEV;
                    paging::fix(e);
                    return Fault::Ok;
                }
                let idx = (off + page - start) >> 12;
                let Some(f) = node.page(idx, true) else { return if (idx << 12) >= node.size() { Fault::Bus } else { Fault::Oom } };
                if write && !vma.shared {
                    let Some(new) = alloc_user(false) else { return Fault::Oom };
                    unsafe { core::ptr::copy_nonoverlapping(paging::phys_to_virt(f), paging::phys_to_virt(new), 4096) };
                    *e = new | flags_for(vma.prot, true) | DIRTY;
                    paging::fix(e);
                    self.rss += 1;
                    return Fault::Ok;
                }
                memory::incref(f);
                *e = f | flags_for(vma.prot, write && vma.shared);
                paging::fix(e);
                self.rss += 1;
                if write {
                    node.mark_dirty(idx);
                    return Fault::Ok;
                }
                // Mappa anche le pagine vicine gia' in memoria: evita molti fault.
                let lo = start.max(page & !0xFFFF);
                let hi = vma.end.min((page & !0xFFFF) + 0x10000);
                let mut b = lo;
                while b < hi {
                    if b != page {
                        if let (Some(q), Some(f)) = (pte(self.pml4, b, true, true), node.cached((off + b - start) >> 12)) {
                            if *q == 0 {
                                memory::incref(f);
                                *q = f | flags_for(vma.prot, false);
                                paging::fix(q);
                                self.rss += 1;
                            }
                        }
                    }
                    b += 4096;
                }
            }
        }
        Fault::Ok
    }

    /// Copia per fork: le pagine private diventano condivise in sola lettura.
    pub fn fork(&mut self) -> Option<MmRef> {
        let new = Mm::new()?;
        let n = new.g();
        n.vmas = self.vmas.clone();
        (n.brk_start, n.brk, n.stack_top, n.arg, n.env) = (self.brk_start, self.brk, self.stack_top, self.arg, self.env);
        n.auxv = self.auxv.clone();
        n.i386 = self.i386;
        for (s, v) in &self.vmas {
            let mut a = *s;
            while a < v.end {
                let Some(p) = pte(self.pml4, a, false, true) else {
                    a = (a & !0x1F_FFFF) + 0x20_0000;
                    continue;
                };
                if *p & ADDR != 0 {
                    // Le mappature condivise di file si ricaricano da sole.
                    if v.shared && v.node.is_some() {
                        a += 4096;
                        continue;
                    }
                    if *p & DEV == 0 {
                        *p &= !W;
                        paging::fix(p);
                        memory::incref(*p & ADDR);
                        n.rss += 1;
                    }
                    *pte(n.pml4, a, true, true)? = *p;
                }
                a += 4096;
            }
        }
        self.flush_all();
        Some(new)
    }

    /// Sposta le pagine (mremap).
    pub fn move_pages(&mut self, from: u64, to: u64, len: u64) {
        let mut o = 0;
        while o < len {
            if let Some(p) = pte(self.pml4, from + o, false, true) {
                let v = *p;
                if v & ADDR != 0 {
                    if let Some(q) = pte(self.pml4, to + o, true, true) {
                        *p = 0;
                        *q = v;
                        paging::fix(q);
                    }
                }
            }
            o += 4096;
        }
        self.flush_all();
    }

    /// madvise(DONTNEED): scarta le pagine private.
    pub fn discard(&mut self, s: u64, e: u64) {
        self.zap(s, e, true);
    }

    pub fn total(&self) -> u64 {
        self.vmas.iter().map(|(s, v)| v.end - s).sum()
    }
}

/// Pagina per un processo; se la memoria scarseggia libera prima la cache dei file.
pub fn alloc_user(zero: bool) -> Option<u64> {
    if memory::free_pages() < 4096 {
        crate::fs::shrink_cache(8192);
        if memory::free_pages() < 512 {
            return None;
        }
    }
    if zero { memory::alloc_zeroed() } else { memory::alloc_frame() }
}

// ---------------- accesso alla memoria utente ----------------

#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".global osu_copy", ".global osu_copy_end", ".global osu_copy_fix",
    "osu_copy:",
    "1:", "cmp x2, #8", "b.lo 3f", "ldr x3, [x1], #8", "str x3, [x0], #8", "sub x2, x2, #8", "b 1b",
    "3:", "cbz x2, 2f", "ldrb w3, [x1], #1", "strb w3, [x0], #1", "sub x2, x2, #1", "b 3b",
    "2:", "osu_copy_end:", "mov w0, #0", "ret",
    "osu_copy_fix:", "mov w0, #1", "ret",
);
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".global osu_copy", ".global osu_copy_end", ".global osu_copy_fix",
    "osu_copy:", "mov rcx, rdx", "rep movsb", "osu_copy_end:", "xor eax, eax", "ret",
    "osu_copy_fix:", "mov eax, 1", "ret",
);
unsafe extern "C" {
    fn osu_copy(dst: *mut u8, src: *const u8, n: usize) -> u32;
    static osu_copy_end: u8;
    static osu_copy_fix: u8;
}

/// Se `rip` e' dentro la copia da/verso la memoria utente, restituisce dove riprendere.
pub fn fixup(rip: u64) -> Option<u64> {
    let s = osu_copy as *const () as u64;
    let e = &raw const osu_copy_end as u64;
    if rip >= s && rip < e { Some(&raw const osu_copy_fix as u64) } else { None }
}

pub fn user_ok(a: u64, n: usize) -> bool {
    a.checked_add(n as u64).map(|e| e <= USER_TOP + 0x1000).unwrap_or(false)
}
pub fn copy_in(dst: &mut [u8], a: u64) -> Result<(), i32> {
    if !user_ok(a, dst.len()) || unsafe { osu_copy(dst.as_mut_ptr(), a as *const u8, dst.len()) } != 0 {
        return Err(crate::errno::EFAULT);
    }
    Ok(())
}
pub fn copy_out(a: u64, src: &[u8]) -> Result<(), i32> {
    if !user_ok(a, src.len()) || unsafe { osu_copy(a as *mut u8, src.as_ptr(), src.len()) } != 0 {
        return Err(crate::errno::EFAULT);
    }
    Ok(())
}
pub fn get<T: Copy>(a: u64) -> Result<T, i32> {
    let mut v = core::mem::MaybeUninit::<T>::zeroed();
    copy_in(unsafe { core::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, size_of::<T>()) }, a)?;
    Ok(unsafe { v.assume_init() })
}
pub fn put<T: Copy>(a: u64, v: T) -> Result<(), i32> {
    copy_out(a, unsafe { core::slice::from_raw_parts(&v as *const T as *const u8, size_of::<T>()) })
}
pub fn read_vec(a: u64, n: usize) -> Result<Vec<u8>, i32> {
    if n > 256 << 20 {
        return Err(crate::errno::EINVAL);
    }
    let mut v = alloc::vec![0u8; n];
    copy_in(&mut v, a)?;
    Ok(v)
}
/// Stringa terminata da zero (al massimo `max` byte).
pub fn read_cstr(mut a: u64, max: usize) -> Result<Vec<u8>, i32> {
    let mut out = Vec::new();
    let mut buf = [0u8; 256];
    while out.len() < max {
        let n = (256 - (a as usize & 255)).min(max - out.len());
        copy_in(&mut buf[..n], a)?;
        if let Some(i) = buf[..n].iter().position(|&b| b == 0) {
            out.extend_from_slice(&buf[..i]);
            return Ok(out);
        }
        out.extend_from_slice(&buf[..n]);
        a += n as u64;
    }
    Err(crate::errno::ENAMETOOLONG)
}
