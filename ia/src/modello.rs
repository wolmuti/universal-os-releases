//! Il modello Qwen3.5: su quattro strati, tre tengono una memoria che si aggiorna (delta) e uno
//! rilegge tutto il testo (attenzione). I nomi dei pesi sono quelli dei file GGUF.

use crate::calcolo::*;
use crate::gguf::{mezzo, rotto, Gguf};
use crate::parole::Parole;
use std::io::{Read, Result, Write};

/// Vettori elaborati insieme quando si legge un testo.
const GRUPPO: usize = 64;

enum Tipo {
    Delta { qkv: Mat, z: Mat, alfa: Mat, beta: Mat, conv: Vec<f32>, dt: Vec<f32>, a: Vec<f32>, norma: Vec<f32>, esce: Mat },
    Piena { q: Mat, k: Mat, v: Mat, esce: Mat, nq: Vec<f32>, nk: Vec<f32> },
}

struct Strato {
    prima: Vec<f32>,
    dopo: Vec<f32>,
    tipo: Tipo,
    porta: Mat,
    su: Mat,
    giu: Mat,
}

pub struct Modello {
    dim: usize,
    ff: usize,
    /// Teste e misura della memoria delta.
    dt: usize,
    dm: usize,
    teste: usize,
    teste_kv: usize,
    testa: usize,
    ruota: usize,
    base: f64,
    eps: f32,
    pezzi: Mat,
    fine: Vec<f32>,
    strati: Vec<Strato>,
    pub parole: Parole,
    pub sq: Squadra,
}

/// Quello che il modello ricorda del testo letto finora.
#[derive(Clone, Default, PartialEq)]
pub struct Memoria {
    pub letti: usize,
    /// Per ogni strato: (ultimi ingressi, tabelle) oppure (chiavi, valori).
    s: Vec<(Vec<f32>, Vec<f32>)>,
}

impl Modello {
    pub fn carica(p: &str, core: usize, avanti: &mut dyn FnMut(usize)) -> Result<Modello> {
        let mut g = Gguf::apri(p)?;
        let k = |g: &Gguf, s: &str| g.num(&format!("qwen35.{s}")).map(|x| x as usize);
        let (dim, ff, n) = (k(&g, "embedding_length")?, k(&g, "feed_forward_length")?, k(&g, "block_count")?);
        let (teste, teste_kv, testa) = (k(&g, "attention.head_count")?, k(&g, "attention.head_count_kv")?, k(&g, "attention.key_length")?);
        let (dt, dm, ogni) = (k(&g, "ssm.time_step_rank")?, k(&g, "ssm.state_size")?, k(&g, "full_attention_interval")?);
        if k(&g, "ssm.conv_kernel")? != 4 || k(&g, "ssm.group_count")? != dt || n == 0 || ogni == 0 {
            return Err(rotto("modello non previsto"));
        }
        let ruota = k(&g, "rope.dimension_count")?;
        let base = g.num("qwen35.rope.freq_base")?;
        let eps = g.num("qwen35.attention.layer_norm_rms_epsilon")? as f32;
        let parole = Parole::leggi(&mut g)?;
        let pezzi = g.matrice("token_embd.weight", dim, parole.byte.len(), avanti)?;
        let fine = g.reali("output_norm.weight", dim)?;
        let mut strati = Vec::new();
        for i in 0..n {
            let nome = |s: &str| format!("blk.{i}.{s}");
            let mut m = |g: &mut Gguf, s: &str, c, r| g.matrice(&nome(s), c, r, avanti);
            let d = dt * dm;
            let tipo = if (i + 1) % ogni != 0 {
                Tipo::Delta {
                    qkv: m(&mut g, "attn_qkv.weight", dim, d * 3)?,
                    z: m(&mut g, "attn_gate.weight", dim, d)?,
                    alfa: m(&mut g, "ssm_alpha.weight", dim, dt)?,
                    beta: m(&mut g, "ssm_beta.weight", dim, dt)?,
                    esce: m(&mut g, "ssm_out.weight", d, dim)?,
                    conv: g.reali(&nome("ssm_conv1d.weight"), 4 * d * 3)?,
                    dt: g.reali(&nome("ssm_dt.bias"), dt)?,
                    a: g.reali(&nome("ssm_a"), dt)?,
                    norma: g.reali(&nome("ssm_norm.weight"), dm)?,
                }
            } else {
                Tipo::Piena {
                    q: m(&mut g, "attn_q.weight", dim, teste * testa * 2)?,
                    k: m(&mut g, "attn_k.weight", dim, teste_kv * testa)?,
                    v: m(&mut g, "attn_v.weight", dim, teste_kv * testa)?,
                    esce: m(&mut g, "attn_output.weight", teste * testa, dim)?,
                    nq: g.reali(&nome("attn_q_norm.weight"), testa)?,
                    nk: g.reali(&nome("attn_k_norm.weight"), testa)?,
                }
            };
            strati.push(Strato {
                porta: m(&mut g, "ffn_gate.weight", dim, ff)?,
                su: m(&mut g, "ffn_up.weight", dim, ff)?,
                giu: m(&mut g, "ffn_down.weight", ff, dim)?,
                prima: g.reali(&nome("attn_norm.weight"), dim)?,
                dopo: g.reali(&nome("post_attention_norm.weight"), dim)?,
                tipo,
            });
        }
        Ok(Modello { dim, ff, dt, dm, teste, teste_kv, testa, ruota, base, eps, pezzi, fine, strati, parole, sq: Squadra::nuova(core) })
    }

