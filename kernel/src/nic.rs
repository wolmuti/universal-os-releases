//! Schede di rete. Ogni driver sa solo ricevere e spedire pacchetti interi; il resto e' qui.
//! Oltre alle Intel: virtio (Proxmox, KVM), vmxnet3 (VMware), PCnet (VirtualBox, VMware vecchie),
//! Realtek 8139 (QEMU, Bochs) e DEC 21140 (scheda di rete legacy di Hyper-V).

use crate::audio::low;
use crate::e1000::E1000;
use crate::paging::{map_mmio, phys_to_virt};
use crate::pci::{self, Device};
use crate::scsi::{rd, wr};
use crate::virtio;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};
use x86_64::instructions::port::Port;

pub trait Card: Send {
    fn mac(&self) -> [u8; 6];
    fn link(&self) -> bool {
        true
    }
    fn speed(&self) -> u32 {
        1000
    }
    /// Staccata dal computer.
    fn gone(&self) -> bool {
        false
    }
    /// Un pacchetto arrivato; vuoto se era rovinato.
    fn recv(&mut self) -> Option<Vec<u8>>;
    fn can_send(&self) -> bool;
    /// Si chiama solo dopo `can_send`. Al massimo 1514 byte.
    fn send(&mut self, d: &[u8]);
}

pub struct Nic {
    card: Box<dyn Card>,
    pub mac: [u8; 6],
    pub name: String,
    pub rx_packets: u64,
    pub tx_packets: u64,
    /// Durante la ricerca in rete: chi ha risposto alle domande ARP.
    pub seen: Option<Vec<Ipv4Addr>>,
}

impl Nic {
    pub fn new(card: Box<dyn Card>, name: &str) -> Nic {
        Nic { mac: card.mac(), card, name: name.into(), rx_packets: 0, tx_packets: 0, seen: None }
    }
    pub fn link_up(&self) -> bool {
        self.card.link()
    }
    pub fn gone(&self) -> bool {
        self.card.gone()
    }
    pub fn speed_mbps(&self) -> u32 {
        self.card.speed()
    }
    pub fn recv(&mut self) -> Option<Vec<u8>> {
        let p = self.card.recv()?;
        if !p.is_empty() {
            self.rx_packets += 1;
            crate::conta::card(false, p.len());
        }
        Some(p)
    }
    pub fn can_send(&self) -> bool {
        self.card.can_send()
    }
    pub fn send<R>(&mut self, len: usize, fill: impl FnOnce(&mut [u8]) -> R) -> R {
        let mut b = [0u8; 1536];
        let len = len.min(1514);
        let r = fill(&mut b[..len]);
        // Le schede piu' vecchie non allungano da sole i pacchetti corti.
        self.card.send(&b[..len.max(60)]);
        self.tx_packets += 1;
        crate::conta::card(true, len);
        r
    }
}

/// Il driver giusto per una scheda, se c'e'.
pub fn supported(d: &Device) -> Option<&'static str> {
    Some(match (d.vendor, d.device) {
        (0x8086, _) => return crate::e1000::supported(d).or_else(|| crate::cavo::supported(d)).or_else(|| crate::cavi::supported(d)),
        (0x1AF4, 0x1000 | 0x1041) => "virtio (KVM, Proxmox)",
        (0x15AD, 0x07B0) => "VMware vmxnet3",
        (0x1022, 0x2000) => "AMD PCnet",
        (0x10EC, 0x8139) => "Realtek RTL8139",
        (0x1011, 0x0009 | 0x0019) => "DEC 21140 (Hyper-V legacy)",
        _ => return crate::cavo::supported(d).or_else(|| crate::cavi::supported(d)),
    })
}

