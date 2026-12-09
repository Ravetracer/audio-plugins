//! `ADnote` (`Synth/ADnote.*`): one note of the additive synth.
//!
//! The C++ note holds a reference to its `ADnoteParameters`; here every call
//! that reads them takes them as an argument, together with a [`NoteCtx`].
//! The per-voice unison arrays are fixed at the largest unison a voice can
//! have (64), so the only allocations of a note are made when it starts.
//!
//! Every division by a constant is written as a multiplication by its
//! reciprocal, `x * (1.0 / 12.0)`: that is what the reference build
//! (-ffast-math) computes, and the pitch arithmetic feeds the oscillators'
//! phase accumulators, where a different rounding adds up audibly under
//! strong phase modulation.

// Index loops and late initialisation mirror the C++ line by line.
#![allow(
    clippy::needless_range_loop,
    clippy::needless_late_init,
    clippy::excessive_precision,
    clippy::collapsible_if
)]

use crate::globals::*;
use crate::misc::watch::NoteKind;
use crate::params::ad_note_parameters::{ADnoteParameters, FMTYPE};
use crate::params::controller::Controller;
use crate::synth::envelope::Envelope;
use crate::synth::lfo::LFO;
use crate::synth::mod_filter::ModFilter;
use crate::synth::portamento::PortamentoRealtime;
use crate::synth::synth_note::{LegatoParams, SynthNoteBase, SynthParams};
use crate::time::AbsTime;
use crate::util::{getdetune, prng, rnd, vel_f, INT32_MAX_FLOAT};

pub const FM_AMP_MULTIPLIER: f32 = 14.712_806;
pub const OSCIL_SMP_EXTRA_SAMPLES: usize = 5;

/// The largest unison of one voice: 50 subvoices, doubled for pulse width
/// modulation and then capped at 64.
const MAX_UNISON: usize = 64;

/// Everything a note reads besides its own parameters.
pub struct NoteCtx<'a> {
    pub synth: &'a SynthT,
    pub time: &'a AbsTime,
    pub ctl: &'a Controller,
    /// The part's realtime portamento slots, which a note refers to by index.
    pub portamento: &'a [Option<PortamentoRealtime>],
    /// The note's watch points (`WatchManager *wm` and the prefix); `None`
    /// where no editor can be watching (tests, offline tools).
    pub watch: Option<crate::misc::watch::WatchPrefix<'a>>,
}

#[derive(Clone, Copy, Debug)]
struct UnisonVibratto {
    /// amplitude which be added to unison_freq_rap
    amplitude: f32,
    /// value which increments the position
    step: [f32; MAX_UNISON],
    /// between -1.0f and 1.0f
    position: [f32; MAX_UNISON],
}

impl Default for UnisonVibratto {
    fn default() -> Self {
        UnisonVibratto { amplitude: 0.0, step: [0.0; MAX_UNISON], position: [0.0; MAX_UNISON] }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Punch {
    Enabled: bool,
    initialvalue: f32,
    dt: f32,
    t: f32,
}

/// `ADnote::Voice`
#[derive(Clone, Debug)]
struct Voice {
    Enabled: bool,
    AAEnabled: bool,
    noisetype: u8,
    filterbypass: bool,
    filterFcCtlBypass: bool,
    DelayTicks: i32,
    /// oscilsize + OSCIL_SMP_EXTRA_SAMPLES samples
    OscilSmp: Vec<f32>,
    phase_offset: i32,
    fixedfreq: bool,
    fixedfreqET: i32,
    Detune: f32,
    FineDetune: f32,
    BendAdjust: f32,
    OffsetHz: f32,
    FreqEnvelope: Option<Envelope>,
    FreqLfo: Option<LFO>,
    Panning: f32,
    Volume: f32,
    AmpEnvelope: Option<Envelope>,
    AmpLfo: Option<LFO>,
    Filter: Option<ModFilter>,
    FilterEnvelope: Option<Envelope>,
    FilterLfo: Option<LFO>,
    FMEnabled: u8,
    FMFreqFixed: bool,
    FMVoice: i32,
    VoiceOut: Option<Vec<f32>>,
    FMSmp: Option<Vec<f32>>,
    FMVolume: SmoothFloat,
    /// in cents
    FMDetune: f32,
    FMFreqEnvelope: Option<Envelope>,
    FMAmpEnvelope: Option<Envelope>,
    syncEnabled: bool,
    pinking: [f32; 14],
    unison_size: usize,
    unison_stereo_spread: f32,
    oscposlo: [f32; MAX_UNISON],
    oscfreqlo: [f32; MAX_UNISON],
    oscposhi: [i32; MAX_UNISON],
    oscfreqhi: [i32; MAX_UNISON],
    oscposloFM: [f32; MAX_UNISON],
    oscfreqloFM: [f32; MAX_UNISON],
    unison_base_freq_rap: [f32; MAX_UNISON],
    unison_freq_rap: [f32; MAX_UNISON],
    unison_invert_phase: [bool; MAX_UNISON],
    unison_vibratto: UnisonVibratto,
    /// `unsigned int` in the C++; every value written fits an `i32`.
    oscposhiFM: [i32; MAX_UNISON],
    oscfreqhiFM: [i32; MAX_UNISON],
    oldamplitude: f32,
    newamplitude: f32,
    FMoldamplitude: f32,
    FMnewamplitude: f32,
    FMoldsmp: [f32; MAX_UNISON],
    firsttick: bool,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            Enabled: false,
            AAEnabled: false,
            noisetype: 0,
            filterbypass: false,
            filterFcCtlBypass: false,
            DelayTicks: 0,
            OscilSmp: Vec::new(),
            phase_offset: 0,
            fixedfreq: false,
            fixedfreqET: 0,
            Detune: 0.0,
            FineDetune: 0.0,
            BendAdjust: 0.0,
            OffsetHz: 0.0,
            FreqEnvelope: None,
            FreqLfo: None,
            Panning: 0.0,
            Volume: 0.0,
            AmpEnvelope: None,
            AmpLfo: None,
            Filter: None,
            FilterEnvelope: None,
            FilterLfo: None,
            FMEnabled: FMTYPE::NONE,
            FMFreqFixed: false,
            FMVoice: -1,
            VoiceOut: None,
            FMSmp: None,
            FMVolume: SmoothFloat::default(),
            FMDetune: 0.0,
            FMFreqEnvelope: None,
            FMAmpEnvelope: None,
            syncEnabled: false,
            pinking: [0.0; 14],
            unison_size: 1,
            unison_stereo_spread: 0.0,
            oscposlo: [0.0; MAX_UNISON],
            oscfreqlo: [0.0; MAX_UNISON],
            oscposhi: [0; MAX_UNISON],
            oscfreqhi: [0; MAX_UNISON],
            oscposloFM: [0.0; MAX_UNISON],
            oscfreqloFM: [0.0; MAX_UNISON],
            unison_base_freq_rap: [0.0; MAX_UNISON],
            unison_freq_rap: [0.0; MAX_UNISON],
            unison_invert_phase: [false; MAX_UNISON],
            unison_vibratto: UnisonVibratto::default(),
            oscposhiFM: [0; MAX_UNISON],
            oscfreqhiFM: [0; MAX_UNISON],
            oldamplitude: 0.0,
            newamplitude: 0.0,
            FMoldamplitude: 0.0,
            FMnewamplitude: 0.0,
            FMoldsmp: [0.0; MAX_UNISON],
            firsttick: false,
        }
    }
}

impl Voice {
    fn releasekey(&mut self) {
        if !self.Enabled {
            return;
        }
        for e in [
            &mut self.AmpEnvelope,
            &mut self.FreqEnvelope,
            &mut self.FilterEnvelope,
            &mut self.FMFreqEnvelope,
            &mut self.FMAmpEnvelope,
        ]
        .into_iter()
        .flatten()
        {
            e.releasekey();
        }
    }

    fn kill(&mut self) {
        self.FreqEnvelope = None;
        self.FreqLfo = None;
        self.AmpEnvelope = None;
        self.AmpLfo = None;
        self.Filter = None;
        self.FilterEnvelope = None;
        self.FilterLfo = None;
        self.FMFreqEnvelope = None;
        self.FMAmpEnvelope = None;
        if self.FMEnabled != FMTYPE::NONE && self.FMVoice < 0 {
            self.FMSmp = None;
        }
        // the buffer can't be safely deleted as it may be an input to
        // another voice
        if let Some(out) = self.VoiceOut.as_mut() {
            out.fill(0.0);
        }
        self.Enabled = false;
    }
}

/// The runtime objects of `ADnote::Global`. Built after the voices, as in
/// the C++, because building them draws random numbers.
#[derive(Clone, Debug)]
struct GlobalRt {
    FreqEnvelope: Envelope,
    FreqLfo: LFO,
    AmpEnvelope: Envelope,
    AmpLfo: LFO,
    Filter: ModFilter,
    FilterEnvelope: Envelope,
    FilterLfo: LFO,
}

/// Everything of the note except [`GlobalRt`].
#[derive(Clone, Debug)]
struct NoteState {
    base: SynthNoteBase,
    /// if the note is stereo (allows note Panning)
    stereo: bool,
    note_log2_freq: f32,
    velocity: f32,
    NoteEnabled: bool,

    // ADnote::Global's plain values
    /// cents
    Detune: f32,
    /// [ 0 .. 1 ]
    Volume: f32,
    /// [ 0 .. 1 ]
    Panning: f32,
    Fadein_adjustment: f32,
    Punch: Punch,

    voices: Vec<Voice>,

    tmpwavel: Vec<f32>,
    tmpwaver: Vec<f32>,
    max_unison: usize,
    tmpwave_unison: Vec<Vec<f32>>,
    bypassl: Vec<f32>,
    bypassr: Vec<f32>,
    /// Stands in for a modulator voice that has no output buffer, which the
    /// C++ would dereference as a null pointer.
    zeros: Vec<f32>,
    globaloldamplitude: f32,
    globalnewamplitude: f32,
    portamento: Option<usize>,
    bandwidthDetuneMultiplier: f32,
}

#[derive(Clone, Debug)]
pub struct ADnote {
    st: NoteState,
    g: GlobalRt,
}

