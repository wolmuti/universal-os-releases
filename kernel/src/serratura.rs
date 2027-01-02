//! Cifratura di tutto il disco, scelta all'installazione: le partizioni del sistema e dei dati si leggono
//! solo con la password del disco, chiesta a ogni avvio, o con il codice di recupero.
//!
//! Ogni partizione cifrata comincia con un MiB in chiaro:
//!   settore 0 e settore 8   l'intestazione (testo, 4 KiB, due copie): la chiave del disco chiusa con la password
//!                           e con il codice di recupero, piu' lingua e tastiera per poter chiedere la password
//!   dal settore 2048        il contenuto, AES-256 XTS, un numero per settore
//! La chiave del disco e' casuale (64 byte) e uguale per le due partizioni; i numeri dei settori no.
//! La partizione di avvio e quella dei programmi di fabbrica restano in chiaro: non contengono niente di personale.

use crate::block::BlockDev;
use crate::cassaforte::{hex, stretch, unhex};
use crate::xts::Xts;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use chacha20poly1305::{AeadInPlace, ChaCha20Poly1305, KeyInit};
use sha2::{Digest, Sha256};
use spin::Mutex;

type R<T> = Result<T, &'static str>;

const MAGIC: &str = "wolmuti-disco-cifrato";
/// Settori in chiaro all'inizio di una partizione cifrata.
pub const HEAD: u64 = 2048;
/// Dove stanno le due copie dell'intestazione, e quanto e' lunga ognuna.
const COPIES: [u64; 2] = [0, 8];
const SIZE: usize = 4096;
const AAD: &[u8] = b"wolmuti-disco";
/// La password del disco: lunghezza minima.
pub const MIN: usize = 8;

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
    keyboard: usize,
    language: u8,
    /// Password e codice di recupero.
    slots: [Slot; 2],
}

/// La chiave aperta a questo avvio (o appena creata da chi installa), con la sua intestazione.
struct Open {
    key: Arc<Xts>,
    master: [u8; 64],
    header: Header,
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { core::ptr::write_volatile(&mut self.master, [0; 64]) };
    }
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);

impl Slot {
    fn new(master: &[u8; 64], secret: &str) -> R<Slot> {
        let (mut salt, mut nonce) = ([0; 16], [0; 12]);
        crate::random::fill(&mut salt);
        crate::random::fill(&mut nonce);
        // 64 MiB, meno sui computer con poca memoria: deve poterla aprire anche chi avvia da un CD con poca RAM.
        let memory = ((crate::memory::total_pages() * 4 / 16) as u32).clamp(8 * 1024, 64 * 1024);
        let k = stretch(secret, &salt, memory, 3)?;
        let mut shut = master.to_vec();
        ChaCha20Poly1305::new(&k.into()).encrypt_in_place(&nonce.into(), AAD, &mut shut).map_err(|_| "cifratura non riuscita")?;
        Ok(Slot { memory, rounds: 3, salt, nonce, shut })
    }

    fn open(&self, secret: &str) -> R<Option<[u8; 64]>> {
        let k = stretch(secret, &self.salt, self.memory, self.rounds)?;
        let mut b = self.shut.clone();
        if ChaCha20Poly1305::new(&k.into()).decrypt_in_place(&self.nonce.into(), AAD, &mut b).is_err() {
            return Ok(None);
        }
        Ok(b[..].try_into().ok())
    }
}

impl Header {
    fn bytes(&self) -> Vec<u8> {
        let mut s = format!("{MAGIC} 1\nturno {}\ntastiera {}\nlingua {}\n", self.turn, self.keyboard, self.language);
        for (n, k) in ["password", "recupero"].iter().zip(&self.slots) {
            s += &format!("{n} {} {} {} {} {}\n", k.memory, k.rounds, hex(&k.salt), hex(&k.nonce), hex(&k.shut));
        }
        let c = hex(&Sha256::digest(s.as_bytes()));
        let mut b = (s + "controllo " + &c + "\n").into_bytes();
        b.resize(SIZE, 0);
        b
    }