    pub fn vuota(&self) -> Memoria {
        let d = self.dt * self.dm;
        let s = self.strati.iter().map(|s| match s.tipo {
            Tipo::Delta { .. } => (vec![0.0; 9 * d], vec![0.0; d * self.dm]),
            Tipo::Piena { .. } => (Vec::new(), Vec::new()),
        });
        Memoria { letti: 0, s: s.collect() }
    }

    /// Legge un testo e restituisce lo stato dell'ultima parola, da dare a `voti`.
    pub fn leggi(&self, m: &mut Memoria, testo: &[u32]) -> Vec<f32> {
        let mut u = Vec::new();
        for g in testo.chunks(GRUPPO) {
            u = self.gruppo(m, g);
        }
        u
    }

    fn gruppo(&self, m: &mut Memoria, testo: &[u32]) -> Vec<f32> {
        let (n, dim) = (testo.len(), self.dim);
        let mut x = vec![0f32; n * dim];
        for (t, r) in testo.iter().zip(x.chunks_exact_mut(dim)) {
            let t = *t as usize;
            let s = &self.pezzi.scale[t * dim / B..];
            for (i, (r, w)) in r.iter_mut().zip(&self.pezzi.pesi[t * dim..(t + 1) * dim]).enumerate() {
                *r = *w as f32 * s[i / B];
            }
        }
        for (s, mem) in self.strati.iter().zip(&mut m.s) {
            let mut h = x.clone();
            h.chunks_exact_mut(dim).for_each(|r| norma(r, &s.prima, self.eps));
            let y = match &s.tipo {
                Tipo::Delta { .. } => self.delta(&s.tipo, mem, &h, n),
                Tipo::Piena { .. } => self.piena(&s.tipo, mem, &h, n, m.letti),
            };
            somma(&mut x, 1.0, &y);
            h.copy_from_slice(&x);
            h.chunks_exact_mut(dim).for_each(|r| norma(r, &s.dopo, self.eps));
            let (mut p, mut u) = (vec![0f32; n * self.ff], vec![0f32; n * self.ff]);
            prodotto(&self.sq, &s.porta, &h, n, &mut p);
            prodotto(&self.sq, &s.su, &h, n, &mut u);
            silu_per(&mut u, &p);
            prodotto(&self.sq, &s.giu, &u, n, &mut h);
            somma(&mut x, 1.0, &h);
        }
        m.letti += n;
        let mut u = x[(n - 1) * dim..].to_vec();
        norma(&mut u, &self.fine, self.eps);
        u
    }

    /// Quanto e' adatta ogni parola a venire dopo.
    pub fn voti(&self, stato: &[f32]) -> Vec<f32> {
        let mut v = vec![0f32; self.pezzi.righe];
        prodotto(&self.sq, &self.pezzi, stato, 1, &mut v);
        v
    }

