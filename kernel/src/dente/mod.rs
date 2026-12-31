//! Bluetooth: ricerca, abbinamento, mouse, tastiere e cuffie.
//!
//! La radio la guidano i driver originali di Linux dentro `osu-schede` (vedi `schede.rs`), con il
//! loro strato fino a L2CAP e alla sicurezza. Qui c'e' quello che sopra Linux farebbe bluetoothd:
//! i messaggi sono descritti in `tools/linux/schede/osu_bt.c`. Questo modulo non tocca il resto del
//! sistema, che lo usa attraverso `legame`; cosi' si prova anche da solo (`tools/prove/dente`).

mod gatt;
#[cfg(target_os = "none")]
pub mod legame;
mod sbc;
mod sdp;
mod suono;

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use gatt::{Gatt, Map, Said};
use suono::Sound;

/// Un indirizzo e il suo tipo: 0 classico, 1 basso consumo, 2 basso consumo con indirizzo casuale.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Addr(pub [u8; 6], pub u8);

impl Addr {
    fn read(b: &[u8]) -> Option<Addr> {
        Some(Addr(b.get(..6)?.try_into().ok()?, *b.get(6)?))
    }
    fn bytes(&self) -> [u8; 7] {
        let mut v = [0; 7];
        v[..6].copy_from_slice(&self.0);
        v[6] = self.1;
        v
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Keyboard,
    Mouse,
    /// Tastiera e mouse insieme, telecomandi, penne.
    Input,
    Audio,
    Phone,
    Computer,
    Other,
}

impl What {
    /// Sappiamo usarlo?
    pub fn useful(self) -> bool {
        matches!(self, What::Keyboard | What::Mouse | What::Input | What::Audio)
    }
    fn input(self) -> bool {
        matches!(self, What::Keyboard | What::Mouse | What::Input)
    }
    fn class(c: u32) -> Option<What> {
        Some(match (c >> 8 & 31, c >> 6 & 3) {
            (5, 1) => What::Keyboard,
            (5, 2) => What::Mouse,
            (5, _) => What::Input,
            (4, _) => What::Audio,
            (2, _) => What::Phone,
            (1, _) => What::Computer,
            _ => return None,
        })
    }
    fn look(a: u16) -> Option<What> {
        Some(match a {
            0x03C1 => What::Keyboard,
            0x03C2 => What::Mouse,
            _ if a >> 6 == 0x0F => What::Input,
            _ if matches!(a >> 6, 0x21 | 0x22 | 0x25) => What::Audio,
            _ if a >> 6 == 1 => What::Phone,
            _ if a >> 6 == 2 => What::Computer,
            _ => return None,
        })
    }
}

#[derive(Clone)]
pub struct Device {
    pub addr: Addr,
    pub name: String,
    pub what: What,
    pub rssi: i8,
    pub paired: bool,
    /// C'e' il collegamento radio.
    pub link: bool,
    /// Funziona: i tasti arrivano, o il suono puo' partire.
    pub works: bool,
    /// Lo stiamo abbinando o chiamando.
    pub busy: bool,
    /// Perche' l'ultima volta non e' andata.
    pub error: &'static str,
    pub battery: Option<u8>,
    seen: u64,
    /// Chiavi come le vuole il nucleo Linux.
    link_key: Option<Vec<u8>>,
    ltk: Vec<Vec<u8>>,
    irk: Option<Vec<u8>>,
    map: Option<Map>,
    /// Quando chiamarlo di nuovo.
    call: Option<u64>,
    tries: u8,
}

impl Device {
    fn new(addr: Addr) -> Device {
        Device { addr, name: String::new(), what: What::Other, rssi: 0, paired: false, link: false, works: false, busy: false, error: "", battery: None, seen: 0, link_key: None, ltk: Vec::new(), irk: None, map: None, call: None, tries: 0 }
    }
}

/// Una domanda per chi usa il computer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Question {
    /// Scrivi questo numero sul dispositivo, poi Invio.
    Type(Addr, String),
    /// Il numero e' lo stesso anche li'?
    Same(Addr, String),
    /// Scrivi il numero che mostra.
    Number(Addr),
}

