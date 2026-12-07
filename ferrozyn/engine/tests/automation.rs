//! The automation manager (`rtosc::AutomationMgr`) through the master's
//! `automate/` ports, MIDI and XML. The values written are worked out from
//! rtosc's arithmetic; the same cases were rendered against Zyn with
//! `--osc` and `--midi` and match.

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::ports::Value;

fn master() -> Master {
    Master::new(SynthT::default())
}

fn learn(m: &mut Master, path: &str) {
    assert!(m.set_port("/automate/learn-binding-new-slot", Value::S(path.into())));
}

fn bind(m: &mut Master, slot: usize, sub: usize, path: &str) {
    assert!(m.set_port(&format!("/automate/slot{slot}/param{sub}/path"), Value::S(path.into())));
}

fn slot(m: &mut Master, slot: usize, v: f32) {
    assert!(m.set_port(&format!("/automate/slot{slot}/value"), Value::F(v)));
}

#[test]
fn slot_value_maps_onto_the_range() {
    let mut m = master();
    learn(&mut m, "/part0/Pvolume");
    assert_eq!(m.get_port("/automate/slot0/param0/used"), Some(Value::T(true)));
    assert_eq!(m.get_port("/automate/slot0/learning"), Some(Value::I(1)));
    assert_eq!(m.get_port("/automate/active-slot"), Some(Value::I(0)));
    slot(&mut m, 0, 0.3); // 0.3 * 127 = 38.1
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(38)));
    assert_eq!(m.get_port("/automate/slot0/value"), Some(Value::F(0.3)));

    // gain 50 %, offset -20 %: center 127 * 0.3 = 38.1, range 63.5
    m.set_port("/automate/slot0/param0/mapping/gain", Value::F(50.0));
    m.set_port("/automate/slot0/param0/mapping/offset", Value::F(-20.0));
    slot(&mut m, 0, 1.0); // 38.1 + 31.75
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(70)));
    slot(&mut m, 0, 0.0); // 38.1 - 31.75
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(6)));
}

#[test]
fn log_and_toggle_parameters() {
    let mut m = master();
    let freq = "/part0/kit0/adpars/GlobalPar/GlobalFilter/basefreq";
    let meta = m.port_meta(freq).expect("basefreq");
    assert!(meta.scale.unwrap().contains("log"));
    bind(&mut m, 0, 0, freq);
    slot(&mut m, 0, 0.5);
    let lo = meta.logmin.or(meta.min).unwrap();
    let want = (lo * meta.max.unwrap()).sqrt();
    let got = m.get_port(freq).unwrap().as_f() as f64;
    assert!((got / want - 1.0).abs() < 1e-5, "{got} vs {want}");

    bind(&mut m, 1, 0, "/part0/kit0/adpars/GlobalPar/PStereo");
    slot(&mut m, 1, 0.2);
    assert_eq!(m.get_port("/part0/kit0/adpars/GlobalPar/PStereo"), Some(Value::T(false)));
    slot(&mut m, 1, 0.7);
    assert_eq!(m.get_port("/part0/kit0/adpars/GlobalPar/PStereo"), Some(Value::T(true)));
}

#[test]
fn unlearnable_ports_are_refused() {
    let mut m = master();
    learn(&mut m, "/part0/no/such/port");
    learn(&mut m, "/automate/slot1/value");
    learn(&mut m, "/part0/Pname"); // a string: no bounds
    assert_eq!(m.get_port("/automate/slot0/param0/used"), Some(Value::T(false)));
    assert_eq!(m.automate.free_slot(), 0);
}

#[test]
fn a_cc_is_learned_then_drives_the_slot() {
    let mut m = master();
    learn(&mut m, "/part0/Pvolume");
    learn(&mut m, "/part0/Ppanning");
    assert_eq!(m.get_port("/automate/slot1/learning"), Some(Value::I(2)));
    m.set_controller(0, 20, 10);
    assert_eq!(m.get_port("/automate/slot0/midi-cc"), Some(Value::I(20)));
    assert_eq!(m.get_port("/automate/slot1/learning"), Some(Value::I(1)));
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(10)));
    m.set_controller(2, 21, 127);
    assert_eq!(m.get_port("/automate/slot1/midi-cc"), Some(Value::I(2 * 128 + 21)));
    assert_eq!(m.get_port("/part0/Ppanning"), Some(Value::I(127)));
    m.set_controller(0, 20, 120);
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(120)));
    // Another channel is another controller.
    m.set_controller(1, 20, 0);
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(120)));
}

