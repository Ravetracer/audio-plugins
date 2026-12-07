//! `Reverb` (`Effects/Reverb.h`, `Effects/Reverb.cpp`): a Freeverb-style
//! reverberation (8 combs and 4 allpasses per channel) with an initial delay,
//! damping, low/high pass filters and, for type 2, a Unison stage that
//! smears the input ("Bandwidth").
//!
//! The arithmetic follows what the `-O3 -ffast-math` reference computes, which
//! differs from the source in a few places; each one is marked.

use crate::dsp::analog_filter::AnalogFilter;
use crate::dsp::unison::Unison;
use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::time::AbsTime;
use crate::util::{prng, INT32_MAX_FLOAT};

pub const REV_COMBS: usize = 8;
pub const REV_APS: usize = 4;

const PRESET_SIZE: usize = 13;
const NUM_PRESETS: usize = 13;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS] = [
    // Cathedral1
    [80,  64, 63,  24, 0,  0, 0, 85,  5,  83,  1, 64,  20],
    // Cathedral2
    [80,  64, 69,  35, 0,  0, 0, 127, 0,  71,  0, 64,  20],
    // Cathedral3
    [80,  64, 69,  24, 0,  0, 0, 127, 75, 78,  1, 85,  20],
    // Hall1
    [90,  64, 51,  10, 0,  0, 0, 127, 21, 78,  1, 64,  20],
    // Hall2
    [90,  64, 53,  20, 0,  0, 0, 127, 75, 71,  1, 64,  20],
    // Room1
    [100, 64, 33,  0,  0,  0, 0, 127, 0,  106, 0, 30,  20],
    // Room2
    [100, 64, 21,  26, 0,  0, 0, 62,  0,  77,  1, 45,  20],
    // Basement
    [110, 64, 14,  0,  0,  0, 0, 127, 5,  71,  0, 25,  20],
    // Tunnel
    [85,  80, 84,  20, 42, 0, 0, 51,  0,  78,  1, 105, 20],
    // Echoed1
    [95,  64, 26,  60, 71, 0, 0, 114, 0,  64,  1, 64,  20],
    // Echoed2
    [90,  64, 40,  88, 71, 0, 0, 114, 0,  88,  1, 64,  20],
    // VeryLong1
    [90,  64, 93,  15, 0,  0, 0, 114, 0,  77,  0, 95,  20],
    // VeryLong2
    [90,  64, 111, 30, 0,  0, 0, 114, 90, 74,  1, 80,  20],
];

/// `(int)(RND * c)`: the reference folds `1/INT32_MAX_FLOAT` and `c` into one
/// constant before multiplying.
#[inline]
fn rnd_times_int(c: f32) -> i32 {
    (prng() as f32 * ((1.0 / INT32_MAX_FLOAT) * c)) as i32
}

/// `expf` as glibc's libmvec computes it in `_ZGVbN4v_expf` (the SSE4.1
/// variant): the reference vectorises the feedback loop of `settime` and
/// calls that function, whose results differ from the scalar `expf` in the
/// last bits. This is its algorithm, operation for operation.
fn expf_libmvec_sse4(x: f32) -> f32 {
    if f32::from_bits(x.to_bits() & 0x7fff_ffff) > f32::from_bits(0x42ae_ac4f)
        || x.is_nan()
    {
        // out of the fast range: libmvec falls back to the scalar expf
        return x.exp();
    }
    let shifter = f32::from_bits(0x4b40_0000);
    let nshift = x * f32::from_bits(0x3fb8_aa3b) + shifter;
    let n = nshift - shifter;
    let mut r = x - n * f32::from_bits(0x3f31_7200);
    r -= n * f32::from_bits(0x35bf_be8e);
    let mut p = r * f32::from_bits(0x3c07_d9fe) + f32::from_bits(0x3d2b_8392);
    p = p * r + f32::from_bits(0x3e2a_acac);
    p = p * r + f32::from_bits(0x3eff_ff34);
    p = p * r + f32::from_bits(0x3f7f_fffe);
    let poly = r * p + 1.0;
    let scale = f32::from_bits(nshift.to_bits().wrapping_add(0x7f) << 23);
    scale * poly
}

pub struct Reverb {
    pub base: EffectBase,

