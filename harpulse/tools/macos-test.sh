#!/bin/bash
# Tests a finished macOS archive on the Mac this runs on, with the self-test that
# tools/release.sh macos left in build/ship/macos/:
#
#   tools/macos-test.sh ../dist/Harpulse-<version>-macOS.zip
#
# GitHub builds on an Intel Mac, where the Apple Silicon half cannot run; this is
# how that half is tested.
set -euo pipefail
cd "$(dirname "$0")/.."
export SELFTEST_VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
work=build/unpacked
mkdir -p "$work"
ditto -x -k "$1" "$work"
dir=$(ls -d "$work"/Harpulse-*-macOS)
chmod +x build/ship/macos/selftest
uname -m
file "$dir/Harpulse.clap/Contents/MacOS/Harpulse"
for f in clap vst3 component; do codesign --verify --deep --strict "$dir/Harpulse.$f"; done
test=build/ship/macos/selftest
"$test" "$dir/Harpulse.clap/Contents/MacOS/Harpulse"
"$test" "$dir/Harpulse.clap/Contents/MacOS/Harpulse" --presets
"$test" "$dir/Harpulse.vst3/Contents/MacOS/Harpulse" --vst3
tools/macos-au.sh "$dir"
tools/macos-editor.sh "$dir"
