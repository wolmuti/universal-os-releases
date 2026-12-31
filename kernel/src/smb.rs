//! Rete locale: computer e cartelle condivise (SMB 2, quello di Windows, dei NAS e di Samba).
//!
//! Tutto compare sotto /rete/<computer>/<condivisione>/... : Esplora e i programmi lo usano
//! come una cartella qualsiasi. Le richieste aspettano la risposta in modo semplice (la rete
//! locale risponde in meno di un millisecondo) con scadenze brevi.

use crate::block::BlockDev;
use crate::net::{self, TcpStream};
use crate::vfs::VEntry;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, Ordering};
use hmac::{Hmac, Mac};
use md4::{Digest, Md4};
use md5::Md5;
use sha2::Sha256;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

type R<T> = Result<T, &'static str>;

pub const NEED_LOGIN: &str = "servono nome utente e password";
const BAD_ANSWER: &str = "risposta del computer non valida";

struct Host {
    ip: Ipv4Addr,
    /// None = si prova come ospite.
    login: Option<(String, String)>,
    conn: Option<Conn>,
}

struct State {
    hosts: BTreeMap<String, Host>,
    /// Ultimo file aperto in lettura, tenuto aperto per le letture successive.
    open: Option<(String, String, u32, [u8; 16])>,
}

impl State {
    /// Il computer con questo nome, oppure con questo indirizzo.
    fn host(&mut self, name: &str) -> Option<&mut Host> {
        let n = name.to_uppercase();
        if self.hosts.contains_key(&n) {
            return self.hosts.get_mut(&n);
        }
        let ip = n.parse::<Ipv4Addr>().ok()?;
        self.hosts.values_mut().find(|h| h.ip == ip)
    }
}

/// Quello che serve per ritrovare un computer dopo un riavvio: indirizzo, nome utente e password.
pub fn known(host: &str) -> Option<(Ipv4Addr, Option<(String, String)>)> {
    without_interrupts(|| ST.lock().host(host).map(|h| (h.ip, h.login.clone())))
}

/// Rimette un computer salvato con `known`, se intanto non e' gia' stato trovato con un accesso suo.
pub fn recall(host: &str, ip: Ipv4Addr, login: Option<(String, String)>) {
    without_interrupts(|| {
        let mut st = ST.lock();
        match st.host(host) {
            Some(h) if h.login.is_none() => {
                h.conn = None;
                h.login = login;
            }
            Some(_) => {}
            None => {
                st.hosts.insert(host.to_uppercase(), Host { ip, login, conn: None });
            }
        }
    })
}

static ST: Mutex<State> = Mutex::new(State { hosts: BTreeMap::new(), open: None });
static SEARCH: AtomicBool = AtomicBool::new(false);
pub static SEARCHING: AtomicBool = AtomicBool::new(false);
static ADD: Mutex<Option<String>> = Mutex::new(None);

// ---------------- connessione ----------------

struct Conn {
    tcp: TcpStream,
    mid: u64,
    sid: u64,
    key: Option<[u8; 16]>,
    trees: BTreeMap<String, u32>,
    name: String,
}

struct Reply {
    status: u32,
    tid: u32,
    /// Messaggio intero, intestazione compresa: gli spiazzamenti SMB partono da li'.
    m: Vec<u8>,
}

pub fn u16a(b: &[u8], o: usize) -> usize {
    b.get(o..o + 2).map(|x| u16::from_le_bytes(x.try_into().unwrap()) as usize).unwrap_or(0)
}
pub fn u32a(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
pub fn u64a(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
pub fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect()
}
pub fn unwide(b: &[u8]) -> String {
    let v: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&v)
}

fn explain(status: u32) -> &'static str {
    match status {
        0xC000_0022 => "accesso negato",
        0xC000_006D | 0xC000_006A | 0xC000_0064 => "nome utente o password sbagliati",
        0xC000_006E | 0xC000_0072 | 0xC000_0234 | 0xC000_015B => "questo utente non puo' entrare in quel computer",
        0xC000_00CC => "cartella condivisa non trovata",
        0xC000_0034 | 0xC000_003A | 0xC000_000F => "file non trovato",
        0xC000_0035 => "esiste gia'",
        0xC000_0043 => "il file e' in uso da un altro programma",
        0xC000_007F => "spazio esaurito",
        0xC000_0101 => "la cartella non e' vuota",
        0xC000_0033 => "nome non valido",
        0xC000_00BA => "e' una cartella",
        _ => "il computer ha rifiutato la richiesta",
    }
}

