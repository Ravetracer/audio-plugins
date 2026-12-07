//! `Synth/Resonance`: a drawn frequency response applied to the harmonics of
//! an oscillator (ADsynth and PADsynth).

// Index loops and if-chains follow the C++ line by line.
#![allow(clippy::needless_range_loop, clippy::manual_clamp)]

use crate::fft::FftT;
use crate::globals::{midi_controllers, PI};
use crate::util::rnd;
use crate::xml::XmlWrapper;

pub const N_RES_POINTS: usize = 256;

#[derive(Clone, Debug)]
pub struct Resonance {
    /// If the resonance is enabled.
    pub Penabled: bool,
    /// The points that define the resonance function.
    pub Prespoints: [u8; N_RES_POINTS],
    /// How many dB the signal may be amplified.
    pub PmaxdB: u8,
    /// The centre frequency of the resonance function.
    pub Pcenterfreq: u8,
    /// The number of octaves it spans.
    pub Poctavesfreq: u8,
    /// The fundamental (first harmonic) is not damped.
    pub Pprotectthefundamental: bool,

    /// Controller: centre frequency (relative).
    pub ctlcenter: f32,
    /// Controller: bandwidth (relative).
    pub ctlbw: f32,
}

impl Default for Resonance {
    fn default() -> Self {
        Self::new()
    }
}

/// `array_max` over the points, as `unsigned char`.
fn array_max(data: &[u8]) -> u8 {
    let mut max = 0u8;
    for &d in data {
        if max < d {
            max = d;
        }
    }
    max
}

/// `limit<float>(v, min, INFINITY)`
#[inline]
fn limit_lower(v: f32, min: f32) -> f32 {
    if v < min { min } else { v }
}

/// `limit<int>(v, min, max)`
#[inline]
fn limit_i(v: i32, min: i32, max: i32) -> i32 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

impl Resonance {
    pub fn new() -> Self {
        let mut r = Resonance {
            Penabled: false,
            Prespoints: [64; N_RES_POINTS],
            PmaxdB: 20,
            Pcenterfreq: 64,
            Poctavesfreq: 64,
            Pprotectthefundamental: false,
            ctlcenter: 1.0,
            ctlbw: 1.0,
        };
        r.defaults();
        r
    }

    pub fn defaults(&mut self) {
        self.Penabled = false;
        self.PmaxdB = 20;
        self.Pcenterfreq = 64; // 1 kHz
        self.Poctavesfreq = 64;
        self.Pprotectthefundamental = false;
        self.ctlcenter = 1.0;
        self.ctlbw = 1.0;
        self.Prespoints = [64; N_RES_POINTS];
    }

    /// `setpoint`: out-of-range indices are ignored.
    pub fn setpoint(&mut self, n: i32, p: u8) {
        if n < 0 || n >= N_RES_POINTS as i32 {
            return;
        }
        self.Prespoints[n as usize] = p;
    }

    /// Where harmonic `i` of `freq` falls on the graph: the two point indices
    /// and the fraction between them.
    #[inline]
    fn locate(&self, freq: f32, l1: f32, l2: f32) -> (usize, usize, f32) {
        let x = limit_lower((freq.ln() - l1) / l2, 0.0) * N_RES_POINTS as f32;
        let dx = x - x.floor();
        // `limit<int>(floor(x), ...)`: floor is the double one, converted
        // to int; x86 gives INT_MIN for values out of range.
        let kx1 = limit_i(f2i_x86(x.floor()), 0, N_RES_POINTS as i32 - 1);
        let kx2 = limit_i(kx1 + 1, 0, N_RES_POINTS as i32 - 1);
        (kx1 as usize, kx2 as usize, dx)
    }

    /// `applyres`: applies the response to harmonics 1..n of `fftdata`
    /// (bin i is harmonic i of `freq`).
    pub fn applyres(&self, n: i32, fftdata: &mut [FftT], freq: f32) {
        if !self.Penabled {
            return;
        }
        let l1 = (self.getfreqx(0.0) * self.ctlcenter).ln();
        let l2 = 2.0f32.ln() * self.getoctavesfreq() * self.ctlbw;

        // An upper bound for the resonance
        let upper = limit_lower(array_max(&self.Prespoints) as f32, 1.0);

        for i in 1..n.max(1) {
            let (kx1, kx2, dx) = self.locate(freq * i as f32, l1, l2);
            let mut y = ((self.Prespoints[kx1] as f32 * (1.0 - dx)
                + self.Prespoints[kx2] as f32 * dx)
                - upper)
                * (1.0 / 127.0);
            y = crate::fastmath::powc(2.3025851_f32, y * self.PmaxdB as f32 * (1.0 / 20.0));

            if self.Pprotectthefundamental && i == 1 {
                y = 1.0;
            }
            fftdata[i as usize] *= y;
        }
    }

    /// `getfreqresponse`: the gain at `freq`.
    pub fn getfreqresponse(&self, freq: f32) -> f32 {
        let l1 = (self.getfreqx(0.0) * self.ctlcenter).ln();
        let l2 = 2.0f32.ln() * self.getoctavesfreq() * self.ctlbw;

        let upper = limit_lower(array_max(&self.Prespoints) as f32, 1.0);

        let (kx1, kx2, dx) = self.locate(freq, l1, l2);
        let result = ((self.Prespoints[kx1] as f32 * (1.0 - dx)
            + self.Prespoints[kx2] as f32 * dx)
            - upper)
            * (1.0 / 127.0);
        crate::fastmath::powc(2.3025851_f32, result * self.PmaxdB as f32 * (1.0 / 20.0))
    }

