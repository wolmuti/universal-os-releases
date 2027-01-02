//! Il firewall: dall'esterno entra solo cio' che il computer ha chiesto, piu' le porte aperte apposta.
//!
//! Guarda le trame fra la scheda e la pila di rete. Quelle che escono lasciano un segno (per UDP: a chi si e'
//! scritto e da quale porta); quelle che entrano passano se rispondono a qualcosa di nostro, se vanno a una
//! porta aperta dall'amministratore o alla condivisione delle cartelle quando c'e' qualcosa di condiviso.
//! /config/muro.txt: "acceso 1", "porte 8080,51413", "vpn 1" (la VPN va riaccesa all'avvio).

use crate::ufs::ROOT_CRED;
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

const PATH: &str = "/config/muro.txt";
/// Per quanto una risposta UDP e' ancora attesa.
const MEMORY_MS: u64 = 120_000;

pub struct Blocked {
    pub from: Ipv4Addr,
    /// 6 TCP, 17 UDP, 1 ping.
    pub kind: u8,
    pub port: u16,
    pub at: u64,
}

struct State {
    ports: Vec<u16>,
    /// UDP uscito: indirizzo e porta dell'altro, porta nostra, quando.
    sent: Vec<(Ipv4Addr, u16, u16, u64)>,
    last: Vec<Blocked>,
    /// C'e' qualche cartella condivisa: la porta della condivisione resta aperta.
    sharing: bool,
    /// Il desktop remoto e' acceso: la sua porta resta aperta.
    remote: bool,
    /// La finestra «Telefono» e' aperta.
    phone: bool,
    vpn: bool,
}

static ON: AtomicBool = AtomicBool::new(true);
static COUNT: AtomicU64 = AtomicU64::new(0);
static STATE: Mutex<State> = Mutex::new(State { ports: Vec::new(), sent: Vec::new(), last: Vec::new(), sharing: false, remote: false, phone: false, vpn: false });

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    without_interrupts(|| f(&mut STATE.lock()))
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}
pub fn blocked() -> u64 {
    COUNT.load(Ordering::Relaxed)
}
pub fn ports() -> Vec<u16> {
    st(|s| s.ports.clone())
}
/// Gli ultimi tentativi fermati: chi, che cosa, quanti secondi fa.
pub fn last() -> Vec<(Ipv4Addr, u8, u16, u64)> {
    let now = crate::interrupts::uptime_ms();
    st(|s| s.last.iter().rev().map(|b| (b.from, b.kind, b.port, now.saturating_sub(b.at) / 1000)).collect())
}
/// La VPN era accesa quando si e' spento il computer?
pub fn vpn_wanted() -> bool {
    st(|s| s.vpn)
}

pub fn load() {
    let raw = vfs::with(|v| v.system.as_ref().and_then(|f| f.read(PATH, ROOT_CRED).ok())).unwrap_or_default();
    let text = String::from_utf8_lossy(&raw);
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim());
    ON.store(get("acceso ") != Some("0"), Ordering::Relaxed);
    let ports = get("porte ").map(|p| p.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_default();
    let vpn = get("vpn ") == Some("1");
    st(|s| (s.ports, s.vpn) = (ports, vpn));
}

fn save() -> Result<(), &'static str> {
    let text = st(|s| format!("acceso {}\nporte {}\nvpn {}\n", on() as u8, s.ports.iter().map(|p| format!("{p}")).collect::<Vec<_>>().join(","), s.vpn as u8));
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(PATH, ROOT_CRED, text.as_bytes()))
}

pub fn set_on(on: bool) -> Result<(), &'static str> {
    ON.store(on, Ordering::Relaxed);
    save()
}

/// Le porte aperte, come le scrive una persona: "8080, 51413". Vuoto le chiude tutte.
pub fn set_ports(text: &str) -> Result<(), &'static str> {
    let mut ports = Vec::new();
    for p in text.split([',', ' ', ';']).filter(|p| !p.is_empty()) {
        match p.parse::<u16>() {
            Ok(n) if n != 0 && ports.len() < 32 => ports.push(n),
            _ => return Err("porte non valide"),
        }
    }
    st(|s| s.ports = ports);
    save()
}

pub fn set_vpn(on: bool) {
    st(|s| s.vpn = on);
    let _ = save();
}

pub fn set_phone(on: bool) {
    st(|s| s.phone = on);
}

pub fn set_remote(on: bool) {
    st(|s| s.remote = on);
}

