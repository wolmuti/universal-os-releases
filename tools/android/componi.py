#!/usr/bin/env python3
# componi.py <cartella con system.zip e vendor.zip> <destinazione>
# Prepara Android completo dalle immagini LineageOS di Waydroid (senza niente di Google): le apre, toglie
# quello che qui non serve e mette i nostri pezzi, che stanno accanto a questo file.
# Scrive "percentuale<TAB>testo" come osu-negozio. Serve debugfs (e2fsprogs).
import glob, json, os, re, shutil, struct, subprocess, sys, tempfile, time, zipfile
QUI = os.path.dirname(os.path.realpath(__file__)) + '/'
DA, R = sys.argv[1].rstrip('/') + '/', sys.argv[2].rstrip('/') + '/'
LINGUA = os.environ.get('OSU_LINGUA', 'en')
def passo(p, it, en): print(f"{p}\t{it if LINGUA == 'it' else ALTRE.get(LINGUA, en)}...", flush=True)
ALTRE = {'fr': 'Préparation d\'Android', 'pt': 'A preparar o Android', 'es': 'Preparando Android'}
def leggi(f):
    with open(f) as h: return h.read()
def scrivi(f, s, modo=0o644):
    os.makedirs(os.path.dirname(f), exist_ok=True)
    with open(f, 'w') as h: h.write(s)
    os.chmod(f, modo)

def apri(nome, dove, da, a):
    """Tira fuori l'immagine dal pacchetto e ne copia tutto il contenuto in `dove`."""
    img = f'{DA}{nome}.img'
    with zipfile.ZipFile(f'{DA}{nome}.zip') as z, z.open(f'{nome}.img') as s, open(img, 'wb') as d:
        tot, fatto, ultimo = z.getinfo(f'{nome}.img').file_size, 0, -1
        while b := s.read(1 << 22):
            d.write(b); fatto += len(b)
            p = da + (a - da) * fatto // tot // 2
            if p != ultimo: ultimo = p; passo(p, 'Preparo Android', 'Preparing Android')
    os.remove(f'{DA}{nome}.zip')
    os.makedirs(dove, exist_ok=True)
    # La copia dura: la barra avanza con lo spazio occupato, se no sembra ferma.
    prima, meta = shutil.disk_usage(dove).used, (da + a) // 2
    with tempfile.TemporaryFile('w+') as err:
        c = subprocess.Popen(['debugfs', '-R', f'rdump / {dove}', img], stdout=subprocess.DEVNULL, stderr=err, stdin=subprocess.DEVNULL)
        while c.poll() is None:
            time.sleep(1)
            p = meta + (a - meta) * min(max(shutil.disk_usage(dove).used - prima, 0), tot) // tot
            if p > ultimo and p < a: ultimo = p; passo(p, 'Preparo Android', 'Preparing Android')
        err.seek(0); e = err.read()
    e = [l for l in e.splitlines() if l and not l.startswith('debugfs ')]
    if e: sys.exit('debugfs: ' + e[0])
    os.remove(img)
    passo(a, 'Preparo Android', 'Preparing Android')

shutil.rmtree(R, ignore_errors=True)
apri('system', R, 0, 60)
shutil.rmtree(R + 'vendor', ignore_errors=True) if not os.path.islink(R + 'vendor') else os.remove(R + 'vendor')
apri('vendor', R + 'vendor', 60, 85)

# Quello che qui non serve: programmi dell'interfaccia del telefono, caratteri enormi.
def togli(*modelli):
    for m in modelli:
        for f in glob.glob(R + m):
            os.remove(f) if os.path.islink(f) or not os.path.isdir(f) else shutil.rmtree(f)
togli('lost+found', 'vendor/lost+found', 'system/framework/x86', 'system/framework/oat/x86',
      'system/system_ext/priv-app/ThemePicker', 'system/system_ext/priv-app/Seedvault', 'system/product/media', 'system/fonts/NotoSerif*CJK*',
      'system/app/NfcNci', 'system/app/SecureElement', 'system/app/EasterEgg', 'system/product/app/webview/lib/x86', 'system/system_ext/priv-app/EmergencyInfo',
      'system/system_ext/priv-app/WaydroidUpdater', 'system/priv-app/LiveWallpapersPicker', 'system/product/app/Aperture', 'system/priv-app/MmsService',
      'system/system_ext/priv-app/LineageParts', 'system/product/app/Jelly')

