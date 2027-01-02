//! Hyper-V di seconda generazione: niente schede emulate, tutto passa dal VMBus. Qui il bus (messaggi,
//! canali, anelli di memoria condivisa); i dispositivi stanno in `disco`, `rete` e `comandi`.
//! Nelle macchine di prima generazione bastano le schede emulate, e il bus resta spento.

mod comandi;
mod disco;
#[cfg(feature = "hvprova")]
mod finto;
mod rete;

use crate::audio::low;
use crate::paging::phys_to_virt;
use crate::scsi::until;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::ptr::{copy_nonoverlapping, read_volatile, write_volatile};
use core::sync::atomic::{AtomicU64, Ordering, fence};
use spin::Mutex;

pub use comandi::pointer;

type Guid = [u8; 16];

/// Pagine di ogni anello: una di intestazione e il resto di dati.
const PAGES: usize = 32;
const SINT: usize = 2;

/// Un dispositivo annunciato dall'ospite.
#[derive(Clone, Copy)]
struct Offer {
    kind: Guid,
    relid: u32,
    conn: u32,
}

struct Bus {
    inbox: u64,
    post: u64,
    conn: u32,
    offers: Vec<Offer>,
    replies: VecDeque<Vec<u8>>,
    gpadl: u32,
}
static BUS: Mutex<Option<Bus>> = Mutex::new(None);
static CODE: AtomicU64 = AtomicU64::new(0);

fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let mut g = [0u8; 16];
    g[..4].copy_from_slice(&a.to_le_bytes());
    g[4..6].copy_from_slice(&b.to_le_bytes());
    g[6..8].copy_from_slice(&c.to_le_bytes());
    g[8..].copy_from_slice(&d);
    g
}

fn u16a(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}
fn u32a(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()))
}
fn u64a(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap()))
}
fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|w| w.to_le_bytes()).collect()
}

// ---------------- parlare con l'ospite ----------------

#[cfg(all(not(feature = "hvprova"), target_arch = "x86_64"))]
fn msr(reg: u32, v: u64) {
    crate::gdt::wrmsr(reg, v);
}
#[cfg(all(not(feature = "hvprova"), target_arch = "aarch64"))]
fn msr(_reg: u32, _v: u64) {}
#[cfg(feature = "hvprova")]
fn msr(reg: u32, v: u64) {
    finto::msr(reg, v);
}

#[cfg(feature = "hvprova")]
fn call(control: u64, input: u64) -> u64 {
    finto::call(control, input)
}

/// Hyper-V su ARM64 non e' previsto: la chiamata fallisce e il bus resta spento.
#[cfg(all(not(feature = "hvprova"), target_arch = "aarch64"))]
fn call(_control: u64, _input: u64) -> u64 {
    u64::MAX
}

#[cfg(all(not(feature = "hvprova"), target_arch = "x86_64"))]
fn call(control: u64, input: u64) -> u64 {
    let r: u64;
    unsafe {
        core::arch::asm!("call {code}", code = in(reg) CODE.load(Ordering::Relaxed),
            inout("rcx") control => _, inout("rdx") input => _, inout("r8") 0u64 => _,
            lateout("rax") r, lateout("r9") _, lateout("r10") _, lateout("r11") _,
            lateout("xmm0") _, lateout("xmm1") _, lateout("xmm2") _, lateout("xmm3") _, lateout("xmm4") _, lateout("xmm5") _);
    }
    r
}

fn present() -> bool {
    if cfg!(feature = "hvprova") {
        return true;
    }
    let c = |l: u32| crate::arch::cpuid(l);
    // Servono le chiamate all'ospite (bit 5) e il controller dei messaggi (bit 2).
    crate::ospite::name() == Some("Hyper-V") && c(0x4000_0003).eax & 0x24 == 0x24
}

