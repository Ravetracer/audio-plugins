//! OscilGen, Resonance and waveShapeSmps against the C++ reference.
//!
//! `tests/fixtures/oscil/cases.txt` is a script that
//! `tools/reference/dump_oscil.cpp` ran through the original classes,
//! writing one `<case>.bin` per case (and a few XML files). This test runs the
//! same script through the port and compares output by output.
//!
//! Tolerances. Nothing here is expected to be bit-exact: the reference is
//! built with `-O3 -ffast-math` (reassociated sums in the normalisations,
//! reciprocal multiplies for the `/ 127.0f`, glibc's vector libm in
//! vectorised loops) and FFTW, where the port uses Rust's libm calls and
//! rustfft. So vectors are compared relative to their own peak:
//! `max |port - ref| <= tol * max |ref|`.
//! - waveShapeSmps: 2e-5. The port follows the reference's fast-math
//!   arithmetic, so only the shapers whose libm calls the reference
//!   vectorises (glibc's libmvec: atan, sin, asin, exp, pow in types 1, 2,
//!   4, 6, 14, 15) differ, by the last bits of those calls; the Zigzag shaper's
//!   asinf(sinf(x)) at arguments up to ~50 rad turns that into 1.4e-5.
//! - Resonance responses: 1e-4. The graph position is logf(...) * 256 and
//!   the gain powf(10, y * PmaxdB / 20), which turn an ulp of logf into
//!   ~1e-5 of the result at PmaxdB 90.
//! - prepared spectra, base functions, `get()` output, UI spectra: 1e-4.
//!   Every value passes through one to three FFTs plus normalisations, which
//!   costs a few 1e-6 relative to the peak; filters that raise the saw's top
//!   bins relative to the fundamental reach 8e-5 (hp1b at par1 90).
//! - [`LOOSE`] lists the cases that lift the FFT noise floor towards the
//!   peak, and get 2e-3; see there.
//!
//! Integers (start positions, PRNG states, parameters, resonance points,
//! needPrepare) must match exactly: they prove the random draws happen in the
//! C++ order and number. XML must match element by element, `par_real`
//! values within 1e-6 (they are FFT bins of a normalised spectrum).

// Negated comparisons are deliberate: a NaN must count as a failure.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use std::path::{Path, PathBuf};

use ferrozyn_engine::fft::FftT;
use ferrozyn_engine::globals::{SynthT, MAX_AD_HARMONICS};
use ferrozyn_engine::misc::wave_shape_smps::wave_shape_smps;
use ferrozyn_engine::synth::oscil_gen::OscilGen;
use ferrozyn_engine::synth::resonance::{Resonance, N_RES_POINTS};
use ferrozyn_engine::util::{prng_r, sprng, with_prng, PrngState};
use ferrozyn_engine::xml::XmlWrapper;

const TOL_FFT: f32 = 1e-4;
const TOL_RES: f32 = 1e-4;
const TOL_WS: f32 = 2e-5;

/// Cases whose settings amplify last-bit differences far beyond the usual,
/// in both implementations alike (the reference is as far from the exact
/// result as the port is), with the tolerance they get.
const LOOSE: &[(&str, f32, &str)] = &[
    // Highpass-type filters at Pfilterpar1 127 attenuate the low harmonics
    // ~70 dB more than the top ones, and the normalisation that follows
    // lifts the saw's top bins (1/k^2, near the FFT noise floor) to the peak.
    ("filter2_127_127", 2e-3, "highpass at the extreme lifts the FFT noise floor"),
    ("filter3_127_127", 2e-3, "highpass at the extreme lifts the FFT noise floor"),
    ("filter7_127_127", 2e-3, "highpass at the extreme lifts the FFT noise floor"),
    ("filter8_127_127", 2e-3, "bandpass at the extreme lifts the FFT noise floor"),
    ("filter11_127_127", 2e-3, "sine filter at the extreme lifts the FFT noise floor"),
    // Spectrum adjust "Pow" with exponent 0.3 maps magnitudes of 1e-6 (noise)
    // to 1.6e-2 of the peak.
    ("sa1_100", 2e-3, "magnitude^0.3 lifts the FFT noise floor"),
];