pub fn hmac_md5(k: &[u8], parts: &[&[u8]]) -> [u8; 16] {
    let mut m = Hmac::<Md5>::new_from_slice(k).unwrap();
    parts.iter().for_each(|p| m.update(p));
    m.finalize().into_bytes().into()
}

impl Conn {
    fn send(&mut self, cmd: u16, tid: u32, body: &[u8]) -> R<Reply> {
        let mut m = vec![0u8; 68];
        m[4..8].copy_from_slice(b"\xFESMB");
        m[8] = 64;
        m[10] = if cmd == 0 { 0 } else { 1 };
        m[16..18].copy_from_slice(&cmd.to_le_bytes());
        m[18] = 64; // crediti richiesti
        m[28..36].copy_from_slice(&self.mid.to_le_bytes());
        m[40..44].copy_from_slice(&tid.to_le_bytes());
        m[44..52].copy_from_slice(&self.sid.to_le_bytes());
        m.extend_from_slice(body);
        let n = (m.len() - 4) as u32;
        m[..4].copy_from_slice(&n.to_be_bytes());
        if let Some(k) = self.key {
            m[20] |= 8;
            let mut h = Hmac::<Sha256>::new_from_slice(&k).unwrap();
            h.update(&m[4..]);
            m[52..68].copy_from_slice(&h.finalize().into_bytes()[..16]);
        }
        let id = self.mid;
        self.mid += 1;
        self.tcp.write_all(&m)?;
        loop {
            let mut h = [0u8; 4];
            self.exact(&mut h)?;
            let n = u32::from_be_bytes(h) as usize & 0xFF_FFFF;
            if !(64..=1 << 21).contains(&n) {
                return Err(BAD_ANSWER);
            }
            let mut m = vec![0u8; n];
            self.exact(&mut m)?;
            if &m[..4] != b"\xFESMB" {
                return Err(BAD_ANSWER);
            }
            let status = u32a(&m, 8);
            // Risposte in ritardo o provvisorie ("ci sto lavorando").
            if u64a(&m, 24) != id || status == 0x103 {
                continue;
            }
            if let (Some(k), true) = (self.key, m[16] & 8 != 0) {
                let sig: [u8; 16] = m[48..64].try_into().unwrap();
                m[48..64].fill(0);
                let mut h = Hmac::<Sha256>::new_from_slice(&k).unwrap();
                h.update(&m);
                if h.finalize().into_bytes()[..16] != sig {
                    return Err("firma del messaggio non valida");
                }
            }
            return Ok(Reply { status, tid: u32a(&m, 36), m });
        }
    }
    fn exact(&mut self, b: &mut [u8]) -> R<()> {
        let mut o = 0;
        while o < b.len() {
            match self.tcp.read(&mut b[o..])? {
                0 => return Err("connessione chiusa"),
                n => o += n,
            }
        }
        Ok(())
    }
    fn ok(&mut self, cmd: u16, tid: u32, body: &[u8]) -> R<Reply> {
        let r = self.send(cmd, tid, body)?;
        if r.status == 0 { Ok(r) } else { Err(explain(r.status)) }
    }

