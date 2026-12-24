# Universal OS by wolmuti

*[English version](README.en.md)*

**Versione 0.8 beta, solo per studio e test.** Sistema operativo sperimentale scritto da zero in Rust, non basato su Linux o su altri kernel. Apre programmi Windows con uno strato scritto da noi, programmi Linux a 64 bit così come sono e programmi Mac da terminale. L'interfaccia è in italiano e in inglese. È gratuito, non si vende e arriva senza garanzia: non usarlo per la banca, il lavoro o dati importanti.

## Cosa c'è di nuovo nella 0.8

**Correzione 0.8.1**: ciò che si scrive nella barra del Navigatore e nelle finestre di Esplora (nuovo nome, computer di rete) arriva nella finestra giusta e non nel Terminale.

- **Un solo file ISO, leggero, senza programmi di altri.** Nella ISO c'è solo il nostro sistema, con le librerie di programmazione elencate in Informazioni > Licenze open source.
- **Store**: scarica Firefox, LibreOffice, GIMP, VLC, Wine e altri dai siti ufficiali di chi li pubblica, quando lo decidi tu, e ne controlla la firma.
- **Macchine virtuali**: mouse preciso in VirtualBox, VMware, Proxmox e KVM; in VirtualBox anche appunti, cartelle condivise e schermo che segue la finestra; schede di rete virtio, vmxnet3, PCnet, Realtek 8139 e legacy di Hyper-V.
- **Pannello di controllo**: utenti e password, programmi divisi per sistema di origine, permessi, protezione, rete, schermo, suono, dischi, data e ora, aggiornamenti.
- **Sicurezza**: permessi per ogni programma, avviso sui programmi senza firma, Firefox nel suo recinto, blocco dei cambiamenti in massa tipici dei ransomware.
- **Recupero dei file**: Cestino con ripristino e copie automatiche dei documenti prima che un programma li cambi.
- **Rete**: indirizzo automatico o fisso. Le pagine Wi-Fi e Bluetooth ci sono, i driver delle schede radio no.
- **Programmi Mac da terminale** e più programmi Windows nel nostro strato.
- **Aiuto nel Terminale**, **manuale completo** sul desktop in italiano e inglese, **invio di feedback** dal menu Orbita.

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
- **Hyper-V**: macchina di **prima generazione** con la **scheda di rete legacy**. La seconda generazione non funziona ancora.

## Installare

Avvia dalla ISO, scegli la lingua, apri **Pannello di controllo > Dischi** e premi **Installa Universal OS**. **Il disco viene cancellato del tutto.** Alla fine togli la ISO e riavvia. Dalla ISO si può anche solo provare: ciò che salvi si perde allo spegnimento.

**Hai già la 0.7 o la 0.8.0**: avvia dalla ISO della 0.8.1 (non dal disco), apri **Pannello di controllo > Dischi** e premi **Aggiorna il sistema sul disco**. Documenti, impostazioni e file degli utenti restano; Firefox, LibreOffice e gli altri programmi Linux si riprendono dallo Store. La versione vecchia resta nel menu di avvio. Fai comunque prima una copia di ciò che conta. **Aggiorna ora** della 0.7 non vede la 0.8 nel CD, perché accetta solo aggiornamenti firmati.

| Partizione | Formato | A cosa serve |
| --- | --- | --- |
| Avvio | FAT16 | bootloader e due copie del sistema |
| Sistema | UFS | impostazioni, file personali, programmi installati |
| Dati | exFAT | documenti, leggibili anche da Windows, macOS e Linux |
| Strato | compressa | due copie dello strato per i programmi |

L'uso quotidiano è spiegato nel **manuale** sul desktop, che si apre anche dal Terminale con `manuale`.

## Aggiornamenti firmati

**Aggiorna ora** cerca nel CD, in Dati, in Scaricati, nelle cartelle di rete e su Internet, e accetta solo file firmati e più nuovi. La chiave pubblica che li riconosce è nella ISO. Per pubblicarne uno:

1. `python3 tools/mkaggiornamento.py uscita 1 --sistema 0.8.1 kernel --app 0.8.1 applicazioni.img` prepara i file. Il numero cresce a ogni pubblicazione.
2. Con `firma-universal-os.exe` e la tua chiave privata firma `uscita/aggiornamento.txt`: crea `aggiornamento.firma`. La chiave privata resta solo sul tuo computer, con una copia su una chiavetta: mai su GitHub, in chat o nelle cartelle condivise.
3. In [universal-os-releases](https://github.com/wolmuti/universal-os-releases) crea una release con il tag scritto in `aggiornamento.txt`, allega `kernel` e `applicazioni.img`, poi carica `aggiornamento.txt` e `aggiornamento.firma` nel ramo `main`.

Ogni giorno GitHub confronta i componenti con le vulnerabilità note e apre una segnalazione in questo deposito. Parte quando `.github/workflows/vulnerabilita.yml` è nel ramo `main`.

## Limiti da conoscere

- Provato in VirtualBox 7.0 e QEMU. I dispositivi di VMware, Proxmox e Hyper-V sono stati provati in simulazione, non nel programma vero. Mai provato su computer veri.
- Molti programmi Windows usano funzioni che ancora mancano; per quelli c'è Wine nello Store, che non riesce con tutti.
- Le app Mac con finestre, quelle per i soli processori Apple e le app Android non funzionano.
- Mancano Wi-Fi, Bluetooth, chiavette e stampanti USB, grafica 3D, stampa, webcam, Secure Boot.
- Non c'è un antivirus. Le difese riducono il rischio, non lo tolgono.
- I dischi con settori da 4096 byte non si possono usare per l'avvio.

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

Versione 0.9: app Android con F-Droid, driver per computer veri, installazione su Mac Intel.

## Licenze

Il codice di Universal OS è sotto la licenza di studio e prova in [LICENZA.txt](LICENZA.txt): gratuito, non vendibile, senza garanzia. Limine, il carattere Inter e le librerie usate mantengono le proprie licenze, con i testi completi in Informazioni > Licenze open source. I programmi che installi li scegli tu e restano sotto la licenza di chi li fa. Universal OS non contiene file di Microsoft o di Apple e non è collegato a loro.
