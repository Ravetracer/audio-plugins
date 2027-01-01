#pragma once

#include <string>

#include "params.h"
#include "plugincore/preset.h"

namespace tunoize {

using namespace plugincore;

constexpr char kPluginId[] = "de.ravetracer.tunoize";
constexpr char kPluginName[] = "Tunoize";
constexpr char kPluginDirName[] = "Tunoize"; // everything on disk
constexpr char kPluginVendor[] = "Ravetracer";
constexpr char kPluginVersion[] = "0.1.0";

#ifdef TUNOIZE_CMAKE_VERSION
constexpr bool sameString(const char *a, const char *b) {
   return *a == *b && (*a == '\0' || sameString(a + 1, b + 1));
}
static_assert(sameString(kPluginVersion, TUNOIZE_CMAKE_VERSION),
              "kPluginVersion and the CMake project() version disagree");
#endif

constexpr char kPluginUrl[] = "https://github.com/Ravetracer/audio-plugins";
constexpr char kPluginDescription[] =
   "A radio to put a track on: scrub along an AM, short wave, FM or digital dial through static, "
   "whistles, Morse and data, and hear the track only where its stations are.";

constexpr char kPresetExtension[] = "tunoize";
constexpr char kProviderId[] = "de.ravetracer.tunoize.preset-provider";

const PresetContext &presetContext();
std::string userPresetDir();
bool parsePreset(const char *text, size_t length, PresetData &out, std::string &error);
bool parsePresetFile(const std::string &path, PresetData &out, std::string &error);
std::string formatPreset(const PresetData &preset);

} // namespace tunoize
