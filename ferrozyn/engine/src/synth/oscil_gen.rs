//! `Synth/OscilGen`: the waveform generator behind ADsynth voices and
//! PADsynth's harmonic profile.
//!
//! As in 3.0.7 the parameters ([`OscilGen`]) and everything `prepare` and
//! `get` compute ([`OscilGenBuffers`]) are separate: the "const" methods take
//! the parameters by `&self` and a set of buffers by `&mut`, so a worker
//! thread can prepare with its own buffers. Every `OscilGenBuffers` owns its
//! own [`FftWrapper`] (Zyn shares one `FFTwrapper` whose methods are const;
//! here the transform needs scratch space).
//!
//! The methods without a buffers argument work on the generator's own
//! buffers (`myBuffers()` in the C++).
//!
//! Left out: rtosc ports (their side effects are [`OscilGen::port_magnitude`],
//! [`OscilGen::port_phase`] and [`OscilGen::port_basefunc_fft_freqs`]),
//! `paste` (Presets copy/paste) and the `pendingfreqs` pointer: without
//! MiddleWare it always points at `oscilFFTfreqs`, and here it is that buffer.
//! A spectrum prepared elsewhere ([`OscilGen::prepare_into`]) is installed
//! with [`OscilGenBuffers::swap_oscil_fft_freqs`] (the `prepare:b` port).

// Index loops and if-chains follow the C++ line by line.
#![allow(clippy::needless_range_loop, clippy::manual_clamp)]

use crate::fft::{FftT, FftWrapper};
use crate::globals::{SynthT, MAX_AD_HARMONICS, PI};
use crate::synth::resonance::{f2i_x86, Resonance};
use crate::misc::wave_shape_smps::wave_shape_smps;
use crate::util::{cinterpolate, prng, rnd, sprng};
use crate::xml::XmlWrapper;

const M_PI_2: f32 = std::f64::consts::FRAC_PI_2 as f32;

#[inline]
fn czero() -> FftT {
    FftT::new(0.0, 0.0)
}

// ---- operations on FFTfreqs ------------------------------------------------

#[inline]
fn clear_all(freqs: &mut [FftT], oscilsize: usize) {
    freqs[..oscilsize / 2].fill(czero());
}

#[inline]
fn clear_dc(freqs: &mut [FftT]) {
    freqs[0] = czero();
}

/// `normal`: magnitude squared (`std::norm`; the reference is built with
/// -ffast-math, where libstdc++ computes it as re² + im²).
#[inline]
fn normal(freqs: &[FftT], x: usize) -> f32 {
    freqs[x].re * freqs[x].re + freqs[x].im * freqs[x].im
}

/// `abs`: magnitude.
#[inline]
fn cabs(c: FftT) -> f32 {
    (c.re * c.re + c.im * c.im).sqrt()
}

/// `arg`: the phase from a sine, not a cosine.
#[inline]
fn arg(freqs: &[FftT], x: usize) -> f32 {
    // arg(complex(imag, real))
    freqs[x].re.atan2(freqs[x].im)
}

/// `FFTpolar`: `std::polar` that accepts negative magnitudes and turns NaN
/// components into 0.
#[inline]
pub fn fft_polar(rho: f32, theta: f32) -> FftT {
    let mut x = rho * theta.cos();
    if x.is_nan() {
        x = 0.0;
    }
    let mut y = rho * theta.sin();
    if y.is_nan() {
        y = 0.0;
    }
    FftT::new(x, y)
}

/// Complex product in the naive form (-ffast-math implies
/// -fcx-limited-range).
#[inline]
fn cmul(a: FftT, b: FftT) -> FftT {
    FftT::new(a.re * b.re - a.im * b.im, a.re * b.im + a.im * b.re)
}

#[inline]
fn cscale(c: FftT, a: f32) -> FftT {
    FftT::new(a * c.re, a * c.im)
}

/// Normalises the spectrum so the largest magnitude is 1.
fn normalize_freqs(freqs: &mut [FftT], oscilsize: usize) {
    let mut norm_max = 0.0f32;
    for i in 0..oscilsize / 2 {
        let norm = normal(freqs, i);
        if norm_max < norm {
            norm_max = norm;
        }
    }

    let max = norm_max.sqrt();
    if (max as f64) < 1e-8 {
        // data is all ~zero, do not amplify noise
        return;
    }

    for f in freqs[..oscilsize / 2].iter_mut() {
        *f = FftT::new(f.re / max, f.im / max);
    }
}

/// `rmsNormalize`: full RMS normalisation, DC left out.
fn rms_normalize(freqs: &mut [FftT], oscilsize: usize) {
    let mut sum = 0.0f32;
    for i in 1..oscilsize / 2 {
        sum += normal(freqs, i);
    }

    if sum < 0.000001 {
        return; // data is all ~zero, do not amplify noise
    }

    let gain = 1.0 / sum.sqrt();

    for f in freqs[1..oscilsize / 2].iter_mut() {
        *f = cscale(*f, gain);
    }
}

/// `normalize(float *smps, size_t N)`: peak-normalises samples to ±1.
fn normalize_smps(smps: &mut [f32]) {
    let mut max = 0.0f32;
    for s in smps.iter() {
        if max < s.abs() {
            max = s.abs();
        }
    }
    if max < 0.00001 {
        max = 1.0;
    }
    for s in smps.iter_mut() {
        *s /= max;
    }
}

/// `FFTwrapper::freqs2smps(freqs, smps, scratch)`: transforms a copy, so
/// `freqs` keeps its Nyquist bin. (The C++ copies the first `fftsize`
/// floats, bins 0..fftsize/2-1; the Nyquist bin is cleared anyway.)
fn freqs2smps_const(fft: &mut FftWrapper, freqs: &[FftT], smps: &mut [f32], scratch: &mut [FftT]) {
    let n = fft.fftsize();
    scratch[..n / 2].copy_from_slice(&freqs[..n / 2]);
    fft.freqs2smps(scratch, smps);
}

// ---- buffers ---------------------------------------------------------------

/// `OscilGenBuffers`: everything `prepare` and `get` compute.
#[derive(Clone)]
pub struct OscilGenBuffers {
    oscilsize: usize,
    fft: FftWrapper,

    /// The prepared spectrum.
    oscilFFTfreqs: Vec<FftT>,

    tmpsmps: Vec<f32>,
    outoscilFFTfreqs: Vec<FftT>,
    cachedbasefunc: Vec<f32>,
    cachedbasevalid: bool,

    /// Base function frequencies.
    basefuncFFTfreqs: Vec<FftT>,
    /// Yet another scratch buffer.
    scratchFreqs: Vec<FftT>,

    oldbasefunc: u8,
    oldbasepar: u8,
    oldhmagtype: u8,
    oldwaveshapingfunction: u8,
    oldwaveshaping: u8,
    oldfilterpars: i32,
    oldsapars: i32,
    oldbasefuncmodulation: i32,
    oldbasefuncmodulationpar1: i32,
    oldbasefuncmodulationpar2: i32,
    oldbasefuncmodulationpar3: i32,
    oldharmonicshift: i32,
    oldmodulation: i32,
    oldmodulationpar1: i32,
    oldmodulationpar2: i32,
    oldmodulationpar3: i32,

    /// 1 if prepared; 0 if `prepare` has to run before `get`.
    oscilprepared: i32,

    hmag: [f32; MAX_AD_HARMONICS],
    hphase: [f32; MAX_AD_HARMONICS],

    // Rust: the scratch the C++ allocates with `new` inside `modulation`
    // and `adaptiveharmonic(postprocess)`, so `get` does not allocate.
    mod_in: Vec<f32>,
    adapt_in: Vec<FftT>,
}

impl std::fmt::Debug for OscilGenBuffers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OscilGenBuffers")
            .field("oscilsize", &self.oscilsize)
            .field("oscilprepared", &self.oscilprepared)
            .finish_non_exhaustive()
    }
}

impl OscilGenBuffers {
    pub fn new(oscilsize: usize) -> Self {
        let fft = FftWrapper::new(oscilsize);
        let mut b = OscilGenBuffers {
            oscilsize,
            oscilFFTfreqs: fft.alloc_freq_buf(),
            tmpsmps: fft.alloc_sample_buf(),
            outoscilFFTfreqs: fft.alloc_freq_buf(),
            cachedbasefunc: fft.alloc_sample_buf(),
            cachedbasevalid: false,
            basefuncFFTfreqs: fft.alloc_freq_buf(),
            scratchFreqs: fft.alloc_freq_buf(),
            fft,
            oldbasefunc: 0,
            oldbasepar: 0,
            oldhmagtype: 0,
            oldwaveshapingfunction: 0,
            oldwaveshaping: 0,
            oldfilterpars: 0,
            oldsapars: 0,
            oldbasefuncmodulation: 0,
            oldbasefuncmodulationpar1: 0,
            oldbasefuncmodulationpar2: 0,
            oldbasefuncmodulationpar3: 0,
            oldharmonicshift: 0,
            oldmodulation: 0,
            oldmodulationpar1: 0,
            oldmodulationpar2: 0,
            oldmodulationpar3: 0,
            oscilprepared: 0,
            hmag: [0.0; MAX_AD_HARMONICS],
            hphase: [0.0; MAX_AD_HARMONICS],
            mod_in: vec![0.0; oscilsize + 2],
            adapt_in: vec![czero(); oscilsize / 2],
        };
        b.defaults();
        b
    }

