#!/usr/bin/env bash
# Automation manager behaviour against Zyn: learned bindings driven by
# slot writes, CCs and NRPNs.
here="$(cd "$(dirname "$0")/../.." && pwd)"
x="$here/_dev_/zynaddsubfx/instruments/banks/Pads/0003-Analog Pad 1.xiz"
c="$here/tools/compare/osc-compare.sh"
N="--note 60,100,0,2.5 --seconds 3.5"
L="--osc 0.0,/automate/learn-binding-new-slot,s"
run() { local name="$1"; shift; printf '%-14s ' "$name"; "$c" "$x" "$name" $N "$@" 2>&1 | tail -1; }
run slot-int    $L,/part0/Pvolume --osc 0.5,/automate/slot0/value,f,0.3 --osc 1.2,/automate/slot0/value,f,0.9
run slot-float  $L,/part0/Volume --osc 0.5,/automate/slot0/value,f,0.2
run slot-log    $L,/part0/kit0/adpars/GlobalPar/GlobalFilter/basefreq --osc 0.5,/automate/slot0/value,f,0.25 --osc 1.5,/automate/slot0/value,f,0.8
run slot-toggle $L,/part0/kit0/adpars/GlobalPar/PStereo --osc 0.5,/automate/slot0/value,f,0.2 --osc 1.5,/automate/slot0/value,f,0.7
run gain-offset $L,/part0/Pvolume --osc 0.1,/automate/slot0/param0/mapping/gain,f,50 --osc 0.2,/automate/slot0/param0/mapping/offset,f,-20 --osc 0.5,/automate/slot0/value,f,0.9
run same-slot   $L,/part0/Pvolume --osc 0.1,/automate/learn-binding-same-slot,s,/part0/Ppanning --osc 0.5,/automate/slot0/value,f,0.1
run cc-learn    $L,/part0/Pvolume --midi 0.4,176,74,20 --midi 1.0,176,74,110 --midi 1.6,176,74,60
run cc-direct   $L,/part0/Ppanning --osc 0.1,/automate/slot0/midi-cc,i,7 --midi 0.6,176,7,0 --midi 1.2,176,7,127
run nrpn-learn  $L,/part0/Ppanning --midi 0.4,176,99,1 --midi 0.41,176,98,2 --midi 0.42,176,6,100 --midi 0.43,176,38,5 --midi 1.0,176,99,1 --midi 1.01,176,98,2 --midi 1.02,176,6,10 --midi 1.03,176,38,0
run two-learn   $L,/part0/Pvolume --osc 0.0,/automate/learn-binding-new-slot,s,/part0/Ppanning --midi 0.4,176,20,10 --midi 0.6,176,21,127 --midi 1.0,176,20,120
run clear       $L,/part0/Pvolume --osc 0.3,/automate/slot0/value,f,0.2 --osc 0.6,/automate/clear,- --osc 1.0,/automate/slot0/value,f,1.0
run slot-clear  $L,/part0/Pvolume --osc 0.3,/automate/slot0/clear,- --midi 0.6,176,74,100
run path-write  $L,/part0/Pvolume --osc 0.3,/automate/slot0/param0/path,s,/part0/Ppanning --osc 0.6,/automate/slot0/value,f,0.0
run sysefx      --osc 0.0,/sysefx0/efftype,S,Echo $L,/sysefx0/Echo/Pvolume --osc 0.0,/Psysefxvol0/part0,i,100 --osc 0.5,/automate/slot0/value,f,0.2 --osc 1.5,/automate/slot0/value,f,1.0
