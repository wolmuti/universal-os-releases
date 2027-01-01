#!/bin/bash
# Prepara la cartella che diventa `applicazioni.img`: solo file nostri (il livello Windows, il
# caricatore Mac, il ponte grafico, gli script) e i caratteri Inter e Montserrat. I programmi di altri non ci sono:
# li scarica lo Store. Servono gcc e le librerie di sviluppo di X11. Prima: make -C windows.
# Uso: radice.sh <cartella da creare>
# Per ARM64: ARCH=arm64 SYSROOT=<cartella con le librerie arm64 scompattate dai .deb> BUSYBOX=... QEMU_INTEL=... radice.sh <cartella>
# (compilatore aarch64-linux-gnu-gcc). Li' il livello Windows e il caricatore Mac non ci sono: i programmi per Intel/AMD
# passano dal traduttore /usr/bin/qemu-x86_64-static.
set -e
R=$1; QUI=$(cd "$(dirname "$0")" && pwd); O=$QUI/../..
[ -n "$R" ] && [ ! -e "$R" ] || { echo "la cartella non deve esistere" >&2; exit 1; }
mkdir -p $R/usr/local/bin $R/usr/lib/osu-windows $R/usr/share/osu $R/usr/share/fonts/truetype/inter $R/etc/fonts/conf.d $R/etc/pulse $R/etc/skel/.config/{vlc,gtk-3.0} $R/home $R/opt

ARCH=${ARCH:-amd64}
if [ $ARCH = arm64 ]; then
  CC="aarch64-linux-gnu-gcc -isystem $SYSROOT/usr/include"; L="-L$SYSROOT/usr/lib/aarch64-linux-gnu -Wl,-rpath-link,$SYSROOT/usr/lib/aarch64-linux-gnu -Wl,-rpath-link,$SYSROOT/lib/aarch64-linux-gnu -Wl,--allow-shlib-undefined"
else
  CC=gcc; L=
