//! `PADnoteParameters` (`Params/PADnoteParameters.*`): the parameters of the
//! PADsynth and the generator of its sample tables.
//!
//! Every division by a constant is written as a multiplication by its
//! reciprocal and `powf` is written as GCC rewrites it under `-ffast-math`
//! (see `crate::fastmath`); the forms here were read off the reference
//! object, so the harmonic profile and the harmonic positions match the
//! reference bit for bit.
//!
//! # Sample generation and the random generator
//!
//! `sampleGenerator` draws one random phase per spectrum bin from the shared
//! generator, and `OscilGen::get` reseeds that generator while it runs. The
//! reference runs the samples on `hardware_concurrency()` threads that all
//! read and write the one global generator without synchronisation, so a
//! multi-threaded load in the reference is not deterministic: the phases
//! depend on how the threads interleave. Its single-threaded path (taken on
//! Windows, or with `max_threads == 1`) is deterministic, and that is the
//! order reproduced here: sample 0, 1, 2, ... one after the other, each one
//! first drawing inside `OscilGen::get` and then drawing its phases.

// Index loops mirror the C++ line by line.
#![allow(clippy::needless_range_loop, clippy::excessive_precision)]

use crate::fft::{FftT, FftWrapper};
use crate::globals::{FADEIN_ADJUSTMENT_SCALE, PAD_MAX_SAMPLES, SynthT};
use crate::params::envelope_params::EnvelopeParams;
use crate::params::filter_params::FilterParams;
use crate::params::lfo_params::LFOParams;
use crate::params::presets::*;
use crate::synth::oscil_gen::OscilGen;
use crate::synth::resonance::Resonance;
use crate::time::AbsTime;
use crate::util::prng;
use crate::xml::XmlWrapper;

/// `enum class pad_mode`. Kept as the raw byte: `getfromXML` casts whatever
/// the file holds into the enum, and the generator only compares it with
/// `bandwidth` and `continous`.
#[allow(non_snake_case)]
pub mod pad_mode {
    pub const bandwidth: u8 = 0;
    pub const discrete: u8 = 1;
    pub const continous: u8 = 2;
}

/// The size of the harmonic profile `sampleGenerator` computes.
pub const PROFILE_SIZE: usize = 512;

/// The samples after the end of a table that repeat its start, for the
/// linear and cubic interpolation.
pub const PAD_EXTRA_SAMPLES: usize = 5;

/// `Php.base`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhpBase {
    pub r#type: u8,
    pub par1: u8,
}

/// `Php.modulator`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhpModulator {
    pub par1: u8,
    pub freq: u8,
}

/// `Php.amp`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhpAmp {
    pub mode: u8,
    pub r#type: u8,
    pub par1: u8,
    pub par2: u8,
}

/// `Php`: the harmonic profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Php {
    /// base function
    pub base: PhpBase,
    /// frequency multiplier of the distribution
    pub freqmult: u8,
    /// the modulator of the distribution
    pub modulator: PhpModulator,
    /// the width of the resulting function after the modulation
    pub width: u8,
    /// the amplitude multiplier of the harmonic profile
    pub amp: PhpAmp,
    /// if the scale of the harmonic profile is computed automatically
    pub autoscale: bool,
    /// what part of the base function is used to make the distribution
    pub onehalf: u8,
}

/// `Phrpos`: where the harmonics are positioned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Phrpos {
    pub r#type: u8,
    /// 0..255
    pub par1: u8,
    pub par2: u8,
    pub par3: u8,
}

/// `Pquality`: how many samples, and how long.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pquality {
    pub samplesize: u8,
    pub basenote: u8,
    pub oct: u8,
    pub smpoct: u8,
}

/// `PADnoteParameters::Sample`. `smp` holds `size + 5` values (the last five
/// repeat the first five) or is `None` where the C++ holds a null pointer.
#[derive(Clone, Debug)]
pub struct Sample {
    pub size: i32,
    pub basefreq: f32,
    pub smp: Option<Vec<f32>>,
}

impl Default for Sample {
    /// The state `deletesample` leaves behind.
    fn default() -> Self {
        Sample { size: 0, basefreq: 440.0, smp: None }
    }
}

#[derive(Clone)]
pub struct PADnoteParameters {
    /// One of [`pad_mode`].
    pub Pmode: u8,
    pub Php: Php,

    /// the values are from 0 to 1000
    pub Pbandwidth: u32,
    /// how the bandwidth is increased according to the harmonic's frequency
    pub Pbwscale: u8,

    pub Phrpos: Phrpos,
    pub Pquality: Pquality,

    pub Pfixedfreq: bool,
    /// Equal temperate (used only if `Pfixedfreq` is enabled). 0: the
    /// frequency is fixed (to 440 Hz); 64: 1 MIDI halftone -> 1 frequency
    /// halftone.
    pub PfixedfreqET: u8,
    pub PBendAdjust: u8,
    pub POffsetHz: u8,
    /// fine detune
    pub PDetune: u16,
    /// coarse detune + octave
    pub PCoarseDetune: u16,
    /// detune type
    pub PDetuneType: u8,

    pub FreqEnvelope: Box<EnvelopeParams>,
    pub FreqLfo: Box<LFOParams>,

    pub PStereo: bool,
    /// 0 random, 1 left, 64 center, 127 right
    pub PPanning: u8,
    pub PVolume: u8,
    pub PAmpVelocityScaleFunction: u8,
    pub AmpEnvelope: Box<EnvelopeParams>,
    pub AmpLfo: Box<LFOParams>,

    /// Adjustment factor for anti-pop fadein
    pub Fadein_adjustment: u8,

    pub PPunchStrength: u8,
    pub PPunchTime: u8,
    pub PPunchStretch: u8,
    pub PPunchVelocitySensing: u8,

