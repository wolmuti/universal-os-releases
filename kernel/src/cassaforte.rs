//! La cartella cifrata di un utente: i suoi documenti e i dati dei suoi programmi si aprono solo con la password.
//!
//! I documenti stanno in un volume exFAT cifrato, tagliato a pezzi da 8 MiB che si creano quando servono:
//!   /Cifrata/<utente>/chiave-a.txt, chiave-b.txt   la chiave, chiusa con la password e con il codice di recupero
//!   /Cifrata/<utente>/000/00000000.osu ...         i pezzi del volume
//! Finche' l'utente e' dentro, il suo volume prende il posto della partizione dati: programmi, cestino,
//! copie e condivisioni non si accorgono di niente. I file dei programmi (/home) li cifra `store`, uno per uno.
//!
//! Contenuto: AES-256 XTS. Chiave: casuale, chiusa con ChaCha20-Poly1305 e Argon2id.

use crate::block::{BlockDev, Extents};
use crate::exfat::{self, ExFat};
use crate::utenti::User;
use crate::vfs;
use crate::xts::Xts;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::{AeadInPlace, ChaCha20Poly1305, KeyInit};
use sha2::{Digest, Sha256};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

type R<T> = Result<T, &'static str>;

/// La cartella che contiene quelle cifrate. Da dentro il sistema non si vede.
pub const FOLDER: &str = "Cifrata";
/// Settori in un pezzo.
const PIECE: u64 = 16 * 1024;
const PIECE_BYTES: u64 = PIECE * 512;
const FULL: &str = "spazio su disco insufficiente";
const SHUT: &str = "la cartella cifrata e' chiusa";
const NOTE: &str = "Queste sono le cartelle cifrate degli utenti di Wolmuti OS.\r\nSi aprono solo da Wolmuti OS 1.2 o successivo, con la password dell'utente o il codice di recupero.\r\nNon cancellare e non cambiare niente qui dentro: i documenti andrebbero persi.\r\n\r\nThese are the encrypted folders of the Wolmuti OS users.\r\nThey open only from Wolmuti OS 1.2 or later, with the user's password or the recovery code.\r\nDo not delete or change anything in here: the documents would be lost.\r\n";

// ---------------- la chiave ----------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// I documenti stanno tutti nella cartella cifrata.
    On,
    /// Il volume e' ancora da preparare.
    New,
    /// Si stanno spostando dentro, o fuori: al prossimo ingresso si continua.
    In,
    Out,
}

#[derive(Clone)]
struct Slot {
    memory: u32,
    rounds: u32,
    salt: [u8; 16],
    nonce: [u8; 12],
    /// 64 byte di chiave e 16 di controllo.
    shut: Vec<u8>,
}

#[derive(Clone)]
struct Header {
    turn: u64,
    phase: Phase,
    sectors: u64,
    /// Password e codice di recupero.
    slots: [Slot; 2],
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0).then_some(())?;
    s.as_bytes().chunks(2).map(|c| u8::from_str_radix(core::str::from_utf8(c).ok()?, 16).ok()).collect()
}

/// La chiave ricavata da un segreto: lenta e affamata di memoria apposta.
pub(crate) fn stretch(secret: &str, salt: &[u8; 16], memory: u32, rounds: u32) -> R<[u8; 32]> {
    if !(8..=1 << 20).contains(&memory) || !(1..=64).contains(&rounds) {
        return Err("chiave della cartella cifrata rovinata");
    }
    let mut blocks: Vec<Block> = Vec::new();
    blocks.try_reserve_exact(memory as usize).map_err(|_| "memoria esaurita")?;
    blocks.resize(memory as usize, Block::default());
    let p = Params::new(memory, rounds, 1, Some(32)).map_err(|_| "chiave della cartella cifrata rovinata")?;
    let mut out = [0; 32];
    let r = Argon2::new(Algorithm::Argon2id, Version::V0x13, p).hash_password_into_with_memory(secret.as_bytes(), salt, &mut out, &mut blocks);
    blocks.fill(Block::default());
    r.map(|_| out).map_err(|_| "chiave della cartella cifrata rovinata")
}

