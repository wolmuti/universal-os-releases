//! Cartelle condivise con gli altri computer della rete (server SMB 2.1, quello di Windows).
//!
//! Si entra solo con nome e "password di rete" di un utente di questo computer: niente ospiti.
//! Ogni messaggio dopo l'ingresso e' firmato. Per ogni cartella l'amministratore dice chi puo'
//! leggere e chi puo' anche scrivere. Rispondono solo i computer con indirizzi di rete locale.
//! Tutto gira nel ciclo principale, un messaggio alla volta.

use crate::block::BlockDev;
use crate::exfat::{self, ExFat};
use crate::lingua::t;
use crate::net;
use crate::rpc;
use crate::smb::{hmac_md5, u16a, u32a, u64a, unwide, wide};
use crate::ufs::ROOT_CRED;
use crate::{interrupts, utenti, vfs};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, Ordering};
use hmac::{Hmac, Mac};
use md4::{Digest, Md4};
use sha2::Sha256;
use smoltcp::iface::SocketHandle;
use smoltcp::socket::tcp;
use smoltcp::wire::IpAddress;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

const PATH: &str = "/config/condivisioni.txt";
const PORT: u16 = 445;
const MAX_CONN: usize = 16;
const MAX_OPEN: usize = 512;
const MAX_IO: usize = 65536;

// Risposte del protocollo.
const OK: u32 = 0;
const PENDING_LOGIN: u32 = 0xC000_0016;
const OVERFLOW: u32 = 0x8000_0005;
const NO_MORE: u32 = 0x8000_0006;
const INVALID: u32 = 0xC000_000D;
const BAD_REQUEST: u32 = 0xC000_0010;
const EOF: u32 = 0xC000_0011;
const DENIED: u32 = 0xC000_0022;
const BAD_NAME: u32 = 0xC000_0033;
const NOT_FOUND: u32 = 0xC000_0034;
const EXISTS: u32 = 0xC000_0035;
const NO_PATH: u32 = 0xC000_003A;
const SHARING: u32 = 0xC000_0043;
const LOCKED: u32 = 0xC000_0055;
const NO_LOGON: u32 = 0xC000_006D;
const FULL: u32 = 0xC000_007F;
const NO_ROOM: u32 = 0xC000_009A;
const IS_DIR: u32 = 0xC000_00BA;
const UNSUPPORTED: u32 = 0xC000_00BB;
const NO_TREE: u32 = 0xC000_00C9;
const NO_SHARE: u32 = 0xC000_00CC;
const NOT_EMPTY: u32 = 0xC000_0101;
const NOT_DIR: u32 = 0xC000_0103;
const CLOSED: u32 = 0xC000_0128;
const NO_SESSION: u32 = 0xC000_0203;
const IO_ERROR: u32 = 0xC000_0185;

// ---------------- impostazioni ----------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Right {
    None,
    Read,
    Write,
}

#[derive(Clone)]
pub struct Share {
    pub name: String,
    /// Cartella nella partizione dati, senza "/dati".
    pub path: String,
    pub rights: Vec<(u32, Right)>,
}

impl Share {
    pub fn right(&self, uid: u32) -> Right {
        self.rights.iter().find(|r| r.0 == uid).map(|r| r.1).unwrap_or(Right::None)
    }
}

pub struct Config {
    pub on: bool,
    pub shares: Vec<Share>,
    /// Impronta della password di rete di ogni utente, come la vuole Windows.
    keys: Vec<(u32, [u8; 16])>,
}

static CONF: Mutex<Config> = Mutex::new(Config { on: false, shares: Vec::new(), keys: Vec::new() });
/// Le impostazioni sono cambiate: chi e' collegato deve rientrare con i permessi nuovi.
static CHANGED: AtomicBool = AtomicBool::new(false);

fn conf<T>(f: impl FnOnce(&mut Config) -> T) -> T {
    without_interrupts(|| f(&mut CONF.lock()))
}
pub fn enabled() -> bool {
    conf(|c| c.on)
}
pub fn shares() -> Vec<Share> {
    conf(|c| c.shares.clone())
}
pub fn has_key(uid: u32) -> bool {
    conf(|c| c.keys.iter().any(|k| k.0 == uid))
}
/// Come si chiama questo computer per gli altri: le ultime cifre lo distinguono dai suoi simili.
pub fn computer() -> String {
    let m = net::mac();
    format!("WOLMUTI-{:02X}{:02X}", m[4], m[5])
}

pub fn load() {
    let raw = vfs::with(|v| v.system.as_ref().and_then(|f| f.read(PATH, ROOT_CRED).ok())).unwrap_or_default();
    let mut n = Config { on: false, shares: Vec::new(), keys: Vec::new() };
    for l in String::from_utf8_lossy(&raw).lines() {
        let f: Vec<&str> = l.split('\t').collect();
        match f[..] {
            ["attiva", v] => n.on = v == "1",
            ["cartella", name, path, rights] => n.shares.push(Share {
                name: name.into(),
                path: path.into(),
                rights: rights.split(' ').filter_map(|r| r.split_once(':')).filter_map(|(u, r)| Some((u.parse().ok()?, if r == "w" { Right::Write } else { Right::Read }))).collect(),
            }),
            ["chiave", uid, k] if k.len() == 32 && k.is_ascii() => {
                let mut b = [0u8; 16];
                let good = (0..16).all(|i| u8::from_str_radix(&k[i * 2..i * 2 + 2], 16).map(|x| b[i] = x).is_ok());
                if let (Ok(u), true) = (uid.parse(), good) {
                    n.keys.push((u, b));
                }
            }
            _ => {}
        }
    }
    conf(|c| *c = n);
}

fn save() -> Result<(), &'static str> {
    let text = conf(|c| {
        let mut s = format!("attiva\t{}\n", c.on as u8);
        for x in &c.shares {
            let r: Vec<String> = x.rights.iter().filter(|r| r.1 != Right::None).map(|r| format!("{}:{}", r.0, if r.1 == Right::Write { "w" } else { "r" })).collect();
            s += &format!("cartella\t{}\t{}\t{}\n", x.name, x.path, r.join(" "));
        }
        for k in &c.keys {
            s += &format!("chiave\t{}\t{}\n", k.0, k.1.iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
        s
    });
    CHANGED.store(true, Ordering::Release);
    vfs::with(|v| {
        let f = v.system.as_mut().ok_or("sistema non montato")?;
        // Il file contiene le impronte delle password: lo legge solo il sistema, da subito.
        if f.stat(PATH, ROOT_CRED).is_err() {
            f.write(PATH, ROOT_CRED, b"")?;
            f.chmod(PATH, 0o600, ROOT_CRED)?;
        }
        f.write(PATH, ROOT_CRED, text.as_bytes())?;
        f.chmod(PATH, 0o600, ROOT_CRED)
    })
}

pub fn set_on(on: bool) -> Result<(), &'static str> {
    conf(|c| c.on = on);
    save()
}

/// Password con cui questo utente entra dagli altri computer; vuota per togliergli l'ingresso.
pub fn set_key(uid: u32, password: &str) -> Result<(), &'static str> {
    if !password.is_empty() && password.chars().count() < 8 {
        return Err("la password di rete deve avere almeno 8 caratteri");
    }
    conf(|c| {
        c.keys.retain(|k| k.0 != uid);
        if !password.is_empty() {
            c.keys.push((uid, Md4::digest(wide(password)).into()));
        }
    });
    save()
}

/// L'utente non c'e' piu': niente ingresso dalla rete ne' permessi.
pub fn forget(uid: u32) {
    let known = conf(|c| {
        let n = c.keys.len() + c.shares.iter().map(|s| s.rights.len()).sum::<usize>();
        c.keys.retain(|k| k.0 != uid);
        c.shares.iter_mut().for_each(|s| s.rights.retain(|r| r.0 != uid));
        n != c.keys.len() + c.shares.iter().map(|s| s.rights.len()).sum::<usize>()
    });
    if known {
        let _ = save();
    }
}

/// Condivide una cartella di /dati (come la vede l'utente di adesso) e la fa usare a lui.
pub fn share(path: &str, name: &str) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(|c| c.is_control() || "\"*/:<>?\\|[]+=;,%$".contains(c)) || name.eq_ignore_ascii_case("IPC$") {
        return Err("nome non valido");
    }
    let rest = path.strip_prefix("/dati/").map(|r| r.trim_end_matches('/')).filter(|r| !r.is_empty() && !r.split('/').any(|p| p.starts_with('.') || p == "Cestino")).ok_or("si possono condividere solo le cartelle dentro Dati")?;
    let (full, dir) = vfs::with(|v| {
        let p = format!("{}/{rest}", v.base);
        let dir = v.data.as_ref().and_then(|d| d.stat(&p).ok()).is_some_and(|e| e.is_dir);
        (p, dir)
    });
    if !dir {
        return Err("cartella non trovata");
    }
    conf(|c| {
        if c.shares.iter().any(|s| s.name.to_lowercase() == name.to_lowercase()) {
            return Err("esiste gia' una condivisione con questo nome");
        }
        if c.shares.len() >= 32 {
            return Err("troppe cartelle condivise");
        }
        c.shares.push(Share { name: name.into(), path: full, rights: vec![(utenti::uid(), Right::Write)] });
        c.on = true;
        Ok(())
    })?;
    save()
}

