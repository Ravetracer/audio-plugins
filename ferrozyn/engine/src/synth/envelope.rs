//! `Envelope` (`Synth/Envelope.*`): one running envelope of a note.
//!
//! The UI watch points are left out (`// watch:` marks where they were).

use crate::globals::MAX_ENVELOPE_POINTS;
use crate::params::envelope_params::{EnvelopeParams, EnvmodeEnum};

const ADSR_LIN: i32 = EnvmodeEnum::ADSR_lin as i32;
const ADSR_DB: i32 = EnvmodeEnum::ADSR_dB as i32;
const ASR_FREQLFO: i32 = EnvmodeEnum::ASR_freqlfo as i32;
const ADSR_FILTER: i32 = EnvmodeEnum::ADSR_filter as i32;
const ASR_BW: i32 = EnvmodeEnum::ASR_bw as i32;

#[derive(Clone, Debug)]
pub struct Envelope {
    envpoints: i32,
    /// -1 means disabled
    envsustain: i32,
    /// per-block increments of `t` for each segment
    envdt: [f32; MAX_ENVELOPE_POINTS],
    envval: [f32; MAX_ENVELOPE_POINTS],
    envstretch: f32,
    linearenvelope: bool,
    mode: i32,
    repeating: bool,

    /// current envelope point (starts from 1)
    currentpoint: i32,
    forcedrelease: bool,
    /// if the key was released
    keyreleased: bool,
    envfinish: bool,
    /// the time from the last point
    t: f32,
    /// the time increment
    inct: f32,
    /// used to do the forced release
    envoutval: f32,
}

impl Envelope {
    /// `Envelope(pars, basefreq, bufferdt)`. Like the C++, this converts
    /// `pars` to free mode when it is not.
    pub fn new(pars: &mut EnvelopeParams, basefreq: f32, bufferdt: f32) -> Self {
        let mut envpoints = pars.Penvpoints as i32;
        if envpoints > MAX_ENVELOPE_POINTS as i32 {
            envpoints = MAX_ENVELOPE_POINTS as i32;
        }
        let envsustain = if pars.Penvsustain == 0 { -1 } else { pars.Penvsustain as i32 };
        let forcedrelease = pars.Pforcedrelease;
        let envstretch = (440.0 / basefreq).powf(pars.Penvstretch as f32 * (1.0 / 64.0));
        let linearenvelope = pars.Plinearenvelope;
        let repeating = pars.Prepeating;

        if !pars.Pfreemode {
            pars.converttofree();
        }

        let mut mode = pars.Envmode as i32;

        // for amplitude envelopes
        if mode == ADSR_LIN && !linearenvelope {
            mode = ADSR_DB; // change to log envelope
        }
        if mode == ADSR_DB && linearenvelope {
            mode = ADSR_LIN; // change to linear
        }

        let mut envdt = [0.0f32; MAX_ENVELOPE_POINTS];
        let mut envval = [0.0f32; MAX_ENVELOPE_POINTS];
        for i in 0..MAX_ENVELOPE_POINTS {
            let dtstretched = pars.getdt(i) * envstretch;
            if dtstretched > bufferdt {
                envdt[i] = bufferdt / dtstretched;
            } else {
                envdt[i] = 2.0; // any value larger than 1
            }
            let pv = pars.Penvval[i];
            envval[i] = match mode {
                ADSR_DB => (1.0 - pv as f32 * (1.0 / 127.0)) * -40.0,
                ASR_FREQLFO => {
                    let v = (crate::fastmath::pow2(6.0 * (pv as f32 - 64.0).abs() * (1.0 / 64.0)) - 1.0) * 100.0;
                    if pv < 64 { -v } else { v }
                }
                ADSR_FILTER => (pv as f32 - 64.0) * (1.0 / 64.0) * 6.0, // 6 octaves (filtru)
                ASR_BW => (pv as f32 - 64.0) * (1.0 / 64.0) * 10.0,
                _ => pv as f32 * (1.0 / 127.0),
            };
        }

        envdt[0] = 1.0;

        Envelope {
            envpoints,
            envsustain,
            envdt,
            envval,
            envstretch,
            linearenvelope,
            mode,
            repeating,
            currentpoint: 1, // the envelope starts from 1
            forcedrelease,
            keyreleased: false,
            envfinish: false,
            t: 0.0,
            inct: envdt[1],
            envoutval: 0.0,
        }
    }

    /// `envval[i]`. Indices past the arrays can only come from a sustain
    /// point beyond the end (the C++ reads out of bounds there); they read 0.
    #[inline]
    fn val(&self, i: i32) -> f32 {
        if (0..MAX_ENVELOPE_POINTS as i32).contains(&i) { self.envval[i as usize] } else { 0.0 }
    }

