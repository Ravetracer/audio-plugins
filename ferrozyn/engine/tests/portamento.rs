//! `Portamento` glides against the C++ (`fixtures/envlfo/portamento.txt`).

mod envlfo_util;

use envlfo_util::*;
use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::params::controller::Controller;
use ferrozyn_engine::synth::portamento::Portamento;

#[test]
fn portamento_matches_cpp() {
    let text = fixture("portamento.txt");
    let all = cases(&text);
    assert!(all.len() >= 18);
    for (spec, lines) in &all {
        let toks = parse_spec(spec);
        let synth = SynthT::new(
            get(&toks, "sr", "44100").parse().unwrap(),
            get(&toks, "bs", "256").parse().unwrap(),
            1024,
        );
        let mut c = Controller::new();
        apply_ctl(&mut c, &toks);
        let f = |k: &str| get(&toks, k, "0").parse::<f32>().unwrap();
        let mut p = Portamento::new(
            &c,
            &synth,
            get(&toks, "running", "1") != "0",
            f("old"),
            f("oldp"),
            f("new"),
        );
        assert_eq!(p.active, line(lines, "active") == "1", "{spec}: active");
        let out: Vec<&str> = line(lines, "out").split_whitespace().collect();
        if !p.active {
            assert!(out.is_empty());
            continue;
        }
        let mut got = vec![p.freqdelta_log2];
        let mut want = vec![hexf(out[0])];
        let n: usize = get(&toks, "n", "10").parse().unwrap();
        for i in 0..n {
            p.update();
            got.push(p.freqdelta_log2);
            want.push(hexf(out[1 + 2 * i]));
            assert_eq!(p.active, out[2 + 2 * i] == "1", "{spec}: active after update {i}");
        }
        // The glide time goes through powf (libm, and -ffast-math in the
        // reference), so dx and every step after it can differ in the last
        // bits; the values are log2 frequency offsets: 1e-5 relative, 1e-7
        // absolute (0.0001 cent).
        compare(spec, &got, &want, 1e-5, 1e-7);
    }
}
