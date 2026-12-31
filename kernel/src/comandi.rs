//! I comandi del Terminale: nomi, uso, spiegazione ed esempio nelle due lingue, e l'aiuto che
//! li mostra. Chi non conosce il sistema parte da `aiuto` e puo' chiedere anche con parole sue.

use crate::console::{ACCENT, DIM, FG, OK, WARN};
use crate::lingua::{en, t, two};
use crate::print::set_color;
use crate::{kprint, kprintln, say};
use alloc::string::String;
use alloc::vec::Vec;

pub struct Cmd {
    /// Nome italiano (quello che riconosce la shell) e inglese.
    name: (&'static str, &'static str),
    args: (&'static str, &'static str),
    what: (&'static str, &'static str),
    /// Esempi senza il nome del comando, separati da `|`; vuoto = si scrive da solo.
    example: (&'static str, &'static str),
    group: usize,
    /// Altre parole con cui lo si puo' cercare.
    words: &'static str,
}

// lingue
const GROUPS: [(&str, &str, &str); 6] = [
    ("file", "File e cartelle", "Files and folders"),
    ("programmi", "Programmi", "Programs"),
    ("rete", "Rete e Internet", "Network and Internet"),
    ("sistema", "Sistema", "System"),
    ("utente", "Utente e permessi", "User and permissions"),
    ("tecnici", "Comandi tecnici", "Technical commands"),
];

macro_rules! cmds {
    ($($g:literal $n:literal $ne:literal, $a:literal $ae:literal, $w:literal $we:literal, $e:literal $ee:literal, $k:literal;)*) => {
        pub const ALL: &[Cmd] = &[$(Cmd { name: ($n, $ne), args: ($a, $ae), what: ($w, $we), example: ($e, $ee), group: $g, words: $k }),*];
    };
}

