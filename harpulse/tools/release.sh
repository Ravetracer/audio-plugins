#!/bin/bash
# Builds Harpulse's release archive for one system: CLAP and VST3, on macOS an Audio
# Unit too, the licences, install notes, the manual and a list of the third-party
# software compiled in.
#
#   ./devbox.sh tools/release.sh linux      # dist/Harpulse-<version>-Linux.zip
#   ./devbox.sh tools/release.sh windows    # dist/Harpulse-<version>-Windows.zip
#   tools/release.sh macos                  # on a Mac only, universal
#
# .github/workflows/harpulse.yml runs all three when a version is tagged and
# publishes what comes out. tools/make-manual.sh has to have run before.
#
# The plugin is built in a target folder of its own with the source paths cut
# short, so that no folder of the build machine is in it, and tested before it
# is packed. The root release.sh finds plugins by their CMakeLists.txt and so
# skips Harpulse. Nothing is deleted: an archive or staging folder this
# replaces is moved into dist/.retired/<time>/.
set -euo pipefail
cd "$(dirname "$0")/.."
here="$PWD"
dist="$(cd .. && pwd)/dist"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || { echo "no version in Cargo.toml" >&2; exit 1; }
export SELFTEST_VERSION="$version"
manual="${dist}/manuals/Harpulse-${version}-Manual.pdf"
[ -f "$manual" ] || { echo "no manual at ${manual}: run tools/make-manual.sh first" >&2; exit 1; }
flags="--remap-path-prefix=${here}=harpulse --remap-path-prefix=${HOME}=home"
out="build/ship/$1"
mkdir -p "$out"

# build <triple> [toolchain]: the plugin and its test, optimised, without our paths.
build() {
   cargo ${2:+"$2"} build --release -q -p selftest --target "$1" --target-dir target/ship
   RUSTFLAGS="$flags" cargo ${2:+"$2"} build --release -q -p harpulse --target "$1" --target-dir target/ship
}

# AURA's web view keeps the folder it was compiled from for a function nothing here
# calls, and not every linker drops it: that one name is overwritten, in place.
unname() {
   python3 - "$1" "$here" "$HOME" <<'PY'
import re, sys
name, *folders = sys.argv[1:]
data = open(name, "rb").read()
for folder in folders:
    data = re.sub(re.escape(folder.encode()) + rb"[!-~]{0,200}?/crates/aura-webclap", lambda m: b"_" * len(m[0]), data)
open(name, "wb").write(data)
PY
}

test_clap() { "$@" "$clap" && "$@" "$clap" --presets && "$@" "$vst3" --vst3; }

case "$1" in
linux)
   formats="CLAP and VST3"
   os=Linux triples="x86_64-unknown-linux-gnu"
   build $triples
   bin="${out}/Harpulse.clap"
   strip --strip-all -o "$bin" target/ship/$triples/release/libharpulse.so
   unname "$bin"
   mkdir -p "$out/Harpulse.vst3/Contents/x86_64-linux"
   cp "$bin" "$out/Harpulse.vst3/Contents/x86_64-linux/Harpulse.so"
   newest=$(objdump -T "$bin" | grep -o 'GLIBC_2\.[0-9]*' | sort -uV | tail -1)
   [ "$(printf '%s\nGLIBC_2.35\n' "$newest" | sort -V | tail -1)" = GLIBC_2.35 ] ||
      { echo "needs ${newest}, more than the 2.35 INSTALL.txt promises" >&2; exit 1; }
   clap="$bin" vst3="$out/Harpulse.vst3/Contents/x86_64-linux/Harpulse.so"
   run=(target/ship/$triples/release/selftest)
   ;;
windows)
   formats="CLAP and VST3"
   os=Windows triples="x86_64-pc-windows-gnu"
   build $triples "+${WINDOWS_RUST}"
   bin="${out}/Harpulse.clap"
   x86_64-w64-mingw32-strip --strip-all -o "$bin" target/ship/$triples/release/harpulse.dll
   unname "$bin"
   mkdir -p "$out/Harpulse.vst3/Contents/x86_64-win"
   cp "$bin" "$out/Harpulse.vst3/Contents/x86_64-win/Harpulse.vst3"
   clap="$bin" vst3="$out/Harpulse.vst3/Contents/x86_64-win/Harpulse.vst3"
   . tools/wine.sh
   run=(wine target/ship/$triples/release/selftest.exe)
   ;;
macos)
   formats="CLAP, VST3 and AU"
   os=macOS triples="aarch64-apple-darwin x86_64-apple-darwin"
   export MACOSX_DEPLOYMENT_TARGET=10.15
   for t in $triples; do build "$t"; done
   bin="${out}/Harpulse"
   lipo -create -output "$bin" target/ship/{aarch64,x86_64}-apple-darwin/release/libharpulse.dylib
   strip -x "$bin"
   # Apple's linker names a library after the path it was written to.
   install_name_tool -id @rpath/Harpulse "$bin"
   unname "$bin"
   for entry in clap_entry GetPluginFactory bundleEntry bundleExit; do
      nm -gU "$bin" | grep -q " _${entry}\$" || { echo "no ${entry} in the library" >&2; exit 1; }
   done
   for f in clap vst3; do
      b="$out/Harpulse.$f"
      mkdir -p "$b/Contents/MacOS"
      cp "$bin" "$b/Contents/MacOS/Harpulse"
      printf 'BNDL????' > "$b/Contents/PkgInfo"
      cat > "$b/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>English</string>
  <key>CFBundleExecutable</key><string>Harpulse</string>
  <key>CFBundleIdentifier</key><string>de.ravetracer.harpulse.${f}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Harpulse</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleSignature</key><string>????</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>${MACOSX_DEPLOYMENT_TARGET}</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
      plutil -lint "$b/Contents/Info.plist"
      codesign --force --deep --sign - "$b"
      codesign --verify --deep --strict "$b"
   done
   # The Audio Unit is a wrapper with the finished CLAP inside.
   au/build.sh "$out/Harpulse.clap" "$out" "$version"
   clap="$out/Harpulse.clap/Contents/MacOS/Harpulse" vst3="$out/Harpulse.vst3/Contents/MacOS/Harpulse"
   run=(target/ship/$(uname -m | sed s/arm64/aarch64/)-apple-darwin/release/selftest)
   ;;