impl NoteState {
    fn setup_voice(&mut self, pars: &mut ADnoteParameters, ctx: &NoteCtx, nvoice: usize) {
        let synth = ctx.synth;
        {
            let voice = &mut self.voices[nvoice];
            voice.pinking = [0.0; 14];
        }

        pars.VoicePar[nvoice].OscilGn.newrandseed(prng());
        {
            let voice = &mut self.voices[nvoice];
            voice.OscilSmp = Vec::new();
            voice.FMSmp = None;
            voice.VoiceOut = None;

            voice.FMVoice = -1;
            voice.unison_size = 1;
        }

        if pars.VoicePar[nvoice].Enabled == 0 {
            self.voices[nvoice].Enabled = false;
            return; // the voice is disabled
        }

        {
            let param = &pars.VoicePar[nvoice];
            let voice = &mut self.voices[nvoice];
            voice.AAEnabled = param.PAAEnabled;

            let BendAdj = param.PBendAdjust as i32 - 64;
            if BendAdj % 24 == 0 {
                voice.BendAdjust = (BendAdj / 24) as f32;
            } else {
                voice.BendAdjust = BendAdj as f32 * (1.0 / 24.0);
            }

            let offset_val = (param.POffsetHz as f32 - 64.0) * (1.0 / 64.0);
            voice.OffsetHz = 15.0 * (offset_val * offset_val.abs().sqrt());

            voice.unison_stereo_spread = param.Unison_stereo_spread as f32 * (1.0 / 127.0);
        }

        let unison = self.setup_voice_unison(pars, ctx, nvoice);

        {
            let param = &pars.VoicePar[nvoice];
            let voice = &mut self.voices[nvoice];
            voice.Enabled = true;
            voice.fixedfreq = param.Pfixedfreq;
            voice.fixedfreqET = param.PfixedfreqET as i32;
        }

        self.setup_voice_detune(pars, nvoice);

        {
            let voice = &mut self.voices[nvoice];
            for k in 0..unison {
                voice.oscposhi[k] = 0;
                voice.oscposlo[k] = 0.0;
                voice.oscposhiFM[k] = 0;
                voice.oscposloFM[k] = 0.0;
            }

            // the extra points contains the first point
            voice.OscilSmp = vec![0.0; synth.oscilsize + OSCIL_SMP_EXTRA_SAMPLES];
        }

        // Get the voice's oscil or external's voice oscil
        let mut vc = nvoice;
        if pars.VoicePar[nvoice].Pextoscil != -1 {
            vc = pars.VoicePar[nvoice].Pextoscil as usize;
        }
        if !pars.GlobalPar.Hrandgrouping {
            pars.VoicePar[vc].OscilGn.newrandseed(prng());
        }
        let basefreq = self.getvoicebasefreq(ctx.ctl, nvoice, 0.0, true);
        let res = if pars.VoicePar[nvoice].Presonance { Some(&*pars.GlobalPar.Reson) } else { None };
        let mut oscposhi_start =
            pars.VoicePar[vc].OscilGn.get(&mut self.voices[nvoice].OscilSmp, basefreq, res) as i32;

        let param = &pars.VoicePar[nvoice];
        let voice = &mut self.voices[nvoice];
        let oscilsize = synth.oscilsize;

        // I store the first elements to the last position for speedups
        for i in 0..OSCIL_SMP_EXTRA_SAMPLES {
            voice.OscilSmp[oscilsize + i] = voice.OscilSmp[i];
        }

        voice.phase_offset = ((param.Poscilphase as f32 - 64.0) * (1.0 / 128.0) * oscilsize as f32
            + (oscilsize * 4) as f32) as i32;
        oscposhi_start += voice.phase_offset;

        let mut kth_start = oscposhi_start;
        for k in 0..unison {
            voice.oscposhi[k] = kth_start % oscilsize as i32;
            // put random starting point for other subvoices
            // fast-math: (P * (oscilsize - 1)) * (prng() * (1 / INT32_MAX_FLOAT / 127))
            kth_start = oscposhi_start
                + ((param.Unison_phase_randomness as f32 * (oscilsize - 1) as f32)
                    * (prng() as f32 * ((1.0 / INT32_MAX_FLOAT) * (1.0 / 127.0)))) as i32;
        }

        voice.FreqLfo = None;
        voice.FreqEnvelope = None;

        voice.AmpLfo = None;
        voice.AmpEnvelope = None;

        voice.Filter = None;
        voice.FilterEnvelope = None;
        voice.FilterLfo = None;

        voice.filterbypass = param.Pfilterbypass;
        voice.filterFcCtlBypass = param.PfilterFcCtlBypass;

        self.setup_voice_mod(pars, ctx, nvoice, true);

        let param = &pars.VoicePar[nvoice];
        let voice = &mut self.voices[nvoice];
        voice.syncEnabled = param.PsyncEnabled;

        voice.FMVoice = param.PFMVoice as i32;
        voice.FMFreqEnvelope = None;
        voice.FMAmpEnvelope = None;

        for k in 0..unison {
            voice.FMoldsmp[k] = 0.0; // this is for FM (integration)
        }

        voice.firsttick = true;
        voice.DelayTicks = (((param.PDelay as f32 * (1.0 / 127.0) * 50.0f32.ln()).exp() - 1.0)
            / synth.buffersize_f
            * (1.0 / 10.0)
            * synth.samplerate_f) as i32;
    }

    fn setup_voice_unison(&mut self, pars: &ADnoteParameters, ctx: &NoteCtx, nvoice: usize) -> usize {
        let synth = ctx.synth;
        let param = &pars.VoicePar[nvoice];
        let unison_spread = pars.get_unison_frequency_spread_cents(nvoice);
        let voice = &mut self.voices[nvoice];

        let mut unison = param.Unison_size as usize;
        if unison < 1 {
            unison = 1;
        }

        let is_pwm = param.PFMEnabled == FMTYPE::PW_MOD;

        if param.Type != 0 {
            // Since noise unison of greater than two is touch goofy...
            if unison > 2 {
                unison = 2;
            }
        } else if is_pwm {
            // Pulse width mod uses pairs of subvoices.
            unison *= 2;
            // This many is likely to sound like noise anyhow.
            if unison > 64 {
                unison = 64;
            }
        }

        // compute unison
        voice.unison_size = unison;

        let unison_real_spread = crate::fastmath::pow2((unison_spread * 0.5) * (1.0 / 1200.0));
        let unison_vibratto_a = param.Unison_vibratto as f32 * (1.0 / 127.0); // 0.0f .. 1.0f

        let true_unison = unison / if is_pwm { 2 } else { 1 };
        match true_unison {
            1 => {
                // if the unison is not used, always make the only subvoice
                // to have the default note
                voice.unison_base_freq_rap[0] = 1.0;
            }
            2 => {
                // unison for 2 subvoices
                voice.unison_base_freq_rap[0] = 1.0 / unison_real_spread;
                voice.unison_base_freq_rap[1] = unison_real_spread;
            }
            _ => {
                // unison for more than 2 subvoices
                let mut unison_values = [0.0f32; MAX_UNISON];
                let mut min = -1e-6f32;
                let mut max = 1e-6f32;
                let inv_n1 = 1.0 / (true_unison - 1) as f32;
                for (k, uv) in unison_values.iter_mut().enumerate().take(true_unison) {
                    // this makes the unison spread more uniform:
                    // step = (k / (n - 1)) * 2 - 1, val = step + (RND * 2 - 1) / (n - 1);
                    // fast-math computes (2 RND + (2k - 1)) * (1 / (n - 1)) - 1
                    let val = (prng() as f32 * (2.0 / INT32_MAX_FLOAT) + (2.0 * k as f32 - 1.0)) * inv_n1 - 1.0;
                    *uv = val;
                    if min > val {
                        min = val;
                    }
                    if max < val {
                        max = val;
                    }
                }
                let diff = max - min;
                // fast-math: the division by diff is a multiplication by its
                // reciprocal, and spread / 1200 is computed once
                let inv_diff = 1.0 / diff;
                let mid = (min + max) * 0.5;
                let spread_c = unison_spread * (1.0 / 1200.0);
                for k in 0..true_unison {
                    // the lowest value will be -1 and the highest will be 1
                    unison_values[k] = (unison_values[k] - mid) * inv_diff;
                    voice.unison_base_freq_rap[k] = crate::fastmath::pow2(unison_values[k] * spread_c);
                }
            }
        }
        if is_pwm {
            for i in (0..true_unison).rev() {
                voice.unison_base_freq_rap[2 * i + 1] = voice.unison_base_freq_rap[i];
                voice.unison_base_freq_rap[2 * i] = voice.unison_base_freq_rap[i];
            }
        }

        // unison vibrattos
        if unison > 2 || (!is_pwm && unison > 1) {
            for k in 0..unison {
                // reduce the frequency difference for larger vibrattos
                voice.unison_base_freq_rap[k] =
                    1.0 + (voice.unison_base_freq_rap[k] - 1.0) * (1.0 - unison_vibratto_a);
            }
        }

        voice.unison_vibratto.amplitude = (unison_real_spread - 1.0) * unison_vibratto_a;

        let increments_per_second = synth.samplerate_f / synth.buffersize_f;
        let vib_speed = param.Unison_vibratto_speed as f32 * (1.0 / 127.0);
        // vibratto_base_period = 0.25 * pow2((1 - vib_speed) * 4)
        let vibratto_base_exp = crate::fastmath::pow2((1.0 - vib_speed) * 4.0);
        // fast-math: vibratto_period * increments_per_second is computed as
        // pow2(RND * 2 - 1) * ((increments_per_second * 0.25) * pow2(...))
        let base_ips = (increments_per_second * 0.25) * vibratto_base_exp;
        for k in 0..unison {
            voice.unison_vibratto.position[k] = prng() as f32 * ((1.0 / INT32_MAX_FLOAT) * 1.8) - 0.9;
            // make period to vary randomly from 50% to 200% vibratto base period
            let period_ips = crate::fastmath::pow2(prng() as f32 * (2.0 / INT32_MAX_FLOAT) - 1.0) * base_ips;

            let m = (if (prng() as f32) < 0.5 * INT32_MAX_FLOAT { -4.0 } else { 4.0 }) / period_ips;
            voice.unison_vibratto.step[k] = m;

            // Ugly, but the alternative is likely uglier.
            if is_pwm {
                let mut i = 0;
                while i < unison {
                    voice.unison_vibratto.step[i + 1] = voice.unison_vibratto.step[i];
                    voice.unison_vibratto.position[i + 1] = voice.unison_vibratto.position[i];
                    i += 2;
                }
            }
        }

        if unison <= 2 {
            // no vibratto for a single voice
            if is_pwm {
                voice.unison_vibratto.step[1] = 0.0;
                voice.unison_vibratto.position[1] = 0.0;
            }
            if is_pwm || unison == 1 {
                voice.unison_vibratto.step[0] = 0.0;
                voice.unison_vibratto.position[0] = 0.0;
                voice.unison_vibratto.amplitude = 0.0;
            }
        }

        // phase invert for unison
        voice.unison_invert_phase[0] = false;
        if unison != 1 {
            let inv = param.Unison_invert_phase as usize;
            match inv {
                0 => {
                    for k in 0..unison {
                        voice.unison_invert_phase[k] = false;
                    }
                }
                1 => {
                    for k in 0..unison {
                        voice.unison_invert_phase[k] = rnd() > 0.5;
                    }
                }
                _ => {
                    for k in 0..unison {
                        voice.unison_invert_phase[k] = k % inv == 0;
                    }
                }
            }
        }
        unison
    }

    fn setup_voice_detune(&mut self, pars: &ADnoteParameters, nvoice: usize) {
        let param = &pars.VoicePar[nvoice];
        let voice = &mut self.voices[nvoice];
        // use the Globalpars.detunetype if the detunetype is 0
        let dtype = if param.PDetuneType != 0 { param.PDetuneType } else { pars.GlobalPar.PDetuneType };
        voice.Detune = getdetune(dtype, param.PCoarseDetune, 8192); // coarse detune
        voice.FineDetune = getdetune(dtype, 0, param.PDetune); // fine detune

        let fmtype = if param.PFMDetuneType != 0 { param.PFMDetuneType } else { pars.GlobalPar.PDetuneType };
        voice.FMDetune = getdetune(fmtype, param.PFMCoarseDetune, param.PFMDetune);
    }

