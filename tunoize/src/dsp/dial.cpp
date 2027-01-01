#include "dsp/dial.h"

#include <algorithm>
#include <cmath>
#include <cstdio>

namespace tunoize {

namespace {
struct Scale {
   double lo, hi;
   const char *unit;
   int decimals;
};
// Medium wave, the busy part of short wave, the VHF band and DAB's band III.
constexpr Scale kScales[kNumBands] = {{520.0, 1620.0, "kHz", 0},
                                      {5.9, 18.1, "MHz", 3},
                                      {87.5, 108.0, "MHz", 2},
                                      {174.0, 240.0, "MHz", 2}};
const Scale &scaleOf(int band) { return kScales[std::clamp(band, 0, kNumBands - 1)]; }
} // namespace

float stationReach(float selectivity) { return 1.5f - 0.45f * selectivity; }

float stationShape(float halfWidths, float selectivity) {
   const float u = std::fabs(halfWidths);
   const float core = 0.85f * selectivity;
   const float reach = stationReach(selectivity);
   if (u <= core)
      return 1.0f;
   if (u >= reach)
      return 0.0f;
   const float t = (reach - u) / (reach - core);
   return t * t * (3.0f - 2.0f * t);
}

Reception receptionAt(const Station *stations, float pos, float selectivity) {
   Reception r;
   float nearest = 1.0e9f;
   for (int i = 0; i < kNumStations; ++i) {
      const Station &s = stations[i];
      if (s.level <= 0.0f)
         continue;
      const float u = (pos - s.pos) / std::max(0.5f * s.width, 1.0e-4f);
      const float a = s.level * stationShape(u, selectivity);
      // Out of reach of all of them, the nearest still whistles.
      const bool stronger = a > r.amount;
      if (stronger || (r.amount <= 0.0f && std::fabs(u) < nearest)) {
         r.amount = a;
         r.station = i;
         r.offset = u;
         nearest = std::fabs(u);
      }
   }
   return r;
}

uint32_t hash32(uint32_t x) {
   x += 0x9E3779B9u;
   x = (x ^ (x >> 16)) * 0x85EBCA6Bu;
   x = (x ^ (x >> 13)) * 0xC2B2AE35u;
   return x ^ (x >> 16);
}

float hash01(uint32_t x) { return static_cast<float>(hash32(x) >> 8) * (1.0f / 16777216.0f); }

void makeEmitters(uint32_t seed, int band, Emitter *out) {
   static constexpr int kCount[kNumEmitterKinds] = {6, 7, 9, 6};
   static constexpr float kWidth[kNumEmitterKinds] = {0.022f, 0.026f, 0.034f, 0.018f};
   uint32_t h = hash32(seed * 31u + static_cast<uint32_t>(band) * 7919u);
   int n = 0;
   for (int k = 0; k < kNumEmitterKinds; ++k)
      for (int i = 0; i < kCount[k]; ++i) {
         Emitter &e = out[n++];
         h = hash32(h + 1u);
         e.kind = static_cast<EmitterKind>(k);
         // One per slice of the dial, anywhere in its slice: scattered, but
         // never all in one corner.
         e.pos = (static_cast<float>(i) + 0.08f + 0.84f * hash01(h)) / static_cast<float>(kCount[k]);
         e.width = kWidth[k] * (0.7f + 0.8f * hash01(h ^ 0x5bd1u));
         e.seed = hash32(h ^ 0xa511e9b3u);
      }
}

float emitterAmount(const Emitter &e, float pos) {
   const float u = (pos - e.pos) / e.width;
   if (u <= -1.0f || u >= 1.0f)
      return 0.0f;
   const float c = std::cos(1.5707963f * u);
   return c * c;
}

double dialFrequency(int band, double pos) {
   const Scale &s = scaleOf(band);
   return s.lo + (s.hi - s.lo) * pos;
}

double dialPosition(int band, double frequency) {
   const Scale &s = scaleOf(band);
   return std::clamp((frequency - s.lo) / (s.hi - s.lo), 0.0, 1.0);
}

const char *dialUnit(int band) { return scaleOf(band).unit; }

void formatFrequency(int band, double pos, char *out, uint32_t size) {
   const Scale &s = scaleOf(band);
   std::snprintf(out, size, "%.*f %s", s.decimals, dialFrequency(band, pos), s.unit);
}

} // namespace tunoize
