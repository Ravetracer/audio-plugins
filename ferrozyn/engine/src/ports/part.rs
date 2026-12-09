//! `Part::ports` and `Part::Kit::ports` (`Misc/Part.cpp`).
//!
//! Most part parameters are plain fields; the ones whose C++ change
//! callback calls a setter (`Volume`, `Ppanning`, `Pkeylimit`,
//! `Pvoicelimit`, `Penabled`) call the same setter here. `Pvolume`,
//! `Pkeyshift` and `polyType` are hand-written ports in C++ and are hand
//! written here. Nothing in a part stamps `last_update_timestamp`.
//!
//! The kit's `Padenabled`/`Ppadenabled`/`Psubenabled` are also snooped by
//! MiddleWare (`kitEnable`): switching one on allocates the synth's
//! parameters if the kit item has none yet. That happens here too, when the
//! context carries the engine settings.

use crate::effects::effect_mgr::EffectMgr;
use crate::globals::{NUM_KIT_ITEMS, NUM_PART_EFX, PART_MAX_NAME_LEN, POLYPHONY};
use crate::misc::part::{Kit, MAX_INFO_TEXT_SIZE, Part};
use crate::params::ad_note_parameters::ADnoteParameters;
use crate::params::controller::Controller;
use crate::params::pad_note_parameters::PADnoteParameters;
use crate::params::sub_note_parameters::SUBnoteParameters;
use crate::ports::{Entry, HasPorts, Kind, Meta, Value, arg_as, rlimit, set_cstr};

const CHANNELS: &[(i32, &str)] = &[
    (0, "ch1"),
    (1, "ch2"),
    (2, "ch3"),
    (3, "ch4"),
    (4, "ch5"),
    (5, "ch6"),
    (6, "ch7"),
    (7, "ch8"),
    (8, "ch9"),
    (9, "ch10"),
    (10, "ch11"),
    (11, "ch12"),
    (12, "ch13"),
    (13, "ch14"),
    (14, "ch15"),
    (15, "ch16"),
];
const KIT_MODES: &[(i32, &str)] = &[(0, "Off"), (1, "Multi-Kit"), (2, "Single-Kit")];
const EFX_ROUTES: &[(i32, &str)] = &[(0, "Next Effect"), (1, "Part Out"), (2, "Dry Out")];
const POLY_TYPES: &[(i32, &str)] = &[(0, "Poly"), (1, "Mono"), (2, "Legato"), (3, "Latch")];
const SEND_TO: &[(i32, &str)] = &[(0, "FX1"), (1, "FX2"), (2, "FX3"), (3, "Off")];

/// `rParamZyn` without a change callback (a part has no timestamp).
macro_rules! zyn {
    ($T:ty, $($field:ident).+ $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($($field).+), Kind::I, min = 0, max = 127 $(, $k = $v)*),
            get: |o: &$T| Value::I(o.$($field).+ as i32),
            set: |o: &mut $T, v, _| {
                let m = port_meta!(stringify!($($field).+), Kind::I, min = 0, max = 127 $(, $k = $v)*);
                o.$($field).+ = rlimit(&m, arg_as(&v));
            },
        }
    };
}

/// `rToggle` without a change callback.
macro_rules! toggle {
    ($T:ty, $field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::T $(, $k = $v)*),
            get: |o: &$T| Value::T(o.$field),
            set: |o: &mut $T, v, _| o.$field = v.as_t(),
        }
    };
}

/// `rOption` without limits: a number is cast to the field as C does.
macro_rules! option {
    ($T:ty, $field:ident $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::I $(, $k = $v)*),
            get: |o: &$T| Value::I(o.$field as i32),
            set: |o: &mut $T, v, _| {
                let m = port_meta!(stringify!($field), Kind::I $(, $k = $v)*);
                let i = match &v {
                    Value::S(s) => match m.option_value(s) {
                        Some(i) => i,
                        None => return,
                    },
                    v => v.as_i(),
                };
                o.$field = i as _;
            },
        }
    };
}

