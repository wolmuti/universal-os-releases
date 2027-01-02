//! «Riporta il sistema come nuovo»: via i programmi installati e le loro impostazioni, restano gli utenti
//! e tutto cio' che sta in Dati. La pulizia si fa al riavvio, prima che qualcosa legga il disco del sistema:
//! qui si lascia solo un segno (/config/come-nuovo).

use crate::ufs::ROOT_CRED;
use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const FLAG: &str = "/config/come-nuovo";
/// Le scelte che tornano come il primo giorno (inizio del nome del file in /config).
const GONE: [&str; 16] = ["impostazioni", "sveglie", "meteo", "permessi", "muro.txt", "lontano.txt", "vpn.conf", "condivisioni.txt", "stampanti.txt", "bluetooth.txt", "feedback.txt", "backup", "copia-computer.txt", "indirizzo-aggiornamenti.txt", "negozio-auto.txt", "ia.txt"];
/// Del file delle impostazioni restano solo queste righe: lingua, tastiera e fuso servono per capirsi.
const KEPT: [&str; 3] = ["lingua=", "tastiera=", "fuso="];

/// Si puo' fare solo sul sistema installato.
pub fn possible() -> bool {
    vfs::with(|v| v.installed && v.system.is_some())
}

/// Lascia il segno: la pulizia avviene al prossimo avvio.
pub fn ask() -> Result<(), &'static str> {
    if !possible() {
        return Err("sistema non installato");
    }
    if !crate::utenti::current().admin {
        return Err("serve un amministratore");
    }
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(FLAG, ROOT_CRED, b"1\n"))
}

/// C'e' una pulizia da fare a questo avvio?
pub fn pending() -> bool {
    vfs::with(|v| v.system.as_mut().is_some_and(|fs| fs.read(FLAG, ROOT_CRED).is_ok()))
}

/// All'avvio, subito dopo aver montato i dischi. Restituisce la riga da mostrare, se ha fatto qualcosa.
pub fn at_boot() -> Option<String> {
    vfs::with(|v| {
        let fs = v.system.as_mut()?;
        fs.read(FLAG, ROOT_CRED).ok()?;
        let mut errors = 0;
        // I programmi dello Store, i componenti Linux, Windows, Mac e Android e le cartelle personali dei programmi:
        // un pezzo alla volta, cosi' nessun passo e' troppo grande.
        for (d, _) in fs.list("/linux/f", ROOT_CRED).unwrap_or_default() {
            errors += fs.remove(&format!("/linux/f/{}", d.name), ROOT_CRED).is_err() as u32;
        }
        if fs.list("/linux", ROOT_CRED).is_ok() {
            errors += fs.remove("/linux", ROOT_CRED).is_err() as u32;
        }
        let names: Vec<String> = fs.list("/config", ROOT_CRED).unwrap_or_default().into_iter().map(|e| e.0.name).collect();
        for n in names.iter().filter(|n| GONE.iter().any(|g| n.starts_with(g))) {
            let path = format!("/config/{n}");
            // Dei file delle impostazioni (uno per utente) restano lingua, tastiera e fuso.
            let kept: String = if n.starts_with("impostazioni") {
                let old = fs.read(&path, ROOT_CRED).unwrap_or_default();
                String::from_utf8_lossy(&old).lines().filter(|l| KEPT.iter().any(|k| l.starts_with(k))).map(|l| format!("{l}\n")).collect()
            } else {
                String::new()
            };
            errors += if kept.is_empty() { fs.remove(&path, ROOT_CRED).is_err() } else { fs.write(&path, ROOT_CRED, kept.as_bytes()).is_err() } as u32;
        }
        let _ = fs.remove(FLAG, ROOT_CRED);
        crate::serial_log(format_args!("[nuovo] sistema riportato come nuovo, errori: {errors}"));
        Some(if errors == 0 {
            String::from(crate::lingua::t("Sistema riportato come nuovo: programmi e impostazioni tolti, documenti e utenti al loro posto.", "System reset as new: programs and settings removed, documents and users in place."))
        } else {
            String::from(crate::lingua::t("Sistema riportato come nuovo, ma qualche file non si è potuto togliere.", "System reset as new, but some files could not be removed."))
        })
    })
}
