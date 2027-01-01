#pragma once

#include <atomic>
#include <cstdint>
#include <vector>

#include "dsp/dial.h"
#include "params.h"
#include "plugincore/dsp/biquad.h"
#include "plugincore/dsp/filters.h"
#include "plugincore/dsp/rng.h"

// The receiver. The track goes in as the programme every station broadcasts;
// what comes out is what a radio with its needle at one place on the dial makes
// of it. The numbers behind the noises were measured on recordings of real
// radios -- see docs/PLAN.md.

namespace tunoize {

struct EngineParams {
   float tune = 0.5f;
   int band = kBandAM;
   float mix = 1.0f;
   float musicGain = 1.0f;
   float outputGain = 1.0f;
   float flywheelSec = 0.04f;
   int scanMode = kScanOff;
   int scanSync = 0;
   float scanSec = 8.0f;
   float scanRange = 1.0f;
   float selectivity = 0.5f;
   float interference = 0.15f;
   float fading = 0.0f;
   float noise[kNumNoises] = {};
   float bandwidth = 1.0f;
   float stereo = 0.0f;
   float drive = 0.0f;
   int speaker = kSpeakerOff;
   uint32_t seed = 1;
   bool idleNoise = true;
   Station stations[kNumStations];
};

// The song's position, for the synced scan. `playing` with no beat timeline
// still restarts a free scan when the song starts.
struct Transport {
   bool known = false;
   bool playing = false;
   bool hasBeats = false;
   double beats = 0.0;
   double bpm = 120.0;
};

class Engine {
public:
   void prepare(double sampleRate);
   void reset();
   void setParams(const EngineParams &p) { mP = p; }
   void setTransport(const Transport &t);
   void process(float *l, float *r, uint32_t frames);

   // For the window.
   float shownPosition() const { return mShownPos.load(std::memory_order_relaxed); }
   float shownReception() const { return mShownReception.load(std::memory_order_relaxed); }

private:
   static constexpr int kChunk = 32;

   // A value that moves in a straight line to where the last tick sent it.
   struct Ramp {
      float value = 0.0f, step = 0.0f;
      void to(float target) { step = (target - value) * (1.0f / kChunk); }
      void snap(float v) {
         value = v;
         step = 0.0f;
      }
      float next() { return value += step; }
   };

   struct Butter4 { // 24 dB/octave lowpass
      plugincore::Svf a, b;
      void reset() {
         a.reset();
         b.reset();
      }
      void set(float hz, float sr) {
         a.setCutoff(hz, 0.0769f, sr);
         b.setCutoff(hz, 0.6236f, sr);
      }
      float tick(float x) { return b.lowpass(a.lowpass(x)); }
   };

   // Smooth random movement in -1..1, `hz` turns a second.
   struct Drift {
      float from = 0.0f, to = 0.0f, t = 1.0f;
      float tick(plugincore::Rng &rng, float hz, float dt) {
         t += hz * dt;
         if (t >= 1.0f) {
            t = t - static_cast<float>(static_cast<int>(t));
            from = to;
            to = rng.white();
         }
         const float s = t * t * (3.0f - 2.0f * t);
         return from + (to - from) * s;
      }
   };

   struct EmitterState {
      float phase = 0.0f, phase2 = 0.0f;
      float level = 0.0f;   // the keying, smoothed
      float hz = 0.0f;      // data: the tone being sent, smoothed
      float target = 0.0f;  // what level or hz is heading for
      int remain = 0;       // samples left of this element, bit or line
      int index = 0;        // morse: character; data: bits sent
      int element = 0;      // morse: element in the character
      uint32_t rng = 1;
      bool started = false;
      Ramp amount;
   };

   void tick();
   void renderChunk(float *l, float *r, int n);
   float scanPosition(float tickSec);
   void startBand(int band);
   void updateFilters(float detune);
   void updateSpeaker();

