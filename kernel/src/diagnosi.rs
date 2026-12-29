//! Controlli veri dietro ai problemi che Wolmuti AI riconosce. Il modello dice solo di quale problema
//! si parla: che cosa guardare, che cosa proporre e come rimediare e' scritto qui, e ogni rimedio
//! parte solo con il pulsante. Dopo si controlla di nuovo.

use crate::gui::Kind;
use crate::lingua::{err, t};
use crate::settings::{self, SETTINGS};
use crate::{audio, interrupts, launch, memory, net, process, schede, stampa, tf, vfs};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use smoltcp::wire::Ipv4Address;

/// Come li chiama il modello (ia/src/aiuto.rs, stesso ordine).
pub const NAMES: [(&str, &str); 8] = [
    ("problema-internet", "problem-internet"), ("problema-audio", "problem-sound"), ("problema-spazio", "problem-space"), ("problema-lento", "problem-slow"),
    ("problema-stampante", "problem-printer"), ("problema-programma", "problem-program"), ("problema-aggiornamento", "problem-update"), ("problema-altro", "problem-other"),
];
pub const OTHER: usize = 7;

pub fn title(i: usize) -> &'static str {
    [
        t("Internet o Wi-Fi", "Internet or Wi-Fi"), t("Suono", "Sound"), t("Spazio sul disco", "Disk space"), t("Computer lento", "Slow computer"),
        t("Stampante", "Printer"), t("Un programma", "A program"), t("Aggiornamento", "Update"), t("Altro", "Something else"),
    ][i]
}

#[derive(Clone)]
pub enum Fix {
    Volume,
    Chime,
    /// Chiede un indirizzo nuovo al router.
    Address,
    /// Usa un altro servizio dei nomi fino al riavvio.
    Names,
    EmptyTrash,
    Close(u32, String),
    Printers,
    Update,
    Open(Kind),
}

pub struct Row {
    pub good: bool,
    pub text: String,
}

pub struct Found {
    pub kind: usize,
    pub rows: Vec<Row>,
    pub say: String,
    /// Il rimedio, con il testo del pulsante e quello da scrivere nella segnalazione.
    pub fix: Option<(Fix, String, String)>,
    /// Domanda a cui solo chi usa il computer sa rispondere.
    pub ask: &'static str,
}

impl Found {
    fn row(&mut self, good: bool, text: impl Into<String>) -> bool {
        self.rows.push(Row { good, text: text.into() });
        good
    }
    fn fix(&mut self, f: Fix, button: impl Into<String>, note: impl Into<String>) {
        self.fix = Some((f, button.into(), note.into()));
    }
}

/// Aspetta tenendo vivi desktop e rete.
fn wait(ms: u64) {
    let end = interrupts::uptime_ms() + ms;
    while interrupts::uptime_ms() < end {
        net::poll();
        crate::shell::pump_keys();
        crate::gui::poll();
        process::relax();
    }
}

pub fn look(kind: usize) -> Found {
    let mut f = Found { kind, rows: Vec::new(), say: String::new(), fix: None, ask: t("Il problema c'è ancora?", "Is the problem still there?") };
    match kind {
        0 => internet(&mut f),
        1 => sound(&mut f),
        2 => space(&mut f),
        3 => slow(&mut f),
        4 => printer(&mut f),
        5 => program(&mut f),
        6 => update(&mut f),
        _ => other(&mut f),
    }
    f
}

