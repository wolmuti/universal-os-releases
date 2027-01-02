# Wolmuti OS

*[English version](README.en.md)*

**Versione 2.0.0 beta, solo per studio e test.** Sistema operativo sperimentale con un nucleo scritto da zero in Rust. Apre programmi Linux, Windows e Mac con processore Intel, e app Android. È gratuito, in cinque lingue, e arriva senza garanzia: non usarlo per la banca, il lavoro o dati importanti.

## Cosa c'è di nuovo nella 2.0.0

- Installazione anche su computer e macchine virtuali ARM64, in forma sperimentale: solo con avvio UEFI, programmi Linux dallo Store, provata solo in emulazione.
- Cifratura di tutto il disco, a scelta durante l'installazione: password all'avvio, codice di recupero, cambio della password dal Pannello di controllo.
- VPN WireGuard e firewall, acceso di fabbrica, in Pannello di controllo, Rete.
- Desktop remoto sulla rete di casa, spento di fabbrica, con password.
- Portachiavi per le password, cifrato con una password principale.
- Utente ospite, che non lascia tracce, e controllo dei genitori: orari, minuti al giorno, Internet sì o no.
- Antivirus a richiesta con ClamAV, dallo Store: controlla una cartella o i documenti e mette in quarantena.
- Lettore dello schermo, prima versione: legge a voce finestre, pulsanti e avvisi del sistema.
- Accessibilità: alto contrasto, lente, ingrandimento dello schermo al 125, 150 e 200%, pulsanti raggiungibili con il tasto Tab.
- Quattro scrivanie e finestre affiancate con la tastiera.
- Centro notifiche nella campanella, con «Non disturbare».
- Registrazione dello schermo e cattura di una zona.
- Pannello delle emoji e scorciatoie da tastiera a scelta per i programmi.
- Programmi nuovi: Orologio e sveglie, Note veloci, Meteo, Registratore vocale, Telefono per scambiare file con un codice QR.
- Wolmuti AI: modello più capace a scelta, ricerca dei documenti dal contenuto, guida all'impostazione giusta, traduzione nelle cinque lingue come bozza da rileggere.
- Store: pagina Compatibilità con i programmi provati, aggiornamento automatico ogni settimana, disinstallazione che toglie anche le impostazioni se lo chiedi.
- Casse e cuffie USB.
- Chiavetta di installazione creata dall'Utilità disco.
- «Riporta come nuovo», che tiene i documenti, e «Porta i file dal vecchio computer».
- Riquadri sulla scrivania (Oggi, Computer, Note, Meteo), cinque stili pronti e finestre che compaiono sfumando.
- Avvio più rapido del sistema installato: nelle nostre prove in emulazione circa un terzo del tempo di prima.
- Più programmi funzionano: nelle nostre prove 29 su 29 per Linux, 22 su 26 per Windows, 11 su 22 per Mac, 27 su 30 per Android.
- Manuale con un capitolo sulle funzioni nuove, nelle cinque lingue.

