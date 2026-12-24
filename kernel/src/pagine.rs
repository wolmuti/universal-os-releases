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
/// Licenze di cio' che sta nel nucleo, compresse (tools/licenze.py).
static KERNEL_LICENCES: &[u8] = include_bytes!("licenze.zst");
const GPL: &str = include_str!("../testi/gpl-2.txt");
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
        "about:gpl" => Text::Plain(GPL.into()),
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
    s + &format!("<p><a href=\"about:gpl\">{}</a> - <a href=\"about:licenze\">{}</a></p></body></html>", t("Testo della GNU GPL versione 2", "Text of the GNU GPL version 2"), t("Licenze open source dei componenti", "Open source licences of the components"))
}

fn licences() -> String {
    let title = t("Licenze open source", "Open source licences");
    format!(
        "<html><head><title>{title}</title></head><body><h1>{title}</h1><p>{}</p><ul><li><a href=\"about:licenze-nucleo\">{}</a>: {}</li><li><a href=\"about:avviso\">{}</a>: {}</li><li><a href=\"about:gpl\">GNU GPL 2</a></li></ul><h2>{}</h2><p>{}</p></body></html>",
        t("Universal OS by wolmuti non contiene programmi di altri: browser, ufficio e tutto il resto li scarichi tu dallo Store. Dentro il sistema ci sono solo alcune librerie e un carattere con licenze open source: qui trovi i testi completi, leggibili anche senza Internet.", "Universal OS by wolmuti contains no programs by others: browser, office and everything else you download yourself from the Store. Inside the system there are only some libraries and a typeface under open source licences: here are the full texts, readable without Internet too."),
        t("Componenti di altri autori", "Components by other authors"),
        t("librerie Rust, Limine, zstd, mingw-w64 e il carattere Inter", "Rust libraries, Limine, zstd, mingw-w64 and the Inter typeface"),
        t("Codice di Universal OS", "Universal OS code"),
        t("software libero, GNU GPL versione 2, senza garanzia", "free software, GNU GPL version 2, no warranty"),
        t("Programmi dello Store", "Store programs"),
        t("Li scegli e li installi tu, sotto la tua responsabilità, e arrivano da chi li pubblica (Ubuntu, Mozilla e i siti dei loro autori). Ognuno resta sotto la propria licenza: dopo l'installazione il testo è in /usr/share/doc, nella cartella con il nome del programma.", "You choose and install them, under your own responsibility, and they come from those who publish them (Ubuntu, Mozilla and their authors' sites). Each stays under its own licence: once installed, the text is in /usr/share/doc, in the folder with the program's name."),
    )
}