fn internet(f: &mut Found) {
    f.ask = t("Adesso Internet funziona?", "Does the Internet work now?");
    let wifi = schede::wifi();
    let s = net::status();
    if !f.row(s.is_some() || wifi.is_some(), if s.is_some() || wifi.is_some() { t("Scheda di rete trovata", "Network card found") } else { t("Nessuna scheda di rete che sappiamo usare", "No network card that we can use") }) {
        f.say = t("Questo computer non ha una scheda che Universal OS sa usare. In Gestione periferiche vedi il suo nome: mandacelo con la segnalazione.", "This computer has no card that Universal OS can use. Device manager shows its name: send it to us with the report.").into();
        return f.fix(Fix::Open(Kind::Devices), t("Apri Gestione periferiche", "Open Device manager"), "");
    }
    let link = s.as_ref().is_some_and(|s| s.link);
    if !f.row(link, if link { t("Collegamento attivo", "Connection active") } else if wifi.is_some() { t("Nessuna rete Wi-Fi collegata e nessun cavo", "No Wi-Fi network joined and no cable") } else { t("Il cavo di rete è staccato", "The network cable is unplugged") }) {
        if wifi.is_some() {
            f.say = t("Scegli la tua rete dall'elenco e scrivi la password.", "Choose your network from the list and type its password.").into();
            f.fix(Fix::Open(Kind::Net), t("Mostra le reti", "Show the networks"), t("aperto l'elenco delle reti Wi-Fi", "opened the list of Wi-Fi networks"));
        } else {
            f.say = t("Controlla il cavo dalle due parti, computer e router, poi rispondi qui sotto.", "Check the cable at both ends, computer and router, then answer below.").into();
        }
        return;
    }
    let ip = s.as_ref().is_some_and(|s| s.ip.is_some());
    let fixed = !SETTINGS.lock().address.is_empty();
    if !f.row(ip, if ip { t("Indirizzo ricevuto", "Address received") } else { t("Il router non ha dato un indirizzo", "The router gave no address") }) {
        f.say = t("Lo chiedo di nuovo. Se non basta, spegni e riaccendi il router.", "I can ask for it again. If that is not enough, turn the router off and on.").into();
        return f.fix(Fix::Address, t("Chiedi un indirizzo", "Ask for an address"), t("chiesto un indirizzo nuovo al router", "asked the router for a new address"));
    }
    // Molti router non rispondono al ping: da solo non e' un guasto.
    let gateway = s.as_ref().and_then(|s| s.gateway);
    let router = gateway.is_some_and(|g| matches!(net::ping(g, 1), Ok(Some(_))));
    if router {
        f.row(true, t("Il router risponde", "The router answers"));
    }
    let site = net::resolve("wolmuti.com");
    let named = site.is_ok();
    f.row(named, if named { t("I nomi dei siti si trovano", "Site names are found") } else { t("I nomi dei siti non si trovano", "Site names are not found") });
    // Con i nomi guasti si prova un indirizzo scritto per numero.
    let out = net::port_open(site.unwrap_or(Ipv4Address::new(9, 9, 9, 9)), if named { 443 } else { 53 });
    f.row(out, if out { t("I siti rispondono", "Sites answer") } else { t("Dai siti non arriva risposta", "No answer from the sites") });
    if out && !named {
        f.say = t("La rete c'è, ma il servizio che traduce i nomi dei siti non risponde. Posso usarne un altro (Quad9) fino al riavvio.", "The network is there, but the service that translates site names does not answer. I can use another one (Quad9) until the restart.").into();
        f.fix(Fix::Names, t("Usa Quad9", "Use Quad9"), t("usato un altro servizio dei nomi (Quad9)", "used another name service (Quad9)"));
    } else if !out {
        f.say = if fixed {
            t("In Rete c'è un indirizzo scritto a mano: se è sbagliato non si esce. Controllalo nel Pannello.", "Network has an address typed by hand: if it is wrong, nothing gets out. Check it in the Control panel.").into()
        } else {
            t("Il computer è collegato al router, ma il router non arriva a Internet. Chiedo un indirizzo nuovo; se non basta, spegni e riaccendi il router.", "The computer reaches the router, but the router does not reach the Internet. I can ask for a new address; if that is not enough, turn the router off and on.").into()
        };
        if fixed {
            f.fix(Fix::Open(Kind::Panel), t("Apri il Pannello", "Open the Control panel"), "");
        } else {
            f.fix(Fix::Address, t("Chiedi un indirizzo", "Ask for an address"), t("chiesto un indirizzo nuovo al router", "asked the router for a new address"));
        }
    } else {
        f.say = t("Da qui Internet funziona. Se non si apre un solo sito, il guasto può essere suo.", "The Internet works from here. If only one site does not open, the fault may be theirs.").into();
    }
}

