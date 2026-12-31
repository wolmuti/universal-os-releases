//! Client HTTP/1.1 e HTTPS (TLS 1.2 e 1.3, certificati verificati) con redirect e "chunked".

use crate::net::{self, TcpStream};
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use rustls::client::UnbufferedClientConnection;
use rustls::pki_types::{ServerName, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, UnbufferedStatus};
use rustls::{ClientConfig, RootCertStore};
use spin::Mutex;

pub const MAX_BODY: usize = 16 * 1024 * 1024;
pub const USER_AGENT: &str = concat!("UniversalOS/", env!("CARGO_PKG_VERSION"), " (Navigatore)");

#[derive(Clone, Debug)]
pub struct Url {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Url {
    pub fn parse(s: &str) -> Result<Url, String> {
        let s = s.trim();
        let (https, rest) = if let Some(r) = s.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = s.strip_prefix("http://") {
            (false, r)
        } else if s.contains("://") {
            return Err(String::from("solo indirizzi http:// e https://"));
        } else {
            (true, s)
        };
        let (hostport, path) = match rest.find(['/', '?', '#']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let path = path.split('#').next().unwrap_or("/");
        let path = if path.starts_with('?') { format!("/{path}") } else { String::from(path) };
        let (host, port) = match hostport.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().map_err(|_| String::from("porta non valida"))?),
            None => (hostport, if https { 443 } else { 80 }),
        };
        if host.is_empty() {
            return Err(String::from("indirizzo vuoto"));
        }
        Ok(Url { https, host: host.to_ascii_lowercase(), port, path: if path.is_empty() { String::from("/") } else { path } })
    }

    /// Il nome da dire al server: per chi sta in fondo a un cavo USB e' sempre lo stesso.
    fn name(&self) -> &str {
        if self.host.starts_with("usb-") { "localhost" } else { &self.host }
    }

    pub fn to_string(&self) -> String {
        let def = if self.https { 443 } else { 80 };
        let port = if self.port == def { String::new() } else { format!(":{}", self.port) };
        format!("{}://{}{}{}", if self.https { "https" } else { "http" }, self.host, port, self.path)
    }

    /// Risolve un link relativo rispetto a questa pagina.
    pub fn join(&self, href: &str) -> Option<String> {
        let href = href.trim();
        if href.is_empty() || href.starts_with('#') {
            return None;
        }
        let lower = href.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Some(String::from(href));
        }
        if lower.contains(':') && !lower.starts_with('/') && lower.find(':') < lower.find('/') {
            return None; // mailto:, javascript:, ...
        }
        let mut u = self.clone();
        if let Some(r) = href.strip_prefix("//") {
            return Some(format!("{}://{}", if self.https { "https" } else { "http" }, r));
        }
        if href.starts_with('/') {
            u.path = String::from(href);
        } else if href.starts_with('?') {
            let base = self.path.split('?').next().unwrap_or("/");
            u.path = format!("{base}{href}");
        } else {
            let base = self.path.split('?').next().unwrap_or("/");
            let dir = &base[..base.rfind('/').map(|i| i + 1).unwrap_or(0)];
            let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
            for seg in href.split('/') {
                match seg {
                    "." => {}
                    ".." => {
                        parts.pop();
                    }
                    s => parts.push(s),
                }
            }
            // l'ultimo segmento vuoto (href che finisce con /) si conserva con join
            let mut p = String::from("/");
            p.push_str(&parts.join("/"));
            if href.ends_with('/') && !p.ends_with('/') {
                p.push('/');
            }
            u.path = p;
        }
        Some(u.to_string())
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub url: String,
    pub secure: bool,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.as_str())
    }
}

trait Conn: Send {
    fn send(&mut self, d: &[u8]) -> Result<(), String>;
    fn recv(&mut self, b: &mut [u8]) -> Result<usize, String>;
}

