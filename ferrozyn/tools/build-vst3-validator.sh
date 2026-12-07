#!/bin/sh
# Builds the VST3 SDK validator into build-vst3sdk/ by compiling its sources
# directly: the vst3sdk checkout in CLAP/ has no cmake submodule.
# --windows cross-builds validator.exe with mingw instead (run it under wine).
set -e
CXX=g++; EXE=validator; MOD=module_win32; LIBS="-ldl -lpthread"; OBJ=obj
if [ "$1" = "--windows" ]; then
   CXX=x86_64-w64-mingw32-g++-posix; EXE=validator.exe; MOD=module_linux; OBJ=obj-win
   LIBS="-municode -static -lole32 -luuid -lshell32 -lshlwapi"
fi
SDK=$(cd "$(dirname "$0")/../../CLAP/vst3sdk" && pwd)
OUT=$(cd "$(dirname "$0")/.." && pwd)/build-vst3sdk; mkdir -p "$OUT"
cd "$SDK"
V=public.sdk/samples/vst-hosting/validator
SRC=$(grep -o '${SDK_ROOT}[^ )]*\.cpp' $V/CMakeLists.txt | sed 's#${SDK_ROOT}/##' | grep -v $MOD)
SRC="$SRC $V/source/main.cpp $V/source/usediids.cpp $V/source/validator.cpp"
SRC="$SRC public.sdk/source/vst/hosting/module.cpp public.sdk/source/vst/hosting/hostclasses.cpp
 public.sdk/source/vst/hosting/pluginterfacesupport.cpp public.sdk/source/vst/hosting/processdata.cpp
 public.sdk/source/vst/hosting/eventlist.cpp public.sdk/source/vst/hosting/parameterchanges.cpp
 public.sdk/source/vst/hosting/connectionproxy.cpp public.sdk/source/vst/vstinitiids.cpp
 public.sdk/source/vst/utility/stringconvert.cpp public.sdk/source/common/commoniids.cpp
 public.sdk/source/common/commonstringconvert.cpp public.sdk/source/common/threadchecker_$( [ $MOD = module_linux ] && echo win32 || echo linux ).cpp
 public.sdk/source/common/readfile.cpp public.sdk/source/vst/vstpresetfile.cpp
 base/source/*.cpp base/thread/source/*.cpp pluginterfaces/base/*.cpp"
mkdir -p "$OUT/$OBJ"
for f in $SRC; do
  o="$OUT/$OBJ/$(echo $f | tr / _).o"
  [ "$o" -nt "$f" ] || echo "$f"
done | xargs -r -P"$(nproc)" -I{} sh -c "$CXX -std=c++17 -O1 -DRELEASE=1 -I. -c {} -o \"$OUT/$OBJ/\$(echo {} | tr / _).o\""
objs=$(for f in $SRC; do echo "$OUT/$OBJ/$(echo $f | tr / _).o"; done)
$CXX -o "$OUT/$EXE" $objs $LIBS
echo "built $OUT/$EXE"
