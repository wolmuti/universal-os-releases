//! Le reti senza fili: elenco, stato e password. Usato dal menu della rete e dal Pannello.

use super::*;
use super::dialogo::Dialog;
use crate::lingua::t;
use crate::schede::{self, Network, Wifi};

pub const ROW: i32 = 38;

/// Quattro tacche.
pub fn bars(c: &mut Canvas, x: i32, y: i32, dbm: i32, on: u32) {
    let n = match dbm {
        -60.. => 4,
        -68..-60 => 3,
        -76..-68 => 2,
        _ => 1,
    };
    for i in 0..4 {
        let h = 5 + i * 4;
        c.round_rect(x + i * 5, y + 17 - h, 3, h, 1, if i < n { on } else { C_BORDER() });
    }
}

/// Una frase sullo stato, e se e' un problema.
pub fn state(w: &Wifi) -> (String, u32) {
    let n = &w.ssid;
    match w.state.as_str() {
        _ if w.driver.is_empty() && w.starting => (t("Preparo la scheda…", "Getting the card ready…").into(), C_DIM()),
        _ if w.driver.is_empty() => (t("La scheda non risponde ai driver di questa versione.", "The card does not respond to the drivers in this version.").into(), C_WARN()),
        "collego" => (tf!("Mi collego a {n}…", "Connecting to {n}…"), C_DIM()),
        "collegata" => (tf!("Collegato a {n}", "Connected to {n}"), C_OK()),
        "password" => (tf!("Password sbagliata per {n}", "Wrong password for {n}"), C_WARN()),
        "rifiutata" => (tf!("{n} non ha risposto: avvicinati e riprova", "{n} did not answer: move closer and try again"), C_WARN()),
        "persa" => (tf!("Collegamento perso con {n}, riprovo", "Connection to {n} lost, trying again"), C_WARN()),
        _ if !w.searched => (t("Cerco le reti…", "Looking for networks…").into(), C_DIM()),
        _ if w.found.is_empty() => (t("Nessuna rete nelle vicinanze", "No networks nearby").into(), C_DIM()),
        _ => (t("Scegli una rete", "Choose a network").into(), C_DIM()),
    }
}

/// Perche' non ci si puo' collegare, se e' cosi'.
fn unable(n: &Network) -> Option<&'static str> {
    match n.lock.as_str() {
        "aperta" | "wpa2" | "wpa3+" => None,
        "wpa3" => Some(t("Solo WPA3: questa scheda non lo sa fare", "WPA3 only: this card cannot do it")),
        "impresa" => Some(t("Rete aziendale: non ancora possibile", "Company network: not possible yet")),
        _ => Some(t("Protezione vecchia e insicura: non si usa", "Old and unsafe protection: not used")),
    }
}

/// Una rete dell'elenco.
pub fn row(c: &mut Canvas, hits: &mut Vec<Hit>, x: i32, y: i32, w: i32, a: &Wifi, i: usize) {
    let n = &a.found[i];
    let here = a.state == "collegata" && a.ssid == n.ssid;
    if here {
        c.round_rect(x - 8, y, w + 16, ROW - 2, 8, C_TITLE_ON());
    }
    let no = unable(n);
    bars(c, x, y + 9, n.dbm, if no.is_some() { C_DIM() } else { settings::accent() });
    let known = schede::known(&n.raw);
    let what = match no {
        Some(s) => s,
        None if here => t("Collegata", "Connected"),
        None if n.lock == "aperta" => t("Aperta, senza password", "Open, no password"),
        None if known => t("Salvata", "Saved"),
        None => t("Con password", "Password needed"),
    };
    let mut r = w - 32;
    if known {
        let s = t("Dimentica", "Forget");
        r -= text_width(s) + 28;
        button(c, hits, x + w - text_width(s) - 20, y + 5, s, Action::AirForget(i), false);
    }
    c.write(Font::Bold, x + 32, y + 2, gfx::fit(Font::Bold, &n.ssid, r).as_ref(), if no.is_some() { C_DIM() } else { C_TEXT() });
    c.write(Font::Small, x + 32, y + 19, gfx::fit(Font::Small, what, r).as_ref(), C_DIM());
    hits.insert(1.min(hits.len()), Hit { x: x - 8, y, w: w + 16, h: ROW - 2, a: if no.is_some() || here { Action::Nothing } else { Action::AirJoin(i) } });
}

impl Gui {
    pub(super) fn air_join(&mut self, i: usize) {
        let Some(n) = self.panel.air.as_ref().and_then(|a| a.found.get(i)).cloned() else { return };
        // Dopo una password sbagliata la si chiede di nuovo.
        if n.lock == "aperta" || schede::known(&n.raw) {
            schede::join(&n.raw, &schede::key(&n.raw));
        } else {
            self.close_net();
            let mut d = Dialog::new(dialogo::What::Wifi(n.raw.clone()), &tf!("Collegati a {}", "Connect to {}", n.ssid), t("Scrivi la password della rete: di solito è sull'etichetta del router.", "Type the network password: it is usually on the label of the router."));
            d.field("Password", "", true);
            d.buttons = alloc::vec![t("Collega", "Connect").into(), t("Annulla", "Cancel").into()];
            self.dialog_open(d);
        }
        self.stale(Kind::Net);
        self.stale(Kind::Panel);
        DIRTY.store(true, Ordering::Release);
    }

    pub(super) fn air_forget(&mut self, i: usize) {
        if let Some(n) = self.panel.air.as_ref().and_then(|a| a.found.get(i)) {
            schede::forget(&n.raw);
        }
        self.stale(Kind::Net);
        self.stale(Kind::Panel);
        DIRTY.store(true, Ordering::Release);
    }
}
