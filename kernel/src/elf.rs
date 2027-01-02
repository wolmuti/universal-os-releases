//! Caricatore ELF64 ed exec: prepara memoria, stack iniziale e interprete dinamico.

/// I programmi che il processore esegue da solo: classe (1 = 32 bit, 2 = 64 bit) e tipo di macchina.
#[cfg(target_arch = "x86_64")]
macro_rules! NOSTRI {
    () => {
        (2, 0x3E) | (1, 3)
    };
}
#[cfg(target_arch = "aarch64")]
macro_rules! NOSTRI {
    () => {
        (2, 0xB7)
    };
}

use crate::errno::*;
use crate::fs::{self, Node};
use crate::gdt;
use crate::mm::{self, Mm, MmRef, PROT_EXEC, PROT_READ, PROT_WRITE, USER_TOP, Vma};
use crate::process::{self, Regs, cur_proc, current, proc};
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

const PT_LOAD: u32 = 1;
const PT_INTERP: u32 = 3;

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

struct Ph {
    ty: u32,
    flags: u32,
    off: u64,
    va: u64,
    filesz: u64,
    memsz: u64,
    align: u64,
}
struct Head {
    entry: u64,
    phoff: u64,
    phnum: u64,
    dynamic: bool,
    /// Programma Linux a 32 bit (vedi compat.rs).
    i386: bool,
    ph: Vec<Ph>,
}

fn parse(h: &[u8], ph: impl Fn(u64, usize) -> Result<Vec<u8>, i32>) -> Result<Head, i32> {
    if h.len() < 64 || &h[..4] != b"\x7fELF" || !matches!((h[4], u16_at(h, 18)), NOSTRI!()) {
        return Err(ENOEXEC);
    }
    let ty = u16_at(h, 16);
    if ty != 2 && ty != 3 {
        return Err(ENOEXEC);
    }
    if h[4] == 1 {
        let (phoff, sz, n) = (u32_at(h, 28) as u64, u16_at(h, 42) as usize, u16_at(h, 44) as usize);
        if sz != 32 || n == 0 || n > 128 {
            return Err(ENOEXEC);
        }
        let raw = ph(phoff, sz * n)?;
        let w = |p: &[u8], i: usize| u32_at(p, i * 4) as u64;
        let ph = raw.chunks_exact(32).map(|p| Ph { ty: u32_at(p, 0), flags: u32_at(p, 24), off: w(p, 1), va: w(p, 2), filesz: w(p, 4), memsz: w(p, 5), align: w(p, 7) }).collect();
        return Ok(Head { entry: u32_at(h, 24) as u64, phoff, phnum: n as u64, dynamic: ty == 3, i386: true, ph });
    }
    let (phoff, sz, n) = (u64_at(h, 32), u16_at(h, 54) as usize, u16_at(h, 56) as usize);
    if sz != 56 || n == 0 || n > 128 {
        return Err(ENOEXEC);
    }
    let raw = ph(phoff, sz * n)?;
    let ph = raw
        .chunks_exact(56)
        .map(|p| Ph { ty: u32_at(p, 0), flags: u32_at(p, 4), off: u64_at(p, 8), va: u64_at(p, 16), filesz: u64_at(p, 32), memsz: u64_at(p, 40), align: u64_at(p, 48) })
        .collect();
    Ok(Head { entry: u64_at(h, 24), phoff, phnum: n as u64, dynamic: ty == 3, i386: false, ph })
}

fn prot(f: u32) -> u32 {
    (if f & 4 != 0 { PROT_READ } else { 0 }) | (if f & 2 != 0 { PROT_WRITE } else { 0 }) | if f & 1 != 0 { PROT_EXEC } else { 0 }
}

