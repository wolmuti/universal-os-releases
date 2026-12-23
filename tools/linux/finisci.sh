#!/bin/bash
# Completa la radice Linux: Firefox, Wine, ponte grafico, utente e impostazioni.
# Uso: finisci.sh <radice> <cartella FirefoxApp> <installazione di Wine> <ponte compilato>
set -e
R=$1; FX=$2; WI=$3; PONTE=$4; QUI=$(cd "$(dirname "$0")" && pwd)

grep -q '^utente:' $R/etc/passwd || {
  echo 'utente:x:1000:1000:Utente:/home/utente:/bin/bash' >> $R/etc/passwd
  echo 'utente:x:1000:' >> $R/etc/group
}
mkdir -p $R/home/utente $R/usr/local/bin $R/opt
echo universal-os > $R/etc/hostname
printf '127.0.0.1 localhost\n127.0.1.1 universal-os\n' > $R/etc/hosts
ln -sfn /proc/net/pnp $R/etc/resolv.conf   # i DNS avuti dalla rete
ln -sfn /usr/share/zoneinfo/Europe/Rome $R/etc/localtime; echo Europe/Rome > $R/etc/timezone
echo 'LANG=it_IT.UTF-8' > $R/etc/default/locale
[ -d $R/usr/lib/locale/it_IT.utf8 ] || chroot $R localedef -i it_IT -f UTF-8 --no-archive it_IT.UTF-8
[ -d $R/usr/lib/locale/en_US.utf8 ] || chroot $R localedef -i en_US -f UTF-8 --no-archive en_US.UTF-8
echo 5c1e0a5b7d3f4e6f8a9b0c1d2e3f4a5b > $R/etc/machine-id
mkdir -p $R/var/lib/dbus; ln -sfn /etc/machine-id $R/var/lib/dbus/machine-id

# Ponte e avvio
install -m755 $PONTE $R/usr/local/bin/ponte
install -m755 $QUI/osu-sessione $QUI/osu-avvia $QUI/osu-apri $QUI/osu-windows $R/usr/local/bin/

