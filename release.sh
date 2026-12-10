#!/usr/bin/env bash
#
# Builds every plugin in the suite and packs one "audio-plugins" archive
# containing the Linux and Windows binaries plus everything needed to install
# them.
#
# One archive per plugin and operating system (<Name>-<version>-Linux.zip,
# -Windows.zip; macOS comes from each plugin's GitHub workflow), and one for
# the suite holding both platforms, which stays local.
#
#   ./release.sh 0.1.0                  Linux + Windows (needs cross-built Cairo)
#   ./release.sh 0.1.0 --linux-only     skip the Windows half
#   ./release.sh 0.1.0 --tarball        also emit .tar.gz beside the .zip files
#   ./release.sh 0.1.0 --no-manuals     do not build or ship the PDF manuals
#   ./release.sh 0.1.0 --no-vst3        CLAP only; do not build or ship the VST3s
#   ./release.sh 0.1.0 --no-wclap       do not build the WCLAPs (web builds)
#
# Every plugin ships in both formats: the .clap folder and the .vst3 bundle sit
# side by side in each platform folder. The VST3 is the same plugin behind the
# clap-wrapper, and it needs CLAP/clap-wrapper and CLAP/vst3sdk checked out. If
# either is missing the release goes out CLAP-only rather than failing.
#
# A plugin with a WCLAP build (CLAP compiled to WebAssembly for browser hosts
# such as openDAW; see shared/web/README.md) also gets <Name>-<version>.wclap.tar.gz
# in dist/, beside its zip: a separate asset of the same GitHub release, the
# file openDAW imports. It needs wasi-sdk in CLAP/wasi-sdk and the wasm Cairo in
# wasmbuild/cairo-wasi (shared/cmake/build-wasm-cairo.sh); without either the
# release goes out without WCLAPs rather than failing.
#
# Windows builds need a Cairo cross-built with mingw-w64. Build it once with
#
#   ./setup-winbuild.sh
#
# which puts it in winbuild/cairo-mingw, where this script finds it by itself.
# PLUGINCORE_WIN_CAIRO overrides that location.
#
# Without it the Windows plugins would build with no plugin window at all, so
# this script refuses to produce that silently -- pass --windows-no-gui if a
# window-less Windows build is genuinely what you want.
set -euo pipefail

# Each build step sends its normal output to /dev/null so the log stays short.
# That makes a failure look like the script simply stopped, so say what died.
step=""
trap 'rc=$?; [ $rc -eq 0 ] || echo "!!  failed during: ${step:-startup} (exit $rc)" >&2' EXIT

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
version="${1:-}"
shift || true

if [ -z "$version" ]; then
   echo "usage: $0 <version> [--linux-only] [--windows-no-gui] [--tarball] [--no-manuals] [--no-vst3] [--no-wclap]" >&2
   exit 1
fi

linux_only=0
windows_no_gui=0
tarball=0
no_manuals=0
no_vst3=0
no_wclap=0
for arg in "$@"; do
   case "$arg" in
      --linux-only)     linux_only=1 ;;
      --windows-no-gui) windows_no_gui=1 ;;
      --tarball)        tarball=1 ;;
      --no-manuals)     no_manuals=1 ;;
      --no-vst3)        no_vst3=1 ;;
      --no-wclap)       no_wclap=1 ;;
      *) echo "unknown option: $arg" >&2; exit 1 ;;
   esac
done

# The Windows Cairo. Built once into winbuild/cairo-mingw by setup-winbuild.sh
# and found there automatically; PLUGINCORE_WIN_CAIRO overrides for a copy kept
# somewhere else.
win_cairo="${PLUGINCORE_WIN_CAIRO:-${here}/winbuild/cairo-mingw}"
[ -n "$win_cairo" ] && win_cairo="$(cd "$win_cairo" 2>/dev/null && pwd || echo "$win_cairo")"

stage="${here}/dist/audio-plugins-${version}"

# Nothing this script replaces is deleted: an old staging tree, build tree,
# manual folder or archive is moved into dist/.retired/<time>/ instead (dist/
# is not in git). Clearing that folder out is left to whoever runs this.
retired="${here}/dist/.retired/$(date +%Y%m%d-%H%M%S)"
retire() {
   local p="$1"
   [ -e "$p" ] || return 0
   p="$(cd "$(dirname "$p")" && pwd)/$(basename "$p")"
   local rel="${p#"${here}"/}"
   local to="${retired}/${rel}"
   mkdir -p "$(dirname "$to")"
   [ -e "$to" ] && to="${to}.$$.$RANDOM"
   mv "$p" "$to"
}
out_dir="${here}/dist"

