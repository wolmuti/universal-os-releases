//! Calcolatrice. I conti sono decimali, non binari: 0,1 + 0,2 fa esattamente 0,3.

use super::*;
use crate::gfx::{Font, width};
use crate::lingua::{en, t};

/// `m` per dieci alla `e`, con al massimo 18 cifre.
#[derive(Clone, Copy, PartialEq)]
struct Dec {
    m: i128,
    e: i32,
}

type R<T> = Result<T, &'static str>;
const E18: i128 = 1_000_000_000_000_000_000;

fn div_round(a: i128, b: i128) -> i128 {
    let q = a / b;
    if (a % b).abs() * 2 >= b.abs() { q + a.signum() * b.signum() } else { q }
}

impl Dec {
    const ZERO: Dec = Dec { m: 0, e: 0 };

    fn new(mut m: i128, mut e: i32) -> R<Dec> {
        while m.abs() >= E18 {
            // Le cifre di troppo si tolgono tutte insieme: un solo arrotondamento.
            let mut k = 10;
            let mut n = 1;
            while (m / k).abs() >= E18 {
                k *= 10;
                n += 1;
            }
            m = div_round(m, k);
            e += n;
        }
        while m != 0 && m % 10 == 0 {
            m /= 10;
            e += 1;
        }
        if m == 0 {
            return Ok(Dec::ZERO);
        }
        if e > 400 { Err("numero troppo grande") } else if e < -400 { Ok(Dec::ZERO) } else { Ok(Dec { m, e }) }
    }

    fn neg(self) -> Dec {
        Dec { m: -self.m, e: self.e }
    }

    fn add(self, b: Dec) -> R<Dec> {
        let (mut hi, lo) = if self.e >= b.e { (self, b) } else { (b, self) };
        if hi.m == 0 {
            return Ok(lo);
        }
        if lo.m == 0 {
            return Ok(hi);
        }
        while hi.e > lo.e && hi.m.abs() < E18 * E18 / 10 {
            hi.m *= 10;
            hi.e -= 1;
        }
        let k = hi.e - lo.e;
        Dec::new(hi.m + if k > 18 { 0 } else { div_round(lo.m, 10i128.pow(k as u32)) }, hi.e)
    }

    fn mul(self, b: Dec) -> R<Dec> {
        Dec::new(self.m * b.m, self.e + b.e)
    }

    fn div(self, b: Dec) -> R<Dec> {
        if b.m == 0 {
            return Err("non si puo' dividere per zero");
        }
        let (mut m, mut e) = (self.m, self.e);
        while m != 0 && m.abs() < E18 * E18 / 10 {
            m *= 10;
            e -= 1;
        }
        Dec::new(div_round(m, b.m), e - b.e)
    }

    fn sqrt(self) -> R<Dec> {
        if self.m < 0 {
            return Err("la radice di un numero negativo non esiste");
        }
        let (mut m, mut e) = (self.m, self.e);
        while m != 0 && (m < E18 * E18 / 100 || e % 2 != 0) {
            m *= 10;
            e -= 1;
        }
        if m == 0 {
            return Ok(Dec::ZERO);
        }
        let mut x = E18 * 2;
        loop {
            let y = (x + m / x) / 2;
            if y >= x {
                break;
            }
            x = y;
        }
        // Resta la radice per difetto: si sceglie l'intero piu' vicino.
        Dec::new(if m - x * x > x { x + 1 } else { x }, e / 2)
    }

    fn pow(self, b: Dec) -> R<Dec> {
        if b == (Dec { m: 5, e: -1 }) {
            return self.sqrt();
        }
        if b.e < 0 || b.e > 3 || (b.m * 10i128.pow(b.e as u32)).abs() > 9999 {
            return Err("l'esponente deve essere un numero intero fino a 9999");
        }
        let n = b.m * 10i128.pow(b.e as u32);
        let (mut k, mut base, mut out) = (n.unsigned_abs(), self, Dec { m: 1, e: 0 });
        while k > 0 {
            if k & 1 == 1 {
                out = out.mul(base)?;
            }
            k >>= 1;
            if k > 0 {
                base = base.mul(base)?;
            }
        }
        if n < 0 { (Dec { m: 1, e: 0 }).div(out) } else { Ok(out) }
    }

