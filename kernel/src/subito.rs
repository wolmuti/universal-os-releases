//! Le richieste che Wolmuti AI capisce da sola, senza il modello: aprire un programma, un file o una
//! sezione, volume, luminosita', tema, conti, ora, e le domande a cui risponde il manuale. La risposta e'
//! immediata, non consuma memoria e c'e' anche dove il modello non e' stato scaricato.
//!
//! La regola e' non indovinare: una richiesta si riconosce solo se TUTTE le sue parole sono previste.
//! Il resto va al modello. `lang` e' la lingua, da `lingua::ALL`: italiano e inglese valgono sempre insieme,
//! le altre passano da parole.rs. Questo file non usa altro del kernel, cosi' tools/prova-subito lo prova
//! da solo.

use crate::parole;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq)]
pub enum Now {
    /// Programmi: posizioni nell'elenco ricevuto. Piu' d'uno: si sceglie.
    Open(Vec<usize>),
    /// File e cartelle dell'utente, allo stesso modo.
    Files(Vec<usize>),
    Folder(&'static str),
    /// Sezione del Pannello di controllo.
    Section(usize),
    Theme(bool),
    Accent(usize),
    /// Valore, e se si aggiunge a quello di adesso.
    Volume(i32, bool),
    Light(i32, bool),
    /// Un conto, gia' scritto con cifre e segni.
    Sum(String),
    Clock,
    Day,
    /// Riassumere (0) o tradurre (1 inglese, 2 italiano, 3 francese, 4 portoghese, 5 spagnolo): il testo
    /// stesso, un file, o quello copiato.
    Text(u8, Source),
    /// Cercare dentro i file di testo: le parole.
    Inside(String),
    /// Dove si cambia una cosa: sezione del Pannello (None = Personalizza) e il posto preciso, in italiano e inglese.
    Setting(Option<usize>, &'static str, &'static str),
    /// Un comando senza argomenti: nome italiano e inglese.
    Command(&'static str, &'static str),
    /// Un problema da controllare: posizione in `diagnosi::NAMES`.
    Problem(usize),
    /// Scegliere il modello di Wolmuti AI.
    Model,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Clipboard,
    File(usize),
    Words(String),
}

/// Un pezzo del manuale che risponde a una domanda.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub title: String,
    pub text: String,
    /// Il capitolo, per aprirlo nel Navigatore.
    pub anchor: String,
}

/// Minuscole, senza accenti ne' segni.
pub fn words(s: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut w = String::new();
    // "wi-fi" e "wi fi" sono la stessa parola di "wifi".
    for c in s.replace("Wi-Fi", "wifi").replace("wi-fi", "wifi").replace("Wi-fi", "wifi").chars().chain([' ']) {
        let c = match c {
            'à' | 'á' | 'À' | 'Á' | 'â' | 'Â' | 'ã' | 'Ã' => 'a',
            'è' | 'é' | 'È' | 'É' | 'ê' | 'Ê' | 'ë' => 'e',
            'ì' | 'í' | 'Ì' | 'Í' | 'î' | 'Î' | 'ï' => 'i',
            'ò' | 'ó' | 'Ò' | 'Ó' | 'ô' | 'Ô' | 'õ' | 'Õ' => 'o',
            'ù' | 'ú' | 'Ù' | 'Ú' | 'û' | 'ü' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            c => c.to_ascii_lowercase(),
        };
        if c.is_alphanumeric() {
            w.push(c);
        } else if !w.is_empty() {
            v.push(core::mem::take(&mut w));
        }
    }
    v
}

/// Le parole di una richiesta in francese, portoghese o spagnolo, con quelle conosciute in inglese.
fn english(own: Vec<String>, lang: usize) -> Vec<String> {
    if lang < 2 {
        return own;
    }
    let list = parole::WORDS[lang - 2];
    // Prima le espressioni di piu' parole.
    let mut line = String::from(" ") + &own.join(" ") + " ";
    for (e, w) in list.iter().filter(|x| x.1.starts_with(',')) {
        for w in w.split(',').filter(|w| !w.is_empty()) {
            line = line.replace(&(String::from(" ") + w + " "), &(String::from(" ") + e + " "));
        }
    }
    line.split_whitespace().flat_map(|w| {
        let e = list.iter().find(|x| !x.1.starts_with(',') && is(w, x.1)).map_or(w, |x| x.0);
        e.split(' ').map(String::from).collect::<Vec<_>>()
    }).collect()
}

