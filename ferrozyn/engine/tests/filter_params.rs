//! `FilterParams` against the original C++
//! (`tools/reference/dump_filterparams.cpp`): defaults, derived getters and
//! the XML round trip in both directions.

#![allow(clippy::needless_range_loop)]

use std::fmt::Write as _;
use std::path::PathBuf;

use ferrozyn_engine::globals::{FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS};
use ferrozyn_engine::params::presets::*;
use ferrozyn_engine::params::FilterParams;
use ferrozyn_engine::time::AbsTime;
use ferrozyn_engine::util::{with_prng, PrngState};
use ferrozyn_engine::xml::XmlWrapper;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/filters").join(name)
}

/// The same text `dumpFields` writes on the C++ side.
fn dump_fields(p: &FilterParams) -> String {
    let mut s = String::new();
    let b = |f: f32| format!("{:08x}", f.to_bits());
    writeln!(s, "Pcategory {}", p.Pcategory).unwrap();
    writeln!(s, "Ptype {}", p.Ptype).unwrap();
    writeln!(s, "Pstages {}", p.Pstages).unwrap();
    writeln!(s, "basefreq {}", b(p.basefreq)).unwrap();
    writeln!(s, "baseq {}", b(p.baseq)).unwrap();
    writeln!(s, "freqtracking {}", b(p.freqtracking)).unwrap();
    writeln!(s, "gain {}", b(p.gain)).unwrap();
    writeln!(s, "Pnumformants {}", p.Pnumformants).unwrap();
    writeln!(s, "Pformantslowness {}", p.Pformantslowness).unwrap();
    writeln!(s, "Pvowelclearness {}", p.Pvowelclearness).unwrap();
    writeln!(s, "Pcenterfreq {}", p.Pcenterfreq).unwrap();
    writeln!(s, "Poctavesfreq {}", p.Poctavesfreq).unwrap();
    writeln!(s, "Phpf {}", p.Phpf).unwrap();
    writeln!(s, "Plpf {}", p.Plpf).unwrap();
    for j in 0..FF_MAX_VOWELS {
        for i in 0..FF_MAX_FORMANTS {
            let f = &p.Pvowels[j].formants[i];
            writeln!(s, "vowel {j} {i} {} {} {} {}", f.loc, f.freq, f.amp, f.q).unwrap();
        }
    }
    writeln!(s, "Psequencesize {}", p.Psequencesize).unwrap();
    writeln!(s, "Psequencestretch {}", p.Psequencestretch).unwrap();
    writeln!(s, "Psequencereversed {}", p.Psequencereversed as i32).unwrap();
    for i in 0..FF_MAX_SEQUENCE {
        writeln!(s, "seq {i} {}", p.Psequence[i].nvowel).unwrap();
    }
    writeln!(s, "loc {}", p.loc).unwrap();
    s
}

fn assert_same_text(got: &str, want: &str, what: &str) {
    for (n, (g, w)) in got.lines().zip(want.lines()).enumerate() {
        assert_eq!(g, w, "{what}: line {}", n + 1);
    }
    assert_eq!(got.lines().count(), want.lines().count(), "{what}: line count");
}

