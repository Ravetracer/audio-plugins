//! `Envelope` against the C++ (`fixtures/envlfo/envelope.txt`, written by
//! `tools/reference/dump_envlfo.cpp`).

mod envlfo_util;

use envlfo_util::*;
use ferrozyn_engine::synth::envelope::Envelope;

#[test]
fn envelope_matches_cpp() {
    let text = fixture("envelope.txt");
    let all = cases(&text);
    assert!(all.len() >= 19);
    let mut inexact = 0;
    let mut total = 0;
    for (spec, lines) in &all {
        let toks = parse_spec(spec);
        let mut p = make_env(&toks);
        let bs: i32 = get(&toks, "bs", "256").parse().unwrap();
        let sr: i32 = get(&toks, "sr", "44100").parse().unwrap();
        let bdt = bs as f32 / sr as f32;
        let mut env = Envelope::new(&mut p, get(&toks, "base", "440").parse().unwrap(), bdt);
        let db = get(&toks, "fn", "env") == "db";
        let n: i32 = get(&toks, "n", "100").parse().unwrap();
        let rel: i32 = get(&toks, "rel", "-1").parse().unwrap();
        let fin: i32 = get(&toks, "fin", "-1").parse().unwrap();
        let mut got = Vec::new();
        for i in 0..n {
            if i == rel {
                env.releasekey();
            }
            if i == fin {
                env.force_finish();
            }
            got.push(if db { env.envout_db() } else { env.envout() });
        }
        let want = hexes(line(lines, "out"));
        // Not bit-exact: powf/log10f (libm) in the dB and frequency
        // conversions, and the reference is built with -ffast-math, which
        // may turn `x / c` into `x * (1/c)`. The values are amplitudes,
        // cents, octaves; 1e-5 relative is far below audibility.
        inexact += compare(spec, &got, &want, 1e-5, 1e-6);
        total += got.len();
        assert_eq!(env.finished(), line(lines, "finished") == "1", "{spec}: finished");
    }
    eprintln!("envelope: {inexact} of {total} values not bit-exact");
}