/// Parole che non cambiano il senso di una richiesta.
const EMPTY: &str = " il lo la i gli le l un uno una di del dello della dei degli delle d a al allo alla ai agli alle in nel nello nella nei sul sullo sulla con per da dal dalla e o mi me ti ci si che favore cortesia piacere grazie ciao ehi puoi potresti riesci vorrei voglio vuoi devo dovrei posso potrei bisogno ho adesso ora subito questo questa questi mio mia miei mie tuo po poco the an my me to of in on at please can could you i want would like d need now this that for it with some hey hi hello thanks wolmuti ai ia ";
const PC: &str = " pc computer macchina sistema machine system universal os tutto ";
const OPEN: &str = " apri aprire aprimi aprirmi aprila aprilo avvia avviare avviami lancia lanciare lanciami open start launch ";
const APP: &str = " programma programmi app applicazione finestra program application window ";
const ASK: &str = " come cosa cos dove quando quale quali perche chi quanto quanta quanti how what where when which why who does do is are should ";
const FILE: &str = " file files documento documenti document documents foglio foto photo cartella folder pdf immagine picture canzone song video si chiama chiamato chiamata called named messo messa salvato salvata sta stanno e put saved is did dove where trova trovami trovare cerca cercami cercare find search look have ";

fn is(w: &str, l: &str) -> bool {
    l.split(' ').any(|x| x == w) && !w.is_empty()
}

fn has(v: &[&str], l: &str) -> bool {
    v.iter().any(|w| is(w, l))
}

/// C'e' una parola per ogni gruppo di `need`, e nessuna parola imprevista?
fn all(v: &[&str], need: &[&str], also: &str) -> bool {
    need.iter().all(|n| has(v, n)) && v.iter().all(|w| need.iter().any(|n| is(w, n)) || is(w, also) || is(w, EMPTY))
}

/// Altri nomi dei programmi: chi viene da un altro sistema li cerca cosi'.
const ALIAS: [(&str, &[&str]); 19] = [
    ("browser internet web", &["firefox", "chrome", "chromium", "brave", "vivaldi", "navigatore", "navigator"]),
    ("impostazioni settings preferenze preferences", &["pannello di controllo", "control panel"]),
    ("explorer finder", &["esplora", "files"]),
    ("shell console prompt cmd terminal terminale", &["terminale", "terminal"]),
    ("notepad appunti memo note notes", &["blocco note", "notepad"]),
    ("calc calculator calcolatrice", &["calcolatrice", "calculator"]),
    ("calendar calendario agenda", &["calendario", "calendar"]),
    ("webcam camera fotocamera telecamera", &["fotocamera", "camera"]),
    ("scanner scan scansione", &["scansione", "scan"]),
    ("negozio shop", &["store"]),
    ("word", &["libreoffice writer"]),
    ("excel spreadsheet", &["libreoffice calc"]),
    ("powerpoint", &["libreoffice impress"]),
    ("office ufficio libreoffice", &["libreoffice"]),
    ("photoshop", &["gimp", "krita"]),
    ("illustrator", &["inkscape"]),
    ("outlook posta mail email", &["thunderbird"]),
    ("acrobat", &["acrobat", "okular", "evince", "skim"]),
    ("feedback segnalazione", &["feedback"]),
];

const FOLDERS: [(&str, &str); 7] = [
    ("documenti documents", "/dati/Documenti"), ("immagini foto pictures photos", "/dati/Immagini"), ("musica canzoni music songs", "/dati/Musica"),
    ("video filmati videos movies", "/dati/Video"), ("scaricati download downloads", "/dati/Scaricati"), ("scrivania desktop", "/dati/Scrivania"),
    ("dati data", "/dati"),
];

/// Sezioni del Pannello di controllo, nell'ordine di `gui::pannello::SECTIONS`.
const SECTIONS: [(usize, &str); 13] = [
    (1, " utenti utente account users user accounts password "), (3, " permessi permissions "), (4, " protezione sicurezza protection security "), (5, " rete wifi internet bluetooth network ethernet "),
    (6, " schermo risoluzione monitor screen display resolution "), (7, " suono audio volume sound "), (8, " dischi disco disks disk storage "), (9, " data ora orologio fuso orario date time clock timezone "),
    (10, " aggiornamenti updates "), (11, " backup copia sicurezza "), (12, " stampanti stampante printers printer "), (13, " condivisioni condivisione sharing shares "), (14, " informazioni versione about version "),
];

