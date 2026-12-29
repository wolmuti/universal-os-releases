**Versione beta, solo per studio e test, senza garanzia.** *English below.*

### Da scaricare
- **universal-os-1.3.1.iso** (circa 1 GB): per macchine virtuali, DVD e chiavette. È il file che serve a quasi tutti.
- **Manuale-Universal-OS-1.3.1-ITA.pdf**: manuale illustrato in italiano.
- `universal-os-1.3.1-sorgenti.zip` e `universal-os-1.3.1-componenti-sorgenti.tar`: codice sorgente nostro e dei componenti di altri (Linux, ACPICA, GNUstep, QEMU, BusyBox, LZFSE, libreria C).
- `universal-os-1.3.1-SHA256.txt`: codici di controllo.
- `kernel` e `applicazioni.img`: li scarica da solo l'aggiornamento di Universal OS, non servono a mano.

### Novità

#### Aggiunto
- Menù nelle finestre del sistema, pulsanti per ridurle e ingrandirle, e la voce Apri con.
- Se un programma Windows si chiude da solo, il sistema ne dice il motivo e propone di riaprirlo.

#### Modificato
- I PDF si aprono con Acrobat Reader, quando è installato.
- Nel Terminale si aprono file e programmi scrivendone il nome.

#### Risolto
- VirtualBox: lettere ripetute con la tastiera e puntatore del mouse poco preciso.
- Acrobat Reader si chiudeva da solo dopo qualche secondo o restava fermo su finestre vuote.
- Inkscape si chiudeva scrivendo un testo.
- Dopo exit, il Terminale riaperto mostrava ancora il comando vecchio.

Dalla 1.3, dalla 1.2 e dalla 1.1 si aggiorna in Pannello di controllo, Aggiornamenti: documenti, impostazioni e utenti restano. Se hai già Wolmuti AI non devi riscaricarla.

### Da sapere
La 1.3.1 è stata provata in QEMU, mai su computer veri o su un ESXi vero; tastiera e mouse anche su VirtualBox. In Acrobat Reader la modalità protetta, che isola i PDF pericolosi, è spenta: aprici solo PDF di cui ti fidi. Il suo browser interno non parte, quindi accesso, cloud, firma, timbri e prove a pagamento non funzionano; le note si confermano con Ctrl+Invio. Microsoft Office non si installa: al suo posto c’è LibreOffice. I programmi Mac per i soli processori Apple non vanno. Stampanti, webcam, Wi-Fi e Bluetooth sono stati provati solo simulati. Wolmuti AI può sbagliare: leggi il comando prima di premere Esegui. Cartella cifrata: senza password e codice di recupero i documenti sono persi. Gli altri limiti sono nel manuale. Installala in una macchina virtuale o su un computer di prova.

---

**Beta version, for study and testing only, without warranty.**

### Downloads
- **universal-os-1.3.1.iso** (about 1 GB): for virtual machines, DVDs and USB sticks. The file almost everyone needs.
- **User-Guide-Universal-OS-1.3.1-ENG.pdf**: illustrated manual in English.
- `universal-os-1.3.1-sorgenti.zip` and `universal-os-1.3.1-componenti-sorgenti.tar`: our source code and that of third-party components (Linux, ACPICA, GNUstep, QEMU, BusyBox, LZFSE, C library).
- `universal-os-1.3.1-SHA256.txt`: checksums.
- `kernel` and `applicazioni.img`: the Universal OS updater downloads them by itself, you do not need them.

### What is new

#### Added
- Menus in the system windows, buttons to minimise and enlarge them, and Open with.
- If a Windows program closes by itself, the system tells you why and offers to open it again.

#### Changed
- PDFs open with Acrobat Reader, when it is installed.
- In the Terminal you can open files and programs by typing their name.

#### Fixed
- VirtualBox: repeated letters from the keyboard and an imprecise mouse pointer.
- Acrobat Reader closed by itself after a few seconds or stopped on empty windows.
- Inkscape closed when you typed text.
- After exit, a reopened Terminal still showed the old command.

From 1.3, 1.2 and 1.1 you can update in Control panel, Updates: documents, settings and users stay. If you already have Wolmuti AI you do not need to download it again.

### Good to know
1.3.1 was tested in QEMU, never on real computers or a real ESXi; keyboard and mouse also on VirtualBox. In Acrobat Reader the protected mode, which isolates dangerous PDFs, is off: use it only for PDFs you trust. Its internal browser does not start, so sign-in, cloud, signing, stamps and paid trials do not work; confirm notes with Ctrl+Enter. Microsoft Office does not install: use LibreOffice instead. Mac programs for Apple processors only do not work. Printers, webcams, Wi-Fi and Bluetooth were only simulated. Wolmuti AI can be wrong: read the command before you press Run. Encrypted folder: without the password and the recovery code the documents are lost. The other limits are in the manual. Install it in a virtual machine or on a test computer.
