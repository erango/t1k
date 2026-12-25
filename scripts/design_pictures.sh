#!/bin/zsh
# Remakes resources/designs: the demo window in both designs, dark and light, from the app's own
# picture of itself (works with the screen locked; spinners aren't in it).
# Needs `cargo build` and ImageMagick; build again after, they are baked in.
cd ${0:A:h}/..; D=$(mktemp -d); H=$PWD/target/demo; mkdir -p $H resources/designs; cp target/debug/t1k $D/t1kpw
one(){ local n=d-$1-$2
 env HOME=$H ZDOTDIR=$H T1K_TELEMETRY=off T1K_DEMO=1 T1K_DEBUG_BACKGROUND=1 T1K_DEBUG_ACTIVE=1 T1K_DEBUG_SHOT=$D/$n.png,3 T1K_DESIGN=$1 T1K_THEME="$3" $D/t1kpw >$D/$n.log 2>&1
 # The window's buttons, where the log says the close button is.
 if [ $1 = prism ]; then x=62 y=64; else x=38 y=44; fi
 magick $D/$n.png -fill '#ff5f57' -draw "circle $x,$y $((x+14)),$y" -fill '#febc2e' -draw "circle $((x+46)),$y $((x+60)),$y" -fill '#28c840' -draw "circle $((x+92)),$y $((x+106)),$y" -background "$4" -flatten -resize 1824x -gravity north -crop 1824x1140+0+0 +repage -extent 1824x1140 -strip -quality 82 resources/designs/$1-$2.jpg }
for d in phosphor prism; do one $d dark "Mercury Dark" '#0c0d0f' & one $d light "Mercury Light" '#ffffff' & done
wait; rm -r $D