   void renderStatic(float (&nz)[2][kChunk], int n);
   void renderCrackle(float (&nz)[2][kChunk], int n);
   void renderEmitters(float *out, int n);
   float emitterSample(const Emitter &e, EmitterState &s, float off);
   void nextMorse(const Emitter &e, EmitterState &s);
   void nextData(const Emitter &e, EmitterState &s);
   void receiveAm(float (&mus)[2][kChunk], int n);
   void receiveFm(float (&mus)[2][kChunk], int n);
   void receiveDigital(float (&mus)[2][kChunk], float *emit, int n);

   EngineParams mP;
   Transport mTransport;
   double mSr = 48000.0;
   float mFs = 48000.0f;
   int mTickLeft = 0;
   bool mFresh = true; // nothing has been played since a reset: no glides

   plugincore::Rng mRng;

   // The needle.
   float mPos = 0.5f, mPos1 = 0.5f;
   float mSpeed = 0.0f; // dials a second
   double mScanPhase = 0.0;
   bool mWasPlaying = false;

   // What the last tick found.
   int mBand = -1;
   uint32_t mSeed = 0;
   float mBandFade = 1.0f;
   float mReception = 0.0f;
   float mOffset = 0.0f; // from the nearest station, half widths
   float mQuietFast = 1.0f, mQuietSlow = 1.0f;
   float mIdleGain = 1.0f;
   float mSmoothLevel[kNumNoises] = {};
   Drift mFade, mFlutter, mSwoosh, mGust, mPitchDrift;

   Ramp mMix, mMusic, mNoiseGain, mStaticGain, mOut, mFadeGain, mHumGain, mStereo, mDriveGain;
   Ramp mCarrier, mHetero, mSwooshDelay, mSwooshMix, mGustGain;
   float mHeteroHz = 0.0f, mHeteroPhase = 0.0f;

   // Filters.
   Butter4 mBandLp[2];
   plugincore::Svf mBandHp[2];
   plugincore::OnePoleHp mDc[2];
   plugincore::OnePoleLp mColour[2];
   plugincore::OnePoleLp mPopLp[2];
   plugincore::Biquad mBox[2][3];
   plugincore::Svf mBoxHp[2], mBoxLp[2];
   int mBoxKind = -1;

   // Selective fading: a short delay that wanders.
   std::vector<float> mComb[2];
   uint32_t mCombPos = 0;

   // Pops. A few at a time is all a radio manages.
   struct Pop {
      float amp = 0.0f, decay = 0.0f, pan = 0.0f, tone = 0.0f;
   };
   static constexpr int kNumPops = 12;
   Pop mPops[kNumPops];
   int mNextPop = 0;
   int mStorm = 0; // samples left of a burst of lightning
   void addPop(float amp, float seconds);

   // Digital: the programme in frames, and the hash between the multiplexes.
   enum FrameMode { kFrameClean = 0, kFrameMute, kFrameRepeat, kFrameGarble };
   std::vector<float> mHistory[2];
   uint32_t mHistoryPos = 0, mGoodFrame = 0;
   int mFrameLen = 1152, mFramePos = 0, mLoopLen = 1152;
   FrameMode mFrameNow = kFrameMute, mFrameNext = kFrameMute, mFrameBefore = kFrameMute;
   float mHold[2] = {}, mRingPhase = 0.0f, mRingHz = 500.0f;
   int mHoldLen = 8, mHoldLeft = 0;
   FrameMode drawFrame();

   int mHashLeft = 0, mHashLen = 1, mHashKind = 0, mHashHold = 1, mHashHoldLeft = 0;
   float mHashLevel = 0.0f, mHashValue = 0.0f, mHashPhase = 0.0f, mHashHz = 0.0f;

   // Emitters.
   Emitter mEmitters[kNumEmitters] = {};
   EmitterState mEmitterState[kNumEmitters];
   static constexpr int kTableSize = 1024;
   static constexpr int kNumBuzzTables = 4;
   float mBuzzTable[kNumBuzzTables][kTableSize + 1] = {};
   float mHumTable[kTableSize + 1] = {};
   float mHumPhase = 0.0f;

   std::atomic<float> mShownPos{0.5f};
   std::atomic<float> mShownReception{0.0f};
};

} // namespace tunoize
