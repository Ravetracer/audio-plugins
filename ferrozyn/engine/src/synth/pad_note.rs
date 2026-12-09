//! `PADnote` (`Synth/PADnote.*`): one note of the PADsynth, which plays the
//! sample tables `PADnoteParameters` generated.
//!
//! The C++ note holds a reference to its `PADnoteParameters`; here every
//! call that reads them takes them as an argument, together with a
//! [`NoteCtx`]. All buffers a note needs are allocated when it starts.
//!
//! Arithmetic follows the reference build (-ffast-math): divisions by
//! constants are multiplications by reciprocals, `powf(10, x)` is
//! `expf(ln10 * x)`, and the amplitude loops keep the operand order of the
//! vectorised reference.

#![allow(clippy::needless_range_loop, clippy::excessive_precision)]

use crate::misc::watch::NoteKind;
use crate::globals::{FADEIN_ADJUSTMENT_SCALE, PAD_MAX_SAMPLES, PI, above_amplitude_threshold, f2i};
use crate::params::pad_note_parameters::PADnoteParameters;
use crate::synth::ad_note::NoteCtx;
use crate::synth::envelope::Envelope;
use crate::synth::lfo::LFO;
use crate::synth::mod_filter::ModFilter;
use crate::synth::synth_note::{LegatoParams, SynthNoteBase, SynthParams};
use crate::util::{getdetune, rnd, vel_f};

/// `log2f(440.0f)` as the reference folds it.
const LOG2_440: f32 = 8.781_359_672_546_387;

#[derive(Clone, Copy, Debug, Default)]
struct Punch {
    Enabled: bool,
    /// start value of the Punch
    initialvalue: f32,
    /// how the punch amplitude changes on each sample
    dt: f32,
    t: f32,
}

/// The runtime objects of `PADnote::NoteGlobalPar`.
#[derive(Clone, Debug)]
struct GlobalRt {
    FreqEnvelope: Envelope,
    FreqLfo: LFO,
    AmpEnvelope: Envelope,
    AmpLfo: LFO,
    GlobalFilter: ModFilter,
    FilterEnvelope: Envelope,
    FilterLfo: LFO,
}

/// Everything of the note except [`GlobalRt`].
#[derive(Clone, Debug)]
struct NoteState {
    base: SynthNoteBase,
    interpolation: i32,
    portamento: Option<usize>,
    velocity: f32,
    finished_: bool,
    note_log2_freq: f32,
    BendAdjust: f32,
    OffsetHz: f32,
    firsttime: bool,
    realfreq: f32,

    nsample: usize,
    poshi_l: i32,
    poshi_r: i32,
    poslo: f32,

    // NoteGlobalPar's plain values
    /// cents
    Detune: f32,
    /// [ 0 .. 1 ]
    Panning: f32,
    Fadein_adjustment: f32,
    Volume: f32,
    Punch: Punch,

    globaloldamplitude: f32,
    globalnewamplitude: f32,

    /// `synth.samplerate_f`, for `setup()` on a legato call.
    samplerate_f_cache: f32,
}

#[derive(Clone, Debug)]
pub struct PADnote {
    st: NoteState,
    g: GlobalRt,
}

