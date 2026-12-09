#!/bin/sh
# Opens the editor on a private Xvfb display through ferrozyn-selftest --gui
# and photographs it. Never touches the user's desktop. Runs inside the devbox:
#
#   ./devbox.sh tools/editor-shot.sh out.png [project.xmz] [-- xdotool steps]
#
# Steps after `--` are run in order with `sleep 0.5` between them, each as
# `xdotool <step>` relative to the editor window (e.g. "click:120,300" is
# turned into a mousemove + click, "press:x,y" holds the button down, as
# on a key of the keyboard), so a screenshot can show a given view.
set -e
cd "$(dirname "$0")/.."
out="$1"; shift
project=""
if [ $# -gt 0 ] && [ "$1" != "--" ]; then project="$1"; shift; fi
[ "${1:-}" = "--" ] && shift
cargo build --release -q -p ferrozyn-selftest
tools/bundle.sh > /dev/null

display=:93
Xvfb $display -screen 0 1400x900x24 -nolisten tcp > /dev/null 2>&1 &
xvfb=$!
trap 'kill $xvfb 2>/dev/null' EXIT
sleep 0.5
export DISPLAY=$display
log=$(mktemp)
target/release/ferrozyn-selftest build-plugin/Ferrozyn.clap --gui "${SHOT_SECONDS:-8}" $project \
   ${SHOT_STATE:+--state "$SHOT_STATE"} > "$log" 2>&1 &
host=$!
for _ in $(seq 50); do
   grep -q "^window " "$log" && break
   sleep 0.1
done
win=$(sed -n 's/^window //p' "$log")
if [ -z "$win" ]; then cat "$log"; exit 1; fi
sleep 2
for step in "$@"; do
   case "$step" in
      click:*)  xy=${step#click:};  xdotool mousemove --window "$win" ${xy%,*} ${xy#*,} click 1 ;;
      rclick:*) xy=${step#rclick:}; xdotool mousemove --window "$win" ${xy%,*} ${xy#*,} click 3 ;;
      drag:*)   v=${step#drag:}; set -- $(echo "$v" | tr ',' ' ')
                xdotool mousemove --window "$win" $1 $2 mousedown 1 mousemove --window "$win" $3 $4 mouseup 1 ;;
      press:*)  xy=${step#press:};  xdotool mousemove --window "$win" ${xy%,*} ${xy#*,} mousedown 1 ;;
      wheel:*)  v=${step#wheel:}; set -- $(echo "$v" | tr ',' ' ')
                xdotool mousemove --window "$win" $1 $2 click $3 ;;
      *)        xdotool $step ;;
   esac
   sleep 0.5
done
sleep 0.5
import -window root -crop "$(xwininfo -id "$win" | awk '/Width:/{w=$2}/Height:/{h=$2}/Absolute upper-left X:/{x=$4}/Absolute upper-left Y:/{y=$4}END{printf "%dx%d+%d+%d", w,h,x,y}')" "$out"
wait $host || { cat "$log"; exit 1; }
cat "$log"
echo "$out"
