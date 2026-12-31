#!/usr/bin/env python3
"""Compone i manuali in PDF nelle cinque lingue dagli stessi testi che stanno nel sistema.

Uso: genera.py <cartella delle schermate> <cartella di uscita> [versione]
Serve Playwright con Chromium. Le schermate stanno in una sottocartella per lingua (it, en, fr, pt, es).
"""
import base64, io, pathlib, re, subprocess, sys, tempfile
from PIL import Image
from pypdf import PdfWriter
from pypdf.generic import NameObject, TextStringObject

QUI = pathlib.Path(__file__).resolve().parents[2]
SCHERMATE, USCITA = map(pathlib.Path, sys.argv[1:3])
VERSIONE = sys.argv[3] if len(sys.argv) > 3 else "1.5.0"

LINGUE = ("it", "en", "fr", "pt", "es")
INSTALLA = (222, 78, 1060, 700)
PANNELLO = (190, 54, 1094, 724)
ESPLORA = (108, 54, 1002, 664)
# (dove, schermata, ritaglio, didascalia nelle cinque lingue). "h3:Titolo:ul" = dopo il primo ul che segue quel
# titolo del manuale italiano: nelle altre lingue vale il titolo che sta allo stesso posto. "id:desktop:h2" = dal capitolo.
FIGURE = [
    ("id:avvio:ul", "avvio", None, "La finestra che si apre all'avvio dal CD o dalla chiavetta.", "The window that opens when you start from the CD or USB stick.",
     "La fenêtre qui s'ouvre au démarrage depuis le CD ou la clé USB.", "A janela que se abre ao arrancar do CD ou da pen USB.", "La ventana que se abre al arrancar desde el CD o la memoria USB."),
    ("h3:Installare:ol", "raid", INSTALLA, "La scelta del disco, qui con due dischi.", "Choosing the disk, here with two disks.",
     "Le choix du disque, ici avec deux disques.", "A escolha do disco, aqui com dois discos.", "La elección del disco, aquí con dos discos."),
    ("h3:Installare:ol", "spazio", INSTALLA, "Lo spazio per il sistema e quello per i documenti.", "The space for the system and for your documents.",
     "La place pour le système et celle pour les documents.", "O espaço para o sistema e para os documentos.", "El espacio para el sistema y para los documentos."),
    ("h3:Installare:ol", "utente", INSTALLA, "La creazione del primo utente.", "Creating the first user.",
     "La création du premier utilisateur.", "A criação do primeiro utilizador.", "La creación del primer usuario."),
    ("id:desktop:h2", "scrivania", None, "La scrivania. Il primo pulsante in basso a sinistra apre Orbita.", "The desktop. The first button at the bottom left opens Orbit.",
     "Le bureau. Le premier bouton en bas à gauche ouvre Orbite.", "O ambiente de trabalho. O primeiro botão em baixo à esquerda abre a Órbita.", "El escritorio. El primer botón abajo a la izquierda abre Órbita."),
    ("id:desktop:ul", "orbita", (178, 70, 1106, 700), "Orbita, il menu principale.", "Orbit, the main menu.",
     "Orbite, le menu principal.", "A Órbita, o menu principal.", "Órbita, el menú principal."),
    ("id:desktop:ul", "personalizza", (238, 70, 1046, 724), "Personalizza: sfondi, colore e tema.", "Personalize: wallpapers, colour and theme.",
     "Personnaliser : fonds, couleur et thème.", "Personalizar: fundos, cor e tema.", "Personalizar: fondos, color y tema."),
    ("id:desktop:ul", "tema-chiaro", None, "Il tema chiaro.", "The light theme.", "Le thème clair.", "O tema claro.", "El tema claro."),
    ("h3:Wolmuti AI:p", "ia", (770, 40, 1280, 800), "Wolmuti AI risponde a una domanda con il manuale.", "Wolmuti AI answers a question from the manual.",
     "Wolmuti AI répond à une question avec le manuel anglais.", "A Wolmuti AI responde a uma pergunta com o manual em inglês.", "Wolmuti AI responde a una pregunta con el manual en inglés."),
    ("h3:I programmi inclusi:ul", "attivita", (250, 74, 1096, 678), "Gestione attività.", "Task manager.",
     "Gestionnaire des tâches.", "Gestor de tarefas.", "Administrador de tareas."),
    ("id:file:ul", "file", ESPLORA, "Esplora, con i luoghi a sinistra.", "Files, with the places on the left.",
     "Fichiers, avec les emplacements à gauche.", "Ficheiros, com os locais à esquerda.", "Archivos, con los lugares a la izquierda."),
    ("id:file:ul", "tasto-destro", ESPLORA, "Il menu del tasto destro.", "The right-click menu.",
     "Le menu du clic droit.", "O menu do clique direito.", "El menú del clic derecho."),
    ("h3:Utilità disco:p", "dischi", (198, 64, 1086, 694), "Utilità disco.", "Disk utility.", "Utilitaire de disque.", "Utilitário de disco.", "Utilidad de discos."),
    ("id:store:ol", "store", PANNELLO, "Lo Store.", "The Store.", "Le Store.", "A Store.", "La Store."),
    ("h3:Gestione periferiche:p", "periferiche", (218, 68, 1106, 688), "Gestione periferiche.", "Device manager.",
     "Gestionnaire de périphériques.", "Gestor de dispositivos.", "Administrador de dispositivos."),
    ("id:rete:ul", "rete", (800, 0, 1280, 640), "Il menu della rete, in alto a destra.", "The network menu, at the top right.",
     "Le menu du réseau, en haut à droite.", "O menu da rede, em cima à direita.", "El menú de la red, arriba a la derecha."),
    ("h3:Condividere una tua cartella:ol", "condivisioni", PANNELLO, "Le cartelle condivise e chi può aprirle.", "Shared folders and who can open them.",
     "Les dossiers partagés et qui peut les ouvrir.", "As pastas partilhadas e quem as pode abrir.", "Las carpetas compartidas y quién puede abrirlas."),
]
# Copertina e file: titolo, versione, avviso, nota sulle licenze, nome del file.
TESTI = {
    "it": ("Manuale d'uso", "Versione", "Versione beta, solo per studio e test. Il sistema è gratuito, non si vende e arriva senza alcuna garanzia: lo usi a tuo rischio. Usalo su una macchina virtuale o su un computer di prova, e tieni altrove una copia dei tuoi dati.",
           "L'avviso legale completo e le licenze open source sono nel sistema: Pannello di controllo, Informazioni.", "Manuale-Wolmuti-OS-{}-ITA.pdf"),
    "en": ("User guide", "Version", "Beta version, for study and testing only. The system is free, is not for sale and comes without any warranty: you use it at your own risk. Use it on a virtual machine or on a test computer, and keep a copy of your data elsewhere.",
           "The full legal notice and the open source licences are in the system: Control panel, About.", "User-Guide-Wolmuti-OS-{}-ENG.pdf"),
    "fr": ("Manuel d'utilisation", "Version", "Version bêta, réservée à l'étude et aux essais. Le système est gratuit, il n'est pas vendu et il est fourni sans aucune garantie : tu l'utilises à tes risques. Utilise-le sur une machine virtuelle ou un ordinateur d'essai, et garde ailleurs une copie de tes données.",
           "L'avis légal complet et les licences open source sont dans le système : Panneau de configuration, Informations.", "Manuel-Wolmuti-OS-{}-FRA.pdf"),
    "pt": ("Manual de utilização", "Versão", "Versão beta, só para estudo e testes. O sistema é gratuito, não se vende e é fornecido sem qualquer garantia: usa-lo por tua conta e risco. Usa-o numa máquina virtual ou num computador de testes, e guarda noutro lugar uma cópia dos teus dados.",
           "O aviso legal completo e as licenças open source estão no sistema: Painel de controlo, Informações.", "Manual-Wolmuti-OS-{}-POR.pdf"),
    "es": ("Manual de uso", "Versión", "Versión beta, solo para estudio y pruebas. El sistema es gratuito, no se vende y se entrega sin ninguna garantía: lo usas bajo tu responsabilidad. Úsalo en una máquina virtual o en un ordenador de prueba, y guarda en otro sitio una copia de tus datos.",
           "El aviso legal completo y las licencias open source están en el sistema: Panel de control, Información.", "Manual-Wolmuti-OS-{}-SPA.pdf"),
}
PIEDE = f"Wolmuti OS {VERSIONE} beta · © 2026 Fly System di Toto Alex – wolmuti"

