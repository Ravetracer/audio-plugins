//! `Value_Smoothing_Filter` (`DSP/Value_Smoothing_Filter.*`): a two-pole
//! smoother that glides a control value towards its target, used against
//! zipper noise in the filters.

/// `Value_Smoothing_Filter`
#[allow(non_camel_case_types)]
#[derive(Clone, Debug)]
pub struct Value_Smoothing_Filter {
    w: f32,
    g1: f32,
    g2: f32,
    t: f32,
    _cutoff: f32,
    _reset_on_next_apply: bool,
}

impl Default for Value_Smoothing_Filter {
    fn default() -> Self {
        Self::new()
    }
}

impl Value_Smoothing_Filter {
    pub fn new() -> Self {
        // Zyn leaves `w` unset until sample_rate() is called.
        Value_Smoothing_Filter {
            w: 0.0,
            g1: 0.0,
            g2: 0.0,
            t: 0.0001,
            _cutoff: 10.0,
            _reset_on_next_apply: false,
        }
    }

    pub fn reset_on_next_apply(&mut self, v: bool) {
        self._reset_on_next_apply = v;
    }

    pub fn cutoff(&mut self, v: f32) {
        self._cutoff = v;
    }

    pub fn thresh(&mut self, t: f32) {
        self.t = t;
    }

    pub fn reset(&mut self, v: f32) {
        self.g1 = v;
        self.g2 = v;
    }

    #[inline]
    pub fn target_reached(&self, gt: f32) -> bool {
        gt == self.g2
    }

    /// `sample_rate(nframes_t n)`: `n` is an `unsigned long`, so a fractional
    /// rate passed in by a caller is truncated on the way in.
    pub fn sample_rate(&mut self, n: u64) {
        let fs = n as f32;
        let t = 0.05f32;
        self.w = self._cutoff / (fs * t);
    }

    /// Writes `nframes` smoothed values into `dst` and returns true while
    /// the value is still moving; returns false (and leaves `dst` alone) once
    /// the target is reached.
    pub fn apply(&mut self, dst: &mut [f32], nframes: usize, gt: f32) -> bool {
        if self._reset_on_next_apply {
            self.reset(gt);
            self._reset_on_next_apply = false;
            return false;
        }

        if self.target_reached(gt) {
            return false;
        }

        let a = 0.07f32;
        let b = 1.0 + a;
        let gm = b * gt;

        let mut g1 = self.g1;
        let mut g2 = self.g2;
        let w = self.w;

        for d in &mut dst[..nframes] {
            g1 += w * (gm - g1 - a * g2);
            g2 += w * (g1 - g2);
            *d = g2;
        }

        g2 += 1e-10f32; // denormal protection

        if (gt - g2).abs() < self.t {
            g2 = gt;
        }

        self.g1 = g1;
        self.g2 = g2;
        true
    }
}