# ---------------------------------------------------------------- plugin list
#
# Every subdirectory with a CMakeLists.txt is a plugin, minus the few that are
# not. Keeping this discovered rather than hardcoded means a new plugin joins a
# release by existing; "shared" carries a CMakeLists.txt of its own and is a
# library, not a plugin.
in_git_tree=0
git -C "$here" rev-parse --is-inside-work-tree >/dev/null 2>&1 && in_git_tree=1

plugins=()
for d in "${here}"/*/; do
   d="${d%/}"
   name="$(basename "$d")"
   case "$name" in
      CLAP|dist|shared|winbuild|_designs) continue ;;
   esac
   [ -f "${d}/CMakeLists.txt" ] || continue
   # What actually makes it a plugin: a CLAP entry point of its own. The
   # PluginCore plugins keep it in src/plugin.cpp; Aurum, which is not built on
   # shared/, has src/entry.cpp and its CLAP glue elsewhere.
   [ -f "${d}/src/plugin.cpp" ] || [ -f "${d}/src/entry.cpp" ] || continue
   # A release ships what is in the repository. A plugin folder git does not
   # track is work in progress living beside the suite -- another branch
   # checked out here, or something under .git/info/exclude -- and discovering
   # by directory alone would put it in an archive by accident. Skipped only
   # when this really is a git checkout, so an exported tree still releases.
   if [ "$in_git_tree" = 1 ] && [ -z "$(git -C "$here" ls-files -- "$name" | head -1)" ]; then
      echo "    skipping ${name}: not tracked by git"
      continue
   fi
   # A committed plugin that is not ready to ship carries a NO-RELEASE file
   # saying why. Delete the file to let the plugin into the next release.
   if [ -f "${d}/NO-RELEASE" ]; then
      echo "    skipping ${name}: NO-RELEASE"
      continue
   fi
   plugins+=("$name")
done

if [ ${#plugins[@]} -eq 0 ]; then
   echo "no plugins found in ${here}" >&2
   exit 1
fi

# CMake project name, e.g. rainyday -> RainyDay. Read from the CMakeLists rather
# than guessed, because the folder is lowercase and the artifact is not.
project_name() {
   sed -n 's/^project(\([A-Za-z0-9_]*\).*/\1/p' "${here}/$1/CMakeLists.txt" | head -1
}
project_version() {
   sed -n 's/^project([A-Za-z0-9_]* VERSION \([0-9.]*\).*/\1/p' "${here}/$1/CMakeLists.txt" | head -1
}

generator=()
command -v ninja >/dev/null 2>&1 && generator=(-G Ninja)

echo "==> Audio Plugins collection ${version}"
echo "    plugins: ${plugins[*]}"

# ------------------------------------------------------------ windows preflight
build_windows=1
if [ "$linux_only" = 1 ]; then
   build_windows=0
   echo "    windows: skipped (--linux-only)"
elif ! command -v x86_64-w64-mingw32-g++ >/dev/null 2>&1; then
   echo "!!  x86_64-w64-mingw32-g++ not found -- skipping the Windows build." >&2
   echo "    Install mingw-w64, or pass --linux-only to silence this." >&2
   build_windows=0
elif [ -z "$win_cairo" ] || [ ! -f "${win_cairo}/lib/libcairo.a" ]; then
   if [ "$windows_no_gui" = 1 ]; then
      echo "!!  No Windows Cairo -- Windows plugins will have NO plugin window." >&2
      win_cairo=""
   else
      echo "!!  No Windows Cairo at ${win_cairo}" >&2
      echo "    Windows plugins would be built without a plugin window, which is" >&2
      echo "    not something to ship by accident. Build it once with:" >&2
      echo "      ./setup-winbuild.sh" >&2
      echo "    or re-run with --linux-only, or --windows-no-gui to accept it." >&2
      exit 1
   fi
fi

