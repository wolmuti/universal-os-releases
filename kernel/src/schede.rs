//! Schede di rete guidate dai driver di Linux, in un programma a parte (`osu-schede`).
//!
//! Il programma e' un nucleo Linux compilato come programma (User-Mode Linux) con i driver originali:
//! qui gli diamo le schede, attraverso tre dispositivi che solo lui puo' aprire.
//!
//! - `/dev/osu-scheda`: spazio di configurazione PCI, registri, un blocco di memoria contiguo per il
//!   DMA e gli avvisi di interruzione. Gli indirizzi dei registri e i messaggi MSI che il programma
//!   scrive non arrivano alla scheda: quelli veri li conosce solo il nucleo.
//! - `/dev/osu-rete`: pacchetti ('F', numero, dati) e righe di testo ('T'), uno per lettura o scrittura.
//! - `/dev/osu-usb`: le radio Bluetooth USB (`usb/radio.rs`) e cio' che passa per loro (`dente`).

use crate::errno::*;
use crate::fs::{self, Node};
use crate::lingua::t;
use crate::mm;
use crate::nic::{Card, Nic};
use crate::paging::{PCD, PWT};
use crate::pci::{self, Device};
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake};
use crate::smp;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub const PROGRAM: &str = "/usr/local/bin/osu-schede";
const MAX: usize = 8;
/// Una per scheda, a partire da qui.
pub const V_FIRST: u8 = 0x50;
const MIB: u64 = 1 << 20;

struct Claimed {
    d: Device,
    /// Registri: indirizzo vero, misura (0 se non c'e' o se sono porte), bit bassi.
    bar: [(u64, u64, u32); 6],
    /// Quello che il programma crede di aver scritto.
    shadow: [u32; 6],
    msi: Option<u8>,
    msix: Option<u8>,
    /// Indirizzo (due parole) e dato del messaggio scelti dal programma.
    message: [u32; 3],
    msi_on: bool,
    /// Il programma non vuole l'interruzione classica.
    intx_off: bool,
}

static CARDS: Mutex<Vec<Claimed>> = Mutex::new(Vec::new());
/// Memoria per il DMA: inizio e misura.
static DMA: Mutex<(u64, u64)> = Mutex::new((0, 0));
static DRIVER: AtomicU32 = AtomicU32::new(0);
static IRQS: [AtomicU32; MAX] = [const { AtomicU32::new(0) }; MAX];
/// Schede da guardare a ogni battito del timer: non hanno un'interruzione propria.
static POLLED: AtomicU32 = AtomicU32::new(0);
static ALARM: AtomicBool = AtomicBool::new(false);
static CARDQ: WaitQueue = WaitQueue::new();
static NETQ: WaitQueue = WaitQueue::new();

// ---------------- scelta delle schede ----------------

/// La memoria del programma, presa alla prima occasione.
fn memory() -> bool {
    if DMA.lock().1 == 0 {
        let want = if crate::memory::total_pages() * 4096 > 1800 * MIB { 96 * MIB } else { 64 * MIB };
        let Some(p) = crate::memory::alloc_low(want) else { return false };
        unsafe { core::ptr::write_bytes(crate::paging::phys_to_virt(p), 0, want as usize) };
        *DMA.lock() = (p, want);
    }
    true
}