/// `rString(field, len)`.
macro_rules! string {
    ($T:ty, $($field:ident).+, $len:expr $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($($field).+), Kind::S, default = "\"\"" $(, $k = $v)*),
            get: |o: &$T| Value::S(o.$($field).+.clone()),
            set: |o: &mut $T, v, _| {
                if let Value::S(s) = &v {
                    set_cstr(&mut o.$($field).+, s, $len);
                }
            },
        }
    };
}

const PKEYLIMIT: Meta = port_meta!("Pkeylimit", Kind::I, short = "limit", min = 0, max = POLYPHONY, default = "15",
    doc = "Key limit per part");
const PVOICELIMIT: Meta = port_meta!("Pvoicelimit", Kind::I, short = "vlimit", min = 0, max = POLYPHONY,
    default = "0", doc = "Voice limit per part");
const VOLUME: Meta = port_meta!("Volume", Kind::F, short = "Vol", unit = "dB", scale = "linear", min = -40.0,
    max = 13.3333, default = "0.0", doc = "Part Volume");

/// `polyType`'s value from the three mode flags.
fn poly_type(p: &Part) -> i32 {
    let mut res = 0;
    if !p.Ppolymode {
        res = if p.Plegatomode { 2 } else { 1 };
    }
    if p.Platchmode {
        res = 3;
    }
    res
}