impl Bus {
    fn post(&mut self, msg: &[u8]) -> bool {
        let p = unsafe { core::slice::from_raw_parts_mut(phys_to_virt(self.post), 256) };
        p.fill(0);
        p[..4].copy_from_slice(&self.conn.to_le_bytes());
        p[8..12].copy_from_slice(&1u32.to_le_bytes());
        p[12..16].copy_from_slice(&(msg.len() as u32).to_le_bytes());
        p[16..16 + msg.len()].copy_from_slice(msg);
        // L'ospite puo' essere a corto di posti: si riprova.
        until(2000, || matches!(call(0x5C, self.post) & 0xFFFF, 0))
    }

    /// Prende i messaggi arrivati.
    fn collect(&mut self) {
        let slot = self.inbox + (SINT * 256) as u64;
        loop {
            let p = phys_to_virt(slot);
            if unsafe { read_volatile(p as *const u32) } == 0 {
                return;
            }
            fence(Ordering::SeqCst);
            let b = unsafe { core::slice::from_raw_parts(p, 256) };
            let m = b[16..16 + (b[4] as usize).min(240)].to_vec();
            unsafe { write_volatile(p as *mut u32, 0) };
            fence(Ordering::SeqCst);
            if unsafe { read_volatile(p.add(5)) } & 1 != 0 {
                msr(0x4000_0084, 0);
            }
            match u32a(&m, 0) {
                1 if m.len() >= 196 => {
                    let o = Offer { kind: m[8..24].try_into().unwrap(), relid: u32a(&m, 184), conn: u32a(&m, 192) };
                    self.offers.push(o);
                }
                2 => {
                    let gone = u32a(&m, 8);
                    self.offers.retain(|o| o.relid != gone);
                }
                0 => {}
                _ => self.replies.push_back(m),
            }
        }
    }

    /// Aspetta una risposta di tipo `kind` che riguarda `id` (alla posizione `at`).
    fn reply(&mut self, kind: u32, at: usize, id: u32) -> Option<Vec<u8>> {
        let mut out = None;
        until(5000, || {
            self.collect();
            if let Some(i) = self.replies.iter().position(|m| u32a(m, 0) == kind && (at == 0 || u32a(m, at) == id)) {
                out = self.replies.remove(i);
            }
            out.is_some()
        });
        out
    }

    /// Fa conoscere all'ospite un pezzo contiguo della nostra memoria.
    fn share(&mut self, relid: u32, phys: u64, pages: usize) -> Option<u32> {
        self.gpadl += 1;
        let id = self.gpadl;
        let frames: Vec<u8> = (0..pages as u64).flat_map(|i| (phys / 4096 + i).to_le_bytes()).collect();
        let mut m = words(&[8, 0, relid, id, (8 + pages as u32 * 8) & 0xFFFF | 1 << 16, pages as u32 * 4096, 0]);
        let first = frames.len().min(26 * 8);
        m.extend(&frames[..first]);
        if !self.post(&m) {
            return None;
        }
        for (i, c) in frames[first..].chunks(28 * 8).enumerate() {
            let mut m = words(&[9, 0, i as u32 + 1, id]);
            m.extend(c);
            if !self.post(&m) {
                return None;
            }
        }
        let r = self.reply(10, 12, id)?;
        (u32a(&r, 16) == 0).then_some(id)
    }
}

/// Si presenta all'ospite e chiede l'elenco dei dispositivi.
fn connect() -> Option<Bus> {
    let (inbox, flags, post) = (low(0)?, low(0)?, low(0)?);
    let watch = [low(0)?, low(0)?, low(0)?];
    let code = low(0)?;
    msr(0x4000_0000, 1 << 63 | 0x55 << 56 | 0x9 << 16);
    msr(0x4000_0001, code | 1);
    CODE.store(crate::paging::map_code(code)?, Ordering::Relaxed);
    msr(0x4000_0083, inbox | 1);
    msr(0x4000_0082, flags | 1);
    msr(0x4000_0090 + SINT as u32, crate::smp::V_HOST as u64);
    msr(0x4000_0080, 1);
    let mut b = Bus { inbox, post, conn: 1, offers: Vec::new(), replies: VecDeque::new(), gpadl: 0xE1E0 };
    let ok = [4 << 16, 3 << 16, 2 << 16 | 4].into_iter().any(|version: u32| {
        // Queste tre pagine servono solo alle versioni vecchie, ma vanno indicate.
        let mut m = words(&[14, 0, version, 0]);
        watch.iter().for_each(|p| m.extend(p.to_le_bytes()));
        b.post(&m) && b.reply(15, 0, 0).is_some_and(|r| r.get(8) == Some(&1))
    });
    if !ok || !b.post(&words(&[3, 0])) || b.reply(4, 0, 0).is_none() {
        crate::serial_log(format_args!("[hyperv] il bus non risponde"));
        return None;
    }
    crate::serial_log(format_args!("[hyperv] {} dispositivi annunciati", b.offers.len()));
    Some(b)
}

