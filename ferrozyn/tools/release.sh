#!/bin/sh
# Builds Ferrozyn's release archive: the Linux and Windows CLAP and VST3,
# each with ZynAddSubFX's instrument banks beside it, the licence, the
# README, install notes, the manual when it has been built, and a list of
# the third-party crates compiled in. Runs inside the devbox:
#
#   ./devbox.sh tools/release.sh            # dist/Ferrozyn-<version>.zip
#
# The root release.sh finds plugins by their CMakeLists.txt and so skips
# Ferrozyn; this is its release step. Nothing is deleted: an archive or
# staging folder this replaces is moved into dist/.retired/<time>/.
set -e
cd "$(dirname "$0")/.."
here="$PWD"
dist="$(cd .. && pwd)/dist"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="Ferrozyn-${version}"
banks="_dev_/zynaddsubfx/instruments/banks"
manual="${dist}/manuals/Ferrozyn-${version}-Manual.pdf"

[ -n "$version" ] || { echo "no version in Cargo.toml" >&2; exit 1; }
[ -d "$banks" ] || { echo "$banks is missing: check out zynaddsubfx into _dev_/" >&2; exit 1; }

retired=""
retire() {
   [ -e "$1" ] || return 0
   [ -n "$retired" ] || retired="${dist}/.retired/$(date '+%Y%m%d-%H%M%S')"
   mkdir -p "$retired"
   mv "$1" "$retired/"
}

echo "--> building ${name}"
tools/bundle.sh > /dev/null
tools/bundle.sh --windows > /dev/null

mkdir -p "$dist"
cd "$dist"
retire "$name"
retire "${name}.zip"
mkdir "$name"

# Where the banks come from, written into every copy of them.
bank_rev=$(git -C "${here}/${banks}" rev-parse --short HEAD 2>/dev/null || echo unknown)
bank_note() {
   sed "s/@REV@/${bank_rev}/" "${here}/tools/banks-README.txt" > "$1/README.txt"
}

# One folder per format and system. The CLAP's banks are beside the .clap,
# the VST3's in Contents/Resources, where the plugin looks for them.
stage() {
   os=$1 from=$2
   mkdir -p "${name}/${os}/Ferrozyn"
   cp "${here}/${from}/Ferrozyn.clap" "${name}/${os}/Ferrozyn/"
   cp -r "${here}/${banks}" "${name}/${os}/Ferrozyn/banks"
   bank_note "${name}/${os}/Ferrozyn/banks"
   cp -r "${here}/${from}/Ferrozyn.vst3" "${name}/${os}/"
   mkdir -p "${name}/${os}/Ferrozyn.vst3/Contents/Resources"
   cp -r "${here}/${banks}" "${name}/${os}/Ferrozyn.vst3/Contents/Resources/banks"
   bank_note "${name}/${os}/Ferrozyn.vst3/Contents/Resources/banks"
}
stage linux build-plugin
stage windows build-plugin/windows
# The release profile keeps line tables for debugging; the shipped copies
# go without them and without symbol tables (the exports stay).
strip --strip-all "${name}/linux/Ferrozyn/Ferrozyn.clap" \
   "${name}/linux/Ferrozyn.vst3/Contents/x86_64-linux/Ferrozyn.so"
x86_64-w64-mingw32-strip --strip-all "${name}/windows/Ferrozyn/Ferrozyn.clap" \
   "${name}/windows/Ferrozyn.vst3/Contents/x86_64-win/Ferrozyn.vst3"
# Nothing but the plugin binaries may come from the build trees.
for os in linux windows; do
   n=$(find "${name}/${os}" -type f ! -path "*/banks/*" | wc -l)
   [ "$n" = 2 ] || { echo "unexpected files in ${name}/${os}" >&2; find "${name}/${os}" -type f ! -path "*/banks/*" >&2; exit 1; }
done

