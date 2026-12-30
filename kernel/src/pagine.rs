//! Pagine incluse nel sistema, da leggere nel Navigatore anche senza Internet: manuale, avviso
//! legale e licenze open source.

use crate::lingua::t;
use alloc::format;
use alloc::string::String;

/// Nome completo e dicitura: compaiono insieme ovunque ci sia il nome del sistema.
pub const BRAND: &str = "Wolmuti OS";
pub fn tag() -> &'static str {
    t("beta, solo per studio e test", "beta, for study and testing only")
}

const LICENCE: &str = include_str!("../../LICENZA.txt");
/// Licenze di cio' che sta nel nucleo, compresse (tools/licenze.py).
static KERNEL_LICENCES: &[u8] = include_bytes!("licenze.zst");
const GPL: &str = include_str!("../testi/gpl-2.txt");
/// Indirizzo e testo del manuale, nell'ordine di `lingua::ALL`.
const MANUALS: [(&str, &str); 5] = [
    ("about:manuale", include_str!("../testi/manuale.it.html")),
    ("about:manual", include_str!("../testi/manuale.en.html")),
    ("about:manuel", include_str!("../testi/manuale.fr.html")),
    ("about:manual-pt", include_str!("../testi/manuale.pt.html")),
    ("about:manual-es", include_str!("../testi/manuale.es.html")),
];

/// Il manuale nella lingua scelta, e il suo indirizzo nel Navigatore.
pub fn manual() -> (&'static str, &'static str) {
    let (url, text) = MANUALS[crate::lingua::code() as usize];
    (text, url)
}

/// Il manuale per Wolmuti AI, che capisce solo italiano e inglese.
pub fn manual_ai() -> &'static str {
    MANUALS[(crate::lingua::code() as usize).min(1)].1
}

pub enum Text {
    Html(String),
    Plain(String),
}

pub fn get(url: &str) -> Option<Text> {
    let page = url.split('#').next()?;
    Some(match page {
        "about:licenze" => Text::Html(licences()),
        "about:licenze-nucleo" => {
            let len = u32::from_le_bytes(KERNEL_LICENCES[..4].try_into().ok()?) as usize;
            Text::Plain(String::from_utf8(crate::image::unpack(&KERNEL_LICENCES[4..], len)?).ok()?)
        }
        "about:gpl" => Text::Plain(GPL.into()),
        "about:avviso" => Text::Html(notice()),
        url => Text::Html(MANUALS.iter().find(|m| m.0 == url)?.1.replace("{versione}", env!("CARGO_PKG_VERSION"))),
    })
}

/// La licenza del nostro codice, nella lingua scelta.
fn notice() -> String {
    // Un avviso per lingua, nell'ordine di `lingua::ALL`: ognuno comincia con il nome del sistema.
    let mut starts = LICENCE.match_indices("Wolmuti OS\n").map(|x| x.0).filter(|&i| i == 0 || LICENCE.as_bytes()[i - 1] == b'\n').skip(crate::lingua::code() as usize);
    let from = starts.next().unwrap_or(0);
    let text = &LICENCE[from..starts.next().unwrap_or(LICENCE.len())];
    let title = t("Avviso legale", "Legal notice");
    let mut s = format!("<html><head><title>{title}</title></head><body><h1>{title}</h1>");
    for p in text.trim().split("\n\n") {
        s += &format!("<p>{}</p>", p.replace('\n', "<br>"));
    }
    s + &format!("<p><a href=\"about:gpl\">{}</a> - <a href=\"about:licenze\">{}</a></p></body></html>", t("Testo della GNU GPL versione 2", "Text of the GNU GPL version 2"), t("Licenze open source dei componenti", "Open source licences of the components"))
}

fn licences() -> String {
    let title = t("Licenze open source", "Open source licences");
    format!(
        "<html><head><title>{title}</title></head><body><h1>{title}</h1><p>{}</p><ul><li><a href=\"about:licenze-nucleo\">{}</a>: {}</li><li><a href=\"about:avviso\">{}</a>: {}</li><li><a href=\"about:gpl\">GNU GPL 2</a></li></ul><h2>{}</h2><p>{}</p></body></html>",
        t("Browser, ufficio e gli altri programmi non sono dentro Wolmuti OS: li scarichi tu dallo Store. Dentro il sistema ci sono componenti di altri autori con licenze open source, e i firmware delle schede Wi-Fi, che i produttori lasciano distribuire così come sono. Qui trovi i testi completi, leggibili anche senza Internet. I sorgenti si scaricano dalla pagina di Wolmuti OS su wolmuti.com.", "Browser, office and other programs are not inside Wolmuti OS: you download them yourself from the Store. The system does include components by other authors under open source licences, and the firmware of Wi-Fi cards, which manufacturers allow to be distributed unchanged. Here are the full texts, readable without Internet too. The source code can be downloaded from the Wolmuti OS page on wolmuti.com."),
        t("Componenti di altri autori", "Components by other authors"),
        t("driver di Linux, BusyBox, QEMU, GNUstep, LZFSE, ACPICA, librerie Rust, Limine, zstd, mingw-w64, firmware e i caratteri Inter e Montserrat", "Linux drivers, BusyBox, QEMU, GNUstep, LZFSE, ACPICA, Rust libraries, Limine, zstd, mingw-w64, firmware and the Inter and Montserrat typefaces"),
        t("Codice di Wolmuti OS", "Wolmuti OS code"),
        t("software libero, GNU GPL versione 2, senza garanzia", "free software, GNU GPL version 2, no warranty"),
        t("Programmi dello Store", "Store programs"),
        t("Li scegli e li installi tu, sotto la tua responsabilità, e arrivano da chi li pubblica (Ubuntu, Mozilla e i siti dei loro autori). Ognuno resta sotto la propria licenza: dopo l'installazione il testo è in /usr/share/doc, nella cartella con il nome del programma.", "You choose and install them, under your own responsibility, and they come from those who publish them (Ubuntu, Mozilla and their authors' sites). Each stays under its own licence: once installed, the text is in /usr/share/doc, in the folder with the program's name."),
    )
}
