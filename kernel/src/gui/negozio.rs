//! La finestra dello Store: gruppi a sinistra, programmi a destra, avanzamento in basso.

use super::dialogo::{Dialog, What, textbox, type_in, wrap};
use super::*;
use crate::gfx::{Font, width};
use crate::lingua::t;
use crate::negozio::{self, CATALOG, GROUPS, How, Op};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sh {
    Group(usize),
    Field,
    Search,
    Install(usize),
    Remove(usize),
    /// Risultato della ricerca.
    Found(usize),
    Base,
    Upgrade,
}

pub struct ShopState {
    /// Gruppo scelto; dopo l'ultimo c'e' la ricerca in tutti gli archivi.
    group: usize,
    text: String,
    typing: bool,
    scroll: usize,
    total: core::cell::Cell<(usize, usize)>,
}

const SIDE: i32 = 170;
const ROW: i32 = 74;
const FOOT: i32 = 66;
const SEARCH: usize = GROUPS.len();
/// La pagina con i programmi provati da noi.
const COMPAT: usize = SEARCH + 1;
const LINE: i32 = 30;

impl ShopState {
    pub fn new() -> ShopState {
        ShopState { group: 0, text: String::new(), typing: false, scroll: 0, total: Default::default() }
    }
}

/// Le voci da mostrare: programmi del catalogo (Ok) o risultati della ricerca (Err).
fn rows(st: &ShopState, s: &negozio::State) -> Vec<Result<usize, usize>> {
    if st.group < SEARCH {
        return CATALOG.iter().enumerate().filter(|(_, i)| i.group == st.group).map(|(k, _)| Ok(k)).collect();
    }
    (0..s.found.len()).map(Err).collect()
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &ShopState) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    let s = negozio::state();
    let linux = launch::linux();
    c.fill(0, 0, w, h, C_PANEL());
    c.fill(0, 0, SIDE, h, C_SIDE());
    for i in 0..=COMPAT {
        let y = 12 + i as i32 * 36 + if i >= SEARCH { 14 } else { 0 };
        let on = st.group == i;
        if on {
            c.round_rect(8, y, SIDE - 16, 32, 7, C_CHOSEN());
        }
        let name = match i {
            SEARCH => t("Cerca ovunque", "Search all"),
            COMPAT => t("Compatibilità", "Compatibility"),
            _ => t(GROUPS[i].0, GROUPS[i].1),
        };
        c.text(20, y + 8, name, if on { C_TEXT() } else { C_DIM() });
        hits.push(Hit { x: 8, y, w: SIDE - 16, h: 32, a: Action::Shop(Sh::Group(i)) });
    }
    let x = SIDE + 22;
    let maxw = w - x - 22;
    let mut y = 16;
    c.write(Font::Title, x, y - 2, "Store", C_TEXT());
    let brand = "Wolmuti OS - beta";
    c.write(Font::Small, w - 22 - width(Font::Small, brand), y + 8, brand, C_DIM());
    y += 34;
    if st.group == COMPAT {
        return compat(c, st, x, y, maxw, h);
    }
    let note = match st.group {
        SEARCH => t("Cerca fra tutti i programmi degli archivi di Ubuntu. Non li abbiamo provati uno per uno: alcuni potrebbero non aprirsi.", "Search all the programs in the Ubuntu archives. We have not tried them one by one: some may not open."),
        negozio::WINDOWS => t("Esempi liberi. Puoi aprire anche programmi Windows presi da altri siti: li scegli tu e valgono le loro licenze.", "Free examples. You can also open Windows programs from other sites: you choose them and their licences apply."),
        negozio::MAC => t("Programmi Mac per processori Intel. Quelli con finestre sono in prova e vogliono i Componenti Mac; quelli scritti con Swift non si aprono.", "Mac programs for Intel processors. Programs with windows are being tested and need the Mac components; those written with Swift do not open."),
        negozio::ANDROID => t("App libere da F-Droid, provate da noi; quasi tutte sono in inglese. Puoi aprire anche altri file .apk, ma alcune app non funzionano, come quelle legate a Google.", "Free apps from F-Droid that we have tried. You can open other .apk files too, but some apps do not work, such as those tied to Google."),
        _ => t("Non sono inclusi nel sistema: arrivano dai siti ufficiali di chi li fa, senza modifiche.", "They are not included in the system: they come unchanged from their makers' official sites."),
    };
    for l in wrap(note, maxw) {
        c.text(x, y, &l, C_DIM());
        y += 18;
    }
    y += 8;
    if st.group == SEARCH {
        let label = t("Cerca", "Search");
        let bw = button_width(label);
        textbox(c, hits, x, y, maxw - bw - 8, &st.text, false, st.typing, Action::Shop(Sh::Field));
        button(c, hits, x + maxw - bw, y + 1, label, Action::Shop(Sh::Search), true);
        y += 38;
    }
    let bottom = h - FOOT;
    let list = rows(st, &s);
    let n = ((bottom - y) / ROW).max(1) as usize;
    st.total.set((list.len(), n));
    let busy = |id: &str| s.now == Some(Op::Install(id.into())) || s.queue.contains(&Op::Install(id.into()));
    for (k, r) in list.iter().enumerate().skip(st.scroll).take(n) {
        let yy = y + (k - st.scroll) as i32 * ROW;
        let (id, name, about, small, file) = match r {
            Ok(i) => {
                let p = &CATALOG[*i];
                (p.id, negozio::name_of(p.id), t(p.about.0, p.about.1), format!("{} - {}", p.maker, p.licence), matches!(p.how, How::File(..)))
            }
            Err(i) => (s.found[*i].0.as_str(), s.found[*i].0.as_str(), s.found[*i].1.as_str(), String::from("Ubuntu"), false),
        };
        c.round_rect(x, yy, maxw, ROW - 8, 8, C_SIDE());
        let color = pannello::avatar(id.bytes().map(|b| b as u32).sum());
        c.circle((x + 32) * 4, (yy + 33) * 4, 76, 0, color);
        let letter: String = name.chars().take(1).flat_map(|c| c.to_uppercase()).collect();
        c.write(Font::Title, x + 32 - width(Font::Title, &letter) / 2, yy + 20, &letter, 0x0B1018);
        let there = s.installed.iter().any(|i| i == id);
        let (label, a, primary) = if busy(id) {
            (t("Attendi…", "Wait…"), Action::Nothing, false)
        } else if there {
            (t("Togli", "Remove"), Action::Shop(match r { Ok(i) => Sh::Remove(*i), Err(i) => Sh::Remove(CATALOG.len() + i) }), false)
        } else {
            (if file { t("Scarica", "Download") } else { t("Installa", "Install") }, Action::Shop(match r { Ok(i) => Sh::Install(*i), Err(i) => Sh::Found(*i) }), true)
        };
        let bw = button_width(label);
        button(c, hits, x + maxw - bw - 14, yy + 20, label, a, primary);
        let room = maxw - 64 - bw - 30;
        let nw = c.write(Font::Bold, x + 62, yy + 9, &gfx::fit(Font::Bold, name, room), C_TEXT());
        c.write(Font::Small, x + 72 + nw, yy + 12, &gfx::fit(Font::Small, &small, (room - nw - 10).max(0)), C_DIM());
        for (i, l) in wrap(about, room).iter().take(2).enumerate() {
            c.text(x + 62, yy + 28 + i as i32 * 17, l, C_DIM());
        }
    }
    if list.len() > n {
        let full = n as i32 * ROW - 8;
        let bh = (full * n as i32 / list.len() as i32).max(24);
        c.round_rect(w - 10, y + (full - bh) * st.scroll.min(list.len() - n) as i32 / (list.len() - n) as i32, 5, bh, 2, C_BORDER());
    }
    // In basso: che cosa sta succedendo.
    c.fill(SIDE, bottom, w - SIDE, 1, C_BORDER());
    let up = if linux { t("Aggiorna tutto", "Update all") } else { t("Installa i componenti", "Install the components") };
    let bw = button_width(up);
    let room = maxw - bw - 14;
    let color = if s.failed { C_ERR() } else { C_TEXT() };
    if s.now.is_some() {
        c.text(x, bottom + 12, &gfx::fit(Font::Ui, if s.text.is_empty() { t("Comincio…", "Starting…") } else { &s.text }, room), C_TEXT());
        c.round_rect(x, bottom + 36, room, 8, 4, C_BORDER());
        c.round_rect(x, bottom + 36, (room * s.percent as i32 / 100).max(8), 8, 4, acc);
    } else {
        let text = if !s.text.is_empty() {
            s.text.as_str()
        } else if linux {
            t("Pronto.", "Ready.")
        } else {
            t("I programmi Linux usano i componenti di Ubuntu: circa 100 MB, scaricati una volta sola con il primo programma.", "Linux programs use Ubuntu components: about 100 MB, downloaded only once with the first program.")
        };
        for (i, l) in wrap(text, room).iter().take(2).enumerate() {
            c.text(x, bottom + 14 + i as i32 * 18, l, if s.text.is_empty() { C_DIM() } else { color });
        }
        button(c, hits, x + maxw - bw, bottom + 18, up, Action::Shop(if linux { Sh::Upgrade } else { Sh::Base }), false);
    }
}

