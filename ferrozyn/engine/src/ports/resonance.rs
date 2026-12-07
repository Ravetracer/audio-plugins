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
];

impl HasPorts for Resonance {
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
