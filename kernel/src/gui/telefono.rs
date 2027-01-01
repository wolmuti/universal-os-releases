//! La finestra «Telefono»: il codice QR da inquadrare e i file passati. Il servizio (telefono.rs) e' acceso
//! solo mentre la finestra e' aperta.

use super::*;
use crate::gfx::Font;
use crate::lingua::t;
use crate::telefono;
use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};

pub const SIZE: (i32, i32) = (640, 520);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Te {
    Folder,
}

/// Disegna il codice QR di un testo; restituisce il lato in punti (0 se non ci sta).
fn qr(c: &mut Canvas, x: i32, y: i32, text: &str) -> i32 {
    let mut out = [0u8; Version::new(10).buffer_len()];
    let mut tmp = [0u8; Version::new(10).buffer_len()];
    let Ok(code) = QrCode::encode_text(text, &mut tmp, &mut out, QrCodeEcc::Medium, Version::MIN, Version::new(10), None, true) else { return 0 };
    let n = code.size();
    let px = (232 / (n + 8)).max(3);
    let side = (n + 8) * px;
    c.round_rect(x, y, side, side, 10, 0xFFFFFF);
    for j in 0..n {
        for i in 0..n {
            if code.get_module(i, j) {
                c.fill(x + (i + 4) * px, y + (j + 4) * px, px, px, 0x000000);
            }
        }
    }
    side
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let (x, maxw) = (24, w - 48);
    let Some(url) = telefono::address().filter(|_| telefono::on()) else {
        sentence(c, hits, x, 28, maxw, &[(t("Il computer non è collegato a una rete: collega prima il Wi-Fi o il cavo, poi riapri questa finestra.", "The computer is not connected to a network: connect Wi-Fi or the cable first, then reopen this window."), None)], C_WARN());
        return;
    };
    let side = qr(c, x, 24, &url);
    let tx = x + side + 24;
    let tw = w - tx - 24;
    let mut y = 24;
    c.write(Font::Bold, tx, y, t("Inquadra il codice con il telefono", "Point the phone camera at the code"), C_TEXT());
    y += 30;
    y = sentence(c, hits, tx, y, tw, &[(t("Il telefono deve essere sulla stessa rete Wi-Fi del computer. Si apre una pagina: da lì mandi foto e documenti al computer e scarichi quelli che metti nella cartella Telefono.", "The phone must be on the same Wi-Fi network as the computer. A page opens: from there you send photos and documents to the computer and download what you put in the Telefono folder."), None)], C_TEXT()) + 8;
    c.write(Font::Small, tx, y, t("Oppure scrivi questo indirizzo nel browser del telefono:", "Or type this address in the phone's browser:"), C_DIM());
    y += 20;
    c.write(Font::Small, tx, y, &gfx::fit(Font::Small, &url, tw), settings::accent());
    y += 30;
    button(c, hits, tx, y, t("Apri la cartella Telefono", "Open the Telefono folder"), Action::Phone(Te::Folder), false);
    let mut y = 24 + side.max(y + 40 - 24) + 18;
    c.fill(x, y - 8, maxw, 1, C_BORDER());
    c.write(Font::Bold, x, y, t("Passati finora", "Transferred so far"), C_TEXT());
    y += 26;
    let log = telefono::log();
    if log.is_empty() {
        c.text(x, y, t("Ancora niente.", "Nothing yet."), C_DIM());
    }
    let rows = ((h - 56 - y) / 24).max(1) as usize;
    for d in log.iter().rev().take(rows) {
        let what = if d.arrived { t("arrivato", "received") } else { t("scaricato dal telefono", "downloaded by the phone") };
        let right = format!("{}, {}", what, crate::gui::human(d.size));
        let rw = gfx::width(Font::Small, &right);
        c.text(x, y, gfx::fit_tail(&d.name, maxw - rw - 16), C_TEXT());
        c.write(Font::Small, x + maxw - rw, y + 2, &right, C_DIM());
        y += 24;
    }
    sentence(c, hits, x, h - 50, maxw, &[(t("Risponde solo alla rete locale e solo finché questa finestra è aperta. Il passaggio non è cifrato: usalo sulla rete di casa.", "It answers the local network only, and only while this window is open. The transfer is not encrypted: use it on your home network."), None)], C_DIM());
}

impl Gui {
    pub(super) fn phone_opened(&mut self) {
        telefono::start();
    }

    pub(super) fn phone_act(&mut self, a: Te) {
        match a {
            Te::Folder => {
                self.show(Kind::Files);
                self.go_to(telefono::FOLDER);
            }
        }
    }

    /// Chiusa la finestra il servizio si spegne.
    pub(super) fn phone_tick(&mut self) {
        if telefono::on() && !self.windows[self.index_of(Kind::Phone)].visible {
            telefono::stop();
        }
    }
}
