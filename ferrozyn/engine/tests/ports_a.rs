//! The FilterParams, Resonance, Controller and Microtonal port tables:
//! against Zyn's schema, and what their writes do.

mod ports_common;

use ferrozyn_engine::misc::microtonal::Microtonal;
use ferrozyn_engine::params::controller::Controller;
use ferrozyn_engine::params::filter_params::FilterParams;
use ferrozyn_engine::params::presets::ad_global_filter;
use ferrozyn_engine::ports::{Ctx, Node, Value};
use ferrozyn_engine::synth::resonance::Resonance;
use ferrozyn_engine::time::AbsTime;
use ports_common::check;

const AD: &str = "/part[0,15]/kit[0,15]/adpars/GlobalPar";

#[test]
fn filter_params() {
    check::<FilterParams>("FilterParams", &format!("{AD}/GlobalFilter"), false);
    check::<FilterParams>("FilterParams", &format!("{AD}/GlobalFilter"), true);
    check::<FilterParams>("FilterParams", "/part[0,15]/kit[0,15]/adpars/VoicePar[0,7]/VoiceFilter", true);
    check::<FilterParams>("FilterParams", "/part[0,15]/kit[0,15]/subpars/GlobalFilter", true);
    check::<FilterParams>("FilterParams", "/part[0,15]/kit[0,15]/padpars/GlobalFilter", true);
    check::<FilterParams>("FilterParams", "/sysefx[0,3]/filterpars", true);
}

#[test]
fn resonance() {
    check::<Resonance>("Resonance", &format!("{AD}/Reson"), false);
}

#[test]
fn controller() {
    check::<Controller>("Controller", "/part[0,15]/ctl", false);
    check::<Controller>("Controller", "/ctl", false);
}

#[test]
fn microtonal() {
    check::<Microtonal>("Microtonal", "/microtonal", false);
}

/// A clock some frames in, so a stamp is visible.
fn clock() -> AbsTime {
    let mut t = AbsTime::new(256.0 / 48000.0, 256);
    for _ in 0..5 {
        t.tick_frame();
    }
    t
}

#[test]
fn filter_writes() {
    let t = clock();
    let ctx = Ctx { time: Some(&t), synth: None };
    let mut f = FilterParams::new(ad_global_filter);
    assert!(!f.changed);

    // Limits, the change flag and the stamp.
    assert!(f.set_path("Pstages", Value::I(9), &ctx));
    assert_eq!(f.Pstages, 5);
    assert!(f.changed);
    assert_eq!(f.last_update_timestamp, t.time());
    f.set_path("Pstages", Value::I(-1), &ctx);
    assert_eq!(f.Pstages, 5, "limited as unsigned");
    f.set_path("basefreq", Value::F(10.0), &ctx);
    assert_eq!(f.basefreq, 31.25);
    f.set_path("Pnumformants", Value::I(0), &ctx);
    assert_eq!(f.Pnumformants, 1);

    // Pcategory is a 4 bit field without a range.
    f.set_path("Pcategory", Value::I(17), &ctx);
    assert_eq!(f.get_path("Pcategory"), Some(Value::I(1)));
    f.set_path("Pcategory", Value::S("moog".into()), &ctx);
    assert_eq!(f.Pcategory, 3);

    // The type views write Ptype through their own option names.
    f.set_path("type-comb", Value::S("bothN".into()), &ctx);
    assert_eq!(f.Ptype, 5);
    assert_eq!(f.get_path("type-svf"), Some(Value::I(5)));
    f.set_path("type-moog", Value::S("nonsense".into()), &ctx);
    assert_eq!(f.Ptype, 5);

    // A formant write reaches the parent's change callback.
    f.changed = false;
    f.last_update_timestamp = 0;
    assert!(f.set_path("Pvowels3/Pformants11/q", Value::I(200), &ctx));
    assert_eq!(f.Pvowels[3].formants[11].q, 127);
    assert_eq!(f.get_path("Pvowels3/Pformants11/q"), Some(Value::I(127)));
    assert!(f.changed);
    assert_eq!(f.last_update_timestamp, t.time());
    assert!(!f.set_path("Pvowels6/Pformants0/q", Value::I(1), &ctx));
    assert!(!f.set_path("Pvowels0/Pformants12/q", Value::I(1), &ctx));

    // vowel_seq stores as it comes and runs no callback.
    f.changed = false;
    f.set_path("vowel_seq7", Value::I(300), &ctx);
    assert_eq!(f.Psequence[7].nvowel, 44);
    assert!(!f.changed);

    // A toggle runs the callback only on a change.
    f.set_path("Psequencereversed", Value::T(false), &ctx);
    assert!(!f.changed);
    f.set_path("Psequencereversed", Value::T(true), &ctx);
    assert!(f.changed && f.Psequencereversed);
}

