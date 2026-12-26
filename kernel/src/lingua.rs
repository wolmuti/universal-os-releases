//! Italiano e inglese. I testi stanno accanto al codice che li usa: `t("italiano", "english")`.
//! Gli errori dei livelli bassi restano in italiano e si traducono quando si mostrano, con `err`.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, Ordering};

pub static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn t<'a>(it: &'a str, en_: &'a str) -> &'a str {
    if en() { en_ } else { it }
}

/// Come `format!`, con i due testi.
#[macro_export]
macro_rules! tf {
    ($it:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lingua::en() { alloc::format!($en $(, $a)*) } else { alloc::format!($it $(, $a)*) }
    };
}

/// Come `kprintln!`, con i due testi.
#[macro_export]
macro_rules! say {
    ($it:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lingua::en() { $crate::kprintln!($en $(, $a)*) } else { $crate::kprintln!($it $(, $a)*) }
    };
}

/// Come `status`, con i due testi. Non usa l'heap: serve anche all'inizio dell'avvio.
#[macro_export]
macro_rules! boot {
    ($ok:expr, $it:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lingua::en() {
            $crate::print::status($ok, format_args!($en $(, $a)*))
        } else {
            $crate::print::status($ok, format_args!($it $(, $a)*))
        }
    };
}

/// Traduce un errore dei livelli bassi. In italiano mette gli accenti, che nel codice sono apostrofi.
pub fn err(e: &str) -> String {
    if en() {
        if let Some(x) = ERRORS.iter().find(|x| x.0 == e) {
            return x.1.into();
        }
        return e.into();
    }
    let mut s: String = e.into();
    for (a, b) in [("e' ", "è "), ("puo' ", "può "), ("gia'", "già"), ("piu' ", "più "), ("autorita'", "autorità")] {
        s = s.replace(a, b);
    }
    s
}

