//! Stampa le tabelline dall'1 al 10.
#![no_std]
#![no_main]

use user::println;

fn main() -> i64 {
    println!("Tabelline dall'1 al 10:");
    for a in 1..=10u32 {
        let mut l = user::Line::new();
        for b in 1..=10u32 {
            let _ = core::fmt::Write::write_fmt(&mut l, format_args!("{:>4}", a * b));
        }
        let _ = core::fmt::Write::write_str(&mut l, "\n");
        l.flush();
    }
    0
}

user::entry!(main);
