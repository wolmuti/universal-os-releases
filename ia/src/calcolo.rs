//! I conti: prodotti fra matrici a 8 bit e vettori, con AVX2 se il processore ce l'ha e con SSE2
//! altrimenti, divisi fra i core.

use std::arch::x86_64::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};

/// Valori per blocco: ogni blocco di 32 pesi ha la sua scala (formato Q8_0 dei file GGUF).
pub const B: usize = 32;

/// Matrice a 8 bit, una riga per ogni uscita.
pub struct Mat {
    pub righe: usize,
    pub colonne: usize,
    pub pesi: Vec<i8>,
    pub scale: Vec<f32>,
}

static AVX2: AtomicBool = AtomicBool::new(false);

/// Sceglie le istruzioni. `lento` obbliga a SSE2 (per le prove).
pub fn scegli(lento: bool) -> &'static str {
    let a = !lento && is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma");
    AVX2.store(a, Relaxed);
    if a { "AVX2" } else { "SSE2" }
}

// ---------------- squadra di thread ----------------

type Lavoro = *const (dyn Fn(usize) + Sync);

struct Stato {
    giro: AtomicUsize,
    mancano: AtomicUsize,
    prossimo: AtomicUsize,
    parti: AtomicUsize,
    lavoro: Mutex<Option<Fatto>>,
    dorme: Mutex<usize>,
    sveglia: Condvar,
}
#[derive(Clone, Copy)]
struct Fatto(Lavoro);
// Il puntatore resta valido finche' `dividi` non torna, e `dividi` aspetta tutti.
unsafe impl Send for Fatto {}

pub struct Squadra {
    s: Arc<Stato>,
    altri: usize,
}

impl Squadra {
    pub fn nuova(n: usize) -> Squadra {
        let s = Arc::new(Stato { giro: AtomicUsize::new(0), mancano: AtomicUsize::new(0), prossimo: AtomicUsize::new(0), parti: AtomicUsize::new(0), lavoro: Mutex::new(None), dorme: Mutex::new(0), sveglia: Condvar::new() });
        for _ in 1..n {
            let s = s.clone();
            std::thread::spawn(move || {
                let mut visto = 0;
                loop {
                    let mut giri = 0;
                    while s.giro.load(Acquire) == visto {
                        giri += 1;
                        if giri < 4000 {
                            std::hint::spin_loop();
                            continue;
                        }
                        let mut d = s.dorme.lock().unwrap();
                        *d += 1;
                        while s.giro.load(SeqCst) == visto {
                            d = s.sveglia.wait(d).unwrap();
                        }
                        *d -= 1;
                    }
                    visto = s.giro.load(Acquire);
                    let l = s.lavoro.lock().unwrap().unwrap();
                    s.svolgi(l);
                    s.mancano.fetch_sub(1, AcqRel);
                }
            });
        }
        Squadra { s, altri: n - 1 }
    }

