//! Mouse e tastiere Bluetooth a basso consumo (HID over GATT), dal lato del computer.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// Cio' che serve per capire i rapporti: la descrizione, e per ogni maniglia il numero del
/// rapporto e l'interruttore dei suoi avvisi.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Map {
    pub desc: Vec<u8>,
    pub reports: Vec<(u16, u8, u16)>,
}

enum Ask {
    Mtu,
    Service(u16),
    /// Caratteristiche: da, fino a.
    Chars(u16, u16),
    /// Un pezzo della descrizione dei rapporti.
    Desc(u16),
    /// I descrittori di un rapporto (il suo posto nell'elenco): da, fino a.
    Near(usize, u16, u16),
    /// Il numero del rapporto.
    Number(usize, u16),
    On(u16),
}

#[derive(Default)]
struct Report {
    value: u16,
    end: u16,
    number: u8,
    kind: u8,
    switch: u16,
}

pub struct Gatt {
    todo: VecDeque<Ask>,
    mtu: usize,
    chars: Vec<(u16, u16, u16)>,
    found: Vec<Report>,
    part: Vec<u8>,
    pub map: Map,
    /// Si puo' usare; `fresh`: la descrizione e' appena stata letta e va ricordata.
    pub ready: bool,
    pub fresh: bool,
    pub failed: bool,
    waiting: bool,
}

pub enum Said {
    Nothing,
    Send(Vec<u8>),
    /// Un rapporto, con il suo numero davanti se ne ha uno.
    Report(Vec<u8>),
}

fn w(a: u16) -> [u8; 2] {
    a.to_le_bytes()
}
fn at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

impl Gatt {
    /// Con una descrizione gia' nota si comincia subito.
    pub fn new(known: Option<Map>) -> Gatt {
        let ready = known.is_some();
        let mut todo = VecDeque::from([Ask::Mtu]);
        match &known {
            // Alcuni dispositivi dimenticano a chi mandare gli avvisi: si riaccendono ogni volta.
            Some(m) => todo.extend(m.reports.iter().filter(|r| r.2 != 0).map(|r| Ask::On(r.2))),
            None => todo.push_back(Ask::Service(1)),
        }
        Gatt { todo, mtu: 23, chars: Vec::new(), found: Vec::new(), part: Vec::new(), map: known.unwrap_or_default(), ready, fresh: false, failed: false, waiting: false }
    }

    /// La prossima domanda, se non se ne aspetta una.
    pub fn next(&mut self) -> Option<Vec<u8>> {
        if self.waiting {
            return None;
        }
        let r = match self.todo.front()? {
            Ask::Mtu => [&[2][..], &w(247)].concat(),
            Ask::Service(a) => [&[6][..], &w(*a), &w(0xFFFF), &w(0x2800), &w(0x1812)].concat(),
            Ask::Chars(a, b) => [&[8][..], &w(*a), &w(*b), &w(0x2803)].concat(),
            Ask::Desc(h) if self.part.is_empty() => [&[0x0A][..], &w(*h)].concat(),
            Ask::Desc(h) => [&[0x0C][..], &w(*h), &w(self.part.len() as u16)].concat(),
            Ask::Near(_, a, b) => [&[4][..], &w(*a), &w(*b)].concat(),
            Ask::Number(_, h) => [&[0x0A][..], &w(*h)].concat(),
            Ask::On(h) => [&[0x12][..], &w(*h), &w(1)].concat(),
        };
        self.waiting = true;
        Some(r)
    }

