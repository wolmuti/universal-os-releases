# $1 nome $2 MB $3 blocco $4 passi $5 seme $6 max $7 crescita
export LD_LIBRARY_PATH=/tmp/nt/lib/x86_64-linux-gnu; I=/tmp/nt/$1.img; rm -f $I; truncate -s $2M $I
/tmp/nt/sbin/mkntfs -F -Q -q -c $3 -p 0 -H 255 -S 63 -s 512 $I >/dev/null 2>&1 || echo mkntfs no
/tmp/nt/h/target/release/h $I fuzz $4 $5 $6 $7 2>&1 | tail -3
python3 -I /tmp/nt/chk.py $I
/tmp/nt/sbin/ntfsresize -f -i -P $I 2>&1 | grep -iE "error|inconsist|corrupt|mismatch|in use|chkdsk" | head -4
