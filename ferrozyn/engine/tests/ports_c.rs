//! The SUBsynth and PADsynth port tables: against Zyn's schema, and the
//! write behaviour of the ports that do more than store a value.

mod ports_common;

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::params::pad_note_parameters::PADnoteParameters;
use ferrozyn_engine::params::sub_note_parameters::SUBnoteParameters;
use ferrozyn_engine::ports::padnote::marks_samples_stale;
use ferrozyn_engine::ports::{Ctx, Node, Value};
use ferrozyn_engine::time::AbsTime;
use ports_common::check;

const SUB: &str = "/part[0,15]/kit[0,15]/subpars";
const PAD: &str = "/part[0,15]/kit[0,15]/padpars";

#[test]
fn sub_note_parameters() {
    check::<SUBnoteParameters>("SUBnoteParameters", SUB, false);
}

#[test]
fn pad_note_parameters() {
    check::<PADnoteParameters>("PADnoteParameters", PAD, false);
}

fn ticked_time() -> AbsTime {
    let mut t = AbsTime::new(256.0 / 44100.0, 256);
    for _ in 0..5 {
        t.tick_frame();
    }
    t
}

#[test]
fn sub_overtone_spread_recomputes_multipliers() {
    let time = ticked_time();
    let ctx = Ctx { time: Some(&time), synth: None };
    let mut p = SUBnoteParameters::new();
    let before = p.POvertoneFreqMult;
    assert!(p.set_path("POvertoneSpread.type", Value::S("PowerU".into()), &ctx));
    assert_eq!(p.POvertoneSpread.r#type, 3);
    // converted to the unsigned char field before the limit, as rLIMIT does
    assert!(p.set_path("POvertoneSpread.par1", Value::I(300), &ctx));
    assert_eq!(p.POvertoneSpread.par1, 44);
    assert!(p.set_path("POvertoneSpread.par1", Value::I(200), &ctx));
    assert_eq!(p.POvertoneSpread.par1, 200);
    let mut want = p.clone();
    want.update_frequency_multipliers();
    assert_eq!(p.POvertoneFreqMult, want.POvertoneFreqMult);
    assert_ne!(p.POvertoneFreqMult, before);
    assert_eq!(p.last_update_timestamp, time.time());

    // a number is limited to the option range
    assert!(p.set_path("POvertoneSpread.type", Value::I(12), &ctx));
    assert_eq!(p.POvertoneSpread.r#type, 7);
}

#[test]
fn sub_velocity_sense_views() {
    let mut p = SUBnoteParameters::new();
    let ctx = Ctx::default();
    assert_eq!(p.get_path("PAmpVelocityScaleFunction"), Some(Value::I(90)));
    p.set_path("PAmpVelocityScaleFunction", Value::I(127), &ctx);
    assert_eq!(p.AmpVelocityScaleFunction, 100.0);
    // narrowed to a signed char, negatives become 0
    p.set_path("PAmpVelocityScaleFunction", Value::I(200), &ctx);
    assert_eq!(p.AmpVelocityScaleFunction, 0.0);
    p.set_path("AmpVelocityScaleFunction", Value::F(150.0), &ctx);
    assert_eq!(p.AmpVelocityScaleFunction, 100.0);
    p.set_path("Volume", Value::F(-80.0), &ctx);
    assert_eq!(p.Volume, -60.0);
}

#[test]
fn sub_octave_and_coarse() {
    let mut p = SUBnoteParameters::new();
    let ctx = Ctx::default();
    p.set_path("octave", Value::I(-2), &ctx);
    p.set_path("coarsedetune", Value::I(-5), &ctx);
    assert_eq!(p.PCoarseDetune, 14 * 1024 + 1019);
    assert_eq!(p.get_path("octave"), Some(Value::I(-2)));
    assert_eq!(p.get_path("coarsedetune"), Some(Value::I(-5)));
    // no stamp from these two
    assert_eq!(p.last_update_timestamp, 0);
}

#[test]
fn sub_arrays() {
    let time = ticked_time();
    let ctx = Ctx { time: Some(&time), synth: None };
    let mut p = SUBnoteParameters::new();
    assert!(p.set_path("Phmag5", Value::I(100), &ctx));
    assert!(p.set_path("Phrelbw63", Value::I(-1), &ctx));
    assert!(!p.set_path("Phmag64", Value::I(1), &ctx));
    assert_eq!(p.Phmag[5], 100);
    assert_eq!(p.Phrelbw[63], 255);
    assert_eq!(p.get_path("Phmag0"), Some(Value::I(127)));
    assert_eq!(p.last_update_timestamp, time.time());
}

#[test]
fn pad_dotted_ports_and_stale_marks() {
    let synth = SynthT::default();
    let mut p = PADnoteParameters::new(&synth);
    let time = ticked_time();
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    assert!(p.set_path("Php.amp.type", Value::S("Sine".into()), &ctx));
    assert_eq!(p.Php.amp.r#type, 2);
    assert!(p.set_path("Php.base.par1", Value::I(500), &ctx));
    assert_eq!(p.Php.base.par1, 127);
    assert!(p.set_path("Pmode", Value::I(9), &ctx));
    assert_eq!(p.Pmode, 2);
    assert!(p.set_path("Pquality.oct", Value::I(9), &ctx));
    assert_eq!(p.Pquality.oct, 7);
    assert_eq!(p.get_path("Pquality.samplesize"), Some(Value::I(3)));
    assert_eq!(p.last_update_timestamp, time.time());

    // Pbandwidth goes through setPbandwidth, unlimited
    assert!(p.set_path("Pbandwidth", Value::I(1200), &ctx));
    assert_eq!(p.Pbandwidth, 1200);

    assert!(marks_samples_stale("Php.width"));
    assert!(marks_samples_stale("Pbandwidth"));
    assert!(marks_samples_stale("oscilgen/Phmag3"));
    assert!(marks_samples_stale("resonance/PmaxdB"));
    assert!(!marks_samples_stale("oscilgen/prepare"));
    assert!(!marks_samples_stale("PVolume"));
    assert!(!marks_samples_stale("AmpEnvelope/PA_val"));
}

#[test]
fn pad_octave_and_coarse() {
    let synth = SynthT::default();
    let mut p = PADnoteParameters::new(&synth);
    let ctx = Ctx::default();
    p.set_path("octave", Value::I(3), &ctx);
    p.set_path("coarsedetune", Value::I(-64), &ctx);
    assert_eq!(p.get_path("octave"), Some(Value::I(3)));
    assert_eq!(p.get_path("coarsedetune"), Some(Value::I(-64)));
}
