//! `Sympathetic` (`Effects/Sympathetic.*`): sympathetic string resonance,
//! a bank of comb filters tuned like a generic string set, a piano or a
//! guitar.

use crate::dsp::AnalogFilter;
use crate::effects::comb_filter_bank::CombFilterBank;
use crate::effects::distortion::{hpf_freq, level_from_plevel, lpf_freq, system_outvolume};
use crate::effects::effect::{Effect, EffectBase, EffectParams};
use crate::globals::NUM_SYMPATHETIC_STRINGS;
use crate::time::AbsTime;
use crate::util::limit;

/// Coefficients for calculating gainbwd from Pq:
/// `gainbwd = GAINBWD_OFFSET + Pq * GAINBWD_FACTOR`, designed for a gainbwd
/// range up to 1.0 at Pq == 127.
pub const GAINBWD_OFFSET: f32 = 0.873;
pub const GAINBWD_FACTOR: f32 = 0.001;

/// number of piano keys with single string
pub const NUM_SINGLE_STRINGS: u32 = 12;
/// number of piano keys with triple strings
pub const NUM_TRIPLE_STRINGS: u32 = 48;

/// frequencies of a guitar in standard e tuning
pub const GUITAR_FREQS: [f32; 6] = [82.4, 110.0, 146.8, 196.0, 246.9, 329.6];

const PRESET_SIZE: usize = 13;
const NUM_PRESETS: u8 = 5;
#[rustfmt::skip]
static PRESETS: [[u8; PRESET_SIZE]; NUM_PRESETS as usize] = [
    // Vol Pan Q Drive Lev Spr neg lp hp sz strings note
    // Generic
    [127, 64, 125, 5, 80, 10, 0, 127, 0, 3, 12, 57, 0],
    // Piano 12-String
    [100, 64, 125, 5, 80, 10, 0, 127, 0, 3, 12, 57, 0],
    // Piano 60-String
    [80,  64, 125, 5, 90, 5,  0, 127, 0, 1, 60, 33, 0],
    // Guitar 6-String
    [100, 64, 110, 20, 65, 0, 0, 127, 0, 1, 6,  52, 0],
    // Guitar 12-String
    [90,  64, 110, 20, 77, 10, 0, 127, 0, 2, 6, 52, 0],
];

/// `num / den` as the reference computes it where GCC vectorized the
/// division: `rcpps` and one Newton-Raphson step,
/// `num * ((r + r) - den * r * r)`. The `rcpps` approximation is the CPU's
/// own, so on x86-64 the same instruction is used; elsewhere this is a plain
/// division.
#[inline]
fn div_rcp_nr(num: f32, den: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
        // SAFETY: SSE is part of the x86-64 baseline.
        let r = unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(den))) };
        ((r + r) - (den * r) * r) * num
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        num / den
    }
}

#[derive(Clone, Debug)]
pub struct Sympathetic {
    pub base: EffectBase,
    /// Volume or E/R
    Pvolume: u8,
    /// the input amplification
    Pdrive: u8,
    /// the output amplification
    Plevel: u8,
    /// Distortion type (unused)
    #[allow(dead_code)]
    Ptype: u8,
    /// if the input is negated
    Pnegate: u8,
    /// lowpass filter
    Plpf: u8,
    /// highpass filter
    Phpf: u8,
    /// 0=mono, 1=stereo
    Pstereo: u8,
    /// 0=0.95 ... 127=1.05
    Pq: u8,
    /// number of unison strings
    Punison_size: u8,
    Punison_frequency_spread: u8,
    /// number of strings
    Pstrings: u8,
    /// midi note of lowest string
    Pbasenote: u8,

    baseFreq: f32,

    lpfl: AnalogFilter,
    lpfr: AnalogFilter,
    hpfl: AnalogFilter,
    hpfr: AnalogFilter,

    filterBank: CombFilterBank,

    /// `freqs[NUM_SYMPATHETIC_STRINGS]`: only the `freqs#88` port reads and
    /// writes it; the strings are tuned through the filter bank's delays.
    pub freqs: [f32; NUM_SYMPATHETIC_STRINGS],
}

