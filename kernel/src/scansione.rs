//! Scanner in rete e USB: parlano eSCL (AirScan), HTTP con dentro un po' di XML, senza driver.

use crate::lingua::{err, t};
use crate::usb::carta;
use crate::{http, net, pic, tf, vfs};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Default, PartialEq)]
pub struct Scanner {
    /// "usb-04b8-1234" o l'indirizzo in rete.
    pub at: String,
    pub name: String,
    /// Il vetro e il caricatore: larghezza e altezza massime in trecentesimi di pollice.
    pub glass: Option<(u32, u32)>,
    pub feeder: Option<(u32, u32)>,
    pub dpi: Vec<u32>,
    pub color: bool,
    pub gray: bool,
}

#[derive(Clone)]
pub struct Wish {
    pub from: Scanner,
    pub feeder: bool,
    pub color: bool,
    pub dpi: u32,
    pub pdf: bool,
    /// I fogli gia' presi: questi si aggiungono allo stesso documento.
    pub before: Vec<Sheet>,
    /// Il documento da allungare, se c'e' gia'.
    pub file: Option<String>,
}

/// Un foglio: il JPEG e le sue misure in punti.
pub type Sheet = (Vec<u8>, usize, usize);

pub struct Done {
    pub sheets: Vec<Sheet>,
    pub files: Vec<String>,
}

pub static STOP: AtomicBool = AtomicBool::new(false);
const E_STOP: &str = "scansione annullata";

/// Il testo dentro il primo `<...:name>` da `s`.
fn inside<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    all(s, name).into_iter().next()
}

/// Il contenuto di tutti gli elementi `name`, senza guardare il prefisso.
fn all<'a>(s: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let Some(e) = rest.find('>') else { break };
        let tag = &rest[..e];
        let word = tag.split([' ', '\t', '\n', '\r', '/']).next().unwrap_or("");
        if word.rsplit(':').next() == Some(name) && !word.is_empty() && !tag.ends_with('/') {
            let body = &rest[e + 1..];
            let Some(z) = body.find(&format!("</{word}")) else { break };
            out.push(body[..z].trim());
            rest = &body[z..];
        }
    }
    out
}

fn look(at: &str) -> Result<Scanner, String> {
    let r = http::get(&format!("http://{at}/eSCL/ScannerCapabilities"), &mut |_| {})?;
    let x = String::from_utf8_lossy(&r.body).into_owned();
    if r.status != 200 || !x.contains("ScannerCapabilities") {
        return Err("a questo indirizzo non c'e' uno scanner".into());
    }
    let size = |part: Option<&str>| {
        let p = part?;
        let n = |k: &str| inside(p, k).and_then(|v| v.parse::<u32>().ok());
        Some((n("MaxWidth").unwrap_or(2550), n("MaxHeight").unwrap_or(3508)))
    };
    let modes = all(&x, "ColorMode");
    let mut dpi: Vec<u32> = all(&x, "XResolution").iter().filter_map(|v| v.parse().ok()).collect();
    if dpi.is_empty() {
        // Al posto dell'elenco c'e' un intervallo.
        dpi.extend([75, 150, 300, 600].iter().filter(|d| inside(&x, "Max").and_then(|m| m.parse::<u32>().ok()).is_none_or(|m| **d <= m)));
    }
    dpi.sort_unstable();
    dpi.dedup();
    let s = Scanner {
        at: at.into(),
        name: inside(&x, "MakeAndModel").unwrap_or(at).replace("&amp;", "&"),
        glass: size(inside(&x, "PlatenInputCaps")),
        feeder: size(inside(&x, "AdfSimplexInputCaps")),
        color: modes.iter().any(|m| *m == "RGB24"),
        gray: modes.iter().any(|m| *m == "Grayscale8"),
        dpi,
    };
    if s.glass.is_none() && s.feeder.is_none() { Err("lo scanner ha dato una risposta che non capisco".into()) } else { Ok(s) }
}

/// Gli scanner attaccati al computer e, se si chiede, quelli della rete di casa.
pub fn find(wide: bool) -> Vec<Scanner> {
    let mut l: Vec<Scanner> = carta::list().iter().filter(|p| !p.http.is_empty()).filter_map(|p| look(&carta::address(p)).ok()).collect();
    if wide {
        for ip in net::neighbours(900).unwrap_or_default() {
            crate::gui::poll();
            // Quasi tutti rispondono alla porta delle pagine, qualcuno a quella delle stampe.
            for port in [80, 8080, 631] {
                if net::port_open(ip, port) {
                    if let Ok(s) = look(&if port == 80 { ip.to_string() } else { format!("{ip}:{port}") }) {
                        l.push(s);
                        break;
                    }
                }
            }
        }
    }
    l
}