    fn setup_voice_mod(&mut self, pars: &mut ADnoteParameters, ctx: &NoteCtx, nvoice: usize, first_run: bool) {
        let synth = ctx.synth;
        let oscilsize = synth.oscilsize;
        {
            let param = &pars.VoicePar[nvoice];
            let voice = &mut self.voices[nvoice];
            if param.Type != 0 {
                voice.FMEnabled = FMTYPE::NONE;
            } else {
                voice.FMEnabled = param.PFMEnabled;
            }
            voice.FMFreqFixed = param.PFMFixedFreq;
        }

        // Triggers when a user enables modulation on a running voice
        let voice = &self.voices[nvoice];
        if !first_run
            && (voice.FMEnabled != FMTYPE::NONE || voice.syncEnabled)
            && voice.FMSmp.is_none()
            && voice.FMVoice < 0
        {
            pars.VoicePar[nvoice].FmGn.newrandseed(prng());
            self.voices[nvoice].FMSmp = Some(vec![0.0; oscilsize + OSCIL_SMP_EXTRA_SAMPLES]);

            let mut vc = nvoice;
            if pars.VoicePar[nvoice].PextFMoscil != -1 {
                vc = pars.VoicePar[nvoice].PextFMoscil as usize;
            }

            let fmenabled = self.voices[nvoice].FMEnabled;
            let mut tmp = 1.0;
            if pars.VoicePar[vc].FmGn.Padaptiveharmonics != 0
                || fmenabled == FMTYPE::MIX
                || fmenabled == FMTYPE::RING_MOD
            {
                tmp = self.get_fm_voice_base_freq(ctx.ctl, nvoice, true);
            }

            if !pars.GlobalPar.Hrandgrouping {
                pars.VoicePar[vc].FmGn.newrandseed(prng());
            }

            let voice = &mut self.voices[nvoice];
            let fmsmp = voice.FMSmp.as_mut().unwrap();
            for k in 0..voice.unison_size {
                voice.oscposhiFM[k] = (voice.oscposhi[k]
                    + pars.VoicePar[vc].FmGn.get(fmsmp, tmp, None) as i32)
                    % oscilsize as i32;
            }

            for i in 0..OSCIL_SMP_EXTRA_SAMPLES {
                fmsmp[oscilsize + i] = fmsmp[i];
            }
            let oscposhiFM_add = ((pars.VoicePar[nvoice].PFMoscilphase as f32 - 64.0) * (1.0 / 128.0)
                * oscilsize as f32
                + (oscilsize * 4) as f32) as i32;
            for k in 0..voice.unison_size {
                voice.oscposhiFM[k] += oscposhiFM_add;
                voice.oscposhiFM[k] %= oscilsize as i32;
            }
        }

        // Compute the Voice's modulator volume (incl. damping)
        let param = &pars.VoicePar[nvoice];
        let basefreq = self.getvoicebasefreq(ctx.ctl, nvoice, 0.0, true);
        let mut fmvoldamp = (440.0 / basefreq).powf(param.PFMVolumeDamp as f32 * (1.0 / 64.0) - 1.0);
        let fmvolume_ = param.FMvolume * (1.0 / 100.0);
        let FMVolume;

        let voice = &mut self.voices[nvoice];
        match voice.FMEnabled {
            FMTYPE::PHASE_MOD | FMTYPE::PW_MOD => {
                fmvoldamp = (440.0 / basefreq).powf(param.PFMVolumeDamp as f32 * (1.0 / 64.0));
                FMVolume = ((fmvolume_ * FM_AMP_MULTIPLIER).exp() - 1.0) * fmvoldamp * 4.0;
            }
            FMTYPE::FREQ_MOD => {
                FMVolume = ((fmvolume_ * FM_AMP_MULTIPLIER).exp() - 1.0) * fmvoldamp * 4.0;
            }
            _ => {
                if fmvoldamp > 1.0 {
                    fmvoldamp = 1.0;
                }
                FMVolume = fmvolume_ * fmvoldamp;
            }
        }

        // Voice's modulator velocity sensing
        voice.FMVolume.set(FMVolume * vel_f(self.velocity, param.PFMVelocityScaleFunction));
    }

    /// Relative frequency of each unison subvoice and its vibratto. Called
    /// before `setfreq*`.
    fn compute_unison_freq_rap(&mut self, ctl: &Controller, nvoice: usize) {
        let relbw = ctl.bandwidth.relbw * self.bandwidthDetuneMultiplier;
        let vce = &mut self.voices[nvoice];
        if vce.unison_size == 1 {
            // no unison
            vce.unison_freq_rap[0] = 1.0;
            return;
        }
        for k in 0..vce.unison_size {
            let mut pos = vce.unison_vibratto.position[k];
            let mut step = vce.unison_vibratto.step[k];
            pos += step;
            if pos <= -1.0 {
                pos = -1.0;
                step = -step;
            }
            if pos >= 1.0 {
                pos = 1.0;
                step = -step;
            }
            // make the vibratto lfo smoother:
            // vibratto_val = (pos - 0.333333333f * pos * pos * pos) * 1.5f;
            // fast-math groups it as (pos - (pos * c) * (pos * pos)) and
            // vibratto_val * amplitude as (amplitude * 1.5) * (...)
            let vibratto_poly = pos - (pos * 0.333_333_33) * (pos * pos);
            vce.unison_freq_rap[k] = 1.0
                + ((vce.unison_base_freq_rap[k] - 1.0) + (vce.unison_vibratto.amplitude * 1.5) * vibratto_poly)
                    * relbw;

            vce.unison_vibratto.position[k] = pos;
            vce.unison_vibratto.step[k] = step;
        }
    }

    fn setfreq(&mut self, synth: &SynthT, nvoice: usize, in_freq: f32) {
        let vce = &mut self.voices[nvoice];
        for k in 0..vce.unison_size {
            let freq = in_freq.abs() * vce.unison_freq_rap[k];
            let mut speed = freq * synth.oscilsize_f / synth.samplerate_f;
            if speed > synth.oscilsize_f {
                speed = synth.oscilsize_f;
            }
            vce.oscfreqhi[k] = f2i(speed);
            vce.oscfreqlo[k] = speed - speed.floor();
        }
    }

    fn setfreq_fm(&mut self, synth: &SynthT, nvoice: usize, in_freq: f32) {
        let vce = &mut self.voices[nvoice];
        for k in 0..vce.unison_size {
            let freq = in_freq.abs() * vce.unison_freq_rap[k];
            let mut speed = freq * synth.oscilsize_f / synth.samplerate_f;
            // Zyn quirk: limited to the sample rate, not the oscillator size
            if speed > synth.samplerate_f {
                speed = synth.samplerate_f;
            }
            vce.oscfreqhiFM[k] = f2i(speed);
            vce.oscfreqloFM[k] = speed - speed.floor();
        }
    }

    /// The detune of `getvoicebasefreq` in octaves. The reference folds
    /// `/ 100 / 12` into one `* (1 / 1200)` and sums the terms as
    /// `fine + (Detune + global Detune)`. The fine detune product is
    /// grouped differently at different inlined call sites: `fine_first`
    /// gives `(FineDetune * bandwidthDetuneMultiplier) * relbw`, otherwise
    /// it is `(relbw * bandwidthDetuneMultiplier) * FineDetune`.
    fn voice_detune_log2(&self, ctl: &Controller, nvoice: usize, fine_first: bool) -> f32 {
        let v = &self.voices[nvoice];
        let fine = if fine_first {
            (v.FineDetune * self.bandwidthDetuneMultiplier) * ctl.bandwidth.relbw
        } else {
            (ctl.bandwidth.relbw * self.bandwidthDetuneMultiplier) * v.FineDetune
        };
        (fine + (v.Detune + self.Detune)) * (1.0 / 1200.0)
    }

    /// `log2` of the fixed frequency of a voice with `fixedfreq` set.
    fn voice_fixedfreq_log2(&self, nvoice: usize) -> f32 {
        let fixedfreqET = self.voices[nvoice].fixedfreqET;
        let mut fixedfreq_log2 = 440.0f32.log2();

        if fixedfreqET != 0 {
            // if the frequency varies according the keyboard note
            let tmp_log2 = (self.note_log2_freq - fixedfreq_log2)
                * (crate::fastmath::pow2((fixedfreqET - 1) as f32 * (1.0 / 63.0)) - 1.0);
            if fixedfreqET <= 64 {
                fixedfreq_log2 += tmp_log2;
            } else {
                fixedfreq_log2 += tmp_log2 * 3.0f32.log2();
            }
        }
        fixedfreq_log2
    }

    /// `getvoicebasefreq`. fast-math sums the exponent as
    /// `(detune + note_log2_freq) + adjust_log2`, or
    /// `(detune + adjust_log2) + fixedfreq_log2`; see `voice_detune_log2`
    /// for `fine_first`.
    fn getvoicebasefreq(&self, ctl: &Controller, nvoice: usize, adjust_log2: f32, fine_first: bool) -> f32 {
        let detune = self.voice_detune_log2(ctl, nvoice, fine_first);
        if !self.voices[nvoice].fixedfreq {
            crate::fastmath::pow2((detune + self.note_log2_freq) + adjust_log2)
        } else {
            // the fixed freq is enabled
            crate::fastmath::pow2((detune + adjust_log2) + self.voice_fixedfreq_log2(nvoice))
        }
    }

    /// `getFMvoicebasefreq`: `getvoicebasefreq` with `FMDetune / 1200`
    /// inlined, which fast-math sums as `(adjust + note_log2_freq) + detune`.
    fn get_fm_voice_base_freq(&self, ctl: &Controller, nvoice: usize, fine_first: bool) -> f32 {
        let adjust_log2 = self.voices[nvoice].FMDetune * (1.0 / 1200.0);
        let detune = self.voice_detune_log2(ctl, nvoice, fine_first);
        if !self.voices[nvoice].fixedfreq {
            crate::fastmath::pow2((adjust_log2 + self.note_log2_freq) + detune)
        } else {
            crate::fastmath::pow2((adjust_log2 + detune) + self.voice_fixedfreq_log2(nvoice))
        }
    }

    /// Fade-in that removes clicks but keeps the sound "punchy".
    fn fadein(Fadein_adjustment: f32, synth: &SynthT, smps: &mut [f32]) {
        let buffersize = synth.buffersize;
        let mut zerocrossings = 0;
        for i in 1..buffersize {
            if smps[i - 1] < 0.0 && smps[i] > 0.0 {
                zerocrossings += 1; // this is only the positive crossings
            }
        }

        let mut tmp = (synth.buffersize_f - 1.0) / (zerocrossings + 1) as f32 * (1.0 / 3.0);
        if tmp < 8.0 {
            tmp = 8.0;
        }
        tmp *= Fadein_adjustment;

        let mut n = f2i(tmp); // how many samples is the fade-in
        if n > buffersize as i32 {
            n = buffersize as i32;
        }
        for (i, s) in smps.iter_mut().enumerate().take(n.max(0) as usize) {
            // fade-in
            let tmp = 0.5 - (i as f32 / n as f32 * PI).cos() * 0.5;
            *s *= tmp;
        }
    }
}

// ---------------------------------------------------------------------------
// Oscillators. Free functions over one voice, so a voice can read the output
// of a lower voice (its modulator) while it is being written.

const ONE24: i32 = 1 << 24;
const ONE24F: f32 = 16_777_216.0;

