//! SDP: che cosa sa fare un dispositivo Bluetooth classico, e che cosa sappiamo fare noi.

use alloc::vec::Vec;

/// Un elemento: tipo (0 vuoto, 1 intero, 3 UUID, 4 testo, 6 e 7 elenchi) e contenuto.
fn item<'a>(b: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let h = *b.first()?;
    let (head, n): (usize, usize) = match h & 7 {
        _ if h == 0 => (1, 0),
        s @ 0..=4 => (1, 1usize << s),
        5 => (2, *b.get(1)? as usize),
        6 => (3, u16::from_be_bytes([*b.get(1)?, *b.get(2)?]) as usize),
        _ => (5, u32::from_be_bytes(b.get(1..5)?.try_into().ok()?) as usize),
    };
    let v = b.get(head..head.checked_add(n)?)?;
    *b = &b[head + n..];
    Some((h >> 3, v))
}

fn num(v: &[u8]) -> u32 {
    v.iter().take(4).fold(0, |a, b| a << 8 | *b as u32)
}

const BASE: [u8; 12] = [0, 0, 0x10, 0, 0x80, 0, 0, 0x80, 0x5F, 0x9B, 0x34, 0xFB];
fn uuid(v: &[u8]) -> Option<u32> {
    match v.len() {
        2 | 4 => Some(num(v)),
        16 if v[4..] == BASE => Some(num(v)),
        _ => None,
    }
}

/// Gli UUID che compaiono, a qualunque profondita'.
fn uuids(mut b: &[u8], out: &mut Vec<u32>, depth: u8) {
    while let Some((k, v)) = item(&mut b) {
        match k {
            3 => out.extend(uuid(v)),
            6 | 7 if depth < 8 => uuids(v, out, depth + 1),
            _ => {}
        }
    }
}

fn wrap(kind: u8, b: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    if b.len() < 256 {
        v.extend_from_slice(&[kind << 3 | 5, b.len() as u8]);
    } else {
        v.push(kind << 3 | 6);
        v.extend_from_slice(&(b.len() as u16).to_be_bytes());
    }
    v.extend_from_slice(b);
    v
}
fn list(l: &[Vec<u8>]) -> Vec<u8> {
    wrap(6, &l.concat())
}
fn id(v: u16) -> Vec<u8> {
    let [a, b] = v.to_be_bytes();
    alloc::vec![0x19, a, b]
}
fn n16(v: u16) -> Vec<u8> {
    let [a, b] = v.to_be_bytes();
    alloc::vec![0x09, a, b]
}

// ---------------- le nostre domande ----------------

/// Una domanda in corso: tutti gli attributi dei servizi di una classe.
pub struct Ask {
    class: u16,
    tid: u16,
    got: Vec<u8>,
}

impl Ask {
    pub fn new(class: u16) -> Ask {
        Ask { class, tid: 1, got: Vec::new() }
    }
    pub fn request(&self, more: &[u8]) -> Vec<u8> {
        let mut b = list(&[id(self.class)]);
        b.extend_from_slice(&[2, 0x90]);
        b.extend(list(&[alloc::vec![0x0A, 0, 0, 0xFF, 0xFF]]));
        b.push(more.len() as u8);
        b.extend_from_slice(more);
        pdu(6, self.tid, &b)
    }
    /// Ok(None): e' finita; Ok(Some): la domanda successiva.
    pub fn answer(&mut self, p: &[u8]) -> Result<Option<Vec<u8>>, ()> {
        if p.len() < 7 || p[0] != 7 {
            return Err(());
        }
        let n = u16::from_be_bytes([p[5], p[6]]) as usize;
        self.got.extend_from_slice(p.get(7..7 + n).ok_or(())?);
        let more = p.get(8 + n..8 + n + *p.get(7 + n).ok_or(())? as usize).ok_or(())?;
        if more.is_empty() || self.got.len() > 20_000 {
            return Ok(None);
        }
        self.tid += 1;
        Ok(Some(self.request(more)))
    }
    fn records(&self) -> Vec<&[u8]> {
        let mut out = Vec::new();
        let mut b = &self.got[..];
        if let Some((6, mut all)) = item(&mut b) {
            while let Some((6, r)) = item(&mut all) {
                out.push(r);
            }
        }
        out
    }
    pub fn found(&self) -> bool {
        !self.records().is_empty()
    }
    /// La descrizione dei rapporti di un mouse o di una tastiera.
    pub fn reports(&self) -> Option<Vec<u8>> {
        self.records().into_iter().find_map(|r| {
            let (_, v) = attributes(r).into_iter().find(|a| a.0 == 0x0206)?;
            let mut v = v;
            let (6, mut l) = item(&mut v)? else { return None };
            while let Some((6, mut one)) = item(&mut l) {
                let kind = item(&mut one)?;
                let text = item(&mut one)?;
                if num(kind.1) == 0x22 {
                    return Some(text.1.to_vec());
                }
            }
            None
        })
    }
}

