//! `SUBnote` against the C++ (`fixtures/sub_note`, written by
//! `tools/reference/dump_sub.cpp` from `cases.txt`).
//!
//! Every case drives one note the way `Part` does: events of a block, then
//! `noteout`, then the portamento update and the clock tick. The kept blocks
//! are compared sample by sample, the per-block RMS of every block and the
//! block at which the note finished as well.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::params::controller::Controller;
use ferrozyn_engine::params::sub_note_parameters::SUBnoteParameters;
use ferrozyn_engine::synth::ad_note::NoteCtx;
use ferrozyn_engine::synth::portamento::{Portamento, PortamentoRealtime};
use ferrozyn_engine::synth::sub_note::SUBnote;
use ferrozyn_engine::synth::synth_note::{LegatoParams, SynthParams};
use ferrozyn_engine::time::AbsTime;
use ferrozyn_engine::util;
use ferrozyn_engine::xml::XmlWrapper;

/// Relative error (dB) a case may reach; see the fade-in note in `compare`.
const LIMIT_DB: f64 = -100.0;

struct Op {
    block: i32,
    op: String,
    value: f32,
}

struct Case {
    name: String,
    kv: HashMap<String, String>,
    ops: Vec<Op>,
}

impl Case {
    fn has(&self, k: &str) -> bool {
        self.kv.contains_key(k)
    }
    fn s(&self, k: &str, d: &str) -> String {
        self.kv.get(k).cloned().unwrap_or_else(|| d.to_string())
    }
    fn f(&self, k: &str, d: f32) -> f32 {
        self.kv.get(k).map(|v| v.parse().unwrap()).unwrap_or(d)
    }
    fn i(&self, k: &str, d: i32) -> i32 {
        self.kv.get(k).map(|v| v.parse().unwrap()).unwrap_or(d)
    }
    /// `keep()` of the dump program.
    fn keep(&self, b: i32) -> bool {
        let stride = self.i("stride", 16);
        let rel = self.i("rel", -10);
        b < 3
            || b % stride == 0
            || b == rel
            || b == rel + 1
            || self.ops.iter().any(|o| b == o.block || b == o.block + 1)
    }
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sub_note")
}

fn bank_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../_dev_/zynaddsubfx/instruments/banks")
}

fn read_cases() -> Vec<Case> {
    let text = std::fs::read_to_string(dir().join("cases.txt")).unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut toks = line.split_whitespace();
        let mut c = Case { name: toks.next().unwrap().to_string(), kv: HashMap::new(), ops: Vec::new() };
        for t in toks {
            let (k, v) = t.split_once('=').unwrap();
            if k == "at" {
                let (b, rest) = v.split_once(':').unwrap();
                let (op, val) = rest.rsplit_once(':').unwrap();
                c.ops.push(Op { block: b.parse().unwrap(), op: op.to_string(), value: val.parse().unwrap() });
            } else {
                c.kv.insert(k.to_string(), v.to_string());
            }
        }
        out.push(c);
    }
    out
}

fn read_f32(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect()
}

/// "i:v,i:v,..."
fn pairs(s: &str) -> Vec<(usize, u8)> {
    s.split(',')
        .map(|it| {
            let (i, v) = it.split_once(':').unwrap();
            (i.parse().unwrap(), v.parse().unwrap())
        })
        .collect()
}

