//! Memoria: lettura della mappa di Limine, allocatore di frame fisici e heap del kernel.

use limine::memmap::{self, Entry};
use linked_list_allocator::LockedHeap;
use spin::Mutex;

pub const PAGE: u64 = 4096;
const HEAP_MAX: u64 = 64 * 1024 * 1024;
const HEAP_MIN: u64 = 4 * 1024 * 1024;

#[global_allocator]
static HEAP: LockedHeap = LockedHeap::empty();

pub struct Stats {
    pub total_usable: u64,
    pub heap_phys: u64,
    pub heap_size: u64,
    pub regions: usize,
}

pub static STATS: Mutex<Stats> = Mutex::new(Stats { total_usable: 0, heap_phys: 0, heap_size: 0, regions: 0 });

/// Allocatore di frame a "bump" su una lista di regioni libere (Fase 0: niente free).
pub struct FrameAllocator {
    regions: [(u64, u64); 64],
    count: usize,
    idx: usize,
    next: u64,
    pub allocated: u64,
}

pub static FRAMES: Mutex<FrameAllocator> =
    Mutex::new(FrameAllocator { regions: [(0, 0); 64], count: 0, idx: 0, next: 0, allocated: 0 });

impl FrameAllocator {
    pub fn alloc(&mut self) -> Option<u64> {
        while self.idx < self.count {
            let (base, end) = self.regions[self.idx];
            if self.next < base {
                self.next = base;
            }
            if self.next + PAGE <= end {
                let f = self.next;
                self.next += PAGE;
                self.allocated += 1;
                return Some(f);
            }
            self.idx += 1;
        }
        None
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

/// Inizializza heap e allocatore di frame. Restituisce false se la RAM non basta.
pub fn init(entries: &[&Entry], hhdm: u64) -> bool {
    let mut stats = STATS.lock();
    let mut frames = FRAMES.lock();
    let mut heap_done = false;
    // L'heap prende meta' della regione libera piu' grande sopra 1 MiB (da 4 a 64 MiB).
    let biggest = entries
        .iter()
        .filter(|e| e.type_ == memmap::MEMMAP_USABLE && e.base >= 0x10_0000)
        .map(|e| e.length)
        .max()
        .unwrap_or(0);
    let heap_size = ((biggest / 2).min(HEAP_MAX) & !(PAGE - 1)).max(HEAP_MIN);

    for e in entries.iter().filter(|e| e.type_ == memmap::MEMMAP_USABLE) {
        stats.total_usable += e.length;
        stats.regions += 1;
        let mut base = (e.base + PAGE - 1) & !(PAGE - 1);
        let end = (e.base + e.length) & !(PAGE - 1);
        // Il primo blocco abbastanza grande (sopra 1 MiB) diventa l'heap del kernel.
        if !heap_done && base >= 0x10_0000 && end - base >= heap_size {
            unsafe { HEAP.lock().init((hhdm + base) as *mut u8, heap_size as usize) };
            stats.heap_phys = base;
            stats.heap_size = heap_size;
            base += heap_size;
            heap_done = true;
        }
        if end > base && frames.count < frames.regions.len() {
            let i = frames.count;
            frames.regions[i] = (base, end);
            frames.count += 1;
        }
    }
    heap_done
}

pub fn heap_free() -> usize {
    x86_64::instructions::interrupts::without_interrupts(|| HEAP.lock().free())
}
