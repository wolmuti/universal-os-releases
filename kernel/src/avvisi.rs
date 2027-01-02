//! Centro notifiche: gli avvisi del sistema, dei programmi e delle app restano qui finche' non si cancellano.
//! Tutto sta in memoria: allo spegnimento l'elenco si svuota, e niente lascia il computer.
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

#[derive(Clone)]
pub struct Notice {
    /// Ora e minuti, gia' scritti.
    pub time: String,
    /// Chi l'ha mandato; vuoto per il sistema.
    pub from: String,
    pub text: String,
}

struct State {
    list: Vec<Notice>,
    unread: usize,
    quiet: bool,
}
static ST: Mutex<State> = Mutex::new(State { list: Vec::new(), unread: 0, quiet: false });
const MAX: usize = 40;

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut ST.lock()))
}

/// Aggiunge un avviso. Due uguali di fila contano una volta sola.
pub fn add(from: &str, text: &str) {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
    if text.is_empty() {
        return;
    }
    let from: String = from.chars().take(40).collect();
    crate::parla::say(&alloc::format!("{from}. {text}"));
    let now = crate::time::now_local();
    let time = alloc::format!("{:02}:{:02}", now.hour, now.minute);
    with(|s| {
        if s.list.last().is_some_and(|n| n.text == text && n.from == from) {
            return;
        }
        if s.list.len() >= MAX {
            s.list.remove(0);
        }
        s.list.push(Notice { time, from, text });
        s.unread += 1;
    });
}

/// Gli avvisi dal piu' recente, quanti non sono stati visti, e se e' acceso "Non disturbare".
pub fn state() -> (Vec<Notice>, usize, bool) {
    with(|s| (s.list.iter().rev().cloned().collect(), s.unread, s.quiet))
}

pub fn unread() -> usize {
    with(|s| s.unread)
}

pub fn quiet() -> bool {
    with(|s| s.quiet)
}

pub fn seen() {
    with(|s| s.unread = 0);
}

pub fn clear() {
    with(|s| (s.list.clear(), s.unread = 0));
}

/// Toglie l'avviso numero `i`, contando dal piu' recente.
pub fn remove(i: usize) {
    with(|s| {
        if i < s.list.len() {
            let k = s.list.len() - 1 - i;
            s.list.remove(k);
        }
    });
}

pub fn toggle_quiet() {
    with(|s| s.quiet = !s.quiet);
}
