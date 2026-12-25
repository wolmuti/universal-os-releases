# un.sh nome app [sec]: una sola prova su uno schermo suo; CLIC="x,y x,y" preme prima della foto
cd /tmp/gs; k=$((40+RANDOM%50)); Xvfb :$k -screen 0 1000x700x24 >/dev/null 2>&1 & X=$!; sleep .7; DISPLAY=:$k timeout 60 bash lancia.sh "$2" > $1.log 2>&1 & A=$!; sleep ${S:-6}
[ -z "$CLIC" ] || DISPLAY=:$k bash clic.sh "$CLIC"
DISPLAY=:$k import -window root $1.png; kill $A; sleep .3; kill $X
grep -v 'style\|^$\|manca la\|mancano\|WORKAREA\|determine version\|TextContainer' $1.log | tail -${L:-20} | cut -c1-${C:-240}
