#!/bin/bash
# Builds dump_effects_a against build-reference/ and writes the fixtures of
# engine/tests/effects_a.rs. Run inside the devbox from build-ws/fxa (or the
# engine's workspace root).
set -euo pipefail
ws="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ref="$(cd "${ws}/../.." && pwd)"
[ -d "${ref}/build-reference" ] || ref="$(cd "${ws}" && pwd)"
src="${ref}/_dev_/zynaddsubfx"
out="${ref}/build-reference"
zsrc="${src}/src"
g++ -std=c++17 -O2 -o "${ws}/dump_effects_a" "${ws}/tools/reference/dump_effects_a.cpp" \
   -I"$zsrc" -I"${out}/src" -I"${src}/rtosc/include" -I"${src}" \
   -Wl,--start-group \
   "${out}/src/libzynaddsubfx_core.a" "${out}/src/Nio/libzynaddsubfx_nio.a" \
   "${out}/src/libzynaddsubfx_gui_bridge.a" \
   "${out}/rtosc/librtosc-cpp.a" "${out}/rtosc/librtosc.a" \
   -Wl,--end-group \
   -llo -lfftw3f -lmxml -lz -lpthread -ldl
fx="${ws}/engine/tests/fixtures/effects_a"
"${ws}/dump_effects_a" "${fx}/cases.txt" "${fx}"
echo "fixtures in ${fx}"
