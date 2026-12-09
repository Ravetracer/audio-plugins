#!/usr/bin/env bash
#
# Builds Zyn-Fusion's original UI (zest, from _dev_/mruby-zest-build) so its
# screens can be captured as the visual reference for Ferrozyn's editor (see
# tools/zest-screenshots.sh). Run on the host: it initialises the submodules
# with git, then builds inside the container (devbox.sh). Idempotent; the
# result is packed into build-ws/zest-ref/dist (zest, libzest.so, qml/, font/,
# schema/).
#
#   tools/build-zest.sh            build if needed
#   tools/build-zest.sh --force    rebuild
#
# Builds unpatched with gcc 13. Demo mode is off (BUILD_MODE unset), so the
# UI has no demo timer.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
src="${here}/_dev_/mruby-zest-build"
dist="${here}/build-ws/zest-ref/dist"

[ -d "$src" ] || { echo "missing $src (git clone mruby-zest-build there)" >&2; exit 1; }

if [ "${1:-}" = "--force" ] || [ ! -x "${src}/zest" ] || [ ! -f "${src}/libzest.so" ]; then
   git -C "$src" submodule update --init --recursive
   # `make linux` regenerates fcache.rb, builds nanovg, osc-bridge, mruby with
   # the zest gems, then libzest.so and the zest launcher.
   (cd "$src" && "${here}/devbox.sh" make linux)
fi

# `make pack` copies the runtime files into package/; mirror that into dist.
(cd "$src" && "${here}/devbox.sh" make pack >/dev/null)
mkdir -p "$dist"
cp -a "${src}/package/." "$dist/"
echo "zest ready in ${dist}"