/// Construction per consumer location, including the 72 `RND` draws for the
/// formant frequencies, `updateLoc` and `defaults()`. Bit-exact except
/// `basefreq`/`baseq`, which go through libm (`powf`, `expf`): within 1 ulp.
#[test]
fn defaults_match_cpp() {
    let mut s = String::new();
    for loc in [ad_global_filter, ad_voice_filter, sub_filter, in_effect] {
        let p = with_prng(&mut PrngState(0x1234), || FilterParams::new(loc));
        writeln!(s, "== loc {loc}").unwrap();
        s.push_str(&dump_fields(&p));
    }
    let mut st = PrngState(0x1234);
    let mut e = with_prng(&mut st, || FilterParams::with_defaults(1, 90, 30, ad_global_filter));
    s.push_str("== explicit\n");
    s.push_str(&dump_fields(&e));
    e.update_loc(dynfilter_3);
    s.push_str("== dynfilter_3\n");
    s.push_str(&dump_fields(&e));
    e.update_loc(dynfilter_4);
    with_prng(&mut st, || e.defaults());
    s.push_str("== dynfilter_4 defaults\n");
    s.push_str(&dump_fields(&e));

    let want = std::fs::read_to_string(fixture("params_defaults.txt")).unwrap();
    for (n, (g, w)) in s.lines().zip(want.lines()).enumerate() {
        if g == w {
            continue;
        }
        let (gk, gv) = g.split_once(' ').unwrap();
        let (wk, wv) = w.split_once(' ').unwrap();
        assert!(gk == wk && (gk == "basefreq" || gk == "baseq"), "line {}: {g} != {w}", n + 1);
        let gb = u32::from_str_radix(gv, 16).unwrap() as i64;
        let wb = u32::from_str_radix(wv, 16).unwrap() as i64;
        assert!((gb - wb).abs() <= 1, "line {}: {g} != {w}", n + 1);
    }
    assert_eq!(s.lines().count(), want.lines().count());
}

#[test]
#[should_panic(expected = "Invalid filter consumer location")]
fn invalid_location_panics() {
    let _ = FilterParams::new(sub_freq);
}

fn hex(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).unwrap())
}

/// The derived getters over a grid. Every one of them goes through libm
/// (`log2`, `powf`, `logf`, `sqrt`), and the reference's -ffast-math rewrites
/// some (`x / 127.0f` becomes `x * (1/127.0f)`, `powf` may be expanded), so
/// within 8 ulp (worst seen 7: getformantfreq, baseqFromOldPq), 1e-6
/// absolute near zero; the test prints how many are bit-identical.
#[test]
fn getters_match_cpp() {
    let text = std::fs::read_to_string(fixture("params_getters.txt")).unwrap();
    let mut p = with_prng(&mut PrngState(0x1234), || FilterParams::new(in_effect));
    let mut n = 0;
    let mut exact = 0;
    let mut worst = (0i64, String::new());
    let mut per_kind = std::collections::BTreeMap::new();
    for line in text.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        let (got, want) = match t[0] {
            "getfreq" => {
                p.basefreq = hex(t[1]);
                (p.getfreq(), hex(t[2]))
            }
            "baseqFromOldPq" => (FilterParams::baseqFromOldPq(t[1].parse().unwrap()), hex(t[2])),
            "gainFromOldPgain" => (FilterParams::gainFromOldPgain(t[1].parse().unwrap()), hex(t[2])),
            "basefreqFromOldPreq" => (FilterParams::basefreqFromOldPreq(t[1].parse().unwrap()), hex(t[2])),
            "getformantamp" => (p.getformantamp(t[1].parse().unwrap()), hex(t[2])),
            "getformantq" => (p.getformantq(t[1].parse().unwrap()), hex(t[2])),
            "getcenterfreq" | "getoctavesfreq" | "getformantfreq" | "getfreqx" | "getfreqpos" => {
                p.Pcenterfreq = t[1].parse().unwrap();
                p.Poctavesfreq = t[2].parse().unwrap();
                match t[0] {
                    "getcenterfreq" => (p.getcenterfreq(), hex(t[3])),
                    "getoctavesfreq" => (p.getoctavesfreq(), hex(t[3])),
                    "getformantfreq" => (p.getformantfreq(t[3].parse().unwrap()), hex(t[4])),
                    "getfreqx" => (p.getfreqx(hex(t[3])), hex(t[4])),
                    _ => (p.getfreqpos(hex(t[3])), hex(t[4])),
                }
            }
            "getfreqtracking" => {
                p.freqtracking = hex(t[1]);
                (p.getfreqtracking(hex(t[2])), hex(t[3]))
            }
            _ => panic!("{line}"),
        };
        n += 1;
        if got.to_bits() == want.to_bits() {
            exact += 1;
            continue;
        }
        // Near zero (getfreqtracking at 440 Hz, getfreqpos at the center)
        // ulps mean nothing: the reference's -ffast-math computes
        // `notefreq / 440` as `notefreq * (1/440)`, which gives 0.99999994
        // instead of 1 and a log of -9e-8 instead of 0.
        if (got - want).abs() <= 1e-6 {
            continue;
        }
        // getfreqpos is a difference of two logs of nearly equal values at
        // the center frequency: absolute 1e-5 (of an octave) there.
        if t[0] == "getfreqpos" && (got - want).abs() <= 1e-5 {
            continue;
        }
        let d = (got.to_bits() as i32 as i64 - want.to_bits() as i32 as i64).abs();
        let e = per_kind.entry(t[0].to_string()).or_insert((0, 0i64));
        e.0 += 1;
        e.1 = e.1.max(d);
        if d > worst.0 {
            worst = (d, format!("{line}: got {got:e} want {want:e}"));
        }
    }
    println!("differing per getter (count, max ulp): {per_kind:?}");
    println!("{exact}/{n} getter values bit-identical, worst {} ulp: {}", worst.0, worst.1);
    assert!(worst.0 <= 8, "worst {} ulp: {}", worst.0, worst.1);
}

