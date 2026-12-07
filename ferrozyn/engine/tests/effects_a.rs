//! Reverb, Echo, Chorus, Phaser and Alienwah against the C++ effects
//! (`fixtures/effects_a/`, written by `tools/reference/dump_effects_a.cpp`).
//!
//! Every case runs the same input signal through the effect with the
//! generator seeded the same way, applies the same parameter changes at the
//! same blocks, and compares a decimated copy of the output, the energy of
//! every block, `getpar(0..16)`, `outvolume`, `volume` and the final
//! generator state.

use ferrozyn_engine::effects::alienwah::Alienwah;
use ferrozyn_engine::effects::chorus::Chorus;
use ferrozyn_engine::effects::echo::Echo;
use ferrozyn_engine::effects::phaser::Phaser;
use ferrozyn_engine::effects::reverb::Reverb;
use ferrozyn_engine::effects::{Effect, EffectParams};
use ferrozyn_engine::time::AbsTime;
use ferrozyn_engine::util::{sprng, with_prng, PrngState};
use std::collections::HashMap;

fn fixture_dir() -> String {
    std::env::var("FXA_DIR")
        .unwrap_or_else(|_| format!("{}/tests/fixtures/effects_a", env!("CARGO_MANIFEST_DIR")))
}

struct Case {
    name: String,
    kv: HashMap<String, String>,
    ops: Vec<(i32, i32, i32)>,
}

impl Case {
    fn geti(&self, k: &str, d: i64) -> i64 {
        self.kv.get(k).map_or(d, |v| v.parse().unwrap())
    }
}

fn read_cases() -> Vec<Case> {
    let text = std::fs::read_to_string(format!("{}/cases.txt", fixture_dir())).unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut toks = line.split_whitespace();
        let name = toks.next().unwrap().to_string();
        let mut kv = HashMap::new();
        let mut ops = Vec::new();
        for t in toks {
            let (k, v) = t.split_once('=').unwrap();
            if k == "at" {
                let a: Vec<i32> = v.split(':').map(|x| x.parse().unwrap()).collect();
                ops.push((a[0], a[1], a[2]));
            } else {
                kv.insert(k.to_string(), v.to_string());
            }
        }
        out.push(Case { name, kv, ops });
    }
    out
}

/// The input signal of `dump_effects_a.cpp`, bit for bit.
struct Signal {
    lcg: u32,
    sr: u32,
}

impl Signal {
    fn noise(&mut self) -> f32 {
        self.lcg = self.lcg.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.lcg >> 8) as f32 * (1.0 / 16_777_216.0) * 2.0 - 1.0
    }
    fn tri(n: u32, p: u32) -> f32 {
        let ph = (n % p) as f32 / p as f32;
        if ph < 0.5 {
            4.0 * ph - 1.0
        } else {
            3.0 - 4.0 * ph
        }
    }
    fn sample(&mut self, n: u32) -> (f32, f32) {
        let nl = self.noise();
        let nr = self.noise();
        let n1 = self.sr / 4;
        let e = if n < n1 { 1.0 - n as f32 / n1 as f32 } else { 0.0 };
        let mut l = e * (0.5 * Self::tri(n, 109) + 0.3 * nl);
        let mut r = e * (0.5 * Self::tri(n, 97) + 0.3 * nr);
        if n == 0 {
            l += 1.0;
            r += 0.7;
        }
        if n == self.sr / 2 {
            l += 0.5;
            r -= 0.5;
        }
        let b0 = self.sr / 5 * 3;
        let b1 = b0 + self.sr / 20;
        if n >= b0 && n < b1 {
            l += 0.4 * nr;
            r += 0.4 * nl;
        }
        (l, r)
    }
}

struct Fixture {
    stride: u32,
    l: Vec<f32>,
    r: Vec<f32>,
    el: Vec<f32>,
    er: Vec<f32>,
    getpar: [u8; 16],
    outvolume: f32,
    volume: f32,
    prng: u32,
}

