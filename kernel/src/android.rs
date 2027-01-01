//! Schermo e tastiera di Android: /dev/graphics/fb0 e /dev/input/event*.
//!
//! Un programma nostro ("la cornice") tiene la finestra sul desktop: fissa le misure dello schermo,
//! mostra le pagine di fb0 e scrive qui gli eventi del mouse e della tastiera.

use crate::errno::*;
use crate::fs::{self, Node};
use crate::mm::{self, get, put};
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake, proc};
use crate::smp::Bkl;
use alloc::collections::VecDeque;
use alloc::sync::{Arc, Weak};
use alloc::string::ToString;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

struct Screen {
    node: Arc<Node>,
    w: u32,
    h: u32,
    /// Utente della cornice: solo lui e Android vedono schermo e tasti.
    uid: u32,
    /// Finestra che lo mostra.
    win: u32,
}
static FB: Bkl<Option<Screen>> = Bkl::new(None);
static INPUTS: Bkl<Vec<Weak<Input>>> = Bkl::new(Vec::new());

/// Dito sullo schermo e tastiera.
pub const TOUCH: u8 = 0;
const NAMES: [&[u8]; 2] = [b"Wolmuti OS touch\0", b"Wolmuti OS keyboard\0"];

pub fn allowed() -> bool {
    proc().droid || FB.g().as_ref().is_none_or(|s| s.uid == proc().uid)
}

/// Memoria dello schermo, per chi la mappa.
pub fn screen() -> Option<Arc<Node>> {
    FB.g().as_ref().map(|s| s.node.clone())
}

/// La finestra `win` mostra lo schermo di Android.
pub fn shown(win: u32) {
    if let Some(s) = FB.g().as_mut() {
        s.win = win;
    }
}

/// Richieste su /dev/graphics/fb0.
pub fn fb_ioctl(cmd: u32, a: u64) -> Result<u64, i32> {
    // La cornice fissa le misure: larghezza nei 16 bit bassi, altezza negli alti.
    if cmd == 0x4F01 {
        if proc().droid {
            return Err(EPERM);
        }
        let (w, h) = (a as u32 & 0xFFFF, (a >> 16) as u32 & 0xFFFF);
        if !(64..=8192).contains(&w) || !(64..=8192).contains(&h) {
            return Err(EINVAL);
        }
        let node = Node::anon("/dev/graphics/fb0");
        node.truncate((w * h) as u64 * 4);
        node.i.g().uid = proc().uid;
        *FB.g() = Some(Screen { node, w, h, uid: proc().uid, win: 0 });
        // Con la finestra parte il servizio che accende Android (se c'e') e lo spegne quando si chiude.
        if fs::lookup("/opt/android-completo/.pronto").is_some() {
            let zone = crate::time::ZONES[crate::settings::SETTINGS.lock().zone].0;
            let _ = crate::launch::start(&["osu-android-servizio", &proc().uid.to_string(), crate::lingua::t("it-IT", "en-US"), zone], "/", None, None, &[], 0);
        }
        return Ok(0);
    }
    let (w, h) = FB.g().as_ref().map(|s| (s.w, s.h)).ok_or(ENODEV)?;
    match cmd {
        // Righe cambiate: prima e ultima esclusa.
        0x4F02 => {
            let (y, e) = ((a as u32 & 0xFFFF).min(h), ((a >> 16) as u32 & 0xFFFF).min(h));
            let win = FB.g().as_ref().map_or(0, |s| s.win);
            if e > y && win != 0 {
                crate::finestre::damage(win, y as i32, w as i32, (e - y) as i32);
            }
        }
        0x4600 => {
            let mut v = [0u32; 40];
            v[..7].copy_from_slice(&[w, h, w, h, 0, 0, 32]);
            // Rosso, verde, blu, trasparenza: posto e numero di bit.
            for (i, o) in [16u32, 8, 0, 24].into_iter().enumerate() {
                (v[8 + i * 3], v[9 + i * 3]) = (o, 8);
            }
            // Millimetri, a 160 punti per pollice.
            (v[22], v[23]) = (h * 254 / 1600, w * 254 / 1600);
            put(a, v)?;
        }
        0x4601 => {
            let v: [u32; 40] = get(a)?;
            // Una pagina sola: chi ne vuole due copia i pixel.
            if v[0] != w || v[1] != h || v[2] > w || v[3] > h || v[6] != 32 {
                return Err(EINVAL);
            }
        }
        0x4602 => {
            let mut b = [0u8; 80];
            b[..6].copy_from_slice(b"osu-fb");
            b[24..28].copy_from_slice(&(w * h * 4).to_le_bytes());
            b[36] = 2;
            b[48..52].copy_from_slice(&(w * 4).to_le_bytes());
            put(a, b)?;
        }
        0x4606 | 0x4611 => {}
        _ => return Err(ENOTTY),
    }
    Ok(0)
}