/// The deprecated 0..127 ports and the change callback.
#[test]
fn old_ports_round_trip() {
    let mut p = with_prng(&mut PrngState(0x1234), || FilterParams::new(ad_global_filter));
    let mut t = AbsTime::new(256.0 / 44100.0, 256);
    for _ in 0..5 {
        t.tick_frame();
    }
    assert!(!p.changed);
    for v in 0..128 {
        p.set_pfreq(v, Some(&t));
        assert_eq!(p.get_pfreq(), v);
        p.set_pq(v, None);
        assert_eq!(p.get_pq(), v);
        p.set_pgain(v, None);
        assert_eq!(p.get_pgain(), v);
        p.set_pfreqtrack(v, None);
        assert_eq!(p.get_pfreqtrack(), v);
    }
    assert!(p.changed);
    assert_eq!(p.last_update_timestamp, 5);
}

fn read_into_fresh(xml_text_path: &str) -> FilterParams {
    let mut p = with_prng(&mut PrngState(0x1234), || FilterParams::new(in_effect));
    let mut xml = XmlWrapper::default();
    xml.load_xml_file(&fixture(xml_text_path)).unwrap();
    assert!(xml.enterbranch("FILTER"));
    p.getfrom_xml(&mut xml);
    xml.exitbranch();
    p
}

/// C++ add2XML (cpp_*.xml) and hand-written old files -> Rust getfromXML,
/// compared with what C++ getfromXML reads from the same files: the
/// 3.0.2 upgrade of the old 0..127 parameters, the basefreq floor, the
/// 4 bit category, clamping, missing branches. Bit-exact apart from the
/// upgraded basefreq/baseq (libm, 1 ulp).
#[test]
fn xml_from_cpp_matches() {
    for name in ["cpp_formant.xml", "cpp_analog.xml", "legacy_2_4_1.xml", "legacy_2_4_1_real.xml", "v3_0_3.xml"] {
        let p = read_into_fresh(name);
        let got = dump_fields(&p);
        let want = std::fs::read_to_string(fixture(&format!("{name}.fields.txt"))).unwrap();
        for (n, (g, w)) in got.lines().zip(want.lines()).enumerate() {
            if g == w {
                continue;
            }
            let (gk, gv) = g.split_once(' ').unwrap();
            let (wk, wv) = w.split_once(' ').unwrap();
            let gb = u32::from_str_radix(gv, 16).unwrap_or(u32::MAX) as i64;
            let wb = u32::from_str_radix(wv, 16).unwrap_or(0) as i64;
            assert!(
                name.starts_with("legacy_2_4_1.") && gk == wk && (gk == "basefreq" || gk == "baseq") && (gb - wb).abs() <= 1,
                "{name}: line {}: {g} != {w}",
                n + 1
            );
        }
        assert_eq!(got.lines().count(), want.lines().count(), "{name}");
    }
}

