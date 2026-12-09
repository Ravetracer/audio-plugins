//! `EffectMgr::ports` (`Effects/EffectMgr.cpp`) and the effects' own tables
//! (`Effects/Alienwah.cpp`, `Chorus.cpp`, ... `Reverse.cpp`, the macros in
//! `Effects/Effect.h`).
//!
//! The manager's ports are the same for insertion, system and part effects
//! (`/insefx#8/`, `/sysefx#4/`, `/part#16/partefx#3/`); what differs is the
//! `insertion` flag the effect was made with, which the effects' own
//! `changepar` looks at (wet/dry volume). `Pvolume`, `Ppanning` and
//! `parameter#128` go through `seteffectparrt`, so they also update the
//! stored settings; `preset` is `changepresetrt` and `efftype`
//! `changeeffectrt`, both without `avoidSmash`.
//!
//! Each effect's table is a child of the manager named after its class
//! (`Alienwah/`, `EQ/`, ...). As in Zyn, where the port `dynamic_cast`s
//! `efx`, a child exists only while the current effect is of that type.
//! Inside, almost every port is `rEffPar` and friends: a read is
//! `getpar(idx)`, a write `changepar(idx, value)` with the argument
//! converted to `unsigned char` and no range check (the range is metadata
//! only). The effects' `preset` ports call the effect's own `setpreset`, not
//! the manager's, so they leave the manager's stored preset and settings
//! alone.

use crate::effects::alienwah::Alienwah;
use crate::effects::chorus::Chorus;
use crate::effects::distortion::Distortion;
use crate::effects::dynamic_filter::DynamicFilter;
use crate::effects::echo::Echo;
use crate::effects::effect_mgr::EffectMgr;
use crate::effects::eq::{Band, EQ};
use crate::effects::phaser::Phaser;
use crate::effects::reverb::Reverb;
use crate::effects::reverse::Reverse;
use crate::effects::sympathetic::Sympathetic;
use crate::effects::Effect;
use crate::globals::MAX_EQ_BANDS;
use crate::params::FilterParams;
use crate::ports::{Ctx, Entry, HasPorts, Kind, Meta, Value, arg_as, as_node, as_node_mut, rlimit};
use crate::time::AbsTime;

/// The argument of an `::i` port: an int (a float is converted, as the other
/// tables do); a toggle or a string does not match the port.
fn int_arg(v: &Value) -> Option<i32> {
    match v {
        Value::I(i) => Some(*i),
        Value::F(f) => Some(*f as i32),
        Value::T(_) | Value::S(_) => None,
    }
}

/// The argument of an `::i:c:S` option port (`rCOptionCb_`): a name is
/// looked up and not limited, a number is limited by the port's range if it
/// has one. An unknown name is ignored (Zyn asserts).
fn option_arg(m: &Meta, v: &Value) -> Option<i32> {
    match v {
        Value::S(s) => m.option_value(s),
        v => int_arg(v).map(|i| rlimit(m, i)),
    }
}

/// The master's clock for a write that needs the tempo or makes a Reverse;
/// a stopped one at 120 BPM when the table is used without a master.
fn with_time(ctx: &Ctx, f: impl FnOnce(&AbsTime)) {
    match ctx.time {
        Some(t) => f(t),
        None => {
            let t = match ctx.synth {
                Some(s) => AbsTime::from_synth(s),
                None => AbsTime::new(1.0, 1),
            };
            f(&t)
        }
    }
}

// ---------------------------------------------------------------------------
// The effects' tables

/// `rEffPar`, `rEffParCommon` (`Pvolume`, `Ppanning`) and Sympathetic's
/// `rEffParRange`: `changepar(idx, (unsigned char)arg)`, unchecked.
macro_rules! par {
    ($T:ty, $idx:expr, $name:literal $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::<$T>::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &$T| Value::I(o.getpar($idx) as i32),
            set: |o: &mut $T, v, _| {
                if let Some(i) = int_arg(&v) {
                    o.changepar($idx, i as u8);
                }
            },
        }
    };
}