/// `applyParams()` of the dump program.
fn apply_params(c: &Case, p: &mut SUBnoteParameters) {
    let u8_ = |k: &str| c.i(k, 0) as u8;
    if c.has("stages") {
        p.Pnumstages = u8_("stages");
    }
    if c.has("bw") {
        p.Pbandwidth = u8_("bw");
    }
    if c.has("bwscale") {
        p.Pbwscale = u8_("bwscale");
    }
    if c.has("magtype") {
        p.Phmagtype = u8_("magtype");
    }
    if c.has("start") {
        p.Pstart = u8_("start");
    }
    if c.has("stereo") {
        p.Pstereo = c.i("stereo", 1) != 0;
    }
    if c.has("pan") {
        p.PPanning = u8_("pan");
    }
    if c.has("vol") {
        p.Volume = c.f("vol", 0.0);
    }
    if c.has("sense") {
        p.AmpVelocityScaleFunction = c.f("sense", 70.86);
    }
    if c.has("fixed") {
        p.Pfixedfreq = u8_("fixed") != 0;
    }
    if c.has("fixedet") {
        p.PfixedfreqET = u8_("fixedet");
    }
    if c.has("bend") {
        p.PBendAdjust = u8_("bend");
    }
    if c.has("offset") {
        p.POffsetHz = u8_("offset");
    }
    if c.has("detune") {
        p.PDetune = c.i("detune", 8192) as u16;
    }
    if c.has("cdetune") {
        p.PCoarseDetune = c.i("cdetune", 0) as u16;
    }
    if c.has("dtype") {
        p.PDetuneType = u8_("dtype");
    }
    if c.has("freqenv") {
        p.PFreqEnvelopeEnabled = u8_("freqenv") != 0;
    }
    if c.has("bwenv") {
        p.PBandWidthEnvelopeEnabled = u8_("bwenv") != 0;
    }
    if c.has("filter") {
        p.PGlobalFilterEnabled = u8_("filter") != 0;
    }
    if c.has("fvs") {
        p.PGlobalFilterVelocityScale = u8_("fvs");
    }
    if c.has("fvsf") {
        p.PGlobalFilterVelocityScaleFunction = u8_("fvsf");
    }
    if c.has("fcat") {
        p.GlobalFilter.Pcategory = u8_("fcat");
    }
    if c.has("ftype") {
        p.GlobalFilter.Ptype = u8_("ftype");
    }
    if c.has("fstages") {
        p.GlobalFilter.Pstages = u8_("fstages");
    }
    if c.has("ffreq") {
        p.GlobalFilter.basefreq = c.f("ffreq", 1000.0);
    }
    if c.has("fq") {
        p.GlobalFilter.baseq = c.f("fq", 1.0);
    }
    if c.has("ftrack") {
        p.GlobalFilter.freqtracking = c.f("ftrack", 0.0);
    }
    if c.has("spread") {
        let v: Vec<u8> = c.s("spread", "").split(':').map(|x| x.parse().unwrap()).collect();
        p.POvertoneSpread.r#type = v[0];
        p.POvertoneSpread.par1 = v[1];
        p.POvertoneSpread.par2 = v[2];
        p.POvertoneSpread.par3 = v[3];
        p.update_frequency_multipliers();
    }
    if c.has("hmag") {
        for (i, v) in pairs(&c.s("hmag", "")) {
            p.Phmag[i] = v;
        }
    }
    if c.has("relbw") {
        for (i, v) in pairs(&c.s("relbw", "")) {
            p.Phrelbw[i] = v;
        }
    }
}

struct Run {
    kept: Vec<f32>,
    /// block number of every kept block
    kept_blocks: Vec<i32>,
    rms: Vec<f32>,
    blocks: i32,
    finished: i32,
    /// the global filter is on
    filtered: bool,
}

fn run(c: &Case) -> Run {
    let synth = SynthT::new(c.i("sr", 48000) as u32, c.i("bs", 256) as usize, 1024);
    let bs = synth.buffersize;
    let mut time = AbsTime::from_synth(&synth);
    let mut ctl = Controller::new();

    let mut pars = SUBnoteParameters::new();
    if c.has("xiz") {
        let path = bank_dir().join(c.s("xiz", "").replace('|', " "));
        let mut xml = XmlWrapper::new();
        xml.load_xml_file(&path).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        assert!(
            xml.enterbranch("INSTRUMENT")
                && xml.enterbranch("INSTRUMENT_KIT")
                && xml.enterbranch_id("INSTRUMENT_KIT_ITEM", 0)
                && xml.enterbranch("SUB_SYNTH_PARAMETERS"),
            "{}: no SUB kit item 0",
            c.name
        );
        pars.getfrom_xml(&mut xml);
    }
    apply_params(c, &mut pars);

    let note = c.f("note", 8.781_36);
    let mut slots: [Option<PortamentoRealtime>; 1] = [None];
    if c.has("port") {
        ctl.portamento.portamento = true;
        ctl.portamento.time = c.i("ptime", 64) as u8;
        let old = c.f("port", 8.0);
        let p = Portamento::new(&ctl, &synth, true, old, old, note);
        if p.active {
            slots[0] = Some(PortamentoRealtime::new(0, p));
        }
    }
    let port = slots[0].as_ref().map(|_| 0usize);

    let vel = c.f("vel", 0.8);
    let seed = c.i("seed", 1) as u32;
    util::sprng(seed);
    let spars = SynthParams { velocity: vel, portamento: port, note_log2_freq: note, quiet: false, seed };
    let mut n = {
        let ctx = NoteCtx { synth: &synth, time: &time, ctl: &ctl, portamento: &slots, watch: None };
        SUBnote::new(&mut pars, &ctx, &spars, c.i("cpm", 1) != 0)
    };

    let maxblocks = c.i("blocks", 100);
    let rel = c.i("rel", -10);
    let (mut l, mut r) = (vec![0.0f32; bs], vec![0.0f32; bs]);
    let mut out = Run { kept: Vec::new(), kept_blocks: Vec::new(), rms: Vec::new(), blocks: 0, finished: -1, filtered: pars.PGlobalFilterEnabled };
    let mut b = 0;
    while b < maxblocks {
        for o in c.ops.iter().filter(|o| o.block == b) {
            match o.op.as_str() {
                "pitch" => ctl.setpitchwheel(o.value as i32),
                "bwctl" => ctl.setbandwidth(o.value as i32),
                "fc" => ctl.setfiltercutoff(o.value as i32),
                "legato" => {
                    let lp = LegatoParams {
                        velocity: vel,
                        portamento: port,
                        note_log2_freq: o.value,
                        externcall: false,
                        seed,
                    };
                    let ctx = NoteCtx { synth: &synth, time: &time, ctl: &ctl, portamento: &slots, watch: None };
                    n.legatonote(&mut pars, &ctx, &lp);
                }
                "bwpar" => {
                    pars.Pbandwidth = o.value as u8;
                    pars.last_update_timestamp = time.time();
                }
                op if op.starts_with("hmag") => {
                    pars.Phmag[op[4..].parse::<usize>().unwrap()] = o.value as u8;
                    pars.last_update_timestamp = time.time();
                }
                op => panic!("{}: unknown op {op}", c.name),
            }
        }
        if b == rel {
            n.releasekey();
        }
        {
            let ctx = NoteCtx { synth: &synth, time: &time, ctl: &ctl, portamento: &slots, watch: None };
            n.noteout(&mut pars, &ctx, &mut l, &mut r);
        }
        let ms = |x: &[f32]| ((x.iter().map(|&v| v as f64 * v as f64).sum::<f64>() / bs as f64).sqrt()) as f32;
        out.rms.push(ms(&l));
        out.rms.push(ms(&r));
        if c.keep(b) {
            out.kept.extend_from_slice(&l);
            out.kept.extend_from_slice(&r);
            out.kept_blocks.push(b);
        }
        if n.finished() {
            out.finished = b;
            b += 1;
            break;
        }
        if let Some(p) = slots[0].as_mut() {
            p.portamento.update();
        }
        time.tick_frame();
        b += 1;
    }
    out.blocks = b;
    out
}

