//! Fotografia dei dischi del sistema mentre si continua a lavorare: chi scrive su un blocco che
//! la copia dell'intero computer non ha ancora letto ne mette prima da parte il contenuto.

use crate::block::BlockDev;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

type R<T> = Result<T, &'static str>;
/// Settori in un blocco da 4 KiB, la misura con cui si segna cosa e' occupato.
const SPB: u64 = 8;
/// La copia lavora a pezzi da 1 MiB.
pub const CHUNK: usize = 1 << 20;
const PER: u64 = (CHUNK / 4096) as u64;

pub struct Volume {
    pub dev: Arc<dyn BlockDev>,
    /// Un bit per blocco: conta solo cio' che era occupato al momento della fotografia.
    pub used: Vec<u8>,
}

struct Shot {
    volumes: Vec<Option<Volume>>,
    /// Un bit per pezzo gia' copiato.
    done: Vec<Vec<u8>>,
    kept: BTreeMap<(usize, u64), Vec<u8>>,
    max: usize,
    error: Option<&'static str>,
}

static ON: AtomicBool = AtomicBool::new(false);
static SHOT: Mutex<Option<Shot>> = Mutex::new(None);

fn bit(m: &[u8], i: u64) -> bool {
    m.get(i as usize / 8).is_some_and(|b| b & 1 << (i % 8) != 0)
}

/// Comincia. Va chiamata con i dischi fermi, cioe' dentro `vfs::with`.
pub fn begin(volumes: Vec<Option<Volume>>) {
    let done = volumes.iter().map(|v| vec![0u8; v.as_ref().map_or(0, |v| v.used.len().div_ceil(PER as usize / 8).div_ceil(8))]).collect();
    // Un ottavo della memoria libera, da 16 a 512 MiB.
    let max = (crate::memory::free_pages() / 8).clamp(4096, 131_072) as usize;
    *SHOT.lock() = Some(Shot { volumes, done, kept: BTreeMap::new(), max, error: None });
    ON.store(true, Ordering::Release);
}

pub fn end() {
    ON.store(false, Ordering::Release);
    *SHOT.lock() = None;
}

/// I pezzi di un volume che contengono qualcosa.
pub fn chunks(used: &[u8]) -> Vec<u32> {
    used.chunks(PER as usize / 8).enumerate().filter(|(_, c)| c.iter().any(|b| *b != 0)).map(|(i, _)| i as u32).collect()
}

/// Il pezzo da leggere subito, se la memoria messa da parte cresce.
pub fn urgent() -> Option<(usize, u32)> {
    let g = SHOT.lock();
    let s = g.as_ref()?;
    if s.kept.len() < s.max / 4 { None } else { s.kept.keys().next().map(|(v, b)| (*v, (b / PER) as u32)) }
}

/// Il contenuto di un pezzo com'era al momento della fotografia; dov'era libero, zeri.
pub fn take(v: usize, chunk: u32) -> R<Vec<u8>> {
    let mut g = SHOT.lock();
    let s = g.as_mut().ok_or("copia interrotta")?;
    if let Some(e) = s.error {
        return Err(e);
    }
    let vol = s.volumes.get(v).and_then(|v| v.as_ref()).ok_or("disco assente")?;
    let first = chunk as u64 * PER;
    let mut buf = vec![0u8; CHUNK];
    let mut i = 0;
    while i < PER {
        if !bit(&vol.used, first + i) {
            i += 1;
            continue;
        }
        let from = i;
        while i < PER && bit(&vol.used, first + i) {
            i += 1;
        }
        vol.dev.read((first + from) * SPB, &mut buf[from as usize * 4096..i as usize * 4096])?;
    }
    let keys: Vec<u64> = s.kept.range((v, first)..(v, first + PER)).map(|(k, _)| k.1).collect();
    for k in keys {
        if let Some(d) = s.kept.remove(&(v, k)) {
            let o = (k - first) as usize * 4096;
            buf[o..o + 4096].copy_from_slice(&d);
        }
    }
    s.done[v][chunk as usize / 8] |= 1 << (chunk % 8);
    Ok(buf)
}

/// Qualcuno sta per scrivere: si mette da parte cio' che la copia deve ancora leggere.
fn before(v: usize, lba: u64, sectors: u64) {
    let mut g = SHOT.lock();
    let Some(s) = g.as_mut() else { return };
    if s.error.is_some() {
        return;
    }
    let Some(vol) = s.volumes.get(v).and_then(|v| v.as_ref()) else { return };
    for b in lba / SPB..(lba + sectors).div_ceil(SPB) {
        if !bit(&vol.used, b) || bit(&s.done[v], b / PER) || s.kept.contains_key(&(v, b)) {
            continue;
        }
        if s.kept.len() >= s.max {
            s.error = Some("troppi file cambiati durante la copia: riprova quando il computer e' meno occupato");
        } else {
            let mut d = vec![0u8; 4096];
            match vol.dev.read(b * SPB, &mut d) {
                Ok(()) => {
                    s.kept.insert((v, b), d);
                    continue;
                }
                Err(e) => s.error = Some(e),
            }
        }
        // La fotografia non vale piu': la memoria serve ad altro.
        s.kept.clear();
        return;
    }
}

/// Un volume del sistema in uso: chi ci scrive passa di qui.
pub struct Watched {
    pub dev: Arc<dyn BlockDev>,
    pub volume: usize,
}

impl BlockDev for Watched {
    fn sectors(&self) -> u64 {
        self.dev.sectors()
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        self.dev.read(lba, buf)
    }
    fn write(&self, lba: u64, buf: &[u8]) -> R<()> {
        if ON.load(Ordering::Acquire) {
            before(self.volume, lba, (buf.len() as u64).div_ceil(512));
        }
        self.dev.write(lba, buf)
    }
}