fn voice_oscillator_linear_interpolation(vce: &mut Voice, tw_all: &mut [Vec<f32>], synth: &SynthT) {
    let mask = synth.oscilsize as i32 - 1;
    let smps = &vce.OscilSmp;
    for k in 0..vce.unison_size {
        let mut poshi = vce.oscposhi[k];
        // fractional part as 24-bit fixed point
        let mut poslo = (vce.oscposlo[k] * ONE24F) as i32;
        let freqhi = vce.oscfreqhi[k];
        let freqlo = (vce.oscfreqlo[k] * ONE24F) as i32;
        let tw = &mut tw_all[k];
        for t in tw.iter_mut().take(synth.buffersize) {
            let p = poshi as usize;
            *t = (smps[p] * (0x0100_0000 - poslo) as f32 + smps[p + 1] * poslo as f32) / ONE24F;
            poslo += freqlo; // increment fractional part (sample interval phase)
            poshi += freqhi + (poslo >> 24); // add overflow over 24 bits in poslo to poshi
            poslo &= 0xff_ffff; // remove overflow from poslo
            poshi &= mask; // remove overflow
        }
        vce.oscposhi[k] = poshi;
        vce.oscposlo[k] = poslo as f32 / ONE24F;
    }
}

/// windowed sinc kernel factor Fs*0.3, rejection 80dB
const SINC_KERNEL: [f32; 19] = [
    0.001_059_625_7,
    0.004_273_442,
    0.003_546_606_3,
    -0.014_555_484,
    -0.047_893_213,
    -0.050_800_02,
    0.046_798_47,
    0.261_064_67,
    0.496_480_23,
    0.600_051_35,
    0.496_480_23,
    0.261_064_67,
    0.046_798_47,
    -0.050_800_02,
    -0.047_893_213,
    -0.014_555_484,
    0.003_546_606_3,
    0.004_273_442,
    0.001_059_625_7,
];

fn voice_oscillator_sinc_interpolation(vce: &mut Voice, tw_all: &mut [Vec<f32>], synth: &SynthT) {
    let mask = synth.oscilsize as i32 - 1;
    let half = ((SINC_KERNEL.len() - 1) / 2) as i32;
    let smps = &vce.OscilSmp;
    for k in 0..vce.unison_size {
        let mut poshi = vce.oscposhi[k];
        let mut poslo = (vce.oscposlo[k] * ONE24 as f32) as i32;
        let freqhi = vce.oscfreqhi[k];
        let freqlo = (vce.oscfreqlo[k] * ONE24 as f32) as i32;
        let ovsmpfreqhi = vce.oscfreqhi[k] / 2;
        let ovsmpfreqlo = ((vce.oscfreqlo[k] * (1.0 / 2.0)) * ONE24 as f32) as i32;
        let tw = &mut tw_all[k];
        for t in tw.iter_mut().take(synth.buffersize) {
            let mut ovsmpposlo = poslo.wrapping_sub(half.wrapping_mul(ovsmpfreqlo));
            let uflow = ovsmpposlo >> 24;
            let mut ovsmpposhi = poshi
                .wrapping_sub(half.wrapping_mul(ovsmpfreqhi))
                .wrapping_sub(0i32.wrapping_sub(uflow) & 0xff);
            ovsmpposlo &= 0xff_ffff;
            ovsmpposhi &= mask;
            let mut out = 0.0f32;
            for kern in SINC_KERNEL {
                let p = ovsmpposhi as usize;
                out += kern * (smps[p] * (ONE24 - ovsmpposlo) as f32 + smps[p + 1] * ovsmpposlo as f32)
                    / ONE24F;
                // advance to next kernel sample
                ovsmpposlo += ovsmpfreqlo;
                ovsmpposhi += ovsmpfreqhi + (ovsmpposlo >> 24); // add the 24-bit overflow
                ovsmpposlo &= 0xff_ffff;
                ovsmpposhi &= mask;
            }

            // advance to next sample
            poslo += freqlo;
            poshi += freqhi + (poslo >> 24);
            poslo &= 0xff_ffff;
            poshi &= mask;

            *t = out;
        }
        vce.oscposhi[k] = poshi;
        vce.oscposlo[k] = poslo as f32 / ONE24F;
    }
}

/// `INTERPOLATE_AMPLITUDE` of the FM amplitude, grouped as the fast-math
/// reference computes it: `((b - a) * (1 / size)) * x + a`.
#[inline]
fn interpolate_fm_amplitude(a: f32, b: f32, x: usize, size: usize) -> f32 {
    ((b - a) * (1.0 / size as f32)) * x as f32 + a
}

fn voice_oscillator_mix(vce: &mut Voice, modout: &[f32], tw_all: &mut [Vec<f32>], synth: &SynthT) {
    if vce.syncEnabled {
        voice_oscillator_sync(vce, modout, tw_all, synth);
    } else {
        voice_oscillator_linear_interpolation(vce, tw_all, synth);
    }

    if vce.FMnewamplitude > 1.0 {
        vce.FMnewamplitude = 1.0;
    }
    if vce.FMoldamplitude > 1.0 {
        vce.FMoldamplitude = 1.0;
    }

    let bs = synth.buffersize;
    if vce.FMVoice >= 0 {
        // if I use VoiceOut[] as modullator
        for tw in tw_all.iter_mut().take(vce.unison_size) {
            for i in 0..bs {
                let amp = interpolate_fm_amplitude(vce.FMoldamplitude, vce.FMnewamplitude, i, bs);
                tw[i] = tw[i] * (1.0 - amp) + amp * modout[i];
            }
        }
    } else {
        let mask = synth.oscilsize as i32 - 1;
        let fmsmp = vce.FMSmp.as_deref().unwrap_or(&[]);
        for k in 0..vce.unison_size {
            let mut poshiFM = vce.oscposhiFM[k];
            let mut posloFM = vce.oscposloFM[k];
            let freqhiFM = vce.oscfreqhiFM[k];
            let freqloFM = vce.oscfreqloFM[k];
            let tw = &mut tw_all[k];

            for i in 0..bs {
                let amp = interpolate_fm_amplitude(vce.FMoldamplitude, vce.FMnewamplitude, i, bs);
                let p = poshiFM as usize;
                tw[i] = tw[i] * (1.0 - amp) + amp * (fmsmp[p] * (1.0 - posloFM) + fmsmp[p + 1] * posloFM);
                posloFM += freqloFM;
                if posloFM >= 1.0 {
                    posloFM -= 1.0;
                    poshiFM += 1;
                }
                poshiFM += freqhiFM;
                poshiFM &= mask;
            }
            vce.oscposhiFM[k] = poshiFM;
            vce.oscposloFM[k] = posloFM;
        }
    }
}

fn voice_oscillator_ring_modulation(vce: &mut Voice, modout: &[f32], tw_all: &mut [Vec<f32>], synth: &SynthT) {
    if vce.syncEnabled {
        voice_oscillator_sync(vce, modout, tw_all, synth);
    } else {
        voice_oscillator_linear_interpolation(vce, tw_all, synth);
    }

    if vce.FMnewamplitude > 1.0 {
        vce.FMnewamplitude = 1.0;
    }
    if vce.FMoldamplitude > 1.0 {
        vce.FMoldamplitude = 1.0;
    }

    let bs = synth.buffersize;
    if vce.FMVoice >= 0 {
        // if I use VoiceOut[] as modullator
        for tw in tw_all.iter_mut().take(vce.unison_size) {
            for i in 0..bs {
                let amp = interpolate_fm_amplitude(vce.FMoldamplitude, vce.FMnewamplitude, i, bs);
                // fast-math: (1 - amp) + amp * m is (m - 1) * amp + 1
                tw[i] *= (modout[i] - 1.0) * amp + 1.0;
            }
        }
    } else {
        let mask = synth.oscilsize as i32 - 1;
        let fmsmp = vce.FMSmp.as_deref().unwrap_or(&[]);
        for k in 0..vce.unison_size {
            let mut poshiFM = vce.oscposhiFM[k];
            let mut posloFM = vce.oscposloFM[k];
            let freqhiFM = vce.oscfreqhiFM[k];
            let freqloFM = vce.oscfreqloFM[k];
            let tw = &mut tw_all[k];

            for i in 0..bs {
                let amp = interpolate_fm_amplitude(vce.FMoldamplitude, vce.FMnewamplitude, i, bs);
                let p = poshiFM as usize;
                // fast-math: s * amp + (1 - amp) is (s - 1) * amp + 1, the -1 folded into s
                tw[i] *= ((fmsmp[p] * (1.0 - posloFM) - 1.0) + fmsmp[p + 1] * posloFM) * amp + 1.0;
                posloFM += freqloFM;
                if posloFM >= 1.0 {
                    posloFM -= 1.0;
                    poshiFM += 1;
                }
                poshiFM += freqhiFM;
                poshiFM &= mask;
            }
            vce.oscposhiFM[k] = poshiFM;
            vce.oscposloFM[k] = posloFM;
        }
    }
}

/// Computes the modulator of one subvoice into `tw` (24-bit fixed point
/// phase, as in the sync and FM oscillators).
fn modulator_fixed_point(vce: &mut Voice, k: usize, tw: &mut [f32], synth: &SynthT, negate: bool) {
    let mask = synth.oscilsize as i32 - 1;
    let mut poshiFM = vce.oscposhiFM[k];
    let mut posloFM = (vce.oscposloFM[k] * ONE24 as f32) as i32;
    let freqhiFM = vce.oscfreqhiFM[k];
    let freqloFM = (vce.oscfreqloFM[k] * ONE24 as f32) as i32;
    let smps = vce.FMSmp.as_deref().unwrap_or(&[]);
    for t in tw.iter_mut().take(synth.buffersize) {
        let p = poshiFM as usize;
        *t = (smps[p] * (ONE24 - posloFM) as f32 + smps[p + 1] * posloFM as f32) / ONE24F;
        if negate {
            *t = -*t;
        }
        posloFM += freqloFM;
        if posloFM >= ONE24 {
            posloFM &= 0xff_ffff; // fmod(posloFM, 1.0f);
            poshiFM += 1;
        }
        poshiFM += freqhiFM;
        poshiFM &= mask;
    }
    vce.oscposhiFM[k] = poshiFM;
    vce.oscposloFM[k] = posloFM as f32 / ONE24F;
}

fn voice_oscillator_sync(vce: &mut Voice, modout: &[f32], tw_all: &mut [Vec<f32>], synth: &SynthT) {
    let bs = synth.buffersize;
    if vce.FMnewamplitude > 1.0 {
        vce.FMnewamplitude = 1.0;
    }
    if vce.FMoldamplitude > 1.0 {
        vce.FMoldamplitude = 1.0;
    }

    if vce.FMVoice >= 0 {
        // if I use VoiceOut[] as modulator copy it to tmpwave_unison[][]
        for tw in tw_all.iter_mut().take(vce.unison_size) {
            tw[..bs].copy_from_slice(&modout[..bs]);
        }
    } else {
        // Compute the modulator and store it in tmpwave_unison[][]
        for k in 0..vce.unison_size {
            modulator_fixed_point(vce, k, &mut tw_all[k], synth, false);
        }
    }

    let mask = synth.oscilsize as i32 - 1;
    let oscilsize_f = synth.oscilsize as f32;
    for k in 0..vce.unison_size {
        let mut poshi = vce.oscposhi[k];
        let mut poslo = (vce.oscposlo[k] * ONE24F) as i32;
        let freqhi = vce.oscfreqhi[k];
        let freqlo = (vce.oscfreqlo[k] * ONE24F) as i32;
        let smps = &vce.OscilSmp;
        let tw = &mut tw_all[k];
        let mut fmold = vce.FMoldsmp[k]; // load value from last tick
        for t in tw.iter_mut().take(bs) {
            // if zero is crossed on the rising slope of the modulator reset
            // phase at the carrier; if no modulation is selected reset only
            // in a timewindow narrowed by FMnewamplitude
            if ((*t > 0.0 && fmold <= 0.0) || (*t >= 0.0 && fmold < 0.0))
                && ((poshi as f32 / oscilsize_f) < vce.FMnewamplitude || vce.FMEnabled != FMTYPE::NONE)
            {
                fmold = *t;
                let p = poshi as usize;
                *t = ((smps[p] * (0x0100_0000 - poslo) as f32 + smps[p + 1] * poslo as f32) / ONE24F
                    + smps[0])
                    * (1.0 / 2.0);
                poslo = 0;
                poshi = 0;
                continue;
            }
            fmold = *t;
            let p = poshi as usize;
            *t = (smps[p] * (0x0100_0000 - poslo) as f32 + smps[p + 1] * poslo as f32) / ONE24F;
            poslo += freqlo; // increment fractional part (sample interval phase)
            poshi += freqhi + (poslo >> 24); // add overflow over 24 bits in poslo to poshi
            poslo &= 0xff_ffff; // remove overflow from poslo
            poshi &= mask; // remove overflow
        }
        vce.oscposhi[k] = poshi;
        vce.oscposlo[k] = poslo as f32 / ONE24F;
        vce.FMoldsmp[k] = fmold; // store value for next tick
    }
}

