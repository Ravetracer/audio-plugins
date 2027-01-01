// Tunoize's offline renderer and self-test. Everything goes through the built
// .clap, as a host would do it.
//
//   tunoize-render --plugin Tunoize.clap --selftest [--part 1..4]
//      the parts do not depend on each other and can run side by side
//   tunoize-render --plugin Tunoize.clap --list
//   tunoize-render --plugin Tunoize.clap --out x.wav [--in y.wav] [--preset NAME]
//                  [--param key=text ...] [--ramp key=from:to ...] [--seconds 12]
//                  [--rate 48000] [--bpm 120]
//   tunoize-render --plugin Tunoize.clap --all --outdir DIR [same options]
//
// Without --in the track is a small loop of its own. --in reads 16-bit or
// float WAV at its own rate.

#include <clap/clap.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <iterator>
#include <string>
#include <utility>
#include <vector>

#if defined(_WIN32)
#   include <windows.h>
#else
#   include <dlfcn.h>
#endif

#include "params.h"
#include "presets_generated.h"
#include "tunoize.h"

using namespace tunoize;

namespace {

constexpr double kPi = 3.14159265358979323846;
int gPass = 0, gFail = 0;

void check(bool ok, const std::string &what, const std::string &detail = "") {
   std::printf("%s  %s%s%s%s\n", ok ? "PASS" : "FAIL", what.c_str(), detail.empty() ? "" : "  (",
               detail.c_str(), detail.empty() ? "" : ")");
   (ok ? gPass : gFail)++;
}
std::string num(double v, const char *unit = "") {
   char b[64];
   std::snprintf(b, sizeof(b), "%.1f%s", v, unit);
   return b;
}

// ------------------------------------------------------------------- the host

const clap_host_params_t kHostParams = {[](const clap_host_t *, clap_param_rescan_flags) {},
                                        [](const clap_host_t *, clap_id, clap_param_clear_flags) {},
                                        [](const clap_host_t *) {}};
const clap_host_t kHost = {CLAP_VERSION_INIT, nullptr, "tunoize-render", "Ravetracer", "", "1",
                           [](const clap_host_t *, const char *id) -> const void * {
                              return std::strcmp(id, CLAP_EXT_PARAMS) ? nullptr : &kHostParams;
                           },
                           [](const clap_host_t *) {}, [](const clap_host_t *) {},
                           [](const clap_host_t *) {}};

const clap_plugin_entry_t *gEntry = nullptr;

bool loadPlugin(const std::string &path) {
#if defined(_WIN32)
   HMODULE lib = LoadLibraryA(path.c_str());
   void *sym = lib ? reinterpret_cast<void *>(GetProcAddress(lib, "clap_entry")) : nullptr;
#else
   void *lib = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
   void *sym = lib ? dlsym(lib, "clap_entry") : nullptr;
#endif
   gEntry = static_cast<const clap_plugin_entry_t *>(sym);
   return gEntry && gEntry->init(path.c_str());
}

struct Audio {
   std::vector<float> l, r;
   size_t size() const { return l.size(); }
};

struct Event {
   uint32_t frame;
   uint32_t id;
   double value;
   bool mod = false;
};

struct Run {
   double rate = 48000.0;
   double bpm = 120.0;
   bool playing = true;
   uint32_t block = 256;
};

class Instance {
public:
   Instance() {
      const auto *factory =
         static_cast<const clap_plugin_factory_t *>(gEntry->get_factory(CLAP_PLUGIN_FACTORY_ID));
      plugin = factory->create_plugin(factory, &kHost, kPluginId);
      plugin->init(plugin);
      params = ext<clap_plugin_params_t>(CLAP_EXT_PARAMS);
   }
   ~Instance() { plugin->destroy(plugin); }
   template <typename T> const T *ext(const char *id) const {
      return static_cast<const T *>(plugin->get_extension(plugin, id));
   }

