# Universal OS

*[English version](README.en.md)*

Sistema operativo sperimentale scritto da zero in Rust, non basato su Linux o su altri kernel. Versione **0.7**: apre programmi Windows con un livello scritto da noi, programmi Linux a 64 bit così come sono, e si aggiorna da solo con file firmati. L'interfaccia è in italiano e in inglese.

## Cosa c'è di nuovo nella 0.7

- **Programmi Windows senza Wine**: i file `.exe` a 32 e 64 bit si aprono con il nostro livello Windows. Provati: Notepad++, 7-Zip, PuTTY e PuTTYgen. Se un programma usa funzioni che ancora mancano, lo apre Wine; si può spegnere in Impostazioni.
- **Orbita**, il nuovo menu: ricerca, programmi preferiti attorno all'orologio, cartelle, tutti i programmi, spegnimento.
- **Personalizza**: sette sfondi o una tua immagine, cinque colori, barra in basso, a sinistra o in alto. Il carattere è Inter.
- **Aggiorna ora**: aggiornamenti con firma digitale, sistema e applicazioni separati, ritorno alla versione precedente con un tocco.
- **Dischi**: NVMe, SCSI di VMware, SAS (LSI e MegaRAID) e virtio, oltre a SATA e IDE.
- **Italiano e inglese**, anche per i programmi. **Cestino** e **Blocco note**.

## Ottenere la ISO

La ISO pesa circa 1 GB ed è divisa in tre parti. Scarica i quattro file della cartella `iso-0.7.0` in una stessa cartella di Windows e fai doppio clic su `unisci.bat`: crea `universal-os-0.7.0.iso` e controlla che sia integra. Su Linux e macOS: `cat universal-os-0.7.0.iso.parte? > universal-os-0.7.0.iso`.

## Requisiti della macchina virtuale

| Voce | Consigliato | Minimo |
| --- | --- | --- |
| Memoria | 4 GB | 2 GB, con una o due applicazioni aperte |
| Processori | 2-4 | 1 |
| Disco | 16 GB, di qualunque tipo | 8 GB |
| Rete | Intel e1000 o e1000e | |
| Firmware | BIOS, oppure UEFI senza Secure Boot | |

### VMware Workstation o Player

1. File > New Virtual Machine > **Custom (advanced)** e scegli `universal-os-0.7.0.iso`.
2. Sistema: **Other**, versione **Other 64-bit**.
3. Memoria **4 GB**, 2 o più processori, disco da 16 GB. Vanno bene **NVMe**, **SATA**, **IDE** e **SCSI** con controller *Paravirtualized* o *LSI Logic SAS*. Non usare *LSI Logic* semplice né *BusLogic*.
4. Rete **NAT** per navigare. Per vedere tutti i computer di casa in Esplora scegli **Bridged**.
5. All'avvio dal CD scegli **italiano** o **English**. Clicca dentro la finestra per usare mouse e tastiera (Ctrl+Alt per uscire).

A macchina spenta, puoi aprire il file `.vmx` con un editor di testo e aggiungere o cambiare queste righe:

- se non c'è l'audio: `sound.present = "TRUE"` e `sound.virtualDev = "hdaudio"`;
- se la scheda di rete non viene riconosciuta: `ethernet0.virtualDev = "e1000"`.

### VirtualBox

Tipo **Other/Unknown (64-bit)**, 4 GB di memoria, 2 o più processori (con **I/O APIC** attivo), dispositivo di puntamento **Mouse PS/2**, disco su NVMe, SATA o IDE, audio **Intel HD Audio**, rete **Intel PRO/1000 MT Desktop**.

## Installare

Impostazioni > Disco > **Installa su questo disco** > conferma. **Il disco viene cancellato del tutto.** Alla fine togli la ISO e riavvia. Le partizioni sono quattro:

| Partizione | Formato | A cosa serve |
| --- | --- | --- |
| Avvio | FAT16 | bootloader e due copie del sistema |
| Sistema | UFS | impostazioni, file personali e programmi Windows installati |
| Dati | exFAT | documenti, leggibili anche da Windows, macOS e Linux |
| Applicazioni | compressa | due copie di Firefox, LibreOffice, VLC, Wine e del resto |

