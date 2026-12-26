//! Prova sul computer: che cosa funziona in questa macchina, visto dal sistema e detto da chi la usa.
//! Ne esce un resoconto che si rilegge tutto prima di mandarlo.

use super::*;
use crate::gfx::Icon;
use crate::lingua::t;

pub const SIZE: (i32, i32) = (760, 588);
const ROW: i32 = 46;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Re {
    /// Domanda, risposta.
    Say(usize, bool),
    Sound,
    Sleep,
    Light(bool),
    Prepare,
    Devices,
}

/// Le domande a cui il sistema non puo' rispondere da solo.
const SCREEN: usize = 0;
const HANDS: usize = 1;
const SOUND: usize = 2;
const LIGHT: usize = 3;
const SLEEP: usize = 4;
const ASKED: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sight {
    Good,
    Bad,
    /// Non c'e', e puo' essere giusto cosi'.
    None,
}

#[derive(Clone)]
struct Row {
    icon: Icon,
    name: &'static str,
    found: String,
    sight: Sight,
    ask: Option<(usize, &'static str)>,
}

#[derive(Clone, Default)]
pub struct Look {
    model: String,
    rows: Vec<Row>,
    /// La parte tecnica del resoconto.
    detail: String,
}

#[derive(Default)]
pub struct State {
    look: Look,
    said: [Option<bool>; ASKED],
    pub at: u64,
}

/// Guarda il computer. Fuori dal blocco del desktop: qualche risposta arriva dal nucleo.
pub fn look() -> Look {
    let e = crate::energia::state();
    let wifi = crate::schede::wifi();
    let net = crate::net::status();
    let sound = crate::audio::name();
    let (list, missing) = periferiche::inventory();
    let screen = without_interrupts(|| *finestre::SCREEN.lock());
    let disks: Vec<String> = crate::ide::DRIVES.lock().iter().filter(|d| d.kind != crate::ide::Kind::Atapi).map(|d| format!("{} ({}{})", d.model.trim(), human(d.sectors * 512), if d.usb.is_some() { ", USB" } else { "" })).collect();
    let row = |icon, name, found: String, sight, ask| Row { icon, name, found, sight, ask };
    let mut rows = alloc::vec![
        row(Icon::Palette, t("Schermo", "Display"), format!("{} × {}", screen.0, screen.1), Sight::Good, Some((SCREEN, t("Si vede bene?", "Does it look right?")))),
        row(Icon::Text, t("Tastiera e puntatore", "Keyboard and pointer"), if e.pads > 0 { t("Touchpad di precisione", "Precision touchpad").into() } else if e.screens > 0 { t("Schermo che si tocca", "Touch screen").into() } else { t("Collegamento normale", "Standard connection").into() }, Sight::Good, Some((HANDS, t("Rispondono bene?", "Do they respond well?")))),
        row(Icon::Disk, t("Dischi", "Disks"), if disks.is_empty() { t("Nessun disco trovato", "No disk found").into() } else { disks.join(", ") }, if disks.is_empty() { Sight::Bad } else { Sight::Good }, None),
    ];
    // Il Wi-Fi e' una scheda di rete come le altre: qui la rete e' quella col cavo.
    let wired = net.as_ref().filter(|n| !n.nic.starts_with("Wi-Fi"));
    rows.push(match wired {
        Some(n) => row(Icon::Cable, t("Rete via cavo", "Wired network"), format!("{}: {}", n.nic, if !n.link { t("cavo staccato", "cable unplugged") } else if n.ip.is_some() { t("collegata", "connected") } else { t("aspetta un indirizzo", "waiting for an address") }), Sight::Good, None),
        None => row(Icon::Cable, t("Rete via cavo", "Wired network"), t("Nessuna scheda in uso", "No card in use").into(), Sight::None, None),
    });
    rows.push(match &wifi {
        Some(w) if !w.driver.is_empty() => row(
            Icon::Wifi,
            "Wi-Fi",
            if w.state == "collegata" { tf!("{}: collegato", "{}: connected", w.driver) } else if w.found.is_empty() { tf!("{}: ancora nessuna rete trovata", "{}: no networks found yet", w.driver) } else { tf!("{}: reti trovate {}", "{}: networks found {}", w.driver, w.found.len()) },
            if w.found.is_empty() && w.state != "collegata" { Sight::Bad } else { Sight::Good },
            None,
        ),
        Some(w) if w.starting => row(Icon::Wifi, "Wi-Fi", t("Si prepara…", "Getting ready…").into(), Sight::None, None),
        Some(_) => row(Icon::Wifi, "Wi-Fi", t("La scheda c'è ma non parte", "The card is there but does not start").into(), Sight::Bad, None),
        None => row(Icon::Wifi, "Wi-Fi", t("Nessuna scheda che sappiamo usare", "No card that we can use").into(), Sight::None, None),
    });
    rows.push(match sound {
        Some(n) => row(Icon::Sound, t("Suono", "Sound"), n, Sight::Good, Some((SOUND, t("Senti due note?", "Do you hear two notes?")))),
        None => row(Icon::Sound, t("Suono", "Sound"), t("Nessuna scheda che sappiamo usare", "No card that we can use").into(), Sight::Bad, None),
    });
    let battery = crate::energia::line();
    if e.batteries.iter().any(|b| b.state >= 0) {
        rows.push(row(Icon::Battery, t("Batteria", "Battery"), battery, Sight::Good, None));
    }
    if e.open.is_some() || e.light >= 0 || e.batteries.iter().any(|b| b.state >= 0) {
        rows.push(row(Icon::Sun, t("Luminosità", "Brightness"), match e.how.as_str() {
            _ if e.light < 0 => t("Regolata dal sistema, senza comando dello schermo", "Set by the system, the screen has no control").into(),
            how => format!("{} % ({how})", e.light),
        }, Sight::Good, Some((LIGHT, t("Cambia?", "Does it change?")))));
    }
    rows.push(row(Icon::Lock, t("Sospensione", "Sleep"), t("Un tasto o il pulsante di accensione la sveglia", "A key or the power button wakes it").into(), Sight::Good, Some((SLEEP, t("Si è risvegliato?", "Did it wake up?")))));
    rows.push(row(Icon::Gear, t("Periferiche", "Devices"), match missing {
        0 => t("Tutte hanno il loro driver", "All have their driver").into(),
        n => tf!("Senza driver: {}", "Without a driver: {}", n),
    }, if missing == 0 { Sight::Good } else { Sight::Bad }, None));

    let m = crate::modello::get();
    let mut d = String::new();
    for (k, v) in [
        (t("Computer", "Computer"), crate::modello::line()),
        (t("Scheda madre", "Motherboard"), m.board),
        ("BIOS", m.bios),
        (t("Avvio", "Started"), format!("{}, {}", if *install::UEFI.lock() { "UEFI" } else { "BIOS" }, if vfs::with(|v| v.installed) { t("dal disco", "from the disk") } else { t("da CD o chiavetta", "from CD or USB stick") })),
        (t("Processore", "Processor"), format!("{}, {} core, {} MHz", crate::proc::cpu().1, crate::gdt::NCPU.load(Ordering::Relaxed), crate::time::mhz())),
        (t("Memoria", "Memory"), format!("{} MiB", crate::memory::STATS.lock().total_usable / 1024 / 1024)),
    ] {
        if !v.is_empty() {
            d += &format!("{k}: {v}\n");
        }
    }
    d += &format!("\n{list}");
    if !e.notes.is_empty() {
        d += &format!("\n{}\n", t("Firmware", "Firmware"));
        for n in e.notes.iter().take(40) {
            d += &format!("  {n}\n");
        }
    }
    Look { model: crate::modello::line(), rows, detail: d }
}

impl State {
    /// Il resoconto intero. Niente nomi di reti, indirizzi, numeri di serie o documenti.
    fn text(&self) -> String {
        let mut s = format!("Universal OS {} - {}\n\n", install::VERSION, t("Prova sul computer", "Computer check"));
        for r in &self.look.rows {
            let no = r.ask.is_some_and(|(i, _)| self.said[i] == Some(false));
            let mark = match r.sight {
                Sight::Bad => "!",
                _ if no => "!",
                Sight::Good => "+",
                Sight::None => "-",
            };
            s += &format!("[{mark}] {}: {}", r.name, r.found);
            if let Some((i, q)) = r.ask {
                s += &format!(". {q} {}", match self.said[i] {
                    Some(true) => t("Sì", "Yes"),
                    Some(false) => "No",
                    None => t("Senza risposta", "Not answered"),
                });
            }
            s.push('\n');
        }
        s.push('\n');
        s += &self.look.detail;
        if s.len() > 12_000 {
            let mut n = 12_000;
            while !s.is_char_boundary(n) {
                n -= 1;
            }
            s.truncate(n);
            s += "\n…\n";
        }
        s
    }
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let head = if st.look.model.is_empty() { t("Il tuo computer", "Your computer") } else { &st.look.model };
    c.write(Font::Bold, 24, 16, &gfx::fit(Font::Bold, head, w - 48), C_TEXT());
    c.text(24, 36, t("Prova quello che ti serve e rispondi: il disco del computer non viene toccato.", "Try what you need and answer: the computer's disk is not touched."), C_DIM());
    let mut y = 66;
    for r in &st.look.rows {
        let said = r.ask.and_then(|(i, _)| st.said[i]);
        let color = match (r.sight, said) {
            (Sight::Bad, _) | (_, Some(false)) => C_WARN(),
            (Sight::None, _) => C_DIM(),
            (_, None) if r.ask.is_some() => C_DIM(),
            _ => C_OK(),
        };
        c.round_rect(16, y, w - 32, ROW - 4, 8, C_SIDE());
        c.circle(32 * 4, (y + 21) * 4, 4 * 4, 0, color);
        c.icon(r.icon, 46, y + 9, settings::accent());
        // Da destra: risposte, domanda, prova.
        let mut x = w - 28;
        if let Some((i, q)) = r.ask {
            for (s, v) in [("No", false), (t("Sì", "Yes"), true)] {
                x -= text_width(s) + 20;
                button(c, hits, x, y + 8, s, Action::Report(Re::Say(i, v)), said == Some(v));
                x -= 6;
            }
            x -= text_width(q) + 6;
            c.text(x, y + 13, q, C_TEXT());
            x -= 12;
            let l: &[(&str, Re)] = match i {
                SOUND => &[(t("Suona", "Play"), Re::Sound)],
                SLEEP => &[(t("Sospendi", "Sleep"), Re::Sleep)],
                LIGHT => &[("+", Re::Light(true)), ("-", Re::Light(false))],
                _ => &[],
            };
            for (s, a) in l {
                x -= text_width(s) + 20;
                button(c, hits, x, y + 8, s, Action::Report(*a), false);
                x -= 6;
            }
        } else if r.sight == Sight::Bad && matches!(r.icon, Icon::Gear) {
            let s = t("Quali?", "Which?");
            x -= text_width(s) + 20;
            button(c, hits, x, y + 8, s, Action::Report(Re::Devices), false);
        }
        c.write(Font::Bold, 80, y + 4, r.name, C_TEXT());
        c.write(Font::Small, 80, y + 22, &gfx::fit(Font::Small, &r.found, x - 92), C_DIM());
        y += ROW;
    }
    let bw = big_button(c, hits, 16, h - 50, t("Prepara il resoconto", "Prepare the report"), Action::Report(Re::Prepare), true);
    c.write(Font::Small, 30 + bw, h - 45, t("Lo rileggi tutto prima di decidere se mandarlo.", "You read all of it before deciding whether to send it."), C_TEXT());
    c.write(Font::Small, 30 + bw, h - 29, t("Non contiene nomi di reti, numeri di serie o documenti.", "It has no network names, serial numbers or documents."), C_DIM());
}

impl Gui {
    pub(super) fn report_act(&mut self, a: Re) {
        match a {
            Re::Say(i, v) => {
                let s = &mut self.trial.said[i];
                *s = if *s == Some(v) { None } else { Some(v) };
            }
            Re::Sound => crate::audio::chime(),
            Re::Sleep => self.energy_act(energia::En::Sleep),
            Re::Light(up) => self.light_step(up),
            Re::Devices => self.show(Kind::Devices),
            Re::Prepare => {
                let text = self.trial.text();
                let model = self.trial.look.model.clone();
                self.feedback_trial(text, &model);
            }
        }
        self.stale(Kind::Trial);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn trial_look(&mut self, l: Look) {
        self.trial.look = l;
        self.stale(Kind::Trial);
        self.damage_window(Kind::Trial);
    }
}
