//! Lo Store di Wolmuti OS: nella ISO non ci sono programmi di altri, si scelgono qui e arrivano
//! dagli archivi ufficiali di chi li fa, direttamente sul computer dell'utente.
//!
//! I programmi Linux hanno bisogno dei "componenti": un sistema Ubuntu Base minimo, scaricato dal
//! sito di Ubuntu la prima volta (l'impronta attesa e' qui sotto) e scompattato accanto ai nostri
//! file. Da quel momento lavora `osu-negozio` (tools/linux), che usa apt con le sue firme.

use crate::fs::{self, Kind, Node};
use crate::launch;
use crate::lingua::{err, t};
use crate::{file, gui, http, interrupts, smp, tf, vfs};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use sha2::{Digest, Sha256};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

// ---------------- catalogo ----------------

pub enum How {
    /// Pacchetti degli archivi di Ubuntu.
    Apt(&'static [&'static str]),
    /// Ha una procedura sua in osu-negozio.
    Own,
    /// Un file dal sito di chi lo fa: finisce in Scaricati e si apre come se l'avesse scaricato l'utente.
    /// La somma SHA-256 c'e' quando la versione e' fissa; vuota quando il sito serve sempre l'ultima.
    File(&'static str, &'static str),
    /// Un'app di F-Droid: file nel suo archivio e SHA-256 della versione che abbiamo provato.
    /// Senza file sono solo i componenti che fanno girare le app.
    Droid(&'static str, &'static str),
}

pub struct Item {
    pub id: &'static str,
    pub group: usize,
    pub name: &'static str,
    pub about: (&'static str, &'static str),
    /// Chi lo fa, licenza.
    pub maker: &'static str,
    pub licence: &'static str,
    pub how: How,
}

// lingue
pub const GROUPS: [(&str, &str); 9] = [
    ("Browser", "Browsers"), ("Ufficio", "Office"), ("Video e musica", "Video and music"), ("Grafica", "Graphics"),
    ("Strumenti", "Tools"), ("Sviluppo", "Development"), ("Per Windows", "For Windows"), ("Per Mac", "For Mac"), ("App Android", "Android apps"),
];
pub const WINDOWS: usize = 6;
pub const MAC: usize = 7;
pub const ANDROID: usize = 8;

const fn item(id: &'static str, group: usize, name: &'static str, about: (&'static str, &'static str), maker: &'static str, licence: &'static str, how: How) -> Item {
    Item { id, group, name, about, maker, licence, how }
}

