//! Desktop di Universal OS: compositore a doppio buffer, finestre trascinabili, barra superiore,
//! barra dei programmi, cursore e le applicazioni Esplora, Impostazioni, Processi e Navigatore.

mod agenda;
mod aggiorna;
mod blocco;
mod bluetooth;
pub mod calcola;
mod dialogo;
mod negozio;
mod orbita;
mod pannello;
mod radio;
mod dischi;
mod installa;
mod periferiche;
mod personalizza;
mod progresso;
mod energia;
mod assistente;
mod resoconto;
mod fotocamera;
mod scanner;
mod scrivania;
mod tasto;
mod tendine;

use crate::console::{self, Console};
use crate::gfx::{self, Canvas, FONT_H, Font, blend, rgb, text_width, width};
use crate::lingua::{err, t};
use crate::settings::{self, DOCK_H, SETTINGS, TOPBAR};
use crate::sfondi;
use crate::pic::{self, Pic};
use crate::ponte::{self, Ev, F_FIXED, F_FULL, F_NOFRAME, F_OVERRIDE, Msg};
use crate::finestre::{self, Surf, What};
use crate::{html, http, install, interrupts, launch, mouse, net, process, rtc, vfs};
use pc_keyboard::{DecodedKey, KeyCode};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub static DIRTY: AtomicBool = AtomicBool::new(false);
/// Il Terminale ha scritto qualcosa.
pub static TERM: AtomicBool = AtomicBool::new(false);
static GUI: Mutex<Option<Gui>> = Mutex::new(None);

const TITLE: i32 = 30;
const ROW_H: i32 = 22;
/// Lato del pulsante Orbita.
const ORB: i32 = 52;
static SYMBOL: &[u8] = include_bytes!("simbolo.bin");
/// Posti dei puntini lungo l'orbita del simbolo (tools/mksimbolo.py).
const DOTS: [(i32, i32); 12] = [(45, 19), (43, 22), (40, 25), (35, 28), (29, 31), (22, 33), (16, 35), (10, 35), (6, 34), (4, 33), (3, 30), (5, 27)];

