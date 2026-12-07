#!/usr/bin/env bash
# Builds dump_pad against the reference engine, the way
# tools/build-reference.sh links zynrender. Run inside the devbox from
# the workspace root (build-ws/pad).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
root="$(cd "${here}/../.." && pwd)"
[ -d "${root}/build-reference" ] || root="${here}"
src="${root}/_dev_/zynaddsubfx"
out="${root}/build-reference"
zsrc="${src}/src"
g++ -std=c++17 -O2 -o "${here}/dump_pad" "${here}/tools/reference/dump_pad.cpp" \
   -I"$zsrc" -I"${out}/src" -I"${src}/rtosc/include" -I"${src}" \
   -Wl,--start-group \
   "${out}/src/libzynaddsubfx_core.a" "${out}/src/Nio/libzynaddsubfx_nio.a" \
   "${out}/src/libzynaddsubfx_gui_bridge.a" \
   "${out}/rtosc/librtosc-cpp.a" "${out}/rtosc/librtosc.a" \
   -Wl,--end-group \
   -llo -lfftw3f -lmxml -lz -lpthread -ldl
