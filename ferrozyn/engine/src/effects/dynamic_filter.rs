//! `DynamicFilter` (`Effects/DynamicFilter.*`): a filter swept by an LFO and
//! by the input's amplitude (wah-wah, auto-wah, vocal morph).
//!
//! The `FilterParams` belong to the `EffectMgr` in Zyn; here the effect owns
//! them (the `EffectMgr` hands its current ones to `new`) and exposes them
//! through `Effect::filterpars`, so the manager can load and edit them.

use crate::dsp::Filter;
use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::effects::effect_lfo::EffectLFO;
use crate::params::presets::dynfilter_0;
use crate::params::FilterParams;
use crate::time::AbsTime;

const PRESET_SIZE: usize = 10;
const NUM_PRESETS: u8 = 5;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS as usize] = [
    // WahWah
    [110, 64, 80, 0, 0, 64, 0,  90, 0, 60],
    // AutoWah
    [110, 64, 70, 0, 0, 80, 70, 0,  0, 60],
    // Sweep
    [100, 64, 30, 0, 0, 50, 80, 0,  0, 60],
    // VocalMorph1
    [110, 64, 80, 0, 0, 64, 0,  64, 0, 60],
    // VocalMorph2
    [127, 64, 50, 0, 0, 96, 64, 0,  0, 60],
];

#[derive(Clone, Debug)]
pub struct DynamicFilter {
    pub base: EffectBase,
    lfo: EffectLFO,
    /// Volume
    Pvolume: u8,
    /// the depth of the lfo
    Pdepth: u8,
    /// how the filter varies according to the input amplitude
    Pampsns: u8,
    /// if the filter freq is lowered if the input amplitude rises
    Pampsnsinv: u8,
    /// how smooth the input amplitude changes the filter
    Pampsmooth: u8,
    depth: f32,
    ampsns: f32,
    ampsmooth: f32,
    filterpars: FilterParams,
    filterl: Filter,
    filterr: Filter,
    /// mean squares
    ms1: f32,
    ms2: f32,
    ms3: f32,
    ms4: f32,
}

impl DynamicFilter {
    /// `DynamicFilter(pars)`: `filterpars` are the `EffectMgr`'s current
    /// filter parameters; unless `pars.filterprotect` is set, the preset
    /// overwrites them (`setpreset(Ppreset, filterprotect)`).
    pub fn new(pars: &EffectParams, filterpars: FilterParams) -> Self {
        let base = EffectBase::new(pars);
        let lfo = EffectLFO::new(pars.srate as f32, pars.bufsize as f32);
        // Zyn starts with null filters; reinitfilter() builds them below.
        let filterl = Filter::generate(&filterpars, pars.srate, pars.bufsize);
        let filterr = filterl.clone();
        let mut d = DynamicFilter {
            base,
            lfo,
            Pvolume: 110,
            Pdepth: 0,
            Pampsns: 90,
            Pampsnsinv: 0,
            Pampsmooth: 60,
            // Zyn leaves these unset until setpreset() below.
            depth: 0.0,
            ampsns: 0.0,
            ampsmooth: 0.0,
            filterpars,
            filterl,
            filterr,
            ms1: 0.0,
            ms2: 0.0,
            ms3: 0.0,
            ms4: 0.0,
        };
        d.setpreset_protect(d.base.Ppreset, pars.filterprotect);
        d.cleanup();
        d
    }

    /// `setpreset(npreset, protect)`: with `protect` the filter parameters
    /// are left alone.
    pub fn setpreset_protect(&mut self, npreset: u8, protect: bool) {
        let npreset = if npreset >= NUM_PRESETS { NUM_PRESETS - 1 } else { npreset };
        for n in 0..128 {
            self.changepar(n, self.getpresetpar(npreset, n as u32));
        }
        self.base.Ppreset = npreset;
        if !protect {
            self.setfilterpreset(npreset);
        }
    }

    fn setdepth(&mut self, Pdepth_: u8) {
        self.Pdepth = Pdepth_;
        let x = self.Pdepth as f32 * (1.0 / 127.0);
        self.depth = x * x;
    }

