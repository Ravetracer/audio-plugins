//! `FilterParams::ports` (`Params/FilterParams.cpp`), with its two sub-tables
//! for the formant filter's vowels: `subports` (`Pformants#12/`, here the
//! table of [`Pvowels_t`]) and `subsubports` (`freq`, `amp`, `q`, here the
//! table of [`formants_t`]).
//!
//! The same table serves every filter: ADsynth's global and voice filters,
//! SUBsynth's and PADsynth's global filters and the effects' `filterpars`.
//!
//! Every write ends in the file's own `rChangeCb`: the object is marked
//! `changed` and stamped. The formant sub-tables have no callback of their
//! own; the `Pvowels#6/` port that dispatches into them runs the parent's
//! `rChangeCb` after every write, which [`Entry::ChildThen`] mirrors.
//! `vowel_seq#8` is hand-written in C++ and calls no callback at all.

use crate::globals::{FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS};
use crate::params::filter_params::{FilterParams, Pvowels_t, formants_t};
use crate::ports::{Ctx, Entry, HasPorts, Kind, Value, arg_as, as_node, as_node_mut, rlimit};

/// `rChangeCb`
fn changed(o: &mut FilterParams, ctx: &Ctx) {
    o.param_changed(ctx.time);
}

/// `rParamZyn` / `rParamI` (an `unsigned char` field) with this file's
/// change callback.
macro_rules! int {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I $(, $k = $v)*),
            get: |o: &FilterParams| Value::I(o.$field as i32),
            set: |o: &mut FilterParams, v, ctx| {
                let m = port_meta!(stringify!($field), Kind::I $(, $k = $v)*);
                o.$field = rlimit(&m, arg_as(&v));
                changed(o, ctx);
            },
        }
    };
}

/// `rParamZyn`: `int!` with its own 0..127.
macro_rules! zyn {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        int!($field, min = 0, max = 127 $(, $k = $v)*)
    };
}

/// `rParamF`
macro_rules! float {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::F $(, $k = $v)*),
            get: |o: &FilterParams| Value::F(o.$field),
            set: |o: &mut FilterParams, v, ctx| {
                let m = port_meta!(stringify!($field), Kind::F $(, $k = $v)*);
                o.$field = rlimit(&m, arg_as::<f32>(&v));
                changed(o, ctx);
            },
        }
    };
}

/// `rOptionCb`, writing `Ptype` (an 8 bit field) through the options of the
/// port it serves: `Ptype` itself and the `type-svf`, `type-moog` and
/// `type-comb` views of it. None of them has a range, so a number is stored
/// as it comes, cut to the field's 8 bits.
macro_rules! ptype {
    ($name:literal, $short:literal, $options:expr, $doc:literal $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I, short = $short, options = $options, doc = $doc $(, $k = $v)*),
            get: |o: &FilterParams| Value::I(o.Ptype as i32),
            set: |o: &mut FilterParams, v, ctx| {
                let i = match &v {
                    Value::S(s) => match $options.iter().find(|e| e.1 == s.as_str()) {
                        Some(e) => e.0,
                        None => return,
                    },
                    v => v.as_i(),
                };
                o.Ptype = i as u8;
                changed(o, ctx);
            },
        }
    };
}

const CATEGORIES: &[(i32, &str)] = &[(0, "analog"), (1, "formant"), (2, "st.var."), (3, "moog"), (4, "comb")];

const TYPES: &[(i32, &str)] = &[
    (0, "LP1"),
    (1, "HP1"),
    (2, "LP2"),
    (3, "HP2"),
    (4, "BP"),
    (5, "notch"),
    (6, "peak"),
    (7, "l.shelf"),
    (8, "h.shelf"),
];

const TYPES_SVF: &[(i32, &str)] = &[(0, "low"), (1, "high"), (2, "band"), (3, "notch")];

const TYPES_MOOG: &[(i32, &str)] = &[(0, "HP"), (1, "BP"), (2, "LP")];

const TYPES_COMB: &[(i32, &str)] =
    &[(0, "BWD"), (1, "FWD"), (2, "both"), (3, "BWDN"), (4, "FWDN"), (5, "bothN")];

