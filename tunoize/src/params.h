#pragma once

#include <cstdint>

#include "dsp/dial.h"
#include "plugincore/params.h"

namespace tunoize {

using namespace plugincore;

// Saved in presets and projects: append, never reorder or reuse.
enum ParamId : uint32_t {
   kParamTune = 0,
   kParamBand,
   kParamMix,
   kParamMusic,  // the track inside the radio, dB
   kParamOutput, // the radio, dB; the dry track is never touched
   kParamFlywheel,

   kParamScanMode,
   kParamScanSync,
   kParamScanTime,
   kParamScanRange,

   kParamSelectivity,
   kParamInterference,
   kParamFading,

   // The noises, in NoiseKind order.
   kParamStatic,
   kParamCrackle,
   kParamWhistle,
   kParamMorse,
   kParamData,
   kParamBuzz,
   kParamHum,
   kParamDial,

   kParamBandwidth,
   kParamStereo,
   kParamDrive,
   kParamSpeaker,

   kParamSeed,
   kParamIdle,

   // Position, width and level of each of the eight stations.
   kParamStation1Pos,
   kParamLastStation = kParamStation1Pos + 3 * kNumStations - 1,

   kNumParams
};

constexpr uint32_t stationPosParam(int s) { return kParamStation1Pos + 3u * static_cast<uint32_t>(s); }
constexpr uint32_t stationWidthParam(int s) { return stationPosParam(s) + 1u; }
constexpr uint32_t stationLevelParam(int s) { return stationPosParam(s) + 2u; }

enum NoiseKind {
   kNoiseStatic = 0,
   kNoiseCrackle,
   kNoiseWhistle,
   kNoiseMorse,
   kNoiseData,
   kNoiseBuzz,
   kNoiseHum,
   kNoiseDial,
   kNumNoises
};

enum ScanMode { kScanOff = 0, kScanSweep, kScanBackForth, kScanWander, kScanSeek, kNumScanModes };
enum Speaker { kSpeakerOff = 0, kSpeakerTable, kSpeakerPocket, kSpeakerCar, kSpeakerHorn, kNumSpeakers };

// Beats per scan cycle for a Scan Sync choice; 0 for Free.
double beatsForSync(int sync);

const ParamDesc *paramTable();
const ParamDesc *paramById(uint32_t id);
const ParamDesc *paramByKey(const char *key);

} // namespace tunoize