// lingue
pub static CATALOG: &[Item] = &[
    item("firefox", 0, "Firefox", ("Il browser completo di Mozilla, in italiano. Pacchetto originale, sempre l'ultima versione.", "Mozilla's full browser. Original package, always the latest version."), "Mozilla", "MPL 2.0", How::Own),
    item("netsurf", 0, "NetSurf", ("Browser piccolissimo, per computer con poca memoria.", "A tiny browser, for computers with little memory."), "The NetSurf Developers", "GPL 2", How::Apt(&["netsurf-gtk"])),
    item("libreoffice", 1, "LibreOffice", ("Scrittura, tabelle e presentazioni; apre i file di Word, Excel e PowerPoint.", "Documents, spreadsheets and slides; opens Word, Excel and PowerPoint files."), "The Document Foundation", "MPL 2.0", How::Apt(&["libreoffice-writer", "libreoffice-calc", "libreoffice-impress", "libreoffice-gtk3", "libreoffice-l10n-it"])),
    item("qpdfview", 1, "qpdfview", ("Lettore di PDF leggero, con schede.", "A light PDF reader, with tabs."), "Adam Reichold", "GPL 2", How::Apt(&["qpdfview", "qpdfview-pdf-poppler-plugin", "qpdfview-translations"])),
    item("vlc", 2, "VLC", ("Apre quasi ogni video e ogni canzone.", "Plays almost any video and song."), "VideoLAN", "GPL 2", How::Apt(&["vlc", "vlc-bin", "vlc-plugin-qt", "vlc-plugin-video-output", "vlc-plugin-base", "vlc-l10n"])),
    item("audacity", 2, "Audacity", ("Registra e modifica l'audio.", "Records and edits audio."), "Audacity Team", "GPL 3", How::Apt(&["audacity"])),
    item("gimp", 3, "GIMP", ("Modifica foto e immagini.", "Edits photos and pictures."), "The GIMP Team", "GPL 3", How::Apt(&["gimp"])),
    item("inkscape", 3, "Inkscape", ("Disegno vettoriale.", "Vector drawing."), "Inkscape Project", "GPL 3", How::Apt(&["inkscape"])),
    item("mc", 4, "Midnight Commander", ("Gestore di file a due colonne, nel terminale.", "Two-pane file manager, in the terminal."), "MC Team", "GPL 3", How::Apt(&["mc"])),
    item("filezilla", 4, "FileZilla", ("Trasferisce file con FTP e SFTP.", "Transfers files with FTP and SFTP."), "Tim Kosse", "GPL 2", How::Apt(&["filezilla"])),
    item("espeak-ng", 4, "eSpeak NG", ("La voce sintetica che il lettore dello schermo usa per parlare, in italiano, inglese, francese, portoghese e spagnolo. Il lettore si accende dal Pannello, alla voce Accessibilità, o con Win+Ctrl+Invio.", "The synthetic voice the screen reader speaks with, in Italian, English, French, Portuguese and Spanish. Turn the reader on from the Control panel, under Accessibility, or with Win+Ctrl+Enter."), "espeak-ng", "GPL 3", How::Apt(&["espeak-ng"])),
    item("clamav", 4, "Antivirus ClamAV", ("Cerca i virus nei file quando lo chiedi tu: dal Pannello, alla voce Protezione, o con il tasto destro su un file. Scarica l'elenco dei virus da database.clamav.net.", "Looks for viruses in files when you ask: from the Control panel, under Protection, or by right-clicking a file. Downloads the virus list from database.clamav.net."), "Cisco Talos", "GPL 2", How::Apt(&["clamav", "clamav-freshclam"])),
    item("remmina", 4, "Remmina", ("Desktop remoto: vedi e usi un altro computer, anche Windows (RDP) o con VNC.", "Remote desktop: see and use another computer, Windows too (RDP) or with VNC."), "Remmina", "GPL 2", How::Apt(&["remmina", "remmina-plugin-rdp", "remmina-plugin-vnc"])),
    item("galculator", 4, "Galculator", ("Calcolatrice scientifica.", "Scientific calculator."), "Simon Flöry", "GPL 2", How::Apt(&["galculator"])),
    item("arm64", 4, "Programmi ARM64", ("Librerie per aprire i programmi Linux fatti per processori ARM a 64 bit (.deb e .AppImage arm64). Più lenti: vengono tradotti mentre girano.", "Libraries to open Linux programs made for 64-bit ARM processors (arm64 .deb and .AppImage). Slower: they are translated as they run."), "Ubuntu, QEMU", "GPL 2, LGPL 2.1", How::Own),
    item("geany", 5, "Geany", ("Editor di testo per programmare.", "Text editor for programming."), "Geany contributors", "GPL 2", How::Apt(&["geany"])),
    item("git", 5, "Git", ("Tiene la storia dei progetti (comando `git`).", "Keeps the history of projects (`git` command)."), "Git project", "GPL 2", How::Apt(&["git"])),
    item("gcc", 5, "GCC e make", ("Compilatore C e C++ (comandi `gcc`, `g++`, `make`).", "C and C++ compiler (`gcc`, `g++`, `make` commands)."), "GNU", "GPL 3", How::Apt(&["gcc", "g++", "make"])),
    item("wine", WINDOWS, "Wine", ("Riserva per i programmi Windows che il nostro strato non apre ancora.", "Fallback for Windows programs that our own layer cannot open yet."), "Wine project", "LGPL 2.1", How::Own),
    item("putty", WINDOWS, "PuTTY", ("Collegamento a computer lontani con SSH.", "Connects to remote computers with SSH."), "Simon Tatham", "MIT", How::File("https://the.earth.li/~sgtatham/putty/latest/w64/putty.exe", "")),
    item("mac", MAC, "Componenti Mac", ("Fanno girare i programmi Mac con finestre (.app dentro file .dmg, .pkg o .zip) per processori Intel. In prova: molti non si aprono ancora.", "They run Mac programs with windows (.app inside .dmg, .pkg or .zip files) for Intel processors. Being tested: many do not open yet."), "GNUstep, wolmuti", "LGPL 2.1, GPL 3", How::Apt(&["libcairo2", "libffi8", "libgif7", "libgnutls30t64", "libicu74", "libjpeg-turbo8", "libobjc4", "libpng16-16t64", "libtiff6", "libxml2", "libxslt1.1", "zlib1g", "libx11-6", "libxcursor1", "libxext6", "libxfixes3", "libxrandr2", "libcups2t64", "libfontconfig1", "libfreetype6", "libc++1", "libc++abi1", "libunwind8", "libicns1", "libpoppler-glib8t64", "fonts-liberation"])),
    item("jq", MAC, "jq", ("Legge e trasforma dati JSON (programma Mac da terminale).", "Reads and transforms JSON data (Mac command-line program)."), "jq developers", "MIT", How::File("https://github.com/jqlang/jq/releases/download/jq-1.7.1/jq-macos-amd64", "4155822bbf5ea90f5c79cf254665975eb4274d426d0709770c21774de5407443")),
    item("ripgrep", MAC, "ripgrep", ("Cerca nei file, velocissimo (programma Mac da terminale).", "Searches inside files, very fast (Mac command-line program)."), "Andrew Gallant", "MIT", How::File("https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-apple-darwin.tar.gz", "fc87e78f7cb3fea12d69072e7ef3b21509754717b746368fd40d88963630e2b3")),
    item("android-completo", ANDROID, "Android completo", ("Android intero in una finestra, senza Google: ci gira la maggior parte delle app. Scarica 1 GB, ne occupa 2, vuole 6 GB di memoria.", "A whole Android in a window, without Google: most apps run in it. Downloads 1 GB, takes 2, needs 6 GB of memory."), "LineageOS, Waydroid", "Apache 2.0, GPL 2", How::Own),
    item("android", ANDROID, "Componenti Android", ("Più leggeri, 700 MB: aprono una sola app per finestra e ne fanno girare meno.", "Lighter, 700 MB: they open one app per window and run fewer apps."), "Android Translation Layer, Alpine Linux", "GPL 3", How::Droid("", "")),
    item("unitto", ANDROID, "Unitto", ("Calcolatrice chiara, con convertitore di unità.", "Clear calculator with a unit converter."), "Sad Ellie", "GPL 3", How::Droid("com.sadellie.unitto_76.apk", "84867d992141704758dd24f6a89e1b9642aa4655c82ada5613ed562426fa936c")),
    item("numio", ANDROID, "Numio", ("Calcolatrice che mostra il risultato mentre scrivi.", "Calculator that shows the result as you type."), "rag-creation", "GPL 3", How::Droid("com.rr.numio_10.apk", "4ce21e718861b45d1d02e8af38fc5d1f5bca8e38adf601be85d4bc449ae57ca8")),
    item("soulcalc", ANDROID, "SoulCalc", ("Calcoli su più righe, come su un foglio.", "Calculations on several lines, like on a sheet."), "Albert Zenkoff", "MIT", How::Droid("net.tigr.soulcalc_6.apk", "f97b7f79a681d5ee44309366a9080f55840f2fb0bca03ed34c8526cee907d99e")),
    item("daycalcy", ANDROID, "DayCalcy", ("Conta i giorni fra due date, calcola l'età e altro.", "Counts the days between two dates, works out ages and more."), "Veevek", "GPL 3", How::Droid("com.daycalculator.dynamic.app_87.apk", "02e7b7097165b97cc4ee08eb2fb6066552a3ac0c78418c5dc4daf8886cf5db43")),
    item("noty", ANDROID, "Noty", ("Note semplici.", "Simple notes."), "Usama Iqbal", "GPL 3", How::Droid("com.noty.app_10.apk", "64135261ca76aa2eaa1ac06dfbfc47a19b1447927b18da6d79b4ad190cc4fd40")),
    item("timeplanner", ANDROID, "TimePlanner", ("Organizza la giornata e gli impegni della settimana.", "Plans your day and your week."), "Stanislav Aleshin", "Apache 2.0", How::Droid("ru.aleshin.timeplanner_33.apk", "3087e0e035e1a915b9fc6f78c4544d44d38cec531bb92039a18cf143c9c4dc93")),
    item("visualroutines", ANDROID, "Visual Routines", ("Attività da seguire un passo alla volta.", "Routines to follow one step at a time."), "Ewoc2026", "GPL 3", How::Droid("io.github.ewoc2026.visualroutines_3.apk", "a19e5cbb7a73c54c2bf243fe0bf5646853ac0b4904f66548eb480f5bd3563a45")),
    item("stopwatch", ANDROID, "Compose Stopwatch", ("Cronometro grande, con i giri.", "Large stopwatch, with laps."), "justdeax", "Apache 2.0", How::Droid("com.justdeax.composeStopwatch_1009011.apk", "dbf937ebbe7c0b3d24c07fa0ede7cb53ea117f7071db3b61f1c96b7d257cda55")),
    item("tabata", ANDROID, "Tabata Xtreme", ("Timer per gli allenamenti a intervalli.", "Timer for interval workouts."), "FivesevenApps", "MIT", How::Droid("com.fiveseven.tabataxtreme_9.apk", "3e6c73fd0acd0eeeb2394c2ad20b95266f6ff1529c7f87fd8a6819468274fa96")),
    item("battleship-android", ANDROID, "Battleship", ("Battaglia navale contro il computer.", "Naval battle against the computer."), "Babak Bandpey", "Apache 2.0", How::Droid("com.cocode.battleship_1000013.apk", "59055d1dd83f08d3d0914754eb2d47b7565a1c2eec6e43d5a4ae23920b584798")),
    item("connectfour", ANDROID, "ConnectFour Studio", ("Forza quattro, con 15 livelli.", "Connect four, with 15 levels."), "Patrick Götz", "AGPL 3", How::Droid("io.github.patrickric.connectfourstudio_2.apk", "988b136573a7d0376ed79d379f962b1c0971a5fc1f81023c3a1f5d7895057a95")),
    item("regexcrossword", ANDROID, "Regex Crossword", ("Cruciverba per chi conosce le espressioni regolari.", "Crosswords for people who know regular expressions."), "CuSO4Deposit", "MIT", How::Droid("io.github.cuso4deposit.regexcrossword_7.apk", "91756254e8ff2f13848c568d4c2a792982b4329dd013310719f80fe3ad97d1f7")),
    item("africaquiz", ANDROID, "Africa Quiz", ("Quiz sulle capitali dell'Africa.", "Quiz on the capital cities of Africa."), "Ahmed Shaban", "MIT", How::Droid("com.mufradat.africaquiz_1.apk", "649282d36bd5c237acfc7354d1d3af66fac198706880cf7353903dd47260ad12")),
    item("janken", ANDROID, "Janken", ("Sasso, carta e forbici, anche in due.", "Rock, paper, scissors, also for two."), "Attenomy", "GPL 3", How::Droid("com.attenomy.janken_1.apk", "7c18c2b21096a1029caec99f447298c502150255dbf0e7a8c4704e835940874c")),
    item("retrostack", ANDROID, "Retro Stack", ("Impila i mattoni nel momento giusto.", "Stack the bricks at the right moment."), "Cosmin Humeniuc", "GPL 3", How::Droid("ro.hume.cosmin.retrostack_6.apk", "8bfb48aabd5bd900d9fed0b0f2ba9403e54354e20d6d12913b372f587447b195")),
    item("same", ANDROID, "Same", ("Rompicapo: rendi uguali tutti i nove cerchi.", "Puzzle: make all nine circles the same."), "mlex", "Apache 2.0", How::Droid("de.mlex.same_1.apk", "6abee485a062d10b9b17d3ebbef0afe2e2495176450245af165a3b8775a4c8e9")),
];

