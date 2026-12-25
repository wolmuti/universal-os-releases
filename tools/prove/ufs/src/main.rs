//! Prova di kernel/src/ufs.rs sulla macchina di sviluppo: file lunghi, cadute di corrente, spazio
//! che torna libero. `cargo run --release -- /percorso/disco.img` (usa un file sparso da 12 GB).
extern crate alloc;
#[path = "../../../../kernel/src/ufs.rs"]
#[allow(dead_code)]
mod ufs;
mod block {
    pub trait BlockDev: Send + Sync {
        fn sectors(&self) -> u64;
        fn read(&self, lba: u64, buf: &mut [u8]) -> Result<(), &'static str>;
        fn write(&self, lba: u64, buf: &[u8]) -> Result<(), &'static str>;
    }
}
mod time {
    pub struct T;
    impl T {
        pub fn to_fat(&self) -> u32 {
            1
        }
    }
    pub fn now_local() -> T {
        T
    }
}
use block::BlockDev;
use std::os::unix::fs::FileExt;
use std::sync::{Arc, atomic::{AtomicI64, Ordering}};
use ufs::{Cred, Ufs};

/// Disco che dopo `left` scritture smette di scrivere, come se mancasse la corrente.
struct Disk(std::fs::File, u64, AtomicI64);
impl BlockDev for Disk {
    fn sectors(&self) -> u64 {
        self.1 / 512
    }
    fn read(&self, lba: u64, b: &mut [u8]) -> Result<(), &'static str> {
        self.0.read_exact_at(b, lba * 512).map_err(|_| "lettura")
    }
    fn write(&self, lba: u64, b: &[u8]) -> Result<(), &'static str> {
        if self.2.fetch_sub(1, Ordering::Relaxed) <= 0 {
            return Err("corrente");
        }
        self.0.write_all_at(b, lba * 512).map_err(|_| "scrittura")
    }
}

const CHUNK: usize = 4 << 20;
fn piece(seed: u64, at: u64, n: usize) -> Vec<u8> {
    let mut x = seed ^ at.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n.div_ceil(8)).flat_map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x.to_le_bytes() }).take(n).collect()
}
fn long(fs: &mut Ufs, who: Cred, path: &str, seed: u64, size: u64) -> Result<(), &'static str> {
    fs.hold(size)?;
    let mut at = 0;
    while at < size {
        let n = (size - at).min(CHUNK as u64) as usize;
        fs.write_held(at, &piece(seed, at, n))?;
        if at / CHUNK as u64 % 50 == 7 {
            // Intanto altri file si scrivono e si cancellano.
            fs.write("/altro", who, &piece(at, 0, 200_000 + at as usize % 9999))?;
            fs.write("/piccolo", who, b"ciao")?;
        }
        at += n as u64;
    }
    fs.adopt(path, who, size)
}
fn check(fs: &Ufs, who: Cred, d: &Disk, path: &str, seed: u64, size: u64) {
    let (n, ext) = fs.extents(path, who).unwrap();
    assert_eq!(n, size);
    let mut all = Vec::new();
    for (s, k) in ext {
        all.extend((0..k / 8).map(|i| s + i * 8));
    }
    let mut at = 0;
    while at < size {
        let n = (size - at).min(CHUNK as u64) as usize;
        let mut b = vec![0u8; n.next_multiple_of(4096)];
        for (i, c) in b.chunks_mut(4096).enumerate() {
            d.read(all[at as usize / 4096 + i], c).unwrap();
        }
        assert!(b[..n] == piece(seed, at, n)[..], "contenuto diverso a {at}");
        at += n as u64;
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("percorso del disco");
    let who = Cred { uid: 0, gid: 0 };
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path).unwrap();
    let size = 12u64 << 30;
    f.set_len(size).unwrap();
    let d = Arc::new(Disk(f, size, AtomicI64::new(i64::MAX)));
    Ufs::format(d.clone(), who).unwrap();
    let mut fs = Ufs::open(d.clone()).unwrap();
    fs.write("/altro", who, b"x").unwrap();
    fs.write("/piccolo", who, b"x").unwrap();
    fs.write("/altro", who, &piece(1, 0, 209_999)).unwrap();
    fs.write("/lungo", who, b"x").unwrap();
    let empty = fs.usage().unwrap().1;
    for (k, n) in [48 << 10, (48 << 10) + 1, (2 << 20) + 50_000, (1u64 << 30) + (3 << 20), 1_757_413_377, 30 << 20].into_iter().enumerate() {
        long(&mut fs, who, "/lungo", k as u64, n).unwrap();
        fs = Ufs::open(d.clone()).unwrap();
        check(&fs, who, &d, "/lungo", k as u64, n);
        println!("{n} byte: scritto e riletto");
    }
    // Cadute di corrente in punti diversi: vale il file vecchio o quello nuovo, mai un misto.
    let n = 40u64 << 20;
    let (mut old, mut new) = (0, 0);
    long(&mut fs, who, "/lungo", 100, n).unwrap();
    let mut cur = 100;
    for cut in 0..60 {
        d.2.store(cut, Ordering::Relaxed);
        let r = long(&mut fs, who, "/lungo", cur + 1, n);
        d.2.store(i64::MAX, Ordering::Relaxed);
        fs = Ufs::open(d.clone()).unwrap();
        let mut b = vec![0u8; 4096];
        let (_, e) = fs.extents("/lungo", who).unwrap();
        d.read(e[0].0, &mut b).unwrap();
        if b[..] == piece(cur + 1, 0, 4096)[..] {
            cur += 1;
            new += 1;
        } else {
            assert!(r.is_err());
            old += 1;
        }
        check(&fs, who, &d, "/lungo", cur, n);
    }
    println!("cadute di corrente: {old} volte resta il vecchio, {new} volte c'e' il nuovo");
    assert!(fs.hold(size).is_err());
    fs.write("/altro", who, &piece(1, 0, 209_999)).unwrap();
    fs.write("/piccolo", who, b"x").unwrap();
    fs.write("/lungo", who, b"x").unwrap();
    assert_eq!(fs.usage().unwrap().1, empty, "spazio perso");
    println!("spazio: tornato tutto libero");
}
