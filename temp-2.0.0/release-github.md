## Italiano

**Versione beta, solo per studio e test, senza garanzia.**

- **File per quasi tutti (PC con processore Intel o AMD a 64 bit):** `wolmuti-os-2.0.0-x64.iso`
- **Per computer ARM64 (sperimentale):** `wolmuti-os-2.0.0-arm64.iso`
- **Manuale:** `Manuale-Wolmuti-OS-2.0.0-ITA.pdf`
- **SHA-256:** `wolmuti-os-2.0.0-SHA256.txt`
- `kernel` e `applicazioni.img` li scarica da solo l’aggiornamento; `modello-grande.gguf` lo scarica Wolmuti AI se scegli il modello più capace; `sorgenti` sono i codici sorgente nostri e dei componenti di altri.

#### Aggiunto
- Installazione anche su computer e macchine virtuali ARM64, in forma sperimentale: solo con avvio UEFI, programmi Linux dallo Store, provata solo in emulazione.
- Cifratura di tutto il disco, a scelta durante l’installazione: password all’avvio, codice di recupero, cambio della password dal Pannello di controllo.
- VPN WireGuard e firewall, acceso di fabbrica, in Pannello di controllo, Rete.
- Desktop remoto sulla rete di casa, spento di fabbrica, con password.
- Portachiavi per le password, cifrato con una password principale.
- Utente ospite, che non lascia tracce, e controllo dei genitori: orari, minuti al giorno, Internet sì o no.
- Antivirus a richiesta con ClamAV, dallo Store: controlla una cartella o i documenti e mette in quarantena.
- Lettore dello schermo, prima versione: legge a voce finestre, pulsanti e avvisi del sistema.
- Accessibilità: alto contrasto, lente, ingrandimento dello schermo al 125, 150 e 200%, pulsanti raggiungibili con il tasto Tab.
- Quattro scrivanie e finestre affiancate con la tastiera.
- Centro notifiche nella campanella, con «Non disturbare».
- Registrazione dello schermo e cattura di una zona.
- Pannello delle emoji e scorciatoie da tastiera a scelta per i programmi.
- Programmi nuovi: Orologio e sveglie, Note veloci, Meteo, Registratore vocale, Telefono per scambiare file con un codice QR.
- Wolmuti AI: modello più capace a scelta, ricerca dei documenti dal contenuto, guida all’impostazione giusta, traduzione nelle cinque lingue come bozza da rileggere.
- Store: pagina Compatibilità con i programmi provati, aggiornamento automatico ogni settimana, disinstallazione che toglie anche le impostazioni se lo chiedi.
- Casse e cuffie USB.
- Chiavetta di installazione creata dall’Utilità disco.
- «Riporta come nuovo», che tiene i documenti, e «Porta i file dal vecchio computer».
- Riquadri sulla scrivania (Oggi, Computer, Note, Meteo), cinque stili pronti e finestre che compaiono sfumando.

#### Modificato
- Avvio più rapido del sistema installato: nelle nostre prove in emulazione circa un terzo del tempo di prima.
- Più programmi funzionano: nelle nostre prove 29 su 29 per Linux, 22 su 26 per Windows, 11 su 22 per Mac, 27 su 30 per Android.
- Manuale con un capitolo sulle funzioni nuove, nelle cinque lingue.

#### Risolto
- Un tasto premuto durante l’avvio poteva lasciare la tastiera muta o con i tasti scambiati.
- Un clic dentro un menu passava anche a ciò che stava sotto.
- Dopo «Riporta come nuovo» lingua, tastiera e fuso orario ora restano.

Dalla 1.5 e dalle versioni prima si aggiorna in Pannello di controllo, Aggiornamenti, oppure avviando la ISO e scegliendo «Aggiorna un’installazione»: documenti, impostazioni e utenti restano. Se hai già Wolmuti AI non devi riscaricarla.

