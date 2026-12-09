//! `EnvelopeParams::ports` (`Params/EnvelopeParams.cpp`).
//!
//! Every write here ends in the file's own `rChangeCb`: an envelope edited
//! while in ADSR mode is converted to the free-form points first
//! (`converttofree`), and a point written past the end extends the
//! envelope.

use crate::params::envelope_params::{EnvelopeParams, dt127, dtreal};
use crate::ports::{Ctx, Entry, HasPorts, Kind, Value, arg_as, rlimit};

fn changed(o: &mut EnvelopeParams, ctx: &Ctx) {
    if !o.Pfreemode {
        o.converttofree();
    }
    if let Some(t) = ctx.now() {
        o.last_update_timestamp = t;
    }
}

fn changed_point(o: &mut EnvelopeParams, idx: usize, ctx: &Ctx) {
    changed(o, ctx);
    if idx >= o.Penvpoints as usize {
        o.Penvpoints = (idx + 1) as u8;
    }
}

/// `rParamZyn` with this file's change callback.
macro_rules! zyn {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &EnvelopeParams| Value::I(o.$field as i32),
            set: |o: &mut EnvelopeParams, v, ctx| {
                let m = port_meta!(stringify!($field), Kind::I, min = 0, max = 127 $(, $k = $v)*);
                o.$field = rlimit(&m, arg_as(&v));
                changed(o, ctx);
            },
        }
    };
}

/// `rToggle`: the callback runs only when the value changes.
macro_rules! toggle {
    ($field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::T $(, $k = $v)*),
            get: |o: &EnvelopeParams| Value::T(o.$field),
            set: |o: &mut EnvelopeParams, v, ctx| {
                let b = v.as_t();
                if o.$field != b {
                    o.$field = b;
                    changed(o, ctx);
                }
            },
        }
    };
}

/// `rParamDT(name)`: the seconds field `name` seen through the old 0..127
/// scale, as port `Pname`.
macro_rules! dt {
    ($pname:literal, $field:ident, $short:literal, $doc:literal) => {
        Entry::Param {
            meta: port_meta!($pname, Kind::I, short = $short, scale = "linear", min = 0, max = 127, doc = $doc),
            get: |o: &EnvelopeParams| Value::I(dt127(o.$field)),
            set: |o: &mut EnvelopeParams, v, ctx| {
                let m = port_meta!($pname, Kind::I, min = 0, max = 127);
                let var: u8 = rlimit(&m, arg_as(&v));
                o.$field = dtreal(var as i32);
                changed(o, ctx);
            },
        }
    };
}

/// `rParamF` for the seconds fields.
macro_rules! secs {
    ($field:ident, $short:literal, $logmin:expr, $default:literal, $doc:literal) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::F, short = $short, scale = "logarithmic", min = 0.0,
                max = 41.0, logmin = $logmin, default = $default, doc = $doc),
            get: |o: &EnvelopeParams| Value::F(o.$field),
            set: |o: &mut EnvelopeParams, v, ctx| {
                let m = port_meta!(stringify!($field), Kind::F, min = 0.0, max = 41.0);
                o.$field = rlimit(&m, arg_as::<f32>(&v));
                changed(o, ctx);
            },
        }
    };
}

static PORTS: &[Entry<EnvelopeParams>] = &[
    toggle!(Pfreemode, default = "false", doc = "Complex Envelope Definitions"),
    zyn!(Penvpoints, internal = true, default = "4", doc = "Number of points in complex definition"),
    zyn!(Penvsustain, default = "2", doc = "Location of the sustain point"),
    zyn!(Penvstretch, short = "stretch", default = "64", doc = "Stretch with respect to frequency"),
    toggle!(Pforcedrelease, short = "frcr", default = "false", doc = "Force Envelope to fully evaluate"),
    toggle!(Plinearenvelope, short = "lin/log", default = "false", doc = "Linear or Logarithmic Envelopes"),
    toggle!(Prepeating, short = "repeat", default = "false", doc = "Repeat the Envelope"),
    dt!("PA_dt", A_dt, "a.dt", "Attack Time"),
    secs!(A_dt, "a.dt", 0.0001, "0.0", "Attack Time"),
    zyn!(PA_val, short = "a.val", default = "64", doc = "Attack Value"),
    dt!("PD_dt", D_dt, "d.dt", "Decay Time"),
    secs!(D_dt, "d.dt", 0.0001, "0.009", "Decay Time"),
    zyn!(PD_val, short = "d.val", default = "64", doc = "Decay Value"),
    zyn!(PS_val, short = "s.val", default = "64", doc = "Sustain Value"),
    dt!("PR_dt", R_dt, "r.dt", "Release Time"),
    secs!(R_dt, "r.dt", 0.009, "0.499", "Release Time"),
    zyn!(PR_val, short = "r.val", default = "64", doc = "Release Value"),
    // rArrayDT: a signed char argument, through dTREAL; no range to limit.
    Entry::Array {
        meta: port_meta!("Penvdt", Kind::I, doc = "Envelope Delay Times"),
        count: crate::globals::MAX_ENVELOPE_POINTS,
        get: |o, i| Value::I(dt127(o.envdt[i])),
        set: |o, i, v, ctx| {
            let var_i = v.as_i() as i8;
            o.envdt[i] = dtreal(var_i as i32);
            changed_point(o, i, ctx);
        },
    },
    // rArrayF
    Entry::Array {
        meta: port_meta!("envdt", Kind::F, default = "[0.0 0.07 (0x1.242124p-4) 0.07 (0x1.242124p-4) ...]",
            doc = "Envelope Delay Times (ms)"),
        count: crate::globals::MAX_ENVELOPE_POINTS,
        get: |o, i| Value::F(o.envdt[i]),
        set: |o, i, v, ctx| {
            o.envdt[i] = arg_as::<f32>(&v);
            changed_point(o, i, ctx);
        },
    },
    // rParams: a char argument stored into the unsigned field.
    Entry::Array {
        meta: port_meta!("Penvval", Kind::I, default = "[64 64 ...]", doc = "Envelope Values"),
        count: crate::globals::MAX_ENVELOPE_POINTS,
        get: |o, i| Value::I(o.Penvval[i] as i32),
        set: |o, i, v, ctx| {
            o.Penvval[i] = (v.as_i() as i8) as u8;
            changed_point(o, i, ctx);
        },
    },
    // `Envmode:`, read only.
    Entry::Param {
        meta: port_meta!("Envmode", Kind::I, internal = true, doc = "Envelope variant type"),
        get: |o| Value::I(o.Envmode as i32),
        set: |_, _, _| {},
    },
    // `addPoint:i` and `delPoint:i`: actions with the point's index.
    Entry::Param {
        meta: port_meta!("addPoint", Kind::I, internal = true, doc = "Add point to envelope"),
        get: |_| Value::I(0),
        set: |o, v, _| o.add_point(v.as_i()),
    },
    Entry::Param {
        meta: port_meta!("delPoint", Kind::I, internal = true, doc = "Delete Envelope Point"),
        get: |_| Value::I(0),
        set: |o, v, _| o.del_point(v.as_i()),
    },
];

impl HasPorts for EnvelopeParams {
    fn presets(&mut self) -> Option<&mut dyn crate::misc::preset_extractor::Presets> {
        Some(self)
    }
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