/// Ubuntu Base 24.04: la piu' recente per prima. Le impronte vengono da SHA256SUMS, firmato da Ubuntu.
#[cfg(target_arch = "aarch64")]
const BASE: [(&str, &str); 2] = [
    ("http://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.5-base-arm64.tar.gz", "a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2"),
    ("http://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.4-base-arm64.tar.gz", "04207713ece899c3740823d33690441ad3a7f0ded1101aca744e2b0f37ac7ff2"),
];
#[cfg(target_arch = "x86_64")]
const BASE: [(&str, &str); 2] = [
    ("http://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.5-base-amd64.tar.gz", "e77b6f10c2590cef872b33ee9f635a0e3fd1f57fb074c0e52b5c7f56147a0c86"),
    ("http://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.4-base-amd64.tar.gz", "c1e67ef7b17a6300e136118bd1dc04725009cb376c1aad10abcf8cd453628d58"),
];
const PACK: &str = "/tmp/componenti.tar.gz";
const LOG: &str = "/run/negozio.txt";
/// Lo scrive osu-negozio quando i componenti sono completi.
pub const DONE: &str = "/usr/share/osu/base.txt";
const LIST: &str = "/usr/share/osu/negozio.txt";
pub const CARDS: &str = "/usr/share/osu/schede";