fn voice_oscillator_frequency_modulation(
    vce: &mut Voice,
    modout: &[f32],
    tw_all: &mut [Vec<f32>],
    synth: &SynthT,
    FMmode: u8,
) {
    let bs = synth.buffersize;
    let is_pw = FMmode == FMTYPE::PW_MOD;
    if vce.FMVoice >= 0 {
        // if I use VoiceOut[] as modulator
        for (k, tw) in tw_all.iter_mut().enumerate().take(vce.unison_size) {
            if is_pw && (k & 1) != 0 {
                for i in 0..bs {
                    tw[i] = -modout[i];
                }
            } else {
                tw[..bs].copy_from_slice(&modout[..bs]);
            }
        }
    } else {
        // Compute the modulator and store it in tmpwave_unison[][]
        for k in 0..vce.unison_size {
            modulator_fixed_point(vce, k, &mut tw_all[k], synth, is_pw && (k & 1) != 0);
        }
    }

    // Amplitude interpolation
    if above_amplitude_threshold(vce.FMoldamplitude, vce.FMnewamplitude) {
        for tw in tw_all.iter_mut().take(vce.unison_size) {
            for (i, t) in tw.iter_mut().enumerate().take(bs) {
                *t *= interpolate_fm_amplitude(vce.FMoldamplitude, vce.FMnewamplitude, i, bs);
            }
        }
    } else {
        for tw in tw_all.iter_mut().take(vce.unison_size) {
            for t in tw.iter_mut().take(bs) {
                *t *= vce.FMnewamplitude;
            }
        }
    }

    // normalize: makes all sample-rates, oscil_sizes to produce same sound
    if FMmode == FMTYPE::FREQ_MOD {
        // Frequency modulation
        let normalize = synth.oscilsize_f * (1.0 / 262_144.0) * 44_100.0 / synth.samplerate_f;
        for k in 0..vce.unison_size {
            let tw = &mut tw_all[k];
            let mut fmold = vce.FMoldsmp[k];
            for t in tw.iter_mut().take(bs) {
                fmold += *t * normalize;
                *t = fmold;
            }
            vce.FMoldsmp[k] = fmold;
        }
    } else {
        // Phase or PWM modulation
        let normalize = synth.oscilsize_f * (1.0 / 262_144.0);
        for tw in tw_all.iter_mut().take(vce.unison_size) {
            for t in tw.iter_mut().take(bs) {
                *t *= normalize;
            }
        }
    }

    // do the modulation
    let mask = synth.oscilsize as i32 - 1;
    for k in 0..vce.unison_size {
        let smps = &vce.OscilSmp;
        let tw = &mut tw_all[k];
        let mut fmold = vce.FMoldsmp[k];
        let mut poshi = vce.oscposhi[k];
        let mut poslo = (vce.oscposlo[k] * ONE24 as f32) as i32;
        let freqhi = vce.oscfreqhi[k];
        let freqlo = (vce.oscfreqlo[k] * ONE24 as f32) as i32;

        for t in tw.iter_mut().take(bs) {
            if vce.syncEnabled && ((*t > 0.0 && fmold <= 0.0) || (*t >= 0.0 && fmold < 0.0)) {
                poshi = 0;
                poslo = 0;
            }
            fmold = *t;
            let FMmodfreqhi = f2i(*t);
            let mut FMmodfreqlo = *t - FMmodfreqhi as f32; // fmod(tw[i], 1.0f);
            if FMmodfreqlo < 0.0 {
                FMmodfreqlo += 1.0;
            }

            // carrier
            let mut carposhi = poshi.wrapping_add(FMmodfreqhi);
            // Zyn quirk: the fraction is added unscaled to a 24-bit fixed
            // point value.
            let mut carposlo = (poslo as f32 + FMmodfreqlo) as i32;
            if is_pw && (k & 1) != 0 {
                carposhi = carposhi.wrapping_add(vce.phase_offset);
            }

            if carposlo >= ONE24 {
                carposhi = carposhi.wrapping_add(1);
                carposlo &= 0xff_ffff; // fmod(carposlo, 1.0f);
            }
            carposhi &= mask;

            let p = carposhi as usize;
            *t = (smps[p] * (ONE24 - carposlo) as f32 + smps[p + 1] * carposlo as f32) / ONE24F;

            poslo += freqlo;
            if poslo >= ONE24 {
                poslo &= 0xff_ffff; // fmod(poslo, 1.0f);
                poshi += 1;
            }

            poshi += freqhi;
            poshi &= mask;
        }
        vce.oscposhi[k] = poshi;
        vce.oscposlo[k] = poslo as f32 / ONE24F;
    }
}

fn voice_white_noise(vce: &Voice, tw_all: &mut [Vec<f32>], synth: &SynthT) {
    for tw in tw_all.iter_mut().take(vce.unison_size) {
        for t in tw.iter_mut().take(synth.buffersize) {
            *t = rnd() * 2.0 - 1.0;
        }
    }
}

fn voice_pink_noise(vce: &mut Voice, tw_all: &mut [Vec<f32>], synth: &SynthT) {
    for k in 0..vce.unison_size {
        let tw = &mut tw_all[k];
        let o = if k > 0 { 7 } else { 0 };
        let f = &mut vce.pinking[o..o + 7];
        for t in tw.iter_mut().take(synth.buffersize) {
            let white = (rnd() - 0.5) * (1.0 / 4.0);
            f[0] = 0.99886 * f[0] + white * 0.055_517_9;
            f[1] = 0.99332 * f[1] + white * 0.075_075_9;
            f[2] = 0.96900 * f[2] + white * 0.153_852;
            f[3] = 0.86650 * f[3] + white * 0.310_485_6;
            f[4] = 0.55000 * f[4] + white * 0.532_952_2;
            f[5] = -0.7616 * f[5] - white * 0.016_898;
            *t = f[0] + f[1] + f[2] + f[3] + f[4] + f[5] + f[6] + white * 0.5362;
            f[6] = white * 0.115_926;
        }
    }
}

fn voice_dc(vce: &Voice, tw_all: &mut [Vec<f32>], synth: &SynthT) {
    for tw in tw_all.iter_mut().take(vce.unison_size) {
        tw[..synth.buffersize].fill(1.0);
    }
}

// ---------------------------------------------------------------------------

impl ADnote {
    pub fn new(
        pars: &mut ADnoteParameters,
        ctx: &NoteCtx,
        spars: &SynthParams,
        const_power_mixing: bool,
    ) -> Self {
        let synth = ctx.synth;
        let bs = synth.buffersize;
        let mut st = NoteState {
            base: SynthNoteBase::new(synth, spars, const_power_mixing),
            stereo: pars.GlobalPar.PStereo,
            note_log2_freq: spars.note_log2_freq,
            velocity: spars.velocity,
            NoteEnabled: true,
            Detune: 0.0,
            Volume: 0.0,
            Panning: 0.0,
            Fadein_adjustment: 0.0,
            Punch: Punch::default(),
            voices: (0..NUM_VOICES).map(|_| Voice::default()).collect(),
            tmpwavel: vec![0.0; bs],
            tmpwaver: vec![0.0; bs],
            max_unison: 1,
            tmpwave_unison: Vec::new(),
            bypassl: vec![0.0; bs],
            bypassr: vec![0.0; bs],
            zeros: vec![0.0; bs],
            globaloldamplitude: 0.0,
            globalnewamplitude: 0.0,
            portamento: spars.portamento,
            bandwidthDetuneMultiplier: 0.0,
        };

        st.Detune = getdetune(
            pars.GlobalPar.PDetuneType,
            pars.GlobalPar.PCoarseDetune,
            pars.GlobalPar.PDetune,
        );
        st.bandwidthDetuneMultiplier = pars.get_bandwidth_detune_multiplier();

        if pars.GlobalPar.PPanning == 0 {
            st.Panning = st.base.get_random_float();
        } else {
            st.Panning = pars.GlobalPar.PPanning as f32 * (1.0 / 128.0);
        }

        st.Fadein_adjustment =
            pars.GlobalPar.Fadein_adjustment as f32 / FADEIN_ADJUSTMENT_SCALE as f32;
        st.Fadein_adjustment *= st.Fadein_adjustment;
        if pars.GlobalPar.PPunchStrength != 0 {
            st.Punch.Enabled = true;
            st.Punch.t = 1.0; // start from 1.0f and to 0.0f
            st.Punch.initialvalue = (crate::fastmath::powc(2.3025851_f32, pars.GlobalPar.PPunchStrength as f32 * (1.5 * (1.0 / 127.0)))
                - 1.0)
                * vel_f(st.velocity, pars.GlobalPar.PPunchVelocitySensing);
            // 0.1f .. 100 ms
            let time = crate::fastmath::powc(2.3025851_f32, pars.GlobalPar.PPunchTime as f32 * (3.0 * (1.0 / 127.0))) * (1.0 / 10000.0);
            let stretch = (440.0 / crate::fastmath::pow2(spars.note_log2_freq))
                .powf(pars.GlobalPar.PPunchStretch as f32 * (1.0 / 64.0));
            st.Punch.dt = 1.0 / (time * synth.samplerate_f * stretch);
        } else {
            st.Punch.Enabled = false;
        }

        for nvoice in 0..NUM_VOICES {
            st.setup_voice(pars, ctx, nvoice);
        }

        st.max_unison = 1;
        for v in &st.voices {
            if v.unison_size > st.max_unison {
                st.max_unison = v.unison_size;
            }
        }

        st.tmpwave_unison = (0..st.max_unison).map(|_| vec![0.0; bs]).collect();

        // initparameters(): the global part first, then the voices
        let basefreq = crate::fastmath::pow2(st.note_log2_freq);
        let gp = &mut pars.GlobalPar;
        let FreqEnvelope = Envelope::new(&mut gp.FreqEnvelope, basefreq, synth.dt());
        let FreqLfo = LFO::new(&gp.FreqLfo, basefreq, ctx.time);
        let AmpEnvelope = Envelope::new(&mut gp.AmpEnvelope, basefreq, synth.dt());
        let AmpLfo = LFO::new(&gp.AmpLfo, basefreq, ctx.time);

        st.Volume = db2rap(gp.Volume) * vel_f(st.velocity, gp.PAmpVelocityScaleFunction); // sensing

        let Filter = ModFilter::new(&gp.GlobalFilter, synth, st.stereo, basefreq);
        let FilterEnvelope = Envelope::new(&mut gp.FilterEnvelope, basefreq, synth.dt());
        let FilterLfo = LFO::new(&gp.FilterLfo, basefreq, ctx.time);

        let mut note = ADnote {
            st,
            g: GlobalRt { FreqEnvelope, FreqLfo, AmpEnvelope, AmpLfo, Filter, FilterEnvelope, FilterLfo },
        };
        note.g.Filter.update_sense(
            note.st.velocity,
            pars.GlobalPar.PFilterVelocityScale,
            pars.GlobalPar.PFilterVelocityScaleFunction,
        );
        note.initparameters_voices(pars, ctx, basefreq);
        note
    }

