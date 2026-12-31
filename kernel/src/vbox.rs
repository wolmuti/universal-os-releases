//! VirtualBox: il dispositivo VMMDev (PCI 80ee:cafe). Ogni richiesta e' una struttura in memoria
//! il cui indirizzo fisico si scrive in una porta; la risposta arriva nella stessa struttura.
//! I servizi (appunti e cartelle condivise) passano dallo stesso canale, con risposta differita.

use crate::ospite::Pointer;
use crate::pci::{self, Device};
use crate::scsi::Page;
use crate::vfs::VEntry;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering, fence};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;
use x86_64::instructions::port::Port;

type R<T> = Result<T, &'static str>;

const HEAD: usize = 24;
/// Spazio per i dati dei servizi: 128 KiB contigui.
const AREA_ORDER: usize = 5;
const AREA: usize = 4096 << AREA_ORDER;
/// Quanto si legge o si scrive per volta in un file condiviso.
const CHUNK: usize = 64 * 1024;

struct Dev {
    port: u16,
    /// Richieste brevi (mouse, schermo) e richieste ai servizi, che possono restare in sospeso.
    quick: Page,
    slow: Page,
    area: u64,
    /// Un servizio non ha risposto in tempo: potrebbe scrivere ancora in memoria, non lo si usa piu'.
    stuck: bool,
    clip: u32,
    folders: u32,
    /// Testo da consegnare quando l'ospite lo chiede.
    text: String,
    size: (u32, u32),
}

static DEV: Mutex<Option<Dev>> = Mutex::new(None);
static HERE: AtomicBool = AtomicBool::new(false);
static ABSOLUTE: AtomicBool = AtomicBool::new(false);
static LAST: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn present() -> bool {
    HERE.load(Ordering::Relaxed)
}
/// Le cartelle condivise rispondono.
pub fn has_folders() -> bool {
    present() && with(|d| Ok(d.folders != 0)).unwrap_or(false)
}

fn with<T>(f: impl FnOnce(&mut Dev) -> R<T>) -> R<T> {
    without_interrupts(|| f(DEV.lock().as_mut().ok_or("non siamo in VirtualBox")?))
}

