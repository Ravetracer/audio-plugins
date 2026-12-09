//! `SUBnote` (`Synth/SUBnote.*`): one note of the subtractive synth.
//!
//! White noise through a bank of band-pass filters, one chain of
//! `numstages` filters per harmonic. Like [`ADnote`](crate::synth::ad_note),
//! the note takes its parameters and a [`NoteCtx`] as arguments instead of
//! holding references.
//!
//! The arithmetic follows what the reference build (-O3 -ffast-math)
//! computes, checked against its disassembly. GCC regroups several sums and
//! products, differently in different positions of an unrolled or
//! vectorised loop; those spots say so. The filter state feeds back on
//! itself, so a different rounding there would grow into an audible
//! difference within a note.
//!
//! The filter arrays are allocated when the note starts, large enough for
//! every harmonic, so a parameter edit that changes the number of harmonics
//! while the note plays does not allocate in `noteout`.

// Index loops mirror the C++ line by line.
#![allow(clippy::needless_range_loop, clippy::excessive_precision)]

use crate::fastmath::{pow2, powc};
use crate::globals::*;
use crate::misc::watch::NoteKind;
use crate::params::sub_note_parameters::SUBnoteParameters;
use crate::synth::ad_note::NoteCtx;
use crate::synth::envelope::Envelope;
use crate::synth::mod_filter::ModFilter;
use crate::synth::synth_note::{LegatoParams, SynthNoteBase, SynthParams};
use crate::util::{getdetune, prng, rnd, vel_f, INT32_MAX_FLOAT};

/// `RND * 2.0f * PI` as the reference folds it: `prng() * (2 PI / INT32_MAX_FLOAT)`.
const RND_2PI: f32 = 2.925_836_684_042_337_8e-9;
/// `LOG_10`
const LN_10: f32 = crate::globals::LOG_10;
/// `log2f(440.0f)`
const LOG2_440: f32 = 8.781_359_672_546_387;
/// `log2f(3.0f)`
const LOG2_3: f32 = 1.584_962_487_220_764_2;

/// `SUBnote::bpfilter`
#[derive(Clone, Copy, Debug, Default)]
struct Bpfilter {
    // filter parameters
    freq: f32,
    bw: f32,
    amp: f32,
    // filter coefs. b1=0
    a1: f32,
    a2: f32,
    b0: f32,
    b2: f32,
    // filter internal values
    xn1: f32,
    xn2: f32,
    yn1: f32,
    yn2: f32,
}

#[derive(Clone, Debug)]
pub struct SUBnote {
    base: SynthNoteBase,

    // parameters
    stereo: bool,
    /// number of stages of filters
    numstages: i32,
    /// number of harmonics (after the too higher hamonics are removed)
    numharmonics: i32,
    /// the first note's numharmonics, for legato
    firstnumharmonics: i32,
    /// how the harmonics start
    start: i32,
    note_log2_freq: f32,
    BendAdjust: f32,
    OffsetHz: f32,
    panning: f32,
    AmpEnvelope: Option<Envelope>,
    FreqEnvelope: Option<Envelope>,
    BandWidthEnvelope: Option<Envelope>,

    GlobalFilter: Option<ModFilter>,
    GlobalFilterEnvelope: Option<Envelope>,

    // internal values
    NoteEnabled: bool,
    firsttick: bool,
    portamento: Option<usize>,
    volume: f32,
    oldamplitude: f32,
    newamplitude: f32,
    oldreduceamp: f32,

    lfilter: Vec<Bpfilter>,
    rfilter: Vec<Bpfilter>,

    overtone_rolloff: [f32; MAX_SUB_HARMONICS],
    overtone_freq: [f32; MAX_SUB_HARMONICS],

    oldpitchwheel: i32,
    oldbandwidth: i32,
    velocity: f32,
    filterupdate: bool,

    /// `chanOutput`'s stack buffers
    tmprnd: Vec<f32>,
    tmpsmp: Vec<f32>,
}

