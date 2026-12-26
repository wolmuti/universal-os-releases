# Driver di rete di Linux dentro Universal OS

`osu-schede` è Linux 6.18.71 (GPL 2) compilato come programma (User-Mode Linux) con i suoi driver originali
Wi-Fi e di rete. Gira sul nostro nucleo come un programma qualunque: vede le schede solo attraverso
`/dev/osu-scheda` e scambia pacchetti e comandi con `/dev/osu-rete` (`kernel/src/schede.rs`).

1. `git clone --depth 1 -b v6.18.71 https://gitlab.com/linux-kernel/stable.git` (oppure i sorgenti da kernel.org).
2. `bash metti.sh <albero>` aggiunge i nostri file (`osu*.c`, `osu.h`) e le modifiche. Si può ripetere.
3. `cp linux.config <albero>/arch/um/configs/osu_defconfig; make ARCH=um osu_defconfig; make ARCH=um`
4. `bash firmware.sh <albero> <copia git di linux-firmware> <wireless-regdb> <uscita>` sceglie i firmware.
5. `SCHEDE=<albero> FIRMWARE=<uscita> bash ../radice.sh <cartella>` li mette nella raccolta dei programmi.

Chi distribuisce la ISO deve rendere disponibili questi sorgenti e quelli di Linux 6.18.71.

Provato: schede via cavo emulate da QEMU (igb, e1000e, e100, 8139cp) e Wi-Fi simulato (mac80211_hwsim con
hostapd: WPA2, PMF, rete aperta). Mai provato su schede Wi-Fi vere. Le reti solo WPA3 usano osu_sae.c (SAE, gruppo 19), provato contro hostapd con password giusta, sbagliata, ricordata e con il gettone contro gli abusi. Non ci sono reti aziendali e WEP.