    pub fn defaults(&mut self) {
        self.oldbasefunc = 0;
        self.oldbasepar = 64;
        self.oldhmagtype = 0;
        self.oldwaveshapingfunction = 0;
        self.oldwaveshaping = 64;
        self.oldbasefuncmodulation = 0;
        self.oldharmonicshift = 0;
        self.oldbasefuncmodulationpar1 = 0;
        self.oldbasefuncmodulationpar2 = 0;
        self.oldbasefuncmodulationpar3 = 0;
        self.oldmodulation = 0;
        self.oldmodulationpar1 = 0;
        self.oldmodulationpar2 = 0;
        self.oldmodulationpar3 = 0;

        self.hmag = [0.0; MAX_AD_HARMONICS];
        self.hphase = [0.0; MAX_AD_HARMONICS];

        clear_all(&mut self.oscilFFTfreqs, self.oscilsize);
        clear_all(&mut self.basefuncFFTfreqs, self.oscilsize);
        self.oscilprepared = 0;
        self.oldfilterpars = 0;
        self.oldsapars = 0;
    }

    pub fn oscilsize(&self) -> usize {
        self.oscilsize
    }

    /// The prepared spectrum (`oscilFFTfreqs`, also what `pendingfreqs`
    /// points at): `oscilsize + 1` bins, of which `oscilsize / 2` are used.
    pub fn oscil_fft_freqs(&self) -> &[FftT] {
        &self.oscilFFTfreqs
    }

    /// The base function's spectrum (`basefuncFFTfreqs`).
    pub fn basefunc_fft_freqs(&self) -> &[FftT] {
        &self.basefuncFFTfreqs
    }

    /// The `prepare:b` port: installs a spectrum computed by
    /// [`OscilGen::prepare_into`] and hands back the old one (which the C++
    /// sends to `/free`). The buffer must be `oscilsize + 1` long.
    pub fn swap_oscil_fft_freqs(&mut self, freqs: Vec<FftT>) -> Vec<FftT> {
        assert_eq!(freqs.len(), self.oscilFFTfreqs.len());
        std::mem::replace(&mut self.oscilFFTfreqs, freqs)
    }

    /// A freshly allocated frequency buffer of the right size.
    pub fn alloc_freq_buf(&self) -> Vec<FftT> {
        self.fft.alloc_freq_buf()
    }
}

// ---- the generator ---------------------------------------------------------

pub type BaseFunc = fn(f32, f32) -> f32;
pub type FilterFunc = fn(u32, f32, f32) -> f32;

/// `OscilGen`: the oscillator's parameters, plus its own buffers.
#[derive(Clone)]
pub struct OscilGen {
    /// Harmonic magnitudes and phases (MIDI values); index 0 is the first
    /// harmonic.
    pub Phmag: [u8; MAX_AD_HARMONICS],
    pub Phphase: [u8; MAX_AD_HARMONICS],

    /// Magnitude scale: 0 linear, 1..4 dB (-40, -60, -80, -100).
    pub Phmagtype: u8,

    /// The base function: 0 sine, 1..16 the shapes, 127 user (use-as-base).
    pub Pcurrentbasefunc: u8,
    pub Pbasefuncpar: u8,

    pub Pbasefuncmodulation: u8,
    pub Pbasefuncmodulationpar1: u8,
    pub Pbasefuncmodulationpar2: u8,
    pub Pbasefuncmodulationpar3: u8,

    pub Pwaveshaping: u8,
    pub Pwaveshapingfunction: u8,
    pub Pfiltertype: u8,
    pub Pfilterpar1: u8,
    pub Pfilterpar2: u8,
    pub Pfilterbeforews: bool,
    /// Spectrum adjust.
    pub Psatype: u8,
    pub Psapar: u8,

    /// How the harmonics are shifted (-64..64).
    pub Pharmonicshift: i32,
    /// Shift before waveshaping and filtering.
    pub Pharmonicshiftfirst: bool,

    pub Pmodulation: u8,
    pub Pmodulationpar1: u8,
    pub Pmodulationpar2: u8,
    pub Pmodulationpar3: u8,

    /// Randomness: 64 none, 0..63 block type (0 is most), 65..127 each
    /// harmonic (127 is most).
    pub Prand: u8,
    pub Pamprandpower: u8,
    pub Pamprandtype: u8,
    pub Padaptiveharmonics: u8,
    /// 30..3000 Hz, 0..255.
    pub Padaptiveharmonicsbasefreq: u8,
    /// 0..200.
    pub Padaptiveharmonicspower: u8,
    /// 0..100.
    pub Padaptiveharmonicspar: u8,

    /// True when used by PADsynth rather than ADsynth.
    pub ADvsPAD: bool,

    randseed: u32,

    oscilsize: usize,
    oscilsize_f: f32,
    samplerate_f: f32,

    /// `m_myBuffers`; `None` only while a method borrows it.
    my_buffers: Option<Box<OscilGenBuffers>>,
}

impl std::fmt::Debug for OscilGen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OscilGen").field("oscilsize", &self.oscilsize).finish_non_exhaustive()
    }
}

impl OscilGen {
    /// `OscilGen(synth, fft, res)`. The resonance is passed to [`get`]
    /// instead of being stored; the FFT lives in the buffers.
    ///
    /// [`get`]: OscilGen::get
    pub fn new(synth: &SynthT) -> Self {
        let mut o = OscilGen {
            Phmag: [64; MAX_AD_HARMONICS],
            Phphase: [64; MAX_AD_HARMONICS],
            Phmagtype: 0,
            Pcurrentbasefunc: 0,
            Pbasefuncpar: 64,
            Pbasefuncmodulation: 0,
            Pbasefuncmodulationpar1: 64,
            Pbasefuncmodulationpar2: 64,
            Pbasefuncmodulationpar3: 32,
            Pwaveshaping: 64,
            Pwaveshapingfunction: 0,
            Pfiltertype: 0,
            Pfilterpar1: 64,
            Pfilterpar2: 64,
            Pfilterbeforews: false,
            Psatype: 0,
            Psapar: 64,
            Pharmonicshift: 0,
            Pharmonicshiftfirst: false,
            Pmodulation: 0,
            Pmodulationpar1: 64,
            Pmodulationpar2: 64,
            Pmodulationpar3: 32,
            Prand: 64,
            Pamprandpower: 64,
            Pamprandtype: 0,
            Padaptiveharmonics: 0,
            Padaptiveharmonicsbasefreq: 128,
            Padaptiveharmonicspower: 100,
            Padaptiveharmonicspar: 50,
            ADvsPAD: false,
            randseed: 1,
            oscilsize: synth.oscilsize,
            oscilsize_f: synth.oscilsize_f,
            samplerate_f: synth.samplerate_f,
            my_buffers: Some(Box::new(OscilGenBuffers::new(synth.oscilsize))),
        };
        o.defaults();
        o
    }

    pub fn oscilsize(&self) -> usize {
        self.oscilsize
    }

    /// `createOscilGenBuffers`: buffers of the right size for this generator.
    pub fn create_oscil_gen_buffers(&self) -> OscilGenBuffers {
        OscilGenBuffers::new(self.oscilsize)
    }

    /// `myBuffers()`
    pub fn my_buffers(&mut self) -> &mut OscilGenBuffers {
        self.my_buffers.as_mut().expect("buffers in use")
    }

    /// Runs `f` with the parameters and the generator's own buffers.
    fn with_my_buffers<R>(&mut self, f: impl FnOnce(&Self, &mut OscilGenBuffers) -> R) -> R {
        let mut b = self.my_buffers.take().expect("buffers in use");
        let r = f(self, &mut b);
        self.my_buffers = Some(b);
        r
    }

    pub fn defaults(&mut self) {
        self.Phmag = [64; MAX_AD_HARMONICS];
        self.Phphase = [64; MAX_AD_HARMONICS];
        self.Phmag[0] = 127;
        self.Phmagtype = 0;
        if self.ADvsPAD {
            // max phase randomness (useful if the oscil will be imported to
            // an ADsynth from a PADsynth)
            self.Prand = 127;
        } else {
            self.Prand = 64; // no randomness
        }

        self.Pcurrentbasefunc = 0;
        self.Pbasefuncpar = 64;

        self.Pbasefuncmodulation = 0;
        self.Pbasefuncmodulationpar1 = 64;
        self.Pbasefuncmodulationpar2 = 64;
        self.Pbasefuncmodulationpar3 = 32;

        self.Pmodulation = 0;
        self.Pmodulationpar1 = 64;
        self.Pmodulationpar2 = 64;
        self.Pmodulationpar3 = 32;

        self.Pwaveshapingfunction = 0;
        self.Pwaveshaping = 64;
        self.Pfiltertype = 0;
        self.Pfilterpar1 = 64;
        self.Pfilterpar2 = 64;
        self.Pfilterbeforews = false;
        self.Psatype = 0;
        self.Psapar = 64;

        self.Pamprandpower = 64;
        self.Pamprandtype = 0;

        self.Pharmonicshift = 0;
        self.Pharmonicshiftfirst = false;

        self.Padaptiveharmonics = 0;
        self.Padaptiveharmonicspower = 100;
        self.Padaptiveharmonicsbasefreq = 128;
        self.Padaptiveharmonicspar = 50;

        self.prepare();
    }

