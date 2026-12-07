//! The filters against the original C++ (`tools/reference/dump_filters.cpp`).
//!
//! Every case in `fixtures/filters/cases.txt` builds its filter through
//! `Filter::generate` from a `FilterParams`, drives it block by block the way
//! ModFilter does (`setfreq_and_q` per block, parameter updates in between)
//! and compares the output with the C++ run.

#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;
use std::path::PathBuf;

use ferrozyn_engine::dsp::analog_filter::AnalogFilter;
use ferrozyn_engine::dsp::sv_filter::SVFilter;
use ferrozyn_engine::dsp::Filter;
use ferrozyn_engine::globals::{FF_MAX_FORMANTS, FF_MAX_VOWELS};
use ferrozyn_engine::params::presets::in_effect;
use ferrozyn_engine::params::FilterParams;
use ferrozyn_engine::util::{with_prng, PrngState};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/filters").join(name)
}

struct Case {
    name: String,
    kv: HashMap<String, String>,
    ops: Vec<(i32, String, f32)>,
    jumps: Vec<(i32, f32)>,
}

impl Case {
    fn get(&self, k: &str, d: f32) -> f32 {
        self.kv.get(k).map(|v| v.parse().unwrap()).unwrap_or(d)
    }
    fn geti(&self, k: &str, d: i32) -> i32 {
        self.kv.get(k).map(|v| v.parse().unwrap()).unwrap_or(d)
    }
}

fn read_cases() -> Vec<Case> {
    let text = std::fs::read_to_string(fixture("cases.txt")).unwrap();
    let mut cases = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut toks = line.split_whitespace();
        let name = toks.next().unwrap().to_string();
        let mut c = Case { name, kv: HashMap::new(), ops: Vec::new(), jumps: Vec::new() };
        for tok in toks {
            let (k, v) = tok.split_once('=').unwrap();
            match k {
                "at" => {
                    let p: Vec<&str> = v.split(':').collect();
                    c.ops.push((p[0].parse().unwrap(), p[1].to_string(), p[2].parse().unwrap()));
                }
                "jump" => {
                    let (b, f) = v.split_once(':').unwrap();
                    c.jumps.push((b.parse().unwrap(), f.parse().unwrap()));
                }
                _ => {
                    c.kv.insert(k.to_string(), v.to_string());
                }
            }
        }
        cases.push(c);
    }
    cases
}

/// What ModFilter's paramUpdate and the test's direct calls do.
fn apply_op(f: &mut Filter, op: &str, value: f32) {
    match (op, f) {
        ("setq", f) => f.setq(value),
        ("setgain", f) => f.setgain(value),
        ("settype", Filter::Analog(a)) => a.settype(value as i32),
        ("setstages", Filter::Analog(a)) => a.setstages(value as i32),
        ("settype", Filter::SV(s)) => s.settype(value as i32),
        ("setstages", Filter::SV(s)) => s.setstages(value as i32),
        ("settype", Filter::Moog(m)) => m.settype(value as u8),
        ("settype", Filter::Comb(c)) => c.settype(value as u8),
        ("sethpf", Filter::Comb(c)) => c.sethpf(value as u8),
        ("setlpf", Filter::Comb(c)) => c.setlpf(value as u8),
        (op, _) => panic!("bad op {op}"),
    }
}

