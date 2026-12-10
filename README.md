# OS Universale

Sistema operativo sperimentale scritto da zero in Rust, non basato su Linux o su altri kernel.
L'obiettivo a lungo termine è un microkernel con "personalità" che eseguono app Linux, Windows,
Android e macOS. Stato attuale: **versione 0.5, rete, Navigatore e gestore pacchetti**. Il kernel si avvia su macchine virtuali e PC
(BIOS e UEFI), apre un desktop grafico con finestre e mouse, esegue programmi utente separati
in ring 3, ognuno con la propria memoria, e li alterna con uno scheduler preemptive.

## Cosa fa già

- Avvio con il bootloader Limine, sia da BIOS legacy sia da UEFI
- Console grafica sul framebuffer, con font Noto Sans Mono e lettere accentate
- Log anche sulla porta seriale COM1
- GDT, TSS e IDT: le eccezioni della CPU vengono intercettate invece di bloccare la macchina
- Timer di sistema a 100 Hz e tastiera PS/2 tramite interrupt
- Lettura della mappa della memoria, heap del kernel da 4 MiB, allocatore di frame fisici
- Desktop grafico: barra superiore con orologio, dock, finestre trascinabili con il mouse
  (Terminale con la shell, Sistema, Processi aggiornata ogni secondo), doppio buffer
- Driver del mouse PS/2, driver IDE per dischi e CD, orologio reale (RTC)
- File system: exFAT (lettura e scrittura), UFS nativo con journaling e permessi, FAT e ISO 9660
- Installazione su disco e aggiornamenti A/B senza reinstallare
- Rete: driver per le schede Intel PRO/1000 (e1000 ed e1000e, quelle predefinite di VirtualBox,
  VMware e QEMU), stack TCP/IP smoltcp con DHCP, DNS, TCP e ping
- HTTP e HTTPS (TLS 1.3, collegamento cifrato; il certificato del sito non viene ancora verificato)
- Navigatore: browser nativo per pagine HTML semplici, con link, moduli di ricerca, cronologia,
  rotellina del mouse. Niente JavaScript né immagini
- Gestore pacchetti: `pacchetti` elenca, installa e rimuove programmi da depositi sul CD o in rete
- Paginazione gestita dal kernel: ogni processo ha il proprio spazio di indirizzamento
- Caricatore di eseguibili ELF64 (lo stesso formato di Linux)
- Processi in ring 3, scheduler preemptive round-robin (quanto di 20 ms), sleep e yield
- Chiamate di sistema native via `int 0x80`: write, exit, yield, sleep, getpid, uptime
- Protezione: un programma che legge la memoria del kernel viene terminato, il sistema continua
- Programmi di prova: `ciao`, `contatore`, `calcolo` (CPU al 100%), `intruso` (test di sicurezza)
- Shell con i comandi `programmi`, `esegui <nome>`, `ps`, `uccidi <pid>`, `aiuto`, `info`, `cpu`, `mem`, `mappa`, `tempo`, `eco`, `alloca`, `frame`,
  `colori`, `pulisci`, `int3`, `riavvia`, `spegni`

La tastiera usa per ora il layout americano (US): alcuni simboli sono in posizioni diverse
rispetto alla tastiera italiana; lettere, numeri, spazio e Invio funzionano normalmente.

## Avvio in Oracle VirtualBox (7.x)

1. Nuova macchina: nome `OS Universale`, immagine ISO `os-universale.iso`.
   Tipo **Other**, versione **Other/Unknown (64-bit)**. Spunta "Skip Unattended Installation" se compare.
2. Hardware: memoria **512 MB**, **1 CPU**. "Enable EFI" può essere attivo o spento.
3. Disco: crea un disco virtuale nuovo da **almeno 2 GB** (serve per installare; per la sola
   prova dal CD puoi anche non metterlo).
4. Prima di avviare apri Impostazioni:
   - Sistema > Scheda madre > Dispositivo di puntamento: **Mouse PS/2**.
   - Archiviazione: disco e CD devono stare sotto un **controller IDE** (è il predefinito per
     "Other"). Se stanno sotto SATA, aggiungi un controller IDE e spostali lì: il driver SATA
     (AHCI) non esiste ancora.
5. Avvia. Clicca dentro la finestra per catturare il mouse (Ctrl destro per liberarlo).

## Avvio in VMware Workstation (17.x) o VMware Player

1. File > New Virtual Machine > **Custom (advanced)**.
2. Compatibilità predefinita; "Installer disc image file (iso)": `os-universale.iso`.
3. Sistema guest: **Other**, versione **Other 64-bit**. Firmware: BIOS o UEFI (con UEFI togli
   la spunta a Secure Boot).
4. Memoria **512 MB**, 1 processore. Rete: **NAT**.
5. Tipo di disco: **IDE**, nuovo disco da almeno 2 GB. Il CD di solito è già IDE: controlla in
   Settings che "CD/DVD" sia su IDE e non su SATA.
6. Avvia e clicca dentro per usare mouse e tastiera (Ctrl+Alt per uscire).

Per la rete VMware usa la scheda **e1000** con "Other 64-bit". Se il comando `rete` dice che la
scheda non è supportata (succede se la VM usa vmxnet3), spegni la VM, apri il file `.vmx` con un
editor e imposta `ethernet0.virtualDev = "e1000"`.