// ---------------- stato ----------------

#[derive(Clone, PartialEq)]
pub enum Op {
    Base,
    Install(String),
    /// Con `true` se ne vanno anche le impostazioni e i dati del programma nelle cartelle degli utenti.
    Remove(String, bool),
    Upgrade,
    Search(String),
}

#[derive(Clone, Default)]
pub struct State {
    /// Programmi dello Store installati.
    pub installed: Vec<String>,
    pub queue: Vec<Op>,
    pub now: Option<Op>,
    pub percent: u32,
    pub text: String,
    pub failed: bool,
    /// Risultati della ricerca negli archivi: (pacchetto, descrizione).
    pub found: Vec<(String, String)>,
}

static ST: Mutex<State> = Mutex::new(State { installed: Vec::new(), queue: Vec::new(), now: None, percent: 0, text: String::new(), failed: false, found: Vec::new() });
/// Il comando `store` scrive l'avanzamento anche nel Terminale.
pub static TELL: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let r = without_interrupts(|| f(&mut ST.lock()));
    gui::shop_changed();
    r
}
/// Che cosa sta facendo lo Store, se lavora.
pub fn doing() -> Option<(u32, String)> {
    without_interrupts(|| {
        let s = ST.lock();
        s.now.as_ref().filter(|o| !matches!(o, Op::Search(_))).map(|_| (s.percent, s.text.clone()))
    })
}
/// Copia dello stato, per disegnare.
pub fn state() -> State {
    without_interrupts(|| ST.lock().clone())
}
pub fn push(op: Op) {
    without_interrupts(|| {
        let mut s = ST.lock();
        if !s.queue.contains(&op) && s.now.as_ref() != Some(&op) {
            s.queue.push(op);
        }
    });
}
fn say(p: u32, text: &str) {
    let head = |s: &str| String::from(s.split(" (").next().unwrap_or(""));
    let new = st(|s| {
        let new = head(&s.text) != head(text) || p >= s.percent + 5;
        if new {
            s.percent = p.min(100);
        }
        s.text = text.into();
        new
    });
    if new && TELL.load(Ordering::Relaxed) {
        crate::kprintln!("  {:>3}%  {}", p, text);
    }
}

/// Il nome di un programma del catalogo, o il pacchetto stesso.
pub fn name_of(id: &str) -> &str {
    match id {
        "arm64" => t("Programmi ARM64", "ARM64 programs"),
        "gcc" => t("GCC e make", "GCC and make"),
        "mac" => t("Componenti Mac", "Mac components"),
        "android" => t("Componenti Android", "Android components"),
        "android-completo" => t("Android completo", "Full Android"),
        _ => CATALOG.iter().find(|i| i.id == id).map(|i| i.name).unwrap_or(id),
    }
}

/// Rilegge dal disco che cosa e' installato.
pub fn reload() {
    let l = read(LIST).map(|s| s.lines().map(|l| l.split('\t').next().unwrap_or("").to_string()).filter(|l| !l.is_empty()).collect()).unwrap_or_default();
    st(|s| s.installed = l);
}

fn read(p: &str) -> Option<String> {
    smp::with_bkl(|| {
        let n = fs::lookup(p)?;
        n.prepare().ok()?;
        Some(String::from_utf8_lossy(&n.bytes().ok()?).into_owned())
    })
}

// ---------------- aggiornamento automatico ----------------

const AUTO: &str = "/config/negozio-auto.txt";
/// Ogni quanti giorni.
const EVERY: u64 = 7;
/// (acceso, giorno dell'ultimo aggiornamento riuscito), letti una volta.
static AUTO_NOW: Mutex<Option<(bool, u64)>> = Mutex::new(None);
/// L'aggiornamento in corso e' partito da solo: se non riesce non si disturba nessuno.
static QUIET: AtomicBool = AtomicBool::new(false);

fn today() -> u64 {
    crate::time::unix(&crate::time::now_local()) / 86_400
}

fn auto_read() -> (bool, u64) {
    if let Some(a) = *AUTO_NOW.lock() {
        return a;
    }
    let raw = crate::vfs::with(|v| v.system.as_ref().and_then(|s| s.read(AUTO, crate::ufs::ROOT_CRED).ok())).unwrap_or_default();
    let mut a = (true, 0);
    for l in String::from_utf8_lossy(&raw).lines() {
        match l.split_once('=') {
            Some(("auto", v)) => a.0 = v != "0",
            Some(("ultimo", v)) => a.1 = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    *AUTO_NOW.lock() = Some(a);
    a
}

fn auto_write(a: (bool, u64)) -> Result<(), &'static str> {
    *AUTO_NOW.lock() = Some(a);
    crate::vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(AUTO, crate::ufs::ROOT_CRED, format!("auto={}\nultimo={}\n", a.0 as u8, a.1).as_bytes()))
}