/// `params` comparisons where the strongest harmonic may land on either
/// side of 1.0. `convert2sine` normalises the spectrum to its peak and stores
/// `(int)(mag * 63) + 64`, so the peak harmonic is 127 for a magnitude of
/// exactly 1.0 and 126 for one ulp below. Which one comes out depends on the
/// last bits of the spectrum (glibc's vector atanf in the reference's
/// waveshaper, FFTW against rustfft), not on the algorithm. Such a
/// difference of 1 at 126/127 is accepted, and the port continues with the
/// reference's value so that the following outputs are still compared at
/// the normal tolerance.
const KNIFE_EDGE: &[&str] = &["convert2sine op"];

fn tol_for(ctx: &str, tol: f32) -> f32 {
    LOOSE.iter().find(|l| ctx.starts_with(l.0)).map(|l| l.1).unwrap_or(tol)
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/oscil")
}

struct Bin {
    data: Vec<u8>,
    pos: usize,
}

impl Bin {
    fn word(&mut self) -> [u8; 4] {
        let w = self.data[self.pos..self.pos + 4].try_into().unwrap();
        self.pos += 4;
        w
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.word())
    }
    fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.word())
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.word())
    }
    fn f32s(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.f32()).collect()
    }
    fn i32s(&mut self, n: usize) -> Vec<i32> {
        (0..n).map(|_| self.i32()).collect()
    }
}

/// Collects failures and the worst relative error per kind of output.
#[derive(Default)]
struct Report {
    failures: Vec<String>,
    worst: Vec<(String, f32, String)>,
    compared: usize,
}

impl Report {
    fn vec(&mut self, ctx: &str, kind: &str, port: &[f32], reference: &[f32], tol: f32) {
        assert_eq!(port.len(), reference.len());
        let tol = tol_for(ctx, tol);
        self.compared += 1;
        let peak = reference.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-30);
        let mut err = 0.0f32;
        let mut at = 0;
        for (i, (a, b)) in port.iter().zip(reference).enumerate() {
            let e = if a.is_nan() && b.is_nan() { 0.0 } else { (a - b).abs() };
            if !(e <= err) {
                err = e;
                at = i;
            }
        }
        let rel = err / peak;
        let kind = &if LOOSE.iter().any(|l| ctx.starts_with(l.0)) {
            format!("{kind} (loose)")
        } else {
            kind.to_string()
        };
        match self.worst.iter_mut().find(|w| w.0 == *kind) {
            Some(w) => {
                if !(rel <= w.1) {
                    w.1 = rel;
                    w.2 = ctx.to_string();
                }
            }
            None => self.worst.push((kind.to_string(), rel, ctx.to_string())),
        }
        // OSCIL_VERBOSE=<threshold> prints every comparison above it (1e-5 if empty)
        let verbose = std::env::var("OSCIL_VERBOSE").ok().map(|v| v.parse().unwrap_or(1e-5f32));
        if verbose.is_some_and(|t| rel > t) {
            println!("  {rel:e} {ctx}");
        }
        if !(rel <= tol) {
            self.failures.push(format!(
                "{ctx}: {kind} rel error {rel:e} at [{at}] (port {}, ref {}, peak {peak})",
                port[at], reference[at]
            ));
        }
    }

    fn ints(&mut self, ctx: &str, kind: &str, port: &[i32], reference: &[i32]) {
        self.compared += 1;
        if port != reference {
            let at = port.iter().zip(reference).position(|(a, b)| a != b).unwrap_or(0);
            self.failures.push(format!(
                "{ctx}: {kind} differs at [{at}]: port {:?}, ref {:?}",
                port.get(at),
                reference.get(at)
            ));
        }
    }

    fn finish(self, what: &str) {
        println!("{what}: {} outputs compared", self.compared);
        for (k, e, c) in &self.worst {
            println!("  worst {k:<12} {e:e}  ({c})");
        }
        if !self.failures.is_empty() {
            for f in self.failures.iter().take(40) {
                println!("FAIL {f}");
            }
            panic!("{what}: {} failures", self.failures.len());
        }
    }
}

fn freqs_flat(f: &[FftT], n: usize) -> Vec<f32> {
    f[..n].iter().flat_map(|c| [c.re, c.im]).collect()
}