/// `rEffParOpt`: `rCOptionCb_` over `getpar`/`changepar`.
macro_rules! opt {
    ($T:ty, $idx:expr, $name:literal $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::<$T>::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &$T| Value::I(o.getpar($idx) as i32),
            set: |o: &mut $T, v, _| {
                let m = port_meta!($name, Kind::I $(, $k = $v)*);
                if let Some(i) = option_arg(&m, &v) {
                    o.changepar($idx, i as u8);
                }
            },
        }
    };
}

/// `rEffParTF`: `changepar(idx, T*127)`; reads as `getpar(idx) != 0`.
macro_rules! tf {
    ($T:ty, $idx:expr, $name:literal $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::<$T>::Param {
            meta: port_meta!($name, Kind::T $(, $k = $v)*),
            get: |o: &$T| Value::T(o.getpar($idx) != 0),
            set: |o: &mut $T, v, _| o.changepar($idx, if v.as_t() { 127 } else { 0 }),
        }
    };
}

/// The effect's own `preset::i`: `setpreset((unsigned char)arg)`; reads
/// `Ppreset`.
macro_rules! preset {
    ($T:ty $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::<$T>::Param {
            meta: port_meta!("preset", Kind::I $(, $k = $v)*),
            get: |o: &$T| Value::I(o.base().Ppreset as i32),
            set: |o: &mut $T, v, _| {
                if let Some(i) = int_arg(&v) {
                    o.setpreset(i as u8);
                }
            },
        }
    };
}

/// Phaser's `rParamPhaser(name)`: `setname((unsigned char)arg)`, unchecked;
/// reads `Pname`.
macro_rules! phaser {
    ($name:literal, $field:ident, $setter:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::<Phaser>::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &Phaser| Value::I(o.$field as i32),
            set: |o: &mut Phaser, v, _| {
                if let Some(i) = int_arg(&v) {
                    o.$setter(i as u8);
                }
            },
        }
    };
}

const ALIENWAH_PRESET: &[(i32, &str)] = &[(0, "wah 1"), (1, "wah 2"), (2, "wah 3"), (3, "wah 4")];
const ALIENWAH_PLFOTYPE: &[(i32, &str)] = &[(0, "sine"), (1, "triangle")];
const CHORUS_PRESET: &[(i32, &str)] = &[(0, "Chorus1"), (1, "Chorus2"), (2, "Chorus3"), (3, "Celeste1"), (4, "Celeste2"), (5, "Flange1"), (6, "Flange2"), (7, "Flange3"), (8, "Flange4"), (9, "Flange5"), (10, "Triple"), (11, "Dual")];
const CHORUS_PLFOTYPE: &[(i32, &str)] = &[(0, "sine"), (1, "tri")];
const CHORUS_PFLANGEMODE: &[(i32, &str)] = &[(0, "CHORUS"), (1, "FLANGE"), (2, "TRIPLE"), (3, "DUAL")];
const DISTORTION_PRESET: &[(i32, &str)] = &[(0, "Overdrive 1"), (1, "Overdrive 2"), (2, "A. Exciter 1"), (3, "A. Exciter 2"), (4, "Guitar Amp"), (5, "Quantisize")];
const DISTORTION_PTYPE: &[(i32, &str)] = &[(0, "Arctangent"), (1, "Asymmetric"), (2, "Pow"), (3, "Sine"), (4, "Quantisize"), (5, "Zigzag"), (6, "Limiter"), (7, "Upper Limiter"), (8, "Lower Limiter"), (9, "Inverse Limiter"), (10, "Clip"), (11, "Asym2"), (12, "Pow2"), (13, "Sigmoid"), (14, "Tanh"), (15, "Cubic"), (16, "Square")];
const DYNAMICFILTER_PLFOTYPE: &[(i32, &str)] = &[(0, "sin"), (1, "tri")];
const ECHO_PRESET: &[(i32, &str)] = &[(0, "Echo 1"), (1, "Echo 2"), (2, "Echo 3"), (3, "Simple Echo"), (4, "Canyon"), (5, "Panning Echo 1"), (6, "Panning Echo 2"), (7, "Panning Echo 3"), (8, "Feedback Echo")];
const PHASER_PRESET: &[(i32, &str)] = &[(0, "Phaser 1"), (1, "Phaser 2"), (2, "Phaser 3"), (3, "Phaser 4"), (4, "Phaser 5"), (5, "Phaser 6"), (6, "APhaser 1"), (7, "APhaser 2"), (8, "APhaser 3"), (9, "APhaser 4"), (10, "APhaser 5"), (11, "APhaser 6")];
const PHASER_LFO_PLFOTYPE: &[(i32, &str)] = &[(0, "sine"), (1, "tri")];
const REVERB_PRESET: &[(i32, &str)] = &[(0, "Cathedral1"), (1, "Cathedral2"), (2, "Cathedral3"), (3, "Hall1"), (4, "Hall2"), (5, "Room1"), (6, "Room2"), (7, "Basement"), (8, "Tunnel"), (9, "Echoed1"), (10, "Echoed2"), (11, "VeryLong1"), (12, "VeryLong2")];
const REVERB_PTYPE: &[(i32, &str)] = &[(0, "Random"), (1, "Freeverb"), (2, "Bandwidth")];
const SYMPATHETIC_PRESET: &[(i32, &str)] = &[(0, "Generic"), (1, "Piano"), (2, "Grand"), (3, "Guitar"), (4, "12-String")];
const REVERSE_PRESET: &[(i32, &str)] = &[(0, "noteon"), (1, "noteonoff"), (2, "auto")];
const REVERSE_PSYNCMODE: &[(i32, &str)] = &[(0, "NOTEON"), (1, "NOTEONOFF"), (2, "AUTO"), (3, "HOST")];

