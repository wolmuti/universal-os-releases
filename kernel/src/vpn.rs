//! VPN WireGuard: tutto il traffico verso Internet passa cifrato da un server scelto dall'utente.
//!
//! Il tunnel sta fra la pila di rete e la scheda: i pacchetti che escono verso gli indirizzi del tunnel vengono
//! presi prima di arrivare alla scheda, cifrati e spediti al server con un normale socket UDP; quelli che
//! tornano vengono aperti e riconsegnati alla pila come se fossero arrivati dalla scheda. Dentro il tunnel il
//! computer ha un altro indirizzo: lo si scambia al volo (e si correggono i controlli dei pacchetti).
//!
//! Protocollo: Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s, come descritto su wireguard.com/protocol.

use crate::lingua::t;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use blake2::digest::{FixedOutput, KeyInit, Mac, Update};
use blake2::{Blake2s256, Blake2sMac, Digest};
use chacha20poly1305::aead::AeadInPlace;
use chacha20poly1305::ChaCha20Poly1305;
use core::net::Ipv4Addr;
use spin::Mutex;
use x25519_dalek::{PublicKey, StaticSecret};
use x86_64::instructions::interrupts::without_interrupts;

const CONSTRUCTION: &[u8] = b"Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s";
const IDENTIFIER: &[u8] = b"WireGuard v1 zx2c4 Jason@zx2c4.com";
const LABEL_MAC1: &[u8] = b"mac1----";
/// Dopo quanto si rinnova la chiave, e dopo quanto non vale piu'.
const REKEY_MS: u64 = 120_000;
const REJECT_MS: u64 = 180_000;
const RETRY_MS: u64 = 5_000;
/// Dentro il tunnel un pacchetto non supera questa misura.
pub const MTU: usize = 1420;
pub const PATH: &str = "/config/vpn.conf";

#[derive(Clone)]
pub struct Config {
    private: [u8; 32],
    pub address: Ipv4Addr,
    pub dns: Option<Ipv4Addr>,
    peer: [u8; 32],
    psk: [u8; 32],
    pub host: String,
    pub port: u16,
    /// Reti che passano dal tunnel (indirizzo, bit).
    pub allowed: Vec<(Ipv4Addr, u8)>,
    keepalive: u64,
}

fn base64(s: &str) -> Option<[u8; 32]> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.trim().trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out.try_into().ok()
}

/// Un file di configurazione di WireGuard: [Interface] e un solo [Peer].
pub fn parse(text: &str) -> Result<Config, String> {
    let bad = |what: &str| crate::tf!("Nel file della VPN manca o è sbagliato: {}", "In the VPN file this is missing or wrong: {}", what);
    let (mut private, mut address, mut dns, mut peer, mut psk, mut endpoint, mut allowed, mut keepalive) = (None, None, None, None, [0u8; 32], None, Vec::new(), 0);
    let mut peers = 0;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.eq_ignore_ascii_case("[peer]") {
            peers += 1;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        match k.as_str() {
            "privatekey" => private = base64(v),
            "publickey" => peer = base64(v),
            "presharedkey" => psk = base64(v).ok_or_else(|| bad("PresharedKey"))?,
            // Solo IPv4: gli indirizzi IPv6 si saltano.
            "address" => address = v.split(',').filter_map(|a| a.trim().split('/').next()?.parse::<Ipv4Addr>().ok()).next(),
            "dns" => dns = v.split(',').filter_map(|a| a.trim().parse::<Ipv4Addr>().ok()).next(),
            "endpoint" => endpoint = v.rsplit_once(':').and_then(|(h, p)| Some((String::from(h.trim()), p.trim().parse::<u16>().ok()?))),
            "allowedips" => {
                for a in v.split(',') {
                    let (ip, bits) = a.trim().split_once('/').unwrap_or((a.trim(), "32"));
                    if let (Ok(ip), Ok(bits)) = (ip.parse::<Ipv4Addr>(), bits.parse::<u8>()) {
                        if bits <= 32 {
                            allowed.push((ip, bits));
                        }
                    }
                }
            }
            "persistentkeepalive" => keepalive = v.parse::<u64>().unwrap_or(0).min(3600),
            _ => {}
        }
    }
    if peers > 1 {
        return Err(t("Il file della VPN ha più di un server: ne so usare uno solo.", "The VPN file has more than one server: I can use only one.").into());
    }
    let (host, port) = endpoint.filter(|e| !e.0.is_empty() && !e.0.contains(':') && !e.0.contains('[')).ok_or_else(|| bad("Endpoint"))?;
    if allowed.is_empty() {
        return Err(bad("AllowedIPs"));
    }
    Ok(Config { private: private.ok_or_else(|| bad("PrivateKey"))?, address: address.ok_or_else(|| bad("Address"))?, dns, peer: peer.ok_or_else(|| bad("PublicKey"))?, psk, host, port, allowed, keepalive })
}

