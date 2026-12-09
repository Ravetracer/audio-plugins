//! The LFO and filter visualisations (Zest's `LfoVis` and `VisFilter`),
//! as path strings in pixels of their plot box.

use std::fmt::Write as _;

use ferrozyn_engine::dsp::analog_filter::AnalogFilter;
use ferrozyn_engine::dsp::filter::Filter;
use ferrozyn_engine::dsp::sv_filter::SVFilter;
use ferrozyn_engine::globals::{FF_MAX_FORMANTS, MAX_SUB_HARMONICS};
use ferrozyn_engine::params::filter_params::FilterParams;
use ferrozyn_engine::params::sub_note_parameters::SUBnoteParameters;
use ferrozyn_engine::ports::Value;

use super::model::Model;

pub(super) fn path_of(pts: &[(f32, f32)]) -> String {
    let mut s = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let _ = write!(s, "{}{x:.2} {y:.2} ", if i == 0 { "M " } else { "L " });
    }
    s
}

fn segment(s: &mut String, x0: f32, y0: f32, x1: f32, y1: f32) {
    let _ = write!(s, "M {x0:.1} {y0:.1} L {x1:.1} {y1:.1} ");
}

/// A float port over Zest's own range for it, 0 to `max`. `LfoVis` sets
/// a range but no scale, so the mapping is linear.
fn norm_as(m: &mut Model, path: &str, max: f32) -> f32 {
    m.value(path).map_or(0.0, |v| (v.as_f() / max).clamp(0.0, 1.0))
}

fn write_norm_as(m: &mut Model, path: &str, max: f32, x: f32) {
    m.set(path, Value::F(x.clamp(0.0, 1.0) * max));
}

/// The parts of an LFO plot.
pub struct Lfo {
    pub line: String,
    pub over: String,
    pub under: String,
    pub grid: String,
    pub grid_strong: String,
    pub markers: Vec<(f32, f32)>,
    pub split_x: f32,
}

struct LfoState {
    kind: i32,
    depth: f32,
    delay_ms: f32,
    period: f32,
    phase: f32,
}

fn lfo_state(m: &mut Model, base: &str) -> LfoState {
    let kind = m.value(&format!("{base}PLFOtype")).map_or(0, |v| v.as_i());
    #[allow(clippy::cast_precision_loss)]
    let depth = m.value(&format!("{base}Pintensity")).map_or(0, |v| v.as_i()) as f32 / 127.0;
    #[allow(clippy::cast_precision_loss)]
    let phase = m.value(&format!("{base}Pstartphase")).map_or(64, |v| v.as_i()) as f32 / 127.0;
    let delay = norm_as(m, &format!("{base}delay"), 4.0);
    let freq = norm_as(m, &format!("{base}freq"), 85.25);
    LfoState {
        kind,
        depth,
        delay_ms: (2000f32.ln() * delay).exp(),
        period: 20.0 * ((1500.0f32 / 20.0).ln() * (1.0 - freq)).exp(),
        phase,
    }
}

/// `LfoVis.updateType`'s shapes.
fn shape(kind: i32, phase: f32, i: usize) -> f32 {
    match kind {
        1 => {
            if (0.0..0.25).contains(&phase) {
                4.0 * phase
            } else if (0.25..0.75).contains(&phase) {
                2.0 - 4.0 * phase
            } else {
                4.0 * phase - 4.0
            }
        }
        2 => {
            if phase < 0.5 {
                -1.0
            } else {
                1.0
            }
        }
        3 => (phase - 0.5) * 2.0,
        4 => (0.5 - phase) * 2.0,
        5 => 0.05f32.powf(phase) * 2.0 - 1.0,
        6 => 0.001f32.powf(phase) * 2.0 - 1.0,
        7 => {
            // Zest draws noise; a fixed one, so the plot does not flicker.
            #[allow(clippy::cast_possible_truncation)]
            let h = (i as u32).wrapping_mul(2_654_435_761).rotate_left(13).wrapping_mul(2_246_822_519);
            #[allow(clippy::cast_precision_loss)]
            let r = (h >> 8) as f32 / (1u32 << 24) as f32;
            2.0 * r - 1.0
        }
        // Zest's `Draw::WaveForm` uses 3.14, not pi.
        #[allow(clippy::approx_constant)]
        _ => (2.0 * 3.14 * phase).sin(),
    }
}