    pub GlobalFilter: Box<FilterParams>,
    pub PFilterVelocityScale: u8,
    pub PFilterVelocityScaleFunction: u8,
    pub FilterEnvelope: Box<EnvelopeParams>,
    pub FilterLfo: Box<LFOParams>,

    pub oscilgen: Box<OscilGen>,
    pub resonance: Box<Resonance>,

    pub sample: Vec<Sample>,

    pub last_update_timestamp: i64,

    synth: SynthT,
}

impl PADnoteParameters {
    /// The constructor: builds the sub-objects in the C++ order (the
    /// filter parameters draw from the random generator), then `defaults()`.
    pub fn new(synth: &SynthT) -> Self {
        let resonance = Box::new(Resonance::new());
        let mut oscilgen = Box::new(OscilGen::new(synth));
        oscilgen.ADvsPAD = true;

        let mut FreqEnvelope = Box::new(EnvelopeParams::new(0, false));
        FreqEnvelope.init(ad_global_freq);
        let FreqLfo = Box::new(LFOParams::new_loc(ad_global_freq));

        let mut AmpEnvelope = Box::new(EnvelopeParams::new(64, true));
        AmpEnvelope.init(ad_global_amp);
        let AmpLfo = Box::new(LFOParams::new_loc(ad_global_amp));

        let GlobalFilter = Box::new(FilterParams::new(ad_global_filter));
        let mut FilterEnvelope = Box::new(EnvelopeParams::new(0, true));
        FilterEnvelope.init(ad_global_filter);
        let FilterLfo = Box::new(LFOParams::new_loc(ad_global_filter));

        let mut p = PADnoteParameters {
            Pmode: pad_mode::bandwidth,
            Php: Php::default(),
            Pbandwidth: 0,
            Pbwscale: 0,
            Phrpos: Phrpos::default(),
            Pquality: Pquality::default(),
            Pfixedfreq: false,
            PfixedfreqET: 0,
            PBendAdjust: 0,
            POffsetHz: 0,
            PDetune: 0,
            PCoarseDetune: 0,
            PDetuneType: 0,
            FreqEnvelope,
            FreqLfo,
            PStereo: true,
            PPanning: 0,
            PVolume: 0,
            PAmpVelocityScaleFunction: 0,
            AmpEnvelope,
            AmpLfo,
            Fadein_adjustment: 0,
            PPunchStrength: 0,
            PPunchTime: 0,
            PPunchStretch: 0,
            PPunchVelocitySensing: 0,
            GlobalFilter,
            PFilterVelocityScale: 0,
            PFilterVelocityScaleFunction: 0,
            FilterEnvelope,
            FilterLfo,
            oscilgen,
            resonance,
            sample: (0..PAD_MAX_SAMPLES).map(|_| Sample::default()).collect(),
            last_update_timestamp: 0,
            synth: synth.clone(),
        };
        p.defaults();
        p
    }

    pub fn defaults(&mut self) {
        self.Pmode = pad_mode::bandwidth;
        self.Php.base.r#type = 0;
        self.Php.base.par1 = 80;
        self.Php.freqmult = 0;
        self.Php.modulator.par1 = 0;
        self.Php.modulator.freq = 30;
        self.Php.width = 127;
        self.Php.amp.r#type = 0;
        self.Php.amp.mode = 0;
        self.Php.amp.par1 = 80;
        self.Php.amp.par2 = 64;
        self.Php.autoscale = true;
        self.Php.onehalf = 0;

        self.setPbandwidth(500);
        self.Pbwscale = 0;

        self.resonance.defaults();
        self.oscilgen.defaults();

        self.Phrpos = Phrpos::default();

        self.Pquality.samplesize = 3;
        self.Pquality.basenote = 4;
        self.Pquality.oct = 3;
        self.Pquality.smpoct = 2;

        self.PStereo = true; // stereo
        // Frequency Global Parameters
        self.Pfixedfreq = false;
        self.PfixedfreqET = 0;
        self.PBendAdjust = 88; // 64 + 24
        self.POffsetHz = 64;
        self.PDetune = 8192; // zero
        self.PCoarseDetune = 0;
        self.PDetuneType = 1;
        self.FreqEnvelope.defaults();
        self.FreqLfo.defaults();

        // Amplitude Global Parameters
        self.PVolume = 90;
        self.PPanning = 64; // center
        self.PAmpVelocityScaleFunction = 64;
        self.AmpEnvelope.defaults();
        self.AmpLfo.defaults();
        self.Fadein_adjustment = FADEIN_ADJUSTMENT_SCALE as u8;
        self.PPunchStrength = 0;
        self.PPunchTime = 60;
        self.PPunchStretch = 64;
        self.PPunchVelocitySensing = 72;

        // Filter Global Parameters
        self.PFilterVelocityScale = 0;
        self.PFilterVelocityScaleFunction = 64;
        self.GlobalFilter.defaults();
        self.FilterEnvelope.defaults();
        self.FilterLfo.defaults();

        self.deletesamples();
    }

    pub fn deletesample(&mut self, n: i32) {
        if n < 0 || n >= PAD_MAX_SAMPLES as i32 {
            return;
        }
        self.sample[n as usize] = Sample::default();
    }

    pub fn deletesamples(&mut self) {
        for i in 0..PAD_MAX_SAMPLES as i32 {
            self.deletesample(i);
        }
    }

    /// The `sample#` port: installs a generated table (what MiddleWare
    /// sends the realtime side) and returns the one it replaces.
    pub fn install_sample(&mut self, n: usize, smp: Sample) -> Sample {
        std::mem::replace(&mut self.sample[n], smp)
    }

    /// `rChangeCb` of the realtime ports.
    pub fn param_changed(&mut self, time: Option<&AbsTime>) {
        if let Some(t) = time {
            self.last_update_timestamp = t.time();
        }
    }