**Da sapere.** Provata in QEMU, mai su computer veri. La versione ARM64 è sperimentale: niente Wolmuti AI e niente programmi Windows, Mac e Android. Restano fuori, rispetto al piano: secondo schermo, dettatura e sospensione vera. Il lettore dello schermo legge solo le finestre del sistema. Desktop remoto e scambio di file con il telefono non sono cifrati: usali solo sulla rete di casa. Con il disco cifrato, la partizione di avvio e i programmi di serie restano in chiaro. Microsoft Office non si installa: al suo posto c’è LibreOffice. I programmi Mac per i soli processori Apple e le app Android per i soli processori ARM non vanno su un PC. In Acrobat Reader la modalità protetta è spenta: aprici solo PDF di cui ti fidi. Stampanti, webcam, Wi-Fi, Bluetooth, casse USB e microfono sono stati provati solo simulati.

I nomi di altri prodotti sono citati solo per indicare la compatibilità e appartengono ai rispettivi titolari. Wolmuti non è collegata a loro né approvata da loro.

---

## English

**Beta version, for study and testing only, without warranty.**

- **The file almost everyone needs (PC with a 64-bit Intel or AMD processor):** `wolmuti-os-2.0.0-x64.iso`
- **For ARM64 computers (experimental):** `wolmuti-os-2.0.0-arm64.iso`
- **Manual:** `User-Guide-Wolmuti-OS-2.0.0-ENG.pdf`
- **SHA-256:** `wolmuti-os-2.0.0-SHA256.txt`
- The updater downloads `kernel` and `applicazioni.img` by itself; Wolmuti AI downloads `modello-grande.gguf` if you choose the more capable model; `sorgenti` holds our source code and that of third-party components.

#### Added
- Installation also on ARM64 computers and virtual machines, as an experiment: UEFI boot only, Linux programs from the Store, tested only in emulation.
- Full-disk encryption, optional during installation: password at startup, recovery code, password change from the Control Panel.
- WireGuard VPN and a firewall, on by default, in Control Panel, Network.
- Remote desktop on the home network, off by default, with a password.
- Keychain for passwords, encrypted with a main password.
- Guest user, which leaves no traces, and parental controls: hours, minutes per day, Internet on or off.
- On-demand antivirus with ClamAV, from the Store: checks a folder or the documents and moves files to quarantine.
- Screen reader, first version: reads aloud the system’s windows, buttons and notices.
- Accessibility: high contrast, magnifier, screen scaling at 125, 150 and 200%, buttons reachable with the Tab key.
- Four desktops and windows placed side by side with the keyboard.
- Notification centre in the bell, with “Do not disturb”.
- Screen recording and capture of an area.
- Emoji panel and keyboard shortcuts of your choice for programs.
- New programs: Clock and alarms, Quick notes, Weather, Voice recorder, Phone to exchange files with a QR code.
- Wolmuti AI: optional more capable model, search of documents by content, guidance to the right setting, translation into the five languages as a draft to reread.
- Store: Compatibility page with the tested programs, automatic update every week, uninstall that also removes settings if you ask.
- USB speakers and headphones.
- Installation stick created from Disk Utility.
- “Reset as new”, which keeps the documents, and “Bring the files from the old computer”.
- Cards on the desktop (Today, Computer, Notes, Weather), five ready-made styles and windows that fade in.

#### Changed
- Faster startup of the installed system: in our emulation tests about a third of the previous time.
- More programs work: in our tests 29 of 29 for Linux, 22 of 26 for Windows, 11 of 22 for Mac, 27 of 30 for Android.
- Manual with a chapter on the new features, in the five languages.

#### Fixed
- A key pressed during startup could leave the keyboard dead or with swapped keys.
- A click inside a menu also reached what was underneath.
- After “Reset as new” language, keyboard and time zone now stay.

From 1.5 and earlier versions you update in Control Panel, Updates, or by starting the ISO and choosing “Update an installation”: documents, settings and users stay. If you already have Wolmuti AI you do not need to download it again.

