# Wolmuti AI

Un modello linguistico piccolo che gira tutto sul computer, senza rete. Dal Terminale: `ia crea una cartella Vacanze` scrive il comando adatto e aspetta l'Invio. In inglese: `ai`. Dal desktop: il pulsante Wolmuti AI accanto a Orbita (`kernel/src/gui/assistente.rs`), dove il comando parte solo con Esegui.

**Problemi**: dalla frase il modello riconosce solo di quale problema si parla, tra gli otto di `PROBLEMI` in `src/aiuto.rs` (stesso ordine di `NAMES` in `kernel/src/diagnosi.rs`). Controlli, rimedi e testi stanno in `diagnosi.rs`: ogni rimedio parte con un pulsante, poi si ricontrolla e si chiede se è risolto. Alla fine si apre il feedback già scritto (problema, controlli, soluzione, esito), da rileggere prima di Invia. I problemi si possono anche scegliere a mano: per quello il modello non serve.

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
python3 ../tools/mkia.py /tmp/ia   # misure e impronte nel kernel (kernel/src/ia.txt)
make -C .. iso IA=/tmp/ia
```

**Sul disco**: installazione e aggiornamento dalla ISO copiano i due file in `/sistema/ia` (se dopo resta almeno 1 GB). Chi aggiorna via Internet li scarica dalla finestra Wolmuti AI: `modello.gguf` e `modello.stato` vanno quindi pubblicati nella release indicata da `WEB` in `kernel/src/ia.rs`, identici a quelli usati per `mkia.py`. Per le prove vale `/sistema/config/indirizzo-aggiornamenti.txt`.

`modello.stato` conserva i testi fissi già letti: va rifatto quando cambiano i comandi o `aiuto.rs`, altrimenti la prima domanda è più lenta.

**Lingue**: italiano e inglese hanno il loro stato in `modello.stato`. Francese, portoghese e spagnolo partono dallo stato inglese e leggono in più gli esempi di `ALTRE` in `src/aiuto.rs`, fuori dall'impronta: `modello.stato` non cambia. Il risultato si conserva in `~/.cache/wolmuti-ai/` (28 MB per lingua). Le parole frequenti che non passano dal modello stanno in `kernel/src/parole.rs`.

Misure del 31 dicembre 2026 sulle richieste mai usate per i testi (`seconda-*`), comando e file giusti: francese 24 su 28, portoghese 26 su 28, spagnolo 27 su 28. Problemi (`problemi-finale-*`): 11 su 12, 11 su 12, 12 su 12.

Prove: `WOLMUTI_IA=/tmp/ia wolmuti-ia prova it prove/finale-it.txt`. Le richieste `sviluppo-*` sono servite a mettere a punto i testi, le `finale-*` no: per misurare dopo altre modifiche ne servono di nuove. Registri AVX fra processi: `tools/prove/avx/prova.c`.

Misure del 27 dicembre 2026, comando e file giusti sulle 66 richieste `finale-*`, quattro core a 2,1 GHz con AVX2, su Linux:

| Modello a 8 bit | File | Giuste | Secondi per richiesta |
| --- | --- | --- | --- |
| Qwen3.5 0,8 miliardi | 0,8 GB | 53 (28 it, 25 en) | 0,6-0,7 con 3 core |
| Qwen3.5 2 miliardi | 2,0 GB | 59 (29 it, 30 en) | 1,4-1,6 con 2 core |

Problemi riconosciuti al primo colpo dal modello piccolo: 32 su 34 sulle frasi `problemi-finale-*`, mai usate per i testi; 45 su 52 su quelle `problemi-*`, usate per metterli a punto.