impl Conn for TcpStream {
    fn send(&mut self, d: &[u8]) -> Result<(), String> {
        self.write_all(d).map_err(String::from)
    }
    fn recv(&mut self, b: &mut [u8]) -> Result<usize, String> {
        self.read(b).map_err(String::from)
    }
}

impl Conn for crate::usb::carta::Line {
    fn send(&mut self, d: &[u8]) -> Result<(), String> {
        crate::usb::carta::Line::send(self, d)
    }
    fn recv(&mut self, b: &mut [u8]) -> Result<usize, String> {
        crate::usb::carta::Line::recv(self, b)
    }
}

fn tls_err(e: rustls::Error) -> String {
    use rustls::CertificateError as C;
    use rustls::Error as E;
    String::from(match e {
        E::InvalidCertificate(c) => match c {
            C::Expired | C::ExpiredContext { .. } => "certificato del sito scaduto: non mi fido. Controlla anche che data e ora del computer siano giuste",
            C::NotValidYet | C::NotValidYetContext { .. } => "certificato del sito non ancora valido. Controlla che data e ora del computer siano giuste",
            C::UnknownIssuer => "certificato del sito firmato da un'autorita' sconosciuta: potrebbe non essere il sito vero",
            C::NotValidForName | C::NotValidForNameContext { .. } => "il certificato appartiene a un altro sito: potrebbe non essere il sito vero",
            C::Revoked => "certificato del sito revocato",
            c => return crate::tf!("certificato del sito non valido ({c:?})", "the site's certificate is not valid ({c:?})"),
        },
        E::AlertReceived(a) => return crate::tf!("il server ha rifiutato la connessione sicura ({a:?})", "the server refused the secure connection ({a:?})"),
        E::PeerIncompatible(_) => "il server usa solo una sicurezza troppo vecchia",
        e => return crate::tf!("errore TLS: {e:?}", "TLS error: {e:?}"),
    })
}

/// Connessione sicura (TLS 1.2 e 1.3) con verifica del certificato del server.
struct Tls {
    tcp: TcpStream,
    conn: UnbufferedClientConnection,
    /// Dati cifrati ricevuti e non ancora elaborati.
    inp: Vec<u8>,
    used: usize,
    plain: VecDeque<u8>,
    closed: bool,
}

#[derive(Debug)]
struct Clock;
impl TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(core::time::Duration::from_secs(crate::time::real_s())))
    }
}

/// Le autorita' di certificazione riconosciute: quelle di Mozilla.
fn tls_config() -> Result<Arc<ClientConfig>, String> {
    static CONFIG: Mutex<Option<Arc<ClientConfig>>> = Mutex::new(None);
    if let Some(c) = CONFIG.lock().as_ref() {
        return Ok(c.clone());
    }
    let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let c = ClientConfig::builder_with_details(Arc::new(rustls_rustcrypto::provider()), Arc::new(Clock))
        .with_safe_default_protocol_versions()
        .map_err(tls_err)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let c = Arc::new(c);
    *CONFIG.lock() = Some(c.clone());
    Ok(c)
}

impl Tls {
    fn open(tcp: TcpStream, host: &str) -> Result<Tls, String> {
        let name = ServerName::try_from(String::from(host)).map_err(|_| String::from("nome del sito non valido"))?;
        let conn = UnbufferedClientConnection::new(tls_config()?, name).map_err(tls_err)?;
        let mut t = Tls { tcp, conn, inp: Vec::new(), used: 0, plain: VecDeque::new(), closed: false };
        t.pump(None, false)?;
        Ok(t)
    }