/// Un argomento per un servizio.
enum Arg<'a> {
    U32(u32),
    U64(u64),
    In(&'a [u8]),
    Out(&'a mut [u8]),
    Both(&'a mut [u8]),
}

impl Dev {
    fn send(&self, p: &Page) -> i32 {
        fence(Ordering::SeqCst);
        unsafe { Port::<u32>::new(self.port).write(p.phys as u32) };
        fence(Ordering::SeqCst);
        p.get32(12) as i32
    }

    fn head(p: &Page, kind: u32, size: usize) {
        p.clear(0, size);
        p.put32(0, size as u32);
        p.put32(4, 0x10001);
        p.put32(8, kind);
        p.put32(12, -1i32 as u32);
    }

    /// Richiesta con risposta immediata: parole prima e dopo.
    fn ask<const N: usize>(&self, kind: u32, words: [u32; N]) -> Option<[u32; N]> {
        Self::head(&self.quick, kind, HEAD + N * 4);
        for (i, w) in words.iter().enumerate() {
            self.quick.put32(HEAD + i * 4, *w);
        }
        (self.send(&self.quick) >= 0).then(|| core::array::from_fn(|i| self.quick.get32(HEAD + i * 4)))
    }

    /// Aspetta la risposta di un servizio.
    fn wait(&mut self) -> R<i32> {
        if self.stuck {
            return Err("VirtualBox non risponde");
        }
        let rc = self.send(&self.slow);
        if rc < 0 {
            return Ok(rc);
        }
        let end = crate::time::mono_ns() + 5_000_000_000;
        while self.slow.get32(HEAD) & 1 == 0 {
            if crate::time::mono_ns() > end {
                self.stuck = true;
                return Err("VirtualBox non risponde");
            }
            core::hint::spin_loop();
        }
        fence(Ordering::SeqCst);
        Ok(self.slow.get32(HEAD + 4) as i32)
    }

    fn connect(&mut self, service: &str) -> u32 {
        Self::head(&self.slow, 60, 32 + 132 + 4);
        self.slow.put32(32, 2);
        self.slow.put(36, service.as_bytes());
        match self.wait() {
            Ok(rc) if rc >= 0 => self.slow.get32(32 + 132),
            _ => 0,
        }
    }

    fn call(&mut self, client: u32, func: u32, args: &mut [Arg]) -> R<i32> {
        if client == 0 {
            return Err("servizio assente");
        }
        let lists = 44 + args.len() * 16;
        let mut list = lists;
        let mut at = 0usize;
        let mut places = [0usize; 10];
        Self::head(&self.slow, 63, 44);
        self.slow.put32(32, client);
        self.slow.put32(36, func);
        self.slow.put32(40, args.len() as u32);
        for (i, a) in args.iter().enumerate() {
            let p = 44 + i * 16;
            self.slow.clear(p, 16);
            let (len, dir, data): (usize, u32, Option<&[u8]>) = match a {
                Arg::U32(v) => {
                    self.slow.put32(p, 1);
                    self.slow.put32(p + 4, *v);
                    continue;
                }
                Arg::U64(v) => {
                    self.slow.put32(p, 2);
                    self.slow.put(p + 4, &v.to_le_bytes());
                    continue;
                }
                Arg::In(b) => (b.len(), 1, Some(b)),
                Arg::Out(b) => (b.len(), 2, None),
                Arg::Both(b) => (b.len(), 3, Some(b)),
            };
            let pages = len.div_ceil(4096);
            if at + len > AREA || list + 8 + pages * 8 > 4096 {
                return Err("richiesta troppo grande");
            }
            if let Some(b) = data {
                unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), crate::paging::phys_to_virt(self.area + at as u64), b.len()) };
            }
            places[i] = at;
            self.slow.put32(p, 10);
            self.slow.put32(p + 4, len as u32);
            self.slow.put32(p + 8, if len > 0 { list as u32 } else { 0 });
            if len > 0 {
                self.slow.put32(list, dir);
                self.slow.put32(list + 4, (pages as u32) << 16);
                for k in 0..pages {
                    self.slow.put(list + 8 + k * 8, &(self.area + (at + k * 4096) as u64).to_le_bytes());
                }
                list += 8 + pages * 8;
            }
            at += pages * 4096;
        }
        self.slow.put32(0, list as u32);
        let rc = self.wait()?;
        for (i, a) in args.iter_mut().enumerate() {
            let p = 44 + i * 16;
            match a {
                Arg::U32(v) => *v = self.slow.get32(p + 4),
                Arg::U64(v) => *v = self.slow.get32(p + 4) as u64 | (self.slow.get32(p + 8) as u64) << 32,
                Arg::In(_) => {}
                Arg::Out(b) | Arg::Both(b) => unsafe {
                    core::ptr::copy_nonoverlapping(crate::paging::phys_to_virt(self.area + places[i] as u64), b.as_mut_ptr(), b.len())
                },
            }
        }
        Ok(rc)
    }
}

pub fn init(d: &Device) {
    if let Err(e) = connect(d) {
        crate::boot!(false, "VirtualBox: niente mouse preciso, appunti e cartelle condivise ({})", "VirtualBox: no precise mouse, clipboard and shared folders ({})", crate::lingua::err(e));
    }
}