static PART_PORTS: &[Entry<Part>] = &[
    // The kit items' `captureMin:` / `captureMax:` read the part's last
    // note (`Kit::parent` in C++), so they are served here, before the kit
    // child, as `kit#/captureMin`.
    Entry::Array {
        meta: port_meta!("kit#16/captureMin", Kind::I, internal = true, doc = "Capture minimum valid note"),
        count: NUM_KIT_ITEMS,
        get: |_, _| Value::I(0),
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        set: |o: &mut Part, i, _, _| o.kit[i].Pminkey = o.last_note() as u8,
    },
    Entry::Array {
        meta: port_meta!("kit#16/captureMax", Kind::I, internal = true, doc = "Capture maximum valid note"),
        count: NUM_KIT_ITEMS,
        get: |_, _| Value::I(0),
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        set: |o: &mut Part, i, _, _| o.kit[i].Pmaxkey = o.last_note() as u8,
    },
    p_child_n!(Part, "kit", Kit, NUM_KIT_ITEMS, |o, i| o.kit[i]),
    p_child_n!(Part, "partefx", EffectMgr, NUM_PART_EFX, |o, i| o.partefx[i]),
    p_child!(Part, "ctl", Controller, |o| o.ctl),
    // rToggle; the callback (only on a change) kills the notes of a part
    // being disabled.
    Entry::Param {
        meta: port_meta!("Penabled", Kind::T, short = "enable", default = "false", doc = "Part enable"),
        get: |o| Value::T(o.Penabled),
        set: |o, v, _| {
            let b = v.as_t();
            if o.Penabled != b {
                o.Penabled = b;
                if !o.Penabled {
                    o.all_notes_off();
                }
            }
        },
    },
    Entry::Param {
        meta: VOLUME,
        get: |o| Value::F(o.Volume),
        set: |o, v, _| {
            let var: f32 = rlimit(&VOLUME, arg_as(&v));
            o.Volume = var;
            o.set_volume_db(o.Volume);
        },
    },
    // The old 0..127 volume, seen through `Volume`.
    Entry::Param {
        meta: port_meta!("Pvolume", Kind::I, short = "Vol", scale = "linear", min = 0, max = 127, default = "96",
            doc = "Part Volume"),
        get: |o| Value::I((96.0f32 * o.Volume / 40.0 + 96.0).round() as i32),
        set: |o, v, _| {
            // Only an `i` argument is taken; `limit<unsigned char>` casts first.
            if let Value::I(i) = v {
                o.Volume = Part::volume127_to_db((i as u8).min(127));
                o.set_volume_db(o.Volume);
            }
        },
    },
    Entry::Param {
        meta: port_meta!("Ppanning", Kind::I, short = "pan", min = 0, max = 127, default = "64", doc = "Set Panning"),
        get: |o| Value::I(o.Ppanning as i32),
        set: |o, v, _| {
            let m = port_meta!("Ppanning", Kind::I, min = 0, max = 127);
            let var: u8 = rlimit(&m, arg_as(&v));
            o.Ppanning = var;
            o.set_ppanning(o.Ppanning);
        },
    },
    Entry::Param {
        meta: PKEYLIMIT,
        get: |o| Value::I(o.Pkeylimit as i32),
        set: |o, v, ctx| {
            let var: u8 = rlimit(&PKEYLIMIT, arg_as(&v));
            o.Pkeylimit = var;
            if let (Some(synth), Some(time)) = (ctx.synth, ctx.time) {
                o.setkeylimit(synth, time, var);
            }
        },
    },
    Entry::Param {
        meta: PVOICELIMIT,
        get: |o| Value::I(o.Pvoicelimit as i32),
        set: |o, v, ctx| {
            let var: u8 = rlimit(&PVOICELIMIT, arg_as(&v));
            o.Pvoicelimit = var;
            if let (Some(synth), Some(time)) = (ctx.synth, ctx.time) {
                o.setvoicelimit(synth, time, var);
            }
        },
    },
    zyn!(Part, Pminkey, short = "min", default = "0", doc = "Min Used Key"),
    zyn!(Part, Pmaxkey, short = "max", default = "127", doc = "Max Used Key"),
    // `captureMin:` / `captureMax:`: the last note played becomes the key
    // limit (-1, none yet, wraps as in the C++'s unsigned char).
    Entry::Param {
        meta: port_meta!("captureMin", Kind::I, internal = true, doc = "Capture minimum valid note"),
        get: |_| Value::I(0),
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        set: |o: &mut Part, _, _| o.Pminkey = o.last_note() as u8,
    },
    Entry::Param {
        meta: port_meta!("captureMax", Kind::I, internal = true, doc = "Capture maximum valid note"),
        get: |_| Value::I(0),
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        set: |o: &mut Part, _, _| o.Pmaxkey = o.last_note() as u8,
    },
    // Shown as -64..63 around the stored 0..127.
    Entry::Param {
        meta: port_meta!("Pkeyshift", Kind::I, short = "shift", unit = "semitones", scale = "linear", min = -64,
            max = 63, default = "0", doc = "Part Key Shift"),
        get: |o| Value::I(o.Pkeyshift as i32 - 64),
        set: |o, v, _| {
            if let Value::I(i) = v {
                // limit<char>(arg + 64, 0, 127)
                o.Pkeyshift = (i.wrapping_add(64) as i8).clamp(0, 127) as u8;
            }
        },
    },
    option!(Part, Prcvchn, options = CHANNELS, doc = "Active MIDI channel"),
    zyn!(Part, Pvelsns, short = "sense", default = "64", doc = "Velocity sensing"),
    zyn!(Part, Pveloffs, short = "offset", default = "64", doc = "Velocity offset"),
    toggle!(Part, Pnoteon, default = "true", doc = "If the channel accepts note on events"),
    option!(Part, Pkitmode, default = "Off", options = KIT_MODES,
        doc = "Kit mode/enable\nOff        - Only the first kit is ever utilized\nMulti-kit  - Every applicable kit is run for a note\nSingle-kit - The first applicable kit is run for a given note"),
    toggle!(Part, Pdrummode, default = "false",
        doc = "Drum mode enable\nWhen drum mode is enabled all keys are mapped to 12tET and legato is disabled"),
    toggle!(Part, Ppolymode, default = "true", doc = "Polyphony mode"),
    toggle!(Part, Plegatomode, default = "false", doc = "Legato mode"),
    zyn!(Part, info.Ptype, default = "0", doc = "Class of Instrument"),
    string!(Part, info.Pauthor, MAX_INFO_TEXT_SIZE, doc = "Instrument author"),
    string!(Part, info.Pcomments, MAX_INFO_TEXT_SIZE, doc = "Instrument comments"),
    string!(Part, Pname, PART_MAX_NAME_LEN, doc = "User specified label"),
    // rArrayOption: no limits, no callback.
    Entry::Array {
        meta: port_meta!("Pefxroute", Kind::I, default = "[\"Next Effect\"S...]", options = EFX_ROUTES,
            doc = "Effect Routing"),
        count: NUM_PART_EFX,
        get: |o, i| Value::I(o.Pefxroute[i] as i32),
        set: |o, i, v, _| {
            let i_ = match &v {
                Value::S(s) => match EFX_ROUTES.iter().find(|e| e.1 == s) {
                    Some(e) => e.0,
                    None => return,
                },
                v => v.as_i(),
            };
            o.Pefxroute[i] = i_ as u8;
        },
    },
    Entry::Array {
        meta: port_meta!("Pefxbypass", Kind::T, default = "[false...]", doc = "If an effect is bypassed"),
        count: NUM_PART_EFX,
        get: |o, i| Value::T(o.Pefxbypass[i]),
        set: |o, i, v, _| o.Pefxbypass[i] = v.as_t(),
    },
    Entry::Param {
        meta: port_meta!("polyType", Kind::I, options = POLY_TYPES, doc = "Synthesis polyphony type\n"),
        get: |o| Value::I(poly_type(o)),
        set: |o, v, _| {
            let i = match &v {
                Value::S(s) => match POLY_TYPES.iter().find(|e| e.1 == s) {
                    Some(e) => e.0,
                    None => return,
                },
                v => v.as_i(),
            };
            let (poly, legato, latch) = match i {
                0 => (true, false, false),
                1 => (false, false, false),
                2 => (false, true, false),
                _ => (true, false, true),
            };
            o.Ppolymode = poly;
            o.Plegatomode = legato;
            o.Platchmode = latch;
        },
    },
];

