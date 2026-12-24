# Universal OS by wolmuti

*[English version](README.en.md)*

**Versione 0.9 beta, solo per studio e test.** Sistema operativo sperimentale scritto da zero in Rust, non basato su Linux o su altri kernel. Apre programmi Windows con uno strato scritto da noi, programmi Linux a 64 bit così come sono programmi Mac da terminale e una parte delle app Android. L'interfaccia è in italiano e in inglese. È gratuito, non si vende e arriva senza garanzia: non usarlo per la banca, il lavoro o dati importanti.

## Cosa c'è di nuovo nella 0.9

- **App Android**: lo Store ha un gruppo di app libere prese da F-Droid e provate una per una; si possono aprire anche file `.apk`. I componenti (Android Translation Layer, dai pacchetti di Alpine Linux) si scaricano con la prima app, non sono nella ISO.
- **Computer veri**: tastiere, mouse, hub, chiavette e dischi USB, schede di rete Intel e Realtek, adattatori USB e telefono in tethering, dischi con blocchi da 4 KiB, avvio da chiavetta.
- **Mac con processore Intel** senza chip T2: primo supporto, scritto dalle specifiche e non ancora provato su un Mac vero. Serve un adattatore di rete USB.
- **Hyper-V di seconda generazione**.
- **Programmi inclusi**: Blocco note, Calcolatrice, Calendario con promemoria, ricerca nei file, cattura dello schermo.
- **Copia di sicurezza** su chiavetta, disco o cartella di rete, anche ogni giorno da sola.
- **Stampa** sulle stampanti di rete senza installare driver.
- **Dischi di altri sistemi**: NTFS ed ext4 si leggono.
- **Carattere** dell'interfaccia rifinito e più leggibile.

## Macchina virtuale

| Voce | Consigliato | Minimo |
| --- | --- | --- |
| Memoria | 4 GB | 2 GB |
| Processori | 2-4 | 1 |
| Disco | 32 GB, di qualunque tipo | 8 GB, senza programmi grandi |
| Firmware | BIOS, oppure UEFI senza Secure Boot | |

- **VirtualBox** (dalla 6.1): tipo **Other/Unknown (64-bit)**, con **I/O APIC** attivo. Rete, disco e puntatore proposti vanno bene; audio **Intel HD Audio**. Per copiare e incollare con il tuo computer: Dispositivi > Appunti condivisi > Bidirezionale. Le cartelle condivise compaiono in `/condivise`. Le Guest Additions non servono.
- **VMware**: **Other 64-bit**; disco NVMe, SATA, IDE o SCSI *Paravirtualized* / *LSI Logic SAS* (non *LSI Logic* semplice né *BusLogic*). Se manca l'audio, a macchina spenta aggiungi al file `.vmx` la riga `sound.virtualDev = "hdaudio"`.
- **Proxmox e KVM**: le impostazioni proposte vanno bene; disco e rete anche virtio.
- **Hyper-V**: di **seconda generazione** con l'avvio protetto (Secure Boot) spento, oppure di **prima** con la scheda di rete legacy.

## Installare

Avvia dalla ISO, scegli la lingua, apri **Pannello di controllo > Dischi** e premi **Installa Universal OS**. **Il disco viene cancellato del tutto.** Alla fine togli la ISO e riavvia. Dalla ISO si può anche solo provare: ciò che salvi si perde allo spegnimento.

**Hai già la 0.7 o la 0.8**: avvia dalla ISO della 0.9 (non dal disco), apri **Pannello di controllo > Dischi** e premi **Aggiorna il sistema sul disco**. Documenti, impostazioni e file degli utenti restano; Firefox, LibreOffice e gli altri programmi Linux si riprendono dallo Store. La versione vecchia resta nel menu di avvio. Fai comunque prima una copia di ciò che conta. **Aggiorna ora** non vede la 0.9 nel CD, perché accetta solo aggiornamenti firmati.

| Partizione | Formato | A cosa serve |
| --- | --- | --- |
| Avvio | FAT16 | bootloader e due copie del sistema |
| Sistema | UFS | impostazioni, file personali, programmi installati |
| Dati | exFAT | documenti, leggibili anche da Windows, macOS e Linux |
| Strato | compressa | due copie dello strato per i programmi |

L'uso quotidiano è spiegato nel **manuale** sul desktop, che si apre anche dal Terminale con `manuale`.

## Aggiornamenti firmati

**Aggiorna ora** cerca nel CD, in Dati, in Scaricati, nelle cartelle di rete e su Internet, e accetta solo file firmati e più nuovi. La chiave pubblica che li riconosce è nella ISO. Per pubblicarne uno:

1. `python3 tools/mkaggiornamento.py uscita 1 --sistema 0.9.1 kernel --app 0.9.1 applicazioni.img` prepara i file. Il numero cresce a ogni pubblicazione.
2. Con `firma-universal-os.exe` e la tua chiave privata firma `uscita/aggiornamento.txt`: crea `aggiornamento.firma`. La chiave privata resta solo sul tuo computer, con una copia su una chiavetta: mai su GitHub, in chat o nelle cartelle condivise.
3. In [universal-os-releases](https://github.com/wolmuti/universal-os-releases) crea una release con il tag scritto in `aggiornamento.txt`, allega `kernel` e `applicazioni.img`, poi carica `aggiornamento.txt` e `aggiornamento.firma` nel ramo `main`.

Ogni giorno GitHub confronta i componenti con le vulnerabilità note e apre una segnalazione in questo deposito. Parte quando `.github/workflows/vulnerabilita.yml` è nel ramo `main`.

## Limiti da conoscere

- Provato in VirtualBox 7.0 e QEMU. I dispositivi di VMware, Proxmox e Hyper-V sono stati provati in simulazione, non nel programma vero. Mai provato da noi su computer veri o su Mac.
- Molti programmi Windows usano funzioni che ancora mancano; per quelli c'è Wine nello Store, che non riesce con tutti.
- Le app Mac con finestre e quelle per i soli processori Apple non funzionano.
- App Android: circa metà di quelle provate non si apre. Niente Play Store, servizi di Google o giochi 3D.
- Mancano Wi-Fi, Bluetooth, stampanti e audio USB, grafica 3D, webcam, Secure Boot. Mancano i driver della rete interna dei Mac.
- Non c'è un antivirus. Le difese riducono il rischio, non lo tolgono.
- I dischi con blocchi da 4096 byte si avviano solo con UEFI.

## Compilare

Servono Rust (la versione in `rust-toolchain.toml`), xorriso, mtools, dosfstools, gcc, mingw-w64 e le librerie di sviluppo di X11. I passaggi sono in [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md).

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
tools/mkapp.py            comprime lo strato in applicazioni.img
tools/mkaggiornamento.py  prepara un aggiornamento da firmare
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

## Prossimi passi

Driver Wi-Fi e Bluetooth, a cominciare dalle schede più diffuse; più app Android e più programmi Windows nel nostro strato.

## Licenze

Il codice di Universal OS è software libero sotto GNU GPL versione 2 ([testo](kernel/testi/gpl-2.txt), [avviso](LICENZA.txt)), senza garanzia. Limine, i caratteri Inter e JetBrains Mono e le librerie usate mantengono le proprie licenze, con i testi completi in Informazioni > Licenze open source. I programmi che installi li scegli tu e restano sotto la licenza di chi li fa. Universal OS non contiene file di Microsoft o di Apple e non è collegato a loro.
