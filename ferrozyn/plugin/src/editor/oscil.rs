//! The oscillator screen's plots (Zest's `WaveView` and `HarmonicView` on
//! `base-waveform`, `waveform`, `base-spectrum` and `spectrum`).
//!
//! Zyn computes those in MiddleWare and sends them as blobs. Here the
//! editor keeps its own `OscilGen`, sets it from the same port values the
//! screen reads, and computes them itself, so nothing runs on the audio
//! thread for a plot. A base function made with "as base" is the one
//! thing a copy cannot know (it is not a port); the base plot then shows
//! the copy's own.

use std::fmt::Write as _;

use ferrozyn_engine::globals::{MAX_AD_HARMONICS, SynthT};
use ferrozyn_engine::ports::{Ctx, Entry, HasPorts, Node, Value};
use ferrozyn_engine::synth::oscil_gen::OscilGen;

use super::model::Model;

/// What a plot shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum What {
    BaseWave,
    Wave,
    BaseSpectrum,
    Spectrum,
    /// `WaveView`'s "N" for a voice that plays noise.
    Noise,
}

impl What {
    pub fn from_int(i: i32) -> What {
        match i {
            0 => What::BaseWave,
            1 => What::Wave,
            2 => What::BaseSpectrum,
            3 => What::Spectrum,
            _ => What::Noise,
        }
    }
}

pub struct Mirror {
    synth: SynthT,
    osc: OscilGen,
    /// The scalar ports, by name; the harmonics are set directly.
    names: Vec<&'static str>,
    base: String,
    values: Vec<Option<Value>>,
    base_wave: Vec<f32>,
    wave: Vec<f32>,
    base_spectrum: Vec<f32>,
    spectrum: Vec<f32>,
}

impl Mirror {
    pub fn new() -> Mirror {
        let synth = SynthT::default();
        let osc = OscilGen::new(&synth);
        let names = OscilGen::ports()
            .iter()
            .filter_map(|e| match e {
                Entry::Param { meta, .. } if !meta.internal => Some(meta.name),
                _ => None,
            })
            .collect();
        Mirror {
            synth,
            osc,
            names,
            base: String::new(),
            values: Vec::new(),
            base_wave: Vec::new(),
            wave: Vec::new(),
            base_spectrum: Vec::new(),
            spectrum: Vec::new(),
        }
    }