# ------------------------------------------------------------- vst3 preflight
#
# The VST3s come from the clap-wrapper, which needs its own checkout and the
# VST3 SDK beside it in CLAP/. Both are gitignored third-party clones, so a
# fresh working copy will not have them -- say so and ship CLAP-only rather
# than failing a release over a second format.
build_vst3=1
wrapper_dir="${here}/CLAP/clap-wrapper"
vst3_sdk_dir="${PLUGINCORE_VST3_SDK:-${here}/CLAP/vst3sdk}"
if [ "$no_vst3" = 1 ]; then
   build_vst3=0
   echo "    vst3:    skipped (--no-vst3)"
elif [ ! -f "${wrapper_dir}/cmake/wrap_vst3.cmake" ]; then
   echo "!!  No clap-wrapper at ${wrapper_dir} -- shipping CLAP only." >&2
   echo "    git clone https://github.com/free-audio/clap-wrapper.git CLAP/clap-wrapper" >&2
   build_vst3=0
elif [ ! -f "${vst3_sdk_dir}/public.sdk/source/main/pluginfactory.cpp" ]; then
   echo "!!  No VST3 SDK at ${vst3_sdk_dir} -- shipping CLAP only." >&2
   echo "    See 'CLAP SDK' in CLAUDE.md for the checkout, and note it must be" >&2
   echo "    VST 3.8 or newer: earlier SDKs are not MIT licensed." >&2
   build_vst3=0
fi

# Record exactly what produced the VST3s. The wrapper needs a local patch to
# build against VST3 3.8 (shared/patches/), so "which checkout" is not a
# rhetorical question when a build has to be reproduced.
CLAP_WRAPPER_VER=""
VST3_SDK_VER=""
if [ "$build_vst3" = 1 ]; then
   CLAP_WRAPPER_VER="$(sed -n 's/^[[:space:]]*VERSION \([0-9.]*\).*/\1/p' \
      "${wrapper_dir}/CMakeLists.txt" | head -1)"
   VST3_SDK_VER="$(sed -n 's/^[[:space:]]*VERSION \([0-9.]*\).*/\1/p' \
      "${vst3_sdk_dir}/CMakeLists.txt" | head -1)"
   echo "    vst3:    clap-wrapper ${CLAP_WRAPPER_VER:-?}, VST3 SDK ${VST3_SDK_VER:-?}"
fi