/// Comandi senza argomenti e problemi: (che cosa ci dev'essere, che cosa puo' esserci in piu', risposta).
const RULES: &[(&[&str], &str, Now)] = &[
    (&["modello model modele modelo"], "piu capace grande grosso migliore potente more capable bigger better big large larger powerful plus grand meilleur mais capaz maior melhor mas mejor mayor ai ia wolmuti scarica usa cambia scegli download use change choose switch", Now::Model),
    (&["spegni spegnere spegnilo shutdown"], PC, Now::Command("spegni", "shutdown")),
    (&["off", "turn power switch shut"], PC, Now::Command("spegni", "shutdown")),
    (&["shut", "down"], PC, Now::Command("spegni", "shutdown")),
    (&["riavvia riavviare riavvialo reboot restart"], PC, Now::Command("riavvia", "reboot")),
    (&["schermata screenshot"], "fai fare fammi cattura salva take make grab a dello schermo screen", Now::Command("schermata", "screenshot")),
    (&["foto cattura", "schermo"], "fai fare fammi", Now::Command("schermata", "screenshot")),
    (&["memoria ram", "quanta quanto libera usata usando"], "sto usa uso c e resta rimane quanta quanto libera pc computer sistema", Now::Command("mem", "mem")),
    (&["memory ram", "how much free used"], "is there am using do have left used free computer pc much", Now::Command("mem", "mem")),
    (&["processore cpu"], "che quale tipo c e monta ha pc computer modello", Now::Command("cpu", "cpu")),
    (&["processor cpu"], "what which kind type is do have does computer pc model", Now::Command("cpu", "cpu")),
    (&["aggiornamenti aggiornamento"], "sono cerca controlla verifica se nuovi disponibili ci", Now::Command("aggiorna", "update")),
    (&["updates"], "are there any check look new available", Now::Command("aggiorna", "update")),
    (&["versione version"], "quale che uso usando sto e what which is am using of pc computer sistema system universal os", Now::Command("info", "info")),
    (&["non", "internet wifi rete connessione navigare connette collega connesso collegato"], "va funziona riesco piu al alla collegarmi connettermi pagine aprono sono riesce computer pc a connettersi collegarsi", Now::Problem(0)),
    (&["not isn doesn no can cannot won", "internet wifi network connection offline connect"], "t is working work works have connect there to the", Now::Problem(0)),
    (&["non", "sento suono audio musica sente volume muto"], "va funziona piu niente nulla c e riesco sentire esce nessun ha dal computer pc video", Now::Problem(1)),
    (&["no not can t doesn isn", "hear sound audio music mute"], "is there working work play the any have computer", Now::Problem(1)),
    (&["muto mute silent"], "pc computer is my video", Now::Problem(1)),
    (&["disco spazio disk drive space", "pieno finito esaurito full"], "e is lo sul ran run out hard", Now::Problem(2)),
    (&["lento lentissimo slow"], "pc computer e va molto tanto troppo diventato so very is my machine sistema oggi today perche why cosi", Now::Problem(3)),
    (&["scatti lagging"], "va tutto everything is", Now::Problem(3)),
    (&["stampante printer stampa"], "non stampa funziona va parte trova stampo riesco stampare vede risponde not isn doesn t can won work working print find my does", Now::Problem(4)),
];

/// Le lingue in cui si traduce, nell'ordine di `Now::Text`, come le chiamano le cinque lingue.
const TONGUES: [&str; 5] = [
    " inglese english anglais ingles ", " italiano italian italien ", " francese french francais frances ", " portoghese portuguese portugais portugues ", " spagnolo spanish espagnol espanhol espanol ",
];

/// Dove si cambiano le cose che la gente cerca per nome: parole (nelle cinque lingue, senza accenti), sezione
/// del Pannello (None = Personalizza) e posto preciso.
// lingue
const WHERE: &[(&str, Option<usize>, (&str, &str))] = &[
    (" sfondo wallpaper background fond papel fondo ", None, ("Personalizza → Sfondo", "Personalize → Wallpaper")),
    (" lingua language langue idioma ", Some(0), ("Pannello di controllo → Generale → Lingua", "Control panel → General → Language")),
    (" tastiera keyboard clavier teclado ", Some(0), ("Pannello di controllo → Generale → Tastiera", "Control panel → General → Keyboard")),
    (" vpn firewall ", Some(5), ("Pannello di controllo → Rete e Wi-Fi → VPN e firewall", "Control panel → Network and Wi-Fi → VPN and firewall")),
    (" remoto remote distance ", Some(5), ("Pannello di controllo → Rete e Wi-Fi → Desktop remoto", "Control panel → Network and Wi-Fi → Remote desktop")),
    (" ospite guest invite convidado invitado ", Some(1), ("Pannello di controllo → Utenti → Ospite", "Control panel → Users → Guest")),
    (" genitori parental parentale parentais parentales limiti limits ", Some(1), ("Pannello di controllo → Utenti → Limiti", "Control panel → Users → Limits")),
    (" antivirus virus ", Some(4), ("Pannello di controllo → Protezione → Controlla i documenti", "Control panel → Protection → Check the documents")),
    (" ingrandimento ingrandire zoom scaling agrandissement ampliacao ampliacion ", Some(6), ("Pannello di controllo → Schermo → Ingrandimento", "Control panel → Screen → Scaling")),
    (" contrasto contrast contraste lente magnifier loupe lupa accessibilita accessibility accessibilite acessibilidade accesibilidad ", Some(15), ("Pannello di controllo → Accessibilità", "Control panel → Accessibility")),
];

