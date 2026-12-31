//! Cambio della dimensione dello schermo a sistema avviato, sulle schede video delle macchine
//! virtuali: i registri "dispi" di Bochs (VirtualBox, QEMU, Proxmox) e SVGA II di VMware.

use crate::pci;
use core::sync::atomic::Ordering;
use spin::Mutex;
use x86_64::instructions::port::Port;

#[derive(Clone, Copy)]
enum Card {
    Dispi,
    /// Porta di VMware SVGA II e indirizzo della memoria video.
    Svga(u16, u64),
}

pub struct Mode {
    pub base: *mut u8,
    pub w: usize,
    pub h: usize,
    pub pitch: usize,
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);
/// Indirizzo fisico dell'immagine data dal caricatore.
static PHYS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn dispi(i: u16) -> u16 {
    unsafe {
        Port::<u16>::new(0x1CE).write(i);
        Port::<u16>::new(0x1CF).read()
    }
}
fn set_dispi(i: u16, v: u16) {
    unsafe {
        Port::<u16>::new(0x1CE).write(i);
        Port::<u16>::new(0x1CF).write(v);
    }
}
fn svga(p: u16, i: u32) -> u32 {
    unsafe {
        Port::<u32>::new(p).write(i);
        Port::<u32>::new(p + 1).read()
    }
}
fn set_svga(p: u16, i: u32, v: u32) {
    unsafe {
        Port::<u32>::new(p).write(i);
        Port::<u32>::new(p + 1).write(v);
    }
}

// ---------------- VMware: dire alla scheda che cosa e' cambiato ----------------
//
// Senza questo VMware deve scoprire da solo ogni scrittura nella memoria video, sorvegliandone
// le pagine: con un server ESXi carico lo schermo va a scatti e frena tutta la macchina.

/// Coda dei comandi della scheda: porta, indirizzo e misura.
#[derive(Clone, Copy)]
struct Fifo {
    port: u16,
    at: u64,
    size: u32,
}
static FIFO: Mutex<Option<Fifo>> = Mutex::new(None);
const FIFO_MIN: u32 = 4096;

fn fifo_open(p: u16) {
    let Some(d) = pci::scan().into_iter().find(|d| (d.vendor, d.device) == (0x15AD, 0x0405)) else { return };
    let size = svga(p, 19).min(2 << 20) & !4095;
    let phys = pci::bar_mem(&d, 2).filter(|_| size >= 4 * FIFO_MIN);
    let Some(at) = phys.and_then(|a| crate::paging::map_mmio(a, size as u64)) else { return };
    let f = Fifo { port: p, at: at as u64, size };
    set_svga(p, 20, 0);
    for (i, v) in [FIFO_MIN, size, FIFO_MIN, FIFO_MIN].into_iter().enumerate() {
        f.put(i as u32 * 4, v);
    }
    set_svga(p, 20, 1);
    // La sorveglianza delle scritture si spegne solo se la scheda lo permette.
    if svga(p, 17) & 1 << 21 != 0 {
        set_svga(p, 45, 0);
    }
    crate::serial_log(format_args!("[schermo] VMware SVGA: aggiornamenti a rettangoli"));
    *FIFO.lock() = Some(f);
}

impl Fifo {
    fn put(&self, o: u32, v: u32) {
        unsafe { core::ptr::write_volatile((self.at + o as u64) as *mut u32, v) }
    }
    fn get(&self, o: u32) -> u32 {
        unsafe { core::ptr::read_volatile((self.at + o as u64) as *const u32) }
    }
    /// "Il rettangolo e' cambiato". Se la coda e' piena si salta: la scheda ha gia' da fare e
    /// `false` dice di riprovare con tutto lo schermo.
    fn update(&self, r: [u32; 4]) -> bool {
        let (mut next, stop) = (self.get(8), self.get(12));
        if next < FIFO_MIN || next >= self.size || stop < FIFO_MIN || stop >= self.size {
            return false;
        }
        let used = if next >= stop { next - stop } else { self.size - FIFO_MIN - (stop - next) };
        if self.size - FIFO_MIN - used <= 32 {
            set_svga(self.port, 21, 1);
            return false;
        }
        for v in [1, r[0], r[1], r[2], r[3]] {
            self.put(next, v);
            next = if next + 4 >= self.size { FIFO_MIN } else { next + 4 };
        }
        core::sync::atomic::fence(Ordering::SeqCst);
        self.put(8, next);
        // Una scheda gia' al lavoro legge la coda da se'; a riposo va chiamata.
        set_svga(self.port, 21, 1);
        true
    }
}