cmds! {
    0 "ls" "ls", "[cartella]" "[folder]", "mostra che cosa c'è in una cartella" "show what is in a folder", "/dati/Documenti" "/dati/Documenti", "elenco lista vedere dir list directory";
    0 "cd" "cd", "<cartella>" "<folder>", "si sposta in una cartella ('cd ..' torna indietro)" "move to a folder ('cd ..' goes back)", "/dati/Documenti|.." "/dati/Documenti|..", "vai entrare cambiare go enter change";
    0 "pwd" "pwd", "" "", "dice in quale cartella ti trovi" "tell which folder you are in", "" "", "dove where";
    0 "cat" "cat", "<file>" "<file>", "mostra il contenuto di un file di testo" "show the contents of a text file", "/dati/Documenti/nota.txt" "/dati/Documenti/note.txt", "leggi leggere aprire read open";
    0 "scrivi" "write", "<file> <testo>" "<file> <text>", "crea un file con il testo indicato (se c'è già lo sostituisce)" "create a file with the given text (replaces it if it exists)", "/dati/Documenti/nota.txt Comprare il latte" "/dati/Documenti/note.txt Buy some milk", "creare nuovo testo create new text";
    0 "copia" "copy", "<file> <destinazione>" "<file> <destination>", "copia un file o una cartella in un'altra cartella, anche su una chiavetta" "copy a file or folder to another folder, also on a USB stick", "/dati/Documenti/nota.txt /dati/Scaricati" "/dati/Documenti/note.txt /dati/Scaricati", "copiare duplicare cp duplicate";
    0 "sposta" "move", "<file> <cartella>" "<file> <folder>", "sposta un file o una cartella; i nomi con gli spazi vanno tra virgolette" "move a file or folder; names with spaces go in quotes", "/dati/Documenti/nota.txt /esterni/CHIAVETTA" "/dati/Documenti/note.txt /esterni/STICK", "mv trasferire chiavetta usb transfer stick";
    0 "espelli" "eject", "<disco>" "<disk>", "prepara una chiavetta o un disco esterno per essere staccato" "get a USB stick or external disk ready to be unplugged", "CHIAVETTA" "STICK", "staccare rimuovere chiavetta usb unplug remove stick";
    0 "impronta" "checksum", "<file>" "<file>", "calcola l'impronta SHA-256, per controllare che due file siano uguali" "compute the SHA-256 checksum, to check that two files are the same", "/dati/Scaricati/file.iso" "/dati/Scaricati/file.iso", "sha256 hash verifica controllo verify";
    0 "cerca" "find", "<parole>" "<words>", "cerca i file per nome, e i testi anche per contenuto, dalla cartella in cui sei" "find files by name, and text files by content too, from the current folder", "bolletta 2026" "invoice 2026", "trovare ricerca grep search";
    0 "modifica" "edit", "<file>" "<file>", "apre un file di testo nel Blocco note" "open a text file in the Notepad", "/dati/Documenti/nota.txt" "/dati/Documenti/note.txt", "editor nano vi scrivere correggere write";
    0 "backup" "backup", "[riprendi | computer [cartella] | copie | apri <n> | controlla <n> | torna <n> | tieni <n> | ogni <giorni>]" "[restore | computer [folder] | copies | open <n> | check <n> | bring <n> | keep <n> | every <days>]", "fa la copia di sicurezza dei documenti nel posto scelto nel Pannello; 'riprendi' riporta i file che mancano; 'computer' copia l'intero computer, 'copie' le elenca, 'apri' ne mostra i documenti, 'controlla' la rilegge, 'torna' la riporta su un disco partendo dal CD, 'tieni' decide quante conservarne, 'ogni' ogni quanti giorni farla da sola" "back up your documents to the place chosen in the Control panel; 'restore' brings back missing files; 'computer' copies the whole computer, 'copies' lists the copies, 'open' shows the documents of one, 'check' reads it back, 'bring' writes it to a disk after starting from the CD, 'keep' sets how many to keep, 'every' how many days between automatic ones", "|riprendi|computer /esterni/DISCO|copie|apri 1" "|restore|computer /esterni/DISK|copies|open 1", "copia sicurezza salvataggio safe copy";
    0 "stampa" "print", "<file>|aggiungi <indirizzo>" "<file>|add <address>", "stampa un testo, un'immagine o un PDF; 'aggiungi' aggiunge una stampante di rete" "print a text, a picture or a PDF; 'add' adds a network printer", "/dati/Documenti/nota.txt|aggiungi 192.168.1.20" "/dati/Documenti/note.txt|add 192.168.1.20", "stampante printer carta paper";
    0 "rinomina" "rename", "<file> <nuovo nome>" "<file> <new name>", "cambia nome a un file o a una cartella" "rename a file or folder", "/dati/Documenti/nota.txt spesa.txt" "/dati/Documenti/note.txt shopping.txt", "mv nome name";
    0 "mkdir" "mkdir", "<cartella>" "<folder>", "crea una cartella" "create a folder", "/dati/Documenti/Lavoro" "/dati/Documenti/Work", "creare nuova directory create new";
    0 "cestina" "trash", "<file>" "<file>", "sposta un file nel Cestino, da dove si può riprendere" "move a file to the Trash, from where you can get it back", "/dati/Documenti/nota.txt" "/dati/Documenti/note.txt", "eliminare cancellare cestino delete remove";
    0 "ripristina" "restore", "[numero]" "[number]", "elenca le copie automatiche dei documenti e ne recupera una; 'tutti' recupera gli ultimi cambiati insieme" "list the automatic copies of documents and restore one; 'all' restores the last ones changed together", "|3|tutti" "|3|all", "recuperare recupero copia versione precedente cancellato backup recover deleted previous version undo";
    0 "appunti" "clipboard", "[testo]" "[text]", "mostra il testo copiato, o copia quello indicato; Ctrl+V lo incolla" "show the copied text, or copy the given one; Ctrl+V pastes it", "|Testo da copiare" "|Text to copy", "copiare incollare copia incolla copy paste clipboard";
    0 "rm" "rm", "<file>" "<file>", "elimina un file o una cartella vuota senza passare dal Cestino" "delete a file or an empty folder without using the Trash", "/dati/Documenti/nota.txt" "/dati/Documenti/note.txt", "eliminare cancellare delete remove";
    1 "apri" "open", "<file>" "<file>", "apre un file con il programma adatto" "open a file with the right program", "/dati/Documenti/lettera.odt" "/dati/Documenti/letter.odt", "aprire avviare documento foto video start document photo";
    1 "store" "store", "[cerca|installa|togli|aggiorna|componenti] <nome>" "[search|install|remove|update|components] <name>", "scarica e installa programmi dai siti ufficiali; da solo mostra il catalogo" "download and install programs from official sites; alone it shows the catalogue", "|installa firefox|cerca scacchi" "|install firefox|search chess", "negozio browser firefox app programma installare scaricare shop program install download";
    1 "programmi" "programs", "" "", "elenca i piccoli programmi di prova" "list the small demo programs", "" "", "elenco applicazioni list applications apps";
    1 "esegui" "run", "<nome>" "<name>", "avvia un programma di prova o un pacchetto installato" "start a demo program or an installed package", "ciao" "ciao", "avviare lanciare start launch";
    1 "pacchetti" "packages", "[installa|rimuovi|installati] <nome>" "[install|remove|installed] <name>", "elenca, installa o toglie i pacchetti" "list, install or remove packages", "|installa dado|rimuovi dado" "|install dado|remove dado", "installare disinstallare programma app uninstall program";
    1 "linux" "linux", "<comando>" "<command>", "esegue un comando Linux (di solito basta scriverlo da solo); Ctrl+C lo ferma" "run a Linux command (usually typing it alone is enough); Ctrl+C stops it", "df -h|grep -r parola /dati/Documenti" "df -h|grep -r word /dati/Documenti", "bash sh";
    1 "ps" "ps", "" "", "elenca i programmi in esecuzione, con il loro numero" "list the running programs, with their number", "" "", "processi attivi aperti processes running tasks";
    1 "uccidi" "kill", "<numero>" "<number>", "chiude un programma bloccato (il numero lo dà 'ps')" "close a stuck program ('ps' gives the number)", "42" "42", "chiudere terminare bloccato close end stuck task";
    2 "rete" "network", "[cerca|dns <ip>]" "[search|dns <ip>]", "stato della rete; 'cerca' trova i computer vicini" "network status; 'search' finds nearby computers", "|cerca|dns 1.1.1.1" "|search|dns 1.1.1.1", "internet connessione indirizzo ip connection address computer condivise shared";
    2 "condividi" "share", "[cartella|password <password>|togli <nome>|accendi|spegni]" "[folder|password <password>|remove <name>|on|off]", "condivide una cartella di Dati con gli altri computer della rete; da solo mostra quelle condivise" "share a Data folder with the other computers on the network; alone it lists the shared ones", "/dati/Documenti|togli Documenti" "/dati/Documenti|remove Documenti", "cartelle condivise windows smb rete shared folders network";
    2 "ping" "ping", "<computer>" "<computer>", "controlla se un computer o un sito risponde" "check whether a computer or site answers", "example.com" "example.com", "prova connessione test connection";
    2 "risolvi" "resolve", "<nome>" "<name>", "trova l'indirizzo IP di un nome" "find the IP address of a name", "example.com" "example.com", "dns nslookup";
    2 "scarica" "download", "<indirizzo> <file>" "<address> <file>", "scarica un file da Internet" "download a file from the Internet", "https://example.com/ /dati/Scaricati/pagina.html" "https://example.com/ /dati/Scaricati/page.html", "download wget curl";
    2 "naviga" "browse", "<indirizzo>" "<address>", "apre una pagina nel Navigatore" "open a page in the Navigator", "example.com" "example.com", "sito web browser internet website";
    3 "ia" "ai", "<richiesta>" "<request>", "chiede a Wolmuti AI, che funziona senza Internet, il comando adatto; lo scrive e aspetta il tuo Invio" "ask Wolmuti AI, which works without the Internet, for the right command; it writes it and waits for your Enter", "crea una cartella Vacanze" "make a folder called Holidays", "intelligenza artificiale assistente wolmuti chiedere assistant ask";
    3 "calcola" "calc", "<conto>" "<sum>", "fa un conto, con + - * / ^ % e parentesi" "do a sum, with + - * / ^ % and brackets", "(12,5 + 3) * 4|200 + 10%" "(12.5 + 3) * 4|200 + 10%", "calcolatrice matematica calculator math";
    3 "schermata" "screenshot", "" "", "salva un'immagine dello schermo nella cartella Immagini (come il tasto Stamp)" "save a picture of the screen in the Pictures folder (like the Print Screen key)", "" "", "cattura foto schermo capture screen";
    3 "info" "info", "" "", "versione e informazioni sul sistema" "system version and information", "" "", "versione version about";
    3 "tempo" "uptime", "" "", "da quanto tempo è acceso il computer" "how long the computer has been on", "" "", "acceso on";
    3 "mem" "mem", "" "", "memoria usata e libera" "used and free memory", "" "", "ram memoria memory";
    3 "cpu" "cpu", "" "", "modello e funzioni del processore" "processor model and features", "" "", "processore processor";
    3 "dischi" "disks", "" "", "elenca i dischi e i lettori" "list disks and drives", "" "", "disco spazio unità disk drive space";
    3 "aggiorna" "update", "[installa|app|indietro]" "[install|app|back]", "cerca aggiornamenti; 'installa' li installa" "look for updates; 'install' installs them", "|installa|indietro" "|install|back", "aggiornamento versione nuova upgrade new version";
    3 "versioni" "versions", "" "", "mostra le due copie del sistema, in uso e di riserva" "show the two copies of the system, in use and spare", "" "", "slot copia riserva spare";
    3 "cambiaslot" "switchslot", "" "", "al prossimo avvio usa l'altra copia del sistema" "use the other copy of the system at the next start", "" "", "tornare precedente go back previous rollback";
    3 "installa" "install", "[aggiorna]" "[update]", "dal CD o dalla chiavetta installa Wolmuti OS sul disco (chiede conferma); 'aggiorna' rinnova quello già installato e tiene i file" "from the CD or USB stick, install Wolmuti OS on the disk (asks first); 'update' renews the installed one and keeps the files", "|aggiorna" "|update", "installare disco setup disk";
    3 "pulisci" "clear", "" "", "pulisce lo schermo del Terminale" "clear the Terminal screen", "" "", "cls cancellare schermo screen";
    3 "riavvia" "reboot", "" "", "riavvia il computer" "restart the computer", "" "", "riavviare restart";
    3 "spegni" "shutdown", "" "", "spegne il computer" "turn the computer off", "" "", "spegnere chiudere turn off power";
    3 "aiuto" "help", "[comando|argomento|parole]" "[command|topic|words]", "mostra questo aiuto o quello di un comando" "show this help or that of a command", "copia|rete|come elimino un file" "copy|network|how do I delete a file", "help manuale manual";
    3 "manuale" "manual", "" "", "apre il manuale completo" "open the full manual", "" "", "guida libro istruzioni guide instructions";
    4 "chi" "whoami", "" "", "dice con quale utente sei entrato" "tell which user you are signed in as", "" "", "utente nome user name";
    4 "admin" "admin", "" "", "diventa amministratore, o torna utente normale" "become administrator, or go back to a normal user", "" "", "amministratore root sudo administrator";
    4 "permessi" "chmod", "<numero> <file>" "<number> <file>", "cambia chi può leggere e scrivere un file di /sistema" "change who can read and write a file in /sistema", "640 /sistema/registro/prova.txt" "640 /sistema/registro/prova.txt", "diritti accesso rights access";
    5 "pci" "pci", "" "", "elenca le schede collegate" "list the connected cards", "" "", "periferiche hardware devices";
    5 "mappa" "map", "" "", "mappa della memoria data dal firmware" "memory map given by the firmware", "" "", "";
    5 "eco" "echo", "<testo>" "<text>", "ripete il testo" "repeat the text", "ciao" "hello", "";
    5 "colori" "colors", "" "", "prova i colori del Terminale" "test the Terminal colours", "" "", "";
    5 "alloca" "alloc", "<KiB>" "<KiB>", "prova la memoria del nucleo" "test the kernel memory", "64" "64", "";
    5 "frame" "frame", "" "", "prende e restituisce una pagina di memoria" "take and give back a page of memory", "" "", "";
    5 "traccia" "trace", "" "", "scrive sulla porta seriale le richieste dei programmi" "write program requests to the serial port", "" "", "debug";
    5 "provagiornale" "journaltest", "" "", "simula un'interruzione per provare il giornale del disco" "simulate a power cut to test the disk journal", "" "", "";
    5 "int3" "int3", "" "", "prova il gestore degli errori" "test the error handler", "" "", "";
}

