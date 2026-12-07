//! `Unison` (`DSP/Unison.h`, `DSP/Unison.cpp`): a multi-voice chorus built
//! from one delay line read at several slowly moving positions. In Zyn 3.0.7
//! only the "Bandwidth" type of the Reverb uses it.
//!
//! The arithmetic follows what the `-O3 -ffast-math` reference computes, which
//! differs from the source in a few places; each one is marked.

use crate::util::{prng, INT32_MAX_FLOAT};

/// `UNISON_FREQ_SPAN`: how much the unison frequencies vary (always >= 1.0).
pub const UNISON_FREQ_SPAN: f32 = 2.0;

/// `SYNTH_T::numRandom()`, which is `RND`.
#[inline]
fn num_random() -> f32 {
    crate::util::rnd()
}

#[derive(Clone, Copy, Debug)]
struct UnisonVoice {
    /// base LFO
    step: f32,
    position: f32,
    /// the position regarding samples
    realpos1: f32,
    realpos2: f32,
    relative_amplitude: f32,
}

impl UnisonVoice {
    /// The constructor draws one random number.
    fn new() -> Self {
        // `RND * 1.8f - 0.9f`; the reference folds the two constants of the
        // product into one.
        let position = prng() as f32 * ((1.0 / INT32_MAX_FLOAT) * 1.8) - 0.9;
        UnisonVoice { step: 0.0, position, realpos1: 0.0, realpos2: 0.0, relative_amplitude: 1.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Unison {
    unison_size: i32,
    base_freq: f32,
    uv: Vec<UnisonVoice>,
    update_period_samples: i32,
    update_period_sample_k: i32,
    max_delay: i32,
    delay_k: i32,
    first_time: bool,
    delay_buffer: Vec<f32>,
    unison_amplitude_samples: f32,
    unison_bandwidth_cents: f32,
    samplerate_f: f32,
}

/// `fistp` of a float under round-to-nearest-even, as the x87 `F2I` does.
#[inline]
fn fistp(f: f32) -> i32 {
    let r = f.round_ties_even();
    if r.is_nan() || r >= 2_147_483_648.0 || r < -2_147_483_648.0 { i32::MIN } else { r as i32 }
}

/// `1.0f / sqrtf(x)`: under `-ffast-math` GCC emits `rsqrtss` and one
/// Newton-Raphson step. `rsqrtss` is an approximation whose exact bits are
/// defined by the CPU, so the reference result is only reproduced on x86.
#[inline]
fn fast_rsqrt(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
        // SAFETY: SSE is part of the x86_64 baseline.
        let r = unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x))) };
        ((x * r) * r - 3.0) * (r * -0.5)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        1.0 / x.sqrt()
    }
}

impl Unison {
    /// `Unison(alloc, update_period_samples, max_delay_sec, srate_f)`.
    /// Draws three random numbers (`setSize(1)`).
    pub fn new(update_period_samples_: i32, max_delay_sec_: f32, srate_f: f32) -> Self {
        let mut max_delay = (srate_f * max_delay_sec_) as i32 + 1;
        if max_delay < 10 {
            max_delay = 10;
        }
        let mut u = Unison {
            unison_size: 0,
            base_freq: 1.0,
            uv: Vec::new(),
            update_period_samples: update_period_samples_,
            update_period_sample_k: 0,
            max_delay,
            delay_k: 0,
            first_time: false,
            delay_buffer: vec![0.0; max_delay as usize],
            unison_amplitude_samples: 0.0,
            unison_bandwidth_cents: 10.0,
            samplerate_f: srate_f,
        };
        u.set_size(1);
        u
    }

    /// `setSize`: one random number per voice, then `updateParameters`.
    pub fn set_size(&mut self, new_size: i32) {
        let new_size = new_size.max(1);
        self.unison_size = new_size;
        self.uv = (0..new_size).map(|_| UnisonVoice::new()).collect();
        self.first_time = true;
        self.update_parameters();
    }

    /// `setBaseFrequency`
    pub fn set_base_frequency(&mut self, freq: f32) {
        self.base_freq = freq;
        self.update_parameters();
    }

    /// `setBandwidth`
    pub fn set_bandwidth(&mut self, bandwidth: f32) {
        // minss/maxss, as the reference clamps
        let bandwidth = if bandwidth < 1200.0 { bandwidth } else { 1200.0 };
        let bandwidth = if bandwidth > 0.0 { bandwidth } else { 0.0 };
        // If the bandwidth is too small, the audio may cancel itself out
        // (due to the sign change of the outputs).
        self.unison_bandwidth_cents = bandwidth;
        self.update_parameters();
    }

