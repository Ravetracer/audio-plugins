//! `SUBnoteParameters::ports` (`Params/SUBnoteParameters.cpp`).
//!
//! The file's `rChangeCb` stamps the edit for running notes; the four
//! `POvertoneSpread.*` ports have their own, which recomputes the overtone
//! positions (`updateFrequencyMultipliers`) before stamping. The
//! hand-written ports (`PAmpVelocityScaleFunction`, `octave`,
//! `coarsedetune`) are reproduced as they are written, including where
//! they do not stamp.
//!
//! Left out because Zyn does not mark them as parameters: `PVolume` (the
//! old 0..127 view of `Volume`, no `rProp(parameter)`), and the actions
//! `detunevalue:` and `response:`. `clear:` is kept as an internal port
//! for the editor.

use crate::globals::MAX_SUB_HARMONICS;
use crate::params::envelope_params::EnvelopeParams;
use crate::params::filter_params::FilterParams;
use crate::params::sub_note_parameters::SUBnoteParameters;
use crate::ports::{Ctx, Entry, HasPorts, Kind, Value, arg_as, rlimit};

/// The file's `rChangeCb`.
fn changed(o: &mut SUBnoteParameters, ctx: &Ctx) {
    o.param_changed(ctx.time);
}

/// `rChangeCb` of the `POvertoneSpread.*` ports.
fn spread_changed(o: &mut SUBnoteParameters, ctx: &Ctx) {
    o.overtone_spread_changed(ctx.time);
}

/// `rParamZyn`: 0..127, limited, then `$cb`. The field may be a path.
macro_rules! zyn {
    ($cb:ident, $name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &SUBnoteParameters| Value::I(o.$($f).+ as i32),
            set: |o: &mut SUBnoteParameters, v, ctx| {
                let m = port_meta!($name, Kind::I, min = 0, max = 127 $(, $k = $v)*);
                o.$($f).+ = rlimit(&m, arg_as(&v));
                $cb(o, ctx);
            },
        }
    };
}

/// `rParamI`: limited by its own `min`/`max` if it has them.
macro_rules! int {
    ($cb:ident, $name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &SUBnoteParameters| Value::I(o.$($f).+ as i32),
            set: |o: &mut SUBnoteParameters, v, ctx| {
                let m = port_meta!($name, Kind::I $(, $k = $v)*);
                o.$($f).+ = rlimit(&m, arg_as(&v));
                $cb(o, ctx);
            },
        }
    };
}

/// `rOption`: a name is not limited, a number is limited as an int; the
/// callback runs either way.
macro_rules! opt {
    ($cb:ident, $name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &SUBnoteParameters| Value::I(o.$($f).+ as i32),
            set: |o: &mut SUBnoteParameters, v, ctx| {
                let m = port_meta!($name, Kind::I $(, $k = $v)*);
                let i = match &v {
                    Value::S(s) => match m.option_value(s) {
                        Some(i) => i,
                        None => return,
                    },
                    v => rlimit(&m, v.as_i()),
                };
                o.$($f).+ = i as u8;
                $cb(o, ctx);
            },
        }
    };
}

/// `rToggle`: the callback runs only when the value changes.
macro_rules! toggle {
    ($cb:ident, $name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::T $(, $k = $v)*),
            get: |o: &SUBnoteParameters| Value::T(o.$($f).+),
            set: |o: &mut SUBnoteParameters, v, ctx| {
                let b = v.as_t();
                if o.$($f).+ != b {
                    o.$($f).+ = b;
                    $cb(o, ctx);
                }
            },
        }
    };
}

/// `rArray` (`rArrayI`): a `char` argument, no range, then the callback.
macro_rules! array {
    ($name:literal, $field:ident, $default:literal, $doc:literal) => {
        Entry::Array {
            meta: port_meta!($name, Kind::I, default = $default, doc = $doc),
            count: MAX_SUB_HARMONICS,
            get: |o: &SUBnoteParameters, i| Value::I(o.$field[i] as i32),
            set: |o: &mut SUBnoteParameters, i, v, ctx| {
                o.$field[i] = (v.as_i() as i8) as u8;
                changed(o, ctx);
            },
        }
    };
}

const DETUNE_TYPES: &[(i32, &str)] = &[(0, "L35 cents"), (1, "L10 cents"), (2, "E100 cents"), (3, "E1200 cents")];

const SPREAD_TYPES: &[(i32, &str)] = &[
    (0, "Harmonic"),
    (1, "ShiftU"),
    (2, "ShiftL"),
    (3, "PowerU"),
    (4, "PowerL"),
    (5, "Sine"),
    (6, "Power"),
    (7, "Shift"),
];