impl Sympathetic {
    pub fn new(pars: &EffectParams) -> Self {
        let (sr, bs) = (pars.srate, pars.bufsize);
        let mut s = Sympathetic {
            base: EffectBase::new(pars),
            Pvolume: 127,
            Pdrive: 65,
            Plevel: 65,
            Ptype: 0,
            Pnegate: 0,
            Plpf: 127,
            Phpf: 0,
            Pstereo: 0,
            Pq: 65,
            Punison_size: 1,
            Punison_frequency_spread: 30,
            Pstrings: 12,
            Pbasenote: 57,
            baseFreq: 220.0,
            lpfl: AnalogFilter::new(2, 22000.0, 1.0, 0, sr, bs),
            lpfr: AnalogFilter::new(2, 22000.0, 1.0, 0, sr, bs),
            hpfl: AnalogFilter::new(3, 20.0, 1.0, 0, sr, bs),
            hpfr: AnalogFilter::new(3, 20.0, 1.0, 0, sr, bs),
            // precalc gainbwd_init = GAINBWD_OFFSET + GAINBWD_FACTOR * Pq
            // 0.873f + 0.001f * 65 = 0.873f + 0.065f = 0.938f
            filterBank: CombFilterBank::new(sr, bs, 0.938),
            // left uninitialised in Zyn
            freqs: [0.0; NUM_SYMPATHETIC_STRINGS],
        };
        s.setpreset(s.base.Ppreset);
        s.calc_freqs(); // sets freqs
        s.cleanup();
        s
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

    fn calc_freqs(&mut self) {
        match self.base.Ppreset {
            0 => self.calc_freqs_generic(),
            1 | 2 => self.calc_freqs_piano(),
            3 | 4 => self.calc_freqs_guitar(),
            _ => {}
        }
    }

    /// `powf(2, unison_spread_semicent * 0.5 / 1200)`, with
    /// `unison_spread_semicent = powf(spread / 63.5, 2) * 25`, as the
    /// reference folds it.
    fn unison_real_spread_up(&self) -> f32 {
        let x = self.Punison_frequency_spread as f32 * (1.0 / 63.5);
        ((x * x) * (25.0 * 0.5 / 1200.0)).exp2()
    }

    /// The reference vectorizes parts of this loop; the divisions it turned
    /// into `rcpps` plus a Newton-Raphson step go through `div_rcp_nr`.
    fn calc_freqs_generic(&mut self) {
        let size = self.Punison_size as u32;
        let n = size * self.Pstrings as u32;
        let sr = self.base.samplerate as f32;
        let bf = self.baseFreq;
        let up = self.unison_real_spread_up();
        let d = &mut self.filterBank.delays;
        if n != 0 {
            if size <= 1 {
                let mut i = 0u32;
                while i < n {
                    let centerFreq = (i as f32 * (1.0 / 36.0)).exp2() * bf;
                    d[i as usize] = sr / centerFreq;
                    i += size;
                }
            } else {
                let down = 1.0 / up;
                let mut i = 0u32;
                while i < n {
                    let centerFreq = (i as f32 * (1.0 / 36.0)).exp2() * bf;
                    let iu = i as usize;
                    d[iu] = div_rcp_nr(sr, centerFreq);
                    d[iu + 1] = div_rcp_nr(sr, centerFreq * up);
                    if size > 2 {
                        d[iu + 2] = sr / (centerFreq * down);
                    }
                    i += size;
                }
            }
        }
        self.filterBank.set_strings(self.Pstrings as u32 * size, bf);
    }

    fn calc_freqs_piano(&mut self) {
        let up = self.unison_real_spread_up();
        let down = 1.0 / up;
        let size = self.Punison_size as u32;
        let n = size * self.Pstrings as u32;
        let sr = self.base.samplerate as f32;
        let bf = self.baseFreq;
        // Zyn quirk: unsigned arithmetic; with fewer than 48 strings this
        // wraps and no string gets a third unison string.
        let triple_from = (self.Pstrings as u32).wrapping_sub(NUM_TRIPLE_STRINGS);
        let d = &mut self.filterBank.delays;
        let mut i = 0u32;
        while i < n {
            // Zyn quirk: the pitch steps by the string index times the unison
            // size, in thirds of a semitone.
            let centerFreq = (i as f32 * (1.0 / 36.0)).exp2() * bf;
            let stringchoir_size = if i > NUM_SINGLE_STRINGS {
                if i > triple_from { 3 } else { 2 }
            } else {
                1
            };
            let iu = i as usize;
            d[iu] = sr / centerFreq;
            d[iu + 1] = if stringchoir_size > 1 { sr / (up * centerFreq) } else { 0.0 };
            d[iu + 2] = if stringchoir_size > 2 { sr / (centerFreq * down) } else { 0.0 };
            i += size;
        }
        self.filterBank.set_strings(self.Pstrings as u32 * size, bf);
    }

    fn calc_freqs_guitar(&mut self) {
        let size = self.Punison_size as i32;
        let sr = self.base.samplerate as f32;
        let up = self.unison_real_spread_up();
        let d = &mut self.filterBank.delays;
        if size == 1 {
            d[0] = (1.0 / 82.4) * sr;
            for i in 1..6 {
                d[i] = sr / GUITAR_FREQS[i];
            }
        } else if size > 1 {
            // sr / GUITAR_FREQS[0] and sr / (82.4 * up), as the reference
            // computes them.
            let d0 = (1.0 / 82.4) * sr;
            d[0] = d0;
            d[1] = d0 / up;
            let mut i = size;
            while i < 6 * size {
                let f = GUITAR_FREQS[(i / size) as usize];
                d[i as usize] = div_rcp_nr(sr, f);
                d[i as usize + 1] = div_rcp_nr(sr, f * up);
                i += size;
            }
        }
        self.filterBank.set_strings(self.Pstrings as u32 * size as u32, GUITAR_FREQS[0]);
    }
}

impl Effect for Sympathetic {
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