pub fn unshare(i: usize) -> Result<(), &'static str> {
    conf(|c| {
        if i < c.shares.len() {
            c.shares.remove(i);
        }
    });
    save()
}

/// Nessuno, legge, legge e scrive, e da capo.
pub fn turn_right(i: usize, uid: u32) -> Result<(), &'static str> {
    conf(|c| {
        if let Some(s) = c.shares.get_mut(i) {
            let n = match s.right(uid) {
                Right::None => Right::Read,
                Right::Read => Right::Write,
                Right::Write => Right::None,
            };
            s.rights.retain(|r| r.0 != uid);
            if n != Right::None {
                s.rights.push((uid, n));
            }
        }
    });
    save()
}

// ---------------- stato ----------------

struct Session {
    /// Messaggio e sfida in attesa della risposta.
    asked: Option<(Vec<u8>, Vec<u8>)>,
    uid: Option<u32>,
    key: [u8; 16],
    /// Numero dell'albero -> nome della condivisione, None per il canale dei servizi.
    trees: BTreeMap<u32, Option<String>>,
}

struct Conn {
    h: SocketHandle,
    peer: Ipv4Addr,
    inp: Vec<u8>,
    out: Vec<u8>,
    sessions: BTreeMap<u64, Session>,
    dialect: u16,
    /// Cio' che ha detto il client nella presentazione: serve a scoprire chi la altera.
    hello: Vec<u8>,
    since: u64,
    active: u64,
    dead: bool,
}

struct Row {
    name: String,
    dir: bool,
    size: u64,
    time: u64,
    id: u64,
}

enum What {
    Pipe(Vec<u8>),
    Dir { list: Vec<Row>, at: usize, read: bool },
    File,
}

struct Open {
    conn: SocketHandle,
    sid: u64,
    tid: u32,
    /// Percorso nella partizione dati.
    path: String,
    what: What,
    access: u32,
    share: u32,
    delete: bool,
}

/// Un file aperto da uno o piu' computer.
#[derive(Default)]
struct Body {
    size: u64,
    /// Fin dove i byte sul disco sono buoni; dopo si leggono zeri.
    valid: u64,
    /// Quanto spazio ha adesso sul disco: cresce a scatti mentre si scrive.
    room: u64,
    ext: Vec<(u64, u64)>,
    turn: u64,
    dirty: bool,
    /// La versione precedente e' gia' stata messa da parte.
    kept: bool,
    locks: Vec<(u64, u64, bool, u64)>,
}

struct Server {
    /// Piu' di uno: due computer possono bussare nello stesso istante.
    listen: Vec<SocketHandle>,
    conns: Vec<Conn>,
    opens: BTreeMap<u64, Open>,
    files: BTreeMap<String, Body>,
    next: u64,
    guid: [u8; 16],
    /// Password sbagliate: indirizzo, quante, fino a quando si rifiuta.
    wrong: Vec<(Ipv4Addr, u32, u64)>,
}

static SRV: Mutex<Server> = Mutex::new(Server { listen: Vec::new(), conns: Vec::new(), opens: BTreeMap::new(), files: BTreeMap::new(), next: 1, guid: [0; 16], wrong: Vec::new() });

/// Chi e' collegato adesso: nome utente e indirizzo.
pub fn guests() -> Vec<(String, Ipv4Addr)> {
    let Some(s) = SRV.try_lock() else { return Vec::new() };
    let l = utenti::list();
    s.conns.iter().flat_map(|c| c.sessions.values().filter_map(|x| x.uid).map(|u| (l.iter().find(|x| x.uid == u).map(|x| x.name.clone()).unwrap_or_default(), c.peer))).collect()
}

fn local(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}

/// Dal ciclo principale.
pub fn tick() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    work();
    // Ogni tanto si dice al firewall se c'e' qualcosa di condiviso: solo allora la porta resta aperta.
    static TURN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    if TURN.fetch_add(1, Ordering::Relaxed) % 256 == 0 {
        crate::muro::set_sharing(!shares().is_empty());
    }
    BUSY.store(false, Ordering::Release);
}

fn work() {
    let on = enabled() && net::configured();
    let mut s = SRV.lock();
    if CHANGED.swap(false, Ordering::AcqRel) || !on {
        if !s.listen.is_empty() || !s.conns.is_empty() {
            s.stop();
        }
        if !on {
            return;
        }
    }
    if s.guid == [0; 16] {
        crate::random::fill(&mut s.guid);
    }
    // Finche' un computer continua a chiedere si resta qui un attimo: la risposta parte subito.
    let t0 = interrupts::uptime_ms();
    let mut last = t0;
    loop {
        let did = s.turn();
        let now = interrupts::uptime_ms();
        if did {
            last = now;
        }
        if now > last + 1 || now > t0 + 25 || s.conns.is_empty() {
            break;
        }
    }
}

impl Server {
    fn stop(&mut self) {
        for i in 0..self.conns.len() {
            self.conns[i].dead = true;
        }
        self.sweep();
        for h in core::mem::take(&mut self.listen) {
            net::with(|n| {
                n.socks().get_mut::<tcp::Socket>(h).abort();
                n.socks().remove(h);
            });
        }
    }

    /// Toglie le connessioni finite e chiude i loro file.
    fn sweep(&mut self) {
        while let Some(i) = self.conns.iter().position(|c| c.dead) {
            let c = self.conns.remove(i);
            let ids: Vec<u64> = self.opens.iter().filter(|o| o.1.conn == c.h).map(|o| *o.0).collect();
            for id in ids {
                let _ = self.close(id);
            }
            net::with(|n| {
                n.socks().get_mut::<tcp::Socket>(c.h).close();
                n.linger(c.h);
            });
        }
    }

