# Wolmuti IA

Un modello linguistico piccolo che gira tutto sul computer, senza rete. Dal Terminale: `ia crea una cartella Vacanze` scrive il comando adatto e aspetta l'Invio. In inglese: `ai`.

Il programma sa anche spiegare un messaggio (`wolmuti-ia spiega it <messaggio>`), ma nelle prove ha dato consigli sbagliati o rischiosi, come eliminare il documento che non si riesce a salvare: per questo il Terminale non lo offre.

- **Modello**: Qwen3.5 da 0,8 miliardi di parametri, pesi a 8 bit, formato GGUF, licenza Apache 2.0. Non sta nel deposito. Il file usato nelle prove viene da Docker Hub (`ai/qwen3.5`, etichetta `0.8b-q8_0`), SHA-256 `0ad885ffd4bb022fc4f0d33a3308fa108ef8613159d3b3a67e23abca056b7a6c`. A 4 bit occupa meno, ma capisce molto meno.
- **Motore** (`src/`): Rust senza librerie esterne. AVX2 con ripiego su SSE2, più core. `calcolo.rs` prodotti e thread, `gguf.rs` lettura del file a blocchi, `modello.rs` gli strati, `parole.rs` testo e numeri, `riuso.rs` memoria riusata.
- **Sicurezza**: il motore propone e basta. Il nome del comando può solo venire dall'elenco di `kernel/src/comandi.rs`, senza quelli tecnici o che eliminano; niente segni speciali della shell. Il nucleo ricontrolla (`kernel/src/ia.rs`) e scrive la riga senza eseguirla. Il servizio gira con l'utente, chiude con seccomp le prese di rete e l'avvio di programmi, e si spegne dopo 10 minuti.
- **Memoria**: circa 1,1 GB mentre è acceso. Sotto 1,3 GB liberi non parte.

```
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
mkdir /tmp/ia   # con dentro modello.gguf e LICENZA.txt (testo della Apache 2.0)
WOLMUTI_IA=/tmp/ia target/x86_64-unknown-linux-musl/release/wolmuti-ia prepara /tmp/ia/modello.stato
make -C .. iso IA=/tmp/ia
```

`modello.stato` conserva i testi fissi già letti: va rifatto quando cambiano i comandi o `aiuto.rs`, altrimenti la prima domanda è più lenta.

Prove: `WOLMUTI_IA=/tmp/ia wolmuti-ia prova it prove/finale-it.txt`. Le richieste `sviluppo-*` sono servite a mettere a punto i testi, le `finale-*` no: per misurare dopo altre modifiche ne servono di nuove. Registri AVX fra processi: `tools/prove/avx/prova.c`.

Misure del 27 dicembre 2026, comando e file giusti sulle 66 richieste `finale-*`, quattro core a 2,1 GHz con AVX2, su Linux:

| Modello a 8 bit | File | Giuste | Secondi per richiesta |
| --- | --- | --- | --- |
| Qwen3.5 0,8 miliardi | 0,8 GB | 51 (25 it, 26 en) | 0,6-0,7 con 3 core |
| Qwen3.5 2 miliardi | 2,0 GB | 59 (29 it, 30 en) | 1,4-1,6 con 2 core |
