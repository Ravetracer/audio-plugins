#!/bin/sh
# Takes the manual's screenshots (docs/images/) with tools/editor-shot.sh, on
# a private Xvfb. The projects are made from instruments of ZynAddSubFX's
# bank; the bank is offered to the browser through a scratch XDG_DATA_HOME.
# Runs inside the devbox:
#
#   ./devbox.sh tools/make-screenshots.sh
set -e
cd "$(dirname "$0")/.."
banks="$PWD/_dev_/zynaddsubfx/instruments/banks"
work=build-ws/screenshots
img=docs/images
mkdir -p "$work/data/Ferrozyn" "$img"
ln -sfn "$banks" "$work/data/Ferrozyn/banks"
export XDG_DATA_HOME="$PWD/$work/data"
export FERROZYN_FEATURES=clap,vst3,backend-gl SHOT_SECONDS=10

cargo build --release -q -p ferrozyn-render
project() {
   target/release/ferrozyn-render /dev/null --xiz "$banks/$2" --seconds 0.1 \
      --save-xml "$work/$1.xmz" > /dev/null
}
project add "Rhodes/0001-DX Rhodes 1.xiz"
project sub "Choir and Voice/0009-Choir Pad5.xiz"
project pad "Pads/0033-Synth Pad 1.xiz"
projects=tools/selftest/projects

# name | project | steps (the last moves the pointer off the window)
shot() {
   name=$1 proj=$2; shift 2
   tools/editor-shot.sh "$work/$name.png" "$proj" -- "$@" "mousemove 1300 880" > "$work/$name.log" 2>&1 \
      || { cat "$work/$name.log"; exit 1; }
   # 8-bit palette: the editor uses few colours, and the manual stays small
   convert "$work/$name.png" -colors 256 PNG8:"$img/$name.png"
   echo "    $img/$name.png"
}
shot add-global "$work/add.xmz"
shot add-oscillator "$work/add.xmz" click:395,79
shot sub "$work/sub.xmz" click:72,543
shot pad "$work/pad.xmz" click:72,575
shot effects "$projects/Struck_String_Big_Reverb_1.xmz" click:60,422
shot mixer "$projects/Split_keyboard.xmz" click:60,236
shot browser "$work/add.xmz" click:60,209 "sleep 4"
shot macro-learn "$work/add.xmz" click:60,395
shot part-settings "$work/add.xmz" click:60,77
shot kits "$work/add.xmz" click:60,263
