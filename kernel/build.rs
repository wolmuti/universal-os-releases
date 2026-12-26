fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg=-T{dir}/linker.ld");
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-changed=zstd");
    cc::Build::new()
        .file("zstd/osu_zstd.c")
        .includes(["zstd/libc", "zstd", "zstd/common"])
        .compiler("gcc")
        .opt_level(2)
        .pic(false)
        .warnings(false)
        .flags(["-fno-pic", "-fno-pie", "-ffreestanding", "-fno-stack-protector", "-mno-sse", "-mno-mmx", "-mno-red-zone", "-mcmodel=kernel", "-fcf-protection=none"])
        .compile("osu_zstd");
    // Le istruzioni AES lavorano nei registri SSE: solo questo file li usa.
    println!("cargo:rerun-if-changed=xts");
    cc::Build::new()
        .file("xts/osu_xts.c")
        .compiler("gcc")
        .opt_level(3)
        .pic(false)
        .warnings(false)
        .flags(["-fno-pic", "-fno-pie", "-ffreestanding", "-fno-stack-protector", "-maes", "-mno-avx", "-mno-red-zone", "-mcmodel=kernel", "-fcf-protection=none"])
        .compile("osu_xts");
    for p in ["ciao", "contatore", "calcolo", "intruso"] {
        println!("cargo:rerun-if-changed=../user/target/x86_64-unknown-none/release/{p}");
    }
}