static ALIENWAH_PORTS: &[Entry<Alienwah>] = &[
    preset!(Alienwah, default = "0", options = ALIENWAH_PRESET, doc = "Instrument Presets"),
    par!(Alienwah, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, default = "63", doc = "amount of effect"),
    par!(Alienwah, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Alienwah, 2, "Pfreq", short = "freq", scale = "linear", min = 0, max = 127, doc = "Effect Frequency"),
    par!(Alienwah, 3, "Pfreqrnd", short = "rand", scale = "linear", min = 0, max = 127, default = "0", doc = "Frequency Randomness"),
    opt!(Alienwah, 4, "PLFOtype", short = "shape", options = ALIENWAH_PLFOTYPE, doc = "LFO Shape"),
    par!(Alienwah, 5, "PStereo", short = "stereo", scale = "linear", min = 0, max = 127, doc = "Stereo Mode"),
    par!(Alienwah, 6, "Pdepth", short = "depth", scale = "linear", min = 0, max = 127, doc = "LFO Depth"),
    par!(Alienwah, 7, "Pfeedback", short = "fb", scale = "linear", min = 0, max = 127, default = "105", doc = "Feedback"),
    par!(Alienwah, 8, "Pdelay", short = "delay", scale = "linear", min = 0, max = 127, doc = "Delay"),
    par!(Alienwah, 9, "Plrcross", short = "l/r", scale = "linear", min = 0, max = 127, default = "0", doc = "Left/Right Crossover"),
    par!(Alienwah, 10, "Pphase", short = "phase", scale = "linear", min = 0, max = 127, default = "64", doc = "Phase"),
];

static CHORUS_PORTS: &[Entry<Chorus>] = &[
    preset!(Chorus, default = "0", options = CHORUS_PRESET, doc = "Instrument Presets"),
    par!(Chorus, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, default = "64", doc = "amount of effect"),
    par!(Chorus, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Chorus, 2, "Pfreq", short = "freq", scale = "linear", min = 0, max = 127, doc = "Effect Frequency"),
    par!(Chorus, 3, "Pfreqrnd", short = "rand", scale = "linear", min = 0, max = 127, default = "0", doc = "Frequency Randomness"),
    opt!(Chorus, 4, "PLFOtype", short = "shape", options = CHORUS_PLFOTYPE, doc = "LFO Shape"),
    par!(Chorus, 5, "PStereo", short = "stereo", scale = "linear", min = 0, max = 127, doc = "Stereo Mode"),
    par!(Chorus, 6, "Pdepth", short = "depth", scale = "linear", min = 0, max = 127, doc = "LFO Depth"),
    par!(Chorus, 7, "Pdelay", short = "delay", scale = "linear", min = 0, max = 127, doc = "Delay"),
    par!(Chorus, 8, "Pfeedback", short = "fb", scale = "linear", min = 0, max = 127, doc = "Feedback"),
    par!(Chorus, 9, "Plrcross", short = "l/r", scale = "linear", min = 0, max = 127, default = "0", doc = "Left/Right Crossover"),
    opt!(Chorus, 10, "Pflangemode", short = "mode", default = "CHORUS", options = CHORUS_PFLANGEMODE, doc = "Chorus Mode"),
    tf!(Chorus, 11, "Poutsub", short = "sub", default = "false", doc = "Output Subtraction"),
];

