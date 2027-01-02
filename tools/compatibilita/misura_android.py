#!/usr/bin/env python3
"""misura_android.py <macchina> <android.tsv> [pacchetto...]: installa e apre le app Android dentro Wolmuti OS.
Serve Android completo gia' installato dallo Store. Gli .apk stanno sul disco esterno PROVE (cartella apk).
Per ogni app una schermata in /root/p/android/<pacchetto>.png e una riga in esiti.tsv: pacchetto, nome, secondi."""
import subprocess, sys, time, os
vm, elenco, solo = sys.argv[1], sys.argv[2], sys.argv[3:]
D = '/root/p/android/'; os.makedirs(D, exist_ok=True)
ATTESA = int(os.environ.get('ATTESA', '100'))
def ser(c, t=6): return subprocess.run(['python3', '/root/lab/ser.py', vm, c, str(t)], capture_output=True, text=True).stdout
def foto(n): subprocess.run(['python3', '/root/lab/q.py', vm, 'foto:' + n]); os.replace(f'/root/p/{vm}-{n}.png', D + n + '.png')
def acceso(): return 'ANDROID_PRONTO' in ser('linux sh -c "test -e /dev/osu-android-pronto && echo ANDROID_PR\'\'ONTO"', 5)

if not acceso():
    ser('linux sh -c "osu-avvia osu-android &"', 3)
    t = time.time()
    while time.time() - t < 1200 and not acceso(): time.sleep(20)
    print('Android acceso dopo', int(time.time() - t), 'secondi' if acceso() else 'secondi: NON ACCESO', flush=True)
    foto('00-acceso')
    if not acceso(): sys.exit(1)

for riga in open(elenco, encoding='utf-8'):
    if riga.startswith('#') or not riga.strip(): continue
    pacchetto, nome, file = riga.rstrip('\n').split('\t')[:3]
    if solo and pacchetto not in solo: continue
    t = time.time()
    ser(f'linux cp /esterni/PROVE/apk/{file} /home/utente/Scaricati/{file}', 90)
    ser(f'linux sh -c "osu-avvia osu-android /home/utente/Scaricati/{file} &"', 3)
    time.sleep(ATTESA)
    foto(pacchetto)
    ser(f'linux rm -f /home/utente/Scaricati/{file}', 5)
    with open(D + 'esiti.tsv', 'a', encoding='utf-8') as f: f.write(f'{pacchetto}\t{nome}\t{int(time.time() - t)}\n')
    print(pacchetto, nome, int(time.time() - t), flush=True)