/// I colori del desktop: scuro, chiaro.
/// Scritte sopra il colore scelto dall'utente.
fn ink() -> u32 {
    if settings::light() { 0xFFFFFF } else { 0x0B1018 }
}
macro_rules! colours {
    ($($n:ident $d:literal $l:literal),* $(,)?) => { $(#[allow(non_snake_case)] fn $n() -> u32 { if settings::light() { $l } else { $d } })* };
}
colours! {
    C_TOP 0x0B1A30 0xF4F7FB,
    C_TEXT 0xE9EEF6 0x14233A,
    C_DIM 0x97A6BC 0x566781,
    C_TITLE_ON 0x1D3657 0xDBE7F4,
    C_TITLE_OFF 0x142743 0xE8EEF5,
    C_BORDER 0x2E4666 0xBFCBDA,
    C_PANEL 0x0F1F37 0xFFFFFF,
    C_SIDE 0x0A172A 0xEFF3F8,
    C_FIELD 0x07111F 0xF6F8FB,
    C_CLOSE 0xFF5F57 0xF0504A,
    C_WARN 0xFFC857 0x9A5B00,
    C_ERR 0xFF6B6B 0xC22F2F,
    C_OK 0x6CD48A 0x1E7A43,
    C_LINK 0x7CB8FF 0x1B67B5,
    C_PRE 0xB8E0A0 0x3F6B1F,
}


#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Terminal,
    Files,
    Panel,
    Processes,
    Browser,
    /// Il menu principale.
    Orbita,
    /// Menu a tendina della rete.
    Net,
    /// Benvenuto di chi avvia dalla ISO.
    Hello,
    /// Personalizza: sfondo, scritta, colore, tema.
    Custom,
    /// Installazione guidata.
    Setup,
    /// Utilita' disco.
    Disks,
    /// Gestione periferiche.
    Devices,
    /// Aggiorna ora.
    Update,
    /// Invio di un feedback a wolmuti.
    Feedback,
    /// Lo Store: programmi da scaricare.
    Shop,
    Calc,
    Calendar,
    /// Blocco note.
    Notes,
    /// Avanzamento delle installazioni.
    Install,
    /// Scansione di fogli.
    Scan,
    Camera,
    /// Prova sul computer, con il resoconto.
    Trial,
    /// Wolmuti IA: richieste e problemi.
    Assistant,
    /// Menu della batteria.
    Energy,
    /// Domande del sistema: sta sopra tutte le altre finestre.
    Dialog,
    /// Schermata d'ingresso, a tutto schermo.
    Login,
    /// Finestra di un'applicazione Linux o Windows.
    App,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Nothing,
    Folder(&'static str),
    /// Una pagina inclusa nel sistema, nel Navigatore.
    Page(&'static str),
    Accent(usize),
    Wallpaper(usize),
    Lettering(usize),
    Theme(bool),
    NetBrowse,
    NetSettings,
    /// Reti senza fili: cerca, collegati, dimentica.
    AirSearch,
    Blue(bluetooth::Bl),
    AirJoin(usize),
    AirForget(usize),
    HelloInstall,
    HelloTry,
    OrbOpen(usize),
    OrbShut(usize),
    Language(bool),
    MouseSpeed,
    Clock,
    Keyboard,
    Daily,
    Panel(pannello::Pa),
    Shop(negozio::Sh),
    DlgField(usize),
    DlgButton(usize),
    LogUser(usize),
    LogOk,
    FbKind(usize),
    FbField(usize),
    FbTech,
    FbPreview,
    FbSend,
    FbSave,
    Open(Kind),
    OrbItem(usize),
    OrbFavorite(usize),
    OrbPlace(usize),
    PowerOff,
    /// Conferma o annulla in Pannello, Dischi.
    DiskAsk(bool),
    Setup(installa::Su),
    Disks(dischi::Di),
    Devices(periferiche::Pe),
    Upd(crate::aggiorna::Ask),
    Reboot,
    Admin,
    Place(u8),
    Up,
    NewFolder,
    NewFile,
    Delete,
    EmptyTrash,
    Untrash,
    Eject,
    FilePick(bool),
    FilePaste,
    FileStop,
    FileFind,
    FilePrint,
    FileShare,
    Calc(usize),
    Scan(scanner::Sa),
    Camera(fotocamera::Fo),
    Report(resoconto::Re),
    Assistant(assistente::As),
    Energy(energia::En),
    Cal(agenda::Ca),
    Note(blocco::No),
    SetWallpaper,
    Private,
    Row(usize),
    ClosePreview,
    NetSearch,
    NetAdd,
    NetLogin,
    Rename,
    AskField(usize),
    AskOk,
    AskCancel,
    BrBack,
    BrReload,
    BrHome,
    BrAddress,
    BrLink(usize),
    BrField(usize),
    BrSubmit(usize),
    BrUp,
    BrDown,
    BrCopy,
    /// Menu del tasto destro: Esplora, scrivania, Terminale, caselle di testo.
    FileOpen,
    FileAll,
    FileRefresh,
    FileTerminal,
    FileInfo,
    FileZip,
    FileLink,
    Desk(scrivania::De),
    Progress(progresso::Pr),
    OrbLink(usize),
    TermCopy,
    TermAll,
    TextPaste,
}

/// Trascinamento dentro Esplora.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FDrag {
    None,
    /// Selezione di righe da questa.
    Rows(usize),
    /// Voci premute in questo punto; `true` quando si stanno spostando.
    Move(i32, i32, bool),
}

#[derive(Clone, Copy)]
struct Hit {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    a: Action,
}

struct Window {
    kind: Kind,
    title: String,
    x: i32,
    y: i32,
    /// Dimensioni del contenuto.
    cw: i32,
    ch: i32,
    /// Vuoto per le applicazioni: i loro pixel stanno nella memoria del server X.
    content: Canvas,
    xid: u32,
    flags: u32,
    parent: u32,
    visible: bool,
    hits: Vec<Hit>,
    stale: bool,
    /// Il programma l'ha mostrata (una finestra ridotta resta "mostrata").
    mapped: bool,
    /// Pixel delle finestre di /dev/finestra, trasparenza (bit 8: per pixel) e puntatore.
    surf: Option<Arc<Surf>>,
    alpha: u32,
    cursor: u32,
}

/// Opzioni oltre a quelle del ponte.
const F_NOMAX: u32 = 1 << 8;
const F_NOMIN: u32 = 1 << 9;

impl Window {
    fn frame(&self) -> bool {
        self.flags & (F_NOFRAME | F_FULL | F_OVERRIDE) == 0
    }
    fn w(&self) -> i32 {
        if self.frame() { self.cw + 2 } else { self.cw }
    }
    fn h(&self) -> i32 {
        if self.frame() { self.ch + TITLE + 1 } else { self.ch }
    }
    /// Angolo in alto a sinistra del contenuto.
    fn origin(&self) -> (i32, i32) {
        if self.frame() { (self.x + 1, self.y + TITLE) } else { (self.x, self.y) }
    }
    fn is_app(&self) -> bool {
        self.kind == Kind::App
    }
    /// Centri dei pulsanti "riduci" e "ingrandisci" (solo applicazioni).
    fn min_center(&self) -> (i32, i32) {
        (self.x + self.w() - 64, self.y + TITLE / 2)
    }
    fn max_center(&self) -> (i32, i32) {
        (self.x + self.w() - 42, self.y + TITLE / 2)
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w() && y < self.y + self.h()
    }
    fn close_center(&self) -> (i32, i32) {
        (self.x + self.w() - 20, self.y + TITLE / 2)
    }
}

struct Fb {
    base: *mut u8,
    w: usize,
    h: usize,
    pitch: usize,
    bpp: usize,
    shifts: (u8, u8, u8),
}

unsafe impl Send for Fb {}

struct FilesState {
    cwd: String,
    entries: Vec<vfs::VEntry>,
    /// L'ultima voce scelta, tutte quelle scelte e quella da cui si allarga con Maiusc.
    selected: Option<usize>,
    chosen: Vec<usize>,
    anchor: Option<usize>,
    drag: FDrag,
    last_click: (usize, u64),
    preview: Option<(String, Vec<String>)>,
    message: (String, u32),
    ask: Option<Ask>,
    scroll: usize,
    /// Cartella a cui si riferisce lo scorrimento.
    shown: String,
    /// Elementi copiati o tagliati (`true`), da incollare altrove.
    held: (Vec<String>, bool),
    /// L'elenco mostra i risultati di una ricerca.
    searched: bool,
}

/// Una piccola domanda con una o due caselle, dentro Esplora.
struct Ask {
    what: AskKind,
    text: [String; 2],
    field: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AskKind {
    AddHost,
    Login,
    Find,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Address,
    Field(usize),
}

struct BrowserState {
    address: String,
    focus: Option<Focus>,
    page: Option<html::Page>,
    scroll: usize,
    status: (String, u32),
    history: Vec<String>,
    current: String,
    pending: Option<(String, bool)>,
    loading: bool,
    secure: bool,
    /// Testo della pagina e indirizzo di base, per ridisegnarla quando arrivano le immagini.
    source: Option<(String, http::Url)>,
    pics: Vec<(String, Pic)>,
    want_pics: bool,
}

/// Spostamento o ridimensionamento di un'applicazione.
#[derive(Clone, Copy)]
struct AppDrag {
    xid: u32,
    /// 0 = sposta; altrimenti i lati che si muovono: 1 sinistra, 2 destra, 4 alto, 8 basso.
    edges: u8,
    mx: i32,
    my: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct DockItem {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    what: Dock,
    label: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dock {
    Orbita,
    Window(usize),
}

/// Lavori lunghi chiesti dal desktop, svolti fuori dal suo blocco.
#[derive(Default)]
struct Jobs {
    scan: bool,
    wallpaper: bool,
    thumbs: bool,
    bars: bool,
    programs: bool,
    copies: bool,
    report: bool,
    trial: bool,
    assistant: bool,
    /// Prendere il modello di Wolmuti IA.
    fetch: bool,
    /// Cattura: tutto lo schermo, o solo la finestra davanti.
    shot: Option<bool>,
    resize: Option<(usize, usize)>,
}

pub struct Gui {
    fb: Fb,
    back: Canvas,
    wallpaper: Canvas,
    windows: Vec<Window>,
    setup: installa::Setup,
    disks: dischi::State,
    devices: periferiche::State,
    order: Vec<usize>,
    mx: i32,
    my: i32,
    /// Movimento non ancora mostrato, in mezzi punti.
    rest: (i32, i32),
    buttons: (bool, bool, bool),
    drag: Option<(usize, i32, i32)>,
    app_drag: Option<AppDrag>,
    /// Un tasto del mouse e' stato premuto dentro un'applicazione: tutto va a lei fino al rilascio.
    app_grab: bool,
    /// Il puntatore dell'applicazione e' "parcheggiato" fuori.
    parked: bool,
    xfocus: u32,
    /// Finestra di /dev/finestra che ha catturato il mouse, e quella sotto il puntatore.
    cap: u32,
    over: u32,
    cursor_img: (u32, [u32; 24], [u32; 24]),
    title_click: (usize, u64),
    keys: crate::keyboard::Raw,
    damage: Option<(i32, i32, i32, i32)>,
    cursor_at: (i32, i32),
    hover: bool,
    todo: Vec<Vec<String>>,
    /// 1 = spegnere, 2 = riavviare (fuori dal blocco del desktop).
    power: u8,
    toast: (String, u64),
    decoder: mouse::Decoder,
    last_second: u64,
    last_render: u64,
    mouse_ok: bool,
    files: FilesState,
    panel: pannello::PanelState,
    dialog: Option<dialogo::Dialog>,
    login: Option<dialogo::Login>,
    /// Un utente e' entrato: anche a schermo bloccato i suoi programmi restano aperti.
    session: bool,
    feed: dialogo::FeedState,
    shop: negozio::ShopState,
    /// Posizione della scritta della rete nella barra in alto.
    net_at: (i32, i32),
    /// E' comparsa una finestra nuova: se c'e' un'installazione che si vede, resta davanti.
    inst_front: bool,
    sound_at: i32,
    lang_at: i32,
    energy_at: i32,
    /// Chiesto di dormire.
    nap: u8,
    /// Quanto e' scarica la batteria (0..3), e quando si spegne da soli.
    low: (u8, u64),
    /// Dove comincia l'orologio: un clic apre il calendario.
    clock_at: i32,
    calc: calcola::State,
    scan: scanner::State,
    camera: fotocamera::State,
    trial: resoconto::State,
    assistant: assistente::State,
    /// Il puntatore e' sul pulsante Wolmuti IA.
    ia_hover: bool,
    agenda: agenda::State,
    note: blocco::State,
    browser: BrowserState,
    orbita: orbita::State,
    thumbs: Vec<Canvas>,
    jobs: Jobs,
    desk: scrivania::State,
    /// Menu del tasto destro.
    menu: Option<tasto::Menu>,
    inst: Vec<progresso::Inst>,
    inst_shown: usize,
    inst_seen: u64,
    /// Installazioni da fermare, fuori dal blocco del desktop.
    stops: Vec<(String, u32)>,
    /// Si sta selezionando nel Terminale.
    term_drag: bool,
}

/// Lo sfondo scelto. Un'immagine che non si apre lascia il posto al primo sfondo.
fn wallpaper(w: usize, h: usize) -> Canvas {
    let (style, text, path) = {
        let s = SETTINGS.lock();
        (s.wallpaper, s.lettering, s.picture.clone())
    };
    if style == sfondi::OWN {
        return match vfs::with(|v| v.read(&path)).and_then(|d| pic::decode(&d)) {
            Ok(p) => sfondi::cover(&p, w, h),
            Err(e) => {
                message(&tf!("Lo sfondo {} non si apre: {}", "The wallpaper {} cannot be opened: {}", path, err(e)));
                sfondi::draw(w, h, 0, text)
            }
        };
    }
    sfondi::draw(w, h, style, text)
}

pub fn start(fb: &limine::framebuffer::Framebuffer, mouse_ok: bool) -> bool {
    let (w, h) = (fb.width as usize, fb.height as usize);
    let need = w * h * 4 * 2 + 3 * 1024 * 1024;
    let free = crate::memory::heap_free();
    if fb.bpp < 24 || w < 800 || h < 600 {
        crate::boot!(false, "Lo schermo è {}x{} a {} bit: per il desktop servono almeno 800x600 a 24 bit. Nelle impostazioni della macchina virtuale dai più memoria alla scheda video", "The screen is {}x{} at {} bits: the desktop needs at least 800x600 at 24 bits. Give the video card more memory in the virtual machine settings", w, h, fb.bpp);
        return false;
    }
    if free < need {
        crate::boot!(false, "Memoria insufficiente per il desktop ({} MB liberi, ne servono {}): dai almeno 1 GB di RAM alla macchina", "Not enough memory for the desktop ({} MB free, {} needed): give the machine at least 1 GB of RAM", free >> 20, (need >> 20) + 1);
        return false;
    }
    let (wi, hi) = (w as i32, h as i32);
    let avail_h = hi - TOPBAR - DOCK_H - TITLE - 24;
    let bar_x = settings::bars().0;
    let top = settings::bars().1;
    let fw = (wi - 140).min(860);
    let pw = (wi - bar_x - 40).min(880);
    let live = !vfs::with(|v| v.installed) && install::BOOT_SLOT.lock().is_none();
    let mk = |kind, x, y, cw: i32, ch: i32, visible| Window {
        kind,
        title: orbita::title(kind),
        x: x + bar_x,
        y: y + top - TOPBAR,
        cw,
        ch,
        xid: 0,
        flags: match kind {
            Kind::Orbita | Kind::Net | Kind::Energy | Kind::Hello => F_NOFRAME,
            Kind::Login => F_NOFRAME | F_FULL,
            _ => 0,
        },
        parent: 0,
        content: Canvas::new(cw as usize, ch as usize, C_PANEL()),
        visible,
        hits: Vec::new(),
        stale: true,
        mapped: true,
        surf: None,
        alpha: 255,
        cursor: 0,
    };
    let windows = alloc::vec![
        mk(Kind::Processes, wi - 600 - bar_x, TOPBAR + 60, 540, 330, false),
        mk(Kind::Terminal, 60, TOPBAR + 40, (wi - 140).min(780), avail_h.min(460), false),
        mk(Kind::Files, 60, TOPBAR + 24, fw, avail_h.min(540), false),
        mk(Kind::Panel, (wi - bar_x - pw) / 2, TOPBAR + 16, pw, avail_h.min(620), false),
        mk(Kind::Browser, 40, TOPBAR + 12, (wi - 80).min(980), (avail_h + 10).min(680), false),
        mk(Kind::Orbita, 24, TOPBAR + 40, 1, 1, false),
        mk(Kind::Custom, (wi - 780) / 2, TOPBAR + 34, 780.min(wi - 20), avail_h.min(594), false),
        mk(Kind::Update, (wi - 640) / 2, TOPBAR + 40, 640.min(wi - 20), avail_h.min(500), false),
        mk(Kind::Feedback, (wi - 640) / 2, TOPBAR + 40, 640.min(wi - 20), avail_h.min(500), false),
        mk(Kind::Shop, (wi - 880.min(wi - 20)) / 2, TOPBAR + 20, 880.min(wi - 20), avail_h.min(600), false),
        mk(Kind::Dialog, 0, 0, 1, 1, false),
        Window { x: 0, y: 0, cw: wi, ch: hi, ..mk(Kind::Login, 0, 0, 1, 1, false) },
        mk(Kind::Calc, wi - calcola::SIZE.0 - 60 - bar_x, TOPBAR + 40, calcola::SIZE.0, calcola::SIZE.1, false),
        mk(Kind::Calendar, (wi - agenda::SIZE.0) / 2, TOPBAR + 30, agenda::SIZE.0, agenda::SIZE.1, false),
        mk(Kind::Notes, 70, TOPBAR + 26, 760.min(wi - 20), avail_h.min(560), false),
        mk(Kind::Net, 0, 0, 1, 1, false),
        mk(Kind::Energy, 0, 0, 1, 1, false),
        // Dal CD una finestra sola: installa oppure prova.
        mk(Kind::Hello, (wi - tendine::HELLO.0) / 2 - bar_x, (hi * 56 / 100).min(hi - DOCK_H - tendine::HELLO.1 - 8), tendine::HELLO.0, tendine::HELLO.1, live),
        mk(Kind::Setup, (wi - installa::SIZE.0.min(wi - 20)) / 2 - bar_x, TOPBAR + 40, installa::SIZE.0.min(wi - 20), avail_h.min(installa::SIZE.1), false),
        mk(Kind::Disks, (wi - dischi::SIZE.0.min(wi - 20)) / 2 - bar_x, TOPBAR + 30, dischi::SIZE.0.min(wi - 20), avail_h.min(dischi::SIZE.1), false),
        mk(Kind::Devices, (wi - periferiche::SIZE.0.min(wi - 20)) / 2 - bar_x + 20, TOPBAR + 34, periferiche::SIZE.0.min(wi - 20), avail_h.min(periferiche::SIZE.1), false),
        mk(Kind::Install, (wi - progresso::SIZE.0) / 2 - bar_x, TOPBAR + 110, progresso::SIZE.0, progresso::SIZE.1, false),
        mk(Kind::Scan, (wi - scanner::SIZE.0) / 2 - bar_x, TOPBAR + 44, scanner::SIZE.0, scanner::SIZE.1, false),
        mk(Kind::Camera, (wi - fotocamera::SIZE.0) / 2 - bar_x, TOPBAR + 34, fotocamera::SIZE.0, avail_h.min(fotocamera::SIZE.1), false),
        mk(Kind::Trial, (wi - resoconto::SIZE.0) / 2 - bar_x, TOPBAR + 34, resoconto::SIZE.0, avail_h.min(resoconto::SIZE.1), false),
        mk(Kind::Assistant, (wi - assistente::SIZE.0.min(wi - 20)) / 2 - bar_x, TOPBAR + 24, assistente::SIZE.0.min(wi - 20), avail_h.min(assistente::SIZE.1), false),
    ];
    let mut g = Gui {
        fb: Fb {
            base: fb.address() as *mut u8,
            w,
            h,
            pitch: fb.pitch as usize,
            bpp: fb.bpp as usize / 8,
            shifts: (fb.red_mask_shift, fb.green_mask_shift, fb.blue_mask_shift),
        },
        back: Canvas::new(w, h, 0),
        wallpaper: wallpaper(w, h),
        windows,
        setup: Default::default(),
        disks: Default::default(),
        devices: Default::default(),
        order: alloc::vec![8, 7, 6, 5, 4, 0, 1, 2, 3, 9, 12, 13, 14, 15, 16, 17, 18, 19, 20, 10],
        mx: wi / 2,
        my: hi / 2,
        rest: (0, 0),
        buttons: (false, false, false),
        drag: None,
        app_drag: None,
        app_grab: false,
        parked: true,
        xfocus: 0,
        cap: 0,
        over: 0,
        cursor_img: (0, [0; 24], [0; 24]),
        title_click: (usize::MAX, 0),
        keys: crate::keyboard::Raw::new(),
        damage: None,
        cursor_at: (0, 0),
        hover: false,
        todo: Vec::new(),
        power: 0,
        toast: (String::new(), 0),
        decoder: mouse::Decoder::new(),
        last_second: u64::MAX,
        last_render: 0,
        mouse_ok,
        files: FilesState { cwd: String::from("/dati"), entries: Vec::new(), selected: None, chosen: Vec::new(), anchor: None, drag: FDrag::None, last_click: (usize::MAX, 0), preview: None, message: (String::new(), C_DIM()), ask: None, scroll: 0, shown: String::new(), held: (Vec::new(), false), searched: false },
        panel: pannello::PanelState::new(),
        dialog: None,
        login: None,
        session: !crate::utenti::must_ask(),
        feed: dialogo::FeedState::new(),
        shop: negozio::ShopState::new(),
        net_at: (0, 0),
        inst_front: false,
        sound_at: i32::MIN / 2,
        lang_at: i32::MIN / 2,
        energy_at: i32::MIN / 2,
        nap: 0,
        low: (0, 0),
        clock_at: i32::MAX,
        calc: calcola::State::new(),
        scan: scanner::State::new(),
        camera: fotocamera::State::new(),
        trial: Default::default(),
        assistant: assistente::State::new(),
        ia_hover: false,
        agenda: agenda::State::load(),
        note: blocco::State::new(),
        browser: BrowserState {
            address: String::new(),
            focus: None,
            page: None,
            scroll: 0,
            status: (String::new(), C_DIM()),
            history: Vec::new(),
            current: String::new(),
            pending: Some((String::from(HOME), false)),
            loading: false,
            secure: false,
            source: None,
            pics: Vec::new(),
            want_pics: false,
        },
        orbita: orbita::State::new(),
        thumbs: Vec::new(),
        jobs: Jobs::default(),
        desk: scrivania::State::new(),
        menu: None,
        inst: Vec::new(),
        inst_shown: 0,
        inst_seen: 0,
        stops: Vec::new(),
        term_drag: false,
    };
    if live {
        g.panel.section = pannello::DISKS;
    }
    g.files_refresh();
    if !g.session {
        g.lock();
    }
    g.windows[1].content.fill(0, 0, 10_000, 10_000, rgb(0x10, 0x14, 0x1C));
    let term = &mut g.windows[1].content;
    let con = Console::with_buffer(term.px.as_mut_ptr() as *mut u8, term.w, term.h, term.w * 4);
    without_interrupts(|| {
        *console::CONSOLE.lock() = Some(con);
        *GUI.lock() = Some(g);
    });
    DIRTY.store(true, Ordering::Release);
    launch::set_screen(w, h);
    without_interrupts(|| *finestre::SCREEN.lock() = (w as i32, h as i32));
    true
}

// ---------------- piccoli componenti ----------------

fn chip(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, label: &str, a: Action) -> i32 {
    let acc = settings::accent();
    let w = text_width(label) + 12;
    c.round_rect(x, y - 2, w, 20, 6, blend(C_PANEL(), acc, 60));
    c.text(x + 6, y, label, acc);
    hits.push(Hit { x, y: y - 2, w, h: 20, a });
    w
}

fn button(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, label: &str, a: Action, primary: bool) -> i32 {
    let acc = settings::accent();
    let w = text_width(label) + 20;
    if primary {
        c.round_rect(x, y, w, 26, 6, acc);
        c.text(x + 10, y + 5, label, ink());
    } else {
        c.round_rect(x, y, w, 26, 6, C_BORDER());
        c.round_rect(x + 1, y + 1, w - 2, 24, 5, C_TITLE_OFF());
        c.text(x + 10, y + 5, label, C_TEXT());
    }
    hits.push(Hit { x, y, w, h: 26, a });
    w
}

fn big_width(label: &str) -> i32 {
    width(Font::Bold, label) + 32
}

fn big_button(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, label: &str, a: Action, primary: bool) -> i32 {
    let w = big_width(label);
    if primary {
        c.round_rect(x, y, w, 38, 8, settings::accent());
    } else {
        c.round_rect(x, y, w, 38, 8, C_BORDER());
        c.round_rect(x + 1, y + 1, w - 2, 36, 7, C_TITLE_OFF());
    }
    c.write(Font::Bold, x + 16, y + 11, label, if primary { ink() } else { C_TEXT() });
    hits.push(Hit { x, y, w, h: 38, a });
    w
}

/// Scrive una frase che va a capo da sola; le parti con un'azione diventano "chip" cliccabili.
fn sentence(c: &mut Canvas, hits: &mut Vec<Hit>, x0: i32, mut y: i32, maxw: i32, parts: &[(&str, Option<Action>)], color: u32) -> i32 {
    let mut x = x0;
    for (idx, (text, act)) in parts.iter().enumerate() {
        // Spazio tra un pezzo e l'altro, tranne prima della punteggiatura.
        if idx > 0 && x > x0 && !text.starts_with(['.', ',', ':', ';', ')']) {
            x += text_width(" ");
        }
        match act {
            Some(a) => {
                let w = text_width(text) + 12;
                if x + w > x0 + maxw {
                    x = x0;
                    y += 24;
                }
                x += chip(c, hits, x, y, text, *a);
            }
            None => {
                for (i, word) in text.split(' ').enumerate() {
                    let piece = if i == 0 { String::from(word) } else { format!(" {word}") };
                    let w = text_width(&piece);
                    if x + w > x0 + maxw && x > x0 {
                        x = x0;
                        y += 24;
                        let t = word;
                        x += c.text(x, y, t, color);
                        continue;
                    }
                    x += c.text(x, y, &piece, color);
                }
            }
        }
    }
    y + 24
}

fn heading(c: &mut Canvas, x: i32, y: i32, t: &str) -> i32 {
    c.write(Font::Bold, x, y, t, settings::accent());
    c.fill(x, y + 19, c.w as i32 - x - 24, 1, C_BORDER());
    y + 28
}

/// Si apre nel Blocco note?
fn text_like(name: &str) -> bool {
    name.contains('.') && matches!(name.rsplit('.').next().unwrap_or(""), "txt" | "md" | "log" | "ini" | "cfg" | "conf" | "json" | "xml" | "csv" | "srt" | "py" | "c" | "h" | "cpp" | "rs" | "js" | "css" | "sh" | "reg" | "inf" | "bat" | "cmd")
}

pub fn human(n: u64) -> String {
    if n >= 1 << 30 {
        format!("{}.{} GB", n >> 30, ((n % (1 << 30)) * 10) >> 30)
    } else if n >= 1 << 20 {
        format!("{} MB", n >> 20)
    } else if n >= 1024 {
        format!("{} KB", n >> 10)
    } else {
        format!("{n} byte")
    }
}

// ---------------- Esplora ----------------

/// Nome, percorso e descrizione dei dischi, nelle due lingue.
const PLACES: [((&str, &str), (&str, &str), &str); 8] = [
    (("Scrivania", "Desktop"), ("file sullo sfondo", "files on the desktop"), scrivania::DIR),
    (("Dati", "Data"), ("exFAT, condivisa", "exFAT, shared"), "/dati"),
    (("Sistema", "System"), ("UFS, con permessi", "UFS, with permissions"), "/sistema"),
    (("Avvio", "Boot"), ("FAT, sola lettura", "FAT, read only"), "/avvio"),
    (("CD", "CD"), ("ISO, sola lettura", "ISO, read only"), "/cd"),
    (("Rete", "Network"), ("altri computer", "other computers"), "/rete"),
    (("Esterni", "External"), ("chiavette e dischi", "USB and other disks"), "/esterni"),
    (("Cestino", "Trash"), ("file eliminati", "deleted files"), vfs::TRASH),
];

/// Le cartelle standard hanno un nome italiano sul disco; in inglese si mostrano tradotte.
fn shown_name<'a>(cwd: &str, name: &'a str) -> &'a str {
    const NAMES: [(&str, &str, &str); 13] = [
        ("/dati", "Scrivania", "Desktop"),
        ("/dati", "Documenti", "Documents"), ("/dati", "Immagini", "Pictures"), ("/dati", "Musica", "Music"), ("/dati", "Scaricati", "Downloads"), ("/dati", "Cestino", "Trash"),
        ("/dati", "Aggiornamenti", "Updates"), ("/", "dati", "Data"), ("/", "sistema", "System"), ("/", "avvio", "Boot"), ("/", "rete", "Network"), ("/", "cd", "CD"), ("/", "esterni", "External"),
    ];
    let name = scrivania::plain(name);
    if !crate::lingua::en() {
        return name;
    }
    NAMES.iter().find(|n| n.0 == cwd && n.1 == name).map(|n| n.2).unwrap_or(name)
}

/// Il testo del Terminale. Se in quel momento ci sta scrivendo un altro processore si lascia stare.
fn term(f: impl FnOnce(&mut Console)) {
    if let Some(mut g) = console::CONSOLE.try_lock() {
        if let Some(c) = g.as_mut() {
            f(c);
        }
    }
}

/// Ctrl+C nel Terminale: se c'e' del testo scelto lo copia, altrimenti ferma il comando.
pub fn term_copy() -> bool {
    without_interrupts(|| GUI.lock().as_mut().is_some_and(|g| g.login.is_none() && g.top() == Some(g.index_of(Kind::Terminal)) && g.term_copy()))
}
/// Davanti c'e' il Terminale: qui si incollano anche piu' righe.
pub fn in_terminal() -> bool {
    without_interrupts(|| GUI.lock().as_ref().is_some_and(|g| g.login.is_none() && g.dialog.is_none() && g.top() == Some(g.index_of(Kind::Terminal))))
}

/// Il disco esterno in cui si trova una cartella.
fn outside(path: &str) -> Option<crate::esterni::Info> {
    let name = path.strip_prefix("/esterni/")?.split('/').next()?;
    crate::esterni::infos().into_iter().find(|i| i.name == name)
}

/// Cartelle in cui non si puo' creare, incollare o cancellare.
fn read_only(cwd: &str) -> bool {
    cwd == "/" || cwd == "/esterni" || cwd == "/rete" || cwd.starts_with("/cd") || cwd.starts_with("/avvio") || cwd.starts_with(vfs::TRASH) || outside(cwd).is_some_and(|d| !d.writable)
}

fn draw_files(c: &mut Canvas, hits: &mut Vec<Hit>, st: &FilesState) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    // Barra laterale con i luoghi.
    c.fill(0, 0, 150, h, C_SIDE());
    let mut y = 12;
    for (i, (name, desc, path)) in PLACES.iter().enumerate() {
        let mounted = vfs::with(|v| match i {
            0 | 1 => v.data.is_some(),
            2 => v.system.is_some(),
            3 => v.boot.is_some(),
            4 => v.cd.is_some(),
            6 => crate::esterni::any(),
            _ => true,
        });
        if !mounted {
            continue;
        }
        let active = st.cwd.starts_with(path) && (i != 1 || !st.cwd.starts_with(vfs::TRASH) && !st.cwd.starts_with(scrivania::DIR));
        if active {
            c.round_rect(6, y - 4, 138, 42, 6, blend(C_SIDE(), acc, 50));
        }
        c.text(16, y, t(name.0, name.1), if active { acc } else { C_TEXT() });
        c.write(Font::Small, 16, y + 18, t(desc.0, desc.1), C_DIM());
        hits.push(Hit { x: 6, y: y - 4, w: 138, h: 42, a: Action::Place(i as u8) });
        y += 50;
    }
    // Barra degli strumenti.
    let x0 = 162;
    let mut bx = x0;
    bx += button(c, hits, bx, 8, t("Su", "Up"), Action::Up, false) + 8;
    if st.preview.is_some() {
        button(c, hits, bx, 8, t("Chiudi", "Close"), Action::ClosePreview, false);
    } else if st.cwd == "/" {
        // L'elenco dei dischi: niente da creare o cancellare.
    } else if st.cwd == vfs::TRASH {
        bx += button(c, hits, bx, 8, t("Ripristina", "Restore"), Action::Untrash, true) + 8;
        bx += button(c, hits, bx, 8, t("Elimina per sempre", "Delete forever"), Action::Delete, false) + 8;
        button(c, hits, bx, 8, t("Svuota il cestino", "Empty the trash"), Action::EmptyTrash, false);
    } else if st.cwd == "/rete" {
        bx += button(c, hits, bx, 8, t("Cerca computer", "Find computers"), Action::NetSearch, false) + 8;
        button(c, hits, bx, 8, t("Aggiungi computer", "Add computer"), Action::NetAdd, false);
    } else if vfs::parent(&st.cwd) == "/rete" {
        button(c, hits, bx, 8, t("Accedi con nome e password", "Sign in with name and password"), Action::NetLogin, false);
    } else if st.cwd == "/esterni" {
        // I dischi esterni: si entra in uno.
    } else if let Some(d) = outside(&st.cwd).filter(|d| !d.writable) {
        if d.usb {
            bx += button(c, hits, bx, 8, t("Rimuovi in sicurezza", "Remove safely"), Action::Eject, false) + 12;
        }
        let s = match d.why {
            Some(e) => tf!("Solo lettura: {}.", "Read only: {}.", crate::lingua::err(e)),
            None => tf!("Disco {}: si può solo leggere.", "{} disk: read only.", d.kind),
        };
        c.text(bx, 13, &s, C_DIM());
    } else {
        bx += button(c, hits, bx, 8, t("+ Cartella", "+ Folder"), Action::NewFolder, false) + 8;
        bx += button(c, hits, bx, 8, "+ File", Action::NewFile, false) + 8;
        bx += button(c, hits, bx, 8, t("Rinomina", "Rename"), Action::Rename, false) + 8;
        bx += button(c, hits, bx, 8, t("Elimina", "Delete"), Action::Delete, false) + 8;
        let chosen = st.selected.and_then(|i| st.entries.get(i));
        if chosen.is_some_and(|e| !e.is_dir && pic::is_image(&e.name)) {
            button(c, hits, bx, 8, t("Sfondo", "Wallpaper"), Action::SetWallpaper, true);
        } else if st.cwd.starts_with("/sistema") {
            button(c, hits, bx, 8, t("Privato", "Private"), Action::Private, false);
        }
    }
    // A destra del percorso: copia, taglia e incolla.
    let mut rx = w - 12;
    let working = crate::copia::busy();
    let ro = read_only(&st.cwd);
    let mut put = |c: &mut Canvas, label: &str, a: Action, primary: bool| {
        rx -= text_width(label) + 20;
        button(c, hits, rx, 38, label, a, primary);
        rx -= 6;
    };
    if st.preview.is_none() {
        if working {
            put(c, t("Interrompi", "Stop"), Action::FileStop, false);
        } else if !st.held.0.is_empty() && !ro {
            put(c, t("Incolla", "Paste"), Action::FilePaste, true);
        }
        if st.cwd != "/" && st.cwd != "/rete" && !st.cwd.starts_with(vfs::TRASH) {
            put(c, t("Cerca", "Search"), Action::FileFind, false);
        }
        if outside(&st.cwd).is_some_and(|d| d.usb && d.writable) {
            put(c, t("Rimuovi", "Eject"), Action::Eject, false);
        }
        if st.selected.and_then(|i| st.entries.get(i)).is_some_and(|e| !e.is_dir && crate::stampa::prints(&e.name)) {
            put(c, t("Stampa", "Print"), Action::FilePrint, false);
        }
        if st.cwd.starts_with("/dati") && !st.cwd.starts_with(vfs::TRASH) && st.selected.and_then(|i| st.entries.get(i)).is_some_and(|e| e.is_dir && e.name != "Cestino") {
            put(c, t("Condividi", "Share"), Action::FileShare, false);
        }
        if st.selected.is_some() && st.cwd != "/" && st.cwd != "/esterni" && st.cwd != "/rete" && !st.cwd.starts_with(vfs::TRASH) {
            if !ro {
                put(c, t("Taglia", "Cut"), Action::FilePick(true), false);
            }
            put(c, t("Copia", "Copy"), Action::FilePick(false), false);
        }
    }
    c.text(x0, 44, &gfx::fit(Font::Ui, &st.cwd, rx - x0), C_DIM());
    c.fill(x0, 68, w - x0 - 12, 1, C_BORDER());
    let list_top = 76;
    let list_bottom = h - 28;
    if let Some((name, lines)) = &st.preview {
        c.text(x0, list_top, name, acc);
        for (i, l) in lines.iter().enumerate() {
            let yy = list_top + 24 + i as i32 * 18;
            if yy > list_bottom - 18 {
                break;
            }
            c.text(x0, yy, l, C_TEXT());
        }
    } else {
        let show_perm = st.cwd.starts_with("/sistema");
        let rows = ((list_bottom - list_top) / ROW_H).max(1) as usize;
        if st.entries.len() > rows {
            // Barra di scorrimento.
            let full = list_bottom - list_top;
            let bh = (full * rows as i32 / st.entries.len() as i32).max(24);
            let by = (full - bh) * st.scroll as i32 / (st.entries.len() - rows) as i32;
            c.round_rect(w - 9, list_top + by, 5, bh, 2, C_BORDER());
        }
        for (i, e) in st.entries.iter().enumerate().skip(st.scroll).take(rows) {
            let yy = list_top + (i - st.scroll) as i32 * ROW_H;
            if st.chosen.contains(&i) {
                c.round_rect(x0 - 4, yy - 2, w - x0 - 8, ROW_H, 4, blend(C_PANEL(), acc, 60));
            }
            if e.is_dir {
                c.fill(x0, yy + 3, 7, 3, 0xE8C06A);
                c.round_rect(x0, yy + 5, 16, 11, 2, 0xE8C06A);
            } else {
                let (color, _) = orbita::file_look(&e.name);
                c.round_rect(x0 + 2, yy + 1, 12, 16, 2, color);
                c.fill(x0 + 5, yy + 6, 6, 1, C_PANEL());
                c.fill(x0 + 5, yy + 9, 6, 1, C_PANEL());
                c.fill(x0 + 5, yy + 12, 4, 1, C_PANEL());
            }
            let right = if show_perm {
                format!("{}   {}   {}", e.perm.clone().unwrap_or_default(), vfs::user_name(e.owner.unwrap_or(0)), if e.is_dir { String::new() } else { human(e.size) })
            } else if e.is_dir {
                String::from(t("cartella", "folder"))
            } else {
                human(e.size)
            };
            let rw = text_width(&right);
            c.text(w - 16 - rw, yy + 2, &right, C_DIM());
            c.text(x0 + 24, yy + 2, &gfx::fit(Font::Ui, shown_name(&st.cwd, &e.name), w - x0 - 56 - rw), C_TEXT());
            hits.push(Hit { x: x0 - 4, y: yy - 2, w: w - x0 - 8, h: ROW_H, a: Action::Row(i) });
        }
        if st.entries.is_empty() {
            let text = if st.cwd == "/rete" { t("Nessun computer: premi Cerca, oppure Aggiungi per scriverne il nome o l'indirizzo.", "No computers: press Find, or Add to type a name or address.") } else { t("Questa cartella è vuota.", "This folder is empty.") };
            dialogo::paragraphs(c, x0, list_top, w - x0 - 16, text, C_DIM());
        }
    }
    if let Some(a) = &st.ask {
        let (title, labels): (&str, &[&str]) = match a.what {
            AskKind::AddHost => (t("Aggiungi un computer", "Add a computer"), &[t("Nome o indirizzo IP", "Name or IP address")]),
            AskKind::Find => (t("Cerca in questa cartella, anche dentro i testi", "Search this folder, inside text files too"), &[t("Parole da cercare", "Words to find")]),
            AskKind::Login => (t("Accedi al computer", "Sign in to the computer"), &[t("Nome utente", "User name"), "Password"]),
        };
        let bh = 84 + labels.len() as i32 * 34;
        let (bw, bx, by) = ((w - x0 - 40).min(460), x0 + 8, list_top + 16);
        hits.clear();
        hits.push(Hit { x: 0, y: 0, w, h, a: Action::AskField(a.field) });
        c.round_rect(bx - 1, by - 1, bw + 2, bh + 2, 8, C_BORDER());
        c.round_rect(bx, by, bw, bh, 8, C_SIDE());
        c.text(bx + 14, by + 10, title, acc);
        for (i, l) in labels.iter().enumerate() {
            let fy = by + 36 + i as i32 * 34;
            c.text(bx + 14, fy + 5, l, C_DIM());
            let fx = bx + 178;
            c.round_rect(fx, fy, bw - 192, 28, 4, if a.field == i { acc } else { C_BORDER() });
            c.round_rect(fx + 1, fy + 1, bw - 194, 26, 4, C_PANEL());
            let t: String = if a.what == AskKind::Login && i == 1 { a.text[1].chars().map(|_| '•').collect() } else { a.text[i].clone() };
            let end = c.text(fx + 7, fy + 5, gfx::fit_tail(&t, bw - 212), C_TEXT());
            if a.field == i {
                c.fill(fx + 8 + end, fy + 5, 1, 17, C_TEXT());
            }
            hits.push(Hit { x: fx, y: fy, w: bw - 192, h: 28, a: Action::AskField(i) });
        }
        let bw2 = button(c, hits, bx + 14, by + bh - 38, t("Conferma", "OK"), Action::AskOk, true);
        button(c, hits, bx + 22 + bw2, by + bh - 38, t("Annulla", "Cancel"), Action::AskCancel, false);
    }
    c.fill(150, h - 26, w - 150, 1, C_BORDER());
    let (status, col) = match crate::copia::progress() {
        Some(p) => (p, settings::accent()),
        None if crate::zip::busy() => (crate::zip::progress(), settings::accent()),
        None if st.message.0.is_empty() => (orbita::count_text(st.entries.len()), C_DIM()),
        None => st.message.clone(),
    };
    c.text(x0, h - 21, &gfx::fit(Font::Ui, &status, w - x0 - 12), col);
}

fn draw_processes(c: &mut Canvas) {
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let right = |c: &mut Canvas, x: i32, y: i32, s: &str, col: u32| {
        c.text(x - text_width(s), y, s, col);
    };
    let acc = settings::accent();
    right(c, 56, 10, "PID", acc);
    c.text(76, 10, t("Nome", "Name"), acc);
    c.text(w - 310, 10, t("Stato", "State"), acc);
    right(c, w - 120, 10, "CPU", acc);
    right(c, w - 18, 10, t("Memoria", "Memory"), acc);
    c.fill(16, 32, w - 32, 1, C_BORDER());
    let mut l = process::list();
    l.sort_by(|a, b| b.cpu_ms.cmp(&a.cpu_ms));
    for (i, p) in l.iter().take(((h - 74) / 20).max(1) as usize).enumerate() {
        let y = 40 + i as i32 * 20;
        right(c, 56, y, &format!("{}", p.pid), C_DIM());
        c.text(76, y, &gfx::fit(Font::Ui, &p.name, w - 400), C_TEXT());
        c.text(w - 310, y, &err(&format!("{}", p.state)), C_DIM());
        right(c, w - 120, y, &format!("{}.{} s", p.cpu_ms / 1000, p.cpu_ms / 100 % 10), C_TEXT());
        right(c, w - 18, y, &format!("{} MB", p.mem_kb / 1024), C_TEXT());
    }
    let foot = tf!("Processi: {}. Acceso da {} minuti.", "Processes: {}. On for {} minutes.", l.len(), interrupts::uptime_ms() / 60_000);
    c.text(16, h - 26, &foot, C_DIM());
}

const CURSOR: [&str; 19] = [
    "X", "XX", "X.X", "X..X", "X...X", "X....X", "X.....X", "X......X", "X.......X", "X........X",
    "X.........X", "X..........X", "X......XXXXX", "X...X..X", "X..XX..X", "X.X  X..X", "XX   X..X", "      X..X", "       XX",
];

/// Puntatori diversi dalla freccia: 24 righe da 24 bit con il centro in (12, 12), tratto e contorno.
fn cursor_image(shape: u32) -> ([u32; 24], [u32; 24]) {
    let mut a = [0u32; 24];
    let mut put = |x: i32, y: i32| {
        if (0..24).contains(&x) && (0..24).contains(&y) {
            a[y as usize] |= 1 << x;
        }
    };
    // Doppia freccia lungo (dx, dy).
    let mut arrows = |dx: i32, dy: i32| {
        let n = if dx != 0 && dy != 0 { 6 } else { 8 };
        for i in -n..=n {
            put(12 + i * dx, 12 + i * dy);
            if dx != 0 && dy != 0 {
                put(13 + i * dx, 12 + i * dy);
            }
        }
        for s in [-1, 1] {
            for k in 1..=4 {
                if dx != 0 && dy != 0 {
                    put(12 + s * n * dx - s * dx * k, 12 + s * n * dy);
                    put(12 + s * n * dx, 12 + s * n * dy - s * dy * k);
                } else {
                    for o in -k..=k {
                        put(12 + (s * (n - k)) * dx + o * dy, 12 + (s * (n - k)) * dy + o * dx);
                    }
                }
            }
        }
    };
    match shape {
        5 => arrows(1, 1),
        6 => arrows(1, -1),
        7 => arrows(1, 0),
        8 => arrows(0, 1),
        9 => {
            arrows(1, 0);
            arrows(0, 1);
        }
        1 => {
            for y in 4..=20 {
                put(12, y);
            }
            for x in [9, 10, 14, 15] {
                put(x, 3);
                put(x, 21);
            }
            for x in [11, 13] {
                put(x, 4);
                put(x, 20);
            }
        }
        2 => {
            // Clessidra.
            for x in 6..=18 {
                for y in [3, 4, 20, 21] {
                    put(x, y);
                }
            }
            for k in 0..=5 {
                for (x, y) in [(7 + k, 5 + k), (17 - k, 5 + k), (7 + k, 19 - k), (17 - k, 19 - k)] {
                    put(x, y);
                    put(x, y + if y < 12 { 1 } else { -1 });
                }
                for x in 12 - k..=12 + k {
                    if k < 4 {
                        put(x, 15 + k);
                    }
                }
            }
        }
        3 => {
            for i in 3..=21 {
                put(i, 12);
                put(12, i);
            }
        }
        10 => {
            for y in -9..=9i32 {
                for x in -9..=9i32 {
                    let d = x * x + y * y;
                    if (50..=84).contains(&d) || d < 60 && (x - y).abs() <= 1 {
                        put(12 + x, 12 + y);
                    }
                }
            }
        }
        11 => {
            // Mano: la punta dell'indice e' il punto attivo.
            const HAND: [&str; 12] = ["XX", "XX", "XX", "XX", "XXXX", "XXXXXX", "XXXXXXXX", "XXXXXXXX", "XXXXXXXX", "XXXXXXXX", " XXXXXX", " XXXXXX"];
            for (y, r) in HAND.iter().enumerate() {
                for (x, c) in r.bytes().enumerate() {
                    if c == b'X' {
                        put(12 + x as i32, 12 + y as i32);
                    }
                }
            }
            for (x, y) in [(11, 18), (10, 18), (11, 19), (10, 17), (9, 17), (11, 20)] {
                put(x, y);
            }
        }
        255 => {}
        _ => arrows(0, 1),
    }
    let mut e = [0u32; 24];
    for y in 0..24usize {
        for k in y.saturating_sub(1)..=(y + 1).min(23) {
            e[y] |= a[k] | a[k] << 1 | a[k] >> 1;
        }
    }
    (a, e)
}

impl Gui {
    /// Il pulsante Orbita, solo in basso a sinistra.
    fn orb(&self) -> (i32, i32) {
        (14, self.fb.h as i32 - DOCK_H + 3)
    }
    fn on_orb(&self) -> bool {
        let (x, y) = self.orb();
        (x..x + ORB).contains(&self.mx) && (y..y + ORB).contains(&self.my)
    }

    /// Il pulsante Wolmuti IA, accanto a Orbita: (x, y, larghezza, altezza).
    fn ia(&self) -> (i32, i32, i32, i32) {
        let (x, y) = self.orb();
        (x + ORB + 10, y + 7, 46 + width(Font::Bold, "Wolmuti IA"), 38)
    }
    fn on_ia(&self) -> bool {
        let (x, y, w, h) = self.ia();
        self.login.is_none() && (x..x + w).contains(&self.mx) && (y..y + h).contains(&self.my)
    }

    /// Le finestre da elencare in Orbita, dalla piu' recente.
    fn open_windows(&self) -> Vec<usize> {
        self.order
            .iter()
            .rev()
            .copied()
            .filter(|&i| {
                let w = &self.windows[i];
                if w.is_app() {
                    return w.xid != 0 && w.mapped && w.flags & F_OVERRIDE == 0 && !self.windows.iter().any(|p| p.xid != 0 && p.xid == w.parent);
                }
                w.visible && !matches!(w.kind, Kind::Orbita | Kind::Net | Kind::Energy | Kind::Hello | Kind::Login | Kind::Dialog)
            })
            .collect()
    }

    /// Riporta davanti una finestra aperta, anche se ridotta.
    fn bring(&mut self, i: usize) {
        if finestre::mine(self.windows[i].xid) && !self.windows[i].visible {
            finestre::send(self.windows[i].xid, finestre::E_STATE, 0, 0, 0, 0, 0);
        }
        self.windows[i].visible = true;
        self.windows[i].stale = true;
        self.raise(i);
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    /// Mostra una finestra del sistema e la porta davanti.
    fn show(&mut self, k: Kind) {
        let i = self.index_of(k);
        if k == Kind::Custom && self.thumbs.is_empty() {
            self.jobs.thumbs = true;
        }
        match k {
            Kind::Panel => self.panel_reload(),
            Kind::Disks => self.disks_open(),
            Kind::Devices => self.devices_open(),
            Kind::Feedback => self.feedback_open(),
            Kind::Scan => self.scan_opened(),
            Kind::Camera => self.camera.opened(),
            Kind::Trial => self.jobs.trial = true,
            Kind::Assistant => self.jobs.assistant = true,
            _ => {}
        }
        if k == Kind::Calendar && !self.windows[i].visible {
            self.agenda = agenda::State::load();
        }
        if k == Kind::Update && !self.windows[i].visible {
            crate::aggiorna::ask(crate::aggiorna::Ask::Search);
        }
        self.windows[i].visible = true;
        self.windows[i].stale = true;
        self.raise(i);
        self.sync_focus();
        DIRTY.store(true, Ordering::Release);
    }

    /// Le barre si sono spostate: le finestre devono restare raggiungibili.
    fn bars_moved(&mut self) {
        let (l, top, b) = settings::bars();
        let (sw, sh) = (self.fb.w as i32, self.fb.h as i32);
        for i in 0..self.windows.len() {
            let w = &self.windows[i];
            if matches!(w.kind, Kind::Orbita | Kind::Net | Kind::Energy) || w.xid != 0 && (!w.frame() || !w.visible) {
                continue;
            }
            let (x, y) = (w.x.min(sw - 80).max(l), w.y.min(sh - b - TITLE).max(top));
            if (x, y) == (w.x, w.y) {
                continue;
            }
            if w.xid == 0 {
                (self.windows[i].x, self.windows[i].y) = (x, y);
            } else if finestre::mine(w.xid) {
                let w = &mut self.windows[i];
                (w.x, w.y) = (x, y);
                finestre::send(w.xid, finestre::E_CONFIG, x + 1, y + TITLE, w.cw, w.ch, 0);
            } else {
                ponte::send(Ev::Move(w.xid, x + 1, y + TITLE));
            }
        }
        self.jobs.bars = true;
        finestre::screen_changed();
    }

    /// Chiede di aprire un'applicazione (parte appena il desktop e' libero).
    fn open(&mut self, name: &str, mut cmd: Vec<String>) {
        let exe = cmd.get(1).is_some_and(|p| p.to_ascii_lowercase().ends_with(".exe"));
        if !launch::linux() && exe && cmd[0] == "osu-apri" {
            cmd[0] = String::from("osu-windows");
        }
        // Senza i componenti Linux funzionano i programmi nostri e quelli Windows che stanno nel nostro livello.
        let ours = cmd[0].starts_with('@') || (exe && cmd[0] == "osu-windows");
        if !launch::linux() && !ours {
            self.toast = (tf!("Per aprire {name} servono i componenti Linux: installali dallo Store.", "To open {name} you need the Linux components: install them from the Store."), interrupts::uptime_ms() + 9000);
            self.show(Kind::Shop);
        } else {
            self.toast = (tf!("Avvio {name}...", "Starting {name}..."), interrupts::uptime_ms() + 9000);
            self.todo.push(cmd);
        }
        DIRTY.store(true, Ordering::Release);
    }

    fn app(&self, xid: u32) -> Option<usize> {
        self.windows.iter().position(|w| w.xid == xid && xid != 0)
    }

    /// La finestra in primo piano (menu e suggerimenti esclusi).
    fn top(&self) -> Option<usize> {
        self.order.iter().rev().copied().find(|&i| self.windows[i].visible && self.windows[i].flags & F_OVERRIDE == 0)
    }

    fn fullscreen(&self) -> bool {
        self.top().map(|i| self.windows[i].flags & F_FULL != 0).unwrap_or(false)
    }

    fn window_at(&self, x: i32, y: i32) -> Option<usize> {
        self.order.iter().rev().copied().find(|&i| self.windows[i].visible && self.windows[i].contains(x, y))
    }

    /// Comunica alle applicazioni quale finestra ha la tastiera.
    fn sync_focus(&mut self) {
        let id = if self.desk.focus { 0 } else { self.top().map(|i| self.windows[i].xid).unwrap_or(0) };
        if id != self.xfocus {
            let old = core::mem::replace(&mut self.xfocus, id);
            if finestre::mine(old) {
                finestre::send(old, finestre::E_FOCUS, 0, 0, 0, 0, 0);
            }
            if finestre::mine(id) {
                finestre::send(id, finestre::E_FOCUS, 0, 0, 1, 0, 0);
            }
            ponte::send(Ev::Focus(if finestre::mine(id) { 0 } else { id }));
        }
    }

    fn app_messages(&mut self) {
        for m in ponte::take() {
            match m {
                Msg::Ready => {
                    self.xfocus = 0;
                    ponte::send(Ev::Keyboard(SETTINGS.lock().keyboard as i32));
                }
                Msg::Closed => {
                    for i in 0..self.windows.len() {
                        if self.windows[i].is_app() && !finestre::mine(self.windows[i].xid) {
                            self.forget(i);
                        }
                    }
                    if !finestre::mine(self.xfocus) {
                        self.xfocus = 0;
                    }
                    (self.app_grab, self.app_drag, self.parked) = (false, None, true);
                }
                Msg::Win { id, x, y, w, h, flags, parent } => {
                    let i = match self.app(id) {
                        Some(i) => i,
                        None => {
                            let i = self.new_app(id, flags, parent);
                            self.toast.1 = 0;
                            self.raise(i);
                            i
                        }
                    };
                    let win = &mut self.windows[i];
                    (win.flags, win.parent, win.cw, win.ch) = (flags, parent, w, h);
                    (win.x, win.y) = if win.frame() { (x - 1, y - TITLE) } else { (x, y) };
                }
                Msg::Gone(id) => {
                    if let Some(i) = self.app(id) {
                        self.forget(i);
                    }
                }
                Msg::Title(id, t) => {
                    if let Some(i) = self.app(id) {
                        self.windows[i].title = t.replace(['\u{2013}', '\u{2014}'], "-").replace('\u{2019}', "'");
                    }
                }
                Msg::Activate(id) => {
                    if let Some(i) = self.app(id) {
                        self.windows[i].visible = true;
                        self.raise(i);
                    }
                }
                Msg::Damage(x, y, w, h) => {
                    self.damage((x, y, x + w, y + h));
                }
                Msg::Drag(id, dir) => {
                    if self.buttons.0 && dir <= 8 {
                        let edges = [5u8, 4, 6, 2, 10, 8, 9, 1, 0][dir as usize];
                        self.start_drag(id, edges);
                        self.app_grab = false;
                    }
                }
            }
        }
    }

    fn new_app(&mut self, id: u32, flags: u32, parent: u32) -> usize {
        let nw = Window {
            kind: Kind::App, title: String::new(), x: 0, y: 0, cw: 0, ch: 0, content: Canvas::new(0, 0, 0), xid: id, flags, parent,
            visible: true, hits: Vec::new(), stale: false, mapped: true, surf: None, alpha: 255, cursor: 0,
        };
        self.inst_front |= flags & F_OVERRIDE == 0;
        match self.windows.iter().position(|w| w.is_app() && w.xid == 0) {
            Some(i) => {
                self.windows[i] = nw;
                i
            }
            None => {
                self.windows.push(nw);
                self.windows.len() - 1
            }
        }
    }

    fn damage(&mut self, r: (i32, i32, i32, i32)) {
        self.damage = Some(match self.damage {
            Some(d) => (d.0.min(r.0), d.1.min(r.1), d.2.max(r.2), d.3.max(r.3)),
            None => r,
        });
    }

    /// Da ridisegnare solo la finestra `k`, se si vede.
    fn damage_window(&mut self, k: Kind) {
        let w = &self.windows[self.index_of(k)];
        if w.visible {
            self.damage((w.x, w.y, w.x + w.w(), w.y + w.h()));
        }
    }

    /// Posizione e opzioni di una finestra di /dev/finestra.
    fn place(&mut self, i: usize, r: &finestre::Rect, flags: u32, max: bool) {
        let (sw, sh) = (self.fb.w as i32, self.fb.h as i32);
        let bit = |f: u32, g: u32| if flags & f != 0 { g } else { 0 };
        let mut f = bit(finestre::UF_NOFRAME, F_NOFRAME) | bit(finestre::UF_NOSIZE, F_FIXED) | bit(finestre::UF_NOACT, F_OVERRIDE | F_NOFRAME) | bit(finestre::UF_NOMAX, F_NOMAX) | bit(finestre::UF_NOMIN, F_NOMIN);
        if max {
            f |= ponte::F_MAX;
        }
        if f & (F_NOFRAME | F_OVERRIDE) == F_NOFRAME && r.x <= 0 && r.y <= 0 && r.x + r.w >= sw && r.y + r.h >= sh {
            f |= F_FULL;
        }
        // Mentre la si trascina, comanda il mouse.
        let moving = self.app_drag.map(|d| d.xid == self.windows[i].xid && d.edges == 0).unwrap_or(false);
        let w = &mut self.windows[i];
        w.flags = f;
        (w.cw, w.ch) = (r.w.max(1), r.h.max(1));
        if !moving {
            (w.x, w.y) = if w.frame() { (r.x - 1, r.y - TITLE) } else { (r.x, r.y) };
        }
    }

    fn window_messages(&mut self) {
        for (id, m) in finestre::take() {
            if let What::Bye = m {
                for i in 0..self.windows.len() {
                    if finestre::conn_of(self.windows[i].xid) == finestre::conn_of(id) {
                        self.forget(i);
                    }
                }
                continue;
            }
            if let What::Warp(x, y) = m {
                (self.mx, self.my) = (x.clamp(0, self.fb.w as i32 - 1), y.clamp(0, self.fb.h as i32 - 1));
                continue;
            }
            if let What::Create { r, flags, owner, title } = m {
                let i = self.new_app(id, 0, owner);
                self.windows[i].title = title;
                (self.windows[i].visible, self.windows[i].mapped) = (false, false);
                self.place(i, &r, flags, false);
                continue;
            }
            let Some(i) = self.app(id) else { continue };
            match m {
                What::Destroy => self.forget(i),
                What::Title(t) => self.windows[i].title = t,
                What::Buffer(s, ..) => {
                    if s.is_some() {
                        self.windows[i].surf = s;
                    }
                }
                What::Damage(r) => {
                    let (x, y) = self.windows[i].origin();
                    if self.windows[i].visible {
                        self.damage((x + r.x, y + r.y, x + r.x + r.w, y + r.y + r.h));
                    }
                }
                What::Move { r, flags, max } => self.place(i, &r, flags, max),
                What::Show(on, quiet) => {
                    self.windows[i].mapped = on;
                    self.windows[i].visible = on;
                    if on {
                        self.toast.1 = 0;
                        let top = self.top();
                        self.raise(i);
                        if let (true, Some(t), 0) = (quiet, top, self.windows[i].flags & F_OVERRIDE) {
                            // Mostrata senza darle la tastiera.
                            if t != i {
                                self.raise(t);
                            }
                        }
                    } else {
                        self.order.retain(|&j| j != i);
                        self.order.insert(0, i);
                    }
                }
                What::Cursor(c) => {
                    for w in self.windows.iter_mut().filter(|w| finestre::conn_of(w.xid) == finestre::conn_of(id)) {
                        w.cursor = c;
                    }
                    let (x, y) = self.cursor_at;
                    self.damage((x - 12, y - 12, x + 14, y + 20));
                }
                What::Raise(on) => {
                    if self.windows[i].mapped && (on || self.windows[i].flags & F_OVERRIDE != 0) {
                        self.windows[i].visible = true;
                        self.raise(i);
                    }
                }
                // Il programma conferma anche le riduzioni chieste da noi: una seconda risposta non deve ripartire.
                What::State(1) => {
                    if self.windows[i].visible {
                        self.minimize(i);
                    }
                }
                What::State(_) => {
                    if self.windows[i].mapped && !self.windows[i].visible {
                        self.windows[i].visible = true;
                        self.raise(i);
                    }
                }
                What::Grab(1) => self.cap = id,
                What::Grab(2) => {
                    self.cap = 0;
                    if self.buttons.0 {
                        self.start_drag(id, 0);
                    }
                }
                What::Grab(_) => {
                    if finestre::conn_of(self.cap) == finestre::conn_of(id) {
                        self.cap = 0;
                    }
                }
                What::Alpha(a) => self.windows[i].alpha = a,
                What::Create { .. } | What::Warp(..) | What::Bye => {}
            }
        }
    }

    /// Mouse per una finestra di /dev/finestra: posizione, tasti cambiati e rotella.
    fn window_mouse(&mut self, i: usize, old: (bool, bool, bool), wheel: i32) {
        let id = self.windows[i].xid;
        let (ox, oy) = self.windows[i].origin();
        let (x, y) = (self.mx - ox, self.my - oy);
        self.hover_window(id);
        finestre::send(id, finestre::E_MOTION, x, y, 0, 0, 0);
        let b = self.buttons;
        for (n, was, is) in [(1, old.0, b.0), (2, old.1, b.1), (3, old.2, b.2)] {
            if was != is {
                finestre::send(id, finestre::E_BUTTON, x, y, n, is as i32, 0);
            }
        }
        if wheel != 0 {
            finestre::send(id, finestre::E_WHEEL, x, y, 0, -120 * wheel, 0);
        }
    }

    fn hover_window(&mut self, id: u32) {
        if self.over != id {
            if self.over != 0 {
                finestre::send(self.over, finestre::E_MOTION, -9999, -9999, 0, 0, 0);
            }
            self.over = id;
        }
    }

    /// Il puntatore da disegnare: quello chiesto dal programma o le frecce sui bordi.
    fn cursor_shape(&self) -> u32 {
        let by_edges = |e: u8| match e {
            5 | 10 => 5,
            6 | 9 => 6,
            1 | 2 => 7,
            4 | 8 => 8,
            _ => 0,
        };
        if let Some(d) = self.app_drag {
            return by_edges(d.edges);
        }
        if let Some(i) = self.app(self.cap).or_else(|| self.app(self.over)) {
            return self.windows[i].cursor;
        }
        self.window_at(self.mx, self.my).map(|i| by_edges(self.edge_at(i))).unwrap_or(0)
    }

    fn forget(&mut self, i: usize) {
        let id = self.windows[i].xid;
        if self.cap == id {
            self.cap = 0;
        }
        if self.over == id {
            self.over = 0;
        }
        if self.app_drag.map(|d| d.xid == id).unwrap_or(false) {
            self.app_drag = None;
        }
        self.windows[i].surf = None;
        self.windows[i].xid = 0;
        self.windows[i].visible = false;
        self.order.retain(|&j| j != i);
    }

    fn start_drag(&mut self, xid: u32, edges: u8) {
        let Some(i) = self.app(xid) else { return };
        let w = &self.windows[i];
        if w.flags & F_FULL != 0 || finestre::mine(xid) && w.flags & ponte::F_MAX != 0 || edges != 0 && w.flags & F_FIXED != 0 {
            return;
        }
        let (x, y) = w.origin();
        self.app_drag = Some(AppDrag { xid, edges, mx: self.mx, my: self.my, x, y, w: w.cw, h: w.ch });
    }

    fn drag_app(&mut self, d: AppDrag) {
        let (dx, dy) = (self.mx - d.mx, self.my - d.my);
        if d.edges == 0 {
            let top = settings::bars().1 + self.app(d.xid).map(|i| if self.windows[i].frame() { TITLE } else { 0 }).unwrap_or(0);
            let (x, y) = (d.x + dx, (d.y + dy).max(top));
            if finestre::mine(d.xid) {
                if let Some(i) = self.app(d.xid) {
                    let w = &mut self.windows[i];
                    (w.x, w.y) = if w.frame() { (x - 1, y - TITLE) } else { (x, y) };
                    finestre::send(d.xid, finestre::E_CONFIG, x, y, w.cw, w.ch, 0);
                    DIRTY.store(true, Ordering::Release);
                }
                return;
            }
            ponte::send(Ev::Move(d.xid, x, y));
            return;
        }
        let (mut x, mut y, mut w, mut h) = (d.x, d.y, d.w, d.h);
        if d.edges & 2 != 0 {
            w += dx;
        }
        if d.edges & 8 != 0 {
            h += dy;
        }
        if d.edges & 1 != 0 {
            let k = dx.min(d.w - 80);
            x += k;
            w -= k;
        }
        if d.edges & 4 != 0 {
            let k = dy.min(d.h - 40);
            y += k;
            h -= k;
        }
        if finestre::mine(d.xid) {
            finestre::send(d.xid, finestre::E_CONFIG, x, y, w.max(80), h.max(40), 1);
            return;
        }
        ponte::send(Ev::Geometry(d.xid, x, y, w.max(80), h.max(40)));
    }

    /// Lato della cornice di un'applicazione sotto il puntatore (0 = nessuno).
    fn edge_at(&self, i: usize) -> u8 {
        let w = &self.windows[i];
        if !w.is_app() || !w.frame() || w.flags & (F_FIXED | ponte::F_MAX) != 0 {
            return 0;
        }
        let (r, b) = (w.x + w.w(), w.y + w.h());
        let corner = self.mx >= r - 14 && self.my >= b - 14;
        (if self.mx <= w.x + 2 { 1 } else { 0 }) | (if self.mx >= r - 4 || corner { 2 } else { 0 }) | (if self.my <= w.y + 2 { 4 } else { 0 }) | if self.my >= b - 4 || corner { 8 } else { 0 }
    }

    /// Tasto per l'applicazione in primo piano; false se in primo piano c'e' altro.
    fn scancode(&mut self, sc: u8) -> bool {
        if self.login.is_some() {
            self.keys.add(sc);
            return false;
        }
        let Some((code, press, repeat)) = self.keys.add(sc) else {
            return self.xfocus != 0;
        };
        let alt = self.keys.held(64);
        // Tasto Windows: menu Orbita. Alt+Tab: finestra successiva. Alt+F4: chiudi.
        if press && (code == 133 || code == 134) {
            self.toggle_orbita();
            return true;
        }
        // Stamp: cattura lo schermo; con Alt solo la finestra davanti.
        if code == 107 || code == 92 {
            if press && !repeat {
                self.jobs.shot = Some(alt);
            }
            return true;
        }
        if press && alt && code == 23 {
            if let Some(i) = self.order.iter().copied().find(|&i| self.windows[i].visible && self.windows[i].flags & F_OVERRIDE == 0) {
                self.raise(i);
                self.sync_focus();
                DIRTY.store(true, Ordering::Release);
            }
            return true;
        }
        if press && alt && code == 70 {
            if let Some(i) = self.top() {
                self.close(i);
            }
            return true;
        }
        if self.xfocus == 0 {
            if !press {
                ponte::send(Ev::Key(code, false));
            }
            return false;
        }
        if finestre::mine(self.xfocus) {
            finestre::send(self.xfocus, finestre::E_KEY, 0, 0, code as i32, press as i32, 0);
        } else if !repeat {
            ponte::send(Ev::Key(code, press));
        }
        true
    }

    fn close(&mut self, i: usize) {
        if self.windows[i].is_app() {
            let id = self.windows[i].xid;
            if finestre::mine(id) {
                finestre::send(id, finestre::E_CLOSE, 0, 0, 0, 0, 0);
            } else {
                ponte::send(Ev::Close(id));
            }
        } else if self.windows[i].kind == Kind::Dialog {
            self.dialog_cancel();
        } else if self.windows[i].kind != Kind::Login {
            self.windows[i].visible = false;
        }
        DIRTY.store(true, Ordering::Release);
    }

    fn minimize(&mut self, i: usize) {
        self.windows[i].visible = false;
        if self.windows[i].is_app() {
            let id = self.windows[i].xid;
            if finestre::mine(id) {
                finestre::send(id, finestre::E_STATE, 0, 0, 1, 0, 0);
            } else {
                ponte::send(Ev::Lower(id));
            }
            for w in self.windows.iter_mut().filter(|w| w.is_app() && w.xid != 0 && w.parent == id) {
                w.visible = false;
                if !finestre::mine(w.xid) {
                    ponte::send(Ev::Lower(w.xid));
                }
            }
        }
    }

    fn index_of(&self, k: Kind) -> usize {
        self.windows.iter().position(|w| w.kind == k).unwrap_or(0)
    }

    /// Porta davanti una finestra con tutta la sua famiglia (finestra principale e dialoghi).
    fn raise(&mut self, i: usize) {
        self.desk.focus = false;
        let mut top = i;
        for _ in 0..16 {
            let p = self.windows[top].parent;
            match self.app(p) {
                Some(k) if k != top && self.windows[k].visible => top = k,
                _ => break,
            }
        }
        self.raise_tree(top);
        if top != i {
            self.raise_tree(i);
        }
    }

    fn raise_tree(&mut self, i: usize) {
        self.order.retain(|&j| j != i);
        self.order.push(i);
        // Le finestre di dialogo seguono la loro finestra; i menu stanno sempre sopra.
        let id = self.windows[i].xid;
        if id != 0 {
            for k in self.order.clone() {
                if k != i && self.windows[k].xid != 0 && self.windows[k].parent == id && self.windows[k].flags & F_OVERRIDE == 0 {
                    self.windows[k].visible |= self.windows[i].visible && self.windows[k].mapped;
                    self.raise_tree(k);
                }
            }
        }
        let w = &self.windows;
        self.order.sort_by_key(|&k| match w[k].kind {
            Kind::Login => 4,
            Kind::Dialog => 3,
            Kind::Orbita | Kind::Net | Kind::Energy => 2,
            _ => (w[k].flags & F_OVERRIDE != 0) as u8,
        });
    }

    fn stale(&mut self, k: Kind) {
        let i = self.index_of(k);
        self.windows[i].stale = true;
    }

    fn ask(&mut self, what: AskKind, start: &str) {
        self.files.ask = Some(Ask { what, text: [String::from(start), String::new()], field: 0 });
    }

    fn ask_done(&mut self) {
        let Some(a) = self.files.ask.take() else { return };
        let t = String::from(a.text[0].trim());
        if t.is_empty() {
            return;
        }
        match a.what {
            AskKind::Find => {
                crate::cerca::start(&self.files.cwd, &t);
                self.files.message = (tf!("Cerco '{t}'…", "Searching for '{t}'…"), C_DIM());
            }
            AskKind::AddHost => {
                self.files.message = (tf!("Cerco {t}...", "Looking for {t}..."), C_DIM());
                crate::smb::add(&t);
            }
            AskKind::Login => {
                let host = String::from(self.files.cwd.trim_start_matches("/rete/").split('/').next().unwrap_or(""));
                let r = crate::smb::login(&host, &t, &a.text[1]).map(|_| tf!("Accesso riuscito come {t}", "Signed in as {t}"));
                self.files_refresh();
                self.files_msg(r);
            }
        }
    }

    fn files_key(&mut self, key: &DecodedKey) {
        let Some(a) = &mut self.files.ask else { return };
        let two = a.what == AskKind::Login;
        match key {
            DecodedKey::Unicode('\u{1b}') => self.files.ask = None,
            DecodedKey::Unicode('\t') => a.field = if two { 1 - a.field } else { 0 },
            DecodedKey::Unicode('\n' | '\r') => {
                if two && a.field == 0 {
                    a.field = 1;
                } else {
                    self.ask_done();
                }
            }
            DecodedKey::Unicode('\u{8}' | '\u{7f}') => {
                a.text[a.field].pop();
            }
            DecodedKey::Unicode(c) if !c.is_control() && a.text[a.field].chars().count() < 120 => a.text[a.field].push(*c),
            _ => {}
        }
        self.stale(Kind::Files);
    }

    fn files_rows(&self) -> usize {
        ((self.windows[self.index_of(Kind::Files)].ch - 76 - 28) / ROW_H).max(1) as usize
    }

    fn files_scroll(&mut self, by: i32) {
        let max = self.files.entries.len().saturating_sub(self.files_rows()) as i32;
        self.files.scroll = (self.files.scroll as i32 + by).clamp(0, max) as usize;
        self.stale(Kind::Files);
    }

    fn files_refresh(&mut self) {
        let cwd = self.files.cwd.clone();
        match vfs::with(|v| v.list(&cwd)) {
            // I nomi che cominciano con un punto sono di servizio.
            Ok(list) => self.files.entries = list.into_iter().filter(|e| !e.name.starts_with('.')).collect(),
            Err(e) => {
                self.files.entries.clear();
                if e == crate::smb::NEED_LOGIN {
                    self.ask(AskKind::Login, "");
                }
                self.files.message = if e == crate::smb::NEED_LOGIN { (String::from(t("Scrivi il nome e la password di un utente di quel computer.", "Type the name and password of a user of that computer.")), C_TEXT()) } else { (tf!("Impossibile aprire {}: {}", "Cannot open {}: {}", cwd, err(e)), C_ERR()) };
            }
        }
        self.files.selected = None;
        self.files.chosen.clear();
        self.files.anchor = None;
        self.files.drag = FDrag::None;
        self.files.searched = false;
        crate::cerca::cancel();
        let rows = self.files_rows();
        self.files.scroll = if cwd == self.files.shown { self.files.scroll.min(self.files.entries.len().saturating_sub(rows)) } else { 0 };
        self.files.shown = cwd;
        self.stale(Kind::Files);
    }

    fn files_msg(&mut self, r: Result<String, &'static str>) {
        self.files.message = match r {
            Ok(m) => (m, C_OK()),
            Err(e) => (tf!("Non riuscito: {}", "Failed: {}", err(&e)), C_ERR()),
        };
    }

    fn unique_name(&self, base: &str, ext: &str) -> String {
        for n in 1..1000 {
            let name = if n == 1 { format!("{base}{ext}") } else { format!("{base} {n}{ext}") };
            if !self.files.entries.iter().any(|e| e.name == name) {
                return name;
            }
        }
        String::from(base)
    }

    fn act(&mut self, a: Action) {
        let now = interrupts::uptime_ms();
        match a {
            Action::Nothing => {}
            Action::Accent(_) | Action::Wallpaper(_) | Action::Lettering(_) | Action::Theme(_) | Action::Language(_) | Action::MouseSpeed | Action::Clock | Action::Keyboard | Action::Daily => {
                {
                    let mut s = SETTINGS.lock();
                    match a {
                        Action::Accent(i) => s.accent = i,
                        Action::Wallpaper(i) => s.wallpaper = i,
                        Action::Lettering(i) => s.lettering = i,
                        Action::Theme(l) => settings::LIGHT.store(l, Ordering::Relaxed),
                        Action::MouseSpeed => s.mouse_speed = (s.mouse_speed + 1) % settings::SPEEDS.len(),
                        Action::Keyboard => {
                            s.keyboard = (s.keyboard + 1) % settings::KEYBOARDS.len();
                            ponte::send(Ev::Keyboard(s.keyboard as i32));
                        }
                        Action::Daily => s.daily = !s.daily,
                        Action::Language(en) => crate::lingua::ENGLISH.store(en, Ordering::Relaxed),
                        _ => s.real_clock = !s.real_clock,
                    }
                }
                match a {
                    Action::Wallpaper(sfondi::OWN) if SETTINGS.lock().picture.is_empty() => {
                        // Ancora nessuna immagine: si sceglie in Esplora.
                        SETTINGS.lock().wallpaper = 0;
                        self.go_to("/dati/Immagini");
                        self.files.message = (t("Seleziona un'immagine e premi Usa come sfondo.", "Select a picture and press Use as wallpaper.").into(), C_WARN());
                        self.show(Kind::Files);
                    }
                    Action::Wallpaper(_) | Action::Lettering(_) => self.jobs.wallpaper = true,
                    Action::Language(_) => {
                        for w in self.windows.iter_mut().filter(|w| !w.is_app()) {
                            w.title = orbita::title(w.kind);
                        }
                        if self.browser.current == HOME {
                            self.browser.pending = Some((String::from(HOME), false));
                        }
                        self.files.message.0.clear();
                    }
                    _ => {}
                }
                self.save_settings();
                self.windows.iter_mut().for_each(|w| w.stale = true);
            }
            Action::Open(k) => {
                let i = self.index_of(Kind::Orbita);
                self.windows[i].visible = false; // il fuoco lo sistema `show`
                self.show(k);
            }
            Action::Folder(p) => {
                self.go_to(p);
                self.show(Kind::Files);
            }
            Action::Page(p) => {
                self.browser.pending = Some((p.into(), true));
                self.show(Kind::Browser);
            }
            Action::NetBrowse => {
                self.close_net();
                self.go_to("/rete");
                self.show(Kind::Files);
            }
            Action::NetSettings => {
                self.close_net();
                self.panel_section(pannello::NETWORK);
                self.show(Kind::Panel);
            }
            Action::AirSearch => crate::schede::search(),
            Action::Blue(b) => self.blue(b),
            Action::AirJoin(i) => self.air_join(i),
            Action::AirForget(i) => self.air_forget(i),
            Action::HelloTry | Action::HelloInstall => {
                let i = self.index_of(Kind::Hello);
                self.windows[i].visible = false;
                if a == Action::HelloInstall {
                    self.setup_open();
                } else {
                    self.show(Kind::Trial);
                }
            }
            Action::OrbOpen(i) => {
                self.close_orbita();
                if self.windows.get(i).is_some_and(|w| w.visible || w.mapped) {
                    self.bring(i);
                }
            }
            Action::OrbShut(i) => {
                if i < self.windows.len() {
                    self.close(i);
                }
                self.stale(Kind::Orbita);
            }
            Action::OrbItem(i) => self.orbita_run(i),
            Action::OrbFavorite(i) => self.orbita_favorite(i),
            Action::OrbPlace(i) => self.orbita_place(i),
            Action::Upd(a) => crate::aggiorna::ask(a),
            Action::PowerOff | Action::Reboot if self.note_unsaved() => self.close_orbita(),
            Action::PowerOff => self.power = 1,
            Action::DiskAsk(on) => self.panel.confirm = on,
            Action::Setup(a) => self.setup_act(a),
            Action::Disks(a) => self.disks_act(a),
            Action::Devices(a) => self.devices_act(a),
            Action::Reboot => self.power = 2,
            Action::Admin => self.toggle_admin(),
            Action::Panel(p) => self.panel_act(p),
            Action::Shop(a) => self.shop_act(a),
            Action::DlgField(i) => self.dialog_focus(i),
            Action::DlgButton(i) => self.dialog_button(i),
            Action::LogUser(i) => self.login_select(i),
            Action::LogOk => self.login_go(),
            Action::FbKind(_) | Action::FbField(_) | Action::FbTech | Action::FbPreview | Action::FbSend | Action::FbSave => self.feedback_act(a),
            Action::Place(i) => self.go_to(PLACES[i as usize].2),
            Action::FilePick(cut) => {
                let (dir, l) = (self.files.cwd.clone(), self.chosen());
                if l.is_empty() {
                    self.files.message = (String::from(t("Seleziona prima un elemento.", "Select an item first.")), C_WARN());
                }
                self.pick(&dir, &l, cut);
            }
            Action::FilePaste => {
                let dir = self.files.cwd.clone();
                if !read_only(&dir) {
                    self.paste_files(&dir);
                }
            }
            Action::FileOpen => {
                if let Some(i) = self.files.selected {
                    self.open_entry(i);
                }
            }
            Action::FileAll => self.choose_all(),
            Action::FileRefresh => {
                self.files_refresh();
                self.files.message = (String::new(), C_DIM());
            }
            Action::FileTerminal => {
                let dir = self.files.cwd.clone();
                self.terminal_at(&dir);
            }
            Action::FileInfo => {
                let (dir, l) = (self.files.cwd.clone(), self.chosen());
                self.info(&dir, &l);
            }
            Action::FileZip => {
                let (dir, l) = (self.files.cwd.clone(), self.chosen());
                self.zip_files(&dir, &l);
            }
            Action::FileLink => self.link_chosen(),
            Action::Desk(a) => self.desk_act(a),
            Action::Progress(a) => return self.inst_act(a),
            Action::OrbLink(n) => self.link_program(n),
            Action::TermCopy => {
                self.term_copy();
            }
            Action::TermAll => {
                term(|c| c.select_all());
            }
            Action::TextPaste => crate::shell::PASTE.store(true, Ordering::Release),
            Action::BrCopy => crate::ospite::copy(&self.browser.current),
            Action::FileStop => {
                crate::copia::cancel();
                self.files_refresh();
                self.files.message = (String::from(t("Copia interrotta.", "Copy stopped.")), C_WARN());
            }
            Action::Eject => {
                if let Some(d) = outside(&self.files.cwd) {
                    self.files.preview = None;
                    self.files.message = match crate::esterni::eject(&d.name) {
                        Ok(()) => (tf!("Ora puoi staccare {}.", "You can now unplug {}.", d.name), C_OK()),
                        Err(e) => (String::from(crate::lingua::err(e)), C_ERR()),
                    };
                    let m = self.files.message.clone();
                    self.go_to(if crate::esterni::any() { "/esterni" } else { "/dati" });
                    self.files.message = m;
                }
            }
            Action::FileFind => self.ask(AskKind::Find, ""),
            Action::FileShare => {
                if !crate::utenti::current().admin {
                    self.files.message = (t("Serve un amministratore.", "An administrator is needed.").into(), C_WARN());
                } else if let Some(e) = self.files.selected.and_then(|i| self.files.entries.get(i)) {
                    let mut d = dialogo::Dialog::new(dialogo::What::Share(vfs::join(&self.files.cwd, &e.name)), t("Condividi una cartella", "Share a folder"), t("Gli altri computer della rete la vedranno con questo nome. All'inizio può entrare solo il tuo utente.", "Other computers on the network will see it with this name. At first only your user can open it."));
                    d.field(t("Nome della condivisione", "Share name"), &e.name, false);
                    d.buttons = alloc::vec![t("Condividi", "Share").into(), t("Annulla", "Cancel").into()];
                    self.dialog_open(d);
                }
            }
            Action::FilePrint => {
                if let Some(e) = self.files.selected.and_then(|i| self.files.entries.get(i)) {
                    self.files.message = (tf!("Mando '{}' alla stampante…", "Sending '{}' to the printer…", e.name), C_DIM());
                    crate::servizi::push(crate::servizi::Job::Print(crate::stampa::What::File(vfs::join(&self.files.cwd, &e.name))));
                }
            }
            Action::Calc(i) => self.calc_button(i),
            Action::Scan(a) => self.scan_act(a),
            Action::Camera(a) => self.camera_act(a),
            Action::Report(a) => self.report_act(a),
            Action::Assistant(a) => self.assistant_act(a),
            Action::Energy(a) => self.energy_act(a),
            Action::Cal(a) => self.cal_act(a),
            Action::Note(a) => return self.note_act(a),
            // Dai risultati di una ricerca si torna alla cartella.
            Action::Up if self.files.searched => {
                self.files.message = (String::new(), C_DIM());
                self.files_refresh();
            }
            Action::Up => {
                self.files.preview = None;
                let p = vfs::parent(&self.files.cwd);
                self.files.ask = None;
                self.files.cwd = p;
                self.files.message = (String::new(), C_DIM());
                self.files_refresh();
            }
            Action::ClosePreview => self.files.preview = None,
            Action::NetSearch => {
                self.files.message = (String::from(t("Cerco i computer della rete...", "Looking for computers on the network...")), C_DIM());
                crate::smb::search();
            }
            Action::NetAdd => self.ask(AskKind::AddHost, ""),
            Action::NetLogin => self.ask(AskKind::Login, ""),
            Action::Rename => match self.files.selected.and_then(|i| self.files.entries.get(i)).map(|e| e.name.clone()) {
                Some(n) => {
                    let p = vfs::join(&self.files.cwd, &n);
                    self.ask_name(&p);
                }
                None => self.files.message = (String::from(t("Seleziona prima un elemento.", "Select an item first.")), C_WARN()),
            },
            Action::AskField(i) => {
                if let Some(a) = &mut self.files.ask {
                    a.field = i;
                }
            }
            Action::AskOk => self.ask_done(),
            Action::AskCancel => self.files.ask = None,
            Action::BrBack => {
                if let Some(u) = self.browser.history.pop() {
                    self.browser.pending = Some((u, false));
                }
            }
            Action::BrReload => {
                let u = self.browser.current.clone();
                self.browser.pending = Some((u, false));
            }
            Action::BrHome => self.browser.pending = Some((String::from(HOME), true)),
            Action::BrAddress => {
                self.browser.focus = Some(Focus::Address);
                self.browser.address.clear();
            }
            Action::BrLink(i) => {
                if let Some(u) = self.browser.page.as_ref().and_then(|p| p.links.get(i)).cloned() {
                    if let Some(id) = u.strip_prefix('#') {
                        if let Some(l) = self.browser.page.as_ref().and_then(|p| p.anchors.iter().find(|a| a.0 == id)).map(|a| a.1) {
                            self.browser.scroll = 0;
                            self.browser_scroll(l as i32);
                        }
                        return;
                    }
                    self.browser.status = (tf!("Apro {u}", "Opening {u}"), C_DIM());
                    self.browser.pending = Some((u, true));
                }
            }
            Action::BrField(f) => self.browser.focus = Some(Focus::Field(f)),
            Action::BrSubmit(f) => {
                if let Some(u) = self.browser.page.as_ref().and_then(|p| p.forms.get(f)).map(|f| f.submit_url()) {
                    self.browser.pending = Some((u, true));
                }
            }
            Action::BrUp => self.browser_scroll(-10),
            Action::BrDown => self.browser_scroll(10),
            Action::NewFolder => {
                let name = self.unique_name(t("Nuova cartella", "New folder"), "");
                let path = vfs::join(&self.files.cwd, &name);
                let r = vfs::with(|v| v.mkdir(&path)).map(|_| tf!("Creata '{name}'", "Created '{name}'"));
                self.files_refresh();
                self.files_msg(r);
            }
            Action::NewFile => {
                let name = self.unique_name(t("Nota", "Note"), ".txt");
                let path = vfs::join(&self.files.cwd, &name);
                let t = crate::time::now_local();
                let text = tf!("Nota creata il {:02}/{:02}/{} alle {:02}:{:02} con Universal OS.\n", "Note created on {:02}/{:02}/{} at {:02}:{:02} with Universal OS.\n", t.day, t.month, t.year, t.hour, t.minute);
                let r = vfs::with(|v| v.write(&path, text.as_bytes())).map(|_| tf!("Creato '{name}'", "Created '{name}'"));
                self.files_refresh();
                self.files_msg(r);
            }
            Action::Delete => {
                let (dir, l) = (self.files.cwd.clone(), self.chosen());
                self.trash_files(&dir, &l);
            }
            Action::Untrash => {
                let l = self.chosen();
                let mut last = String::new();
                let r = l.iter().try_for_each(|n| vfs::with(|v| v.untrash(n)).map(|p| last = vfs::parent(&p)));
                self.files_refresh();
                match l.len() {
                    0 => self.files.message = (String::from(t("Seleziona prima un elemento.", "Select an item first.")), C_WARN()),
                    1 => self.files_msg(r.map(|_| tf!("Rimesso in {}", "Put back in {}", last))),
                    n => self.files_msg(r.map(|_| tf!("Ripristinati {} elementi", "{} items restored", n))),
                }
            }
            Action::EmptyTrash => {
                let r = vfs::with(|v| v.list(vfs::TRASH)?.iter().try_for_each(|e| v.remove(&vfs::join(vfs::TRASH, &e.name))));
                self.files_refresh();
                self.files_msg(r.map(|_| t("Cestino svuotato", "Trash emptied").into()));
            }
            Action::SetWallpaper => {
                if let Some(e) = self.files.selected.and_then(|i| self.files.entries.get(i)) {
                    let mut s = SETTINGS.lock();
                    (s.picture, s.wallpaper) = (vfs::join(&self.files.cwd, &e.name), sfondi::OWN);
                    drop(s);
                    self.jobs.wallpaper = true;
                    let r = settings::save().map(|_| t("Sfondo cambiato", "Wallpaper changed").into());
                    self.files_msg(r);
                    self.stale(Kind::Custom);
                }
            }
            Action::Private => {
                if let Some(e) = self.files.selected.and_then(|i| self.files.entries.get(i)) {
                    let name = e.name.clone();
                    let private = e.perm.as_ref().map(|p| &p[4..] == "------").unwrap_or(false);
                    let perm = match (e.is_dir, private) {
                        (true, true) => 0o755,
                        (true, false) => 0o700,
                        (false, true) => 0o644,
                        (false, false) => 0o600,
                    };
                    let path = vfs::join(&self.files.cwd, &name);
                    let r = vfs::with(|v| v.chmod(&path, perm))
                        .map(|_| if private { tf!("'{name}' ora è leggibile da tutti", "'{name}' can now be read by everyone") } else { tf!("'{name}' ora è privato", "'{name}' is now private") });
                    let sel = self.files.selected;
                    self.files_refresh();
                    self.files.selected = sel;
                    self.files.chosen = sel.into_iter().collect();
                    self.files_msg(r);
                } else {
                    self.files.message = (String::from(t("Seleziona prima un elemento.", "Select an item first.")), C_WARN());
                }
            }
            Action::Row(i) => {
                let double = self.files.last_click.0 == i && now - self.files.last_click.1 < 500;
                self.files.last_click = (i, now);
                if self.keys.held(37) || self.keys.held(105) || self.keys.held(50) || self.keys.held(62) {
                    return self.choose(i);
                }
                // Un clic su una voce gia' scelta serve anche a trascinarle tutte.
                if !self.files.chosen.contains(&i) {
                    self.choose(i);
                }
                self.files.selected = Some(i);
                if double {
                    self.files.last_click.1 = 0;
                    self.open_entry(i);
                } else {
                    self.files_grab(i);
                }
            }
        }
        self.stale(Kind::Files);
        self.stale(Kind::Panel);
        self.stale(Kind::Browser);
    }

    /// Doppio clic su una voce di Esplora.
    fn open_entry(&mut self, i: usize) {
        if let Some(e) = self.files.entries.get(i).cloned() {
            self.open_file(&vfs::join(&self.files.cwd, &e.name), &e, false);
        }
    }

    /// Apre un file o una cartella. Dalla scrivania (`desk`) gli avvisi vanno nella barra in alto.
    fn open_file(&mut self, path: &str, e: &vfs::VEntry, desk: bool) {
        let lower = e.name.to_ascii_lowercase();
        let say = |g: &mut Gui, m: String, c: u32| {
            if desk {
                g.toast = (m, interrupts::uptime_ms() + 8000);
            } else {
                g.files.message = (m, c);
            }
        };
        if e.is_dir {
            self.go_to(path);
            if desk {
                self.show(Kind::Files);
            }
        } else if e.name.ends_with(scrivania::LINK) {
            let lost = || tf!("Il collegamento '{}' non trova più quello che apriva.", "The shortcut '{}' can no longer find what it opened.", scrivania::plain(&e.name));
            match scrivania::target(path) {
                Some((true, to)) => match vfs::with(|v| v.entry(&to)) {
                    // Un collegamento che apre un altro collegamento potrebbe girare in tondo.
                    Ok(x) if !x.name.ends_with(scrivania::LINK) => self.open_file(&to, &x, desk),
                    _ => say(self, lost(), C_WARN()),
                },
                Some((false, k)) => match self.orbita.all.iter().find(|i| orbita::key(i) == k).cloned() {
                    Some(i) => self.run_item(i.run, &i.name),
                    None => say(self, lost(), C_WARN()),
                },
                None => say(self, lost(), C_WARN()),
            }
        } else if lower.ends_with(".html") || lower.ends_with(".htm") || pic::is_image(&lower) {
            self.browser.pending = Some((format!("file:{path}"), true));
            self.show(Kind::Browser);
        } else if launch::opens(&lower) {
            self.open(&e.name, alloc::vec![String::from("osu-apri"), path.into()]);
        } else if text_like(&lower) && e.size <= blocco::MAX {
            self.note_open(path);
        } else if e.size > 32 << 20 {
            say(self, tf!("'{}' è grande ({}) e di un tipo che non so aprire.", "'{}' is large ({}) and of a type I cannot open.", e.name, human(e.size)), C_WARN());
        } else {
            match vfs::with(|v| v.read(path)) {
                // Programmi Linux e Mac: spesso non hanno estensione.
                Ok(data) if [&b"\x7fELF"[..], b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"].iter().any(|m| data.starts_with(m)) && launch::apps_version().is_some() => {
                    self.open(&e.name, alloc::vec![String::from("osu-apri"), path.into()]);
                }
                Ok(data) => {
                    // Un testo senza estensione conosciuta.
                    if data.len() as u64 <= blocco::MAX && !data.is_empty() && !data.contains(&0) && core::str::from_utf8(&data).is_ok() {
                        return self.note_open(path);
                    }
                    let lines: Vec<String> = if data.iter().take(4096).any(|&b| b == 0) {
                        alloc::vec![tf!("File binario di {}.", "Binary file, {}.", human(data.len() as u64))]
                    } else {
                        String::from_utf8_lossy(&data[..data.len().min(8192)]).lines().take(40).map(|l| l.chars().take(90).collect()).collect()
                    };
                    if desk {
                        self.go_to(&vfs::parent(path));
                        self.show(Kind::Files);
                    }
                    self.files.preview = Some((e.name.clone(), lines));
                }
                Err(x) => say(self, tf!("Impossibile aprire '{}': {}", "Cannot open '{}': {}", e.name, err(x)), C_ERR()),
            }
        }
    }

    /// Porta Esplora in una cartella.
    fn go_to(&mut self, path: &str) {
        // La prima volta i computer della rete si cercano da soli.
        if path == "/rete" && vfs::with(|v| v.list("/rete")).is_ok_and(|l| l.is_empty()) {
            crate::smb::search();
        }
        self.files.cwd = path.into();
        self.files.ask = None;
        self.files.preview = None;
        self.files.message = (String::new(), C_DIM());
        self.files_refresh();
    }

    fn browser_scroll(&mut self, d: i32) {
        let i = self.index_of(Kind::Browser);
        let rows = browser_rows(&self.windows[i].content);
        let total = self.browser.page.as_ref().map(|p| p.lines.len()).unwrap_or(0);
        let max = total.saturating_sub(rows.saturating_sub(2));
        self.browser.scroll = (self.browser.scroll as i32 + d).clamp(0, max as i32) as usize;
        self.windows[i].stale = true;
    }

    fn browser_key(&mut self, key: &DecodedKey) {
        let b = &mut self.browser;
        match b.focus {
            Some(focus) => {
                let text: Option<&mut String> = match focus {
                    Focus::Address => Some(&mut b.address),
                    Focus::Field(f) => b.page.as_mut().and_then(|p| p.forms.get_mut(f)).map(|f| &mut f.value),
                };
                let Some(text) = text else {
                    b.focus = None;
                    return;
                };
                match key {
                    DecodedKey::Unicode('\n') | DecodedKey::RawKey(KeyCode::Return) => {
                        let url = match focus {
                            Focus::Address => text.clone(),
                            Focus::Field(f) => b.page.as_ref().map(|p| p.forms[f].submit_url()).unwrap_or_default(),
                        };
                        b.focus = None;
                        if !url.trim().is_empty() {
                            b.pending = Some((url, true));
                        }
                    }
                    DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) => {
                        text.pop();
                    }
                    DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => {
                        if focus == Focus::Address {
                            b.address = b.current.clone();
                        }
                        b.focus = None;
                    }
                    DecodedKey::Unicode(c) if !c.is_control() && text.len() < 300 => text.push(*c),
                    _ => {}
                }
            }
            None => match key {
                DecodedKey::RawKey(KeyCode::ArrowDown) => self.browser_scroll(3),
                DecodedKey::RawKey(KeyCode::ArrowUp) => self.browser_scroll(-3),
                DecodedKey::RawKey(KeyCode::PageDown) | DecodedKey::Unicode(' ') => self.browser_scroll(25),
                DecodedKey::RawKey(KeyCode::PageUp) => self.browser_scroll(-25),
                DecodedKey::RawKey(KeyCode::Home) => self.browser_scroll(-1_000_000),
                DecodedKey::RawKey(KeyCode::End) => self.browser_scroll(1_000_000),
                DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) => self.act(Action::BrBack),
                DecodedKey::Unicode(c) if !c.is_control() => {
                    b.focus = Some(Focus::Address);
                    b.address = String::from(*c);
                }
                _ => {}
            },
        }
        self.stale(Kind::Browser);
    }

    fn handle_mouse(&mut self, ev: mouse::Event) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let k = settings::SPEEDS[SETTINGS.lock().mouse_speed].2;
        if let Some((x, y)) = ev.at {
            // Al punto piu' vicino: chi manda la posizione arrotonda per difetto o per eccesso.
            (self.mx, self.my) = (((x as i32 * w + 0x8000) >> 16).min(w - 1), ((y as i32 * h + 0x8000) >> 16).min(h - 1));
        } else {
            // Il resto della divisione si tiene per il prossimo movimento: anche un punto conta.
            let (x, y) = (self.rest.0 + ev.dx * k, self.rest.1 + ev.dy * k);
            self.rest = (x % 2, y % 2);
            self.mx = (self.mx + x / 2).clamp(0, w - 1);
            self.my = (self.my + y / 2).clamp(0, h - 1);
        }
        let old = self.buttons;
        self.buttons = (ev.left, ev.middle, ev.right);
        let pressed = ev.left && !old.0;
        let released = !ev.left && old.0;
        let right = ev.right && !old.2;
        if self.login.is_none() && self.menu.is_some() && !self.menu_mouse(pressed || right || ev.middle && !old.1) {
            return;
        }
        if self.desk.busy() {
            return self.desk_move(ev.left);
        }
        if self.files.drag != FDrag::None {
            return self.files_move(ev.left);
        }
        if self.term_drag {
            self.term_drag = ev.left;
            let (cx, cy) = self.windows[self.index_of(Kind::Terminal)].origin();
            let (x, y) = (self.mx - cx, self.my - cy);
            term(|c| c.select(x, y, false));
            DIRTY.store(true, Ordering::Release);
            return;
        }
        let hover = self.on_orb();
        let ia_hover = self.on_ia();
        if (hover, ia_hover) != (self.hover, self.ia_hover) {
            (self.hover, self.ia_hover) = (hover, ia_hover);
            DIRTY.store(true, Ordering::Release);
        }

        if self.cap != 0 && self.app_drag.is_none() {
            // Un programma Windows ha catturato il mouse (menu aperto, trascinamento...).
            let Some(i) = self.app(self.cap) else {
                self.cap = 0;
                return;
            };
            let press = pressed || ev.middle && !old.1 || ev.right && !old.2;
            let same = self.window_at(self.mx, self.my).map(|j| finestre::conn_of(self.windows[j].xid) == finestre::conn_of(self.cap)).unwrap_or(false);
            self.window_mouse(i, old, ev.wheel);
            if !press || same || old != (false, false, false) {
                return;
            }
            // Clic fuori da tutte le sue finestre: la cattura finisce e il clic vale per chi sta sotto.
            self.cap = 0;
        }
        // Un'applicazione tiene il mouse finche' non si rilasciano i tasti.
        if self.app_grab {
            ponte::send(Ev::Motion(self.mx, self.my));
            self.app_buttons(old, ev.wheel);
            if self.buttons == (false, false, false) {
                self.app_grab = false;
            }
            return;
        }
        if let Some(d) = self.app_drag {
            self.drag_app(d);
            if released {
                self.app_drag = None;
            }
            return;
        }
        if let Some((i, ox, oy)) = self.drag {
            let win = &mut self.windows[i];
            win.x = (self.mx - ox).clamp(-win.w() + 60, w - 60);
            let (_, top, bottom) = settings::bars();
            win.y = (self.my - oy).clamp(top, h - bottom - TITLE);
            DIRTY.store(true, Ordering::Release);
        }
        if self.note.selecting {
            // Il testo si seleziona finche' il tasto resta giu'.
            if ev.left {
                self.note_mouse(false);
                DIRTY.store(true, Ordering::Release);
            } else {
                self.note.selecting = false;
            }
            return;
        }
        if released {
            self.drag = None;
        }

        let bars = !self.fullscreen() && (self.my < TOPBAR || self.hover || self.ia_hover);
        let over = if bars && self.window_at(self.mx, self.my).map(|i| self.windows[i].flags & F_OVERRIDE == 0).unwrap_or(true) { None } else { self.window_at(self.mx, self.my) };
        let inside = over.filter(|&i| {
            let win = &self.windows[i];
            let (cx, cy) = win.origin();
            win.is_app() && self.mx >= cx && self.my >= cy && self.mx < cx + win.cw && self.my < cy + win.ch
        });
        if pressed && over != Some(self.index_of(Kind::Orbita)) && !self.hover {
            self.close_orbita();
        }
        if pressed && over != Some(self.index_of(Kind::Net)) && !(self.my < TOPBAR && self.on_net()) {
            self.close_net();
        }
        if pressed && over != Some(self.index_of(Kind::Energy)) && !self.on_energy() {
            self.close_energy();
        }
        if let Some(i) = inside.filter(|&i| finestre::mine(self.windows[i].xid)) {
            if pressed || ev.middle && !old.1 || ev.right && !old.2 {
                self.dismiss();
                if self.windows[i].flags & F_OVERRIDE == 0 {
                    self.raise(i);
                    self.sync_focus();
                }
                DIRTY.store(true, Ordering::Release);
            }
            self.window_mouse(i, old, ev.wheel);
            return;
        }
        self.hover_window(0);
        if let Some(i) = inside {
            ponte::send(Ev::Motion(self.mx, self.my));
            self.parked = false;
            let any = self.buttons != old && (pressed || ev.middle && !old.1 || ev.right && !old.2);
            if any {
                if self.windows[i].flags & F_OVERRIDE == 0 {
                    self.raise(i);
                    self.sync_focus();
                    DIRTY.store(true, Ordering::Release);
                }
                self.app_grab = true;
            }
            self.app_buttons(old, ev.wheel);
            return;
        }
        if !self.parked {
            self.parked = true;
            ponte::send(Ev::Motion(0, 0));
        }
        if ev.wheel != 0 {
            let i = self.index_of(Kind::Browser);
            if over == Some(i) {
                self.browser_scroll(ev.wheel * 3);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Files)) {
                self.files_scroll(ev.wheel * 3);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Shop)) {
                self.shop_scroll(ev.wheel);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Panel)) {
                self.panel_scroll(ev.wheel);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Notes)) {
                self.note_scroll(ev.wheel * 3);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Devices)) {
                self.devices_scroll(ev.wheel);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Assistant)) {
                self.assistant_scroll(ev.wheel * 54);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Feedback)) {
                self.feedback_scroll(-ev.wheel * 3);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Calendar)) {
                self.cal_scroll(ev.wheel);
                DIRTY.store(true, Ordering::Release);
            } else if over == Some(self.index_of(Kind::Orbita)) {
                self.orbita_scroll(ev.wheel * 2);
                DIRTY.store(true, Ordering::Release);
            }
        }
        if right && !bars {
            DIRTY.store(true, Ordering::Release);
            match over {
                None => self.desk_menu(),
                Some(i) if !self.windows[i].is_app() => self.right_click(i),
                _ => {}
            }
            return;
        }
        if !pressed {
            return;
        }
        DIRTY.store(true, Ordering::Release);
        if bars {
            // Un clic fuori chiude i menu aperti delle applicazioni.
            self.dismiss();
            if self.my < TOPBAR && self.on_net() {
                return self.toggle_net();
            }
            if self.on_energy() {
                return self.toggle_energy();
            }
            if self.my < TOPBAR && (self.sound_at..self.sound_at + 30).contains(&self.mx) {
                self.panel_section(pannello::SOUND);
                return self.show(Kind::Panel);
            }
            if self.my < TOPBAR && (self.lang_at..self.lang_at + 30).contains(&self.mx) {
                return self.act(Action::Language(!crate::lingua::en()));
            }
            if self.my < TOPBAR && self.mx >= self.clock_at {
                return self.show(Kind::Calendar);
            }
            if self.hover {
                self.toggle_orbita();
            } else if self.ia_hover {
                self.assistant_toggle();
            }
            return;
        }
        let Some(i) = over else {
            self.dismiss();
            return self.desk_press();
        };
        let win = &self.windows[i];
        let near = |(cx, cy): (i32, i32)| (self.mx - cx).pow(2) + (self.my - cy).pow(2) <= 81;
        let (wx, wy, xid, app) = (win.x, win.y, win.xid, win.is_app());
        let (c, m, r) = (near(win.close_center()), app && win.flags & F_NOMIN == 0 && near(win.min_center()), app && win.flags & (F_NOMAX | F_FIXED) == 0 && near(win.max_center()));
        self.dismiss();
        self.raise(i);
        self.sync_focus();
        let now = interrupts::uptime_ms();
        let edge = self.edge_at(i);
        if c {
            self.close(i);
        } else if m {
            self.minimize(i);
            self.sync_focus();
        } else if r {
            self.toggle_max(i);
        } else if edge != 0 {
            self.start_drag(xid, edge);
        } else if self.windows[i].frame() && self.my < wy + TITLE {
            if app {
                if self.title_click.0 == i && now - self.title_click.1 < 400 {
                    self.toggle_max(i);
                    self.title_click = (usize::MAX, 0);
                } else {
                    self.title_click = (i, now);
                    self.start_drag(xid, 0);
                }
            } else {
                self.drag = Some((i, self.mx - wx, self.my - wy));
            }
        } else {
            let (cx, cy) = self.windows[i].origin();
            let (lx, ly) = (self.mx - cx, self.my - cy);
            let hit = self.windows[i].hits.iter().rev().find(|h| lx >= h.x && lx < h.x + h.w && ly >= h.y && ly < h.y + h.h).map(|h| h.a);
            if let Some(a) = hit {
                self.act(a);
            } else if self.windows[i].kind == Kind::Files && lx > 150 && ly > 76 {
                self.files_empty();
            } else if self.windows[i].kind == Kind::Terminal {
                self.term_drag = true;
                term(|c| c.select(lx, ly, true));
            }
        }
    }

    fn toggle_max(&mut self, i: usize) {
        let w = &self.windows[i];
        if !finestre::mine(w.xid) {
            ponte::send(Ev::ToggleMax(w.xid));
        } else if w.flags & (F_NOMAX | F_FIXED) == 0 {
            finestre::send(w.xid, finestre::E_STATE, 0, 0, if w.flags & ponte::F_MAX != 0 { 0 } else { 2 }, 0, 0);
        }
    }

    fn on_net(&self) -> bool {
        (self.net_at.0 - 34..self.net_at.0 + self.net_at.1 + 8).contains(&self.mx)
    }

    /// Se un'applicazione ha un menu aperto, un clic altrove deve chiuderlo.
    fn dismiss(&mut self) {
        if self.windows.iter().any(|w| w.xid != 0 && !finestre::mine(w.xid) && w.visible && w.flags & F_OVERRIDE != 0) {
            for (x, y, p) in [(1, 1, true), (1, 1, false)] {
                ponte::send(Ev::Motion(x, y));
                ponte::send(Ev::Button(1, p));
            }
        }
    }

    fn app_buttons(&self, old: (bool, bool, bool), wheel: i32) {
        let b = self.buttons;
        for (n, was, is) in [(1, old.0, b.0), (2, old.1, b.1), (3, old.2, b.2)] {
            if was != is {
                ponte::send(Ev::Button(n, is));
            }
        }
        for _ in 0..wheel.abs() {
            let n = if wheel > 0 { 5 } else { 4 };
            ponte::send(Ev::Button(n, true));
            ponte::send(Ev::Button(n, false));
        }
    }

    fn redraw_stale(&mut self) {
        for i in 0..self.windows.len() {
            if !self.windows[i].stale || !self.windows[i].visible {
                continue;
            }
            self.windows[i].stale = false;
            let mut hits = core::mem::take(&mut self.windows[i].hits);
            if matches!(self.windows[i].kind, Kind::Panel | Kind::Net) {
                self.panel.air = crate::schede::wifi();
            }
            match self.windows[i].kind {
                Kind::Panel => pannello::draw(&mut self.windows[i].content, &mut hits, &self.panel),
                Kind::Files => draw_files(&mut self.windows[i].content, &mut hits, &self.files),
                Kind::Processes => draw_processes(&mut self.windows[i].content),
                Kind::Orbita => {
                    let open: Vec<_> = self.open_windows().into_iter().map(|i| (i, self.windows[i].title.clone())).collect();
                    orbita::draw(&mut self.windows[i].content, &mut hits, &self.orbita, &open)
                }
                Kind::Net => tendine::draw_net(&mut self.windows[i].content, &mut hits, self.panel.radio(), self.panel.air.as_ref()),
                Kind::Hello => tendine::draw_hello(&mut self.windows[i].content, &mut hits),
                Kind::Setup => installa::draw(&mut self.windows[i].content, &mut hits, &self.setup),
                Kind::Disks => dischi::draw(&mut self.windows[i].content, &mut hits, &self.disks),
                Kind::Devices => periferiche::draw(&mut self.windows[i].content, &mut hits, &self.devices),
                Kind::Custom => personalizza::draw(&mut self.windows[i].content, &mut hits, &self.thumbs),
                Kind::Update => aggiorna::draw(&mut self.windows[i].content, &mut hits),
                Kind::Browser => draw_browser(&mut self.windows[i].content, &mut hits, &self.browser),
                Kind::Shop => negozio::draw(&mut self.windows[i].content, &mut hits, &self.shop),
                Kind::Feedback => dialogo::draw_feedback(&mut self.windows[i].content, &mut hits, &self.feed),
                Kind::Dialog => dialogo::draw(&mut self.windows[i].content, &mut hits, self.dialog.as_ref()),
                Kind::Login => dialogo::draw_login(&mut self.windows[i].content, &mut hits, &self.wallpaper, self.login.as_ref(), self.session),
                Kind::Calc => calcola::draw(&mut self.windows[i].content, &mut hits, &self.calc),
                Kind::Calendar => agenda::draw(&mut self.windows[i].content, &mut hits, &self.agenda),
                Kind::Energy => energia::draw(&mut self.windows[i].content, &mut hits),
                Kind::Camera => fotocamera::draw(&mut self.windows[i].content, &mut hits, &self.camera),
                Kind::Scan => scanner::draw(&mut self.windows[i].content, &mut hits, &self.scan),
                Kind::Assistant => assistente::draw(&mut self.windows[i].content, &mut hits, &mut self.assistant),
                Kind::Trial => resoconto::draw(&mut self.windows[i].content, &mut hits, &self.trial),
                Kind::Install => progresso::draw(&mut self.windows[i].content, &mut hits, &self.inst, self.inst_shown),
                Kind::Notes => blocco::draw(&mut self.windows[i].content, &mut hits, &self.note),
                Kind::Terminal | Kind::App => {}
            }
            self.windows[i].hits = hits;
        }
    }

    fn draw_window(back: &mut Canvas, win: &Window, focused: bool) {
        let (x, y, w, h) = (win.x, win.y, win.w(), win.h());
        if win.frame() {
            back.shadow(x, y + 5, w, h, if focused { 18 } else { 11 }, if settings::light() { 60 } else { 110 });
            back.round_rect(x, y, w, h, 8, C_BORDER());
            let tc = if focused { C_TITLE_ON() } else { C_TITLE_OFF() };
            back.round_rect(x + 1, y + 1, w - 2, TITLE, 7, tc);
            back.fill(x + 1, y + TITLE - 6, w - 2, 6, tc);
            if focused {
                back.fill(x + 12, y + TITLE - 2, 28, 2, settings::accent());
            }
            let title = gfx::fit(Font::Ui, &win.title, (w - if win.is_app() { 170 } else { 90 }).max(20));
            back.text(x + (w - text_width(&title)) / 2, y + (TITLE - FONT_H as i32) / 2, &title, if focused { C_TEXT() } else { C_DIM() });
            let mut dot = |(cx, cy): (i32, i32), col: u32| back.circle(cx * 4, cy * 4, 25, 0, if focused { col } else { C_BORDER() });
            dot(win.close_center(), C_CLOSE());
            if win.is_app() {
                if win.flags & F_NOMIN == 0 {
                    dot(win.min_center(), C_WARN());
                }
                if win.flags & (F_FIXED | F_NOMAX) == 0 {
                    dot(win.max_center(), C_OK());
                }
            }
        }
        let (cx, cy) = win.origin();
        if matches!(win.kind, Kind::Orbita | Kind::Net | Kind::Energy | Kind::Hello) {
            back.shadow(x, y + 6, w, h, 20, if settings::light() { 70 } else { 130 });
            back.round_rect(x - 1, y - 1, w + 2, h + 2, 14, C_BORDER());
            back.blit_round(&win.content, x, y, 13);
            return;
        }
        if !win.is_app() {
            back.blit(&win.content, cx, cy);
            if win.kind == Kind::Terminal {
                term(|c| c.selected(|x, y, w, h| back.fill_alpha(cx + x, cy + y, w, h, settings::accent(), 90)));
            }
            return;
        }
        if finestre::mine(win.xid) {
            let Some(s) = &win.surf else { return };
            let (w, h) = (win.cw.min(s.stride as i32), win.ch.min(s.rows as i32));
            if win.alpha == 255 {
                back.blit_raw(s.px, s.stride, w, h, cx, cy);
            } else {
                back.blend_raw(s.px, s.stride, w, h, cx, cy, win.alpha & 255, win.alpha & 256 != 0);
            }
            return;
        }
        // I pixel dell'applicazione stanno nello schermo del server X, alla stessa posizione.
        if let Some(s) = ponte::SCREEN.lock().as_ref() {
            let (x0, y0) = (cx.max(0), cy.max(0));
            let (x1, y1) = ((cx + win.cw).min(s.w), (cy + win.ch).min(s.h));
            if x0 < x1 && y0 < y1 {
                back.blit_raw(unsafe { s.px.add(y0 as usize * s.stride + x0 as usize) }, s.stride, x1 - x0, y1 - y0, x0, y0);
            }
        }
    }

    /// Ridisegna la zona `r` dello schermo.
    fn render(&mut self, r: (i32, i32, i32, i32)) {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let r = (r.0.clamp(0, w), r.1.clamp(0, h), r.2.clamp(0, w), r.3.clamp(0, h));
        if r.0 >= r.2 || r.1 >= r.3 {
            return;
        }
        self.redraw_stale();
        self.back.clip = r;
        let top = self.top();
        let full = self.fullscreen();
        if !full {
            self.back.blit(&self.wallpaper, 0, 0);
            self.draw_desk();
        }
        for &i in &self.order {
            let win = &self.windows[i];
            let hit = win.x - 20 < r.2 && win.y - 14 < r.3 && win.x + win.w() + 20 > r.0 && win.y + win.h() + 26 > r.1;
            if win.visible && hit && (full || win.kind != Kind::Dialog) && (!full || Some(i) == top || win.flags & F_OVERRIDE != 0 || self.order.iter().position(|&k| k == i) > self.order.iter().position(|&k| Some(k) == top)) {
                Self::draw_window(&mut self.back, win, Some(i) == top && !self.desk.focus);
            }
        }
        if !full {
            self.draw_bars(r);
            // I menu delle applicazioni possono coprire le barre, ma non le domande del sistema.
            for &i in &self.order {
                if self.windows[i].visible && (self.windows[i].flags & F_OVERRIDE != 0 || self.windows[i].kind == Kind::Dialog) {
                    Self::draw_window(&mut self.back, &self.windows[i], Some(i) == top && !self.desk.focus);
                }
            }
        }
        if let FDrag::Move(_, _, true) = self.files.drag {
            let n = self.chosen();
            let s = if let [n] = &n[..] { gfx::fit(Font::Ui, scrivania::plain(n), 220) } else { tf!("{} elementi", "{} items", n.len()) };
            let (x, y) = (self.mx + 14, self.my + 12);
            self.back.round_rect(x, y, text_width(&s) + 20, 26, 7, settings::accent());
            self.back.round_rect(x + 1, y + 1, text_width(&s) + 18, 24, 6, C_TOP());
            self.back.text(x + 10, y + 5, &s, C_TEXT());
        }
        if let Some(m) = &self.menu {
            m.draw(&mut self.back);
        }
        if self.mouse_ok {
            let shape = self.cursor_shape();
            if self.cursor_img.0 != shape {
                let (ink, edge) = cursor_image(shape);
                self.cursor_img = (shape, ink, edge);
            }
            if shape == 0 || shape == 12 {
                for (dy, row) in CURSOR.iter().enumerate() {
                    for (dx, ch) in row.bytes().enumerate() {
                        let c = match ch {
                            b'X' => 0x000000,
                            b'.' => 0xFFFFFF,
                            _ => continue,
                        };
                        self.back.put(self.mx + dx as i32, self.my + dy as i32, c);
                    }
                }
            } else {
                for dy in 0..24 {
                    for dx in 0..24 {
                        let c = if self.cursor_img.1[dy] >> dx & 1 != 0 { 0 } else if self.cursor_img.2[dy] >> dx & 1 != 0 { 0xFFFFFF } else { continue };
                        self.back.put(self.mx + dx as i32 - 12, self.my + dy as i32 - 12, c);
                    }
                }
            }
            self.cursor_at = (self.mx, self.my);
        }
        self.back.clip = (0, 0, w, h);
        self.present(r);
    }

    /// I punti dello schermo (o della finestra davanti) senza il puntatore.
    fn shot(&mut self, window: bool) -> Canvas {
        let (w, h) = (self.fb.w as i32, self.fb.h as i32);
        let mouse = core::mem::replace(&mut self.mouse_ok, false);
        self.render((0, 0, w, h));
        self.mouse_ok = mouse;
        let (x0, y0, x1, y1) = match self.top().filter(|_| window) {
            Some(i) => {
                let v = &self.windows[i];
                (v.x.clamp(0, w - 1), v.y.clamp(0, h - 1), (v.x + v.w()).clamp(1, w), (v.y + v.h()).clamp(1, h))
            }
            None => (0, 0, w, h),
        };
        let mut c = Canvas::new((x1 - x0).max(1) as usize, (y1 - y0).max(1) as usize, 0);
        let (cw, ch) = (c.w as i32, c.h as i32);
        c.blit_raw(unsafe { self.back.px.as_ptr().add(y0 as usize * self.back.w + x0 as usize) }, self.back.w, cw, ch, 0, 0);
        c
    }

    /// Le icone sul desktop: posizione e nome.
    fn desktop_icons(&self) -> [(i32, i32, &'static str, gfx::Icon, Action); 4] {
        // A destra: le finestre si aprono a sinistra e le coprirebbero.
        let (x, top) = (self.fb.w as i32 - 104, settings::bars().1 + 18);
        let at = |i: i32, name, icon, a| (x, top + i * 96, name, icon, a);
        [
            at(0, "Manuale", gfx::Icon::Book, Action::Page("about:manuale")), at(1, "Manual", gfx::Icon::Book, Action::Page("about:manual")),
            at(2, t("Dati", "Data"), gfx::Icon::Folder, Action::Folder("/dati")), at(3, t("Cestino", "Trash"), gfx::Icon::Trash, Action::Folder(vfs::TRASH)),
        ]
    }

    fn draw_ia(&mut self, r: (i32, i32, i32, i32)) {
        let (x, y, w, h) = self.ia();
        if x - 8 >= r.2 || y - 8 >= r.3 || x + w + 8 <= r.0 || y + h + 11 <= r.1 {
            return;
        }
        let open = self.windows[self.index_of(Kind::Assistant)].visible;
        let edge = if open { 2 } else { 1 };
        self.back.shadow(x, y + 3, w, h, 8, if settings::light() { 60 } else { 110 });
        self.back.round_rect(x, y, w, h, 12, settings::accent());
        self.back.round_rect(x + edge, y + edge, w - 2 * edge, h - 2 * edge, 12 - edge, if self.ia_hover { C_TITLE_ON() } else { C_TOP() });
        self.back.icon(gfx::Icon::Spark, x + 9, y + 7, settings::accent());
        self.back.write(Font::Bold, x + 36, y + 11, "Wolmuti IA", C_TEXT());
    }

    fn draw_bars(&mut self, r: (i32, i32, i32, i32)) {
        let w = self.fb.w as i32;
        let acc = settings::accent();
        if r.1 < TOPBAR {
            self.back.fill(0, 0, w, TOPBAR, C_TOP());
            self.back.fill(0, TOPBAR - 1, w, 1, C_BORDER());
            let mut x = 14 + self.back.write(Font::Bold, 14, 6, "Universal OS", acc) + 6;
            x += self.back.text(x, 6, &format!("by wolmuti - {}", crate::pagine::tag()), C_DIM()) + 14;
            let (installed, admin) = vfs::with(|v| (v.installed, v.cred.uid == 0));
            if admin {
                x += self.back.text(x, 6, t("amministratore", "administrator"), C_WARN()) + 14;
            } else if !installed {
                x += self.back.text(x, 6, t("in prova, non installato", "trial, not installed"), C_DIM()) + 14;
            }
            let clock = if SETTINGS.lock().real_clock {
                let d = crate::time::now_local();
                format!("{}  {:02}:{:02}", orbita::day(), d.hour, d.minute)
            } else {
                let ms = interrupts::uptime_ms();
                tf!("acceso da {:02}:{:02}:{:02}", "on for {:02}:{:02}:{:02}", ms / 3_600_000, (ms / 60_000) % 60, (ms / 1000) % 60)
            };
            let mut e = w - text_width(&clock) - 14;
            self.back.text(e, 6, &clock, C_TEXT());
            self.clock_at = e - 8;
            let lang = if crate::lingua::en() { "EN" } else { "IT" };
            e -= 20 + text_width(lang);
            self.back.text(e, 6, lang, C_TEXT());
            self.lang_at = e - 7;
            e -= 38;
            self.back.icon(gfx::Icon::Sound, e, 2, C_TEXT());
            self.sound_at = e - 3;
            e = self.draw_battery(e);
            // La rete: un clic apre il suo menu.
            let (label, ok) = pannello::net_label();
            let nw = text_width(&label);
            e -= 16 + nw;
            self.net_at = (e, nw);
            if self.windows[self.index_of(Kind::Net)].visible || self.my < TOPBAR && self.on_net() {
                self.back.round_rect(e - 34, 2, nw + 42, TOPBAR - 5, 6, C_TITLE_ON());
            }
            self.back.text(e, 6, &label, if ok { C_TEXT() } else { C_WARN() });
            self.back.icon(if pannello::on_air() { gfx::Icon::Wifi } else { gfx::Icon::Cable }, e - 28, 2, if ok { C_TEXT() } else { C_WARN() });
            e -= 48;
            if ok && SETTINGS.lock().net_speed {
                // Posti fissi: la barra non deve ballare quando cambiano le cifre.
                let (down, up) = crate::conta::speed().now;
                for (arrow, n) in [('↑', up), ('↓', down)] {
                    e -= 82;
                    self.back.text(e, 6, &format!("{arrow} {}", tendine::rate(n)), acc);
                }
                e -= 6;
            }
            let work = self.inst_now();
            let (info, col) = if self.toast.1 > interrupts::uptime_ms() {
                (self.toast.0.as_str(), C_WARN())
            } else if let Some(w) = &work {
                (w.0.as_str(), acc)
            } else { (self.top().map(|i| self.windows[i].title.as_str()).unwrap_or(""), C_DIM()) };
            // Al centro, ma senza coprire quello che c'e' ai lati.
            let info = gfx::fit(Font::Ui, info, (e - x).max(40));
            let iw = text_width(&info);
            self.back.text((w / 2 - iw / 2).min(e - iw).max(x), 6, &info, col);
        }
        self.draw_ia(r);
        let (x, y) = self.orb();
        if x - 8 >= r.2 || y - 8 >= r.3 || x + ORB + 8 <= r.0 || y + ORB + 8 <= r.1 {
            return;
        }
        let open = self.windows[self.index_of(Kind::Orbita)].visible;
        self.back.shadow(x, y + 3, ORB, ORB, 8, if settings::light() { 60 } else { 110 });
        // Durante un'installazione il bordo diventa un anello che si riempie in senso orario.
        let work = self.inst_now().map(|w| w.1);
        let edge = if open || work.is_some() { 3 } else { 1 };
        self.back.round_rect(x, y, ORB, ORB, 14, if work.is_none() && (open || self.hover) { acc } else { C_BORDER() });
        if let Some(p) = work {
            let old = self.back.clip;
            let half = ORB / 2;
            // Quattro lati, a partire dal centro in alto.
            let mut left = 4 * ORB * p.clamp(2, 100) / 100;
            for (a, b, len, flip, side) in [(x + half, y, half, false, 0), (x + ORB - 3, y, ORB, false, 1), (x, y + ORB - 3, ORB, true, 0), (x, y, ORB, true, 1), (x, y, half, false, 0)] {
                let n = left.min(len);
                left -= n;
                if n <= 0 {
                    break;
                }
                let from = if flip { len - n } else { 0 };
                let r = if side == 0 { (a + from, b, a + from + n, b + 3) } else { (a, b + from, a + 3, b + from + n) };
                self.back.clip = (r.0.max(old.0), r.1.max(old.1), r.2.min(old.2), r.3.min(old.3));
                self.back.round_rect(x, y, ORB, ORB, 14, acc);
            }
            self.back.clip = old;
        }
        self.back.round_rect(x + edge, y + edge, ORB - 2 * edge, ORB - 2 * edge, 14 - edge, if self.hover { C_TITLE_ON() } else { C_TOP() });
        for (i, p) in SYMBOL.chunks_exact(4).enumerate() {
            let (px, py) = (x + 2 + i as i32 % 48, y + 2 + i as i32 / 48);
            // La luce del simbolo e' bianca: sul tema chiaro diventa blu.
            let c = rgb(p[0], p[1], p[2]);
            let c = if settings::light() { blend(c, 0x0B1F3A, if p[0] > 200 { 255 } else { 70 }) } else { c };
            self.back.fill_alpha(px, py, 1, 1, c, p[3] as u32);
        }
        // Un puntino per ogni programma aperto, oltre al pianeta del simbolo.
        for &(dx, dy) in DOTS.iter().skip(1).step_by(2).take(self.open_windows().len()) {
            self.back.circle((x + 2 + dx) * 4, (y + 2 + dy) * 4, 12, 0, C_TOP());
            self.back.circle((x + 2 + dx) * 4, (y + 2 + dy) * 4, 9, 0, if settings::light() { 0x0B1F3A } else { 0xFFFFFF });
        }
    }

    fn present(&mut self, r: (i32, i32, i32, i32)) {
        let fb = &self.fb;
        let dim = crate::energia::DIM.load(Ordering::Relaxed);
        let fast = fb.bpp == 4 && fb.shifts == (16, 8, 0) && dim >= 256;
        let (x0, x1) = (r.0 as usize, r.2 as usize);
        for y in r.1 as usize..r.3 as usize {
            let src = &self.back.px[y * fb.w + x0..y * fb.w + x1];
            unsafe {
                let row = fb.base.add(y * fb.pitch + x0 * fb.bpp);
                if fast {
                    core::ptr::copy_nonoverlapping(src.as_ptr() as *const u8, row, src.len() * 4);
                } else {
                    for (x, &p) in src.iter().enumerate() {
                        let (r, g, b) = (((p >> 16) & 0xFF) * dim >> 8, ((p >> 8) & 0xFF) * dim >> 8, (p & 0xFF) * dim >> 8);
                        let v = (r << fb.shifts.0) | (g << fb.shifts.1) | (b << fb.shifts.2);
                        let o = row.add(x * fb.bpp);
                        for k in 0..fb.bpp {
                            o.add(k).write((v >> (8 * k)) as u8);
                        }
                    }
                }
            }
        }
    }
}