# Il nostro livello Windows (make -C windows) e il carattere dell'interfaccia
mkdir -p $R/usr/lib/osu-windows $R/usr/share/fonts/truetype/inter
install -m755 $QUI/../../windows/out/osu64.dll $QUI/../../windows/out/osu32.dll $QUI/../../windows/out/bloccnote.exe $R/usr/lib/osu-windows/
install -m644 $QUI/../../fonts/* $R/usr/share/fonts/truetype/inter/
install -m644 $QUI/40-universal-os.conf $R/etc/fonts/conf.d/40-universal-os.conf

# Firefox
rm -rf $R/opt/firefox; cp -a "$FX" $R/opt/firefox
rm -f $R/opt/firefox/{updater,crashreporter,minidump-analyzer,pingsender,precomplete,*.sig}
cat > $R/usr/local/bin/firefox <<'F'
#!/bin/sh
# Il recinto di sicurezza (sandbox) di Firefox usa funzioni di Linux che qui mancano.
export MOZ_DISABLE_CONTENT_SANDBOX=1 MOZ_DISABLE_GMP_SANDBOX=1 MOZ_DISABLE_RDD_SANDBOX=1 MOZ_DISABLE_SOCKET_PROCESS_SANDBOX=1 MOZ_DISABLE_UTILITY_SANDBOX=1
export MOZ_CRASHREPORTER_DISABLE=1 MOZ_WEBRENDER=1 MOZ_X11_EGL=0
exec /opt/firefox/firefox "$@"
F
chmod 755 $R/usr/local/bin/firefox
mkdir -p $R/opt/firefox/distribution $R/opt/firefox/defaults/pref
cat > $R/opt/firefox/distribution/policies.json <<'F'
{"policies":{"DisableAppUpdate":true,"DisableTelemetry":true,"DisableFirefoxStudies":true,"DontCheckDefaultBrowser":true,"OverrideFirstRunPage":"","OverridePostUpdatePage":"","NoDefaultBookmarks":true,"DisablePocket":true}}
F
cat > $R/opt/firefox/defaults/pref/osu.js <<'F'
pref("browser.tabs.inTitlebar", 0);
pref("intl.accept_languages", "it-IT, it, en-US, en");
pref("gfx.webrender.software", true);
pref("layers.acceleration.disabled", true);
pref("browser.startup.homepage", "about:home");
pref("browser.aboutwelcome.enabled", false);
pref("datareporting.policy.dataSubmissionEnabled", false);
pref("browser.shell.checkDefaultBrowser", false);
pref("browser.download.dir", "/dati/Scaricati");
pref("browser.download.folderList", 2);
pref("browser.cache.disk.capacity", 65536);
pref("security.sandbox.content.level", 0);
pref("dom.ipc.processCount", 3);
pref("general.smoothScroll", false);
pref("toolkit.cosmeticAnimations.enabled", false);
pref("ui.prefersReducedMotion", 1);
F

# Wine
rm -rf $R/opt/wine; cp -a $WI/opt/wine $R/opt/wine
rm -rf $R/opt/wine/share/man $R/opt/wine/include
find $R/opt/wine/lib/wine/x86_64-unix -name '*.so' -exec strip --strip-unneeded {} + 2>/dev/null || true
find $R/opt/wine/lib/wine/x86_64-unix -name '*.a' -delete; find $R/opt/wine/lib/wine/*-windows -name '*.a' -delete
find $R/opt/wine/lib/wine/x86_64-windows -type f -exec x86_64-w64-mingw32-strip --strip-debug {} + 2>/dev/null || true
find $R/opt/wine/lib/wine/i386-windows -type f -exec i686-w64-mingw32-strip --strip-debug {} + 2>/dev/null || true
for b in wine wineserver wineboot winecfg winefile wineconsole; do ln -sfn /opt/wine/bin/$b $R/usr/local/bin/$b; done

# Cartella di Windows gia' pronta, cosi' il primo programma parte subito
if [ ! -d $R/home/utente/.wine ]; then
  chown -R 1000:1000 $R/home/utente; chmod 1777 $R/tmp
  [ -e $R/proc/self ] || { mount --bind /proc $R/proc; SM=1; }
  [ -e $R/dev/null ] || mknod -m666 $R/dev/null c 1 3
  chroot --userspec=1000:1000 $R /usr/bin/env -i HOME=/home/utente USER=utente PATH=/usr/bin:/bin LANG=it_IT.UTF-8 WINEDEBUG=-all WINEDLLOVERRIDES=mscoree,mshtml= \
    bash -c '/opt/wine/bin/wineboot -i; /opt/wine/bin/wineserver -w'
  if [ -f "$MONO" ]; then
    cp "$MONO" $R/tmp/mono.msi; chmod 644 $R/tmp/mono.msi
    chroot --userspec=1000:1000 $R /usr/bin/env -i HOME=/home/utente USER=utente PATH=/usr/bin:/bin LANG=it_IT.UTF-8 WINEDEBUG=-all \
      bash -c '/opt/wine/bin/wine msiexec /i /tmp/mono.msi /qn; /opt/wine/bin/wineserver -w'
    rm -f $R/tmp/mono.msi
  fi
  [ -n "$SM" ] && umount $R/proc
fi

# Le cartelle personali di Wine sono quelle di Universal OS
U=$R/home/utente/.wine/drive_c/users/utente
for c in Documents:Documenti Pictures:Immagini Music:Musica Downloads:Scaricati; do rm -rf "$U/${c%:*}"; ln -s /dati/${c#*:} "$U/${c%:*}"; done

# Suoni: PulseAudio scrive in un "tubo" che porta alla scheda audio
mkdir -p $R/etc/pulse
cat > $R/etc/pulse/osu.pa <<'F'
load-module module-native-protocol-unix auth-anonymous=1 socket=/run/user/1000/pulse/native
load-module module-pipe-sink file=/run/user/1000/audio-osu format=s16le rate=48000 channels=2 sink_name=osu
set-default-sink osu
F

# VLC e qpdfview: impostazioni di partenza
mkdir -p $R/home/utente/.config/vlc $R/home/utente/.config/qpdfview
cat > $R/home/utente/.config/vlc/vlcrc <<'F'
[qt]
qt-privacy-ask=0
[core]
vout=xcb_x11
metadata-network-access=0
[dbus]
F
printf '[General]\nIsFirstStart=0\n' > $R/home/utente/.config/vlc/vlc-qt-interface.conf
mkdir -p $R/home/utente/.config/gtk-3.0
printf '[Settings]\ngtk-enable-animations=0\ngtk-application-prefer-dark-theme=0\ngtk-font-name=Inter 10\n' > $R/home/utente/.config/gtk-3.0/settings.ini
cat > $R/home/utente/.Xresources <<'F'
XTerm*faceName: DejaVu Sans Mono
XTerm*faceSize: 11
XTerm*background: #10141c
XTerm*foreground: #e6e6e6
XTerm*saveLines: 4000
F
printf 'PS1="\\u@universal-os:\\w\\$ "\nalias ls="ls --color=auto"\n[ -f ~/.bashrc.mio ] && . ~/.bashrc.mio\n' > $R/home/utente/.bashrc
printf '[ -f ~/.bashrc ] && . ~/.bashrc\n' > $R/home/utente/.profile
# LibreOffice: niente suggerimento del giorno all'avvio
cat > $R/etc/libreoffice/registry/osu.xcd <<'F'
<?xml version="1.0" encoding="UTF-8"?>
<oor:data xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:oor="http://openoffice.org/2001/registry"><dependency file="main"/><oor:component-data oor:package="org.openoffice.Office" oor:name="Common"><node oor:name="Misc"><prop oor:name="ShowTipOfTheDay"><value>false</value></prop><prop oor:name="FirstRun"><value>false</value></prop></node></oor:component-data></oor:data>
F
chroot $R fc-cache -s >/dev/null 2>&1 || true
mkdir -p $R/home/utente/.cache

# Pulizia: cio' che serve solo a installare pacchetti
rm -rf $R/var/cache/apt/* $R/var/lib/apt/lists/* $R/var/log/* $R/usr/share/doc-base $R/usr/share/info $R/usr/share/lintian $R/var/cache/debconf/*-old $R/usr/share/bug
chown -R 1000:1000 $R/home/utente
