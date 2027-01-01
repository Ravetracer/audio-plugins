#include "dsp/engine.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace tunoize {

namespace {

constexpr float kTwoPi = 6.28318530717958647692f;

float smooth01(float t) {
   t = std::min(1.0f, std::max(0.0f, t));
   return t * t * (3.0f - 2.0f * t);
}

float wrap1(float p) { return p - std::floor(p); }

// sin(2 pi p) for p in 0..1, good to 0.001: these are whistles through a radio.
float sine1(float p) {
   const float x = p < 0.5f ? 4.0f * p - 1.0f : 3.0f - 4.0f * p;
   const float x2 = x * x;
   return -x * (1.5707903f - x2 * (0.6458928f - x2 * 0.0794343f));
}

float tableAt(const float *table, int size, float phase) {
   const float x = phase * static_cast<float>(size);
   const int i = std::min(size - 1, static_cast<int>(x));
   return table[i] + (table[i + 1] - table[i]) * (x - static_cast<float>(i));
}

uint32_t stepRng(uint32_t &s) {
   s ^= s << 13;
   s ^= s >> 17;
   s ^= s << 5;
   return s;
}

// A to Z and 0 to 9.
const char *const kMorse[36] = {".-",    "-...",  "-.-.",  "-..",   ".",     "..-.",  "--.",
                                "....",  "..",    ".---",  "-.-",   ".-..",  "--",    "-.",
                                "---",   ".--.",  "--.-",  ".-.",   "...",   "-",     "..-",
                                "...-",  ".--",   "-..-",  "-.--",  "--..",  "-----", ".----",
                                "..---", "...--", "....-", ".....", "-....", "--...", "---..",
                                "----."};
// Nobody's call sign and nobody's emergency.
const char *const kMorseText[] = {
   "CQ CQ CQ DE TUNOIZE TUNOIZE K ", "VVV VVV VVV DE TUNOIZE ",   "QRM QRM QSY UP 5 ",
   "WX FAIR SEA CALM WIND SW 3 ",    "49 17 82 05 33 61 90 24 ", "GOOD NIGHT AND GOOD LISTENING ",
};

// Data formats. Shifts and speeds are those of the real ones: the recorded
// stream this was fitted to is 50 baud, 550 and 750 Hz.
enum DataKind { kTeletype = 0, kModem, kMultitone, kPicture, kNumDataKinds };

} // namespace

// ------------------------------------------------------------------- lifecycle

void Engine::prepare(double sampleRate) {
   mSr = sampleRate > 1000.0 ? sampleRate : 48000.0;
   mFs = static_cast<float>(mSr);
   const size_t comb = static_cast<size_t>(mSr * 0.008) + 4;
   const size_t history = static_cast<size_t>(mSr * 0.25) + 4;
   for (int c = 0; c < 2; ++c) {
      mComb[c].assign(comb, 0.0f);
      mHistory[c].assign(history, 0.0f);
   }
   mFrameLen = std::max(64, static_cast<int>(mSr * 0.024));

   // Four buzzes as combs of harmonics. Measured ones are strongest from about
   // 200 to 1600 Hz with neighbours 10 dB apart either way, never a clean slope.
   for (int t = 0; t < kNumBuzzTables; ++t) {
      double power = 0.0;
      for (int i = 0; i <= kTableSize; ++i) {
         float v = 0.0f;
         for (int h = 1; h <= 40; ++h) {
            const uint32_t k = static_cast<uint32_t>(t * 100 + h);
            const float body = h < 4 ? 0.25f * static_cast<float>(h) : 1.0f;
            const float amp = body * (0.15f + hash01(k)) / (1.0f + 0.004f * static_cast<float>(h * h));
            v += amp * std::sin(kTwoPi * (static_cast<float>(h * (i % kTableSize)) / kTableSize +
                                          hash01(k + 5000u)));
         }
         mBuzzTable[t][i] = v;
         power += static_cast<double>(v) * v;
      }
      const float level = static_cast<float>(0.3 / std::sqrt(power / (kTableSize + 1)));
      for (float &v : mBuzzTable[t])
         v *= level;
   }
   // Mains hum: a rectifier's, so the even harmonics lead.
   static constexpr float kHum[] = {0.35f, 0.75f, 0.12f, 1.0f, 0.08f, 0.45f, 0.05f, 0.3f,
                                    0.04f, 0.2f,  0.03f, 0.2f, 0.02f, 0.14f, 0.0f, 0.18f};
   for (int i = 0; i <= kTableSize; ++i) {
      float v = 0.0f;
      for (int h = 1; h <= 16; ++h)
         v += kHum[h - 1] * std::sin(kTwoPi * (static_cast<float>(h * (i % kTableSize)) / kTableSize +
                                               0.13f * static_cast<float>(h)));
      mHumTable[i] = v * 0.4f;
   }
   reset();
}

