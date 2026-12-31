//! Le macro con segnaposto in cinque lingue: `tf!`, `say!` e `boot!` ricevono il testo italiano e quello
//! inglese, e prendono gli altri tre da kernel/testi/lingue mentre il kernel si compila. Gli argomenti si
//! calcolano una volta sola e non serve l'heap. Se una traduzione manca resta l'inglese: a fermare la
//! consegna e' tools/lingue.py.

use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};
use std::collections::HashMap;
use std::sync::OnceLock;

fn files() -> &'static [HashMap<String, String>; 3] {
    static F: OnceLock<[HashMap<String, String>; 3]> = OnceLock::new();
    F.get_or_init(|| {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        ["fr", "pt", "es"].map(|l| {
            let (mut m, mut key) = (HashMap::new(), String::new());
            for line in std::fs::read_to_string(format!("{dir}/testi/lingue/{l}.txt")).unwrap_or_default().lines() {
                match line.strip_prefix("> ") {
                    Some(v) => _ = m.insert(std::mem::take(&mut key), v.to_string()),
                    None => key = line.to_string(),
                }
            }
            m
        })
    })
}

/// Toglie i gruppi invisibili che macro_rules mette attorno ai pezzi.
fn flat(s: TokenStream) -> Vec<TokenTree> {
    s.into_iter()
        .flat_map(|t| match t {
            TokenTree::Group(g) if g.delimiter() == Delimiter::None && g.stream().into_iter().count() == 1 => flat(g.stream()),
            t => vec![t],
        })
        .collect()
}

fn punct(c: char) -> TokenTree {
    Punct::new(c, Spacing::Alone).into()
}

fn group(d: Delimiter, v: Vec<TokenTree>) -> TokenTree {
    Group::new(d, v.into_iter().collect()).into()
}

/// `before` argomenti restano com'erano, poi vengono i due testi e i valori.
/// Ne esce: match (&a, &b) { (v0, v1) => match lingua::code() { 0 => call!(before, "it", *v0..), ... } }
fn build(input: TokenStream, before: usize, call: &str) -> TokenStream {
    let mut args: Vec<Vec<TokenTree>> = vec![Vec::new()];
    for t in flat(input) {
        match &t {
            TokenTree::Punct(p) if p.as_char() == ',' => args.push(Vec::new()),
            _ => args.last_mut().unwrap().push(t),
        }
    }
    if args.last().is_some_and(|a| a.is_empty()) {
        args.pop();
    }
    let text = |a: &Vec<TokenTree>| match &a[..] {
        [TokenTree::Literal(l)] => l.clone(),
        _ => panic!("lingue: servono due testi fissi, italiano e inglese"),
    };
    let (it, en) = (text(&args[before]), text(&args[before + 1]));
    let source = en.to_string();
    let key = &source[1..source.len() - 1];
    let mut arms = Vec::new();
    let site = |n: &str| TokenTree::from(Ident::new(n, Span::call_site()));
    let mixed = |n: &str| TokenTree::from(Ident::new(n, Span::mixed_site()));
    let values = &args[before + 2..];
    for k in 0..5 {
        let lit = match k {
            0 => it.clone(),
            1 => en.clone(),
            _ => {
                let mut l: Literal = match files()[k - 2].get(key) {
                    Some(s) => format!("\"{s}\"").parse().unwrap_or_else(|_| panic!("lingue: traduzione scritta male: {s}")),
                    None => en.clone(),
                };
                l.set_span(en.span());
                l
            }
        };
        let mut inner: Vec<TokenTree> = vec![lit.into()];
        for i in 0..values.len() {
            inner.extend([punct(','), mixed(&format!("v{i}"))]);
        }
        arms.extend([if k < 4 { Literal::usize_unsuffixed(k).into() } else { site("_") }, Punct::new('=', Spacing::Joint).into(), punct('>')]);
        let colons = || [TokenTree::from(Punct::new(':', Spacing::Joint)), punct(':')];
        let path = |v: &mut Vec<TokenTree>, a: &[&str]| {
            for (i, n) in a.iter().enumerate() {
                if i > 0 {
                    v.extend(colons());
                }
                v.push(site(n));
            }
        };
        match call {
            "status" => {
                path(&mut arms, &["crate", "print", "status"]);
                let mut a = vec![mixed("ok"), punct(',')];
                a.extend(colons());
                path(&mut a, &["core", "format_args"]);
                a.extend([punct('!'), group(Delimiter::Parenthesis, inner)]);
                arms.push(group(Delimiter::Parenthesis, a));
            }
            _ => {
                match call {
                    "format" => path(&mut arms, &["alloc", "format"]),
                    _ => path(&mut arms, &["crate", "kprintln"]),
                }
                arms.extend([punct('!'), group(Delimiter::Parenthesis, inner)]);
            }
        }
        arms.push(punct(','));
    }
    let code: Vec<TokenTree> = "crate::lingua::code()".parse::<TokenStream>().unwrap().into_iter().collect();
    let mut body = vec![site("match")];
    body.extend(code);
    body.push(group(Delimiter::Brace, arms));
    // match (ok, &a, &b,) { (ok, v0, v1,) => ... }
    let (mut from, mut to) = (Vec::new(), Vec::new());
    for a in &args[..before] {
        from.extend(a.iter().cloned());
        from.push(punct(','));
        to.extend([mixed("ok"), punct(',')]);
    }
    for (i, a) in values.iter().enumerate() {
        from.extend([punct('&'), group(Delimiter::Parenthesis, a.clone()), punct(',')]);
        to.extend([mixed(&format!("v{i}")), punct(',')]);
    }
    let mut arm = vec![group(Delimiter::Parenthesis, to), Punct::new('=', Spacing::Joint).into(), punct('>')];
    arm.extend(body);
    [site("match"), group(Delimiter::Parenthesis, from), group(Delimiter::Brace, arm)].into_iter().collect()
}

/// Come `format!`, con il testo italiano e quello inglese.
#[proc_macro]
pub fn tf(s: TokenStream) -> TokenStream {
    build(s, 0, "format")
}

/// Come `kprintln!`.
#[proc_macro]
pub fn say(s: TokenStream) -> TokenStream {
    build(s, 0, "kprintln")
}

/// Come `print::status`: prima viene l'esito.
#[proc_macro]
pub fn boot(s: TokenStream) -> TokenStream {
    build(s, 1, "status")
}
