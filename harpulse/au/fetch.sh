#!/bin/bash
# Fetches what the Audio Unit is built with into build/au-sdk/, at fixed versions:
# the CLAP headers (MIT), free-audio's clap-wrapper (MIT) with our patch, and Apple's
# AudioUnitSDK (Apache 2.0). Does nothing if they are there.
set -euo pipefail
cd "$(dirname "$0")/.."
patch="$PWD/au/clap-wrapper-midi-out-offsets.patch"
mkdir -p build/au-sdk
cd build/au-sdk
[ ! -e fetched ] || exit 0
get() { [ -d "$3" ] || git clone -q -c advice.detachedHead=false --depth 1 --branch "$2" "https://github.com/$1.git" "$3"; }
get free-audio/clap 1.2.10 clap
get apple/AudioUnitSDK AudioUnitSDK-1.1.0 AudioUnitSDK
get free-audio/clap-wrapper v0.18.0 clap-wrapper
git -C clap-wrapper apply "$patch"
touch fetched