static PORTS: &[Entry<FilterParams>] = &[
    // rOption: `Pcategory` is a 4 bit field in Zyn; a number is not limited
    // (no range), so it is cut to 4 bits.
    Entry::Param {
        meta: port_meta!("Pcategory", Kind::I, short = "class", default = "analog", options = CATEGORIES,
            doc = "Class of filter"),
        get: |o| Value::I(o.Pcategory as i32),
        set: |o, v, ctx| {
            let i = match &v {
                Value::S(s) => match CATEGORIES.iter().find(|e| e.1 == s.as_str()) {
                    Some(e) => e.0,
                    None => return,
                },
                v => v.as_i(),
            };
            o.Pcategory = (i as u32 & 0x0f) as u8;
            changed(o, ctx);
        },
    },
    ptype!("Ptype", "type", TYPES, "Filter Type", default = "LP2"),
    // rParamI on `unsigned Pstages:8`: the argument is limited as an
    // `unsigned int` (a negative one ends at the top), then stored.
    Entry::Param {
        meta: port_meta!("Pstages", Kind::I, short = "stages", scale = "linear", min = 0, max = 5, default = "0",
            doc = "Filter Stages"),
        get: |o| Value::I(o.Pstages as i32),
        set: |o, v, ctx| {
            let m = port_meta!("Pstages", Kind::I, min = 0, max = 5);
            o.Pstages = rlimit::<u32>(&m, arg_as(&v)) as u8;
            changed(o, ctx);
        },
    },
    float!(baseq, short = "q", unit = "none", scale = "logarithmic", min = 0.1, max = 1000,
        doc = "Quality Factor (resonance/bandwidth)"),
    float!(basefreq, short = "cutoff", unit = "Hz", scale = "logarithmic", min = 31.25, max = 32000,
        doc = "Base cutoff frequency"),
    float!(freqtracking, short = "f.track", unit = "%", scale = "linear", min = -100, max = 100, default = "0.0",
        doc = "Frequency Tracking amount"),
    float!(gain, short = "gain", unit = "dB", scale = "linear", min = -30, max = 30, default = "0.0",
        doc = "Output Gain"),
    int!(Pnumformants, short = "formants", scale = "linear", min = 1, max = 12, default = "3",
        doc = "Number of formants to be used"),
    zyn!(Pformantslowness, short = "slew", default = "64", doc = "Rate that formants change"),
    zyn!(Pvowelclearness, short = "clarity", default = "64",
        doc = "How much each vowel is smudged with the next in sequence. A high clarity will avoid smudging."),
    zyn!(Pcenterfreq, short = "cutoff", default = "64", doc = "Center Freq (formant)"),
    zyn!(Poctavesfreq, short = "octaves", default = "64", doc = "Number of octaves for formant"),
    zyn!(Phpf, short = "hpf", default = "0", doc = "Waveguide HighPass"),
    zyn!(Plpf, short = "lpf", default = "127", doc = "Waveguide LowPass"),
    int!(Psequencesize, short = "seq.size", scale = "linear", min = 0, max = FF_MAX_SEQUENCE, default = "3",
        doc = "Length of vowel sequence"),
    zyn!(Psequencestretch, short = "seq.str", default = "40", doc = "How modulators stretch the sequence"),
    // rToggle: the callback runs only when the value changes.
    Entry::Param {
        meta: port_meta!("Psequencereversed", Kind::T, short = "reverse", default = "false",
            doc = "If the modulator input is inverted"),
        get: |o| Value::T(o.Psequencereversed),
        set: |o, v, ctx| {
            let b = v.as_t();
            if o.Psequencereversed != b {
                o.Psequencereversed = b;
                changed(o, ctx);
            }
        },
    },
    // Hand-written: the argument is stored as it comes, without a limit and
    // without the change callback.
    Entry::Array {
        meta: port_meta!("vowel_seq", Kind::I, short = "vowel", default = "[0 1 2 3 4 5 0 1]",
            doc = "Vowel number of this sequence position"),
        count: FF_MAX_SEQUENCE,
        get: |o, i| Value::I(o.Psequence[i].nvowel as i32),
        set: |o, i, v, _| o.Psequence[i].nvowel = v.as_i() as u8,
    },
    ptype!("type-svf", "type", TYPES_SVF, "Filter Type"),
    ptype!("type-moog", "type", TYPES_MOOG, "Filter Type"),
    ptype!("type-comb", "type", TYPES_COMB, "Comb Filter Type"),
    // `Pvowels#6/`: dispatches into the vowel and runs `rChangeCb` after a
    // write.
    Entry::ChildThen {
        name: "Pvowels",
        count: Some(FF_MAX_VOWELS),
        walk: <Pvowels_t as HasPorts>::walk,
        get: |o, i| Some(as_node(&o.Pvowels[i])),
        get_mut: |o, i| Some(as_node_mut(&mut o.Pvowels[i])),
        after_set: |o, _, ctx| changed(o, ctx),
    },
];

impl HasPorts for FilterParams {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}

/// `subports`: the formants of one vowel.
static VOWEL_PORTS: &[Entry<Pvowels_t>] =
    &[p_child_n!(Pvowels_t, "Pformants", formants_t, FF_MAX_FORMANTS, |o, i| o.formants[i])];

impl HasPorts for Pvowels_t {
    fn ports() -> &'static [Entry<Self>] {
        VOWEL_PORTS
    }
}

/// `rParamZyn` of `subsubports`, defined before the file sets its
/// `rChangeCb`: limit and store, nothing else.
macro_rules! formant {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &formants_t| Value::I(o.$field as i32),
            set: |o: &mut formants_t, v, _| {
                let m = port_meta!(stringify!($field), Kind::I, min = 0, max = 127);
                o.$field = rlimit(&m, arg_as(&v));
            },
        }
    };
}

/// `subsubports`: one formant. Its `loc` port is internal.
static FORMANT_PORTS: &[Entry<formants_t>] = &[
    formant!(freq, short = "f.freq", default = "128", doc = "Formant frequency"),
    formant!(amp, short = "f.str", default = "127", doc = "Strength of formant"),
    formant!(q, short = "f.q", default = "64",
        doc = "The formant's quality factor, also known as resonance bandwidth or Q for short"),
];

impl HasPorts for formants_t {
    fn ports() -> &'static [Entry<Self>] {
        FORMANT_PORTS
    }
}
