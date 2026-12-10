//! Primo programma utente: saluta e termina.
#![no_std]
#![no_main]

use user::println;

fn main() -> i64 {
    println!("Ciao dallo spazio utente! Sono il processo {} e giro in ring 3.", user::getpid());
    0
}

user::entry!(main);