/// Mette da parte una scheda per i driver di Linux. Si chiama all'avvio.
pub fn claim(d: &Device) -> bool {
    let n = CARDS.lock().len();
    if n >= MAX {
        return false;
    }
    if !memory() {
        return false;
    }
    // Con la scheda che non risponde si misurano i registri, poi tutto torna com'era.
    let cmd = pci::read(d, 4, 2) as u16;
    pci::write(d, 4, 2, (cmd & !7) as u32);
    let mut bar = [(0u64, 0u64, 0u32); 6];
    let mut i = 0;
    while i < 6 {
        let off = 0x10 + 4 * i as u8;
        let lo = pci::read32(d, off);
        let wide = lo & 7 == 4;
        if lo & 1 == 0 && lo != 0 {
            let hi = if wide { pci::read32(d, off + 4) } else { 0 };
            pci::write32(d, off, !0);
            let mut m = pci::read32(d, off) as u64 & !0xF | 0xFFFF_FFFF << 32;
            pci::write32(d, off, lo);
            if wide {
                pci::write32(d, off + 4, !0);
                m = m & 0xFFFF_FFFF | (pci::read32(d, off + 4) as u64) << 32;
                pci::write32(d, off + 4, hi);
            }
            let size = (!m).wrapping_add(1);
            let addr = (lo & !0xF) as u64 | (hi as u64) << 32;
            if addr != 0 && size.is_power_of_two() && size <= 256 * MIB {
                bar[i] = (addr, size, lo & 0xF);
            }
        }
        i += if wide { 2 } else { 1 };
    }
    pci::write(d, 4, 2, (cmd & !7 | 0x400) as u32);
    let (mut msi, mut msix) = (None, None);
    if pci::read(d, 6, 2) & 0x10 != 0 {
        let mut p = pci::read(d, 0x34, 1) as u8 & 0xFC;
        for _ in 0..48 {
            if p < 0x40 {
                break;
            }
            match pci::read(d, p, 1) {
                5 => msi = Some(p),
                0x11 => msix = Some(p),
                _ => {}
            }
            p = pci::read(d, p + 1, 1) as u8 & 0xFC;
        }
    }
    crate::serial_log(format_args!("[schede] {:04x}:{:04x} registri {:x?} msi {msi:?}", d.vendor, d.device, bar));
    CARDS.lock().push(Claimed { d: *d, bar, shadow: [0; 6], msi, msix, message: [0; 3], msi_on: false, intx_off: false });
    true
}

/// Questa scheda e' affidata ai driver di Linux? E quale la guida, se si e' gia' saputo.
pub fn driver(d: &Device) -> Option<String> {
    let l = CARDS.lock();
    let c = l.iter().find(|c| (c.d.bus, c.d.dev, c.d.func) == (d.bus, d.dev, d.func))?;
    let wifi = c.d.subclass == 0x80;
    drop(l);
    let n = without_interrupts(|| NET.lock().kinds.iter().find(|k| k.1 == wifi).map(|k| k.2.clone()));
    n.map(|n| crate::tf!("{n} (Linux)", "{n} (Linux)"))
}

pub fn claimed() -> usize {
    CARDS.lock().len()
}

/// Avvia il programma dei driver, se c'e' qualche scheda o radio Bluetooth per lui.
pub fn start() {
    if claimed() == 0 && !(crate::usb::radio::present() && memory()) || DRIVER.load(Ordering::Relaxed) != 0 {
        return;
    }
    launch();
}

fn launch() {
    let r = smp::with_bkl(|| {
        crate::launch::start(&[PROGRAM, "osu_scheda=/dev/osu-scheda", "osu_rete=/dev/osu-rete", "osu_usb=/dev/osu-usb", "con=null", "stderr=1", "console=stderr", "quiet"], "/", None, None, &["HOME=/", "PATH=/usr/bin"], 0)
    });
    match r {
        Ok(pid) => DRIVER.store(pid, Ordering::Relaxed),
        Err(e) => crate::serial_log(format_args!("[schede] {e}")),
    }
}

pub fn running() -> bool {
    DRIVER.load(Ordering::Relaxed) != 0
}

/// E' il programma dei driver (o qualcosa avviato da lui).
pub fn ours(pid: u32) -> bool {
    pid != 0 && pid == DRIVER.load(Ordering::Relaxed)
}

/// Il programma e' finito: le schede si fermano e spariscono dalla rete.
pub fn ended(pid: u32) {
    if pid == 0 || DRIVER.load(Ordering::Relaxed) != pid {
        return;
    }
    crate::serial_log(format_args!("[schede] il programma dei driver si e' chiuso"));
    POLLED.store(0, Ordering::Relaxed);
    IRQS.iter().for_each(|i| i.store(0, Ordering::Relaxed));
    for c in CARDS.lock().iter_mut() {
        pci::write(&c.d, 4, 2, 0x400);
        if let Some(m) = c.msi {
            pci::write(&c.d, m + 2, 2, 0);
        }
        (c.shadow, c.message, c.msi_on, c.intx_off) = ([0; 6], [0; 3], false, false);
    }
    without_interrupts(|| {
        let mut n = NET.lock();
        n.cards.iter().for_each(|c| c.gone.store(true, Ordering::Relaxed));
        n.cards.clear();
        n.kinds.clear();
        n.out.clear();
        n.up = false;
    });
    without_interrupts(|| USB.lock().clear());
    crate::usb::radio::down();
    crate::dente::legame::down();
    DRIVER.store(0, Ordering::Relaxed);
    CHANGES.fetch_add(1, Ordering::Relaxed);
    // Un errore puo' capitare: si riprova, ma non all'infinito.
    let k = FALLS.fetch_add(1, Ordering::Relaxed);
    if k < 3 {
        AGAIN.store(crate::interrupts::uptime_ms() + 2000 * (k as u64 + 1), Ordering::Relaxed);
    }
}
static FALLS: AtomicU32 = AtomicU32::new(0);
static AGAIN: AtomicU64 = AtomicU64::new(0);