pub fn set_sharing(on: bool) {
    st(|s| s.sharing = on);
}

fn ip_at(f: &[u8], at: usize) -> Ipv4Addr {
    Ipv4Addr::new(f[at], f[at + 1], f[at + 2], f[at + 3])
}

/// Una trama IPv4 che esce: di UDP si ricorda a chi era diretta.
pub fn outbound(f: &[u8]) {
    if !on() || f.len() < 42 || f[12..14] != [8, 0] || f[23] != 17 || u16::from_be_bytes([f[20], f[21]]) & 0x1FFF != 0 {
        return;
    }
    let l4 = 14 + (f[14] & 15) as usize * 4;
    if f.len() < l4 + 4 {
        return;
    }
    let (to, ours, theirs) = (ip_at(f, 30), u16::from_be_bytes([f[l4], f[l4 + 1]]), u16::from_be_bytes([f[l4 + 2], f[l4 + 3]]));
    let now = crate::interrupts::uptime_ms();
    st(|s| {
        match s.sent.iter_mut().find(|e| e.0 == to && e.1 == theirs && e.2 == ours) {
            Some(e) => e.3 = now,
            None => {
                s.sent.retain(|e| now < e.3 + MEMORY_MS);
                if s.sent.len() >= 512 {
                    s.sent.remove(0);
                }
                s.sent.push((to, theirs, ours, now));
            }
        }
    });
}

/// Una trama che entra: vero se puo' passare.
pub fn inbound(f: &[u8]) -> bool {
    // Solo IPv4: il resto (ARP) serve alla rete per funzionare.
    if !on() || f.len() < 34 || f[12..14] != [8, 0] {
        return true;
    }
    let (from, proto) = (ip_at(f, 26), f[23]);
    let l4 = 14 + (f[14] & 15) as usize * 4;
    // I pezzi successivi di un pacchetto spezzato seguono la sorte del primo nella pila.
    if u16::from_be_bytes([f[20], f[21]]) & 0x1FFF != 0 || f.len() < l4 + 8 {
        return true;
    }
    let (theirs, ours) = (u16::from_be_bytes([f[l4], f[l4 + 1]]), u16::from_be_bytes([f[l4 + 2], f[l4 + 3]]));
    let (ok, port) = match proto {
        // TCP: si ferma solo chi prova ad aprire una connessione verso di noi.
        6 => (f.len() < l4 + 14 || f[l4 + 13] & 0x12 != 0x02 || st(|s| s.ports.contains(&ours) || (s.sharing && ours == 445) || (s.remote && ours == crate::lontano::PORT) || (s.phone && ours == crate::telefono::PORT)), ours),
        17 => {
            // L'indirizzo dalla rete (DHCP) e le risposte a cio' che abbiamo chiesto.
            let now = crate::interrupts::uptime_ms();
            let known = (theirs == 67 && ours == 68) || st(|s| s.ports.contains(&ours) || s.sent.iter().any(|e| e.2 == ours && e.1 == theirs && now < e.3 + MEMORY_MS && (e.0 == from || e.0.is_broadcast() || e.0.is_multicast() || e.0.octets()[3] == 255)));
            (known, ours)
        }
        // Ping: non si risponde a chi lo chiede da fuori; le risposte ai nostri passano.
        1 => (f[l4] != 8, 0),
        _ => (true, 0),
    };
    if !ok {
        COUNT.fetch_add(1, Ordering::Relaxed);
        let now = crate::interrupts::uptime_ms();
        st(|s| {
            // Lo stesso che riprova non riempie l'elenco.
            if let Some(b) = s.last.iter_mut().find(|b| b.from == from && b.kind == proto && b.port == port) {
                b.at = now;
            } else {
                if s.last.len() >= 6 {
                    s.last.remove(0);
                }
                s.last.push(Blocked { from, kind: proto, port, at: now });
            }
        });
    }
    ok
}

/// All'avvio, appena la rete ha un indirizzo, riaccende la VPN se era accesa.
pub fn wake() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) || crate::interrupts::uptime_ms() < 8000 {
        return;
    }
    if !vpn_wanted() {
        DONE.store(true, Ordering::Relaxed);
        return;
    }
    if crate::net::with(|n| n.ip.is_some()).unwrap_or(false) {
        DONE.store(true, Ordering::Relaxed);
        crate::servizi::push(crate::servizi::Job::Vpn(true));
    }
}
