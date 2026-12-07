#!/usr/bin/env bash
#
# Builds the original C++ ZynAddSubFX from _dev_/zynaddsubfx, headless, as the
# reference the Rust port is compared against. Run inside the devbox:
#
#   ./devbox.sh tools/build-reference.sh
#
# Output: build-reference/ (gitignored through */build*/). No GUI, no audio
# backends, no plugins: only the engine libraries and Zyn's own tests.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
src="${here}/_dev_/zynaddsubfx"
out="${here}/build-reference"

if [ ! -f "${src}/rtosc/CMakeLists.txt" ]; then
   echo "missing ${src} with its rtosc submodule; see docs/PLAN.md" >&2
   exit 1
fi

cmake -S "$src" -B "$out" -G Ninja \
   -DCMAKE_BUILD_TYPE=Release \
   -DGuiModule=off \
   -DPluginEnable=OFF \
   -DAlsaEnable=OFF -DJackEnable=OFF -DOssEnable=OFF -DPaEnable=OFF \
   -DSndioEnable=OFF -DLashEnable=OFF -DDssiEnable=OFF \
   -DWerror=OFF \
   -DCompileTests=ON
ninja -C "$out"

# The reference renderer, linked against the engine just built.
zsrc="${src}/src"
g++ -std=c++17 -O2 -o "${out}/zynrender" "${here}/tools/reference/zynrender.cpp" \
   -I"$zsrc" -I"${out}/src" -I"${src}/rtosc/include" -I"${src}" \
   -Wl,--start-group \
   "${out}/src/libzynaddsubfx_core.a" "${out}/src/Nio/libzynaddsubfx_nio.a" \
   "${out}/src/libzynaddsubfx_gui_bridge.a" \
   "${out}/rtosc/librtosc-cpp.a" "${out}/rtosc/librtosc.a" \
   -Wl,--end-group \
   -llo -lfftw3f -lmxml -lz -lpthread -ldl
echo "built ${out}/zynrender"