    /// The `octave` port's setter.
    pub fn set_octave(&mut self, mut k: i32) {
        if k < 0 {
            k += 16;
        }
        self.PCoarseDetune = (k * 1024 + self.PCoarseDetune as i32 % 1024) as u16;
    }

    /// The `octave` port's getter.
    pub fn get_octave(&self) -> i32 {
        let mut k = self.PCoarseDetune as i32 / 1024;
        if k >= 8 {
            k -= 16;
        }
        k
    }

    /// The `coarsedetune` port's setter.
    pub fn set_coarsedetune(&mut self, mut k: i32) {
        if k < 0 {
            k += 1024;
        }
        self.PCoarseDetune = (k + (self.PCoarseDetune as i32 / 1024) * 1024) as u16;
    }

    /// The `coarsedetune` port's getter.
    pub fn get_coarsedetune(&self) -> i32 {
        let mut k = self.PCoarseDetune as i32 % 1024;
        if k >= 512 {
            k -= 1024;
        }
        k
    }

    /// Get the harmonic profile (i.e. the frequency distribution of a
    /// single harmonic) into `smp[..size]`; returns the estimated perceived
    /// bandwidth relative to the profile's width.
    pub fn getprofile(&self, smp: &mut [f32], size: i32) -> f32 {
        let usize_ = size as usize;
        for v in smp[..usize_].iter_mut() {
            *v = 0.0;
        }
        let supersample = 16;
        let php = &self.Php;
        let basepar_log2 = (1.0 - php.base.par1 as f32 * (1.0 / 127.0)) * 12.0;
        let basepar = basepar_log2.exp2();
        // sqrtf(basepar), folded into the exponent
        let sqrtbasepar = (basepar_log2 * 0.5).exp2();
        let freqmult = ((php.freqmult as f32 * (5.0 / 127.0)).exp2() + 0.000001).floor();

        let modfreq = ((php.modulator.freq as f32 * (5.0 / 127.0)).exp2() + 0.000001).floor();
        // powf(par1 / 127, 4) * 5 / sqrtf(modfreq): the division is rsqrtss
        // with one Newton step
        let m = php.modulator.par1 as f32 * (1.0 / 127.0);
        let m2 = m * m;
        let modpar1 = rsqrt_newton(modfreq) * 5.0 * (m2 * m2);
        let a1 = php.amp.par1 as f32 * (1.0 / 127.0);
        let amppar1 = (a1 * a1 * 10.0).exp2() - 0.999;
        let amppar2 = (1.0 - php.amp.par2 as f32 * (1.0 / 127.0)) * 0.998 + 0.001;
        let w = 150.0 / (php.width as f32 + 22.0);
        let width = w * w;

        // loop invariants as the reference hoists them
        let step = 0.0625 / size as f32;
        let mfpi = modfreq * 3.1415926;
        let amp3k = amppar1 + amppar1 + 0.8;
        let amp1k = amppar1 * 10.0;
        let amp2k = (amppar1 * 4.0 + 1.0).sqrt();
        let a2_2 = amppar2 * amppar2;
        let amp_floor = a2_2 * a2_2 * 20.0 + 0.0001;

        for i in 0..size * supersample {
            let mut makezero = false;
            let x0 = i as f32 * step;

            // do the sizing (width)
            let y = (x0 - 0.5) * width;
            let mut x;
            if y < -0.5 {
                x = 0.0;
                makezero = true;
            } else if y > 0.5 {
                x = 1.0;
                makezero = true;
            } else {
                x = y + 0.5;
            }

            // compute the full profile or one half
            match php.onehalf {
                1 => x = (x + 1.0) * 0.5,
                2 => x *= 0.5,
                _ => {}
            }

            let x_before_freq_mult = x;

            // do the frequency multiplier and the modulation of the profile
            x = (x_before_freq_mult * mfpi).sin() * modpar1 + freqmult * x_before_freq_mult;
            let fm = (x + 1000.0) % 1.0;
            x = (fm + fm) - 1.0;

            // this is the base function of the profile; -x is (1 - 2 fm)
            let mut f = match php.base.r#type {
                1 => {
                    let f = ((1.0 - (fm + fm)) * (x * basepar)).exp();
                    if f < 0.4 { 0.0 } else { 1.0 }
                }
                2 => (-(sqrtbasepar * x.abs())).exp(),
                _ => ((1.0 - (fm + fm)) * (x * basepar)).exp(),
            };
            if makezero {
                f = 0.0;
            }

            let origx = (x0 + x0) - 1.0;

            // compute the amplitude multiplier
            let amp = match php.amp.r#type {
                1 => ((1.0 - (x0 + x0)) * (origx * amp1k)).exp(),
                2 => ((origx * 3.1415926 * amp2k).cos() + 1.0) * 0.5,
                3 => {
                    let t = origx * amp3k;
                    let t2 = t * t;
                    let t7 = (t2 * t2) * (t * t2);
                    1.0 / (1.0 + t7 * t7)
                }
                _ => 1.0,
            };

