//! `Master::ports` (`Misc/Master.cpp`), and the entry point for writes
//! from outside: [`Master::set_port`].
//!
//! The master's own ports are mostly hand-written in C++ and are hand
//! written here. `automate/` is the automation manager's own parser
//! ([`AutomationMgr`]); it is in the table for walking only. Not in the
//! table: `config/` (application settings that live in MiddleWare, not in
//! the engine) and `HDDRecorder` (not ported).

use crate::effects::effect_mgr::EffectMgr;
use crate::fastmath::powc;
use crate::globals::{NUM_INS_EFX, NUM_MIDI_PARTS, NUM_SYS_EFX};
use crate::misc::automation::AutomationMgr;
use crate::misc::master::Master;
use crate::misc::microtonal::Microtonal;
use crate::misc::part::Part;
use crate::params::controller::Controller;
use crate::util::with_prng;
use crate::ports::{
    Ctx, Entry, HasPorts, Kind, Meta, Node, Value, arg_as, lookup_meta, match_child, rlimit, set_cstr, split,
};

const XMZ_PATH_MAX: usize = 1024;

const INS_PARTS: &[(i32, &str)] = &[
    (-2, "Master"),
    (-1, "Off"),
    (0, "Part1"),
    (1, "Part2"),
    (2, "Part3"),
    (3, "Part4"),
    (4, "Part5"),
    (5, "Part6"),
    (6, "Part7"),
    (7, "Part8"),
    (8, "Part9"),
    (9, "Part10"),
    (10, "Part11"),
    (11, "Part12"),
    (12, "Part13"),
    (13, "Part14"),
    (14, "Part15"),
    (15, "Part16"),
];

const VOLUME: Meta = port_meta!("Volume", Kind::F, short = "volume", unit = "dB", scale = "linear", min = -40.0,
    max = 13.3333, default = "-6.67 (-0x1.aaaaacp+2)", doc = "Master Volume");

/// `powf(0.1f, (1.0f - Pvol / 96.0f) * 2.0f)` with `char Pvol`, as
/// `setPsysefxvol`/`setPsysefxsend` take it.
fn sysefx_gain(pvol: i8) -> f32 {
    powc(-2.3025851_f32, (1.0 - pvol as f32 * (1.0 / 96.0)) * 2.0)
}

/// The old 0..127 master volume (`Pvolume`, `volume`): read back from
/// `Volume`, written through `volume127ToFloat`; only an `i` is taken.
macro_rules! volume127 {
    ($name:expr $(, $k:ident = $v:expr)*) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I, short = "volume", scale = "linear", min = 0, max = 127
                $(, $k = $v)*, doc = "Master Volume"),
            get: |o| Value::I((96.0f32 * o.Volume / 40.0 + 96.0).round() as i32),
            set: |o, v, _| {
                if let Value::I(i) = v {
                    // limit<unsigned char>: cast, then clamp
                    o.Volume = Master::volume127_to_float((i as u8).min(127));
                }
            },
        }
    };
}

static PORTS: &[Entry<Master>] = &[
    Entry::Param {
        meta: port_meta!("last_xmz", Kind::S, doc = "File name for last name loaded if any."),
        get: |o| Value::S(o.last_xmz.clone()),
        set: |o, v, _| {
            if let Value::S(s) = &v {
                set_cstr(&mut o.last_xmz, s, XMZ_PATH_MAX);
            }
        },
    },
    p_child_n!(Master, "part", Part, NUM_MIDI_PARTS, |o, i| o.part[i]),
    p_child_n!(Master, "sysefx", EffectMgr, NUM_SYS_EFX, |o, i| o.sysefx[i]),
    p_child_n!(Master, "insefx", EffectMgr, NUM_INS_EFX, |o, i| o.insefx[i]),
    p_child!(Master, "microtonal", Microtonal, |o| o.microtonal),
    p_child!(Master, "ctl", Controller, |o| o.ctl),
    // rArrayOption: no limits, no callback.
    Entry::Array {
        meta: port_meta!("Pinsparts", Kind::I, default = "[Off ...]", options = INS_PARTS,
            doc = "Part to insert part onto"),
        count: NUM_INS_EFX,
        get: |o, i| Value::I(o.Pinsparts[i] as i32),
        set: |o, i, v, _| {
            let n = match &v {
                Value::S(s) => match INS_PARTS.iter().find(|e| e.1 == s) {
                    Some(e) => e.0,
                    None => return,
                },
                v => v.as_i(),
            };
            o.Pinsparts[i] = n as i16;
        },
    },
    Entry::Param {
        meta: port_meta!("Pkeyshift", Kind::I, short = "key shift", scale = "linear", min = 0, max = 127,
            default = "64", doc = "Global Key Shift"),
        get: |o| Value::I(o.Pkeyshift as i32),
        set: |o, v, _| {
            if let Value::I(i) = v {
                // limit<char>(arg, 0, 127)
                o.set_pkeyshift((i as i8).clamp(0, 127) as u8);
            }
        },
    },
    volume127!("Pvolume", default = "80"),
    volume127!("volume"),
    Entry::Param {
        meta: VOLUME,
        get: |o| Value::F(o.Volume),
        set: |o, v, _| o.Volume = rlimit(&VOLUME, arg_as::<f32>(&v)),
    },
    // No limits: `setPsysefxvol(part, efx, char)`.
    Entry::Array2 {
        outer: "Psysefxvol",
        outer_count: NUM_SYS_EFX,
        meta: port_meta!("part", Kind::I, default = "[0...]", doc = "gain on part to sysefx routing"),
        count: NUM_MIDI_PARTS,
        get: |o, efx, part| Value::I(o.Psysefxvol[efx][part] as i32),
        set: |o, efx, part, v, _| {
            let c = v.as_i() as i8;
            o.Psysefxvol[efx][part] = c as u8;
            o.sysefxvol[efx][part] = sysefx_gain(c);
        },
    },
    Entry::Array2 {
        outer: "sysefxfrom",
        outer_count: NUM_SYS_EFX,
        meta: port_meta!("to", Kind::I, default = "[0...]", doc = "sysefx to sysefx routing gain"),
        count: NUM_SYS_EFX,
        get: |o, from, to| Value::I(o.Psysefxsend[from][to] as i32),
        set: |o, from, to, v, _| {
            let c = v.as_i() as i8;
            o.Psysefxsend[from][to] = c as u8;
            o.sysefxsend[from][to] = sysefx_gain(c);
        },
    },
    // Not limited, only an `i` is taken.
    Entry::Param {
        meta: port_meta!("tempo", Kind::I, short = "Tempo", unit = "BPM", scale = "linear", min = 40, max = 200,
            default = "120", doc = "Tempo / Beats per minute"),
        get: |o| Value::I(o.time.tempo as i32),
        set: |o, v, _| {
            if let Value::I(i) = v {
                o.time.tempo = i as u32;
            }
        },
    },
    // Reached through `Master::get_port`/`set_port`/`port_meta`, which hand
    // the rest of the path to the manager.
    Entry::Child {
        name: "automate",
        count: None,
        walk: AutomationMgr::walk,
        get: |_, _| None,
        get_mut: |_, _| None,
    },
];

