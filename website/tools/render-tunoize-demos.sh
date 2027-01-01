#!/usr/bin/env bash
#
# Renders Tunoize's website demos into website/demos/tunoize, with the same
# loudness treatment as render-ap-demos.sh (its functions are used). The input
# is Shapeau's dry loop, so render that first. Run from the repository root,
# with tunoize/build built, in the build container:
#
#   ./devbox.sh website/tools/render-tunoize-demos.sh
set -euo pipefail
export LC_ALL=C
W=tunoize/build/demo; IN=website/demos/shapeau/01-Dry.flac
mkdir -p "$W" website/demos/tunoize
# the eight bars only, twice, so a scan has room
ffmpeg -loglevel error -y -i $IN -af "atrim=end=14.769231,asetpts=N/SR/TB" -ar 48000 -ac 2 -c:a pcm_f32le $W/one.wav
ffmpeg -loglevel error -y -i $W/one.wav -i $W/one.wav -filter_complex "[0][1]concat=n=2:v=0:a=1" -c:a pcm_f32le $W/two.wav
R="tunoize/build/tunoize-render --plugin tunoize/build/Tunoize.clap --bpm 130"
r(){ o=$1; i=$2; s=$3; p=$4; shift 4; $R --in $W/$i.wav --seconds $s --preset $p --out $W/$o.wav "$@"; }
cp $W/one.wav $W/01-Dry.wav &
r 02-Kitchen-AM two 29.538 kitchen_am --ramp tune=0.02:0.62 &
r 03-Finding-the-Song two 29.538 last_station_home --ramp tune=0:0.9 &
r 04-Shortwave-Night two 29.538 shortwave_night --ramp tune=0.05:0.75 & wait
r 05-Teletype-Room two 29.538 teletype_room --ramp tune=0.05:0.95 &
r 06-FM-Drive one 14.769 fm_drive --ramp tune=0.05:0.8 &
r 07-Digital-Dropout one 14.769 digital_dropout --ramp tune=0.1:0.8 &
r 08-Station-Hopper two 29.538 station_hopper & wait
r 09-Pocket-Transistor one 14.769 pocket_transistor &
r 10-Slow-Search two 29.538 slow_search & wait

# the functions of the website's own script, so every file gets the same treatment
eval "$(sed -n '/^measure()/,/^}/p;/^audible_end()/,/^}/p;/^finish()/,/^}/p;/^manifest()/,/^}/p' website/tools/render-ap-demos.sh)"
OUTROOT=website/demos; WORK=$W; s=tunoize
L="Input: the same eight bars at 130 BPM as the dry take (RumpelKiste drums, SäureKiste bass, ReSIDent chords)"
f(){ ( WORK=$W/w$1; mkdir -p $WORK; rm -f $WORK/$s.tsv; finish $W/$2.wav $s "$2" "$3" "Tunoize" "$4" "$5" ); }
f 01 01-Dry "Dry Loop" "(none, dry input)" "The input on its own, no Tunoize: eight bars at 130 BPM of RumpelKiste drums, SäureKiste bass and ReSIDent chords." &
f 02 02-Kitchen-AM "Kitchen AM" "Kitchen AM" "Factory preset Kitchen AM, Tune automated from 2 to 62 % of the dial. $L, twice." &
f 03 03-Finding-the-Song "Finding the Song" "Last Station Home" "Factory preset Last Station Home, Tune automated from 0 to 90 % of the dial, where its one full station is. $L, twice." &
f 04 04-Shortwave-Night "Shortwave Night" "Shortwave Night" "Factory preset Shortwave Night, Tune automated from 5 to 75 % of the dial. $L, twice." &
wait
f 05 05-Teletype-Room "Teletype Room" "Teletype Room" "Factory preset Teletype Room, Tune automated from 5 to 95 % of the dial. $L, twice." &
f 06 06-FM-Drive "FM Drive" "FM Drive" "Factory preset FM Drive, Tune automated from 5 to 80 % of the dial. $L." &
f 07 07-Digital-Dropout "Digital Dropout" "Digital Dropout" "Factory preset Digital Dropout, Tune automated from 10 to 80 % of the dial. $L." &
f 08 08-Station-Hopper "Station Hopper" "Station Hopper" "Factory preset Station Hopper, no automation: its Seek scan changes the station every two bars. $L, twice." &
wait
f 09 09-Pocket-Transistor "Pocket Transistor" "Pocket Transistor" "Factory preset Pocket Transistor, tuned to a station throughout. $L." &
f 10 10-Slow-Search "Slow Search" "Slow Search" "Factory preset Slow Search, no automation: its Sweep scan crosses the band once in eight bars. $L, twice." &
wait
cat $W/w??/$s.tsv > $W/$s.tsv; manifest $s; python3 -c "import json;print(len(json.load(open('website/demos/tunoize/manifest.json'))),'in the manifest')"
