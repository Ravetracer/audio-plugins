//! Shared helpers of the envelope/LFO/controller/tuning/portamento tests:
//! fixture access and the spec language of `tools/reference/dump_envlfo.cpp`.
#![allow(dead_code)]

use std::path::PathBuf;

use ferrozyn_engine::params::controller::Controller;
use ferrozyn_engine::params::envelope_params::EnvelopeParams;
use ferrozyn_engine::params::lfo_params::LFOParams;

pub fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/envlfo")
}

pub fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixture_dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// `key=value` tokens, in order.
pub fn parse_spec(spec: &str) -> Vec<(String, String)> {
    spec.split_whitespace()
        .map(|t| match t.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (t.to_string(), String::new()),
        })
        .collect()
}

pub fn get<'a>(toks: &'a [(String, String)], k: &str, def: &'a str) -> &'a str {
    toks.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str()).unwrap_or(def)
}

pub fn hexf(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).unwrap_or_else(|_| panic!("bad hex {s}")))
}

pub fn hexes(line: &str) -> Vec<f32> {
    line.split_whitespace().map(hexf).collect()
}

/// Compares two series: equal bits, or within `abs + rel * |want|`.
/// Returns the number of values that are not bit-identical.
pub fn compare(what: &str, got: &[f32], want: &[f32], rel: f32, abs: f32) -> usize {
    assert_eq!(got.len(), want.len(), "{what}: length");
    let mut inexact = 0;
    let mut worst = 0.0f32;
    for (i, (&g, &w)) in got.iter().zip(want).enumerate() {
        if g.to_bits() == w.to_bits() || (g.is_nan() && w.is_nan()) {
            continue;
        }
        inexact += 1;
        worst = worst.max((g - w).abs() / w.abs().max(1e-30));
        let tol = abs + rel * w.abs();
        assert!(
            (g - w).abs() <= tol,
            "{what}: value {i}: got {g:e}, want {w:e} (diff {:e}, tol {tol:e})",
            (g - w).abs()
        );
    }
    if inexact > 0 {
        eprintln!("{what}: {inexact} inexact, worst relative {worst:e}");
    }
    inexact
}

/// `case <spec>` blocks: the spec and the lines up to the next case.
pub fn cases(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        if let Some(spec) = line.strip_prefix("case") {
            out.push((spec.trim().to_string(), Vec::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push(line.to_string());
        }
    }
    out
}

/// The line of a case that starts with `key `, without the key.
pub fn line<'a>(lines: &'a [String], key: &str) -> &'a str {
    lines
        .iter()
        .find_map(|l| {
            if l == key {
                Some("")
            } else {
                l.strip_prefix(key).and_then(|r| r.strip_prefix(' '))
            }
        })
        .unwrap_or_else(|| panic!("no {key} line"))
}

/// Compares two XML texts (both written by `XmlWrapper`) line by line.
/// `par_real` values computed through libm may differ in the last bits
/// (`exact_value`); those are compared within `rel`, everything else
/// exactly.
pub fn xml_eq(ours: &str, cpp: &str, what: &str, rel: f32) {
    let exact = |l: &str| -> Option<(String, f32)> {
        let i = l.find("exact_value=\"0x")?;
        let v = hexf(&l[i + 15..i + 23]);
        let name = l[..l.find(" value=")?].to_string();
        Some((name, v))
    };
    for (i, (a, b)) in ours.lines().zip(cpp.lines()).enumerate() {
        if a == b {
            continue;
        }
        match (exact(a), exact(b)) {
            (Some((na, va)), Some((nb, vb)))
                if na == nb && va.to_bits() != vb.to_bits() && (va - vb).abs() <= rel * vb.abs() => {}
            _ => panic!("{what}: line {}:\n ours: {a}\n  cpp: {b}", i + 1),
        }
    }
    assert_eq!(ours.lines().count(), cpp.lines().count(), "{what}: line count");
}

