**Versione beta, solo per studio e test, senza garanzia.** *English below.*

### Da scaricare
- **universal-os-1.3.0.iso** (circa 1 GB): per macchine virtuali, DVD e chiavette. È il file che serve a quasi tutti.
- **Manuale-Universal-OS-1.3.0-ITA.pdf**: manuale illustrato in italiano.
- `universal-os-1.3.0-sorgenti.zip` e `universal-os-1.3.0-componenti-sorgenti.tar`: codice sorgente nostro e dei componenti di altri (Linux, ACPICA, GNUstep, QEMU, BusyBox, LZFSE, libreria C).
- `universal-os-1.3.0-SHA256.txt`: codici di controllo.
- `kernel` e `applicazioni.img`: li scarica da solo l'aggiornamento di Universal OS, non servono a mano.

### Novità

#### Aggiunto
- Acrobat Reader per Windows: si installa dal file .exe completo di Adobe, si apre in italiano, legge e stampa i PDF.
- Installatori .exe di Windows che contengono un .msi, anche con il loro aggiornamento.
- Stampa dai programmi Windows, con in più Salva in PDF.
- Si aprono anche Scribus, Inkscape e Audacity per Windows, Sequel Pro e Transmission per Mac.
- Programmi Windows e Linux per processori ARM a 64 bit su un computer normale: vengono tradotti mentre girano, quindi più lenti.
- Gestione attività, con Ctrl+Maiusc+Esc: programmi, processore, memoria, disco, rete e programmi all’avvio.
- Terminale: i comandi più usati di Windows, PowerShell e Mac, e circa 200 di Linux, anche senza Internet.
- Wolmuti AI risponde subito alle richieste frequenti e alle domande sul manuale, riassume un testo e lo traduce in inglese.

#### Modificato
- Grafica nuova: sfondo Alba, vetro, barre arrotondate, programmi accanto a Orbita, orologio e riquadri sulla scrivania.
- Le app Android mostrano il loro vero nome.
- Manuali aggiornati, con schermate nuove.

#### Risolto
- Molto meno lavoro a vuoto per il processore con le schede di VMware ESXi: la macchina non resta più occupata a riposo.
- Alcuni programmi Windows mostravano solo l’inglese o si chiudevano aprendo la finestra Apri.

Dalla 1.2 e dalla 1.1 si aggiorna in Pannello di controllo, Aggiornamenti: documenti, impostazioni e utenti restano. Se hai già Wolmuti AI non devi riscaricarla.

### Da sapere
La 1.3.0 è stata provata solo in QEMU, mai su computer veri. In Acrobat Reader la modalità protetta, che isola i PDF pericolosi, è spenta: aprici solo PDF di cui ti fidi. Mancano alcuni suoi piccoli programmi di servizio a 32 bit. Microsoft Office non si installa: al suo posto c’è LibreOffice. I programmi Mac per i soli processori Apple non vanno. La stampa è stata provata su una stampante di rete simulata e in PDF; in un PDF salvato da Acrobat può comparire un riquadro più scuro dietro un’immagine trasparente. La correzione per ESXi è stata misurata con schede simulate, mai su un ESXi vero. Nel Terminale alcuni comandi di altri sistemi funzionano solo nelle forme più comuni. Come nella 1.2, gli apparecchi sono stati provati solo simulati: mai con stampanti, scanner, webcam, radio Bluetooth, schede Wi-Fi o portatili veri. Il Bluetooth non ha ancora microfono, chiamate, LE Audio e scambio di file. La webcam si usa solo con Fotocamera. In sospensione lo schermo è spento e i processori sono fermi, ma il consumo resta più alto che in altri sistemi. Wolmuti AI è un modello piccolo e può sbagliare: leggi il comando prima di premere Esegui. Cartella cifrata: senza password e codice di recupero i documenti sono persi; la 1.1, Windows e macOS non la aprono; restano in chiaro le impostazioni, le password di rete, i dati interni di Android e i nomi dei file dei programmi. Installala in una macchina virtuale o su un computer di prova.

---

**Beta version, for study and testing only, without warranty.**

### Downloads
- **universal-os-1.3.0.iso** (about 1 GB): for virtual machines, DVDs and USB sticks. The file almost everyone needs.
- **User-Guide-Universal-OS-1.3.0-ENG.pdf**: illustrated manual in English.
- `universal-os-1.3.0-sorgenti.zip` and `universal-os-1.3.0-componenti-sorgenti.tar`: our source code and that of third-party components (Linux, ACPICA, GNUstep, QEMU, BusyBox, LZFSE, C library).
- `universal-os-1.3.0-SHA256.txt`: checksums.
- `kernel` and `applicazioni.img`: the Universal OS updater downloads them by itself, you do not need them.

### What is new

#### Added
- Acrobat Reader for Windows: it installs from Adobe’s full .exe file, opens, reads and prints PDFs.
- Windows .exe installers that contain an .msi, including their update.
- Printing from Windows programs, plus Save as PDF.
- Scribus, Inkscape and Audacity for Windows, Sequel Pro and Transmission for Mac open too.
- Windows and Linux programs for 64-bit ARM processors on an ordinary computer: they are translated while they run, so they are slower.
- Task manager, with Ctrl+Shift+Esc: programs, processor, memory, disk, network and startup programs.
- Terminal: the most used Windows, PowerShell and Mac commands, and about 200 Linux ones, even without the Internet.
- Wolmuti AI answers frequent requests and questions about the manual at once, summarises a text and translates it into English.

#### Changed
- New look: Dawn wallpaper, glass, rounded bars, programs next to Orbit, clock and panels on the desktop.
- Android apps show their real name.
- Updated manuals, with new screenshots.

#### Fixed
- Far less idle work for the processor with VMware ESXi cards: the machine no longer stays busy at rest.
- Some Windows programs showed only English or closed when opening the Open window.

From 1.2 and 1.1 you can update in Control panel, Updates: documents, settings and users stay. If you already have Wolmuti AI you do not need to download it again.

### Good to know
1.3.0 was tested only in QEMU, never on real computers. In Acrobat Reader the protected mode, which isolates dangerous PDFs, is off: use it only for PDFs you trust. Some of its small 32-bit helper programs are missing. Microsoft Office does not install: use LibreOffice instead. Mac programs for Apple processors only do not work. Printing was tested with a simulated network printer and to PDF; in a PDF saved from Acrobat a darker box may appear behind a transparent picture. The ESXi fix was measured with simulated cards, never on a real ESXi. In the Terminal some commands from other systems work only in their most common forms. As in 1.2, devices were only simulated: never with real printers, scanners, webcams, Bluetooth radios, Wi-Fi cards or laptops. Bluetooth has no microphone, calls, LE Audio or file transfer yet. The webcam works only in Camera. In suspend the screen is off and the processors are stopped, but it uses more power than other systems. Wolmuti AI is a small model and can be wrong: read the command before you press Run. Encrypted folder: without the password and the recovery code the documents are lost; 1.1, Windows and macOS cannot open it; settings, network passwords, Android's internal data and the names of program files stay unencrypted. Install it in a virtual machine or on a test computer.