/// "Dove cambio lo sfondo?", "come si attiva la VPN": la sezione giusta, se la richiesta parla di una di queste cose.
fn setting(whole: &[&str], asking: bool) -> Option<Now> {
    let wants = asking || has(whole, " dove where cambio cambiare cambia change modifica modificare imposta impostare set regola regolare attiva attivare enable accendi accendere impostazione impostazioni settings ");
    let w = WHERE.iter().find(|w| whole.iter().any(|x| is(x, w.0)))?;
    wants.then_some(Now::Setting(w.1, (w.2).0, (w.2).1))
}

/// "Trova i documenti che parlano di mutuo", "cerca i file con dentro la parola fattura": le parole da cercare.
fn inside(whole: &[&str]) -> Option<Now> {
    let mark = " parla parlano parlo contiene contengono dentro scritto mention mentions mentioning contain contains containing about inside ";
    let i = whole.iter().position(|w| is(w, mark))?;
    let w: Vec<&str> = whole[i + 1..].iter().copied().filter(|w| !is(w, EMPTY) && !is(w, " parola parole word words testo text c ")).collect();
    (!w.is_empty() && w.len() <= 4).then(|| Now::Inside(w.join(" ")))
}

/// "Riassumi il testo copiato", "traduci in inglese lettera.txt", "riassumi: ...".
fn writing(text: &str, w: &[&str], files: &[&str]) -> Option<Now> {
    let lead = " puoi potresti mi can you please per favore ";
    let i = w.iter().position(|w| !is(w, lead))?;
    let english = match w[i] {
        "riassumi" | "riassumimi" | "riassumere" | "riassunto" | "summarize" | "summarise" => 0,
        "traduci" | "traducimi" | "tradurre" | "translate" => match TONGUES.iter().position(|l| w.iter().any(|w| is(w, l))) {
            Some(n) => n as u8 + 1,
            None => return None,
        },
        _ => return None,
    };
    if let Some((_, t)) = text.split_once(':').filter(|t| t.1.trim().len() > 20) {
        return Some(Now::Text(english, Source::Words(t.trim().into())));
    }
    let small = " in inglese italiano francese portoghese spagnolo italian french portuguese spanish anglais italien francais portugais espagnol ingles frances portugues espanhol espanol into to english testo text copiato copiata copied appunti clipboard selezionato selected quello cio ho che what i have this pagina page mail email messaggio message lettera letter ";
    let rest: Vec<&str> = w[i + 1..].iter().copied().filter(|w| !is(w, EMPTY) && !is(w, lead)).collect();
    if rest.iter().all(|w| is(w, small)) && !text.trim_end_matches('.').contains('.') {
        return Some(Now::Text(english, Source::Clipboard));
    }
    let name: Vec<&str> = rest.into_iter().filter(|w| !is(w, " in into to testo text ") && !TONGUES.iter().any(|l| is(w, l)) && !is(w, FILE)).collect();
    look(&name, files).map(|l| Now::Text(english, Source::File(l[0])))
}

/// Il conto scritto con cifre e segni, se la richiesta e' tutta un conto.
fn sum(text: &str, lang: usize) -> Option<String> {
    let mut s = String::from(" ") + &text.to_lowercase().replace(['?', '=', '!'], " ") + " ";
    for (a, b) in if lang > 1 { parole::SUMS[lang - 2] } else { &[] } {
        s = s.replace(a, b);
    }
    for (a, b) in [
        ("quant'è", " "), ("quanto è", " "), ("quanto e'", " "), ("quanto fa", " "), ("quanto fanno", " "), ("calcola", " "), ("calcolami", " "), ("what is", " "), ("what's", " "),
        ("how much is", " "), ("calculate", " "), ("compute", " "), ("diviso per", "/"), ("diviso", "/"), ("divided by", "/"), ("moltiplicato per", "*"), ("multiplied by", "*"),
        ("% di ", "/100*"), ("% del ", "/100*"), ("% of ", "/100*"), (" il ", " "), (" the ", " "), (" per ", "*"), (" times ", "*"), (" x ", "*"), ("×", "*"), ("÷", "/"), (" più ", "+"), (" piu ", "+"), (" piu' ", "+"), (" plus ", "+"),
        (" meno ", "-"), (" minus ", "-"),
    ] {
        s = s.replace(a, b);
    }
    // "3 per 4 per 5": lo spazio in comune tra due parole va guardato di nuovo.
    let s: String = s.replace(" per ", "*").replace(" times ", "*").chars().filter(|c| *c != ' ').collect();
    let digits = |s: &str| s.chars().any(|c| c.is_ascii_digit());
    let ok = s.chars().all(|c| c.is_ascii_digit() || "+-*/^%().,".contains(c));
    // Un numero da solo, una data (1/2/2026) o un indirizzo non sono conti da fare senza chiedere.
    let asked = text.len() > s.len() + 2;
    let op = s.find(['+', '*', '/', '^', '-']).is_some_and(|i| i > 0 && digits(&s[..i]) && digits(&s[i..]));
    (ok && op && (asked || !s.contains('/') || s.matches('/').count() == 1)).then_some(s)
}