/// Apre un file o una cartella come con un doppio clic in Esplora.
pub fn open_path(path: &str) {
    change(|g| g.open_at(path));
}
impl Gui {
    fn open_at(&mut self, path: &str) {
        let g = self;
        let folder = vfs::with(|v| v.list(path).is_ok());
        g.go_to(if folder { path } else { &path[..path.rfind('/').unwrap_or(0).max(1)] });
        let name = path.rsplit('/').next().unwrap_or("");
        match g.files.entries.iter().position(|e| e.name == name && !folder) {
            Some(i) => {
                g.open_entry(i);
                if g.files.preview.is_some() || !g.files.message.0.is_empty() {
                    g.show(Kind::Files);
                }
            }
            None => g.show(Kind::Files),
        }
    }
}

/// Un byte dalla tastiera: true se lo riceve un'applicazione o e' una scorciatoia del desktop.
pub fn on_scancode(sc: u8) -> bool {
    let r = without_interrupts(|| GUI.lock().as_mut().map(|g| g.scancode(sc)).unwrap_or(false));
    ponte::flush();
    finestre::flush();
    r
}

/// La finestra davanti usa da se' Ctrl+C e Ctrl+V; altrove il primo interrompe e il secondo scrive
/// il testo copiato.
pub fn wants_ctrl() -> bool {
    without_interrupts(|| {
        GUI.lock().as_ref().is_some_and(|g| {
            if g.login.is_none() && g.dialog.is_none() && (g.menu.is_some() || g.desk.focus) {
                return true;
            }
            let covered = g.login.is_some() || g.dialog.is_some() || g.windows[g.index_of(Kind::Orbita)].visible;
            !covered && match g.top().map(|i| g.windows[i].kind) {
                Some(Kind::Files) => g.files.ask.is_none(),
                Some(Kind::Notes) => !g.note.naming(),
                Some(Kind::Calc) => true,
                _ => false,
            }
        })
    })
}