    /// `convert2sine`: turns the current waveform into sine harmonics.
    /// Draws from the shared generator through `get`.
    pub fn convert2sine(&mut self) {
        let mut mag = [0.0f32; MAX_AD_HARMONICS];
        let mut phase = [0.0f32; MAX_AD_HARMONICS];

        {
            let mut fft = FftWrapper::new(self.oscilsize);
            let mut oscil = fft.alloc_sample_buf();
            self.get(&mut oscil, -1.0, None);
            let b = self.my_buffers();
            fft.smps2freqs(&oscil, &mut b.scratchFreqs);
        }

        let oscilsize = self.oscilsize;
        let b = self.my_buffers();
        normalize_freqs(&mut b.scratchFreqs, oscilsize);

        for i in 0..MAX_AD_HARMONICS {
            mag[i] = cabs(b.scratchFreqs[i + 1]);
            phase[i] = arg(&b.scratchFreqs, i + 1);
        }

        self.defaults();

        for i in 0..MAX_AD_HARMONICS - 1 {
            let newmag = mag[i];
            let newphase = phase[i];

            self.Phmag[i] = ((newmag * 63.0) as i32 + 64) as u8;

            self.Phphase[i] = (64 - (64.0 * newphase / PI) as i32) as u8;
            if self.Phphase[i] > 127 {
                self.Phphase[i] = 127;
            }

            if self.Phmag[i] == 64 {
                self.Phphase[i] = 64;
            }
        }
        self.prepare();
    }

    fn userfunc(&self, bfrs: &mut OscilGenBuffers, x: f32) -> f32 {
        if !bfrs.cachedbasevalid {
            freqs2smps_const(
                &mut bfrs.fft,
                &bfrs.basefuncFFTfreqs,
                &mut bfrs.cachedbasefunc,
                &mut bfrs.scratchFreqs,
            );
            bfrs.cachedbasevalid = true;
        }
        cinterpolate(&bfrs.cachedbasefunc[..self.oscilsize], self.oscilsize_f * (x + 1.0) - 1.0)
    }

    /// `getbasefunction`: the base function's samples, with the base
    /// function modulation applied.
    pub fn getbasefunction(&self, bfrs: &mut OscilGenBuffers, smps: &mut [f32]) {
        let mut par = (self.Pbasefuncpar as f32 + 0.5) * (1.0 / 128.0);
        if self.Pbasefuncpar == 64 {
            par = 0.5;
        }

        let mut p1 = self.Pbasefuncmodulationpar1 as f32 * (1.0 / 127.0);
        let p2 = self.Pbasefuncmodulationpar2 as f32 * (1.0 / 127.0);
        let mut p3 = self.Pbasefuncmodulationpar3 as f32 * (1.0 / 127.0);

        match self.Pbasefuncmodulation {
            1 => {
                p1 = (crate::fastmath::pow2(p1 * 5.0) - 1.0) * (1.0 / 10.0);
                p3 = (crate::fastmath::pow2(p3 * 5.0) - 1.0).floor();
                if p3 < 0.9999 {
                    p3 = -1.0;
                }
            }
            2 => {
                p1 = (crate::fastmath::pow2(p1 * 5.0) - 1.0) * (1.0 / 10.0);
                p3 = 1.0 + (crate::fastmath::pow2(p3 * 5.0) - 1.0).floor();
            }
            3 => {
                p1 = (crate::fastmath::pow2(p1 * 7.0) - 1.0) * (1.0 / 10.0);
                p3 = 0.01 + (crate::fastmath::pow2(p3 * 16.0) - 1.0) * (1.0 / 10.0);
            }
            _ => {}
        }

        let func = get_base_function(self.Pcurrentbasefunc);

        for i in 0..self.oscilsize {
            let mut t = i as f32 * 1.0 / self.oscilsize as f32;

            match self.Pbasefuncmodulation {
                1 => {
                    // rev
                    t = t * p3 + ((t + p2) * 2.0 * PI).sin() * p1;
                }
                2 => {
                    // sine
                    t += ((t * p3 + p2) * 2.0 * PI).sin() * p1;
                }
                3 => {
                    // power
                    t += ((1.0 - ((t + p2) * 2.0 * PI).cos()) * 0.5).powf(p3) * p1;
                }
                4 => {
                    // chop
                    t = t * crate::fastmath::pow2(
                        self.Pbasefuncmodulationpar1 as f32 * (1.0 / 32.0)
                            + self.Pbasefuncmodulationpar2 as f32 * (1.0 / 2048.0),
                    ) + p3;
                }
                _ => {}
            }

            t -= t.floor();

            smps[i] = if let Some(func) = func {
                func(t, par)
            } else if self.Pcurrentbasefunc == 0 {
                -(2.0 * PI * i as f32 / self.oscilsize as f32).sin()
            } else {
                self.userfunc(bfrs, t)
            };
        }
    }

    /// `oscilfilter`: the harmonic filter.
    fn oscilfilter(&self, freqs: &mut [FftT]) {
        if self.Pfiltertype == 0 {
            return;
        }

        let par = 1.0 - self.Pfilterpar1 as f32 * (1.0 / 128.0);
        let par2 = self.Pfilterpar2 as f32 * (1.0 / 127.0);
        let Some(filter) = get_filter(self.Pfiltertype) else { return };

        for (i, f) in freqs.iter_mut().enumerate().take(self.oscilsize / 2).skip(1) {
            *f = cscale(*f, filter(i as u32, par, par2));
        }

        normalize_freqs(freqs, self.oscilsize);
    }

    /// `changebasefunction`: recomputes the base function's spectrum.
    fn changebasefunction(&self, bfrs: &mut OscilGenBuffers) {
        if self.Pcurrentbasefunc != 0 {
            if self.Pcurrentbasefunc == 127 && self.Pbasefuncmodulation == 0 {
                // this would be a no-op, skip it
            } else {
                let mut tmp = std::mem::take(&mut bfrs.tmpsmps);
                self.getbasefunction(bfrs, &mut tmp);
                bfrs.fft.smps2freqs(&tmp, &mut bfrs.basefuncFFTfreqs);
                bfrs.tmpsmps = tmp;
            }
            clear_dc(&mut bfrs.basefuncFFTfreqs);
        } else {
            // in this case basefuncFFTfreqs are not used
            clear_all(&mut bfrs.basefuncFFTfreqs, self.oscilsize);
        }
        bfrs.oscilprepared = 0;
        bfrs.oldbasefunc = self.Pcurrentbasefunc;
        bfrs.oldbasepar = self.Pbasefuncpar;
        bfrs.oldbasefuncmodulation = self.Pbasefuncmodulation as i32;
        bfrs.oldbasefuncmodulationpar1 = self.Pbasefuncmodulationpar1 as i32;
        bfrs.oldbasefuncmodulationpar2 = self.Pbasefuncmodulationpar2 as i32;
        bfrs.oldbasefuncmodulationpar3 = self.Pbasefuncmodulationpar3 as i32;
    }

    /// `waveshape`
    fn waveshape(&self, bfrs: &mut OscilGenBuffers, freqs: &mut [FftT]) {
        bfrs.oldwaveshapingfunction = self.Pwaveshapingfunction;
        bfrs.oldwaveshaping = self.Pwaveshaping;
        if self.Pwaveshapingfunction == 0 {
            return;
        }

        let n = self.oscilsize;
        clear_dc(freqs);
        // reduce the amplitude of the freqs near the nyquist
        for i in 1..n / 8 {
            let gain = i as f32 / (n as f32 * (1.0 / 8.0));
            freqs[n / 2 - i] = cscale(freqs[n / 2 - i], gain);
        }
        bfrs.fft.freqs2smps(freqs, &mut bfrs.tmpsmps);

        normalize_smps(&mut bfrs.tmpsmps[..n]);

        wave_shape_smps(&mut bfrs.tmpsmps[..n], self.Pwaveshapingfunction, self.Pwaveshaping, 64, 0);

        bfrs.fft.smps2freqs(&bfrs.tmpsmps, freqs);
    }

    /// `modulation`: the frequency modulation of the whole oscillator.
    fn modulation(&self, bfrs: &mut OscilGenBuffers, freqs: &mut [FftT]) {
        bfrs.oldmodulation = self.Pmodulation as i32;
        bfrs.oldmodulationpar1 = self.Pmodulationpar1 as i32;
        bfrs.oldmodulationpar2 = self.Pmodulationpar2 as i32;
        bfrs.oldmodulationpar3 = self.Pmodulationpar3 as i32;
        if self.Pmodulation == 0 {
            return;
        }

        let mut modulationpar1 = self.Pmodulationpar1 as f32 * (1.0 / 127.0);
        let modulationpar2 = 0.5 - self.Pmodulationpar2 as f32 * (1.0 / 127.0);
        let mut modulationpar3 = self.Pmodulationpar3 as f32 * (1.0 / 127.0);

        match self.Pmodulation {
            1 => {
                modulationpar1 = (crate::fastmath::pow2(modulationpar1 * 7.0) - 1.0) * (1.0 / 100.0);
                modulationpar3 = (crate::fastmath::pow2(modulationpar3 * 5.0) - 1.0).floor();
                if modulationpar3 < 0.9999 {
                    modulationpar3 = -1.0;
                }
            }
            2 => {
                modulationpar1 = (crate::fastmath::pow2(modulationpar1 * 7.0) - 1.0) * (1.0 / 100.0);
                modulationpar3 = 1.0 + (crate::fastmath::pow2(modulationpar3 * 5.0) - 1.0).floor();
            }
            3 => {
                modulationpar1 = (crate::fastmath::pow2(modulationpar1 * 9.0) - 1.0) * (1.0 / 100.0);
                modulationpar3 = 0.01 + (crate::fastmath::pow2(modulationpar3 * 16.0) - 1.0) * (1.0 / 10.0);
            }
            _ => {}
        }

        let n = self.oscilsize;
        clear_dc(freqs); // remove the DC
        // reduce the amplitude of the freqs near the nyquist
        for i in 1..n / 8 {
            let tmp = i as f32 / (n as f32 * (1.0 / 8.0));
            freqs[n / 2 - i] = cscale(freqs[n / 2 - i], tmp);
        }
        bfrs.fft.freqs2smps(freqs, &mut bfrs.tmpsmps);
        const EXTRA_POINTS: usize = 2;

        normalize_smps(&mut bfrs.tmpsmps[..n]);

        let input = &mut bfrs.mod_in;
        input[..n].copy_from_slice(&bfrs.tmpsmps[..n]);
        input[n..n + EXTRA_POINTS].copy_from_slice(&bfrs.tmpsmps[..EXTRA_POINTS]);

        for i in 0..n {
            let mut t = i as f32 * 1.0 / n as f32;

            match self.Pmodulation {
                1 => {
                    t = t * modulationpar3
                        + ((t + modulationpar2) * 2.0 * PI).sin() * modulationpar1; // rev
                }
                2 => {
                    t += ((t * modulationpar3 + modulationpar2) * 2.0 * PI).sin()
                        * modulationpar1; // sine
                }
                3 => {
                    t += ((1.0 - ((t + modulationpar2) * 2.0 * PI).cos()) * 0.5)
                        .powf(modulationpar3)
                        * modulationpar1; // power
                }
                _ => {}
            }

            t = (t - t.floor()) * n as f32;

            let poshi = t as i32 as usize;
            let poslo = t - t.floor();

            bfrs.tmpsmps[i] = input[poshi] * (1.0 - poslo) + input[poshi + 1] * poslo;
        }

        bfrs.fft.smps2freqs(&bfrs.tmpsmps, freqs);
    }

