//! `FormantFilter` (`DSP/FormantFilter.*`): a bank of bandpass filters
//! morphing through a sequence of vowels as the input frequency moves.

use crate::dsp::analog_filter::AnalogFilter;
use crate::dsp::filter::{FilterBase, LOG2_1000};
use crate::dsp::value_smoothing_filter::Value_Smoothing_Filter;
use crate::globals::{db2rap, FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS};
use crate::params::filter_params::FilterParams;

/// frequency, amplitude, Q of one formant
#[derive(Clone, Copy, Debug, Default)]
struct FormantPar {
    freq: f32,
    amp: f32,
    q: f32,
}

pub use crate::globals::f2i as f2i_asm;

#[inline]
fn log_2(x: f32) -> f32 {
    x.ln() / 2.0f32.ln()
}

#[derive(Clone, Debug)]
pub struct FormantFilter {
    pub base: FilterBase,
    formant: Vec<AnalogFilter>,
    formantpar: [[FormantPar; FF_MAX_FORMANTS]; FF_MAX_VOWELS],
    currentformants: [FormantPar; FF_MAX_FORMANTS],
    /// `sequence[k].nvowel`
    sequence: [u8; FF_MAX_SEQUENCE],
    sequencesize: i32,
    numformants: i32,
    firsttime: bool,
    oldinput: f32,
    slowinput: f32,
    Qfactor: f32,
    formantslowness: f32,
    oldQfactor: f32,
    vowelclearness: f32,
    sequencestretch: f32,
    formant_amp_smoothing: [Value_Smoothing_Filter; FF_MAX_FORMANTS],
    // The STACKALLOC buffers of filterout, allocated once.
    inbuffer: Vec<f32>,
    formantbuf: Vec<f32>,
    tmpbuf: Vec<f32>,
}

impl FormantFilter {
    /// `FormantFilter(pars, alloc, srate, bufsize)`
    #[allow(clippy::needless_range_loop)]
    pub fn new(pars: &FilterParams, srate: u32, bufsize: i32) -> Self {
        // Zyn indexes fixed arrays with Pnumformants and Psequencesize, which
        // an XML file can set past their size; clamp instead of overrunning.
        let numformants = (pars.Pnumformants as usize).min(FF_MAX_FORMANTS) as i32;
        let formant = (0..numformants)
            .map(|_| AnalogFilter::new(4 /*BPF*/, 1000.0, 10.0, pars.Pstages, srate, bufsize))
            .collect();
        let n = bufsize.max(0) as usize;
        let mut f = FormantFilter {
            base: FilterBase::new(srate, bufsize),
            formant,
            formantpar: [[FormantPar::default(); FF_MAX_FORMANTS]; FF_MAX_VOWELS],
            currentformants: [FormantPar::default(); FF_MAX_FORMANTS],
            sequence: [0; FF_MAX_SEQUENCE],
            sequencesize: 0,
            numformants,
            firsttime: true,
            oldinput: 0.0,
            slowinput: 0.0,
            Qfactor: 0.0,
            formantslowness: 0.0,
            oldQfactor: 0.0,
            vowelclearness: 0.0,
            sequencestretch: 0.0,
            formant_amp_smoothing: std::array::from_fn(|_| Value_Smoothing_Filter::new()),
            inbuffer: vec![0.0; n],
            formantbuf: vec![0.0; n],
            tmpbuf: vec![0.0; n],
        };
        f.cleanup();

        for j in 0..FF_MAX_VOWELS {
            for i in 0..numformants as usize {
                let p = &pars.Pvowels[j].formants[i];
                f.formantpar[j][i].freq = pars.getformantfreq(p.freq);
                f.formantpar[j][i].amp = pars.getformantamp(p.amp);
                f.formantpar[j][i].q = pars.getformantq(p.q);
            }
        }

        for s in &mut f.formant_amp_smoothing {
            s.sample_rate(srate as u64);
            s.reset(1.0);
        }

        for i in 0..numformants as usize {
            f.currentformants[i].freq = 1000.0;
            f.currentformants[i].amp = 1.0;
            f.currentformants[i].q = 2.0;
        }

        f.formantslowness = crate::fastmath::powi(1.0 - (pars.Pformantslowness as f32 * (1.0 / 128.0)), 3);

        f.sequencesize = (pars.Psequencesize as usize).min(FF_MAX_SEQUENCE) as i32;
        if f.sequencesize == 0 {
            f.sequencesize = 1;
        }
        for k in 0..f.sequencesize as usize {
            f.sequence[k] = pars.Psequence[k].nvowel;
        }

        f.vowelclearness = crate::fastmath::powc(2.3025851_f32, (pars.Pvowelclearness as f32 - 32.0) * (1.0 / 48.0));

        f.sequencestretch = crate::fastmath::powc(-2.3025851_f32, (pars.Psequencestretch as f32 - 32.0) * (1.0 / 48.0));
        if pars.Psequencereversed {
            f.sequencestretch *= -1.0;
        }

        f.base.outgain = db2rap(pars.getgain());

        f.oldinput = -1.0;
        f.Qfactor = pars.getq();
        f.oldQfactor = f.Qfactor;
        f.firsttime = true;
        f
    }

