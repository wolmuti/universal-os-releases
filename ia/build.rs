//! L'elenco chiuso dei comandi viene da quello del Terminale: una sola fonte, kernel/src/comandi.rs.

use std::fmt::Write;

fn main() {
    let f = "../kernel/src/comandi.rs";
    println!("cargo:rerun-if-changed={f}");
    let s = std::fs::read_to_string(f).unwrap();
    let mut u = String::from("pub const COMANDI: &[Comando] = &[\n");
    for l in s.lines() {
        let l = l.trim_start();
        // `gruppo "nome" "name", "uso" "usage", "cosa fa" "what", "esempi" "examples", "parole";`
        if !(l.len() > 4 && l.as_bytes()[0].is_ascii_digit() && l[1..].starts_with(" \"") && l.ends_with("\";")) {
            continue;
        }
        let c: Vec<&str> = l.split('"').skip(1).step_by(2).collect();
        assert_eq!(c.len(), 9, "riga non capita: {l}");
        writeln!(u, "    Comando {{ gruppo: {}, nome: [{:?}, {:?}], uso: [{:?}, {:?}], cosa: [{:?}, {:?}], esempi: [{:?}, {:?}] }},", &l[..1], c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]).unwrap();
    }
    u.push_str("];\n");
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("comandi.rs"), u).unwrap();
}