impl NoteState {
    /// The part of `setup()` before the envelopes and LFOs are built.
    /// Returns the note's base frequency.
    fn setup_freq(
        &mut self,
        pars: &PADnoteParameters,
        velocity_: f32,
        portamento_: Option<usize>,
        note_log2_freq_: f32,
        legato: bool,
    ) -> f32 {
        self.portamento = portamento_;
        self.velocity = velocity_;
        self.finished_ = false;

        let basefreq;
        if !pars.Pfixedfreq {
            self.note_log2_freq = note_log2_freq_;
            basefreq = self.note_log2_freq.exp2();
        } else {
            // the fixed freq is enabled
            let fixedfreqET = pars.PfixedfreqET as i32;
            let mut fixedfreq_log2 = LOG2_440;

            if fixedfreqET != 0 {
                // if the frequency varies according the keyboard note
                let mut tmp_log2 =
                    (note_log2_freq_ - fixedfreq_log2) * (((fixedfreqET - 1) as f32 * (1.0 / 63.0)).exp2() - 1.0);
                if fixedfreqET > 64 {
                    tmp_log2 *= 1.584_962_5; // log2f(3.0f)
                }
                fixedfreq_log2 += tmp_log2;
                self.note_log2_freq = fixedfreq_log2;
                basefreq = self.note_log2_freq.exp2();
            } else {
                self.note_log2_freq = fixedfreq_log2;
                // powf(2, log2f(440)), folded by the compiler
                basefreq = 440.0;
            }
        }

        let BendAdj = pars.PBendAdjust as i32 - 64;
        if BendAdj % 24 == 0 {
            self.BendAdjust = (BendAdj / 24) as f32;
        } else {
            self.BendAdjust = BendAdj as f32 * (1.0 / 24.0);
        }
        let offset_val = (pars.POffsetHz as i32 - 64) as f32 * (1.0 / 64.0);
        self.OffsetHz = (offset_val * 15.0) * offset_val.abs().sqrt();
        if !legato {
            self.firsttime = true;
        }
        self.realfreq = basefreq;
        if !legato {
            self.Detune = getdetune(pars.PDetuneType, pars.PCoarseDetune, pars.PDetune);
        }

        // find out the closest note
        let log2freq = self.Detune * (1.0 / 1200.0) + self.note_log2_freq;
        let mut mindist = (log2freq - (pars.sample[0].basefreq + 0.0001).log2()).abs();
        self.nsample = 0;
        for i in 1..PAD_MAX_SAMPLES {
            if pars.sample[i].smp.is_none() {
                break;
            }
            let dist = (log2freq - (pars.sample[i].basefreq + 0.0001).log2()).abs();

            if dist < mindist {
                self.nsample = i;
                mindist = dist;
            }
        }

        let mut size = pars.sample[self.nsample].size;
        if size == 0 {
            size = 1;
        }

        if !legato {
            // not sure
            self.poshi_l = (rnd() * (size - 1) as f32) as i32;
            if pars.PStereo {
                self.poshi_r = (self.poshi_l + size / 2) % size;
            } else {
                self.poshi_r = self.poshi_l;
            }
            self.poslo = 0.0;
        }

        if pars.PPanning != 0 {
            self.Panning = pars.PPanning as f32 * (1.0 / 128.0);
        } else if !legato {
            self.Panning = rnd();
        }

        if !legato {
            self.Fadein_adjustment = pars.Fadein_adjustment as f32 * (1.0 / FADEIN_ADJUSTMENT_SCALE as f32);
            self.Fadein_adjustment *= self.Fadein_adjustment;
            if pars.PPunchStrength != 0 {
                self.Punch.Enabled = true;
                self.Punch.t = 1.0; // start from 1.0f and to 0.0f
                self.Punch.initialvalue = ((pars.PPunchStrength as f32 * (1.5 * (1.0 / 127.0)) * 2.3025851).exp()
                    - 1.0)
                    * vel_f(self.velocity, pars.PPunchVelocitySensing);
                // 0.1f .. 100 ms; the 1/10000 is folded into dt below
                let time = (pars.PPunchTime as f32 * (3.0 * (1.0 / 127.0)) * 2.3025851).exp();
                // 440 / powf(2, note_log2_freq_)
                let stretch = (440.0 * (-note_log2_freq_).exp2()).powf(pars.PPunchStretch as f32 * (1.0 / 64.0));
                self.Punch.dt = 1.0 / ((0.0001 * self.samplerate_f()) * (stretch * time));
            } else {
                self.Punch.Enabled = false;
            }
        }
        basefreq
    }

    /// The `NoteGlobalPar.Volume` line of `setup()`.
    fn setup_volume(&mut self, pars: &PADnoteParameters) {
        self.Volume = (vel_f(self.velocity, pars.PAmpVelocityScaleFunction)
            * (-2.3025851_f32 * ((1.0 - pars.PVolume as f32 * (1.0 / 96.0)) * 3.0)).exp())
            * 4.0;
    }