fn dump_params(o: &OscilGen) -> Vec<i32> {
    let mut v: Vec<i32> = Vec::new();
    v.extend(o.Phmag.iter().map(|&x| x as i32));
    v.extend(o.Phphase.iter().map(|&x| x as i32));
    v.extend([
        o.Phmagtype as i32,
        o.Pcurrentbasefunc as i32,
        o.Pbasefuncpar as i32,
        o.Pbasefuncmodulation as i32,
        o.Pbasefuncmodulationpar1 as i32,
        o.Pbasefuncmodulationpar2 as i32,
        o.Pbasefuncmodulationpar3 as i32,
        o.Pwaveshaping as i32,
        o.Pwaveshapingfunction as i32,
        o.Pfiltertype as i32,
        o.Pfilterpar1 as i32,
        o.Pfilterpar2 as i32,
        o.Pfilterbeforews as i32,
        o.Psatype as i32,
        o.Psapar as i32,
        o.Pharmonicshift,
        o.Pharmonicshiftfirst as i32,
        o.Pmodulation as i32,
        o.Pmodulationpar1 as i32,
        o.Pmodulationpar2 as i32,
        o.Pmodulationpar3 as i32,
        o.Prand as i32,
        o.Pamprandpower as i32,
        o.Pamprandtype as i32,
        o.Padaptiveharmonics as i32,
        o.Padaptiveharmonicsbasefreq as i32,
        o.Padaptiveharmonicspower as i32,
        o.Padaptiveharmonicspar as i32,
        o.ADvsPAD as i32,
    ]);
    v
}

fn set_param(o: &mut OscilGen, f: &str, v: i32) {
    let b = v as u8;
    match f {
        "Phmagtype" => o.Phmagtype = b,
        "Pcurrentbasefunc" => o.Pcurrentbasefunc = b,
        "Pbasefuncpar" => o.Pbasefuncpar = b,
        "Pbasefuncmodulation" => o.Pbasefuncmodulation = b,
        "Pbasefuncmodulationpar1" => o.Pbasefuncmodulationpar1 = b,
        "Pbasefuncmodulationpar2" => o.Pbasefuncmodulationpar2 = b,
        "Pbasefuncmodulationpar3" => o.Pbasefuncmodulationpar3 = b,
        "Pwaveshaping" => o.Pwaveshaping = b,
        "Pwaveshapingfunction" => o.Pwaveshapingfunction = b,
        "Pfiltertype" => o.Pfiltertype = b,
        "Pfilterpar1" => o.Pfilterpar1 = b,
        "Pfilterpar2" => o.Pfilterpar2 = b,
        "Pfilterbeforews" => o.Pfilterbeforews = v != 0,
        "Psatype" => o.Psatype = b,
        "Psapar" => o.Psapar = b,
        "Pharmonicshift" => o.Pharmonicshift = v,
        "Pharmonicshiftfirst" => o.Pharmonicshiftfirst = v != 0,
        "Pmodulation" => o.Pmodulation = b,
        "Pmodulationpar1" => o.Pmodulationpar1 = b,
        "Pmodulationpar2" => o.Pmodulationpar2 = b,
        "Pmodulationpar3" => o.Pmodulationpar3 = b,
        "Prand" => o.Prand = b,
        "Pamprandpower" => o.Pamprandpower = b,
        "Pamprandtype" => o.Pamprandtype = b,
        "Padaptiveharmonics" => o.Padaptiveharmonics = b,
        "Padaptiveharmonicsbasefreq" => o.Padaptiveharmonicsbasefreq = b,
        "Padaptiveharmonicspower" => o.Padaptiveharmonicspower = b,
        "Padaptiveharmonicspar" => o.Padaptiveharmonicspar = b,
        "ADvsPAD" => o.ADvsPAD = v != 0,
        _ => panic!("unknown field {f}"),
    }
}

fn set_res(r: &mut Resonance, f: &str, v: f32) {
    match f {
        "Penabled" => r.Penabled = v != 0.0,
        "PmaxdB" => r.PmaxdB = v as i32 as u8,
        "Pcenterfreq" => r.Pcenterfreq = v as i32 as u8,
        "Poctavesfreq" => r.Poctavesfreq = v as i32 as u8,
        "Pprotectthefundamental" => r.Pprotectthefundamental = v != 0.0,
        "ctlcenter" => r.ctlcenter = v,
        "ctlbw" => r.ctlbw = v,
        _ => panic!("unknown res field {f}"),
    }
}

fn res_params(r: &Resonance) -> Vec<i32> {
    let mut v = vec![
        r.Penabled as i32,
        r.PmaxdB as i32,
        r.Pcenterfreq as i32,
        r.Poctavesfreq as i32,
        r.Pprotectthefundamental as i32,
    ];
    v.extend(r.Prespoints.iter().map(|&p| p as i32));
    v
}

