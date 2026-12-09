#!/bin/sh
# The plugin self-test: builds the .clap, plays projects through it like a
# host (ferrozyn-selftest) and requires the output to be identical, sample
# for sample, to the engine rendering the same project and events directly
# (ferrozyn-render --plugin-load). Runs inside the devbox:
#
#   ./devbox.sh tools/plugin-selftest.sh [project.xmz ...]
set -e
cd "$(dirname "$0")/.."
cargo build --release -q -p ferrozyn-render -p ferrozyn-selftest
tools/bundle.sh > /dev/null
mkdir -p build-plugin/selftest

# The default projects are five of Zyn's examples, saved once by Zyn 3.0.7
# itself: the older files they come from are converted on load in a way a
# save does not keep, in Zyn as here, so only a 3.x file round-trips exactly.
if [ $# -eq 0 ]; then
   set -- tools/selftest/projects/*.xmz
fi

# Notes on channel 1, and the controllers that go through Part::SetController.
events="--note 48,100,0.1,1.6 --note 64,80,0.35,2.2 --note 67,110,0.9,1.0
        --midi 0.5,0xB0,64,127 --midi 0.7,0xE0,0,90 --midi 1.1,0xB0,1,100
        --midi 1.4,0xE0,0,64 --midi 1.8,0xB0,64,0 --midi 2.0,0xB0,7,90
        --midi 2.4,0xA0,64,30 --note 72,90,2.5,3.0 --midi 2.7,0xB0,10,20"
status=0
# The audio thread allocates from its pool only, and gives all of it back.
pool_ok() {
   tail_line=$(grep "^ferrozyn pool:" "$1" | tail -1)
   echo "$tail_line" | grep -q ", 0 in use, [1-9][0-9]* audio-thread allocations, 0 from the system$"
}
for p in "$@"; do
   for block in 333 32 1024; do
      n=$(basename "$p" .xmz | tr ' ' _)-$block
      out=build-plugin/selftest/$n
      if ! FERROZYN_POOL_STATS=1 target/release/ferrozyn-selftest build-plugin/Ferrozyn.clap "$p" \
            "$out.plugin.wav" --host $block --seconds 3.5 $events > "$out.log" 2>&1; then
         echo "FAIL $n (selftest)"; cat "$out.log"; status=1; continue
      fi
      if ! pool_ok "$out.log"; then
         echo "FAIL $n (audio-thread allocation)"; grep pool "$out.log"; status=1; continue
      fi
      target/release/ferrozyn-render "$out.engine.wav" --xmz "$p" --plugin-load --rate 48000 \
         --buffer 32 --oscil 1024 --host $block --seconds 3.5 $events > /dev/null
      if cmp -s "$out.plugin.wav" "$out.engine.wav"; then
         echo "ok   $n"
      else
         echo "FAIL $n (plugin and engine differ)"; status=1
      fi
   done
done
# The pool grows from the loader thread when it runs low: a first chunk of
# 1 MB is below the refill mark at once.
if FERROZYN_POOL_STATS=1 FERROZYN_POOL_FIRST=1048576 target/release/ferrozyn-selftest \
      build-plugin/Ferrozyn.clap tools/selftest/projects/photons.xmz build-plugin/selftest/pool.wav \
      --seconds 2 $events > build-plugin/selftest/pool.log 2>&1 \
      && pool_ok build-plugin/selftest/pool.log \
      && grep -q "in [2-9] chunks" build-plugin/selftest/pool.log; then
   echo "ok   pool"
else
   echo "FAIL pool"; cat build-plugin/selftest/pool.log; status=1
fi
# A MIDI controller bound to an automation slot moves the slot parameter.
if target/release/ferrozyn-selftest build-plugin/Ferrozyn.clap \
      --slots tools/selftest/projects/Supersaw.xmz > build-plugin/selftest/slots.log 2>&1; then
   echo "ok   slots"
else
   echo "FAIL slots"; cat build-plugin/selftest/slots.log; status=1
fi
# Bank select and program change, through Zyn's instrument banks, found by
# a Zyn configuration in a scratch home (skipped without _dev_).
banks="$PWD/_dev_/zynaddsubfx/instruments/banks/"
if [ -d "$banks" ]; then
   home="$PWD/build-plugin/selftest/home"
   mkdir -p "$home/data"
   cat > "$home/.zynaddsubfxXML.cfg" <<CFG
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE ZynAddSubFX-data>
<ZynAddSubFX-data version-major="3" version-minor="0" version-revision="7" ZynAddSubFX-author="Nasca Octavian Paul">
<CONFIGURATION>
<string name="bank_current">${banks}Pads/</string>
<BANKROOT id="0">
<string name="bank_root">$banks</string>
</BANKROOT>
</CONFIGURATION>
</ZynAddSubFX-data>
CFG
   cargo build --release -q -p ferrozyn-engine --example dump_bank
   bass=$(target/release/examples/dump_bank "$banks" | sed -n 's/^bank \([0-9]*\) Bass .*/\1/p')
   if HOME="$home" XDG_DATA_HOME="$home/data" FERROZYN_POOL_STATS=1 target/release/ferrozyn-selftest \
         build-plugin/Ferrozyn.clap --programs "$bass" 0 "Bass 1" > build-plugin/selftest/programs.log 2>&1 \
         && pool_ok build-plugin/selftest/programs.log; then
      echo "ok   programs (bank $bass)"
   else
      echo "FAIL programs"; cat build-plugin/selftest/programs.log; status=1
   fi
fi
# The editor, with a project playing: open it on a private Xvfb, walk the
# screens (part settings, browser, mixer, kits, effects, ADD's tabs, the
# oscilloscope with a key held, the filter view, SUB and PAD switched),
# and require a clean exit, a clean audio-thread pool and a picture that is
# not blank. The GL build, since wgpu presents nothing to Xvfb; the
# default bundle is rebuilt afterwards. Skipped without Xvfb and xdotool.
if command -v Xvfb > /dev/null && command -v xdotool > /dev/null; then
   shot=build-plugin/selftest/editor.png
   if FERROZYN_POOL_STATS=1 SHOT_SECONDS=20 FERROZYN_FEATURES=clap,vst3,backend-gl \
         tools/editor-shot.sh $shot tools/selftest/projects/photons.xmz -- \
         click:60,77 click:60,209 click:60,236 click:60,263 click:60,422 \
         click:72,448 click:325,78 click:270,79 click:937,79 \
         press:300,640 "sleep 1" "mouseup 1" click:362,581 click:300,378 \
         click:24,543 click:72,543 click:24,575 click:72,575 click:72,448 \
         > build-plugin/selftest/editor.log 2>&1 \
         && ! grep -q panicked build-plugin/selftest/editor.log \
         && pool_ok build-plugin/selftest/editor.log \
         && [ "$(convert $shot -format '%[fx:standard_deviation > 0.05]' info:)" = 1 ]; then
      echo "ok   editor"
   else
      echo "FAIL editor"; cat build-plugin/selftest/editor.log; status=1
   fi
   tools/bundle.sh > /dev/null
fi
exit $status