impl Cmd {
    fn name(&self) -> &'static str {
        two(self.name.0, self.name.1)
    }
}

/// Il nome che la shell riconosce per una parola scritta in una delle due lingue.
pub fn canonical(word: &str) -> Option<&'static str> {
    ALL.iter().find(|c| c.name.0 == word).or_else(|| ALL.iter().find(|c| c.name.1 == word)).map(|c| c.name.0)
}

/// La spiegazione breve di un comando, se si puo' proporre (quelli tecnici no).
pub fn summary(name: &str) -> Option<&'static str> {
    let c = ALL.iter().find(|c| c.name.0 == name && c.group != 5)?;
    t(c.what.0, c.what.1).split(';').next()
}

fn line(c: &Cmd) {
    set_color(ACCENT);
    let args = t(c.args.0, c.args.1);
    let head = alloc::format!("{} {}", c.name(), args);
    // Gli argomenti lunghi si vedono nell'aiuto del singolo comando.
    kprint!("  {:<30}", if head.chars().count() > 29 { c.name() } else { &head });
    set_color(FG);
    kprintln!("{}", t(c.what.0, c.what.1));
}

fn title(s: &str) {
    set_color(OK);
    kprintln!("{}", s);
    set_color(FG);
}

fn detail(c: &Cmd) {
    set_color(ACCENT);
    kprintln!("{} {}", c.name(), t(c.args.0, c.args.1));
    set_color(FG);
    kprintln!("  {}.", t(c.what.0, c.what.1));
    if !c.args.0.is_empty() {
        say!("  Al posto di <...> metti il tuo valore; ciò che sta fra [ ] si può omettere.", "  Replace <...> with your own value; what is inside [ ] can be left out.");
    }
    let ex = two(c.example.0, c.example.1);
    title(if ex.contains('|') { t("  Esempi", "  Examples") } else { t("  Esempio", "  Example") });
    for e in ex.split('|') {
        kprintln!("    {} {}", c.name(), e);
    }
    if c.name.0 != c.name.1 {
        let other = if en() { c.name.0 } else { c.name.1 };
        set_color(DIM);
        say!("  Funziona anche: {}", "  This works too: {}", other);
        set_color(FG);
    }
}

