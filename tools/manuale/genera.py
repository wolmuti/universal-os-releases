#!/usr/bin/env python3
"""Compone i manuali in PDF (italiano e inglese) dagli stessi testi che stanno nel sistema.

Uso: genera.py <cartella delle schermate> <cartella di uscita> [versione]
Serve Playwright con Chromium. Le schermate inglesi stanno nella sottocartella en/.
"""
import base64, io, pathlib, re, subprocess, sys, tempfile
from PIL import Image
from pypdf import PdfWriter
from pypdf.generic import NameObject, TextStringObject

QUI = pathlib.Path(__file__).resolve().parents[2]
SCHERMATE, USCITA = map(pathlib.Path, sys.argv[1:3])
VERSIONE = sys.argv[3] if len(sys.argv) > 3 else "1.0.0"

INSTALLA = (222, 78, 1060, 700)
PANNELLO = (190, 54, 1094, 724)
ESPLORA = (108, 54, 1002, 664)
# (dopo quale titolo o testo, file italiano, file inglese, ritaglio, didascalia it, didascalia en)
FIGURE = [
    ("p:avvio", "avvio", "en/avvio", None,
     "La finestra che si apre all'avvio dal CD o dalla chiavetta.",
     "The window that opens when you start from the CD or USB stick."),
    ("ol:installare", "raid", "en/raid", INSTALLA,
     "La scelta del disco, qui con due dischi in RAID 1.",
     "Choosing the disk, here with two disks in RAID 1."),
    ("ol:installare", "spazio", "en/spazio", INSTALLA,
     "Lo spazio per il sistema e quello per i documenti.",
     "The space for the system and for your documents."),
    ("ol:installare", "utente", "en/utente", INSTALLA,
     "La creazione del primo utente.", "Creating the first user."),
    ("h2:desktop", "scrivania", "en/scrivania", None,
     "La scrivania. Il primo pulsante in basso a sinistra apre Orbita.",
     "The desktop. The first button at the bottom left opens Orbit."),
    ("ul:desktop", "orbita", "en/orbita", (178, 70, 1106, 700),
     "Orbita, il menu principale.", "Orbit, the main menu."),
    ("ul:desktop", "personalizza", "en/personalizza", (238, 70, 1046, 724),
     "Personalizza: sfondi, colore e tema.", "Personalize: wallpapers, colour and theme."),
    ("ul:desktop", "tema-chiaro", "en/tema-chiaro", None,
     "Il tema chiaro.", "The light theme."),
    ("ia", "ia", "en/ia", (770, 40, 1280, 800),
     "Wolmuti AI risponde a una domanda con il manuale.", "Wolmuti AI answers a question from the manual."),
    ("attivita", "attivita", "en/attivita", (250, 74, 1096, 678),
     "Gestione attività.", "Task manager."),
    ("ul:file", "file", "en/file", ESPLORA,
     "Esplora, con i luoghi a sinistra.", "Files, with the places on the left."),
    ("ul:file", "tasto-destro", "en/tasto-destro", ESPLORA,
     "Il menu del tasto destro.", "The right-click menu."),
    ("h3:4", "dischi", "en/dischi", (198, 64, 1086, 694),
     "Utilità disco.", "Disk utility."),
    ("ol:store", "store", "en/store", PANNELLO,
     "Lo Store.", "The Store."),
    ("win", "acrobat-reader", "acrobat-reader", None,
     "Acrobat Reader per Windows, aperto senza Wine.", "Acrobat Reader for Windows, running without Wine (here in Italian)."),
    ("mac", "mac-sequelpro", "mac-sequelpro", (234, 44, 1188, 728),
     "Sequel Pro, un programma per Mac.", "Sequel Pro, a Mac program."),
    ("android", "android-app", "en/android-app", (118, 62, 1170, 736),
     "Un'app in Android completo.", "An app in Full Android."),
    ("periferiche", "periferiche", "en/periferiche", (218, 68, 1106, 688),
     "Gestione periferiche.", "Device manager."),
    ("ul:rete", "rete", "en/rete", (640, 0, 1280, 640),
     "Il menu della rete, in alto a destra.", "The network menu, at the top right."),
    ("terminale", "terminale", "en/terminale", (114, 74, 922, 600),
     "Il Terminale con comandi di Windows, Linux e Mac.", "The Terminal with Windows, Linux and Mac commands."),
    ("ol:condividi", "condivisioni", "en/condivisioni", PANNELLO,
     "Le cartelle condivise e chi può aprirle.", "Shared folders and who can open them."),
]

