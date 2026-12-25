. /tmp/gs/amb.sh; . /opt/mac/share/GNUstep/Makefiles/GNUstep.sh; cd /tmp/gs/src/gnustep-gui
nice make -j${J:-3} debug=yes > /tmp/gs/gui2.log 2>&1; grep -m8 'error' /tmp/gs/gui2.log || make install debug=yes >> /tmp/gs/gui2.log 2>&1
python3 /tmp/b/u/tools/mac/immagini.py /opt/mac/lib/GNUstep/Images
