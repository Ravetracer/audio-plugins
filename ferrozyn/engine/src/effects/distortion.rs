//! `Distortion` (`Effects/Distortion.*`): the wave shaper effect, with a low
//! and a high pass filter before or after the shaper.

use crate::dsp::AnalogFilter;
use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::misc::wave_shape_smps::wave_shape_smps;
use crate::time::AbsTime;

/// `ln(5)`, the folded `powf(5.0f, ...)` base.
const LN_5: f32 = 1.609_438;
/// `ln(0.01)`
const LN_0_01: f32 = -4.605_170_2;
/// `logf(25000.0f)`, folded.
const LN_25000: f32 = 10.126_631;
/// `LOG_10 / 20`, folded from `dB2rap`.
const DB2RAP_K: f32 = 0.115_129_255;

const PRESET_SIZE: usize = 13;
const NUM_PRESETS: u8 = 6;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS as usize] = [
    // Overdrive 1
    [127, 64, 35, 56, 70, 0, 0, 96,  0,   0, 0, 32, 64],
    // Overdrive 2
    [127, 64, 35, 29, 75, 1, 0, 127, 0,   0, 0, 32, 64],
    // A. Exciter 1
    [64,  64, 35, 75, 80, 5, 0, 127, 105, 1, 0, 32, 64],
    // A. Exciter 2
    [64,  64, 35, 85, 62, 1, 0, 127, 118, 1, 0, 32, 64],
    // Guitar Amp
    [127, 64, 35, 63, 75, 2, 0, 55,  0,   0, 0, 32, 64],
    // Quantisize
    [127, 64, 35, 88, 75, 4, 0, 127, 0,   1, 0, 32, 64],
];

/// The output level shared by Distortion and Sympathetic:
/// `dB2rap(60.0f * Plevel / 127.0f - 40.0f)` as the reference computes it.
#[inline]
pub(crate) fn level_from_plevel(Plevel: u8) -> f32 {
    ((Plevel as f32 * (60.0 * (1.0 / 127.0)) - 40.0) * DB2RAP_K).exp()
}

/// The output volume of a system effect: `powf(0.01f, 1 - Pvolume/127) * 4`.
#[inline]
pub(crate) fn system_outvolume(Pvolume: u8) -> f32 {
    ((1.0 - Pvolume as f32 * (1.0 / 127.0)) * LN_0_01).exp() * 4.0
}

/// The low pass cutoff of Distortion and Sympathetic.
#[inline]
pub(crate) fn lpf_freq(Plpf: u8) -> f32 {
    ((Plpf as f32 * (1.0 / 127.0)).sqrt() * LN_25000).exp() + 40.0
}

/// The high pass cutoff of Distortion and Sympathetic.
#[inline]
pub(crate) fn hpf_freq(Phpf: u8) -> f32 {
    ((Phpf as f32 * (1.0 / 127.0)).sqrt() * LN_25000).exp() + 20.0
}

#[derive(Clone, Debug)]
pub struct Distortion {
    pub base: EffectBase,
    /// Volume or E/R
    Pvolume: u8,
    /// the input amplification
    Pdrive: u8,
    /// the output amplification
    Plevel: u8,
    /// Distortion type
    Ptype: u8,
    /// if the input is negated
    Pnegate: u8,
    /// lowpass filter
    Plpf: u8,
    /// highpass filter
    Phpf: u8,
    /// 0=mono, 1=stereo
    Pstereo: u8,
    /// if you want to do the filtering before the distortion
    Pprefiltering: u8,
    /// for parametric functions
    Pfuncpar: u8,
    /// the input offset
    Poffset: u8,
    lpfl: AnalogFilter,
    lpfr: AnalogFilter,
    hpfl: AnalogFilter,
    hpfr: AnalogFilter,
}

impl Distortion {
    pub fn new(pars: &EffectParams) -> Self {
        let (sr, bs) = (pars.srate, pars.bufsize);
        let mut d = Distortion {
            base: EffectBase::new(pars),
            Pvolume: 50,
            Pdrive: 90,
            Plevel: 64,
            Ptype: 0,
            Pnegate: 0,
            Plpf: 127,
            Phpf: 0,
            Pstereo: 0,
            Pprefiltering: 0,
            Pfuncpar: 32,
            Poffset: 64,
            lpfl: AnalogFilter::new(2, 22000.0, 1.0, 0, sr, bs),
            lpfr: AnalogFilter::new(2, 22000.0, 1.0, 0, sr, bs),
            hpfl: AnalogFilter::new(3, 20.0, 1.0, 0, sr, bs),
            hpfr: AnalogFilter::new(3, 20.0, 1.0, 0, sr, bs),
        };
        d.setpreset(d.base.Ppreset);
        d.cleanup();
        d
    }

    /// Applies the filters.
    pub fn applyfilters(&mut self, efxoutl: &mut [f32], efxoutr: &mut [f32]) {
        if self.Plpf != 127 {
            self.lpfl.filterout(efxoutl);
        }
        if self.Phpf != 0 {
            self.hpfl.filterout(efxoutl);
        }
        if self.Pstereo != 0 {
            // stereo
            if self.Plpf != 127 {
                self.lpfr.filterout(efxoutr);
            }
            if self.Phpf != 0 {
                self.hpfr.filterout(efxoutr);
            }
        }
    }