/// Dal ciclo principale.
pub fn poll() {
    let a = AGAIN.load(Ordering::Relaxed);
    if a != 0 && crate::interrupts::uptime_ms() > a {
        AGAIN.store(0, Ordering::Relaxed);
        launch();
    } else if a == 0 && DRIVER.load(Ordering::Relaxed) == 0 && FALLS.load(Ordering::Relaxed) == 0 && crate::usb::radio::present() {
        // Una radio attaccata adesso: se non parte non si insiste.
        start();
        if DRIVER.load(Ordering::Relaxed) == 0 {
            FALLS.store(9, Ordering::Relaxed);
        }
    }
}

fn allowed() -> bool {
    let d = DRIVER.load(Ordering::Relaxed);
    // La prima apertura arriva prima che `start` abbia scritto il numero.
    process::proc().uid == 0 && process::proc().exe == PROGRAM && (d == 0 || d == process::cur_proc().pid)
}

pub fn open() -> Result<(), i32> {
    if allowed() { Ok(()) } else { Err(EACCES) }
}

// ---------------- /dev/osu-scheda ----------------

fn card_of(at: u64) -> Option<usize> {
    (at >> 40).checked_sub(1).map(|n| n as usize)
}

/// Cio' che il programma puo' mappare: la memoria a 0, i registri n della scheda k a (k+1)<<40 | (n+1)<<36.
pub fn page(at: u64) -> Option<u64> {
    let Some(k) = card_of(at) else {
        let (p, len) = *DMA.lock();
        return (at < len).then_some(p + at);
    };
    let (n, off) = ((at >> 36 & 0xF).checked_sub(1)? as usize, at & 0xF_FFFF_FFFF);
    let l = CARDS.lock();
    let (p, len, _) = *l.get(k)?.bar.get(n)?;
    (off < len.next_multiple_of(4096)).then_some((p & !0xFFF) + off | PCD | PWT)
}

fn cfg_read(c: &Claimed, off: u16, n: usize) -> u32 {
    let all = if n == 4 { !0 } else { (1u32 << (n * 8)) - 1 };
    let word = (off & !3) as u8;
    if off >= 0x100 {
        return 0;
    }
    let mut v = pci::read32(&c.d, word);
    match word {
        0x04 => v = v & !0x400 | (c.intx_off as u32) << 10,
        0x0C => v &= !0x80_0000, // una funzione sola
        0x10..=0x24 => {
            let i = (word as usize - 0x10) / 4;
            v = shadow(c, i);
        }
        0x30 => v = 0,
        _ => {
            if let Some(m) = c.msi.filter(|m| word >= *m && word < m + 0x10) {
                let wide = pci::read(&c.d, m + 2, 2) & 0x80 != 0;
                match (word - m, wide) {
                    (0, _) => v = v & !0x7F_0000 | (c.msi_on as u32) << 16,
                    (4, _) => v = c.message[0],
                    (8, true) => v = c.message[1],
                    (8, false) | (12, true) => v = v & !0xFFFF | c.message[2],
                    _ => {}
                }
            }
            if c.msix == Some(word) {
                v &= !0xFF; // MSI-X nascosto: basta un messaggio per scheda
            }
        }
    }
    v >> ((off & 3) * 8) & all
}

/// Il registro `i` come lo ha scritto il programma, con i bit che una scheda vera non cambia.
fn shadow(c: &Claimed, i: usize) -> u32 {
    if c.bar[i].1 != 0 {
        return c.shadow[i] & !(c.bar[i].1 as u32 - 1) & !0xF | c.bar[i].2;
    }
    if i > 0 && c.bar[i - 1].1 != 0 && c.bar[i - 1].2 & 6 == 4 {
        return c.shadow[i];
    }
    0
}