    /// `smooth`: a forward and a backward one-pole pass over the points.
    pub fn smooth(&mut self) {
        let mut old = self.Prespoints[0] as f32;
        for i in 0..N_RES_POINTS {
            old = old * 0.4 + self.Prespoints[i] as f32 * 0.6;
            self.Prespoints[i] = old as i32 as u8;
        }
        old = self.Prespoints[N_RES_POINTS - 1] as f32;
        for i in (1..N_RES_POINTS).rev() {
            old = old * 0.4 + self.Prespoints[i] as f32 * 0.6;
            self.Prespoints[i] = (old as i32 + 1) as u8;
            if self.Prespoints[i] > 127 {
                self.Prespoints[i] = 127;
            }
        }
    }

    /// `randomize`: draws from the shared generator.
    pub fn randomize(&mut self, type_: i32) {
        let mut r = (rnd() * 127.0) as i32;
        for i in 0..N_RES_POINTS {
            self.Prespoints[i] = r as u8;
            // RND is drawn before the type is tested, every time.
            if rnd() < 0.1 && type_ == 0 {
                r = (rnd() * 127.0) as i32;
            }
            if rnd() < 0.3 && type_ == 1 {
                r = (rnd() * 127.0) as i32;
            }
            if type_ == 2 {
                r = (rnd() * 127.0) as i32;
            }
        }
        self.smooth();
    }

    pub fn zero(&mut self) {
        for i in 0..N_RES_POINTS as i32 {
            self.setpoint(i, 64);
        }
    }

    /// `interpolatepeaks`: joins the points that differ from 64; type 0 with
    /// a cosine, otherwise linearly.
    pub fn interpolatepeaks(&mut self, type_: i32) {
        let mut x1 = 0usize;
        let mut y1 = self.Prespoints[0] as i32;
        for i in 1..N_RES_POINTS {
            if self.Prespoints[i] != 64 || i + 1 == N_RES_POINTS {
                let y2 = self.Prespoints[i] as i32;
                for k in 0..(i - x1) {
                    let mut x = k as f32 / (i - x1) as f32;
                    if type_ == 0 {
                        x = (1.0 - (x * PI).cos()) * 0.5;
                    }
                    self.Prespoints[x1 + k] = (y1 as f32 * (1.0 - x) + y2 as f32 * x) as i32 as u8;
                }
                x1 = i;
                y1 = y2;
            }
        }
    }

    /// `getfreqx`: the frequency at x in 0..1.
    pub fn getfreqx(&self, x: f32) -> f32 {
        let octf = crate::fastmath::pow2(self.getoctavesfreq());
        self.getcenterfreq() / octf.sqrt() * octf.powf(x.clamp(0.0, 1.0))
    }

    /// `getfreqpos`: the x coordinate of a frequency (UI).
    pub fn getfreqpos(&self, freq: f32) -> f32 {
        (freq.ln() - self.getfreqx(0.0).ln()) / 2.0f32.ln() / self.getoctavesfreq()
    }

    /// `getcenterfreq`: the centre frequency of the graph.
    pub fn getcenterfreq(&self) -> f32 {
        10000.0 * crate::fastmath::powc(2.3025851_f32, -(1.0 - self.Pcenterfreq as f32 * (1.0 / 127.0)) * 2.0)
    }

    /// `getoctavesfreq`: the number of octaves the graph spans.
    pub fn getoctavesfreq(&self) -> f32 {
        0.25 + self.Poctavesfreq as f32 * (10.0 * (1.0 / 127.0))
    }

    /// `sendcontroller`: the resonance centre controller sets `ctlcenter`,
    /// anything else `ctlbw`.
    pub fn sendcontroller(&mut self, ctl: i32, par: f32) {
        if ctl == midi_controllers::C_RESONANCE_CENTER {
            self.ctlcenter = par;
        } else {
            self.ctlbw = par;
        }
    }

    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        xml.addparbool("enabled", self.Penabled);

        if !self.Penabled && xml.minimal {
            return;
        }

        xml.addpar("max_db", self.PmaxdB as i32);
        xml.addpar("center_freq", self.Pcenterfreq as i32);
        xml.addpar("octaves_freq", self.Poctavesfreq as i32);
        xml.addparbool("protect_fundamental_frequency", self.Pprotectthefundamental);
        xml.addpar("resonance_points", N_RES_POINTS as i32);
        for i in 0..N_RES_POINTS {
            xml.beginbranch_id("RESPOINT", i as i32);
            xml.addpar("val", self.Prespoints[i] as i32);
            xml.endbranch();
        }
    }

    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.Penabled = xml.getparbool("enabled", self.Penabled);

        self.PmaxdB = xml.getpar127("max_db", self.PmaxdB as i32) as u8;
        self.Pcenterfreq = xml.getpar127("center_freq", self.Pcenterfreq as i32) as u8;
        self.Poctavesfreq = xml.getpar127("octaves_freq", self.Poctavesfreq as i32) as u8;
        self.Pprotectthefundamental =
            xml.getparbool("protect_fundamental_frequency", self.Pprotectthefundamental);
        for i in 0..N_RES_POINTS {
            if !xml.enterbranch_id("RESPOINT", i as i32) {
                continue;
            }
            self.Prespoints[i] = xml.getpar127("val", self.Prespoints[i] as i32) as u8;
            xml.exitbranch();
        }
    }
}

/// `(int)f` as x86's cvttss2si does it: NaN and out-of-range values give
/// `INT_MIN` where Rust's `as` would saturate.
#[inline]
pub(crate) fn f2i_x86(f: f32) -> i32 {
    if f.is_nan() || f >= 2_147_483_648.0 || f < -2_147_483_648.0 {
        i32::MIN
    } else {
        f as i32
    }
}
