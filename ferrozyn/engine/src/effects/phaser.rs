//! `Phaser` (`Effects/Phaser.h`, `Effects/Phaser.cpp`): the classic allpass
//! phaser and Ryan Billing's analog (FET) model.
//!
//! The arithmetic follows what the `-O3 -ffast-math` reference computes, which
//! differs from the source in a few places; each one is marked.

use crate::effects::effect::{crossover, Effect, EffectBase, EffectParams};
use crate::effects::effect_lfo::EffectLFO;
use crate::time::AbsTime;
use crate::util::inv_signal;

pub const MAX_PHASER_STAGES: i32 = 12;

/// To prevent the LFO ever reaching 1.0 for filter stability purposes.
const ONE_: f32 = 0.99999;
/// Same idea as above.
const ZERO_: f32 = 0.00001;

const PRESET_SIZE: usize = 15;
const NUM_PRESETS: usize = 12;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS] = [
    // Phaser
    // 0   1    2    3  4   5     6   7   8    9 10   11 12  13 14
    [64, 64, 36,  0,   0, 64,  110, 64,  1,  0,   0, 20, 0,  0,  0],
    [64, 64, 35,  0,   0, 88,  40,  64,  3,  0,   0, 20, 0,  0,  0],
    [64, 64, 31,  0,   0, 66,  68,  107, 2,  0,   0, 20, 0,  0,  0],
    [39, 64, 22,  0,   0, 66,  67,  10,  5,  0,   1, 20, 0,  0,  0],
    [64, 64, 20,  0,   1, 110, 67,  78,  10, 0,   0, 20, 0,  0,  0],
    [64, 64, 53,  100, 0, 58,  37,  78,  3,  0,   0, 20, 0,  0,  0],
    // APhaser
    // 0   1    2   3   4   5     6   7   8    9 10   11 12  13 14
    [64, 64, 14,  0,   1, 64,  64,  40,  4,  10,  0, 110, 1, 20, 1],
    [64, 64, 14,  5,   1, 64,  70,  40,  6,  10,  0, 110, 1, 20, 1],
    [64, 64, 9,   0,   0, 64,  60,  40,  8,  10,  0, 40,  0, 20, 1],
    [64, 64, 14,  10,  0, 64,  45,  80,  7,  10,  1, 110, 1, 20, 1],
    [25, 64, 127, 10,  0, 64,  25,  16,  8,  100, 0, 25,  0, 20, 1],
    [64, 64, 1,   10,  1, 64,  70,  40,  12, 10,  0, 110, 1, 20, 1],
];