    /// Si collega e chiede il nome del computer; l'accesso si fa dopo.
    fn open(ip: Ipv4Addr) -> R<(Conn, Vec<u8>)> {
        let mut c = Conn { tcp: TcpStream::connect_fast(ip, 445, 2500)?, mid: 0, sid: 0, key: None, trees: BTreeMap::new(), name: String::new() };
        let mut b = vec![0u8; 36];
        b[0] = 36;
        b[2] = 2; // due dialetti
        b[4] = 1; // firma possibile
        crate::random::fill(&mut b[12..28]);
        b.extend_from_slice(&[0x02, 0x02, 0x10, 0x02]);
        let r = c.send(0, 0, &b)?;
        if r.status != 0 {
            return Err("il computer usa una versione di SMB non supportata");
        }
        let mut neg = b"NTLMSSP\0\x01\0\0\0".to_vec();
        neg.extend(NTLM_FLAGS.to_le_bytes());
        neg.extend([0u8; 16]);
        let r = c.setup(&neg)?;
        if r.status != 0xC000_0016 {
            return Err(explain(r.status));
        }
        c.sid = u64a(&r.m, 40);
        let at = r.m.windows(8).position(|w| w == b"NTLMSSP\0").ok_or(BAD_ANSWER)?;
        let ch = r.m[at..].to_vec();
        let info = ch.get(u32a(&ch, 44) as usize..u32a(&ch, 44) as usize + u16a(&ch, 40)).ok_or(BAD_ANSWER)?;
        let mut o = 0;
        while o + 4 <= info.len() {
            let (id, n) = (u16a(info, o), u16a(info, o + 2));
            if id == 0 {
                break;
            }
            if id == 1 {
                c.name = unwide(info.get(o + 4..o + 4 + n).unwrap_or(&[]));
            }
            o += 4 + n;
        }
        Ok((c, ch))
    }

    fn setup(&mut self, blob: &[u8]) -> R<Reply> {
        let mut b = vec![0u8; 24];
        b[0] = 25;
        b[3] = 1;
        b[12] = 88;
        b[14..16].copy_from_slice(&(blob.len() as u16).to_le_bytes());
        b.extend_from_slice(blob);
        self.send(1, 0, &b)
    }

    /// Accesso NTLMv2.
    fn login(&mut self, ch: &[u8], user: &str, pass: &str) -> R<()> {
        let (domain, user) = user.split_once('\\').unwrap_or(("", user));
        let nt: [u8; 16] = Md4::digest(wide(pass)).into();
        let v2 = hmac_md5(&nt, &[&wide(&user.to_uppercase()), &wide(domain)]);
        let srv = ch.get(24..32).ok_or(BAD_ANSWER)?;
        let io = u32a(ch, 44) as usize;
        let info = ch.get(io..io + u16a(ch, 40)).ok_or(BAD_ANSWER)?;
        // L'ora del server, se la manda; altrimenti la nostra.
        let mut time = (crate::time::real_ns() / 100 + 116_444_736_000_000_000).to_le_bytes();
        let mut o = 0;
        while o + 4 <= info.len() && u16a(info, o) != 0 {
            if u16a(info, o) == 7 {
                time.copy_from_slice(info.get(o + 4..o + 12).ok_or(BAD_ANSWER)?);
            }
            o += 4 + u16a(info, o + 2);
        }
        let mut nonce = [0u8; 8];
        crate::random::fill(&mut nonce);
        let mut blob = vec![1u8, 1, 0, 0, 0, 0, 0, 0];
        blob.extend(time);
        blob.extend(nonce);
        blob.extend([0; 4]);
        blob.extend_from_slice(info);
        blob.extend([0; 4]);
        let proof = hmac_md5(&v2, &[srv, &blob]);
        let key = hmac_md5(&v2, &[&proof]);
        let mut ntr = proof.to_vec();
        ntr.extend(&blob);
        let lm = [&hmac_md5(&v2, &[srv, &nonce])[..], &nonce[..]].concat();
        let (d, u, w) = (wide(domain), wide(user), wide("UNIVERSALE"));
        let mut msg = b"NTLMSSP\0\x03\0\0\0".to_vec();
        let mut off = 64u32;
        let mut tail = Vec::new();
        for f in [&lm, &ntr, &d, &u, &w, &Vec::new()] {
            msg.extend((f.len() as u16).to_le_bytes());
            msg.extend((f.len() as u16).to_le_bytes());
            msg.extend(off.to_le_bytes());
            tail.extend_from_slice(f);
            off += f.len() as u32;
        }
        msg.extend((NTLM_FLAGS & (u32a(ch, 20) | 0x0200_0000)).to_le_bytes());
        msg.extend(tail);
        let r = self.setup(&msg)?;
        if r.status != 0 {
            return Err(explain(r.status));
        }
        // Ospite o anonimo: niente firma. Altrimenti si firma sempre.
        if u16a(&r.m, 66) & 3 == 0 {
            self.key = Some(key);
        }
        Ok(())
    }

