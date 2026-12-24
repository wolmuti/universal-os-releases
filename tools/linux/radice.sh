#!/bin/bash
set -e
# Crea la radice Linux con i pacchetti di Ubuntu 24.04. Uso: radice.sh <radice di partenza (ubuntu-base 24.04)>
R=$1
cat > $R/etc/apt/sources.list <<S
deb http://archive.ubuntu.com/ubuntu noble main universe
deb http://archive.ubuntu.com/ubuntu noble-updates main universe
deb http://archive.ubuntu.com/ubuntu noble-security main universe
S
printf '#!/bin/sh\nexit 101\n' > $R/usr/sbin/policy-rc.d; chmod +x $R/usr/sbin/policy-rc.d
printf 'path-exclude=/usr/share/doc/*\npath-exclude=/usr/share/man/*\npath-exclude=/usr/share/locale/*\npath-include=/usr/share/locale/it/*\npath-include=/usr/share/locale/locale.alias\npath-include=/usr/share/doc/*/copyright\n' > $R/etc/dpkg/dpkg.cfg.d/snello
mount --bind /proc $R/proc 2>/dev/null || true
export DEBIAN_FRONTEND=noninteractive LC_ALL=C
chroot $R apt-get update
chroot $R apt-get -y upgrade
chroot $R apt-get install -y --no-install-recommends \
  xvfb x11-xkb-utils xauth xterm locales ca-certificates fontconfig \
  fonts-dejavu-core fonts-liberation fonts-noto-color-emoji \
  libxcb1 libxcb-damage0 libxcb-xtest0 libxcb-composite0 libxcb-shm0 libxcb-xfixes0 libxcb-randr0 libxcb-icccm4 libxcb-ewmh2 \
  pulseaudio pulseaudio-utils libasound2-plugins \
  vlc-bin vlc-plugin-base vlc-plugin-video-output vlc-plugin-qt \
  qpdfview qpdfview-pdf-poppler-plugin \
  libreoffice-writer libreoffice-calc libreoffice-impress libreoffice-gtk3 libreoffice-l10n-it vlc-l10n qttranslations5-l10n qpdfview-translations \
  libgtk-3-0 libdbus-glib-1-2 libnss3 libxss1 libgbm1 libasound2t64 dbus-x11 \
  adwaita-icon-theme-full busybox-static file less nano strace \
  libxinerama1 libxcursor1 libxi6 libxrandr2 libxcomposite1 libxtst6 libxxf86vm1 libgnutls30t64 \
  7zip osslsigncode msitools
# Gli altri utenti partono dalla stessa cartella personale; dei fusi orari servono quelli del pannello.
# (vedi ZONES in kernel/src/time.rs)
# Delle traduzioni di Qt basta l'italiano.
find $R/usr/share/qt5/translations $R/usr/share/qpdfview -name "*.qm" ! -name "*_it.qm" -delete 2>/dev/null || true
