//! `OscilGen::ports` (`Synth/OscilGen.cpp`): the merge of
//! `OscilGen::realtime_ports` and `OscilGen::non_realtime_ports`, the table
//! behind a voice's `OscilSmp/` and `FMSmp/` and PADsynth's `oscilgen/`.
//!
//! No port here has a change callback (OscilGen.cpp keeps rtosc's empty
//! `rChangeCb`) and `OscilGen` has no timestamp. The non-realtime ports run
//! in Zyn's MiddleWare on the very object the audio thread uses, and only
//! assign: a running ADnote picks the change up at its next `get()`, whose
//! `needPrepare()` sees the base function, its modulation, the magnitude
//! type, waveshaping, filter, spectrum adjust, modulation and harmonic shift
//! changed and re-prepares. Our `OscilGen::get` does the same, so these
//! ports only assign as well.
//!
//! `needPrepare()` cannot see the harmonics themselves, so the
//! `magnitude#128` and `phase#128` ports prepare at once (MiddleWare
//! prepares into a new buffer and hands it to the audio side with
//! `prepare:b`; [`OscilGen::port_magnitude`]/[`OscilGen::port_phase`] do
//! it in place, with the same result in the generator's buffers).
//!
//! The actions `convert2sine` and `use-as-base` are here as internal
//! ports (out of the schema, as Zyn's schema leaves them out), with the
//! editor's `clear`. Left out: `prepare`, the read-only `waveform`,
//! `spectrum`, `base-spectrum`, `base-waveform` (the editor computes them
//! on a copy of the generator), and the blob port `basefuncFFTfreqs`
//! ([`OscilGen::port_basefunc_fft_freqs`]).
//! PADsynth's "needPrepare" reply after an `oscilgen/` write is
//! `PADnoteParameters`' business, not this table's.

use crate::globals::MAX_AD_HARMONICS;
use crate::ports::{Entry, HasPorts, Kind, Value, arg_as, rlimit};
use crate::synth::oscil_gen::OscilGen;

/// `rParamZyn`/`rParamI` without a change callback.
macro_rules! int {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I $(, $k = $v)*),
            get: |o: &OscilGen| Value::I(o.$field as i32),
            set: |o: &mut OscilGen, v, _| {
                let m = port_meta!(stringify!($field), Kind::I $(, $k = $v)*);
                o.$field = rlimit(&m, arg_as(&v));
            },
        }
    };
}

/// `rParamZyn`: 0..127 first.
macro_rules! zyn {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        int!($field, min = 0, max = 127 $(, $k = $v)*)
    };
}

/// `rOption`: by name unlimited, by number limited as an int (these have
/// no range, so a number is only cast).
macro_rules! option {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I $(, $k = $v)*),
            get: |o: &OscilGen| Value::I(o.$field as i32),
            set: |o: &mut OscilGen, v, _| {
                let m = port_meta!(stringify!($field), Kind::I $(, $k = $v)*);
                let i = match &v {
                    Value::S(s) => match m.option_value(s) {
                        Some(i) => i,
                        None => return,
                    },
                    v => rlimit(&m, v.as_i()),
                };
                o.$field = i as u8;
            },
        }
    };
}

/// `rToggle`
macro_rules! toggle {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::T $(, $k = $v)*),
            get: |o: &OscilGen| Value::T(o.$field),
            set: |o: &mut OscilGen, v, _| o.$field = v.as_t(),
        }
    };
}

const RAND_TYPES: &[(i32, &str)] = &[(0, "None"), (1, "Pow"), (2, "Sin")];
const ADAPTIVE: &[(i32, &str)] = &[
    (0, "OFF"),
    (1, "ON"),
    (2, "Square"),
    (3, "2xSub"),
    (4, "2xAdd"),
    (5, "3xSub"),
    (6, "3xAdd"),
    (7, "4xSub"),
    (8, "4xAdd"),
];
const MAG_TYPES: &[(i32, &str)] =
    &[(0, "linear"), (1, "dB scale (-40)"), (2, "dB scale (-60)"), (3, "dB scale (-80)"), (4, "dB scale (-100)")];