            // apply the amplitude multiplier
            let mut finalsmp = f;
            if php.amp.r#type != 0 {
                match php.amp.mode {
                    0 => finalsmp = f * amppar2 + (1.0 - amppar2) * amp,
                    1 => finalsmp = f * (amp * (1.0 - amppar2) + amppar2),
                    2 => finalsmp = f / (amp + amp_floor),
                    3 => finalsmp = amp / (amp_floor + f),
                    _ => {}
                }
            }

            smp[(i / supersample) as usize] += finalsmp * 0.0625;
        }

        // normalize the profile (make the max. to be equal to 1.0f)
        let mut max = 0.0f32;
        for i in 0..usize_ {
            if smp[i] < 0.0 {
                smp[i] = 0.0;
            }
            if smp[i] > max {
                max = smp[i];
            }
        }
        if max < 0.00001 {
            max = 1.0;
        }
        let imax = 1.0 / max;
        for i in 0..usize_ {
            smp[i] *= imax;
        }

        if !php.autoscale {
            return 0.5;
        }

        // compute the estimated perceived bandwidth
        let mut sum = 0.0f32;
        let mut i = 0;
        while i < size / 2 - 2 {
            let a = smp[(size - i - 1) as usize];
            let b = smp[i as usize];
            sum += a * a + b * b;
            if sum >= 4.0 {
                break;
            }
            i += 1;
        }

        1.0 - (2 * i) as f32 / size as f32
    }

    /// Compute the real bandwidth in cents and return it. Also sets the
    /// bandwidth parameter (the `Pbandwidth` port).
    pub fn setPbandwidth(&mut self, Pbandwidth: i32) -> f32 {
        self.Pbandwidth = Pbandwidth as u32;
        bandwidth_cents(Pbandwidth)
    }

    /// Get the harmonic (overtone) position.
    pub fn getNhr(&self, n: i32) -> f32 {
        let hp = &self.Phrpos;
        let p1raw = hp.par1 as f32 * (1.0 / 255.0);
        let par1_log10 = (p1raw - 1.0) * 3.0;
        let par1 = (2.3025851_f32 * par1_log10).exp();
        let par2 = hp.par2 as f32 * (1.0 / 255.0);

        let nf = n as f32;
        let n0 = nf - 1.0;
        let result = match hp.r#type {
            1 => {
                let thresh = (par2 * par2 * 100.0) as i32 + 1;
                if n < thresh { nf } else { nf + ((nf - thresh as f32) * 8.0) * par1 }
            }
            2 => {
                let thresh = (par2 * par2 * 100.0) as i32 + 1;
                if n < thresh { nf } else { nf + ((thresh as f32 - nf) * 0.9) * par1 }
            }
            3 => {
                let tmp = par1 * 100.0 + 1.0;
                (n0 / tmp).powf(1.0 - par2 * 0.8) * tmp + 1.0
            }
            4 => ((1.0 - par1) * n0 + 1.0) + (par1 * 10.0) * (n0 * 0.1).powf(par2 * 3.0 + 1.0),
            5 => {
                // sqrtf(par1), folded into the exponent
                let sp = (2.3025851_f32 * (par1_log10 * 0.5)).exp();
                let s = sp * ((n0 * 3.1384511) * (par2 * par2)).sin();
                nf + (s + s)
            }
            6 => {
                let t = par2 + par2;
                let tmp = t * t + 0.1;
                ((n0 * 0.8).powf(tmp) * par1 + 1.0).powf(tmp) * n0 + 1.0
            }
            7 => (nf + p1raw) / (p1raw + 1.0),
            _ => nf,
        };

        let par3 = hp.par3 as f32 * (1.0 / 255.0);

        let iresult = (result + 0.5).floor();
        let dresult = result - iresult;

        (1.0 - par3) * dresult + iresult
    }

    /// Generates the long spectrum for the bandwidth mode (only amplitudes
    /// are generated; phases will be random). `harmonics` is scratch of
    /// `oscilsize` values.
    pub fn generatespectrum_bandwidthMode(
        &mut self,
        spectrum: &mut [f32],
        size: i32,
        basefreq: f32,
        profile: &[f32],
        profilesize: i32,
        bwadjust: f32,
        harmonics: &mut [f32],
    ) {
        let oscilsize = self.synth.oscilsize;
        let samplerate_f = self.synth.samplerate_f;
        spectrum[..size as usize].fill(0.0);
        harmonics[..oscilsize].fill(0.0);

        // get the harmonic structure from the oscillator (only the
        // frequency amplitudes are used)
        self.oscilgen.get(harmonics, basefreq, None);

        // normalize
        normalize_max(harmonics, oscilsize / 2);

        // Constants across harmonics
        let power = Pbwscale_translate(self.Pbwscale);
        let bandwidthcents = self.setPbandwidth(self.Pbandwidth as i32);
        let bwfactor = (bandwidthcents * (1.0 / 1200.0)).exp2() - 1.0;
        let bfadj = basefreq / bwadjust;
        let ibasefreq = 1.0 / basefreq;
        let size_f = size as f32;
        let profilesize_f = profilesize as f32;
        let iprofilesize = 1.0 / profilesize_f;

        for nh in 1..(oscilsize / 2) as i32 {
            // for each harmonic
            let realfreq = self.getNhr(nh) * basefreq;
            if realfreq > samplerate_f * 0.49999 {
                break;
            }
            if realfreq < 20.0 {
                break;
            }
            if (harmonics[(nh - 1) as usize] as f64) < 1e-4 {
                continue;
            }

            // compute the bandwidth of each harmonic
            let pw = (realfreq * ibasefreq).powf(power);
            let ibw = ((((pw + pw) * bfadj) * bwfactor) / samplerate_f * size_f) as i32 + 1;

            let mut amp = harmonics[(nh - 1) as usize];
            if self.resonance.Penabled {
                amp *= self.resonance.getfreqresponse(realfreq);
            }

            let fpos = (realfreq + realfreq) / samplerate_f * size_f;
            if ibw > profilesize {
                // if the bandwidth is larger than the profilesize
                let rap2 = profilesize_f / ibw as f32;
                let ampr = rap2.sqrt() * amp;
                let cfreq = fpos as i32 - ibw / 2;
                for i in 0..ibw {
                    let src = (i as f32 * rap2) as i32;
                    let spfreq = i + cfreq;
                    if spfreq < 0 {
                        continue;
                    }
                    if spfreq >= size {
                        break;
                    }
                    spectrum[spfreq as usize] += profile[src as usize] * ampr;
                }
            } else {
                // if the bandwidth is smaller than the profilesize
                let ampr = amp * (iprofilesize * ibw as f32).sqrt();
                let ibw_f = ibw as f32;
                for i in 0..profilesize {
                    let freqsum = (i as f32 * iprofilesize - 0.5) * ibw_f + fpos;
                    let spfreq = freqsum as i32;
                    if spfreq <= 0 {
                        continue;
                    }
                    if spfreq >= size - 1 {
                        break;
                    }
                    let fspfreq = spfreq as f32;
                    let t = profile[i as usize] * ampr;
                    spectrum[spfreq as usize] += t * ((1.0 - freqsum) + fspfreq);
                    spectrum[spfreq as usize + 1] += t * (freqsum - fspfreq);
                }
            }
        }
    }

    /// Generates the long spectrum for the discrete and continuous modes
    /// (only amplitudes are generated; phases will be random).
    pub fn generatespectrum_otherModes(
        &mut self,
        spectrum: &mut [f32],
        size: i32,
        basefreq: f32,
        harmonics: &mut [f32],
    ) {
        let oscilsize = self.synth.oscilsize;
        let samplerate_f = self.synth.samplerate_f;
        spectrum[..size as usize].fill(0.0);
        harmonics[..oscilsize].fill(0.0);

        // get the harmonic structure from the oscillator (only the
        // frequency amplitudes are used)
        self.oscilgen.get(harmonics, basefreq, None);

        // normalize
        normalize_max(harmonics, oscilsize / 2);

        let size_f = size as f32;
        for nh in 1..(oscilsize / 2) as i32 {
            // for each harmonic
            let realfreq = self.getNhr(nh) * basefreq;

            // take care of interpolation if frequency decreases
            if realfreq > samplerate_f * 0.49999 {
                break;
            }
            if realfreq < 20.0 {
                break;
            }

            let mut amp = harmonics[(nh - 1) as usize];
            if self.resonance.Penabled {
                amp *= self.resonance.getfreqresponse(realfreq);
            }
            let cfreq = ((realfreq + realfreq) / samplerate_f * size_f) as i32;

            spectrum[cfreq as usize] = amp + 1e-9_f32;
        }

        // In continous mode the spectrum gets additional interpolation
        // between the spectral peaks
        if self.Pmode == pad_mode::continous {
            let mut old = 0i32;
            for k in 1..size {
                if (spectrum[k as usize] as f64) > 1e-10 || k == size - 1 {
                    let delta = k - old;
                    let val1 = spectrum[old as usize];
                    let val2 = spectrum[k as usize];
                    let idelta = 1.0 / delta as f32;
                    for i in 0..delta {
                        let x = i as f32 * idelta;
                        spectrum[(old + i) as usize] = val1 * (1.0 - x) + val2 * x;
                    }
                    old = k;
                }
            }
        }
    }

    /// A copy of everything but the samples, to compute them from on
    /// another thread (MiddleWare's `preparePadSynth`).
    #[must_use]
    pub fn clone_without_samples(&mut self) -> Box<Self> {
        let samples = std::mem::take(&mut self.sample);
        let mut copy = Box::new(self.clone());
        self.sample = samples;
        copy.sample = (0..PAD_MAX_SAMPLES).map(|_| Sample::default()).collect();
        copy
    }

    /// Applies the parameters, i.e. computes all the samples.
    pub fn applyparameters(&mut self) {
        self.applyparameters_abort(&|| false);
    }

    /// `applyparameters(do_abort, max_threads)`. The samples are always
    /// generated one after the other (see the module documentation).
    pub fn applyparameters_abort(&mut self, do_abort: &dyn Fn() -> bool) {
        if do_abort() {
            return;
        }
        let mut new_samples: Vec<(usize, Sample)> = Vec::new();
        let num = self.sample_generator(&mut |n, smp| new_samples.push((n, smp)), do_abort);
        for (n, smp) in new_samples {
            self.sample[n] = smp;
        }

        // Delete remaining unused samples
        for i in num..PAD_MAX_SAMPLES as i32 {
            self.deletesample(i);
        }
    }

    /// The number of samples `sampleGenerator` makes for the current
    /// quality settings.
    pub fn samplemax(&self) -> i32 {
        let q = &self.Pquality;
        let mut samplemax = q.oct as i32 + 1;
        let mut smpoct = q.smpoct as i32;
        if q.smpoct == 5 {
            smpoct = 6;
        }
        if q.smpoct == 6 {
            smpoct = 12;
        }
        if smpoct != 0 {
            samplemax *= smpoct;
        } else {
            samplemax = samplemax / 2 + 1;
        }
        if samplemax == 0 {
            samplemax = 1;
        }

        if samplemax > PAD_MAX_SAMPLES as i32 {
            samplemax = PAD_MAX_SAMPLES as i32;
        }
        samplemax
    }

    /// `sampleGenerator(cb, do_abort, max_threads)`, single-threaded: hands
    /// every sample to `cb` as it is finished and returns how many there
    /// are. Draws from the installed random generator (see the module
    /// documentation for the order).
    pub fn sample_generator(&mut self, cb: &mut dyn FnMut(usize, Sample), do_abort: &dyn Fn() -> bool) -> i32 {
        let samplesize = 1i32 << (self.Pquality.samplesize as i32 + 14);
        let spectrumsize = samplesize / 2;
        let profilesize = PROFILE_SIZE as i32;

        let mut profile = [0.0f32; PROFILE_SIZE];

        let bwadjust = self.getprofile(&mut profile, profilesize);
        let mut basefreq = 65.406 * ((self.Pquality.basenote / 2) as f32).exp2();
        if self.Pquality.basenote % 2 == 1 {
            basefreq *= 1.5;
        }

        let samplemax = self.samplemax();

        // this is used to compute frequency relation to the base frequency
        let adj = sample_adj(self.Pquality.oct, samplemax);

        if self.oscilgen.need_prepare() {
            self.oscilgen.prepare();
        }

        // prepare a BIG IFFT
        let mut fft = FftWrapper::new(samplesize as usize);
        let mut fftfreqs = fft.alloc_freq_buf();
        let mut spectrum = vec![0.0f32; spectrumsize as usize];
        let mut harmonics = vec![0.0f32; self.synth.oscilsize];

        for nsample in 0..samplemax {
            if do_abort() {
                break;
            }
            let basefreqadjust = (adj[nsample as usize] - adj[(samplemax - 1) as usize] * 0.5).exp2();

            if self.Pmode == pad_mode::bandwidth {
                self.generatespectrum_bandwidthMode(
                    &mut spectrum,
                    spectrumsize,
                    basefreq * basefreqadjust,
                    &profile,
                    profilesize,
                    bwadjust,
                    &mut harmonics,
                );
            } else {
                self.generatespectrum_otherModes(
                    &mut spectrum,
                    spectrumsize,
                    basefreq * basefreqadjust,
                    &mut harmonics,
                );
            }

            let smp = render_sample(&mut fft, &mut fftfreqs, &spectrum, samplesize);
            cb(nsample as usize, Sample { size: samplesize, basefreq: basefreq * basefreqadjust, smp: Some(smp) });
        }

        samplemax
    }

    pub fn add2_xml(&mut self, xml: &mut XmlWrapper) {
        xml.set_pad_synth(true);

        xml.addparbool("stereo", self.PStereo);
        xml.addpar("mode", self.Pmode as i32);
        xml.addpar("bandwidth", self.Pbandwidth as i32);
        xml.addpar("bandwidth_scale", self.Pbwscale as i32);

        xml.beginbranch("HARMONIC_PROFILE");
        xml.addpar("base_type", self.Php.base.r#type as i32);
        xml.addpar("base_par1", self.Php.base.par1 as i32);
        xml.addpar("frequency_multiplier", self.Php.freqmult as i32);
        xml.addpar("modulator_par1", self.Php.modulator.par1 as i32);
        xml.addpar("modulator_frequency", self.Php.modulator.freq as i32);
        xml.addpar("width", self.Php.width as i32);
        xml.addpar("amplitude_multiplier_type", self.Php.amp.r#type as i32);
        xml.addpar("amplitude_multiplier_mode", self.Php.amp.mode as i32);
        xml.addpar("amplitude_multiplier_par1", self.Php.amp.par1 as i32);
        xml.addpar("amplitude_multiplier_par2", self.Php.amp.par2 as i32);
        xml.addparbool("autoscale", self.Php.autoscale);
        xml.addpar("one_half", self.Php.onehalf as i32);
        xml.endbranch();

        xml.beginbranch("OSCIL");
        self.oscilgen.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("RESONANCE");
        self.resonance.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("HARMONIC_POSITION");
        xml.addpar("type", self.Phrpos.r#type as i32);
        xml.addpar("parameter1", self.Phrpos.par1 as i32);
        xml.addpar("parameter2", self.Phrpos.par2 as i32);
        xml.addpar("parameter3", self.Phrpos.par3 as i32);
        xml.endbranch();

        xml.beginbranch("SAMPLE_QUALITY");
        xml.addpar("samplesize", self.Pquality.samplesize as i32);
        xml.addpar("basenote", self.Pquality.basenote as i32);
        xml.addpar("octaves", self.Pquality.oct as i32);
        xml.addpar("samples_per_octave", self.Pquality.smpoct as i32);
        xml.endbranch();

        xml.beginbranch("AMPLITUDE_PARAMETERS");
        xml.addpar("volume", self.PVolume as i32);
        xml.addpar("panning", self.PPanning as i32);
        xml.addpar("velocity_sensing", self.PAmpVelocityScaleFunction as i32);
        xml.addpar("fadein_adjustment", self.Fadein_adjustment as i32);
        xml.addpar("punch_strength", self.PPunchStrength as i32);
        xml.addpar("punch_time", self.PPunchTime as i32);
        xml.addpar("punch_stretch", self.PPunchStretch as i32);
        xml.addpar("punch_velocity_sensing", self.PPunchVelocitySensing as i32);

        xml.beginbranch("AMPLITUDE_ENVELOPE");
        self.AmpEnvelope.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("AMPLITUDE_LFO");
        self.AmpLfo.add2_xml(xml);
        xml.endbranch();

        xml.endbranch();

        xml.beginbranch("FREQUENCY_PARAMETERS");
        xml.addpar("fixed_freq", self.Pfixedfreq as i32);
        xml.addpar("fixed_freq_et", self.PfixedfreqET as i32);
        xml.addpar("bend_adjust", self.PBendAdjust as i32);
        xml.addpar("offset_hz", self.POffsetHz as i32);
        xml.addpar("detune", self.PDetune as i32);
        xml.addpar("coarse_detune", self.PCoarseDetune as i32);
        xml.addpar("detune_type", self.PDetuneType as i32);

        xml.beginbranch("FREQUENCY_ENVELOPE");
        self.FreqEnvelope.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("FREQUENCY_LFO");
        self.FreqLfo.add2_xml(xml);
        xml.endbranch();
        xml.endbranch();

        xml.beginbranch("FILTER_PARAMETERS");
        xml.addpar("velocity_sensing_amplitude", self.PFilterVelocityScale as i32);
        xml.addpar("velocity_sensing", self.PFilterVelocityScaleFunction as i32);

        xml.beginbranch("FILTER");
        self.GlobalFilter.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("FILTER_ENVELOPE");
        self.FilterEnvelope.add2_xml(xml);
        xml.endbranch();

        xml.beginbranch("FILTER_LFO");
        self.FilterLfo.add2_xml(xml);
        xml.endbranch();
        xml.endbranch();
    }

    /// Reads the parameters. Does not regenerate the samples; call
    /// [`Self::applyparameters`] afterwards, as the C++ `Part` does.
    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.PStereo = xml.getparbool("stereo", self.PStereo);
        self.Pmode = xml.getpar127("mode", 0) as u8;
        self.Pbandwidth = xml.getpar("bandwidth", self.Pbandwidth as i32, 0, 1000) as u32;
        self.Pbwscale = xml.getpar127("bandwidth_scale", self.Pbwscale as i32) as u8;

        if xml.enterbranch("HARMONIC_PROFILE") {
            let h = &mut self.Php;
            h.base.r#type = xml.getpar127("base_type", h.base.r#type as i32) as u8;
            h.base.par1 = xml.getpar127("base_par1", h.base.par1 as i32) as u8;
            h.freqmult = xml.getpar127("frequency_multiplier", h.freqmult as i32) as u8;
            h.modulator.par1 = xml.getpar127("modulator_par1", h.modulator.par1 as i32) as u8;
            h.modulator.freq = xml.getpar127("modulator_frequency", h.modulator.freq as i32) as u8;
            h.width = xml.getpar127("width", h.width as i32) as u8;
            h.amp.r#type = xml.getpar127("amplitude_multiplier_type", h.amp.r#type as i32) as u8;
            h.amp.mode = xml.getpar127("amplitude_multiplier_mode", h.amp.mode as i32) as u8;
            h.amp.par1 = xml.getpar127("amplitude_multiplier_par1", h.amp.par1 as i32) as u8;
            h.amp.par2 = xml.getpar127("amplitude_multiplier_par2", h.amp.par2 as i32) as u8;
            h.autoscale = xml.getparbool("autoscale", h.autoscale);
            h.onehalf = xml.getpar127("one_half", h.onehalf as i32) as u8;
            xml.exitbranch();
        }

        if xml.enterbranch("OSCIL") {
            self.oscilgen.getfrom_xml(xml);
            xml.exitbranch();
        }

        if xml.enterbranch("RESONANCE") {
            self.resonance.getfrom_xml(xml);
            xml.exitbranch();
        }

        if xml.enterbranch("HARMONIC_POSITION") {
            let p = &mut self.Phrpos;
            p.r#type = xml.getpar127("type", p.r#type as i32) as u8;
            p.par1 = xml.getpar("parameter1", p.par1 as i32, 0, 255) as u8;
            p.par2 = xml.getpar("parameter2", p.par2 as i32, 0, 255) as u8;
            p.par3 = xml.getpar("parameter3", p.par3 as i32, 0, 255) as u8;
            xml.exitbranch();
        }

        if xml.enterbranch("SAMPLE_QUALITY") {
            let q = &mut self.Pquality;
            q.samplesize = xml.getpar127("samplesize", q.samplesize as i32) as u8;
            q.basenote = xml.getpar127("basenote", q.basenote as i32) as u8;
            q.oct = xml.getpar127("octaves", q.oct as i32) as u8;
            q.smpoct = xml.getpar127("samples_per_octave", q.smpoct as i32) as u8;
            xml.exitbranch();
        }

        if xml.enterbranch("AMPLITUDE_PARAMETERS") {
            self.PVolume = xml.getpar127("volume", self.PVolume as i32) as u8;
            self.PPanning = xml.getpar127("panning", self.PPanning as i32) as u8;
            self.PAmpVelocityScaleFunction =
                xml.getpar127("velocity_sensing", self.PAmpVelocityScaleFunction as i32) as u8;
            self.Fadein_adjustment = xml.getpar127("fadein_adjustment", self.Fadein_adjustment as i32) as u8;
            self.PPunchStrength = xml.getpar127("punch_strength", self.PPunchStrength as i32) as u8;
            self.PPunchTime = xml.getpar127("punch_time", self.PPunchTime as i32) as u8;
            self.PPunchStretch = xml.getpar127("punch_stretch", self.PPunchStretch as i32) as u8;
            self.PPunchVelocitySensing =
                xml.getpar127("punch_velocity_sensing", self.PPunchVelocitySensing as i32) as u8;

            // Zyn quirk: these enterbranch results are not checked; a
            // missing branch reads the parent and then leaves it.
            xml.enterbranch("AMPLITUDE_ENVELOPE");
            self.AmpEnvelope.getfrom_xml(xml);
            xml.exitbranch();

            xml.enterbranch("AMPLITUDE_LFO");
            self.AmpLfo.getfrom_xml(xml);
            xml.exitbranch();

            xml.exitbranch();
        }

        if xml.enterbranch("FREQUENCY_PARAMETERS") {
            self.Pfixedfreq = xml.getpar("fixed_freq", self.Pfixedfreq as i32, 0, 1) != 0;
            self.PfixedfreqET = xml.getpar127("fixed_freq_et", self.PfixedfreqET as i32) as u8;
            self.PBendAdjust = xml.getpar127("bend_adjust", self.PBendAdjust as i32) as u8;
            self.POffsetHz = xml.getpar127("offset_hz", self.POffsetHz as i32) as u8;
            self.PDetune = xml.getpar("detune", self.PDetune as i32, 0, 16383) as u16;
            self.PCoarseDetune = xml.getpar("coarse_detune", self.PCoarseDetune as i32, 0, 16383) as u16;
            self.PDetuneType = xml.getpar127("detune_type", self.PDetuneType as i32) as u8;

            // Zyn quirk: unchecked, as above.
            xml.enterbranch("FREQUENCY_ENVELOPE");
            self.FreqEnvelope.getfrom_xml(xml);
            xml.exitbranch();

            xml.enterbranch("FREQUENCY_LFO");
            self.FreqLfo.getfrom_xml(xml);
            xml.exitbranch();
            xml.exitbranch();
        }

        if xml.enterbranch("FILTER_PARAMETERS") {
            self.PFilterVelocityScale =
                xml.getpar127("velocity_sensing_amplitude", self.PFilterVelocityScale as i32) as u8;
            self.PFilterVelocityScaleFunction =
                xml.getpar127("velocity_sensing", self.PFilterVelocityScaleFunction as i32) as u8;

            // Zyn quirk: unchecked, as above.
            xml.enterbranch("FILTER");
            self.GlobalFilter.getfrom_xml(xml);
            xml.exitbranch();

            xml.enterbranch("FILTER_ENVELOPE");
            self.FilterEnvelope.getfrom_xml(xml);
            xml.exitbranch();

            xml.enterbranch("FILTER_LFO");
            self.FilterLfo.getfrom_xml(xml);
            xml.exitbranch();
            xml.exitbranch();
        }
    }
}

/// `setPbandwidth`'s computation: the bandwidth in cents.
fn bandwidth_cents(Pbandwidth: i32) -> f32 {
    let result = (Pbandwidth as f32 * (1.0 / 1000.0)).powf(1.1);
    (2.3025851_f32 * (result * 4.0)).exp() * 0.25
}

/// `1 / sqrtf(x)` as the reference computes it under `-ffast-math`: the
/// `rsqrtss` estimate refined by one Newton step. The estimate is the
/// CPU's own, so on x86 this matches the reference on the same machine.
#[inline]
fn rsqrt_newton(x: f32) -> f32 {
    let r = rsqrt_estimate(x);
    ((r * x) * r + -3.0) * (r * -0.5)
}

#[cfg(any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "sse")))]
#[inline]
fn rsqrt_estimate(x: f32) -> f32 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
    // SAFETY: SSE is part of the target's baseline.
    unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x))) }
}