    /// Fa avanzare la conversazione: fino a quando si puo' scrivere (e scrive `data`), oppure
    /// fino ad avere dati da leggere.
    fn pump(&mut self, mut data: Option<&[u8]>, read: bool) -> Result<(), String> {
        let mut out: Vec<u8> = Vec::new();
        loop {
            let UnbufferedStatus { mut discard, state } = self.conn.process_tls_records(&mut self.inp[self.used..]);
            let mut need = false;
            let mut done = false;
            match state.map_err(tls_err)? {
                ConnectionState::EncodeTlsData(mut e) => {
                    let mut b = vec![0u8; 18000];
                    let n = match e.encode(&mut b) {
                        Ok(n) => n,
                        Err(EncodeError::InsufficientSize(i)) => {
                            b.resize(i.required_size, 0);
                            e.encode(&mut b).map_err(|_| String::from("errore TLS"))?
                        }
                        Err(_) => return Err(String::from("errore TLS")),
                    };
                    out.extend_from_slice(&b[..n]);
                }
                ConnectionState::TransmitTlsData(t) => {
                    self.tcp.write_all(&out).map_err(String::from)?;
                    out.clear();
                    t.done();
                }
                ConnectionState::BlockedHandshake => need = true,
                ConnectionState::ReadTraffic(mut r) => {
                    while let Some(rec) = r.next_record() {
                        let rec = rec.map_err(tls_err)?;
                        discard += rec.discard;
                        self.plain.extend(rec.payload);
                    }
                    done = read;
                }
                ConnectionState::WriteTraffic(mut w) => {
                    if let Some(d) = data.take() {
                        let mut b = vec![0u8; d.len() + 1024];
                        let n = w.encrypt(d, &mut b).map_err(|_| String::from("errore TLS"))?;
                        self.tcp.write_all(&b[..n]).map_err(String::from)?;
                        done = true;
                    } else if read && self.plain.is_empty() {
                        need = true;
                    } else {
                        done = true;
                    }
                }
                ConnectionState::PeerClosed | ConnectionState::Closed => {
                    self.closed = true;
                    done = true;
                }
                _ => return Err(String::from("errore TLS")),
            }
            self.used += discard;
            if done {
                return Ok(());
            }
            if need {
                self.inp.drain(..self.used);
                self.used = 0;
                let mut b = vec![0u8; 16384];
                let n = self.tcp.read(&mut b).map_err(String::from)?;
                if n == 0 {
                    if read {
                        self.closed = true;
                        return Ok(());
                    }
                    return Err(String::from("il server ha chiuso la connessione"));
                }
                self.inp.extend_from_slice(&b[..n]);
            }
        }
    }
}

impl Conn for Tls {
    fn send(&mut self, d: &[u8]) -> Result<(), String> {
        for c in d.chunks(16000) {
            self.pump(Some(c), false)?;
        }
        Ok(())
    }
    fn recv(&mut self, b: &mut [u8]) -> Result<usize, String> {
        while self.plain.is_empty() && !self.closed {
            self.pump(None, true)?;
        }
        let n = b.len().min(self.plain.len());
        for (d, s) in b.iter_mut().zip(self.plain.drain(..n)) {
            *d = s;
        }
        Ok(n)
    }
}

/// Scarica un URL seguendo fino a 6 redirect. `progress` riceve i byte letti.
pub fn get(url: &str, progress: &mut dyn FnMut(usize)) -> Result<Response, String> {
    let mut url = String::from(url);
    for _ in 0..6 {
        let u = Url::parse(&url)?;
        let r = fetch(&u, progress)?;
        if matches!(r.status, 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = r.header("location") {
                url = u.join(loc).ok_or_else(|| String::from("redirect non valido"))?;
                continue;
            }
        }
        return Ok(r);
    }
    Err(String::from("troppi redirect"))
}

/// Spedisce un testo JSON e restituisce la risposta.
pub fn post_json(url: &str, body: &str) -> Result<Response, String> {
    post(url, "application/json", body.as_bytes())
}

pub fn post(url: &str, kind: &str, body: &[u8]) -> Result<Response, String> {
    let u = Url::parse(url)?;
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: UniversalOS/{}\r\nContent-Type: {kind}\r\nAccept: {kind}\r\nAccept-Encoding: identity\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        u.path, u.name(), env!("CARGO_PKG_VERSION"), body.len()
    );
    send(&u, &[req.as_bytes(), body].concat(), &mut |_| {})
}