static DISTORTION_PORTS: &[Entry<Distortion>] = &[
    preset!(Distortion, default = "0", options = DISTORTION_PRESET, doc = "Instrument Presets"),
    par!(Distortion, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, doc = "amount of effect"),
    par!(Distortion, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Distortion, 2, "Plrcross", short = "l/r", scale = "linear", min = 0, max = 127, default = "35", doc = "Left/Right Crossover"),
    par!(Distortion, 3, "Pdrive", short = "drive", scale = "linear", min = 0, max = 127, doc = "Input amplification"),
    par!(Distortion, 4, "Plevel", short = "output", scale = "linear", min = 0, max = 127, doc = "Output amplification"),
    opt!(Distortion, 5, "Ptype", short = "type", scale = "linear", min = 0, max = 127, options = DISTORTION_PTYPE, doc = "Distortion Shape"),
    tf!(Distortion, 6, "Pnegate", short = "neg", default = "false", doc = "Negate Signal"),
    par!(Distortion, 7, "Plpf", short = "lpf", scale = "linear", min = 0, max = 127, default = "127", doc = "Low Pass Cutoff"),
    par!(Distortion, 8, "Phpf", short = "hpf", scale = "linear", min = 0, max = 127, default = "0", doc = "High Pass Cutoff"),
    tf!(Distortion, 9, "Pstereo", short = "stereo", doc = "Stereo"),
    tf!(Distortion, 10, "Pprefiltering", short = "p.filt", default = "false", doc = "Filtering before/after non-linearity"),
    par!(Distortion, 11, "Pfuncpar", short = "shape", scale = "linear", min = 0, max = 127, default = "32", doc = "Shape of the wave shaping function"),
    par!(Distortion, 12, "Poffset", short = "offset", scale = "linear", min = 0, max = 127, default = "64", doc = "Input DC Offset"),
];

