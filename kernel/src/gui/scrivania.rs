//! La scrivania: una cartella dell'utente (/dati/Scrivania) mostrata sullo sfondo, e le azioni sui
//! file in comune con Esplora: copia, taglia, incolla, cestino, collegamenti, proprieta'.

use super::tasto::{Item, choice, group, item, line};
use super::*;
use crate::gfx::Icon;
use crate::lingua::t;

pub const DIR: &str = "/dati/Scrivania";
/// Dove l'utente ha messo le icone: nome, colonna, riga. Il punto lo nasconde.
const PLACES: &str = "/dati/Scrivania/.posizioni.txt";
/// Un collegamento e' un testo con dentro `apri=percorso` oppure `programma=nome`.
pub const LINK: &str = ".collegamento";

const STEP: i32 = 96;
/// Le icone del sistema occupano le prime righe della prima colonna.
const FIXED: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum De {
    Open,
    With,
    NewFolder,
    NewFile,
    Pick(bool),
    Paste,
    Rename,
    Trash,
    Zip,
    Info,
    All,
    Sort(u8),
    Refresh,
    Terminal,
    Screen,
}

/// Che cosa sta facendo il mouse sulla scrivania.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hold {
    None,
    /// Icone premute in questo punto: oltre qualche pixel si trascinano.
    Icon(i32, i32),
    Drag(i32, i32),
    /// Riquadro di selezione da questo angolo.
    Box(i32, i32),
}

pub struct State {
    entries: Vec<vfs::VEntry>,
    /// Posizioni scelte dall'utente.
    fixed: Vec<(String, (i32, i32))>,
    /// Posizione di ogni voce di `entries`.
    cells: Vec<(i32, i32)>,
    /// Colore e icona di ogni voce.
    looks: Vec<(u32, Icon)>,
    /// Le voci sono state lette, e quando.
    seen: Option<u64>,
    sel: Vec<String>,
    sort: u8,
    /// L'ultimo clic e' stato sulla scrivania: la tastiera e' sua.
    pub focus: bool,
    hold: Hold,
    last_click: (String, u64),
}

impl State {
    pub const fn new() -> State {
        State { entries: Vec::new(), fixed: Vec::new(), cells: Vec::new(), looks: Vec::new(), seen: None, sel: Vec::new(), sort: 0, focus: false, hold: Hold::None, last_click: (String::new(), 0) }
    }
    pub fn busy(&self) -> bool {
        self.hold != Hold::None
    }
}

/// Il nome da mostrare: i collegamenti senza la loro estensione.
pub fn plain(name: &str) -> &str {
    name.strip_suffix(LINK).unwrap_or(name)
}

/// Che cosa apre un collegamento: percorso oppure nome di un programma.
pub fn target(path: &str) -> Option<(bool, String)> {
    let raw = vfs::with(|v| v.entry(path).ok().filter(|e| e.size < 4096).and_then(|_| v.read(path).ok()))?;
    let s = core::str::from_utf8(&raw).ok()?.lines().next()?.trim();
    s.strip_prefix("apri=").map(|p| (true, p.into())).or_else(|| s.strip_prefix("programma=").map(|p| (false, p.into())))
}

/// Nome libero nella cartella `dir`.
fn free(dir: &str, base: &str, ext: &str) -> String {
    let l = vfs::with(|v| v.list(dir)).unwrap_or_default();
    (1..1000).map(|n| if n == 1 { format!("{base}{ext}") } else { format!("{base} {n}{ext}") }).find(|n| !l.iter().any(|e| e.name.eq_ignore_ascii_case(n))).unwrap_or_else(|| base.into())
}

/// Peso e numero di file, senza bloccare il desktop su cartelle enormi.
fn weigh(paths: &[String]) -> (u64, usize, bool) {
    let (mut size, mut files) = (0, 0);
    let mut todo: Vec<String> = paths.to_vec();
    let end = interrupts::uptime_ms() + 400;
    while let Some(p) = todo.pop() {
        if interrupts::uptime_ms() > end {
            return (size, files, false);
        }
        let Ok(e) = vfs::with(|v| v.entry(&p)) else { continue };
        if e.is_dir {
            todo.extend(vfs::with(|v| v.list(&p)).unwrap_or_default().iter().map(|c| vfs::join(&p, &c.name)));
        } else {
            (size, files) = (size + e.size, files + 1);
        }
    }
    (size, files, true)
}

impl Gui {
    // ---------------- azioni sui file, in comune con Esplora ----------------

    /// Esito di un'azione: sulla scrivania va nella barra in alto, in Esplora in fondo alla finestra.
    fn tell(&mut self, dir: &str, r: Result<String, &'static str>) {
        if dir == DIR && !(self.files.cwd == DIR && self.top() == Some(self.index_of(Kind::Files))) {
            let m = match &r {
                Ok(m) => m.clone(),
                Err(e) => tf!("Non riuscito: {}", "Failed: {}", err(e)),
            };
            self.toast = (m, interrupts::uptime_ms() + 6000);
        }
        self.files_msg(r);
    }

    fn reload(&mut self, dir: &str) {
        if self.files.cwd == dir && !self.files.searched {
            self.files_refresh();
        }
        if dir == DIR {
            self.desk_refresh();
        }
    }

    pub(super) fn pick(&mut self, dir: &str, names: &[String], cut: bool) {
        if names.is_empty() {
            return;
        }
        self.files.held = (names.iter().map(|n| vfs::join(dir, n)).collect(), cut);
        let what = if names.len() == 1 { format!("'{}'", plain(&names[0])) } else { tf!("{} elementi", "{} items", names.len()) };
        let one = names.len() == 1;
        let m = match (cut, one) {
            (true, true) => tf!("{} è pronto da spostare: apri la cartella di arrivo e premi Incolla.", "{} is ready to move: open the destination folder and press Paste.", what),
            (true, false) => tf!("{} sono pronti da spostare: apri la cartella di arrivo e premi Incolla.", "{} are ready to move: open the destination folder and press Paste.", what),
            (false, true) => tf!("{} è copiato: apri la cartella di arrivo e premi Incolla.", "{} is copied: open the destination folder and press Paste.", what),
            (false, false) => tf!("{} sono copiati: apri la cartella di arrivo e premi Incolla.", "{} are copied: open the destination folder and press Paste.", what),
        };
        self.tell(dir, Ok(m));
    }

