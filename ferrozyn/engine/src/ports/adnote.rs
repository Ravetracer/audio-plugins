//! `ADnoteParameters::ports`, `ADnoteGlobalParam::ports` and
//! `ADnoteVoiceParam::ports` (`Params/ADnoteParameters.cpp`).
//!
//! The global and voice tables stamp their object on every write
//! (`rChangeCb`: `last_update_timestamp`), the usual shapes do that through
//! the shared macros. The hand-written ports of the C++ table do not:
//!
//! - `octave`/`coarsedetune` (and the modulator's `FMoctave`/
//!   `FMcoarsedetune`) are views of the packed `PCoarseDetune` word: the
//!   octave is `word / 1024` as a signed 4-bit value, the coarse detune
//!   `word % 1024` as a signed 10-bit value. A write replaces its part and
//!   keeps the other; nothing is limited, nothing is stamped.
//! - the voice's `volume` (dB) is assigned only from a float argument,
//!   unlimited and unstamped.
//!
//! `VoicePar#8/Enabled` lives in the parent's table (`rArrayTCbMember`), so
//! it stamps the `ADnoteParameters`, and only when the value changes.
//!
//! `PVolume` and `PFMVolume` (the old 0..127 views of the volumes) are not
//! parameters in Zyn's schema; the voice's `PVolume` is kept as an internal
//! port for the editor's voice list, the rest is left out, as are the read-only
//! `detunevalue`, `FMdetunevalue` and `unisonFrequencySpreadCents`.

use crate::globals::NUM_VOICES;
use crate::params::ad_note_parameters::{ADnoteGlobalParam, ADnoteParameters, ADnoteVoiceParam};
use crate::params::envelope_params::EnvelopeParams;
use crate::params::filter_params::FilterParams;
use crate::params::lfo_params::LFOParams;
use crate::ports::{Entry, HasPorts, Kind, Value};
use crate::synth::oscil_gen::OscilGen;
use crate::synth::resonance::Resonance;

const DETUNE_TYPES: &[(i32, &str)] = &[(0, "L35cents"), (1, "L10cents"), (2, "E100cents"), (3, "E1200cents")];

/// The octave in `PCoarseDetune`'s top bits, -8..7.
fn get_octave(word: u16) -> i32 {
    let k = word as i32 / 1024;
    if k >= 8 { k - 16 } else { k }
}

/// Writes the octave part of a `PCoarseDetune` word (C's int arithmetic,
/// stored into the unsigned short).
fn set_octave(word: u16, v: &Value) -> u16 {
    let mut k = v.as_i();
    if k < 0 {
        k += 16;
    }
    k.wrapping_mul(1024).wrapping_add(word as i32 % 1024) as u16
}

/// The coarse detune in `PCoarseDetune`'s low ten bits, -512..511.
fn get_coarse(word: u16) -> i32 {
    let k = word as i32 % 1024;
    if k >= 512 { k - 1024 } else { k }
}

/// Writes the coarse part of a `PCoarseDetune` word.
fn set_coarse(word: u16, v: &Value) -> u16 {
    let mut k = v.as_i();
    if k < 0 {
        k += 1024;
    }
    k.wrapping_add(word as i32 / 1024 * 1024) as u16
}

/// The `octave::c:i` port of a detune word `$field` of `$T`.
macro_rules! octave {
    ($T:ty, $name:literal, $field:ident, $doc:literal) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I, short = "octave", scale = "linear", min = -8, max = 7, doc = $doc),
            get: |o: &$T| Value::I(get_octave(o.$field)),
            set: |o: &mut $T, v, _| o.$field = set_octave(o.$field, &v),
        }
    };
}

/// The `coarsedetune::c:i` port of a detune word `$field` of `$T`.
macro_rules! coarse {
    ($T:ty, $name:literal, $field:ident, $doc:literal $(, $k:ident = $v:expr)*) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I, short = "coarse", scale = "linear", min = -64, max = 63, doc = $doc
                $(, $k = $v)*),
            get: |o: &$T| Value::I(get_coarse(o.$field)),
            set: |o: &mut $T, v, _| o.$field = set_coarse(o.$field, &v),
        }
    };
}

// ---- ADnoteParameters ------------------------------------------------------

// The name below spells out the voice count.
const _: () = assert!(NUM_VOICES == 8);

