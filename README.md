# OS Universale

Sistema operativo sperimentale scritto da zero in Rust, non basato su Linux o su altri kernel.
L'obiettivo a lungo termine è un microkernel con "personalità" che eseguono app Linux, Windows,
Android e macOS. Questa è la **Fase 0**: il kernel si avvia su PC reali e macchine virtuali
(BIOS e UEFI), mostra una console grafica e offre una piccola shell in italiano.

## Cosa fa già

- Avvio con il bootloader Limine, sia da BIOS legacy sia da UEFI
- Console grafica sul framebuffer, con font Noto Sans Mono e lettere accentate
- Log anche sulla porta seriale COM1
- GDT, TSS e IDT: le eccezioni della CPU vengono intercettate invece di bloccare la macchina
- Timer di sistema a 100 Hz e tastiera PS/2 tramite interrupt
- Lettura della mappa della memoria, heap del kernel da 4 MiB, allocatore di frame fisici
- Shell con i comandi `aiuto`, `info`, `cpu`, `mem`, `mappa`, `tempo`, `eco`, `alloca`, `frame`,
  `colori`, `pulisci`, `int3`, `riavvia`, `spegni`

La tastiera usa per ora il layout americano (US): alcuni simboli sono in posizioni diverse
rispetto alla tastiera italiana; lettere, numeri, spazio e Invio funzionano normalmente.

## Avvio in Oracle VirtualBox (7.x)

1. Nuova macchina: nome `OS Universale`, immagine ISO `os-universale.iso`.
   Tipo **Other**, versione **Other/Unknown (64-bit)**. Spunta "Skip Unattended Installation" se compare.
2. Hardware: memoria **256 MB** (bastano 64 MB), **1 CPU**.
   La casella "Enable EFI" può essere attiva o spenta: l'ISO funziona in entrambi i modi.
3. Disco: scegli **Do Not Add a Virtual Hard Disk** (il sistema non lo usa ancora) e conferma.
4. Avvia la macchina. Dopo 3 secondi nel menu di Limine parte il kernel.
5. Clicca dentro la finestra per catturare la tastiera e scrivi `aiuto`, poi Invio.
   Per liberare il mouse premi il tasto Host (di solito Ctrl destro).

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
6. Avvia la macchina e clicca dentro per usare la tastiera (Ctrl+Alt per uscire).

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

## Struttura

```
kernel/src/main.rs        avvio, richieste a Limine, sequenza di inizializzazione, panico
kernel/src/console.rs     console grafica sul framebuffer
kernel/src/serial.rs      porta seriale COM1
kernel/src/gdt.rs         GDT e TSS
kernel/src/interrupts.rs  IDT, eccezioni, PIC, timer, tastiera
kernel/src/memory.rs      mappa della memoria, heap, frame fisici
kernel/src/shell.rs       shell in italiano
kernel/linker.ld          il kernel vive a 0xffffffff80000000 (higher half)
limine.conf               menu di avvio
```

## Prossimi passi (Fase 1)

Paginazione gestita dal kernel, processi in spazio utente (ring 3) con syscall native,
scheduler preemptive, IPC a messaggi e capability, APIC al posto del PIC, avvio dei core
secondari (SMP), primo driver in spazio utente (virtio-blk).

## Licenza

MIT oppure Apache 2.0, a scelta. Limine è distribuito con la sua licenza BSD-2-Clause.