/// The object `rust_written.xml` is made from (C++ `setSource` with other
/// values).
fn rust_source() -> FilterParams {
    let mut p = with_prng(&mut PrngState(0x5678), || FilterParams::new(ad_global_filter));
    p.Pcategory = 2;
    p.Ptype = 1;
    p.Pstages = 4;
    p.basefreq = 777.125;
    p.baseq = 12.5;
    p.freqtracking = 63.25;
    p.gain = -17.75;
    p.Pnumformants = 9;
    p.Pformantslowness = 5;
    p.Pvowelclearness = 120;
    p.Pcenterfreq = 33;
    p.Poctavesfreq = 101;
    for j in 0..FF_MAX_VOWELS {
        for i in 0..FF_MAX_FORMANTS {
            let f = &mut p.Pvowels[j].formants[i];
            f.freq = ((i * 31 + j * 7) % 128) as u8;
            f.amp = ((i * 5 + j * 19 + 3) % 128) as u8;
            f.q = ((i * 23 + j * 2 + 9) % 128) as u8;
        }
    }
    p.Psequencesize = 8;
    p.Psequencestretch = 3;
    p.Psequencereversed = false;
    for i in 0..FF_MAX_SEQUENCE {
        p.Psequence[i].nvowel = ((i * 7 + 2) % FF_MAX_VOWELS) as u8;
    }
    p
}

fn rust_written_xml() -> String {
    let p = rust_source();
    let mut xml = XmlWrapper::new();
    xml.minimal = false; // the formant part even though this is an SV filter
    xml.beginbranch("FILTER");
    p.add2_xml(&mut xml);
    xml.endbranch();
    xml.get_xml_data()
}

/// Rust add2XML -> C++ getfromXML. The fixture `rust_written.xml` must be
/// what this build writes (regenerate with `FERROZYN_WRITE_FIXTURES=1`, then
/// rerun the dump tool); C++ read it into a fresh in_effect FilterParams and
/// must have got every field of the source. The Pvowels `loc` bytes are not
/// saved, so they keep the reader's own (in_effect: 255).
#[test]
fn xml_to_cpp_matches() {
    let text = rust_written_xml();
    let path = fixture("rust_written.xml");
    if std::env::var_os("FERROZYN_WRITE_FIXTURES").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "rust_written.xml is stale");

    let mut src = rust_source();
    src.loc = in_effect;
    src.update_loc(in_effect);
    let want = std::fs::read_to_string(fixture("rust_written.xml.fields.txt")).unwrap();
    assert_same_text(&dump_fields(&src), &want, "rust_written.xml read by C++");

    // and the Rust reader agrees with the C++ one
    let back = read_into_fresh("rust_written.xml");
    assert_eq!(dump_fields(&back), dump_fields(&src));
}

/// add2XML in minimal mode leaves the formant part out unless the filter is
/// a formant filter; getfromXML then keeps the reader's own values.
#[test]
fn xml_minimal_skips_formants() {
    let mut p = rust_source();
    p.Pcategory = 0;
    let mut xml = XmlWrapper::new();
    xml.beginbranch("FILTER");
    p.add2_xml(&mut xml);
    xml.endbranch();
    let text = xml.get_xml_data();
    assert!(!text.contains("FORMANT_FILTER"));

    let mut y = XmlWrapper::default();
    y.put_xml_data(&text).unwrap();
    assert!(y.enterbranch("FILTER"));
    let mut q = with_prng(&mut PrngState(0x1234), || FilterParams::new(in_effect));
    let fresh = q.clone();
    q.getfrom_xml(&mut y);
    assert_eq!(q.Pvowels, fresh.Pvowels);
    assert_eq!(q.Pnumformants, fresh.Pnumformants);
    assert_eq!(q.basefreq, p.basefreq);
    assert_eq!(q.gain, p.gain);
}