STILE = f"""
@font-face{{font-family:Montserrat;src:url(file://{QUI}/fonts/Montserrat-Bold.ttf);font-weight:700}}
@font-face{{font-family:Inter;src:url(file://{QUI}/fonts/Inter-Regular.ttf);font-weight:400}}
@font-face{{font-family:Inter;src:url(file://{QUI}/fonts/Inter-SemiBold.ttf);font-weight:600}}
@font-face{{font-family:Inter;src:url(file://{QUI}/fonts/Inter-Bold.ttf);font-weight:700}}
""" + """
@page{size:A4;margin:18mm 17mm 17mm}
@page:first{margin:0}
*{box-sizing:border-box}
body{font:10.3pt/1.5 Inter,sans-serif;color:#0B1F3A;margin:0}
a{color:#155C96;text-decoration:none}
h1,h2,h3,h4{font-family:Montserrat,Inter,sans-serif;font-weight:700}
h2{font-size:17pt;line-height:1.2;color:#0B1F3A;margin:0 0 5mm;padding-bottom:2.5mm;border-bottom:.8mm solid #5BB8FF;margin-top:11mm;break-after:avoid}
.capo{break-before:page}
h4{font-size:10.8pt;margin:4mm 0 1mm;color:#0B1F3A;break-after:avoid}
h3{font-size:12.5pt;color:#0B1F3A;margin:6mm 0 1.5mm;break-after:avoid}
p{margin:0 0 2.6mm;orphans:3;widows:3}
ul,ol{margin:0 0 3mm;padding-left:6mm}li{margin-bottom:1.4mm;break-inside:avoid}li::marker{color:#1C74BD;font-weight:600}
code{font:9.2pt "DejaVu Sans Mono",monospace;background:#F3F5F8;border-radius:1mm;padding:.2mm 1mm}
table{border-collapse:collapse;width:100%;margin:0 0 4mm;font-size:9.6pt}td,th{border-bottom:.2mm solid #DCE3EC;padding:1.4mm 2mm;text-align:left;vertical-align:top}
figure{margin:4mm auto;text-align:center;break-inside:avoid}
figure img{max-width:100%;max-height:92mm;border-radius:2mm;display:block;margin:0 auto}
figcaption{font-size:9pt;color:#4F5B70;margin-top:1.6mm}
.copertina{height:297mm;width:210mm;background:#0B1F3A;color:#fff;padding:26mm 20mm 18mm;display:flex;flex-direction:column;break-after:page}
.copertina img.logo{width:44mm}
.copertina h1{font-size:40pt;line-height:1.05;margin:14mm 0 0;letter-spacing:-.02em}
.copertina .by{color:#5BB8FF;font-size:15pt;margin:2mm 0 0}
.copertina .che{font-size:19pt;margin:9mm 0 0}
.copertina .schermo{width:170mm;border-radius:3mm;margin-top:12mm;border:.3mm solid #2d4a70}
.copertina .nota{margin-top:auto;font-size:9.6pt;line-height:1.5;color:#c4d0e0}
.indice h2,.capo{margin-top:0}.indice ul{list-style:none;padding:0;font-size:11.5pt}.indice li{padding:1.7mm 0;border-bottom:.2mm solid #DCE3EC;margin:0}
.indice{break-after:auto}
"""


