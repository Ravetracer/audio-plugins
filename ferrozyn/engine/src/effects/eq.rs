//! `EQ` (`Effects/EQ.*`): up to eight cascaded analog filter bands.

use crate::dsp::AnalogFilter;
use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::globals::{MAX_EQ_BANDS, MAX_FILTER_STAGES};
use crate::time::AbsTime;

/// `ln(0.005)`
const LN_0_005: f32 = -5.298_317_4;
/// `ln(30)`
const LN_30: f32 = 3.401_197_4;
/// `20 / LOG_10`, folded from `rap2dB`.
const RAP2DB_K: f32 = 8.685_889;

const PRESET_SIZE: u32 = 1;
const NUM_PRESETS: u8 = 2;
static PRESETS: [[u8; PRESET_SIZE as usize]; NUM_PRESETS as usize] = [
    [67], // EQ 1
    [67], // EQ 2
];

/// One band: its parameters and the filters of both channels.
#[derive(Clone, Debug)]
pub struct Band {
    Ptype: u8,
    Pfreq: u8,
    Pgain: u8,
    Pq: u8,
    Pstages: u8,
    l: AnalogFilter,
    r: AnalogFilter,
}

impl Band {
    /// The band part of `EQ::changepar`: parameter `bp` (0..5) of this band.
    pub(crate) fn changepar(&mut self, bp: i32, value: u8) {
        let f = self;
        match bp {
            0 => {
                f.Ptype = value;
                if value > 9 {
                    f.Ptype = 0; // has to be changed if more filters will be added
                }
                if f.Ptype != 0 {
                    f.l.settype(value as i32 - 1);
                    f.r.settype(value as i32 - 1);
                }
            }
            1 => {
                f.Pfreq = value;
                let tmp = 600.0 * ((value as f32 - 64.0) * (1.0 / 64.0) * LN_30).exp();
                f.l.setfreq(tmp);
                f.r.setfreq(tmp);
            }
            2 => {
                f.Pgain = value;
                let tmp = (value as f32 - 64.0) * (30.0 / 64.0);
                f.l.setgain(tmp);
                f.r.setgain(tmp);
            }
            3 => {
                f.Pq = value;
                let tmp = ((value as f32 - 64.0) * (1.0 / 64.0) * LN_30).exp();
                f.l.setq(tmp);
                f.r.setq(tmp);
            }
            4 => {
                f.Pstages = value;
                if value as usize >= MAX_FILTER_STAGES {
                    f.Pstages = MAX_FILTER_STAGES as u8 - 1;
                }
                f.l.setstages(value as i32);
                f.r.setstages(value as i32);
            }
            _ => {}
        }
    }

    /// The band part of `EQ::getpar`.
    pub(crate) fn getpar(&self, bp: i32) -> u8 {
        match bp {
            0 => self.Ptype,
            1 => self.Pfreq,
            2 => self.Pgain,
            3 => self.Pq,
            4 => self.Pstages,
            _ => 0, // in case of bogus parameter number
        }
    }
}

#[derive(Clone, Debug)]
pub struct EQ {
    pub base: EffectBase,
    Pvolume: u8,
    filter: Vec<Band>,
}

impl EQ {
    pub fn new(pars: &EffectParams) -> Self {
        let (sr, bs) = (pars.srate, pars.bufsize);
        // Zyn leaves the band parameters unset until setpreset() below.
        let filter = (0..MAX_EQ_BANDS)
            .map(|_| Band {
                Ptype: 0,
                Pfreq: 0,
                Pgain: 0,
                Pq: 0,
                Pstages: 0,
                l: AnalogFilter::new(6, 1000.0, 1.0, 0, sr, bs),
                r: AnalogFilter::new(6, 1000.0, 1.0, 0, sr, bs),
            })
            .collect();
        let mut e = EQ { base: EffectBase::new(pars), Pvolume: 50, filter };
        e.setpreset(e.base.Ppreset);
        e.cleanup();
        e
    }

    /// `changepar` of parameter `bp` (0..5: type, frequency, gain, Q,
    /// stages) of band `band`, as the `filter#8/` ports write it.
    pub fn set_band(&mut self, band: usize, bp: i32, value: u8) {
        if let Some(b) = self.filter.get_mut(band) {
            b.changepar(bp, value);
        }
    }

