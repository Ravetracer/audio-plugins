//! PADnoteParameters and PADnote against the C++ reference.
//!
//! `tests/fixtures/pad_note/cases.txt` is a script that
//! `tools/reference/dump_pad.cpp` ran through the original classes, writing
//! one `<case>.bin` per case (and, for the bank instruments, the parameters
//! it loaded as `<case>.xml.gz`). This test runs the same script through the
//! port and compares output by output. Run with `--nocapture` for the error
//! of every case.
//!
//! The reference generates its sample tables on one thread here
//! (`applyparameters(abort, 1)`): with several threads the C++ races on the
//! global random generator and is not deterministic.
//!
//! What is compared, and how closely:
//! - Harmonic profiles, harmonic positions, bandwidths in cents: bit-exact.
//!   No FFT, and the arithmetic follows the reference's compiled forms
//!   (including its `rsqrtss` estimate, taken from the same CPU).
//! - Sample counts, sizes, base frequencies, the random generator's state
//!   after generating and after starting a note: exact. They prove the
//!   random draws happen in the C++ order and number.
//! - Spectra and sample tables: relative to their RMS. Every harmonic
//!   amplitude comes out of `OscilGen`'s FFTs (rustfft against FFTW, about
//!   1e-6 of the peak), and every table out of one large IFFT.
//! - Notes on deterministic tables (no FFT anywhere): the reference computes
//!   the fade-in of the first buffer with libmvec's vector `cosf`, which may
//!   differ from `cosf` in the last bit; everything else is bit-exact.
//! - Notes of bank instruments: the tables' FFT error, carried through.

#![allow(clippy::needless_range_loop)]

use std::path::{Path, PathBuf};

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::params::controller::Controller;
use ferrozyn_engine::params::pad_note_parameters::PADnoteParameters;
use ferrozyn_engine::synth::ad_note::NoteCtx;
use ferrozyn_engine::synth::pad_note::PADnote;
use ferrozyn_engine::synth::synth_note::{LegatoParams, SynthParams};
use ferrozyn_engine::time::AbsTime;
use ferrozyn_engine::util::{PrngState, with_prng};
use ferrozyn_engine::xml::XmlWrapper;

/// Spectra and tables of the `gen_` cases (simple oscillators), relative to
/// their RMS: rustfft against FFTW in `OscilGen` and in the table's IFFT.
/// Measured: -131 dB or better.
const TOL_GEN_DB: f64 = -120.0;
/// Tables of the bank instruments. Their oscillators (filters, modulation,
/// resonance) carry `OscilGen`'s and `Resonance`'s own error (up to 1e-4 of
/// the peak per harmonic, see tests/oscil.rs). Measured: -102 dB or better.
const TOL_BANK_TABLE_DB: f64 = -95.0;
/// The first block of a note on deterministic tables: the fade-in's
/// libmvec `cosf`. Measured: -141 dB or better. Later blocks must be
/// bit-exact.
const TOL_NOTE_FIRST_DB: f64 = -130.0;
/// Notes of bank instruments: the tables' error, carried through.
/// Measured: -102 dB or better, except the cases in [`FILTER_LIMITED`].
const TOL_BANK_NOTE_DB: f64 = -95.0;

/// Notes whose error is set by the two-pole analog filter
/// (`AnalogFilter`, not bit-exact: see tests/filters.rs, up to 5e-5 of the
/// peak), with the limit they get. The same notes through a one-pole
/// filter, which the port reproduces exactly, are compared too.
const FILTER_LIMITED: &[(&str, u32, f64, &str)] = &[
    ("note_ctl_release", 11, -110.0, "default two-pole lowpass (measured -120 dB)"),
    (
        "bank_space_choir2",
        14,
        -80.0,
        "resonant two-pole lowpass at 3.1 kHz (measured -88 dB; -137 dB with a one-pole filter)",
    ),
];

