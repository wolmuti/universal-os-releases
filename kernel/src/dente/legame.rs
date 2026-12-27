//! Il Bluetooth attaccato al resto del sistema: messaggi, chiavi sul disco, tasti, puntatori e suono.

use super::{Addr, Event, Stack};
use crate::audio;
use crate::ospite::Pointer;
use crate::ufs::ROOT_CRED;
use crate::usb::{hid, radio};
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub use super::{Device, Question, What};

/// Le chiavi valgono per tutto il computer: la tastiera deve scrivere anche la password d'ingresso.
const FILE: &str = "/config/bluetooth.txt";

static STACK: Mutex<Stack> = Mutex::new(Stack::new());
static INBOX: Mutex<VecDeque<Vec<u8>>> = Mutex::new(VecDeque::new());
static HANDS: Mutex<Vec<Hand>> = Mutex::new(Vec::new());
static READY: AtomicBool = AtomicBool::new(false);
static ENDED: AtomicBool = AtomicBool::new(false);
static SAVE: AtomicBool = AtomicBool::new(false);
static CHANGED: AtomicBool = AtomicBool::new(false);

/// Il desktop guarda qui mentre disegna: mai farsi interrompere tenendo il blocco.
fn stack<T>(f: impl FnOnce(&mut Stack) -> T) -> T {
    without_interrupts(|| f(&mut STACK.lock()))
}

/// Un mouse, una tastiera o tutt'e due.
struct Hand {
    addr: Addr,
    mouse: Option<hid::Map>,
    keys: Option<hid::Keys>,
}

/// Un messaggio che riguarda la porta USB e non il Bluetooth.
fn usb(m: &[u8]) -> bool {
    matches!(m.first(), Some(b'P' | b'C' | b'T' | b'X'))
}
/// Un messaggio del programma dei driver.
pub fn message(m: Vec<u8>) {
    without_interrupts(|| {
        let mut q = INBOX.lock();
        if q.len() < 1024 {
            q.push_back(m);
        }
    });
}
/// Il programma si e' chiuso.
pub fn down() {
    without_interrupts(|| INBOX.lock().clear());
    ENDED.store(true, Ordering::Release);
}

fn load() {
    let raw = crate::vfs::with(|v| v.system.as_ref().and_then(|f| f.read(FILE, ROOT_CRED).ok())).unwrap_or_default();
    let text = String::from_utf8_lossy(&raw);
    let key = crate::random::u64() as u32;
    stack(|s| {
        s.want = !text.starts_with("spento");
        s.load(&text.lines().skip(1).collect::<Vec<_>>());
        s.named("Universal OS", key);
    });
}
/// Una radio che da un pezzo non risponde si riprova, poche volte.
fn revive() {
    static SINCE: AtomicU64 = AtomicU64::new(0);
    static TRIES: AtomicU64 = AtomicU64::new(0);
    let now = crate::interrupts::uptime_ms();
    if !radio::present() || !crate::schede::running() {
        SINCE.store(now, Ordering::Relaxed);
        TRIES.store(0, Ordering::Relaxed);
    } else if stack(|s| s.present()) {
        SINCE.store(now, Ordering::Relaxed);
    } else if TRIES.load(Ordering::Relaxed) < 3 && now > SINCE.load(Ordering::Relaxed) + 10_000 {
        SINCE.store(now, Ordering::Relaxed);
        TRIES.fetch_add(1, Ordering::Relaxed);
        crate::serial_log(format_args!("[bluetooth] la radio non risponde, riprovo"));
        radio::again();
    }
}