    /// `spectrumadjust`
    fn spectrumadjust(&self, freqs: &mut [FftT]) {
        if self.Psatype == 0 {
            return;
        }
        let mut par = self.Psapar as f32 * (1.0 / 127.0);
        match self.Psatype {
            1 => {
                par = 1.0 - par * 2.0;
                par = if par >= 0.0 { crate::fastmath::powc(1.609438_f32, par) } else { crate::fastmath::powc(2.0794415_f32, par) };
            }
            2 | 3 => {
                par = crate::fastmath::powc(2.3025851_f32, (1.0 - par) * 3.0) * 0.001;
            }
            _ => {}
        }

        normalize_freqs(freqs, self.oscilsize);

        for i in 0..self.oscilsize / 2 {
            let mut mag = cabs(freqs[i]);
            let phase = M_PI_2 - arg(freqs, i);

            match self.Psatype {
                1 => mag = mag.powf(par),
                2 => {
                    if mag < par {
                        mag = 0.0;
                    }
                }
                3 => {
                    mag /= par;
                    if mag > 1.0 {
                        mag = 1.0;
                    }
                }
                _ => {}
            }
            freqs[i] = fft_polar(mag, phase);
        }
    }

    /// `shiftharmonics`
    fn shiftharmonics(&self, freqs: &mut [FftT]) {
        if self.Pharmonicshift == 0 {
            return;
        }

        let harmonicshift = -self.Pharmonicshift;
        let half = (self.oscilsize / 2) as i32;

        if harmonicshift > 0 {
            let mut i = half - 2;
            while i >= 0 {
                let oldh = i - harmonicshift;
                let h = if oldh < 0 { czero() } else { freqs[(oldh + 1) as usize] };
                freqs[(i + 1) as usize] = h;
                i -= 1;
            }
        } else {
            for i in 0..half - 1 {
                let oldh = i + harmonicshift.abs();
                let mut h;
                if oldh >= half - 1 {
                    h = czero();
                } else {
                    h = freqs[(oldh + 1) as usize];
                    if cabs(h) < 0.000001 {
                        h = czero();
                    }
                }
                freqs[(i + 1) as usize] = h;
            }
        }

        clear_dc(freqs);
    }

    /// `prepare()` on the generator's own buffers.
    pub fn prepare(&mut self) {
        self.with_my_buffers(|o, b| o.prepare_bfrs(b));
    }

    /// `prepare(bfrs)`: computes the full spectrum from the harmonics, the
    /// phases and the base function into `bfrs`.
    pub fn prepare_bfrs(&self, bfrs: &mut OscilGenBuffers) {
        let mut freqs = std::mem::take(&mut bfrs.oscilFFTfreqs);
        self.prepare_into(bfrs, &mut freqs);
        bfrs.oscilFFTfreqs = freqs;
    }

    /// `prepare(bfrs, freqs)`: as [`prepare_bfrs`], into an outside buffer
    /// (`oscilsize + 1` bins). The bookkeeping in `bfrs` is updated as if
    /// the result were installed.
    ///
    /// [`prepare_bfrs`]: OscilGen::prepare_bfrs
    pub fn prepare_into(&self, bfrs: &mut OscilGenBuffers, freqs: &mut [FftT]) {
        if bfrs.oldbasepar != self.Pbasefuncpar
            || bfrs.oldbasefunc != self.Pcurrentbasefunc
            || bfrs.oldbasefuncmodulation != self.Pbasefuncmodulation as i32
            || bfrs.oldbasefuncmodulationpar1 != self.Pbasefuncmodulationpar1 as i32
            || bfrs.oldbasefuncmodulationpar2 != self.Pbasefuncmodulationpar2 as i32
            || bfrs.oldbasefuncmodulationpar3 != self.Pbasefuncmodulationpar3 as i32
        {
            self.changebasefunction(bfrs);
        }

        for i in 0..MAX_AD_HARMONICS {
            bfrs.hphase[i] = (self.Phphase[i] as f32 - 64.0) * (1.0 / 64.0) * PI / (i + 1) as f32;
        }

        for i in 0..MAX_AD_HARMONICS {
            let hmagnew = 1.0 - (self.Phmag[i] as f32 * (1.0 / 64.0) - 1.0).abs();
            bfrs.hmag[i] = match self.Phmagtype {
                1 => (hmagnew * 0.01f32.ln()).exp(),
                2 => (hmagnew * 0.001f32.ln()).exp(),
                3 => (hmagnew * 0.0001f32.ln()).exp(),
                4 => (hmagnew * 0.00001f32.ln()).exp(),
                _ => 1.0 - hmagnew,
            };

            if self.Phmag[i] < 64 {
                bfrs.hmag[i] = -bfrs.hmag[i];
            }
        }

        // remove the harmonics where Phmag[i] == 64
        for i in 0..MAX_AD_HARMONICS {
            if self.Phmag[i] == 64 {
                bfrs.hmag[i] = 0.0;
            }
        }

        let half = self.oscilsize / 2;
        clear_all(freqs, self.oscilsize);
        if self.Pcurrentbasefunc == 0 {
            // the sine case
            for i in 0..MAX_AD_HARMONICS - 1 {
                freqs[i + 1] = FftT::new(
                    -bfrs.hmag[i] * (bfrs.hphase[i] * (i + 1) as f32).sin() * (1.0 / 2.0),
                    bfrs.hmag[i] * (bfrs.hphase[i] * (i + 1) as f32).cos() * (1.0 / 2.0),
                );
            }
        } else {
            for j in 0..MAX_AD_HARMONICS {
                if self.Phmag[j] == 64 {
                    continue;
                }
                for i in 1..half {
                    let k = i * (j + 1);
                    if k >= half {
                        break;
                    }
                    let p = fft_polar(bfrs.hmag[j], bfrs.hphase[j] * k as f32);
                    freqs[k] += cmul(bfrs.basefuncFFTfreqs[i], p);
                }
            }
        }

        if self.Pharmonicshiftfirst {
            self.shiftharmonics(freqs);
        }

        if self.Pfilterbeforews {
            self.oscilfilter(freqs);
            self.waveshape(bfrs, freqs);
        } else {
            self.waveshape(bfrs, freqs);
            self.oscilfilter(freqs);
        }

        self.modulation(bfrs, freqs);
        self.spectrumadjust(freqs);
        if !self.Pharmonicshiftfirst {
            self.shiftharmonics(freqs);
        }

        clear_dc(freqs);

        bfrs.oldhmagtype = self.Phmagtype;
        bfrs.oldharmonicshift = self.Pharmonicshift + self.Pharmonicshiftfirst as i32 * 256;

        bfrs.oscilprepared = 1;
    }

    /// `adaptiveharmonic`: stretches the spectrum towards a base frequency.
    fn adaptiveharmonic(&self, f: &mut [FftT], inf: &mut [FftT], mut freq: f32) {
        if self.Padaptiveharmonics == 0 {
            return;
        }
        if freq < 1.0 {
            freq = 440.0;
        }

        let half = self.oscilsize / 2;
        inf[..half].copy_from_slice(&f[..half]);
        clear_all(f, self.oscilsize);
        clear_dc(inf);

        let basefreq = 30.0 * crate::fastmath::powc(2.3025851_f32, self.Padaptiveharmonicsbasefreq as f32 * (1.0 / 128.0));
        let power = (self.Padaptiveharmonicspower as f32 + 1.0) * (1.0 / 101.0);

        let mut rap = freq / basefreq;

        rap = rap.powf(power);

        let mut down = false;
        if rap > 1.0 {
            rap = 1.0 / rap;
            down = true;
        }

        for i in 0..(half as i32 - 2).max(0) as usize {
            let high = (i as f32 * rap) as i32;
            let low = (i as f32 * rap) % 1.0;

            if high >= half as i32 - 2 {
                break;
            }
            let high = high as usize;

            if down {
                f[high] += cscale(inf[i], 1.0 - low);
                f[high + 1] += cscale(inf[i], low);
            } else {
                f[i] = cscale(inf[high], 1.0 - low) + cscale(inf[high + 1], low);
            }
        }
        if !down {
            // correct the amplitude of the first harmonic
            f[0] = cscale(f[0], rap);
        }

        let f0 = f[0];
        f[1] += f0;
        clear_dc(f);
    }

