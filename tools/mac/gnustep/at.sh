# at.sh app "clic prima" "clic dopo": attacca gdb fra i due gruppi di clic
cd /tmp/gs; Xvfb :9 -screen 0 1000x700x24 >/dev/null 2>&1 & X=$!; sleep .7
c() { for q in $1; do DISPLAY=:9 LD_LIBRARY_PATH=xd/usr/lib/x86_64-linux-gnu xd/usr/bin/xdotool mousemove ${q/,/ } sleep .2 mousedown 1 sleep .1 mouseup 1 sleep .6; done; }
DISPLAY=:9 bash lancia.sh "$1" > at.log 2>&1 & P=$!; sleep 8; c "$2"; sleep 1
(timeout 25 gdb -q -batch -p $P -ex "handle SIG32 SIG33 SIGPIPE SIGCHLD SIGUSR1 nostop noprint" -ex c -ex "bt 22" -ex "x/3i \$pc" -ex "info registers rdi rsi rax" > at.gdb 2>&1) & sleep 5; c "$3"; ${DOPO:-true}; sleep 6; DISPLAY=:9 import -window root at.png; kill $P $X
grep -v '^\[\|style\|warning' at.gdb | tail -${L:-32} | cut -c1-190
