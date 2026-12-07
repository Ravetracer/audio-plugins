//! `Chorus` (`Effects/Chorus.h`, `Effects/Chorus.cpp`): chorus and flange,
//! plus the dual (180°) and triple (120°) ensemble modes.
//!
//! The arithmetic follows what the `-O3 -ffast-math` reference computes, which
//! differs from the source in a few places; each one is marked.

use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::effects::effect_lfo::EffectLFO;
use crate::time::AbsTime;
use crate::util::cinterpolate;

/// `MAX_CHORUS_DELAY`, in ms.
pub const MAX_CHORUS_DELAY: f32 = 250.0;

/// Chorus modes (`CHORUS_MODES`).
pub const CHORUS: u8 = 0;
/// flanger mode (very short delays)
pub const FLANGE: u8 = 1;
/// 120° triple phase chorus
pub const TRIPLE: u8 = 2;
/// 180° dual phase chorus
pub const DUAL: u8 = 3;

const PHASE_120: f32 = 0.333_333_34;
const PHASE_180: f32 = 0.5;
const PHASE_240: f32 = 0.666_666_7;

const PRESET_SIZE: usize = 12;
const NUM_PRESETS: usize = 12;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS] = [
    // Chorus1
    [64, 64, 50, 0,   0, 90, 40,  85, 64,  119, 0, 0],
    // Chorus2
    [64, 64, 45, 0,   0, 98, 56,  90, 64,  19,  0, 0],
    // Chorus3
    [64, 64, 29, 0,   1, 42, 97,  95, 90,  127, 0, 0],
    // Celeste1
    [64, 64, 26, 0,   0, 42, 115, 18, 90,  127, 0, 0],
    // Celeste2
    [64, 64, 29, 117, 0, 50, 115, 9,  31,  127, 0, 1],
    // Flange1
    [64, 64, 57, 0,   0, 60, 23,  3,  62,  0,   0, 0],
    // Flange2
    [64, 64, 33, 34,  1, 40, 35,  3,  109, 0,   0, 0],
    // Flange3
    [64, 64, 53, 34,  1, 94, 35,  3,  54,  0,   0, 1],
    // Flange4
    [64, 64, 40, 0,   1, 62, 12,  19, 97,  0,   0, 0],
    // Flange5
    [64, 64, 55, 105, 0, 24, 39,  19, 17,  0,   0, 1],
    // Ensemble
    [127, 64, 68, 25, 1, 24, 35,  55, 64,  0,   TRIPLE, 0],
    // Dual
    [127, 64, 55, 25, 1, 24, 32,  55, 80,  0,   DUAL, 0],
];

pub struct Chorus {
    pub base: EffectBase,

    Pvolume: u8,
    /// the depth of the Chorus(ms)
    Pdepth: u8,
    /// the delay (ms)
    Pdelay: u8,
    /// feedback
    Pfb: u8,
    /// mode as described in CHORUS_MODES
    Pflangemode: u8,
    /// if I wish to subtract the output instead of the adding it
    Poutsub: u8,
    pub lfo: EffectLFO,

    depth: f32,
    delay: f32,
    fb: f32,
    dlHist: f32,
    dlNew: f32,
    lfol: f32,
    drHist: f32,
    drNew: f32,
    lfor: f32,
    // Zyn quirk: the second and third ensemble members' delays are only set
    // once their mode runs, so their first block interpolates from whatever
    // the memory held (zero for a fresh allocator pool, as here).
    dlHist2: f32,
    dlNew2: f32,
    drHist2: f32,
    drNew2: f32,
    dlHist3: f32,
    dlNew3: f32,
    drHist3: f32,
    drNew3: f32,
    maxdelay: i32,
    delaySample_l: Vec<f32>,
    delaySample_r: Vec<f32>,
    dlk: i32,
    drk: i32,
    output: f32,
}

