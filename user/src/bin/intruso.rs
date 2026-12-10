//! Prova di sicurezza: tenta di leggere la memoria del kernel. Deve essere fermato.
#![no_std]
#![no_main]

use user::println;

fn main() -> i64 {
    println!("[pid {}] provo a leggere la memoria del kernel...", user::getpid());
    let kernel = 0xffff_ffff_8000_0000u64 as *const u64;
    let v = unsafe { core::ptr::read_volatile(kernel) };
    println!("ERRORE: ho letto {:#x}, la protezione non funziona!", v);
    1
}

user::entry!(main);