fi
$CC -O2 -s -o $R/usr/local/bin/ponte $QUI/ponte.c $L -lX11 -lXtst -lXdamage -lXfixes
$CC -O2 -s -o $R/usr/local/bin/osu-apk $QUI/osu-apk.c
$CC -O2 -s -o $R/usr/local/bin/osu-avvisi $QUI/osu-avvisi.c -ldl
$CC -O2 -s -o $R/usr/local/bin/osu-differenze $QUI/osu-differenze.c
python3 $O/tools/lingue.py c $O/tools/mac/lingue_c.h
[ $ARCH != amd64 ] || gcc -O2 -s -o $R/usr/local/bin/osu-mac -rdynamic $O/tools/mac/{carica,sys,rete,attributi}.c -Wl,--no-as-needed -lgcc_s -lm
[ $ARCH != amd64 ] || [ ! -d /opt/mac ] || bash $O/tools/mac/componenti.sh $R      # GNUstep compilato con tools/mac/gnustep
$CC -O2 -s -shared -fPIC -nostdlib -fno-stack-protector -Wl,-soname,osu-dito.so -o $R/usr/share/osu/osu-dito.so $QUI/android-dito.c
for f in $QUI/osu-*[a-z]; do case $f in *.c) ;; *) python3 $O/tools/lingue.py script $f $R/usr/local/bin/${f##*/}; chmod 755 $R/usr/local/bin/${f##*/};; esac; done   # con le cinque lingue
# Wolmuti AI (ia/LEGGIMI.md). Prima: cd ia && cargo build --release --target x86_64-unknown-linux-musl
IA=$O/ia/target/$([ $ARCH = arm64 ] && echo aarch64 || echo x86_64)-unknown-linux-musl/release/wolmuti-ia; [ ! -f $IA ] || install -m755 $IA $R/usr/local/bin/
# Android completo: i nostri pezzi, da mettere nelle immagini che scarica lo Store. ANDROID = uscita di tools/android/compila.sh
if [ -n "$ANDROID" ]; then
  mkdir -p $R/usr/share/osu/android; install -m755 $ANDROID/osu-cornice $R/usr/local/bin/
  install -m755 $ANDROID/{audio64,appunti64,libnetd_updatable.so,gralloc.osu.so,gralloc.osu32.so,libasound.so,lmkd,osu-registro} $O/tools/android/{componi.py,osu-android.sh} $R/usr/share/osu/android/
  install -m644 $O/tools/android/{init.rc,ambiente} $R/usr/share/osu/android/
fi
# I comandi di Linux nel Terminale anche senza i componenti: BusyBox (pacchetto busybox-static, GPL 2). Restano fuori quelli che toccano il sistema.
B=$R/usr/lib/osu-comandi; mkdir -p $B; install -m755 ${BUSYBOX:-/usr/bin/busybox} $B/busybox
for c in $(${BUSYBOX_ELENCO:-$B/busybox} --list | grep -vxE 'busybox|init|linuxrc|reboot|poweroff|halt|mount|umount|losetup|mk(swap|dosfs|e2fs)|swapo(n|ff)|(ins|rm|dep|lsm)mod|lsmod|mod(probe|info)|sulogin|login|getty|chroot|(pivot|switch)_root|run-init|fdisk|partprobe|udhcp.*|ifup|ifdown|vconfig|brctl|tunctl|nameif|nbd-client|klogd|syslogd|logread|crond|crontab|dpkg.*|rpm.*|passwd|chpasswd|su|adjtimex|hwclock|rdate|watchdog|telnetd|httpd|static-sh|uevent|loadfont|loadkmap|setkeycodes|dumpkmap|chvt|deallocvt|openvt|fsfreeze|fstrim|blkdiscard|svc|svok|acpid|top|traceroute6?|ssl_client'); do ln -s busybox $B/$c; done
if [ $ARCH = arm64 ]; then [ -z "$QEMU_INTEL" ] || install -D -m755 $QEMU_INTEL $R/usr/bin/qemu-x86_64-static; else
mkdir -p $R/usr/lib/osu-arm; install -m755 /usr/bin/qemu-aarch64-static $R/usr/lib/osu-arm/qemu-aarch64   # programmi ARM64 (pacchetto qemu-user-static, GPL 2)
install -m755 $O/windows/out/osu64.dll $O/windows/out/osu32.dll $O/windows/out/osuarm.dll $O/windows/out/avvia_arm $O/windows/out/bloccnote.exe $R/usr/lib/osu-windows/
fi
install -m644 $O/fonts/*.ttf $O/fonts/OFL-Inter.txt $O/fonts/OFL-Montserrat.txt $R/usr/share/fonts/truetype/inter/
# Le famiglie che i programmi Windows si aspettano (Arial, Times New Roman, Courier New e i simboli)
for f in liberation dejavu; do mkdir -p $R/usr/share/fonts/truetype/$f; install -m644 $O/fonts/$f/* $R/usr/share/fonts/truetype/$f/; done
# I driver Wi-Fi e di rete originali di Linux (schede/LEGGIMI.md): SCHEDE = albero di Linux compilato, FIRMWARE = uscita di firmware.sh
[ -z "$SCHEDE" ] || strip -o $R/usr/local/bin/osu-schede $SCHEDE/linux
# Batteria, coperchio, luminosita' e touchpad: ACPICA = sorgenti di acpica-unix (energia/costruisci.sh)
[ -z "$ACPICA" ] || bash $QUI/energia/costruisci.sh $ACPICA ${TMPDIR:-/tmp}/osu-energia
[ -z "$ACPICA" ] || install -m755 ${TMPDIR:-/tmp}/osu-energia $R/usr/local/bin/
[ -z "$FIRMWARE" ] || cp -a $FIRMWARE $R/usr/share/osu/firmware
install -m644 $QUI/40-wolmuti-os.conf $R/etc/fonts/conf.d/
install -m644 $QUI/mozilla.gpg $R/usr/share/osu/     # solo la chiave pubblica con cui Mozilla firma Firefox
install -m644 $QUI/android.css $R/usr/share/osu/
mkdir -p $R/usr/share/osu/sfondi; install -m644 $O/sfondi/*-[abc].jpg $R/usr/share/osu/sfondi/;

echo wolmuti-os > $R/etc/hostname
printf '127.0.0.1 localhost\n127.0.1.1 wolmuti-os\n' > $R/etc/hosts
echo 'LANG=it_IT.UTF-8' > $R/etc/locale.conf
ln -s /proc/net/pnp $R/etc/resolv.conf               # i DNS avuti dalla rete
# PulseAudio scrive in un "tubo" che porta alla scheda audio.
cat > $R/etc/pulse/osu.pa <<'F'
load-module module-native-protocol-unix auth-anonymous=1 socket=/run/user/1000/pulse/native
load-module module-pipe-sink file=/run/user/1000/audio-osu format=s16le rate=48000 channels=2 sink_name=osu
set-default-sink osu
F
# Le impostazioni di partenza di ogni utente.
S=$R/etc/skel
printf '[core]\nvout=xcb_x11\n' > $S/.config/vlc/vlcrc
printf '[Settings]\ngtk-enable-animations=0\ngtk-application-prefer-dark-theme=0\ngtk-font-name=Inter 10\n' > $S/.config/gtk-3.0/settings.ini
cat > $S/.config/user-dirs.dirs <<'F'
XDG_DESKTOP_DIR="/dati/Scrivania"
XDG_DOWNLOAD_DIR="/dati/Scaricati"
XDG_DOCUMENTS_DIR="/dati/Documenti"
XDG_MUSIC_DIR="/dati/Musica"
XDG_PICTURES_DIR="/dati/Immagini"
XDG_VIDEOS_DIR="/dati/Video"
F
cat > $S/.Xresources <<'F'
XTerm*faceName: DejaVu Sans Mono
XTerm*faceSize: 11
XTerm*background: #10141c
XTerm*foreground: #e6e6e6
XTerm*saveLines: 4000
F
printf 'PS1="\\u@wolmuti-os:\\w\\$ "\nalias ls="ls --color=auto"\n' > $S/.bashrc
printf '[ -f ~/.bashrc ] && . ~/.bashrc\n' > $S/.profile
chown -R 0:0 $R