    pub(super) fn paste_files(&mut self, dir: &str) {
        let (l, cut) = self.files.held.clone();
        if l.is_empty() {
            return;
        }
        match crate::copia::start(&l, dir, cut) {
            Ok(()) if cut => self.files.held.0.clear(),
            Ok(()) => {}
            Err(e) => self.tell(dir, Err(e)),
        }
    }

    pub(super) fn trash_files(&mut self, dir: &str, names: &[String]) {
        let mut kept = true;
        let mut r = Ok(());
        for n in names {
            match vfs::with(|v| v.trash(&vfs::join(dir, n))) {
                Ok(k) => kept = k,
                Err(e) => {
                    r = Err(e);
                    break;
                }
            }
        }
        self.reload(dir);
        let one = plain(names.first().map(|n| n.as_str()).unwrap_or(""));
        let m = match (names.len(), kept) {
            (0, _) => return self.files.message = (String::from(t("Seleziona prima un elemento.", "Select an item first.")), C_WARN()),
            (1, true) => tf!("'{}' ora è nel cestino", "'{}' is now in the trash", one),
            (1, false) => tf!("Eliminato '{}'", "Deleted '{}'", one),
            (n, true) => tf!("{} elementi ora sono nel cestino", "{} items are now in the trash", n),
            (n, false) => tf!("Eliminati {} elementi", "Deleted {} items", n),
        };
        self.tell(dir, r.map(|_| m));
    }

    /// Mette in `dir` un collegamento.
    fn link(&mut self, dir: &str, name: &str, text: String) {
        let name = free(dir, plain(name), LINK);
        let r = vfs::with(|v| {
            if dir == DIR && !v.exists(DIR) {
                v.mkdir(DIR)?;
            }
            v.write(&vfs::join(dir, &name), text.as_bytes())
        });
        self.reload(dir);
        self.tell(dir, r.map(|_| tf!("Creato il collegamento a {}", "Shortcut to {} created", plain(&name))));
    }

    pub(super) fn link_program(&mut self, n: usize) {
        self.close_orbita();
        let Some(i) = self.orbita.shown.get(n).cloned() else { return };
        let text = match &i.run {
            orbita::Run::Path(p, _) => format!("apri={p}\n"),
            orbita::Run::Command(_) => return,
            _ => format!("programma={}\n", orbita::key(&i)),
        };
        self.link(DIR, &i.name, text);
    }

    pub(super) fn zip_files(&mut self, dir: &str, names: &[String]) {
        let Some(first) = names.first() else { return };
        let base = if names.len() == 1 { first.rsplit_once('.').filter(|b| !b.0.is_empty()).map(|b| b.0).unwrap_or(first) } else { t("Archivio", "Archive") };
        let to = vfs::join(dir, &free(dir, base, ".zip"));
        let r = crate::zip::start(names.iter().map(|n| vfs::join(dir, n)).collect(), &to);
        self.tell(dir, r.map(|_| tf!("Comprimo in {}…", "Compressing to {}…", to.rsplit('/').next().unwrap_or(""))));
    }

    pub(super) fn info(&mut self, dir: &str, names: &[String]) {
        let paths: Vec<String> = if names.is_empty() { alloc::vec![dir.into()] } else { names.iter().map(|n| vfs::join(dir, n)).collect() };
        let (size, files, whole) = weigh(&paths);
        let mut text = String::new();
        if let ([p], Ok(e)) = (&paths[..], vfs::with(|v| v.entry(&paths[0]))) {
            let kind = if e.is_dir {
                String::from(t("Cartella", "Folder"))
            } else if e.name.ends_with(LINK) {
                match target(p) {
                    Some((_, to)) => tf!("Collegamento a {}", "Shortcut to {}", to),
                    None => String::from(t("Collegamento", "Shortcut")),
                }
            } else {
                match e.name.rsplit_once('.') {
                    Some((_, x)) => tf!("File {}", "{} file", x.to_uppercase()),
                    None => t("File", "File").into(),
                }
            };
            text += &tf!("Tipo: {}\nDove: {}\n", "Type: {}\nWhere: {}\n", kind, vfs::parent(p));
            if e.modified > 0 {
                // Il disco di sistema tiene i secondi, quello dei dati il formato FAT.
                let s = if p.starts_with("/sistema") { e.modified as u64 } else { crate::time::from_fat(e.modified) / 1_000_000_000 };
                let d = crate::time::local(s);
                text += &tf!("Modificato: {:02}/{:02}/{} {:02}:{:02}\n", "Changed: {:02}/{:02}/{} {:02}:{:02}\n", d.day, d.month, d.year, d.hour, d.minute);
            }
            if let Some(x) = &e.perm {
                text += &tf!("Permessi: {}\n", "Permissions: {}\n", x);
            }
        }
        text += &if whole { tf!("Spazio: {}, {} file", "Size: {}, {} files", human(size), files) } else { tf!("Spazio: più di {}, oltre {} file", "Size: more than {}, over {} files", human(size), files) };
        let title = if names.len() > 1 { tf!("{} elementi", "{} items", names.len()) } else { plain(paths[0].rsplit('/').next().unwrap_or("")).into() };
        let mut d = dialogo::Dialog::new(dialogo::What::Info, &title, &text);
        d.buttons = alloc::vec![t("Chiudi", "Close").into()];
        self.dialog_open(d);
    }

    // ---------------- Esplora ----------------

    /// I nomi scelti in Esplora.
    pub(super) fn chosen(&self) -> Vec<String> {
        self.files.chosen.iter().filter_map(|&i| self.files.entries.get(i)).map(|e| e.name.clone()).collect()
    }

    /// Un clic su una riga: Ctrl aggiunge o toglie, Maiusc prende tutto quello che sta in mezzo.
    pub(super) fn choose(&mut self, i: usize) {
        let (ctrl, shift) = (self.keys.held(37) || self.keys.held(105), self.keys.held(50) || self.keys.held(62));
        let st = &mut self.files;
        if shift && st.selected.is_some() {
            let a = st.anchor.unwrap_or(i);
            st.chosen = (a.min(i)..=a.max(i)).collect();
        } else if ctrl {
            match st.chosen.iter().position(|&x| x == i) {
                Some(k) => {
                    st.chosen.remove(k);
                }
                None => st.chosen.push(i),
            }
            st.anchor = Some(i);
        } else {
            (st.chosen, st.anchor) = (alloc::vec![i], Some(i));
        }
        st.selected = if st.chosen.contains(&i) { Some(i) } else { st.chosen.last().copied() };
        self.count_chosen();
    }