const ERRORS: &[(&str, &str)] = &[
    ("c'e' gia' un archivio in preparazione", "an archive is already being made"),
    ("troppo grande per l'archivio: comprimi meno file per volta", "too large for the archive: compress fewer files at a time"),
    ("errore nella compressione", "compression error"),
    ("disco pieno", "disk full"),
    ("tabella FAT rovinata", "damaged FAT table"),
    ("cartella rovinata", "damaged folder"),
    ("file rovinato", "damaged file"),
    ("la cartella principale e' piena", "the main folder is full"),
    ("troppo grande per una chiavetta FAT32: il limite e' 4 GB", "too large for a FAT32 drive: the limit is 4 GB"),
    ("disco NTFS rovinato", "damaged NTFS disk"),
    ("file speciale di Windows: non si puo' cambiare", "special Windows file: it cannot be changed"),
    ("Windows e' in sospeso: spegnilo del tutto per scrivere qui", "Windows is suspended: shut it down completely to write here"),
    ("disco da controllare in Windows prima di scriverci", "check this disk in Windows before writing to it"),
    ("versione di NTFS troppo vecchia per scriverci", "NTFS version too old to write to"),
    ("tabella dei file troppo frammentata: serve una deframmentazione da Windows", "file table too fragmented: defragment it from Windows"),
    ("nome non valido per Windows", "name not valid for Windows"),
    ("non si puo' cambiare la radice del disco", "the root of the disk cannot be changed"),
    ("disco ext4 rovinato", "damaged ext4 disk"),
    ("file compresso dal sistema di Windows: non si puo' leggere", "file compressed by the Windows system: it cannot be read"),
    ("file senza contenuto", "file without content"),
    ("file cifrato da Windows", "file encrypted by Windows"),
    ("file cifrato", "encrypted file"),
    ("troppi collegamenti", "too many links"),
    ("questo disco si puo' solo leggere", "this disk is read only"),
    ("il disco non e' piu' collegato", "the disk is no longer connected"),
    ("il disco USB non risponde", "the USB disk does not respond"),
    ("c'e' gia' una copia in corso", "a copy is already in progress"),
    ("file troppo grande per questa destinazione", "file too large for this destination"),
    ("manca la chiave pubblica: senza non posso controllare la firma", "the public key is missing: without it I cannot check the signature"),
    ("la firma non e' leggibile", "the signature cannot be read"),
    ("la firma non e' valida: aggiornamento rifiutato", "the signature is not valid: update refused"),
    ("il file dell'aggiornamento non e' leggibile", "the update file cannot be read"),
    ("file non trovato", "file not found"),
    ("l'aggiornamento non e' firmato: rifiutato", "the update is not signed: refused"),
    ("e' piu' vecchio di un aggiornamento gia' visto: rifiutato", "it is older than an update already seen: refused"),
    ("sistema non montato", "system not mounted"),
    ("il file e' piu' corto del previsto", "the file is shorter than expected"),
    ("nessun aggiornamento trovato", "no update found"),
    ("questo sistema non e' installato su disco", "this system is not installed on a disk"),
    ("sul disco manca la partizione delle applicazioni", "the apps partition is missing from the disk"),
    ("la partizione delle applicazioni e' troppo piccola", "the apps partition is too small"),
    ("il sistema nuovo non entra nello spazio riservato", "the new system does not fit in the reserved space"),
    ("il file scaricato non corrisponde a quello firmato: rifiutato", "the downloaded file does not match the signed one: refused"),
    ("il sistema nuovo non e' valido", "the new system is not valid"),
    ("le applicazioni non sono installate", "the apps are not installed"),
    ("non c'e' una copia precedente delle applicazioni", "there is no previous copy of the apps"),
    ("serve l'amministratore: attivalo in Impostazioni, Sicurezza", "administrator needed: turn it on in Settings, Security"),
    ("il file non contiene una chiave pubblica", "the file does not contain a public key"),
    ("metti il file chiave-aggiornamenti.txt in Dati e riprova", "put the file chiave-aggiornamenti.txt in Data and try again"),
    ("il disco SATA non risponde", "the SATA disk does not respond"),
    ("errore del disco SATA", "SATA disk error"),
    ("lettura oltre la fine della partizione", "read past the end of the partition"),
    ("scrittura oltre la fine della partizione", "write past the end of the partition"),
    ("lettura oltre la fine del file", "read past the end of the file"),
    ("copia interrotta", "copy stopped"),
    ("troppi file cambiati durante la copia: riprova quando il computer e' meno occupato", "too many files changed during the copy: try again when the computer is less busy"),
    ("la copia e' rovinata", "the copy is damaged"),
    ("password della copia sbagliata", "wrong password for the copy"),
    ("serve un amministratore", "an administrator is needed"),
    ("cifratura non riuscita", "encryption failed"),
    ("compressione non riuscita", "compression failed"),
    ("la copia viene da una versione piu' nuova: usa il suo CD", "the copy comes from a newer version: use its CD"),
    ("la data del computer e' prima dell'ultima copia: controlla data e ora", "the computer date is earlier than the last copy: check date and time"),
    ("il disco non ha scritto bene la copia", "the disk did not write the copy correctly"),
    ("una copia si puo' solo leggere", "a copy can only be read"),
    ("il CD e' di sola lettura", "the CD is read only"),
    ("il nome non puo' contenere /", "the name cannot contain /"),
    ("sola lettura", "read only"),
    ("lettura fuori dal file", "read outside the file"),
    ("fuori dal disco in RAM", "outside the RAM disk"),
    ("nome non valido", "invalid name"),
    ("il nome contiene caratteri non permessi", "the name contains characters that are not allowed"),
    ("volume troppo piccolo", "volume too small"),
    ("non e' un volume exFAT", "not an exFAT volume"),
    ("volume exFAT rovinato", "damaged exFAT volume"),
    ("bitmap di allocazione mancante", "allocation bitmap missing"),
    ("cartella non trovata", "folder not found"),
    ("non e' una cartella", "not a folder"),
    ("e' una cartella", "it is a folder"),
    ("spazio su disco insufficiente", "not enough disk space"),
    ("esiste gia' una cartella con questo nome", "a folder with this name already exists"),
    ("esiste gia'", "it already exists"),
    ("una cartella non puo' finire dentro se stessa", "a folder cannot go inside itself"),
    ("esiste gia' un elemento con questo nome", "an item with this name already exists"),
    ("i dati non entrano nello spazio riservato al file", "the data does not fit in the space reserved for the file"),
    ("non supportato", "not supported"),
    ("disco non risponde (timeout)", "disk does not respond (timeout)"),
    ("guasto del dispositivo (DF)", "device fault (DF)"),
    ("comando rifiutato dal disco (ABRT)", "command refused by the disk (ABRT)"),
    ("settore non trovato (IDNF)", "sector not found (IDNF)"),
    ("settore illeggibile (UNC)", "unreadable sector (UNC)"),
    ("errore del disco", "disk error"),
    ("indirizzo oltre il limite LBA28 e il disco non supporta LBA48", "address beyond the LBA28 limit and the disk does not support LBA48"),
    ("non e' un disco", "not a disk"),
    ("errore del disco in scrittura", "disk write error"),
    ("non e' un lettore CD", "not a CD drive"),
    ("il lettore CD non manda dati", "the CD drive sends no data"),
    ("nessun disco trovato", "no disk found"),
    ("il CD o la chiavetta di installazione non c'e'", "the installation CD or USB stick is missing"),
    ("disco assente", "disk missing"),
    ("immagine assente", "image missing"),
    ("tabella delle partizioni non valida", "invalid partition table"),
    ("applicazioni assenti", "apps missing"),
    ("slots.txt mancante", "slots.txt missing"),
    ("partizione di avvio assente", "boot partition missing"),
    ("limine.conf mancante", "limine.conf missing"),
    ("slot mancante", "slot missing"),
    ("il disco non ha scritto bene il sistema nuovo", "the disk did not write the new system correctly"),
    ("Copio il sistema sul disco", "Copying the system to the disk"),
    ("Creo le partizioni", "Creating the partitions"),
    ("Preparo la partizione di sistema (UFS)", "Preparing the system partition (UFS)"),
    ("Preparo la partizione dati (exFAT)", "Preparing the data partition (exFAT)"),
    ("Fatto: togli il CD o la chiavetta e riavvia", "Done: remove the CD or USB stick and restart"),
    ("programma non trovato", "program not found"),
    ("permesso negato", "permission denied"),
    ("formato del programma non riconosciuto", "unknown program format"),
    ("memoria esaurita", "out of memory"),
    ("il programma non si avvia", "the program does not start"),
    ("le applicazioni Linux non sono installate", "the Linux apps are not installed"),
    ("nessuna scheda di rete", "no network card"),
    ("tempo scaduto", "timed out"),
    ("nessuna rete", "no network"),
    ("nessuna scheda di rete supportata", "no supported network card"),
    ("nessun indirizzo dal DHCP (la VM e' collegata in rete?)", "no address from DHCP (is the VM connected to the network?)"),
    ("nome non trovato (DNS)", "name not found (DNS)"),
    ("la rete non e' ancora pronta", "the network is not ready yet"),
    ("connessione impossibile", "connection not possible"),
    ("connessione rifiutata", "connection refused"),
    ("il server non risponde", "the server does not respond"),
    ("connessione chiusa", "connection closed"),
    ("errore di invio", "send error"),
    ("errore di ricezione", "receive error"),
    ("nessun indirizzo", "no address"),
    ("il disco NVMe non risponde", "the NVMe disk does not respond"),
    ("errore del disco NVMe", "NVMe disk error"),
    ("il controller non usa pagine da 4 KiB", "the controller does not use 4 KiB pages"),
    ("il controller non si ferma", "the controller does not stop"),
    ("il controller non parte", "the controller does not start"),
    ("formato di immagine non riconosciuto", "unknown image format"),
    ("immagine non valida", "invalid image"),
    ("PNG non valido", "invalid PNG"),
    ("JPEG non valido", "invalid JPEG"),
    ("GIF non valida", "invalid GIF"),
    ("il file scaricato non e' un programma valido", "the downloaded file is not a valid program"),
    ("file ELF non valido", "invalid ELF file"),
    ("il controller dei dischi non risponde", "the disk controller does not respond"),
    ("registri non trovati", "registers not found"),
    ("il controller non accetta le code", "the controller does not accept the queues"),
    ("nessun disco", "no disk"),
    ("il controller non e' pronto", "the controller is not ready"),
    ("il controller rifiuta la presentazione", "the controller refuses the handshake"),
    ("memoria oltre i 4 GB", "memory above 4 GB"),
    ("servono nome utente e password", "user name and password needed"),
    ("risposta del computer non valida", "invalid answer from the computer"),
    ("accesso negato", "access denied"),
    ("nome utente o password sbagliati", "wrong user name or password"),
    ("questo utente non puo' entrare in quel computer", "this user cannot sign in to that computer"),
    ("cartella condivisa non trovata", "shared folder not found"),
    ("il file e' in uso da un altro programma", "the file is in use by another program"),
    ("spazio esaurito", "out of space"),
    ("la stampante non accetta questo tipo di documento", "the printer does not accept this kind of document"),
    ("scrivi il nome o l'indirizzo della stampante", "type the name or address of the printer"),
    ("a questo indirizzo non c'e' una stampante", "there is no printer at this address"),
    ("a questo indirizzo non c'e' uno scanner", "there is no scanner at this address"),
    ("la stampante USB non e' collegata o e' spenta", "the USB printer is unplugged or off"),
    ("la stampante USB non risponde", "the USB printer does not answer"),
    ("la stampante USB sta gia' facendo un altro lavoro", "the USB printer is already doing another job"),
    ("la stampante e' senza carta", "the printer is out of paper"),
    ("la stampante segnala un problema: guarda le sue spie", "the printer reports a problem: check its lights"),
    ("lo scanner e' occupato: aspetta che finisca", "the scanner is busy: wait for it to finish"),
    ("lo scanner ha dato una risposta che non capisco", "the scanner gave an answer I do not understand"),
    ("lo scanner ha mandato un'immagine rovinata", "the scanner sent a damaged picture"),
    ("lo scanner non accetta queste scelte", "the scanner does not accept these choices"),
    ("lo scanner non ha mandato niente: riprova", "the scanner sent nothing: try again"),
    ("nel caricatore non ci sono fogli", "there are no sheets in the feeder"),
    ("scansione annullata", "scan cancelled"),
    ("la stampante ora e' occupata o non accetta lavori", "the printer is busy or not accepting jobs"),
    ("la stampante ha dato una risposta che non capisco", "the printer gave an answer I do not understand"),
    ("la stampante chiede un accesso: toglilo dalle sue impostazioni", "the printer asks for a sign-in: turn it off in its settings"),
    ("espressione incompleta", "incomplete expression"),
    ("la radice di un numero negativo non esiste", "a negative number has no square root"),
    ("l'esponente deve essere un numero intero fino a 9999", "the exponent must be a whole number up to 9999"),
    ("numero troppo grande", "number too large"),
    ("non si puo' dividere per zero", "cannot divide by zero"),
    ("nessun Universal OS su questo disco", "no Universal OS on this disk"),
    ("CD assente", "no CD"),
    ("sul disco manca il posto per lo strato dei programmi: serve reinstallare", "the disk has no room for the programs layer: a new installation is needed"),
    ("il disco non risponde", "the disk does not answer"),
    ("la cartella non e' vuota", "the folder is not empty"),
    ("il computer ha rifiutato la richiesta", "the computer refused the request"),
    ("firma del messaggio non valida", "invalid message signature"),
    ("il computer usa una versione di SMB non supportata", "the computer uses an unsupported SMB version"),
    ("elenco delle condivisioni non disponibile", "share list not available"),
    ("computer non trovato", "computer not found"),
    ("connessione caduta", "connection lost"),
    ("qui non si puo' creare o cambiare niente", "nothing can be created or changed here"),
    ("scrittura non riuscita", "write failed"),
    ("partizione troppo piccola", "partition too small"),
    ("non e' un volume UFS", "not a UFS volume"),
    ("inode non valido", "invalid inode"),
    ("troppi file", "too many files"),
    ("file troppo grande", "file too large"),
    ("non si puo' eliminare la radice", "the root cannot be deleted"),
    ("solo il proprietario puo' cambiare i permessi", "only the owner can change permissions"),
    ("solo l'amministratore puo' cambiare il proprietario", "only the administrator can change the owner"),
    ("transazione troppo grande per il test", "transaction too large for the test"),
    ("dati non montati", "data not mounted"),
    ("percorso inesistente", "the path does not exist"),
    ("non si puo' eliminare un disco", "a disk cannot be deleted"),
    ("troppi file con lo stesso nome", "too many files with the same name"),
    ("il cestino e' pieno", "the trash is full"),
    ("exFAT non ha permessi: sono disponibili solo in /sistema", "exFAT has no permissions: they are only available in /sistema"),
    ("versione troppo vecchia", "version too old"),
    ("funzioni rifiutate", "features refused"),
    ("coda assente", "queue missing"),
    ("il disco virtio non risponde", "the virtio disk does not respond"),
    ("errore del disco virtio", "virtio disk error"),
    ("solo indirizzi http:// e https://", "only http:// and https:// addresses"),
    ("porta non valida", "invalid port"),
    ("indirizzo vuoto", "empty address"),
    ("certificato del sito scaduto: non mi fido. Controlla anche che data e ora del computer siano giuste", "the site's certificate has expired: I do not trust it. Also check that the computer's date and time are right"),
    ("certificato del sito non ancora valido. Controlla che data e ora del computer siano giuste", "the site's certificate is not valid yet. Check that the computer's date and time are right"),
    ("certificato del sito firmato da un'autorita' sconosciuta: potrebbe non essere il sito vero", "the site's certificate is signed by an unknown authority: this may not be the real site"),
    ("il certificato appartiene a un altro sito: potrebbe non essere il sito vero", "the certificate belongs to another site: this may not be the real site"),
    ("certificato del sito revocato", "the site's certificate was revoked"),
    ("il server usa solo una sicurezza troppo vecchia", "the server only offers security that is too old"),
    ("nome del sito non valido", "invalid site name"),
    ("il server ha chiuso la connessione", "the server closed the connection"),
    ("redirect non valido", "invalid redirect"),
    ("troppi redirect", "too many redirects"),
    ("risposta del server non valida", "invalid answer from the server"),
    ("nessun contenuto", "no content"),
    ("richiesta non valida", "invalid request"),
    ("pagina non trovata", "page not found"),
    ("troppe richieste", "too many requests"),
    ("errore del server", "server error"),
    ("saluta dallo spazio utente", "says hello from user space"),
    ("conta fino a 5, uno al secondo", "counts to 5, one per second"),
    ("calcola numeri primi senza mai fermarsi", "computes prime numbers without ever stopping"),
    ("prova a leggere la memoria del kernel", "tries to read kernel memory"),
    ("in esecuzione", "running"),
    ("in attesa", "waiting"),
    ("dorme", "sleeping"),
    ("pronto", "ready"),
    ("terminato", "ended"),
    ("fermato", "stopped"),
];