Le novità delle versioni precedenti sono nelle [release](https://github.com/wolmuti/wolmuti-os-releases/releases).

## Macchina virtuale

| Voce | Consigliato | Minimo |
| --- | --- | --- |
| Memoria | 4 GB, 6 GB per Android completo | 2 GB |
| Processori | 2-4 | 1 |
| Disco | 32 GB | 8 GB, senza programmi grandi |
| Firmware | BIOS, oppure UEFI senza Secure Boot | |

In VirtualBox scegli **Other/Unknown (64-bit)**, in VMware **Other 64-bit**. Gli altri consigli, uno per ogni programma, sono nel primo capitolo del manuale.

## Installare o aggiornare

Avvia dalla ISO e premi **Installa sul computer**. Se usi tutto il disco, il contenuto viene cancellato; prima di scrivere vedi un riepilogo. Se hai già una versione precedente premi **Aggiorna un'installazione**: documenti, impostazioni e utenti restano. Fai comunque prima una copia di ciò che conta.

## Aggiornamenti firmati

1. `python3 tools/mkaggiornamento.py uscita 10 --sistema 2.0.0 kernel --app 2.0.0 applicazioni.img` prepara i file.
2. In [wolmuti-os-releases](https://github.com/wolmuti/wolmuti-os-releases) crea una release con il tag scritto in `aggiornamento.txt` e allega `kernel` e `applicazioni.img`. Il modello di Wolmuti AI resta quello della release v1.2.0: non toglierla.
3. Metti `aggiornamento.txt` in `da-firmare/` nel ramo `main`: parte "Firma aggiornamento", che firma solo dopo l'approvazione. La chiave privata sta solo nei Secret dell'ambiente `firma`: mai in un file del deposito, in chat o nei registri.
4. Copia i due file firmati nella radice di `main`.

## Limiti da conoscere

- Funziona su processori Intel e AMD a 64 bit. La versione ARM64 è sperimentale, provata solo in emulazione, senza Wolmuti AI e senza programmi Windows, Mac e Android.
- Il sistema è stato provato solo in QEMU, con apparecchi simulati: mai con stampanti, webcam, radio Bluetooth, schede Wi-Fi o portatili veri.
- Wi-Fi: senza reti aziendali e chiavette USB.
- Bluetooth: senza microfono delle cuffie, chiamate, LE Audio e scambio di file.
- La webcam si usa solo con Fotocamera, non dai programmi.
- La sospensione spegne lo schermo e ferma i processori, ma consuma più di quella di altri sistemi.
- Wolmuti AI è un modello piccolo e può sbagliare: leggi il comando prima di premere Esegui.
- Cartella cifrata: senza password e codice di recupero i documenti sono persi, e la 1.1 non la apre.
- Android: la prima accensione richiede alcuni minuti; mancano le app legate a Google; tutte le app possono leggere la memoria condivisa di Android.
- Programmi Mac: i pochi provati sono Skim, Seashore, Sequel Pro, Transmission e TigerVNC. Quelli in Swift, Electron o solo per processori Apple non vanno.
- Molti programmi Windows usano funzioni che ancora mancano. Microsoft Office non si installa. Niente giochi 3D.
- Acrobat Reader gira con la sua modalità protetta spenta: solo PDF di cui ti fidi. Accesso, cloud, prove a pagamento e firma sono spenti: il suo browser interno qui non parte.
- La lentezza su VMware ESXi è stata corretta e misurata con apparecchi simulati, mai su un ESXi vero.
- Mancano audio USB, grafica 3D e Secure Boot.
- Non c'è un antivirus.

## Compilare

Servono Rust (la versione in `rust-toolchain.toml`), busybox-static, qemu-user-static, xorriso, mtools, dosfstools, gcc, mingw-w64 e le librerie di sviluppo di X11. I passaggi sono in [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md).

## Struttura

```
kernel/src/main.rs        avvio, richieste a Limine, sequenza di inizializzazione, panico
kernel/src/console.rs     console grafica sul framebuffer
kernel/src/serial.rs      porta seriale COM1
kernel/src/gdt.rs         GDT e TSS
kernel/src/interrupts.rs  IDT, eccezioni, PIC, timer, tastiera
kernel/src/memory.rs      mappa della memoria, heap, frame fisici
kernel/src/paging.rs      spazi di indirizzamento dei processi
kernel/src/elf.rs         caricatore ELF64
kernel/src/process.rs     processi, scheduler, chiamate di sistema
kernel/src/programs.rs    programmi utente inclusi nell'immagine
kernel/src/shell.rs       comandi del Terminale
kernel/src/mouse.rs       driver del mouse PS/2
kernel/src/usb.rs         mouse, tavolette e tastiere USB (UHCI, xHCI)
kernel/src/ospite.rs      macchine virtuali: puntatore, appunti, schermo
kernel/src/vbox.rs        VirtualBox: mouse, appunti, cartelle condivise, schermo
kernel/src/vmware.rs      VMware: mouse, appunti, schermo
kernel/src/schermo.rs     cambio di risoluzione dal vivo
kernel/src/gfx.rs         grafica 2D: rettangoli, trasparenze, testo
kernel/src/gui.rs         desktop: compositore, finestre, barra, Esplora, Navigatore
kernel/src/gui/             Orbita, Pannello di controllo, Store, dialoghi, Personalizza, Aggiorna ora
kernel/src/lingua.rs      testi nelle cinque lingue; francese, portoghese e spagnolo in kernel/testi/lingue
kernel/src/sfondi.rs      sfondi disegnati dal sistema
kernel/src/ide.rs         driver IDE/ATA e ATAPI
kernel/src/block.rs       dispositivi a blocchi, partizioni MBR, disco in RAM
kernel/src/iso9660.rs     lettura del CD
kernel/src/fat.rs         FAT16/32 della partizione di avvio
kernel/src/exfat.rs       exFAT in lettura e scrittura
kernel/src/ufs.rs         file system nativo con giornale e permessi
kernel/src/vfs.rs         albero unico /cd /avvio /sistema /dati
kernel/src/install.rs     installazione, slot A/B e copie delle applicazioni
kernel/src/aggiorna.rs    ricerca, firma e installazione degli aggiornamenti
kernel/src/settings.rs    impostazioni salvate
kernel/src/pci.rs         bus PCI
kernel/src/e1000.rs       driver di rete Intel PRO/1000
kernel/src/nic.rs         schede di rete: virtio, vmxnet3, PCnet, RTL8139, DEC 21140
kernel/src/net.rs         stack TCP/IP (smoltcp): DHCP, DNS, TCP, ping
kernel/src/random.rs      numeri casuali (ChaCha20)
kernel/src/http.rs        client HTTP e HTTPS (rustls, certificati verificati)
kernel/src/html.rs        lettore HTML del Navigatore
kernel/src/pic.rs         immagini PNG, JPEG e GIF
kernel/src/smb.rs         computer e cartelle condivise della rete (SMB 2)
kernel/src/pkg.rs         gestore pacchetti
kernel/src/negozio.rs     Store
kernel/src/guardia.rs     permessi, difesa dai ransomware, copie dei documenti
kernel/src/utenti.rs      utenti e password
kernel/src/comandi.rs     aiuto e completamento del Terminale
kernel/src/smp.rs         avvio e coordinamento dei core
kernel/src/ahci.rs        driver SATA
kernel/src/nvme.rs        driver NVMe
kernel/src/scsi.rs        driver PVSCSI, LSI SAS e MegaRAID
kernel/src/virtio.rs      dischi virtio
kernel/src/audio.rs       schede audio HD Audio, AC97, Ensoniq
kernel/src/syscall.rs     chiamate di sistema Linux (con signal, socket, pipe, tty, unix, proc)
kernel/src/fs.rs          file visti dai programmi Linux: strato, modifiche, /dati, /rete
kernel/src/image.rs       lettura dello strato compresso per i programmi
kernel/src/store.rs       salvataggio su disco dei file cambiati dalle applicazioni
kernel/src/ponte.rs       collegamento tra le finestre X11 e il desktop
kernel/src/launch.rs      avvio delle applicazioni e apertura dei file
kernel/src/finestre.rs    finestre dei programmi Windows
windows/                  il nostro livello Windows (DLL a 32 e 64 bit) e il Blocco note
tools/linux/              lo strato per i programmi e gli script dello Store (LEGGIMI.md)
tools/mac/                caricatore dei programmi Mac da terminale
tools/linux/osu-comandi   i comandi di Windows e Mac nel Terminale
tools/prova-comandi/      prove dei comandi del Terminale
tools/mkapp.py            comprime lo strato in applicazioni.img
ia/                       Wolmuti AI: il programma che fa girare il modello
tools/mkaggiornamento.py  prepara un aggiornamento da firmare
kernel/src/binder.rs      collegamento fra i processi di Android
kernel/src/android.rs     avvio di Android completo
kernel/src/schede.rs      schede di rete e Wi-Fi con i driver di Linux
kernel/src/raid.rs        RAID software 0, 1 e 10
kernel/src/ntfs.rs        NTFS in lettura; ntfs_scrivi.rs in scrittura
kernel/src/condividi.rs   cartelle condivise in rete
tools/android/            preparazione di Android completo
tools/manuale/            manuali in PDF
tools/prove/              prove dei file system sulla macchina di sviluppo
tools/firma/              programma Windows che crea le chiavi e firma
tools/vulnerabilita.py    controllo quotidiano dei componenti (Actions)
chiavi/aggiornamenti.pub  chiave pubblica di chi pubblica gli aggiornamenti
pacchetti/indice.txt      deposito di pacchetti copiato sul CD
tools/mkdisk.py           crea l'immagine di avvio copiata dall'installatore
user/src/lib.rs           libreria di sistema per i programmi utente
user/src/bin/*.rs         programmi utente (ciao, contatore, calcolo, intruso, tabelline, dado, orologio)
kernel/linker.ld          il kernel vive a 0xffffffff80000000 (higher half)
limine.conf               menu di avvio
```

## Licenze

Il codice di Wolmuti OS è software libero sotto GNU GPL versione 2 ([testo](kernel/testi/gpl-2.txt), [avviso](LICENZA.txt)), senza garanzia. Limine, i caratteri Inter, Montserrat, JetBrains Mono, Liberation e DejaVu e le librerie usate mantengono le proprie licenze, con i testi completi in Informazioni > Licenze open source. I programmi che installi li scegli tu e restano sotto la licenza di chi li fa. Wolmuti OS non contiene file di Microsoft o di Apple.

I nomi di altri prodotti sono citati solo per indicare la compatibilità e appartengono ai rispettivi titolari. Wolmuti non è collegata a loro né approvata da loro.

© 2026 Fly System di Toto Alex – wolmuti. Assistenza: support@wolmuti.com