/// Mappa i segmenti di un file ELF a partire da `base`.
fn map_image(m: &mut Mm, n: &Arc<Node>, h: &Head, base: u64) -> Result<u64, i32> {
    let mut end = 0;
    for p in h.ph.iter().filter(|p| p.ty == PT_LOAD && p.memsz > 0) {
        let va = base + p.va;
        let s = va & !0xFFF;
        let fend = va + p.filesz;
        let mend = (va + p.memsz + 0xFFF) & !0xFFF;
        if mend > USER_TOP || mend < s || p.off & 0xFFF != p.va & 0xFFF {
            return Err(ENOEXEC);
        }
        let fpages = (fend + 0xFFF) & !0xFFF;
        if p.filesz > 0 {
            m.unmap(s, fpages);
            m.insert(s, Vma { end: fpages, prot: prot(p.flags), shared: false, node: Some((n.clone(), p.off & !0xFFF)), grows: false });
        }
        let zs = if p.filesz > 0 { fpages } else { s };
        if mend > zs {
            m.unmap(zs, mend);
            m.insert(zs, Vma { end: mend, prot: prot(p.flags), shared: false, node: None, grows: false });
        }
        if p.memsz > p.filesz && fend & 0xFFF != 0 && p.filesz > 0 {
            // Azzera la coda dell'ultima pagina di file (.bss).
            if p.flags & 2 != 0 {
                if m.fault(fend, true, false) != mm::Fault::Ok {
                    return Err(ENOMEM);
                }
                let e = crate::paging::pte(m.pml4, fend, false, true).ok_or(ENOMEM)?;
                let pa = *e & crate::paging::ADDR;
                unsafe { core::ptr::write_bytes(crate::paging::phys_to_virt(pa).add((fend & 0xFFF) as usize), 0, 4096 - (fend & 0xFFF) as usize) };
            }
        }
        end = end.max(mend);
    }
    Ok(end)
}

/// Programma nativo gia' in memoria.
pub fn load_bytes(img: &[u8], m: &mut Mm) -> Result<u64, i32> {
    let n = Node::from_bytes("programma", img);
    let h = parse(img, |o, l| img.get(o as usize..o as usize + l).map(|x| x.to_vec()).ok_or(ENOEXEC))?;
    map_image(m, &n, &h, if h.dynamic { 0x40_0000 } else { 0 })?;
    Ok(h.entry)
}

fn header(n: &Arc<Node>) -> Result<Head, i32> {
    let mut h = [0u8; 64];
    let k = n.read_at(0, &mut h)?;
    parse(&h[..k], |o, l| {
        let mut v = alloc::vec![0u8; l];
        if n.read_at(o, &mut v)? != l {
            return Err(ENOEXEC);
        }
        Ok(v)
    })
}

/// Cartella del nostro livello Windows (sorgenti in windows/).
const WINDOWS: &str = "/usr/lib/osu-windows";

/// Programma Windows: il file PE lo carica la nostra libreria, che qui viene mappata al suo
/// indirizzo fisso. Restituisce indirizzo base, punto d'ingresso, fine e se e' a 32 bit.
fn map_windows(m: &mut Mm, exe: &Arc<Node>) -> Result<(u64, u64, u64, bool), i32> {
    let read = |n: &Arc<Node>, o: u64, l: usize| {
        let mut v = alloc::vec![0u8; l];
        n.read_at(o, &mut v).and_then(|k| if k == l { Ok(v) } else { Err(ENOEXEC) })
    };
    let head = |n: &Arc<Node>| {
        let o = u32_at(&read(n, 60, 4)?, 0) as u64;
        let h = read(n, o, 24 + 60)?;
        if &h[..4] != b"PE\0\0" { Err(ENOEXEC) } else { Ok((o, h)) }
    };
    let bits32 = match u16_at(&head(exe)?.1, 24) {
        0x10b => true,
        0x20b => false,
        _ => return Err(ENOEXEC),
    };
    let lib = fs::lookup(&alloc::format!("{WINDOWS}/osu{}.dll", if bits32 { 32 } else { 64 })).ok_or(ENOEXEC)?;
    lib.prepare()?;
    let (o, h) = head(&lib)?;
    let base = if bits32 { u32_at(&h, 24 + 28) as u64 } else { u64_at(&h, 24 + 24) };
    let end = base + u32_at(&h, 24 + 56) as u64;
    if base & 0xFFF != 0 || base == 0 || end > USER_TOP {
        return Err(ENOEXEC);
    }
    m.insert(base, Vma { end: base + 4096, prot: PROT_READ | PROT_WRITE, shared: false, node: Some((lib.clone(), 0)), grows: false });
    let secs = read(&lib, o + 24 + u16_at(&h, 20) as u64, u16_at(&h, 6) as usize * 40)?;
    for s in secs.chunks_exact(40) {
        let up = |i| (u32_at(s, i) as u64 + 0xFFF) & !0xFFF;
        let (vs, va, raw, off, c) = (up(8), base + u32_at(s, 12) as u64, up(16).min(up(8)), u32_at(s, 20) as u64, u32_at(s, 36));
        if va & 0xFFF != 0 || off & 0xFFF != 0 || va + vs > end {
            return Err(ENOEXEC);
        }
        let prot = PROT_READ | if c >> 31 != 0 { PROT_WRITE } else { 0 } | if c & 0x2000_0000 != 0 { PROT_EXEC } else { 0 };
        if raw > 0 {
            m.insert(va, Vma { end: va + raw, prot, shared: false, node: Some((lib.clone(), off)), grows: false });
        }
        if vs > raw {
            m.insert(va + raw, Vma { end: va + vs, prot, shared: false, node: None, grows: false });
        }
    }
    Ok((base, base + u32_at(&h, 24 + 16) as u64, end, bits32))
}