static DYNAMICFILTER_PORTS: &[Entry<DynamicFilter>] = &[
    par!(DynamicFilter, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, default = "55", doc = "amount of effect"),
    par!(DynamicFilter, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(DynamicFilter, 2, "Pfreq", short = "freq", scale = "linear", min = 0, max = 127, doc = "Effect Frequency"),
    par!(DynamicFilter, 3, "Pfreqrnd", short = "rand", scale = "linear", min = 0, max = 127, default = "0", doc = "Frequency Randomness"),
    opt!(DynamicFilter, 4, "PLFOtype", short = "shape", default = "sin", options = DYNAMICFILTER_PLFOTYPE, doc = "LFO Shape"),
    par!(DynamicFilter, 5, "PStereo", short = "stereo", scale = "linear", min = 0, max = 127, doc = "Stereo Mode"),
    par!(DynamicFilter, 6, "Pdepth", short = "depth", scale = "linear", min = 0, max = 127, doc = "LFO Depth"),
    par!(DynamicFilter, 7, "Pampsns", short = "sense", scale = "linear", min = 0, max = 127, default = "0", doc = "how the filter varies according to the input amplitude"),
    par!(DynamicFilter, 8, "Pampsnsinv", short = "sns.inv", scale = "linear", min = 0, max = 127, default = "0", doc = "Sense Inversion"),
    par!(DynamicFilter, 9, "Pampsmooth", short = "smooth", scale = "linear", min = 0, max = 127, default = "60", doc = "how smooth the input amplitude changes the filter"),
];

static ECHO_PORTS: &[Entry<Echo>] = &[
    preset!(Echo, default = "0", options = ECHO_PRESET, doc = "Instrument Presets"),
    par!(Echo, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, default = "67", doc = "amount of effect"),
    par!(Echo, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Echo, 2, "Pdelay", short = "delay", scale = "linear", min = 0, max = 127, doc = "Length of Echo"),
    par!(Echo, 3, "Plrdelay", short = "lr delay", scale = "linear", min = 0, max = 127, default = "64", doc = "Difference In Left/Right Delay"),
    par!(Echo, 4, "Plrcross", short = "cross", scale = "linear", min = 0, max = 127, default = "30", doc = "Left/Right Crossover"),
    par!(Echo, 5, "Pfb", short = "feedback", scale = "linear", min = 0, max = 127, doc = "Echo Feedback"),
    par!(Echo, 6, "Phidamp", short = "damp", scale = "linear", min = 0, max = 127, doc = "Dampen High Frequencies"),
];

static EQ_PORTS: &[Entry<EQ>] = &[
    par!(EQ, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, default = "67", doc = "amount of effect"),
    Entry::Child {
        name: "filter",
        count: Some(MAX_EQ_BANDS),
        walk: <Band as HasPorts>::walk,
        get: |o, i| Some(as_node::<Band>(o.band(i))),
        get_mut: |o, i| Some(as_node_mut::<Band>(o.band_mut(i))),
    },
];

static PHASER_PORTS: &[Entry<Phaser>] = &[
    preset!(Phaser, default = "0", options = PHASER_PRESET, doc = "Instrument Presets"),
    par!(Phaser, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, default = "64", doc = "amount of effect"),
    par!(Phaser, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Phaser, 2, "lfo.Pfreq", short = "freq", scale = "linear", min = 0, max = 127, doc = "LFO frequency"),
    par!(Phaser, 3, "lfo.Prandomness", short = "rnd.", scale = "linear", min = 0, max = 127, default = "0", doc = "LFO randomness"),
    opt!(Phaser, 4, "lfo.PLFOtype", short = "type", default = "sine", options = PHASER_LFO_PLFOTYPE, doc = "lfo shape"),
    par!(Phaser, 5, "lfo.Pstereo", short = "stereo", scale = "linear", min = 0, max = 127, default = "64", doc = "Left/right channel phase shift"),
    par!(Phaser, 6, "Pdepth", short = "depth", scale = "linear", min = 0, max = 127, doc = "LFP depth"),
    par!(Phaser, 7, "Pfb", short = "fb", scale = "linear", min = 0, max = 127, doc = "Feedback"),
    par!(Phaser, 8, "Pstages", short = "stages", scale = "linear", min = 0, max = 127, doc = ""),
    // rParamPhaser(lrcross): Effect::setlrcross takes a (signed) char, and
    // the read gives Plrcross as that char.
    Entry::Param {
        meta: port_meta!("Plrcross", Kind::I, short = "cross", min = 0, max = 127, default = "0", doc = "Channel routing"),
        get: |o: &Phaser| Value::I(o.base.Plrcross as i32),
        set: |o: &mut Phaser, v, _| {
            if let Some(i) = int_arg(&v) {
                o.base.setlrcross(i as i8);
            }
        },
    },
    phaser!("Poffset", Poffset, setoffset, short = "off", min = 0, max = 127, default = "0", doc = "Offset"),
    tf!(Phaser, 10, "Poutsub", short = "sub", default = "false", doc = "Invert output"),
    phaser!("Pphase", Pphase, setphase, short = "phase", min = 0, max = 127, doc = ""),
    phaser!("Pwidth", Pwidth, setwidth, short = "width", min = 0, max = 127, doc = ""),
    tf!(Phaser, 12, "Phyper", short = "hyp.", default = "false", doc = "Square the LFO"),
    par!(Phaser, 13, "Pdistortion", short = "distort", scale = "linear", min = 0, max = 127, default = "0", doc = "Distortion"),
    tf!(Phaser, 14, "Panalog", short = "analog", default = "false", doc = "Use analog phaser"),
];

static REVERB_PORTS: &[Entry<Reverb>] = &[
    preset!(Reverb, default = "0", options = REVERB_PRESET, doc = "Instrument Presets"),
    par!(Reverb, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, default = "90", doc = "amount of effect"),
    par!(Reverb, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Reverb, 2, "Ptime", short = "time", scale = "linear", min = 0, max = 127, doc = "Length of Reverb"),
    par!(Reverb, 3, "Pidelay", short = "i.time", scale = "linear", min = 0, max = 127, doc = "Delay for first impulse"),
    par!(Reverb, 4, "Pidelayfb", short = "i.fb", scale = "linear", min = 0, max = 127, default = "0", doc = "Feedback for first impulse"),
    par!(Reverb, 7, "Plpf", short = "lpf", scale = "linear", min = 0, max = 127, default = "127", doc = "Low pass filter"),
    par!(Reverb, 8, "Phpf", short = "hpf", scale = "linear", min = 0, max = 127, default = "0", doc = "High pass filter"),
    par!(Reverb, 9, "Plohidamp", short = "damp", scale = "linear", min = 0, max = 127, doc = "Dampening"),
    opt!(Reverb, 10, "Ptype", short = "type", default = "Random", options = REVERB_PTYPE, doc = "Type"),
    par!(Reverb, 11, "Proomsize", short = "size", scale = "linear", min = 0, max = 127, default = "64", doc = "Room Size"),
    par!(Reverb, 12, "Pbandwidth", short = "bw", scale = "linear", min = 0, max = 127, default = "20", doc = "Bandwidth"),
];

static SYMPATHETIC_PORTS: &[Entry<Sympathetic>] = &[
    preset!(Sympathetic, default = "0", options = SYMPATHETIC_PRESET, doc = "Instrument Presets"),
    par!(Sympathetic, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, doc = "amount of effect"),
    par!(Sympathetic, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Sympathetic, 2, "Pq", short = "q", scale = "linear", min = 0, max = 127, default = "65", doc = "Resonance"),
    par!(Sympathetic, 3, "Pdrive", short = "dr", scale = "linear", min = 0, max = 127, default = "65", doc = "Input Amplification"),
    par!(Sympathetic, 4, "Plevel", short = "lev", scale = "linear", min = 0, max = 127, default = "65", doc = "Output Amplification"),
    par!(Sympathetic, 5, "Punison_frequency_spread", short = "detune", scale = "linear", min = 0, max = 127, default = "30", doc = "Unison String Detune"),
    tf!(Sympathetic, 6, "Pnegate", short = "neg", default = "false", doc = "Negate Signal"),
    par!(Sympathetic, 7, "Plpf", short = "lpf", scale = "linear", min = 0, max = 127, default = "127", doc = "Low Pass Cutoff"),
    par!(Sympathetic, 8, "Phpf", short = "hpf", scale = "linear", min = 0, max = 127, default = "0", doc = "High Pass Cutoff"),
    par!(Sympathetic, 9, "Punison_size", short = "uni", scale = "linear", min = 1, max = 3, default = "1", doc = "Number of Unison Strings"),
    par!(Sympathetic, 10, "Pstrings", short = "str", scale = "linear", min = 0, max = 76, default = "12", doc = "Number of Strings"),
    par!(Sympathetic, 11, "Pbasenote", short = "base", scale = "linear", min = 0, max = 127, default = "57", doc = "Midi Note of Lowest String"),
    // rArrayF(freqs, 88): limited, stored, nothing else.
    Entry::Array {
        meta: port_meta!("freqs", Kind::F, scale = "linear", min = 27.5, max = 4186.01, doc = "String Frequencies"),
        count: 88,
        get: |o, i| Value::F(o.freqs[i]),
        set: |o, i, v, _| {
            let m = port_meta!("freqs", Kind::F, min = 27.5, max = 4186.01);
            o.freqs[i] = rlimit(&m, arg_as::<f32>(&v));
        },
    },
];

static REVERSE_PORTS: &[Entry<Reverse>] = &[
    preset!(Reverse, short = "preset", default = "0", options = REVERSE_PRESET, doc = "Instrument Presets"),
    par!(Reverse, 0, "Pvolume", short = "amt", scale = "linear", min = 0, max = 127, doc = "amount of effect"),
    par!(Reverse, 1, "Ppanning", short = "pan", scale = "linear", min = 0, max = 127, default = "64", doc = "panning"),
    par!(Reverse, 2, "Pdelay", short = "delay", scale = "linear", min = 0, max = 127, default = "25", doc = "Length of Reversed Segment"),
    tf!(Reverse, 3, "Pstereo", short = "stereo", default = "false", doc = "Enable Stereo Processing"),
    par!(Reverse, 4, "Pphase", short = "phase", scale = "linear", min = 0, max = 127, default = "64", doc = "Phase offset for Reversed Segment"),
    par!(Reverse, 5, "Pcrossfade", short = "fade", unit = "1/100 s", scale = "linear", min = 0, max = 127, default = "32", doc = "Cross Fade Time between Reversed Segments"),
    opt!(Reverse, 6, "Psyncmode", short = "mode", default = "NOTEON", options = REVERSE_PSYNCMODE, doc = "Sync Mode"),
];


const EQ_BAND_TYPES: &[(i32, &str)] = &[
    (0, "Off"),
    (1, "LP1"),
    (2, "HP1"),
    (3, "LP2"),
    (4, "HP2"),
    (5, "BP"),
    (6, "notch"),
    (7, "peak"),
    (8, "l.shelf"),
    (9, "h.shelf"),
];

/// EQ's `filterports` (`filter#8/`): `rEQ(offset)` is
/// `changepar(10 + 5*band + offset, enum_key_from_msg(...))` on the EQ,
/// which only touches that band. A number is taken as it is (the range is
/// metadata only), a name is looked up.
macro_rules! band {
    ($offset:expr, $name:literal $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::<Band>::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &Band| Value::I(o.getpar($offset) as i32),
            set: |o: &mut Band, v, _| {
                let m = port_meta!($name, Kind::I $(, $k = $v)*);
                let i = match &v {
                    Value::S(s) => m.option_value(s),
                    v => int_arg(v),
                };
                if let Some(i) = i {
                    o.changepar($offset, i as u8);
                }
            },
        }
    };
}