# ------------------------------------------------------------ wclap preflight
#
# Which plugins have a WCLAP build: those whose CMake makes a bundle with
# shared/cmake/wclap.cmake's wclap_bundle(). The editor (ui.wasm) needs the
# wasm Cairo; a WCLAP without its editor is not something to ship by accident,
# so without it no WCLAPs are built.
build_wclap=1
wasi_sdk="${WASI_SDK:-${here}/CLAP/wasi-sdk}"
wasm_cairo="${here}/wasmbuild/cairo-wasi"
WASI_SDK_VER=""
has_wclap() {
   grep -qs "wclap_bundle(" "${here}/$1/CMakeLists.txt" "${here}/$1"/cmake/*.cmake
}
if [ "$no_wclap" = 1 ]; then
   build_wclap=0
   echo "    wclap:   skipped (--no-wclap)"
elif [ ! -f "${wasi_sdk}/share/cmake/wasi-sdk-p1.cmake" ]; then
   echo "!!  No wasi-sdk at ${wasi_sdk} -- releasing without WCLAPs." >&2
   echo "    See 'WCLAP (WebCLAP) builds' in CLAUDE.md, or pass --no-wclap to silence this." >&2
   build_wclap=0
elif [ ! -f "${wasm_cairo}/lib/libcairo.a" ]; then
   echo "!!  No wasm Cairo at ${wasm_cairo} -- releasing without WCLAPs." >&2
   echo "    shared/cmake/build-wasm-cairo.sh ${wasi_sdk} wasmbuild/cairo-wasi" >&2
   build_wclap=0
else
   WASI_SDK_VER="$(head -1 "${wasi_sdk}/VERSION" 2>/dev/null || echo '?')"
   echo "    wclap:   wasi-sdk ${WASI_SDK_VER}"
fi

# Which operating systems this release actually contains. The suite archive holds
# both, so this is what the install notes and the packing loops read.
targets=(linux)
[ "$build_windows" = 1 ] && targets+=(windows)

has_target() {
   local t
   for t in "${targets[@]}"; do [ "$t" = "$1" ] && return 0; done
   return 1
}

retire "$stage"
mkdir -p "$stage"

# ------------------------------------------------------------------ the builds
build_one() {
   # `plugin` is a loop variable in the callers too, and a function that
   # walks the plugin list without declaring it local leaves the caller
   # iterating the last entry instead of its own.
   local plugin
   local plugin="$1" target="$2" build_dir="$3" install_root="$4"
   local name upper
   name="$(project_name "$plugin")"
   # The option prefix is the CMake project name uppercased, not the folder
   # name: a folder may carry hyphens ("saeure-kiste") and a CMake variable may
   # not. Getting this wrong is quiet -- CMake only warns that a
   # manually-specified variable went unused, and the build silently keeps its
   # defaults, which for a release means shipping with the offline tools on.
   upper="$(echo "$name" | tr '[:lower:]' '[:upper:]')"

   local args=(
      -S "${here}/${plugin}"
      -B "$build_dir"
      -DCMAKE_BUILD_TYPE=Release
      -DCMAKE_INSTALL_PREFIX="$install_root"
   )
   # The offline tools are development aids and are not part of a release.
   args+=("-D${upper}_BUILD_TOOLS=OFF")
   args+=("-D${upper}_BUILD_VST3=$([ "$build_vst3" = 1 ] && echo ON || echo OFF)")

   if [ "$target" = windows ]; then
      args+=(-DCMAKE_TOOLCHAIN_FILE="${here}/shared/cmake/mingw-w64-x86_64.cmake")
      [ -n "$win_cairo" ] && args+=("-D${upper}_WIN_CAIRO=${win_cairo}")
   fi

   echo "--> ${name} (${target})"
   step="${name} (${target}) configure"
   cmake "${generator[@]}" "${args[@]}" >/dev/null
   step="${name} (${target}) build"
   cmake --build "$build_dir" --parallel "$(nproc)" >/dev/null
   if [ "$build_vst3" = 1 ]; then
      step="${name} (${target}) build vst3"
      cmake --build "$build_dir" --parallel "$(nproc)" --target "${name}-vst3" >/dev/null
   fi
   step="${name} (${target}) install"
   cmake --install "$build_dir" >/dev/null

   # The VST3 is a bundle, not something CMake installs through the prefix, so
   # it is copied into the same platform folder beside the .clap folder.
   if [ "$build_vst3" = 1 ]; then
      step="${name} (${target}) stage vst3"
      local bundle="${build_dir}/vst3/${name}.vst3"
      if [ ! -d "$bundle" ]; then
         echo "!!  ${name} (${target}): no VST3 bundle at ${bundle}" >&2
         exit 1
      fi
      retire "${install_root}/${name}.vst3"
      cp -r "$bundle" "${install_root}/"
   fi
}

work="${here}/dist/.build"
retire "$work"

for plugin in "${plugins[@]}"; do
   build_one "$plugin" linux "${work}/${plugin}-linux" "${stage}/linux"
   if [ "$build_windows" = 1 ]; then
      build_one "$plugin" windows "${work}/${plugin}-windows" "${stage}/windows"
   fi
done

# ------------------------------------------------------------------- wclaps
#
# Each WCLAP is built on its own and lands in dist/ as <Name>-<version>.wclap.tar.gz,
# not inside the zip: it is uploaded as a second asset of the plugin's release.
wclaps=()
build_wclap_one() {
   local plugin="$1" name pver upper build_dir found
   name="$(project_name "$plugin")"
   pver="$(project_version "$plugin")"
   upper="$(echo "$name" | tr '[:lower:]' '[:upper:]')"
   build_dir="${work}/${plugin}-wasm"
   echo "--> ${name} (wclap)"
   step="${name} (wclap) configure"
   cmake "${generator[@]}" -S "${here}/${plugin}" -B "$build_dir" -DCMAKE_BUILD_TYPE=Release \
      -DCMAKE_TOOLCHAIN_FILE="${wasi_sdk}/share/cmake/wasi-sdk-p1.cmake" -DWASI_SDK_PREFIX="${wasi_sdk}" \
      "-D${upper}_BUILD_TOOLS=OFF" >/dev/null
   step="${name} (wclap) build"
   cmake --build "$build_dir" --parallel "$(nproc)" >/dev/null
   step="${name} (wclap) stage"
   found="$(find "$build_dir" -maxdepth 1 -name '*.wclap.tar.gz' | head -1)"
   if [ -z "$found" ]; then
      echo "!!  ${name}: the WCLAP build made no .wclap.tar.gz" >&2
      exit 1
   fi
   # The editor is the point of the bundle; one without it is a broken build.
   # The listing is read whole first: under pipefail, `tar | grep -q` fails
   # whenever grep quits early and tar dies of SIGPIPE, depending on timing.
   local listing
   listing="$(tar tzf "$found")"
   if ! grep -q '/ui\.wasm$' <<<"$listing"; then
      echo "!!  ${name}: ${found##*/} has no ui.wasm (no editor)" >&2
      exit 1
   fi
   retire "${out_dir}/${name}-${pver}.wclap.tar.gz"
   cp "$found" "${out_dir}/${name}-${pver}.wclap.tar.gz"
   wclaps+=("${name}-${pver}.wclap.tar.gz")
}
if [ "$build_wclap" = 1 ]; then
   for plugin in "${plugins[@]}"; do
      has_wclap "$plugin" && build_wclap_one "$plugin"
   done
