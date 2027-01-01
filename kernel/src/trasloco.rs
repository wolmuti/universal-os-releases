//! Passaggio da un altro computer: trova le cartelle personali (Documenti, Immagini, Musica, Video,
//! Scrivania, Scaricati) sul disco del vecchio computer, collegato via USB, o in una sua cartella di rete
//! aperta in Esplora, e le copia nelle cartelle di questo computer. Copia solo cio' che manca: si puo'
//! rifare senza doppioni. Programmi e impostazioni non si portano: solo i file.

use crate::vfs;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Nomi che le cartelle personali hanno su Windows, Mac e Linux nelle lingue piu' comuni, e dove vanno qui.
const KNOWN: &[(&str, &[&str])] = &[
    ("Documenti", &["documents", "documenti", "my documents", "documentos", "dokumente", "mes documents"]),
    ("Immagini", &["pictures", "immagini", "my pictures", "images", "imagens", "imágenes", "bilder", "photos"]),
    ("Musica", &["music", "musica", "my music", "musique", "música", "musik"]),
    ("Video", &["videos", "video", "my videos", "movies", "vidéos", "vídeos", "filmati"]),
    ("Scrivania", &["desktop", "scrivania", "bureau", "escritorio", "área de trabalho", "ambiente de trabalho", "schreibtisch"]),
    ("Scaricati", &["downloads", "scaricati", "download", "téléchargements", "transferências", "descargas"]),
];

/// Profili che non sono di una persona.
const NOBODY: &[&str] = &["public", "default", "default user", "all users", "shared", "guest", "lost+found", "pubblica", "defaultapppool"];

pub struct Source {
    /// «Mario su KINGSTON».
    pub label: String,
    /// (da, a, nome da mostrare).
    pub pairs: Vec<(String, String)>,
    pub names: Vec<String>,
}

fn look(base: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut pairs = Vec::new();
    let mut names = Vec::new();
    for e in vfs::with(|v| v.list(base)).unwrap_or_default() {
        if !e.is_dir {
            continue;
        }
        let low = e.name.to_lowercase();
        if let Some((to, _)) = KNOWN.iter().find(|(_, l)| l.contains(&low.as_str())) {
            let to = format!("/dati/{to}");
            // Due nomi per la stessa cartella (Documents e My Documents): basta il primo.
            if !pairs.iter().any(|(_, t): &(String, String)| *t == to) {
                pairs.push((vfs::join(base, &e.name), to));
                names.push(e.name);
            }
        }
    }
    (pairs, names)
}

/// Che cosa c'e' da portare: sui dischi esterni e nella cartella aperta in Esplora, se e' in rete.
pub fn find(open: &str) -> Vec<Source> {
    let mut roots: Vec<String> = crate::esterni::infos().into_iter().map(|d| format!("/esterni/{}", d.name)).collect();
    if open.starts_with("/rete/") && open.matches('/').count() >= 3 || open.starts_with("/condivise/") && open.len() > 11 {
        roots.push(open.into());
    }
    let mut out = Vec::new();
    for root in roots {
        let disk = root.rsplit('/').next().unwrap_or("").into();
        let mut add = |base: &str, who: Option<&str>| {
            let (pairs, names) = look(base);
            if !pairs.is_empty() {
                let label = match who {
                    Some(w) => crate::tf!("{} su {}", "{} on {}", w, disk),
                    None => String::clone(&disk),
                };
                out.push(Source { label, pairs, names });
            }
        };
        add(&root, None);
        for e in vfs::with(|v| v.list(&root)).unwrap_or_default() {
            if e.is_dir && matches!(e.name.to_lowercase().as_str(), "users" | "home" | "documents and settings" | "utenti") {
                let people = vfs::join(&root, &e.name);
                for p in vfs::with(|v| v.list(&people)).unwrap_or_default() {
                    if p.is_dir && !p.name.starts_with('.') && !NOBODY.contains(&p.name.to_lowercase().as_str()) {
                        add(&vfs::join(&people, &p.name), Some(&p.name));
                    }
                }
            }
        }
    }
    out
}

/// Comincia a copiare: va avanti da sola mentre si lavora.
pub fn start(s: &Source) -> Result<(), &'static str> {
    for (_, to) in &s.pairs {
        if !vfs::with(|v| v.exists(to)) {
            vfs::with(|v| v.mkdir(to))?;
        }
    }
    crate::copia::sync(s.pairs.clone(), false)
}
