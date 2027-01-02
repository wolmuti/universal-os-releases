//! USB: controller xHCI, EHCI, OHCI e UHCI, hub, dispositivi che si attaccano e si staccano.
//! Tastiere, mouse e tavolette stanno in `hid`, chiavette e dischi in `massa`.
//! Tutto a controllo diretto dal ciclo principale, senza interrupt.

pub mod carta;
mod ehci;
pub mod hid;
mod massa;
pub mod occhio;
pub mod radio;
pub mod suono;
mod ohci;
mod rete;
mod uhci;
mod xhci;

use crate::ospite::Pointer;
use crate::paging::phys_to_virt;
use crate::pci::{self, Device};
use crate::scsi::until;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU64, Ordering};
use hid::Hid;
use spin::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speed {
    Low,
    Full,
    High,
    Super,
}

/// Dove si trova un dispositivo nell'albero degli hub.
#[derive(Clone, Copy)]
pub struct Place {
    /// Porta del controller, da 1.
    root: u8,
    /// Porte attraversate dopo la prima, quattro bit ciascuna.
    route: u32,
    depth: u8,
    speed: Speed,
    /// Per i dispositivi lenti dietro un hub veloce: l'hub (numero del controller) e la sua porta.
    tt: Option<(usize, u8)>,
}

/// Un canale descritto dal dispositivo.
#[derive(Clone, Copy, Debug)]
pub struct Endpoint {
    /// Bit 7: in arrivo.
    pub addr: u8,
    /// 1 a tempo (video), 2 a blocchi, 3 periodico.
    pub kind: u8,
    pub size: u16,
    pub interval: u8,
    /// Pacchetti in piu' a ogni turno.
    pub burst: u8,
    /// Gruppi di pacchetti in piu' a ogni turno (solo USB 3).
    pub mult: u8,
}