    /// In fondo a Esplora: quante voci sono scelte e quanto pesano.
    fn count_chosen(&mut self) {
        let st = &mut self.files;
        st.message = if st.chosen.len() > 1 {
            let size: u64 = st.chosen.iter().filter_map(|&k| st.entries.get(k)).map(|e| e.size).sum();
            (tf!("{} elementi selezionati, {}", "{} items selected, {}", st.chosen.len(), human(size)), C_DIM())
        } else {
            (String::new(), C_DIM())
        };
    }

    /// Una riga e' stata premuta: sul nome si trascinano i file, piu' a destra si scelgono righe vicine.
    pub(super) fn files_grab(&mut self, i: usize) {
        let Some(e) = self.files.entries.get(i) else { return };
        let (cx, _) = self.windows[self.index_of(Kind::Files)].origin();
        let name = 186 + text_width(shown_name(&self.files.cwd, &e.name)) + 8;
        let fixed = self.files.searched || matches!(self.files.cwd.as_str(), "/" | "/rete" | "/esterni") || self.files.cwd.starts_with(vfs::TRASH);
        self.files.drag = if self.mx - cx <= name && !fixed {
            FDrag::Move(self.mx, self.my, false)
        } else {
            self.choose(i);
            FDrag::Rows(i)
        };
    }

    /// Clic nel vuoto sotto l'elenco.
    pub(super) fn files_empty(&mut self) {
        if self.files.preview.is_some() || self.files.ask.is_some() {
            return;
        }
        self.files.chosen.clear();
        self.files.selected = None;
        self.files.message = (String::new(), C_DIM());
        if let Some(n) = self.files.entries.len().checked_sub(1) {
            self.files.drag = FDrag::Rows(n + 1);
        }
        self.stale(Kind::Files);
    }

    /// La riga di Esplora sotto il puntatore, anche oltre la fine dell'elenco.
    fn row_here(&self) -> usize {
        let (_, cy) = self.windows[self.index_of(Kind::Files)].origin();
        let rows = self.files_rows() as i32;
        self.files.scroll + ((self.my - cy - 74).max(0) / ROW_H).min(rows) as usize
    }

    pub(super) fn files_move(&mut self, down: bool) {
        DIRTY.store(true, Ordering::Release);
        self.stale(Kind::Files);
        match self.files.drag {
            FDrag::Rows(from) if down => {
                let (to, n) = (self.row_here(), self.files.entries.len());
                let st = &mut self.files;
                st.chosen = (from.min(to)..=from.max(to)).filter(|&i| i < n).collect();
                (st.selected, st.anchor) = (st.chosen.last().copied(), Some(from.min(n.saturating_sub(1))));
                self.count_chosen();
            }
            FDrag::Move(x, y, false) if down => {
                if (self.mx - x).abs() + (self.my - y).abs() > 6 {
                    self.files.drag = FDrag::Move(x, y, true);
                }
            }
            FDrag::Move(_, _, true) if !down => {
                self.files.drag = FDrag::None;
                self.files_drop();
            }
            // Un clic senza spostare lascia scelta solo la voce premuta.
            FDrag::Move(..) if !down => {
                self.files.drag = FDrag::None;
                if let Some(i) = self.files.selected {
                    self.choose(i);
                }
            }
            _ if !down => self.files.drag = FDrag::None,
            _ => {}
        }
    }

    /// Voci di Esplora lasciate sulla scrivania o su una cartella.
    fn files_drop(&mut self) {
        let (x, y, cwd) = (self.mx, self.my, self.files.cwd.clone());
        let names = self.chosen();
        let to = match self.window_at(x, y) {
            Some(w) if self.windows[w].kind == Kind::Files => {
                let (cx, cy) = self.windows[w].origin();
                if x - cx < 150 || y - cy < 74 || y - cy > self.windows[w].ch - 28 {
                    return;
                }
                match self.files.entries.get(self.row_here()).filter(|e| e.is_dir && !names.contains(&e.name)) {
                    Some(e) => vfs::join(&cwd, &e.name),
                    None => return,
                }
            }
            Some(_) => return,
            None if self.desktop_icons().iter().any(|d| d.4 == Action::Folder(vfs::TRASH) && (d.0..d.0 + 84).contains(&x) && (d.1..d.1 + 84).contains(&y)) => vfs::TRASH.into(),
            None => match self.desk_at(x, y).map(|i| &self.desk.entries[i]).filter(|e| e.is_dir) {
                Some(e) => vfs::join(DIR, &e.name),
                None => DIR.into(),
            },
        };
        if to == vfs::TRASH {
            if !read_only(&cwd) {
                self.trash_files(&cwd, &names);
            }
            return;
        }
        // Nello stesso disco si sposta, da un altro si copia.
        let disk = |p: &str| p.split('/').take(if p.starts_with("/esterni") || p.starts_with("/rete") { 3 } else { 2 }).collect::<Vec<_>>().join("/");
        let moving = !read_only(&cwd) && disk(&cwd) == disk(&to);
        let l: Vec<String> = names.iter().map(|n| vfs::join(&cwd, n)).collect();
        if let Err(e) = crate::copia::start(&l, &to, moving) {
            self.tell(&cwd, Err(e));
        }
    }

    /// Frecce in Esplora: cambiano la voce scelta, con Maiusc ne aggiungono.
    pub(super) fn files_step(&mut self, by: i32) {
        let n = self.files.entries.len() as i32;
        if n == 0 || self.files.preview.is_some() {
            return;
        }
        let i = self.files.selected.map(|i| (i as i32 + by).clamp(0, n - 1)).unwrap_or(0) as usize;
        let rows = self.files_rows();
        let st = &mut self.files;
        if self.keys.held(50) || self.keys.held(62) {
            let a = st.anchor.unwrap_or(i);
            st.chosen = (a.min(i)..=a.max(i)).collect();
        } else {
            (st.chosen, st.anchor) = (alloc::vec![i], Some(i));
        }
        st.selected = Some(i);
        st.scroll = st.scroll.clamp((i + 1).saturating_sub(rows), i);
        self.count_chosen();
        self.stale(Kind::Files);
    }

