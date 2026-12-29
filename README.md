# Universal OS by wolmuti

*[English version](README.en.md)*

**Versione 1.3.1 beta, solo per studio e test.** Sistema operativo sperimentale con un nucleo scritto da zero in Rust. Apre programmi Linux, Windows e Mac con processore Intel, e app Android. È gratuito, in italiano e in inglese, e arriva senza garanzia: non usarlo per la banca, il lavoro o dati importanti.

## Cosa c'è di nuovo nella 1.3.1

- **Tastiera e mouse** su VirtualBox: niente lettere ripetute, puntatore preciso.
- **Acrobat Reader** non si chiude più da solo e non resta fermo su finestre vuote; i PDF si aprono con lui.
- **Inkscape** non si chiude più quando scrivi un testo.
- **Menu** nelle finestre del sistema, pulsanti per ridurle e ingrandirle, e **Apri con**.
- **Terminale**: riaperto è pulito, apre file e programmi per nome.
- Se un programma Windows si chiude da solo, il sistema ne dice il motivo.

## Cosa c'è di nuovo nella 1.3

- **Grafica nuova**: sfondo Alba, vetro, barre arrotondate, programmi accanto a Orbita, orologio e riquadri sulla scrivania.
- **Programmi Windows più complessi**: Acrobat Reader si installa dal file .exe di Adobe, si apre in italiano, legge e stampa. Si aprono anche Scribus, Inkscape e Audacity.
- **Stampa dai programmi Windows**, anche in PDF.
- **Programmi per ARM a 64 bit**, Windows e Linux, su un computer normale.
- **Programmi Mac**: anche Sequel Pro e Transmission.
- **Gestione attività** come quella di Windows: programmi, processore, memoria, disco e rete.
- **Terminale**: i comandi più usati di Windows, PowerShell e Mac, e circa 200 di Linux, anche senza Internet.
- **Wolmuti AI** risponde subito alle richieste frequenti e alle domande sul manuale, riassume un testo e lo traduce in inglese.
- **VMware ESXi**: molto meno lavoro a vuoto per il processore.

## Cosa c'era nella 1.2.1

- **LibreOffice per Windows a 64 bit** e file **.msi** con l'avanzamento.

## Cosa c'era nella 1.2

- **Wolmuti AI**: scrivi una richiesta o un problema con parole tue. Propone un comando o un rimedio e lo esegue solo se premi il pulsante. Gira tutta sul computer.
- **Desktop**: tasto destro, Copia, Taglia e Incolla, avanzamento di ogni installazione, carattere più fine.
- **Bluetooth**: mouse, tastiere, cuffie e casse.
- **Stampanti, scanner e webcam USB.**
- **Portatili**: batteria, luminosità, coperchio, touchpad e sospensione leggera.
- **Cartella personale cifrata**, con codice di recupero.
- **Wi-Fi WPA3** e **prova sul computer** dalla chiavetta, senza toccare il disco.

## Cosa c'era nella 1.1

- **Copia di sicurezza dell'intero computer**: a orario, con password, su un altro disco o in una cartella di rete. Si ripristina anche avviando dalla ISO.
- **Programmi Windows**: LibreOffice si apre senza Wine e scrive, salva e riapre i documenti.
- **Programmi Mac**: Skim apre i PDF, cerca nel testo e salva le note. Solo per processori Intel.
- **Android**: filmati e musica, cartella in comune con Universal OS, avvio più veloce. Le app non vedono più le cartelle personali del sistema.
- **Programmi Linux a 32 bit.**

## Cosa c'era nella 1.0

- **Aspetto**: un solo pulsante in basso a sinistra, nove sfondi con scritte in rilievo, tema chiaro e scuro, menu della rete in alto.
- **Avvio e installazione**: una sola finestra; scelta del disco, RAID software 0, 1 e 10, scelta delle partizioni, creazione dell'utente.
- **Android completo**, senza niente di Google, dallo Store. I file .apk si aprono con un doppio clic.
- **Programmi Windows**: molti si aprono con il nostro strato, senza Wine, che resta come riserva.
- **Programmi Mac con finestre**: i primi, da file .dmg, .pkg e .zip. Solo per processori Intel.
- **Rete**: driver di Linux per le schede via cavo e Wi-Fi più comuni.
- **Condivisione** di cartelle con permessi e rete da sfogliare.
- **Utilità disco, gestione periferiche, scrittura su NTFS.**
- **Codice libero**, licenza GNU GPL versione 2.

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

1. `python3 tools/mkaggiornamento.py uscita 6 --sistema 1.3.1 kernel --app 1.3.1 applicazioni.img` prepara i file.
2. In [universal-os-releases](https://github.com/wolmuti/universal-os-releases) crea una release con il tag scritto in `aggiornamento.txt` e allega `kernel` e `applicazioni.img`. Il modello di Wolmuti AI resta quello della release v1.2.0: non toglierla.
3. Metti `aggiornamento.txt` in `da-firmare/` nel ramo `main`: parte "Firma aggiornamento", che firma solo dopo l'approvazione. La chiave privata sta solo nei Secret dell'ambiente `firma`: mai in un file del deposito, in chat o nei registri.
4. Copia i due file firmati nella radice di `main`.

## Limiti da conoscere

- La 1.3 è stata provata solo in QEMU, con apparecchi simulati: mai con stampanti, webcam, radio Bluetooth, schede Wi-Fi o portatili veri.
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
kernel/src/lingua.rs      testi in italiano e inglese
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

Il codice di Universal OS è software libero sotto GNU GPL versione 2 ([testo](kernel/testi/gpl-2.txt), [avviso](LICENZA.txt)), senza garanzia. Limine, i caratteri Inter, JetBrains Mono, Liberation e DejaVu e le librerie usate mantengono le proprie licenze, con i testi completi in Informazioni > Licenze open source. I programmi che installi li scegli tu e restano sotto la licenza di chi li fa. Universal OS non contiene file di Microsoft o di Apple e non è collegato a loro.