const BASE_FUNCS: &[(i32, &str)] = &[
    (0, "sine"),
    (1, "triangle"),
    (2, "pulse"),
    (3, "saw"),
    (4, "power"),
    (5, "gauss"),
    (6, "diode"),
    (7, "abssine"),
    (8, "pulsesine"),
    (9, "stretchsine"),
    (10, "chirp"),
    (11, "absstretchsine"),
    (12, "chebyshev"),
    (13, "sqr"),
    (14, "spike"),
    (15, "circle"),
    (16, "powersinus"),
    (127, "use-as-base waveform"),
];
const BASE_MODS: &[(i32, &str)] = &[(0, "None"), (1, "Rev"), (2, "Sine"), (3, "Power"), (4, "Chop")];
const WAVESHAPES: &[(i32, &str)] = &[
    (0, "Undistorted"),
    (1, "Arctangent"),
    (2, "Asymmetric"),
    (3, "Pow"),
    (4, "Sine"),
    (5, "Quantisize"),
    (6, "Zigzag"),
    (7, "Limiter"),
    (8, "Upper Limiter"),
    (9, "Lower Limiter"),
    (10, "Inverse Limiter"),
    (11, "Clip"),
    (12, "Asym2"),
    (13, "Pow2"),
    (14, "sigmoid"),
    (15, "Tanh"),
    (16, "Cubic"),
    (17, "Square"),
];
const FILTERS: &[(i32, &str)] = &[
    (0, "No Filter"),
    (1, "lp"),
    (2, "hp1"),
    (3, "hp1b"),
    (4, "bp1"),
    (5, "bs1"),
    (6, "lp2"),
    (7, "hp2"),
    (8, "bp2"),
    (9, "bs2"),
    (10, "cos"),
    (11, "sin"),
    (12, "low_shelf"),
    (13, "s"),
    (14, "lpsk"),
];
const SA_TYPES: &[(i32, &str)] = &[(0, "None"), (1, "Pow"), (2, "ThrsD"), (3, "ThrsU")];
const MODS: &[(i32, &str)] = &[(0, "None"), (1, "Rev"), (2, "Sine"), (3, "Power")];