fi

# ----------------------------------------------------------------- manuals
#
# One PDF per plugin, generated from <plugin>/docs/manual.md with the parameter
# reference and the preset library read out of the plugin itself. They go into
# that plugin's own archives and into a manuals/ folder in the suite archives.
#
# Documentation is not worth failing a release over: if the toolchain for it is
# not installed, this says so and the archives simply go out without manuals.
manual_dir="${here}/dist/manuals"

manual_for() {
   local plugin
   echo "${manual_dir}/$(project_name "$1")-$(project_version "$1")-Manual.pdf"
}

if [ "$no_manuals" = 1 ]; then
   echo "    manuals: skipped (--no-manuals)"
else
   # Retired only when new ones are made: --no-manuals leaves the last ones be.
   retire "$manual_dir"
   echo "--> manuals"
   for plugin in "${plugins[@]}"; do
      step="$(project_name "$plugin") manual"
      if [ ! -f "${here}/${plugin}/docs/manual.md" ]; then
         echo "!!  ${plugin} has no docs/manual.md -- shipping it without a manual" >&2
         continue
      fi
      # A plugin not built on shared/ (Aurum) cannot be documented by the
      # shared docgen and brings its own script, which takes the output folder.
      manual_cmd=("${here}/shared/tools/make-manual.sh" "$plugin" "$manual_dir")
      if [ -x "${here}/${plugin}/tools/make-manual.sh" ]; then
         manual_cmd=("${here}/${plugin}/tools/make-manual.sh" "$manual_dir")
      fi
      if ! "${manual_cmd[@]}"; then
         echo "!!  the ${plugin} manual could not be built -- shipping it without one" >&2
      fi
   done
fi