    fn tree(&mut self, share: &str) -> R<u32> {
        let k = share.to_lowercase();
        if let Some(t) = self.trees.get(&k) {
            return Ok(*t);
        }
        let p = wide(&format!("\\\\{}\\{share}", self.name));
        let mut b = vec![0u8; 8];
        b[0] = 9;
        b[4] = 72;
        b[6..8].copy_from_slice(&(p.len() as u16).to_le_bytes());
        b.extend(p);
        let r = self.ok(3, 0, &b)?;
        self.trees.insert(k, r.tid);
        Ok(r.tid)
    }

    /// Apre o crea: `disp` 1 = apri, 2 = crea, 5 = crea o svuota. Restituisce (id, dimensione).
    fn create(&mut self, tid: u32, path: &str, access: u32, disp: u32, opts: u32) -> R<([u8; 16], u64)> {
        let p = wide(&path.replace('/', "\\"));
        let mut b = vec![0u8; 56];
        b[0] = 57;
        b[4] = 2;
        b[24..28].copy_from_slice(&access.to_le_bytes());
        b[32..36].copy_from_slice(&7u32.to_le_bytes());
        b[36..40].copy_from_slice(&disp.to_le_bytes());
        b[40..44].copy_from_slice(&opts.to_le_bytes());
        b[44] = 120;
        b[46..48].copy_from_slice(&(p.len() as u16).to_le_bytes());
        b.extend(p);
        b.push(0);
        let r = self.ok(5, tid, &b)?;
        Ok((r.m.get(128..144).ok_or(BAD_ANSWER)?.try_into().unwrap(), u64a(&r.m, 112)))
    }
    fn close(&mut self, tid: u32, id: &[u8; 16]) -> R<()> {
        let mut b = vec![0u8; 8];
        b[0] = 24;
        b.extend(id);
        self.ok(6, tid, &b).map(|_| ())
    }
    fn read(&mut self, tid: u32, id: &[u8; 16], off: u64, n: usize) -> R<Vec<u8>> {
        let mut b = vec![0u8; 49];
        b[0] = 49;
        b[2] = 80;
        b[4..8].copy_from_slice(&(n as u32).to_le_bytes());
        b[8..16].copy_from_slice(&off.to_le_bytes());
        b[16..32].copy_from_slice(id);
        let r = self.send(8, tid, &b)?;
        match r.status {
            0 | 0x8000_0005 => {}
            0xC000_0011 => return Ok(Vec::new()),
            s => return Err(explain(s)),
        }
        let (o, l) = (r.m[66] as usize, u32a(&r.m, 68) as usize);
        Ok(r.m.get(o..o + l).ok_or(BAD_ANSWER)?.to_vec())
    }
    fn write(&mut self, tid: u32, id: &[u8; 16], off: u64, d: &[u8]) -> R<usize> {
        let mut b = vec![0u8; 48];
        b[0] = 49;
        b[2] = 112;
        b[4..8].copy_from_slice(&(d.len() as u32).to_le_bytes());
        b[8..16].copy_from_slice(&off.to_le_bytes());
        b[16..32].copy_from_slice(id);
        b.extend_from_slice(d);
        let r = self.ok(9, tid, &b)?;
        Ok(u32a(&r.m, 68) as usize)
    }

