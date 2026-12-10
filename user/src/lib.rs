//! Libreria di sistema minima per i programmi utente nativi di OS Universale.
//! Le chiamate di sistema usano "int 0x80": rax = numero, rdi/rsi = argomenti.

#![no_std]

use core::arch::asm;
use core::fmt::{self, Write};

pub const WRITE: u64 = 0;
pub const EXIT: u64 = 1;
pub const YIELD: u64 = 2;
pub const SLEEP: u64 = 3;
pub const GETPID: u64 = 4;
pub const UPTIME: u64 = 5;

#[inline(always)]
pub fn syscall(n: u64, a0: u64, a1: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("int 0x80", inlateout("rax") n => ret, in("rdi") a0, in("rsi") a1, options(nostack));
    }
    ret
}

pub fn write(s: &str) {
    syscall(WRITE, s.as_ptr() as u64, s.len() as u64);
}

pub fn exit(code: i64) -> ! {
    syscall(EXIT, code as u64, 0);
    loop {}
}

pub fn sleep_ms(ms: u64) {
    syscall(SLEEP, ms, 0);
}

pub fn yield_now() {
    syscall(YIELD, 0, 0);
}

pub fn getpid() -> u64 {
    syscall(GETPID, 0, 0)
}

pub fn uptime_ms() -> u64 {
    syscall(UPTIME, 0, 0)
}

/// Buffer di formattazione su stack: una sola syscall per riga.
pub struct Line {
    buf: [u8; 256],
    len: usize,
}

impl Line {
    pub const fn new() -> Self {
        Line { buf: [0; 256], len: 0 }
    }
    pub fn flush(&mut self) {
        if let Ok(s) = core::str::from_utf8(&self.buf[..self.len]) {
            write(s);
        }
        self.len = 0;
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &b in s.as_bytes() {
            if self.len == self.buf.len() {
                self.flush();
            }
            self.buf[self.len] = b;
            self.len += 1;
        }
        Ok(())
    }
}

#[macro_export]
macro_rules! println {
    ($($arg:tt)*) => {{
        let mut l = $crate::Line::new();
        let _ = core::fmt::Write::write_fmt(&mut l, format_args!($($arg)*));
        let _ = core::fmt::Write::write_str(&mut l, "\n");
        l.flush();
    }};
}

#[macro_export]
macro_rules! entry {
    ($main:path) => {
        #[unsafe(no_mangle)]
        #[unsafe(link_section = ".text._start")]
        pub extern "C" fn _start() -> ! {
            let code: i64 = $main();
            $crate::exit(code)
        }

        #[panic_handler]
        fn panic(info: &core::panic::PanicInfo) -> ! {
            $crate::println!("panico nel programma: {}", info);
            $crate::exit(-1)
        }
    };
}