/// Le parole di `w` cominciano ognuna una parola di `name`?
fn named(w: &[&str], name: &[String]) -> bool {
    !w.is_empty() && w.iter().all(|w| name.iter().any(|n| n == w || w.len() >= 4 && n.starts_with(w)))
}

fn open(w: &[&str], programs: &[&str]) -> Option<Now> {
    let names: Vec<Vec<String>> = programs.iter().map(|p| words(p)).collect();
    // Il nome esatto vince su quelli che lo contengono.
    let exact: Vec<usize> = (0..names.len()).filter(|&i| names[i].len() == w.len() && names[i].iter().zip(w).all(|(a, b)| a == b)).collect();
    if exact.len() == 1 {
        return Some(Now::Open(exact));
    }
    if let [one] = w {
        let l = ALIAS.iter().find(|a| is(one, a.0) && *one != "libreoffice").map_or(&[][..], |a| a.1);
        if let Some(i) = l.iter().find_map(|n| (0..names.len()).find(|&i| names[i].join(" ") == *n).or_else(|| (0..names.len()).find(|&i| names[i].join(" ").contains(n)))) {
            return Some(Now::Open([i].into()));
        }
    }
    let found: Vec<usize> = (0..names.len()).filter(|&i| named(w, &names[i])).take(6).collect();
    (!found.is_empty()).then_some(Now::Open(found))
}

fn number(v: &[&str]) -> Option<i32> {
    let mut n = v.iter().filter_map(|w| w.parse::<i32>().ok());
    let x = n.next()?;
    (n.next().is_none() && (0..=100).contains(&x)).then_some(x)
}

