//! Porta seriale COM1 (16550): log di debug visibile in QEMU, VirtualBox e VMware.

use core::fmt::{self, Write};
use spin::Mutex;
use x86_64::instructions::port::Port;

const COM1: u16 = 0x3F8;

pub struct Serial {
    ready: bool,
}

pub static SERIAL: Mutex<Serial> = Mutex::new(Serial { ready: false });

impl Serial {
    pub fn init(&mut self) {
        unsafe {
            Port::<u8>::new(COM1 + 1).write(0x00); // disabilita interrupt
            Port::<u8>::new(COM1 + 3).write(0x80); // DLAB on
            Port::<u8>::new(COM1).write(0x01); // 115200 baud
            Port::<u8>::new(COM1 + 1).write(0x00);
            Port::<u8>::new(COM1 + 3).write(0x03); // 8N1
            Port::<u8>::new(COM1 + 2).write(0xC7); // FIFO
            Port::<u8>::new(COM1 + 4).write(0x0B);
        }
        self.ready = true;
    }

    fn write_byte(&mut self, b: u8) {
        if !self.ready {
            return;
        }
        let mut lsr = Port::<u8>::new(COM1 + 5);
        // Attesa limitata: se non c'e' nessuna porta seriale collegata non blocchiamo il sistema.
        for _ in 0..100_000 {
            if unsafe { lsr.read() } & 0x20 != 0 {
                break;
            }
        }
        unsafe { Port::<u8>::new(COM1).write(b) };
    }
}

impl Write for Serial {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            if b == b'\n' {
                self.write_byte(b'\r');
            }
            self.write_byte(b);
        }
        Ok(())
    }
}

/// Un byte arrivato sulla porta seriale, se c'e'.
pub fn read() -> Option<u8> {
    unsafe {
        let st = x86_64::instructions::port::Port::<u8>::new(0x3FD).read();
        if st & 1 == 0 || st == 0xFF {
            return None;
        }
        Some(x86_64::instructions::port::Port::<u8>::new(0x3F8).read())
    }
}
