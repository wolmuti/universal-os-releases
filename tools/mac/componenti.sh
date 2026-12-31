#!/bin/bash
# Mette nella radice $1 lo strato per i programmi Mac con finestre: GNUstep compilato in /opt/mac
# (tools/mac/gnustep) senza i pezzi per sviluppatori, e la nostra osu-cocoa.so.
# Le librerie di sistema che usa le installa lo Store ("Componenti Mac").
set -e
R=$1; QUI=$(cd "$(dirname "$0")" && pwd)
mkdir -p $R/opt/mac $R/System/Library/CoreServices
tar c -C /opt/mac --exclude=./include --exclude=./share --exclude=./lib/pkgconfig --exclude='./lib/GNUstep/Tools' --exclude='*.h' . | tar x -C $R/opt/mac
rm -rf $R/opt/mac/lib/GNUstep/Bundles/libgnustep-back-*   # lo disegna il modulo cairo
rm -rf $R/opt/mac/bin; mkdir $R/opt/mac/bin
for b in gdnc gpbs make_services gopen; do [ ! -f /opt/mac/bin/$b ] || cp /opt/mac/bin/$b $R/opt/mac/bin/; done
gcc -std=gnu11 -D_GNU_SOURCE -O2 -fPIC -shared -w -Werror=implicit-function-declaration -fexceptions -fobjc-exceptions -fno-strict-aliasing -DGNUSTEP -D_REENTRANT \
  -D_NATIVE_OBJC_EXCEPTIONS -DGNUSTEP_BASE_LIBRARY=1 -DGNU_RUNTIME=1 -DGNU_GUI_LIBRARY=1 -DBASE_NATIVE_OBJC_EXCEPTIONS=1 \
  -fconstant-string-class=NSConstantString -I/opt/mac/include $(pkg-config --cflags cairo poppler-glib 2>/dev/null) -o $R/opt/mac/lib/osu-cocoa.so \
  $QUI/{cocoa,grafica,aggiunte,tema,nib,pdf,mancanti,disposizione,tabelle,altri,car}.m -L/opt/mac/lib -Wl,-rpath,/opt/mac/lib -lgnustep-gui -lgnustep-base -l:libobjc.so.4 -l:libcairo.so.2 -lz -lpthread -lm
find $R/opt/mac -type f \( -name '*.so*' -o -perm -u+x \) -exec strip --strip-unneeded {} + 2>/dev/null || true
for d in $R/opt/mac/lib/GNUstep/CoreServices $R/System/Library/CoreServices; do install -Dm644 $QUI/SystemVersion.plist $d/SystemVersion.plist; done
python3 $QUI/immagini.py $R/opt/mac/lib/GNUstep/Images
# lzfse (BSD) apre le immagini compresse di Assets.car
cp -L ${LZFSE:-/usr/lib/x86_64-linux-gnu/liblzfse.so.1} $R/opt/mac/lib/liblzfse.so.1
