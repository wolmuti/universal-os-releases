//! Stampa in rete: parla IPP, il protocollo che le stampanti di oggi capiscono senza driver
//! (AirPrint, IPP Everywhere, Mopria). Testi e immagini diventano PDF; se la stampante non lo
//! legge si mandano i puntini gia' pronti (PWG Raster o URF).

use crate::gui::human;
use crate::lingua::{err, t};
use crate::usb::carta;
use crate::{gfx, http, net, pic, tf, ufs, vfs};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

pub enum What {
    File(String),
    /// Nome e testo.
    Text(String, String),
    /// Un PDF preparato da un programma: nome, contenuto e stampante.
    Sheets(String, Vec<u8>, usize),
}

#[derive(Clone, PartialEq)]
pub struct Printer {
    /// Indirizzo e percorso: "192.168.1.20/ipp/print".
    pub at: String,
    pub name: String,
}

/// Cio' che la stampante sa fare.
#[derive(Default)]
struct Able {
    name: String,
    formats: Vec<String>,
    raster: Vec<String>,
    urf: Vec<String>,
    dpi: Vec<u32>,
    /// Motivi per cui non stampa ("media-empty-error").
    reasons: Vec<String>,
}

/// La prima e' quella predefinita.
static LIST: Mutex<Option<Vec<Printer>>> = Mutex::new(None);
const FILE: &str = "/config/stampanti.txt";
const PORT: u16 = 631;

pub fn printers() -> Vec<Printer> {
    if let Some(l) = LIST.lock().as_ref() {
        return l.clone();
    }
    let raw = vfs::with(|v| v.system.as_ref().and_then(|s| s.read(FILE, ufs::ROOT_CRED).ok())).unwrap_or_default();
    let l: Vec<Printer> = String::from_utf8_lossy(&raw).lines().filter_map(|l| l.split_once('|')).map(|(a, n)| Printer { at: a.into(), name: n.into() }).collect();
    *LIST.lock() = Some(l.clone());
    l
}

fn keep(l: Vec<Printer>) -> Result<(), &'static str> {
    let s: String = l.iter().map(|p| format!("{}|{}\n", p.at, p.name.replace(['|', '\n'], " "))).collect();
    *LIST.lock() = Some(l);
    vfs::with(|v| v.system.as_mut().ok_or("sistema non montato")?.write(FILE, ufs::ROOT_CRED, s.as_bytes()))
}

pub fn remove(i: usize) -> Result<(), &'static str> {
    let mut l = printers();
    if i < l.len() {
        l.remove(i);
    }
    keep(l)
}

/// Quella scelta passa in cima.
pub fn prefer(i: usize) -> Result<(), &'static str> {
    let mut l = printers();
    if i < l.len() {
        let p = l.remove(i);
        l.insert(0, p);
    }
    keep(l)
}

/// Si puo' stampare questo file?
pub fn prints(name: &str) -> bool {
    let e = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    pic::is_image(name) || matches!(e.as_str(), "pdf" | "txt" | "md" | "csv" | "log" | "ini" | "json" | "xml" | "sh" | "c" | "h" | "py" | "rs")
}

// ---------------- IPP ----------------

const E_BUSY: &str = "la stampante ora e' occupata o non accetta lavori";
const E_ANSWER: &str = "la stampante ha dato una risposta che non capisco";

fn attribute(o: &mut Vec<u8>, tag: u8, name: &str, value: &[u8]) {
    o.push(tag);
    o.extend_from_slice(&(name.len() as u16).to_be_bytes());
    o.extend_from_slice(name.as_bytes());
    o.extend_from_slice(&(value.len() as u16).to_be_bytes());
    o.extend_from_slice(value);
}

fn uri(at: &str) -> String {
    let (host, path) = at.split_once('/').unwrap_or((at, ""));
    let host = if host.contains(':') { host.to_string() } else { format!("{host}:{PORT}") };
    format!("{host}/{path}")
}

/// Collegata al cavo USB e senza rete propria: riceve il documento e basta.
fn plain(at: &str) -> Option<&str> {
    at.strip_suffix("/raw").filter(|h| h.starts_with("usb-"))
}

/// I linguaggi che una stampante all'antica dichiara: "MFG:HP;CMD:PCL,PDF;…".
fn spoken(says: &str) -> Vec<String> {
    let l = says.split(';').filter_map(|p| p.trim().split_once(':')).find(|p| matches!(p.0.to_ascii_uppercase().as_str(), "CMD" | "COMMAND SET")).map_or("", |p| p.1).to_ascii_uppercase();
    let l: Vec<&str> = l.split(',').map(|s| s.trim()).collect();
    let mut o = Vec::new();
    for (word, kind) in [("PDF", "application/pdf"), ("PWG", "image/pwg-raster"), ("URF", "image/urf"), ("PCL", PCL)] {
        // "PCLXL" e "PCLM" sono altri linguaggi: vale solo chi dice PCL, PCL3, PCL5…
        if l.iter().any(|s| s.starts_with(word) && !s.starts_with("PCLX") && !s.starts_with("PCLM")) {
            o.push(kind.into());
        }
    }
    o
}