    // ---------------- testo del Terminale ----------------

    pub(super) fn term_chosen(&self) -> bool {
        let mut on = false;
        term(|c| on = !c.chosen_text().is_empty());
        on
    }

    pub(super) fn term_copy(&mut self) -> bool {
        let mut s = String::new();
        term(|c| {
            s = c.chosen_text();
            c.unselect();
        });
        if s.is_empty() {
            return false;
        }
        crate::ospite::copy(&s);
        DIRTY.store(true, Ordering::Release);
        true
    }

    pub(super) fn choose_all(&mut self) {
        let n = self.files.entries.len();
        self.files.chosen = (0..n).collect();
        self.files.selected = n.checked_sub(1);
        self.files.anchor = Some(0);
        self.files.message = (tf!("{} elementi selezionati", "{} items selected", n), C_DIM());
    }

    pub(super) fn files_menu(&mut self, row: Option<usize>) -> Vec<Item> {
        let mut l = Vec::new();
        let cwd = self.files.cwd.clone();
        if self.files.searched || cwd == "/" || cwd == "/rete" || cwd == "/esterni" {
            if let Some(i) = row {
                self.choose(i);
                l.push(item(Icon::Folder, t("Apri", "Open"), "", Action::FileOpen));
            }
            return l;
        }
        let ro = read_only(&cwd);
        let Some(i) = row else {
            self.files.chosen.clear();
            self.files.selected = None;
            if cwd.starts_with(vfs::TRASH) {
                l.push(item(Icon::Trash, t("Svuota il cestino", "Empty the trash"), "", Action::EmptyTrash));
                return l;
            }
            if !ro {
                l.push(group(Icon::Folder, t("Nuovo", "New"), alloc::vec![
                    item(Icon::Folder, t("Cartella", "Folder"), "", Action::NewFolder),
                    item(Icon::Note, t("Documento di testo", "Text document"), "", Action::NewFile),
                ]));
                if !self.files.held.0.is_empty() {
                    l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", Action::FilePaste));
                }
                line(&mut l);
            }
            l.push(item(Icon::Table, t("Seleziona tutto", "Select all"), "Ctrl+A", Action::FileAll));
            l.push(item(Icon::Search, t("Cerca qui", "Search here"), "Ctrl+F", Action::FileFind));
            l.push(item(Icon::Update, t("Aggiorna", "Refresh"), "F5", Action::FileRefresh));
            l.push(item(Icon::Terminal, t("Apri il Terminale qui", "Open Terminal here"), "", Action::FileTerminal));
            line(&mut l);
            l.push(item(Icon::Gear, t("Proprietà", "Properties"), "", Action::FileInfo));
            return l;
        };
        if !self.files.chosen.contains(&i) {
            (self.files.chosen, self.files.anchor) = (alloc::vec![i], Some(i));
        }
        self.files.selected = Some(i);
        let one = self.files.chosen.len() == 1;
        if cwd.starts_with(vfs::TRASH) {
            l.push(item(Icon::Update, t("Ripristina", "Restore"), "", Action::Untrash));
            l.push(item(Icon::Trash, t("Elimina per sempre", "Delete forever"), t("Canc", "Del"), Action::Delete));
            line(&mut l);
            l.push(item(Icon::Gear, t("Proprietà", "Properties"), "", Action::FileInfo));
            return l;
        }
        let e = self.files.entries[i].clone();
        if one {
            l.push(item(if e.is_dir { Icon::Folder } else { orbita::file_look(&e.name).1 }, t("Apri", "Open"), t("Invio", "Enter"), Action::FileOpen));
            if !e.is_dir && crate::launch::with(&e.name) {
                l.push(item(Icon::Play, t("Apri con…", "Open with…"), "", Action::FileWith));
            }
            if self.files.cwd.starts_with("/dati") {
                l.push(item(Icon::Shield, t("Controlla con l'antivirus", "Check with the antivirus"), "", Action::FileScan));
            }
            line(&mut l);
        }
        if !ro {
            l.push(item(Icon::Close, t("Taglia", "Cut"), "Ctrl+X", Action::FilePick(true)));
        }
        l.push(item(Icon::Text, t("Copia", "Copy"), "Ctrl+C", Action::FilePick(false)));
        if !ro {
            l.push(item(Icon::Bag, t("Comprimi in .zip", "Compress to .zip"), "", Action::FileZip));
        }
        if one && !e.is_dir && crate::stampa::prints(&e.name) {
            l.push(item(Icon::Printer, t("Stampa", "Print"), "", Action::FilePrint));
        }
        if one && e.is_dir && cwd.starts_with("/dati") && e.name != "Cestino" {
            l.push(item(Icon::Share, t("Condividi", "Share"), "", Action::FileShare));
        }
        if one && !e.is_dir && pic::is_image(&e.name) {
            l.push(item(Icon::Palette, t("Usa come sfondo", "Use as wallpaper"), "", Action::SetWallpaper));
        }
        if one && cwd != DIR {
            l.push(item(Icon::Share, t("Collegamento sulla scrivania", "Shortcut on the desktop"), "", Action::FileLink));
        }
        line(&mut l);
        if !ro {
            if one {
                l.push(item(Icon::Note, t("Rinomina", "Rename"), "F2", Action::Rename));
            }
            l.push(item(Icon::Trash, if cwd.starts_with("/dati") { t("Sposta nel cestino", "Move to trash") } else { t("Elimina", "Delete") }, t("Canc", "Del"), Action::Delete));
        }
        l.push(item(Icon::Gear, t("Proprietà", "Properties"), "", Action::FileInfo));
        l
    }

    /// Collegamento sulla scrivania a quello che e' scelto in Esplora.
    pub(super) fn link_chosen(&mut self) {
        for n in self.chosen() {
            let p = vfs::join(&self.files.cwd, &n);
            self.link(DIR, &n, format!("apri={p}\n"));
        }
    }

    // ---------------- la scrivania ----------------