fn connect(d: &Device) -> R<()> {
    let bar = pci::read32(d, 0x10);
    if bar & 1 == 0 {
        return Err("porta assente");
    }
    pci::enable_bus_master(d);
    pci::write32(d, 4, pci::read32(d, 4) & 0xFFFF | 7);
    let (Some(quick), Some(slow), Some(area)) = (Page::new(), Page::new(), crate::audio::low(AREA_ORDER)) else { return Err("memoria esaurita") };
    // Le porte accettano indirizzi da 32 bit.
    if (quick.phys | slow.phys) >> 32 != 0 {
        return Err("memoria bassa esaurita");
    }
    let mut v = Dev { port: (bar & 0xFFFC) as u16, quick, slow, area, stuck: false, clip: 0, folders: 0, text: String::new(), size: (0, 0) };
    // Ci si presenta: versione del protocollo e sistema a 64 bit di tipo sconosciuto.
    if v.ask(50, [0x0001_0004, 0x100]).is_none() {
        return Err("non risponde");
    }
    v.ask(56, [4, 0]); // sappiamo cambiare la dimensione dello schermo
    let mouse = v.ask(2, [1 | 1 << 4, 0, 0]).is_some();
    v.folders = v.connect("VBoxSharedFolders");
    if v.folders != 0 {
        let id = v.folders;
        let _ = v.call(id, 16, &mut []); // nomi in UTF-8
    }
    v.clip = v.connect("VBoxSharedClipboard");
    if v.clip != 0 {
        let id = v.clip;
        let mut f = [Arg::U64(1), Arg::U64(1 << 63)];
        // Prima della 6.1 le domande senza attesa non esistono: niente appunti.
        if v.call(id, 6, &mut f).map(|rc| rc < 0).unwrap_or(true) || matches!(f[1], Arg::U64(x) if x >> 63 != 0) {
            v.clip = 0;
        }
    }
    let (clip, folders) = (v.clip != 0, v.folders != 0);
    without_interrupts(|| *DEV.lock() = Some(v));
    HERE.store(true, Ordering::Release);
    ABSOLUTE.store(mouse, Ordering::Release);
    let on = |b: bool| if b { crate::lingua::t("sì", "yes") } else { "no" };
    crate::boot!(true, "VirtualBox: mouse preciso {}, appunti {}, cartelle condivise {}", "VirtualBox: precise mouse {}, clipboard {}, shared folders {}", on(mouse), on(clip), on(folders));
    Ok(())
}

/// Posizione del puntatore, se e' cambiata e se VirtualBox la sta dando.
pub fn pointer() -> Option<Pointer> {
    if !ABSOLUTE.load(Ordering::Relaxed) {
        return None;
    }
    let r = with(|d| d.ask(1, [0; 3]).ok_or("")).ok()?;
    if r[0] & 2 == 0 {
        LAST.store(u32::MAX, Ordering::Relaxed);
        return None;
    }
    let (x, y) = (r[1].min(65535), r[2].min(65535));
    let now = x << 16 | y;
    (LAST.swap(now, Ordering::Relaxed) != now).then_some(Pointer { x, y, buttons: None, wheel: 0, step: None })
}

/// Il mouse PS/2 porta solo tasti e rotellina: la posizione la da' VirtualBox.
pub fn absolute() -> bool {
    LAST.load(Ordering::Relaxed) != u32::MAX
}

/// Schermo e appunti, qualche volta al secondo. Restituisce la dimensione chiesta dalla finestra.
pub fn tick(copied: Option<&str>) -> Option<(usize, usize)> {
    if !present() {
        return None;
    }
    let mut arrived = None;
    let size = with(|d| {
        if let Some(t) = copied {
            d.text = String::from(t);
            let id = d.clip;
            let _ = d.call(id, 2, &mut [Arg::U32(1)]);
        }
        if d.clip != 0 && !d.stuck {
            arrived = d.clipboard();
        }
        let r = d.ask(51, [0, 0, 0, 4]).ok_or("")?;
        if (r[0], r[1]) == d.size || r[0] == 0 || r[1] == 0 {
            return Err("");
        }
        d.size = (r[0], r[1]);
        Ok((r[0] as usize, r[1] as usize))
    });
    if let Some(t) = arrived {
        crate::ospite::set_clipboard(&t);
    }
    size.ok()
}

fn to_utf16(s: &str) -> Vec<u8> {
    let s = s.replace("\r\n", "\n").replace('\n', "\r\n");
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn from_utf16(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&w).replace("\r\n", "\n")
}

