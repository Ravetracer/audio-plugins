//! `PADnoteParameters::ports` (`Params/PADnoteParameters.cpp`).
//!
//! Zyn builds this table from two: `realtime_ports` (the envelopes, LFOs
//! and filter, volume, punch, frequency) are applied by the audio thread,
//! `non_realtime_ports` (the oscillator, the resonance, the harmonic
//! profile, the bandwidth and the quality) by MiddleWare, because they only
//! shape the wavetables, which are built off the audio thread. Both use the
//! same `rChangeCb` (a stamp for running notes).
//!
//! A write to a non-realtime port changes the field and nothing else: the
//! wavetables keep playing until they are generated again. MiddleWare
//! answers every such write with `needPrepare T` (Zyn-Fusion's "apply"
//! button lights up), and the tables are only rebuilt by an explicit
//! `prepare` (the button) or by loading. [`marks_samples_stale`] says which
//! paths do that, so the caller can regenerate off the audio thread.
//!
//! Left out because Zyn does not mark them as parameters: `sample#64`,
//! `paste`, `detunevalue:`, `bandwidthvalue:`, `nhr:`, `profile:`,
//! `harmonic_profile:`, `export2wav:`, `needPrepare:`.

use crate::params::envelope_params::EnvelopeParams;
use crate::params::filter_params::FilterParams;
use crate::params::lfo_params::LFOParams;
use crate::params::pad_note_parameters::PADnoteParameters;
use crate::ports::{Ctx, Entry, HasPorts, Kind, Value, arg_as, rlimit};
use crate::synth::oscil_gen::OscilGen;
use crate::synth::resonance::Resonance;

/// The file's `rChangeCb`.
fn changed(o: &mut PADnoteParameters, ctx: &Ctx) {
    o.param_changed(ctx.time);
}

/// `rParamZyn`: 0..127, limited, stamped. The field may be a path.
macro_rules! zyn {
    ($name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &PADnoteParameters| Value::I(o.$($f).+ as i32),
            set: |o: &mut PADnoteParameters, v, ctx| {
                let m = port_meta!($name, Kind::I, min = 0, max = 127 $(, $k = $v)*);
                o.$($f).+ = rlimit(&m, arg_as(&v));
                changed(o, ctx);
            },
        }
    };
}

/// `rParamI`: limited by its own `min`/`max` if it has them.
macro_rules! int {
    ($name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &PADnoteParameters| Value::I(o.$($f).+ as i32),
            set: |o: &mut PADnoteParameters, v, ctx| {
                let m = port_meta!($name, Kind::I $(, $k = $v)*);
                o.$($f).+ = rlimit(&m, arg_as(&v));
                changed(o, ctx);
            },
        }
    };
}

/// `rOption`: a name is not limited, a number is limited as an int.
macro_rules! opt {
    ($name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &PADnoteParameters| Value::I(o.$($f).+ as i32),
            set: |o: &mut PADnoteParameters, v, ctx| {
                let m = port_meta!($name, Kind::I $(, $k = $v)*);
                let i = match &v {
                    Value::S(s) => match m.option_value(s) {
                        Some(i) => i,
                        None => return,
                    },
                    v => rlimit(&m, v.as_i()),
                };
                o.$($f).+ = i as u8;
                changed(o, ctx);
            },
        }
    };
}

/// `rToggle`: stamped only when the value changes.
macro_rules! toggle {
    ($name:literal, $($f:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::T $(, $k = $v)*),
            get: |o: &PADnoteParameters| Value::T(o.$($f).+),
            set: |o: &mut PADnoteParameters, v, ctx| {
                let b = v.as_t();
                if o.$($f).+ != b {
                    o.$($f).+ = b;
                    changed(o, ctx);
                }
            },
        }
    };
}

const DETUNE_TYPES: &[(i32, &str)] = &[(0, "L35cents"), (1, "L10cents"), (2, "E100cents"), (3, "E1200cents")];

const MODES: &[(i32, &str)] = &[(0, "bandwidth"), (1, "discrete"), (2, "continious")];

