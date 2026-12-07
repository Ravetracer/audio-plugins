//! The effect port tables (`EffectMgr` and the ten effects) against Zyn's
//! own `--dump-json-schema`, and the behaviour of their writes.

mod ports_common;

use ferrozyn_engine::effects::alienwah::Alienwah;
use ferrozyn_engine::effects::chorus::Chorus;
use ferrozyn_engine::effects::distortion::Distortion;
use ferrozyn_engine::effects::dynamic_filter::DynamicFilter;
use ferrozyn_engine::effects::echo::Echo;
use ferrozyn_engine::effects::effect_mgr::{EFX_ALIENWAH, EFX_DYNAMICFILTER, EFX_ECHO, EFX_EQ, EFX_PHASER, EffectMgr};
use ferrozyn_engine::effects::eq::EQ;
use ferrozyn_engine::effects::phaser::Phaser;
use ferrozyn_engine::effects::reverb::Reverb;
use ferrozyn_engine::effects::reverse::Reverse;
use ferrozyn_engine::effects::sympathetic::Sympathetic;
use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::ports::{Ctx, Node, Value};
use ferrozyn_engine::time::AbsTime;
use ports_common::check;

const PREFIXES: [&str; 3] = ["/insefx[0,7]", "/sysefx[0,3]", "/part[0,15]/partefx[0,2]"];

#[test]
fn effect_mgr() {
    for p in PREFIXES {
        check::<EffectMgr>("EffectMgr", p, false);
    }
}

#[test]
fn effects() {
    let p = "/insefx[0,7]";
    check::<Alienwah>("Alienwah", &format!("{p}/Alienwah"), false);
    check::<Chorus>("Chorus", &format!("{p}/Chorus"), false);
    check::<Distortion>("Distortion", &format!("{p}/Distortion"), false);
    check::<DynamicFilter>("DynamicFilter", &format!("{p}/DynamicFilter"), false);
    check::<Echo>("Echo", &format!("{p}/Echo"), false);
    check::<EQ>("EQ", &format!("{p}/EQ"), false);
    check::<EQ>("EQ", &format!("{p}/EQ"), true);
    check::<Phaser>("Phaser", &format!("{p}/Phaser"), false);
    check::<Reverb>("Reverb", &format!("{p}/Reverb"), false);
    check::<Sympathetic>("Sympathetic", &format!("{p}/Sympathetic"), false);
    check::<Reverse>("Reverse", &format!("{p}/Reverse"), false);
}

fn setup(insertion: bool) -> (SynthT, AbsTime, EffectMgr) {
    let synth = SynthT::default();
    let time = AbsTime::from_synth(&synth);
    let m = EffectMgr::new(&synth, insertion);
    (synth, time, m)
}

#[test]
fn efftype_switches_the_child() {
    let (synth, time, mut m) = setup(true);
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    assert!(m.get_path("Alienwah/Pfreq").is_none());

    assert!(m.set_path("efftype", Value::S("Alienwah".into()), &ctx));
    assert_eq!(m.nefx, EFX_ALIENWAH);
    assert_eq!(m.get_path("efftype"), Some(Value::I(EFX_ALIENWAH)));
    assert!(m.get_path("Alienwah/Pfreq").is_some());
    assert!(m.get_path("Echo/Pdelay").is_none());

    assert!(m.set_path("efftype", Value::I(EFX_ECHO), &ctx));
    assert!(m.get_path("Alienwah/Pfreq").is_none());
    assert!(!m.set_path("Alienwah/Pfreq", Value::I(10), &ctx));
    assert!(m.get_path("Echo/Pdelay").is_some());

    // Not limited: a number naming no effect empties the slot.
    m.set_path("efftype", Value::I(42), &ctx);
    assert_eq!(m.nefx, 42);
    assert!(m.efx.is_none());
    assert!(m.get_path("Echo/Pdelay").is_none());
}