/// `draw_grid`: `r` lines each side of the middle, `c` columns.
#[allow(clippy::too_many_arguments)]
fn grid(light: &mut String, strong: &mut String, r: f32, c: f32, x: f32, y: f32, w: f32, h: f32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (nr, nc) = (r.max(0.0).floor() as u32, c.max(0.0).floor() as u32);
    for ln in 1..=nr {
        #[allow(clippy::cast_precision_loss)]
        let off = ln as f32 / r * (h / 2.0);
        let s = if ln % 10 == 0 { &mut *strong } else { &mut *light };
        segment(s, x, y + h / 2.0 + off, x + w, y + h / 2.0 + off);
        segment(s, x, y + h / 2.0 - off, x + w, y + h / 2.0 - off);
    }
    for ln in 1..=nc {
        #[allow(clippy::cast_precision_loss)]
        let off = ln as f32 / c * w;
        let s = if ln % 10 == 0 { &mut *strong } else { &mut *light };
        segment(s, x + off, y, x + off, y + h);
    }
}

pub fn lfo(m: &mut Model, base: &str, w: f32, h: f32) -> Lfo {
    let st = lfo_state(m, base);
    let mut dat: Vec<(f32, f32)> = vec![(0.0, 0.0), (0.2, 0.0)];
    let res = 128;
    for i in 0..=res {
        #[allow(clippy::cast_precision_loss)]
        let t = i as f32 / res as f32;
        let mut phase = t + st.phase;
        if phase > 1.0 {
            phase -= 1.0;
        }
        dat.push((0.2 + 0.8 * t, shape(st.kind, phase, i)));
    }
    let pts: Vec<(f32, f32)> = dat.iter().map(|(x, y)| (w * x, h / 2.0 * (1.0 - y))).collect();
    let body = pts.iter().fold(String::new(), |mut s, (x, y)| {
        let _ = write!(s, "L {x:.2} {y:.2} ");
        s
    });
    let mut light = String::new();
    let mut strong = String::new();
    grid(&mut light, &mut strong, st.depth * 16.0, st.period / 10.0, 0.2 * w, 0.0, 0.8 * w, h);
    grid(&mut light, &mut strong, st.depth * 16.0, st.delay_ms / 100.0, 0.0, 0.0, 0.2 * w, h);
    Lfo {
        line: path_of(&pts),
        over: format!("M 0 {h:.2} {body}L {w:.2} {h:.2} Z"),
        under: format!("M 0 0 {body}L {w:.2} 0 Z"),
        grid: light,
        grid_strong: strong,
        markers: pts[..2].to_vec(),
        split_x: (0.2 * w).round(),
    }
}

/// A drag on the LFO plot: left of a fifth moves the delay, elsewhere
/// up and down the depth and sideways the rate.
pub fn lfo_drag(m: &mut Model, base: &str, delay: bool, dx: f32, dy: f32) {
    let st = lfo_state(m, base);
    let l2000 = 2000f32.ln();
    if delay {
        let dt = ((st.delay_ms.ln() / l2000 + dx / 200.0) * l2000).exp().clamp(1.0, 2000.0);
        write_norm_as(m, &format!("{base}delay"), 4.0, dt.ln() / l2000);
    } else {
        let depth = (st.depth + dy / 300.0).clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation)]
        m.set(&format!("{base}Pintensity"), Value::I((127.0 * depth) as i32));
        let dt = (100.0 * ((0.01 * st.period).ln() + dx / 200.0).exp()).clamp(20.0, 1500.0);
        write_norm_as(m, &format!("{base}freq"), 85.25, 1.0 - (dt / 20.0).ln() / (1500.0f32 / 20.0).ln());
    }
}

/// The parts of a filter response plot.
pub struct Response {
    pub line: String,
    pub fill: String,
    pub grid: String,
}

