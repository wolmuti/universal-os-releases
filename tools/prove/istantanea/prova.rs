//! Prova di istantanea.rs sulla macchina di sviluppo: scritture a caso mentre si legge la fotografia.
//! rustc -O --edition 2024 tools/prove/istantanea/prova.rs --extern spin=... (vedi prova.sh)
#![allow(dead_code)]
extern crate alloc;
mod block {
    pub trait BlockDev: Send + Sync {
        fn sectors(&self) -> u64;
        fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str>;
        fn write(&self, lba: u64, buf: &[u8]) -> Result<(), &'static str>;
    }
}
mod memory {
    pub fn free_pages() -> u64 {
        super::PAGES.load(std::sync::atomic::Ordering::Relaxed)
    }
}
#[path = "../../../kernel/src/istantanea.rs"]
mod istantanea;
use block::BlockDev;
use istantanea::*;
use std::sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}};
static PAGES: AtomicU64 = AtomicU64::new(8 * 100_000);

struct Ram(Mutex<Vec<u8>>);
impl BlockDev for Ram {
    fn sectors(&self) -> u64 {
        self.0.lock().unwrap().len() as u64 / 512
    }
    fn read(&self, l: u64, b: &mut [u8]) -> Result<(), &'static str> {
        let o = l as usize * 512;
        b.copy_from_slice(&self.0.lock().unwrap()[o..o + b.len()]);
        Ok(())
    }
    fn write(&self, l: u64, b: &[u8]) -> Result<(), &'static str> {
        let o = l as usize * 512;
        self.0.lock().unwrap()[o..o + b.len()].copy_from_slice(b);
        Ok(())
    }
}

fn main() {
    let mut x = 88172645463325252u64;
    let mut rnd = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    const MB: usize = 24;
    for giro in 0..40 {
        let start: Vec<u8> = (0..MB << 20).map(|i| (i / 512) as u8 ^ giro).collect();
        let ram: Arc<dyn BlockDev> = Arc::new(Ram(Mutex::new(start.clone())));
        let used: Vec<u8> = (0..MB * 32).map(|_| if rnd(4) == 0 { 0 } else { rnd(256) as u8 }).collect();
        let seen: Arc<dyn BlockDev> = Arc::new(Watched { dev: ram.clone(), volume: 1 });
        begin(vec![None, Some(Volume { dev: seen.clone(), used: used.clone() })]);
        let mut todo = chunks(&used);
        let mut done = std::collections::BTreeSet::new();
        while let Some(c) = urgent().map(|u| u.1).or_else(|| loop {
            match todo.pop() {
                Some(c) if done.contains(&c) => continue,
                c => break c,
            }
        }) {
            // Scritture di misura e posto qualsiasi, anche a cavallo dei blocchi e dei pezzi.
            for _ in 0..rnd(60) {
                let n = 1 + rnd(200);
                let at = rnd((MB << 11) as u64 - n);
                seen.write(at, &vec![rnd(256) as u8; n as usize * 512]).unwrap();
            }
            let got = take(1, c).unwrap();
            assert!(done.insert(c), "pezzo letto due volte");
            for b in 0..256usize {
                let k = c as usize * 256 + b;
                let want = if used[k / 8] >> (k % 8) & 1 != 0 { &start[k * 4096..][..4096] } else { &[0u8; 4096][..] };
                assert!(&got[b * 4096..][..4096] == want, "giro {giro}, blocco {k}: contenuto diverso");
            }
        }
        assert_eq!(done.len(), chunks(&used).len());
        end();
    }
    // Memoria finita: la copia deve accorgersene, mai dare dati mescolati.
    PAGES.store(0, Ordering::Relaxed);
    let ram: Arc<dyn BlockDev> = Arc::new(Ram(Mutex::new(vec![1; 32 << 20])));
    let seen = Watched { dev: ram.clone(), volume: 0 };
    begin(vec![Some(Volume { dev: ram, used: vec![0xFF; 1024] })]);
    seen.write(0, &vec![2; 32 << 20]).unwrap();
    assert!(take(0, 0).is_err());
    end();
    println!("istantanea: tutto a posto");
}