fn offers(kind: Guid) -> Vec<Offer> {
    BUS.lock().as_ref().map(|b| b.offers.iter().filter(|o| o.kind == kind).copied().collect()).unwrap_or_default()
}

/// Accende il bus e aggiunge i dischi. Da chiamare quando gli altri controller sono gia' noti.
pub fn init(list: &mut Vec<crate::ide::Drive>) {
    // Una macchina di seconda generazione non ha schede PCI.
    if !present() || !cfg!(feature = "hvprova") && !crate::pci::scan().is_empty() {
        return;
    }
    #[cfg(feature = "hvprova")]
    finto::take(list);
    let bus = connect();
    if bus.is_none() {
        return;
    }
    *BUS.lock() = bus;
    disco::init(list);
    comandi::init();
}

pub fn cards() -> Vec<crate::nic::Nic> {
    rete::cards()
}

// ---------------- canali ----------------

/// Un pacchetto letto da un canale.
struct Packet {
    kind: u16,
    id: u64,
    /// Tutto cio' che segue le 16 posizioni comuni; `body` e' dove cominciano i dati veri.
    head: Vec<u8>,
    body: usize,
}
impl Packet {
    fn data(&self) -> &[u8] {
        self.head.get(self.body..).unwrap_or(&[])
    }
}

/// Due anelli, uno per verso.
struct Channel {
    relid: u32,
    conn: u32,
    out: u64,
    into: u64,
    next: u64,
}

const DATA: usize = (PAGES - 1) * 4096;

impl Channel {
    fn open(o: &Offer) -> Option<Channel> {
        let order = (PAGES * 2).trailing_zeros() as usize;
        let mem = low(order)?;
        let into = mem + (PAGES * 4096) as u64;
        // I messaggi si guardano a giri: l'ospite non deve avvisare.
        put(into, 8, 1);
        let mut g = BUS.lock();
        let b = g.as_mut()?;
        let id = b.share(o.relid, mem, PAGES * 2)?;
        let mut m = words(&[5, 0, o.relid, o.relid, id, 0, PAGES as u32]);
        m.resize(m.len() + 120, 0);
        if !b.post(&m) {
            return None;
        }
        let r = b.reply(6, 8, o.relid)?;
        (u32a(&r, 16) == 0).then_some(Channel { relid: o.relid, conn: o.conn, out: mem, into, next: 1 })
    }

    fn share(&self, phys: u64, pages: usize) -> Option<u32> {
        BUS.lock().as_mut()?.share(self.relid, phys, pages)
    }