    /// Reads `base`'s ports and recomputes the plots when any changed.
    fn update(&mut self, m: &mut Model, base: &str) {
        let mut values = Vec::with_capacity(self.names.len() + 2 * MAX_AD_HARMONICS);
        for n in &self.names {
            values.push(m.value(&format!("{base}{n}")));
        }
        for i in 0..MAX_AD_HARMONICS {
            values.push(m.value(&format!("{base}magnitude{i}")));
            values.push(m.value(&format!("{base}phase{i}")));
        }
        if base == self.base && values == self.values {
            return;
        }
        let ctx = Ctx { time: None, synth: Some(&self.synth) };
        for (n, v) in self.names.iter().zip(&values) {
            if let Some(v) = v {
                self.osc.set_path(n, v.clone(), &ctx);
            }
        }
        let k = self.names.len();
        for i in 0..MAX_AD_HARMONICS {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            if let Some(v) = &values[k + 2 * i] {
                self.osc.Phmag[i] = v.as_i() as u8;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            if let Some(v) = &values[k + 2 * i + 1] {
                self.osc.Phphase[i] = v.as_i() as u8;
            }
        }
        self.osc.prepare();
        let n = self.synth.oscilsize;
        self.base_wave.resize(n, 0.0);
        self.osc.getcurrentbasefunction(&mut self.base_wave);
        self.wave.resize(n, 0.0);
        self.osc.get(&mut self.wave, -1.0, None);
        self.base_spectrum.resize(n / 2, 0.0);
        self.osc.getspectrum(n / 2, &mut self.base_spectrum, 1);
        self.spectrum.resize(n / 2, 0.0);
        self.osc.getspectrum(n / 2, &mut self.spectrum, 0);
        base.clone_into(&mut self.base);
        self.values = values;
    }

    /// The plot of `what` in a `w` x `h` box: a wave as a line (Zest's
    /// `DataView`, normalised), a spectrum as 64 bars (`HarmonicView`).
    pub fn plot(&mut self, m: &mut Model, base: &str, what: What, w: f32, h: f32) -> String {
        if what == What::Noise {
            return noise(w, h);
        }
        self.update(m, base);
        let mut s = String::new();
        match what {
            What::Noise => {}
            What::BaseWave | What::Wave => {
                let data = if what == What::Wave { &self.wave } else { &self.base_wave };
                let n = data.len();
                if n == 0 {
                    return s;
                }
                let mag = data.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
                let mag = if mag == 0.0 { 1.0 } else { mag };
                // One point per pixel or so is all a line can show.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let step = (n as f32 / w.max(1.0)).floor().max(1.0) as usize;
                let mut first = true;
                for i in (0..n).step_by(step) {
                    #[allow(clippy::cast_precision_loss)]
                    let x = w * i as f32 / n as f32;
                    let y = (-h / 2.0 * data[i] / mag + h / 2.0).clamp(0.0, h);
                    let _ = write!(s, "{}{x:.1} {y:.1} ", if first { "M " } else { "L " });
                    first = false;
                }
            }
            What::BaseSpectrum | What::Spectrum => {
                let data = if what == What::Spectrum { &self.spectrum } else { &self.base_spectrum };
                let max = data.iter().fold(-1.0f32, |a, &x| a.max(x.abs()));
                let n = data.len().min(64);
                for (i, x) in data[..n].iter().enumerate() {
                    let v = if max > 0.0 { (x.abs() / max).powf(0.1) } else { 0.0 };
                    #[allow(clippy::cast_precision_loss)]
                    let px = (w * i as f32 / n as f32).round() + 0.5;
                    let _ = write!(s, "M {px:.1} {h:.1} L {px:.1} {:.1} ", h - h * v);
                }
            }
        }
        s
    }
}

impl Mirror {
    /// PADsynth's `HarmonicView` (`type: :pad`): the spectrum's 64 bars,
    /// bar `i` at `xs[i] / 64` of the width (the overtone positions, `nhr`).
    pub fn plot_spectrum_at(&mut self, m: &mut Model, base: &str, xs: &[f32], w: f32, h: f32) -> String {
        self.update(m, base);
        let mut s = String::new();
        let data = &self.spectrum;
        let max = data.iter().fold(-1.0f32, |a, &x| a.max(x.abs()));
        let n = data.len().min(64).min(xs.len());
        for (i, x) in data[..n].iter().enumerate() {
            let v = if max > 0.0 { (x.abs() / max).powf(0.1) } else { 0.0 };
            let px = w * xs[i] / 64.0;
            if !(0.0..=w).contains(&px) {
                continue;
            }
            let _ = write!(s, "M {px:.1} {h:.1} L {px:.1} {:.1} ", h - h * v);
        }
        s
    }
}

/// `WaveView.set_noise_mode`: two lines that draw an "N".
fn noise(w: f32, h: f32) -> String {
    let mut s = String::new();
    for upper in [true, false] {
        let mut u = Vec::with_capacity(80);
        let (edge, mid) = if upper { (0.8, 0.8) } else { (-0.8, 0.2) };
        u.extend([0.0f32; 20]);
        u.extend([edge; 10]);
        #[allow(clippy::cast_precision_loss)]
        u.extend((0..20).map(|x| -(x as f32 / 19.0) + mid));
        u.extend([edge; 10]);
        u.extend([0.0f32; 20]);
        let n = u.len();
        for (i, y) in u.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let x = w * i as f32 / n as f32;
            let py = (-h / 2.0 * y + h / 2.0).clamp(0.0, h);
            let _ = write!(s, "{}{x:.1} {py:.1} ", if i == 0 { "M " } else { "L " });
        }
    }
    s
}