*)
   echo "which system? linux, windows or macos" >&2
   exit 2
   ;;
esac

for path in "$here" "$HOME"; do
   if grep -qaF "$path" "$bin"; then
      echo "the plugin still names ${path}:" >&2
      LC_ALL=C grep -aoE "${path}[!-~]*" "$bin" | sort | uniq -c | sort -rn | head -20 >&2 || true
      exit 1
   fi
done

echo "--> testing it"
test_clap "${run[@]}" > "$out/test.txt" 2>&1 || { cat "$out/test.txt"; exit 1; }
if [ "$1" = macos ]; then
   lipo -create -output "$out/selftest" target/ship/{aarch64,x86_64}-apple-darwin/release/selftest
   codesign --force --sign - "$out/selftest"
fi
if [ "$1" = macos ] && [ "$(uname -m)" = arm64 ] && arch -x86_64 /usr/bin/true 2> /dev/null; then
   # The Intel half, under Rosetta. An Intel Mac cannot do the same for the other
   # half: tools/macos-test.sh tests the archive on an Apple Silicon one.
   test_clap arch -x86_64 target/ship/x86_64-apple-darwin/release/selftest > "$out/test-intel.txt" 2>&1 ||
      { cat "$out/test-intel.txt"; exit 1; }
   echo "    the Intel half too"
fi

dir="Harpulse-${version}-${os}"
cd "$dist"
retired=""
retire() {
   [ -e "$1" ] || return 0
   [ -n "$retired" ] || retired="${dist}/.retired/$(date '+%Y%m%d-%H%M%S')"
   mkdir -p "$retired"
   mv "$1" "$retired/"
}
retire "$dir"
retire "${dir}.zip"
mkdir -p "$dir"
cp -R "${here}/${out}/Harpulse.clap" "${here}/${out}/Harpulse.vst3" "$manual" "${here}/LICENSE" "${here}/COPYING" "${dir}/"
[ "$1" != macos ] || cp -R "${here}/${out}/Harpulse.component" "${dir}/"
cp "${here}/plugin/ui/fonts/OFL.txt" "${dir}/OFL-Alegreya-Sans.txt"
sed "s/@VERSION@/${version}/" "${here}/tools/install/$1.txt" > "${dir}/INSTALL.txt"
{
   echo "Third-party software in Harpulse ${version}"
   echo
   echo "Harpulse is built from the Rust crates below. Their licences are as"
   echo "declared by each crate; the source of each is at the address given."
   echo "baseview and lx-aura-vst3 are patched copies (third_party/ in Harpulse's"
   echo "source). The typeface is Alegreya Sans, see OFL-Alegreya-Sans.txt."
   echo
   (cd "$here" && cargo tree -p harpulse -e normal --prefix none $(printf -- '--target %s ' $triples) --format '{p}|{l}|{r}') |
      sed 's/ (\*)$//; s/ (proc-macro)//' | grep -v '^harpulse' | sort -u |
      awk -F'|' '{ split($1, a, " "); printf "%-36s %-40s %s\n", a[1] " " a[2], $2, $3 }'
   if [ "$1" = macos ]; then
      echo
      echo "The Audio Unit is made with these as well; the first is patched (harpulse/au):"
      echo
      echo "clap-wrapper 0.18.0      MIT          https://github.com/free-audio/clap-wrapper"
      echo "clap 1.2.10              MIT          https://github.com/free-audio/clap"
      echo "AudioUnitSDK 1.1.0       Apache-2.0   https://github.com/apple/AudioUnitSDK"
   fi
} > "${dir}/THIRD-PARTY.txt"
{
   echo "Harpulse ${version} for ${os} (${triples// /, }), ${formats}"
   echo "built $(date -u '+%Y-%m-%d %H:%M UTC') from $(git -C "$here" rev-parse --short HEAD)$([ -z "$(git -C "$here" status --porcelain -- .)" ] || echo ' (with uncommitted changes)')"
   echo "rust $(cd "$here" && rustc $([ "$1" = windows ] && echo "+${WINDOWS_RUST}") --version | cut -d' ' -f2), AURA 0.18.3, Slint 1.19.1"
   echo "source: https://github.com/Ravetracer/audio-plugins/tree/main/harpulse"
} > "${dir}/BUILD-INFO.txt"
if grep -rlF "$here" "$dir"; then echo "a file names ${here}" >&2; exit 1; fi
if [ "$1" = macos ]; then ditto -c -k --keepParent "$dir" "${dir}.zip"; else zip -qr "${dir}.zip" "$dir"; fi
retire "$dir"
echo "==> dist/${dir}.zip ($(du -h "${dir}.zip" | cut -f1))"
[ -z "$retired" ] || echo "    replaced files are in ${retired#"${dist}/"}; nothing was deleted"