cp "${here}/LICENSE" "${here}/COPYING" "${here}/README.md" "${name}/"
cp "${here}/_dev_/zynaddsubfx/AUTHORS.txt" "${name}/ZynAddSubFX-AUTHORS.txt"
if [ -f "$manual" ]; then
   cp "$manual" "${name}/"
else
   echo "!!  no manual at ${manual#"${dist}/"}: build it first (tools/make-manual.sh); shipping without" >&2
fi

cat > "${name}/INSTALL.txt" <<TXT
Ferrozyn ${version}
$(printf '=%.0s' $(seq $((9 + ${#version}))))

Ferrozyn is here in two formats, CLAP and VST3: the same plugin, so install
whichever your host prefers, or both. Copy each folder whole -- the "banks"
folder inside is where the plugin finds ZynAddSubFX's instruments.

Linux
-----

CLAP -- copy linux/Ferrozyn into ~/.clap/
        so that you end up with ~/.clap/Ferrozyn/Ferrozyn.clap
VST3 -- copy linux/Ferrozyn.vst3 into ~/.vst3/

The editor needs X11 and a GPU driver with Vulkan (or OpenGL).

Windows
-------

CLAP -- copy windows\\Ferrozyn into C:\\Program Files\\Common Files\\CLAP\\
        so that you end up with ...\\CLAP\\Ferrozyn\\Ferrozyn.clap
VST3 -- copy windows\\Ferrozyn.vst3 into C:\\Program Files\\Common Files\\VST3\\

The editor needs DirectX 12 or Vulkan. Nothing else is needed: there are no
DLLs to install beside it.

Your own banks
--------------

Banks of your own (folders of .xiz instruments) go into
~/.local/share/Ferrozyn/banks/ on Linux or %APPDATA%\\Ferrozyn\\banks\\ on
Windows. The banks of an installed ZynAddSubFX are found as well.

Then rescan plugins in your host.
TXT

# The crates compiled into the plugin, with their licences, from Cargo's
# own metadata for the two targets shipped.
{
   echo "Third-party software in Ferrozyn ${version}"
   echo
   echo "Ferrozyn is built from the Rust crates below. Their licences are as"
   echo "declared by each crate; the source of each is at the address given."
   echo "baseview is a patched copy (third_party/ in Ferrozyn's source)."
   echo
   cd "$here"
   for t in x86_64-unknown-linux-gnu x86_64-pc-windows-gnu; do
      cargo tree -p ferrozyn -e normal --target "$t" --prefix none \
         --format '{p}|{l}|{r}' 2>/dev/null
   done | sed 's/ (\*)$//; s/ (proc-macro)//' | grep -v "^ferrozyn" | sort -u |
      awk -F'|' '{ split($1, a, " "); printf "%-36s %-40s %s\n", a[1] " " a[2], $2, $3 }'
} > "${name}/THIRD-PARTY.txt"
cd "$dist"

{
   echo "Ferrozyn ${version}"
   echo "built $(date -u '+%Y-%m-%d %H:%M UTC') from $(git -C "$here" rev-parse --short HEAD)$(git -C "$here" diff --quiet HEAD -- . || echo ' (with uncommitted changes)')"
   echo "rust $(rustc --version | cut -d' ' -f2), AURA 0.16.1, Slint 1.19.1"
   echo
   echo "linux/    x86_64, CLAP + VST3, editor on wgpu (Vulkan/GL)"
   echo "windows/  x86_64 (mingw-w64), CLAP + VST3, editor on wgpu (DX12/Vulkan)"
   echo "banks     ZynAddSubFX's instrument banks, $(find "${here}/${banks}" -name '*.xiz' | wc -l) instruments"
} > "${name}/BUILD-INFO.txt"

zip -qr "${name}.zip" "$name"
retire "$name"
echo "==> dist/${name}.zip ($(du -h "${name}.zip" | cut -f1))"
[ -z "$retired" ] || echo "    replaced files are in ${retired#"${dist}/"}; nothing was deleted"