**Good to know.** Tested in QEMU, never on real computers. The ARM64 version is experimental: no Wolmuti AI and no Windows, Mac and Android programs. Left out, compared with the plan: second screen, dictation and real suspend. The screen reader reads only the system’s windows. Remote desktop and file exchange with the phone are not encrypted: use them only on the home network. With an encrypted disk, the boot partition and the built-in programs stay unencrypted. Microsoft Office does not install: LibreOffice takes its place. Mac programs for Apple processors only and Android apps for ARM processors only do not run on a PC. In Acrobat Reader protected mode is off: open only PDFs you trust. Printers, webcams, Wi-Fi, Bluetooth, USB speakers and the microphone were tested only simulated.

The names of other products are mentioned only to indicate compatibility and belong to their respective owners. Wolmuti is not connected to them or approved by them.

---

## Français

**Version bêta, réservée à l’étude et aux essais, sans garantie.**

- **Le fichier pour presque tout le monde (PC avec processeur Intel ou AMD 64 bits):** `wolmuti-os-2.0.0-x64.iso`
- **Pour les ordinateurs ARM64 (expérimental):** `wolmuti-os-2.0.0-arm64.iso`
- **Manuel:** `Manuel-Wolmuti-OS-2.0.0-FRA.pdf`
- **SHA-256:** `wolmuti-os-2.0.0-SHA256.txt`
- La mise à jour télécharge seule `kernel` et `applicazioni.img` ; Wolmuti AI télécharge `modello-grande.gguf` si tu choisis le modèle plus capable ; `sorgenti` contient notre code source et celui des composants d’autres auteurs.

#### Ajouté
- Installation aussi sur les ordinateurs et machines virtuelles ARM64, à titre expérimental : démarrage UEFI uniquement, programmes Linux depuis le Store, essayée uniquement en émulation.
- Chiffrement de tout le disque, au choix pendant l’installation : mot de passe au démarrage, code de récupération, changement du mot de passe depuis le Panneau de configuration.
- VPN WireGuard et pare-feu, activé d’origine, dans Panneau de configuration, Réseau.
- Bureau à distance sur le réseau de la maison, désactivé d’origine, avec mot de passe.
- Trousseau pour les mots de passe, chiffré avec un mot de passe principal.
- Utilisateur invité, qui ne laisse pas de traces, et contrôle parental : horaires, minutes par jour, Internet oui ou non.
- Antivirus à la demande avec ClamAV, depuis le Store : il vérifie un dossier ou les documents et met en quarantaine.
- Lecteur d’écran, première version : il lit à voix haute les fenêtres, les boutons et les avis du système.
- Accessibilité : contraste élevé, loupe, agrandissement de l’écran à 125, 150 et 200 %, boutons accessibles avec la touche Tab.
- Quatre bureaux et fenêtres côte à côte au clavier.
- Centre de notifications dans la cloche, avec « Ne pas déranger ».
- Enregistrement de l’écran et capture d’une zone.
- Panneau des émojis et raccourcis clavier au choix pour les programmes.
- Nouveaux programmes : Horloge et alarmes, Notes rapides, Météo, Enregistreur vocal, Téléphone pour échanger des fichiers avec un code QR.
- Wolmuti AI : modèle plus capable au choix, recherche des documents par leur contenu, guide vers le bon réglage, traduction dans les cinq langues comme brouillon à relire.
- Store : page Compatibilité avec les programmes essayés, mise à jour automatique chaque semaine, désinstallation qui enlève aussi les réglages si tu le demandes.
- Enceintes et casques USB.
- Clé d’installation créée depuis l’Utilitaire de disque.
- « Remettre à neuf », qui garde les documents, et « Apporter les fichiers de l’ancien ordinateur ».
- Cartes sur le bureau (Aujourd’hui, Ordinateur, Notes, Météo), cinq styles prêts et fenêtres qui apparaissent en fondu.

