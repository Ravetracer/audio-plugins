#include <algorithm>
#include <array>
#include <atomic>
// <chrono> is used by the pattern generator's salt, which is compiled whether
// or not this build has a window; on Linux it arrives transitively and on
// mingw it does not.
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include <clap/clap.h>

#include "plugincore/dsp/denormals.h"
#include "plugincore/dsp/fastmath.h"
#include "dsp/acid_engine.h"
#include "dsp/delay.h"
#include "dsp/wavetable.h"
#include "entry.h"
#include "factories.h"
#include "patternimport.h"
#include "midifile.h"
#include "params.h"
#include "presets_generated.h"
#include "saeurekiste.h"

#ifdef SAEUREKISTE_WITH_GUI
#include <thread>

#if defined(__APPLE__) && defined(SAEUREKISTE_WITH_GUI)
#   include <CoreFoundation/CoreFoundation.h>
#endif

#include <filesystem>
#include <fstream>
#include <sstream>
#endif

// The window's interfaces, and GuiPreset, which the preset list is made of in
// every build; nothing in it needs a window system.
#include "gui/gui.h"

// The WCLAP (WebAssembly) build: the page protocol, and the window's sizes for
// the plugin that has no window of its own. See src/web/plugin_web.inc.
#if defined(__wasm__)
#include <functional>

#include <clap/ext/draft/webview.h>

#include "web/protocol.h"
#ifdef SAEUREKISTE_WITH_GUI
#include "gui/webcanvas.h"
#include "web/mirror.h"
#endif
#endif