// ---------------- i conti del protocollo ----------------

fn hash(a: &[u8], b: &[u8]) -> [u8; 32] {
    let mut h = Blake2s256::new();
    Digest::update(&mut h, a);
    Digest::update(&mut h, b);
    h.finalize().into()
}

fn mac16(key: &[u8], data: &[u8]) -> [u8; 16] {
    let mut m = <Blake2sMac<blake2::digest::consts::U16> as KeyInit>::new_from_slice(key).expect("chiave");
    Update::update(&mut m, data);
    m.finalize_fixed().into()
}

fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut m = <hmac::SimpleHmac<Blake2s256> as KeyInit>::new_from_slice(key).expect("chiave");
    for p in parts {
        Mac::update(&mut m, p);
    }
    m.finalize().into_bytes().into()
}

/// Da una chiave di catena e un dato escono fino a tre chiavi nuove.
fn kdf(ck: &[u8; 32], input: &[u8]) -> [[u8; 32]; 3] {
    let t0 = hmac(ck, &[input]);
    let t1 = hmac(&t0, &[&[1]]);
    let t2 = hmac(&t0, &[&t1, &[2]]);
    let t3 = hmac(&t0, &[&t2, &[3]]);
    [t1, t2, t3]
}

fn nonce(counter: u64) -> chacha20poly1305::Nonce {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&counter.to_le_bytes());
    n.into()
}

fn seal(key: &[u8; 32], counter: u64, plain: &[u8], ad: &[u8]) -> Vec<u8> {
    let mut b = plain.to_vec();
    ChaCha20Poly1305::new(key.into()).encrypt_in_place(&nonce(counter), ad, &mut b).expect("cifratura");
    b
}

fn open(key: &[u8; 32], counter: u64, shut: &[u8], ad: &[u8]) -> Option<Vec<u8>> {
    let mut b = shut.to_vec();
    ChaCha20Poly1305::new(key.into()).decrypt_in_place(&nonce(counter), ad, &mut b).ok()?;
    Some(b)
}

struct Handshake {
    index: u32,
    secret: StaticSecret,
    ck: [u8; 32],
    h: [u8; 32],
}

struct Session {
    /// Il nostro numero e quello del server.
    index: u32,
    remote: u32,
    send: [u8; 32],
    recv: [u8; 32],
    counter: u64,
    /// Contro i pacchetti ripetuti: il contatore piu' alto visto e quali dei 64 precedenti.
    top: u64,
    seen: u64,
    born: u64,
}

impl Session {
    /// Vero se questo contatore non si era ancora visto.
    fn fresh(&mut self, c: u64) -> bool {
        if c > self.top || (self.top == 0 && self.seen == 0) {
            let by = c - self.top;
            self.seen = if by >= 64 { 0 } else { self.seen << by };
            self.seen |= 1;
            self.top = c;
            true
        } else {
            let back = self.top - c;
            if back >= 64 || self.seen >> back & 1 != 0 {
                return false;
            }
            self.seen |= 1 << back;
            true
        }
    }
}

struct Tunnel {
    cfg: Config,
    server: Ipv4Addr,
    /// L'indirizzo vero del computer sulla rete di casa, e quella rete.
    local: Ipv4Addr,
    home: (Ipv4Addr, u8),
    /// Quando il cliente l'ha acceso: i DNS da rimettere quando si spegne.
    old_dns: Vec<Ipv4Addr>,
    hs: Option<Handshake>,
    /// Quando e' stata accesa, e l'ultimo tentativo di accordo.
    start: u64,
    tried: u64,
    since: u64,
    cur: Option<Session>,
    old: Option<Session>,
    /// Ultimo orario mandato al server: deve sempre crescere.
    stamp: u64,
    last_rx: u64,
    last_tx: u64,
    last_data_rx: u64,
    /// Pacchetti in attesa della chiave.
    waiting: Vec<Vec<u8>>,
    /// Datagrammi pronti per il server, e pacchetti aperti da consegnare alla pila.
    out: Vec<Vec<u8>>,
    inward: Vec<Vec<u8>>,
    rx: u64,
    tx: u64,
    error: String,
}