impl HasPorts for Master {
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}

impl Master {
    /// Reads the parameter at `path` (`/part0/Pvolume`).
    pub fn get_port(&self, path: &str) -> Option<Value> {
        let (seg, rest) = split(path);
        if seg == "automate" {
            return self.automate.get_port(rest);
        }
        self.get_path(path)
    }

    /// The metadata of the parameter at `path`.
    pub fn port_meta(&self, path: &str) -> Option<Meta> {
        let (seg, rest) = split(path);
        if seg == "automate" {
            return AutomationMgr::port_meta(rest);
        }
        self.meta_path(path)
    }

    /// Writes the parameter at `path` as `Master::applyOscEvent` would.
    /// Returns false if there is no such parameter (or the object it is in
    /// does not exist, such as a disabled kit item's `adpars`).
    pub fn set_port(&mut self, path: &str, v: Value) -> bool {
        // Writes may draw from the engine's generator (an effect's LFO, a
        // reverb's comb lengths), as in Zyn, so they run in its scope.
        let mut prng = std::mem::take(&mut self.prng);
        let done = with_prng(&mut prng, || self.set_port_inner(path, v));
        self.prng = prng;
        done
    }

    /// [`Master::set_port`] inside the engine's generator scope, for
    /// callers already in it (the automation manager's writes).
    pub(crate) fn set_port_inner(&mut self, path: &str, v: Value) -> bool {
        let (seg, rest) = split(path);
        if seg == "automate" || (seg == "learn" && rest.is_empty()) {
            // `learn:s` is the deprecated name of `learn-binding-new-slot`.
            let rest = if seg == "learn" { "learn-binding-new-slot" } else { rest };
            let mut am = std::mem::take(&mut self.automate);
            let done = am.set_port(rest, v, &lookup_meta::<Master>, &mut |p, v| {
                self.set_port_inner(p, v);
            });
            self.automate = am;
            return done;
        }
        // The children get the master's clock and settings; the borrows of
        // the fields are disjoint.
        let ctx = Ctx { time: Some(&self.time), synth: Some(&self.synth) };
        if let Some((i, rest)) = match_child(seg, rest, "part", Some(NUM_MIDI_PARTS)) {
            return self.part[i].set_path(rest, v, &ctx);
        }
        if let Some((i, rest)) = match_child(seg, rest, "sysefx", Some(NUM_SYS_EFX)) {
            return self.sysefx[i].set_path(rest, v, &ctx);
        }
        if let Some((i, rest)) = match_child(seg, rest, "insefx", Some(NUM_INS_EFX)) {
            return self.insefx[i].set_path(rest, v, &ctx);
        }
        if let Some((_, rest)) = match_child(seg, rest, "microtonal", None) {
            return self.microtonal.set_path(rest, v, &ctx);
        }
        if let Some((_, rest)) = match_child(seg, rest, "ctl", None) {
            return self.ctl.set_path(rest, v, &ctx);
        }
        // The master's own ports use its fields directly.
        self.set_path(path, v, &Ctx::default())
    }
}