fn read_fixture(name: &str) -> Fixture {
    let b = std::fs::read(format!("{}/{}.bin", fixture_dir(), name)).unwrap();
    let mut p = 0usize;
    let u32_ = |p: &mut usize| {
        let v = u32::from_le_bytes(b[*p..*p + 4].try_into().unwrap());
        *p += 4;
        v
    };
    let stride = u32_(&mut p);
    let count = u32_(&mut p) as usize;
    let f32s = |p: &mut usize, n: usize| -> Vec<f32> {
        let v = (0..n)
            .map(|i| f32::from_le_bytes(b[*p + 4 * i..*p + 4 * i + 4].try_into().unwrap()))
            .collect();
        *p += 4 * n;
        v
    };
    let l = f32s(&mut p, count);
    let r = f32s(&mut p, count);
    let blocks = u32::from_le_bytes(b[p..p + 4].try_into().unwrap()) as usize;
    p += 4;
    let el = f32s(&mut p, blocks);
    let er = f32s(&mut p, blocks);
    let mut getpar = [0u8; 16];
    getpar.copy_from_slice(&b[p..p + 16]);
    p += 16;
    let v = f32s(&mut p, 2);
    let prng = u32::from_le_bytes(b[p..p + 4].try_into().unwrap());
    Fixture { stride, l, r, el, er, getpar, outvolume: v[0], volume: v[1], prng }
}

struct Run {
    l: Vec<f32>,
    r: Vec<f32>,
    el: Vec<f32>,
    er: Vec<f32>,
    getpar: [u8; 16],
    outvolume: f32,
    volume: f32,
    prng: u32,
}

fn make(fx: &str, pars: &EffectParams) -> Box<dyn Effect> {
    match fx {
        "reverb" => Box::new(Reverb::new(pars)),
        "echo" => Box::new(Echo::new(pars)),
        "chorus" => Box::new(Chorus::new(pars)),
        "phaser" => Box::new(Phaser::new(pars)),
        "alienwah" => Box::new(Alienwah::new(pars)),
        _ => panic!("unknown effect {fx}"),
    }
}

fn run(c: &Case, stride: u32) -> Run {
    let sr = c.geti("sr", 48000) as u32;
    let bs = c.geti("bs", 256) as i32;
    let blocks = c.geti("blocks", 100) as i32;
    let pars = EffectParams {
        insertion: c.geti("ins", 0) != 0,
        Ppreset: c.geti("preset", 0) as u8,
        srate: sr,
        bufsize: bs,
        filterprotect: false,
    };
    let time = AbsTime::new(bs as f32 / sr as f32, bs);
    let mut state = PrngState(0);
    let mut out = with_prng(&mut state, || {
        sprng(c.geti("seed", 1) as u32);
        let mut e = make(&c.kv["fx"], &pars);
        let n = bs as usize;
        let (mut smpl, mut smpr) = (vec![0.0f32; n], vec![0.0f32; n]);
        let (mut outl, mut outr) = (vec![0.0f32; n], vec![0.0f32; n]);
        let mut sig = Signal { lcg: 12345, sr };
        let mut res = Run {
            l: Vec::new(),
            r: Vec::new(),
            el: Vec::new(),
            er: Vec::new(),
            getpar: [0; 16],
            outvolume: 0.0,
            volume: 0.0,
            prng: 0,
        };
        for b in 0..blocks {
            for &(ob, par, value) in &c.ops {
                if ob == b {
                    match par {
                        -1 => e.setpreset(value as u8),
                        -2 => e.cleanup(),
                        _ => e.changepar(par, value as u8),
                    }
                }
            }
            for i in 0..n {
                let (l, r) = sig.sample((b as usize * n + i) as u32);
                smpl[i] = l;
                smpr[i] = r;
            }
            outl.fill(0.0);
            outr.fill(0.0);
            e.out(&smpl, &smpr, &mut outl, &mut outr, &time);
            let (mut sl, mut sr2) = (0.0f64, 0.0f64);
            for i in 0..n {
                sl += outl[i] as f64 * outl[i] as f64;
                sr2 += outr[i] as f64 * outr[i] as f64;
                if ((b as usize * n + i) as u32).is_multiple_of(stride) {
                    res.l.push(outl[i]);
                    res.r.push(outr[i]);
                }
            }
            res.el.push(sl as f32);
            res.er.push(sr2 as f32);
        }
        for (p, v) in res.getpar.iter_mut().enumerate() {
            *v = e.getpar(p as i32);
        }
        res.outvolume = e.base().outvolume;
        res.volume = e.base().volume;
        res
    });
    out.prng = state.0;
    out
}