/// Un tasto premuto. Se in primo piano c'e' il Navigatore lo riceve lui (true);
/// altrimenti porta in primo piano il Terminale, che riceve la tastiera.
pub fn on_key(key: &DecodedKey) -> bool {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            let mut taken = true;
            if g.login.is_some() {
                g.login_key(key);
            } else if g.menu.is_some() {
                g.menu_key(key);
            } else if g.dialog.is_some() {
                g.dialog_key(key);
            } else if g.desk.focus && !g.windows[g.index_of(Kind::Orbita)].visible {
                // Senza finestre aperte quello che si scrive va nel Terminale, come sempre.
                taken = g.desk_key(key) || g.top().is_some();
            } else if g.top() == Some(g.index_of(Kind::Feedback)) && !g.windows[g.index_of(Kind::Orbita)].visible {
                g.feedback_key(key);
            } else if g.top() == Some(g.index_of(Kind::Assistant)) && !g.windows[g.index_of(Kind::Orbita)].visible {
                g.assistant_key(key);
            } else if g.top() == Some(g.index_of(Kind::Shop)) && !g.windows[g.index_of(Kind::Orbita)].visible {
                taken = g.shop_key(key);
            } else if g.top() == Some(g.index_of(Kind::Setup)) && !g.windows[g.index_of(Kind::Orbita)].visible && g.setup_key(key) {
            } else if g.top() == Some(g.index_of(Kind::Disks)) && !g.windows[g.index_of(Kind::Orbita)].visible && g.disks_key(key) {
            } else if let (false, Some(k @ (Kind::Calc | Kind::Calendar | Kind::Notes))) = (g.windows[g.index_of(Kind::Orbita)].visible, g.top().map(|i| g.windows[i].kind)) {
                match k {
                    Kind::Calc => g.calc_key(key),
                    Kind::Calendar => g.cal_key(key),
                    _ => g.note_key(key),
                }
            } else {
                taken = false;
            }
            if taken {
                DIRTY.store(true, Ordering::Release);
                return true;
            }
            let o = g.index_of(Kind::Orbita);
            if g.windows[o].visible {
                g.orbita_key(key);
                DIRTY.store(true, Ordering::Release);
                return true;
            }
            let b = g.index_of(Kind::Browser);
            if g.top() == Some(b) {
                g.browser_key(key);
                DIRTY.store(true, Ordering::Release);
                return true;
            }
            let f = g.index_of(Kind::Files);
            let front = g.top() == Some(f);
            if front && g.files.ask.is_none() {
                // Ctrl+C, Ctrl+X e Ctrl+V; Canc elimina.
                let a = match key {
                    DecodedKey::Unicode('\u{3}') => Some(Action::FilePick(false)),
                    DecodedKey::Unicode('\u{18}') => Some(Action::FilePick(true)),
                    DecodedKey::Unicode('\u{16}') => Some(Action::FilePaste),
                    DecodedKey::Unicode('\u{6}') => Some(Action::FileFind),
                    DecodedKey::Unicode('\u{1}') => Some(Action::FileAll),
                    DecodedKey::RawKey(KeyCode::F2) => Some(Action::Rename),
                    DecodedKey::RawKey(KeyCode::F5) => Some(Action::FileRefresh),
                    DecodedKey::Unicode('\u{7f}') | DecodedKey::RawKey(KeyCode::Delete) if !g.files.chosen.is_empty() => Some(Action::Delete),
                    DecodedKey::Unicode('\u{8}') | DecodedKey::RawKey(KeyCode::Backspace) => Some(Action::Up),
                    DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) if g.files.selected.is_some() => Some(Action::FileOpen),
                    _ => None,
                };
                if let Some(a) = a {
                    g.act(a);
                    g.stale(Kind::Files);
                    DIRTY.store(true, Ordering::Release);
                    return true;
                }
            }
            let page = g.files_rows() as i32;
            let step = match key {
                DecodedKey::RawKey(KeyCode::ArrowDown) => 1,
                DecodedKey::RawKey(KeyCode::ArrowUp) => -1,
                DecodedKey::RawKey(KeyCode::PageDown) => page,
                DecodedKey::RawKey(KeyCode::PageUp) => -page,
                _ => 0,
            };
            if front && (g.files.ask.is_some() || step != 0) {
                if g.files.ask.is_some() {
                    g.files_key(key);
                } else {
                    g.files_step(step);
                }
                DIRTY.store(true, Ordering::Release);
                return true;
            }
            let i = g.index_of(Kind::Terminal);
            // Ctrl, Maiusc e gli altri tasti che da soli non scrivono non aprono niente.
            let writes = matches!(key, DecodedKey::Unicode(c) if !c.is_control());
            if g.top() != Some(i) {
                if !writes {
                    return true;
                }
                g.windows[i].visible = true;
                g.raise(i);
                DIRTY.store(true, Ordering::Release);
            }
        }
        false
    })
}