   void set(uint32_t id, double value) { // raw
      pending.clear();
      pending.push_back({0, id, value});
      Feed feed{this, {}};
      feed.build(0, 1);
      const clap_input_events_t in = feed.events();
      const clap_output_events_t out = {nullptr, [](const clap_output_events_t *, const clap_event_header_t *) { return true; }};
      params->flush(plugin, &in, &out);
      pending.clear();
   }
   void real(uint32_t id, double value) { set(id, realToParam(paramTable()[id], value)); }
   double get(uint32_t id) const {
      double v = 0.0;
      params->get_value(plugin, id, &v);
      return v;
   }
   bool preset(const char *key) {
      const auto *load = ext<clap_plugin_preset_load_t>(CLAP_EXT_PRESET_LOAD);
      return load && load->from_location(plugin, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, nullptr, key);
   }

   // No stations, no noises: what a test does not ask for is silent.
   void bare(int band, double tune = 0.5) {
      set(kParamBand, band);
      real(kParamTune, tune);
      for (uint32_t i = 0; i < kNumNoises; ++i)
         real(kParamStatic + i, 0.0);
      for (int s = 0; s < kNumStations; ++s)
         real(stationLevelParam(s), 0.0);
      real(kParamFading, 0.0);
      real(kParamInterference, 0.0);
      real(kParamDrive, 0.0);
      set(kParamSpeaker, kSpeakerOff);
      real(kParamFlywheel, 1.0);
   }
   void station(int s, double pos, double width, double level) {
      real(stationPosParam(s), pos);
      real(stationWidthParam(s), width * 100.0);
      real(stationLevelParam(s), level);
   }

   Audio run(const Audio &in, const Run &how, std::vector<Event> events = {}) {
      pending = std::move(events);
      Audio out = in;
      plugin->activate(plugin, how.rate, 1, std::max<uint32_t>(how.block, 1));
      plugin->start_processing(plugin);
      for (size_t pos = 0; pos < in.size(); pos += how.block) {
         const uint32_t n = static_cast<uint32_t>(std::min<size_t>(how.block, in.size() - pos));
         float *inPtr[2] = {const_cast<float *>(in.l.data()) + pos, const_cast<float *>(in.r.data()) + pos};
         float *outPtr[2] = {out.l.data() + pos, out.r.data() + pos};
         clap_audio_buffer_t ib{}, ob{};
         ib.data32 = inPtr;
         ob.data32 = outPtr;
         ib.channel_count = ob.channel_count = 2;
         clap_event_transport_t t{};
         t.header.size = sizeof(t);
         t.header.type = CLAP_EVENT_TRANSPORT;
         t.flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE |
                   (how.playing ? static_cast<uint32_t>(CLAP_TRANSPORT_IS_PLAYING) : 0u);
         t.tempo = how.bpm;
         t.song_pos_beats = static_cast<clap_beattime>(
            (how.playing ? static_cast<double>(pos) / how.rate * how.bpm / 60.0 : 0.0) * CLAP_BEATTIME_FACTOR);
         Feed feed{this, {}};
         feed.build(static_cast<uint32_t>(pos), n);
         const clap_input_events_t ie = feed.events();
         const clap_output_events_t oe = {nullptr, [](const clap_output_events_t *, const clap_event_header_t *) { return true; }};
         clap_process_t p{};
         p.steady_time = static_cast<int64_t>(pos);
         p.frames_count = n;
         p.transport = &t;
         p.audio_inputs = &ib;
         p.audio_outputs = &ob;
         p.audio_inputs_count = p.audio_outputs_count = 1;
         p.in_events = &ie;
         p.out_events = &oe;
         plugin->process(plugin, &p);
      }
      plugin->stop_processing(plugin);
      plugin->deactivate(plugin);
      pending.clear();
      return out;
   }