/// Elsewhere there is no `rsqrtss`; the exact value is what the Newton
/// step converges to.
#[cfg(not(any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "sse"))))]
#[inline]
fn rsqrt_estimate(x: f32) -> f32 {
    1.0 / x.sqrt()
}

/// Transform non zero positive signals into ones with a max of one.
///
/// Zyn quirk: the comparison is `f[i] > i`, not `f[i] > max`, so `max` ends
/// up as the last value that exceeds its own index.
fn normalize_max(f: &mut [f32], len: usize) {
    let mut max = 0.0f32;
    for i in 0..len {
        if f[i] > i as f32 {
            max = f[i];
        }
    }
    if max > 0.000001 {
        let imax = 1.0 / max;
        for v in f[..len].iter_mut() {
            *v *= imax;
        }
    }
}

/// Translate the bandwidth scale integer into a floating point value.
fn Pbwscale_translate(Pbwscale: u8) -> f32 {
    match Pbwscale {
        0 => 1.0,
        1 => 0.0,
        2 => 0.25,
        3 => 0.5,
        4 => 0.75,
        5 => 1.5,
        6 => 2.0,
        7 => -0.5,
        _ => 1.0,
    }
}

/// `adj[]` of `sampleGenerator`: `(oct + 1) * n / samplemax`. The reference
/// vectorises the loop four samples at a time, which computes
/// `(n * (oct + 1)) * (1 / samplemax)`; the remainder it computes as
/// `n * ((oct + 1) * (1 / samplemax))`.
fn sample_adj(oct: u8, samplemax: i32) -> Vec<f32> {
    let recip = 1.0 / samplemax as f32;
    let k = oct as f32 + 1.0;
    let vec_end = if samplemax > 3 { samplemax & !3 } else { 0 };
    (0..samplemax)
        .map(|n| {
            let nf = n as f32;
            if n < vec_end { (nf * k) * recip } else { nf * (k * recip) }
        })
        .collect()
}