const MAG_TYPES: &[(i32, &str)] = &[(0, "linear"), (1, "-40dB"), (2, "-60dB"), (3, "-80dB"), (4, "-100dB")];

const START_TYPES: &[(i32, &str)] = &[(0, "zero"), (1, "random"), (2, "ones")];

/// The `octave` port's getter: the upper bits of `PCoarseDetune`, signed.
fn get_octave(o: &SUBnoteParameters) -> i32 {
    let mut k = o.PCoarseDetune as i32 / 1024;
    if k >= 8 {
        k -= 16;
    }
    k
}

/// The `coarsedetune` port's getter: the lower ten bits, signed.
fn get_coarse(o: &SUBnoteParameters) -> i32 {
    let mut k = o.PCoarseDetune as i32 % 1024;
    if k >= 512 {
        k -= 1024;
    }
    k
}

static PORTS: &[Entry<SUBnoteParameters>] = &[
    toggle!(changed, "Pstereo", Pstereo, short = "stereo", default = "true", doc = "Stereo Enable"),
    Entry::Param {
        meta: port_meta!("Volume", Kind::F, short = "volume", unit = "dB", scale = "linear", min = -60.0,
            max = 20.0, default = "0.", doc = "Volume"),
        get: |o| Value::F(o.Volume),
        set: |o, v, ctx| {
            let m = port_meta!("Volume", Kind::F, min = -60.0, max = 20.0);
            o.Volume = rlimit(&m, arg_as::<f32>(&v));
            changed(o, ctx);
        },
    },
    zyn!(changed, "PPanning", PPanning, short = "panning", default = "64", doc = "Left Right Panning"),
    Entry::Param {
        meta: port_meta!("AmpVelocityScaleFunction", Kind::F, short = "sense", scale = "linear", min = 0.0,
            max = 100.0, default = "70.86", doc = "Amplitude Velocity Sensing function"),
        get: |o| Value::F(o.AmpVelocityScaleFunction),
        set: |o, v, ctx| {
            let m = port_meta!("AmpVelocityScaleFunction", Kind::F, min = 0.0, max = 100.0);
            o.AmpVelocityScaleFunction = rlimit(&m, arg_as::<f32>(&v));
            changed(o, ctx);
        },
    },
    // The old 0..127 view of AmpVelocityScaleFunction. The argument is
    // narrowed to a `char` and limited to 0..127 (`limit<char>`), so a
    // negative or wrapped value becomes 0. The reference multiplies by the
    // folded constant 100/127 and reads back through `roundf(x * 1.27)`.
    // Zyn only acts on an `i` argument; here any non-string value is taken
    // as an integer.
    Entry::Param {
        meta: port_meta!("PAmpVelocityScaleFunction", Kind::I, short = "sense", scale = "linear", min = 0,
            max = 127, default = "90", doc = "Amplitude Velocity Sensing function"),
        get: |o| Value::I((o.AmpVelocityScaleFunction * (127.0f32 / 100.0)).round() as i32),
        set: |o, v, ctx| {
            if matches!(v, Value::S(_)) {
                return;
            }
            let value = (v.as_i() as i8).max(0) as u8;
            o.AmpVelocityScaleFunction = value as f32 * (100.0f32 / 127.0);
            changed(o, ctx);
        },
    },
    int!(changed, "PDetune", PDetune, short = "detune", scale = "linear", min = 0, max = 16383, default = "8192",
        doc = "Detune in detune type units"),
    int!(changed, "PCoarseDetune", PCoarseDetune, short = "cdetune", default = "0", doc = "Coarse Detune"),
    opt!(changed, "PDetuneType", PDetuneType, short = "det. scl.", default = "\"L10 cents\"S",
        options = DETUNE_TYPES, doc = "Detune Scale"),
    toggle!(changed, "PFreqEnvelopeEnabled", PFreqEnvelopeEnabled, short = "enable", default = "false",
        doc = "Enable for Frequency Envelope"),
    toggle!(changed, "PBandWidthEnvelopeEnabled", PBandWidthEnvelopeEnabled, short = "enable", default = "false",
        doc = "Enable for Bandwidth Envelope"),
    toggle!(changed, "PGlobalFilterEnabled", PGlobalFilterEnabled, short = "enable", default = "false",
        doc = "Enable for Global Filter"),
    zyn!(changed, "PGlobalFilterVelocityScale", PGlobalFilterVelocityScale, short = "scale", default = "0",
        doc = "Filter Velocity Magnitude"),
    zyn!(changed, "PGlobalFilterVelocityScaleFunction", PGlobalFilterVelocityScaleFunction, short = "sense",
        default = "64", doc = "Filter Velocity Function Shape"),
    toggle!(changed, "Pfixedfreq", Pfixedfreq, short = "fixed freq", default = "false",
        doc = "Base frequency fixed frequency enable"),
    zyn!(changed, "PfixedfreqET", PfixedfreqET, short = "fixed ET", default = "0",
        doc = "Equal temeperate control for fixed frequency operation"),
    zyn!(changed, "PBendAdjust", PBendAdjust, short = "bend", default = "88", doc = "Pitch bend adjustment"),
    zyn!(changed, "POffsetHz", POffsetHz, short = "+ Hz", default = "64", doc = "Voice constant offset"),
    opt!(spread_changed, "POvertoneSpread.type", POvertoneSpread.r#type, short = "spread type", min = 0, max = 7,
        default = "Harmonic", options = SPREAD_TYPES, doc = "Spread of harmonic frequencies"),
    int!(spread_changed, "POvertoneSpread.par1", POvertoneSpread.par1, short = "p1", min = 0, max = 255,
        default = "0", doc = "Overtone Parameter"),
    int!(spread_changed, "POvertoneSpread.par2", POvertoneSpread.par2, short = "p2", min = 0, max = 255,
        default = "0", doc = "Overtone Parameter"),
    int!(spread_changed, "POvertoneSpread.par3", POvertoneSpread.par3, short = "forceH", min = 0, max = 255,
        default = "0", doc = "Force Overtones To Harmonics"),
    int!(changed, "Pnumstages", Pnumstages, short = "stages", min = 1, max = 5, default = "2",
        doc = "Number of filter stages"),
    zyn!(changed, "Pbandwidth", Pbandwidth, short = "bandwidth", default = "40", doc = "Bandwidth of filters"),
    opt!(changed, "Phmagtype", Phmagtype, short = "mag. type", default = "linear", options = MAG_TYPES,
        doc = "Magnitude scale"),
    array!("Phmag", Phmag, "[127 0 0 ...]", "Harmonic magnitudes"),
    array!("Phrelbw", Phrelbw, "[64 ...]", "Relative bandwidth"),
    // `clear:`: the editor's button. Not a parameter, so internal; Zyn's
    // port does not stamp either.
    Entry::Param {
        meta: port_meta!("clear", Kind::I, internal = true,
            doc = "Reset all harmonics to equal bandwidth/zero amplitude"),
        get: |_| Value::I(0),
        set: |o, _, _| {
            o.Phmag = [0; MAX_SUB_HARMONICS];
            o.Phrelbw = [64; MAX_SUB_HARMONICS];
            o.Phmag[0] = 127;
        },
    },
    zyn!(changed, "Pbwscale", Pbwscale, short = "stretch", default = "64", doc = "Bandwidth scaling with frequency"),
    p_child!(SUBnoteParameters, "AmpEnvelope", EnvelopeParams, |o| o.AmpEnvelope),
    p_child!(SUBnoteParameters, "FreqEnvelope", EnvelopeParams, |o| o.FreqEnvelope),
    p_child!(SUBnoteParameters, "BandWidthEnvelope", EnvelopeParams, |o| o.BandWidthEnvelope),
    p_child!(SUBnoteParameters, "GlobalFilterEnvelope", EnvelopeParams, |o| o.GlobalFilterEnvelope),
    p_child!(SUBnoteParameters, "GlobalFilter", FilterParams, |o| o.GlobalFilter),
    opt!(changed, "Pstart", Pstart, short = "initial", default = "random", options = START_TYPES,
        doc = "How harmonics are initialized"),
    // Hand-written in Zyn: no range limit and no rChangeCb (no stamp).
    Entry::Param {
        meta: port_meta!("octave", Kind::I, short = "octave", scale = "linear", min = -8, max = 7,
            doc = "Note octave shift"),
        get: |o| Value::I(get_octave(o)),
        set: |o, v, _| {
            let mut k = v.as_i();
            if k < 0 {
                k += 16;
            }
            o.PCoarseDetune = (k * 1024 + o.PCoarseDetune as i32 % 1024) as u16;
        },
    },
    Entry::Param {
        meta: port_meta!("coarsedetune", Kind::I, short = "coarse", scale = "linear", min = -64, max = 63,
            doc = "Note coarse detune"),
        get: |o| Value::I(get_coarse(o)),
        set: |o, v, _| {
            let mut k = v.as_i();
            if k < 0 {
                k += 1024;
            }
            o.PCoarseDetune = (k + (o.PCoarseDetune as i32 / 1024) * 1024) as u16;
        },
    },
];

impl HasPorts for SUBnoteParameters {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