void Engine::reset() {
   mRng.reseed(0x70B01Eu);
   mTickLeft = 0;
   mFresh = true;
   mBand = -1;
   mBoxKind = -1;
   mScanPhase = 0.0;
   mWasPlaying = false;
   for (int c = 0; c < 2; ++c) {
      std::fill(mComb[c].begin(), mComb[c].end(), 0.0f);
      std::fill(mHistory[c].begin(), mHistory[c].end(), 0.0f);
      mBandLp[c].reset();
      mBandHp[c].reset();
      mDc[c].reset();
      mDc[c].setCutoff(25.0f, mFs);
      mColour[c].reset();
      mPopLp[c].reset();
      mBoxHp[c].reset();
      mBoxLp[c].reset();
      for (auto &b : mBox[c])
         b.reset();
      mHold[c] = 0.0f;
   }
   mCombPos = mHistoryPos = mGoodFrame = 0;
   mFramePos = 0;
   mLoopLen = mFrameLen;
   mFrameNow = mFrameNext = mFrameBefore = kFrameMute;
   mHoldLeft = mHashLeft = mHashHoldLeft = 0;
   mHashLen = 1;
   mRingPhase = mHashPhase = mHeteroPhase = mHumPhase = 0.0f;
   for (auto &p : mPops)
      p = Pop{};
   mStorm = 0;
   mFade = mFlutter = mSwoosh = mGust = mPitchDrift = Drift{};
}

void Engine::setTransport(const Transport &t) {
   // A free scan starts over with the song, so a render repeats.
   if (t.playing && !mWasPlaying)
      mScanPhase = 0.0;
   mWasPlaying = t.playing;
   mTransport = t;
}

// ------------------------------------------------------------------- the needle

float Engine::scanPosition(float tickSec) {
   if (mP.scanMode == kScanOff)
      return mP.tune;
   const double beats = beatsForSync(mP.scanSync);
   double phase;
   if (beats > 0.0 && mTransport.playing && mTransport.hasBeats) {
      phase = mTransport.beats / beats;
      mTransport.beats += tickSec * mTransport.bpm / 60.0;
      mScanPhase = phase;
   } else {
      const double bpm = mTransport.bpm > 1.0 ? mTransport.bpm : 120.0;
      const double seconds = beats > 0.0 ? beats * 60.0 / bpm : std::max(0.05f, mP.scanSec);
      phase = mScanPhase;
      mScanPhase += tickSec / seconds;
   }
   const double cycle = std::floor(phase);
   const float t = static_cast<float>(phase - cycle);
   // Negative song positions exist (a count-in); the cycle number only picks
   // things, so any consistent number will do.
   const int32_t c = static_cast<int32_t>(static_cast<int64_t>(cycle) & 0xfffff);

   float s = 0.5f;
   switch (mP.scanMode) {
   case kScanSweep: s = t; break;
   case kScanBackForth: s = t < 0.5f ? 2.0f * t : 2.0f - 2.0f * t; break;
   case kScanWander: {
      // Four places a cycle, chosen by the cycle's number: the same bar of the
      // song always wanders the same way.
      const float x = t * 4.0f;
      const int i = std::min(3, static_cast<int>(x));
      const uint32_t k = static_cast<uint32_t>(c * 4 + i) + mP.seed * 4099u;
      const float a = hash01(k), b = hash01(k + 1u);
      s = a + (b - a) * smooth01((x - static_cast<float>(i)) * 1.35f);
      break;
   }
   case kScanSeek: {
      float stops[kNumStations] = {};
      int n = 0;
      for (const Station &st : mP.stations) {
         if (st.level <= 0.02f)
            continue;
         int i = n++; // in the order of the dial
         for (; i > 0 && stops[i - 1] > st.pos; --i)
            stops[i] = stops[i - 1];
         stops[i] = st.pos;
      }
      if (n == 0)
         return mP.tune;
      const float a = stops[c % n], b = stops[(c + 1) % n];
      // Just under half the time on the way, the rest on the station.
      return a + (b - a) * smooth01((t - 0.55f) / 0.45f);
   }
   default: break;
   }
   return std::min(1.0f, std::max(0.0f, mP.tune + (s - 0.5f) * mP.scanRange));
}

void Engine::startBand(int band) {
   mBand = band;
   mSeed = mP.seed;
   makeEmitters(mSeed, mBand, mEmitters);
   for (int i = 0; i < kNumEmitters; ++i) {
      mEmitterState[i] = EmitterState{};
      mEmitterState[i].rng = mEmitters[i].seed | 1u;
   }
   mFrameNow = mFrameNext = mFrameBefore = kFrameMute;
}

void Engine::updateFilters(float detune) {
   static constexpr float kTop[kNumBands] = {4500.0f, 3500.0f, 15000.0f, 16000.0f};
   static constexpr float kBottom[kNumBands] = {90.0f, 210.0f, 35.0f, 30.0f};
   const float nyquist = 0.45f * mFs;
   const float top = std::min(nyquist, std::max(600.0f, kTop[mBand] * mP.bandwidth));
   // Off the centre of an AM station only one sideband gets through the filter,
   // and the bass goes first.
   const bool am = mBand == kBandAM || mBand == kBandSW;
   const float bottom = kBottom[mBand] * (am ? 1.0f + 6.0f * detune : 1.0f);
   static constexpr float kColour[kNumBands] = {3600.0f, 650.0f, 4500.0f, 6000.0f};
   for (int c = 0; c < 2; ++c) {
      mBandLp[c].set(top, mFs);
      mBandHp[c].setCutoff(bottom, 0.2959f, mFs);
      mColour[c].setCutoff(kColour[mBand], mFs);
      mPopLp[c].setCutoff(std::min(nyquist, top * 1.3f), mFs);
   }
}