fn cfg_write(k: usize, c: &mut Claimed, off: u16, n: usize, v: u32) {
    if off >= 0x100 {
        return;
    }
    let (off, word) = (off as u8, (off & !3) as u8);
    let sh = (off & 3) as u32 * 8;
    let mask = if n == 4 { !0 } else { ((1u32 << (n * 8)) - 1) << sh };
    let put = |old: u32| old & !mask | v << sh & mask;
    match word {
        0x04 => {
            if mask & 0x400 != 0 {
                c.intx_off = v << sh & 0x400 != 0;
            }
            pci::write(&c.d, off, n, v | if off == 4 { 0x400 } else if off == 5 { 4 } else { 0 });
        }
        0x10..=0x24 => {
            let i = (word as usize - 0x10) / 4;
            c.shadow[i] = put(c.shadow[i]);
            // Dopo un sonno profondo la scheda ha perso l'indirizzo vero: gli si ridà quello.
            let real = if c.bar[i].1 != 0 {
                Some(c.bar[i].0 as u32 | c.bar[i].2)
            } else if i > 0 && c.bar[i - 1].1 != 0 && c.bar[i - 1].2 & 6 == 4 {
                Some((c.bar[i - 1].0 >> 32) as u32)
            } else {
                None
            };
            if let Some(r) = real.filter(|r| *r != pci::read32(&c.d, word)) {
                pci::write32(&c.d, word, r);
            }
        }
        0x30 => {}
        _ => {
            if let Some(m) = c.msi.filter(|m| word >= *m && word < m + 0x10) {
                let wide = pci::read(&c.d, m + 2, 2) & 0x80 != 0;
                match (word - m, wide) {
                    (0, _) => {
                        if mask & 0xFFFF_0000 != 0 {
                            let on = put(0) >> 16 & 1 != 0;
                            if on {
                                let at = 0xFEE0_0000 | (crate::gdt::cpu(0).lapic_id & 0xFF) << 12;
                                pci::write32(&c.d, m + 4, at);
                                if wide {
                                    pci::write32(&c.d, m + 8, 0);
                                }
                                pci::write(&c.d, m + if wide { 12 } else { 8 }, 2, V_FIRST as u32 + k as u32);
                            }
                            c.msi_on = on;
                            let old = pci::read(&c.d, m + 2, 2);
                            pci::write(&c.d, m + 2, 2, old & !0x71 | on as u32);
                        }
                    }
                    (4, _) => c.message[0] = put(c.message[0]),
                    (8, true) => c.message[1] = put(c.message[1]),
                    (8, false) | (12, true) => c.message[2] = put(c.message[2]) & 0xFFFF,
                    _ => pci::write(&c.d, off, n, v),
                }
            } else if !c.msix.is_some_and(|m| word >= m && word < m + 12) {
                pci::write(&c.d, off, n, v);
            }
        }
    }
    let bit = 1 << k;
    if c.msi_on || c.intx_off || pci::read(&c.d, 4, 2) & 6 == 0 {
        POLLED.fetch_and(!bit, Ordering::Relaxed);
    } else {
        POLLED.fetch_or(bit, Ordering::Relaxed);
    }
}

pub fn card_read(a: u64, n: usize, at: Option<u64>, nb: bool) -> Result<usize, i32> {
    if let Some(at) = at {
        let k = card_of(at).ok_or(EINVAL)?;
        if !matches!(n, 1 | 2 | 4) || at & 0xFF_FFFF_FFFF > 0xFFC {
            return Err(EINVAL);
        }
        let v = cfg_read(CARDS.lock().get(k).ok_or(ENODEV)?, at as u16 & 0xFFF, n);
        mm::copy_out(a, &v.to_le_bytes()[..n])?;
        return Ok(n);
    }
    loop {
        let mut out = Vec::new();
        {
            let l = CARDS.lock();
            for (k, c) in l.iter().enumerate() {
                if out.len() + 8 <= n && IRQS[k].swap(0, Ordering::AcqRel) != 0 {
                    out.extend_from_slice(&(k as u32).to_le_bytes());
                    out.extend_from_slice(&(if c.msi_on { c.message[2] } else { 0 }).to_le_bytes());
                }
            }
        }
        if !out.is_empty() {
            mm::copy_out(a, &out)?;
            return Ok(out.len());
        }
        if nb {
            return Err(EAGAIN);
        }
        if CARDQ.wait(NO_DEADLINE, irq_pending) == Wake::Signal {
            return Err(ERESTART);
        }
    }
}