fn sound(f: &mut Found) {
    f.ask = t("Adesso senti il suono?", "Can you hear the sound now?");
    let card = audio::name();
    if !f.row(card.is_some(), if card.is_some() { t("Scheda audio trovata", "Sound card found") } else { t("Nessuna scheda audio che sappiamo usare", "No sound card that we can use") }) {
        f.say = t("Senza una scheda che Universal OS sa usare non posso rimediare. Con la segnalazione ci arriva il suo nome.", "Without a card that Universal OS can use I cannot fix it. The report tells us its name.").into();
        return;
    }
    let v = SETTINGS.lock().volume;
    if !f.row(v >= 20, tf!("Volume al {}%", "Volume at {}%", v)) {
        f.say = t("Il volume è troppo basso. Lo porto al 60% e suono due note.", "The volume is too low. I can set it to 60% and play two notes.").into();
        return f.fix(Fix::Volume, t("Alza il volume", "Turn the volume up"), t("volume portato al 60%", "volume set to 60%"));
    }
    f.say = t("Da qui è tutto a posto. Suono due note: se non le senti, guarda che casse o cuffie siano accese e nella presa giusta.", "Everything looks right from here. I can play two notes: if you do not hear them, check that speakers or headphones are on and in the right socket.").into();
    f.fix(Fix::Chime, t("Suona due note", "Play two notes"), t("suonate due note di prova", "played two test notes"));
}

fn trash() -> usize {
    vfs::with(|v| v.list(vfs::TRASH)).map(|l| l.iter().filter(|e| !vfs::ORIGINS.ends_with(e.name.as_str())).count()).unwrap_or(0)
}

/// (libero, totale) della partizione dei documenti e di quella del sistema.
pub fn room() -> [(u64, u64); 2] {
    vfs::with(|v| {
        let d = v.data.as_ref().map(|d| (d.free_bytes(), d.total_bytes())).unwrap_or_default();
        let s = v.system.as_ref().and_then(|s| s.usage().ok()).map(|(all, used)| (all - used, all)).unwrap_or_default();
        [d, s]
    })
}
fn tight((free, all): (u64, u64)) -> bool {
    free < (all / 8).min(5 << 30)
}

fn space(f: &mut Found) {
    f.ask = t("Adesso riesci a salvare?", "Can you save now?");
    let [d, s] = room();
    let h = crate::gui::human;
    f.row(!tight(d), tf!("Documenti: {} liberi su {}", "Documents: {} free of {}", h(d.0), h(d.1)));
    f.row(!tight(s), tf!("Sistema e programmi: {} liberi su {}", "System and programs: {} free of {}", h(s.0), h(s.1)));
    let n = trash();
    if !vfs::with(|v| v.installed) {
        f.say = t("Sei in prova dalla ISO: i documenti stanno in memoria e il posto è poco. Installando il sistema usi tutto il disco.", "You are trying the system from the ISO: documents are kept in memory and room is small. Installing the system uses the whole disk.").into();
    } else if n > 0 && tight(d) {
        f.say = tf!("Nel Cestino ci sono {} elementi che occupano posto. Svuotandolo spariscono per sempre: guardaci prima, se non sei sicuro.", "The Trash holds {} items that take up room. Emptying it deletes them forever: look inside first if you are not sure.", n);
        f.fix(Fix::EmptyTrash, t("Svuota il Cestino per sempre", "Empty the Trash forever"), t("svuotato il Cestino", "emptied the Trash"));
    } else if tight(s) {
        f.say = t("Il posto dei programmi è quasi finito: togli dallo Store quelli che non usi.", "Room for programs is almost gone: remove the ones you do not use from the Store.").into();
        f.fix(Fix::Open(Kind::Shop), t("Apri lo Store", "Open the Store"), "");
    } else if tight(d) {
        f.say = t("Il Cestino è vuoto. Sposta i file grandi su un altro disco: di solito stanno in Scaricati e Video.", "The Trash is empty. Move large files to another disk: they are usually in Downloads and Videos.").into();
        f.fix(Fix::Open(Kind::Files), t("Apri Esplora", "Open Files"), "");
    } else {
        f.say = t("C'è posto. Se il messaggio torna, guarda se stavi salvando su una chiavetta: potrebbe essere piena lei.", "There is room. If the message comes back, check whether you were saving to a USB stick: that may be the full one.").into();
    }
}