static EQ_BAND_PORTS: &[Entry<Band>] = &[
    band!(0, "Ptype", short = "type", default = "0", options = EQ_BAND_TYPES, doc = "Filter Type"),
    band!(1, "Pfreq", short = "freq", min = 0, max = 127, default = "64"),
    band!(2, "Pgain", short = "gain", min = 0, max = 127, default = "64"),
    band!(3, "Pq", short = "q", min = 0, max = 127, default = "64", doc = "Resonance/Bandwidth"),
    band!(4, "Pstages", short = "stages", min = 0, max = 4, default = "0", doc = "Additional filter stages"),
];

macro_rules! has_ports {
    ($($T:ty => $P:ident),* $(,)?) => {$(
        impl HasPorts for $T {
            fn ports() -> &'static [Entry<Self>] {
                $P
            }
        }
    )*};
}

has_ports!(
    Alienwah => ALIENWAH_PORTS,
    Chorus => CHORUS_PORTS,
    Distortion => DISTORTION_PORTS,
    DynamicFilter => DYNAMICFILTER_PORTS,
    Echo => ECHO_PORTS,
    EQ => EQ_PORTS,
    Band => EQ_BAND_PORTS,
    Phaser => PHASER_PORTS,
    Reverb => REVERB_PORTS,
    Sympathetic => SYMPATHETIC_PORTS,
    Reverse => REVERSE_PORTS,
);