    /// `updateParameters`: two random numbers per voice.
    fn update_parameters(&mut self) {
        if self.uv.is_empty() {
            return;
        }
        let increments_per_second = self.samplerate_f / self.update_period_samples as f32;
        for i in 0..self.unison_size as usize {
            // powf(UNISON_FREQ_SPAN, r * 2 - 1) is exp2f(r + r - 1)
            let r = num_random();
            let base = (r + r - 1.0).exp2();
            self.uv[i].relative_amplitude = base;
            let period = base / self.base_freq;
            let mut m = 4.0 / (period * increments_per_second);
            if num_random() < 0.5 {
                m = -m;
            }
            self.uv[i].step = m;
        }

        let max_speed = ((1.0 / 1200.0) * self.unison_bandwidth_cents).exp2();
        self.unison_amplitude_samples =
            (max_speed - 1.0) * (self.samplerate_f * 0.125) / self.base_freq;

        // If functions exceed this limit, they should have requested a bigger
        // delay and thus are buggy.
        if self.unison_amplitude_samples >= (self.max_delay - 1) as f32 {
            self.unison_amplitude_samples = (self.max_delay - 2) as f32;
        }

        self.update_unison_data();
    }

    /// `process(bufsize, inbuf, outbuf)`; with `outbuf == None` the result
    /// replaces `inbuf`.
    pub fn process(&mut self, bufsize: i32, inbuf: &mut [f32], mut outbuf: Option<&mut [f32]>) {
        if self.uv.is_empty() {
            return;
        }

        let volume = fast_rsqrt(self.unison_size as f32);
        let xpos_step = 1.0 / self.update_period_samples as f32;
        let mut xpos = self.update_period_sample_k as f32 * xpos_step;
        let max_delay = self.max_delay;
        for i in 0..bufsize.max(0) as usize {
            let k = self.update_period_sample_k;
            self.update_period_sample_k += 1;
            if k >= self.update_period_samples {
                self.update_unison_data();
                self.update_period_sample_k = 0;
                xpos = 0.0;
            }
            xpos += xpos_step;
            let inp = inbuf[i];
            let mut out = 0.0f32;
            let mut sign = 1.0f32;
            let d = (self.delay_k + max_delay) as f32;
            for k in 0..self.unison_size as usize {
                let v = &self.uv[k];
                let vpos = v.realpos1 * (1.0 - xpos) + v.realpos2 * xpos;
                let pos = d - vpos - 1.0;
                // F2I(pos) is fistp(pos - 0.5); the reference folds the two
                // constants: fistp((d - vpos) - 1.5).
                let mut posi = fistp(d - vpos - 1.5);
                let mut posi_next = posi + 1;
                if posi >= max_delay {
                    posi -= max_delay;
                }
                if posi_next >= max_delay {
                    posi_next -= max_delay;
                }
                let fl = pos.floor();
                let posf = pos - fl;
                // (1.0f - posf) is computed as (vpos + floor(pos)) + (2 - d).
                let one_minus_posf = (vpos + fl) + (2.0 - d);
                out += (one_minus_posf * self.delay_buffer[posi as usize]
                    + posf * self.delay_buffer[posi_next as usize])
                    * sign;
                sign = -sign;
            }
            let o = out * volume;
            match outbuf.as_deref_mut() {
                Some(ob) => ob[i] = o,
                None => inbuf[i] = o,
            }
            self.delay_buffer[self.delay_k as usize] = inp;
            self.delay_k += 1;
            if self.delay_k >= max_delay {
                self.delay_k = 0;
            }
        }
    }

    /// `updateUnisonData`
    fn update_unison_data(&mut self) {
        if self.uv.is_empty() {
            return;
        }
        let amp = 0.5 * self.unison_amplitude_samples;
        for k in 0..self.unison_size as usize {
            let v = &mut self.uv[k];
            let mut pos = v.position;
            let mut step = v.step;
            pos += step;
            // vibratto_val + 1.0, with vibratto_val =
            // (pos - 0.333333333f * pos * pos * pos) * 1.5f (make the vibratto
            // lfo smoother). The reference evaluates the clamped ends at
            // compile time: 5.96046448e-08 at -1, 2.0 at +1.
            let vib1;
            if pos <= -1.0 {
                pos = -1.0;
                step = -step;
                vib1 = f32::from_bits(0x3380_0000);
            } else if pos >= 1.0 {
                pos = 1.0;
                step = -step;
                vib1 = 2.0;
            } else {
                vib1 = (pos - (pos * pos) * (pos * (1.0 / 3.0))) * 1.5 + 1.0;
            }

            // Relative amplitude is utilized, so the delay may be larger than
            // the whole buffer; if the buffer is too small, this indicates a
            // buggy call to Unison().
            let newval = v.relative_amplitude * amp * vib1 + 1.0;

            if self.first_time {
                v.realpos1 = newval;
                v.realpos2 = newval;
            } else {
                v.realpos1 = v.realpos2;
                v.realpos2 = newval;
            }

            v.position = pos;
            v.step = step;
        }
        self.first_time = false;
    }
}
