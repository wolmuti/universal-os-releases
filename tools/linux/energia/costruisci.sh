# costruisci.sh <sorgenti di acpica> <uscita> [prova]: compila osu-energia (con `prova` il computer e' finto)
set -e
q=$(cd $(dirname $0); pwd); a=$1/source; o=$2; t=$(dirname $o)/acpica.d; mkdir -p $t
if [ ! -f $t/libacpica.a ]; then
  ls $a/components/{dispatcher,events,executer,hardware,namespace,parser,resources,tables,utilities}/*.c | grep -v rsdump | xargs -P4 -I{} sh -c 'gcc -O2 -w -DACPI_USE_LOCAL_CACHE -fno-strict-aliasing -I'$a'/include -c {} -o '$t'/$(basename {} .c).o'
  ar rcs $t/libacpica.a $t/*.o
fi
h=hw.c; [ -z "$3" ] || h=../../prove/energia/computer.c
gcc -O2 -static -DACPI_USE_LOCAL_CACHE -s -fno-strict-aliasing -Wall -Wno-unused-function -Wno-comment -I$a/include -I$q -o $o $q/{osl,ec,luce,hid,tocco,energia}.c $q/$h $t/libacpica.a -lpthread
