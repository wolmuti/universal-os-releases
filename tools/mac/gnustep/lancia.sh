export TZ=Europe/Rome LD_LIBRARY_PATH=/opt/mac/lib:/tmp/gs/r/usr/lib/x86_64-linux-gnu PATH=/opt/mac/bin:$PATH OSU_COCOA=/tmp/gs/cocoa.so OSU_MAC_DIAGNOSI=1
exec /tmp/gs/osu-mac "$@"