    fn setvolume(&mut self, Pvolume_: u8) {
        self.Pvolume = Pvolume_;
        self.base.outvolume = self.Pvolume as f32 * (1.0 / 127.0);
        if !self.base.insertion {
            self.base.volume = 1.0;
        } else {
            self.base.volume = self.base.outvolume;
        }
    }

    fn setampsns(&mut self, Pampsns_: u8) {
        self.Pampsns = Pampsns_;
        // powf(x, 2.5f) * 10.0f, as -ffast-math expands it
        let x = self.Pampsns as f32 * (1.0 / 127.0);
        self.ampsns = (x * x) * (x.sqrt() * 10.0);
        if self.Pampsnsinv != 0 {
            self.ampsns = -self.ampsns;
        }
        self.ampsmooth = (-(self.Pampsmooth as i32) as f32 * (10.0 / 127.0)).exp() * 0.99;
    }

    /// Rebuilds both filters from the filter parameters. Allocates (Zyn
    /// takes the filters from its realtime pool here).
    fn reinitfilter(&mut self) {
        let (sr, bs) = (self.base.samplerate, self.base.buffersize);
        self.filterl = Filter::generate(&self.filterpars, sr, bs);
        self.filterr = Filter::generate(&self.filterpars, sr, bs);
    }

    fn setfilterpreset(&mut self, npreset: u8) {
        let fp = &mut self.filterpars;
        fp.defaults();
        fp.update_loc(dynfilter_0 + npreset as i32);

        match npreset {
            0 => {
                fp.Pcategory = 0;
                fp.Ptype = 2;
                fp.basefreq = FilterParams::basefreqFromOldPreq(45);
                fp.baseq = FilterParams::baseqFromOldPq(64);
                fp.Pstages = 1;
                fp.gain = FilterParams::gainFromOldPgain(64);
            }
            1 => {
                fp.Pcategory = 2;
                fp.Ptype = 0;
                fp.basefreq = FilterParams::basefreqFromOldPreq(72);
                fp.baseq = FilterParams::baseqFromOldPq(64);
                fp.Pstages = 0;
                fp.gain = FilterParams::gainFromOldPgain(64);
            }
            2 => {
                fp.Pcategory = 0;
                fp.Ptype = 4;
                fp.basefreq = FilterParams::basefreqFromOldPreq(64);
                fp.baseq = FilterParams::baseqFromOldPq(64);
                fp.Pstages = 2;
                fp.gain = FilterParams::gainFromOldPgain(64);
            }
            3 => {
                fp.Pcategory = 1;
                fp.Ptype = 0;
                fp.basefreq = FilterParams::basefreqFromOldPreq(50);
                fp.baseq = FilterParams::baseqFromOldPq(70);
                fp.Pstages = 1;
                fp.gain = FilterParams::gainFromOldPgain(64);

                fp.Psequencesize = 2;
                // (freq, amp, q) of the first three formants
                const I: [(u8, u8, u8); 3] = [(34, 127, 64), (99, 122, 64), (108, 112, 64)];
                const A: [(u8, u8, u8); 3] = [(61, 127, 64), (71, 121, 64), (99, 117, 64)];
                for (v, fs) in [I, A].iter().enumerate() {
                    for (i, &(freq, amp, q)) in fs.iter().enumerate() {
                        let f = &mut fp.Pvowels[v].formants[i];
                        f.freq = freq;
                        f.amp = amp;
                        f.q = q;
                    }
                }
            }
            4 => {
                fp.Pcategory = 1;
                fp.Ptype = 0;
                fp.basefreq = FilterParams::basefreqFromOldPreq(64);
                fp.baseq = FilterParams::baseqFromOldPq(70);
                fp.Pstages = 1;
                fp.gain = FilterParams::gainFromOldPgain(64);

                fp.Psequencesize = 2;
                fp.Pnumformants = 2;
                fp.Pvowelclearness = 0;

                const V0: [(u8, u8, u8); 2] = [(70, 127, 64), (80, 122, 64)];
                const V1: [(u8, u8, u8); 2] = [(20, 127, 64), (100, 121, 64)];
                for (v, fs) in [V0, V1].iter().enumerate() {
                    for (i, &(freq, amp, q)) in fs.iter().enumerate() {
                        let f = &mut fp.Pvowels[v].formants[i];
                        f.freq = freq;
                        f.amp = amp;
                        f.q = q;
                    }
                }
            }
            _ => {}
        }
        self.reinitfilter();
    }
}

