//! Client HTTP/1.1 e HTTPS (TLS 1.3) con redirect e "chunked".

use crate::net::{self, TcpStream};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use embedded_tls::blocking::{Aes128GcmSha256, TlsConfig, TlsConnection, TlsContext, TlsError, UnsecureProvider};

pub const MAX_BODY: usize = 16 * 1024 * 1024;
pub const USER_AGENT: &str = "OSUniversale/0.5 (Navigatore)";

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

trait Conn {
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

fn tls_err(e: TlsError) -> String {
    match e {
        TlsError::HandshakeAborted(_, d) | TlsError::AbortHandshake(_, d) => format!("il server ha rifiutato la connessione sicura ({d:?})"),
        TlsError::Io(_) | TlsError::IoError => String::from("connessione interrotta"),
        e => format!("errore TLS: {e:?}"),
    }
}

struct Tls<'a>(TlsConnection<'a, TcpStream, Aes128GcmSha256>);

impl Conn for Tls<'_> {
    fn send(&mut self, d: &[u8]) -> Result<(), String> {
        let mut d = d;
        while !d.is_empty() {
            let n = self.0.write(d).map_err(tls_err)?;
            d = &d[n..];
        }
        self.0.flush().map_err(tls_err)
    }
    fn recv(&mut self, b: &mut [u8]) -> Result<usize, String> {
        match self.0.read(b) {
            Ok(n) => Ok(n),
            Err(TlsError::ConnectionClosed) => Ok(0),
            Err(e) => Err(tls_err(e)),
        }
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

fn fetch(u: &Url, progress: &mut dyn FnMut(usize)) -> Result<Response, String> {
    let ip = net::resolve(&u.host).map_err(String::from)?;
    let tcp = TcpStream::connect(ip, u.port).map_err(String::from)?;
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: text/html,text/plain,*/*\r\nAccept-Encoding: identity\r\nAccept-Language: it,en\r\nConnection: close\r\n\r\n",
        u.path, u.host, USER_AGENT
    );
    let raw = if u.https {
        let mut rb: Box<[u8]> = vec![0u8; 16640].into_boxed_slice();
        let mut wb: Box<[u8]> = vec![0u8; 16640].into_boxed_slice();
        let config = TlsConfig::new().with_server_name(&u.host);
        let mut conn = Tls(TlsConnection::new(tcp, &mut rb, &mut wb));
        conn.0.open(TlsContext::new(&config, UnsecureProvider::new::<Aes128GcmSha256>(crate::random::rng()))).map_err(tls_err)?;
        exchange(&mut conn, req.as_bytes(), progress)?
    } else {
        let mut tcp = tcp;
        exchange(&mut tcp, req.as_bytes(), progress)?
    };
    let mut r = parse_response(&raw)?;
    r.url = u.to_string();
    r.secure = u.https;
    Ok(r)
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