impl Slot {
    fn new(master: &[u8; 64], secret: &str) -> R<Slot> {
        let (mut salt, mut nonce) = ([0; 16], [0; 12]);
        crate::random::fill(&mut salt);
        crate::random::fill(&mut nonce);
        // 64 MiB, meno sui computer con poca memoria.
        let memory = ((crate::memory::total_pages() * 4 / 16) as u32).clamp(8 * 1024, 64 * 1024);
        let k = stretch(secret, &salt, memory, 3)?;
        let mut shut = master.to_vec();
        ChaCha20Poly1305::new(&k.into()).encrypt_in_place(&nonce.into(), b"osu-cassaforte", &mut shut).map_err(|_| "cifratura non riuscita")?;
        Ok(Slot { memory, rounds: 3, salt, nonce, shut })
    }
    fn open(&self, secret: &str) -> R<Option<[u8; 64]>> {
        let k = stretch(secret, &self.salt, self.memory, self.rounds)?;
        let mut b = self.shut.clone();
        if ChaCha20Poly1305::new(&k.into()).decrypt_in_place(&self.nonce.into(), b"osu-cassaforte", &mut b).is_err() {
            return Ok(None);
        }
        Ok(b[..].try_into().ok())
    }
}

impl Header {
    fn text(&self) -> String {
        let phase = match self.phase {
            Phase::On => "chiusa",
            Phase::New => "nuova",
            Phase::In => "entra",
            Phase::Out => "esce",
        };
        let mut s = format!("osu-cassaforte 1\nturno {}\nstato {phase}\nsettori {}\n", self.turn, self.sectors);
        for (n, k) in ["password", "recupero"].iter().zip(&self.slots) {
            s += &format!("{n} {} {} {} {} {}\n", k.memory, k.rounds, hex(&k.salt), hex(&k.nonce), hex(&k.shut));
        }
        let c = hex(&Sha256::digest(s.as_bytes()));
        s + "controllo " + &c + "\n"
    }

    fn parse(raw: &[u8]) -> Option<Header> {
        let s = core::str::from_utf8(raw).ok()?;
        let at = s.find("controllo ")?;
        if s[at + 10..].trim() != hex(&Sha256::digest(&raw[..at])) {
            return None;
        }
        let mut l = s[..at].lines().map(|l| l.split(' ').collect::<Vec<_>>());
        let mut next = |name: &str, n: usize| l.next().filter(|v| v[0] == name && v.len() == n);
        (next("osu-cassaforte", 2)?[1] == "1").then_some(())?;
        let turn = next("turno", 2)?[1].parse().ok()?;
        let phase = match next("stato", 2)?[1] {
            "chiusa" => Phase::On,
            "nuova" => Phase::New,
            "entra" => Phase::In,
            "esce" => Phase::Out,
            _ => return None,
        };
        let sectors = next("settori", 2)?[1].parse().ok()?;
        let mut slot = |name: &str| {
            let v = next(name, 6)?;
            Some(Slot { memory: v[1].parse().ok()?, rounds: v[2].parse().ok()?, salt: unhex(v[3])?.try_into().ok()?, nonce: unhex(v[4])?.try_into().ok()?, shut: unhex(v[5]).filter(|x| x.len() == 80)? })
        };
        Some(Header { turn, phase, sectors, slots: [slot("password")?, slot("recupero")?] })
    }

    fn read(d: &ExFat, dir: &str) -> Option<Header> {
        ["a", "b"].iter().filter_map(|x| Header::parse(&d.read(&format!("/{FOLDER}/{dir}/chiave-{x}.txt")).ok()?)).max_by_key(|h| h.turn)
    }

    /// Le due copie una dopo l'altra: se la corrente salta, una buona resta sempre.
    fn write(&mut self, d: &mut ExFat, dir: &str) -> R<()> {
        self.turn += 1;
        let s = self.text();
        for x in if self.turn % 2 == 0 { ["a", "b"] } else { ["b", "a"] } {
            let p = format!("/{FOLDER}/{dir}/chiave-{x}.txt");
            d.write(&p, s.as_bytes())?;
            if d.read(&p)? != s.as_bytes() {
                return Err("errore di scrittura");
            }
        }
        Ok(())
    }
}