pub fn init(d: &Device) -> Option<Nic> {
    let name = supported(d)?;
    pci::enable_bus_master(d);
    pci::write32(d, 4, pci::read32(d, 4) & 0xFFFF | 1); // anche le porte
    let card: Box<dyn Card> = match (d.vendor, d.device) {
        _ if crate::cavo::supported(d).is_some() => crate::cavo::init(d)?,
        _ if crate::cavi::supported(d).is_some() => crate::cavi::init(d)?,
        (0x8086, _) => Box::new(E1000::init(d)?),
        (0x1AF4, _) => Box::new(Virtio::new(d)?),
        (0x15AD, _) => Box::new(Vmxnet3::new(d)?),
        (0x1022, _) => Box::new(Pcnet::new(d)?),
        (0x10EC, _) => Box::new(Rtl8139::new(d)?),
        _ => Box::new(Tulip::new(d)?),
    };
    Some(Nic::new(card, name))
}

pub fn inl(p: u16) -> u32 {
    unsafe { Port::<u32>::new(p).read() }
}
pub fn outl(p: u16, v: u32) {
    unsafe { Port::<u32>::new(p).write(v) }
}
pub fn inb(p: u16) -> u8 {
    unsafe { Port::<u8>::new(p).read() }
}
pub fn outb(p: u16, v: u8) {
    unsafe { Port::<u8>::new(p).write(v) }
}
pub fn inw(p: u16) -> u16 {
    unsafe { Port::<u16>::new(p).read() }
}
pub fn outw(p: u16, v: u16) {
    unsafe { Port::<u16>::new(p).write(v) }
}
/// Circa `n` microsecondi, senza bisogno del timer.
pub fn pause(n: u32) {
    for _ in 0..n {
        outb(0x80, 0);
    }
}
pub fn ports(d: &Device) -> Option<u16> {
    let b = pci::read32(d, 0x10);
    (b & 1 != 0 && b & 0xFFFC != 0).then_some((b & 0xFFFC) as u16)
}
pub fn copy(from: u64, len: usize) -> Vec<u8> {
    unsafe { core::slice::from_raw_parts(phys_to_virt(from), len) }.to_vec()
}
pub fn paste(to: u64, d: &[u8]) {
    unsafe { core::ptr::copy_nonoverlapping(d.as_ptr(), phys_to_virt(to), d.len()) }
}

/// Memoria contigua con parole da 32 bit condivise con la scheda.
#[derive(Clone, Copy)]
pub struct Ring {
    pub phys: u64,
}
impl Ring {
    pub fn get(&self, i: usize) -> u32 {
        unsafe { read_volatile((phys_to_virt(self.phys) as *const u32).add(i)) }
    }
    pub fn set(&self, i: usize, v: u32) {
        unsafe { write_volatile((phys_to_virt(self.phys) as *mut u32).add(i), v) }
    }
    pub fn set64(&self, i: usize, v: u64) {
        self.set(i, v as u32);
        self.set(i + 1, (v >> 32) as u32);
    }
}

/// `n` buffer da 2 KiB, due per pagina.
pub fn buffers(n: usize) -> Option<Vec<u64>> {
    let mut v = Vec::new();
    for _ in 0..n / 2 {
        let p = crate::memory::alloc_zeroed()?;
        v.extend([p, p + 2048]);
    }
    Some(v)
}

impl Card for E1000 {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.link_up()
    }
    fn speed(&self) -> u32 {
        self.speed_mbps()
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        E1000::recv(self)
    }
    fn can_send(&self) -> bool {
        E1000::can_send(self)
    }
    fn send(&mut self, d: &[u8]) {
        E1000::send(self, d.len(), |b| b.copy_from_slice(d))
    }
}

// ---------------- virtio-net ----------------

const HEAD: usize = 12;

struct Virtio {
    regs: virtio::Regs,
    rx: virtio::Ring,
    tx: virtio::Ring,
    rx_buf: Vec<u64>,
    tx_buf: Vec<u64>,
    status: bool,
}

impl Virtio {
    fn new(d: &Device) -> Option<Virtio> {
        let regs = virtio::attach(d)?;
        let f = regs.negotiate(1 << 5 | 1 << 16).ok()?;
        let (mut rx, tx) = (regs.ring(0)?, regs.ring(1)?);
        let (rx_buf, tx_buf) = (buffers(rx.n as usize)?, buffers(tx.n as usize)?);
        for (i, b) in rx_buf.iter().enumerate() {
            rx.post(i as u16, *b, 2048, true);
        }
        regs.ready();
        rx.bell();
        Some(Virtio { regs, rx, tx, rx_buf, tx_buf, status: f & 1 << 16 != 0 })
    }
}