    fn samplerate_f(&self) -> f32 {
        self.samplerate_f_cache
    }
}

impl PADnote {
    /// `PADnote(parameters, pars, interpolation, wm, prefix,
    /// constPowerMixing)`. `interpolation` is the master's setting (0
    /// linear, otherwise cubic).
    pub fn new(
        pars: &mut PADnoteParameters,
        ctx: &NoteCtx,
        spars: &SynthParams,
        interpolation: i32,
        const_power_mixing: bool,
    ) -> Self {
        let synth = ctx.synth;
        let mut st = NoteState {
            base: SynthNoteBase::new(synth, spars, const_power_mixing),
            interpolation,
            portamento: None,
            velocity: 0.0,
            finished_: false,
            note_log2_freq: 0.0,
            BendAdjust: 0.0,
            OffsetHz: 0.0,
            firsttime: true,
            realfreq: 0.0,
            nsample: 0,
            poshi_l: 0,
            poshi_r: 0,
            poslo: 0.0,
            Detune: 0.0,
            Panning: 0.0,
            Fadein_adjustment: 0.0,
            Volume: 0.0,
            Punch: Punch::default(),
            globaloldamplitude: 0.0,
            globalnewamplitude: 0.0,
            samplerate_f_cache: synth.samplerate_f,
        };

        // setup(..., legato = false)
        let basefreq = st.setup_freq(pars, spars.velocity, spars.portamento, spars.note_log2_freq, false);

        let FreqEnvelope = Envelope::new(&mut pars.FreqEnvelope, basefreq, synth.dt());
        let FreqLfo = LFO::new(&pars.FreqLfo, basefreq, ctx.time);
        let mut AmpEnvelope = Envelope::new(&mut pars.AmpEnvelope, basefreq, synth.dt());
        let mut AmpLfo = LFO::new(&pars.AmpLfo, basefreq, ctx.time);

        st.setup_volume(pars);

        AmpEnvelope.envout_db(); // discard the first envelope output
        let envdb = AmpEnvelope.envout_db();
        let amplfo = AmpLfo.amplfoout(&pars.AmpLfo, ctx.time);
        st.globalnewamplitude = (amplfo * envdb) * st.Volume;
        st.globaloldamplitude = st.globalnewamplitude;

        let GlobalFilter = ModFilter::new(&pars.GlobalFilter, synth, true, basefreq);
        // setup mod
        let FilterEnvelope = Envelope::new(&mut pars.FilterEnvelope, basefreq, synth.dt());
        let FilterLfo = LFO::new(&pars.FilterLfo, basefreq, ctx.time);

        let mut note = PADnote {
            st,
            g: GlobalRt { FreqEnvelope, FreqLfo, AmpEnvelope, AmpLfo, GlobalFilter, FilterEnvelope, FilterLfo },
        };
        note.setup_tail(pars, basefreq);
        note
    }

    /// The end of `setup()`: the filter's velocity sensing and note
    /// frequency, and the check for a missing sample.
    fn setup_tail(&mut self, pars: &PADnoteParameters, basefreq: f32) {
        let flt = &mut self.g.GlobalFilter;
        flt.update_sense(self.st.velocity, pars.PFilterVelocityScale, pars.PFilterVelocityScaleFunction);
        flt.update_note_freq(&pars.GlobalFilter, basefreq);

        if pars.sample[self.st.nsample].smp.is_none() {
            self.st.finished_ = true;
        }
    }

    /// `cloneLegato()`. Zyn quirk: the clone is built with the default
    /// `constPowerMixing` (true), whatever the original had.
    pub fn clone_legato(&self, pars: &mut PADnoteParameters, ctx: &NoteCtx) -> PADnote {
        let sp = SynthParams {
            velocity: self.st.velocity,
            portamento: self.st.portamento,
            note_log2_freq: self.st.base.legato.param.note_log2_freq,
            quiet: true,
            seed: self.st.base.legato.param.seed,
        };
        PADnote::new(pars, ctx, &sp, self.st.interpolation, true)
    }