/// Senza 0, 1, I, L, O e U: si detta e si ricopia senza sbagliare.
const LETTERS: &[u8; 30] = b"23456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Un codice di recupero nuovo: sei gruppi di cinque, 147 bit.
fn new_code() -> String {
    let mut out = String::new();
    while out.len() < 35 {
        let mut b = [0u8; 1];
        crate::random::fill(&mut b);
        if b[0] < 240 {
            if out.len() % 6 == 5 {
                out.push('-');
            }
            out.push(LETTERS[b[0] as usize % 30] as char);
        }
    }
    out
}

fn code_letters(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

// ---------------- il volume ----------------

#[derive(Clone)]
enum Piece {
    None,
    There,
    Here(Arc<Vec<(u64, u64)>>),
}

/// Il disco finto che sta nei pezzi: chi legge e scrive non vede la cifratura.
pub struct Vault {
    /// La partizione dati vera. Vuota dopo la chiusura.
    outer: Mutex<Option<ExFat>>,
    dev: Arc<dyn BlockDev>,
    key: Xts,
    dir: String,
    sectors: u64,
    map: Mutex<Vec<Piece>>,
}

fn piece_path(dir: &str, i: usize) -> String {
    format!("/{FOLDER}/{dir}/{:03}/{i:08}.osu", i / 256)
}

impl Vault {
    fn new(outer: ExFat, dir: &str, sectors: u64, master: &[u8; 64]) -> Result<Arc<Vault>, (ExFat, &'static str)> {
        let mut map = alloc::vec![Piece::None; sectors.div_ceil(PIECE) as usize];
        let root = format!("/{FOLDER}/{dir}");
        let list = match outer.list(&root) {
            Ok(l) => l,
            Err(e) => return Err((outer, e)),
        };
        for d in list.into_iter().filter(|e| e.is_dir) {
            let l = match outer.list(&format!("{root}/{}", d.name)) {
                Ok(l) => l,
                Err(e) => return Err((outer, e)),
            };
            for f in l.iter().filter(|f| f.size == PIECE_BYTES) {
                if let Some(p) = f.name.strip_suffix(".osu").and_then(|n| n.parse::<usize>().ok()).and_then(|i| map.get_mut(i)) {
                    *p = Piece::There;
                }
            }
        }
        Ok(Arc::new(Vault { dev: outer.device(), outer: Mutex::new(Some(outer)), key: Xts::new(master), dir: dir.into(), sectors, map: Mutex::new(map) }))
    }

    /// Lavora sulla partizione vera.
    fn outer<T>(&self, f: impl FnOnce(&mut ExFat) -> R<T>) -> R<T> {
        without_interrupts(|| f(self.outer.lock().as_mut().ok_or(SHUT)?))
    }

    /// Dove sta un pezzo; con `make` lo crea se manca.
    fn piece(&self, i: usize, make: bool) -> R<Option<Arc<Vec<(u64, u64)>>>> {
        self.outer(|d| {
            let now = self.map.lock().get(i).cloned().ok_or("fuori dalla cartella cifrata")?;
            let p = piece_path(&self.dir, i);
            let runs = match now {
                Piece::Here(r) => return Ok(Some(r)),
                Piece::There => d.extents(&p)?.1,
                Piece::None if !make => return Ok(None),
                Piece::None => {
                    let folder = &p[..p.len() - 13];
                    if d.stat(folder).is_err() {
                        d.mkdir(folder)?;
                    }
                    make_file(d, &p, PIECE_BYTES)?
                }
            };
            let runs = Arc::new(runs);
            self.map.lock()[i] = Piece::Here(runs.clone());
            Ok(Some(runs))
        })
    }

    fn count(&self) -> u64 {
        without_interrupts(|| self.map.lock().iter().filter(|p| !matches!(p, Piece::None)).count() as u64)
    }

    /// Toglie i pezzi rimasti senza niente dentro.
    fn trim(&self, inner: &ExFat) {
        let n = without_interrupts(|| self.map.lock().len());
        for i in 0..n {
            let there = without_interrupts(|| !matches!(self.map.lock()[i], Piece::None));
            if there && !inner.any_used(i as u64 * PIECE, PIECE) {
                let _ = self.outer(|d| {
                    d.remove(&piece_path(&self.dir, i))?;
                    self.map.lock()[i] = Piece::None;
                    Ok(())
                });
            }
        }
    }
}

/// Un file lungo `len` ancora da riempire, anche a pezzi se il disco e' frammentato.
fn make_file(d: &mut ExFat, p: &str, len: u64) -> R<Vec<(u64, u64)>> {
    if len > d.free_bytes() {
        return Err(FULL);
    }
    match d.reserve(p, len) {
        Err(FULL) => {
            d.write(p, &[])?;
            if let Err(e) = d.set_len(p, len, len) {
                let _ = d.remove(p);
                return Err(e);
            }
            Ok(d.extents(p)?.1)
        }
        r => r,
    }
}

impl BlockDev for Vault {
    fn sectors(&self) -> u64 {
        self.sectors
    }
    fn read(&self, mut lba: u64, mut buf: &mut [u8]) -> R<()> {
        while !buf.is_empty() {
            let k = ((PIECE - lba % PIECE) as usize * 512).min(buf.len());
            let (a, b) = buf.split_at_mut(k);
            match self.piece((lba / PIECE) as usize, false)? {
                Some(runs) => {
                    Extents::new(self.dev.clone(), &runs).read(lba % PIECE, a)?;
                    self.key.decrypt(lba, a);
                }
                None => a.fill(0),
            }
            lba += (k / 512) as u64;
            buf = b;
        }
        Ok(())
    }
    fn write(&self, mut lba: u64, mut buf: &[u8]) -> R<()> {
        while !buf.is_empty() {
            let k = ((PIECE - lba % PIECE) as usize * 512).min(buf.len()).min(1 << 20);
            let (a, b) = buf.split_at(k);
            // Gli zeri in un pezzo che non c'e' ci sono gia'.
            let zero = a.iter().all(|x| *x == 0);
            if let Some(runs) = self.piece((lba / PIECE) as usize, !zero)? {
                let mut c = a.to_vec();
                self.key.encrypt(lba, &mut c);
                crate::copia::put(&*self.dev, &runs, lba % PIECE, &c)?;
            }
            lba += (k / 512) as u64;
            buf = b;
        }
        Ok(())
    }
    fn spare(&self) -> Option<u64> {
        // Due pezzi di margine: servono alle tabelle.
        let free = self.outer(|d| Ok(d.free_bytes())).unwrap_or(0);
        Some((free + self.count() * PIECE_BYTES).saturating_sub(2 * PIECE_BYTES))
    }
}

// ---------------- aperta e chiusa ----------------

struct Open {
    uid: u32,
    dir: String,
    master: [u8; 64],
    vault: Arc<Vault>,
    home: Arc<Xts>,
    mark: u32,
    phase: Phase,
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { core::ptr::write_volatile(&mut self.master, [0; 64]) };
    }
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Option<Open>) -> T) -> T {
    without_interrupts(|| f(&mut OPEN.lock()))
}