Il sistema si può provare anche dal CD, ma allo spegnimento si perde tutto quello che hai salvato.

**Dalla 0.6 o precedenti**: inserisci il CD della 0.7 e premi **Aggiorna ora** nella Plancia. Quando compare «Versione 0.7.0 scritta nello slot», riavvia: file e impostazioni restano. Dalla 0.5 conviene invece reinstallare, dopo aver copiato altrove i tuoi file.

Spegni sempre da Orbita o da Impostazioni > **Spegni**: i file cambiati dalle applicazioni vengono scritti sul disco ogni 15-60 secondi e allo spegnimento.

## Usare il desktop

- **Orbita** si apre con il tasto Windows o con il pulsante tondo della barra. Scrivi per cercare un programma, un file o un comando.
- **Alt+Tab** cambia finestra, **Alt+F4** la chiude. I pallini riducono a icona, ingrandiscono e chiudono.
- **Esplora** apre con doppio clic PDF, video, musica, documenti Office, immagini, pagine web e programmi Windows. Quello che elimini da Dati va nel **Cestino**. Con un'immagine selezionata, **Sfondo** la mette sul desktop.
- **Rete** (in Esplora): **Cerca computer** elenca quelli che condividono cartelle, **Aggiungi computer** ne cerca uno per nome o indirizzo IP. Se servono nome utente e password, Esplora li chiede: sono quelli del computer da aprire. Restano in memoria fino allo spegnimento.
- **Terminale**: `aiuto` elenca i comandi, `linux <comando>` esegue un comando di Ubuntu, per esempio `linux ls /usr/bin`. Per una shell completa apri **Shell Linux** da Orbita.
- **Impostazioni**: lingua, tastiera, mouse, disco, controllo quotidiano, uso di Wine, spegnimento.

La prima apertura di ogni applicazione è la più lenta.

## Aggiornamenti

**Aggiorna ora** cerca nel CD, nelle cartelle Dati, Scaricati e Aggiornamenti (anche dentro i file `.iso`), nelle cartelle di rete e su Internet. Una volta al giorno il controllo su Internet parte da solo, e avvisa se c'è una versione nuova o se quella in uso ha un problema di sicurezza noto. Niente si installa senza il tuo sì.

- Un aggiornamento senza firma, con una firma sbagliata, modificato o più vecchio di uno già visto viene rifiutato.
- La versione in uso resta sul disco: **torna indietro** la rimette al riavvio, per il sistema o per le sole applicazioni.
- Questa ISO non contiene ancora la chiave pubblica che riconosce gli aggiornamenti autentici. Per aggiungerla: metti in Dati un file `chiave-aggiornamenti.txt` con la chiave, diventa amministratore in Impostazioni > Sicurezza e in Aggiorna ora premi **importala**.

### Pubblicare un aggiornamento