impl SUBnote {
    pub fn new(
        pars: &mut SUBnoteParameters,
        ctx: &NoteCtx,
        spars: &SynthParams,
        const_power_mixing: bool,
    ) -> Self {
        let bs = ctx.synth.buffersize;
        let mut note = SUBnote {
            base: SynthNoteBase::new(ctx.synth, spars, const_power_mixing),
            stereo: false,
            numstages: 0,
            numharmonics: 0,
            firstnumharmonics: 0,
            start: 0,
            note_log2_freq: 0.0,
            BendAdjust: 0.0,
            OffsetHz: 0.0,
            panning: 0.0,
            AmpEnvelope: None,
            FreqEnvelope: None,
            BandWidthEnvelope: None,
            GlobalFilter: None,
            GlobalFilterEnvelope: None,
            NoteEnabled: true,
            firsttick: false,
            portamento: None,
            volume: 0.0,
            oldamplitude: 0.0,
            newamplitude: 0.0,
            oldreduceamp: 0.0,
            lfilter: Vec::new(),
            rfilter: Vec::new(),
            overtone_rolloff: [0.0; MAX_SUB_HARMONICS],
            overtone_freq: [0.0; MAX_SUB_HARMONICS],
            oldpitchwheel: 0,
            oldbandwidth: 0,
            velocity: 0.0,
            filterupdate: false,
            tmprnd: vec![0.0; bs],
            tmpsmp: vec![0.0; bs],
        };
        note.setup(pars, ctx, spars.velocity, spars.portamento, spars.note_log2_freq, false);
        note
    }

    fn setup_filters(&mut self, pars: &SUBnoteParameters, ctx: &NoteCtx, basefreq: f32, pos: &[i32], automation: bool) -> f32 {
        // how much the amplitude is normalised (because the harmonics)
        let mut reduceamp = 0.0f32;

        for n in 0..self.numharmonics as usize {
            let p = pos[n] as usize;
            let freq = basefreq * pars.POvertoneFreqMult[p];
            self.overtone_freq[n] = freq;
            self.overtone_rolloff[n] = computerolloff(ctx.synth, freq);

            // the bandwidth is not absolute(Hz); it is relative to frequency
            let bw = SUBnoteParameters::convert_bandwidth(
                pars.Pbandwidth as i32,
                self.numstages,
                freq,
                pars.Pbwscale as i32,
                pars.Phrelbw[p] as i32,
            );

            // try to keep same amplitude on all freqs and bw. (empirically)
            let hgain = SUBnoteParameters::convert_harmonic_mag(pars.Phmag[p] as i32, pars.Phmagtype as i32);
            let gain = (hgain as f64 * ((1500.0 / (freq * bw)) as f64).sqrt()) as f32;

            reduceamp += hgain;

            for nph in 0..self.numstages as usize {
                let amp = if nph == 0 { gain } else { 1.0 };
                let idx = nph + n * self.numstages as usize;
                self.initfilter(ctx.synth, Side::Left, idx, freq + self.OffsetHz, bw, amp, hgain, automation);
                if self.stereo {
                    self.initfilter(ctx.synth, Side::Right, idx, freq + self.OffsetHz, bw, amp, hgain, automation);
                }
            }
        }

        if reduceamp < 0.001 {
            reduceamp = 1.0;
        }

        reduceamp
    }