#[test]
fn nrpn_drives_a_bound_slot() {
    let mut m = master();
    bind(&mut m, 0, 0, "/part0/Pvolume");
    m.set_port("/automate/slot0/midi-nrpn", Value::I((1 << 7) + 2));
    for (cc, v) in [(99, 1), (98, 2), (6, 100), (38, 5)] {
        m.set_controller(0, cc, v);
    }
    // (100 << 7) + 5 = 12805 of 16383
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(99)));
}

#[test]
fn an_nrpn_select_is_learned_as_cc_0() {
    // The first CC of an NRPN has no complete number yet, so the learning
    // slot takes it as controller 0 on channel 0, as rtosc does.
    let mut m = master();
    learn(&mut m, "/part0/Pvolume");
    m.set_controller(0, 99, 1);
    assert_eq!(m.get_port("/automate/slot0/midi-cc"), Some(Value::I(0)));
    assert_eq!(m.get_port("/automate/slot0/midi-nrpn"), Some(Value::I(-1)));
}

#[test]
fn clearing() {
    let mut m = master();
    learn(&mut m, "/part0/Pvolume");
    m.set_port("/automate/slot0/name", Value::S("Vol".into()));
    m.set_port("/automate/slot0/clear", Value::I(0));
    assert_eq!(m.get_port("/automate/slot0/name"), Some(Value::S("Slot 1".into())));
    assert_eq!(m.get_port("/automate/slot0/param0/used"), Some(Value::T(false)));
    assert_eq!(m.automate.learn_queue_len, 0);
    // rtosc counts a slot that is not learning (-1) out of the queue too.
    m.set_port("/automate/clear", Value::I(0));
    assert_eq!(m.automate.learn_queue_len, -16);
}

#[test]
fn bindings_survive_a_save_load_round_trip() {
    let mut m = master();
    learn(&mut m, "/part0/Pvolume");
    m.set_controller(0, 74, 64);
    m.set_port("/automate/learn-binding-same-slot", Value::S("/part0/Ppanning".into()));
    m.set_port("/automate/slot0/param1/mapping/gain", Value::F(-37.5));
    m.set_port("/automate/slot0/param1/mapping/offset", Value::F(1.0 / 3.0));
    m.set_port("/automate/slot0/name", Value::S("Two".into()));
    bind(&mut m, 4, 0, "/part0/kit0/adpars/GlobalPar/GlobalFilter/basefreq");
    let xml = m.get_all_data();

    let mut n = master();
    n.put_all_data(xml.as_bytes()).unwrap();
    for (a, b) in m.automate.slots.iter().zip(&n.automate.slots) {
        assert_eq!((a.used, a.midi_cc, &a.name), (b.used, b.midi_cc, &b.name));
        for (x, y) in a.automations.iter().zip(&b.automations) {
            assert_eq!((x.used, &x.param_path, x.param_type), (y.used, &y.param_path, y.param_type));
            if x.used {
                // `to_s` keeps six digits.
                assert!((x.map.offset - y.map.offset).abs() < 1e-6);
                assert_eq!((x.map.gain, x.map.control_scale), (y.map.gain, y.map.control_scale));
            }
        }
    }
    assert_eq!(n.get_all_data(), xml);
}

#[test]
fn loading_binds_at_the_first_free_index() {
    // `loadAutomation` creates each binding at the slot's first free index
    // but writes the stored gain and offset to the stored index.
    let mut m = master();
    bind(&mut m, 2, 0, "/part0/Pvolume");
    m.set_port("/automate/slot2/param0/mapping/gain", Value::F(40.0));
    let xml = m.get_all_data().replace("<automation id=\"0\">", "<automation id=\"3\">");
    let mut n = master();
    n.put_all_data(xml.as_bytes()).unwrap();
    let s = &n.automate.slots[2];
    assert_eq!(s.automations[0].param_path, "/part0/Pvolume");
    assert_eq!(s.automations[0].map.gain, 100.0);
    assert!(!s.automations[3].used);
    assert_eq!(s.automations[3].map.gain, 40.0);
}
