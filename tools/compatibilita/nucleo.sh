# nucleo.sh <nome> [mem]: spegne la macchina, mette nel disco installato (/root/w/d-<nome>.raw) il nucleo appena compilato e la riavvia dal disco
n=$1; m=${2:-5G}; K=/home/user/universal-os-releases/kernel/target/x86_64-unknown-none/release/kernel
if [ -e /tmp/q-$n.pid ] && kill -0 $(cat /tmp/q-$n.pid) 2>/dev/null; then
  python3 /root/lab/ser.py $n "spegni" 1 >/dev/null 2>&1; for i in $(seq 1 30); do kill -0 $(cat /tmp/q-$n.pid) 2>/dev/null || break; sleep 1; done; kill $(cat /tmp/q-$n.pid) 2>/dev/null; sleep 1
fi
cp $K /tmp/kernel-a && truncate -s 8M /tmp/kernel-a && MTOOLS_SKIP_CHECK=1 mcopy -o -i /root/w/d-$n.raw@@1M /tmp/kernel-a ::/kernel-a || exit 1
: > /root/p/$n-seriale.txt
bash /root/lab/vmt.sh $n /root/w/pn.iso $m -smp 2 -boot c -usb -device usb-tablet -drive file=/root/w/d-$n.raw,format=raw,if=ide,index=0 -drive file=/root/w/prove.img,format=raw,if=none,id=pr,snapshot=on -device usb-storage,drive=pr
for i in $(seq 1 120); do grep -q "desktop grafico avviato\|graphical desktop" /root/p/$n-seriale.txt 2>/dev/null && break; sleep 2; done; sleep 6