    /// The rest of `initparameters()`, after `Global::initparameters`.
    fn initparameters_voices(&mut self, pars: &mut ADnoteParameters, ctx: &NoteCtx, basefreq: f32) {
        let synth = ctx.synth;
        let ADnote { st, g } = self;

        g.AmpEnvelope.envout_db(); // discard the first envelope output
        st.globalnewamplitude = st.Volume
            * g.AmpEnvelope.envout_db()
            * g.AmpLfo.amplfoout(&pars.GlobalPar.AmpLfo, ctx.time);

        // Forbids the Modulation Voice to be greater or equal than voice
        for (i, v) in st.voices.iter_mut().enumerate() {
            if v.FMVoice >= i as i32 {
                v.FMVoice = -1;
            }
        }

        // Voice Parameter init
        for nvoice in 0..NUM_VOICES {
            if !st.voices[nvoice].Enabled {
                continue;
            }

            {
                let param = &pars.VoicePar[nvoice];
                let velocity = st.velocity;
                let vce = &mut st.voices[nvoice];
                vce.noisetype = param.Type;
                // Voice Amplitude Parameters Init
                vce.Volume = db2rap(param.volume) // -60dB..0dB
                    * vel_f(velocity, param.PAmpVelocityScaleFunction);
                if param.volume == -60.0 {
                    vce.Volume = 0.0;
                }

                if param.PVolumeminus {
                    vce.Volume = -vce.Volume;
                }
            }

            if pars.VoicePar[nvoice].PPanning == 0 {
                st.voices[nvoice].Panning = st.base.get_random_float();
            } else {
                st.voices[nvoice].Panning = pars.VoicePar[nvoice].PPanning as f32 * (1.0 / 128.0);
            }

            {
                let param = &mut pars.VoicePar[nvoice];
                let vce = &mut st.voices[nvoice];
                vce.newamplitude = 1.0;
                if param.PAmpEnvelopeEnabled {
                    let mut e = Envelope::new(&mut param.AmpEnvelope, basefreq, synth.dt());
                    e.envout_db(); // discard the first envelope sample
                    vce.newamplitude *= e.envout_db();
                    vce.AmpEnvelope = Some(e);
                }

                if param.PAmpLfoEnabled {
                    let mut l = LFO::new(&param.AmpLfo, basefreq, ctx.time);
                    vce.newamplitude *= l.amplfoout(&param.AmpLfo, ctx.time);
                    vce.AmpLfo = Some(l);
                }

                // Voice Frequency Parameters Init
                if param.PFreqEnvelopeEnabled {
                    vce.FreqEnvelope = Some(Envelope::new(&mut param.FreqEnvelope, basefreq, synth.dt()));
                }

                if param.PFreqLfoEnabled {
                    vce.FreqLfo = Some(LFO::new(&param.FreqLfo, basefreq, ctx.time));
                }
            }

            // Voice Filter Parameters Init
            if pars.VoicePar[nvoice].PFilterEnabled {
                let filterFreq = if pars.VoicePar[nvoice].VoiceFilter.Pcategory == 4 {
                    st.getvoicebasefreq(ctx.ctl, nvoice, 0.0, false)
                } else {
                    basefreq
                };
                let param = &mut pars.VoicePar[nvoice];
                let vce = &mut st.voices[nvoice];
                let mut f = ModFilter::new(&param.VoiceFilter, synth, st.stereo, filterFreq);
                f.update_sense(st.velocity, param.PFilterVelocityScale, param.PFilterVelocityScaleFunction);
                vce.Filter = Some(f);

                if param.PFilterEnvelopeEnabled {
                    vce.FilterEnvelope =
                        Some(Envelope::new(&mut param.FilterEnvelope, basefreq, synth.dt()));
                }

                if param.PFilterLfoEnabled {
                    vce.FilterLfo = Some(LFO::new(&param.FilterLfo, basefreq, ctx.time));
                }
            }

            // Voice Modulation Parameters Init
            let (fmenabled, fmvoice) = (st.voices[nvoice].FMEnabled, st.voices[nvoice].FMVoice);
            if fmenabled != FMTYPE::NONE && fmvoice < 0 {
                pars.VoicePar[nvoice].FmGn.newrandseed(prng());
                st.voices[nvoice].FMSmp = Some(vec![0.0; synth.oscilsize + OSCIL_SMP_EXTRA_SAMPLES]);

                // Perform Anti-aliasing only on MIX or RING MODULATION
                let mut vc = nvoice;
                if pars.VoicePar[nvoice].PextFMoscil != -1 {
                    vc = pars.VoicePar[nvoice].PextFMoscil as usize;
                }

                let mut tmp = 1.0;
                if pars.VoicePar[vc].FmGn.Padaptiveharmonics != 0
                    || fmenabled == FMTYPE::MIX
                    || fmenabled == FMTYPE::RING_MOD
                {
                    tmp = st.get_fm_voice_base_freq(ctx.ctl, nvoice, false);
                }

                if !pars.GlobalPar.Hrandgrouping {
                    pars.VoicePar[vc].FmGn.newrandseed(prng());
                }

                let oscilsize = synth.oscilsize;
                let vce = &mut st.voices[nvoice];
                let fmsmp = vce.FMSmp.as_mut().unwrap();
                for k in 0..vce.unison_size {
                    vce.oscposhiFM[k] = (vce.oscposhi[k]
                        + pars.VoicePar[vc].FmGn.get(fmsmp, tmp, None) as i32)
                        % oscilsize as i32;
                }

                for i in 0..OSCIL_SMP_EXTRA_SAMPLES {
                    fmsmp[oscilsize + i] = fmsmp[i];
                }
                let oscposhiFM_add = ((pars.VoicePar[nvoice].PFMoscilphase as f32 - 64.0) * (1.0 / 128.0)
                    * oscilsize as f32
                    + (oscilsize * 4) as f32) as i32;
                for k in 0..vce.unison_size {
                    vce.oscposhiFM[k] += oscposhiFM_add;
                    vce.oscposhiFM[k] %= oscilsize as i32;
                }
            }

            let param = &mut pars.VoicePar[nvoice];
            let vce = &mut st.voices[nvoice];
            if param.PFMFreqEnvelopeEnabled {
                vce.FMFreqEnvelope = Some(Envelope::new(&mut param.FMFreqEnvelope, basefreq, synth.dt()));
            }

            vce.FMnewamplitude = vce.FMVolume.get() * ctx.ctl.fmamp.relamp;

            if param.PFMAmpEnvelopeEnabled {
                let mut e = Envelope::new(&mut param.FMAmpEnvelope, basefreq, synth.dt());
                vce.FMnewamplitude *= e.envout_db();
                vce.FMAmpEnvelope = Some(e);
            }
        }

        let mut tmp = [false; NUM_VOICES];
        for nvoice in 0..NUM_VOICES {
            for t in tmp.iter_mut().skip(nvoice + 1) {
                *t = false;
            }
            for i in nvoice + 1..NUM_VOICES {
                if st.voices[i].FMVoice == nvoice as i32 && !tmp[i] {
                    st.voices[nvoice].VoiceOut = Some(vec![0.0; synth.buffersize]);
                    tmp[i] = true;
                }
            }

            if let Some(out) = st.voices[nvoice].VoiceOut.as_mut() {
                out.fill(0.0);
            }
        }
    }

    /// `cloneLegato()`. Zyn quirk: the clone is built with the default
    /// `constPowerMixing` (true), whatever the original had.
    pub fn clone_legato(&self, pars: &mut ADnoteParameters, ctx: &NoteCtx) -> ADnote {
        let sp = SynthParams {
            velocity: self.st.velocity,
            portamento: self.st.portamento,
            note_log2_freq: self.st.base.legato.param.note_log2_freq,
            quiet: true,
            seed: self.st.base.initial_seed,
        };
        ADnote::new(pars, ctx, &sp, true)
    }