/// Turns a spectrum into one sample table: random phases, one IFFT,
/// normalisation to a fixed RMS, and the five samples that repeat the start
/// for the interpolation. Draws `samplesize / 2 - 1` values from the
/// installed generator.
fn render_sample(fft: &mut FftWrapper, fftfreqs: &mut [FftT], spectrum: &[f32], samplesize: i32) -> Vec<f32> {
    let spectrumsize = (samplesize / 2) as usize;
    let n = samplesize as usize;
    let mut smp = vec![0.0f32; n + PAD_EXTRA_SAMPLES];

    fftfreqs[0] = FftT::new(0.0, 0.0);
    // RND * 2 * PI with the constants folded; FFTpolar's NaN checks are
    // gone under -ffast-math
    let phase_scale = f32::from_bits(0x3149_0fdd);
    for i in 1..spectrumsize {
        // randomize the phases
        let theta = prng() as f32 * phase_scale;
        fftfreqs[i] = FftT::new(spectrum[i] * theta.cos(), spectrum[i] * theta.sin());
    }
    // that's all; here is the only ifft for the whole sample; no windows
    // are used ;-)
    fft.freqs2smps(fftfreqs, &mut smp[..n]);

    // normalize (rms): the reference sums in four interleaved lanes
    let mut lanes = [0.0f32; 4];
    for (i, v) in smp[..n].iter().enumerate() {
        lanes[i & 3] += v * v;
    }
    let sum = (lanes[1] + lanes[3]) + (lanes[0] + lanes[2]);
    // rms < 0.000001 tested on the square
    let mut rms = if sum < f32::from_bits(0x2b8c_bccb) { 1.0 } else { sum.sqrt() };
    rms *= (262144.0 / samplesize as f32).sqrt(); // 262144=2^18
    let scale = 50.0 / rms;
    for v in smp[..n].iter_mut() {
        *v *= scale;
    }

    // prepare extra samples used by the linear or cubic interpolation
    for i in 0..PAD_EXTRA_SAMPLES {
        smp[i + n] = smp[i];
    }
    smp
}