   const clap_plugin_t *plugin;
   const clap_plugin_params_t *params;

private:
   union Any {
      clap_event_header_t header;
      clap_event_param_value_t value;
      clap_event_param_mod_t mod;
   };
   struct Feed {
      Instance *owner;
      std::vector<Any> list;
      void build(uint32_t from, uint32_t n) {
         for (const Event &e : owner->pending) {
            if (e.frame < from || e.frame >= from + n)
               continue;
            Any a{};
            if (e.mod) {
               a.mod.header.size = sizeof(a.mod);
               a.mod.header.type = CLAP_EVENT_PARAM_MOD;
               a.mod.param_id = e.id;
               a.mod.amount = e.value;
            } else {
               a.value.header.size = sizeof(a.value);
               a.value.header.type = CLAP_EVENT_PARAM_VALUE;
               a.value.param_id = e.id;
               a.value.value = e.value;
            }
            a.header.time = e.frame - from;
            a.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            list.push_back(a);
         }
      }
      clap_input_events_t events() {
         return {this,
                 [](const clap_input_events_t *l) {
                    return static_cast<uint32_t>(static_cast<Feed *>(l->ctx)->list.size());
                 },
                 [](const clap_input_events_t *l, uint32_t i) {
                    return static_cast<const clap_event_header_t *>(&static_cast<Feed *>(l->ctx)->list[i].header);
                 }};
      }
   };
   std::vector<Event> pending;
};

// --------------------------------------------------------------------- audio

Audio silence(double seconds, double rate) {
   Audio a;
   a.l.assign(static_cast<size_t>(seconds * rate), 0.0f);
   a.r = a.l;
   return a;
}
Audio tone(double seconds, double rate, double hz, double level = 0.25) {
   Audio a = silence(seconds, rate);
   for (size_t i = 0; i < a.size(); ++i)
      a.l[i] = a.r[i] = static_cast<float>(level * std::sin(2.0 * kPi * hz * static_cast<double>(i) / rate));
   return a;
}

// A small loop: kick, hat, a bass line and a chord.
Audio loop(double seconds, double rate, double bpm) {
   Audio a = silence(seconds, rate);
   static const double kBass[] = {55.0, 55.0, 65.41, 49.0};
   static const double kChord[4][3] = {{220, 261.63, 329.63}, {220, 261.63, 329.63}, {261.63, 329.63, 392}, {196, 246.94, 293.66}};
   uint32_t rnd = 1;
   double kick = 0.0;
   for (size_t i = 0; i < a.size(); ++i) {
      const double t = static_cast<double>(i) / rate, beat = t * bpm / 60.0;
      const int bar = static_cast<int>(beat / 4.0) % 4;
      const double inBeat = (beat - std::floor(beat)) * 60.0 / bpm;
      const double inHalf = (beat * 2.0 - std::floor(beat * 2.0)) * 30.0 / bpm;
      kick = inBeat < 1.5 / rate ? 0.0 : kick + 2.0 * kPi * (48.0 + 130.0 * std::exp(-inBeat * 32.0)) / rate;
      rnd = rnd * 1664525u + 1013904223u;
      const double white = static_cast<double>(rnd >> 8) / 8388608.0 - 1.0;
      const double k = 0.55 * std::exp(-inBeat * 8.0) * std::sin(kick);
      const double h = (static_cast<int>(beat * 2.0) & 1) ? 0.1 * std::exp(-inHalf * 50.0) * white : 0.0;
      double b = 0.0, cl = 0.0, cr = 0.0;
      for (int n = 1; n < 6; ++n)
         b += std::sin(2.0 * kPi * kBass[bar] * n * t) / n;
      b *= 0.13 * std::exp(-inHalf * 5.0);
      for (int c = 0; c < 3; ++c)
         for (int n = 1; n < 9; ++n) {
            cl += std::sin(2.0 * kPi * kChord[bar][c] * n * t) / n;
            cr += std::sin(2.0 * kPi * kChord[bar][c] * 1.004 * n * t) / n;
         }
      a.l[i] = static_cast<float>(k + h + b + 0.05 * cl);
      a.r[i] = static_cast<float>(k + h + b + 0.05 * cr);
   }
   return a;
}

double rmsDb(const std::vector<float> &x, size_t from = 0, size_t to = SIZE_MAX) {
   to = std::min(to, x.size());
   double s = 0.0;
   for (size_t i = from; i < to; ++i)
      s += static_cast<double>(x[i]) * x[i];
   return 10.0 * std::log10(s / static_cast<double>(std::max<size_t>(1, to - from)) + 1e-30);
}
double peakOf(const Audio &a) {
   double p = 0.0;
   for (size_t i = 0; i < a.size(); ++i)
      p = std::max({p, std::fabs(static_cast<double>(a.l[i])), std::fabs(static_cast<double>(a.r[i]))});
   return p;
}
bool finite(const Audio &a) {
   for (size_t i = 0; i < a.size(); ++i)
      if (!std::isfinite(a.l[i]) || !std::isfinite(a.r[i]))
         return false;
   return true;
}
// Level of one frequency, in dB of a sine's amplitude.
double toneDb(const std::vector<float> &x, double hz, double rate, size_t from = 0) {
   double re = 0.0, im = 0.0;
   const size_t n = x.size() - from;
   for (size_t i = 0; i < n; ++i) {
      const double w = 0.5 - 0.5 * std::cos(2.0 * kPi * static_cast<double>(i) / static_cast<double>(n));
      re += w * x[from + i] * std::cos(2.0 * kPi * hz * static_cast<double>(i) / rate);
      im += w * x[from + i] * std::sin(2.0 * kPi * hz * static_cast<double>(i) / rate);
   }
   return 20.0 * std::log10(4.0 * std::sqrt(re * re + im * im) / static_cast<double>(n) + 1e-15);
}
bool same(const Audio &a, const Audio &b) { return a.l == b.l && a.r == b.r; }

bool writeWav(const std::string &path, const Audio &a, double rate) {
   std::ofstream f(path, std::ios::binary);
   const uint32_t bytes = static_cast<uint32_t>(a.size() * 8), sr = static_cast<uint32_t>(rate);
   auto u32 = [&](uint32_t v) { f.write(reinterpret_cast<const char *>(&v), 4); };
   auto u16 = [&](uint16_t v) { f.write(reinterpret_cast<const char *>(&v), 2); };
   f.write("RIFF", 4); u32(36 + bytes); f.write("WAVEfmt ", 8); u32(16); u16(3); u16(2);
   u32(sr); u32(sr * 8); u16(8); u16(32); f.write("data", 4); u32(bytes);
   for (size_t i = 0; i < a.size(); ++i) {
      f.write(reinterpret_cast<const char *>(&a.l[i]), 4);
      f.write(reinterpret_cast<const char *>(&a.r[i]), 4);
   }
   return static_cast<bool>(f);
}

bool readWav(const std::string &path, Audio &a, double &rate) {
   std::ifstream f(path, std::ios::binary);
   const std::string d((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
   if (d.size() < 44 || d.compare(0, 4, "RIFF") || d.compare(8, 4, "WAVE"))
      return false;
   uint16_t format = 0, channels = 0, bits = 0;
   for (size_t at = 12; at + 8 <= d.size();) {
      uint32_t size = 0;
      std::memcpy(&size, &d[at + 4], 4);
      const size_t body = at + 8;
      if (!d.compare(at, 4, "fmt ") && body + 16 <= d.size()) {
         uint32_t sr = 0;
         std::memcpy(&format, &d[body], 2);
         std::memcpy(&channels, &d[body + 2], 2);
         std::memcpy(&sr, &d[body + 4], 4);
         std::memcpy(&bits, &d[body + 14], 2);
         rate = sr;
      } else if (!d.compare(at, 4, "data")) {
         const bool isFloat = bits == 32 && format != 1;
         if (!channels || (!isFloat && bits != 16))
            return false;
         const size_t step = static_cast<size_t>(bits / 8) * channels;
         const size_t n = std::min<size_t>(size, d.size() - body) / step;
         auto get = [&](size_t i, int c) {
            const char *p = &d[body + i * step + static_cast<size_t>(c * bits / 8)];
            float v;
            int16_t s;
            if (isFloat) {
               std::memcpy(&v, p, 4);
               return v;
            }
            std::memcpy(&s, p, 2);
            return static_cast<float>(s) / 32768.0f;
         };
         for (size_t i = 0; i < n; ++i) {
            a.l.push_back(get(i, 0));
            a.r.push_back(get(i, channels > 1 ? 1 : 0));
         }
         return n > 0;
      }
      at = body + size + (size & 1);
   }
   return false;
}

// ------------------------------------------------------------------ self-test

void selftest(int part) { // 0 is all of it
   auto wanted = [&](int n) { return part == 0 || part == n; };
   const Run std48;
   static const char *const kBands[] = {"AM", "SW", "FM", "Digital"};
   const Audio music = loop(2.0, 48000.0, 120.0);

   if (wanted(1)) { // Mix
      Instance p;
      p.preset("kitchen_am");
      p.real(kParamMix, 0.0);
      check(same(p.run(music, std48), music), "Mix at 0 % is the track, bit for bit");
      p.real(kParamMix, 1.0);
      check(!same(p.run(music, std48), music), "Mix at 100 % is the radio");
      // Faded out in the middle of the run, it must end as the track again.
      const Audio faded = p.run(music, std48, {{24000, kParamMix, 0.0}});
      check(std::equal(faded.l.begin() + 48000, faded.l.end(), music.l.begin() + 48000),
            "after a fade to 0 % nothing of the radio is left");
   }

   for (int band = 0; wanted(1) && band < kNumBands; ++band) { // the mask
      const std::string b = std::string(kBands[band]) + ": ";
      Instance p;
      const Audio sine = tone(1.5, 48000.0, 1000.0);
      const size_t from = 24000;
      p.bare(band, 0.5);
      check(peakOf(p.run(sine, std48)) < 1e-6, b + "without stations or noise it is silent");
      p.station(0, 0.5, 0.1, 1.0);
      const double in = toneDb(p.run(sine, std48).l, 1000.0, 48000.0, from);
      check(std::fabs(in - -12.04) < 1.5, b + "on a station the track is there", num(in, " dB of -12.0"));
      double last = in;
      bool falling = true;
      std::string shades;
      if (band != kBandDigital) { // digital loses whole frames instead of level
         for (double level : {0.75, 0.5, 0.25}) {
            p.station(0, 0.5, 0.1, level);
            const double v = toneDb(p.run(sine, std48).l, 1000.0, 48000.0, from);
            falling = falling && v < last - 1.0;
            shades += num(v - in, " ");
            last = v;
         }
         check(falling, b + "a weaker station is a quieter track", shades + "dB");
      }
      p.station(0, 0.5, 0.1, 1.0);
      p.real(kParamTune, 0.5 + 0.1);
      check(peakOf(p.run(sine, std48)) < 1e-6, b + "beside the station nothing of it is left");

      // The noise, and how a station pushes it away.
      p.real(kParamStatic, 0.62);
      const double beside = rmsDb(p.run(silence(1.5, 48000.0), std48).l, from);
      p.real(kParamTune, 0.5);
      const double on = rmsDb(p.run(silence(1.5, 48000.0), std48).l, from);
      check(beside > -34.0 && beside < -12.0, b + "static between the stations", num(beside, " dB"));
      check(on < beside - 20.0, b + "a station quiets it", num(on - beside, " dB"));
   }

   if (wanted(2)) { // every noise by itself, scrubbed over the whole dial
      static const char *const kNames[] = {"Static", "Crackle", "Whistle", "Morse", "Data", "Buzz", "Hum", "Dial Noise"};
      for (int i = 0; i < kNumNoises; ++i) {
         Instance p;
         p.bare(kBandSW, 0.0);
         p.real(kParamStatic + static_cast<uint32_t>(i), 0.8);
         std::vector<Event> sweep;
         for (uint32_t k = 0; k < 400; ++k)
            sweep.push_back({k * 480, kParamTune, k / 399.0});
         const double v = rmsDb(p.run(silence(4.0, 48000.0), std48, sweep).l);
         check(v > -50.0 && v < -8.0, std::string(kNames[i]) + " alone is heard", num(v, " dB"));
      }
   }

   if (wanted(2)) { // a whistle falls to its carrier and rises behind it
      Instance p;
      p.bare(kBandAM, 0.5);
      p.station(0, 0.5, 0.1, 1.0);
      p.real(kParamWhistle, 0.8);
      auto pitch = [&](double tune) {
         p.real(kParamTune, tune);
         const Audio a = p.run(silence(1.0, 48000.0), std48);
         int crossings = 0;
         for (size_t i = 24001; i < a.size(); ++i)
            crossings += a.l[i - 1] < 0.0f && a.l[i] >= 0.0f;
         return crossings * 2.0;
      };
      // Away from any whistling emitter of this seed the station's own is heard.
      const double away = pitch(0.5 + 0.06), nearer = pitch(0.5 + 0.035), other = pitch(0.5 - 0.035);
      check(away > nearer + 300.0 && std::fabs(nearer - other) < 900.0, "the heterodyne glides with the needle",
            num(away, " Hz, ") + num(nearer, " Hz, other side ") + num(other, " Hz"));
   }

   if (wanted(2)) { // automation, modulation, scan
      const Audio sine = tone(2.0, 48000.0, 1000.0);
      auto level = [&](const Audio &a, size_t from, size_t to) { return rmsDb(a.l, from, to); };
      Instance p;
      p.bare(kBandFM, 0.1);
      p.station(0, 0.8, 0.1, 1.0);
      const Audio moved = p.run(sine, std48, {{48000, kParamTune, 0.8}});
      check(level(moved, 0, 47000) < -100.0 && level(moved, 60000, 96000) > -18.0, "automating Tune finds the station");
      p.real(kParamTune, 0.1);
      const Audio modded = p.run(sine, std48, {{48000, kParamTune, 0.7, true}});
      check(level(modded, 0, 47000) < -100.0 && level(modded, 60000, 96000) > -18.0, "so does modulating it");
      check(std::fabs(p.get(kParamTune) - 0.1) < 1e-9, "modulation leaves the parameter where it was");

      Instance q;
      q.bare(kBandFM, 0.5);
      q.station(0, 0.5, 0.1, 1.0);
      q.set(kParamScanMode, kScanSweep);
      q.set(kParamScanSync, 3); // a bar, 2 s at 120
      const Audio swept = q.run(sine, std48);
      check(level(swept, 4800, 38000) < -60.0 && level(swept, 46500, 49500) > -18.0 && level(swept, 58000, 90000) < -60.0,
            "a synced sweep crosses the middle of the dial on the third beat");
      q.set(kParamScanMode, kScanSeek);
      q.real(kParamTune, 0.05);
      check(level(q.run(sine, std48), 4800, 96000) > -18.0, "Seek rests on a station wherever Tune is");
   }

   if (wanted(2)) { // the song stopped
      Instance p;
      p.bare(kBandAM, 0.5);
      p.real(kParamStatic, 0.8);
      p.set(kParamIdle, 0);
      Run stopped;
      stopped.playing = false;
      check(rmsDb(p.run(silence(1.0, 48000.0), stopped).l, 4800) < -100.0, "Noise When Stopped off: silent while the song stands");
      check(rmsDb(p.run(silence(1.0, 48000.0), std48).l, 4800) > -30.0, "and back while it plays");
   }

   if (wanted(3)) { // robustness
      bool good = true;
      double worst = 0.0;
      for (double rate : {22050.0, 44100.0, 96000.0, 192000.0})
         for (uint32_t block : {1u, 37u, 512u})
            for (int band = 0; band < kNumBands; ++band) {
               if (block == 1 && rate > 44100.0)
                  continue;
               Instance p;
               p.preset("jammed");
               p.set(kParamBand, band);
               Run r;
               r.rate = rate;
               r.block = block;
               const Audio a = p.run(loop(0.4, rate, 120.0), r);
               good = good && finite(a);
               worst = std::max(worst, peakOf(a));
            }
      check(good && worst < 4.0, "every band at every rate and block size stays finite", "peak " + num(worst));

      Instance p;
      p.preset("shortwave_night");
      Audio bad = loop(1.0, 48000.0, 120.0);
      bad.l[100] = std::nanf("");
      bad.r[200] = INFINITY;
      const Audio a = p.run(bad, std48);
      check(finite(a) && rmsDb(a.l, 24000) > -60.0, "a broken sample from outside does no lasting damage");
   }

   if (wanted(4)) { // repeatable, state, presets, texts
      Instance a, b;
      a.preset("restless_hand");
      a.real(kParamTune, 0.61);
      const auto *state = a.ext<clap_plugin_state_t>(CLAP_EXT_STATE);
      std::string blob;
      const clap_ostream_t os = {&blob, [](const clap_ostream_t *s, const void *d, uint64_t n) {
                                    static_cast<std::string *>(s->ctx)->append(static_cast<const char *>(d), n);
                                    return static_cast<int64_t>(n);
                                 }};
      struct Src {
         const std::string *s;
         size_t at;
      };
      auto load = [&](const Instance &to, const std::string &s) {
         Src src{&s, 0};
         const clap_istream_t is = {&src, [](const clap_istream_t *st, void *d, uint64_t n) {
                                       auto *x = static_cast<Src *>(st->ctx);
                                       const size_t k = std::min<size_t>({static_cast<size_t>(n), x->s->size() - x->at, 7});
                                       std::memcpy(d, x->s->data() + x->at, k);
                                       x->at += k;
                                       return static_cast<int64_t>(k);
                                    }};
         return state->load(to.plugin, &is);
      };
      const bool saved = state->save(a.plugin, &os);
      const bool cutRefused = !load(b, blob.substr(0, blob.size() / 2)) && b.get(kParamTune) == paramTable()[kParamTune].def;
      check(cutRefused, "half a state is refused and changes nothing");
      check(saved && load(b, blob), "the state loads in small pieces");
      check(same(a.run(music, std48), b.run(music, std48)), "and sounds the same, bit for bit");

      bool ok = true;
      for (unsigned i = 0; i < kNumBuiltinPresets; ++i) {
         PresetData d, again;
         std::string error;
         const bool parsed = parsePreset(kBuiltinPresets[i].text, std::strlen(kBuiltinPresets[i].text), d, error);
         const std::string text = formatPreset(d);
         const bool back = parsed && parsePreset(text.data(), text.size(), again, error) && again.values.size() == d.values.size();
         bool close = back && d.values.size() > 30 && !d.description.empty();
         for (size_t v = 0; close && v < d.values.size(); ++v) {
            // The writer puts them in the table's order, the file need not.
            double read = -1.0e9;
            for (const auto &kv : again.values)
               if (kv.first == d.values[v].first)
                  read = kv.second;
            close = std::fabs(d.values[v].second - read) < 1e-3;
            if (!close)
               std::printf("      %s: %g came back as %g\n", paramTable()[d.values[v].first].key, d.values[v].second, read);
         }
         Instance p;
         const Audio out = p.preset(kBuiltinPresets[i].loadKey) ? p.run(music, std48) : Audio{};
         const double loud = out.size() ? rmsDb(out.l) : -200.0;
         const double peak = peakOf(out);
         const bool fine = close && finite(out) && loud > -40.0 && peak < 1.6;
         if (!fine)
            std::printf("      %s: %s rms %.1f peak %.2f\n", kBuiltinPresets[i].loadKey, error.c_str(), loud, peak);
         ok = ok && fine;
      }
      check(ok && kNumBuiltinPresets >= 10, "every factory preset loads, survives a round trip and sounds",
            std::to_string(kNumBuiltinPresets) + " presets");

      bool texts = true;
      for (uint32_t i = 0; i < kNumParams; ++i)
         for (double t : {0.0, 0.31, 0.77, 1.0}) {
            const ParamDesc &d = paramTable()[i];
            double v = d.min + t * (d.max - d.min);
            if (d.kind == ParamKind::Enum || d.kind == ParamKind::Stepped)
               v = std::floor(v + 0.5);
            char text[64], text2[64];
            double back = 0.0;
            const bool r = a.params->value_to_text(a.plugin, i, v, text, sizeof(text)) &&
                           a.params->text_to_value(a.plugin, i, text, &back) &&
                           a.params->value_to_text(a.plugin, i, back, text2, sizeof(text2)) && !std::strcmp(text, text2);
            if (!r)
               std::printf("      %s: '%s'\n", d.key, text);
            texts = texts && r;
         }
      check(texts, "every value's text reads back as itself");
      char f[64];
      a.set(kParamBand, kBandFM);
      a.params->value_to_text(a.plugin, kParamTune, 0.5, f, sizeof(f));
      check(!std::strcmp(f, "97.75 MHz"), "Tune reads as a frequency", f);
   }

   if (wanted(4)) { // cost
      const Audio ten = loop(10.0, 48000.0, 120.0);
      double worst = 0.0;
      for (const char *key : {"slow_search", "restless_hand", "station_hopper", "digital_dropout"}) {
         Instance p;
         p.preset(key);
         const auto t0 = std::chrono::steady_clock::now();
         p.run(ten, std48);
         worst = std::max(worst, std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count() * 10.0);
      }
      check(worst < 10.0, "costs little", num(worst, " % of one core"));
   }
}

// ------------------------------------------------------------------- render

struct Ramp {
   uint32_t id;
   double from, to;
};

} // namespace

int main(int argc, char **argv) {
   std::string plugin = "build/Tunoize.clap", in, out, outdir, preset;
   std::vector<std::pair<uint32_t, std::string>> sets;
   std::vector<Ramp> ramps;
   double seconds = 12.0;
   Run how;
   int part = 0;
   bool test = false, list = false, all = false;
   for (int i = 1; i < argc; ++i) {
      const std::string a = argv[i];
      auto next = [&]() -> std::string { return i + 1 < argc ? argv[++i] : ""; };
      if (a == "--plugin") plugin = next();
      else if (a == "--selftest") test = true;
      else if (a == "--part") part = std::atoi(next().c_str());
      else if (a == "--list") list = true;
      else if (a == "--all") all = true;
      else if (a == "--in") in = next();
      else if (a == "--out") out = next();
      else if (a == "--outdir") outdir = next();
      else if (a == "--preset") preset = next();
      else if (a == "--seconds") seconds = std::atof(next().c_str());
      else if (a == "--tail") next(); // the shared demo script's; a radio has none
      else if (a == "--rate") how.rate = std::atof(next().c_str());
      else if (a == "--bpm") how.bpm = std::atof(next().c_str());
      else if (a == "--param" || a == "--ramp") {
         const std::string s = next();
         const size_t eq = s.find('=');
         const ParamDesc *d = paramByKey(s.substr(0, eq).c_str());
         if (eq == std::string::npos || !d) {
            std::fprintf(stderr, "no parameter in '%s'\n", s.c_str());
            return 2;
         }
         const std::string v = s.substr(eq + 1);
         if (a == "--param")
            sets.emplace_back(d->id, v);
         else {
            const size_t colon = v.find(':');
            ramps.push_back({d->id, std::atof(v.c_str()), colon == std::string::npos ? 0.0 : std::atof(v.c_str() + colon + 1)});
         }
      } else {
         std::fprintf(stderr, "unknown argument %s\n", a.c_str());
         return 2;
      }
   }
   if (!loadPlugin(plugin)) {
      std::fprintf(stderr, "cannot load %s\n", plugin.c_str());
      return 1;
   }
   if (test) {
      selftest(part);
      std::printf("\n%d passed, %d failed\n", gPass, gFail);
      return gFail ? 1 : 0;
   }
   if (list) {
      for (unsigned i = 0; i < kNumBuiltinPresets; ++i)
         std::printf("%s\n", kBuiltinPresets[i].loadKey);
      return 0;
   }
   Audio source;
   if (!in.empty()) {
      if (!readWav(in, source, how.rate)) {
         std::fprintf(stderr, "cannot read %s\n", in.c_str());
         return 1;
      }
      const size_t n = static_cast<size_t>(seconds * how.rate);
      if (source.size() > n) {
         source.l.resize(n);
         source.r.resize(n);
      }
   } else {
      source = loop(seconds, how.rate, how.bpm);
   }
   auto render = [&](const std::string &key, const std::string &path) {
      Instance p;
      if (!key.empty() && !p.preset(key.c_str())) {
         std::fprintf(stderr, "no preset %s\n", key.c_str());
         return false;
      }
      for (const auto &s : sets) {
         double v = 0.0;
         // Real units, as in a preset; names for the choices.
         const ParamDesc &d = paramTable()[s.first];
         if (d.kind == ParamKind::Enum ? paramTextToValue(d, s.second.c_str(), &v)
                                       : (v = realToParam(d, std::atof(s.second.c_str())), true))
            p.set(s.first, v);
      }
      std::vector<Event> events;
      const uint32_t step = static_cast<uint32_t>(how.rate / 200.0);
      for (uint32_t f = 0; f < source.size(); f += step)
         for (const Ramp &r : ramps)
            events.push_back({f, r.id, realToParam(paramTable()[r.id], r.from + (r.to - r.from) * f / static_cast<double>(source.size()))});
      const Audio a = p.run(source, how, events);
      std::printf("%-24s rms %6.1f dB  peak %6.1f dB\n", path.c_str(), rmsDb(a.l), 20.0 * std::log10(peakOf(a) + 1e-9));
      return writeWav(path, a, how.rate);
   };
   if (all) {
      for (unsigned i = 0; i < kNumBuiltinPresets; ++i)
         if (!render(kBuiltinPresets[i].loadKey, outdir + "/" + kBuiltinPresets[i].loadKey + ".wav"))
            return 1;
      return 0;
   }
   return render(preset, out) ? 0 : 1;
}