1. Con `firma-universal-os.exe` crea le chiavi, una volta sola. La chiave privata resta sul tuo computer, protetta da password, più una copia su una chiavetta: non va messa su GitHub, in chat o nelle cartelle condivise.
2. `python3 tools/mkaggiornamento.py uscita 1 --sistema 0.7.1 kernel --app 0.7.1 applicazioni.img` prepara i file. Il numero cresce a ogni pubblicazione. Sistema e applicazioni si possono pubblicare anche da soli.
3. Con lo stesso programma firma `uscita/aggiornamento.txt`: crea `aggiornamento.firma`.
4. In [universal-os-releases](https://github.com/wolmuti/universal-os-releases) crea una release con il tag scritto in `aggiornamento.txt` e allega `kernel` e `applicazioni.img`; poi carica `aggiornamento.txt` e `aggiornamento.firma` nel ramo `main`.

Ogni giorno GitHub confronta i componenti (`tools/componenti.txt` e le librerie del kernel) con le vulnerabilità note che hanno già una correzione, e apre una segnalazione in questo deposito. Parte quando il file `.github/workflows/vulnerabilita.yml` è nel ramo `main`.

## Limiti da conoscere

- Il livello Windows è giovane: molti programmi usano funzioni che ancora mancano e passano a Wine, che non riesce con tutti. Gli installatori `.msi` usano sempre Wine.
- **Firefox gira senza la sua protezione interna (sandbox)**, perché il sistema non ha ancora le funzioni che le servono, e lo segnala con un avviso. Evita siti di cui non ti fidi e operazioni delicate come la banca. I menu sono in inglese.
- Non c'è un antivirus, né un avviso sui programmi non firmati.
- Non c'è accelerazione grafica 3D: giochi e programmi 3D non funzionano.
- Le app Linux e Windows non sono isolate dal resto: è un sistema sperimentale, non metterci dati importanti senza una copia.
- Non ci sono ancora driver USB e Wi-Fi. I dischi con settori da 4096 byte non si possono usare per l'avvio. Android e macOS non sono supportati.
- La ricerca in rete usa SMB 2: i dispositivi con il solo SMB 1 non si aprono. I dati viaggiano firmati ma non cifrati.

## Compilare

Servono Rust (la versione in `rust-toolchain.toml`), xorriso, mtools e dosfstools. `make iso` crea il sistema senza applicazioni; per includerle serve anche mingw-w64 e `applicazioni.img`, preparata seguendo [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md).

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
kernel/src/gfx.rs         grafica 2D: rettangoli, trasparenze, testo
kernel/src/gui.rs         desktop: compositore, finestre, barra, Esplora, Impostazioni, Navigatore
kernel/src/gui/             menu Orbita, Personalizza, Aggiorna ora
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
kernel/src/net.rs         stack TCP/IP (smoltcp): DHCP, DNS, TCP, ping
kernel/src/random.rs      numeri casuali (ChaCha20)
kernel/src/http.rs        client HTTP e HTTPS (rustls, certificati verificati)
kernel/src/html.rs        lettore HTML del Navigatore
kernel/src/pic.rs         immagini PNG, JPEG e GIF
kernel/src/smb.rs         computer e cartelle condivise della rete (SMB 2)
kernel/src/pkg.rs         gestore pacchetti
kernel/src/smp.rs         avvio e coordinamento dei core
kernel/src/ahci.rs        driver SATA
kernel/src/nvme.rs        driver NVMe
kernel/src/scsi.rs        driver PVSCSI, LSI SAS e MegaRAID
kernel/src/virtio.rs      dischi virtio
kernel/src/audio.rs       schede audio HD Audio, AC97, Ensoniq
kernel/src/syscall.rs     chiamate di sistema Linux (con signal, socket, pipe, tty, unix, proc)
kernel/src/fs.rs          file visti dai programmi Linux: raccolta, modifiche, /dati, /rete
kernel/src/image.rs       lettura della raccolta compressa di applicazioni
kernel/src/store.rs       salvataggio su disco dei file cambiati dalle applicazioni
kernel/src/ponte.rs       collegamento tra le finestre X11 e il desktop
kernel/src/launch.rs      avvio delle applicazioni e apertura dei file
kernel/src/finestre.rs    finestre dei programmi Windows
windows/                  il nostro livello Windows (DLL a 32 e 64 bit) e il Blocco note
tools/linux/              come si prepara la raccolta (LEGGIMI.md)
tools/mkapp.py            comprime la raccolta in applicazioni.img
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

Permessi per ogni applicazione, avviso sui programmi non firmati, sandbox di Firefox, più programmi Windows senza Wine, driver USB, NTFS ed ext4.

## Licenze

Universal OS: MIT oppure Apache 2.0, a scelta. Limine: BSD-2-Clause. Carattere Inter: SIL Open Font License 1.1. Le applicazioni incluse mantengono le proprie licenze: Firefox e LibreOffice MPL 2.0, Wine LGPL 2.1, VLC e qpdfview GPL 2, più i pacchetti di Ubuntu (`/usr/share/doc/*/copyright`).
