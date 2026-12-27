//! Macro di stampa: ogni testo va sia sullo schermo sia sulla seriale.

use core::fmt::{Arguments, Write};
use x86_64::instructions::interrupts::without_interrupts;

/// Mentre c'e', raccoglie anche qui quello che si stampa (vedi `shell::ASKED`).
pub static TAPE: spin::Mutex<Option<alloc::string::String>> = spin::Mutex::new(None);

pub fn _print(args: Arguments) {
    without_interrupts(|| {
        if let Some(s) = TAPE.lock().as_mut().filter(|s| s.len() < 16_000) {
            let _ = s.write_fmt(args);
        }
        let _ = crate::serial::SERIAL.lock().write_fmt(args);
        if let Some(c) = crate::console::CONSOLE.lock().as_mut() {
            let _ = c.write_fmt(args);
        }
        crate::gui::TERM.store(true, core::sync::atomic::Ordering::Release);
    });
}

pub fn set_color(c: crate::console::Color) {
    without_interrupts(|| {
        if let Some(con) = crate::console::CONSOLE.lock().as_mut() {
            con.set_color(c);
        }
    });
}

#[macro_export]
macro_rules! kprint {
    ($($arg:tt)*) => ($crate::print::_print(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! kprintln {
    () => ($crate::kprint!("\n"));
    ($($arg:tt)*) => ($crate::kprint!("{}\n", format_args!($($arg)*)));
}

/// Stampa una riga di stato del boot: "[ OK ] messaggio".
pub fn status(ok: bool, msg: Arguments) {
    use crate::console::{ERR, FG, OK};
    kprint!("[");
    set_color(if ok { OK } else { ERR });
    kprint!("{}", if ok { " OK " } else { "FAIL" });
    set_color(FG);
    kprintln!("] {}", msg);
}