fn request(at: &str, op: u16) -> Vec<u8> {
    let mut o = vec![1, 1];
    o.extend_from_slice(&op.to_be_bytes());
    o.extend_from_slice(&1u32.to_be_bytes());
    o.push(1);
    attribute(&mut o, 0x47, "attributes-charset", b"utf-8");
    attribute(&mut o, 0x48, "attributes-natural-language", t("it", "en").as_bytes());
    attribute(&mut o, 0x45, "printer-uri", (if at.starts_with("usb-") { String::from("ipp://localhost/ipp/print") } else { format!("ipp://{}", uri(at)) }).as_bytes());
    attribute(&mut o, 0x42, "requesting-user-name", b"universal-os");
    o
}

/// Le risposte: nome dell'attributo, tipo e valore.
type Attr = (String, u8, Vec<u8>);

fn ask(at: &str, body: &[u8]) -> Result<Vec<Attr>, String> {
    let r = http::post(&format!("http://{}", uri(at)), "application/ipp", body)?;
    if r.status != 200 {
        return Err(tf!("la stampante ha risposto {}", "the printer answered {}", r.status));
    }
    let b = &r.body;
    if b.len() < 8 {
        return Err(E_ANSWER.into());
    }
    let word = |o: usize| b.get(o..o + 2).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize);
    let status = word(2).unwrap_or(0xFFFF);
    let mut l: Vec<Attr> = Vec::new();
    let mut o = 8;
    let mut name = String::new();
    while let Some(&tag) = b.get(o) {
        o += 1;
        if tag == 3 {
            break;
        }
        if tag < 0x10 {
            continue;
        }
        let n = word(o).ok_or(E_ANSWER)?;
        let s = b.get(o + 2..o + 2 + n).ok_or(E_ANSWER)?;
        // Nome vuoto: un altro valore dello stesso attributo.
        if n > 0 {
            name = String::from_utf8_lossy(s).into_owned();
        }
        o += 2 + n;
        let n = word(o).ok_or(E_ANSWER)?;
        l.push((name.clone(), tag, b.get(o + 2..o + 2 + n).ok_or(E_ANSWER)?.to_vec()));
        o += 2 + n;
    }
    match status {
        0..0x100 => Ok(l),
        0x0403 | 0x0401 | 0x0402 => Err("la stampante chiede un accesso: toglilo dalle sue impostazioni".into()),
        0x0406 => Err("a questo indirizzo non c'e' una stampante".into()),
        0x040A => Err("la stampante non accetta questo tipo di documento".into()),
        0x0506 | 0x0507 => Err(E_BUSY.into()),
        s => Err(tf!("la stampante ha rifiutato il lavoro (errore {:04x})", "the printer refused the job (error {:04x})", s)),
    }
}

fn abilities(at: &str) -> Result<Able, String> {
    if let Some(h) = plain(at) {
        let p = carta::find(h)?;
        return Ok(Able { name: p.name.clone(), formats: spoken(&p.says), dpi: vec![300], ..Default::default() });
    }
    let mut o = request(at, 0x000B);
    let want = ["printer-make-and-model", "printer-info", "printer-name", "document-format-supported", "pwg-raster-document-type-supported", "pwg-raster-document-resolution-supported", "urf-supported", "printer-state-reasons"];
    for (i, w) in want.iter().enumerate() {
        attribute(&mut o, 0x44, if i == 0 { "requested-attributes" } else { "" }, w.as_bytes());
    }
    o.push(3);
    let l = ask(at, &o)?;
    let all = |n: &str| l.iter().filter(|a| a.0 == n).map(|a| String::from_utf8_lossy(&a.2).into_owned()).collect::<Vec<_>>();
    let mut a = Able { formats: all(want[3]), raster: all(want[4]), urf: all(want[6]), reasons: all(want[7]), ..Default::default() };
    a.name = [want[1], want[0], want[2]].iter().flat_map(|n| all(n)).find(|s| !s.trim().is_empty()).unwrap_or_else(|| at.split('/').next().unwrap_or("").into());
    for (_, _, v) in l.iter().filter(|x| x.0 == want[5] && x.2.len() == 9 && x.2[8] == 3) {
        a.dpi.push(u32::from_be_bytes([v[0], v[1], v[2], v[3]]));
    }
    Ok(a)
}