/// Il traduttore per i programmi ARM a 64 bit (qemu, collegato da solo).
const ARM: &str = "/usr/lib/osu-arm/qemu-aarch64";
const EM_AARCH64: u16 = 0xB7;
/// Su ARM64: il traduttore dei programmi Linux per Intel/AMD.
#[cfg(target_arch = "aarch64")]
const INTEL: &str = "/usr/bin/qemu-x86_64-static";

pub struct Loaded {
    /// Il file aperto: per gli script lo script stesso, non l'interprete.
    pub program: Arc<Node>,
    pub bits32: bool,
    pub mm: MmRef,
    pub entry: u64,
    pub sp: u64,
    pub exe: String,
    pub name: String,
    pub cmdline: Vec<u8>,
}

/// Prepara un programma in un nuovo spazio di indirizzamento.
pub fn load(cwd: &Arc<Node>, path: &str, node: Option<Arc<Node>>, mut argv: Vec<Vec<u8>>, envp: Vec<Vec<u8>>, uid: u32, depth: u32) -> Result<Loaded, i32> {
    let n = match node {
        Some(n) => n,
        None => fs::walk(cwd, path, true)?.node.ok_or(ENOENT)?,
    };
    if n.is_dir() || !matches!(n.i.g().kind, fs::Kind::File) {
        return Err(EACCES);
    }
    n.prepare()?;
    let mut first = [0u8; 256];
    let k = n.read_at(0, &mut first)?;
    // I programmi Windows non hanno il permesso di esecuzione di Unix.
    let windows = k > 64 && &first[..2] == b"MZ";
    if !windows && n.i.g().mode & 0o111 == 0 && !n.i.g().host {
        return Err(EACCES);
    }
    if k > 2 && &first[..2] == b"#!" {
        if depth > 4 {
            return Err(ELOOP);
        }
        let line = first[2..k].split(|&c| c == b'\n').next().unwrap_or(&[]);
        let line = String::from_utf8_lossy(line).trim().to_string();
        let (interp, arg) = match line.split_once([' ', '\t']) {
            Some((a, b)) => (a.to_string(), Some(b.trim().to_string())),
            None => (line, None),
        };
        let mut v = alloc::vec![interp.clone().into_bytes()];
        if let Some(a) = arg {
            v.push(a.into_bytes());
        }
        v.push(path.as_bytes().to_vec());
        v.extend(argv.drain(..).skip(1));
        let mut l = load(cwd, &interp, None, v, envp, uid, depth + 1)?;
        l.name = path.rsplit('/').next().unwrap_or(path).to_string();
        l.program = n;
        return Ok(l);
    }
    // Il tipo di processore di un programma Windows sta nella testata PE, di solito oltre i primi 256 byte.
    let pe_arm = windows && {
        let mut m = [0u8; 6];
        n.read_at(u32_at(&first, 60) as u64, &mut m)? == 6 && &m[..4] == b"PE\0\0" && u16_at(&m, 4) == 0xAA64
    };
    // Su ARM64 i programmi ARM sono di casa: si traducono invece quelli per Intel/AMD.
    #[cfg(target_arch = "aarch64")]
    if !windows && k > 64 && &first[..5] == b"\x7fELF\x02" && u16_at(&first, 18) == 0x3E {
        if depth > 4 {
            return Err(ELOOP);
        }
        let zero = if argv.is_empty() { path.as_bytes().to_vec() } else { argv.remove(0) };
        let full = if path.starts_with('/') { path.to_string() } else { alloc::format!("{}/{}", cwd.path().trim_end_matches('/'), path) };
        let mut v: Vec<Vec<u8>> = alloc::vec![INTEL.as_bytes().to_vec(), b"-0".to_vec(), zero, full.into_bytes()];
        v.append(&mut argv);
        let mut l = load(cwd, INTEL, None, v, envp, uid, depth + 1)?;
        l.name = path.rsplit('/').next().unwrap_or(path).to_string();
        return Ok(l);
    }
    #[cfg(target_arch = "x86_64")]
    if pe_arm || (k > 64 && &first[..5] == b"\x7fELF\x02" && u16_at(&first, 18) == EM_AARCH64) {
        // Programma per processori ARM: lo esegue il traduttore, che riceve lo stesso percorso e gli stessi argomenti.
        if depth > 4 {
            return Err(ELOOP);
        }
        let zero = if argv.is_empty() { path.as_bytes().to_vec() } else { argv.remove(0) };
        let full = if path.starts_with('/') { path.to_string() } else { alloc::format!("{}/{}", cwd.path().trim_end_matches('/'), path) };
        // Un processore senza "firma dei puntatori": tradurla costa piu' di tutto il resto.
        let mut v: Vec<Vec<u8>> = [ARM, "-cpu", "cortex-a76"].iter().map(|a| a.as_bytes().to_vec()).collect();
        if pe_arm {
            v.push(alloc::format!("{WINDOWS}/avvia_arm").into_bytes());
        } else {
            v.extend([b"-0".to_vec(), zero]);
        }
        v.push(full.into_bytes());
        v.append(&mut argv);
        let mut l = load(cwd, ARM, None, v, envp, uid, depth + 1)?;
        l.name = path.rsplit('/').next().unwrap_or(path).to_string();
        return Ok(l);
    }
    // Un programma Mac lanciato da un altro programma o dal Terminale: Mach-O per Intel, da solo o insieme ad altri.
    let mac = k > 32 && (first[..8] == [0xCF, 0xFA, 0xED, 0xFE, 7, 0, 0, 1] || (first[..7] == [0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0] && first[7] < 16));
    if mac && depth <= 4 {
        const MAC: &str = "/usr/local/bin/osu-mac";
        if !argv.is_empty() {
            argv.remove(0);
        }
        let full = if path.starts_with('/') { path.to_string() } else { alloc::format!("{}/{}", cwd.path().trim_end_matches('/'), path) };
        let mut v = alloc::vec![MAC.as_bytes().to_vec(), full.into_bytes()];
        v.append(&mut argv);
        let mut l = load(cwd, MAC, None, v, envp, uid, depth + 1)?;
        l.name = path.rsplit('/').next().unwrap_or(path).to_string();
        return Ok(l);
    }
    let h = if windows { Head { entry: 0, phoff: 0, phnum: 0, dynamic: false, i386: false, ph: Vec::new() } } else { header(&n)? };
    let mm = Mm::new().ok_or(ENOMEM)?;
    let m = mm.g();
    m.i386 = h.i386;
    let base = if h.dynamic && h.i386 { 0x5655_5000 + (crate::random::u64() & 0xFF) * 4096 } else if h.dynamic { 0x5555_5555_0000 + (crate::random::u64() & 0xFFFF) * 4096 } else { 0 };
    let base = if h.dynamic {
        let al = h.ph.iter().filter(|p| p.ty == PT_LOAD).map(|p| p.align).max().unwrap_or(4096).max(4096);
        base & !(al - 1)
    } else {
        base
    };
    let (base, mut entry, end, bits32) = if windows { map_windows(m, &n)? } else { (base, base + h.entry, map_image(m, &n, &h, base)?, h.i386) };
    let mut ibase = 0;
    if let Some(p) = h.ph.iter().find(|p| p.ty == PT_INTERP) {
        let mut v = alloc::vec![0u8; p.filesz as usize];
        n.read_at(p.off, &mut v)?;
        // Il nome finisce al primo zero: qualche programma ci mette altro dopo.
        let v = v.split(|c| *c == 0).next().unwrap_or(&[]);
        let ip = String::from_utf8_lossy(v).into_owned();
        let inode = fs::walk(&fs::root(), &ip, true)?.node.ok_or(ENOENT)?;
        inode.prepare()?;
        let ih = header(&inode)?;
        if ih.i386 != h.i386 {
            return Err(ENOEXEC);
        }
        let span = ih.ph.iter().filter(|p| p.ty == PT_LOAD).map(|p| p.va + p.memsz).max().unwrap_or(0);
        ibase = m.find_hole((span + 0xFFF) & !0xFFF, m.top(), 4096).ok_or(ENOMEM)?;
        map_image(m, &inode, &ih, ibase)?;
        entry = ibase + ih.entry;
    }
    m.brk_start = end + 0x1000 * (16 + (crate::random::u64() & 0xFF));
    m.brk = m.brk_start;

    // Stack: cresce fino a 8 MiB.
    let top = if h.i386 { mm::STACK32 } else if bits32 { 0x7FFF_0000 } else { USER_TOP - (crate::random::u64() & 0xFFF) * 4096 };
    m.stack_top = top;
    // Su ARM64 ogni programma ha li' il pezzetto di codice con cui si torna dai gestori dei segnali.
    #[cfg(target_arch = "aarch64")]
    {
        m.insert(top, Vma { end: top + 4096, prot: PROT_READ | PROT_WRITE, shared: false, node: None, grows: false });
        poke(m, top, &crate::signal::CODE)?;
        m.protect(top, top + 4096, PROT_READ | PROT_EXEC);
    }
    #[cfg(target_arch = "x86_64")]
    if h.i386 {
        // Il pezzo di codice che i programmi a 32 bit usano per chiamare il sistema (AT_SYSINFO) e per
        // tornare dai gestori dei segnali.
        m.insert(top, Vma { end: top + 4096, prot: PROT_READ | PROT_WRITE, shared: false, node: None, grows: false });
        poke(m, top, &crate::compat::CODE)?;
        m.protect(top, top + 4096, PROT_READ | PROT_EXEC);
    }
    m.insert(top - 0x21000, Vma { end: top, prot: PROT_READ | PROT_WRITE, shared: false, node: None, grows: true });
    let mut st: Vec<u8> = Vec::new(); // contenuto dal fondo verso l'alto
    let put = |st: &mut Vec<u8>, d: &[u8]| {
        // Le stringhe si accumulano in ordine inverso: qui si tiene conto solo della posizione.
        st.splice(0..0, d.iter().copied());
        top - st.len() as u64
    };
    let total: usize = argv.iter().chain(envp.iter()).map(|x| x.len() + 1).sum();
    if total > 6 << 20 {
        return Err(E2BIG);
    }
    let mut strings: Vec<u8> = Vec::with_capacity(total + 256);
    let mut arg_off = Vec::new();
    let mut env_off = Vec::new();
    for a in &argv {
        arg_off.push(strings.len());
        strings.extend_from_slice(a);
        strings.push(0);
    }
    let env_start = strings.len();
    for e in &envp {
        env_off.push(strings.len());
        strings.extend_from_slice(e);
        strings.push(0);
    }
    let env_end = strings.len();
    let exe = n.path();
    let exe_off = strings.len();
    strings.extend_from_slice(exe.as_bytes());
    strings.push(0);
    let plat_off = strings.len();
    #[cfg(target_arch = "x86_64")]
    strings.extend_from_slice(if h.i386 { b"i686\0" } else { b"x86_64\0" });
    #[cfg(target_arch = "aarch64")]
    strings.extend_from_slice(b"aarch64\0");
    let rnd_off = strings.len();
    let mut rnd = [0u8; 16];
    crate::random::fill(&mut rnd);
    strings.extend_from_slice(&rnd);
    while strings.len() % 16 != 0 {
        strings.push(0);
    }
    let sbase = put(&mut st, &strings);
    let cpuid = crate::arch::hwcap();
    let mut aux: Vec<(u64, u64)> = alloc::vec![
        (3, base + h.ph.iter().find(|p| p.ty == PT_LOAD && p.off <= h.phoff && h.phoff < p.off + p.filesz).map(|p| p.va + h.phoff - p.off).unwrap_or(h.phoff)),
        (4, if h.i386 { 32 } else { 56 }), (5, h.phnum), (6, 4096), (7, ibase), (8, 0), (9, base + h.entry),
        (11, uid as u64), (12, uid as u64), (13, uid as u64), (14, uid as u64), (16, cpuid), (17, 100), (23, 0),
        (15, sbase + plat_off as u64), (25, sbase + rnd_off as u64), (31, sbase + exe_off as u64),
        #[cfg(target_arch = "x86_64")]
        (26, if gdt::FSGSBASE.load(Ordering::Relaxed) { 2 } else { 0 }),
        (51, 3632),
    ];
    if h.i386 {
        aux.push((32, top));
    }
    aux.push((0, 0));
    let words = 1 + argv.len() + 1 + envp.len() + 1 + aux.len() * 2;
    let word = if h.i386 { 4 } else { 8 };
    let sp = (sbase - (words * word) as u64) & !15;
    let mut w: Vec<u64> = Vec::with_capacity(words);
    w.push(argv.len() as u64);
    w.extend(arg_off.iter().map(|o| sbase + *o as u64));
    w.push(0);
    w.extend(env_off.iter().map(|o| sbase + *o as u64));
    w.push(0);
    for (a, b) in &aux {
        w.push(*a);
        w.push(*b);
    }
    let wb: Vec<u8> = w.iter().flat_map(|x| x.to_le_bytes().into_iter().take(word)).collect();
    poke(m, sbase, &strings)?;
    poke(m, sp, &wb)?;
    m.arg = (sbase, sbase + env_start as u64);
    m.env = (sbase + env_start as u64, sbase + env_end as u64);
    m.auxv = aux.iter().flat_map(|(a, b)| [*a, *b]).flat_map(|x| x.to_le_bytes().into_iter().take(word)).collect();
    let cmdline = strings[..env_start].to_vec();
    Ok(Loaded { program: n, bits32, mm, entry, sp, name: exe.rsplit('/').next().unwrap_or("").to_string(), exe, cmdline })
}