static PORTS: &[Entry<OscilGen>] = &[
    // ---- realtime_ports
    // rParamZyn's 0..127 comes before the rLinear(-64,63); the default
    // depends on ADvsPAD (127 for PADsynth, 64 otherwise) and is not
    // written to the schema.
    zyn!(Prand, scale = "linear", short = "phase rnd",
        doc = "Oscillator Phase Randomness: smaller than 0 is \"group\", larger than 0 is for each harmonic"),
    zyn!(Pamprandpower, short = "variance", default = "64", doc = "Variance of harmonic randomness"),
    option!(Pamprandtype, short = "distribution", options = RAND_TYPES, default = "None",
        doc = "Harmonic random distribution to select from"),
    option!(Padaptiveharmonics, short = "adapt", options = ADAPTIVE, default = "OFF", doc = "Adaptive Harmonics Mode"),
    int!(Padaptiveharmonicsbasefreq, short = "c. freq", scale = "linear", min = 0, max = 255, default = "128",
        doc = "Base frequency of adaptive harmonic (30..3000Hz)"),
    int!(Padaptiveharmonicspower, short = "amount", scale = "linear", min = 0, max = 200, default = "100",
        doc = "Adaptive Harmonic Strength"),
    int!(Padaptiveharmonicspar, short = "power", scale = "linear", min = 0, max = 100, default = "50",
        doc = "Adaptive Harmonics Postprocessing Power"),
    // ---- non_realtime_ports
    option!(Phmagtype, short = "scale", options = MAG_TYPES, default = "linear",
        doc = "Type of magnitude for harmonics"),
    option!(Pcurrentbasefunc, short = "base", options = BASE_FUNCS, default = "sine",
        doc = "Base Waveform for harmonics"),
    zyn!(Pbasefuncpar, short = "shape", default = "64",
        doc = "Morph between possible base function shapes (e.g. rising sawtooth vs a falling sawtooth)"),
    option!(Pbasefuncmodulation, short = "mod", options = BASE_MODS, default = "None",
        doc = "Modulation applied to Base function spectra"),
    zyn!(Pbasefuncmodulationpar1, short = "p1", default = "64", doc = "Base function modulation parameter"),
    zyn!(Pbasefuncmodulationpar2, short = "p2", default = "64", doc = "Base function modulation parameter"),
    zyn!(Pbasefuncmodulationpar3, short = "p3", default = "32", doc = "Base function modulation parameter"),
    zyn!(Pwaveshaping, short = "amount", default = "64", doc = "Degree Of Waveshaping"),
    option!(Pwaveshapingfunction, short = "distort", default = "Undistorted", options = WAVESHAPES,
        doc = "Shape of distortion to be applied"),
    // rDefaultId: the default is the quoted name, as Zyn writes it.
    option!(Pfiltertype, short = "filter", options = FILTERS, default = "\"No Filter\"S", doc = "Harmonic Filter"),
    zyn!(Pfilterpar1, short = "p1", default = "64", doc = "Filter parameter"),
    zyn!(Pfilterpar2, short = "p2", default = "64", doc = "Filter parameter"),
    toggle!(Pfilterbeforews, short = "pre/post", default = "false",
        doc = "Filter before waveshaping spectra;When enabled oscilfilter(freqs); then waveshape(freqs);, otherwise waveshape(freqs); then oscilfilter(freqs);"),
    option!(Psatype, short = "spec. adj.", options = SA_TYPES, default = "None", doc = "Spectral Adjustment Type"),
    zyn!(Psapar, short = "p1", default = "64", doc = "Spectral Adjustment Parameter"),
    int!(Pharmonicshift, scale = "linear", min = -64, max = 64, short = "shift", default = "0",
        doc = "Amount of shift on harmonics"),
    toggle!(Pharmonicshiftfirst, short = "pre/post", default = "false",
        doc = "If harmonics are shifted before waveshaping/filtering"),
    option!(Pmodulation, short = "FM", options = MODS, default = "None",
        doc = "Frequency Modulation To Combined Spectra"),
    zyn!(Pmodulationpar1, short = "p1", default = "64", doc = "modulation parameter"),
    zyn!(Pmodulationpar2, short = "p2", default = "64", doc = "modulation parameter"),
    zyn!(Pmodulationpar3, short = "p3", default = "32", doc = "modulation parameter"),
    toggle!(ADvsPAD, short = "If it is used by PADSynth", doc = "If it is used by PADSynth (and not ADSynth)"),
    // `phase#128::c:i`: the int argument stored into the unsigned char
    // (no limit), then the oscillator is prepared.
    Entry::Array {
        meta: port_meta!("phase", Kind::I, scale = "linear", min = 0, max = 127, default = "[64 ...]",
            doc = "Sets harmonic phase"),
        count: MAX_AD_HARMONICS,
        get: |o, i| Value::I(o.Phphase[i] as i32),
        set: |o, i, v, _| o.port_phase(i, v.as_i() as u8),
    },
    // `magnitude#128::c:i`: likewise.
    Entry::Array {
        meta: port_meta!("magnitude", Kind::I, scale = "linear", min = 0, max = 127, default = "[127 64 64 ...]",
            doc = "Sets harmonic magnitude"),
        count: MAX_AD_HARMONICS,
        get: |o, i| Value::I(o.Phmag[i] as i32),
        set: |o, i, v, _| o.port_magnitude(i, v.as_i() as u8),
    },
    // The non-realtime actions, which Zyn's schema does not list. Here they
    // run where the port is served; `clear` is the editor's "clear all"
    // (Zest writes every harmonic, which would prepare 256 times).
    Entry::Param {
        meta: port_meta!("use-as-base", Kind::I, internal = true, doc = "Translates current waveform into base"),
        get: |_| Value::I(0),
        set: |o, _, _| o.useasbase(),
    },
    Entry::Param {
        meta: port_meta!("convert2sine", Kind::I, internal = true, doc = "Translates waveform into FS"),
        get: |_| Value::I(0),
        set: |o, _, _| o.convert2sine(),
    },
    Entry::Param {
        meta: port_meta!("clear", Kind::I, internal = true, doc = "Clears all harmonics"),
        get: |_| Value::I(0),
        set: |o, _, _| {
            o.Phmag = [64; MAX_AD_HARMONICS];
            o.Phphase = [64; MAX_AD_HARMONICS];
            o.Phmag[0] = 127;
            o.prepare();
        },
    },
];

impl HasPorts for OscilGen {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