    /// Un giro: connessioni nuove, dati arrivati, risposte da mandare. Vero se e' successo qualcosa.
    fn turn(&mut self) -> bool {
        let mut did = false;
        let now = interrupts::uptime_ms();
        // Chi ascolta diventa la connessione, e se ne prepara un altro.
        for h in self.listen.clone() {
            let state = net::with(|n| {
                let k = n.socks().get::<tcp::Socket>(h);
                (k.is_open(), k.may_send(), k.remote_endpoint().map(|e| e.addr))
            });
            match state {
                Some((_, true, Some(IpAddress::Ipv4(peer)))) => {
                    self.listen.retain(|x| *x != h);
                    did = true;
                    let full = self.conns.len() >= MAX_CONN;
                    self.conns.push(Conn { h, peer, inp: Vec::new(), out: Vec::new(), sessions: BTreeMap::new(), dialect: 0, hello: Vec::new(), since: now, active: now, dead: full || !local(peer) });
                }
                Some((false, ..)) => {
                    net::with(|n| n.socks().remove(h));
                    self.listen.retain(|x| *x != h);
                }
                _ => {}
            }
        }
        while self.listen.len() < 4 {
            let Some(h) = net::with(|n| {
                let mut k = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 128 << 10]), tcp::SocketBuffer::new(vec![0; 128 << 10]));
                k.set_keep_alive(Some(smoltcp::time::Duration::from_secs(60)));
                k.set_timeout(Some(smoltcp::time::Duration::from_secs(150)));
                k.set_nagle_enabled(false);
                let _ = k.listen(PORT);
                n.socks().add(k)
            }) else { break };
            self.listen.push(h);
        }
        for i in 0..self.conns.len() {
            let c = &mut self.conns[i];
            let h = c.h;
            let alive = net::with(|n| {
                let k = n.socks().get_mut::<tcp::Socket>(h);
                if !c.out.is_empty() && k.can_send() {
                    let n = k.send_slice(&c.out).unwrap_or(0);
                    c.out.drain(..n);
                    did |= n > 0;
                }
                // Prima si mandano le risposte, poi si accettano altre domande.
                while k.can_recv() && c.inp.len() < 256 << 10 {
                    let _ = k.recv(|b| {
                        c.inp.extend_from_slice(b);
                        (b.len(), ())
                    });
                    did = true;
                }
                k.may_recv() || k.can_recv()
            });
            if did {
                c.active = now;
            }
            // Chi si collega e non entra non occupa un posto per sempre.
            if alive != Some(true) || c.sessions.values().all(|s| s.uid.is_none()) && now > c.since + 30_000 {
                c.dead = true;
                continue;
            }
            while self.conns[i].out.len() < 256 << 10 {
                let c = &mut self.conns[i];
                let Some(head) = c.inp.first_chunk::<4>() else { break };
                let n = u32::from_be_bytes(*head) as usize;
                if n > 200 << 10 {
                    c.dead = true;
                    break;
                }
                if c.inp.len() < 4 + n {
                    break;
                }
                let m = c.inp[4..4 + n].to_vec();
                c.inp.drain(..4 + n);
                match self.message(i, &m) {
                    Some(r) if r.is_empty() => {}
                    Some(r) => {
                        let c = &mut self.conns[i];
                        c.out.extend((r.len() as u32).to_be_bytes());
                        c.out.extend(r);
                    }
                    None => {
                        self.conns[i].dead = true;
                        break;
                    }
                }
                did = true;
            }
            // Le risposte partono in questo stesso giro.
            let c = &mut self.conns[i];
            net::with(|n| {
                let k = n.socks().get_mut::<tcp::Socket>(h);
                if !c.out.is_empty() && k.can_send() {
                    let n = k.send_slice(&c.out).unwrap_or(0);
                    c.out.drain(..n);
                }
            });
        }
        self.sweep();
        did
    }

    /// Uno o piu' comandi incatenati. None: si chiude la connessione.
    fn message(&mut self, ci: usize, m: &[u8]) -> Option<Vec<u8>> {
        if m.starts_with(b"\xFFSMB") {
            // Presentazione vecchia maniera: si passa subito alla versione 2.
            if m.get(4) != Some(&0x72) || self.conns[ci].dialect != 0 {
                return None;
            }
            let has = |s: &[u8]| m.windows(s.len()).any(|w| w == s);
            let d = if has(b"SMB 2.???") { 0x02FF } else if has(b"SMB 2.002") { 0x0202 } else { return None };
            return Some(self.header(0, OK, 0, 0, 0, &self.hello(d)));
        }
        let mut out: Vec<u8> = Vec::new();
        let mut rest = m;
        let (mut sid, mut tid, mut fid) = (0u64, 0u32, None);
        let mut failed = None;
        loop {
            if rest.len() < 64 || &rest[..4] != b"\xFESMB" {
                return None;
            }
            let next = u32a(rest, 20) as usize;
            if next != 0 && (next % 8 != 0 || next < 64 || next > rest.len()) {
                return None;
            }
            let one = if next == 0 { rest } else { &rest[..next] };
            let flags = u32a(one, 16);
            let cmd = u16a(one, 12) as u16;
            if flags & 4 == 0 {
                (sid, tid, fid, failed) = (u64a(one, 40), u32a(one, 36), None, None);
            }
            let mid = u64a(one, 24);
            // CANCEL non ha risposta.
            if cmd != 12 {
                let key = self.conns[ci].sessions.get(&sid).filter(|s| s.uid.is_some()).map(|s| s.key);
                let signed = match (key, cmd) {
                    (_, 0 | 1) => true,
                    (Some(k), _) => flags & 8 != 0 && signature(&k, one) == one[48..64],
                    (None, _) => true,
                };
                let r = if !signed {
                    Err(DENIED)
                } else if let Some(e) = failed {
                    Err(e)
                } else {
                    self.command(ci, cmd, one, &mut sid, &mut tid, &mut fid)
                };
                let (status, body) = match r {
                    Ok(x) => x,
                    Err(e) => {
                        failed = Some(e);
                        (e, vec![9, 0, 0, 0, 0, 0, 0, 0, 0])
                    }
                };
                if status == CLOSED && cmd == 0 {
                    return None;
                }
                let asked = u16a(one, 14).clamp(1, 128) as u16;
                let mut a = self.header(cmd, status, mid, tid, sid, &body);
                a[14..16].copy_from_slice(&asked.to_le_bytes());
                a[16] |= (flags & 4) as u8;
                if next != 0 {
                    a.resize(a.len().next_multiple_of(8), 0);
                    let n = a.len() as u32;
                    a[20..24].copy_from_slice(&n.to_le_bytes());
                }
                // La chiave c'e' da quando l'ingresso e' riuscito: anche quella risposta si firma.
                if let Some(k) = self.conns[ci].sessions.get(&sid).filter(|s| s.uid.is_some()).map(|s| s.key).or(key) {
                    if cmd != 0 {
                        a[16] |= 8;
                        let s = signature(&k, &a);
                        a[48..64].copy_from_slice(&s);
                    }
                }
                if cmd == 2 {
                    self.conns[ci].sessions.remove(&sid);
                }
                out.extend(a);
            }
            if next == 0 {
                return Some(out);
            }
            rest = &rest[next..];
        }
    }

    fn header(&self, cmd: u16, status: u32, mid: u64, tid: u32, sid: u64, body: &[u8]) -> Vec<u8> {
        let mut m = vec![0u8; 64];
        m[..4].copy_from_slice(b"\xFESMB");
        m[4] = 64;
        m[8..12].copy_from_slice(&status.to_le_bytes());
        m[12..14].copy_from_slice(&cmd.to_le_bytes());
        m[14] = 1;
        m[16] = 1; // risposta
        m[24..32].copy_from_slice(&mid.to_le_bytes());
        m[36..40].copy_from_slice(&tid.to_le_bytes());
        m[40..48].copy_from_slice(&sid.to_le_bytes());
        m.extend_from_slice(body);
        m
    }

    fn hello(&self, dialect: u16) -> Vec<u8> {
        let mut b = W::new(65);
        // La firma e' possibile e obbligatoria.
        b.u16(3).u16(dialect).u16(0).raw(&self.guid).u32(0);
        b.u32(MAX_IO as u32).u32(MAX_IO as u32).u32(MAX_IO as u32);
        let tok = der(0x60, &[&[6, 6, 0x2B, 6, 1, 5, 5, 2][..], &der(0xA0, &der(0x30, &der(0xA0, &der(0x30, NTLM_OID))))].concat());
        b.u64(filetime(crate::time::real_ns())).u64(0).u16(128).u16(tok.len() as u16).u32(0).raw(&tok);
        b.0
    }

    fn command(&mut self, ci: usize, cmd: u16, m: &[u8], sid: &mut u64, tid: &mut u32, last: &mut Option<u64>) -> Answer {
        match cmd {
            0 => {
                let n = u16a(m, 66).min(64);
                let l: Vec<usize> = (0..n).map(|i| u16a(m, 100 + i * 2)).collect();
                let d = if l.contains(&0x0210) { 0x0210 } else if l.contains(&0x0202) { 0x0202 } else { return Err(UNSUPPORTED) };
                let c = &mut self.conns[ci];
                if c.dialect != 0 {
                    return Err(CLOSED);
                }
                c.dialect = d;
                c.hello = m.to_vec();
                return Ok((OK, self.hello(d)));
            }
            1 => return self.setup(ci, m, sid),
            13 => return Ok((OK, vec![4, 0, 0, 0])),
            _ => {}
        }
        let uid = self.conns[ci].sessions.get(sid).and_then(|s| s.uid).ok_or(NO_SESSION)?;
        let conn = self.conns[ci].h;
        match cmd {
            2 => {
                let ids: Vec<u64> = self.opens.iter().filter(|o| o.1.conn == conn && o.1.sid == *sid).map(|o| *o.0).collect();
                for i in ids {
                    let _ = self.close(i);
                }
                return Ok((OK, vec![4, 0, 0, 0]));
            }
            3 => {
                let p = unwide(part(m, u16a(m, 68), u16a(m, 70))?);
                let name = p.rsplit('\\').next().unwrap_or("");
                let (tree, rights) = if name.eq_ignore_ascii_case("IPC$") {
                    (None, 0x0012_019F)
                } else {
                    let sh = shares().into_iter().find(|x| x.name.to_lowercase() == name.to_lowercase()).ok_or(NO_SHARE)?;
                    let r = access_of(sh.right(uid));
                    if r == 0 {
                        return Err(DENIED);
                    }
                    (Some(sh.name), r)
                };
                self.next += 1;
                *tid = self.next as u32;
                let pipe = tree.is_none();
                self.conns[ci].sessions.get_mut(sid).unwrap().trees.insert(*tid, tree);
                // Niente copie locali fuori rete: i file si vedono sempre come sono.
                let mut b = W::new(16);
                b.u16(if pipe { 2 } else { 1 }).u32(if pipe { 0 } else { 0x30 }).u32(0).u32(rights);
                return Ok((OK, b.0));
            }
            _ => {}
        }
        let tree = self.conns[ci].sessions[sid].trees.get(tid).cloned().ok_or(NO_TREE)?;
        // Cartella e permesso, riletti a ogni comando.
        let share = match &tree {
            None => None,
            Some(n) => {
                let x = shares().into_iter().find(|x| x.name == *n).ok_or(NO_SHARE)?;
                let r = access_of(x.right(uid));
                Some((x.path, r))
            }
        };
        let id_at = match cmd {
            6 | 7 | 11 | 14 | 15 => 72,
            8 | 9 | 17 => 80,
            10 => 72,
            16 => 88,
            _ => 0,
        };
        let id = if id_at > 0 {
            let mut i = u64a(m, id_at + 8);
            if i == u64::MAX {
                i = last.unwrap_or(0);
            }
            // DFS e la verifica della presentazione non riguardano un file.
            if cmd != 11 || i != 0 && i != u64::MAX {
                let o = self.opens.get(&i).ok_or(CLOSED)?;
                if o.conn != conn || o.sid != *sid || o.tid != *tid {
                    return Err(CLOSED);
                }
            }
            *last = Some(i);
            i
        } else {
            0
        };
        match cmd {
            4 => {
                let ids: Vec<u64> = self.opens.iter().filter(|o| o.1.conn == conn && o.1.sid == *sid && o.1.tid == *tid).map(|o| *o.0).collect();
                for i in ids {
                    let _ = self.close(i);
                }
                self.conns[ci].sessions.get_mut(sid).unwrap().trees.remove(tid);
                Ok((OK, vec![4, 0, 0, 0]))
            }
            5 => {
                let (i, b) = self.create(conn, *sid, *tid, share, m)?;
                *last = Some(i);
                Ok((OK, b))
            }
            6 => {
                let o = &self.opens[&id];
                let look = (!matches!(o.what, What::Pipe(_)) && u16a(m, 66) & 1 != 0).then(|| o.path.clone());
                self.close(id)?;
                let mut b = W::new(60);
                match look.and_then(|p| self.info(&p).ok()) {
                    Some(i) => {
                        b.u16(1).u32(0);
                        i.times(&mut b);
                        b.u64(i.room).u64(i.size).u32(i.attr());
                    }
                    None => {
                        b.0.resize(60, 0);
                    }
                }
                Ok((OK, b.0))
            }
            7 => Ok((OK, vec![4, 0, 0, 0])),
            8 => self.read(id, u64a(m, 72), u32a(m, 68) as usize, u32a(m, 96) as usize),
            9 => {
                let d = part(m, u16a(m, 66), u32a(m, 68) as usize)?;
                self.write(id, u64a(m, 72), d)?;
                let mut b = W::new(17);
                b.u16(0).u32(d.len() as u32).u32(0).u32(0);
                Ok((OK, b.0))
            }
            10 => self.lock(id, m),
            11 => self.control(ci, id, uid, m),
            14 => self.directory(id, m),
            16 => self.query(id, m),
            17 => self.set(id, share, m),
            _ => Err(UNSUPPORTED),
        }
    }

    // ---- ingresso ----

    fn setup(&mut self, ci: usize, m: &[u8], sid: &mut u64) -> Answer {
        let c = &mut self.conns[ci];
        if c.dialect == 0 {
            return Err(INVALID);
        }
        let blob = part(m, u16a(m, 76), u16a(m, 78))?;
        if *sid == 0 {
            if c.sessions.len() >= 8 {
                return Err(NO_ROOM);
            }
            let mut r = [0u8; 8];
            crate::random::fill(&mut r);
            *sid = u64::from_le_bytes(r) | 1;
            c.sessions.insert(*sid, Session { asked: None, uid: None, key: [0; 16], trees: BTreeMap::new() });
        }
        let peer = c.peer;
        let s = c.sessions.get_mut(sid).ok_or(NO_SESSION)?;
        let wrapped = !blob.starts_with(b"NTLMSSP\0");
        let answer = |status: u32, state: u8, tok: &[u8]| {
            let t = if wrapped {
                let mut x = der(0xA0, &[0x0A, 1, state]);
                if status != OK {
                    x.extend(der(0xA1, NTLM_OID));
                }
                if !tok.is_empty() {
                    x.extend(der(0xA2, &der(4, tok)));
                }
                der(0xA1, &der(0x30, &x))
            } else {
                tok.to_vec()
            };
            let mut b = W::new(9);
            b.u16(0).u16(72).u16(t.len() as u16).raw(&t);
            Ok((status, b.0))
        };
        let Some(msg) = ntlm(blob) else {
            // Il client propone altro (Kerberos): gli si chiede NTLM.
            return if wrapped && s.asked.is_none() { answer(PENDING_LOGIN, 1, &[]) } else { Err(INVALID) };
        };
        match u32a(msg, 8) {
            1 => {
                let ch = challenge(u32a(msg, 12));
                let r = answer(PENDING_LOGIN, 1, &ch);
                s.asked = Some((msg.to_vec(), ch));
                r
            }
            3 => {
                let (hello, ch) = s.asked.take().ok_or(INVALID)?;
                let now = interrupts::uptime_ms();
                self.wrong.retain(|w| now < w.2);
                if self.wrong.iter().any(|w| w.0 == peer && w.1 >= 6) {
                    self.conns[ci].sessions.remove(sid);
                    return Err(NO_LOGON);
                }
                match check(&hello, &ch, msg) {
                    Some((uid, key)) => {
                        let s = self.conns[ci].sessions.get_mut(sid).unwrap();
                        // Un nuovo ingresso sulla stessa sessione non cambia utente.
                        if s.uid.is_some_and(|u| u != uid) {
                            return Err(DENIED);
                        }
                        if s.uid.is_none() {
                            (s.uid, s.key) = (Some(uid), key);
                        }
                        self.wrong.retain(|w| w.0 != peer);
                        crate::serial_log(format_args!("[condivisioni] entra l'utente {uid} da {peer}"));
                        answer(OK, 0, &[])
                    }
                    None => {
                        if let Some(w) = self.wrong.iter_mut().find(|w| w.0 == peer) {
                            (w.1, w.2) = (w.1 + 1, now + 60_000);
                        } else if self.wrong.len() < 256 {
                            self.wrong.push((peer, 1, now + 60_000));
                        }
                        self.conns[ci].sessions.remove(sid);
                        crate::serial_log(format_args!("[condivisioni] ingresso rifiutato da {peer}"));
                        Err(NO_LOGON)
                    }
                }
            }
            _ => Err(INVALID),
        }
    }

    // ---- file ----

    fn info(&self, path: &str) -> Result<Info, u32> {
        let mut i = data(|d| if path.is_empty() { Err("cartella non trovata") } else { d.stat(path) }).map(|e| Info::of(path, &e))?;
        if let Some(b) = self.files.get(&path.to_lowercase()) {
            (i.size, i.room) = (b.size, b.room);
        }
        Ok(i)
    }

    fn create(&mut self, conn: SocketHandle, sid: u64, tid: u32, share: Option<(String, u32)>, m: &[u8]) -> Result<(u64, Vec<u8>), u32> {
        if self.opens.len() >= MAX_OPEN {
            return Err(NO_ROOM);
        }
        let name = unwide(part(m, u16a(m, 108), u16a(m, 110))?);
        let (want, mode, disp, opts) = (u32a(m, 88), u32a(m, 96), u32a(m, 100), u32a(m, 104));
        self.next += 1;
        let id = self.next;
        let done = |action: u32, i: &Info| {
            let mut b = W::new(89);
            b.u16(0).u32(action);
            i.times(&mut b);
            b.u64(i.room).u64(i.size).u32(i.attr()).u32(0).u64(id).u64(id).u32(0).u32(0);
            b.0
        };
        let Some((root, max)) = share else {
            if !name.trim_start_matches('\\').eq_ignore_ascii_case("srvsvc") {
                return Err(NOT_FOUND);
            }
            self.opens.insert(id, Open { conn, sid, tid, path: String::new(), what: What::Pipe(Vec::new()), access: want, share: 7, delete: false });
            return Ok((id, done(1, &Info { dir: false, size: 0, room: 4096, time: 0, id: 0 })));
        };
        let path = clean(&root, &name)?;
        let top = path == root;
        // Tradotti i permessi generici, si concede solo cio' che la cartella permette.
        let mut access = want & 0x01FF_FFFF;
        for (bit, v) in [(0x8000_0000u32, READ), (0x4000_0000, WRITE), (0x2000_0000, 0x0012_00A0), (0x1000_0000, 0x0013_01FF)] {
            if want & bit != 0 {
                access |= v;
            }
        }
        if access & 0x0200_0000 != 0 || want & 0x0200_0000 != 0 {
            access = access & !0x0200_0000 | max;
        }
        if access & !max != 0 || opts & 0x1000 != 0 && access & 0x1_0000 == 0 {
            return Err(DENIED);
        }
        let old = self.info(&path);
        if old.is_err() && path.len() > root.len() {
            let up = vfs::parent(&path);
            if !data(|d| d.stat(&up)).is_ok_and(|e| e.is_dir) {
                return Err(NO_PATH);
            }
        }
        let writes = max & 2 != 0;
        let (action, dir) = match (&old, disp) {
            (Ok(_), 2) => return Err(EXISTS),
            (Err(e), 1 | 4) => return Err(*e),
            (Ok(i), 1 | 3) => (1, i.dir),
            (Ok(i), 0 | 4 | 5) if i.dir => return Err(if opts & 1 != 0 { INVALID } else { IS_DIR }),
            (Ok(_), 0 | 4 | 5) => (3, false),
            (Err(NOT_FOUND), 0 | 2 | 3 | 5) => (2, opts & 1 != 0),
            (Err(e), _) => return Err(*e),
            _ => return Err(INVALID),
        };
        if action != 1 && !writes {
            return Err(DENIED);
        }
        if dir && opts & 0x40 != 0 {
            return Err(IS_DIR);
        }
        if !dir && opts & 1 != 0 {
            return Err(NOT_DIR);
        }
        let low = path.to_lowercase();
        // Chi ha gia' aperto il file dice che cosa lascia fare agli altri, e viceversa.
        let need = |a: u32| (a & 1 != 0) as u32 | ((a & 6 != 0) as u32) << 1 | ((a & 0x1_0000 != 0) as u32) << 2;
        for o in self.opens.values().filter(|o| !matches!(o.what, What::Pipe(_)) && o.path.to_lowercase() == low) {
            if o.delete {
                return Err(0xC000_0056);
            }
            if need(access) & !o.share != 0 || need(o.access) & !mode != 0 {
                return Err(SHARING);
            }
        }
        if top && (opts & 0x1000 != 0 || access & 0x1_0000 != 0 && action != 1) {
            return Err(DENIED);
        }
        match (action, dir) {
            (2, true) => data(|d| d.mkdir(&path))?,
            (2, false) => data(|d| d.write(&path, &[]))?,
            (3, _) => {
                keep(&path, false);
                data(|d| d.set_len(&path, 0, 0))?;
                self.files.remove(&low);
            }
            _ => {}
        }
        let i = self.info(&path)?;
        if !dir && !self.files.contains_key(&low) {
            self.files.insert(low, Body { size: i.size, valid: i.size, room: i.size, turn: u64::MAX, kept: action != 1, ..Default::default() });
        }
        let what = if dir { What::Dir { list: Vec::new(), at: 0, read: false } } else { What::File };
        self.opens.insert(id, Open { conn, sid, tid, path, what, access, share: mode, delete: opts & 0x1000 != 0 });
        Ok((id, done(action, &i)))
    }

    fn close(&mut self, id: u64) -> Result<(), u32> {
        let Some(o) = self.opens.remove(&id) else { return Err(CLOSED) };
        if matches!(o.what, What::Pipe(_)) {
            return Ok(());
        }
        let low = o.path.to_lowercase();
        let mut others = false;
        for x in self.opens.values_mut().filter(|x| x.path.to_lowercase() == low && !matches!(x.what, What::Pipe(_))) {
            // Si cancella quando l'ultimo lo chiude.
            x.delete |= o.delete;
            others = true;
        }
        if let Some(b) = self.files.get_mut(&low) {
            b.locks.retain(|l| l.3 != id);
        }
        if others {
            return Ok(());
        }
        let body = self.files.remove(&low);
        if o.delete {
            keep(&o.path, true);
            return data(|d| {
                if d.stat(&o.path)?.is_dir && !d.list(&o.path)?.is_empty() {
                    return Err("la cartella non e' vuota");
                }
                d.remove(&o.path)
            });
        }
        match body {
            Some(mut b) if b.dirty => b.finish(&o.path),
            _ => Ok(()),
        }
    }

    fn body(&mut self, id: u64, need: u32) -> Result<(String, &mut Body), u32> {
        let o = self.opens.get(&id).ok_or(CLOSED)?;
        if !matches!(o.what, What::File) {
            return Err(BAD_REQUEST);
        }
        if o.access & need == 0 {
            return Err(DENIED);
        }
        let path = o.path.clone();
        let b = self.files.get_mut(&path.to_lowercase()).ok_or(CLOSED)?;
        Ok((path, b))
    }

    fn read(&mut self, id: u64, off: u64, len: usize, min: usize) -> Answer {
        let len = len.min(MAX_IO);
        let mut status = OK;
        let d = if let Some(Open { what: What::Pipe(p), .. }) = self.opens.get_mut(&id) {
            if p.is_empty() {
                return Err(0xC000_00B0);
            }
            let n = len.min(p.len());
            if n < p.len() {
                status = OVERFLOW;
            }
            p.drain(..n).collect()
        } else {
            let (path, b) = self.body(id, 0x21)?;
            b.find(&path)?;
            let n = b.size.saturating_sub(off).min(len as u64) as usize;
            if n == 0 && len > 0 || n < min {
                return Err(EOF);
            }
            b.fetch(off, n)?
        };
        let mut b = W::new(17);
        b.u8(80).u8(0).u32(d.len() as u32).u32(0).u32(0).raw(&d);
        Ok((status, b.0))
    }

    fn write(&mut self, id: u64, off: u64, d: &[u8]) -> Result<(), u32> {
        if d.len() > MAX_IO {
            return Err(INVALID);
        }
        if let Some(Open { what: What::Pipe(p), sid, conn, .. }) = self.opens.get_mut(&id) {
            let uid = self.conns.iter().find(|c| c.h == *conn).and_then(|c| c.sessions.get(sid)).and_then(|s| s.uid).unwrap_or(0);
            *p = rpc::answer(d, &visible(uid));
            return Ok(());
        }
        let (path, b) = self.body(id, 6)?;
        // u64::MAX significa "in fondo al file".
        let off = if off == u64::MAX { b.size } else { off };
        let end = off.checked_add(d.len() as u64).filter(|e| *e < 1 << 50).ok_or(INVALID)?;
        if d.is_empty() {
            return Ok(());
        }
        b.keep(&path);
        b.find(&path)?;
        b.dirty = true;
        if end > b.room {
            // A scatti: un file grande che arriva a pezzi non fa riscrivere le tabelle ogni volta.
            let more = end.max(b.room + b.room.clamp(1 << 20, 64 << 20));
            if b.set(&path, more).is_err() {
                b.set(&path, end)?;
            }
        }
        if off > b.valid {
            b.blank(off)?;
        }
        b.store(off, d)?;
        b.valid = b.valid.max(end);
        b.size = b.size.max(end);
        vfs::touch();
        Ok(())
    }

    fn lock(&mut self, id: u64, m: &[u8]) -> Answer {
        let (_, b) = self.body(id, 7)?;
        let n = u16a(m, 66).min(64);
        for i in 0..n {
            let o = 88 + i * 24;
            let (off, len, fl) = (u64a(m, o), u64a(m, o + 8), u32a(m, o + 16));
            if fl & 4 != 0 {
                let k = b.locks.iter().position(|l| (l.0, l.1, l.3) == (off, len, id)).ok_or(0xC000_007Eu32)?;
                b.locks.remove(k);
            } else {
                let ex = fl & 2 != 0;
                if b.locks.iter().any(|l| (ex || l.2) && off < l.0.saturating_add(l.1) && l.0 < off.saturating_add(len)) {
                    return Err(LOCKED);
                }
                if b.locks.len() >= 1024 {
                    return Err(NO_ROOM);
                }
                b.locks.push((off, len, ex, id));
            }
        }
        Ok((OK, vec![4, 0, 0, 0]))
    }

    fn control(&mut self, ci: usize, id: u64, uid: u32, m: &[u8]) -> Answer {
        let code = u32a(m, 68);
        let inp = part(m, u32a(m, 88) as usize, u32a(m, 92) as usize)?;
        let max = (u32a(m, 108) as usize).min(MAX_IO);
        let mut status = OK;
        let out = match code {
            // Domanda e risposta sul canale dei servizi.
            0x0011_C017 => {
                let Some(Open { what: What::Pipe(p), .. }) = self.opens.get_mut(&id) else { return Err(BAD_REQUEST) };
                let mut a = rpc::answer(inp, &visible(uid));
                if a.len() > max {
                    status = OVERFLOW;
                    *p = a.split_off(max);
                }
                a
            }
            // "Che cosa mi avevi detto all'inizio?": se qualcuno ha cambiato la presentazione si vede.
            0x0014_0204 => {
                let h = &self.conns[ci].hello;
                let n = u16a(h, 66);
                let same = inp.len() >= 24 && inp[..4] == h[72..76] && inp[4..20] == h[76..92] && inp[20..22] == h[68..70] && u16a(inp, 22) == n && inp.get(24..24 + n * 2) == h.get(100..100 + n * 2);
                if !same {
                    self.conns[ci].dead = true;
                    return Err(DENIED);
                }
                let mut b = W(Vec::new());
                b.u32(0).raw(&self.guid).u16(3).u16(self.conns[ci].dialect);
                b.0
            }
            0x0006_0194 | 0x0006_01B0 => return Err(0xC000_0225),
            _ => return Err(BAD_REQUEST),
        };
        let mut b = W::new(49);
        b.u16(0).u32(code).raw(&m[72..88]).u32(112).u32(0).u32(112).u32(out.len() as u32).u32(0).u32(0).raw(&out);
        Ok((status, b.0))
    }

    fn directory(&mut self, id: u64, m: &[u8]) -> Answer {
        let (class, fl) = (m[66], m[67]);
        let pat = unwide(part(m, u16a(m, 88), u16a(m, 90))?).to_lowercase();
        let max = (u32a(m, 92) as usize).min(MAX_IO);
        let path = self.opens[&id].path.clone();
        let fresh = match &self.opens[&id].what {
            What::Dir { read, .. } => !read || fl & 0x11 != 0,
            _ => return Err(INVALID),
        };
        if fresh {
            let me = self.info(&path)?;
            let l = data(|d| d.list(&path))?;
            let dot = |n: &str| Row { name: n.into(), dir: true, size: 0, time: me.time, id: me.id };
            let mut rows = vec![dot("."), dot("..")];
            for e in &l {
                let p = format!("{path}/{}", e.name);
                let mut i = Info::of(&p, e);
                if let Some(b) = self.files.get(&p.to_lowercase()) {
                    i.size = b.size;
                }
                rows.push(Row { name: e.name.clone(), dir: i.dir, size: i.size, time: i.time, id: i.id });
            }
            rows.retain(|r| wild(&pat, &r.name.to_lowercase()));
            if let What::Dir { list, at, read } = &mut self.opens.get_mut(&id).unwrap().what {
                if rows.is_empty() {
                    return Err(0xC000_000F);
                }
                (*list, *at, *read) = (rows, 0, true);
            }
        }
        let What::Dir { list, at, .. } = &mut self.opens.get_mut(&id).unwrap().what else { return Err(INVALID) };
        let mut out: Vec<u8> = Vec::new();
        let mut prev = None;
        while let Some(r) = list.get(*at) {
            let n = wide(&r.name);
            let i = Info { dir: r.dir, size: r.size, room: r.size.next_multiple_of(4096), time: r.time, id: r.id };
            let mut b = W(Vec::new());
            b.u32(0).u32(0);
            if class != 12 {
                i.times(&mut b);
                b.u64(i.size).u64(if i.dir { 0 } else { i.room }).u32(i.attr());
            }
            b.u32(n.len() as u32);
            match class {
                1 | 12 => {}
                2 => {
                    b.u32(0);
                }
                3 => {
                    b.u32(0).u16(0).raw(&[0; 24]);
                }
                37 => {
                    b.u32(0).u16(0).raw(&[0; 24]).u16(0).u64(i.id);
                }
                38 => {
                    b.u32(0).u32(0).u64(i.id);
                }
                _ => return Err(0xC000_0003),
            }
            b.raw(&n);
            let start = out.len().next_multiple_of(8);
            if start + b.0.len() > max {
                break;
            }
            out.resize(start, 0);
            if let Some(p) = prev {
                let gap: u32 = (start - p) as u32;
                out[p..p + 4].copy_from_slice(&gap.to_le_bytes());
            }
            prev = Some(start);
            out.extend(b.0);
            *at += 1;
            if fl & 2 != 0 {
                break;
            }
        }
        if out.is_empty() {
            return Err(if *at < list.len() { 0xC000_0023 } else { NO_MORE });
        }
        Ok((OK, buffer(&out)))
    }

    fn query(&mut self, id: u64, m: &[u8]) -> Answer {
        let (kind, class) = (m[66], m[67]);
        let max = u32a(m, 68) as usize;
        let o = &self.opens[&id];
        let mut b = W(Vec::new());
        if let What::Pipe(_) = o.what {
            if (kind, class) != (1, 5) {
                return Err(BAD_REQUEST);
            }
            b.u64(4096).u64(0).u32(1).u32(1);
            return Ok((OK, buffer(&b.0)));
        }
        match kind {
            1 => {
                let i = self.info(&o.path)?;
                let name = {
                    let root = shares().into_iter().filter(|s| o.path == s.path || o.path.starts_with(&format!("{}/", s.path))).map(|s| s.path.len()).max().unwrap_or(0);
                    wide(&format!("\\{}", o.path[root..].trim_start_matches('/').replace('/', "\\")))
                };
                let basic = |b: &mut W| {
                    i.times(b);
                    b.u32(i.attr()).u32(0);
                };
                let standard = |b: &mut W| {
                    b.u64(i.room).u64(i.size).u32(1).u8(o.delete as u8).u8(i.dir as u8).u16(0);
                };
                match class {
                    4 => basic(&mut b),
                    5 => standard(&mut b),
                    6 => {
                        b.u64(i.id);
                    }
                    7 | 16 | 17 => {
                        b.u32(0);
                    }
                    8 => {
                        b.u32(o.access);
                    }
                    9 => {
                        b.u32(name.len() as u32).raw(&name);
                    }
                    14 => {
                        b.u64(0);
                    }
                    18 => {
                        basic(&mut b);
                        standard(&mut b);
                        b.u64(i.id).u32(0).u32(o.access).u64(0).u32(0).u32(0).u32(name.len() as u32).raw(&name);
                    }
                    22 => {
                        if !i.dir {
                            let n = wide("::$DATA");
                            b.u32(0).u32(n.len() as u32).u64(i.size).u64(i.room).raw(&n);
                        }
                    }
                    28 => {
                        b.u64(i.size).u64(0);
                    }
                    34 => {
                        i.times(&mut b);
                        b.u64(i.room).u64(i.size).u32(i.attr()).u32(0);
                    }
                    35 => {
                        b.u32(i.attr()).u32(0);
                    }
                    21 => return Err(NOT_FOUND),
                    _ => return Err(0xC000_0003),
                }
            }
            2 => {
                let (total, free) = data(|d| Ok((d.total_bytes() / 4096, d.free_bytes() / 4096)))?;
                match class {
                    1 => {
                        let n = wide("Dati");
                        b.u64(0).u32(0x5533_4F53).u32(n.len() as u32).u16(0).raw(&n);
                    }
                    3 => {
                        b.u64(total).u64(free).u32(8).u32(512);
                    }
                    4 => {
                        b.u32(7).u32(0x20);
                    }
                    5 => {
                        // Nomi con maiuscole conservate e Unicode.
                        let n = wide("exFAT");
                        b.u32(6).u32(255).u32(n.len() as u32).raw(&n);
                    }
                    7 => {
                        b.u64(total).u64(free).u64(free).u32(8).u32(512);
                    }
                    11 => {
                        b.u32(512).u32(512).u32(512).u32(512).u32(3).u32(0).u32(0);
                    }
                    _ => return Err(0xC000_0003),
                }
            }
            3 => {
                // Un permesso solo, uguale per tutti: quello della condivisione.
                let world: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
                b.u8(1).u8(0).u16(0x8004).u32(20).u32(32).u32(0).u32(44).raw(&world).raw(&world);
                b.u16(2).u16(28).u32(1).u8(0).u8(3).u16(20).u32(o.access | READ).raw(&world);
                if b.0.len() > max {
                    // Chi chiede dice quanto spazio ha: gli si risponde quanto ne serve.
                    let mut e = W::new(9);
                    e.u16(0).u32(4).u32(b.0.len() as u32);
                    return Ok((0xC000_0023, e.0));
                }
            }
            _ => return Err(UNSUPPORTED),
        }
        let status = if b.0.len() > max { OVERFLOW } else { OK };
        b.0.truncate(max);
        Ok((status, buffer(&b.0)))
    }

    fn set(&mut self, id: u64, share: Option<(String, u32)>, m: &[u8]) -> Answer {
        let (kind, class) = (m[66], m[67]);
        let d = part(m, u16a(m, 72), u32a(m, 68) as usize)?;
        let (root, _) = share.ok_or(BAD_REQUEST)?;
        let o = &self.opens[&id];
        let (path, access, dir) = (o.path.clone(), o.access, matches!(o.what, What::Dir { .. }));
        let low = path.to_lowercase();
        let good = Ok((OK, vec![2, 0]));
        if kind != 1 {
            return Err(if kind == 3 { DENIED } else { UNSUPPORTED });
        }
        match class {
            4 => {
                if access & 0x100 == 0 {
                    return Err(DENIED);
                }
                let when = u64a(d, 16);
                if d.len() >= 36 && when != 0 && when < 1 << 63 {
                    if let Some(b) = self.files.get_mut(&low).filter(|b| b.dirty) {
                        b.finish(&path)?;
                    }
                    let s = (when / 10_000_000).saturating_sub(11_644_473_600);
                    data(|d| d.set_time(&path, crate::time::local(s).to_fat()))?;
                }
                good
            }
            10 => {
                if access & 0x1_0000 == 0 || path == root {
                    return Err(DENIED);
                }
                let n = u32a(d, 16) as usize;
                let to = clean(&root, &unwide(d.get(20..20 + n).ok_or(INVALID)?))?;
                let used = |p: &str| p == low || p.starts_with(&format!("{low}/"));
                if self.opens.iter().any(|(k, x)| *k != id && !matches!(x.what, What::Pipe(_)) && used(&x.path.to_lowercase())) {
                    return Err(DENIED);
                }
                if let Some(b) = self.files.get_mut(&low).filter(|b| b.dirty) {
                    b.finish(&path)?;
                }
                let tl = to.to_lowercase();
                if tl != low {
                    if let Ok(i) = self.info(&to) {
                        if d[0] == 0 {
                            return Err(EXISTS);
                        }
                        if i.dir || self.files.contains_key(&tl) {
                            return Err(DENIED);
                        }
                        keep(&to, false);
                        data(|d| d.remove(&to))?;
                    }
                    data(|d| d.move_to(&path, &to))?;
                } else if to != path {
                    // Cambiano solo le maiuscole: si passa da un nome provvisorio.
                    let tmp = format!("{path}~{id}");
                    data(|d| d.move_to(&path, &tmp).and_then(|_| d.move_to(&tmp, &to)))?;
                }
                if let Some(mut b) = self.files.remove(&low) {
                    b.turn = u64::MAX;
                    self.files.insert(tl, b);
                }
                self.opens.get_mut(&id).unwrap().path = to;
                vfs::touch();
                good
            }
            13 | 64 => {
                if access & 0x1_0000 == 0 || path == root {
                    return Err(DENIED);
                }
                let on = d.first().is_some_and(|x| x & 1 != 0);
                if on && dir && !data(|d| d.list(&path))?.is_empty() {
                    return Err(NOT_EMPTY);
                }
                self.opens.get_mut(&id).unwrap().delete = on;
                good
            }
            19 | 20 => {
                let n = d.first_chunk::<8>().map(|x| u64::from_le_bytes(*x)).filter(|n| *n < 1 << 50).ok_or(INVALID)?;
                let (path, b) = self.body(id, 6)?;
                b.find(&path)?;
                // Lo spazio prenotato non allunga il file, ma puo' accorciarlo.
                if class == 20 || n < b.size {
                    b.keep(&path);
                    b.dirty = true;
                    b.valid = b.valid.min(n);
                    b.set(&path, n)?;
                    b.size = n;
                    vfs::touch();
                }
                good
            }
            14 | 16 => good,
            _ => Err(UNSUPPORTED),
        }
    }
}

