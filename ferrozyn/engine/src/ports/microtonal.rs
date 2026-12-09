//! `Microtonal::ports` (`Misc/Microtonal.cpp`).
//!
//! The file defines no `rChangeCb`, and Microtonal carries no timestamp:
//! a write limits and stores, nothing else. Notes read the tuning when
//! they compute a frequency. The text ports (`tunings`, `mapping`) and the
//! pastes are not parameters and are not here.

use crate::misc::microtonal::{MICROTONAL_MAX_NAME_LEN, Microtonal};
use crate::ports::{Entry, HasPorts, Kind, Value, arg_as, rlimit};

/// `rParamZyn`
macro_rules! zyn {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &Microtonal| Value::I(o.$field as i32),
            set: |o: &mut Microtonal, v, _| {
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
            get: |o: &Microtonal| Value::T(o.$field),
            set: |o: &mut Microtonal, v, _| o.$field = v.as_t(),
        }
    };
}

/// `rString(name, MICROTONAL_MAX_NAME_LEN)`: `strncpy` of at most 119
/// bytes, ended at the first NUL. The port takes only a string; any other
/// argument does not reach it.
fn c_string(s: &str) -> String {
    let s = s.as_bytes();
    let s = &s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())];
    let n = s.len().min(MICROTONAL_MAX_NAME_LEN - 1);
    String::from_utf8_lossy(&s[..n]).into_owned()
}

static PORTS: &[Entry<Microtonal>] = &[
    toggle!(Pinvertupdown, short = "inv.", default = "false", doc = "key mapping inverse"),
    zyn!(Pinvertupdowncenter, short = "center", default = "60", doc = "center of the inversion"),
    toggle!(Penabled, short = "enable", default = "false", doc = "Enable for microtonal mode"),
    zyn!(PAnote, short = "1/1 midi note", default = "69", doc = "The note for 'A'"),
    Entry::Param {
        meta: port_meta!("PAfreq", Kind::F, short = "ref freq", scale = "logarithmic", min = 1.0, max = 20000.0,
            default = "440.0", doc = "Frequency of the 'A' note"),
        get: |o| Value::F(o.PAfreq),
        set: |o, v, _| {
            let m = port_meta!("PAfreq", Kind::F, min = 1.0, max = 20000.0);
            o.PAfreq = rlimit(&m, arg_as::<f32>(&v));
        },
    },
    zyn!(Pscaleshift, short = "shift", default = "64", doc = "UNDOCUMENTED"),
    zyn!(Pfirstkey, short = "first key", default = "0", doc = "First key to retune"),
    zyn!(Plastkey, short = "last key", default = "127", doc = "Last key to retune"),
    zyn!(Pmiddlenote, short = "middle", default = "60", doc = "Scale degree 0 note"),
    zyn!(Pmapsize, default = "12", doc = "Size of key map"),
    toggle!(Pmappingenabled, default = "false", doc = "Mapping Enable"),
    // rParams: the argument goes through a `char` (cut to 8 bits, signed)
    // into the `short` field; no range.
    Entry::Array {
        meta: port_meta!("Pmapping", Kind::I, doc = "Mapping of keys"),
        count: 128,
        get: |o, i| Value::I(o.Pmapping[i] as i32),
        set: |o, i, v, _| o.Pmapping[i] = (v.as_i() as i8) as i16,
    },
    zyn!(Pglobalfinedetune, short = "fine", default = "64", doc = "Fine detune for all notes"),
    Entry::Param {
        meta: port_meta!("Pname", Kind::S, short = "name", default = "\"12tET\"", doc = "Microtonal Name"),
        get: |o| Value::S(o.Pname.clone()),
        set: |o, v, _| {
            if let Value::S(s) = &v {
                o.Pname = c_string(s);
            }
        },
    },
    Entry::Param {
        meta: port_meta!("Pcomment", Kind::S, short = "comment", default = "\"Equal Temperament 12 notes per octave\"",
            doc = "Microtonal comments"),
        get: |o| Value::S(o.Pcomment.clone()),
        set: |o, v, _| {
            if let Value::S(s) = &v {
                o.Pcomment = c_string(s);
            }
        },
    },
    // `octavesize:` and the lines of `tunings` (read only here; the
    // editor shows them). Not parameters, so internal.
    Entry::Param {
        meta: port_meta!("octavesize", Kind::I, internal = true, doc = "Get octave size"),
        get: |o| Value::I(i32::from(o.getoctavesize())),
        set: |_, _, _| {},
    },
    Entry::Array {
        meta: port_meta!("tuningline", Kind::S, internal = true, doc = "One line of the user editable tunings"),
        count: crate::misc::microtonal::MAX_OCTAVE_SIZE,
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        get: |o, i| Value::S(o.tuningtoline(i as i32).unwrap_or_default()),
        set: |_, _, _, _| {},
    },
];

impl HasPorts for Microtonal {
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