    /// Quindici cifre significative (tutte e diciotto per gli interi), con la virgola o il punto secondo la lingua.
    fn text(self) -> String {
        let mut d = self;
        let mut cut = 1;
        while self.e < 0 && (d.m / cut).abs() >= E18 / 1000 {
            cut *= 10;
            d.e += 1;
        }
        d = Dec::new(div_round(d.m, cut), d.e).unwrap_or(Dec::ZERO);
        let point = if en() { '.' } else { ',' };
        let mut s = format!("{}", d.m.abs());
        let first = s.len() as i32 + d.e;
        let mut o = String::new();
        if d.m < 0 {
            o.push('-');
        }
        if first > 18 || first < -7 {
            // Numeri enormi o minuscoli: 1,5e20.
            let rest = s.split_off(1);
            o += &s;
            if !rest.is_empty() {
                o.push(point);
                o += &rest;
            }
            o += &format!("e{}", first - 1);
        } else if first <= 0 {
            o.push('0');
            o.push(point);
            (0..-first).for_each(|_| o.push('0'));
            o += &s;
        } else {
            for i in 0..first.max(s.len() as i32) {
                if i == first {
                    o.push(point);
                }
                o.push(s.as_bytes().get(i as usize).map(|&b| b as char).unwrap_or('0'));
            }
        }
        o
    }
}

/// Calcola un'espressione: + - × ÷ ^ % √ e parentesi.
struct Parser<'a> {
    s: &'a [char],
    i: usize,
    ans: Dec,
}

const WRONG: &str = "espressione incompleta";

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn sum(&mut self) -> R<Dec> {
        let mut a = self.product()?.0;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let (mut b, percent) = self.product()?;
            // 200 + 10% vuol dire 220.
            if percent {
                b = a.mul(b)?;
            }
            a = a.add(if c == '-' { b.neg() } else { b })?;
        }
        Ok(a)
    }

    /// Il valore, e se era solo una percentuale.
    fn product(&mut self) -> R<(Dec, bool)> {
        let from = self.i;
        let mut a = self.unary()?;
        let mut percent = self.i > from && self.s[self.i - 1] == '%';
        loop {
            match self.peek() {
                Some('×' | '*') => {
                    self.i += 1;
                    a = a.mul(self.unary()?)?;
                }
                Some('÷' | '/' | ':') => {
                    self.i += 1;
                    a = a.div(self.unary()?)?;
                }
                // 2(3+4) e 3√2 sono prodotti.
                Some('(' | '√' | 'A') => a = a.mul(self.unary()?)?,
                _ => return Ok((a, percent)),
            }
            percent = false;
        }
    }

    fn unary(&mut self) -> R<Dec> {
        match self.peek() {
            Some('-') => {
                self.i += 1;
                Ok(self.unary()?.neg())
            }
            Some('+') => {
                self.i += 1;
                self.unary()
            }
            _ => {
                let a = self.postfix()?;
                if self.peek() == Some('^') {
                    self.i += 1;
                    let b = self.unary()?;
                    return a.pow(b);
                }
                Ok(a)
            }
        }
    }

    fn postfix(&mut self) -> R<Dec> {
        let mut a = match self.peek().ok_or(WRONG)? {
            '(' => {
                self.i += 1;
                let v = self.sum()?;
                // L'ultima parentesi si puo' dimenticare.
                match self.peek() {
                    Some(')') => self.i += 1,
                    None => {}
                    _ => return Err(WRONG),
                }
                v
            }
            '√' => {
                self.i += 1;
                self.postfix()?.sqrt()?
            }
            'A' => {
                self.i += 1;
                self.ans
            }
            _ => self.number()?,
        };
        while self.peek() == Some('%') {
            self.i += 1;
            a = Dec::new(a.m, a.e - 2)?;
        }
        Ok(a)
    }

    fn number(&mut self) -> R<Dec> {
        let (mut m, mut e, mut digits, mut point) = (0i128, 0, 0, false);
        while let Some(c) = self.peek() {
            if let Some(d) = c.to_digit(10) {
                digits += 1;
                if m < E18 {
                    m = m * 10 + d as i128;
                    e -= point as i32;
                } else if !point {
                    e += 1;
                }
            } else if matches!(c, ',' | '.') && !point {
                point = true;
            } else {
                break;
            }
            self.i += 1;
        }
        if digits == 0 {
            return Err(WRONG);
        }
        if self.peek() == Some('e') {
            self.i += 1;
            let minus = self.peek() == Some('-');
            self.i += minus as usize;
            let mut k = 0i32;
            while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
                k = (k * 10 + d as i32).min(9999);
                self.i += 1;
            }
            e += if minus { -k } else { k };
        }
        Dec::new(m, e)
    }
}

