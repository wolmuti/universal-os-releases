/// Francese, portoghese e spagnolo di testi/lingue in un blocco solo, in ordine di testo inglese (vedi lingua.rs).
fn languages(dir: &str) {
    println!("cargo:rerun-if-changed=testi/lingue");
    let mut all = std::collections::BTreeMap::<String, [String; 3]>::new();
    for (i, l) in ["fr", "pt", "es"].iter().enumerate() {
        println!("cargo:rerun-if-changed=testi/lingue/{l}.txt");
        let mut key = String::new();
        for line in std::fs::read_to_string(format!("{dir}/testi/lingue/{l}.txt")).unwrap_or_default().lines() {
            match line.strip_prefix("> ") {
                Some(v) => all.entry(plain(&key)).or_insert_with(|| [plain(&key), plain(&key), plain(&key)])[i] = plain(v),
                None => key = line.into(),
            }
        }
    }
    // Quelli con i segnaposto stanno gia' nelle macro.
    all.retain(|k, _| !k.contains('{'));
    let text: String = all.iter().map(|(k, v)| format!("{k}\0{}\0{}\0{}\0", v[0], v[1], v[2])).collect();
    assert!(text.len() < 480 << 10 && all.len() < 2600, "testi/lingue non entra: allargare ROOM e LINES in lingua.rs");
    let mut out = (all.len() as u32).to_le_bytes().to_vec();
    out.extend(miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 10));
    std::fs::write(format!("{}/lingue.bin", std::env::var("OUT_DIR").unwrap()), out).unwrap();
}

/// Scioglie \\n, \\" e \\\\ come fa Rust.
fn plain(s: &str) -> String {
    let (mut o, mut it) = (String::new(), s.chars());
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n') => o.push('\n'),
                Some(x) => o.push(x),
                None => {}
            },
            c => o.push(c),
        }
    }
    o
}

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    languages(&dir);
    let arm = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "aarch64";
    println!("cargo:rustc-link-arg=-T{dir}/{}", if arm { "linker-arm64.ld" } else { "linker.ld" });
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-changed=linker-arm64.ld");
    println!("cargo:rerun-if-changed=zstd");
    let comune = ["-fno-pic", "-fno-pie", "-ffreestanding", "-fno-stack-protector"];
    let intel = ["-mno-red-zone", "-mcmodel=kernel", "-fcf-protection=none"];
    let mut z = cc::Build::new();
    z.file("zstd/osu_zstd.c").includes(["zstd/libc", "zstd", "zstd/common"]).opt_level(2).pic(false).warnings(false).flags(comune);
    if arm { z.compiler("aarch64-linux-gnu-gcc").flags(["-mgeneral-regs-only", "-mstrict-align"]); } else { z.compiler("gcc").flags(["-mno-sse", "-mno-mmx"]).flags(intel); }
    z.compile("osu_zstd");
    // Le istruzioni AES lavorano nei registri SSE: solo questo file li usa. Su ARM64 la cifratura dei dischi e' in Rust.
    println!("cargo:rerun-if-changed=xts");
    if !arm {
        cc::Build::new().file("xts/osu_xts.c").compiler("gcc").opt_level(3).pic(false).warnings(false).flags(comune).flags(["-maes", "-mno-avx"]).flags(intel).compile("osu_xts");
    }
    for p in ["ciao", "contatore", "calcolo", "intruso"] {
        println!("cargo:rerun-if-changed=../user/target/x86_64-unknown-none/release/{p}");
    }
}
