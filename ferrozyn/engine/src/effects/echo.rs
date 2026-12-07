//! `Echo` (`Effects/Echo.h`, `Effects/Echo.cpp`): a stereo delay with
//! feedback, a left/right delay difference, crossover and high damping.
//!
//! The arithmetic follows what the `-O3 -ffast-math` reference computes.

use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::time::AbsTime;

/// `MAX_DELAY`, in seconds.
const MAX_DELAY: u32 = 2;

const PRESET_SIZE: usize = 7;
const NUM_PRESETS: usize = 9;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS] = [
    [67, 64, 35,  64,  30,  59, 0 ], // Echo 1
    [67, 64, 21,  64,  30,  59, 0 ], // Echo 2
    [67, 75, 60,  64,  30,  59, 10], // Echo 3
    [67, 60, 44,  64,  30,  0,  0 ], // Simple Echo
    [67, 60, 102, 50,  30,  82, 48], // Canyon
    [67, 64, 44,  17,  0,   82, 24], // Panning Echo 1
    [81, 60, 46,  118, 100, 68, 18], // Panning Echo 2
    [81, 60, 26,  100, 127, 67, 36], // Panning Echo 3
    [62, 64, 28,  64,  100, 90, 55], // Feedback Echo
];

pub struct Echo {
    pub base: EffectBase,

    /// #1 Volume or Dry/Wetness
    Pvolume: u8,
    /// #3 Delay of the Echo
    Pdelay: u8,
    /// #4 L/R delay difference
    Plrdelay: u8,
    /// #6 Feedback
    Pfb: u8,
    /// #7 Dampening of the Echo
    Phidamp: u8,

    fb: f32,
    hidamp: f32,
    /// Left/Right delay lengths (unused in Zyn)
    #[allow(dead_code)]
    delayTime: (i32, i32),
    lrdelay: f32,
    avgDelay: f32,

    /// 2 channel ring buffer, `MAX_DELAY * samplerate` each
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    old_l: f32,
    old_r: f32,

    /// position of reading/writing from delaysample
    pos_l: i32,
    pos_r: i32,
    /// step size for delay buffer
    delta_l: i32,
    delta_r: i32,
    ndelta_l: i32,
    ndelta_r: i32,
}

impl Echo {
    pub fn new(pars: &EffectParams) -> Self {
        let n = (MAX_DELAY * pars.srate) as usize;
        let mut e = Echo {
            base: EffectBase::new(pars),
            Pvolume: 50,
            Pdelay: 60,
            Plrdelay: 100,
            Pfb: 40,
            Phidamp: 60,
            fb: 0.0,
            hidamp: 0.0,
            delayTime: (1, 1),
            lrdelay: 0.0,
            avgDelay: 0.0,
            delay_l: vec![0.0; n],
            delay_r: vec![0.0; n],
            old_l: 0.0,
            old_r: 0.0,
            pos_l: 0,
            pos_r: 0,
            delta_l: 1,
            delta_r: 1,
            ndelta_l: 1,
            ndelta_r: 1,
        };
        e.initdelays();
        e.setpreset(e.base.Ppreset);
        e
    }

    /// Initialize the delays
    fn initdelays(&mut self) {
        self.cleanup();
        // number of seconds to delay left chan
        let dl = self.avgDelay - self.lrdelay;

        // number of seconds to delay right chan
        let dr = self.avgDelay + self.lrdelay;

        let sr = self.base.samplerate as f32;
        self.ndelta_l = ((dl * sr) as i32).max(1);
        self.ndelta_r = ((dr * sr) as i32).max(1);
        self.delta_l = self.ndelta_l;
        self.delta_r = self.ndelta_r;
    }

    // Parameter control

    pub fn setvolume(&mut self, Pvolume_: u8) {
        self.Pvolume = Pvolume_;

        if !self.base.insertion {
            if self.Pvolume == 0 {
                self.base.outvolume = 0.0;
            } else {
                // powf(0.01f, 1 - Pvolume / 127) * 4
                self.base.outvolume =
                    (-4.605_170_2_f32 * (1.0 - self.Pvolume as f32 * (1.0 / 127.0))).exp() * 4.0;
            }
            self.base.volume = 1.0;
        } else {
            self.base.outvolume = self.Pvolume as f32 * (1.0 / 127.0);
            self.base.volume = self.base.outvolume;
        }
        if self.Pvolume == 0 {
            self.cleanup();
        }
    }