    fn list(&mut self, tid: u32, path: &str) -> R<Vec<VEntry>> {
        let (id, _) = self.create(tid, path, 0x0010_0081, 1, 1)?;
        let mut out = Vec::new();
        let r = loop {
            let mut b = vec![0u8; 32];
            b[0] = 33;
            b[2] = 1;
            b[8..24].copy_from_slice(&id);
            b[24] = 96;
            b[26] = 2;
            b[28..32].copy_from_slice(&65536u32.to_le_bytes());
            b.extend(wide("*"));
            let r = match self.send(14, tid, &b) {
                Ok(r) => r,
                Err(e) => break Err(e),
            };
            if r.status == 0x8000_0006 {
                break Ok(());
            }
            if r.status != 0 {
                break Err(explain(r.status));
            }
            let (o, l) = (u16a(&r.m, 66), u32a(&r.m, 68) as usize);
            let Some(mut d) = r.m.get(o..o + l) else { break Err(BAD_ANSWER) };
            while d.len() >= 64 {
                let attr = u32a(d, 56);
                let name = unwide(d.get(64..64 + u32a(d, 60) as usize).unwrap_or(&[]));
                if name != "." && name != ".." && !name.is_empty() && attr & 6 != 6 {
                    let t = (u64a(d, 24) / 10_000_000).saturating_sub(11_644_473_600);
                    out.push(VEntry { name, is_dir: attr & 0x10 != 0, size: u64a(d, 40), perm: None, owner: None, modified: crate::time::local(t).to_fat() });
                }
                match u32a(d, 0) as usize {
                    n if n >= 64 && n < d.len() => d = &d[n..],
                    _ => break,
                }
            }
        };
        let _ = self.close(tid, &id);
        r.map(|_| out)
    }

    /// Elenco delle cartelle condivise, chiesto al servizio "srvsvc".
    fn shares(&mut self) -> R<Vec<String>> {
        let tid = self.tree("IPC$")?;
        let (id, _) = self.create(tid, "srvsvc", 0x0012_019F, 1, 0)?;
        let r = (|| {
            let mut bind = vec![5u8, 0, 11, 3, 16, 0, 0, 0, 72, 0, 0, 0, 1, 0, 0, 0, 0xB8, 0x10, 0xB8, 0x10, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0];
            bind.extend([0xC8, 0x4F, 0x32, 0x4B, 0x70, 0x16, 0xD3, 0x01, 0x12, 0x78, 0x5A, 0x47, 0xBF, 0x6E, 0xE1, 0x88, 3, 0, 0, 0]);
            bind.extend([0x04, 0x5D, 0x88, 0x8A, 0xEB, 0x1C, 0xC9, 0x11, 0x9F, 0xE8, 0x08, 0x00, 0x2B, 0x10, 0x48, 0x60, 2, 0, 0, 0]);
            self.write(tid, &id, 0, &bind)?;
            let a = self.read(tid, &id, 0, 4280)?;
            if a.get(2) != Some(&12) {
                return Err(BAD_ANSWER);
            }
            let name: Vec<u16> = format!("\\\\{}\0", self.name).encode_utf16().collect();
            let mut s: Vec<u8> = Vec::new();
            let n = |v: u32, s: &mut Vec<u8>| s.extend(v.to_le_bytes());
            n(0x20000, &mut s);
            n(name.len() as u32, &mut s);
            n(0, &mut s);
            n(name.len() as u32, &mut s);
            s.extend(name.iter().flat_map(|c| c.to_le_bytes()));
            while s.len() % 4 != 0 {
                s.push(0);
            }
            for v in [1, 1, 0x20004, 0, 0, u32::MAX, 0x20008, 0] {
                n(v, &mut s);
            }
            let mut q = vec![5u8, 0, 0, 3, 16, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0];
            n(s.len() as u32, &mut q);
            q.extend([0, 0, 15, 0]);
            q.extend(s);
            let l = q.len() as u16;
            q[8..10].copy_from_slice(&l.to_le_bytes());
            self.write(tid, &id, 0, &q)?;
            // La risposta puo' arrivare in piu' frammenti.
            let mut d: Vec<u8> = Vec::new();
            loop {
                let mut f = self.read(tid, &id, 0, 65000)?;
                if f.len() < 24 || f[2] != 2 {
                    return Err("elenco delle condivisioni non disponibile");
                }
                let want = u16a(&f, 8);
                while f.len() < want {
                    let more = self.read(tid, &id, 0, 65000)?;
                    if more.is_empty() {
                        return Err(BAD_ANSWER);
                    }
                    f.extend(more);
                }
                d.extend_from_slice(&f[24..want]);
                if f[3] & 2 != 0 {
                    break;
                }
            }
            let count = u32a(&d, 12) as usize;
            let mut o = 24 + count * 12;
            let mut text = || -> Option<String> {
                let n = u32a(&d, o + 8) as usize;
                let s = unwide(d.get(o + 12..o + 12 + n * 2)?);
                o = (o + 12 + n * 2 + 3) & !3;
                Some(s.trim_end_matches('\0').to_string())
            };
            let mut out = Vec::new();
            for i in 0..count.min(1000) {
                let e = 24 + i * 12;
                let kind = u32a(&d, e + 4);
                let Some(name) = text() else { break };
                if u32a(&d, e + 8) != 0 {
                    text();
                }
                if kind == 0 {
                    out.push(name);
                }
            }
            Ok(out)
        })();
        let _ = self.close(tid, &id);
        r
    }
}