    fn setup(
        &mut self,
        pars: &mut SUBnoteParameters,
        ctx: &NoteCtx,
        velocity_: f32,
        portamento_: Option<usize>,
        note_log2_freq_: f32,
        legato: bool,
    ) {
        self.velocity = velocity_;
        self.portamento = portamento_;
        self.NoteEnabled = true;
        // powf(10.0, Volume / 20.0f): expf(ln 10 * (Volume * 0.05))
        self.volume = powc(LN_10, pars.Volume * (1.0 / 20.0));
        // The float sense is truncated to the byte VelF takes.
        self.volume *= vel_f(velocity_, pars.AmpVelocityScaleFunction as i32 as u8);
        if pars.PPanning != 0 {
            self.panning = pars.PPanning as f32 * (1.0 / 127.0);
        } else if !legato {
            self.panning = rnd();
        }

        if !legato {
            // normal note
            self.numstages = pars.Pnumstages as i32;
            self.stereo = pars.Pstereo;
            self.start = pars.Pstart as i32;
            self.firsttick = true;
        }

        if !pars.Pfixedfreq {
            self.note_log2_freq = note_log2_freq_;
        } else {
            // the fixed freq is enabled
            let fixedfreqET = pars.PfixedfreqET as i32;
            let mut fixedfreq_log2 = LOG2_440;

            if fixedfreqET != 0 {
                // if the frequency varies according the keyboard note
                let tmp_log2 = (note_log2_freq_ - fixedfreq_log2)
                    * (pow2((fixedfreqET - 1) as f32 * (1.0 / 63.0)) - 1.0);
                if fixedfreqET <= 64 {
                    fixedfreq_log2 += tmp_log2;
                } else {
                    fixedfreq_log2 += tmp_log2 * LOG2_3;
                }
            }
            self.note_log2_freq = fixedfreq_log2;
        }

        let BendAdj = pars.PBendAdjust as i32 - 64;
        if BendAdj % 24 == 0 {
            self.BendAdjust = (BendAdj / 24) as f32;
        } else {
            self.BendAdjust = BendAdj as f32 * (1.0 / 24.0);
        }
        let offset_val = (pars.POffsetHz as i32 - 64) as f32 * (1.0 / 64.0);
        // 15 * (x * sqrt|x|), regrouped by the reference
        self.OffsetHz = (offset_val * 15.0) * offset_val.abs().sqrt();
        let detune = getdetune(pars.PDetuneType, pars.PCoarseDetune, pars.PDetune);

        self.note_log2_freq += detune * (1.0 / 1200.0); // detune

        let basefreq = pow2(self.note_log2_freq);

        let mut pos = [0i32; MAX_SUB_HARMONICS];
        let harmonics = pars.active_harmonics(&mut pos);

        if !legato {
            // normal note
            self.numharmonics = harmonics;
            self.firstnumharmonics = harmonics;
        } else if harmonics > self.firstnumharmonics {
            self.numharmonics = self.firstnumharmonics;
        } else {
            self.numharmonics = harmonics;
        }

        if self.numharmonics == 0 {
            self.NoteEnabled = false;
            return;
        }

        if !legato {
            // normal note: zeroed filters, with room for every harmonic
            let cap = self.numstages.max(0) as usize * MAX_SUB_HARMONICS;
            let len = (self.numstages * self.numharmonics) as usize;
            self.lfilter = Vec::with_capacity(cap);
            self.lfilter.resize(len, Bpfilter::default());
            if self.stereo {
                self.rfilter = Vec::with_capacity(cap);
                self.rfilter.resize(len, Bpfilter::default());
            }
        }

        // how much the amplitude is normalised (because the harmonics)
        let reduceamp = self.setup_filters(pars, ctx, basefreq, &pos, legato);
        self.oldreduceamp = reduceamp;
        self.volume /= reduceamp;

        self.oldpitchwheel = 0;
        self.oldbandwidth = 64;

        if !legato {
            // normal note
            if !pars.Pfixedfreq {
                self.initparameters(pars, ctx, basefreq);
            } else {
                let freq = pow2(note_log2_freq_);
                self.initparameters(pars, ctx, (basefreq * (1.0 / 440.0)) * freq);
            }
        } else if let Some(gf) = self.GlobalFilter.as_mut() {
            if !pars.Pfixedfreq {
                gf.update_note_freq(&pars.GlobalFilter, basefreq);
            } else {
                let freq = pow2(note_log2_freq_);
                gf.update_note_freq(&pars.GlobalFilter, (basefreq * (1.0 / 440.0)) * freq);
            }
            gf.update_sense(
                self.velocity,
                pars.PGlobalFilterVelocityScale,
                pars.PGlobalFilterVelocityScaleFunction,
            );
        }
    }

    /// `cloneLegato()`. The clone is built with the default
    /// `constPowerMixing` (true), as in the C++.
    pub fn clone_legato(&self, pars: &mut SUBnoteParameters, ctx: &NoteCtx) -> SUBnote {
        let sp = SynthParams {
            velocity: self.velocity,
            portamento: self.portamento,
            note_log2_freq: self.base.legato.param.note_log2_freq,
            quiet: true,
            seed: self.base.legato.param.seed,
        };
        SUBnote::new(pars, ctx, &sp, true)
    }