/// The fixtures; `PAD_FIXTURES` points the test at another script and its
/// outputs (for trying a case without touching the committed ones).
fn fixture_dir() -> PathBuf {
    match std::env::var_os("PAD_FIXTURES") {
        Some(d) => PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pad_note"),
    }
}

struct Reader {
    data: Vec<u8>,
    pos: usize,
}

impl Reader {
    fn u32(&mut self) -> u32 {
        let v = u32::from_le_bytes(self.data[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        v
    }
    fn i32(&mut self) -> i32 {
        self.u32() as i32
    }
    fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }
    fn f32s(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.f32()).collect()
    }
}

/// The difference of two signals: the largest absolute difference and the
/// RMS of the difference relative to the RMS of the reference, in dB.
#[derive(Clone, Copy, Debug)]
struct Diff {
    max_abs: f64,
    db: f64,
}

impl Diff {
    fn of(ours: &[f32], theirs: &[f32]) -> Diff {
        assert_eq!(ours.len(), theirs.len());
        let mut max_abs = 0.0f64;
        let mut sd = 0.0f64;
        let mut sr = 0.0f64;
        for (&a, &b) in ours.iter().zip(theirs) {
            let d = if a.to_bits() == b.to_bits() { 0.0 } else { (a as f64 - b as f64).abs() };
            let d = if d.is_nan() { f64::INFINITY } else { d };
            max_abs = max_abs.max(d);
            sd += d * d;
            sr += b as f64 * b as f64;
        }
        let db = if sd == 0.0 {
            f64::NEG_INFINITY
        } else if sr == 0.0 {
            f64::INFINITY
        } else {
            10.0 * (sd / sr).log10()
        };
        Diff { max_abs, db }
    }

    fn exact(&self) -> bool {
        self.max_abs == 0.0
    }

    fn show(&self) -> String {
        if self.exact() { "bit-exact".to_string() } else { format!("max {:.3e}, {:.1} dB", self.max_abs, self.db) }
    }
}

struct Ctx {
    name: String,
    synth: SynthT,
    time: AbsTime,
    ctl: Controller,
    pars: PADnoteParameters,
    rd: Reader,
    failures: Vec<String>,
    report: Vec<String>,
}

impl Ctx {
    fn check(&mut self, what: &str, ok: bool, detail: String) {
        self.report.push(format!("{:<24} {:<22} {}", self.name, what, detail));
        if !ok {
            self.failures.push(format!("{} {}: {}", self.name, what, detail));
        }
    }

    fn check_exact_f32(&mut self, what: &str, ours: &[f32], theirs: &[f32]) {
        let d = Diff::of(ours, theirs);
        self.check(what, d.exact(), d.show());
    }

    fn check_db(&mut self, what: &str, ours: &[f32], theirs: &[f32], tol_db: f64) {
        let d = Diff::of(ours, theirs);
        let limit =
            if tol_db == f64::NEG_INFINITY { "must be bit-exact".to_string() } else { format!("limit {tol_db} dB") };
        self.check(what, d.exact() || d.db <= tol_db, format!("{} ({limit})", d.show()));
    }
}