impl Body {
    /// Dove stanno i dati, se da allora qualcuno ha cambiato il disco.
    fn find(&mut self, path: &str) -> Result<(), u32> {
        let (turn, r) = data(|d| Ok((d.turn, if d.turn == self.turn { None } else { Some(d.extents(path)?) })))?;
        if let Some((size, ext)) = r {
            if size != self.room {
                // Lo ha cambiato un programma di questo computer.
                (self.size, self.valid, self.room) = (size, size, size);
            }
            (self.ext, self.turn) = (ext, turn);
        }
        Ok(())
    }

    fn set(&mut self, path: &str, room: u64) -> Result<(), u32> {
        let valid = self.valid;
        data(|d| d.set_len(path, room, valid))?;
        self.room = room;
        self.find(path)
    }

    fn keep(&mut self, path: &str) {
        if !core::mem::replace(&mut self.kept, true) {
            keep(path, false);
        }
    }

    /// Settori interi del file, a tratti.
    fn sectors(&self, at: u64, n: usize, mut f: impl FnMut(&dyn BlockDev, u64, core::ops::Range<usize>) -> Result<(), &'static str>) -> Result<(), u32> {
        data(|d| {
            let dev = d.device();
            let (mut skip, mut o) = (at, 0);
            for &(lba, count) in &self.ext {
                if skip >= count {
                    skip -= count;
                    continue;
                }
                let k = ((count - skip) as usize).min(n - o);
                f(&*dev, lba + skip, o * 512..(o + k) * 512)?;
                (o, skip) = (o + k, 0);
                if o == n {
                    return Ok(());
                }
            }
            Err("lettura oltre la fine del file")
        })
    }