void Engine::updateSpeaker() {
   if (mBoxKind == mP.speaker)
      return;
   mBoxKind = mP.speaker;
   struct Box {
      float hp, lp;
      float f[3], db[3], q[3];
   };
   static constexpr Box kBoxes[kNumSpeakers] = {
      {20.0f, 20000.0f, {100, 1000, 3000}, {0, 0, 0}, {1, 1, 1}},
      {95.0f, 6500.0f, {170, 520, 2300}, {5.0f, -2.5f, 3.0f}, {1.2f, 0.9f, 1.0f}},
      {330.0f, 5200.0f, {780, 1700, 3100}, {4.0f, -3.0f, 7.0f}, {1.6f, 1.2f, 1.8f}},
      {60.0f, 10000.0f, {105, 420, 3400}, {5.5f, -4.0f, 3.5f}, {1.3f, 0.8f, 1.1f}},
      {480.0f, 3600.0f, {900, 1500, 2400}, {7.0f, 3.0f, 8.0f}, {2.5f, 1.5f, 3.0f}},
   };
   const Box &b = kBoxes[std::clamp(mP.speaker, 0, kNumSpeakers - 1)];
   for (int c = 0; c < 2; ++c) {
      mBoxHp[c].setCutoff(b.hp, 0.2959f, mFs);
      mBoxLp[c].setCutoff(std::min(b.lp, 0.45f * mFs), 0.2959f, mFs);
      for (int i = 0; i < 3; ++i)
         mBox[c][i].setPeaking(b.f[i], b.db[i], b.q[i], mFs);
   }
}

// ------------------------------------------------------------- the control tick

