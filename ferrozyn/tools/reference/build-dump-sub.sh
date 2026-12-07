#!/usr/bin/env bash
# Builds dump_sub against build-reference/ and writes the SUBnote fixtures.
# Run inside the devbox from build-ws/sub or the engine's workspace root.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
root="$(cd "${here}/../.." && pwd)"
[ -d "${root}/build-reference" ] || root="${here}"
src="${root}/_dev_/zynaddsubfx"
out="${root}/build-reference"
zsrc="${src}/src"
g++ -std=c++17 -O2 -o "${here}/dump_sub" "${here}/tools/reference/dump_sub.cpp" \
   -I"$zsrc" -I"${out}/src" -I"${src}/rtosc/include" -I"${src}" \
   -Wl,--start-group \
   "${out}/src/libzynaddsubfx_core.a" "${out}/src/Nio/libzynaddsubfx_nio.a" \
   "${out}/src/libzynaddsubfx_gui_bridge.a" \
   "${out}/rtosc/librtosc-cpp.a" "${out}/rtosc/librtosc.a" \
   -Wl,--end-group \
   -llo -lfftw3f -lmxml -lz -lpthread -ldl
fix="${here}/engine/tests/fixtures/sub_note"
"${here}/dump_sub" "${fix}/cases.txt" "${src}/instruments/banks" "$fix"
echo "wrote ${fix}"
