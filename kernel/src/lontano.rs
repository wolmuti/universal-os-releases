//! Desktop remoto: da un altro computer della rete si vede e si usa questa scrivania (protocollo VNC/RFB).
//!
//! Spento di fabbrica. Risponde solo a indirizzi di rete locale (o della VPN), a un computer alla volta, con una
//! password di otto caratteri. Il protocollo non cifra cio' che passa: fuori casa si usa dentro una VPN.
//! /config/lontano.txt: "acceso 1", "password ........" (solo l'amministratore lo legge).

use crate::interrupts;
use crate::net;
use crate::ufs::ROOT_CRED;
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, Ordering};
use des::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use smoltcp::iface::SocketHandle;
use smoltcp::socket::tcp;
use smoltcp::wire::IpAddress;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub const PORT: u16 = 5900;
const PATH: &str = "/config/lontano.txt";
const TILE: usize = 64;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Version,
    Security,
    Answer,
    Init,
    Run,
}

/// Come il cliente vuole i punti.
#[derive(Clone, Copy)]
struct Format {
    bytes: usize,
    big: bool,
    max: [u32; 3],
    shift: [u32; 3],
}

const OURS: Format = Format { bytes: 4, big: false, max: [255; 3], shift: [16, 8, 0] };

struct Conn {
    h: SocketHandle,
    peer: Ipv4Addr,
    step: Step,
    minor: u8,
    challenge: [u8; 16],
    inp: Vec<u8>,
    out: Vec<u8>,
    fmt: Format,
    /// Il cliente accetta che lo schermo cambi misura.
    resize: bool,
    /// Ha chiesto un aggiornamento: (solo i cambiamenti, quando).
    asked: Option<bool>,
    prev: Vec<u32>,
    size: (usize, usize),
    since: u64,
    last: u64,
    /// Maiusc tenuti dal cliente (sinistro, destro) e AltGr.
    shift: (bool, bool),
    altgr: bool,
    buttons: u8,
    dead: bool,
}

struct Server {
    on: bool,
    password: String,
    listen: Option<SocketHandle>,
    conn: Option<Conn>,
    fails: u32,
    closed_until: u64,
    /// Carattere -> (tasto, livello: 0 normale, 1 Maiusc, 2 AltGr) nella tastiera scelta.
    keys: Vec<(char, u8, u8)>,
    keys_for: usize,
    pointer: Vec<(u32, u32, u8, i32)>,
    /// Da dire e da scrivere sulla scrivania appena il servente e' libero (mai mentre lo si tiene stretto).
    notes: Vec<String>,
    typed: Vec<char>,
    screen: (usize, usize),
}

static SERVER: Mutex<Server> = Mutex::new(Server { on: false, password: String::new(), listen: None, conn: None, fails: 0, closed_until: 0, keys: Vec::new(), keys_for: usize::MAX, pointer: Vec::new(), notes: Vec::new(), typed: Vec::new(), screen: (0, 0) });
/// C'e' qualcuno collegato o che si sta presentando.
static ENGAGED: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);

fn srv<T>(f: impl FnOnce(&mut Server) -> T) -> T {
    without_interrupts(|| f(&mut SERVER.lock()))
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}
pub fn password() -> String {
    srv(|s| s.password.clone())
}
/// Chi e' collegato adesso e da quanti secondi.
pub fn guest() -> Option<(Ipv4Addr, u64)> {
    let now = interrupts::uptime_ms();
    srv(|s| s.conn.as_ref().filter(|c| c.step == Step::Run).map(|c| (c.peer, (now - c.since) / 1000)))
}

fn invent() -> String {
    const SET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut b = [0u8; 8];
    crate::random::fill(&mut b);
    b.iter().map(|x| SET[*x as usize % SET.len()] as char).collect()
}