// ---------------------------------------------------------------------------
// EffectMgr

const EFFECT_TYPES: &[(i32, &str)] = &[
    (0, "Disabled"),
    (1, "Reverb"),
    (2, "Echo"),
    (3, "Chorus"),
    (4, "Phaser"),
    (5, "Alienwah"),
    (6, "Distortion"),
    (7, "EQ"),
    (8, "DynFilter"),
    (9, "Sympathetic"),
    (10, "Reverse"),
];

/// `rSubtype(name)`: the effect's table, present only while `efx` is one.
macro_rules! subtype {
    ($C:ty, $name:literal) => {
        Entry::<EffectMgr>::Child {
            name: $name,
            count: None,
            walk: <$C as HasPorts>::walk,
            get: |o, _| {
                let e: &dyn std::any::Any = o.efx.as_deref()?;
                e.downcast_ref::<$C>().map(|c| as_node::<$C>(c))
            },
            get_mut: |o, _| {
                let e: &mut dyn std::any::Any = o.efx.as_deref_mut()?;
                e.downcast_mut::<$C>().map(|c| as_node_mut::<$C>(c))
            },
        }
    };
}

/// `Pvolume`/`Ppanning`: `seteffectparrt(idx, arg)` for an int argument.
macro_rules! common {
    ($idx:expr, $name:literal, $short:literal, $doc:literal) => {
        Entry::<EffectMgr>::Param {
            meta: port_meta!($name, Kind::I, short = $short, scale = "linear", min = 0, max = 127, doc = $doc),
            get: |o: &EffectMgr| Value::I(o.geteffectparrt($idx) as i32),
            set: |o: &mut EffectMgr, v, _| {
                if let Some(i) = int_arg(&v) {
                    o.seteffectparrt($idx, i as u8);
                }
            },
        }
    };
}