/// Un dispositivo aperto da Android in lettura (o dalla cornice in scrittura).
pub struct Input {
    n: u8,
    ev: Bkl<VecDeque<[u8; 24]>>,
    pub q: WaitQueue,
}

pub fn open(n: u8) -> Arc<Input> {
    let i = Arc::new(Input { n, ev: Bkl::new(VecDeque::new()), q: WaitQueue::new() });
    INPUTS.g().retain(|w| w.strong_count() > 0);
    INPUTS.g().push(Arc::downgrade(&i));
    i
}

impl Input {
    pub fn number(&self) -> u64 {
        self.n as u64
    }

    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            self.q.add(w);
        }
        4 | !self.ev.g().is_empty() as u32
    }

    pub fn read(&self, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
        if n < 24 {
            return Err(EINVAL);
        }
        loop {
            let k = (n / 24).min(self.ev.g().len());
            if k > 0 {
                let v: Vec<u8> = self.ev.g().drain(..k).flatten().collect();
                mm::copy_out(a, &v)?;
                return Ok(v.len());
            }
            if nb {
                return Err(EAGAIN);
            }
            if self.q.wait(NO_DEADLINE, || !self.ev.g().is_empty()) == Wake::Signal {
                return Err(ERESTART);
            }
        }
    }

    /// Eventi della cornice: 8 byte ciascuno (tipo, codice, valore).
    pub fn write(&self, a: u64, n: usize) -> Result<usize, i32> {
        if proc().droid {
            return Err(EPERM);
        }
        if n % 8 != 0 || n > 4096 {
            return Err(EINVAL);
        }
        let v = mm::read_vec(a, n)?;
        let ns = crate::time::mono_ns();
        let l: Vec<Arc<Input>> = INPUTS.g().iter().filter_map(|w| w.upgrade()).filter(|i| i.n == self.n && !core::ptr::eq(&**i, self)).collect();
        for i in l {
            for e in v.chunks_exact(8) {
                let mut o = [0u8; 24];
                o[..8].copy_from_slice(&(ns / 1_000_000_000).to_le_bytes());
                o[8..16].copy_from_slice(&(ns % 1_000_000_000 / 1000).to_le_bytes());
                o[16..].copy_from_slice(e);
                if i.ev.g().len() < 4096 {
                    i.ev.g().push_back(o);
                }
            }
            i.q.wake_all();
        }
        Ok(n)
    }

    pub fn ioctl(&self, cmd: u32, a: u64) -> Result<u64, i32> {
        if cmd >> 8 & 0xFF != 0x45 {
            return Err(ENOTTY);
        }
        let (nr, size) = (cmd & 0xFF, (cmd >> 16 & 0x3FFF) as usize);
        let touch = self.n == TOUCH;
        // Insieme di bit: gli intervalli sono compresi.
        let bits = |l: &[(usize, usize)]| {
            let mut b = [0u8; 96];
            for &(x, y) in l {
                (x..=y).for_each(|k| b[k / 8] |= 1 << (k % 8));
            }
            b.to_vec()
        };
        let out: Vec<u8> = match nr {
            0x01 => 0x1_0001u32.to_le_bytes().to_vec(),
            0x02 => [6u16, 0x1209, 0x0051 + self.n as u16, 1].iter().flat_map(|x| x.to_le_bytes()).collect(),
            0x06 => NAMES[self.n as usize & 1].to_vec(),
            0x07 | 0x08 => return Err(ENOENT),
            0x09 => bits(if touch { &[(1, 1)] } else { &[] }),
            0x18..=0x1B => bits(&[]),
            0x20 => bits(if touch { &[(0, 1), (3, 3)] } else { &[(0, 1)] }),
            0x21 => bits(if touch { &[(0x14A, 0x14A)] } else { &[(1, 0xF8)] }),
            0x23 => bits(if touch { &[(0x2F, 0x2F), (0x35, 0x36), (0x39, 0x39)] } else { &[] }),
            0x22 | 0x24..=0x3F => bits(&[]),
            0x40..=0x7F if touch => {
                let (w, h) = FB.g().as_ref().map(|s| (s.w, s.h)).ok_or(ENODEV)?;
                let max = match nr - 0x40 {
                    0x2F => 9,
                    0x35 => w - 1,
                    0x36 => h - 1,
                    0x39 => 65535,
                    _ => return Err(EINVAL),
                };
                [0, 0, max, 0, 0, 0].iter().flat_map(|x: &u32| x.to_le_bytes()).collect()
            }
            0x0A => alloc::vec![0; size],
            0x03 | 0x90 | 0xA0 => return Ok(0),
            _ => return Err(EINVAL),
        };
        let k = out.len().min(size);
        mm::copy_out(a, &out[..k])?;
        Ok(if (0x03..0x20).contains(&nr) { k as u64 } else { 0 })
    }
}

