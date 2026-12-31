//! Codificatore SBC (A2DP) a numeri interi: 48 kHz, due canali, 16 blocchi, 8 bande.

use alloc::vec::Vec;

/// Campioni per canale in un blocco codificato.
pub const FRAME: usize = 128;

/// Filtro prototipo della specifica.
#[rustfmt::skip]
const PROTO: [f64; 80] = [
    0.00000000E+00, 1.56575398E-04, 3.43256425E-04, 5.54620202E-04, 8.23919506E-04, 1.13992507E-03, 1.47640169E-03, 1.78371725E-03,
    2.01182542E-03, 2.10371989E-03, 1.99454554E-03, 1.61656283E-03, 9.02154502E-04, -1.78805361E-04, -1.64973098E-03, -3.49717454E-03,
    5.65949473E-03, 8.02941163E-03, 1.04584443E-02, 1.27472335E-02, 1.46525263E-02, 1.59045603E-02, 1.62208471E-02, 1.53184106E-02,
    1.29371806E-02, 8.85757540E-03, 2.92408442E-03, -4.91578024E-03, -1.46404076E-02, -2.61098752E-02, -3.90751381E-02, -5.31873032E-02,
    6.79989431E-02, 8.29847578E-02, 9.75753918E-02, 1.11196689E-01, 1.23264548E-01, 1.33264415E-01, 1.40753505E-01, 1.45389847E-01,
    1.46955068E-01, 1.45389847E-01, 1.40753505E-01, 1.33264415E-01, 1.23264548E-01, 1.11196689E-01, 9.75753918E-02, 8.29847578E-02,
    -6.79989431E-02, -5.31873032E-02, -3.90751381E-02, -2.61098752E-02, -1.46404076E-02, -4.91578024E-03, 2.92408442E-03, 8.85757540E-03,
    1.29371806E-02, 1.53184106E-02, 1.62208471E-02, 1.59045603E-02, 1.46525263E-02, 1.27472335E-02, 1.04584443E-02, 8.02941163E-03,
    -5.65949473E-03, -3.49717454E-03, -1.64973098E-03, -1.78805361E-04, 9.02154502E-04, 1.61656283E-03, 1.99454554E-03, 2.10371989E-03,
    2.01182542E-03, 1.78371725E-03, 1.47640169E-03, 1.13992507E-03, 8.23919506E-04, 5.54620202E-04, 3.43256425E-04, 1.56575398E-04,
];
/// In 2^31 parti.
const WINDOW: [i32; 80] = {
    let mut o = [0; 80];
    let mut i = 0;
    while i < 80 {
        o[i] = (PROTO[i] * 2147483648.0) as i32;
        i += 1;
    }
    o
};

/// cos((2k+1)(i-4)π/16) in parti di 2^30.
const TURN: [[i32; 16]; 8] = {
    // cos(nπ/16), n da 0 a 8.
    const C: [i64; 9] = [1073741824, 1053110176, 992008094, 892783698, 759250125, 596538995, 410903207, 209476638, 0];
    let mut o = [[0; 16]; 8];
    let mut k = 0;
    while k < 8 {
        let mut i = 0;
        while i < 16 {
            let n = ((2 * k as i32 + 1) * (i as i32 - 4)).rem_euclid(32);
            let n = if n > 16 { 32 - n } else { n };
            o[k][i] = if n <= 8 { C[n as usize] } else { -C[(16 - n) as usize] } as i32;
            i += 1;
        }
        k += 1;
    }
    o
};

/// Correzione delle bande per la distribuzione "loudness" a 48 kHz.
const OFFSET: [i32; 8] = [-4, 0, 0, 0, 0, 0, 1, 2];

pub struct Sbc {
    /// Gli ultimi 80 campioni di ogni canale, il piu' nuovo per primo.
    x: [[i32; 80]; 2],
    pool: i32,
}

impl Sbc {
    pub fn new(pool: u8) -> Sbc {
        Sbc { x: [[0; 80]; 2], pool: (pool as i32).clamp(2, 250) }
    }
    /// Quanti byte occupa un blocco.
    pub fn size(&self) -> usize {
        4 + 8 + (8 + 16 * self.pool as usize).div_ceil(8)
    }