    /// `legatonote()`: mostly a copy of the constructor and
    /// `initparameters()`, altering the note that is already playing.
    pub fn legatonote(&mut self, pars: &mut ADnoteParameters, ctx: &NoteCtx, lpars: &LegatoParams) {
        let ADnote { st, g } = self;

        // Manage legato stuff
        if st.base.legato.update(lpars) {
            return;
        }

        st.portamento = lpars.portamento;
        st.note_log2_freq = lpars.note_log2_freq;
        st.base.initial_seed = lpars.seed;
        st.base.current_prng_state = lpars.seed;

        if lpars.velocity > 1.0 {
            st.velocity = 1.0;
        } else {
            st.velocity = lpars.velocity;
        }

        let basefreq = crate::fastmath::pow2(st.note_log2_freq);

        st.Detune = getdetune(
            pars.GlobalPar.PDetuneType,
            pars.GlobalPar.PCoarseDetune,
            pars.GlobalPar.PDetune,
        );
        st.bandwidthDetuneMultiplier = pars.get_bandwidth_detune_multiplier();

        if pars.GlobalPar.PPanning != 0 {
            st.Panning = pars.GlobalPar.PPanning as f32 * (1.0 / 128.0);
        }

        g.Filter.update_sense(
            st.velocity,
            pars.GlobalPar.PFilterVelocityScale,
            pars.GlobalPar.PFilterVelocityScaleFunction,
        );

        for nvoice in 0..NUM_VOICES {
            if !st.voices[nvoice].Enabled {
                continue; // (gf) Stay the same as first note in legato.
            }

            {
                let vce = &mut st.voices[nvoice];
                let param = &pars.VoicePar[nvoice];
                vce.fixedfreq = param.Pfixedfreq;
                vce.fixedfreqET = param.PfixedfreqET as i32;
            }

            st.setup_voice_detune(pars, nvoice);

            let param = &pars.VoicePar[nvoice];
            {
                let velocity = st.velocity;
                let vce = &mut st.voices[nvoice];
                if let Some(f) = vce.Filter.as_mut() {
                    f.update_sense(velocity, param.PFilterVelocityScale, param.PFilterVelocityScaleFunction);
                }

                vce.filterbypass = param.Pfilterbypass;
                vce.filterFcCtlBypass = param.PfilterFcCtlBypass;

                vce.FMVoice = param.PFMVoice as i32;
            }

            // Compute the Voice's modulator volume (incl. damping)
            let vbase = st.getvoicebasefreq(ctx.ctl, nvoice, 0.0, false);
            let mut fmvoldamp = (440.0 / vbase).powf(param.PFMVolumeDamp as f32 * (1.0 / 64.0) - 1.0);

            let FMVolume;
            match st.voices[nvoice].FMEnabled {
                FMTYPE::PHASE_MOD | FMTYPE::PW_MOD => {
                    fmvoldamp = (440.0 / vbase).powf(param.PFMVolumeDamp as f32 * (1.0 / 64.0));
                    FMVolume =
                        ((param.FMvolume * (1.0 / 100.0) * FM_AMP_MULTIPLIER).exp() - 1.0) * fmvoldamp * 4.0;
                }
                FMTYPE::FREQ_MOD => {
                    FMVolume =
                        ((param.FMvolume * (1.0 / 100.0) * FM_AMP_MULTIPLIER).exp() - 1.0) * fmvoldamp * 4.0;
                }
                _ => {
                    if fmvoldamp > 1.0 {
                        fmvoldamp = 1.0;
                    }
                    FMVolume = param.FMvolume * (1.0 / 100.0) * fmvoldamp;
                }
            }

            // Voice's modulator velocity sensing
            let velocity = st.velocity;
            st.voices[nvoice]
                .FMVolume
                .set(FMVolume * vel_f(velocity, param.PFMVelocityScaleFunction));
        }

        // Altered content of initparameters():
        st.Volume = db2rap(pars.GlobalPar.Volume) // -60 dB .. 20 dB
            * vel_f(st.velocity, pars.GlobalPar.PAmpVelocityScaleFunction); // velocity sensing

        g.Filter.update_sense(
            st.velocity,
            pars.GlobalPar.PFilterVelocityScale,
            pars.GlobalPar.PFilterVelocityScaleFunction,
        );
        g.Filter.update_note_freq(&pars.GlobalPar.GlobalFilter, basefreq);

        // Forbids the Modulation Voice to be greater or equal than voice
        for (i, v) in st.voices.iter_mut().enumerate() {
            if v.FMVoice >= i as i32 {
                v.FMVoice = -1;
            }
        }

        // Voice Parameter init
        for nvoice in 0..NUM_VOICES {
            if !st.voices[nvoice].Enabled {
                continue;
            }

            {
                let param = &pars.VoicePar[nvoice];
                let velocity = st.velocity;
                let vce = &mut st.voices[nvoice];
                vce.noisetype = param.Type;
                // Voice Amplitude Parameters Init
                vce.Volume = db2rap(param.volume) // -60 dB .. 0 dB
                    * vel_f(velocity, param.PAmpVelocityScaleFunction); // velocity
                if param.volume == -60.0 {
                    vce.Volume = 0.0;
                }

                if param.PVolumeminus {
                    vce.Volume = -vce.Volume;
                }

                vce.AAEnabled = param.PAAEnabled;
            }

            if pars.VoicePar[nvoice].PPanning == 0 {
                st.voices[nvoice].Panning = st.base.get_random_float();
            } else {
                st.voices[nvoice].Panning = pars.VoicePar[nvoice].PPanning as f32 * (1.0 / 128.0);
            }

            {
                let param = &pars.VoicePar[nvoice];
                let velocity = st.velocity;
                let vce = &mut st.voices[nvoice];
                vce.newamplitude = 1.0;
                if param.PAmpEnvelopeEnabled {
                    if let Some(e) = vce.AmpEnvelope.as_mut() {
                        vce.newamplitude *= e.envout_db();
                    }
                }

                if param.PAmpLfoEnabled {
                    if let Some(l) = vce.AmpLfo.as_mut() {
                        vce.newamplitude *= l.amplfoout(&param.AmpLfo, ctx.time);
                    }
                }

                if let Some(f) = vce.Filter.as_mut() {
                    f.update_sense(velocity, param.PFilterVelocityScale, param.PFilterVelocityScaleFunction);
                    f.update_note_freq(&param.VoiceFilter, basefreq);
                }
            }

            // Voice Modulation Parameters Init
            let vce = &st.voices[nvoice];
            if (vce.FMEnabled != FMTYPE::NONE || vce.syncEnabled) && vce.FMVoice < 0 {
                pars.VoicePar[nvoice].FmGn.newrandseed(prng());

                // Perform Anti-aliasing only on MIX or RING MODULATION
                let mut vc = nvoice;
                if pars.VoicePar[nvoice].PextFMoscil != -1 {
                    vc = pars.VoicePar[nvoice].PextFMoscil as usize;
                }

                if !pars.GlobalPar.Hrandgrouping {
                    pars.VoicePar[vc].FmGn.newrandseed(prng());
                }

                // Zyn quirk: the modulator table is not regenerated here,
                // only its wrap-around copy refreshed.
                let oscilsize = synth_oscilsize(ctx);
                if let Some(fmsmp) = st.voices[nvoice].FMSmp.as_mut() {
                    for i in 0..OSCIL_SMP_EXTRA_SAMPLES {
                        fmsmp[oscilsize + i] = fmsmp[i];
                    }
                }
            }

            let param = &pars.VoicePar[nvoice];
            let vce = &mut st.voices[nvoice];
            vce.FMnewamplitude = vce.FMVolume.get() * ctx.ctl.fmamp.relamp;

            if param.PFMAmpEnvelopeEnabled {
                if let Some(e) = vce.FMAmpEnvelope.as_mut() {
                    vce.FMnewamplitude *= e.envout_db();
                }
            }
        }
        // (The C++ ends with a loop over the modulator voices whose result
        // it never uses.)
    }

