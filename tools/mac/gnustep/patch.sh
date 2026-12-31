# patch.sh: rifa le differenze di GNUstep in tools/mac/gnustep
for n in gui:0.33.0 back:0.33.0 base:1.31.1; do c=${n%%:*}; v=${n#*:}; cd /tmp/gs/src/gnustep-$c; o=/tmp/gs/orig/gnustep-$c-$v
 if [ ! -d $o ]; then mkdir -p /tmp/gs/orig; tar xf /tmp/gs/src/gnustep-${c}_$v.orig.tar.gz -C /tmp/gs/orig; ls -d /tmp/gs/orig/gnustep-$c*; fi
 find . \( -name '*.m' -o -name '*.h' -o -name '*.c' \) -not -path './obj/*' | sort | while read f; do f=${f#./}; [ -f $o/$f ] && ! cmp -s $o/$f $f && diff -u --label a/$f --label b/$f $o/$f $f; done > /tmp/gs/$c.patch.nuovo
 wc -l /tmp/gs/$c.patch.nuovo /tmp/b/u/tools/mac/gnustep/$c.patch | head -2; done