/// Returns (bit-identical count, max abs diff, relative RMS error in dB).
fn diff(got: &[f32], want: &[f32]) -> (usize, f32, f64) {
    assert_eq!(got.len(), want.len());
    let mut same = 0;
    let mut maxd = 0.0f32;
    let (mut e, mut s) = (0.0f64, 0.0f64);
    for (g, w) in got.iter().zip(want) {
        if g.to_bits() == w.to_bits() {
            same += 1;
        }
        // a NaN difference counts as infinite
        let d = (g - w).abs();
        maxd = if d.is_nan() { f32::INFINITY } else { maxd.max(d) };
        e += (*g as f64 - *w as f64).powi(2);
        s += (*w as f64).powi(2);
    }
    let db = if e == 0.0 {
        f64::NEG_INFINITY
    } else {
        10.0 * (e / s.max(1e-30)).log10()
    };
    (same, maxd, db)
}

/// Error bound for a case without a `tol` key. Every such case is expected
/// to be bit-exact; the bound only leaves room for libm.
///
/// Accepted platform dependence: Unison uses `rsqrtss` (through the SSE
/// intrinsic) and Reverb's `settime` reproduces glibc's libmvec SSE4 `expf`,
/// both as the x86-64 reference build computes them. Every other
/// transcendental goes through the same glibc functions on both sides.
///
/// The Reverb cases with the low or high pass on are bit-exact (the shared
/// `AnalogFilter` follows the reference's -ffast-math arithmetic). Only
/// Basement (`rev_p7_*`, `tol=-30`, about -33 dB) is not, and not because of
/// arithmetic: Zyn's `AnalogFilter` constructor calls `setfreq()` before it
/// initialises `beforeFirstTick`, so whether the frequency smoother starts at
/// the cutoff or glides up from 0 Hz depends on what the allocator's memory
/// held. The port takes it as true (the smoother starts at the cutoff), which
/// is what every other case shows. Basement's high pass is the first
/// allocation in the dump's fresh pool and reads 0 there; with the flag read
/// as false the port matches it bit for bit. Each filtered case has a `_nf`
/// twin with both filters off.
const LIMIT_DB: f64 = -100.0;

#[test]
fn effects_match_cpp() {
    let cases = read_cases();
    assert!(cases.len() >= 100 || std::env::var("FXA_DIR").is_ok());
    let only = std::env::var("FXA_CASE").ok();
    let mut failures = Vec::new();
    let mut exact = 0;
    for c in &cases {
        if only.as_deref().is_some_and(|o| !c.name.contains(o)) {
            continue;
        }
        let f = read_fixture(&c.name);
        let got = run(c, f.stride);
        let (sl, ml, dl) = diff(&got.l, &f.l);
        let (sr, mr, dr) = diff(&got.r, &f.r);
        let (_, _, del) = diff(&got.el, &f.el);
        let (_, _, der) = diff(&got.er, &f.er);
        let n = f.l.len();
        let all_exact = sl == n
            && sr == n
            && got.el.iter().zip(&f.el).all(|(a, b)| a.to_bits() == b.to_bits())
            && got.er.iter().zip(&f.er).all(|(a, b)| a.to_bits() == b.to_bits());
        if all_exact {
            exact += 1;
        }
        println!(
            "{:<22} {} L {:>4}/{n} max {:.2e} {:>7.1} dB | R {:>4}/{n} max {:.2e} {:>7.1} dB | energy {:>7.1} {:>7.1} dB",
            c.name,
            if all_exact { "exact" } else { "     " },
            sl,
            ml,
            dl,
            sr,
            mr,
            dr,
            del,
            der
        );
        let worst = dl.max(dr).max(del).max(der);
        let limit = c.kv.get("tol").map_or(LIMIT_DB, |v| v.parse().unwrap());
        let mut why = Vec::new();
        if worst.is_nan() || worst > limit {
            why.push(format!("error {worst:.1} dB"));
        }
        if got.getpar != f.getpar {
            why.push(format!("getpar {:?} != {:?}", got.getpar, f.getpar));
        }
        if got.outvolume.to_bits() != f.outvolume.to_bits() || got.volume.to_bits() != f.volume.to_bits() {
            why.push(format!(
                "volumes {} {} != {} {}",
                got.outvolume, got.volume, f.outvolume, f.volume
            ));
        }
        if got.prng != f.prng {
            why.push(format!("prng {:#x} != {:#x}", got.prng, f.prng));
        }
        if !why.is_empty() {
            failures.push(format!("{}: {}", c.name, why.join(", ")));
        }
    }
    println!("{exact} of {} cases bit-exact", cases.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