void Engine::tick() {
   const float dt = static_cast<float>(kChunk) / mFs;

   // A band key: out, over, in again, with the switch's own clunk.
   const bool retune = mP.band != mBand || mP.seed != mSeed;
   if (retune) {
      if (mFresh || mBandFade <= 0.0f) {
         if (!mFresh && mP.band != mBand) {
            addPop(0.9f * mSmoothLevel[kNoiseDial], 0.004f);
            addPop(0.5f * mSmoothLevel[kNoiseDial], 0.012f);
         }
         startBand(std::clamp(mP.band, 0, kNumBands - 1));
      } else {
         mBandFade = std::max(0.0f, mBandFade - dt / 0.012f);
      }
   } else {
      mBandFade = std::min(1.0f, mBandFade + dt / 0.03f);
   }

   // The needle, behind two poles of flywheel.
   const float target = scanPosition(dt);
   if (mFresh) {
      mPos = mPos1 = target;
      mSpeed = 0.0f;
      mBandFade = 1.0f;
   }
   const float k = 1.0f - std::exp(-dt / std::max(0.0005f, mP.flywheelSec * 0.4f));
   const float before = mPos;
   mPos1 += k * (target - mPos1);
   mPos += k * (mPos1 - mPos);
   mSpeed += 0.2f * (std::fabs(mPos - before) / dt - mSpeed);

   const Reception rec = receptionAt(mP.stations, mPos, mP.selectivity);
   mOffset = rec.offset;
   const float detune = rec.station >= 0 ? smooth01((std::fabs(rec.offset) - 0.25f) / 1.0f) : 0.0f;

   // Reception that comes and goes.
   const bool am = mBand == kBandAM || mBand == kBandSW;
   const float slow = 0.5f + 0.5f * mFade.tick(mRng, mBand == kBandSW ? 0.55f : 0.3f, dt);
   const float fast = 0.5f + 0.5f * mFlutter.tick(mRng, mBand == kBandFM ? 17.0f : 9.0f, dt);
   const float fade = am ? slow : 0.35f * slow + 0.65f * fast * fast;
   const float depth = mP.fading * (am ? 0.9f : 0.8f);
   const float amount = rec.amount * (1.0f - depth * fade);
   mReception = amount;

   // The set's gain control: a station pushes the noise down at once, and it
   // swells back -- most of it quickly, the rest over a second or two.
   const float quiet = 1.0f - amount * (1.0f - mP.interference * mP.interference);
   const float kDown = 1.0f - std::exp(-dt / 0.008f);
   mQuietFast += (quiet < mQuietFast ? kDown : 1.0f - std::exp(-dt / 0.06f)) * (quiet - mQuietFast);
   mQuietSlow += (quiet < mQuietSlow ? kDown : 1.0f - std::exp(-dt / 0.7f)) * (quiet - mQuietSlow);
   if (mFresh)
      mQuietFast = mQuietSlow = quiet;
   float noiseGain = am ? 0.6f * mQuietFast + 0.4f * mQuietSlow : mQuietFast;
   if (mBand == kBandFM) // quieting: the hiss falls faster than the station rises
      noiseGain = noiseGain * std::sqrt(noiseGain);

   const bool silent = !mP.idleNoise && mTransport.known && !mTransport.playing;
   mIdleGain += (1.0f - std::exp(-dt / 0.05f)) * ((silent ? 0.0f : 1.0f) - mIdleGain);
   if (mFresh)
      mIdleGain = silent ? 0.0f : 1.0f;
   noiseGain *= mIdleGain;

   const float kLevel = mFresh ? 1.0f : 1.0f - std::exp(-dt / 0.015f);
   for (int i = 0; i < kNumNoises; ++i) {
      const float v = mP.noise[i];
      mSmoothLevel[i] += kLevel * (v * v - mSmoothLevel[i]);
      if (mSmoothLevel[i] < 1.0e-6f)
         mSmoothLevel[i] = 0.0f;
   }

   // The track's gain is the mask's grey value. A little steeper than straight,
   // so that 50 % sounds like half.
   const float music = mP.musicGain * std::pow(amount, mBand == kBandDigital ? 0.7f : 1.3f);

   const float gust = mGust.tick(mRng, mBand == kBandSW ? 7.0f : 12.0f, dt);
   const float gustDepth = mBand == kBandSW ? 0.55f : (mBand == kBandAM ? 0.35f : 0.06f);

   auto move = [&](Ramp &r, float v) {
      if (mFresh)
         r.snap(v);
      else
         r.to(v);
   };
   // The measured spectra lean towards the bass on SW, so it needs less.
   static constexpr float kStatic[kNumBands] = {0.55f, 0.95f, 0.5f, 0.42f};
   const float kEase = mFresh ? 1.0f : 1.0f - std::exp(-dt / 0.01f);
   auto ease = [&](Ramp &r, float v) { move(r, r.value + kEase * (v - r.value)); };
   ease(mMix, std::fabs(mP.mix - mMix.value) < 1.0e-5f ? mMix.value : mP.mix);
   if (std::fabs(mP.mix - mMix.value) < 1.0e-4f)
      mMix.snap(mP.mix);
   ease(mOut, mP.outputGain);
   ease(mStereo, mP.stereo);
   ease(mDriveGain, mP.drive);
   move(mMusic, music);
   move(mNoiseGain, noiseGain);
   move(mStaticGain, kStatic[mBand] * mSmoothLevel[kNoiseStatic]);
   move(mFadeGain, mBandFade);
   move(mHumGain, 0.3f * mSmoothLevel[kNoiseHum] * mIdleGain);
   move(mGustGain, 1.0f + gustDepth * gust);

   // AM: the carrier shrinks against its sidebands off the centre, and a weak
   // carrier is what makes a detector distort.
   move(mCarrier, 1.0f - 0.85f * detune - 0.1f * mP.fading * fade);

   // The whistle between this station's carrier and the set: nothing on the
   // centre, rising as the needle leaves it.
   const float u = std::fabs(rec.offset);
   float hetero = 0.0f;
   if (am && rec.station >= 0 && u < 2.2f) {
      const float bell = smooth01((u - 0.2f) / 0.5f) * smooth01((2.2f - u) / 1.0f);
      hetero = 0.2f * bell * mSmoothLevel[kNoiseWhistle] * mP.stations[rec.station].level * mIdleGain;
   }
   move(mHetero, hetero);
   mHeteroHz = u * 2100.0f + 12.0f * mPitchDrift.tick(mRng, 2.0f, dt);

   const float sweep = 0.5f + 0.5f * mSwoosh.tick(mRng, 0.35f, dt);
   move(mSwooshDelay, (0.0003f + 0.0035f * sweep) * mFs);
   move(mSwooshMix, am ? mP.fading * (mBand == kBandSW ? 0.85f : 0.5f) : 0.0f);

   // Pops, and the scratch of a moving contact.
   const float crackle = mSmoothLevel[kNoiseCrackle] * mIdleGain;
   if (crackle > 0.0f) {
      if (mStorm <= 0 && mRng.uniform() < 0.25f * dt)
         mStorm = static_cast<int>(mFs * (0.15f + 0.5f * mRng.uniform()));
      const float rate = (mStorm > 0 ? 70.0f : 5.0f) * (0.3f + mP.noise[kNoiseCrackle]);
      if (mRng.uniform() < rate * dt) {
         const float x = mRng.uniform();
         addPop(crackle * (0.15f + 1.6f * x * x * x), 0.0004f + 0.005f * mRng.uniform() * mRng.uniform());
      }
      mStorm -= kChunk;
   }
   const float scratch = mSmoothLevel[kNoiseDial];
   if (scratch > 0.0f && mSpeed > 0.004f) {
      const float speed = std::min(1.0f, mSpeed * 1.5f);
      if (mRng.uniform() < (8.0f + 260.0f * speed) * dt) {
         const float x = mRng.uniform();
         addPop(scratch * (0.05f + 0.7f * x * x) * (0.4f + 0.6f * speed), 0.0003f + 0.0012f * mRng.uniform());
      }
   }

   for (int i = 0; i < kNumEmitters; ++i) {
      static constexpr NoiseKind kLevelOf[kNumEmitterKinds] = {kNoiseMorse, kNoiseData, kNoiseWhistle,
                                                               kNoiseBuzz};
      move(mEmitterState[i].amount,
           mSmoothLevel[kLevelOf[mEmitters[i].kind]] * emitterAmount(mEmitters[i], mPos));
   }

   updateFilters(detune);
   updateSpeaker();
   mShownPos.store(mPos, std::memory_order_relaxed);
   mShownReception.store(amount, std::memory_order_relaxed);
   mFresh = false;
}

