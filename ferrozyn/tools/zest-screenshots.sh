#!/usr/bin/env bash
#
# Captures reference screenshots of Zyn-Fusion's original UI (zest), connected
# to the original ZynAddSubFX engine, as the visual reference for Ferrozyn's
# editor. Everything runs headless inside the build container on a private
# Xvfb; nothing touches the host display.
#
#   tools/build-zest.sh            once, builds zest into build-ws/zest-ref/dist
#   tools/zest-screenshots.sh      -> build-ws/zest-ref/*.png
#
# Needs build-reference/src/zynaddsubfx (tools/build-reference.sh).
# Views are switched by tools/zest-screenshots.rb, which zest runs through its
# own --script hook; the PNGs are zest's framebuffer (1181x659).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [ "${1:-}" != "--inside" ]; then
   exec "${here}/devbox.sh" bash "${here}/tools/zest-screenshots.sh" --inside
fi

out="${here}/build-ws/zest-ref"
dist="${out}/dist"
logs="${out}/logs"
zyn="${here}/build-reference/src/zynaddsubfx"
banks="${here}/_dev_/zynaddsubfx/instruments/banks"
project="${here}/_dev_/zynaddsubfx/instruments/examples/photons.xmz"
instrument="${banks}/Collection/0031-Multi Synth.xiz"
port=18737
display=:91

[ -x "${dist}/zest" ] || { echo "zest not built: run tools/build-zest.sh" >&2; exit 1; }
[ -x "$zyn" ]         || { echo "missing $zyn: run tools/build-reference.sh" >&2; exit 1; }

mkdir -p "$logs"
flag="${logs}/note-on.flag"
rm -f "$flag"

pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT

# The container's home is a throwaway tmpfs; zyn looks for banks in ~/banks.
ln -sfn "$banks" "${HOME}/banks"

Xvfb "$display" -screen 0 1400x800x24 -nolisten tcp >"${logs}/xvfb.log" 2>&1 &
pids+=($!)

# The schema zest reads must describe this engine, so dump it from the engine.
# zyn keeps running after the dump; the timeout ends it.
timeout 15 "$zyn" -U -O null -I null -P $((port + 1)) \
   -D "${dist}/schema/test.json" >"${logs}/schema-dump.log" 2>&1 || true
[ -s "${dist}/schema/test.json" ] || { echo "schema dump failed" >&2; exit 1; }

"$zyn" -U -O null -I null -P "$port" -l "$project" -L "$instrument" \
   >"${logs}/zynaddsubfx.log" 2>&1 &
pids+=($!)
sleep 3

# Held note for the oscilloscope and meter shots, sent when the script asks.
python3 - "$flag" "$port" >"${logs}/note.log" 2>&1 <<'EOF' &
import os, socket, struct, sys, time
flag, port = sys.argv[1], int(sys.argv[2])
def pad(b): return b + b"\0" * (4 - len(b) % 4)
while not os.path.exists(flag):
    time.sleep(0.1)
msg = pad(b"/noteOn") + pad(b",iii") + struct.pack(">iii", 0, 57, 100)
socket.socket(socket.AF_INET, socket.SOCK_DGRAM).sendto(msg, ("127.0.0.1", port))
print("note on sent")
EOF
pids+=($!)

script="${logs}/run.rb"
{
   echo "\$out  = \"${out}\""
   echo "\$flag = \"${flag}\""
   cat "${here}/tools/zest-screenshots.rb"
} >"$script"

cd "$dist"
DISPLAY="$display" timeout 600 ./zest --uri "osc.udp://127.0.0.1:${port}" \
   --script "$script" >"${logs}/zest.log" 2>&1 || echo "zest exited with $?" >&2

grep -o '\[zest-screenshots\] [^#]*' "${logs}/zest.log" | wc -l | xargs echo "screenshots taken:"