static VPN: Mutex<Option<Tunnel>> = Mutex::new(None);
static ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn with<T>(f: impl FnOnce(&mut Option<Tunnel>) -> T) -> T {
    without_interrupts(|| f(&mut VPN.lock()))
}

pub fn on() -> bool {
    ON.load(core::sync::atomic::Ordering::Relaxed)
}

fn random_u32() -> u32 {
    let mut b = [0u8; 4];
    crate::random::fill(&mut b);
    u32::from_le_bytes(b)
}

impl Tunnel {
    fn public(&self) -> [u8; 32] {
        PublicKey::from(&StaticSecret::from(self.cfg.private)).to_bytes()
    }

    /// Il primo messaggio: "sono io, ecco una chiave nuova".
    fn initiate(&mut self, now: u64) {
        let (own, peer) = (StaticSecret::from(self.cfg.private), PublicKey::from(self.cfg.peer));
        let mut e = [0u8; 32];
        crate::random::fill(&mut e);
        let secret = StaticSecret::from(e);
        let public = PublicKey::from(&secret).to_bytes();
        let index = random_u32();
        let mut ck = hash(CONSTRUCTION, &[]);
        let mut h = hash(&hash(&ck, IDENTIFIER), &self.cfg.peer);
        ck = kdf(&ck, &public)[0];
        h = hash(&h, &public);
        let [c, k, _] = kdf(&ck, secret.diffie_hellman(&peer).as_bytes());
        ck = c;
        let stat = seal(&k, 0, &self.public(), &h);
        h = hash(&h, &stat);
        let [c, k, _] = kdf(&ck, own.diffie_hellman(&peer).as_bytes());
        ck = c;
        // L'orario: secondi dal 1970 nel formato TAI64N, mai uguale o indietro rispetto a prima.
        let real = crate::time::real_ns();
        self.stamp = real.max(self.stamp + 1);
        let mut stamp = [0u8; 12];
        stamp[..8].copy_from_slice(&(0x4000_0000_0000_000a + self.stamp / 1_000_000_000).to_be_bytes());
        stamp[8..].copy_from_slice(&((self.stamp % 1_000_000_000) as u32).to_be_bytes());
        let time = seal(&k, 0, &stamp, &h);
        h = hash(&h, &time);
        let mut m = Vec::with_capacity(148);
        m.extend_from_slice(&[1, 0, 0, 0]);
        m.extend_from_slice(&index.to_le_bytes());
        m.extend_from_slice(&public);
        m.extend_from_slice(&stat);
        m.extend_from_slice(&time);
        let mac1 = mac16(&hash(LABEL_MAC1, &self.cfg.peer), &m);
        m.extend_from_slice(&mac1);
        m.extend_from_slice(&[0; 16]);
        self.hs = Some(Handshake { index, secret, ck, h });
        self.tried = now;
        self.out.push(m);
    }

    /// La risposta del server: da qui escono le chiavi dei dati.
    fn answered(&mut self, m: &[u8], now: u64) {
        let Some(hs) = &self.hs else { return };
        if m.len() != 92 || m[8..12] != hs.index.to_le_bytes() {
            return;
        }
        if mac16(&hash(LABEL_MAC1, &self.public()), &m[..60]) != m[60..76] {
            return;
        }
        let own = StaticSecret::from(self.cfg.private);
        let theirs: [u8; 32] = m[12..44].try_into().unwrap();
        let e = PublicKey::from(theirs);
        let mut ck = kdf(&hs.ck, &theirs)[0];
        let mut h = hash(&hs.h, &theirs);
        ck = kdf(&ck, hs.secret.diffie_hellman(&e).as_bytes())[0];
        ck = kdf(&ck, own.diffie_hellman(&e).as_bytes())[0];
        let [c, tau, k] = kdf(&ck, &self.cfg.psk);
        ck = c;
        h = hash(&h, &tau);
        if open(&k, 0, &m[44..60], &h).is_none() {
            self.error = t("Il server della VPN ha risposto con una chiave che non torna.", "The VPN server answered with a key that does not match.").into();
            return;
        }
        let [send, recv, _] = kdf(&ck, &[]);
        let remote = u32::from_le_bytes(m[4..8].try_into().unwrap());
        self.old = self.cur.take();
        self.cur = Some(Session { index: hs.index, remote, send, recv, counter: 0, top: 0, seen: 0, born: now });
        self.hs = None;
        self.error.clear();
        self.last_rx = now;
        if self.since == 0 {
            self.since = now;
        }
        // Il server aspetta un primo pacchetto per considerare buona la chiave.
        let queue = core::mem::take(&mut self.waiting);
        if queue.is_empty() {
            self.data(&[], now);
        }
        for p in queue {
            self.data(&p, now);
        }
    }