/// Capisce `text`, se e' una delle richieste previste. `files` sono i nomi, senza la cartella.
pub fn understand(text: &str, lang: usize, programs: &[&str], files: &[&str]) -> Option<Now> {
    if let Some(s) = sum(text, lang) {
        return Some(Now::Sum(s));
    }
    let own = english(words(text), lang);
    let v: Vec<&str> = own.iter().map(|s| s.as_str()).filter(|w| w.parse::<u32>().is_ok() || !is(w, EMPTY)).collect();
    let whole: Vec<&str> = own.iter().map(|s| s.as_str()).collect();
    if let Some(n) = writing(text, &whole, files) {
        return Some(n);
    }
    if whole.is_empty() || whole.len() > 14 {
        return None;
    }
    if all(&whole, &["che what", "ore ora time"], "sono e is it s the") || all(&whole, &["dimmi tell"], "ora the time") && has(&whole, "ora time") {
        return Some(Now::Clock);
    }
    if all(&whole, &["che quale what which", "giorno data day date"], "e is it s today oggi siamo abbiamo") {
        return Some(Now::Day);
    }
    if let Some(r) = RULES.iter().find(|r| all(&whole, r.0, r.1)) {
        return Some(r.2.clone());
    }
    let negated = has(&whole, " non not no don doesn isn senza without ");
    let asking = whole.first().is_some_and(|w| is(w, ASK)) || has(&whole, " come how ");
    if v.is_empty() || negated {
        return None;
    }
    // Trovare un file: "dove ho messo la relazione", "cerca la bolletta".
    let seek = has(&v, " trova trovami trovare cerca cercami cercare find search ") || has(&whole, " dove where ") && has(&whole, " file documento foglio foto messo messa salvato salvata put saved document photo ");
    if let Some(n) = setting(&whole, asking) {
        return Some(n);
    }
    if seek {
        if let Some(n) = inside(&whole) {
            return Some(n);
        }
        let w: Vec<&str> = v.iter().copied().filter(|w| !is(w, FILE)).collect();
        return look(&w, files).map(Now::Files);
    }
    if asking {
        return None;
    }

    let set = " metti mettere imposta impostare porta portare passa attiva usa cambia set make use switch turn enable change put ";
    let dark = " scuro scura notte dark night nero nera ";
    let clear = " chiaro chiara giorno light day bianco bianca ";
    let theme = [set, " tema modalita aspetto colori theme mode "].concat();
    if has(&v, " tema modalita theme mode ") && has(&v, dark) != has(&v, clear) && v.iter().all(|w| is(w, &theme) || is(w, dark) || is(w, clear)) {
        return Some(Now::Theme(has(&v, clear)));
    }
    let colours = [" blu azzurro blue ", " verde green ", " viola purple ", " arancio arancione orange ", " rosa pink "];
    if let Some(i) = colours.iter().position(|c| all(&v, &[c, " colore color colour tema theme accento accent "], set)) {
        return Some(Now::Accent(i));
    }

    let up = " alza alzare alzami aumenta aumentare su alto raise increase up louder higher brighter ";
    let down = " abbassa abbassare abbassami diminuisci riduci giu basso lower decrease down quieter dim darker ";
    let much = " piu molto massimo max maximum minimo minimum percento percent meta half ";
    let level = |v: &[&str], what: &str| -> Option<(i32, bool)> {
        let rest = [set, up, down, much, what].concat();
        if !has(v, what) || !v.iter().all(|w| w.parse::<u32>().is_ok() || is(w, &rest)) {
            return None;
        }
        let (more, less) = (has(v, up), has(v, down));
        if has(v, " massimo max maximum ") {
            return Some((100, false));
        }
        if has(v, " minimo minimum ") {
            return Some((5, false));
        }
        if has(v, " meta half ") {
            return Some((50, false));
        }
        match number(v) {
            // "alza di 10", "alza a 60".
            Some(n) if (more || less) && has(&whole, " di by ") => Some((if more { n } else { -n }, true)),
            Some(n) => Some((n, false)),
            None if more != less => Some((if more { 20 } else { -20 }, true)),
            None => None,
        }
    };
    if all(&v, &[" togli spegni silenzia muto mute disattiva off ", " audio volume suono sound "], set) || all(&whole, &[" silenzia mute "], PC) {
        return Some(Now::Volume(0, false));
    }
    if let Some((n, by)) = level(&v, " volume audio suono sound musica music ") {
        return Some(Now::Volume(n, by));
    }
    if let Some((n, by)) = level(&v, " luminosita luce brightness schermo screen ") {
        return Some(Now::Light(n, by));
    }

    let settings = " impostazioni impostazione settings pannello controllo panel control sezione ";
    let starts = v.first().is_some_and(|w| is(w, OPEN));
    if has(&v, " impostazioni impostazione settings ") {
        let w: Vec<&str> = v.iter().copied().filter(|w| !is(w, OPEN) && !is(w, settings) && !is(w, " mostra mostrami show vai go ")).collect();
        if !w.is_empty() {
            return SECTIONS.iter().find(|s| w.iter().all(|w| is(w, s.1))).map(|s| Now::Section(s.0));
        }
    }
    if starts {
        let w: Vec<&str> = v[1..].iter().copied().filter(|w| !is(w, APP)).collect();
        // "apri lettera.odt", "apri il documento lettera", "apri il sito ...": non e' un programma.
        if has(&w, " sito pagina site website page ") || text.contains("http") {
            return None;
        }
        let bare: Vec<&str> = w.iter().copied().filter(|w| !is(w, " cartella folder ")).collect();
        if bare.len() == 1 {
            if let Some(f) = FOLDERS.iter().find(|f| is(bare[0], f.0)) {
                return Some(Now::Folder(f.1));
            }
        }
        if bare.len() == w.len() && !text.trim_end_matches('.').contains('.') && !has(&w, " file documento document ") {
            if let Some(o) = open(&w, programs) {
                return Some(o);
            }
        }
        let w: Vec<&str> = w.iter().copied().filter(|w| !is(w, FILE)).collect();
        return look(&w, files).map(Now::Files);
    }
    // Solo il nome di un programma.
    if v.len() <= 3 && whole.len() <= 4 {
        let names: Vec<Vec<String>> = programs.iter().map(|p| words(p)).collect();
        if let Some(i) = names.iter().position(|n| n.len() == whole.len() && n.iter().zip(&whole).all(|(a, b)| a == b)) {
            return Some(Now::Open([i].into()));
        }
    }
    None
}

/// I file con tutte quelle parole nel nome; al massimo cinque, i nomi corti prima.
fn look(w: &[&str], files: &[&str]) -> Option<Vec<usize>> {
    if w.is_empty() || w.iter().all(|w| w.len() < 3) {
        return None;
    }
    let mut l: Vec<usize> = (0..files.len()).filter(|&i| {
        let n = words(files[i]);
        w.iter().all(|w| n.iter().any(|n| n.starts_with(w) || like(w, n)))
    }).collect();
    l.sort_by_key(|&i| files[i].len());
    l.truncate(5);
    (!l.is_empty()).then_some(l)
}

/// La stessa parola, anche se cambia la fine: "stampare" e "stampante", "cartella" e "cartelle".
fn like(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let same = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
    let long = a.len().max(b.len());
    same >= 4 && same * 10 >= long * 6
}

