//! Mostra da quanto tempo e' acceso il sistema, una volta al secondo per 10 secondi.
#![no_std]
#![no_main]

use user::println;

fn main() -> i64 {
    for _ in 0..10 {
        let s = user::uptime_ms() / 1000;
        println!("Acceso da {:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60);
        user::sleep_ms(1000);
    }
    0
}

user::entry!(main);