/// Lavora sulla partizione dati vera, aperta o no la cartella di qualcuno.
fn outer<T>(f: impl FnOnce(&mut ExFat) -> R<T>) -> R<T> {
    match with(|o| o.as_ref().map(|o| o.vault.clone())) {
        Some(v) => v.outer(f),
        None => vfs::with(|v| f(v.data.as_mut().ok_or("dati non montati")?)),
    }
}

/// Lo spazio occupato della partizione vera, per la copia dell'intero computer.
pub fn used_map() -> Option<Vec<u8>> {
    let v = with(|o| o.as_ref().map(|o| o.vault.clone()))?;
    v.outer(|d| Ok(d.used_map())).ok()
}

/// Questo utente ha la cartella cifrata?
pub fn has(u: &User) -> bool {
    has_dir(&u.dir)
}
pub fn has_dir(dir: &str) -> bool {
    outer(|d| Ok(Header::read(d, dir).is_some())).unwrap_or(false)
}
/// La cartella di chi sta usando il computer e' cifrata e aperta?
pub fn active() -> bool {
    with(|o| o.is_some())
}

/// Che cosa fare dei file di un programma quando si salvano.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// Come sono.
    Leave,
    Plain,
    Hidden,
}
pub fn want(path: &str) -> Want {
    with(|o| match o {
        None => Want::Leave,
        Some(o) => {
            let inside = path.strip_prefix("/home/").and_then(|p| p.strip_prefix(o.dir.as_str())).is_some_and(|p| p.starts_with('/'));
            if inside && o.phase != Phase::Out { Want::Hidden } else { Want::Plain }
        }
    })
}
pub fn home_key() -> Option<Arc<Xts>> {
    with(|o| o.as_ref().map(|o| o.home.clone()))
}