    fn parse(raw: &[u8]) -> Option<Header> {
        let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
        let s = core::str::from_utf8(&raw[..end]).ok()?;
        let at = s.find("controllo ")?;
        if s[at + 10..].trim() != hex(&Sha256::digest(&raw[..at])) {
            return None;
        }
        let mut l = s[..at].lines().map(|l| l.split(' ').collect::<Vec<_>>());
        let mut next = |name: &str, n: usize| l.next().filter(|v| v[0] == name && v.len() == n);
        (next(MAGIC, 2)?[1] == "1").then_some(())?;
        let turn = next("turno", 2)?[1].parse().ok()?;
        let keyboard = next("tastiera", 2)?[1].parse().ok()?;
        let language = next("lingua", 2)?[1].parse().ok()?;
        let mut slot = |name: &str| -> Option<Slot> {
            let v = next(name, 6)?;
            let shut = unhex(v[5])?;
            (shut.len() == 80).then_some(())?;
            Some(Slot { memory: v[1].parse().ok()?, rounds: v[2].parse().ok()?, salt: unhex(v[3])?.try_into().ok()?, nonce: unhex(v[4])?.try_into().ok()?, shut })
        };
        let slots = [slot("password")?, slot("recupero")?];
        Some(Header { turn, keyboard, language, slots })
    }

    /// La copia valida piu' recente delle due.
    fn read(dev: &dyn BlockDev) -> Option<Header> {
        if dev.sectors() <= HEAD {
            return None;
        }
        let mut best: Option<Header> = None;
        for at in COPIES {
            let mut b = vec![0u8; SIZE];
            if dev.read(at, &mut b).is_err() || !b.starts_with(MAGIC.as_bytes()) {
                continue;
            }
            if let Some(h) = Header::parse(&b) {
                if best.as_ref().is_none_or(|o| h.turn > o.turn) {
                    best = Some(h);
                }
            }
        }
        best
    }

    /// Una copia alla volta, rileggendola: se la corrente salta a meta', l'altra resta buona.
    fn write(&self, dev: &dyn BlockDev) -> R<()> {
        let b = self.bytes();
        for at in COPIES {
            dev.write(at, &b)?;
            let mut back = vec![0u8; SIZE];
            dev.read(at, &mut back)?;
            if back != b {
                return Err("l'intestazione del disco cifrato non si rilegge uguale");
            }
        }
        Ok(())
    }
}

/// Una partizione cifrata: chi legge e scrive vede il contenuto in chiaro.
pub struct Sealed {
    dev: Arc<dyn BlockDev>,
    key: Arc<Xts>,
    /// Da che numero partono i settori di questa partizione.
    base: u64,
}

impl BlockDev for Sealed {
    fn sectors(&self) -> u64 {
        self.dev.sectors().saturating_sub(HEAD)
    }
    fn read(&self, lba: u64, buf: &mut [u8]) -> R<()> {
        if lba + (buf.len() / 512) as u64 > self.sectors() {
            return Err("lettura oltre la fine della partizione");
        }
        self.dev.read(lba + HEAD, buf)?;
        self.key.decrypt(self.base + lba, buf);
        Ok(())
    }
    fn write(&self, lba: u64, buf: &[u8]) -> R<()> {
        if lba + (buf.len() / 512) as u64 > self.sectors() {
            return Err("scrittura oltre la fine della partizione");
        }
        let mut b = Vec::new();
        b.try_reserve_exact(buf.len()).map_err(|_| "memoria esaurita")?;
        b.extend_from_slice(buf);
        self.key.encrypt(self.base + lba, &mut b);
        self.dev.write(lba + HEAD, &b)
    }
}

/// Questa partizione comincia con una nostra intestazione?
pub fn sealed(dev: &dyn BlockDev) -> bool {
    Header::read(dev).is_some()
}