/// Programmi Windows partiti senza i componenti Linux: se chiedono funzioni che mancano (uscita 126) lo si dice.
static DIRECT: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());
fn direct_ended() {
    let mut gone = None;
    DIRECT.lock().retain(|(pid, name)| match launch::exit_code(*pid) {
        Some(c) => {
            if c != 0 {
                crate::kprintln!("[windows] {}: {:#x}", name, c);
            }
            if c == 126 << 8 || c == 126 {
                gone = Some(name.clone());
            }
            false
        }
        None => true,
    });
    if let Some(name) = gone {
        message(&tf!("{name} usa funzioni di Windows non ancora pronte: dallo Store puoi installare i componenti e Wine, poi riprova.", "{name} needs Windows features that are not ready yet: install the components and Wine from the Store, then try again."));
    }
}

pub fn poll() {
    if energia::asleep() {
        return;
    }
    let busy = install::tick();
    direct_ended();
    without_interrupts(|| {
        let mut guard = GUI.lock();
        let Some(g) = guard.as_mut() else { return };
        g.app_messages();
        g.window_messages();
        g.guard_questions();
        for p in crate::ospite::pointer() {
            let (left, middle, right) = p.buttons.map(|b| (b & 1 != 0, b & 4 != 0, b & 2 != 0)).unwrap_or(g.buttons);
            let (dx, dy) = p.step.unwrap_or_default();
            g.handle_mouse(mouse::Event { dx, dy, left, middle, right, wheel: p.wheel, at: p.step.is_none().then_some((p.x, p.y)) });
        }
        while let Some(mut ev) = g.decoder.next() {
            if crate::vmware::absolute() {
                continue;
            }
            if crate::vbox::absolute() {
                (ev.dx, ev.dy) = (0, 0);
            }
            g.handle_mouse(ev);
        }
        g.sync_focus();
        let now = interrupts::uptime_ms();
        if busy {
            g.stale(Kind::Panel);
            g.stale(Kind::Setup);
            DIRTY.store(true, Ordering::Release);
        }
        if now / 1000 != g.last_second {
            g.last_second = now / 1000;
            g.damage((0, 0, g.fb.w as i32, TOPBAR));
            if let Some(m) = if g.session { g.agenda.remind() } else { None } {
                g.toast = (m, now + 60_000);
            }
            if g.session {
                g.desk_tick();
            }
            g.inst_tick();
            g.energy_tick();
            // La rete e la batteria cambiano mentre si guarda.
            if now > g.trial.at + 2500 && g.windows[g.index_of(Kind::Trial)].visible {
                g.trial.at = now;
                g.jobs.trial = true;
            }
            crate::conta::tick(now);
            for k in [Kind::Processes, Kind::Panel, Kind::Orbita, Kind::Net, Kind::Energy, Kind::Login] {
                g.stale(k);
                g.damage_window(k);
            }
        }
        // Barre senza percentuale e anello: si muovono anche quando nessuno scrive.
        if now > g.inst_seen + 90 && g.inst_now().is_some() {
            g.inst_seen = now;
            let (x, y) = g.orb();
            g.damage((x - 8, y - 8, x + ORB + 8, y + ORB + 8));
            g.stale(Kind::Install);
            g.damage_window(Kind::Install);
        }
        if g.assistant.waiting() && now > g.assistant.seen + 90 {
            g.assistant.seen = now;
            g.stale(Kind::Assistant);
            g.damage_window(Kind::Assistant);
        }
        if g.scan_busy() && now > g.inst_seen + 90 {
            g.inst_seen = now;
            g.stale(Kind::Scan);
            g.damage_window(Kind::Scan);
        }
        if TERM.swap(false, Ordering::AcqRel) {
            g.damage_window(Kind::Terminal);
        }
        if now < g.last_render + 16 {
            return;
        }
        let (w, h) = (g.fb.w as i32, g.fb.h as i32);
        if DIRTY.swap(false, Ordering::AcqRel) {
            g.damage = None;
            g.last_render = now;
            g.render((0, 0, w, h));
            return;
        }
        if let Some(d) = g.damage.take() {
            g.last_render = now;
            g.render(d);
        }
        let (cx, cy) = g.cursor_at;
        if (cx, cy) != (g.mx, g.my) {
            g.last_render = now;
            // Vecchia e nuova posizione del puntatore: insieme se vicine, altrimenti separate.
            if (cx - g.mx).abs() < 60 && (cy - g.my).abs() < 60 {
                g.render((cx.min(g.mx) - 12, cy.min(g.my) - 12, cx.max(g.mx) + 13, cy.max(g.my) + 19));
            } else {
                g.render((cx - 12, cy - 12, cx + 13, cy + 19));
                g.render((g.mx - 12, g.my - 12, g.mx + 13, g.my + 19));
            }
        }
    });
    ponte::flush();
    finestre::flush();
    let l = without_interrupts(|| GUI.lock().as_mut().map(|g| core::mem::take(&mut g.stops)).unwrap_or_default());
    if !l.is_empty() {
        progresso::stop(l);
    }
    run_jobs();
    fotocamera::tick();
    // Avvio delle applicazioni, fuori dal blocco del desktop.
    let todo = without_interrupts(|| GUI.lock().as_mut().map(|g| core::mem::take(&mut g.todo)).unwrap_or_default());
    match without_interrupts(|| GUI.lock().as_mut().map(|g| core::mem::take(&mut g.power)).unwrap_or(0)) {
        1 => crate::shell::shutdown(),
        2 => crate::reboot(),
        _ => {}
    }
    for cmd in todo {
        let v: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
        if v[0] == "@terminale" {
            without_interrupts(|| {
                if let Some(g) = GUI.lock().as_mut() {
                    g.show(Kind::Terminal);
                }
            });
            crate::shell::type_command(v[1]);
            continue;
        }
        // Prima dei componenti non c'e' bash: i nostri programmi Windows partono direttamente.
        let direct = !launch::linux() && v[0] == "osu-windows";
        let v = if direct { &v[1..] } else { &v[..] };
        // Un programma Windows si aspetta di partire dalla sua cartella.
        let dir = if direct { v[0].rsplit_once('/').map(|d| String::from(d.0)) } else { None }.unwrap_or_else(crate::utenti::home);
        match launch::start(v, &dir, None, None, &[], crate::utenti::uid()) {
            Ok(pid) if direct => DIRECT.lock().push((pid, v[0].rsplit('/').next().unwrap_or("").into())),
            Ok(_) => {}
            Err(e) => message(&tf!("Non riuscito: {}", "Failed: {}", err(&e))),
        }
    }
}

