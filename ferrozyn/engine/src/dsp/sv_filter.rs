//! `SVFilter` (`DSP/SVFilter.*`): state-variable filters (low, high, band,
//! notch) with up to `MAX_FILTER_STAGES` cascaded stages.

use crate::dsp::filter::FilterBase;
use crate::dsp::value_smoothing_filter::Value_Smoothing_Filter;
use crate::globals::{db2rap, MAX_FILTER_STAGES, PI};

/// `SVFilter::response`: a biquad equivalent of the filter, for the UI's
/// response graph.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(non_camel_case_types)]
pub struct response {
    pub a: [f32; 3],
    pub b: [f32; 3],
}

impl response {
    pub fn new(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        response { a: [a0, a1, a2], b: [b0, b1, b2] }
    }
}

/// `SVFilter::fstage`
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, Default)]
struct fstage {
    low: f32,
    high: f32,
    band: f32,
    notch: f32,
}

/// `SVFilter::parameters`
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, Default)]
struct parameters {
    f: f32,
    q: f32,
    q_sqrt: f32,
}

#[derive(Clone, Debug)]
pub struct SVFilter {
    pub base: FilterBase,
    st: [fstage; MAX_FILTER_STAGES + 1],
    par: parameters,
    type_: i32,
    stages: i32,
    freq: f32,
    q: f32,
    gain: f32,
    freq_smoothing: Value_Smoothing_Filter,
    /// `STACKALLOC(float, freqbuf, buffersize)` in `filterout`.
    freqbuf: Vec<f32>,
}

impl SVFilter {
    /// `SVFilter(Ftype, Ffreq, Fq, Fstages, srate, bufsize)`; `bufsize` must
    /// be a multiple of 8.
    pub fn new(Ftype: u8, Ffreq: f32, Fq: f32, Fstages: u8, srate: u32, bufsize: i32) -> Self {
        let mut f = SVFilter {
            base: FilterBase::new(srate, bufsize),
            st: [fstage::default(); MAX_FILTER_STAGES + 1],
            par: parameters::default(),
            type_: Ftype as i32,
            stages: Fstages as i32,
            freq: Ffreq,
            q: Fq,
            gain: 1.0,
            freq_smoothing: Value_Smoothing_Filter::new(),
            freqbuf: vec![0.0; bufsize.max(0) as usize],
        };
        if f.stages >= MAX_FILTER_STAGES as i32 {
            f.stages = MAX_FILTER_STAGES as i32;
        }
        f.base.outgain = 1.0;
        f.cleanup();
        f.setfreq_and_q(Ffreq, Fq);
        f.freq_smoothing.reset(Ffreq);
        f.freq_smoothing.sample_rate(srate as u64);
        f
    }

    pub fn cleanup(&mut self) {
        for s in &mut self.st {
            *s = fstage::default();
        }
    }

    /// `computeResponse`
    pub fn computeResponse(type_: i32, freq: f32, pq: f32, stages: i32, gain: f32, fs: f32) -> response {
        // `freq / fs * 4.0`: a double literal
        let mut f = ((freq / fs) as f64 * 4.0) as f32;
        if f > 0.99999 {
            f = 0.99999;
        }
        let mut q = 1.0 - pq.sqrt().atan() * 2.0 / PI;
        q = q.powf(1.0 / (stages + 1) as f32);
        let qrt = q.sqrt();
        let mut g = gain.powf((1.0f64 / (stages + 1) as f64) as f32);
        if type_ == 0 {
            // Low
            return response::new(0.0, g * f * f * qrt, 0.0, 1.0, q * f + f * f - 2.0, 1.0 - q * f);
        }
        if type_ == 1 {
            // High
            g *= qrt;
            return response::new(g, -2.0 * g, g, 1.0, q * f + f * f - 2.0, 1.0 - q * f);
        }
        if type_ == 2 {
            // Band
            g *= f * qrt;
            return response::new(g, -g, 0.0, 1.0, q * f + f * f - 2.0, 1.0 - q * f);
        }
        // Notch
        g *= qrt;
        response::new(g, -2.0 * g + g * f * f, g, 1.0, q * f + f * f - 2.0, 1.0 - q * f)
    }