/// The spec's parameter tokens, applied in order (`applyEnv` in the dump).
pub fn make_env(toks: &[(String, String)]) -> EnvelopeParams {
    let c: Vec<&str> = get(toks, "ctor", "64,0").split(',').collect();
    let mut p = EnvelopeParams::new(c[0].parse().unwrap(), c[1].parse::<i32>().unwrap() != 0);
    for (k, v) in toks {
        let i = || v.parse::<i32>().unwrap();
        let f = || v.parse::<f32>().unwrap();
        match k.as_str() {
            "loc" => p.init(i()),
            "free" => p.Pfreemode = i() != 0,
            "pts" => p.Penvpoints = i() as u8,
            "sus" => p.Penvsustain = i() as u8,
            "str" => p.Penvstretch = i() as u8,
            "frc" => p.Pforcedrelease = i() != 0,
            "lin" => p.Plinearenvelope = i() != 0,
            "rep" => p.Prepeating = i() != 0,
            "adt" => p.A_dt = f(),
            "ddt" => p.D_dt = f(),
            "rdt" => p.R_dt = f(),
            "aval" => p.PA_val = i() as u8,
            "dval" => p.PD_val = i() as u8,
            "sval" => p.PS_val = i() as u8,
            "rval" => p.PR_val = i() as u8,
            "conv" => p.converttofree(),
            "vals" => {
                for (n, x) in v.split(',').enumerate() {
                    p.Penvval[n] = x.parse().unwrap();
                }
            }
            "dts" => {
                for (n, x) in v.split(',').enumerate() {
                    p.envdt[n] = x.parse().unwrap();
                }
            }
            _ => {}
        }
    }
    p
}

pub fn set_lfo(p: &mut LFOParams, k: &str, v: &str) {
    let i = || v.parse::<i32>().unwrap();
    let f = || v.parse::<f32>().unwrap();
    match k {
        "freq" => p.freq = f(),
        "int" => p.Pintensity = i() as u8,
        "sp" => p.Pstartphase = i() as u8,
        "cut" => p.Pcutoff = i() as u8,
        "type" => p.PLFOtype = i() as u8,
        "rnd" => p.Prandomness = i() as u8,
        "frnd" => p.Pfreqrand = i() as u8,
        "delay" => p.delay = f(),
        "fin" => p.fadein = f(),
        "fout" => p.fadeout = f(),
        "cont" => p.Pcontinous = i() != 0,
        "num" => p.numerator = i(),
        "den" => p.denominator = i(),
        "str" => p.Pstretch = i() as u8,
        _ => {}
    }
}

pub fn make_lfo(toks: &[(String, String)]) -> LFOParams {
    let c = get(toks, "ctor", "default");
    let mut p = if let Some(l) = c.strip_prefix("loc:") {
        LFOParams::new_loc(l.parse().unwrap())
    } else if let Some(a) = c.strip_prefix("full:") {
        let a: Vec<&str> = a.split(',').collect();
        let i = |n: usize| a[n].parse::<i32>().unwrap();
        let f = |n: usize| a[n].parse::<f32>().unwrap();
        LFOParams::new_full(
            f(0),
            i(1) as u8,
            i(2) as u8,
            i(3) as u8,
            i(4) as u8,
            i(5) as u8,
            f(6),
            f(7),
            f(8),
            i(9) != 0,
            i(10),
        )
    } else {
        LFOParams::new()
    };
    for (k, v) in toks {
        set_lfo(&mut p, k, v);
    }
    p
}

/// `applyCtl` in the dump.
pub fn apply_ctl(c: &mut Controller, toks: &[(String, String)]) {
    for (k, v) in toks {
        let Ok(v) = v.parse::<i32>() else { continue };
        let b = v != 0;
        match k.as_str() {
            "port" => c.portamento.portamento = b,
            "auto" => c.portamento.automode = b,
            "time" => c.portamento.time = v as u8,
            "prop" => c.portamento.proportional = b,
            "rate" => c.portamento.propRate = v as u8,
            "depth" => c.portamento.propDepth = v as u8,
            "thresh" => c.portamento.pitchthresh = v as u8,
            "ttype" => c.portamento.pitchthreshtype = b,
            "updown" => c.portamento.updowntimestretch = v as u8,
            "rcv" => c.portamento.receive = b,
            "bend" => c.pitchwheel.bendrange = v as i16,
            "benddown" => c.pitchwheel.bendrange_down = v as i16,
            "split" => c.pitchwheel.is_split = b,
            "pan_d" => c.panning.depth = v as u8,
            "fc_d" => c.filtercutoff.depth = v as u8,
            "fq_d" => c.filterq.depth = v as u8,
            "bw_d" => c.bandwidth.depth = v as u8,
            "mw_d" => c.modwheel.depth = v as u8,
            "mw_exp" => c.modwheel.exponential = b,
            "expr_rcv" => c.expression.receive = b,
            "fm_rcv" => c.fmamp.receive = b,
            "vol_rcv" => c.volume.receive = b,
            "sus_rcv" => c.sustain.receive = b,
            "rc_d" => c.resonancecenter.depth = v as u8,
            "rbw_d" => c.resonancebandwidth.depth = v as u8,
            _ => {}
        }
    }
}

