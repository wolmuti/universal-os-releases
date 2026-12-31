q(){ r=$(timeout 200 bash /tmp/nt/prova.sh "$@" 2>&1); echo "$r" | grep -q "^ok" && echo "$r" | grep -q "^pulito" && echo ok || echo "== $*"$'\n'"$r"; rm -f /tmp/nt/$1.img; }
export -f q
for s in $(seq 100 139); do c=$(echo 512 1024 2048 4096 8192 65536 | tr ' ' '\n' | sed -n $((s%6+1))p); echo "s$s $((20+s%5*20)) $c 2500 $s $((s%4*70000+3000)) $((55+s%4*6))"; done | xargs -P 3 -I{} bash -c 'q {}' | sort | uniq -c