/// Dal ciclo principale, senza altri blocchi: il suono e il disegno del Pannello.
pub fn settle() {
    revive();
    if READY.load(Ordering::Relaxed) && sound() {
        // Un pacchetto di musica passa dal programma e torna qui a pezzi: a un passo per giro non
        // basterebbe il tempo. Si aspetta dormendo, per poco.
        let from = crate::time::mono_ns();
        let mut last = from;
        loop {
            let ours = without_interrupts(|| {
                let mut q = INBOX.lock();
                let (ours, rest): (VecDeque<Vec<u8>>, _) = core::mem::take(&mut *q).into_iter().partition(|m| usb(m));
                *q = rest;
                ours
            });
            ours.iter().for_each(|m| radio::message(m));
            radio::tick();
            crate::smp::with_bkl(crate::schede::wake);
            let now = crate::time::mono_ns();
            if !ours.is_empty() || radio::lively() {
                last = now;
            }
            if now > last + 4_000_000 || now > from + 12_000_000 {
                break;
            }
            crate::process::relax();
        }
    }
    if CHANGED.swap(false, Ordering::AcqRel) {
        crate::gui::sound_changed(crate::smp::with_bkl(audio::name));
    }
}
/// Salva le chiavi. Dal ciclo principale, senza altri blocchi.
pub fn save() {
    if !SAVE.swap(false, Ordering::AcqRel) {
        return;
    }
    let text = stack(|s| [&[String::from(if s.want { "acceso" } else { "spento" })][..], &s.lines()].concat().join("\n"));
    let r = crate::vfs::with(|v| {
        let f = v.system.as_mut().ok_or("sistema non montato")?;
        f.write(FILE, ROOT_CRED, text.as_bytes())?;
        f.chmod(FILE, 0o600, ROOT_CRED)
    });
    if let Err(e) = r {
        crate::serial_log(format_args!("[bluetooth] {e}"));
    }
}

/// Dal ciclo principale, che tiene il blocco del desktop: i movimenti finiscono in `out`, i tasti nella coda della tastiera.
pub fn tick(out: &mut Vec<Pointer>) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    // Chi aspetta qualcosa fa girare il ciclo principale, e tornerebbe qui.
    if !BUSY.swap(true, Ordering::AcqRel) {
        turn(out);
        BUSY.store(false, Ordering::Release);
    }
}

fn turn(out: &mut Vec<Pointer>) {
    radio::tick();
    let ended = ENDED.swap(false, Ordering::AcqRel);
    let mail: VecDeque<Vec<u8>> = without_interrupts(|| core::mem::take(&mut *INBOX.lock()));
    let mut hands = HANDS.lock();
    hands.iter_mut().filter_map(|h| h.keys.as_mut()).for_each(|k| k.again());
    if !READY.load(Ordering::Relaxed) && mail.is_empty() {
        return;
    }
    let now = crate::interrupts::uptime_ms();
    if ended {
        stack(|s| s.down());
    }
    for m in mail {
        if usb(&m) {
            radio::message(&m);
            continue;
        }
        if !READY.swap(true, Ordering::AcqRel) {
            load();
        }
        stack(|s| s.hear(&m, now));
    }
    radio::tick();
    if !READY.load(Ordering::Relaxed) {
        return;
    }
    let (mail, events) = stack(|s| {
        s.tick(now);
        (core::mem::take(&mut s.out), core::mem::take(&mut s.events))
    });
    mail.into_iter().for_each(crate::schede::usb_send);
    for e in events {
        match e {
            Event::Change => CHANGED.store(true, Ordering::Release),
            Event::Save => SAVE.store(true, Ordering::Release),
            Event::Input(addr, desc) => {
                hands.retain(|h| h.addr != addr);
                let h = Hand { addr, mouse: hid::layout(&desc), keys: hid::Keys::new(&desc) };
                crate::serial_log(format_args!("[bluetooth] pronto: puntatore {}, tasti {}", h.mouse.is_some(), h.keys.is_some()));
                hands.push(h);
            }
            Event::Report(a, r) => {
                if let Some(h) = hands.iter_mut().find(|h| h.addr == a) {
                    if let Some(m) = &h.mouse {
                        out.extend(m.pointer(&r));
                    }
                    if let Some(k) = &mut h.keys {
                        k.report(&r);
                    }
                }
            }
            Event::Gone(a) => {
                hands.iter_mut().filter(|h| h.addr == a).filter_map(|h| h.keys.as_mut()).for_each(|k| k.release());
                hands.retain(|h| h.addr != a);
            }
            // I tasti delle cuffie diventano quelli multimediali di una tastiera.
            Event::Key(k) => {
                let u = match k {
                    0x41 => 0xE9,
                    0x42 => 0xEA,
                    0x43 => 0xE2,
                    0x44 | 0x46 => 0xCD,
                    0x45 => 0xB7,
                    0x4B => 0xB5,
                    0x4C => 0xB6,
                    _ => continue,
                };
                hid::media(u, true);
                hid::media(u, false);
            }
        }
    }
}