    pub fn legatonote(&mut self, pars: &mut SUBnoteParameters, ctx: &NoteCtx, lpars: &LegatoParams) {
        // Manage legato stuff
        if self.base.legato.update(lpars) {
            return;
        }

        self.setup(pars, ctx, lpars.velocity, lpars.portamento, lpars.note_log2_freq, true);
    }

    fn kill_note(&mut self) {
        // The envelopes and the filter stay: the C++ frees them, and a
        // releasekey() after this would read freed memory there.
        self.NoteEnabled = false;
    }

    /// Initialises one filter of the left or right bank.
    fn initfilter(
        &mut self,
        synth: &SynthT,
        side: Side,
        idx: usize,
        freq: f32,
        bw: f32,
        amp: f32,
        mag: f32,
        automation: bool,
    ) {
        let start = self.start;
        let filter = match side {
            Side::Left => &mut self.lfilter[idx],
            Side::Right => &mut self.rfilter[idx],
        };
        if !automation {
            filter.xn1 = 0.0;
            filter.xn2 = 0.0;

            if start == 0 {
                filter.yn1 = 0.0;
                filter.yn2 = 0.0;
            } else {
                let mut a = mag * 0.1; // empirically
                let p = prng() as f32 * RND_2PI;
                if start == 1 {
                    // a *= RND, as (a / INT32_MAX_FLOAT) * prng()
                    a = (a * (1.0 / INT32_MAX_FLOAT)) * prng() as f32;
                }
                filter.yn1 = a * p.cos();
                filter.yn2 = a * ((freq * (2.0 * PI)) / synth.samplerate_f + p).cos();

                // correct the error of computation the start amplitude
                // at very high frequencies
                if freq > synth.samplerate_f * 0.96 {
                    filter.yn1 = 0.0;
                    filter.yn2 = 0.0;
                }
            }
        }

        filter.amp = amp;
        filter.freq = freq;
        filter.bw = bw;

        if !automation {
            computefiltercoefs(synth, filter, freq, bw, 1.0);
        } else {
            self.filterupdate = true;
        }
    }

    /// Initialises the envelopes and the global filter, then computes the
    /// first parameters.
    fn initparameters(&mut self, pars: &mut SUBnoteParameters, ctx: &NoteCtx, freq: f32) {
        let dt = ctx.synth.dt();
        self.AmpEnvelope = Some(Envelope::new(&mut pars.AmpEnvelope, freq, dt));

        if pars.PFreqEnvelopeEnabled {
            self.FreqEnvelope = Some(Envelope::new(&mut pars.FreqEnvelope, freq, dt));
        }

        if pars.PBandWidthEnvelopeEnabled {
            self.BandWidthEnvelope = Some(Envelope::new(&mut pars.BandWidthEnvelope, freq, dt));
        }

        if pars.PGlobalFilterEnabled {
            self.GlobalFilterEnvelope = Some(Envelope::new(&mut pars.GlobalFilterEnvelope, freq, dt));

            let mut gf = ModFilter::new(&pars.GlobalFilter, ctx.synth, self.stereo, freq);
            gf.update_sense(
                self.velocity,
                pars.PGlobalFilterVelocityScale,
                pars.PGlobalFilterVelocityScaleFunction,
            );
            // addMod(GlobalFilterEnvelope): passed to update() below
            self.GlobalFilter = Some(gf);
        }
        self.computecurrentparameters(pars, ctx);
        self.oldamplitude = self.newamplitude;
    }