/// Aggiunge la stampante che risponde a quell'indirizzo.
pub fn add(host: &str) -> Result<String, String> {
    let host = host.trim().trim_start_matches("ipp://").trim_start_matches("http://").trim_end_matches('/');
    if host.is_empty() {
        return Err("scrivi il nome o l'indirizzo della stampante".into());
    }
    let tries: Vec<String> = if host.contains('/') { vec![host.into()] } else { ["ipp/print", "ipp/printer", "ipp", ""].iter().map(|p| format!("{host}/{p}")).collect() };
    let mut why = String::new();
    for at in tries {
        match abilities(&at) {
            Ok(a) => {
                let mut l = printers();
                l.retain(|p| p.at != at);
                l.push(Printer { at, name: a.name.clone() });
                keep(l).map_err(String::from)?;
                return Ok(a.name);
            }
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// Una stampante appena attaccata al cavo USB: si aggiunge da sola. Restituisce il nome se e' nuova.
pub fn plugged(p: &carta::Paper) -> Result<Option<String>, String> {
    let at = carta::address(p);
    if printers().iter().any(|x| x.at.split('/').next() == Some(&at)) {
        return Ok(None);
    }
    if p.http.is_empty() {
        if spoken(&p.says).is_empty() {
            return Err(tf!("{}: questa stampante USB parla solo con il suo driver e non la so usare.", "{}: this USB printer only talks to its own driver and I cannot use it.", p.name));
        }
        return add(&format!("{at}/raw")).map(Some);
    }
    add(&at).map(Some)
}

/// Cerca le stampanti attaccate al computer e nella rete di casa.
pub fn search() -> Result<String, String> {
    let mut names = Vec::new();
    for p in carta::list() {
        names.extend(plugged(&p).ok().flatten());
    }
    let ips = match net::neighbours(900) {
        Err(e) if names.is_empty() => return Err(e.into()),
        l => l.unwrap_or_default(),
    };
    for ip in ips {
        crate::gui::poll();
        if net::port_open(ip, PORT) {
            if let Ok(n) = add(&ip.to_string()) {
                names.push(n);
            }
        }
    }
    if names.is_empty() {
        return Err(t("Nessuna stampante trovata: controlla che sia accesa e nella stessa rete, oppure scrivi il suo indirizzo.", "No printer found: check that it is on and in the same network, or type its address.").into());
    }
    Ok(tf!("Trovate: {}", "Found: {}", names.join(", ")))
}

/// Un programma ha finito un documento e lo consegna: "numero<tab>file<tab>titolo". Il file sta in /tmp,
/// ha il nome che gli da' lo strato Windows, e qui si toglie.
pub fn told(s: &str) -> Result<(), i32> {
    let mut c = s.trim_end().splitn(3, '\t');
    let (i, p, title) = (c.next().and_then(|n| n.parse().ok()), c.next().unwrap_or(""), c.next().unwrap_or(""));
    let (Some(i), Some(name)) = (i, p.strip_prefix("/tmp/").filter(|n| n.starts_with("osu-stampa-") && !n.contains('/'))) else { return Err(crate::errno::EINVAL) };
    let (dir, node) = (crate::fs::lookup("/tmp").ok_or(crate::errno::ENOENT)?, crate::fs::lookup(p).ok_or(crate::errno::ENOENT)?);
    let data = node.bytes()?;
    let _ = dir.remove(name, false);
    if !data.starts_with(b"%PDF") {
        return Err(crate::errno::EINVAL);
    }
    crate::servizi::push(crate::servizi::Job::Print(What::Sheets(title.into(), data, i)));
    Ok(())
}

/// Manda in stampa e racconta com'e' andata.
pub fn print(w: What) -> Result<String, String> {
    let which = if let What::Sheets(_, _, i) = &w { *i } else { 0 };
    let p = printers().into_iter().nth(which).ok_or_else(|| String::from(t("Prima aggiungi una stampante: Pannello di controllo, Stampanti.", "Add a printer first: Control panel, Printers.")))?;
    let a = abilities(&p.at).map_err(|e| tf!("{}: {}", "{}: {}", p.name, err(&e)))?;
    let (name, kind, data) = prepare(w, &a)?;
    if let Some(h) = plain(&p.at) {
        let mut l = carta::Line::raw(h)?;
        if let Some(e) = l.trouble() {
            return Err(tf!("{}: {}", "{}: {}", p.name, err(e)));
        }
        l.send(&data).map_err(|e| tf!("{}: {}", "{}: {}", p.name, err(&e)))?;
        crate::serial_log(format_args!("[stampa] {} ({kind}, {}) a {}", name, human(data.len() as u64), p.at));
        return Ok(tf!("'{}' inviato a {}.", "'{}' sent to {}.", name, p.name));
    }
    let mut o = request(&p.at, 0x0002);
    let short: String = name.chars().take(60).collect();
    attribute(&mut o, 0x42, "job-name", short.as_bytes());
    attribute(&mut o, 0x49, "document-format", kind.as_bytes());
    o.push(3);
    o.extend_from_slice(&data);
    // Se sta ancora finendo il lavoro di prima si aspetta un po', con il desktop vivo.
    let mut tries = 0;
    loop {
        match ask(&p.at, &o) {
            Ok(_) => break,
            Err(e) if e == E_BUSY && tries < 12 => tries += 1,
            Err(e) => return Err(tf!("{}: {}", "{}: {}", p.name, err(&e))),
        }
        let until = crate::interrupts::uptime_ms() + 5000;
        while crate::interrupts::uptime_ms() < until {
            net::poll();
            crate::gui::poll();
            crate::process::relax();
        }
    }
    crate::serial_log(format_args!("[stampa] {} ({kind}, {}) a {}", name, human(data.len() as u64), p.at));
    let paper = a.reasons.iter().any(|r| r.starts_with("media-empty") || r.starts_with("media-needed"));
    Ok(if paper { tf!("'{}' è in coda, ma {} è senza carta.", "'{}' is queued, but {} is out of paper.", name, p.name) } else { tf!("'{}' inviato a {}.", "'{}' sent to {}.", name, p.name) })
}

fn prepare(w: What, a: &Able) -> Result<(String, &'static str, Vec<u8>), String> {
    let can = |f: &str| a.formats.iter().any(|x| x.eq_ignore_ascii_case(f));
    let (name, data) = match w {
        What::Text(n, s) => (n, s.into_bytes()),
        What::Sheets(n, d, _) => (n, d),
        What::File(p) => (p.rsplit('/').next().unwrap_or("").into(), vfs::with(|v| v.read(&p)).map_err(|e| err(e))?),
    };
    const PDF: &str = "application/pdf";
    if data.starts_with(b"%PDF") {
        let form = [Form::Pwg, Form::Urf, Form::Pcl].into_iter().find(|f| can(f.kind()));
        if let (false, Some(form), Some(l)) = (can(PDF), form, sheets(&data)) {
            return Ok((name, form.kind(), raster_sheets(&l, a, form)?));
        }
        return if can(PDF) { Ok((name, PDF, data)) } else { Err(t("Questa stampante non legge i PDF: apri il documento e salvalo come immagine.", "This printer cannot read PDF: open the document and save it as an image.").into()) };
    }
    let raster = [Form::Pwg, Form::Urf, Form::Pcl].into_iter().find(|f| can(f.kind()));
    let refuse = || String::from(t("Questa stampante non accetta nessuno dei formati che so preparare.", "This printer accepts none of the formats I can prepare."));
    if pic::is_image(&name) {
        if can(PDF) {
            return Ok((name, PDF, pdf_image(&data)?));
        }
        let Some(form) = raster else {
            // Le stampanti fotografiche piu' vecchie: solo JPEG.
            return if can("image/jpeg") && data.starts_with(&[0xFF, 0xD8]) { Ok((name, "image/jpeg", data)) } else { Err(refuse()) };
        };
        return Ok((name, form.kind(), raster_image(&data, a, form)?));
    }
    if data.iter().take(4096).any(|&b| b == 0) {
        return Err(t("Questo tipo di file non si stampa da qui: aprilo con il suo programma e salvalo in PDF.", "This kind of file cannot be printed from here: open it with its program and save it as PDF.").into());
    }
    let text = String::from_utf8_lossy(&data).into_owned();
    if can(PDF) {
        return Ok((name.clone(), PDF, pdf_text(&name, &text)));
    }
    let form = raster.ok_or_else(refuse)?;
    Ok((name, form.kind(), raster_text(&text, a, form)))
}

/// Righe di al massimo `cols` lettere, divise in pagine.
fn pages(text: &str, cols: usize, rows: usize) -> Vec<Vec<String>> {
    let mut l: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut rest: Vec<char> = line.chars().filter(|c| *c != '\u{feff}').flat_map(|c| if c == '\t' { vec![' '; 4] } else { vec![c] }).collect();
        while rest.len() > cols {
            let cut = rest[..=cols].iter().rposition(|c| *c == ' ').filter(|&k| k > 0).unwrap_or(cols);
            let tail = rest.split_off(cut);
            l.push(rest.into_iter().collect());
            rest = tail.into_iter().skip_while(|c| *c == ' ').collect();
        }
        l.push(rest.into_iter().collect());
    }
    if l.is_empty() {
        l.push(String::new());
    }
    l.chunks(rows).map(|c| c.to_vec()).collect()
}

// ---------------- PDF ----------------

struct Pdf {
    out: Vec<u8>,
    at: Vec<usize>,
}

impl Pdf {
    fn new() -> Pdf {
        Pdf { out: b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec(), at: Vec::new() }
    }
    /// L'oggetto successivo: il primo e' il numero 1.
    fn object(&mut self, s: &str) {
        self.at.push(self.out.len());
        let n = self.at.len();
        self.out.extend_from_slice(format!("{n} 0 obj\n{s}\nendobj\n").as_bytes());
    }
    fn stream(&mut self, dict: &str, d: &[u8]) {
        self.at.push(self.out.len());
        let n = self.at.len();
        self.out.extend_from_slice(format!("{n} 0 obj\n<< {dict} /Length {} >>\nstream\n", d.len()).as_bytes());
        self.out.extend_from_slice(d);
        self.out.extend_from_slice(b"\nendstream\nendobj\n");
    }
    /// L'oggetto 1 e' il catalogo.
    fn end(mut self) -> Vec<u8> {
        let xref = self.out.len();
        let mut s = format!("xref\n0 {}\n0000000000 65535 f \n", self.at.len() + 1);
        for a in &self.at {
            s += &format!("{a:010} 00000 n \n");
        }
        s += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", self.at.len() + 1);
        self.out.extend_from_slice(s.as_bytes());
        self.out
    }
}

/// Testo tra parentesi, con le lettere nella tabella di Windows.
fn quoted(s: &str, o: &mut Vec<u8>) {
    o.push(b'(');
    for c in s.chars() {
        let b = match c {
            '€' => 0x80,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            c if (32..127).contains(&(c as u32)) || (160..256).contains(&(c as u32)) => c as u32 as u8,
            _ => b'?',
        };
        if matches!(b, b'(' | b')' | b'\\') {
            o.push(b'\\');
        }
        o.push(b);
    }
    o.push(b')');
}

fn pdf_text(name: &str, text: &str) -> Vec<u8> {
    let l = pages(text, 82, 59);
    let mut p = Pdf::new();
    let kids: String = (0..l.len()).map(|i| format!("{} 0 R ", 5 + i * 2)).collect();
    p.object("<< /Type /Catalog /Pages 2 0 R >>");
    p.object(&format!("<< /Type /Pages /Count {} /Kids [ {kids}] >>", l.len()));
    p.object("<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>");
    p.object("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    for (i, page) in l.iter().enumerate() {
        p.object(&format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>", 6 + i * 2));
        let mut s = b"BT /F1 10 Tf 12.5 TL 51 786 Td\n".to_vec();
        for r in page {
            quoted(r, &mut s);
            s.extend_from_slice(b" Tj T*\n");
        }
        s.extend_from_slice(b"ET BT /F2 8 Tf 51 30 Td ");
        quoted(&format!("{name}   {} / {}", i + 1, l.len()), &mut s);
        s.extend_from_slice(b" Tj ET");
        p.stream("", &s);
    }
    p.end()
}

/// Lettere per punto di un JPEG: 1 grigio, 3 colore, 4 quadricromia.
fn jpeg_parts(d: &[u8]) -> Option<u8> {
    let mut o = 2;
    while o + 9 < d.len() {
        if d[o] != 0xFF {
            return None;
        }
        let m = d[o + 1];
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            return Some(d[o + 9]);
        }
        o += if m == 0xFF { 1 } else { 2 + u16::from_be_bytes([d[o + 2], d[o + 3]]) as usize };
    }
    None
}

fn pdf_image(d: &[u8]) -> Result<Vec<u8>, String> {
    let p = pic::decode(d).map_err(|e| err(e))?;
    let parts = if d.starts_with(&[0xFF, 0xD8]) { jpeg_parts(d).filter(|n| matches!(n, 1 | 3)) } else { None };
    let (w, h, dict, data);
    if let Some(n) = parts {
        (w, h) = (p.w, p.h);
        dict = format!("/ColorSpace /{} /Filter /DCTDecode", if n == 1 { "DeviceGray" } else { "DeviceRGB" });
        data = d.to_vec();
    } else {
        // Oltre 300 punti per pollice la carta non mostra di piu'.
        let k = (p.w.max(p.h) as u32).div_ceil(3508).max(1) as usize;
        (w, h) = ((p.w / k).max(1), (p.h / k).max(1));
        let rgb: Vec<u8> = p.scaled(w, h, 0xFF_FFFF).iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]).collect();
        dict = String::from("/ColorSpace /DeviceRGB /Filter /FlateDecode");
        data = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 4);
    }
    // Il foglio gira con l'immagine; margine di un centimetro.
    let (pw, ph) = if w > h { (842, 595) } else { (595, 842) };
    let (iw, ih) = fit(w, h, pw - 56, ph - 56);
    let s = format!("q {iw} 0 0 {ih} {} {} cm /I Do Q", (pw - iw) / 2, (ph - ih) / 2);
    let mut o = Pdf::new();
    o.object("<< /Type /Catalog /Pages 2 0 R >>");
    o.object("<< /Type /Pages /Count 1 /Kids [ 3 0 R ] >>");
    o.object(&format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /I 5 0 R >> >> /Contents 4 0 R >>"));
    o.stream("", s.as_bytes());
    o.stream(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /BitsPerComponent 8 {dict}"), &data);
    Ok(o.end())
}

/// Fogli scansionati (JPEG con larghezza e altezza in punti) in un PDF solo, a grandezza naturale.
pub fn pdf_sheets(l: &[(Vec<u8>, usize, usize)], dpi: usize) -> Vec<u8> {
    let mut o = Pdf::new();
    o.object("<< /Type /Catalog /Pages 2 0 R >>");
    let kids: String = (0..l.len()).map(|i| format!("{} 0 R ", 3 + i * 3)).collect();
    o.object(&format!("<< /Type /Pages /Count {} /Kids [ {kids}] >>", l.len()));
    for (i, (d, w, h)) in l.iter().enumerate() {
        let (n, pw, ph) = (3 + i * 3, w * 72 / dpi, h * 72 / dpi);
        o.object(&format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /I {} 0 R >> >> /Contents {} 0 R >>", n + 2, n + 1));
        o.stream("", format!("q {pw} 0 0 {ph} 0 0 cm /I Do Q").as_bytes());
        o.stream(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /BitsPerComponent 8 /ColorSpace /{} /Filter /DCTDecode", if jpeg_parts(d) == Some(1) { "DeviceGray" } else { "DeviceRGB" }), d);
    }
    o.end()
}

fn fit(w: usize, h: usize, pw: usize, ph: usize) -> (usize, usize) {
    if w * ph > h * pw { (pw, (h * pw / w).max(1)) } else { ((w * ph / h).max(1), ph) }
}

// ---------------- puntini ----------------

const PCL: &str = "application/vnd.hp-PCL";
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Pwg,
    Urf,
    /// Le laser degli anni passati: solo nero, 300 punti per pollice.
    Pcl,
}

impl Form {
    fn kind(self) -> &'static str {
        match self {
            Form::Pwg => "image/pwg-raster",
            Form::Urf => "image/urf",
            Form::Pcl => PCL,
        }
    }
}

/// Un documento PWG Raster, URF o PCL, scritto una riga di punti alla volta.
struct Raster {
    out: Vec<u8>,
    form: Form,
    /// PCL: quanto grigio resta da distribuire sui punti della riga dopo.
    rest: Vec<i32>,
    dpi: u32,
    w: usize,
    h: usize,
    /// Byte per punto: 1 grigio, 3 colore.
    n: usize,
    /// Riga in attesa: quelle uguali si contano.
    line: Vec<u8>,
    same: usize,
}

impl Raster {
    fn new(a: &Able, form: Form, color: bool, pages: u32) -> Raster {
        let urf = form == Form::Urf;
        let color = color && form != Form::Pcl && if urf { a.urf.iter().any(|u| u.eq_ignore_ascii_case("SRGB24")) } else { a.raster.iter().any(|u| u == "srgb_8") };
        // URF scrive le risoluzioni cosi': "RS300-600".
        let list: Vec<u32> = if urf { a.urf.iter().filter_map(|u| u.strip_prefix("RS")).flat_map(|s| s.split('-')).filter_map(|n| n.parse().ok()).collect() } else { a.dpi.clone() };
        let dpi = if list.is_empty() || list.contains(&300) { 300 } else { *list.iter().min().unwrap() };
        let mut out = match form {
            Form::Urf => b"UNIRAST\0".to_vec(),
            Form::Pwg => b"RaS2".to_vec(),
            // Da capo; foglio A4 in piedi, senza margine in alto, 300 punti.
            Form::Pcl => b"\x1bE\x1b&l26a0o0E\x1b*t300R".to_vec(),
        };
        if urf {
            out.extend_from_slice(&pages.to_be_bytes());
        }
        Raster { out, form, rest: Vec::new(), dpi, w: (dpi as usize * 8268 + 500) / 1000, h: (dpi as usize * 11693 + 500) / 1000, n: if color { 3 } else { 1 }, line: Vec::new(), same: 0 }
    }

    fn page(&mut self, pages: u32) {
        let (w, h, bpp) = (self.w as u32, self.h as u32, self.n as u32 * 8);
        if self.form == Form::Pcl {
            self.rest = vec![0; self.w + 2];
            self.out.extend_from_slice(b"\x1b*p0x0Y\x1b*r1A\x1b*b2M");
            return;
        }
        if self.form == Form::Urf {
            self.out.extend_from_slice(&[bpp as u8, (self.n == 3) as u8, 1, 4]);
            for v in [0, 0, w, h, self.dpi, 0, 0] {
                self.out.extend_from_slice(&v.to_be_bytes());
            }
            return;
        }
        let mut b = vec![0u8; 1796];
        b[..9].copy_from_slice(b"PwgRaster");
        let size = b"iso_a4_210x297mm";
        b[1732..1732 + size.len()].copy_from_slice(size);
        let mut put = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_be_bytes());
        for (o, v) in [(276, self.dpi), (280, self.dpi), (340, 1), (352, 595), (356, 842), (372, w), (376, h), (384, 8), (388, bpp), (392, w * self.n as u32), (400, if self.n == 3 { 19 } else { 18 }), (420, self.n as u32), (452, pages), (456, 1), (460, 1), (472, w), (476, h)] {
            put(o, v);
        }
        self.out.extend_from_slice(&b);
    }

    /// Fine del foglio.
    fn close(&mut self) {
        self.flush();
        if self.form == Form::Pcl {
            self.out.extend_from_slice(b"\x1b*rB\x0c");
        }
    }

    /// Una riga in bianco e nero: il grigio diventa punti fitti o radi, e le righe si comprimono.
    fn black(&mut self, line: &[u8]) {
        // Il foglio di PCL comincia 71 punti piu' a destra del bordo.
        const LEFT: usize = 71;
        let mut next = vec![0i32; self.w + 2];
        let mut bits = vec![0u8; (self.w - LEFT).div_ceil(8)];
        let mut carry = 0;
        for x in 0..self.w {
            let v = line[x] as i32 + (self.rest[x + 1] + carry) / 16;
            let on = v < 128;
            let e = v - if on { 0 } else { 255 };
            carry = e * 7;
            next[x] += e * 3;
            next[x + 1] += e * 5;
            next[x + 2] += e;
            if on && x >= LEFT {
                bits[(x - LEFT) / 8] |= 0x80 >> ((x - LEFT) % 8);
            }
        }
        // Dove il foglio e' bianco non deve restare polvere.
        self.rest = if line.iter().all(|&v| v == 255) { vec![0; self.w + 2] } else { next };
        let n = bits.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        let mut o = Vec::new();
        let mut i = 0;
        while i < n {
            let run = bits[i..n].iter().take(128).take_while(|b| **b == bits[i]).count();
            if run > 1 {
                o.extend_from_slice(&[(257 - run) as u8, bits[i]]);
                i += run;
                continue;
            }
            let k = (1..128.min(n - i)).take_while(|k| i + k + 1 >= n || bits[i + k] != bits[i + k + 1]).count() + 1;
            o.push((k - 1) as u8);
            o.extend_from_slice(&bits[i..i + k]);
            i += k;
        }
        self.out.extend_from_slice(format!("\x1b*b{}W", o.len()).as_bytes());
        self.out.extend_from_slice(&o);
    }

    fn put(&mut self, line: &[u8]) {
        if self.form == Form::Pcl {
            return self.black(line);
        }
        if self.same > 0 && self.same < 256 && self.line == line {
            self.same += 1;
            return;
        }
        self.flush();
        self.line.clear();
        self.line.extend_from_slice(line);
        self.same = 1;
    }

    /// Punti uguali di fila: quanti sono. Punti diversi: quanti sono e quali.
    fn flush(&mut self) {
        if self.same == 0 {
            return;
        }
        self.out.push((self.same - 1) as u8);
        self.same = 0;
        let l: Vec<&[u8]> = self.line.chunks_exact(self.n).collect();
        let mut i = 0;
        while i < l.len() {
            let run = l[i..].iter().take(128).take_while(|p| **p == l[i]).count();
            if run > 1 || i + 1 == l.len() {
                self.out.push((run - 1) as u8);
                self.out.extend_from_slice(l[i]);
                i += run;
                continue;
            }
            let mut k = 1;
            while k < 128 && i + k < l.len() && (i + k + 1 >= l.len() || l[i + k] != l[i + k + 1]) {
                k += 1;
            }
            if k == 1 {
                self.out.push(0);
            } else {
                self.out.push((257 - k) as u8);
            }
            for p in &l[i..i + k] {
                self.out.extend_from_slice(p);
            }
            i += k;
        }
    }

    fn blank(&mut self, n: usize) {
        let l = vec![0xFFu8; self.w * self.n];
        (0..n).for_each(|_| self.put(&l));
    }
}