/// Parole che non aiutano a cercare.
const NOISE: [&str; 27] = ["file", "come", "che", "con", "del", "della", "dei", "per", "una", "uno", "the", "how", "what", "can", "and", "for", "voglio", "posso", "faccio", "fare", "want", "with", "from", "sono", "mio", "miei", "does"];

/// Comandi piu' vicini a una domanda scritta con parole proprie.
fn search(q: &str) -> Vec<&'static Cmd> {
    let q = q.to_lowercase();
    let words: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 && !NOISE.contains(w)).collect();
    let mut found: Vec<(usize, &Cmd)> = ALL
        .iter()
        .map(|c| {
            let text = alloc::format!("{} {} {} {} {}", c.name.0, c.name.1, c.what.0, c.what.1, c.words).to_lowercase();
            let score = words
                .iter()
                .map(|w| {
                    // "elimino", "eliminare" ed "elimina" hanno la stessa radice.
                    let n = w.chars().count();
                    let root: String = w.chars().take(if n > 5 { n - 2 } else if n > 4 { n - 1 } else { n }).collect();
                    let hit = text.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(&root));
                    if !hit { 0 } else if c.words.contains(&*root) || c.name.0.starts_with(&root) || c.name.1.starts_with(&root) { 3 } else { 1 }
                })
                .sum();
            (score, c)
        })
        .filter(|x| x.0 > 0)
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.truncate(6);
    found.into_iter().map(|x| x.1).collect()
}