impl Endpoint {
    /// I byte che passano al massimo a ogni turno.
    pub fn turn(&self) -> usize {
        self.size as usize * (self.burst as usize + 1) * (self.mult as usize + 1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    /// Il dispositivo rifiuta: il canale va riaperto con `unhalt`.
    Stall,
    Broken,
}

/// Un controller. Dispositivi e canali si indicano con un numero deciso da lui.
trait Host: Send {
    fn ports(&self) -> u8;
    /// (collegato, cambiato dall'ultima domanda)
    fn status(&mut self, port: u8) -> (bool, bool);
    /// Staccato, anche per un attimo, da quando si e' guardato lo stato.
    fn unplugged(&self, port: u8) -> bool;
    /// Risveglia il dispositivo su una porta; niente se non e' per questo controller.
    fn reset(&mut self, port: u8) -> Option<Speed>;
    /// Assegna l'indirizzo al dispositivo appena risvegliato.
    fn attach(&mut self, at: &Place) -> Option<usize>;
    fn detach(&mut self, dev: usize);
    /// Il dispositivo e' un hub con `ports` porte.
    fn hub(&mut self, _dev: usize, _ports: u8, _think: u8) {}
    /// Una richiesta sul canale di controllo; restituisce i byte passati. Al massimo 4096.
    /// Il verso sta nel primo byte della richiesta.
    fn control(&mut self, dev: usize, req: [u8; 8], data: &mut [u8]) -> Option<usize>;
    /// La dimensione vera dei pacchetti del canale di controllo, letta dal descrittore.
    fn packet(&mut self, dev: usize, size: u16) -> bool;
    fn open(&mut self, dev: usize, e: &Endpoint) -> Option<usize>;
    /// Il trasferimento piu' lungo che `start` accetta.
    fn most(&self) -> usize;
    /// Comincia un trasferimento; la memoria e' contigua, sotto i 4 GB.
    fn start(&mut self, pipe: usize, phys: u64, len: usize);
    /// L'esito, quando c'e'.
    fn done(&mut self, pipe: usize) -> Option<Result<usize, Fault>>;
    /// Rinuncia a un trasferimento in corso.
    fn cancel(&mut self, pipe: usize);
    /// Dopo uno stallo: il canale riparte da capo.
    fn unhalt(&mut self, pipe: usize);
    /// Apre un canale a tempo in arrivo e lo fa partire: i dati si raccolgono con `pour`.
    fn flow(&mut self, _dev: usize, _e: &Endpoint) -> Option<usize> {
        None
    }
    /// Consegna i pacchetti arrivati, in ordine; i buchi non si vedono.
    fn pour(&mut self, _pipe: usize, _sink: &mut dyn FnMut(&[u8])) {}
    /// Apre un canale a tempo in partenza (suono): i pacchetti si danno con `feed`.
    fn gush(&mut self, _dev: usize, _e: &Endpoint) -> Option<usize> {
        None
    }
    /// Accoda un pacchetto (vuoto: niente); restituisce quanti aspettano ancora di partire.
    fn feed(&mut self, _pipe: usize, _data: &[u8]) -> Option<usize> {
        None
    }
    /// Chiude un canale aperto con `flow`.
    fn shut(&mut self, _pipe: usize) {}
}

struct Dev {
    uid: u32,
    /// Numero per il controller.
    id: usize,
    /// Hub (uid) e porta a cui e' attaccato; hub 0: il controller.
    parent: (u32, u8),
    place: Place,
    hids: Vec<Hid>,
    /// Porte, se e' un hub.
    hub: u8,
    name: String,
    /// Produttore e modello.
    ids: (u16, u16),
    /// Classe e sottoclasse delle interfacce.
    faces: Vec<(u8, u8)>,
    speed: Speed,
}

/// Un dispositivo collegato, per la Gestione periferiche.
#[derive(Clone)]
pub struct Info {
    pub name: String,
    pub ids: (u16, u16),
    pub faces: Vec<(u8, u8)>,
    pub speed: &'static str,
    /// Tastiere e mouse riconosciuti.
    pub inputs: usize,
    pub hub: bool,
    pub handle: Handle,
}

pub fn list() -> Vec<Info> {
    locked(|b| {
        let mut out = Vec::new();
        for (bus, b) in b.iter().enumerate() {
            out.extend(b.devs.iter().map(|d| Info {
                name: d.name.clone(),
                ids: d.ids,
                faces: d.faces.clone(),
                speed: match d.speed {
                    Speed::Low => "1,5 Mbit/s",
                    Speed::Full => "12 Mbit/s",
                    Speed::High => "480 Mbit/s",
                    Speed::Super => "5 Gbit/s",
                },
                inputs: d.hids.len(),
                hub: d.hub > 0,
                handle: Handle { bus, uid: d.uid },
            }));
        }
        out
    })
}

/// I controller accesi e le porte in cui un dispositivo non ha risposto.
pub fn hosts() -> (usize, usize) {
    locked(|b| (b.len(), b.iter().map(|b| b.bad.iter().filter(|x| x.1 >= 3).count()).sum()))
}

struct Bus {
    host: Box<dyn Host>,
    devs: Vec<Dev>,
    /// Porte con un dispositivo che non siamo riusciti a usare: (hub, porta, tentativi).
    bad: Vec<((u32, u8), u8)>,
}

static BUS: Mutex<Vec<Bus>> = Mutex::new(Vec::new());
static NEXT: Mutex<u32> = Mutex::new(1);

/// Un dispositivo, per chi lo usa da fuori (dischi, rete, radio).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Handle {
    bus: usize,
    uid: u32,
}

/// Cio' che la ricerca ha trovato e che un altro modulo deve prendere in carico.
enum Found {
    Disk(Handle, massa::Spec),
    Net(Handle, rete::Spec),
    Paper(carta::Paper),
    Eye(occhio::Eye),
    Sound(suono::Sound),
    Radio(radio::Radio),
    Gone(Handle),
}

fn mem8(p: u64, at: usize) -> *mut u8 {
    unsafe { phys_to_virt(p).add(at) }
}
fn put(p: u64, at: usize, v: u32) {
    unsafe { write_volatile(mem8(p, at * 4) as *mut u32, v) }
}
fn get(p: u64, at: usize) -> u32 {
    unsafe { read_volatile(mem8(p, at * 4) as *const u32) }
}
fn wait(ms: u64) {
    until(ms, || false);
}

fn locked<T>(f: impl FnOnce(&mut Vec<Bus>) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut BUS.lock()))
}