fn raster_image(d: &[u8], a: &Able, form: Form) -> Result<Vec<u8>, String> {
    let mut p = pic::decode(d).map_err(|e| err(e))?;
    if p.w > p.h {
        // Il foglio resta in piedi: si gira l'immagine.
        let mut px = Vec::with_capacity(p.px.len());
        for x in 0..p.w {
            px.extend((0..p.h).rev().map(|y| p.px[y * p.w + x]));
        }
        p = pic::Pic { w: p.h, h: p.w, px };
    }
    let mut r = Raster::new(a, form, true, 1);
    r.page(1);
    let m = r.dpi as usize * 4 / 10;
    let (w, h) = fit(p.w, p.h, r.w - 2 * m, r.h - 2 * m);
    let (x0, y0) = ((r.w - w) / 2, (r.h - h) / 2);
    r.blank(y0);
    let mut line = vec![0xFFu8; r.w * r.n];
    for y in 0..h {
        // Una riga alla volta: la pagina intera non starebbe comoda in memoria.
        let from = y * p.h / h;
        let part = pic::Pic { w: p.w, h: 1, px: p.px[from * p.w..(from + 1) * p.w].to_vec() };
        for (x, c) in part.scaled(w, 1, 0xFF_FFFF).into_iter().enumerate() {
            let (cr, cg, cb) = (c >> 16 & 255, c >> 8 & 255, c & 255);
            let o = (x0 + x) * r.n;
            if r.n == 3 {
                line[o..o + 3].copy_from_slice(&[cr as u8, cg as u8, cb as u8]);
            } else {
                line[o] = ((cr * 30 + cg * 59 + cb * 11) / 100) as u8;
            }
        }
        r.put(&line);
    }
    r.blank(r.h - h - y0);
    r.close();
    Ok(r.out)
}

