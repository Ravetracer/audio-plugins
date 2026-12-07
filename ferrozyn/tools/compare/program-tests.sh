#!/usr/bin/env bash
# Program change (MiddleWare setprogram + the master's load-part) against Zyn.
here="$(cd "$(dirname "$0")/../.." && pwd)"
B="$here/_dev_/zynaddsubfx/instruments/banks"
x="$B/Pads/0003-Analog Pad 1.xiz"
c="$here/tools/compare/osc-compare.sh"
N=(--note 60,100,0,2.0 --note 64,100,1.5,3.0 --seconds 3.5)
run() { local name="$1"; shift; printf '%-12s ' "$name"; "$c" "$x" "$name" "${N[@]}" "$@" 2>&1 | tail -1; }
run to-ad    --program "1.0,0,$B/Bass/0001-Bass 1.xiz,Bass 1"
run to-pad   --program "1.0,0,$B/Pads/0033-Synth Pad 1.xiz,Synth Pad 1"
run to-sub   --program "1.0,0,$B/Arpeggios/0006-Arpeggio6.xiz,Arpeggio6"
run empty    --program "1.0,0,,"
run traits   --osc 0.1,/part0/Pvolume,i,70 --osc 0.1,/part0/Ppanning,i,20 --osc 0.1,/part0/Pkeyshift,i,52 --osc 0.1,/part0/Ppolymode,F --program "1.0,0,$B/Bass/0001-Bass 1.xiz,Bass"
run ctl      --midi 0.2,176,7,60 --midi 0.3,224,0,90 --program "1.0,0,$B/Bass/0001-Bass 1.xiz,Bass"
run part1    --osc 0.0,/part1/Penabled,T --osc 0.0,/part1/Prcvchn,i,0 --program "0.5,1,$B/Pads/0033-Synth Pad 1.xiz,P" --program "1.0,1,$B/Bass/0001-Bass 1.xiz,B"
run twice    --program "0.5,0,$B/Pads/0033-Synth Pad 1.xiz,P" --program "1.2,0,$B/Pads/0034-Synth Pad 2.xiz,Q"
