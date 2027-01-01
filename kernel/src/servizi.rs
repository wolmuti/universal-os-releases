//! Lavori del sistema chiesti dal desktop e svolti dal ciclo principale: ingresso e uscita degli
//! utenti, ora dalla rete, feedback, disinstallazione. Possono aspettare la rete o il disco.

use crate::launch::{self, Program, Remove};
use crate::lingua::{err, t};
use crate::process;
use crate::settings::{self, SETTINGS};
use crate::{gui, http, interrupts, net, smp, tf, time, utenti, vfs};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

pub enum Job {
    /// Entra come questo utente con questa password.
    Login(u32, String),
    /// Chiude tutto e torna alla schermata degli utenti.
    Logout,
    /// Come Logout, per il controllo dei genitori.
    TimeUp,
    /// Accende o spegne la VPN.
    Vpn(bool),
    AddUser(String, String, bool),
    /// L'amministratore cambia la password: serve la sua, se ne ha una.
    Password(u32, String),
    BecomeAdmin(String),
    /// Cifrare i documenti: controlla la password e prepara il codice di recupero.
    VaultStart(String),
    /// Il codice e' stato scritto da qualche parte: si esce e al ritorno si cifra.
    VaultGo,
    VaultOff(String),
    Remove(Program),
    Clock,
    Restore(String),
    /// Tutti i documenti cambiati nell'ultima ondata.
    RestoreWave,
    Feedback(Feedback),
    /// Una richiesta scritta nella finestra Wolmuti AI.
    Ask(String),
    /// Un lavoro sul testo: nome e testo.
    Write(&'static str, String),
    /// Controlla un problema (indice in `diagnosi::NAMES`).
    Look(usize),
    /// Applica un rimedio confermato e controlla di nuovo.
    Fix(usize, crate::diagnosi::Fix),
    /// Manda un documento alla stampante predefinita.
    Print(crate::stampa::What),
    AddPrinter(String),
    FindPrinters,
    /// E' stata attaccata una stampante (o uno scanner) USB.
    UsbPrinter(alloc::sync::Arc<crate::usb::carta::Paper>),
    /// true: anche nella rete.
    FindScanners(bool),
    Scan(crate::scansione::Wish),
    /// Un lavoro dell'Utilita' disco.
    Disk(usize, crate::dischi::Op),
}

#[derive(Clone, Default)]
pub struct Feedback {
    pub kind: &'static str,
    pub name: String,
    pub mail: String,
    pub message: String,
    pub text: String,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static NEXT_CLOCK: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn push(j: Job) {
    without_interrupts(|| JOBS.lock().push(j));
}

pub fn tick() {
    // Mentre si aspetta la rete il desktop continua a girare e potrebbe tornare qui.
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let job = without_interrupts(|| {
        let mut l = JOBS.lock();
        if l.is_empty() { None } else { Some(l.remove(0)) }
    });
    match job {
        Some(j) => run(j),
        None => {
            if crate::schede::SAVE.swap(false, Ordering::AcqRel) {
                let _ = settings::save();
            }
            crate::schede::poll();
            crate::dente::legame::save();
            let now = interrupts::uptime_ms();
            if now > NEXT_CLOCK.load(Ordering::Relaxed) && net::configured() && !SETTINGS.lock().clock_server.is_empty() {
                // Se il server non risponde si riprova piu' tardi, in silenzio.
                NEXT_CLOCK.store(now + 20 * 60_000, Ordering::Relaxed);
                let _ = clock();
            }
        }
    }
    BUSY.store(false, Ordering::Release);
}

fn clock() -> Result<(), &'static str> {
    let server = SETTINGS.lock().clock_server.clone();
    let ns = net::ask_time(&server)?;
    time::set_real(ns);
    NEXT_CLOCK.store(interrupts::uptime_ms() + 12 * 3_600_000, Ordering::Relaxed);
    crate::serial_log(format_args!("[ora] presa da {server}: {}", ns / 1_000_000_000));
    Ok(())
}

fn run(j: Job) {
    let done = |r: Result<String, String>| gui::panel_result(r);
    let s = |r: Result<(), &str>, ok: &str| done(r.map(|_| ok.to_string()).map_err(|e| err(e)));
    match j {
        Job::Login(id, password) => login(id, &password),
        Job::Logout => logout(),
        Job::Vpn(on) => {
            if on {
                match crate::vpn::start() {
                    Ok(()) => {
                        crate::muro::set_vpn(true);
                        done(Ok(t("VPN accesa: mi collego al server.", "VPN on: connecting to the server.").into()));
                    }
                    Err(e) => done(Err(e)),
                }
            } else {
                crate::vpn::stop();
                crate::muro::set_vpn(false);
                done(Ok(t("VPN spenta.", "VPN off.").into()));
            }
        }
        Job::TimeUp => {
            logout();
            gui::login_note(t("Il tempo al computer è finito: i programmi sono stati chiusi.", "Computer time is over: the programs were closed.").into());
        }
        Job::AddUser(name, password, admin) => s(utenti::add(&name, &password, admin), t("Utente creato.", "User created.")),
        Job::Password(id, password) => s(self::password(id, &password), if password.is_empty() { t("Password tolta.", "Password removed.") } else { t("Password cambiata.", "Password changed.") }),
        Job::BecomeAdmin(password) => {
            let u = utenti::current();
            if u.admin && utenti::check(&u, &password) {
                vfs::with(|v| v.cred = crate::ufs::ROOT_CRED);
                gui::admin_changed();
                done(Ok(t("Ora sei amministratore.", "You are now an administrator.").into()));
            } else {
                done(Err(t("Password sbagliata.", "Wrong password.").into()));
            }
        }
        Job::VaultStart(password) => {
            let u = utenti::current();
            if !u.locked() || !utenti::check(&u, &password) {
                done(Err(t("Password sbagliata.", "Wrong password.").into()));
            } else {
                match crate::cassaforte::prepare(&u, &password) {
                    Ok(c) => gui::vault_code(c),
                    Err(e) => done(Err(err(e))),
                }
            }
        }
        Job::VaultGo => match crate::cassaforte::create(&utenti::current()) {
            Ok(_) => {
                logout();
                gui::login_note(t("Entra con la tua password: poi cifro i documenti.", "Sign in with your password: then the documents are encrypted.").into());
            }
            Err(e) => done(Err(err(e))),
        },
        Job::VaultOff(password) => match crate::cassaforte::give_up(&utenti::current(), &password) {
            Ok(true) => {
                logout();
                gui::login_note(t("Entra con la tua password: poi tolgo la cifratura.", "Sign in with your password: then the encryption is removed.").into());
            }
            Ok(false) => done(Err(t("Password sbagliata.", "Wrong password.").into())),
            Err(e) => done(Err(err(e))),
        },
        Job::Remove(p) => {
            let r = remove(&p);
            gui::programs_changed();
            let wait = matches!(p.remove, Remove::Shop(_));
            done(r.map(|_| if wait { tf!("Tolgo {}…", "Removing {}…", p.name) } else { tf!("{} è stato tolto.", "{} was removed.", p.name) }));
        }
        Job::Clock => s(clock(), t("Ora aggiornata.", "Time updated.")),
        Job::Restore(f) => {
            let r = crate::guardia::restore(&f);
            gui::copies_changed();
            done(r.map(|p| tf!("Recuperato: {p}", "Restored: {p}")).map_err(|e| err(e)));
        }
        Job::RestoreWave => {
            let r = crate::guardia::restore_wave();
            gui::copies_changed();
            done(r.map(|n| tf!("Recuperati {n} documenti.", "{n} documents restored.")).map_err(|e| err(e)));
        }
        Job::Print(w) => gui::printed(crate::stampa::print(w)),
        Job::AddPrinter(h) => done(crate::stampa::add(&h).map(|n| tf!("Aggiunta: {n}", "Added: {n}")).map_err(|e| err(&e))),
        Job::FindScanners(wide) => gui::scanners_found(crate::scansione::find(wide), wide),
        Job::Scan(w) => {
            let mut last = (0, 0);
            let r = crate::scansione::scan(w.clone(), &mut |n, b| {
                let now = interrupts::uptime_ms();
                if n != last.0 || now > last.1 + 200 {
                    last = (n, now);
                    gui::scan_step(n, b);
                }
            });
            gui::scanned(r, w);
        }
        Job::FindPrinters => done(crate::stampa::search().map_err(|e| err(&e))),
        Job::UsbPrinter(p) => {
            // Dopo l'accensione le stampanti ci mettono un po' a rispondere.
            let mut r = crate::stampa::plugged(&p);
            for _ in 0..4 {
                if r.is_ok() || p.http.is_empty() {
                    break;
                }
                let end = interrupts::uptime_ms() + 3000;
                while interrupts::uptime_ms() < end {
                    net::poll();
                    gui::poll();
                    process::relax();
                }
                r = crate::stampa::plugged(&p);
            }
            match r {
                Ok(Some(n)) => gui::message(&tf!("{n} è pronta per stampare.", "{n} is ready to print.")),
                Ok(None) => {}
                Err(e) => gui::message(&err(&e)),
            }
            gui::panel_changed();
        }
        Job::Disk(id, op) => {
            // Prima il desktop mostra che il lavoro e' cominciato.
            for _ in 0..3 {
                gui::poll();
                process::relax();
            }
            gui::disks_result(crate::dischi::run(id, op));
        }
        Job::Ask(text) => {
            crate::shell::stop(false);
            // L'avanzamento riscrive la stessa riga: si mostra solo l'ultima.
            let r = crate::ia::understand(&text, "/dati", &mut |s| {
                if let Some(l) = s.split(['\r', '\n']).map(|l| l.trim()).rfind(|l| !l.is_empty()) {
                    gui::assistant_step(l);
                } else if s.contains('\r') {
                    // Riga cancellata: il modello e' in memoria.
                    gui::assistant_step(t("Leggo la richiesta…", "Reading the request…"));
                }
            });
            match r {
                Ok(crate::ia::Answer::Problem(i)) => {
                    gui::assistant_step(t("Controllo il sistema…", "Checking the system…"));
                    gui::assistant_found(crate::diagnosi::look(i), report());
                }
                r => gui::assistant_answer(r),
            }
        }
        Job::Write(job, text) => {
            crate::shell::stop(false);
            let r = crate::ia::write(job, &text, &mut |s| {
                if let Some(l) = s.split(['\r', '\n']).map(|l| l.trim()).rfind(|l| !l.is_empty()) {
                    gui::assistant_step(l);
                } else if s.contains('\r') {
                    gui::assistant_step(t("Leggo il testo…", "Reading the text…"));
                }
            });
            gui::assistant_wrote(r);
        }
        Job::Look(i) => gui::assistant_found(crate::diagnosi::look(i), report()),
        Job::Fix(i, x) => {
            let r = crate::diagnosi::apply(&x);
            gui::assistant_fixed(r, crate::diagnosi::look(i));
        }
        Job::Feedback(f) => gui::feedback_result(send(&f)),
    }
}

/// Aspetta che un programma avviato da noi finisca, tenendo vivo il desktop.
fn wait_for(pid: u32) -> i32 {
    loop {
        if let Some(c) = launch::exit_code(pid) {
            return c;
        }
        net::poll();
        gui::poll();
        process::relax();
    }
}

fn remove(p: &Program) -> Result<(), String> {
    let fail = |e: &str| tf!("{} non si può togliere: {}", "{} cannot be removed: {}", p.name, err(e));
    match &p.remove {
        Remove::Hide => {
            SETTINGS.lock().hidden.push(p.id.clone());
            settings::save().map_err(|e| fail(e))?;
        }
        Remove::Shop(id) => crate::negozio::push(crate::negozio::Op::Remove(id.clone(), false)),
        Remove::Package(n) => crate::pkg::remove(n).map_err(|e| fail(&e))?,
        Remove::Delete(l) => {
            let mut v = alloc::vec!["/bin/rm", "-rf", "--"];
            v.extend(l.iter().map(|s| s.as_str()));
            let pid = launch::start(&v, "/", None, None, &[], utenti::uid()).map_err(|e| fail(&e))?;
            if wait_for(pid) != 0 {
                return Err(fail(t("alcuni file sono in uso", "some files are in use")));
            }
            for f in l {
                crate::guardia::forget_under(f);
            }
        }
    }
    let mut s = SETTINGS.lock();
    if s.autostart.contains(&p.id) {
        s.autostart.retain(|x| *x != p.id);
        drop(s);
        let _ = settings::save();
    }
    Ok(())
}

/// Utente entrato con la password giusta, ma la sua cartella cifrata ne vuole un'altra: aspetta il segreto.
static WAITING: Mutex<Option<(u32, String)>> = Mutex::new(None);

fn login(id: u32, password: &str) {
    let Some(u) = utenti::list().into_iter().find(|u| u.uid == id) else { return };
    let refuse = |s: String| gui::login_result(Some(s));
    let new = WAITING.lock().take().filter(|w| w.0 == id && !gui::session_open());
    if new.is_none() && !utenti::check(&u, password) {
        return refuse(t("Password sbagliata", "Wrong password").into());
    }
    if let Err(e) = crate::genitori::allowed(id) {
        return refuse(e);
    }
    if !gui::session_open() {
        if crate::cassaforte::has(&u) {
            if let Err(e) = unlock(&u, password, new) {
                return refuse(e);
            }
        }
        utenti::enter(&u);
        settings::apply();
        gui::session_started();
        autostart();
    }
    gui::login_result(None);
}

/// Apre la cartella cifrata e, se serve, finisce di spostare i documenti.
fn unlock(u: &utenti::User, secret: &str, new: Option<(u32, String)>) -> Result<(), String> {
    use crate::cassaforte;
    let show = |s: String| {
        gui::login_step(s);
        gui::poll();
    };
    show(t("Apro i tuoi documenti cifrati…", "Opening your encrypted documents…").into());
    if !cassaforte::unlock(u, secret).map_err(|e| err(e))? {
        *WAITING.lock() = Some(new.unwrap_or((u.uid, secret.into())));
        return Err(t("I documenti sono cifrati con un'altra password: scrivi quella di prima o il codice di recupero.", "The documents are encrypted with another password: type the previous one or the recovery code.").into());
    }
    if let Some((_, p)) = new {
        if let Err(e) = cassaforte::set_password(&p) {
            gui::message(&err(e));
        }
    }
    if cassaforte::pending() {
        let mut last = 0;
        let r = cassaforte::settle(u, &mut |inward, done, total| {
            net::poll();
            let now = interrupts::uptime_ms();
            if now > last + 200 {
                last = now;
                let p = done * 100 / total.max(1);
                show(if inward { tf!("Cifro i tuoi documenti: {p}%. Non spegnere.", "Encrypting your documents: {p}%. Do not turn off.") } else { tf!("Tolgo la cifratura: {p}%. Non spegnere.", "Removing the encryption: {p}%. Do not turn off.") });
            }
        });
        if let Err(e) = r {
            if cassaforte::pending() {
                cassaforte::close();
                return Err(tf!("Non riesco a spostare i documenti: {}", "The documents cannot be moved: {}", err(e)));
            }
            gui::message(&tf!("I documenti sono rimasti com'erano: {}", "The documents stayed as they were: {}", err(e)));
        } else {
            gui::message(if cassaforte::active() { t("I tuoi documenti ora sono cifrati.", "Your documents are now encrypted.") } else { t("I tuoi documenti non sono più cifrati.", "Your documents are no longer encrypted.") });
        }
    }
    Ok(())
}

fn password(id: u32, password: &str) -> Result<(), &'static str> {
    use crate::cassaforte;
    let u = utenti::list().into_iter().find(|u| u.uid == id).ok_or("utente non trovato")?;
    if cassaforte::has(&u) {
        if password.is_empty() {
            return Err("prima togli la cifratura dei documenti");
        }
        if id == utenti::uid() && cassaforte::active() {
            cassaforte::set_password(password)?;
        }
    }
    utenti::set_password(id, password)
}

