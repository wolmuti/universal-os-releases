//! Prova kernel/src/subito.rs da solo. Senza argomenti legge le frasi di ia/prove (nessuna deve essere
//! capita male) e le domande di domande.txt; con una frase dice che cosa capisce.
extern crate alloc;
#[path = "../../../kernel/src/subito.rs"]
mod subito;
#[path = "../../../kernel/src/parole.rs"]
mod parole;
use subito::Now;

const PROGRAMS: [&str; 27] = ["Wolmuti AI", "Store", "Esplora", "Terminale", "Navigatore", "Invia feedback", "Pannello di controllo", "Personalizza", "Aggiorna ora", "Processi", "Blocco note", "Calcolatrice",
    "Calendario", "Gestione periferiche", "Utilità disco", "Scansione", "Fotocamera", "Firefox", "LibreOffice Writer", "LibreOffice Calc", "GIMP", "Transmission", "VLC media player", "Notepad++ (64-bit)", "Files", "Navigator", "Control panel"];
const FILES: [&str; 6] = ["lettera.odt", "bolletta-luce-2026.pdf", "Relazione di fine anno.odt", "gatto.png", "notes.txt", "contract-smith.pdf"];

const LANGS: [&str; 5] = ["it", "en", "fr", "pt", "es"];

fn main() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let read = |p: &str| std::fs::read_to_string(format!("{root}{p}")).unwrap();
    let (it, en) = (read("kernel/testi/manuale.it.html"), read("kernel/testi/manuale.en.html"));
    let books = [it.clone(), en.clone(), read("kernel/testi/manuale.fr.html"), read("kernel/testi/manuale.pt.html"), read("kernel/testi/manuale.es.html")];
    if let Some(q) = std::env::args().nth(1) {
        let l = std::env::args().nth(2).map_or(0, |l| LANGS.iter().position(|x| *x == l).unwrap());
        println!("{:?}\n{:#?}", subito::understand(&q, l, &PROGRAMS, &FILES), subito::manual(&q, l, &books[l], subito::question(&q, l)));
        return;
    }
    // 1. Le frasi con il comando giusto: si puo' non capire, mai capire altro.
    let (mut known, mut all) = (0, 0);
    for f in ["sviluppo", "finale", "problemi", "problemi-finale", "seconda"] {
        for (n, l) in LANGS.iter().enumerate() {
            if n < 2 && f == "seconda" { continue }
            for r in read(&format!("ia/prove/{f}-{l}.txt")).lines() {
                let Some((q, want)) = r.split_once('\t') else { continue };
                all += 1;
                if let Some(n) = subito::understand(q, n, &PROGRAMS, &FILES) {
                    known += 1;
                    let ok = match &n {
                        Now::Command(a, b) => want.split('|').any(|w| w == *a || w == *b),
                        Now::Problem(i) => ["internet", "audio|sound", "spazio|space", "lento|slow", "stampante|printer"][*i].split('|').any(|w| want.ends_with(w)),
                        Now::Sum(_) => want.starts_with("cal"),
                        Now::Files(_) => want.starts_with("apri") || want.starts_with("open") || want.starts_with("cerca") || want.starts_with("find"),
                        _ => false,
                    };
                    println!("{} {q} -> {n:?} (atteso {want})", if ok { "  " } else { "NO" });
                }
                // Le richieste non devono finire nel manuale prima che nel modello.
                if subito::question(q, n) {
                    let m = &books[n];
                    println!("   domanda: {q} -> {:?}", subito::manual(q, n, m, true).first().map(|p| p.title.clone()));
                }
            }
        }
    }
    println!("capite senza modello: {known} su {all}");
    // 2. Domande e richieste con la risposta attesa: "domanda<tab>capitolo<tab>parola che ci dev'essere".
    let (mut good, mut n, mut second) = (0, 0, 0);
    for r in (read("tools/prova-subito/domande.txt") + &read("tools/prova-subito/domande2.txt") + &read("tools/prova-subito/domande-altre.txt")).lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let c: Vec<&str> = r.split('\t').collect();
        n += 1;
        // "fr:capitolo" o "fr:=": la lingua della richiesta.
        let lang = LANGS.iter().position(|l| c[1].starts_with(&format!("{l}:"))).unwrap_or(0);
        let c = [c[0], c[1].split_once(':').map_or(c[1], |x| x.1), c[2]];
        let (ok, got) = if c[1] == "=" {
            let g = format!("{:?}", subito::understand(c[0], lang, &PROGRAMS, &FILES));
            (g == c[2], g)
        } else {
            let p = subito::manual(c[0], lang, &books[lang], subito::question(c[0], lang));
            let want = c[1];
            second += p.iter().skip(1).any(|p| p.anchor == want && p.text.contains(c[2])) as usize;
            match p.first() {
                Some(p) => (p.anchor == want && p.text.contains(c[2]), format!("[{}] {} / {}", p.anchor, p.title, p.text.chars().take(110).collect::<String>())),
                None => (want == "-", "niente".into()),
            }
        };
        good += ok as usize;
        if !ok {
            println!("NO {}: {got} (atteso {} {})", c[0], c[1], c[2]);
        }
    }
    println!("domande: {good} su {n}; la risposta giusta tra le alternative: {second}");
}