/// Unicode, NTLM, sicurezza estesa, informazioni sul server, 128 e 56 bit, firma.
const NTLM_FLAGS: u32 = 0x1 | 0x4 | 0x10 | 0x200 | 0x8000 | 0x8_0000 | 0x80_0000 | 0x2000_0000 | 0x8000_0000;

// ---------------- computer ----------------

fn connect(h: &mut Host) -> R<()> {
    if h.conn.is_some() {
        return Ok(());
    }
    let try_as = |user: &str, pass: &str| -> R<Conn> {
        let (mut c, ch) = Conn::open(h.ip)?;
        c.login(&ch, user, pass)?;
        Ok(c)
    };
    h.conn = Some(match &h.login {
        Some((u, p)) => try_as(u, p)?,
        None => match try_as("guest", "") {
            Ok(c) => c,
            Err(e) if e.contains("risponde") || e.contains("rifiutata") || e.contains("SMB") => return Err(e),
            Err(_) => return Err(NEED_LOGIN),
        },
    });
    Ok(())
}

/// Esegue `f` con il computer collegato; se la connessione era caduta riprova una volta.
fn with<T>(host: &str, mut f: impl FnMut(&mut Conn) -> R<T>) -> R<T> {
    let mut st = ST.lock();
    let h = st.host(host).ok_or("computer non trovato")?;
    for again in [true, false] {
        let old = h.conn.is_some();
        connect(h)?;
        match f(h.conn.as_mut().unwrap()) {
            Err(e) if e.contains("connessione") || e.contains("scaduto") || e.contains("errore di") => {
                h.conn = None;
                if !old || !again {
                    return Err(e);
                }
            }
            Err("accesso negato") if h.login.is_none() => return Err(NEED_LOGIN),
            r => return r,
        }
    }
    Err("connessione caduta")
}

/// "/pc/cartella/a/b" -> ("pc", "cartella", "a/b")
fn split(p: &str) -> (&str, &str, &str) {
    let p = p.trim_matches('/');
    let (h, r) = p.split_once('/').unwrap_or((p, ""));
    let (s, r) = r.split_once('/').unwrap_or((r, ""));
    (h, s, r)
}
fn parts(p: &str) -> R<(&str, &str, &str)> {
    let x = split(p);
    if x.1.is_empty() || x.2.is_empty() { Err("qui non si puo' creare o cambiare niente") } else { Ok(x) }
}
fn folder(name: String) -> VEntry {
    VEntry { name, is_dir: true, size: 0, perm: None, owner: None, modified: 0 }
}

pub fn list(p: &str) -> R<Vec<VEntry>> {
    let (h, s, r) = split(p);
    if h.is_empty() {
        return Ok(ST.lock().hosts.keys().map(|k| folder(k.clone())).collect());
    }
    if s.is_empty() {
        let v = with(h, |c| c.shares())?;
        return Ok(v.into_iter().map(folder).collect());
    }
    with(h, |c| {
        let t = c.tree(s)?;
        c.list(t, r)
    })
}

pub fn read(p: &str) -> R<Vec<u8>> {
    let (h, s, r) = parts(p)?;
    with(h, |c| {
        let t = c.tree(s)?;
        let (id, size) = c.create(t, r, 0x0012_0089, 1, 0x40)?;
        let mut out = Vec::new();
        let e = loop {
            if out.len() as u64 >= size {
                break Ok(());
            }
            match c.read(t, &id, out.len() as u64, 65536) {
                Ok(d) if d.is_empty() => break Ok(()),
                Ok(d) => out.extend(d),
                Err(e) => break Err(e),
            }
        };
        let _ = c.close(t, &id);
        e.map(|_| out)
    })
}