/// Apre i programmi scelti nel pannello.
pub fn autostart() {
    let l = SETTINGS.lock().autostart.clone();
    if !l.is_empty() {
        for p in launch::programs().into_iter().filter(|p| l.contains(&p.id)) {
            gui::run_later(p.run);
        }
    }
}

fn logout() {
    // I driver (rete, energia) non sono di nessun utente e restano accesi.
    let mine = |p: &process::Process| !p.p.g().zombie && !crate::schede::ours(p.pid) && !crate::energia::awake(p.pid) && !crate::schede::ours(p.p.g().ppid);
    // Prima con le buone, poi senza chiedere.
    for sig in [15, 9] {
        smp::with_bkl(|| {
            for p in process::PROCS.g().values() {
                if mine(p) {
                    if sig == 9 { process::begin_exit(p, 9) } else { crate::signal::send_process(p, crate::signal::SigInfo::from_user(15)) }
                }
            }
        });
        let t0 = interrupts::uptime_ms();
        while interrupts::uptime_ms() < t0 + 3000 && smp::with_bkl(|| process::PROCS.g().values().any(|p| mine(p))) {
            net::poll();
            gui::poll();
            process::relax();
        }
    }
    crate::store::flush();
    vfs::with(|v| v.cred = utenti::cred());
    if utenti::uid() == utenti::GUEST {
        utenti::wipe_guest();
    }
    crate::genitori::pause();
    crate::cassaforte::close();
    gui::session_closed();
    crate::ospite::copy("");
    crate::smb::forget();
    crate::shell::FORGET.store(true, core::sync::atomic::Ordering::Release);
    crate::ospite::forget();
}