// ---------------------------------------------------------------- the noises

void Engine::addPop(float amp, float seconds) {
   if (amp <= 0.0f)
      return;
   Pop &p = mPops[mNextPop];
   mNextPop = (mNextPop + 1) % kNumPops;
   p.amp = amp * (mRng.white() < 0.0f ? -1.0f : 1.0f);
   p.decay = std::exp(-1.0f / std::max(1.0f, seconds * mFs));
   p.pan = mRng.white();
   p.tone = mRng.uniform();
}

void Engine::renderCrackle(float (&nz)[2][kChunk], int n) {
   for (Pop &p : mPops) {
      if (std::fabs(p.amp) < 1.0e-5f)
         continue;
      const float side = p.pan * mStereo.value;
      for (int i = 0; i < n; ++i) {
         // Part edge, part grit.
         const float v = p.amp * (1.0f - p.tone + p.tone * 1.6f * mRng.white());
         nz[0][i] += v * (1.0f - std::max(0.0f, side));
         nz[1][i] += v * (1.0f + std::min(0.0f, side));
         p.amp *= p.decay;
      }
   }
}

void Engine::renderStatic(float (&nz)[2][kChunk], int n) {
   const float spread = std::min(1.0f, mStereo.value);
   const float same = std::cos(1.5707963f * spread), own = std::sin(1.5707963f * spread);

   if (mBand == kBandDigital) {
      // No hiss between the multiplexes: bursts of hash, chirps, a phone's
      // pulses, and holes.
      for (int i = 0; i < n; ++i) {
         if (mHashLeft <= 0) {
            mHashLen = mHashLeft = static_cast<int>(mFs * (0.008f + 0.06f * mRng.uniform()));
            const float pick = mRng.uniform();
            mHashKind = pick < 0.36f ? 0 : pick < 0.64f ? 1 : pick < 0.76f ? 2 : pick < 0.9f ? 3 : 4;
            mHashLevel = 0.3f + 0.7f * mRng.uniform();
            mHashHold = 1 + static_cast<int>(mFs / 48000.0f * (3.0f + 28.0f * mRng.uniform()));
            mHashHz = 300.0f * std::pow(18.0f, mRng.uniform());
            mHashPhase = 0.0f;
         }
         const int done = mHashLen - mHashLeft;
         const float t = static_cast<float>(done) / static_cast<float>(mHashLen);
         float v = 0.0f;
         switch (mHashKind) {
         case 1: // hash
            if (--mHashHoldLeft <= 0) {
               mHashHoldLeft = mHashHold;
               mHashValue = mRng.white();
            }
            v = mHashValue;
            break;
         case 2: // chirp
            mHashPhase = wrap1(mHashPhase + mHashHz * (0.4f + 2.4f * t) / mFs);
            v = 0.6f * sine1(mHashPhase);
            break;
         case 3: // 217 Hz pulses
            mHashPhase = wrap1(mHashPhase + 216.7f / mFs);
            v = mHashPhase < 0.125f ? 0.8f : -0.1f;
            break;
         case 4: // bits
            if (--mHashHoldLeft <= 0) {
               mHashHoldLeft = mHashHold * 2;
               mHashValue = mRng.uniform() < 0.5f ? -0.5f : 0.5f;
            }
            v = mHashValue;
            break;
         default: break;
         }
         const float edge = std::min(1.0f, static_cast<float>(std::min(done, mHashLeft)) / 24.0f);
         --mHashLeft;
         const float g = mStaticGain.next() * 0.9f;
         const float hiss = 0.02f * mRng.white();
         v = v * edge * mHashLevel;
         nz[0][i] += g * (v + hiss);
         nz[1][i] += g * (v + same * hiss + own * 0.02f * mRng.white());
      }
      return;
   }

   // How much of the coloured and how much of the plain noise. On AM the band
   // filter does the rest; SW falls 5 dB an octave; FM has its de-emphasis.
   static constexpr float kColoured[kNumBands] = {0.8f, 1.6f, 0.9f, 0.0f};
   static constexpr float kPlain[kNumBands] = {0.25f, 0.16f, 0.3f, 0.0f};
   // Clicks as the FM detector loses the carrier, thickest at the edge.
   const float edge = mBand == kBandFM ? 4.0f * mReception * std::max(0.0f, 0.9f - mReception) : 0.0f;
   const float spikes = edge * 900.0f / mFs;
   for (int i = 0; i < n; ++i) {
      const float a = mRng.white() + mRng.white();
      const float b = mRng.white() + mRng.white();
      const float l = a, r = same * a + own * b;
      const float g = mStaticGain.next() * mGustGain.next();
      float spike = 0.0f;
      if (spikes > 0.0f && mRng.uniform() < spikes)
         spike = mRng.white() * 6.0f;
      nz[0][i] += g * (kColoured[mBand] * mColour[0].tick(l + 4.0f * spike) + kPlain[mBand] * l);
      nz[1][i] += g * (kColoured[mBand] * mColour[1].tick(r + 4.0f * spike) + kPlain[mBand] * r);
   }
}