impl Chorus {
    /// `Chorus(EffectParams)`. The LFO draws four random numbers.
    pub fn new(pars: &EffectParams) -> Self {
        let base = EffectBase::new(pars);
        let lfo = EffectLFO::new(pars.srate as f32, pars.bufsize as f32);
        // MAX_CHORUS_DELAY / 1000.0f * samplerate_f, folded
        let maxdelay = (base.samplerate_f * (MAX_CHORUS_DELAY / 1000.0)) as i32;
        let mut c = Chorus {
            base,
            Pvolume: 0,
            Pdepth: 0,
            Pdelay: 0,
            Pfb: 0,
            Pflangemode: 0,
            Poutsub: 0,
            lfo,
            depth: 0.0,
            delay: 0.0,
            fb: 0.0,
            dlHist: 0.0,
            dlNew: 0.0,
            lfol: 0.0,
            drHist: 0.0,
            drNew: 0.0,
            lfor: 0.0,
            dlHist2: 0.0,
            dlNew2: 0.0,
            drHist2: 0.0,
            drNew2: 0.0,
            dlHist3: 0.0,
            dlNew3: 0.0,
            drHist3: 0.0,
            drNew3: 0.0,
            maxdelay,
            delaySample_l: vec![0.0; maxdelay.max(0) as usize],
            delaySample_r: vec![0.0; maxdelay.max(0) as usize],
            dlk: 0,
            drk: 0,
            output: 0.0,
        };
        c.setpreset(c.base.Ppreset);
        c.changepar(1, 64);
        c.lfo.effectlfoout(&mut c.lfol, &mut c.lfor, 0.0);
        c.dlNew = c.getdelay(c.lfol);
        c.drNew = c.getdelay(c.lfor);
        c.cleanup();
        c
    }

    /// get the delay value in samples; xlfo is the current lfo value
    fn getdelay(&self, xlfo: f32) -> f32 {
        let mut result = if self.Pflangemode == FLANGE {
            0.0
        } else {
            (xlfo * self.depth + self.delay) * self.base.samplerate_f
        };

        // check if delay is too big (caused by bad setdelay() and setdepth()
        if (result + 0.5) >= self.maxdelay as f32 {
            // (Zyn prints a warning to stderr here.)
            result = self.maxdelay as f32 - 1.0;
        }
        result
    }

    /// The interpolated delay of one member, `(hist * (bs - i) + new * i) / bs`.
    #[inline]
    fn interp(&self, hist: f32, new: f32, i: i32) -> f32 {
        (hist * (self.base.buffersize - i) as f32 + new * i as f32) / self.base.buffersize_f
    }

    // Parameter control

    pub fn setdepth(&mut self, Pdepth_: u8) {
        self.Pdepth = Pdepth_;
        // powf(8.0f, (Pdepth / 127.0f) * 2.0f), i.e. exp2f(3 * ...)
        self.depth = ((self.Pdepth as f32 * (2.0 / 127.0) * 3.0).exp2() - 1.0) * 0.001; // seconds
    }

    pub fn setdelay(&mut self, Pdelay_: u8) {
        self.Pdelay = Pdelay_;
        // powf(10.0f, (Pdelay / 127.0f) * 2.0f)
        self.delay = ((self.Pdelay as f32 * (2.0 / 127.0) * 2.302_585_1).exp() - 1.0) * 0.001; // seconds
    }

    pub fn setfb(&mut self, Pfb_: u8) {
        self.Pfb = Pfb_;
        self.fb = (self.Pfb as f32 - 64.0) * (1.0 / 64.1);
    }

    pub fn setvolume(&mut self, Pvolume_: u8) {
        self.Pvolume = Pvolume_;
        self.base.outvolume = self.Pvolume as f32 * (1.0 / 127.0);
        self.base.volume = if !self.base.insertion { 1.0 } else { self.base.outvolume };
    }
}

impl Effect for Chorus {
    fn base(&self) -> &EffectBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut EffectBase {
        &mut self.base
    }

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8 {
        if (npreset as usize) < NUM_PRESETS && (npar as usize) < PRESET_SIZE {
            return PRESETS[npreset as usize][npar as usize];
        }
        0
    }