pub fn help(arg: &str) {
    let arg = arg.trim();
    if arg.is_empty() || arg == "tutto" || arg == "all" {
        for (g, group) in GROUPS.iter().enumerate() {
            if g == 5 && arg.is_empty() {
                continue;
            }
            title(t(group.1, group.2));
            ALL.iter().filter(|c| c.group == g).for_each(line);
        }
        title(t("Per cominciare", "Getting started"));
        say!("  aiuto copia                   spiega un comando, con gli esempi", "  help copy                     explain a command, with examples");
        say!("  aiuto come elimino un file    cerca il comando con parole tue", "  help how do I delete a file   find the command in your own words");
        say!("  tasto Tab                     completa comandi e nomi di file", "  Tab key                       complete commands and file names");
        say!("  freccia su                    richiama i comandi già scritti", "  up arrow                      bring back earlier commands");
        say!("  aiuto tecnici                 altri comandi, per chi sviluppa", "  help technical                more commands, for developers");
        say!("I tuoi file sono in /dati. Funzionano anche i comandi di Windows, Mac e Linux: 'aiuto windows'.", "Your files are in /dati. Windows, Mac and Linux commands work too: 'help windows'.");
        return;
    }
    if let Some(c) = ALL.iter().find(|c| c.name.0 == arg || c.name.1 == arg) {
        detail(c);
        // "rete" e "programmi" sono anche argomenti.
        if GROUPS.iter().all(|g| g.0 != arg) {
            return;
        }
    }
    let q = arg.to_lowercase();
    if let Some(g) = GROUPS.iter().position(|g| g.0 == q || g.1.to_lowercase() == q || g.2.to_lowercase() == q || g.2.to_lowercase().split(' ').next() == Some(&q)) {
        title(t(GROUPS[g].1, GROUPS[g].2));
        ALL.iter().filter(|c| c.group == g).for_each(line);
        return;
    }
    let found = search(arg);
    if found.is_empty() {
        set_color(WARN);
        say!("Non ho trovato un comando per '{}'. Scrivi 'aiuto' per vederli tutti.", "I found no command for '{}'. Type 'help' to see them all.", arg);
        set_color(FG);
        return;
    }
    title(t("Forse cerchi", "You may be looking for"));
    found.into_iter().for_each(line);
}