/// Vero se e' partita della musica. Le cuffie collegate prendono il posto della scheda audio; il tempo lo diamo noi.
fn sound() -> bool {
    /// Da quando si suona e quante coppie di campioni sono gia' partite.
    static CLOCK: Mutex<Option<(u64, u64)>> = Mutex::new(None);
    /// Un po' d'anticipo, per i momenti in cui il computer e' occupato.
    const EARLY: u64 = 2400;
    let mut clock = CLOCK.lock();
    let name = stack(|s| s.speaker());
    audio::air(name.as_deref());
    if name.is_none() || !audio::air_running() {
        *clock = None;
        stack(|s| s.idle());
        return false;
    }
    if !stack(|s| s.wake()) {
        return false;
    }
    let now = crate::time::mono_ns();
    let (from, sent) = clock.get_or_insert((now, 0));
    let due = (now - *from) * 48 / 1_000_000 + EARLY;
    let n = due.saturating_sub(*sent).min(4800) as usize;
    if n < 128 {
        return false;
    }
    let pcm = audio::air_take(n);
    if pcm.is_empty() {
        // Il programma e' rimasto indietro: si riparte da adesso.
        *clock = None;
        return false;
    }
    *sent += pcm.len() as u64 / 2;
    if due > *sent + 9600 {
        *clock = None;
    }
    let mail = stack(|s| {
        s.feed(&pcm);
        core::mem::take(&mut s.out)
    });
    let any = !mail.is_empty();
    mail.into_iter().for_each(crate::schede::usb_send);
    any
}

// ---------------- per il desktop ----------------

#[derive(Clone)]
pub struct View {
    pub on: bool,
    pub seeking: bool,
    pub devices: Vec<Device>,
    pub question: Option<Question>,
}

/// None: nessuna radio, o non ancora pronta.
pub fn view() -> Option<View> {
    let mut v = stack(|s| {
        let devices = s.devices.iter().filter(|d| d.paired || !d.name.is_empty() && (d.what.useful() || d.busy)).cloned().collect();
        s.present().then(|| View { on: s.on, seeking: s.seeking, devices, question: s.question.clone() })
    })?;
    // Prima quelli abbinati, poi i piu' vicini.
    v.devices.sort_by_key(|d| (!d.paired, -(d.rssi as i32).max(-127)));
    Some(v)
}
/// Una radio c'e', anche se i driver la stanno ancora preparando.
pub fn starting() -> bool {
    radio::present()
}

pub fn power(on: bool) {
    stack(|s| s.power(on));
    SAVE.store(true, Ordering::Release);
}
pub fn seek() {
    stack(|s| s.seek());
}
pub fn pair(a: Addr) {
    stack(|s| s.pair(a));
}
pub fn stop(a: Addr) {
    stack(|s| s.stop(a, ""));
}
pub fn answer(yes: bool, number: &str) {
    stack(|s| s.answer(yes, number));
}
pub fn forget(a: Addr) {
    stack(|s| s.forget(a));
}
pub fn connect(a: Addr) {
    stack(|s| s.connect(a));
}
pub fn disconnect(a: Addr) {
    stack(|s| s.disconnect(a));
}