    /// Esegue f(0), f(1)... f(parti-1) sui core disponibili e torna quando sono finite tutte.
    pub fn dividi(&self, parti: usize, f: &(dyn Fn(usize) + Sync)) {
        if self.altri == 0 || parti <= 1 {
            return (0..parti).for_each(f);
        }
        let s = &self.s;
        let l = Fatto(unsafe { std::mem::transmute::<*const (dyn Fn(usize) + Sync + '_), Lavoro>(f) });
        *s.lavoro.lock().unwrap() = Some(l);
        s.prossimo.store(0, Relaxed);
        s.parti.store(parti, Relaxed);
        s.mancano.store(self.altri, Relaxed);
        s.giro.fetch_add(1, SeqCst);
        if *s.dorme.lock().unwrap() > 0 {
            s.sveglia.notify_all();
        }
        s.svolgi(l);
        let mut giri = 0u32;
        while s.mancano.load(Acquire) > 0 {
            giri += 1;
            if giri % 4096 == 0 { std::thread::yield_now() } else { std::hint::spin_loop() }
        }
    }
}

impl Stato {
    fn svolgi(&self, l: Fatto) {
        let n = self.parti.load(Relaxed);
        loop {
            let i = self.prossimo.fetch_add(1, AcqRel);
            if i >= n {
                return;
            }
            unsafe { (*l.0)(i) }
        }
    }
}

/// Un puntatore da dare a piu' thread che scrivono in punti diversi.
#[derive(Clone, Copy)]
pub struct Punta(pub *mut f32);
unsafe impl Send for Punta {}
unsafe impl Sync for Punta {}
impl Punta {
    /// # Safety
    /// Chi chiama garantisce che i pezzi presi da thread diversi non si toccano.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn pezzo(&self, da: usize, n: usize) -> &mut [f32] {
        std::slice::from_raw_parts_mut(self.0.add(da), n)
    }
}

// ---------------- prodotti ----------------

/// Vettori d'ingresso ridotti a 8 bit, un blocco per volta come i pesi.
struct Ridotti {
    v: Vec<i8>,
    scale: Vec<f32>,
}

fn riduci(x: &[f32]) -> Ridotti {
    let mut r = Ridotti { v: vec![0; x.len()], scale: vec![0.0; x.len() / B] };
    for ((x, v), s) in x.chunks_exact(B).zip(r.v.chunks_exact_mut(B)).zip(&mut r.scale) {
        let m = x.iter().fold(0f32, |m, a| m.max(a.abs()));
        *s = m / 127.0;
        let k = if m > 0.0 { 127.0 / m } else { 0.0 };
        for (v, x) in v.iter_mut().zip(x) {
            *v = (x * k).round_ties_even() as i8;
        }
    }
    r
}

/// uscita[t][riga] = matrice * x[t], per `n` vettori messi in fila.
pub fn prodotto(sq: &Squadra, m: &Mat, x: &[f32], n: usize, uscita: &mut [f32]) {
    assert!(x.len() == n * m.colonne && uscita.len() == n * m.righe);
    let r = riduci(x);
    let u = Punta(uscita.as_mut_ptr());
    let passo = (m.righe / 64).clamp(16, 1024);
    let avx = AVX2.load(Relaxed);
    sq.dividi(m.righe.div_ceil(passo), &|p| {
        for i in p * passo..((p + 1) * passo).min(m.righe) {
            let bl = m.colonne / B;
            let (w, ws) = (&m.pesi[i * m.colonne..(i + 1) * m.colonne], &m.scale[i * bl..(i + 1) * bl]);
            let vettore = |t: usize| (&r.v[t * m.colonne..(t + 1) * m.colonne], &r.scale[t * bl..(t + 1) * bl]);
            let mut t = 0;
            // Quattro vettori per volta: i pesi si leggono una volta sola.
            while avx && t + 4 <= n {
                let y = unsafe { punti8_avx2(w, ws, [vettore(t), vettore(t + 1), vettore(t + 2), vettore(t + 3)]) };
                for (k, y) in y.iter().enumerate() {
                    unsafe { u.pezzo((t + k) * m.righe + i, 1)[0] = *y };
                }
                t += 4;
            }
            for t in t..n {
                let (v, vs) = vettore(t);
                let y = unsafe { if avx { punto8_avx2(w, ws, v, vs) } else { punto8_sse2(w, ws, v, vs) } };
                unsafe { u.pezzo(t * m.righe + i, 1)[0] = y };
            }
        }
    });
}

#[inline(always)]
unsafe fn somma8(s: __m256) -> f32 {
    let q = _mm_add_ps(_mm256_castps256_ps128(s), _mm256_extractf128_ps(s, 1));
    let q = _mm_add_ps(q, _mm_movehl_ps(q, q));
    _mm_cvtss_f32(_mm_add_ss(q, _mm_shuffle_ps(q, q, 1)))
}

#[target_feature(enable = "avx2,fma")]
unsafe fn punto8_avx2(w: &[i8], ws: &[f32], v: &[i8], vs: &[f32]) -> f32 {
    let uno = _mm256_set1_epi16(1);
    let mut s = [_mm256_setzero_ps(); 4];
    let n = ws.len();
    let mut b = 0;
    while b < n {
        for s in s.iter_mut().take(n - b) {
            let a = _mm256_loadu_si256(w.as_ptr().add(b * B) as *const __m256i);
            let x = _mm256_loadu_si256(v.as_ptr().add(b * B) as *const __m256i);
            let p = _mm256_maddubs_epi16(_mm256_sign_epi8(a, a), _mm256_sign_epi8(x, a));
            let p = _mm256_cvtepi32_ps(_mm256_madd_epi16(p, uno));
            *s = _mm256_fmadd_ps(p, _mm256_set1_ps(ws.get_unchecked(b) * vs.get_unchecked(b)), *s);
            b += 1;
        }
    }
    somma8(_mm256_add_ps(_mm256_add_ps(s[0], s[1]), _mm256_add_ps(s[2], s[3])))
}

#[target_feature(enable = "avx2,fma")]
unsafe fn punti8_avx2(w: &[i8], ws: &[f32], v: [(&[i8], &[f32]); 4]) -> [f32; 4] {
    let uno = _mm256_set1_epi16(1);
    let mut s = [_mm256_setzero_ps(); 4];
    for b in 0..ws.len() {
        let a = _mm256_loadu_si256(w.as_ptr().add(b * B) as *const __m256i);
        let (aa, ws) = (_mm256_sign_epi8(a, a), *ws.get_unchecked(b));
        for (s, v) in s.iter_mut().zip(&v) {
            let x = _mm256_loadu_si256(v.0.as_ptr().add(b * B) as *const __m256i);
            let p = _mm256_maddubs_epi16(aa, _mm256_sign_epi8(x, a));
            let p = _mm256_cvtepi32_ps(_mm256_madd_epi16(p, uno));
            *s = _mm256_fmadd_ps(p, _mm256_set1_ps(ws * v.1.get_unchecked(b)), *s);
        }
    }
    [somma8(s[0]), somma8(s[1]), somma8(s[2]), somma8(s[3])]
}

unsafe fn punto8_sse2(w: &[i8], ws: &[f32], v: &[i8], vs: &[f32]) -> f32 {
    let mut s = _mm_setzero_ps();
    let z = _mm_setzero_si128();
    for b in 0..ws.len() {
        let mut p = z;
        for h in 0..2 {
            let a = _mm_loadu_si128(w.as_ptr().add(b * B + h * 16) as *const __m128i);
            let x = _mm_loadu_si128(v.as_ptr().add(b * B + h * 16) as *const __m128i);
            let (na, nx) = (_mm_cmpgt_epi8(z, a), _mm_cmpgt_epi8(z, x));
            p = _mm_add_epi32(p, _mm_madd_epi16(_mm_unpacklo_epi8(a, na), _mm_unpacklo_epi8(x, nx)));
            p = _mm_add_epi32(p, _mm_madd_epi16(_mm_unpackhi_epi8(a, na), _mm_unpackhi_epi8(x, nx)));
        }
        s = _mm_add_ps(s, _mm_mul_ps(_mm_cvtepi32_ps(p), _mm_set1_ps(ws[b] * vs[b])));
    }
    let q = _mm_add_ps(s, _mm_movehl_ps(s, s));
    _mm_cvtss_f32(_mm_add_ss(q, _mm_shuffle_ps(q, q, 1)))
}

// ---------------- vettori di numeri reali ----------------

#[inline(always)]
fn punto_(a: &[f32], b: &[f32]) -> f32 {
    let mut s = [0f32; 16];
    let (ca, cb) = (a.chunks_exact(16), b.chunks_exact(16));
    let resto: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(a, b)| a * b).sum();
    for (a, b) in ca.zip(cb) {
        for i in 0..16 {
            s[i] += a[i] * b[i];
        }
    }
    s.iter().sum::<f32>() + resto
}
#[inline(always)]
fn somma_(y: &mut [f32], a: f32, x: &[f32]) {
    for (y, x) in y.iter_mut().zip(x) {
        *y += a * x;
    }
}
/// Un passo della memoria "delta": la tabella dimentica un po', impara la coppia (k, v) e risponde a q.
#[inline(always)]
fn delta_(s: &mut [f32], q: &[f32], k: &[f32], v: &[f32], tieni: f32, beta: f32, y: &mut [f32]) {
    let n = k.len();
    let scala = 1.0 / (n as f32).sqrt();
    for ((r, v), y) in s.chunks_exact_mut(n).zip(v).zip(y) {
        for a in r.iter_mut() {
            *a *= tieni;
        }
        let d = (v - punto_(r, k)) * beta;
        somma_(r, d, k);
        *y = punto_(r, q) * scala;
    }
}
#[inline(always)]
fn esp_(x: f32) -> f32 {
    // e^x = 2^n * e^r, con r piccolo e una serie di sei termini
    let x = x.clamp(-87.0, 88.0);
    let n = (x * std::f32::consts::LOG2_E + 12582912.0) - 12582912.0;
    let r = x - n * 0.693_359_4 + n * 2.121_944_4e-4;
    let p = 1.0 + r * (1.0 + r * (0.5 + r * (0.166_666_67 + r * (0.041_666_67 + r * (0.008_333_334 + r * 0.001_388_889)))));
    p * f32::from_bits(((n as i32 + 127) << 23) as u32)
}
#[inline(always)]
fn silu_per_(y: &mut [f32], x: &[f32]) {
    for (y, x) in y.iter_mut().zip(x) {
        *y *= x / (1.0 + esp_(-x));
    }
}

macro_rules! due {
    ($($n:ident $a:ident $g:ident ($($p:ident: $t:ty),*) $(-> $r:ty)?;)*) => {$(
        #[target_feature(enable = "avx2,fma")]
        unsafe fn $a($($p: $t),*) $(-> $r)? { $g($($p),*) }
        pub fn $n($($p: $t),*) $(-> $r)? {
            if AVX2.load(Relaxed) { unsafe { $a($($p),*) } } else { $g($($p),*) }
        }
    )*};
}
due! {
    punto punto_a punto_ (a: &[f32], b: &[f32]) -> f32;
    somma somma_a somma_ (y: &mut [f32], a: f32, x: &[f32]);
    delta delta_a delta_ (s: &mut [f32], q: &[f32], k: &[f32], v: &[f32], tieni: f32, beta: f32, y: &mut [f32]);
    silu_per silu_per_a silu_per_ (y: &mut [f32], x: &[f32]);
}

pub fn sigmoide(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// Normalizza una riga (radice della media dei quadrati) e la moltiplica per i pesi.
pub fn norma(x: &mut [f32], w: &[f32], eps: f32) {
    let k = 1.0 / (punto(x, x) / x.len() as f32 + eps).sqrt();
    for (x, w) in x.iter_mut().zip(w) {
        *x *= k * w;
    }
}