/// The `response:` port's coefficients: stages, then the numerator and
/// the denominator (`a[0]` unused).
fn coefficients(m: &mut Model, base: &str) -> Option<(i32, Vec<f32>, Vec<f32>)> {
    let get = |m: &mut Model, n: &str| m.value(&format!("{base}{n}"));
    let cat = get(m, "Pcategory")?.as_i();
    let ftype = get(m, "Ptype")?.as_i();
    let freq = get(m, "basefreq")?.as_f();
    let q = get(m, "baseq")?.as_f();
    let stages = get(m, "Pstages")?.as_i();
    let gain_db = get(m, "gain")?.as_f();
    let real = Filter::getrealfreq(freq.log2() - 1000f32.log2());
    let gain = 10f32.powf(gain_db / 20.0);
    match cat {
        0 | 3 => {
            let t = if cat == 0 { ftype } else { 4 - ftype };
            if !(0..=8).contains(&t) {
                return None;
            }
            let g = if matches!(t, 6..=8) { gain } else { 1.0 };
            let mut order = 0;
            let cf = AnalogFilter::computeCoeff(t, real, q, stages, g, 48000.0, &mut order);
            match order {
                2 => Some((stages, cf.c.to_vec(), vec![0.0, cf.d[1], cf.d[2]])),
                1 => Some((stages, cf.c[..2].to_vec(), vec![0.0, cf.d[1]])),
                _ => None,
            }
        }
        2 => {
            let cf = SVFilter::computeResponse(ftype, real, q, stages, gain, 48000.0);
            Some((stages, cf.b.to_vec(), vec![0.0, -cf.a[1], -cf.a[2]]))
        }
        _ => None,
    }
}

/// `Draw::opt_magnitude`, with Zest's angle of pi f / 48000.
pub(super) fn magnitude(b: &[f32], a: &[f32], fq: f32, stages: i32) -> f32 {
    let (mut nr, mut ni, mut dr, mut di) = (0.0f32, 0.0f32, 1.0f32, 0.0f32);
    for j in 0..b.len() {
        #[allow(clippy::cast_precision_loss)]
        let angle = std::f32::consts::PI * fq * j as f32;
        let (s, c) = angle.sin_cos();
        nr += b[j] * c;
        ni += b[j] * s;
        dr -= a[j] * c;
        di -= a[j] * s;
    }
    let mag = (nr * nr + ni * ni).sqrt() / (dr * dr + di * di).sqrt();
    mag.powi(stages)
}

/// `Draw::Grid::log_x(lo, hi)` and `linear_y`, which with its integer
/// division only draws the top and the bottom.
pub(super) fn log_grid(lo_hz: f32, hi_hz: f32, w: f32, h: f32) -> String {
    let mut grid = String::new();
    let (lo, hi) = (lo_hz.log10(), hi_hz.log10());
    #[allow(clippy::cast_possible_truncation)]
    let mut xx = lo as i32;
    #[allow(clippy::cast_precision_loss)]
    while xx as f32 <= hi {
        #[allow(clippy::cast_precision_loss)]
        let base_x = (xx as f32 - lo) / (hi - lo);
        for shift in 0..10 {
            #[allow(clippy::cast_precision_loss)]
            let delta = ((shift + 1) as f32).log10() / (hi - lo);
            let dx = (w * (base_x + delta)).floor();
            if (0.0..=w).contains(&dx) {
                segment(&mut grid, dx + 0.5, 0.0, dx + 0.5, h.floor());
            }
        }
        xx += 1;
    }
    segment(&mut grid, 0.0, 0.5, w.floor(), 0.5);
    segment(&mut grid, 0.0, h.floor() + 0.5, w.floor(), h.floor() + 0.5);
    grid
}

/// A `DataView` of `log10(magnitude) / 4` (unnormalised): the line and the
/// fill under it.
pub(super) fn data_view(ys: impl Iterator<Item = f32>, n: usize, w: f32, h: f32, grid: String) -> Response {
    let mut pts = Vec::with_capacity(n);
    for (i, y) in ys.enumerate() {
        let y = if y.is_finite() { y } else { -1.0 };
        #[allow(clippy::cast_precision_loss)]
        let x = w * i as f32 / n as f32;
        let py = -h / 2.0 * y + h / 2.0;
        pts.push((x, if i == 0 { py } else { py.clamp(0.0, h) }));
    }
    let line = path_of(&pts);
    let first = pts.first().map_or(h, |p| p.1);
    let fill = format!("{line}L {w:.2} {h:.2} L 0 {h:.2} L 0 {first:.2} Z");
    Response { line, fill, grid }
}