/// The elements of the `<name>` branch of an XML document, one string per
/// tag, whitespace collapsed and mxml's `<x />` written `<x/>`.
fn xml_branch(text: &str, name: &str) -> Vec<String> {
    let start = text.find(&format!("<{name}>")).expect("branch start");
    let end = text.find(&format!("</{name}>")).expect("branch end") + name.len() + 3;
    let s: String = text[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.replace(" />", "/>").replace("> <", "><");
    s.split('<').filter(|t| !t.is_empty()).map(|t| format!("<{t}")).collect()
}

fn xml_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let key = format!(" {attr}=\"");
    let i = tag.find(&key)? + key.len();
    Some(&tag[i..i + tag[i..].find('"')?])
}

/// Compares two branches tag by tag; `par_real` values numerically.
fn xml_diff(ours: &[String], theirs: &[String]) -> Option<String> {
    if ours.len() != theirs.len() {
        return Some(format!("{} elements, reference {}", ours.len(), theirs.len()));
    }
    for (a, b) in ours.iter().zip(theirs) {
        let same = if a.starts_with("<par_real") && b.starts_with("<par_real") {
            // Stored spectra carry the FFT's rounding, which differs from
            // FFTW's in the last bits: compare the exact values within a
            // few ulps (the printed 6-digit values can straddle a rounding
            // step even then).
            let exact = |e: &str| {
                xml_attr(e, "exact_value")
                    .map(|h| f32::from_bits(u32::from_str_radix(h.trim_start_matches("0x"), 16).unwrap()))
            };
            let (va, vb) = match (exact(a), exact(b)) {
                (Some(x), Some(y)) => (x, y),
                _ => (
                    xml_attr(a, "value").unwrap().parse::<f32>().unwrap(),
                    xml_attr(b, "value").unwrap().parse::<f32>().unwrap(),
                ),
            };
            let ulps = (va.to_bits() as i64 - vb.to_bits() as i64).abs();
            xml_attr(a, "name") == xml_attr(b, "name") && ((va - vb).abs() <= 1e-6 || ulps <= 4)
        } else {
            a == b
        };
        if !same {
            return Some(format!("port {a} ref {b}"));
        }
    }
    None
}