/// I programmi provati da noi uno per uno, sistema per sistema, con l'esito.
fn compat(c: &mut Canvas, st: &ShopState, x: i32, mut y: i32, maxw: i32, h: i32) {
    use crate::provati::{SYSTEMS, TESTED, count};
    let note = t("Programmi che abbiamo installato e aperto uno per uno con questa versione, in una macchina virtuale: non è una promessa per ogni computer, e «funziona» vuol dire che si installa e mostra la sua finestra. Gli altri programmi non sono stati provati: molti andranno, alcuni no.", "Programs we installed and opened one by one with this version, in a virtual machine: it is not a promise for every computer, and “works” means that it installs and shows its window. Other programs have not been tested: many will work, some will not.");
    for l in wrap(note, maxw) {
        c.text(x, y, &l, C_DIM());
        y += 18;
    }
    y += 10;
    // Righe: un titolo per sistema, poi i suoi programmi.
    let mut lines: Vec<Result<u8, usize>> = Vec::new();
    for s in 0..SYSTEMS.len() as u8 {
        lines.push(Ok(s));
        lines.extend(TESTED.iter().enumerate().filter(|(_, r)| r.1 == s).map(|(i, _)| Err(i)));
    }
    let n = ((h - 12 - y) / LINE).max(1) as usize;
    st.total.set((lines.len(), n));
    for (k, l) in lines.iter().enumerate().skip(st.scroll).take(n) {
        let yy = y + (k - st.scroll) as i32 * LINE;
        match l {
            Ok(s) => {
                let (ok, all) = count(*s);
                let nw = c.write(Font::Bold, x, yy + 6, SYSTEMS[*s as usize], settings::accent());
                c.write(Font::Small, x + nw + 10, yy + 9, &tf!("{} su {} provati", "{} of {} tested", ok, all), C_DIM());
                c.fill(x, yy + LINE - 3, maxw, 1, C_BORDER());
            }
            Err(i) => {
                let (name, _, state, about) = TESTED[*i];
                let (word, color) = match state {
                    0 => (t("Funziona", "Works"), C_OK()),
                    1 => (t("Con un difetto", "With a defect"), C_WARN()),
                    _ => (t("Non funziona", "Does not work"), C_ERR()),
                };
                c.circle((x + 8) * 4, (yy + 14) * 4, 20, 0, color);
                c.text(x + 22, yy + 5, &gfx::fit(Font::Ui, name, 170), C_TEXT());
                let ww = c.write(Font::Small, x + 200, yy + 8, word, color);
                c.write(Font::Small, x + 210 + ww.max(96), yy + 8, &gfx::fit(Font::Small, t(about.0, about.1), maxw - 220 - ww.max(96)), C_DIM());
            }
        }
    }
    if lines.len() > n {
        let full = n as i32 * LINE;
        let bh = (full * n as i32 / lines.len() as i32).max(24);
        c.round_rect(x + maxw + 12, y + (full - bh) * st.scroll.min(lines.len() - n) as i32 / (lines.len() - n) as i32, 5, bh, 2, C_BORDER());
    }
}

