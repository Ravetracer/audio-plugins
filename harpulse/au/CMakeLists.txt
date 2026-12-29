# Harpulse as an Audio Unit, for Logic Pro and other hosts that load nothing else.
#
# AURA makes no Audio Units. free-audio's clap-wrapper does, from a finished CLAP: the
# component holds Harpulse.clap and hands on what the host asks. macOS only; built by
# au/build.sh.
#
# The type is aumi, a MIDI processor, which Logic offers as a MIDI FX before the
# instrument. Type, subtype and manufacturer are permanent: saved songs name them.
cmake_minimum_required(VERSION 3.21)
project(HarpulseAU LANGUAGES C CXX OBJC OBJCXX)

foreach(needed HARPULSE_CLAP HARPULSE_VERSION HARPULSE_SDKS)
   if(NOT ${needed})
      message(FATAL_ERROR "${needed} is not set")
   endif()
endforeach()

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CLAP_SDK_ROOT "${HARPULSE_SDKS}/clap" CACHE PATH "" FORCE)
set(AUDIOUNIT_SDK_ROOT "${HARPULSE_SDKS}/AudioUnitSDK" CACHE PATH "" FORCE)
set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES OFF CACHE BOOL "" FORCE)
add_subdirectory("${HARPULSE_SDKS}/clap-wrapper" clap-wrapper EXCLUDE_FROM_ALL)

add_library(harpulse_au MODULE)
target_add_auv2_wrapper(
   TARGET harpulse_au
   OUTPUT_NAME Harpulse
   BUNDLE_IDENTIFIER de.ravetracer.harpulse.au
   BUNDLE_VERSION "${HARPULSE_VERSION}"
   MANUFACTURER_NAME Ravetracer
   MANUFACTURER_CODE Rvtr
   SUBTYPE_CODE Hrpl
   INSTRUMENT_TYPE aumi
   MACOS_EMBEDDED_CLAP_LOCATION "${HARPULSE_CLAP}")
