//! `CombFilter` (`DSP/CombFilter.*`): feed-forward / feedback comb filter
//! after J. O. Smith's "Introduction to Digital Filters", with optional
//! one-pole lowpass and highpass filters in the feedback path.

use crate::dsp::analog_filter::AnalogFilter;
use crate::dsp::filter::FilterBase;
use crate::globals::{db2rap, PI};
use crate::util::limit;

#[derive(Clone, Debug)]
pub struct CombFilter {
    pub base: FilterBase,
    input: Vec<f32>,
    output: Vec<f32>,
    gain: f32,
    q: f32,
    type_: u8,
    Plpf: u8,
    Phpf: u8,
    gainfwd: f32,
    gainbwd: f32,
    delay: f32,
    lpfDelay: f32,
    /// `lpf`/`hpf`: Zyn allocates them when switched on and frees them when
    /// switched off. Here both are allocated up front and the flags say
    /// whether they exist; switching one on re-runs its constructor in place.
    lpf: Box<AnalogFilter>,
    hpf: Box<AnalogFilter>,
    lpf_on: bool,
    hpf_on: bool,
    inputIndex: u32,
    outputIndex: u32,
    mem_size: i32,
}

impl CombFilter {
    /// `CombFilter(alloc, Ftype, Ffreq, Fq, srate, bufsize, Plpf_, Phpf_)`
    /// (Zyn's defaults: `Plpf_ = 127`, `Phpf_ = 0`).
    pub fn new(Ftype: u8, Ffreq: f32, Fq: f32, srate: u32, bufsize: i32, Plpf_: u8, Phpf_: u8) -> Self {
        // worst case: looking back from smps[0] at 25Hz using higher order
        // interpolation. `(float)samplerate/25.0` is double, ceilf takes float.
        let mem_size = (((srate as f32) as f64 * (1.0 / 25.0)) as f32).ceil() as i32 + bufsize + 2;
        let mut f = CombFilter {
            base: FilterBase::new(srate, bufsize),
            input: vec![0.0; mem_size as usize],
            output: vec![0.0; mem_size as usize],
            gain: 1.0,
            q: Fq,
            type_: Ftype,
            Plpf: 127,
            Phpf: 0,
            gainfwd: 0.0,
            gainbwd: 0.0,
            delay: 0.0,
            // Zyn quirk: lpfDelay is not initialised before setfreq() reads
            // it in the constructor, and stays so when the lowpass is off; we
            // take it as 0.
            lpfDelay: 0.0,
            lpf: Box::new(AnalogFilter::new(0, 1000.0, 1.0, 0, srate, bufsize)),
            hpf: Box::new(AnalogFilter::new(1, 1000.0, 1.0, 0, srate, bufsize)),
            lpf_on: false,
            hpf_on: false,
            inputIndex: 0,
            outputIndex: 0,
            mem_size,
        };
        let q = f.q;
        f.setfreq_and_q(Ffreq, q);
        f.settype(f.type_);
        f.setlpf(Plpf_);
        f.sethpf(Phpf_);
        f
    }

    #[inline]
    fn tanhX(x: f32) -> f32 {
        // Pade approximation of tanh(x) bound to [-1 .. +1]
        let x2 = x * x;
        x * (105.0 + 10.0 * x2) / (105.0 + (45.0 + x2) * x2)
    }

    #[inline]
    fn sampleLerp(smp: &[f32], mem_size: i32, pos: f32) -> f32 {
        let poshi = pos as i32; // integer part (pos >= 0)
        let poslo = pos - poshi as f32; // decimal part
        let poshi_next = (poshi + 1) % mem_size;
        // linear interpolation between samples
        smp[poshi as usize] + poslo * (smp[poshi_next as usize] - smp[poshi as usize])
    }

