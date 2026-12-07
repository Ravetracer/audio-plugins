//! `AnalogFilter` (`DSP/AnalogFilter.*`): the biquad filters (LPF, HPF, BPF,
//! notch, peak, shelves) after the "Cookbook formulae for audio EQ", with up
//! to `MAX_FILTER_STAGES` cascaded stages.

use crate::dsp::filter::FilterBase;
use crate::dsp::value_smoothing_filter::Value_Smoothing_Filter;
use crate::globals::{db2rap, MAX_FILTER_STAGES, PI};

const MAX_FREQ: f32 = 20000.0;

/// `1 / x` where the reference build computes it with `rcpps` and one
/// Newton-Raphson step, `(r + r) - (x * r) * r`. The `rcpps` approximation
/// is the CPU's own, so on x86-64 the same instruction is used; elsewhere
/// this is a plain division.
#[inline]
fn rcp_nr(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
        // SAFETY: SSE is part of the x86-64 baseline.
        let r = unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(x))) };
        (r + r) - (x * r) * r
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        1.0 / x
    }
}

/// `1 / sqrtf(x)` as the reference build computes it: `rsqrtss` and one
/// Newton-Raphson step, `((x * r) * r - 3) * (r * -0.5)`. Same caveat as
/// `rcp_nr`.
#[inline]
fn rsqrt_nr(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
        // SAFETY: SSE is part of the x86-64 baseline.
        let r = unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x))) };
        ((x * r) * r - 3.0) * (r * -0.5)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        1.0 / x.sqrt()
    }
}

/// `AnalogFilter::Coeff`: feed forward `c`, feed back `d` (`d[0]` unused).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Coeff {
    pub c: [f32; 3],
    pub d: [f32; 3],
}

/// `AnalogFilter::fstage`: one stage's input and output history.
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, Default)]
pub struct fstage {
    pub x1: f32,
    pub x2: f32,
    pub y1: f32,
    pub y2: f32,
}

#[derive(Clone, Debug)]
pub struct AnalogFilter {
    pub base: FilterBase,
    pub coeff: Coeff,
    pub oldCoeff: Coeff,
    history: [fstage; MAX_FILTER_STAGES + 1],
    oldHistory: [fstage; MAX_FILTER_STAGES + 1],
    /// `type`: LPF1, HPF1, LPF2, HPF2, BPF, notch, peak, low shelf, high shelf
    type_: i32,
    /// how many times the filter is applied (0 -> 1, 1 -> 2, ...)
    stages: i32,
    freq: f32,
    q: f32,
    newq: f32,
    gain: f32,
    recompute: bool,
    order: i32,
    freqbufsize: i32,
    freq_smoothing: Value_Smoothing_Filter,
    beforeFirstTick: bool,
    /// `STACKALLOC(float, freqbuf, freqbufsize)` in `filterout`, allocated
    /// once here.
    freqbuf: Vec<f32>,
}

impl AnalogFilter {
    /// `AnalogFilter(Ftype, Ffreq, Fq, Fstages, srate, bufsize)`.
    /// `bufsize` must be a multiple of 8, as in Zyn.
    pub fn new(Ftype: u8, Ffreq: f32, Fq: f32, Fstages: u8, srate: u32, bufsize: i32) -> Self {
        let mut f = AnalogFilter {
            base: FilterBase::new(srate, bufsize),
            coeff: Coeff::default(),
            oldCoeff: Coeff::default(),
            history: [fstage::default(); MAX_FILTER_STAGES + 1],
            oldHistory: [fstage::default(); MAX_FILTER_STAGES + 1],
            type_: 0,
            stages: 0,
            freq: 0.0,
            q: 0.0,
            newq: 0.0,
            gain: 1.0,
            recompute: true,
            order: 0,
            freqbufsize: bufsize / 8,
            freq_smoothing: Value_Smoothing_Filter::new(),
            beforeFirstTick: true,
            freqbuf: vec![0.0; (bufsize / 8).max(0) as usize],
        };
        f.construct(Ftype, Ffreq, Fq, Fstages);
        f
    }