fn run(filter: impl Fn(&str) -> bool, what: &str) {
    let dir = fixtures();
    let script = std::fs::read_to_string(dir.join("cases.txt")).unwrap();
    let mut rep = Report::default();

    let mut lines = script.lines();
    while let Some(line) = lines.next() {
        let mut t = line.split_whitespace();
        if t.next() != Some("case") {
            continue;
        }
        let name = t.next().unwrap().to_string();
        let n: usize = t.next().unwrap().parse().unwrap();
        let sr: u32 = t.next().unwrap().parse().unwrap();
        let mut ops: Vec<Vec<String>> = Vec::new();
        for l in lines.by_ref() {
            let l = l.split('#').next().unwrap();
            let w: Vec<String> = l.split_whitespace().map(String::from).collect();
            if w.is_empty() {
                continue;
            }
            if w[0] == "end" {
                break;
            }
            ops.push(w);
        }
        if !filter(&name) {
            continue;
        }

        let mut bin = Bin { data: std::fs::read(dir.join(format!("{name}.bin"))).unwrap(), pos: 0 };
        let synth = SynthT::new(sr, 256, n);
        let mut st = PrngState(0x1234);
        let mut res = Resonance::new();
        let mut o = with_prng(&mut st, || OscilGen::new(&synth));

        for (k, op) in ops.iter().enumerate() {
            let ctx = format!("{name} op {k} `{}`", op.join(" "));
            let a = |i: usize| op[i].as_str();
            let ai = |i: usize| op[i].parse::<i32>().unwrap();
            match a(0) {
                "pad" => {
                    o.ADvsPAD = true;
                    with_prng(&mut st, || o.defaults());
                }
                "defaults" => with_prng(&mut st, || o.defaults()),
                "set" => set_param(&mut o, a(1), ai(2)),
                "hmag" => o.Phmag[ai(1) as usize] = ai(2) as u8,
                "hphase" => o.Phphase[ai(1) as usize] = ai(2) as u8,
                "prepare" => {
                    with_prng(&mut st, || o.prepare());
                    let p = freqs_flat(o.my_buffers().oscil_fft_freqs(), n / 2);
                    rep.vec(&ctx, "prepare", &p, &bin.f32s(n), TOL_FFT);
                }
                "needprepare" => {
                    let v = o.need_prepare() as i32;
                    rep.ints(&ctx, "needprepare", &[v], &[bin.i32()]);
                }
                "get" => {
                    let freq: f32 = a(1).parse().unwrap();
                    let use_res = ai(2) != 0;
                    let seed: u32 = a(3).parse().unwrap();
                    let start: u32 = a(4).parse().unwrap();
                    let mut smps = vec![0.0f32; n];
                    o.newrandseed(seed);
                    let mut gst = PrngState(start);
                    let pos = with_prng(&mut gst, || {
                        sprng(start);
                        o.get(&mut smps, freq, if use_res { Some(&res) } else { None })
                    });
                    let rpos = bin.i32();
                    let rsmps = bin.f32s(n);
                    let rstate = bin.u32();
                    rep.ints(&ctx, "outpos", &[pos as i32], &[rpos]);
                    rep.vec(&ctx, "get", &smps, &rsmps, TOL_FFT);
                    rep.ints(&ctx, "prng", &[gst.0 as i32], &[rstate as i32]);
                }
                "spectrum" => {
                    let mut spc = vec![0.0f32; n / 2];
                    o.getspectrum(n / 2, &mut spc, ai(1));
                    rep.vec(&ctx, "spectrum", &spc, &bin.f32s(n / 2), TOL_FFT);
                }
                "basefunc" => {
                    let mut smps = vec![0.0f32; n];
                    o.getcurrentbasefunction(&mut smps);
                    rep.vec(&ctx, "basefunc", &smps, &bin.f32s(n), TOL_FFT);
                }
                "useasbase" => with_prng(&mut st, || o.useasbase()),
                "convert2sine" => with_prng(&mut st, || o.convert2sine()),
                "params" => {
                    let mut p = dump_params(&o);
                    let r = bin.i32s(2 * MAX_AD_HARMONICS + 29);
                    if KNIFE_EDGE.iter().any(|c| ctx.starts_with(c)) {
                        for i in 0..MAX_AD_HARMONICS {
                            if p[i] != r[i] && p[i].max(r[i]) == 127 && (p[i] - r[i]).abs() == 1 {
                                println!("  {ctx}: Phmag[{i}] port {} ref {} (knife edge)", p[i], r[i]);
                                p[i] = r[i];
                                o.Phmag[i] = r[i] as u8;
                            }
                        }
                    }
                    rep.ints(&ctx, "params", &p, &r);
                }
                "xml" | "resxml" => {
                    // The port's output must match the C++ file element by
                    // element (the two writers format whitespace differently).
                    let branch = if a(0) == "xml" { "OSCIL" } else { "RESONANCE" };
                    let mut xml = XmlWrapper::new();
                    xml.beginbranch(branch);
                    if a(0) == "xml" {
                        o.add2_xml(&mut xml);
                    } else {
                        res.add2_xml(&mut xml);
                    }
                    xml.endbranch();
                    let ours = xml_branch(&xml.get_xml_data(), branch);
                    let theirs =
                        xml_branch(&std::fs::read_to_string(dir.join(a(1))).unwrap(), branch);
                    if let Some(d) = xml_diff(&ours, &theirs) {
                        rep.failures.push(format!("{ctx}: XML differs: {d}"));
                    }
                    rep.compared += 1;
                }
                "xmlload" | "resxmlload" => {
                    let mut xml = XmlWrapper::default();
                    xml.load_xml_file(&dir.join(a(1))).unwrap();
                    if a(0) == "xmlload" {
                        assert!(xml.enterbranch("OSCIL"));
                        with_prng(&mut st, || o.getfrom_xml(&mut xml));
                    } else {
                        assert!(xml.enterbranch("RESONANCE"));
                        res.getfrom_xml(&mut xml);
                    }
                    xml.exitbranch();
                }
                "res" => set_res(&mut res, a(1), a(2).parse().unwrap()),
                "respattern" => {
                    let k = ai(1) as usize;
                    for i in 0..N_RES_POINTS {
                        res.Prespoints[i] = (((i * 7 + k) * 13) % 128) as u8;
                    }
                }
                "respoint" => res.setpoint(ai(1), ai(2) as u8),
                "ressmooth" => res.smooth(),
                "resinterp" => res.interpolatepeaks(ai(1)),
                "resrandomize" => {
                    let start: u32 = a(2).parse().unwrap();
                    let mut rst = PrngState(start);
                    with_prng(&mut rst, || res.randomize(ai(1)));
                    rep.ints(&ctx, "prng", &[rst.0 as i32], &[bin.u32() as i32]);
                }
                "resparams" => {
                    let p = res_params(&res);
                    rep.ints(&ctx, "resparams", &p, &bin.i32s(5 + N_RES_POINTS));
                }
                "resresponse" => {
                    let v: Vec<f32> =
                        (0..64).map(|i| res.getfreqresponse(10.0 + 5.0 * (i * i) as f32)).collect();
                    rep.vec(&ctx, "resresponse", &v, &bin.f32s(64), TOL_RES);
                }
                "resfreqs" => {
                    let v = [
                        res.getcenterfreq(),
                        res.getoctavesfreq(),
                        res.getfreqx(0.0),
                        res.getfreqx(0.5),
                        res.getfreqpos(1000.0),
                    ];
                    let r = bin.f32s(5);
                    for i in 0..5 {
                        rep.vec(&ctx, "resfreqs", &v[i..i + 1], &r[i..i + 1], TOL_RES);
                    }
                }
                "resapply" => {
                    let mut d = vec![FftT::new(1.0, 0.5); n / 2];
                    res.applyres(ai(1), &mut d, a(2).parse().unwrap());
                    rep.vec(&ctx, "resapply", &freqs_flat(&d, n / 2), &bin.f32s(n), TOL_RES);
                }
                "ws" => {
                    let mut x: Vec<f32> = (0..256).map(|i| (i - 128) as f32 / 80.0).collect();
                    wave_shape_smps(&mut x, ai(1) as u8, ai(2) as u8, ai(3) as u8, ai(4) as u8);
                    rep.vec(&ctx, "waveshape", &x, &bin.f32s(256), TOL_WS);
                }
                other => panic!("unknown op {other}"),
            }
        }
        assert_eq!(bin.pos, bin.data.len(), "{name}: not every reference output was read");
    }
    rep.finish(what);
}

