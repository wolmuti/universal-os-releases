//! Che computer e': marca, modello e versione del BIOS, dalle tabelle SMBIOS.
//! Numeri di serie e identificativi non si leggono nemmeno.

use crate::paging::map_mmio;
use alloc::string::{String, ToString};
use spin::Mutex;

#[derive(Clone, Default)]
pub struct Model {
    pub maker: String,
    pub name: String,
    /// Scheda madre, quando il computer non ha un nome.
    pub board: String,
    pub bios: String,
}

static MODEL: Mutex<Model> = Mutex::new(Model { maker: String::new(), name: String::new(), board: String::new(), bios: String::new() });

fn bytes(phys: u64, n: usize) -> Option<&'static [u8]> {
    if phys == 0 {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(map_mmio(phys, n as u64)? as *const u8, n) })
}

/// Indirizzi dati dal bootloader, fisici o nella mappa diretta; zero se manca.
pub fn init(old: u64, new: u64) {
    let h = crate::paging::hhdm();
    let phys = |a: u64| if a >= h { a - h } else { a };
    let long = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as u64;
    let table = bytes(phys(new), 24)
        .filter(|b| &b[..5] == b"_SM3_")
        .map(|b| (long(b, 16) | long(b, 20) << 32, long(b, 12) as usize))
        .or_else(|| bytes(phys(old), 31).filter(|b| &b[..4] == b"_SM_").map(|b| (long(b, 24), u16::from_le_bytes([b[22], b[23]]) as usize)));
    if let Some(m) = table.and_then(|(at, n)| bytes(at, n.min(256 << 10))).map(read) {
        *MODEL.lock() = m;
    }
}

fn read(mut b: &[u8]) -> Model {
    let mut m = Model::default();
    while b.len() >= 4 {
        let (kind, n) = (b[0], b[1] as usize);
        if n < 4 || n > b.len() {
            break;
        }
        let (body, rest) = b.split_at(n);
        // Dopo i campi, i testi: ognuno finisce con uno zero e l'elenco con due.
        let end = rest.windows(2).position(|w| w == [0, 0]).unwrap_or(rest.len());
        let text = |o: usize| -> String {
            let i = body.get(o).copied().unwrap_or(0) as usize;
            if i == 0 {
                return String::new();
            }
            let s = rest[..end].split(|c| *c == 0).nth(i - 1).unwrap_or(&[]);
            let s: String = s.iter().filter(|c| (32..127).contains(*c)).map(|c| *c as char).take(64).collect();
            let s = s.trim();
            // Le scritte che i produttori si dimenticano di cambiare.
            let l = s.to_lowercase();
            if ["to be filled", "o.e.m", "default string", "system manufacturer", "system product", "not specified", "not applicable"].iter().any(|x| l.contains(x)) { String::new() } else { s.to_string() }
        };
        let join = |a: String, b: String| if a.is_empty() || b.is_empty() { a + &b } else { a + " " + &b };
        match kind {
            0 if m.bios.is_empty() => m.bios = join(join(text(4), text(5)), text(8)),
            1 if m.name.is_empty() => {
                m.maker = text(4);
                // I Lenovo mettono il nome che si conosce nella versione.
                let (name, version) = (text(5), text(6));
                m.name = if m.maker.eq_ignore_ascii_case("lenovo") { join(version, name) } else { name };
            }
            2 if m.board.is_empty() => m.board = join(text(4), text(5)),
            127 => break,
            _ => {}
        }
        b = rest.get(end + 2..).unwrap_or(&[]);
    }
    m
}

pub fn get() -> Model {
    MODEL.lock().clone()
}

/// Una riga sola, vuota se il firmware non lo dice.
pub fn line() -> String {
    let m = get();
    if m.name.is_empty() {
        return if m.board.is_empty() { m.maker } else { m.board };
    }
    if m.maker.is_empty() || m.name.to_lowercase().starts_with(&m.maker.to_lowercase()) { m.name } else { m.maker + " " + &m.name }
}