/// C'e' una chiave aperta (disco cifrato sbloccato a questo avvio, o installazione cifrata in corso)?
pub fn on() -> bool {
    OPEN.lock().is_some()
}

/// Per chi monta: la partizione `role` (1 sistema, 2 dati) com'e', oppure in chiaro se e' cifrata e la chiave
/// e' aperta. Cifrata e senza chiave: niente.
pub fn wrap(dev: Arc<dyn BlockDev>, role: usize) -> Option<Arc<dyn BlockDev>> {
    if !sealed(&*dev) {
        return Some(dev);
    }
    let key = OPEN.lock().as_ref().map(|o| o.key.clone())?;
    Some(Arc::new(Sealed { dev, key, base: (role as u64) << 56 }))
}

/// Un codice di recupero nuovo: sei gruppi di cinque lettere e cifre, senza quelle che si confondono.
fn code() -> String {
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut r = [0u8; 30];
    crate::random::fill(&mut r);
    r.chunks(5).map(|g| g.iter().map(|b| ABC[(*b & 31) as usize] as char).collect::<String>()).collect::<Vec<_>>().join("-")
}

/// Il codice di recupero come lo si confronta: maiuscolo, senza spazi ne' trattini.
fn tidy(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

/// Chi installa: prepara una chiave nuova. Restituisce il codice di recupero, da mostrare una volta sola.
pub fn create(password: &str) -> R<String> {
    if password.chars().count() < MIN {
        return Err("la password del disco deve avere almeno 8 caratteri");
    }
    if !crate::xts::check() {
        return Err("il calcolo della cifratura non da' il risultato giusto su questo computer");
    }
    let mut master = [0u8; 64];
    crate::random::fill(&mut master);
    let recovery = code();
    let header = Header {
        turn: 1,
        keyboard: crate::settings::SETTINGS.lock().keyboard,
        language: crate::lingua::code(),
        slots: [Slot::new(&master, password)?, Slot::new(&master, &tidy(&recovery))?],
    };
    *OPEN.lock() = Some(Open { key: Arc::new(Xts::new(&master)), master, header });
    Ok(recovery)
}

/// Chi installa: scrive l'intestazione all'inizio di una partizione appena creata.
pub fn stamp(dev: &dyn BlockDev) -> R<()> {
    if dev.sectors() <= HEAD + 2048 {
        return Err("partizione troppo piccola per essere cifrata");
    }
    let g = OPEN.lock();
    g.as_ref().ok_or("chiave del disco non preparata")?.header.write(dev)
}

/// Chi installa senza cifratura: toglie un'intestazione rimasta da un'installazione cifrata di prima.
pub fn clear(dev: &dyn BlockDev) -> R<()> {
    dev.write(0, &[0u8; 16 * 512])
}

/// Dimentica la chiave (installazione finita o fallita dal CD: il disco appena fatto non e' quello in uso).
pub fn forget() {
    *OPEN.lock() = None;
}

/// Prova una password o un codice di recupero sull'intestazione di `dev`. Vero se ha aperto.
pub fn unlock(dev: &dyn BlockDev, secret: &str) -> R<bool> {
    let header = Header::read(dev).ok_or("questo disco non e' cifrato")?;
    // Ogni tentativo costa qualche secondo: il codice di recupero si prova solo se ne ha l'aspetto.
    let master = match header.slots[0].open(secret)? {
        Some(m) => Some(m),
        None if tidy(secret).len() == 30 => header.slots[1].open(&tidy(secret))?,
        None => None,
    };
    let Some(master) = master else { return Ok(false) };
    *OPEN.lock() = Some(Open { key: Arc::new(Xts::new(&master)), master, header });
    Ok(true)
}

/// Lingua e tastiera scritte in chiaro nell'intestazione, per chiedere la password nel modo giusto.
pub fn manners(dev: &dyn BlockDev) -> Option<(u8, usize)> {
    Header::read(dev).map(|h| (h.language, h.keyboard))
}

/// Cambia la password del disco: serve quella di adesso (o il codice di recupero). `devs` sono le partizioni
/// cifrate, senza il velo. Il codice di recupero resta lo stesso.
pub fn change(devs: &[Arc<dyn BlockDev>], now: &str, new: &str) -> R<()> {
    if new.chars().count() < MIN {
        return Err("la password del disco deve avere almeno 8 caratteri");
    }
    let mut g = OPEN.lock();
    let open = g.as_mut().ok_or("il disco non e' cifrato")?;
    let ok = match open.header.slots[0].open(now)? {
        Some(m) => m == open.master,
        None => open.header.slots[1].open(&tidy(now))?.is_some_and(|m| m == open.master),
    };
    if !ok {
        return Err("la password di adesso non e' giusta");
    }
    let mut header = open.header.clone();
    header.slots[0] = Slot::new(&open.master, new)?;
    header.turn += 1;
    (header.keyboard, header.language) = (crate::settings::SETTINGS.lock().keyboard, crate::lingua::code());
    // Prima di toccare il disco: la password nuova apre davvero?
    if header.slots[0].open(new)? != Some(open.master) {
        return Err("la password nuova non si rilegge: non ho cambiato niente");
    }
    for d in devs {
        header.write(&**d)?;
    }
    open.header = header;
    Ok(())
}

/// Lingua e tastiera sono cambiate: l'intestazione le segue, cosi' la domanda all'avvio e' scritta giusta.
pub fn follow(devs: &[Arc<dyn BlockDev>]) {
    let mut g = OPEN.lock();
    let Some(open) = g.as_mut() else { return };
    let (k, l) = (crate::settings::SETTINGS.lock().keyboard, crate::lingua::code());
    if (open.header.keyboard, open.header.language) == (k, l) {
        return;
    }
    let mut header = open.header.clone();
    (header.keyboard, header.language, header.turn) = (k, l, header.turn + 1);
    if devs.iter().all(|d| header.write(&**d).is_ok()) {
        open.header = header;
    }
}

/// Le prove del calcolo, senza disco: intestazione scritta e riletta, password giusta e sbagliata, codice di
/// recupero, velo che cifra e decifra. Per il comando di prova della shell.
pub fn selftest() -> R<()> {
    if on() {
        return Err("c'e' una chiave aperta: la prova si fa solo dal CD, senza dischi cifrati in uso");
    }
    let ram: Arc<dyn BlockDev> = crate::block::RamDisk::new(8 * 1024 * 1024);
    let code = create("password di prova")?;
    stamp(&*ram)?;
    let plain: Vec<u8> = (0..4096u32).map(|i| (i * 7 + 3) as u8).collect();
    let veil = wrap(ram.clone(), 1).ok_or("velo assente")?;
    veil.write(5, &plain)?;
    let mut raw = vec![0u8; 4096];
    ram.read(5 + HEAD, &mut raw)?;
    if raw == plain {
        return Err("il contenuto non e' cifrato");
    }
    forget();
    if wrap(ram.clone(), 1).is_some() {
        return Err("senza chiave si legge lo stesso");
    }
    if unlock(&*ram, "password sbagliata")? {
        return Err("apre con la password sbagliata");
    }
    for secret in ["password di prova", &code.to_ascii_lowercase()] {
        forget();
        if !unlock(&*ram, secret)? {
            return Err("non apre con la password giusta o con il codice");
        }
        let mut back = vec![0u8; 4096];
        wrap(ram.clone(), 1).ok_or("velo assente")?.read(5, &mut back)?;
        if back != plain {
            return Err("il contenuto riletto e' diverso");
        }
    }
    change(&[ram.clone()], "password di prova", "un'altra password")?;
    forget();
    let r = if unlock(&*ram, "password di prova")? { Err("la vecchia password apre ancora") } else if !unlock(&*ram, "un'altra password")? { Err("la nuova password non apre") } else { Ok(()) };
    forget();
    r
}

// ---------------- la domanda all'avvio ----------------

/// Un tasto, senza interrupt: a questo punto dell'avvio non sono ancora accesi. Tastiera PS/2 letta dalla sua
/// porta, tastiere USB con un giro sui loro canali.
fn scancode() -> Option<u8> {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use x86_64::instructions::port::Port;
        let st = Port::<u8>::new(0x64).read();
        // Bit 0: c'e' un byte; bit 5: viene dal mouse.
        if st & 1 != 0 {
            let b = Port::<u8>::new(0x60).read();
            if st & 0x20 == 0 {
                return Some(b);
            }
        }
    }
    crate::usb::keys();
    crate::interrupts::pop_scancode()
}