impl Card for Virtio {
    fn mac(&self) -> [u8; 6] {
        core::array::from_fn(|i| virtio::rd8(self.regs.config + i as u64))
    }
    fn link(&self) -> bool {
        !self.status || virtio::rd16(self.regs.config + 6) & 1 != 0
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        let (id, len) = self.rx.done()?;
        let b = *self.rx_buf.get(id as usize)?;
        let len = (len as usize).clamp(HEAD, 2048) - HEAD;
        let v = copy(b + HEAD as u64, len);
        self.rx.post(id, b, 2048, true);
        self.rx.bell();
        Some(v)
    }
    fn can_send(&self) -> bool {
        self.tx.free()
    }
    fn send(&mut self, d: &[u8]) {
        while self.tx.done().is_some() {}
        let i = self.tx.slot();
        let b = self.tx_buf[i as usize];
        paste(b, &[0; HEAD]);
        paste(b + HEAD as u64, d);
        self.tx.post(i, b, (d.len() + HEAD) as u32, false);
        self.tx.bell();
    }
}

// ---------------- vmxnet3 ----------------

const VTX: usize = 128;
const VRX: usize = 128;
const VRX2: usize = 32;

struct Vmxnet3 {
    door: u64,
    regs: u64,
    tx: Ring,
    txc: Ring,
    rx: Ring,
    rxc: Ring,
    tx_buf: Vec<u64>,
    rx_buf: Vec<u64>,
    tx_next: usize,
    /// Descrittori di trasmissione liberi e posizione tra le conferme.
    room: core::cell::Cell<usize>,
    txc_at: core::cell::Cell<usize>,
    txc_gen: core::cell::Cell<u32>,
    rxc_at: usize,
    rxc_gen: u32,
    tx_gen: u32,
    rx_fill: usize,
    rx_gen: u32,
    mac: [u8; 6],
}

impl Vmxnet3 {
    fn cmd(&self, c: u32) -> u32 {
        wr(self.regs + 0x20, c);
        rd(self.regs + 0x20)
    }

    fn new(d: &Device) -> Option<Vmxnet3> {
        let door = map_mmio(pci::bar_mem(d, 0)?, 0x1000)?;
        let regs = map_mmio(pci::bar_mem(d, 1)?, 0x1000)?;
        let ring = || crate::memory::alloc_zeroed().map(|phys| Ring { phys });
        let (tx, txc, rx, rx2, rxc) = (ring()?, ring()?, ring()?, ring()?, ring()?);
        let mut n = Vmxnet3 {
            door, regs, tx, txc, rx, rxc, tx_buf: buffers(VTX)?, rx_buf: buffers(VRX)?, tx_next: 0, room: (VTX - 1).into(), txc_at: 0.into(), txc_gen: 1.into(),
            rxc_at: 0, rxc_gen: 1, tx_gen: 1, rx_fill: 0, rx_gen: 1, mac: [0; 6],
        };
        wr(regs + 0x20, 0xCAFE_0002); // reset
        if rd(regs) & 1 == 0 || rd(regs + 8) & 1 == 0 {
            return None;
        }
        wr(regs, 1);
        wr(regs + 8, 1);
        let (lo, hi) = (n.cmd(0xF00D_0003), n.cmd(0xF00D_0004));
        n.mac = [lo as u8, (lo >> 8) as u8, (lo >> 16) as u8, (lo >> 24) as u8, hi as u8, (hi >> 8) as u8];
        wr(regs + 0x28, lo);
        wr(regs + 0x30, hi);

        for i in 0..VRX - 1 {
            n.post_rx(i);
        }
        n.rx_fill = VRX - 1;
        // Seconda coda di ricezione: serve solo con i pacchetti giganti, ma deve esistere.
        let spare = crate::memory::alloc_zeroed()?;
        for i in 0..VRX2 - 1 {
            rx2.set64(i * 4, spare);
            rx2.set(i * 4 + 2, 2048 | 1 << 14 | 1 << 31);
        }

        let (s, q) = (ring()?, ring()?);
        s.set(0, 0xBABE_FEE1);
        s.set(2, 1 << 16 | 1 << 8); // versione del driver
        s.set(3, 2 | 1 << 2); // 64 bit, tipo "Linux": decide solo alcuni dettagli del protocollo
        s.set(4, 1);
        s.set(5, 1);
        s.set64(8, s.phys);
        s.set64(10, q.phys);
        s.set(12, 4096);
        s.set(13, 512);
        s.set(14, 1500);
        s.set(15, 1 | 1 << 16 | 1 << 24); // un pezzo per pacchetto, una coda per verso
        s.set(20, 1 << 8); // un solo interrupt, che non usiamo
        s.set(27, 1); // interrupt spenti
        s.set(30, 1 | 4 | 8); // per noi, per tutti, multicast
        q.set64(4, tx.phys);
        q.set64(8, txc.phys);
        q.set(14, VTX as u32);
        q.set(16, VTX as u32);
        let r = 64;
        q.set64(r + 4, rx.phys);
        q.set64(r + 6, rx2.phys);
        q.set64(r + 8, rxc.phys);
        q.set(r + 14, VRX as u32);
        q.set(r + 15, VRX2 as u32);
        q.set(r + 16, (VRX + VRX2) as u32);
        fence(Ordering::SeqCst);
        wr(regs + 0x10, s.phys as u32);
        wr(regs + 0x18, (s.phys >> 32) as u32);
        if n.cmd(0xCAFE_0000) != 0 {
            return None;
        }
        wr(door, 1);
        wr(door + 0x800, (VRX - 1) as u32);
        wr(door + 0xA00, (VRX2 - 1) as u32);
        wr(regs + 0x20, 0xCAFE_0003);
        Some(n)
    }