/// `minss`: `a < b ? a : b`
#[inline]
fn minss(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

pub struct Phaser {
    pub base: EffectBase,

    /// Phaser modulator
    pub lfo: EffectLFO,
    /// Used to set wet/dry mix
    Pvolume: u8,
    /// Model distortion added by FET element
    Pdistortion: u8,
    /// Depth of phaser sweep
    Pdepth: u8,
    /// Phaser width (LFO amplitude)
    pub(crate) Pwidth: u8,
    /// feedback
    Pfb: u8,
    /// Model mismatch between variable resistors
    pub(crate) Poffset: u8,
    /// Number of first-order All-Pass stages
    Pstages: u8,
    /// if I wish to subtract the output instead of adding
    Poutsub: u8,
    pub(crate) Pphase: u8,
    /// lfo^2 -- converts tri into hyper-sine
    Phyper: u8,
    Panalog: bool,

    distortion: f32,
    width: f32,
    offsetpct: f32,
    feedback: f32,
    depth: f32,
    phase: f32,
    old_l: Vec<f32>,
    old_r: Vec<f32>,
    xn1_l: Vec<f32>,
    xn1_r: Vec<f32>,
    yn1_l: Vec<f32>,
    yn1_r: Vec<f32>,
    diff: (f32, f32),
    oldgain: (f32, f32),
    fb: (f32, f32),
    invperiod: f32,
    offset: [f32; 12],

    mis: f32,
    /// 2N5457 typical on resistance at Vgs = 0
    Rmin: f32,
    /// Resistor parallel to FET
    Rmax: f32,
    /// Rmin/Rmax to avoid division in loop
    Rmx: f32,
    /// Handle parallel resistor relationship
    Rconst: f32,
    /// Capacitor
    C: f32,
    /// A constant derived from capacitor and resistor relationships
    CFs: f32,
}

impl Phaser {
    /// `Phaser(EffectParams)`. The LFO draws four random numbers.
    pub fn new(pars: &EffectParams) -> Self {
        let base = EffectBase::new(pars);
        let lfo = EffectLFO::new(pars.srate as f32, pars.bufsize as f32);
        let mut p = Phaser {
            base,
            lfo,
            Pvolume: 0,
            Pdistortion: 0,
            Pdepth: 0,
            Pwidth: 0,
            Pfb: 0,
            Poffset: 0,
            Pstages: 0,
            Poutsub: 0,
            Pphase: 0,
            Phyper: 0,
            Panalog: false,
            distortion: 0.0,
            width: 0.0,
            offsetpct: 0.0,
            feedback: 0.0,
            depth: 0.0,
            phase: 0.0,
            old_l: Vec::new(),
            old_r: Vec::new(),
            xn1_l: Vec::new(),
            xn1_r: Vec::new(),
            yn1_l: Vec::new(),
            yn1_r: Vec::new(),
            diff: (0.0, 0.0),
            oldgain: (0.0, 0.0),
            fb: (0.0, 0.0),
            invperiod: 0.0,
            offset: [0.0; 12],
            mis: 0.0,
            Rmin: 0.0,
            Rmax: 0.0,
            Rmx: 0.0,
            Rconst: 0.0,
            C: 0.0,
            CFs: 0.0,
        };
        p.analog_setup();
        p.setpreset(p.base.Ppreset);
        p.cleanup();
        p
    }

    fn analog_setup(&mut self) {
        // model mismatch between JFET devices
        self.offset = [
            -0.250_930_3,
            0.940_892_4,
            0.998,
            -0.348_618_2,
            -0.276_254_5,
            -0.521_578_5,
            0.250_930_3,
            -0.940_892_4,
            -0.998,
            0.348_618_2,
            0.276_254_5,
            0.521_578_5,
        ];

        self.mis = 1.0;
        self.Rmin = 625.0; // 2N5457 typical on resistance at Vgs = 0
        self.Rmax = 22000.0; // Resistor parallel to FET
        self.Rmx = self.Rmin / self.Rmax;
        self.Rconst = 1.0 + self.Rmx; // Handle parallel resistor relationship
        self.C = 0.000_000_05; // 50 nF
        // 2.0f * samplerate_f * C, with 2 * C folded
        self.CFs = self.base.samplerate_f * (2.0 * 0.000_000_05);
        self.invperiod = 1.0 / self.base.buffersize_f;
    }

    /// The analog `applyPhase(x, g, fb, hpf, yn1, xn1)`.
    #[allow(clippy::too_many_arguments)]
    fn apply_phase_analog(
        Pstages: u8,
        offsetpct: f32,
        offset: &[f32; 12],
        distortion: f32,
        Rmx: f32,
        Rmin: f32,
        CFs: f32,
        mis: &mut f32,
        Rconst: &mut f32,
        mut x: f32,
        g: f32,
        fb: f32,
        hpf: &mut f32,
        yn1: &mut [f32],
        xn1: &mut [f32],
    ) -> f32 {
        // 2 * (0.25 + g), computed once
        let g2 = (0.25 + g) + (0.25 + g);
        for j in 0..Pstages as usize {
            // Phasing routine
            *mis = offset[j] * offsetpct + 1.0;

            // This is symmetrical.
            // FET is not, so this deviates slightly, however sym dist. is
            // better sounding than a real FET.
            // d * Rmin = (1 + 2 * (0.25 + g) * hpf * hpf * distortion) * mis
            // * Rmin, associated as the reference does
            let dRmin = ((*hpf * *hpf) * (distortion * g2) + 1.0) * Rmin * *mis;
            *Rconst = Rmx * *mis + 1.0;

            // This is 1/R. R is being modulated to control filter fc.
            let b = (*Rconst - g) / dRmin;
            let gain = (CFs - b) / (CFs + b);
            yn1[j] = (yn1[j] + x) * gain - xn1[j];

            // high pass filter:
            // Distortion depends on the high-pass part of the AP stage.
            *hpf = (1.0 - gain) * xn1[j] + yn1[j];

            xn1[j] = x;
            x = yn1[j];
            if j == 1 {
                x += fb; // Insert feedback after first phase stage
            }
        }
        x
    }

    fn analog_phase(&mut self, smpl: &[f32], smpr: &[f32], efxoutl: &mut [f32], efxoutr: &mut [f32]) {
        let mut lfol = 0.0f32;
        let mut lfor = 0.0f32;
        let mut hpf = (0.0f32, 0.0f32);

        self.lfo.effectlfoout(&mut lfol, &mut lfor, 0.0);
        // mod = limit(lfo * width + (depth - 0.5f), ZERO_, ONE_), which the
        // reference evaluates as below (0.500010014 = ZERO_ + 0.5)
        let limit_mod = |lfo: f32, width: f32, depth: f32| {
            let t = lfo * width + depth;
            if t < f32::from_bits(0x3f00_00a8) { ZERO_ } else { minss(t - 0.5, ONE_) }
        };
        let mut mod_l = limit_mod(lfol, self.width, self.depth);
        let mut mod_r = limit_mod(lfor, self.width, self.depth);

        if self.Phyper != 0 {
            // Triangle wave squared is approximately sin on bottom, tri on top
            // Result is exponential sweep more akin to filter in synth with
            // exponential generator circuitry.
            mod_l *= mod_l;
            mod_r *= mod_r;
        }

        // g.l,g.r is Vp - Vgs. Typical FET drain-source resistance follows
        // constant/[1-sqrt(Vp - Vgs)]
        mod_l = (1.0 - mod_l).sqrt();
        mod_r = (1.0 - mod_r).sqrt();

        self.diff.1 = (mod_r - self.oldgain.1) * self.invperiod;
        self.diff.0 = (mod_l - self.oldgain.0) * self.invperiod;

        let mut g = self.oldgain;
        self.oldgain = (mod_l, mod_r);

        let buffersize = self.base.buffersize.max(0) as usize;
        for i in 0..buffersize {
            g.0 += self.diff.0; // Linear interpolation between LFO samples
            g.1 += self.diff.1;

            let mut xn_l = smpl[i] * self.base.pangainL;
            let mut xn_r = smpr[i] * self.base.pangainR;

            xn_l = Self::apply_phase_analog(
                self.Pstages,
                self.offsetpct,
                &self.offset,
                self.distortion,
                self.Rmx,
                self.Rmin,
                self.CFs,
                &mut self.mis,
                &mut self.Rconst,
                xn_l,
                g.0,
                self.fb.0,
                &mut hpf.0,
                &mut self.yn1_l,
                &mut self.xn1_l,
            );
            xn_r = Self::apply_phase_analog(
                self.Pstages,
                self.offsetpct,
                &self.offset,
                self.distortion,
                self.Rmx,
                self.Rmin,
                self.CFs,
                &mut self.mis,
                &mut self.Rconst,
                xn_r,
                g.1,
                self.fb.1,
                &mut hpf.1,
                &mut self.yn1_r,
                &mut self.xn1_r,
            );

            self.fb.0 = xn_l * self.feedback;
            self.fb.1 = xn_r * self.feedback;
            efxoutl[i] = xn_l;
            efxoutr[i] = xn_r;
        }

        if self.Poutsub != 0 {
            inv_signal(&mut efxoutl[..buffersize]);
            inv_signal(&mut efxoutr[..buffersize]);
        }
    }

    /// The normal `applyPhase(x, g, old)`.
    #[inline]
    fn apply_phase(Pstages: u8, mut x: f32, g: f32, old: &mut [f32]) -> f32 {
        for o in old.iter_mut().take(Pstages as usize * 2) {
            // Phasing routine
            let tmp = *o;
            *o = tmp * g + x;
            x = tmp - *o * g;
        }
        x
    }

    fn normal_phase(&mut self, smpl: &[f32], smpr: &[f32], efxoutl: &mut [f32], efxoutr: &mut [f32]) {
        let mut lfol = 0.0f32;
        let mut lfor = 0.0f32;

        self.lfo.effectlfoout(&mut lfol, &mut lfor, 0.0);
        // gain = 1 - phase * (1 - depth) - (1 - phase) * (expf(lfo * 2) - 1)
        //        / (expf(2) - 1) * depth, limited to ZERO_..ONE_; the reference
        // computes y = gain - 1 and compares it with ZERO_ - 1.
        let el = (lfol + lfol).exp();
        let er = (lfor + lfor).exp();
        let a = (self.depth - 1.0) * self.phase;
        let k = (self.phase - 1.0) * (self.depth * f32::from_bits(0x3e20_4629));
        let limit_gain = |e: f32| {
            let y = (e - 1.0) * k + a;
            if y < f32::from_bits(0xbf7f_ff58) { ZERO_ } else { minss(y + 1.0, ONE_) }
        };
        let gain_l = limit_gain(el);
        let gain_r = limit_gain(er);

        let buffersize = self.base.buffersize.max(0) as usize;
        for i in 0..buffersize {
            let x = i as f32 / self.base.buffersize_f;
            let x1 = 1.0 - x;
            // TODO think about making panning an external feature
            let mut xn_l = smpl[i] * self.base.pangainL + self.fb.0;
            let mut xn_r = smpr[i] * self.base.pangainR + self.fb.1;

            let g_l = gain_l * x + self.oldgain.0 * x1;
            let g_r = gain_r * x + self.oldgain.1 * x1;

            xn_l = Self::apply_phase(self.Pstages, xn_l, g_l, &mut self.old_l);
            xn_r = Self::apply_phase(self.Pstages, xn_r, g_r, &mut self.old_r);

            // Left/Right crossing
            crossover(&mut xn_l, &mut xn_r, self.base.lrcross);

            self.fb.0 = xn_l * self.feedback;
            self.fb.1 = xn_r * self.feedback;
            efxoutl[i] = xn_l;
            efxoutr[i] = xn_r;
        }

        self.oldgain = (gain_l, gain_r);

        if self.Poutsub != 0 {
            inv_signal(&mut efxoutl[..buffersize]);
            inv_signal(&mut efxoutr[..buffersize]);
        }
    }

    // Parameter control

    pub fn setwidth(&mut self, Pwidth_: u8) {
        self.Pwidth = Pwidth_;
        self.width = self.Pwidth as f32 * (1.0 / 127.0);
    }

    pub fn setfb(&mut self, Pfb_: u8) {
        self.Pfb = Pfb_;
        self.feedback = (self.Pfb as i32 - 64) as f32 * (1.0 / 64.2);
    }

    pub fn setvolume(&mut self, Pvolume_: u8) {
        self.Pvolume = Pvolume_;
        self.base.outvolume = self.Pvolume as f32 * (1.0 / 127.0);
        if !self.base.insertion {
            self.base.volume = 1.0;
        } else {
            self.base.volume = self.base.outvolume;
        }
    }

    pub fn setdistortion(&mut self, Pdistortion_: u8) {
        self.Pdistortion = Pdistortion_;
        self.distortion = self.Pdistortion as f32 * (1.0 / 127.0);
    }

    pub fn setoffset(&mut self, Poffset_: u8) {
        self.Poffset = Poffset_;
        self.offsetpct = self.Poffset as f32 * (1.0 / 127.0);
    }

    pub fn setstages(&mut self, Pstages_: u8) {
        self.Pstages = (Pstages_ as i32).clamp(1, MAX_PHASER_STAGES) as u8;
        let n = self.Pstages as usize;

        self.old_l = vec![0.0; n * 2];
        self.old_r = vec![0.0; n * 2];

        self.xn1_l = vec![0.0; n];
        self.xn1_r = vec![0.0; n];

        self.yn1_l = vec![0.0; n];
        self.yn1_r = vec![0.0; n];

        self.cleanup();
    }

    pub fn setphase(&mut self, Pphase_: u8) {
        self.Pphase = Pphase_;
        self.phase = self.Pphase as f32 * (1.0 / 127.0);
    }

    pub fn setdepth(&mut self, Pdepth_: u8) {
        self.Pdepth = Pdepth_;
        self.depth = self.Pdepth as f32 * (1.0 / 127.0);
    }
}

impl Effect for Phaser {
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
            7 => self.setfb(value),
            8 => self.setstages(value),
            9 => {
                self.base.setlrcross(value as i8);
                self.setoffset(value);
            }
            10 => self.Poutsub = value.min(1),
            11 => {
                self.setphase(value);
                self.setwidth(value);
            }
            12 => self.Phyper = value.min(1),
            13 => self.setdistortion(value),
            14 => self.Panalog = value != 0,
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
            7 => self.Pfb,
            8 => self.Pstages,
            9 => self.base.Plrcross as u8, // Poffset is the same
            10 => self.Poutsub,
            11 => self.Pphase, // Pwidth is the same
            12 => self.Phyper,
            13 => self.Pdistortion,
            14 => self.Panalog as u8,
            _ => 0,
        }
    }

    /// Effect output
    fn out(
        &mut self,
        smpl: &[f32],
        smpr: &[f32],
        efxoutl: &mut [f32],
        efxoutr: &mut [f32],
        _time: &AbsTime,
    ) {
        if self.Panalog {
            self.analog_phase(smpl, smpr, efxoutl, efxoutr);
        } else {
            self.normal_phase(smpl, smpr, efxoutl, efxoutr);
        }
    }

    /// Cleanup the effect
    fn cleanup(&mut self) {
        self.fb = (0.0, 0.0);
        self.oldgain = (0.0, 0.0);
        self.old_l.fill(0.0);
        self.old_r.fill(0.0);
        self.xn1_l.fill(0.0);
        self.yn1_l.fill(0.0);
        self.xn1_r.fill(0.0);
        self.yn1_r.fill(0.0);
    }
}