pub fn card_write(a: u64, n: usize, at: Option<u64>) -> Result<usize, i32> {
    let at = at.ok_or(EINVAL)?;
    let k = card_of(at).ok_or(EINVAL)?;
    if !matches!(n, 1 | 2 | 4) || at & 0xFF_FFFF_FFFF > 0xFFC {
        return Err(EINVAL);
    }
    let mut b = [0u8; 4];
    mm::copy_in(&mut b[..n], a)?;
    cfg_write(k, CARDS.lock().get_mut(k).ok_or(ENODEV)?, at as u16 & 0xFFF, n, u32::from_le_bytes(b));
    Ok(n)
}

pub fn card_ioctl(cmd: u32, a: u64) -> Result<u64, i32> {
    if cmd != 0x4F53_0001 {
        return Err(ENOTTY);
    }
    let l = CARDS.lock();
    let (p, len) = *DMA.lock();
    let mut v = Vec::new();
    v.extend_from_slice(&p.to_le_bytes());
    v.extend_from_slice(&len.to_le_bytes());
    v.extend_from_slice(&(l.len() as u64).to_le_bytes());
    for k in 0..MAX {
        let c = l.get(k);
        v.extend_from_slice(&c.map_or(0, |c| c.d.vendor as u64 | (c.d.device as u64) << 16).to_le_bytes());
        for i in 0..6 {
            v.extend_from_slice(&c.map_or(0, |c| c.bar[i].1.next_multiple_of(4096)).to_le_bytes());
        }
    }
    drop(l);
    mm::copy_out(a, &v)?;
    Ok(0)
}

fn irq_pending() -> bool {
    IRQS.iter().any(|i| i.load(Ordering::Acquire) != 0)
}

pub fn card_poll(w: Option<(usize, u64)>) -> u32 {
    if let Some(w) = w {
        CARDQ.add(w);
    }
    irq_pending() as u32
}
pub fn card_events() -> u64 {
    CARDQ.events.load(Ordering::Relaxed)
}

/// Un nodo da mappare con `page`.
pub fn node() -> Arc<Node> {
    Node::new(fs::Kind::Dev(fs::Dev::Scheda), 0o20600)
}

// ---------------- interruzioni ----------------

/// Sveglia chi aspetta: il lavoro vero lo fa `wake`, con il blocco del nucleo.
fn ring() {
    ALARM.store(true, Ordering::Release);
    process::due_now();
}

/// Messaggio MSI di una scheda. Con gli interrupt spenti.
pub fn irq(v: u64) {
    IRQS[(v as usize - V_FIRST as usize) % MAX].fetch_add(1, Ordering::AcqRel);
    ring();
}

/// A ogni battito del timer, sul primo core: le schede senza MSI dicono nello stato PCI se chiamano.
pub fn tick() {
    let m = POLLED.load(Ordering::Relaxed);
    if m == 0 {
        return;
    }
    let Some(l) = CARDS.try_lock() else { return };
    for (k, c) in l.iter().enumerate() {
        if m >> k & 1 != 0 && IRQS[k].load(Ordering::Relaxed) == 0 && pci::read(&c.d, 6, 2) & 8 != 0 {
            IRQS[k].fetch_add(1, Ordering::AcqRel);
            ring();
        }
    }
}

/// Chiamata da chi gestisce i timer, con il blocco del nucleo.
pub fn wake() {
    if ALARM.swap(false, Ordering::AcqRel) {
        if irq_pending() {
            CARDQ.wake_all();
        }
        NETQ.wake_all();
        USBQ.wake_all();
    }
}

// ---------------- /dev/osu-usb ----------------

static USBQ: WaitQueue = WaitQueue::new();
static USB: Mutex<VecDeque<Vec<u8>>> = Mutex::new(VecDeque::new());

