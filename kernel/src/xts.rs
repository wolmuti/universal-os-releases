//! AES-256 in modo XTS, quello dei dischi cifrati: ogni settore da 512 byte ha il suo numero.
//! Con le istruzioni del processore quando ci sono, altrimenti con un calcolo a tempo costante.

use crate::block::BlockDev;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::{Aes256, Block};
use alloc::sync::Arc;
use x86_64::instructions::interrupts::without_interrupts;

/// Su ARM64 la strada veloce (istruzioni AES dei PC) non viene mai scelta.
#[cfg(target_arch = "aarch64")]
unsafe fn osu_aes_keys(_key: *const u8, _enc: *mut u8, _dec: *mut u8) {}
#[cfg(target_arch = "aarch64")]
unsafe fn osu_xts(_keys: *const u8, _tweak: *const u8, _lba: u64, _p: *mut u8, _n: u64, _dec: i32) {}
#[cfg(target_arch = "x86_64")]
unsafe extern "C" {
    fn osu_aes_keys(key: *const u8, enc: *mut u8, dec: *mut u8);
    fn osu_xts(keys: *const u8, tweak: *const u8, lba: u64, p: *mut u8, n: u64, dec: i32);
}

enum How {
    Fast { enc: [u8; 240], dec: [u8; 240], tweak: [u8; 240] },
    Slow { data: Aes256, tweak: Aes256 },
}

pub struct Xts(How);

impl Drop for Xts {
    fn drop(&mut self) {
        // Le chiavi non restano in memoria dopo l'uscita.
        unsafe { core::ptr::write_volatile(&mut self.0, How::Fast { enc: [0; 240], dec: [0; 240], tweak: [0; 240] }) };
    }
}

/// Esegue `f`, che usa i registri SSE, lasciandoli come li ha trovati.
fn borrowed(f: impl FnOnce()) {
    #[repr(C, align(16))]
    struct Area([u8; 512]);
    without_interrupts(|| {
        let mut a = Area([0; 512]);
        unsafe {
            #[cfg(target_arch = "x86_64")]
            core::arch::asm!("fxsave64 [{}]", in(reg) &mut a, options(nostack));
            f();
            #[cfg(target_arch = "x86_64")]
            core::arch::asm!("fxrstor64 [{}]", in(reg) &a, options(nostack));
            let _ = &mut a;
        }
    });
}

impl Xts {
    pub fn new(key: &[u8; 64]) -> Xts {
        Self::with(key, crate::arch::cpuid(1).ecx & 1 << 25 != 0)
    }

    fn with(key: &[u8; 64], fast: bool) -> Xts {
        if !fast {
            return Xts(How::Slow { data: Aes256::new_from_slice(&key[..32]).unwrap(), tweak: Aes256::new_from_slice(&key[32..]).unwrap() });
        }
        let (mut enc, mut dec, mut tweak) = ([0; 240], [0; 240], [0; 240]);
        borrowed(|| unsafe {
            osu_aes_keys(key.as_ptr(), enc.as_mut_ptr(), dec.as_mut_ptr());
            osu_aes_keys(key[32..].as_ptr(), tweak.as_mut_ptr(), core::ptr::null_mut());
        });
        Xts(How::Fast { enc, dec, tweak })
    }

    fn run(&self, mut lba: u64, b: &mut [u8], decrypt: bool) {
        // A pezzi: durante il calcolo gli interrupt aspettano.
        for p in b.chunks_mut(64 * 512) {
            let n = (p.len() / 512) as u64;
            match &self.0 {
                How::Fast { enc, dec, tweak } => {
                    let k = if decrypt { dec } else { enc };
                    borrowed(|| unsafe { osu_xts(k.as_ptr(), tweak.as_ptr(), lba, p.as_mut_ptr(), n, decrypt as i32) });
                }
                How::Slow { data, tweak } => p.chunks_exact_mut(512).enumerate().for_each(|(i, s)| slow(data, tweak, lba + i as u64, s, decrypt)),
            }
            lba += n;
        }
    }
    pub fn encrypt(&self, lba: u64, b: &mut [u8]) {
        self.run(lba, b, false);
    }
    pub fn decrypt(&self, lba: u64, b: &mut [u8]) {
        self.run(lba, b, true);
    }