    /// Computes the parameters of the note for each tick.
    fn computecurrentparameters(&mut self, pars: &SUBnoteParameters, ctx: &NoteCtx) {
        let synth = ctx.synth;
        let ctl = ctx.ctl;

        // Recompute parameters for realtime automation
        if pars.last_update_timestamp == ctx.time.time() {
            let mut pos = [0i32; MAX_SUB_HARMONICS];
            let harmonics = pars.active_harmonics(&mut pos);

            let delta_harmonics = harmonics != self.numharmonics;
            if delta_harmonics {
                // Within the capacity reserved at the start of the note.
                self.numharmonics = harmonics;
                self.firstnumharmonics = harmonics;
                let len = (self.numstages * self.numharmonics) as usize;
                self.lfilter.clear();
                self.lfilter.resize(len, Bpfilter::default());
                self.rfilter.clear();
                if self.stereo {
                    self.rfilter.resize(len, Bpfilter::default());
                }
            }

            let basefreq = pow2(self.note_log2_freq);
            let reduceamp = self.setup_filters(pars, ctx, basefreq, &pos, !delta_harmonics);
            self.volume = self.volume * self.oldreduceamp / reduceamp;
            self.oldreduceamp = reduceamp;
        }

        if self.FreqEnvelope.is_some()
            || self.BandWidthEnvelope.is_some()
            || self.oldpitchwheel != ctl.pitchwheel.data
            || self.oldbandwidth != ctl.bandwidth.data
            || self.portamento.is_some()
            || self.filterupdate
        {
            let mut envfreq = 1.0f32;
            let mut envbw = 1.0f32;

            if let Some(env) = self.FreqEnvelope.as_mut() {
                envfreq = env.envout() * (1.0 / 1200.0);
                envfreq = pow2(envfreq);
            }

            envfreq *= ctl.pitchwheel.relfreq.powf(self.BendAdjust); // pitch wheel

            // Update frequency while portamento is converging
            if let Some(slot) = self.portamento {
                match ctx.portamento.get(slot).and_then(|p| p.as_ref()) {
                    Some(p) => {
                        envfreq *= pow2(p.portamento.freqdelta_log2);
                        if !p.portamento.active {
                            // the portamento has finished
                            self.portamento = None;
                        }
                    }
                    None => self.portamento = None,
                }
            }

            if let Some(env) = self.BandWidthEnvelope.as_mut() {
                envbw = env.envout();
                envbw = pow2(envbw);
            }

            envbw *= ctl.bandwidth.relbw; // bandwidth controller

            // Recompute High Frequency Dampening Terms
            for n in 0..self.numharmonics as usize {
                self.overtone_rolloff[n] = computerolloff(synth, self.overtone_freq[n] * envfreq);
            }

            // Recompute Filter Coefficients
            let tmpgain = (1.0 / ((envbw * envfreq) as f64).sqrt()) as f32;
            let (nh, ns) = (self.numharmonics as usize, self.numstages as usize);
            computeallfiltercoefs(synth, &mut self.lfilter, nh, ns, envfreq, envbw, tmpgain);
            if self.stereo {
                computeallfiltercoefs(synth, &mut self.rfilter, nh, ns, envfreq, envbw, tmpgain);
            }

            self.oldbandwidth = ctl.bandwidth.data;
            self.oldpitchwheel = ctl.pitchwheel.data;
            self.filterupdate = false;
        }
        // volume * env * 2, as (volume + volume) * env
        let env_db = self.AmpEnvelope.as_mut().map_or(0.0, |e| e.envout_db());
        self.newamplitude = (self.volume + self.volume) * env_db;

        // Filter
        if let Some(gf) = self.GlobalFilter.as_mut() {
            let relfreq = self.base.get_filter_cutoff_rel_freq(ctl);
            gf.update(
                &pars.GlobalFilter,
                synth,
                ctx.time,
                relfreq,
                ctl.filterq.relq,
                self.GlobalFilterEnvelope.as_mut(),
                None,
            );
        }
    }