/// Un foglio dei nostri PDF: larghezza, altezza, byte per punto, dati compressi.
type Sheet<'a> = (usize, usize, usize, &'a [u8]);

/// Le pagine di un PDF fatto da windows/src/stampa.c, che contiene solo immagini; None per gli altri.
fn sheets(d: &[u8]) -> Option<Vec<Sheet<'_>>> {
    let find = |from: usize, s: &[u8]| d[from..].windows(s.len()).position(|w| w == s).map(|i| from + i);
    if find(0, b"%OSU-FOGLI").is_none_or(|i| i > 40) {
        return None;
    }
    let tail = String::from_utf8_lossy(&d[d.len().saturating_sub(200)..]).into_owned();
    let copies: usize = tail.split("%OSU-COPIE ").nth(1)?.split_whitespace().next()?.parse().ok()?;
    let mut l = Vec::new();
    let mut at = 0;
    while let Some(i) = find(at, b"/Subtype /Image /Width ") {
        let end = find(i, b"stream\n")?;
        let head = core::str::from_utf8(&d[i..end]).ok()?;
        let num = |k: &str| head.split(k).nth(1)?.split_whitespace().next()?.parse::<usize>().ok();
        let (w, h, len) = (num("/Width ")?, num("/Height ")?, num("/Length ")?);
        if w > 8000 || h > 8000 {
            return None;
        }
        l.push((w, h, if head.contains("DeviceRGB") { 3 } else { 1 }, d.get(end + 7..end + 7 + len)?));
        at = end + 7 + len;
    }
    let one = l.len();
    Some((0..one * copies.clamp(1, 99)).map(|i| l[i % one.max(1)]).collect())
}