static AD_PORTS: &[Entry<ADnoteParameters>] = &[
    // rArrayTCbMember(VoicePar, Enabled): the parent's change callback runs
    // when the value differs (unsigned char against the bool), then the
    // bool is stored.
    Entry::Array {
        meta: port_meta!("VoicePar#8/Enabled", Kind::T, short = "enable", default = "[true false false ...]",
            doc = "Voice Enable"),
        count: NUM_VOICES,
        get: |o, i| Value::T(o.VoicePar[i].Enabled != 0),
        set: |o, i, v, ctx| {
            let b = v.as_t();
            if o.VoicePar[i].Enabled != b as u8
                && let Some(t) = ctx.now()
            {
                o.last_update_timestamp = t;
            }
            o.VoicePar[i].Enabled = b as u8;
        },
    },
    p_child_n!(ADnoteParameters, "VoicePar", ADnoteVoiceParam, NUM_VOICES, |o, i| o.VoicePar[i]),
    p_child!(ADnoteParameters, "GlobalPar", ADnoteGlobalParam, |o| o.GlobalPar),
];

impl HasPorts for ADnoteParameters {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        AD_PORTS
    }
}

// ---- ADnoteGlobalParam -----------------------------------------------------

type G = ADnoteGlobalParam;

static GLOBAL_PORTS: &[Entry<ADnoteGlobalParam>] = &[
    p_child!(G, "Reson", Resonance, |o| o.Reson),
    p_child!(G, "FreqLfo", LFOParams, |o| o.FreqLfo),
    p_child!(G, "AmpLfo", LFOParams, |o| o.AmpLfo),
    p_child!(G, "FilterLfo", LFOParams, |o| o.FilterLfo),
    p_child!(G, "FreqEnvelope", EnvelopeParams, |o| o.FreqEnvelope),
    p_child!(G, "AmpEnvelope", EnvelopeParams, |o| o.AmpEnvelope),
    p_child!(G, "FilterEnvelope", EnvelopeParams, |o| o.FilterEnvelope),
    p_child!(G, "GlobalFilter", FilterParams, |o| o.GlobalFilter),
    p_toggle!(G, PStereo, short = "stereo", default = "true", doc = "Mono/Stereo Enable"),
    // frequency; PDetune is nominally -8192..8191
    p_int!(G, PDetune, short = "fine", scale = "linear", min = 0, max = 16383, default = "8192",
        doc = "Fine Detune"),
    p_int!(G, PCoarseDetune, short = "coarse", default = "0", doc = "Coarse Detune"),
    p_option!(G, PDetuneType, short = "type", options = DETUNE_TYPES, default = "L10cents",
        doc = "Detune Scaling Type"),
    p_zyn!(G, PBandwidth, short = "bw.", default = "64", doc = "Relative Fine Detune Gain"),
    // amplitude
    p_zyn!(G, PPanning, short = "pan", default = "64", doc = "Panning of ADsynth (0 random, 1 left, 127 right)"),
    p_float!(G, Volume, short = "vol", scale = "linear", min = -47.9588, max = 32.0412, unit = "dB",
        default = "8.29", doc = "volume control"),
    p_zyn!(G, PAmpVelocityScaleFunction, short = "sense", default = "64", doc = "Volume velocity sense"),
    p_zyn!(G, Fadein_adjustment, default = "20", doc = "Adjustment for anti-pop strategy."),
    p_zyn!(G, PPunchStrength, short = "strength", default = "0", doc = "Punch Strength"),
    p_zyn!(G, PPunchTime, short = "time", default = "60", doc = "Length of Punch"),
    p_zyn!(G, PPunchStretch, short = "stretch", default = "64", doc = "How Punch changes with note frequency"),
    p_zyn!(G, PPunchVelocitySensing, short = "v.sns", default = "72", doc = "Punch Velocity control"),
    // filter
    p_zyn!(G, PFilterVelocityScale, short = "scale", default = "0", doc = "Filter Velocity Magnitude"),
    p_zyn!(G, PFilterVelocityScaleFunction, short = "sense", default = "64", doc = "Filter Velocity Function Shape"),
    // resonance
    p_toggle!(G, Hrandgrouping, default = "false",
        doc = "How randomness is applied to multiple voices using the same oscil"),
    octave!(G, "octave", PCoarseDetune, "Octave note offset"),
    coarse!(G, "coarsedetune", PCoarseDetune, "Coarse note detune"),
];

impl HasPorts for ADnoteGlobalParam {
    fn ports() -> &'static [Entry<Self>] {
        GLOBAL_PORTS
    }
}

// ---- ADnoteVoiceParam ------------------------------------------------------

type V = ADnoteVoiceParam;

const INVERT_PHASE: &[(i32, &str)] = &[(0, "none"), (1, "random"), (2, "50%"), (3, "33%"), (4, "25%")];
const VOICE_TYPES: &[(i32, &str)] = &[(0, "Sound"), (1, "White"), (2, "Pink"), (3, "DC")];
const FM_TYPES: &[(i32, &str)] =
    &[(0, "none"), (1, "mix"), (2, "ring"), (3, "phase"), (4, "frequency"), (5, "pulse")];

