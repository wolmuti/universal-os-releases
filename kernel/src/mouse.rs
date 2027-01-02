//! Driver del mouse PS/2 (IRQ 12): funziona in QEMU, VirtualBox e VMware.

use core::sync::atomic::{AtomicU16, AtomicU64, AtomicUsize, Ordering};
use x86_64::instructions::port::Port;

const QLEN: usize = 256;
static QUEUE: [AtomicU16; QLEN] = [const { AtomicU16::new(0) }; QLEN];
/// Segno sul byte arrivato dopo una pausa.
const PAUSE: u16 = 0x100;
static ARRIVED: AtomicU64 = AtomicU64::new(0);
static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);
/// 4 se il mouse ha la rotellina (protocollo IntelliMouse), altrimenti 3.
static PACKET: AtomicUsize = AtomicUsize::new(3);

fn wait_write() {
    let mut s = Port::<u8>::new(0x64);
    for _ in 0..100_000 {
        if unsafe { s.read() } & 0x02 == 0 {
            return;
        }
    }
}

fn wait_read() -> bool {
    let mut s = Port::<u8>::new(0x64);
    for _ in 0..100_000 {
        if unsafe { s.read() } & 0x01 != 0 {
            return true;
        }
    }
    false
}

fn cmd(c: u8) {
    wait_write();
    unsafe { Port::<u8>::new(0x64).write(c) };
}

fn data_write(v: u8) {
    wait_write();
    unsafe { Port::<u8>::new(0x60).write(v) };
}

fn data_read() -> Option<u8> {
    if wait_read() { Some(unsafe { Port::<u8>::new(0x60).read() }) } else { None }
}

fn mouse_write(v: u8) -> bool {
    cmd(0xD4);
    data_write(v);
    data_read() == Some(0xFA)
}

/// Attiva la porta ausiliaria del controller PS/2 e il mouse. Da chiamare con gli interrupt spenti.
pub fn init() -> bool {
    // Nei PC senza porte PS/2 (e nei Mac) qui non risponde nessuno.
    if unsafe { Port::<u8>::new(0x64).read() } == 0xFF {
        return false;
    }
    cmd(0xA8); // abilita la porta del mouse
    // Un tasto premuto durante l'avvio (per esempio alla domanda della password del disco) lascia qui un
    // byte che sembrerebbe la risposta: la tastiera resterebbe muta o con i tasti scambiati.
    for _ in 0..32 {
        if unsafe { Port::<u8>::new(0x64).read() } & 1 == 0 {
            break;
        }
        let _ = unsafe { Port::<u8>::new(0x60).read() };
    }
    cmd(0x20); // leggi il byte di configurazione
    let mut config = data_read().unwrap_or(0x47);
    config |= 0x02 | 0x01 | 0x40; // IRQ 12 e IRQ 1 attivi, tasti tradotti nel primo insieme di codici
    config &= !0x10; // clock della tastiera attivo
    config &= !0x20; // clock del mouse attivo
    cmd(0x60);
    data_write(config);
    let mut ok = mouse_write(0xF6); // valori predefiniti
    // Sequenza "magica" 200/100/80 per attivare la rotellina.
    for rate in [200u8, 100, 80] {
        ok &= mouse_write(0xF3) && mouse_write(rate);
    }
    if mouse_write(0xF2) && data_read() == Some(3) {
        PACKET.store(4, Ordering::Relaxed);
    }
    ok &= mouse_write(0xF4); // invio dati
    // In una macchina virtuale il rilascio di un tasto puo' arrivare tardi: la tastiera aspetta 750 ms
    // prima di ripetere, poi circa 20 volte al secondo.
    if crate::smp::is_virtual() {
        for v in [0xF3, 0x44] {
            data_write(v);
            data_read();
        }
    }
    // Svuota eventuali byte rimasti.
    for _ in 0..256 {
        if unsafe { Port::<u8>::new(0x64).read() } & 0x01 == 0 {
            break;
        }
        unsafe { Port::<u8>::new(0x60).read() };
    }
    ok
}

/// Chiamato dall'interrupt: accoda un byte.
pub fn push(b: u8) {
    let h = HEAD.load(Ordering::Acquire);
    let next = (h + 1) % QLEN;
    if next != TAIL.load(Ordering::Acquire) {
        let now = crate::interrupts::uptime_ms();
        let late = now > ARRIVED.swap(now, Ordering::Relaxed) + 200;
        QUEUE[h].store(b as u16 | if late { PAUSE } else { 0 }, Ordering::Relaxed);
        HEAD.store(next, Ordering::Release);
    }
}

fn pop() -> Option<u16> {
    let t = TAIL.load(Ordering::Acquire);
    if t == HEAD.load(Ordering::Acquire) {
        return None;
    }
    let v = QUEUE[t].load(Ordering::Relaxed);
    TAIL.store((t + 1) % QLEN, Ordering::Release);
    Some(v)
}

pub struct Event {
    pub dx: i32,
    pub dy: i32,
    pub left: bool,
    pub right: bool,
    pub middle: bool,
    /// Rotellina: positivo = verso il basso.
    pub wheel: i32,
    /// Posizione data dall'ospite, tra 0 e 65535: vale al posto del movimento.
    pub at: Option<(u32, u32)>,
}

pub fn has_wheel() -> bool {
    PACKET.load(Ordering::Relaxed) == 4
}

/// Ricompone i pacchetti da 3 byte.
pub struct Decoder {
    buf: [u8; 4],
    n: usize,
}

impl Decoder {
    pub const fn new() -> Self {
        Decoder { buf: [0; 4], n: 0 }
    }

    pub fn next(&mut self) -> Option<Event> {
        while let Some(b) = pop() {
            // I byte di un pacchetto arrivano insieme: dopo una pausa se ne inizia uno nuovo.
            if b & PAUSE != 0 {
                self.n = 0;
            }
            let b = b as u8;
            if self.n == 0 && b & 0x08 == 0 {
                continue; // fuori sincronia: il primo byte ha sempre il bit 3 a 1
            }
            self.buf[self.n] = b;
            self.n += 1;
            if self.n == PACKET.load(Ordering::Relaxed) {
                self.n = 0;
                let f = self.buf[0];
                if f & 0xC0 != 0 {
                    continue; // overflow: scarta
                }
                let mut dx = self.buf[1] as i32;
                let mut dy = self.buf[2] as i32;
                if f & 0x10 != 0 {
                    dx -= 256;
                }
                if f & 0x20 != 0 {
                    dy -= 256;
                }
                let wheel = if self.buf.len() > 3 && PACKET.load(Ordering::Relaxed) == 4 { (self.buf[3] as i8 as i32).clamp(-8, 7) } else { 0 };
                return Some(Event { dx, dy: -dy, left: f & 1 != 0, right: f & 2 != 0, middle: f & 4 != 0, wheel, at: None });
            }
        }
        None
    }
}
