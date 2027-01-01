//! I servizi UEFI che restano dopo l'avvio: qui solo le variabili, per dire al firmware di
//! partire da Wolmuti OS quando sul computer ci sono anche altri sistemi.
//!
//! Il firmware lavora con gli indirizzi fisici: durante la chiamata si usa una tabella delle pagine
//! a parte, con le sue zone di memoria al loro posto.

use crate::paging;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

struct Firmware {
    table: u64,
    /// Inizio e pagine delle zone da rendere visibili.
    areas: Vec<(u64, u64)>,
}

static FW: Mutex<Option<Firmware>> = Mutex::new(None);

type R<T> = Result<T, &'static str>;
type Get = unsafe extern "efiapi" fn(*const u16, *const [u8; 16], *mut u32, *mut usize, *mut u8) -> usize;
type Set = unsafe extern "efiapi" fn(*const u16, *const [u8; 16], u32, usize, *const u8) -> usize;

/// EFI_GLOBAL_VARIABLE.
const GLOBAL: [u8; 16] = [0x61, 0xDF, 0xE4, 0x8B, 0xCA, 0x93, 0xD2, 0x11, 0xAA, 0x0D, 0x00, 0xE0, 0x98, 0x03, 0x2B, 0x8C];
const NOT_FOUND: usize = 14 | 1 << 63;
/// Conservata, visibile prima e dopo l'avvio.
const KEEP: u32 = 7;

/// All'avvio: `map` e' la mappa della memoria come la da' il firmware.
pub fn init(table: u64, map: &[u8], size: usize) {
    if size < 40 || table == 0 {
        return;
    }
    let l = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let areas = map
        .chunks_exact(size)
        // Codice e dati del firmware (anche quelli dell'avvio: qualche firmware li usa ancora), ACPI, registri.
        .filter(|d| matches!(l(d, 0) as u32, 0 | 3..=6 | 9..=12) && (l(d, 32) >> 63 != 0 || l(d, 24) < 1 << 18))
        .map(|d| (l(d, 8), l(d, 24)))
        .collect();
    *FW.lock() = Some(Firmware { table, areas });
}

#[repr(C, align(16))]
struct Fx([u8; 512]);

/// Esegue `f` con il firmware raggiungibile; riceve l'indirizzo della tabella dei servizi.
#[cfg(target_arch = "aarch64")]
fn with<T>(_f: impl FnOnce(u64) -> R<T>) -> R<T> {
    Err("su ARM64 i servizi del firmware non si chiamano: l'avvio usa il percorso predefinito")
}
#[cfg(target_arch = "x86_64")]
fn with<T>(f: impl FnOnce(u64) -> R<T>) -> R<T> {
    let g = FW.lock();
    let fw = g.as_ref().ok_or("il firmware non e' raggiungibile")?;
    let space = paging::new_space().ok_or("memoria piena")?;
    let map = |start: u64, n: u64| -> R<()> {
        for i in 0..n {
            let a = (start & !0xFFF) + i * 4096;
            *paging::pte(space, a, true, false).ok_or("memoria piena")? = a | 3;
        }
        Ok(())
    };
    map(fw.table, 2)?;
    for (s, n) in &fw.areas {
        map(*s, *n)?;
    }
    without_interrupts(|| {
        let old = paging::read_cr3();
        let mut fx = Fx([0; 512]);
        unsafe {
            core::arch::asm!("fxsave64 [{}]", in(reg) &mut fx);
            paging::write_cr3(space);
            // Firma "IBI SYST", poi i servizi che restano.
            let r = if (fw.table as *const u64).read_unaligned() == 0x5453_5953_2049_4249 { f(((fw.table + 88) as *const u64).read_unaligned()) } else { Err("il firmware non e' raggiungibile") };
            paging::write_cr3(old);
            core::arch::asm!("fxrstor64 [{}]", in(reg) &fx);
            r
        }
    })
    // Le poche pagine delle tabelle restano occupate: si usa una volta sola, a fine installazione.
}

fn name(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn get(rs: u64, var: &str) -> R<Vec<u8>> {
    let mut b = vec![0u8; 4096];
    let (mut n, mut attr) = (b.len(), 0u32);
    let e = unsafe {
        let f: Get = core::mem::transmute(((rs + 72) as *const u64).read_unaligned());
        f(name(var).as_ptr(), &GLOBAL, &mut attr, &mut n, b.as_mut_ptr())
    };
    match e {
        0 => {
            b.truncate(n);
            Ok(b)
        }
        NOT_FOUND => Ok(Vec::new()),
        _ => Err("il firmware non risponde"),
    }
}

fn set(rs: u64, var: &str, data: &[u8]) -> R<()> {
    let e = unsafe {
        let f: Set = core::mem::transmute(((rs + 88) as *const u64).read_unaligned());
        f(name(var).as_ptr(), &GLOBAL, KEEP, data.len(), data.as_ptr())
    };
    if e == 0 { Ok(()) } else { Err("il firmware non accetta la voce di avvio") }
}

const LABEL: &str = "Wolmuti OS";
/// Il nome fino alla 1.3: la sua voce si riusa, cosi' non ne restano due.
const OLD_LABEL: &str = "Universal OS";

/// Mette Wolmuti OS per primo nell'elenco di avvio. Le altre voci restano, dopo.
pub fn add_boot_entry(number: u32, start: u64, blocks: u64, id: &[u8; 16]) -> R<()> {
    let mut path = Vec::new();
    path.extend_from_slice(&[4, 1, 42, 0]);
    path.extend_from_slice(&number.to_le_bytes());
    path.extend_from_slice(&start.to_le_bytes());
    path.extend_from_slice(&blocks.to_le_bytes());
    path.extend_from_slice(id);
    path.extend_from_slice(&[2, 2]);
    let file: Vec<u8> = name("\\EFI\\BOOT\\BOOTX64.EFI").iter().flat_map(|c| c.to_le_bytes()).collect();
    path.extend_from_slice(&[4, 4]);
    path.extend_from_slice(&(file.len() as u16 + 4).to_le_bytes());
    path.extend_from_slice(&file);
    path.extend_from_slice(&[0x7F, 0xFF, 4, 0]);
    let label: Vec<u8> = name(LABEL).iter().flat_map(|c| c.to_le_bytes()).collect();
    let old: Vec<u8> = name(OLD_LABEL).iter().flat_map(|c| c.to_le_bytes()).collect();
    let mut opt = Vec::from(1u32.to_le_bytes());
    opt.extend_from_slice(&(path.len() as u16).to_le_bytes());
    opt.extend_from_slice(&label);
    opt.extend_from_slice(&path);
    with(|rs| {
        // Si riusa la voce di un'installazione precedente, altrimenti il primo numero libero.
        let mut slot = None;
        for i in 0..0x80u16 {
            let v = get(rs, &alloc::format!("Boot{i:04X}"))?;
            if v.is_empty() {
                slot = slot.or(Some(i));
            } else if [&label, &old].iter().any(|l| v.get(6..6 + l.len()) == Some(&l[..])) {
                slot = Some(i);
                break;
            }
        }
        let i = slot.ok_or("il firmware non accetta la voce di avvio")?;
        let order = get(rs, "BootOrder")?;
        set(rs, &alloc::format!("Boot{i:04X}"), &opt)?;
        let mut new = Vec::from(i.to_le_bytes());
        order.chunks_exact(2).filter(|c| **c != i.to_le_bytes()).for_each(|c| new.extend_from_slice(c));
        set(rs, "BootOrder", &new)
    })
}