# ------------------------------------------------------------- install notes
#
# The suite archive carries every system built, a plugin archive one, so the
# note describes the ones in 'targets' --
# but only the ones the archive actually contains, because a --linux-only build
# must not point at a windows/ folder that is not in it.
install_note() {
   local what="$1" what_linux="$2" what_windows="$3"
   local what_linux_vst3="${4:-}" what_windows_vst3="${5:-}"
   # The name the examples use: the plugin's own in its archive, a
   # placeholder in the suite's.
   local ex="${6:-<Name>}"
   echo "$what"
   printf '=%.0s' $(seq ${#what})
   echo
   if [ "$build_vst3" = 1 ]; then
      cat <<'TXT'

Each plugin is here in two formats: a CLAP and a VST3. They are the same
plugin -- same engine, same presets, same window -- so install whichever your
host prefers, or both. Each format loads from its own fixed location. Copy the
folders out of this archive into it and keep each one whole.
TXT
   else
      cat <<'TXT'

CLAP hosts load plugins from a fixed location. Copy the plugin folders out of
this archive into it, keeping each plugin's folder and its presets together: a
plugin finds its factory presets by looking for a presets directory next to its
own binary.
TXT
   fi
   if has_target linux; then
      cat <<TXT

Linux
-----

CLAP -- copy ${what_linux} into:

    ~/.clap/

so that you end up with ~/.clap/${ex}/${ex}.clap. Keep the folder whole:
a plugin that has factory presets as files finds them beside its own binary.
TXT
      if [ "$build_vst3" = 1 ]; then
         cat <<TXT

VST3 -- copy ${what_linux_vst3} into:

    ~/.vst3/

so that you end up with ~/.vst3/${ex}.vst3/. Keep the .vst3 folder whole --
it is a bundle, not a file.
TXT
      fi
      cat <<'TXT'

Both need X11 and Cairo, which any Linux machine that can run a DAW already has.
TXT
   fi
   if has_target windows; then
      cat <<TXT

Windows
-------

CLAP -- copy ${what_windows} into:

    C:\\Program Files\\Common Files\\CLAP\\

so that you end up with ...\\CLAP\\${ex}\\${ex}.clap. Keep the folder whole:
a plugin that has factory presets as files finds them beside its own binary.
TXT
      if [ "$build_vst3" = 1 ]; then
         cat <<TXT

VST3 -- copy ${what_windows_vst3} into:

    C:\\Program Files\\Common Files\\VST3\\

so that you end up with ...\\VST3\\${ex}.vst3\\. Keep the .vst3 folder whole
-- it is a bundle, not a file.
TXT
      fi
      cat <<'TXT'

Nothing else is needed: the plugin window and its Cairo are linked in, so there
are no DLLs to install beside it.
TXT
   fi
   cat <<'TXT'

Then rescan plugins in your host. Tested with Bitwig Studio and Reaper.
TXT
}

build_info() {
   local plugin
   echo "Audio Plugins ${version}"
   echo "built $(date -u '+%Y-%m-%d %H:%M UTC') on $(uname -srm)"
   echo
   echo "plugins:"
   for plugin in "${plugins[@]}"; do
      echo "  $(project_name "$plugin") $(project_version "$plugin")   (${plugin}/)"
   done
   echo
   echo "formats:"
   if [ "$build_vst3" = 1 ]; then
      echo "  CLAP      native"
      echo "  VST3      via clap-wrapper ${CLAP_WRAPPER_VER:-}, VST3 SDK ${VST3_SDK_VER:-} (MIT)"
   else
      echo "  CLAP      native"
      echo "  VST3      not built"
   fi
   if [ "$build_wclap" = 1 ] && [ ${#wclaps[@]} -gt 0 ]; then
      echo "  WCLAP     wasi-sdk ${WASI_SDK_VER}, separate downloads: ${wclaps[*]}"
   else
      echo "  WCLAP     not built"
   fi
   echo
   echo "targets:"
   echo "  linux/    x86_64, GUI via X11 + Cairo"
   if [ "$build_windows" = 1 ]; then
      if [ -n "$win_cairo" ]; then
         echo "  windows/  x86_64 (mingw-w64), GUI via win32 + Cairo"
      else
         echo "  windows/  x86_64 (mingw-w64), NO PLUGIN WINDOW"
      fi
   else
      echo "  windows/  not built"
   fi
}

# --------------------------------------------------------------- archive extras
#
# A plugin may carry licence terms of its own on top of the suite's -- an
# embedded third-party asset with an attribution requirement, for instance --
# and those terms have to travel with anything that redistributes it. Where a
# plugin's LICENSE differs from the suite's, its own copy is what goes into its
# archives, and the suite archives carry it alongside as LICENSE-<Name>.
plugin_license() {
   if [ -f "${here}/$1/LICENSE" ] && ! cmp -s "${here}/$1/LICENSE" "${here}/LICENSE"; then
      printf '%s\n' "${here}/$1/LICENSE"
   fi
}

copy_extra_licenses() {
   local d="$1" p extra
   for p in "${plugins[@]}"; do
      extra="$(plugin_license "$p")"
      if [ -n "$extra" ]; then
         cp "$extra" "${d}/LICENSE-$(project_name "$p")"
      fi
      if [ -f "${here}/${p}/COPYING" ]; then
         cp "${here}/${p}/COPYING" "${d}/COPYING-$(project_name "$p")"
      fi
   done
}

cp "${here}/README.md" "${here}/LICENSE" "$stage/"
copy_extra_licenses "$stage"

install_note "Audio Plugins ${version}" \
   "every <Name>/ folder in linux/" "every <Name>\\ folder in windows\\" \
   "every <Name>.vst3 folder in linux/" "every <Name>.vst3 folder in windows\\" \
   > "${stage}/INSTALL.txt"

for plugin in "${plugins[@]}"; do
   manual="$(manual_for "$plugin")"
   [ -f "$manual" ] || continue
   mkdir -p "${stage}/manuals"
   cp "$manual" "${stage}/manuals/"
done

build_info > "${stage}/BUILD-INFO.txt"

# ----------------------------------------------------------------------- pack
#
# One archive per plugin and operating system (the user asked on 2026-12-10
# for Linux, Windows and macOS as separate downloads), plus one for the whole
# suite with both systems, which stays local.
#
# Everything is a .zip, including the Linux builds. That is not the Unix habit,
# but a release nobody can publish is worse than one in the wrong format, and
# download managers commonly handle zip alone. Nothing is lost by it: zip records
# Unix permissions and a .clap is dlopen'd, which needs no execute bit. Pass
# --tarball to get .tar.gz alongside for anywhere that prefers it.
step="packing"
cd "$out_dir"

made=()

pack() {
   local dir="$1"
   if command -v zip >/dev/null 2>&1; then
      retire "${dir}.zip"; zip -qr "${dir}.zip" "$dir"; made+=("${dir}.zip")
   else
      echo "!!  zip not found: install it, or the release cannot be published" >&2
   fi
   if [ "$tarball" = 1 ]; then
      retire "${dir}.tar.gz"; tar czf "${dir}.tar.gz" "$dir"; made+=("${dir}.tar.gz")
   fi
   retire "$dir"
}

# --- one per plugin and operating system: <Name>-<version>-Linux.zip and
# -Windows.zip (the macOS one comes from the plugin's GitHub workflow)
all_targets=("${targets[@]}")
for plugin in "${plugins[@]}"; do
   name="$(project_name "$plugin")"
   pver="$(project_version "$plugin")"
   for os in "${all_targets[@]}"; do
      case "$os" in linux) label=Linux ;; windows) label=Windows ;; *) label="$os" ;; esac
      # Both formats: the <Name>/ folder holding the .clap and its presets, and
      # the <Name>.vst3 bundle beside it. Copying only the first is a silent
      # failure -- the archive still builds, it is just missing a format -- so
      # the VST3 is checked for below rather than left to the eye.
      [ -d "${stage}/${os}/${name}" ] || continue
      d="${name}-${pver}-${label}"
      retire "$d"; mkdir -p "$d"
      cp -r "${stage}/${os}/${name}" "${d}/"
      if [ -d "${stage}/${os}/${name}.vst3" ]; then
         cp -r "${stage}/${os}/${name}.vst3" "${d}/"
      elif [ "$build_vst3" = 1 ]; then
         echo "!!  ${name}: no ${os} VST3 in the staging tree" >&2
         exit 1
      fi
      own="$(plugin_license "$plugin")"
      cp "${own:-${here}/LICENSE}" "${d}/LICENSE"
      # A licence whose LICENSE refers to a full text kept beside it (ReSIDent's
      # GPL) ships that text too: the binaries may not go out without it.
      [ -f "${here}/${plugin}/COPYING" ] && cp "${here}/${plugin}/COPYING" "${d}/COPYING"
      [ -f "${here}/${plugin}/README.md" ] && cp "${here}/${plugin}/README.md" "${d}/"
      manual="$(manual_for "$plugin")"
      [ -f "$manual" ] && cp "$manual" "${d}/"
      # The install note describes only this archive's system.
      targets=("$os")
      install_note "${name} ${pver} for ${label}" \
         "the ${name} folder" "the ${name} folder" \
         "${name}.vst3" "${name}.vst3" "$name" > "${d}/INSTALL.txt"
      targets=("${all_targets[@]}")
      build_info > "${d}/BUILD-INFO.txt"
      pack "$d"
   done
done

# --- the whole suite, every plugin for both platforms. Kept out of pack()
# because the staging tree it names is also where BUILD-INFO.txt is read from
# below.
base="audio-plugins-${version}"
if command -v zip >/dev/null 2>&1; then
   retire "${base}.zip"; zip -qr "${base}.zip" "$base"; made+=("${base}.zip")
fi
if [ "$tarball" = 1 ]; then
   retire "${base}.tar.gz"; tar czf "${base}.tar.gz" "$base"; made+=("${base}.tar.gz")
fi
retire "$work"
made+=("${wclaps[@]}")

echo
echo "==> ${out_dir}"
for f in "${made[@]}"; do
   printf "    %-46s %s\n" "$f" "$(du -h "$f" | cut -f1)"
done
echo
cat "${stage}/BUILD-INFO.txt"
if [ -d "$retired" ]; then
   echo
   echo "    what this run replaced is in ${retired#"${here}"/} ($(du -sh "$retired" | cut -f1)); nothing was deleted"
fi
