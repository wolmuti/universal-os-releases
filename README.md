# OS Universale

Sistema operativo sperimentale scritto da zero in Rust, non basato su Linux o su altri kernel.
L'obiettivo a lungo termine è un microkernel con "personalità" che eseguono app Linux, Windows,
Android e macOS. Stato attuale: **Fase 1 con il primo desktop**. Il kernel si avvia su macchine virtuali e PC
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
- Driver del mouse PS/2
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
2. Hardware: memoria **256 MB** (minimo 128 MB per il desktop), **1 CPU**.
   La casella "Enable EFI" può essere attiva o spenta: l'ISO funziona in entrambi i modi.
3. Disco: scegli **Do Not Add a Virtual Hard Disk** (il sistema non lo usa ancora) e conferma.
4. **Mouse (importante):** prima di avviare apri Impostazioni > Sistema > Scheda madre e imposta
   "Dispositivo di puntamento" su **Mouse PS/2**. Con "Tavoletta USB" il cursore non si muove,
   perché il driver USB non esiste ancora.
5. Avvia la macchina. Dopo 3 secondi nel menu di Limine parte il kernel e dopo un attimo
   compare il desktop.
6. Clicca dentro la finestra della VM: VirtualBox cattura mouse e tastiera e il cursore del
   sistema si muove. Scrivi `aiuto` e premi Invio. Per liberare il mouse premi il tasto Host
   (di solito Ctrl destro). Se il cursore non si muove, disattiva l'integrazione del mouse
   dal menu Input della finestra della VM (oppure Host+I).

Se usi EFI e compare un errore di Secure Boot: Impostazioni > Sistema > Scheda madre,
togli la spunta a **Enable Secure Boot**.

Facoltativo, per vedere il log seriale: Impostazioni > Porte seriali > Porta 1 > Abilita,
modalità "File grezzo", e indica un file di testo.

## Avvio in VMware Workstation (17.x) o VMware Player

1. File > New Virtual Machine > Typical.
2. "Installer disc image file (iso)": seleziona `os-universale.iso`.
   VMware dirà che non riconosce il sistema operativo: va bene.
3. Sistema guest: **Other**, versione **Other 64-bit**.
4. Nome a piacere; disco virtuale: lascia il valore proposto (non viene usato).
5. Customize Hardware: memoria **256 MB**, 1 processore. Chiudi e conferma con Finish.
6. Avvia la macchina e clicca dentro: VMware cattura mouse e tastiera e il cursore del sistema
   si muove (Ctrl+Alt per uscire). Il mouse PS/2 è già presente nelle VM VMware.

Se in modalità UEFI l'avvio fallisce per Secure Boot: VM > Settings > Options > Advanced,
togli la spunta a **Enable secure boot**, oppure scegli Firmware type **BIOS**.

## Compilare da sorgente (Linux o WSL2)

Servono: Rust tramite rustup (il file `rust-toolchain.toml` sceglie la versione nightly),
`git`, `make`, `gcc`, `xorriso` e, per provarlo, `qemu-system-x86_64` e `ovmf`.

```
sudo apt install build-essential git xorriso qemu-system-x86 ovmf
make            # crea os-universale.iso
make run        # avvia in QEMU con BIOS
make run-uefi   # avvia in QEMU con UEFI
```

## Usare il desktop

- Trascina una finestra tenendo premuto il tasto sinistro sulla sua barra del titolo.
- Il pallino rosso in alto a destra chiude la finestra; i pulsanti del dock la riaprono
  (o la nascondono, se è già in primo piano).
- La tastiera scrive sempre nel Terminale.
- Con schermi più stretti di 1200 pixel si apre solo il Terminale: Sistema e Processi sono nel dock.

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
kernel/src/gui.rs         desktop: compositore, finestre, dock, cursore
user/src/lib.rs           libreria di sistema per i programmi utente
user/src/bin/*.rs         programmi utente (ciao, contatore, calcolo, intruso)
kernel/linker.ld          il kernel vive a 0xffffffff80000000 (higher half)
limine.conf               menu di avvio
```

## Prossimi passi

Per completare la Fase 1: IPC a messaggi e capability, recupero della memoria dei processi
terminati, APIC al posto del PIC, avvio dei core secondari (SMP), primo driver in spazio utente
(virtio-blk) e un file system minimo. Poi la Fase 2: la personalità Linux, che traduce le
syscall Linux per eseguire programmi come busybox senza ricompilarli.

## Licenza

MIT oppure Apache 2.0, a scelta. Limine è distribuito con la sua licenza BSD-2-Clause.
