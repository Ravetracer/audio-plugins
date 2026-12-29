#!/bin/bash
# Makes the Audio Unit from a finished CLAP bundle, universal and signed ad hoc:
#
#   au/build.sh <Harpulse.clap> <folder for Harpulse.component> <version>
#
# On a Mac only; tools/release.sh macos calls it.
set -euo pipefail
clap="$(cd "$1" && pwd)" out="$(cd "$2" && pwd)" version="$3"
cd "$(dirname "$0")/.."
here="$PWD"
au/fetch.sh
prefix="-ffile-prefix-map=${here}=harpulse"
cmake -S au -B build/au -DCMAKE_BUILD_TYPE=Release "-DCMAKE_OSX_ARCHITECTURES=arm64;x86_64" \
   -DCMAKE_OSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-10.15}" \
   "-DCMAKE_CXX_FLAGS=$prefix" "-DCMAKE_OBJCXX_FLAGS=$prefix" \
   -DHARPULSE_CLAP="$clap" -DHARPULSE_VERSION="$version" -DHARPULSE_SDKS="${here}/build/au-sdk"
cmake --build build/au -j 4
built=$(find build/au -type d -name Harpulse.component)
[ "$(printf '%s\n' "$built" | grep -c .)" = 1 ] || { echo "Audio Units built: ${built:-none}" >&2; exit 1; }
au="$out/Harpulse.component"
ditto "$built" "$au"
strip -x "$au/Contents/MacOS/Harpulse"
lipo "$au/Contents/MacOS/Harpulse" -verify_arch arm64 x86_64
[ -d "$au/Contents/PlugIns/Harpulse.clap" ] || { echo "no CLAP in the Audio Unit" >&2; exit 1; }
plutil -lint "$au/Contents/Info.plist"
codesign --force --sign - "$au"
codesign --verify --deep --strict "$au"