const BASE_TYPES: &[(i32, &str)] = &[(0, "Gaussian"), (1, "Rectangular"), (2, "Double Exponential")];

const AMP_MODES: &[(i32, &str)] = &[(0, "Sum"), (1, "Mult"), (2, "Div1"), (3, "Div2")];

const AMP_TYPES: &[(i32, &str)] = &[(0, "Off"), (1, "Gauss"), (2, "Sine"), (3, "Flat")];

const ONEHALF: &[(i32, &str)] = &[(0, "Full"), (1, "Upper Half"), (2, "Lower Half")];

const BW_SCALES: &[(i32, &str)] = &[
    (0, "Normal"),
    (1, "EqualHz"),
    (2, "Quarter"),
    (3, "Half"),
    (4, "75%"),
    (5, "150%"),
    (6, "Double"),
    (7, "Inv. Half"),
];

const HRPOS_TYPES: &[(i32, &str)] = &[
    (0, "Harmonic"),
    (1, "ShiftU"),
    (2, "ShiftL"),
    (3, "PowerU"),
    (4, "PowerL"),
    (5, "Sine"),
    (6, "Power"),
    (7, "Shift"),
];

const SAMPLE_SIZES: &[(i32, &str)] = &[
    (0, "16k (Tiny)"),
    (1, "32k"),
    (2, "64k (Small)"),
    (3, "128k"),
    (4, "256k (Normal)"),
    (5, "512k"),
    (6, "1M (Big)"),
];

const BASE_NOTES: &[(i32, &str)] = &[
    (0, "C-2"),
    (1, "G-2"),
    (2, "C-3"),
    (3, "G-3"),
    (4, "C-4"),
    (5, "G-4"),
    (6, "C-5"),
    (7, "G-5"),
    (8, "C-6"),
    (9, "G-6"),
];

const SMP_OCT: &[(i32, &str)] = &[(0, "0.5"), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "6"), (6, "12")];

/// The names of `non_realtime_ports` that are parameters, plus the two
/// children. MiddleWare marks the wavetables stale on a write to any of
/// these (and to anything below the children).
const NON_REALTIME: &[&str] = &[
    "Pmode",
    "Php.base.type",
    "Php.base.par1",
    "Php.freqmult",
    "Php.modulator.par1",
    "Php.modulator.freq",
    "Php.width",
    "Php.amp.mode",
    "Php.amp.type",
    "Php.amp.par1",
    "Php.amp.par2",
    "Php.autoscale",
    "Php.onehalf",
    "Pbwscale",
    "Phrpos.type",
    "Phrpos.par1",
    "Phrpos.par2",
    "Phrpos.par3",
    "Pquality.samplesize",
    "Pquality.basenote",
    "Pquality.smpoct",
    "Pquality.oct",
    "Pbandwidth",
];

/// Whether a write to `path` (relative to a `padpars/`, no leading `/`)
/// leaves the wavetables out of date: what MiddleWare's `handlePad`
/// answers with `needPrepare T`. That is every write that lands in
/// `non_realtime_ports`, which holds the profile, bandwidth and quality
/// ports and the `oscilgen/` and `resonance/` subtrees; `oscilgen/prepare`
/// is the one exception. Zyn does not compare old and new values: an
/// unchanged write marks the tables stale too. The tables are rebuilt only
/// by `padpars/prepare` (Zyn-Fusion's apply button) or a load, never
/// automatically.
pub fn marks_samples_stale(path: &str) -> bool {
    let path = path.trim_start_matches('/');
    if path == "oscilgen/prepare" {
        return false;
    }
    if path.starts_with("oscilgen/") || path.starts_with("resonance/") {
        return true;
    }
    NON_REALTIME.contains(&path)
}

