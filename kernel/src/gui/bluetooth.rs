//! La pagina Bluetooth del Pannello: ricerca, abbinamento e dispositivi.

use super::*;
use super::dialogo::Dialog;
use crate::dente::Addr;
use crate::dente::legame::{self, Device, Question, View, What};
use crate::gfx::Icon;
use crate::lingua::{err, t};

const ROW: i32 = 44;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bl {
    Power(bool),
    Seek,
    Pair(Addr),
    Connect(Addr),
    Leave(Addr),
    Stop(Addr),
    Forget(Addr),
    Yes,
    No,
    Number,
}

fn kind(w: What) -> (Icon, &'static str) {
    match w {
        What::Keyboard => (Icon::Text, t("Tastiera", "Keyboard")),
        What::Mouse => (Icon::Bluetooth, "Mouse"),
        What::Input => (Icon::Text, t("Tastiera o telecomando", "Keyboard or remote")),
        What::Audio => (Icon::Sound, t("Cuffie o cassa", "Headphones or speaker")),
        What::Phone => (Icon::Bluetooth, t("Telefono", "Phone")),
        What::Computer => (Icon::Bluetooth, "Computer"),
        What::Other => (Icon::Bluetooth, t("Dispositivo", "Device")),
    }
}

fn state(d: &Device) -> (String, u32) {
    if !d.error.is_empty() && !d.busy && !d.works {
        let e = err(d.error);
        let mut c = e.chars();
        return (c.next().map(|x| x.to_uppercase().chain(c).collect()).unwrap_or_default(), C_WARN());
    }
    let (_, k) = kind(d.what);
    let s = if d.busy && !d.paired {
        t("Abbino…", "Pairing…")
    } else if d.busy {
        t("Mi collego…", "Connecting…")
    } else if d.works {
        return (tf!("{k}, collegato", "{k}, connected"), C_OK());
    } else if d.paired {
        return (tf!("{k}, abbinato ma non collegato", "{k}, paired but not connected"), C_DIM());
    } else {
        k
    };
    (s.into(), C_DIM())
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, mut y: i32, w: i32, v: &View) {
    let label = if v.on { t("Spegni", "Turn off") } else { t("Accendi", "Turn on") };
    c.text(x, y + 5, if !v.on { t("Il Bluetooth è spento.", "Bluetooth is off.") } else if v.seeking { t("Cerco i dispositivi vicini…", "Looking for nearby devices…") } else { t("Bluetooth acceso", "Bluetooth on") }, if v.on { C_TEXT() } else { C_DIM() });
    let mut bx = x + w - text_width(label) - 20;
    button(c, hits, bx, y, label, Action::Blue(Bl::Power(!v.on)), !v.on);
    if v.on && !v.seeking {
        let s = t("Cerca", "Search");
        bx -= text_width(s) + 28;
        button(c, hits, bx, y, s, Action::Blue(Bl::Seek), true);
    }
    y += 42;
    if !v.on {
        return;
    }
    if let Some(q) = &v.question {
        y = ask(c, hits, x, y, w, v, q);
    }
    let room = ((c.h as i32 - y - 64) / ROW).max(1) as usize;
    for d in v.devices.iter().take(room) {
        c.icon(kind(d.what).0, x, y + 8, if d.works { settings::accent() } else { C_DIM() });
        let mut r = x + w;
        let mut put = |c: &mut Canvas, s: &str, a: Bl, first: bool| {
            r -= text_width(s) + 20;
            button(c, hits, r, y + 6, s, Action::Blue(a), first);
            r -= 8;
        };
        if d.busy {
            put(c, t("Annulla", "Cancel"), Bl::Stop(d.addr), false);
        } else if !d.paired {
            put(c, t("Abbina", "Pair"), Bl::Pair(d.addr), true);
        } else {
            put(c, t("Rimuovi", "Remove"), Bl::Forget(d.addr), false);
            if d.link {
                put(c, t("Scollega", "Disconnect"), Bl::Leave(d.addr), false);
            } else {
                put(c, t("Collega", "Connect"), Bl::Connect(d.addr), false);
            }
        }
        let room = r - x - 40;
        let (s, col) = state(d);
        c.write(Font::Bold, x + 34, y + 3, gfx::fit(Font::Bold, if d.name.is_empty() { t("Senza nome", "No name") } else { &d.name }, room).as_ref(), C_TEXT());
        c.write(Font::Small, x + 34, y + 21, gfx::fit(Font::Small, &s, room).as_ref(), col);
        y += ROW;
    }
    if v.devices.is_empty() {
        c.text(x, y + 4, t("Metti il dispositivo in modalità abbinamento e tienilo vicino.", "Put the device in pairing mode and keep it close."), C_DIM());
        y += 30;
    }
    c.write(Font::Small, x, y + 8, gfx::fit(Font::Small, t("Funzionano mouse, tastiere, cuffie e casse. Non ancora: microfono delle cuffie, telefoni, file.", "Mice, keyboards, headphones and speakers work. Not yet: headset microphones, phones, files."), w).as_ref(), C_DIM());
}

