//! Distortion, EQ, DynamicFilter, Sympathetic and Reverse against the
//! original C++ (`tools/reference/dump_effects_b.cpp`).
//!
//! Every case in `fixtures/effects_b/cases.txt` builds the effect the way the
//! EffectMgr does (preset 0, then `setpreset`), applies parameter changes,
//! runs a deterministic test signal through it block by block, and compares
//! the decimated output, the parameters read back, the output volumes and
//! (EQ) the frequency response with the C++ run.

#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;
use std::path::PathBuf;

use ferrozyn_engine::dsp::analog_filter::AnalogFilter;
use ferrozyn_engine::effects::distortion::Distortion;
use ferrozyn_engine::effects::dynamic_filter::DynamicFilter;
use ferrozyn_engine::effects::eq::EQ;
use ferrozyn_engine::effects::reverse::Reverse;
use ferrozyn_engine::effects::sympathetic::Sympathetic;
use ferrozyn_engine::effects::{Effect, EffectParams};
use ferrozyn_engine::misc::wave_shape_smps::wave_shape_smps;
use ferrozyn_engine::params::presets::{dynfilter_0, in_effect};
use ferrozyn_engine::params::FilterParams;
use ferrozyn_engine::time::AbsTime;
use ferrozyn_engine::util::{with_prng, PrngState};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/effects_b").join(name)
}

struct Op {
    block: i32,
    op: String,
    a: String,
    b: String,
}

struct Case {
    name: String,
    kv: HashMap<String, String>,
    pars: Vec<(i32, u8)>,
    ops: Vec<Op>,
}

impl Case {
    fn get(&self, k: &str, d: f32) -> f32 {
        self.kv.get(k).map(|v| v.parse().unwrap()).unwrap_or(d)
    }
    fn geti(&self, k: &str, d: i64) -> i64 {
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
        let mut c = Case { name, kv: HashMap::new(), pars: Vec::new(), ops: Vec::new() };
        for tok in toks {
            let (k, v) = tok.split_once('=').unwrap();
            let p: Vec<&str> = v.split(':').collect();
            match k {
                "at" => c.ops.push(Op {
                    block: p[0].parse().unwrap(),
                    op: p[1].to_string(),
                    a: p.get(2).unwrap_or(&"").to_string(),
                    b: p.get(3).unwrap_or(&"").to_string(),
                }),
                "par" => c.pars.push((p[0].parse().unwrap(), p[1].parse::<i32>().unwrap() as u8)),
                _ => {
                    c.kv.insert(k.to_string(), v.to_string());
                }
            }
        }
        cases.push(c);
    }
    cases
}

/// The test signal of the dump program.
struct Signal {
    noise: u32,
    n: i64,
    per: i64,
    blen: i64,
}

impl Signal {
    fn next(&mut self) -> (f32, f32) {
        let m = self.n % self.per;
        self.noise = self.noise.wrapping_mul(1664525).wrapping_add(1013904223);
        let nz = (self.noise >> 9) as f32 * (1.0 / 4194304.0) - 1.0;
        let (mut l, mut r) = (0.0f32, 0.0f32);
        if m == 0 {
            l = 1.0;
            r = 0.7;
        }
        if m < self.blen {
            let mut e = 1.0 - m as f32 / self.blen as f32;
            e *= e;
            let pl = ((m * 997) as u32) & 0xffff;
            let pr = ((m * 1301) as u32) & 0xffff;
            let tl = (pl as f32 * (1.0 / 32768.0) - 1.0).abs() * 2.0 - 1.0;
            let tr = (pr as f32 * (1.0 / 32768.0) - 1.0).abs() * 2.0 - 1.0;
            l += e * (0.5 * tl + 0.25 * nz);
            r += e * (0.5 * tr - 0.25 * nz);
        }
        self.n += 1;
        (l, r)
    }
}

enum Fx {
    Plain(Box<dyn Effect>),
    Rev(Box<Reverse>),
}

impl Fx {
    fn eff(&mut self) -> &mut dyn Effect {
        match self {
            Fx::Plain(e) => e.as_mut(),
            Fx::Rev(r) => r.as_mut(),
        }
    }
}

