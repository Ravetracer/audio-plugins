//! `Resonance::ports` (`Synth/Resonance.cpp`).
//!
//! The file defines no `rChangeCb`, and a Resonance carries no timestamp:
//! a write limits and stores, nothing else. ADsynth reads the resonance
//! when a note starts, PADsynth when its wavetable is rebuilt.

use crate::ports::{Entry, HasPorts, Kind, Value, arg_as, rlimit};
use crate::synth::resonance::{N_RES_POINTS, Resonance};

/// `rParamZyn`
macro_rules! zyn {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &Resonance| Value::I(o.$field as i32),
            set: |o: &mut Resonance, v, _| {
                let m = port_meta!(stringify!($field), Kind::I, min = 0, max = 127);
                o.$field = rlimit(&m, arg_as(&v));
            },
        }
    };
}

/// `rToggle`
macro_rules! toggle {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::T $(, $k = $v)*),
            get: |o: &Resonance| Value::T(o.$field),
            set: |o: &mut Resonance, v, _| o.$field = v.as_t(),
        }
    };
}

static PORTS: &[Entry<Resonance>] = &[
    toggle!(Penabled, short = "enable", default = "false", doc = "resonance enable"),
    toggle!(Pprotectthefundamental, short = "p.fund.", default = "false",
        doc = "Disable resonance filter on first harmonic"),
    // rParams: a `char` argument stored into the unsigned field, no range.
    Entry::Array {
        meta: port_meta!("Prespoints", Kind::I, default = "[64 ...]", doc = "Resonance data points"),
        count: N_RES_POINTS,
        get: |o, i| Value::I(o.Prespoints[i] as i32),
        set: |o, i, v, _| o.Prespoints[i] = (v.as_i() as i8) as u8,
    },
    zyn!(PmaxdB, short = "max", default = "20", doc = "how many dB the signal may be amplified"),
    zyn!(Pcenterfreq, short = "c.freq", default = "64", doc = "Center frequency"),
    zyn!(Poctavesfreq, short = "oct", default = "64", doc = "The number of octaves..."),
    // The actions (`rActioni`, `rAction`); the editor's buttons. Internal:
    // they are not parameters.
    Entry::Param {
        meta: port_meta!("randomize", Kind::I, internal = true, min = 0, max = 2,
            doc = "Randomize frequency response"),
        get: |_| Value::I(0),
        set: |o, v, _| o.randomize(v.as_i()),
    },
    Entry::Param {
        meta: port_meta!("interpolatepeaks", Kind::I, internal = true, min = 0, max = 2,
            doc = "Generate response from peak values"),
        get: |_| Value::I(0),
        set: |o, v, _| o.interpolatepeaks(v.as_i()),
    },
    Entry::Param {
        meta: port_meta!("smooth", Kind::I, internal = true, doc = "Smooth out frequency response"),
        get: |_| Value::I(0),
        set: |o, _, _| o.smooth(),
    },
    Entry::Param {
        meta: port_meta!("zero", Kind::I, internal = true, doc = "Reset frequency response"),
        get: |_| Value::I(0),
        set: |o, _, _| o.zero(),
    },
];

impl HasPorts for Resonance {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
