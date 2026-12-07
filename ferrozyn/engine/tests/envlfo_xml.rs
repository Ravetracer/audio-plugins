//! XML round trips of `EnvelopeParams`, `LFOParams` and `Controller`
//! against files the C++ wrote (`xml_envelope.xml`, `xml_envelope_full.xml`,
//! `xml_lfo.xml`, `xml_controller.xml`) and hand-written files in the old
//! formats (`envelope_old.xml`: 2.4.1, integer times and the dB value
//! conversion; `lfo_old.xml`: 3.0.3, the 0..1 frequency and integer delay).
//! `xml_loaded.txt` holds what the C++ reads back from each.

mod envlfo_util;

use envlfo_util::*;
use ferrozyn_engine::params::controller::Controller;
use ferrozyn_engine::params::envelope_params::EnvelopeParams;
use ferrozyn_engine::params::lfo_params::LFOParams;
use ferrozyn_engine::xml::XmlWrapper;

fn specs(kind: &str) -> Vec<String> {
    fixture("xml_specs.txt")
        .lines()
        .filter_map(|l| l.strip_prefix(kind).map(|s| s.trim().to_string()))
        .collect()
}

fn load(name: &str) -> XmlWrapper {
    let mut x = XmlWrapper::new();
    x.put_xml_data(&fixture(name)).unwrap();
    x
}

/// Our document, normalised the same way as the C++ one.
fn normalised(x: &XmlWrapper) -> String {
    let mut y = XmlWrapper::new();
    y.put_xml_data(&x.get_xml_data()).unwrap();
    y.get_xml_data()
}

/// The lines of `xml_loaded.txt` for one file: (branch id, rest).
fn loaded(file: &str) -> Vec<(i32, String)> {
    fixture("xml_loaded.txt")
        .lines()
        .filter_map(|l| {
            let rest = l.strip_prefix(file)?.strip_prefix(' ')?;
            let (id, rest) = rest.split_once(' ').unwrap();
            Some((id.parse().unwrap(), rest.to_string()))
        })
        .collect()
}

fn env_fields(p: &EnvelopeParams) -> String {
    let h = |f: f32| format!("{:08x}", f.to_bits());
    let mut s = format!(
        "fields {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
        p.Pfreemode as i32,
        p.Penvpoints,
        p.Penvsustain,
        p.Penvstretch,
        p.Pforcedrelease as i32,
        p.Plinearenvelope as i32,
        p.Prepeating as i32,
        h(p.A_dt),
        h(p.D_dt),
        h(p.R_dt),
        p.PA_val,
        p.PD_val,
        p.PS_val,
        p.PR_val,
        p.Envmode as i32
    );
    for v in p.envdt {
        s += &format!(" {}", h(v));
    }
    for v in p.Penvval {
        s += &format!(" {v}");
    }
    s
}

#[test]
fn envelope_params_xml() {
    let specs = specs("env");
    assert_eq!(specs.len(), 13);
    for (file, minimal) in [("xml_envelope.xml", true), ("xml_envelope_full.xml", false)] {
        // writing
        let mut x = XmlWrapper::new();
        x.minimal = minimal;
        for (i, spec) in specs.iter().enumerate() {
            x.beginbranch_id("ENVELOPE", i as i32);
            make_env(&parse_spec(spec)).add2_xml(&mut x);
            x.endbranch();
        }
        let cpp = load(file);
        // only stored floats: bit-exact
        xml_eq(&normalised(&x), &cpp.get_xml_data(), file, 0.0);

        // reading
        let mut cpp = cpp;
        let want = loaded(file);
        assert_eq!(want.len(), specs.len());
        for (i, w) in want {
            let toks = parse_spec(&specs[i as usize]);
            let c: Vec<&str> = get(&toks, "ctor", "64,0").split(',').collect();
            let mut p = EnvelopeParams::new(c[0].parse().unwrap(), c[1] != "0");
            p.init(get(&toks, "loc", "0").parse().unwrap());
            assert!(cpp.enterbranch_id("ENVELOPE", i));
            p.getfrom_xml(&mut cpp);
            cpp.exitbranch();
            // dTREAL/dT127 and the version fix use powf/log2f: none of
            // that runs for files with real-valued times, so bit-exact.
            assert_eq!(env_fields(&p), w, "{file} {i}");
        }
    }
}

#[test]
fn envelope_params_old_format() {
    let mut x = load("envelope_old.xml");
    let locs = [0, 2, 0, 3, 1];
    let want = loaded("envelope_old.xml");
    assert_eq!(want.len(), 5);
    for (i, w) in want {
        let mut p = EnvelopeParams::new(64, true);
        p.init(locs[i as usize]);
        assert!(x.enterbranch_id("ENVELOPE", i));
        p.getfrom_xml(&mut x);
        x.exitbranch();
        // The integer times go through dTREAL (powf), which may differ in
        // the last bits (libm, -ffast-math): compare those within 1e-6;
        // everything else (the version-fixed values included) exactly.
        let got = env_fields(&p);
        let (g, w): (Vec<&str>, Vec<&str>) = (got.split(' ').collect(), w.split(' ').collect());
        assert_eq!(g.len(), w.len());
        for (n, (a, b)) in g.iter().zip(&w).enumerate() {
            let is_time = (8..=10).contains(&n) || (16..16 + 40).contains(&n);
            if is_time {
                compare(&format!("old {i} field {n}"), &[hexf(a)], &[hexf(b)], 1e-6, 0.0);
            } else {
                assert_eq!(a, b, "envelope_old.xml {i}: field {n}");
            }
        }
    }
}