/// Un messaggio per il programma; se non gira si perde.
pub fn usb_send(m: Vec<u8>) {
    if DRIVER.load(Ordering::Relaxed) == 0 {
        return;
    }
    without_interrupts(|| USB.lock().push_back(m));
    ring();
}
pub fn usb_read(a: u64, n: usize, nb: bool) -> Result<usize, i32> {
    loop {
        if let Some(v) = without_interrupts(|| USB.lock().pop_front()) {
            let k = v.len().min(n);
            mm::copy_out(a, &v[..k])?;
            return Ok(k);
        }
        if nb {
            return Err(EAGAIN);
        }
        if USBQ.wait(NO_DEADLINE, || without_interrupts(|| !USB.lock().is_empty())) == Wake::Signal {
            return Err(ERESTART);
        }
    }
}
pub fn usb_write(a: u64, n: usize) -> Result<usize, i32> {
    crate::dente::legame::message(mm::read_vec(a, n.min(8192))?);
    process::input_event();
    Ok(n)
}
pub fn usb_poll(w: Option<(usize, u64)>) -> u32 {
    if let Some(w) = w {
        USBQ.add(w);
    }
    4 | without_interrupts(|| !USB.lock().is_empty()) as u32
}
pub fn usb_events() -> u64 {
    USBQ.events.load(Ordering::Relaxed)
}

// ---------------- /dev/osu-rete ----------------

/// Una rete senza fili vista dalla scheda.
#[derive(Clone)]
pub struct Network {
    pub ssid: String,
    /// Come viaggia: i nomi possono contenere qualsiasi byte.
    pub raw: String,
    pub dbm: i32,
    pub freq: u32,
    /// aperta, wpa2, wpa3+ (si puo'), wpa3 (la scheda non lo sa fare), impresa, wep, wpa, altro.
    pub lock: String,
}

struct Shared {
    mac: [u8; 6],
    link: AtomicBool,
    gone: AtomicBool,
    mbps: AtomicU32,
    rx: Mutex<VecDeque<Vec<u8>>>,
}

struct State {
    up: bool,
    cards: Vec<Arc<Shared>>,
    /// Numero della scheda per il programma e se e' Wi-Fi.
    kinds: Vec<(usize, bool, String)>,
    out: VecDeque<Vec<u8>>,
    found: Vec<Network>,
    fresh: Vec<Network>,
    /// Stato del collegamento Wi-Fi: parola del programma e nome della rete.
    state: (String, String),
    dbm: i32,
    searched: u64,
}
static NET: Mutex<State> = Mutex::new(State { up: false, cards: Vec::new(), kinds: Vec::new(), out: VecDeque::new(), found: Vec::new(), fresh: Vec::new(), state: (String::new(), String::new()), dbm: 0, searched: 0 });
/// Cambia quando cambia qualcosa da mostrare.
pub static CHANGES: AtomicU64 = AtomicU64::new(0);

struct Port(usize, Arc<Shared>);
impl Card for Port {
    fn mac(&self) -> [u8; 6] {
        self.1.mac
    }
    fn link(&self) -> bool {
        self.1.link.load(Ordering::Relaxed) && !self.gone()
    }
    fn speed(&self) -> u32 {
        self.1.mbps.load(Ordering::Relaxed)
    }
    fn gone(&self) -> bool {
        self.1.gone.load(Ordering::Relaxed)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        without_interrupts(|| self.1.rx.lock().pop_front())
    }
    fn can_send(&self) -> bool {
        without_interrupts(|| NET.lock().out.len() < 256)
    }
    fn send(&mut self, d: &[u8]) {
        let mut v = Vec::with_capacity(d.len() + 2);
        v.extend_from_slice(&[b'F', self.0 as u8]);
        v.extend_from_slice(d);
        push(v);
    }
}

fn push(v: Vec<u8>) {
    without_interrupts(|| NET.lock().out.push_back(v));
    ring();
}
fn say(s: &str) {
    let mut v = Vec::from(&b"T"[..]);
    v.extend_from_slice(s.as_bytes());
    push(v);
}

pub fn net_read(a: u64, n: usize, nb: bool) -> Result<usize, i32> {
    loop {
        if let Some(v) = without_interrupts(|| NET.lock().out.pop_front()) {
            let k = v.len().min(n);
            mm::copy_out(a, &v[..k])?;
            return Ok(k);
        }
        if nb {
            return Err(EAGAIN);
        }
        if NETQ.wait(NO_DEADLINE, || without_interrupts(|| !NET.lock().out.is_empty())) == Wake::Signal {
            return Err(ERESTART);
        }
    }
}