/// Chiude il file tenuto aperto in lettura, prima di cambiarlo.
fn release() {
    let o = ST.lock().open.take();
    if let Some((h, _, t, id)) = o {
        let _ = with(&h, |c| c.close(t, &id));
    }
}

pub fn write(p: &str, d: &[u8]) -> R<()> {
    let (h, s, r) = parts(p)?;
    release();
    with(h, |c| {
        let t = c.tree(s)?;
        let (id, _) = c.create(t, r, 0x0012_0116, 5, 0x40)?;
        let mut o = 0;
        let mut e = Ok(());
        while o < d.len() {
            match c.write(t, &id, o as u64, &d[o..(o + 65536).min(d.len())]) {
                Ok(0) => e = Err("scrittura non riuscita"),
                Ok(n) => o += n,
                Err(x) => e = Err(x),
            }
            if e.is_err() {
                break;
            }
        }
        let _ = c.close(t, &id);
        e
    })
}

pub fn mkdir(p: &str) -> R<()> {
    let (h, s, r) = parts(p)?;
    with(h, |c| {
        let t = c.tree(s)?;
        let (id, _) = c.create(t, r, 0x0012_0089, 2, 1)?;
        c.close(t, &id)
    })
}

pub fn remove(p: &str) -> R<()> {
    let (h, s, r) = parts(p)?;
    release();
    with(h, |c| {
        let t = c.tree(s)?;
        let (id, _) = c.create(t, r, 0x0011_0080, 1, 0)?;
        // FileDispositionInformation: cancella alla chiusura (dice subito se la cartella e' piena).
        let e = c.set_info(t, &id, 13, &[1]);
        let _ = c.close(t, &id);
        e
    })
}

pub fn rename(p: &str, name: &str) -> R<()> {
    let (h, s, r) = parts(p)?;
    release();
    let to = match r.rsplit_once('/') {
        Some((d, _)) => format!("{d}/{name}"),
        None => name.to_string(),
    };
    with(h, |c| {
        let t = c.tree(s)?;
        let (id, _) = c.create(t, r, 0x0011_0080, 1, 0)?;
        let n = wide(&to.replace('/', "\\"));
        let mut b = vec![0u8; 20];
        b[16..20].copy_from_slice(&(n.len() as u32).to_le_bytes());
        b.extend(n);
        let e = c.set_info(t, &id, 10, &b);
        let _ = c.close(t, &id);
        e
    })
}

impl Conn {
    fn set_info(&mut self, tid: u32, id: &[u8; 16], class: u8, d: &[u8]) -> R<()> {
        let mut b = vec![0u8; 32];
        b[0] = 33;
        b[2] = 1;
        b[3] = class;
        b[4..8].copy_from_slice(&(d.len() as u32).to_le_bytes());
        b[8] = 96;
        b[16..32].copy_from_slice(id);
        b.extend_from_slice(d);
        self.ok(17, tid, &b).map(|_| ())
    }
}

/// Un file remoto letto a pezzi: serve ai programmi (un film si guarda senza copiarlo).
pub struct Remote {
    path: String,
    size: u64,
}

pub fn open(p: &str) -> R<(u64, Arc<dyn BlockDev>)> {
    let (h, s, r) = parts(p)?;
    release();
    let (t, id, size) = with(h, |c| {
        let t = c.tree(s)?;
        c.create(t, r, 0x0012_0089, 1, 0x40).map(|x| (t, x.0, x.1))
    })?;
    ST.lock().open = Some((h.to_string(), p.to_string(), t, id));
    Ok((size, Arc::new(Remote { path: p.to_string(), size })))
}

impl BlockDev for Remote {
    fn sectors(&self) -> u64 {
        self.size.div_ceil(512)
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        let (h, _, _) = split(&self.path);
        let mut o = 0;
        let mut retry = false;
        while o < buf.len() {
            let at = lba * 512 + o as u64;
            if at >= self.size {
                buf[o..].fill(0);
                break;
            }
            let cur = ST.lock().open.as_ref().filter(|x| x.1 == self.path).map(|x| (x.2, x.3));
            let Some((t, id)) = cur else {
                open(&self.path)?;
                continue;
            };
            let n = (buf.len() - o).min(65536);
            match with(h, |c| c.read(t, &id, at, n)) {
                Ok(d) if !d.is_empty() => {
                    buf[o..o + d.len()].copy_from_slice(&d);
                    o += d.len();
                    retry = false;
                }
                Ok(_) => {
                    buf[o..].fill(0);
                    break;
                }
                Err(e) => {
                    ST.lock().open = None;
                    if retry {
                        return Err(e);
                    }
                    retry = true;
                }
            }
        }
        Ok(())
    }
    fn write(&self, _lba: u64, _buf: &[u8]) -> R<()> {
        Err("sola lettura")
    }
}