/// Il segno della chiave dei programmi: distingue i file cifrati dei vari utenti. Zero: nessuna chiave aperta.
pub fn home_mark() -> u32 {
    with(|o| o.as_ref().map_or(0, |o| o.mark))
}

fn derive(master: &[u8; 64], what: &str) -> [u8; 64] {
    use hmac::Mac;
    let mac = |n: u8| {
        let mut m = <hmac::Hmac<Sha256> as Mac>::new_from_slice(master).expect("chiave");
        m.update(what.as_bytes());
        m.update(&[n]);
        <[u8; 32]>::from(m.finalize().into_bytes())
    };
    let mut k = [0; 64];
    k[..32].copy_from_slice(&mac(1));
    k[32..].copy_from_slice(&mac(2));
    k
}

/// Mette il volume dell'utente al posto della partizione dati.
fn mount(u: &User, h: &Header, master: [u8; 64], fresh: bool) -> R<()> {
    let vault = vfs::with(|v| {
        let outer = v.data.take().ok_or("dati non montati")?;
        Vault::new(outer, &u.dir, h.sectors, &derive(&master, "documenti")).map_err(|(d, e)| {
            v.data = Some(d);
            e
        })
    })?;
    let r = if fresh { exfat::format(&*vault, "CIFRATA", 512) } else { Ok(()) };
    match r.and_then(|_| ExFat::open(vault.clone())) {
        Ok(d) => {
            vfs::with(|v| v.data = Some(d));
            let home = Arc::new(Xts::new(&derive(&master, "programmi")));
            let k = derive(&master, "segno");
            let mark = u32::from_le_bytes([k[0], k[1], k[2], k[3]]).max(1);
            with(|o| *o = Some(Open { mark, uid: u.uid, dir: u.dir.clone(), master, vault, home, phase: h.phase }));
            Ok(())
        }
        Err(e) => {
            let d = without_interrupts(|| vault.outer.lock().take());
            vfs::with(|v| v.data = d);
            Err(e)
        }
    }
}

/// L'utente e' uscito: la chiave sparisce e torna la partizione dati vera.
pub fn close() {
    let Some(o) = with(|o| o.take()) else { return };
    crate::smp::with_bkl(|| crate::fs::forget_under(&format!("/home/{}", o.dir)));
    vfs::with(|v| {
        // Prima il volume, poi la partizione su cui sta.
        v.data = None;
        v.data = o.vault.outer.lock().take();
    });
    vfs::touch();
}

