//! Lettura del file del modello (GGUF), a blocchi da 4 MiB: il file non sta mai due volte in memoria.

use crate::calcolo::{Mat, B};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Error, ErrorKind, Read, Result, Seek, SeekFrom};

pub enum Valore {
    N(f64),
    /// Testi ed elenchi di numeri si saltano: qui non servono.
    Altro,
    SS(Vec<String>),
}

struct Dove {
    forma: Vec<usize>,
    tipo: u32,
    inizio: u64,
}

pub struct Gguf {
    f: BufReader<File>,
    pub dati: HashMap<String, Valore>,
    tensori: HashMap<String, Dove>,
    base: u64,
}

pub fn rotto(s: &str) -> Error {
    Error::new(ErrorKind::InvalidData, s.to_string())
}

fn n<const K: usize>(f: &mut impl Read) -> Result<[u8; K]> {
    let mut b = [0; K];
    f.read_exact(&mut b)?;
    Ok(b)
}
fn u32_(f: &mut impl Read) -> Result<u32> {
    Ok(u32::from_le_bytes(n(f)?))
}
fn u64_(f: &mut impl Read) -> Result<u64> {
    Ok(u64::from_le_bytes(n(f)?))
}
fn testo(f: &mut impl Read) -> Result<String> {
    let l = u64_(f)?;
    if l > 1 << 24 {
        return Err(rotto("testo troppo lungo"));
    }
    let mut b = vec![0; l as usize];
    f.read_exact(&mut b)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}
fn numero(f: &mut impl Read, t: u32) -> Result<f64> {
    Ok(match t {
        0 | 7 => n::<1>(f)?[0] as f64,
        1 => n::<1>(f)?[0] as i8 as f64,
        2 => u16::from_le_bytes(n(f)?) as f64,
        3 => i16::from_le_bytes(n(f)?) as f64,
        4 => u32_(f)? as f64,
        5 => u32_(f)? as i32 as f64,
        6 => f32::from_le_bytes(n(f)?) as f64,
        10 => u64_(f)? as f64,
        11 => u64_(f)? as i64 as f64,
        12 => f64::from_le_bytes(n(f)?),
        _ => return Err(rotto("tipo sconosciuto")),
    })
}

/// Numero a 16 bit (mezza precisione) in 32 bit.
pub fn mezzo(h: u16) -> f32 {
    let (s, e, m) = ((h as u32 & 0x8000) << 16, (h >> 10) & 31, h as u32 & 0x3FF);
    match e {
        0 => f32::from_bits(s | (m as f32 * 2f32.powi(-24)).to_bits()),
        31 => f32::from_bits(s | 0x7F80_0000 | m << 13),
        _ => f32::from_bits(s | (e as u32 + 112) << 23 | m << 13),
    }
}

const BLOCCO: usize = 4 << 20;

impl Gguf {
    pub fn apri(p: &str) -> Result<Gguf> {
        let mut f = BufReader::with_capacity(1 << 20, File::open(p)?);
        if &n::<4>(&mut f)? != b"GGUF" || u32_(&mut f)? != 3 {
            return Err(rotto("non e' un modello GGUF versione 3"));
        }
        let (nt, nk) = (u64_(&mut f)?, u64_(&mut f)?);
        if nt > 100_000 || nk > 10_000 {
            return Err(rotto("intestazione non valida"));
        }
        let mut dati = HashMap::new();
        for _ in 0..nk {
            let k = testo(&mut f)?;
            let v = match u32_(&mut f)? {
                8 => {
                    testo(&mut f)?;
                    Valore::Altro
                },
                9 => {
                    let (t, q) = (u32_(&mut f)?, u64_(&mut f)?);
                    if q > 1 << 24 {
                        return Err(rotto("elenco troppo lungo"));
                    }
                    if t == 8 { Valore::SS((0..q).map(|_| testo(&mut f)).collect::<Result<_>>()?) } else {
                        for _ in 0..q {
                            numero(&mut f, t)?;
                        }
                        Valore::Altro
                    }
                }
                t => Valore::N(numero(&mut f, t)?),
            };
            dati.insert(k, v);
        }
        let mut tensori = HashMap::new();
        for _ in 0..nt {
            let k = testo(&mut f)?;
            let d = u32_(&mut f)?;
            if d > 4 {
                return Err(rotto("tensore non valido"));
            }
            let forma = (0..d).map(|_| u64_(&mut f).map(|x| x as usize)).collect::<Result<_>>()?;
            tensori.insert(k, Dove { forma, tipo: u32_(&mut f)?, inizio: u64_(&mut f)? });
        }
        let base = f.stream_position()?.next_multiple_of(32);
        Ok(Gguf { f, dati, tensori, base })
    }

    pub fn num(&self, k: &str) -> Result<f64> {
        match self.dati.get(k) {
            Some(Valore::N(x)) => Ok(*x),
            _ => Err(rotto(&format!("manca {k}"))),
        }
    }
    pub fn parole(&mut self, k: &str) -> Result<Vec<String>> {
        match self.dati.remove(k) {
            Some(Valore::SS(x)) => Ok(x),
            _ => Err(rotto(&format!("manca {k}"))),
        }
    }

    fn vai(&mut self, nome: &str, quanti: usize) -> Result<u32> {
        let d = self.tensori.get(nome).ok_or_else(|| rotto(&format!("manca {nome}")))?;
        if d.forma.iter().product::<usize>() != quanti {
            return Err(rotto(&format!("misura sbagliata: {nome}")));
        }
        let t = d.tipo;
        self.f.seek(SeekFrom::Start(self.base + d.inizio))?;
        Ok(t)
    }

    pub fn reali(&mut self, nome: &str, quanti: usize) -> Result<Vec<f32>> {
        Ok(match self.vai(nome, quanti)? {
            0 => {
                let mut b = vec![0; quanti * 4];
                self.f.read_exact(&mut b)?;
                b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()
            }
            1 => {
                let mut b = vec![0; quanti * 2];
                self.f.read_exact(&mut b)?;
                b.chunks_exact(2).map(|c| mezzo(u16::from_le_bytes([c[0], c[1]]))).collect()
            }
            _ => return Err(rotto(&format!("tipo non previsto: {nome}"))),
        })
    }

    pub fn matrice(&mut self, nome: &str, colonne: usize, righe: usize, letti: &mut dyn FnMut(usize)) -> Result<Mat> {
        if self.vai(nome, colonne * righe)? != 8 {
            return Err(rotto(&format!("servono pesi a 8 bit: {nome}")));
        }
        let blocchi = colonne * righe / B;
        let mut m = Mat { righe, colonne, pesi: Vec::with_capacity(blocchi * B), scale: Vec::with_capacity(blocchi) };
        let mut b = vec![0; (BLOCCO / (B + 2)).min(blocchi) * (B + 2)];
        while m.scale.len() < blocchi {
            let q = (blocchi - m.scale.len()).min(b.len() / (B + 2)) * (B + 2);
            self.f.read_exact(&mut b[..q])?;
            for c in b[..q].chunks_exact(B + 2) {
                m.scale.push(mezzo(u16::from_le_bytes([c[0], c[1]])));
                m.pesi.extend(c[2..].iter().map(|x| *x as i8));
            }
            letti(q);
        }
        Ok(m)
    }
}
