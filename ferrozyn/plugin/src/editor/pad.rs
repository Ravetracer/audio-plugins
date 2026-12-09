//! PADsynth's harmonic structure plots: the harmonic profile (Zest's
//! `VisHarmonic` on `harmonic_profile`) and the overtone positions its
//! `HarmonicView` places the spectrum's bars at (`nhr`).
//!
//! Zyn computes both in MiddleWare from the parameters; the editor keeps
//! its own `PADnoteParameters`, set from the port values the screen reads.

use std::fmt::Write as _;

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::params::pad_note_parameters::PADnoteParameters;

use super::model::Model;

/// `harmonic_profile`'s resolution.
const RES: usize = 512;

pub struct PadMirror {
    pars: Box<PADnoteParameters>,
}

/// The profile plot in pixels of its box: the line, the band between the
/// two bandwidth lines (a rectangle) and those lines.
pub struct Profile {
    pub line: String,
    pub band: String,
    pub edges: String,
}

impl PadMirror {
    pub fn new() -> PadMirror {
        PadMirror { pars: Box::new(PADnoteParameters::new(&SynthT::default())) }
    }

    /// Sets the fields the profile and the overtone positions depend on.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn update(&mut self, m: &mut Model, base: &str) {
        let mut int = |name: &str, d: u8| m.value(&format!("{base}{name}")).map_or(d, |v| v.as_i() as u8);
        let p = &mut self.pars;
        p.Php.base.r#type = int("Php.base.type", p.Php.base.r#type);
        p.Php.base.par1 = int("Php.base.par1", p.Php.base.par1);
        p.Php.freqmult = int("Php.freqmult", p.Php.freqmult);
        p.Php.modulator.par1 = int("Php.modulator.par1", p.Php.modulator.par1);
        p.Php.modulator.freq = int("Php.modulator.freq", p.Php.modulator.freq);
        p.Php.width = int("Php.width", p.Php.width);
        p.Php.amp.mode = int("Php.amp.mode", p.Php.amp.mode);
        p.Php.amp.r#type = int("Php.amp.type", p.Php.amp.r#type);
        p.Php.amp.par1 = int("Php.amp.par1", p.Php.amp.par1);
        p.Php.amp.par2 = int("Php.amp.par2", p.Php.amp.par2);
        p.Php.onehalf = int("Php.onehalf", p.Php.onehalf);
        p.Php.autoscale = m.value(&format!("{base}Php.autoscale")).map_or(p.Php.autoscale, |v| v.as_t());
        let mut int = |name: &str, d: u8| m.value(&format!("{base}{name}")).map_or(d, |v| v.as_i() as u8);
        p.Phrpos.r#type = int("Phrpos.type", p.Phrpos.r#type);
        p.Phrpos.par1 = int("Phrpos.par1", p.Phrpos.par1);
        p.Phrpos.par2 = int("Phrpos.par2", p.Phrpos.par2);
        p.Phrpos.par3 = int("Phrpos.par3", p.Phrpos.par3);
        p.Pbandwidth = m.value(&format!("{base}Pbandwidth")).map_or(p.Pbandwidth, |v| v.as_i() as _);
    }

    /// `nhr`: the positions of harmonics 0..64 (0 for the first entry).
    pub fn nhr(&mut self, m: &mut Model, base: &str) -> Vec<f32> {
        self.update(m, base);
        (0..64i32).map(|i| if i == 0 { 0.0 } else { self.pars.getNhr(i) }).collect()
    }

    /// `VisHarmonic`: the profile over its 1/32 padded box, normalised; the
    /// bandwidth (the profile's first value) as two lines `vline` of the
    /// width either side of the middle, with the band between them.
    pub fn profile(&mut self, m: &mut Model, base: &str, w: f32, h: f32) -> Profile {
        self.update(m, base);
        let mut tmp = [0.0f32; RES];
        #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
        let realbw = self.pars.getprofile(&mut tmp, RES as i32);
        let vline = realbw / 2.0;
        let ys: Vec<f32> = tmp.iter().map(|x| (2.0 * x - 1.0).max(-0.9925)).collect();
        let mag = ys.iter().fold(0.0f32, |a, &y| a.max(y.abs()));
        let mag = if mag == 0.0 { 1.0 } else { mag };

        let pad = 1.0 / 32.0;
        let (bx, by, bw, bh) = (w * pad, h * pad, w * (1.0 - 2.0 * pad), h * (1.0 - 2.0 * pad));
        let mut line = String::new();
        #[allow(clippy::cast_precision_loss)]
        for (i, y) in ys.iter().enumerate() {
            let x = bx + bw * i as f32 / RES as f32;
            let py = (by + bh / 2.0 - bh / 2.0 * y / mag).clamp(by, by + bh);
            let _ = write!(line, "{}{x:.1} {py:.1} ", if i == 0 { "M " } else { "L " });
        }
        let (l, r) = ((0.5 * w - vline * w).round(), (0.5 * w + vline * w).round());
        let band = format!("M {:.1} {by:.1} L {:.1} {by:.1} L {:.1} {:.1} L {:.1} {:.1} Z",
            0.5 * w - vline * w, 0.5 * w + vline * w, 0.5 * w + vline * w, by + bh, 0.5 * w - vline * w, by + bh);
        let mut edges = String::new();
        for x in [r, l] {
            let _ = write!(edges, "M {:.1} {by:.1} L {:.1} {:.1} ", x + 0.5, x + 0.5, by + bh - 2.0);
        }
        Profile { line, band, edges }
    }
}