    fn fetch(&self, off: u64, n: usize) -> Result<Vec<u8>, u32> {
        let mut out = vec![0u8; n];
        // Dopo `valid` ci sono i resti di altri file: non si fanno vedere.
        let n = self.valid.saturating_sub(off).min(n as u64) as usize;
        if n > 0 {
            let (a, z) = (off / 512, (off + n as u64).div_ceil(512));
            let mut b = vec![0u8; (z - a) as usize * 512];
            self.sectors(a, (z - a) as usize, |d, l, r| d.read(l, &mut b[r]))?;
            let s = (off % 512) as usize;
            out[..n].copy_from_slice(&b[s..s + n]);
        }
        Ok(out)
    }

    fn store(&self, off: u64, d: &[u8]) -> Result<(), u32> {
        let end = off + d.len() as u64;
        let (a, z) = (off / 512, end.div_ceil(512));
        let mut b = vec![0u8; (z - a) as usize * 512];
        let s = (off % 512) as usize;
        if s != 0 {
            b[..s].copy_from_slice(&self.fetch(a * 512, s)?);
        }
        b[s..s + d.len()].copy_from_slice(d);
        if end % 512 != 0 && self.valid > end {
            let tail = self.fetch(end, (z * 512 - end) as usize)?;
            b[s + d.len()..].copy_from_slice(&tail);
        }
        self.sectors(a, (z - a) as usize, |d, l, r| d.write(l, &b[r]))
    }