    fn delta(&self, tipo: &Tipo, mem: &mut (Vec<f32>, Vec<f32>), h: &[f32], n: usize) -> Vec<f32> {
        let Tipo::Delta { qkv, z, alfa, beta, conv, dt, a, norma: nn, esce } = tipo else { unreachable!() };
        let (nt, dm, d) = (self.dt, self.dm, self.dt * self.dm);
        let mut e = vec![0f32; n * 3 * d];
        let mut zz = vec![0f32; n * d];
        let (mut al, mut be) = (vec![0f32; n * nt], vec![0f32; n * nt]);
        prodotto(&self.sq, qkv, h, n, &mut e);
        prodotto(&self.sq, z, h, n, &mut zz);
        prodotto(&self.sq, alfa, h, n, &mut al);
        prodotto(&self.sq, beta, h, n, &mut be);
        // Ogni canale guarda anche i tre valori prima (convoluzione), poi passa da silu.
        let larga = 3 * d;
        let mut storia = std::mem::take(&mut mem.0);
        storia.extend_from_slice(&e);
        let mut c = vec![1f32; n * larga];
        let pc = Punta(c.as_mut_ptr());
        self.sq.dividi(n, &|t| {
            let r = unsafe { pc.pezzo(t * larga, larga) };
            let s = &storia[t * larga..(t + 4) * larga];
            let x: Vec<f32> = (0..larga).map(|i| (0..4).map(|j| conv[i * 4 + j] * s[j * larga + i]).sum()).collect();
            silu_per(r, &x);
        });
        mem.0 = storia[n * larga..].to_vec();
        let mut y = vec![0f32; n * d];
        let (py, ps) = (Punta(y.as_mut_ptr()), Punta(mem.1.as_mut_ptr()));
        let eps = self.eps;
        self.sq.dividi(nt, &|i| {
            let s = unsafe { ps.pezzo(i * dm * dm, dm * dm) };
            let (mut q, mut k) = (vec![0f32; dm], vec![0f32; dm]);
            for t in 0..n {
                let r = &c[t * larga..(t + 1) * larga];
                for (u, da) in [(&mut q, 0), (&mut k, d)] {
                    u.copy_from_slice(&r[da + i * dm..da + (i + 1) * dm]);
                    let l = 1.0 / (punto(u, u) + eps).sqrt();
                    u.iter_mut().for_each(|x| *x *= l);
                }
                let v = &r[2 * d + i * dm..2 * d + (i + 1) * dm];
                let g = a[i] * (al[t * nt + i] + dt[i]).exp().ln_1p();
                let u = unsafe { py.pezzo(t * d + i * dm, dm) };
                delta(s, &q, &k, v, g.exp(), sigmoide(be[t * nt + i]), u);
                norma(u, nn, eps);
                silu_per(u, &zz[t * d + i * dm..t * d + (i + 1) * dm]);
            }
        });
        let mut u = vec![0f32; n * self.dim];
        prodotto(&self.sq, esce, &y, n, &mut u);
        u
    }

    /// Segna la posizione nel testo ruotando le prime componenti a coppie.
    fn gira(&self, x: &mut [f32], pos: usize) {
        let m = self.ruota / 2;
        for i in 0..m {
            let (s, c) = (pos as f64 / self.base.powf(i as f64 / m as f64)).sin_cos();
            let (s, c, a, b) = (s as f32, c as f32, x[i], x[i + m]);
            x[i] = a * c - b * s;
            x[i + m] = a * s + b * c;
        }
    }