    /// Un pacchetto (o niente, per dire "ci sono") cifrato per il server.
    fn data(&mut self, packet: &[u8], now: u64) {
        let Some(s) = self.cur.as_mut().filter(|s| now < s.born + REJECT_MS) else {
            if !packet.is_empty() && self.waiting.len() < 32 {
                self.waiting.push(packet.to_vec());
            }
            return;
        };
        let mut plain = packet.to_vec();
        plain.resize(packet.len().div_ceil(16) * 16, 0);
        let mut m = Vec::with_capacity(plain.len() + 32);
        m.extend_from_slice(&[4, 0, 0, 0]);
        m.extend_from_slice(&s.remote.to_le_bytes());
        m.extend_from_slice(&s.counter.to_le_bytes());
        m.extend_from_slice(&seal(&s.send, s.counter, &plain, &[]));
        s.counter += 1;
        self.tx += packet.len() as u64;
        self.last_tx = now;
        self.out.push(m);
    }

    /// Un datagramma arrivato dal server.
    fn datagram(&mut self, m: &[u8], now: u64) {
        match m.first() {
            Some(2) => self.answered(m, now),
            Some(4) if m.len() >= 32 => {
                let index = u32::from_le_bytes(m[4..8].try_into().unwrap());
                let counter = u64::from_le_bytes(m[8..16].try_into().unwrap());
                let Some(s) = [self.cur.as_mut(), self.old.as_mut()].into_iter().flatten().find(|s| s.index == index) else { return };
                if now > s.born + REJECT_MS {
                    return;
                }
                let Some(plain) = open(&s.recv, counter, &m[16..], &[]) else { return };
                if !s.fresh(counter) {
                    return;
                }
                self.last_rx = now;
                // Vuoto: solo un "ci sono".
                if plain.len() >= 20 && plain[0] >> 4 == 4 {
                    let len = u16::from_be_bytes([plain[2], plain[3]]) as usize;
                    if (20..=plain.len()).contains(&len) {
                        self.last_data_rx = now;
                        self.rx += len as u64;
                        let mut p = plain[..len].to_vec();
                        readdress(&mut p, 16, self.local);
                        self.inward.push(p);
                    }
                }
            }
            _ => {}
        }
    }

    /// I tempi del protocollo: chiave da rinnovare, tentativi, "ci sono".
    fn tick(&mut self, now: u64) {
        let stale = self.cur.as_ref().is_none_or(|s| now > s.born + REKEY_MS);
        if stale && (self.hs.is_none() || now > self.tried + RETRY_MS) {
            // Senza niente da dire non si rinnova all'infinito: solo se c'e' traffico o non si e' mai riusciti.
            let wanted = self.cur.is_none() || !self.waiting.is_empty() || now < self.last_tx + REKEY_MS;
            if wanted {
                self.initiate(now);
                if self.cur.is_none() && now > self.start + 15_000 && self.error.is_empty() {
                    self.error = t("Il server della VPN non risponde.", "The VPN server does not answer.").into();
                }
            }
        }
        if self.cur.is_some() {
            let idle = self.cfg.keepalive * 1000;
            // Ricevuti dati senza avere niente da rispondere: un "ci sono" dopo dieci secondi.
            if (self.last_data_rx > self.last_tx && now > self.last_data_rx + 10_000) || (idle > 0 && now > self.last_tx + idle) {
                self.data(&[], now);
            }
        }
    }

}

// ---------------- lo scambio degli indirizzi ----------------

fn sum(b: &[u8]) -> u32 {
    let mut s = 0u32;
    for c in b.chunks(2) {
        s += (c[0] as u32) << 8 | *c.get(1).unwrap_or(&0) as u32;
    }
    s
}