impl Dev {
    /// Guarda se c'e' un messaggio del servizio appunti e lo serve.
    fn clipboard(&mut self) -> Option<String> {
        let id = self.clip;
        let mut peek = [Arg::U32(0), Arg::U32(0)];
        if self.call(id, 8, &mut peek).ok()? != 0 {
            return None;
        }
        let Arg::U32(msg) = peek[0] else { return None };
        match msg {
            // L'ospite ha copiato qualcosa: se e' testo lo si prende.
            3 => {
                let mut g = [Arg::U32(3), Arg::U32(0)];
                self.call(id, 10, &mut g).ok()?;
                if !matches!(g[1], Arg::U32(f) if f & 1 != 0) {
                    return None;
                }
                let mut b = vec![0u8; AREA - 4096];
                let mut a = [Arg::U32(1), Arg::Out(&mut b), Arg::U32(0)];
                let rc = self.call(id, 3, &mut a).ok()?;
                let Arg::U32(n) = a[2] else { return None };
                (rc == 0 && n as usize <= AREA - 4096).then(|| from_utf16(&b[..n as usize]))
            }
            // L'ospite vuole incollare cio' che si e' copiato qui.
            2 | 5 => {
                let mut g = [if msg == 5 { Arg::U64(5) } else { Arg::U32(2) }, Arg::U32(0)];
                self.call(id, 10, &mut g).ok()?;
                let mut t = to_utf16(&self.text);
                if t.len() > AREA - 4096 {
                    t.truncate(AREA - 4098);
                    t.extend([0, 0]);
                }
                let rc = match g {
                    [Arg::U64(ctx), _] => self.call(id, 4, &mut [Arg::U64(ctx), Arg::U32(1), Arg::In(&t)]),
                    _ => self.call(id, 4, &mut [Arg::U32(1), Arg::In(&t)]),
                };
                let _ = rc;
                None
            }
            _ => {
                // Messaggio che non ci riguarda (trasferimento di file): via dalla coda.
                let _ = self.call(id, 26, &mut []);
                None
            }
        }
    }
}

// ---------------- cartelle condivise ----------------
//
// Compaiono sotto /condivise/<nome>. Ogni operazione apre e chiude cio' che le serve.

const INFO: usize = 92;
const CREATE: usize = 16 + INFO;

fn check(rc: i32) -> R<()> {
    match rc {
        0.. => Ok(()),
        -101 | -102 | -103 => Err("file non trovato"),
        -105 => Err("esiste già"),
        -37 | -38 | -150 => Err("accesso negato"),
        -115 | -119 => Err("la cartella non è vuota"),
        -152 => Err("disco pieno"),
        _ => Err("operazione rifiutata da VirtualBox"),
    }
}