    fn setvolume(&mut self, Pvolume_: u8) {
        self.Pvolume = Pvolume_;
        if !self.base.insertion {
            self.base.outvolume = system_outvolume(self.Pvolume);
            self.base.volume = 1.0;
        } else {
            self.base.outvolume = self.Pvolume as f32 * (1.0 / 127.0);
            self.base.volume = self.base.outvolume;
        }
        if self.Pvolume == 0 {
            self.cleanup();
        }
    }

    fn setlpf(&mut self, Plpf_: u8) {
        self.Plpf = Plpf_;
        let fr = lpf_freq(self.Plpf);
        self.lpfl.setfreq(fr);
        self.lpfr.setfreq(fr);
    }

    fn sethpf(&mut self, Phpf_: u8) {
        self.Phpf = Phpf_;
        let fr = hpf_freq(self.Phpf);
        self.hpfl.setfreq(fr);
        self.hpfr.setfreq(fr);
    }
}

impl Effect for Distortion {
    fn base(&self) -> &EffectBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut EffectBase {
        &mut self.base
    }

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8 {
        if npreset < NUM_PRESETS && (npar as usize) < PRESET_SIZE {
            let v = PRESETS[npreset as usize][npar as usize];
            if npar == 0 && !self.base.insertion {
                // lower the volume if this is system effect
                return ((2 * v as i32) / 3) as u8;
            }
            return v;
        }
        0
    }

    fn setpreset(&mut self, npreset: u8) {
        let npreset = if npreset >= NUM_PRESETS { NUM_PRESETS - 1 } else { npreset };
        for n in 0..128 {
            self.changepar(n, self.getpresetpar(npreset, n as u32));
        }
        self.base.Ppreset = npreset;
        self.cleanup();
    }

    fn changepar(&mut self, npar: i32, value: u8) {
        match npar {
            0 => self.setvolume(value),
            1 => self.base.setpanning(value as i8),
            2 => self.base.setlrcross(value as i8),
            3 => self.Pdrive = value,
            4 => self.Plevel = value,
            // this must be increased if more distortion types are added
            5 => self.Ptype = value.min(16),
            6 => self.Pnegate = value.min(1),
            7 => self.setlpf(value),
            8 => self.sethpf(value),
            9 => self.Pstereo = value.min(1),
            10 => self.Pprefiltering = (value != 0) as u8,
            11 => self.Pfuncpar = value,
            12 => self.Poffset = value,
            _ => {}
        }
    }

    fn getpar(&self, npar: i32) -> u8 {
        match npar {
            0 => self.Pvolume,
            1 => self.base.Ppanning as u8,
            2 => self.base.Plrcross as u8,
            3 => self.Pdrive,
            4 => self.Plevel,
            5 => self.Ptype,
            6 => self.Pnegate,
            7 => self.Plpf,
            8 => self.Phpf,
            9 => self.Pstereo,
            10 => self.Pprefiltering,
            11 => self.Pfuncpar,
            12 => self.Poffset,
            _ => 0, // in case of bogus parameter number
        }
    }

    fn out(&mut self, smpl: &[f32], smpr: &[f32], efxoutl: &mut [f32], efxoutr: &mut [f32], _time: &AbsTime) {
        let n = self.base.buffersize as usize;
        let (efxoutl, efxoutr) = (&mut efxoutl[..n], &mut efxoutr[..n]);
        let mut inputvol = ((self.Pdrive as f32 - 32.0) * (1.0 / 127.0) * LN_5).exp();
        if self.Pnegate != 0 {
            inputvol *= -1.0;
        }

        let (pl, pr) = (self.base.pangainL, self.base.pangainR);
        if self.Pstereo != 0 {
            // Stereo. -ffast-math hoists the product of the two gains.
            let (gl, gr) = (pl * inputvol, pr * inputvol);
            for i in 0..n {
                efxoutl[i] = smpl[i] * gl;
                efxoutr[i] = smpr[i] * gr;
            }
        } else {
            // Mono
            for i in 0..n {
                efxoutl[i] = (smpl[i] * pl + smpr[i] * pr) * inputvol;
            }
        }

        if self.Pprefiltering != 0 {
            self.applyfilters(efxoutl, efxoutr);
        }

        wave_shape_smps(efxoutl, self.Ptype + 1, self.Pdrive, self.Poffset, self.Pfuncpar);
        if self.Pstereo != 0 {
            wave_shape_smps(efxoutr, self.Ptype + 1, self.Pdrive, self.Poffset, self.Pfuncpar);
        }

        if self.Pprefiltering == 0 {
            self.applyfilters(efxoutl, efxoutr);
        }

        if self.Pstereo == 0 {
            efxoutr.copy_from_slice(efxoutl);
        }

        let level2 = level_from_plevel(self.Plevel) * 2.0;
        let lrcross = self.base.lrcross;
        for i in 0..n {
            let lout = efxoutl[i];
            let rout = efxoutr[i];
            let l = lout * (1.0 - lrcross) + rout * lrcross;
            let r = rout * (1.0 - lrcross) + lout * lrcross;
            efxoutl[i] = l * level2;
            efxoutr[i] = r * level2;
        }
    }

    fn cleanup(&mut self) {
        self.lpfl.cleanup();
        self.hpfl.cleanup();
        self.lpfr.cleanup();
        self.hpfr.cleanup();
    }
}