/// Accende i controller e cerca i dispositivi. Da chiamare prima di montare i dischi.
pub fn init() {
    let mut all: Vec<(Device, u8)> = pci::scan().into_iter().filter(|d| (d.class, d.subclass) == (0x0C, 0x03)).map(|d| (d, (pci::read32(&d, 8) >> 8) as u8)).collect();
    // Prima i controller piu' veloci: prendono le porte in comune e lasciano agli altri il resto.
    all.sort_by_key(|d| [0x30, 0x20, 0x10, 0x00].iter().position(|k| *k == d.1).unwrap_or(9));
    for (d, kind) in all {
        let host: Option<Box<dyn Host>> = match kind {
            0x00 => uhci::Uhci::new(&d).map(|h| Box::new(h) as _),
            0x10 => ohci::Ohci::new(&d).map(|h| Box::new(h) as _),
            0x20 => ehci::Ehci::new(&d).map(|h| Box::new(h) as _),
            0x30 => xhci::Xhci::new(&d).map(|h| Box::new(h) as _),
            _ => None,
        };
        match host {
            Some(host) => BUS.lock().push(Bus { host, devs: Vec::new(), bad: Vec::new() }),
            None => crate::serial_log(format_args!("[usb] controller {:04x}:{:04x} non avviato", d.vendor, d.device)),
        }
    }
    if BUS.lock().is_empty() {
        return;
    }
    wait(150);
    // Dopo l'accensione alcune chiavette si fanno vedere con calma.
    let mut quiet = 0;
    for _ in 0..12 {
        quiet = if look() { 0 } else { quiet + 1 };
        if quiet == 3 {
            break;
        }
        wait(100);
    }
}

/// Riga per i messaggi di avvio: tastiere, mouse, puntatori precisi, dischi.
pub fn summary() -> Option<[usize; 4]> {
    let mut n = locked(|b| {
        let mut n = [0; 4];
        for h in b.iter().flat_map(|b| &b.devs).flat_map(|d| &d.hids) {
            n[if h.is_keyboard() { 0 } else if h.is_precise() { 2 } else { 1 }] += 1;
        }
        n
    });
    n[3] = crate::ide::DRIVES.lock().iter().filter(|d| d.usb.is_some()).count();
    (n != [0; 4]).then_some(n)
}

/// I nomi dei dispositivi collegati.
pub fn names() -> Vec<String> {
    locked(|b| b.iter().flat_map(|b| &b.devs).filter(|d| d.hub == 0).map(|d| d.name.clone()).collect())
}

/// Un giro su tutte le porte. Dice se e' cambiato qualcosa.
fn look() -> bool {
    let mut found = Vec::new();
    let mut changed = false;
    locked(|all| {
        for (i, b) in all.iter_mut().enumerate() {
            changed |= b.look(i, &mut found);
        }
    });
    // Senza il blocco: i dischi parlano a loro volta con il bus.
    for f in found {
        match f {
            Found::Disk(h, s) => massa::add(h, s),
            Found::Net(h, s) => match rete::start(h, s) {
                Some(card) => crate::net::offer(crate::nic::Nic::new(card, &h.name())),
                None => crate::serial_log(format_args!("[usb] rete non avviata: {}", h.name())),
            },
            Found::Paper(p) => carta::add(p),
            Found::Eye(e) => occhio::add(e),
            Found::Sound(s) => suono::add(s),
            Found::Radio(r) => radio::add(r),
            Found::Gone(h) => {
                massa::gone(h);
                carta::gone(h);
                occhio::gone(h);
                suono::gone(h);
                radio::gone(h);
            }
        }
    }
    changed
}

/// Solo i tasti delle tastiere USB, nella coda comune: per chi li legge prima che il sistema sia partito.
pub fn keys() {
    let mut out = Vec::new();
    locked(|all| {
        for b in all.iter_mut() {
            for d in &mut b.devs {
                for h in d.hids.iter_mut().filter(|h| h.is_keyboard()) {
                    h.read(b.host.as_mut(), &mut out);
                }
            }
        }
    });
}

/// Dal ciclo principale: movimenti e tasti; ogni tanto un giro sulle porte.
pub fn pointer() -> Vec<Pointer> {
    static TURN: AtomicU64 = AtomicU64::new(0);
    let mut out = Vec::new();
    let any = locked(|all| {
        for b in all.iter_mut() {
            for d in &mut b.devs {
                for h in &mut d.hids {
                    h.read(b.host.as_mut(), &mut out);
                }
            }
        }
        !all.is_empty()
    });
    let now = crate::interrupts::uptime_ms();
    if any && now >= TURN.load(Ordering::Relaxed) {
        TURN.store(now + 700, Ordering::Relaxed);
        look();
    }
    crate::dente::legame::tick(&mut out);
    out
}