fn fold(mut s: u32) -> u16 {
    while s >> 16 != 0 {
        s = (s & 0xFFFF) + (s >> 16);
    }
    s as u16
}

/// Cambia l'indirizzo che sta a `at` (12 chi manda, 16 chi riceve) in un pacchetto IPv4 e corregge i controlli.
fn readdress(p: &mut [u8], at: usize, new: Ipv4Addr) {
    let ihl = (p[0] & 15) as usize * 4;
    if ihl < 20 || p.len() < ihl {
        return;
    }
    let old: [u8; 4] = p[at..at + 4].try_into().unwrap();
    p[at..at + 4].copy_from_slice(&new.octets());
    p[10..12].fill(0);
    let c = !fold(sum(&p[..ihl]));
    p[10..12].copy_from_slice(&c.to_be_bytes());
    // TCP e UDP contano anche gli indirizzi: si toglie il vecchio e si mette il nuovo. Solo nel primo pezzo.
    let first = u16::from_be_bytes([p[6], p[7]]) & 0x1FFF == 0;
    let spot = match p[9] {
        6 => ihl + 16,
        17 => ihl + 6,
        _ => return,
    };
    if !first || p.len() < spot + 2 {
        return;
    }
    let was = u16::from_be_bytes([p[spot], p[spot + 1]]);
    if p[9] == 17 && was == 0 {
        return;
    }
    let mut c = fold(!was as u32 + (!fold(sum(&old)) as u32) + sum(&new.octets()));
    c = !c;
    if p[9] == 17 && c == 0 {
        c = 0xFFFF;
    }
    p[spot..spot + 2].copy_from_slice(&c.to_be_bytes());
}

fn inside(ip: Ipv4Addr, net: (Ipv4Addr, u8)) -> bool {
    let mask = if net.1 == 0 { 0 } else { u32::MAX << (32 - net.1 as u32) };
    u32::from(ip) & mask == u32::from(net.0) & mask
}

// ---------------- verso la scheda e verso la pila ----------------

/// Una trama che sta per uscire dalla scheda: vero se l'ha presa il tunnel.
pub fn outgoing(frame: &[u8]) -> bool {
    if !on() || frame.len() < 34 || frame[12..14] != [8, 0] || frame[14] >> 4 != 4 {
        return false;
    }
    let dst = Ipv4Addr::new(frame[30], frame[31], frame[32], frame[33]);
    let now = crate::interrupts::uptime_ms();
    with(|v| {
        let Some(v) = v else { return false };
        // Fuori dal tunnel: il server stesso, la rete di casa, gli indirizzi "a tutti".
        if dst == v.server || dst.is_broadcast() || dst.is_multicast() || dst.is_loopback() || dst.is_link_local() || inside(dst, v.home) || !v.cfg.allowed.iter().any(|n| inside(dst, *n)) {
            return false;
        }
        let mut p = frame[14..].to_vec();
        let len = u16::from_be_bytes([p[2], p[3]]) as usize;
        if len < 20 || len > p.len() || len > MTU {
            return true;
        }
        p.truncate(len);
        let tunnel = v.cfg.address;
        readdress(&mut p, 12, tunnel);
        v.data(&p, now);
        true
    })
}

/// La rete di casa non passa dal tunnel nemmeno quando "tutto" passa dal tunnel.
pub fn set_local(ip: Option<Ipv4Addr>, bits: u8) {
    with(|v| {
        if let (Some(v), Some(ip)) = (v, ip) {
            v.local = ip;
            v.home = (ip, bits);
        }
    });
}

/// Un pacchetto aperto dal tunnel, gia' vestito da trama per la pila.
pub fn take_inner(mac: &[u8; 6]) -> Option<Vec<u8>> {
    if !on() {
        return None;
    }
    let p = with(|v| v.as_mut().and_then(|v| if v.inward.is_empty() { None } else { Some(v.inward.remove(0)) }))?;
    let mut f = Vec::with_capacity(p.len() + 14);
    f.extend_from_slice(mac);
    f.extend_from_slice(&[2, 0, 0x57, 0x47, 0, 1]);
    f.extend_from_slice(&[8, 0]);
    f.extend_from_slice(&p);
    Some(f)
}