fn eval(s: &str, ans: Dec) -> R<Dec> {
    let s: Vec<char> = s.chars().filter(|c| *c != ' ').collect();
    let mut p = Parser { s: &s, i: 0, ans };
    let v = p.sum()?;
    if p.i < s.len() { Err(WRONG) } else { Ok(v) }
}

/// Risultato di un'espressione, per il comando `calcola`.
pub fn compute(s: &str) -> R<String> {
    eval(s, Dec::ZERO).map(Dec::text)
}

pub struct State {
    text: String,
    ans: Dec,
    /// Ultimi conti: espressione e risultato.
    past: Vec<(String, String)>,
    error: &'static str,
    /// Il testo e' il risultato di prima: una cifra ricomincia, un segno continua.
    done: bool,
}

impl State {
    pub const fn new() -> State {
        State { text: String::new(), ans: Dec::ZERO, past: Vec::new(), error: "", done: false }
    }

    fn put(&mut self, c: char) {
        self.error = "";
        match c {
            '=' => {
                if self.text.is_empty() {
                    return;
                }
                match eval(&self.text, self.ans) {
                    Ok(v) => {
                        self.ans = v;
                        self.past.push((core::mem::replace(&mut self.text, v.text()), v.text()));
                        if self.past.len() > 20 {
                            self.past.remove(0);
                        }
                        self.done = true;
                    }
                    Err(e) => self.error = e,
                }
                return;
            }
            'C' => self.text.clear(),
            '←' => {
                self.text.pop();
            }
            _ if self.text.chars().count() >= 60 => {}
            _ => {
                if self.done && (c.is_ascii_digit() || matches!(c, ',' | '.' | '(' | '√' | 'A')) {
                    self.text.clear();
                }
                self.text.push(c);
            }
        }
        self.done = false;
    }
}

pub const SIZE: (i32, i32) = (320, 470);
const KEYS: [char; 24] = ['C', '(', ')', '←', '√', '^', '%', '÷', '7', '8', '9', '×', '4', '5', '6', '-', '1', '2', '3', '+', '0', ',', 'A', '='];

