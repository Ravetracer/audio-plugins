//! The ADnote and OscilGen port tables: against Zyn's schema, and the
//! writes that do more than assign.

mod ports_common;

use std::collections::BTreeMap;

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::params::ad_note_parameters::{ADnoteGlobalParam, ADnoteParameters};
use ferrozyn_engine::ports::{Ctx, Node, Value};
use ferrozyn_engine::synth::oscil_gen::OscilGen;
use ferrozyn_engine::time::AbsTime;
use ports_common::{check, ours, zyn_at, zyn_schema};

const ADPARS: &str = "/part[0,15]/kit[0,15]/adpars";

fn synth() -> SynthT {
    SynthT::new(44100, 256, 1024)
}

#[test]
fn ad_global_params() {
    check::<ADnoteGlobalParam>("ADnoteGlobalParam", "/part[0,15]/kit[0,15]/adpars/GlobalPar", false);
}

/// `VoicePar#8/Enabled` is in the parent's table, so the voice's
/// parameters are compared through `ADnoteParameters`: everything one level
/// below `adpars` (the voice's and the global parameters, not their
/// children's).
#[test]
fn ad_params_and_voice_params() {
    let one_below = |k: &String| k.matches('/').count() == 1;
    let mut want = zyn_at(&zyn_schema(), ADPARS, true);
    want.retain(|k, _| one_below(k));
    let mut got = ours::<ADnoteParameters>();
    got.retain(|k, _| one_below(k));
    assert!(want.keys().any(|k| k == "VoicePar[0,7]/Enabled"));
    let mut problems = Vec::new();
    for (k, w) in &want {
        match got.get(k) {
            None => problems.push(format!("missing {k}")),
            Some(g) if g != w => problems.push(format!("{k}:\n   zyn  {w:?}\n   ours {g:?}")),
            _ => {}
        }
    }
    problems.extend(got.keys().filter(|k| !want.contains_key(*k)).map(|k| format!("not in Zyn: {k}")));
    assert!(problems.is_empty(), "{} problem(s)\n{}", problems.len(), problems.join("\n"));
    let voice: BTreeMap<_, _> = want.iter().filter(|(k, _)| k.starts_with("VoicePar")).collect();
    assert_eq!(voice.len(), 54);
}

#[test]
fn oscilgen_params() {
    check::<OscilGen>("OscilGen", "/part[0,15]/kit[0,15]/adpars/VoicePar[0,7]/OscilSmp", false);
    check::<OscilGen>("OscilGen", "/part[0,15]/kit[0,15]/adpars/VoicePar[0,7]/FMSmp", false);
    check::<OscilGen>("OscilGen", "/part[0,15]/kit[0,15]/padpars/oscilgen", false);
}

fn ctx_at(t: &AbsTime) -> Ctx<'_> {
    Ctx { time: Some(t), synth: None }
}

/// A clock a few frames in, so a stamp is told apart from the initial 0.
fn clock(s: &SynthT) -> AbsTime {
    let mut t = AbsTime::from_synth(s);
    for _ in 0..3 {
        t.tick_frame();
    }
    t
}

#[test]
fn octave_and_coarse_share_the_detune_word() {
    let s = synth();
    let t = clock(&s);
    let mut ad = ADnoteParameters::new(&s);
    let ctx = ctx_at(&t);
    assert!(ad.set_path("VoicePar1/octave", Value::I(-2), &ctx));
    assert!(ad.set_path("VoicePar1/coarsedetune", Value::I(-5), &ctx));
    let v = &ad.VoicePar[1];
    assert_eq!(v.PCoarseDetune, 14 * 1024 + 1019);
    // hand-written ports: no stamp
    assert_eq!(v.last_update_timestamp, 0);
    assert_eq!(ad.get_path("VoicePar1/octave"), Some(Value::I(-2)));
    assert_eq!(ad.get_path("VoicePar1/coarsedetune"), Some(Value::I(-5)));
    // the octave write keeps the coarse part and vice versa
    ad.set_path("VoicePar1/octave", Value::I(3), &ctx);
    assert_eq!(ad.get_path("VoicePar1/coarsedetune"), Some(Value::I(-5)));
    ad.set_path("VoicePar1/FMoctave", Value::I(-1), &ctx);
    assert_eq!(ad.VoicePar[1].PFMCoarseDetune, 15 * 1024);
    ad.set_path("GlobalPar/coarsedetune", Value::I(7), &ctx);
    assert_eq!(ad.GlobalPar.PCoarseDetune, 7);
    assert_eq!(ad.get_path("GlobalPar/octave"), Some(Value::I(0)));
}