    /// `adaptiveharmonicpostprocess`: the 2n+1, 2xS, 2xA... modes. Called
    /// for the oscillator and for the UI spectrum.
    fn adaptiveharmonicpostprocess(&self, f: &mut [FftT], inf: &mut [FftT], size: usize) {
        if self.Padaptiveharmonics <= 1 {
            return;
        }
        let mut par = self.Padaptiveharmonicspar as f32 * 0.01;
        par = 1.0 - crate::fastmath::pow1_5(1.0 - par);

        for i in 0..size {
            inf[i] = cscale(f[i], par);
            f[i] = cscale(f[i], 1.0 - par);
        }

        if self.Padaptiveharmonics == 2 {
            // 2n+1
            for i in 0..size {
                if i % 2 == 0 {
                    f[i] += inf[i]; // i=0 first harmonic, etc.
                }
            }
        } else {
            // other ways
            let nh = (self.Padaptiveharmonics as usize - 3) / 2 + 2;
            let sub_vs_add = (self.Padaptiveharmonics as usize - 3) % 2;
            if sub_vs_add == 0 {
                for i in 0..size {
                    if (i + 1) % nh == 0 {
                        f[i] += inf[i];
                    }
                }
            } else {
                for i in 0..(size / nh).saturating_sub(1) {
                    f[(i + 1) * nh - 1] += inf[i];
                }
            }
        }
    }

    /// `newrandseed`: the seed for the amplitude randomness; ADnote calls it
    /// at every note on with `prng()`.
    pub fn newrandseed(&mut self, randseed: u32) {
        self.randseed = randseed;
    }

    /// `needPrepare()` on the generator's own buffers.
    pub fn need_prepare(&mut self) -> bool {
        self.with_my_buffers(|o, b| o.need_prepare_bfrs(b))
    }

    /// `needPrepare(bfrs)`: whether the parameters changed since the last
    /// `prepare`. Records the filter and spectrum adjust parameters it saw.
    pub fn need_prepare_bfrs(&self, bfrs: &mut OscilGenBuffers) -> bool {
        let mut outdated = false;

        // Check function parameters
        if bfrs.oldbasepar != self.Pbasefuncpar
            || bfrs.oldbasefunc != self.Pcurrentbasefunc
            || bfrs.oldhmagtype != self.Phmagtype
            || bfrs.oldwaveshaping != self.Pwaveshaping
            || bfrs.oldwaveshapingfunction != self.Pwaveshapingfunction
        {
            outdated = true;
        }

        // Check filter parameters
        let filterpars = self.Pfiltertype as i32 * 256
            + self.Pfilterpar1 as i32
            + self.Pfilterpar2 as i32 * 65536
            + self.Pfilterbeforews as i32 * 16777216;
        if bfrs.oldfilterpars != filterpars {
            outdated = true;
            bfrs.oldfilterpars = filterpars;
        }

        // Check spectrum adjustments
        let sapars = self.Psatype as i32 * 256 + self.Psapar as i32;
        if bfrs.oldsapars != sapars {
            outdated = true;
            bfrs.oldsapars = sapars;
        }

        // Check function modulation
        if bfrs.oldbasefuncmodulation != self.Pbasefuncmodulation as i32
            || bfrs.oldbasefuncmodulationpar1 != self.Pbasefuncmodulationpar1 as i32
            || bfrs.oldbasefuncmodulationpar2 != self.Pbasefuncmodulationpar2 as i32
            || bfrs.oldbasefuncmodulationpar3 != self.Pbasefuncmodulationpar3 as i32
        {
            outdated = true;
        }

        // Check overall modulation
        if bfrs.oldmodulation != self.Pmodulation as i32
            || bfrs.oldmodulationpar1 != self.Pmodulationpar1 as i32
            || bfrs.oldmodulationpar2 != self.Pmodulationpar2 as i32
            || bfrs.oldmodulationpar3 != self.Pmodulationpar3 as i32
        {
            outdated = true;
        }

        // Check harmonic shifts
        if bfrs.oldharmonicshift != self.Pharmonicshift + self.Pharmonicshiftfirst as i32 * 256 {
            outdated = true;
        }

        outdated || bfrs.oscilprepared == 0
    }

    /// `get(smps, freqHz, resonance)` on the generator's own buffers.
    pub fn get(&mut self, smps: &mut [f32], freq_hz: f32, res: Option<&Resonance>) -> i16 {
        self.with_my_buffers(|o, b| o.get_bfrs(b, smps, freq_hz, res))
    }

    /// `get(bfrs, smps, freqHz, resonance)`: band-limits the prepared
    /// spectrum for `freq_hz`, applies the randomness, the adaptive
    /// harmonics and the resonance (`res` is `Some` where the C++ passes
    /// `resonance != 0`), and writes `oscilsize` samples into `smps`.
    /// Returns where to start reading for block type randomness.
    ///
    /// A negative `freq_hz` gives the un-randomised waveform for the UI.
    /// For PADsynth (`ADvsPAD`) and `freq_hz > 0.1`, `smps[0..oscilsize/2-1]`
    /// receives the harmonic magnitudes instead.
    ///
    /// Draws from the installed generator: one `prng()` to save the stream,
    /// then the oscillator's own seed is installed for the outpos and
    /// harmonic draws, and the stream continues at the saved value + 1.
    pub fn get_bfrs(
        &self,
        bfrs: &mut OscilGenBuffers,
        smps: &mut [f32],
        freq_hz: f32,
        res: Option<&Resonance>,
    ) -> i16 {
        if self.need_prepare_bfrs(bfrs) {
            self.prepare_bfrs(bfrs);
        }

        let n = self.oscilsize;
        let half = (n / 2) as i32;

        let realrnd = prng();
        sprng(self.randseed);

        let mut outpos = ((rnd() * 2.0 - 1.0) * self.oscilsize_f * (self.Prand as f32 - 64.0) * (1.0 / 64.0)) as i32;
        outpos = (outpos + 2 * n as i32) % n as i32;

        clear_all(&mut bfrs.outoscilFFTfreqs, n);

        // Zyn quirk: for freq_hz == 0 the quotient is infinite and x86's
        // conversion gives INT_MIN, so nothing passes.
        let mut nyquist = f2i_x86(0.5 * self.samplerate_f / freq_hz.abs()).wrapping_add(2);
        if self.ADvsPAD {
            nyquist = half;
        }
        if nyquist > half {
            nyquist = half;
        }

        // Process harmonics
        {
            let realnyquist = nyquist;

            if self.Padaptiveharmonics != 0 {
                nyquist = half;
            }
            // `input` is pendingfreqs for freq_hz <= 0; it is the same buffer.
            for i in 1..(nyquist - 1).max(1) as usize {
                bfrs.outoscilFFTfreqs[i] = bfrs.oscilFFTfreqs[i];
            }

            self.adaptiveharmonic(&mut bfrs.outoscilFFTfreqs, &mut bfrs.adapt_in, freq_hz);
            self.adaptiveharmonicpostprocess(
                &mut bfrs.outoscilFFTfreqs[1..],
                &mut bfrs.adapt_in,
                n / 2 - 1,
            );

            nyquist = realnyquist;
        }

        if self.Padaptiveharmonics != 0 {
            // do the antialiasing in the case of adaptive harmonics
            for i in nyquist.max(0) as usize..n / 2 {
                bfrs.outoscilFFTfreqs[i] = czero();
            }
        }

        // Randomness (each harmonic); the block type is done by ADnote from
        // the returned start position
        if self.Prand > 64 && freq_hz >= 0.0 && !self.ADvsPAD {
            let rndv = PI * crate::fastmath::powi((self.Prand as f32 - 64.0) * (1.0 / 64.0), 2);
            for i in 1..(nyquist - 1).max(1) as usize {
                // to Nyquist only for antialiasing
                let p = fft_polar(1.0, rndv * i as f32 * rnd());
                bfrs.outoscilFFTfreqs[i] = cmul(bfrs.outoscilFFTfreqs[i], p);
            }
        }

        // Harmonic amplitude randomness
        if freq_hz > 0.1 && !self.ADvsPAD {
            let mut power = self.Pamprandpower as f32 * (1.0 / 127.0);
            let normalize = 1.0 / (1.2 - power);
            match self.Pamprandtype {
                1 => {
                    power = power * 2.0 - 0.5;
                    power = crate::fastmath::powc(2.7080503_f32, power);
                    for i in 1..(nyquist - 1).max(1) as usize {
                        let g = rnd().powf(power) * normalize;
                        bfrs.outoscilFFTfreqs[i] = cscale(bfrs.outoscilFFTfreqs[i], g);
                    }
                }
                2 => {
                    power = power * 2.0 - 0.5;
                    power = crate::fastmath::powc(2.7080503_f32, power) * 2.0;
                    let rndfreq = 2.0 * PI * rnd();
                    for i in 1..(nyquist - 1).max(1) as usize {
                        let g = (i as f32 * rndfreq).sin().abs().powf(power) * normalize;
                        bfrs.outoscilFFTfreqs[i] = cscale(bfrs.outoscilFFTfreqs[i], g);
                    }
                }
                _ => {}
            }
        }

        if freq_hz > 0.1
            && let Some(res) = res
        {
            res.applyres(nyquist - 1, &mut bfrs.outoscilFFTfreqs, freq_hz);
        }

        rms_normalize(&mut bfrs.outoscilFFTfreqs, n);

        if self.ADvsPAD && freq_hz > 0.1 {
            // in this case smps holds the harmonic magnitudes
            for i in 1..n / 2 {
                smps[i - 1] = cabs(bfrs.outoscilFFTfreqs[i]);
            }
        } else {
            freqs2smps_const(
                &mut bfrs.fft,
                &bfrs.outoscilFFTfreqs,
                &mut bfrs.tmpsmps,
                &mut bfrs.scratchFreqs,
            );
            for i in 0..n {
                smps[i] = bfrs.tmpsmps[i] * 0.25; // correct the amplitude
            }
        }

        sprng(realrnd.wrapping_add(1));

        if self.Prand < 64 { outpos as i16 } else { 0 }
    }