/// Come si legge un tasto o un'espressione: "A" e' il risultato precedente.
fn shown(s: &str) -> String {
    s.chars().fold(String::new(), |mut o, c| {
        match c {
            'A' => o += "Ans",
            '-' => o.push('−'),
            ',' | '.' => o.push(if en() { '.' } else { ',' }),
            c => o.push(c),
        }
        o
    })
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    let acc = settings::accent();
    c.fill(0, 0, w, h, C_PANEL());
    c.round_rect(14, 14, w - 28, 126, 8, C_SIDE());
    let right = |c: &mut Canvas, f: Font, y: i32, s: &str, col: u32| c.write(f, w - 26 - width(f, s), y, s, col);
    for (i, (a, b)) in st.past.iter().rev().take(2).enumerate() {
        let s = gfx::fit(Font::Small, &format!("{} = {}", shown(a), shown(b)), w - 60);
        right(c, Font::Small, 42 - i as i32 * 18, &s, C_DIM());
    }
    let full = shown(&st.text);
    let big = width(Font::Title, &full) <= w - 56;
    let s = if big { full.as_str() } else { gfx::fit_tail(&full, w - 56) };
    right(c, if big { Font::Title } else { Font::Ui }, if big { 72 } else { 78 }, if s.is_empty() { "0" } else { s }, C_TEXT());
    // Il risultato si vede gia' mentre si scrive.
    if !st.error.is_empty() {
        right(c, Font::Small, 112, &gfx::fit(Font::Small, &err(st.error), w - 60), C_ERR());
    } else if let (false, Ok(v)) = (st.done || st.text.is_empty(), eval(&st.text, st.ans)) {
        right(c, Font::Ui, 112, &format!("= {}", shown(&v.text())), acc);
    }
    let (bw, bh) = ((w - 28 - 3 * 8) / 4, 44);
    for (i, k) in KEYS.iter().enumerate() {
        let (x, y) = (14 + i as i32 % 4 * (bw + 8), 154 + i as i32 / 4 * (bh + 8));
        let digit = k.is_ascii_digit() || *k == ',';
        let bg = if *k == '=' { settings::fill() } else if digit { C_TITLE_ON() } else { C_TITLE_OFF() };
        c.round_rect(x, y, bw, bh, 8, bg);
        let label = shown(k.encode_utf8(&mut [0; 4]));
        let f = if *k == 'A' { Font::Ui } else { Font::Title };
        let (lw, lh) = (width(f, &label), if *k == 'A' { 16 } else { 26 });
        c.write(f, x + (bw - lw) / 2, y + (bh - lh) / 2, &label, if *k == '=' { ink() } else if digit { C_TEXT() } else { acc });
        hits.push(Hit { x, y, w: bw, h: bh, a: Action::Calc(i) });
    }
}

impl Gui {
    pub(super) fn calc_button(&mut self, i: usize) {
        self.calc.put(KEYS[i]);
        self.stale(Kind::Calc);
    }

    pub(super) fn calc_key(&mut self, key: &DecodedKey) {
        let c = match key {
            DecodedKey::Unicode('\n' | '\r') | DecodedKey::RawKey(KeyCode::Return) => '=',
            DecodedKey::Unicode('\u{8}' | '\u{7f}') => '←',
            DecodedKey::Unicode('\u{1b}' | 'c' | 'C') | DecodedKey::RawKey(KeyCode::Escape) => 'C',
            DecodedKey::Unicode('*' | 'x' | 'X') => '×',
            DecodedKey::Unicode('/' | ':') => '÷',
            DecodedKey::Unicode('r' | 'R') => '√',
            DecodedKey::Unicode('a' | 'A') => 'A',
            DecodedKey::Unicode('\u{3}') => {
                crate::ospite::copy(&shown(&self.calc.text));
                self.toast = (t("Risultato copiato.", "Result copied.").into(), interrupts::uptime_ms() + 3000);
                return;
            }
            DecodedKey::Unicode('\u{16}') => {
                for c in crate::ospite::clipboard().trim().chars().take(60).filter(|c| c.is_ascii_digit() || "+-*/().,^%".contains(*c)) {
                    self.calc.put(match c {
                        '*' => '×',
                        '/' => '÷',
                        c => c,
                    });
                }
                self.stale(Kind::Calc);
                return;
            }
            DecodedKey::Unicode(c) if c.is_ascii_digit() || "+-(),.^%=".contains(*c) => *c,
            _ => return,
        };
        self.calc.put(c);
        self.stale(Kind::Calc);
    }
}