/// Le stesse pagine in puntini, per le stampanti che non leggono i PDF.
fn raster_sheets(l: &[Sheet], a: &Able, form: Form) -> Result<Vec<u8>, String> {
    let colour = l.iter().any(|s| s.2 == 3);
    let mut r = Raster::new(a, form, colour, 1);
    if form == Form::Urf {
        r.out[8..12].copy_from_slice(&(l.len() as u32).to_be_bytes());
    }
    for &(w, h, n, z) in l {
        let bad = || String::from(t("Il documento da stampare è rovinato.", "The document to print is damaged."));
        let px = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(z, w * h * n).map_err(|_| bad())?;
        if px.len() < w * h * n {
            return Err(bad());
        }
        r.page(l.len() as u32);
        // Un foglio coricato si gira: la carta entra sempre in piedi.
        let turn = w > h;
        let (sw, sh) = if turn { (h, w) } else { (w, h) };
        let (dw, dh) = fit(sw, sh, r.w, r.h);
        let (x0, y0) = ((r.w - dw) / 2, (r.h - dh) / 2);
        r.blank(y0);
        for y in 0..dh {
            let mut line = vec![0xFFu8; r.w * r.n];
            let sy = y * sh / dh;
            for x in 0..dw {
                let sx = x * sw / dw;
                let o = n * if turn { (h - 1 - sx) * w + sy } else { sy * w + sx };
                let c = if n == 3 { [px[o], px[o + 1], px[o + 2]] } else { [px[o]; 3] };
                let to = (x0 + x) * r.n;
                if r.n == 3 {
                    line[to..to + 3].copy_from_slice(&c);
                } else {
                    line[to] = ((c[0] as u32 * 30 + c[1] as u32 * 59 + c[2] as u32 * 11) / 100) as u8;
                }
            }
            r.put(&line);
        }
        r.blank(r.h - dh - y0);
        r.close();
    }
    Ok(r.out)
}