/// Dalla rete, a ogni giro: i datagrammi arrivati dal server; restituisce quelli da spedire e dove.
pub fn step(arrived: Vec<(smoltcp::wire::IpAddress, Vec<u8>)>) -> Option<(Ipv4Addr, u16, Vec<Vec<u8>>)> {
    if !on() {
        return None;
    }
    let now = crate::interrupts::uptime_ms();
    with(|v| {
        let v = v.as_mut()?;
        for (from, m) in arrived {
            // Solo quello che viene dal server.
            if from == smoltcp::wire::IpAddress::Ipv4(v.server) {
                v.datagram(&m, now);
            }
        }
        v.tick(now);
        Some((v.server, v.cfg.port, core::mem::take(&mut v.out)))
    })
}

/// C'e' qualcosa da consegnare alla pila?
pub fn pending() -> bool {
    on() && with(|v| v.as_ref().is_some_and(|v| !v.inward.is_empty()))
}

pub struct Status {
    pub host: String,
    /// Millisecondi dall'ultimo accordo sulla chiave; niente se non c'e' ancora stato.
    pub agreed: Option<u64>,
    pub rx: u64,
    pub tx: u64,
    pub error: String,
}

pub fn status() -> Option<Status> {
    let now = crate::interrupts::uptime_ms();
    with(|v| v.as_ref().map(|v| Status { host: v.cfg.host.clone(), agreed: v.cur.as_ref().map(|s| now.saturating_sub(s.born)), rx: v.rx, tx: v.tx, error: v.error.clone() }))
}

/// Il file salvato, se c'e' ed e' buono.
pub fn saved() -> Option<Config> {
    let raw = crate::vfs::with(|v| v.system.as_ref().and_then(|f| f.read(PATH, crate::ufs::ROOT_CRED).ok()))?;
    parse(&String::from_utf8_lossy(&raw)).ok()
}

/// Accende la VPN con la configurazione salvata. Puo' metterci qualche secondo (cerca il server per nome).
pub fn start() -> Result<(), String> {
    let cfg = saved().ok_or_else(|| String::from(t("Prima importa il file della VPN.", "Import the VPN file first.")))?;
    let server = match cfg.host.parse::<Ipv4Addr>() {
        Ok(ip) => ip,
        Err(_) => crate::net::resolve(&cfg.host).map_err(|e| crate::lingua::err(e))?,
    };
    let (local, bits, old_dns) = crate::net::with(|n| (n.ip.map(|c| (c.address(), c.prefix_len())), n.dns_servers.clone())).and_then(|(ip, dns)| ip.map(|(a, b)| (a, b, dns))).ok_or_else(|| String::from(t("Non c'è rete.", "There is no network.")))?;
    let now = crate::interrupts::uptime_ms();
    let dns = cfg.dns;
    with(|v| {
        *v = Some(Tunnel {
            cfg,
            server,
            local,
            home: (local, bits),
            old_dns,
            hs: None,
            start: now,
            tried: 0,
            since: 0,
            cur: None,
            old: None,
            stamp: 0,
            last_rx: 0,
            last_tx: now,
            last_data_rx: 0,
            waiting: Vec::new(),
            out: Vec::new(),
            inward: Vec::new(),
            rx: 0,
            tx: 0,
            error: String::new(),
        })
    });
    ON.store(true, core::sync::atomic::Ordering::Release);
    if let Some(d) = dns {
        let _ = crate::net::set_dns(&[d]);
    }
    Ok(())
}

pub fn stop() {
    ON.store(false, core::sync::atomic::Ordering::Release);
    if let Some(v) = with(|v| v.take()) {
        if v.cfg.dns.is_some() && !v.old_dns.is_empty() {
            let _ = crate::net::set_dns(&v.old_dns);
        }
    }
}

/// Salva un file di configurazione dopo averlo controllato.
pub fn import(text: &str) -> Result<Config, String> {
    let c = parse(text)?;
    crate::vfs::with(|v| {
        let f = v.system.as_mut().ok_or("sistema non montato")?;
        f.write(PATH, crate::ufs::ROOT_CRED, text.as_bytes())?;
        // Dentro c'e' una chiave privata: la legge solo l'amministratore.
        f.chmod(PATH, 0o600, crate::ufs::ROOT_CRED)
    })
    .map_err(|e| crate::lingua::err(e))?;
    Ok(c)
}

pub fn forget() {
    stop();
    let _ = crate::vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.remove(PATH, crate::ufs::ROOT_CRED));
}
