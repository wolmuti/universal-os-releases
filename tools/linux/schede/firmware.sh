#!/bin/bash
# firmware.sh <albero di Linux compilato> <copia git di linux-firmware> <cartella di wireless-regdb> <destinazione>
# Mette nella destinazione (/usr/share/osu/firmware) i soli firmware chiesti dai driver compilati,
# compressi, con i testi delle licenze.
set -e
L=$(realpath $1); F=$(realpath $2); R=$(realpath $3); QUI=$(cd "$(dirname "$0")" && pwd); mkdir -p $4; D=$(realpath $4); T=$(mktemp -d)
tr '\0' '\n' < $L/modules.builtin.modinfo | sed -n 's/.*\.firmware=//p' | sort -u | grep -v '^regulatory.db' > $T/voluti
git -C $F show HEAD:WHENCE > $T/whence; git -C $F ls-tree -r --name-only HEAD > $T/elenco
python3 -I $QUI/firmware.py $T/voluti $T/whence $T/elenco $F $D
install -m644 $R/lib/firmware/regulatory.db $R/lib/firmware/regulatory.db.p7s $D/
install -m644 $R/usr/share/doc/wireless-regdb/copyright $D/licenze/wireless-regdb
rm -rf $T