    pub fn legatonote(&mut self, pars: &PADnoteParameters, lpars: &LegatoParams) {
        // Manage legato stuff
        if self.st.base.legato.update(lpars) {
            return;
        }

        // setup(..., legato = true)
        let basefreq = self.st.setup_freq(pars, lpars.velocity, lpars.portamento, lpars.note_log2_freq, true);
        self.st.setup_volume(pars);
        self.setup_tail(pars, basefreq);
    }

    fn computecurrentparameters(&mut self, pars: &PADnoteParameters, ctx: &NoteCtx) {
        let ctl = ctx.ctl;
        let time = ctx.time;
        let PADnote { st, g } = self;

        let relfreq = st.base.get_filter_cutoff_rel_freq(ctl);
        let env = g.FreqEnvelope.envout();
        let lfo = g.FreqLfo.lfoout(&pars.FreqLfo, time);
        // 0.01 * (...) / 12 is folded into one factor
        let globalpitch = lfo * ctl.modwheel.relmod + (env + st.Detune);
        st.globaloldamplitude = st.globalnewamplitude;
        let envdb = g.AmpEnvelope.envout_db();
        let amplfo = g.AmpLfo.amplfoout(&pars.AmpLfo, time);
        st.globalnewamplitude = (amplfo * envdb) * st.Volume;

        g.GlobalFilter.update(
            &pars.GlobalFilter,
            ctx.synth,
            time,
            relfreq,
            ctl.filterq.relq,
            Some(&mut g.FilterEnvelope),
            Some((&mut g.FilterLfo, &pars.FilterLfo)),
        );

        // compute the portamento, if it is used by this note
        let mut portamentofreqdelta_log2 = 0.0;
        if let Some(slot) = st.portamento {
            // this voice use portamento
            match ctx.portamento.get(slot).and_then(|p| p.as_ref()) {
                Some(p) => {
                    portamentofreqdelta_log2 = p.portamento.freqdelta_log2;
                    if !p.portamento.active {
                        // the portamento has finished
                        st.portamento = None; // this note is no longer "portamented"
                    }
                }
                None => st.portamento = None,
            }
        }

        st.realfreq = ((st.note_log2_freq + globalpitch * (1.0 / 1200.0)) + portamentofreqdelta_log2).exp2()
            * ctl.pitchwheel.relfreq.powf(st.BendAdjust)
            + st.OffsetHz;
    }

    fn compute_linear(
        &mut self,
        pars: &PADnoteParameters,
        outl: &mut [f32],
        outr: &mut [f32],
        freqhi: i32,
        freqlo: f32,
        bs: usize,
    ) {
        let st = &mut self.st;
        let sample = &pars.sample[st.nsample];
        let Some(smps) = sample.smp.as_deref() else {
            st.finished_ = true;
            return;
        };
        let size = sample.size;
        for i in 0..bs {
            st.poshi_l += freqhi;
            st.poshi_r += freqhi;
            st.poslo += freqlo;
            if st.poslo >= 1.0 {
                st.poshi_l += 1;
                st.poshi_r += 1;
                st.poslo -= 1.0;
            }
            if st.poshi_l >= size {
                st.poshi_l %= size;
            }
            if st.poshi_r >= size {
                st.poshi_r %= size;
            }

            let l = st.poshi_l as usize;
            let r = st.poshi_r as usize;
            outl[i] = smps[l] * (1.0 - st.poslo) + smps[l + 1] * st.poslo;
            outr[i] = smps[r] * (1.0 - st.poslo) + smps[r + 1] * st.poslo;
        }
    }

