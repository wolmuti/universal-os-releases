# Lo strato per i programmi (`applicazioni.img`)

L'immagine contiene solo file nostri: il livello Windows, il caricatore dei programmi Mac, il ponte grafico, gli script dello Store e il carattere Inter. Non ci sono programmi di altri: i componenti di Ubuntu e i programmi li scarica lo Store sul computer di chi li vuole. Il kernel monta l'immagine in sola lettura e tiene a parte le modifiche.

```
sudo apt install gcc mingw-w64 xorriso mtools dosfstools libzstd1 libx11-dev libxtst-dev libxdamage-dev libxfixes-dev
make -C windows
sudo bash tools/linux/radice.sh /tmp/radice
sudo python3 tools/mkapp.py /tmp/radice 0.9.0 applicazioni.img
make iso
```

## I pezzi

- `ponte.c`: gestore delle finestre X11 che parla con il desktop attraverso `/dev/ponte`; collega anche gli appunti.
- `osu-sessione`: avvia una sola volta Xvfb, ponte, D-Bus e PulseAudio.
- `osu-avvia`, `osu-apri`, `osu-windows`: avviano un programma, aprono un file con il programma adatto, eseguono un programma Windows.
- `osu-negozio`: lo Store (componenti, catalogo, ricerca, aggiornamenti, rimozione).
- `osu-installa`, `osu-verifica`: installano un file scaricato e ne controllano la firma.
