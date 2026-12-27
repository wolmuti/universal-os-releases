//! AVDTP: il suono verso cuffie e casse Bluetooth. Noi siamo la sorgente, con il solo SBC.

use super::sbc::{FRAME, Sbc};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// Appena collegati: si lascia un momento a loro per cominciare.
    Wait(u64),
    Discover,
    Ask,
    Set,
    Open,
    /// Aperto: si aspetta il secondo canale.
    Media,
    Ready,
    Starting(u64),
    Playing,
    Pausing,
    Dead,
}

pub struct Sound {
    step: Step,
    tid: u8,
    /// Uscite dell'altra parte ancora da guardare, e quella scelta.
    seps: Vec<u8>,
    their: u8,
    sbc: Option<Sbc>,
    pool: u8,
    /// Il secondo canale spetta a noi (vero) o a loro.
    pub call: bool,
    pub media: Option<(u8, usize)>,
    seq: u16,
    stamp: u32,
    pcm: Vec<i16>,
    frames: Vec<u8>,
    count: u8,
    quiet: u64,
}

/// Le nostre capacita' (48 kHz, stereo o stereo unito, 16 blocchi, 8 bande, loudness).
const CAPS: [u8; 10] = [1, 0, 7, 6, 0, 0, 0x11, 0x15, 2, 53];

impl Sound {
    /// `we`: abbiamo chiamato noi.
    pub fn new(we: bool, now: u64) -> Sound {
        Sound { step: Step::Wait(now + if we { 0 } else { 1500 }), tid: 0, seps: Vec::new(), their: 0, sbc: None, pool: 0, call: false, media: None, seq: 0, stamp: 0, pcm: Vec::new(), frames: Vec::new(), count: 0, quiet: 0 }
    }
    pub fn ready(&self) -> bool {
        self.media.is_some() && matches!(self.step, Step::Ready | Step::Starting(_) | Step::Playing | Step::Pausing)
    }
    pub fn playing(&self) -> bool {
        self.step == Step::Playing && self.media.is_some()
    }
    pub fn failed(&self) -> bool {
        self.step == Step::Dead
    }
    fn ask(&mut self, signal: u8, d: &[u8]) -> Vec<u8> {
        self.tid = (self.tid + 1) & 15;
        [&[self.tid << 4, signal][..], d].concat()
    }

    /// Ogni tanto: la prossima mossa sul canale dei comandi.
    pub fn tick(&mut self, now: u64) -> Option<Vec<u8>> {
        match self.step {
            Step::Wait(t) if now >= t => {
                self.step = Step::Discover;
                Some(self.ask(1, &[]))
            }
            Step::Starting(t) if now > t + 5000 => {
                self.step = Step::Ready;
                None
            }
            // Silenzio da un po': le cuffie possono riposare.
            Step::Playing if self.quiet != 0 && now > self.quiet + 4000 => {
                self.step = Step::Pausing;
                self.quiet = 0;
                let t = self.their << 2;
                Some(self.ask(9, &[t]))
            }
            _ => None,
        }
    }

    /// C'e' qualcosa da suonare.
    pub fn wake(&mut self, now: u64) -> Option<Vec<u8>> {
        self.quiet = 0;
        if self.step != Step::Ready || self.media.is_none() {
            return None;
        }
        self.step = Step::Starting(now);
        let t = self.their << 2;
        Some(self.ask(7, &[t]))
    }
    /// Non c'e' piu' niente da suonare.
    pub fn idle(&mut self, now: u64) {
        if self.quiet == 0 {
            self.quiet = now;
        }
    }

    pub fn opened(&mut self, ch: u8, mtu: usize) {
        self.media = Some((ch, mtu));
        self.call = false;
        if self.step == Step::Media {
            self.step = Step::Ready;
        }
    }

    fn agree(&mut self, caps: &[u8]) -> bool {
        // SBC: frequenze e canali, blocchi e bande, quantita' minima e massima.
        let mut b = caps;
        while b.len() >= 2 {
            let n = b[1] as usize;
            let Some(v) = b.get(2..2 + n) else { break };
            if b[0] == 7 && n >= 6 && v[0] >> 4 == 0 && v[1] == 0 && v[2] & 0x10 != 0 && v[2] & 1 != 0 && v[3] & 0x10 != 0 && v[3] & 4 != 0 && v[3] & 1 != 0 {
                self.pool = v[5].min(51).max(v[4]);
                return true;
            }
            b = &b[2 + n..];
        }
        false
    }
    fn begin(&mut self) {
        self.sbc = Some(Sbc::new(self.pool));
        (self.seq, self.stamp, self.count) = (1, 0, 0);
        self.pcm.clear();
        self.frames.clear();
    }