    fn post_rx(&mut self, i: usize) {
        self.rx.set64(i * 4, self.rx_buf[i]);
        fence(Ordering::SeqCst);
        self.rx.set(i * 4 + 2, 2048 | self.rx_gen << 31);
    }
}

impl Card for Vmxnet3 {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.cmd(0xF00D_0002) & 1 != 0
    }
    fn speed(&self) -> u32 {
        self.cmd(0xF00D_0002) >> 16
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        let c = self.rxc_at * 4;
        if self.rxc.get(c + 3) >> 31 != self.rxc_gen {
            return None;
        }
        fence(Ordering::SeqCst);
        let (w0, w2) = (self.rxc.get(c), self.rxc.get(c + 2));
        self.rxc_at += 1;
        if self.rxc_at == VRX + VRX2 {
            self.rxc_at = 0;
            self.rxc_gen ^= 1;
        }
        let (i, len) = ((w0 & 0xFFF) as usize, (w2 & 0x3FFF) as usize);
        if w0 >> 16 & 0x3FF != 0 || i >= VRX {
            return Some(Vec::new());
        }
        let v = if w0 >> 14 & 3 == 3 && w2 & 1 << 14 == 0 && len <= 2048 { copy(self.rx_buf[i], len) } else { Vec::new() };
        // Il posto lasciato libero prima torna alla scheda.
        self.post_rx(self.rx_fill);
        self.rx_fill += 1;
        if self.rx_fill == VRX {
            self.rx_fill = 0;
            self.rx_gen ^= 1;
        }
        wr(self.door + 0x800, self.rx_fill as u32);
        Some(v)
    }
    fn can_send(&self) -> bool {
        loop {
            let c = self.txc_at.get();
            if self.txc.get(c * 4 + 3) >> 31 != self.txc_gen.get() {
                break;
            }
            self.room.set(self.room.get() + 1);
            self.txc_at.set((c + 1) % VTX);
            if c + 1 == VTX {
                self.txc_gen.set(self.txc_gen.get() ^ 1);
            }
        }
        self.room.get() > 0
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.tx_next;
        paste(self.tx_buf[i], d);
        self.tx.set64(i * 4, self.tx_buf[i]);
        self.tx.set(i * 4 + 3, 1 << 12 | 1 << 13);
        fence(Ordering::SeqCst);
        self.tx.set(i * 4 + 2, d.len() as u32 | self.tx_gen << 14);
        fence(Ordering::SeqCst);
        self.room.set(self.room.get().saturating_sub(1));
        self.tx_next += 1;
        if self.tx_next == VTX {
            self.tx_next = 0;
            self.tx_gen ^= 1;
        }
        wr(self.door + 0x600, self.tx_next as u32);
    }
}

