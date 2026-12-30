//! Immagine delle applicazioni: un file unico, compresso a blocchi (zstd da 512 KiB;
//! LZ4 da 128 KiB nelle raccolte fino alla 0.7), con dentro l'albero dei programmi Linux. La crea tools/mkapp.py.

use crate::block::BlockDev;
use crate::fs::{Kind, Node, S_IFDIR, S_IFLNK, S_IFREG};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

const CHUNK: usize = 512 * 1024;
pub const MAGIC: &[u8; 8] = b"OSUAPP01";

pub struct Buf {
    pub data: Vec<u8>,
    raw: Vec<u8>,
    /// Memoria di lavoro di zstd (a parole, perche' va allineata a 8).
    work: Vec<u64>,
}
pub static BUF: Mutex<Buf> = Mutex::new(Buf { data: Vec::new(), raw: Vec::new(), work: Vec::new() });

unsafe extern "C" {
    fn osu_zstd_misura() -> usize;
    fn osu_zstd(work: *mut u64, work_len: usize, dst: *mut u8, cap: usize, src: *const u8, len: usize) -> usize;
}

/// Decomprime un blocco zstd.
pub fn unzstd(work: &mut [u64], src: &[u8], dst: &mut [u8]) -> Option<usize> {
    let n = unsafe { osu_zstd(work.as_mut_ptr(), work.len() * 8, dst.as_mut_ptr(), dst.len(), src.as_ptr(), src.len()) };
    (n <= dst.len()).then_some(n)
}

/// Decomprime un testo incluso nel nucleo.
pub fn unpack(src: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut work = vec![0u64; unsafe { osu_zstd_misura() } / 8 + 16];
    let mut out = vec![0u8; len];
    (unzstd(&mut work, src, &mut out)? == len).then_some(out)
}

pub struct Image {
    dev: Arc<dyn BlockDev>,
    chunks: Vec<u64>,
    index: Mutex<Vec<u8>>,
    pub version: String,
    pub bytes: u64,
    zstd: bool,
    /// Pagine per blocco.
    pub per: u64,
}

/// Rimette relativi gli indirizzi delle chiamate (E8/E9) che mkapp.py ha reso assoluti per
/// comprimere meglio i programmi.
fn unfilter(b: &mut [u8]) {
    let mut i = 0;
    while i + 5 <= b.len() {
        if b[i] & 0xFE != 0xE8 {
            i += 1;
            continue;
        }
        if b[i + 4] == 0 || b[i + 4] == 0xFF {
            let v = i32::from_le_bytes([b[i + 1], b[i + 2], b[i + 3], b[i + 4]]);
            let r = (v.wrapping_sub(i as i32) << 7) >> 7;
            b[i + 1..i + 5].copy_from_slice(&r.to_le_bytes());
        }
        i += 5;
    }
}

/// Lettura a byte; gli accessi sono allineati a 2 KiB perche' i CD non leggono di meno.
fn read_bytes(dev: &dyn BlockDev, off: u64, len: usize, raw: &mut Vec<u8>) -> Option<usize> {
    let s = off & !2047;
    let e = (off + len as u64 + 2047) & !2047;
    let n = (e - s) as usize;
    if raw.len() < n {
        raw.resize(n, 0);
    }
    for _ in 0..3 {
        if dev.read(s / 512, &mut raw[..n]).is_ok() {
            return Some((off - s) as usize);
        }
    }
    None
}

/// Versione della raccolta che sta su `dev`, se c'e'.
pub fn version(dev: &dyn BlockDev) -> Option<String> {
    let mut raw = Vec::new();
    let o = read_bytes(dev, 0, 4096, &mut raw)?;
    let h = &raw[o..o + 128];
    (&h[..8] == MAGIC).then(|| String::from_utf8_lossy(&h[64..128]).trim_end_matches('\0').into())
}