// --------------------------------------------------------------- the emitters

void Engine::nextMorse(const Emitter &e, EmitterState &s) {
   const char *text = kMorseText[e.seed % (sizeof(kMorseText) / sizeof(kMorseText[0]))];
   const int length = static_cast<int>(std::strlen(text));
   const float wpm = 13.0f + 15.0f * hash01(e.seed ^ 11u);
   const float dot = 1.2f / wpm * mFs;
   if (!s.started) { // somewhere in the middle of a message
      s.started = true;
      s.index = static_cast<int>(hash32(e.seed ^ 77u) % static_cast<uint32_t>(length));
   }
   auto gap = [&](float dots) {
      s.target = 0.0f;
      s.remain = static_cast<int>(dot * dots);
   };
   const char ch = text[s.index % length];
   if (ch == ' ') {
      s.index = (s.index + 1) % length;
      s.element = 0;
      gap(4.0f);
      return;
   }
   const char *code = kMorse[ch >= 'A' ? ch - 'A' : 26 + ch - '0'];
   const int element = s.element / 2;
   if (!code[element]) {
      s.index = (s.index + 1) % length;
      s.element = 0;
      gap(2.0f); // after the one the last element ended with
      return;
   }
   if (s.element & 1) {
      gap(1.0f);
   } else {
      s.target = 1.0f;
      s.remain = static_cast<int>(dot * (code[element] == '-' ? 3.0f : 1.0f));
   }
   ++s.element;
}

void Engine::nextData(const Emitter &e, EmitterState &s) {
   const int kind = static_cast<int>(e.seed % kNumDataKinds);
   const uint32_t r = stepRng(s.rng);
   const float base = 500.0f + 900.0f * hash01(e.seed ^ 3u);
   s.target = 1.0f;
   switch (kind) {
   case kTeletype: // 50 baud, 200 Hz apart, now and then resting on the mark
      s.hz = base + ((r & 0x300u) == 0 && s.index % 64 > 40 ? 0.0f : (r & 1u) ? 200.0f : 0.0f);
      s.remain = static_cast<int>(mFs / 50.0f);
      break;
   case kModem: // packets: a header tone, a burst of bits, a hole
      if (s.index % 420 < 40)
         s.target = 0.0f;
      s.hz = base + 600.0f + (s.index % 420 < 90 ? 0.0f : (r & 1u) ? 850.0f : 0.0f);
      s.remain = static_cast<int>(mFs / 300.0f);
      break;
   case kMultitone: // one of sixteen tones at a time
      s.hz = base + 45.0f * static_cast<float>(r & 15u);
      s.remain = static_cast<int>(mFs / 16.0f);
      break;
   default: // a picture, line by line: 1500 black to 2300 white
      s.hz = s.index % 50 < 3 ? 1500.0f
                              : 1550.0f + 700.0f * hash01(e.seed + static_cast<uint32_t>(s.index % 50 / 4) +
                                                          static_cast<uint32_t>(s.index / 400) * 131u) +
                                   90.0f * hash01(r);
      s.remain = static_cast<int>(mFs / 100.0f);
      break;
   }
   s.index = (s.index + 1) & 0xffffff;
}

// One sample of an emitter, `off` widths from its centre.
float Engine::emitterSample(const Emitter &e, EmitterState &s, float off) {
   switch (e.kind) {
   case kEmitMorse: {
      if (--s.remain <= 0)
         nextMorse(e, s);
      s.level += (s.target - s.level) * std::min(1.0f, 400.0f / mFs); // soft keying
      const float hz = 620.0f + 260.0f * hash01(e.seed ^ 5u) + 420.0f * off;
      s.phase = wrap1(s.phase + hz / mFs);
      return 0.55f * s.level * sine1(s.phase);
   }
   case kEmitData: {
      if (--s.remain <= 0)
         nextData(e, s);
      s.level += (s.target - s.level) * std::min(1.0f, 900.0f / mFs);
      s.phase = wrap1(s.phase + std::max(40.0f, s.hz + 350.0f * off) / mFs);
      return 0.5f * s.level * sine1(s.phase);
   }
   case kEmitWhistle: {
      // The beat with a bare carrier: down to nothing on it, up again behind it.
      const float u = std::fabs(off);
      s.phase = wrap1(s.phase + (u * (2600.0f + 1800.0f * hash01(e.seed))) / mFs);
      const float zero = std::min(1.0f, u * 8.0f);
      return 0.5f * zero * (sine1(s.phase) + 0.08f * sine1(wrap1(2.0f * s.phase)));
   }
   default: {
      static constexpr float kHz[] = {50.0f, 100.0f, 120.0f, 60.0f};
      const int kind = static_cast<int>(e.seed % 6u);
      const float *table = mBuzzTable[(e.seed >> 8) % kNumBuzzTables];
      if (kind == 4) { // a pulsed radar, ten knocks a second
         s.phase2 = wrap1(s.phase2 + 10.0f / mFs);
         s.phase = wrap1(s.phase + 120.0f / mFs);
         const float knock = s.phase2 < 0.22f ? 1.0f - s.phase2 / 0.22f : 0.0f;
         return 2.2f * knock * tableAt(table, kTableSize, s.phase);
      }
      if (kind == 5) { // a jammer, warbling
         s.phase2 = wrap1(s.phase2 + 3.1f / mFs);
         const float hz = 210.0f + 90.0f * sine1(s.phase2);
         s.phase = wrap1(s.phase + hz / mFs);
         return 0.8f * tableAt(table, kTableSize, s.phase);
      }
      s.phase = wrap1(s.phase + kHz[kind] / mFs);
      return tableAt(table, kTableSize, s.phase);
   }
   }
}