/// Numero e valore (intero, con la sua testa) degli attributi di un servizio.
fn attributes(mut r: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    while let Some((1, n)) = item(&mut r) {
        let all = r;
        if item(&mut r).is_none() {
            break;
        }
        out.push((num(n) as u16, &all[..all.len() - r.len()]));
    }
    out
}

fn pdu(kind: u8, tid: u16, b: &[u8]) -> Vec<u8> {
    let mut v = alloc::vec![kind];
    v.extend_from_slice(&tid.to_be_bytes());
    v.extend_from_slice(&(b.len() as u16).to_be_bytes());
    v.extend_from_slice(b);
    v
}

// ---------------- le nostre risposte ----------------

/// Noi mandiamo suono (A2DP) e ci facciamo comandare dai tasti delle cuffie (AVRCP).
fn ours() -> [Vec<(u16, Vec<u8>)>; 2] {
    let one = |handle: u16, class: u16, psm: u16, version: u16, profile: u16, pv: u16, name: &str| {
        alloc::vec![
            (0u16, alloc::vec![0x0A, 0, 1, (handle >> 8) as u8, handle as u8]),
            (1, list(&[id(class)])),
            (4, list(&[list(&[id(0x0100), n16(psm)]), list(&[id(psm), n16(version)])])),
            (5, list(&[id(0x1002)])),
            (9, list(&[list(&[id(profile), n16(pv)])])),
            (0x0100, wrap(4, name.as_bytes())),
            (0x0311, n16(1)),
        ]
    };
    [one(1, 0x110A, 25, 0x0103, 0x110D, 0x0103, "Universal OS"), one(2, 0x110C, 23, 0x0104, 0x110E, 0x0105, "Universal OS")]
}

/// Risponde a una domanda sui nostri servizi.
pub fn serve(p: &[u8], mtu: usize) -> Option<Vec<u8>> {
    let tid = u16::from_be_bytes([*p.get(1)?, *p.get(2)?]);
    let bad = |code: u16| Some(pdu(1, tid, &code.to_be_bytes()));
    let mut b = p.get(5..)?;
    let kind = p[0];
    let all = ours();
    let mut pick: Vec<&Vec<(u16, Vec<u8>)>> = Vec::new();
    if kind == 4 {
        let h = num(b.get(..4)?);
        b = &b[4..];
        let Some(r) = all.iter().find(|r| num(&r[0].1[1..]) == h) else { return bad(2) };
        pick.push(r);
    } else if kind == 2 || kind == 6 {
        let (_, want) = item(&mut b)?;
        let mut w = Vec::new();
        uuids(want, &mut w, 0);
        for r in &all {
            let mut have = Vec::new();
            r.iter().for_each(|a| uuids(&a.1, &mut have, 0));
            if !w.is_empty() && w.iter().all(|u| have.contains(u)) {
                pick.push(r);
            }
        }
    } else {
        return bad(3);
    }
    let most = u16::from_be_bytes([*b.first()?, *b.get(1)?]) as usize;
    b = &b[2..];
    if kind == 2 {
        let mut o = Vec::from((pick.len() as u16).to_be_bytes());
        o.extend_from_slice(&(pick.len() as u16).to_be_bytes());
        pick.iter().for_each(|r| o.extend_from_slice(&r[0].1[1..]));
        o.push(0);
        return Some(pdu(3, tid, &o));
    }
    // Gli attributi chiesti: numeri singoli o intervalli.
    let (_, mut l) = item(&mut b)?;
    let mut spans = Vec::new();
    while let Some((_, v)) = item(&mut l) {
        spans.push(if v.len() == 4 { (num(&v[..2]) as u16, num(&v[2..]) as u16) } else { (num(v) as u16, num(v) as u16) });
    }
    let recs: Vec<Vec<u8>> = pick.iter().map(|r| wrap(6, &r.iter().filter(|a| spans.iter().any(|s| (s.0..=s.1).contains(&a.0))).flat_map(|a| [n16(a.0), a.1.clone()].concat()).collect::<Vec<u8>>())).collect();
    let full = if kind == 4 { recs.concat() } else { list(&recs) };
    let from = if b.first() == Some(&2) { u16::from_be_bytes([*b.get(1)?, *b.get(2)?]) as usize } else { 0 };
    if from > full.len() {
        return bad(5);
    }
    let end = full.len().min(from + most.min(mtu.max(48) - 12));
    let mut o = Vec::from(((end - from) as u16).to_be_bytes());
    o.extend_from_slice(&full[from..end]);
    if end < full.len() {
        o.push(2);
        o.extend_from_slice(&(end as u16).to_be_bytes());
    } else {
        o.push(0);
    }
    Some(pdu(kind + 1, tid, &o))
}