struct Result {
    out: Vec<f32>,
    pars: String,
}

fn run(c: &Case) -> Result {
    let sr = c.geti("sr", 48000) as u32;
    let bs = c.geti("bs", 256) as i32;
    let ins = c.geti("ins", 1) != 0;
    let prot = c.geti("prot", 0) != 0;
    let blocks = c.geti("blocks", 100) as i32;
    let dec = c.geti("dec", 16);
    let fxname = c.kv["fx"].as_str();

    let mut time = AbsTime::new(bs as f32 / sr as f32, bs);
    time.tempo = c.geti("tempo", 120) as u32;
    time.beats_per_bar = 4.0;
    time.beat_type = 4.0;
    time.playing = c.geti("playing", 0) != 0;
    time.bar = 1;
    time.beat = 1;
    time.tick = 0.0;
    let host = c.geti("host", 0);
    let mut host_samples: i64 = 0;

    let pars = EffectParams { insertion: ins, Ppreset: 0, srate: sr, bufsize: bs, filterprotect: prot };
    let mut fx = match fxname {
        "distortion" => Fx::Plain(Box::new(Distortion::new(&pars))),
        "eq" => Fx::Plain(Box::new(EQ::new(&pars))),
        "dynfilter" => {
            // EffectMgr: FilterParams(in_effect), relocated for effect 8
            let mut fp = FilterParams::new(in_effect);
            fp.update_loc(dynfilter_0);
            Fx::Plain(Box::new(DynamicFilter::new(&pars, fp)))
        }
        "sympathetic" => Fx::Plain(Box::new(Sympathetic::new(&pars))),
        "reverse" => Fx::Rev(Box::new(Reverse::new(&pars, &time))),
        _ => panic!("unknown fx {fxname}"),
    };
    if c.kv.contains_key("sf") {
        fx.eff().base_mut().speedfactor = c.get("sf", 0.0);
    }
    if c.kv.contains_key("preset") {
        fx.eff().setpreset(c.geti("preset", 0) as u8);
    }
    for &(n, v) in &c.pars {
        fx.eff().changepar(n, v);
    }

    let mut sig = Signal {
        noise: 12345,
        n: 0,
        per: c.geti("per", blocks as i64 * bs as i64),
        blen: c.geti("blen", 4096),
    };

    let n = bs as usize;
    let (mut inl, mut inr) = (vec![0.0f32; n], vec![0.0f32; n]);
    let (mut outl, mut outr) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut out = Vec::new();
    for b in 0..blocks {
        for o in c.ops.iter().filter(|o| o.block == b) {
            match o.op.as_str() {
                "par" => fx.eff().changepar(o.a.parse().unwrap(), o.b.parse::<i32>().unwrap() as u8),
                "preset" => fx.eff().setpreset(o.a.parse().unwrap()),
                "cleanup" => fx.eff().cleanup(),
                "noteon" => match &mut fx {
                    Fx::Rev(r) => r.update(),
                    _ => panic!("noteon on a non-Reverse"),
                },
                "play" => time.playing = o.a.parse::<i32>().unwrap() != 0,
                "sf" => fx.eff().base_mut().speedfactor = o.a.parse().unwrap(),
                "tempo" => time.tempo = o.a.parse().unwrap(),
                "fpfreq" => {
                    let fp = fx.eff().filterpars().unwrap();
                    fp.basefreq = o.a.parse().unwrap();
                    fp.changed = true;
                }
                "fpq" => {
                    let fp = fx.eff().filterpars().unwrap();
                    fp.baseq = o.a.parse().unwrap();
                    fp.changed = true;
                }
                op => panic!("unknown op {op}"),
            }
        }
        // the dump's host clock
        if host > 0 && time.playing {
            if host_samples % host == 0 {
                let ticks = host_samples as f64 * time.tempo as f64 / 60.0 * time.ppq as f64 / sr as f64;
                let beats = (ticks / time.ppq as f64).floor() as i64;
                time.tick = (ticks - beats as f64 * time.ppq as f64) as f32;
                time.beat = (beats % 4) as i32 + 1;
                time.bar = (beats / 4) as i32 + 1;
            }
            host_samples += bs as i64;
        }
        for i in 0..n {
            (inl[i], inr[i]) = sig.next();
        }
        fx.eff().out(&inl, &inr, &mut outl, &mut outr, &time);
        for i in 0..n {
            if (b as i64 * bs as i64 + i as i64) % dec == 0 {
                out.push(outl[i]);
                out.push(outr[i]);
            }
        }
        time.tick_frame();
    }

    let e = fx.eff();
    let mut p = c.name.clone();
    for n in 0..50 {
        p += &format!(" {}", e.getpar(n));
    }
    p += &format!(" | {:08x} {:08x}", e.base().outvolume.to_bits(), e.base().volume.to_bits());
    if fxname == "eq" {
        p += " |";
        for fr in [20.0f32, 100.0, 440.0, 1000.0, 3000.0, 10000.0, 18000.0] {
            p += &format!(" {:08x}", e.getfreqresponse(fr).to_bits());
        }
    }
    Result { out, pars: p }
}