void Engine::renderEmitters(float *out, int n) {
   for (int k = 0; k < kNumEmitters; ++k) {
      EmitterState &s = mEmitterState[k];
      if (s.amount.value <= 1.0e-6f && s.amount.step <= 0.0f) {
         s.amount.snap(0.0f);
         continue;
      }
      const Emitter &e = mEmitters[k];
      const float off = std::min(1.0f, std::max(-1.0f, (mPos - e.pos) / e.width));
      for (int i = 0; i < n; ++i)
         out[i] += s.amount.next() * emitterSample(e, s, off);
   }
}

// --------------------------------------------------------------- the receivers

void Engine::receiveAm(float (&mus)[2][kChunk], int n) {
   for (int i = 0; i < n; ++i) {
      const float g = mMusic.next();
      const float carrier = std::max(0.05f, mCarrier.next());
      for (int c = 0; c < 2; ++c) {
         // An envelope detector: a straight wire as long as the carrier is
         // larger than what is on it, a rectifier once it is not.
         const float detected = std::fabs(carrier + 0.95f * mus[c][i]) - carrier;
         mus[c][i] = g * detected;
      }
   }
}

void Engine::receiveFm(float (&mus)[2][kChunk], int n) {
   // Off the centre the discriminator runs out of straight line.
   const float off = smooth01((std::fabs(mOffset) - 0.45f) / 0.8f);
   const float drive = 1.0f + 5.0f * off, bias = 0.35f * off;
   const float settle = std::tanh(bias), makeup = 1.0f / (1.0f + 1.6f * off);
   for (int i = 0; i < n; ++i) {
      const float g = mMusic.next();
      mCarrier.next();
      for (int c = 0; c < 2; ++c) {
         float x = mus[c][i];
         if (off > 0.0f)
            x += off * ((std::tanh(drive * x + bias) - settle) * makeup - x);
         mus[c][i] = g * x;
      }
   }
}

Engine::FrameMode Engine::drawFrame() {
   if (mReception <= 0.02f)
      return kFrameMute;
   const float clean = smooth01((mReception - 0.12f) / 0.6f);
   if (mRng.uniform() < clean)
      return kFrameClean;
   const float pick = mRng.uniform();
   return pick < 0.34f ? kFrameMute : pick < 0.7f ? kFrameRepeat : kFrameGarble;
}

void Engine::receiveDigital(float (&mus)[2][kChunk], float *emit, int n) {
   const uint32_t size = static_cast<uint32_t>(mHistory[0].size());
   const int ramp = std::max(8, static_cast<int>(mFs * 0.0008f));
   for (int i = 0; i < n; ++i) {
      if (mFramePos == 0) {
         mFrameBefore = mFrameNow;
         mFrameNow = mFrameNext;
         mFrameNext = drawFrame();
         if (mFrameNow == kFrameClean)
            mGoodFrame = mHistoryPos;
         if (mFrameNow == kFrameRepeat)
            mLoopLen = std::max(32, mFrameLen >> (mRng.next() % 4u));
         if (mFrameNow == kFrameGarble) {
            mRingHz = 200.0f * std::pow(12.0f, mRng.uniform());
            mHoldLen = 1 + static_cast<int>(mFs / 48000.0f * (4.0f + 14.0f * mRng.uniform()));
         }
      }
      const float g = mMusic.next();
      mCarrier.next();
      mHistory[0][mHistoryPos] = mus[0][i];
      mHistory[1][mHistoryPos] = mus[1][i];

      float out[2] = {mus[0][i], mus[1][i]};
      if (mFrameNow == kFrameMute) {
         out[0] = out[1] = 0.0f;
      } else if (mFrameNow == kFrameRepeat) {
         const uint32_t at = (mGoodFrame + static_cast<uint32_t>(mFramePos % mLoopLen)) % size;
         out[0] = mHistory[0][at];
         out[1] = mHistory[1][at];
      } else if (mFrameNow == kFrameGarble) {
         if (--mHoldLeft <= 0) {
            mHoldLeft = mHoldLen;
            for (int c = 0; c < 2; ++c)
               mHold[c] = std::round(mus[c][i] * 7.0f) / 7.0f;
         }
         mRingPhase = wrap1(mRingPhase + mRingHz / mFs);
         const float ring = 0.35f + 0.65f * sine1(mRingPhase);
         out[0] = mHold[0] * ring;
         out[1] = mHold[1] * ring;
      }
      // Frames join without a click where both are whole, and nearly so where
      // they are not.
      float edge = 1.0f;
      const int left = mFrameLen - mFramePos;
      if (mFramePos < ramp && (mFrameBefore != kFrameClean || mFrameNow != kFrameClean))
         edge = static_cast<float>(mFramePos) / static_cast<float>(ramp);
      if (left < ramp && (mFrameNext != kFrameClean || mFrameNow != kFrameClean))
         edge = std::min(edge, static_cast<float>(left) / static_cast<float>(ramp));
      mus[0][i] = g * out[0] * edge;
      mus[1][i] = g * out[1] * edge;

      // What else is on the air comes in frames as well.
      const bool hole = (hash32(mGoodFrame + static_cast<uint32_t>(mHashLen)) & 3u) == 0;
      if (hole)
         emit[i] = 0.0f;

      mHistoryPos = (mHistoryPos + 1) % size;
      if (++mFramePos >= mFrameLen)
         mFramePos = 0;
   }
}