impl Bus {
    fn look(&mut self, me: usize, found: &mut Vec<Found>) -> bool {
        let mut changed = false;
        let mut spots: Vec<(u32, u8)> = (1..=self.host.ports()).map(|p| (0, p)).collect();
        let mut i = 0;
        for d in self.devs.iter().filter(|d| d.hub > 0) {
            spots.extend((1..=d.hub).map(|p| (d.uid, p)));
        }
        while i < spots.len() {
            let at = spots[i];
            i += 1;
            let Some((here, moved)) = self.status(at) else { continue };
            let old = self.devs.iter().find(|d| d.parent == at).map(|d| d.uid);
            if let Some(uid) = old.filter(|_| !here || moved) {
                self.remove(uid, me, found);
                changed = true;
            }
            if !here || moved {
                self.bad.retain(|b| b.0 != at);
            }
            let tries = self.bad.iter().find(|b| b.0 == at).map_or(0, |b| b.1);
            if here && (old.is_none() || moved) && tries < 3 {
                match self.add(at, me, found) {
                    Some((uid, hub)) => {
                        spots.extend((1..=hub).map(|p| (uid, p)));
                        changed = true;
                    }
                    None => {
                        self.bad.retain(|b| b.0 != at);
                        self.bad.push((at, tries + 1));
                    }
                }
            }
        }
        changed
    }

    fn status(&mut self, at: (u32, u8)) -> Option<(bool, bool)> {
        if at.0 == 0 {
            return Some(self.host.status(at.1));
        }
        let id = self.devs.iter().find(|d| d.uid == at.0)?.id;
        let mut s = [0u8; 4];
        self.host.control(id, [0xA3, 0, 0, 0, at.1, 0, 4, 0], &mut s).filter(|n| *n == 4)?;
        if s[2] & 1 != 0 {
            self.host.control(id, [0x23, 1, 16, 0, at.1, 0, 0, 0], &mut []);
        }
        Some((s[0] & 1 != 0, s[2] & 1 != 0))
    }

    fn remove(&mut self, uid: u32, me: usize, found: &mut Vec<Found>) {
        while let Some(child) = self.devs.iter().find(|d| d.parent.0 == uid).map(|d| d.uid) {
            self.remove(child, me, found);
        }
        self.bad.retain(|b| b.0.0 != uid);
        if let Some(i) = self.devs.iter().position(|d| d.uid == uid) {
            let d = self.devs.remove(i);
            crate::serial_log(format_args!("[usb] staccato: {}", d.name));
            self.host.detach(d.id);
            d.hids.into_iter().for_each(|h| h.free());
            found.push(Found::Gone(Handle { bus: me, uid }));
        }
    }

    /// Risveglia, riconosce e apre un dispositivo. Restituisce il suo numero e le porte se e' un hub.
    fn add(&mut self, at: (u32, u8), me: usize, found: &mut Vec<Found>) -> Option<(u32, u8)> {
        wait(100); // il contatto si deve assestare
        let place = if at.0 == 0 {
            Place { root: at.1, route: 0, depth: 0, speed: self.host.reset(at.1)?, tt: None }
        } else {
            let (id, up) = self.devs.iter().find(|d| d.uid == at.0).map(|d| (d.id, d.place))?;
            if up.depth >= 5 {
                return None;
            }
            let speed = self.wake(id, at.1, up.speed)?;
            Place {
                root: up.root,
                route: up.route | (at.1.min(15) as u32) << (up.depth * 4),
                depth: up.depth + 1,
                speed,
                tt: if speed == Speed::High || speed == Speed::Super { None } else if up.speed == Speed::High { Some((id, at.1)) } else { up.tt },
            }
        };
        let id = self.host.attach(&place)?;
        let uid = {
            let mut n = NEXT.lock();
            *n += 1;
            *n
        };
        let me = Handle { bus: me, uid };
        let Some(d) = self.setup(id, at, me, place, found) else {
            self.host.detach(id);
            return None;
        };
        crate::serial_log(format_args!("[usb] {} ({:?})", d.name, place.speed));
        let hub = d.hub;
        self.devs.push(d);
        Some((uid, hub))
    }

    /// Riavvio di una porta di un hub.
    fn wake(&mut self, id: usize, port: u8, up: Speed) -> Option<Speed> {
        let h = &mut self.host;
        h.control(id, [0x23, 3, 4, 0, port, 0, 0, 0], &mut [])?;
        let mut s = [0u8; 4];
        let mut ok = false;
        for _ in 0..40 {
            wait(10);
            h.control(id, [0xA3, 0, 0, 0, port, 0, 4, 0], &mut s)?;
            if s[2] & 1 << 4 != 0 && s[0] & 1 << 4 == 0 {
                ok = true;
                break;
            }
        }
        h.control(id, [0x23, 1, 20, 0, port, 0, 0, 0], &mut []);
        h.control(id, [0x23, 1, 16, 0, port, 0, 0, 0], &mut []);
        wait(15);
        if !ok || s[0] & 3 != 3 {
            return None;
        }
        Some(if up == Speed::Super { Speed::Super } else if s[1] & 4 != 0 { Speed::High } else if s[1] & 2 != 0 { Speed::Low } else { Speed::Full })
    }