#### Modifié
- Démarrage plus rapide du système installé : dans nos essais en émulation, environ un tiers du temps d’avant.
- Plus de programmes fonctionnent : dans nos essais 29 sur 29 pour Linux, 22 sur 26 pour Windows, 11 sur 22 pour Mac, 27 sur 30 pour Android.
- Manuel avec un chapitre sur les nouvelles fonctions, dans les cinq langues.

#### Corrigé
- Une touche pressée pendant le démarrage pouvait laisser le clavier muet ou avec des touches échangées.
- Un clic dans un menu atteignait aussi ce qui se trouvait dessous.
- Après « Remettre à neuf », la langue, le clavier et le fuseau horaire restent maintenant.

Depuis la 1.5 et les versions précédentes, la mise à jour se fait dans Panneau de configuration, Mises à jour, ou en démarrant l’ISO et en choisissant « Mettre à jour une installation » : les documents, les réglages et les utilisateurs restent. Si tu as déjà Wolmuti AI, tu n’as pas à la retélécharger.

**À savoir.** Essayée dans QEMU, jamais sur de vrais ordinateurs. La version ARM64 est expérimentale : pas de Wolmuti AI ni de programmes Windows, Mac et Android. Restent en dehors, par rapport au plan : second écran, dictée et vraie mise en veille. Le lecteur d’écran ne lit que les fenêtres du système. Le bureau à distance et l’échange de fichiers avec le téléphone ne sont pas chiffrés : utilise-les seulement sur le réseau de la maison. Avec le disque chiffré, la partition de démarrage et les programmes de série restent en clair. Microsoft Office ne s’installe pas : LibreOffice le remplace. Les programmes Mac réservés aux processeurs Apple et les applications Android réservées aux processeurs ARM ne fonctionnent pas sur un PC. Dans Acrobat Reader, le mode protégé est désactivé : n’y ouvre que des PDF de confiance. Imprimantes, webcams, Wi-Fi, Bluetooth, enceintes USB et microphone ont été essayés uniquement en simulation.

Les noms d’autres produits sont cités uniquement pour indiquer la compatibilité et appartiennent à leurs propriétaires respectifs. Wolmuti n’est ni liée à eux ni approuvée par eux.

---

## Português

**Versão beta, só para estudo e testes, sem garantia.**

- **O ficheiro para quase todos (PC com processador Intel ou AMD de 64 bits):** `wolmuti-os-2.0.0-x64.iso`
- **Para computadores ARM64 (experimental):** `wolmuti-os-2.0.0-arm64.iso`
- **Manual:** `Manual-Wolmuti-OS-2.0.0-POR.pdf`
- **SHA-256:** `wolmuti-os-2.0.0-SHA256.txt`
- A atualização descarrega sozinha `kernel` e `applicazioni.img`; a Wolmuti AI descarrega `modello-grande.gguf` se escolheres o modelo mais capaz; `sorgenti` contém o nosso código-fonte e o dos componentes de outros autores.

#### Adicionado
- Instalação também em computadores e máquinas virtuais ARM64, de forma experimental: só com arranque UEFI, programas Linux a partir da Store, testada apenas em emulação.
- Cifragem de todo o disco, à escolha durante a instalação: palavra-passe no arranque, código de recuperação, mudança da palavra-passe no Painel de controlo.
- VPN WireGuard e firewall, ligada de origem, em Painel de controlo, Rede.
- Ambiente de trabalho remoto na rede de casa, desligado de origem, com palavra-passe.
- Porta-chaves para as palavras-passe, cifrado com uma palavra-passe principal.
- Utilizador convidado, que não deixa rasto, e controlo parental: horários, minutos por dia, Internet sim ou não.
- Antivírus a pedido com ClamAV, a partir da Store: verifica uma pasta ou os documentos e põe em quarentena.
- Leitor de ecrã, primeira versão: lê em voz alta as janelas, os botões e os avisos do sistema.
- Acessibilidade: alto contraste, lupa, ampliação do ecrã a 125, 150 e 200%, botões acessíveis com a tecla Tab.
- Quatro ambientes de trabalho e janelas lado a lado com o teclado.
- Centro de notificações na campainha, com «Não incomodar».
- Gravação do ecrã e captura de uma zona.
- Painel de emojis e atalhos de teclado à escolha para os programas.
- Programas novos: Relógio e alarmes, Notas rápidas, Meteorologia, Gravador de voz, Telemóvel para trocar ficheiros com um código QR.
- Wolmuti AI: modelo mais capaz à escolha, procura de documentos pelo conteúdo, guia até à definição certa, tradução nas cinco línguas como rascunho a rever.
- Store: página Compatibilidade com os programas testados, atualização automática todas as semanas, desinstalação que tira também as definições se o pedires.
- Colunas e auscultadores USB.
- Pen de instalação criada no Utilitário de disco.
- «Repor como novo», que mantém os documentos, e «Trazer os ficheiros do computador antigo».
- Cartões no ambiente de trabalho (Hoje, Computador, Notas, Meteorologia), cinco estilos prontos e janelas que aparecem a esbater.

