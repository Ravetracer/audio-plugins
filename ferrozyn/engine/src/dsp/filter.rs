//! `Filter` (`DSP/Filter.*`): the filter interface and the factory that
//! builds a filter from its parameters.
//!
//! Zyn's abstract base class becomes an enum over the five filters; every
//! method dispatches by `match`. Construction allocates, `filterout` does not.

use crate::dsp::analog_filter::AnalogFilter;
use crate::dsp::comb_filter::CombFilter;
use crate::dsp::formant_filter::FormantFilter;
use crate::dsp::moog_filter::MoogFilter;
use crate::dsp::sv_filter::SVFilter;
use crate::globals::db2rap;
use crate::params::filter_params::FilterParams;

/// `9.96578428f`, log2(1000) as Zyn writes it.
#[allow(clippy::excessive_precision)]
pub const LOG2_1000: f32 = 9.96578428;

/// The members of Zyn's `Filter` base class.
#[derive(Clone, Debug)]
pub struct FilterBase {
    pub outgain: f32,
    pub samplerate: u32,
    pub buffersize: i32,
    pub samplerate_f: f32,
    pub halfsamplerate_f: f32,
    pub buffersize_f: f32,
    pub bufferbytes: i32,
}

impl FilterBase {
    pub fn new(srate: u32, bufsize: i32) -> Self {
        let mut b = FilterBase {
            outgain: 1.0,
            samplerate: srate,
            buffersize: bufsize,
            samplerate_f: 0.0,
            halfsamplerate_f: 0.0,
            buffersize_f: 0.0,
            bufferbytes: 0,
        };
        b.alias();
        b
    }

    pub fn alias(&mut self) {
        self.samplerate_f = self.samplerate as f32;
        self.halfsamplerate_f = self.samplerate_f * (1.0 / 2.0);
        self.buffersize_f = self.buffersize as f32;
        self.bufferbytes = self.buffersize * std::mem::size_of::<f32>() as i32;
    }
}

/// `Filter`: one of the five filter classes. The variant is the category
/// (`FilterParams::Pcategory`): 0 analog, 1 formant, 2 state variable,
/// 3 moog, 4 comb.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum Filter {
    Analog(AnalogFilter),
    Formant(FormantFilter),
    SV(SVFilter),
    Moog(MoogFilter),
    Comb(CombFilter),
}

macro_rules! dispatch {
    ($self:expr, $f:ident => $e:expr) => {
        match $self {
            Filter::Analog($f) => $e,
            Filter::Formant($f) => $e,
            Filter::SV($f) => $e,
            Filter::Moog($f) => $e,
            Filter::Comb($f) => $e,
        }
    };
}

impl Filter {
    /// `Filter::getrealfreq`: Zyn's octave scale (0 = 1 kHz) to Hz.
    pub fn getrealfreq(freqpitch: f32) -> f32 {
        crate::fastmath::pow2(freqpitch + LOG2_1000) // log2(1000)=9.95748f
    }

    /// `Filter::generate`: builds the filter `pars` describes, at 1 kHz.
    pub fn generate(pars: &FilterParams, srate: u32, bufsize: i32) -> Filter {
        assert!(srate != 0);
        assert!(bufsize != 0);

        let Ftype = pars.Ptype;
        let Fstages = pars.Pstages;

        match pars.Pcategory {
            1 => Filter::Formant(FormantFilter::new(pars, srate, bufsize)),
            2 => {
                let mut f = SVFilter::new(Ftype, 1000.0, pars.getq(), Fstages, srate, bufsize);
                f.base.outgain = db2rap(pars.getgain());
                if f.base.outgain > 1.0 {
                    f.base.outgain = f.base.outgain.sqrt();
                }
                Filter::SV(f)
            }
            3 => {
                let mut f = MoogFilter::new(Ftype, 1000.0, pars.getq(), srate, bufsize);
                f.setgain(pars.getgain());
                Filter::Moog(f)
            }
            4 => {
                let mut f = CombFilter::new(Ftype, 1000.0, pars.getq(), srate, bufsize, pars.Plpf, pars.Phpf);
                f.setgain(pars.getgain());
                Filter::Comb(f)
            }
            _ => {
                let mut f = AnalogFilter::new(Ftype, 1000.0, pars.getq(), Fstages, srate, bufsize);
                if (6..=8).contains(&Ftype) {
                    f.setgain(pars.getgain());
                } else {
                    f.base.outgain = db2rap(pars.getgain());
                }
                Filter::Analog(f)
            }
        }
    }

    /// The category this filter belongs to (ModFilter's `current_category`).
    pub fn category(&self) -> u8 {
        match self {
            Filter::Analog(_) => 0,
            Filter::Formant(_) => 1,
            Filter::SV(_) => 2,
            Filter::Moog(_) => 3,
            Filter::Comb(_) => 4,
        }
    }

    /// Filters one buffer of `buffersize` samples in place.
    pub fn filterout(&mut self, smp: &mut [f32]) {
        dispatch!(self, f => f.filterout(smp))
    }

    pub fn setfreq(&mut self, frequency: f32) {
        dispatch!(self, f => f.setfreq(frequency))
    }

    pub fn setfreq_and_q(&mut self, frequency: f32, q_: f32) {
        dispatch!(self, f => f.setfreq_and_q(frequency, q_))
    }

    pub fn setq(&mut self, q_: f32) {
        dispatch!(self, f => f.setq(q_))
    }

    pub fn setgain(&mut self, dBgain: f32) {
        dispatch!(self, f => f.setgain(dBgain))
    }

    pub fn base(&self) -> &FilterBase {
        dispatch!(self, f => &f.base)
    }

    pub fn base_mut(&mut self) -> &mut FilterBase {
        dispatch!(self, f => &mut f.base)
    }

    pub fn outgain(&self) -> f32 {
        self.base().outgain
    }

    pub fn set_outgain(&mut self, g: f32) {
        self.base_mut().outgain = g;
    }
}