# mediaserver, che fa suonare e vedere i filmati a chi usa MediaPlayer, c'e' solo a 32 bit: delle librerie a
# 32 bit restano le sue e quelle che servono al suo pezzo di grafica.
def servono(f):
    """Le librerie chieste da un file ELF a 32 bit."""
    with open(f, 'rb') as h: b = h.read()
    if b[:5] != b'\x7fELF\x01': return []
    ph, n = struct.unpack_from('<I', b, 28)[0], struct.unpack_from('<H', b, 44)[0]
    seg = [struct.unpack_from('<8I', b, ph + i * 32) for i in range(n)]
    dove = lambda va: next(va - s[2] + s[1] for s in seg if s[0] == 1 and s[2] <= va < s[2] + s[4])
    din = next((struct.unpack_from(f'<{s[4] // 4}I', b, s[1]) for s in seg if s[0] == 2), ())
    voci = list(zip(din[::2], din[1::2]))
    testi = dove(next((v for t, v in voci if t == 5), 0)) if voci else 0
    return [b[testi + v:b.index(b'\0', testi + v)].decode() for t, v in voci if t == 1]
def tieni(partenze, cartelle, tenute):
    coda = [R + p for p in partenze]
    while coda:
        f = coda.pop()
        if f in tenute: continue
        tenute.add(f)
        # I collegamenti sono assoluti, e /apex per ora sta in system.
        if os.path.islink(f):
            p = os.readlink(f)
            coda.append(R + ('system' + p if p.startswith('/apex/') else p[1:])); continue
        coda += [p for p in (next((d + n for d in [os.path.dirname(f) + '/'] + cartelle if os.path.lexists(d + n)), None) for n in servono(f)) if p]
tenute, vndk = set(), R + 'system/apex/com.android.vndk.current/lib/'
sistema = [R + 'system/lib/'] + [d for d in sorted(glob.glob(R + 'system/apex/*/lib/') + glob.glob(R + 'system/apex/*/lib/bionic/')) if d != vndk]
tieni(['system/bin/mediaserver'], sistema, tenute)
tieni(['vendor/lib/hw/android.hardware.graphics.mapper@2.0-impl-2.1.so', 'vendor/lib/hw/gralloc.default.so'], [R + 'vendor/lib/', vndk] + sistema, tenute)
for l in [R + 'system/lib', R + 'vendor/lib'] + glob.glob(R + 'system/apex/*/lib'):
    for base, dirs, files in os.walk(l, topdown=False):
        for f in files + [d for d in dirs if os.path.islink(f'{base}/{d}')]:
            if f'{base}/{f}' not in tenute: os.remove(f'{base}/{f}')
        if not os.listdir(base): os.rmdir(base)

for base, dirs, _ in os.walk(R):
    if os.path.basename(base) == 'oat' and 'x86' in dirs: shutil.rmtree(base + '/x86'); dirs.remove('x86')
if not os.path.islink(R + 'apex'): shutil.rmtree(R + 'apex', ignore_errors=True)
os.rename(R + 'system/apex', R + 'apex'); os.symlink('/apex', R + 'system/apex')
if os.path.lexists(R + 'etc'): os.remove(R + 'etc')
os.symlink('system/etc', R + 'etc')

# L'avvio: un file solo, il nostro, con le cartelle che crea quello del sistema.
amb = leggi(QUI + 'ambiente')
cp = [f'    export {k} ' + re.search(rf'^{k}=(\S+)', amb, re.M)[1] for k in ('BOOTCLASSPATH', 'DEX2OATBOOTCLASSPATH', 'SYSTEMSERVERCLASSPATH')]
cp.append('    export STANDALONE_SYSTEMSERVER_JARS ' + ':'.join('/apex/com.android.' + x for x in (
    'btservices/javalib/service-bluetooth.jar', 'os.statsd/javalib/service-statsd.jar', 'scheduling/javalib/service-scheduling.jar',
    'tethering/javalib/service-connectivity.jar', 'uwb/javalib/service-uwb.jar', 'wifi/javalib/service-wifi.jar')))