    /// Un comando o una risposta; torna cio' che va mandato.
    pub fn hear(&mut self, b: &[u8], now: u64) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if b.len() < 2 || b[0] & 0x0C != 0 {
            return out;
        }
        let (tid, signal, d) = (b[0] & 0xF0, b[1] & 0x3F, &b[2..]);
        if b[0] & 3 == 0 {
            self.asked(tid, signal, d, now, &mut out);
            return out;
        }
        if tid >> 4 != self.tid {
            return out;
        }
        let ok = b[0] & 3 == 2;
        match (signal, self.step) {
            (1, Step::Discover) if ok => {
                self.seps = d.chunks_exact(2).filter(|s| s[0] & 2 == 0 && s[1] >> 4 == 0 && s[1] & 8 != 0).map(|s| s[0] >> 2).collect();
                self.look(&mut out);
            }
            (2, Step::Ask) => {
                if ok && self.agree(d) {
                    self.step = Step::Set;
                    let (t, p) = (self.their << 2, self.pool);
                    out.push(self.ask(3, &[t, 1 << 2, 1, 0, 7, 6, 0, 0, 0x11, 0x15, 2, p]));
                } else {
                    self.look(&mut out);
                }
            }
            (3, Step::Set) if ok => {
                self.step = Step::Open;
                let t = self.their << 2;
                out.push(self.ask(6, &[t]));
            }
            (3, Step::Set) => self.look(&mut out),
            (6, Step::Open) if ok => {
                self.step = if self.media.is_some() { Step::Ready } else { Step::Media };
                self.call = self.media.is_none();
                self.begin();
            }
            (7, Step::Starting(_)) => {
                self.step = if ok { Step::Playing } else { Step::Ready };
                self.begin();
            }
            (9, Step::Pausing) => self.step = Step::Ready,
            _ if !ok && !matches!(self.step, Step::Ready | Step::Playing) => self.step = Step::Dead,
            _ => {}
        }
        out
    }

    fn look(&mut self, out: &mut Vec<Vec<u8>>) {
        match self.seps.pop() {
            Some(s) => {
                self.step = Step::Ask;
                self.their = s;
                out.push(self.ask(2, &[s << 2]));
            }
            None => self.step = Step::Dead,
        }
    }

    /// Fanno loro: ci scelgono, ci aprono, ci fermano.
    fn asked(&mut self, tid: u8, signal: u8, d: &[u8], now: u64, out: &mut Vec<Vec<u8>>) {
        let yes = |d: &[u8]| [&[tid | 2, signal][..], d].concat();
        let no = |d: &[u8]| [&[tid | 3, signal][..], d].concat();
        // Hanno cominciato loro: aspettiamo che finiscano.
        if let Step::Wait(t) = &mut self.step {
            *t = now + 3000;
        }
        out.push(match signal {
            1 => yes(&[1 << 2 | (self.their != 0) as u8 * 2, 0]),
            2 | 0x0C => yes(&CAPS),
            3 if d.len() >= 2 => {
                if matches!(self.step, Step::Wait(_) | Step::Discover | Step::Ask) && self.agree(&d[2..]) {
                    self.their = d[1] >> 2;
                    self.step = Step::Open;
                    yes(&[])
                } else {
                    no(&[7, if self.their != 0 { 0x13 } else { 0x29 }])
                }
            }
            4 => yes(&[&[1, 0, 7, 6, 0, 0, 0x11, 0x15, 2][..], &[self.pool]].concat()),
            6 => {
                self.step = if self.media.is_some() { Step::Ready } else { Step::Media };
                self.begin();
                yes(&[])
            }
            7 => {
                self.step = Step::Playing;
                self.quiet = now;
                yes(&[])
            }
            9 => {
                self.step = Step::Ready;
                yes(&[])
            }
            8 | 0x0A => {
                self.step = Step::Wait(now + 5000);
                self.their = 0;
                yes(&[])
            }
            0x0D => yes(&[]),
            s => alloc::vec![tid | 1, s],
        });
    }

    /// Campioni a 48 kHz stereo; tornano i pacchetti pronti.
    pub fn feed(&mut self, pcm: &[i16]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let (true, Some((_, mtu)), Some(sbc)) = (self.step == Step::Playing, self.media, self.sbc.as_mut()) else { return out };
        self.pcm.extend_from_slice(pcm);
        // Non oltre 15 blocchi, ne' oltre la misura di un pacchetto.
        let most = ((mtu.saturating_sub(13)) / sbc.size()).clamp(1, 15) as u8;
        let n = self.pcm.len() / (FRAME * 2);
        for f in self.pcm[..n * FRAME * 2].chunks_exact(FRAME * 2) {
            sbc.frame(f, &mut self.frames);
            self.count += 1;
            if self.count >= most {
                let mut p = Vec::with_capacity(13 + self.frames.len());
                p.extend_from_slice(&[0x80, 0x60]);
                p.extend_from_slice(&self.seq.to_be_bytes());
                p.extend_from_slice(&self.stamp.to_be_bytes());
                p.extend_from_slice(&[0, 0, 0, 1, self.count]);
                p.append(&mut self.frames);
                out.push(p);
                self.seq = self.seq.wrapping_add(1);
                self.stamp = self.stamp.wrapping_add(self.count as u32 * FRAME as u32);
                self.count = 0;
            }
        }
        self.pcm.drain(..n * FRAME * 2);
        out
    }
}

/// I tasti delle cuffie (AVRCP): la risposta e il tasto premuto.
pub fn remote(b: &[u8]) -> Option<(Vec<u8>, Option<u8>)> {
    if b.len() < 6 || b[0] & 2 != 0 || b[0] & 0x0C != 0 {
        return None;
    }
    let mut r = b.to_vec();
    r[0] |= 2;
    let mut key = None;
    match b[5] {
        0x7C if b.len() >= 7 => {
            r[3] = 9;
            if b[6] & 0x80 == 0 {
                key = Some(b[6]);
            }
        }
        0x30 => {
            r[3] = 0x0C;
            r.truncate(6);
            r.extend_from_slice(&[7, 0x48, 0xFF, 0xFF, 0xFF]);
        }
        0x31 => {
            r[3] = 0x0C;
            r.truncate(6);
            r.extend_from_slice(&[7, 0x48, 0xFF, 0xFF, 0xFF]);
        }
        _ => r[3] = 8,
    }
    Some((r, key))
}