/// Per lo sviluppo: dove si e' fermato un programma di Android, sulla seriale.
pub const TRACE: bool = false;
pub fn trace(rip: u64, rsp: u64, addr: u64) {
    // I riferimenti nulli di Java li gestisce da se' la macchina virtuale.
    if addr < 4096 {
        return;
    }
    crate::serial_log(format_args!("[traccia] indirizzo {addr:#x}"));
    if let Some(m) = proc().mm.clone() {
        stack(&m, rip, rsp, 20);
    }
}

fn stack(m: &mm::MmRef, rip: u64, rsp: u64, most: usize) {
    let at = |x: u64| -> Option<alloc::string::String> {
        let (a, v) = m.g().vmas.range(..=x).next_back()?;
        if x >= v.end || v.prot & 4 == 0 {
            return None;
        }
        let Some((n, o)) = v.node.as_ref() else { return Some(alloc::format!("?{x:#x}")) };
        Some(alloc::format!("{}+{:#x}", n.path().rsplit('/').next().unwrap_or(""), x - a + o))
    };
    // Legge la memoria di un altro processo dalle sue tabelle, senza far entrare pagine.
    let word = |a: u64| -> Option<u64> {
        let mut t = m.g().pml4;
        for l in (0..4).rev() {
            let e = unsafe { *(crate::paging::phys_to_virt(t) as *const u64).add((a >> (12 + 9 * l)) as usize & 511) };
            if e & 1 == 0 || l > 0 && e & 0x80 != 0 {
                return None;
            }
            t = e & 0x000F_FFFF_FFFF_F000;
        }
        Some(unsafe { *(crate::paging::phys_to_virt(t + (a & 0xFF8)) as *const u64) })
    };
    let mut o = at(rip).unwrap_or_else(|| alloc::format!("{rip:#x}"));
    for t in (0..800).map_while(|i| word(rsp + i * 8)).filter_map(at).take(most) {
        o.push_str(" < ");
        o.push_str(&t);
    }
    crate::serial_log(format_args!("[traccia]   {o}"));
}

/// Tutti i thread di un processo: `echo TRACCIA pid > /dev/kmsg`.
pub fn dump(pid: u32) {
    let Some(p) = process::by_pid(pid) else { return };
    let Some(m) = p.p.g().mm.clone() else { return };
    for (n, s, r) in process::threads_of(&p) {
        crate::serial_log(format_args!("[traccia] {pid} '{n}' {s:?} chiamata {} ({:#x}, {:#x}, {:#x})", r.orig as i64, r.args()[0], r.args()[1], r.args()[2]));
        stack(&m, r.ip(), r.stack(), 14);
    }
}

/// Indirizzo, via d'uscita e nomi della rete vera, nel formato con cui Android ricorda il cavo.
fn cable() -> Option<Vec<u8>> {
    let (ip, gw, dns) = crate::net::NET.lock().as_ref().and_then(|n| Some((n.ip?, n.gateway, n.dns_servers.clone())))?;
    let mut o = Vec::from(3u32.to_be_bytes());
    let word = |o: &mut Vec<u8>, s: &str| {
        o.extend_from_slice(&(s.len() as u16).to_be_bytes());
        o.extend_from_slice(s.as_bytes());
    };
    for s in ["ipAssignment", "STATIC", "linkAddress"] {
        word(&mut o, s);
    }
    word(&mut o, &ip.address().to_string());
    o.extend_from_slice(&(ip.prefix_len() as u32).to_be_bytes());
    if let Some(g) = gw {
        word(&mut o, "gateway");
        o.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
        word(&mut o, &g.to_string());
    }
    for d in dns {
        word(&mut o, "dns");
        word(&mut o, &d.to_string());
    }
    for s in ["proxySettings", "NONE", "id", "eth0", "eos"] {
        word(&mut o, s);
    }
    Some(o)
}

