//! `Alienwah` (`Effects/Alienwah.h`, `Effects/Alienwah.cpp`): a
//! "fake wah-wah" built from a complex-valued feedback delay line.
//!
//! The arithmetic follows what the `-O3 -ffast-math` reference computes, which
//! differs from the source in a few places; each one is marked. Complex
//! numbers are `(re, im)` pairs; `-ffast-math` multiplies them with the plain
//! formula, as here.

use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::effects::effect_lfo::EffectLFO;
use crate::globals::PI;
use crate::time::AbsTime;

pub const MAX_ALIENWAH_DELAY: i32 = 100;

const PRESET_SIZE: usize = 11;
const NUM_PRESETS: usize = 4;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS] = [
    // AlienWah1
    [127, 64, 70, 0,   0, 62,  60,  105, 25, 0, 64],
    // AlienWah2
    [127, 64, 73, 106, 0, 101, 60,  105, 17, 0, 64],
    // AlienWah3
    [127, 64, 63, 0,   1, 100, 112, 105, 31, 0, 42],
    // AlienWah4
    [93,  64, 25, 0,   1, 66,  101, 11,  47, 0, 86],
];

pub struct Alienwah {
    pub base: EffectBase,

    pub lfo: EffectLFO,
    Pvolume: u8,
    /// the depth of the Alienwah
    Pdepth: u8,
    /// feedback
    Pfb: u8,
    Pdelay: u8,
    Pphase: u8,

    fb: f32,
    depth: f32,
    phase: f32,
    oldl: Vec<(f32, f32)>,
    oldr: Vec<(f32, f32)>,
    oldclfol: (f32, f32),
    oldclfor: (f32, f32),
    oldk: i32,
}

impl Alienwah {
    /// `Alienwah(EffectParams)`. The LFO draws four random numbers.
    pub fn new(pars: &EffectParams) -> Self {
        let base = EffectBase::new(pars);
        let lfo = EffectLFO::new(pars.srate as f32, pars.bufsize as f32);
        let mut a = Alienwah {
            base,
            lfo,
            Pvolume: 0,
            Pdepth: 0,
            Pfb: 0,
            Pdelay: 0,
            Pphase: 0,
            fb: 0.0,
            depth: 0.0,
            phase: 0.0,
            oldl: Vec::new(),
            oldr: Vec::new(),
            oldclfol: (0.0, 0.0),
            oldclfor: (0.0, 0.0),
            oldk: 0,
        };
        a.setpreset(a.base.Ppreset);
        a.cleanup();
        a.oldclfol = (a.fb, 0.0);
        a.oldclfor = (a.fb, 0.0);
        a
    }

    // Parameter control

    pub fn setdepth(&mut self, Pdepth_: u8) {
        self.Pdepth = Pdepth_;
        self.depth = self.Pdepth as f32 * (1.0 / 127.0);
    }

    pub fn setfb(&mut self, Pfb_: u8) {
        self.Pfb = Pfb_;
        let x = ((self.Pfb as f32 - 64.0) * (1.0 / 64.1)).abs();
        // `sqrtf(x) < 0.4f` is evaluated as `x < 0.16f` by the reference
        self.fb = if 0.16 > x { 0.4 } else { x.sqrt() };
        if self.Pfb < 64 {
            self.fb = -self.fb;
        }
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

    pub fn setphase(&mut self, Pphase_: u8) {
        self.Pphase = Pphase_;
        self.phase = (self.Pphase as f32 - 64.0) * (PI / 64.0);
    }

    pub fn setdelay(&mut self, Pdelay_: u8) {
        self.Pdelay = (Pdelay_ as i32).clamp(1, MAX_ALIENWAH_DELAY) as u8;
        self.oldl = vec![(0.0, 0.0); self.Pdelay as usize];
        self.oldr = vec![(0.0, 0.0); self.Pdelay as usize];
        self.cleanup();
    }
}

impl Effect for Alienwah {
    fn base(&self) -> &EffectBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut EffectBase {
        &mut self.base
    }

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8 {
        if (npreset as usize) < NUM_PRESETS && (npar as usize) < PRESET_SIZE {
            if npar == 0 && !self.base.insertion {
                // lower the volume if this is system effect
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
            8 => self.setdelay(value),
            9 => self.base.setlrcross(value as i8),
            10 => self.setphase(value),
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
            8 => self.Pdelay,
            9 => self.base.Plrcross as u8,
            10 => self.Pphase,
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
        // Left/Right LFOs
        let mut lfol = 0.0f32;
        let mut lfor = 0.0f32;
        self.lfo.effectlfoout(&mut lfol, &mut lfor, 0.0);
        // lfo *= depth * PI * 2.0f, computed as (lfo * 2pi) * depth
        lfol = lfol * (PI * 2.0) * self.depth;
        lfor = lfor * (PI * 2.0) * self.depth;
        let fb = self.fb;
        let clfol = ((lfol + self.phase).cos() * fb, (lfol + self.phase).sin() * fb);
        let clfor = ((lfor + self.phase).cos() * fb, (lfor + self.phase).sin() * fb);

        // (1 - fabsf(fb)) * smp * pangain is computed as
        // (pangain * (1 - |fb|)) * smp; out.real() * 10 * (fb + 0.1) as
        // out.real() * ((fb + 0.1) * 10)
        let inl = self.base.pangainL * (1.0 - fb.abs());
        let inr = self.base.pangainR * (1.0 - fb.abs());
        let outmul = (fb + 0.1) * 10.0;
        let lrcross = self.base.lrcross;

        let buffersize = self.base.buffersize.max(0) as usize;
        for i in 0..buffersize {
            let x = i as f32 / self.base.buffersize_f;
            let x1 = 1.0 - x;
            let k = self.oldk as usize;
            // left
            let tmp = (
                self.oldclfol.0 * x1 + x * clfol.0,
                self.oldclfol.1 * x1 + x * clfol.1,
            );
            let o = self.oldl[k];
            let out = (inl * smpl[i] + o.0 * tmp.0 - tmp.1 * o.1, tmp.1 * o.0 + o.1 * tmp.0);
            self.oldl[k] = out;
            let l = out.0 * outmul;

            // right
            let tmp = (
                self.oldclfor.0 * x1 + x * clfor.0,
                self.oldclfor.1 * x1 + x * clfor.1,
            );
            let o = self.oldr[k];
            let out = (inr * smpr[i] + tmp.0 * o.0 - tmp.1 * o.1, tmp.1 * o.0 + tmp.0 * o.1);
            self.oldr[k] = out;
            let r = out.0 * outmul;

            self.oldk += 1;
            if self.oldk >= self.Pdelay as i32 {
                self.oldk = 0;
            }
            // LRcross
            efxoutl[i] = l * (1.0 - lrcross) + r * lrcross;
            efxoutr[i] = r * (1.0 - lrcross) + l * lrcross;
        }

        self.oldclfol = clfol;
        self.oldclfor = clfor;
    }

    /// Cleanup the effect
    fn cleanup(&mut self) {
        self.oldl.fill((0.0, 0.0));
        self.oldr.fill((0.0, 0.0));
        self.oldk = 0;
    }
}