/// I programmi dello Store si aggiornano da soli?
pub fn auto() -> bool {
    auto_read().0
}

pub fn set_auto(on: bool) -> Result<(), &'static str> {
    auto_write((on, auto_read().1))
}

/// Quando sono stati aggiornati l'ultima volta, in giorni da oggi.
pub fn auto_age() -> Option<u64> {
    let last = auto_read().1;
    (last > 0).then(|| today().saturating_sub(last))
}

fn auto_done() {
    let _ = auto_write((auto_read().0, today()));
}

/// Una volta alla settimana, a computer acceso da un po' e con la rete, mette in coda l'aggiornamento.
fn auto_tick() {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(10 * 60_000);
    let now = interrupts::uptime_ms();
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    // Si riprova fra un'ora, che sia andata o no.
    NEXT.store(now + 3_600_000, Ordering::Relaxed);
    let (on, last) = auto_read();
    let day = today();
    // Con l'orologio sbagliato (anni prima del 2024) non si decide niente.
    if !on || day < 19_723 || day < last + EVERY || !crate::net::configured() || read(DONE).is_none() || !crate::vfs::with(|v| v.installed) {
        return;
    }
    QUIET.store(true, Ordering::Relaxed);
    push(Op::Upgrade);
}

// ---------------- lavoro ----------------

/// Dal ciclo principale: un lavoro alla volta. Intanto il resto del sistema continua.
pub fn tick() {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    auto_tick();
    let op = without_interrupts(|| {
        let mut s = ST.lock();
        if s.queue.is_empty() { None } else { Some(s.queue.remove(0)) }
    });
    if let Some(op) = op {
        st(|s| {
            s.now = Some(op.clone());
            s.failed = false;
        });
        let r = run(&op);
        reload();
        st(|s| {
            s.now = None;
            s.percent = 100;
            match &r {
                Ok(m) => s.text = m.clone(),
                Err(e) => {
                    (s.text, s.failed) = (e.clone(), true);
                    // Senza componenti anche il resto della coda fallirebbe.
                    s.queue.clear();
                }
            }
        });
        if let Err(e) = &r {
            crate::serial_log(format_args!("[store] {e}"));
        }
        // Un aggiornamento partito da solo e non riuscito (rete caduta) si riprova piu' tardi, in silenzio.
        let quiet = matches!(op, Op::Upgrade) && QUIET.swap(false, Ordering::Relaxed) && r.is_err();
        if quiet {
            st(|s| (s.text, s.failed) = (String::new(), false));
        }
        if !matches!(op, Op::Search(_)) && !quiet {
            gui::programs_changed();
            gui::message(&match r {
                Ok(m) => m,
                Err(e) => e,
            });
        }
    }
    BUSY.store(false, Ordering::Release);
}

fn run(op: &Op) -> Result<String, String> {
    // Appena acceso il computer l'indirizzo di rete può non essere ancora arrivato.
    let t0 = interrupts::uptime_ms();
    while !crate::net::configured() && !matches!(op, Op::Remove(..)) && interrupts::uptime_ms() < t0 + 10_000 {
        crate::net::poll();
        crate::shell::pulse();
    }
    if !crate::net::configured() && !matches!(op, Op::Remove(..)) {
        return Err(t("Non c'è rete: controllala nel Pannello di controllo, alla voce Rete.", "There is no network: check it in the Control panel, under Network.").into());
    }
    // Su ARM64 per ora ci sono solo i programmi Linux: meglio dirlo subito che fallire a meta'.
    #[cfg(target_arch = "aarch64")]
    if matches!(op, Op::Install(id) if matches!(id.as_str(), "wine" | "arm64" | "android-completo") || CATALOG.iter().any(|i| i.id == id && matches!(i.group, WINDOWS | MAC | ANDROID))) {
        return Err(t("Su ARM64 per ora si installano solo i programmi Linux.", "On ARM64 only Linux programs can be installed for now.").into());
    }
    if let Op::Install(id) = op {
        if let Some(Item { how: How::File(url, sum), name, .. }) = CATALOG.iter().find(|i| i.id == id) {
            return download(url, sum, name);
        }
    }
    if !launch::linux() {
        base()?;
    }
    if matches!(op, Op::Install(id) if CATALOG.iter().any(|i| i.id == id && i.group == ANDROID)) && !vfs::with(|v| v.installed) && crate::memory::STATS.lock().total_usable >> 20 < 5500 {
        return Err(t("Le app Android occupano molto spazio: installa prima il sistema sul disco, o dai almeno 6 GB alla macchina virtuale.", "Android apps take a lot of space: install the system on the disk first, or give the virtual machine at least 6 GB.").into());
    }
    match op {
        Op::Base => Ok(t("I componenti Linux sono pronti.", "The Linux components are ready.").into()),
        Op::Install(id) => {
            let mut v = alloc::vec!["installa", id];
            match CATALOG.iter().find(|i| i.id == id) {
                Some(Item { how: How::Apt(l), .. }) => v.extend(l.iter()),
                Some(Item { how: How::Droid(file, sum), name, .. }) => {
                    v.push("--android");
                    if !file.is_empty() {
                        v.extend([*file, *sum, *name]);
                    }
                }
                Some(_) => {}
                None => v.push(id),
            }
            script(&v)?;
            let icon = smp::with_bkl(|| fs::lookup(CARDS).is_some_and(|d| d.names().iter().any(|n| n.0.starts_with(&format!("{id}-")))));
            if id == "android" {
                return Ok(t("I componenti Android sono pronti: ora puoi aprire i file .apk da Esplora.", "The Android components are ready: you can now open .apk files from Files.").into());
            }
            if id == "android-completo" {
                return Ok(t("Android è pronto: lo trovi nel menu Orbita. I file .apk si aprono lì.", "Android is ready: find it in the Orbit menu. Your .apk files open there.").into());
            }
            if id == "mac" {
                return Ok(t("I componenti Mac sono pronti: ora puoi aprire i file .dmg, .pkg e .app da Esplora.", "The Mac components are ready: you can now open .dmg, .pkg and .app files from Files.").into());
            }
            if id == "arm64" {
                return Ok(t("I programmi ARM64 si possono aprire: usa i file .deb e .AppImage per arm64 da Esplora.", "ARM64 programs can be opened: use arm64 .deb and .AppImage files from Files.").into());
            }
            if id == "wine" {
                return Ok(t("Wine è installato: parte da solo con i programmi Windows che il nostro strato non apre.", "Wine is installed: it starts on its own for the Windows programs our layer cannot open.").into());
            }
            if !icon {
                if id == "clamav" {
                    return Ok(String::from(t("L'antivirus è installato: Pannello di controllo → Protezione → «Controlla i documenti», oppure tasto destro su un file in Esplora.", "The antivirus is installed: Control panel → Protection → “Check the documents”, or right-click a file in Files.")));
                }
                return Ok(tf!("{} è installato: si usa dal Terminale.", "{} is installed: use it from the Terminal.", name_of(id)));
            }
            Ok(tf!("{} è installato: lo trovi nel menu Orbita.", "{} is installed: find it in the Orbit menu.", name_of(id)))
        }
        Op::Remove(id, all) => {
            if *all { script(&["togli", id, "--tutto"])? } else { script(&["togli", id])? }
            Ok(if *all { tf!("{} è stato tolto, con le sue impostazioni.", "{} was removed, with its settings.", name_of(id)) } else { tf!("{} è stato tolto.", "{} was removed.", name_of(id)) })
        }
        Op::Upgrade => {
            script(&["aggiorna"])?;
            auto_done();
            Ok(t("I programmi sono aggiornati.", "The programs are up to date.").into())
        }
        Op::Search(q) => {
            st(|s| s.found.clear());
            script(&["cerca", q])?;
            let n = st(|s| s.found.len());
            if n == 0 {
                return Ok(t("Nessun programma trovato: le descrizioni di Ubuntu sono in inglese, prova con una parola inglese.", "No program found: try another word.").into());
            }
            Ok(tf!("Trovati: {n}.", "Found: {n}."))
        }
    }
}