/// Il suo programma dei file multimediali tiene aperto /dev/fuse e aspetta le richieste del nucleo.
/// Qui la memoria comune e' una cartella vera: riceve il saluto iniziale e poi resta in attesa.
pub struct Fuse {
    pub sent: Bkl<bool>,
    /// Quanti smontaggi c'erano gia' stati alla sua apertura.
    born: u32,
}
static FUSE_ENDS: AtomicU32 = AtomicU32::new(0);
static FUSEQ: WaitQueue = WaitQueue::new();
impl Fuse {
    pub fn new() -> Fuse {
        Fuse { sent: Bkl::new(false), born: FUSE_ENDS.load(Ordering::Relaxed) }
    }
    /// La memoria comune viene smontata: chi leggeva /dev/fuse lo viene a sapere.
    pub fn end() {
        FUSE_ENDS.fetch_add(1, Ordering::Relaxed);
        FUSEQ.wake_all();
    }
    fn ended(&self) -> bool {
        FUSE_ENDS.load(Ordering::Relaxed) != self.born
    }
    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            FUSEQ.add(w);
        }
        4 | (!*self.sent.g() || self.ended()) as u32
    }
    pub fn read(&self, a: u64, n: usize, nb: bool) -> Result<usize, i32> {
        if self.ended() {
            return Err(ENODEV);
        }
        if !core::mem::replace(self.sent.g(), true) {
            // Intestazione (56 byte in tutto, FUSE_INIT) e versione 7.31.
            let mut v = Vec::new();
            for x in [56u32, 26, 1, 0, 0, 0, 0, 0, 0, 0, 7, 31, 131_072, 0x3FFF_FFFF] {
                v.extend_from_slice(&x.to_le_bytes());
            }
            if n < v.len() {
                return Err(EINVAL);
            }
            mm::copy_out(a, &v)?;
            return Ok(v.len());
        }
        if nb {
            return Err(EAGAIN);
        }
        if FUSEQ.wait(NO_DEADLINE, || self.ended()) == Wake::Signal { Err(ERESTART) } else { Err(ENODEV) }
    }
}

/// La cartella /data/media di Android.
pub static MEDIA: Bkl<Weak<Node>> = Bkl::new(Weak::new());

/// La cartella di Dati che si vede anche dentro Android, e il nome che ha nella sua memoria comune.
/// Non sta fra i figli veri: chi cancella Android non deve portarsi via i documenti.
pub const SHARE: &str = "/dati/Android";
pub const COMMON: &str = "Wolmuti OS";
/// Il nome fino alla 1.3.1: le app che se lo ricordano la trovano ancora.
pub const COMMON_OLD: &str = "Universal OS";
static SHARED: Bkl<Weak<Node>> = Bkl::new(Weak::new());
pub fn common() -> Option<Arc<Node>> {
    if proc().droid { SHARED.g().upgrade() } else { None }
}
/// La memoria comune del primo utente di Android.
pub fn shelf() -> Option<Arc<Node>> {
    MEDIA.g().upgrade()?.lookup("0")
}
/// `n`, per chi sta dentro Android, contiene la cartella in comune?
pub fn shares(n: &Arc<Node>) -> bool {
    proc().droid && shelf().is_some_and(|s| Arc::ptr_eq(&s, n))
}
fn share() {
    let here = crate::vfs::with(|v| v.exists(SHARE) || v.mkdir(SHARE).is_ok());
    *SHARED.g() = fs::lookup(SHARE).filter(|n| here && n.is_dir()).map(|n| Arc::downgrade(&n)).unwrap_or_default();
}

