# clic.sh "x,y x,y>x,y": clic e trascinamenti con xdotool sul DISPLAY corrente
export LD_LIBRARY_PATH=/tmp/gs/xd/usr/lib/x86_64-linux-gnu; T=/tmp/gs/xd/usr/bin/xdotool
for q in $1; do case $q in s*) sleep ${q#s}; continue;; k:*) $T key ${q#k:}; sleep .3; continue;; t:*) $T type ${q#t:}; sleep .3; continue;; f:*) import -window root ${q#f:}.png; continue;; esac; a=${q%%>*}; $T mousemove ${a/,/ } sleep .2 mousedown 1 sleep .1; case $q in *">"*) IFS='>' read -ra p <<< "$q"; for ((i=1;i<${#p[@]};i++)); do $T mousemove ${p[i]/,/ } sleep .1; done;; esac; $T mouseup 1 sleep .5; done
