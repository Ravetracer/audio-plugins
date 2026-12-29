#!/bin/bash
# Installs the Audio Unit on the Mac this runs on and tests it: Apple's own validation,
# then ours, which holds its notes to the CLAP's. For GitHub's runners, after
# tools/release.sh macos or from tools/macos-test.sh, with the folder that has the
# bundles. A host finds an Audio Unit only where it is installed, so it cannot be tested
# in place; one that is there already is left alone, and this stops.
set -euo pipefail
cd "$(dirname "$0")/.."
dir="${1:-build/ship/macos}"
to="$HOME/Library/Audio/Plug-Ins/Components"
[ ! -e "$to/Harpulse.component" ] || { echo "$to/Harpulse.component is in the way" >&2; exit 1; }
mkdir -p "$to" build/log
cp -R "$dir/Harpulse.component" "$to/"
killall -9 AudioComponentRegistrar 2> /dev/null || true
scratch="$(mktemp -d)"
export XDG_CONFIG_HOME="$scratch" XDG_DATA_HOME="$scratch"
export SELFTEST_VERSION="${SELFTEST_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
auval -v aumi Hrpl Rvtr
build/ship/macos/selftest "$dir/Harpulse.clap/Contents/MacOS/Harpulse" --au aumi:Hrpl:Rvtr
