//! Italiano e inglese. I testi stanno accanto al codice che li usa: `t("italiano", "english")`.
//! Gli errori dei livelli bassi restano in italiano e si traducono quando si mostrano, con `err`.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, Ordering};

pub static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn t<'a>(it: &'a str, en_: &'a str) -> &'a str {
    if en() { en_ } else { it }
}

/// Come `format!`, con i due testi.
#[macro_export]
macro_rules! tf {
    ($it:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lingua::en() { alloc::format!($en $(, $a)*) } else { alloc::format!($it $(, $a)*) }
    };
}

const ERRORS: &[(&str, &str)] = &[
    ("file non trovato", "file not found"),
];

pub fn err(e: &str) -> String {
    if en() {
        if let Some(x) = ERRORS.iter().find(|x| x.0 == e) {
            return x.1.into();
        }
    }
    e.into()
}