#[test]
fn resonance_writes() {
    let mut r = Resonance::new();
    r.set_path("PmaxdB", Value::I(200), &Ctx::default());
    assert_eq!(r.PmaxdB, 127);
    r.set_path("Prespoints255", Value::I(200), &Ctx::default());
    assert_eq!(r.Prespoints[255], 200);
    assert_eq!(r.get_path("Prespoints255"), Some(Value::I(200)));
    r.set_path("Penabled", Value::T(true), &Ctx::default());
    assert!(r.Penabled);
}

#[test]
fn controller_writes() {
    let t = clock();
    let ctx = Ctx { time: Some(&t), synth: None };
    let mut c = Controller::new();
    // A new depth applies to the last controller value at once.
    c.setpanning(127);
    let before = c.panning.pan;
    c.set_path("panning.depth", Value::I(0), &ctx);
    assert_eq!(c.panning.pan, 0.0);
    assert_ne!(before, 0.0);
    assert_eq!(c.last_update_timestamp, t.time());

    c.setpitchwheel(-8192);
    c.set_path("pitchwheel.bendrange_down", Value::I(-1200), &ctx);
    c.set_path("pitchwheel.is_split", Value::T(true), &ctx);
    assert!((c.pitchwheel.relfreq - 2.0).abs() < 1e-4, "{}", c.pitchwheel.relfreq);
    c.set_path("pitchwheel.bendrange", Value::I(10000), &ctx);
    assert_eq!(c.pitchwheel.bendrange, 6400);
    // short: 70000 wraps to 4464 before the limit
    c.set_path("pitchwheel.bendrange", Value::I(70000), &ctx);
    assert_eq!(c.pitchwheel.bendrange, 4464);

    c.setvolume(64);
    c.set_path("volume.receive", Value::T(false), &ctx);
    assert_eq!(c.volume.volume, 1.0);
    c.set_path("portamento.time", Value::I(-3), &ctx);
    assert_eq!(c.get_path("portamento.time"), Some(Value::I(127)), "unsigned char -3 = 253, limited");
}

#[test]
fn microtonal_writes() {
    let mut m = Microtonal::new();
    let ctx = Ctx::default();
    m.set_path("PAfreq", Value::F(0.5), &ctx);
    assert_eq!(m.PAfreq, 1.0);
    m.set_path("Pmapping5", Value::I(200), &ctx);
    assert_eq!(m.Pmapping[5], -56, "through a signed char");
    m.set_path("Pmapping6", Value::I(-1), &ctx);
    assert_eq!(m.get_path("Pmapping6"), Some(Value::I(-1)));
    let long = "x".repeat(300);
    m.set_path("Pname", Value::S(long), &ctx);
    assert_eq!(m.Pname.len(), 119);
    m.set_path("Pcomment", Value::S("a\0b".into()), &ctx);
    assert_eq!(m.get_path("Pcomment"), Some(Value::S("a".into())));
    m.set_path("Pcomment", Value::I(3), &ctx);
    assert_eq!(m.Pcomment, "a");
}
