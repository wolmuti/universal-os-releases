//! Casse e cuffie USB (classe audio 1, quella di quasi tutte le cuffie e le casse col cavo USB).
//! Il suono del computer passa da loro finche' sono attaccate; staccate, torna alla scheda.
//! Solo uscita, 16 bit a 48 kHz, solo su controller USB 3 (xHCI).

use super::{Endpoint, Face, Handle};
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

/// Millesimi di secondo di suono tenuti in coda nel controller.
const QUEUE: usize = 40;

pub struct Sound {
    dev: Handle,
    name: String,
    face: u8,
    alt: u8,
    ep: Endpoint,
    channels: u8,
    pipe: Option<usize>,
}

static NOW: Mutex<Option<Sound>> = Mutex::new(None);
/// Da dire alla scrivania al prossimo giro: chi attacca e stacca gira mentre la scrivania e' occupata.
static TELL: Mutex<Option<Option<String>>> = Mutex::new(None);

fn tell(name: Option<String>) {
    x86_64::instructions::interrupts::without_interrupts(|| *TELL.lock() = Some(name));
}

fn now<T>(f: impl FnOnce(&mut Option<Sound>) -> T) -> T {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut NOW.lock()))
}

pub fn name() -> Option<String> {
    now(|s| s.as_ref().filter(|s| s.pipe.is_some()).map(|s| s.name.clone()))
}

/// Cerca un'uscita che sappiamo usare: campioni a 16 bit, una o due voci, 48 kHz.
pub(super) fn know(dev: Handle, name: &str, all: &[Face]) -> Option<Sound> {
    for f in all.iter().filter(|f| (f.class, f.sub) == (1, 2) && f.alt != 0 && f.proto == 0) {
        let Some(ep) = f.eps.iter().find(|e| e.kind == 1 && e.addr & 0x80 == 0) else { continue };
        // Le descrizioni della classe: cerca il "formato di tipo I".
        let mut at = 0;
        while let Some(&n) = f.own.get(at).filter(|n| **n > 2) {
            let d = &f.own[at..(at + n as usize).min(f.own.len())];
            at += n as usize;
            if d.len() < 8 || d[2] != 2 || d[3] != 1 {
                continue;
            }
            let (channels, bytes, bits, kinds) = (d[4], d[5], d[6], d[7] as usize);
            let hz = |i: usize| d.get(i..i + 3).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], 0]));
            let ok = if kinds == 0 { hz(8) <= 48000 && 48000 <= hz(11) } else { (0..kinds).any(|k| hz(8 + k * 3) == 48000) };
            if matches!(channels, 1 | 2) && bytes == 2 && bits == 16 && ok && ep.size as usize >= 48 * 2 * channels as usize {
                return Some(Sound { dev, name: name.into(), face: f.number, alt: f.alt, ep: *ep, channels, pipe: None });
            }
        }
    }
    None
}

pub(super) fn add(mut s: Sound) {
    if now(|n| n.is_some()) {
        return;
    }
    // Sceglie la forma con il canale del suono e dice la frequenza (chi ne ha una sola puo' rifiutare).
    if s.dev.control([0x01, 0x0B, s.alt, 0, s.face, 0, 0, 0], &mut []).is_none() {
        return;
    }
    let mut hz = [0x80, 0xBB, 0x00];
    let _ = s.dev.control([0x22, 0x01, 0x00, 0x01, s.ep.addr, 0, 3, 0], &mut hz);
    s.pipe = s.dev.gush(&s.ep);
    if s.pipe.is_none() {
        crate::serial_log(format_args!("[usb] {}: suono non avviato (controller non adatto)", s.name));
        let _ = s.dev.control([0x01, 0x0B, 0, 0, s.face, 0, 0, 0], &mut []);
        return;
    }
    crate::serial_log(format_args!("[usb] suono: {} ({} voci)", s.name, s.channels));
    let label = if s.name.is_empty() { String::from("USB") } else { s.name.clone() };
    now(|n| *n = Some(s));
    crate::audio::air(Some(&label));
    tell(Some(label));
}

pub(super) fn gone(h: Handle) {
    if now(|n| n.as_ref().is_some_and(|s| s.dev == h)) {
        now(|n| *n = None);
        crate::audio::air(None);
        tell(None);
    }
}

/// Dal ciclo principale: tiene piena la coda, un pacchetto per ogni millesimo di secondo.
pub fn tick() {
    if let Some(name) = x86_64::instructions::interrupts::without_interrupts(|| TELL.lock().take()) {
        // Senza casse USB si torna alla scheda del computer, se c'e'.
        crate::gui::sound_changed(name.or_else(|| crate::smp::with_bkl(crate::audio::name)));
    }
    let Some((dev, pipe, channels)) = now(|n| n.as_ref().and_then(|s| Some((s.dev, s.pipe?, s.channels)))) else { return };
    let Some(queued) = dev.feed(pipe, &[]) else { return };
    let want = QUEUE.saturating_sub(queued);
    if want == 0 {
        return;
    }
    // Quello che i programmi hanno scritto; il resto e' silenzio, cosi' il tempo non si ferma.
    let mut pcm = crate::audio::air_take(want * 48);
    pcm.resize(want * 96, 0);
    let mut packet = [0u8; 192];
    for ms in pcm.chunks(96) {
        let n = if channels == 2 {
            for (o, s) in packet.chunks_mut(2).zip(ms) {
                o.copy_from_slice(&s.to_le_bytes());
            }
            192
        } else {
            for (o, s) in packet.chunks_mut(2).zip(ms.chunks(2)) {
                o.copy_from_slice(&(((s[0] as i32 + s[1] as i32) / 2) as i16).to_le_bytes());
            }
            96
        };
        if dev.feed(pipe, &packet[..n]).is_none() {
            break;
        }
    }
}
