//! Lettore HTML semplice per il Navigatore: testo, titoli, elenchi, link,
//! testo preformattato e moduli GET con un campo di testo, immagini. Niente CSS e JavaScript.

use crate::http::Url;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Text,
    Heading(u8),
    Bold,
    Link(usize),
    Pre,
    Dim,
    Input(usize),
    Button(usize),
}

#[derive(Clone, Debug)]
pub struct Span {
    pub col: usize,
    pub text: String,
    pub style: Style,
}

pub type Line = Vec<Span>;

#[derive(Clone, Debug, Default)]
pub struct Form {
    pub action: String,
    pub field: String,
    pub value: String,
    pub hidden: Vec<(String, String)>,
}

pub struct Page {
    pub title: String,
    pub lines: Vec<Line>,
    pub links: Vec<String>,
    /// Punti della pagina a cui puntano gli indici (`#nome`), con la loro riga.
    pub anchors: Vec<(String, usize)>,
    pub forms: Vec<Form>,
    /// Indirizzi delle immagini, senza ripetizioni.
    pub images: Vec<String>,
    pub blocks: Vec<Block>,
}

/// Un'immagine nella pagina: copre `h` pixel dalla riga `line` in giu'.
pub struct Block {
    pub line: usize,
    pub col: usize,
    pub image: usize,
    pub w: usize,
    pub h: usize,
    pub link: Option<usize>,
}

pub const LINE_PX: usize = 18;

impl Form {
    pub fn submit_url(&self) -> String {
        let mut q = String::new();
        for (k, v) in self.hidden.iter().chain(core::iter::once(&(self.field.clone(), self.value.clone()))) {
            if !q.is_empty() {
                q.push('&');
            }
            q.push_str(&urlencode(k));
            q.push('=');
            q.push_str(&urlencode(v));
        }
        let base = self.action.split('?').next().unwrap_or("");
        format!("{base}?{q}")
    }
}

pub fn urlencode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// Percorso di un file dentro un indirizzo.
pub fn urlpath(s: &str) -> String {
    urlencode(s).replace("%2F", "/").replace('+', "%20")
}

pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                o.push(v);
                i += 3;
            }
            (c, _) => {
                o.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

fn entity(name: &str) -> Option<String> {
    if let Some(n) = name.strip_prefix('#') {
        let v = if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X')) { u32::from_str_radix(h, 16).ok()? } else { n.parse().ok()? };
        return Some(fix_char(char::from_u32(v).unwrap_or('?')));
    }
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "copy" => '©',
        "reg" => '®',
        "deg" => '°',
        "times" => '×',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "agrave" => 'à',
        "aacute" => 'á',
        "egrave" => 'è',
        "eacute" => 'é',
        "igrave" => 'ì',
        "iacute" => 'í',
        "ograve" => 'ò',
        "oacute" => 'ó',
        "ugrave" => 'ù',
        "uacute" => 'ú',
        "Agrave" => 'À',
        "Egrave" => 'È',
        "Eacute" => 'É',
        "Igrave" => 'Ì',
        "Ograve" => 'Ò',
        "Ugrave" => 'Ù',
        "ccedil" => 'ç',
        "ntilde" => 'ñ',
        "uuml" => 'ü',
        "ouml" => 'ö',
        "auml" => 'ä',
        "szlig" => 'ß',
        "euro" => return Some(String::from("EUR")),
        "hellip" => return Some(String::from("...")),
        "mdash" | "ndash" | "minus" => '-',
        "lsquo" | "rsquo" | "sbquo" => '\'',
        "ldquo" | "rdquo" | "bdquo" => '"',
        "bull" => '*',
        "rarr" => return Some(String::from("->")),
        "larr" => return Some(String::from("<-")),
        "trade" => return Some(String::from("(TM)")),
        _ => return None,
    };
    Some(String::from(c))
}