    /// Re-runs the constructor on an existing filter, keeping its sample
    /// rate, buffer size and allocation. Stands in for Zyn's
    /// `memory.alloc<AnalogFilter>(...)` where a fresh filter replaces a
    /// deallocated one on the audio thread (CombFilter's lpf/hpf).
    pub fn reconstruct(&mut self, Ftype: u8, Ffreq: f32, Fq: f32, Fstages: u8) {
        let base = FilterBase::new(self.base.samplerate, self.base.buffersize);
        self.base = base;
        self.history = [fstage::default(); MAX_FILTER_STAGES + 1];
        self.oldHistory = [fstage::default(); MAX_FILTER_STAGES + 1];
        self.gain = 1.0;
        self.recompute = true;
        self.order = 0;
        self.freqbufsize = self.base.buffersize / 8;
        self.freq_smoothing = Value_Smoothing_Filter::new();
        self.construct(Ftype, Ffreq, Fq, Fstages);
    }

    fn construct(&mut self, Ftype: u8, Ffreq: f32, Fq: f32, Fstages: u8) {
        // Zyn quirk: beforeFirstTick is not in the init list, and the
        // setfreq() below reads it before the constructor sets it, so its
        // value is whatever the memory held. The port takes it as true, which
        // is what the reference shows in nearly every case: the smoother
        // starts at the initial frequency instead of gliding up from 0 Hz.
        // (Reverb's Basement preset in tests/effects_a.rs is a case where
        // the reference reads 0.) This matters for a filter whose first
        // setfreq() never comes, e.g. a formant filter whose input has not
        // moved since construction.
        self.beforeFirstTick = true;
        self.type_ = Ftype as i32;
        self.stages = Fstages as i32;
        self.freq = Ffreq;
        self.q = Fq;
        self.newq = Fq;
        self.coeff = Coeff::default();
        self.oldCoeff = Coeff::default();
        if self.stages >= MAX_FILTER_STAGES as i32 {
            self.stages = MAX_FILTER_STAGES as i32;
        }
        self.cleanup();
        self.setfreq_and_q(Ffreq, Fq);
        self.coeff.d[0] = 0.0; // this is not used
        self.base.outgain = 1.0;
        // Zyn quirk: samplerate_f/8 goes through an unsigned long and is
        // truncated (44100/8 -> 5512).
        self.freq_smoothing.sample_rate((self.base.samplerate_f * (1.0 / 8.0)) as u64);
        self.freq_smoothing.thresh(2.0); // 2Hz
        self.beforeFirstTick = true;
    }

    pub fn cleanup(&mut self) {
        for i in 0..MAX_FILTER_STAGES + 1 {
            self.history[i] = fstage::default();
            self.oldHistory[i] = self.history[i];
        }
    }