    /// Riempie di zeri da `valid` a `to`.
    fn blank(&mut self, to: u64) -> Result<(), u32> {
        if to - self.valid > 512 << 20 {
            return Err(FULL);
        }
        while self.valid < to {
            let n = (to - self.valid).min(1 << 20) as usize;
            self.store(self.valid, &vec![0u8; n])?;
            self.valid += n as u64;
        }
        Ok(())
    }

    /// L'ultimo ha finito: il file prende la sua lunghezza vera.
    fn finish(&mut self, path: &str) -> Result<(), u32> {
        self.find(path)?;
        if self.valid < self.size {
            let size = self.size;
            if self.blank(size).is_err() {
                self.size = self.valid;
            }
        }
        let n = self.size;
        self.set(path, n)?;
        self.dirty = false;
        vfs::touch();
        Ok(())
    }
}

// ---------------- utilita' ----------------

type Answer = Result<(u32, Vec<u8>), u32>;
const READ: u32 = 0x0012_00A9;
const WRITE: u32 = 0x0012_0116;

fn access_of(r: Right) -> u32 {
    match r {
        Right::None => 0,
        Right::Read => READ,
        Right::Write => 0x0013_01FF,
    }
}

/// Le cartelle che questo utente vede nell'elenco.
fn visible(uid: u32) -> Vec<String> {
    shares().into_iter().filter(|s| s.right(uid) != Right::None).map(|s| s.name).collect()
}