#### Alterado
- Arranque mais rápido do sistema instalado: nos nossos testes em emulação, cerca de um terço do tempo anterior.
- Mais programas funcionam: nos nossos testes 29 em 29 para Linux, 22 em 26 para Windows, 11 em 22 para Mac, 27 em 30 para Android.
- Manual com um capítulo sobre as funções novas, nas cinco línguas.

#### Corrigido
- Uma tecla premida durante o arranque podia deixar o teclado mudo ou com as teclas trocadas.
- Um clique dentro de um menu chegava também ao que estava por baixo.
- Depois de «Repor como novo», a língua, o teclado e o fuso horário agora mantêm-se.

A partir da 1.5 e das versões anteriores atualiza-se em Painel de controlo, Atualizações, ou arrancando a ISO e escolhendo «Atualizar uma instalação»: documentos, definições e utilizadores ficam. Se já tens a Wolmuti AI não precisas de a descarregar outra vez.

**A saber.** Testada em QEMU, nunca em computadores verdadeiros. A versão ARM64 é experimental: sem Wolmuti AI e sem programas Windows, Mac e Android. Ficam de fora, em relação ao plano: segundo ecrã, ditado e suspensão verdadeira. O leitor de ecrã lê apenas as janelas do sistema. O ambiente de trabalho remoto e a troca de ficheiros com o telemóvel não são cifrados: usa-os só na rede de casa. Com o disco cifrado, a partição de arranque e os programas de série ficam sem cifra. O Microsoft Office não se instala: no seu lugar há o LibreOffice. Os programas Mac só para processadores Apple e as apps Android só para processadores ARM não funcionam num PC. No Acrobat Reader o modo protegido está desligado: abre só PDF em que confias. Impressoras, webcams, Wi-Fi, Bluetooth, colunas USB e microfone foram testados apenas simulados.

Os nomes de outros produtos são citados apenas para indicar a compatibilidade e pertencem aos respetivos titulares. A Wolmuti não está ligada a eles nem é aprovada por eles.

---

## Español

**Versión beta, solo para estudio y pruebas, sin garantía.**

- **El archivo para casi todos (PC con procesador Intel o AMD de 64 bits):** `wolmuti-os-2.0.0-x64.iso`
- **Para ordenadores ARM64 (experimental):** `wolmuti-os-2.0.0-arm64.iso`
- **Manual:** `Manual-Wolmuti-OS-2.0.0-SPA.pdf`
- **SHA-256:** `wolmuti-os-2.0.0-SHA256.txt`
- La actualización descarga sola `kernel` y `applicazioni.img`; Wolmuti AI descarga `modello-grande.gguf` si eliges el modelo más capaz; `sorgenti` contiene nuestro código fuente y el de los componentes de otros autores.