static PORTS: &[Entry<PADnoteParameters>] = &[
    // realtime_ports
    p_child!(PADnoteParameters, "FreqLfo", LFOParams, |o| o.FreqLfo),
    p_child!(PADnoteParameters, "AmpLfo", LFOParams, |o| o.AmpLfo),
    p_child!(PADnoteParameters, "FilterLfo", LFOParams, |o| o.FilterLfo),
    p_child!(PADnoteParameters, "FreqEnvelope", EnvelopeParams, |o| o.FreqEnvelope),
    p_child!(PADnoteParameters, "AmpEnvelope", EnvelopeParams, |o| o.AmpEnvelope),
    p_child!(PADnoteParameters, "FilterEnvelope", EnvelopeParams, |o| o.FilterEnvelope),
    p_child!(PADnoteParameters, "GlobalFilter", FilterParams, |o| o.GlobalFilter),
    toggle!("PStereo", PStereo, short = "stereo", default = "true", doc = "Stereo/Mono Mode"),
    zyn!("PPanning", PPanning, short = "panning", default = "64", doc = "Left Right Panning"),
    zyn!("PVolume", PVolume, short = "vol", default = "90", doc = "Synth Volume"),
    zyn!("PAmpVelocityScaleFunction", PAmpVelocityScaleFunction, short = "sense", default = "64",
        doc = "Amplitude Velocity Sensing function"),
    zyn!("Fadein_adjustment", Fadein_adjustment, short = "a.pop.", default = "20",
        doc = "Adjustment for anti-pop strategy."),
    zyn!("PPunchStrength", PPunchStrength, short = "strength", default = "0", doc = "Punch Strength"),
    zyn!("PPunchTime", PPunchTime, short = "time", default = "60", doc = "Length of punch"),
    zyn!("PPunchStretch", PPunchStretch, short = "stretch", default = "64",
        doc = "How Punch changes with note frequency"),
    zyn!("PPunchVelocitySensing", PPunchVelocitySensing, short = "sense", default = "72",
        doc = "Punch Velocity control"),
    zyn!("PFilterVelocityScale", PFilterVelocityScale, short = "scale", default = "0",
        doc = "Filter Velocity Magnitude"),
    zyn!("PFilterVelocityScaleFunction", PFilterVelocityScaleFunction, short = "sense", default = "64",
        doc = "Filter Velocity Function Shape"),
    toggle!("Pfixedfreq", Pfixedfreq, short = "fixed", default = "false",
        doc = "Base frequency fixed frequency enable"),
    zyn!("PfixedfreqET", PfixedfreqET, short = "f.ET", default = "0",
        doc = "Equal temeperate control for fixed frequency operation"),
    zyn!("PBendAdjust", PBendAdjust, default = "88", doc = "Pitch bend adjustment"),
    zyn!("POffsetHz", POffsetHz, short = "offset", default = "64", doc = "Voice constant offset"),
    int!("PDetune", PDetune, short = "fine", scale = "linear", min = 0, max = 16383, default = "8192",
        doc = "Fine Detune"),
    int!("PCoarseDetune", PCoarseDetune, short = "coarse", default = "0", doc = "Coarse Detune"),
    opt!("PDetuneType", PDetuneType, short = "type", default = "L10cents", options = DETUNE_TYPES,
        doc = "Magnitude of Detune"),
    // Hand-written in Zyn: no range limit and no rChangeCb (no stamp).
    Entry::Param {
        meta: port_meta!("octave", Kind::I, short = "octave", scale = "linear", min = -8, max = 7,
            doc = "Octave note offset"),
        get: |o| Value::I(o.get_octave()),
        set: |o, v, _| o.set_octave(v.as_i()),
    },
    Entry::Param {
        meta: port_meta!("coarsedetune", Kind::I, short = "coarse", scale = "linear", min = -64, max = 63,
            doc = "Coarse note detune"),
        get: |o| Value::I(o.get_coarsedetune()),
        set: |o, v, _| o.set_coarsedetune(v.as_i()),
    },
    // non_realtime_ports: the wavetables go stale (see the module doc).
    p_child!(PADnoteParameters, "oscilgen", OscilGen, |o| o.oscilgen),
    p_child!(PADnoteParameters, "resonance", Resonance, |o| o.resonance),
    opt!("Pmode", Pmode, short = "distribution", min = 0, max = 2, default = "bandwidth", options = MODES,
        doc = "Harmonic Distribution Model"),
    opt!("Php.base.type", Php.base.r#type, short = "shape", default = "Gaussian", options = BASE_TYPES,
        doc = "Harmonic profile shape"),
    zyn!("Php.base.par1", Php.base.par1, short = "warp", default = "80",
        doc = "Harmonic shape distribution parameter"),
    zyn!("Php.freqmult", Php.freqmult, short = "clone", default = "0", doc = "Frequency multiplier on distribution"),
    zyn!("Php.modulator.par1", Php.modulator.par1, short = "p1", default = "0",
        doc = "Distribution modulator parameter"),
    zyn!("Php.modulator.freq", Php.modulator.freq, short = "freq", default = "30",
        doc = "Frequency of modulator parameter"),
    zyn!("Php.width", Php.width, short = "bandwidth", default = "127", doc = "Width of base harmonic"),
    opt!("Php.amp.mode", Php.amp.mode, short = "mode", default = "Sum", options = AMP_MODES,
        doc = "Amplitude harmonic multiplier type"),
    opt!("Php.amp.type", Php.amp.r#type, short = "mult", default = "Off", options = AMP_TYPES,
        doc = "Type of amplitude multiplier"),
    zyn!("Php.amp.par1", Php.amp.par1, short = "p1", default = "80", doc = "Amplitude multiplier parameter"),
    zyn!("Php.amp.par2", Php.amp.par2, short = "p2", default = "64", doc = "Amplitude multiplier parameter"),
    toggle!("Php.autoscale", Php.autoscale, short = "auto", default = "true", doc = "Autoscaling Harmonics"),
    opt!("Php.onehalf", Php.onehalf, short = "side", default = "Full", options = ONEHALF,
        doc = "Harmonic cutoff model"),
    opt!("Pbwscale", Pbwscale, short = "bw scale", default = "Normal", options = BW_SCALES,
        doc = "Bandwidth scaling"),
    opt!("Phrpos.type", Phrpos.r#type, default = "Harmonic", options = HRPOS_TYPES,
        doc = "Harmonic Overtone shifting mode"),
    int!("Phrpos.par1", Phrpos.par1, short = "p1", scale = "linear", min = 0, max = 255, default = "0",
        doc = "Harmonic position parameter"),
    int!("Phrpos.par2", Phrpos.par2, short = "p2", scale = "linear", min = 0, max = 255, default = "0",
        doc = "Harmonic position parameter"),
    int!("Phrpos.par3", Phrpos.par3, short = "force h.", scale = "linear", min = 0, max = 255, default = "0",
        doc = "Harmonic position parameter"),
    opt!("Pquality.samplesize", Pquality.samplesize, short = "quality", default = "\"128k\"S",
        options = SAMPLE_SIZES, doc = "Size of each wavetable element"),
    opt!("Pquality.basenote", Pquality.basenote, short = "basenote", default = "\"C-4\"S", options = BASE_NOTES,
        doc = "Base note for wavetable"),
    opt!("Pquality.smpoct", Pquality.smpoct, short = "smp/oct", default = "2", options = SMP_OCT,
        doc = "Samples per octave"),
    int!("Pquality.oct", Pquality.oct, short = "octaves", scale = "linear", min = 0, max = 7, default = "3",
        doc = "Number of octaves to sample (above the first sample"),
    // Hand-written: `setPbandwidth`, unlimited (the int is stored as
    // unsigned), no stamp.
    Entry::Param {
        meta: port_meta!("Pbandwidth", Kind::I, short = "bandwidth", scale = "linear", min = 0, max = 1000,
            default = "500", doc = "Bandwidth Of Harmonics"),
        get: |o| Value::I(o.Pbandwidth as i32),
        set: |o, v, _| {
            o.setPbandwidth(v.as_i());
        },
    },
];

impl HasPorts for PADnoteParameters {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
