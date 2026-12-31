//! Comprime file e cartelle in un archivio .zip, a piccoli passi come la copia dei file.

use crate::block::BlockDev;
use crate::vfs;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use miniz_oxide::deflate::core::{CompressorOxide, create_comp_flags_from_zip_params};
use miniz_oxide::deflate::stream::deflate;
use miniz_oxide::{MZFlush, MZStatus};
use spin::Mutex;

type R<T> = Result<T, &'static str>;
const STEP: usize = 128 << 10;

struct Open {
    dev: Option<Arc<dyn BlockDev>>,
    size: u64,
    at: u64,
    crc: u32,
    /// Dove comincia la sua intestazione, e dove cominciano i dati.
    head: usize,
    body: usize,
    pack: Box<CompressorOxide>,
}

struct Job {
    /// Percorso sul disco e nome nell'archivio.
    todo: Vec<(String, String)>,
    open: Option<Open>,
    out: Vec<u8>,
    index: Vec<u8>,
    files: u16,
    done: u64,
    to: String,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

pub fn busy() -> bool {
    JOB.lock().is_some()
}

pub fn progress() -> String {
    JOB.lock().as_ref().map(|j| crate::tf!("Comprimo: {} file, {}", "Compressing: {} files, {}", j.files, crate::gui::human(j.done))).unwrap_or_default()
}

pub fn start(paths: Vec<String>, to: &str) -> R<()> {
    let mut j = JOB.lock();
    if j.is_some() {
        return Err("c'e' gia' un archivio in preparazione");
    }
    let todo = paths.into_iter().rev().map(|p| (p.clone(), String::from(p.rsplit('/').next().unwrap_or("")))).collect();
    *j = Some(Job { todo, open: None, out: Vec::new(), index: Vec::new(), files: 0, done: 0, to: to.into() });
    Ok(())
}

pub fn tick() {
    let mut g = JOB.lock();
    let Some(j) = g.as_mut() else { return };
    let end = crate::interrupts::uptime_ms() + 25;
    let r = loop {
        match j.step() {
            Ok(false) if crate::interrupts::uptime_ms() < end => {}
            Ok(false) => {
                drop(g);
                return crate::gui::files_changed();
            }
            Ok(true) => break Ok(crate::tf!("Creato {} ({})", "{} created ({})", j.to.rsplit('/').next().unwrap_or(""), crate::gui::human(j.out.len() as u64))),
            Err(e) => break Err(crate::lingua::err(e)),
        }
    };
    *g = None;
    drop(g);
    crate::gui::copy_changed(Some(r));
}

static TABLE: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

fn crc(start: u32, b: &[u8]) -> u32 {
    !b.iter().fold(!start, |c, &x| TABLE[((c ^ x as u32) & 255) as usize] ^ (c >> 8))
}

fn room(v: &mut Vec<u8>, n: usize) -> R<()> {
    // Senza posto per crescere si dice, invece di fermare il computer.
    if v.capacity() - v.len() < n {
        let more = n.max(v.len() / 2).min(64 << 20).max(n);
        if crate::memory::heap_free() < v.len() + more + (32 << 20) {
            return Err("troppo grande per l'archivio: comprimi meno file per volta");
        }
        v.try_reserve_exact(more).map_err(|_| "troppo grande per l'archivio: comprimi meno file per volta")?;
    }
    Ok(())
}

impl Job {
    /// Campi uguali nell'intestazione e nell'indice, dal metodo alle lunghezze.
    fn fields(dir: bool, time: u32, crc: u32, packed: u32, size: u32, name: usize) -> Vec<u8> {
        let mut v = Vec::new();
        // Versione 2.0, nomi in UTF-8, metodo "deflate" (le cartelle non hanno dati).
        for x in [20u16, 1 << 11, if dir { 0 } else { 8 }] {
            v.extend(x.to_le_bytes());
        }
        // Il formato zip mette prima l'ora e poi la data, come il numero FAT.
        for x in [time, crc, packed, size] {
            v.extend(x.to_le_bytes());
        }
        v.extend((name as u16).to_le_bytes());
        v.extend(0u16.to_le_bytes());
        v
    }

