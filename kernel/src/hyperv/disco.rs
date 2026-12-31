//! Dischi e lettori CD: comandi SCSI dentro pacchetti del VMBus.

use super::{Channel, guid, offers, u32a, words};
use crate::scsi::{Dir, Hba};
use alloc::boxed::Box;
use alloc::vec::Vec;

struct Store {
    c: Channel,
}

/// Il pacchetto comune: operazione, "voglio risposta", stato, poi 52 posizioni per la richiesta.
fn packet(op: u32, rest: &[u8]) -> Vec<u8> {
    let mut p = words(&[op, 1, 0]);
    p.extend(rest);
    p.resize(64, 0);
    p
}

pub fn init(list: &mut Vec<crate::ide::Drive>) {
    let kind = guid(0xBA61_63D9, 0x04A1, 0x4D29, [0xB6, 0x05, 0x72, 0xE2, 0xFF, 0xB1, 0xDC, 0x7F]);
    for o in offers(kind) {
        match Channel::open(&o).and_then(Store::new) {
            Some(s) => {
                let n = crate::ide::next_id();
                crate::scsi::add(Box::new(s), n, list);
            }
            None => crate::serial_log(format_args!("[hyperv] controller dei dischi non avviato")),
        }
    }
}

impl Store {
    fn new(c: Channel) -> Option<Store> {
        let mut s = Store { c };
        s.simple(7, &[])?;
        // Dalla versione di Windows 10 a quella di Windows 8.
        [0x0602u16, 0x0600, 0x0501].into_iter().find(|v| s.simple(9, &v.to_le_bytes()).is_some())?;
        s.simple(10, &[])?;
        s.simple(8, &[])?;
        Some(s)
    }
    fn simple(&mut self, op: u32, rest: &[u8]) -> Option<Vec<u8>> {
        self.c.ask(&packet(op, rest), None, 5000, |_, _| {}).filter(|r| u32a(r, 0) == 1 && u32a(r, 8) == 0)
    }
}

impl Hba for Store {
    fn name(&self) -> &'static str {
        "Hyper-V"
    }
    fn targets(&self) -> core::ops::Range<u8> {
        0..64
    }
    /// Il "bersaglio" qui e' il numero di unita' (LUN) del controller.
    fn exec(&mut self, lun: u8, cdb: &[u8], buf: u64, len: usize, dir: Dir) -> Result<u8, &'static str> {
        let mut r = [0u8; 52];
        r[0] = 52;
        r[7] = lun;
        r[8] = cdb.len() as u8;
        r[9] = 20;
        r[10] = match dir {
            Dir::Out => 0,
            Dir::In => 1,
            Dir::None => 2,
        };
        r[12..16].copy_from_slice(&(len as u32).to_le_bytes());
        r[16..16 + cdb.len()].copy_from_slice(cdb);
        let flags: u32 = 8 | match dir {
            Dir::In => 0x40,
            Dir::Out => 0x80,
            Dir::None => 0,
        };
        r[40..44].copy_from_slice(&flags.to_le_bytes());
        r[44..48].copy_from_slice(&60u32.to_le_bytes());
        let frames = (len > 0 && dir != Dir::None).then_some((buf, len));
        let a = self.c.ask(&packet(3, &r), frames, 60_000, |_, _| {}).ok_or("il disco non risponde")?;
        // Dentro la risposta: stato del controller (in basso) e stato SCSI.
        let (srb, scsi) = (a.get(14).copied().unwrap_or(0xFF) & 0x3F, a.get(15).copied().unwrap_or(0xFF));
        match (srb, scsi) {
            (1 | 0x12, _) => Ok(0),
            (_, 0) => Err("il disco non risponde"),
            (_, s) => Ok(s),
        }
    }
}
