#!/bin/bash
# Opens the editor on a Mac, as CLAP, VST3 and Audio Unit, drags in it and photographs it
# into build/log/. For GitHub's runners, after tools/release.sh macos or from
# tools/macos-test.sh, with the folder that has the bundles: it opens a window on
# the desktop. The Audio Unit has to be installed (tools/macos-au.sh). The host's
# steps are in tools/selftest/src/gui/macos.rs.
set -euo pipefail
cd "$(dirname "$0")/.."
scratch="$(mktemp -d)" home="$HOME"
export XDG_CONFIG_HOME="$scratch" XDG_DATA_HOME="$scratch" HOME="$scratch"
mkdir -p build/log
test=build/ship/macos/selftest
dir="${1:-build/ship/macos}"
for f in clap vst3 au; do
   case $f in
      clap) gui=--gui bundle=clap ;;
      vst3) gui=--vst3-gui bundle=vst3 ;;
      # Found where the user's Audio Units are, so in the real home.
      au) gui="--au-gui aumi:Hrpl:Rvtr" bundle=clap HOME="$home" ;;
   esac
   for drag in none drag sdrag; do
      steps="wait:10 shot:build/log/$f-$drag.png"
      [ $drag = none ] || steps="$drag:600,400,600,340 wait:10 shot:build/log/$f-$drag.png"
      echo "== $f, $drag"
      TEST_STEPS="$steps" "$test" "$dir/Harpulse.$bundle/Contents/MacOS/Harpulse" $gui 6 \
         --state "build/log/$f-$drag.state" --stopped
   done
   # A drag changes the state, one with Shift otherwise.
   for pair in "none drag" "none sdrag" "drag sdrag"; do
      set -- $pair
      if cmp -s "build/log/$f-$1.state" "build/log/$f-$2.state"; then
         echo "$f: $1 and $2 leave the same state" >&2; exit 1
      fi
   done
done
echo "all good"