    /// `envdt[i]`, bounds-safe in the same way as [`val`](Self::val).
    #[inline]
    fn dt(&self, i: i32) -> f32 {
        if (0..MAX_ENVELOPE_POINTS as i32).contains(&i) { self.envdt[i as usize] } else { 2.0 }
    }

    /// Release the key (note envelope).
    pub fn releasekey(&mut self) {
        if self.keyreleased {
            return;
        }
        self.keyreleased = true;
        if self.forcedrelease {
            self.t = 0.0;
        }
    }

    /// Push the envelope to its finished state.
    pub fn force_finish(&mut self) {
        self.envfinish = true;
    }

    /// The stretch factor of the segment times (`envstretch`).
    pub fn envstretch(&self) -> f32 {
        self.envstretch
    }

    /// Envelope output.
    pub fn envout(&mut self) -> f32 {
        let out;
        if self.envfinish {
            // if the envelope is finished
            self.envoutval = self.val(self.envpoints - 1);
            // watch: watch(envpoints - 1, envoutval)
            return self.envoutval;
        }

        if self.currentpoint == self.envsustain + 1 && !self.keyreleased {
            // if it is sustaining now
            self.envoutval = self.envval[self.envsustain as usize];
            let mut zerorelease = true;
            for i in self.envsustain..self.envpoints {
                if self.val(i) != -40.0 {
                    zerorelease = false;
                }
            }
            if zerorelease && (self.mode == ADSR_LIN || self.mode == ADSR_DB) {
                // sustaining at zero with zero until the end of an amp
                // envelope: finish the voice to free resources
                self.envfinish = true;
            }
            // watch: watch(envsustain, envoutval)
            return self.envoutval;
        }

        if self.keyreleased && self.forcedrelease {
            // do the forced release
            // if there is no sustain point, use the last point for release
            let releaseindex =
                if self.envsustain < 0 { self.envpoints - 1 } else { self.envsustain + 1 };

            if self.dt(releaseindex) < 0.000_000_01 {
                out = self.val(releaseindex);
            } else {
                // linear interpolation envoutval and envval[releaseindex]
                out = self.envoutval + (self.val(releaseindex) - self.envoutval) * self.t;
            }

            self.t += self.dt(releaseindex);

            if self.t >= 1.0 {
                // move to the next segment
                self.currentpoint = self.envsustain + 2;
                self.forcedrelease = false;
                self.t = 0.0;
                self.inct = self.dt(self.currentpoint);
                if self.currentpoint >= self.envpoints || self.envsustain < 0 {
                    self.envfinish = true;
                }
            }

            // watch: watch(releaseindex + t, envoutval)
            return out;
        }

        let cp = self.currentpoint;
        if self.inct >= 1.0 {
            out = self.val(cp);
        } else {
            out = self.val(cp - 1) + (self.val(cp) - self.val(cp - 1)) * self.t;
        }

        self.t += self.inct;

        if self.t >= 1.0 {
            if self.currentpoint >= self.envpoints - 1 {
                // if last point reached
                self.envfinish = true;
            } else if self.repeating && self.currentpoint == self.envsustain && !self.keyreleased {
                // reached the sustain point, repeating activated and key
                // still pressed: set the first value to the sustain value to
                // prevent a jump, and restart
                self.envval[0] = self.envval[self.currentpoint as usize];
                self.currentpoint = 1;
            } else {
                // otherwise proceed to the next segment
                self.currentpoint += 1;
            }

            self.t = 0.0;
            self.inct = self.dt(self.currentpoint);
        }

        self.envoutval = out;

        // watch: watch(currentpoint + t, envoutval)
        out
    }

    /// Envelope output (dB): for amplitude envelopes, returns a linear
    /// amplitude.
    pub fn envout_db(&mut self) -> f32 {
        let mut out;
        if self.linearenvelope {
            return self.envout();
        }

        if self.currentpoint == 1 && (!self.keyreleased || !self.forcedrelease) {
            // first point is always lineary interpolated
            let v1 = EnvelopeParams::env_dB2rap(self.envval[0]);
            let v2 = EnvelopeParams::env_dB2rap(self.envval[1]);
            out = v1 + (v2 - v1) * self.t;

            self.t += self.inct;

            if self.t >= 1.0 {
                self.t = 0.0;
                self.inct = self.envdt[2];
                self.currentpoint += 1;
                out = v2;
            }

            self.envoutval = EnvelopeParams::env_rap2dB(out);

            out = self.envoutval;
        } else {
            out = self.envout();
        }

        // watch: watch(currentpoint + t, out)
        EnvelopeParams::env_dB2rap(out)
    }

    /// Whether the envelope has finished.
    pub fn finished(&self) -> bool {
        self.envfinish
    }
}