    Pvolume: u8,
    /// duration
    Ptime: u8,
    /// initial delay
    Pidelay: u8,
    /// initial feedback
    Pidelayfb: u8,
    Plpf: u8,
    Phpf: u8,
    /// Low/HighFrequency Damping
    Plohidamp: u8,
    /// reverb type
    Ptype: u8,
    /// room size
    Proomsize: u8,
    /// bandwidth
    Pbandwidth: u8,

    /// 0=disable, 1=highdamp (lowpass), 2=lowdamp (highpass)
    lohidamptype: i32,
    idelaylen: i32,
    idelayk: i32,
    lohifb: f32,
    idelayfb: f32,
    roomsize: f32,
    /// used to "normalise" the volume according to the roomsize
    rs: f32,
    comblen: [i32; REV_COMBS * 2],
    aplen: [i32; REV_APS * 2],
    bandwidth: Option<Box<Unison>>,

    /// An empty buffer stands for Zyn's NULL.
    comb: [Vec<f32>; REV_COMBS * 2],
    combk: [i32; REV_COMBS * 2],
    combfb: [f32; REV_COMBS * 2],
    lpcomb: [f32; REV_COMBS * 2],
    ap: [Vec<f32>; REV_APS * 2],
    apk: [i32; REV_APS * 2],
    /// An empty buffer stands for Zyn's NULL.
    idelay: Vec<f32>,
    lpf: Option<Box<AnalogFilter>>,
    hpf: Option<Box<AnalogFilter>>,

    /// `inputbuf` of `out`, a stack array in Zyn.
    inputbuf: Vec<f32>,
}

impl Reverb {
    /// `Reverb(EffectParams)`. Draws 24 random numbers for the initial comb
    /// and allpass lengths, then whatever the preset's type needs.
    pub fn new(pars: &EffectParams) -> Self {
        let mut comblen = [0i32; REV_COMBS * 2];
        for c in comblen.iter_mut() {
            *c = 800 + rnd_times_int(1400.0);
        }
        let mut aplen = [0i32; REV_APS * 2];
        for a in aplen.iter_mut() {
            *a = 500 + rnd_times_int(500.0);
        }
        let mut r = Reverb {
            base: EffectBase::new(pars),
            Pvolume: 48,
            Ptime: 64,
            Pidelay: 40,
            Pidelayfb: 0,
            Plpf: 127,
            Phpf: 0,
            Plohidamp: 80,
            Ptype: 1,
            Proomsize: 64,
            Pbandwidth: 30,
            lohidamptype: 0,
            idelaylen: 0,
            idelayk: 0,
            lohifb: 0.0,
            idelayfb: 0.0,
            roomsize: 1.0,
            rs: 1.0,
            comblen,
            aplen,
            bandwidth: None,
            comb: Default::default(),
            combk: [0; REV_COMBS * 2],
            combfb: [-0.97; REV_COMBS * 2],
            lpcomb: [0.0; REV_COMBS * 2],
            ap: Default::default(),
            apk: [0; REV_APS * 2],
            idelay: Vec::new(),
            lpf: None,
            hpf: None,
            inputbuf: vec![0.0; pars.bufsize.max(0) as usize],
        };
        r.setpreset(r.base.Ppreset);
        r.cleanup(); // do not call this before the comb initialisation
        r
    }