fn set_param(p: &mut PADnoteParameters, f: &str, v: &str) {
    let i = || v.parse::<i32>().unwrap();
    let b = || v.parse::<i32>().unwrap() as u8;
    match f {
        "Pmode" => p.Pmode = b(),
        "base_type" => p.Php.base.r#type = b(),
        "base_par1" => p.Php.base.par1 = b(),
        "freqmult" => p.Php.freqmult = b(),
        "mod_par1" => p.Php.modulator.par1 = b(),
        "mod_freq" => p.Php.modulator.freq = b(),
        "width" => p.Php.width = b(),
        "amp_type" => p.Php.amp.r#type = b(),
        "amp_mode" => p.Php.amp.mode = b(),
        "amp_par1" => p.Php.amp.par1 = b(),
        "amp_par2" => p.Php.amp.par2 = b(),
        "autoscale" => p.Php.autoscale = i() != 0,
        "onehalf" => p.Php.onehalf = b(),
        "Pbandwidth" => p.Pbandwidth = i() as u32,
        "Pbwscale" => p.Pbwscale = b(),
        "hrpos_type" => p.Phrpos.r#type = b(),
        "hrpos_par1" => p.Phrpos.par1 = b(),
        "hrpos_par2" => p.Phrpos.par2 = b(),
        "hrpos_par3" => p.Phrpos.par3 = b(),
        "q_samplesize" => p.Pquality.samplesize = b(),
        "q_basenote" => p.Pquality.basenote = b(),
        "q_oct" => p.Pquality.oct = b(),
        "q_smpoct" => p.Pquality.smpoct = b(),
        "PStereo" => p.PStereo = i() != 0,
        "Pfixedfreq" => p.Pfixedfreq = i() != 0,
        "PfixedfreqET" => p.PfixedfreqET = b(),
        "PBendAdjust" => p.PBendAdjust = b(),
        "POffsetHz" => p.POffsetHz = b(),
        "PDetune" => p.PDetune = i() as u16,
        "PCoarseDetune" => p.PCoarseDetune = i() as u16,
        "PDetuneType" => p.PDetuneType = b(),
        "PPanning" => p.PPanning = b(),
        "PVolume" => p.PVolume = b(),
        "PAmpVelocityScaleFunction" => p.PAmpVelocityScaleFunction = b(),
        "Fadein_adjustment" => p.Fadein_adjustment = b(),
        "PPunchStrength" => p.PPunchStrength = b(),
        "PPunchTime" => p.PPunchTime = b(),
        "PPunchStretch" => p.PPunchStretch = b(),
        "PPunchVelocitySensing" => p.PPunchVelocitySensing = b(),
        "PFilterVelocityScale" => p.PFilterVelocityScale = b(),
        "PFilterVelocityScaleFunction" => p.PFilterVelocityScaleFunction = b(),
        "res_enabled" => p.resonance.Penabled = i() != 0,
        "osc_basefunc" => p.oscilgen.Pcurrentbasefunc = b(),
        "osc_basefuncpar" => p.oscilgen.Pbasefuncpar = b(),
        "osc_rand" => p.oscilgen.Prand = b(),
        "osc_filtertype" => p.oscilgen.Pfiltertype = b(),
        "osc_filterpar1" => p.oscilgen.Pfilterpar1 = b(),
        "osc_adaptive" => p.oscilgen.Padaptiveharmonics = b(),
        "filter_type" => p.GlobalFilter.Ptype = b(),
        "amp_R_dt" => p.AmpEnvelope.R_dt = v.parse().unwrap(),
        "amp_A_dt" => p.AmpEnvelope.A_dt = v.parse().unwrap(),
        "freqlfo_intensity" => p.FreqLfo.Pintensity = b(),
        "freqlfo_freq" => p.FreqLfo.freq = v.parse().unwrap(),
        _ => panic!("unknown field {f}"),
    }
}

/// The deterministic tables of dump_pad's `synth` op.
fn install_synth(p: &mut PADnoteParameters, count: usize, log2size: u32, basefreq0: f32) {
    let size = 1usize << log2size;
    p.deletesamples();
    for k in 0..count {
        let mut smp = vec![0.0f32; size + 5];
        let c1 = 3 + k;
        let c2 = 17 + 2 * k;
        for i in 0..size {
            let w1 = 6.2831855_f32 * ((i * c1 % size) as f32) / size as f32;
            let w2 = 6.2831855_f32 * ((i * c2 % size) as f32) / size as f32;
            smp[i] = w1.sin() * 0.6 + w2.sin() * 0.3;
        }
        for i in 0..5 {
            smp[size + i] = smp[i];
        }
        p.sample[k].smp = Some(smp);
        p.sample[k].size = size as i32;
        p.sample[k].basefreq = basefreq0 * (k + 1) as f32;
    }
}