    /// Computes one buffer. Returns false if the note is finished.
    pub fn noteout(
        &mut self,
        pars: &mut SUBnoteParameters,
        ctx: &NoteCtx,
        outl: &mut [f32],
        outr: &mut [f32],
    ) -> bool {
        let synth = ctx.synth;
        let bs = synth.buffersize;
        outl[..bs].copy_from_slice(&synth.denormalkillbuf[..bs]);
        outr[..bs].copy_from_slice(&synth.denormalkillbuf[..bs]);

        if !self.NoteEnabled {
            return false;
        }

        let (nh, ns) = (self.numharmonics as usize, self.numstages as usize);
        if self.stereo {
            chan_output(&mut outl[..bs], &mut self.lfilter, &self.overtone_rolloff, nh, ns, &mut self.tmprnd, &mut self.tmpsmp);
            chan_output(&mut outr[..bs], &mut self.rfilter, &self.overtone_rolloff, nh, ns, &mut self.tmprnd, &mut self.tmpsmp);

            if let Some(gf) = self.GlobalFilter.as_mut() {
                gf.filter(&mut outl[..bs], Some(&mut outr[..bs]));
            }
        } else {
            chan_output(&mut outl[..bs], &mut self.lfilter, &self.overtone_rolloff, nh, ns, &mut self.tmprnd, &mut self.tmpsmp);

            if let Some(gf) = self.GlobalFilter.as_mut() {
                gf.filter(&mut outl[..bs], None);
            }

            outr[..bs].copy_from_slice(&outl[..bs]);
        }
        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Sub, "filter", &outl[..bs]);
        }
        if self.firsttick {
            fade_in(&mut outl[..bs], &mut outr[..bs]);
            self.firsttick = false;
        }
        // compute panning factors
        let (pan_l, pan_r) = if self.base.const_power_mixing() {
            // sqrt 3dB constant power mode
            ((1.0 - self.panning).sqrt(), self.panning.sqrt())
        } else {
            // compatibility mode
            (1.0 - self.panning, self.panning)
        };

        apply_amplitude(&mut outl[..bs], &mut outr[..bs], self.oldamplitude, self.newamplitude, pan_l, pan_r);

        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Sub, "amp_int", &outl[..bs]);
        }
        self.oldamplitude = self.newamplitude;
        self.computecurrentparameters(pars, ctx);

        // Apply legato-specific sound signal modifications
        if let Some(lp) = self.base.legato.apply(bs, outl, outr) {
            self.legatonote(pars, ctx, &lp);
        }
        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Sub, "legato", &outl[..bs]);
        }

        // Check if the note needs to be computed more
        if self.AmpEnvelope.as_ref().is_some_and(|e| e.finished()) {
            // fade-out; the reference computes i * (1 / buffersize_f)
            let inv = 1.0 / synth.buffersize_f;
            for i in 0..bs {
                let tmp = 1.0 - i as f32 * inv;
                outl[i] *= tmp;
                outr[i] *= tmp;
            }
            self.kill_note();
        }
        true
    }

    /// Release Key (Note Off)
    pub fn releasekey(&mut self) {
        // Zyn would dereference a null AmpEnvelope for a note that never
        // started (no harmonics); here that is a no-op.
        if let Some(e) = self.AmpEnvelope.as_mut() {
            e.releasekey();
        }
        if let Some(e) = self.FreqEnvelope.as_mut() {
            e.releasekey();
        }
        if let Some(e) = self.BandWidthEnvelope.as_mut() {
            e.releasekey();
        }
        if let Some(e) = self.GlobalFilterEnvelope.as_mut() {
            e.releasekey();
        }
    }

    /// Check if the note is finished
    pub fn finished(&self) -> bool {
        !self.NoteEnabled
    }

    pub fn entomb(&mut self) {
        if let Some(e) = self.AmpEnvelope.as_mut() {
            e.force_finish();
        }
    }

    pub fn base(&self) -> &SynthNoteBase {
        &self.base
    }

    pub fn base_mut(&mut self) -> &mut SynthNoteBase {
        &mut self.base
    }
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
}

