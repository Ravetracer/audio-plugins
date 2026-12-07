//! `Controller::ports` (`Params/Controller.cpp`).
//!
//! The port names are dotted (`portamento.time`): in C++ they name members
//! of the nested structs, as the fields here do.
//!
//! The file redefines `rChangeCb` group by group: every write stamps the
//! controller (`rChangeCbBase`), and the depth, range and mode ports first
//! recompute their controller's current value from the last MIDI data
//! (`setpanning()` and so on, here `setpanning_data()`), so a changed depth
//! takes effect without a new controller message.

use crate::params::controller::Controller;
use crate::ports::{Ctx, Entry, HasPorts, Kind, Value, arg_as, rlimit};

/// `rChangeCb` of a group: its recompute, then `rChangeCbBase`.
fn changed(o: &mut Controller, ctx: &Ctx, recompute: fn(&mut Controller)) {
    recompute(o);
    if let Some(t) = ctx.now() {
        o.last_update_timestamp = t;
    }
}

/// The groups that only stamp.
fn none(_: &mut Controller) {}

/// `rParamZyn` / `rParamI` on the field `$($f).+` with the group's
/// recompute.
macro_rules! int {
    ($name:literal, $($f:ident).+, $cb:expr $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::I $(, $k = $v)*),
            get: |o: &Controller| Value::I(o.$($f).+ as i32),
            set: |o: &mut Controller, v, ctx| {
                let m = port_meta!($name, Kind::I $(, $k = $v)*);
                o.$($f).+ = rlimit(&m, arg_as(&v));
                changed(o, ctx, $cb);
            },
        }
    };
}

/// `rParamZyn`: `int!` with its own 0..127.
macro_rules! zyn {
    ($name:literal, $($f:ident).+, $cb:expr $(, $k:ident = $v:expr)* $(,)?) => {
        int!($name, $($f).+, $cb, min = 0, max = 127 $(, $k = $v)*)
    };
}

/// `rToggle`: the callback runs only when the value changes.
macro_rules! toggle {
    ($name:literal, $($f:ident).+, $cb:expr $(, $k:ident = $v:expr)* $(,)?) => {
        Entry::Param {
            meta: port_meta!($name, Kind::T $(, $k = $v)*),
            get: |o: &Controller| Value::T(o.$($f).+),
            set: |o: &mut Controller, v, ctx| {
                let b = v.as_t();
                if o.$($f).+ != b {
                    o.$($f).+ = b;
                    changed(o, ctx, $cb);
                }
            },
        }
    };
}

static PORTS: &[Entry<Controller>] = &[
    zyn!("panning.depth", panning.depth, Controller::setpanning_data, short = "pan.d", default = "64",
        doc = "Depth of Panning MIDI Control"),
    zyn!("filtercutoff.depth", filtercutoff.depth, Controller::setfiltercutoff_data, short = "fc.d",
        default = "64", doc = "Depth of Filter Cutoff MIDI Control"),
    zyn!("filterq.depth", filterq.depth, Controller::setfilterq_data, short = "fq.d", default = "64",
        doc = "Depth of Filter Q MIDI Control"),
    zyn!("bandwidth.depth", bandwidth.depth, Controller::setbandwidth_data, short = "bw.d", default = "64",
        doc = "Depth of Bandwidth MIDI Control"),
    toggle!("bandwidth.exponential", bandwidth.exponential, Controller::setbandwidth_data, short = "bw.exp",
        default = "false", doc = "Bandwidth Exponential Mode"),
    zyn!("modwheel.depth", modwheel.depth, Controller::setmodwheel_data, short = "mdw.d", default = "80",
        doc = "Depth of Modwheel MIDI Control"),
    toggle!("modwheel.exponential", modwheel.exponential, Controller::setmodwheel_data, short = "mdw.exp",
        default = "false", doc = "Modwheel Exponential Mode"),
    toggle!("pitchwheel.is_split", pitchwheel.is_split, Controller::setpitchwheel_data, default = "false",
        doc = "If PitchWheel has unified bendrange or not"),
    // `short int` fields: the argument is cut to 16 bits, then limited.
    int!("pitchwheel.bendrange", pitchwheel.bendrange, Controller::setpitchwheel_data, short = "pch.d",
        unit = "% of semitone", scale = "linear", min = -6400, max = 6400, default = "200",
        doc = "Range of MIDI Pitch Wheel"),
    int!("pitchwheel.bendrange_down", pitchwheel.bendrange_down, Controller::setpitchwheel_data, default = "0",
        doc = "Lower Range of MIDI Pitch Wheel"),
    toggle!("expression.receive", expression.receive, Controller::setexpression_data, short = "exp.rcv",
        default = "true", doc = "Expression MIDI Receive"),
    toggle!("fmamp.receive", fmamp.receive, Controller::setfmamp_data, short = "fma.rcv", default = "true",
        doc = "FM amplitude MIDI Receive"),
    toggle!("volume.receive", volume.receive, Controller::setvolume_data, short = "vol.rcv", default = "true",
        doc = "Volume MIDI Receive"),
    toggle!("sustain.receive", sustain.receive, Controller::setsustain_data, short = "sus.rcv", default = "true",
        doc = "Sustain MIDI Receive"),
    toggle!("portamento.receive", portamento.receive, none, short = "prt.rcv", default = "true",
        doc = "Portamento MIDI Receive"),
    toggle!("portamento.portamento", portamento.portamento, none, default = "false", doc = "Portamento Enable"),
    toggle!("portamento.automode", portamento.automode, none, default = "true", doc = "Portamento Auto mode"),
    zyn!("portamento.time", portamento.time, none, short = "time", default = "64", doc = "Portamento Length"),
    toggle!("portamento.proportional", portamento.proportional, none, short = "propt.", default = "false",
        doc = "Whether the portamento time is proportionalto the size of the interval between two notes."),
    zyn!("portamento.propRate", portamento.propRate, none, short = "scale", default = "80",
        doc = "Portamento proportional scale"),
    zyn!("portamento.propDepth", portamento.propDepth, none, short = "depth", default = "90",
        doc = "Portamento proportional depth"),
    zyn!("portamento.pitchthresh", portamento.pitchthresh, none, short = "thresh", default = "3",
        doc = "Threshold for portamento"),
    toggle!("portamento.pitchthreshtype", portamento.pitchthreshtype, none, short = "tr.type", default = "true",
        doc = "Type of threshold"),
    zyn!("portamento.updowntimestretch", portamento.updowntimestretch, none, short = "up/dwn", default = "64",
        doc = "Relative length of glide up vs glide down"),
    zyn!("resonancecenter.depth", resonancecenter.depth, Controller::setresonancecenter_data, short = "rfc.d",
        default = "64", doc = "Resonance Center MIDI Depth"),
    zyn!("resonancebandwidth.depth", resonancebandwidth.depth, Controller::setresonancebw_data, short = "rbw.d",
        default = "64", doc = "Resonance Bandwidth MIDI Depth"),
    toggle!("NRPN.receive", NRPN.receive, none, default = "true", doc = "NRPN MIDI Enable"),
];

impl HasPorts for Controller {
    fn ports() -> &'static [Entry<Self>] {
        PORTS
    }
}