namespace saeurekiste {

namespace {

const char *const kFeatures[] = {CLAP_PLUGIN_FEATURE_INSTRUMENT,
                                 CLAP_PLUGIN_FEATURE_SYNTHESIZER,
                                 CLAP_PLUGIN_FEATURE_STEREO,
                                 "bass",
                                 "acid",
                                 "analog",
                                 nullptr};

const clap_plugin_descriptor_t kDescriptor = {
   CLAP_VERSION_INIT,  kPluginId,          kPluginName, kPluginVendor,
   kPluginUrl,         kPluginUrl,         kPluginUrl,  kPluginVersion,
   kPluginDescription, kFeatures,
};

// State chunk header. Values are stored per parameter id so that adding
// parameters later cannot break older saved state.
// What the browser calls the presets that are compiled into the binary. They
// are not files and have no directory, so the name is the plugin's to choose;
// everything else on the shelf is named after the folder it was found in.
constexpr const char *kFactoryFolder = "Factory Presets";

// Where an FX chain saved on its own lands in the user's library, unless a
// folder is typed in front of its name. A chain is not a patch, so it gets a
// shelf of its own rather than sitting among the presets it is meant to be
// tried on. What makes a file a chain is its preset_kind line, not this
// folder -- a chain copied elsewhere, or imported inside a pack under another
// name, still loads as one. An Effect goes to a shelf named after its type.
constexpr const char *kFxChainFolder = "FX Chains";
// And a Patch's: the sound and the pattern bank without the FX.
constexpr const char *kPatchFolder = "Patches";

constexpr uint32_t kStateMagic = 0x54534B53u; // 'SKST' little-endian
// Version 1, and the first version under this name.
//
// The plugin was renamed before it was ever distributed, and the magic above
// changed with it, so no blob written by any earlier build can reach this code
// at all -- the magic check rejects it long before the version does. The
// counter therefore starts again rather than carrying four versions of history
// that nothing can produce, and the range-migration path that went with version
// 4 is gone for the same reason: it could only ever have fired on a blob whose
// magic no longer matches.
//
// The lesson it existed for still holds and is worth keeping in mind before
// touching a range: a blob stores the *raw* value of a parameter, which for a
// logarithmic one is a position on its own curve rather than a frequency. Widen
// the curve and every saved value moves unless it is converted. Preset files
// are safe either way, being written in real units.
//
// The layout is: header, then one (id, value) pair per parameter, then the
// sixty-four patterns of the bank, then one byte for whether the collapsible
// panel section is open.
//
// Version 2 is where a pattern stopped being sixteen steps and became up to
// kMaxSteps of them. Only the bank's size changed, and the version is what
// says which size a blob has: a version 1 blob carries sixteen words per
// pattern and is read as the first sixteen steps of a 128-step pattern, the
// rest rests, which is exactly the line it described. Nothing else about the
// format moved, so a project saved by 0.4.0 opens with its bank intact.
//
// Version 4 appends each pattern's chain mode and repeat count after the
// pattern map. A blob without them has the old global Chain and Chain Repeat
// parameters instead, which are copied into every pattern.
//
// Version 5 appends the user's wavetable: a 32-bit name length and the name,
// then a 32-bit frame count and that many frames of kWtSourceLen int16
// samples. Zero frames is no table. A blob without it loads with no table.
//
// The FX needed no version of its own: its 178 parameters ride in the same
// (id, value) block as every other one, so a blob written before they existed
// loads with every slot Off, which is what an unused chain is. There is nothing
// after the wavetable to tell apart.
constexpr uint32_t kStateVersion = 5;

// More than this in a name is a corrupt blob rather than a long file name.
constexpr uint32_t kMaxTableNameBytes = 1024;

// What windowWaveParam() says when the waveform has no control of its own.
constexpr uint32_t kNoWaveControl = 0xFFFFFFFFu;

// How many steps per pattern a blob of a given version carries.
constexpr int kStateStepsInVersion1 = 16;

} // namespace

#if defined(SAEUREKISTE_WITH_GUI) && defined(__wasm__)
class SaeureKistePlugin final : public GuiDelegate, public PatternAccess, public WindowHost,
                                public WebMirror {
#elif defined(SAEUREKISTE_WITH_GUI)
class SaeureKistePlugin final : public GuiDelegate, public PatternAccess, public WindowHost {
#else
class SaeureKistePlugin : public PatternAccess {
#endif
public:
   explicit SaeureKistePlugin(const clap_host_t *host) : mHost(host) {
      {
         // Pattern 1 shows what the instrument does; the other sixty-three
         // start empty, because a bank of sixty-four copies of the same line
         // would only have to be cleared before it could be used.
         uint16_t seed[kMaxSteps];
         defaultPattern(seed);
         uint16_t rests[kMaxSteps];
         clearPattern(rests);
         for (int p = 0; p < kMaxPatterns; ++p)
            for (int i = 0; i < kMaxSteps; ++i)
               mPattern[p][i].store(p == 0 ? seed[i] : rests[i], std::memory_order_relaxed);
      }
      for (uint32_t i = 0; i < kNumParams; ++i) {
         mValues[i].store(paramTable()[i].def, std::memory_order_relaxed);
         mMods[i].store(0.0, std::memory_order_relaxed);
      }
      // An empty pattern map: every note runs the pattern and none of them
      // selects one, which is what Live mode does before anything is learned.
      for (int note = 0; note < 128; ++note)
         mNoteMap[note].store(static_cast<int8_t>(kNoteNone), std::memory_order_relaxed);
      setChainForAll(kChainStay, 1);
      mPlugin.desc = &kDescriptor;
      mPlugin.plugin_data = this;
      mPlugin.init = [](const clap_plugin_t *p) { return self(p)->init(); };
      mPlugin.destroy = [](const clap_plugin_t *p) { delete self(p); };
      mPlugin.activate = [](const clap_plugin_t *p, double sr, uint32_t minF, uint32_t maxF) {
         return self(p)->activate(sr, minF, maxF);
      };
      mPlugin.deactivate = [](const clap_plugin_t *p) { self(p)->deactivate(); };
      mPlugin.start_processing = [](const clap_plugin_t *) { return true; };
      mPlugin.stop_processing = [](const clap_plugin_t *) {};
      mPlugin.reset = [](const clap_plugin_t *p) {
         SaeureKistePlugin *plug = self(p);
         // Including the transpose stack: reset() means nothing is held, and a
         // key left in it would run the sequencer with nothing pressed.
         plug->forgetHeldNotes();
         plug->mEngine.reset();
         plug->mDelay.reset();
      };
      mPlugin.process = [](const clap_plugin_t *p, const clap_process_t *pr) {
         return self(p)->process(pr);
      };
      mPlugin.get_extension = [](const clap_plugin_t *p, const char *id) {
         return self(p)->getExtension(id);
      };
      mPlugin.on_main_thread = [](const clap_plugin_t *p) { self(p)->onMainThread(); };
   }

#ifdef SAEUREKISTE_WITH_GUI
   ~SaeureKistePlugin() override {
      // Hosts normally call gui.destroy() first, but a plugin must not depend
      // on that to avoid taking its window down with it.
      stopGuiClock();
      delete mGui;
   }
#endif

   const clap_plugin_t *clapPlugin() const { return &mPlugin; }

private:
   static SaeureKistePlugin *self(const clap_plugin_t *p) {
      return static_cast<SaeureKistePlugin *>(p->plugin_data);
   }

   // ---------------------------------------------------------------- lifecycle

   bool init() { return true; }

   bool activate(double sampleRate, uint32_t /*minFrames*/, uint32_t maxFrames) {
      mSampleRate = sampleRate;
      mEngine.prepare(sampleRate, maxFrames);
      mDelay.prepare(sampleRate);
      mParamsDirty.store(true, std::memory_order_release);
      mActive.store(true, std::memory_order_release);
      return true;
   }

   void deactivate() { mActive.store(false, std::memory_order_release); }

   // ------------------------------------------------------------------- params

   // An FX letter means whatever its slot's type makes of it: what A is
   // called, what range it has and what it defaults to all come from the type.
   // A host, though, has to be shown one fixed range per parameter -- CLAP
   // allows a range to change only while the plugin is deactivated -- so a
   // letter is stored as a position, 0..1, and the type says what that
   // position means. Every conversion goes through the three functions below,
   // so the host, the window, the engine and the preset writer cannot disagree.

   // The descriptor a value is shown and converted with: an FX letter's
   // type's, or the table's own row.
   ParamDesc descFor(uint32_t id) const {
      if (!isFxLetterParam(id))
         return paramTable()[id];
      const uint32_t typeId = fxTypeParamOf(id);
      const int type =
         static_cast<int>(std::lround(mValues[typeId].load(std::memory_order_relaxed)));
      return fxLetterDesc(id, type);
   }

   // The descriptor of what is stored and what the host sees: the table's row,
   // or for an FX letter a plain 0..1 under the type's name, whose default is
   // the type's default as a position.
   ParamDesc hostDesc(uint32_t id) const {
      if (!isFxLetterParam(id))
         return paramTable()[id];
      const ParamDesc typed = descFor(id);
      ParamDesc d = typed;
      d.kind = ParamKind::Linear;
      d.min = 0.0;
      d.max = 1.0;
      d.def = fxLetterToPosition(typed, typed.def);
      d.dispMin = d.dispMax = 0.0;
      d.unit = "";
      d.enumNames = nullptr;
      d.enumCount = 0;
      return d;
   }

   // A stored value in descFor()'s raw space, and back. The identity for
   // everything but an FX letter.
   double typedFromStored(uint32_t id, double stored) const {
      return isFxLetterParam(id) ? fxLetterFromPosition(descFor(id), stored) : stored;
   }
   double storedFromTyped(uint32_t id, double raw) const {
      return isFxLetterParam(id) ? fxLetterToPosition(descFor(id), raw) : raw;
   }

   double effective(uint32_t id) const {
      const ParamDesc d = hostDesc(id);
      const double v = mValues[id].load(std::memory_order_relaxed) +
                       mMods[id].load(std::memory_order_relaxed);
      return v < d.min ? d.min : (v > d.max ? d.max : v);
   }

   double realValue(uint32_t id) const {
      return paramToReal(descFor(id), typedFromStored(id, effective(id)));
   }

   // Picking a type rewrites what A-F mean, so they are put at that type's
   // defaults. Without it, a slot switched from Saturator to Filter would
   // arrive with its cutoff wherever the drive's Bias happened to leave it.
   void resetFxLetters(uint32_t typeParam) {
      const int slot = fxSlotOfParam(typeParam);
      if (slot < 0)
         return;
      for (int letter = 0; letter < kFxLetters; ++letter) {
         const uint32_t id = fxParamId(slot, kFxFieldA + letter);
         mValues[id].store(hostDesc(id).def, std::memory_order_relaxed);
      }
   }

   // The delay's settings. Not part of EngineParams: the stage is not in the
   // engine, it is after it, and one of its controls -- the synced time --
   // needs the tempo, which syncEngineParams() has no business knowing about.
   void syncDelayParams() {
      const bool synced = static_cast<int>(realValue(kParamDelaySync)) == kDelaySynced;
      double seconds = realValue(kParamDelayTime) * 0.001;
      if (synced) {
         const double bpm = mTempo > 1.0 ? mTempo : 120.0;
         seconds = delayDivisionBeats(static_cast<int>(realValue(kParamDelayDivision))) * 60.0 /
                   bpm;
      }
      mDelay.setParams(static_cast<int>(realValue(kParamDelayOn)) != 0,
                       static_cast<int>(realValue(kParamDelayMode)),
                       static_cast<float>(seconds),
                       static_cast<float>(realValue(kParamDelayFeedback)) * 0.01f,
                       static_cast<float>(realValue(kParamDelayMix)),
                       static_cast<float>(realValue(kParamDelayWidth)) * 0.01f);
   }

   void syncEngineParams() {
      EngineParams p;

      // VCO
      p.waveform = static_cast<int>(realValue(kParamWaveform));
      p.tuningCents = static_cast<float>(realValue(kParamTuning));
      p.pulseWidth = static_cast<float>(realValue(kParamPulseWidth)) * 0.01f;
      p.wtPosition = static_cast<float>(realValue(kParamWtPosition));
      p.triSkew = static_cast<float>(realValue(kParamTriSkew));
      p.sineBend = static_cast<float>(realValue(kParamSineBend));
      p.noiseGrain = static_cast<float>(realValue(kParamNoiseGrain));
      p.wavetable = static_cast<int>(realValue(kParamWavetable));
      p.unisonVoices = static_cast<int>(realValue(kParamUnisonVoices));
      p.unisonDetuneCents = static_cast<float>(realValue(kParamUnisonDetune));
      p.unisonSpread = static_cast<float>(realValue(kParamUnisonSpread));

      // VCF
      p.cutoffHz = static_cast<float>(realValue(kParamCutoff));
      p.resonance = static_cast<float>(realValue(kParamResonance));
      p.envMod = static_cast<float>(realValue(kParamEnvMod));
      p.decaySec = static_cast<float>(realValue(kParamDecay)) * 0.001f;
      p.tracking = static_cast<float>(realValue(kParamTracking));

      // Accent
      p.accent = static_cast<float>(realValue(kParamAccent));
      p.accentVelocity = static_cast<float>(realValue(kParamAccentThreshold));
      p.accentSweepSec = static_cast<float>(realValue(kParamAccentDecay)) * 0.001f;

      // Slide
      p.slideSec = static_cast<float>(realValue(kParamSlideTime)) * 0.001f;

      // Drive, and the master
      p.drive = static_cast<float>(realValue(kParamDrive));
      p.toneHz = static_cast<float>(realValue(kParamTone));
      p.distType = static_cast<int>(realValue(kParamDistType));
      p.distMix = static_cast<float>(realValue(kParamDistMix));
      p.distBias = static_cast<float>(realValue(kParamDistBias));
      p.gain = dbToGain(static_cast<float>(realValue(kParamVolume)));

      // Mods: the constants that used to be hard-coded.
      p.envBiasOct = static_cast<float>(realValue(kParamEnvBias));
      p.envDepthOct = static_cast<float>(realValue(kParamEnvDepth));
      p.accSweepOct = static_cast<float>(realValue(kParamAccSweep));
      p.accBuild = static_cast<float>(realValue(kParamAccBuild));
      p.accGain = static_cast<float>(realValue(kParamAccGain)) * 0.01f;
      p.accDecaySec = static_cast<float>(realValue(kParamAccDecay)) * 0.001f;
      p.droopHz = static_cast<float>(realValue(kParamDroop));
      p.ladder = static_cast<float>(realValue(kParamLadder)) * 0.01f;
      p.resRange = static_cast<float>(realValue(kParamResRange)) * 0.01f;
      p.drift = static_cast<float>(realValue(kParamDrift));

      // Vibrato.
      p.vibratoCents = static_cast<float>(realValue(kParamVibDepth));
      p.vibratoHz = static_cast<float>(realValue(kParamVibRate));
      p.vibratoDelaySec = static_cast<float>(realValue(kParamVibDelay)) * 0.001f;

      // The Devil Fish. Overdrive is written in dB about the machine's own
      // level, so the bottom of its travel is silence rather than a very small
      // number: at -60 dB the oscillator is gone, which is the setting that
      // leaves a self-oscillating filter on its own.
      p.oscDrive = dbToGain(static_cast<float>(realValue(kParamOverdrive)));
      p.filterFm = static_cast<float>(realValue(kParamFilterFM));
      p.muffler = static_cast<int>(realValue(kParamMuffler));
      p.softAttackSec = static_cast<float>(realValue(kParamSoftAttack)) * 0.001f;
      p.ampDecaySec = static_cast<float>(realValue(kParamAmpDecay)) * 0.001f;
      p.ampSustain = static_cast<float>(realValue(kParamAmpSustain));
      p.sweepSpeed = static_cast<int>(realValue(kParamSweepSpeed));
      p.accentHold = static_cast<int>(realValue(kParamAccentHold)) != 0;

      // The FX. Every slot is handed over whole; an all-Off chain does no
      // work in process(), so this costs the audio thread nothing when nobody
      // uses it.
      for (int slot = 0; slot < kNumFxSlots; ++slot) {
         SlotParams &s = p.chain.slots[static_cast<size_t>(slot)];
         s.type = static_cast<SlotType>(static_cast<int>(std::lround(
            realValue(fxParamId(slot, kFxFieldType)))));
         s.band = static_cast<SlotBand>(static_cast<int>(std::lround(
            realValue(fxParamId(slot, kFxFieldBand)))));
         s.mix = realValue(fxParamId(slot, kFxFieldMix));
         s.bypass = realValue(fxParamId(slot, kFxFieldBypass)) != 0.0;
         p.chain.position[static_cast<size_t>(slot)] = static_cast<ChainPosition>(
            static_cast<int>(std::lround(realValue(fxParamId(slot, kFxFieldPosition)))));
         for (int letter = 0; letter < kFxLetters; ++letter) {
            const uint32_t id = fxParamId(slot, kFxFieldA + letter);
            double v = realValue(id);
            // A percent letter is a fraction like every other percent in the
            // table and is handed to the chain in whole percent, which is what
            // the effects are written in.
            if (descFor(id).kind == ParamKind::Percent)
               v *= 100.0;
            s.v[static_cast<size_t>(letter)] = v;
         }
      }
      p.chain.xoverLow = realValue(kParamFxXoverLow);
      p.chain.xoverHigh = realValue(kParamFxXoverHigh);

      mEngine.setParams(p);
   }

   static uint32_t paramsCount(const clap_plugin_t *) { return kNumParams; }

   static bool paramsGetInfo(const clap_plugin_t *p, uint32_t index, clap_param_info_t *info) {
      if (index >= kNumParams)
         return false;
      const ParamDesc d = self(p)->hostDesc(paramTable()[index].id);
      std::memset(info, 0, sizeof(*info));
      info->id = d.id;
      info->flags = CLAP_PARAM_IS_AUTOMATABLE | CLAP_PARAM_IS_MODULATABLE;
      if (d.kind == ParamKind::Stepped || d.kind == ParamKind::Enum)
         info->flags |= CLAP_PARAM_IS_STEPPED;
      if (d.kind == ParamKind::Enum)
         info->flags |= CLAP_PARAM_IS_ENUM;
      if (isLegacyChainParam(d.id))
         info->flags |= CLAP_PARAM_IS_HIDDEN;
      info->min_value = d.min;
      info->max_value = d.max;
      info->default_value = d.def;
      info->cookie = nullptr;
      std::snprintf(info->name, sizeof(info->name), "%s", d.name);
      std::snprintf(info->module, sizeof(info->module), "%s", d.module);
      return true;
   }

   static bool paramsGetValue(const clap_plugin_t *p, clap_id id, double *out) {
      if (id >= kNumParams)
         return false;
      *out = self(p)->mValues[id].load(std::memory_order_relaxed);
      return true;
   }

   static bool paramsValueToText(const clap_plugin_t *p, clap_id id, double value, char *out,
                                 uint32_t size) {
      if (id >= kNumParams)
         return false;
      const SaeureKistePlugin *plug = self(p);
      return paramValueToText(plug->descFor(id), plug->typedFromStored(id, value), out, size);
   }

   static bool paramsTextToValue(const clap_plugin_t *p, clap_id id, const char *text,
                                 double *out) {
      if (id >= kNumParams)
         return false;
      const SaeureKistePlugin *plug = self(p);
      double raw = 0.0;
      if (!paramTextToValue(plug->descFor(id), text, &raw))
         return false;
      *out = plug->storedFromTyped(id, raw);
      return true;
   }

   static void paramsFlush(const clap_plugin_t *p, const clap_input_events_t *in,
                           const clap_output_events_t *out) {
      SaeureKistePlugin *plug = self(p);
      const uint32_t n = in ? in->size(in) : 0;
      for (uint32_t i = 0; i < n; ++i)
         plug->handleEvent(in->get(in, i));
      plug->drainGuiEdits(out, 0);
   }

   // ------------------------------------------------------------- gui edits
   //
   // The window runs on the main thread and must not write parameters behind
   // the host's back, or automation recording would never see a knob move. So
   // it posts into this single-producer queue and the audio side turns each
   // entry into a real CLAP event on its next process() or flush().

   enum class EditKind : uint8_t { GestureBegin, Value, GestureEnd };

   struct ParamEdit {
      uint32_t id;
      double value;
      EditKind kind;
   };

   static constexpr uint32_t kEditQueueSize = 512; // power of two

   void pushGuiEdit(uint32_t id, double value, EditKind kind) {
      const uint32_t write = mEditWrite.load(std::memory_order_relaxed);
      const uint32_t read = mEditRead.load(std::memory_order_acquire);
      if (write - read >= kEditQueueSize)
         return; // full: the host is not calling us, dropping is the safe move
      mEditQueue[write & (kEditQueueSize - 1)] = {id, value, kind};
      mEditWrite.store(write + 1, std::memory_order_release);
      requestFlush();
   }

   void requestFlush() {
      if (!mHost)
         return;
      auto *hostParams =
         static_cast<const clap_host_params_t *>(mHost->get_extension(mHost, CLAP_EXT_PARAMS));
      if (hostParams && hostParams->request_flush)
         hostParams->request_flush(mHost);
   }

   // An FX slot's type renames its six letters and moves their values, and a
   // host caches both until it is told otherwise. The rescan has to happen on
   // the main thread, so the audio thread asks for a callback and this is what
   // it finds.
   void onMainThread() {
      if (mInfoDirty.load(std::memory_order_acquire))
         notifyParamValuesChanged();
   }

   // The FX can lengthen the tail by seconds -- a delay at high feedback, a
   // long reverb -- and a host that bounces a track keeps rendering for as
   // long as the tail says. The host is told when it moves. [audio-thread]
   void notifyTailChanged() {
      const double tail = mEngine.tailSeconds();
      if (tail == mTailReported)
         return;
      mTailReported = tail;
      if (!mHost)
         return;
      auto *hostTail =
         static_cast<const clap_host_tail_t *>(mHost->get_extension(mHost, CLAP_EXT_TAIL));
      if (hostTail && hostTail->changed)
         hostTail->changed(mHost);
   }

   void requestHostCallback() {
      if (mHost && mHost->request_callback)
         mHost->request_callback(mHost);
   }

   void drainGuiEdits(const clap_output_events_t *out, uint32_t time) {
      const uint32_t write = mEditWrite.load(std::memory_order_acquire);
      uint32_t read = mEditRead.load(std::memory_order_relaxed);
      for (; read != write; ++read) {
         const ParamEdit &edit = mEditQueue[read & (kEditQueueSize - 1)];
         if (!out)
            continue;
         if (edit.kind == EditKind::Value) {
            clap_event_param_value_t ev;
            std::memset(&ev, 0, sizeof(ev));
            ev.header.size = sizeof(ev);
            ev.header.time = time;
            ev.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            ev.header.type = CLAP_EVENT_PARAM_VALUE;
            ev.param_id = edit.id;
            ev.note_id = -1;
            ev.port_index = -1;
            ev.channel = -1;
            ev.key = -1;
            ev.value = edit.value;
            out->try_push(out, &ev.header);
         } else {
            clap_event_param_gesture_t ev;
            std::memset(&ev, 0, sizeof(ev));
            ev.header.size = sizeof(ev);
            ev.header.time = time;
            ev.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            ev.header.type = edit.kind == EditKind::GestureBegin ? CLAP_EVENT_PARAM_GESTURE_BEGIN
                                                                 : CLAP_EVENT_PARAM_GESTURE_END;
            ev.param_id = edit.id;
            out->try_push(out, &ev.header);
         }
      }
      mEditRead.store(read, std::memory_order_release);
   }

   // -------------------------------------------------------------------- state

   static bool stateSave(const clap_plugin_t *p, const clap_ostream_t *stream) {
      SaeureKistePlugin *plug = self(p);
      std::string blob;
      const uint32_t header[3] = {kStateMagic, kStateVersion, kNumParams};
      blob.append(reinterpret_cast<const char *>(header), sizeof(header));
      for (uint32_t i = 0; i < kNumParams; ++i) {
         const uint32_t id = paramTable()[i].id;
         const double v = plug->mValues[i].load(std::memory_order_relaxed);
         blob.append(reinterpret_cast<const char *>(&id), sizeof(id));
         blob.append(reinterpret_cast<const char *>(&v), sizeof(v));
      }
      // The bank, which is not in the parameter table: sixty-four patterns of
      // kMaxSteps packed words after the parameters. See pattern.h for why it
      // is not, and the version note above for what changed at version 2.
      for (int pat = 0; pat < kMaxPatterns; ++pat) {
         for (int i = 0; i < kMaxSteps; ++i) {
            const uint16_t packed = plug->mPattern[pat][i].load(std::memory_order_relaxed);
            blob.append(reinterpret_cast<const char *>(&packed), sizeof(packed));
         }
      }
      const uint8_t advanced = plug->mAdvancedOpen.load(std::memory_order_relaxed) ? 1u : 0u;
      blob.append(reinterpret_cast<const char *>(&advanced), sizeof(advanced));

      // Version 3: Live mode's pattern map, one signed byte per MIDI note.
      // It is here rather than in the preset on purpose -- a pad layout
      // belongs to the rig, so it has to survive the project and must not
      // follow a preset from one machine to another. Appended after everything
      // version 2 wrote, so a version 2 blob simply stops before it and reads
      // as a map with nothing in it.
      for (int note = 0; note < 128; ++note) {
         const int8_t action = plug->mNoteMap[note].load(std::memory_order_relaxed);
         blob.append(reinterpret_cast<const char *>(&action), sizeof(action));
      }

      // Version 4: each pattern's chain, a mode byte and a 16-bit repeat.
      for (int pat = 0; pat < kMaxPatterns; ++pat) {
         const uint8_t mode = static_cast<uint8_t>(plug->mChainMode[pat].load(std::memory_order_relaxed));
         const uint16_t repeat = static_cast<uint16_t>(plug->mChainRepeat[pat].load(std::memory_order_relaxed));
         blob.append(reinterpret_cast<const char *>(&mode), sizeof(mode));
         blob.append(reinterpret_cast<const char *>(&repeat), sizeof(repeat));
      }

      // Version 5: the user's wavetable, so a project that uses one opens
      // with it rather than with whatever file it once came from.
      {
         std::lock_guard<std::mutex> lock(plug->mTableMutex);
         const Wavetable *table = plug->mUserTable.load();
         const std::string name = table ? table->name.substr(0, kMaxTableNameBytes) : std::string();
         const uint32_t nameLen = static_cast<uint32_t>(name.size());
         const uint32_t frames = table ? static_cast<uint32_t>(table->frames()) : 0u;
         blob.append(reinterpret_cast<const char *>(&nameLen), sizeof(nameLen));
         blob.append(name);
         blob.append(reinterpret_cast<const char *>(&frames), sizeof(frames));
         if (frames > 0)
            blob.append(reinterpret_cast<const char *>(table->stored().data()),
                        table->stored().size() * sizeof(int16_t));
      }

      size_t written = 0;
      while (written < blob.size()) {
         const int64_t n =
            stream->write(stream, blob.data() + written, blob.size() - written);
         if (n <= 0)
            return false;
         written += static_cast<size_t>(n);
      }
      return true;
   }

   static bool readExactly(const clap_istream_t *stream, void *dst, size_t bytes) {
      size_t got = 0;
      char *out = static_cast<char *>(dst);
      while (got < bytes) {
         const int64_t n = stream->read(stream, out + got, bytes - got);
         if (n <= 0)
            return false;
         got += static_cast<size_t>(n);
      }
      return true;
   }

   static bool stateLoad(const clap_plugin_t *p, const clap_istream_t *stream) {
      SaeureKistePlugin *plug = self(p);
      uint32_t header[3] = {0, 0, 0};
      if (!readExactly(stream, header, sizeof(header)))
         return false;
      if (header[0] != kStateMagic || header[1] > kStateVersion)
         return false;

      const uint32_t count = header[2];
      // Guard against a corrupt count claiming a huge payload.
      if (count > 4096)
         return false;

      for (uint32_t i = 0; i < count; ++i) {
         uint32_t id = 0;
         double value = 0.0;
         if (!readExactly(stream, &id, sizeof(id)) ||
             !readExactly(stream, &value, sizeof(value)))
            return false;
         if (!paramById(id))
            continue; // unknown id from a newer version: ignore
         // An FX letter is stored as a position, so its range is 0..1 rather
         // than its table row's carrier range.
         const ParamDesc d = plug->hostDesc(id);
         plug->mValues[id].store(clampv(value, d.min, d.max), std::memory_order_relaxed);
      }
      // The bank, then the window state. A truncated read leaves everything
      // after it alone rather than failing the load: a project that opens with
      // the wrong panel collapsed is better than one that does not open.
      const int stored = header[1] < 2 ? kStateStepsInVersion1 : kMaxSteps;
      const uint16_t rest = Step().pack();
      for (int pat = 0; pat < kMaxPatterns; ++pat) {
         uint16_t packed[kMaxSteps];
         if (!readExactly(stream, packed, sizeof(uint16_t) * static_cast<size_t>(stored)))
            break;
         // A short pattern from an older blob leaves the steps past it as
         // rests rather than as whatever the pattern before it had there.
         for (int i = stored; i < kMaxSteps; ++i)
            packed[i] = rest;
         for (int i = 0; i < kMaxSteps; ++i)
            plug->mPattern[pat][i].store(packed[i], std::memory_order_relaxed);
      }
      uint8_t advanced = 0;
      if (readExactly(stream, &advanced, sizeof(advanced)))
         plug->mAdvancedOpen.store(advanced != 0, std::memory_order_relaxed);

      // The pattern map, from version 3 on. Read as a block and applied only
      // if all of it arrived: a half-read map would leave some pads bound and
      // the rest not, which is worse than none of them.
      int8_t map[128];
      if (readExactly(stream, map, sizeof(map)))
         for (int note = 0; note < 128; ++note) {
            const int action = map[note];
            const bool valid = action == kNoteNone || action == kNotePrevPattern ||
                               action == kNoteNextPattern ||
                               (action >= 0 && action < kMaxPatterns);
            plug->mNoteMap[note].store(
               static_cast<int8_t>(valid ? action : kNoteNone), std::memory_order_relaxed);
         }

      // The chains, from version 4 on, all or nothing like the map. Older
      // blobs had one global chain, and it now goes into every pattern.
      uint8_t chains[kMaxPatterns * 3];
      if (readExactly(stream, chains, sizeof(chains))) {
         for (int pat = 0; pat < kMaxPatterns; ++pat) {
            uint16_t repeat = 1;
            std::memcpy(&repeat, chains + pat * 3 + 1, sizeof(repeat));
            plug->setChain(pat, chains[pat * 3], repeat);
         }
      } else {
         plug->setChainFromLegacy();
      }

      // The wavetable, from version 5 on. Anything short of a whole table is
      // no table: the Table parameter then falls back to the first built-in.
      std::unique_ptr<Wavetable> table;
      uint32_t nameLen = 0;
      if (readExactly(stream, &nameLen, sizeof(nameLen)) && nameLen <= kMaxTableNameBytes) {
         std::string name(nameLen, '\0');
         uint32_t frames = 0;
         if ((nameLen == 0 || readExactly(stream, &name[0], nameLen)) &&
             readExactly(stream, &frames, sizeof(frames)) && frames > 0 &&
             frames <= static_cast<uint32_t>(kWtMaxFrames)) {
            std::vector<int16_t> samples(static_cast<size_t>(frames) * kWtSourceLen);
            if (readExactly(stream, samples.data(), samples.size() * sizeof(int16_t))) {
               table = std::make_unique<Wavetable>();
               if (table->build(samples.data(), static_cast<int>(frames)))
                  table->name = name;
               else
                  table.reset();
            }
         }
      }
      plug->publishUserTable(std::move(table));

      plug->mParamsDirty.store(true, std::memory_order_release);
      // A project can hold chain types other than the ones the host last saw,
      // so the letters' names and ranges have to be re-read with it.
      plug->mInfoDirty.store(true, std::memory_order_release);
      plug->notifyParamValuesChanged();
#if defined(__wasm__)
      plug->webStateChanged();
#endif
      return true;
   }

   // ------------------------------------------------------------ the wavetable
   //
   // The user's table is built and owned here, on the main thread, and handed
   // to the audio thread as a pointer. The audio thread says which table it is
   // using in mUserTableInUse before it touches one -- and checks that it is
   // still the published one after saying so -- so a table is freed only when
   // it is neither published nor in use. Old tables are collected on the next
   // publish; there are never more than a few. [main-thread]
   void publishUserTable(std::unique_ptr<Wavetable> table) {
      std::lock_guard<std::mutex> lock(mTableMutex);
      const Wavetable *raw = table.get();
      if (table)
         mTables.push_back(std::move(table));
      mUserTable.store(raw);
      mUserTableGeneration.fetch_add(1, std::memory_order_relaxed);
      const Wavetable *inUse = mUserTableInUse.load();
      mTables.erase(std::remove_if(mTables.begin(), mTables.end(),
                                   [&](const std::unique_ptr<Wavetable> &t) {
                                      return t.get() != raw && t.get() != inUse;
                                   }),
                    mTables.end());
      mParamsDirty.store(true, std::memory_order_release);
   }

   // The table a preset or the editor should save: the user's, if Table is
   // set to it. [main-thread]
   void userTableForPreset(PatternData &out) {
      if (static_cast<int>(paramToReal(paramTable()[kParamWavetable],
                                       mValues[kParamWavetable].load(std::memory_order_relaxed))) !=
          kTableUser)
         return;
      std::lock_guard<std::mutex> lock(mTableMutex);
      const Wavetable *table = mUserTable.load();
      if (!table || table->empty())
         return;
      out.tablePresent = true;
      out.tableName = table->name;
      out.tableFrames = table->frames();
      out.table = table->stored();
   }

   // -------------------------------------------------------------- preset load

   void applyPattern(const PatternData &pattern) {
      // A preset with a table of its own brings it; one without leaves the
      // loaded table alone, so browsing presets does not throw away a file
      // somebody has just loaded.
      if (pattern.tablePresent) {
         auto table = std::make_unique<Wavetable>();
         if (table->build(pattern.table.data(), pattern.tableFrames)) {
            table->name = pattern.tableName;
            publishUserTable(std::move(table));
         }
      }
      // A preset older than per-pattern chains carries the global parameters
      // instead, and applyPreset() has just loaded them.
      if (pattern.chainPresent)
         for (int p = 0; p < kMaxPatterns; ++p)
            setChain(p, pattern.chainMode[p], pattern.chainRepeat[p]);
      else
         setChainFromLegacy();
      if (!pattern.present)
         return;
      for (int p = 0; p < kMaxPatterns; ++p)
         for (int i = 0; i < kMaxSteps; ++i)
            mPattern[p][i].store(pattern.pattern(p)[i], std::memory_order_relaxed);
   }

   // A preset describes the whole instrument, so anything it does not mention
   // goes back to its default rather than keeping whatever the last preset left
   // behind. That matters the moment a parameter is added: the twenty-six
   // factory presets were written before the pattern bank existed and say
   // nothing about it, and without this, loading one while pattern 12 was
   // selected would leave the sequencer pointed at a pattern the preset had
   // just emptied.
   void applyPreset(const PresetData &preset) {
      for (uint32_t i = 0; i < kNumParams; ++i)
         mValues[i].store(paramTable()[i].def, std::memory_order_relaxed);
      applyPresetValues(preset, false);
      mParamsDirty.store(true, std::memory_order_release);
      mInfoDirty.store(true, std::memory_order_release);
      notifyParamValuesChanged();
   }

   // An FX chain preset: the whole chain and nothing else.
   //
   // The difference from applyPreset() is the loop it does not have. A preset
   // resets every parameter it does not mention, which is right for a preset
   // and wrong for a chain: a chain is a thing to drop onto a sequence and a
   // set of knobs you already like, so everything outside it has to survive it
   // untouched. The chain itself is replaced whole, so a slot the file does not
   // mention is emptied rather than left playing underneath it.
   void applyFxChainPreset(const PresetData &preset) {
      for (int slot = 0; slot < kNumFxSlots; ++slot)
         clearFxSlot(slot);
      applyPresetValues(preset, true);
      mParamsDirty.store(true, std::memory_order_release);
      mInfoDirty.store(true, std::memory_order_release);
      notifyParamValuesChanged();
   }

   // A preset's values, which are in real units. An FX letter was read through
   // its wide carrier row and is converted again here with what its slot's type
   // makes of it, so the types go first: the file is written in that order, but
   // a hand-edited one need not be.
   void applyPresetValues(const PresetData &preset, bool fxOnly) {
      auto apply = [&](uint32_t id, double value) {
         const ParamDesc *d = paramById(id);
         if (!d || (fxOnly && !isFxParam(id)))
            return;
         if (isFxLetterParam(id)) {
            const ParamDesc typed = descFor(id);
            value = fxLetterToPosition(typed, realToParam(typed, value));
         }
         const ParamDesc stored = hostDesc(id);
         mValues[id].store(clampv(value, stored.min, stored.max), std::memory_order_relaxed);
      };
      for (const auto &kv : preset.values)
         if (fxTypeParamOf(kv.first) == kv.first)
            apply(kv.first, kv.second);
      for (const auto &kv : preset.values)
         if (fxTypeParamOf(kv.first) != kv.first)
            apply(kv.first, kv.second);
   }

   // ------------------------------------------------- the four kinds of load
   //
   // A Scene is everything; a Patch is a Scene's sound and pattern bank with the
   // FX left alone; an FX chain is the FX and nothing else; an Effect is one
   // slot. Each also says which field shows what was loaded -- loading a Scene
   // fills all of them, because a Scene is a patch and a chain at once.

   // Which preset a field came from: a factory preset by its load key, a file
   // by its path. Stable across a rescan, unlike an index into mPresets.
   static std::string presetIdentity(uint32_t locationKind, const char *location,
                                     const char *loadKey) {
      if (locationKind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN)
         return std::string("key:") + (loadKey ? loadKey : "");
      return location ? std::string(location) : std::string();
   }

   static std::string presetIdentity(const GuiPreset &entry) {
      return entry.loadKey.empty() ? entry.path : "key:" + entry.loadKey;
   }

   int presetIndexOf(const std::string &identity) const {
      if (identity.empty())
         return -1;
      for (size_t i = 0; i < mPresets.size(); ++i)
         if (presetIdentity(mPresets[i]) == identity)
            return static_cast<int>(i);
      return -1;
   }

   void loadScene(const PresetData &preset, const PatternData &pattern, const std::string &from) {
      applyPreset(preset);
      applyPattern(pattern);
      mPatchFrom = from;
      // A Scene names the chain only if it has one: an empty chain is not a
      // chain preset anybody chose.
      bool hasFx = false;
      for (const auto &kv : preset.values)
         hasFx = hasFx || (fxTypeParamOf(kv.first) == kv.first && kv.second > 0.5);
      mFxChainFrom = hasFx ? from : std::string();
      mEffectFrom.fill(std::string());
      mPatchEdited = mFxEdited = false;
      mEffectEdited.fill(false);
   }

   // The sound and the pattern bank of a Patch -- or of a Scene, which has
   // both -- with the FX left as they are. Everything outside the FX goes back
   // to its default first, exactly as a Scene load does, so a Patch written
   // before a parameter existed does not leave that parameter where the last
   // one put it.
   void loadPatch(const PresetData &preset, const PatternData &pattern, const std::string &from) {
      for (uint32_t i = 0; i < kNumParams; ++i)
         if (!isFxParam(i))
            mValues[i].store(paramTable()[i].def, std::memory_order_relaxed);
      PresetData sound;
      for (const auto &kv : preset.values)
         if (!isFxParam(kv.first))
            sound.values.push_back(kv);
      applyPresetValues(sound, false);
      applyPattern(pattern);
      mPatchFrom = from;
      mPatchEdited = false;
      mPresetEdited = true;
      mParamsDirty.store(true, std::memory_order_release);
      notifyParamValuesChanged();
   }

   void loadFxChain(const PresetData &preset, const std::string &from) {
      applyFxChainPreset(preset);
      mFxChainFrom = from;
      mEffectFrom.fill(std::string());
      mFxEdited = false;
      mEffectEdited.fill(false);
      mPresetEdited = true;
   }

   // An Effect is written as slot 1, whatever slot it was saved from, and goes
   // into `slot` here: its type, band, mix and letters. The slot keeps its
   // place in the chain and its Position, because where an effect sits is the
   // chain's business rather than the effect's.
   void loadEffect(int slot, const PresetData &preset, const std::string &from) {
      if (slot < 0 || slot >= kNumFxSlots)
         return;
      double type = 0.0;
      for (const auto &kv : preset.values)
         if (kv.first == fxParamId(0, kFxFieldType))
            type = kv.second;
      if (type < 0.5)
         return; // an Effect with no effect in it
      const uint32_t typeId = fxParamId(slot, kFxFieldType);
      mValues[typeId].store(type, std::memory_order_relaxed);
      resetFxLetters(typeId);
      mValues[fxParamId(slot, kFxFieldBypass)].store(0.0, std::memory_order_relaxed);
      for (const auto &kv : preset.values) {
         const int field = fxSlotOfParam(kv.first) == 0 ? fxFieldOfParam(kv.first) : -1;
         if (field != kFxFieldBand && field != kFxFieldMix && field < kFxFieldA)
            continue;
         const uint32_t id = fxParamId(slot, field);
         double value = kv.second;
         if (isFxLetterParam(id)) {
            const ParamDesc typed = descFor(id);
            value = fxLetterToPosition(typed, realToParam(typed, value));
         }
         const ParamDesc stored = hostDesc(id);
         mValues[id].store(clampv(value, stored.min, stored.max), std::memory_order_relaxed);
      }
      mEffectFrom[static_cast<size_t>(slot)] = from;
      mEffectEdited[static_cast<size_t>(slot)] = false;
      mFxEdited = true;
      mPresetEdited = true;
      mParamsDirty.store(true, std::memory_order_release);
      mInfoDirty.store(true, std::memory_order_release);
      notifyParamValuesChanged();
   }

   // Edits by hand. The Scene is edited by any of them; the Patch by anything
   // outside the FX, the chain by anything inside it, and an Effect by its own
   // slot's controls.
   void markPatchEdited() {
      mPresetEdited = true;
      mPatchEdited = true;
   }

   void markParamEdited(uint32_t id) {
      mPresetEdited = true;
      if (!isFxParam(id)) {
         mPatchEdited = true;
         return;
      }
      mFxEdited = true;
      const int slot = fxSlotOfParam(id);
      if (slot >= 0)
         mEffectEdited[static_cast<size_t>(slot)] = true;
   }

   // Any path that moves parameters behind the host's back -- loading a preset,
   // loading saved state -- has to ask the host to re-read them, or it goes on
   // showing and automating the values it last knew about. [main-thread]
   void notifyParamValuesChanged() {
      if (!mHost)
         return;
      auto *hostParams =
         static_cast<const clap_host_params_t *>(mHost->get_extension(mHost, CLAP_EXT_PARAMS));
      if (!hostParams || !hostParams->rescan)
         return;
      uint32_t flags = CLAP_PARAM_RESCAN_VALUES | CLAP_PARAM_RESCAN_TEXT;
      // A slot's type also sets its letters' defaults, which INFO does not
      // cover. ALL does, but only while the plugin is deactivated; an
      // active host keeps the old defaults until it next re-reads them.
      if (mInfoDirty.exchange(false, std::memory_order_acq_rel))
         flags |= mActive.load(std::memory_order_acquire) ? CLAP_PARAM_RESCAN_INFO
                                                          : CLAP_PARAM_RESCAN_ALL;
      hostParams->rescan(mHost, flags);
   }

   void reportPresetError(uint32_t locationKind, const char *location, const char *loadKey,
                          const std::string &msg) {
      if (!mHost)
         return;
      auto *hostPreset = static_cast<const clap_host_preset_load_t *>(
         mHost->get_extension(mHost, CLAP_EXT_PRESET_LOAD));
      if (!hostPreset)
         hostPreset = static_cast<const clap_host_preset_load_t *>(
            mHost->get_extension(mHost, CLAP_EXT_PRESET_LOAD_COMPAT));
      if (hostPreset && hostPreset->on_error)
         hostPreset->on_error(mHost, locationKind, location, loadKey, 0, msg.c_str());

      auto *log = static_cast<const clap_host_log_t *>(mHost->get_extension(mHost, CLAP_EXT_LOG));
      if (log && log->log)
         log->log(mHost, CLAP_LOG_WARNING, msg.c_str());
   }

   static bool readBuiltinPreset(const char *loadKey, PresetData &preset, PatternData &pattern,
                                 std::string &error) {
      for (unsigned i = 0; i < kNumBuiltinPresets; ++i)
         if (std::strcmp(kBuiltinPresets[i].loadKey, loadKey) == 0)
            return parsePreset(kBuiltinPresets[i].text, std::strlen(kBuiltinPresets[i].text),
                               preset, &pattern, error);
      error = std::string("unknown built-in preset '") + loadKey + "'";
      return false;
   }

   static bool presetLoadFromLocation(const clap_plugin_t *p, uint32_t locationKind,
                                      const char *location, const char *loadKey) {
      SaeureKistePlugin *plug = self(p);
      PresetData preset;
      PatternData pattern;
      std::string error;

      if (locationKind == CLAP_PRESET_DISCOVERY_LOCATION_FILE) {
         if (!location || !location[0]) {
            plug->reportPresetError(locationKind, location, loadKey, "missing preset path");
            return false;
         }
         if (!parsePresetFile(location, preset, &pattern, error)) {
            plug->reportPresetError(locationKind, location, loadKey, error);
            return false;
         }
      } else if (locationKind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN) {
         if (!loadKey || !loadKey[0]) {
            plug->reportPresetError(locationKind, location, loadKey, "missing preset load key");
            return false;
         }
         if (!readBuiltinPreset(loadKey, preset, pattern, error)) {
            plug->reportPresetError(locationKind, location, loadKey, error);
            return false;
         }
      } else {
         plug->reportPresetError(locationKind, location, loadKey, "unsupported location kind");
         return false;
      }

      // What a file replaces is what it is, wherever it was loaded from -- the
      // browser, a file dialog or the host's own preset list. An Effect from
      // the host has no slot to go into, so it is added at the end of the
      // chain, the way ADD EFFECT adds one.
      const std::string from = presetIdentity(locationKind, location, loadKey);
      switch (pattern.kind) {
      case PresetKind::Patch:
         plug->loadPatch(preset, pattern, from);
         break;
      case PresetKind::FxChain:
         plug->loadFxChain(preset, from);
         break;
      case PresetKind::Effect: {
         const int slot = plug->fxAppendSlot();
         if (slot < 0) {
            plug->reportPresetError(locationKind, location, loadKey, "every FX slot is in use");
            return false;
         }
         plug->loadEffect(slot, preset, from);
         break;
      }
      case PresetKind::Scene:
      default:
         plug->loadScene(preset, pattern, from);
         plug->notePresetLoaded(locationKind, loadKey, location);
         break;
      }

      if (plug->mHost) {
         auto *hostPreset = static_cast<const clap_host_preset_load_t *>(
            plug->mHost->get_extension(plug->mHost, CLAP_EXT_PRESET_LOAD));
         if (!hostPreset)
            hostPreset = static_cast<const clap_host_preset_load_t *>(
               plug->mHost->get_extension(plug->mHost, CLAP_EXT_PRESET_LOAD_COMPAT));
         if (hostPreset && hostPreset->loaded)
            hostPreset->loaded(plug->mHost, locationKind, location, loadKey);
      }
#if defined(__wasm__)
      plug->webStateChanged();
#endif
      return true;
   }

   // --------------------------------------------------------------------- ports

   static uint32_t audioPortsCount(const clap_plugin_t *, bool isInput) {
      return isInput ? 0 : 1;
   }

   static bool audioPortsGet(const clap_plugin_t *, uint32_t index, bool isInput,
                             clap_audio_port_info_t *info) {
      if (isInput || index != 0)
         return false;
      std::memset(info, 0, sizeof(*info));
      info->id = 0;
      std::snprintf(info->name, sizeof(info->name), "Out");
      info->flags = CLAP_AUDIO_PORT_IS_MAIN;
      info->channel_count = 2;
      info->port_type = CLAP_PORT_STEREO;
      info->in_place_pair = CLAP_INVALID_ID;
      return true;
   }

   static uint32_t notePortsCount(const clap_plugin_t *, bool) { return 1; }

   static bool notePortsGet(const clap_plugin_t *, uint32_t index, bool isInput,
                            clap_note_port_info_t *info) {
      if (index != 0)
         return false;
      std::memset(info, 0, sizeof(*info));
      info->id = isInput ? 0 : 1;
      info->supported_dialects = CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI;
      info->preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
      std::snprintf(info->name, sizeof(info->name), isInput ? "Note In" : "Note Out");
      return true;
   }

   static uint32_t tailGet(const clap_plugin_t *p) {
      SaeureKistePlugin *plug = self(p);
      const double tail = plug->mEngine.tailSeconds() * plug->mSampleRate;
      return static_cast<uint32_t>(clampv(tail, 0.0, 2.0e9));
   }

   static bool voiceInfoGet(const clap_plugin_t *, clap_voice_info_t *info) {
      info->voice_count = AcidEngine::kMaxVoices;
      info->voice_capacity = AcidEngine::kMaxVoices;
      info->flags = CLAP_VOICE_INFO_SUPPORTS_OVERLAPPING_NOTES;
      return true;
   }


   // ------------------------------------------------------------- sequencer
   //
   // The clock. Everything here is in *steps* rather than in frames or in
   // seconds, because that is the unit the pattern is written in and the one
   // swing bends: a step's onset is its index, plus a fraction of a step if it
   // is an odd one and swing is on.
   //
   // The position is re-read from the host's beat timeline at the top of every
   // block, so the pattern is locked to the song rather than free-running
   // beside it -- scrubbing, looping and tempo changes all land where they
   // should. Inside the block the loop splits at every step boundary, so notes
   // are sample-accurate and not quantised to the block size.

   // Both of the modes the pattern plays in. Everything that asks "is the
   // pattern the player?" asks this; Live differs only in what the keyboard is
   // for, and that is asked separately.
   bool sequencerMode() const {
      const int mode = static_cast<int>(realValue(kParamMode));
      return mode == kModeSequencer || mode == kModeLive;
   }

   // Live: the keys select patterns instead of transposing them.
   bool liveMode() const { return static_cast<int>(realValue(kParamMode)) == kModeLive; }

   // Where the odd steps land. 50 % is straight, 66.7 % is triplet swing.
   double swingAmount() const { return (realValue(kParamSwing) * 0.01 - 0.5) * 2.0; }

   double onsetOf(long k) const {
      return static_cast<double>(k) + ((k & 1) ? mSwingAmt : 0.0);
   }

   // The last onset at or before `pos`.
   double lastOnsetAtOrBefore(double pos) const {
      const long k = static_cast<long>(std::floor(pos)) + 2;
      for (int i = 0; i < 6; ++i) {
         const double t = onsetOf(k - i);
         if (t <= pos + 1.0e-9)
            return t;
      }
      return onsetOf(k - 6);
   }

   // The first onset at or after `pos`. Two steps of slack either side, because
   // swing moves an onset later and the search must not start past it.
   double firstOnsetFrom(double pos) const {
      const long k = static_cast<long>(std::floor(pos)) - 2;
      for (int i = 0; i < 6; ++i) {
         const double t = onsetOf(k + i);
         if (t >= pos - 1.0e-9)
            return t;
      }
      return onsetOf(k + 6);
   }

   // The sequencer's notes, sent out as well as played.
   //
   // What the port carries is exactly what the instrument is doing: the key
   // after transposition, an accent as a velocity above the accent threshold,
   // and a slide as a note that is still held when the next one starts --
   // which is the same convention the plugin's own MIDI mode reads, so a
   // recording of this port played back into it sounds like what was recorded.
   //
   // Only the sequencer emits. In MIDI mode the notes came from the host and
   // it does not need them back.
   void emitNote(uint16_t type, int key, bool accent) {
      if (!mOut || !mOut->try_push)
         return;
      clap_event_note_t ev{};
      ev.header.size = sizeof(ev);
      ev.header.time = mOutFrame;
      ev.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
      ev.header.type = type;
      ev.header.flags = 0;
      ev.note_id = -1;
      ev.port_index = 1;
      ev.channel = 0;
      ev.key = static_cast<int16_t>(key);
      // A plain note stays clear of the accent threshold even when that has
      // been moved down, so the line's accents survive the round trip.
      const double threshold = realValue(kParamAccentThreshold);
      const double plain = threshold - 10.0 < 80.0 ? threshold - 10.0 : 80.0;
      ev.velocity = type == CLAP_EVENT_NOTE_OFF
                       ? 0.0
                       : (accent ? 1.0 : (plain < 1.0 ? 1.0 : plain) / 127.0);
      mOut->try_push(mOut, &ev.header);
   }

   // Everything the sequencer has sounding, gone -- and gone for certain.
   //
   // Note-offs by key would be enough if the bookkeeping were always right, and
   // it is exactly the place where it was not: releaseAll() cannot leave a
   // stale entry behind. In Sequencer mode the engine's held stack holds
   // nothing but the sequencer's own notes anyway, because MIDI notes only
   // transpose, so there is nothing else to lose.
   void seqStopAll() {
      const bool hadNotes = mSeqKeyA >= 0 || mSeqKeyB >= 0;
      if (mSeqKeyB >= 0)
         emitNote(CLAP_EVENT_NOTE_OFF, mSeqKeyB, false);
      if (mSeqKeyA >= 0)
         emitNote(CLAP_EVENT_NOTE_OFF, mSeqKeyA, false);
      mSeqKeyA = -1;
      mSeqKeyB = -1;
      mPlayhead.store(-1, std::memory_order_relaxed);
      mPlayingPattern.store(-1, std::memory_order_relaxed);
      mActivePattern.store(-1, std::memory_order_relaxed);
      mStepOffset = 0;
      if (hadNotes)
         mEngine.releaseAll();
   }

   // A key press starts the pattern from the top.
   //
   // Only when the sequencer is free-running off a held key, never when it is
   // locked to the host's beat timeline: there the position is the song's, and
   // a key is a transposition rather than a start button. Pressing one in the
   // middle of a bar would put the pattern out of step with everything else in
   // the project and the next block would drag it back anyway.
   void seqRestart() {
      seqStopAll(); // releases whatever is sounding; the first step retriggers
      mStepPos = 0.0;
      mLastFired = -1.0e18;
      mNextOn = firstOnsetFrom(0.0);
   }

   void seqStartStep(double onsetPos) {
      const int trigger = static_cast<int>(realValue(kParamPatternTrigger));
      int base = mActivePattern.load(std::memory_order_relaxed);
      // Restart counts the new pattern from the step it takes over on, so the
      // position the step and the chain are read from moves with it.
      if (trigger == kTriggerRestart && base >= 0 && base != seqPattern())
         mStepOffset = static_cast<long>(std::floor(onsetPos + 1.0e-6));
      const long k = static_cast<long>(std::floor(onsetPos + 1.0e-6)) - mStepOffset;
      const int len = seqLength();
      // How many times round the pattern we are, which is what the chain
      // advances on, and where in it. Floor division rather than C's truncating
      // one, so a negative position -- a host that lets the playhead run before
      // bar one -- counts backwards instead of mirroring around zero.
      long cycle = k / len;
      if (k < 0 && k % len != 0)
         --cycle;
      const long idx = k - cycle * len;
      // A newly selected pattern waits for the one playing to finish, as it
      // did on the machine: the change is taken on the first step of a cycle,
      // or on whatever step the sequencer starts on. Switching on the spot
      // meant a player had to hit the bar line to the sample to stay in time.
      // Instant and Restart are for the player who wants exactly that.
      if (idx == 0 || base < 0 || trigger != kTriggerAtEnd) {
         const int taken = seqPattern();
         // The chain is walked from where its first pattern took over: the top
         // of the song when the sequencer starts, so a seek lands where it
         // should, and the takeover itself when a pattern is picked while it
         // runs, so the picked one is what plays next.
         if (base < 0 || taken != base) {
            mChainOrigin = base < 0 ? 0 : cycle;
            mChainWalk = ChainWalk{};
         }
         base = taken;
         mActivePattern.store(base, std::memory_order_relaxed);
      }
      int modes[kMaxPatterns], repeats[kMaxPatterns];
      for (int p = 0; p < kMaxPatterns; ++p) {
         modes[p] = mChainMode[p].load(std::memory_order_relaxed);
         repeats[p] = mChainRepeat[p].load(std::memory_order_relaxed);
      }
      const int pattern =
         chainPatternAt(mChainWalk, modes, repeats, base,
                        static_cast<int>(realValue(kParamChainLength)), cycle - mChainOrigin);
      mLastFired = onsetPos;
      mPlayhead.store(static_cast<int>(idx), std::memory_order_relaxed);
      mPlayingPattern.store(pattern, std::memory_order_relaxed);

      const Step st = seqStep(pattern, static_cast<int>(idx));
      if (st.note < 0)
         return; // a rest. Whatever was sounding still ends at its own gate.

      int key = 36 + st.note + 12 * st.octave + mTranspose +
                12 * static_cast<int>(realValue(kParamPatternOctave));
      key = key < 0 ? 0 : (key > 127 ? 127 : key);

      // Where this note's gate ends. A slid step holds past the *next* step's
      // start, and that overlap is the whole mechanism: the engine reads a note
      // arriving while another is held as a slide and does not retrigger.
      const double nextOnset = firstOnsetFrom(onsetPos + 1.0e-6);
      const double gate = clampv(realValue(kParamGate), 0.05, 1.0);
      const double off =
         st.slide ? nextOnset + 0.02 : onsetPos + gate * (nextOnset - onsetPos);

      // Slot B is the note a slide is moving away from. If it is somehow still
      // occupied, release it before it is overwritten -- an overwritten slot is
      // a note that never gets its note-off, and one of those is enough to make
      // every later note look like a slide for ever.
      if (mSeqKeyA >= 0) {
         if (mSeqKeyB >= 0) {
            mEngine.noteOff(0, 0, static_cast<int16_t>(mSeqKeyB), -1);
            emitNote(CLAP_EVENT_NOTE_OFF, mSeqKeyB, false);
         }
         mSeqKeyB = mSeqKeyA;
         mSeqOffB = mSeqOffA;
      }
      mSeqKeyA = key;
      mSeqOffA = off;
      mEngine.noteOnStep(static_cast<int16_t>(key), st.accent, st.vibrato);
      emitNote(CLAP_EVENT_NOTE_ON, key, st.accent);
   }

   // Note-ons before note-offs, always: releasing first would break a slide,
   // because the overlap is what the engine reads.
   void seqFireDue() {
      int guard = 0;
      while (mStepPos >= mNextOn - 1.0e-9 && guard++ <= kMaxSteps) {
         const double fired = mNextOn;
         seqStartStep(fired);
         mNextOn = firstOnsetFrom(fired + 1.0e-6);
      }
      if (mSeqKeyB >= 0 && mStepPos >= mSeqOffB - 1.0e-9) {
         mEngine.noteOff(0, 0, static_cast<int16_t>(mSeqKeyB), -1);
         emitNote(CLAP_EVENT_NOTE_OFF, mSeqKeyB, false);
         mSeqKeyB = -1;
      }
      if (mSeqKeyA >= 0 && mStepPos >= mSeqOffA - 1.0e-9) {
         mEngine.noteOff(0, 0, static_cast<int16_t>(mSeqKeyA), -1);
         emitNote(CLAP_EVENT_NOTE_OFF, mSeqKeyA, false);
         mSeqKeyA = -1;
      }
   }

   double seqNextBoundary() const {
      double b = mNextOn;
      if (mSeqKeyB >= 0 && mSeqOffB < b)
         b = mSeqOffB;
      if (mSeqKeyA >= 0 && mSeqOffA < b)
         b = mSeqOffA;
      return b;
   }

   // Everything the plugin remembers about what is pressed, dropped.
   //
   // The transpose stack is only maintained while the mode says Sequencer, and
   // the engine's held stack only while it says MIDI, so a mode change moves
   // the note stream from one to the other mid-note: the note-on went to one
   // and the note-off arrives at the other. Whichever side was holding the key
   // keeps it for ever.
   //
   // A stale transpose entry is the worse of the two, because nothing else
   // notices it: it makes the plugin believe a key is held, and a held key runs
   // the pattern with no transport. Browsing presets is enough to do it --
   // nineteen of the twenty-seven factory presets are in MIDI mode and eight
   // are in Sequencer -- and the result is a sequencer that plays on its own
   // until the plugin is reloaded.
   void forgetHeldNotes() {
      mHeldKeyCount = 0;
      mTranspose = 0;
      seqStopAll();
      mSeqRunning = false;
      mLastFired = -1.0e18;
      if (mEngine.heldCount() > 0)
         mEngine.releaseAll();
   }

   // Mode decides which side of the plugin a note event goes to, so a change to
   // it has to be reconciled at the instant it happens -- before the notes that
   // follow it, and after the ones that came before.
   //
   // Called from two places for that reason. A parameter event calls it as the
   // event is handled, which is where the ordering matters: a host that loads a
   // preset and plays a note in the same block sends the parameter first, and
   // reconciling after the whole block would release the note that had just
   // arrived. The top of process() calls it as well, because the mode also
   // moves with no event at all -- loading a preset and loading the host's
   // saved state both write the parameter table directly from the main thread.
   void syncPlayMode() {
      const bool seqMode = sequencerMode();
      if (seqMode == mLastSeqMode)
         return;
      mLastSeqMode = seqMode;
      forgetHeldNotes();
   }

   void updateSequencerClock(const clap_process_t *pr) {
      if (mForgetHeldKeys.exchange(false, std::memory_order_relaxed)) {
         mHeldKeyCount = 0;
         mTranspose = 0;
      }

      const clap_event_transport_t *tr = pr ? pr->transport : nullptr;

      // The tempo, whether or not the host is rolling, and in every mode. A
      // stopped DAW still says what the project's tempo is, and a pattern
      // running off a held key is the one case where the plugin has to work it
      // out for itself -- so reading this only while playing meant the
      // audition ran at whatever tempo the plugin last saw, or at 120 if the
      // transport had never been started since it was instantiated. And it is
      // read before the mode is: the synced delay and the FX's synced times
      // need it in MIDI mode too, and reading it after the MIDI-mode return
      // left them at 120 there whatever the project said.
      if (tr && (tr->flags & CLAP_TRANSPORT_HAS_TEMPO) && tr->tempo > 1.0)
         mTempo = tr->tempo;
      // The tempo the window puts in a dragged MIDI file. Published rather than
      // read across the threads raw.
      mTempoPublished.store(mTempo, std::memory_order_relaxed);

      if (!sequencerMode()) {
         if (mSeqRunning) {
            seqStopAll();
            mSeqRunning = false;
         }
         return;
      }

      mSwingAmt = swingAmount();
      const double perBeat = stepsPerBeat(static_cast<int>(realValue(kParamSeqRate)));

      bool playing = false;
      bool lockedToHost = false;

      if (tr && (tr->flags & CLAP_TRANSPORT_IS_PLAYING)) {
         if (tr->flags & CLAP_TRANSPORT_HAS_BEATS_TIMELINE) {
            const double beats =
               static_cast<double>(tr->song_pos_beats) / static_cast<double>(CLAP_BEATTIME_FACTOR);
            const double fromSong = beats * perBeat;
            // A loop, a seek, or the playhead dragged: the position moves by
            // something other than the time that has passed.
            //
            // Everything the sequencer has scheduled -- the pending note-offs,
            // and the record of what has already fired -- is a position on this
            // same timeline, so a jump moves all of it by the same amount. It
            // does *not* invalidate any of it.
            //
            // Getting this wrong cost two bugs in a row. Leaving the offs where
            // they were put them out of reach after a backwards jump, so their
            // notes were never released: one stale held note makes every later
            // note look like a slide, nothing retriggers, and the instrument
            // fades out over about twenty seconds. Throwing them away instead
            // killed a note that had legitimately just started -- when the loop
            // is a whole number of patterns long, the position before the jump
            // and the position after it are the *same step*, and the note
            // across the seam has to play on. Rebasing is the only answer that
            // is right in both cases.
            //
            // Half a step of tolerance: ordinary block-to-block drift is a
            // rounding error.
            if (mSeqRunning) {
               const double delta = fromSong - mStepPos;
               if (std::fabs(delta) > 0.5) {
                  mSeqOffA += delta;
                  mSeqOffB += delta;
                  mLastFired += delta;
                  // A seek lands on the step the song says, not on one shifted
                  // by the last Restart.
                  mStepOffset = 0;
               }
            }
            mStepPos = fromSong;
            lockedToHost = true;
         }
         playing = true;
      } else if (mHeldKeyCount > 0) {
         // No transport, or a stopped one: a held note runs the pattern anyway,
         // so it can be auditioned without putting the song into play.
         playing = true;
      }

      if (playing && !mSeqRunning) {
         // A free-running start begins at step one, wherever the pattern
         // happened to stop last time. What decides that is whether the
         // position is the song's -- not whether the host merely publishes a
         // beats timeline, which it does while it is stopped as well. Asking
         // the wrong question meant that in a DAW that is not rolling, a key
         // released and pressed again carried on from the middle of the
         // pattern instead of starting it over.
         if (!lockedToHost)
            mStepPos = 0.0;
         mLastFired = -1.0e18;
      }
      if (!playing && mSeqRunning)
         seqStopAll();
      mSeqRunning = playing;
      mSeqLockedToHost = lockedToHost;

      if (mSeqRunning) {
         // A last guarantee, and a cheap one. If the sequencer believes nothing
         // of its own is sounding, then nothing should be held -- in this mode
         // the engine's stack is the sequencer's alone. Anything left in it is
         // a leak from a path not thought of, and one stale note is enough to
         // wedge the instrument until it is reloaded, so it is cleared here
         // rather than trusted not to happen.
         if (mSeqKeyA < 0 && mSeqKeyB < 0 && mEngine.heldCount() > 0)
            mEngine.releaseAll();

         mNextOn = firstOnsetFrom(mStepPos);
         // Without this a block ending exactly on an onset would fire it, and
         // the next block, starting on the same position, would fire it again.
         if (mNextOn <= mLastFired + 1.0e-9)
            mNextOn = firstOnsetFrom(mLastFired + 1.0e-6);
         // And the other way round: an onset just behind us that has never
         // fired still has to. A host's loop point almost never lands on a
         // block boundary, so the first step after a loop is typically a few
         // samples in the past by the time the new position is read -- firing
         // it a fraction of a step late is right, and dropping it is not.
         const double behind = lastOnsetAtOrBefore(mStepPos);
         if (behind > mLastFired + 1.0e-9 && mStepPos - behind < 0.5)
            mNextOn = behind;
      }

      const double sr = mSampleRate > 0.0 ? mSampleRate : 48000.0;
      mFramesPerStep = 60.0 / (mTempo > 1.0 ? mTempo : 120.0) / perBeat * sr;
      if (mFramesPerStep < 8.0)
         mFramesPerStep = 8.0;
   }

   // The held stack is kept in Live mode as well as in Sequencer mode, because
   // it is what "a held key runs the pattern with no transport" is built on.
   // What Live mode drops is the transpose: the pattern plays at the pitch it
   // was written at, and Pattern Oct is what moves it.
   void pushTranspose(int16_t key) {
      if (mHeldKeyCount < static_cast<int>(sizeof(mHeldKeys) / sizeof(mHeldKeys[0])))
         mHeldKeys[mHeldKeyCount++] = key;
      mTranspose = liveMode() || mHeldKeyCount <= 0 ? 0 : mHeldKeys[mHeldKeyCount - 1] - 36;
   }

   void popTranspose(int16_t key) {
      for (int i = 0; i < mHeldKeyCount; ++i) {
         if (mHeldKeys[i] == key) {
            for (int j = i + 1; j < mHeldKeyCount; ++j)
               mHeldKeys[j - 1] = mHeldKeys[j];
            --mHeldKeyCount;
            break;
         }
      }
      mTranspose = liveMode() || mHeldKeyCount <= 0 ? 0 : mHeldKeys[mHeldKeyCount - 1] - 36;
   }

   // ------------------------------------------------------------- live map
   //
   // What a note does in Live mode, and the learning of it.
   //
   // The map is 128 relaxed atomics rather than a lock: the window writes a
   // slot when a note is learned and the audio thread reads one per note-on,
   // which is the same arrangement the pattern itself uses and for the same
   // reason. It is per instance -- two tracks of this plugin have two maps --
   // and it lives in the state blob rather than in presets, because a pad
   // layout belongs to a rig and not to a sound: browsing presets mid-set must
   // not silently remap the controller.

   // Returns true if the note was the map's and must not do anything else.
   bool liveNoteConsumed(int16_t key, uint32_t frame) {
      if (!liveMode() || key < 0 || key > 127)
         return false;

      // Learning takes priority over whatever the note is already bound to,
      // so a note can be moved from one target to another by learning it
      // again rather than by clearing it first.
      const int target = mLearnTarget.exchange(kNoteNone, std::memory_order_acq_rel);
      if (target != kNoteNone) {
         // One note, one action: a note learned onto a new target stops doing
         // whatever it did before, which is what makes the map invertible and
         // what stops a pad quietly doing two things at once.
         mNoteMap[key].store(static_cast<int8_t>(target), std::memory_order_relaxed);
#if defined(__wasm__)
         webStateChanged();
#endif
         return true;
      }

      const int action = mNoteMap[key].load(std::memory_order_relaxed);
      if (action == kNoteNone)
         return false; // an ordinary key: it runs the pattern, as written

      const int from = seqPattern();
      int want = from;
      if (action == kNotePrevPattern)
         want = steppedPattern(from, -1, kMaxPatterns);
      else if (action == kNoteNextPattern)
         want = steppedPattern(from, +1, kMaxPatterns);
      else
         want = action < 0 || action >= kMaxPatterns ? from : action;

      if (want != from)
         setPatternFromAudioThread(want, frame);
      return true;
   }

   // The Pattern parameter, moved from inside process(). It goes out to the
   // host as a proper parameter change rather than only into the table, so the
   // number under the bank follows, automation records it, and a host that is
   // showing the parameter shows the pattern that is actually playing.
   void setPatternFromAudioThread(int pattern, uint32_t frame) {
      const ParamDesc &d = paramTable()[kParamPattern];
      const double v = clampv(static_cast<double>(pattern + 1), d.min, d.max);
      mValues[kParamPattern].store(v, std::memory_order_relaxed);
      mParamsDirty.store(true, std::memory_order_relaxed);
      if (!mOut || !mOut->try_push)
         return;
      clap_event_param_gesture_t g{};
      g.header.size = sizeof(g);
      g.header.time = frame;
      g.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
      g.header.type = CLAP_EVENT_PARAM_GESTURE_BEGIN;
      g.param_id = kParamPattern;
      mOut->try_push(mOut, &g.header);

      clap_event_param_value_t ev{};
      ev.header.size = sizeof(ev);
      ev.header.time = frame;
      ev.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
      ev.header.type = CLAP_EVENT_PARAM_VALUE;
      ev.param_id = kParamPattern;
      ev.note_id = -1;
      ev.port_index = -1;
      ev.channel = -1;
      ev.key = -1;
      ev.value = v;
      mOut->try_push(mOut, &ev.header);

      g.header.type = CLAP_EVENT_PARAM_GESTURE_END;
      mOut->try_push(mOut, &g.header);
   }

   // --------------------------------------------------------- PatternAccess

   Step seqStep(int pattern, int index) const override {
      if (pattern < 0 || pattern >= kMaxPatterns || index < 0 || index >= kMaxSteps)
         return Step();
      return Step::unpack(mPattern[pattern][index].load(std::memory_order_relaxed));
   }

   void seqSetStep(int pattern, int index, const Step &step) override {
      if (pattern < 0 || pattern >= kMaxPatterns || index < 0 || index >= kMaxSteps)
         return;
      mPattern[pattern][index].store(step.pack(), std::memory_order_relaxed);
      markPatchEdited();
   }

   // Zero based; the parameter counts from one, because that is how a pattern
   // is named on every machine that has ever had more than one.
   int seqPattern() const override {
      const int n = static_cast<int>(realValue(kParamPattern)) - 1;
      return n < 0 ? 0 : (n >= kMaxPatterns ? kMaxPatterns - 1 : n);
   }

   int seqPlayingPattern() const override { return mPlayingPattern.load(std::memory_order_relaxed); }

   // While a chain runs, the pattern on screen is the one playing: the grid,
   // GEN, the MIDI drag and PREV/NEXT all act on what the player can see.
   int seqShownPattern() const override {
      const int playing = seqPlayingPattern();
      const int active = mActivePattern.load(std::memory_order_relaxed);
      const int from = active >= 0 ? active : seqPattern();
      const bool chained = mChainMode[from].load(std::memory_order_relaxed) != kChainStay;
      return chained && playing >= 0 ? playing : seqPattern();
   }

   int seqPendingPattern() const override {
      const int active = mActivePattern.load(std::memory_order_relaxed);
      const int selected = seqPattern();
      return active >= 0 && active != selected ? selected : -1;
   }

   bool seqPatternEmpty(int pattern) const override {
      if (pattern < 0 || pattern >= kMaxPatterns)
         return true;
      uint16_t packed[kMaxSteps];
      for (int i = 0; i < kMaxSteps; ++i)
         packed[i] = mPattern[pattern][i].load(std::memory_order_relaxed);
      return patternEmpty(packed);
   }

   int seqLength() const override {
      const int n = static_cast<int>(realValue(kParamSeqSteps));
      return n < 1 ? 1 : (n > kMaxSteps ? kMaxSteps : n);
   }

   int seqPlayhead() const override { return mPlayhead.load(std::memory_order_relaxed); }

   bool seqEnabled() const override { return sequencerMode(); }


   // ------------------------------------------------------- pattern generator
   //
   // A seed and six densities, turned into sixteen steps. Two things make the
   // difference between this and a random number generator wired to a piano
   // roll:
   //
   // 1. Every step draws all six of its values whether or not it uses them, so
   //    nudging one density changes only what that density controls. Turning
   //    Accents up must not reshuffle the notes, or the thing is a slot machine.
   //
   // 2. It knows a few things about bass lines. The root comes up far more
   //    often than any other degree; the first step of each beat is more likely
   //    to sound and more likely to be the root; octave jumps prefer accented
   //    notes, because accent-plus-octave is *the* gesture; and a slide into a
   //    rest is removed afterwards, because it slides into nothing.
   //
   // Uniform noise over twelve semitones does not sound like a bass line and
   // never did.

   uint32_t seqSeed() const override {
      return static_cast<uint32_t>(realValue(kParamRandSeed));
   }

   uint32_t seqSeedMax() const override {
      return static_cast<uint32_t>(paramTable()[kParamRandSeed].max);
   }

   // The - and + buttons wrap rather than stopping, which is what they always
   // did and is the right behaviour for a control whose ends mean nothing: the
   // seed is a name for a pattern, not a quantity, so there is no "too far".
   // The window passes a value it has already wrapped for that reason; this
   // clamps as well, because a host automating the parameter can send anything.
   void seqSetSeed(uint32_t seed) override {
      const ParamDesc &d = paramTable()[kParamRandSeed];
      const double v = clampv(static_cast<double>(seed), d.min, d.max);
      mValues[kParamRandSeed].store(v, std::memory_order_relaxed);
      mParamsDirty.store(true, std::memory_order_release);
      // Through the host, so automation and undo see it like any knob move.
      pushGuiEdit(kParamRandSeed, 0.0, EditKind::GestureBegin);
      pushGuiEdit(kParamRandSeed, v, EditKind::Value);
      pushGuiEdit(kParamRandSeed, 0.0, EditKind::GestureEnd);
      seqGenerate();
   }

   // --------------------------------------------------- live map, for the window

   bool seqLive() const override { return liveMode(); }

   int seqLearnTarget() const override { return mLearnTarget.load(std::memory_order_relaxed); }

   void seqSetLearnTarget(int target) override {
      mLearnTarget.store(target, std::memory_order_release);
   }

   int seqMappedNote(int target) const override {
      for (int note = 0; note < 128; ++note)
         if (mNoteMap[note].load(std::memory_order_relaxed) == target)
            return note;
      return -1;
   }

   void seqClearMap(int target) override {
      for (int note = 0; note < 128; ++note)
         if (target == kNoteNone ||
             mNoteMap[note].load(std::memory_order_relaxed) == target)
            mNoteMap[note].store(static_cast<int8_t>(kNoteNone), std::memory_order_relaxed);
   }

   void seqStepPattern(int delta) override {
      const int want = steppedPattern(seqShownPattern(), delta, kMaxPatterns);
      const ParamDesc &d = paramTable()[kParamPattern];
      const double v = clampv(static_cast<double>(want + 1), d.min, d.max);
      mValues[kParamPattern].store(v, std::memory_order_relaxed);
      mParamsDirty.store(true, std::memory_order_release);
      pushGuiEdit(kParamPattern, 0.0, EditKind::GestureBegin);
      pushGuiEdit(kParamPattern, v, EditKind::Value);
      pushGuiEdit(kParamPattern, 0.0, EditKind::GestureEnd);
   }

   void seqTranspose(int pattern, int semitones) override {
      if (pattern < 0 || pattern >= kMaxPatterns)
         return;
      uint16_t steps[kMaxSteps];
      for (int i = 0; i < kMaxSteps; ++i)
         steps[i] = mPattern[pattern][i].load(std::memory_order_relaxed);
      transposePattern(steps, semitones, mTransposeMemory[pattern]);
      for (int i = 0; i < kMaxSteps; ++i)
         mPattern[pattern][i].store(steps[i], std::memory_order_relaxed);
      markPatchEdited();
   }

   // ------------------------------------------------------------- chains

   static bool isLegacyChainParam(uint32_t id) {
      return id == kParamChainMode || id == kParamChainRepeat;
   }

   void setChain(int pattern, int mode, int repeat) {
      mChainMode[pattern].store(mode < 0 || mode >= kNumChainModes ? kChainStay : mode,
                                std::memory_order_relaxed);
      mChainRepeat[pattern].store(repeat < 1 ? 1 : (repeat > kMaxChainRepeat ? kMaxChainRepeat : repeat),
                                  std::memory_order_relaxed);
   }

   void setChainForAll(int mode, int repeat) {
      for (int p = 0; p < kMaxPatterns; ++p)
         setChain(p, mode, repeat);
   }

   // What the global parameters said before chains were per pattern.
   void setChainFromLegacy() {
      setChainForAll(static_cast<int>(realValue(kParamChainMode)),
                     static_cast<int>(realValue(kParamChainRepeat)));
   }

   // The pattern on screen's chain, as the value of the legacy parameter the
   // window draws it with.
   std::atomic<int> &chainSlot(uint32_t id) const {
      const int p = seqShownPattern();
      return id == kParamChainMode ? mChainMode[p] : mChainRepeat[p];
   }

   int seqPatternOctave() const override {
      return static_cast<int>(realValue(kParamPatternOctave));
   }

   void seqSetPatternOctave(int octaves) override {
      const ParamDesc &d = paramTable()[kParamPatternOctave];
      const double v = clampv(static_cast<double>(octaves), d.min, d.max);
      mValues[kParamPatternOctave].store(v, std::memory_order_relaxed);
      mParamsDirty.store(true, std::memory_order_release);
      pushGuiEdit(kParamPatternOctave, 0.0, EditKind::GestureBegin);
      pushGuiEdit(kParamPatternOctave, v, EditKind::Value);
      pushGuiEdit(kParamPatternOctave, 0.0, EditKind::GestureEnd);
   }

   // The pattern as a standard MIDI file, for the window to drag into the host.
   // Main thread: every read here is an atomic the audio thread publishes.
   std::string seqExportMidi() override {
      const int pat = seqShownPattern();
      uint16_t steps[kMaxSteps];
      for (int i = 0; i < kMaxSteps; ++i)
         steps[i] = mPattern[pat][i].load(std::memory_order_relaxed);

      MidiExport spec;
      spec.steps = steps;
      spec.length = seqLength();
      spec.stepsPerBeat = stepsPerBeat(static_cast<int>(realValue(kParamSeqRate)));
      spec.gate = realValue(kParamGate);
      spec.swingPercent = realValue(kParamSwing);
      spec.tempoBpm = mTempoPublished.load(std::memory_order_relaxed);
      spec.accentVelocity = realValue(kParamAccentThreshold);
      spec.patternNumber = pat + 1;

      const std::string bytes = patternToMidiFile(spec);
      if (bytes.empty())
         return std::string();
      const std::string path = midiExportPath(spec.patternNumber);
      std::string error;
      if (!writeMidiFile(path, bytes, error))
         return std::string();
      return path;
   }

   void seqGenerate() override {
      GenSettings g;
      g.seed = static_cast<uint32_t>(realValue(kParamRandSeed));
      g.scale = static_cast<int>(realValue(kParamRandScale));
      g.root = static_cast<int>(realValue(kParamRandRoot));
      g.notes = realValue(kParamRandNotes);
      g.accent = realValue(kParamRandAccent);
      g.slide = realValue(kParamRandSlide);
      g.octave = realValue(kParamRandOctave);
      g.vibrato = realValue(kParamRandVibrato);
      // The generator fills exactly the steps the sequencer will play. Its
      // draws are per step and in order, so turning Steps up extends the line
      // the same seed already described instead of replacing it.
      g.length = seqLength();

      uint16_t steps[kMaxSteps];
      generatePattern(g, steps);
      const int pattern = seqShownPattern();
      for (int i = 0; i < kMaxSteps; ++i)
         mPattern[pattern][i].store(steps[i], std::memory_order_relaxed);
      markPatchEdited();
   }

   // GEN: a new line, not the same one again.
   //
   // The seed is still a parameter and still the thing that makes a generated
   // pattern reproducible -- this only moves it first, and through the same
   // path a knob move takes, so the host sees the edit and can undo it.
   //
   // The salt is per instance and mixes a counter with the clock: two editors
   // open on two tracks must not hand out the same sequence of seeds, and
   // nothing here may live at file scope for exactly that reason.
   void seqGenerateNew() override {
      const ParamDesc &d = paramTable()[kParamRandSeed];
      const auto now = std::chrono::steady_clock::now().time_since_epoch();
      const auto ticks = std::chrono::duration_cast<std::chrono::nanoseconds>(now).count();
      const uint32_t salt = ++mGenSalt ^ static_cast<uint32_t>(ticks);
      const uint32_t seed = nextGeneratorSeed(static_cast<uint32_t>(realValue(kParamRandSeed)),
                                              salt, static_cast<uint32_t>(d.max));
      seqSetSeed(seed); // writes the parameter and regenerates
   }

   // ------------------------------------------------------------------ process

   void handleEvent(const clap_event_header_t *hdr) {
      if (!hdr || hdr->space_id != CLAP_CORE_EVENT_SPACE_ID)
         return;

      switch (hdr->type) {
      case CLAP_EVENT_NOTE_ON: {
         const auto *ev = reinterpret_cast<const clap_event_note_t *>(hdr);
         if (sequencerMode()) {
            // In Live mode the map gets first refusal: a note it knows about
            // selects a pattern and does nothing else, so a pad does not also
            // start the sequencer.
            if (liveNoteConsumed(ev->key, hdr->time))
               break;
            // The pattern is the player. A note does not sound -- it moves the
            // whole pattern, which is what the machine's own keyboard did.
            pushTranspose(ev->key);
            mSeqRestartWanted = true;
         } else {
            mEngine.noteOn(ev->port_index, ev->channel, ev->key, ev->note_id, ev->velocity);
         }
         break;
      }
      case CLAP_EVENT_NOTE_OFF: {
         const auto *ev = reinterpret_cast<const clap_event_note_t *>(hdr);
         if (sequencerMode())
            popTranspose(ev->key); // harmless for a mapped key: it is not on the stack
         else
            mEngine.noteOff(ev->port_index, ev->channel, ev->key, ev->note_id);
         break;
      }
      case CLAP_EVENT_NOTE_CHOKE: {
         const auto *ev = reinterpret_cast<const clap_event_note_t *>(hdr);
         if (sequencerMode())
            popTranspose(ev->key);
         else
            mEngine.choke(ev->port_index, ev->channel, ev->key, ev->note_id);
         break;
      }
      case CLAP_EVENT_PARAM_VALUE: {
         const auto *ev = reinterpret_cast<const clap_event_param_value_t *>(hdr);
         if (!paramById(ev->param_id))
            break;
         // An FX letter arrives as a position, 0..1, which is the range the
         // host was told about; hostDesc() says so for every parameter.
         const ParamDesc d = hostDesc(ev->param_id);
         const double value = clampv(ev->value, d.min, d.max);
         const double before = mValues[ev->param_id].exchange(value, std::memory_order_relaxed);
         mParamsDirty.store(true, std::memory_order_relaxed);
         // A slot's type decides what its letters mean, so a new type puts them
         // at its defaults, and the host is asked to re-read their names and
         // values. That is a main-thread call and this may be the audio thread,
         // so it is asked for through on_main_thread().
         if (fxTypeParamOf(ev->param_id) == ev->param_id &&
             std::lround(value) != std::lround(before)) {
            resetFxLetters(ev->param_id);
            mInfoDirty.store(true, std::memory_order_release);
            requestHostCallback();
         }
         // An old automation lane, or a render asking for a chain, sets every
         // pattern -- but only when it moves, so a host that resends the value
         // it already has does not flatten the per-pattern settings.
         if (isLegacyChainParam(ev->param_id) && value != before) {
            setChainFromLegacy();
#if defined(__wasm__)
            webStateChanged();
#endif
         }
         if (ev->param_id == kParamMode)
            syncPlayMode();
         break;
      }
      case CLAP_EVENT_PARAM_MOD: {
         const auto *ev = reinterpret_cast<const clap_event_param_mod_t *>(hdr);
         if (ev->note_id >= 0)
            break; // per-note modulation is not supported
         if (!paramById(ev->param_id))
            break;
         mMods[ev->param_id].store(ev->amount, std::memory_order_relaxed);
         mParamsDirty.store(true, std::memory_order_relaxed);
         break;
      }
      case CLAP_EVENT_MIDI: {
         const auto *ev = reinterpret_cast<const clap_event_midi_t *>(hdr);
         const uint8_t status = ev->data[0] & 0xF0;
         const int16_t channel = static_cast<int16_t>(ev->data[0] & 0x0F);
         const int16_t key = static_cast<int16_t>(ev->data[1] & 0x7F);
         const uint8_t vel = ev->data[2] & 0x7F;
         if (status == 0x90 && vel > 0) {
            if (sequencerMode()) {
               if (liveNoteConsumed(key, hdr->time))
                  break;
               pushTranspose(key);
               mSeqRestartWanted = true;
            } else {
               mEngine.noteOn(ev->port_index, channel, key, -1, vel / 127.0);
            }
         } else if (status == 0x80 || (status == 0x90 && vel == 0)) {
            if (sequencerMode())
               popTranspose(key);
            else
               mEngine.noteOff(ev->port_index, channel, key, -1);
         } else if (status == 0xB0 && ev->data[1] == 1) {
            // CC1. In MIDI mode this is the vibrato, since there is no step to
            // carry a vibrato bit.
            mEngine.setModWheel(vel / 127.0f);
         } else if (status == 0xB0 && (ev->data[1] == 120 || ev->data[1] == 123)) {
            mHeldKeyCount = 0;
            seqStopAll();
            mEngine.allSoundOff();
         }
         break;
      }
      default:
         break;
      }
   }

   clap_process_status process(const clap_process_t *pr) {
      if (!pr || pr->audio_outputs_count < 1 || pr->audio_outputs[0].channel_count < 2)
         return CLAP_PROCESS_ERROR;

      // Contained to this call; the host's FPU mode is restored on the way out.
      const ScopedNoDenormals noDenormals;

      float *outL = pr->audio_outputs[0].data32[0];
      float *outR = pr->audio_outputs[0].data32[1];
      if (!outL || !outR)
         return CLAP_PROCESS_ERROR;

      const uint32_t numFrames = pr->frames_count;
      const clap_input_events_t *in = pr->in_events;
      const uint32_t numEvents = in ? in->size(in) : 0;

      drainGuiEdits(pr->out_events, 0);

      // The user's wavetable: announce which one this block reads before
      // reading it, and make sure it was not replaced in between -- see
      // publishUserTable().
      {
         const Wavetable *table;
         do {
            table = mUserTable.load();
            mUserTableInUse.store(table);
         } while (mUserTable.load() != table);
         mEngine.setUserTable(table);
      }

      // The note output port writes into the same list, at whatever frame the
      // split loop below has reached.
      mOut = pr->out_events;
      mOutFrame = 0;

      // Before the block's events, not after them: the main thread can have
      // moved Mode since the last block, and a note arriving in this one has to
      // be handled by the mode it is actually played in.
      syncPlayMode();

      // Anything the editor has asked for since the last block. Cleared with a
      // single exchange, so a click landing during this loop is served by the
      // next block rather than lost.
      uint32_t shots = mShotRequests.exchange(0, std::memory_order_acquire);
      if (shots > kMaxShotsPerBlock)
         shots = kMaxShotsPerBlock;
      for (uint32_t i = 0; i < shots; ++i)
         mEngine.triggerShot();

      uint32_t eventIndex = 0;
      uint32_t frame = 0;
      bool clockUpdated = false;
      mEngine.beginBlock();

      while (frame < numFrames) {
         // Consume every event scheduled at or before the current frame, so
         // parameter changes and notes land sample-accurately.
         while (eventIndex < numEvents) {
            const clap_event_header_t *hdr = in->get(in, eventIndex);
            if (!hdr || hdr->time > frame)
               break;
            handleEvent(hdr);
            ++eventIndex;
         }

         // The clock is read once per block, but *after* the events landing on
         // frame 0 -- a Mode or a Rate arriving on the first sample has to be
         // seen by the first step rather than a block later, and reading it
         // before the events meant the first step of a pattern was silently
         // dropped every time the mode was switched on.
         if (!clockUpdated) {
            updateSequencerClock(pr);
            clockUpdated = true;
            // The FX's synced times follow the tempo every block, whether a
            // parameter moved or not.
            mEngine.setTempo(mTempo > 1.0 ? mTempo : 120.0);
         }

         // A key press starts the pattern over. Consumed here rather than in
         // the clock because the block is already split at every event, so the
         // restart lands on the sample the key arrived on rather than at the
         // top of the next block.
         //
         // It starts the sequencer as well as rewinding it. The clock is read
         // once per block and before this, so a key arriving anywhere but on
         // the block's first sample found `mSeqRunning` still false and the
         // restart was thrown away -- the pattern then began, a block later and
         // from wherever it had stopped, out of the clock's own start path.
         // That is the free-running case only: locked to the host's timeline a
         // key is a transposition and the position belongs to the song.
         if (mSeqRestartWanted) {
            mSeqRestartWanted = false;
            if (sequencerMode() && !mSeqLockedToHost && mHeldKeyCount > 0) {
               mOutFrame = frame;
               seqRestart();
               mSeqRunning = true;
            }
         }

         uint32_t next = numFrames;
         if (eventIndex < numEvents) {
            const clap_event_header_t *hdr = in->get(in, eventIndex);
            if (hdr && hdr->time > frame && hdr->time < numFrames)
               next = hdr->time;
         }

         if (mParamsDirty.exchange(false, std::memory_order_acq_rel))
            syncEngineParams();

         // Split the block again at the next step boundary, so a note lands on
         // the sample it is due on rather than on the next buffer.
         if (mSeqRunning) {
            mOutFrame = frame;
            seqFireDue();
            const double ahead = (seqNextBoundary() - mStepPos) * mFramesPerStep;
            if (ahead >= 0.0 && ahead < static_cast<double>(numFrames)) {
               const uint32_t at = frame + static_cast<uint32_t>(std::ceil(ahead));
               if (at > frame && at < next)
                  next = at;
            }
         }

         const uint32_t n = next - frame;
         std::memset(outL + frame, 0, n * sizeof(float));
         std::memset(outR + frame, 0, n * sizeof(float));
         mEngine.process(outL + frame, outR + frame, n);
         if (mSeqRunning)
            mStepPos += static_cast<double>(n) / mFramesPerStep;
         frame = next;
      }

      // The delay runs over the whole block rather than inside the split loop.
      // It is the last stage in the box and it has no events of its own -- the
      // splits are there so a note lands on the sample it is due on, and a
      // delay line does not care which sample a note started on. Its settings
      // are read once per block because one of them, the synced time, depends
      // on the tempo, which is a property of the block rather than of the
      // parameter table.
      //
      // The FX Master bus comes after it, which is the whole difference
      // between Master and Post: Post is the end of the instrument, Master is
      // the end of everything including the delay that was added to it. It
      // runs over the whole block too, and a note that started inside the block
      // still reaches its slots on the sample it started on: the engine counted
      // where each piece of the block began.
      syncDelayParams();
      mDelay.process(outL, outR, numFrames);
      mEngine.processMaster(outL, outR, numFrames);
      notifyTailChanged();

      // Published for the window's activity meter; the GUI never reads engine
      // state directly.
      mOut = nullptr; // nothing outside this call may push to the host's list

      mVoiceMeter.store(mEngine.activeVoiceCount(), std::memory_order_relaxed);
      mNoteCounterMeter.store(mEngine.noteCounter(), std::memory_order_relaxed);
      publishOutputPeaks(outL, outR, numFrames);

      // Sleeping while the delay is still ringing would cut its tail off, so
      // the stage gets a say in it as well as the engine.
      return mEngine.isSilent() && !mDelay.ringing() ? CLAP_PROCESS_SLEEP
                                                     : CLAP_PROCESS_CONTINUE;
   }


   // ----------------------------------------------------------- preset list
   //
   // What the window's browser shows: the factory library, which is embedded in
   // the binary, followed by whatever the user has put in their own preset
   // directory. Loading goes through the same preset-load path a host uses, so
   // there is exactly one code path for it.

   void ensurePresetList() {
      if (mPresetsScanned)
         return;
      mPresetsScanned = true;
      mPresets.clear();
      mPresetKinds.clear();
#ifdef SAEUREKISTE_WITH_GUI
      for (unsigned i = 0; i < kNumBuiltinPresets; ++i) {
         PresetData data;
         PatternData pattern;
         std::string error;
         if (!parsePreset(kBuiltinPresets[i].text, std::strlen(kBuiltinPresets[i].text), data,
                          &pattern, error))
            continue;
         GuiPreset entry;
         entry.name = data.name.empty() ? kBuiltinPresets[i].loadKey : data.name;
         entry.description = data.description;
         entry.loadKey = kBuiltinPresets[i].loadKey;
         entry.folder = kFactoryFolder;
         mPresets.push_back(entry);
         mPresetKinds.push_back(pattern.kind);
      }

      const std::string dir = userPresetDir();
      std::error_code ec;
      if (dir.empty() || !std::filesystem::is_directory(dir, ec))
         return;
      std::vector<std::pair<GuiPreset, PresetKind>> user;
      const std::string suffix = std::string(".") + kPresetExtension;
      // The library's root and one level of folders under it. One level,
      // because a preset library is a shelf rather than a filesystem and a
      // tree deep enough to get lost in is one somebody will get lost in.
      auto scan = [&](const std::filesystem::path &from, const std::string &folder) {
         std::error_code dirEc;
         for (const auto &entry : std::filesystem::directory_iterator(from, dirEc)) {
            if (!entry.is_regular_file())
               continue;
            const std::string name = entry.path().filename().string();
            if (name.size() <= suffix.size() ||
                name.compare(name.size() - suffix.size(), suffix.size(), suffix) != 0)
               continue;
            const std::string path = entry.path().string();
            PresetData data;
            PatternData pattern;
            std::string error;
            if (!parsePresetFile(path, data, &pattern, error))
               continue;
            GuiPreset item;
            item.name = data.name.empty() ? name.substr(0, name.size() - suffix.size()) : data.name;
            item.description = data.description;
            item.path = path;
            item.userContent = true;
            item.folder = folder;
            user.emplace_back(item, pattern.kind);
         }
      };
      scan(dir, std::string());
      std::vector<std::string> folders;
      for (const auto &entry : std::filesystem::directory_iterator(dir, ec))
         if (entry.is_directory())
            folders.push_back(entry.path().filename().string());
      std::sort(folders.begin(), folders.end());
      for (const auto &folder : folders)
         scan(std::filesystem::path(dir) / folder, folder);

      // Sorted by folder first so the browser's own grouping and the order the
      // arrow buttons walk in are the same order.
      std::sort(user.begin(), user.end(), [](const auto &x, const auto &y) {
         const GuiPreset &a = x.first, &b = y.first;
         return a.folder == b.folder ? a.name < b.name : a.folder < b.folder;
      });
      for (const auto &entry : user) {
         mPresets.push_back(entry.first);
         mPresetKinds.push_back(entry.second);
      }
#endif
   }

   void notePresetLoaded(uint32_t locationKind, const char *loadKey, const char *location) {
#ifdef SAEUREKISTE_WITH_GUI
      ensurePresetList();
      mCurrentPreset = -1;
      for (size_t i = 0; i < mPresets.size(); ++i) {
         const bool match =
            locationKind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN
               ? (loadKey && mPresets[i].loadKey == loadKey)
               : (location && !mPresets[i].path.empty() && mPresets[i].path == location);
         if (match) {
            mCurrentPreset = static_cast<int>(i);
            break;
         }
      }
      mPresetEdited = false;
#else
      (void)locationKind;
      (void)loadKey;
      (void)location;
#endif
   }

   // A peak meter that fell as fast as the signal would be unreadable, so the
   // published value decays towards the true peak over about 350 ms instead.
   void publishOutputPeaks(const float *l, const float *r, uint32_t frames) {
      if (frames == 0)
         return;
      float peakL = 0.0f;
      float peakR = 0.0f;
      for (uint32_t i = 0; i < frames; ++i) {
         peakL = std::max(peakL, std::fabs(l[i]));
         peakR = std::max(peakR, std::fabs(r[i]));
      }
      const double seconds = static_cast<double>(frames) / (mSampleRate > 0 ? mSampleRate : 48000.0);
      const float fall = static_cast<float>(std::exp(-seconds / 0.35));
      mFallingPeakL = std::max(peakL, mFallingPeakL * fall);
      mFallingPeakR = std::max(peakR, mFallingPeakR * fall);
      mPeakL.store(mFallingPeakL, std::memory_order_relaxed);
      mPeakR.store(mFallingPeakR, std::memory_order_relaxed);
   }

#ifdef SAEUREKISTE_WITH_GUI
   // Which windowing system this build's window speaks, and how the host's
   // parent handle reaches it. The window itself is in src/gui/gui.cpp.
#if defined(_WIN32)
   static constexpr const char *kWindowApi = CLAP_WINDOW_API_WIN32;
   static uintptr_t nativeHandle(const clap_window_t &w) {
      return reinterpret_cast<uintptr_t>(w.win32);
   }
#elif defined(__APPLE__)
   static constexpr const char *kWindowApi = CLAP_WINDOW_API_COCOA;
   static uintptr_t nativeHandle(const clap_window_t &w) {
      return reinterpret_cast<uintptr_t>(w.cocoa);
   }
#else
   static constexpr const char *kWindowApi = CLAP_WINDOW_API_X11;
   static uintptr_t nativeHandle(const clap_window_t &w) {
      return static_cast<uintptr_t>(w.x11);
   }
#endif

   // -------------------------------------------------------- GuiDelegate

   // Chain and Chain Repeat are drawn as parameters but belong to the pattern
   // on screen, so the window's reads and writes of them go there and the host
   // hears nothing about it. See kParamChainRepeat.
   // The window works in descFor()'s raw space, so it is handed an FX letter
   // as its type's value -- Hz, dB, a model -- and hands one back the same way.
   double guiParamValue(uint32_t id) const override {
      if (isLegacyChainParam(id))
         return chainSlot(id).load(std::memory_order_relaxed);
      return id < kNumParams ? typedFromStored(id, mValues[id].load(std::memory_order_relaxed))
                             : 0.0;
   }

   void guiBeginEdit(uint32_t id) override {
      if (!isLegacyChainParam(id))
         pushGuiEdit(id, 0.0, EditKind::GestureBegin);
   }

   void guiSetParam(uint32_t id, double value) override {
      if (!paramById(id))
         return;
      const ParamDesc typed = descFor(id);
      if (isLegacyChainParam(id)) {
         chainSlot(id).store(static_cast<int>(std::floor(clampv(value, typed.min, typed.max) + 0.5)),
                             std::memory_order_relaxed);
         markPatchEdited();
         return;
      }
      const ParamDesc stored = hostDesc(id);
      const double v = clampv(storedFromTyped(id, clampv(value, typed.min, typed.max)), stored.min,
                              stored.max);
      const double before = mValues[id].exchange(v, std::memory_order_relaxed);
      mParamsDirty.store(true, std::memory_order_release);
      markParamEdited(id);
      pushGuiEdit(id, v, EditKind::Value);
      // A new type puts its letters at its defaults, as it does from the host.
      // This is the main thread, so the host can be told straight away.
      if (fxTypeParamOf(id) == id && std::lround(v) != std::lround(before)) {
         resetFxLetters(id);
         mInfoDirty.store(true, std::memory_order_release);
         notifyParamValuesChanged();
      }
   }

   void guiEndEdit(uint32_t id) override {
      if (!isLegacyChainParam(id))
         pushGuiEdit(id, 0.0, EditKind::GestureEnd);
   }

   void guiOutputPeaks(float &left, float &right) const override {
      left = mPeakL.load(std::memory_order_relaxed);
      right = mPeakR.load(std::memory_order_relaxed);
   }

   uint32_t guiVoiceCount() const override {
      return mVoiceMeter.load(std::memory_order_relaxed);
   }

   // One voice, because the machine has one. The meter therefore reads as a
   // gate lamp rather than as a load, which is the honest thing for it to show.
   uint32_t guiVoiceLimit() const override { return AcidEngine::kMaxVoices; }

   // The header ornament redraws its filter curve on every note, so it needs
   // the count rather than only the gate.
   uint32_t guiEventCounter() const override {
      return mNoteCounterMeter.load(std::memory_order_relaxed);
   }

   // Clicking the version label plays one free note -- low and accented, so it
   // demonstrates what the preset actually does. The window runs on the main
   // thread and must not touch the engine, so the click is counted here and the
   // audio thread consumes the count on its next process(). request_process()
   // is what makes it work with nothing held: the engine reports silence when
   // no note is sounding, so the host may well have stopped calling process.
   void guiVersionClicked() override {
      mShotRequests.fetch_add(1, std::memory_order_relaxed);
      if (mHost && mHost->request_process)
         mHost->request_process(mHost);
   }

   // The window has taken the keyboard for its save field, so the key releases
   // the host would have turned into note-offs now go to the window instead.
   // Anything this plugin believes is held is about to be wrong.
   //
   // Only the transpose stack is dropped, and only by the audio thread, which
   // owns it: a note a host *sequencer* is playing still gets its note-off, and
   // dropping the engine's held notes would cut a clip off mid-phrase. It is
   // the keys a person is holding down that lose their release, and in
   // Sequencer mode one of those left behind runs the pattern for ever.
   void guiKeyboardTaken() override { mForgetHeldKeys.store(true, std::memory_order_relaxed); }

   std::string guiSuggestedPresetName() const override {
      if (mCurrentPreset >= 0 && mCurrentPreset < static_cast<int>(mPresets.size()))
         return mPresets[static_cast<size_t>(mCurrentPreset)].name;
      return "My Line";
   }

   // "Folder/Name" saves into a folder, creating it if it is not there; a name
   // with no slash in it saves into the library's root, which is what every
   // save did before folders existed. Typing the folder is the whole of the
   // "make a new folder" gesture -- there is no second dialog, and a folder
   // with nothing in it cannot be made, which is the right answer for
   // something whose only purpose is to hold presets.
   static void splitFolder(const std::string &input, std::string &folder, std::string &leaf) {
      const size_t cut = input.find_last_of("/\\");
      if (cut == std::string::npos) {
         folder.clear();
         leaf = input;
         return;
      }
      folder = input.substr(0, cut);
      leaf = input.substr(cut + 1);
      // Only one level: "a/b/c" is folder "a_b", preset "c".
      for (char &c : folder)
         if (c == '/' || c == '\\')
            c = '_';
      auto trim = [](std::string &s) {
         while (!s.empty() && s.front() == ' ')
            s.erase(s.begin());
         while (!s.empty() && s.back() == ' ')
            s.pop_back();
      };
      trim(folder);
      trim(leaf);
   }

   bool guiSavePreset(const std::string &input, std::string &error) override {
      // Everything the engine is currently using, written as the user's own
      // preset. Author and description are left out: they belong to whoever
      // wrote the preset this was derived from, not to this copy.
      PresetData data;
      for (uint32_t i = 0; i < kNumParams; ++i) {
         const uint32_t id = paramTable()[i].id;
         if (fxSlotWorthSaving(id))
            data.values.emplace_back(id, presetValue(id));
      }
      PatternData pattern;
      bankForPreset(pattern);
      std::string path;
      if (!writeUserPreset(input, "", data, pattern, path, error))
         return false;

      // What was just saved is what every field now shows: the Scene, and
      // the patch and the chain inside it.
      mCurrentPreset = presetIndexOf(path);
      mPresetEdited = false;
      mPatchFrom = path;
      mPatchEdited = false;
      mFxChainFrom = fxSlotsInUseCount() > 0 ? path : std::string();
      mFxEdited = false;
      return true;
   }

   // The pattern bank and the user's wavetable, which a Scene and a Patch both
   // carry.
   void bankForPreset(PatternData &pattern) {
      pattern.present = true;
      for (int i = 0; i < kMaxPatterns * kMaxSteps; ++i)
         pattern.steps[i] = mPattern[i / kMaxSteps][i % kMaxSteps].load(std::memory_order_relaxed);
      pattern.chainPresent = true;
      for (int p = 0; p < kMaxPatterns; ++p) {
         pattern.chainMode[p] = mChainMode[p].load(std::memory_order_relaxed);
         pattern.chainRepeat[p] = mChainRepeat[p].load(std::memory_order_relaxed);
      }
      userTableForPreset(pattern);
   }

   // Writes a preset into the user's library and rescans it. "Folder/Name"
   // saves into a folder, creating it if it is not there; a bare name goes into
   // `defaultFolder`, which for a Scene is the library's root, as every save
   // was before folders existed, and for the other kinds is their own shelf.
   // The selection of every field is kept by identity, so the rescan moves no
   // field off what it showed.
   bool writeUserPreset(const std::string &input, const std::string &defaultFolder,
                        PresetData &data, const PatternData &pattern, std::string &path,
                        std::string &error) {
      std::string folder, name;
      splitFolder(input, folder, name);
      if (name.empty()) {
         error = "Give the preset a name after the folder.";
         return false;
      }
      if (input.find_first_of("/\\") == std::string::npos)
         folder = defaultFolder;
      path = plugincore::userPresetPathIn(presetContext(), folder, name);
      if (path.empty()) {
         error = "No user preset directory: neither XDG_CONFIG_HOME nor HOME is set.";
         return false;
      }
      data.name = name;
      if (!writePresetFile(path, formatPreset(data, &pattern), error))
         return false;
      const std::string current =
         mCurrentPreset >= 0 && mCurrentPreset < static_cast<int>(mPresets.size())
            ? presetIdentity(mPresets[static_cast<size_t>(mCurrentPreset)])
            : std::string();
      mPresetsScanned = false;
      ensurePresetList();
      mCurrentPreset = presetIndexOf(current);
      return true;
   }

   // What a preset file holds for a parameter: real units, which for an FX
   // letter are only known through its slot's type.
   double presetValue(uint32_t id) const {
      const double stored = mValues[id].load(std::memory_order_relaxed);
      return isFxLetterParam(id) ? paramToReal(descFor(id), typedFromStored(id, stored)) : stored;
   }

   // An empty FX slot is left out of a preset file: loading a preset starts
   // from the defaults, where every slot is empty, so its eleven lines would
   // say nothing. Everything that is not an FX slot parameter is written.
   bool fxSlotWorthSaving(uint32_t id) const {
      const int slot = fxSlotOfParam(id);
      return slot < 0 || fxSlotType(slot) != 0;
   }

#endif // SAEUREKISTE_WITH_GUI

   // ------------------------------------------------------ the FX structure
   //
   // Adding, removing and moving are edits to the chain rather than to the
   // sound: they write the same parameters the page does, on the main thread,
   // and then ask the host to re-read them -- names included, because moving a
   // slot changes what "Slot 3 Cutoff" is called and what it does.
   //
   // The engine runs the slots in index order, so a slot's index is its place
   // in the chain, and the window keeps the used ones packed at the front. A
   // host can still switch a slot in the middle Off, which leaves a gap; a gap
   // is not a place, so everything below counts the slots that hold an effect
   // rather than assuming there are none.
   //
   // The cost is the one thing to know before automating a slot: a lane follows
   // the slot, not the effect, so moving an effect to another place in the chain
   // moves its lane with it. A chain is edited while it is being built, not
   // mid-take.
   int fxSlotType(int slot) const {
      return static_cast<int>(std::lround(
         mValues[fxParamId(slot, kFxFieldType)].load(std::memory_order_relaxed)));
   }

   // The slots that hold an effect, in chain order. A slot whose type is Off is
   // not in the chain, so a gap is not a position: what the page numbers is
   // this list, and what the engine runs is this list, in this order.
   int fxSlotsInUse(int *out) const {
      int n = 0;
      for (int s = 0; s < kNumFxSlots; ++s)
         if (fxSlotType(s) > 0)
            out[n++] = s;
      return n;
   }

   // Where `slot` sits in the chain, or -1 when it is not in it.
   int fxPlaceOf(int slot) const {
      int slots[kNumFxSlots];
      const int n = fxSlotsInUse(slots);
      for (int i = 0; i < n; ++i)
         if (slots[i] == slot)
            return i;
      return -1;
   }

   // Every stored value, in the order the fields are declared. Safe to copy
   // between slots as they are: a letter is a position along its type, and
   // after the copy both slots hold the same type.
   void copyFxSlot(int dst, int src) {
      for (int f = 0; f < kFxParamsPerSlot; ++f)
         mValues[fxParamId(dst, f)].store(
            mValues[fxParamId(src, f)].load(std::memory_order_relaxed),
            std::memory_order_relaxed);
   }

   // An empty slot, back to the defaults, so ADD always starts from the same
   // place. The type goes first: a letter's default is its type's.
   void clearFxSlot(int slot) {
      mValues[fxParamId(slot, kFxFieldType)].store(0.0, std::memory_order_relaxed);
      for (int f = 1; f < kFxParamsPerSlot; ++f) {
         const uint32_t id = fxParamId(slot, f);
         mValues[id].store(hostDesc(id).def, std::memory_order_relaxed);
      }
   }

   void fxStructureChanged() {
      mPresetEdited = true;
      mFxEdited = true;
      mParamsDirty.store(true, std::memory_order_release);
      mInfoDirty.store(true, std::memory_order_release);
      notifyParamValuesChanged();
   }

   int fxSlotsInUseCount() const {
      int slots[kNumFxSlots];
      return fxSlotsInUse(slots);
   }

   // Where a new effect goes: at the end of the chain, which is the slot after
   // the last effect, or -- when the host has left the far end of the pool
   // full -- the first gap. -1 when every slot is in use.
   int fxAppendSlot() const {
      int slots[kNumFxSlots];
      const int n = fxSlotsInUse(slots);
      if (n >= kNumFxSlots)
         return -1;
      int slot = n > 0 ? slots[n - 1] + 1 : 0;
      if (slot >= kNumFxSlots) {
         slot = 0;
         while (fxSlotType(slot) != 0)
            ++slot;
      }
      return slot;
   }

#ifdef SAEUREKISTE_WITH_GUI
   // A new effect is a Saturator on the master bus: the end of the chain is
   // the one place every chain has, and an insert that landed in front of the
   // ladder would change the sound before its own knobs were touched.
   void windowFxAdd() override {
      const int slot = fxAppendSlot();
      if (slot < 0)
         return;
      const uint32_t typeId = fxParamId(slot, kFxFieldType);
      mValues[typeId].store(static_cast<double>(SlotType::Saturator), std::memory_order_relaxed);
      resetFxLetters(typeId);
      const int kMaster = static_cast<int>(ChainPosition::Master);
      mValues[fxParamId(slot, kFxFieldPosition)].store(kMaster, std::memory_order_relaxed);
      mValues[fxParamId(slot, kFxFieldBand)].store(0.0, std::memory_order_relaxed);
      mValues[fxParamId(slot, kFxFieldMix)].store(1.0, std::memory_order_relaxed);
      mValues[fxParamId(slot, kFxFieldBypass)].store(0.0, std::memory_order_relaxed);
      mEffectFrom[static_cast<size_t>(slot)].clear();
      mEffectEdited[static_cast<size_t>(slot)] = false;
      fxStructureChanged();
   }

   void windowFxRemove(int slot) override {
      int slots[kNumFxSlots];
      const int n = fxSlotsInUse(slots);
      const int at = fxPlaceOf(slot);
      if (at < 0)
         return;
      // The ones after it move up into the gap, so the chain stays packed and a
      // slot's index stays its place. The engine fades the last one out on its
      // own: its type goes Off and its voice keeps running for the glide.
      for (int i = at; i + 1 < n; ++i) {
         copyFxSlot(slots[i], slots[i + 1]);
         mEffectFrom[static_cast<size_t>(slots[i])] = mEffectFrom[static_cast<size_t>(slots[i + 1])];
         mEffectEdited[static_cast<size_t>(slots[i])] =
            mEffectEdited[static_cast<size_t>(slots[i + 1])];
      }
      clearFxSlot(slots[n - 1]);
      mEffectFrom[static_cast<size_t>(slots[n - 1])].clear();
      mEffectEdited[static_cast<size_t>(slots[n - 1])] = false;
      fxStructureChanged();
   }

   void windowFxMove(int slot, int delta) override {
      int slots[kNumFxSlots];
      const int n = fxSlotsInUse(slots);
      const int at = fxPlaceOf(slot);
      const int to = at + delta;
      if (at < 0 || to < 0 || to >= n || delta == 0)
         return;
      const int other = slots[to];
      for (int f = 0; f < kFxParamsPerSlot; ++f) {
         const uint32_t a = fxParamId(slot, f), b = fxParamId(other, f);
         const double av = mValues[a].load(std::memory_order_relaxed);
         const double bv = mValues[b].load(std::memory_order_relaxed);
         mValues[a].store(bv, std::memory_order_relaxed);
         mValues[b].store(av, std::memory_order_relaxed);
      }
      std::swap(mEffectFrom[static_cast<size_t>(slot)], mEffectFrom[static_cast<size_t>(other)]);
      std::swap(mEffectEdited[static_cast<size_t>(slot)],
                mEffectEdited[static_cast<size_t>(other)]);
      fxStructureChanged();
   }

   // ------------------------------------------- Patch, FX chain and Effect
   //
   // The window's other three preset fields. The Scene field is the shared
   // GuiDelegate's preset calls, unchanged.

   PresetKind windowPresetKind(int index) const override {
      return index >= 0 && index < static_cast<int>(mPresetKinds.size())
                ? mPresetKinds[static_cast<size_t>(index)]
                : PresetKind::Scene;
   }

   int windowCurrentPreset(PresetKind kind, int slot) const override {
      switch (kind) {
      case PresetKind::Patch: return presetIndexOf(mPatchFrom);
      case PresetKind::FxChain: return presetIndexOf(mFxChainFrom);
      case PresetKind::Effect:
         return slot >= 0 && slot < kNumFxSlots ? presetIndexOf(mEffectFrom[static_cast<size_t>(slot)])
                                                 : -1;
      case PresetKind::Scene:
      default: return mCurrentPreset;
      }
   }

   bool windowPresetEdited(PresetKind kind, int slot) const override {
      switch (kind) {
      case PresetKind::Patch: return mPatchEdited;
      case PresetKind::FxChain: return mFxEdited;
      case PresetKind::Effect:
         return slot >= 0 && slot < kNumFxSlots && mEffectEdited[static_cast<size_t>(slot)];
      case PresetKind::Scene:
      default: return mPresetEdited;
      }
   }

   // Loads preset `index` as `kind`, whatever kind of file it is: the Patch
   // field lists Scenes as well as Patches, because every Scene has a patch in
   // it, and a Scene loaded there gives up its sound and its patterns only.
   void windowLoadPresetAs(int index, PresetKind kind, int slot) override {
      if (index < 0 || index >= static_cast<int>(mPresets.size()))
         return;
      if (kind == PresetKind::Scene) {
         guiLoadPreset(index);
         return;
      }
      const GuiPreset entry = mPresets[static_cast<size_t>(index)];
      PresetData preset;
      PatternData pattern;
      std::string error;
      const bool read =
         entry.loadKey.empty()
            ? parsePresetFile(entry.path, preset, &pattern, error)
            : readBuiltinPreset(entry.loadKey.c_str(), preset, pattern, error);
      if (!read)
         return;
      const std::string from = presetIdentity(entry);
      if (kind == PresetKind::Patch)
         loadPatch(preset, pattern, from);
      else if (kind == PresetKind::FxChain)
         loadFxChain(preset, from);
      else
         loadEffect(slot, preset, from);
   }

   bool windowSavePresetAs(PresetKind kind, int slot, const std::string &input,
                           std::string &error) override {
      if (kind == PresetKind::Scene)
         return guiSavePreset(input, error);
      PresetData data;
      PatternData pattern;
      pattern.kind = kind;
      std::string folder;
      if (kind == PresetKind::Patch) {
         // Everything a Scene has but the FX.
         for (uint32_t i = 0; i < kNumParams; ++i)
            if (!isFxParam(paramTable()[i].id))
               data.values.emplace_back(paramTable()[i].id, presetValue(paramTable()[i].id));
         bankForPreset(pattern);
         folder = kPatchFolder;
      } else if (kind == PresetKind::FxChain) {
         // The slots that hold an effect, and the two crossovers. Loading one
         // empties the chain first, so the empty slots need no lines.
         for (uint32_t id = kParamFxFirst; id < kNumParams; ++id)
            if (fxSlotWorthSaving(id))
               data.values.emplace_back(id, presetValue(id));
         data.description = "Effects: what each one is, where it sits in the signal path, and "
                            "the two band crossovers.";
         folder = kFxChainFolder;
      } else {
         if (slot < 0 || slot >= kNumFxSlots || fxSlotType(slot) == 0) {
            error = "There is no effect in that slot.";
            return false;
         }
         // One slot, written as slot 1 so it can go into any slot, without its
         // Position: where an effect sits belongs to the chain it is put in.
         for (int f : {static_cast<int>(kFxFieldType), static_cast<int>(kFxFieldBand),
                       static_cast<int>(kFxFieldMix)})
            data.values.emplace_back(fxParamId(0, f), presetValue(fxParamId(slot, f)));
         for (int l = 0; l < kFxLetters; ++l)
            data.values.emplace_back(fxParamId(0, kFxFieldA + l),
                                     presetValue(fxParamId(slot, kFxFieldA + l)));
         // One shelf per type, so the browser groups them by what they are.
         folder = std::string(paramTable()[fxParamId(0, kFxFieldType)]
                                 .enumNames[fxSlotType(slot)]) +
                  " Effects";
      }
      std::string path;
      if (!writeUserPreset(input, folder, data, pattern, path, error))
         return false;
      if (kind == PresetKind::Patch) {
         mPatchFrom = path;
         mPatchEdited = false;
      } else if (kind == PresetKind::FxChain) {
         mFxChainFrom = path;
         mFxEdited = false;
      } else {
         mEffectFrom[static_cast<size_t>(slot)] = path;
         mEffectEdited[static_cast<size_t>(slot)] = false;
      }
      return true;
   }

   std::string windowSuggestedName(PresetKind kind, int slot) const override {
      const int cur = windowCurrentPreset(kind, slot);
      if (cur >= 0)
         return mPresets[static_cast<size_t>(cur)].name;
      switch (kind) {
      case PresetKind::Patch: return "My Patch";
      case PresetKind::FxChain: return "My Effects";
      case PresetKind::Effect:
         return slot >= 0 && slot < kNumFxSlots && fxSlotType(slot) > 0
                   ? std::string("My ") +
                        paramTable()[fxParamId(0, kFxFieldType)].enumNames[fxSlotType(slot)]
                   : std::string("My Effect");
      case PresetKind::Scene:
      default: return guiSuggestedPresetName();
      }
   }

   // --------------------------------------------------- folders and packs
   //
   // The browser groups the library by folder and can write a whole folder out
   // as one file, or read one back in. The format is the shared one -- see
   // plugincore::formatPresetPack -- and it carries each preset's *text*
   // rather than a re-serialised copy, which is what keeps this plugin's
   // pattern lines intact across a round trip through a format that knows
   // nothing about them.

   bool guiPresetFoldersSupported() const override { return true; }

   std::string guiPackPathFor(const std::string &folder) const override {
      const std::string dir = plugincore::presetPackDir(presetContext());
      if (dir.empty())
         return {};
      std::string stem = plugincore::presetFileStem(folder.empty() ? std::string("presets")
                                                                   : folder);
      if (stem.empty())
         stem = "presets";
      return dir + "/" + stem + "." + plugincore::presetPackExtension(presetContext());
   }

   std::vector<std::string> guiPresetPacks() const override {
      std::vector<std::string> out;
      const std::string dir = plugincore::presetPackDir(presetContext());
      std::error_code ec;
      if (dir.empty() || !std::filesystem::is_directory(dir, ec))
         return out;
      const std::string suffix = "." + plugincore::presetPackExtension(presetContext());
      for (const auto &entry : std::filesystem::directory_iterator(dir, ec)) {
         if (!entry.is_regular_file())
            continue;
         const std::string name = entry.path().filename().string();
         if (name.size() > suffix.size() &&
             name.compare(name.size() - suffix.size(), suffix.size(), suffix) == 0)
            out.push_back(entry.path().string());
      }
      std::sort(out.begin(), out.end());
      return out;
   }

   bool guiExportPack(const std::string &folder, const std::string &path,
                      std::string &error) override {
      ensurePresetList();
      std::vector<plugincore::PresetPackEntry> entries;
      for (const auto &preset : mPresets) {
         if (preset.folder != folder)
            continue;
         plugincore::PresetPackEntry e;
         e.name = preset.name;
         if (!preset.loadKey.empty()) {
            // A factory preset lives in the binary rather than on disk.
            for (unsigned i = 0; i < kNumBuiltinPresets; ++i)
               if (preset.loadKey == kBuiltinPresets[i].loadKey)
                  e.text = kBuiltinPresets[i].text;
         } else {
            std::ifstream file(preset.path, std::ios::binary);
            if (!file)
               continue;
            std::ostringstream buf;
            buf << file.rdbuf();
            e.text = buf.str();
         }
         if (!e.text.empty())
            entries.push_back(e);
      }
      if (entries.empty()) {
         error = "That folder has no presets in it.";
         return false;
      }
      const std::string text = plugincore::formatPresetPack(
         presetContext(), folder.empty() ? std::string("Presets") : folder, entries);
      return writePresetFile(path, text, error);
   }

   // A folder of foreign pattern files. The walk and the parsing are in
   // abl.cpp; all that belongs here is where the presets go and telling the
   // library to look again afterwards.
   bool importPatternFolder(const std::string &root, std::string &folder, std::string &error) {
      if (importPatternFiles(root, userPresetDir(), folder, error) == 0)
         return false;
      mPresets.clear();
      mPresetsScanned = false;
      ensurePresetList();
      return true;
   }

   bool guiImportPack(const std::string &path, std::string &folder, std::string &error) override {
      // A directory, or a file with a pattern format's extension, is not a
      // pack. The browser's IMPORT menu offers all of them through this one
      // call because what comes out the far end is the same thing either way:
      // a new shelf of presets in the user library.
      std::error_code dirEc;
      std::string ext = std::filesystem::path(path).extension().string();
      for (char &c : ext)
         c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
      if (std::filesystem::is_directory(path, dirEc) || ext == ".pat" || ext == ".mid" ||
          ext == ".midi")
         return importPatternFolder(path, folder, error);

      std::string packName;
      std::vector<plugincore::PresetPackEntry> entries;
      if (!plugincore::parsePresetPackFile(presetContext(), path, packName, entries, error))
         return false;
      if (packName.empty())
         packName = std::filesystem::path(path).stem().string();

      // The pack's own name is the folder, with a number after it when that
      // folder already exists -- importing the same pack twice gives two
      // folders rather than a mixture of both versions in one.
      const std::string dir = userPresetDir();
      if (dir.empty()) {
         error = "No user preset directory: neither XDG_CONFIG_HOME nor HOME is set.";
         return false;
      }
      std::string stem = plugincore::presetFileStem(packName);
      if (stem.empty())
         stem = "pack";
      std::string unique = stem;
      std::error_code ec;
      for (int n = 2; n < 100 && std::filesystem::exists(std::filesystem::path(dir) / unique, ec);
           ++n)
         unique = stem + "_" + std::to_string(n);

      int written = 0;
      for (const auto &entry : entries) {
         const std::string file =
            plugincore::userPresetPathIn(presetContext(), unique, entry.name);
         if (file.empty())
            continue;
         std::string werr;
         if (writePresetFile(file, entry.text, werr))
            ++written;
         else
            error = werr;
      }
      if (written == 0) {
         if (error.empty())
            error = "Nothing in the pack could be written.";
         return false;
      }

      folder = unique;
      mPresets.clear();
      mPresetsScanned = false;
      ensurePresetList();
      return true;
   }

   const std::vector<GuiPreset> &guiPresets() const override { return mPresets; }
   int guiCurrentPreset() const override { return mCurrentPreset; }
   bool guiPresetEdited() const override { return mPresetEdited; }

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

   // -------------------------------------------------------------- WindowHost

   // The window changed height because its collapsible section opened or
   // closed. A CLAP editor cannot resize itself, so this asks: the hints go
   // first because the aspect ratio the host is holding the window to has just
   // changed, and a request measured against the old one would be snapped
   // straight back.
   void windowRequestResize(uint32_t width, uint32_t height) override {
      if (!mHost)
         return;
      auto *hostGui =
         static_cast<const clap_host_gui_t *>(mHost->get_extension(mHost, CLAP_EXT_GUI));
      if (!hostGui)
         return;
      if (hostGui->resize_hints_changed)
         hostGui->resize_hints_changed(mHost);
      if (hostGui->request_resize)
         hostGui->request_resize(mHost, width, height);
   }

   bool windowAdvancedOpen() const override {
      return mAdvancedOpen.load(std::memory_order_relaxed);
   }

   void windowSetAdvancedOpen(bool open) override {
      mAdvancedOpen.store(open, std::memory_order_relaxed);
   }

   // The control that belongs to a waveform, or none for the machine's two.
   static uint32_t waveControl(int wave) {
      switch (wave) {
      case kWavePulse:
         return kParamPulseWidth;
      case kWaveWavetable:
         return kParamWtPosition;
      case kWaveTriangle:
         return kParamTriSkew;
      case kWaveSine:
         return kParamSineBend;
      case kWaveNoise:
         return kParamNoiseGrain;
      default:
         return kNoWaveControl;
      }
   }

   uint64_t windowWaveKey() const override {
      const int wave = static_cast<int>(realValue(kParamWaveform));
      const uint32_t control = waveControl(wave);
      const double value = control == kNoWaveControl ? 0.0 : effective(control);
      uint64_t bits = 0;
      std::memcpy(&bits, &value, sizeof(bits));
      uint64_t key = static_cast<uint64_t>(wave);
      key = key * 131u + static_cast<uint64_t>(realValue(kParamWavetable));
      key = key * 1000003u + mUserTableGeneration.load(std::memory_order_relaxed);
      return key * 0x9E3779B97F4A7C15ull ^ bits;
   }

   void windowWaveCycle(float *out, int n, std::string &caption) override {
      // The controls as the engine has them, with the host's modulation on
      // top, so the display follows a modulator and not only the knob.
      EngineParams p;
      p.waveform = static_cast<int>(realValue(kParamWaveform));
      p.pulseWidth = static_cast<float>(realValue(kParamPulseWidth)) * 0.01f;
      p.wtPosition = static_cast<float>(realValue(kParamWtPosition));
      p.triSkew = static_cast<float>(realValue(kParamTriSkew));
      p.sineBend = static_cast<float>(realValue(kParamSineBend));
      p.noiseGrain = static_cast<float>(realValue(kParamNoiseGrain));
      const int index = static_cast<int>(realValue(kParamWavetable));
      std::lock_guard<std::mutex> lock(mTableMutex);
      const Wavetable *table =
         index < kNumBuiltinTables ? &builtinTable(index) : mUserTable.load();
      AcidEngine::drawCycle(p, table, out, n);
      if (p.waveform != kWaveWavetable)
         caption.clear();
      else if (index < kNumBuiltinTables)
         caption = builtinTable(index).name;
      else if (table && !table->empty())
         caption = "User: " + table->name;
      else
         caption = "User: none loaded";
   }

   uint32_t windowWaveParam() const override {
      return waveControl(static_cast<int>(realValue(kParamWaveform)));
   }

   // ------------------------------------------------------- the table selector

   // Sets a parameter the way the window's own edits do, so the host hears
   // about it and records it.
   void setFromEditor(uint32_t id, double value) {
      guiBeginEdit(id);
      guiSetParam(id, value);
      guiEndEdit(id);
   }

   // The user's table's name, or empty when none is loaded.
   std::string userTableName() {
      std::lock_guard<std::mutex> lock(mTableMutex);
      const Wavetable *table = mUserTable.load();
      return table && !table->empty() ? table->name : std::string();
   }

   bool tableIsUser() const {
      return static_cast<int>(realValue(kParamWavetable)) == kTableUser;
   }

   void windowTableRows(std::vector<TableRow> &rows) override {
      rows.clear();
      const int index = static_cast<int>(realValue(kParamWavetable));
      rows.push_back({TableRow::Kind::Heading, "BUILT-IN", std::string(), 0, false});
      for (int t = 0; t < kNumBuiltinTables; ++t)
         rows.push_back({TableRow::Kind::Table, builtinTable(t).name,
                         "builtin:" + std::to_string(t), 1, index == t});

      const std::string folder = windowTableFolder();
      rows.push_back({TableRow::Kind::Heading, "USER", std::string(), 0, false});
      const std::string current = tableIsUser() ? userTableName() : std::string();
      const std::vector<TableFile> files = listWavetableFolder(folder);
      for (const TableFile &f : files) {
         if (f.folder)
            rows.push_back({TableRow::Kind::Folder, f.label, f.path, f.depth + 1, false});
         else
            rows.push_back({TableRow::Kind::Table, f.label, "file:" + f.path, f.depth + 1,
                            !current.empty() && tableNameFor(f.path) == current});
      }
      if (files.empty())
         rows.push_back({TableRow::Kind::Note,
                         folder.empty() ? std::string("No user folder: HOME is not set")
                                        : "No WAV files in " + folder + " yet",
                         std::string(), 1, false});
   }

   bool windowSelectTable(const std::string &key, std::string &error) override {
      if (key.compare(0, 8, "builtin:") == 0) {
         const int t = std::atoi(key.c_str() + 8);
         if (t < 0 || t >= kNumBuiltinTables)
            return false;
         setFromEditor(kParamWavetable, static_cast<double>(t));
      } else if (key.compare(0, 5, "file:") == 0) {
         const std::string relative = key.substr(5);
         const std::string path =
            (std::filesystem::u8path(windowTableFolder()) / std::filesystem::u8path(relative))
               .u8string();
         std::vector<int16_t> stored;
         int frames = 0;
         if (!readWavetableWav(path, stored, frames, error))
            return false;
         auto table = std::make_unique<Wavetable>();
         if (!table->build(stored.data(), frames)) {
            error = "the file has no usable cycle in it";
            return false;
         }
         table->name = tableNameFor(relative);
         publishUserTable(std::move(table));
         setFromEditor(kParamWavetable, static_cast<double>(kTableUser));
      } else {
         return false;
      }
      if (static_cast<int>(realValue(kParamWaveform)) != kWaveWavetable)
         setFromEditor(kParamWaveform, static_cast<double>(kWaveWavetable));
      return true;
   }

   void windowStepTable(int direction) override {
      // Every table in list order: the built-in ones, then the folder's files.
      std::vector<std::string> keys;
      for (int t = 0; t < kNumBuiltinTables; ++t)
         keys.push_back("builtin:" + std::to_string(t));
      const std::string current = tableIsUser() ? userTableName() : std::string();
      int at = tableIsUser() ? -1 : static_cast<int>(realValue(kParamWavetable));
      for (const TableFile &f : listWavetableFolder(windowTableFolder())) {
         if (f.folder)
            continue;
         if (!current.empty() && tableNameFor(f.path) == current)
            at = static_cast<int>(keys.size());
         keys.push_back("file:" + f.path);
      }
      int next;
      if (at < 0) // a user table from outside the folder sits between the two
         next = direction > 0 ? kNumBuiltinTables : kNumBuiltinTables - 1;
      else
         next = at + (direction > 0 ? 1 : -1);
      if (next < 0 || next >= static_cast<int>(keys.size()))
         return;
      std::string error;
      windowSelectTable(keys[static_cast<size_t>(next)], error);
   }

   std::string windowTableLabel() const override {
      const int index = static_cast<int>(realValue(kParamWavetable));
      if (index < kNumBuiltinTables)
         return builtinTable(index).name;
      std::lock_guard<std::mutex> lock(mTableMutex);
      const Wavetable *table = mUserTable.load();
      if (!table || table->empty())
         return "User";
      const size_t slash = table->name.find_last_of('/');
      return slash == std::string::npos ? table->name : table->name.substr(slash + 1);
   }

   std::string windowTableFolder() override {
      const std::string dir = userWavetableDir();
      if (!dir.empty()) {
         std::error_code ec;
         std::filesystem::create_directories(std::filesystem::u8path(dir), ec);
      }
      return dir;
   }

   bool windowLoadWavetable(const std::string &path, std::string &error) override {
      std::vector<int16_t> stored;
      int frames = 0;
      if (!readWavetableWav(path, stored, frames, error))
         return false;
      auto table = std::make_unique<Wavetable>();
      if (!table->build(stored.data(), frames)) {
         error = "the file has no usable cycle in it";
         return false;
      }
      table->name = std::filesystem::u8path(path).stem().u8string();
      publishUserTable(std::move(table));
      setFromEditor(kParamWavetable, static_cast<double>(kTableUser));
      if (static_cast<int>(realValue(kParamWaveform)) != kWaveWavetable)
         setFromEditor(kParamWaveform, static_cast<double>(kWaveWavetable));
      return true;
   }

   // ----------------------------------------------------------- gui extension

   static bool guiIsApiSupported(const clap_plugin_t *, const char *api, bool isFloating) {
      // Embedded X11 only. A floating window would mean owning a top-level
      // window and its focus behaviour, which is the host's job here.
      return !isFloating && api && std::strcmp(api, kWindowApi) == 0;
   }

   static bool guiGetPreferredApi(const clap_plugin_t *, const char **api, bool *isFloating) {
      *api = kWindowApi;
      *isFloating = false;
      return true;
   }

   static bool guiCreate(const clap_plugin_t *p, const char *api, bool isFloating) {
      if (!guiIsApiSupported(p, api, isFloating))
         return false;
      SaeureKistePlugin *plug = self(p);
      if (plug->mGui)
         return true;
      plug->ensurePresetList();
      plug->mGui = saeurekiste::createGui(*plug, *plug, *plug);
      if (!plug->mGui)
         return false;
      plug->startGuiClock();
      return true;
   }

   static void guiDestroy(const clap_plugin_t *p) {
      SaeureKistePlugin *plug = self(p);
      plug->stopGuiClock();
      delete plug->mGui;
      plug->mGui = nullptr;
   }

   static bool guiSetScale(const clap_plugin_t *p, double scale) {
#if defined(__APPLE__)
      // The cocoa API works in logical sizes and has no scale to set; the view
      // applies the Retina factor itself. Host resizing still zooms.
      (void)p;
      (void)scale;
      return false;
#else
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui)
         return false;
      plug->mGui->setScale(scale);
      return true;
#endif
   }

   static bool guiGetSize(const clap_plugin_t *p, uint32_t *width, uint32_t *height) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui)
         return false;
      plug->mGui->size(width, height);
      return true;
   }

