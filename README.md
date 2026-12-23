# OS Universale

Sistema operativo sperimentale scritto da zero in Rust, non basato su Linux o su altri kernel. Versione **0.6**: esegue senza modifiche programmi Linux a 64 bit e, attraverso Wine, programmi Windows a 32 e 64 bit, nelle finestre del suo desktop.

## Cosa c'è nella 0.6

- **App Linux**: il kernel offre le stesse chiamate di sistema di Linux, quindi i programmi di Ubuntu 24.04 girano così come sono.
- **App Windows**: doppio clic su un file `.exe` o `.msi`. Se ne occupa Wine 10, già incluso, che non riesce con tutti i programmi.
- **Applicazioni incluse**: Firefox, LibreOffice (Writer, Calc, Impress), VLC, il lettore PDF qpdfview.
- **Basi del sistema**: la memoria dei programmi chiusi viene recuperata, si usano tutti i core, funzionano dischi e CD SATA oltre a IDE, c'è l'audio.
- **Tastiera italiana**, che si può cambiare dalla Plancia.
- **Navigatore**: verifica i certificati HTTPS e mostra immagini PNG, JPEG e GIF.
- **Rete locale**: Esplora trova i computer vicini e apre le loro cartelle condivise.

## Ottenere la ISO

La ISO pesa circa 1 GB ed è divisa in tre parti. Scarica i quattro file della cartella `iso-0.6.0` in una stessa cartella di Windows e fai doppio clic su `unisci.bat`: crea `os-universale-0.6.0.iso` e controlla che sia integra. Su Linux e macOS: `cat os-universale-0.6.0.iso.parte? > os-universale-0.6.0.iso`.

## Requisiti della macchina virtuale

| Voce | Consigliato | Minimo |
| --- | --- | --- |
| Memoria | 4 GB | 2 GB, con una o due applicazioni aperte |
| Processori | 2-4 | 1 |
| Disco | 16 GB, SATA o IDE | 8 GB |
| Rete | Intel e1000 o e1000e | |
| Firmware | BIOS, oppure UEFI senza Secure Boot | |

### VMware Workstation o Player

1. File > New Virtual Machine > **Custom (advanced)** e scegli `os-universale-0.6.0.iso`.
2. Sistema: **Other**, versione **Other 64-bit**.
3. Memoria **4 GB**, 2 o più processori, disco **SATA** o **IDE** da 16 GB. Non usare SCSI né NVMe: non sono ancora supportati.
4. Rete **NAT** per navigare. Per vedere tutti i computer di casa in Esplora scegli **Bridged**.
5. Clicca dentro la finestra per usare mouse e tastiera (Ctrl+Alt per uscire).

A macchina spenta, puoi aprire il file `.vmx` con un editor di testo e aggiungere o cambiare queste righe:

- se non c'è l'audio: `sound.present = "TRUE"` e `sound.virtualDev = "hdaudio"`;
- se la scheda di rete non viene riconosciuta: `ethernet0.virtualDev = "e1000"`.

### VirtualBox

Tipo **Other/Unknown (64-bit)**, 4 GB di memoria, 2 o più processori (con **I/O APIC** attivo), dispositivo di puntamento **Mouse PS/2**, disco su SATA o IDE, audio **Intel HD Audio**, rete **Intel PRO/1000 MT Desktop**.

## Installare

Dalla Plancia: sezione Disco > **Installa su questo disco** > conferma. **Il disco viene cancellato del tutto.** Alla fine togli la ISO e riavvia. Le partizioni sono quattro:

| Partizione | Formato | A cosa serve |
| --- | --- | --- |
| Avvio | FAT16 | bootloader e due copie del sistema |
| Sistema | UFS | impostazioni, file personali e programmi Windows installati |
| Dati | exFAT | documenti, leggibili anche da Windows, macOS e Linux |
| Applicazioni | compressa | Firefox, LibreOffice, VLC, Wine e il resto |

Il sistema si può provare anche dal CD, ma allo spegnimento si perde tutto quello che hai salvato.

**Se hai la 0.5**: ti conviene reinstallare, dopo aver copiato altrove i tuoi file. L'aggiornamento cambia solo il sistema, perché nel vecchio disco manca la partizione delle applicazioni: per usarle dovresti tenere sempre inserito il CD.

**Per gli aggiornamenti futuri**: inserisci il nuovo CD, poi Plancia > Aggiornamenti > **Aggiorna ora**. Se qualcosa non va, **Usa l'altro slot** torna alla versione precedente.

Spegni sempre da Plancia > **Spegni**: i file cambiati dalle applicazioni vengono scritti sul disco ogni 15-60 secondi e allo spegnimento.

## Usare il desktop