    fn computefiltercoefs(&mut self) {
        self.par.f = self.freq / self.base.samplerate_f * 4.0;
        if self.par.f > 0.99999 {
            self.par.f = 0.99999;
        }
        self.par.q = 1.0 - self.q.sqrt().atan() * 2.0 / PI;
        self.par.q = self.par.q.powf(1.0 / (self.stages + 1) as f32);
        self.par.q_sqrt = self.par.q.sqrt();
    }

    pub fn setfreq(&mut self, frequency: f32) {
        let mut frequency = frequency;
        if frequency < 0.1 {
            frequency = 0.1;
        }
        // (Zyn computes the ratio to the old frequency here and never uses it.)
        self.freq = frequency;
        self.computefiltercoefs();
    }

    pub fn setfreq_and_q(&mut self, frequency: f32, q_: f32) {
        self.q = q_;
        self.setfreq(frequency);
    }

    pub fn setq(&mut self, q_: f32) {
        self.q = q_;
        self.computefiltercoefs();
    }

    pub fn settype(&mut self, type_: i32) {
        self.type_ = type_;
        self.computefiltercoefs();
    }

    pub fn setgain(&mut self, dBgain: f32) {
        self.gain = db2rap(dBgain);
        self.computefiltercoefs();
    }

    pub fn setstages(&mut self, stages_: i32) {
        let mut stages_ = stages_;
        // Zyn quirk: MAX_FILTER_STAGES - 1 here, MAX_FILTER_STAGES in the
        // constructor.
        if stages_ >= MAX_FILTER_STAGES as i32 {
            stages_ = MAX_FILTER_STAGES as i32 - 1;
        }
        if self.stages != stages_ {
            self.stages = stages_;
            self.cleanup();
            self.computefiltercoefs();
        }
    }

    // simplifying the responses
    // xl = xl*z(-1) +      pf*xb*z(-1)
    // xh = pq1*x    - xl - pq*xb*z(-1)
    // xb = pf*xh    +         xb*z(-1)
    // xn = xh       + xl
    fn singlefilterout(type_: i32, smp: &mut [f32], x: &mut fstage, par: &parameters, buffersize: usize) {
        for s in &mut smp[..buffersize] {
            x.low += par.f * x.band;
            x.high = par.q_sqrt * *s - x.low - par.q * x.band;
            x.band += par.f * x.high;
            x.notch = x.high + x.low;
            // getfilteroutfortype: an impossible type reads the low output
            *s = match type_ {
                1 => x.high,
                2 => x.band,
                3 => x.notch,
                _ => x.low,
            };
        }
    }

    /// Filters one buffer (`buffersize` samples) in place.
    pub fn filterout(&mut self, smp: &mut [f32]) {
        let buffersize = self.base.buffersize as usize;
        if self.freq_smoothing.apply(&mut self.freqbuf, buffersize, self.freq) {
            // 8 sample chunks seems to work OK for AnalogFilter, so do that here too.
            let mut i = 0;
            while i < buffersize {
                // Zyn quirk: the smoothed value is written back into freq,
                // which is the next block's smoothing target.
                self.freq = self.freqbuf[i];
                self.computefiltercoefs();
                for j in 0..(self.stages + 1) as usize {
                    Self::singlefilterout(self.type_, &mut smp[i..], &mut self.st[j], &self.par, 8);
                }
                i += 8;
            }
            self.freq = self.freqbuf[buffersize - 1];
            self.computefiltercoefs();
        } else {
            for i in 0..(self.stages + 1) as usize {
                Self::singlefilterout(self.type_, smp, &mut self.st[i], &self.par, buffersize);
            }
        }

        let outgain = self.base.outgain;
        for s in &mut smp[..buffersize] {
            *s *= outgain;
        }
    }

    pub fn type_(&self) -> i32 {
        self.type_
    }

    pub fn stages(&self) -> i32 {
        self.stages
    }

    pub fn freq(&self) -> f32 {
        self.freq
    }

    pub fn q(&self) -> f32 {
        self.q
    }

    pub fn gain(&self) -> f32 {
        self.gain
    }
}