    /// Filters one buffer (`buffersize` samples) in place.
    #[allow(clippy::needless_range_loop)]
    pub fn filterout(&mut self, smp: &mut [f32]) {
        let buffersize = self.base.buffersize;
        let mem_size = self.mem_size;
        let ii = self.inputIndex as usize;
        let endSize = mem_size - self.inputIndex as i32;
        if endSize < buffersize {
            let e = endSize as usize;
            // Copy the part of the samples that fit at the end of the buffer
            self.input[ii..ii + e].copy_from_slice(&smp[..e]);
            // Copy the remaining samples to the beginning of the buffer
            self.input[..buffersize as usize - e].copy_from_slice(&smp[e..buffersize as usize]);
        } else {
            // Copy new input samples to the buffer
            self.input[ii..ii + buffersize as usize].copy_from_slice(&smp[..buffersize as usize]);
        }

        // Zyn computes `fmodf(index - delay + mem_size, mem_size)`; the
        // reference build (-ffast-math) reassociates it to
        // `index + (mem_size - delay)`, which rounds differently. We follow
        // the reference: the positions are where the comb's pitch lives.
        let k = mem_size as f32 - self.delay;
        for i in 0..buffersize as usize {
            // Calculate the feedback sample positions in the input buffer
            let inputPos = ((self.inputIndex.wrapping_add(i as u32)) as f32 + k) % mem_size as f32;
            // Calculate the feedback sample positions in the output buffer
            let outputPos = (self.outputIndex as f32 + k) % mem_size as f32;

            let mut feedback = Self::tanhX(
                self.gainfwd * Self::sampleLerp(&self.input, mem_size, inputPos)
                    - self.gainbwd * Self::sampleLerp(&self.output, mem_size, outputPos),
            );

            // Optional: filter the feedback
            if self.lpf_on {
                self.lpf.filterSample(&mut feedback);
            }
            if self.hpf_on {
                self.hpf.filterSample(&mut feedback);
            }

            smp[i] = smp[i] * self.gain + feedback;

            // write the output into the ring buffer
            self.output[self.outputIndex as usize] = smp[i];

            // apply the output gain
            smp[i] *= self.base.outgain;

            // increase ringbuffer index with turnaround
            self.outputIndex = (self.outputIndex + 1) % mem_size as u32;
        }
        // update inputIndex
        self.inputIndex = (self.inputIndex + buffersize as u32) % mem_size as u32;
    }

    pub fn setfreq_and_q(&mut self, freq: f32, q: f32) {
        self.setfreq(freq);
        self.setq(q);
    }

    pub fn setfreq(&mut self, freq: f32) {
        let ff = limit(freq, 25.0, 40000.0);
        self.delay = (self.base.samplerate as f32) / ff - self.lpfDelay;
    }

    pub fn setq(&mut self, q_: f32) {
        self.q = (0.0015 * q_).cbrt();
        self.settype(self.type_);
    }

    pub fn setgain(&mut self, dBgain: f32) {
        self.gain = db2rap(dBgain);
    }

    pub fn settype(&mut self, type_: u8) {
        self.type_ = type_;
        let q = self.q;
        let (fwd, bwd) = match type_ {
            1 => (q, 0.0),
            2 => (q, q),
            3 => (0.0, -q),
            4 => (-q, 0.0),
            5 => (-q, -q),
            _ => (0.0, q),
        };
        self.gainfwd = fwd;
        self.gainbwd = bwd;
    }

    pub fn sethpf(&mut self, _Phpf: u8) {
        if self.Phpf == _Phpf {
            return;
        }
        self.Phpf = _Phpf;
        if self.Phpf == 0 {
            // No HighPass
            self.hpf_on = false;
        } else {
            let fr = ((self.Phpf as f32 * (1.0 / 127.0)).sqrt() * 10000.0f32.ln()).exp() + 20.0;
            if !self.hpf_on {
                self.hpf.reconstruct(1, fr, 1.0, 0);
                self.hpf_on = true;
            } else {
                self.hpf.setfreq(fr);
            }
        }
    }

    pub fn setlpf(&mut self, _Plpf: u8) {
        if self.Plpf == _Plpf {
            return;
        }
        self.Plpf = _Plpf;
        if self.Plpf == 127 {
            // No LowPass
            self.lpf_on = false;
            self.lpfDelay = 0.0;
        } else {
            let fr = ((self.Plpf as f32 * (1.0 / 127.0)).sqrt() * 25000.0f32.ln()).exp() + 40.0;
            if !self.lpf_on {
                self.lpf.reconstruct(0, fr, 1.0, 0);
                self.lpf_on = true;
            } else {
                self.lpf.setfreq(fr);
            }
            let a = (-2.0 * PI * fr / self.base.samplerate as f32).exp();
            self.lpfDelay = a / (1.0 - a);
        }
    }
}