    fn compute_cubic(
        &mut self,
        pars: &PADnoteParameters,
        outl: &mut [f32],
        outr: &mut [f32],
        freqhi: i32,
        freqlo: f32,
        bs: usize,
    ) {
        let st = &mut self.st;
        let sample = &pars.sample[st.nsample];
        let Some(smps) = sample.smp.as_deref() else {
            st.finished_ = true;
            return;
        };
        let size = sample.size;
        for i in 0..bs {
            st.poshi_l += freqhi;
            st.poshi_r += freqhi;
            st.poslo += freqlo;
            if st.poslo >= 1.0 {
                st.poshi_l += 1;
                st.poshi_r += 1;
                st.poslo -= 1.0;
            }
            if st.poshi_l >= size {
                st.poshi_l %= size;
            }
            if st.poshi_r >= size {
                st.poshi_r %= size;
            }

            outl[i] = cubic(&smps[st.poshi_l as usize..], st.poslo);
            outr[i] = cubic(&smps[st.poshi_r as usize..], st.poslo);
        }
    }

    /// Computes one buffer. Returns false only where the C++ would not
    /// have produced one; a finished note is reported by [`Self::finished`].
    pub fn noteout(&mut self, pars: &PADnoteParameters, ctx: &NoteCtx, outl: &mut [f32], outr: &mut [f32]) -> bool {
        let synth = ctx.synth;
        let bs = synth.buffersize;
        self.computecurrentparameters(pars, ctx);
        let sample = &pars.sample[self.st.nsample];
        if sample.smp.is_none() {
            outl[..bs].fill(0.0);
            outr[..bs].fill(0.0);
            return true;
        }
        let smpfreq = sample.basefreq;

        let freqrap = self.st.realfreq / smpfreq;
        let freqhi = freqrap.floor() as i32;
        let freqlo = freqrap - freqrap.floor();

        if self.st.interpolation != 0 {
            self.compute_cubic(pars, outl, outr, freqhi, freqlo, bs);
        } else {
            self.compute_linear(pars, outl, outr, freqhi, freqlo, bs);
        }

        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Pad, "after_interpolation", &outl[..bs]);
        }

        let st = &mut self.st;
        if st.firsttime {
            fadein(&mut outl[..bs], st.Fadein_adjustment, synth.buffersize_f);
            fadein(&mut outr[..bs], st.Fadein_adjustment, synth.buffersize_f);
            st.firsttime = false;
        }

        self.g.GlobalFilter.filter(&mut outl[..bs], Some(&mut outr[..bs]));

        // Apply the punch
        if st.Punch.Enabled {
            for i in 0..bs {
                let punchamp = st.Punch.initialvalue * st.Punch.t + 1.0;
                outl[i] *= punchamp;
                outr[i] *= punchamp;
                st.Punch.t -= st.Punch.dt;
                if st.Punch.t < 0.0 {
                    st.Punch.Enabled = false;
                    break;
                }
            }
        }

        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Pad, "after_punch", &outl[..bs]);
        }

        // compute panning factors
        let (pan_l, pan_r) = if st.base.const_power_mixing() {
            // sqrt 3dB constant power mode
            ((1.0 - st.Panning).sqrt(), st.Panning.sqrt())
        } else {
            // compatibility mode
            (1.0 - st.Panning, st.Panning)
        };

        let old = st.globaloldamplitude;
        let new = st.globalnewamplitude;
        if above_amplitude_threshold(old, new) {
            // Amplitude Interpolation. The reference peels i = 0, runs the
            // rest four at a time and then two at a time, all as
            // (out * pan) * vol, and does a last odd sample as
            // (out * vol) * pan.
            let step = (new - old) * (1.0 / synth.buffersize_f);
            outl[0] = (outl[0] * old) * pan_l;
            outr[0] = (outr[0] * old) * pan_r;
            let odd_tail = bs > 1 && (bs - 1) % 2 == 1;
            for i in 1..bs {
                let tmpvol = i as f32 * step + old;
                if odd_tail && i == bs - 1 {
                    outl[i] = (outl[i] * tmpvol) * pan_l;
                    outr[i] = (outr[i] * tmpvol) * pan_r;
                } else {
                    outl[i] = (outl[i] * pan_l) * tmpvol;
                    outr[i] = (outr[i] * pan_r) * tmpvol;
                }
            }
        } else if bs > 0 {
            outl[0] = (new * outl[0]) * pan_l;
            outr[0] = (new * outr[0]) * pan_r;
            let gl = pan_l * new;
            let gr = pan_r * new;
            for i in 1..bs {
                outl[i] *= gl;
                outr[i] *= gr;
            }
        }

        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Pad, "after_amp_interpolation", &outl[..bs]);
        }

        // Apply legato-specific sound signal modifications
        if let Some(lp) = st.base.legato.apply(bs, outl, outr) {
            self.legatonote(pars, &lp);
        }

        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Pad, "after_legato", &outl[..bs]);
        }

        // Check if the global amplitude is finished.
        // If it does, disable the note
        if self.g.AmpEnvelope.finished() {
            let rbs = 1.0 / synth.buffersize_f;
            for i in 0..bs {
                // fade-out
                let tmp = 1.0 - i as f32 * rbs;
                outl[i] *= tmp;
                outr[i] *= tmp;
            }
            self.st.finished_ = true;
        }

        true
    }

    pub fn finished(&self) -> bool {
        self.st.finished_
    }

    pub fn entomb(&mut self) {
        self.g.AmpEnvelope.force_finish();
    }

    /// Release the key (NoteOff).
    pub fn releasekey(&mut self, pars: &PADnoteParameters, ctx: &NoteCtx) {
        let g = &mut self.g;
        g.FreqEnvelope.releasekey();
        g.FilterEnvelope.releasekey();
        g.AmpEnvelope.releasekey();
        g.FreqLfo.releasekey(&pars.FreqLfo, ctx.time);
        g.FilterLfo.releasekey(&pars.FilterLfo, ctx.time);
        g.AmpLfo.releasekey(&pars.AmpLfo, ctx.time);
    }

    pub fn base(&self) -> &SynthNoteBase {
        &self.st.base
    }

    pub fn base_mut(&mut self) -> &mut SynthNoteBase {
        &mut self.st.base
    }
}

