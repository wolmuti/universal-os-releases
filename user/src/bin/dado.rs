//! Lancia tre dadi usando il tempo come seme.
#![no_std]
#![no_main]

use user::println;

fn main() -> i64 {
    let mut x = user::uptime_ms().wrapping_mul(6364136223846793005).wrapping_add(user::getpid() * 1442695040888963407) | 1;
    let mut tot = 0;
    for i in 1..=3 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let d = x % 6 + 1;
        tot += d;
        println!("Dado {}: {}", i, d);
        user::sleep_ms(300);
    }
    println!("Totale: {}", tot);
    0
}

user::entry!(main);