   // The window resizes by zooming: one layout, one cairo scale, so it keeps
   // its aspect ratio and the host is told so. adjust_size snaps whatever the
   // host proposes to the nearest size the window can take, and set_size then
   // takes it.
   static bool guiCanResize(const clap_plugin_t *) { return true; }

   static bool guiGetResizeHints(const clap_plugin_t *p, clap_gui_resize_hints_t *hints) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui || !hints)
         return false;
      uint32_t w = 0, h = 0;
      plug->mGui->designSize(&w, &h);
      hints->can_resize_horizontally = true;
      hints->can_resize_vertically = true;
      hints->preserve_aspect_ratio = true;
      hints->aspect_ratio_width = w;
      hints->aspect_ratio_height = h;
      return true;
   }

   static bool guiAdjustSize(const clap_plugin_t *p, uint32_t *width, uint32_t *height) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui || !width || !height)
         return false;
      plug->mGui->fitSize(width, height);
      return true;
   }

   static bool guiSetSize(const clap_plugin_t *p, uint32_t width, uint32_t height) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui)
         return false;
      return plug->mGui->resize(width, height);
   }

   static bool guiSetParent(const clap_plugin_t *p, const clap_window_t *window) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui || !window || std::strcmp(window->api, kWindowApi) != 0)
         return false;
      return plug->mGui->embed(nativeHandle(*window));
   }

   static bool guiSetTransient(const clap_plugin_t *p, const clap_window_t *window) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui || !window || std::strcmp(window->api, kWindowApi) != 0)
         return false;
      return plug->mGui->setTransientFor(nativeHandle(*window));
   }

   static void guiSuggestTitle(const clap_plugin_t *p, const char *title) {
      SaeureKistePlugin *plug = self(p);
      if (plug->mGui)
         plug->mGui->setTitle(title);
   }

   static bool guiShow(const clap_plugin_t *p) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui)
         return false;
      plug->mGui->show();
      return true;
   }

   static bool guiHide(const clap_plugin_t *p) {
      SaeureKistePlugin *plug = self(p);
      if (!plug->mGui)
         return false;
      plug->mGui->hide();
      return true;
   }

   // ------------------------------------------------------------- gui clock
   //
   // The window is repainted from the host's timer, which is the main thread
   // and so the only place CLAP allows GUI work. Hosts are not required to
   // offer timers, though, and a window that never repaints is useless -- so
   // there is a fallback thread with its own X11 connection for those.

   static void guiOnTimer(const clap_plugin_t *p, clap_id timerId) {
      SaeureKistePlugin *plug = self(p);
      if (plug->mGui && timerId == plug->mTimerId)
         plug->mGui->tick();
   }

   void startGuiClock() {
      if (mHost) {
         auto *timer = static_cast<const clap_host_timer_support_t *>(
            mHost->get_extension(mHost, CLAP_EXT_TIMER_SUPPORT));
         if (timer && timer->register_timer && timer->register_timer(mHost, 33, &mTimerId))
            return;
      }
      mTimerId = CLAP_INVALID_ID;
#if defined(__APPLE__)
      // Not a thread on macOS: AppKit may only be touched from the main
      // thread, so the fallback is a timer on the main run loop, which is
      // what a host timer would have been.
      CFRunLoopTimerContext context{};
      context.info = this;
      mGuiTimer = CFRunLoopTimerCreate(
         kCFAllocatorDefault, CFAbsoluteTimeGetCurrent() + 0.033, 0.033, 0, 0,
         [](CFRunLoopTimerRef, void *info) {
            auto *plug = static_cast<SaeureKistePlugin *>(info);
            if (plug->mGui)
               plug->mGui->tick();
         },
         &context);
      if (mGuiTimer)
         CFRunLoopAddTimer(CFRunLoopGetMain(), mGuiTimer, kCFRunLoopCommonModes);
      return;
#endif
#if defined(__wasm__)
      // The editor module ticks the window from the page's animation frame;
      // there are no threads.
      return;
#else
      mGuiThreadRun.store(true, std::memory_order_release);
      mGuiThread = std::thread([this] {
         while (mGuiThreadRun.load(std::memory_order_acquire)) {
            if (mGui)
               mGui->tick();
            std::this_thread::sleep_for(std::chrono::milliseconds(33));
         }
      });
#endif
   }

   void stopGuiClock() {
#if defined(__APPLE__)
      if (mGuiTimer) {
         CFRunLoopTimerInvalidate(mGuiTimer);
         CFRelease(mGuiTimer);
         mGuiTimer = nullptr;
         return;
      }
#endif
#if !defined(__wasm__)
      if (mGuiThreadRun.exchange(false, std::memory_order_acq_rel)) {
         if (mGuiThread.joinable())
            mGuiThread.join();
         return;
      }
#endif
      if (mHost && mTimerId != CLAP_INVALID_ID) {
         auto *timer = static_cast<const clap_host_timer_support_t *>(
            mHost->get_extension(mHost, CLAP_EXT_TIMER_SUPPORT));
         if (timer && timer->unregister_timer)
            timer->unregister_timer(mHost, mTimerId);
      }
      mTimerId = CLAP_INVALID_ID;
   }
