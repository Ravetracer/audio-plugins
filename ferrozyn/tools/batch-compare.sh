#!/bin/sh
# Render a list of .xiz files through zynrender and ferrozyn-render and
# compare each pair. Usage: batch-compare.sh list.txt outdir [render args]
# Runs inside the devbox.
set -e
list=$1; out=$2; shift 2
mkdir -p "$out"
: > "$out/summary.txt"
while IFS= read -r f; do
   [ -n "$f" ] || continue
   n=$(basename "$f" .xiz)
   build-reference/zynrender "$out/$n.ref.wav" --xiz "$f" "$@" >/dev/null 2>&1 || { echo "REF-FAIL $f" >> "$out/summary.txt"; continue; }
   target/release/ferrozyn-render "$out/$n.port.wav" --xiz "$f" "$@" >/dev/null 2>"$out/$n.err" || { echo "PORT-FAIL $f" >> "$out/summary.txt"; continue; }
   r=$(python3 tools/compare-wav.py "$out/$n.ref.wav" "$out/$n.port.wav" | sed -n 's/.*(\(.*\) dB rel).*/\1/p')
   echo "$r $f" >> "$out/summary.txt"
done < "$list"