#### Añadido
- Instalación también en ordenadores y máquinas virtuales ARM64, de forma experimental: solo con arranque UEFI, programas Linux desde la Store, probada solo en emulación.
- Cifrado de todo el disco, a elegir durante la instalación: contraseña al arrancar, código de recuperación, cambio de la contraseña desde el Panel de control.
- VPN WireGuard y cortafuegos, encendido de fábrica, en Panel de control, Red.
- Escritorio remoto en la red de casa, apagado de fábrica, con contraseña.
- Llavero para las contraseñas, cifrado con una contraseña principal.
- Usuario invitado, que no deja rastro, y control parental: horarios, minutos al día, Internet sí o no.
- Antivirus a petición con ClamAV, desde la Store: revisa una carpeta o los documentos y pone en cuarentena.
- Lector de pantalla, primera versión: lee en voz alta las ventanas, los botones y los avisos del sistema.
- Accesibilidad: alto contraste, lupa, ampliación de la pantalla al 125, 150 y 200 %, botones accesibles con la tecla Tab.
- Cuatro escritorios y ventanas una al lado de otra con el teclado.
- Centro de notificaciones en la campana, con «No molestar».
- Grabación de la pantalla y captura de una zona.
- Panel de emojis y atajos de teclado a elegir para los programas.
- Programas nuevos: Reloj y alarmas, Notas rápidas, Tiempo, Grabadora de voz, Teléfono para intercambiar archivos con un código QR.
- Wolmuti AI: modelo más capaz a elegir, búsqueda de documentos por su contenido, guía hasta el ajuste correcto, traducción a los cinco idiomas como borrador que hay que revisar.
- Store: página Compatibilidad con los programas probados, actualización automática cada semana, desinstalación que quita también los ajustes si lo pides.
- Altavoces y auriculares USB.
- Memoria USB de instalación creada desde la Utilidad de discos.
- «Dejar como nuevo», que conserva los documentos, y «Traer los archivos del ordenador antiguo».
- Tarjetas en el escritorio (Hoy, Ordenador, Notas, Tiempo), cinco estilos listos y ventanas que aparecen con un fundido.

#### Cambiado
- Arranque más rápido del sistema instalado: en nuestras pruebas en emulación, alrededor de un tercio del tiempo anterior.
- Funcionan más programas: en nuestras pruebas 29 de 29 para Linux, 22 de 26 para Windows, 11 de 22 para Mac, 27 de 30 para Android.
- Manual con un capítulo sobre las funciones nuevas, en los cinco idiomas.

#### Corregido
- Una tecla pulsada durante el arranque podía dejar el teclado mudo o con las teclas cambiadas.
- Un clic dentro de un menú llegaba también a lo que había debajo.
- Después de «Dejar como nuevo», el idioma, el teclado y la zona horaria ahora se conservan.

Desde la 1.5 y las versiones anteriores se actualiza en Panel de control, Actualizaciones, o arrancando la ISO y eligiendo «Actualizar una instalación»: documentos, ajustes y usuarios se conservan. Si ya tienes Wolmuti AI no hace falta volver a descargarla.

**Conviene saber.** Probada en QEMU, nunca en ordenadores reales. La versión ARM64 es experimental: sin Wolmuti AI y sin programas de Windows, Mac y Android. Quedan fuera, respecto al plan: segunda pantalla, dictado y suspensión real. El lector de pantalla lee solo las ventanas del sistema. El escritorio remoto y el intercambio de archivos con el teléfono no están cifrados: úsalos solo en la red de casa. Con el disco cifrado, la partición de arranque y los programas de serie quedan sin cifrar. Microsoft Office no se instala: en su lugar está LibreOffice. Los programas de Mac solo para procesadores Apple y las aplicaciones Android solo para procesadores ARM no funcionan en un PC. En Acrobat Reader el modo protegido está apagado: abre solo PDF de confianza. Impresoras, webcams, Wi-Fi, Bluetooth, altavoces USB y micrófono se han probado solo simulados.

Los nombres de otros productos se citan solo para indicar la compatibilidad y pertenecen a sus respectivos titulares. Wolmuti no está vinculada a ellos ni aprobada por ellos.

---

© 2027 Fly System di Toto Alex – wolmuti · support@wolmuti.com
