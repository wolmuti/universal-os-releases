//! Caricatore ELF64 minimo: il primo passo verso la personalita' Linux.

use crate::paging::{AddressSpace, phys_to_virt};

const PT_LOAD: u32 = 1;
const PF_W: u32 = 2;
pub const USER_LIMIT: u64 = 0x0000_8000_0000_0000;

#[derive(Debug)]
pub enum ElfError {
    NotElf,
    NotX86_64,
    BadSegment,
    OutOfMemory,
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

/// Carica i segmenti PT_LOAD nello spazio del processo e restituisce l'entry point.
pub fn load(image: &[u8], space: &AddressSpace) -> Result<u64, ElfError> {
    if image.len() < 64 || &image[0..4] != b"\x7fELF" {
        return Err(ElfError::NotElf);
    }
    if image[4] != 2 || image[5] != 1 || u16_at(image, 18) != 0x3E {
        return Err(ElfError::NotX86_64);
    }
    let entry = u64_at(image, 24);
    let phoff = u64_at(image, 32) as usize;
    let phentsize = u16_at(image, 54) as usize;
    let phnum = u16_at(image, 56) as usize;

    for i in 0..phnum {
        let h = phoff + i * phentsize;
        if h + 56 > image.len() {
            return Err(ElfError::BadSegment);
        }
        if u32_at(image, h) != PT_LOAD {
            continue;
        }
        let flags = u32_at(image, h + 4);
        let offset = u64_at(image, h + 8) as usize;
        let vaddr = u64_at(image, h + 16);
        let filesz = u64_at(image, h + 32) as usize;
        let memsz = u64_at(image, h + 40);
        if vaddr.checked_add(memsz).map_or(true, |e| e > USER_LIMIT) || offset + filesz > image.len() {
            return Err(ElfError::BadSegment);
        }
        let start = vaddr & !0xFFF;
        let end = (vaddr + memsz + 0xFFF) & !0xFFF;
        let mut page = start;
        while page < end {
            let phys = space.map_user_page(page, flags & PF_W != 0).ok_or(ElfError::OutOfMemory)?;
            // Copia la parte di file che cade in questa pagina (il resto resta a zero = .bss).
            let seg_lo = vaddr.max(page);
            let seg_hi = (vaddr + filesz as u64).min(page + 4096);
            if seg_lo < seg_hi {
                let src = offset + (seg_lo - vaddr) as usize;
                let len = (seg_hi - seg_lo) as usize;
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        image.as_ptr().add(src),
                        phys_to_virt(phys).add((seg_lo - page) as usize),
                        len,
                    );
                }
            }
            page += 4096;
        }
    }
    Ok(entry)
}