/// Scarica un file grande. `sink` riceve i pezzi; la percentuale va da `from` a `to`.
fn fetch(url: &str, from: u32, to: u32, what: &str, sink: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut at = 0u64;
    let mut total = 0;
    let mut tries = 0;
    let mut buf = alloc::vec![0u8; 64 * 1024];
    loop {
        // Se la rete cade si riprende da dove si era arrivati.
        let r = http::Stream::open(url, at).and_then(|mut s| {
            total = at + s.left;
            while s.left > 0 {
                let n = s.read(&mut buf)?;
                sink(&buf[..n])?;
                at += n as u64;
                let p = from + ((to - from) as u64 * at / total.max(1)) as u32;
                say(p, &format!("{what} ({} / {})", crate::gui::human(at), crate::gui::human(total)));
                crate::shell::pulse();
            }
            Ok(())
        });
        match r {
            Ok(_) => return Ok(()),
            Err(e) if tries >= 4 => return Err(err(&e)),
            Err(_) => tries += 1,
        }
        let t0 = interrupts::uptime_ms();
        while interrupts::uptime_ms() < t0 + 2000 {
            crate::shell::pulse();
        }
    }
}

/// Un programma Windows o Mac: in Scaricati, poi si apre come ogni file scaricato.
fn download(url: &str, sum: &str, name: &str) -> Result<String, String> {
    let mut data = Vec::new();
    fetch(url, 0, 95, &tf!("Scarico {name}", "Downloading {name}"), &mut |b| {
        data.extend_from_slice(b);
        if data.len() > 200 << 20 { Err("file troppo grande".into()) } else { Ok(()) }
    })?;
    if !sum.is_empty() && Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect::<String>() != sum {
        return Err(t("il file non è quello pubblicato da chi lo fa: non lo salvo", "the file is not the one its maker published: not saving it").into());
    }
    let p = format!("/dati/Scaricati/{}", url.rsplit('/').next().unwrap_or("file"));
    vfs::with(|v| v.write(&p, &data)).map_err(|e| err(e))?;
    if launch::linux() {
        gui::run_later(alloc::vec!["osu-apri".into(), p]);
        Ok(tf!("{name} è in Scaricati.", "{name} is in Downloads."))
    } else {
        Ok(tf!("{name} è in Scaricati. Per aprirlo installa i componenti Linux.", "{name} is in Downloads. To open it, install the Linux components."))
    }
}

// ---------------- componenti ----------------

