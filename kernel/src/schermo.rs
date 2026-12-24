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
            if svga(p, 2) as usize != w || svga(p, 3) as usize != h || pitch < w * 4 {
                return None;
            }
            Some(Mode { base: crate::paging::map_video(fb + off, (pitch * h) as u64)? as *mut u8, w, h, pitch })
        }
    }
}
