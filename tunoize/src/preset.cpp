#include "tunoize.h"

namespace tunoize {

const PresetContext &presetContext() {
   static const PresetContext ctx{kPluginDirName, kPresetExtension, paramTable(), kNumParams};
   return ctx;
}

std::string userPresetDir() { return plugincore::userPresetDir(presetContext()); }

bool parsePreset(const char *text, size_t length, PresetData &out, std::string &error) {
   return plugincore::parsePreset(presetContext(), text, length, out, error);
}

bool parsePresetFile(const std::string &path, PresetData &out, std::string &error) {
   return plugincore::parsePresetFile(presetContext(), path, out, error);
}

std::string formatPreset(const PresetData &preset) {
   return plugincore::formatPreset(presetContext(), preset);
}

} // namespace tunoize