fn run_case(idx: usize, c: &Case) -> Vec<f32> {
    let srate = c.geti("srate", 44100) as u32;
    let bufsize = c.geti("bufsize", 128);
    let blocks = c.geti("blocks", 8);

    let mut prng = PrngState(0x1234 + idx as u32);
    let mut pars = with_prng(&mut prng, || FilterParams::new(in_effect));
    pars.Pcategory = c.geti("cat", 0) as u8;
    pars.Ptype = c.geti("type", 0) as u8;
    pars.Pstages = c.geti("stages", 0) as u8;
    pars.baseq = c.get("q", pars.baseq);
    pars.gain = c.get("gain", 0.0);
    pars.Pnumformants = c.geti("nform", pars.Pnumformants as i32) as u8;
    pars.Pformantslowness = c.geti("slow", pars.Pformantslowness as i32) as u8;
    pars.Pvowelclearness = c.geti("clear", pars.Pvowelclearness as i32) as u8;
    pars.Psequencesize = c.geti("seqsize", pars.Psequencesize as i32) as u8;
    pars.Psequencestretch = c.geti("stretch", pars.Psequencestretch as i32) as u8;
    pars.Psequencereversed = c.geti("rev", 0) != 0;
    pars.Pcenterfreq = c.geti("center", pars.Pcenterfreq as i32) as u8;
    pars.Poctavesfreq = c.geti("octaves", pars.Poctavesfreq as i32) as u8;
    pars.Plpf = c.geti("lpf", pars.Plpf as i32) as u8;
    pars.Phpf = c.geti("hpf", pars.Phpf as i32) as u8;
    if c.geti("vpat", 0) != 0 {
        for j in 0..FF_MAX_VOWELS {
            for i in 0..FF_MAX_FORMANTS {
                pars.Pvowels[j].formants[i].amp = ((37 * j + 11 * i) % 128) as u8;
                pars.Pvowels[j].formants[i].q = ((23 * j + 7 * i + 20) % 128) as u8;
            }
        }
    }

    let mut filter = Filter::generate(&pars, srate, bufsize);
    assert_eq!(filter.category(), pars.Pcategory);

    let mut x: u32 = 0x9E37_79B9 ^ idx as u32;
    let mut freq = c.get("f0", 1000.0);
    let fmul = c.get("fmul", 1.0);
    let mut q = c.get("q0", 1.0);
    let qmul = c.get("qmul", 1.0);
    let only_freq = c.kv.get("mode").map(|m| m == "f").unwrap_or(false);

    let mut out = Vec::new();
    let mut buf = vec![0.0f32; bufsize as usize];
    for b in 0..blocks {
        for &(jb, jf) in &c.jumps {
            if jb == b {
                freq = jf;
            }
        }
        for (ob, op, v) in &c.ops {
            if *ob == b {
                apply_op(&mut filter, op, *v);
            }
        }
        if only_freq {
            filter.setfreq(freq);
        } else {
            filter.setfreq_and_q(freq, q);
        }
        freq *= fmul;
        q *= qmul;
        for s in buf.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *s = ((x >> 8) as f32 / 8_388_608.0 - 1.0) * 0.5;
        }
        filter.filterout(&mut buf);
        out.extend_from_slice(&buf);
    }
    out
}

