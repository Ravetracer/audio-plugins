#!/usr/bin/env bash
# Builds dump_master_xml against build-reference/ and writes the master_xml
# fixtures. Run inside the devbox from the workspace root (engine/ beside it).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
root="$(cd "${here}/../.." && pwd)"
[ -d "${root}/_dev_" ] || root="${here}"
src="${root}/_dev_/zynaddsubfx"
out="${root}/build-reference"
zsrc="${src}/src"
g++ -std=c++17 -O2 -o "${here}/dump_master_xml" "${here}/tools/reference/dump_master_xml.cpp" \
   -I"$zsrc" -I"${out}/src" -I"${src}/rtosc/include" -I"${src}" \
   -Wl,--start-group \
   "${out}/src/libzynaddsubfx_core.a" "${out}/src/Nio/libzynaddsubfx_nio.a" \
   "${out}/src/libzynaddsubfx_gui_bridge.a" \
   "${out}/rtosc/librtosc-cpp.a" "${out}/rtosc/librtosc.a" \
   -Wl,--end-group \
   -llo -lfftw3f -lmxml -lz -lpthread -ldl
fix="${here}/engine/tests/fixtures/master_xml"
mkdir -p "$fix"
ex="${src}/instruments/examples"
"${here}/dump_master_xml" "$fix" "${src}/src/Tests/guitar-adnote.xmz" \
   "${ex}/Split_keyboard.xmz" "${ex}/photons.xmz" "${ex}/Legatto 1.xmz" \
   "${ex}/Arpeggio Flange 2.xmz" "${ex}/bent_synth.xmz" > /dev/null
echo "wrote ${fix}"