/// Il numero da scrivere o da confrontare.
fn ask(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, w: i32, v: &View, q: &Question) -> i32 {
    let a = match q {
        Question::Type(a, _) | Question::Same(a, _) | Question::Number(a) => *a,
    };
    let name = v.devices.iter().find(|d| d.addr == a).map_or("", |d| &d.name);
    let (say, number) = match q {
        Question::Type(_, n) => (tf!("Scrivi questo numero su «{name}», poi premi Invio lì:", "Type this number on “{name}”, then press Enter there:"), n.as_str()),
        Question::Same(_, n) => (tf!("Su «{name}» si legge lo stesso numero?", "Does “{name}” show the same number?"), n.as_str()),
        Question::Number(_) => (tf!("Serve il numero che mostra «{name}».", "The number shown by “{name}” is needed."), ""),
    };
    c.round_rect(x - 8, y, w + 16, 84, 10, C_TITLE_ON());
    c.text(x + 8, y + 10, gfx::fit(Font::Ui, &say, w - 16).as_ref(), C_TEXT());
    let big: String = if number.len() == 6 { format!("{} {}", &number[..3], &number[3..]) } else { number.into() };
    c.write(Font::Title, x + 8, y + 40, &big, settings::accent());
    let mut r = x + w - 8;
    let mut put = |c: &mut Canvas, s: &str, a: Bl, first: bool| {
        r -= text_width(s) + 20;
        button(c, hits, r, y + 42, s, Action::Blue(a), first);
        r -= 8;
    };
    match q {
        Question::Type(..) => put(c, t("Annulla", "Cancel"), Bl::No, false),
        Question::Same(..) => {
            put(c, t("No", "No"), Bl::No, false);
            put(c, t("Sì, è uguale", "Yes, it matches"), Bl::Yes, true);
        }
        Question::Number(_) => {
            put(c, t("Annulla", "Cancel"), Bl::No, false);
            put(c, t("Scrivi il numero…", "Type the number…"), Bl::Number, true);
        }
    }
    y + 98
}

impl Gui {
    pub(super) fn blue(&mut self, a: Bl) {
        match a {
            Bl::Power(on) => legame::power(on),
            Bl::Seek => legame::seek(),
            Bl::Pair(d) => legame::pair(d),
            Bl::Connect(d) => legame::connect(d),
            Bl::Leave(d) => legame::disconnect(d),
            Bl::Stop(d) => legame::stop(d),
            Bl::Forget(d) => legame::forget(d),
            Bl::Yes => legame::answer(true, ""),
            Bl::No => legame::answer(false, ""),
            Bl::Number => {
                let mut d = Dialog::new(dialogo::What::BlueNumber, t("Numero di abbinamento", "Pairing number"), t("Scrivi il numero che mostra il dispositivo.", "Type the number shown by the device."));
                d.field(t("Numero", "Number"), "", false);
                d.buttons = alloc::vec![t("Abbina", "Pair").into(), t("Annulla", "Cancel").into()];
                self.dialog_open(d);
            }
        }
        self.stale(Kind::Panel);
        DIRTY.store(true, Ordering::Release);
    }
}