impl Image {
    pub fn open(dev: Arc<dyn BlockDev>) -> Option<&'static Image> {
        let mut raw = Vec::new();
        let o = read_bytes(&*dev, 0, 4096, &mut raw)?;
        let h = raw[o..o + 4096].to_vec();
        if &h[..8] != MAGIC {
            return None;
        }
        let u32a = |o: usize| u32::from_le_bytes(h[o..o + 4].try_into().unwrap());
        let u64a = |o: usize| u64::from_le_bytes(h[o..o + 8].try_into().unwrap());
        let (ioff, iclen, irlen, coff, nch, bytes) = (u64a(8), u32a(16) as usize, u32a(20) as usize, u64a(24), u32a(32) as usize, u64a(40));
        let version = String::from_utf8_lossy(&h[64..128]).trim_end_matches('\0').into();
        let o = read_bytes(&*dev, ioff, iclen, &mut raw)?;
        let mut index = vec![0u8; irlen];
        lz4_flex::block::decompress_into(&raw[o..o + iclen], &mut index).ok()?;
        let o = read_bytes(&*dev, coff, nch * 8, &mut raw)?;
        let chunks = raw[o..o + nch * 8].chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
        let mut b = BUF.lock();
        b.data = vec![0; CHUNK];
        b.raw = vec![0; CHUNK + 8192];
        b.work = vec![0; unsafe { osu_zstd_misura() } / 8 + 16];
        Some(Box::leak(Box::new(Image { dev, chunks, index: Mutex::new(index), version, bytes, zstd: h[48] == 1, per: if h[48] == 1 { 128 } else { 32 } })))
    }

    /// Decomprime il blocco `c`; restituisce la sua lunghezza.
    pub fn chunk(&self, c: u32, buf: &mut Buf) -> Option<usize> {
        let e = *self.chunks.get(c as usize)?;
        let stored = e >> 63 != 0;
        let bits = if self.zstd { 20 } else { 18 };
        let len = (e & ((1 << bits) - 1)) as usize;
        let filtered = self.zstd && e >> 62 & 1 != 0;
        let off = (e & !(3 << 62)) >> bits;
        let o = read_bytes(&*self.dev, off, len, &mut buf.raw)?;
        if stored {
            buf.data[..len].copy_from_slice(&buf.raw[o..o + len]);
            return Some(len);
        }
        let src = &buf.raw[o..o + len];
        let r = if self.zstd { unzstd(&mut buf.work, src, &mut buf.data) } else { lz4_flex::block::decompress_into(src, &mut buf.data).ok() };
        if let (Some(n), true) = (r, filtered) {
            unfilter(&mut buf.data[..n]);
        }
        if r.is_none() {
            crate::serial_log(format_args!("[immagine] blocco {c} rovinato"));
        }
        r
    }

    /// Costruisce i nodi dell'albero. L'indice poi non serve piu'.
    pub fn build_tree(&'static self) -> Arc<Node> {
        let data = core::mem::take(&mut *self.index.lock());
        let mut p = 0usize;
        fn node(img: &'static Image, d: &[u8], p: &mut usize) -> Option<(String, Arc<Node>)> {
            let t = d[*p];
            *p += 1;
            if t == 0 {
                return None;
            }
            let u16a = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]);
            let u32a = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
            let o = *p;
            let (mode, uid, gid, mtime) = (u16a(o) as u32 & 0o7777, u16a(o + 2) as u32, u16a(o + 4) as u32, u32a(o + 6));
            let size = u64::from_le_bytes(d[o + 10..o + 18].try_into().unwrap());
            let first = u32a(o + 18);
            let nl = d[o + 22] as usize;
            let name = String::from_utf8_lossy(&d[o + 23..o + 23 + nl]).into_owned();
            *p = o + 23 + nl;
            let n = match t {
                1 => Node::from_image(Kind::Dir(Default::default()), S_IFDIR | mode, img, 0, 0),
                2 => Node::from_image(Kind::File, S_IFREG | mode, img, first, size),
                _ => {
                    let l = size as usize;
                    let s = String::from_utf8_lossy(&d[*p..*p + l]).into_owned();
                    *p += l;
                    let n = Node::new(Kind::Link(s), S_IFLNK | 0o777);
                    n.i.g().size = size;
                    n
                }
            };
            let i = n.i.g();
            (i.uid, i.gid) = (uid, gid);
            let ns = mtime as u64 * 1_000_000_000;
            (i.atime, i.mtime, i.ctime) = (ns, ns, ns);
            if t == 1 {
                while let Some((cn, c)) = node(img, d, p) {
                    n.attach(&cn, c);
                }
            }
            Some((name, n))
        }
        node(self, &data, &mut p).map(|x| x.1).unwrap_or_else(|| Node::dir(0o755))
    }
}