fn new_pars(synth: &SynthT) -> PADnoteParameters {
    let mut rng = PrngState(0x1234);
    with_prng(&mut rng, || PADnoteParameters::new(synth))
}

fn run_op(c: &mut Ctx, op: &str, args: &[&str], rest: &str) {
    match op {
        "xiz" => {
            let _ = rest;
            let path = fixture_dir().join(format!("{}.xml.gz", c.name));
            let mut xml = XmlWrapper::new();
            xml.load_xml_file(&path).expect("parameters of a bank case");
            assert!(xml.enterbranch("PAD_SYNTH_PARAMETERS"));
            c.pars = new_pars(&c.synth);
            c.pars.getfrom_xml(&mut xml);

            // add2XML: the port's output must match the file the reference
            // wrote, element by element.
            let mut gz = flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap());
            let mut text = String::new();
            std::io::Read::read_to_string(&mut gz, &mut text).unwrap();
            let mut ours = XmlWrapper::new();
            ours.beginbranch("PAD_SYNTH_PARAMETERS");
            c.pars.add2_xml(&mut ours);
            ours.endbranch();
            let data = ours.get_xml_data();
            let pad_used = data.contains("name=\"PADsynth_used\" value=\"yes\"");
            let d = xml_diff(&xml_branch(&data, "PAD_SYNTH_PARAMETERS"), &xml_branch(&text, "PAD_SYNTH_PARAMETERS"));
            let ok = d.is_none() && pad_used;
            let detail = d.unwrap_or_else(|| if pad_used { "match".into() } else { "PADsynth_used not set".into() });
            c.check("add2XML", ok, detail);
        }
        "set" => set_param(&mut c.pars, args[0], args[1]),
        "hmag" => c.pars.oscilgen.Phmag[args[0].parse::<usize>().unwrap()] = args[1].parse().unwrap(),
        "ctl" => {
            let v: i32 = args[1].parse().unwrap();
            match args[0] {
                "pitchwheel" => c.ctl.setpitchwheel(v),
                "modwheel" => c.ctl.setmodwheel(v),
                "filtercutoff" => c.ctl.setfiltercutoff(v),
                "filterq" => c.ctl.setfilterq(v),
                n => panic!("unknown ctl {n}"),
            }
        }
        "profile" => {
            let mut prof = [0.0f32; 512];
            let bw = c.pars.getprofile(&mut prof, 512);
            let theirs = c.rd.f32s(512);
            let tbw = c.rd.f32();
            c.check_exact_f32("profile", &prof, &theirs);
            c.check_exact_f32("profile bwadjust", &[bw], &[tbw]);
        }
        "nhr" => {
            let n = c.synth.oscilsize / 2;
            let ours: Vec<f32> = (1..n as i32).map(|i| c.pars.getNhr(i)).collect();
            let theirs = c.rd.f32s(n - 1);
            let what = format!("nhr type {}", c.pars.Phrpos.r#type);
            c.check_exact_f32(&what, &ours, &theirs);
        }
        "bw" => {
            let p: i32 = args[0].parse().unwrap();
            let old = c.pars.Pbandwidth;
            let ours = c.pars.setPbandwidth(p);
            c.pars.Pbandwidth = old;
            let theirs = c.rd.f32();
            c.check_exact_f32(&format!("bandwidth {p}"), &[ours], &[theirs]);
        }
        "spectrum" => {
            let seed: u32 = args[0].parse().unwrap();
            let freq: f32 = args[1].parse().unwrap();
            let samplesize = 1i32 << (c.pars.Pquality.samplesize as i32 + 14);
            let spectrumsize = samplesize / 2;
            let mut profile = [0.0f32; 512];
            let mut spectrum = vec![0.0f32; spectrumsize as usize];
            let mut harmonics = vec![0.0f32; c.synth.oscilsize];
            let mut rng = PrngState(seed);
            let pars = &mut c.pars;
            with_prng(&mut rng, || {
                let bwadjust = pars.getprofile(&mut profile, 512);
                if pars.oscilgen.need_prepare() {
                    pars.oscilgen.prepare();
                }
                if pars.Pmode == 0 {
                    pars.generatespectrum_bandwidthMode(
                        &mut spectrum,
                        spectrumsize,
                        freq,
                        &profile,
                        512,
                        bwadjust,
                        &mut harmonics,
                    );
                } else {
                    pars.generatespectrum_otherModes(&mut spectrum, spectrumsize, freq, &mut harmonics);
                }
            });
            let sum: f64 = spectrum.iter().map(|&v| v as f64).sum();
            let sumsq: f64 = spectrum.iter().map(|&v| v as f64 * v as f64).sum();
            let mx = spectrum.iter().fold(0.0f32, |m, &v| if v > m { v } else { m });
            let tsum = c.rd.f32();
            let tsumsq = c.rd.f32();
            let tmx = c.rd.f32();
            let strided: Vec<f32> = spectrum.iter().step_by(7).copied().collect();
            let theirs = c.rd.f32s(strided.len());
            let rel = |a: f64, b: f32| ((a - b as f64) / b as f64).abs();
            let ok = rel(sum, tsum) < 1e-4 && rel(sumsq, tsumsq) < 1e-4 && rel(mx as f64, tmx) < 1e-4;
            c.check(
                "spectrum sums",
                ok,
                format!(
                    "sum {:.2e}, sumsq {:.2e}, max {:.2e} relative",
                    rel(sum, tsum),
                    rel(sumsq, tsumsq),
                    rel(mx as f64, tmx)
                ),
            );
            c.check_db("spectrum bins", &strided, &theirs, TOL_GEN_DB);
        }
        "gen" => {
            let seed: u32 = args[0].parse().unwrap();
            let stride: usize = args[1].parse().unwrap();
            let mut rng = PrngState(seed);
            let pars = &mut c.pars;
            with_prng(&mut rng, || pars.applyparameters());
            let count = c.pars.sample.iter().take_while(|s| s.smp.is_some()).count();
            let tcount = c.rd.i32() as usize;
            c.check("sample count", count == tcount, format!("{count} / {tcount}"));
            let mut worst = Diff { max_abs: 0.0, db: f64::NEG_INFINITY };
            let mut meta_ok = true;
            let mut meta = String::new();
            for n in 0..tcount.min(count) {
                let s = &c.pars.sample[n];
                let smp = s.smp.as_ref().unwrap();
                let size = c.rd.i32();
                let basefreq = c.rd.f32();
                let tsumsq = c.rd.f32();
                let theirs = c.rd.f32s(size as usize / stride);
                let textra = c.rd.f32s(5);
                if size != s.size || basefreq.to_bits() != s.basefreq.to_bits() {
                    meta_ok = false;
                    meta = format!("sample {n}: size {} / {size}, basefreq {} / {basefreq}", s.size, s.basefreq);
                }
                if smp[s.size as usize..s.size as usize + 5] != smp[..5] {
                    meta_ok = false;
                    meta = format!("sample {n}: extra samples do not repeat the start");
                }
                let sumsq: f64 = smp[..s.size as usize].iter().map(|&v| v as f64 * v as f64).sum();
                let ours: Vec<f32> = (0..theirs.len()).map(|j| smp[j * stride]).collect();
                let mut both_ours = ours.clone();
                both_ours.extend_from_slice(&smp[s.size as usize..s.size as usize + 5]);
                let mut both_theirs = theirs.clone();
                both_theirs.extend_from_slice(&textra);
                let d = Diff::of(&both_ours, &both_theirs);
                if !d.exact() && d.db > worst.db {
                    worst = d;
                }
                if ((sumsq - tsumsq as f64) / tsumsq as f64).abs() > 1e-4 {
                    meta_ok = false;
                    meta = format!("sample {n}: sum of squares {sumsq} / {tsumsq}");
                }
            }
            c.check("tables size/basefreq", meta_ok, if meta_ok { "exact".into() } else { meta });
            let tol = if c.name.starts_with("bank_") { TOL_BANK_TABLE_DB } else { TOL_GEN_DB };
            c.check(
                "tables values",
                worst.exact() || worst.db <= tol,
                format!("worst {} (limit {} dB)", worst.show(), tol),
            );
            let tstate = c.rd.u32();
            c.check("prng after gen", rng.0 == tstate, format!("{:#x} / {:#x}", rng.0, tstate));
        }
        "synth" => {
            install_synth(&mut c.pars, args[0].parse().unwrap(), args[1].parse().unwrap(), args[2].parse().unwrap())
        }
        "note" => {
            let seed: u32 = args[0].parse().unwrap();
            let vel: f32 = args[1].parse().unwrap();
            let log2freq: f32 = args[2].parse().unwrap();
            let interp: i32 = args[3].parse().unwrap();
            let cpm = args[4] != "0";
            let blocks: i32 = args[5].parse().unwrap();
            let release_at: i32 = args[6].parse().unwrap();
            let legato_at: i32 = args.get(7).map_or(-1, |v| v.parse().unwrap());
            let legato_log2freq: f32 = args.get(8).map_or(0.0, |v| v.parse().unwrap());
            let legato_kind: i32 = args.get(9).map_or(0, |v| v.parse().unwrap());
            let bs = c.synth.buffersize;
            let sp = SynthParams { velocity: vel, portamento: None, note_log2_freq: log2freq, quiet: false, seed };
            let mut rng = PrngState(seed);
            let mut note = {
                let ctx = NoteCtx { synth: &c.synth, time: &c.time, ctl: &c.ctl, portamento: &[], watch: None };
                let pars = &mut c.pars;
                with_prng(&mut rng, || PADnote::new(pars, &ctx, &sp, interp, cpm))
            };
            let tstate = c.rd.u32();
            c.check("prng after note-on", rng.0 == tstate, format!("{:#x} / {:#x}", rng.0, tstate));
            let mut ours = Vec::new();
            let mut theirs = Vec::new();
            let mut first_ours = Vec::new();
            let mut first_theirs = Vec::new();
            let mut flags_ok = true;
            let mut finished_at = None;
            let mut l = vec![0.0f32; bs];
            let mut r = vec![0.0f32; bs];
            for b in 0..blocks {
                {
                    let ctx = NoteCtx { synth: &c.synth, time: &c.time, ctl: &c.ctl, portamento: &[], watch: None };
                    let pars = &c.pars;
                    with_prng(&mut rng, || {
                        if b == release_at {
                            note.releasekey(pars, &ctx);
                        }
                        if b == legato_at {
                            if legato_kind == 1 {
                                // SynthNote::setPitch
                                let lp = note.base_mut().set_pitch_params(legato_log2freq);
                                note.legatonote(pars, &lp);
                                note.base_mut().after_external_legato();
                            } else {
                                let lp = LegatoParams {
                                    velocity: vel,
                                    portamento: None,
                                    note_log2_freq: legato_log2freq,
                                    externcall: false,
                                    seed: seed.wrapping_add(1),
                                };
                                note.legatonote(pars, &lp);
                            }
                        }
                        note.noteout(pars, &ctx, &mut l, &mut r);
                    });
                }
                let tl = c.rd.f32s(bs);
                let tr = c.rd.f32s(bs);
                let tf = c.rd.i32() != 0;
                flags_ok &= tf == note.finished();
                if tf && finished_at.is_none() {
                    finished_at = Some(b);
                }
                if b == 0 {
                    first_ours.extend_from_slice(&l);
                    first_ours.extend_from_slice(&r);
                    first_theirs.extend_from_slice(&tl);
                    first_theirs.extend_from_slice(&tr);
                } else {
                    ours.extend_from_slice(&l);
                    ours.extend_from_slice(&r);
                    theirs.extend_from_slice(&tl);
                    theirs.extend_from_slice(&tr);
                }
                c.time.tick_frame();
            }
            let limited = FILTER_LIMITED.iter().find(|(n, s, _, _)| *n == c.name && *s == seed);
            let (tol_first, tol_rest) = match limited {
                Some(&(_, _, tol, _)) => (tol, tol),
                None if c.name.starts_with("bank_") => (TOL_BANK_NOTE_DB, TOL_BANK_NOTE_DB),
                // bit-exact after the first block
                None => (TOL_NOTE_FIRST_DB, f64::NEG_INFINITY),
            };
            let what = format!("note {seed} block 0");
            c.check_db(&what, &first_ours, &first_theirs, tol_first);
            let what = format!("note {seed} blocks 1..");
            c.check_db(&what, &ours, &theirs, tol_rest);
            let detail = match (flags_ok, finished_at) {
                (false, _) => "differ".to_string(),
                (true, Some(b)) => format!("match, finished in block {b}"),
                (true, None) => "match, still playing".to_string(),
            };
            c.check("finished flags", flags_ok, detail);
        }
        _ => panic!("unknown op {op}"),
    }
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

/// Compares two branches tag by tag; `par_real` values by their exact value.
fn xml_diff(ours: &[String], theirs: &[String]) -> Option<String> {
    if ours.len() != theirs.len() {
        return Some(format!("{} elements, reference {}", ours.len(), theirs.len()));
    }
    for (a, b) in ours.iter().zip(theirs) {
        let same = if a.starts_with("<par_real") && b.starts_with("<par_real") {
            xml_attr(a, "name") == xml_attr(b, "name") && xml_attr(a, "exact_value") == xml_attr(b, "exact_value")
        } else {
            a == b
        };
        if !same {
            return Some(format!("port {a} ref {b}"));
        }
    }
    None
}

/// Runs every case whose name starts with `prefix`.
fn run_cases(prefix: &str) {
    let script = std::fs::read_to_string(fixture_dir().join("cases.txt")).unwrap();
    let mut failures = Vec::new();
    let mut report = Vec::new();
    let mut ctx: Option<Ctx> = None;
    let mut ran = 0;
    for line in script.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let op = words[0];
        let rest = line[op.len()..].trim();
        match op {
            "case" => {
                let name = words[1];
                if !name.starts_with(prefix) {
                    ctx = None;
                    continue;
                }
                let synth =
                    SynthT::new(words[2].parse().unwrap(), words[3].parse().unwrap(), words[4].parse().unwrap());
                let time = AbsTime::from_synth(&synth);
                let data = std::fs::read(fixture_dir().join(format!("{name}.bin"))).unwrap();
                let pars = new_pars(&synth);
                ctx = Some(Ctx {
                    name: name.to_string(),
                    synth,
                    time,
                    ctl: Controller::new(),
                    pars,
                    rd: Reader { data, pos: 0 },
                    failures: Vec::new(),
                    report: Vec::new(),
                });
            }
            "end" => {
                if let Some(c) = ctx.take() {
                    assert_eq!(c.rd.pos, c.rd.data.len(), "{}: fixture not fully read", c.name);
                    failures.extend(c.failures);
                    report.extend(c.report);
                    ran += 1;
                }
            }
            _ => {
                if let Some(c) = ctx.as_mut() {
                    run_op(c, op, &words[1..], rest);
                }
            }
        }
    }
    assert!(ran > 0, "no case starts with {prefix}");
    for r in &report {
        println!("{r}");
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn harmonic_profile_and_positions() {
    run_cases("prof_");
}

#[test]
fn spectra_and_tables() {
    run_cases("gen_");
}

#[test]
fn notes_on_fixed_tables() {
    run_cases("note_");
}

#[test]
fn bank_instruments() {
    run_cases("bank_");
}