    fn text(&mut self, id: usize, i: u8) -> Option<String> {
        if i == 0 {
            return None;
        }
        let mut b = [0u8; 128];
        let n = self.host.control(id, [0x80, 6, i, 3, 9, 4, 128, 0], &mut b)?;
        let w: Vec<u16> = b[2.min(n)..n.min(b[0] as usize)].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(String::from(String::from_utf16_lossy(&w).trim())).filter(|s| !s.is_empty())
    }

    fn setup(&mut self, id: usize, parent: (u32, u8), me: Handle, place: Place, found: &mut Vec<Found>) -> Option<Dev> {
        let mut d = [0u8; 18];
        // Alcuni dispositivi rispondono male alla prima domanda.
        let mut n = 0;
        for _ in 0..3 {
            n = self.host.control(id, [0x80, 6, 0, 1, 0, 0, 8, 0], &mut d[..8]).unwrap_or(0);
            if n >= 8 {
                break;
            }
            wait(50);
        }
        if n < 8 || !self.host.packet(id, if place.speed == Speed::Super { 512 } else { d[7] as u16 }) {
            return None;
        }
        self.host.control(id, [0x80, 6, 0, 1, 0, 0, 18, 0], &mut d)?;
        let name = self.text(id, d[15]).unwrap_or_else(|| alloc::format!("{:02x}{:02x}:{:02x}{:02x}", d[9], d[8], d[11], d[10]));
        // Con piu' configurazioni vale la prima che sappiamo usare; RNDIS solo se non c'e' di meglio.
        let mut conf = Vec::new();
        for i in 0..d[17].clamp(1, 4) {
            let Some(c) = self.config(id, i) else { continue };
            let f = faces(&c);
            let good = d[4] == 9 || asix(&d) || f.iter().any(|f| matches!((f.class, f.sub), (3 | 7 | 8 | 14, _) | (0xE0, 1) | (2, 6 | 0x0D)));
            let fair = f.iter().any(Face::rndis);
            if good || conf.is_empty() || fair && !faces(&conf).iter().any(Face::rndis) {
                conf = c;
            }
            if good {
                break;
            }
        }
        if conf.len() < 9 {
            return None;
        }
        self.host.control(id, [0, 9, conf[5], 0, 0, 0, 0, 0], &mut [])?;
        let mut dev = Dev { uid: me.uid, id, parent, place, hids: Vec::new(), hub: 0, name, ids: (u16::from_le_bytes([d[8], d[9]]), u16::from_le_bytes([d[10], d[11]])), faces: Vec::new(), speed: place.speed };
        if d[4] == 9 {
            dev.hub = self.open_hub(id, place)?;
            return Some(dev);
        }
        let all = faces(&conf);
        dev.faces = all.iter().filter(|f| f.alt == 0).map(|f| (f.class, f.sub)).collect();
        for f in &all {
            match (f.class, f.sub, f.proto) {
                (3, _, _) if f.alt == 0 => self.open_hid(id, f, &mut dev.hids),
                (8, 6 | 5 | 2, 0x50) if f.alt == 0 => {
                    let one = |dir: u8| f.eps.iter().find(|e| e.kind == 2 && e.addr & 0x80 == dir);
                    let (Some(i), Some(o)) = (one(0x80), one(0)) else { continue };
                    let (Some(input), Some(output)) = (self.host.open(id, i), self.host.open(id, o)) else { continue };
                    let mut l = [0u8];
                    let luns = self.host.control(id, [0xA1, 0xFE, 0, 0, f.number, 0, 1, 0], &mut l).map_or(1, |_| l[0].min(7) + 1);
                    found.push(Found::Disk(me, massa::Spec { face: f.number, input, output, ends: (i.addr, o.addr), luns }));
                }
                (0xFF, 0xFF, _) if f.alt == 0 && asix(&d) => found.extend(self.open_net(id, me, f, &all, rete::Kind::Asix)),
                (2, 6 | 0x0D, _) => found.extend(self.open_net(id, me, f, &all, if f.sub == 6 { rete::Kind::Ecm } else { rete::Kind::Ncm })),
                _ if f.rndis() => found.extend(self.open_net(id, me, f, &all, rete::Kind::Rndis)),
                _ => {}
            }
        }
        found.extend(self.open_paper(id, me, &all, &dev));
        found.extend(occhio::know(me, &dev.name, &all).map(Found::Eye));
        found.extend(suono::know(me, &dev.name, &all).map(Found::Sound));
        found.extend(radio::know(me, &d, conf[5], &all, place.speed).map(Found::Radio));
        Some(dev)
    }