STILE = """
@page{size:A4;margin:18mm 17mm 17mm}
@page:first{margin:0}
*{box-sizing:border-box}
body{font:10.3pt/1.5 Inter,sans-serif;color:#16243a;margin:0}
a{color:#1b6fb3;text-decoration:none}
h2{font-size:18pt;line-height:1.2;color:#0B1F3A;margin:0 0 5mm;padding-bottom:2.5mm;border-bottom:.8mm solid #5BB8FF;margin-top:11mm;break-after:avoid}
.capo{break-before:page}
h4{font-size:10.8pt;margin:4mm 0 1mm;color:#0B1F3A;break-after:avoid}
h3{font-size:12.5pt;color:#0B1F3A;margin:6mm 0 1.5mm;break-after:avoid}
p{margin:0 0 2.6mm;orphans:3;widows:3}
ul,ol{margin:0 0 3mm;padding-left:6mm}li{margin-bottom:1.4mm;break-inside:avoid}li::marker{color:#2B95E5;font-weight:600}
code{font:9.2pt "DejaVu Sans Mono",monospace;background:#eaf2fa;border-radius:1mm;padding:.2mm 1mm}
table{border-collapse:collapse;width:100%;margin:0 0 4mm;font-size:9.6pt}td,th{border-bottom:.2mm solid #cbd6e2;padding:1.4mm 2mm;text-align:left;vertical-align:top}
figure{margin:4mm auto;text-align:center;break-inside:avoid}
figure img{max-width:100%;max-height:92mm;border-radius:2mm;display:block;margin:0 auto}
figcaption{font-size:8.8pt;color:#5a6780;margin-top:1.6mm}
.copertina{height:297mm;width:210mm;background:#0B1F3A;color:#fff;padding:26mm 20mm 18mm;display:flex;flex-direction:column;break-after:page}
.copertina img.logo{width:44mm}
.copertina h1{font-size:40pt;line-height:1.05;margin:14mm 0 0;letter-spacing:-.02em}
.copertina .by{color:#5BB8FF;font-size:15pt;margin:2mm 0 0}
.copertina .che{font-size:19pt;margin:9mm 0 0}
.copertina .schermo{width:170mm;border-radius:3mm;margin-top:12mm;border:.3mm solid #2d4a70}
.copertina .nota{margin-top:auto;font-size:9.6pt;line-height:1.5;color:#c4d0e0}
.indice h2,.capo{margin-top:0}.indice ul{list-style:none;padding:0;font-size:11.5pt}.indice li{padding:1.7mm 0;border-bottom:.2mm solid #dbe4ee;margin:0}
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
    i = t.index(inizio)
    return t.index(fine, i) + len(fine)


def posto(t, dove, en):
    s = lambda a, b: b if en else a
    if dove == "p:avvio": return dopo(t, 'id="avvio"', "</ul>")
    if dove == "ol:installare": return dopo(t, s("<h3>Installare</h3>", "<h3>Installing</h3>"), "</ol>")
    if dove == "h2:desktop": return dopo(t, 'id="desktop"', "</h2>")
    if dove == "ul:desktop": return dopo(t, 'id="desktop"', "</ul>")
    if dove == "ul:file": return dopo(t, 'id="file"', "</ul>")
    if dove == "h3:4": return dopo(t, s("<h3>Utilità disco</h3>", "<h3>Disk utility</h3>"), "</p>")
    if dove == "ol:store": return dopo(t, 'id="store"', "</ol>")
    if dove == "win": return dopo(t, "<h3>Windows</h3>", "</p>")
    if dove == "mac": return dopo(t, "<h3>Mac</h3>", "</p>")
    if dove == "android": return dopo(t, "<h3>Android</h3>", "</ul>")
    if dove == "periferiche": return dopo(t, s("<h3>Gestione periferiche</h3>", "<h3>Device manager</h3>"), "</p>")
    if dove == "ia": return dopo(t, "<h3>Wolmuti AI</h3>", "</p>")
    if dove == "attivita": return dopo(t, s("<h3>I programmi inclusi</h3>", "<h3>The included programs</h3>"), "</ul>")
    if dove == "terminale": return dopo(t, s("<h3>I comandi di Windows, Mac e Linux</h3>", "<h3>Windows, Mac and Linux commands</h3>"), "</ul>")
    if dove == "bluetooth": return dopo(t, s("<h3>Mouse, tastiere e cuffie Bluetooth</h3>", "<h3>Bluetooth mice, keyboards and headphones</h3>"), "</ol>")
    if dove == "ul:rete": return dopo(t, 'id="rete"', "</ul>")
    if dove == "ol:condividi": return dopo(t, s("<h3>Condividere una tua cartella</h3>", "<h3>Sharing one of your folders</h3>"), "</ol>")
    raise KeyError(dove)


def componi(lingua):
    en = lingua == "en"
    t = (QUI / f"kernel/testi/manuale.{lingua}.html").read_text().replace("{versione}", VERSIONE)
    corpo = t[t.index("<body>") + 6 : t.index("</body>")]
    # le figure si inseriscono dal fondo, così le posizioni restano giuste
    gruppi = {}
    for dove, it, ing, rit, dit, den in FIGURE:
        gruppi.setdefault(dove, []).append(figura(ing if en else it, rit, den if en else dit))
    for pos, html in sorted(((posto(corpo, d, en), "".join(f)) for d, f in gruppi.items()), reverse=True):
        corpo = corpo[:pos] + html + corpo[pos:]
    # nel PDF non esistono le pagine interne del sistema
    corpo = re.sub(r'<p><a href="about:avviso">.*?</p>',
                   "<p>The full legal notice and the open source licences are in the system: Control panel, About.</p>" if en else
                   "<p>L'avviso legale completo e le licenze open source sono nel sistema: Pannello di controllo, Informazioni.</p>", corpo, flags=re.S)
    corpo = re.sub(r"<h1>.*?</h1>", "", corpo, count=1, flags=re.S)
    # i capitoli lunghi cominciano in una pagina nuova, quelli brevi si seguono
    for c in ("avvio", "desktop", "file", "recupero", "store", "programmi", "pannello", "utenti", "sicurezza"):
        corpo = corpo.replace(f'<h2 id="{c}">', f'<h2 class="capo" id="{c}">')
    i, f = corpo.index("<h2>"), corpo.index('<h2 class="capo" id="avvio">')
    corpo = f'<div class="indice">{corpo[i:f]}{corpo[:i]}</div>{corpo[f:]}'
    logo = Image.open(QUI / "tools/manuale/logo.png")
    schermo = Image.open(SCHERMATE / ("en/orbita.png" if en else "orbita.png")).convert("RGB")
    testi = (("User guide", f"Version {VERSIONE} beta",
              "Beta version, for study and testing only. The system is free, is not for sale and comes without any warranty: "
              "you use it at your own risk. Use it on a virtual machine or on a test computer, and keep a copy of your data elsewhere.")
             if en else
             ("Manuale d'uso", f"Versione {VERSIONE} beta",
              "Versione beta, solo per studio e test. Il sistema è gratuito, non si vende e arriva senza alcuna garanzia: "
              "lo usi a tuo rischio. Usalo su una macchina virtuale o su un computer di prova, e tieni altrove una copia dei tuoi dati."))
    titolo = "User Guide Universal OS" if en else "Manuale Universal OS"
    return f"""<!doctype html><html lang="{lingua}"><head><meta charset="utf-8"><title>{titolo} {VERSIONE}</title><style>{STILE}</style></head><body>
