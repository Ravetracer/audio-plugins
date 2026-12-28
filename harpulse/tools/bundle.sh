#!/bin/sh
# Builds the plugin and lays it out as CLAP and VST3; one library is both. Runs
# inside the devbox:
#
#   ./devbox.sh tools/bundle.sh            # build/Harpulse.{clap,vst3}
#   ./devbox.sh tools/bundle.sh --windows  # build/windows/Harpulse.{clap,vst3}
#   ./devbox.sh tools/bundle.sh --gl       # build/gl/..., for Xvfb
#   ./devbox.sh tools/bundle.sh --windows --gl    # build/windows-gl/..., for wine
#
# Each has a target folder of its own, so that they neither undo each other's
# work nor wait for each other.
set -e
cd "$(dirname "$0")/.."
out=build triple="" dir=target lib=libharpulse.so arch=x86_64-linux ext=so features=""
strip=strip cargo=cargo
for a in "$@"; do
   case "$a" in
      --windows)
         out=build/windows dir=target/windows lib=harpulse.dll arch=x86_64-win ext=vst3
         triple=x86_64-pc-windows-gnu strip=x86_64-w64-mingw32-strip
         # Why another: devbox/Dockerfile.
         cargo="cargo +$WINDOWS_RUST" ;;
      --gl) features="--no-default-features --features clap,vst3,backend-gl" ;;
      *) echo "unknown option $a" >&2; exit 2 ;;
   esac
done
target="${triple:+--target $triple}"
$cargo build --release -q -p selftest $target --target-dir "$dir"
if [ -n "$features" ]; then
   out="$([ -n "$triple" ] && echo build/windows-gl || echo build/gl)"
   dir="${dir}/gl"
fi
$cargo build --release -q -p harpulse $target $features --target-dir "$dir"
mkdir -p "$out/Harpulse.vst3/Contents/$arch"
"$strip" --strip-debug -o "$out/Harpulse.clap" "$dir/${triple:+$triple/}release/$lib"
cp "$out/Harpulse.clap" "$out/Harpulse.vst3/Contents/$arch/Harpulse.$ext"
echo "$out/Harpulse.clap"
echo "$out/Harpulse.vst3"