    /// `computeCoeff`: the coefficients for one stage and the filter order.
    /// An unknown `type` leaves `order` alone and returns zeros (Zyn asserts
    /// and returns uninitialised coefficients).
    // `* -1.0f` kept as Zyn writes it (multiplying by -1 is exact).
    #[allow(clippy::neg_multiply)]
    pub fn computeCoeff(
        type_: i32,
        cutoff: f32,
        q: f32,
        stages: i32,
        gain: f32,
        fs: f32,
        order: &mut i32,
    ) -> Coeff {
        let mut coeff = Coeff::default();
        let mut zerocoefs = false; // this is used if the freq is too high

        let samplerate_f = fs;
        let halfsamplerate_f = fs * (1.0 / 2.0);

        // do not allow frequencies bigger than samplerate/2
        let mut freq = cutoff;
        if freq > (halfsamplerate_f - 500.0) {
            freq = halfsamplerate_f - 500.0;
            zerocoefs = true;
        }

        if freq < 0.1 {
            freq = 0.1;
        }

        // do not allow bogus Q
        let mut q = q;
        if q < 0.0 {
            q = 0.0;
        }

        let (tmpq, tmpgain);
        if stages == 0 {
            tmpq = q;
            tmpgain = gain;
        } else {
            tmpq = if q > 1.0 { q.powf(1.0 / (stages + 1) as f32) } else { q };
            tmpgain = gain.powf(1.0 / (stages + 1) as f32);
        }

        let c = &mut coeff.c;
        let d = &mut coeff.d;

        // General Constants
        let omega = 2.0 * PI * freq / samplerate_f;
        let sn = omega.sin();
        let cs = omega.cos();
        let (alpha, beta, tmp, tgp1, tgm1);

        match type_ {
            0 => {
                // LPF 1 pole
                let tmp = if !zerocoefs { (-2.0 * PI * freq / samplerate_f).exp() } else { 0.0 };
                c[0] = 1.0 - tmp;
                c[1] = 0.0;
                c[2] = 0.0;
                d[1] = tmp;
                d[2] = 0.0;
                *order = 1;
            }
            1 => {
                // HPF 1 pole
                let tmp = if !zerocoefs { (-2.0 * PI * freq / samplerate_f).exp() } else { 0.0 };
                c[0] = (1.0 + tmp) * (1.0 / 2.0);
                c[1] = -(1.0 + tmp) * (1.0 / 2.0);
                c[2] = 0.0;
                d[1] = tmp;
                d[2] = 0.0;
                *order = 1;
            }
            2 => {
                // LPF 2 poles
                if !zerocoefs {
                    // fast-math: `sn / (2 * tmpq)` is `(sn * 0.5) / tmpq`; the
                    // feed forward terms share one exact reciprocal of tmp,
                    // the feedback terms use `rcpps` + Newton-Raphson.
                    alpha = (sn * 0.5) / tmpq;
                    tmp = alpha + 1.0;
                    let inv = 1.0 / tmp;
                    let rn = rcp_nr(tmp);
                    c[1] = (1.0 - cs) * inv;
                    c[0] = c[1] * 0.5;
                    c[2] = c[0];
                    d[1] = (cs + cs) * rn;
                    d[2] = (alpha - 1.0) * rn;
                } else {
                    c[0] = 1.0;
                    c[1] = 0.0;
                    c[2] = 0.0;
                    d[1] = 0.0;
                    d[2] = 0.0;
                }
                *order = 2;
            }
            3 => {
                // HPF 2 poles
                if !zerocoefs {
                    // fast-math: every division by tmp is a product with
                    // `rcpps` + Newton-Raphson; c[2] is c[0].
                    alpha = (sn * 0.5) / tmpq;
                    tmp = alpha + 1.0;
                    let rn = rcp_nr(tmp);
                    c[0] = ((cs + 1.0) * 0.5) * rn;
                    c[1] = -(cs + 1.0) * rn;
                    c[2] = c[0];
                    // 1e-6 is for stability with a low cutoff freq and
                    // float32 calculations; a double literal, so the
                    // subtraction is done in double.
                    d[1] = (((cs + cs) * rn) as f64 - 1e-6) as f32;
                    d[2] = (((alpha - 1.0) * rn) as f64 - 1e-6) as f32;
                } else {
                    *c = [0.0; 3];
                    d[1] = 0.0;
                    d[2] = 0.0;
                }
                *order = 2;
            }
            4 => {
                // BPF 2 poles
                if !zerocoefs {
                    // fast-math: c uses the exact reciprocal of tmp, d the
                    // `rcpps` + Newton-Raphson one; c[2] is -c[0].
                    alpha = (sn * 0.5) / tmpq;
                    tmp = alpha + 1.0;
                    let inv = 1.0 / tmp;
                    let rn = rcp_nr(tmp);
                    c[0] = (inv * alpha) * (tmpq + 1.0).sqrt();
                    c[1] = 0.0;
                    c[2] = -c[0];
                    d[1] = (cs + cs) * rn;
                    d[2] = (alpha - 1.0) * rn;
                } else {
                    *c = [0.0; 3];
                    d[1] = 0.0;
                    d[2] = 0.0;
                }
                *order = 2;
            }
            5 => {
                // NOTCH 2 poles
                if !zerocoefs {
                    // fast-math: `sn / (2 * sqrtf(tmpq))` is
                    // `(sn * 0.5) * rsqrt(tmpq)` (`rsqrtss` + Newton-Raphson);
                    // c and d[1] use `rcpps` + Newton-Raphson, d[2] the exact
                    // reciprocal; c[2] is c[0] and d[1] is -c[1].
                    alpha = (sn * 0.5) * rsqrt_nr(tmpq);
                    tmp = alpha + 1.0;
                    let inv = 1.0 / tmp;
                    let rn = rcp_nr(tmp);
                    c[0] = rn;
                    c[1] = (cs * -2.0) * rn;
                    c[2] = c[0];
                    d[1] = -c[1];
                    d[2] = (alpha - 1.0) * inv;
                } else {
                    c[0] = 1.0;
                    c[1] = 0.0;
                    c[2] = 0.0;
                    d[1] = 0.0;
                    d[2] = 0.0;
                }
                *order = 2;
            }
            6 => {
                // PEAK (2 poles)
                if !zerocoefs {
                    // fast-math: `tmpq *= 3; sn / (2 * tmpq)` is
                    // `(sn * (1/6)) / tmpq`; c[0], c[1] use `rcpps` +
                    // Newton-Raphson, c[2] and d[2] the exact reciprocal of
                    // tmp; d[1] is -c[1].
                    alpha = (sn * (1.0 / 6.0)) / tmpq;
                    let a_over_g = alpha / tmpgain;
                    let a_times_g = alpha * tmpgain;
                    tmp = a_over_g + 1.0;
                    let inv = 1.0 / tmp;
                    let rn = rcp_nr(tmp);
                    c[0] = (a_times_g + 1.0) * rn;
                    c[1] = (cs * -2.0) * rn;
                    c[2] = (1.0 - a_times_g) * inv;
                    d[1] = -c[1];
                    d[2] = (a_over_g - 1.0) * inv;
                } else {
                    c[0] = 1.0;
                    c[1] = 0.0;
                    c[2] = 0.0;
                    d[1] = 0.0;
                    d[2] = 0.0;
                }
                *order = 2;
            }
            7 => {
                // Low Shelf - 2 poles
                if !zerocoefs {
                    // fast-math: `sqrtf(gain) / sqrtf(tmpq)` is
                    // `sqrtf(gain) * rsqrt(tmpq)` (`rsqrtss` +
                    // Newton-Raphson); c[0], c[1] and d use `rcpps` +
                    // Newton-Raphson, c[2] the exact reciprocal of tmp, and
                    // the gain factor is applied last.
                    beta = tmpgain.sqrt() * rsqrt_nr(tmpq);
                    tgp1 = tmpgain + 1.0;
                    tgm1 = tmpgain - 1.0;
                    let bs = sn * beta;
                    let tgm1_cs = cs * tgm1;
                    let tgp1_cs = tgp1 * cs;
                    tmp = (tgm1_cs + tgp1) + bs;
                    let inv = 1.0 / tmp;
                    let rn = rcp_nr(tmp);

                    c[0] = ((bs + (tgp1 - tgm1_cs)) * tmpgain) * rn;
                    c[1] = ((tgm1 - tgp1_cs) * (tmpgain + tmpgain)) * rn;
                    c[2] = (((tgp1 - tgm1_cs) - bs) * inv) * tmpgain;
                    d[1] = ((tgp1_cs + tgm1) * 2.0) * rn;
                    d[2] = (bs - (tgm1_cs + tgp1)) * rn;
                } else {
                    c[0] = tmpgain;
                    c[1] = 0.0;
                    c[2] = 0.0;
                    d[1] = 0.0;
                    d[2] = 0.0;
                }
                *order = 2;
            }
            8 => {
                // High Shelf - 2 poles
                if !zerocoefs {
                    // fast-math: as the low shelf; `1 - gain` stands for
                    // `-tgm1` in d[1].
                    beta = tmpgain.sqrt() * rsqrt_nr(tmpq);
                    tgp1 = tmpgain + 1.0;
                    tgm1 = tmpgain - 1.0;
                    let bs = sn * beta;
                    let tgm1_cs = cs * tgm1;
                    let tgp1_cs = cs * tgp1;
                    tmp = (tgp1 - tgm1_cs) + bs;
                    let inv = 1.0 / tmp;
                    let rn = rcp_nr(tmp);

                    c[0] = ((bs + (tgm1_cs + tgp1)) * tmpgain) * rn;
                    c[1] = ((tgm1 + tgp1_cs) * (tmpgain * -2.0)) * rn;
                    c[2] = (((tgm1_cs + tgp1) - bs) * inv) * tmpgain;
                    d[1] = (((1.0 - tmpgain) + tgp1_cs) * 2.0) * rn;
                    d[2] = ((tgm1_cs - tgp1) + bs) * rn;
                } else {
                    c[0] = 1.0;
                    c[1] = 0.0;
                    c[2] = 0.0;
                    d[1] = 0.0;
                    d[2] = 0.0;
                }
                *order = 2;
            }
            _ => {
                // wrong type: Zyn asserts
                debug_assert!(false, "wrong type for a filter");
            }
        }
        coeff
    }