/// (max abs diff, relative error in dB; -inf when bit-exact)
fn compare(got: &[f32], want: &[f32]) -> (f32, f64) {
    assert_eq!(got.len(), want.len());
    let (mut max, mut e, mut s) = (0.0f32, 0.0f64, 0.0f64);
    for (&g, &w) in got.iter().zip(want) {
        let d = g - w;
        max = max.max(d.abs());
        e += d as f64 * d as f64;
        s += w as f64 * w as f64;
    }
    (max, if e == 0.0 { f64::NEG_INFINITY } else { 10.0 * (e / s.max(1e-30)).log10() })
}

#[test]
fn sub_note_matches_cpp() {
    let summary = std::fs::read_to_string(dir().join("summary.txt")).unwrap();
    let summary: HashMap<&str, (i32, i32)> = summary
        .lines()
        .map(|l| {
            let v: Vec<&str> = l.split_whitespace().collect();
            (v[0], (v[1].parse().unwrap(), v[2].parse().unwrap()))
        })
        .collect();
    let cases = read_cases();
    assert!(cases.len() >= 30);
    let mut failed = Vec::new();
    println!("{:<14} {:>6} {:>6} {:>11} {:>9} {:>9} {:>6}", "case", "blocks", "fin", "max abs", "dB", "rms dB", "first");
    for c in &cases {
        let got = run(c);
        let (blocks, finished) = summary[c.name.as_str()];
        let want = read_f32(&dir().join(format!("{}.f32", c.name)));
        let want_rms = read_f32(&dir().join(format!("{}.rms.f32", c.name)));
        let (max, db) = compare(&got.kept, &want);
        let (_, rms_db) = compare(&got.rms, &want_rms);
        let first = got
            .kept
            .iter()
            .zip(&want)
            .position(|(g, w)| g != w)
            .map(|i| got.kept_blocks[i / (2 * c.i("bs", 256) as usize)]);
        println!(
            "{:<14} {:>6} {:>6} {:>11.3e} {:>9.1} {:>9.1} {:>6}",
            c.name,
            got.blocks,
            got.finished,
            max,
            db,
            rms_db,
            first.map_or("-".to_string(), |b| b.to_string())
        );
        // The reference's fade-in (the first 10 samples of the first block)
        // runs cosf through libmvec's vector variant for samples 1-8, which
        // differs from the scalar cosf in the last bit. Without the global
        // filter that is the only difference; with it, the difference is
        // carried on by the filter state, and the filter itself is not
        // bit-exact (see tests/filters.rs). So: -100 dB, and without the
        // filter, no difference outside the fade-in.
        if !got.filtered {
            let bs = c.i("bs", 256) as usize;
            for (i, (g, w)) in got.kept.iter().zip(&want).enumerate() {
                let (blk, pos) = (i / (2 * bs), i % bs);
                if g != w && (got.kept_blocks[blk] != 0 || pos >= 10) {
                    failed.push(format!("{}: block {} sample {pos}", c.name, got.kept_blocks[blk]));
                    break;
                }
            }
        }
        if got.blocks != blocks || got.finished != finished || db > LIMIT_DB || rms_db > LIMIT_DB {
            failed.push(c.name.clone());
        }
    }
    assert!(failed.is_empty(), "cases off: {failed:?}");
}
