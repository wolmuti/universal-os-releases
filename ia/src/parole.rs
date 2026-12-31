//! Dal testo ai numeri del modello e ritorno (BPE a byte, regole di Qwen3.5).

use crate::gguf::{rotto, Gguf};
use std::collections::HashMap;
use std::io::Result;

pub struct Parole {
    numero: HashMap<Vec<u8>, u32>,
    pub byte: Vec<Vec<u8>>,
    /// Coppia di pezzi -> (precedenza, pezzo unito).
    unioni: HashMap<(u32, u32), (u32, u32)>,
}

/// I file dei modelli scrivono ogni byte come una lettera visibile: questa e' la tabella inversa.
fn tabella() -> HashMap<char, u8> {
    let mut extra = 256;
    (0..=255u8)
        .map(|b| {
            let visibile = matches!(b, b'!'..=b'~' | 0xA1..=0xAC | 0xAE..=0xFF);
            let c = if visibile { b as u32 } else { extra += 1; extra - 1 };
            (char::from_u32(c).unwrap(), b)
        })
        .collect()
}

fn lettera(c: char) -> bool {
    // \p{M}: i segni che si combinano con la lettera prima
    c.is_alphabetic() || matches!(c as u32, 0x300..=0x36F | 0x1AB0..=0x1AFF | 0x20D0..=0x20FF)
}

/// Divide il testo in parole come fa il modello, prima di unire i pezzi.
fn dividi(s: &str) -> Vec<&str> {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    let ch = |i: usize| c.get(i).map(|x| x.1);
    let pos = |i: usize| c.get(i).map_or(s.len(), |x| x.0);
    let mut fuori = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let a = c[i].1;
        let mut j = i;
        if a == '\'' {
            let r: String = c[i + 1..].iter().take(2).map(|x| x.1.to_ascii_lowercase()).collect();
            if ["re", "ve", "ll"].contains(&r.as_str()) {
                j = i + 3;
            } else if r.starts_with(['s', 't', 'm', 'd']) {
                j = i + 2;
            }
        }
        if j == i {
            // [^\r\n\p{L}\p{N}]?[\p{L}\p{M}]+
            let k = if !lettera(a) && !a.is_numeric() && a != '\r' && a != '\n' { i + 1 } else { i };
            let mut e = k;
            while ch(e).is_some_and(lettera) {
                e += 1;
            }
            if e > k {
                j = e;
            }
        }
        if j == i && a.is_numeric() {
            j = i + 1;
        }
        if j == i {
            // " ?[^\s\p{L}\p{M}\p{N}]+[\r\n]*"
            let k = if a == ' ' { i + 1 } else { i };
            let mut e = k;
            while ch(e).is_some_and(|x| !x.is_whitespace() && !lettera(x) && !x.is_numeric()) {
                e += 1;
            }
            if e > k {
                while matches!(ch(e), Some('\r' | '\n')) {
                    e += 1;
                }
                j = e;
            }
        }
        if j == i {
            // \s*[\r\n]+ | \s+(?!\S) | \s+
            let mut e = i;
            let mut capo = None;
            while ch(e).is_some_and(char::is_whitespace) {
                if matches!(ch(e), Some('\r' | '\n')) {
                    capo = Some(e + 1);
                }
                e += 1;
            }
            j = match capo {
                Some(k) => k,
                None if e < c.len() && e - i > 1 => e - 1,
                None => e.max(i + 1),
            };
        }
        fuori.push(&s[pos(i)..pos(j)]);
        i = j;
    }
    fuori
}

impl Parole {
    pub fn leggi(g: &mut Gguf) -> Result<Parole> {
        let t = tabella();
        let dec = |s: &str| -> Vec<u8> {
            let mut v = Vec::with_capacity(s.len());
            for c in s.chars() {
                match t.get(&c) {
                    Some(b) => v.push(*b),
                    None => v.extend(c.encode_utf8(&mut [0; 4]).as_bytes()),
                }
            }
            v
        };
        let byte: Vec<Vec<u8>> = g.parole("tokenizer.ggml.tokens")?.iter().map(|s| dec(s)).collect();
        let numero: HashMap<_, _> = byte.iter().enumerate().map(|(i, b)| (b.clone(), i as u32)).collect();
        let mut unioni = HashMap::new();
        for (i, m) in g.parole("tokenizer.ggml.merges")?.iter().enumerate() {
            let (a, b) = m.split_once(' ').ok_or_else(|| rotto("unione non valida"))?;
            let (a, b) = (dec(a), dec(b));
            let ab = [a.as_slice(), &b].concat();
            if let (Some(x), Some(y), Some(z)) = (numero.get(&a), numero.get(&b), numero.get(&ab)) {
                unioni.insert((*x, *y), (i as u32, *z));
            }
        }
        Ok(Parole { numero, byte, unioni })
    }

    /// Un segno speciale come `<|im_start|>`.
    pub fn segno(&self, s: &str) -> Result<u32> {
        self.numero.get(s.as_bytes()).copied().ok_or_else(|| rotto("segno mancante"))
    }

    /// Il testo normale: i segni speciali scritti da qualcuno restano lettere qualunque.
    pub fn numeri(&self, s: &str) -> Vec<u32> {
        let mut fuori = Vec::new();
        for p in dividi(s) {
            let mut v: Vec<u32> = p.bytes().map(|b| self.numero[&vec![b]]).collect();
            while let Some((_, i, z)) = (1..v.len()).filter_map(|i| self.unioni.get(&(v[i - 1], v[i])).map(|u| (u.0, i, u.1))).min() {
                v[i - 1] = z;
                v.remove(i);
            }
            fuori.extend(v);
        }
        fuori
    }
}