impl HasPorts for Part {
    fn ports() -> &'static [Entry<Self>] {
        PART_PORTS
    }
}

/// A synth enable on a kit item (`rToggle`), after MiddleWare's
/// `kitEnable`: switching it on gives the item that synth's parameters.
macro_rules! synth_enable {
    ($field:ident, $pars:ident, $new:expr $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!(stringify!($field), Kind::T $(, $k = $v)*),
            get: |o: &Kit| Value::T(o.$field),
            set: |o: &mut Kit, v, ctx| {
                let b = v.as_t();
                if b && o.$pars.is_none() {
                    if let Some(synth) = ctx.synth {
                        #[allow(clippy::redundant_closure_call)]
                        {
                            o.$pars = Some(Box::new(($new)(synth)));
                        }
                    }
                }
                o.$field = b;
            },
        }
    };
}

static KIT_PORTS: &[Entry<Kit>] = &[
    p_child_opt!(Kit, "padpars", PADnoteParameters, |o| o.padpars),
    p_child_opt!(Kit, "adpars", ADnoteParameters, |o| o.adpars),
    p_child_opt!(Kit, "subpars", SUBnoteParameters, |o| o.subpars),
    toggle!(Kit, Penabled, doc = "Kit item enable"),
    toggle!(Kit, Pmuted, default = "false", doc = "Kit item mute"),
    zyn!(Kit, Pminkey, default = "0", doc = "Kit item min key"),
    zyn!(Kit, Pmaxkey, default = "127", doc = "Kit item max key"),
    synth_enable!(Padenabled, adpars, ADnoteParameters::new, doc = "ADsynth enable"),
    synth_enable!(Psubenabled, subpars, |_| SUBnoteParameters::new(), default = "false", doc = "SUBsynth enable"),
    synth_enable!(Ppadenabled, padpars, PADnoteParameters::new, default = "false", doc = "PADsynth enable"),
    option!(Kit, Psendtoparteffect, default = "FX1", options = SEND_TO, doc = "Effect Levels"),
    string!(Kit, Pname, PART_MAX_NAME_LEN, doc = "Kit User Specified Label"),
];

impl HasPorts for Kit {
    fn ports() -> &'static [Entry<Self>] {
        KIT_PORTS
    }
}