    /// Computes all the parameters for each tick.
    fn computecurrentparameters(&mut self, pars: &ADnoteParameters, ctx: &NoteCtx) {
        let synth = ctx.synth;
        let ctl = ctx.ctl;
        let time = ctx.time;
        let ADnote { st, g } = self;

        let relfreq = st.base.get_filter_cutoff_rel_freq(ctl);

        let globalpitch = 0.01
            * (g.FreqEnvelope.envout() + g.FreqLfo.lfoout(&pars.GlobalPar.FreqLfo, time) * ctl.modwheel.relmod);
        st.globaloldamplitude = st.globalnewamplitude;
        // fast-math: Volume * envout_dB() * amplfoout() is computed as
        // (amplfoout() * envout_dB()) * Volume
        let global_env_db = g.AmpEnvelope.envout_db();
        st.globalnewamplitude = (g.AmpLfo.amplfoout(&pars.GlobalPar.AmpLfo, time) * global_env_db) * st.Volume;

        g.Filter.update(
            &pars.GlobalPar.GlobalFilter,
            synth,
            time,
            relfreq,
            ctl.filterq.relq,
            Some(&mut g.FilterEnvelope),
            Some((&mut g.FilterLfo, &pars.GlobalPar.FilterLfo)),
        );

        // compute the portamento, if it is used by this note
        let mut portamentofreqdelta_log2 = 0.0;
        if let Some(slot) = st.portamento {
            // this voice uses portamento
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

        // compute parameters for all voices
        for nvoice in 0..NUM_VOICES {
            if !st.voices[nvoice].Enabled {
                continue;
            }
            st.voices[nvoice].DelayTicks -= 1;
            if st.voices[nvoice].DelayTicks > 0 {
                continue;
            }

            st.compute_unison_freq_rap(ctl, nvoice);

            let param = &pars.VoicePar[nvoice];
            {
                let vce = &mut st.voices[nvoice];

                // Voice Amplitude
                vce.oldamplitude = vce.newamplitude;
                vce.newamplitude = 1.0;

                if let Some(e) = vce.AmpEnvelope.as_mut() {
                    vce.newamplitude *= e.envout_db();
                }

                if let Some(l) = vce.AmpLfo.as_mut() {
                    vce.newamplitude *= l.amplfoout(&param.AmpLfo, time);
                }

                // Voice Filter
                if let Some(f) = vce.Filter.as_mut() {
                    let voicerelfreq = if !vce.filterFcCtlBypass { relfreq } else { 0.0 };
                    f.update(
                        &param.VoiceFilter,
                        synth,
                        time,
                        voicerelfreq,
                        ctl.filterq.relq,
                        vce.FilterEnvelope.as_mut(),
                        vce.FilterLfo.as_mut().map(|l| (l, &*param.FilterLfo)),
                    );
                }
            }

            if st.voices[nvoice].noisetype == 0 {
                // compute only if the voice isn't noise

                // Voice Frequency
                let mut voicepitch = 0.0;
                {
                    let vce = &mut st.voices[nvoice];
                    if let Some(l) = vce.FreqLfo.as_mut() {
                        // fast-math: lfoout() / 100 * relbw is (0.01 * relbw) * lfoout()
                        voicepitch += ((1.0 / 100.0) * ctl.bandwidth.relbw) * l.lfoout(&param.FreqLfo, time);
                    }

                    if let Some(e) = vce.FreqEnvelope.as_mut() {
                        voicepitch += e.envout() * (1.0 / 100.0);
                    }
                }

                // Hz frequency
                let mut voicefreq = st.getvoicebasefreq(
                    ctl,
                    nvoice,
                    portamentofreqdelta_log2 + (voicepitch + globalpitch) * (1.0 / 12.0),
                    false,
                );
                // change the frequency by the controller
                voicefreq *= ctl.pitchwheel.relfreq.powf(st.voices[nvoice].BendAdjust);
                let offset = st.voices[nvoice].OffsetHz;
                st.setfreq(synth, nvoice, voicefreq + offset);

                // Modulator
                if st.voices[nvoice].FMEnabled != FMTYPE::NONE || st.voices[nvoice].syncEnabled {
                    let vce = &mut st.voices[nvoice];
                    let mut FMrelativepitch = vce.FMDetune * (1.0 / 100.0);
                    if let Some(e) = vce.FMFreqEnvelope.as_mut() {
                        FMrelativepitch += e.envout() * (1.0 / 100.0);
                    }
                    let FMfreq = if vce.FMFreqFixed {
                        crate::fastmath::pow2(FMrelativepitch * (1.0 / 12.0)) * 440.0
                    } else {
                        crate::fastmath::pow2(FMrelativepitch * (1.0 / 12.0)) * voicefreq
                    };
                    st.setfreq_fm(synth, nvoice, FMfreq);

                    let vce = &mut st.voices[nvoice];
                    vce.FMoldamplitude = vce.FMnewamplitude;
                    vce.FMnewamplitude = vce.FMVolume.get() * ctl.fmamp.relamp;
                    if let Some(e) = vce.FMAmpEnvelope.as_mut() {
                        vce.FMnewamplitude *= e.envout_db();
                    }
                }
            }
        }
    }

    /// Computes one buffer. Returns false once the note is finished.
    pub fn noteout(
        &mut self,
        pars: &mut ADnoteParameters,
        ctx: &NoteCtx,
        outl: &mut [f32],
        outr: &mut [f32],
    ) -> bool {
        let synth = ctx.synth;
        let bs = synth.buffersize;
        outl[..bs].copy_from_slice(&synth.denormalkillbuf[..bs]);
        outr[..bs].copy_from_slice(&synth.denormalkillbuf[..bs]);

        if !self.st.NoteEnabled {
            return false;
        }

        self.st.bypassl.fill(0.0);
        self.st.bypassr.fill(0.0);
        // Update Changed Parameters From UI
        for nvoice in 0..NUM_VOICES {
            if !self.st.voices[nvoice].Enabled || self.st.voices[nvoice].DelayTicks > 0 {
                continue;
            }
            self.st.setup_voice_detune(pars, nvoice);
            self.st.setup_voice_mod(pars, ctx, nvoice, false);
        }

        self.computecurrentparameters(pars, ctx);

        let st = &mut self.st;
        let stereo = st.stereo;
        for nvoice in 0..NUM_VOICES {
            if !st.voices[nvoice].Enabled || st.voices[nvoice].DelayTicks > 0 {
                continue;
            }

            {
                let (lower, rest) = st.voices.split_at_mut(nvoice);
                let vce = &mut rest[0];
                let modout: &[f32] = if vce.FMVoice >= 0 {
                    lower
                        .get(vce.FMVoice as usize)
                        .and_then(|v| v.VoiceOut.as_deref())
                        .unwrap_or(&st.zeros)
                } else {
                    &st.zeros
                };
                let tw = &mut st.tmpwave_unison;
                match vce.noisetype {
                    0 => match vce.FMEnabled {
                        // voice mode=sound
                        FMTYPE::MIX => voice_oscillator_mix(vce, modout, tw, synth),
                        FMTYPE::RING_MOD => voice_oscillator_ring_modulation(vce, modout, tw, synth),
                        FMTYPE::FREQ_MOD | FMTYPE::PHASE_MOD | FMTYPE::PW_MOD => {
                            let mode = vce.FMEnabled;
                            voice_oscillator_frequency_modulation(vce, modout, tw, synth, mode)
                        }
                        _ => {
                            if vce.AAEnabled {
                                voice_oscillator_sinc_interpolation(vce, tw, synth);
                            } else if vce.syncEnabled {
                                voice_oscillator_sync(vce, modout, tw, synth);
                            } else {
                                voice_oscillator_linear_interpolation(vce, tw, synth);
                            }
                        }
                    },
                    1 => voice_white_noise(vce, tw, synth),
                    2 => voice_pink_noise(vce, tw, synth),
                    _ => voice_dc(vce, tw, synth),
                }
            }

            // Voice Processing
            let vce = &mut st.voices[nvoice];

            // mix subvoices into voice
            st.tmpwavel.fill(0.0);
            if stereo {
                st.tmpwaver.fill(0.0);
            }
            for k in 0..vce.unison_size {
                let tw = &st.tmpwave_unison[k];
                if stereo {
                    let mut stereo_pos = 0.0f32;
                    let is_pwm = vce.FMEnabled == FMTYPE::PW_MOD;
                    if is_pwm {
                        if vce.unison_size > 2 {
                            stereo_pos =
                                (k / 2) as f32 / (vce.unison_size / 2 - 1) as f32 * 2.0 - 1.0;
                        }
                    } else if vce.unison_size > 1 {
                        stereo_pos = k as f32 / (vce.unison_size - 1) as f32 * 2.0 - 1.0;
                    }
                    let stereo_spread = vce.unison_stereo_spread * 2.0; // between 0 and 2.0f
                    if stereo_spread > 1.0 {
                        let stereo_pos_1 = if stereo_pos >= 0.0 { 1.0 } else { -1.0 };
                        stereo_pos = (2.0 - stereo_spread) * stereo_pos
                            + (stereo_spread - 1.0) * stereo_pos_1;
                    } else {
                        stereo_pos *= stereo_spread;
                    }

                    if vce.unison_size == 1 || (is_pwm && vce.unison_size == 2) {
                        stereo_pos = 0.0;
                    }
                    let panning = (stereo_pos + 1.0) * 0.5;

                    let mut lvol;
                    let mut rvol;
                    if st.base.const_power_mixing() {
                        lvol = (1.0 - panning).sqrt();
                        rvol = panning.sqrt();
                    } else {
                        // compatibility mode
                        lvol = (1.0 - panning) * 2.0;
                        if lvol > 1.0 {
                            lvol = 1.0;
                        }
                        rvol = panning * 2.0;
                        if rvol > 1.0 {
                            rvol = 1.0;
                        }
                    }

                    if vce.unison_invert_phase[k] {
                        lvol = -lvol;
                        rvol = -rvol;
                    }

                    for i in 0..bs {
                        st.tmpwavel[i] += tw[i] * lvol;
                    }
                    for i in 0..bs {
                        st.tmpwaver[i] += tw[i] * rvol;
                    }
                } else {
                    for i in 0..bs {
                        st.tmpwavel[i] += tw[i];
                    }
                }
                if nvoice == 0
                    && let Some(w) = &ctx.watch
                {
                    w.noteout(NoteKind::Ad, "be4_mix", &st.tmpwavel[..bs]);
                }
            }

            // reduce the amplitude for large unison sizes
            // fast-math: 1.0f / sqrtf(x) is rsqrtss with one Newton-Raphson step
            let unison_amplitude = crate::fastmath::rsqrt_nr(vce.unison_size as f32);

            // Amplitude
            let oldam = vce.oldamplitude * unison_amplitude;
            let newam = vce.newamplitude * unison_amplitude;

            if above_amplitude_threshold(oldam, newam) {
                let mut rest = bs;
                // test if the amplitude if raising and the difference is high
                if newam > oldam && (newam - oldam) > 0.25 {
                    rest = 10;
                    if rest > bs {
                        rest = bs;
                    }
                    for i in 0..bs - rest {
                        st.tmpwavel[i] *= oldam;
                    }
                    if stereo {
                        for i in 0..bs - rest {
                            st.tmpwaver[i] *= oldam;
                        }
                    }
                }
                // Amplitude interpolation
                for i in 0..rest {
                    // fast-math: grouped as i * ((new - old) / rest) + old
                    let amp = i as f32 * ((newam - oldam) / rest as f32) + oldam;
                    st.tmpwavel[i + (bs - rest)] *= amp;
                    if stereo {
                        st.tmpwaver[i + (bs - rest)] *= amp;
                    }
                }
            } else {
                for s in st.tmpwavel.iter_mut() {
                    *s *= newam;
                }
                if stereo {
                    for s in st.tmpwaver.iter_mut() {
                        *s *= newam;
                    }
                }
            }

            // Fade in
            if vce.firsttick {
                NoteState::fadein(st.Fadein_adjustment, synth, &mut st.tmpwavel);
                if stereo {
                    NoteState::fadein(st.Fadein_adjustment, synth, &mut st.tmpwaver);
                }
                vce.firsttick = false;
            }

            // Filter
            if let Some(f) = vce.Filter.as_mut() {
                if stereo {
                    f.filter(&mut st.tmpwavel, Some(&mut st.tmpwaver));
                } else {
                    f.filter(&mut st.tmpwavel, None);
                }
            }

            // check if the amplitude envelope is finished, if yes, the voice
            // will be fadeout
            let amp_finished = vce.AmpEnvelope.as_ref().is_some_and(|e| e.finished());
            if amp_finished {
                for i in 0..bs {
                    st.tmpwavel[i] *= 1.0 - i as f32 / synth.buffersize_f;
                }
                if stereo {
                    for i in 0..bs {
                        st.tmpwaver[i] *= 1.0 - i as f32 / synth.buffersize_f;
                    }
                }
            }
            // the voice is killed later

            // Put the ADnote samples in VoiceOut (without applying Global
            // volume, because I wish to use this voice as a modullator)
            if let Some(out) = vce.VoiceOut.as_mut() {
                if stereo {
                    for i in 0..bs {
                        out[i] = st.tmpwavel[i] + st.tmpwaver[i];
                    }
                } else {
                    // mono
                    out[..bs].copy_from_slice(&st.tmpwavel[..bs]);
                }
            }

            // Add the voice that do not bypass the filter to out
            let (dl, dr): (&mut [f32], &mut [f32]) = if !vce.filterbypass {
                (&mut outl[..bs], &mut outr[..bs])
            } else {
                // bypass the filter
                (&mut st.bypassl[..], &mut st.bypassr[..])
            };
            if stereo {
                for i in 0..bs {
                    // stereo
                    dl[i] += st.tmpwavel[i] * vce.Volume * (1.0 - vce.Panning) * 2.0;
                    dr[i] += st.tmpwaver[i] * vce.Volume * vce.Panning * 2.0;
                }
            } else {
                for i in 0..bs {
                    // mono
                    dl[i] += st.tmpwavel[i] * vce.Volume;
                }
            }

            // check if there is necessary to process the voice longer (if
            // the Amplitude envelope isn't finished)
            if amp_finished {
                vce.kill();
            }
        }

        // Processing Global parameters
        let g = &mut self.g;
        if stereo {
            g.Filter.filter(&mut outl[..bs], Some(&mut outr[..bs]));
        } else {
            // set the right channel=left channel
            g.Filter.filter(&mut outl[..bs], None);
            outr[..bs].copy_from_slice(&outl[..bs]);
            st.bypassr.copy_from_slice(&st.bypassl);
        }

        for i in 0..bs {
            outl[i] += st.bypassl[i];
            outr[i] += st.bypassr[i];
        }

        if above_amplitude_threshold(st.globaloldamplitude, st.globalnewamplitude) {
            // Amplitude Interpolation
            for i in 0..bs {
                // fast-math: grouped as (i * (1 / bs)) * (new - old) + old
                let tmpvol = (i as f32 * (1.0 / bs as f32)) * (st.globalnewamplitude - st.globaloldamplitude)
                    + st.globaloldamplitude;
                outl[i] = (outl[i] * tmpvol) * (1.0 - st.Panning);
                outr[i] = (outr[i] * tmpvol) * st.Panning;
            }
        } else {
            // fast-math: the reference peels element 0 off the vector loop
            // and groups it differently from the rest.
            let ampl = (1.0 - st.Panning) * st.globalnewamplitude;
            let ampr = st.Panning * st.globalnewamplitude;
            if bs > 0 {
                outl[0] = (st.globalnewamplitude * outl[0]) * (1.0 - st.Panning);
                outr[0] *= ampr;
            }
            for i in 1..bs {
                outl[i] *= ampl;
                outr[i] *= ampr;
            }
        }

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
            w.noteout(NoteKind::Ad, "punch", &outl[..bs]);
            w.noteout(NoteKind::Ad, "after_mix", &outl[..bs]);
        }

        // Apply legato-specific sound signal modifications
        if let Some(lp) = st.base.legato.apply(bs, outl, outr) {
            self.legatonote(pars, ctx, &lp);
        }

        if let Some(w) = &ctx.watch {
            w.noteout(NoteKind::Ad, "legato", &outl[..bs]);
        }

        // Check if the global amplitude is finished. If it does, disable
        // the note
        if self.g.AmpEnvelope.finished() {
            for i in 0..bs {
                // fade-out
                let tmp = 1.0 - i as f32 / synth.buffersize_f;
                outl[i] *= tmp;
                outr[i] *= tmp;
            }
            self.kill_note();
        }
        true
    }

    fn kill_note(&mut self) {
        for v in self.st.voices.iter_mut() {
            if v.Enabled {
                v.kill();
            }
            v.VoiceOut = None;
        }
        // The global envelopes and LFOs stay: the C++ frees them, and a
        // releasekey() after this would read freed memory there.
        self.st.NoteEnabled = false;
    }

    /// Release the key (NoteOff).
    pub fn releasekey(&mut self, pars: &ADnoteParameters, ctx: &NoteCtx) {
        for v in self.st.voices.iter_mut() {
            v.releasekey();
        }
        let g = &mut self.g;
        g.FreqEnvelope.releasekey();
        g.FilterEnvelope.releasekey();
        g.AmpEnvelope.releasekey();
        g.FreqLfo.releasekey(&pars.GlobalPar.FreqLfo, ctx.time);
        g.FilterLfo.releasekey(&pars.GlobalPar.FilterLfo, ctx.time);
        g.AmpLfo.releasekey(&pars.GlobalPar.AmpLfo, ctx.time);
    }

    /// Check if the note is finished.
    pub fn finished(&self) -> bool {
        !self.st.NoteEnabled
    }

    pub fn entomb(&mut self) {
        self.g.AmpEnvelope.force_finish();
    }

    pub fn base(&self) -> &SynthNoteBase {
        &self.st.base
    }

    pub fn base_mut(&mut self) -> &mut SynthNoteBase {
        &mut self.st.base
    }
}

#[inline]
fn synth_oscilsize(ctx: &NoteCtx) -> usize {
    ctx.synth.oscilsize
}