    /// Spedisce un pacchetto. `frames`: memoria da dare all'ospite insieme (indirizzo, lunghezza).
    fn send(&mut self, kind: u16, id: u64, reply: bool, frames: Option<(u64, usize)>, data: &[u8]) -> bool {
        let mut p = Vec::with_capacity(data.len() + 64);
        let mut head = 16;
        p.resize(16, 0);
        if let Some((at, len)) = frames {
            let off = (at % 4096) as usize;
            p.extend(words(&[0, 1, len as u32, off as u32]));
            (0..(off + len).div_ceil(4096) as u64).for_each(|i| p.extend((at / 4096 + i).to_le_bytes()));
            head = p.len();
        }
        p.extend(data);
        p.resize(p.len().next_multiple_of(8), 0);
        for (o, v) in [(0, if frames.is_some() { 9 } else { kind }), (2, head as u16 / 8), (4, (p.len() / 8) as u16), (6, reply as u16)] {
            p[o..o + 2].copy_from_slice(&v.to_le_bytes());
        }
        p[8..16].copy_from_slice(&id.to_le_bytes());
        let w = get(self.out, 0) as usize;
        p.extend(((w as u64) << 32).to_le_bytes());
        let room = || {
            let r = get(self.out, 4) as usize;
            (r + DATA - w - 1) % DATA
        };
        if !until(2000, || room() >= p.len()) {
            return false;
        }
        let first = p.len().min(DATA - w);
        unsafe {
            copy_nonoverlapping(p.as_ptr(), phys_to_virt(self.out + 4096 + w as u64), first);
            copy_nonoverlapping(p.as_ptr().add(first), phys_to_virt(self.out + 4096), p.len() - first);
        }
        fence(Ordering::SeqCst);
        put(self.out, 0, ((w + p.len()) % DATA) as u32);
        fence(Ordering::SeqCst);
        if get(self.out, 8) == 0 {
            self.ring();
        }
        true
    }

    fn ring(&self) {
        call(1 << 16 | 0x5D, self.conn as u64);
    }

    fn recv(&mut self) -> Option<Packet> {
        #[cfg(feature = "hvprova")]
        finto::run();
        let r = get(self.into, 4) as usize;
        let have = (get(self.into, 0) as usize + DATA - r) % DATA;
        if have < 24 || r >= DATA {
            return None;
        }
        fence(Ordering::SeqCst);
        let take = |at: usize, n: usize| -> Vec<u8> {
            let at = at % DATA;
            let first = n.min(DATA - at);
            let mut v = alloc::vec![0u8; n];
            unsafe {
                copy_nonoverlapping(phys_to_virt(self.into + 4096 + at as u64), v.as_mut_ptr(), first);
                copy_nonoverlapping(phys_to_virt(self.into + 4096), v.as_mut_ptr().add(first), n - first);
            }
            v
        };
        let h = take(r, 16);
        let (head, len) = (u16a(&h, 2) as usize * 8, u16a(&h, 4) as usize * 8);
        if len < 16 || head < 16 || head > len || len + 8 > have {
            // Un anello rovinato non si puo' rimettere a posto: si butta cio' che c'e'.
            put(self.into, 4, get(self.into, 0));
            return None;
        }
        let p = Packet { kind: u16a(&h, 0), id: u64a(&h, 8), head: take(r + 16, len - 16), body: head - 16 };
        fence(Ordering::SeqCst);
        put(self.into, 4, ((r + len + 8) % DATA) as u32);
        // Un ospite che aspettava posto va avvisato.
        fence(Ordering::SeqCst);
        if get(self.into, 12) != 0 {
            self.ring();
        }
        Some(p)
    }

    /// Domanda e risposta; gli altri pacchetti che arrivano nel frattempo passano a `other`.
    fn ask(&mut self, data: &[u8], frames: Option<(u64, usize)>, ms: u64, mut other: impl FnMut(&mut Channel, Packet)) -> Option<Vec<u8>> {
        self.next += 1;
        let id = self.next;
        if !self.send(6, id, true, frames, data) {
            return None;
        }
        let mut out = None;
        until(ms, || {
            while let Some(p) = self.recv() {
                if p.id == id {
                    out = Some(p.data().to_vec());
                    break;
                }
                other(self, p);
            }
            out.is_some()
        });
        out
    }

    /// Il prossimo pacchetto, aspettando al massimo `ms`.
    fn wait(&mut self, ms: u64) -> Option<Packet> {
        let mut out = None;
        until(ms, || {
            out = self.recv();
            out.is_some()
        });
        out
    }
}

/// Parola da 32 bit dell'intestazione di un anello.
fn get(ring: u64, at: usize) -> u32 {
    unsafe { read_volatile(phys_to_virt(ring).add(at) as *const u32) }
}
fn put(ring: u64, at: usize, v: u32) {
    unsafe { write_volatile(phys_to_virt(ring).add(at) as *mut u32, v) }
}