def dati(img, tipo="PNG"):
    b = io.BytesIO()
    img.save(b, tipo)
    return f"data:image/{tipo.lower()};base64," + base64.b64encode(b.getvalue()).decode()


def figura(nome, ritaglio, testo):
    f = SCHERMATE / f"{nome}.png"
    if not f.exists():
        print("manca la schermata", f, file=sys.stderr)
        return ""
    img = Image.open(f).convert("RGB")
    if ritaglio:
        img = img.crop(ritaglio)
    return f'<figure><img src="{dati(img)}" alt=""><figcaption>{testo}</figcaption></figure>'


def dopo(t, inizio, fine):
    """Posizione subito dopo il primo `fine` che segue `inizio`."""
    return t.index(fine, inizio) + len(fine)


def testo(lingua):
    t = (QUI / f"kernel/testi/manuale.{lingua}.html").read_text().replace("{versione}", VERSIONE)
    return t[t.index("<body>") + 6 : t.index("</body>")]


def titoli(t):
    return [(m.start(), m[1]) for m in re.finditer(r"<h3>(.*?)</h3>", t)]


def posto(t, dove):
    come, che, fine = dove.split(":")
    if come == "id":
        return dopo(t, t.index(f'id="{che}"'), f"</{fine}>")
    n = [x for _, x in titoli(testo("it"))].index(che)
    return dopo(t, titoli(t)[n][0], f"</{fine}>")