pub fn response(m: &mut Model, base: &str, w: f32, h: f32) -> Response {
    let (lo, hi) = (50f32.log10(), 30000f32.log10());
    let grid = log_grid(50.0, 30000.0, w, h);
    let Some((stages, b, a)) = coefficients(m, base) else {
        return Response { line: String::new(), fill: String::new(), grid };
    };
    let n = 256;
    #[allow(clippy::cast_precision_loss)]
    let ys = (0..n).map(|i| {
        let f = 10f32.powf(lo + i as f32 / n as f32 * (hi - lo));
        magnitude(&b, &a, f / 48000.0, stages + 1).log10() / 4.0
    });
    data_view(ys, n, w, h, grid)
}

/// Zest's `VisSubHarmonics`: the sum of every active harmonic's band pass
/// chain (`sub_synth_response` over the `response` port's data, at 440 Hz
/// and 48 kHz), from 400 Hz to 20 kHz. `p` is the editor's own copy of the
/// parameters, filled from the ports for the overtone multipliers.
pub fn sub_response(m: &mut Model, base: &str, w: f32, h: f32, p: &mut SUBnoteParameters) -> Response {
    let int = |m: &mut Model, path: String, d: i32| m.value(&path).map_or(d, |v| v.as_i());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        for i in 0..MAX_SUB_HARMONICS {
            p.Phmag[i] = int(m, format!("{base}Phmag{i}"), i32::from(i == 0) * 127) as u8;
            p.Phrelbw[i] = int(m, format!("{base}Phrelbw{i}"), 64) as u8;
        }
        p.Pnumstages = int(m, format!("{base}Pnumstages"), 2) as u8;
        p.Pbandwidth = int(m, format!("{base}Pbandwidth"), 40) as u8;
        p.Pbwscale = int(m, format!("{base}Pbwscale"), 64) as u8;
        p.Phmagtype = int(m, format!("{base}Phmagtype"), 0) as u8;
        p.POvertoneSpread.r#type = int(m, format!("{base}POvertoneSpread.type"), 0) as u8;
        p.POvertoneSpread.par1 = int(m, format!("{base}POvertoneSpread.par1"), 0) as u8;
        p.POvertoneSpread.par2 = int(m, format!("{base}POvertoneSpread.par2"), 0) as u8;
        p.POvertoneSpread.par3 = int(m, format!("{base}POvertoneSpread.par3"), 0) as u8;
    }
    p.update_frequency_multipliers();

    let stages = i32::from(p.Pnumstages);
    let mut filters = Vec::new();
    #[allow(clippy::cast_precision_loss)]
    for n in 0..MAX_SUB_HARMONICS {
        if p.Phmag[n] == 0 {
            continue;
        }
        let freq = 440.0 * p.POvertoneFreqMult[n];
        let bw = SUBnoteParameters::convert_bandwidth(
            i32::from(p.Pbandwidth), stages, freq, i32::from(p.Pbwscale), i32::from(p.Phrelbw[n]));
        let hgain = SUBnoteParameters::convert_harmonic_mag(i32::from(p.Phmag[n]), i32::from(p.Phmagtype));
        let gain = hgain * (1500.0 / (bw * freq)).sqrt();
        filters.push(bandpass(freq, 48000.0, bw, gain, stages as f32));
    }

    let n = 512;
    let (lo, hi) = (400f32.ln(), 20000f32.ln());
    #[allow(clippy::cast_precision_loss)]
    let ys = (0..n).map(|i| {
        let f = (lo + (hi - lo) * i as f32 / (n - 1) as f32).exp();
        let sum: f32 = filters.iter().map(|(b, a)| magnitude(b, a, f / 48000.0 * 2.0, stages)).sum();
        sum.log10() / 4.0
    });
    data_view(ys, n, w, h, log_grid(400.0, 20000.0, w, h))
}