fn raster_text(text: &str, a: &Able, form: Form) -> Vec<u8> {
    let mut r = Raster::new(a, form, false, 1);
    // La lettera del Terminale (8x18) ingrandita: a 300 punti per pollice viene di 11 punti.
    let k = (r.dpi as usize / 100).max(1);
    let margin = r.dpi as usize * 7 / 10;
    let (cols, rows) = ((r.w - 2 * margin) / (8 * k), (r.h - 2 * margin) / (18 * k));
    let l = pages(text, cols, rows);
    if form == Form::Urf {
        r.out[8..12].copy_from_slice(&(l.len() as u32).to_be_bytes());
    }
    for page in &l {
        r.page(l.len() as u32);
        r.blank(margin);
        for row in page {
            let mut small = vec![0u8; (cols + 1) * 8 * 20];
            let sw = (cols + 1) * 8;
            for (i, c) in row.chars().enumerate() {
                gfx::mono_dots(c, |x, y, v| {
                    if y < 18 {
                        small[(y + 1) * sw + i * 8 + x] = v;
                    }
                });
            }
            for y in 0..18 * k {
                let mut line = vec![0xFFu8; r.w];
                // Media tra i quattro punti vicini, poi si rende netto il bordo.
                let fy = (2 * y + 1) * 128 / k + 128;
                let (y0, dy) = (fy / 256, fy % 256);
                for x in 0..cols * 8 * k {
                    let fx = (2 * x + 1) * 128 / k + 128;
                    let (x0, dx) = (fx / 256, fx % 256);
                    let at = |a: usize, b: usize| if a == 0 { 0 } else { small[b.min(19) * sw + a - 1] as usize };
                    let v = (at(x0, y0) * (256 - dx) + at(x0 + 1, y0) * dx) * (256 - dy) + (at(x0, y0 + 1) * (256 - dx) + at(x0 + 1, y0 + 1) * dx) * dy;
                    let v = ((v >> 16) * 2).saturating_sub(120).min(255);
                    line[margin + x] = 255 - v as u8;
                }
                r.put(&line);
            }
        }
        r.blank(r.h - margin - page.len() * 18 * k);
        r.close();
    }
    r.out
}