    /// Stampanti: se parlano HTTP si prendono fino a tre di quei canali, altrimenti quello all'antica.
    fn open_paper(&mut self, id: usize, me: Handle, all: &[Face], dev: &Dev) -> Option<Found> {
        let mut take = |f: &Face| {
            let one = |dir: u8| f.eps.iter().find(|e| e.kind == 2 && e.addr & 0x80 == dir);
            let (i, o) = (one(0x80)?, one(0)?);
            if f.alt != 0 {
                self.host.control(id, [1, 11, f.alt, 0, f.number, 0, 0, 0], &mut [])?;
            }
            Some(carta::chan(f.number, self.host.open(id, i)?, self.host.open(id, o)?, i, o))
        };
        let mut http: Vec<carta::Chan> = Vec::new();
        for f in all.iter().filter(|f| (f.class, f.sub, f.proto) == (7, 1, 4)) {
            if http.len() < 3 && http.iter().all(|c| c.face != f.number) {
                http.extend(take(f));
            }
        }
        let mut says = String::new();
        let mut raw = None;
        if http.is_empty() {
            let f = all.iter().find(|f| f.class == 7 && f.sub == 1 && matches!(f.proto, 2 | 3)).or_else(|| all.iter().find(|f| f.class == 7 && f.sub == 1))?;
            // Quelle a senso unico hanno solo il canale di andata.
            let o = f.eps.iter().find(|e| e.kind == 2 && e.addr & 0x80 == 0)?;
            raw = take(f).or_else(|| Some(carta::chan(f.number, 0, self.host.open(id, o)?, o, o)));
            let mut b = [0u8; 1024];
            let n = self.host.control(id, [0xA1, 0, 0, 0, f.alt, f.number, 0, 4], &mut b).unwrap_or(0);
            says = String::from_utf8_lossy(&b[2.min(n)..n.min(u16::from_be_bytes([b[0], b[1]]) as usize)]).into_owned();
            raw.as_ref()?;
        }
        Some(Found::Paper(carta::Paper { dev: me, name: dev.name.clone(), ids: dev.ids, http, raw, says }))
    }

    fn config(&mut self, id: usize, i: u8) -> Option<Vec<u8>> {
        let mut c = [0u8; 9];
        self.host.control(id, [0x80, 6, i, 2, 0, 0, 9, 0], &mut c).filter(|n| *n == 9)?;
        let total = u16::from_le_bytes([c[2], c[3]]).clamp(9, 4096);
        let mut conf = alloc::vec![0u8; total as usize];
        let [lo, hi] = total.to_le_bytes();
        let n = self.host.control(id, [0x80, 6, i, 2, 0, 0, lo, hi], &mut conf).filter(|n| *n >= 9)?;
        conf.truncate(n);
        Some(conf)
    }

    fn open_net(&mut self, id: usize, me: Handle, f: &Face, all: &[Face], kind: rete::Kind) -> Option<Found> {
        // I dati stanno nell'interfaccia seguente, nella variante che ha i due canali.
        let own = kind == rete::Kind::Asix;
        let d = all.iter().find(|d| (if own { d.number == f.number && d.alt == f.alt } else { d.class == 0x0A && d.number > f.number }) && d.eps.iter().filter(|e| e.kind == 2).count() == 2)?;
        let one = |dir: u8| d.eps.iter().find(|e| e.kind == 2 && e.addr & 0x80 == dir);
        let (i, o) = (one(0x80)?, one(0)?);
        let mac = self.text(id, f.mac).and_then(|s| {
            let mut m = [0u8; 6];
            m.iter_mut().enumerate().try_for_each(|(k, b)| {
                *b = u8::from_str_radix(s.get(k * 2..k * 2 + 2)?, 16).ok()?;
                Some(())
            })?;
            Some(m)
        });
        let (input, output) = (self.host.open(id, i)?, self.host.open(id, o)?);
        Some(Found::Net(me, rete::Spec { kind, control: f.number, data: (d.number, d.alt), input, output, ends: (i.addr, o.addr), packet: o.size as usize, mac }))
    }