pub fn load() {
    let raw = vfs::with(|v| v.system.as_ref().and_then(|f| f.read(PATH, ROOT_CRED).ok())).unwrap_or_default();
    let text = String::from_utf8_lossy(&raw);
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| String::from(v.trim()));
    let on = get("acceso ").as_deref() == Some("1");
    let password = get("password ").unwrap_or_default();
    ON.store(on && password.len() == 8, Ordering::Relaxed);
    srv(|s| (s.on, s.password) = (on && password.len() == 8, password));
    crate::muro::set_remote(enabled());
}

fn save() -> Result<(), &'static str> {
    let text = srv(|s| format!("acceso {}\npassword {}\n", s.on as u8, s.password));
    vfs::with(|v| {
        let f = v.system.as_mut().ok_or("sistema non montato")?;
        f.write(PATH, ROOT_CRED, text.as_bytes())?;
        f.chmod(PATH, 0o600, ROOT_CRED)
    })
}

pub fn set_on(on: bool) -> Result<(), &'static str> {
    srv(|s| {
        if on && s.password.len() != 8 {
            s.password = invent();
        }
        s.on = on;
    });
    ON.store(on, Ordering::Relaxed);
    crate::muro::set_remote(on);
    if !on {
        drop_guest();
    }
    save()
}

/// Il protocollo ne usa esattamente otto: lettere senza accenti, cifre e segni.
pub fn set_password(p: &str) -> Result<(), &'static str> {
    if p.len() != 8 || !p.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("password del desktop remoto");
    }
    srv(|s| s.password = p.into());
    drop_guest();
    save()
}

pub fn drop_guest() {
    srv(|s| {
        if let Some(c) = s.conn.as_mut() {
            c.dead = true;
        }
    });
}

/// I movimenti arrivati da lontano, per la scrivania: (x, y fra 0 e 65535, pulsanti, rotellina).
pub fn pointer() -> Vec<(u32, u32, u8, i32)> {
    if !enabled() {
        return Vec::new();
    }
    srv(|s| core::mem::take(&mut s.pointer))
}

// ---------------- protocollo ----------------

