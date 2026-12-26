//! Stampanti e scanner USB. Quelli degli ultimi anni parlano HTTP sul cavo come in rete ("IPP over
//! USB", AirPrint e Mopria); alle altre si manda il documento gia' pronto nel linguaggio che
//! dichiarano di capire.

use super::{Endpoint, Fault, Handle};
use crate::audio::low;
use crate::paging::phys_to_virt;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

/// Due canali di un'interfaccia.
pub struct Chan {
    pub face: u8,
    pub input: usize,
    pub output: usize,
    pub ends: (u8, u8),
    /// Il pacchetto piu' grande in arrivo.
    pub packet: usize,
    pub busy: AtomicBool,
}

pub struct Paper {
    pub dev: Handle,
    pub name: String,
    pub ids: (u16, u16),
    /// Canali HTTP.
    pub http: Vec<Chan>,
    /// Il canale di una stampante all'antica e cio' che dice di se'.
    pub raw: Option<Chan>,
    pub says: String,
}

static LIST: Mutex<Vec<Arc<Paper>>> = Mutex::new(Vec::new());
const ORDER: usize = 4;
const PIECE: usize = 4096 << ORDER;
const E_GONE: &str = "la stampante USB non e' collegata o e' spenta";
const E_BUSY: &str = "la stampante USB sta gia' facendo un altro lavoro";
const E_MUTE: &str = "la stampante USB non risponde";

pub fn list() -> Vec<Arc<Paper>> {
    x86_64::instructions::interrupts::without_interrupts(|| LIST.lock().clone())
}
pub(super) fn add(p: Paper) {
    let p = Arc::new(p);
    crate::serial_log(format_args!("[usb] stampante {}: {} canali HTTP, {}", p.name, p.http.len(), if p.raw.is_some() { p.says.as_str() } else { "" }));
    x86_64::instructions::interrupts::without_interrupts(|| LIST.lock().push(p.clone()));
    crate::servizi::push(crate::servizi::Job::UsbPrinter(p));
}
pub(super) fn gone(dev: Handle) {
    x86_64::instructions::interrupts::without_interrupts(|| LIST.lock().retain(|p| p.dev != dev));
}

/// Il nome con cui una stampante USB sta nell'elenco: resta uguale quando si stacca e si riattacca.
pub fn address(p: &Paper) -> String {
    alloc::format!("usb-{:04x}-{:04x}", p.ids.0, p.ids.1)
}
pub fn find(host: &str) -> Result<Arc<Paper>, String> {
    list().into_iter().find(|p| address(p) == host).ok_or_else(|| E_GONE.into())
}

/// Dati verso e da un canale, con il desktop che continua a girare.
pub struct Line {
    p: Arc<Paper>,
    /// Numero del canale HTTP, o quello all'antica.
    c: Option<usize>,
    page: u64,
    got: Vec<u8>,
    used: usize,
}

impl Line {
    pub fn http(host: &str) -> Result<Line, String> {
        let p = find(host)?;
        let c = p.http.iter().position(|c| !c.busy.swap(true, Ordering::AcqRel)).ok_or(E_BUSY)?;
        Line::new(p, Some(c))
    }
    pub fn raw(host: &str) -> Result<Line, String> {
        let p = find(host)?;
        if p.raw.as_ref().is_none_or(|c| c.busy.swap(true, Ordering::AcqRel)) {
            return Err(E_BUSY.into());
        }
        Line::new(p, None)
    }
    fn new(p: Arc<Paper>, c: Option<usize>) -> Result<Line, String> {
        // Se la memoria manca il canale si libera da solo quando `l` sparisce.
        let mut l = Line { p, c, page: 0, got: Vec::new(), used: 0 };
        l.page = low(ORDER).ok_or("memoria insufficiente")?;
        Ok(l)
    }
    fn chan(&self) -> &Chan {
        match self.c {
            Some(i) => &self.p.http[i],
            None => self.p.raw.as_ref().unwrap(),
        }
    }

    fn pass(&self, read: bool, len: usize, ms: u64) -> Result<usize, Fault> {
        let c = self.chan();
        let (pipe, end) = if read { (c.input, c.ends.0) } else { (c.output, c.ends.1) };
        let from = crate::interrupts::uptime_ms();
        for again in 0..2 {
            self.p.dev.start(pipe, self.page, len);
            loop {
                match self.p.dev.done(pipe) {
                    Some(Err(Fault::Stall)) if again == 0 => {
                        self.p.dev.unhalt(pipe, end);
                        break;
                    }
                    Some(r) => return r,
                    None if crate::interrupts::uptime_ms() > from + ms => {
                        self.p.dev.cancel(pipe);
                        return Err(Fault::Broken);
                    }
                    None => {
                        crate::net::poll();
                        crate::gui::poll();
                        crate::process::relax();
                    }
                }
            }
        }
        Err(Fault::Stall)
    }

    pub fn send(&mut self, d: &[u8]) -> Result<(), String> {
        let most = self.p.dev.most().ok_or(E_GONE)?.min(PIECE);
        for d in d.chunks(most) {
            unsafe { core::ptr::copy_nonoverlapping(d.as_ptr(), phys_to_virt(self.page), d.len()) };
            // Una stampante senza carta o con la memoria piena fa aspettare anche a lungo.
            if self.pass(false, d.len(), 120_000) != Ok(d.len()) {
                return Err(E_MUTE.into());
            }
        }
        Ok(())
    }

    /// Un pacchetto alla volta: molte stampanti non segnano la fine quando i conti tornano pari.
    pub fn recv(&mut self, b: &mut [u8]) -> Result<usize, String> {
        while self.used == self.got.len() {
            let n = self.pass(true, self.chan().packet, 90_000).map_err(|_| E_MUTE)?;
            self.got.clear();
            self.used = 0;
            self.got.extend_from_slice(unsafe { core::slice::from_raw_parts(phys_to_virt(self.page), n) });
        }
        let n = b.len().min(self.got.len() - self.used);
        b[..n].copy_from_slice(&self.got[self.used..self.used + n]);
        self.used += n;
        Ok(n)
    }

    /// Che cosa manca a una stampante all'antica: senza carta, in errore.
    pub fn trouble(&self) -> Option<&'static str> {
        let mut s = [0u8];
        self.p.dev.control([0xA1, 1, 0, 0, self.chan().face, 0, 1, 0], &mut s).filter(|n| *n == 1)?;
        if s[0] & 0x20 != 0 {
            Some("la stampante e' senza carta")
        } else if s[0] & 0x08 == 0 {
            Some("la stampante segnala un problema: guarda le sue spie")
        } else {
            None
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if self.page != 0 {
            crate::memory::free_order(self.page, ORDER);
        }
        self.chan().busy.store(false, Ordering::Release);
    }
}

pub(super) fn chan(face: u8, input: usize, output: usize, i: &Endpoint, o: &Endpoint) -> Chan {
    Chan { face, input, output, ends: (i.addr, o.addr), packet: (i.size as usize).max(8), busy: AtomicBool::new(false) }
}