def componi(lingua):
    corpo = testo(lingua)
    # il capitolo dei video sta solo nel sistema
    i = corpo.index("<h2>")
    corpo = corpo[:i] + corpo[corpo.index("<h2>", i + 4):]
    # le figure si inseriscono dal fondo, così le posizioni restano giuste
    gruppi = {}
    for dove, nome, rit, *dida in FIGURE:
        gruppi.setdefault(dove, []).append(figura(f"{lingua}/{nome}", rit, dida[LINGUE.index(lingua)]))
    for pos, html in sorted(((posto(corpo, d), "".join(f)) for d, f in gruppi.items()), reverse=True):
        corpo = corpo[:pos] + html + corpo[pos:]
    titolo, versione, nota, licenze, _ = TESTI[lingua]
    # nel PDF non esistono le pagine interne del sistema
    corpo = re.sub(r'<p><a href="about:avviso">.*?</p>', lambda m: f"<p>{licenze}</p>", corpo, flags=re.S)
    corpo = re.sub(r"<h1>.*?</h1>", "", corpo, count=1, flags=re.S)
    # i capitoli lunghi cominciano in una pagina nuova, quelli brevi si seguono
    for c in ("avvio", "desktop", "file", "recupero", "store", "programmi", "pannello", "utenti", "sicurezza"):
        corpo = corpo.replace(f'<h2 id="{c}">', f'<h2 class="capo" id="{c}">')
    i, f = corpo.index("<h2>"), corpo.index('<h2 class="capo" id="avvio">')
    corpo = f'<div class="indice">{corpo[i:f]}{corpo[:i]}</div>{corpo[f:]}'
    logo = Image.open(QUI / "tools/manuale/logo.png")
    schermo = Image.open(SCHERMATE / f"{lingua}/orbita.png").convert("RGB")
    return f"""<!doctype html><html lang="{lingua}"><head><meta charset="utf-8"><title>{titolo} Wolmuti OS {VERSIONE}</title><style>{STILE}</style></head><body>
<section class="copertina"><img class="logo" src="{dati(logo)}" alt=""><h1>Wolmuti OS</h1><p class="by">BETA</p>
<p class="che">{titolo}<br>{versione} {VERSIONE}</p><img class="schermo" src="{dati(schermo)}" alt=""><p class="nota">{nota}</p></section>
{corpo}</body></html>"""


STAMPA = """
const {chromium}=require('playwright');(async()=>{const b=await chromium.launch();
for(let i=2;i<process.argv.length;i+=3){const p=await b.newPage();await p.goto('file://'+process.argv[i]);await p.evaluate(()=>document.fonts.ready);
await p.pdf({path:process.argv[i+1],preferCSSPageSize:true,printBackground:true,outline:true,tagged:true,displayHeaderFooter:true,headerTemplate:'<span></span>',
footerTemplate:'<div style="width:100%;font:9pt Inter,sans-serif;color:#4F5B70;padding:0 17mm;display:flex;justify-content:space-between"><span>'+process.argv[i+2]+'</span><span class="pageNumber"></span></div>'});}
await b.close()})().catch(e=>{console.error(e);process.exit(1)});
"""

with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    (tmp / "stampa.js").write_text(STAMPA)
    USCITA.mkdir(parents=True, exist_ok=True)
    arg = []
    for l in (sys.argv[4:] or LINGUE):
        nome = TESTI[l][4].format(VERSIONE)
        (tmp / f"{l}.html").write_text(componi(l))
        arg += [str(tmp / f"{l}.html"), str(tmp / nome), PIEDE]
    subprocess.run(["node", str(tmp / "stampa.js"), *arg], check=True)
    for f in tmp.glob("*.pdf"):
        # Chromium scrive due volte ogni titolo nell'indice laterale.
        w = PdfWriter(clone_from=f)
        for o in w._objects:
            if isinstance(o, dict) and "/Title" in o and "/Parent" in o:
                v = str(o["/Title"]).strip()
                if len(v) % 2 == 0 and v[:len(v) // 2] == v[len(v) // 2:]:
                    o[NameObject("/Title")] = TextStringObject(v[:len(v) // 2])
        w.write(USCITA / f.name)
        print(USCITA / f.name, f.stat().st_size)
