# gg.sh <programma>: dove cade
cd /tmp/gs; cat > /tmp/gs/gg.gdb <<'G'
set env LD_LIBRARY_PATH=/opt/mac/lib:/tmp/gs/r/usr/lib/x86_64-linux-gnu
set env OSU_COCOA=/tmp/gs/cocoa.so
set env OSU_MAC_DIAGNOSI=1
set env TZ=Europe/Rome
set env DISPLAY=:7
handle SIG32 SIG33 SIGPIPE SIGCHLD SIGUSR1 nostop noprint
run
bt 14
x/3i $pc
G
timeout ${T:-25} gdb -q -batch -x gg.gdb --args ./osu-mac "$1" 2>&1 | grep -v '^\[\|style\|warning' | tail -${L:-24} | cut -c1-180
