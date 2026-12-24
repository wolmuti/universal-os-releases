# un.sh nome app [sec]: una sola prova su uno schermo suo; CLIC="x,y x,y" preme prima della foto
cd /tmp/gs; k=$((40+RANDOM%50)); Xvfb :$k -screen 0 1000x700x24 >/dev/null 2>&1 & X=$!; sleep .7; DISPLAY=:$k timeout ${S:-7} bash lancia.sh "$2" > $1.log 2>&1 & sleep $((${S:-7}-1-${#CLIC}/7*1))
for c in $CLIC; do DISPLAY=:$k LD_LIBRARY_PATH=xd/usr/lib/x86_64-linux-gnu xd/usr/bin/xdotool mousemove ${c/,/ } sleep .2 mousedown 1 sleep .1 mouseup 1 sleep .5; done
DISPLAY=:$k import -window root $1.png; sleep 1; kill $X
grep -v 'style\|^$\|manca la\|mancano\|WORKAREA\|determine version' $1.log | tail -${L:-20} | cut -c1-${C:-240}