fn text(s: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(s.len() + 5);
    v.extend((s.len() as u16 + 1).to_le_bytes());
    v.extend((s.len() as u16).to_le_bytes());
    v.extend(s.as_bytes());
    v.push(0);
    v
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
/// Secondi dal 1970 della modifica, dimensione e se e' una cartella.
fn info(b: &[u8]) -> (u32, u64, bool) {
    ((u64_at(b, 24) / 1_000_000_000) as u32, u64_at(b, 0), u32_at(b, 48) & 0o170000 == 0o040000)
}

/// "/nome/a/b" -> ("nome", "/a/b")
fn split(p: &str) -> (&str, &str) {
    let p = p.trim_start_matches('/');
    match p.find('/') {
        Some(i) => (&p[..i], if p.len() > i + 1 { &p[i..] } else { "/" }),
        None => (p, "/"),
    }
}

impl Dev {
    fn shares(&mut self) -> R<Vec<(u32, String)>> {
        let id = self.folders;
        let mut b = [0u8; 8 * 64];
        let mut a = [Arg::U32(0), Arg::U32(64), Arg::Out(&mut b)];
        check(self.call(id, 1, &mut a)?)?;
        let Arg::U32(n) = a[1] else { return Err("") };
        let mut v = Vec::new();
        for k in 0..(n as usize).min(64) {
            if u32_at(&b, k * 8) == 2 {
                continue;
            }
            let root = u32_at(&b, k * 8 + 4);
            let mut name = [0u8; 520];
            name[..2].copy_from_slice(&516u16.to_le_bytes());
            if self.call(id, 2, &mut [Arg::U32(root), Arg::Both(&mut name)])? < 0 {
                continue;
            }
            let len = u16::from_le_bytes([name[2], name[3]]) as usize;
            v.push((root, String::from_utf8_lossy(&name[4..4 + len.min(512)]).into_owned()));
        }
        Ok(v)
    }

    /// Collega la condivisione e restituisce la sua radice.
    fn map(&mut self, name: &str) -> R<u32> {
        let id = self.folders;
        let mut a = [Arg::In(&text(name)), Arg::U32(0), Arg::U32('/' as u32), Arg::U32(1)];
        check(self.call(id, 17, &mut a)?).map_err(|_| "cartella condivisa non trovata")?;
        match a[1] {
            Arg::U32(r) => Ok(r),
            _ => Err(""),
        }
    }

    fn within<T>(&mut self, p: &str, f: impl FnOnce(&mut Dev, u32, &str) -> R<T>) -> R<T> {
        let (share, rest) = split(p);
        let root = self.map(share)?;
        let r = f(self, root, rest);
        let id = self.folders;
        let _ = self.call(id, 13, &mut [Arg::U32(root)]);
        r
    }

    /// Apre o crea: (maniglia, informazioni). Senza maniglia l'oggetto non c'e'.
    fn open(&mut self, root: u32, path: &str, flags: u32) -> R<(u64, [u8; INFO])> {
        let id = self.folders;
        let mut b = [0u8; CREATE];
        b[..8].fill(0xFF);
        b[12..16].copy_from_slice(&flags.to_le_bytes());
        b[16 + 48..16 + 52].copy_from_slice(&(if flags & 4 != 0 { 0o040755u32 } else { 0o100644 }).to_le_bytes());
        b[16 + 52..16 + 56].copy_from_slice(&1u32.to_le_bytes());
        check(self.call(id, 3, &mut [Arg::U32(root), Arg::In(&text(path)), Arg::Both(&mut b)])?)?;
        let h = u64_at(&b, 0);
        if h == u64::MAX && (flags & 1 == 0 || u32_at(&b, 8) != 3) {
            return Err(match u32_at(&b, 8) {
                3 if flags & 0x10 != 0 => "esiste già",
                _ => "file non trovato",
            });
        }
        Ok((h, b[16..].try_into().unwrap()))
    }
    fn close(&mut self, root: u32, h: u64) {
        let id = self.folders;
        let _ = self.call(id, 4, &mut [Arg::U32(root), Arg::U64(h)]);
    }
    fn read(&mut self, root: u32, h: u64, at: u64, b: &mut [u8]) -> R<usize> {
        let id = self.folders;
        let mut a = [Arg::U32(root), Arg::U64(h), Arg::U64(at), Arg::U32(b.len() as u32), Arg::Out(b)];
        check(self.call(id, 5, &mut a)?)?;
        match a[3] {
            Arg::U32(n) => Ok(n as usize),
            _ => Err(""),
        }
    }
    fn write(&mut self, root: u32, h: u64, at: u64, b: &[u8]) -> R<usize> {
        let id = self.folders;
        let mut a = [Arg::U32(root), Arg::U64(h), Arg::U64(at), Arg::U32(b.len() as u32), Arg::In(b)];
        check(self.call(id, 6, &mut a)?)?;
        match a[3] {
            Arg::U32(n) => Ok(n as usize),
            _ => Err(""),
        }
    }
}

const READ: u32 = 0x1000 | 0x100 | 0x10000;
const WRITE: u32 = 0x2000 | 0x30;
const LOOK: u32 = 1;

pub fn list(p: &str) -> R<Vec<VEntry>> {
    if p.trim_matches('/').is_empty() {
        let v = with(|d| d.shares())?;
        return Ok(v.into_iter().map(|(_, name)| VEntry { name, is_dir: true, size: 0, perm: None, owner: None, modified: 0 }).collect());
    }
    with(|d| {
        d.within(p, |d, root, path| {
            let (h, _) = d.open(root, path, READ | 4)?;
            let mask = text(&alloc::format!("{}/*", path.trim_end_matches('/')));
            let mut out = Vec::new();
            let mut b = vec![0u8; CHUNK];
            let id = d.folders;
            loop {
                let mut a = [Arg::U32(root), Arg::U64(h), Arg::U32(0), Arg::U32(CHUNK as u32), Arg::In(&mask), Arg::Out(&mut b), Arg::U32(0), Arg::U32(0)];
                let rc = d.call(id, 8, &mut a);
                let (Arg::U32(n), Arg::U32(files)) = (&a[3], &a[7]) else { break };
                let (n, files) = ((*n as usize).min(CHUNK), *files);
                if !matches!(rc, Ok(0..)) || files == 0 {
                    break;
                }
                let mut o = 0;
                for _ in 0..files {
                    // Informazioni, nome breve (2 + 28 byte), nome.
                    let at = o + INFO + 30;
                    if at + 4 > n {
                        break;
                    }
                    let (room, len) = (u16::from_le_bytes([b[at], b[at + 1]]) as usize, u16::from_le_bytes([b[at + 2], b[at + 3]]) as usize);
                    let name = String::from_utf8_lossy(&b[at + 4..(at + 4 + len).min(n)]).into_owned();
                    let (modified, size, is_dir) = info(&b[o..o + INFO]);
                    if name != "." && name != ".." {
                        out.push(VEntry { name, is_dir, size, perm: None, owner: None, modified });
                    }
                    o = at + 4 + room;
                }
            }
            d.close(root, h);
            Ok(out)
        })
    })
}

/// Dimensione di un file, o None se e' una cartella.
fn size(p: &str) -> R<Option<u64>> {
    with(|d| d.within(p, |d, root, path| d.open(root, path, LOOK).map(|(_, i)| info(&i)))).map(|(_, size, dir)| (!dir).then_some(size))
}

pub fn read(p: &str) -> R<Vec<u8>> {
    let size = size(p)?.ok_or("e' una cartella")? as usize;
    let mut v = vec![0u8; size];
    let mut o = 0;
    while o < size {
        let end = (o + CHUNK).min(size);
        let n = read_at(p, o as u64, &mut v[o..end])?;
        if n == 0 {
            break;
        }
        o += n;
    }
    v.truncate(o);
    Ok(v)
}

fn read_at(p: &str, at: u64, b: &mut [u8]) -> R<usize> {
    with(|d| {
        d.within(p, |d, root, path| {
            let (h, _) = d.open(root, path, READ)?;
            let mut o = 0;
            let mut r = Ok(());
            while o < b.len() {
                let end = (o + CHUNK).min(b.len());
                match d.read(root, h, at + o as u64, &mut b[o..end]) {
                    Ok(0) => break,
                    Ok(n) => o += n,
                    Err(e) => {
                        r = Err(e);
                        break;
                    }
                }
            }
            d.close(root, h);
            r.map(|_| o)
        })
    })
}

pub fn write(p: &str, data: &[u8]) -> R<()> {
    with(|d| {
        d.within(p, |d, root, path| {
            let (h, _) = d.open(root, path, WRITE)?;
            let mut o = 0;
            let mut r = Ok(());
            while o < data.len() && r.is_ok() {
                match d.write(root, h, o as u64, &data[o..(o + CHUNK).min(data.len())]) {
                    Ok(0) => r = Err("scrittura non riuscita"),
                    Ok(n) => o += n,
                    Err(e) => r = Err(e),
                }
            }
            d.close(root, h);
            r
        })
    })
}

pub fn mkdir(p: &str) -> R<()> {
    with(|d| {
        d.within(p, |d, root, path| {
            let (h, _) = d.open(root, path, 4 | 0x10 | 0x1000)?;
            d.close(root, h);
            Ok(())
        })
    })
}

pub fn remove(p: &str) -> R<()> {
    let dir = size(p)?.is_none();
    with(|d| {
        d.within(p, |d, root, path| {
            let id = d.folders;
            check(d.call(id, 11, &mut [Arg::U32(root), Arg::In(&text(path)), Arg::U32(1 + dir as u32)])?)
        })
    })
}

pub fn rename(p: &str, name: &str) -> R<()> {
    let dir = size(p)?.is_none();
    with(|d| {
        d.within(p, |d, root, path| {
            let to = alloc::format!("{}/{name}", path.rsplit_once('/').map(|x| x.0).unwrap_or(""));
            let id = d.folders;
            check(d.call(id, 14, &mut [Arg::U32(root), Arg::In(&text(path)), Arg::In(&text(&to)), Arg::U32(1 + dir as u32)])?)
        })
    })
}

/// Un file condiviso letto a pezzi dai programmi.
struct Remote {
    path: String,
    size: u64,
}

pub fn open(p: &str) -> R<(u64, alloc::sync::Arc<dyn crate::block::BlockDev>)> {
    let size = size(p)?.ok_or("e' una cartella")?;
    Ok((size, alloc::sync::Arc::new(Remote { path: String::from(p), size })))
}

impl crate::block::BlockDev for Remote {
    fn sectors(&self) -> u64 {
        self.size.div_ceil(512)
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        let n = read_at(&self.path, lba * 512, buf)?;
        buf[n..].fill(0);
        Ok(())
    }
    fn write(&self, _: u64, _: &[u8]) -> R<()> {
        Err("sola lettura")
    }
}