fn base() -> Result<(), String> {
    let mem = crate::memory::STATS.lock().total_usable >> 20;
    if !vfs::with(|v| v.installed) && mem < 3000 {
        return Err(t("Senza installare, i programmi restano in memoria, e qui ce n'è poca: installa prima il sistema sul disco, o dai almeno 4 GB alla macchina virtuale.", "Without installing, programs stay in memory, and there is little here: install the system on the disk first, or give the virtual machine at least 4 GB.").into());
    }
    if smp::with_bkl(|| fs::lookup("/usr/bin/bash")).is_none() {
        let mut last = String::new();
        let mut ok = false;
        for (url, sum) in BASE {
            match pack(url, sum) {
                Ok(_) => {
                    ok = true;
                    break;
                }
                Err(e) => last = e,
            }
        }
        if !ok {
            return Err(tf!("Non riesco a scaricare i componenti: {last}", "Cannot download the components: {last}"));
        }
        say(18, t("Scompatto i componenti…", "Unpacking the components…"));
        unpack()?;
        crate::utenti::enter(&crate::utenti::current());
    }
    script(&["base"])?;
    launch::check_linux();
    if launch::linux() { Ok(()) } else { Err(t("I componenti sono incompleti: riprova.", "The components are incomplete: try again.").into()) }
}

fn pack(url: &str, sum: &str) -> Result<(), String> {
    smp::with_bkl(|| fs::put_file(PACK, b"", 0o600));
    let node = smp::with_bkl(|| fs::lookup(PACK)).ok_or("?")?;
    let mut h = Sha256::new();
    let mut at = 0u64;
    fetch(url, 0, 16, t("Scarico i componenti Linux da Ubuntu", "Downloading the Linux components from Ubuntu"), &mut |b| {
        h.update(b);
        smp::with_bkl(|| node.write_at(at, b)).map_err(|_| String::from("memoria esaurita"))?;
        at += b.len() as u64;
        Ok(())
    })?;
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != sum {
        return Err(t("il file non è quello pubblicato da Ubuntu", "the file is not the one published by Ubuntu").into());
    }
    Ok(())
}

/// Il contenuto di un archivio gzip, un pezzo alla volta.
struct Gz {
    node: Arc<Node>,
    at: u64,
    z: Box<InflateState>,
    buf: Vec<u8>,
    /// Parte di `buf` ancora da decomprimere.
    left: (usize, usize),
    end: bool,
}
impl Gz {
    fn new(node: Arc<Node>) -> Option<Gz> {
        let mut head = [0u8; 512];
        smp::with_bkl(|| node.read_at(0, &mut head)).ok()?;
        if head[..3] != [0x1F, 0x8B, 8] {
            return None;
        }
        let mut o = 10;
        if head[3] & 4 != 0 {
            o += 2 + u16::from_le_bytes([head[10], head[11]]) as usize;
        }
        for f in [8, 16] {
            if head[3] & f != 0 {
                o += head.get(o..)?.iter().position(|b| *b == 0)? + 1;
            }
        }
        o += if head[3] & 2 != 0 { 2 } else { 0 };
        Some(Gz { node, at: o as u64, z: InflateState::new_boxed(DataFormat::Raw), buf: alloc::vec![0; 32768], left: (0, 0), end: false })
    }
    fn fill(&mut self, out: &mut [u8]) -> Result<usize, String> {
        let bad = || String::from(t("archivio rovinato", "damaged archive"));
        let mut done = 0;
        while done < out.len() && !self.end {
            if self.left.0 == self.left.1 {
                let n = smp::with_bkl(|| self.node.read_at(self.at, &mut self.buf)).map_err(|_| bad())?;
                self.at += n as u64;
                self.left = (0, n);
            }
            let r = inflate(&mut self.z, &self.buf[self.left.0..self.left.1], &mut out[done..], MZFlush::None);
            self.left.0 += r.bytes_consumed;
            done += r.bytes_written;
            match r.status {
                Ok(MZStatus::StreamEnd) => self.end = true,
                Ok(_) if r.bytes_consumed + r.bytes_written > 0 => {}
                _ => return Err(bad()),
            }
        }
        Ok(done)
    }
}

fn octal(b: &[u8]) -> u64 {
    if b[0] & 0x80 != 0 {
        return b[1..].iter().fold(0, |a, c| a << 8 | *c as u64);
    }
    b.iter().filter(|c| (b'0'..=b'7').contains(c)).fold(0, |a, c| a * 8 + (*c - b'0') as u64)
}

