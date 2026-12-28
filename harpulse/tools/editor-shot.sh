#!/bin/sh
# Opens the editor on a private Xvfb and photographs it. Never touches the
# desktop. Runs inside the devbox:
#
#   ./devbox.sh tools/editor-shot.sh out.png [state] [-- steps]
#
# Steps run in order: click:x,y  rclick:x,y  sclick:x,y (with Shift)
# dclick:x,y  move:x,y  wheel:x,y,button  drag:x,y,x2,y2  hold:x,y,x2,y2
# (the button stays down)  shot:file.png  sleep:seconds  type:text  key:name,
# anything else goes to xdotool. SHOT_SECONDS is how long the window stays,
# SHOT_CLAP the
# plugin, SHOT_STATE a file for the state it leaves, SHOT_ARGS more for the host.
# SHOT_VST3=1 opens the VST3's editor, SHOT_WINE=1 the Windows build's under wine
# (after tools/bundle.sh --windows --gl).
# Uses the GL build, since wgpu shows nothing under Xvfb.
set -e
here="$(cd "$(dirname "$0")/.." && pwd)"
out="$1"; shift
state=""
if [ $# -gt 0 ] && [ "$1" != "--" ]; then state="$1"; shift; fi
[ "${1:-}" = "--" ] && shift
gl=build/gl gui=--gui run="$here/target/release/selftest"
[ -z "${SHOT_WINE:-}" ] || { gl=build/windows-gl SHOT_NO_BUILD=1; }
[ -n "${SHOT_NO_BUILD:-}" ] || tools/bundle.sh --gl > /dev/null
clap="${SHOT_CLAP:-$(ls $gl/*.clap)}"
[ -z "${SHOT_VST3:-}" ] || { gui=--vst3-gui clap="${SHOT_CLAP:-$(ls $gl/*.vst3/Contents/*/*)}"; }

scratch=$(mktemp -d)
export XDG_CONFIG_HOME="${XDG_CONFIG_HOME:-$scratch/config}" XDG_DATA_HOME="${XDG_DATA_HOME:-$scratch/data}"
export DISPLAY=":${SHOT_DISPLAY:-93}"
Xvfb "$DISPLAY" -screen 0 2300x1700x24 -nolisten tcp > /dev/null 2>&1 &
xvfb=$!
trap 'kill $xvfb 2>/dev/null' EXIT
for _ in $(seq 50); do xdpyinfo > /dev/null 2>&1 && break; sleep 0.1; done
if [ -n "${SHOT_WINE:-}" ]; then
   . "$here/tools/wine.sh"
   run="/usr/lib/wine/wine64 $here/target/windows/x86_64-pc-windows-gnu/release/selftest.exe"
fi
log="$scratch/log"
$run "$clap" $gui "${SHOT_SECONDS:-6}" $state \
   ${SHOT_STATE:+--state "$SHOT_STATE"} ${SHOT_ARGS:-} > "$log" 2>&1 &
host=$!
for _ in $(seq 100); do grep -q "^window " "$log" && break; sleep 0.1; done
win=$(sed -n 's/^window //p' "$log" | tr -d '\r')
if [ -n "$win" ] && [ -n "${SHOT_WINE:-}" ]; then
   # What was printed is a Windows handle; the window sits at the corner.
   win=$(xwininfo -root | awk '/Window id:/{print $4}')
fi
[ -n "$win" ] || { cat "$log"; exit 1; }
sleep 1.5
shot() {
   import -window root -crop "$(xwininfo -id "$win" | awk '/Width:/{w=$2}/Height:/{h=$2}/Absolute upper-left X:/{x=$4}/Absolute upper-left Y:/{y=$4}END{printf "%dx%d+%d+%d", w,h,x,y}')" +repage "$1"
}
at() { xdotool mousemove --window "$win" "$1" "$2"; sleep 0.08; }
for step in "$@"; do
   v=${step#*:}
   IFS=, read -r a b c d <<IN
$v
IN
   case "$step" in
      click:*)  at $a $b; xdotool click 1 ;;
      rclick:*) at $a $b; xdotool click 3 ;;
      sclick:*) at $a $b; xdotool keydown shift click 1 keyup shift ;;
      dclick:*) at $a $b; xdotool click --repeat 2 --delay 60 1 ;;
      move:*)   at $a $b ;;
      wheel:*)  at $a $b; xdotool click $c ;;
      drag:*)   at $a $b; xdotool mousedown 1; for i in 1 2 3 4; do at $((a + (c - a) * i / 4)) $((b + (d - b) * i / 4)); done; xdotool mouseup 1 ;;
      hold:*)   at $a $b; xdotool mousedown 1; for i in 1 2 3 4; do at $((a + (c - a) * i / 4)) $((b + (d - b) * i / 4)); done ;;
      type:*)   xdotool type --delay 20 "$v" ;;
      key:*)    xdotool key "$v" ;;
      shot:*)   sleep 0.2; shot "$v" ;;
      sleep:*)  sleep "$v" ;;
      *)        xdotool $step ;;
   esac
   sleep 0.25
done
shot "$out"
wait $host || { cat "$log"; exit 1; }
cat "$log"
! grep -q panicked "$log"