pub enum Event {
    /// Qualcosa da ridisegnare.
    Change,
    /// Qualcosa da ricordare: `lines`.
    Save,
    /// Un mouse o una tastiera e' pronto, con la descrizione dei rapporti.
    Input(Addr, Vec<u8>),
    Report(Addr, Vec<u8>),
    Gone(Addr),
    /// Un tasto delle cuffie (codice AV/C).
    Key(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    /// Che cosa sa fare questo dispositivo classico.
    Look,
    Control,
    Reports,
    Att,
    Signal,
    Media,
    Remote,
    Serve,
}

struct Chan {
    id: u8,
    addr: Addr,
    role: Role,
    up: bool,
    mtu: usize,
    ask: Option<sdp::Ask>,
    gatt: Option<Gatt>,
}

pub struct Stack {
    /// Per il programma dei driver.
    pub out: Vec<Vec<u8>>,
    pub events: Vec<Event>,
    pub devices: Vec<Device>,
    pub question: Option<Question>,
    /// Numero della radio, accesa, cerca.
    radio: Option<u16>,
    pub on: bool,
    pub want: bool,
    pub seeking: bool,
    seek_until: u64,
    setup: VecDeque<(u16, Vec<u8>)>,
    /// Il comando di preparazione di cui si aspetta l'esito, e da quando.
    pending: Option<(u16, u64)>,
    chans: Vec<Chan>,
    /// L'ultimo canale aperto da noi.
    last: u8,
    sound: Option<(Addr, Sound)>,
    name: String,
    /// Numeri per i codici da scrivere.
    seed: u32,
    now: u64,
}

fn le16(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}
fn le32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(2).filter_map(|c| u8::from_str_radix(core::str::from_utf8(c).ok()?, 16).ok()).collect()
}

impl Stack {
    pub const fn new() -> Stack {
        Stack { out: Vec::new(), events: Vec::new(), devices: Vec::new(), question: None, radio: None, on: false, want: true, seeking: false, seek_until: 0, setup: VecDeque::new(), pending: None, chans: Vec::new(), last: 15, sound: None, name: String::new(), seed: 0, now: 0 }
    }
    pub fn present(&self) -> bool {
        self.radio.is_some()
    }
    /// Nome del computer e numeri a caso, prima di cominciare.
    pub fn named(&mut self, name: &str, seed: u32) {
        (self.name, self.seed) = (name.to_string(), seed);
    }

    // ---------------- cio' che si ricorda ----------------

    /// Una riga per dispositivo abbinato.
    pub fn lines(&self) -> Vec<String> {
        let opt = |v: &Option<Vec<u8>>| v.as_deref().map(hex).unwrap_or_default();
        self.devices
            .iter()
            .filter(|d| d.paired)
            .map(|d| {
                let m = d.map.as_ref().map_or(String::new(), |m| format!("{}/{}", hex(&m.desc), m.reports.iter().map(|r| format!("{:x}:{:x}:{:x}", r.0, r.1, r.2)).collect::<Vec<_>>().join(",")));
                format!("{}\t{}\t{}\t{}\t{}\t{}\t{}", hex(&d.addr.bytes()), d.what as u8, hex(d.name.as_bytes()), opt(&d.link_key), d.ltk.iter().map(|k| hex(k)).collect::<Vec<_>>().join(","), opt(&d.irk), m)
            })
            .collect()
    }
    /// Sostituisce i dispositivi abbinati con quelli ricordati.
    pub fn load<S: AsRef<str>>(&mut self, lines: &[S]) {
        self.devices.retain(|d| !d.paired);
        for l in lines {
            let f: Vec<&str> = l.as_ref().split('\t').collect();
            let Some(addr) = f.first().and_then(|a| Addr::read(&unhex(a))) else { continue };
            if f.len() < 7 {
                continue;
            }
            let full = |s: &str, n: usize| Some(unhex(s)).filter(|v| v.len() == n);
            let mut d = Device::new(addr);
            d.what = [What::Keyboard, What::Mouse, What::Input, What::Audio, What::Phone, What::Computer].get(f[1].parse::<usize>().unwrap_or(9)).copied().unwrap_or(What::Other);
            d.name = String::from_utf8_lossy(&unhex(f[2])).into_owned();
            d.link_key = full(f[3], 25);
            d.ltk = f[4].split(',').filter_map(|k| full(k, 36)).collect();
            d.irk = full(f[5], 23);
            d.map = f[6].split_once('/').map(|(m, r)| Map { desc: unhex(m), reports: r.split(',').filter_map(|x| {
                let mut v = x.split(':').map(|n| u16::from_str_radix(n, 16).ok());
                Some((v.next()??, v.next()?? as u8, v.next()??))
            }).collect() });
            d.paired = true;
            self.devices.retain(|o| o.addr != addr);
            self.devices.push(d);
        }
        if self.radio.is_some() {
            self.prepare();
        }
    }

    // ---------------- comandi ----------------