    fn setpreset(&mut self, npreset: u8) {
        let npreset = if npreset as usize >= NUM_PRESETS { (NUM_PRESETS - 1) as u8 } else { npreset };
        for n in 0..128 {
            let v = self.getpresetpar(npreset, n as u32);
            self.changepar(n, v);
        }
        self.base.Ppreset = npreset;
    }

    fn changepar(&mut self, npar: i32, value: u8) {
        match npar {
            0 => self.setvolume(value),
            1 => self.base.setpanning(value as i8),
            2 => {
                self.lfo.Pfreq = value;
                self.lfo.updateparams();
            }
            3 => {
                self.lfo.Prandomness = value;
                self.lfo.updateparams();
            }
            4 => {
                self.lfo.PLFOtype = value;
                self.lfo.updateparams();
            }
            5 => {
                self.lfo.Pstereo = value;
                self.lfo.updateparams();
            }
            6 => self.setdepth(value),
            7 => self.setdelay(value),
            8 => self.setfb(value),
            9 => self.base.setlrcross(value as i8),
            10 => {
                self.lfo.updateparams();
                self.Pflangemode = if value > 3 { 3 } else { value };
            }
            11 => self.Poutsub = if value > 1 { 1 } else { value },
            _ => {}
        }
    }

    fn getpar(&self, npar: i32) -> u8 {
        match npar {
            0 => self.Pvolume,
            1 => self.base.Ppanning as u8,
            2 => self.lfo.Pfreq,
            3 => self.lfo.Prandomness,
            4 => self.lfo.PLFOtype,
            5 => self.lfo.Pstereo,
            6 => self.Pdepth,
            7 => self.Pdelay,
            8 => self.Pfb,
            9 => self.base.Plrcross as u8,
            10 => self.Pflangemode,
            11 => self.Poutsub,
            _ => 0,
        }
    }

