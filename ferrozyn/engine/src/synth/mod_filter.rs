//! `ModFilter` (`Synth/ModFilter.*`): a note's filter with its modulators.
//!
//! The C++ keeps pointers to the envelope and LFO it was given with
//! `addMod`; here the note owns them and passes them to [`ModFilter::update`].

use crate::dsp::filter::Filter;
use crate::globals::{SmoothFloat, SynthT};
use crate::params::filter_params::FilterParams;
use crate::params::lfo_params::LFOParams;
use crate::synth::envelope::Envelope;
use crate::synth::lfo::LFO;
use crate::time::AbsTime;
use crate::util::vel_f;

#[derive(Clone, Debug)]
pub struct ModFilter {
    /// filter sharpness
    baseQ: SmoothFloat,
    /// base filter frequency
    baseFreq: SmoothFloat,
    /// frequency note was initialized to
    noteFreq: f32,
    /// shift due to note frequency
    tracking: SmoothFloat,
    /// shift due to note velocity
    sense: SmoothFloat,
    left: Filter,
    right: Option<Filter>,
}

impl ModFilter {
    pub fn new(pars: &FilterParams, synth: &SynthT, stereo: bool, notefreq: f32) -> Self {
        let left = Filter::generate(pars, synth.samplerate, synth.buffersize as i32);
        let right = if stereo {
            Some(Filter::generate(pars, synth.samplerate, synth.buffersize as i32))
        } else {
            None
        };
        ModFilter {
            noteFreq: notefreq,
            tracking: SmoothFloat::new(pars.getfreqtracking(notefreq)),
            baseQ: SmoothFloat::new(pars.getq()),
            baseFreq: SmoothFloat::new(pars.getfreq()),
            sense: SmoothFloat::default(),
            left,
            right,
        }
    }

    /// Recomputes the filter parameters. `env` and `lfo` are what the C++
    /// registered with `addMod`.
    pub fn update(
        &mut self,
        pars: &FilterParams,
        synth: &SynthT,
        time: &AbsTime,
        relfreq: f32,
        relq: f32,
        env: Option<&mut Envelope>,
        lfo: Option<(&mut LFO, &LFOParams)>,
    ) {
        if pars.last_update_timestamp == time.time() {
            Self::param_update(&mut self.left, pars, synth);
            if let Some(right) = self.right.as_mut() {
                Self::param_update(right, pars, synth);
            }
            self.baseFreq.set(pars.getfreq());
            self.baseQ.set(pars.getq());
            self.tracking.set(pars.getfreqtracking(self.noteFreq));
        }

        // Controller Free Center Frequency
        // Every read of a smooth_float moves it a 32nd of the way towards
        // its target.
        let Fc = self.baseFreq.get()
            + self.sense.get()
            + env.map_or(0.0, |e| e.envout())
            + lfo.map_or(0.0, |(l, lp)| l.lfoout(lp, time));

        let Fc_mod = Fc + relfreq + self.tracking.get();

        // Convert into Hz
        let Fc_Hz = Filter::getrealfreq(Fc_mod);

        let q = self.baseQ.get() * relq;

        self.left.setfreq_and_q(Fc_Hz, q);
        if let Some(right) = self.right.as_mut() {
            right.setfreq_and_q(Fc_Hz, q);
        }
    }

    pub fn update_note_freq(&mut self, pars: &FilterParams, noteFreq_: f32) {
        self.noteFreq = noteFreq_;
        self.tracking.set(pars.getfreqtracking(noteFreq_));
    }

    pub fn update_sense(&mut self, velocity: f32, scale: u8, func: u8) {
        let velScale = scale as f32 * (1.0 / 127.0);
        self.sense.set(velScale * 6.0 * (vel_f(velocity, func) - 1.0));
    }

    /// `filter(l, r)`: `r` is `None` where the C++ passes a null pointer.
    pub fn filter(&mut self, l: &mut [f32], r: Option<&mut [f32]>) {
        self.left.filterout(l);
        if let (Some(right), Some(r)) = (self.right.as_mut(), r) {
            right.filterout(r);
        }
    }

    fn param_update(f: &mut Filter, pars: &FilterParams, synth: &SynthT) {
        // The C++ sets baseQ and baseFreq here too; update() overwrites both
        // right after, so they are left to it.
        if f.category() != pars.Pcategory {
            *f = Filter::generate(pars, synth.samplerate, synth.buffersize as i32);
            return;
        }

        match f {
            Filter::SV(sv) => {
                sv.settype(pars.Ptype as i32);
                sv.setstages(pars.Pstages as i32);
            }
            Filter::Analog(an) => {
                an.settype(pars.Ptype as i32);
                an.setstages(pars.Pstages as i32);
                an.setgain(pars.getgain());
            }
            Filter::Moog(mg) => {
                mg.settype(pars.Ptype);
                mg.setgain(pars.getgain());
            }
            Filter::Comb(cb) => {
                cb.settype(pars.Ptype);
                cb.setgain(pars.getgain());
                cb.sethpf(pars.Phpf);
                cb.setlpf(pars.Plpf);
            }
            Filter::Formant(_) => {}
        }
    }
}