    /// Un blocco: `pcm` sono 128 coppie di campioni.
    pub fn frame(&mut self, pcm: &[i16], out: &mut Vec<u8>) {
        // Le bande, in 2^14 parti di un campione.
        let mut sb = [[[0i32; 8]; 16]; 2];
        for (b, eight) in pcm.chunks_exact(16).take(16).enumerate() {
            for ch in 0..2 {
                let x = &mut self.x[ch];
                x.copy_within(0..72, 8);
                for i in 0..8 {
                    x[7 - i] = eight[i * 2 + ch] as i32;
                }
                let mut y = [0i64; 16];
                for (i, v) in x.iter().enumerate() {
                    y[i & 15] += *v as i64 * WINDOW[i] as i64;
                }
                for (k, t) in TURN.iter().enumerate() {
                    let s: i64 = (0..16).map(|i| (y[i] >> 16) * t[i] as i64).sum();
                    // campione * 2^31 / 2^16 * 2^30: restano 2^14 parti per unita' di campione
                    sb[ch][b][k] = (s >> 31) as i32;
                }
            }
        }
        // Scala: il piu' piccolo sf con |s| < 2^(sf+1) (in unita' di campione).
        let scale = |f: &dyn Fn(usize) -> i32| {
            let top = (0..16).map(|b| f(b).unsigned_abs()).max().unwrap_or(0) >> 14;
            (32 - top.leading_zeros()).saturating_sub(1) as i32
        };
        let mut sf = [[0i32; 8]; 2];
        let mut join = 0u8;
        for k in 0..8 {
            let (l, r) = (scale(&|b| sb[0][b][k]), scale(&|b| sb[1][b][k]));
            (sf[0][k], sf[1][k]) = (l, r);
            if k < 7 {
                let (m, d) = (scale(&|b| (sb[0][b][k] >> 1) + (sb[1][b][k] >> 1)), scale(&|b| (sb[0][b][k] >> 1) - (sb[1][b][k] >> 1)));
                if m + d < l + r {
                    join |= 0x80 >> k;
                    (sf[0][k], sf[1][k]) = (m, d);
                    for b in 0..16 {
                        let (x, y) = (sb[0][b][k], sb[1][b][k]);
                        (sb[0][b][k], sb[1][b][k]) = ((x >> 1) + (y >> 1), (x >> 1) - (y >> 1));
                    }
                }
            }
        }
        let bits = self.share(&sf);
        let mut w = Bits { out, acc: 0, n: 0 };
        // 48 kHz, 16 blocchi, stereo unito, loudness, 8 bande.
        let head = [3u8 << 6 | 3 << 4 | 3 << 2 | 1, self.pool as u8];
        w.out.extend_from_slice(&[0x9C, head[0], head[1], 0]);
        let crc_at = w.out.len() - 1;
        let mut crc = Crc(0x0F);
        head.iter().for_each(|b| crc.add(*b as u32, 8));
        w.put(join as u32, 8);
        crc.add(join as u32, 8);
        for s in sf.iter().flatten() {
            w.put(*s as u32, 4);
            crc.add(*s as u32, 4);
        }
        w.out[crc_at] = crc.0;
        for b in 0..16 {
            for ch in 0..2 {
                for k in 0..8 {
                    let n = bits[ch][k];
                    if n != 0 {
                        let levels = (1i64 << n) - 1;
                        // (s / 2^(sf+1) + 1) * levels / 2
                        let sh = sf[ch][k] + 1 + 14;
                        let v = ((sb[ch][b][k] as i64 + (1i64 << sh)) * levels) >> (sh + 1);
                        w.put(v.clamp(0, levels - 1) as u32, n);
                    }
                }
            }
        }
        w.end();
    }

    /// Quanti bit a ogni banda (specifica A2DP, 12.6.3, due canali insieme).
    fn share(&self, sf: &[[i32; 8]; 2]) -> [[u32; 8]; 2] {
        let mut need = [[0i32; 8]; 2];
        for ch in 0..2 {
            for k in 0..8 {
                need[ch][k] = if sf[ch][k] == 0 {
                    -5
                } else {
                    let l = sf[ch][k] - OFFSET[k];
                    if l > 0 { l / 2 } else { l }
                };
            }
        }
        let top = need.iter().flatten().copied().max().unwrap_or(0);
        let (mut slice, mut count, mut step) = (top + 1, 0, 0);
        loop {
            slice -= 1;
            count += step;
            step = 0;
            for n in need.iter().flatten() {
                if *n > slice + 1 && *n < slice + 16 {
                    step += 1;
                } else if *n == slice + 1 {
                    step += 2;
                }
            }
            if count + step >= self.pool {
                break;
            }
        }
        if count + step == self.pool {
            count += step;
            slice -= 1;
        }
        let mut bits = [[0i32; 8]; 2];
        for ch in 0..2 {
            for k in 0..8 {
                bits[ch][k] = if need[ch][k] < slice + 2 { 0 } else { (need[ch][k] - slice).min(16) };
            }
        }
        for (k, ch) in (0..8).flat_map(|k| [(k, 0), (k, 1)]) {
            if count >= self.pool {
                break;
            }
            if bits[ch][k] >= 2 && bits[ch][k] < 16 {
                bits[ch][k] += 1;
                count += 1;
            } else if need[ch][k] == slice + 1 && self.pool > count + 1 {
                bits[ch][k] = 2;
                count += 2;
            }
        }
        for (k, ch) in (0..8).flat_map(|k| [(k, 0), (k, 1)]) {
            if count >= self.pool {
                break;
            }
            if bits[ch][k] < 16 {
                bits[ch][k] += 1;
                count += 1;
            }
        }
        bits.map(|b| b.map(|v| v as u32))
    }
}

struct Bits<'a> {
    out: &'a mut Vec<u8>,
    acc: u32,
    n: u32,
}
impl Bits<'_> {
    fn put(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.acc = self.acc << 1 | v >> i & 1;
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc as u8);
                (self.acc, self.n) = (0, 0);
            }
        }
    }
    fn end(&mut self) {
        while self.n != 0 {
            self.put(0, 1);
        }
    }
}

struct Crc(u8);
impl Crc {
    fn add(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            let b = self.0 >> 7 ^ (v >> i & 1) as u8;
            self.0 = self.0 << 1 ^ if b != 0 { 0x1D } else { 0 };
        }
    }
}