// ---------------- il manuale ----------------

/// Parole delle domande che non dicono l'argomento.
const VAGUE: &str = " imposto imposta impostare set metto mettere prendo prendere prende take taking grab bello fare faccio fa fai fatto si puo possono serve servono sapere capire modo cosa cos come dove quando quale quali quanto quanta quanti perche chi se piu anche tutto tutti ogni sono essere sia era ha hanno abbiamo stato gia solo sempre how do does did what where when which why who is are was be been should make get way know have has there any if all from use using usare uso usa funziona funzionano works work significa vuol dire mean means spiegami dimmi parlami explain tell about it its them ";
/// Parole diverse per la stessa cosa.
const SAME: [(&str, &str); 37] = [
    ("mando", "inviare"), ("mandare", "inviare"), ("send", "sending"),
    ("virus", "ransomware"), ("proteggo", "protezione"), ("backup", "copia"), ("wallpaper", "backgrounds"),
    ("incollo", "incolla"),    ("screenshot", "stamp"), ("screenshot", "schermo"), ("screenshot", "prtsc"),
    ("pennetta", "chiavetta"), ("pendrive", "chiavetta"), ("usb", "chiavetta"), ("cancellato", "eliminato"), ("cancellare", "eliminare"), ("perso", "recuperare"), ("sfondo", "sfondi"), ("disinstallare", "disinstalla"),
    ("rimuovere", "disinstallare"), ("wireless", "wifi"), ("documento", "file"), ("staccare", "rimuovi"), ("togliere", "rimuovi"), ("rubato", "cifrare"), ("crittografare", "cifrare"), ("cellulare", "telefono"),
    ("stick", "usb"), ("deleted", "delete"), ("lost", "recover"), ("uninstall", "uninstalling"), ("wireless", "wifi"), ("wallpaper", "background"), ("unplug", "eject"), ("encrypt", "encrypting"), ("phone", "telephone"), ("undelete", "recover"),
];

struct Block {
    chapter: usize,
    section: usize,
    item: bool,
    text: String,
    words: Vec<String>,
}

/// Il testo di un pezzo di HTML, senza i segni.
fn strip(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if tag => {}
            c if c.is_whitespace() => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    let s = out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&nbsp;", " ").replace("&amp;", "&");
    s.trim().into()
}

