#!/usr/bin/env bash
# Builds Harpulse in its container, tests it and installs it to ~/.clap and
# ~/.vst3.
#
#   ./install.sh            everything
#   ./install.sh --fast     without the tests
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
if [ "${1:-}" != "--fast" ]; then
   ./devbox.sh cargo test --release -q
fi
./devbox.sh tools/bundle.sh
if [ "${1:-}" != "--fast" ]; then
   ./devbox.sh sh -c 'target/release/selftest build/Harpulse.clap && target/release/selftest build/Harpulse.clap --presets &&
      clap-validator validate build/Harpulse.clap &&
      target/release/selftest build/Harpulse.vst3/Contents/x86_64-linux/Harpulse.so --vst3'
fi
dest="${CLAP_DIR:-${HOME}/.clap}"
mkdir -p "$dest"
# Under a new name first: a host may have the old file open.
cp build/Harpulse.clap "${dest}/.Harpulse.clap.new"
mv "${dest}/.Harpulse.clap.new" "${dest}/Harpulse.clap"
echo "installed ${dest}/Harpulse.clap"
inside="${VST3_DIR:-${HOME}/.vst3}/Harpulse.vst3/Contents/x86_64-linux"
mkdir -p "$inside"
cp build/Harpulse.vst3/Contents/x86_64-linux/Harpulse.so "${inside}/.Harpulse.so.new"
mv "${inside}/.Harpulse.so.new" "${inside}/Harpulse.so"
echo "installed ${inside%/Contents/*}"