/// Legge una riga senza mostrarla: un asterisco per carattere.
fn secret_line() -> String {
    use pc_keyboard::{DecodedKey, HandleControl, KeyCode, Keyboard, ScancodeSet1};
    let mut kb = Keyboard::new(ScancodeSet1::new(), crate::keyboard::Layout, HandleControl::Ignore);
    let mut line = String::new();
    loop {
        let Some(sc) = scancode() else {
            core::hint::spin_loop();
            continue;
        };
        let Some(key) = kb.add_byte(sc).ok().flatten().and_then(|ev| kb.process_keyevent(ev)) else { continue };
        for key in crate::keyboard::compose(key).into_iter().flatten() {
            match key {
                DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return | KeyCode::NumpadEnter) => {
                    star(None);
                    return line;
                }
                DecodedKey::Unicode('\u{8}' | '\u{7f}') | DecodedKey::RawKey(KeyCode::Backspace) => {
                    if line.pop().is_some() {
                        star(Some(false));
                    }
                }
                DecodedKey::Unicode(c) if !c.is_control() && line.chars().count() < 120 => {
                    line.push(c);
                    star(Some(true));
                }
                _ => {}
            }
        }
    }
}

/// Un asterisco in piu' o in meno sullo schermo e sulla seriale; None: a capo.
fn star(more: Option<bool>) {
    match more {
        Some(true) => crate::kprint!("*"),
        Some(false) => {
            if let Some(c) = crate::console::CONSOLE.lock().as_mut() {
                c.backspace();
            }
            crate::serial_backspace();
        }
        None => crate::kprintln!(),
    }
}

