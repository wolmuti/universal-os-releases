//! Programmi utente inclusi nell'immagine del kernel (finche' non c'e' un file system).

pub static PROGRAMS: &[(&str, &str, &[u8])] = &[
    ("ciao", "saluta dallo spazio utente", include_bytes!("../../user/target/x86_64-unknown-none/release/ciao")),
    ("contatore", "conta fino a 5, uno al secondo", include_bytes!("../../user/target/x86_64-unknown-none/release/contatore")),
    ("calcolo", "calcola numeri primi senza mai fermarsi", include_bytes!("../../user/target/x86_64-unknown-none/release/calcolo")),
    ("intruso", "prova a leggere la memoria del kernel", include_bytes!("../../user/target/x86_64-unknown-none/release/intruso")),
];

pub fn find(name: &str) -> Option<&'static [u8]> {
    PROGRAMS.iter().find(|p| p.0 == name).map(|p| p.2)
}
