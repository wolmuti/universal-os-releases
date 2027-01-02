//! Scambio di file con il telefono sulla rete di casa, senza cavo e senza account.
//!
//! Finche' la finestra «Telefono» e' aperta il computer risponde, solo a chi sta sulla stessa rete, a un
//! indirizzo con dentro una parola inventata ogni volta: il telefono lo apre inquadrando il codice QR.
//! Dalla pagina si mandano file al computer (finiscono in /dati/Telefono) e si scaricano quelli della stessa
//! cartella. Le pagine viaggiano in chiaro (HTTP): la rete dev'essere la propria.

use crate::block::BlockDev;
use crate::interrupts;
use crate::lingua::t;
use crate::net;
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, Ordering};
use smoltcp::iface::SocketHandle;
use smoltcp::socket::tcp;
use smoltcp::wire::IpAddress;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub const PORT: u16 = 8808;
pub const FOLDER: &str = "/dati/Telefono";
const MAX_CONN: usize = 6;
const CHUNK: usize = 64 << 10;

enum Phase {
    Head,
    /// Un file in arrivo: dove va, quanti byte in tutto e quanti gia' scritti.
    Up { dev: Option<(Arc<dyn BlockDev>, Vec<(u64, u64)>)>, path: String, name: String, size: u64, got: u64 },
    /// Un file in partenza.
    Down { dev: Arc<dyn BlockDev>, size: u64, at: u64 },
    /// Manda quello che resta e chiude.
    Tail,
}

struct Conn {
    h: SocketHandle,
    inp: Vec<u8>,
    out: Vec<u8>,
    phase: Phase,
    since: u64,
    dead: bool,
}

/// Un passaggio finito: nome, byte, vero = arrivato dal telefono.
#[derive(Clone)]
pub struct Done {
    pub name: String,
    pub size: u64,
    pub arrived: bool,
}

struct Server {
    on: bool,
    token: String,
    listen: Vec<SocketHandle>,
    conns: Vec<Conn>,
    log: Vec<Done>,
    fresh: bool,
}

static SERVER: Mutex<Server> = Mutex::new(Server { on: false, token: String::new(), listen: Vec::new(), conns: Vec::new(), log: Vec::new(), fresh: false });
static ON: AtomicBool = AtomicBool::new(false);

