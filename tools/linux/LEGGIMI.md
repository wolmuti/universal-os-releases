# Raccolta delle applicazioni (`applicazioni.img`)

L'immagine contiene una radice Ubuntu 24.04 non modificata, più Firefox, Wine 10 e pochi file di OS Universale. Il kernel la monta in sola lettura e tiene a parte le modifiche.

1. **Radice**: scompatta `ubuntu-base-24.04-base-amd64.tar.gz` in una cartella e lancia `sudo ./radice.sh <radice>` (circa 2 GB di pacchetti: LibreOffice, VLC, qpdfview, Xvfb, PulseAudio).
2. **Firefox**: scompatta il pacchetto ufficiale per Linux x86-64 in una cartella `firefox/`.
3. **Wine 10.0** dai sorgenti di winehq.org, con `gcc`, `mingw-w64`, `flex`, `bison` e le librerie di sviluppo di X11, freetype, fontconfig, gnutls e pulse:

   ```
   mkdir wine-build && cd wine-build
   ../wine-10.0/configure --prefix=/opt/wine --enable-archs=i386,x86_64 --disable-tests --without-vulkan --without-gstreamer --without-cups --without-sane --without-gphoto --without-pcap --without-capi --without-usb --without-v4l2 --without-krb5 --without-gssapi --without-dbus --without-opencl --without-wayland --without-netapi CFLAGS=-O2 CROSSCFLAGS=-O2
   make -j$(nproc) && make install DESTDIR=../wine-inst
   ```
4. **Ponte grafico**: `gcc -O2 -o ponte ponte.c -lX11 -lXtst -lXdamage -lXfixes`.
5. **Completamento**: `sudo ./finisci.sh <radice> <firefox> <wine-inst> <ponte>`. Con `MONO=<wine-mono.msi>` aggiunge anche il supporto ai programmi .NET.
6. **Immagine**: `LIVELLO=4 python3 ../mkapp.py <radice> 0.6.0 applicazioni.img`, poi `make iso APP=applicazioni.img`.

`scarica_nix.py` serve solo dove winehq.org non è raggiungibile: prende un file dalla cache pubblica di Nix e ne controlla l'impronta.

## I pezzi

- `ponte.c`: gestore delle finestre X11 che parla con il desktop attraverso `/dev/ponte`.
- `osu-sessione`: avvia una sola volta Xvfb, ponte, D-Bus e PulseAudio.
- `osu-avvia`, `osu-apri`, `osu-windows`: avviano un programma, aprono un file con l'applicazione adatta, eseguono un programma Windows.