    /// Process one channel; 0=left, 1=right
    fn processmono(&mut self, ch: usize, output: &mut [f32]) {
        let buffersize = self.base.buffersize.max(0) as usize;
        let inputbuf = &self.inputbuf;
        // todo: implement the high part from lohidamp
        for j in REV_COMBS * ch..REV_COMBS * (ch + 1) {
            let mut ck = self.combk[j];
            let comblength = self.comblen[j];
            let mut lpcombj = self.lpcomb[j];
            // fbout = comb * combfb * (1 - lohifb) + lpcomb * lohifb, with
            // the reference's association
            let fbmul = (1.0 - self.lohifb) * self.combfb[j];
            let comb = &mut self.comb[j];
            for i in 0..buffersize {
                let fbout = fbmul * comb[ck as usize] + self.lohifb * lpcombj;
                lpcombj = fbout;

                comb[ck as usize] = inputbuf[i] + fbout;
                output[i] += fbout;

                ck += 1;
                if ck >= comblength {
                    ck = 0;
                }
            }
            self.combk[j] = ck;
            self.lpcomb[j] = lpcombj;
        }

        for j in REV_APS * ch..REV_APS * (1 + ch) {
            let mut ak = self.apk[j];
            let aplength = self.aplen[j];
            let ap = &mut self.ap[j];
            for o in output.iter_mut().take(buffersize) {
                let tmp = ap[ak as usize];
                ap[ak as usize] = 0.7 * tmp + *o;
                *o = tmp - 0.7 * ap[ak as usize];
                ak += 1;
                if ak >= aplength {
                    ak = 0;
                }
            }
            self.apk[j] = ak;
        }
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
            if self.Pvolume == 0 {
                self.cleanup();
            }
        }
    }

    pub fn settime(&mut self, Ptime_: u8) {
        self.Ptime = Ptime_;
        // powf(60.0f, Ptime / 127.0f) - 0.97f
        let t = (self.Ptime as f32 * (1.0 / 127.0) * 4.094_344_6).exp() - 0.97;

        // -expf(comblen / samplerate_f * logf(0.001f) / t). The reference
        // vectorises this loop four combs at a time (libmvec's expf) and
        // associates the products differently for the first four combs.
        let inv_sr = 1.0 / self.base.samplerate_f;
        let inv_t = 1.0 / t;
        let ln_0_001 = -6.907_755_4_f32;
        for i in 0..REV_COMBS * 2 {
            let len = self.comblen[i] as f32;
            let arg = if i < 4 {
                (len * inv_sr) * (ln_0_001 * inv_t)
            } else {
                (len * inv_t) * (inv_sr * ln_0_001)
            };
            self.combfb[i] = -expf_libmvec_sse4(arg);
        }
        // the feedback is negative because it removes the DC
    }

    pub fn setlohidamp(&mut self, Plohidamp_: u8) {
        self.Plohidamp = if Plohidamp_ < 64 { 64 } else { Plohidamp_ };
        // remove this when the high part from lohidamp is added
        if self.Plohidamp == 64 {
            self.lohidamptype = 0;
            self.lohifb = 0.0;
        } else {
            if self.Plohidamp < 64 {
                self.lohidamptype = 1;
            }
            if self.Plohidamp > 64 {
                self.lohidamptype = 2;
            }
            let x = ((self.Plohidamp as i32 - 64) as f32 * (1.0 / 64.1)).abs();
            self.lohifb = x * x;
        }
    }

    pub fn setidelay(&mut self, Pidelay_: u8) {
        self.Pidelay = Pidelay_;
        // powf(50.0f * Pidelay / 127.0f, 2.0f) - 1.0f
        let x = self.Pidelay as f32 * (50.0 / 127.0);
        let delay = x * x - 1.0;
        let new_delay_len = (delay * (self.base.samplerate_f * 0.001)) as i32;
        if new_delay_len == self.idelaylen {
            return;
        }

        self.idelay = Vec::new();

        self.idelaylen = new_delay_len;
        if self.idelaylen > 1 {
            self.idelayk = 0;
            self.idelay = vec![0.0; self.idelaylen as usize];
        }
    }

    pub fn setidelayfb(&mut self, Pidelayfb_: u8) {
        self.Pidelayfb = Pidelayfb_;
        self.idelayfb = self.Pidelayfb as f32 * (1.0 / 128.0);
    }

    pub fn sethpf(&mut self, Phpf_: u8) {
        self.Phpf = Phpf_;
        if self.Phpf == 0 {
            // No HighPass
            self.hpf = None;
        } else {
            // expf(sqrtf(Phpf / 127.0f) * logf(10000.0f)) + 20.0f
            let fr = ((self.Phpf as f32 * (1.0 / 127.0)).sqrt() * 9.210_340_5).exp() + 20.0;
            match self.hpf.as_mut() {
                None => {
                    self.hpf = Some(Box::new(AnalogFilter::new(
                        3,
                        fr,
                        1.0,
                        0,
                        self.base.samplerate,
                        self.base.buffersize,
                    )))
                }
                Some(f) => f.setfreq(fr),
            }
        }
    }

    pub fn setlpf(&mut self, Plpf_: u8) {
        self.Plpf = Plpf_;
        if self.Plpf == 127 {
            // No LowPass
            self.lpf = None;
        } else {
            // expf(sqrtf(Plpf / 127.0f) * logf(25000.0f)) + 40.0f
            let fr = ((self.Plpf as f32 * (1.0 / 127.0)).sqrt() * 10.126_631).exp() + 40.0;
            match self.lpf.as_mut() {
                None => {
                    self.lpf = Some(Box::new(AnalogFilter::new(
                        2,
                        fr,
                        1.0,
                        0,
                        self.base.samplerate,
                        self.base.buffersize,
                    )))
                }
                Some(f) => f.setfreq(fr),
            }
        }
    }

    pub fn settype(&mut self, Ptype_: u8) {
        self.Ptype = Ptype_;
        const NUM_TYPES: usize = 3;
        const COMBTUNINGS: [[i32; REV_COMBS]; NUM_TYPES] = [
            // this is unused (for random)
            [0, 0, 0, 0, 0, 0, 0, 0],
            // Freeverb by Jezar at Dreampoint
            [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617],
            // duplicate of Freeverb by Jezar at Dreampoint
            [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617],
        ];
        const APTUNINGS: [[i32; REV_APS]; NUM_TYPES] = [
            // this is unused (for random)
            [0, 0, 0, 0],
            // Freeverb by Jezar at Dreampoint
            [225, 341, 441, 556],
            // duplicate of Freeverb by Jezar at Dreampoint
            [225, 341, 441, 556],
        ];

        if self.Ptype as usize >= NUM_TYPES {
            self.Ptype = (NUM_TYPES - 1) as u8;
        }

        // adjust the combs according to the samplerate
        let samplerate_adjust = (1.0 / 44100.0) * self.base.samplerate_f;
        for i in 0..REV_COMBS * 2 {
            let mut tmp = if self.Ptype == 0 {
                800.0 + rnd_times_int(1400.0) as f32
            } else {
                COMBTUNINGS[self.Ptype as usize][i % REV_COMBS] as f32
            };
            tmp *= self.roomsize;
            // Zyn quirk: `i > REV_COMBS`, so the first comb of the right
            // channel does not get the stereo spread.
            if i > REV_COMBS {
                tmp += 23.0;
            }
            tmp *= samplerate_adjust; // adjust the combs according to the samplerate
            if tmp < 10.0 {
                tmp = 10.0;
            }
            self.combk[i] = 0;
            self.lpcomb[i] = 0.0;
            if self.comblen[i] != tmp as i32 || self.comb[i].is_empty() {
                self.comblen[i] = tmp as i32;
                self.comb[i] = vec![0.0; self.comblen[i] as usize];
            }
        }

        for i in 0..REV_APS * 2 {
            let mut tmp = if self.Ptype == 0 {
                (500 + rnd_times_int(500.0)) as f32
            } else {
                APTUNINGS[self.Ptype as usize][i % REV_APS] as f32
            };
            tmp *= self.roomsize;
            // Zyn quirk: `i > REV_APS`, as for the combs.
            if i > REV_APS {
                tmp += 23.0;
            }
            tmp *= samplerate_adjust; // adjust the combs according to the samplerate
            if tmp < 10.0 {
                tmp = 10.0;
            }
            self.apk[i] = 0;
            if self.aplen[i] != tmp as i32 || self.ap[i].is_empty() {
                self.aplen[i] = tmp as i32;
                self.ap[i] = vec![0.0; self.aplen[i] as usize];
            }
        }
        self.bandwidth = None;
        if self.Ptype == 2 {
            // bandwidth
            // TODO the size of the unison buffer may be too small, though this
            // has not been verified yet.
            let mut u = Box::new(Unison::new(self.base.buffersize / 4 + 1, 2.0, self.base.samplerate_f));
            u.set_size(50);
            u.set_base_frequency(1.0);
            self.bandwidth = Some(u);
        }
        self.settime(self.Ptime);
        self.cleanup();
    }

    pub fn setroomsize(&mut self, Proomsize_: u8) {
        self.Proomsize = Proomsize_;
        if self.Proomsize == 0 {
            self.Proomsize = 64; // this is because the older versions consider roomsize=0
            self.roomsize = 1.0;
            self.rs = 1.0;
        } else {
            let mut r = (self.Proomsize as f32 - 64.0) * (1.0 / 64.0);
            if r > 0.0 {
                r += r;
            }
            // roomsize = powf(10.0f, r); rs = sqrtf(roomsize), which the
            // reference computes as powf(10.0f, r * 0.5f)
            self.roomsize = (2.302_585_1_f32 * r).exp();
            self.rs = (2.302_585_1_f32 * (r * 0.5)).exp();
        }
        self.settype(self.Ptype);
    }

    pub fn setbandwidth(&mut self, Pbandwidth_: u8) {
        self.Pbandwidth = Pbandwidth_;
        let v = self.Pbandwidth as f32 * (1.0 / 127.0);
        if let Some(b) = self.bandwidth.as_mut() {
            b.set_bandwidth(v * v * 200.0);
        }
    }
}