/// Cambia la dimensione dello schermo a desktop aperto, se la scheda video lo permette.
pub fn resize(w: usize, h: usize) -> bool {
    let (w, h) = crate::schermo::fit(w, h);
    let now = without_interrupts(|| GUI.lock().as_ref().map(|g| (g.fb.w, g.fb.h)));
    if now.is_none() || now == Some((w, h)) || crate::memory::heap_free() < w * h * 12 {
        return false;
    }
    let (mut back, mut wall) = (Some(Canvas::new(w, h, 0)), Some(Canvas::new(w, h, C_SIDE())));
    let ok = without_interrupts(|| {
        let mut guard = GUI.lock();
        let Some(g) = guard.as_mut() else { return false };
        let Some(m) = crate::schermo::set(w, h) else { return false };
        g.fb = Fb { base: m.base, w, h, pitch: m.pitch, bpp: 4, shifts: (16, 8, 0) };
        g.back = back.take().unwrap();
        g.wallpaper = wall.take().unwrap();
        let (left, top, bottom) = settings::bars();
        let (wi, hi) = (w as i32, h as i32);
        for win in g.windows.iter_mut().filter(|x| !x.is_app()) {
            if win.kind == Kind::Login {
                (win.cw, win.ch) = (wi, hi);
                win.content = Canvas::new(w, h, C_PANEL());
                win.stale = true;
                continue;
            }
            win.x = win.x.min(wi - win.w()).max(left);
            win.y = win.y.min(hi - bottom - win.h()).max(top);
        }
        (g.mx, g.my) = (g.mx.min(wi - 1), g.my.min(hi - 1));
        g.menu = None;
        g.desk_arrange();
        g.jobs.wallpaper = true;
        g.jobs.bars = true;
        true
    });
    if ok {
        without_interrupts(|| *finestre::SCREEN.lock() = (w as i32, h as i32));
        finestre::screen_changed();
        DIRTY.store(true, Ordering::Release);
    }
    ok
}