cartelle = [re.sub(r' encryption=\w+', '', l) for l in leggi(R + 'system/etc/init/hw/init.rc').splitlines() if re.match(r'\s+mkdir /data/(?!user/0)', l)]
moduli = sorted(n for n in os.listdir(R + 'apex') if n.startswith('com.'))
apex = [f'    mkdir /data/{b}/apexdata/{n} {m} system system' for n in moduli for b, m in (('misc', '0771'), ('misc_de/0', '0771'), ('misc_ce/0', '0771'))]
apex.append('    mkdir /data/misc/apexdata/com.android.tethering/netstats 0771 system system')
rc = leggi(QUI + 'init.rc').replace('@CLASSPATH@', '\n'.join(cp)).replace('@CARTELLE@', '\n'.join(cartelle)).replace('@APEX@', '\n'.join(apex))
# Annunci, cuffie senza fili e finestre del Wi-Fi del telefono: non servono, e la prima accensione li prepara uno per uno.
togli('apex/com.android.adservices/priv-app/AdServicesApk*', 'apex/com.android.ondevicepersonalization/app/OnDevicePersonalization*',
      'apex/com.android.tethering/app/HalfSheetUX*', 'apex/com.android.wifi/app/OsuLogin*', 'apex/com.android.wifi/app/WifiDialog*')
togli('system/etc/init', 'vendor/etc/init')
scrivi(R + 'system/etc/init/hw/init.rc', rc); os.makedirs(R + 'vendor/etc/init')
scrivi(R + 'system/etc/osu-ambiente', ''.join(f'export {l}\n' for l in amb.splitlines() if l))

# Niente cgroup: le priorita' le decide Wolmuti OS.
scrivi(R + 'system/etc/cgroups.json', json.dumps({'Cgroups': [], 'Cgroups2': {'Path': '/sys/fs/cgroup', 'Mode': '0775', 'UID': 'system', 'GID': 'system', 'Controllers': []}}))
t = json.loads(re.sub(r'^\s*//.*$', '', leggi(R + 'system/etc/task_profiles.json'), flags=re.M))
t['Attributes'] = []
for p in t['Profiles']: p['Actions'] = []
scrivi(R + 'system/etc/task_profiles.json', json.dumps(t))

for a in ('system/build.prop', 'vendor/build.prop', 'vendor/odm/etc/build.prop', 'system/system_ext/etc/build.prop', 'system/product/etc/build.prop'):
    if not os.path.exists(R + a): continue
    s = re.sub(r'(abilist)=x86_64.*', r'\1=x86_64', leggi(R + a)); s = re.sub(r'(abilist32)=.*', r'\1=', s)
    s = s.replace('zygote64_32', 'zygote64').replace('ro.debuggable=1', 'ro.debuggable=0').replace('persist.sys.usb.config=adb', 'persist.sys.usb.config=none')
    # Alla prima accensione i programmi di Android si preparano in fretta; il resto lo fa piano piano da solo.
    s = re.sub(r'(pm\.dexopt\.(?:first-boot|boot-after-ota))=.*', r'\1=extract', s)
    s = re.sub(r'(ro\.product\.(?:\w+\.)?model)=.*', r'\1=Wolmuti OS', s)
    if a == 'vendor/build.prop':
        s += '\n'.join(('', 'ro.hardware=osu', 'ro.boot.hardware=osu', 'ro.hardware.gralloc=osu', 'ro.hardware.egl=angle', 'ro.hardware.vulkan=pastel',
                        'debug.stagefright.ccodec=4', 'ro.sf.lcd_density=160', 'dalvik.vm.extra-opts=-XjdwpProvider:none', 'dalvik.vm.usejit=true',
                        'dalvik.vm.dex2oat64.enabled=true', 'ro.hw_timeout_multiplier=10', 'config.disable_cameraservice=true',
                        # Preparare tutti i disegni prima di partire, senza scheda video, tiene fermo l'avvio quasi un minuto.
                        'service.sf.prime_shader_cache=0', ''))
    scrivi(R + a, s, os.stat(R + a).st_mode & 0o777)

