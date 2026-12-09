#!/bin/sh
# The Windows self-test: cross-builds the plugin, ferrozyn-selftest.exe and
# ferrozyn-render.exe and runs them under wine (the devbox's prefix lives on
# its tmpfs home, so nothing reaches a real one). Like plugin-selftest.sh:
# the .clap played through a host and the engine rendering the same project
# must agree sample for sample, the audio thread must allocate from its pool
# only, and the slots must follow MIDI. The Windows render is also compared
# with the Linux one; they differ by rounding (mingw's libm is not glibc's).
# Runs inside the devbox:
#
#   ./devbox.sh tools/windows-selftest.sh
set -e
cd "$(dirname "$0")/.."
cargo build --release -q -p ferrozyn-render
cargo build --release -q -p ferrozyn-selftest -p ferrozyn-render --target x86_64-pc-windows-gnu
tools/bundle.sh --windows > /dev/null
W=target/x86_64-pc-windows-gnu/release
mkdir -p build-plugin/winetest
export WINEDEBUG=-all
wine() { /usr/lib/wine/wine64 "$@"; }
wineboot() { /usr/lib/wine/wine64 wineboot "$@"; }
wineboot -i > /dev/null 2>&1 || true
events="--note 48,100,0.1,1.6 --note 64,80,0.35,2.2 --note 67,110,0.9,1.0
        --midi 0.5,0xB0,64,127 --midi 0.7,0xE0,0,90 --midi 1.1,0xB0,1,100
        --midi 1.4,0xE0,0,64 --midi 1.8,0xB0,64,0 --midi 2.0,0xB0,7,90
        --midi 2.4,0xA0,64,30 --note 72,90,2.5,3.0 --midi 2.7,0xB0,10,20"
status=0
for p in tools/selftest/projects/*.xmz; do
   n=$(basename "$p" .xmz | tr ' ' _)
   out=build-plugin/winetest/$n
   if ! FERROZYN_POOL_STATS=1 wine $W/ferrozyn-selftest.exe build-plugin/windows/Ferrozyn.clap "$p" "$out.plugin.wav" \
         --host 333 --seconds 3.5 $events > "$out.log" 2>&1; then
      echo "FAIL $n (selftest)"; tail -5 "$out.log"; status=1; continue
   fi
   if ! grep "^ferrozyn pool:" "$out.log" | tail -1 | grep -q ", 0 in use, [1-9][0-9]* audio-thread allocations, 0 from the system$"; then
      echo "FAIL $n (audio-thread allocation)"; grep pool "$out.log"; status=1; continue
   fi
   wine $W/ferrozyn-render.exe "$out.engine.wav" --xmz "$p" --plugin-load --rate 48000 \
      --buffer 32 --oscil 1024 --host 333 --seconds 3.5 $events > /dev/null 2>&1
   if cmp -s "$out.plugin.wav" "$out.engine.wav"; then echo "ok   $n"; else echo "FAIL $n (differ)"; status=1; fi
   # and against the Linux engine render of the same project
   target/release/ferrozyn-render "$out.linux.wav" --xmz "$p" --plugin-load --rate 48000 \
      --buffer 32 --oscil 1024 --host 333 --seconds 3.5 $events > /dev/null 2>&1
   python3 tools/compare-wav.py "$out.engine.wav" "$out.linux.wav" 1e-9 | sed -n 's/.*(\(.*dB rel\)).*/     vs Linux: \1/p'
done
if wine $W/ferrozyn-selftest.exe build-plugin/windows/Ferrozyn.clap --slots tools/selftest/projects/Supersaw.xmz > build-plugin/winetest/slots.log 2>&1; then
   echo "ok   slots"; else echo "FAIL slots"; tail -5 build-plugin/winetest/slots.log; status=1; fi
exit $status