/// I lavori lunghi del desktop: qui gli interrupt sono accesi e il desktop non e' bloccato.
fn run_jobs() {
    let Some((jobs, w, h)) = without_interrupts(|| GUI.lock().as_mut().map(|g| (core::mem::take(&mut g.jobs), g.fb.w, g.fb.h))) else { return };
    let done = |f: &mut dyn FnMut(&mut Gui)| {
        without_interrupts(|| {
            if let Some(g) = GUI.lock().as_mut() {
                f(g);
            }
        });
        DIRTY.store(true, Ordering::Release);
    };
    if jobs.bars {
        launch::set_screen(w, h);
        ponte::send(Ev::Screen);
    }
    if let Some((w, h)) = jobs.resize {
        resize(w, h);
    }
    if jobs.wallpaper {
        let mut c = Some(wallpaper(w, h));
        done(&mut |g| g.wallpaper = c.take().unwrap());
    }
    if jobs.thumbs {
        let mut l = personalizza::thumbnails();
        done(&mut |g| {
            g.thumbs = core::mem::take(&mut l);
            g.stale(Kind::Custom);
        });
    }
    if jobs.programs {
        let mut l = Some(launch::programs());
        done(&mut |g| {
            g.panel.programs = l.take();
            g.stale(Kind::Panel);
        });
    }
    if jobs.copies {
        let mut l = crate::guardia::copies();
        l.reverse();
        done(&mut |g| {
            g.panel.copies = core::mem::take(&mut l);
            g.stale(Kind::Panel);
        });
    }
    if let Some(window) = jobs.shot {
        let mut c = None;
        done(&mut |g| c = Some(g.shot(window)));
        if let Some(c) = c {
            let m = match crate::schermata::save(&c) {
                Ok(p) => tf!("Schermata salvata in Immagini: {}", "Screenshot saved in Pictures: {}", p.rsplit('/').next().unwrap_or("")),
                Err(e) => tf!("Schermata non salvata: {}", "Screenshot not saved: {}", err(e)),
            };
            message(&m);
            done(&mut |g| if g.files.cwd == "/dati/Immagini" && !g.files.searched { g.files_refresh() });
        }
    }
    if jobs.report {
        let mut r = crate::servizi::report();
        done(&mut |g| g.feedback_report(core::mem::take(&mut r)));
    }
    if jobs.assistant {
        let (here, missing) = (crate::ia::here(), crate::ia::missing());
        done(&mut |g| g.assistant_state(here, missing));
    }
    if jobs.fetch {
        if let Err(e) = crate::ia::fetch() {
            let mut e = Some(Err(e));
            done(&mut |g| g.assistant_fetched(e.take(), 0, 0));
        }
    }
    if jobs.trial {
        let mut l = resoconto::look();
        done(&mut |g| g.trial_look(core::mem::take(&mut l)));
    }
    if jobs.scan {
        let (mut programs, mut files) = orbita::scan();
        done(&mut |g| {
            g.orbita.installed = core::mem::take(&mut programs);
            g.orbita.files = core::mem::take(&mut files);
            let (sel, scroll) = (g.orbita.sel, g.orbita.scroll);
            g.orbita.rebuild();
            if sel < g.orbita.shown.len() {
                (g.orbita.sel, g.orbita.scroll) = (sel, scroll);
            }
            // I collegamenti ai programmi ora trovano la loro icona.
            g.desk_refresh();
            g.stale(Kind::Orbita);
        });
    }
}

/// Cambia il desktop dall'esterno e lo ridisegna.
fn change(f: impl FnOnce(&mut Gui)) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            f(g);
        }
    });
    DIRTY.store(true, Ordering::Release);
}

pub fn active() -> bool {
    without_interrupts(|| GUI.lock().is_some())
}
/// Esito di un lavoro chiesto dal pannello.
pub fn panel_result(r: Result<String, String>) {
    change(|g| {
        g.panel.message = match r {
            Ok(s) => (s, C_OK()),
            Err(s) => (s, C_ERR()),
        };
        g.stale(Kind::Panel);
    });
}
/// C'e' una copia in piu' (o in meno) dell'intero computer.
pub fn points_changed() {
    change(|g| g.panel_reload());
}
/// Il suono ora esce da un'altra parte.
pub fn sound_changed(name: Option<String>) {
    change(|g| {
        g.panel.card = name;
        g.stale(Kind::Panel);
    });
}
pub fn panel_changed() {
    change(|g| g.stale(Kind::Panel));
}
pub fn disks_result(r: Result<String, String>) {
    change(|g| g.disks_done(r));
}
pub fn admin_changed() {
    change(|g| g.files_refresh());
}
pub fn shop_changed() {
    change(|g| g.stale(Kind::Shop));
}
pub fn programs_changed() {
    change(|g| (g.jobs.programs, g.jobs.scan) = (true, true));
}
pub fn copies_changed() {
    change(|g| {
        g.jobs.copies = true;
        g.files_refresh();
    });
}
pub fn feedback_result(r: Result<(), String>) {
    change(|g| g.feedback_done(r));
}
/// Periferiche: quante senza driver.
pub fn devices() -> (String, usize) {
    periferiche::inventory()
}

// Wolmuti IA: il lavoro si fa in ia.rs, diagnosi.rs e servizi.rs, qui arriva alla finestra.
pub fn assistant_step(s: &str) {
    change(|g| g.assistant_step(s));
}
pub fn assistant_answer(r: Result<crate::ia::Answer, String>) {
    change(|g| g.assistant_answer(r));
}
pub fn assistant_found(f: crate::diagnosi::Found, tech: String) {
    change(|g| g.assistant_found(f, tech));
}
pub fn assistant_fixed(r: Result<String, String>, f: crate::diagnosi::Found) {
    change(|g| g.assistant_fixed(r, f));
}
pub fn assistant_ran(out: String) {
    change(|g| g.assistant_ran(&out));
}
pub fn assistant_fetched(end: Option<Result<(), String>>, done: u64, total: u64) {
    change(|g| g.assistant_fetched(end, done, total));
}
/// Dal Terminale: `ia` ha riconosciuto un problema.
pub fn assistant_problem(words: &str, kind: usize) {
    change(|g| g.assistant_problem(words, kind));
}

/// Apre un programma appena il desktop e' libero.
pub fn run_later(cmd: Vec<String>) {
    change(|g| g.todo.push(cmd));
}

/// Davanti a tutto c'e' la schermata d'ingresso.
pub fn locked() -> bool {
    without_interrupts(|| GUI.lock().as_ref().is_some_and(|g| g.login.is_some()))
}
/// Un utente ha gia' i suoi programmi aperti?
pub fn session_open() -> bool {
    without_interrupts(|| GUI.lock().as_ref().is_some_and(|g| g.session))
}
/// Che cosa sta facendo l'ingresso, quando ci mette.
pub fn login_step(s: String) {
    change(|g| {
        if let Some(l) = &mut g.login {
            l.step(s);
        }
        g.stale(Kind::Login);
    });
}
/// Un avviso nella schermata d'ingresso.
pub fn login_note(s: String) {
    change(|g| {
        if let Some(l) = &mut g.login {
            l.note(s);
        }
        g.stale(Kind::Login);
    });
}
/// Il codice di recupero, da scrivere su carta prima di cifrare.
pub fn vault_code(c: String) {
    change(|g| g.vault_code(c));
}
/// Risposta alla schermata d'ingresso: nessun errore vuol dire che si entra.
pub fn login_result(e: Option<String>) {
    change(|g| match e {
        Some(e) => {
            g.login = Some(dialogo::Login::refused(g.login.take(), e));
            g.stale(Kind::Login);
        }
        None => {
            g.login = None;
            let i = g.index_of(Kind::Login);
            g.windows[i].visible = false;
            g.windows[i].content = Canvas::new(1, 1, 0);
            g.sync_focus();
        }
    });
}
/// Le impostazioni del nuovo utente sono pronte: il desktop prende il suo aspetto.
pub fn session_started() {
    change(|g| {
        g.session = true;
        g.jobs = Jobs { wallpaper: true, bars: true, scan: true, ..Default::default() };
        for w in g.windows.iter_mut().filter(|w| !w.is_app()) {
            w.title = orbita::title(w.kind);
            w.stale = true;
        }
        g.agenda = agenda::State::load();
        g.note = blocco::State::new();
        g.go_to("/dati");
        g.desk = scrivania::State::new();
        g.desk_tick();
        g.bars_moved();
    });
}
/// L'utente e' uscito: niente di suo resta sullo schermo.
pub fn session_closed() {
    change(|g| {
        g.session = false;
        for i in 0..g.windows.len() {
            if g.windows[i].is_app() && g.windows[i].xid != 0 {
                g.forget(i);
            } else if g.windows[i].kind != Kind::Login {
                g.windows[i].visible = false;
            }
        }
        g.dialog = None;
        g.feed = dialogo::FeedState::new();
        g.calc = calcola::State::new();
        g.assistant = assistente::State::new();
        g.agenda = agenda::State::new();
        g.note = blocco::State::new();
        g.panel.programs = None;
        g.panel.copies.clear();
        g.panel.section = 0;
        g.orbita.files.clear();
        g.orbita.installed.clear();
        g.inst.clear();
        g.desk = scrivania::State::new();
        g.files.held.0.clear();
        g.files.entries.clear();
        g.files.cwd = String::from("/dati");
        g.files.preview = None;
        g.browser.history.clear();
        g.browser.pending = Some((String::from(HOME), false));
        g.lock();
    });
}

/// Lo stato di "Aggiorna ora" e' cambiato.
pub fn update_changed() {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            g.stale(Kind::Update);
        }
    });
    DIRTY.store(true, Ordering::Release);
}

/// La ricerca dei computer in rete ha qualcosa di nuovo da mostrare in Esplora.
pub fn network_changed(msg: String) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            if g.files.cwd == "/rete" {
                g.files_refresh();
                g.files.message = (msg, C_DIM());
                g.stale(Kind::Files);
            }
        }
    });
    DIRTY.store(true, Ordering::Release);
}

/// I dischi esterni sono cambiati: `fresh` sono quelli appena collegati.
pub fn outsiders_changed(fresh: &[String]) {
    if let Some(n) = fresh.first() {
        message(&tf!("{n} è collegato: lo trovi in Esplora, alla voce Esterni.", "{n} is connected: find it in the file manager, under External."));
    }
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            if g.files.cwd.starts_with("/esterni") {
                if g.files.cwd != "/esterni" && outside(&g.files.cwd).is_none() {
                    g.files.cwd = if crate::esterni::any() { "/esterni" } else { "/dati" }.into();
                    g.files.preview = None;
                }
                g.files_refresh();
            }
            g.disks_changed();
            g.devices_changed();
            g.stale(Kind::Files);
            g.stale(Kind::Panel);
        }
    });
    DIRTY.store(true, Ordering::Release);
}

/// La copia in corso e' andata avanti o e' finita.
pub fn copy_changed(end: Option<Result<String, String>>) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            if let Some(r) = end {
                g.files_refresh();
                g.files.message = match r {
                    Ok(m) => (m, C_OK()),
                    Err(e) => (tf!("Non riuscito: {}", "Failed: {}", e), C_ERR()),
                };
            }
            g.stale(Kind::Panel);
            g.stale(Kind::Files);
        }
    });
    DIRTY.store(true, Ordering::Release);
}

/// Un lavoro sui file va avanti: la riga in fondo a Esplora lo racconta.
pub fn files_changed() {
    change(|g| g.stale(Kind::Files));
}

/// Risultati della ricerca nei file.
pub fn found(root: &str, list: Vec<vfs::VEntry>, seen: usize, done: bool) {
    change(|g| {
        if g.files.cwd != root {
            return;
        }
        let n = list.len();
        (g.files.entries, g.files.searched) = (list, true);
        g.files.message = if !done {
            (tf!("Cerco… trovati {} su {} file.", "Searching… found {} of {} files.", n, seen), C_DIM())
        } else if n == 0 {
            (tf!("Niente trovato, guardati {} file. Premi Su per tornare alla cartella.", "Nothing found, {} files checked. Press Up to go back to the folder.", seen), C_WARN())
        } else {
            (tf!("Trovati: {}. Premi Su per tornare alla cartella.", "Found: {}. Press Up to go back to the folder.", n), C_OK())
        };
        g.stale(Kind::Files);
    });
}

/// Com'e' andata una stampa.
pub fn printed(r: Result<String, String>) {
    change(|g| {
        let (m, ok) = match r {
            Ok(m) => (m, true),
            Err(e) => (err(&e), false),
        };
        g.files.message = (m.clone(), if ok { C_OK() } else { C_ERR() });
        g.note_say(&m, ok);
        g.stale(Kind::Files);
        g.toast = (m, interrupts::uptime_ms() + 9000);
    });
}

pub use progresso::told;
pub use scanner::{scan_step, scanned, scanners_found};

pub fn open_note(path: &str) {
    change(|g| g.note_open(path));
}

pub fn take_shot() {
    change(|g| g.jobs.shot = Some(false));
}

/// Avviso temporaneo nella barra in alto.
pub fn message(t: &str) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            g.toast = (String::from(t), interrupts::uptime_ms() + 7000);
        }
    });
    DIRTY.store(true, Ordering::Release);
}

// ---------------- Navigatore ----------------

const HOME: &str = "about:inizio";
const TOOL_H: i32 = 42;
const STATUS_H: i32 = 26;
const LINE_H: i32 = 18;
const SEARCH: &str = "https://lite.duckduckgo.com/lite/?q=";