impl Gui {
    pub(super) fn shop_act(&mut self, a: Sh) {
        self.shop.typing = false;
        match a {
            Sh::Group(i) => {
                (self.shop.group, self.shop.scroll) = (i, 0);
                self.shop.typing = i == SEARCH;
            }
            Sh::Field => self.shop.typing = true,
            Sh::Search => {
                let q = String::from(self.shop.text.trim());
                if q.chars().count() > 1 {
                    self.shop.scroll = 0;
                    negozio::push(Op::Search(q));
                }
            }
            Sh::Install(i) => negozio::push(Op::Install(CATALOG[i].id.into())),
            Sh::Remove(i) => {
                let id = CATALOG.get(i).map(|p| String::from(p.id)).or_else(|| negozio::state().found.get(i - CATALOG.len()).map(|f| f.0.clone()));
                if let Some(id) = id {
                    let mut d = Dialog::new(What::ShopRemove(id.clone()), t("Disinstalla", "Uninstall"), &tf!("{} verrà tolto da questo computer. I tuoi documenti non si toccano. Puoi togliere anche le sue impostazioni e i dati che ha salvato per conto suo (per esempio preferiti, profili, partite): se pensi di rimetterlo, tienili.", "{} will be removed from this computer. Your documents are not touched. You can also remove its settings and the data it saved on its own (for example bookmarks, profiles, saved games): if you plan to install it again, keep them.", negozio::name_of(&id)));
                    d.buttons = alloc::vec![t("Togli", "Remove").into(), t("Togli anche le impostazioni", "Remove the settings too").into(), t("Annulla", "Cancel").into()];
                    self.dialog_open(d);
                }
            }
            Sh::Found(i) => {
                if let Some((id, _)) = negozio::state().found.get(i) {
                    negozio::push(Op::Install(id.clone()));
                }
            }
            Sh::Base => negozio::push(Op::Base),
            Sh::Upgrade => negozio::push(Op::Upgrade),
        }
        self.stale(Kind::Shop);
    }

    pub(super) fn shop_scroll(&mut self, by: i32) {
        let (total, n) = self.shop.total.get();
        self.shop.scroll = (self.shop.scroll as i32 + by).clamp(0, total.saturating_sub(n) as i32) as usize;
        self.stale(Kind::Shop);
    }

    /// Un tasto per lo Store; false se non lo riguarda.
    pub(super) fn shop_key(&mut self, key: &DecodedKey) -> bool {
        if !self.shop.typing {
            return false;
        }
        match key {
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => self.shop_act(Sh::Search),
            DecodedKey::Unicode(c) => type_in(&mut self.shop.text, *c, 60),
            _ => {}
        }
        self.stale(Kind::Shop);
        true
    }
}