    pub fn setdelay(&mut self, Pdelay_: u8) {
        self.Pdelay = Pdelay_;
        self.avgDelay = self.Pdelay as f32 * (1.5 / 127.0); // 0 .. 1.5 sec
        self.initdelays();
    }

    pub fn setlrdelay(&mut self, Plrdelay_: u8) {
        self.Plrdelay = Plrdelay_;
        // (powf(2, |Plrdelay - 64| / 64 * 9) - 1) / 1000
        let mut tmp =
            (((self.Plrdelay as f32 - 64.0).abs() * (9.0 / 64.0)).exp2() - 1.0) * 0.001;
        if (self.Plrdelay as f32) < 64.0 {
            tmp = -tmp;
        }
        self.lrdelay = tmp;
        self.initdelays();
    }

    pub fn setfb(&mut self, Pfb_: u8) {
        self.Pfb = Pfb_;
        self.fb = self.Pfb as f32 * (1.0 / 128.0);
    }

    pub fn sethidamp(&mut self, Phidamp_: u8) {
        self.Phidamp = Phidamp_;
        self.hidamp = 1.0 - self.Phidamp as f32 * (1.0 / 127.0);
    }
}

impl Effect for Echo {
    fn base(&self) -> &EffectBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut EffectBase {
        &mut self.base
    }

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8 {
        if (npreset as usize) < NUM_PRESETS && (npar as usize) < PRESET_SIZE {
            if npar == 0 && self.base.insertion {
                // lower the volume if this is insertion effect
                return PRESETS[npreset as usize][npar as usize] / 2;
            }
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
            2 => self.setdelay(value),
            3 => self.setlrdelay(value),
            4 => self.base.setlrcross(value as i8),
            5 => self.setfb(value),
            6 => self.sethidamp(value),
            _ => {}
        }
    }

    fn getpar(&self, npar: i32) -> u8 {
        match npar {
            0 => self.Pvolume,
            1 => self.base.Ppanning as u8,
            2 => self.Pdelay,
            3 => self.Plrdelay,
            4 => self.base.Plrcross as u8,
            5 => self.Pfb,
            6 => self.Phidamp,
            _ => 0, // in case of bogus parameter number
        }
    }

    fn out(
        &mut self,
        smpl: &[f32],
        smpr: &[f32],
        efxoutl: &mut [f32],
        efxoutr: &mut [f32],
        _time: &AbsTime,
    ) {
        let buffersize = self.base.buffersize.max(0) as usize;
        // MAX_DELAY * samplerate, an unsigned modulus in Zyn
        let n = MAX_DELAY * self.base.samplerate;
        let lrcross = self.base.lrcross;
        for i in 0..buffersize {
            let mut ldl = self.delay_l[self.pos_l as usize];
            let mut rdl = self.delay_r[self.pos_r as usize];
            ldl = ldl * (1.0 - lrcross) + rdl * lrcross;
            rdl = rdl * (1.0 - lrcross) + ldl * lrcross;

            efxoutl[i] = ldl * 2.0;
            efxoutr[i] = rdl * 2.0;

            ldl = smpl[i] * self.base.pangainL - ldl * self.fb;
            rdl = smpr[i] * self.base.pangainR - rdl * self.fb;

            // LowPass Filter
            self.old_l = ldl * self.hidamp + self.old_l * (1.0 - self.hidamp);
            self.delay_l[((self.pos_l + self.delta_l) as u32 % n) as usize] = self.old_l;
            self.old_r = rdl * self.hidamp + self.old_r * (1.0 - self.hidamp);
            self.delay_r[((self.pos_r + self.delta_r) as u32 % n) as usize] = self.old_r;

            // increment
            self.pos_l += 1;
            self.pos_r += 1;

            // ensure that pos is still in bounds
            self.pos_l = (self.pos_l as u32 % n) as i32;
            self.pos_r = (self.pos_r as u32 % n) as i32;

            // adjust delay if needed
            self.delta_l = (15 * self.delta_l + self.ndelta_l) / 16;
            self.delta_r = (15 * self.delta_r + self.ndelta_r) / 16;
        }
    }

    /// Cleanup the effect
    fn cleanup(&mut self) {
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.old_l = 0.0;
        self.old_r = 0.0;
    }
}