/// Distanza fra due parole: quante lettere vanno cambiate, tolte o aggiunte.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let v = (diag + (x != *y) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            diag = row[j + 1];
            row[j + 1] = v;
        }
    }
    row[b.len()]
}

pub fn unknown(name: &str) {
    set_color(WARN);
    say!("Non conosco il comando '{}'.", "I don't know the command '{}'.", name);
    set_color(FG);
    let near = ALL.iter().flat_map(|c| [(distance(name, c.name.0), c.name.0), (distance(name, c.name.1), c.name.1)]).filter(|x| x.0 <= (name.chars().count().div_ceil(3)).min(2)).min_by_key(|x| x.0);
    let mut similar = search(name);
    similar.truncate(3);
    if let Some((_, n)) = near {
        say!("Volevi dire '{}'?", "Did you mean '{}'?", n);
    } else if !similar.is_empty() {
        similar.into_iter().for_each(line);
    }
    say!("Scrivi 'aiuto' per vedere i comandi.", "Type 'help' to see the commands.");
}

/// Completa cio' che si sta scrivendo: (nuova riga, scelte possibili se sono piu' d'una).
pub fn complete(line: &str, cwd: &str) -> (String, Vec<String>) {
    let (head, word) = line.rsplit_once(' ').map_or(("", line), |(h, w)| (h, w));
    let first = head.trim().is_empty() || matches!(head.trim(), "aiuto" | "help");
    let (base, start, mut names): (String, &str, Vec<String>) = if first {
        let i = if en() { 1 } else { 0 };
        let pick = |c: &Cmd, k: usize| String::from(if k == 0 { c.name.0 } else { c.name.1 });
        let mut v: Vec<String> = ALL.iter().map(|c| pick(c, i)).filter(|n| n.starts_with(word)).collect();
        if v.is_empty() {
            v = ALL.iter().map(|c| pick(c, 1 - i)).filter(|n| n.starts_with(word)).collect();
        }
        if v.is_empty() {
            v = crate::altri::names().filter(|n| n.starts_with(&word.to_lowercase())).map(String::from).collect();
        }
        (String::new(), word, v)
    } else {
        let (dir, start) = word.rsplit_once('/').map_or(("", word), |(d, s)| (&word[..d.len() + 1], s));
        let list = crate::vfs::with(|v| v.list(&absolute(cwd, dir))).unwrap_or_default();
        let low = start.to_lowercase();
        let v = list.into_iter().filter(|e| e.name.to_lowercase().starts_with(&low)).map(|e| if e.is_dir { e.name + "/" } else { e.name }).collect();
        (String::from(dir), start, v)
    };
    let prefix = |s: &str| if head.is_empty() { alloc::format!("{base}{s}") } else { alloc::format!("{head} {base}{s}") };
    names.sort();
    names.dedup();
    match &names[..] {
        [] => (line.into(), Vec::new()),
        [one] => (prefix(one) + if one.ends_with('/') { "" } else { " " }, Vec::new()),
        [a, rest @ ..] => {
            let mut common: String = a.clone();
            for b in rest {
                let n = common.chars().zip(b.chars()).take_while(|(x, y)| x.to_lowercase().eq(y.to_lowercase())).count();
                common = common.chars().take(n).collect();
            }
            if common.chars().count() > start.chars().count() { (prefix(&common), Vec::new()) } else { (line.into(), names) }
        }
    }
}

/// Percorso completo a partire dalla cartella in cui ci si trova.
pub fn absolute(cwd: &str, p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let from = if p.starts_with('/') { "" } else { cwd };
    for part in from.split('/').chain(p.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            x => out.push(x),
        }
    }
    alloc::format!("/{}", out.join("/"))
}