    /// Apply the effect
    fn out(
        &mut self,
        smpl: &[f32],
        smpr: &[f32],
        efxoutl: &mut [f32],
        efxoutr: &mut [f32],
        _time: &AbsTime,
    ) {
        // store old delay value for linear interpolation
        self.dlHist = self.dlNew;
        self.drHist = self.drNew;
        // calculate new lfo values
        self.lfo.effectlfoout(&mut self.lfol, &mut self.lfor, 0.0);
        // calculate new delay values
        self.dlNew = self.getdelay(self.lfol);
        self.drNew = self.getdelay(self.lfor);
        let mut fbComp = self.fb;
        if self.Pflangemode == DUAL {
            // ensemble mode
            // same for second member for ensemble mode with 180° phase offset
            self.dlHist2 = self.dlNew2;
            self.drHist2 = self.drNew2;
            self.lfo.effectlfoout(&mut self.lfol, &mut self.lfor, PHASE_180);
            self.dlNew2 = self.getdelay(self.lfol);
            self.drNew2 = self.getdelay(self.lfor);
            fbComp *= 0.5;
        }

        if self.Pflangemode == TRIPLE {
            // ensemble mode
            // same for second member for ensemble mode with 120° phase offset
            self.dlHist2 = self.dlNew2;
            self.drHist2 = self.drNew2;
            self.lfo.effectlfoout(&mut self.lfol, &mut self.lfor, PHASE_120);
            self.dlNew2 = self.getdelay(self.lfol);
            self.drNew2 = self.getdelay(self.lfor);

            // same for third member for ensemble mode with 240° phase offset
            self.dlHist3 = self.dlNew3;
            self.drHist3 = self.drNew3;
            self.lfo.effectlfoout(&mut self.lfol, &mut self.lfor, PHASE_240);
            self.dlNew3 = self.getdelay(self.lfol);
            self.drNew3 = self.getdelay(self.lfor);
            // reduce amplitude to match single phase modes
            // 0.85 * fbComp / 3
            fbComp *= 1.0 / 3.53;
        }

        let buffersize = self.base.buffersize.max(0);
        let lrcross = self.base.lrcross;
        let maxdelay = self.maxdelay;
        // float(maxdelay * 2)
        let md2 = (maxdelay * 2) as f32;
        for i in 0..buffersize {
            let iu = i as usize;
            let mut inL = smpl[iu];
            let mut inR = smpr[iu];
            // LRcross
            let (tl, tr) = (inL, inR);
            inL = tl * (1.0 - lrcross) + tr * lrcross;
            inR = tr * (1.0 - lrcross) + tl * lrcross;

            // Left channel
            // reset output accumulator
            self.output = 0.0;
            // increase delay line writing position and handle turnaround
            self.dlk += 1;
            if self.dlk >= maxdelay {
                self.dlk = 0;
            }
            let dk = self.dlk as f32;
            // linear interpolate from old to new value over length of the buffer
            // getSample: dk - mdel + float(maxdelay * 2), which the reference
            // computes as (dk + 2 * maxdelay) - mdel
            let dl = self.interp(self.dlHist, self.dlNew, i);
            self.output += cinterpolate(&self.delaySample_l, (dk + md2) - dl);
            match self.Pflangemode {
                DUAL => {
                    // calculate and apply delay for second ensemble member
                    let dl = self.interp(self.dlHist2, self.dlNew2, i);
                    self.output += cinterpolate(&self.delaySample_l, (dk + md2) - dl);
                }
                TRIPLE => {
                    // calculate and apply delay for second ensemble member
                    let dl = self.interp(self.dlHist2, self.dlNew2, i);
                    self.output += cinterpolate(&self.delaySample_l, (dk + md2) - dl);
                    // same for third ensemble member
                    let dl = self.interp(self.dlHist3, self.dlNew3, i);
                    self.output += cinterpolate(&self.delaySample_l, (dk + md2) - dl);
                    // reduce amplitude to match single phase modes
                    self.output *= 0.85;
                }
                _ => {
                    // nothing to do for standard chorus
                }
            }
            // store current input + feedback to delay line at writing position
            self.delaySample_l[self.dlk as usize] = self.output * fbComp + inL;
            // write output to output interface
            efxoutl[iu] = self.output;

            // Right channel
            self.output = 0.0;
            self.drk += 1;
            if self.drk >= maxdelay {
                self.drk = 0;
            }
            let dk = self.drk as f32;
            // here the reference computes (2 * maxdelay - mdel) + dk
            let dr = self.interp(self.drHist, self.drNew, i);
            self.output += cinterpolate(&self.delaySample_r, (md2 - dr) + dk);
            match self.Pflangemode {
                DUAL => {
                    // calculate and apply delay for second ensemble member
                    let dr = self.interp(self.drHist2, self.drNew2, i);
                    self.output += cinterpolate(&self.delaySample_r, (dk + md2) - dr);
                }
                TRIPLE => {
                    // calculate and apply delay for second ensemble member
                    let dr = self.interp(self.drHist2, self.drNew2, i);
                    self.output += cinterpolate(&self.delaySample_r, (dk + md2) - dr);
                    // same for third ensemble member
                    let dr = self.interp(self.drHist3, self.drNew3, i);
                    self.output += cinterpolate(&self.delaySample_r, (dk + md2) - dr);
                    // reduce amplitude to match single phase modes
                    self.output *= 0.85;
                }
                _ => {
                    // nothing to do for standard chorus
                }
            }

            self.delaySample_r[self.drk as usize] = self.output * fbComp + inR;
            efxoutr[iu] = self.output;
        }

        let buffersize = buffersize as usize;
        if self.Poutsub != 0 {
            for i in 0..buffersize {
                efxoutl[i] = -efxoutl[i];
                efxoutr[i] = -efxoutr[i];
            }
        }

        for i in 0..buffersize {
            efxoutl[i] *= self.base.pangainL;
            efxoutr[i] *= self.base.pangainR;
        }
    }

    /// Cleanup the effect
    fn cleanup(&mut self) {
        self.delaySample_l.fill(0.0);
        self.delaySample_r.fill(0.0);
    }
}
