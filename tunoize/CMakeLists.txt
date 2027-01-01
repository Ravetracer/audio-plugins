cmake_minimum_required(VERSION 3.16)
# std::filesystem; has to be set before project().
set(CMAKE_OSX_DEPLOYMENT_TARGET "10.15" CACHE STRING "Oldest macOS that can load the plugin")
project(Tunoize VERSION 0.1.0 LANGUAGES CXX)
if(APPLE)
   enable_language(OBJCXX) # src/gui/CocoaWindow.mm
endif()

# Tunoize builds as a CLAP and as a VST3, for Linux and Windows, and on macOS as
# an Audio Unit too (.github/workflows/tunoize-macos.yml, never here). It uses the
# shared library for its parameters and presets and has a window of its own
# (src/gui/), on window backends copied from Aurum.

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
   set(CMAKE_BUILD_TYPE Release CACHE STRING "Build type" FORCE)
endif()
if(NOT CMAKE_SYSTEM_NAME MATCHES "^(Linux|Windows|Darwin)$")
   message(FATAL_ERROR "Tunoize builds for Linux, Windows and macOS; it has no web window yet.")
endif()

option(TUNOIZE_BUILD_TOOLS "Build the offline render/verification host" ON)
option(TUNOIZE_BUILD_GUI "Build the plugin window (X11, win32 or Cocoa, with Cairo)" ON)
option(TUNOIZE_BUILD_VST3 "Also build a VST3 through the clap-wrapper" OFF)
option(TUNOIZE_BUILD_AUV2 "Also build an Audio Unit through the clap-wrapper (macOS)" OFF)
if(NOT APPLE)
   set(TUNOIZE_BUILD_AUV2 OFF)
endif()

if(CMAKE_INSTALL_PREFIX_INITIALIZED_TO_DEFAULT AND NOT CMAKE_CROSSCOMPILING)
   if(APPLE)
      set(CMAKE_INSTALL_PREFIX "$ENV{HOME}/Library/Audio/Plug-Ins/CLAP" CACHE PATH "Install prefix" FORCE)
   else()
      set(CMAKE_INSTALL_PREFIX "$ENV{HOME}/.clap" CACHE PATH "Install prefix" FORCE)
   endif()
endif()