    fn open_hid(&mut self, id: usize, f: &Face, out: &mut Vec<Hid>) {
        let h = &mut self.host;
        let keys = (f.sub, f.proto) == (1, 1);
        let Some(e) = f.eps.iter().find(|e| e.kind == 3 && e.addr & 0x80 != 0) else { return };
        let mut r = Vec::new();
        if keys {
            h.control(id, [0x21, 0x0B, 0, 0, f.number, 0, 0, 0], &mut []); // rapporti semplici, come nel BIOS
        } else {
            let n = f.report.clamp(1, 2048);
            r = alloc::vec![0u8; n as usize];
            let [lo, hi] = n.to_le_bytes();
            let Some(got) = h.control(id, [0x81, 6, 0, 0x22, f.number, 0, lo, hi], &mut r) else { return };
            r.truncate(got);
            if hid::layout(&r).is_none() {
                return;
            }
        }
        h.control(id, [0x21, 0x0A, 0, 0, f.number, 0, 0, 0], &mut []); // solo quando cambia qualcosa
        if let Some(pipe) = h.open(id, e) {
            out.extend(Hid::new(h.as_mut(), pipe, e.size as usize, keys, &r));
        }
    }

    fn open_hub(&mut self, id: usize, place: Place) -> Option<u8> {
        let fast = place.speed == Speed::Super;
        let mut b = [0u8; 12];
        self.host.control(id, [0xA0, 6, 0, if fast { 0x2A } else { 0x29 }, 0, 0, 12, 0], &mut b).filter(|n| *n >= 7)?;
        let ports = b[2].min(15);
        self.host.hub(id, ports, b[3] >> 5 & 3);
        if fast {
            self.host.control(id, [0x20, 12, place.depth, 0, 0, 0, 0, 0], &mut []);
        }
        for p in 1..=ports {
            self.host.control(id, [0x23, 3, 8, 0, p, 0, 0, 0], &mut []);
        }
        wait((b[5] as u64 * 2).clamp(100, 500));
        Some(ports)
    }
}

/// Adattatori da un gigabit con chip ASIX AX88179 e AX88178A, anche con altri marchi.
fn asix(d: &[u8; 18]) -> bool {
    let id = (u16::from_le_bytes([d[8], d[9]]), u16::from_le_bytes([d[10], d[11]]));
    matches!(id, (0x0B95, 0x1790 | 0x178A) | (0x04B4, 0x3610) | (0x2001, 0x4A00) | (0x0DF6, 0x0072) | (0x04E8, 0xA100) | (0x17EF, 0x304B) | (0x050D, 0x0128) | (0x0930, 0x0A13) | (0x0711, 0x0179) | (0x07C9, 0x000E..=0x0010))
}

/// Un'interfaccia letta dalla configurazione.
struct Face {
    number: u8,
    alt: u8,
    class: u8,
    sub: u8,
    proto: u8,
    /// Lunghezza della descrizione dei rapporti (mouse e tastiere).
    report: u16,
    /// Testo con l'indirizzo della scheda di rete.
    mac: u8,
    eps: Vec<Endpoint>,
    /// Le descrizioni proprie della classe, una dopo l'altra (webcam).
    own: Vec<u8>,
}

impl Face {
    fn rndis(&self) -> bool {
        matches!((self.class, self.sub, self.proto), (2, 2, 0xFF) | (0xE0, 1, 3) | (0xEF, 4, 1))
    }
}

fn faces(conf: &[u8]) -> Vec<Face> {
    let mut out: Vec<Face> = Vec::new();
    let mut at = 0;
    while at + 2 <= conf.len() {
        let len = conf[at] as usize;
        if len < 2 || at + len > conf.len() {
            break;
        }
        let e = &conf[at..at + len];
        at += len;
        match (e[1], out.last_mut()) {
            (4, _) if len >= 9 => out.push(Face { number: e[2], alt: e[3], class: e[5], sub: e[6], proto: e[7], report: 0, mac: 0, eps: Vec::new(), own: Vec::new() }),
            (0x21, Some(f)) if len >= 9 && f.class == 3 => f.report = u16::from_le_bytes([e[7], e[8]]),
            (0x24, Some(f)) if f.class == 14 || f.class == 1 => f.own.extend_from_slice(e),
            (0x24, Some(f)) if len >= 13 && e[2] == 0x0F => f.mac = e[3],
            (5, Some(f)) if len >= 7 => f.eps.push(Endpoint { addr: e[2], kind: e[3] & 3, size: u16::from_le_bytes([e[4], e[5]]) & 0x7FF, interval: e[6], burst: e[5] >> 3 & 3, mult: 0 }),
            (0x30, Some(f)) if len >= 6 => {
                if let Some(p) = f.eps.last_mut() {
                    p.burst = e[2].min(15);
                    p.mult = if p.kind == 1 { e[3] & 3 } else { 0 };
                }
            }
            _ => {}
        }
    }
    out
}