#[test]
fn effect_parameters_go_through_changepar() {
    let (synth, time, mut m) = setup(true);
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    m.set_path("efftype", Value::I(EFX_ALIENWAH), &ctx);

    m.set_path("Alienwah/Pfreq", Value::I(99), &ctx);
    assert_eq!(m.efx.as_ref().unwrap().getpar(2), 99);
    assert_eq!(m.get_path("parameter2"), Some(Value::I(99)));
    // Through the manager: the same parameter.
    m.set_path("parameter2", Value::I(17), &ctx);
    assert_eq!(m.get_path("Alienwah/Pfreq"), Some(Value::I(17)));
    // No range check: the int becomes an unsigned char.
    m.set_path("Alienwah/Pdepth", Value::I(300), &ctx);
    assert_eq!(m.efx.as_ref().unwrap().getpar(6), 300u32 as u8);
    // Options by name and by number.
    m.set_path("Alienwah/PLFOtype", Value::S("triangle".into()), &ctx);
    assert_eq!(m.efx.as_ref().unwrap().getpar(4), 1);
    m.set_path("Alienwah/PLFOtype", Value::I(0), &ctx);
    assert_eq!(m.get_path("Alienwah/PLFOtype"), Some(Value::I(0)));

    // Toggles are 0/127.
    m.set_path("efftype", Value::S("Phaser".into()), &ctx);
    assert_eq!(m.nefx, EFX_PHASER);
    m.set_path("Phaser/Phyper", Value::T(true), &ctx);
    assert_eq!(m.get_path("Phaser/Phyper"), Some(Value::T(true)));
    assert_eq!(m.efx.as_ref().unwrap().getpar(12), 1); // Phaser stores min(value, 1)
    // parameter#: T is 127, F is 0.
    m.set_path("parameter12", Value::F(0.0), &ctx);
    m.set_path("parameter12", Value::T(false), &ctx);
    assert_eq!(m.get_path("Phaser/Phyper"), Some(Value::T(false)));
    // rParamPhaser: Poffset is its own field; Plrcross reads the signed char.
    m.set_path("Phaser/Poffset", Value::I(77), &ctx);
    assert_eq!(m.get_path("Phaser/Poffset"), Some(Value::I(77)));
    m.set_path("Phaser/Plrcross", Value::I(200), &ctx);
    assert_eq!(m.get_path("Phaser/Plrcross"), Some(Value::I(200u8 as i8 as i32)));
}

#[test]
fn eq_bands() {
    let (synth, time, mut m) = setup(true);
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    m.set_path("efftype", Value::I(EFX_EQ), &ctx);
    m.set_path("EQ/filter3/Ptype", Value::S("peak".into()), &ctx);
    m.set_path("EQ/filter3/Pstages", Value::I(9), &ctx);
    let e = m.efx.as_ref().unwrap();
    assert_eq!(e.getpar(10 + 3 * 5), 7);
    // EQ clamps the stored stages itself.
    assert_eq!(e.getpar(10 + 3 * 5 + 4), 4);
    assert_eq!(m.get_path("EQ/filter3/Ptype"), Some(Value::I(7)));
    assert_eq!(m.get_path("parameter25"), Some(Value::I(7)));
    assert!(m.get_path("EQ/filter8/Ptype").is_none());
}

#[test]
fn preset_ports() {
    let (synth, time, mut m) = setup(false);
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    m.set_path("efftype", Value::S("Echo".into()), &ctx);
    // The manager's preset: changepresetrt.
    m.set_path("preset", Value::I(4), &ctx);
    assert_eq!(m.get_path("preset"), Some(Value::I(4)));
    assert_eq!(m.get_path("Echo/preset"), Some(Value::I(4)));
    let canyon_delay = m.get_path("Echo/Pdelay");
    // The effect's own: setpreset, which clamps to its presets.
    m.set_path("Echo/preset", Value::I(100), &ctx);
    assert_eq!(m.get_path("preset"), Some(Value::I(8)));
    m.set_path("Echo/preset", Value::S("Canyon".into()), &ctx); // `::i` only
    assert_eq!(m.get_path("preset"), Some(Value::I(8)));
    m.set_path("Echo/preset", Value::I(4), &ctx);
    assert_eq!(m.get_path("Echo/Pdelay"), canyon_delay);
}

