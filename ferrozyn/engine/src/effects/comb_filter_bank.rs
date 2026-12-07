//! `CombFilterBank` (`Effects/CombFilterBank.*`): the resonating strings of
//! the Sympathetic effect, one feedback comb filter per string.

use crate::dsp::Value_Smoothing_Filter;
use crate::globals::NUM_SYMPATHETIC_STRINGS;

#[derive(Clone, Debug)]
pub struct CombFilterBank {
    /// The delay of each string in samples; 0 mutes a string.
    pub delays: [f32; NUM_SYMPATHETIC_STRINGS],
    pub inputgain: f32,
    pub outgain: f32,
    pub gainbwd: f32,

    /// One ring buffer of `mem_size` samples per string; empty when the
    /// string is not allocated.
    string_smps: Vec<Vec<f32>>,
    baseFreq: f32,
    nrOfStrings: u32,
    pos_writer: u32,

    /// for smoothing gain jump when using binary valued sustain pedal
    gain_smoothing: Value_Smoothing_Filter,

    mem_size: u32,
    samplerate: i32,
    buffersize: u32,
    /// `STACKALLOC(float, gainbuf, buffersize / 16)` in `filterout`.
    gainbuf: Vec<f32>,
}

impl CombFilterBank {
    pub fn new(samplerate_: u32, buffersize_: i32, initgain: f32) -> Self {
        let mut b = CombFilterBank {
            delays: [0.0; NUM_SYMPATHETIC_STRINGS],
            inputgain: 1.0,
            outgain: 1.0,
            gainbwd: initgain,
            string_smps: vec![Vec::new(); NUM_SYMPATHETIC_STRINGS],
            baseFreq: 110.0,
            nrOfStrings: 0,
            pos_writer: 0,
            gain_smoothing: Value_Smoothing_Filter::new(),
            mem_size: 0,
            samplerate: samplerate_ as i32,
            buffersize: buffersize_ as u32,
            gainbuf: vec![0.0; buffersize_ as usize / 16],
        };
        // setup the smoother for gain parameter
        b.gain_smoothing.cutoff(1.0);
        b.gain_smoothing.sample_rate((b.samplerate / 16) as u32 as u64);
        b.gain_smoothing.thresh(0.02); // TBD: 2% jump audible?
        b.gain_smoothing.reset(b.gainbwd);
        b.pos_writer = 0;
        b
    }

    /// Sets the number of strings and the lowest frequency, which sizes the
    /// buffers. Allocates when the buffers change.
    pub fn set_strings(&mut self, nrOfStringsNew: u32, baseFreqNew: f32) {
        // limit nrOfStringsNew
        let nrOfStringsNew = nrOfStringsNew.min(NUM_SYMPATHETIC_STRINGS as u32);

        if nrOfStringsNew == self.nrOfStrings && baseFreqNew == self.baseFreq {
            return;
        }

        // -ffast-math adds buffersize + 2 first.
        let x = self.samplerate as f32 / baseFreqNew * 1.03 + (self.buffersize as f32 + 2.0);
        let mem_size_new = ((x * (1.0 / 16.0)).ceil() as i32 * 16) as u32;
        if mem_size_new == self.mem_size {
            if nrOfStringsNew > self.nrOfStrings {
                for i in self.nrOfStrings..nrOfStringsNew {
                    self.string_smps[i as usize] = vec![0.0; self.mem_size as usize];
                }
            } else if nrOfStringsNew < self.nrOfStrings {
                for i in nrOfStringsNew..self.nrOfStrings {
                    self.string_smps[i as usize] = Vec::new();
                }
            }
            // Zyn quirk: baseFreq is not updated when the buffer size stays,
            // so a later call compares against the old frequency.
        } else {
            // free the old buffers (wrong size for baseFreqNew)
            for i in 0..self.nrOfStrings {
                self.string_smps[i as usize] = Vec::new();
            }
            // allocate buffers with new size
            for i in 0..nrOfStringsNew {
                self.string_smps[i as usize] = vec![0.0; mem_size_new as usize];
            }
            // update mem_size and baseFreq
            self.mem_size = mem_size_new;
            self.baseFreq = baseFreqNew;
            // reset writer position
            self.pos_writer = 0;
        }
        // update nrOfStrings
        self.nrOfStrings = nrOfStringsNew;
    }

    /// Pade approximation of tanh(x) bound to [-1 .. +1]
    #[inline]
    fn tanh_x(x: f32) -> f32 {
        let x2 = x * x;
        x * (105.0 + 10.0 * x2) / (105.0 + (45.0 + x2) * x2)
    }

    #[inline]
    fn sample_lerp(smp: &[f32], pos: f32, mem_size: u32) -> f32 {
        let poshi = pos as i32; // integer part (pos >= 0)
        let poslo = pos - poshi as f32; // decimal part
        // linear interpolation between samples
        let hi = poshi as usize;
        smp[hi] + poslo * (smp[((poshi + 1) as u32 % mem_size) as usize] - smp[hi])
    }

    /// Runs one buffer (`buffersize` samples) through the strings in place.
    pub fn filterout(&mut self, smp: &mut [f32]) {
        // no string -> no sound
        if self.nrOfStrings == 0 {
            return;
        }

        // interpolate gainbuf values over buffer length using value
        // smoothing filter (lp), new control rate = samplerate / 16
        let gainbufsize = (self.buffersize / 16) as usize;
        if !self.gain_smoothing.apply(&mut self.gainbuf, gainbufsize, self.gainbwd) {
            // nothing to interpolate (constant value)
            self.gainbuf[..gainbufsize].fill(self.gainbwd);
        }

        let mem_size = self.mem_size;
        let nr = self.nrOfStrings as usize;
        for i in 0..self.buffersize as usize {
            // apply input gain
            let input_smp = smp[i] * self.inputgain;
            let pw = self.pos_writer as usize;

            for j in 0..nr {
                if self.delays[j] == 0.0 {
                    continue;
                }
                // calculate the feedback sample positions in the buffer
                let pos_reader = ((self.pos_writer + mem_size) as f32 - self.delays[j]) % mem_size as f32;
                let s = &mut self.string_smps[j];
                // sample at that position
                let sample = Self::sample_lerp(s, pos_reader, mem_size);
                s[pw] = input_smp + Self::tanh_x(sample * self.gainbuf[i / 16]);
            }
            // mix output buffer samples to output sample
            smp[i] = 0.0;
            let mut nrOfActualStrings = 0u32;
            for j in 0..nr {
                if self.delays[j] != 0.0 {
                    smp[i] += self.string_smps[j][pw];
                    nrOfActualStrings += 1;
                }
            }

            // apply output gain to sum of strings and divide by the number
            // of strings to get the mean value
            smp[i] *= self.outgain / nrOfActualStrings as f32;

            // increment writing position
            self.pos_writer = (self.pos_writer + 1) % mem_size;
        }
    }
}