// ---------------- per gli altri moduli ----------------

impl Handle {
    fn with<T>(&self, f: impl FnOnce(&mut dyn Host, usize) -> T) -> Option<T> {
        locked(|all| {
            let b = all.get_mut(self.bus)?;
            let (id, root) = b.devs.iter().find(|d| d.uid == self.uid).map(|d| (d.id, d.place.root))?;
            // Chi e' stato appena staccato non risponde piu': inutile aspettarlo.
            if b.host.unplugged(root) {
                return None;
            }
            Some(f(b.host.as_mut(), id))
        })
    }
    pub fn name(&self) -> String {
        locked(|all| all.get(self.bus).and_then(|b| b.devs.iter().find(|d| d.uid == self.uid)).map(|d| d.name.clone())).unwrap_or_default()
    }
    pub fn control(&self, req: [u8; 8], data: &mut [u8]) -> Option<usize> {
        self.with(|h, id| h.control(id, req, data)).flatten()
    }
    /// Un trasferimento intero, un pezzo alla volta. Si ferma se il dispositivo manda meno del previsto.
    pub fn bulk(&self, pipe: usize, phys: u64, len: usize, ms: u64) -> Result<usize, Fault> {
        let mut n = 0;
        loop {
            let root = locked(|all| all.get(self.bus)?.devs.iter().find(|d| d.uid == self.uid).map(|d| d.place.root)).ok_or(Fault::Broken)?;
            let k = self
                .with(|h, _| {
                    let k = (len - n).min(h.most());
                    h.start(pipe, phys + n as u64, k);
                    let mut r = None;
                    if !until(ms, || {
                        r = h.done(pipe);
                        r.is_some() || h.unplugged(root)
                    }) {
                        h.cancel(pipe);
                    }
                    (k, r.unwrap_or(Err(Fault::Broken)))
                })
                .ok_or(Fault::Broken)?;
            n += k.1?;
            if k.1? < k.0 || n >= len {
                return Ok(n);
            }
        }
    }
    pub fn here(&self) -> bool {
        self.with(|_, _| ()).is_some()
    }
    pub fn most(&self) -> Option<usize> {
        self.with(|h, _| h.most())
    }
    /// Un trasferimento lasciato in corso: l'esito si chiede con `done`.
    pub fn start(&self, pipe: usize, phys: u64, len: usize) {
        self.with(|h, _| h.start(pipe, phys, len));
    }
    pub fn done(&self, pipe: usize) -> Option<Result<usize, Fault>> {
        self.with(|h, _| h.done(pipe)).unwrap_or(Some(Err(Fault::Broken)))
    }
    pub fn cancel(&self, pipe: usize) {
        self.with(|h, _| h.cancel(pipe));
    }
    pub fn open(&self, e: &Endpoint) -> Option<usize> {
        self.with(|h, id| if e.kind == 1 { h.flow(id, e) } else { h.open(id, e) }).flatten()
    }
    pub fn pour(&self, pipe: usize, sink: &mut dyn FnMut(&[u8])) -> bool {
        self.with(|h, _| h.pour(pipe, sink)).is_some()
    }
    pub fn gush(&self, e: &Endpoint) -> Option<usize> {
        self.with(|h, id| h.gush(id, e)).flatten()
    }
    pub fn feed(&self, pipe: usize, data: &[u8]) -> Option<usize> {
        self.with(|h, _| h.feed(pipe, data)).flatten()
    }
    pub fn shut(&self, pipe: usize) {
        self.with(|h, _| h.shut(pipe));
    }
    pub fn unhalt(&self, pipe: usize, addr: u8) {
        self.with(|h, id| {
            h.control(id, [2, 1, 0, 0, addr, 0, 0, 0], &mut []);
            h.unhalt(pipe);
        });
    }
}