    fn mgmt(&mut self, op: u16, index: u16, d: &[u8]) {
        let mut m = alloc::vec![b'M', 0, 0, 0];
        for v in [op, index, d.len() as u16] {
            m.extend_from_slice(&v.to_le_bytes());
        }
        m.extend_from_slice(d);
        self.out.push(m);
    }
    fn cmd(&mut self, op: u16, d: &[u8]) {
        if let Some(i) = self.radio {
            self.mgmt(op, i, d);
        }
    }
    fn change(&mut self) {
        if !matches!(self.events.last(), Some(Event::Change)) {
            self.events.push(Event::Change);
        }
    }
    fn dev(&mut self, a: Addr) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.addr == a)
    }

    /// Chiavi, nome e impostazioni della radio, uno alla volta; poi si accende.
    fn prepare(&mut self) {
        let mut q: Vec<(u16, Vec<u8>)> = Vec::new();
        q.push((0x05, alloc::vec![0]));
        let pack = |l: Vec<&Vec<u8>>, head: &[u8]| {
            let mut v = head.to_vec();
            v.extend_from_slice(&(l.len() as u16).to_le_bytes());
            l.into_iter().for_each(|k| v.extend_from_slice(k));
            v
        };
        q.push((0x0D, alloc::vec![1])); // basso consumo
        q.push((0x0B, alloc::vec![1])); // abbinamento con numeri
        q.push((0x2D, alloc::vec![1])); // chiavi moderne
        q.push((0x12, pack(self.devices.iter().filter_map(|d| d.link_key.as_ref()).collect(), &[0])));
        q.push((0x13, pack(self.devices.iter().flat_map(|d| &d.ltk).collect(), &[])));
        q.push((0x30, pack(self.devices.iter().filter_map(|d| d.irk.as_ref()).collect(), &[])));
        q.push((0x18, alloc::vec![1])); // mostriamo numeri e sappiamo dire si' o no
        q.push((0x09, alloc::vec![1]));
        q.push((0x07, alloc::vec![1]));
        q.push((0x0E, alloc::vec![1, 0x0C]));
        let mut n = alloc::vec![0; 260];
        for (i, b) in self.name.bytes().take(200).enumerate() {
            n[i] = b;
        }
        q.push((0x0F, n));
        // I dispositivi conosciuti che si fanno vivi vanno accettati.
        for d in self.devices.iter().filter(|d| d.paired) {
            q.push((0x33, [&d.addr.bytes()[..], &[if d.addr.1 == 0 { 1 } else { 2 }]].concat()));
        }
        if self.want {
            q.push((0x05, alloc::vec![1]));
        }
        self.setup = q.into();
        self.pending = None;
        self.next();
    }
    fn next(&mut self) {
        if self.pending.is_none() {
            if let Some((op, d)) = self.setup.pop_front() {
                self.pending = Some((op, self.now));
                self.cmd(op, &d);
            }
        }
    }

    pub fn power(&mut self, on: bool) {
        self.want = on;
        self.setup.push_back((0x05, alloc::vec![on as u8]));
        self.next();
        self.change();
    }
    /// Cerca per mezzo minuto; si richiama finche' la finestra e' aperta.
    pub fn seek(&mut self) {
        self.seek_until = self.now + 30_000;
        self.look();
    }
    fn look(&mut self) {
        if !self.seeking && self.on {
            self.seeking = true;
            self.cmd(0x23, &[7]);
        }
    }
    pub fn rest(&mut self) {
        self.seek_until = 0;
        if self.seeking {
            self.cmd(0x24, &[7]);
        }
    }

    pub fn pair(&mut self, a: Addr) {
        self.rest();
        let now = self.now;
        let Some(d) = self.dev(a) else { return };
        (d.busy, d.error) = (true, "");
        // Entro quando deve finire.
        d.call = Some(now + 70_000);
        self.question = None;
        self.cmd(0x19, &[&a.bytes()[..], &[1]].concat());
        self.change();
    }
    /// Lascia perdere un abbinamento o un collegamento in corso.
    pub fn stop(&mut self, a: Addr, why: &'static str) {
        self.question = None;
        if self.dev(a).is_some_and(|d| !d.paired) {
            self.cmd(0x1A, &a.bytes());
        }
        self.lost(a);
        self.cmd(0x14, &a.bytes());
        if let Some(d) = self.dev(a) {
            d.call = None;
        }
        self.fail(a, why);
    }
    /// La risposta alla domanda: `yes`, e il numero quando serve.
    pub fn answer(&mut self, yes: bool, number: &str) {
        let Some(q) = self.question.take() else { return };
        match q {
            Question::Same(a, _) => self.cmd(if yes { 0x1C } else { 0x1D }, &a.bytes()),
            Question::Number(a) => match number.trim().parse::<u32>().ok().filter(|n| yes && *n < 1_000_000) {
                Some(n) => self.cmd(0x1E, &[&a.bytes()[..], &n.to_le_bytes()].concat()),
                None => self.cmd(0x1F, &a.bytes()),
            },
            Question::Type(a, _) if !yes => self.cmd(0x1A, &a.bytes()),
            q => self.question = Some(q),
        }
        self.change();
    }
    pub fn forget(&mut self, a: Addr) {
        self.lost(a);
        self.cmd(0x34, &a.bytes());
        self.cmd(0x1B, &[&a.bytes()[..], &[1]].concat());
        self.devices.retain(|d| d.addr != a);
        self.events.push(Event::Save);
        self.change();
    }
    pub fn disconnect(&mut self, a: Addr) {
        if let Some(d) = self.dev(a) {
            d.call = None;
        }
        self.cmd(0x14, &a.bytes());
    }
    pub fn connect(&mut self, a: Addr) {
        let now = self.now;
        if let Some(d) = self.dev(a) {
            (d.busy, d.error, d.tries) = (true, "", 0);
            d.call = Some(now);
        }
        self.change();
    }

    // ---------------- canali ----------------

    fn open(&mut self, a: Addr, role: Role, psm: u16) {
        // A turno: una notizia in ritardo su un canale chiuso non deve toccare quello nuovo.
        let Some(id) = (1..=16).map(|i| (self.last + i) % 16).find(|i| self.chans.iter().all(|c| c.id != *i)) else { return };
        self.last = id;
        let mut m = alloc::vec![b'O', id, a.1, if role == Role::Look { 1 } else { 2 }];
        m.extend_from_slice(&a.0);
        m.extend_from_slice(&psm.to_le_bytes());
        self.out.push(m);
        self.chans.push(Chan { id, addr: a, role, up: false, mtu: 48, ask: None, gatt: None });
    }
    fn send(&mut self, id: u8, d: &[u8]) {
        self.out.push([&[b'L', id, 0, 0][..], d].concat());
    }
    fn close(&mut self, id: u8) {
        self.chans.retain(|c| c.id != id);
        self.out.push(alloc::vec![b'Q', id, 0, 0]);
    }
    fn has(&self, a: Addr, role: Role) -> bool {
        self.chans.iter().any(|c| c.addr == a && c.role == role)
    }

    /// Fa funzionare un dispositivo abbinato: apre i canali che gli servono.
    fn start(&mut self, a: Addr) {
        let Some(d) = self.dev(a) else { return };
        if !d.paired || d.works {
            return;
        }
        let (what, known) = (d.what, d.map.is_some());
        (d.busy, d.call) = (true, None);
        if a.1 != 0 {
            if !self.has(a, Role::Att) {
                self.open(a, Role::Att, 0);
            }
        } else if what == What::Audio {
            if !self.has(a, Role::Signal) {
                self.open(a, Role::Signal, 25);
            }
        } else if !known {
            if !self.has(a, Role::Look) {
                self.open(a, Role::Look, 1);
            }
        } else if !self.has(a, Role::Control) {
            self.open(a, Role::Control, 17);
        }
        self.change();
    }

    fn fail(&mut self, a: Addr, why: &'static str) {
        if let Some(d) = self.dev(a) {
            (d.busy, d.error) = (false, why);
        }
        self.change();
    }

    /// Il dispositivo non c'e' piu': via canali, tasti e suono.
    fn lost(&mut self, a: Addr) {
        for id in self.chans.iter().filter(|c| c.addr == a).map(|c| c.id).collect::<Vec<_>>() {
            self.close(id);
        }
        if self.sound.as_ref().is_some_and(|s| s.0 == a) {
            self.sound = None;
        }
        if let Some(d) = self.dev(a) {
            let w = core::mem::take(&mut d.works);
            (d.link, d.busy) = (false, false);
            if w {
                self.events.push(Event::Gone(a));
            }
        }
        self.change();
    }

    fn works(&mut self, a: Addr) {
        let Some(d) = self.dev(a) else { return };
        let new = !core::mem::replace(&mut d.works, true);
        (d.busy, d.error, d.tries) = (false, "", 0);
        let map = d.map.as_ref().map(|m| m.desc.clone());
        if new && a.1 | d.what.input() as u8 != 0 {
            self.events.push(Event::Input(a, map.unwrap_or_default()));
        }
        self.change();
    }

    // ---------------- messaggi dal programma ----------------

    /// Il programma si e' chiuso: tutto riparte da capo.
    pub fn down(&mut self) {
        for a in self.devices.iter().map(|d| d.addr).collect::<Vec<_>>() {
            self.lost(a);
        }
        self.devices.retain(|d| d.paired);
        self.out.clear();
        self.chans.clear();
        (self.radio, self.on, self.seeking, self.pending, self.question) = (None, false, false, None, None);
        self.setup.clear();
        self.change();
    }

    pub fn hear(&mut self, m: &[u8], now: u64) {
        self.now = now;
        let Some(&[kind, id, _, _]) = m.first_chunk::<4>() else { return };
        let d = &m[4..];
        match kind {
            b'M' if id == 1 => self.mgmt(3, 0xFFFF, &[]),
            b'M' if d.len() >= 6 => self.news(le16(d, 0), le16(d, 2), &d[6..]),
            b'K' => {
                let mtu = le16(d, 0) as usize;
                if let Some(c) = self.chans.iter_mut().find(|c| c.id == id) {
                    (c.up, c.mtu) = (true, mtu);
                    self.up(id);
                }
            }
            b'N' if d.len() >= 10 => self.visit(id, Addr(d[..6].try_into().unwrap_or([0; 6]), 0), le16(d, 6), le16(d, 8) as usize),
            b'L' => self.data(id, d),
            b'Q' => self.closed(id, le32(d, 0)),
            _ => {}
        }
    }

    /// Ci chiama un dispositivo classico: solo se e' abbinato, o per sapere che cosa siamo.
    fn visit(&mut self, id: u8, a: Addr, psm: u16, mtu: usize) {
        let ours = self.dev(a).is_some_and(|d| d.paired);
        let role = match psm {
            1 => Role::Serve,
            17 if ours => Role::Control,
            19 if ours => Role::Reports,
            23 if ours => Role::Remote,
            25 if ours && !self.has(a, Role::Signal) => Role::Signal,
            25 if ours && !self.has(a, Role::Media) => Role::Media,
            _ => return self.out.push(alloc::vec![b'Q', id, 0, 0]),
        };
        // Se lo stavamo chiamando anche noi, vale la sua chiamata.
        for old in self.chans.iter().filter(|c| c.addr == a && c.role == role && role != Role::Serve).map(|c| c.id).collect::<Vec<_>>() {
            self.close(old);
        }
        self.chans.push(Chan { id, addr: a, role, up: true, mtu, ask: None, gatt: None });
        self.up(id);
    }

    fn up(&mut self, id: u8) {
        let now = self.now;
        let Some(c) = self.chans.iter_mut().find(|c| c.id == id) else { return };
        let (a, mtu) = (c.addr, c.mtu);
        match c.role {
            Role::Look => {
                let q = sdp::Ask::new(0x1124);
                let r = q.request(&[]);
                c.ask = Some(q);
                self.send(id, &r);
            }
            Role::Control if id < 16 => self.open(a, Role::Reports, 19),
            Role::Reports => {
                if self.dev(a).is_some_and(|d| d.map.is_some()) {
                    self.works(a);
                } else if !self.has(a, Role::Look) {
                    self.open(a, Role::Look, 1);
                }
            }
            Role::Att => {
                let map = self.devices.iter().find(|d| d.addr == a).and_then(|d| d.map.clone());
                let known = map.is_some();
                c.gatt = Some(Gatt::new(map));
                if known {
                    self.works(a);
                }
                self.gatt(id);
            }
            Role::Signal => {
                // Un solo dispositivo suona: l'ultimo arrivato.
                if let Some((old, _)) = self.sound.replace((a, Sound::new(id < 16, now))) {
                    if old != a {
                        for i in self.chans.iter().filter(|c| c.addr == old && matches!(c.role, Role::Signal | Role::Media)).map(|c| c.id).collect::<Vec<_>>() {
                            self.close(i);
                        }
                        self.ready(old, false);
                    }
                }
            }
            Role::Media => {
                if let Some((_, s)) = self.sound.as_mut().filter(|s| s.0 == a) {
                    s.opened(id, mtu);
                }
                self.ready(a, true);
            }
            _ => {}
        }
    }
    fn ready(&mut self, a: Addr, yes: bool) {
        if yes {
            return self.works(a);
        }
        if let Some(d) = self.dev(a) {
            d.works = false;
        }
        self.change();
    }

    fn gatt(&mut self, id: u8) {
        let Some(c) = self.chans.iter_mut().find(|c| c.id == id) else { return };
        let a = c.addr;
        let Some(g) = c.gatt.as_mut() else { return };
        let fresh = core::mem::take(&mut g.fresh).then(|| g.map.clone());
        let failed = g.failed;
        if let Some(q) = g.next() {
            self.send(id, &q);
        }
        if let Some(m) = fresh {
            if let Some(d) = self.dev(a) {
                d.map = Some(m);
            }
            self.events.push(Event::Save);
            self.works(a);
        }
        if failed {
            self.fail(a, "non e' un mouse o una tastiera");
            self.close(id);
        }
    }

    fn data(&mut self, id: u8, d: &[u8]) {
        let now = self.now;
        let Some(c) = self.chans.iter_mut().find(|c| c.id == id) else { return };
        let (a, mtu) = (c.addr, c.mtu);
        match c.role {
            Role::Look => {
                let Some(q) = c.ask.as_mut() else { return };
                match q.answer(d) {
                    Ok(Some(more)) => return self.send(id, &more),
                    Ok(None) => {
                        let (found, desc) = (q.found(), q.reports());
                        self.close(id);
                        let Some(v) = self.dev(a) else { return };
                        if let Some(desc) = desc {
                            v.map = Some(Map { desc, reports: Vec::new() });
                            if !v.what.input() {
                                v.what = What::Input;
                            }
                            self.events.push(Event::Save);
                            if self.has(a, Role::Reports) {
                                self.works(a);
                            } else {
                                self.start(a);
                            }
                        } else if !found && matches!(v.what, What::Other) {
                            // Senza tasti ne' puntatore: forse suona.
                            v.what = What::Audio;
                            self.start(a);
                        } else {
                            self.fail(a, "non e' un mouse o una tastiera");
                        }
                    }
                    Err(()) => {
                        self.close(id);
                        self.fail(a, "il dispositivo non risponde");
                    }
                }
            }
            Role::Reports if d.first() == Some(&0xA1) => self.events.push(Event::Report(a, d[1..].to_vec())),
            Role::Att => {
                let Some(g) = c.gatt.as_mut() else { return };
                match g.hear(d) {
                    Said::Report(r) => self.events.push(Event::Report(a, r)),
                    Said::Send(r) => self.send(id, &r),
                    Said::Nothing => {}
                }
                self.gatt(id);
            }
            Role::Signal => {
                let Some((_, s)) = self.sound.as_mut().filter(|s| s.0 == a) else { return };
                let r = s.hear(d, now);
                let (call, bad) = (core::mem::take(&mut s.call), s.failed());
                r.iter().for_each(|r| self.send(id, r));
                if call {
                    self.open(a, Role::Media, 25);
                }
                if bad {
                    self.fail(a, "queste cuffie non accettano il nostro suono");
                    self.close(id);
                    self.sound = None;
                }
            }
            Role::Remote => {
                if let Some((r, key)) = suono::remote(d) {
                    self.send(id, &r);
                    self.events.extend(key.map(Event::Key));
                }
            }
            Role::Serve => {
                if let Some(r) = sdp::serve(d, mtu) {
                    self.send(id, &r);
                }
            }
            _ => {}
        }
    }

    fn closed(&mut self, id: u8, err: u32) {
        let Some(i) = self.chans.iter().position(|c| c.id == id) else { return };
        let c = self.chans.remove(i);
        if c.role == Role::Serve || c.role == Role::Remote {
            return;
        }
        let a = c.addr;
        if !c.up {
            // 112 e 110: spento o lontano. 13, 52 e 111: non ci riconosce piu'.
            let why = if matches!(err, 13 | 52) { "il dispositivo non riconosce piu' il computer: rimuovilo e abbinalo di nuovo" } else { "il dispositivo non risponde" };
            self.fail(a, why);
        }
        if matches!(c.role, Role::Signal | Role::Media) {
            if self.sound.as_ref().is_some_and(|s| s.0 == a) {
                self.sound = None;
            }
            for i in self.chans.iter().filter(|c| c.addr == a && matches!(c.role, Role::Signal | Role::Media)).map(|c| c.id).collect::<Vec<_>>() {
                self.close(i);
            }
            self.ready(a, false);
        } else if c.role != Role::Look && self.dev(a).is_some_and(|d| core::mem::take(&mut d.works)) {
            self.events.push(Event::Gone(a));
            self.change();
        }
    }

    // ---------------- notizie dalla radio ----------------

    fn news(&mut self, ev: u16, index: u16, d: &[u8]) {
        match ev {
            // Esito di un comando.
            1 | 2 if d.len() >= 3 => {
                let (op, st) = (le16(d, 0), d[2]);
                if self.pending.is_some_and(|p| p.0 == op) {
                    self.pending = None;
                    self.next();
                }
                match op {
                    3 if st == 0 && self.radio.is_none() && le16(d, 3) > 0 => self.found(le16(d, 5)),
                    0x19 => self.paired(d.get(3..).and_then(Addr::read), st),
                    // A chi ha chiesto la novita' arriva solo cosi'.
                    0x05 | 0x07 | 0x09 | 0x0B | 0x0D | 0x2D if st == 0 && d.len() >= 7 => self.settings(le32(d, 3)),
                    0x23 if st != 0 => self.seeking = false,
                    _ => {}
                }
                return;
            }
            4 if self.radio.is_none() => return self.found(index),
            5 if self.radio == Some(index) => {
                self.down();
                return self.mgmt(3, 0xFFFF, &[]);
            }
            _ if self.radio != Some(index) => return,
            _ => {}
        }
        let a = Addr::read(d);
        match (ev, a) {
            (6, _) => self.settings(le32(d, 0)),
            (9, _) if d.len() >= 26 => {
                let k = &d[1..26];
                if let Some(a) = Addr::read(k) {
                    let v = self.know(a);
                    v.link_key = Some(k.to_vec());
                    if v.paired {
                        self.events.push(Event::Save);
                    }
                }
            }
            (0x0A, _) if d.len() >= 37 => {
                let k = &d[1..37];
                if let Some(a) = Addr::read(k) {
                    let v = self.know(a);
                    v.ltk.retain(|o| (o[7], o[8]) != (k[7], k[8]));
                    v.ltk.push(k.to_vec());
                    if v.paired {
                        self.events.push(Event::Save);
                    }
                }
            }
            (0x18, _) if d.len() >= 30 => {
                // L'indirizzo casuale con cui si era fatto vedere diventa quello vero.
                let k = &d[7..30];
                let (Ok(rpa), Some(a)) = (<[u8; 6]>::try_from(&d[1..7]), Addr::read(k)) else { return };
                if let Some(v) = self.devices.iter_mut().find(|v| v.addr.0 == rpa && v.addr.1 != 0) {
                    v.addr = a;
                }
                self.know(a).irk = Some(k.to_vec());
            }
            (0x0B, Some(a)) => {
                let (class, _) = self.describe(a, d.get(13..).unwrap_or(&[]), None);
                let now = self.now;
                let v = self.know(a);
                v.link = true;
                v.seen = now;
                if let (Some(w), true) = (class, v.what == What::Other) {
                    v.what = w;
                }
                if v.paired && !v.works {
                    // I classici di solito aprono i canali da soli: un momento di attesa.
                    v.call = Some(now + if a.1 != 0 { 0 } else { 2500 });
                }
                self.change();
            }
            (0x0C, Some(a)) => self.lost(a),
            (0x0D, Some(a)) => {
                self.lost(a);
                self.fail(a, "il dispositivo non risponde");
            }
            (0x0E, Some(a)) => {
                // Abbinamento all'antica: le tastiere vogliono un numero scritto, il resto 0000.
                let keys = self.dev(a).is_some_and(|d| matches!(d.what, What::Keyboard | What::Input));
                let pin = if keys { format!("{:06}", self.random() % 1_000_000) } else { "0000".to_string() };
                let mut r = [0u8; 16];
                r[..pin.len()].copy_from_slice(pin.as_bytes());
                self.cmd(0x16, &[&a.bytes()[..], &[pin.len() as u8], &r].concat());
                if keys {
                    self.question = Some(Question::Type(a, pin));
                }
                self.change();
            }
            (0x0F, Some(a)) => {
                let busy = self.dev(a).is_some_and(|d| d.busy);
                if d.get(7) == Some(&1) && busy {
                    // Solo un si', che ha gia' detto chi ha premuto Abbina.
                    self.cmd(0x1C, &a.bytes());
                } else if busy {
                    self.question = Some(Question::Same(a, format!("{:06}", le32(d, 8))));
                } else {
                    // Nessuno qui ha chiesto di abbinare.
                    self.cmd(0x1D, &a.bytes());
                }
                self.change();
            }
            (0x10, Some(a)) => {
                self.question = Some(Question::Number(a));
                self.change();
            }
            (0x17, Some(a)) => {
                self.question = Some(Question::Type(a, format!("{:06}", le32(d, 7))));
                self.change();
            }
            (0x11, Some(a)) => {
                self.question = None;
                self.fail(a, "abbinamento rifiutato");
            }
            (0x12, Some(a)) => {
                let rssi = d.get(7).copied().unwrap_or(0) as i8;
                let (what, name) = self.describe(a, d.get(14..).unwrap_or(&[]), None);
                let now = self.now;
                if self.devices.len() > 80 && self.dev(a).is_none() {
                    return;
                }
                let v = self.know(a);
                (v.rssi, v.seen) = (rssi, now);
                if let Some(n) = name {
                    v.name = n;
                }
                if let Some(w) = what.filter(|_| !v.paired) {
                    v.what = w;
                }
                self.change();
            }
            (0x13, _) => {
                self.seeking = d.get(1) == Some(&1);
                if !self.seeking && self.seek_until > self.now {
                    self.look();
                }
                self.change();
            }
            _ => {}
        }
    }

    fn settings(&mut self, v: u32) {
        let was = core::mem::replace(&mut self.on, v & 1 != 0);
        if self.on && !was {
            // Chi conosciamo si chiama una volta; poi si fanno vivi loro.
            let now = self.now;
            self.devices.iter_mut().filter(|d| d.paired && d.addr.1 == 0).enumerate().for_each(|(i, d)| d.call = Some(now + 1500 + 6000 * i as u64));
            if self.seek_until > now {
                self.look();
            }
        }
        if !self.on {
            self.seeking = false;
            for a in self.devices.iter().map(|d| d.addr).collect::<Vec<_>>() {
                self.lost(a);
            }
        }
        self.change();
    }

    fn random(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223 ^ self.now as u32);
        self.seed >> 8
    }

    fn found(&mut self, index: u16) {
        self.radio = Some(index);
        self.prepare();
        self.change();
    }
    fn know(&mut self, a: Addr) -> &mut Device {
        let i = self.devices.iter().position(|d| d.addr == a).unwrap_or_else(|| {
            self.devices.push(Device::new(a));
            self.devices.len() - 1
        });
        &mut self.devices[i]
    }

    /// Nome e tipo dagli annunci.
    fn describe(&self, a: Addr, mut e: &[u8], _: Option<()>) -> (Option<What>, Option<String>) {
        let (mut what, mut name, mut service) = (None, None, None);
        while e.len() >= 2 && e[0] != 0 {
            let n = e[0] as usize;
            let Some(v) = e.get(2..1 + n) else { break };
            match e[1] {
                9 => name = Some(v),
                8 if name.is_none() => name = Some(v),
                0x0D if v.len() >= 3 => what = What::class(v[0] as u32 | (v[1] as u32) << 8 | (v[2] as u32) << 16),
                0x19 => what = what.or(What::look(le16(v, 0))),
                2 | 3 => {
                    for u in v.chunks_exact(2) {
                        match le16(u, 0) {
                            0x1812 | 0x1124 => service = Some(What::Input),
                            0x110B if a.1 == 0 => service = Some(What::Audio),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            e = &e[1 + n..];
        }
        // A basso consumo ci servono solo i tasti e i puntatori: il resto non lo sappiamo usare.
        if a.1 != 0 && service.is_none() && !what.is_some_and(What::input) {
            what = what.map(|_| What::Other);
        }
        let name = name.map(|n| String::from_utf8_lossy(n).chars().filter(|c| !c.is_control()).take(60).collect::<String>()).filter(|n| !n.trim().is_empty());
        (what.or(service), name)
    }

    fn paired(&mut self, a: Option<Addr>, st: u8) {
        self.question = None;
        // L'indirizzo casuale puo' essere gia' diventato quello vero.
        let a = a.filter(|a| self.devices.iter().any(|d| d.addr == *a)).or_else(|| self.devices.iter().find(|d| d.busy && !d.paired).map(|d| d.addr));
        let Some(a) = a else { return };
        // 0x13: gia' abbinato.
        if st != 0 && st != 0x13 {
            if self.dev(a).is_some_and(|d| !d.busy) {
                return;
            }
            let why = match st {
                5 | 0x0E => "abbinamento rifiutato",
                4 | 8 => "il dispositivo non risponde: controlla che sia in modalita' abbinamento",
                0x10 | 0x0F => "abbinamento annullato",
                _ => "abbinamento non riuscito",
            };
            return self.fail(a, why);
        }
        if let Some(d) = self.dev(a) {
            (d.paired, d.call) = (true, None);
        }
        self.cmd(0x33, &[&a.bytes()[..], &[if a.1 == 0 { 1 } else { 2 }]].concat());
        self.events.push(Event::Save);
        self.start(a);
    }

    // ---------------- ogni tanto ----------------

    pub fn tick(&mut self, now: u64) {
        self.now = now;
        if self.pending.is_some_and(|p| now > p.1 + 15_000) {
            self.pending = None;
            self.next();
        }
        if let Some(a) = self.devices.iter().find(|d| !d.paired && d.busy && d.call.is_some_and(|t| now >= t)).map(|d| d.addr) {
            self.stop(a, "il dispositivo non risponde: controlla che sia in modalita' abbinamento");
        }
        if self.on {
            let due: Vec<Addr> = self.devices.iter().filter(|d| d.paired && d.call.is_some_and(|t| now >= t)).map(|d| d.addr).collect();
            for a in due {
                // Collegato da solo nel frattempo: i canali sono gia' suoi.
                if [Role::Control, Role::Signal].iter().any(|r| self.has(a, *r)) {
                    if let Some(d) = self.dev(a) {
                        d.call = None;
                    }
                    continue;
                }
                self.start(a);
            }
        }
        // Chi non si vede da un pezzo sparisce dall'elenco.
        let n = self.devices.len();
        self.devices.retain(|d| d.paired || d.busy || d.link || now < d.seen + 60_000);
        if self.devices.len() != n {
            self.change();
        }
        if let Some((a, s)) = &mut self.sound {
            let a = *a;
            if let Some(m) = s.tick(now) {
                self.signal(a, &m);
            }
        }
    }
    fn signal(&mut self, a: Addr, m: &[u8]) {
        if let Some(id) = self.chans.iter().find(|c| c.addr == a && c.role == Role::Signal && c.up).map(|c| c.id) {
            self.send(id, m);
        }
    }

    // ---------------- suono ----------------

    /// Il nome delle cuffie a cui mandare il suono, se ci sono.
    pub fn speaker(&self) -> Option<String> {
        let (a, s) = self.sound.as_ref()?;
        s.ready().then(|| self.devices.iter().find(|d| d.addr == *a).map(|d| d.name.clone()).unwrap_or_default())
    }
    /// Si puo' suonare adesso; chiederlo sveglia le cuffie.
    pub fn wake(&mut self) -> bool {
        let now = self.now;
        let Some((a, s)) = &mut self.sound else { return false };
        let a = *a;
        let m = s.wake(now);
        let r = s.playing();
        if let Some(m) = m {
            self.signal(a, &m);
        }
        r
    }
    pub fn idle(&mut self) {
        let now = self.now;
        if let Some((_, s)) = &mut self.sound {
            s.idle(now);
        }
    }
    pub fn feed(&mut self, pcm: &[i16]) {
        let Some((_, s)) = &mut self.sound else { return };
        let Some((ch, _)) = s.media else { return };
        for p in s.feed(pcm) {
            self.send(ch, &p);
        }
    }
}

/// Solo per le prove: blocchi SBC uno dopo l'altro.
#[cfg(not(target_os = "none"))]
pub fn prova_sbc(pcm: &[i16]) -> Vec<u8> {
    let (mut s, mut out) = (sbc::Sbc::new(51), Vec::new());
    pcm.chunks_exact(256).for_each(|f| s.frame(f, &mut out));
    out
}