/// Cerca nel manuale la risposta a una domanda. `sure`: la domanda chiede come si fa qualcosa, quindi
/// basta una somiglianza minore. Al massimo tre risposte, la migliore per prima.
pub fn manual(question: &str, lang: usize, html: &str, sure: bool) -> Vec<Page> {
    let own = words(&question.to_lowercase().replace("back up", "backup"));
    let mut ask: Vec<&str> = own.iter().map(|w| w.as_str()).filter(|w| w.len() > 1 && !is(w, EMPTY) && !is(w, VAGUE) && !is(w, PC) && (lang < 2 || !is(w, parole::VAGUE[lang - 2]))).collect();
    // "Documento" c'e' in tutto il manuale: conta solo se non c'e' altro.
    let common = " documento documenti document documents documentos ordinateur computador ordenador ";
    if ask.iter().any(|w| !is(w, common)) {
        ask.retain(|w| !is(w, common));
    }
    ask.dedup();
    if ask.is_empty() || ask.len() > 9 {
        return Vec::new();
    }
    let mut chapters: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        let Some(name) = ["h2", "h3", "p", "li"].into_iter().find(|n| rest[1..].starts_with(n) && rest[1 + n.len()..].starts_with([' ', '>'])) else {
            rest = &rest[1..];
            continue;
        };
        let end = rest.find(match name { "h2" => "</h2>", "h3" => "</h3>", "p" => "</p>", _ => "</li>" }).unwrap_or(rest.len());
        let (body, after) = rest.split_at(end);
        rest = after;
        let text = strip(body);
        let w = words(&text);
        match name {
            "h2" => {
                let id = body.split("id=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("");
                chapters.push((id.into(), text.clone(), w.clone()));
                sections.push((text, w));
            }
            "h3" => sections.push((text, w)),
            // Prima dei capitoli ci sono l'avviso e l'indice.
            _ if chapters.last().is_none_or(|c| c.0.is_empty()) => {}
            _ => blocks.push(Block { chapter: chapters.len() - 1, section: sections.len() - 1, item: name == "li", text, words: w }),
        }
    }
    let n = blocks.len().max(1) as f32;
    let hit = |w: &str, l: &[String]| l.iter().any(|x| like(w, x)) || (if lang > 1 { parole::SAME[lang - 2] } else { &SAME[..] }).iter().filter(|s| s.0 == w).any(|s| l.iter().any(|x| like(s.1, x)));
    // Una parola rara dice di piu' di una che c'e' dappertutto.
    let weight: Vec<f32> = ask.iter().map(|w| {
        let seen = blocks.iter().filter(|b| hit(w, &b.words)).count() as f32;
        1.0 + (n / (1.0 + seen)) / 12.0
    }).collect();
    let total: f32 = weight.iter().sum();
    let about_me = has(&own.iter().map(|w| w.as_str()).collect::<Vec<_>>(), " wolmuti ai ia ");
    let mut best: Vec<(f32, usize)> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        // Gli esempi del capitolo sull'AI somigliano a tutte le domande.
        if !about_me && sections[b.section].0 == "Wolmuti AI" {
            continue;
        }
        let mut s = 0.0;
        let mut inside = 0;
        for (w, k) in ask.iter().zip(&weight) {
            let (here, head) = (hit(w, &b.words), hit(w, &sections[b.section].1));
            let chap = hit(w, &chapters[b.chapter].2);
            inside += here as usize;
            // La parola identica conta un po' piu' di una che le somiglia.
            let same = b.words.iter().any(|x| x == w) as usize as f32 * 0.08;
            s += k * match (here, head) {
                (true, true) => 1.4 + same,
                (true, false) => if chap { 1.15 + same } else { 1.0 + same },
                (false, true) => 0.95,
                (false, false) => if chap { 0.3 } else { 0.0 },
            };
        }
        // Il capitolo dei limiti e quello del Terminale rispondono solo se non lo fa un altro.
        let less = if matches!(chapters[b.chapter].0.as_str(), "limiti" | "terminale" | "licenze" | "limits" | "terminal" | "licences") { 0.9 } else { 1.0 };
        let first = i == 0 || blocks[i - 1].section != b.section;
        let s = s / total * less + if first { 0.04 } else { 0.0 } + if inside == 0 { -0.1 } else { 0.0 } - (b.words.len().saturating_sub(40) as f32 / 900.0);
        // Il pezzo migliore di ogni paragrafo del manuale.
        match best.iter_mut().find(|x| blocks[x.1].section == b.section) {
            Some(x) if s > x.0 => *x = (s, i),
            Some(_) => {}
            None => best.push((s, i)),
        }
    }
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    let least = if sure { 0.62 } else { 0.8 };
    // Il primo risponde; gli altri, se gli arrivano vicino, si propongono.
    let top = best.first().map_or(0.0, |b| b.0);
    best.into_iter().filter(|b| b.0 >= least && b.0 > top * 0.72).take(3).map(|(_, i)| page(i, &blocks, &chapters, &sections)).collect()
}

fn page(i: usize, blocks: &[Block], chapters: &[(String, String, Vec<String>)], sections: &[(String, Vec<String>)]) -> Page {
    let b = &blocks[i];
    let mut text = b.text.clone();
    // Una riga di elenco da sola puo' essere un passo: seguono le altre, finche' stanno.
    for x in blocks[i + 1..].iter().take_while(|x| x.section == b.section) {
        let steps = text.ends_with(':') || b.item && x.item && sections[b.section].0 != chapters[b.chapter].1;
        if !steps && text.len() > 140 || text.len() + x.text.len() > 620 || !b.item && !x.item && text.len() > 140 || b.item && sections[b.section].0 == chapters[b.chapter].1 {
            break;
        }
        text.push('\n');
        text += &x.text;
    }
    // Il numero del capitolo non serve.
    let title = sections[b.section].0.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ');
    Page { title: title.into(), text, anchor: chapters[b.chapter].0.clone() }
}

/// La richiesta chiede come si fa o a che cosa serve qualcosa? Allora risponde il manuale. Le altre
/// domande ("quanti dischi ci sono?") vanno al modello.
pub fn question(text: &str, lang: usize) -> bool {
    let w = words(text);
    let l = w.join(" ") + " ";
    if lang > 1 {
        return parole::HOW[lang - 2].iter().any(|q| l.starts_with(q)) && !["comment ca va ", "comment vas tu ", "comment tu t ", "como estas ", "como te llamas ", "como te chamas ", "como vai "].iter().any(|q| l.starts_with(q));
    }
    let l = l.trim_start_matches("scusa ").trim_start_matches("ciao ").trim_start_matches("mi dici ").trim_start_matches("spiegami ").trim_start_matches("dimmi ").trim_start_matches("tell me ").trim_start_matches("explain ");
    ["come ", "cos e ", "cosa e ", "che cos e ", "che cosa e ", "a cosa serve ", "a che serve ", "si puo ", "si possono ", "posso ", "how do ", "how can ", "how to ", "how does ", "can i ", "what does "].iter().any(|q| l.starts_with(q))
        && !["come va ", "come stai ", "come ti chiami ", "come si chiama "].iter().any(|q| l.starts_with(q))
}
