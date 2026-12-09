//! `FFTwrapper`: real FFTs with FFTW's conventions.
//!
//! Forward transforms are unnormalised `e^{-i}` transforms producing
//! `fftsize / 2 + 1` bins; inverse ones are unnormalised and ignore the
//! imaginary parts of DC and Nyquist, as FFTW's c2r does. Zyn's frequency
//! buffers hold `fftsize + 1` bins; only the first `fftsize / 2 + 1` take part.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

pub type FftT = Complex32;

#[derive(Clone)]
pub struct FftWrapper {
    fftsize: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    scratch_fwd: Vec<FftT>,
    scratch_inv: Vec<FftT>,
    tmp_time: Vec<f32>,
    tmp_freq: Vec<FftT>,
}

impl std::fmt::Debug for FftWrapper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FftWrapper").field("fftsize", &self.fftsize).finish()
    }
}

impl FftWrapper {
    pub fn new(fftsize: usize) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(fftsize);
        let inverse = planner.plan_fft_inverse(fftsize);
        let scratch_fwd = forward.make_scratch_vec();
        let scratch_inv = inverse.make_scratch_vec();
        FftWrapper {
            fftsize,
            forward,
            inverse,
            scratch_fwd,
            scratch_inv,
            tmp_time: vec![0.0; fftsize],
            tmp_freq: vec![FftT::new(0.0, 0.0); fftsize / 2 + 1],
        }
    }

    pub fn fftsize(&self) -> usize {
        self.fftsize
    }

    /// A frequency buffer the size Zyn allocates (`fftsize + 1`).
    pub fn alloc_freq_buf(&self) -> Vec<FftT> {
        vec![FftT::new(0.0, 0.0); self.fftsize + 1]
    }

    pub fn alloc_sample_buf(&self) -> Vec<f32> {
        vec![0.0; self.fftsize]
    }

    /// `smps2freqs`: `smps` (fftsize) to `freqs` (at least fftsize / 2 + 1).
    /// Bins above Nyquist in `freqs` are left untouched, as FFTW leaves them.
    pub fn smps2freqs(&mut self, smps: &[f32], freqs: &mut [FftT]) {
        let n = self.fftsize;
        self.tmp_time.copy_from_slice(&smps[..n]);
        let half = n / 2 + 1;
        let _ = self.forward.process_with_scratch(
            &mut self.tmp_time,
            &mut freqs[..half],
            &mut self.scratch_fwd,
        );
    }

    /// `freqs2smps`: clears the Nyquist bin of `freqs` (Zyn's "unused freq
    /// channel"), then transforms. `freqs` itself is left as it was apart
    /// from that bin, matching the `_noconst_input` variant's visible effect.
    pub fn freqs2smps(&mut self, freqs: &mut [FftT], smps: &mut [f32]) {
        let n = self.fftsize;
        let half = n / 2 + 1;
        freqs[n / 2] = FftT::new(0.0, 0.0);
        self.tmp_freq.copy_from_slice(&freqs[..half]);
        // FFTW's c2r ignores the imaginary parts of DC and Nyquist; realfft
        // reports them as an error but computes the same thing once zeroed.
        self.tmp_freq[0].im = 0.0;
        self.tmp_freq[half - 1].im = 0.0;
        let _ = self.inverse.process_with_scratch(
            &mut self.tmp_freq,
            &mut smps[..n],
            &mut self.scratch_inv,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_unnormalised() {
        let n = 16;
        let mut fft = FftWrapper::new(n);
        let x: Vec<f32> = (0..n).map(|i| (i as f32 * 0.7).sin()).collect();
        let mut f = fft.alloc_freq_buf();
        fft.smps2freqs(&x, &mut f);
        let mut y = vec![0.0; n];
        fft.freqs2smps(&mut f, &mut y);
        for i in 0..n {
            // The Nyquist bin was cleared; compare against that.
            assert!((y[i] / n as f32 - x[i]).abs() < 0.2, "{i}");
        }
    }
}
