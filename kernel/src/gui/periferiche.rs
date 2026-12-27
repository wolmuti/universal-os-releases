//! Gestione periferiche: che cosa c'e' nel computer, chi lo fa funzionare e che cosa resta senza driver.

use super::*;
use crate::gfx::{Font, Icon};
use crate::lingua::t;
use crate::pci::Device;
use crate::usb;

pub const SIZE: (i32, i32) = (860, 560);
const RIGHT: i32 = 330;
const ROW: i32 = 28;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pe {
    Pick(usize),
    Fold(usize),
    Missing,
    Refresh,
    /// Una pagina del Pannello di controllo.
    Panel(usize),
    /// La pagina Bluetooth del Pannello.
    Blue,
    Save,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Health {
    /// Un nostro driver se ne occupa.
    Good,
    /// Nessun driver: non funziona.
    Missing,
    /// Fa parte della scheda madre e lavora da sola.
    Plain,
}

struct Item {
    group: usize,
    name: String,
    health: Health,
    driver: String,
    /// Righe in piu': (voce, valore).
    facts: Vec<(&'static str, String)>,
    note: &'static str,
    /// Finestra o pagina da cui si regola.
    open: Option<(&'static str, Action)>,
}

#[derive(Default)]
pub struct State {
    items: Vec<Item>,
    sel: Option<usize>,
    /// Gruppi chiusi, un bit ciascuno.
    folded: u32,
    only_missing: bool,
    scroll: usize,
    /// Righe in tutto e quante ne stanno.
    rows: core::cell::Cell<(usize, usize)>,
    message: (String, bool),
}

const GROUPS: [((&str, &str), Icon); 10] = [
    (("Dischi e lettori", "Disks and drives"), Icon::Disk),
    (("Schede di rete", "Network cards"), Icon::Cable),
    (("Wi-Fi e Bluetooth", "Wi-Fi and Bluetooth"), Icon::Wifi),
    (("Schermo", "Display"), Icon::Palette),
    (("Suono", "Sound"), Icon::Sound),
    (("Tastiere e mouse", "Keyboards and mice"), Icon::Text),
    (("Dispositivi USB", "USB devices"), Icon::Share),
    (("Stampanti", "Printers"), Icon::Printer),
    (("Controller", "Controllers"), Icon::Gear),
    (("Scheda madre", "Motherboard"), Icon::Calc),
];
const DISKS: usize = 0;
const WIRED: usize = 1;
const RADIO: usize = 2;
const SCREEN: usize = 3;
const AUDIO: usize = 4;
const INPUT: usize = 5;
const USB: usize = 6;
const PRINT: usize = 7;
const CONTROL: usize = 8;
const BOARD: usize = 9;

fn maker(v: u16) -> &'static str {
    match v {
        0x8086 => "Intel",
        0x1022 | 0x1002 => "AMD",
        0x10DE => "NVIDIA",
        0x10EC | 0x0BDA => "Realtek",
        0x14E4 | 0x0A5C => "Broadcom",
        0x168C | 0x17CB | 0x1969 | 0x0CF3 => "Qualcomm Atheros",
        0x14C3 | 0x0E8D => "MediaTek",
        0x1814 | 0x148F => "Ralink",
        0x11AB | 0x1B4B => "Marvell",
        0x10B7 => "3Com",
        0x1AF4 => "virtio (Red Hat)",
        0x1B36 | 0x1234 => "QEMU",
        0x15AD => "VMware",
        0x80EE => "VirtualBox",
        0x144D | 0x04E8 => "Samsung",
        0x15B7 | 0x0781 => "SanDisk",
        0x1C5C => "SK hynix",
        0x1344 | 0x0634 => "Micron",
        0x126F => "Silicon Motion",
        0x1987 | 0x13FE => "Phison",
        0x2646 | 0x0951 => "Kingston",
        0x1106 => "VIA",
        0x1039 => "SiS",
        0x197B => "JMicron",
        0x1B21 | 0x174C => "ASMedia",
        0x1912 => "Renesas",
        0x1033 => "NEC",
        0x104C => "Texas Instruments",
        0x106B | 0x05AC => "Apple",
        0x046D => "Logitech",
        0x045E => "Microsoft",
        0x413C | 0x1028 => "Dell",
        0x03F0 | 0x103C => "HP",
        0x04F9 => "Brother",
        0x04B8 => "Epson",
        0x04A9 => "Canon",
        0x0B95 => "ASIX",
        0x0627 => "QEMU",
        _ => "",
    }
}

fn pci_item(d: &Device) -> Item {
    use Health::*;
    let interface = (crate::pci::read32(d, 8) >> 8) as u8;
    let s = |k: &str| String::from(k);
    let settings = |k: usize| Some((t("Apri le impostazioni", "Open settings"), Action::Devices(Pe::Panel(k))));
    // (gruppo, che cos'e', driver, nota, dove si regola)
    let (group, what, driver, note, open): (usize, String, Option<String>, &str, _) = match (d.class, d.subclass) {
        (1, 1) => (CONTROL, s("Controller IDE"), Some(s("IDE")), "", None),
        (1, 6) => (CONTROL, s("Controller SATA (AHCI)"), Some(s("AHCI")), "", None),
        (1, 8) => (CONTROL, s("Controller NVMe"), Some(s("NVMe")), "", None),
        (1, 4) => (CONTROL, s("Controller RAID"), None, t("Nelle impostazioni del BIOS scegli AHCI al posto di RAID (RST o VMD): i dischi compariranno.", "In the BIOS settings choose AHCI instead of RAID (RST or VMD): the disks will show up."), None),
        (1, _) => {
            let ok = matches!(d.vendor, 0x1AF4 | 0x15AD) || (d.vendor, d.device) == (0x104B, 0x1040);
            (CONTROL, s("Controller SCSI"), ok.then(|| s("SCSI")), "", None)
        }
        (2, 0x80) => (RADIO, s(t("Scheda Wi-Fi", "Wi-Fi card")), crate::schede::driver(d), "", None),
        (2, _) => (WIRED, s(t("Scheda di rete", "Network card")), crate::nic::supported(d).map(String::from), "", settings(pannello::NETWORK)),
        (0x0D, 0x11) => (RADIO, s("Bluetooth"), None, "", None),
        (0x0D, _) => (RADIO, s(t("Scheda Wi-Fi", "Wi-Fi card")), None, "", None),
        (3, _) => (SCREEN, s(t("Scheda video", "Graphics card")), Some(s(t("Schermo generico", "Generic display"))), t("Funziona per il desktop e i video. La grafica 3D la calcola il processore.", "Works for the desktop and videos. 3D graphics are computed by the processor."), settings(6)),
        (4, 0 | 1 | 3) => (AUDIO, s(t("Scheda audio", "Sound card")), crate::audio::name(), "", settings(pannello::SOUND)),
        (4, _) => (AUDIO, s(t("Dispositivo multimediale", "Multimedia device")), None, "", None),
        (0x0C, 3) => {
            let k = match interface {
                0x00 => "USB 1 (UHCI)",
                0x10 => "USB 1 (OHCI)",
                0x20 => "USB 2 (EHCI)",
                0x30 => "USB 3 (xHCI)",
                _ => "",
            };
            (CONTROL, format!("Controller {}", if k.is_empty() { "USB" } else { k }), (!k.is_empty()).then(|| s("USB")), "", None)
        }
        (0x0C, 5) => (BOARD, s("SMBus"), Some(String::new()), "", None),
        (6, 0) => (BOARD, s(t("Ponte del processore", "Processor bridge")), Some(String::new()), "", None),
        (6, 1) => (BOARD, s(t("Ponte ISA o LPC", "ISA or LPC bridge")), Some(String::new()), "", None),
        (6, 4) => (BOARD, s(t("Ponte PCI", "PCI bridge")), Some(String::new()), "", None),
        (5 | 6 | 8 | 0x0B, _) => (BOARD, s(t("Componente del chipset", "Chipset component")), Some(String::new()), "", None),
        _ => (BOARD, s(t("Componente sconosciuto", "Unknown component")), None, "", None),
    };
    let m = maker(d.vendor);
    let health = match &driver {
        None => Missing,
        Some(x) if x.is_empty() => Plain,
        _ => Good,
    };
    let radio = t("Queste radio non hanno ancora un driver: funzionano quelle collegate in USB, che sono quasi tutte.", "These radios have no driver yet: the ones connected over USB work, and almost all are.");
    Item {
        group,
        name: if m.is_empty() { what } else { format!("{m}, {}", lower(&what)) },
        health,
        driver: driver.unwrap_or_default(),
        facts: alloc::vec![
            (t("Produttore", "Manufacturer"), if m.is_empty() { format!("{:04x}", d.vendor) } else { m.into() }),
            (t("Codice", "Code"), format!("PCI {:04x}:{:04x}", d.vendor, d.device)),
            (t("Posizione", "Location"), format!("{:02x}:{:02x}.{}", d.bus, d.dev, d.func)),
        ],
        note: match (group == RADIO, d.class) {
            (true, 2) if health == Good => t("Guidata dal driver originale di Linux.", "Run by the original Linux driver."),
            (true, 2) => t("Non c'è un driver per questa scheda, oppure la scheda non risponde.", "There is no driver for this card, or the card does not respond."),
            (true, _) => radio,
            _ => note,
        },
        open,
    }
}

/// Minuscola la prima lettera, se non e' una sigla.
fn lower(s: &str) -> String {
    let mut c = s.chars();
    match (c.next(), c.clone().next()) {
        (Some(a), Some(b)) if b.is_lowercase() && !s.starts_with("Bluetooth") => a.to_lowercase().chain(c).collect(),
        _ => s.into(),
    }
}

fn usb_item(d: &usb::Info) -> Item {
    use Health::*;
    let has = |c: u8| d.faces.iter().any(|f| f.0 == c);
    let disk = crate::ide::DRIVES.lock().iter().any(|x| x.usb.is_some_and(|h| h == d.handle));
    let mut note = "";
    let mut open = None;
    let (group, driver): (usize, Option<&str>) = if d.hub {
        (USB, Some("USB"))
    } else if d.inputs > 0 {
        (INPUT, Some("USB HID"))
    } else if has(8) || disk {
        open = Some((t("Apri Utilità disco", "Open Disk utility"), Action::Open(Kind::Disks)));
        (USB, disk.then_some(t("Disco USB", "USB disk")))
    } else if d.faces.iter().any(|f| matches!(f, (2, 6 | 0x0D))) || d.ids.0 == 0x0B95 {
        (WIRED, Some(t("Rete USB", "USB network")))
    } else if has(7) {
        open = Some((t("Apri le stampanti", "Open printers"), Action::Devices(Pe::Panel(pannello::PRINTERS))));
        (PRINT, Some(t("Stampante USB", "USB printer")))
    } else if has(0x0E) {
        let known = usb::occhio::list().iter().any(|e| e.dev == d.handle);
        if known {
            open = Some((t("Apri Fotocamera", "Open Camera"), Action::Open(Kind::Camera)));
        } else {
            note = t("Questa webcam non usa il collegamento comune a quasi tutte (UVC).", "This webcam does not use the connection common to almost all of them (UVC).");
        }
        (USB, known.then_some(t("Webcam USB", "USB webcam")))
    } else if has(1) {
        note = t("Le schede audio e le cuffie USB non sono ancora gestite.", "USB sound cards and headsets are not supported yet.");
        (AUDIO, None)
    } else if usb::radio::ours(d.handle) {
        let ready = crate::dente::legame::view().is_some();
        if !ready {
            note = t("La radio non ha ancora risposto ai driver.", "The radio has not answered the drivers yet.");
        }
        open = Some((t("Apri il Bluetooth", "Open Bluetooth"), Action::Devices(Pe::Blue)));
        (RADIO, ready.then_some("Bluetooth"))
    } else if has(0xE0) {
        (RADIO, None)
    } else if has(3) {
        (INPUT, None)
    } else {
        (USB, None)
    };
    let m = maker(d.ids.0);
    let mut facts = alloc::vec![(t("Codice", "Code"), format!("USB {:04x}:{:04x}", d.ids.0, d.ids.1)), (t("Velocità", "Speed"), d.speed.into())];
    if !m.is_empty() {
        facts.insert(0, (t("Produttore", "Manufacturer"), m.into()));
    }
    let name = if d.hub && d.name.contains(':') { t("Presa multipla USB", "USB hub").into() } else { d.name.clone() };
    Item { group, name, health: if driver.is_some() { Good } else { Missing }, driver: driver.unwrap_or("").into(), facts, note, open }
}

fn scan() -> Vec<Item> {
    let mut l: Vec<Item> = crate::pci::scan().iter().map(pci_item).collect();
    l.extend(usb::list().iter().map(usb_item));
    for d in crate::ide::DRIVES.lock().iter() {
        let cd = d.kind == crate::ide::Kind::Atapi;
        let mut facts = alloc::vec![(t("Collegamento", "Connection"), if d.usb.is_some() { "USB".into() } else { String::from(d.bus_name()) })];
        if !cd {
            facts.push((t("Misura", "Size"), human(d.sectors * 512)));
        }
        let m = d.model.trim();
        l.push(Item {
            group: DISKS,
            name: if m.is_empty() { if cd { t("Lettore CD e DVD", "CD and DVD drive").into() } else { t("Disco", "Disk").into() } } else { m.into() },
            health: Health::Good,
            driver: d.bus_name().into(),
            facts,
            note: "",
            open: (!cd).then(|| (t("Apri Utilità disco", "Open Disk utility"), Action::Open(Kind::Disks))),
        });
    }
    if !l.iter().any(|i| i.group == INPUT && i.health == Health::Good) {
        l.push(Item { group: INPUT, name: t("Tastiera e mouse integrati", "Built-in keyboard and mouse").into(), health: Health::Good, driver: "PS/2".into(), facts: Vec::new(), note: "", open: None });
    }
    l.sort_by_key(|i| (i.group, i.health != Health::Missing));
    l
}

/// L'elenco come testo e quante sono senza driver.
pub fn inventory() -> (String, usize) {
    let s = State { items: scan(), ..Default::default() };
    (s.text(), s.missing())
}

enum Line {
    Head(usize, usize),
    Row(usize),
}

impl State {
    pub fn reload(&mut self) {
        let old = self.sel.and_then(|i| self.items.get(i)).map(|i| i.name.clone());
        self.items = scan();
        self.sel = old.and_then(|n| self.items.iter().position(|i| i.name == n)).or_else(|| self.items.iter().position(|i| i.health == Health::Missing)).or((!self.items.is_empty()).then_some(0));
        self.scroll = self.scroll.min(self.lines().len().saturating_sub(self.rows.get().1.max(1)));
    }

    fn missing(&self) -> usize {
        self.items.iter().filter(|i| i.health == Health::Missing).count()
    }

    fn lines(&self) -> Vec<Line> {
        let mut out = Vec::new();
        for g in 0..GROUPS.len() {
            let l: Vec<usize> = self.items.iter().enumerate().filter(|(_, i)| i.group == g && (!self.only_missing || i.health == Health::Missing)).map(|(k, _)| k).collect();
            if l.is_empty() {
                continue;
            }
            out.push(Line::Head(g, l.len()));
            if self.folded & 1 << g == 0 {
                out.extend(l.into_iter().map(Line::Row));
            }
        }
        out
    }

    /// L'elenco come testo, da salvare o mandare a chi aiuta. Niente numeri di serie.
    fn text(&self) -> String {
        let mut s = format!("Universal OS {} - {}\n", install::VERSION, t("Gestione periferiche", "Device manager"));
        for (g, ((it, en), _)) in GROUPS.iter().enumerate() {
            for (k, i) in self.items.iter().filter(|i| i.group == g).enumerate() {
                if k == 0 {
                    s += &format!("\n{}\n", t(it, en));
                }
                let facts: Vec<String> = i.facts.iter().map(|(a, b)| format!("{a}: {b}")).collect();
                s += &format!("  {} [{}] {}\n", i.name, state(i).0, facts.join(", "));
            }
        }
        s
    }
}

fn state(i: &Item) -> (&'static str, u32) {
    match i.health {
        Health::Good => (t("Driver attivo", "Driver active"), C_OK()),
        Health::Missing => (t("Manca il driver", "Driver missing"), C_WARN()),
        Health::Plain => (t("Non serve un driver", "No driver needed"), C_DIM()),
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    let side = w - RIGHT;
    c.fill(0, 0, w, h, C_PANEL());
    c.fill(side, 0, RIGHT, h, C_SIDE());
    let n = st.missing();
    let head = match n {
        0 => String::from(t("Tutto ha il suo driver", "Everything has its driver")),
        1 => t("Un dispositivo è senza driver", "One device has no driver").into(),
        n => tf!("{} dispositivi sono senza driver", "{} devices have no driver", n),
    };
    c.write(Font::Bold, 20, 16, &head, if n == 0 { C_OK() } else { C_WARN() });
    if n > 0 || st.only_missing {
        let label = if st.only_missing { t("Mostra tutti", "Show all") } else { t("Solo questi", "Only these") };
        chip(c, hits, side - 32 - text_width(label), 16, label, Action::Devices(Pe::Missing));
    }
    let (top, bottom) = (46, h - 52);
    let lines = st.lines();
    let fit = ((bottom - top) / ROW).max(1) as usize;
    st.rows.set((lines.len(), fit));
    for (k, l) in lines.iter().skip(st.scroll).take(fit).enumerate() {
        let y = top + k as i32 * ROW;
        match l {
            Line::Head(g, n) => {
                let ((it, en), icon) = GROUPS[*g];
                c.icon(icon, 14, y + 2, acc);
                c.write(Font::Bold, 46, y + 6, t(it, en), C_TEXT());
                let s = if st.folded & 1 << g != 0 { format!("{n}  +") } else { format!("{n}") };
                c.write(Font::Small, side - 26 - gfx::width(Font::Small, &s), y + 8, &s, C_DIM());
                hits.push(Hit { x: 8, y, w: side - 16, h: ROW, a: Action::Devices(Pe::Fold(*g)) });
            }
            Line::Row(i) => {
                let it = &st.items[*i];
                if st.sel == Some(*i) {
                    c.round_rect(38, y + 1, side - 54, ROW - 2, 6, blend(C_PANEL(), acc, 50));
                }
                c.circle(51 * 4, (y + 14) * 4, 4 * 4, 0, state(it).1);
                c.text(64, y + 6, &gfx::fit(Font::Ui, &it.name, side - 90), C_TEXT());
                hits.push(Hit { x: 38, y, w: side - 54, h: ROW, a: Action::Devices(Pe::Pick(*i)) });
            }
        }
    }
    if lines.len() > fit {
        let (track, total) = (bottom - top, lines.len() as i32);
        let bar = (track * fit as i32 / total).max(24);
        let y = top + (track - bar) * st.scroll as i32 / (total - fit as i32).max(1);
        c.round_rect(side - 8, y, 4, bar, 2, C_BORDER());
    }
    let bw = button(c, hits, 20, h - 38, t("Cerca di nuovo", "Look again"), Action::Devices(Pe::Refresh), true);
    let bw = bw + 8 + button(c, hits, 28 + bw, h - 38, t("Salva l'elenco", "Save the list"), Action::Devices(Pe::Save), false);
    if !st.message.0.is_empty() {
        c.write(Font::Small, 32 + bw, h - 32, &gfx::fit(Font::Small, &st.message.0, side - bw - 50), if st.message.1 { C_OK() } else { C_ERR() });
    }

    let Some(i) = st.sel.and_then(|i| st.items.get(i)) else { return };
    let (x, maxw) = (side + 22, RIGHT - 44);
    c.icon(GROUPS[i.group].1, x, 20, acc);
    let mut y = sentence(c, hits, x, 54, maxw, &[(&i.name, None)], C_TEXT()) + 4;
    let (s, color) = state(i);
    c.circle((x + 5) * 4, (y + 9) * 4, 5 * 4, 0, color);
    c.write(Font::Bold, x + 18, y, s, color);
    y += 32;
    if !i.driver.is_empty() {
        y = fact(c, x, y, maxw, "Driver", &i.driver);
    }
    for (k, v) in &i.facts {
        y = fact(c, x, y, maxw, k, v);
    }
    y += 10;
    let note = if i.note.is_empty() && i.health == Health::Missing { t("Non c'è ancora un driver per questo modello. Salva l'elenco e mandacelo con Invia feedback: ci dice quali driver scrivere per primi.", "There is no driver for this model yet. Save the list and send it with Send feedback: it tells us which drivers to write first.") } else { i.note };
    if !note.is_empty() {
        y = sentence(c, hits, x, y, maxw, &[(note, None)], C_DIM()) + 8;
    }
    if let Some((label, a)) = i.open {
        button(c, hits, x, y, label, a, false);
    }
}

fn fact(c: &mut Canvas, x: i32, y: i32, maxw: i32, k: &str, v: &str) -> i32 {
    c.write(Font::Small, x, y, k, C_DIM());
    c.text(x, y + 16, &gfx::fit(Font::Ui, v, maxw), C_TEXT());
    y + 42
}

impl Gui {
    pub(super) fn devices_open(&mut self) {
        self.devices.message.0.clear();
        self.devices.reload();
    }

    pub(super) fn devices_changed(&mut self) {
        if self.windows[self.index_of(Kind::Devices)].visible {
            self.devices.reload();
            self.stale(Kind::Devices);
        }
    }

    pub(super) fn devices_scroll(&mut self, by: i32) {
        let (n, fit) = self.devices.rows.get();
        self.devices.scroll = (self.devices.scroll as i32 - by).clamp(0, n.saturating_sub(fit) as i32) as usize;
        self.stale(Kind::Devices);
    }

    pub(super) fn devices_act(&mut self, a: Pe) {
        let s = &mut self.devices;
        s.message.0.clear();
        match a {
            Pe::Panel(k) => {
                self.panel_section(k);
                return self.show(Kind::Panel);
            }
            Pe::Blue => {
                self.panel_section(pannello::NETWORK);
                self.panel.net_tab = 2;
                return self.show(Kind::Panel);
            }
            Pe::Pick(i) => s.sel = Some(i),
            Pe::Fold(g) => s.folded ^= 1 << g,
            Pe::Missing => (s.only_missing, s.scroll, s.folded) = (!s.only_missing, 0, 0),
            Pe::Refresh => {
                s.reload();
                s.message = (t("Elenco aggiornato.", "List updated.").into(), true);
            }
            Pe::Save => {
                let p = "/dati/Documenti/Periferiche.txt";
                let text = s.text();
                s.message = match vfs::with(|v| v.write(p, text.as_bytes())) {
                    Ok(_) => (t("Salvato in Documenti.", "Saved in Documents.").into(), true),
                    Err(e) => (err(e), false),
                };
            }
        }
        self.devices.scroll = self.devices.scroll.min(self.devices.lines().len().saturating_sub(1));
        self.stale(Kind::Devices);
        DIRTY.store(true, Ordering::Release);
    }
}
