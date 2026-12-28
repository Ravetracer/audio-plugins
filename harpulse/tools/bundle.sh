#!/bin/sh
# Builds the plugin into build/Harpulse.clap. Runs inside the devbox:
#
#   ./devbox.sh tools/bundle.sh          # what gets installed
#   ./devbox.sh tools/bundle.sh --gl     # build/gl/Harpulse.clap, for Xvfb
#
# The GL build has a target folder of its own, so that the two do not undo
# each other's work.
set -e
cd "$(dirname "$0")/.."
cargo build --release -q -p selftest
if [ "$1" = "--gl" ]; then
   cargo build --release -q -p harpulse --no-default-features --features clap,backend-gl --target-dir target/gl
   lib=target/gl/release/libharpulse.so
   out=build/gl
else
   cargo build --release -q -p harpulse
   lib=target/release/libharpulse.so
   out=build
fi
mkdir -p "$out"
strip --strip-debug -o "$out/Harpulse.clap" "$lib"
echo "$out/Harpulse.clap"
