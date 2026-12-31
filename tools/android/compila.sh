#!/bin/bash
# compila.sh <immagini LineageOS aperte (uscita di componi.py)> <uscita>: i nostri pezzi per Android completo.
# Servono gcc, clang e lld. I programmi della parte Android si collegano alle librerie delle immagini.
set -e
R=$(realpath $1); mkdir -p $2; O=$(realpath $2); cd "$(dirname "$0")"
for x in cornice:osu-cornice lmkd_osu:lmkd osu_registro:osu-registro; do gcc -O2 -static -s -Wall -o $O/${x#*:} ${x%:*}.c; done
L=$R/system/lib64; B=$R/apex/com.android.runtime/lib64/bionic
A="clang --target=x86_64-linux-android33 -O2 -fPIC -ffreestanding -nostdlib -fuse-ld=lld -Wl,-z,max-page-size=4096"
$A -shared -Wl,-soname,libnetd_updatable.so -Wl,--version-script=netd.map -o $O/libnetd_updatable.so netd_vuoto.c
$A -shared -msse2 -Wl,-soname,gralloc.osu.so -o $O/gralloc.osu.so gralloc_osu.c $B/libc.so $B/libdl.so $L/liblog.so
$A -shared -msse2 -Wl,-soname,libasound.so -o $O/libasound.so libasound_osu.c $B/libc.so $B/libdl.so $L/liblog.so
$A -pie -Wl,--dynamic-linker=/system/bin/linker64 -Wl,--allow-shlib-undefined -o $O/audio64 avvio.S audio64.c $L/libhidlbase.so $B/libc.so
# Il servizio dei suoni e dei video nelle immagini c'e' solo a 32 bit.
${A/x86_64/i686} -shared -msse2 -Wl,-soname,gralloc.osu.so -o $O/gralloc.osu32.so gralloc_osu.c ${B/lib64/lib}/libc.so ${B/lib64/lib}/libdl.so ${L/lib64/lib}/liblog.so
# Gli appunti in comune, in C++: parlano con il servizio delle immagini.
${A/clang /clang++ } -fno-rtti -fno-exceptions -std=c++17 -pie -Wl,--dynamic-linker=/system/bin/linker64 -Wl,--allow-shlib-undefined -o $O/appunti64 avvio.S appunti_osu.cpp "$R/vendor/lib64/vendor.waydroid.clipboard@1.0.so" $L/libhidlbase.so $L/libutils.so $B/libc.so