/// All'avvio dal disco, prima di montare: se il sistema e' cifrato chiede la password finche' non e' giusta.
pub fn ask_at_boot(dev: &dyn BlockDev) {
    use crate::lingua::t;
    let Some((language, keyboard)) = manners(dev) else { return };
    // Le scelte vere stanno nel disco ancora chiuso: per ora valgono quelle scritte in chiaro.
    crate::lingua::set(language);
    crate::settings::SETTINGS.lock().keyboard = keyboard % crate::settings::KEYBOARDS.len();
    crate::kprintln!();
    crate::kprintln!("{}", t("Questo disco è cifrato.", "This disk is encrypted."));
    let mut wrong = 0;
    loop {
        crate::kprint!("{} ", t("Password del disco:", "Disk password:"));
        let secret = secret_line();
        if secret.is_empty() {
            continue;
        }
        crate::kprintln!("{}", t("Controllo… (qualche secondo)", "Checking… (a few seconds)"));
        match unlock(dev, &secret) {
            Ok(true) => {
                crate::kprintln!("{}", t("Disco aperto.", "Disk unlocked."));
                return;
            }
            Ok(false) => {
                wrong += 1;
                crate::kprintln!("{}", t("Password sbagliata.", "Wrong password."));
                if wrong >= 2 {
                    crate::kprintln!("{}", t("Controlla la tastiera e il Blocco maiuscole. Al posto della password puoi scrivere il codice di recupero avuto all'installazione.", "Check the keyboard and Caps Lock. Instead of the password you can type the recovery code you were given at installation."));
                }
            }
            Err(e) => crate::kprintln!("{}", crate::lingua::err(e)),
        }
    }
}