fn is_res(n: &str) -> bool {
    n.starts_with("res_") && n != "res_get" && n != "res_get_1024"
}

#[test]
fn oscil_gen_matches_reference() {
    run(|n| !is_res(n) && !n.starts_with("wsmps"), "OscilGen");
}

#[test]
fn resonance_matches_reference() {
    run(is_res, "Resonance");
}

#[test]
fn wave_shape_smps_matches_reference() {
    run(|n| n.starts_with("wsmps"), "waveShapeSmps");
}

/// `get` must leave the generator at `prng() + 1` from where it started,
/// whatever it draws inside, as `sprng(realrnd + 1)` does.
#[test]
fn get_restores_the_stream() {
    let synth = SynthT::new(44100, 256, 256);
    let mut o = OscilGen::new(&synth);
    o.Prand = 127;
    o.Pamprandtype = 1;
    let mut smps = vec![0.0; 256];
    let mut st = PrngState(42);
    with_prng(&mut st, || o.get(&mut smps, 440.0, None));
    let mut p = 42u32;
    let first = prng_r(&mut p) & 0x7fff_ffff;
    assert_eq!(st.0, first + 1);
}

/// A buffer set made for a worker thread gives the same result as the
/// generator's own.
#[test]
fn separate_buffers_match_own() {
    let synth = SynthT::new(44100, 256, 512);
    let mut o = OscilGen::new(&synth);
    o.Pcurrentbasefunc = 3;
    o.Pfiltertype = 2;
    o.Pwaveshapingfunction = 4;
    o.prepare();
    let mut b = o.create_oscil_gen_buffers();
    o.prepare_bfrs(&mut b);
    assert_eq!(b.oscil_fft_freqs(), o.my_buffers().oscil_fft_freqs());

    let mut freqs = b.alloc_freq_buf();
    o.prepare_into(&mut b, &mut freqs);
    let old = b.swap_oscil_fft_freqs(freqs);
    assert_eq!(old, b.oscil_fft_freqs());
}

/// The buffers (and the generator) can move to a worker thread.
#[test]
fn buffers_are_send() {
    fn assert_send<T: Send>() {}
    assert_send::<ferrozyn_engine::synth::oscil_gen::OscilGenBuffers>();
    assert_send::<OscilGen>();
}