pub fn net_write(a: u64, n: usize) -> Result<usize, i32> {
    let v = mm::read_vec(a, n.min(4096))?;
    match v.first() {
        Some(b'F') if v.len() > 2 + 14 => {
            let c = without_interrupts(|| {
                let s = NET.lock();
                s.kinds.iter().position(|k| k.0 == v[1] as usize).map(|i| s.cards[i].clone())
            });
            if let Some(c) = c {
                without_interrupts(|| {
                    let mut q = c.rx.lock();
                    if q.len() < 512 {
                        q.push_back(v[2..].to_vec());
                    }
                });
                process::input_event();
            }
        }
        Some(b'T') => {
            let s = String::from_utf8_lossy(&v[1..]);
            let f: Vec<&str> = s.trim_end_matches(['\0', '\n']).split('\t').collect();
            news(&f);
            CHANGES.fetch_add(1, Ordering::Relaxed);
        }
        _ => return Err(EINVAL),
    }
    Ok(n)
}

pub fn net_poll(w: Option<(usize, u64)>) -> u32 {
    if let Some(w) = w {
        NETQ.add(w);
    }
    4 | without_interrupts(|| !NET.lock().out.is_empty()) as u32
}
pub fn net_events() -> u64 {
    NETQ.events.load(Ordering::Relaxed)
}

fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(2).filter_map(|c| u8::from_str_radix(core::str::from_utf8(c).ok()?, 16).ok()).collect()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| alloc::format!("{x:02x}")).collect()
}
fn name(raw: &str) -> String {
    String::from_utf8_lossy(&unhex(raw)).chars().filter(|c| !c.is_control()).collect()
}