os.rename(R + 'apex/com.android.vndk.current', R + 'apex/com.android.vndk.v33')
scrivi(R + 'apex/apex-info-list.xml', '<?xml version="1.0" encoding="utf-8"?>\n<apex-info-list>\n' + ''.join(
    f'<apex-info moduleName="{n}" modulePath="/system/apex/{n}" preinstalledModulePath="/system/apex/{n}" versionCode="339990000" versionName="" isFactory="true" isActive="true" lastUpdateMillis="0" provideSharedApexLibs="false"></apex-info>\n'
    for n in sorted(os.listdir(R + 'apex')) if n.startswith('com.')) + '</apex-info-list>\n')

# I nostri pezzi al posto di quelli per un telefono vero.
for n, d in (('audio64', 'vendor/bin/hw/'), ('appunti64', 'vendor/bin/hw/'), ('libnetd_updatable.so', 'apex/com.android.tethering/lib64/'), ('gralloc.osu.so', 'vendor/lib64/hw/'),
             ('libasound.so', 'vendor/lib64/'), ('lmkd', 'system/bin/'), ('osu-registro', 'system/bin/'), ('osu-android.sh', 'system/bin/')):
    if os.path.lexists(R + d + n): os.remove(R + d + n)
    shutil.copy(QUI + n, R + d + n); os.chmod(R + d + n, 0o755)
shutil.copy(QUI + 'gralloc.osu32.so', R + 'vendor/lib/hw/gralloc.osu.so'); os.chmod(R + 'vendor/lib/hw/gralloc.osu.so', 0o755)
# Niente filtro dei pacchetti: iptables-restore risponde solo ai segnali di netd.
for n in ('iptables', 'ip6tables'):
    p = R + f'system/bin/{n}-restore'; os.remove(p)
    scrivi(p, '#!/system/bin/sh\nwhile read -r l; do case "$l" in "#"*) echo "$l";; esac; done\n', 0o755)
togli('vendor/lib64/hw/hwcomposer.waydroid.so')

# I servizi che non ci sono si tolgono dall'elenco, altrimenti Android li aspetta per sempre.
p = R + 'vendor/etc/vintf/manifest.xml'
scrivi(p, re.sub(r'\s*<hal.*?</hal>', lambda m: '' if re.search('camera.provider|media.omx|sensors|vendor.waydroid(?!.clipboard)', m[0]) else m[0], leggi(p), flags=re.S))
togli('vendor/etc/vintf/manifest/android.hardware.cas@1.2-service.xml')
for f in glob.glob(R + 'vendor/etc/permissions/*'):
    if re.search(r'camera|sensor|location\.gps|wifi|sip|usb\.accessory|verified_boot', os.path.basename(f)): os.remove(f)
f = R + 'vendor/etc/permissions/handheld_core_hardware.xml'
scrivi(f, re.sub(r'\s*<feature name="android.hardware.(camera|sensor|bluetooth|location.gps|wifi|nfc|telephony)[^>]*>', '', leggi(f)))
# Wi-Fi e USB invece ci sono anche senza schede: molti programmi li chiedono e si fermano se mancano.
for n in ('wifi', 'usb.host'):
    scrivi(R + f'vendor/etc/permissions/osu.{n}.xml', f'<?xml version="1.0" encoding="utf-8"?>\n<permissions>\n    <feature name="android.hardware.{n}" />\n</permissions>\n')
scrivi(R + 'system/etc/appops-iniziale.xml', '<?xml version="1.0" encoding="utf-8" standalone="yes" ?>\n<app-ops v="1"><pkg n="android"><uid n="1000"><op n="0" /></uid></pkg></app-ops>\n')
passo(95, 'Preparo Android', 'Preparing Android')
scrivi(R + '.pronto', '1\n')
