#!/bin/sh
# The manual's pictures, docs/images/*.png, on private Xvfb displays:
#
#   ./devbox.sh tools/make-screenshots.sh
set -e
cd "$(dirname "$0")/.."
tools/bundle.sh --gl > /dev/null
mkdir -p docs/images
export SHOT_NO_BUILD=1 SHOT_SECONDS=9 XDG_DATA_HOME=/tmp/shots
P=plugin/presets
d=110
shot() { d=$((d + 1)); n=$1; p=$2; shift 2; SHOT_DISPLAY=$d tools/editor-shot.sh "docs/images/$n.png" "$P/$p.harpulse" -- "$@" > "/tmp/$n.log" 2>&1 || cat "/tmp/$n.log"; }
shot main    02-slow-wave sleep:2 & d=111
shot tuning  20-kora click:782,34 move:300,790 sleep:1 & d=112
shot frets   16-gate-of-frets click:982,34 move:300,790 sleep:0.5 & d=113
shot presets 10-slow-orbit click:331,34 click:890,325 sleep:0.5 & d=114
shot look    14-seven-steps click:1194,34 click:978,130 move:300,790 sleep:1 & d=115
shot focus   13-tide click:1194,34 click:1220,82 move:60,770 sleep:3 &
d=116
shot rain    25-first-drops click:234,293 move:860,400 sleep:2 &
# Not all at once: a busy machine loses windows.
wait
d=117
shot bars    29-tin-roof click:526,275 move:860,400 sleep:1 & d=118
shot resonance 38-sympathy click:1113,77 move:860,700 sleep:2 & d=119
shot snow    41-ploughman sleep:1 click:392,71 move:860,700 sleep:0.5 & d=120
shot life    55-colony sleep:4 move:860,700 sleep:0.5 & d=121
shot bowls   82-triplet-tide sleep:3 move:860,700 sleep:0.5 & d=122
shot shapes  96-heavy-and-light sleep:3.2 move:860,700 sleep:0.2 & d=123
shot wheels  99-eight-in-three sleep:2.4 move:860,700 sleep:0.2 & d=124
shot patterns 69-four-chords click:1053,38 click:892,161 move:300,790 sleep:1 &
wait
ls -la docs/images