    pub fn cleanup(&mut self) {
        for f in &mut self.formant {
            f.cleanup();
        }
    }

    fn setpos(&mut self, frequency: f32) {
        // Convert from real freq [Hz]
        let input = log_2(frequency) - LOG2_1000; // log2(1000)=9.95748f.

        if self.firsttime {
            self.slowinput = input;
        } else {
            self.slowinput = self.slowinput * (1.0 - self.formantslowness) + input * self.formantslowness;
        }

        if (self.oldinput - input).abs() < 0.001
            && (self.slowinput - input).abs() < 0.001
            && (self.Qfactor - self.oldQfactor).abs() < 0.001
        {
            // oldinput=input; setting this will cause problems at very slow changes
            self.firsttime = false;
            return;
        } else {
            self.oldinput = input;
        }

        let mut pos = input * self.sequencestretch;
        pos -= pos.floor();

        let sequencesize = self.sequencesize;
        let p2 = f2i_asm(pos * sequencesize as f32);
        let mut p1 = p2 - 1;
        if p1 < 0 {
            p1 += sequencesize;
        }

        pos *= sequencesize as f32;
        pos -= pos.floor();
        pos = (((pos * 2.0 - 1.0) * self.vowelclearness).atan() / self.vowelclearness.atan() + 1.0) * 0.5;

        let p1 = self.sequence[p1 as usize] as usize;
        let p2 = self.sequence[p2 as usize] as usize;

        let n = self.numformants as usize;
        let fp1 = &self.formantpar[p1];
        let fp2 = &self.formantpar[p2];
        if self.firsttime {
            for i in 0..n {
                let cur = &mut self.currentformants[i];
                cur.freq = fp1[i].freq * (1.0 - pos) + fp2[i].freq * pos;
                cur.amp = fp1[i].amp * (1.0 - pos) + fp2[i].amp * pos;
                cur.q = fp1[i].q * (1.0 - pos) + fp2[i].q * pos;
                self.formant[i].setfreq_and_q(cur.freq, cur.q * self.Qfactor);
            }
            self.firsttime = false;
        } else {
            let s = self.formantslowness;
            for i in 0..n {
                let cur = &mut self.currentformants[i];
                cur.freq = cur.freq * (1.0 - s) + (fp1[i].freq * (1.0 - pos) + fp2[i].freq * pos) * s;
                cur.amp = cur.amp * (1.0 - s) + (fp1[i].amp * (1.0 - pos) + fp2[i].amp * pos) * s;
                cur.q = cur.q * (1.0 - s) + (fp1[i].q * (1.0 - pos) + fp2[i].q * pos) * s;
                self.formant[i].setfreq_and_q(cur.freq, cur.q * self.Qfactor);
            }
        }

        self.oldQfactor = self.Qfactor;
    }

    pub fn setfreq(&mut self, frequency: f32) {
        self.setpos(frequency);
    }

    pub fn setq(&mut self, q_: f32) {
        self.Qfactor = q_;
        for i in 0..self.numformants as usize {
            self.formant[i].setq(self.Qfactor * self.currentformants[i].q);
        }
    }

    /// Does nothing: the gain is taken from the parameters at construction.
    pub fn setgain(&mut self, _dBgain: f32) {}

    pub fn setfreq_and_q(&mut self, frequency: f32, q_: f32) {
        self.Qfactor = q_;
        self.setpos(frequency);
    }

    /// Filters one buffer (`buffersize` samples) in place.
    pub fn filterout(&mut self, smp: &mut [f32]) {
        let n = self.base.buffersize as usize;
        self.inbuffer[..n].copy_from_slice(&smp[..n]);
        smp[..n].fill(0.0);

        let outgain = self.base.outgain;
        for j in 0..self.numformants as usize {
            for i in 0..n {
                self.tmpbuf[i] = self.inbuffer[i] * outgain;
            }

            self.formant[j].filterout(&mut self.tmpbuf);

            let amp = self.currentformants[j].amp;
            if self.formant_amp_smoothing[j].apply(&mut self.formantbuf, n, amp) {
                for i in 0..n {
                    smp[i] += self.tmpbuf[i] * self.formantbuf[i];
                }
            } else {
                for i in 0..n {
                    smp[i] += self.tmpbuf[i] * amp;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::excessive_precision)]
    fn f2i_asm_matches_fistpl() {
        // 0.49999999f rounds to 0.5f, so fistpl(f - 0.5) round-half-even.
        assert_eq!(0.49999999f32, 0.5f32);
        assert_eq!(f2i_asm(0.0), 0);
        assert_eq!(f2i_asm(0.3), 0);
        assert_eq!(f2i_asm(0.99), 0);
        assert_eq!(f2i_asm(1.0), 0); // floor would say 1
        assert_eq!(f2i_asm(1.5), 1);
        assert_eq!(f2i_asm(2.0), 2);
        assert_eq!(f2i_asm(2.7), 2);
        assert_eq!(f2i_asm(3.0), 2); // floor would say 3
        assert_eq!(f2i_asm(7.999), 7);
    }
}