get_filename_component(PLUGINCORE_SHARED_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../shared" ABSOLUTE)

set(CLAP_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../CLAP/clap/include"
   CACHE PATH "Directory containing clap/clap.h")
if(NOT EXISTS "${CLAP_INCLUDE_DIR}/clap/clap.h")
   message(FATAL_ERROR "No clap/clap.h. Configure with -DCLAP_INCLUDE_DIR=/path/to/clap/include")
endif()

# mingw's runtime linked in, so nothing but Windows itself is needed.
set(TUNOIZE_STATIC_RUNTIME "")
if(WIN32)
   set(TUNOIZE_STATIC_RUNTIME "-static-libgcc" "-static-libstdc++"
      "-Wl,-Bstatic,--whole-archive" "-lwinpthread" "-Wl,--no-whole-archive,-Bdynamic")
endif()

# -------------------------------------------------------- embedded preset table
set(TUNOIZE_PRESET_DIR "${CMAKE_CURRENT_SOURCE_DIR}/presets")
file(GLOB TUNOIZE_PRESET_FILES CONFIGURE_DEPENDS "${TUNOIZE_PRESET_DIR}/*.tunoize")
set(TUNOIZE_GENERATED_HEADER "${CMAKE_CURRENT_BINARY_DIR}/generated/presets_generated.h")
add_custom_command(
   OUTPUT "${TUNOIZE_GENERATED_HEADER}"
   COMMAND "${CMAKE_COMMAND}"
      -DPRESET_DIR=${TUNOIZE_PRESET_DIR}
      -DOUTPUT=${TUNOIZE_GENERATED_HEADER}
      -DNAMESPACE=tunoize
      -DPRESET_EXT=tunoize
      -P "${PLUGINCORE_SHARED_DIR}/cmake/embed_presets.cmake"
   DEPENDS ${TUNOIZE_PRESET_FILES} "${PLUGINCORE_SHARED_DIR}/cmake/embed_presets.cmake"
   COMMENT "Embedding the factory presets"
   VERBATIM
)
add_custom_target(tunoize_presets DEPENDS "${TUNOIZE_GENERATED_HEADER}")

# ------------------------------------------------------------------- gui deps
if(TUNOIZE_BUILD_GUI)
   if(WIN32)
      set(TUNOIZE_WIN_CAIRO "${CMAKE_CURRENT_SOURCE_DIR}/../winbuild/cairo-mingw"
         CACHE PATH "Cross-built static Cairo (setup-winbuild.sh)")
      if(NOT EXISTS "${TUNOIZE_WIN_CAIRO}/lib/libcairo.a")
         # Not an error: release.sh --windows-no-gui relies on it.
         set(TUNOIZE_BUILD_GUI OFF)
         message(WARNING "Tunoize: no Windows Cairo at TUNOIZE_WIN_CAIRO, building without a window")
      endif()
      set(PLUGINCORE_GUI_INCLUDE_DIRS "${TUNOIZE_WIN_CAIRO}/include" "${TUNOIZE_WIN_CAIRO}/include/cairo")
      set(PLUGINCORE_GUI_LIBRARY_DIRS "${TUNOIZE_WIN_CAIRO}/lib")
      set(PLUGINCORE_GUI_LIBRARIES cairo pixman-1 gdi32 msimg32 user32 ole32 uuid shell32)
      set(PLUGINCORE_GUI_DEFINES CAIRO_WIN32_STATIC_BUILD)
      set(TUNOIZE_WINDOW src/gui/Win32Window.cpp)
   elseif(APPLE)
      # Static and universal, never Homebrew's. A hard failure: no release path
      # builds a Mac plugin without a window.
      set(TUNOIZE_MAC_CAIRO "${CMAKE_CURRENT_SOURCE_DIR}/../macbuild/cairo-macos"
         CACHE PATH "Static Cairo for macOS (shared/cmake/build-macos-cairo.sh)")
      if(NOT EXISTS "${TUNOIZE_MAC_CAIRO}/lib/libcairo.a")
         message(FATAL_ERROR "Tunoize: no macOS Cairo at TUNOIZE_MAC_CAIRO=${TUNOIZE_MAC_CAIRO}")
      endif()
      set(PLUGINCORE_GUI_INCLUDE_DIRS "${TUNOIZE_MAC_CAIRO}/include" "${TUNOIZE_MAC_CAIRO}/include/cairo")
      set(PLUGINCORE_GUI_LIBRARIES
         "${TUNOIZE_MAC_CAIRO}/lib/libcairo.a" "${TUNOIZE_MAC_CAIRO}/lib/libpixman-1.a"
         "-framework Cocoa" "-framework CoreGraphics" "-framework CoreText"
         "-framework CoreFoundation" "-framework ApplicationServices")
      set(TUNOIZE_WINDOW src/gui/CocoaWindow.mm)
      # Every retain in it has its release written out.
      set_source_files_properties(src/gui/CocoaWindow.mm PROPERTIES COMPILE_OPTIONS "-fno-objc-arc")
   else()
      find_package(PkgConfig REQUIRED)
      pkg_check_modules(TUNOIZE_GUI_DEPS x11 cairo)
      if(NOT TUNOIZE_GUI_DEPS_FOUND)
         set(TUNOIZE_BUILD_GUI OFF)
         message(WARNING "Tunoize: x11/cairo not found, building without a window")
      endif()
      set(PLUGINCORE_GUI_INCLUDE_DIRS ${TUNOIZE_GUI_DEPS_INCLUDE_DIRS})
      set(PLUGINCORE_GUI_LIBRARY_DIRS ${TUNOIZE_GUI_DEPS_LIBRARY_DIRS})
      set(PLUGINCORE_GUI_LIBRARIES ${TUNOIZE_GUI_DEPS_LIBRARIES})
      set(TUNOIZE_WINDOW src/gui/X11Window.cpp)
   endif()
endif()
set(PLUGINCORE_WITH_GUI ${TUNOIZE_BUILD_GUI})
set(PLUGINCORE_SHARED_WINDOW OFF) # the window is this plugin's own
add_subdirectory("${PLUGINCORE_SHARED_DIR}" plugincore-shared)

# --------------------------------------------------------- the implementation
add_library(Tunoize-impl STATIC
   src/plugin.cpp
   src/preset_provider.cpp
   src/preset.cpp
   src/presetlibrary.cpp
   src/params.cpp
   src/dsp/dial.cpp
   src/dsp/engine.cpp
   "${TUNOIZE_GENERATED_HEADER}"
)
add_dependencies(Tunoize-impl tunoize_presets)
if(TUNOIZE_BUILD_GUI)
   target_sources(Tunoize-impl PRIVATE src/gui/Editor.cpp ${TUNOIZE_WINDOW})
   target_compile_definitions(Tunoize-impl PRIVATE TUNOIZE_WITH_GUI)
endif()
target_link_libraries(Tunoize-impl PUBLIC plugincore::shared ${CMAKE_DL_LIBS})
target_include_directories(Tunoize-impl PUBLIC
   "${CMAKE_CURRENT_SOURCE_DIR}/src" "${CMAKE_CURRENT_BINARY_DIR}/generated")
# Not -ffast-math: on x86 GCC it changes the FPU mode of the whole host process.
target_compile_options(Tunoize-impl PRIVATE -Wall -Wextra -fvisibility=hidden -fno-math-errno)
target_compile_definitions(Tunoize-impl PRIVATE TUNOIZE_CMAKE_VERSION="${PROJECT_VERSION}")

# --------------------------------------------------------------- the CLAP module
add_library(Tunoize MODULE src/entry.cpp)
target_link_libraries(Tunoize PRIVATE Tunoize-impl)
target_compile_options(Tunoize PRIVATE -Wall -Wextra -fvisibility=hidden)
if(WIN32)
   target_link_options(Tunoize PRIVATE
      "-Wl,--exclude-all-symbols" "-Wl,--no-undefined" ${TUNOIZE_STATIC_RUNTIME})
elseif(APPLE)
   target_link_options(Tunoize PRIVATE "-Wl,-exported_symbol,_clap_entry")
else()
   target_link_options(Tunoize PRIVATE
      "-Wl,--version-script=${PLUGINCORE_SHARED_DIR}/cmake/clap_entry.version" "-Wl,--no-undefined")
endif()
if(APPLE)
   # A bundle, Tunoize.clap/Contents/MacOS/Tunoize.
   set_target_properties(Tunoize PROPERTIES
      BUNDLE TRUE
      BUNDLE_EXTENSION clap
      LIBRARY_OUTPUT_NAME "Tunoize"
      MACOSX_BUNDLE_GUI_IDENTIFIER "de.ravetracer.tunoize"
      MACOSX_BUNDLE_BUNDLE_NAME "Tunoize"
      MACOSX_BUNDLE_BUNDLE_VERSION "${PROJECT_VERSION}"
      MACOSX_BUNDLE_SHORT_VERSION_STRING "${PROJECT_VERSION}")
else()
   set_target_properties(Tunoize PROPERTIES PREFIX "" OUTPUT_NAME "Tunoize" SUFFIX ".clap")
endif()

# ------------------------------------------------------------- offline test host
if(TUNOIZE_BUILD_TOOLS)
   add_executable(tunoize-render tools/render.cpp)
   target_link_libraries(tunoize-render PRIVATE Tunoize-impl)
   target_compile_options(tunoize-render PRIVATE -Wall -Wextra)
   target_link_options(tunoize-render PRIVATE ${TUNOIZE_STATIC_RUNTIME})

   if(TUNOIZE_BUILD_GUI)
      add_executable(tunoize-snapshot tools/snapshot.cpp)
      target_link_libraries(tunoize-snapshot PRIVATE Tunoize-impl)
      target_compile_options(tunoize-snapshot PRIVATE -Wall -Wextra)
      target_link_options(tunoize-snapshot PRIVATE ${TUNOIZE_STATIC_RUNTIME})
      if(NOT WIN32 AND NOT APPLE)
         add_executable(tunoize-guihost tools/guihost.cpp)
         target_link_libraries(tunoize-guihost PRIVATE Tunoize-impl)
         target_compile_options(tunoize-guihost PRIVATE -Wall -Wextra)
      endif()
   endif()
endif()

# ------------------------------------------------------ VST3 and Audio Unit
if(TUNOIZE_BUILD_VST3 OR TUNOIZE_BUILD_AUV2)
   get_filename_component(TUNOIZE_CLAP_DIR "${CLAP_INCLUDE_DIR}/../.." ABSOLUTE)
   set(TUNOIZE_WRAPPER_DIR "${TUNOIZE_CLAP_DIR}/clap-wrapper" CACHE PATH "clap-wrapper checkout")
   set(TUNOIZE_VST3_SDK_DIR "${TUNOIZE_CLAP_DIR}/vst3sdk" CACHE PATH "VST3 SDK checkout")
   if(NOT EXISTS "${TUNOIZE_WRAPPER_DIR}/cmake/wrap_vst3.cmake")
      message(FATAL_ERROR "Tunoize: no clap-wrapper at ${TUNOIZE_WRAPPER_DIR}")
   endif()
   if(TUNOIZE_BUILD_VST3 AND NOT EXISTS "${TUNOIZE_VST3_SDK_DIR}/public.sdk/source/main/pluginfactory.cpp")
      message(FATAL_ERROR "Tunoize: no VST3 SDK at ${TUNOIZE_VST3_SDK_DIR}")
   endif()
   set(CLAP_SDK_ROOT "${TUNOIZE_CLAP_DIR}/clap" CACHE PATH "" FORCE)
   set(VST3_SDK_ROOT "${TUNOIZE_VST3_SDK_DIR}" CACHE PATH "" FORCE)
   set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES FALSE CACHE BOOL "" FORCE)
   set(CLAP_WRAPPER_OUTPUT_NAME "Tunoize" CACHE STRING "" FORCE)
   set(CLAP_WRAPPER_BUILD_TESTS FALSE CACHE BOOL "" FORCE)
   if(TUNOIZE_BUILD_AUV2)
      set(AUDIOUNIT_SDK_ROOT "${TUNOIZE_CLAP_DIR}/AudioUnitSDK" CACHE PATH "Apple's AudioUnitSDK checkout")
      if(NOT EXISTS "${AUDIOUNIT_SDK_ROOT}/src/AudioUnitSDK")
         message(FATAL_ERROR "Tunoize: no AudioUnitSDK at ${AUDIOUNIT_SDK_ROOT}")
      endif()
   endif()
   add_subdirectory("${TUNOIZE_WRAPPER_DIR}" clap-wrapper EXCLUDE_FROM_ALL)
