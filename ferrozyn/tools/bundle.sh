#!/bin/sh
# Builds the plugin and lays out its bundles. One binary serves both formats.
# Runs inside the devbox:
#
#   ./devbox.sh tools/bundle.sh            # build-plugin/Ferrozyn.{clap,vst3}
#   ./devbox.sh tools/bundle.sh --windows  # build-plugin/windows/Ferrozyn.{clap,vst3}
#
# FERROZYN_FEATURES replaces the default features (e.g. "clap,vst3,backend-gl"
# for the OpenGL editor).
set -e
feat=""
[ -n "${FERROZYN_FEATURES:-}" ] && feat="--no-default-features --features $FERROZYN_FEATURES"
cd "$(dirname "$0")/.."
if [ "$1" = "--windows" ]; then
   target=x86_64-pc-windows-gnu
   cargo build --release -q -p ferrozyn $feat --target $target
   lib=target/$target/release/ferrozyn.dll
   out=build-plugin/windows
   arch=x86_64-win
   ext=vst3
else
   cargo build --release -q -p ferrozyn $feat
   lib=target/release/libferrozyn.so
   out=build-plugin
   arch=x86_64-linux
   ext=so
fi
mkdir -p "$out/Ferrozyn.vst3/Contents/$arch"
cp "$lib" "$out/Ferrozyn.clap"
cp "$lib" "$out/Ferrozyn.vst3/Contents/$arch/Ferrozyn.$ext"
echo "$out/Ferrozyn.clap"
echo "$out/Ferrozyn.vst3"