/// Apre la cartella con la password o con il codice di recupero. Falso: il segreto non e' quello giusto.
pub fn unlock(u: &User, secret: &str) -> R<bool> {
    let h = outer(|d| Ok(Header::read(d, &u.dir)))?.ok_or("chiave della cartella cifrata rovinata")?;
    let mut master = h.slots[0].open(secret)?;
    if master.is_none() && code_letters(secret).len() == 30 {
        master = h.slots[1].open(&code_letters(secret))?;
    }
    let Some(master) = master else { return Ok(false) };
    if h.phase == Phase::New {
        // I resti di una preparazione interrotta: dentro non c'e' ancora niente.
        outer(|d| {
            let root = format!("/{FOLDER}/{}", u.dir);
            d.list(&root)?.iter().filter(|e| e.is_dir).try_for_each(|e| d.remove(&vfs::join(&root, &e.name)))
        })?;
        mount(u, &h, master, true)?;
        set_phase(&u.dir, Phase::In)?;
        return Ok(true);
    }
    mount(u, &h, master, false)?;
    let v = with(|o| o.as_ref().map(|o| o.vault.clone()));
    if let Some(v) = v {
        vfs::with(|x| x.data.as_ref().map(|d| v.trim(d)));
    }
    Ok(true)
}

/// La stessa cartella, d'ora in poi con questa password.
pub fn set_password(password: &str) -> R<()> {
    let (dir, master, vault) = with(|o| o.as_ref().map(|o| (o.dir.clone(), o.master, o.vault.clone()))).ok_or(SHUT)?;
    let s = Slot::new(&master, password)?;
    vault.outer(|d| {
        let mut h = Header::read(d, &dir).ok_or("chiave della cartella cifrata rovinata")?;
        h.slots[0] = s;
        h.write(d, &dir)
    })
}

/// Cartella nuova in preparazione: password e codice di recupero, in attesa della conferma.
static NEW: Mutex<Option<(u32, String, String)>> = Mutex::new(None);

/// Primo passo: controlla che si possa fare e da' il codice di recupero.
pub fn prepare(u: &User, password: &str) -> R<String> {
    if !vfs::with(|v| v.installed) {
        return Err("si puo' cifrare solo dopo aver installato il sistema sul disco");
    }
    if active() || has(u) {
        return Err("i documenti sono gia' cifrati");
    }
    let base = base_of(u);
    let (biggest, free, total) = outer(|d| Ok((largest(d, if base.is_empty() { "/" } else { &base }, base.is_empty())?, d.free_bytes(), d.total_bytes())))?;
    // I file passano uno alla volta: serve il posto per il piu' grande e per le tabelle.
    if free < biggest + total / 4000 + 16 * PIECE_BYTES {
        return Err("serve piu' spazio libero: elimina o sposta i file piu' grandi");
    }
    let code = new_code();
    without_interrupts(|| *NEW.lock() = Some((u.uid, password.into(), code.clone())));
    Ok(code)
}

/// Secondo passo: crea la cartella vuota. I documenti si spostano al prossimo ingresso.
pub fn create(u: &User) -> R<()> {
    let (uid, password, code) = without_interrupts(|| NEW.lock().take()).ok_or(SHUT)?;
    if uid != u.uid {
        return Err(SHUT);
    }
    // Un calcolo sbagliato qui vuol dire documenti persi: prima si controlla con un valore noto.
    if !crate::xts::check() {
        return Err("cifratura non riuscita");
    }
    let mut master = [0; 64];
    crate::random::fill(&mut master);
    // Un po' di caso in piu' per i processori senza generatore: la password e il tempo che passa.
    for (i, c) in master.chunks_mut(32).enumerate() {
        let tsc = crate::arch::rdtsc();
        let h = Sha256::digest([password.as_bytes(), code.as_bytes(), &tsc.to_le_bytes(), &[i as u8]].concat());
        c.iter_mut().zip(h).for_each(|(a, b)| *a ^= b);
    }
    let slots = [Slot::new(&master, &password)?, Slot::new(&master, &code_letters(&code))?];
    outer(|d| {
        let sectors = d.total_bytes() / PIECE_BYTES * PIECE;
        let mut h = Header { turn: 0, phase: Phase::New, sectors, slots };
        let root = format!("/{FOLDER}");
        if d.stat(&root).is_err() {
            d.mkdir(&root)?;
            d.write(&format!("{root}/LEGGIMI.txt"), NOTE.as_bytes())?;
        }
        let dir = format!("{root}/{}", u.dir);
        // Resti di una prova interrotta: senza chiave non servono a nessuno.
        if d.stat(&dir).is_ok() {
            d.remove(&dir)?;
        }
        d.mkdir(&dir)?;
        h.write(d, &u.dir)
    })
}