fn srv<T>(f: impl FnOnce(&mut Server) -> T) -> T {
    without_interrupts(|| f(&mut SERVER.lock()))
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// L'indirizzo da aprire sul telefono, se c'e' la rete.
pub fn address() -> Option<String> {
    let ip = net::with(|n| n.ip.map(|c| c.address())).flatten()?;
    Some(srv(|s| format!("http://{ip}:{PORT}/{}/", s.token)))
}

pub fn log() -> Vec<Done> {
    srv(|s| s.log.clone())
}

pub fn start() {
    const SET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut b = [0u8; 10];
    crate::random::fill(&mut b);
    let token: String = b.iter().map(|x| SET[*x as usize % SET.len()] as char).collect();
    let _ = vfs::with(|v| v.mkdir(FOLDER));
    srv(|s| {
        if !s.on {
            (s.on, s.token) = (true, token);
            s.log.clear();
        }
    });
    ON.store(true, Ordering::Relaxed);
    crate::muro::set_phone(true);
}

pub fn stop() {
    ON.store(false, Ordering::Relaxed);
    crate::muro::set_phone(false);
    srv(|s| s.on = false);
}

// ---------------- pagine ----------------

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Per gli indirizzi: tutto cio' che non e' lettera, cifra o punto diventa %XX.
fn quote(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| core::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                o.push(v);
                i += 3;
            }
            (c, _) => {
                o.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

/// Un nome che puo' stare nella cartella: niente percorsi, niente segni vietati, non troppo lungo.
fn clean(name: &str) -> String {
    let n: String = name.rsplit(['/', '\\']).next().unwrap_or("").chars().map(|c| if c < ' ' || "\"*:<>?|".contains(c) { '_' } else { c }).collect();
    let n = n.trim().trim_start_matches('.');
    let mut n: String = n.chars().take(120).collect();
    if n.is_empty() {
        n = String::from("file");
    }
    n
}

fn size_text(n: u64) -> String {
    crate::gui::human(n)
}

fn page(token: &str) -> String {
    let mut list = String::new();
    let mut files = vfs::with(|v| v.list(FOLDER)).unwrap_or_default();
    files.retain(|e| !e.is_dir);
    files.sort_by(|a, b| b.modified.cmp(&a.modified));
    for e in files.iter().take(200) {
        list.push_str(&format!("<a class=f href=\"/{token}/f/{}\" download><b>{}</b><span>{}</span></a>", quote(&e.name), esc(&e.name), size_text(e.size)));
    }
    if list.is_empty() {
        list = format!("<p class=n>{}</p>", t("Nella cartella Telefono del computer non c'è ancora niente.", "There is nothing yet in the Telefono folder of the computer."));
    }
    format!(
        "<!doctype html><html><head><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><title>Wolmuti OS</title><style>\
body{{font:17px system-ui,sans-serif;margin:0;background:#0f1729;color:#e8eefc}}main{{max-width:560px;margin:auto;padding:20px}}h1{{font-size:22px}}h2{{font-size:17px;margin-top:28px;color:#8fc4ff}}\
label.b{{display:block;background:#2f7fe0;color:#fff;text-align:center;padding:16px;border-radius:12px;font-weight:600}}input[type=file]{{display:none}}\
.f{{display:flex;justify-content:space-between;gap:12px;padding:14px;margin:8px 0;background:#18233d;border-radius:10px;color:#e8eefc;text-decoration:none;word-break:break-all}}.f span{{color:#9fb0cf;white-space:nowrap}}\
.n{{color:#9fb0cf}}#s div{{padding:8px 0;border-bottom:1px solid #22304f}}</style></head><body><main><h1>Wolmuti OS</h1>\
<label class=b>{send}<input type=file id=p multiple></label><div id=s></div><h2>{on_pc}</h2>{list}<p class=n>{note}</p></main><script>\
var p=document.getElementById('p'),s=document.getElementById('s');p.onchange=async function(){{for(var f of p.files){{var d=document.createElement('div');d.textContent=f.name+' …';s.appendChild(d);\
try{{var r=await fetch('/{token}/u/'+encodeURIComponent(f.name),{{method:'PUT',body:f}});d.textContent=f.name+(r.ok?' ✓':' ✗ '+await r.text())}}catch(e){{d.textContent=f.name+' ✗'}}}}p.value='';setTimeout(function(){{location.reload()}},1500)}};</script></body></html>",
        send = t("Manda file al computer", "Send files to the computer"),
        on_pc = t("Sul computer, da scaricare", "On the computer, to download"),
        note = t("Funziona finché sul computer resta aperta la finestra «Telefono».", "It works while the “Phone” window stays open on the computer."),
    )
}

fn reply(out: &mut Vec<u8>, status: &str, kind: &str, body: &[u8]) {
    out.extend_from_slice(format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
    out.extend_from_slice(body);
}

impl Server {
    /// Legge la richiesta in testa a `inp` e prepara la risposta.
    fn request(&mut self, i: usize) {
        let c = &mut self.conns[i];
        let Some(end) = c.inp.windows(4).position(|w| w == b"\r\n\r\n") else {
            if c.inp.len() > 16 << 10 {
                c.dead = true;
            }
            return;
        };
        let head = String::from_utf8_lossy(&c.inp[..end]).into_owned();
        c.inp.drain(..end + 4);
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or("").split(' ');
        let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
        let length = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<u64>().ok());
        let path = path.split('?').next().unwrap_or("");
        // Senza la parola giusta non si risponde niente di utile.
        let Some(rest) = path.strip_prefix('/').and_then(|p| p.strip_prefix(self.token.as_str())) else {
            reply(&mut c.out, "404 Not Found", "text/plain", b"");
            c.phase = Phase::Tail;
            return;
        };
        match (method, rest) {
            ("GET", "" | "/") => {
                let body = page(&self.token);
                reply(&mut c.out, "200 OK", "text/html; charset=utf-8", body.as_bytes());
                c.phase = Phase::Tail;
            }
            ("GET", r) if r.starts_with("/f/") => {
                let name = clean(&unquote(&r[3..]));
                match vfs::with(|v| v.open_extents(&format!("{FOLDER}/{name}"))) {
                    Ok((size, dev)) => {
                        c.out.extend_from_slice(format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n", quote(&name)).as_bytes());
                        self.log.push(Done { name, size, arrived: false });
                        self.fresh = true;
                        c.phase = Phase::Down { dev, size, at: 0 };
                    }
                    Err(_) => {
                        reply(&mut c.out, "404 Not Found", "text/plain", b"");
                        c.phase = Phase::Tail;
                    }
                }
            }
            ("PUT", r) if r.starts_with("/u/") => {
                let Some(size) = length else {
                    reply(&mut c.out, "411 Length Required", "text/plain", b"");
                    c.phase = Phase::Tail;
                    return;
                };
                // Un nome gia' preso non si sovrascrive: "foto (2).jpg".
                let name = clean(&unquote(&r[3..]));
                let taken: Vec<String> = vfs::with(|v| v.list(FOLDER)).unwrap_or_default().into_iter().map(|e| e.name.to_lowercase()).collect();
                let (stem, ext) = match name.rfind('.') {
                    Some(k) if k > 0 => (&name[..k], &name[k..]),
                    _ => (name.as_str(), ""),
                };
                let name = (1..1000).map(|k| if k == 1 { name.clone() } else { format!("{stem} ({k}){ext}") }).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or(name.clone());
                let path = format!("{FOLDER}/{name}");
                let dev = if size == 0 { vfs::with(|v| v.write(&path, &[])).map(|_| None) } else { vfs::with(|v| v.reserve(&path, size)).and_then(|r| r.ok_or("destinazione non adatta")).map(Some) };
                match dev {
                    Ok(dev) => c.phase = Phase::Up { dev, path, name, size, got: 0 },
                    Err(e) => {
                        reply(&mut c.out, "507 Insufficient Storage", "text/plain; charset=utf-8", crate::lingua::err(e).as_bytes());
                        c.phase = Phase::Tail;
                    }
                }
            }
            _ => {
                reply(&mut c.out, "404 Not Found", "text/plain", b"");
                c.phase = Phase::Tail;
            }
        }
    }

    /// Scrive sul disco i byte arrivati, a pezzi interi di settore; l'ultimo pezzo si completa con zeri.
    fn upload(&mut self, i: usize) {
        let c = &mut self.conns[i];
        let Phase::Up { dev, path, name, size, got } = &mut c.phase else { return };
        let left = *size - *got;
        let mut n = (c.inp.len() as u64).min(left) as usize;
        if (n as u64) < left {
            n &= !511;
        }
        if n > 0 {
            if let Some((d, runs)) = dev {
                let mut piece = c.inp[..n].to_vec();
                piece.resize(n.div_ceil(512) * 512, 0);
                if crate::copia::put(d.as_ref(), runs, *got / 512, &piece).is_err() {
                    let _ = vfs::with(|v| v.remove(path));
                    reply(&mut c.out, "500 Internal Server Error", "text/plain", b"");
                    c.phase = Phase::Tail;
                    return;
                }
            }
            c.inp.drain(..n);
            *got += n as u64;
        }
        if *got == *size {
            self.log.push(Done { name: name.clone(), size: *size, arrived: true });
            self.fresh = true;
            reply(&mut c.out, "200 OK", "text/plain", b"ok");
            c.phase = Phase::Tail;
        }
    }
}

/// Dal ciclo principale.
pub fn tick() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if !on() && !srv(|s| !s.conns.is_empty() || !s.listen.is_empty()) {
        return;
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let fresh = srv(turn);
    BUSY.store(false, Ordering::Release);
    if fresh {
        crate::gui::phone_changed();
    }
}

fn turn(s: &mut Server) -> bool {
    let now = interrupts::uptime_ms();
    if !s.on {
        for h in core::mem::take(&mut s.listen).into_iter().chain(core::mem::take(&mut s.conns).into_iter().map(|c| {
            if let Phase::Up { path, .. } = &c.phase {
                let _ = vfs::with(|v| v.remove(path));
            }
            c.h
        })) {
            net::with(|n| {
                n.socks().get_mut::<tcp::Socket>(h).abort();
                n.socks().remove(h);
            });
        }
        return false;
    }
    for h in s.listen.clone() {
        let state = net::with(|n| {
            let k = n.socks().get::<tcp::Socket>(h);
            (k.is_open(), k.may_send(), k.remote_endpoint().map(|e| e.addr))
        });
        match state {
            Some((_, true, Some(IpAddress::Ipv4(peer)))) => {
                s.listen.retain(|x| *x != h);
                let local = |ip: Ipv4Addr| ip.is_private() || ip.is_link_local() || ip.is_loopback();
                if local(peer) && s.conns.len() < MAX_CONN {
                    s.conns.push(Conn { h, inp: Vec::new(), out: Vec::new(), phase: Phase::Head, since: now, dead: false });
                } else {
                    net::with(|n| {
                        n.socks().get_mut::<tcp::Socket>(h).abort();
                        n.linger(h);
                    });
                }
            }
            Some((false, ..)) | None => {
                net::with(|n| n.socks().remove(h));
                s.listen.retain(|x| *x != h);
            }
            _ => {}
        }
    }
    while s.listen.len() < 3 {
        let Some(h) = net::with(|n| {
            let mut k = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 128 << 10]), tcp::SocketBuffer::new(vec![0; 128 << 10]));
            k.set_timeout(Some(smoltcp::time::Duration::from_secs(60)));
            let _ = k.listen(PORT);
            n.socks().add(k)
        }) else { break };
        s.listen.push(h);
    }
    for i in 0..s.conns.len() {
        let c = &mut s.conns[i];
        let h = c.h;
        let tail = matches!(c.phase, Phase::Tail);
        let alive = net::with(|n| {
            let k = n.socks().get_mut::<tcp::Socket>(h);
            if !c.out.is_empty() && k.can_send() {
                let n = k.send_slice(&c.out).unwrap_or(0);
                c.out.drain(..n);
            }
            while !tail && k.can_recv() && c.inp.len() < 4 * CHUNK {
                let got = k.recv(|b| {
                    c.inp.extend_from_slice(b);
                    (b.len(), b.len())
                });
                if got.unwrap_or(0) == 0 {
                    break;
                }
            }
            k.is_active() && (k.may_recv() || !c.inp.is_empty() || !c.out.is_empty() || tail)
        })
        .unwrap_or(false);
        if !alive || (matches!(c.phase, Phase::Head) && now > c.since + 15_000) {
            c.dead = true;
            continue;
        }
        match &mut c.phase {
            Phase::Head => s.request(i),
            Phase::Up { .. } => s.upload(i),
            Phase::Down { dev, size, at } => {
                if c.out.is_empty() {
                    if *at >= *size {
                        c.phase = Phase::Tail;
                    } else {
                        let n = ((*size - *at) as usize).min(CHUNK);
                        let mut b = vec![0u8; n.div_ceil(512) * 512];
                        if dev.read(*at / 512, &mut b).is_err() {
                            c.dead = true;
                        } else {
                            b.truncate(n);
                            c.out = b;
                            *at += n as u64;
                        }
                    }
                }
            }
            Phase::Tail => {
                if c.out.is_empty() {
                    c.dead = true;
                }
            }
        }
    }
    // Chi ha finito si chiude con garbo; un file arrivato a meta' si toglie.
    while let Some(i) = s.conns.iter().position(|c| c.dead) {
        let c = s.conns.remove(i);
        if let Phase::Up { path, got, size, .. } = &c.phase {
            if got < size {
                let _ = vfs::with(|v| v.remove(path));
            }
        }
        net::with(|n| {
            n.socks().get_mut::<tcp::Socket>(c.h).close();
            n.linger(c.h);
        });
    }
    core::mem::take(&mut s.fresh)
}