impl Effect for DynamicFilter {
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
                return v / 2;
            }
            return v;
        }
        0
    }

    fn setpreset(&mut self, npreset: u8) {
        self.setpreset_protect(npreset, false);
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
            7 => self.setampsns(value),
            8 => {
                self.Pampsnsinv = value;
                self.setampsns(self.Pampsns);
            }
            9 => {
                self.Pampsmooth = value;
                self.setampsns(self.Pampsns);
            }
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
            7 => self.Pampsns,
            8 => self.Pampsnsinv,
            9 => self.Pampsmooth,
            _ => 0,
        }
    }

    fn out(&mut self, smpl: &[f32], smpr: &[f32], efxoutl: &mut [f32], efxoutr: &mut [f32], _time: &AbsTime) {
        if self.filterpars.changed {
            self.filterpars.changed = false;
            self.cleanup();
        }

        let n = self.base.buffersize as usize;
        let (mut lfol, mut lfor) = (0.0f32, 0.0f32);
        self.lfo.effectlfoout(&mut lfol, &mut lfor, 0.0);
        // lfol *= depth * 5.0f, reassociated by -ffast-math
        lfol = lfol * 5.0 * self.depth;
        lfor = lfor * 5.0 * self.depth;
        let freq = self.filterpars.getfreq();
        let q = self.filterpars.getq();

        let ampsmooth = self.ampsmooth;
        // x * ampsmooth with x = (|l| + |r|) * 0.5, reassociated by -ffast-math
        let half_smooth = ampsmooth * 0.5;
        for i in 0..n {
            efxoutl[i] = smpl[i];
            efxoutr[i] = smpr[i];

            let sum = smpl[i].abs() + smpr[i].abs();
            // 1e-10 is a double: the sum is rounded to double and back.
            let ms = sum * half_smooth + (1.0 - ampsmooth) * self.ms1;
            self.ms1 = (ms as f64 + 1e-10) as f32;
        }

        let ampsmooth2 = ampsmooth.powf(0.2) * 0.3;
        self.ms2 = self.ms2 * (1.0 - ampsmooth2) + self.ms1 * ampsmooth2;
        self.ms3 = self.ms3 * (1.0 - ampsmooth2) + self.ms2 * ampsmooth2;
        self.ms4 = self.ms4 * (1.0 - ampsmooth2) + self.ms3 * ampsmooth2;
        let rms = self.ms4.sqrt() * self.ampsns;

        let frl = Filter::getrealfreq(freq + lfol + rms);
        let frr = Filter::getrealfreq(freq + lfor + rms);

        self.filterl.setfreq_and_q(frl, q);
        self.filterr.setfreq_and_q(frr, q);

        self.filterl.filterout(&mut efxoutl[..n]);
        self.filterr.filterout(&mut efxoutr[..n]);

        // panning
        let (pl, pr) = (self.base.pangainL, self.base.pangainR);
        for i in 0..n {
            efxoutl[i] *= pl;
            efxoutr[i] *= pr;
        }
    }

    fn cleanup(&mut self) {
        self.reinitfilter();
        self.ms1 = 0.0;
        self.ms2 = 0.0;
        self.ms3 = 0.0;
        self.ms4 = 0.0;
    }

    fn filterpars(&mut self) -> Option<&mut FilterParams> {
        Some(&mut self.filterpars)
    }

    fn filterpars_ref(&self) -> Option<&FilterParams> {
        Some(&self.filterpars)
    }
}