    /// `getspectrum`: magnitudes for the UI; `what` 0 is the oscillator
    /// (with the adaptive harmonics applied at 440 Hz), 1 the base function.
    pub fn getspectrum(&mut self, n: usize, spc: &mut [f32], what: i32) {
        self.with_my_buffers(|o, b| {
            let mut n = n;
            if n > o.oscilsize / 2 {
                n = o.oscilsize / 2;
            }

            for i in 1..n {
                if what == 0 {
                    spc[i] = cabs(b.oscilFFTfreqs[i]);
                } else if o.Pcurrentbasefunc == 0 {
                    spc[i] = if i == 1 { 1.0 } else { 0.0 };
                } else {
                    spc[i] = cabs(b.basefuncFFTfreqs[i]);
                }
            }
            spc[0] = 0.0;

            if what == 0 {
                for i in 0..n {
                    b.outoscilFFTfreqs[i] = FftT::new(spc[i], spc[i]);
                }
                b.outoscilFFTfreqs[n..o.oscilsize / 2].fill(czero());
                o.adaptiveharmonic(&mut b.outoscilFFTfreqs, &mut b.adapt_in, 0.0);
                o.adaptiveharmonicpostprocess(&mut b.outoscilFFTfreqs, &mut b.adapt_in, n.saturating_sub(1));
                for i in 0..n {
                    spc[i] = b.outoscilFFTfreqs[i].im;
                }
            }
        });
    }

    /// `useasbase`: makes the current oscillator the (user) base function.
    pub fn useasbase(&mut self) {
        let half = self.oscilsize / 2;
        let b = self.my_buffers();
        let (src, dst) = (&b.oscilFFTfreqs, &mut b.basefuncFFTfreqs);
        dst[..half].copy_from_slice(&src[..half]);

        self.Pcurrentbasefunc = 127;
        self.my_buffers().oldbasefunc = 127;
        self.prepare();
        self.my_buffers().cachedbasevalid = false;
    }

    /// `getcurrentbasefunction`: the base function's samples, for the UI.
    pub fn getcurrentbasefunction(&mut self, smps: &mut [f32]) {
        self.with_my_buffers(|o, b| {
            if o.Pcurrentbasefunc != 0 {
                freqs2smps_const(&mut b.fft, &b.basefuncFFTfreqs, smps, &mut b.scratchFreqs);
            } else {
                o.getbasefunction(b, smps); // the sine case
            }
        });
    }

    /// The `magnitude#128` port: sets a harmonic's magnitude and prepares.
    pub fn port_magnitude(&mut self, n: usize, value: u8) {
        self.Phmag[n] = value;
        self.prepare();
    }

    /// The `phase#128` port: sets a harmonic's phase and prepares.
    pub fn port_phase(&mut self, n: usize, value: u8) {
        self.Phphase[n] = value;
        self.prepare();
    }

    /// The `basefuncFFTfreqs` port: sets bins 1.. of the base function from
    /// interleaved re/im floats (`oscilsize - 2` of them at most) and
    /// prepares.
    pub fn port_basefunc_fft_freqs(&mut self, buf: &[f32]) {
        let bufsize = self.oscilsize - 2;
        let max = buf.len().min(bufsize);
        let b = self.my_buffers();
        for i in 0..max / 2 {
            b.basefuncFFTfreqs[i + 1] = FftT::new(buf[2 * i], buf[2 * i + 1]);
        }
        self.prepare();
    }

    /// `add2XML`. Zyn quirk: normalises the user base function in place.
    pub fn add2_xml(&mut self, xml: &mut XmlWrapper) {
        xml.addpar("harmonic_mag_type", self.Phmagtype as i32);

        xml.addpar("base_function", self.Pcurrentbasefunc as i32);
        xml.addpar("base_function_par", self.Pbasefuncpar as i32);
        xml.addpar("base_function_modulation", self.Pbasefuncmodulation as i32);
        xml.addpar("base_function_modulation_par1", self.Pbasefuncmodulationpar1 as i32);
        xml.addpar("base_function_modulation_par2", self.Pbasefuncmodulationpar2 as i32);
        xml.addpar("base_function_modulation_par3", self.Pbasefuncmodulationpar3 as i32);

        xml.addpar("modulation", self.Pmodulation as i32);
        xml.addpar("modulation_par1", self.Pmodulationpar1 as i32);
        xml.addpar("modulation_par2", self.Pmodulationpar2 as i32);
        xml.addpar("modulation_par3", self.Pmodulationpar3 as i32);

        xml.addpar("wave_shaping", self.Pwaveshaping as i32);
        xml.addpar("wave_shaping_function", self.Pwaveshapingfunction as i32);

        xml.addpar("filter_type", self.Pfiltertype as i32);
        xml.addpar("filter_par1", self.Pfilterpar1 as i32);
        xml.addpar("filter_par2", self.Pfilterpar2 as i32);
        xml.addpar("filter_before_wave_shaping", self.Pfilterbeforews as i32);

        xml.addpar("spectrum_adjust_type", self.Psatype as i32);
        xml.addpar("spectrum_adjust_par", self.Psapar as i32);

        xml.addpar("rand", self.Prand as i32);
        xml.addpar("amp_rand_type", self.Pamprandtype as i32);
        xml.addpar("amp_rand_power", self.Pamprandpower as i32);

        xml.addpar("harmonic_shift", self.Pharmonicshift);
        xml.addparbool("harmonic_shift_first", self.Pharmonicshiftfirst);

        xml.addpar("adaptive_harmonics", self.Padaptiveharmonics as i32);
        xml.addpar("adaptive_harmonics_base_frequency", self.Padaptiveharmonicsbasefreq as i32);
        xml.addpar("adaptive_harmonics_power", self.Padaptiveharmonicspower as i32);
        xml.addpar("adaptive_harmonics_par", self.Padaptiveharmonicspar as i32);

        xml.beginbranch("HARMONICS");
        for n in 0..MAX_AD_HARMONICS {
            if self.Phmag[n] == 64 && self.Phphase[n] == 64 {
                continue;
            }
            xml.beginbranch_id("HARMONIC", n as i32 + 1);
            xml.addpar("mag", self.Phmag[n] as i32);
            xml.addpar("phase", self.Phphase[n] as i32);
            xml.endbranch();
        }
        xml.endbranch();

        if self.Pcurrentbasefunc == 127 {
            let oscilsize = self.oscilsize;
            let b = self.my_buffers();
            normalize_freqs(&mut b.basefuncFFTfreqs, oscilsize);

            xml.beginbranch("BASE_FUNCTION");
            for i in 1..oscilsize / 2 {
                let xc = b.basefuncFFTfreqs[i].re;
                let xs = b.basefuncFFTfreqs[i].im;
                if xs.abs() > 1e-6 || xc.abs() > 1e-6 {
                    xml.beginbranch_id("BF_HARMONIC", i as i32);
                    xml.addparreal("cos", xc);
                    xml.addparreal("sin", xs);
                    xml.endbranch();
                }
            }
            xml.endbranch();
        }
    }

    /// `getfromXML`. Zyn quirk: only the first harmonic is reset before the
    /// HARMONICS branch is read; the others keep their values when absent.
    /// Does not prepare (the next `get` does).
    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        let p127 = |xml: &XmlWrapper, name: &str, v: u8| xml.getpar127(name, v as i32) as u8;

        self.Phmagtype = p127(xml, "harmonic_mag_type", self.Phmagtype);

        self.Pcurrentbasefunc = p127(xml, "base_function", self.Pcurrentbasefunc);
        self.Pbasefuncpar = p127(xml, "base_function_par", self.Pbasefuncpar);

        self.Pbasefuncmodulation = p127(xml, "base_function_modulation", self.Pbasefuncmodulation);
        self.Pbasefuncmodulationpar1 =
            p127(xml, "base_function_modulation_par1", self.Pbasefuncmodulationpar1);
        self.Pbasefuncmodulationpar2 =
            p127(xml, "base_function_modulation_par2", self.Pbasefuncmodulationpar2);
        self.Pbasefuncmodulationpar3 =
            p127(xml, "base_function_modulation_par3", self.Pbasefuncmodulationpar3);

        self.Pmodulation = p127(xml, "modulation", self.Pmodulation);
        self.Pmodulationpar1 = p127(xml, "modulation_par1", self.Pmodulationpar1);
        self.Pmodulationpar2 = p127(xml, "modulation_par2", self.Pmodulationpar2);
        self.Pmodulationpar3 = p127(xml, "modulation_par3", self.Pmodulationpar3);