/// Compute the filters coefficients
fn computefiltercoefs(synth: &SynthT, filter: &mut Bpfilter, freq: f32, bw: f32, gain: f32) {
    let lim = synth.samplerate_f * 0.5 - 200.0;
    // minss
    let freq = if lim < freq { lim } else { freq };

    let omega = (freq * (2.0 * PI)) / synth.samplerate_f;
    let sn = omega.sin();
    let cs = omega.cos();
    // sinh is the double one, as the C++ calls it
    let x = ((bw * (LOG_2 * 0.5)) * omega) / sn;
    let mut alpha = (sn as f64 * (x as f64).sinh()) as f32;

    // if(alpha > 1) alpha = 1; if(alpha > bw) alpha = bw; as two minss
    let lim_a = if bw < 1.0 { bw } else { 1.0 };
    alpha = if alpha < lim_a { alpha } else { lim_a };

    let inv = 1.0 / (alpha + 1.0);
    filter.b0 = (alpha * inv) * (gain * filter.amp);
    filter.b2 = -filter.b0;
    filter.a1 = (-2.0 * cs) * inv;
    filter.a2 = (1.0 - alpha) * inv;
}

/// Compute how much to reduce amplitude near nyquist or subaudible
/// frequencies. The cosine arguments are computed in double (`M_PI`).
fn computerolloff(synth: &SynthT, freq: f32) -> f32 {
    const LOWER_LIMIT: f32 = 10.0;
    const LOWER_WIDTH: f32 = 10.0;
    const UPPER_WIDTH: f32 = 200.0;
    let upper_limit = synth.samplerate as f32 * 0.5;

    if freq > LOWER_LIMIT + LOWER_WIDTH && freq < upper_limit - UPPER_WIDTH {
        return 1.0;
    }
    if freq <= LOWER_LIMIT || freq >= upper_limit {
        return 0.0;
    }
    let c = if freq <= LOWER_LIMIT + LOWER_WIDTH {
        (((freq - LOWER_LIMIT) as f64 * (std::f64::consts::PI / 10.0)) as f32).cos()
    } else {
        (((freq - upper_limit) as f64 * (std::f64::consts::PI / 200.0)) as f32).cos()
    };
    (1.0 - c) * 0.5
}

fn computeallfiltercoefs(
    synth: &SynthT,
    filters: &mut [Bpfilter],
    numharmonics: usize,
    numstages: usize,
    envfreq: f32,
    envbw: f32,
    gain: f32,
) {
    for n in 0..numharmonics {
        for nph in 0..numstages {
            let f = &mut filters[nph + n * numstages];
            let (freq, bw) = (f.freq * envfreq, f.bw * envbw);
            computefiltercoefs(synth, f, freq, bw, if nph == 0 { gain } else { 1.0 });
        }
    }
}

/// `SUBnote::filter`: one band-pass filter over a buffer.
///
/// The C++ steps through the buffer eight samples at a time (it asserts
/// that the buffer size is a multiple of 8). The reference keeps the state
/// in registers across those eight and regroups the four products of each
/// step; which pairs are added first depends on the position in the group:
///
/// - position 0: `(x b0 + y1 c2) + (x2 b2 + y2 c3)`
/// - position 1: `(x b0 + y2 c3) + (x2 b2 + y1 c2)`
/// - positions 2-7: `(x b0 + x2 b2) + (y1 c2 + y2 c3)`
///
/// with `c2 = -a1`, `c3 = -a2`, `y1`/`y2` the previous two outputs and `x2`
/// the input two samples back.
fn filter(filter: &mut Bpfilter, smps: &mut [f32]) {
    let c0 = filter.b0;
    let c1 = filter.b2;
    let c2 = -filter.a1;
    let c3 = -filter.a2;
    let (mut x1, mut x2, mut y1, mut y2) = (filter.xn1, filter.xn2, filter.yn1, filter.yn2);

    // SubFilterA/B of the C++ alternate which slot of the state holds the
    // newer value; after each pair they are back in place. Here x1/y1 are
    // always the newer input/output.
    for chunk in smps.as_chunks_mut::<8>().0 {
        for (k, s) in chunk.iter_mut().enumerate() {
            let x = *s;
            let y = match k {
                0 => (x * c0 + y1 * c2) + (x2 * c1 + y2 * c3),
                1 => (x * c0 + y2 * c3) + (x2 * c1 + y1 * c2),
                _ => (x * c0 + x2 * c1) + (y1 * c2 + y2 * c3),
            };
            x2 = x1;
            x1 = x;
            y2 = y1;
            y1 = y;
            *s = y;
        }
    }
    filter.xn1 = x1;
    filter.xn2 = x2;
    filter.yn1 = y1;
    filter.yn2 = y2;
}

