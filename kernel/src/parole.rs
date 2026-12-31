//! Francese, portoghese e spagnolo per subito.rs: le parole delle richieste piu' comuni diventano quelle
//! inglesi, che le regole conoscono gia'. Una parola che qui non c'e' resta com'e', e allora la richiesta
//! va al modello. Le parole sono senza accenti e minuscole, come le lascia `subito::words`.

/// Per lingua (francese, portoghese, spagnolo): parola inglese e quelle che le corrispondono, divise da
/// spazi; con la virgola davanti, piu' parole insieme.
pub const WORDS: [&[(&str, &str)]; 3] = [
    &[
        ("updates", ",mises a jour,mise a jour"), ("please", ",s il te plait,s il vous plait"), ("percent", ",pour cent"), ("louder", ",plus fort"), ("quieter", ",moins fort"), ("max", ",a fond"), ("today", ",aujourd hui"),
        ("are there", ",y a t il,il y a"),
        ("the", "le la les l un une des du d au aux a en dans sur avec pour par ce cette ces cet mon ma mes ton ta tes et me m te t se s je j tu il elle on y plus maintenant alors donc"), ("di", "de"),
        ("please", "merci bonjour salut veux voudrais peux peut pourrais dois aimerais besoin"), ("not", "pas ne n aucun aucune sans"), ("is", "est sont suis es"), ("have", "ai as avons ont"),
        ("open", "ouvre ouvrir ouvres lance lancer lances demarre"), ("program", "programme programmes application applications appli logiciel fenetre"), ("how", "comment combien"),
        ("what", "que qu quoi quel quelle quels quelles"), ("when", "quand"), ("where", "ou"), ("file", "fichier fichiers"), ("pictures", "images"), ("picture", "image"), ("folder", "dossier dossiers"),
        ("find", "trouve trouver cherche chercher retrouve recherche rechercher"), ("put", "mis range"), ("saved", "enregistre sauve"), ("shutdown", "eteins eteindre eteint"), ("computer", "ordinateur"), ("machine", "systeme"), ("tutto", "tout"),
        ("reboot", "redemarre redemarrer relance"), ("screenshot", "capture"), ("screen", "ecran affichage"), ("make", "fais faire fait prends"), ("memory", "memoire ram"), ("free", "libre"), ("used", "utilisee utilise"), ("left", "reste"),
        ("processor", "processeur"), ("check", "verifie cherches"), ("new", "nouvelles nouvelle nouveau"), ("network", "reseau"), ("connection", "connexion"), ("connect", "connecter connecte"), ("works", "marche fonctionne"),
        ("hear", "entends entendre entend"), ("any", "rien"), ("sound", "son audio"), ("music", "musique"), ("mute", "muet muette coupe"), ("disk", "disque"), ("disks", "disques"), ("space", "espace place"), ("full", "plein pleine sature"),
        ("slow", "lent lente rame"), ("very", "tres trop"), ("printer", "imprimante"), ("printers", "imprimantes"), ("print", "imprime imprimer"), ("time", "heure"), ("day", "jour"),
        ("summarize", "resume resumer resumes"), ("translate", "traduis traduire"), ("english", "anglais"), ("text", "texte"), ("copied", "copie"), ("set", "mets mettre regle regler choisis"), ("change", "change passe"), ("use", "utiliser active"),
        ("theme", "theme apparence"), ("dark", "sombre fonce noir nuit"), ("light", "clair claire blanc"), ("colour", "couleur"), ("blue", "bleu"), ("green", "vert"), ("purple", "violet"), ("pink", "rose"),
        ("raise", "monte monter augmente augmenter hausse"), ("lower", "baisse baisser diminue reduis"), ("max", "maximum"), ("half", "moitie"), ("off", "desactive"), ("brightness", "luminosite"),
        ("settings", "parametres reglages preferences"), ("show", "montre affiche"), ("users", "utilisateurs compte comptes"), ("permissions", "autorisations"), ("security", "securite"), ("backup", "sauvegarde"), ("sharing", "partage partages"),
        ("about", "informations"), ("downloads", "telechargements"), ("desktop", "bureau"), ("data", "donnees"), ("page", "site"), ("browser", "navigateur"),
    ],
    &[
        ("please", ",por favor,se faz favor"), ("percent", ",por cento"), ("louder", ",mais alto"), ("quieter", ",mais baixo"), ("backup", ",copia de seguranca"), ("desktop", ",ambiente de trabalho"),
        ("the", "o a os as um uma uns umas do da dos das no na nos nas ao aos em com para por pelo pela e ou me te se lhe meu minha meus minhas este esta estes isto esse essa eu ele ela mais ja agora entao la"), ("di", "de"),
        ("please", "favor obrigado obrigada ola quero queria gostava podes pode posso preciso devo"), ("not", "nao nenhum nenhuma sem"), ("is", "sao estao estou estamos esta e"), ("have", "tenho tem temos"),
        ("open", "abre abrir abra inicia iniciar arranca"), ("program", "programa programas aplicacao aplicacoes janela"), ("how", "como quanto quanta quantos quantas"), ("what", "que qual quais"), ("where", "onde"), ("when", "quando"),
        ("file", "ficheiro ficheiros"), ("documents", "documentos"), ("document", "documento"), ("pictures", "imagens"), ("picture", "imagem"), ("photo", "fotografia"), ("photos", "fotografias fotos"), ("folder", "pasta pastas"),
        ("find", "encontra encontrar procura procurar acha"), ("saved", "guardei guardado"), ("put", "pus"), ("shutdown", "desliga desligar encerra"), ("computer", "computador"), ("machine", "maquina sistema"), ("tutto", "tudo"),
        ("reboot", "reinicia reiniciar"), ("screenshot", "captura"), ("screen", "ecra"), ("make", "faz fazer tira"), ("memory", "memoria ram"), ("free", "livre"), ("used", "usada"), ("left", "resta"), ("processor", "processador"),
        ("updates", "atualizacoes atualizacao actualizacoes"), ("there", "ha existem existe"), ("check", "verifica"), ("new", "novas nova novo"), ("version", "versao"), ("using", "usar"), ("network", "rede"), ("connection", "ligacao"), ("connect", "ligar ligado ligo"),
        ("works", "funciona funcionam"), ("hear", "ouco ouvir oico ouve"), ("any", "nada"), ("sound", "som audio"), ("music", "musica"), ("mute", "mudo silencia"), ("disk", "disco"), ("disks", "discos"), ("space", "espaco"), ("full", "cheio cheia"),
        ("slow", "lento lenta"), ("very", "muito"), ("today", "hoje"), ("printer", "impressora"), ("printers", "impressoras"), ("print", "imprime imprimir"), ("time", "horas hora"), ("day", "dia"), ("date", "data"), ("data", "dados"),
        ("summarize", "resume resumir"), ("translate", "traduz traduzir"), ("english", "ingles"), ("text", "texto"), ("copied", "copiado copiei"), ("set", "poe coloca define"), ("change", "muda mudar passa altera"), ("use", "ativa usa"),
        ("theme", "tema modo aspeto"), ("dark", "escuro preto noite"), ("light", "claro branco"), ("colour", "cor"), ("blue", "azul"), ("green", "verde"), ("purple", "roxo violeta"), ("orange", "laranja"), ("pink", "rosa"),
        ("raise", "aumenta aumentar sobe subir"), ("lower", "baixa baixar diminui reduz"), ("max", "maximo"), ("minimum", "minimo"), ("half", "metade"), ("off", "corta desativa"), ("brightness", "brilho luminosidade"),
        ("settings", "definicoes configuracoes preferencias"), ("show", "mostra mostrar"), ("users", "utilizadores utilizador conta contas"), ("permissions", "permissoes"), ("security", "seguranca protecao"), ("sharing", "partilha partilhas"),
        ("about", "informacoes sobre"), ("downloads", "transferencias"), ("page", "site"), ("browser", "navegador"),
    ],
    &[
        ("please", ",por favor"), ("percent", ",por ciento"), ("louder", ",mas alto"), ("quieter", ",mas bajo"), ("backup", ",copia de seguridad"), ("sharing", ",uso compartido"), ("screenshot", ",captura de pantalla"),
        ("the", "el la los las un una unos unas lo al en con para por y o me te se le mi mis tu tus este esta estos esto ese esa yo ya mas ahora entonces a"), ("di", "de del"),
        ("please", "favor gracias hola quiero quisiera gustaria puedes puede puedo necesito debo"), ("not", "no ningun ninguna sin"), ("is", "es son esta estan estoy estamos"), ("have", "tengo tiene tenemos he"),
        ("open", "abre abrir abreme inicia iniciar arranca lanza"), ("program", "programa programas aplicacion aplicaciones ventana"), ("how", "como cuanto cuanta cuantos cuantas"), ("what", "que cual cuales"), ("where", "donde"), ("when", "cuando"),
        ("file", "archivo archivos fichero ficheros"), ("documents", "documentos"), ("document", "documento"), ("pictures", "imagenes"), ("picture", "imagen"), ("photo", "foto"), ("photos", "fotos"), ("folder", "carpeta carpetas"),
        ("find", "encuentra encontrar busca buscar buscame"), ("saved", "guardado guarde"), ("put", "puesto"), ("shutdown", "apaga apagar apagalo"), ("computer", "ordenador computadora"), ("machine", "maquina equipo sistema"), ("tutto", "todo"),
        ("reboot", "reinicia reiniciar"), ("screenshot", "captura"), ("screen", "pantalla"), ("make", "haz hacer saca"), ("memory", "memoria ram"), ("free", "libre"), ("used", "usada"), ("left", "queda"), ("processor", "procesador"),
        ("updates", "actualizaciones"), ("there", "hay"), ("check", "comprueba"), ("new", "nuevas nueva nuevo"), ("volume", "volumen"), ("using", "usando"), ("network", "red"), ("connection", "conexion"), ("connect", "conectar conecta conectado"),
        ("works", "funciona funcionan"), ("hear", "oigo oir oye escucho"), ("any", "nada"), ("sound", "sonido audio"), ("music", "musica"), ("mute", "silencia mudo"), ("disk", "disco"), ("disks", "discos"), ("space", "espacio"), ("full", "lleno llena"),
        ("slow", "lento lenta"), ("very", "muy"), ("today", "hoy"), ("printer", "impresora"), ("printers", "impresoras"), ("print", "imprime imprimir"), ("time", "hora"), ("day", "dia"), ("date", "fecha"), ("data", "datos"),
        ("summarize", "resume resumir resumeme"), ("translate", "traduce traducir"), ("english", "ingles"), ("text", "texto"), ("copied", "copiado"), ("set", "pon poner ponme"), ("change", "cambia cambiar pasa"), ("use", "activa usa"),
        ("theme", "tema modo aspecto"), ("dark", "oscuro negro noche"), ("light", "claro blanco"), ("colour", "color"), ("blue", "azul"), ("green", "verde"), ("purple", "morado violeta"), ("orange", "naranja"), ("pink", "rosa"),
        ("raise", "sube subir aumenta"), ("lower", "baja bajar reduce"), ("max", "maximo"), ("minimum", "minimo"), ("half", "mitad"), ("off", "quita desactiva"), ("brightness", "brillo luminosidad"),
        ("settings", "ajustes configuracion preferencias"), ("show", "muestra mostrar"), ("users", "usuarios usuario cuenta cuentas"), ("permissions", "permisos"), ("security", "seguridad proteccion"), ("about", "informacion acerca"),
        ("downloads", "descargas"), ("desktop", "escritorio"), ("page", "sitio pagina web"), ("browser", "navegador"),
    ],
];

