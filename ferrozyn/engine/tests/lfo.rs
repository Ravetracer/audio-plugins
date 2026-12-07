//! `LFO` against the C++ (`fixtures/envlfo/lfo.txt`), with the generator
//! seeded the same way so the random draws match.

mod envlfo_util;

use envlfo_util::*;
use ferrozyn_engine::synth::lfo::LFO;
use ferrozyn_engine::time::AbsTime;
use ferrozyn_engine::util::{prng, sprng, with_prng, PrngState};

#[test]
fn lfo_matches_cpp() {
    let text = fixture("lfo.txt");
    let all = cases(&text);
    assert!(all.len() >= 24);
    for (spec, lines) in &all {
        let toks = parse_spec(spec);
        let bs: i32 = get(&toks, "bs", "256").parse().unwrap();
        let sr: i32 = get(&toks, "sr", "44100").parse().unwrap();
        let mut time = AbsTime::new(bs as f32 / sr as f32, bs);
        time.tempo = get(&toks, "tempo", "120").parse().unwrap();
        let t0: i32 = get(&toks, "t0", "0").parse().unwrap();
        for _ in 0..t0 {
            time.tick_frame();
        }
        let mut p = make_lfo(&toks);
        let amp = get(&toks, "fn", "lfo") == "amp";
        let n: i32 = get(&toks, "n", "100").parse().unwrap();
        let rel: i32 = get(&toks, "rel", "-1").parse().unwrap();
        let base: f32 = get(&toks, "base", "440").parse().unwrap();

        let mut state = PrngState(0);
        let (got, end_state) = with_prng(&mut state, || {
            sprng(get(&toks, "seed", "1").parse().unwrap());
            let mut lfo = LFO::new(&p, base, &time);
            let mut got = Vec::new();
            for i in 0..n {
                for (k, v) in &toks {
                    let a: Vec<&str> = v.split(':').collect();
                    if k == "tempochg" && a[0].parse::<i32>().unwrap() == i {
                        time.tempo = a[1].parse().unwrap();
                    } else if k == "chg" && a[0].parse::<i32>().unwrap() == i {
                        set_lfo(&mut p, a[1], a[2]);
                        p.changed(&time);
                    }
                }
                if i == rel {
                    lfo.releasekey(&p, &time);
                }
                got.push(if amp { lfo.amplfoout(&p, &time) } else { lfo.lfoout(&p, &time) });
                time.tick_frame();
            }
            // the generator state: prng() advances it, so compare the next draw
            (got, prng())
        });
        let want = hexes(line(lines, "out"));
        // Not bit-exact everywhere: powf/cosf/tan (libm), and the reference
        // is built with -ffast-math, which turns `RND`'s division into a
        // multiplication by the reciprocal and `x / 127 * 11` into
        // `x * (11 / 127)`: 1-ulp differences in random draws and
        // intensities. The outputs are cents, octaves or amplitude factors
        // of at most 2047: 2e-5 relative plus a small absolute margin for
        // values near zero. With frequency randomness the phase integrates
        // the 1-ulp differences of every random step factor and drifts
        // (5e-6 of a cycle after 200 blocks here), so those cases get 2e-4.
        let frnd = get(&toks, "frnd", "0") != "0";
        let tol = if frnd { 2e-4 } else { 1e-4 };
        compare(spec, &got, &want, tol, tol);
        // the same number of draws
        let mut cpp: u32 = line(lines, "prng").parse().unwrap();
        let expect_next = ferrozyn_engine::util::prng_r(&mut cpp) & 0x7fff_ffff;
        assert_eq!(end_state, expect_next, "{spec}: generator state");
    }
}