    fn computefiltercoefs(&mut self, freq: f32, q: f32) {
        self.coeff = Self::computeCoeff(
            self.type_,
            freq,
            q,
            self.stages,
            self.gain,
            self.base.samplerate_f,
            &mut self.order,
        );
    }

    #[allow(clippy::manual_clamp)]
    pub fn setfreq(&mut self, frequency: f32) {
        let mut frequency = frequency;
        if frequency < 0.1 {
            frequency = 0.1;
        } else if frequency > MAX_FREQ {
            frequency = MAX_FREQ;
        }

        // (Zyn computes the ratio to the old frequency here and never uses it.)

        frequency = frequency.ceil(); // fractional Hz changes are not likely to be audible

        if (frequency - self.freq).abs() >= 1.0 {
            // only perform computation if absolutely necessary
            self.freq = frequency;
            self.recompute = true;
        }

        if self.recompute {
            self.q = self.newq;
        }

        if self.beforeFirstTick {
            self.freq_smoothing.reset(self.freq);
            self.beforeFirstTick = false;
        }
    }

    pub fn setfreq_and_q(&mut self, frequency: f32, q_: f32) {
        self.newq = q_;
        // Only recompute based on Q change if change is more than 10% from
        // current value (or the old or new Q is 0). The comparisons are in
        // double: 0.0 and 1.1 are double literals.
        let q = self.q;
        let ratio = if q > q_ { q / q_ } else { q_ / q };
        if q as f64 == 0.0 || q_ as f64 == 0.0 || (ratio as f64) > 1.1 {
            self.recompute = true;
        }
        self.setfreq(frequency);
    }

