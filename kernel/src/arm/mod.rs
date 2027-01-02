//! ARM64: le parti del nucleo che dipendono dal processore.
//!
//! Il resto del nucleo e' scritto con i nomi del mondo Intel (`x86_64::instructions::...`): qui gli stessi nomi
//! fanno la cosa equivalente su ARM64, cosi' il codice comune resta uno solo.

pub mod instructions {
    use core::arch::asm;

    /// Ferma il processore fino al prossimo interrupt.
    #[inline]
    pub fn hlt() {
        unsafe { asm!("wfi", options(nomem, nostack, preserves_flags)) };
    }

    pub mod interrupts {
        use core::arch::asm;

        #[inline]
        pub fn are_enabled() -> bool {
            let d: u64;
            unsafe { asm!("mrs {}, daif", out(reg) d, options(nomem, nostack, preserves_flags)) };
            d & 1 << 7 == 0
        }
        #[inline]
        pub fn disable() {
            unsafe { asm!("msr daifset, #2", options(nomem, nostack, preserves_flags)) };
        }
        #[inline]
        pub fn enable() {
            unsafe { asm!("msr daifclr, #2", options(nomem, nostack, preserves_flags)) };
        }
        /// Un interrupt in attesa sveglia `wfi` anche se e' mascherato: non c'e' la finestra in cui perderlo.
        #[inline]
        pub fn enable_and_hlt() {
            unsafe { asm!("wfi", "msr daifclr, #2", options(nomem, nostack, preserves_flags)) };
        }
        #[inline]
        pub fn without_interrupts<T>(f: impl FnOnce() -> T) -> T {
            let on = are_enabled();
            if on {
                disable();
            }
            let r = f();
            if on {
                enable();
            }
            r
        }
    }

    /// Le porte di ingresso e uscita esistono solo nei PC: qui rispondono solo quelle che hanno un equivalente
    /// (seriale e bus PCI, vedi porte.rs); dalle altre si legge tutto a uno.
    pub mod port {
        use core::marker::PhantomData;

        pub struct Port<T>(u16, PhantomData<T>);
        pub trait Valore: Copy {
            const N: u8;
            fn da(v: u32) -> Self;
            fn a(self) -> u32;
        }
        impl Valore for u8 {
            const N: u8 = 1;
            fn da(v: u32) -> u8 {
                v as u8
            }
            fn a(self) -> u32 {
                self as u32
            }
        }
        impl Valore for u16 {
            const N: u8 = 2;
            fn da(v: u32) -> u16 {
                v as u16
            }
            fn a(self) -> u32 {
                self as u32
            }
        }
        impl Valore for u32 {
            const N: u8 = 4;
            fn da(v: u32) -> u32 {
                v
            }
            fn a(self) -> u32 {
                self
            }
        }
        impl<T: Valore> Port<T> {
            pub const fn new(port: u16) -> Self {
                Port(port, PhantomData)
            }
            /// # Safety
            /// Come nei PC: chi chiama sa che cosa c'e' a quella porta.
            pub unsafe fn read(&mut self) -> T {
                T::da(crate::arm::porte::leggi(self.0, T::N))
            }
            /// # Safety
            /// Come nei PC: chi chiama sa che cosa c'e' a quella porta.
            pub unsafe fn write(&mut self, v: T) {
                crate::arm::porte::scrivi(self.0, T::N, v.a())
            }
        }
    }
}

pub mod chiamate;
pub mod gic;
pub mod porte;
pub mod psci;
pub mod vettori;