/// Cubic interpolation between `x[1]` and `x[2]`, as the reference
/// computes `(((a * p) + b) * p + c) * p + x0` after -ffast-math.
#[inline]
fn cubic(x: &[f32], p: f32) -> f32 {
    let xm1 = x[0];
    let x0 = x[1];
    let x1 = x[2];
    let x2 = x[3];
    let t1 = (x0 - x1) * 3.0 + (x2 - xm1);
    let u = (x0 * 5.0 + x2) * 0.5;
    let v = (x1 + x1) + xm1;
    let c = (x1 - xm1) * 0.5;
    (((((p * 0.5) * t1 - u) + v) * p + c) * p) + x0
}

/// `fadein(smps)`: fades in over a length that depends on the number of
/// zero crossings in the buffer.
///
/// The reference computes the cosines of all but the last few samples with
/// libmvec's vector `cosf`, which can differ from `cosf` in the last bit;
/// that difference is accepted (it touches a few samples of the first
/// buffer only).
fn fadein(smps: &mut [f32], fadein_adjustment: f32, buffersize_f: f32) {
    let bs = smps.len();
    let mut zerocrossings = 0;
    for i in 1..bs {
        if smps[i - 1] < 0.0 && smps[i] > 0.0 {
            zerocrossings += 1; // this is only the positive crossings
        }
    }

    let mut tmp = (buffersize_f - 1.0) * (1.0 / 3.0) / (zerocrossings + 1) as f32;
    if tmp < 8.0 {
        tmp = 8.0;
    }
    tmp *= fadein_adjustment;

    let mut n = f2i(tmp); // how many samples is the fade-in
    if n > bs as i32 {
        n = bs as i32;
    }
    if n <= 0 {
        return;
    }
    smps[0] = 0.0;
    let rc = 1.0 / n as f32;
    let k = rc * PI;
    for i in 1..n as usize {
        // fade-in; the halving is exact, so the reference's operand
        // orders all agree
        smps[i] *= (1.0 - (i as f32 * k).cos()) * 0.5;
    }
}