        self.Pwaveshaping = p127(xml, "wave_shaping", self.Pwaveshaping);
        self.Pwaveshapingfunction = p127(xml, "wave_shaping_function", self.Pwaveshapingfunction);

        self.Pfiltertype = p127(xml, "filter_type", self.Pfiltertype);
        self.Pfilterpar1 = p127(xml, "filter_par1", self.Pfilterpar1);
        self.Pfilterpar2 = p127(xml, "filter_par2", self.Pfilterpar2);
        self.Pfilterbeforews =
            xml.getpar127("filter_before_wave_shaping", self.Pfilterbeforews as i32) != 0;

        self.Psatype = p127(xml, "spectrum_adjust_type", self.Psatype);
        self.Psapar = p127(xml, "spectrum_adjust_par", self.Psapar);

        self.Prand = p127(xml, "rand", self.Prand);
        self.Pamprandtype = p127(xml, "amp_rand_type", self.Pamprandtype);
        self.Pamprandpower = p127(xml, "amp_rand_power", self.Pamprandpower);

        self.Pharmonicshift = xml.getpar("harmonic_shift", self.Pharmonicshift, -64, 64);
        self.Pharmonicshiftfirst = xml.getparbool("harmonic_shift_first", self.Pharmonicshiftfirst);

        self.Padaptiveharmonics =
            xml.getpar("adaptive_harmonics", self.Padaptiveharmonics as i32, 0, 127) as u8;
        self.Padaptiveharmonicsbasefreq = xml.getpar(
            "adaptive_harmonics_base_frequency",
            self.Padaptiveharmonicsbasefreq as i32,
            0,
            255,
        ) as u8;
        self.Padaptiveharmonicspower =
            xml.getpar("adaptive_harmonics_power", self.Padaptiveharmonicspower as i32, 0, 200) as u8;
        self.Padaptiveharmonicspar =
            xml.getpar("adaptive_harmonics_par", self.Padaptiveharmonicspar as i32, 0, 100) as u8;

        if xml.enterbranch("HARMONICS") {
            self.Phmag[0] = 64;
            self.Phphase[0] = 64;
            for n in 0..MAX_AD_HARMONICS {
                if !xml.enterbranch_id("HARMONIC", n as i32 + 1) {
                    continue;
                }
                self.Phmag[n] = xml.getpar127("mag", 64) as u8;
                self.Phphase[n] = xml.getpar127("phase", 64) as u8;
                xml.exitbranch();
            }
            xml.exitbranch();
        }

        if self.Pcurrentbasefunc != 0 {
            self.with_my_buffers(|o, b| o.changebasefunction(b));
        }

        if xml.enterbranch("BASE_FUNCTION") {
            let oscilsize = self.oscilsize;
            let b = self.my_buffers();
            for i in 1..oscilsize / 2 {
                if xml.enterbranch_id("BF_HARMONIC", i as i32) {
                    b.basefuncFFTfreqs[i] =
                        FftT::new(xml.getparreal("cos", 0.0), xml.getparreal("sin", 0.0));
                    xml.exitbranch();
                }
            }
            xml.exitbranch();

            clear_dc(&mut b.basefuncFFTfreqs);
            normalize_freqs(&mut b.basefuncFFTfreqs, oscilsize);
            b.cachedbasevalid = false;
        }
    }
}

// ---- base functions --------------------------------------------------------

pub fn basefunc_pulse(x: f32, a: f32) -> f32 {
    if x % 1.0 < a { -1.0 } else { 1.0 }
}

pub fn basefunc_saw(x: f32, mut a: f32) -> f32 {
    if a < 0.00001 {
        a = 0.00001;
    } else if a > 0.99999 {
        a = 0.99999;
    }
    let x = x % 1.0;
    if x < a { x / a * 2.0 - 1.0 } else { (1.0 - x) / (1.0 - a) * 2.0 - 1.0 }
}

pub fn basefunc_triangle(x: f32, a: f32) -> f32 {
    let mut x = (x + 0.25) % 1.0;
    let mut a = 1.0 - a;
    if a < 0.00001 {
        a = 0.00001;
    }
    if x < 0.5 {
        x = x * 4.0 - 1.0;
    } else {
        x = (1.0 - x) * 4.0 - 1.0;
    }
    x /= -a;
    if x < -1.0 {
        x = -1.0;
    }
    if x > 1.0 {
        x = 1.0;
    }
    x
}

pub fn basefunc_power(x: f32, mut a: f32) -> f32 {
    let x = x % 1.0;
    if a < 0.00001 {
        a = 0.00001;
    } else if a > 0.99999 {
        a = 0.99999;
    }
    x.powf(((a - 0.5) * 10.0).exp()) * 2.0 - 1.0
}

pub fn basefunc_gauss(x: f32, mut a: f32) -> f32 {
    let x = (x % 1.0) * 2.0 - 1.0;
    if a < 0.00001 {
        a = 0.00001;
    }
    (-x * x * ((a * 8.0).exp() + 5.0)).exp() * 2.0 - 1.0
}

pub fn basefunc_diode(x: f32, mut a: f32) -> f32 {
    if a < 0.00001 {
        a = 0.00001;
    } else if a > 0.99999 {
        a = 0.99999;
    }
    a = a * 2.0 - 1.0;
    let mut x = ((x + 0.5) * 2.0 * PI).cos() - a;
    if x < 0.0 {
        x = 0.0;
    }
    x / (1.0 - a) * 2.0 - 1.0
}

pub fn basefunc_abssine(x: f32, mut a: f32) -> f32 {
    let x = x % 1.0;
    if a < 0.00001 {
        a = 0.00001;
    } else if a > 0.99999 {
        a = 0.99999;
    }
    (x.powf(((a - 0.5) * 5.0).exp()) * PI).sin() * 2.0 - 1.0
}

pub fn basefunc_pulsesine(x: f32, mut a: f32) -> f32 {
    if a < 0.00001 {
        a = 0.00001;
    }
    let mut x = ((x % 1.0) - 0.5) * ((a - 0.5) * 128.0f32.ln()).exp();
    if x < -0.5 {
        x = -0.5;
    } else if x > 0.5 {
        x = 0.5;
    }
    (x * PI * 2.0).sin()
}

pub fn basefunc_stretchsine(x: f32, a: f32) -> f32 {
    let x = ((x + 0.5) % 1.0) * 2.0 - 1.0;
    let mut a = (a - 0.5) * 4.0;
    if a > 0.0 {
        a *= 2.0;
    }
    a = crate::fastmath::powc(1.0986123_f32, a);
    let mut b = x.abs().powf(a);
    if x < 0.0 {
        b = -b;
    }
    -(b * PI).sin()
}

pub fn basefunc_chirp(x: f32, a: f32) -> f32 {
    let x = (x % 1.0) * 2.0 * PI;
    let mut a = (a - 0.5) * 4.0;
    if a < 0.0 {
        a *= 2.0;
    }
    a = crate::fastmath::powc(1.0986123_f32, a);
    (x * (1.0 / 2.0)).sin() * (a * x * x).sin()
}

pub fn basefunc_absstretchsine(x: f32, a: f32) -> f32 {
    let x = ((x + 0.5) % 1.0) * 2.0 - 1.0;
    let mut a = (a - 0.5) * 9.0;
    a = crate::fastmath::powc(1.0986123_f32, a);
    let mut b = x.abs().powf(a);
    if x < 0.0 {
        b = -b;
    }
    -crate::fastmath::powi((b * PI).sin(), 2)
}

pub fn basefunc_chebyshev(x: f32, a: f32) -> f32 {
    let a = a * a * a * 30.0 + 1.0;
    ((x * 2.0 - 1.0).acos() * a).cos()
}

pub fn basefunc_sqr(x: f32, a: f32) -> f32 {
    let a = a * a * a * a * 160.0 + 0.001;
    -((x * 2.0 * PI).sin() * a).atan()
}

pub fn basefunc_spike(x: f32, a: f32) -> f32 {
    let b = a * 0.66666; // the width of the range: if a == 0.5, b == 0.33333

    // The comparisons are double in the C++ (0.5, 2.0 are double literals).
    if (x as f64) < 0.5 {
        if (x as f64) < (0.5 - (b as f64 * (1.0 / 2.0))) {
            0.0
        } else {
            let x = (x + (b * (1.0 / 2.0)) - 0.5) * (2.0 / b); // shift to zero, expand to 0..1
            x * (2.0 / b) // the slope: 1 / (b / 2)
        }
    } else if (x as f64) > (0.5 + (b as f64 * (1.0 / 2.0))) {
        0.0
    } else {
        let x = (x - 0.5) * (2.0 / b);
        (1.0 - x) * (2.0 / b)
    }
}

pub fn basefunc_circle(x: f32, a: f32) -> f32 {
    // a is the parameter: 0 -> 0.5 -> 1 // 0.5 = circle
    let b = 2.0 - (a * 2.0); // b goes from 2 to 0
    let mut x = x * 4.0;

    if x < 2.0 {
        x -= 1.0; // x goes from -1 to 1
        if x < -b || x > b { 0.0 } else { (1.0 - (crate::fastmath::powi(x, 2) / crate::fastmath::powi(b, 2))).sqrt() }
    } else {
        x -= 3.0; // x goes from -1 to 1 as well
        if x < -b || x > b { 0.0 } else { -(1.0 - (crate::fastmath::powi(x, 2) / crate::fastmath::powi(b, 2))).sqrt() }
    }
}

