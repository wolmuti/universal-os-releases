//! Lavoro di CPU senza mai cedere il controllo: lo scheduler deve comunque interromperlo.
#![no_std]
#![no_main]

use user::println;

fn main() -> i64 {
    let pid = user::getpid();
    let start = user::uptime_ms();
    let mut count = 0u64;
    let mut n = 2u64;
    while count < 100_000 {
        let mut prime = true;
        let mut d = 2;
        while d * d <= n {
            if n % d == 0 {
                prime = false;
                break;
            }
            d += 1;
        }
        if prime {
            count += 1;
        }
        n += 1;
    }
    println!("[pid {}] il 100000esimo numero primo e' {} (calcolato in {} ms)", pid, n - 1, user::uptime_ms() - start);
    0
}

user::entry!(main);