static VOICE_PORTS: &[Entry<ADnoteVoiceParam>] = &[
    // OscilSmp/ and FMSmp/ dispatch the oscillator's realtime ports here
    // and forward the rest to MiddleWare (see oscilgen.rs).
    p_child!(V, "OscilSmp", OscilGen, |o| o.OscilGn),
    p_child!(V, "FMSmp", OscilGen, |o| o.FmGn),
    p_child!(V, "FreqLfo", LFOParams, |o| o.FreqLfo),
    p_child!(V, "AmpLfo", LFOParams, |o| o.AmpLfo),
    p_child!(V, "FilterLfo", LFOParams, |o| o.FilterLfo),
    p_child!(V, "FreqEnvelope", EnvelopeParams, |o| o.FreqEnvelope),
    p_child!(V, "AmpEnvelope", EnvelopeParams, |o| o.AmpEnvelope),
    p_child!(V, "FilterEnvelope", EnvelopeParams, |o| o.FilterEnvelope),
    p_child!(V, "FMFreqEnvelope", EnvelopeParams, |o| o.FMFreqEnvelope),
    p_child!(V, "FMAmpEnvelope", EnvelopeParams, |o| o.FMAmpEnvelope),
    p_child!(V, "VoiceFilter", FilterParams, |o| o.VoiceFilter),
    p_int!(V, Unison_size, short = "size", min = 1, max = 50, default = "1", doc = "Number of subvoices"),
    p_zyn!(V, Unison_phase_randomness, short = "ph.rnd.", default = "127", doc = "Phase Randomness"),
    p_zyn!(V, Unison_frequency_spread, short = "detune", default = "60", doc = "Subvoice detune"),
    p_zyn!(V, Unison_stereo_spread, short = "spread", default = "64", doc = "Subvoice L/R Separation"),
    p_zyn!(V, Unison_vibratto, short = "vib.", default = "64", doc = "Subvoice vibratto"),
    p_zyn!(V, Unison_vibratto_speed, short = "speed", default = "64", doc = "Subvoice vibratto speed"),
    p_option!(V, Unison_invert_phase, short = "inv.", options = INVERT_PHASE, default = "none",
        doc = "Subvoice Phases"),
    p_option!(V, Type, short = "type", options = VOICE_TYPES, scale = "linear", min = 0, max = 127,
        default = "Sound", doc = "Type of Sound"),
    p_zyn!(V, PDelay, short = "delay", default = "0", doc = "Voice Startup Delay"),
    p_toggle!(V, Presonance, short = "enable", default = "true", doc = "Resonance Enable"),
    p_int!(V, Pextoscil, default = "-1", short = "ext.", min = -1, max = 16, doc = "External Oscillator Selection"),
    p_int!(V, PextFMoscil, default = "-1", short = "ext.", min = -1, max = 16,
        doc = "External FM Oscillator Selection"),
    p_zyn!(V, Poscilphase, short = "phase", default = "64", doc = "Oscillator Phase"),
    p_zyn!(V, PFMoscilphase, short = "phase", default = "64", doc = "FM Oscillator Phase"),
    p_toggle!(V, Pfilterbypass, short = "bypass", default = "false", doc = "Filter Bypass"),
    p_toggle!(V, PfilterFcCtlBypass, short = "CtlBypass", default = "false", doc = "Filter Fc Controll Bypass"),
    // frequency
    p_toggle!(V, Pfixedfreq, short = "fixed", default = "false", doc = "If frequency is fixed"),
    p_zyn!(V, PfixedfreqET, short = "e.t.", default = "0", doc = "Equal Temperament Parameter"),
    p_zyn!(V, PBendAdjust, short = "bend", default = "88", doc = "Pitch bend adjustment"),
    p_zyn!(V, POffsetHz, short = "offset", default = "64", doc = "Voice constant offset"),
    // nominally -8192..8191
    p_int!(V, PDetune, short = "fine", scale = "linear", min = 0, max = 16383, default = "8192",
        doc = "Fine Detune"),
    p_int!(V, PCoarseDetune, short = "coarse", default = "0", doc = "Coarse Detune"),
    p_option!(V, PDetuneType, short = "type", options = DETUNE_TYPES, default = "L35cents",
        doc = "Magnitude of Detune"),
    p_toggle!(V, PFreqEnvelopeEnabled, short = "enable", default = "false", doc = "Frequency Envelope Enable"),
    p_toggle!(V, PFreqLfoEnabled, short = "enable", default = "false", doc = "Frequency LFO Enable"),
    // amplitude
    p_zyn!(V, PPanning, short = "pan.", default = "64", doc = "Panning"),
    // `volume::f`: a float argument only, no limit, no change callback.
    Entry::Param {
        meta: port_meta!("volume", Kind::F, short = "volume", unit = "dB", scale = "linear", min = -60.0,
            max = 0.0, default = "-0x1.983064p+3", doc = "Part Volume"),
        get: |o: &V| Value::F(o.volume),
        set: |o: &mut V, v, _| {
            if let Value::F(f) = v {
                o.volume = f;
            }
        },
    },
    // `PVolume::i`: the 0..127 view of `volume`, for the voice list. Not a
    // parameter in Zyn's schema, so internal.
    Entry::Param {
        meta: port_meta!("PVolume", Kind::I, internal = true, short = "vol.", scale = "linear", min = 0,
            max = 127, doc = "Volume"),
        #[allow(clippy::cast_possible_truncation)]
        get: |o: &V| Value::I((127.0 * (1.0 + o.volume / 60.0)).round() as i32),
        #[allow(clippy::cast_precision_loss)]
        set: |o: &mut V, v, _| o.volume = -60.0 * (1.0 - v.as_i() as f32 / 127.0),
    },
    p_toggle!(V, PVolumeminus, short = "inv.", default = "false", doc = "Signal Inverter"),
    p_toggle!(V, PAAEnabled, short = "enable", default = "false", doc = "AntiAliasing Enable"),
    p_zyn!(V, PAmpVelocityScaleFunction, short = "sense", default = "127", doc = "Velocity Sensing"),
    p_toggle!(V, PAmpEnvelopeEnabled, short = "enable", default = "false", doc = "Amplitude Envelope Enable"),
    p_toggle!(V, PAmpLfoEnabled, short = "enable", default = "false", doc = "Amplitude LFO Enable"),
    // filter
    p_toggle!(V, PFilterEnabled, short = "enable", default = "false", doc = "Filter Enable"),
    p_toggle!(V, PFilterEnvelopeEnabled, short = "enable", default = "false", doc = "Filter Envelope Enable"),
    p_toggle!(V, PFilterLfoEnabled, short = "enable", default = "false", doc = "Filter LFO Enable"),
    p_zyn!(V, PFilterVelocityScale, short = "v.scale", default = "0", doc = "Filter Velocity Magnitude"),
    p_zyn!(V, PFilterVelocityScaleFunction, short = "v.sense", default = "64",
        doc = "Filter Velocity Function Shape"),
    // modulator
    p_option!(V, PFMEnabled, short = "mode", options = FM_TYPES, scale = "linear", min = 0, max = 127,
        default = "none", doc = "Modulator mode"),
    p_int!(V, PFMVoice, short = "voice", default = "-1", doc = "Modulator Oscillator Selection"),
    p_float!(V, FMvolume, short = "vol.", scale = "linear", min = 0.0, max = 100.0, default = "70.0",
        doc = "Modulator Magnitude"),
    p_zyn!(V, PFMVolumeDamp, short = "damp.", default = "64", doc = "Modulator HF dampening"),
    p_zyn!(V, PFMVelocityScaleFunction, short = "sense", default = "64", doc = "Modulator Velocity Function"),
    p_int!(V, PFMDetune, short = "fine", scale = "linear", min = 0, max = 16383, default = "8192",
        doc = "Modulator Fine Detune"),
    p_int!(V, PFMCoarseDetune, short = "coarse", default = "0", doc = "Modulator Coarse Detune"),
    p_option!(V, PFMDetuneType, short = "type", options = DETUNE_TYPES, default = "L35cents",
        doc = "Modulator Detune Magnitude"),
    p_toggle!(V, PFMFixedFreq, short = "fixed", default = "false", doc = "Modulator Frequency Fixed"),
    p_toggle!(V, PFMFreqEnvelopeEnabled, short = "enable", default = "false", doc = "Modulator Frequency Envelope"),
    p_toggle!(V, PFMAmpEnvelopeEnabled, short = "enable", default = "false", doc = "Modulator Amplitude Envelope"),
    p_toggle!(V, PsyncEnabled, short = "sync", default = "false", doc = "Oscillator Hard Sync"),
    octave!(V, "octave", PCoarseDetune, "Octave note offset"),
    coarse!(V, "coarsedetune", PCoarseDetune, "Coarse note detune", default = "0"),
    octave!(V, "FMoctave", PFMCoarseDetune, "Octave note offset for modulator"),
    coarse!(V, "FMcoarsedetune", PFMCoarseDetune, "Coarse note detune for modulator"),
];

impl HasPorts for ADnoteVoiceParam {
    fn ports() -> &'static [Entry<Self>] {
        VOICE_PORTS
    }
}
