//! Conta fino a 5 dormendo un secondo tra un numero e l'altro: mostra il multitasking.
#![no_std]
#![no_main]

use user::println;

fn main() -> i64 {
    let pid = user::getpid();
    for i in 1..=5 {
        println!("[pid {}] contatore: {} di 5 (t = {} ms)", pid, i, user::uptime_ms());
        user::sleep_ms(1000);
    }
    0
}

user::entry!(main);