fn des(password: &str, challenge: &[u8; 16]) -> [u8; 16] {
    let mut key = [0u8; 8];
    for (k, b) in key.iter_mut().zip(password.bytes()) {
        *k = b.reverse_bits();
    }
    let d = des::Des::new(GenericArray::from_slice(&key));
    let mut out = *challenge;
    for b in out.chunks_mut(8) {
        d.encrypt_block(GenericArray::from_mut_slice(b));
    }
    out
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn put_px(out: &mut Vec<u8>, f: &Format, p: u32) {
    if f.bytes == 4 && !f.big && f.max == [255; 3] && f.shift == [16, 8, 0] {
        out.extend_from_slice(&(p & 0xFF_FFFF).to_le_bytes());
        return;
    }
    let c = [(p >> 16) & 255, (p >> 8) & 255, p & 255];
    let mut v = 0u32;
    for i in 0..3 {
        v |= (c[i] * f.max[i] / 255) << f.shift[i];
    }
    match (f.bytes, f.big) {
        (1, _) => out.push(v as u8),
        (2, false) => out.extend_from_slice(&(v as u16).to_le_bytes()),
        (2, true) => out.extend_from_slice(&(v as u16).to_be_bytes()),
        (_, false) => out.extend_from_slice(&v.to_le_bytes()),
        (_, true) => out.extend_from_slice(&v.to_be_bytes()),
    }
}

fn rect(out: &mut Vec<u8>, x: usize, y: usize, w: usize, h: usize, enc: i32) {
    for v in [x, y, w, h] {
        out.extend_from_slice(&(v as u16).to_be_bytes());
    }
    out.extend_from_slice(&enc.to_be_bytes());
}

impl Conn {
    /// Prepara un aggiornamento dello schermo: solo i riquadri cambiati, punti cosi' come sono.
    fn update(&mut self, px: &[u32], w: usize, h: usize, all: bool) {
        if px.len() < w * h || w == 0 || h == 0 {
            return;
        }
        let mut all = all;
        if self.size != (w, h) {
            if self.size != (0, 0) {
                if !self.resize {
                    self.dead = true;
                    return;
                }
                self.out.extend_from_slice(&[0, 0, 0, 1]);
                rect(&mut self.out, 0, 0, w, h, -223);
            }
            self.size = (w, h);
            self.prev = vec![0; w * h];
            all = true;
        }
        let head = self.out.len();
        self.out.extend_from_slice(&[0, 0, 0, 0]);
        let mut n = 0u16;
        let mut ty = 0;
        while ty < h {
            let th = TILE.min(h - ty);
            let mut tx = 0;
            let mut run: Option<usize> = None;
            loop {
                let tw = TILE.min(w.saturating_sub(tx));
                let changed = tw > 0 && (all || (0..th).any(|r| {
                    let a = (ty + r) * w + tx;
                    px[a..a + tw] != self.prev[a..a + tw]
                }));
                match (changed, run) {
                    (true, None) => run = Some(tx),
                    (false, Some(x0)) => {
                        rect(&mut self.out, x0, ty, tx - x0, th, 0);
                        for r in 0..th {
                            let a = (ty + r) * w;
                            for p in &px[a + x0..a + tx] {
                                put_px(&mut self.out, &self.fmt, *p);
                            }
                            self.prev[a + x0..a + tx].copy_from_slice(&px[a + x0..a + tx]);
                        }
                        n += 1;
                        run = None;
                    }
                    _ => {}
                }
                if tw == 0 {
                    break;
                }
                tx += tw;
            }
            ty += th;
        }
        if n == 0 {
            self.out.truncate(head);
            return;
        }
        self.out[head + 2..head + 4].copy_from_slice(&n.to_be_bytes());
        self.asked = None;
    }
}

/// Tasti che non scrivono: (keysym, tasto, con il prefisso E0).
const SPECIAL: [(u32, u8, bool); 38] = [
    (0xFF08, 0x0E, false), (0xFF09, 0x0F, false), (0xFF0D, 0x1C, false), (0xFF1B, 0x01, false), (0xFF63, 0x52, true), (0xFFFF, 0x53, true),
    (0xFF50, 0x47, true), (0xFF51, 0x4B, true), (0xFF52, 0x48, true), (0xFF53, 0x4D, true), (0xFF54, 0x50, true), (0xFF55, 0x49, true),
    (0xFF56, 0x51, true), (0xFF57, 0x4F, true), (0xFFBE, 0x3B, false), (0xFFBF, 0x3C, false), (0xFFC0, 0x3D, false), (0xFFC1, 0x3E, false),
    (0xFFC2, 0x3F, false), (0xFFC3, 0x40, false), (0xFFC4, 0x41, false), (0xFFC5, 0x42, false), (0xFFC6, 0x43, false), (0xFFC7, 0x44, false),
    (0xFFC8, 0x57, false), (0xFFC9, 0x58, false), (0xFFE3, 0x1D, false), (0xFFE4, 0x1D, true), (0xFFE9, 0x38, false), (0xFFEB, 0x5B, true),
    (0xFFEC, 0x5C, true), (0xFF67, 0x5D, true), (0xFFE5, 0x3A, false), (0xFF8D, 0x1C, true), (0xFE20, 0x0F, false), (0xFFE7, 0x38, false),
    (0xFFE8, 0x38, true), (0xFF61, 0x37, true),
];

/// La tastiera scelta, letta al contrario: per ogni carattere, quale tasto lo scrive.
fn keymap() -> Vec<(char, u8, u8)> {
    use pc_keyboard::{DecodedKey, HandleControl, Keyboard, ScancodeSet1};
    let mut out: Vec<(char, u8, u8)> = Vec::new();
    for level in 0..3u8 {
        let mut kb = Keyboard::new(ScancodeSet1::new(), crate::keyboard::Layout, HandleControl::Ignore);
        let mut feed = |kb: &mut Keyboard<crate::keyboard::Layout, ScancodeSet1>, b: u8| kb.add_byte(b).ok().flatten().and_then(|e| kb.process_keyevent(e));
        match level {
            1 => {
                feed(&mut kb, 0x2A);
            }
            2 => {
                feed(&mut kb, 0xE0);
                feed(&mut kb, 0x38);
            }
            _ => {}
        }
        for sc in (0x02..=0x0Du8).chain(0x10..=0x1B).chain(0x1E..=0x29).chain(0x2B..=0x35).chain([0x39, 0x56]) {
            if let Some(DecodedKey::Unicode(c)) = feed(&mut kb, sc) {
                if c >= ' ' && !('\u{300}'..='\u{36F}').contains(&c) && !out.iter().any(|k| k.0 == c) {
                    out.push((c, sc, level));
                }
            }
            feed(&mut kb, sc | 0x80);
        }
    }
    out
}

fn push(codes: &[u8]) {
    for c in codes {
        interrupts::push_scancode(*c);
    }
}

impl Server {
    fn key(&mut self, down: bool, sym: u32) {
        let up = if down { 0 } else { 0x80 };
        let Some(c) = self.conn.as_mut() else { return };
        match sym {
            0xFFE1 => {
                c.shift.0 = down;
                return push(&[0x2A | up]);
            }
            0xFFE2 => {
                c.shift.1 = down;
                return push(&[0x36 | up]);
            }
            0xFFEA | 0xFE03 | 0xFF7E => {
                c.altgr = down;
                return push(&[0xE0, 0x38 | up]);
            }
            _ => {}
        }
        if let Some(k) = SPECIAL.iter().find(|k| k.0 == sym) {
            return if k.2 { push(&[0xE0, k.1 | up]) } else { push(&[k.1 | up]) };
        }
        // Tastierino: le cifre e i segni valgono come quelli della fila in alto.
        let ch = match sym {
            0x20..=0xFF => char::from_u32(sym),
            0xFFB0..=0xFFB9 => char::from_u32(sym - 0xFFB0 + '0' as u32),
            0xFFAA => Some('*'),
            0xFFAB => Some('+'),
            0xFFAD => Some('-'),
            0xFFAE => Some('.'),
            0xFFAF => Some('/'),
            0x20AC => Some('€'),
            0x0100_0000..=0x0110_FFFF => char::from_u32(sym - 0x0100_0000),
            _ => None,
        };
        let Some(ch) = ch else { return };
        let layout = crate::settings::SETTINGS.lock().keyboard;
        if self.keys_for != layout {
            (self.keys, self.keys_for) = (keymap(), layout);
        }
        let (shift, altgr) = (c.shift, c.altgr);
        let Some(&(_, sc, level)) = self.keys.iter().find(|k| k.0 == ch) else {
            // Un carattere che questa tastiera non ha: arriva almeno alle finestre del sistema.
            if down {
                self.typed.push(ch);
            }
            return;
        };
        if !down {
            return push(&[sc | 0x80]);
        }
        // Il cliente ha gia' deciso il carattere: qui si mettono Maiusc e AltGr come servono a questa tastiera.
        let held = shift.0 || shift.1;
        let mut seq: Vec<u8> = Vec::new();
        let letter = ch.is_alphabetic();
        match level {
            1 if !held => seq.extend([0x2A, sc, 0xAA]),
            0 if held && !letter => {
                if shift.0 {
                    seq.push(0xAA);
                }
                if shift.1 {
                    seq.push(0xB6);
                }
                seq.push(sc);
                if shift.0 {
                    seq.push(0x2A);
                }
                if shift.1 {
                    seq.push(0x36);
                }
            }
            2 if !altgr => seq.extend([0xE0, 0x38, sc, 0xE0, 0xB8]),
            _ => seq.push(sc),
        }
        push(&seq);
    }

    /// Un messaggio del cliente dall'inizio di `inp`: quanti byte ha usato (0 = non e' ancora tutto arrivato).
    fn message(&mut self) -> usize {
        let Some(c) = self.conn.as_mut() else { return 0 };
        if c.inp.is_empty() {
            return 0;
        }
        let b = &c.inp;
        let need = |n: usize| b.len() >= n;
        match c.step {
            Step::Version => {
                if !need(12) {
                    return 0;
                }
                c.minor = if b.starts_with(b"RFB 003.008") { 8 } else if b.starts_with(b"RFB 003.007") { 7 } else if b.starts_with(b"RFB 003.00") { 3 } else { 0 };
                crate::random::fill(&mut c.challenge);
                match c.minor {
                    0 => c.dead = true,
                    3 => {
                        c.out.extend_from_slice(&[0, 0, 0, 2]);
                        c.out.extend_from_slice(&c.challenge);
                        c.step = Step::Answer;
                    }
                    _ => {
                        c.out.extend_from_slice(&[1, 2]);
                        c.step = Step::Security;
                    }
                }
                12
            }
            Step::Security => {
                if !need(1) {
                    return 0;
                }
                if b[0] != 2 {
                    c.dead = true;
                } else {
                    c.out.extend_from_slice(&c.challenge);
                    c.step = Step::Answer;
                }
                1
            }
            Step::Answer => {
                if !need(16) {
                    return 0;
                }
                if same(&b[..16], &des(&self.password, &c.challenge)) {
                    c.out.extend_from_slice(&[0, 0, 0, 0]);
                    c.step = Step::Init;
                    self.fails = 0;
                } else {
                    c.out.extend_from_slice(&[0, 0, 0, 1]);
                    if c.minor == 8 {
                        let why = b"Wrong password";
                        c.out.extend_from_slice(&(why.len() as u32).to_be_bytes());
                        c.out.extend_from_slice(why);
                    }
                    c.dead = true;
                    // Chi sbaglia aspetta sempre di piu': indovinare otto caratteri diventa lunghissimo.
                    self.fails += 1;
                    self.closed_until = interrupts::uptime_ms() + (2000u64 << self.fails.min(8));
                    self.notes.push(crate::tf!("Desktop remoto: password sbagliata da {}.", "Remote desktop: wrong password from {}.", c.peer));
                }
                16
            }
            Step::Init => {
                if !need(1) || self.screen == (0, 0) {
                    return 0;
                }
                let (w, h) = self.screen;
                c.out.extend_from_slice(&(w as u16).to_be_bytes());
                c.out.extend_from_slice(&(h as u16).to_be_bytes());
                c.out.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
                let name = b"Wolmuti OS";
                c.out.extend_from_slice(&(name.len() as u32).to_be_bytes());
                c.out.extend_from_slice(name);
                c.step = Step::Run;
                c.since = interrupts::uptime_ms();
                self.notes.push(crate::tf!("Desktop remoto: il computer {} ora vede e usa questa scrivania.", "Remote desktop: the computer {} now sees and uses this desktop.", c.peer));
                1
            }
            Step::Run => match b[0] {
                0 => {
                    if !need(20) {
                        return 0;
                    }
                    let f = &b[4..20];
                    let be = |i: usize| u16::from_be_bytes([f[i], f[i + 1]]) as u32;
                    let fmt = Format { bytes: f[0] as usize / 8, big: f[2] != 0, max: [be(4), be(6), be(8)], shift: [f[10] as u32, f[11] as u32, f[12] as u32] };
                    if f[3] == 0 || !matches!(fmt.bytes, 1 | 2 | 4) || fmt.shift.iter().any(|s| *s > 31) {
                        c.dead = true;
                    } else {
                        c.fmt = fmt;
                        c.size = (0, 0);
                        c.resize_keep();
                    }
                    20
                }
                2 => {
                    if !need(4) {
                        return 0;
                    }
                    let n = u16::from_be_bytes([b[2], b[3]]) as usize;
                    if !need(4 + n * 4) {
                        return 0;
                    }
                    c.resize = b[4..4 + n * 4].chunks(4).any(|e| i32::from_be_bytes([e[0], e[1], e[2], e[3]]) == -223);
                    4 + n * 4
                }
                3 => {
                    if !need(10) {
                        return 0;
                    }
                    c.asked = Some(b[1] != 0 && c.asked != Some(false));
                    10
                }
                4 => {
                    if !need(8) {
                        return 0;
                    }
                    let (down, sym) = (b[1] != 0, u32::from_be_bytes([b[4], b[5], b[6], b[7]]));
                    self.key(down, sym);
                    8
                }
                5 => {
                    if !need(6) {
                        return 0;
                    }
                    let (m, x, y) = (b[1], u16::from_be_bytes([b[2], b[3]]) as u32, u16::from_be_bytes([b[4], b[5]]) as u32);
                    let (w, h) = (c.size.0.max(1) as u32, c.size.1.max(1) as u32);
                    let wheel = if m & 8 != 0 && c.buttons & 8 == 0 { -1 } else if m & 16 != 0 && c.buttons & 16 == 0 { 1 } else { 0 };
                    c.buttons = m;
                    if self.pointer.len() < 256 {
                        self.pointer.push((((x << 16) + 0x8000) / w, ((y << 16) + 0x8000) / h, m & 7, wheel));
                    }
                    crate::energia::stir();
                    6
                }
                6 => {
                    if !need(8) {
                        return 0;
                    }
                    let n = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
                    if n > 1 << 20 {
                        c.dead = true;
                        return 8;
                    }
                    if !need(8 + n) {
                        return 0;
                    }
                    8 + n
                }
                _ => {
                    c.dead = true;
                    1
                }
            },
        }
    }
}

impl Conn {
    /// Dopo un cambio di formato lo schermo va rimandato tutto, senza annunciare una misura nuova.
    fn resize_keep(&mut self) {
        self.prev.clear();
        self.asked = self.asked.map(|_| false);
    }
}

/// Dal ciclo principale.
pub fn tick() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    work();
    BUSY.store(false, Ordering::Release);
}