static EFFECT_MGR_PORTS: &[Entry<EffectMgr>] = &[
    Entry::Param {
        meta: port_meta!("preset", Kind::I, default = "0", doc = "Effect Preset Selector"),
        get: |o| Value::I(o.getpreset() as i32),
        set: |o, v, _| {
            if let Some(i) = int_arg(&v) {
                o.changepresetrt(i as u8, false);
            }
        },
    },
    // rRecurp(filterpars): always there (enabled only for the DynamicFilter
    // in the UI), and always the live parameters.
    Entry::Child {
        name: "filterpars",
        count: None,
        walk: <FilterParams as HasPorts>::walk,
        get: |o, _| Some(as_node::<FilterParams>(o.filterpars_ref())),
        get_mut: |o, _| Some(as_node_mut::<FilterParams>(o.filterpars_mut())),
    },
    common!(0, "Pvolume", "amt", "amount of effect"),
    common!(1, "Ppanning", "pan", "panning"),
    // parameter#128::i:T:F: an int is the value, T is 127, F is 0.
    Entry::Array {
        meta: port_meta!("parameter", Kind::I, scale = "linear", min = 0, max = 127, doc = "Parameter Accessor"),
        count: 128,
        get: |o, i| Value::I(o.geteffectparrt(i as i32) as i32),
        set: |o, i, v, _| {
            let val = match v {
                Value::T(b) => Some(if b { 127 } else { 0 }),
                v => int_arg(&v),
            };
            if let Some(val) = val {
                o.seteffectparrt(i as i32, val as u8);
            }
        },
    },
    // numerator/denominator: not limited to the range; a negative
    // numerator or a denominator below 1 is ignored. With both set, the
    // effect's speedfactor follows the ratio and Echo/Reverse get a delay,
    // Chorus/Phaser/Alienwah/DynFilter an LFO frequency from the tempo.
    Entry::Param {
        meta: port_meta!("numerator", Kind::I, short = "num", scale = "linear", min = 0, max = 99, default = "0",
            doc = "Numerator of ratio to bpm"),
        get: |o| Value::I(o.numerator),
        set: |o, v, ctx| {
            if let Some(i) = int_arg(&v) {
                with_time(ctx, |t| o.set_numerator(i, t));
            }
        },
    },
    Entry::Param {
        meta: port_meta!("denominator", Kind::I, short = "dem", scale = "linear", min = 1, max = 99, default = "4",
            doc = "Denominator of ratio to bpm"),
        get: |o| Value::I(o.denominator),
        set: |o, v, ctx| {
            if let Some(i) = int_arg(&v) {
                with_time(ctx, |t| o.set_denominator(i, t));
            }
        },
    },
    // rCOptionCb(nefx, changeeffectrt(var)): no range, so a number is not
    // limited; one that names no effect leaves the slot empty.
    Entry::Param {
        meta: port_meta!("efftype", Kind::I, default = "Disabled", options = EFFECT_TYPES, doc = "Get Effect Type"),
        get: |o| Value::I(o.nefx),
        set: |o, v, ctx| {
            let m = port_meta!("efftype", Kind::I, options = EFFECT_TYPES);
            if let Some(i) = option_arg(&m, &v) {
                with_time(ctx, |t| o.changeeffectrt(i, false, t));
            }
        },
    },
    subtype!(Alienwah, "Alienwah"),
    subtype!(Chorus, "Chorus"),
    subtype!(Distortion, "Distortion"),
    subtype!(DynamicFilter, "DynamicFilter"),
    subtype!(Echo, "Echo"),
    subtype!(EQ, "EQ"),
    subtype!(Phaser, "Phaser"),
    subtype!(Reverb, "Reverb"),
    subtype!(Sympathetic, "Sympathetic"),
    subtype!(Reverse, "Reverse"),
];

impl HasPorts for EffectMgr {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        EFFECT_MGR_PORTS
    }
}