#[test]
fn voice_enabled_stamps_the_parent_on_change() {
    let s = synth();
    let t = clock(&s);
    let mut ad = ADnoteParameters::new(&s);
    let ctx = ctx_at(&t);
    assert_eq!(ad.get_path("VoicePar0/Enabled"), Some(Value::T(true)));
    assert_eq!(ad.get_path("VoicePar3/Enabled"), Some(Value::T(false)));
    ad.set_path("VoicePar3/Enabled", Value::T(false), &ctx);
    assert_eq!(ad.last_update_timestamp, 0);
    ad.set_path("VoicePar3/Enabled", Value::T(true), &ctx);
    assert_eq!(ad.VoicePar[3].Enabled, 1);
    assert_eq!(ad.last_update_timestamp, t.time());
    assert_eq!(ad.VoicePar[3].last_update_timestamp, 0);
    assert!(ad.meta_path("VoicePar3/Enabled").is_some());
    assert!(!ad.set_path("VoicePar8/Enabled", Value::T(true), &ctx));
}

#[test]
fn voice_writes_limit_and_stamp() {
    let s = synth();
    let t = clock(&s);
    let mut ad = ADnoteParameters::new(&s);
    let ctx = ctx_at(&t);
    ad.set_path("VoicePar0/Unison_size", Value::I(80), &ctx);
    assert_eq!(ad.VoicePar[0].Unison_size, 50);
    assert_eq!(ad.VoicePar[0].last_update_timestamp, t.time());
    ad.set_path("VoicePar0/Unison_size", Value::I(0), &ctx);
    assert_eq!(ad.VoicePar[0].Unison_size, 1);
    ad.set_path("VoicePar0/Pextoscil", Value::I(-5), &ctx);
    assert_eq!(ad.VoicePar[0].Pextoscil, -1);
    ad.set_path("VoicePar0/PFMEnabled", Value::S("ring".into()), &ctx);
    assert_eq!(ad.VoicePar[0].PFMEnabled, 2);
    ad.set_path("VoicePar0/FMvolume", Value::F(150.0), &ctx);
    assert_eq!(ad.VoicePar[0].FMvolume, 100.0);
    ad.set_path("GlobalPar/Volume", Value::F(-100.0), &ctx);
    assert_eq!(ad.GlobalPar.Volume, -47.9588);
    assert_eq!(ad.GlobalPar.last_update_timestamp, t.time());
    // `volume` takes only a float and is not limited
    let before = ad.VoicePar[0].volume;
    ad.set_path("VoicePar0/volume", Value::I(-10), &ctx);
    assert_eq!(ad.VoicePar[0].volume, before);
    ad.set_path("VoicePar0/volume", Value::F(6.0), &ctx);
    assert_eq!(ad.VoicePar[0].volume, 6.0);
}

/// Prepared, with `needPrepare`'s own bookkeeping (the filter and
/// spectrum adjust parameters it records) up to date.
fn settle(o: &mut OscilGen) {
    if o.need_prepare() {
        o.prepare();
    }
    assert!(!o.need_prepare());
}

#[test]
fn oscil_ports() {
    let s = synth();
    let mut ad = ADnoteParameters::new(&s);
    let ctx = Ctx::default();
    // a parameter needPrepare sees: assigned, prepared lazily by get()
    settle(&mut ad.VoicePar[0].OscilGn);
    assert!(ad.set_path("VoicePar0/OscilSmp/Pcurrentbasefunc", Value::S("saw".into()), &ctx));
    assert_eq!(ad.VoicePar[0].OscilGn.Pcurrentbasefunc, 3);
    assert!(ad.VoicePar[0].OscilGn.need_prepare());
    ad.set_path("VoicePar0/OscilSmp/Pharmonicshift", Value::I(-100), &ctx);
    assert_eq!(ad.VoicePar[0].OscilGn.Pharmonicshift, -64);
    ad.set_path("VoicePar0/OscilSmp/Padaptiveharmonicspower", Value::I(250), &ctx);
    assert_eq!(ad.VoicePar[0].OscilGn.Padaptiveharmonicspower, 200);
    // C: the int becomes an unsigned char (44) before the limit
    ad.set_path("VoicePar0/OscilSmp/Padaptiveharmonicspower", Value::I(300), &ctx);
    assert_eq!(ad.VoicePar[0].OscilGn.Padaptiveharmonicspower, 44);

    // a harmonic: prepared at once
    let o = &mut ad.VoicePar[0].FmGn;
    settle(o);
    let bin = |o: &mut OscilGen| o.my_buffers().oscil_fft_freqs()[3];
    let before = bin(o);
    assert!(ad.set_path("VoicePar0/FMSmp/magnitude2", Value::I(127), &ctx));
    let o = &mut ad.VoicePar[0].FmGn;
    assert_eq!(o.Phmag[2], 127);
    assert_ne!(bin(o), before);
    assert!(!o.need_prepare());
    assert_eq!(ad.get_path("VoicePar0/FMSmp/magnitude2"), Some(Value::I(127)));
    ad.set_path("VoicePar0/FMSmp/phase2", Value::I(300), &ctx);
    assert_eq!(ad.VoicePar[0].FmGn.Phphase[2], 300u32 as u8);
    assert!(!ad.set_path("VoicePar0/FMSmp/phase128", Value::I(1), &ctx));
}