fn work() {
    let now = interrupts::uptime_ms();
    let screen = if ENGAGED.load(Ordering::Relaxed) { crate::gui::remote_size() } else { (0, 0) };
    let (look, notes, typed) = srv(|g| {
        if screen != (0, 0) {
            g.screen = screen;
        }
        let look = turn(g, now);
        ENGAGED.store(g.conn.is_some() || g.screen == (0, 0), Ordering::Relaxed);
        (look, core::mem::take(&mut g.notes), core::mem::take(&mut g.typed))
    });
    for n in notes {
        crate::gui::message(&n);
    }
    for c in typed {
        crate::gui::on_key(&pc_keyboard::DecodedKey::Unicode(c));
    }
    if let Some(inc) = look {
        // La scrivania si guarda senza tenere stretto il servente: chi disegna puo' chiederne lo stato.
        let mut frame: (Vec<u32>, usize, usize) = (Vec::new(), 0, 0);
        crate::gui::remote_look(&mut |px, w, h| frame = (px.to_vec(), w, h));
        srv(|g| {
            if let Some(c) = g.conn.as_mut() {
                c.update(&frame.0, frame.1, frame.2, !inc);
            }
        });
    }
}

/// Un giro del servente. Restituisce se c'e' da guardare lo schermo (e se bastano i cambiamenti).
fn turn(s: &mut Server, now: u64) -> Option<bool> {
    if !s.on {
        for h in s.listen.take().into_iter().chain(s.conn.take().map(|c| c.h)) {
            net::with(|n| {
                n.socks().get_mut::<tcp::Socket>(h).abort();
                n.socks().remove(h);
            });
        }
        return None;
    }
    // Chi ascolta diventa la connessione (una sola alla volta).
    if let Some(h) = s.listen {
        let state = net::with(|n| {
            let k = n.socks().get::<tcp::Socket>(h);
            (k.is_open(), k.may_send(), k.remote_endpoint().map(|e| e.addr))
        });
        match state {
            Some((_, true, Some(IpAddress::Ipv4(peer)))) => {
                s.listen = None;
                let ok = (peer.is_private() || peer.is_link_local() || peer.is_loopback()) && s.conn.is_none() && now >= s.closed_until;
                if ok {
                    let mut c = Conn { h, peer, step: Step::Version, minor: 0, challenge: [0; 16], inp: Vec::new(), out: Vec::new(), fmt: OURS, resize: false, asked: None, prev: Vec::new(), size: (0, 0), since: now, last: now, shift: (false, false), altgr: false, buttons: 0, dead: false };
                    c.out.extend_from_slice(b"RFB 003.008\n");
                    s.conn = Some(c);
                } else {
                    net::with(|n| {
                        n.socks().get_mut::<tcp::Socket>(h).abort();
                        n.linger(h);
                    });
                }
            }
            Some((false, ..)) | None => {
                net::with(|n| n.socks().remove(h));
                s.listen = None;
            }
            _ => {}
        }
    }
    if s.listen.is_none() {
        s.listen = net::with(|n| {
            let mut k = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 16 << 10]), tcp::SocketBuffer::new(vec![0; 512 << 10]));
            k.set_keep_alive(Some(smoltcp::time::Duration::from_secs(30)));
            k.set_timeout(Some(smoltcp::time::Duration::from_secs(90)));
            k.set_nagle_enabled(false);
            let _ = k.listen(PORT);
            n.socks().add(k)
        });
    }
    let Some(c) = s.conn.as_mut() else { return None };
    let h = c.h;
    let alive = net::with(|n| {
        let k = n.socks().get_mut::<tcp::Socket>(h);
        if !c.out.is_empty() && k.can_send() {
            let n = k.send_slice(&c.out).unwrap_or(0);
            c.out.drain(..n);
        }
        while k.can_recv() && c.inp.len() < 64 << 10 {
            let got = k.recv(|b| {
                c.inp.extend_from_slice(b);
                (b.len(), b.len())
            });
            if got.unwrap_or(0) == 0 {
                break;
            }
        }
        k.is_active() && (k.may_recv() || !c.inp.is_empty())
    })
    .unwrap_or(false);
    if !alive {
        c.dead = true;
    }
    // Chi non finisce di presentarsi entro venti secondi viene chiuso.
    if c.step != Step::Run && now > c.since + 20_000 {
        c.dead = true;
    }
    let mut used = 0;
    while !s.conn.as_ref().is_some_and(|c| c.dead) {
        let n = s.message();
        if n == 0 {
            break;
        }
        used += n;
        if let Some(c) = s.conn.as_mut() {
            c.inp.drain(..n);
        }
        if used > 32 << 10 {
            break;
        }
    }
    let Some(c) = s.conn.as_mut() else { return None };
    if c.dead {
        let c = s.conn.take().unwrap();
        net::with(|n| {
            let k = n.socks().get_mut::<tcp::Socket>(c.h);
            if !c.out.is_empty() && k.can_send() {
                let _ = k.send_slice(&c.out);
            }
            k.close();
            n.linger(c.h);
        });
        // Nessun tasto e nessun pulsante resta premuto.
        if c.step == Step::Run {
            push(&[0xAA, 0xB6, 0x9D, 0xB8, 0xE0, 0xB8, 0xE0, 0x9D]);
            s.pointer.push((u32::MAX, u32::MAX, 0, 0));
            s.notes.push(crate::tf!("Desktop remoto: {} si è scollegato.", "Remote desktop: {} disconnected.", c.peer));
        }
        return None;
    }
    // Lo schermo: al massimo venti volte al secondo, e solo quando il pezzo prima e' partito.
    if c.step == Step::Run && c.out.is_empty() && now >= c.last + 50 {
        if let Some(inc) = c.asked {
            c.last = now;
            return Some(inc);
        }
    }
    None
}