fn order(w: &Wish) -> String {
    let (wd, h) = if w.feeder { w.from.feeder } else { w.from.glass }.unwrap_or((2480, 3508));
    // Un foglio A4, se ci sta.
    let (wd, h) = (wd.min(2480), h.min(3508));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<scan:ScanSettings xmlns:pwg=\"http://www.pwg.org/schemas/2010/12/sm\" xmlns:scan=\"http://schemas.hp.com/imaging/escl/2011/05/03\"><pwg:Version>2.0</pwg:Version><scan:Intent>Document</scan:Intent><pwg:ScanRegions pwg:MustHonor=\"true\"><pwg:ScanRegion><pwg:Height>{h}</pwg:Height><pwg:ContentRegionUnits>escl:ThreeHundredthsOfInches</pwg:ContentRegionUnits><pwg:Width>{wd}</pwg:Width><pwg:XOffset>0</pwg:XOffset><pwg:YOffset>0</pwg:YOffset></pwg:ScanRegion></pwg:ScanRegions><pwg:InputSource>{}</pwg:InputSource><scan:ColorMode>{}</scan:ColorMode><scan:XResolution>{d}</scan:XResolution><scan:YResolution>{d}</scan:YResolution><pwg:DocumentFormat>image/jpeg</pwg:DocumentFormat><scan:DocumentFormatExt>image/jpeg</scan:DocumentFormatExt></scan:ScanSettings>",
        if w.feeder { "Feeder" } else { "Platen" }, if w.color { "RGB24" } else { "Grayscale8" }, d = w.dpi
    )
}

fn pause(ms: u64) {
    let end = crate::interrupts::uptime_ms() + ms;
    while crate::interrupts::uptime_ms() < end {
        net::poll();
        crate::gui::poll();
        crate::process::relax();
    }
}

/// Prende i fogli e li salva; `told` riceve il numero del foglio e i byte arrivati.
pub fn scan(w: Wish, told: &mut dyn FnMut(usize, usize)) -> Result<Done, String> {
    STOP.store(false, Ordering::Release);
    let base = format!("http://{}", w.from.at);
    let r = http::post(&format!("{base}/eSCL/ScanJobs"), "text/xml", order(&w).as_bytes())?;
    match r.status {
        201 => {}
        409 => return Err(if w.feeder { "nel caricatore non ci sono fogli" } else { "lo scanner non accetta queste scelte" }.into()),
        503 => return Err("lo scanner e' occupato: aspetta che finisca".into()),
        s => return Err(tf!("lo scanner ha risposto {}", "the scanner answered {}", s)),
    }
    // Conta solo il percorso: il nome del computer dentro la risposta puo' non valere da qui.
    let job = r.header("location").and_then(|l| l.find("/eSCL/").map(|i| l[i..].trim_end_matches('/').to_string())).ok_or("lo scanner ha dato una risposta che non capisco")?;
    let mut sheets = w.before.clone();
    let first = sheets.len();
    let end = |r: Result<Done, String>| {
        let _ = http::slow(&format!("{base}{job}"), "DELETE", &mut |_| {});
        r
    };
    let mut tries = 0;
    loop {
        if STOP.load(Ordering::Acquire) {
            return end(Err(E_STOP.into()));
        }
        let n = sheets.len() + 1;
        told(n, 0);
        let r = match http::slow(&format!("{base}{job}/NextDocument"), "GET", &mut |b| told(n, b)) {
            Ok(r) => r,
            Err(e) => return end(Err(e)),
        };
        match r.status {
            200 => {
                let p = match pic::size(&r.body) {
                    Some(p) => p,
                    None => return end(Err("lo scanner ha mandato un'immagine rovinata".into())),
                };
                sheets.push((r.body, p.0, p.1));
                if !w.feeder {
                    break;
                }
            }
            // Si sta ancora scaldando.
            503 if tries < 60 => {
                tries += 1;
                pause(1000);
            }
            _ => break,
        }
    }
    if sheets.len() == first {
        return end(Err(if w.feeder { "nel caricatore non ci sono fogli" } else { "lo scanner non ha mandato niente: riprova" }.into()));
    }
    let r = save(&w, &sheets, first).map(|files| Done { sheets, files });
    end(r)
}

pub fn folder() -> String {
    format!("/dati/{}/{}", t("Documenti", "Documenti"), t("Scansioni", "Scans"))
}

fn save(w: &Wish, sheets: &[Sheet], first: usize) -> Result<Vec<String>, String> {
    let dir = folder();
    let d = crate::time::now_local();
    let stem = format!("{} {}-{:02}-{:02} {:02}.{:02}.{:02}", t("Scansione", "Scan"), d.year, d.month, d.day, d.hour, d.minute, d.second);
    let mut out = Vec::new();
    vfs::with(|v| {
        for p in ["/dati/Documenti", dir.as_str()] {
            if v.list(p).is_err() {
                v.mkdir(p)?;
            }
        }
        if w.pdf {
            let p = w.file.clone().unwrap_or_else(|| format!("{dir}/{stem}.pdf"));
            v.write(&p, &crate::stampa::pdf_sheets(sheets, w.dpi as usize))?;
            out.push(p);
        } else {
            for (i, s) in sheets.iter().enumerate().skip(first) {
                let p = if sheets.len() - first == 1 { format!("{dir}/{stem}.jpg") } else { format!("{dir}/{stem} ({}).jpg", i + 1) };
                v.write(&p, &s.0)?;
                out.push(p);
            }
        }
        Ok(())
    })
    .map_err(|e: &str| err(e))?;
    Ok(out)
}