    /// Ogni secondo: se qualcuno ha scritto sul disco dei dati si rilegge la cartella.
    pub(super) fn desk_tick(&mut self) {
        let now = vfs::TOUCHED.load(Ordering::Relaxed);
        if self.desk.seen == Some(now) || self.desk.busy() {
            return;
        }
        if self.desk.seen.is_none() {
            let _ = vfs::with(|v| if v.data.is_none() || v.exists(DIR) { Ok(()) } else { v.mkdir(DIR) });
            return self.desk_refresh();
        }
        self.desk.seen = Some(now);
        let list = vfs::with(|v| v.list(DIR)).unwrap_or_default();
        let list: Vec<_> = list.iter().filter(|e| !e.name.starts_with('.')).collect();
        if list.len() != self.desk.entries.len() || !list.iter().all(|e| self.desk.entries.iter().any(|o| o.name == e.name)) {
            self.desk_refresh();
        }
    }

    pub(super) fn desk_refresh(&mut self) {
        let list = vfs::with(|v| v.list(DIR)).unwrap_or_default();
        let raw = vfs::with(|v| v.read(PLACES)).unwrap_or_default();
        let st = &mut self.desk;
        st.seen = Some(vfs::TOUCHED.load(Ordering::Relaxed));
        st.entries = list.into_iter().filter(|e| !e.name.starts_with('.')).collect();
        match st.sort {
            1 => st.entries.sort_by_key(|e| (!e.is_dir, e.name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default(), e.name.to_lowercase())),
            2 => st.entries.sort_by_key(|e| core::cmp::Reverse(e.modified)),
            _ => {}
        }
        st.fixed = String::from_utf8_lossy(&raw)
            .lines()
            .filter_map(|l| {
                let mut p = l.split('\t');
                Some((String::from(p.next()?), (p.next()?.parse().ok()?, p.next()?.parse().ok()?)))
            })
            .filter(|(n, _)| st.entries.iter().any(|e| e.name == *n))
            .collect();
        let names: Vec<&str> = st.entries.iter().map(|e| e.name.as_str()).collect();
        st.sel.retain(|n| names.contains(&n.as_str()));
        let look = |e: &vfs::VEntry| {
            if e.is_dir {
                return (0xFFB45E, Icon::Folder);
            }
            if !e.name.ends_with(LINK) {
                return orbita::file_look(&e.name);
            }
            match target(&vfs::join(DIR, &e.name)) {
                Some((true, p)) if vfs::with(|v| v.entry(&p)).is_ok_and(|x| x.is_dir) => (0xFFB45E, Icon::Folder),
                Some((true, p)) => orbita::file_look(&p),
                Some((false, k)) => self.orbita.all.iter().find(|i| orbita::key(i) == k).map(|i| (i.color, i.icon)).unwrap_or((0xA9B2C0, Icon::Share)),
                None => (0xA9B2C0, Icon::Share),
            }
        };
        let looks = self.desk.entries.iter().map(look).collect();
        self.desk.looks = looks;
        self.desk_arrange();
        DIRTY.store(true, Ordering::Release);
    }

    /// Colonne e righe che stanno nello schermo.
    fn grid(&self) -> (i32, i32) {
        let top = settings::bars().1 + 18;
        (((self.fb.w as i32 - 104) / STEP).max(1), ((self.fb.h as i32 - top - DOCK_H) / STEP).max(FIXED + 1))
    }

    /// Da' un posto a ogni icona: quello scelto dall'utente, altrimenti il primo libero da sinistra.
    pub(super) fn desk_arrange(&mut self) {
        let (cols, rows) = self.grid();
        let st = &mut self.desk;
        let good = |c: (i32, i32)| (0..cols).contains(&c.0) && (0..rows).contains(&c.1) && (c.0 > 0 || c.1 >= FIXED);
        let mut taken: Vec<(i32, i32)> = Vec::new();
        let mut cells: Vec<Option<(i32, i32)>> = Vec::new();
        for e in &st.entries {
            let c = st.fixed.iter().find(|f| f.0 == e.name).map(|f| f.1).filter(|c| good(*c) && !taken.contains(c));
            taken.extend(c);
            cells.push(c);
        }
        let mut next = (0..cols).flat_map(|c| (0..rows).map(move |r| (c, r))).filter(|c| good(*c));
        st.cells = cells
            .into_iter()
            .map(|c| c.unwrap_or_else(|| next.by_ref().find(|c| !taken.contains(c)).unwrap_or((-1, -1))))
            .collect();
    }

    fn corner(&self, c: (i32, i32)) -> (i32, i32) {
        (18 + c.0 * STEP, settings::bars().1 + 18 + c.1 * STEP)
    }

    fn desk_at(&self, x: i32, y: i32) -> Option<usize> {
        self.desk.cells.iter().position(|&c| {
            let (cx, cy) = self.corner(c);
            c.0 >= 0 && (cx..cx + 84).contains(&x) && (cy..cy + 88).contains(&y)
        })
    }

