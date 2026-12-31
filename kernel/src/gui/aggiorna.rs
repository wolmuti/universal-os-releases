//! La finestra "Aggiorna ora".

use super::*;
use crate::aggiorna::{self, Ask, Phase, STATE};
use crate::install;

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    let (phase, places, offer, message) = {
        let s = STATE.lock();
        (s.phase.clone(), s.places.clone(), s.offer.clone(), s.message.clone())
    };
    let working = matches!(phase, Phase::Searching | Phase::Working { .. });
    let x0 = 24;
    // Versione in uso e, se c'e', quella nuova.
    let mut x = x0 + c.write(Font::Title, x0, 20, install::VERSION, if offer.is_some() { C_DIM() } else { C_TEXT() }) + 14;
    let apps = launch::version_text();
    let (title, detail) = match &offer {
        Some(o) => {
            // Una freccia disegnata: il carattere grande contiene solo le lettere.
            c.fill(x, 33, 20, 2, acc);
            for k in 0..6 {
                c.fill(x + 19 - k, 33 - k, 2, 1, acc);
                c.fill(x + 19 - k, 34 + k, 2, 1, acc);
            }
            x += 36;
            let v = o.system().or(o.apps()).map(|p| p.version.clone()).unwrap_or_default();
            (v, tf!("trovata in {}", "found in {}", o.place))
        }
        None if phase == Phase::Ready => (String::new(), t("La versione nuova parte al riavvio.", "The new version starts after a restart.").into()),
        None if phase == Phase::Searching => (String::new(), t("Cerco versioni nuove…", "Looking for new versions…").into()),
        None => (String::new(), tf!("applicazioni {}", "applications {}", if apps.is_empty() { t("assenti", "missing") } else { &apps })),
    };
    x += c.write(Font::Title, x, 20, &title, C_TEXT()) + if title.is_empty() { 0 } else { 14 };
    c.text(x, 27, &gfx::fit(Font::Ui, &detail, w - x - 20), C_DIM());
    let mut y = 60;
    if let Some(o) = &offer {
        let mut parts = Vec::new();
        if let Some(p) = o.system() {
            parts.push(tf!("sistema {}", "system {}", p.version));
        }
        if let Some(p) = o.apps() {
            parts.push(tf!("applicazioni {}", "applications {}", p.version));
        }
        let kind = if o.m.critical { t("Aggiornamento di sicurezza importante", "Important security update") } else { t("Contiene", "Contains") };
        c.text(x0, y, &gfx::fit(Font::Ui, &format!("{kind}: {}. {}", parts.join(", "), o.m.date), w - 48), if o.m.critical { C_WARN() } else { C_TEXT() });
        y += 22;
        if !o.note().is_empty() {
            c.text(x0, y, &gfx::fit(Font::Ui, o.note(), w - 48), C_DIM());
            y += 22;
        }
        y += 4;
    }
    // Dove si e' cercato.
    let names = [t("CD inserito", "CD in the drive"), t("Cartelle e file ISO in Dati", "Folders and ISO files in Data"), t("Cartelle di rete", "Network folders"), "Internet"];
    c.round_rect(x0, y, w - 48, 4 * 36 + 2, 8, C_BORDER());
    c.round_rect(x0 + 1, y + 1, w - 50, 4 * 36, 7, C_PANEL());
    for (i, n) in names.iter().enumerate() {
        let yy = y + 1 + i as i32 * 36;
        if i > 0 {
            c.fill(x0 + 1, yy, w - 50, 1, C_BORDER());
        }
        c.text(x0 + 14, yy + 10, n, C_TEXT());
        let (text, new) = &places[i];
        let text = gfx::fit(Font::Ui, if text.is_empty() { "…" } else { text }, w - 300);
        c.text(w - 38 - text_width(&text), yy + 10, &text, if *new { acc } else { C_DIM() });
    }
    y += 4 * 36 + 16;
    // Avanzamento.
    if let Phase::Working { what, done, total } = &phase {
        let k = (done * 1000 / (*total).max(1)) as i32;
        c.round_rect(x0, y, w - 48, 14, 7, C_FIELD());
        c.round_rect(x0, y, ((w - 48) * k / 1000).max(14), 14, 7, acc);
        c.text(x0, y + 22, &tf!("{}: copio e controllo, {} MB su {}", "{}: copying and checking, {} of {} MB", what, done >> 20, (total >> 20).max(1)), C_TEXT());
        y += 48;
    } else if let Phase::Failed(e) = &phase {
        y = sentence(c, hits, x0, y, w - 48, &[(&tf!("Non riuscito: {}. Il sistema in uso non è cambiato.", "Failed: {}. The system in use has not changed.", e), None)], C_ERR()) + 4;
    } else if !message.is_empty() {
        y = sentence(c, hits, x0, y, w - 48, &[(&message, None)], C_OK()) + 4;
    } else if !aggiorna::have_key() {
        y = sentence(
            c, hits, x0, y, w - 48,
            &[(t("Manca la chiave pubblica che riconosce gli aggiornamenti autentici. Metti il file chiave-aggiornamenti.txt in Dati e", "The public key that recognises genuine updates is missing. Put the file chiave-aggiornamenti.txt in Data and"), None), (t("importala", "import it"), Some(Action::Upd(Ask::ImportKey))), (".", None)],
            C_WARN(),
        ) + 4;
    }
    for n in aggiorna::notices().iter().take(3) {
        y = sentence(c, hits, x0, y, w - 48, &[(n, None)], C_WARN());
    }
    let foot = h - 108;
    if y < foot - 20 {
        sentence(
            c, hits, x0, foot - 44, w - 48,
            &[(t("La versione che usi adesso resta sul disco: se qualcosa non va, torni indietro con un tocco. Si installano solo aggiornamenti firmati.", "The version you use now stays on the disk: if something is wrong, one click takes you back. Only signed updates are installed."), None)],
            C_DIM(),
        );
    }
    let mut x = x0;
    if phase == Phase::Ready {
        x += big_button(c, hits, x, foot + 8, t("Riavvia ora", "Restart now"), Action::Reboot, true) + 8;
    } else if working {
        return;
    } else if let Some(o) = &offer {
        x += big_button(c, hits, x, foot + 8, t("Aggiorna", "Update"), Action::Upd(Ask::All), true) + 8;
        if o.system().is_some() && o.apps().is_some() {
            x += big_button(c, hits, x, foot + 8, t("Solo le applicazioni", "Applications only"), Action::Upd(Ask::Apps), false) + 8;
        }
    }
    big_button(c, hits, x, foot + 8, t("Cerca di nuovo", "Search again"), Action::Upd(Ask::Search), offer.is_none() && phase != Phase::Ready);
    // Ritorno alla versione precedente, per il sistema e per le applicazioni.
    if let Some(s) = install::read_slots().filter(|_| vfs::with(|v| v.installed)) {
        let back = s.version(install::other(s.active));
        let label = tf!("Torna al sistema {}", "Go back to system {}", back);
        let mut x = x0;
        x += button(c, hits, x, foot + 62, &label, Action::Upd(Ask::BackSystem), false) + 8;
        button(c, hits, x, foot + 62, t("Torna alle applicazioni precedenti", "Go back to the previous applications"), Action::Upd(Ask::BackApps), false);
    }
}