/// Lavora sulla partizione dati, che e' la stessa per tutti gli utenti.
fn data<T>(f: impl FnOnce(&mut ExFat) -> Result<T, &'static str>) -> Result<T, u32> {
    vfs::with(|v| f(v.data.as_mut().ok_or("dati non montati")?)).map_err(|e| match e {
        "file non trovato" => NOT_FOUND,
        "cartella non trovata" | "non e' una cartella" => NO_PATH,
        "spazio su disco insufficiente" => FULL,
        "la cartella non e' vuota" => NOT_EMPTY,
        "nome non valido" | "il nome contiene caratteri non permessi" => BAD_NAME,
        e if e.starts_with("esiste gia'") => EXISTS,
        "e' una cartella" => IS_DIR,
        _ => IO_ERROR,
    })
}

/// Copia automatica del documento prima che cambi, come per i programmi del computer.
fn keep(path: &str, gone: bool) {
    let base = vfs::with(|v| v.base.clone());
    if let Some(r) = path.strip_prefix(&base) {
        if r.starts_with('/') {
            crate::guardia::keep_before(&format!("/dati{r}"), gone);
        }
    }
}

/// Dal nome chiesto al percorso sul disco. Non si esce dalla cartella condivisa.
fn clean(root: &str, name: &str) -> Result<String, u32> {
    let mut p = String::from(root);
    for x in name.split('\\').filter(|x| !x.is_empty()) {
        if x == "." || x == ".." || x.chars().any(|c| (c as u32) < 0x20 || "\"*/:<>?|".contains(c)) || x.encode_utf16().count() > 255 {
            return Err(BAD_NAME);
        }
        p.push('/');
        p.push_str(x);
    }
    if p.len() > 4000 { Err(BAD_NAME) } else { Ok(p) }
}