/// Chiede di togliere la cifratura: i documenti escono al prossimo ingresso.
pub fn give_up(u: &User, password: &str) -> R<bool> {
    let ok = outer(|d| Ok(Header::read(d, &u.dir)))?.ok_or(SHUT)?.slots[0].open(password)?.is_some();
    if ok {
        set_phase(&u.dir, Phase::Out)?;
    }
    Ok(ok)
}

fn set_phase(dir: &str, p: Phase) -> R<()> {
    outer(|d| {
        let mut h = Header::read(d, dir).ok_or("chiave della cartella cifrata rovinata")?;
        h.phase = p;
        h.write(d, dir)
    })?;
    with(|o| {
        if let Some(o) = o {
            o.phase = p;
        }
    });
    Ok(())
}

// ---------------- spostare i documenti ----------------

fn base_of(u: &User) -> String {
    if u.uid == crate::utenti::FIRST { String::new() } else { format!("/Utenti/{}", u.dir) }
}

/// Nella cartella principale: roba di altri utenti o di altri sistemi.
fn foreign(name: &str) -> bool {
    [FOLDER, "Utenti", "System Volume Information", "$RECYCLE.BIN", ".Trashes", ".Spotlight-V100", ".fseventsd"].iter().any(|x| name.eq_ignore_ascii_case(x))
}

fn largest(d: &ExFat, path: &str, root: bool) -> R<u64> {
    let mut m = 0;
    for e in d.list(path)?.into_iter().filter(|e| !root || !foreign(&e.name)) {
        m = m.max(if e.is_dir { largest(d, &vfs::join(path, &e.name), false)? } else { e.size });
    }
    Ok(m)
}

/// Da una parte all'altra, un file per volta: si copia, si rilegge, si toglie l'originale.
struct Move<'a> {
    vault: Arc<Vault>,
    /// Verso la cartella cifrata.
    inward: bool,
    total: u64,
    done: u64,
    since: u64,
    say: &'a mut dyn FnMut(u64, u64),
}

impl Move<'_> {
    fn on<T>(&self, inner: bool, f: impl FnOnce(&mut ExFat) -> R<T>) -> R<T> {
        if inner { vfs::with(|v| f(v.data.as_mut().ok_or(SHUT)?)) } else { self.vault.outer(f) }
    }
    fn from<T>(&self, f: impl FnOnce(&mut ExFat) -> R<T>) -> R<T> {
        self.on(!self.inward, f)
    }
    fn to<T>(&self, f: impl FnOnce(&mut ExFat) -> R<T>) -> R<T> {
        self.on(self.inward, f)
    }

    fn weigh(&self, path: &str, root: bool) -> R<u64> {
        let mut n = 0;
        for e in self.from(|d| d.list(path))?.into_iter().filter(|e| !root || !foreign(&e.name)) {
            n += if e.is_dir { self.weigh(&vfs::join(path, &e.name), false)? } else { e.size };
        }
        Ok(n)
    }

    fn folder(&mut self, path: &str, root: bool) -> R<()> {
        if path != "/" && self.to(|d| Ok(d.stat(path).is_err()))? {
            self.to(|d| d.mkdir(path))?;
        }
        for e in self.from(|d| d.list(path))?.into_iter().filter(|e| !root || !foreign(&e.name)) {
            let p = vfs::join(path, &e.name);
            if e.is_dir {
                self.folder(&p, false)?;
                self.from(|d| d.remove(&p))?;
            } else {
                self.file(&p, e.size, e.modified)?;
            }
        }
        Ok(())
    }

    fn file(&mut self, p: &str, size: u64, time: u32) -> R<()> {
        const STEP: usize = 1 << 20;
        let (_, source) = self.from(|d| d.extents(p))?;
        if size == 0 {
            self.to(|d| d.write(p, &[]))?;
        } else {
            let from = Extents::new(self.from(|d| Ok(d.device()))?, &source);
            let place = self.to(|d| make_file(d, p, size))?;
            let to = self.to(|d| Ok(d.device()))?;
            let back = Extents::new(to.clone(), &place);
            let (mut a, mut b) = (alloc::vec![0u8; STEP], alloc::vec![0u8; STEP]);
            let mut at = 0;
            while at < size {
                let n = (size - at).min(STEP as u64) as usize;
                let k = n.next_multiple_of(512);
                from.read(at / 512, &mut a[..k])?;
                a[n..k].fill(0);
                crate::copia::put(&*to, &place, at / 512, &a[..k])?;
                back.read(at / 512, &mut b[..k])?;
                if a[..k] != b[..k] {
                    return Err("errore di scrittura");
                }
                at += n as u64;
                self.done += n as u64;
                (self.say)(self.done, self.total);
            }
            // L'originale in chiaro non deve restare leggibile nello spazio libero.
            if self.inward {
                a.fill(0);
                for &(s, n) in &source {
                    for o in (0..n).step_by(STEP / 512) {
                        self.vault.dev.write(s + o, &a[..((n - o) as usize * 512).min(STEP)])?;
                    }
                }
            }
        }
        self.to(|d| d.set_time(p, time))?;
        self.from(|d| d.remove(p))?;
        self.since += size;
        if !self.inward && self.since > 8 * PIECE_BYTES {
            self.since = 0;
            vfs::with(|v| v.data.as_ref().map(|d| self.vault.trim(d)));
        }
        Ok(())
    }
}