// ---------------- PCnet ----------------

const PN: usize = 64;

struct Pcnet {
    io: u16,
    rx: Ring,
    tx: Ring,
    buf: u64,
    rx_at: usize,
    tx_at: usize,
    mac: [u8; 6],
}

impl Pcnet {
    fn csr(&self, i: u32) -> u32 {
        outl(self.io + 0x14, i);
        inl(self.io + 0x10) & 0xFFFF
    }
    fn set_csr(&self, i: u32, v: u32) {
        outl(self.io + 0x14, i);
        outl(self.io + 0x10, v);
    }
    fn bcr(&self, i: u32) -> u32 {
        outl(self.io + 0x14, i);
        inl(self.io + 0x1C) & 0xFFFF
    }

    fn new(d: &Device) -> Option<Pcnet> {
        let io = ports(d)?;
        // Reset nelle due modalita', poi registri da 32 bit.
        inl(io + 0x18);
        inw(io + 0x14);
        pause(1000);
        // L'indirizzo si legge a byte solo prima di passare ai 32 bit.
        let mac = core::array::from_fn(|i| inb(io + i as u16));
        outl(io + 0x10, 0);
        // Anelli e buffer stanno sotto i 4 GiB: 64 + 64 pacchetti da 2 KiB.
        let ring = low(0)?;
        let n = Pcnet { io, rx: Ring { phys: ring }, tx: Ring { phys: ring + 1024 }, buf: low(6)?, rx_at: 0, tx_at: 0, mac };
        outl(io + 0x14, 20);
        outl(io + 0x1C, 2); // descrittori da 32 bit
        outl(io + 0x14, 2);
        outl(io + 0x1C, n.bcr(2) | 2); // collegamento scelto dalla scheda
        for i in 0..PN {
            n.rx.set(i * 4, n.rx_buf(i) as u32);
            n.rx.set(i * 4 + 2, 0);
            n.rx.set(i * 4 + 1, 1 << 31 | 0xF000 | (4096 - 2048));
            n.tx.set(i * 4, n.tx_buf(i) as u32);
        }
        let b = Ring { phys: ring + 2048 };
        b.set(0, 6 << 20 | 6 << 28); // 64 e 64 descrittori
        b.set(1, u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]));
        b.set(2, u32::from_le_bytes([mac[4], mac[5], 0, 0]));
        b.set(3, !0);
        b.set(4, !0);
        b.set(5, n.rx.phys as u32);
        b.set(6, n.tx.phys as u32);
        fence(Ordering::SeqCst);
        n.set_csr(1, b.phys as u32 & 0xFFFF);
        n.set_csr(2, (b.phys >> 16) as u32);
        n.set_csr(4, n.csr(4) | 0x0915);
        n.set_csr(0, 1);
        let mut ok = false;
        for _ in 0..10_000 {
            if n.csr(0) & 0x100 != 0 {
                ok = true;
                break;
            }
            pause(1);
        }
        n.set_csr(0, 0x102); // via, senza interrupt
        ok.then_some(n)
    }
    fn rx_buf(&self, i: usize) -> u64 {
        self.buf + i as u64 * 2048
    }
    fn tx_buf(&self, i: usize) -> u64 {
        self.buf + (PN + i) as u64 * 2048
    }
}