/// I programmi di chi usa il computer (non i servizi del sistema): (numero, nome, ms di processore, MB).
fn mine() -> Vec<(u32, String, u64, u64)> {
    let uid = crate::utenti::uid();
    let names = crate::smp::with_bkl(|| process::PROCS.g().values().filter(|p| p.p.g().uid == uid && !p.p.g().droid && !p.p.g().zombie).filter_map(|p| Some((p.pid, p.p.g().app.as_ref()?.name.clone()))).collect::<Vec<_>>());
    let l = process::list();
    names.into_iter().filter_map(|(pid, n)| l.iter().find(|i| i.pid == pid).map(|i| (pid, n, i.cpu_ms, i.mem_kb / 1024))).collect()
}

fn slow(f: &mut Found) {
    f.ask = t("Adesso va meglio?", "Is it better now?");
    let before = mine();
    let t0 = interrupts::uptime_ms();
    wait(1500);
    let ms = (interrupts::uptime_ms() - t0).max(1);
    let after = mine();
    let (free, all) = ((memory::free_pages() + crate::fs::cached_pages() as u64) * 4096, memory::total_pages() * 4096);
    let short = free < (all / 10).min(1 << 30);
    f.row(!short, tf!("Memoria: {} liberi su {}", "Memory: {} free of {}", crate::gui::human(free), crate::gui::human(all)));
    let [d, s] = room();
    if vfs::with(|v| v.installed) {
        f.row(!tight(d) && !tight(s), if tight(d) || tight(s) { t("Il disco è quasi pieno", "The disk is almost full") } else { t("Sul disco c'è posto", "The disk has room") });
    }
    let busy = after.iter().map(|p| (p, before.iter().find(|b| b.0 == p.0).map_or(0, |b| (p.2 - b.2.min(p.2)) * 100 / ms))).max_by_key(|p| p.1);
    let heavy = after.iter().max_by_key(|p| p.3);
    let pick = match (busy, heavy) {
        (Some((p, c)), _) if c >= 60 => {
            // Il nome del programma resta qui: nella segnalazione non va.
            f.row(false, t("Un programma usa da solo quasi un processore", "One program alone uses almost a whole processor"));
            Some(p)
        }
        (_, Some(p)) if short && p.3 > 300 => {
            f.row(false, t("Un programma occupa molta memoria", "One program takes up a lot of memory"));
            Some(p)
        }
        _ => {
            f.row(true, t("Nessun programma pesa troppo", "No program weighs too much"));
            None
        }
    };
    if let Some(p) = pick {
        f.say = tf!("Il programma è \"{}\". Se lo chiudo, quello che non hai salvato lì dentro va perso: se risponde ancora, salva prima.", "The program is \"{}\". If I close it, anything not saved in it is lost: if it still responds, save first.", p.1);
        f.fix(Fix::Close(p.0, p.1.clone()), tf!("Chiudi {}", "Close {}", p.1), t("chiuso il programma che pesava di più", "closed the heaviest program"));
    } else if tight(d) || tight(s) {
        f.say = t("Libera un po' di posto: scrivimi \"il disco è pieno\" e ti aiuto.", "Free some room: write \"the disk is full\" and I will help.").into();
    } else {
        f.say = t("Adesso niente pesa troppo. In Gestione attività vedi che cosa lavora quando rallenta.", "Nothing weighs too much right now. The Task manager shows what is working when it slows down.").into();
        f.fix(Fix::Open(Kind::Processes), t("Apri Gestione attività", "Open Task manager"), "");
    }
}