    /// Band `i` (the `filter#8/` ports).
    pub(crate) fn band(&self, i: usize) -> &Band {
        &self.filter[i]
    }

    pub(crate) fn band_mut(&mut self, i: usize) -> &mut Band {
        &mut self.filter[i]
    }

    fn setvolume(&mut self, Pvolume_: u8) {
        self.Pvolume = Pvolume_;
        self.base.outvolume = ((1.0 - self.Pvolume as f32 * (1.0 / 127.0)) * LN_0_005).exp() * 10.0;
        self.base.volume = if !self.base.insertion { 1.0 } else { self.base.outvolume };
    }

    /// `getFilter(a, b)`: the biquad coefficients of every active band and
    /// stage, `a` feed back (with a leading 1), `b` feed forward. Both must
    /// hold `MAX_EQ_BANDS * MAX_FILTER_STAGES * 3` values.
    pub fn get_filter(&self, a: &mut [f32], b: &mut [f32]) {
        a[0] = 1.0;
        b[0] = 1.0;
        let mut off = 0;
        for f in &self.filter {
            if f.Ptype == 0 {
                continue;
            }
            let c = &f.l.coeff;
            let fb = [c.c[0], c.c[1], c.c[2]];
            let fa = [1.0, -c.d[1], -c.d[2]];
            for _ in 0..f.Pstages as usize + 1 {
                for k in 0..3 {
                    a[off] = fa[k];
                    b[off] = fb[k];
                    off += 1;
                }
            }
        }
    }
}

impl Effect for EQ {
    fn base(&self) -> &EffectBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut EffectBase {
        &mut self.base
    }

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8 {
        if npreset < NUM_PRESETS && npar < PRESET_SIZE {
            return PRESETS[npreset as usize][npar as usize];
        } else if (10..10 + MAX_EQ_BANDS as u32 * 5).contains(&npar) {
            const BP_PRESET: [u8; 5] = [0, 64, 64, 64, 0];
            return BP_PRESET[(npar % 5) as usize];
        }
        0
    }

    fn setpreset(&mut self, npreset: u8) {
        let npreset = if npreset >= NUM_PRESETS { NUM_PRESETS - 1 } else { npreset };
        for n in 0..128 {
            self.changepar(n, self.getpresetpar(npreset, n as u32));
        }
        self.base.Ppreset = npreset;
    }

    fn changepar(&mut self, npar: i32, value: u8) {
        if npar == 0 {
            self.setvolume(value);
        }
        if npar < 10 {
            return;
        }

        let nb = ((npar - 10) / 5) as usize; // number of the band (filter)
        if nb >= MAX_EQ_BANDS {
            return;
        }
        let bp = npar % 5; // band parameter
        self.filter[nb].changepar(bp, value);
    }

    fn getpar(&self, npar: i32) -> u8 {
        if npar == 0 {
            return self.Pvolume;
        }
        if npar < 10 {
            return 0;
        }
        let nb = ((npar - 10) / 5) as usize; // number of the band (filter)
        if nb >= MAX_EQ_BANDS {
            return 0;
        }
        self.filter[nb].getpar(npar % 5)
    }

    fn out(&mut self, smpl: &[f32], smpr: &[f32], efxoutl: &mut [f32], efxoutr: &mut [f32], _time: &AbsTime) {
        let n = self.base.buffersize as usize;
        let volume = self.base.volume;
        for i in 0..n {
            efxoutl[i] = smpl[i] * volume;
            efxoutr[i] = smpr[i] * volume;
        }

        for f in &mut self.filter {
            if f.Ptype == 0 {
                continue;
            }
            f.l.filterout(efxoutl);
            f.r.filterout(efxoutr);
        }
    }

    fn cleanup(&mut self) {
        for f in &mut self.filter {
            f.l.cleanup();
            f.r.cleanup();
        }
    }

    fn getfreqresponse(&self, freq: f32) -> f32 {
        let mut resp = 1.0f32;
        for f in &self.filter {
            if f.Ptype == 0 {
                continue;
            }
            resp *= f.l.H(freq);
        }
        (resp * self.base.outvolume).ln() * RAP2DB_K
    }
}