/// Zest's `VisFormant` for vowel `vowel`: `formant_filter_response`
/// over the `vowels` port's data, from 1 Hz to 20 kHz, normalised. The
/// grid (`log_x` 50..1000) is for a box 5 px further in than the data,
/// as Zest draws it.
pub fn formant_response(m: &mut Model, base: &str, vowel: usize, w: f32, h: f32) -> Response {
    let int = |m: &mut Model, path: String, d: i32| m.value(&path).map_or(d, |v| v.as_i());
    let flt = |m: &mut Model, path: String, d: f32| m.value(&path).map_or(d, |v| v.as_f());
    let grid = log_grid(50.0, 1000.0, w - 10.0, h - 10.0);
    let mut fp = FilterParams::default();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        fp.Pcenterfreq = int(m, format!("{base}Pcenterfreq"), 64) as u8;
        fp.Poctavesfreq = int(m, format!("{base}Poctavesfreq"), 64) as u8;
    }
    let numformants = usize::try_from(int(m, format!("{base}Pnumformants"), 3)).unwrap_or(0);
    // VisFormant's `RemoteParam`s carry no metadata, so everything not
    // read with `:full` arrives as value / 127: `q_value` (the filter's Q),
    // `Pstages` and `Pgain` (the old 0..127 port, added to the dB values
    // as is). `stages` stays a float below 2, which the magnitude's integer
    // argument truncates to 1.
    let q_value = flt(m, format!("{base}baseq"), 1.0) / 127.0;
    #[allow(clippy::cast_precision_loss)]
    let stages_f = 1.0 + int(m, format!("{base}Pstages"), 0) as f32 / 127.0;
    let stages = 1;
    let gain = ((flt(m, format!("{base}gain"), 0.0) / 30.0 + 1.0) * 64.0).round() / 127.0;

    let fs = 48000.0;
    let mut filters = Vec::new();
    for f in 0..numformants.min(FF_MAX_FORMANTS) {
        let fb = format!("{base}Pvowels{vowel}/Pformants{f}/");
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (freq, amp, q) = (
            fp.getformantfreq(int(m, format!("{fb}freq"), 64) as u8),
            fp.getformantamp(int(m, format!("{fb}amp"), 127) as u8),
            fp.getformantq(int(m, format!("{fb}q"), 64) as u8),
        );
        let mut filter_q = q * q_value;
        if stages_f > 1.0 && filter_q > 1.0 {
            filter_q = filter_q.powf(1.0 / stages_f);
        }
        if freq > fs / 2.0 - 100.0 {
            continue;
        }
        filters.push(formant(freq, fs, filter_q, amp));
    }

    let n = 256;
    let (lo, hi) = (0.0f32, 20000f32.log10());
    #[allow(clippy::cast_precision_loss)]
    let mut ys: Vec<f32> = (0..n)
        .map(|i| {
            let f = 10f32.powf(lo + i as f32 / n as f32 * (hi - lo));
            let sum: f32 = filters.iter().map(|(b, a)| magnitude(b, a, f / fs * 2.0, stages)).sum();
            (20.0 * sum.log10() + gain).max(-40.0)
        })
        .collect();
    // `DSP::normalize`.
    let (mn, mx) = ys.iter().fold((1.0f32, -1.0f32), |(a, b), &y| (a.min(y), b.max(y)));
    let mag = if mx.max(-mn) == 0.0 { 1.0 } else { mx.max(-mn) };
    for y in &mut ys {
        *y /= mag;
    }
    data_view(ys.into_iter(), n, w, h, grid)
}

/// Zest's `make_formant`, with its 3.14159.
fn formant(freq: f32, fs: f32, q: f32, gain: f32) -> ([f32; 3], [f32; 3]) {
    #[allow(clippy::approx_constant)]
    let omega = 2.0 * 3.14159 * freq / fs;
    let (sn, cs) = omega.sin_cos();
    let alpha = sn / (2.0 * q);
    let gain = gain * (q + 1.0).sqrt();
    let b0 = alpha / (1.0 + alpha) * gain;
    ([b0, 0.0, -b0], [0.0, 2.0 * cs / (1.0 + alpha), -(1.0 - alpha) / (1.0 + alpha)])
}