fn printer(f: &mut Found) {
    f.ask = t("Adesso stampa?", "Does it print now?");
    let l = stampa::printers();
    let again = t("cercata di nuovo la stampante", "looked for the printer again");
    if !f.row(!l.is_empty(), if l.is_empty() { t("Nessuna stampante aggiunta", "No printer added") } else { t("Stampante aggiunta", "Printer added") }) {
        f.say = t("La cerco tra quelle attaccate al computer e nella rete di casa. Accendila prima.", "I can look for it among those plugged into the computer and in the home network. Turn it on first.").into();
        return f.fix(Fix::Printers, t("Cerca la stampante", "Look for the printer"), again);
    }
    let host = l[0].at.split(['/', ':']).next().unwrap_or("").parse::<Ipv4Address>().ok();
    let ok = match host {
        Some(ip) => net::port_open(ip, 631),
        // Quelle USB non hanno un indirizzo di rete.
        None => !crate::usb::carta::list().is_empty(),
    };
    if f.row(ok, if ok { t("La stampante risponde", "The printer answers") } else { t("La stampante non risponde", "The printer does not answer") }) {
        f.say = t("Da qui è tutto a posto. Guarda sulla stampante: carta, inchiostro e luci di errore.", "Everything looks right from here. Look at the printer: paper, ink and error lights.").into();
    } else {
        f.say = t("Può essere spenta, o aver cambiato indirizzo. Accendila e la cerco di nuovo.", "It may be off, or have a new address. Turn it on and I will look for it again.").into();
        f.fix(Fix::Printers, t("Cerca la stampante", "Look for the printer"), again);
    }
}

fn program(f: &mut Found) {
    f.ask = t("Adesso il programma si apre?", "Does the program open now?");
    let linux = launch::linux();
    f.row(linux, if linux { t("Componenti per i programmi presenti", "Program components present") } else { t("Mancano i componenti per i programmi", "The program components are missing") });
    let free = (memory::free_pages() + crate::fs::cached_pages() as u64) * 4096;
    f.row(free > 500 << 20, tf!("Memoria libera: {}", "Free memory: {}", crate::gui::human(free)));
    let s = room()[1];
    if vfs::with(|v| v.installed) {
        f.row(!tight(s), tf!("Posto per i programmi: {}", "Room for programs: {}", crate::gui::human(s.0)));
    }
    if !linux {
        f.say = t("I programmi Linux, Windows e Mac hanno bisogno dei componenti dello Store: si scaricano una volta sola.", "Linux, Windows and Mac programs need the components from the Store: they are downloaded only once.").into();
        f.fix(Fix::Open(Kind::Shop), t("Apri lo Store", "Open the Store"), "");
    } else {
        f.say = t("Nello Store premi Aggiorna tutto, poi riapri il programma. Se non basta, mandaci la segnalazione e scrivi il nome del programma.", "Press Update all in the Store, then open the program again. If that is not enough, send us the report and write the program's name.").into();
        f.fix(Fix::Open(Kind::Shop), t("Apri lo Store", "Open the Store"), "");
    }
}

fn update(f: &mut Found) {
    f.ask = t("Adesso l'aggiornamento funziona?", "Does the update work now?");
    let disk = vfs::with(|v| v.installed);
    if !f.row(disk, if disk { t("Sistema installato sul disco", "System installed on the disk") } else { t("Sistema in prova dalla ISO", "System on trial from the ISO") }) {
        f.say = t("Si aggiorna solo un sistema installato: avvia dal disco, oppure usa \"Installa\" da questa ISO.", "Only an installed system can be updated: start from the disk, or use \"Install\" from this ISO.").into();
        return;
    }
    let web = net::resolve("raw.githubusercontent.com").is_ok_and(|ip| net::port_open(ip, 443));
    if !f.row(web, if web { t("Il sito degli aggiornamenti risponde", "The update site answers") } else { t("Il sito degli aggiornamenti non risponde", "The update site does not answer") }) {
        f.say = t("Prima serve Internet: scrivimi \"internet non va\" e lo controllo.", "The Internet is needed first: write \"the internet is not working\" and I will check it.").into();
        return;
    }
    f.say = t("Cerco di nuovo gli aggiornamenti: nella finestra leggi com'è andata.", "I can look for updates again: the window tells you how it went.").into();
    f.fix(Fix::Update, t("Cerca di nuovo", "Search again"), t("cercati di nuovo gli aggiornamenti", "searched for updates again"));
}