// ------------------------------------------------------------------- the whole

void Engine::renderChunk(float *l, float *r, int n) {
   float mus[2][kChunk], nz[2][kChunk] = {}, emit[kChunk] = {};
   for (int i = 0; i < n; ++i) {
      // One bad sample from somewhere else must not live in the filters.
      const float a = std::isfinite(l[i]) ? std::min(16.0f, std::max(-16.0f, l[i])) : 0.0f;
      const float b = std::isfinite(r[i]) ? std::min(16.0f, std::max(-16.0f, r[i])) : 0.0f;
      const float mid = 0.5f * (a + b), side = 0.5f * (a - b) * mStereo.next();
      mus[0][i] = mid + side;
      mus[1][i] = mid - side;
   }
   renderStatic(nz, n);
   renderCrackle(nz, n);
   renderEmitters(emit, n);

   switch (mBand) {
   case kBandFM: receiveFm(mus, n); break;
   case kBandDigital: receiveDigital(mus, emit, n); break;
   default: receiveAm(mus, n); break;
   }

   const uint32_t comb = static_cast<uint32_t>(mComb[0].size());
   for (int i = 0; i < n; ++i) {
      const float quiet = mNoiseGain.next();
      mHeteroPhase = wrap1(mHeteroPhase + mHeteroHz / mFs);
      const float whistle = mHetero.next() * sine1(mHeteroPhase);
      const float hum = mHumGain.next() * tableAt(mHumTable, kTableSize, mHumPhase);
      mHumPhase = wrap1(mHumPhase + 50.0f / mFs);

      const float delay = mSwooshDelay.next(), swoosh = mSwooshMix.next();
      const float drive = mDriveGain.next(), out = mOut.next() * mFadeGain.next();
      const float push = 1.0f + 9.0f * drive * drive;
      const float makeup = 1.0f / (1.0f + 3.2f * drive * drive);
      const float mix = mMix.next();
      float *io[2] = {l + i, r + i};
      for (int c = 0; c < 2; ++c) {
         float x = mus[c][i] + quiet * (mPopLp[c].tick(nz[c][i]) + 0.65f * emit[i]) + whistle;
         x = mDc[c].tick(mBandLp[c].tick(x));
         float lp, bp, hp;
         mBandHp[c].tick(x, lp, bp, hp);
         x = hp;

         mComb[c][mCombPos] = x;
         if (swoosh > 0.0f) {
            const uint32_t whole = static_cast<uint32_t>(delay);
            const float part = delay - static_cast<float>(whole);
            const uint32_t at = (mCombPos + comb - whole) % comb;
            const uint32_t before = (at + comb - 1) % comb;
            const float late = mComb[c][at] + part * (mComb[c][before] - mComb[c][at]);
            x = (x + swoosh * late) / (1.0f + 0.4f * swoosh);
         }

         // With Drive at zero the amplifier is a straight wire.
         x += hum;
         x += std::min(1.0f, drive * 8.0f) * (std::tanh(x * push) * makeup - x);
         if (mBoxKind != kSpeakerOff) {
            mBoxHp[c].tick(x, lp, bp, hp);
            x = mBoxLp[c].lowpass(hp);
            for (auto &b : mBox[c])
               x = b.tick(x);
         }
         // Mix at zero is the track, bit for bit.
         if (mix > 0.0f)
            *io[c] = mix >= 1.0f ? x * out : *io[c] * (1.0f - mix) + x * out * mix;
      }
      mCombPos = (mCombPos + 1) % comb;
   }
}

void Engine::process(float *l, float *r, uint32_t frames) {
   uint32_t done = 0;
   while (done < frames) {
      if (mTickLeft <= 0) {
         tick();
         mTickLeft = kChunk;
      }
      const int n = static_cast<int>(std::min<uint32_t>(static_cast<uint32_t>(mTickLeft), frames - done));
      renderChunk(l + done, r + done, n);
      mTickLeft -= n;
      done += static_cast<uint32_t>(n);
   }
}

} // namespace tunoize