/// Scrive in uno spazio di indirizzamento non attivo.
pub fn poke(m: &mut Mm, a: u64, d: &[u8]) -> Result<(), i32> {
    let mut o = 0;
    while o < d.len() {
        let va = a + o as u64;
        if m.fault(va, true, false) != mm::Fault::Ok {
            return Err(EFAULT);
        }
        let pa = *crate::paging::pte(m.pml4, va, false, true).ok_or(EFAULT)? & crate::paging::ADDR;
        let po = (va & 0xFFF) as usize;
        let k = (4096 - po).min(d.len() - o);
        unsafe { core::ptr::copy_nonoverlapping(d[o..].as_ptr(), crate::paging::phys_to_virt(pa).add(po), k) };
        o += k;
    }
    Ok(())
}

pub fn user_regs(l: &Loaded) -> Regs {
    Regs::user(l.entry, l.sp, l.bits32)
}

/// execve: sostituisce il programma del processo corrente.
pub fn exec(regs: &mut Regs, path: &str, node: Option<Arc<Node>>, argv: Vec<Vec<u8>>, envp: Vec<Vec<u8>>) -> Result<(), i32> {
    let p = cur_proc().clone();
    let pp = proc();
    let l = load(&pp.cwd, path, node, argv, envp, pp.uid, 0)?;
    crate::guardia::executed(&l.program);
    // Da qui non si torna indietro: gli altri thread devono finire.
    let me = current().slot;
    process::kill_threads(&p, Some(me));
    while pp.threads.len() > 1 {
        process::begin_wait();
        process::block(crate::time::mono_ns() + 1_000_000);
        if current().killed {
            process::exit_thread(0);
        }
    }
    *regs = user_regs(&l);
    process::switch_mm(l.mm);
    process::reset_cpu_state();
    pp.exe = l.exe;
    pp.cmdline = l.cmdline;
    let nb = l.name.as_bytes();
    let k = nb.len().min(15);
    current().name = [0; 16];
    current().name[..k].copy_from_slice(&nb[..k]);
    pp.name = l.name;
    pp.dumpable = 1;
    pp.timers.clear();
    let t = current();
    t.clear_tid = 0;
    t.robust = 0;
    t.altstack = (0, 0, 2);
    // I gestori dei segnali tornano predefiniti; "ignora" resta.
    let mut acts = *pp.actions.g();
    for a in acts.iter_mut() {
        if a.handler > 1 {
            *a = Default::default();
        }
    }
    pp.actions = Arc::new(crate::smp::Bkl::new(acts));
    // Tabella dei file propria, chiudendo quelli segnati close-on-exec.
    let mut fds = Vec::new();
    for f in pp.files.g().fds.iter() {
        fds.push(match f {
            Some((f, false)) => Some((f.clone(), false)),
            _ => None,
        });
    }
    pp.files = Arc::new(crate::smp::Bkl::new(process::Files { fds }));
    if let Some(v) = t.vfork_done.take() {
        v.wake_all();
    }
    Ok(())
}