// ---------------- ricerca e accesso ----------------

/// Nome utente e password per un computer (restano in memoria fino allo spegnimento).
pub fn login(host: &str, user: &str, pass: &str) -> R<()> {
    without_interrupts(|| login_now(host, user, pass))
}

fn login_now(host: &str, user: &str, pass: &str) -> R<()> {
    {
        let mut st = ST.lock();
        let h = st.host(host).ok_or("computer non trovato")?;
        h.conn = None;
        h.login = Some((user.to_string(), pass.to_string()));
    }
    let r = with(host, |c| c.tree("IPC$").map(|_| ()));
    if r.is_err() {
        if let Some(h) = ST.lock().host(host) {
            h.login = None;
        }
    }
    r
}

/// Dimentica nomi, password e connessioni: l'utente e' uscito.
pub fn forget() {
    without_interrupts(|| {
        let mut st = ST.lock();
        st.open = None;
        for h in st.hosts.values_mut() {
            h.conn = None;
            h.login = None;
        }
    });
}

pub fn search() {
    SEARCH.store(true, Ordering::Release);
}
pub fn add(host: &str) {
    *ADD.lock() = Some(host.to_string());
}

pub fn add_now(h: &str) -> R<String> {
    let ip = net::resolve(h)?;
    found(ip, if h.parse::<Ipv4Addr>().is_ok() { None } else { Some(h) })
}

/// Registra un computer che risponde sulla porta delle condivisioni.
fn found(ip: Ipv4Addr, name: Option<&str>) -> R<String> {
    let (c, _) = Conn::open(ip)?;
    let name = name.map(|n| n.to_uppercase()).unwrap_or_else(|| if c.name.is_empty() { ip.to_string() } else { c.name.to_uppercase() });
    without_interrupts(|| {
    let mut st = ST.lock();
    if !st.hosts.get(&name).map(|h| h.ip == ip).unwrap_or(false) {
        st.hosts.insert(name.clone(), Host { ip, login: None, conn: None });
    }
    });
    Ok(name)
}

/// Dal ciclo principale: cerca i computer quando Esplora lo chiede.
pub fn tick() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let host = ADD.lock().take();
    if let Some(h) = host {
        crate::gui::network_changed(match add_now(&h) {
            Ok(n) => crate::tf!("Trovato {n}.", "Found {n}."),
            Err(e) => format!("{h}: {e}"),
        });
    }
    if SEARCH.swap(false, Ordering::AcqRel) {
        SEARCHING.store(true, Ordering::Release);
        crate::gui::network_changed(String::from(crate::lingua::t("Cerco i computer della rete...", "Looking for computers on the network...")));
        let msg = match net::neighbours(900) {
            Err(e) => String::from(e),
            Ok(ips) => {
                let mut n = 0;
                for ip in ips {
                    crate::gui::poll();
                    if net::port_open(ip, 445) && found(ip, None).is_ok() {
                        n += 1;
                        crate::gui::network_changed(crate::tf!("Cerco... trovati {n}", "Searching... found {n}"));
                    }
                }
                match n {
                    0 => String::from(crate::lingua::t("Nessun computer condivide cartelle in questa rete. Con la VM in NAT usa Aggiungi, oppure scegli la rete Bridge.", "No computer shares folders on this network. With the VM in NAT use Add, or choose the Bridged network.")),
                    n => crate::tf!("{n} computer trovati.", "{n} computers found."),
                }
            }
        };
        SEARCHING.store(false, Ordering::Release);
        crate::gui::network_changed(msg);
    }
    BUSY.store(false, Ordering::Release);
}