/// Come `get`, per chi ci mette molto a rispondere: uno scanner prima passa tutto il foglio.
pub fn slow(url: &str, method: &str, progress: &mut dyn FnMut(usize)) -> Result<Response, String> {
    let u = Url::parse(url)?;
    let req = format!("{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: UniversalOS/{}\r\nAccept: */*\r\nConnection: close\r\n\r\n", u.path, u.name(), env!("CARGO_PKG_VERSION"));
    if u.host.starts_with("usb-") {
        return send(&u, req.as_bytes(), progress);
    }
    let mut tcp = TcpStream::connect(net::resolve(&u.host).map_err(String::from)?, u.port).map_err(String::from)?;
    tcp.timeout_ms = 120_000;
    parse_response(&exchange(&mut tcp, req.as_bytes(), progress)?)
}

fn fetch(u: &Url, progress: &mut dyn FnMut(usize)) -> Result<Response, String> {
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: text/html,text/plain,*/*\r\nAccept-Encoding: identity\r\nAccept-Language: it,en\r\nConnection: close\r\n\r\n",
        u.path, u.name(), USER_AGENT
    );
    send(u, req.as_bytes(), progress)
}

fn send(u: &Url, req: &[u8], progress: &mut dyn FnMut(usize)) -> Result<Response, String> {
    // Stampanti e scanner attaccati al cavo USB: stesso linguaggio, altra strada.
    if u.host.starts_with("usb-") {
        let mut l = crate::usb::carta::Line::http(&u.host)?;
        let mut r = parse_response(&loop {
            let raw = exchange(&mut l, req, progress)?;
            // "100 Continue" non e' ancora la risposta.
            if !raw.starts_with(b"HTTP/1.1 100") {
                break raw;
            }
        })?;
        r.url = u.to_string();
        return Ok(r);
    }
    let ip = net::resolve(&u.host).map_err(String::from)?;
    let tcp = TcpStream::connect(ip, u.port).map_err(String::from)?;
    let raw = if u.https {
        let mut conn = Tls::open(tcp, &u.host)?;
        exchange(&mut conn, req, progress)?
    } else {
        let mut tcp = tcp;
        exchange(&mut tcp, req, progress)?
    };
    let mut r = parse_response(&raw)?;
    r.url = u.to_string();
    r.secure = u.https;
    Ok(r)
}

/// Un file grande scaricato a pezzi, senza tenerlo in memoria.
pub struct Stream {
    conn: Box<dyn Conn>,
    /// Byte gia' ricevuti insieme all'intestazione.
    early: VecDeque<u8>,
    /// Quanti ne mancano.
    pub left: u64,
}

impl Stream {
    /// Apre `url` dal byte `from` in poi, seguendo i redirect.
    pub fn open(url: &str, from: u64) -> Result<Stream, String> {
        let mut url = String::from(url);
        for _ in 0..6 {
            let u = Url::parse(&url)?;
            let ip = net::resolve(&u.host).map_err(String::from)?;
            let tcp = TcpStream::connect(ip, u.port).map_err(String::from)?;
            let mut conn: Box<dyn Conn> = if u.https { Box::new(Tls::open(tcp, &u.host)?) } else { Box::new(tcp) };
            let range = if from > 0 { format!("Range: bytes={from}-\r\n") } else { String::new() };
            conn.send(format!("GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: */*\r\nAccept-Encoding: identity\r\n{range}Connection: close\r\n\r\n", u.path, u.host, USER_AGENT).as_bytes())?;
            let mut raw = Vec::new();
            let mut buf = vec![0u8; 8192];
            let end = loop {
                if let Some(i) = find(&raw, b"\r\n\r\n") {
                    break i;
                }
                let n = conn.recv(&mut buf)?;
                if n == 0 || raw.len() > 65536 {
                    return Err(String::from("risposta del server non valida"));
                }
                raw.extend_from_slice(&buf[..n]);
            };
            let r = parse_response(&raw[..end + 4])?;
            if matches!(r.status, 301 | 302 | 303 | 307 | 308) {
                url = r.header("location").and_then(|l| u.join(l)).ok_or_else(|| String::from("redirect non valido"))?;
                continue;
            }
            if r.status != if from > 0 { 206 } else { 200 } {
                return Err(format!("{} {}", r.status, status_text(r.status)));
            }
            let left = r.header("content-length").and_then(|v| v.parse().ok()).ok_or_else(|| String::from("risposta del server non valida"))?;
            return Ok(Stream { conn, early: raw[end + 4..].iter().copied().collect(), left });
        }
        Err(String::from("troppi redirect"))
    }

    /// Riempie `buf`; si ferma prima solo se il file finisce.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let want = buf.len().min(self.left as usize);
        let mut done = 0;
        while done < want {
            let n = if self.early.is_empty() {
                self.conn.recv(&mut buf[done..want])?
            } else {
                let n = self.early.len().min(want - done);
                buf[done..done + n].iter_mut().zip(self.early.drain(..n)).for_each(|(d, s)| *d = s);
                n
            };
            if n == 0 {
                return Err(String::from("il server ha chiuso la connessione"));
            }
            done += n;
            self.left -= n as u64;
        }
        Ok(done)
    }
}