/// `chanOutput`: noise through every harmonic's filter chain, summed.
fn chan_output(
    out: &mut [f32],
    bp: &mut [Bpfilter],
    rolloff: &[f32; MAX_SUB_HARMONICS],
    numharmonics: usize,
    numstages: usize,
    tmprnd: &mut [f32],
    tmpsmp: &mut [f32],
) {
    // Initialize Random Input
    for r in tmprnd.iter_mut() {
        *r = rnd() * 2.0 - 1.0;
    }

    // For each harmonic apply the filter on the random input stream
    // Sum the filter outputs to obtain the output signal
    for n in 0..numharmonics {
        let rolloff = rolloff[n];
        tmpsmp.copy_from_slice(tmprnd);

        for nph in 0..numstages {
            filter(&mut bp[nph + n * numstages], tmpsmp);
        }

        for (o, s) in out.iter_mut().zip(tmpsmp.iter()) {
            *o += *s * rolloff;
        }
    }
}

/// The fade-in of the first buffer: `0.5 - 0.5 cos(i / n PI)` over the
/// first `n = min(10, buffersize)` samples.
///
/// The reference computes `(1 - cos(x)) * 0.5` and vectorises the loop for
/// buffers larger than 4: the first `4 * ((n - 1) / 4)` samples after the
/// first take `x = (1/n) * (i PI)` through glibc's vector `cosf`
/// (libmvec), the rest `x = ((1/n) PI) * i` through the scalar one. The
/// vector `cosf` is not available here; the scalar one differs from it by
/// at most a few ulp, which changes these few samples of the first buffer in
/// their last bits and nothing after them. Sample 0 is set to zero.
fn fade_in(outl: &mut [f32], outr: &mut [f32]) {
    let bs = outl.len();
    if bs == 0 {
        return;
    }
    let n = bs.min(10);
    let inv = 1.0 / n as f32;
    outl[0] = 0.0;
    outr[0] = 0.0;
    let vectorised = if bs > 4 { 4 * ((n - 1) >> 2) } else { n - 1 };
    for i in 1..n {
        let x = if i <= vectorised { inv * (i as f32 * PI) } else { (inv * PI) * i as f32 };
        let ampfadein = (1.0 - x.cos()) * 0.5;
        outl[i] *= ampfadein;
        outr[i] *= ampfadein;
    }
}

/// The amplitude and the panning, with interpolation when the amplitude
/// changes. Written for buffer sizes that are a multiple of 4 (the C++
/// asserts a multiple of 8), as the reference vectorises it:
///
/// - constant: sample 0 is `(out * new) * pan`, the rest `out * (new * pan)`;
/// - interpolated, with `vol(i) = ((new - old) * (1 / bs)) * i + old`:
///   sample 0 is `(out * old) * pan`, the last `(out * vol) * pan`, the
///   others `(out * pan) * vol`.
fn apply_amplitude(outl: &mut [f32], outr: &mut [f32], old: f32, new: f32, pan_l: f32, pan_r: f32) {
    let bs = outl.len();
    if bs == 0 {
        return;
    }
    if above_amplitude_threshold(old, new) {
        // Amplitude interpolation
        let step = (new - old) * (1.0 / bs as f32);
        outl[0] = (outl[0] * old) * pan_l;
        outr[0] = (outr[0] * old) * pan_r;
        for i in 1..bs {
            let tmpvol = step * i as f32 + old;
            if i == bs - 1 {
                outl[i] = (outl[i] * tmpvol) * pan_l;
                outr[i] = (outr[i] * tmpvol) * pan_r;
            } else {
                outl[i] = (outl[i] * pan_l) * tmpvol;
                outr[i] = (outr[i] * pan_r) * tmpvol;
            }
        }
    } else {
        outl[0] = (outl[0] * new) * pan_l;
        outr[0] = (outr[0] * new) * pan_r;
        let (gl, gr) = (new * pan_l, new * pan_r);
        for i in 1..bs {
            outl[i] *= gl;
            outr[i] *= gr;
        }
    }
}
