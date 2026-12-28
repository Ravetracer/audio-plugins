#!/bin/sh
# Tests the Windows build under wine, as install.sh does the Linux one: the CLAP
# through its host, every preset, and the VST3 against the CLAP. Runs inside the
# devbox, after tools/bundle.sh --windows:
#
#   ./devbox.sh tools/windows-test.sh [folder with the bundles]
#
# wine's folder is on the container's own home and gone with it.
set -e
cd "$(dirname "$0")/.."
dir="${1:-build/windows}"
. tools/wine.sh
test=target/windows/x86_64-pc-windows-gnu/release/selftest.exe
wine "$test" "$dir/Harpulse.clap"
wine "$test" "$dir/Harpulse.clap" --presets
wine "$test" "$dir/Harpulse.vst3/Contents/x86_64-win/Harpulse.vst3" --vst3
