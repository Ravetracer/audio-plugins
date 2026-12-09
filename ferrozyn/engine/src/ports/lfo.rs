//! `LFOParams::ports` (`Params/LFOParams.cpp`).

use crate::params::lfo_params::LFOParams;
use crate::ports::{Entry, HasPorts};

const LFO_TYPES: &[(i32, &str)] = &[
    (0, "sine"),
    (1, "triangle"),
    (2, "square"),
    (3, "up"),
    (4, "down"),
    (5, "exp1"),
    (6, "exp2"),
    (7, "random"),
];

static PORTS: &[Entry<LFOParams>] = &[
    p_float!(LFOParams, freq, short = "freq", unit = "HZ", scale = "logarithmic", min = 0.0, max = 85.25,
        logmin = 0.0775679,
        doc = "frequency of LFO\nlfo frequency = Pfreq * stretch\ntrue frequency is [0,85.25] Hz"),
    p_zyn!(LFOParams, Pintensity, short = "depth", default = "0", doc = "Intensity of LFO"),
    p_zyn!(LFOParams, Pstartphase, short = "start", default = "64", doc = "Starting Phase"),
    p_zyn!(LFOParams, Pcutoff, short = "lp", default = "127", doc = "RND/SQR lp-filter freq"),
    // rOption with rLinear(0,127): the range is the option's.
    p_option!(LFOParams, PLFOtype, short = "type", scale = "linear", min = 0, max = 127, default = "sine",
        options = LFO_TYPES, doc = "Shape of LFO"),
    p_zyn!(LFOParams, Prandomness, short = "a.r.", default = "0",
        doc = "Amplitude Randomness (calculated uniformly at each cycle)"),
    p_zyn!(LFOParams, Pfreqrand, short = "f.r.", default = "0",
        doc = "Frequency Randomness (calculated uniformly at each cycle)"),
    p_float!(LFOParams, delay, short = "delay", unit = "S", scale = "linear", min = 0.0, max = 4.0, default = "0.0",
        doc = "Delay before LFO start\n0..4 second delay"),
    p_float!(LFOParams, fadein, short = "f.in", unit = "S", scale = "linear", min = 0.0, max = 10.0, default = "0.0",
        doc = "Time to ramp up LFO amplitude\n               0..10 seconds"),
    p_float!(LFOParams, fadeout, short = "f.out", unit = "S", scale = "linear", min = 0.001, max = 10.0,
        default = "10.0",
        doc = "Time to ramp down LFO amplitude on key release\n                0..10 seconds, 10=off (default)"),
    p_toggle!(LFOParams, Pcontinous, short = "c", default = "false", doc = "Enable for global operation"),
    p_zyn!(LFOParams, Pstretch, short = "str", default = "64", doc = "Note frequency stretch"),
    // rParamZyn's own 0..127 comes first, so the rLinear(0,99) of the
    // source never applies; the scale does.
    p_zyn!(LFOParams, numerator, short = "num", scale = "linear", default = "0", doc = "Numerator of ratio to bpm"),
    p_zyn!(LFOParams, denominator, short = "dem", scale = "linear", default = "4",
        doc = "Denominator of ratio to bpm"),
];

impl HasPorts for LFOParams {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