#endif // SAEUREKISTE_WITH_GUI

#if defined(__wasm__)
#include "web/plugin_web.inc"
#endif

   // ---------------------------------------------------------------- extensions

   const void *getExtension(const char *id) const {
      static const clap_plugin_params_t kParamsExt = {
         paramsCount, paramsGetInfo, paramsGetValue, paramsValueToText, paramsTextToValue,
         paramsFlush};
      static const clap_plugin_audio_ports_t kAudioPortsExt = {audioPortsCount, audioPortsGet};
      static const clap_plugin_note_ports_t kNotePortsExt = {notePortsCount, notePortsGet};
      static const clap_plugin_state_t kStateExt = {stateSave, stateLoad};
      static const clap_plugin_tail_t kTailExt = {tailGet};
      static const clap_plugin_voice_info_t kVoiceInfoExt = {voiceInfoGet};
      static const clap_plugin_preset_load_t kPresetLoadExt = {presetLoadFromLocation};
#ifdef SAEUREKISTE_WITH_GUI
      static const clap_plugin_gui_t kGuiExt = {
         guiIsApiSupported, guiGetPreferredApi, guiCreate,      guiDestroy,
         guiSetScale,       guiGetSize,         guiCanResize,   guiGetResizeHints,
         guiAdjustSize,     guiSetSize,         guiSetParent,   guiSetTransient,
         guiSuggestTitle,   guiShow,            guiHide};
      static const clap_plugin_timer_support_t kTimerExt = {guiOnTimer};
#endif

      if (std::strcmp(id, CLAP_EXT_PARAMS) == 0)
         return &kParamsExt;
      if (std::strcmp(id, CLAP_EXT_AUDIO_PORTS) == 0)
         return &kAudioPortsExt;
      if (std::strcmp(id, CLAP_EXT_NOTE_PORTS) == 0)
         return &kNotePortsExt;
      if (std::strcmp(id, CLAP_EXT_STATE) == 0)
         return &kStateExt;
      if (std::strcmp(id, CLAP_EXT_TAIL) == 0)
         return &kTailExt;
      if (std::strcmp(id, CLAP_EXT_VOICE_INFO) == 0)
         return &kVoiceInfoExt;
      if (std::strcmp(id, CLAP_EXT_PRESET_LOAD) == 0 ||
          std::strcmp(id, CLAP_EXT_PRESET_LOAD_COMPAT) == 0)
         return &kPresetLoadExt;
#ifdef SAEUREKISTE_WITH_GUI
      if (std::strcmp(id, CLAP_EXT_GUI) == 0)
         return &kGuiExt;
      if (std::strcmp(id, CLAP_EXT_TIMER_SUPPORT) == 0)
         return &kTimerExt;
#endif
#if defined(__wasm__) && defined(SAEUREKISTE_WITH_GUI)
      if (std::strcmp(id, kWebMirrorExtension) == 0)
         return static_cast<const WebMirror *>(this);
#elif defined(__wasm__)
      if (const void *ext = webExtension(id))
         return ext;
#endif
      return nullptr;
   }

   clap_plugin_t mPlugin{};
   const clap_host_t *mHost = nullptr;

   std::atomic<double> mValues[kNumParams];
   std::atomic<double> mMods[kNumParams];
   std::atomic<bool> mParamsDirty{true};
   // An FX slot's type changed, or the chain was rebuilt, so the host's cached
   // names for the letters are stale and have to be re-read on the main thread.
   std::atomic<bool> mInfoDirty{false};
   // Between activate() and deactivate(): decides how far a rescan may go.
   std::atomic<bool> mActive{false};
   // The tail the host was last told about; see notifyTailChanged().
   double mTailReported = 0.0;
   std::atomic<uint32_t> mVoiceMeter{0};
   std::atomic<uint32_t> mNoteCounterMeter{0};
   // Free phrases requested by the editor, drained by the audio thread. Capped
   // per block so that a stuck mouse button cannot spawn thousands in one go.
   static constexpr uint32_t kMaxShotsPerBlock = 4;
   std::atomic<uint32_t> mShotRequests{0};
   std::atomic<float> mPeakL{0.0f};
   std::atomic<float> mPeakR{0.0f};
   float mFallingPeakL = 0.0f; // audio thread only
   float mFallingPeakR = 0.0f;

   // The sequencer. The pattern is read by the audio thread and written by the
   // window, one relaxed atomic word per step.
   std::atomic<uint16_t> mPattern[kMaxPatterns][kMaxSteps];
   std::atomic<int> mPlayhead{-1};
   // Which pattern is sounding. Written by the audio thread when a step fires
   // and read by the window, which draws the bank grid from it; -1 when the
   // sequencer is not running.
   std::atomic<int> mPlayingPattern{-1};
   // The selected pattern as the audio thread last took it, which is what the
   // chain is counted from. Lags the Pattern parameter until the playing
   // pattern reaches its end; -1 when the sequencer is not running.
   std::atomic<int> mActivePattern{-1};
   // Each pattern's chain mode and repeat count. Written by the window and by
   // loads, read by the audio thread at every step. Mutable because the window
   // reaches them through a const accessor that picks the slot.
   mutable std::atomic<int> mChainMode[kMaxPatterns];
   mutable std::atomic<int> mChainRepeat[kMaxPatterns];
   // Where the running chain is and the cycle it was walked from. Audio thread
   // only.
   ChainWalk mChainWalk;
   long mChainOrigin = 0;
   // One per pattern, so transposing one and looking at another does not lose
   // the first one's shape. Main thread only.
   TransposeMemory mTransposeMemory[kMaxPatterns];
   // Where the pattern last restarted, in steps, when Trigger is Restart. The
   // step and the chain cycle are counted from here. Audio thread only.
   long mStepOffset = 0;
   // Whether the window's collapsible panel section is open. Not a parameter
   // and not part of a preset -- it is how the editor was left, nothing about
   // the sound -- but it belongs in the plugin's state so a reopened project
   // looks the way it was closed.
   std::atomic<bool> mAdvancedOpen{false};
   bool mSeqRunning = false;
   double mStepPos = 0.0;      // absolute position, in steps
   double mNextOn = 0.0;
   double mLastFired = -1.0e18;
   double mSwingAmt = 0.0;
   double mFramesPerStep = 1000.0;
   double mTempo = 120.0;
   std::atomic<double> mTempoPublished{120.0};
   int mSeqKeyA = -1;          // the sounding note
   int mSeqKeyB = -1;          // the one a slide is moving away from
   double mSeqOffA = 0.0;
   double mSeqOffB = 0.0;
   int mTranspose = 0;
   // Live mode's pattern map: what each of the 128 MIDI notes does, as a
   // NoteAction or a pattern index. Written by the window when a note is
   // learned and read by the audio thread once per note-on.
   std::atomic<int8_t> mNoteMap[128];
   // The target the next note will be bound to, or kNoteNone. Armed by the
   // window, cleared by the audio thread when it takes a note.
   std::atomic<int> mLearnTarget{kNoteNone};

   // What sequencerMode() said on the previous block, so a change can be seen.
   bool mLastSeqMode = false;
   // Advanced on every GEN press, so two presses in the same nanosecond still
   // differ. Per instance, never a global -- see CLAUDE.md.
   uint32_t mGenSalt = 0;
   // Whether the host's beat timeline is driving the position, rather than a
   // held key, which decides whether a key press may restart the pattern.
   bool mSeqLockedToHost = false;
   // A note-on arrived in Sequencer mode; the pattern restarts on it.
   bool mSeqRestartWanted = false;
   // The host's event list for this block, and the frame the split loop has
   // reached in it. Null outside process().
   const clap_output_events_t *mOut = nullptr;
   uint32_t mOutFrame = 0;
   int mHeldKeyCount = 0;
   int mHeldKeys[16] = {0};
   // Set by the editor when it takes the keyboard, consumed by the audio
   // thread; see guiKeyboardTaken().
   std::atomic<bool> mForgetHeldKeys{false};

   ParamEdit mEditQueue[kEditQueueSize];
   std::atomic<uint32_t> mEditWrite{0};
   std::atomic<uint32_t> mEditRead{0};

   bool mPresetsScanned = false;
   int mCurrentPreset = -1;
   // The other three preset fields. Each remembers the preset it came from by
   // identity -- the load key of a factory preset, the path of a file -- rather
   // than by index, because a save rescans the library and moves every index
   // after the new file. See presetIdentity().
   std::string mPatchFrom, mFxChainFrom;
   std::array<std::string, kNumFxSlots> mEffectFrom;
   bool mPatchEdited = false, mFxEdited = false;
   std::array<bool, kNumFxSlots> mEffectEdited{};
   // The kind of every entry in mPresets, in the same order.
   std::vector<PresetKind> mPresetKinds;
   bool mPresetEdited = false;
   // What the window's browser lists. Empty in a build without a window; the
   // host's preset loads still look it up.
   std::vector<GuiPreset> mPresets;