    /// L'ultimo pezzo di un file, piu' corto di un settore: lo stesso calcolo cifra e decifra.
    /// Ogni numero di settore si usa una volta sola.
    pub fn tail(&self, lba: u64, b: &mut [u8]) {
        let mut k = [0u8; 512];
        self.encrypt(lba | 1 << 63, &mut k);
        b.iter_mut().zip(k).for_each(|(a, k)| *a ^= k);
    }
}

fn slow(data: &Aes256, tweak: &Aes256, lba: u64, s: &mut [u8], decrypt: bool) {
    let mut t = Block::default();
    t[..8].copy_from_slice(&lba.to_le_bytes());
    tweak.encrypt_block(&mut t);
    let mut t = u128::from_le_bytes(t.into());
    let mut ts = [0u128; 32];
    let mut x = [Block::default(); 32];
    for (i, c) in s.chunks_exact(16).enumerate() {
        ts[i] = t;
        x[i] = (u128::from_le_bytes(c.try_into().unwrap()) ^ t).to_le_bytes().into();
        t = t << 1 ^ if t >> 127 != 0 { 0x87 } else { 0 };
    }
    if decrypt { data.decrypt_blocks(&mut x) } else { data.encrypt_blocks(&mut x) }
    for (i, c) in s.chunks_exact_mut(16).enumerate() {
        c.copy_from_slice(&(u128::from_le_bytes(x[i].into()) ^ ts[i]).to_le_bytes());
    }
}

/// Un file cifrato lungo `len`: chi legge vede il contenuto. I suoi settori partono dal numero `base`.
pub struct Clear {
    pub dev: Arc<dyn BlockDev>,
    pub key: Arc<Xts>,
    pub base: u64,
    pub len: u64,
}

impl Clear {
    /// Cifra un pezzo che comincia dal settore `lba` del file. Solo l'ultimo pezzo puo' finire a meta' settore.
    pub fn hide(key: &Xts, base: u64, lba: u64, b: &mut [u8]) {
        let n = b.len() / 512 * 512;
        let (whole, rest) = b.split_at_mut(n);
        key.encrypt(base + lba, whole);
        if !rest.is_empty() {
            key.tail(base + lba + (n / 512) as u64, rest);
        }
    }
}

impl BlockDev for Clear {
    fn sectors(&self) -> u64 {
        self.dev.sectors()
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        self.dev.read(lba, buf)?;
        let whole = (self.len / 512).saturating_sub(lba).min((buf.len() / 512) as u64) as usize * 512;
        let (a, b) = buf.split_at_mut(whole);
        self.key.decrypt(self.base + lba, a);
        let rest = (self.len % 512) as usize;
        if !b.is_empty() && lba + (whole / 512) as u64 == self.len / 512 && rest > 0 {
            self.key.tail(self.base + self.len / 512, &mut b[..rest]);
            b[rest..].fill(0);
        }
        Ok(())
    }
    fn write(&self, _: u64, _: &[u8]) -> Result<(), &'static str> {
        Err("sola lettura")
    }
}

/// Il calcolo e' quello giusto? Vettore 10 di IEEE 1619 (chiavi da 256 bit, settore 0xff), nei due modi.
pub fn check() -> bool {
    let mut key = [0u8; 64];
    let hex = |s: &str, o: &mut [u8]| o.iter_mut().enumerate().for_each(|(i, b)| *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap());
    hex("27182818284590452353602874713526624977572470936999595749669676273141592653589793238462643383279502884197169399375105820974944592", &mut key);
    let mut first = [0u8; 32];
    hex("1c3b3a102f770386e4836c99e370cf9bea00803f5e482357a4ae12d414a3e63b", &mut first);
    let plain: [u8; 512] = core::array::from_fn(|i| i as u8);
    let hw = crate::arch::cpuid(1).ecx & 1 << 25 != 0;
    let (a, b) = (Xts::with(&key, hw), Xts::with(&key, false));
    [&a, &b].iter().all(|x| {
        let mut s = plain;
        x.encrypt(0xff, &mut s);
        let ok = s[..32] == first;
        x.decrypt(0xff, &mut s);
        ok && s == plain
    })
}
