//! `LFO` (`Synth/LFO.*`): one running low frequency oscillator.
//!
//! The C++ holds references to its `LFOParams` and the master `AbsTime`;
//! here both are passed to the methods that read them. Parameter edits are
//! picked up when `lfopars.last_update_timestamp` equals the current frame,
//! as in the C++. The UI watch points are left out.

use crate::globals::PI;
use crate::params::lfo_params::*;
use crate::params::presets::ConsumerLocationType;
use crate::time::{AbsTime, RelTime};
use crate::util::{limit, prng, rnd, INT32_MAX_FLOAT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LfoState {
    Delaying,
    FadingIn,
    Running,
    FadingOut,
}

#[derive(Clone, Debug)]
pub struct LFO {
    lfo_state: LfoState,
    /// tempo stored to detect changes
    tempo: u32,
    /// phase of the oscillator
    phase: f32,
    /// phase increment per frame
    phaseInc: f32,
    /// frequency randomness
    incrnd: f32,
    nextincrnd: f32,
    /// amplitude randomness
    amp1: f32,
    amp2: f32,
    /// RND mode: -1 before the first draw, else whether the last draw was
    /// in the first half of the cycle
    first_half: i32,
    last_random: f32,
    z1: f32,
    z2: f32,
    /// intensity of the wave
    lfointensity: f32,
    /// amount of randomness
    lfornd: f32,
    lfofreqrnd: f32,
    /// delay before starting
    delayTime: RelTime,
    fadeInDuration: i64,
    /// timestamp of the beginning of the fade-in
    fadeInTimestamp: i64,
    /// timestamp of the note-off
    releaseTimestamp: i64,
    /// time to ramp out
    fadeOutDuration: i64,
    rampUp: f32,
    rampDown: f32,
    rampOnRelease: f32,
    /// the constant output before oscillating starts
    outStartValue: f32,
    waveShape: u8,
    /// no calls to the random generator after initialisation
    deterministic: bool,
    dt: f32,
    basefreq: f32,
    FcAbs: f32,
    K: f32,
    norm: f32,
    // biquad coefficients for lp filtering in noise-LFO
    a0: f32,
    a1: f32,
    a2: f32,
    b1: f32,
    b2: f32,
    cutoff: u8,
}

impl LFO {
    /// `LFO(lfopars, basefreq, t)`. Draws from the shared generator (`RND`)
    /// as the C++ does: the start phase when it is random, then the two
    /// amplitudes and, with frequency randomness, two frequency factors.
    pub fn new(lfopars: &LFOParams, basefreq: f32, t: &AbsTime) -> Self {
        let mut l = LFO {
            lfo_state: LfoState::Delaying,
            // uninitialised in the C++ until a synced LFO reads the tempo
            tempo: 0,
            phase: 0.0,
            phaseInc: 0.0,
            incrnd: 0.0,
            nextincrnd: 0.0,
            amp1: 0.0,
            amp2: 0.0,
            first_half: -1,
            last_random: 0.0,
            z1: 0.0,
            z2: 0.0,
            lfointensity: 0.0,
            lfornd: 0.0,
            lfofreqrnd: 0.0,
            delayTime: RelTime::new(t, lfopars.delay), // 0..4 sec
            fadeInDuration: 0,
            fadeInTimestamp: 0,
            releaseTimestamp: 0,
            fadeOutDuration: 0,
            rampUp: 0.0,
            rampDown: 0.0,
            rampOnRelease: 0.0,
            outStartValue: 0.0,
            waveShape: 0,
            deterministic: lfopars.Pfreqrand == 0,
            dt: t.dt(),
            basefreq,
            FcAbs: 0.0,
            K: 0.0,
            norm: 0.0,
            // double literals in the C++ member initialisers
            a0: 0.000_750_891_461_100_949_9_f64 as f32,
            a1: 0.001_501_782_922_201_899_8_f64 as f32,
            a2: 0.000_750_891_461_100_949_9_f64 as f32,
            b1: -1.519_121_359_805_288_f64 as f32,
            b2: 0.522_124_925_649_691_7_f64 as f32,
            cutoff: 127,
        };

        l.update_pars(lfopars, t);

        if !lfopars.Pcontinous {
            if lfopars.Pstartphase == 0 {
                l.phase = rnd();
            } else {
                l.phase = 0.0;
            }
        } else {
            l.phase = (t.time() as f32 * l.phaseInc) % 1.0;
        }

        l.lfornd = limit(lfopars.Prandomness as f32 * (1.0 / 127.0), 0.0, 1.0);
        l.lfofreqrnd = crate::fastmath::powi(lfopars.Pfreqrand as f32 * (1.0 / 127.0), 2) * 4.0;

        match lfopars.fel {
            ConsumerLocationType::Amp => {
                l.lfointensity = lfopars.Pintensity as f32 * (1.0 / 127.0);
            }
            ConsumerLocationType::Filter => {
                l.lfointensity = lfopars.Pintensity as f32 * (1.0 / 127.0) * 4.0; // in octave
            }
            ConsumerLocationType::Freq | ConsumerLocationType::Unspecified => {
                // in centi
                l.lfointensity = crate::fastmath::pow2(lfopars.Pintensity as f32 * ((1.0 / 127.0) * 11.0)) - 1.0;
                l.phase -= 0.25; // change the starting phase
            }
        }

        l.lfo_state = LfoState::Delaying;
        l.rampUp = 0.0;
        l.rampDown = 1.0;
        // fast-math: lfornd * RND is prng() * ((1 / INT32_MAX_FLOAT) * lfornd)
        l.amp1 = (1.0 - l.lfornd) + prng() as f32 * ((1.0 / INT32_MAX_FLOAT) * l.lfornd);
        l.amp2 = (1.0 - l.lfornd) + prng() as f32 * ((1.0 / INT32_MAX_FLOAT) * l.lfornd);
        l.incrnd = 1.0;
        l.nextincrnd = 1.0;
        l.compute_next_freq_rnd(lfopars);
        l.compute_next_freq_rnd(lfopars); // twice so incrnd and nextincrnd are both random
        l.z1 = 0.0;
        l.z2 = 0.0;
        l
    }

    fn update_pars(&mut self, lfopars: &LFOParams, time: &AbsTime) {
        self.waveShape = lfopars.PLFOtype;

        let mut stretch = lfopars.Pstretch as i32;
        if stretch == 0 {
            stretch = 1;
        }

        // stretch max 2x/octave
        let lfostretch = (self.basefreq * (1.0 / 440.0)).powf((stretch as f32 - 64.0) * (1.0 / 63.0));

        let lfofreq = if lfopars.numerator == 0 || lfopars.denominator == 0 {
            lfopars.freq * lfostretch
        } else {
            self.tempo = time.tempo;
            self.tempo as f32 * lfopars.denominator as f32 / (240.0 * lfopars.numerator as f32)
        };
        self.phaseInc = lfofreq.abs() * self.dt;

        // Limit the frequency (or else...). Zyn quirk: the C++ limits are
        // 0.49999999f and 0.499999999f, which are both 0.5 as floats.
        if self.phaseInc > 0.5 {
            self.phaseInc = 0.5;
        }
    }

    fn base_out(&mut self, lfopars: &LFOParams, wave_shape: u8, phase: f32) -> f32 {
        match wave_shape {
            LFO_TRIANGLE => {
                if (0.0..0.25).contains(&phase) {
                    4.0 * phase
                } else if phase > 0.25 && phase < 0.75 {
                    2.0 - 4.0 * phase
                } else {
                    4.0 * phase - 4.0
                }
            }
            LFO_SQUARE => {
                let lfo_out = if phase < 0.5 { -1.0 } else { 1.0 };
                self.biquad(lfopars, lfo_out)
            }
            LFO_RAMPUP => (phase - 0.5) * 2.0,
            LFO_RAMPDOWN => (0.5 - phase) * 2.0,
            LFO_EXP_DOWN1 => crate::fastmath::powc(-2.9957323_f32, phase) * 2.0 - 1.0,
            LFO_EXP_DOWN2 => crate::fastmath::powc(-6.9077554_f32, phase) * 2.0 - 1.0,
            LFO_RANDOM => {
                let fh = ((phase as f64) < 0.5) as i32;
                if fh != self.first_half {
                    self.first_half = fh;
                    self.last_random = 2.0 * rnd() - 1.0;
                }
                self.biquad(lfopars, self.last_random)
            }
            _ => (phase * 2.0 * PI).cos(), // LFO_SINE
        }
    }

    fn biquad(&mut self, lfopars: &LFOParams, input: f32) -> f32 {
        if lfopars.Pcutoff != self.cutoff {
            // calculate coeffs only if the cutoff changed
            self.cutoff = lfopars.Pcutoff;
            if self.cutoff != 127 {
                // at cutoff 127 the filter is bypassed, no coeffs needed
                let c = self.cutoff as f32;
                self.FcAbs = (c + 7.0) * (c + 7.0) * (1.0 / 450.56); // max value < 40
                // `tan` is the double one here: the float overload is not
                // visible in the C++ (only `::tan(double)`).
                // limit in case of an LFO sampling frequency below 100 Hz
                self.K = ((PI * limit(self.FcAbs * self.dt, 0.001, 0.4)) as f64).tan() as f32;
                let k = self.K;
                self.norm = 1.0 / (1.0 + k * (1.0 / 0.7071) + k * k);
                self.a0 = k * k * self.norm;
                self.a1 = 2.0 * self.a0;
                self.a2 = self.a0;
                self.b1 = 2.0 * (k * k - 1.0) * self.norm;
                self.b2 = (1.0 - k * (1.0 / 0.7071) + k * k) * self.norm;
            }
        }
        if self.cutoff == 127 {
            input
        } else {
            // lp filter the (s&h) random LFO
            let output = limit(input * self.a0 + self.z1, -1.0, 1.0);
            self.z1 = input * self.a1 + self.z2 - self.b1 * output;
            self.z2 = input * self.a2 - self.b2 * output;
            output
        }
    }

    /// Key release: starts the fade-out, unless it is off (10 s).
    pub fn releasekey(&mut self, lfopars: &LFOParams, time: &AbsTime) {
        if lfopars.fadeout == 10.0 {
            // deactivated
            self.fadeOutDuration = 0;
            return;
        }

        // store the current ramp value in case of a release while fading in
        self.rampOnRelease = self.rampUp;
        // burn in the current amount of outStartValue: multiply by its
        // current reverse ramping factor; it is multiplied during fade-out
        self.outStartValue *= 1.0 - self.rampOnRelease;
        self.releaseTimestamp = time.time();
        // fade-out duration in frames
        self.fadeOutDuration = (lfopars.fadeout * time.frames_per_sec()) as i64;
        self.lfo_state = LfoState::FadingOut;
    }

    /// The LFO output for the current frame of `time`.
    pub fn lfoout(&mut self, lfopars: &LFOParams, time: &AbsTime) -> f32 {
        // update internals
        if lfopars.last_update_timestamp == time.time() {
            self.update_pars(lfopars, time);
            match lfopars.fel {
                ConsumerLocationType::Amp => {
                    self.lfointensity = lfopars.Pintensity as f32 * (1.0 / 127.0); // [0...1]
                }
                ConsumerLocationType::Filter => {
                    self.lfointensity = lfopars.Pintensity as f32 * (1.0 / 127.0) * 4.0; // [0...4] octaves
                }
                ConsumerLocationType::Freq | ConsumerLocationType::Unspecified => {
                    // [0...2047] cent
                    self.lfointensity = crate::fastmath::pow2(lfopars.Pintensity as f32 * ((1.0 / 127.0) * 11.0)) - 1.0;
                }
            }
        }

        // refresh the frequency if the tempo has changed
        if lfopars.numerator != 0 && lfopars.denominator != 0 && self.tempo != time.tempo {
            self.tempo = time.tempo;
            let lfofreq = self.tempo as f32 * lfopars.denominator as f32
                / (240.0 * lfopars.numerator as f32);
            self.phaseInc = lfofreq.abs() * self.dt;
        }

        let phase_with_startphase = (self.phase + (lfopars.Pstartphase as f32 + 63.0) * (1.0 / 127.0)) % 1.0;
        let mut out = self.base_out(lfopars, self.waveShape, phase_with_startphase);

        if self.waveShape == LFO_SINE || self.waveShape == LFO_TRIANGLE {
            // fast-math: (out * lfointensity) * (amp1 + phase * (amp2 - amp1))
            out = (out * self.lfointensity) * (self.amp1 + phase_with_startphase * (self.amp2 - self.amp1));
        } else {
            out *= self.lfointensity * self.amp2;
        }

        // handle the lfo state (delay, fade in, fade out)
        match self.lfo_state {
            LfoState::Delaying => {
                self.outStartValue = out; // keep the start value to prevent a jump
                if self.delayTime.in_future(time) {
                    return out;
                } else {
                    self.fadeInTimestamp = time.time();
                    self.fadeInDuration = (lfopars.fadein * time.frames_per_sec()) as i64;
                    self.lfo_state = LfoState::FadingIn;
                }
            }
            LfoState::FadingIn => {
                if self.fadeInDuration != 0 && (self.rampUp as f64) < 1.0 {
                    self.rampUp = (time.time() - self.fadeInTimestamp) as f32
                        / self.fadeInDuration as f32;
                    self.rampUp *= self.rampUp; // square for a soft start
                } else {
                    self.rampUp = 1.0;
                    self.lfo_state = LfoState::Running;
                }
                out *= self.rampUp;
                out += self.outStartValue * (1.0 - self.rampUp);
            }
            LfoState::FadingOut => {
                if self.fadeOutDuration != 0 && self.rampDown != 0.0 {
                    // no division by zero, please
                    self.rampDown = 1.0
                        - (time.time() - self.releaseTimestamp) as f32
                            / self.fadeOutDuration as f32;
                    self.rampDown *= self.rampDown; // square for a soft end
                } else {
                    // no ramp down
                    self.rampDown = 0.0;
                }
                out *= self.rampOnRelease * self.rampDown;
                out += self.outStartValue * self.rampDown;
            }
            LfoState::Running => {}
        }

        // start oscillating
        if self.deterministic {
            self.phase += self.phaseInc;
        } else {
            let tmp = self.incrnd * (1.0 - self.phase) + self.nextincrnd * self.phase;
            self.phase += self.phaseInc * tmp;
        }
        if self.phase >= 1.0 {
            self.phase %= 1.0;
            self.amp1 = self.amp2;
            // fast-math: lfornd * RND is prng() * ((1 / INT32_MAX_FLOAT) * lfornd)
            self.amp2 = (1.0 - self.lfornd) + prng() as f32 * ((1.0 / INT32_MAX_FLOAT) * self.lfornd);

            self.compute_next_freq_rnd(lfopars);
        }

        // watch: watchOut({phaseWithStartphase, out})
        out
    }

    /// LFO out (for amplitude).
    pub fn amplfoout(&mut self, lfopars: &LFOParams, time: &AbsTime) -> f32 {
        let o = self.lfoout(lfopars, time);
        // fast-math: limit(1 - lfointensity + out, -1, 1) is computed as
        // x = out - lfointensity; x < -2 ? -1 : min(x + 1, 1)
        let x = o - self.lfointensity;
        if x < -2.0 {
            -1.0
        } else {
            (x + 1.0).min(1.0)
        }
    }

    fn compute_next_freq_rnd(&mut self, lfopars: &LFOParams) {
        if self.deterministic {
            return;
        }
        self.incrnd = self.nextincrnd;
        self.lfofreqrnd = crate::fastmath::powi(lfopars.Pfreqrand as f32 * (1.0 / 127.0), 2) * 4.0;
        // the new form keeps the centre frequency (the old one,
        // powf(0.5f, lfofreqrnd) + RND * (powf(2.0f, lfofreqrnd) - 1.0f),
        // did not)
        let rnd_value = (self.lfofreqrnd as f64 * ((rnd() * 2.0) as f64 - 1.0)) as f32;
        self.nextincrnd = crate::fastmath::pow2(rnd_value);
    }
}