/// Un pezzo dello schermo e' stato ridisegnato: angoli (x0, y0) e (x1, y1).
pub fn changed(r: (i32, i32, i32, i32), w: usize, h: usize) {
    static LOST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    let g = FIFO.lock();
    let Some(f) = g.as_ref() else { return };
    let r = if LOST.load(Ordering::Relaxed) { (0, 0, w as i32, h as i32) } else { r };
    if r.2 > r.0 && r.3 > r.1 {
        LOST.store(!f.update([r.0 as u32, r.1 as u32, (r.2 - r.0) as u32, (r.3 - r.1) as u32]), Ordering::Relaxed);
    }
}

/// Il desktop comincia a disegnare: da qui in poi passa tutto da `changed`.
pub fn desktop() {
    if let Some(Card::Svga(p, _)) = *CARD.lock() {
        if svga(p, 1) & 1 != 0 {
            fifo_open(p);
        }
    }
}

/// Errore grave: si torna a scrivere sullo schermo senza avvisare.
pub fn emergency() {
    unsafe { FIFO.force_unlock() };
    if let Some(f) = FIFO.lock().take() {
        set_svga(f.port, 45, 1);
        set_svga(f.port, 20, 0);
    }
}

/// Riconosce la scheda. `w` e `h`: la dimensione di adesso, che la scheda deve confermare.
pub fn init(base: *mut u8, w: usize, h: usize) {
    PHYS.store((base as u64).wrapping_sub(crate::paging::phys_to_virt(0) as u64), Ordering::Relaxed);
    let mut card = None;
    for d in pci::scan() {
        match (d.vendor, d.device) {
            (0x1234, 0x1111) | (0x80EE, 0xBEEF) | (0x1AF4, 0x1050) | (0x1B36, 0x0100) | (0x15AD, 0x0405) => {}
            _ => continue,
        }
        // VMware vero, e VirtualBox quando il firmware ha gia' acceso SVGA II.
        if d.vendor == 0x15AD {
            let p = (pci::read32(&d, 0x10) & 0xFFFC) as u16;
            pci::write32(&d, 4, pci::read32(&d, 4) & 0xFFFF | 3);
            set_svga(p, 0, 0x9000_0002);
            if svga(p, 0) == 0x9000_0002 && (dispi(0) & 0xFFF0 != 0xB0C0 || svga(p, 1) & 1 != 0) {
                card = pci::bar_mem(&d, 1).map(|fb| Card::Svga(p, fb));
                break;
            }
        }
        if dispi(0) & 0xFFF0 == 0xB0C0 && (dispi(1) as usize, dispi(2) as usize) == (w, h) {
            card = Some(Card::Dispi);
        }
        break;
    }
    *CARD.lock() = card;
}

pub fn can_change() -> bool {
    CARD.lock().is_some()
}

/// La dimensione possibile piu' vicina (le schede vogliono larghezze multiple di 8).
pub fn fit(w: usize, h: usize) -> (usize, usize) {
    ((w & !7).clamp(800, 3840), h.clamp(600, 2400))
}

/// Cambia dimensione. Se la scheda rifiuta resta tutto com'era.
pub fn set(w: usize, h: usize) -> Option<Mode> {
    let (w, h) = fit(w, h);
    match (*CARD.lock())? {
        Card::Dispi => {
            let (ow, oh) = (dispi(1), dispi(2));
            let put = |w: u16, h: u16| {
                set_dispi(4, 0);
                set_dispi(1, w);
                set_dispi(2, h);
                set_dispi(3, 32);
                set_dispi(4, 0x41);
                dispi(4) & 1 != 0 && (dispi(1), dispi(2)) == (w, h)
            };
            if !put(w as u16, h as u16) {
                put(ow, oh);
                return None;
            }
            set_dispi(8, 0);
            set_dispi(9, 0);
            let phys = PHYS.load(Ordering::Relaxed);
            Some(Mode { base: crate::paging::map_video(phys, (w * h * 4) as u64)? as *mut u8, w, h, pitch: w * 4 })
        }
        Card::Svga(p, fb) => {
            if w > svga(p, 4) as usize || h > svga(p, 5) as usize || (w * h * 4) as u32 > svga(p, 15) {
                return None;
            }
            set_svga(p, 2, w as u32);
            set_svga(p, 3, h as u32);
            set_svga(p, 7, 32);
            set_svga(p, 1, 1);
            set_svga(p, 45, 1);
            let (pitch, off) = (svga(p, 12) as usize, svga(p, 14) as u64);
            if FIFO.lock().is_some() || svga(p, 1) & 1 != 0 {
                fifo_open(p);
            }
            if svga(p, 2) as usize != w || svga(p, 3) as usize != h || pitch < w * 4 {
                return None;
            }
            Some(Mode { base: crate::paging::map_video(fb + off, (pitch * h) as u64)? as *mut u8, w, h, pitch })
        }
    }
}