fn json(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            '\t' => o += "\\t",
            c if (c as u32) < 32 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub const FEEDBACK_URL: &str = "https://wolmuti.com/wp-json/wolmuti/v1/feedback";

fn send(f: &Feedback) -> Result<(), String> {
    let body = format!(
        "{{\"app\":\"universal-os\",\"versione\":{},\"arch\":\"x86_64\",\"lingua\":\"{}\",\"tipo\":\"{}\",\"nome\":{},\"email\":{},\"messaggio\":{},\"testo\":{}}}",
        json(crate::install::VERSION), crate::lingua::short(), f.kind, json(&f.name), json(&f.mail), json(&f.message), json(&f.text)
    );
    // Per le prove si puo' indicare un altro indirizzo in /sistema/config/feedback.txt.
    let url = vfs::with(|v| v.system.as_ref().and_then(|s| s.read("/config/feedback.txt", crate::ufs::ROOT_CRED).ok())).and_then(|b| String::from_utf8(b).ok());
    let url = url.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(FEEDBACK_URL);
    let r = http::post_json(url, &body).map_err(|e| err(&e))?;
    let text = String::from_utf8_lossy(&r.body);
    match r.status {
        200 | 201 if text.replace(' ', "").contains("\"ok\":true") => Ok(()),
        429 => Err(t("troppi invii in un'ora: riprova più tardi", "too many messages in an hour: try again later").into()),
        s => Err(tf!("il server ha risposto {s}", "the server answered {s}")),
    }
}

/// I dati tecnici che accompagnano un feedback: solo il sistema, niente documenti o nomi di file.
pub fn report() -> String {
    let mem = crate::memory::STATS.lock().total_usable / 1024 / 1024;
    let mut s = format!("Wolmuti OS {} beta\n", crate::install::VERSION);
    s += &format!("Applicazioni: {}\n", launch::version_text());
    s += &format!("Avvio: {}\n", if vfs::with(|v| v.installed) { "disco" } else { "CD" });
    s += &format!("Memoria: {mem} MiB, core: {}\n", crate::gdt::NCPU.load(Ordering::Relaxed));
    for d in crate::ide::DRIVES.lock().iter() {
        s += &format!("Disco: {} {} MiB\n", d.model, d.sectors / 2048);
    }
    s += &format!("Suono: {}\n", crate::audio::name().unwrap_or_else(|| "nessuno".into()));
    s += &format!("Rete: {}\n", net::status().map(|n| n.nic).unwrap_or_else(|| "nessuna".into()));
    s
}

/// Salva il feedback in un file, quando l'invio non riesce.
pub fn save_feedback(f: &Feedback) -> Result<String, &'static str> {
    let d = time::now_local();
    let p = format!("/dati/Documenti/feedback-{:04}{:02}{:02}-{:02}{:02}{:02}.txt", d.year, d.month, d.day, d.hour, d.minute, d.second);
    vfs::with(|v| v.write(&p, f.text.as_bytes())).map(|_| p)
}