fn lfo_fields(p: &LFOParams) -> (Vec<f32>, Vec<i32>) {
    (
        vec![p.freq, p.delay, p.fadein, p.fadeout],
        vec![
            p.Pintensity as i32,
            p.Pstartphase as i32,
            p.Pcutoff as i32,
            p.PLFOtype as i32,
            p.Prandomness as i32,
            p.Pfreqrand as i32,
            p.Pcontinous as i32,
            p.numerator,
            p.denominator,
            p.Pstretch as i32,
        ],
    )
}

fn parse_lfo_fields(s: &str) -> (Vec<f32>, Vec<i32>) {
    let t: Vec<&str> = s.split_whitespace().collect();
    assert_eq!(t[0], "lfo");
    let i = |n: usize| t[n].parse::<i32>().unwrap();
    (
        vec![hexf(t[1]), hexf(t[8]), hexf(t[9]), hexf(t[10])],
        vec![i(2), i(3), i(4), i(5), i(6), i(7), i(11), i(12), i(13), i(14)],
    )
}

#[test]
fn lfo_params_xml() {
    let specs = specs("lfo");
    assert_eq!(specs.len(), 8);
    let mut x = XmlWrapper::new();
    for (i, spec) in specs.iter().enumerate() {
        x.beginbranch_id("LFO", i as i32);
        make_lfo(&parse_spec(spec)).add2_xml(&mut x);
        x.endbranch();
    }
    xml_eq(&normalised(&x), &load("xml_lfo.xml").get_xml_data(), "xml_lfo.xml", 0.0);

    for file in ["xml_lfo.xml", "lfo_old.xml"] {
        let mut cpp = load(file);
        let want = loaded(file);
        assert_eq!(want.len(), if file == "lfo_old.xml" { 3 } else { 8 });
        for (i, w) in want {
            let mut p = LFOParams::new_loc(if i < 6 { i } else { 1 });
            assert!(cpp.enterbranch_id("LFO", i));
            p.getfrom_xml(&mut cpp);
            cpp.exitbranch();
            let (gf, gi) = lfo_fields(&p);
            let (wf, wi) = parse_lfo_fields(&w);
            assert_eq!(gi, wi, "{file} {i}");
            // the old 0..1 frequency goes through powf (libm)
            compare(&format!("{file} {i}"), &gf, &wf, 1e-6, 0.0);
        }
    }
}

fn ctl_fields(c: &Controller) -> Vec<i32> {
    vec![
        c.pitchwheel.bendrange as i32,
        c.pitchwheel.bendrange_down as i32,
        c.pitchwheel.is_split as i32,
        c.expression.receive as i32,
        c.panning.depth as i32,
        c.filtercutoff.depth as i32,
        c.filterq.depth as i32,
        c.bandwidth.depth as i32,
        c.modwheel.depth as i32,
        c.modwheel.exponential as i32,
        c.fmamp.receive as i32,
        c.volume.receive as i32,
        c.sustain.receive as i32,
        c.portamento.receive as i32,
        c.portamento.automode as i32,
        c.portamento.time as i32,
        c.portamento.pitchthresh as i32,
        c.portamento.pitchthreshtype as i32,
        c.portamento.portamento as i32,
        c.portamento.updowntimestretch as i32,
        c.portamento.proportional as i32,
        c.portamento.propRate as i32,
        c.portamento.propDepth as i32,
        c.resonancecenter.depth as i32,
        c.resonancebandwidth.depth as i32,
    ]
}

#[test]
fn controller_xml() {
    let specs = specs("ctl");
    assert_eq!(specs.len(), 2);
    let mut x = XmlWrapper::new();
    for (i, spec) in specs.iter().enumerate() {
        let mut c = Controller::new();
        apply_ctl(&mut c, &parse_spec(spec));
        x.beginbranch_id("CONTROLLER", i as i32);
        c.add2_xml(&mut x);
        x.endbranch();
    }
    let mut cpp = load("xml_controller.xml");
    xml_eq(&normalised(&x), &cpp.get_xml_data(), "xml_controller.xml", 0.0);

    for (i, w) in loaded("xml_controller.xml") {
        let mut c = Controller::new();
        assert!(cpp.enterbranch_id("CONTROLLER", i));
        c.getfrom_xml(&mut cpp);
        cpp.exitbranch();
        let w: Vec<i32> =
            w.strip_prefix("ctl ").unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
        assert_eq!(ctl_fields(&c), w, "xml_controller.xml {i}");
    }
}