    /// Un passo; `true` quando l'archivio e' scritto.
    fn step(&mut self) -> R<bool> {
        if let Some(o) = &mut self.open {
            let n = STEP.min((o.size - o.at) as usize);
            let mut b = vec![0u8; n.next_multiple_of(512)];
            if let (Some(d), true) = (&o.dev, n > 0) {
                d.read(o.at / 512, &mut b)?;
            }
            let mut data = &b[..n];
            o.crc = crc(o.crc, data);
            o.at += n as u64;
            self.done += n as u64;
            let last = o.at == o.size;
            loop {
                room(&mut self.out, STEP)?;
                let at = self.out.len();
                self.out.resize(at + STEP, 0);
                let r = deflate(&mut o.pack, data, &mut self.out[at..], if last { MZFlush::Finish } else { MZFlush::None });
                self.out.truncate(at + r.bytes_written);
                data = &data[r.bytes_consumed..];
                match r.status {
                    Ok(MZStatus::StreamEnd) => break,
                    Ok(_) if !last && data.is_empty() && r.bytes_written < STEP => break,
                    Ok(_) => {}
                    // Niente da fare con quello che ha ricevuto: aspetta altri dati.
                    Err(miniz_oxide::MZError::Buf) if !last => break,
                    Err(_) => return Err("errore nella compressione"),
                }
            }
            if last {
                let o = self.open.take().unwrap();
                let packed = (self.out.len() - o.body) as u32;
                for (k, x) in [o.crc, packed, o.size as u32].iter().enumerate() {
                    self.out[o.head + 14 + k * 4..o.head + 18 + k * 4].copy_from_slice(&x.to_le_bytes());
                }
                self.note(o.head, o.body, false);
            }
            return Ok(false);
        }
        let Some((path, name)) = self.todo.pop() else {
            let (at, len) = (self.out.len() as u32, self.index.len() as u32);
            room(&mut self.out, self.index.len() + 22)?;
            self.out.append(&mut self.index);
            self.out.extend(b"PK\x05\x06\0\0\0\0");
            self.out.extend(self.files.to_le_bytes());
            self.out.extend(self.files.to_le_bytes());
            self.out.extend(len.to_le_bytes());
            self.out.extend(at.to_le_bytes());
            self.out.extend([0, 0]);
            vfs::with(|v| v.write(&self.to, &self.out))?;
            return Ok(true);
        };
        let e = vfs::with(|v| v.entry(&path))?;
        let name = if e.is_dir { name + "/" } else { name };
        if self.files == u16::MAX || e.size > u32::MAX as u64 || self.out.len() as u64 + e.size > u32::MAX as u64 {
            return Err("troppo grande per l'archivio: comprimi meno file per volta");
        }
        room(&mut self.out, 30 + name.len())?;
        // La data dei file di sistema e' in secondi, le altre sono gia' nel formato giusto.
        let time = if path.starts_with("/sistema") { crate::time::local(e.modified as u64).to_fat() } else { e.modified };
        let head = self.out.len();
        self.out.extend(b"PK\x03\x04");
        self.out.extend(Self::fields(e.is_dir, time, 0, 0, 0, name.len()));
        self.out.extend(name.as_bytes());
        let body = self.out.len();
        if e.is_dir {
            for c in vfs::with(|v| v.list(&path))?.into_iter().rev() {
                self.todo.push((vfs::join(&path, &c.name), alloc::format!("{name}{}", c.name)));
            }
            self.note(head, body, true);
            return Ok(false);
        }
        let dev = if e.size == 0 { None } else { Some(vfs::with(|v| v.open_extents(&path))?.1) };
        // Finestra negativa: dati "deflate" senza intestazione zlib, come vuole lo zip.
        let pack = Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(4, -15, 0)));
        self.open = Some(Open { dev, size: e.size, at: 0, crc: 0, head, body, pack });
        Ok(false)
    }

    /// Aggiunge all'indice in fondo all'archivio il file appena scritto.
    fn note(&mut self, head: usize, body: usize, dir: bool) {
        self.index.extend(b"PK\x01\x02\x14\0");
        self.index.extend(&self.out[head + 4..head + 30]);
        self.index.extend([0u8; 6]);
        self.index.extend((if dir { 0x10u32 } else { 0 }).to_le_bytes());
        self.index.extend((head as u32).to_le_bytes());
        self.index.extend(&self.out[head + 30..body]);
        self.files += 1;
    }
}