/// Sostituisce i caratteri tipografici che il font non ha.
fn fix_char(c: char) -> String {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => String::from("'"),
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => String::from("\""),
        '\u{2010}'..='\u{2015}' | '\u{2212}' => String::from("-"),
        '\u{2026}' => String::from("..."),
        '\u{2022}' | '\u{25CF}' | '\u{25AA}' => String::from("*"),
        '\u{20AC}' => String::from("EUR"),
        '\u{2192}' => String::from("->"),
        '\u{2190}' => String::from("<-"),
        '\u{00A0}' | '\u{2002}' | '\u{2003}' | '\u{2009}' | '\u{200A}' | '\u{202F}' => String::from(" "),
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{00AD}' => String::new(),
        c if (c as u32) < 0x250 => String::from(c),
        _ => String::from("?"),
    }
}

fn decode_text(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&clean(&rest[..i]));
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c == '<' || c.is_whitespace()).map(|e| e + 1);
        match end {
            Some(e) if rest.as_bytes()[e] == b';' && e < 12 => {
                if let Some(t) = entity(&rest[1..e]) {
                    out.push_str(&t);
                    rest = &rest[e + 1..];
                    continue;
                }
                out.push('&');
                rest = &rest[1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(&clean(rest));
    out
}

fn clean(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if (c as u32) < 0x80 {
            o.push(c);
        } else {
            o.push_str(&fix_char(c));
        }
    }
    o
}

struct Builder {
    cols: usize,
    lines: Vec<Line>,
    cur: Line,
    x: usize,
    indent: usize,
    space: bool,
    blank_pending: u8,
}

impl Builder {
    fn flush_line(&mut self) {
        let l = core::mem::take(&mut self.cur);
        self.lines.push(l);
        self.x = 0;
        self.space = false;
    }

    /// Chiede `n` righe vuote prima del prossimo testo (0 = solo andare a capo).
    fn block(&mut self, n: u8) {
        if !self.cur.is_empty() {
            self.flush_line();
        }
        self.blank_pending = self.blank_pending.max(n);
        self.space = false;
    }

    fn start_text(&mut self) {
        if self.blank_pending > 0 && !self.lines.is_empty() {
            let trailing = self.lines.iter().rev().take_while(|l| l.is_empty()).count();
            for _ in trailing..self.blank_pending as usize {
                self.lines.push(Vec::new());
            }
        }
        self.blank_pending = 0;
        if self.x < self.indent {
            self.x = self.indent;
        }
    }

    fn push_span(&mut self, text: &str, style: Style) {
        if let Some(last) = self.cur.last_mut() {
            if last.style == style && last.col + last.text.chars().count() == self.x {
                last.text.push_str(text);
                self.x += text.chars().count();
                return;
            }
        }
        self.cur.push(Span { col: self.x, text: String::from(text), style });
        self.x += text.chars().count();
    }

    fn word(&mut self, w: &str, style: Style) {
        self.start_text();
        let len = w.chars().count();
        let need = len + if self.space && self.x > self.indent { 1 } else { 0 };
        if self.x + need > self.cols && self.x > self.indent {
            self.flush_line();
            self.x = self.indent;
        } else if self.space && self.x > self.indent {
            let sp_style = if matches!(style, Style::Link(_)) && self.cur.last().map(|s| s.style) == Some(style) { style } else { Style::Text };
            self.push_span(" ", sp_style);
        }
        self.space = false;
        // Parole piu' lunghe della riga: spezzale.
        let mut chars: Vec<char> = w.chars().collect();
        while self.x + chars.len() > self.cols && self.cols > self.indent + 4 {
            let room = self.cols - self.x;
            let head: String = chars[..room].iter().collect();
            self.push_span(&head, style);
            self.flush_line();
            self.x = self.indent;
            chars.drain(..room);
        }
        let s: String = chars.into_iter().collect();
        self.push_span(&s, style);
    }

    fn text(&mut self, t: &str, style: Style, pre: bool) {
        if pre {
            for (i, line) in t.split('\n').enumerate() {
                if i > 0 {
                    self.flush_line();
                }
                if !line.is_empty() {
                    self.start_text();
                    let l: String = line.replace('\t', "    ");
                    let l: String = l.chars().take(self.cols.saturating_sub(self.x)).collect();
                    self.push_span(&l, Style::Pre);
                }
            }
            return;
        }
        if t.starts_with(char::is_whitespace) {
            self.space = true;
        }
        let mut first = true;
        for w in t.split_whitespace() {
            if !first {
                self.space = true;
            }
            first = false;
            self.word(w, style);
        }
        if t.ends_with(char::is_whitespace) && !t.trim().is_empty() {
            self.space = true;
        }
    }
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let b = attrs.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let ks = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'>' {
            i += 1;
        }
        let key = &attrs[ks..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut val = "";
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let vs = i + 1;
                i = vs;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                val = &attrs[vs..i.min(attrs.len())];
                i += 1;
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                val = &attrs[vs..i];
            }
        }
        if key.eq_ignore_ascii_case(name) {
            return Some(decode_text(val));
        }
        if ks == i {
            i += 1;
        }
    }
    None
}