/// `*` e `?`, piu' le varianti che manda Windows (`<`, `>`, `"`).
fn wild(p: &str, n: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (p.chars().collect(), n.chars().collect());
    if p.is_empty() || p == ['*'] || p == ['*', '.', '*'] {
        return true;
    }
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < n.len() {
        match p.get(i) {
            Some('*' | '<') => {
                star = Some((i, j));
                i += 1;
            }
            Some(c) if matches!(c, '?' | '>') || *c == n[j] || *c == '"' && n[j] == '.' => (i, j) = (i + 1, j + 1),
            _ => match star {
                Some((a, b)) => {
                    star = Some((a, b + 1));
                    (i, j) = (a + 1, b + 1);
                }
                None => return false,
            },
        }
    }
    p[i..].iter().all(|c| matches!(c, '*' | '<' | '>' | '"'))
}

/// Una parte del messaggio indicata con posizione e lunghezza.
fn part(m: &[u8], o: usize, n: usize) -> Result<&[u8], u32> {
    if n == 0 { Ok(&[]) } else { m.get(o..o.checked_add(n).ok_or(INVALID)?).filter(|_| o >= 64).ok_or(INVALID) }
}

fn buffer(d: &[u8]) -> Vec<u8> {
    let mut b = W::new(9);
    b.u16(72).u32(d.len() as u32).raw(d);
    b.0
}

fn signature(key: &[u8; 16], m: &[u8]) -> [u8; 16] {
    let mut h = Hmac::<Sha256>::new_from_slice(key).unwrap();
    h.update(&m[..48]);
    h.update(&[0; 16]);
    h.update(&m[64..]);
    h.finalize().into_bytes()[..16].try_into().unwrap()
}

/// Da nanosecondi UTC a tempo di Windows.
fn filetime(ns: u64) -> u64 {
    ns / 100 + 116_444_736_000_000_000
}

struct Info {
    dir: bool,
    size: u64,
    room: u64,
    time: u64,
    id: u64,
}

impl Info {
    fn of(path: &str, e: &exfat::Entry) -> Info {
        // Un numero stabile per ogni percorso.
        let id = path.to_lowercase().bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3));
        let size = if e.is_dir { 0 } else { e.size };
        Info { dir: e.is_dir, size, room: size, time: filetime(crate::time::from_fat(e.modified)), id }
    }
    fn attr(&self) -> u32 {
        if self.dir { 0x10 } else { 0x20 }
    }
    fn times(&self, b: &mut W) {
        for _ in 0..4 {
            b.u64(self.time);
        }
    }
}

/// Scrive una struttura in ordine; comincia con la sua dimensione dichiarata.
pub struct W(pub Vec<u8>);
impl W {
    fn new(size: u16) -> W {
        W(size.to_le_bytes().to_vec())
    }
    pub fn u8(&mut self, v: u8) -> &mut W {
        self.0.push(v);
        self
    }
    pub fn u16(&mut self, v: u16) -> &mut W {
        self.raw(&v.to_le_bytes())
    }
    pub fn u32(&mut self, v: u32) -> &mut W {
        self.raw(&v.to_le_bytes())
    }
    pub fn u64(&mut self, v: u64) -> &mut W {
        self.raw(&v.to_le_bytes())
    }
    pub fn raw(&mut self, v: &[u8]) -> &mut W {
        self.0.extend_from_slice(v);
        self
    }
}

// ---------------- NTLM ----------------

const NTLM_OID: &[u8] = &[6, 10, 0x2B, 6, 1, 4, 1, 0x82, 0x37, 2, 2, 10];

fn der(tag: u8, d: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    match d.len() {
        n if n < 128 => v.push(n as u8),
        n if n < 256 => v.extend([0x81, n as u8]),
        n => v.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    v.extend_from_slice(d);
    v
}

/// Il messaggio NTLM dentro la busta, lungo quanto dice la busta.
fn ntlm(b: &[u8]) -> Option<&[u8]> {
    let p = b.windows(8).position(|w| w == b"NTLMSSP\0")?;
    let at = |k: usize| p.checked_sub(k).map(|i| b[i] as usize);
    let n = match (at(1), at(2), at(3), at(4)) {
        (Some(n), Some(4), ..) if n < 128 => n,
        (Some(n), Some(0x81), Some(4), _) => n,
        (Some(l), Some(h), Some(0x82), Some(4)) => h << 8 | l,
        _ => b.len() - p,
    };
    b.get(p..p + n).filter(|m| m.len() >= 16)
}

fn challenge(asked: u32) -> Vec<u8> {
    let name = wide(&computer());
    let mut info = W(Vec::new());
    for id in [2u16, 1, 4, 3] {
        info.u16(id).u16(name.len() as u16).raw(&name);
    }
    info.u16(7).u16(8).u64(filetime(crate::time::real_ns())).u32(0);
    let mut nonce = [0u8; 8];
    crate::random::fill(&mut nonce);
    let flags = asked & 0xE008_8215 | 0x0082_0205;
    let mut m = W(b"NTLMSSP\0\x02\0\0\0".to_vec());
    let (n, i) = (name.len() as u16, info.0.len() as u16);
    m.u16(n).u16(n).u32(56).u32(flags).raw(&nonce).u64(0).u16(i).u16(i).u32(56 + n as u32).raw(&[10, 0, 0, 0, 0, 0, 0, 15]).raw(&name).raw(&info.0);
    m.0
}

/// Controlla la risposta alla sfida: utente e chiave della sessione.
fn check(hello: &[u8], ch: &[u8], m: &[u8]) -> Option<(u32, [u8; 16])> {
    let field = |o: usize| m.get(u32a(m, o + 4) as usize..u32a(m, o + 4) as usize + u16a(m, o));
    let (nt, domain, user) = (field(20)?, field(28)?, unwide(field(36)?));
    // Solo NTLMv2: la risposta vecchia, di 24 byte, non si accetta.
    if nt.len() < 48 || user.is_empty() {
        return None;
    }
    let low = user.to_lowercase();
    let u = utenti::list().into_iter().find(|u| u.name.to_lowercase() == low || u.dir.to_lowercase() == low)?;
    let hash = conf(|c| c.keys.iter().find(|k| k.0 == u.uid).map(|k| k.1))?;
    let v2 = hmac_md5(&hash, &[&wide(&user.to_uppercase()), domain]);
    let proof = hmac_md5(&v2, &[&ch[24..32], &nt[16..]]);
    if proof.iter().zip(&nt[..16]).fold(0, |a, (x, y)| a | x ^ y) != 0 {
        return None;
    }
    let mut key = hmac_md5(&v2, &[&proof]);
    if u32a(m, 60) & 0x4000_0000 != 0 {
        let k: [u8; 16] = field(52)?.try_into().ok()?;
        key = rc4(&key, k);
    }
    // Se il client ha sigillato i tre messaggi, il sigillo deve tornare.
    let (mut o, mut sealed) = (44, false);
    while o + 4 <= nt.len() && u16a(nt, o) != 0 {
        if u16a(nt, o) == 6 {
            sealed = u32a(nt, o + 4) & 2 != 0;
        }
        o += 4 + u16a(nt, o + 2);
    }
    if sealed {
        let mic = m.get(72..88)?;
        if hmac_md5(&key, &[hello, ch, &m[..72], &[0; 16], &m[88..]]) != mic {
            return None;
        }
    }
    Some((u.uid, key))
}

fn rc4(key: &[u8; 16], mut d: [u8; 16]) -> [u8; 16] {
    let mut s: [u8; 256] = core::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % 16]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    for b in d.iter_mut() {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        *b ^= s[s[i as usize].wrapping_add(s[j as usize]) as usize];
    }
    d
}

/// Riga di riepilogo per il Terminale.
pub fn describe() -> String {
    let mut s = if enabled() { crate::tf!("Condivisione accesa. Dagli altri computer: \\\\{}\n", "Sharing is on. From other computers: \\\\{}\n", address()) } else { String::from(t("Condivisione spenta.\n", "Sharing is off.\n")) };
    let users = utenti::list();
    for x in shares() {
        s += &format!("  {}  /dati{}\n", x.name, x.path);
        for u in &users {
            let r = match x.right(u.uid) {
                Right::None => continue,
                Right::Read => t("legge", "reads"),
                Right::Write => t("legge e scrive", "reads and writes"),
            };
            s += &format!("    {}: {r}{}\n", u.name, if has_key(u.uid) { "" } else { t(" (manca la password di rete)", " (network password missing)") });
        }
    }
    s
}

/// L'indirizzo da scrivere sugli altri computer.
pub fn address() -> String {
    net::status().and_then(|n| n.ip).map(|i| i.address().to_string()).unwrap_or_else(|| "-".into())
}