fn read_f32(name: &str) -> Vec<f32> {
    let bytes = std::fs::read(fixture(name)).unwrap();
    bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// Largest difference relative to the reference's peak.
fn max_rel_diff(a: &[f32], b: &[f32]) -> (f32, f32) {
    assert_eq!(a.len(), b.len());
    let peak = b.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let diff = a.iter().zip(b).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    (diff, if peak > 0.0 { diff / peak } else { diff })
}

/// Output of every case against the C++ run.
///
/// Tolerances, relative to the case's peak output:
/// - analog: bit-exact. The port follows the reference's -ffast-math
///   coefficient arithmetic (`rcpps`/`rsqrtss` + one Newton step, through the
///   same instructions, so on x86-64 only) and its reassociated biquad sums.
/// - formant: 2e-6 (worst seen 8e-7, in `formant_filter.rs` itself; the
///   `AnalogFilter` band passes it runs are exact).
/// - state variable and moog: 2e-6 (libm `atanf`/`powf`/`cbrtf`/`expf`
///   last-bit differences; worst seen 5e-7).
/// - comb: 1e-6. Bit-identical at the time of writing; the port follows the
///   reference's reassociated delay-line position (see comb_filter.rs).
#[test]
fn filter_output_matches_cpp() {
    let cases = read_cases();
    assert!(cases.len() >= 40);
    let mut failures = Vec::new();
    let mut exact = 0;
    for (idx, c) in cases.iter().enumerate() {
        let got = run_case(idx, c);
        let want = read_f32(&format!("{}.f32", c.name));
        assert!(want.iter().all(|v| v.is_finite()), "{}: reference not finite", c.name);
        let (abs, rel) = max_rel_diff(&got, &want);
        let tol = match c.geti("cat", 0) {
            0 => 0.0,
            1..=3 => 2e-6,
            4 => 1e-6,
            _ => 1e-4,
        };
        if got == want {
            exact += 1;
        }
        println!("{:14} max abs diff {:e}  rel {:e}", c.name, abs, rel);
        if rel.is_nan() || rel > tol {
            let peak = want.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let first = got.iter().zip(&want).position(|(g, w)| (g - w).abs() > tol * peak).unwrap();
            failures.push(format!(
                "{}: rel diff {:e} > {:e}, first at sample {} (got {}, want {})",
                c.name, rel, tol, first, got[first], want[first]
            ));
        }
    }
    println!("{exact}/{} cases bit-identical", cases.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

fn hex(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).unwrap())
}

/// `AnalogFilter::computeCoeff`, `SVFilter::computeResponse` and
/// `AnalogFilter::H` over a grid.
///
/// `AnalogFilter::computeCoeff` and `H` must be bit-exact: they follow the
/// reference's -ffast-math arithmetic, including its `rcpps`/`rsqrtss` + one
/// Newton step (the same instructions, so this holds on x86-64).
/// `SVFilter::computeResponse` is not (libm `sinf`/`cosf`/`powf`/`expf`
/// last bits); a coefficient is compared relative to the largest coefficient
/// of its set, since the small ones are differences of nearly equal terms,
/// and the bound is 8 ulp of that.
#[test]
fn coefficients_match_cpp() {
    let text = std::fs::read_to_string(fixture("coeffs.txt")).unwrap();
    let mut worst: HashMap<&str, (f32, String)> = HashMap::new();
    let mut n = 0;
    let mut nexact = 0;
    for line in text.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        let (got, want): (Vec<f32>, Vec<f32>) = match t[0] {
            "an" => {
                let ty: i32 = t[1].parse().unwrap();
                let st: i32 = t[2].parse().unwrap();
                let mut order = -1;
                let c = AnalogFilter::computeCoeff(ty, hex(t[3]), hex(t[4]), st, hex(t[5]), 44100.0, &mut order);
                assert_eq!(order, t[6].parse::<i32>().unwrap(), "{line}");
                (vec![c.c[0], c.c[1], c.c[2], c.d[1], c.d[2]], t[7..12].iter().map(|s| hex(s)).collect())
            }
            "sv" => {
                let ty: i32 = t[1].parse().unwrap();
                let st: i32 = t[2].parse().unwrap();
                let r = SVFilter::computeResponse(ty, hex(t[3]), hex(t[4]), st, hex(t[5]), 48000.0);
                (vec![r.b[0], r.b[1], r.b[2], r.a[0], r.a[1], r.a[2]], t[6..12].iter().map(|s| hex(s)).collect())
            }
            "H" => {
                let ty: u8 = t[1].parse().unwrap();
                let st: u8 = t[2].parse().unwrap();
                let mut a = AnalogFilter::new(ty, 1000.0, 3.0, st, 44100, 128);
                a.setgain(6.0);
                (vec![a.H(hex(t[3]))], vec![hex(t[4])])
            }
            _ => panic!("{line}"),
        };
        n += 1;
        if got == want {
            nexact += 1;
        }
        let scale = want.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let scale = if t[0] == "H" { scale.max(1e-6) } else { scale.max(f32::MIN_POSITIVE) };
        let w = worst.entry(t[0]).or_insert((0.0, String::new()));
        for (g, wv) in got.iter().zip(&want) {
            let rel = (g - wv).abs() / scale;
            if rel > w.0 {
                *w = (rel, line.to_string());
            }
        }
    }
    println!("{nexact}/{n} coefficient sets bit-identical");
    for (k, (rel, line)) in &worst {
        println!("{k}: worst rel {rel:e} ({:.1} ulp) at {line}", rel / f32::EPSILON);
        let tol = if *k == "sv" { 8.0 * f32::EPSILON } else { 0.0 };
        assert!(*rel <= tol, "{k}: worst rel {rel:e} at {line}");
    }
}