/// C'e' qualcosa da spostare prima di aprire la scrivania?
pub fn pending() -> bool {
    with(|o| o.as_ref().is_some_and(|o| o.phase != Phase::On))
}

/// Finisce lo spostamento cominciato. Se non riesce, rimette tutto dov'era.
pub fn settle(u: &User, say: &mut dyn FnMut(bool, u64, u64)) -> R<()> {
    let first = with(|o| o.as_ref().map(|o| o.phase)).ok_or(SHUT)?;
    let r = shift(u, first, say);
    let Err(e) = r else { return Ok(()) };
    crate::serial_log(format_args!("[cassaforte] {e}"));
    let other = if first == Phase::In { Phase::Out } else { Phase::In };
    set_phase(&u.dir, other)?;
    shift(u, other, say)?;
    Err(e)
}

fn shift(u: &User, phase: Phase, say: &mut dyn FnMut(bool, u64, u64)) -> R<()> {
    let inward = phase == Phase::In;
    let vault = with(|o| o.as_ref().map(|o| o.vault.clone())).ok_or(SHUT)?;
    let base = base_of(u);
    let top = if base.is_empty() { "/" } else { &base };
    let mut m = Move { vault: vault.clone(), inward, total: 0, done: 0, since: 0, say: &mut |a, b| say(inward, a, b) };
    if inward && !base.is_empty() {
        for p in ["/Utenti", top] {
            if m.to(|d| Ok(d.stat(p).is_err()))? {
                m.to(|d| d.mkdir(p))?;
            }
        }
    }
    if m.from(|d| Ok(d.stat(top).is_ok() || top == "/"))? {
        m.total = m.weigh(top, base.is_empty())?;
        let _ = vault.outer(|d| Ok(d.scrub = inward));
        let r = m.folder(top, base.is_empty());
        let _ = vault.outer(|d| Ok(d.scrub = false));
        r?;
    }
    if inward {
        return set_phase(&u.dir, Phase::On);
    }
    // I file dei programmi tornano in chiaro finche' c'e' ancora la chiave.
    crate::store::flush();
    if crate::store::any_hidden() {
        return Err("non riesco a salvare i file dei programmi");
    }
    close();
    outer(|d| d.remove(&format!("/{FOLDER}/{}", u.dir)))?;
    let _ = outer(|d| if d.list(&format!("/{FOLDER}"))?.iter().any(|e| e.is_dir) { Ok(()) } else { d.remove(&format!("/{FOLDER}")) });
    Ok(())
}
