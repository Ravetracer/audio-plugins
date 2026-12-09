//! The clipboard (`PresetExtractor`): copy and paste through URLs.

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::misc::preset_extractor::{preset_copy, preset_paste, Clipboard};
use ferrozyn_engine::ports::{Ctx, Node, Value};
use ferrozyn_engine::time::AbsTime;

fn setup() -> (Master, SynthT, AbsTime) {
    let synth = SynthT::default();
    let master = Master::new(synth.clone());
    let time = AbsTime::from_synth(&synth);
    (master, synth, time)
}

#[test]
fn envelope_and_lfo() {
    let (mut m, synth, time) = setup();
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    let g = "/part0/kit0/adpars/GlobalPar/";
    assert!(m.set_path(&format!("{g}AmpEnvelope/PS_val"), Value::I(33), &ctx));
    assert!(m.set_path(&format!("{g}AmpEnvelope/Prepeating"), Value::T(true), &ctx));
    let mut clip = Clipboard::default();
    assert!(preset_copy(&mut m, &format!("{g}AmpEnvelope/"), None, &mut clip));
    assert_eq!(clip.ty, "Penvamplitude");

    // An amplitude envelope pastes into another amplitude envelope (the
    // voice's), but `Prepeating` stays, as in Zyn.
    let v = "/part0/kit0/adpars/VoicePar1/";
    assert!(preset_paste(&mut m, &format!("{v}AmpEnvelope/"), None, &clip));
    assert_eq!(m.get_path(&format!("{v}AmpEnvelope/PS_val")), Some(Value::I(33)));
    assert_eq!(m.get_path(&format!("{v}AmpEnvelope/Prepeating")), Some(Value::T(false)));
    // ... and not into a frequency envelope.
    let before = m.get_path(&format!("{g}FreqEnvelope/PA_val"));
    assert!(!preset_paste(&mut m, &format!("{g}FreqEnvelope/"), None, &clip));
    assert_eq!(m.get_path(&format!("{g}FreqEnvelope/PA_val")), before);

    // LFOs share the clipboard type "Plfo".
    assert!(m.set_path(&format!("{g}AmpLfo/Pintensity"), Value::I(99), &ctx));
    assert!(preset_copy(&mut m, &format!("{g}AmpLfo/"), None, &mut clip));
    assert_eq!(clip.ty, "Plfo");
    assert!(preset_paste(&mut m, &format!("{g}FreqLfo/"), None, &clip));
    assert_eq!(m.get_path(&format!("{g}FreqLfo/Pintensity")), Some(Value::I(99)));

    // A URL without a clipboard object copies nothing.
    assert!(!preset_copy(&mut m, g, None, &mut clip));
    assert_eq!(clip.ty, "Plfo");
}

#[test]
fn voice_effect_and_synth() {
    let (mut m, synth, time) = setup();
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    let ad = "/part0/kit0/adpars/";
    assert!(m.set_path(&format!("{ad}VoicePar0/PVolume"), Value::I(77), &ctx));
    let mut clip = Clipboard::default();
    assert!(preset_copy(&mut m, ad, Some(0), &mut clip));
    assert_eq!(clip.ty, "Padsynthn");
    assert!(preset_paste(&mut m, ad, Some(3), &clip));
    assert_eq!(m.get_path(&format!("{ad}VoicePar3/PVolume")), Some(Value::I(77)));
    assert_eq!(m.get_path(&format!("{ad}VoicePar3/Enabled")), m.get_path(&format!("{ad}VoicePar0/Enabled")));
    // A voice does not paste as a whole synth.
    assert!(!preset_paste(&mut m, "/part1/kit0/adpars/", None, &clip));

    // The whole ADDsynth into another part.
    assert!(m.set_path(&format!("{ad}GlobalPar/Volume"), Value::F(-12.5), &ctx));
    assert!(preset_copy(&mut m, ad, None, &mut clip));
    assert!(preset_paste(&mut m, "/part1/kit0/adpars/", None, &clip));
    assert_eq!(m.get_path("/part1/kit0/adpars/GlobalPar/Volume"), m.get_path(&format!("{ad}GlobalPar/Volume")));
    assert_eq!(m.get_path("/part1/kit0/adpars/VoicePar3/PVolume"), Some(Value::I(77)));

    // An effect, with its type, preset and settings.
    assert!(m.set_path("/sysefx0/efftype", Value::S("Chorus".into()), &ctx));
    assert!(m.set_path("/sysefx0/Chorus/Pdepth", Value::I(33), &ctx));
    assert!(preset_copy(&mut m, "/sysefx0/", None, &mut clip));
    assert_eq!(clip.ty, "Peffect");
    assert!(preset_paste(&mut m, "/part2/partefx1/", None, &clip));
    assert_eq!(m.get_path("/part2/partefx1/Chorus/Pdepth"), Some(Value::I(33)));
}