fn read_f32(name: &str) -> Vec<f32> {
    let bytes = std::fs::read(fixture(name)).unwrap();
    bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// Max abs difference and the difference's RMS relative to the reference
/// (dB; -inf when exact).
fn compare(got: &[f32], want: &[f32]) -> (f32, f64, usize) {
    assert_eq!(got.len(), want.len());
    let mut maxd = 0.0f32;
    let (mut e, mut s) = (0.0f64, 0.0f64);
    let mut differ = 0;
    for (g, w) in got.iter().zip(want) {
        if g.to_bits() != w.to_bits() {
            differ += 1;
        }
        let d = (g - w).abs();
        if d > maxd || d.is_nan() {
            maxd = d;
        }
        e += (d as f64) * (d as f64);
        s += (*w as f64) * (*w as f64);
    }
    let rel = if e == 0.0 { f64::NEG_INFINITY } else { 10.0 * (e / s.max(1e-30)).log10() };
    (maxd, rel, differ)
}

/// Cases that are not bit-exact, with the bound their relative error must
/// stay under (dB) and the cause. Every other case must be bit-exact or
/// below -100 dB.
///
/// - `WS`: `misc::wave_shape_smps` (see `waveshape_matches_reference`). The
///   reference vectorises the loops of shaper types 1, 2, 4, 6, 14 and 15 and
///   calls glibc's libmvec there (`_ZGVbN4v_atanf`, `sinf`, `asinf`, `expf`,
///   `_ZGVbN4vv_powf`), whose results differ from scalar libm in the last
///   bit; the port calls scalar libm. Every Distortion case that is not exact
///   uses one of those types (all are below -100 dB but this one, a zigzag
///   preset whose filters lift the difference).
///
/// The remaining small differences elsewhere come from libm as well: the
/// state variable filter (`dyn_p1`, -139 dB), and Reverse's read one past
/// its ring buffer (`rev_*`, denormal level, see `dsp/reverter.rs`).
const KNOWN: &[(&str, f64, &str)] = &[("dist_p2", -98.0, "WS")];

#[test]
fn effects_b_match_reference() {
    let ref_pars: HashMap<String, String> = std::fs::read_to_string(fixture("pars.txt"))
        .unwrap()
        .lines()
        .map(|l| (l.split_whitespace().next().unwrap().to_string(), l.to_string()))
        .collect();

    let only = std::env::var("EFFECTS_B_CASE").ok();
    let mut failures = Vec::new();
    for c in read_cases().iter() {
        if only.as_deref().is_some_and(|o| o != c.name) {
            continue;
        }
        let mut st = PrngState(c.geti("seed", 1) as u32);
        let r = with_prng(&mut st, || run(c));
        let want = read_f32(&format!("{}.f32", c.name));
        let (maxd, rel, differ) = compare(&r.out, &want);

        let known = KNOWN.iter().find(|k| k.0 == c.name);

        // Parameters, volumes and the EQ response must match exactly.
        let pars_ok = ref_pars[&c.name] == r.pars;

        let bound = known.map_or(-100.0, |k| k.1);
        println!(
            "{:<20} max {:9.3e}  rel {:8.1} dB  differing {:5}/{:5}  pars {}{}",
            c.name,
            maxd,
            rel,
            differ,
            want.len(),
            if pars_ok { "ok" } else { "DIFFER" },
            known.map_or(String::new(), |k| format!("  [{}]", k.2)),
        );
        if std::env::var("EFFECTS_B_SEGMENTS").is_ok() {
            // Diagnostic: relative error per tenth of the run.
            let seg = want.len() / 10;
            for k in 0..10 {
                let (m, rr, d) = compare(&r.out[k * seg..(k + 1) * seg], &want[k * seg..(k + 1) * seg]);
                println!("    seg {k}: max {m:9.3e} rel {rr:8.1} dB differing {d}");
            }
        }
        if !pars_ok {
            println!("  want {}\n  got  {}", ref_pars[&c.name], r.pars);
        }
        if !pars_ok || maxd.is_nan() || rel > bound {
            failures.push(c.name.clone());
        }
    }
    assert!(failures.is_empty(), "cases off: {failures:?}");
}

/// `waveShapeSmps` on its own, every type over a ramp. Types 1, 2, 4, 6, 14
/// and 15 differ in the last bit where the reference uses libmvec (`WS`
/// above; worst set -137.6 dB, type 6 at drive 90); all others are exact.
#[test]
fn waveshape_matches_reference() {
    let want = read_f32("waveshape.f32");
    let mut got = Vec::new();
    for type_ in 1..=17u8 {
        for drive in [20u8, 90, 127] {
            for (offset, funcpar) in [(64u8, 32u8), (30, 100)] {
                let mut buf: Vec<f32> = (0..64).map(|i| (i as f32 * (1.0 / 32.0) - 1.0) * 1.3).collect();
                wave_shape_smps(&mut buf, type_, drive, offset, funcpar);
                got.extend_from_slice(&buf);
            }
        }
    }
    let mut bad = Vec::new();
    for (k, (g, w)) in got.chunks(64).zip(want.chunks(64)).enumerate() {
        let (maxd, rel, differ) = compare(g, w);
        let (type_, drive, op) = (k / 6 + 1, [20, 90, 127][(k / 2) % 3], k % 2);
        if differ > 0 {
            println!("type {type_:2} drive {drive:3} set {op}: max {maxd:9.3e} rel {rel:8.1} dB differing {differ}/64");
        }
        let libmvec = matches!(type_, 1 | 2 | 4 | 6 | 14 | 15);
        if maxd.is_nan() || (!libmvec && differ > 0) || rel > -130.0 {
            bad.push(k);
        }
    }
    assert!(bad.is_empty(), "waveshaper sets off: {bad:?}");
}

/// `AnalogFilter::computeCoeff` (shared module) over a grid of types,
/// frequencies, Q, gains and stages, against the C++ build: bit-exact.
#[test]
fn analog_coeffs_vs_reference() {
    let want = read_f32("coeffs.f32");
    let mut k = 0;
    let mut worst = [0.0f64; 9];
    let mut differ = [0usize; 9];
    for fs in [44100.0f32, 48000.0] {
        for type_ in 0..9 {
            for f in [30.0f32, 98.3, 1000.0, 9000.0] {
                for q in [0.3f32, 1.0, 7.5] {
                    for g in [1.0f32, 20.5] {
                        for st in [0, 2] {
                            let mut order = 0;
                            let c = AnalogFilter::computeCoeff(type_, f, q, st, g, fs, &mut order);
                            let got = [c.c[0], c.c[1], c.c[2], c.d[1], c.d[2]];
                            for (g, w) in got.iter().zip(&want[k..k + 5]) {
                                if g.to_bits() != w.to_bits() {
                                    differ[type_ as usize] += 1;
                                    let ulps = (g.to_bits() as i64 - w.to_bits() as i64).unsigned_abs() as f64;
                                    worst[type_ as usize] = worst[type_ as usize].max(ulps);
                                }
                            }
                            k += 5;
                        }
                    }
                }
            }
        }
    }
    for t in 0..9 {
        println!("type {t}: differing {:3}/480  worst {} ulp", differ[t], worst[t]);
    }
    assert!(differ.iter().all(|&d| d == 0), "coefficients off (worst ulp per type): {worst:?}");
}
