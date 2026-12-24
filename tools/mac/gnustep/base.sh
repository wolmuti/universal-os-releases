. /tmp/gs/amb.sh; . /opt/mac/share/GNUstep/Makefiles/GNUstep.sh; cd /tmp/gs/src/gnustep-base
nice make -j3 debug=yes > /tmp/gs/base2.log 2>&1; grep -m8 'error:' /tmp/gs/base2.log || make install debug=yes >> /tmp/gs/base2.log 2>&1