    pub fn setq(&mut self, q_: f32) {
        self.newq = q_;
        self.q = q_;
        self.computefiltercoefs(self.freq, self.q);
    }

    pub fn settype(&mut self, type_: i32) {
        self.type_ = type_;
        self.computefiltercoefs(self.freq, self.q);
    }

    pub fn setgain(&mut self, dBgain: f32) {
        self.gain = db2rap(dBgain);
        self.computefiltercoefs(self.freq, self.q);
    }

    pub fn setstages(&mut self, stages_: i32) {
        let mut stages_ = stages_;
        // Zyn quirk: the constructor clamps to MAX_FILTER_STAGES, this to
        // MAX_FILTER_STAGES - 1.
        if stages_ >= MAX_FILTER_STAGES as i32 {
            stages_ = MAX_FILTER_STAGES as i32 - 1;
        }
        if stages_ != self.stages {
            self.stages = stages_;
            self.cleanup();
            self.computefiltercoefs(self.freq, self.q);
        }
    }

    /// `filterSample`: one sample through the first stage, first order only
    /// (used by CombFilter's feedback filters).
    pub fn filterSample(&mut self, smp: &mut f32) {
        if self.recompute {
            self.computefiltercoefs(self.freq, self.q);
            self.recompute = false;
        }
        let hist = &mut self.history[0];
        let y0 = *smp * self.coeff.c[0] + hist.x1 * self.coeff.c[1] + hist.y1 * self.coeff.d[1];
        hist.y1 = y0;
        hist.x1 = *smp;
        *smp = y0;
    }

