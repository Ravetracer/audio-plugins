#!/bin/sh
# Builds Ferrozyn's release archives, one per system: the CLAP and VST3,
# each with ZynAddSubFX's instrument banks beside it, the licence, the
# README, install notes, the manual when it has been built, and a list of
# the third-party crates compiled in. Runs inside the devbox:
#
#   ./devbox.sh tools/release.sh   # dist/Ferrozyn-<version>-{Linux,Windows}.zip
#
# The macOS archive is built by .github/workflows/ferrozyn-macos.yml.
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

# Where the banks come from, written into every copy of them.
bank_rev=$(git -C "${here}/${banks}" rev-parse --short HEAD 2>/dev/null || echo unknown)
bank_note() {
   sed "s/@REV@/${bank_rev}/" "${here}/tools/banks-README.txt" > "$1/README.txt"
}

install_text() {
   title="Ferrozyn ${version} for $1"
   echo "$title"
   printf '=%.0s' $(seq ${#title}); echo
   echo
   echo "Ferrozyn is here in two formats, CLAP and VST3: the same plugin, so install"
   echo "whichever your host prefers, or both. Copy each folder whole -- the \"banks\""
   echo "folder inside is where the plugin finds ZynAddSubFX's instruments."
   echo
   if [ "$1" = Linux ]; then
      cat <<'TXT'
CLAP -- copy the Ferrozyn folder into ~/.clap/
        so that you end up with ~/.clap/Ferrozyn/Ferrozyn.clap
VST3 -- copy Ferrozyn.vst3 into ~/.vst3/

The editor needs X11 and a GPU driver with Vulkan (or OpenGL).

Banks of your own (folders of .xiz instruments) go into
~/.local/share/Ferrozyn/banks/. The banks of an installed ZynAddSubFX are
found as well.
TXT
   else
      cat <<'TXT'
CLAP -- copy the Ferrozyn folder into C:\Program Files\Common Files\CLAP\
        so that you end up with ...\CLAP\Ferrozyn\Ferrozyn.clap
VST3 -- copy Ferrozyn.vst3 into C:\Program Files\Common Files\VST3\

The editor needs DirectX 12 or Vulkan. Nothing else is needed: there are no
DLLs to install beside it.

Banks of your own (folders of .xiz instruments) go into
%APPDATA%\Ferrozyn\banks\. The banks of an installed ZynAddSubFX are found
as well.
TXT
   fi
   echo
   echo "Then rescan plugins in your host."
}

# The crates compiled into the plugin for one target, with their licences,
# from Cargo's own metadata.
third_party() {
   echo "Third-party software in Ferrozyn ${version}"
   echo
   echo "Ferrozyn is built from the Rust crates below. Their licences are as"
   echo "declared by each crate; the source of each is at the address given."
   echo "baseview is a patched copy (third_party/ in Ferrozyn's source)."
   echo
   (cd "$here" && cargo tree -p ferrozyn -e normal --target "$1" --prefix none \
         --format '{p}|{l}|{r}' 2>/dev/null) |
      sed 's/ (\*)$//; s/ (proc-macro)//' | grep -v "^ferrozyn" | sort -u |
      awk -F'|' '{ split($1, a, " "); printf "%-36s %-40s %s\n", a[1] " " a[2], $2, $3 }'
}

mkdir -p "$dist"
cd "$dist"
[ -f "$manual" ] || echo "!!  no manual at ${manual#"${dist}/"}: build it first (tools/make-manual.sh); shipping without" >&2

# One archive per system: Ferrozyn-<version>-Linux.zip, -Windows.zip (the
# macOS one comes from the GitHub workflow). Each holds the CLAP folder with
# the banks beside the .clap, the VST3 with them in Contents/Resources.
pack() {
   label=$1 from=$2 target=$3 strip=$4 lib=$5
   dir="${name}-${label}"
   retire "$dir"
   retire "${dir}.zip"
   mkdir -p "${dir}/Ferrozyn"
   cp "${here}/${from}/Ferrozyn.clap" "${dir}/Ferrozyn/"
   cp -r "${here}/${banks}" "${dir}/Ferrozyn/banks"
   bank_note "${dir}/Ferrozyn/banks"
   cp -r "${here}/${from}/Ferrozyn.vst3" "${dir}/"
   mkdir -p "${dir}/Ferrozyn.vst3/Contents/Resources"
   cp -r "${here}/${banks}" "${dir}/Ferrozyn.vst3/Contents/Resources/banks"
   bank_note "${dir}/Ferrozyn.vst3/Contents/Resources/banks"
   # The release profile keeps line tables for debugging; the shipped copies
   # go without them and without symbol tables (the exports stay).
   $strip --strip-all "${dir}/Ferrozyn/Ferrozyn.clap" "${dir}/Ferrozyn.vst3/Contents/${lib}"
   # Nothing but the plugin binaries may come from the build trees.
   n=$(find "${dir}/Ferrozyn" "${dir}/Ferrozyn.vst3" -type f ! -path "*/banks/*" | wc -l)
   [ "$n" = 2 ] || { echo "unexpected files in ${dir}" >&2; find "${dir}" -type f ! -path "*/banks/*" >&2; exit 1; }

   cp "${here}/LICENSE" "${here}/COPYING" "${here}/README.md" "${dir}/"
   cp "${here}/_dev_/zynaddsubfx/AUTHORS.txt" "${dir}/ZynAddSubFX-AUTHORS.txt"
   [ ! -f "$manual" ] || cp "$manual" "${dir}/"
   install_text "$label" > "${dir}/INSTALL.txt"
   third_party "$target" > "${dir}/THIRD-PARTY.txt"
   {
      echo "Ferrozyn ${version} for ${label}"
      echo "built $(date -u '+%Y-%m-%d %H:%M UTC') from $(git -C "$here" rev-parse --short HEAD)$(git -C "$here" diff --quiet HEAD -- . || echo ' (with uncommitted changes)')"
      echo "rust $(rustc --version | cut -d' ' -f2), AURA 0.17.1, Slint 1.19.1"
      echo "${target}, CLAP + VST3"
      echo "banks: ZynAddSubFX's instrument banks, $(find "${here}/${banks}" -name '*.xiz' | wc -l) instruments"
   } > "${dir}/BUILD-INFO.txt"

   zip -qr "${dir}.zip" "$dir"
   retire "$dir"
   echo "==> dist/${dir}.zip ($(du -h "${dir}.zip" | cut -f1))"
}
pack Linux build-plugin x86_64-unknown-linux-gnu strip x86_64-linux/Ferrozyn.so
pack Windows build-plugin/windows x86_64-pc-windows-gnu x86_64-w64-mingw32-strip x86_64-win/Ferrozyn.vst3
# The single Linux + Windows archive of earlier builds is not made any more.
retire "${name}.zip"
[ -z "$retired" ] || echo "    replaced files are in ${retired#"${dist}/"}; nothing was deleted"
