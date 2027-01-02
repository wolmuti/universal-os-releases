//! Lettore dello schermo: dice a voce quello che sta sotto il puntatore o nel riquadro scelto con Tab, il
//! titolo della finestra che viene davanti e gli avvisi. La voce e' quella di espeak-ng (dallo Store): il
//! sistema gli passa il testo, lui scrive un file WAV e il sistema lo fa sentire dalla scheda audio.
//! Legge solo le finestre del sistema: di un programma dice il titolo.
use crate::fs::{self, Node};
use crate::{file, launch, smp};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use spin::Mutex;

/// Acceso mentre una finestra si ridisegna: le scritte finiscono in `HEARD` con il loro posto.
pub static LISTEN: AtomicBool = AtomicBool::new(false);
static HEARD: Mutex<Vec<(i32, i32, String)>> = Mutex::new(Vec::new());
/// La prossima frase da dire: una nuova prende il posto di quella che aspetta.
static NEXT: Mutex<Option<String>> = Mutex::new(None);
static JOB: Mutex<Option<(u32, Arc<Node>, bool)>> = Mutex::new(None);
static TURN: AtomicU32 = AtomicU32::new(0);
const PROGRAM: &str = "/usr/bin/espeak-ng";

fn quiet<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(target_arch = "x86_64")]
    return x86_64::instructions::interrupts::without_interrupts(f);
    #[cfg(not(target_arch = "x86_64"))]
    f()
}

pub fn heard(x: i32, y: i32, s: &str) {
    if s.chars().any(|c| c.is_alphanumeric()) {
        quiet(|| HEARD.lock().push((x, y, s.into())));
    }
}

pub fn begin() {
    quiet(|| HEARD.lock().clear());
    LISTEN.store(true, Relaxed);
}

pub fn end() -> Vec<(i32, i32, String)> {
    LISTEN.store(false, Relaxed);
    quiet(|| core::mem::take(&mut *HEARD.lock()))
}

/// La voce e' installata?
pub fn ready() -> bool {
    smp::with_bkl(|| fs::ready() && fs::lookup(PROGRAM).is_some())
}

/// Dice una frase, lasciando perdere quella di prima. Non fa niente se il lettore e' spento.
pub fn say(text: &str) {
    if !crate::settings::reader() {
        return;
    }
    let s: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(600).collect();
    if !s.is_empty() {
        quiet(|| *NEXT.lock() = Some(s));
    }
}

/// Smette di parlare.
pub fn hush() {
    quiet(|| {
        *NEXT.lock() = None;
        if let Some(j) = JOB.lock().as_mut() {
            j.2 = true;
        }
    });
    crate::audio::play(Vec::new());
}

fn voice() -> &'static str {
    match crate::lingua::short() {
        "it" => "it",
        "fr" => "fr",
        "pt" => "pt-pt",
        "es" => "es",
        _ => "en-gb",
    }
}

/// Dal giro principale: avvia la voce per la frase che aspetta e fa sentire quella pronta.
pub fn tick() {
    let done = quiet(|| {
        let mut g = JOB.lock();
        match g.as_ref() {
            Some(j) => launch::exit_code(j.0).map(|c| (c, g.take().unwrap())),
            None => None,
        }
    });
    if let Some((code, (_, node, stale))) = done {
        let waiting = quiet(|| NEXT.lock().is_some());
        if code == 0 && !stale && !waiting {
            if let Ok(v) = smp::with_bkl(|| node.bytes()).map_err(|_| ()).and_then(|b| crate::gui::unwav(&b).map_err(|_| ())) {
                crate::audio::play(v);
            }
        }
    }
    if quiet(|| JOB.lock().is_some()) {
        // Una frase nuova mentre la voce lavora: quella in corso non si fara' sentire.
        if quiet(|| NEXT.lock().is_some()) {
            quiet(|| {
                if let Some(j) = JOB.lock().as_mut() {
                    j.2 = true;
                }
            });
        }
        return;
    }
    let Some(text) = quiet(|| NEXT.lock().take()) else { return };
    if !ready() {
        return;
    }
    crate::audio::play(Vec::new());
    let path = alloc::format!("/run/lettore-{}.wav", TURN.fetch_add(1, Relaxed) % 4);
    smp::with_bkl(|| fs::put_file(&path, b"", 0o600));
    let Some(node) = smp::with_bkl(|| fs::lookup(&path)) else { return };
    let out = file::File::new(file::FileKind::Node(node.clone()), file::O_RDWR | file::O_APPEND);
    // Il testo passa come un solo argomento dopo «--»: non puo' diventare un'opzione ne' un comando.
    let argv = ["espeak-ng", "-v", voice(), "-s", "160", "--stdout", "--", text.as_str()];
    if let Ok(pid) = launch::start(&argv, "/", Some(out), None, &[], 65534) {
        quiet(|| *JOB.lock() = Some((pid, node, false)));
    }
}