/// Converte una pagina HTML in righe pronte da disegnare, larghe `cols` caratteri.
/// `size` da' le dimensioni delle immagini gia' caricate.
pub fn render(src: &str, base: &Url, cols: usize, size: &dyn Fn(&str) -> Option<(usize, usize)>) -> Page {
    let mut images: Vec<String> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    let mut b = Builder { cols: cols.max(20), lines: Vec::new(), cur: Vec::new(), x: 0, indent: 0, space: false, blank_pending: 0 };
    let mut title = String::new();
    let mut links: Vec<String> = Vec::new();
    let mut anchors: Vec<(String, usize)> = Vec::new();
    let mut forms: Vec<Form> = Vec::new();
    let mut cur_form: Option<usize> = None;
    let mut link: Option<usize> = None;
    let mut heading = 0u8;
    let mut bold = 0u32;
    let mut pre = 0u32;
    let mut skip: Option<&'static str> = None;
    let mut in_title = false;
    let mut lists: Vec<(bool, usize)> = Vec::new(); // (numerato, contatore)
    let mut quote = 0usize;

    let mut i = 0;
    let s = src;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if bytes[i] != b'<' {
            let end = s[i..].find('<').map(|e| i + e).unwrap_or(s.len());
            let raw = &s[i..end];
            i = end;
            if skip.is_some() {
                continue;
            }
            let t = decode_text(raw);
            if in_title {
                title.push_str(&t);
                continue;
            }
            let style = if let Some(l) = link {
                Style::Link(l)
            } else if heading > 0 {
                Style::Heading(heading)
            } else if bold > 0 {
                Style::Bold
            } else {
                Style::Text
            };
            b.text(&t, style, pre > 0);
            continue;
        }
        // Commenti e dichiarazioni.
        if s[i..].starts_with("<!--") {
            i = s[i..].find("-->").map(|e| i + e + 3).unwrap_or(s.len());
            continue;
        }
        let Some(close) = s[i..].find('>') else { break };
        let tag = &s[i + 1..i + close];
        i += close + 1;
        if tag.starts_with('!') || tag.starts_with('?') {
            continue;
        }
        let closing = tag.starts_with('/');
        let tag = tag.trim_start_matches('/');
        let name_end = tag.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(tag.len());
        let name = tag[..name_end].to_ascii_lowercase();
        let attrs = &tag[name_end..];

        if let Some(sk) = skip {
            if closing && name == sk {
                skip = None;
            }
            continue;
        }
        if !closing && attrs.contains("id=") {
            if let Some(id) = attr(attrs, "id") {
                // Il titolo comincia dopo la riga in corso e la riga vuota che lo stacca.
                anchors.push((id, b.lines.len() + 1));
            }
        }
        match name.as_str() {
            "script" | "style" | "svg" | "template" | "select" | "textarea" | "iframe" | "object" | "canvas" | "math" if !closing => {
                // Salta tutto il contenuto fino al tag di chiusura.
                let sk: &'static str = match name.as_str() {
                    "script" => "script",
                    "style" => "style",
                    "svg" => "svg",
                    "template" => "template",
                    "select" => "select",
                    "textarea" => "textarea",
                    "iframe" => "iframe",
                    "object" => "object",
                    "canvas" => "canvas",
                    _ => "math",
                };
                if !tag.ends_with('/') {
                    skip = Some(sk);
                }
            }
            "title" => in_title = !closing,
            "head" if closing => {}
            "br" => {
                b.flush_line();
                b.x = b.indent;
            }
            "hr" => {
                b.block(0);
                b.start_text();
                let n = b.cols.saturating_sub(b.indent).min(60);
                let line: String = core::iter::repeat('-').take(n).collect();
                b.push_span(&line, Style::Dim);
                b.flush_line();
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "nav" | "main" | "aside" | "table" | "form" | "figure" | "address" | "dl" | "fieldset" | "details" | "summary" | "center" => {
                b.block(if name == "p" { 1 } else { 0 });
                if name == "form" {
                    if closing {
                        cur_form = None;
                    } else {
                        let action = attr(attrs, "action").and_then(|a| base.join(&a)).unwrap_or_else(|| base.to_string());
                        forms.push(Form { action, ..Default::default() });
                        cur_form = Some(forms.len() - 1);
                    }
                }
            }
            "tr" | "dt" | "figcaption" | "caption" => b.block(0),
            "dd" => {
                b.block(0);
                if !closing {
                    b.x = b.indent + 4;
                }
            }
            "td" | "th" if !closing => {
                b.space = true;
                if b.x > b.indent {
                    b.text(" | ", Style::Dim, false);
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                b.block(1);
                heading = if closing { 0 } else { name.as_bytes()[1] - b'0' };
            }
            "b" | "strong" | "em" | "i" | "u" | "mark" => {
                if closing {
                    bold = bold.saturating_sub(1);
                } else {
                    bold += 1;
                }
            }
            "pre" | "code" if name == "pre" => {
                b.block(1);
                if closing {
                    pre = pre.saturating_sub(1);
                } else {
                    pre += 1;
                }
            }
            "blockquote" => {
                b.block(1);
                if closing {
                    quote = quote.saturating_sub(1);
                    b.indent = b.indent.saturating_sub(4);
                } else {
                    quote += 1;
                    b.indent += 4;
                }
            }
            "ul" | "ol" | "menu" => {
                b.block(0);
                if closing {
                    if lists.pop().is_some() {
                        b.indent = b.indent.saturating_sub(3);
                    }
                } else {
                    lists.push((name == "ol", 0));
                    b.indent += 3;
                }
            }
            "li" if !closing => {
                b.block(0);
                b.start_text();
                let marker = match lists.last_mut() {
                    Some((true, n)) => {
                        *n += 1;
                        format!("{}.", n)
                    }
                    _ => String::from("*"),
                };
                b.x = b.indent.saturating_sub(marker.len() + 1);
                b.push_span(&marker, Style::Dim);
                b.x = b.indent;
                b.space = false;
            }
            "a" => {
                if closing {
                    link = None;
                } else if let Some(href) = attr(attrs, "href") {
                    // Gli indici e le pagine incluse nel sistema non dipendono dal sito.
                    let own = href.len() > 1 && href.starts_with('#') || href.starts_with("about:");
                    if let Some(u) = if own { Some(href) } else { base.join(&href) } {
                        links.push(u);
                        link = Some(links.len() - 1);
                    }
                }
            }
            "img" if !closing => {
                let src = attr(attrs, "data-src").or_else(|| attr(attrs, "src")).unwrap_or_default();
                if let Some(u) = base.join(&src) {
                    let id = images.iter().position(|i| *i == u).unwrap_or_else(|| {
                        images.push(u.clone());
                        images.len() - 1
                    });
                    if let Some((iw, ih)) = size(&u).filter(|s| s.0 > 0 && s.1 > 0) {
                        let num = |n: &str| attr(attrs, n).and_then(|v| v.trim_end_matches("px").parse::<usize>().ok()).filter(|v| (1..5000).contains(v));
                        let (mut w, mut h) = match (num("width"), num("height")) {
                            (Some(w), Some(h)) => (w, h),
                            (Some(w), None) => (w, (ih * w / iw).max(1)),
                            (None, Some(h)) => ((iw * h / ih).max(1), h),
                            _ => (iw, ih),
                        };
                        let maxw = b.cols.saturating_sub(b.indent).max(8) * crate::gfx::FONT_W;
                        if w > maxw {
                            h = (h * maxw / w).max(1);
                            w = maxw;
                        }
                        if w < 4 || h < 4 {
                            continue; // pixel di tracciamento
                        }
                        b.start_text();
                        let wc = w.div_ceil(crate::gfx::FONT_W) + 1;
                        // Le immagini basse stanno nella riga, le altre in un blocco a se'.
                        let small = h <= LINE_PX;
                        if !small || b.x + wc > b.cols {
                            b.block(0);
                            b.start_text();
                        }
                        blocks.push(Block { line: b.lines.len(), col: b.x, image: id, w, h, link });
                        if small {
                            b.push_span(&" ".repeat(wc), Style::Text);
                        } else {
                            for _ in 0..(h + 4).div_ceil(LINE_PX) {
                                b.push_span(" ", Style::Text);
                                b.flush_line();
                            }
                            b.x = b.indent;
                        }
                        continue;
                    }
                }
                if let Some(alt) = attr(attrs, "alt") {
                    let alt = alt.trim();
                    if !alt.is_empty() {
                        let style = link.map(Style::Link).unwrap_or(Style::Dim);
                        b.space = true;
                        b.text(&format!("[{alt}]"), style, false);
                        b.space = true;
                    }
                }
            }
            "input" | "button" if !closing => {
                let ty = attr(attrs, "type").unwrap_or_else(|| String::from(if name == "button" { "submit" } else { "text" })).to_ascii_lowercase();
                let Some(f) = cur_form else { continue };
                match ty.as_str() {
                    "hidden" => {
                        if let (Some(n), Some(v)) = (attr(attrs, "name"), attr(attrs, "value")) {
                            forms[f].hidden.push((n, v));
                        }
                    }
                    "text" | "search" | "email" | "url" | "" if forms[f].field.is_empty() => {
                        forms[f].field = attr(attrs, "name").unwrap_or_else(|| String::from("q"));
                        forms[f].value = attr(attrs, "value").unwrap_or_default();
                        b.space = true;
                        b.start_text();
                        if b.x + 32 > b.cols {
                            b.flush_line();
                            b.x = b.indent;
                        }
                        b.push_span("                              ", Style::Input(f));
                        b.space = true;
                    }
                    "submit" | "image" => {
                        let label = attr(attrs, "value").unwrap_or_else(|| String::from(crate::lingua::t("Invia", "Submit")));
                        b.space = true;
                        b.start_text();
                        if b.space && b.x > b.indent {
                            b.push_span(" ", Style::Text);
                        }
                        b.push_span(&format!(" {} ", label.trim()), Style::Button(f));
                        b.space = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if !b.cur.is_empty() {
        b.flush_line();
    }
    let _ = quote;
    let title = String::from(title.split_whitespace().collect::<Vec<_>>().join(" "));
    Page { title, lines: b.lines, links, anchors, forms, images, blocks }
}

/// Testo semplice (text/plain): una riga per riga, a capo automatico.
pub fn plain(src: &str, cols: usize) -> Page {
    let mut lines = Vec::new();
    for l in src.lines() {
        let l = clean(&l.replace('\t', "    "));
        let chars: Vec<char> = l.chars().collect();
        if chars.is_empty() {
            lines.push(Vec::new());
        }
        for chunk in chars.chunks(cols.max(20)) {
            lines.push(alloc::vec![Span { col: 0, text: chunk.iter().collect(), style: Style::Pre }]);
        }
    }
    Page { title: String::new(), lines, links: Vec::new(), anchors: Vec::new(), forms: Vec::new(), images: Vec::new(), blocks: Vec::new() }
}
