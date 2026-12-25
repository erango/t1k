#!/bin/zsh
# Remakes resources/designs: the demo window in both designs, dark and light.
# Needs `cargo build`, ImageMagick and an unlocked screen; build again after, they are baked in.
cd ${0:A:h}/..; D=$(mktemp -d); H=$PWD/target/demo; mkdir -p $H resources/designs; cp target/debug/t1k $D/t1kpw
[ -x target/window_id ] || swiftc -O -o target/window_id scripts/window_id.swift
one(){ env HOME=$H ZDOTDIR=$H T1K_TELEMETRY=off T1K_DEMO=1 T1K_DEBUG_BACKGROUND=1 T1K_DEBUG_ACTIVE=1 T1K_DESIGN=$1 T1K_THEME="$3" $D/t1kpw >$D/d-$1-$2.log 2>&1 & p=$!; sleep 5
 screencapture -x -o -l $(target/window_id $p | head -1) $D/d-$1-$2.png; kill $p
 if [ $1 = prism ]; then x=57 y=60; else x=38 y=44; fi
 # A background window's buttons are grey; paint them as they are in front.
 magick $D/d-$1-$2.png -fill '#ff5f57' -draw "circle $x,$y $((x+14)),$y" -fill '#febc2e' -draw "circle $((x+46)),$y $((x+60)),$y" -fill '#28c840' -draw "circle $((x+92)),$y $((x+106)),$y" -background "$4" -flatten -resize 1824x -gravity north -crop 1824x1140+0+0 +repage -extent 1824x1140 -strip -quality 82 resources/designs/$1-$2.jpg }
for d in phosphor prism; do one $d dark "Mercury Dark" '#0c0d0f'; one $d light "Mercury Light" '#ffffff'; done
rm -r $D