#ifdef SAEUREKISTE_WITH_GUI
   Gui *mGui = nullptr;
   clap_id mTimerId = CLAP_INVALID_ID;
#if !defined(__wasm__)
   std::thread mGuiThread;
#endif
   std::atomic<bool> mGuiThreadRun{false};
#if defined(__APPLE__)
   CFRunLoopTimerRef mGuiTimer = nullptr; // the fallback clock on macOS
#endif
#endif

   // The user's wavetable; see publishUserTable(). The list owns every table
   // that might still be read and the mutex guards it against the editor's
   // fallback thread as well as the main thread.
   mutable std::mutex mTableMutex;
   std::vector<std::unique_ptr<Wavetable>> mTables;
   std::atomic<const Wavetable *> mUserTable{nullptr};
   std::atomic<const Wavetable *> mUserTableInUse{nullptr};
   std::atomic<uint32_t> mUserTableGeneration{0};

   AcidEngine mEngine;
   DelayStage mDelay;
   double mSampleRate = 48000.0;
};

// ------------------------------------------------------------- plugin factory

namespace {

uint32_t factoryCount(const clap_plugin_factory_t *) { return 1; }

const clap_plugin_descriptor_t *factoryGetDescriptor(const clap_plugin_factory_t *,
                                                     uint32_t index) {
   return index == 0 ? &kDescriptor : nullptr;
}

const clap_plugin_t *factoryCreate(const clap_plugin_factory_t *, const clap_host_t *host,
                                   const char *pluginId) {
   if (!host || !clap_version_is_compatible(host->clap_version))
      return nullptr;
   if (!pluginId || std::strcmp(pluginId, kPluginId) != 0)
      return nullptr;
   auto *plug = new SaeureKistePlugin(host);
   return plug->clapPlugin();
}

} // namespace

const clap_plugin_factory_t gPluginFactory = {factoryCount, factoryGetDescriptor, factoryCreate};

} // namespace saeurekiste

// --------------------------------------------------------------------- entry
//
// The clap_entry structure itself is not here: it is assembled per plugin
// format from the three functions below, so that the .clap and the .vst3 can be
// built from one copy of the plugin. See entry.h.

extern "C" {

bool saeurekisteEntryInit(const char *) { return true; }
void saeurekisteEntryDeinit() {}

const void *saeurekisteEntryGetFactory(const char *factoryId) {
   if (!factoryId)
      return nullptr;
   if (std::strcmp(factoryId, CLAP_PLUGIN_FACTORY_ID) == 0)
      return &saeurekiste::gPluginFactory;
   if (std::strcmp(factoryId, CLAP_PRESET_DISCOVERY_FACTORY_ID) == 0 ||
       std::strcmp(factoryId, CLAP_PRESET_DISCOVERY_FACTORY_ID_COMPAT) == 0)
      return saeurekiste::presetDiscoveryFactory();
   return nullptr;
}
}