    fn singlefilterout(&mut self, smp: &mut [f32], stage: usize, f: f32, bufsize: usize) {
        if self.recompute {
            self.computefiltercoefs(f, self.q);
            self.recompute = false;
        }

        let coeff = self.coeff;
        let hist = &mut self.history[stage];
        if self.order == 1 {
            // First order filter
            // fast-math: the reference adds the history terms first.
            for s in &mut smp[..bufsize] {
                let y0 = (hist.x1 * coeff.c[1] + hist.y1 * coeff.d[1]) + *s * coeff.c[0];
                hist.y1 = y0;
                hist.x1 = *s;
                *s = y0;
            }
        } else if self.order == 2 {
            // Second order filter: Zyn's AnalogBiquadFilterA/B, eight samples
            // per round, work = [x1, x2, y1, y2].
            // fast-math: GCC reassociates the five-term sums and carries
            // partial sums from one sample into the next, so the grouping
            // depends on the position in the round of eight: the first
            // sample sums the four history terms before the input, the
            // other A steps (even) and every B step (odd) start from the two
            // newest inputs and the older partial sum and add the newest
            // output's term last.
            let (c0, c1, c2) = (coeff.c[0], coeff.c[1], coeff.c[2]);
            let (d1, d2) = (coeff.d[1], coeff.d[2]);
            let mut w = [hist.x1, hist.x2, hist.y1, hist.y2];
            for chunk in smp[..bufsize].as_chunks_mut::<8>().0 {
                for (k, s) in chunk.iter_mut().enumerate() {
                    let x = *s;
                    if k % 2 == 0 {
                        // AnalogBiquadFilterA
                        let y = if k == 0 {
                            ((w[1] * c2 + w[3] * d2) + (w[0] * c1 + w[2] * d1)) + x * c0
                        } else {
                            ((x * c0 + w[0] * c1) + (w[1] * c2 + w[3] * d2)) + w[2] * d1
                        };
                        w[3] = y;
                        w[1] = x;
                        *s = y;
                    } else {
                        // AnalogBiquadFilterB
                        let y = ((w[0] * c2 + w[2] * d2) + (x * c0 + w[1] * c1)) + w[3] * d1;
                        w[2] = y;
                        w[0] = x;
                        *s = y;
                    }
                }
            }
            hist.x1 = w[0];
            hist.x2 = w[1];
            hist.y1 = w[2];
            hist.y2 = w[3];
        }
    }

    /// Filters one buffer (`buffersize` samples) in place.
    pub fn filterout(&mut self, smp: &mut [f32]) {
        let freqbufsize = self.freqbufsize as usize;
        let buffersize = self.base.buffersize as usize;
        if self.freq_smoothing.apply(&mut self.freqbuf, freqbufsize, self.freq) {
            // in transition, need to do fine grained interpolation
            for i in 0..(self.stages + 1) as usize {
                for j in 0..freqbufsize {
                    self.recompute = true;
                    let f = self.freqbuf[j];
                    self.singlefilterout(&mut smp[j * 8..], i, f, 8);
                }
            }
        } else {
            // stable state, just use one coeff
            for i in 0..(self.stages + 1) as usize {
                let f = self.freq;
                self.singlefilterout(smp, i, f, buffersize);
            }
        }

        let outgain = self.base.outgain;
        for s in &mut smp[..buffersize] {
            *s *= outgain;
        }
    }

    /// `H(freq)`: the magnitude response at `freq`.
    pub fn H(&self, freq: f32) -> f32 {
        let fr = freq / self.base.samplerate_f * PI * 2.0;
        let (c, d) = (&self.coeff.c, &self.coeff.d);
        let (sn1, cs1) = (fr.sin(), fr.cos());
        let (sn2, cs2) = ((2.0 * fr).sin(), (2.0 * fr).cos());
        // fast-math: the unrolled sums are reassociated, the two history
        // terms first: x = (c1 cos + c2 cos2) + c0, 1 - (d1 cos + d2 cos2).
        // The sign of y does not matter, it is squared.
        let x = (cs1 * c[1] + cs2 * c[2]) + c[0];
        let y = sn1 * c[1] + sn2 * c[2];
        let h = x * x + y * y;
        let x = 1.0 - (cs1 * d[1] + cs2 * d[2]);
        let y = sn1 * d[1] + sn2 * d[2];
        let h = h / (x * x + y * y);
        h.powf((self.stages as f32 + 1.0) * 0.5)
    }

    pub fn outgain(&self) -> f32 {
        self.base.outgain
    }

    pub fn set_outgain(&mut self, g: f32) {
        self.base.outgain = g;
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

    pub fn order(&self) -> i32 {
        self.order
    }
}