/// Scompatta i componenti nell'albero. I file che ci sono gia' (i nostri) restano.
fn unpack() -> Result<(), String> {
    let bad = || String::from(t("archivio rovinato", "damaged archive"));
    let node = smp::with_bkl(|| fs::lookup(PACK)).ok_or_else(bad)?;
    let size = node.size().max(1);
    let mut gz = Gz::new(node).ok_or_else(bad)?;
    let mut head = [0u8; 512];
    let mut long: [Option<String>; 2] = [None, None];
    let mut count = 0;
    loop {
        if gz.fill(&mut head)? < 512 || head[0] == 0 {
            break;
        }
        let text = |b: &[u8]| String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).into_owned();
        let len = octal(&head[124..136]);
        let kind = head[156];
        // Nomi lunghi: in formato GNU (L, K) o pax (x) prima della voce vera.
        if matches!(kind, b'L' | b'K' | b'x' | b'g') {
            let mut d = alloc::vec![0u8; len.min(1 << 20).div_ceil(512) as usize * 512];
            gz.fill(&mut d)?;
            d.truncate(len as usize);
            match kind {
                b'L' => long[0] = Some(text(&d)),
                b'K' => long[1] = Some(text(&d)),
                b'x' => {
                    for l in String::from_utf8_lossy(&d).lines() {
                        let l = l.split_once(' ').map(|x| x.1).unwrap_or("");
                        if let Some(v) = l.strip_prefix("path=") {
                            long[0] = Some(v.into());
                        } else if let Some(v) = l.strip_prefix("linkpath=") {
                            long[1] = Some(v.into());
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let [name, target] = core::mem::take(&mut long);
        let name = name.unwrap_or_else(|| {
            let (n, p) = (text(&head[..100]), text(&head[345..500]));
            if p.is_empty() || &head[257..262] != b"ustar" { n } else { format!("{p}/{n}") }
        });
        let target = target.unwrap_or_else(|| text(&head[157..257]));
        let path = name.trim_start_matches("./").trim_matches('/').to_string();
        let (mode, uid, gid) = (octal(&head[100..108]) as u32 & 0o7777, octal(&head[108..116]) as u32, octal(&head[116..124]) as u32);
        let mtime = octal(&head[136..148]);
        let clean = !path.is_empty() && !path.split('/').any(|p| p == "..") && !["proc", "sys", "dev", "run", "tmp"].contains(&path.split('/').next().unwrap_or(""));
        let new = match kind {
            b'5' => Some(Node::dir(mode)),
            b'0' | 0 => Some(Node::file(mode)),
            b'2' => Some(Node::new(Kind::Link(target.clone()), fs::S_IFLNK | 0o777)),
            _ => None,
        };
        // La cartella che lo contiene, senza seguire l'ultimo pezzo.
        let place = |p: &str| {
            let (d, n) = p.rsplit_once('/').unwrap_or(("", p));
            Some((if d.is_empty() { fs::root() } else { fs::lookup(&format!("/{d}"))? }, n.to_string()))
        };
        let at = if clean { smp::with_bkl(|| place(&path)) } else { None };
        let there = at.as_ref().and_then(|(d, n)| smp::with_bkl(|| {
            // L'elenco degli utenti è quello dei componenti: i nostri si aggiungono alla fine.
            if ["etc/passwd", "etc/group"].contains(&path.as_str()) {
                let _ = d.remove(n, false);
            }
            d.lookup(n)
        }));
        let file = match (&at, there, new) {
            (Some((d, n)), None, Some(x)) => {
                smp::with_bkl(|| {
                    let _ = d.create(n, x.clone(), uid, gid);
                });
                Some(x)
            }
            (Some((d, n)), None, None) if kind == b'1' => {
                smp::with_bkl(|| {
                    if let Some((o, m)) = place(target.trim_start_matches("./").trim_matches('/')) {
                        if let Some(o) = o.lookup(&m) {
                            o.i.g().nlink += 1;
                            d.attach(n, o);
                        }
                    }
                });
                None
            }
            (_, Some(old), _) if old.is_dir() && kind == b'5' => {
                // Una nostra cartella che esiste anche nei componenti: valgono i permessi giusti.
                smp::with_bkl(|| {
                    let i = old.i.g();
                    i.mode = i.mode & !0o7777 | mode;
                    (i.uid, i.gid) = (uid, gid);
                    old.touch();
                });
                None
            }
            _ => None,
        };
        let mut left = if matches!(kind, b'0' | 0) { len } else { 0 };
        let mut buf = alloc::vec![0u8; 64 * 1024];
        let mut off = 0;
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            let round = n.div_ceil(512) * 512;
            if gz.fill(&mut buf[..round])? < round {
                return Err(bad());
            }
            if let Some(f) = &file {
                smp::with_bkl(|| f.write_at(off, &buf[..n])).map_err(|_| String::from(t("memoria esaurita", "out of memory")))?;
            }
            off += n as u64;
            left -= n as u64;
        }
        if let Some(f) = &file {
            smp::with_bkl(|| f.i.g().mtime = mtime * 1_000_000_000);
        }
        count += 1;
        if count % 40 == 0 {
            say(18 + (gz.at * 4 / size) as u32, t("Scompatto i componenti…", "Unpacking the components…"));
            crate::shell::pulse();
        }
    }
    smp::with_bkl(|| {
        if let Some(d) = fs::lookup("/tmp") {
            let _ = d.remove("componenti.tar.gz", false);
        }
    });
    crate::serial_log(format_args!("[store] componenti: {count} voci"));
    if count > 1000 { Ok(()) } else { Err(bad()) }
}

/// Esegue osu-negozio come amministratore e segue quello che scrive.
fn script(args: &[&str]) -> Result<(), String> {
    smp::with_bkl(|| fs::put_file(LOG, b"", 0o644));
    let node = smp::with_bkl(|| fs::lookup(LOG)).ok_or("?")?;
    let out = file::File::new(file::FileKind::Node(node.clone()), file::O_RDWR | file::O_APPEND);
    let mut v = alloc::vec!["osu-negozio"];
    v.extend(args);
    let pid = launch::start(&v, "/", Some(out), None, &[], 0).map_err(|e| err(&e))?;
    let mut seen = 0;
    let mut why = None;
    loop {
        let end = launch::exit_code(pid);
        let text = smp::with_bkl(|| if node.size() > seen as u64 { node.bytes().ok() } else { None }).unwrap_or_default();
        if text.len() > seen {
            let new = &text[seen..];
            // Solo righe intere.
            let n = new.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            seen += n;
            for l in String::from_utf8_lossy(&new[..n]).lines() {
                let mut p = l.splitn(3, '\t');
                let (a, b, c) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
                match a {
                    "x" => why = Some(String::from(b)),
                    "r" => st(|s| s.found.push((b.into(), c.into()))),
                    _ => match a.parse() {
                        Ok(n) => say(n, b),
                        Err(_) => crate::serial_log(format_args!("[store] {l}")),
                    },
                }
            }
        }
        if let Some(c) = end {
            return if c == 0 { Ok(()) } else { Err(why.unwrap_or_else(|| tf!("lo Store si è fermato (codice {})", "the Store stopped (code {})", c >> 8))) };
        }
        crate::shell::pulse();
    }
}
