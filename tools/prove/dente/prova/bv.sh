kill $(cat /tmp/btvirt.pid) 2>/dev/null; rm -f /tmp/bt-server-*; cd /tmp; setsid stdbuf -oL /root/bz/bluez-5.72/emulator/btvirt -s > /root/p/btvirt.log 2>&1 & echo $! > /tmp/btvirt.pid; sleep .5