    pub(super) fn draw_desk(&mut self) {
        let (mx, my) = (self.mx, self.my);
        let free = self.menu.is_none() && self.window_at(mx, my).is_none();
        for (x, y, name, icon, _) in self.desktop_icons() {
            let over = free && (x..x + 84).contains(&mx) && (y..y + 84).contains(&my);
            Self::draw_icon(&mut self.back, &self.wallpaper, x, y, name, icon, match icon { Icon::Folder => 0xFFB45E, Icon::Trash => 0xA9B6CC, _ => 0x7CB8FF }, over, false);
        }
        let hover = if free { self.desk_at(mx, my) } else { None };
        let (dx, dy) = if let Hold::Drag(x, y) = self.desk.hold { (mx - x, my - y) } else { (0, 0) };
        for pass in [false, true] {
            for i in 0..self.desk.entries.len() {
                let on = self.desk.sel.contains(&self.desk.entries[i].name);
                // Quelle trascinate si disegnano dopo, sopra le altre.
                if self.desk.cells[i].0 < 0 || (on && (dx, dy) != (0, 0)) != pass {
                    continue;
                }
                let e = &self.desk.entries[i];
                let (color, icon) = self.desk.looks[i];
                let (x, y) = self.corner(self.desk.cells[i]);
                let (x, y) = if pass { (x + dx, y + dy) } else { (x, y) };
                Self::draw_icon(&mut self.back, &self.wallpaper, x, y, plain(&e.name), icon, color, hover == Some(i), on);
                if e.name.ends_with(LINK) {
                    // La freccetta dei collegamenti.
                    let c = &mut self.back;
                    c.round_rect(x + 12, y + 36, 18, 18, 5, C_BORDER());
                    c.round_rect(x + 13, y + 37, 16, 16, 4, C_PANEL());
                    for k in 0..7 {
                        c.fill(x + 17 + k, y + 48 - k, 2, 1, C_TEXT());
                    }
                    c.fill(x + 19, y + 41, 6, 2, C_TEXT());
                    c.fill(x + 23, y + 41, 2, 6, C_TEXT());
                }
            }
        }
        if let Hold::Box(x, y) = self.desk.hold {
            let (x0, y0, x1, y1) = (x.min(mx), y.min(my), x.max(mx), y.max(my));
            self.back.fill_alpha(x0, y0, x1 - x0, y1 - y0, settings::accent(), 50);
            self.back.rect_outline(x0, y0, x1 - x0, y1 - y0, settings::accent());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icon(c: &mut Canvas, back: &Canvas, x: i32, y: i32, name: &str, icon: Icon, color: u32, over: bool, on: bool) {
        let acc = settings::accent();
        // Un nome lungo va su due righe, se si puo' tra una parola e l'altra.
        let (mut one, mut two) = (String::from(name), String::new());
        if width(Font::Ui, name) > 88 {
            let fits = |i: &usize| width(Font::Ui, name[..*i].trim_end()) <= 88;
            let cut = name.char_indices().filter(|(_, c)| matches!(c, ' ' | '-' | '_')).map(|(i, c)| i + c.len_utf8()).filter(fits).last();
            let cut = cut.or_else(|| name.char_indices().map(|(i, _)| i).filter(fits).last()).unwrap_or(0);
            one = name[..cut].trim_end().into();
            two = gfx::fit(Font::Ui, &name[cut..], 88);
        }
        if on {
            c.fill_alpha(x - 2, y - 3, 88, if two.is_empty() { 78 } else { 93 }, acc, 70);
        }
        c.shadow(x + 18, y + 5, 48, 48, 8, 60);
        c.tile(icon, x + 18, y + 1 - over as i32, 48, color);
        // Il nome sta sullo sfondo: scuro sul chiaro, altrimenti bianco con un'ombra.
        let p = back.px[(y + 64).clamp(0, back.h as i32 - 1) as usize * back.w + (x + 42).clamp(0, back.w as i32 - 1) as usize];
        let dark = (p >> 16 & 255) + (p >> 8 & 255) * 2 + (p & 255) > 640;
        for (k, s) in [&one, &two].into_iter().enumerate() {
            let (nx, ny) = (x + 42 - width(Font::Ui, s) / 2, y + 55 + k as i32 * 15);
            if dark {
                c.text(nx, ny, s, 0x14233A);
                continue;
            }
            for (dx, dy) in [(1, 1), (0, 1), (1, 2), (-1, 1), (0, 2)] {
                c.text(nx + dx, ny + dy, s, 0x0A1424);
            }
            c.text(nx, ny, s, 0xFFFFFF);
        }
    }

    /// Tasto sinistro premuto sulla scrivania.
    pub(super) fn desk_press(&mut self) {
        self.desk.focus = true;
        self.sync_focus();
        let ctrl = self.keys.held(37) || self.keys.held(105);
        let (x, y) = (self.mx, self.my);
        if let Some(d) = self.desktop_icons().iter().find(|d| (d.0..d.0 + 84).contains(&x) && (d.1..d.1 + 84).contains(&y)) {
            self.desk.sel.clear();
            return self.act(d.4);
        }
        let Some(i) = self.desk_at(x, y) else {
            if !ctrl {
                self.desk.sel.clear();
            }
            self.desk.hold = Hold::Box(x, y);
            return;
        };
        let name = self.desk.entries[i].name.clone();
        let now = interrupts::uptime_ms();
        let double = self.desk.last_click.0 == name && now - self.desk.last_click.1 < 500;
        self.desk.last_click = (name.clone(), now);
        if ctrl {
            match self.desk.sel.iter().position(|n| *n == name) {
                Some(k) => {
                    self.desk.sel.remove(k);
                }
                None => self.desk.sel.push(name),
            }
            return;
        }
        if !self.desk.sel.contains(&name) {
            self.desk.sel = alloc::vec![name];
        }
        if double {
            self.desk.last_click.1 = 0;
            return self.desk_act(De::Open);
        }
        self.desk.hold = Hold::Icon(x, y);
    }

    /// Movimento o rilascio mentre si trascina qualcosa sulla scrivania.
    pub(super) fn desk_move(&mut self, down: bool) {
        let (x, y) = (self.mx, self.my);
        DIRTY.store(true, Ordering::Release);
        match self.desk.hold {
            Hold::Icon(a, b) if down => {
                if (x - a).abs() + (y - b).abs() > 6 {
                    self.desk.hold = Hold::Drag(a, b);
                }
            }
            Hold::Box(a, b) if down => {
                let r = (a.min(x), b.min(y), a.max(x), b.max(y));
                let on: Vec<String> = (0..self.desk.entries.len())
                    .filter(|&i| {
                        let (cx, cy) = self.corner(self.desk.cells[i]);
                        self.desk.cells[i].0 >= 0 && cx + 14 < r.2 && cx + 70 > r.0 && cy < r.3 && cy + 74 > r.1
                    })
                    .map(|i| self.desk.entries[i].name.clone())
                    .collect();
                self.desk.sel = on;
            }
            _ if down => {}
            h => {
                self.desk.hold = Hold::None;
                match h {
                    Hold::Drag(a, b) => self.desk_drop(x - a, y - b),
                    // Un clic senza spostare lascia scelta solo l'icona premuta.
                    Hold::Icon(..) => self.desk.sel = alloc::vec![self.desk.last_click.0.clone()],
                    _ => {}
                }
            }
        }
    }

    fn desk_drop(&mut self, dx: i32, dy: i32) {
        let (x, y) = (self.mx, self.my);
        let names = self.desk.sel.clone();
        // Sopra una finestra di Esplora: si spostano in quella cartella.
        if let Some(w) = self.window_at(x, y) {
            if self.windows[w].kind == Kind::Files && !read_only(&self.files.cwd) && self.files.cwd != DIR {
                let to = self.files.cwd.clone();
                if to.starts_with(vfs::TRASH) {
                    return self.trash_files(DIR, &names);
                }
                return self.desk_send(&names, &to);
            }
            return;
        }
        if self.desktop_icons().iter().any(|d| d.4 == Action::Folder(vfs::TRASH) && (d.0..d.0 + 84).contains(&x) && (d.1..d.1 + 84).contains(&y)) {
            return self.trash_files(DIR, &names);
        }
        if let Some(e) = self.desk_at(x, y).map(|i| &self.desk.entries[i]).filter(|e| e.is_dir && !names.contains(&e.name)) {
            let to = vfs::join(DIR, &e.name);
            return self.desk_send(&names, &to);
        }
        // Altrove: ogni icona va nel posto piu' vicino a dove e' stata lasciata.
        let (cols, rows) = self.grid();
        let near = |v: i32| if v >= 0 { (v + STEP / 2) / STEP } else { (v - STEP / 2) / STEP };
        let (dc, dr) = (near(dx), near(dy));
        let moved: Vec<(String, (i32, i32))> = (0..self.desk.entries.len())
            .filter(|&i| names.contains(&self.desk.entries[i].name))
            .map(|i| (self.desk.entries[i].name.clone(), ((self.desk.cells[i].0 + dc).clamp(0, cols - 1), (self.desk.cells[i].1 + dr).clamp(0, rows - 1))))
            .collect();
        // Anche le altre restano dove sono: spostarne una non deve far scorrere le vicine.
        let mut all: Vec<(String, (i32, i32))> = (0..self.desk.entries.len()).filter(|&i| self.desk.cells[i].0 >= 0).map(|i| (self.desk.entries[i].name.clone(), self.desk.cells[i])).collect();
        all.retain(|a| !names.contains(&a.0));
        all.extend(moved.into_iter().filter(|m| !(m.1.0 == 0 && m.1.1 < FIXED)));
        self.desk.fixed = all;
        self.desk_save();
        self.desk_arrange();
    }

    fn desk_send(&mut self, names: &[String], to: &str) {
        let l: Vec<String> = names.iter().map(|n| vfs::join(DIR, n)).collect();
        if let Err(e) = crate::copia::start(&l, to, true) {
            self.tell(DIR, Err(e));
        }
    }

    fn desk_save(&mut self) {
        let s: String = self.desk.fixed.iter().map(|(n, c)| format!("{n}\t{}\t{}\n", c.0, c.1)).collect();
        let _ = vfs::with(|v| if v.exists(DIR) { v.write(PLACES, s.as_bytes()) } else { Ok(()) });
    }

    pub(super) fn desk_menu(&mut self) {
        self.dismiss();
        self.desk.focus = true;
        self.sync_focus();
        let (x, y) = (self.mx, self.my);
        if let Some(d) = self.desktop_icons().iter().find(|d| (d.0..d.0 + 84).contains(&x) && (d.1..d.1 + 84).contains(&y)) {
            let mut l = alloc::vec![item(d.3, t("Apri", "Open"), "", d.4)];
            if d.4 == Action::Folder(vfs::TRASH) {
                l.push(item(Icon::Trash, t("Svuota il cestino", "Empty the trash"), "", Action::EmptyTrash));
            }
            return self.menu_open(l);
        }
        let de = Action::Desk;
        let mut l = Vec::new();
        let Some(i) = self.desk_at(x, y) else {
            self.desk.sel.clear();
            l.push(group(Icon::Folder, t("Nuovo", "New"), alloc::vec![
                item(Icon::Folder, t("Cartella", "Folder"), "", de(De::NewFolder)),
                item(Icon::Note, t("Documento di testo", "Text document"), "", de(De::NewFile)),
            ]));
            if !self.files.held.0.is_empty() {
                l.push(item(Icon::Note, t("Incolla", "Paste"), "Ctrl+V", de(De::Paste)));
            }
            line(&mut l);
            let s = self.desk.sort;
            let auto = self.desk.fixed.is_empty();
            l.push(group(Icon::Table, t("Disponi le icone", "Arrange icons"), alloc::vec![
                choice(t("Per nome", "By name"), auto && s == 0, de(De::Sort(0))),
                choice(t("Per tipo", "By type"), auto && s == 1, de(De::Sort(1))),
                choice(t("Per data", "By date"), auto && s == 2, de(De::Sort(2))),
            ]));
            l.push(item(Icon::Update, t("Aggiorna", "Refresh"), "F5", de(De::Refresh)));
            line(&mut l);
            l.push(item(Icon::Camera, t("Cattura una zona dello schermo", "Capture an area of the screen"), "Win+Shift+S", Action::Pick));
            l.push(item(Icon::Record, if crate::registra::on() { t("Ferma la registrazione dello schermo", "Stop the screen recording") } else { t("Registra lo schermo", "Record the screen") }, "Win+Alt+R", Action::Record));
            line(&mut l);
            l.push(item(Icon::Terminal, t("Apri il Terminale qui", "Open Terminal here"), "", de(De::Terminal)));
            l.push(item(Icon::Palette, t("Cambia sfondo", "Change wallpaper"), "", Action::Open(Kind::Custom)));
            l.push(item(Icon::Gear, t("Impostazioni schermo", "Display settings"), "", de(De::Screen)));
            return self.menu_open(l);
        };
        let e = self.desk.entries[i].clone();
        if !self.desk.sel.contains(&e.name) {
            self.desk.sel = alloc::vec![e.name.clone()];
        }
        let one = self.desk.sel.len() == 1;
        l.push(item(if e.is_dir { Icon::Folder } else { orbita::file_look(&e.name).1 }, t("Apri", "Open"), t("Invio", "Enter"), de(De::Open)));
        if one && !e.is_dir && crate::launch::with(&e.name) {
            l.push(item(Icon::Play, t("Apri con…", "Open with…"), "", de(De::With)));
        }
        line(&mut l);
        l.push(item(Icon::Close, t("Taglia", "Cut"), "Ctrl+X", de(De::Pick(true))));
        l.push(item(Icon::Text, t("Copia", "Copy"), "Ctrl+C", de(De::Pick(false))));
        l.push(item(Icon::Bag, t("Comprimi in .zip", "Compress to .zip"), "", de(De::Zip)));
        line(&mut l);
        if one {
            l.push(item(Icon::Note, t("Rinomina", "Rename"), "F2", de(De::Rename)));
        }
        l.push(item(Icon::Trash, t("Sposta nel cestino", "Move to trash"), t("Canc", "Del"), de(De::Trash)));
        l.push(item(Icon::Gear, t("Proprietà", "Properties"), "", de(De::Info)));
        self.menu_open(l);
    }

    pub(super) fn desk_act(&mut self, a: De) {
        let names = self.desk.sel.clone();
        match a {
            De::Open => {
                for n in names.iter().take(8) {
                    if let Some(e) = self.desk.entries.iter().find(|e| e.name == *n).cloned() {
                        self.open_file(&vfs::join(DIR, n), &e, true);
                    }
                }
            }
            De::With => {
                if let Some(n) = names.first() {
                    self.open_with(n, vfs::join(DIR, n));
                }
            }
            De::NewFolder | De::NewFile => {
                let _ = vfs::with(|v| if v.exists(DIR) { Ok(()) } else { v.mkdir(DIR) });
                let folder = a == De::NewFolder;
                let name = if folder { free(DIR, t("Nuova cartella", "New folder"), "") } else { free(DIR, t("Nuovo documento", "New document"), ".txt") };
                let path = vfs::join(DIR, &name);
                let r = vfs::with(|v| if folder { v.mkdir(&path) } else { v.write(&path, b"") });
                self.reload(DIR);
                if let Err(e) = r {
                    return self.tell(DIR, Err(e));
                }
                // Si sceglie subito il nome.
                self.desk.sel = alloc::vec![name];
                self.desk_act(De::Rename);
            }
            De::Pick(cut) => self.pick(DIR, &names, cut),
            De::Paste => {
                let _ = vfs::with(|v| if v.exists(DIR) { Ok(()) } else { v.mkdir(DIR) });
                self.paste_files(DIR);
            }
            De::Rename => {
                if let [n] = &names[..] {
                    self.ask_name(&vfs::join(DIR, n));
                }
            }
            De::Trash if names.is_empty() => {}
            De::Trash => self.trash_files(DIR, &names),
            De::Zip => self.zip_files(DIR, &names),
            De::Info => self.info(DIR, &names),
            De::All => self.desk.sel = self.desk.entries.iter().map(|e| e.name.clone()).collect(),
            De::Sort(s) => {
                self.desk.sort = s;
                self.desk.fixed.clear();
                let _ = vfs::with(|v| if v.exists(PLACES) { v.remove(PLACES) } else { Ok(()) });
                self.desk_refresh();
            }
            De::Refresh => self.desk_refresh(),
            De::Terminal => self.terminal_at(DIR),
            De::Screen => {
                self.panel_section(pannello::SCREEN);
                self.show(Kind::Panel);
            }
        }
        DIRTY.store(true, Ordering::Release);
    }

    /// Chiede il nuovo nome di un file. Il nome di adesso e' gia' scelto: scrivere lo sostituisce.
    pub(super) fn ask_name(&mut self, path: &str) {
        let name = path.rsplit('/').next().unwrap_or("");
        let mut d = dialogo::Dialog::new(dialogo::What::Rename(path.into()), t("Rinomina", "Rename"), "");
        d.field(t("Nome", "Name"), plain(name), false);
        d.fresh = true;
        d.buttons = alloc::vec![t("Conferma", "OK").into(), t("Annulla", "Cancel").into()];
        self.dialog_open(d);
    }

    /// Rinomina dalla finestra di domanda.
    pub(super) fn rename_at(&mut self, path: &str, name: &str) -> Result<(), &'static str> {
        if name.is_empty() || name.contains('/') {
            return Err("il nome non puo' contenere /");
        }
        let old = path.rsplit('/').next().unwrap_or("");
        let folder = vfs::with(|v| v.entry(path)).is_ok_and(|e| e.is_dir);
        let new = match old.rsplit_once('.') {
            _ if old.ends_with(LINK) => format!("{name}{LINK}"),
            // Chi scrive solo il nome non deve perdere il tipo del file.
            Some((b, x)) if !folder && !b.is_empty() && !name.contains('.') => format!("{name}.{x}"),
            _ => String::from(name),
        };
        if new != old {
            vfs::with(|v| v.rename(path, &new))?;
            if vfs::parent(path) == DIR {
                if let Some(f) = self.desk.fixed.iter_mut().find(|f| f.0 == old) {
                    f.0 = new.clone();
                    self.desk_save();
                }
                self.desk.sel = alloc::vec![new.clone()];
            }
        }
        self.reload(&vfs::parent(path));
        if let Some(i) = self.files.entries.iter().position(|e| e.name == new).filter(|_| self.files.cwd == vfs::parent(path)) {
            (self.files.selected, self.files.chosen, self.files.anchor) = (Some(i), alloc::vec![i], Some(i));
        }
        Ok(())
    }

    pub(super) fn terminal_at(&mut self, dir: &str) {
        self.show(Kind::Terminal);
        crate::shell::type_command(&format!("cd {dir}"));
    }

    /// Tasti quando la scrivania ha la tastiera. Dice se il tasto e' stato usato.
    pub(super) fn desk_key(&mut self, key: &DecodedKey) -> bool {
        let a = match key {
            DecodedKey::Unicode('\u{3}') => De::Pick(false),
            DecodedKey::Unicode('\u{18}') => De::Pick(true),
            DecodedKey::Unicode('\u{16}') => De::Paste,
            DecodedKey::Unicode('\u{1}') => De::All,
            DecodedKey::Unicode('\u{7f}') | DecodedKey::RawKey(KeyCode::Delete) => De::Trash,
            DecodedKey::RawKey(KeyCode::F2) => De::Rename,
            DecodedKey::RawKey(KeyCode::F5) => De::Refresh,
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) if !self.desk.sel.is_empty() => De::Open,
            DecodedKey::Unicode('\u{1b}') | DecodedKey::RawKey(KeyCode::Escape) => {
                self.desk.sel.clear();
                return true;
            }
            _ => return false,
        };
        self.desk_act(a);
        true
    }
}