fn other(f: &mut Found) {
    let (_, missing) = crate::gui::devices();
    f.row(missing == 0, if missing == 0 { t("Tutte le periferiche hanno il loro driver", "All devices have their driver").into() } else { tf!("Periferiche senza driver: {}", "Devices without a driver: {}", missing) });
    let free = (memory::free_pages() + crate::fs::cached_pages() as u64) * 4096;
    f.row(free > 500 << 20, tf!("Memoria libera: {}", "Free memory: {}", crate::gui::human(free)));
    let net = net::configured();
    f.row(net, if net { t("Rete collegata", "Network connected") } else { t("Rete non collegata", "Network not connected") });
    f.ask = "";
    f.say = t("Questo non so risolverlo da sola. Posso preparare una segnalazione con quello che hai scritto e i dati tecnici: la rileggi prima di mandarla.", "I cannot solve this one by myself. I can prepare a report with what you wrote and the technical data: you read it before sending.").into();
    if missing > 0 {
        f.fix(Fix::Open(Kind::Devices), t("Apri Gestione periferiche", "Open Device manager"), "");
    }
}

/// Applica il rimedio. Le finestre le apre il desktop.
pub fn apply(f: &Fix) -> Result<String, String> {
    match f {
        Fix::Volume => {
            SETTINGS.lock().volume = 60;
            audio::VOLUME.store(60, Ordering::Relaxed);
            settings::save().map_err(err)?;
            audio::chime();
            wait(1200);
            Ok(t("Volume al 60%: ho suonato due note.", "Volume at 60%: I played two notes.").into())
        }
        Fix::Chime => {
            audio::chime();
            wait(1200);
            Ok(t("Ho suonato due note.", "I played two notes.").into())
        }
        Fix::Address => {
            net::renew();
            net::ensure_up().map_err(|_| t("Il router non risponde ancora.", "The router still does not answer.").to_string())?;
            Ok(t("Indirizzo nuovo ricevuto.", "New address received.").into())
        }
        Fix::Names => {
            net::set_dns(&[Ipv4Address::new(9, 9, 9, 9), Ipv4Address::new(149, 112, 112, 112)]).map_err(err)?;
            Ok(t("Ora uso Quad9.", "Now using Quad9.").into())
        }
        Fix::EmptyTrash => {
            vfs::with(|v| v.list(vfs::TRASH)?.iter().try_for_each(|e| v.remove(&vfs::join(vfs::TRASH, &e.name)))).map_err(err)?;
            crate::gui::files_changed();
            Ok(t("Cestino svuotato.", "Trash emptied.").into())
        }
        Fix::Close(pid, name) => {
            // Nel frattempo quel numero puo' essere passato a un altro.
            if !mine().iter().any(|p| p.0 == *pid && p.1 == *name) || !process::kill(*pid) {
                return Ok(t("Si era già chiuso.", "It had already closed.").into());
            }
            wait(500);
            Ok(tf!("{} è stato chiuso.", "{} was closed.", name))
        }
        Fix::Printers => stampa::search().map_err(|e| err(&e)),
        Fix::Update => {
            crate::aggiorna::ask(crate::aggiorna::Ask::Search);
            Ok(t("Cerco gli aggiornamenti.", "Looking for updates.").into())
        }
        Fix::Open(_) => Ok(String::new()),
    }
}

/// Il testo per la segnalazione: niente nomi di file, di reti o di programmi.
pub fn report(kind: usize, rows: &[Row], notes: &[String], solved: bool) -> String {
    let checks: Vec<String> = rows.iter().map(|r| format!("[{}] {}", if r.good { "+" } else { "!" }, r.text)).collect();
    format!(
        "{}: {}\n{}:\n{}\n{}: {}\n{}: {}",
        t("Problema", "Problem"), title(kind),
        t("Controlli", "Checks"), checks.join("\n"),
        t("Soluzione", "Solution"), if notes.is_empty() { t("nessuna", "none").to_string() } else { notes.join("; ") },
        t("Esito", "Outcome"), if solved { t("risolto, lo conferma chi usa il computer", "solved, confirmed by the user") } else { t("non risolto", "not solved") },
    )
}