        self.calc_freqs();
        self.cleanup();
    }

    fn changepar(&mut self, npar: i32, value: u8) {
        match npar {
            0 => self.setvolume(value),
            1 => self.base.setpanning(value as i8),
            2 => {
                self.Pq = value;
                self.filterBank.gainbwd = GAINBWD_OFFSET + self.Pq as f32 * GAINBWD_FACTOR;
            }
            3 => {
                self.Pdrive = value;
                self.filterBank.inputgain = self.Pdrive as f32 * (1.0 / 65.0);
            }
            4 => {
                self.Plevel = value;
                self.filterBank.outgain = self.Plevel as f32 * (1.0 / 65.0);
            }
            5 => {
                if self.Punison_frequency_spread != value {
                    self.Punison_frequency_spread = value;
                    self.calc_freqs();
                }
            }
            6 => self.Pnegate = value.min(1),
            7 => self.setlpf(value),
            8 => self.sethpf(value),
            9 => {
                let lim = limit(value, 1, 3);
                if self.Punison_size != lim {
                    self.Punison_size = lim;
                    if self.Punison_size > 2 {
                        self.base.Ppreset = 0;
                    }
                    self.calc_freqs();
                }
            }
            10 => {
                let lim = limit(value, 0, 76);
                if self.Pstrings != lim {
                    self.Pstrings = lim;
                    if self.Pstrings > 6 {
                        self.base.Ppreset = 0;
                    }
                    self.calc_freqs();
                }
            }
            11 if self.Pbasenote != value => {
                self.Pbasenote = value;
                self.baseFreq = ((self.Pbasenote as f32 - 69.0) * (1.0 / 12.0)).exp2() * 440.0;
                self.calc_freqs();
            }
            _ => {}
        }
    }

    fn getpar(&self, npar: i32) -> u8 {
        match npar {
            0 => self.Pvolume,
            1 => self.base.Ppanning as u8,
            2 => self.Pq,
            3 => self.Pdrive,
            4 => self.Plevel,
            5 => self.Punison_frequency_spread,
            6 => self.Pnegate,
            7 => self.Plpf,
            8 => self.Phpf,
            9 => self.Punison_size,
            10 => self.Pstrings,
            11 => self.Pbasenote,
            _ => 0, // in case of bogus parameter number
        }
    }

    fn out(&mut self, smpl: &[f32], smpr: &[f32], efxoutl: &mut [f32], efxoutr: &mut [f32], _time: &AbsTime) {
        let n = self.base.buffersize as usize;
        let (efxoutl, efxoutr) = (&mut efxoutl[..n], &mut efxoutr[..n]);
        let mut inputvol = ((self.Pdrive as f32 - 65.0) * (1.0 / 128.0)).exp2() * 0.5;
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

        // Zyn quirk: in stereo both channels go through the same strings,
        // one after the other.
        self.filterBank.filterout(efxoutl);
        if self.Pstereo != 0 {
            self.filterBank.filterout(efxoutr);
        }

        self.applyfilters(efxoutl, efxoutr);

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
