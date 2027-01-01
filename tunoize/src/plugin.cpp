// The CLAP side of Tunoize: parameters, state, presets, ports and the window's
// host glue. The radio itself is dsp/engine.

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#include <clap/clap.h>

#include "dsp/engine.h"
#include "entry.h"
#include "factories.h"
#include "params.h"
#include "plugincore/dsp/denormals.h"
#include "presetlibrary.h"
#include "presets_generated.h"
#include "tunoize.h"

#ifdef TUNOIZE_WITH_GUI
#   include <chrono>
#   include <thread>
#   if defined(__APPLE__)
#      include <CoreFoundation/CoreFoundation.h>
#   endif

#   include "gui/gui.h"
#endif

namespace tunoize {

namespace {

const char *const kFeatures[] = {CLAP_PLUGIN_FEATURE_AUDIO_EFFECT, CLAP_PLUGIN_FEATURE_STEREO,
                                 CLAP_PLUGIN_FEATURE_FILTER, "effect", "lo-fi", nullptr};

const clap_plugin_descriptor_t kDescriptor = {
   CLAP_VERSION_INIT,  kPluginId,  kPluginName, kPluginVendor,
   kPluginUrl,         kPluginUrl, kPluginUrl,  kPluginVersion,
   kPluginDescription, kFeatures,
};

constexpr uint32_t kStateMagic = 0x5A4E5554u; // 'TUNZ', little-endian
constexpr uint32_t kStateVersion = 1;         // header, then (id, value) pairs

double clampv(double v, double lo, double hi) { return v < lo ? lo : (v > hi ? hi : v); }

} // namespace

class TunoizePlugin final
#ifdef TUNOIZE_WITH_GUI
   : public GuiDelegate,
     public RadioView
#endif
{
public:
   explicit TunoizePlugin(const clap_host_t *host) : mHost(host) {
      for (uint32_t i = 0; i < kNumParams; ++i) {
         mValues[i].store(paramTable()[i].def, std::memory_order_relaxed);
         mMods[i].store(0.0, std::memory_order_relaxed);
      }
      mPlugin.desc = &kDescriptor;
      mPlugin.plugin_data = this;
      mPlugin.init = [](const clap_plugin_t *) { return true; };
      mPlugin.destroy = [](const clap_plugin_t *p) { delete self(p); };
      mPlugin.activate = [](const clap_plugin_t *p, double sr, uint32_t, uint32_t) {
         self(p)->mSampleRate = sr;
         self(p)->syncEngine();
         self(p)->mEngine.prepare(sr);
         return true;
      };
      mPlugin.deactivate = [](const clap_plugin_t *) {};
      mPlugin.start_processing = [](const clap_plugin_t *) { return true; };
      mPlugin.stop_processing = [](const clap_plugin_t *) {};
      mPlugin.reset = [](const clap_plugin_t *p) { self(p)->mEngine.reset(); };
      mPlugin.process = [](const clap_plugin_t *p, const clap_process_t *pr) {
         return self(p)->process(pr);
      };
      mPlugin.get_extension = [](const clap_plugin_t *p, const char *id) {
         return self(p)->getExtension(id);
      };
      mPlugin.on_main_thread = [](const clap_plugin_t *p) {
         // Another band, another scale: Tune and its frequency read differently.
         if (self(p)->mTextStale.exchange(false))
            self(p)->rescan(CLAP_PARAM_RESCAN_TEXT);
      };
   }

#ifdef TUNOIZE_WITH_GUI
   ~TunoizePlugin() override {
      stopGuiClock();
      delete mGui;
   }
#endif

   const clap_plugin_t *clapPlugin() const { return &mPlugin; }

private:
   static TunoizePlugin *self(const clap_plugin_t *p) {
      return static_cast<TunoizePlugin *>(p->plugin_data);
   }

   // ------------------------------------------------------------------ params

   double rawValue(uint32_t id) const {
      return id < kNumParams ? mValues[id].load(std::memory_order_relaxed) : 0.0;
   }

   // With the host's modulation on top, as the engine hears it.
   float real(uint32_t id) const {
      const ParamDesc &d = paramTable()[id];
      const double raw = rawValue(id) + mMods[id].load(std::memory_order_relaxed);
      return static_cast<float>(paramToReal(d, clampv(raw, d.min, d.max)));
   }
   int choice(uint32_t id) const { return static_cast<int>(std::floor(real(id) + 0.5f)); }
   int currentBand() const { return static_cast<int>(rawValue(kParamBand) + 0.5); }

   void syncEngine() {
      auto gain = [&](uint32_t id) { return std::pow(10.0f, real(id) / 20.0f); };
      EngineParams p;
      p.tune = real(kParamTune);
      p.band = choice(kParamBand);
      p.mix = real(kParamMix);
      p.musicGain = gain(kParamMusic);
      p.outputGain = gain(kParamOutput);
      p.flywheelSec = real(kParamFlywheel) * 0.001f;
      p.scanMode = choice(kParamScanMode);
      p.scanSync = choice(kParamScanSync);
      p.scanSec = real(kParamScanTime);
      p.scanRange = real(kParamScanRange);
      p.selectivity = real(kParamSelectivity);
      p.interference = real(kParamInterference);
      p.fading = real(kParamFading);
      for (uint32_t i = 0; i < kNumNoises; ++i)
         p.noise[i] = real(kParamStatic + i);
      p.bandwidth = real(kParamBandwidth);
      p.stereo = real(kParamStereo);
      p.drive = real(kParamDrive);
      p.speaker = choice(kParamSpeaker);
      p.seed = static_cast<uint32_t>(choice(kParamSeed));
      p.idleNoise = choice(kParamIdle) != 0;
      for (int s = 0; s < kNumStations; ++s) {
         p.stations[s].pos = real(stationPosParam(s));
         p.stations[s].width = real(stationWidthParam(s)) * 0.01f;
         p.stations[s].level = real(stationLevelParam(s));
      }
      mEngine.setParams(p);
   }

   static uint32_t paramsCount(const clap_plugin_t *) { return kNumParams; }

   static bool paramsGetInfo(const clap_plugin_t *, uint32_t index, clap_param_info_t *info) {
      if (index >= kNumParams)
         return false;
      const ParamDesc &d = paramTable()[index];
      std::memset(info, 0, sizeof(*info));
      info->id = d.id;
      info->flags = CLAP_PARAM_IS_AUTOMATABLE;
      if (d.kind == ParamKind::Stepped || d.kind == ParamKind::Enum)
         info->flags |= CLAP_PARAM_IS_STEPPED;
      else
         info->flags |= CLAP_PARAM_IS_MODULATABLE;
      if (d.kind == ParamKind::Enum)
         info->flags |= CLAP_PARAM_IS_ENUM;
      info->min_value = d.min;
      info->max_value = d.max;
      info->default_value = d.def;
      std::snprintf(info->name, sizeof(info->name), "%s", d.name);
      std::snprintf(info->module, sizeof(info->module), "%s", d.module);
      return true;
   }

   static bool paramsGetValue(const clap_plugin_t *p, clap_id id, double *out) {
      if (!out || id >= kNumParams)
         return false;
      *out = self(p)->rawValue(id);
      return true;
   }

   static bool paramsValueToText(const clap_plugin_t *p, clap_id id, double value, char *out,
                                 uint32_t size) {
      const ParamDesc *d = paramById(id);
      if (!d || !out || size == 0)
         return false;
      if (id == kParamTune) {
         formatFrequency(self(p)->currentBand(), clampv(value, 0.0, 1.0), out, size);
         return true;
      }
      return paramValueToText(*d, value, out, size);
   }

   static bool paramsTextToValue(const clap_plugin_t *p, clap_id id, const char *text, double *out) {
      const ParamDesc *d = paramById(id);
      if (!d || !text || !out)
         return false;
      if (id == kParamTune && !std::strchr(text, '%')) {
         char *end = nullptr;
         const double f = std::strtod(text, &end);
         if (end == text)
            return false;
         *out = dialPosition(self(p)->currentBand(), f);
         return true;
      }
      return paramTextToValue(*d, text, out);
   }

   static void paramsFlush(const clap_plugin_t *p, const clap_input_events_t *in,
                           const clap_output_events_t *out) {
      TunoizePlugin *plug = self(p);
      const uint32_t n = in ? in->size(in) : 0;
      for (uint32_t i = 0; i < n; ++i)
         plug->handleEvent(in->get(in, i));
      plug->drainGuiEdits(out);
   }

   void handleEvent(const clap_event_header_t *ev) {
      if (!ev || ev->space_id != CLAP_CORE_EVENT_SPACE_ID)
         return;
      if (ev->type == CLAP_EVENT_PARAM_VALUE) {
         const auto *e = reinterpret_cast<const clap_event_param_value_t *>(ev);
         if (e->param_id < kNumParams)
            setRaw(e->param_id, e->value);
      } else if (ev->type == CLAP_EVENT_PARAM_MOD) {
         const auto *e = reinterpret_cast<const clap_event_param_mod_t *>(ev);
         if (e->param_id < kNumParams && std::isfinite(e->amount)) {
            mMods[e->param_id].store(e->amount, std::memory_order_relaxed);
            mParamsDirty.store(true, std::memory_order_release);
         }
      }
   }

   void setRaw(uint32_t id, double value) {
      if (!std::isfinite(value))
         return;
      const ParamDesc &d = paramTable()[id];
      const double before = mValues[id].exchange(clampv(value, d.min, d.max));
      mParamsDirty.store(true, std::memory_order_release);
      if (before == value)
         return;
      // Turning the dial is playing the radio, not changing the preset.
      if (id != kParamTune && id != kParamMix)
         mPresetEdited.store(true);
      if (id == kParamBand)
         bandChanged();
   }

   void bandChanged() {
      mTextStale.store(true);
      if (mHost && mHost->request_callback)
         mHost->request_callback(mHost);
   }

   // ---------------------------------------------------------------- gui edits
   //
   // The window posts its edits into this single-producer queue, and the next
   // process() or flush() turns them into events the host can record.

   enum class EditKind : uint8_t { GestureBegin, Value, GestureEnd };
   struct ParamEdit {
      uint32_t id;
      double value;
      EditKind kind;
   };
   static constexpr uint32_t kEditQueueSize = 512;

   void pushGuiEdit(uint32_t id, double value, EditKind kind) {
      const uint32_t write = mEditWrite.load(std::memory_order_relaxed);
      if (write - mEditRead.load(std::memory_order_acquire) >= kEditQueueSize)
         return;
      mEditQueue[write & (kEditQueueSize - 1)] = {id, value, kind};
      mEditWrite.store(write + 1, std::memory_order_release);
      const auto *params = hostExtension<clap_host_params_t>(CLAP_EXT_PARAMS);
      if (params && params->request_flush)
         params->request_flush(mHost);
   }

   void drainGuiEdits(const clap_output_events_t *out) {
      if (!out)
         return;
      uint32_t read = mEditRead.load(std::memory_order_relaxed);
      const uint32_t write = mEditWrite.load(std::memory_order_acquire);
      for (; read != write; ++read) {
         const ParamEdit &e = mEditQueue[read & (kEditQueueSize - 1)];
         if (e.kind == EditKind::Value) {
            clap_event_param_value_t v{};
            v.header.size = sizeof(v);
            v.header.type = CLAP_EVENT_PARAM_VALUE;
            v.param_id = e.id;
            v.note_id = -1;
            v.port_index = v.channel = v.key = -1;
            v.value = e.value;
            out->try_push(out, &v.header);
         } else {
            clap_event_param_gesture_t g{};
            g.header.size = sizeof(g);
            g.header.type = e.kind == EditKind::GestureBegin ? CLAP_EVENT_PARAM_GESTURE_BEGIN
                                                             : CLAP_EVENT_PARAM_GESTURE_END;
            g.param_id = e.id;
            out->try_push(out, &g.header);
         }
      }
      mEditRead.store(read, std::memory_order_release);
   }

   // ------------------------------------------------------------------- state

   static bool stateSave(const clap_plugin_t *p, const clap_ostream_t *stream) {
      std::string blob;
      auto put = [&](const void *data, size_t bytes) {
         blob.append(static_cast<const char *>(data), bytes);
      };
      const uint32_t header[3] = {kStateMagic, kStateVersion, kNumParams};
      put(header, sizeof(header));
      for (uint32_t i = 0; i < kNumParams; ++i) {
         const double v = self(p)->rawValue(i);
         put(&i, sizeof(i));
         put(&v, sizeof(v));
      }
      for (size_t written = 0; written < blob.size();) {
         const int64_t n = stream->write(stream, blob.data() + written, blob.size() - written);
         if (n <= 0)
            return false;
         written += static_cast<size_t>(n);
      }
      return true;
   }

   static bool readExactly(const clap_istream_t *stream, void *dst, size_t bytes) {
      for (size_t got = 0; got < bytes;) {
         const int64_t n = stream->read(stream, static_cast<char *>(dst) + got, bytes - got);
         if (n <= 0)
            return false;
         got += static_cast<size_t>(n);
      }
      return true;
   }

   static bool stateLoad(const clap_plugin_t *p, const clap_istream_t *stream) {
      uint32_t header[3] = {};
      if (!readExactly(stream, header, sizeof(header)) || header[0] != kStateMagic ||
          header[1] > kStateVersion || header[2] > 4096)
         return false;
      // Read it all before anything is changed: a broken state changes nothing.
      std::vector<std::pair<uint32_t, double>> values;
      for (uint32_t i = 0; i < header[2]; ++i) {
         uint32_t id = 0;
         double value = 0.0;
         if (!readExactly(stream, &id, sizeof(id)) || !readExactly(stream, &value, sizeof(value)))
            return false;
         values.emplace_back(id, value);
      }
      self(p)->applyValues(values);
      return true;
   }

   // Everything not mentioned goes back to its default.
   void applyValues(const std::vector<std::pair<uint32_t, double>> &values) {
      for (uint32_t i = 0; i < kNumParams; ++i)
         mValues[i].store(paramTable()[i].def, std::memory_order_relaxed);
      for (const auto &kv : values) {
         const ParamDesc *d = paramById(kv.first);
         if (d && std::isfinite(kv.second))
            mValues[kv.first].store(clampv(kv.second, d->min, d->max), std::memory_order_relaxed);
      }
      mParamsDirty.store(true, std::memory_order_release);
      rescan(CLAP_PARAM_RESCAN_VALUES | CLAP_PARAM_RESCAN_TEXT);
   }

   template <typename T> const T *hostExtension(const char *id) const {
      return mHost ? static_cast<const T *>(mHost->get_extension(mHost, id)) : nullptr;
   }

   void rescan(clap_param_rescan_flags flags) {
      const auto *params = hostExtension<clap_host_params_t>(CLAP_EXT_PARAMS);
      if (params && params->rescan)
         params->rescan(mHost, flags);
   }

   // -------------------------------------------------------------- preset load

   const clap_host_preset_load_t *hostPresetLoad() const {
      const auto *ext = hostExtension<clap_host_preset_load_t>(CLAP_EXT_PRESET_LOAD);
      return ext ? ext : hostExtension<clap_host_preset_load_t>(CLAP_EXT_PRESET_LOAD_COMPAT);
   }

   static bool presetLoadFromLocation(const clap_plugin_t *p, uint32_t kind, const char *location,
                                      const char *loadKey) {
      TunoizePlugin *plug = self(p);
      PresetData preset;
      std::string error;
      bool ok = false;
      if (kind == CLAP_PRESET_DISCOVERY_LOCATION_FILE) {
         error = "missing preset path";
         ok = location && location[0] && parsePresetFile(location, preset, error);
      } else if (kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN) {
         error = std::string("unknown built-in preset '") + (loadKey ? loadKey : "") + "'";
         for (unsigned i = 0; i < kNumBuiltinPresets && !ok; ++i)
            if (loadKey && std::strcmp(kBuiltinPresets[i].loadKey, loadKey) == 0) {
               ok = parsePreset(kBuiltinPresets[i].text, std::strlen(kBuiltinPresets[i].text), preset,
                                error);
               break;
            }
      } else {
         error = "unsupported location kind";
      }
      const clap_host_preset_load_t *host = plug->hostPresetLoad();
      if (!ok) {
         if (host && host->on_error)
            host->on_error(plug->mHost, kind, location, loadKey, 0, error.c_str());
         return false;
      }
      plug->applyValues(preset.values);
      plug->notePresetLoaded(kind, loadKey, location);
      if (host && host->loaded)
         host->loaded(plug->mHost, kind, location, loadKey);
      return true;
   }

   void ensurePresetList() {
      if (mPresetsScanned)
         return;
      mPresetsScanned = true;
      mPresets = presetLibrary();
   }

   void notePresetLoaded(uint32_t kind, const char *loadKey, const char *location) {
      ensurePresetList();
      mCurrentPreset = -1;
      for (size_t i = 0; i < mPresets.size() && mCurrentPreset < 0; ++i)
         if (kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN
                ? (loadKey && mPresets[i].loadKey == loadKey)
                : (location && !mPresets[i].path.empty() && mPresets[i].path == location))
            mCurrentPreset = static_cast<int>(i);
      mPresetEdited.store(false);
   }

   // ------------------------------------------------------------------- ports

   static uint32_t audioPortsCount(const clap_plugin_t *, bool) { return 1; }

   static bool audioPortsGet(const clap_plugin_t *, uint32_t index, bool isInput,
                             clap_audio_port_info_t *info) {
      if (index != 0)
         return false;
      std::memset(info, 0, sizeof(*info));
      info->id = isInput ? 0u : 1u;
      std::snprintf(info->name, sizeof(info->name), "%s", isInput ? "In" : "Out");
      info->flags = CLAP_AUDIO_PORT_IS_MAIN;
      info->channel_count = 2;
      info->port_type = CLAP_PORT_STEREO;
      info->in_place_pair = isInput ? 1u : 0u;
      return true;
   }

   // The radio never ends by itself; a bounce gets a second of it.
   static uint32_t tailGet(const clap_plugin_t *p) {
      return static_cast<uint32_t>(self(p)->mSampleRate);
   }

   // ------------------------------------------------------------------ process

   clap_process_status process(const clap_process_t *pr) {
      if (!pr)
         return CLAP_PROCESS_ERROR;
      const uint32_t frames = pr->frames_count;
      const uint32_t events = pr->in_events ? pr->in_events->size(pr->in_events) : 0;
      drainGuiEdits(pr->out_events);

      const clap_audio_buffer_t *in = pr->audio_inputs_count ? &pr->audio_inputs[0] : nullptr;
      clap_audio_buffer_t *out = pr->audio_outputs_count ? &pr->audio_outputs[0] : nullptr;
      const bool usable = out && out->data32 && out->channel_count >= 2 && out->data32[0] && out->data32[1];
      if (frames == 0 || !usable) {
         for (uint32_t i = 0; i < events; ++i)
            handleEvent(pr->in_events->get(pr->in_events, i));
         return frames == 0 ? CLAP_PROCESS_CONTINUE : CLAP_PROCESS_ERROR;
      }

      float *l = out->data32[0];
      float *r = out->data32[1];
      const bool hasInput = in && in->data32 && in->channel_count > 0 && in->data32[0];
      if (hasInput) {
         const float *inL = in->data32[0];
         const float *inR = in->channel_count > 1 && in->data32[1] ? in->data32[1] : inL;
         if (inR != r) // before the left, which may be what it is a copy of
            std::memmove(r, inR, frames * sizeof(float));
         if (inL != l)
            std::memmove(l, inL, frames * sizeof(float));
      } else {
         std::memset(l, 0, frames * sizeof(float));
         std::memset(r, 0, frames * sizeof(float));
      }

      Transport t;
      if (const clap_event_transport_t *tr = pr->transport) {
         t.known = true;
         t.playing = (tr->flags & CLAP_TRANSPORT_IS_PLAYING) != 0;
         if (tr->flags & CLAP_TRANSPORT_HAS_TEMPO)
            t.bpm = tr->tempo;
         t.hasBeats = (tr->flags & CLAP_TRANSPORT_HAS_BEATS_TIMELINE) != 0;
         t.beats = static_cast<double>(tr->song_pos_beats) / static_cast<double>(CLAP_BEATTIME_FACTOR);
      }
      mEngine.setTransport(t);

      // The block is split at its events, so automation lands on its sample.
      const plugincore::ScopedNoDenormals denormals;
      uint32_t done = 0, next = 0;
      while (done < frames) {
         uint32_t until = frames;
         while (next < events) {
            const clap_event_header_t *ev = pr->in_events->get(pr->in_events, next);
            if (ev && ev->time > done && ev->time < frames) {
               until = ev->time;
               break;
            }
            handleEvent(ev);
            ++next;
         }
         if (mParamsDirty.exchange(false, std::memory_order_acq_rel))
            syncEngine();
         mEngine.process(l + done, r + done, until - done);
         done = until;
      }

      out->constant_mask = 0;
      publishPeaks(l, r, frames);
      return CLAP_PROCESS_CONTINUE;
   }

   void publishPeaks(const float *l, const float *r, uint32_t frames) {
      float peak[2] = {};
      for (uint32_t i = 0; i < frames; ++i) {
         peak[0] = std::max(peak[0], std::fabs(l[i]));
         peak[1] = std::max(peak[1], std::fabs(r[i]));
      }
      const float fall = static_cast<float>(std::exp(-static_cast<double>(frames) / mSampleRate / 0.35));
      for (int c = 0; c < 2; ++c) {
         mFalling[c] = std::max(peak[c], mFalling[c] * fall);
         mPeak[c].store(mFalling[c], std::memory_order_relaxed);
      }
   }

#ifdef TUNOIZE_WITH_GUI
   // ------------------------------------------------------------- GuiDelegate

   double guiParamValue(uint32_t id) const override { return rawValue(id); }
   void guiBeginEdit(uint32_t id) override { pushGuiEdit(id, 0.0, EditKind::GestureBegin); }
   void guiEndEdit(uint32_t id) override { pushGuiEdit(id, 0.0, EditKind::GestureEnd); }
   void guiSetParam(uint32_t id, double value) override {
      if (id >= kNumParams)
         return;
      setRaw(id, value);
      pushGuiEdit(id, rawValue(id), EditKind::Value);
   }
   void guiOutputPeaks(float &left, float &right) const override {
      left = mPeak[0].load(std::memory_order_relaxed);
      right = mPeak[1].load(std::memory_order_relaxed);
   }
   uint32_t guiVoiceCount() const override { return 0; }
   uint32_t guiVoiceLimit() const override { return 0; }

   float radioNeedle() const override { return mEngine.shownPosition(); }
   float radioReception() const override { return mEngine.shownReception(); }

   const std::vector<GuiPreset> &guiPresets() const override { return mPresets; }
   int guiCurrentPreset() const override { return mCurrentPreset; }
   bool guiPresetEdited() const override { return mPresetEdited.load(); }
   std::string guiSuggestedPresetName() const override {
      return mCurrentPreset >= 0 ? mPresets[static_cast<size_t>(mCurrentPreset)].name : "New Radio";
   }

   bool guiSavePreset(const std::string &input, std::string &error) override {
      // "Folder/Name" files it in a folder.
      const size_t cut = input.find_last_of("/\\");
      const std::string folder = cut == std::string::npos ? "" : input.substr(0, cut);
      const std::string name = cut == std::string::npos ? input : input.substr(cut + 1);
      const std::string path =
         name.empty() ? "" : plugincore::userPresetPathIn(presetContext(), folder, name);
      if (path.empty()) {
         error = name.empty() ? "Give the preset a name." : "There is no folder for your presets.";
         return false;
      }
      PresetData data;
      data.name = name;
      for (uint32_t i = 0; i < kNumParams; ++i)
         data.values.emplace_back(i, rawValue(i));
      if (!writePresetFile(path, formatPreset(data), error))
         return false;
      mPresetsScanned = false;
      notePresetLoaded(CLAP_PRESET_DISCOVERY_LOCATION_FILE, nullptr, path.c_str());
      return true;
   }

   void guiLoadPreset(int index) override {
      if (index < 0 || index >= static_cast<int>(mPresets.size()))
         return;
      const GuiPreset entry = mPresets[static_cast<size_t>(index)];
      if (!entry.loadKey.empty())
         presetLoadFromLocation(&mPlugin, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, nullptr,
                                entry.loadKey.c_str());
      else
         presetLoadFromLocation(&mPlugin, CLAP_PRESET_DISCOVERY_LOCATION_FILE, entry.path.c_str(),
                                nullptr);
   }

   // ----------------------------------------------------------- gui extension

#   if defined(_WIN32)
   static constexpr const char *kWindowApi = CLAP_WINDOW_API_WIN32;
   static uintptr_t nativeHandle(const clap_window_t &w) { return reinterpret_cast<uintptr_t>(w.win32); }
#   elif defined(__APPLE__)
   static constexpr const char *kWindowApi = CLAP_WINDOW_API_COCOA;
   static uintptr_t nativeHandle(const clap_window_t &w) { return reinterpret_cast<uintptr_t>(w.cocoa); }
#   else
   static constexpr const char *kWindowApi = CLAP_WINDOW_API_X11;
   static uintptr_t nativeHandle(const clap_window_t &w) { return static_cast<uintptr_t>(w.x11); }
#   endif

   static bool guiIsApiSupported(const clap_plugin_t *, const char *api, bool floating) {
      return !floating && api && std::strcmp(api, kWindowApi) == 0;
   }
   static bool guiGetPreferredApi(const clap_plugin_t *, const char **api, bool *floating) {
      *api = kWindowApi;
      *floating = false;
      return true;
   }
   static bool guiCreate(const clap_plugin_t *p, const char *api, bool floating) {
      TunoizePlugin *plug = self(p);
      if (!guiIsApiSupported(p, api, floating))
         return false;
      if (plug->mGui)
         return true;
      plug->ensurePresetList();
      plug->mGui = createGui(*plug, *plug);
      if (!plug->mGui)
         return false;
      plug->startGuiClock();
      return true;
   }
   static void guiDestroy(const clap_plugin_t *p) {
      self(p)->stopGuiClock();
      delete self(p)->mGui;
      self(p)->mGui = nullptr;
   }
   static bool guiSetScale(const clap_plugin_t *p, double scale) {
#   if defined(__APPLE__)
      // Cocoa works in logical sizes and has no scale to set; the view applies
      // the Retina factor itself.
      (void)p;
      (void)scale;
      return false;
#   else
      if (!self(p)->mGui)
         return false;
      self(p)->mGui->setScale(scale);
      return true;
#   endif
   }
   static bool guiGetSize(const clap_plugin_t *p, uint32_t *w, uint32_t *h) {
      if (!self(p)->mGui)
         return false;
      self(p)->mGui->size(w, h);
      return true;
   }
   static bool guiCanResize(const clap_plugin_t *) { return true; }
   static bool guiGetResizeHints(const clap_plugin_t *p, clap_gui_resize_hints_t *hints) {
      if (!self(p)->mGui || !hints)
         return false;
      hints->can_resize_horizontally = hints->can_resize_vertically = true;
      hints->preserve_aspect_ratio = true;
      self(p)->mGui->designSize(&hints->aspect_ratio_width, &hints->aspect_ratio_height);
      return true;
   }
   static bool guiAdjustSize(const clap_plugin_t *p, uint32_t *w, uint32_t *h) {
      if (!self(p)->mGui || !w || !h)
         return false;
      self(p)->mGui->fitSize(w, h);
      return true;
   }
   static bool guiSetSize(const clap_plugin_t *p, uint32_t w, uint32_t h) {
      return self(p)->mGui && self(p)->mGui->resize(w, h);
   }
   static bool guiSetParent(const clap_plugin_t *p, const clap_window_t *window) {
      return self(p)->mGui && window && std::strcmp(window->api, kWindowApi) == 0 &&
             self(p)->mGui->embed(nativeHandle(*window));
   }
   static bool guiSetTransient(const clap_plugin_t *, const clap_window_t *) { return false; }
   static void guiSuggestTitle(const clap_plugin_t *, const char *) {}
   static bool guiShow(const clap_plugin_t *p) {
      if (self(p)->mGui)
         self(p)->mGui->show();
      return self(p)->mGui != nullptr;
   }
   static bool guiHide(const clap_plugin_t *p) {
      if (self(p)->mGui)
         self(p)->mGui->hide();
      return self(p)->mGui != nullptr;
   }
   static void guiOnTimer(const clap_plugin_t *p, clap_id timer) {
      if (self(p)->mGui && timer == self(p)->mTimerId)
         self(p)->mGui->tick();
   }

   // The host's timer, or a thread of our own where there is none; the window
   // locks itself against the main thread for that case.
   void startGuiClock() {
      const auto *timer = hostExtension<clap_host_timer_support_t>(CLAP_EXT_TIMER_SUPPORT);
      if (timer && timer->register_timer && timer->register_timer(mHost, 33, &mTimerId))
         return;
      mTimerId = CLAP_INVALID_ID;
#   if defined(__APPLE__)
      // Not a thread here: AppKit may only be touched from the main thread, so
      // it is a timer on the main run loop, as a host's own would be.
      CFRunLoopTimerContext context{};
      context.info = this;
      mGuiTimer = CFRunLoopTimerCreate(
         kCFAllocatorDefault, CFAbsoluteTimeGetCurrent() + 0.033, 0.033, 0, 0,
         [](CFRunLoopTimerRef, void *info) {
            auto *plug = static_cast<TunoizePlugin *>(info);
            if (plug->mGui)
               plug->mGui->tick();
         },
         &context);
      if (mGuiTimer)
         CFRunLoopAddTimer(CFRunLoopGetMain(), mGuiTimer, kCFRunLoopCommonModes);
#   else
      mGuiThreadRun.store(true);
      mGuiThread = std::thread([this] {
         while (mGuiThreadRun.load()) {
            if (mGui)
               mGui->tick();
            std::this_thread::sleep_for(std::chrono::milliseconds(33));
         }
      });
#   endif
   }

   void stopGuiClock() {
#   if defined(__APPLE__)
      if (mGuiTimer) {
         CFRunLoopTimerInvalidate(mGuiTimer);
         CFRelease(mGuiTimer);
         mGuiTimer = nullptr;
         return;
      }
#   endif
      if (mGuiThreadRun.exchange(false)) {
         if (mGuiThread.joinable())
            mGuiThread.join();
         return;
      }
      if (mTimerId != CLAP_INVALID_ID) {
         const auto *timer = hostExtension<clap_host_timer_support_t>(CLAP_EXT_TIMER_SUPPORT);
         if (timer && timer->unregister_timer)
            timer->unregister_timer(mHost, mTimerId);
      }
      mTimerId = CLAP_INVALID_ID;
   }
#endif // TUNOIZE_WITH_GUI

   // --------------------------------------------------------------- extensions

   const void *getExtension(const char *id) const {
      static const clap_plugin_params_t kParams = {paramsCount,       paramsGetInfo,
                                                   paramsGetValue,    paramsValueToText,
                                                   paramsTextToValue, paramsFlush};
      static const clap_plugin_audio_ports_t kPorts = {audioPortsCount, audioPortsGet};
      static const clap_plugin_state_t kState = {stateSave, stateLoad};
      static const clap_plugin_tail_t kTail = {tailGet};
      static const clap_plugin_preset_load_t kPresetLoad = {presetLoadFromLocation};
#ifdef TUNOIZE_WITH_GUI
      static const clap_plugin_gui_t kGui = {
         guiIsApiSupported, guiGetPreferredApi, guiCreate,    guiDestroy,
         guiSetScale,       guiGetSize,         guiCanResize, guiGetResizeHints,
         guiAdjustSize,     guiSetSize,         guiSetParent, guiSetTransient,
         guiSuggestTitle,   guiShow,            guiHide};
      static const clap_plugin_timer_support_t kTimer = {guiOnTimer};
      if (!std::strcmp(id, CLAP_EXT_GUI))
         return &kGui;
      if (!std::strcmp(id, CLAP_EXT_TIMER_SUPPORT))
         return &kTimer;
#endif
      if (!std::strcmp(id, CLAP_EXT_PARAMS))
         return &kParams;
      if (!std::strcmp(id, CLAP_EXT_AUDIO_PORTS))
         return &kPorts;
      if (!std::strcmp(id, CLAP_EXT_STATE))
         return &kState;
      if (!std::strcmp(id, CLAP_EXT_TAIL))
         return &kTail;
      if (!std::strcmp(id, CLAP_EXT_PRESET_LOAD) || !std::strcmp(id, CLAP_EXT_PRESET_LOAD_COMPAT))
         return &kPresetLoad;
      return nullptr;
   }

   clap_plugin_t mPlugin{};
   const clap_host_t *mHost = nullptr;
   double mSampleRate = 48000.0;

   std::atomic<double> mValues[kNumParams];
   std::atomic<double> mMods[kNumParams];
   std::atomic<bool> mParamsDirty{true};
   std::atomic<bool> mTextStale{false};
   Engine mEngine;

   std::atomic<uint32_t> mEditWrite{0}, mEditRead{0};
   ParamEdit mEditQueue[kEditQueueSize]{};

   float mFalling[2] = {};
   std::atomic<float> mPeak[2] = {{0.0f}, {0.0f}};

   std::atomic<bool> mPresetEdited{false};
   int mCurrentPreset = -1;
   bool mPresetsScanned = false;
   std::vector<plugincore::GuiPreset> mPresets;

#ifdef TUNOIZE_WITH_GUI
   Gui *mGui = nullptr;
   std::thread mGuiThread;
   std::atomic<bool> mGuiThreadRun{false};
#   if defined(__APPLE__)
   CFRunLoopTimerRef mGuiTimer = nullptr;
#   endif
   clap_id mTimerId = CLAP_INVALID_ID;
#endif
};

namespace {

const clap_plugin_factory_t kFactory = {
   [](const clap_plugin_factory_t *) { return 1u; },
   [](const clap_plugin_factory_t *, uint32_t index) { return index == 0 ? &kDescriptor : nullptr; },
   [](const clap_plugin_factory_t *, const clap_host_t *host, const char *id) -> const clap_plugin_t * {
      if (!host || !id || std::strcmp(id, kPluginId) != 0)
         return nullptr;
      return (new TunoizePlugin(host))->clapPlugin();
   }};

} // namespace

bool entryInit(const char *) { return true; }
void entryDeinit() {}
const void *entryGetFactory(const char *id) {
   if (id && !std::strcmp(id, CLAP_PLUGIN_FACTORY_ID))
      return &kFactory;
   if (id && !std::strcmp(id, CLAP_PRESET_DISCOVERY_FACTORY_ID))
      return presetDiscoveryFactory();
   return nullptr;
}

} // namespace tunoize