const HOME_HTML: &str = r#"<html><head><title>Inizio</title></head><body>
<h1>Navigatore di Universal OS by wolmuti</h1>
<p>Versione beta, solo per studio e test. <a href="about:manuale">Manuale</a> - <a href="about:licenze">Licenze open source</a> - <a href="about:avviso">Avviso legale</a></p>
<p>Scrivi un indirizzo nella barra in alto (per esempio <b>example.com</b>) oppure delle parole da cercare, poi premi Invio.</p>
<form action="https://lite.duckduckgo.com/lite/"><input type="text" name="q"> <input type="submit" value="Cerca sul web"></form>
<h2>Siti leggeri da provare</h2>
<ul>
<li><a href="http://info.cern.ch/hypertext/WWW/TheProject.html">Il primo sito web della storia (CERN)</a></li>
<li><a href="https://example.com">example.com</a></li>
<li><a href="https://it.m.wikipedia.org/wiki/Sistema_operativo">Wikipedia: Sistema operativo</a></li>
<li><a href="https://text.npr.org">NPR in solo testo (notizie in inglese)</a></li>
<li><a href="https://lite.cnn.com">CNN Lite (notizie in inglese)</a></li>
<li><a href="http://frogfind.com">FrogFind: motore di ricerca che semplifica le pagine</a></li>
<li><a href="https://wiby.me">Wiby: motore di ricerca di siti semplici</a></li>
</ul>
<h2>Cosa sa fare</h2>
<ul>
<li>Pagine HTML: testo, titoli, elenchi, tabelle semplici, link e moduli di ricerca.</li>
<li>Immagini PNG, JPEG e GIF.</li>
<li>HTTPS con TLS 1.2 e 1.3: il certificato del sito viene verificato, e se non è valido la pagina non si apre.</li>
<li>Non esegue JavaScript: per i siti moderni installa Firefox dallo Store.</li>
<li>Apre anche i file .html con un doppio clic in Esplora.</li>
</ul>
<h2>Tasti</h2>
<p>Frecce, PagSu/PagGiù, spazio e rotellina per scorrere. Backspace torna indietro. Inizia a scrivere per andare a un indirizzo. Il Terminale riprende la tastiera quando lo clicchi.</p>
</body></html>"#;

const HOME_HTML_EN: &str = r#"<html><head><title>Home</title></head><body>
<h1>Universal OS by wolmuti Navigator</h1>
<p>Beta version, for study and testing only. <a href="about:manual">Manual</a> - <a href="about:licenze">Open source licences</a> - <a href="about:avviso">Legal notice</a></p>
<p>Type an address in the bar above (for example <b>example.com</b>) or some words to search for, then press Enter.</p>
<form action="https://lite.duckduckgo.com/lite/"><input type="text" name="q"> <input type="submit" value="Search the web"></form>
<h2>Light sites to try</h2>
<ul>
<li><a href="http://info.cern.ch/hypertext/WWW/TheProject.html">The first website in history (CERN)</a></li>
<li><a href="https://example.com">example.com</a></li>
<li><a href="https://en.m.wikipedia.org/wiki/Operating_system">Wikipedia: Operating system</a></li>
<li><a href="https://text.npr.org">NPR, text only news</a></li>
<li><a href="https://lite.cnn.com">CNN Lite</a></li>
<li><a href="http://frogfind.com">FrogFind: a search engine that simplifies pages</a></li>
<li><a href="https://wiby.me">Wiby: a search engine for simple sites</a></li>
</ul>
<h2>What it can do</h2>
<ul>
<li>HTML pages: text, headings, lists, simple tables, links and search forms.</li>
<li>PNG, JPEG and GIF images.</li>
<li>HTTPS with TLS 1.2 and 1.3: the site's certificate is checked, and if it is not valid the page does not open.</li>
<li>It does not run JavaScript: for modern sites install Firefox from the Store.</li>
<li>It also opens .html files when you double-click them in Files.</li>
</ul>
<h2>Keys</h2>
<p>Arrows, PgUp/PgDn, space and the wheel scroll the page. Backspace goes back. Start typing to go to an address. The Terminal takes the keyboard again when you click it.</p>
</body></html>"#;

fn browser_rows(c: &Canvas) -> usize {
    ((c.h as i32 - TOOL_H - STATUS_H - 8) / LINE_H).max(1) as usize
}

fn browser_cols(c: &Canvas) -> usize {
    ((c.w as i32 - 28) / crate::gfx::FONT_W as i32).max(20) as usize
}

fn draw_browser(c: &mut Canvas, hits: &mut Vec<Hit>, st: &BrowserState) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let fw = crate::gfx::FONT_W as i32;
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_SIDE());
    // Barra degli strumenti.
    c.fill(0, 0, w, TOOL_H, C_TITLE_OFF());
    let mut x = 8;
    x += button(c, hits, x, 8, "<", Action::BrBack, false) + 6;
    x += button(c, hits, x, 8, t("Ricarica", "Reload"), Action::BrReload, false) + 6;
    x += button(c, hits, x, 8, t("Inizio", "Home"), Action::BrHome, false) + 10;
    let bw = w - x - 10;
    let focused = st.focus == Some(Focus::Address);
    c.round_rect(x, 8, bw, 26, 6, if focused { acc } else { C_BORDER() });
    c.round_rect(x + 1, 9, bw - 2, 24, 5, C_PANEL());
    let mut tx = x + 8;
    if !focused && st.secure {
        tx += c.text(tx, 13, t("sicuro", "secure"), C_OK()) + 8;
    }
    let room = (x + bw - 10 - tx).max(20);
    if focused {
        let t = format!("{}_", st.address);
        c.text(tx, 13, gfx::fit_tail(&t, room), C_TEXT());
    } else {
        let t = if st.current == HOME { String::from(t("Pagina iniziale", "Home page")) } else { st.current.clone() };
        c.text(tx, 13, &gfx::fit(Font::Ui, &t, room), C_DIM());
    }
    hits.push(Hit { x, y: 8, w: bw, h: 26, a: Action::BrAddress });

    // Pagina.
    let y0 = TOOL_H + 6;
    let rows = browser_rows(c);
    if let Some(p) = &st.page {
        for (r, line) in p.lines.iter().skip(st.scroll).take(rows).enumerate() {
            let y = y0 + r as i32 * LINE_H;
            // Le parole hanno larghezze diverse: un pezzo segue il precedente, oppure parte dalla sua colonna.
            let (mut at, mut col) = (14, 0);
            for sp in line {
                let n = sp.text.chars().count();
                let sx = if sp.col == col { at } else { at.max(14 + sp.col as i32 * fw) };
                let pre = matches!(sp.style, html::Style::Pre);
                let bold = matches!(sp.style, html::Style::Bold | html::Style::Heading(_));
                let field = matches!(sp.style, html::Style::Input(_));
                let sw = if pre || field { n as i32 * fw } else if bold { width(Font::Bold, &sp.text) } else { text_width(&sp.text) };
                (at, col) = (sx + sw, sp.col + n);
                match sp.style {
                    html::Style::Text => {
                        c.text(sx, y, &sp.text, C_TEXT());
                    }
                    html::Style::Dim => {
                        c.text(sx, y, &sp.text, C_DIM());
                    }
                    html::Style::Pre => {
                        c.mono(sx, y, &sp.text, C_PRE());
                    }
                    html::Style::Bold => {
                        c.write(Font::Bold, sx, y, &sp.text, rgb(0xFF, 0xFF, 0xFF));
                    }
                    html::Style::Heading(_) => {
                        c.write(Font::Bold, sx, y, &sp.text, acc);
                    }
                    html::Style::Link(i) => {
                        c.text(sx, y, &sp.text, C_LINK());
                        if !sp.text.trim().is_empty() {
                            c.fill(sx, y + 16, sw, 1, C_LINK());
                        }
                        hits.push(Hit { x: sx, y, w: sw, h: LINE_H, a: Action::BrLink(i) });
                    }
                    html::Style::Input(f) => {
                        let on = st.focus == Some(Focus::Field(f));
                        c.round_rect(sx, y - 1, sw, LINE_H, 4, if on { acc } else { C_BORDER() });
                        c.fill(sx + 1, y, sw - 2, LINE_H - 2, C_PANEL());
                        let v = p.forms.get(f).map(|f| f.value.clone()).unwrap_or_default();
                        let v = if on { format!("{v}_") } else { v };
                        c.text(sx + 4, y, gfx::fit_tail(&v, sw - 8), C_TEXT());
                        hits.push(Hit { x: sx, y, w: sw, h: LINE_H, a: Action::BrField(f) });
                    }
                    html::Style::Button(f) => {
                        c.round_rect(sx, y - 1, sw, LINE_H, 4, blend(C_SIDE(), acc, 90));
                        c.text(sx, y, &sp.text, rgb(0xFF, 0xFF, 0xFF));
                        hits.push(Hit { x: sx, y, w: sw, h: LINE_H, a: Action::BrSubmit(f) });
                    }
                }
            }
        }
    }

    // Immagini: possono cominciare sopra la parte visibile.
    let sy = h - STATUS_H;
    if let Some(p) = &st.page {
        c.clip = (0, TOOL_H, w, sy);
        for b in &p.blocks {
            let y = y0 + (b.line as i32 - st.scroll as i32) * LINE_H;
            if y >= sy || y + b.h as i32 <= TOOL_H {
                continue;
            }
            let x = 14 + b.col as i32 * fw;
            if let Some((_, pic)) = st.pics.iter().find(|i| p.images.get(b.image) == Some(&i.0)) {
                if (pic.w, pic.h) == (b.w, b.h) {
                    c.blit_raw(pic.px.as_ptr(), pic.w, b.w as i32, b.h as i32, x, y);
                } else {
                    let px = pic.scaled(b.w, b.h, C_SIDE());
                    c.blit_raw(px.as_ptr(), b.w, b.w as i32, b.h as i32, x, y);
                }
            }
            if let Some(l) = b.link {
                let top = y.max(TOOL_H);
                hits.push(Hit { x, y: top, w: b.w as i32, h: (y + b.h as i32).min(sy) - top, a: Action::BrLink(l) });
            }
        }
        c.clip = (0, 0, w, h);
    }

    // Barra di stato.
    c.fill(0, sy, w, STATUS_H, C_TITLE_OFF());
    let total = st.page.as_ref().map(|p| p.lines.len()).unwrap_or(0);
    let pos = if total > rows { format!("{}%", ((st.scroll + rows).min(total) * 100 / total.max(1))) } else { String::new() };
    let mut rx = w - 8;
    for (label, a) in [(crate::lingua::t("giù", "down"), Action::BrDown), (crate::lingua::t("su", "up"), Action::BrUp)] {
        let lw = text_width(label) + 12;
        rx -= lw;
        chip(c, hits, rx, sy + 5, label, a);
        rx -= 6;
    }
    rx -= text_width(&pos) + 8;
    c.text(rx, sy + 5, &pos, C_DIM());
    let (msg, col) = if st.loading { (st.status.0.clone(), C_WARN()) } else { st.status.clone() };
    c.text(10, sy + 5, &gfx::fit(Font::Ui, &msg, (rx - 20).max(20)), col);
}

/// Apre il Navigatore (dal terminale), eventualmente su un indirizzo.
pub fn open_browser(url: Option<&str>) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            let i = g.index_of(Kind::Browser);
            g.windows[i].visible = true;
            g.windows[i].stale = true;
            g.raise(i);
            if let Some(u) = url {
                g.browser.pending = Some((String::from(u), true));
            }
            DIRTY.store(true, Ordering::Release);
        }
    });
}

fn set_browser_status(text: String, color: u32) {
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            g.browser.status = (text, color);
            g.stale(Kind::Browser);
            DIRTY.store(true, Ordering::Release);
        }
    });
}

fn decode_body(body: &[u8], ctype: &str) -> String {
    let lower = ctype.to_ascii_lowercase();
    let latin = lower.contains("iso-8859") || lower.contains("windows-125") || lower.contains("latin");
    match core::str::from_utf8(body) {
        Ok(s) if !latin => String::from(s),
        _ if latin || core::str::from_utf8(body).is_err() => {
            // Se non e' UTF-8 valido, prova Latin-1 (ogni byte un carattere).
            if !latin && String::from_utf8_lossy(body).matches('\u{FFFD}').count() < 4 {
                String::from_utf8_lossy(body).into_owned()
            } else {
                body.iter().map(|&b| b as char).collect()
            }
        }
        _ => String::from_utf8_lossy(body).into_owned(),
    }
}

fn normalize(input: &str) -> String {
    let t = input.trim();
    if t.starts_with("about:") || t.starts_with("file:") || t.contains("://") {
        return String::from(t);
    }
    if t.starts_with('/') {
        return format!("file:{t}");
    }
    if t.contains(' ') || !t.contains('.') {
        return format!("{SEARCH}{}", html::urlencode(t));
    }
    format!("https://{t}")
}

/// Carica una pagina: (pagina, indirizzo finale, cifrata).
fn load(input: &str, cols: usize) -> (html::Page, String, bool, Option<(String, http::Url)>, Vec<(String, Pic)>) {
    let none = |_: &str| None;
    let url = normalize(input);
    let err_page = |title: &str, msg: &str, url: &str| -> html::Page {
        let src = format!(
            "<title>{title}</title><h1>{title}</h1><p>{msg}</p><p>Indirizzo: {url}</p><p>Se il sito usa HTTPS, puoi provare la versione semplificata: <a href=\"http://frogfind.com/read.php?a={u}\">apri con FrogFind</a>.</p><p><a href=\"{HOME}\">Torna alla pagina iniziale</a></p>",
            u = html::urlencode(url)
        );
        html::render(&src, &http::Url::parse("http://localhost/").unwrap(), cols, &none)
    };
    if url == HOME {
        return (html::render(t(HOME_HTML, HOME_HTML_EN), &http::Url::parse("https://localhost/").unwrap(), cols, &none), String::from(HOME), false, None, Vec::new());
    }
    if let Some(p) = crate::pagine::get(&url) {
        let base = http::Url::parse("https://localhost/").unwrap();
        let page = match p {
            crate::pagine::Text::Html(s) => html::render(&s, &base, cols, &none),
            crate::pagine::Text::Plain(s) => html::plain(&s, cols),
        };
        return (page, url.clone(), false, None, Vec::new());
    }
    if let Some(path) = url.strip_prefix("file:") {
        let mut base = http::Url::parse("http://localhost/").unwrap();
        base.path = html::urlpath(path);
        if pic::is_image(path) {
            let name = path.rsplit('/').next().unwrap_or("");
            let src = format!("<title>{name}</title><img src=\"{}\"><p>{name}</p>", base.path);
            return (html::render(&src, &base, cols, &none), url.clone(), false, Some((src, base)), Vec::new());
        }
        // Le licenze stanno nella raccolta delle applicazioni, che ha una sua radice.
        let data = if path.starts_with("/usr/share/") {
            crate::fs::lookup(path).and_then(|n| n.bytes().ok()).ok_or("file non trovato")
        } else {
            vfs::with(|v| v.read(path))
        };
        return match data {
            Ok(d) => {
                let s = decode_body(&d, "");
                if !path.ends_with(".html") && !path.ends_with(".htm") {
                    return (html::plain(&s, cols), url.clone(), false, None, Vec::new());
                }
                (html::render(&s, &base, cols, &none), url.clone(), false, Some((s, base)), Vec::new())
            }
            Err(e) => (err_page(t("File non trovato", "File not found"), &err(e), path), url.clone(), false, None, Vec::new()),
        };
    }
    if !net::available() {
        return (err_page(t("Nessuna rete", "No network"), t("Non ho trovato una scheda di rete compatibile. Nelle impostazioni della VM scegli una scheda Intel PRO/1000 (e1000) collegata in NAT.", "I found no compatible network card. In the VM settings choose an Intel PRO/1000 (e1000) card connected through NAT."), &url), url.clone(), false, None, Vec::new());
    }
    let mut last = 0usize;
    let r = http::get(&url, &mut |n| {
        if n / 16384 != last {
            last = n / 16384;
            set_browser_status(tf!("Ricevo... {} KB", "Receiving... {} KB", n / 1024), C_WARN());
        }
    });
    match r {
        Ok(resp) => {
            let ctype = String::from(resp.header("content-type").unwrap_or("text/html"));
            let base = http::Url::parse(&resp.url).unwrap_or_else(|_| http::Url::parse("http://localhost/").unwrap());
            let mut source = None;
            let mut pics = Vec::new();
            let mut page = if ctype.contains("html") || ctype.contains("xml") {
                let s = decode_body(&resp.body, &ctype);
                let p = html::render(&s, &base, cols, &none);
                source = Some((s, base));
                p
            } else if let (true, Ok(p)) = (ctype.starts_with("image/"), pic::decode(&resp.body)) {
                let src = format!("<title>{1}</title><img src=\"{0}\"><p>{0}</p>", resp.url, t("Immagine", "Image"));
                pics.push((resp.url.clone(), shrink(p, cols)));
                let p = render_with(&src, &base, cols, &pics);
                source = Some((src, base));
                p
            } else if ctype.starts_with("text/") || ctype.contains("json") {
                html::plain(&decode_body(&resp.body, &ctype), cols)
            } else {
                let msg = tf!("Questo indirizzo contiene un file di tipo {} ({}). Per salvarlo usa nel Terminale: scarica {} /dati/nomefile", "This address holds a file of type {} ({}). To save it, type in the Terminal: download {} /dati/filename", ctype, human(resp.body.len() as u64), resp.url);
                err_page(t("File da scaricare", "File to download"), &msg, &resp.url)
            };
            if resp.status >= 400 && page.lines.len() < 3 {
                source = None;
                page = err_page(&tf!("Errore {}", "Error {}", resp.status), &err(http::status_text(resp.status)), &resp.url);
            }
            (page, resp.url.clone(), resp.secure, source, pics)
        }
        Err(e) => (err_page(t("Pagina non raggiungibile", "Page not reachable"), &err(&e), &url), url.clone(), false, None, Vec::new()),
    }
}

fn render_with(src: &str, base: &http::Url, cols: usize, pics: &[(String, Pic)]) -> html::Page {
    html::render(src, base, cols, &|u| pics.iter().find(|p| p.0 == u).map(|p| (p.1.w, p.1.h)))
}

/// Le foto grandi si riducono subito alla larghezza della pagina, per non tenere in memoria pixel inutili.
fn shrink(p: Pic, cols: usize) -> Pic {
    let max = cols * crate::gfx::FONT_W;
    let (w, h) = if p.w > max { (max, (p.h * max / p.w).max(1)) } else { (p.w, p.h) };
    Pic { w, h, px: p.scaled(w, h, C_SIDE()).into_iter().map(|c| c | 0xFF00_0000).collect() }
}

/// Carica le immagini della pagina aperta, una alla volta, finche' non se ne chiede un'altra.
fn load_pictures() {
    const LIMIT: usize = 40;
    let req = without_interrupts(|| {
        let mut g = GUI.lock();
        let g = g.as_mut()?;
        if !core::mem::take(&mut g.browser.want_pics) {
            return None;
        }
        let i = g.index_of(Kind::Browser);
        let cols = browser_cols(&g.windows[i].content);
        let have: Vec<&String> = g.browser.pics.iter().map(|p| &p.0).collect();
        let list: Vec<String> = g.browser.page.as_ref()?.images.iter().filter(|u| !have.contains(u)).take(LIMIT).cloned().collect();
        Some((list, g.browser.current.clone(), cols))
    });
    let Some((list, page, cols)) = req else { return };
    let total = list.len();
    let mut ready = 0;
    for (k, u) in list.into_iter().enumerate() {
        set_browser_status(tf!("Immagini: {} di {}", "Images: {} of {}", k + 1, total), C_WARN());
        let data = if page.starts_with("file:") {
            http::Url::parse(&u).ok().and_then(|u| vfs::with(|v| v.read(&html::unescape(&u.path))).ok())
        } else {
            http::get(&u, &mut |_| {}).ok().filter(|r| r.status == 200).map(|r| r.body)
        };
        let p = data.and_then(|d| pic::decode(&d).ok()).map(|p| shrink(p, cols));
        // Se intanto e' stata chiesta un'altra pagina si smette.
        let go = without_interrupts(|| {
            let mut g = GUI.lock();
            let Some(g) = g.as_mut() else { return false };
            let b = &mut g.browser;
            if b.pending.is_some() || b.current != page {
                return false;
            }
            if let Some(p) = p {
                b.pics.push((u, p));
                ready += 1;
            }
            true
        });
        if !go {
            return;
        }
        if (ready > 0 && ready % 6 == 0) || k + 1 == total {
            without_interrupts(|| {
                if let Some(g) = GUI.lock().as_mut() {
                    let b = &mut g.browser;
                    if let Some((src, base)) = &b.source {
                        let mut p = render_with(src, base, cols, &b.pics);
                        if let Some(old) = b.page.take() {
                            p.forms = old.forms;
                        }
                        b.page = Some(p);
                    }
                    g.stale(Kind::Browser);
                    DIRTY.store(true, Ordering::Release);
                }
            });
        }
    }
    if total > 0 {
        set_browser_status(tf!("Pronto, {ready} immagini su {total}", "Ready, {ready} of {total} images"), C_DIM());
    }
}

/// Esegue i caricamenti chiesti dal Navigatore. Va chiamata dal ciclo principale,
/// fuori dal lock del desktop, perche' aspetta la rete.
pub fn browser_tick() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.load(Ordering::Acquire) {
        return;
    }
    let req = without_interrupts(|| {
        let mut g = GUI.lock();
        let g = g.as_mut()?;
        let (url, push) = g.browser.pending.take()?;
        let i = g.index_of(Kind::Browser);
        let cols = browser_cols(&g.windows[i].content);
        g.browser.loading = true;
        g.browser.status = (tf!("Carico {}...", "Loading {}...", gfx::fit(Font::Ui, &url, 500)), C_WARN());
        g.stale(Kind::Browser);
        DIRTY.store(true, Ordering::Release);
        Some((url, push, cols))
    });
    let Some((url, push, cols)) = req else {
        BUSY.store(true, Ordering::Release);
        load_pictures();
        BUSY.store(false, Ordering::Release);
        return;
    };
    BUSY.store(true, Ordering::Release);
    let t0 = interrupts::uptime_ms();
    let (page, final_url, secure, source, pics) = load(&url, cols);
    let ms = interrupts::uptime_ms() - t0;
    BUSY.store(false, Ordering::Release);
    without_interrupts(|| {
        if let Some(g) = GUI.lock().as_mut() {
            let b = &mut g.browser;
            if push && !b.current.is_empty() && b.current != final_url {
                b.history.push(b.current.clone());
                if b.history.len() > 50 {
                    b.history.remove(0);
                }
            }
            b.loading = false;
            b.status = (
                if page.title.is_empty() { tf!("Pronto ({} ms)", "Ready ({} ms)", ms) } else { format!("{} ({} ms)", page.title, ms) },
                C_DIM(),
            );
            b.current = final_url.clone();
            b.address = final_url;
            b.secure = secure;
            b.want_pics = source.is_some();
            b.source = source;
            b.pics = pics;
            b.page = Some(page);
            b.scroll = 0;
            b.focus = None;
            g.stale(Kind::Browser);
            DIRTY.store(true, Ordering::Release);
        }
    });
}
