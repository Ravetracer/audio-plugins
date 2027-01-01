#pragma once

#include <cstdint>

// The dial: what is where on the scale. Pure functions and plain data, shared
// by the engine, which listens at one place, and the window, which draws all of
// it -- so the picture can never disagree with the sound.

namespace tunoize {

enum Band { kBandAM = 0, kBandSW, kBandFM, kBandDigital, kNumBands };

constexpr int kNumStations = 8;

// A place on the dial where the track comes through. `level` is how much of it:
// the grey value of the mask.
struct Station {
   float pos = 0.5f;   // 0..1 along the dial
   float width = 0.1f; // full width, as a fraction of the dial
   float level = 0.0f; // 0 is no station
};

// What the receiver gets at one place.
struct Reception {
   float amount = 0.0f; // 0..1, how much of the track is heard
   int station = -1;    // the strongest station here, or -1
   float offset = 0.0f; // signed distance from its centre, in half widths
};

// Where a station's skirt ends, in half widths.
float stationReach(float selectivity);
// A station's outline: 1 on its centre, 0 from stationReach() on.
float stationShape(float halfWidths, float selectivity);
Reception receptionAt(const Station *stations, float pos, float selectivity);

// Everything else that is on the air between the stations.
enum EmitterKind { kEmitMorse = 0, kEmitData, kEmitWhistle, kEmitBuzz, kNumEmitterKinds };

struct Emitter {
   EmitterKind kind;
   float pos;
   float width;   // half width, as a fraction of the dial
   uint32_t seed; // everything else about it
};

constexpr int kNumEmitters = 28;

// The same seed and band always give the same emitters.
void makeEmitters(uint32_t seed, int band, Emitter *out);
float emitterAmount(const Emitter &e, float pos);

uint32_t hash32(uint32_t x);
float hash01(uint32_t x); // 0..1

// The number painted on the scale, and back.
double dialFrequency(int band, double pos);
double dialPosition(int band, double frequency);
const char *dialUnit(int band);
void formatFrequency(int band, double pos, char *out, uint32_t size);

} // namespace tunoize