impl Effect for Reverb {
    fn base(&self) -> &EffectBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut EffectBase {
        &mut self.base
    }

    fn getpresetpar(&self, npreset: u8, npar: u32) -> u8 {
        if (npreset as usize) < NUM_PRESETS && (npar as usize) < PRESET_SIZE {
            if npar == 0 && self.base.insertion {
                // lower the volume if reverb is insertion effect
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
            2 => self.settime(value),
            3 => self.setidelay(value),
            4 => self.setidelayfb(value),
            // 5: setrdelay, 6: seterbalance (commented out in Zyn)
            7 => self.setlpf(value),
            8 => self.sethpf(value),
            9 => self.setlohidamp(value),
            10 => self.settype(value),
            11 => self.setroomsize(value),
            12 => self.setbandwidth(value),
            _ => {}
        }
    }

    fn getpar(&self, npar: i32) -> u8 {
        match npar {
            0 => self.Pvolume,
            1 => self.base.Ppanning as u8,
            2 => self.Ptime,
            3 => self.Pidelay,
            4 => self.Pidelayfb,
            7 => self.Plpf,
            8 => self.Phpf,
            9 => self.Plohidamp,
            10 => self.Ptype,
            11 => self.Proomsize,
            12 => self.Pbandwidth,
            _ => 0,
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
        if self.Pvolume == 0 && self.base.insertion {
            return;
        }
        let buffersize = self.base.buffersize.max(0) as usize;

        for i in 0..buffersize {
            self.inputbuf[i] = (smpl[i] + smpr[i]) * 0.5;
        }

        if !self.idelay.is_empty() {
            for i in 0..buffersize {
                // Initial delay r
                let k = self.idelayk as usize;
                let tmp = self.idelayfb * self.idelay[k] + self.inputbuf[i];
                self.inputbuf[i] = self.idelay[k];
                self.idelay[k] = tmp;
                self.idelayk += 1;
                if self.idelayk >= self.idelaylen {
                    self.idelayk = 0;
                }
            }
        }

        if let Some(b) = self.bandwidth.as_mut() {
            b.process(self.base.buffersize, &mut self.inputbuf, None);
        }

        if let Some(f) = self.lpf.as_mut() {
            f.filterout(&mut self.inputbuf);
        }
        if let Some(f) = self.hpf.as_mut() {
            f.filterout(&mut self.inputbuf);
        }

        // Zyn quirk: the combs add to whatever the output buffers hold; the
        // EffectMgr clears them before every call.
        self.processmono(0, efxoutl); // left
        self.processmono(1, efxoutr); // right

        // rs / REV_COMBS * pangain, associated as the reference does
        let mut lvol = self.base.pangainL * self.rs * 0.125;
        let mut rvol = self.rs * self.base.pangainR * 0.125;
        if self.base.insertion {
            lvol += lvol;
            rvol += rvol;
        }
        for i in 0..buffersize {
            efxoutl[i] *= lvol;
            efxoutr[i] *= rvol;
        }
    }

    /// Cleanup the effect
    fn cleanup(&mut self) {
        for i in 0..REV_COMBS * 2 {
            self.lpcomb[i] = 0.0;
            self.comb[i].fill(0.0);
        }

        for a in self.ap.iter_mut() {
            a.fill(0.0);
        }

        self.idelay.fill(0.0);
        if let Some(f) = self.hpf.as_mut() {
            f.cleanup();
        }
        if let Some(f) = self.lpf.as_mut() {
            f.cleanup();
        }
    }
}