    pub fn hear(&mut self, b: &[u8]) -> Said {
        let Some(op) = b.first() else { return Said::Nothing };
        match op {
            0x1B | 0x1D => {
                let h = at(b, 1);
                let r = self.map.reports.iter().find(|r| r.0 == h).map(|r| {
                    let mut v = Vec::new();
                    if r.1 != 0 {
                        v.push(r.1);
                    }
                    v.extend_from_slice(&b[3.min(b.len())..]);
                    v
                });
                return match r {
                    Some(v) if self.ready => Said::Report(v),
                    _ if *op == 0x1D => Said::Send(alloc::vec![0x1E]),
                    _ => Said::Nothing,
                };
            }
            // Le domande del dispositivo: non abbiamo servizi da offrirgli.
            2 => return Said::Send([&[3][..], &w(247)].concat()),
            4 | 6 | 8 | 0x0A | 0x0C | 0x0E | 0x10 | 0x12 | 0x16 | 0x18 | 0x20 => return Said::Send([&[1, *op][..], &w(at(b, 1)), &[0x0A]].concat()),
            1 | 3 | 5 | 7 | 9 | 0x0B | 0x0D | 0x13 if self.waiting => {}
            _ => return Said::Nothing,
        }
        self.waiting = false;
        let Some(q) = self.todo.pop_front() else { return Said::Nothing };
        let ok = *op != 1;
        match q {
            Ask::Mtu if ok => self.mtu = (at(b, 1) as usize).clamp(23, 247),
            Ask::Service(_) => {
                if ok {
                    let mut end = 0;
                    for g in b[1..].chunks_exact(4) {
                        end = at(g, 2);
                        self.todo.push_back(Ask::Chars(at(g, 0), end));
                    }
                    if end != 0 && end != 0xFFFF {
                        self.todo.push_front(Ask::Service(end + 1));
                    }
                } else if self.todo.is_empty() {
                    self.failed = true;
                }
            }
            Ask::Chars(_, end) if ok => {
                let n = b.get(1).copied().unwrap_or(0).max(1) as usize;
                let mut last = end;
                for c in b[2.min(b.len())..].chunks_exact(n) {
                    last = at(c, 0);
                    if n == 7 {
                        self.chars.push((last, at(c, 3), at(c, 5)));
                    } else {
                        self.chars.push((last, at(c, 3), 0));
                    }
                }
                self.todo.push_front(if last < end { Ask::Chars(last + 1, end) } else { Ask::Chars(1, 0) });
                if last >= end {
                    self.todo.pop_front();
                    self.list(end);
                }
            }
            Ask::Chars(_, end) => self.list(end),
            Ask::Desc(h) => {
                let k = b.len() - 1;
                if ok {
                    self.part.extend_from_slice(&b[1..]);
                }
                if ok && k == self.mtu - 1 && self.part.len() < 4096 {
                    self.todo.push_front(Ask::Desc(h));
                } else {
                    // Piu' servizi HID (tastiera e mouse insieme): le descrizioni si mettono in fila.
                    self.map.desc.append(&mut self.part);
                }
            }
            Ask::Near(i, _, end) if ok => {
                let n = if b.get(1) == Some(&1) { 4 } else { 18 };
                let mut last = end;
                for d in b[2.min(b.len())..].chunks_exact(n) {
                    last = at(d, 0);
                    match (n, at(d, 2)) {
                        (4, 0x2902) => self.found[i].switch = last,
                        (4, 0x2908) => self.todo.push_front(Ask::Number(i, last)),
                        _ => {}
                    }
                }
                if last < end {
                    self.todo.push_front(Ask::Near(i, last + 1, end));
                }
            }
            Ask::Number(i, _) if ok && b.len() >= 3 => (self.found[i].number, self.found[i].kind) = (b[1], b[2]),
            _ => {}
        }
        if self.todo.is_empty() && !self.ready && !self.failed {
            self.settle();
        }
        Said::Nothing
    }

    /// Finito l'elenco di un servizio: la descrizione, poi i rapporti.
    fn list(&mut self, end: u16) {
        let l = core::mem::take(&mut self.chars);
        for (i, c) in l.iter().enumerate() {
            let stop = l.get(i + 1).map_or(end, |n| n.0 - 1);
            match c.2 {
                0x2A4B => self.todo.push_back(Ask::Desc(c.1)),
                0x2A4D => {
                    self.found.push(Report { value: c.1, end: stop, kind: 1, ..Default::default() });
                    if c.1 < stop {
                        self.todo.push_back(Ask::Near(self.found.len() - 1, c.1 + 1, stop));
                    }
                }
                _ => {}
            }
        }
    }

    fn settle(&mut self) {
        if self.map.desc.is_empty() {
            self.failed = true;
            return;
        }
        for r in self.found.iter().filter(|r| r.kind == 1 && r.value <= r.end) {
            self.map.reports.push((r.value, r.number, r.switch));
            if r.switch != 0 {
                self.todo.push_back(Ask::On(r.switch));
            }
        }
        (self.ready, self.fresh) = (true, true);
    }
}
