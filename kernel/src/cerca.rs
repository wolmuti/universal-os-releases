//! Ricerca dei file per nome e, nei file di testo, per contenuto. Procede a piccoli passi.

use crate::vfs::{self, VEntry};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use spin::Mutex;

/// Oltre questa grandezza un file di testo si cerca solo per nome.
const READ: u64 = 512 << 10;
const MOST: usize = 500;

struct Search {
    root: String,
    words: Vec<String>,
    /// Cartelle da guardare, relative alla radice.
    todo: Vec<String>,
    /// File di testo di cui guardare il contenuto.
    texts: Vec<VEntry>,
    found: Vec<VEntry>,
    seen: usize,
}

static NOW: Mutex<Option<Search>> = Mutex::new(None);

pub fn start(root: &str, what: &str) {
    let words: Vec<String> = what.to_lowercase().split_whitespace().map(|s| s.to_string()).collect();
    *NOW.lock() = (!words.is_empty()).then(|| Search { root: root.into(), words, todo: alloc::vec![String::new()], texts: Vec::new(), found: Vec::new(), seen: 0 });
}

pub fn cancel() {
    *NOW.lock() = None;
}

pub fn busy() -> bool {
    NOW.lock().is_some()
}

fn is_text(name: &str) -> bool {
    matches!(name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str(), "txt" | "md" | "csv" | "htm" | "html" | "log" | "ini" | "json" | "xml" | "rtf" | "srt" | "py" | "c" | "h" | "js" | "css" | "sh")
}

/// I risultati trovati finora e quanti file si sono guardati; `true` quando e' finita.
/// Le voci hanno come nome il percorso a partire dalla cartella di partenza.
pub fn tick() -> Option<(String, Vec<VEntry>, usize, bool)> {
    let mut g = NOW.lock();
    let s = g.as_mut()?;
    let end = crate::interrupts::uptime_ms() + 20;
    while crate::interrupts::uptime_ms() < end && s.found.len() < MOST {
        if let Some(d) = s.todo.pop() {
            for mut e in vfs::with(|v| v.list(&vfs::join(&s.root, &d))).unwrap_or_default() {
                if e.name.starts_with('.') {
                    continue;
                }
                s.seen += 1;
                let low = e.name.to_lowercase();
                if !d.is_empty() {
                    e.name = alloc::format!("{d}/{}", e.name);
                }
                if e.is_dir && e.name.matches('/').count() < 12 {
                    s.todo.push(e.name.clone());
                }
                if s.words.iter().all(|w| low.contains(w.as_str())) {
                    s.found.push(e);
                } else if !e.is_dir && e.size <= READ && is_text(&low) {
                    s.texts.push(e);
                }
            }
        } else if let Some(e) = s.texts.pop() {
            let text = vfs::with(|v| v.read(&vfs::join(&s.root, &e.name))).map(|b| String::from_utf8_lossy(&b).to_lowercase()).unwrap_or_default();
            if s.words.iter().all(|w| text.contains(w.as_str())) {
                s.found.push(e);
            }
        } else {
            break;
        }
    }
    let done = s.todo.is_empty() && s.texts.is_empty() || s.found.len() >= MOST;
    let r = (s.root.clone(), s.found.clone(), s.seen, done);
    if done {
        *g = None;
    }
    Some(r)
}