impl Card for Pcnet {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link(&self) -> bool {
        self.bcr(4) & 0x80 != 0
    }
    fn speed(&self) -> u32 {
        100
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        let i = self.rx_at;
        let s = self.rx.get(i * 4 + 1);
        if s >> 31 != 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let len = (self.rx.get(i * 4 + 2) & 0xFFF) as usize;
        // Inizio e fine nello stesso pezzo, senza errori; la lunghezza comprende i 4 byte di controllo.
        let v = if s >> 24 & 0x43 == 3 && len > 4 && len <= 2048 { copy(self.rx_buf(i), len - 4) } else { Vec::new() };
        self.rx.set(i * 4 + 2, 0);
        fence(Ordering::SeqCst);
        self.rx.set(i * 4 + 1, 1 << 31 | 0xF000 | (4096 - 2048));
        self.rx_at = (i + 1) % PN;
        Some(v)
    }
    fn can_send(&self) -> bool {
        self.tx.get(self.tx_at * 4 + 1) >> 31 == 0
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.tx_at;
        paste(self.tx_buf(i), d);
        self.tx.set(i * 4 + 2, 0);
        fence(Ordering::SeqCst);
        self.tx.set(i * 4 + 1, 1 << 31 | 3 << 24 | 0xF000 | (4096 - d.len() as u32));
        fence(Ordering::SeqCst);
        self.set_csr(0, 8); // da spedire subito
        self.tx_at = (i + 1) % PN;
    }
}

// ---------------- Realtek 8139 ----------------

const RSIZE: usize = 32768;

struct Rtl8139 {
    io: u16,
    rx: u64,
    tx: u64,
    at: usize,
    slot: u16,
}

impl Rtl8139 {
    fn new(d: &Device) -> Option<Rtl8139> {
        let io = ports(d)?;
        outb(io + 0x52, 0); // accesa
        outb(io + 0x37, 0x10);
        for _ in 0..10_000 {
            if inb(io + 0x37) & 0x10 == 0 {
                break;
            }
            pause(1);
        }
        let n = Rtl8139 { io, rx: low(4)?, tx: low(1)?, at: 0, slot: 0 };
        outl(io + 0x30, n.rx as u32);
        outw(io + 0x3C, 0);
        outb(io + 0x37, 0x0C);
        outl(io + 0x40, 0x0300_0700);
        outl(io + 0x44, 7 << 8 | 2 << 11 | 0x80 | 0x0E); // anello da 32 KiB; i pacchetti possono sbordare
        for i in 0..4 {
            outl(io + 0x20 + 4 * i, n.tx as u32 + 2048 * i as u32);
        }
        outl(io + 8, !0);
        outl(io + 12, !0);
        Some(n)
    }
}

impl Card for Rtl8139 {
    fn mac(&self) -> [u8; 6] {
        core::array::from_fn(|i| inb(self.io + i as u16))
    }
    fn link(&self) -> bool {
        inb(self.io + 0x58) & 4 == 0
    }
    fn speed(&self) -> u32 {
        100
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        if inb(self.io + 0x37) & 1 != 0 {
            return None;
        }
        let h = Ring { phys: self.rx + self.at as u64 }.get(0);
        let len = (h >> 16) as usize;
        if h & 1 == 0 || !(8..=1600).contains(&len) {
            // L'anello non torna piu': si ricomincia.
            outb(self.io + 0x37, 4);
            outb(self.io + 0x37, 0x0C);
            self.at = 0;
            outw(self.io + 0x38, 0xFFF0);
            return Some(Vec::new());
        }
        let v = copy(self.rx + self.at as u64 + 4, len - 4);
        self.at = (self.at + len + 7) & !3;
        self.at %= RSIZE;
        outw(self.io + 0x38, (self.at as u16).wrapping_sub(16));
        Some(v)
    }
    fn can_send(&self) -> bool {
        inl(self.io + 0x10 + 4 * self.slot) & 1 << 13 != 0
    }
    fn send(&mut self, d: &[u8]) {
        paste(self.tx + 2048 * self.slot as u64, d);
        fence(Ordering::SeqCst);
        outl(self.io + 0x10 + 4 * self.slot, d.len() as u32);
        self.slot = (self.slot + 1) % 4;
    }
}

// ---------------- DEC 21140 ----------------

const TN: usize = 32;

struct Tulip {
    io: u16,
    rx: Ring,
    tx: Ring,
    buf: u64,
    rx_at: usize,
    tx_at: usize,
    mac: [u8; 6],
}