#[test]
fn numerator_and_denominator() {
    let (synth, mut time, mut m) = setup(true);
    time.tempo = 120;
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    // Without an effect nothing but the fields changes (Zyn crashes).
    m.set_path("numerator", Value::I(1), &ctx);
    assert_eq!(m.get_path("numerator"), Some(Value::I(1)));

    m.set_path("efftype", Value::S("Echo".into()), &ctx);
    // changeeffectrt with numerator 1/4 at 120 BPM: roundf(20320/120 * 1/4)
    assert_eq!(m.get_path("Echo/Pdelay"), Some(Value::I(42)));
    m.set_path("denominator", Value::I(8), &ctx);
    // speedfactor 8/4 = 2, delay 0.25 s -> (unsigned char)(0.25*128/4) - 1
    assert_eq!(m.efx.as_ref().unwrap().base().speedfactor, 2.0);
    assert_eq!(m.get_path("Echo/Pdelay"), Some(Value::I(7)));
    // Out of range values are ignored, not limited.
    m.set_path("denominator", Value::I(0), &ctx);
    assert_eq!(m.get_path("denominator"), Some(Value::I(8)));
    m.set_path("numerator", Value::I(-1), &ctx);
    assert_eq!(m.get_path("numerator"), Some(Value::I(1)));
    m.set_path("numerator", Value::I(0), &ctx);
    assert_eq!(m.efx.as_ref().unwrap().base().speedfactor, 0.0);

    // An LFO effect gets a frequency: 120 * 60 * (4/4) Hz inverted.
    m.set_path("efftype", Value::I(EFX_ALIENWAH), &ctx);
    m.set_path("denominator", Value::I(4), &ctx);
    m.set_path("numerator", Value::I(1), &ctx);
    let freq = 120.0f32 * 60.0;
    let want = ((freq / 0.03 + 1.0).ln() / ferrozyn_engine::globals::LOG_2 * 12.7).round() as i32 as u8;
    assert_eq!(m.get_path("Alienwah/Pfreq"), Some(Value::I(want as i32)));
}

#[test]
fn filterpars_reach_the_live_dynamic_filter() {
    let (synth, time, mut m) = setup(true);
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    m.set_path("efftype", Value::I(EFX_DYNAMICFILTER), &ctx);
    // The DynamicFilter holds the live copy; the port's child is that one.
    let live: *const _ = m.efx.as_mut().unwrap().filterpars().unwrap();
    let node = std::ptr::from_ref(m.filterpars_ref());
    assert_eq!(live, node);
    m.filterpars_mut().Pstages = 3;
    assert_eq!(m.efx.as_mut().unwrap().filterpars().unwrap().Pstages, 3);
    // Without a DynamicFilter it is the manager's own, kept across switches.
    m.set_path("efftype", Value::I(EFX_ECHO), &ctx);
    assert_eq!(m.filterpars_ref().Pstages, 3);
}

#[test]
fn sympathetic_freqs() {
    let (synth, time, mut m) = setup(true);
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    m.set_path("efftype", Value::S("Sympathetic".into()), &ctx);
    m.set_path("Sympathetic/freqs5", Value::F(10.0), &ctx);
    assert_eq!(m.get_path("Sympathetic/freqs5"), Some(Value::F(27.5)));
    m.set_path("Sympathetic/freqs87", Value::F(440.0), &ctx);
    assert_eq!(m.get_path("Sympathetic/freqs87"), Some(Value::F(440.0)));
    assert!(m.get_path("Sympathetic/freqs88").is_none());
}

#[test]
fn insertion_and_system_volume() {
    // Same port, different effect of the write: Reverb's wet level follows
    // the insertion flag the effect was made with.
    for ins in [true, false] {
        let (synth, time, mut m) = setup(ins);
        let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
        m.set_path("efftype", Value::S("Reverb".into()), &ctx);
        m.set_path("Pvolume", Value::I(100), &ctx);
        assert_eq!(m.get_path("Reverb/Pvolume"), Some(Value::I(100)));
        let b = m.efx.as_ref().unwrap().base();
        if ins {
            assert_eq!(b.volume, b.outvolume);
        } else {
            assert_eq!(b.volume, 1.0);
        }
    }
}

#[test]
fn whole_mgr_paths_from_master() {
    use ferrozyn_engine::misc::master::Master;
    let synth = SynthT::default();
    let mut master = Master::new(synth.clone());
    let time = AbsTime::from_synth(&synth);
    let ctx = Ctx { time: Some(&time), synth: Some(&synth) };
    assert!(master.set_path("/sysefx1/efftype", Value::S("Chorus".into()), &ctx));
    assert!(master.set_path("/sysefx1/Chorus/Pdepth", Value::I(33), &ctx));
    assert_eq!(master.sysefx[1].efx.as_ref().unwrap().getpar(6), 33);
    assert!(master.set_path("/part2/partefx1/efftype", Value::I(EFX_ECHO), &ctx));
    assert!(master.set_path("/part2/partefx1/Echo/Pfb", Value::I(12), &ctx));
    assert_eq!(master.get_path("/part2/partefx1/parameter5"), Some(Value::I(12)));
}