fn news(f: &[&str]) {
    let num = |i: usize| f.get(i).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
    let g = |i: usize| f.get(i).copied().unwrap_or("");
    crate::serial_log(format_args!("[schede] {}", f.join(" ")));
    match f[0] {
        "pronto" => {
            without_interrupts(|| NET.lock().up = true);
            remember();
        }
        "scheda" => {
            let mut mac = [0; 6];
            g(3).split(':').take(6).enumerate().for_each(|(i, x)| mac[i] = u8::from_str_radix(x, 16).unwrap_or(0));
            let wifi = g(2) == "wifi";
            let c = Arc::new(Shared { mac, link: AtomicBool::new(false), gone: AtomicBool::new(false), mbps: AtomicU32::new(if wifi { 100 } else { 1000 }), rx: Mutex::new(VecDeque::new()) });
            without_interrupts(|| {
                let mut s = NET.lock();
                s.cards.push(c.clone());
                s.kinds.push((num(1) as usize, wifi, g(4).to_string()));
            });
            crate::net::offer(Nic::new(Box::new(Port(num(1) as usize, c)), &alloc::format!("{} ({})", if wifi { "Wi-Fi" } else { t("Scheda di rete", "Network card") }, g(4))));
        }
        "cavo" | "stato" | "segnale" => {
            let i = num(1) as usize;
            without_interrupts(|| {
                let mut s = NET.lock();
                let Some(k) = s.kinds.iter().position(|k| k.0 == i) else { return };
                let c = s.cards[k].clone();
                match f[0] {
                    "cavo" => {
                        c.link.store(num(2) == 1, Ordering::Relaxed);
                        c.mbps.store(num(3).max(10) as u32, Ordering::Relaxed);
                    }
                    "stato" => {
                        c.link.store(g(2) == "collegata", Ordering::Relaxed);
                        // Una rete assente non cancella il motivo per cui l'ultima non ha funzionato.
                        if g(2) != "assente" || !matches!(s.state.0.as_str(), "password" | "rifiutata") {
                            s.state = (g(2).to_string(), name(g(3)));
                        }
                    }
                    _ => {
                        s.dbm = num(2);
                        if num(3) > 0 {
                            c.mbps.store(num(3) as u32, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
        "chiave" => learned(g(1), g(2)),
        "reti" => without_interrupts(|| NET.lock().fresh.clear()),
        "rete" => {
            let n = Network { ssid: name(g(6)), raw: g(6).to_string(), dbm: num(4), freq: num(3) as u32, lock: g(5).to_string() };
            without_interrupts(|| {
                let mut s = NET.lock();
                match s.fresh.iter().position(|x| x.raw == n.raw && x.lock == n.lock) {
                    Some(i) if s.fresh[i].dbm < n.dbm => s.fresh[i] = n,
                    None if s.fresh.len() < 100 => s.fresh.push(n),
                    _ => {}
                }
            });
        }
        "fine" => without_interrupts(|| {
            let mut s = NET.lock();
            s.fresh.sort_by_key(|n| -n.dbm);
            s.found = core::mem::take(&mut s.fresh);
            s.searched = crate::interrupts::uptime_ms();
        }),
        _ => {}
    }
}

// ---------------- per il desktop ----------------

/// Tutto quello che c'e' da mostrare sul Wi-Fi.
#[derive(Clone)]
pub struct Wifi {
    /// Driver della scheda; vuoto finche' non e' pronta.
    pub driver: String,
    pub starting: bool,
    pub found: Vec<Network>,
    pub state: String,
    pub ssid: String,
    pub dbm: i32,
    pub searched: bool,
}

/// None se in questo computer non c'e' una scheda Wi-Fi che sappiamo usare.
pub fn wifi() -> Option<Wifi> {
    let any = CARDS.lock().iter().any(|c| c.d.subclass == 0x80);
    without_interrupts(|| {
        let s = NET.lock();
        let card = s.kinds.iter().find(|k| k.1);
        if card.is_none() && !any {
            return None;
        }
        Some(Wifi {
            driver: card.map(|k| k.2.clone()).unwrap_or_default(),
            starting: card.is_none() && FALLS.load(Ordering::Relaxed) < 4 && crate::interrupts::uptime_ms() < 90_000,
            found: s.found.clone(),
            state: s.state.0.clone(),
            ssid: s.state.1.clone(),
            dbm: s.dbm,
            searched: s.searched != 0,
        })
    })
}

pub fn search() {
    say("cerca");
}

/// Si collega a questa rete; la password resta solo al programma, qui torna la chiave gia' calcolata.
pub fn join(raw: &str, password: &str) {
    without_interrupts(|| NET.lock().state = ("collego".into(), name(raw)));
    CHANGES.fetch_add(1, Ordering::Relaxed);
    say(&alloc::format!("unisciti\t{raw}\t{password}"));
}

/// Le reti ricordate: nome in esadecimale e chiave (vuota se aperta), separati da ':'.
fn remember() {
    say("lascia");
    for k in crate::settings::SETTINGS.lock().networks.iter() {
        let (n, p) = k.split_once(':').unwrap_or((k, ""));
        say(&alloc::format!("nota\t{n}\t{p}"));
    }
}

/// Collegamento riuscito: la prossima volta ci si collega da soli.
fn learned(raw: &str, key: &str) {
    if raw.is_empty() {
        return;
    }
    let mut s = crate::settings::SETTINGS.lock();
    let line = alloc::format!("{raw}:{key}");
    if s.networks.first() == Some(&line) {
        return;
    }
    s.networks.retain(|k| k.split(':').next() != Some(raw));
    s.networks.insert(0, line);
    s.networks.truncate(30);
    drop(s);
    SAVE.store(true, Ordering::Release);
}
/// Le impostazioni vanno salvate dal ciclo principale, non da qui.
pub static SAVE: AtomicBool = AtomicBool::new(false);

pub fn known(raw: &str) -> bool {
    crate::settings::SETTINGS.lock().networks.iter().any(|k| k.split(':').next() == Some(raw))
}

/// La chiave ricordata per questa rete.
pub fn key(raw: &str) -> String {
    crate::settings::SETTINGS.lock().networks.iter().filter_map(|k| k.split_once(':')).find(|k| k.0 == raw).map(|k| k.1.to_string()).unwrap_or_default()
}

pub fn forget(raw: &str) {
    crate::settings::SETTINGS.lock().networks.retain(|k| k.split(':').next() != Some(raw));
    SAVE.store(true, Ordering::Release);
    without_interrupts(|| NET.lock().state = Default::default());
    remember();
}

/// Dopo l'ingresso di un utente valgono le sue reti.
pub fn user_changed() {
    if without_interrupts(|| NET.lock().up) {
        remember();
    }
}

/// Per la shell: nome scritto dall'utente.
pub fn raw(name: &str) -> String {
    hex(name.as_bytes())
}
