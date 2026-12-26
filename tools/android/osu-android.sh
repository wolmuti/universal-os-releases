#!/system/bin/sh
# osu-android.sh: la parte che lavora dentro Android completo. La chiama osu-android-servizio come amministratore.
#   avvio <lingua> <fuso> <disposizione tastiera>  |  app <file> <chiave>  |  ferma
. /system/etc/osu-ambiente
export PATH=/product/bin:/apex/com.android.runtime/bin:/apex/com.android.art/bin:/system_ext/bin:/system/bin:/system/xbin:/vendor/bin
unset LD_LIBRARY_PATH LD_PRELOAD
E=/data/local/osu
pronto() { [ "$(getprop sys.boot_completed)" = 1 ]; }
case $1 in
  avvio)
    # Quello che resta dell'accensione di prima fa cadere init.
    rm -rf /dev/__properties__ /dev/socket
    mkdir -p /dev/socket /data/property
    # Lingua e ora giuste gia' alla prima accensione.
    printf 'ro.product.locale=%s\npersist.sys.timezone=%s\n' "$2" "${3:-GMT}" > /vendor/default.prop
    # Il registro si tiene solo per le prove (se c'e' il file /.registro).
    f=/dev/null; [ -e /.registro ] && f=/data/registro.txt
    osu-registro >$f 2>/dev/null </dev/null &
    /system/bin/init second_stage & i=$!
    # La rete si collega solo quando le prove verso i server di Google sono spente.
    until settings put global captive_portal_mode 0 2>/dev/null; do kill -0 $i || exit 1; sleep 1; done
    settings put global auto_time 0; settings put global auto_time_zone 0; settings put global wifi_on 0
    settings put secure show_ime_with_hard_keyboard 0
    echo "RETE SU" > /dev/kmsg
    n=0; until pronto || [ $n -gt 900 ]; do sleep 1; n=$((n+1)); done
    pronto || exit 1
    [ "$(getprop persist.sys.locale)" = "$2" ] || setprop persist.sys.locale "$2"
    [ -z "$3" ] || [ "$(getprop persist.sys.timezone)" = "$3" ] || service call alarm 3 s16 "$3" >/dev/null
    # Lo schermo resta acceso e senza blocco: c'e' gia' quello di Universal OS. Un'app fatta per stare
    # in piedi si vede in piedi al centro, invece di girare tutto lo schermo.
    settings put system screen_off_timeout 2147483647; settings put secure lockscreen.disabled 1
    cmd window set-ignore-orientation-request true >/dev/null
    # Il volume si regola da Universal OS: quello di Android sta al massimo.
    cmd media_session volume --stream 3 --set 15 >/dev/null 2>&1
    input keyevent 82
    mkdir -p $E; : > /dev/osu-android-pronto
    # Foto, musica e video messi nella cartella in comune compaiono da soli nelle app, quando la copia e' finita.
    visti=$(ls -lR /dati/Android 2>/dev/null | cksum); prima=$visti
    while sleep 5 && kill -0 $i 2>/dev/null; do
      ora=$(ls -lR /dati/Android 2>/dev/null | cksum)
      [ "$ora" = "$prima" ] && [ "$ora" != "$visti" ] && { visti=$ora
        content call --uri content://media/ --method scan_volume --arg external_primary >/dev/null 2>&1; }
      prima=$ora
    done ;;
  app)
    n=0; until [ -e /dev/osu-android-pronto ] || [ $n -gt 900 ]; do sleep 1; n=$((n+1)); done
    p=$(cat "$E/$3" 2>/dev/null)
    if [ -z "$p" ] || ! pm path "$p" >/dev/null 2>&1; then
      prima=$(ls -d /data/app/*/*/ 2>/dev/null)
      # Il file passa ad Android a pezzi, cosi' si vede a che punto e'.
      tot=$(stat -c %s "$2"); pz=$(((tot / 40 / 262144 + 1) * 262144)); rm -f $E/esito
      { i=0; while [ $((i * pz)) -lt $tot ]; do
          dd if="$2" bs=$pz skip=$i count=1 2>/dev/null; i=$((i + 1)); n=$((i * pz)); [ $n -gt $tot ] && n=$tot
          [ $n = $tot ] && printf 'va\t%s\t-1\t%s\n' "$3" "$4" > /dev/progresso ||
            printf 'va\t%s\t%s\t%s MB / %s MB\n' "$3" $((n * 100 / tot)) $((n / 1048576)) $((tot / 1048576)) > /dev/progresso
        done; } | { pm install -S $tot -r > $E/nuovo 2>&1; mv $E/nuovo $E/esito; } & lavoro=$!
      while [ ! -e $E/esito ] && [ ! -e /data/local/annulla ]; do sleep 0.3; done
      if [ -e /data/local/annulla ]; then
        kill $lavoro 2>/dev/null; pkill -f 'pm install -S' 2>/dev/null; sleep 3
        # Se Android aveva quasi finito l'app c'e' lo stesso: si toglie.
        for d in $(ls -td /data/app/*/*/); do case $prima in *$d*) ;; *) d=${d%/}; d=${d##*/}; pm uninstall "${d%-??????????????????????==}" >/dev/null 2>&1 ;; esac; break; done
        exit 3
      fi
      r=$(cat $E/esito)
      case $r in *Success*) ;; *) echo "${r##*Failure }"; exit 1 ;; esac
      # La cartella nuova porta il nome del pacchetto.
      for d in $(ls -td /data/app/*/*/); do case $prima in *$d*) ;; *) d=${d%/}; d=${d##*/}; p=${d%-*}; case $d in *==) p=${d%-??????????????????????==} ;; esac; break ;; esac; done
      [ -n "$p" ] || exit 1
      echo "$p" > "$E/$3"
      # Le notifiche si vedono senza doverle permettere; si tolgono dalle impostazioni di Android.
      pm grant "$p" android.permission.POST_NOTIFICATIONS >/dev/null 2>&1
    fi
    a=$(cmd package resolve-activity --brief -c android.intent.category.LAUNCHER -a android.intent.action.MAIN "$p" | tail -n 1)
    case $a in */*) am start -n "$a" >/dev/null 2>&1 ;; *) exit 2 ;; esac ;;
  ferma)
    pronto && { svc power shutdown >/dev/null 2>&1 & n=0; while pidof system_server >/dev/null && [ $n -lt 25 ]; do sleep 1; n=$((n+1)); done; }
    sync ;;
esac
exit 0