    fn piena(&self, tipo: &Tipo, mem: &mut (Vec<f32>, Vec<f32>), h: &[f32], n: usize, letti: usize) -> Vec<f32> {
        let Tipo::Piena { q, k, v, esce, nq, nk } = tipo else { unreachable!() };
        let (nt, nkv, d) = (self.teste, self.teste_kv, self.testa);
        let mut qq = vec![0f32; n * nt * d * 2];
        let (mut kk, mut vv) = (vec![0f32; n * nkv * d], vec![0f32; n * nkv * d]);
        prodotto(&self.sq, q, h, n, &mut qq);
        prodotto(&self.sq, k, h, n, &mut kk);
        prodotto(&self.sq, v, h, n, &mut vv);
        for (i, r) in kk.chunks_exact_mut(d).enumerate() {
            norma(r, nk, self.eps);
            self.gira(r, letti + i / nkv);
        }
        mem.0.extend_from_slice(&kk);
        mem.1.extend_from_slice(&vv);
        let (kk, vv) = (&mem.0, &mem.1);
        let mut y = vec![0f32; n * nt * d];
        let py = Punta(y.as_mut_ptr());
        let scala = 1.0 / (d as f32).sqrt();
        self.sq.dividi(n * nt, &|p| {
            let (t, i) = (p / nt, p % nt);
            let r = &qq[p * 2 * d..(p + 1) * 2 * d];
            let mut q = r[..d].to_vec();
            norma(&mut q, nq, self.eps);
            self.gira(&mut q, letti + t);
            let g = i / (nt / nkv);
            let riga = |j: usize| (j * nkv + g) * d;
            let mut w: Vec<f32> = (0..=letti + t).map(|j| punto(&q, &kk[riga(j)..riga(j) + d]) * scala).collect();
            let max = w.iter().fold(f32::MIN, |a, b| a.max(*b));
            let mut tot = 0.0;
            for w in &mut w {
                *w = (*w - max).exp();
                tot += *w;
            }
            let u = unsafe { py.pezzo(p * d, d) };
            for (j, w) in w.iter().enumerate() {
                somma(u, w / tot, &vv[riga(j)..riga(j) + d]);
            }
            u.iter_mut().zip(&r[d..]).for_each(|(u, g)| *u *= sigmoide(*g));
        });
        let mut u = vec![0f32; n * self.dim];
        prodotto(&self.sq, esce, &y, n, &mut u);
        u
    }
}

/// Numero a 32 bit in mezza precisione, arrotondato.
fn dimezza(x: f32) -> u16 {
    let b = x.to_bits();
    let (s, a) = ((b >> 16 & 0x8000) as u16, f32::from_bits(b & 0x7FFF_FFFF));
    if a >= 65520.0 {
        return s | 0x7BFF;
    }
    if a < 2f32.powi(-14) {
        return s | (a * 2f32.powi(24)).round_ties_even() as u16;
    }
    let r = (a.to_bits() + 0xFFF + (a.to_bits() >> 13 & 1)) >> 13;
    s | (r - (112 << 10)) as u16
}

impl Memoria {
    pub fn salva(&self, f: &mut impl Write) -> Result<()> {
        f.write_all(&(self.letti as u32).to_le_bytes())?;
        for v in self.s.iter().flat_map(|s| [&s.0, &s.1]) {
            f.write_all(&(v.len() as u32).to_le_bytes())?;
            let b: Vec<u8> = v.iter().flat_map(|x| dimezza(*x).to_le_bytes()).collect();
            f.write_all(&b)?;
        }
        Ok(())
    }

    pub fn riprendi(m: &Modello, f: &mut impl Read) -> Result<Memoria> {
        let n = |f: &mut dyn Read| -> Result<usize> {
            let mut b = [0; 4];
            f.read_exact(&mut b)?;
            Ok(u32::from_le_bytes(b) as usize)
        };
        let mut r = m.vuota();
        r.letti = n(f)?;
        let piena = r.letti * m.teste_kv * m.testa;
        for (s, st) in r.s.iter_mut().zip(&m.strati) {
            for v in [&mut s.0, &mut s.1] {
                let l = n(f)?;
                if l != if matches!(st.tipo, Tipo::Delta { .. }) { v.len() } else { piena } || l > 1 << 26 {
                    return Err(rotto("stato non valido"));
                }
                let mut b = vec![0; l * 2];
                f.read_exact(&mut b)?;
                *v = b.chunks_exact(2).map(|c| mezzo(u16::from_le_bytes([c[0], c[1]]))).collect();
            }
        }
        Ok(r)
    }
}