endif()

if(TUNOIZE_BUILD_VST3)
   set(TUNOIZE_VST3_ASSET_DIR "${CMAKE_BINARY_DIR}/vst3")
   add_library(Tunoize-vst3 MODULE src/entry.cpp)
   target_link_libraries(Tunoize-vst3 PRIVATE Tunoize-impl)
   target_compile_options(Tunoize-vst3 PRIVATE -Wall -Wextra)
   target_add_vst3_wrapper(
      TARGET Tunoize-vst3
      OUTPUT_NAME "Tunoize"
      BUNDLE_IDENTIFIER "de.ravetracer.tunoize.vst3"
      BUNDLE_VERSION "${PROJECT_VERSION}"
      ASSET_OUTPUT_DIRECTORY "${TUNOIZE_VST3_ASSET_DIR}"
   )
   if(WIN32)
      # Without it mingw names the module libTunoize.vst3, which no host loads.
      set_target_properties(Tunoize-vst3 PROPERTIES PREFIX "")
      target_link_options(Tunoize-vst3 PRIVATE "-Wl,--no-undefined" ${TUNOIZE_STATIC_RUNTIME})
   endif()
endif()

if(TUNOIZE_BUILD_AUV2)
   # A plain effect: it takes no MIDI. The codes are for good, AU hosts keep
   # projects by them.
   add_library(Tunoize-auv2 MODULE src/entry.cpp)
   target_link_libraries(Tunoize-auv2 PRIVATE Tunoize-impl)
   target_compile_options(Tunoize-auv2 PRIVATE -Wall -Wextra)
   target_add_auv2_wrapper(
      TARGET Tunoize-auv2
      OUTPUT_NAME "Tunoize"
      BUNDLE_IDENTIFIER "de.ravetracer.tunoize.auv2"
      BUNDLE_VERSION "${PROJECT_VERSION}"
      MANUFACTURER_NAME "Ravetracer"
      MANUFACTURER_CODE "Rvtr"
      SUBTYPE_CODE "Tunz"
      INSTRUMENT_TYPE "aufx"
   )
endif()

# ---------------------------------------------------------------------- install
install(TARGETS Tunoize LIBRARY DESTINATION "Tunoize")
install(FILES ${TUNOIZE_PRESET_FILES} DESTINATION "Tunoize/presets")