fn power_cosinus_32(x_: f32, power: f64) -> f32 {
    // (_x - floorf(_x)) * (1ULL << 32), converted to uint32_t
    let frac = x_ - x_.floor();
    let mut x: u32 = (frac * 4_294_967_296.0f32) as u64 as u32;

    // Handle special cases, if any
    match x {
        0xFFFF_FFFF | 0x0000_0000 => return 1.0,
        0x3FFF_FFFF | 0x4000_0000 | 0xBFFF_FFFF | 0xC000_0000 => return 0.0,
        0x7FFF_FFFF | 0x8000_0000 => return -1.0,
        _ => {}
    }

    // Apply "grey" encoding
    let mut mask: u32 = 1 << 31;
    while mask != 1 {
        if x & mask != 0 {
            x ^= mask - 1;
        }
        mask /= 2;
    }

    // Find first set bit
    let mut num: u8 = 0;
    while num != 30 {
        if x & (1u32 << num) != 0 {
            num += 1;
            break;
        }
        num += 1;
    }

    let mut retval = 0.0f64;

    // Compute the rest of the power series
    while num != 30 {
        if x & (1u32 << num) != 0 {
            retval = ((1.0 - retval) * (1.0 / 2.0)).powf(power);
        } else {
            retval = ((1.0 + retval) * (1.0 / 2.0)).powf(power);
        }
        num += 1;
    }

    // Check if halfway
    if x & (1u32 << 30) != 0 {
        retval = -retval;
    }

    retval as f32
}

/// power: 0.0 converges to a square wave, 0.5 is a sine, 1.0 a triangle.
fn power_sinus_32(x: f32, power: f64) -> f32 {
    power_cosinus_32(x + 0.75, power)
}

pub fn basefunc_powersinus(x: f32, a: f32) -> f32 {
    power_sinus_32(x, 2.0 * a as f64)
}

/// `getBaseFunction`: `None` for the sine (0) and the user function (127).
pub fn get_base_function(func: u8) -> Option<BaseFunc> {
    const FUNCTIONS: [BaseFunc; 16] = [
        basefunc_triangle,
        basefunc_pulse,
        basefunc_saw,
        basefunc_power,
        basefunc_gauss,
        basefunc_diode,
        basefunc_abssine,
        basefunc_pulsesine,
        basefunc_stretchsine,
        basefunc_chirp,
        basefunc_absstretchsine,
        basefunc_chebyshev,
        basefunc_sqr,
        basefunc_spike,
        basefunc_circle,
        basefunc_powersinus,
    ];

    if func == 0 || func == 127 {
        return None;
    }
    // The C++ asserts (and reads past the table without NDEBUG); here an
    // unknown function falls back to the user function.
    FUNCTIONS.get(func as usize - 1).copied()
}

// ---- filters ---------------------------------------------------------------

pub fn osc_lp(i: u32, par: f32, par2: f32) -> f32 {
    let mut gain = (1.0 - par * par * par * 0.99).powf(i as f32);
    let tmp = par2 * par2 * par2 * par2 * 0.5 + 0.0001;
    if gain < tmp {
        gain = crate::fastmath::powi(gain, 10) / crate::fastmath::powi(tmp, 9);
    }
    gain
}

pub fn osc_hp1(i: u32, par: f32, par2: f32) -> f32 {
    let gain = 1.0 - (1.0 - par * par).powf((i + 1) as f32);
    gain.powf(par2 * 2.0 + 0.1)
}

pub fn osc_hp1b(i: u32, mut par: f32, par2: f32) -> f32 {
    if par < 0.2 {
        par = par * 0.25 + 0.15;
    }
    let gain = 1.0 - (1.0 - par * par * 0.999 + 0.001).powf(i as f32 * 0.05 * i as f32 + 1.0);
    let tmp = crate::fastmath::powc(1.609438_f32, par2 * 2.0);
    gain.powf(tmp)
}

pub fn osc_bp1(i: u32, par: f32, par2: f32) -> f32 {
    let mut gain = (i + 1) as f32 - crate::fastmath::pow2((1.0 - par) * 7.5);
    gain = 1.0 / (1.0 + gain * gain / (i as f32 + 1.0));
    let tmp = crate::fastmath::powc(1.609438_f32, par2 * 2.0);
    gain = gain.powf(tmp);
    if (gain as f64) < 1e-5 {
        gain = 1e-5;
    }
    gain
}

pub fn osc_bs1(i: u32, par: f32, par2: f32) -> f32 {
    let mut gain = (i + 1) as f32 - crate::fastmath::pow2((1.0 - par) * 7.5);
    gain = crate::fastmath::powi((gain / (i as f32 * (1.0 / 10.0) + 1.0)).atan() * (1.0 / 1.57), 6);
    gain.powf(par2 * par2 * 3.9 + 0.1)
}

pub fn osc_lp2(i: u32, par: f32, par2: f32) -> f32 {
    (if (i + 1) as f32 > crate::fastmath::pow2((1.0 - par) * 10.0) { 0.0 } else { 1.0 }) * par2 + (1.0 - par2)
}

pub fn osc_hp2(i: u32, par: f32, par2: f32) -> f32 {
    if par == 1.0 {
        return 1.0;
    }
    (if (i + 1) as f32 > crate::fastmath::pow2((1.0 - par) * 7.0) { 1.0 } else { 0.0 }) * par2 + (1.0 - par2)
}

pub fn osc_bp2(i: u32, par: f32, par2: f32) -> f32 {
    // `i / 2 + 1` is integer arithmetic.
    (if (crate::fastmath::pow2((1.0 - par) * 7.0) - i as f32).abs() > (i / 2 + 1) as f32 { 0.0 } else { 1.0 })
        * par2
        + (1.0 - par2)
}

pub fn osc_bs2(i: u32, par: f32, par2: f32) -> f32 {
    (if (crate::fastmath::pow2((1.0 - par) * 7.0) - i as f32).abs() < (i / 2 + 1) as f32 { 0.0 } else { 1.0 })
        * par2
        + (1.0 - par2)
}

fn float_eq(a: f32, b: f32) -> bool {
    const FUDGE: f32 = 0.01;
    a + FUDGE > b && a - FUDGE < b
}

pub fn osc_cos(i: u32, par: f32, par2: f32) -> f32 {
    let mut tmp = crate::fastmath::powc(1.609438_f32, par2 * 2.0 - 1.0);
    tmp = (i as f32 * (1.0 / 32.0)).powf(tmp) * 32.0;
    if float_eq(par2 * 127.0, 64.0) {
        tmp = i as f32;
    }
    let mut gain = (par * par * PI * (1.0 / 2.0) * tmp).cos();
    gain *= gain;
    gain
}

pub fn osc_sin(i: u32, par: f32, par2: f32) -> f32 {
    let mut tmp = crate::fastmath::powc(1.609438_f32, par2 * 2.0 - 1.0);
    tmp = (i as f32 * (1.0 / 32.0)).powf(tmp) * 32.0;
    if float_eq(par2 * 127.0, 64.0) {
        tmp = i as f32;
    }
    let mut gain = (par * par * PI * (1.0 / 2.0) * tmp).sin();
    gain *= gain;
    gain
}

pub fn osc_low_shelf(i: u32, par: f32, par2: f32) -> f32 {
    let p2 = 1.0 - par + 0.2;
    let mut x = i as f32 / (64.0 * p2 * p2);
    if x < 0.0 {
        x = 0.0;
    } else if x > 1.0 {
        x = 1.0;
    }
    let tmp = crate::fastmath::powi(1.0 - par2, 2);
    (x * PI).cos() * (1.0 - tmp) + 1.01 + tmp
}

pub fn osc_s(i: u32, par: f32, par2: f32) -> f32 {
    let tmp = crate::fastmath::pow2((1.0 - par) * 7.2) as i32 as u32;
    let mut gain = 1.0;
    if i == tmp {
        gain = crate::fastmath::pow2(par2 * par2 * 8.0);
    }
    gain
}

pub fn osc_lpsk(i: u32, par: f32, par2: f32) -> f32 {
    let tmp2pif = 2.0 * PI * (1.05 - par) * 64.0;
    let s = FftT::new(0.0, 2.0 * PI * i as f32);
    let v_out = tmp2pif * tmp2pif;
    let v_in = cmul(s, s) + cscale(s, tmp2pif) / (par2 + (2.0 * par * par2) + 0.5)
        + FftT::new(tmp2pif * tmp2pif, 0.0);
    let v_in3 = cmul(cmul(v_in, v_in), v_in);
    let num = v_out * v_out * v_out;
    // num / v_in3, the naive complex division (-fcx-limited-range)
    let den = v_in3.re * v_in3.re + v_in3.im * v_in3.im;
    let q = FftT::new(num * v_in3.re / den, -num * v_in3.im / den);
    cabs(q)
}

/// `getFilter`: `None` for 0 (no filter) and unknown types.
pub fn get_filter(func: u8) -> Option<FilterFunc> {
    const FUNCTIONS: [FilterFunc; 14] = [
        osc_lp,
        osc_hp1,
        osc_hp1b,
        osc_bp1,
        osc_bs1,
        osc_lp2,
        osc_hp2,
        osc_bp2,
        osc_bs2,
        osc_cos,
        osc_sin,
        osc_low_shelf,
        osc_s,
        osc_lpsk,
    ];

    if func == 0 {
        return None;
    }
    FUNCTIONS.get(func as usize - 1).copied()
}