fn exchange(c: &mut dyn Conn, req: &[u8], progress: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
    c.send(req)?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 8192];
    let mut want: Option<usize> = None;
    loop {
        let n = match c.recv(&mut buf) {
            Ok(n) => n,
            Err(e) if !out.is_empty() && want.is_none() => {
                let _ = e;
                0
            }
            Err(e) => return Err(e),
        };
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        progress(out.len());
        if out.len() > MAX_BODY {
            return Err(String::from("file troppo grande"));
        }
        if want.is_none() {
            if let Some(he) = find(&out, b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&out[..he]).to_ascii_lowercase();
                if !head.contains("transfer-encoding: chunked") {
                    if let Some(cl) = head.lines().find_map(|l| l.strip_prefix("content-length:")) {
                        if let Ok(v) = cl.trim().parse::<usize>() {
                            want = Some(he + 4 + v);
                        }
                    }
                } else {
                    want = Some(usize::MAX);
                }
            }
        }
        match want {
            Some(w) if w != usize::MAX && out.len() >= w => break,
            Some(usize::MAX) if out.ends_with(b"0\r\n\r\n") => break,
            _ => {}
        }
    }
    Ok(out)
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn parse_response(raw: &[u8]) -> Result<Response, String> {
    let he = find(raw, b"\r\n\r\n").ok_or_else(|| String::from("risposta del server non valida"))?;
    let head = String::from_utf8_lossy(&raw[..he]).to_string();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status: u16 = status_line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| String::from("risposta del server non valida"))?;
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (String::from(k.trim()), String::from(v.trim()))).collect();
    let mut body = raw[he + 4..].to_vec();
    let chunked = headers.iter().any(|h| h.0.eq_ignore_ascii_case("transfer-encoding") && h.1.to_ascii_lowercase().contains("chunked"));
    if chunked {
        body = dechunk(&body);
    }
    Ok(Response { status, headers, body, url: String::new(), secure: false })
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(le) = find(b, b"\r\n") else { break };
        let line = core::str::from_utf8(&b[..le]).unwrap_or("0");
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = le + 2;
        let end = (start + size).min(b.len());
        out.extend_from_slice(&b[start..end]);
        if end + 2 > b.len() {
            break;
        }
        b = &b[end + 2..];
    }
    out
}

pub fn status_text(code: u16) -> &'static str {
    match code {
        200 => "OK",
        204 => "nessun contenuto",
        400 => "richiesta non valida",
        401 | 403 => "accesso negato",
        404 => "pagina non trovata",
        429 => "troppe richieste",
        500..=599 => "errore del server",
        _ => "",
    }
}
