#!/bin/sh
# Builds tools/reference/dump_bank.cpp against the reference build. Devbox.
set -e
here="$(cd "$(dirname "$0")/../.." && pwd)"
src="${here}/_dev_/zynaddsubfx"
out="${here}/build-reference"
zsrc="${src}/src"
g++ -std=c++17 -O2 -o "${out}/dump_bank" "${here}/tools/reference/dump_bank.cpp" \
   -I"$zsrc" -I"${out}/src" -I"${src}/rtosc/include" -I"${src}" \
   -Wl,--start-group \
   "${out}/src/libzynaddsubfx_core.a" "${out}/src/Nio/libzynaddsubfx_nio.a" \
   "${out}/src/libzynaddsubfx_gui_bridge.a" \
   "${out}/rtosc/librtosc-cpp.a" "${out}/rtosc/librtosc.a" \
   -Wl,--end-group \
   -llo -lfftw3f -lmxml -lz -lpthread -ldl
echo "built ${out}/dump_bank"
