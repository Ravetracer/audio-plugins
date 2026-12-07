#!/usr/bin/env bash
# osc-compare.sh <xiz> <name> [renderer args...]: renders the same notes and
# --osc writes through zynrender and ferrozyn-render, compares the two.
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
xiz="$1"; name="$2"; shift 2
out="$here/build-port/osc"; mkdir -p "$out"
rm -f "$out/$name-zyn.wav" "$out/$name-rs.wav"
"$here/build-reference/zynrender" "$out/$name-zyn.wav" --xiz "$xiz" "$@"
"$here/target/release/ferrozyn-render" "$out/$name-rs.wav" --xiz "$xiz" "$@"
python3 "$here/tools/compare-wav.py" "$out/$name-zyn.wav" "$out/$name-rs.wav" 1e-6
