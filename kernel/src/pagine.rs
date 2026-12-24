//! Pagine incluse nel sistema, da leggere nel Navigatore anche senza Internet: manuale, avviso
//! legale e licenze open source.

use crate::lingua::{en, t};
use alloc::format;
use alloc::string::String;

/// Nome completo e dicitura: compaiono insieme ovunque ci sia il nome del sistema.
pub const BRAND: &str = "Universal OS by wolmuti";
pub fn tag() -> &'static str {
    t("beta, solo per studio e test", "beta, for study and testing only")
}

const LICENCE: &str = include_str!("../../LICENZA.txt");
/// Licenze di cio' che sta nel nucleo, compresse (tools/licenze.py nucleo).
static KERNEL_LICENCES: &[u8] = include_bytes!("licenze.zst");
const MANUAL_IT: &str = include_str!("../testi/manuale.it.html");
const MANUAL_EN: &str = include_str!("../testi/manuale.en.html");

pub enum Text {
    Html(String),
    Plain(String),
}

pub fn get(url: &str) -> Option<Text> {
    let page = url.split('#').next()?;
    Some(match page {
        "about:manuale" => Text::Html(MANUAL_IT.replace("{versione}", env!("CARGO_PKG_VERSION"))),
        "about:manual" => Text::Html(MANUAL_EN.replace("{versione}", env!("CARGO_PKG_VERSION"))),
        "about:licenze" => Text::Html(licences()),
        "about:licenze-nucleo" => {
            let len = u32::from_le_bytes(KERNEL_LICENCES[..4].try_into().ok()?) as usize;
            Text::Plain(String::from_utf8(crate::image::unpack(&KERNEL_LICENCES[4..], len)?).ok()?)
        }
        "about:avviso" => Text::Html(notice()),
        _ => return None,
    })
}

/// La licenza del nostro codice, nella lingua scelta.
fn notice() -> String {
    let at = LICENCE.match_indices("Universal OS by wolmuti\n").nth(1).map_or(0, |x| x.0);
    let text = if en() { &LICENCE[at..] } else { &LICENCE[..at] };
    let title = t("Avviso legale", "Legal notice");
    let mut s = format!("<html><head><title>{title}</title></head><body><h1>{title}</h1>");
    for p in text.trim().split("\n\n") {
        s += &format!("<p>{}</p>", p.replace('\n', "<br>"));
    }
    s + &format!("<p><a href=\"about:licenze\">{}</a></p></body></html>", t("Licenze open source dei programmi inclusi", "Open source licences of the included programs"))
}

fn licences() -> String {
    let title = t("Licenze open source", "Open source licences");
    let list = if en() { "/usr/share/licenze/en.html" } else { "/usr/share/licenze/it.html" };
    let apps = if crate::fs::lookup(list).is_some() {
        format!(
            "<li><a href=\"{list}\">{}</a>: {}</li>",
            t("Programmi e librerie della raccolta", "Programs and libraries of the collection"),
            t("Firefox, LibreOffice, VLC, Wine e tutti gli altri, uno per uno, con versione, licenza, testo completo e sorgenti", "Firefox, LibreOffice, VLC, Wine and all the others, one by one, with version, licence, full text and source code")
        )
    } else {
        String::new()
    };
    format!(
        "<html><head><title>{title}</title></head><body><h1>{title}</h1><p>{}</p><ul>{apps}<li><a href=\"about:licenze-nucleo\">{}</a>: {}</li><li><a href=\"about:avviso\">{}</a>: {}</li></ul><h2>{}</h2><p>{}</p></body></html>",
        t("Universal OS by wolmuti include il lavoro di molte persone, distribuito con licenze open source. Qui trovi i testi completi, leggibili anche senza Internet.", "Universal OS by wolmuti includes the work of many people, distributed under open source licences. Here are the full texts, readable without Internet too."),
        t("Componenti del nucleo", "Kernel components"),
        t("librerie Rust, Limine, zstd e il carattere Inter", "Rust libraries, Limine, zstd and the Inter typeface"),
        t("Codice di Universal OS", "Universal OS code"),
        t("licenza di studio e prova, senza garanzia", "study and testing licence, no warranty"),
        t("Codice sorgente", "Source code"),
        t("Per ogni componente l'elenco indica dove si trovano i sorgenti della versione inclusa. Puoi anche chiederli, gratis, a support@wolmuti.com.", "For every component the list says where to find the source code of the included version. You can also ask for it, free of charge, at support@wolmuti.com."),
    )
}