/// Le cartelle dove Android monta la memoria comune: portano tutte a /data/media.
fn storage(root: Arc<Node>) {
    for d in ["mnt", "storage"] {
        fs::mkdirs_at(root.clone(), d, 0o755, 0).i.g().volatile = true;
    }
    let media = fs::mkdirs_at(root.clone(), "data/media", 0o771, 1023);
    fs::mkdirs_at(media.clone(), "0", 0o771, 1023);
    *MEDIA.g() = Arc::downgrade(&media);
    for d in ["storage", "mnt/user/0", "mnt/pass_through/0", "mnt/runtime/default", "mnt/runtime/read", "mnt/runtime/write", "mnt/runtime/full"] {
        let n = fs::mkdirs_at(root.clone(), d, 0o755, 0);
        n.alias("emulated", media.clone());
        fs::mkdirs_at(n, "self", 0o755, 0);
    }
    for d in ["mnt/secure/asec", "mnt/asec", "mnt/obb", "mnt/media_rw", "mnt/expand", "mnt/appfuse", "mnt/androidwritable/0/self"] {
        fs::mkdirs_at(root.clone(), d, 0o755, 0);
    }
    for (d, n) in [("storage/self", "primary"), ("mnt/user/0", "primary"), ("mnt", "sdcard")] {
        fs::mkdirs_at(root.clone(), d, 0o755, 0).attach(n, fs::link_node("/storage/emulated/0"));
    }
    fs::mkdirs("/dev", 0o755, 0).attach("fuse", Node::new(fs::Kind::Dev(fs::Dev::Fuse), 0o20666));
}

/// Il cavo che Android vede: staccato finche' il suo avvio non ha tolto le prove di rete verso Google.
pub static LINK: AtomicBool = AtomicBool::new(false);

/// Stato della scheda per i programmi di Android.
pub fn link_flags() -> u32 {
    if !proc().droid || LINK.load(Ordering::Relaxed) { 0x1_1043 } else { 0x1003 }
}

/// Quello che Android cerca in /sys e /proc/sys per configurare la rete.
pub fn prepare() {
    if let Some(r) = proc().root.clone() {
        storage(r);
        share();
    }
    LINK.store(false, Ordering::Relaxed);
    if let (Some(c), Some(root)) = (cable(), proc().root.clone()) {
        fs::put_file_at(root, "/data/misc/ethernet/ipconfig.txt", &c, 0o644);
    }
    let mac = alloc::format!("{}\n", crate::net::mac_str(&crate::net::mac()));
    for (n, i, m, t, a) in [("lo", 1, 65536, 772, "00:00:00:00:00:00\n"), ("eth0", 2, 1500, 1, mac.as_str())] {
        for (f, v) in [
            ("address", a.to_string()),
            ("ifindex", alloc::format!("{i}\n")),
            ("mtu", alloc::format!("{m}\n")),
            ("type", alloc::format!("{t}\n")),
            ("operstate", "up\n".to_string()),
            ("carrier", "1\n".to_string()),
        ] {
            fs::put_file(&alloc::format!("/sys/class/net/{n}/{f}"), v.as_bytes(), 0o644);
        }
    }
    let put = |p: &str, v: &str| fs::put_file(&alloc::format!("/sys/kernel/net/{p}"), v.as_bytes(), 0o666);
    put("ipv4/ip_forward", "0\n");
    put("ipv4/tcp_rmem", "4096 131072 6291456\n");
    put("ipv4/tcp_wmem", "4096 16384 4194304\n");
    for i in ["all", "default", "lo", "eth0"] {
        for k in ["disable_ipv6", "accept_ra", "accept_ra_defrtr", "accept_ra_pinfo", "accept_ra_rt_info_min_plen", "accept_ra_rt_info_max_plen", "accept_ra_rt_table", "accept_redirects", "accept_dad", "dad_transmits", "autoconf", "use_tempaddr", "use_optimistic", "optimistic_dad", "addr_gen_mode", "stable_secret", "forwarding", "proxy_ndp", "mtu"] {
            put(&alloc::format!("ipv6/conf/{i}/{k}"), "0\n");
        }
        for k in ["accept_redirects", "forwarding", "promote_secondaries", "rp_filter", "arp_ignore", "arp_notify"] {
            put(&alloc::format!("ipv4/conf/{i}/{k}"), "0\n");
        }
        for f in ["ipv4", "ipv6"] {
            for k in ["ucast_solicit", "mcast_solicit", "app_solicit", "mcast_resolicit", "retrans_time_ms", "base_reachable_time_ms", "gc_stale_time", "delay_first_probe_time"] {
                put(&alloc::format!("{f}/neigh/{i}/{k}"), "3\n");
            }
        }
    }
}
