//! `EffectLFO` (`Effects/EffectLFO.cpp`): the LFO of Chorus, Phaser,
//! Alienwah and DynamicFilter.

use crate::globals::PI;
use crate::util::rnd;

#[derive(Clone, Debug)]
pub struct EffectLFO {
    pub Pfreq: u8,
    pub Prandomness: u8,
    pub PLFOtype: u8,
    pub Pstereo: u8,
    xl: f32,
    xr: f32,
    incx: f32,
    ampl1: f32,
    ampl2: f32,
    ampr1: f32,
    ampr2: f32,
    lfornd: f32,
    lfotype: i8,
    samplerate_f: f32,
    buffersize_f: f32,
}

impl EffectLFO {
    /// Draws four random amplitudes, in this order, from the shared PRNG.
    pub fn new(srate_f: f32, bufsize_f: f32) -> Self {
        let ampl1 = rnd();
        let ampl2 = rnd();
        let ampr1 = rnd();
        let ampr2 = rnd();
        let mut l = EffectLFO {
            Pfreq: 40,
            Prandomness: 0,
            PLFOtype: 0,
            Pstereo: 64,
            xl: 0.0,
            xr: 0.0,
            incx: 0.0,
            ampl1,
            ampl2,
            ampr1,
            ampr2,
            lfornd: 0.0,
            lfotype: 0,
            samplerate_f: srate_f,
            buffersize_f: bufsize_f,
        };
        l.updateparams();
        l
    }

    /// Update the changed parameters.
    pub fn updateparams(&mut self) {
        let lfofreq = ((self.Pfreq as f32 * ((1.0 / 127.0) * 10.0)).exp2() - 1.0) * 0.03;
        self.incx = lfofreq.abs() * self.buffersize_f / self.samplerate_f;
        // Zyn quirk: both literals round to 0.5 as floats.
        #[allow(clippy::excessive_precision)]
        if self.incx > 0.499_999_99 {
            self.incx = 0.499_999_999; // Limit the frequency
        }

        self.lfornd = self.Prandomness as f32 * (1.0 / 127.0);
        self.lfornd = if self.lfornd > 1.0 { 1.0 } else { self.lfornd };

        if self.PLFOtype > 1 {
            self.PLFOtype = 1; // this has to be updated if more lfo's are added
        }
        self.lfotype = self.PLFOtype as i8;
        // xl + (Pstereo - 64) / 127 + 1, as the reference build associates it.
        self.xr = (self.Pstereo as f32 - 64.0) * (1.0 / 127.0) + (self.xl + 1.0);
        self.xr -= self.xr.floor();
    }

    /// Compute the shape of the LFO.
    fn getlfoshape(&self, x: f32) -> f32 {
        let x = x % 1.0;
        match self.lfotype {
            1 => {
                // EffectLFO_TRIANGLE
                if x > 0.0 && x < 0.25 {
                    4.0 * x
                } else if x > 0.25 && x < 0.75 {
                    2.0 - 4.0 * x
                } else {
                    4.0 * x - 4.0
                }
            }
            _ => (x * (2.0 * PI)).cos(), // EffectLFO_SINE
        }
    }

    /// LFO output. With a `phase_offset` other than 0 the phase is not
    /// advanced: the result is a phase-shifted copy of the last output.
    pub fn effectlfoout(&mut self, outl: &mut f32, outr: &mut f32, phase_offset: f32) {
        // left stereo signal
        let mut out = self.getlfoshape(self.xl + phase_offset);
        if self.lfotype == 0 || self.lfotype == 1 {
            out *= self.ampl1 + self.xl * (self.ampl2 - self.ampl1);
        }
        *outl = (out + 1.0) * 0.5;
        // update left phase for master lfo
        if phase_offset == 0.0 {
            self.xl += self.incx;
            if self.xl > 1.0 {
                self.xl -= 1.0;
                self.ampl1 = self.ampl2;
                // (1 - lfornd) + lfornd * RND, as the reference build computes it.
                self.ampl2 = (rnd() - 1.0) * self.lfornd + 1.0;
            }
        }

        // right stereo signal
        let mut out = self.getlfoshape(self.xr + phase_offset);
        if self.lfotype == 0 || self.lfotype == 1 {
            out *= self.ampr1 + self.xr * (self.ampr2 - self.ampr1);
        }
        *outr = (out + 1.0) * 0.5;
        // update right phase for master lfo
        if phase_offset == 0.0 {
            self.xr += self.incx;
            if self.xr > 1.0 {
                self.xr -= 1.0;
                self.ampr1 = self.ampr2;
                // (1 - lfornd) + lfornd * RND, as the reference build computes it.
                self.ampr2 = (rnd() - 1.0) * self.lfornd + 1.0;
            }
        }
    }
}