/// Zest's `make_bandpass`, with its 3.14159.
fn bandpass(freq: f32, fs: f32, bw: f32, gain: f32, stages: f32) -> ([f32; 3], [f32; 3]) {
    #[allow(clippy::approx_constant)]
    let omega = 2.0 * 3.14159 * freq / fs;
    let (sn, cs) = omega.sin_cos();
    let mut alpha = sn * (std::f32::consts::LN_2 / 2.0 * bw * omega / sn).sinh();
    if alpha > 1.0 {
        alpha = 1.0;
    }
    if alpha > bw {
        alpha = bw;
    }
    let b = [alpha / (1.0 + alpha) * gain / stages, 0.0, -alpha / (1.0 + alpha) * gain / stages];
    let a = [0.0, 2.0 * cs / (1.0 + alpha), -(1.0 - alpha) / (1.0 + alpha)];
    (b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1 kHz low pass is flat below its cutoff and falls above it.
    #[test]
    fn lp2_response_falls() {
        let mut order = 0;
        let cf = AnalogFilter::computeCoeff(2, 1000.0, 1.0, 0, 1.0, 48000.0, &mut order);
        assert_eq!(order, 2);
        let a = [0.0, cf.d[1], cf.d[2]];
        // Zest's angle is half the usual one: 100 Hz on its axis is 50 Hz.
        assert!((magnitude(&cf.c, &a, 100.0 / 48000.0, 1) - 1.0).abs() < 0.01);
        assert!(magnitude(&cf.c, &a, 20000.0 / 48000.0, 1) < 0.05);
    }
}

/// Zest's `VisResonance` (a `DataViewAlt` over its grid): the 256 points as
/// -1..1 around the middle, with the two highlights.
pub fn resonance(m: &mut Model, base: &str, w: f32, h: f32) -> Lfo {
    let n = ferrozyn_engine::synth::resonance::N_RES_POINTS;
    #[allow(clippy::cast_precision_loss)]
    let pts: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let v = m.value(&format!("{base}Prespoints{i}")).map_or(64, |v| v.as_i()) as f32;
            let y = 2.0 * v / 127.0 - 1.0;
            (w * i as f32 / n as f32, (h / 2.0 * (1.0 - y)).clamp(0.0, h))
        })
        .collect();
    let body = pts.iter().fold(String::new(), |mut s, (x, y)| {
        let _ = write!(s, "L {x:.2} {y:.2} ");
        s
    });
    Lfo {
        line: path_of(&pts),
        over: format!("M 0 {h:.2} {body}L {w:.2} {h:.2} Z"),
        under: format!("M 0 0 {body}L {w:.2} 0 Z"),
        grid: String::new(),
        grid_strong: String::new(),
        markers: Vec::new(),
        split_x: -1.0,
    }
}

/// `VisResonance::runUpdate`: sets the point under `relx` (0..1 across the
/// widget) to `rely` (-1..1), and on a move fills the points skipped since
/// `prev` by a line. Returns the point set, the next `prev`.
pub fn resonance_draw(m: &mut Model, base: &str, relx: f32, rely: f32, prev: Option<usize>) -> Option<usize> {
    let n = ferrozyn_engine::synth::resonance::N_RES_POINTS;
    if !(0.0..=1.0).contains(&relx) {
        return prev;
    }
    let rely = rely.clamp(-0.9999, 0.9999);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    let sel = ((n as f32 * relx) as usize).min(n - 1);
    let get = |m: &mut Model, i: usize| {
        #[allow(clippy::cast_precision_loss)]
        let v = m.value(&format!("{base}Prespoints{i}")).map_or(64, |v| v.as_i()) as f32;
        2.0 * v / 127.0 - 1.0
    };
    // Zyn stores `(y + 1) / 2 * 127` truncated, through `respoints`.
    #[allow(clippy::cast_possible_truncation)]
    let put = |m: &mut Model, i: usize, y: f32| {
        m.set(&format!("{base}Prespoints{i}"), Value::I(((y + 1.0) / 2.0 * 127.0) as i32));
    };
    put(m, sel, rely);
    if let Some(prev) = prev
        && sel.abs_diff(prev) > 1
    {
            let (a_i, b_i) = (sel.min(prev), sel.max(prev));
            let (a, b) = (get(m, a_i), get(m, b_i));
            for i in a_i..b_i {
                #[allow(clippy::cast_precision_loss)]
                let r = (i - a_i) as f32 / (b_i - a_i) as f32;
                put(m, i, a + r * (b - a));
            }
    }
    Some(sel)
}

/// `Draw::WaveForm::plot` of a watch point's frame, normalised (Zest's
/// `normalize`: by the larger of the peaks, at least 1 apart from silence)
/// and clipped to the box. Empty without a frame.
pub fn scope(data: &[f32], w: f32, h: f32) -> String {
    let n = data.len();
    if n < 2 {
        return String::new();
    }
    let (mut min, mut max) = (1.0f32, -1.0f32);
    for &x in data {
        min = min.min(x);
        max = max.max(x);
    }
    let mut mag = max.max(-min);
    if mag == 0.0 {
        mag = 1.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let pts: Vec<(f32, f32)> = data
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let y = -h / 2.0 * (v / mag) + h / 2.0;
            let y = if i == 0 { y } else { y.clamp(0.0, h) };
            (w * i as f32 / n as f32, y)
        })
        .collect();
    path_of(&pts)
}