- **Applicazioni** (nel dock, o tasto Windows) mostra i programmi inclusi.
- **Alt+Tab** cambia finestra, **Alt+F4** la chiude. I pallini riducono a icona, ingrandiscono e chiudono.
- **Esplora** apre con doppio clic PDF, video, musica, documenti Office, immagini, pagine web e programmi Windows. Le cartelle dei programmi sono in `/dati`.
- **Rete** (in Esplora): **Cerca computer** elenca quelli che condividono cartelle, **Aggiungi computer** ne cerca uno per nome o indirizzo IP. Se servono nome utente e password, Esplora li chiede: sono quelli del computer da aprire. Restano in memoria fino allo spegnimento.
- **Terminale**: `aiuto` elenca i comandi, `linux <comando>` esegue un comando di Ubuntu, per esempio `linux ls /usr/bin`. Per una shell completa apri **Shell Linux** dal menu Applicazioni.
- **Plancia** contiene aspetto, tastiera, disco, aggiornamenti e spegnimento.

La prima apertura di ogni applicazione è la più lenta.

## Limiti da conoscere

- **Firefox gira senza la sua protezione interna (sandbox)**, perché il sistema non ha ancora le funzioni che le servono, e lo segnala con un avviso. Evita siti di cui non ti fidi e operazioni delicate come la banca. I menu sono in inglese.
- Non c'è accelerazione grafica 3D: giochi e programmi 3D non funzionano.
- Le app Linux non hanno l'isolamento di un vero Linux: è un sistema sperimentale, non metterci dati importanti senza una copia.
- Non ci sono ancora driver USB, SCSI, NVMe e Wi-Fi. Android e macOS non sono supportati.
- La ricerca in rete usa SMB 2: i dispositivi con il solo SMB 1 non si aprono. I dati viaggiano firmati ma non cifrati.

## Compilare

Servono Rust (la versione in `rust-toolchain.toml`), xorriso, mtools e dosfstools. `make iso` crea il sistema senza applicazioni; per includerle prepara prima `applicazioni.img` seguendo [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md).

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
kernel/src/shell.rs       shell in italiano
kernel/src/mouse.rs       driver del mouse PS/2
kernel/src/gfx.rs         grafica 2D: rettangoli, trasparenze, testo
kernel/src/gui.rs         desktop: compositore, finestre, dock, Esplora, Plancia
kernel/src/ide.rs         driver IDE/ATA e ATAPI
kernel/src/block.rs       dispositivi a blocchi, partizioni MBR, disco in RAM
kernel/src/iso9660.rs     lettura del CD
kernel/src/fat.rs         FAT16/32 della partizione di avvio
kernel/src/exfat.rs       exFAT in lettura e scrittura
kernel/src/ufs.rs         file system nativo con giornale e permessi
kernel/src/vfs.rs         albero unico /cd /avvio /sistema /dati
kernel/src/install.rs     installazione e aggiornamenti A/B
kernel/src/settings.rs    impostazioni della Plancia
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
kernel/src/audio.rs       schede audio HD Audio, AC97, Ensoniq
kernel/src/syscall.rs     chiamate di sistema Linux (con signal, socket, pipe, tty, unix, proc)
kernel/src/fs.rs          file visti dai programmi Linux: raccolta, modifiche, /dati, /rete
kernel/src/image.rs       lettura della raccolta compressa di applicazioni
kernel/src/store.rs       salvataggio su disco dei file cambiati dalle applicazioni
kernel/src/ponte.rs       collegamento tra le finestre X11 e il desktop
kernel/src/launch.rs      menu Applicazioni e apertura dei file
tools/linux/              come si prepara la raccolta (LEGGIMI.md)
tools/mkapp.py            comprime la raccolta in applicazioni.img
pacchetti/indice.txt      deposito di pacchetti copiato sul CD
tools/mkdisk.py           crea l'immagine di avvio copiata dall'installatore
user/src/lib.rs           libreria di sistema per i programmi utente
user/src/bin/*.rs         programmi utente (ciao, contatore, calcolo, intruso, tabelline, dado, orologio)
kernel/linker.ld          il kernel vive a 0xffffffff80000000 (higher half)
limine.conf               menu di avvio
```

## Prossimi passi

Sandbox di Firefox, driver USB e NVMe, NTFS ed ext4, app Android.

## Licenze

OS Universale: MIT oppure Apache 2.0, a scelta. Limine: BSD-2-Clause. Le applicazioni incluse mantengono le proprie licenze: Firefox e LibreOffice MPL 2.0, Wine LGPL 2.1, VLC e qpdfview GPL 2, più i pacchetti di Ubuntu (`/usr/share/doc/*/copyright`).