impl Tulip {
    /// Una parola della memoria seriale della scheda, dove sta l'indirizzo.
    fn rom(io: u16, at: u32) -> u16 {
        let port = io + 9 * 8;
        let set = |v: u32| {
            outl(port, 1 << 11 | v);
            pause(2);
        };
        let clock = |bit: u32| {
            set(1 << 14 | 1 | bit << 2);
            set(1 << 14 | 3 | bit << 2);
            let r = inl(port) >> 3 & 1;
            set(1 << 14 | 1 | bit << 2);
            r
        };
        set(0);
        set(1);
        for k in (0..9).rev() {
            clock((6 << 6 | at) >> k & 1);
        }
        let v = (0..16).fold(0u16, |a, _| a << 1 | clock(0) as u16);
        outl(port, 0);
        v
    }

    fn new(d: &Device) -> Option<Tulip> {
        let io = ports(d)?;
        outl(io, 1);
        pause(200);
        outl(io, 0);
        // Il formato recente ha l'indirizzo al byte 20, il piu' vecchio all'inizio.
        let word = |i: u32| Self::rom(io, i).to_le_bytes();
        let read = |at: u32| -> [u8; 6] {
            let (a, b, c) = (word(at), word(at + 1), word(at + 2));
            [a[0], a[1], b[0], b[1], c[0], c[1]]
        };
        let good = |m: &[u8; 6]| m[0] & 1 == 0 && *m != [0; 6] && *m != [0xFF; 6];
        let mac = [read(10), read(0)].into_iter().find(good)?;
        let ring = low(0)?;
        let n = Tulip { io, rx: Ring { phys: ring }, tx: Ring { phys: ring + 2048 }, buf: low(5)?, rx_at: 0, tx_at: 0, mac };
        for i in 0..TN {
            let end = if i + 1 == TN { 1 << 25 } else { 0 };
            n.rx.set(i * 4 + 1, 2044 | end);
            n.rx.set(i * 4 + 2, (n.buf + i as u64 * 2048) as u32);
            n.rx.set(i * 4, 1 << 31);
            n.tx.set(i * 4 + 1, end);
        }
        fence(Ordering::SeqCst);
        outl(io + 7 * 8, 0);
        outl(io + 3 * 8, n.rx.phys as u32);
        outl(io + 4 * 8, n.tx.phys as u32);
        // Pacchetti interi in memoria, tutti i destinatari (evita la tabella dei filtri), avvio.
        outl(io + 6 * 8, 1 << 25 | 1 << 21 | 1 << 18 | 1 << 13 | 1 << 6 | 1 << 1);
        outl(io + 2 * 8, 0);
        Some(n)
    }
}

impl Card for Tulip {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn speed(&self) -> u32 {
        100
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        let i = self.rx_at;
        let s = self.rx.get(i * 4);
        if s >> 31 != 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let len = (s >> 16 & 0x3FFF) as usize;
        let v = if s & 0x8300 == 0x300 && len > 4 && len <= 2044 { copy(self.buf + i as u64 * 2048, len - 4) } else { Vec::new() };
        // Riceve tutto: qui si tiene solo cio' che e' per noi.
        let v = if v.len() >= 14 && (v[0] & 1 != 0 || v[..6] == self.mac) { v } else { Vec::new() };
        self.rx.set(i * 4, 1 << 31);
        self.rx_at = (i + 1) % TN;
        outl(self.io + 2 * 8, 0);
        Some(v)
    }
    fn can_send(&self) -> bool {
        self.tx.get(self.tx_at * 4) >> 31 == 0
    }
    fn send(&mut self, d: &[u8]) {
        let i = self.tx_at;
        let b = self.buf + (TN + i) as u64 * 2048;
        paste(b, d);
        let end = if i + 1 == TN { 1 << 25 } else { 0 };
        self.tx.set(i * 4 + 1, 3 << 29 | end | d.len() as u32);
        self.tx.set(i * 4 + 2, b as u32);
        fence(Ordering::SeqCst);
        self.tx.set(i * 4, 1 << 31);
        fence(Ordering::SeqCst);
        outl(self.io + 8, 0);
        self.tx_at = (i + 1) % TN;
    }
}