<section class="copertina"><img class="logo" src="{dati(logo)}" alt=""><h1>Universal OS</h1><p class="by">by wolmuti</p>
<p class="che">{testi[0]}<br>{testi[1]}</p><img class="schermo" src="{dati(schermo)}" alt=""><p class="nota">{testi[2]}</p></section>
{corpo}</body></html>"""


STAMPA = """
const {chromium}=require('playwright');(async()=>{const b=await chromium.launch();
for(let i=2;i<process.argv.length;i+=3){const p=await b.newPage();await p.goto('file://'+process.argv[i]);await p.evaluate(()=>document.fonts.ready);
await p.pdf({path:process.argv[i+1],preferCSSPageSize:true,printBackground:true,outline:true,tagged:true,displayHeaderFooter:true,headerTemplate:'<span></span>',
footerTemplate:'<div style="width:100%;font:7.5pt Inter,sans-serif;color:#7a879b;padding:0 17mm;display:flex;justify-content:space-between"><span>'+process.argv[i+2]+'</span><span class="pageNumber"></span></div>'});}
await b.close()})().catch(e=>{console.error(e);process.exit(1)});
"""

with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    (tmp / "stampa.js").write_text(STAMPA)
    USCITA.mkdir(parents=True, exist_ok=True)
    arg = []
    for l, nome, piede in (("it", f"Manuale-Universal-OS-{VERSIONE}-ITA.pdf", f"Universal OS {VERSIONE} beta by wolmuti"),
                           ("en", f"User-Guide-Universal-OS-{VERSIONE}-ENG.pdf", f"Universal OS {VERSIONE} beta by wolmuti")):
        (tmp / f"{l}.html").write_text(componi(l))
        arg += [str(tmp / f"{l}.html"), str(tmp / nome), piede]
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
