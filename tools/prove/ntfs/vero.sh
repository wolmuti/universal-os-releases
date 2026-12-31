cd /tmp/nt; export LD_LIBRARY_PATH=/tmp/nt/lib/x86_64-linux-gnu; H="timeout 40 h/target/release/h"
filt(){ python3 -I chk.py w.img | grep -v ripetut; }
cp ntfs.img w.img; truncate -s 200M w.img; yes | ./sbin/ntfsresize -f w.img >/dev/null 2>&1; ./bin/ntfsfix -d w.img | tail -1; $H w.img why
F=$($H w.img ls "/Large Directory" | sed -n 500p | cut -d' ' -f3-); echo "$F"; $H w.img rm "/Large Directory/$F"; $H w.img mv "/File.txt" "File rinominato.txt"; head -c 3000000 /dev/urandom > r.bin; $H w.img put /Large.txt r.bin; $H w.img mkdir "/Large Directory/nuova"; $H w.img put "/Large Directory/nuova/x.bin" r.bin; $H w.img label "Prova è"; filt; ./bin/ntfscat w.img "/Large Directory/nuova/x.bin" | cmp - r.bin; timeout 10 ./bin/ntfssecaudit w.img "Large Directory/nuova" 2>&1 </dev/null| head -40; ./sbin/ntfslabel w.img
$H w.img fuzz 3000 77 50000 60; filt; $H w.img rm "/Large Directory"; filt; ./sbin/ntfsresize -f -i w.img </dev/null| tail -4