## Rete, Navigatore e pacchetti

In VirtualBox la scheda predefinita (Rete > Scheda 1 > **NAT**, tipo **Intel PRO/1000 MT
Desktop**) funziona già. All'avvio il sistema chiede un indirizzo con il DHCP.

- `rete` mostra scheda, indirizzo, gateway e DNS; `rete dns 1.1.1.1` usa un DNS a scelta
- `ping <nome>`, `risolvi <nome>`, `scarica <url> <file>` (per esempio `scarica example.com /dati/pagina.html`)
- `naviga <indirizzo>` apre il **Navigatore**, che trovi anche nel dock. Nella barra puoi
  scrivere un indirizzo o delle parole da cercare. Doppio clic su un file `.html` in Esplora lo apre
- `pacchetti` elenca i programmi installabili, `pacchetti installa <nome>` li installa in
  `/sistema/app`, poi si avviano con `esegui <nome>`. `pacchetti rimuovi <nome>` li toglie.
  Il deposito del CD viene copiato sul disco durante l'installazione; `pacchetti sorgente <url>`
  aggiunge un deposito in rete (una cartella con `indice.txt` e i file dei programmi)

I pacchetti sono programmi nativi di OS Universale. Le app Linux, Windows, Android e macOS
(per esempio Firefox) arriveranno con le "personalità" della Fase 2 e successive.

## Installare sul disco

Dalla Plancia: sezione Disco > **Installa su questo disco** > conferma. In circa un minuto il
sistema crea tre partizioni:

| Partizione | Formato | A cosa serve |
| --- | --- | --- |
| Avvio (32 MiB) | FAT16 | bootloader e due copie del sistema (slot A e B) |
| Sistema (1/4 del disco, max 8 GB) | UFS, nativo | impostazioni e cartelle utente, con journaling e permessi |
| Dati (il resto) | exFAT | documenti, leggibili e scrivibili da Windows, macOS, Linux e Android |

Poi togli l'ISO dalla VM (o metti il disco prima del CD nell'ordine di avvio) e riavvia.
Le impostazioni della Plancia e i file creati restano dopo lo spegnimento.

## Aggiornare senza reinstallare

1. Inserisci nella VM il CD di una versione più nuova, con il sistema installato già avviato.
2. Plancia > Aggiornamenti > **Aggiorna ora** (oppure il comando `aggiorna`).
3. Il nuovo kernel va nello slot libero (A o B) e diventa quello predefinito; partizione di
   sistema e dati non vengono toccate. Riavvia.
4. Se qualcosa non va: **Usa l'altro slot** (o `cambiaslot`), oppure scegli la versione
   precedente nel menu di avvio.

## Usare il desktop

- **Esplora**: a sinistra i dischi (Dati, Sistema, Avvio, CD). Doppio clic per aprire cartelle
  e file di testo; pulsanti per nuova cartella, nuovo file, elimina; in Sistema anche "Privato"
  per cambiare i permessi.
- **Plancia**: il pannello di controllo. Ogni impostazione è una frase: tocca le parole
  colorate per cambiarle (colore, sfondo, velocità del mouse, orologio, utente o
  amministratore). Da qui si installa e si aggiorna.
- Trascina una finestra tenendo premuto il tasto sinistro sulla sua barra del titolo.
- Il pallino rosso in alto a destra chiude la finestra; i pulsanti del dock la riaprono
  (o la nascondono, se è già in primo piano).
- La tastiera scrive nel Terminale, che si apre da solo quando premi un tasto. Se in primo piano
  c'è il Navigatore, la tastiera va a lui: clicca il Terminale per tornare alla shell.

## Prova rapida della Fase 1

```
esegui contatore
esegui calcolo
ps
esegui intruso
```

`contatore` e `calcolo` girano insieme mentre la shell resta utilizzabile; `ps` mostra i
processi e i cambi di contesto; `intruso` viene fermato quando tenta di leggere il kernel.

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
kernel/src/http.rs        client HTTP e HTTPS (TLS 1.3 con embedded-tls)
kernel/src/html.rs        lettore HTML del Navigatore
kernel/src/pkg.rs         gestore pacchetti
pacchetti/indice.txt      deposito di pacchetti copiato sul CD
tools/mkdisk.py           crea l'immagine di avvio copiata dall'installatore
user/src/lib.rs           libreria di sistema per i programmi utente
user/src/bin/*.rs         programmi utente (ciao, contatore, calcolo, intruso, tabelline, dado, orologio)
kernel/linker.ld          il kernel vive a 0xffffffff80000000 (higher half)
limine.conf               menu di avvio
```

## Prossimi passi

Verifica dei certificati HTTPS, immagini nel Navigatore; driver SATA (AHCI), NVMe e USB
(mouse e tastiera); lettura e scrittura di NTFS ed ext4;
cartella utente in un'immagine ext4 dentro la partizione di sistema; IPC a messaggi e
capability, APIC e più core (SMP). Poi la Fase 2: la personalità Linux, che traduce le
syscall Linux per eseguire programmi come busybox senza ricompilarli.

## Licenza

MIT oppure Apache 2.0, a scelta. Limine è distribuito con la sua licenza BSD-2-Clause.
