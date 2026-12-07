//! `MoogFilter` (`DSP/MoogFilter.*`): a four-pole ladder after Vadim
//! Zavalishin's "The Art of VA Filter Design", with LP/BP/HP outputs.

use crate::dsp::filter::FilterBase;
use crate::globals::{db2rap, PI};
use crate::util::limit;

#[derive(Clone, Debug)]
pub struct MoogFilter {
    pub base: FilterBase,
    sr: u32,
    gain: f32,
    feedbackGain: f32,
    // aN: multimode coefficients for LP, BP, HP configurations
    a0: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    a4: f32,
    state: [f32; 4],
    passbandCompensation: f32,
    // c*: cutoff frequency c and precalced products (times t) and powers (p) of it
    c: f32,
    ct2: f32,
    cp2: f32,
    cp3: f32,
    cp4: f32,
}

impl MoogFilter {
    /// `MoogFilter(Ftype, Ffreq, Fq, srate, bufsize)`; `Fq` is the resonance,
    /// 0.1..1000 on a log scale.
    pub fn new(Ftype: u8, Ffreq: f32, Fq: f32, srate: u32, bufsize: i32) -> Self {
        let mut f = MoogFilter {
            base: FilterBase::new(srate, bufsize),
            sr: srate,
            gain: 1.0,
            feedbackGain: 0.0,
            a0: 0.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
            a4: 0.0,
            state: [0.0; 4],
            passbandCompensation: 0.0,
            c: 0.0,
            ct2: 0.0,
            cp2: 0.0,
            cp3: 0.0,
            cp4: 0.0,
        };
        // Zyn quirk: the frequency is divided by the sample rate here and
        // again in setfreq_and_q(), so the initial cutoff is Ffreq/srate^2.
        f.setfreq_and_q(Ffreq / srate as f32, Fq);
        f.settype(Ftype); // q must be set before
        // initialize state but not to 0, in case of being used as denominator
        f.state = [0.0001; 4];
        f
    }

    #[inline]
    fn tanhX(x: f32) -> f32 {
        // Pade approximation of tanh(x) bound to [-1 .. +1]
        let x2 = x * x;
        x * (105.0 + 10.0 * x2) / (105.0 + (45.0 + x2) * x2)
    }

    #[inline]
    fn tanhXdivX(x: f32) -> f32 {
        // add DC offset to raise even harmonics (like transistor bias current)
        let x = x + 0.1;
        let x2 = x * x;
        // faster approximation without division, tuned for more distortion
        // in self oscillation
        1.0 - (0.35 * x2) + (0.06 * x2 * x2)
    }

    #[inline]
    fn step(&mut self, input: f32) -> f32 {
        let c = self.c;
        let state = &mut self.state;
        // transconductance gM(vIn) = tanh(vIn) / vIn
        let gm0 = Self::tanhXdivX(state[0]);
        // denominators
        let d0 = 1.0 / (1.0 + c * gm0);
        let dp1 = 1.0 / (1.0 + c);
        let dp2 = dp1 * dp1;
        let dp3 = dp2 * dp1;

        // instantaneous response estimate
        let y3Estimate = self.cp4 * d0 * gm0 * dp3 * input
            + self.cp3 * gm0 * dp3 * d0 * state[0]
            + self.cp2 * dp3 * state[1]
            + c * dp2 * state[2]
            + dp1 * state[3];

        // mix input and gained feedback estimate for cheaper feedback gain
        // compensation (Huovilainen and Valimaki)
        let u = input - Self::tanhX(self.feedbackGain * (y3Estimate - 0.5 * input));

        // output of all stages
        let y0 = gm0 * d0 * (state[0] + c * u);
        let y1 = dp1 * (state[1] + c * y0);
        let y2 = dp1 * (state[2] + c * y1);
        let y3 = dp1 * (state[3] + c * y2);

        // update state
        state[0] += self.ct2 * (u - y0);
        state[1] += self.ct2 * (y0 - y1);
        state[2] += self.ct2 * (y1 - y2);
        state[3] += self.ct2 * (y2 - y3);

        // calculate multimode filter output
        self.a0 * u + self.a1 * y0 + self.a2 * y1 + self.a3 * y2 + self.a4 * y3
    }

    /// Filters one buffer (`buffersize` samples) in place.
    #[allow(clippy::needless_range_loop)]
    pub fn filterout(&mut self, smp: &mut [f32]) {
        let n = self.base.buffersize as usize;
        for i in 0..n {
            smp[i] = self.step(Self::tanhX(smp[i] * self.gain));
            smp[i] *= self.base.outgain;
        }
    }

    /// `frequency` in Hz.
    pub fn setfreq_and_q(&mut self, frequency: f32, q_: f32) {
        self.setfreq(frequency / self.sr as f32);
        self.setq(q_);
    }

    #[inline]
    fn tan_2(x: f32) -> f32 {
        // Pade approximation tan(x) hand tuned to map fCutoff
        let x2 = x * x;
        x + 0.15 * x2 + 0.3 * x2 * x2 // faster, no division (by zero)
    }

    /// Zyn quirk: unlike the other filters this takes the cutoff as a
    /// fraction of the sample rate, not in Hz.
    pub fn setfreq(&mut self, ff: f32) {
        // pre warp cutoff to map to reality
        self.c = Self::tan_2(PI * ff);
        // limit cutoff to prevent overflow
        self.c = limit(self.c, 0.0006, 1.5);
        // pre calculate some stuff outside the hot zone
        self.ct2 = self.c * 2.0;
        self.cp2 = self.c * self.c;
        self.cp3 = self.cp2 * self.c;
        self.cp4 = self.cp2 * self.cp2;
    }

    pub fn setq(&mut self, q: f32) {
        // flattening the Q input; self oscillation begins around 4.0
        self.feedbackGain = (q * (1.0 / 1000.0)).cbrt() * 4.0 + 0.3;
        // compensation factor for passband reduction by the negative feedback
        self.passbandCompensation = 1.0 + limit(self.feedbackGain, 0.0, 1.0);
    }

    pub fn setgain(&mut self, dBgain: f32) {
        self.gain = db2rap(dBgain);
    }

    pub fn settype(&mut self, ftype: u8) {
        match ftype {
            0 => {
                self.a0 = 1.0;
                self.a1 = -4.0;
                self.a2 = 6.0;
                self.a3 = -4.0;
                self.a4 = 1.0;
            }
            1 => {
                self.a0 = 0.0;
                self.a1 = 0.0;
                self.a2 = 4.0;
                self.a3 = -8.0;
                self.a4 = 4.0;
            }
            _ => {
                self.a0 = 0.0;
                self.a1 = 0.0;
                self.a2 = 0.0;
                self.a3 = 0.0;
                self.a4 = self.passbandCompensation;
            }
        }
    }
}