/// I conti scritti a parole, da cambiare nel testo minuscolo prima delle regole comuni.
pub const SUMS: [&[(&str, &str)]; 3] = [
    &[("combien font", " "), ("combien fait", " "), ("c'est combien", " "), ("combien est-ce que", " "), ("combien", " "), ("quel est le résultat de", " "), ("calcule", " "), ("divisé par", "/"), ("multiplié par", "*"), (" fois ", "*"), (" moins ", "-"), ("% de ", "/100*"), (" le ", " ")],
    &[("quanto é", " "), ("quanto são", " "), ("quanto dá", " "), ("calcula", " "), ("a dividir por", "/"), ("dividido por", "/"), ("multiplicado por", "*"), (" vezes ", "*"), (" mais ", "+"), (" menos ", "-"), ("% de ", "/100*"), (" o ", " "), (" os ", " ")],
    &[("¿", " "), ("cuánto es", " "), ("cuanto es", " "), ("cuánto son", " "), ("calcula", " "), ("dividido por", "/"), ("dividido entre", "/"), (" entre ", "/"), ("multiplicado por", "*"), (" por ", "*"), (" más ", "+"), (" mas ", "+"), (" menos ", "-"), ("% de ", "/100*"), (" el ", " ")],
];

/// Come comincia una domanda che chiede come si fa, e le parole delle domande che non dicono l'argomento.
pub const HOW: [&[&str]; 3] = [
    &["comment ", "a quoi sert ", "a quoi servent ", "qu est ce que ", "qu est ce qu ", "est ce que je peux ", "puis je ", "peut on ", "c est quoi "],
    &["como ", "para que serve ", "para que servem ", "o que e ", "posso ", "pode se ", "e possivel "],
    &["como ", "para que sirve ", "para que sirven ", "que es ", "puedo ", "se puede ", "es posible "],
];
pub const VAGUE: [&str; 3] = [
    " le la les l un une des du de d au aux a en dans sur avec pour par ce cette ces cet mon ma mes ton ta tes son sa ses et ou me m te t se s je j tu il elle on nous vous y ne n pas plus que qu qui quoi quel quelle quels quelles comment combien quand est sont etre suis ai as avoir faire fait fais peut peux puis pouvoir dois faut veux voudrais mets mettre prends prendre serve sert servent savoir chose tout tous toute toutes si aussi deja seul bien c marche fonctionne utilise utiliser explique dis parle beau ",
    " o a os as um uma uns umas do da dos das de no na nos nas ao aos em com para por pelo pela e ou me te se lhe meu minha meus minhas este esta isto esse eu ele ela nao mais que qual quais como quanto quanta quantos quantas quando onde sao estao estou ser estar tenho tem ter fazer faco faz pode posso podem devo quero queria ponho por meto meter tiro tirar serve servem saber coisa tudo todos toda todas ja so bem funciona uso usar usa explica diz fala possivel ",
    " el la los las un una unos unas lo al del de en con para por y o me te se le mi mis tu tus este esta esto ese yo no mas que cual cuales como cuanto cuanta cuantos cuantas cuando donde es son esta estan estoy ser estar tengo tiene tener hacer hago hace puede puedo pueden debo quiero quisiera pongo poner saco sacar sirve sirven saber cosa todo todos toda todas ya solo bien si funciona uso usar usa explica di habla posible ",
];
/// Parole diverse per la stessa cosa, nel manuale.
pub const SAME: [&[(&str, &str)]; 3] = [
    &[("photographier", "capture"), ("wifi", "reseau"), ("effacer", "supprimer"), ("efface", "supprime"), ("perdu", "recuperer"), ("retrouver", "recuperer"), ("portable", "telephone"), ("wallpaper", "fonds"), ("fond", "fonds"), ("enlever", "desinstaller"), ("virus", "rancongiciel"), ("debrancher", "ejecter"), ("copie", "sauvegarde"), ("sauvegarder", "sauvegarde"), ("chiffrer", "chiffre"), ("envoyer", "envoie")],
    &[("fotografar", "captura"), ("wifi", "rede"), ("apagado", "eliminado"), ("apagar", "eliminar"), ("perdi", "recuperar"), ("perdido", "recuperar"), ("telemovel", "telefone"), ("fundo", "fundos"), ("remover", "desinstalar"), ("virus", "ransomware"), ("desligar", "ejetar"), ("backup", "copia"), ("cifrar", "cifrada"), ("mandar", "enviar")],
    &[("fotografiar", "captura"), ("wifi", "red"), ("borrado", "eliminado"), ("borrar", "eliminar"), ("perdido", "recuperar"), ("movil", "telefono"), ("fondo", "fondos"), ("quitar", "desinstalar"), ("virus", "ransomware"), ("desconectar", "expulsar"), ("backup", "copia"), ("cifrar", "cifrada"), ("mandar", "enviar")],
];
