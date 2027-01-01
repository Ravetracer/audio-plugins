#include "params.h"

#include <cmath>
#include <cstring>

#include "plugincore/param_macros.h"

namespace tunoize {

namespace {

const char *const kOnOff[] = {"Off", "On"};
// Presets store these names: append, never reorder.
const char *const kBandNames[] = {"AM", "SW", "FM", "Digital"};
const char *const kScanNames[] = {"Off", "Sweep", "Back & Forth", "Wander", "Seek"};
const char *const kSyncNames[] = {"Free",   "1/4",    "1/2",    "1 Bar",
                                  "2 Bars", "4 Bars", "8 Bars", "16 Bars"};
const char *const kSpeakerNames[] = {"Off", "Table Radio", "Pocket Radio", "Car Radio", "Horn"};

double logPos(double lo, double value, double hi) { return std::log(value / lo) / std::log(hi / lo); }

const ParamDesc kParams[kNumParams] = {
   PCT(kParamTune, "tune", "Tune", "Dial", 0.34,
       "Where the needle stands. Automate this to scrub through the band."),
   ENUM(kParamBand, "band", "Band", "Dial", 0, kBandNames,
        "The kind of radio. Each has its own noise and its own way of losing a station."),
   PCT(kParamMix, "mix", "Mix", "Output", 1.0,
       "Radio against the untouched track. Fade it to zero and only the track is left."),
   LIN(kParamMusic, "music", "Music", "Output", -24.0, 24.0, 0.0, "dB",
       "How loud the track is broadcast, against the noise around it."),
   LIN(kParamOutput, "output", "Radio Level", "Output", -24.0, 24.0, 0.0, "dB",
       "Volume of the radio. The untouched track keeps its own level."),
   LOG(kParamFlywheel, "flywheel", "Flywheel", "Dial", logPos(1.0, 40.0, 2000.0), 1.0, 2000.0, "ms",
       "The weight behind the tuning knob: how long the needle takes to follow."),

   ENUM(kParamScanMode, "scan", "Scan", "Scan", 0, kScanNames,
        "Turns the dial by itself: through the range, to and fro, aimlessly, or from station to station."),
   ENUM(kParamScanSync, "scan_sync", "Scan Sync", "Scan", 5, kSyncNames,
        "How long one scan takes, in the song's time. Free uses Scan Time instead."),
   LOG(kParamScanTime, "scan_time", "Scan Time", "Scan", logPos(0.1, 8.0, 60.0), 0.1, 60.0, "s",
       "How long one scan takes when Scan Sync is Free."),
   PCT(kParamScanRange, "scan_range", "Scan Range", "Scan", 1.0,
       "How much of the dial a scan covers, around the place Tune is set to."),

   PCT(kParamSelectivity, "selectivity", "Selectivity", "Reception", 0.5,
       "How sharply a station begins and ends: a soft fade into it, or a hard edge."),
   PCT(kParamInterference, "interference", "Interference", "Reception", 0.15,
       "How much of the noise stays under the track when a station is tuned in."),
   PCT(kParamFading, "fading", "Fading", "Reception", 0.25,
       "Reception that comes and goes: slow swells on AM and SW, flutter on FM, dropouts on Digital."),

   PCT(kParamStatic, "static", "Static", "Noise", 0.62,
       "The noise between the stations."),
   PCT(kParamCrackle, "crackle", "Crackle", "Noise", 0.35,
       "Pops, clicks and distant lightning."),
   PCT(kParamWhistle, "whistle", "Whistle", "Noise", 0.4,
       "Carriers that sweep down to nothing and up again as the needle crosses them."),
   PCT(kParamMorse, "morse", "Morse", "Noise", 0.45,
       "Morse transmitters at their own places on the dial."),
   PCT(kParamData, "data", "Data", "Noise", 0.4,
       "Data streams: teletype, modems, multitone and picture transmissions."),
   PCT(kParamBuzz, "buzz", "Buzz", "Noise", 0.35,
       "Buzzing interference: power supplies, jammers and pulsed radar."),
   PCT(kParamHum, "hum", "Hum", "Noise", 0.12,
       "Mains hum from the set itself. It is there on every frequency."),
   PCT(kParamDial, "dial_noise", "Dial Noise", "Noise", 0.35,
       "Scratching contacts while the needle moves, and the clunk of the band keys."),

   LOG(kParamBandwidth, "bandwidth", "Bandwidth", "Sound", 0.5, 0.25, 4.0, "x",
       "How much treble gets through, against what the band would really give."),
   PCT(kParamStereo, "stereo", "Stereo", "Sound", 0.0,
       "0 % is a mono radio. Higher keeps the track's width and spreads the noise."),
   PCT(kParamDrive, "drive", "Drive", "Sound", 0.2,
       "Pushes the radio's amplifier."),
   ENUM(kParamSpeaker, "speaker", "Speaker", "Sound", 1, kSpeakerNames,
        "The cabinet the radio plays through. Off is a clean line output."),

   STEP(kParamSeed, "seed", "Ether", "Noise", 1, 999, 7, "",
        "Who else is on the air, and where. Every number is another night."),
   ENUM(kParamIdle, "idle_noise", "Noise When Stopped", "Output", 1, kOnOff,
        "Off keeps the noise quiet while the song is stopped."),

   PCT(stationPosParam(0), "st1_pos", "Station 1 Position", "Stations", 0.12, "Where the station is on the dial."),
   LIN(stationWidthParam(0), "st1_width", "Station 1 Width", "Stations", 0.5, 60.0, 7, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(0), "st1_level", "Station 1 Level", "Stations", 1,
       "How much of the track comes through here. 0 % is no station."),
   PCT(stationPosParam(1), "st2_pos", "Station 2 Position", "Stations", 0.34, "Where the station is on the dial."),
   LIN(stationWidthParam(1), "st2_width", "Station 2 Width", "Stations", 0.5, 60.0, 9, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(1), "st2_level", "Station 2 Level", "Stations", 1,
       "How much of the track comes through here. 0 % is no station."),
   PCT(stationPosParam(2), "st3_pos", "Station 3 Position", "Stations", 0.52, "Where the station is on the dial."),
   LIN(stationWidthParam(2), "st3_width", "Station 3 Width", "Stations", 0.5, 60.0, 5, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(2), "st3_level", "Station 3 Level", "Stations", 0.6,
       "How much of the track comes through here. 0 % is no station."),
   PCT(stationPosParam(3), "st4_pos", "Station 4 Position", "Stations", 0.7, "Where the station is on the dial."),
   LIN(stationWidthParam(3), "st4_width", "Station 4 Width", "Stations", 0.5, 60.0, 10, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(3), "st4_level", "Station 4 Level", "Stations", 1,
       "How much of the track comes through here. 0 % is no station."),
   PCT(stationPosParam(4), "st5_pos", "Station 5 Position", "Stations", 0.9, "Where the station is on the dial."),
   LIN(stationWidthParam(4), "st5_width", "Station 5 Width", "Stations", 0.5, 60.0, 6, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(4), "st5_level", "Station 5 Level", "Stations", 0.8,
       "How much of the track comes through here. 0 % is no station."),
   PCT(stationPosParam(5), "st6_pos", "Station 6 Position", "Stations", 0.22, "Where the station is on the dial."),
   LIN(stationWidthParam(5), "st6_width", "Station 6 Width", "Stations", 0.5, 60.0, 6, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(5), "st6_level", "Station 6 Level", "Stations", 0,
       "How much of the track comes through here. 0 % is no station."),
   PCT(stationPosParam(6), "st7_pos", "Station 7 Position", "Stations", 0.6, "Where the station is on the dial."),
   LIN(stationWidthParam(6), "st7_width", "Station 7 Width", "Stations", 0.5, 60.0, 6, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(6), "st7_level", "Station 7 Level", "Stations", 0,
       "How much of the track comes through here. 0 % is no station."),
   PCT(stationPosParam(7), "st8_pos", "Station 8 Position", "Stations", 0.8, "Where the station is on the dial."),
   LIN(stationWidthParam(7), "st8_width", "Station 8 Width", "Stations", 0.5, 60.0, 6, "%",
       "How much of the dial the station covers."),
   PCT(stationLevelParam(7), "st8_level", "Station 8 Level", "Stations", 0,
       "How much of the track comes through here. 0 % is no station."),
};
#undef LIN
#undef PCT
#undef BIPCT
#undef LOG
#undef STEP
#undef ENUM

} // namespace

double beatsForSync(int sync) {
   static const double kBeats[] = {0.0, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0};
   return sync >= 0 && sync < 8 ? kBeats[sync] : 0.0;
}

const ParamDesc *paramTable() { return kParams; }
const ParamDesc *paramById(uint32_t id) { return id < kNumParams ? &kParams[id] : nullptr; }
const ParamDesc *paramByKey(const char *key) { return paramByKeyIn(kParams, kNumParams, key); }

} // namespace tunoize
